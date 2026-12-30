use super::*;
use crate::{
    project_examples::{recognize, tests::capture},
    project_profiles::discover_profiles,
    project_review_notes::{review_module, Finding},
    project_snapshot::ProjectReviews,
};
use mika_core::{bgjobs::JobBoard, work_order::WorkOrders, EventBus};
use std::{fs, io::Write, path::Path, time::Duration};

#[test]
fn review_links_finding_to_failing_input_and_keeps_public_api() {
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("Потребитель и проект");
    fs::create_dir(&folder).unwrap();
    let kit = review_kit();
    kit.write(&folder).unwrap();
    let snap = capture(&folder);
    let profile = discover_profiles(&snap).unwrap().remove(0);
    let review = review_module(&snap, &profile).unwrap().unwrap();
    assert!(!snap.overview().command_started);
    assert!(!folder.join("target").exists());
    assert!(kit.unchanged(&folder));
    let high = review
        .notes
        .iter()
        .find(|n| n.finding == Finding::Boundary)
        .unwrap();
    let sample = high.sample.as_ref().unwrap();
    assert_eq!(
        (sample.id.as_str(), sample.events.as_str(), sample.expected),
        ("at_600", "D0 U150 D600", 600)
    );
    assert_eq!(high.observed, Some(-1));
    assert_eq!(high.path, SOURCE);
    let line = kit.0[SOURCE].lines().nth(high.first - 1).unwrap();
    assert!(line.contains("< 600") && high.last == high.first);
    let style = review
        .notes
        .iter()
        .find(|n| n.finding == Finding::Style)
        .unwrap();
    assert_ne!(style.first, high.first);
    assert!(style.sample.is_none());
    let doc = review
        .notes
        .iter()
        .find(|n| n.finding == Finding::OldPath)
        .unwrap();
    assert_eq!(doc.path, "README.md");
    assert_eq!(doc.sha256, digest(kit.0["README.md"].as_bytes()));
    let lesson = recognize(&snap, &profile).unwrap().unwrap();
    let changes = lesson.contract.as_ref().unwrap();
    assert_eq!(lesson.before.version(), kit.version());
    assert!(lesson.before.0[SOURCE].contains("< 600"));
    assert!(changes.reference.0[SOURCE].contains("<= 600"));
    assert!(changes.reference.0[SOURCE].contains("let p ="));
    assert!(lesson.after.0[SOURCE].contains("let prior_press_ms ="));
    assert_eq!(api(&lesson.before), api(&lesson.after));
    assert_eq!(lesson.before.0[CLIENT], lesson.after.0[CLIENT]);
    assert_eq!(
        lesson.before.0["tests/gestures.rs"],
        lesson.after.0["tests/gestures.rs"]
    );
    assert!(!lesson.after.0["README.md"].contains("src/gesture.rs"));
    assert!(lesson.after.0["README.md"].contains("cargo test --locked --offline"));
    assert!(lesson.after.0[REGRESSION_TEST].contains("D0 U150 D600"));
    assert!(kit.unchanged(&folder));
    assert!(!folder.join(REGRESSION_TEST).exists());
    fs::write(folder.join("build.rs"), "fn main() { panic!(); }").unwrap();
    let changed = capture(&folder);
    assert!(review_module(&changed, &profile).unwrap().is_some());
    assert!(recognize(&changed, &profile).unwrap().is_none());
    fs::write(
        folder.join(SOURCE),
        "// previous.is_some_and(|t| ms - t < 600)\n",
    )
    .unwrap();
    assert!(review_module(&capture(&folder), &profile)
        .unwrap()
        .is_none());
}

#[tokio::test]
#[ignore = "compiles the reviewed fixture with the installed Rust toolchain"]
async fn contract_evidence_runs_counterexample_consumer_and_documented_commands() {
    let bus = EventBus::new(128);
    let reviews = ProjectReviews::default();
    let jobs = JobBoard::new(bus.clone());
    let view = reviews
        .open_review_sample(WorkOrders::new(bus), 45)
        .await
        .unwrap()
        .unwrap();
    let kit = review_kit();
    assert!(kit.unchanged(Path::new(&view.roots[0])));
    let notes = reviews.code_review(45, 0).unwrap().unwrap();
    assert_eq!(notes.notes.len(), 3);
    assert!(jobs.list().is_empty());
    let plan = reviews.plan_checks(45, 0).unwrap();
    let job = reviews
        .begin_checks(45, &plan.ticket, jobs.clone())
        .unwrap();
    jobs.wait(job, Duration::from_secs(480))
        .await
        .expect("finished");
    let report = reviews.check_status(45).unwrap().unwrap();
    if let Some(out) = std::env::var_os("MIKA_TEST_CONTRACT") {
        let bytes = serde_json::to_vec(
            &serde_json::json!({"view":view,"notes":notes,"plan":plan,"run":report}),
        )
        .unwrap();
        fs::File::options()
            .create_new(true)
            .write(true)
            .open(out)
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
    assert_eq!(
        report.verdict,
        Some(crate::project_review::Verdict::Verified)
    );
    assert_eq!(report.tests[1].filter.as_deref(), Some("at_600"));
    assert_eq!(report.tests[0].failed(), 6);
    assert_eq!(report.tests[2].passed(), 48);
    let proof = report.contract.as_ref().unwrap();
    assert_eq!(proof.checks.len(), 5);
    for step in &proof.checks {
        assert!(step.accepted && step.log.folder.contains("проверка "));
    }
    let diff = report.diff.as_ref().unwrap();
    assert!(reviews.verified_change(45, diff.file, &diff.before, &diff.after));
    assert!(kit.unchanged(Path::new(&view.roots[0])));
    assert!(reviews.close(45).await.unwrap());
}
