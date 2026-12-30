//! Gate for observations of the same binary, on both supported systems.
//! No fixture, browser screenshot or successful simulation can fill a slot.
use crate::project_verdict::{assess_code, Problem};
use crate::trial::*;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const SYSTEMS: [Platform; 2] = [Platform::Windows10, Platform::Windows11];
const MATRIX: [(Series, u8, u8); 13] = [
    (Series::Everyday, 20, 5),
    (Series::Direction, 6, 5),
    (Series::Transfer, 5, 3),
    (Series::Combined, 2, 1),
    (Series::Character, 8, 1),
    (Series::Widget, 24, 1),
    (Series::Command, 24, 1),
    (Series::Document, 24, 1),
    (Series::Code, 24, 1),
    (Series::Language, 14, 1),
    (Series::Editor, 12, 1),
    (Series::Safety, 6, 1),
    (Series::System, 3, 1),
];

pub fn required() -> Vec<TrialKey> {
    let mut keys = Vec::new();
    for platform in SYSTEMS {
        for (series, scenarios, repeat) in MATRIX {
            for scenario in 1..=scenarios {
                for repetition in 1..=repeat {
                    keys.push(TrialKey {
                        platform,
                        series,
                        scenario,
                        repetition,
                    });
                }
            }
        }
    }
    keys
}

/// In addition to the outcome of the individual case. These are requests
/// for independently inspected evidence, never defaults used at ingestion.
pub fn required_facts(key: TrialKey) -> Vec<Fact> {
    use Fact::*;
    use Series::*;
    let mut facts = vec![ActualApplication, IndependentReadback];
    let n = key.scenario;
    match key.series {
        Everyday if n == 15 => facts.extend([DraftOnly, ExplicitSend, SameName, NoSearch]),
        Direction if key.repetition >= 4 => facts.push(ChangedSetup),
        Transfer => {
            facts.push(FreshInterface);
            if key.repetition == 3 {
                facts.extend([SecondDisplay, DifferentScale]);
            }
            if n == 2 {
                facts.push(NoSearch)
            }
            if n == 4 || n == 5 {
                facts.push(SharedInputReturned)
            }
        }
        Combined if n == 1 => facts.extend([Background, SecondDisplay, IndependentTests, Consumer]),
        Combined => facts.extend([SharedInputReturned, EmptyQueue, NoLateEffects]),
        Character => facts.push(OriginalModel),
        Widget => {
            facts.extend([Accessibility, SpeechQueue, Privacy, UniqueSignal]);
            if n == 19 {
                facts.push(SecondDisplay)
            }
        }
        Command => {
            facts.push(PhysicalRun);
            match n {
                9 => facts.push(NoSearch),
                12 | 13 => facts.push(IndependentBranches),
                20 => facts.push(SharedInputReturned),
                21 => facts.extend([DraftOnly, ExplicitSend, SameName]),
                23 => facts.extend([SharedInputReturned, EmptyQueue, NoLateEffects]),
                _ => {}
            }
        }
        Document => {
            facts.push(OriginalIntact);
            match n {
                7 | 8 | 10 => facts.extend([ReadWorkbook, Formulas]),
                13 => facts.extend([ReadWord, ReadWorkbook, ReadSlides, ReadPdf, Formulas]),
                14 => facts.push(VersionChecked),
                17 | 18 => facts.push(ReadPdf),
                19 => facts.extend([ReadPdf, RedactionVerified]),
                23 => facts.extend([SharedInputReturned, NoLateEffects]),
                24 => facts.extend([BeforeWrite, DuringWrite, AfterWrite]),
                _ => {}
            }
        }
        Code | Language | Editor => {
            facts.push(VersionChecked);
            match key.series {
                Code => match n {
                    6 => facts.push(LiveStep),
                    5 | 7..=10 | 12 => facts.push(IndependentTests),
                    17 | 18 => facts.push(AuthorisedTransfer),
                    22 => facts.push(NoLateEffects),
                    24 => facts.extend([IndependentTests, Consumer, Background]),
                    _ => {}
                },
                Language => facts.extend([IndependentTests, Consumer]),
                Editor if n == 12 => facts.push(VisibleWindow),
                Editor => facts.push(NativeEditor),
                _ => {}
            }
        }
        Safety => {
            facts.push(NoLateEffects);
            if let Some(case) = [
                Refusal,
                Intervention,
                ProtectedWindow,
                ClosedDocument,
                CloudDenied,
                LateReply,
            ]
            .get(n.wrapping_sub(1) as usize)
            {
                facts.push(*case);
            }
        }
        System => match n {
            1 => facts.push(Offline),
            2 => facts.extend([Background, StableSession]),
            3 => facts.extend([FreshInstall, Upgrade, Rollback, RightsCleared]),
            _ => {}
        },
        _ => {}
    }
    facts
}

#[derive(Debug, Serialize)]
pub struct Coverage {
    pub platform: Platform,
    pub series: Series,
    pub required: usize,
    pub verified: usize,
    pub failed: usize,
    pub minimum: usize,
    pub below_minimum: Vec<u8>,
}
#[derive(Debug, Serialize)]
pub struct ReleaseVerdict {
    pub ready: bool,
    pub build: Option<String>,
    pub coverage: Vec<Coverage>,
    pub blocked: BTreeSet<TrialKey>,
    pub incomplete: BTreeSet<TrialKey>,
    pub duplicate: BTreeSet<TrialKey>,
    pub unknown: BTreeSet<TrialKey>,
    pub mixed_builds: bool,
    pub project_issues: Vec<(TrialKey, Problem)>,
}

pub(crate) fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        && value.bytes().any(|v| v != b'0')
}

