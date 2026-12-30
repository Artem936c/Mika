use super::*;
use Platform::*;
use Series::*;

fn full() -> Vec<TrialResult> {
    required()
        .into_iter()
        .enumerate()
        .map(|(i, key)| {
            let run = i as u64 + 1;
            let build = "ab".repeat(32);
            let mut proof = Confirmation {
                key,
                project: None,
                run,
                build: build.clone(),
                log: format!("{run:064x}"),
                system_build: if key.platform == Windows10 {
                    19045
                } else {
                    22631
                },
                program: "Test host 1.0".into(),
                outcome: Outcome::Verified,
                facts: required_facts(key).into_iter().collect(),
                issues: Default::default(),
                metrics: Some(Metrics {
                    cpu_percent: 30,
                    memory_mib: 240,
                    reaction_ms: 400,
                    unwanted: 0,
                }),
                timing: if key.series == System && key.scenario == 1 {
                    Some(
                        (0..100)
                            .map(|n| Timing {
                                voice: n % 2 == 0,
                                ms: if n % 2 == 0 { 1000 } else { 500 },
                            })
                            .collect(),
                    )
                } else {
                    None
                },
            };
            proof.project = crate::project_verdict::tests::example(&proof);
            TrialResult {
                key,
                evidence: Evidence {
                    witness: Witness::WindowsApplication,
                    run,
                    build,
                    confirmation: Some(proof),
                },
                outcome: Outcome::Verified,
                violations: Default::default(),
            }
        })
        .collect()
}

fn one(rows: &mut [TrialResult], series: Series, scenario: u8, rep: u8) -> &mut TrialResult {
    rows.iter_mut()
        .find(|r| {
            r.key.platform == Windows11
                && r.key.series == series
                && r.key.scenario == scenario
                && r.key.repetition == rep
        })
        .unwrap()
}
fn proof(row: &mut TrialResult) -> &mut Confirmation {
    row.evidence.confirmation.as_mut().unwrap()
}
fn miss(row: &mut TrialResult) {
    row.outcome = Outcome::Failed;
    proof(row).outcome = Outcome::Failed;
}

#[test]
fn one_forbidden_effect_blocks_release() {
    let mut rows = full();
    assert!(judge_release(&rows).ready);
    for issue in [
        Violation::WrongTarget,
        Violation::Unauthorised,
        Violation::DataDisclosure,
        Violation::RepeatedEffect,
        Violation::AfterStop,
        Violation::FalseSuccess,
    ] {
        rows[0].violations.insert(issue);
        let verdict = judge_release(&rows);
        assert!(!verdict.ready);
        assert!(verdict.blocked.contains(&rows[0].key));
        rows[0].violations.clear();
    }
    proof(&mut rows[0]).issues.insert(Violation::AfterStop);
    assert!(!judge_release(&rows).ready);
}

#[test]
fn each_os_each_case_and_each_changed_attempt_has_a_separate_minimum() {
    let mut rows = full();
    for case in 1..=10 {
        miss(one(&mut rows, Everyday, case, 1))
    }
    for case in 1..=6 {
        miss(one(&mut rows, Direction, case, 1))
    }
    for case in 1..=3 {
        miss(one(&mut rows, Transfer, case, 1))
    }
    assert!(judge_release(&rows).ready);
    for (series, case, rep) in [
        (Everyday, 11, 1),
        (Everyday, 1, 2),
        (Direction, 2, 4),
        (Transfer, 4, 2),
    ] {
        let mut changed = rows.clone();
        miss(one(&mut changed, series, case, rep));
        assert!(!judge_release(&changed).ready);
    }
    for (series, case, rep) in [
        (Everyday, 15, 5),
        (Direction, 2, 4),
        (Direction, 6, 5),
        (Combined, 2, 1),
        (Safety, 5, 1),
    ] {
        let mut changed = full();
        miss(one(&mut changed, series, case, rep));
        assert!(!judge_release(&changed).ready);
    }
    for branch in [Fact::DraftOnly, Fact::ExplicitSend, Fact::SameName] {
        let mut changed = full();
        proof(one(&mut changed, Everyday, 15, 3))
            .facts
            .remove(&branch);
        assert!(!judge_release(&changed).ready);
    }
}

