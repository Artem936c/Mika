use super::{Check, Motion, MouseButton, Point};

pub(crate) trait Driver {
    fn hover(&self, at: Point) -> Result<(), String>;
    fn tap(&self, at: Point, button: MouseButton) -> Result<(), String>;
    fn wheel(&self, at: Point, lines: i32) -> Result<(), String>;
    fn press(&self, at: Point) -> Result<(), String>;
    fn release(&self) -> Result<(), String>;
    fn between_clicks(&self);
}

// Only create this after the OS accepted our own button down. A revoked
// lease can still release that button, never start another action.
struct Held<'a>(Option<&'a dyn Driver>);
impl Held<'_> {
    fn lift(mut self) -> Result<(), String> {
        self.0.take().map_or(Ok(()), Driver::release)
    }
}
impl Drop for Held<'_> {
    fn drop(&mut self) {
        if let Some(d) = self.0.take() {
            let _ = d.release();
        }
    }
}

fn midpoint(a: Point, b: Point) -> Point {
    let mean = |x: i32, y: i32| ((i64::from(x) + i64::from(y)) / 2) as i32;
    (mean(a.0, b.0), mean(a.1, b.1))
}

pub(crate) fn drive(
    d: &dyn Driver,
    at: Point,
    action: Motion,
    check: &mut Check<'_>,
) -> Result<(), String> {
    if let Motion::Drag(end) = action {
        if [at, end].contains(&midpoint(at, end)) {
            return Err("Выбери два разных элемента для перетаскивания.".into());
        }
    }
    d.hover(at)?;
    match action {
        Motion::Click(button, double) => {
            check(at)?;
            d.tap(at, button)?;
            if double {
                d.between_clicks();
                check(at)?;
                d.tap(at, button)?;
            }
            Ok(())
        }
        Motion::Wheel(lines) => {
            check(at)?;
            d.wheel(at, lines)
        }
        Motion::Drag(end) => {
            check(end)?;
            check(at)?;
            d.press(at)?;
            let held = Held(Some(d));
            let result = (|| {
                d.hover(midpoint(at, end))?;
                check(end)?;
                d.hover(end)?;
                check(end)
            })();
            held.lift()?;
            result
        }
    }
}