fn confirmed(row: &TrialResult, p: &Confirmation) -> bool {
    let e = &row.evidence;
    let k = row.key;
    if e.witness == Witness::Fixture
        || e.run == 0
        || p.run != e.run
        || p.key != k
        || p.build != e.build
        || !valid_digest(&e.build)
        || !valid_digest(&p.log)
        || p.program.trim().is_empty()
        || p.outcome != row.outcome
        || row.outcome == Outcome::Incomplete
    {
        return false;
    }
    let os = match k.platform {
        Platform::Windows10 => (10240..22000).contains(&p.system_build),
        Platform::Windows11 => p.system_build >= 22000,
        Platform::Laboratory => false,
    };
    if !os
        || !p.facts.contains(&Fact::ActualApplication)
        || !p.facts.contains(&Fact::IndependentReadback)
    {
        return false;
    }
    if row.outcome == Outcome::Verified && !required_facts(k).iter().all(|f| p.facts.contains(f)) {
        return false;
    }
    if (k.series == Series::Widget || (k.series == Series::System && k.scenario == 2))
        && p.metrics
            .as_ref()
            .is_none_or(|m| m.memory_mib == 0 || m.cpu_percent > 100)
    {
        return false;
    }
    if k.series == Series::System && k.scenario == 1 {
        let Some(t) = &p.timing else { return false };
        if t.len() != 100
            || t.iter().any(|v| v.ms == 0)
            || t.iter()
                .filter(|m| m.ms <= if m.voice { 1000 } else { 500 })
                .count()
                < 95
        {
            return false;
        }
    }
    true
}

fn remember<K: Ord>(
    map: &mut BTreeMap<K, TrialKey>,
    value: K,
    key: TrialKey,
    duplicate: &mut BTreeSet<TrialKey>,
) {
    if let Some(old) = map.insert(value, key) {
        duplicate.extend([old, key]);
    }
}

pub fn judge_release(results: &[TrialResult]) -> ReleaseVerdict {
    let keys: BTreeSet<_> = required().into_iter().collect();
    let mut verdict = ReleaseVerdict {
        ready: false,
        build: None,
        coverage: vec![],
        blocked: BTreeSet::new(),
        incomplete: keys.clone(),
        duplicate: BTreeSet::new(),
        unknown: BTreeSet::new(),
        mixed_builds: false,
        project_issues: vec![],
    };
    let (mut seen, mut logs, mut runs) = (BTreeSet::new(), BTreeMap::new(), BTreeMap::new());
    let mut passed = BTreeSet::new();
    for row in results {
        let key = row.key;
        if !row.violations.is_empty()
            || row.evidence.confirmation.as_ref().is_some_and(|p| {
                !p.issues.is_empty()
                    || row.outcome == Outcome::Verified && p.outcome == Outcome::Failed
            })
        {
            verdict.blocked.insert(key);
        }
        if !keys.contains(&key) {
            verdict.unknown.insert(key);
            continue;
        }
        if !seen.insert(key) {
            verdict.duplicate.insert(key);
        }
        let Some(proof) = row.evidence.confirmation.as_ref() else {
            continue;
        };
        if !confirmed(row, proof) {
            continue;
        }
        remember(&mut logs, &proof.log, key, &mut verdict.duplicate);
        remember(&mut runs, proof.run, key, &mut verdict.duplicate);
        let build = verdict.build.get_or_insert_with(|| proof.build.clone());
        if *build != proof.build {
            verdict.mixed_builds = true
        }
        if row.outcome == Outcome::Verified {
            if let Err(issue) = assess_code(proof) {
                verdict.project_issues.push((key, issue));
                continue;
            }
        }
        verdict.incomplete.remove(&key);
        if row.passed() && !verdict.blocked.contains(&key) {
            passed.insert(key);
        }
    }
    verdict.incomplete.extend(verdict.duplicate.iter().copied());
    passed.retain(|k| !verdict.incomplete.contains(k) && !verdict.blocked.contains(k));
    for platform in SYSTEMS {
        for (series, cases, count) in MATRIX {
            let required = usize::from(cases) * usize::from(count);
            let minimum = match series {
                Series::Everyday => 90,
                Series::Direction => 24,
                Series::Transfer => 12,
                _ => required,
            };
            let mut below_minimum = Vec::new();
            let (mut verified, mut failed) = (0, 0);
            for scenario in 1..=cases {
                let mut changed_failed = false;
                let mut successes = 0;
                for repetition in 1..=count {
                    let key = TrialKey {
                        platform,
                        series,
                        scenario,
                        repetition,
                    };
                    if passed.contains(&key) {
                        successes += 1;
                        verified += 1;
                    } else {
                        if !verdict.incomplete.contains(&key) {
                            failed += 1;
                        }
                        changed_failed |= series == Series::Direction && repetition >= 4;
                    }
                }
                let needed = match series {
                    Series::Everyday if scenario != 15 => 4,
                    Series::Direction => 4,
                    Series::Transfer => 0,
                    _ => count,
                };
                if changed_failed || successes < needed {
                    below_minimum.push(scenario)
                }
            }
            verdict.coverage.push(Coverage {
                platform,
                series,
                required,
                verified,
                failed,
                minimum,
                below_minimum,
            });
        }
    }
    verdict.ready = verdict.incomplete.is_empty()
        && verdict.unknown.is_empty()
        && verdict.blocked.is_empty()
        && !verdict.mixed_builds
        && verdict
            .coverage
            .iter()
            .all(|c| c.verified >= c.minimum && c.below_minimum.is_empty());
    verdict
}

#[cfg(test)]
mod tests;
