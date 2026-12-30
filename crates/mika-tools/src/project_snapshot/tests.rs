use super::*;
use mika_core::{
    policy::gate::selected_project,
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};
use std::{
    fs,
    path::{Path, PathBuf},
};
fn task() -> OrderContext {
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(
        Goal::new("Объясни приложение и мои несохранённые изменения"),
        Scope::default(),
    );
    OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    }
}
fn put(root: &Path, name: &str, body: impl AsRef<[u8]>) -> PathBuf {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, body).unwrap();
    path
}
fn editor(path: PathBuf, bytes: &[u8], version: u64) -> EditorBuffer {
    EditorBuffer {
        path,
        version,
        base: None,
        bytes: bytes.to_owned(),
    }
}

#[test]
fn project_snapshot_keeps_dirty_buffer_and_filters_paths() {
    let temp = tempfile::tempdir().unwrap();
    let selected = temp.path().join("left/App");
    let sibling = temp.path().join("right/App");
    let disk = b"\xef\xbb\xbf// manual\r\nfn main() {}\r\n";
    let buffer = b"\xef\xbb\xbf// manual\r\nfn main() { test(); }\r\n";
    let file = put(&selected, "src/main.rs", disk);
    let other = put(&sibling, "src/main.rs", "SIBLING_MARKER");
    put(&selected, "private/source.txt", "PRIVATE_MARKER");
    put(&selected, ".env", "TOKEN=PRIVATE_MARKER");
    put(
        &selected,
        "config.toml",
        "api_key = \"HARDCODED_MARKER_72019\"",
    );
    put(&selected, "cert.pem", "PRIVATE_MARKER");
    put(&selected, "target/debug/main.rs", "generated");
    put(&selected, "node_modules/pkg/index.js", "generated");
    put(&selected, ".gitignore", "local-data/\n*.private.ts\n");
    put(&selected, "local-data/notes.md", "PRIVATE_MARKER");
    put(&selected, "src/loader.private.ts", "PRIVATE_MARKER");
    put(&selected, "src/binary.rs", [0, 2, 0, 9]);
    put(&selected, "src/lib.rs", "pub fn test() {}\n");
    put(
        &selected,
        "Cargo.toml",
        "[package]\nname=\"app\"\nversion=\"0.1.0\"\n",
    );
    put(&selected, "src/too_big.rs", vec![b'z'; MAX_FILE + 1]);
    put(
        &selected,
        "build.rs",
        "fn main(){std::fs::write(\"RAN.txt\", \"BAD\").unwrap();}",
    );
    fs::hard_link(&other, selected.join("linked.rs")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&sibling, selected.join("outside")).unwrap();
        std::os::unix::fs::symlink(&other, selected.join("hidden.rs")).unwrap();
    }
    let c = task();
    let grant = selected_project(
        c.clone(),
        vec![selected.clone()],
        vec![selected.join("private")],
    )
    .unwrap();
    let snap = snapshot_project(
        grant,
        &[
            editor(file.clone(), buffer, 31),
            editor(other.clone(), b"OUTSIDE_EDITOR_BUFFER", 32),
            editor(selected.join("src/new.rs"), b"// unsaved new file", 33),
        ],
    )
    .unwrap();
    let report = snap.overview();
    assert!(!report.complete);
    assert!(!report.command_started);
    assert!(!report.network_allowed);
    let main = report
        .files
        .iter()
        .find(|f| f.path == "src/main.rs")
        .unwrap();
    assert_eq!(main.disk.as_ref().unwrap().sha256, hash(disk));
    assert_eq!(main.editor, Some(31));
    assert_eq!(main.active.sha256, hash(buffer));
    assert_eq!(main.active.encoding, Encoding::Utf8Bom);
    assert_eq!(main.active.lines, Lines::Crlf);
    assert_eq!(snap.read_file(main.id).unwrap(), buffer);
    let new = report
        .files
        .iter()
        .find(|f| f.path == "src/new.rs")
        .unwrap();
    assert_eq!(new.editor, Some(33));
    assert!(new.disk.is_none());
    assert!(report.files.iter().any(|f| f.path == "src/lib.rs"));
    for reason in [
        Reason::Outside,
        Reason::Excluded,
        Reason::Private,
        Reason::Generated,
        Reason::Ignored,
        Reason::Binary,
        Reason::Linked,
        Reason::TooLarge,
    ] {
        assert!(
            report.skips.iter().any(|s| s.reason == reason),
            "{reason:?}"
        );
    }
    let view = serde_json::to_string(report).unwrap();
    let work = snap.copy_path().to_owned();
    assert!(!work.starts_with(&selected) && !selected.starts_with(&work));
    assert!(!work.join("0/.git").exists());
    for marker in [
        "PRIVATE_MARKER",
        "SIBLING_MARKER",
        "OUTSIDE_EDITOR_BUFFER",
        "HARDCODED_MARKER_72019",
        "fn main()",
        "right/App",
    ] {
        assert!(!view.contains(marker));
        for f in &report.files {
            assert!(
                !String::from_utf8_lossy(&snap.read_file(f.id).unwrap()).contains(marker)
                    || marker == "fn main()"
            );
        }
    }
    assert!(!selected.join("RAN.txt").exists());
    assert_eq!(fs::read(&file).unwrap(), disk);
    assert_eq!(fs::read(&other).unwrap(), b"SIBLING_MARKER");
    assert!(!selected.join("src/new.rs").exists());
    c.orders.stop_control();
    assert_eq!(snap.read_file(main.id), Err(Reason::Revoked));
    drop(snap);
    assert!(!work.exists());
    assert_eq!(fs::read(file).unwrap(), disk);
}

