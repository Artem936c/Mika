//! Live desk cards. Only the two reference providers have network access.
//! No personal question, amount, card title or source data goes to a model.
mod climate;
mod exchange;
pub mod load;
pub mod player;
mod source;
pub use climate::*;
pub use exchange::*;
use serde::Serialize;
pub use source::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LiveError {
    Input,
    NoSource,
    NoCity,
    NoHour,
    AmbiguousTime,
    Stale,
    Disabled,
    Offline,
    Changed,
    Busy,
    Blocked,
    UnknownCurrency,
    Range,
}

pub type Result<T> = std::result::Result<T, LiveError>;

/// Clock adjustments, missing permission or a failed refresh invalidate
/// alarms, even when a dated snapshot is still useful on screen.
pub fn fresh(received: i64, now: i64, ttl: i64) -> bool {
    received > 0 && now >= received && now - received <= ttl
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod player_tests;

#[cfg(test)]
mod load_tests;
