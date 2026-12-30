//! A single owned, approved copy of the reviewed JavaScript exercise.
//! No attach-by-PID, arbitrary path, breakpoint expression or evaluation.
use crate::document_probe::digest;
use mika_core::ide_session::Document;
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

const BEFORE: &str = "b3ec3de19b893d6a714cd34f846a8e5ba7181c21f2b282fb20c540f6dc95c2ac";
const AFTER: &str = "853a9c7cb2475a0c96bda1026a9836797162e5505fcc4a81cb5400a612c9e4b3";
const DRIVER: &str = include_str!("project_debug/inspector.mjs");

fn driver_digest() -> String {
    digest(DRIVER.as_bytes())
}

fn caller_line() -> u32 {
    DRIVER
        .lines()
        .position(|line| line.trim_start().starts_with("const ms = firstStop("))
        .expect("embedded JavaScript caller") as u32
        + 1
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Over,
    Into,
    Out,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub source: String,
    pub name: String,
    pub line: u32,
}

#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Locals {
    pub event: Option<String>,
    pub held: Option<bool>,
    pub previous: Option<i32>,
    pub ms: Option<i32>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stop {
    pid: u32,
    script: String,
    module: String,
    driver: String,
    build: String,
    breakpoint: String,
    bound: u32,
    frames: Vec<Frame>,
    locals: Locals,
    step: Option<Direction>,
    #[serde(default)]
    removed: bool,
}

#[derive(Clone)]
struct Binding {
    document: Document,
    pid: u32,
    build: String,
    pause: Option<Stop>,
}

fn gesture(line: u32) -> Frame {
    Frame {
        source: "gesture".into(),
        name: "firstStop".into(),
        line,
    }
}

fn caller(line: u32) -> Frame {
    Frame {
        source: "driver".into(),
        name: "runGesture".into(),
        line,
    }
}

fn expected_locals(ms: Option<i32>) -> Locals {
    Locals {
        event: Some("D65".into()),
        held: Some(true),
        previous: Some(0),
        ms,
    }
}

fn resolve_debug_target<'a>(run: &'a Binding, document: &Document) -> Option<&'a Stop> {
    let paused = run.pause.as_ref()?;
    let path = &document.identity.path;
    (run.document == *document
        && document.trusted
        && !document.dirty
        && document.pause.is_none()
        && path.file_name().is_some_and(|name| name == "gesture.mjs")
        && path.starts_with(&document.identity.root)
        && run.pid != 0
        && paused.pid == run.pid
        && paused.build == run.build
        && paused.module == BEFORE
        && paused.driver == driver_digest()
        && !paused.script.is_empty()
        && paused.script.len() <= 16
        && paused.script.bytes().all(|b| b.is_ascii_digit())
        && paused.breakpoint == format!("4:6:0:{}", paused.script)
        && paused.bound == 7
        && paused.step.is_none()
        && !paused.removed
        && paused.frames == [gesture(7), caller(caller_line())]
        && paused.locals == expected_locals(None))
    .then_some(paused)
}

impl Stop {
    fn confirms(&self, after: &Self, direction: Direction) -> bool {
        self.pid == after.pid
            && self.script == after.script
            && self.module == after.module
            && self.driver == after.driver
            && self.build == after.build
            && self.breakpoint == after.breakpoint
            && self.bound == after.bound
            && after.step == Some(direction)
            && after.removed
            && match direction {
                Direction::Out => {
                    after.frames == [caller(caller_line() + 1)] && after.locals == Locals::default()
                }
                Direction::Over | Direction::Into => {
                    after.frames == [gesture(8), caller(caller_line())]
                        && after.locals == expected_locals(Some(65))
                }
            }
    }
}

mod worker;

use crate::project_snapshot::{IdeTarget, ProjectReviews};
use parking_lot::Mutex;
use std::{path::PathBuf, sync::Arc};
use tokio_util::sync::CancellationToken;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Preparing,
    Ready,
    Starting,
    Paused,
    Stepping,
    Stopping,
    Done,
    Stopped,
    Unverified,
    Failed,
    Unknown,
}