#[cfg(unix)]
#[test]
fn project_snapshot_distinguishes_head_index_disk_and_buffer_without_hooks() {
    // All Git commands only construct this private, synthetic fixture.
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("demo");
    fs::create_dir(&root).unwrap();
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .current_dir(&root)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .args([
                "-c",
                "core.hooksPath=/dev/null",
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@localhost",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{:?}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "--template=", "--initial-branch=main"]);
    put(&root, "src/main.rs", "// version in head\n");
    put(&root, "src/lib.rs", "// unchanged\n");
    put(&root, "remove.rs", "// owner removed\n");
    put(&root, "delete.rs", "// owner staged deletion\n");
    git(&["add", "."]);
    git(&["commit", "-m", "fixture"]);
    put(&root, "src/main.rs", "// staged\n");
    put(&root, "src/added.rs", "// added\n");
    fs::remove_file(root.join("delete.rs")).unwrap();
    git(&["add", "-A"]);
    fs::remove_file(root.join("remove.rs")).unwrap();
    let file = put(&root, "src/main.rs", "// staged and edited again\n");
    put(&root, "work.txt", "untracked\n");
    let client = editor(file.clone(), b"// editor only\n", 5);
    for version in ["2", "4"] {
        git(&["update-index", "--index-version", version]);
        git(&["config", "core.fsmonitor", "touch DO_NOT_RUN"]);
        let pre = fs::read(root.join(".git/index")).unwrap();
        let c = task();
        let scope = selected_project(c.clone(), vec![root.clone()], vec![]).unwrap();
        let snap = snapshot_project(scope, std::slice::from_ref(&client)).unwrap();
        let view = snap.overview();
        let repo = &view.git[0];
        assert_eq!(repo.state, GitState::Ready);
        assert_eq!(repo.branch.as_deref(), Some("main"));
        assert_eq!(repo.head.as_ref().unwrap().len(), 40);
        assert_eq!(repo.index_version.as_ref().unwrap(), &hash(&pre));
        let find = |path: &str| view.files.iter().find(|f| f.path == path).unwrap();
        let main = find("src/main.rs");
        assert_eq!(main.vcs.disk, DiskChange::Modified);
        assert_eq!(main.vcs.staged, Some(true));
        assert_ne!(main.disk.as_ref().unwrap().sha256, main.active.sha256);
        assert_eq!(find("src/lib.rs").vcs.disk, DiskChange::Unchanged);
        assert_eq!(find("src/added.rs").vcs.staged, Some(true));
        assert_eq!(find("work.txt").vcs.disk, DiskChange::Untracked);
        assert!(repo
            .deleted
            .iter()
            .any(|r| r.path == "remove.rs" && !r.staged));
        assert!(repo
            .deleted
            .iter()
            .any(|r| r.path == "delete.rs" && r.staged));
        assert_eq!(snap.read_file(main.id).unwrap(), b"// editor only\n");
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "// staged and edited again\n"
        );
        assert_eq!(fs::read(root.join(".git/index")).unwrap(), pre);
        assert!(!snap.copy_path().join("0/.git").exists());
        assert!(!root.join("DO_NOT_RUN").exists());
        git(&["config", "--unset", "core.fsmonitor"]);
    }
    // A fresh clone normally stores HEAD's commit and trees in a pack.
    git(&["gc", "--quiet"]);
    let scope = selected_project(task(), vec![root.clone()], vec![]).unwrap();
    let snap = snapshot_project(scope, &[]).unwrap();
    let packed = snap.overview();
    assert_eq!(packed.git[0].state, GitState::Ready);
    assert_eq!(
        packed
            .files
            .iter()
            .find(|file| file.path == "src/added.rs")
            .unwrap()
            .vcs
            .staged,
        Some(true)
    );
    assert_eq!(
        packed
            .files
            .iter()
            .find(|file| file.path == "src/lib.rs")
            .unwrap()
            .vcs
            .staged,
        Some(false)
    );
    assert!(packed.git[0]
        .deleted
        .iter()
        .any(|f| f.path == "delete.rs" && f.staged));

    // A damaged pack index must not produce false "no changes" claims.
    let idx = fs::read_dir(root.join(".git/objects/pack"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|p| p.extension().is_some_and(|ext| ext == "idx"))
        .unwrap();
    let mut bad = fs::read(&idx).unwrap();
    bad[20] ^= 1;
    // Git marks the generated index read-only. Simulate replacement with
    // a separate file inside the temporary test repository.
    let replacement = root.join("broken-index");
    fs::write(&replacement, bad).unwrap();
    fs::rename(replacement, &idx).unwrap();
    let scope = selected_project(task(), vec![root.clone()], vec![]).unwrap();
    let snap = snapshot_project(scope, &[]).unwrap();
    assert_eq!(snap.overview().git[0].state, GitState::IndexOnly);
    assert!(snap.overview().files.iter().all(|f| f.vcs.staged.is_none()));
}

#[test]
fn a_git_pointer_never_expands_the_selected_directory() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("worktree");
    put(&root, ".git", "gitdir: ../private\n");
    put(&root, "hello.py", "print('hello')\n");
    put(
        dir.path(),
        "private/HEAD",
        "ref: refs/heads/SECRET_BRANCH\n",
    );
    let scope = selected_project(task(), vec![root], vec![]).unwrap();
    let snap = snapshot_project(scope, &[]).unwrap();
    assert_eq!(snap.overview().git[0].state, GitState::Unavailable);
    assert!(!serde_json::to_string(snap.overview())
        .unwrap()
        .contains("SECRET_BRANCH"));
    assert_eq!(snap.overview().files.len(), 1);
}

#[test]
fn stale_duplicate_and_sensitive_edits_do_not_replace_a_disk_version() {
    let dir = tempfile::tempdir().unwrap();
    let chosen = dir.path().to_path_buf();
    let stale = put(&chosen, "a.py", "print('changed')\n");
    let duplicate = put(&chosen, "b.py", "print('second')\n");
    let sensitive = put(&chosen, "c.py", "print('third')\n");
    let mut first = editor(stale, b"print('old')\n", 2);
    first.base = Some(hash(b"unknown base"));
    let mut utf = vec![0xff, 0xfe];
    for n in "// Привет\r\n".encode_utf16() {
        utf.extend(n.to_le_bytes());
    }
    put(&chosen, "sample.rs", utf.clone());
    let scope = selected_project(task(), vec![chosen], vec![]).unwrap();
    let snap = snapshot_project(
        scope,
        &[
            first,
            editor(duplicate.clone(), b"one", 4),
            editor(duplicate, b"two", 1),
            editor(sensitive, b"password='PRIVATE_VALUE_IN_BUFFER'", 2),
        ],
    )
    .unwrap();
    assert_eq!(snap.overview().files.len(), 1);
    assert_eq!(
        snap.overview()
            .skips
            .iter()
            .filter(|s| s.reason == Reason::Conflict)
            .count(),
        2
    );
    assert_eq!(snap.read_file(0).unwrap(), utf);
    assert_eq!(snap.preview(0).unwrap().text, "// Привет\r\n");
    assert_eq!(snap.read_file(1), Err(Reason::Outside));
    fs::write(snap.copy_path().join("0/sample.rs"), "changed in copy").unwrap();
    assert_eq!(snap.read_file(0), Err(Reason::Changed));
}

#[tokio::test]
async fn project_review_closes_only_the_selected_session_and_drops_its_files() {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), "demo.rs", "fn main() {}\n");
    let orders = WorkOrders::new(EventBus::new(64));
    let review = ProjectReviews::default();
    let pick = || {
        let path = root.path().to_owned();
        move || Ok(Some((vec![path], vec![])))
    };
    let overview = review
        .open(orders.clone(), 21, pick())
        .await
        .unwrap()
        .unwrap();
    let copy = review.test_path().unwrap();
    assert!(copy.exists());
    assert_eq!(overview.files.len(), 1);
    assert!(review.is_open(21));
    assert_eq!(review.read(21, 0).unwrap().text, "fn main() {}\n");
    assert!(review.open(orders.clone(), 22, pick()).await.is_err());
    assert!(!review.close(22).await.unwrap());
    assert!(review.is_open(21));
    assert!(review.read(22, 0).is_err());
    assert!(review.close(21).await.unwrap());
    assert!(!copy.exists());
    assert!(orders.active().is_empty());
    assert!(review.read(21, 0).is_err());
    assert!(review
        .open(orders.clone(), 23, pick())
        .await
        .unwrap()
        .is_some());
    let path = review.test_path().unwrap();
    assert_eq!(orders.stop_control(), 1);
    assert!(review.read(23, 0).is_err());
    tokio::time::timeout(std::time::Duration::from_secs(3), async {
        while path.exists() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!review.is_open(23));
    assert!(review
        .open(orders.clone(), 24, || Ok(None))
        .await
        .unwrap()
        .is_none());
    assert!(orders.active().is_empty());
    assert_eq!(
        fs::read_to_string(root.path().join("demo.rs")).unwrap(),
        "fn main() {}\n"
    );
}

