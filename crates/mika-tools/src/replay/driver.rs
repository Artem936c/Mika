use super::*;
use mika_core::demo::same_source;
use sha2::{Digest, Sha256};
/// No field contents cross the native UIA apartment boundary.
#[derive(Clone, PartialEq, Eq)]
pub enum State {
    Text(String),
    Enabled(bool),
}
pub trait Surface {
    fn check(&self, op: &Operation) -> Result<WindowSource, Error>;
    fn scan(&mut self, op: &Operation) -> Result<(Vec<Control>, bool), Error>;
    fn read(&self, id: u64, intent: &Intent) -> Result<State, Error>;
    fn write(&mut self, id: u64, intent: &Intent, before: &State) -> bool;
}
fn live(surface: &impl Surface, op: &Operation) -> Result<WindowSource, Error> {
    let fresh = surface.check(op)?;
    if !same_source(&fresh, &op.source) {
        return Err(Error::Window);
    }
    check_scope(&op.order, &fresh, op.step.expected.target == Target::Search)?;
    Ok(fresh)
}
fn done(state: &State, intent: &Intent) -> bool {
    match (state, intent) {
        (State::Text(s), Intent::Text(t)) => s == t,
        (State::Enabled(selected), Intent::Select) => *selected,
        (State::Enabled(on), Intent::Set(want)) => on == want,
        _ => false,
    }
}
/// A pre-write selection failure is safe to re-scan. Provider errors after
/// an attempted write are always converted to Uncertain inside dispatch.
/// An interrupted worker or an IPC timeout must never infer this result.
pub fn perform(op: Operation, surface: &mut impl Surface) -> Result<Reply, Error> {
    let selected = op.chosen.is_some();
    match dispatch(op, surface) {
        Err(Error::Stale | Error::Choice) if selected => Ok(Reply::Rescan),
        other => other,
    }
}
pub fn dispatch(op: Operation, surface: &mut impl Surface) -> Result<Reply, Error> {
    live(surface, &op)?;
    let (rows, cut) = surface.scan(&op)?;
    let fresh = live(surface, &op)?;
    let Some((selected, replace)) = &op.chosen else {
        let found = op.step.locator.find(&op.order, &fresh, &rows, cut)?;
        return Ok(Reply::Found(Box::new(Scan {
            op,
            controls: rows,
            found,
        })));
    };
    selected.check(&op.order, &fresh, &rows, cut)?;
    if op.step.manual() {
        return Ok(Reply::Manual);
    }
    let id = selected.id();
    let state = surface.read(id, &op.step.intent)?;
    live(surface, &op)?;
    if done(&state, &op.step.intent) {
        return Ok(Reply::Already);
    }
    if op.readonly {
        return Ok(Reply::Uncertain);
    }
    match (&state, &op.step.intent) {
        (State::Text(s), Intent::Text(_)) => {
            let before: [u8; 32] = Sha256::digest(s.as_bytes()).into();
            if !s.is_empty() && Some(before) != *replace {
                return Ok(Reply::Occupied(Box::new(Picked {
                    order: op.order,
                    step: op.step,
                    source: op.source,
                    selection: selected.clone(),
                    replace: Some(before),
                })));
            }
        }
        (State::Enabled(_), Intent::Select | Intent::Set(_)) => {}
        _ => return Err(Error::Stale),
    }
    live(surface, &op)?;
    if !surface.write(id, &op.step.intent, &state) {
        return Ok(Reply::Uncertain);
    }
    // Once a write was attempted, even a failed read is ambiguous.
    let verified = (|| {
        live(surface, &op)?;
        let (rows, cut) = surface.scan(&op)?;
        let fresh = live(surface, &op)?;
        selected.check(&op.order, &fresh, &rows, cut)?;
        let now = surface.read(id, &op.step.intent)?;
        live(surface, &op)?;
        Ok::<_, Error>(done(&now, &op.step.intent))
    })();
    Ok(if verified == Ok(true) {
        Reply::Applied
    } else {
        Reply::Uncertain
    })
}