impl Phase {
    fn final_state(self) -> bool {
        matches!(
            self,
            Self::Done | Self::Stopped | Self::Unverified | Self::Failed | Self::Unknown
        )
    }
}

#[derive(Clone, Serialize)]
pub struct Launch {
    pub program: PathBuf,
    pub sha256: String,
    pub build: String,
    pub driver: String,
    pub module: String,
    pub job: u64,
    pub bound: u32,
}

#[derive(Clone, Serialize)]
pub struct Position {
    pub frames: Vec<Frame>,
    pub locals: Locals,
}

impl From<&Stop> for Position {
    fn from(stop: &Stop) -> Self {
        Self {
            frames: stop.frames.clone(),
            locals: stop.locals.clone(),
        }
    }
}

#[derive(Clone, Serialize)]
pub struct Trace {
    pub id: String,
    pub phase: Phase,
    pub launch: Option<Launch>,
    pub pid: Option<u32>,
    pub hit: Option<Position>,
    pub direction: Option<Direction>,
    pub after: Option<Position>,
    pub removed: bool,
    pub exit: Option<i32>,
}

pub(crate) fn eligible(target: &IdeTarget, doc: &Document) -> bool {
    target.active()
        && target.editor.is_none()
        && target.disk == target.base
        && target.base.sha256 == BEFORE
        && target
            .path
            .file_name()
            .is_some_and(|name| name == "gesture.mjs")
        && doc.trusted
        && !doc.dirty
        && doc.pause.is_none()
        && doc.identity.root == target.root
        && doc.identity.path == target.path
        && !doc
            .identity
            .solution
            .as_ref()
            .is_some_and(|s| s.process.is_some())
}

/// Commands contain only a per-plan nonce and one of three step directions.
/// The worker retains the actual process, inspector session and proof.
pub(crate) struct DebugRun {
    document: Document,
    state: Arc<Mutex<Trace>>,
    stop: CancellationToken,
}

impl Drop for DebugRun {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

impl DebugRun {
    pub(crate) fn prepare(
        reviews: ProjectReviews,
        target: IdeTarget,
        document: Document,
        id: String,
    ) -> Option<Self> {
        if !eligible(&target, &document) {
            return None;
        }
        let state = Arc::new(Mutex::new(Trace {
            id,
            phase: Phase::Preparing,
            launch: None,
            pid: None,
            hit: None,
            direction: None,
            after: None,
            removed: false,
            exit: None,
        }));
        let stop = CancellationToken::new();
        let run = Self {
            document: document.clone(),
            state: state.clone(),
            stop: stop.clone(),
        };
        let worker = worker::Worker {
            reviews,
            target,
            document,
            state,
            stop,
        };
        // A large runtime fingerprint must not block editor heartbeats.
        tokio::task::spawn_blocking(move || worker.run());
        Some(run)
    }

    pub(crate) fn view(&self) -> Trace {
        self.state.lock().clone()
    }

    pub(crate) fn busy(&self) -> bool {
        // A child with no confirmed exit must never admit a second launch.
        let phase = self.state.lock().phase;
        !phase.final_state() || phase == Phase::Unknown
    }

    pub(crate) fn start(&self, id: &str, document: &Document) -> bool {
        let mut state = self.state.lock();
        if state.id != id
            || state.phase != Phase::Ready
            || self.document != *document
            || self.stop.is_cancelled()
        {
            return false;
        }
        state.phase = Phase::Starting;
        true
    }

    pub(crate) fn step(&self, id: &str, direction: Direction, document: &Document) -> bool {
        let mut state = self.state.lock();
        if state.id != id
            || state.phase != Phase::Paused
            || self.document != *document
            || self.stop.is_cancelled()
        {
            return false;
        }
        state.direction = Some(direction);
        state.phase = Phase::Stepping;
        true
    }

    pub(crate) fn stop(&self, id: &str) -> bool {
        let mut state = self.state.lock();
        if state.id != id || state.phase.final_state() {
            return false;
        }
        state.phase = Phase::Stopping;
        self.stop.cancel();
        true
    }
}