#[tokio::test]
async fn delayed_project_selection_cannot_escape_the_stop_fence() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "late.txt", "DELAYED_INPUT");
    let path = dir.path().to_owned();
    let orders = WorkOrders::new(EventBus::new(64));
    let review = ProjectReviews::default();
    let (started, ready) = tokio::sync::oneshot::channel();
    let (release, wait) = std::sync::mpsc::channel();
    let open = review.open(orders.clone(), 29, move || {
        let _ = started.send(());
        let _ = wait.recv_timeout(std::time::Duration::from_secs(1));
        Ok(Some((vec![path], vec![])))
    });
    let cancel = async {
        ready.await.unwrap();
        assert_eq!(orders.stop_control(), 1);
        let _ = release.send(());
    };
    let (result, _) = tokio::join!(open, cancel);
    assert!(result.is_err());
    assert!(orders.active().is_empty());
    assert!(!review.is_open(29));
    assert!(review.test_path().is_none());
}

#[test]
fn real_source_and_local_secrets_are_classified_separately() {
    const MARKER: &str = "fixture-LiveValue-Kz6j1mQ0";
    mika_core::journal::remember_secret(MARKER);
    for value in [
        MARKER,
        "key=redacted_12345678910",
        "const key = \"redacted_12345678\";",
        "Authorization: Basic redacted_12345678",
        "api_key=12345678",
        "let s = \"123456:abcdefghijklmnopqrstuvwxyz1234567\";",
        "https://user:password@host",
    ] {
        assert_eq!(
            filters::inspect(value.as_bytes()).unwrap_err(),
            Reason::Private
        );
    }
    for code in [
        "let key = entry.id();\nlet token = cancel.child_token();\n",
        "function onKey(e) { const key = e.key; return key === 'Enter' }\n",
        "let tokens = iter.take(22);\n",
    ] {
        assert!(filters::inspect(code.as_bytes()).is_ok(), "{code}");
    }
}

