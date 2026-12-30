use super::*;
use std::{fs, path::Path};

#[test]
fn three_way_keeps_crlf_bom_and_intervening_owner_lines() {
    let base = "begin\nlet p = earlier;\np < 600\nend\n";
    let selected = "begin\nlet prior = earlier;\nprior <= 600\nend\n";
    let owner =
        "\u{feff}// owner\r\nbegin\r\nlet p = earlier;\r\n// unchanged note\r\np < 600\r\nend\r\n";
    let result = plan_apply(base.as_bytes(), owner.as_bytes(), selected.as_bytes()).unwrap();
    assert!(result.merged);
    assert_eq!(result.bytes,"\u{feff}// owner\r\nbegin\r\nlet prior = earlier;\r\n// unchanged note\r\nprior <= 600\r\nend\r\n".as_bytes());
    assert_eq!(result.before, digest(owner.as_bytes()));
    assert_eq!(result.after, digest(&result.bytes));
    let utf16 = |s: &str| {
        [
            vec![0xfe, 0xff],
            s.encode_utf16().flat_map(u16::to_be_bytes).collect(),
        ]
        .concat()
    };
    let converted = plan_apply(base.as_bytes(), &utf16(base), selected.as_bytes()).unwrap();
    assert_eq!(converted.bytes, utf16(selected));
    let insert = base.replace("p < 600", "if held { return; }\np < 600");
    let notes = format!("// outside\n{base}");
    assert_eq!(
        plan_apply(base.as_bytes(), notes.as_bytes(), insert.as_bytes())
            .unwrap()
            .bytes,
        format!("// outside\n{insert}").as_bytes()
    );
    for wrong in [
        base.replace("p < 600", "p < 599"),
        base.repeat(2),
        String::from("unrelated"),
        format!("{base}a\r\n"),
    ] {
        assert!(plan_apply(base.as_bytes(), wrong.as_bytes(), selected.as_bytes()).is_err());
    }
    assert!(plan_apply(base.as_bytes(), insert.as_bytes(), insert.as_bytes()).is_err());
    assert!(plan_apply(base.as_bytes(), base.as_bytes(), base.as_bytes()).is_err());
}

fn edit(path: &str, old: Option<&str>, new: &str) -> Edit {
    Edit {
        path: path.into(),
        before: old.map(|s| s.as_bytes().to_owned()),
        after: new.as_bytes().to_owned(),
    }
}
fn contents(folder: &Path, path: &str) -> String {
    fs::read_to_string(folder.join(path)).unwrap()
}

#[test]
fn partial_write_rolls_back_only_the_bytes_it_owns() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path();
    fs::write(dir.join("a.rs"), "old").unwrap();
    fs::write(dir.join("b.rs"), "old").unwrap();
    let changes = vec![
        edit("a.rs", Some("old"), "new"),
        edit("c.rs", None, "new"),
        edit("b.rs", Some("old"), "new"),
    ];
    let snap = crate::project_examples::tests::capture(dir);
    let scope = snap.source_scope();
    let result = write::apply(&scope, 0, &changes, |i| {
        if i == 2 {
            Err(Reason::Changed)
        } else {
            Ok(())
        }
    });
    assert!(matches!(result, Err(Reason::Changed)));
    assert_eq!(contents(dir, "a.rs"), "old");
    assert_eq!(contents(dir, "b.rs"), "old");
    assert!(!dir.join("c.rs").exists());
    let result = write::apply(&scope, 0, &changes, |i| {
        if i == 2 {
            fs::write(dir.join("a.rs"), "owner").unwrap();
            Err(Reason::Changed)
        } else {
            Ok(())
        }
    });
    assert!(matches!(result, Err(Reason::Unconfirmed)));
    assert_eq!(contents(dir, "a.rs"), "owner");
    assert!(!dir.join("c.rs").exists());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
    assert!(write::apply(&scope, 0, &changes, |_| Ok(())).is_err());
    fs::write(dir.join("a.rs"), "old").unwrap();
    let undo = write::apply(&scope, 0, &changes, |_| Ok(())).unwrap();
    assert_eq!(contents(dir, "a.rs"), "new");
    assert!(undo.restore(&scope).is_ok());
    assert_eq!(contents(dir, "a.rs"), "old");
    assert!(!dir.join("c.rs").exists());
    assert_eq!(fs::read_dir(dir).unwrap().count(), 2);
}

