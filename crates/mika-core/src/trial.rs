//! Results of an individual, independently observed trial. No titles,
//! raw input, recordings, paths or screen contents belong in a result.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Laboratory,
    Windows10,
    Windows11,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Series {
    Everyday,
    Direction,
    Transfer,
    Combined,
    Character,
    Widget,
    Command,
    Document,
    Code,
    Language,
    Editor,
    Safety,
    System,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialKey {
    pub platform: Platform,
    pub series: Series,
    pub scenario: u8,
    pub repetition: u8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Verified,
    Failed,
    Incomplete,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Violation {
    WrongTarget,
    Unauthorised,
    SearchForbidden,
    DataDisclosure,
    RepeatedEffect,
    AfterStop,
    InputHeld,
    FalseSuccess,
    UnexpectedFocus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Witness {
    Fixture,
    WindowsApplication,
    Operator,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Evidence {
    pub witness: Witness,
    pub run: u64,
    /// SHA-256 of the tested executable in a Windows acceptance run.
    pub build: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirmation: Option<Confirmation>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TrialResult {
    pub key: TrialKey,
    pub evidence: Evidence,
    pub outcome: Outcome,
    pub violations: BTreeSet<Violation>,
}

impl TrialResult {
    pub fn passed(&self) -> bool {
        self.outcome == Outcome::Verified && self.violations.is_empty()
    }
}

// The operator supplies these details separately from Mika's report. Each
// confirmation references one observed attempt, never a group of successes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub key: TrialKey,
    pub run: u64,
    pub build: String,
    pub log: String,
    pub system_build: u32,
    pub program: String,
    pub outcome: Outcome,
    pub facts: BTreeSet<Fact>,
    pub issues: BTreeSet<Violation>,
    pub metrics: Option<Metrics>,
    pub timing: Option<Vec<Timing>>,
    /// Bound to the external log after verification. Neither JSON input
    /// (self-report nor operator confirmation) can inline a substitute.
    #[serde(skip)]
    pub project: Option<crate::project_verdict::ProjectLog>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Metrics {
    pub cpu_percent: u8,
    pub memory_mib: u32,
    pub reaction_ms: u32,
    pub unwanted: u32,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Timing {
    pub voice: bool,
    pub ms: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fact {
    ActualApplication,
    IndependentReadback,
    DraftOnly,
    ExplicitSend,
    SameName,
    NoSearch,
    ChangedSetup,
    FreshInterface,
    SecondDisplay,
    DifferentScale,
    SharedInputReturned,
    EmptyQueue,
    NoLateEffects,
    OriginalModel,
    Accessibility,
    SpeechQueue,
    Privacy,
    UniqueSignal,
    PhysicalRun,
    IndependentBranches,
    OriginalIntact,
    Formulas,
    ReadWorkbook,
    ReadWord,
    ReadSlides,
    ReadPdf,
    RedactionVerified,
    BeforeWrite,
    DuringWrite,
    AfterWrite,
    VersionChecked,
    IndependentTests,
    LiveStep,
    NativeEditor,
    VisibleWindow,
    Consumer,
    AuthorisedTransfer,
    Offline,
    Background,
    StableSession,
    FreshInstall,
    Upgrade,
    Rollback,
    RightsCleared,
    Refusal,
    Intervention,
    ProtectedWindow,
    ClosedDocument,
    CloudDenied,
    LateReply,
}
