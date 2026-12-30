use super::*;
use crate::{
    project_apply::plan_apply,
    project_examples::{exercise, tests::capture},
    project_profiles::Language,
};
use std::{fs, path::Path, process::Command};

pub(crate) fn git(root: &Path, args: &[&str]) -> String {
    let result = Command::new("git")
        .current_dir(root)
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .args([
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "user.name=Fixture",
            "-c",
            "user.email=test@localhost",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{:?}",
        String::from_utf8_lossy(&result.stderr)
    );
    String::from_utf8(result.stdout).unwrap()
}

pub(crate) fn init(root: &Path, format: &str) -> String {
    git(
        root,
        &["init", "--template=", "--initial-branch=main", format],
    );
    exercise(Language::Rust).write(root).unwrap();
    fs::write(root.join("unrelated.md"), "outside the chosen change\n").unwrap();
    git(root, &["add", "."]);
    git(root, &["commit", "-m", "fixture"]);
    git(root, &["rev-parse", "HEAD"]).trim().to_owned()
}

#[test]
fn selected_commit_excludes_foreign_hunks_and_rechecks_tree() {
    for format in ["--object-format=sha1", "--object-format=sha256"] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let parent = init(root, format);
        let name = "src/escape.rs";
        let file = root.join(name);
        let pristine = fs::read_to_string(&file).unwrap();
        git(root, &["gc", "--prune=now", "--quiet"]);
        let staged = format!("// staged by owner\n{pristine}");
        fs::write(&file, &staged).unwrap();
        git(root, &["add", name]);
        let disk = format!("// owner on disk\n{staged}");
        fs::write(&file, &disk).unwrap();
        let editor = format!("// owner in editor\n{disk}");
        let desired = format!(
            "// owner in editor\n// owner on disk\n// staged by owner\n{}",
            include_str!("../project_examples/templates/escape.rs.in")
        );
        let index = fs::read(root.join(".git/index")).unwrap();
        let snap = capture(root);
        let repo = Base::capture(snap.source_scope(), 0, &snap.overview().git[0]).unwrap();
        let clean = repo.read(name).unwrap().unwrap();
        assert_eq!(clean, pristine.as_bytes());
        let output = plan_apply(editor.as_bytes(), &clean, desired.as_bytes()).unwrap();
        let edits = vec![Edit {
            path: name.into(),
            before: Some(clean),
            after: output.bytes.clone(),
        }];
        let before = repo
            .prepare("fix/esc", true, Some("Fix repeated key-down"), &edits)
            .unwrap();
        assert!(!root.join(".git/refs/heads/fix").exists());
        assert!(repo.prepare("main", true, Some("bad"), &edits).is_err());
        assert!(repo.prepare("fix/esc", false, Some("bad"), &edits).is_err());
        for bad in [
            "../away",
            "a.lock",
            "a/..",
            "a\\b",
            "a:stream",
            "a/b..c",
            "--oops",
            "aux",
            "refs/heads/other",
        ] {
            assert!(
                repo.prepare(bad, true, Some("bad"), &edits).is_err(),
                "{bad}"
            );
        }
        let lock = root.join(".git/index.lock");
        fs::write(&lock, "owned").unwrap();
        assert!(before.install().is_err());
        assert_eq!(fs::read_to_string(&lock).unwrap(), "owned");
        fs::remove_file(&lock).unwrap();
        let hold = root.join(".git/refs/heads/fix");
        fs::create_dir_all(&hold).unwrap();
        fs::write(hold.join("esc"), format!("{parent}\n")).unwrap();
        assert!(before.install().is_err());
        assert_eq!(
            fs::read_to_string(hold.join("esc")).unwrap(),
            format!("{parent}\n")
        );
        fs::remove_file(hold.join("esc")).unwrap();
        let branch = before.install().unwrap();
        let commit = branch.commit.as_deref().unwrap();
        assert_eq!(branch.parent, parent);
        assert_eq!(git(root, &["rev-parse", "HEAD"]).trim(), parent);
        assert_eq!(git(root, &["rev-parse", "fix/esc"]).trim(), commit);
        assert_eq!(git(root, &["rev-parse", "fix/esc^"]).trim(), parent);
        assert_eq!(
            git(root, &["rev-parse", "fix/esc^{tree}"]).trim(),
            branch.tree
        );
        assert_eq!(
            git(root, &["diff", "--name-only", "HEAD", "fix/esc"]).trim(),
            name
        );
        assert_eq!(
            git(root, &["show", "fix/esc:src/escape.rs"]).as_bytes(),
            output.bytes
        );
        assert_eq!(git(root, &["show", ":src/escape.rs"]), staged);
        assert_eq!(fs::read_to_string(&file).unwrap(), disk);
        assert!(editor.starts_with("// owner in editor\n"));
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), index);
        assert_eq!(
            git(root, &["branch", "--format=%(refname:short)"]),
            "fix/esc\nmain\n"
        );
        assert!(before.install().is_err());
        git(root, &["fsck", "--strict", "--no-dangling"]);
    }
}

