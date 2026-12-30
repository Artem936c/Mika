use super::*;
use crate::project_examples::exercise;
use crate::project_snapshot::ProjectReviews;
use mika_core::{work_order::WorkOrders, EventBus};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

fn lab() -> (ProjectReviews, WorkOrders, JobBoard) {
    let bus = EventBus::new(128);
    (
        ProjectReviews::default(),
        WorkOrders::new(bus.clone()),
        JobBoard::new(bus),
    )
}

#[tokio::test]
async fn only_an_explicit_current_single_use_ticket_can_start() {
    let (reviews, orders, jobs) = lab();
    let key = 31;
    let overview = reviews
        .open_exercise(orders.clone(), key, Language::Sql)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reviews.current_job(), None);
    let plan = reviews.plan_checks(key, 0).unwrap();
    assert_eq!(plan.task_id, overview.task_id);
    assert_eq!(reviews.resume_copy(key).unwrap().task_id, plan.task_id);
    assert!(matches!(reviews.resume_copy(key + 1), Err(Reason::Revoked)));
    assert!(jobs.list().is_empty());
    assert!(reviews.begin_checks(key, "unknown", jobs.clone()).is_err());
    assert!(reviews
        .begin_checks(key + 1, &plan.ticket, jobs.clone())
        .is_err());
    assert!(jobs.list().is_empty());
    let new = reviews.plan_checks(key, 0).unwrap();
    assert!(reviews
        .begin_checks(key, &plan.ticket, jobs.clone())
        .is_err());
    assert!(jobs.list().is_empty());
    let job = reviews
        .begin_checks(key, &new.ticket, jobs.clone())
        .unwrap();
    assert_eq!(reviews.current_job(), Some(job));
    let (linked, owner) = reviews.current_job_owner().unwrap();
    assert_eq!(linked, job);
    assert_eq!(owner.task_id.0, overview.task_id);
    assert_eq!(owner.epoch, overview.epoch);
    let end = jobs.wait(job, Duration::from_secs(4)).await.unwrap();
    let report = reviews.check_status(key).unwrap().unwrap();
    assert_eq!(report.verdict, Some(Verdict::Verified), "{report:?}");
    assert_eq!(end.state, mika_core::bgjobs::JobState::Done);
    assert!(end.silent && !end.remote);
    let diff = report.diff.unwrap();
    assert!(reviews.verified_change(key, diff.file, &diff.before, &diff.after));
    assert!(!reviews.verified_change(key, diff.file, &diff.before, "other"));
    assert!(!reviews.verified_change(key + 1, diff.file, &diff.before, &diff.after));
    assert_eq!(
        reviews.verified_text(key, diff.file, &diff.before).unwrap(),
        include_str!("../project_examples/templates/gesture.sql")
    );
    assert!(reviews
        .begin_checks(key, &new.ticket, jobs.clone())
        .is_err());
    assert_eq!(jobs.list().len(), 1);
    let path = PathBuf::from(&overview.roots[0]);
    let original = fs::read_to_string(path.join(&diff.path)).unwrap();
    assert_eq!(original, exercise(Language::Sql).0[&diff.path]);
    fs::write(path.join(&diff.path), format!("-- user\n{original}")).unwrap();
    assert!(!reviews.verified_change(key, diff.file, &diff.before, &diff.after));
    assert_eq!(
        reviews.check_status(key).unwrap().unwrap().verdict,
        Some(Verdict::Changed)
    );
    assert_eq!(reviews.current_job(), Some(job));
    assert!(reviews.close(key).await.unwrap());
    assert_eq!(reviews.current_job(), None);
    assert!(!path.exists());
    assert!(matches!(reviews.resume_copy(key), Err(Reason::Revoked)));
    assert!(!reviews.verified_change(key, diff.file, &diff.before, &diff.after));
    assert!(orders.active().is_empty());
}

#[tokio::test]
async fn double_escape_drops_the_queued_copy_and_its_ticket_only() {
    use mika_core::bgjobs::{JobSpec, JobState};
    let (reviews, orders, jobs) = lab();
    let slow = jobs
        .submit(
            JobSpec::queued("other", "foreign"),
            Box::new(|ctx| {
                Box::pin(async move {
                    ctx.cancel.cancelled().await;
                    Err(ToolError::Cancelled)
                })
            }),
        )
        .unwrap();
    let key = 32;
    reviews
        .open_exercise(orders.clone(), key, Language::Sql)
        .await
        .unwrap()
        .unwrap();
    let plan = reviews.plan_checks(key, 0).unwrap();
    let job = reviews
        .begin_checks(key, &plan.ticket, jobs.clone())
        .unwrap();
    assert_eq!(jobs.get(job).unwrap().state, JobState::Queued);
    assert_eq!(reviews.current_job(), Some(job));
    assert_eq!(orders.stop_control(), 1);
    assert_eq!(reviews.current_job(), None);
    assert_eq!(
        jobs.wait(job, Duration::from_secs(4)).await.unwrap().state,
        JobState::Stopped
    );
    assert_eq!(jobs.get(slow.job.id).unwrap().state, JobState::Running);
    assert!(reviews.check_status(key).is_err());
    reviews.shutdown().await.unwrap();
    reviews
        .open_exercise(orders, key + 1, Language::Sql)
        .await
        .unwrap()
        .unwrap();
    assert!(reviews
        .begin_checks(key + 1, &plan.ticket, jobs.clone())
        .is_err());
    assert!(reviews.check_status(key + 1).unwrap().is_none());
    reviews.shutdown().await.unwrap();
    jobs.shutdown(Duration::from_secs(2)).await;
}

