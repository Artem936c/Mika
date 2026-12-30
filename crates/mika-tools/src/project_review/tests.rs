use super::*;

fn fake_run(phase: Phase) -> TestResult {
    let mut cases = vec![];
    for sample in required(phase) {
        let failed = phase == Phase::Before && sample.id == HOLD;
        cases.push(CaseResult {
            id: sample.id.clone(),
            state: if failed {
                CaseState::Failed
            } else {
                CaseState::Passed
            },
            actual: if failed {
                Some(65)
            } else {
                Some(sample.expected)
            },
        });
    }
    let stdout = cases
        .iter()
        .enumerate()
        .map(|(index, c)| format!("{index}\t{}\n", c.actual.unwrap()))
        .collect::<String>();
    let log = CommandLog {
        folder: "temporary".into(),
        program: "checked".into(),
        args: vec![],
        transcript: Transcript {
            pid: Some(13),
            end: crate::project_process::End::Exited,
            exit: Some(0),
            tree_empty: true,
            elapsed_ms: 10,
            stdout,
            stderr: String::new(),
            complete: true,
            redacted: false,
        },
    };
    TestResult {
        libtest: false,
        regression: Regression::Held,
        phase,
        cases,
        filter: phase.filter(),
        version: if phase == Phase::Before {
            "base"
        } else {
            "next"
        }
        .into(),
        suite: "frozen".into(),
        report_complete: true,
        exit: Some(0),
        filtered: phase.excludes(),
        log: vec![log],
    }
}

fn runs() -> Vec<TestResult> {
    Phase::ALL.into_iter().map(fake_run).collect()
}

fn review(tests: &[TestResult]) -> Verdict {
    review_patch("base", "base", "next", "frozen", tests)
}

#[test]
fn changed_original_rejects_patch() {
    assert_eq!(review(&runs()), Verdict::Verified);
    assert_eq!(
        review_patch("base", "manual", "next", "frozen", &runs()),
        Verdict::Changed
    );
    assert_eq!(
        review_patch("base", "base", "other", "frozen", &runs()),
        Verdict::Changed
    );
    assert_eq!(
        review_patch("base", "base", "next", "relaxed", &runs()),
        Verdict::SuiteChanged
    );
    let mut tests = runs();
    tests[2].cases[0].state = CaseState::Failed;
    tests[2].exit = Some(101);
    assert_eq!(review(&tests), Verdict::Failed);
    tests[2].exit = Some(0);
    assert_ne!(review(&tests), Verdict::Verified);
    tests[2].cases[0].state = CaseState::Ignored;
    assert_eq!(review(&tests), Verdict::Incomplete);
    tests[2].cases.remove(0);
    tests[2].filtered = 1;
    assert_eq!(review(&tests), Verdict::Incomplete);
    tests[2].cases.clear();
    tests[2].filtered = 0;
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[2].cases[0].id = tests[2].cases[1].id.clone();
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[2].filter = Some("renamed".into());
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[2].report_complete = false;
    assert_eq!(review(&tests), Verdict::Incomplete);
    assert_ne!(review(&tests[..2]), Verdict::Verified);
}

#[test]
fn inconsistent_reruns_are_preserved_and_never_green() {
    let mut tests = runs();
    let mut retry = fake_run(Phase::Full);
    retry.cases[0].state = CaseState::Failed;
    retry.exit = Some(101);
    tests.push(retry);
    assert_eq!(review(&tests), Verdict::Unstable);
    assert_eq!(tests.len(), 5);
    let mut tests = runs();
    tests[0]
        .cases
        .iter_mut()
        .find(|row| row.id == HOLD)
        .unwrap()
        .actual = Some(120);
    tests[0].log[0].transcript.stdout = tests[0].log[0]
        .transcript
        .stdout
        .replace("\t65\n", "\t120\n");
    assert_eq!(review(&tests), Verdict::NotReproduced);
}

#[test]
fn libtest_reports_must_match_both_named_cases_and_summary() {
    let valid = "running 1 test\ntest hold_is_not_double ... ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 47 filtered out; finished in 0.01s\n";
    let report = Regression::Held.parse(valid, Phase::Target);
    assert!(report.complete && report.cases.len() == 1);
    for forged in [
        valid.replace("0.01s", "interrupted"),
        valid.replace("1 passed", "0 passed"),
        format!("{valid}late failure\n"),
        valid.replace("running 1 test\ntest hold_is_not_double ... ok", "test hold_is_not_double ... ok\nrunning 1 test"),
        valid.replace("47 filtered", "0 filtered"),
        valid.replace("hold_is_not_double", "bogus"),
        valid.replace(" ... ok", " ... ignored"),
        valid.replace("running 1 test", "running 2 tests"),
        valid.replace("1 passed", "1 passed; 1 failed"),
        format!("{valid}{valid}"),
        "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 48 filtered out; finished in 0.00s\n".into()
    ] {
        assert!(!Regression::Held.parse(&forged, Phase::Target).complete, "{forged}");
    }
}

#[test]
fn summary_must_agree_with_the_transcript_and_exit() {
    let mut tests = runs();
    tests[3].log.clear();
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[2].log[0].transcript.stdout.clear();
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[0].log[0].transcript.exit = Some(101);
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[1].log[0].transcript.tree_empty = false;
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[0].log[0].transcript.redacted = true;
    assert_eq!(review(&tests), Verdict::Incomplete);
    let mut tests = runs();
    tests[0].log[0].transcript.complete = false;
    assert_eq!(review(&tests), Verdict::Incomplete);
}

#[test]
fn boundary_report_cannot_stand_in_for_repeat_or_an_ignored_assertion() {
    let raw="running 1 test\ntest at_600 ... FAILED\n\nfailures:\n---- at_600 stdout ----\nassertion failed\n left: -1\nright: 600\n\nfailures:\n at_600\n\ntest result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 47 filtered out; finished in 0.00s\n";
    let result = Regression::Boundary.parse(raw, Phase::Target);
    assert!(result.complete);
    assert_eq!(result.cases[0].actual, Some(-1));
    assert!(!Regression::Held.parse(raw, Phase::Target).complete);
    assert!(
        !Regression::Boundary
            .parse(&raw.replace("right: 600", "right: 601"), Phase::Target)
            .complete
    );
    assert!(
        !Regression::Boundary
            .parse(&raw.replace("47 filtered", "48 filtered"), Phase::Target)
            .complete
    );
    assert!(
        !Regression::Boundary
            .parse(&raw.replace(" ... FAILED", " ... ignored"), Phase::Target)
            .complete
    );
}

#[test]
fn exact_interval_fails_for_all_six_matching_recordings() {
    let affected: std::collections::BTreeSet<_> = required(Phase::Before)
        .iter()
        .filter(|s| Regression::Boundary.affected(s))
        .map(|s| s.id.as_str())
        .collect();
    assert_eq!(
        affected,
        std::collections::BTreeSet::from([
            "at_600",
            "at_limit_offset",
            "held_then_up",
            "release_between_noisy",
            "repeat_timeout",
            "wide_limit"
        ])
    );
}