#[test]
fn two_selected_copies_keep_identity_and_report_unusable_index() {
    let temp = tempfile::tempdir().unwrap();
    let first = temp.path().join("one/same");
    let second = temp.path().join("two/same");
    put(&first, "lib.rs", "pub const V: i32 = 1;");
    put(&second, "lib.rs", "pub const V: i32 = 2;");
    put(&first, ".git/HEAD", "ref: refs/heads/lab\n");
    put(&first, ".git/index", b"DIRC\0\0\0\x04\xff\xff\xff\xff");
    let scope = selected_project(task(), vec![first, second], vec![]).unwrap();
    let snap = snapshot_project(scope, &[]).unwrap();
    let view = snap.overview();
    assert_eq!(view.git[0].state, GitState::Unavailable);
    assert_eq!(view.git[1].state, GitState::Absent);
    assert_eq!(view.files.len(), 2);
    assert_ne!(view.files[0].root, view.files[1].root);
    assert!(snap.preview(0).unwrap().text.ends_with("1;"));
    assert!(snap.preview(1).unwrap().text.ends_with("2;"));
    assert!(!view.complete);
}

#[cfg(unix)]
#[test]
fn ignored_directory_does_not_read_through_a_linked_rules_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("repo");
    let rules = put(temp.path(), "external", "anything-else.rs\n");
    put(&root, "main.rs", "fn main() {}");
    put(&root, "src/private.rs", "fixture");
    std::os::unix::fs::symlink(rules, root.join("src/.gitignore")).unwrap();
    let scope = selected_project(task(), vec![root], vec![]).unwrap();
    let snap = snapshot_project(scope, &[]).unwrap();
    let view = snap.overview();
    assert_eq!(view.files.len(), 1);
    assert_eq!(view.files[0].path, "main.rs");
    assert!(view.skips.iter().any(|o| o.reason == Reason::IgnoreRules));
}

