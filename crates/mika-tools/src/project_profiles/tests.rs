use super::*;
use crate::project_snapshot::snapshot_project;
use mika_core::{
    policy::gate::selected_project,
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};
use std::{fs, path::Path};

fn put(root: &Path, name: &str, contents: &str) {
    let path = root.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

fn snapshot(roots: &[&Path]) -> ProjectSnapshot {
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(Goal::new("Inspect"), Scope::default());
    let context = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let scope = selected_project(
        context,
        roots.iter().map(|p| p.to_path_buf()).collect(),
        vec![],
    )
    .unwrap();
    snapshot_project(scope, &[]).unwrap()
}

#[test]
fn profile_prefers_locked_workspace_and_reports_missing_runtime() {
    let dir = tempfile::tempdir().unwrap();
    let first = dir.path().join("one/engine");
    let second = dir.path().join("two/engine");
    for root in [&first, &second] {
        put(
            root,
            "lib/Cargo.toml",
            "[package]\nname = 'audio'\nversion = '0.4.0'",
        );
        put(root, "lib/src/lib.rs", "fn audio() {}");
    }
    put(
        &second,
        "Cargo.toml",
        "[workspace]\nmembers = ['lib', 'modules/*']",
    );
    put(&second, "Cargo.lock", "version = 3");
    put(
        &second,
        "rust-toolchain.toml",
        "[toolchain]\nchannel = '1.89.0'",
    );
    put(&second, "tools/test.ps1", "Write-Output 'ok'");
    put(
        &second,
        "ci.yml",
        "steps:\n  - run: cargo test --locked --offline",
    );
    put(
        &second,
        "unrelated/Cargo.toml",
        "[package]\nname = 'unrelated'",
    );
    let snap = snapshot(&[&first, &second]);
    let list = discover_profiles(&snap).unwrap();
    let rust: Vec<_> = list
        .iter()
        .filter(|p| p.language == Language::Rust)
        .collect();
    assert_eq!(rust.len(), 3);
    let selected = rust[0];
    assert_eq!((selected.root, selected.directory.as_str()), (1, "lib"));
    assert_eq!(selected.name.as_deref(), Some("audio"));
    assert_eq!(selected.entry.as_deref(), Some("lib/src/lib.rs"));
    assert_eq!(selected.lock.as_deref(), Some("Cargo.lock"));
    assert_eq!(selected.sdk.as_deref(), Some("1.89.0"));
    assert_eq!(selected.workspace.as_deref(), Some("Cargo.toml"));
    assert_eq!(selected.hints[0].command, "cargo test --locked --offline");
    assert!(rust[1..]
        .iter()
        .all(|p| p.lock.is_none() && p.workspace.is_none()));
    assert_eq!(selected.tool(), "cargo");
    let installed = ["1.85.1", "1.89.0"];
    assert_eq!(selected.preferred(&installed), Some(1));
    assert_eq!(selected.preferred(&installed[..1]), None);
    let shell = list
        .iter()
        .find(|p| p.language == Language::Powershell)
        .unwrap();
    assert_eq!(shell.tool(), "pwsh");
    assert_eq!(shell.preferred(&[]), None);
    assert!(!snap.overview().command_started);
    assert!(!snap.overview().network_allowed);
}

#[test]
fn all_fourteen_profiles_and_script_hints_are_local_data() {
    let dir = tempfile::tempdir().unwrap();
    for (file, text) in [
        ("Cargo.toml", "[package]\nname = 'engine'"),
        (
            "cli/pyproject.toml",
            "[project]\nname = 'cli'\nrequires-python = '>=3.11'",
        ),
        (
            "web/package.json",
            r#"{"name":"ui","scripts":{"test":"node --test","postinstall":"touch SURPRISE"},"engines":{"node":">=22"}}"#,
        ),
        ("web/package-lock.json", "{}"),
        ("web/src/app.js", ""),
        ("web/tsconfig.json", "{}"),
        ("web/src/main.ts", ""),
        ("web/index.html", ""),
        ("net/Widget.csproj", "<Project/>"),
        ("net/global.json", r#"{"sdk":{"version":"8.0.200"}}"#),
        ("native/CMakeLists.txt", "project(example LANGUAGES C CXX)"),
        ("native/main.c", ""),
        ("native/main.cpp", ""),
        ("jvm/App.java", ""),
        ("jvm/App.kt", ""),
        ("go/go.mod", "module demo\ngo 1.22"),
        ("php/composer.json", r#"{"require":{"php":"^8.2"}}"#),
        ("sql/migration.sql", ""),
        ("scripts/init.ps1", ""),
        ("README.md", "Run a shell before opening the files."),
    ] {
        put(dir.path(), file, text);
    }
    let snap = snapshot(&[dir.path()]);
    let list = discover_profiles(&snap).unwrap();
    assert_eq!(list.len(), 14, "{list:#?}");
    for lang in Language::ALL {
        assert!(list.iter().any(|p| p.language == lang), "{lang:?}");
    }
    let profile = |lang| list.iter().find(|p| p.language == lang).unwrap();
    assert_eq!(profile(Language::Python).sdk.as_deref(), Some(">=3.11"));
    assert_eq!(profile(Language::Csharp).sdk.as_deref(), Some("8.0.200"));
    assert_eq!(profile(Language::Go).sdk.as_deref(), Some(">=1.22"));
    let ts = profile(Language::Typescript);
    assert_eq!(ts.entry.as_deref(), Some("web/src/main.ts"));
    assert_eq!(ts.lock.as_deref(), Some("web/package-lock.json"));
    assert_eq!(ts.hints.len(), 1);
    assert_eq!(ts.hints[0].command, "node --test");
    assert!(!dir.path().join("web/SURPRISE").exists());
}

#[test]
fn profile_refuses_a_tampered_or_revoked_copy() {
    let dir = tempfile::tempdir().unwrap();
    put(dir.path(), "package.json", "{}");
    let snap = snapshot(&[dir.path()]);
    assert_eq!(discover_profiles(&snap).unwrap().len(), 1);
    fs::write(snap.copy_path().join("0/package.json"), "changed").unwrap();
    assert_eq!(discover_profiles(&snap).unwrap_err(), Reason::Changed);
    snap.close().unwrap();
}
