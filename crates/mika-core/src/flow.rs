//! Visual commands. A definition has no runtime handles, credentials,
//! triggers, approvals, file paths from the picker, or previous task state.
use crate::demo::DemoStep;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
mod book;
pub(crate) use book::make_tables;
mod legacy;
mod monthly;
mod selection;
mod telegram;
pub use crate::flow_check::{validate_flow, CheckedFlow, FlowError, Port, Reason};
pub use book::{Head, Library, StoreError};
pub use legacy::{checked_legacy_steps, from_outline};
pub use monthly::{MonthlyPath, MonthlyRun};
pub use selection::SelectionPath;
pub use telegram::TelegramPath;
#[cfg(test)]
mod tests;

macro_rules! tags {
    ($name:ident { $($id:ident),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
        #[serde(rename_all="snake_case")]
        pub enum $name { $($id),+ }
    };
}
tags!(Kind {
    Month,
    Number,
    Switch,
    Text,
    List,
    Files,
    Folder,
    File,
    Selection,
    Window,
    Chat,
    Build
});
tags!(Job {
    Report,
    Verify,
    Save,
    Present,
    Shorten,
    Apply,
    Inspect,
    Scroll,
    Search,
    Read,
    Show,
    Sum,
    CheckBuild,
    ReadLog,
    DraftVoice,
    Send
});
tags!(Test {
    Available,
    Matches,
    NotEmpty,
    Complete,
    Found,
    Enabled
});
tags!(Signal {
    Build,
    Visible,
    Created
});
tags!(Effect {
    Read,
    Write,
    Input,
    Network,
    Send,
    Display,
    Question,
    Unverified
});

#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    pub id: u64,
    pub revision: u32,
}
impl Version {
    pub fn valid(self) -> bool {
        (1..=9_007_199_254_740_991).contains(&self.id) && self.revision > 0
    }
}

#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub version: Version,
    /// Child input ID -> parent input ID. No implicit access to the parent's scope.
    pub bindings: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Op {
    Do {
        job: Job,
        args: Vec<String>,
    },
    Element {
        step: DemoStep,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<crate::flow_repair::Anchor>,
        window: String,
        value: Option<String>,
    },
    Ask {
        input: String,
    },
    Check {
        input: String,
        test: Test,
    },
    Wait {
        input: String,
        seconds: u16,
        signal: Signal,
    },
    Repeat {
        job: Job,
        input: String,
        seconds: u16,
        limit: u16,
        until: Test,
    },
    Call {
        link: Link,
    },
    Parallel {
        lanes: Vec<Link>,
    },
    Legacy {
        key: String,
        index: u8,
        tool: String,
        args: Vec<String>,
    },
}
#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: String,
    pub label: String,
    pub op: Op,
    pub next: String,
    pub fallback: String,
}
#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Param {
    pub id: String,
    pub name: String,
    pub kind: Kind,
    pub preset: Option<String>,
}
#[derive(Debug, Clone, Eq, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FlowV1 {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documents: Option<Box<crate::document_flow::DocumentFlow>>,
    pub v: u8,
    pub name: String,
    pub phrase: String,
    pub no_search: bool,
    pub first: String,
    pub params: Vec<Param>,
    pub nodes: Vec<Node>,
}
impl FlowV1 {
    pub fn node(&self, id: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn param(&self, id: &str) -> Option<&Param> {
        self.params.iter().find(|p| p.id == id)
    }
}
impl Job {
    pub fn arguments(self) -> &'static [Kind] {
        use Kind::*;
        match self {
            Job::Report => &[Files, Month],
            Job::Verify => &[File, Month],
            Job::Save => &[Folder],
            Job::Present => &[],
            Job::Shorten | Job::Apply => &[Selection],
            Job::Inspect => &[Files],
            Job::Scroll | Job::Search => &[Window],
            Job::Read => &[File],
            Job::Show => &[Text],
            Job::Sum => &[List],
            Job::CheckBuild | Job::ReadLog => &[Build],
            Job::DraftVoice => &[Chat, Text],
            Job::Send => &[Chat],
        }
    }
    pub fn effects(self) -> &'static [Effect] {
        use Effect::*;
        match self {
            Job::Report
            | Job::Verify
            | Job::Shorten
            | Job::Inspect
            | Job::Read
            | Job::CheckBuild
            | Job::ReadLog
            | Job::DraftVoice => &[Read],
            Job::Save => &[Write],
            Job::Present | Job::Show => &[Display],
            Job::Apply => &[Input],
            Job::Scroll | Job::Search => &[Read, Input],
            Job::Sum => &[],
            Job::Send => &[Network, Send],
        }
    }
}
impl Op {
    pub fn effects(&self) -> &'static [Effect] {
        use Effect::*;
        match self {
            Op::Do { job, .. } | Op::Repeat { job, .. } => job.effects(),
            Op::Element { step, .. }
                if matches!(
                    step.target,
                    crate::demo::Target::Save
                        | crate::demo::Target::Export
                        | crate::demo::Target::SaveCopy
                ) =>
            {
                &[Read, Input, Write, Unverified]
            }
            Op::Element { .. } => &[Read, Input, Unverified],
            Op::Ask { .. } => &[Question],
            Op::Wait { .. } | Op::Check { .. } => &[Read],
            Op::Legacy { .. } | Op::Call { .. } | Op::Parallel { .. } => &[Unverified],
        }
    }
    pub fn links(&self) -> &[Link] {
        match self {
            Self::Call { link } => std::slice::from_ref(link),
            Self::Parallel { lanes } => lanes,
            _ => &[],
        }
    }
}