#[tokio::test]
async fn untrusted_directories_and_editing_after_approval_never_start_code() {
    let (reviews, orders, jobs) = lab();
    let root = tempfile::tempdir().unwrap();
    let path = root.path().to_path_buf();
    exercise(Language::Sql).write(&path).unwrap();
    let chosen = path.clone();
    reviews
        .open(orders.clone(), 1, move || Ok(Some((vec![chosen], vec![]))))
        .await
        .unwrap();
    let ticket = reviews.plan_checks(1, 0).unwrap().ticket;
    fs::write(path.join("gesture.sql"), "select 0;").unwrap();
    assert!(reviews.begin_checks(1, &ticket, jobs.clone()).is_err());
    assert!(jobs.list().is_empty());
    reviews.close(1).await.unwrap();
    let selected = path.clone();
    reviews
        .open(orders, 2, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap();
    assert!(matches!(reviews.plan_checks(2, 0), Err(Reason::Untrusted)));
    assert!(jobs.list().is_empty());
    assert_eq!(
        fs::read_to_string(path.join("gesture.sql")).unwrap(),
        "select 0;"
    );
    reviews.shutdown().await.unwrap();
}

#[tokio::test]
#[ignore = "requires all 14 development runtimes, offline"]
async fn execute_installed_project_profiles() {
    let (reviews, orders, jobs) = lab();
    let mut results = vec![];
    let mut failed = vec![];
    for (index, lang) in Language::ALL.into_iter().enumerate() {
        let key = index as u64 + 1;
        let view = reviews
            .open_exercise(orders.clone(), key, lang)
            .await
            .unwrap()
            .unwrap();
        let selected = reviews
            .profiles(key)
            .unwrap()
            .iter()
            .position(|p| p.language == lang)
            .unwrap();
        let plan = reviews.plan_checks(key, selected);
        if let Ok(plan) = plan {
            let job = reviews
                .begin_checks(key, &plan.ticket, jobs.clone())
                .unwrap();
            jobs.wait(job, Duration::from_secs(420))
                .await
                .expect("job finished");
            let report = reviews.check_status(key).unwrap().unwrap();
            let counts = report
                .tests
                .iter()
                .map(|t| (t.passed(), t.failed()))
                .collect::<Vec<_>>();
            println!("{lang:?} {:?} {counts:?}", report.verdict);
            if report.verdict != Some(Verdict::Verified)
                || counts != [(47, 1), (1, 0), (48, 0), (4, 0)]
            {
                failed.push(lang);
                for log in report
                    .probes
                    .iter()
                    .chain(report.tests.iter().flat_map(|t| &t.log))
                {
                    println!(
                        "{:?} {:?} {}",
                        log.transcript.end,
                        log.transcript.exit,
                        log.transcript.stderr.chars().take(500).collect::<String>()
                    );
                }
            }
            assert!(exercise(lang).unchanged(Path::new(&view.roots[0])));
            results.push(report);
        } else {
            println!("{lang:?}: {:?}", plan.err());
            failed.push(lang);
        }
        reviews.close(key).await.unwrap();
    }
    if let Some(p) = std::env::var_os("MIKA_TEST_CODE_EVIDENCE") {
        fs::File::options()
            .write(true)
            .create_new(true)
            .open(p)
            .unwrap()
            .write_all(&serde_json::to_vec(&results).unwrap())
            .unwrap();
    }
    assert!(failed.is_empty(), "Not verified: {failed:?}");
}

#[tokio::test]
#[ignore = "requires the private prototype archive extracted outside the worktree"]
async fn verify_prototype_before_and_after_in_private_copies() {
    let (reviews, orders, jobs) = lab();
    let original = PathBuf::from(std::env::var_os("MIKA_TEST_CODE_SAMPLE").unwrap());
    for (key, patched, expected) in [
        (1, true, Verdict::AlreadyPassing),
        (2, false, Verdict::Verified),
    ] {
        let copy = tempfile::tempdir().unwrap();
        for name in [
            "Cargo.toml",
            "Cargo.lock",
            "src/lib.rs",
            "src/escape.rs",
            "tests/gestures.rs",
        ] {
            let mut bytes = fs::read_to_string(original.join(name)).unwrap();
            if !patched && name == "src/escape.rs" {
                bytes = bytes.replacen(
                    "        if self.held {\n            return false;\n        }\n",
                    "",
                    1,
                );
            }
            let file = copy.path().join(name);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, bytes).unwrap();
        }
        let path = copy.path().to_owned();
        reviews
            .open(orders.clone(), key, move || Ok(Some((vec![path], vec![]))))
            .await
            .unwrap();
        let plan = reviews.plan_checks(key, 0).unwrap();
        let job = reviews
            .begin_checks(key, &plan.ticket, jobs.clone())
            .unwrap();
        jobs.wait(job, Duration::from_secs(120)).await.unwrap();
        let report = reviews.check_status(key).unwrap().unwrap();
        assert_eq!(report.verdict, Some(expected), "{report:?}");
        assert_eq!(report.tests[0].passed(), if patched { 48 } else { 47 });
        assert!(!copy.path().join("target").exists());
        reviews.close(key).await.unwrap();
    }
}
