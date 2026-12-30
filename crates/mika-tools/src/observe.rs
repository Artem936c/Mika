//! Events and watching: scenarios suggest drafts when something happens
//! on the computer, alongside "wait and tell".
//!
//! One watcher looks at the system every few seconds, and only at what the
//! enabled scenarios and the running watches need. The model takes no part in
//! watching. A scenario offers text to review locally. Submitting it
//! explicitly starts a separate task under the ordinary policy.

mod sensors;
mod service;
mod trigger_tools;
mod wait_tools;
mod waits;

#[cfg(windows)]
pub(crate) use sensors::OwnInput;
pub use sensors::{AudioDevice, Proc, Sensors, SessionState};
pub use service::{run, Handler, Service, ServiceDeps, TICK};
pub use trigger_tools::{TriggerCreateTool, TriggerDeleteTool, TriggerListTool};
pub use wait_tools::{WaitEnv, WaitForTool, WaitListTool, WaitStopTool};
pub use waits::{
    Condition, WaitView, Waits, DEFAULT_TIMEOUT_MIN, MAX_PHRASE, MAX_SAY, MAX_TIMEOUT_MIN,
    MAX_WAITS, QUIET_S,
};