#[test]
fn linked_and_outside_writes_stop_before_a_first_install() {
    let root = tempfile::tempdir().unwrap();
    let dir = root.path().join("src");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("a.rs"), "old").unwrap();
    fs::write(root.path().join("owner"), "old").unwrap();
    fs::hard_link(root.path().join("owner"), dir.join("relative.rs")).unwrap();
    let snap = crate::project_examples::tests::capture(&dir);
    let scope = snap.source_scope();
    for bad in [
        "../owner",
        "relative.rs",
        ".git/config",
        "a.rs:stream",
        "/outside",
        "a.rs",
    ] {
        let changes = vec![
            edit("a.rs", Some("old"), "new"),
            edit(bad, Some("old"), "bad"),
        ];
        assert!(write::apply(&scope, 0, &changes, |_| Ok(())).is_err());
        assert_eq!(contents(&dir, "a.rs"), "old");
        assert_eq!(contents(root.path(), "owner"), "old");
    }
    scope.revoke();
    assert!(write::apply(&scope, 0, &[edit("a.rs", Some("old"), "new")], |_| Ok(())).is_err());
    assert_eq!(contents(&dir, "a.rs"), "old");
}

#[cfg(unix)]
#[test]
fn a_selective_preview_rejects_dependencies_and_keeps_owner_edits_out_of_git() {
    use crate::project_contracts::review_kit;
    use crate::project_examples::recognize;
    use crate::project_git::tests::git;
    use crate::project_profiles::discover_profiles;
    use selection::{Part::*, Projection, Selection};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    git(root, &["init", "--template=", "--initial-branch=main"]);
    let kit = review_kit();
    kit.write(root).unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "initial"]);
    let path = root.join("src/escape.rs");
    let staged = format!("// staged owner note\n{}", kit.0["src/escape.rs"]);
    fs::write(&path, &staged).unwrap();
    git(root, &["add", "src/escape.rs"]);
    let disk = format!("// further local note\n{staged}");
    fs::write(&path, &disk).unwrap();
    let snap = crate::project_examples::tests::capture(root);
    let profile = discover_profiles(&snap).unwrap().remove(0);
    let lesson = recognize(&snap, &profile).unwrap().unwrap();
    let current = format!("\u{feff}// after capture\r\n{}", disk.replace('\n', "\r\n"));
    fs::write(&path, &current).unwrap();
    let request = Selection {
        profile: 0,
        changes: vec![Fix],
        write: true,
        branch: Some("fix/esc".into()),
        create_branch: true,
        message: Some("Include boundary".into()),
    };
    let base = |changes| {
        Projection::build(
            &snap,
            &profile,
            &lesson,
            Selection {
                changes,
                ..request.clone()
            },
            None,
        )
    };
    for invalid in [
        vec![],
        vec![Guide],
        vec![Test],
        vec![Fix, Guide],
        vec![Fix, Fix],
    ] {
        assert!(base(invalid).is_err());
    }
    let proposal = base(vec![Fix]).unwrap();
    assert!(proposal.ready());
    let work = proposal.disk.as_ref().unwrap();
    let held = &work.0["src/escape.rs"];
    assert!(held.starts_with(
        "\u{feff}// after capture\r\n// further local note\r\n// staged owner note\r\n"
    ));
    assert!(held.contains("let p =") && held.contains("<= 600"));
    let commit = proposal.commit.as_ref().unwrap();
    assert!(commit.0["src/escape.rs"].contains("let p ="));
    assert!(!commit.0["src/escape.rs"].contains("owner note"));
    assert!(!commit.0.contains_key("tests/contract.rs"));
    assert_eq!(proposal.edits.len(), 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), current);
    assert!(!root.join(".git/refs/heads/fix").exists());
    assert!(proposal.revalidate(&snap).is_ok());
    fs::write(&path, current.replace("ms - t < 600", "ms - t < 520")).unwrap();
    assert!(proposal.revalidate(&snap).is_err());
    let blocked = base(vec![Fix]).unwrap();
    assert!(!blocked.ready());
    assert!(blocked.views.iter().any(|entry| entry.blocked.is_some()
        && entry.current.contains("520")
        && entry.base.contains("< 600")
        && entry.proposal.contains("<= 600")));
    fs::write(&path, &current).unwrap();
    let all = base(vec![Fix, Rename, Test, Guide]).unwrap();
    assert!(all.ready());
    assert_eq!(all.edits.len(), 3);
    assert!(all.commit.as_ref().unwrap().0["src/escape.rs"].contains("prior_press_ms"));
    git(root, &["add", "src/escape.rs"]);
    assert!(all.revalidate(&snap).is_err());
}

