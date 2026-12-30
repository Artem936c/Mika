use super::{wire::Reply, Document, Target};
use crate::project_debug::{eligible, Direction, Trace};
use crate::project_snapshot::{ide_visible, Overview, Reason};
use mika_core::ide_session::Configuration;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Failure {
    Busy,
    Revoked,
    Changed,
    Expired,
    WrongEditor,
    WindowError,
    WindowDisabled,
    Unsupported,
    Unverified,
    Restricted,
    Invalid,
    Private,
    Closed,
    Unknown,
}

impl From<Reason> for Failure {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::Busy => Self::Busy,
            Reason::Revoked => Self::Revoked,
            Reason::Private => Self::Private,
            Reason::Conflict | Reason::Changed => Self::Changed,
            Reason::TooLarge | Reason::Unsupported | Reason::Limit => Self::Unsupported,
            _ => Self::Restricted,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Pairing,
    Active,
    Changed,
    Closed,
    Unknown,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostic {
    pub line: u32,
    pub error: bool,
    pub message: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Hint {
    pub line: u32,
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Stack {
    pub pid: u32,
    pub frames: Vec<Hint>,
}

#[derive(Clone, Serialize)]
pub struct Proposal {
    pub id: String,
    pub before: String,
    pub after: String,
    pub old_hash: String,
    pub new_hash: String,
}

#[derive(Clone, Serialize)]
pub struct View {
    pub document: Document,
    pub selected: String,
    pub truncated: bool,
    pub line: u32,
    pub line_count: u32,
    pub diagnostics: Vec<Diagnostic>,
    pub tests: Vec<Hint>,
    pub stack: Option<Stack>,
    pub symbols: Vec<Hint>,
    pub configurations: Vec<Configuration>,
    pub dialect: Option<String>,
    pub paused_line: Option<u32>,
    pub proposal: Option<Proposal>,
    pub debug_possible: bool,
    pub debug: Option<Trace>,
}

#[derive(Serialize)]
pub struct Invitation {
    pub id: String,
    pub code: String,
}

#[derive(Clone, Serialize)]
pub struct Status {
    pub phase: Phase,
    pub view: Option<View>,
    pub reason: Option<Failure>,
}

impl Status {
    pub(super) fn empty(phase: Phase) -> Self {
        Self {
            phase,
            view: None,
            reason: None,
        }
    }
}

#[derive(Serialize)]
pub struct Outcome {
    pub status: Status,
    pub report: Option<Overview>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Read,
    Import,
    Reveal { line: u32 },
    Offer,
    Apply { proposal: String },
    PrepareDebug,
    StartDebug { id: String },
    StepDebug { id: String, step: Direction },
    StopDebug { id: String },
}

fn offset(text: &str, units: u32) -> Result<usize, Failure> {
    let mut left = units;
    for (byte, c) in text.char_indices() {
        if left == 0 {
            return Ok(byte);
        }
        left = left
            .checked_sub(c.len_utf16() as u32)
            .ok_or(Failure::Invalid)?;
    }
    (left == 0).then_some(text.len()).ok_or(Failure::Invalid)
}

pub(super) fn selection(text: &str, [start, end]: [u32; 2]) -> Result<&str, Failure> {
    text.get(offset(text, start)?..offset(text, end)?)
        .ok_or(Failure::Invalid)
}

pub(super) fn replacement<'a>(
    text: &str,
    range: [u32; 2],
    candidate: &'a str,
) -> Result<&'a str, Failure> {
    let start = offset(text, range[0])?;
    let end = offset(text, range[1])?;
    let after = candidate
        .strip_prefix(&text[..start])
        .and_then(|part| part.strip_suffix(&text[end..]))
        .ok_or(Failure::Unverified)?;
    if start >= end
        || after == &text[start..end]
        || after.encode_utf16().count() > 8192
        || (!after.is_empty() && !ide_visible(after))
    {
        return Err(Failure::Unverified);
    }
    Ok(after)
}

pub(super) struct Observed {
    pub view: View,
    pub text: String,
}

impl Observed {
    pub fn read(target: &Target, document: Document, reply: Reply) -> Result<Self, Failure> {
        let text = reply.text.ok_or(Failure::Invalid)?;
        let (_, version) = target.encode(&text)?;
        if !document.dirty && version != target.disk {
            return Err(Failure::Changed);
        }
        let selected = selection(&text, document.selection)?;
        if !selected.is_empty() && !ide_visible(selected) {
            return Err(Failure::Private);
        }
        let truncated = selected.encode_utf16().count() > 8192;
        let selected = if truncated {
            selected.chars().take(4096).collect()
        } else {
            selected.to_owned()
        };
        let line = |s: &str| 1 + s.matches('\n').count() as u32;
        let start = offset(&text, document.selection[0])?;
        let line_count = line(&text);
        let line = line(&text[..start]);
        if reply.diagnostics.len() > 32
            || reply.tests.len() > 32
            || reply.symbols.len() > 32
            || reply.configurations.len() > 12
        {
            return Err(Failure::Invalid);
        }
        if let Some(solution) = &document.identity.solution {
            if [
                &solution.configuration,
                &solution.platform,
                &solution.project_configuration,
                &solution.project_platform,
            ]
            .into_iter()
            .any(|s| !ide_visible(s))
            {
                return Err(Failure::Private);
            }
        }
        let valid_hint = |hint: &Hint| {
            (1..=line_count).contains(&hint.line)
                && hint.name.len() <= 512
                && ide_visible(&hint.name)
        };
        let approved_config =
            |c: &Configuration| c.valid() && ide_visible(&c.name) && ide_visible(&c.kind);
        let platform = document.identity.jetbrains.as_ref();
        if platform.is_some_and(|jb| {
            jb.module.as_ref().is_some_and(|name| !ide_visible(name))
                || jb
                    .configuration
                    .as_ref()
                    .is_some_and(|c| !approved_config(c))
        }) {
            return Err(Failure::Private);
        }
        if (!reply.symbols.is_empty() || (platform.is_some() && !reply.tests.is_empty()))
            && (!document.can_show_symbols() || !reply.symbols.iter().all(valid_hint))
        {
            return Err(Failure::Invalid);
        }
        if !reply.configurations.is_empty()
            && (!platform.is_some_and(|jb| jb.module.is_some())
                || !document
                    .environment
                    .as_ref()
                    .is_some_and(|env| !env.indexing)
                || !reply.configurations.iter().all(approved_config))
        {
            return Err(Failure::Invalid);
        }
        if reply.dialect.as_ref().is_some_and(|name| {
            !document.can_show_dialect()
                || name.len() > 100
                || !ide_visible(name)
                || name.chars().any(char::is_control)
        }) {
            return Err(Failure::Invalid);
        }
        if reply.paused_line.is_some() && !document.can_show_pause() {
            return Err(Failure::Invalid);
        }
        let paused_line = reply
            .paused_line
            .or_else(|| document.pause.as_ref().map(|pause| pause.line));
        if paused_line.is_some_and(|line| !(1..=line_count).contains(&line)) {
            return Err(Failure::Invalid);
        }
        if let Some(stack) = &reply.stack {
            let process = document.identity.solution.as_ref().and_then(|s| s.process);
            if document.dirty
                || stack.pid == 0
                || process != Some(stack.pid)
                || !(1..=12).contains(&stack.frames.len())
                || !stack.frames.iter().all(valid_hint)
            {
                return Err(Failure::Invalid);
            }
        }
        let diagnostics = reply
            .diagnostics
            .into_iter()
            .filter(|d| {
                document.features.diagnostics
                    && (1..=line_count).contains(&d.line)
                    && d.message.len() <= 2048
                    && ide_visible(&d.message)
            })
            .collect();
        let tests = reply.tests.into_iter().filter(valid_hint).collect();
        let view = View {
            debug_possible: paused_line.is_none() && eligible(target, &document),
            debug: None,
            document,
            selected,
            truncated,
            line,
            line_count,
            diagnostics,
            tests,
            stack: reply.stack,
            symbols: reply.symbols,
            configurations: reply.configurations,
            dialect: reply.dialect,
            paused_line,
            proposal: None,
        };
        Ok(Self { view, text })
    }
}
