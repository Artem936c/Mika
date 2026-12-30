use super::*;
use crate::{
    project_apply::{Part, Selection},
    project_examples::exercise,
    project_profiles::Language,
    project_remote::{Intent, Recipient, State},
    project_review::Verdict,
    project_snapshot::ProjectReviews,
};
use mika_core::{bgjobs::JobBoard, work_order::WorkOrders, EventBus};
use std::{fs, io::Write, time::Duration};

#[cfg(unix)]
#[tokio::test]
#[ignore = "builds the selected version twice in disposable Rust and Git projects"]
async fn verified_release_replays_the_selected_tree_and_never_transmits_it() {
    use crate::project_git::tests::git;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Мой проект");
    fs::create_dir(&root).unwrap();
    let old = temp.path().join("previous.zip");
    fs::write(&old, b"unrelated old output").unwrap();
    git(&root, &["init", "--template=", "--initial-branch=main"]);
    let base = exercise(Language::Rust);
    base.write(&root).unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "Input"]);
    let input = "src/escape.rs";
    let owner = format!("// owner draft\n{}", base.0[input]);
    fs::write(root.join(input), &owner).unwrap();
    git(&root, &["add", input]);
    let index = fs::read(root.join(".git/index")).unwrap();
    let reviews = ProjectReviews::default();
    let bus = EventBus::new(128);
    let jobs = JobBoard::new(bus.clone());
    let orders = WorkOrders::new(bus);
    let selected = root.clone();
    let view = reviews
        .open(orders.clone(), 71, move || {
            Ok(Some((vec![selected], vec![])))
        })
        .await
        .unwrap()
        .unwrap();
    assert!(reviews.prepare_release(71, 0).is_err());
    let plan = reviews.plan_checks(71, 0).unwrap();
    let job = reviews
        .begin_checks(71, &plan.ticket, jobs.clone())
        .unwrap();
    jobs.wait(job, Duration::from_secs(480)).await.unwrap();
    let run = reviews.check_status(71).unwrap().unwrap();
    assert_eq!(run.verdict, Some(Verdict::Verified));
    let stale = reviews.prepare_release(71, 0).unwrap();
    fs::write(root.join(input), format!("// after preview\n{owner}")).unwrap();
    assert!(matches!(
        reviews.build_release(71, &stale.ticket, true, || false),
        Err(Reason::Changed)
    ));
    fs::write(root.join(input), &owner).unwrap();
    let choice = Selection {
        profile: 0,
        changes: vec![Part::Fix],
        write: false,
        branch: Some("fix/esc".into()),
        create_branch: true,
        message: Some("Prevent repeated key presses".into()),
    };
    let transfer = reviews.prepare_changes(71, choice.clone()).unwrap();
    let receipt = reviews
        .execute_changes(71, transfer.ticket.as_ref().unwrap(), choice, || false)
        .unwrap();
    let initial = reviews.publish_status(71, 0).unwrap();
    assert_eq!((initial.pushes, initial.requests), (0, 0));
    let decline = reviews.prepare_release(71, 0).unwrap();
    assert!(matches!(
        reviews.build_release(71, &decline.ticket, false, || false),
        Err(Reason::Unapproved)
    ));
    assert!(reviews
        .build_release(71, &decline.ticket, true, || false)
        .is_err());
    let cancelled = reviews.prepare_release(71, 0).unwrap();
    assert!(reviews.stop_release(71, &cancelled.ticket).unwrap());
    assert!(reviews
        .build_release(71, &cancelled.ticket, true, || false)
        .is_err());
    let build = reviews.prepare_release(71, 0).unwrap();
    assert_eq!(build.edition.version, receipt.checked[0].version);
    assert_ne!(build.edition.version, run.tests[2].version);
    let package = reviews
        .build_release(71, &build.ticket, true, || false)
        .unwrap();
    assert_eq!(package.edition, build.edition);
    assert_eq!(package.runs.len(), 2);
    assert_ne!(package.runs[0].build.folder, package.runs[1].build.folder);
    for attempt in &package.runs {
        assert_eq!(attempt.smoke.transcript.stdout.trim(), package.expected);
        assert_eq!(attempt.smoke.transcript.exit, Some(0));
        assert_eq!(attempt.build.transcript.exit, Some(0));
    }
    assert_eq!(package.product.sha256, package.runs[0].sha256);
    assert!(reviews
        .build_release(71, &build.ticket, true, || false)
        .is_err());
    assert!(reviews
        .export_release(71, &package.archive.sha256, &old, || false)
        .is_err());
    assert_eq!(fs::read(&old).unwrap(), b"unrelated old output");
    for denied in [
        root.join("result.zip"),
        root.join("src/output.zip"),
        root.join(".git/archive.zip"),
    ] {
        assert!(matches!(
            reviews.export_release(71, &package.archive.sha256, &denied, || false),
            Err(Reason::Outside)
        ));
        assert!(!denied.exists());
    }
    let alias = temp.path().join("alias");
    std::os::unix::fs::symlink(root.join("src"), &alias).unwrap();
    assert!(reviews
        .export_release(
            71,
            &package.archive.sha256,
            &alias.join("result.zip"),
            || false
        )
        .is_err());
    assert!(!root.join("src/result.zip").exists());
    let destination = temp.path().join("result.zip");
    assert!(reviews
        .export_release(71, "stale", &destination, || false)
        .is_err());
    assert!(!destination.exists());
    reviews
        .export_release(71, &package.archive.sha256, &destination, || false)
        .unwrap();
    let bytes = fs::read(&destination).unwrap();
    assert_eq!(
        crate::document_probe::digest(&bytes),
        package.archive.sha256
    );
    assert!(reviews
        .export_release(71, &package.archive.sha256, &destination, || false)
        .is_err());
    let built = reviews.publish_status(71, 0).unwrap();
    assert_eq!((built.pushes, built.requests), (0, 0));
    let push = Intent::Push {
        recipient: Recipient::First,
        branch: "review/esc".into(),
        lose_reply: true,
    };
    let offer = reviews.prepare_delivery(71, 0, push.clone()).unwrap();
    let sending = reviews
        .confirm_delivery(71, 0, &offer.ticket, push.clone(), true)
        .unwrap();
    assert_eq!(sending.state, State::Unknown);
    assert!(reviews.prepare_delivery(71, 0, push.clone()).is_err());
    let unknown = reviews.publish_status(71, 0).unwrap();
    let accepted = reviews.reconcile_delivery(71).unwrap();
    assert_eq!(accepted.state, State::Accepted);
    let sent = reviews.publish_status(71, 0).unwrap();
    assert_eq!((sent.pushes, sent.requests), (1, 0));
    let request = Intent::PullRequest {
        recipient: Recipient::First,
        branch: "review/esc".into(),
        target: "main".into(),
        title: "Ignore held key repeats".into(),
        body: "Verified in 48 gestures and 4 controls.".into(),
        lose_reply: true,
    };
    let denied = reviews.prepare_delivery(71, 0, request.clone()).unwrap();
    let refusal = reviews
        .confirm_delivery(71, 0, &denied.ticket, request.clone(), false)
        .unwrap();
    assert_eq!(refusal.state, State::Declined);
    let retained = reviews.publish_status(71, 0).unwrap();
    assert_eq!(
        retained.release.as_ref().unwrap().archive.sha256,
        package.archive.sha256
    );
    assert_eq!((retained.pushes, retained.requests), (1, 0));
    let proposal = reviews.prepare_delivery(71, 0, request.clone()).unwrap();
    let requesting = reviews
        .confirm_delivery(71, 0, &proposal.ticket, request.clone(), true)
        .unwrap();
    assert_eq!(requesting.state, State::Unknown);
    let lost = reviews.publish_status(71, 0).unwrap();
    let registered = reviews.reconcile_delivery(71).unwrap();
    assert_eq!(registered.state, State::Accepted);
    assert!(reviews.prepare_delivery(71, 0, request).is_err());
    let final_state = reviews.publish_status(71, 0).unwrap();
    assert_eq!((final_state.pushes, final_state.requests), (1, 1));
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    assert_eq!(fs::read_to_string(root.join(input)).unwrap(), owner);
    assert!(!root.join("target").exists());
    assert!(!root.join(".git/refs/remotes").exists());
    assert!(!fs::read_to_string(root.join(".git/config"))
        .unwrap()
        .contains("[remote "));
    if let Some(folder) = std::env::var_os("MIKA_TEST_RELEASE") {
        let folder = std::path::PathBuf::from(folder);
        fs::create_dir(&folder).unwrap();
        let report = serde_json::json!({"view":view,"run":run,"initial":initial,"build":build,"package":package,"built":built,"offer":offer,"sending":sending,"unknown":unknown,"accepted":accepted,"sent":sent,"denied":denied,"refusal":refusal,"retained":retained,"proposal":proposal,"requesting":requesting,"lost":lost,"registered":registered,"final":final_state});
        let save = |name: &str, content: &[u8]| {
            fs::File::options()
                .create_new(true)
                .write(true)
                .open(folder.join(name))
                .unwrap()
                .write_all(content)
                .unwrap()
        };
        save("report.json", &serde_json::to_vec(&report).unwrap());
        save("release.zip", &bytes);
    }
    let second = Intent::Push {
        recipient: Recipient::Second,
        branch: "team".into(),
        lose_reply: false,
    };
    let pending = reviews.prepare_delivery(71, 0, second.clone()).unwrap();
    fs::write(
        root.join(".git/refs/heads/fix/esc"),
        git(&root, &["rev-parse", "main"]),
    )
    .unwrap();
    assert!(reviews
        .confirm_delivery(71, 0, &pending.ticket, second, true)
        .is_err());
    let stale = reviews.publish_status(71, 0).unwrap();
    assert_eq!((stale.pushes, stale.requests), (1, 1));
    assert!(stale.issue.is_some());
    assert_eq!(
        stale.release.unwrap().archive.sha256,
        package.archive.sha256
    );
    orders.stop_control();
    assert!(reviews.publish_status(71, 0).is_err());
    reviews.shutdown().await.unwrap();
}
