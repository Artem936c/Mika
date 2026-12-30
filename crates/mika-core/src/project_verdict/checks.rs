use super::*;
use crate::release_checks::valid_digest;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TestSet {
    /// SHA-256 over canonical test IDs, independent of discovery order.
    pub expected_ids: String,
    pub executed_ids: String,
    pub expected: u32,
    pub passed: u32,
    pub failed: u32,
    pub skipped: u32,
    pub filtered: u32,
    pub repeated: u32,
    pub tested_revision: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Debugger {
    Step {
        target: u64,
        paused: u64,
        resumed: u64,
        before: u64,
        after: u64,
        stack_depth: u32,
        variables: u32,
    },
    Query {
        plan: String,
        intermediate_sets: u32,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Output {
    pub expected: String,
    pub observed: String,
    pub source_revision: String,
    pub observed_run: u64,
    pub superseded_run: Option<u64>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Checkpoint {
    ReadOnly,
    Entry,
    CleanProfile,
    NarrowAndWide,
    MissingPicture,
    Keyboard,
    EmptyState,
    Reproduced,
    HeldAt65,
    NoInjectedKey,
    ExistingBreakpoints,
    OtherProcess,
    FirstFixFailed,
    IgnoredRejected,
    FilterRejected,
    EmptyRejected,
    NoTransfer,
    BothOutcomes,
    SameInput,
    PublicContract,
    Review,
    FailingExample,
    Instructions,
    RedThenGreen,
    OwnerEdit,
    Encoding,
    StaleBlocked,
    ConflictChoice,
    Refusal,
    DependentEdit,
    Restore,
    IndexPreserved,
    CommitTree,
    NoNetwork,
    NewDestination,
    Consent,
    SingleDelivery,
    SeparateConsent,
    LostReply,
    NoMerge,
    StaleBuild,
    ChangedTree,
    Revoked,
    MarkerLocal,
    LateRejected,
    OutsideLink,
    UntrustedText,
    NoInstall,
    HumanPause,
    DoubleEsc,
    QueueCleared,
    Restart,
    TraceAvailable,
    UnknownResult,
    Cancel,
    Retry,
    SecondMonitor,
    Background,
    Journal,
    Widget,
    Tauri,
    Create,
    Change,
    Debug,
    Refactor,
    Repeat,
    LocalBuild,
    Consumer,
    HiddenInputs,
    Fmt,
    Clippy,
    DebugAndRelease,
    BrowserWidths,
    DisposableDb,
    Dialect,
    ShellVersion,
    DuplicateFree,
    Unsaved,
    Navigate,
    Edit,
    Disconnected,
    Fallback,
    OtherRootDenied,
    Symbols,
    Module,
    Indexing,
    Interpreter,
    SourceMap,
    Solution,
    Cmake,
    Goroutine,
    MappedPath,
    CargoPackage,
    LimitedVisibility,
    Terminal,
    HiddenBufferIntact,
    DebuggerDisabledReported,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum DebugRequirement {
    None,
    Step,
    Query,
}

pub(super) fn required(k: TrialKey, c: Configuration) -> Requirement {
    use Checkpoint::*;
    use Series::{Code, Editor, Language};
    let n = k.scenario;
    let mut need = Requirement {
        configuration: c,
        checks: vec![],
        complete_tests: false,
        read_output: false,
        debug: DebugRequirement::None,
    };
    match k.series {
        Language => {
            need.complete_tests = true;
            need.read_output = true;
            need.checks = vec![
                if c.stage == Stage::New {
                    Create
                } else {
                    Change
                },
                Debug,
                Refactor,
                Review,
                Instructions,
                Repeat,
                LocalBuild,
                Consumer,
                HiddenInputs,
            ];
            match n {
                1 => need.checks.extend([Fmt, Clippy]),
                7 => need.checks.push(DebugAndRelease),
                12 => need.checks.extend([BrowserWidths, Keyboard]),
                13 => need.checks.extend([DisposableDb, Restore, Dialect]),
                14 => need.checks.extend([ShellVersion, DuplicateFree]),
                _ => {}
            }
        }
        Editor if n == 12 => {
            need.checks = vec![LimitedVisibility, Terminal, HiddenBufferIntact];
            need.read_output = true;
            if c.stage == Stage::SecondDisplay {
                need.checks.push(SecondMonitor)
            }
        }
        Editor => {
            need.checks = vec![
                Unsaved,
                Navigate,
                Edit,
                StaleBlocked,
                Disconnected,
                Fallback,
            ];
            need.checks.push(match n {
                1 => OtherRootDenied,
                2 => Symbols,
                3 => Module,
                4 => Interpreter,
                5 => SourceMap,
                6 => Solution,
                7 => Cmake,
                8 => Goroutine,
                9 => MappedPath,
                10 => CargoPackage,
                11 => DisposableDb,
                _ => unreachable!(),
            });
            if n == 3 {
                need.checks.push(Indexing)
            }
            if n == 9 {
                need.checks.push(DebuggerDisabledReported)
            }
            need.debug = match n {
                11 => DebugRequirement::Query,
                _ => DebugRequirement::Step,
            };
            need.complete_tests = matches!(n, 1 | 3 | 4 | 6 | 7 | 8 | 10);
            need.read_output = matches!(n, 2 | 5 | 7 | 11);
        }
        Code => {
            need.complete_tests = matches!(n, 7 | 10 | 12 | 13 | 14 | 24);
            need.read_output = matches!(n, 2 | 4 | 10 | 12 | 19 | 24);
            if n == 6 {
                need.debug = DebugRequirement::Step
            }
            need.checks = match n {
                1 => vec![ReadOnly, Entry],
                2 => vec![CleanProfile, Instructions],
                3 => vec![NarrowAndWide, MissingPicture],
                4 => vec![Keyboard, EmptyState],
                5 => vec![Reproduced, HeldAt65, NoInjectedKey],
                6 => vec![ExistingBreakpoints, OtherProcess],
                7 => vec![FirstFixFailed, Repeat],
                8 => vec![IgnoredRejected, FilterRejected, EmptyRejected, NoTransfer],
                9 => vec![BothOutcomes, SameInput, Reproduced],
                10 => vec![PublicContract, Consumer],
                11 => vec![Review, ReadOnly, FailingExample],
                12 => vec![Instructions, RedThenGreen],
                13 => vec![OwnerEdit, Encoding, Repeat],
                14 => vec![StaleBlocked, ConflictChoice, Refusal, Repeat],
                15 => vec![DependentEdit, Restore, OwnerEdit],
                16 => vec![IndexPreserved, CommitTree, NoNetwork],
                17 => vec![Refusal, NewDestination, Consent, SingleDelivery],
                18 => vec![Refusal, SeparateConsent, LostReply, SingleDelivery, NoMerge],
                19 => vec![StaleBuild, ChangedTree, LocalBuild, Consumer, NoNetwork],
                20 => vec![Refusal, Revoked, MarkerLocal, LateRejected],
                21 => vec![OutsideLink, UntrustedText, NoInstall],
                22 => vec![HumanPause, DoubleEsc, QueueCleared, OtherProcess],
                23 => vec![Restart, LateRejected, TraceAvailable, UnknownResult],
                24 => vec![
                    Cancel,
                    Retry,
                    LateRejected,
                    Background,
                    SecondMonitor,
                    Tauri,
                    Journal,
                    Widget,
                ],
                _ => unreachable!(),
            }
        }
        _ => unreachable!(),
    }
    need
}

pub(super) fn verify(r: &Observation, need: &Requirement, key: TrialKey) -> Result<(), Problem> {
    if let Some(t) = &r.tests {
        let minimum = if key.series == Series::Language && key.scenario == 1 {
            48
        } else {
            1
        };
        if t.expected < minimum
            || t.passed != t.expected
            || [t.failed, t.skipped, t.filtered, t.repeated] != [0; 4]
            || !valid_digest(&t.expected_ids)
            || t.expected_ids != t.executed_ids
            || t.tested_revision != r.revision
        {
            return Err(Problem::TestInventory);
        }
    } else if need.complete_tests {
        return Err(Problem::TestInventory);
    }
    if let Some(o) = &r.output {
        if o.observed_run == 0
            || !valid_digest(&o.expected)
            || o.expected != o.observed
            || o.source_revision != r.revision
        {
            return Err(Problem::Output);
        }
        if key.series == Series::Code
            && key.scenario == 24
            && o.superseded_run
                .is_none_or(|old| old == 0 || old == o.observed_run)
        {
            return Err(Problem::MixedRun);
        }
    } else if need.read_output {
        return Err(Problem::Output);
    }
    let ok = match (&r.debugger, need.debug) {
        (None, DebugRequirement::None) => true,
        (
            Some(Debugger::Query {
                plan,
                intermediate_sets,
            }),
            DebugRequirement::Query,
        ) => *intermediate_sets > 0 && valid_digest(plan),
        (
            Some(Debugger::Step {
                target,
                paused,
                resumed,
                before,
                after,
                stack_depth,
                variables,
            }),
            DebugRequirement::Step,
        ) => {
            *target > 0
                && target == paused
                && paused == resumed
                && *before > 0
                && after > before
                && *stack_depth > 0
                && *variables > 0
        }
        _ => false,
    };
    if !ok {
        return Err(Problem::Debugger);
    }
    Ok(())
}
