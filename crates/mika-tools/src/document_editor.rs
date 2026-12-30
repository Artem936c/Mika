//! Only the chosen editor object can receive one reviewed replacement.
//! Its text and native references never become paths, clipboard content,
//! command parameters, chat messages or persistent undo history.
use mika_core::document_patch::{
    preview_patch, Change, Conflict, Patch, Span, State, Version, MAX_CHANGE, MAX_TEXT,
};
use serde::{Deserialize, Serialize};

mod apply;
mod control;
mod preview;
mod program;
pub use program::App;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{Candidate, Editors};
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Stopped,
    Busy,
    Stale,
    Unavailable,
    Protected,
    Unsupported,
    Selection,
    TooLarge,
    NoShortening,
    Invalid,
    Autosave,
    Manual,
    Reselect,
    Destination,
    Cancelled,
    Timeout,
}
pub type Result<T> = std::result::Result<T, Error>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Place {
    Paragraph { paragraph: usize },
    Cell { row: usize, column: usize },
    Shape { slide: usize, shape: usize },
    Line { line: usize },
}
/// Non-serialized attributes of this range and its protected surroundings.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Seal {
    pub place: Place,
    pub attributes: Vec<String>,
}
pub(crate) type Authorize<'a> = dyn FnMut(&Version, &Seal) -> Result<()> + 'a;
pub(crate) trait Bridge {
    fn app(&self) -> App;
    fn read(&mut self) -> Result<Version>;
    fn inspect(&mut self, range: Span) -> Result<Seal>;
    /// Obtain native references first. Re-read and call authorize with
    /// their final state immediately before the single native write.
    fn write(&mut self, change: &Change, authorize: &mut Authorize<'_>) -> Result<()>;
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Step {
    Preview { after: String },
    Shorten,
    Continue,
    Insert { accept_autosave: bool },
    Undo,
    Verify,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fragment {
    Before,
    Proposal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Ready,
    Review,
    Paused,
    Conflict,
    Applied,
    Undone,
    Unverified,
    Detached,
}

#[derive(Clone, Serialize)]
pub struct View {
    pub revision: u64,
    pub stage: Stage,
    pub place: Place,
    pub range: Span,
    pub before: String,
    pub after: Option<String>,
    pub current: Option<String>,
    pub prefix: String,
    pub suffix: String,
    pub modified: State,
    pub autosave: State,
    pub rebased: bool,
    pub undo: bool,
    pub conflict: Option<Conflict>,
    pub reason: Option<Error>,
    pub focus_changed: bool,
}
struct Plan {
    base: Version,
    intended: Change,
    /// For undo, formatting added by someone else is an overlap too.
    undo_seal: Option<Seal>,
}
struct Draft {
    patch: Patch,
    seal: Seal,
}
pub(crate) struct Session<B> {
    bridge: B,
    original: Version,
    range: Span,
    plan: Option<Plan>,
    draft: Option<Draft>,
    inverse: Option<Plan>,
    view: View,
}

fn simple(text: &str) -> Result<()> {
    if text.encode_utf16().count() > MAX_CHANGE {
        return Err(Error::TooLarge);
    }
    if text.trim().is_empty() || text.chars().any(|ch| ch.is_control() ||
        matches!(ch,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'|'\u{fffc}'..='\u{ffff}')){
        return Err(Error::Invalid)
    }
    Ok(())
}
fn selected(version: &Version) -> Result<Span> {
    if !version.same_target(version) {
        return Err(Error::Unavailable);
    }
    if version.text.len() > MAX_TEXT * 4 || version.text.encode_utf16().count() > MAX_TEXT {
        return Err(Error::TooLarge);
    }
    if version.text.contains('\0') {
        return Err(Error::Unsupported);
    }
    let mut range = version.selection.ok_or(Error::Selection)?;
    let original = range.slice(&version.text).ok_or(Error::Selection)?;
    // Word's paragraph selection often includes its ending mark. Keep
    // the mark in the document so the next paragraph cannot be merged.
    range.end -= if original.ends_with("\r\n") {
        2
    } else {
        usize::from(original.ends_with(['\r', '\n']))
    };
    simple(range.slice(&version.text).ok_or(Error::Selection)?)?;
    Ok(range)
}

impl<B: Bridge> Session<B> {
    pub(crate) fn open(mut bridge: B) -> Result<Self> {
        let original = bridge.read()?;
        let range = selected(&original)?;
        let seal = bridge.inspect(range)?;
        if bridge.read()? != original {
            return Err(Error::Manual);
        }
        let text = range.slice(&original.text).ok_or(Error::Selection)?;
        if !bridge.app().allows(text) {
            return Err(Error::Unsupported);
        }
        let mut view = View {
            revision: 1,
            stage: Stage::Ready,
            place: seal.place,
            range,
            before: text.into(),
            after: None,
            current: None,
            prefix: String::new(),
            suffix: String::new(),
            modified: original.modified,
            autosave: original.autosave,
            rebased: false,
            undo: false,
            conflict: None,
            reason: None,
            focus_changed: false,
        };
        view.context(&original, range);
        Ok(Self {
            bridge,
            original,
            range,
            view,
            plan: None,
            draft: None,
            inverse: None,
        })
    }
    pub(crate) fn view(&self) -> View {
        self.view.clone()
    }
    pub(crate) fn fragment(&self, revision: u64, which: Fragment) -> Result<&str> {
        if revision != self.view.revision {
            return Err(Error::Stale);
        }
        if matches!(self.view.stage, Stage::Paused | Stage::Unverified) {
            return Err(Error::Manual);
        }
        match which {
            Fragment::Before => Ok(&self.view.before),
            Fragment::Proposal => self.view.after.as_deref().ok_or(Error::Invalid),
        }
    }
    pub(crate) fn step(
        &mut self,
        revision: u64,
        step: Step,
        active: &dyn Fn() -> Result<()>,
    ) -> Result<View> {
        if revision != self.view.revision {
            return Err(Error::Stale);
        }
        active()?;
        match step {
            Step::Preview { after } => self.propose(after)?,
            Step::Shorten => {
                let source = self
                    .range
                    .slice(&self.original.text)
                    .ok_or(Error::Selection)?;
                let after = crate::selection_ref::condense(source).ok_or(Error::NoShortening)?;
                self.propose(after)?
            }
            Step::Continue if self.view.stage == Stage::Paused => self.review(false)?,
            Step::Undo if self.view.stage == Stage::Applied => {
                let plan = self.inverse.take().ok_or(Error::Stale)?;
                self.begin(plan);
                self.review(false)?
            }
            Step::Insert { accept_autosave } if self.view.stage == Stage::Review => {
                self.insert(accept_autosave, active)?
            }
            Step::Verify if self.view.stage == Stage::Unverified => self.verify()?,
            _ => return Err(Error::Stale),
        }
        self.view.revision += 1;
        Ok(self.view())
    }
    fn begin(&mut self, plan: Plan) {
        self.view.before.clone_from(&plan.intended.before);
        self.view.after = Some(plan.intended.after.clone());
        self.view.undo = plan.undo_seal.is_some();
        self.view.current = None;
        self.view.context(&plan.base, plan.intended.range);
        self.plan = Some(plan);
        self.draft = None;
    }
    fn pause(&mut self) {
        self.draft = None;
        self.view.reason = Some(Error::Manual);
        self.view.stage = Stage::Paused;
    }
    fn detached(&mut self, error: Error) {
        self.draft = None;
        self.view.reason = Some(error);
        self.view.stage = Stage::Detached;
    }
}