#[test]
fn changed_head_hooks_and_linked_git_storage_never_grant_a_branch() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    init(root, "--object-format=sha1");
    let snap = capture(root);
    let repo = Base::capture(snap.source_scope(), 0, &snap.overview().git[0]).unwrap();
    let plan = repo.prepare("fix/a", true, None, &[]).unwrap();
    let hooks = root.join(".git/hooks");
    fs::create_dir_all(&hooks).unwrap();
    fs::write(
        hooks.join("reference-transaction"),
        "#!/bin/sh\ntouch RAN\n",
    )
    .unwrap();
    assert!(plan.install().is_err());
    assert!(!root.join("RAN").exists());
    fs::remove_file(hooks.join("reference-transaction")).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let link = root.join(".git/refs/heads/fix");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    assert!(plan.install().is_err());
    assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    fs::remove_file(link).unwrap();
    git(root, &["commit", "--allow-empty", "-m", "new base"]);
    assert!(plan.install().is_err());
    assert!(!root.join(".git/refs/heads/fix/a").exists());
}

#[test]
fn a_branch_alone_contains_only_the_reviewed_parent() {
    let temp = tempfile::tempdir().unwrap();
    let parent = init(temp.path(), "--object-format=sha1");
    let snap = capture(temp.path());
    let repo = Base::capture(snap.source_scope(), 0, &snap.overview().git[0]).unwrap();
    let branch = repo
        .prepare("fix/branch-only", true, None, &[])
        .unwrap()
        .install()
        .unwrap();
    assert_eq!(branch.parent, parent);
    assert!(branch.commit.is_none());
    assert_eq!(
        git(temp.path(), &["rev-parse", "fix/branch-only"]).trim(),
        parent
    );
    assert_eq!(
        git(temp.path(), &["branch", "--show-current"]).trim(),
        "main"
    );
}

#[test]
fn a_separate_commit_needs_the_original_branch_receipt_and_an_empty_lock() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let parent = init(root, "--object-format=sha1");
    let snap = capture(root);
    let mut repo = Base::capture(snap.source_scope(), 0, &snap.overview().git[0]).unwrap();
    let name = "fix/step";
    let proposal = repo.prepare(name, true, None, &[]).unwrap();
    let lock = root.join(".git/refs/heads/fix/step.lock");
    fs::create_dir_all(lock.parent().unwrap()).unwrap();
    fs::write(&lock, "owner").unwrap();
    assert_eq!(proposal.verify(), Err(Reason::Busy));
    assert!(proposal.install().is_err());
    assert_eq!(fs::read_to_string(&lock).unwrap(), "owner");
    fs::remove_file(lock).unwrap();
    let branch = proposal.install().unwrap();
    let edits = vec![Edit {
        path: "src/escape.rs".into(),
        before: repo.read("src/escape.rs").unwrap(),
        after: include_bytes!("../project_examples/templates/escape.rs.in").to_vec(),
    }];
    assert!(repo
        .prepare(name, false, Some("Do not infer authority"), &edits)
        .is_err());
    repo.allow_owned(&branch);
    let approved = repo
        .prepare(name, false, Some("Complete reviewed change"), &edits)
        .unwrap();
    let called = std::cell::Cell::new(false);
    assert!(matches!(
        approved.install_while(|| if called.replace(true) {
            Err(Reason::Revoked)
        } else {
            Ok(())
        }),
        Err(Reason::Revoked)
    ));
    assert_eq!(git(root, &["rev-parse", name]).trim(), parent);
    assert_eq!(git(root, &["rev-parse", "HEAD"]).trim(), parent);
    let receipt = approved.install().unwrap();
    assert_eq!(receipt.name, name);
    assert_eq!(receipt.parent, parent);
    assert_eq!(
        git(root, &["rev-parse", name]).trim(),
        receipt.commit.unwrap()
    );
    assert!(approved.install().is_err());
    assert_eq!(git(root, &["rev-parse", "HEAD"]).trim(), parent);
    git(root, &["fsck", "--strict", "--no-dangling"]);
}
