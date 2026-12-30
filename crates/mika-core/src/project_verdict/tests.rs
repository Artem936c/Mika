use super::*;
use crate::trial::{Outcome, Platform};

pub(crate) fn example(p: &Confirmation) -> Option<ProjectLog> {
    let req = requirements(p.key);
    if req.is_empty() {
        return None;
    }
    let rows = req
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let c = v.configuration;
            let rev = if c.stage == Stage::Changed { "b" } else { "a" }.repeat(64);
            let mixed = p.key.series == Series::Code && p.key.scenario == 24;
            Observation {
                configuration: c,
                revision: rev.clone(),
                examined: rev.clone(),
                tool_version: "Test 1.0".into(),
                host_version: c.editor.map(|_| format!("Host {i}.0")),
                extension_version: (c.stage == Stage::Native).then(|| "Ext 1.0".into()),
                checks: v.checks.iter().copied().collect(),
                tests: v.complete_tests.then(|| TestSet {
                    expected_ids: "1".repeat(64),
                    executed_ids: "1".repeat(64),
                    expected: 48,
                    passed: 48,
                    failed: 0,
                    skipped: 0,
                    filtered: 0,
                    repeated: 0,
                    tested_revision: rev.clone(),
                }),
                debugger: match v.debug {
                    DebugRequirement::None => None,
                    DebugRequirement::Step => Some(Debugger::Step {
                        target: 3,
                        paused: 3,
                        resumed: 3,
                        before: 1,
                        after: 2,
                        stack_depth: 2,
                        variables: 1,
                    }),
                    DebugRequirement::Query => Some(Debugger::Query {
                        plan: "a".repeat(64),
                        intermediate_sets: 2,
                    }),
                },
                output: v.read_output.then(|| Output {
                    expected: "e".repeat(64),
                    observed: "e".repeat(64),
                    source_revision: rev,
                    observed_run: if mixed { 17 } else { i as u64 + 1 },
                    superseded_run: mixed.then_some(16),
                }),
            }
        })
        .collect();
    Some(ProjectLog {
        key: p.key,
        run: p.run,
        build: p.build.clone(),
        system_build: p.system_build,
        permissions: "f".repeat(64),
        observations: rows,
    })
}

fn proof(s: Series, n: u8) -> Confirmation {
    let key = TrialKey {
        platform: Platform::Windows10,
        series: s,
        scenario: n,
        repetition: 1,
    };
    let mut p = Confirmation {
        run: 3,
        key,
        build: "a".repeat(64),
        system_build: 19045,
        program: "Test 1.0".into(),
        log: "d".repeat(64),
        outcome: Outcome::Verified,
        facts: Default::default(),
        issues: Default::default(),
        metrics: None,
        timing: None,
        project: None,
    };
    p.project = example(&p);
    assert_eq!(assess_code(&p), Ok(()));
    p
}

#[test]
fn every_language_needs_two_revisions_and_the_whole_test_inventory() {
    for i in 1..=14 {
        for case in 0..10 {
            let mut p = proof(Series::Language, i);
            let rows = &mut p.project.as_mut().unwrap().observations;
            let mut changed = rows[1].clone();
            let t = changed.tests.as_mut().unwrap();
            match case {
                0 => t.skipped = 1,
                1 => t.filtered = 1,
                2 => t.executed_ids = "2".repeat(64),
                3 => t.tested_revision = rows[0].revision.clone(),
                4 => {
                    t.expected = 0;
                    t.passed = 0;
                }
                5 => changed.configuration = rows[0].configuration,
                6 => changed.output.as_mut().unwrap().observed = "c".repeat(64),
                7 => {
                    changed.checks.remove(&Checkpoint::Instructions);
                }
                8 => changed.tool_version.clear(),
                _ => changed.output.as_mut().unwrap().observed_run = 1,
            }
            rows[1] = changed;
            assert!(assess_code(&p).is_err(), "{i}:{case}");
        }
    }
    let mut p = proof(Series::Language, 1);
    let t = p.project.as_mut().unwrap().observations[0]
        .tests
        .as_mut()
        .unwrap();
    t.expected = 47;
    t.passed = 47;
    assert_eq!(assess_code(&p), Err(Problem::TestInventory));
}

#[test]
fn checked_editor_combinations_cannot_be_omitted_or_duplicated() {
    for (n, len) in [4, 3, 2, 1, 3, 1, 2, 1, 1, 1, 1, 2].into_iter().enumerate() {
        let p = proof(Series::Editor, n as u8 + 1);
        let log = p.project.as_ref().unwrap();
        assert_eq!(log.observations.len(), len);
        for i in 0..len {
            let mut v = p.clone();
            v.project.as_mut().unwrap().observations.remove(i);
            assert_eq!(assess_code(&v), Err(Problem::MissingConfiguration));
            let mut v = p.clone();
            let r = &mut v.project.as_mut().unwrap().observations[i];
            if n == 11 {
                r.extension_version = Some("Extension 1.2".into())
            } else {
                r.extension_version = None
            }
            assert_eq!(assess_code(&v), Err(Problem::Version));
        }
        let mut v = p.clone();
        v.project
            .as_mut()
            .unwrap()
            .observations
            .push(log.observations[0].clone());
        assert_eq!(assess_code(&v), Err(Problem::ExtraConfiguration));
    }
}

#[test]
fn log_only_wrong_process_and_repeated_pause_are_not_debugging() {
    for (s, n) in [
        (Series::Code, 6),
        (Series::Editor, 1),
        (Series::Editor, 9),
        (Series::Editor, 10),
    ] {
        for case in 0..6 {
            let mut p = proof(s, n);
            let d = &mut p.project.as_mut().unwrap().observations[0].debugger;
            let Some(Debugger::Step {
                resumed,
                paused,
                after,
                variables,
                stack_depth,
                ..
            }) = d
            else {
                panic!()
            };
            match case {
                0 => *resumed += 1,
                1 => *paused += 1,
                2 => *after = 1,
                3 => *variables = 0,
                4 => *stack_depth = 0,
                _ => *d = None,
            }
            assert_eq!(assess_code(&p), Err(Problem::Debugger));
        }
    }
    let mut p = proof(Series::Editor, 11);
    p.project.as_mut().unwrap().observations[0].debugger = Some(Debugger::Query {
        plan: "d".repeat(64),
        intermediate_sets: 0,
    });
    assert_eq!(assess_code(&p), Err(Problem::Debugger));
}

#[test]
fn rust_and_webview_must_witness_same_retry_and_superseded_attempt() {
    for case in 0..7 {
        let mut p = proof(Series::Code, 24);
        let log = p.project.as_mut().unwrap();
        let r = &mut log.observations[1];
        match case {
            0 => log.run += 1,
            1 => log.system_build = 22631,
            2 => r.output.as_mut().unwrap().observed_run = 16,
            3 => r.output.as_mut().unwrap().superseded_run = Some(12),
            4 => r.output.as_mut().unwrap().observed_run = 21,
            5 => r.tests = None,
            _ => {
                r.checks.remove(&Checkpoint::LateRejected);
            }
        }
        assert!(assess_code(&p).is_err(), "{case}");
    }
}
