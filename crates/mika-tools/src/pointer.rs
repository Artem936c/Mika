//! The check for an individual control belongs *after* moving the pointer.
//! Windows sends a real hover notification, which may rearrange a window.
use crate::sys::{MouseButton, Rect};
pub type Point = (i32, i32);
pub type Check<'a> = dyn FnMut(Point) -> Result<(), String> + 'a;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    Click(MouseButton, bool),
    Wheel(i32),
    Drag(Point),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit {
    pub point: Point,
    pub node: Option<(u32, Rect)>,
}
impl Hit {
    pub fn new(point: Point, node: Option<(u32, Rect)>) -> Self {
        Self { point, node }
    }
}

/// Ephemeral identity, compared by value on the input worker only. Never log
/// control names or put the evidence in an assistant prompt.
#[derive(PartialEq, Eq)]
pub struct Identity {
    pub(crate) path: Vec<i32>,
    pub(crate) bounds: Rect,
    pub(crate) name: String,
    pub(crate) role: i32,
}

#[cfg(any(windows, test))]
mod driver;
#[cfg(any(windows, test))]
pub(crate) use driver::{drive, Driver};

#[cfg(test)]
#[path = "pointer/tests.rs"]
mod tests;