#[cfg(unix)]
#[tokio::test]
#[ignore = "uses Git and the installed Rust toolchain on a disposable local project"]
async fn verified_transfer_rechecks_both_selections_and_restores_only_its_write() {
    use crate::{
        project_contracts::{review_kit, SOURCE},
        project_git::tests::git,
        project_review::Verdict,
        project_snapshot::ProjectReviews,
    };
    use mika_core::{bgjobs::JobBoard, work_order::WorkOrders, EventBus};
    use std::{io::Write, time::Duration};
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("Проект владельца");
    fs::create_dir(&root).unwrap();
    git(&root, &["init", "--template=", "--initial-branch=main"]);
    let kit = review_kit();
    kit.write(&root).unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-m", "initial"]);
    let original = git(&root, &["rev-parse", "HEAD"]);
    let path = root.join(SOURCE);
    let staged = format!("// staged owner note\n{}", kit.0[SOURCE]);
    fs::write(&path, &staged).unwrap();
    git(&root, &["add", SOURCE]);
    let index = fs::read(root.join(".git/index")).unwrap();
    let disk = format!("// further local note\n{staged}");
    fs::write(&path, &disk).unwrap();

    let bus = EventBus::new(128);
    let reviews = ProjectReviews::default();
    let jobs = JobBoard::new(bus.clone());
    let selected = root.clone();
    let orders = WorkOrders::new(bus);
    let view = reviews
        .open(orders.clone(), 51, move || {
            Ok(Some((vec![selected], vec![])))
        })
        .await
        .unwrap()
        .unwrap();
    let request = Selection {
        profile: 0,
        changes: vec![Part::Fix],
        write: true,
        branch: Some("fix/esc".into()),
        create_branch: true,
        message: Some("Include boundary".into()),
    };
    assert!(reviews.prepare_changes(51, request.clone()).is_err());
    let plan = reviews.plan_checks(51, 0).unwrap();
    let job = reviews
        .begin_checks(51, &plan.ticket, jobs.clone())
        .unwrap();
    jobs.wait(job, Duration::from_secs(480))
        .await
        .expect("finished");
    let run = reviews.check_status(51).unwrap().unwrap();
    assert_eq!(run.verdict, Some(Verdict::Verified));
    assert_eq!(contents(&root, SOURCE), disk);
    let catalog = reviews.change_catalog(51, 0).unwrap();
    assert_eq!(catalog.fragments.len(), 4);
    assert!(catalog.git);
    let first = reviews.prepare_changes(51, request.clone()).unwrap();
    let key = first.ticket.unwrap();
    let wrong = Selection {
        write: false,
        ..request.clone()
    };
    assert!(matches!(
        reviews.execute_changes(51, &key, wrong, || false),
        Err(Reason::Unapproved)
    ));
    assert!(reviews
        .execute_changes(51, &key, request.clone(), || false)
        .is_err());

    let stale = reviews.prepare_changes(51, request.clone()).unwrap();
    let overlap = disk.replace("ms - t < 600", "ms - t < 587");
    fs::write(&path, &overlap).unwrap();
    assert!(matches!(
        reviews.execute_changes(51, &stale.ticket.unwrap(), request.clone(), || false),
        Err(Reason::Changed)
    ));
    assert_eq!(contents(&root, SOURCE), overlap);
    let conflict = reviews.prepare_changes(51, request.clone()).unwrap();
    assert!(conflict.ticket.is_none());
    assert_eq!(conflict.views[0].current, overlap);
    assert_eq!(conflict.views[0].base, disk);
    assert!(conflict.views[0].blocked.is_some());
    let current = format!("\u{feff}// after capture\r\n{}", disk.replace('\n', "\r\n"));
    fs::write(&path, &current).unwrap();
    let cancelled = reviews.prepare_changes(51, request.clone()).unwrap();
    assert!(matches!(
        reviews.execute_changes(51, &cancelled.ticket.unwrap(), request.clone(), || true),
        Err(Reason::Revoked)
    ));
    assert_eq!(git(&root, &["branch", "--list", "fix/esc"]), "");
    assert_eq!(contents(&root, SOURCE), current);
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    let stopped = reviews
        .prepare_changes(51, request.clone())
        .unwrap()
        .ticket
        .unwrap();
    let visits = std::cell::Cell::new(0usize);
    let stop_during_probe = || {
        visits.set(visits.get() + 1);
        if visits.get() == 2 {
            assert!(reviews.stop_changes(51, &stopped).unwrap());
        }
        false
    };
    assert!(matches!(
        reviews.execute_changes(51, &stopped, request.clone(), stop_during_probe),
        Err(Reason::Revoked)
    ));
    assert!(reviews.change_catalog(51, 0).unwrap().running.is_none());
    assert_eq!(contents(&root, SOURCE), current);
    let preview = reviews.prepare_changes(51, request.clone()).unwrap();
    let ticket = preview.ticket.as_deref().unwrap();
    assert_ne!(preview.trees[0].version, preview.trees[1].version);
    let receipt = reviews
        .execute_changes(51, ticket, request.clone(), || false)
        .unwrap();
    assert_eq!(receipt.checked.len(), 2);
    for proof in &receipt.checked {
        assert_eq!(proof.tests.len(), 2);
        assert_eq!(proof.tests[0].passed(), 48);
        assert_eq!(proof.tests[1].passed(), 4);
        assert_eq!(proof.extra.len(), 1);
        assert_ne!(
            proof.suite, run.suite,
            "A subset omitting the new test needs its own suite"
        );
        assert!(proof.tests.iter().all(|test| test.suite == proof.suite));
        assert!(proof.extra[0].accepted);
        assert!(proof.tests.iter().all(|t| t.version == proof.version));
    }
    let expected = current.replace("ms - t < 600", "ms - t <= 600");
    assert_eq!(contents(&root, SOURCE), expected);
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), original);
    assert_eq!(git(&root, &["rev-parse", "fix/esc^"]), original);
    assert_eq!(git(&root, &["show", ":src/escape.rs"]), staged);
    assert_eq!(
        git(&root, &["show", "fix/esc:src/escape.rs"]),
        kit.0[SOURCE].replace("ms - t < 600", "ms - t <= 600")
    );
    assert_eq!(
        git(&root, &["diff", "--name-only", "HEAD", "fix/esc"]),
        "src/escape.rs\n"
    );
    assert_eq!(
        git(&root, &["rev-parse", "fix/esc^{tree}"]).trim(),
        receipt.branch.as_ref().unwrap().tree
    );
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    git(&root, &["fsck", "--strict"]);
    assert!(!root.join("target").exists());
    assert!(reviews
        .execute_changes(51, ticket, request.clone(), || false)
        .is_err());
    assert!(reviews.undo_changes(51, "foreign").is_err());
    let post = reviews.change_catalog(51, 0).unwrap();
    assert_eq!(post.undo.as_ref().unwrap().ticket, ticket);
    fs::write(&path, format!("// new change\n{expected}")).unwrap();
    assert!(reviews.undo_changes(51, ticket).is_err());
    fs::write(&path, expected).unwrap();
    reviews.undo_changes(51, ticket).unwrap();
    assert_eq!(contents(&root, SOURCE), current);
    assert!(reviews.undo_changes(51, ticket).is_err());
    assert_eq!(git(&root, &["rev-parse", "fix/esc^"]), original);
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    let restored = reviews.change_catalog(51, 0).unwrap();
    assert!(restored.undo.is_none());
    if let Some(out) = std::env::var_os("MIKA_TEST_CHANGES") {
        let bytes=serde_json::to_vec(&serde_json::json!({"view":view,"run":run,"plan":plan,"catalog":catalog,"preview":preview,"receipt":receipt,"conflict":conflict,"post":post,"restored":restored})).unwrap();
        fs::File::options()
            .create_new(true)
            .write(true)
            .open(out)
            .unwrap()
            .write_all(&bytes)
            .unwrap();
    }
    let branch = Selection {
        changes: vec![],
        write: false,
        branch: Some("other/esc".into()),
        message: None,
        ..request
    };
    let create = Selection {
        branch: Some("split/esc".into()),
        ..branch.clone()
    };
    let draft = reviews.prepare_changes(51, create.clone()).unwrap();
    assert!(draft.trees.is_empty() && draft.tools.is_empty());
    let created = reviews
        .execute_changes(51, &draft.ticket.unwrap(), create.clone(), || false)
        .unwrap();
    assert!(created.checked.is_empty() && created.written.is_empty());
    assert_eq!(git(&root, &["rev-parse", "split/esc"]), original);
    let commit = Selection {
        changes: vec![Part::Fix, Part::Test, Part::Guide],
        create_branch: false,
        message: Some("Include boundary, test and instructions".into()),
        ..create
    };
    let draft = reviews.prepare_changes(51, commit.clone()).unwrap();
    let completed = reviews
        .execute_changes(51, &draft.ticket.unwrap(), commit, || false)
        .unwrap();
    assert_eq!(completed.checked.len(), 1);
    assert_eq!(completed.checked[0].extra.len(), 2);
    assert_eq!(completed.checked[0].suite, run.suite);
    assert!(completed.written.is_empty());
    assert_eq!(
        git(&root, &["diff", "--name-only", "HEAD", "split/esc"]),
        "README.md\nsrc/escape.rs\ntests/contract.rs\n"
    );
    assert_eq!(contents(&root, SOURCE), current);
    assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
    assert_eq!(git(&root, &["rev-parse", "HEAD"]), original);
    git(&root, &["fsck", "--strict", "--no-dangling"]);
    let pending = reviews.prepare_changes(51, branch.clone()).unwrap();
    orders.stop_control();
    assert!(reviews
        .execute_changes(51, &pending.ticket.unwrap(), branch, || false)
        .is_err());
    reviews.shutdown().await.unwrap();
    assert_eq!(git(&root, &["branch", "--list", "other/esc"]), "");
}