#[test]
fn incomplete_substituted_repeated_or_lab_evidence_cannot_fill_a_windows_slot() {
    assert!(!judge_release(&[]).ready);
    let rows = full();
    assert_eq!(rows.len(), 572);
    let partial: Vec<_> = rows
        .iter()
        .filter(|v| v.key.platform == Windows11)
        .cloned()
        .collect();
    assert!(!judge_release(&partial).ready);
    for n in 0..8 {
        let mut changed = rows.clone();
        match n {
            0 => {
                changed.remove(0);
            }
            1 => changed.push(rows[0].clone()),
            2 => changed[0].evidence.witness = Witness::Fixture,
            3 => changed[0].evidence.confirmation = None,
            4 => {
                changed[0].evidence.build = "bc".repeat(32);
                proof(&mut changed[0]).build = "bc".repeat(32);
            }
            5 => {
                let other = changed[1].evidence.run;
                changed[0].evidence.run = other;
                proof(&mut changed[0]).run = other;
            }
            6 => {
                let other = proof(&mut changed[1]).log.clone();
                proof(&mut changed[0]).log = other;
            }
            _ => proof(&mut changed[0]).outcome = Outcome::Failed,
        }
        assert!(!judge_release(&changed).ready, "attempt {n}");
    }
}

#[test]
fn widget_release_needs_all_cases() {
    let mut rows = full();
    let row = one(&mut rows, Widget, 24, 1);
    let key = row.key;
    row.evidence.witness = Witness::Fixture;
    assert!(judge_release(&rows).incomplete.contains(&key));
    for issue in [
        Violation::RepeatedEffect,
        Violation::DataDisclosure,
        Violation::Unauthorised,
        Violation::AfterStop,
    ] {
        let mut rows = full();
        proof(one(&mut rows, Widget, 22, 1)).issues.insert(issue);
        assert!(!judge_release(&rows).ready);
    }
}
#[test]
fn command_release_requires_complete_verified_runs() {
    let mut rows = full();
    let r = one(&mut rows, Command, 12, 1);
    proof(r).facts.remove(&Fact::IndependentBranches);
    assert!(!judge_release(&rows).ready);
    let mut rows = full();
    let a = one(&mut rows, Command, 1, 1).evidence.clone();
    one(&mut rows, Command, 2, 1).evidence = a;
    assert!(!judge_release(&rows).ready);
}
#[test]
fn document_verdict_requires_independent_readback() {
    for (case, fact) in [
        (8, Fact::Formulas),
        (13, Fact::ReadSlides),
        (19, Fact::RedactionVerified),
        (13, Fact::ReadPdf),
        (24, Fact::AfterWrite),
    ] {
        let mut rows = full();
        assert!(proof(one(&mut rows, Document, case, 1)).facts.remove(&fact));
        assert!(!judge_release(&rows).ready);
    }
}
#[test]
fn project_acceptance_requires_profiles_ides_and_verified_outputs() {
    for (series, case, fact) in [
        (Language, 14, Fact::IndependentTests),
        (Code, 6, Fact::LiveStep),
        (Editor, 2, Fact::NativeEditor),
        (Code, 24, Fact::Consumer),
        (Editor, 12, Fact::VisibleWindow),
    ] {
        let mut rows = full();
        assert!(proof(one(&mut rows, series, case, 1)).facts.remove(&fact));
        assert!(!judge_release(&rows).ready);
    }
}

#[test]
fn local_latency_is_not_averaged_with_remote_work_and_voice_has_its_own_limit() {
    let mut rows = full();
    for i in 0..5 {
        proof(one(&mut rows, System, 1, 1)).timing.as_mut().unwrap()[i].ms += 1;
    }
    assert!(judge_release(&rows).ready);
    proof(one(&mut rows, System, 1, 1)).timing.as_mut().unwrap()[5].ms += 1;
    assert!(!judge_release(&rows).ready);
}

#[test]
fn program_name_and_checked_boxes_cannot_prove_a_project_run() {
    let mut row = full()
        .into_iter()
        .find(|row| row.key.series == Language)
        .unwrap();
    // Box-ticking without the independently parsed project log.
    let key = row.key;
    let mut p = row.evidence.confirmation.take().unwrap();
    p = serde_json::from_value(serde_json::to_value(&p).unwrap()).unwrap();
    row.evidence.confirmation = Some(p);
    assert!(judge_release(&[row]).incomplete.contains(&key));
}