#[tokio::test]
async fn second_picker_can_check_owner_before_prompting() {
    let review = ProjectReviews::default();
    let orders = WorkOrders::new(EventBus::new(16));
    let result = review
        .open(orders, 35, || {
            if !mika_core::work_order::current().is_some_and(|o| o.claim_control()) {
                return Err(Reason::Revoked);
            }
            Ok(None)
        })
        .await;
    assert!(matches!(result, Ok(None)));
}

#[test]
fn protected_roots_and_control_markers_never_enter_project_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let marker = "fixture-not-a-credential-q34rU7";
    mika_core::journal::remember_secret(marker);
    for folder in [
        ".ssh/project",
        ".git/configuration",
        ".aws/profile",
        ".gnupg",
        marker,
    ] {
        let root = dir.path().join(folder);
        put(&root, "active.rs", "fn main() {}");
        let scope = selected_project(task(), vec![root], vec![]).unwrap();
        assert!(
            matches!(snapshot_project(scope, &[]), Err(Reason::Private)),
            "{folder}"
        );
    }
    let root = dir.path().join("workspace");
    let skip = root.join(marker);
    put(&root, "main.rs", "fn main() {}");
    put(&skip, "ignored.rs", "fn skipped() {}");
    let scope = selected_project(task(), vec![root], vec![skip]).unwrap();
    let review = snapshot_project(scope, &[]).unwrap();
    assert_eq!(review.overview().files.len(), 1);
    assert!(!serde_json::to_string(review.overview())
        .unwrap()
        .contains(marker));
}

#[tokio::test]
async fn native_window_shutdown_releases_the_copy_even_without_a_webview() {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), "demo.rs", "pub fn demo() {}");
    let path = root.path().to_owned();
    let orders = WorkOrders::new(EventBus::new(32));
    let review = ProjectReviews::default();
    review
        .open(orders.clone(), 77, move || Ok(Some((vec![path], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let copy = review.test_path().unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o077, 0);
    }
    review.shutdown().await.unwrap();
    assert!(!review.is_open(77));
    assert!(review.read(77, 0).is_err());
    assert!(!copy.exists());
    assert!(orders.active().is_empty());
    review.shutdown().await.unwrap();
}

#[test]
fn editor_lease_is_file_specific_and_retains_a_dirty_warning_after_disconnect() {
    let root = tempfile::tempdir().unwrap();
    put(root.path(), "a.rs", "fn a() {}");
    put(root.path(), "b.rs", "fn b() {}");
    let scope = selected_project(task(), vec![root.path().to_owned()], vec![]).unwrap();
    let snapshot = snapshot_project(scope, &[]).unwrap();
    assert!(!snapshot.editor_paired(0));
    let lease = snapshot.editor_leases[0].clone();
    assert!(snapshot.editor_paired(0));
    assert!(!snapshot.editor_paired(1));
    drop(lease);
    assert!(!snapshot.editor_paired(0));
    let lease = snapshot.editor_leases[0].clone();
    lease.store(true, std::sync::atomic::Ordering::Release);
    drop(lease);
    assert!(snapshot.editor_paired(0));
    assert!(!snapshot.editor_paired(1));
}
