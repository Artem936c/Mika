use super::*;
use crate::{project_profiles::discover_profiles, project_snapshot::snapshot_project};
use mika_core::{
    policy::gate::selected_project,
    work_order::{Goal, OrderContext, Scope, WorkOrders},
    EventBus,
};

pub(crate) fn capture(root: &Path) -> ProjectSnapshot {
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(Goal::new("Local test"), Scope::default());
    let ctx = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let scope = selected_project(ctx, vec![root.to_path_buf()], vec![]).unwrap();
    snapshot_project(scope, &[]).unwrap()
}

#[test]
fn unapproved_project_command_does_not_start() {
    let dir = tempfile::tempdir().unwrap();
    exercise(Language::Rust).write(dir.path()).unwrap();
    fs::write(dir.path().join("build.rs"), "fn main() { panic!(); }").unwrap();
    let snap = capture(dir.path());
    let rust = discover_profiles(&snap).unwrap().remove(0);
    assert!(recognize(&snap, &rust).unwrap().is_none());
    assert!(!snap.overview().command_started);
    assert!(!dir.path().join("target").exists());
    let dir = tempfile::tempdir().unwrap();
    let mut altered = exercise(Language::Rust);
    let assertions = altered.0.get_mut("tests/gestures.rs").unwrap();
    *assertions = assertions.replace(
        "fn hold_is_not_double()",
        "#[ignore]\nfn hold_is_not_double()",
    );
    altered.write(dir.path()).unwrap();
    let snap = capture(dir.path());
    assert!(recognize(&snap, &rust).unwrap().is_none());
    assert!(!dir.path().join("target").exists());
}

#[test]
fn all_profiles_form_complete_dependency_free_exercises() {
    for language in Language::ALL {
        let dir = tempfile::tempdir().unwrap();
        exercise(language).write(dir.path()).unwrap();
        let snap = capture(dir.path());
        let profile = discover_profiles(&snap)
            .unwrap()
            .into_iter()
            .find(|p| p.language == language)
            .unwrap_or_else(|| panic!("{language:?}"));
        let lesson = recognize(&snap, &profile)
            .unwrap()
            .unwrap_or_else(|| panic!("{language:?} / {} skips", snap.overview().skip_count));
        assert_eq!(lesson.language, language);
        assert!(lesson.before.unchanged(dir.path()));
        let fixed = entry(language);
        assert_eq!(lesson.after.0[fixed.path], fixed.fixed);
        assert_eq!(
            lesson.diff.unwrap().added.join("\n"),
            fixed.guard.trim_end()
        );
        assert_ne!(lesson.before.version(), lesson.after.version());
    }
}

#[test]
fn a_leading_rust_note_and_crlf_survive_but_code_is_not_a_comment() {
    let dir = tempfile::tempdir().unwrap();
    let mut files = exercise(Language::Rust);
    let path = "src/escape.rs";
    let text = files.0.get_mut(path).unwrap();
    *text = format!("// Сохранить два нажатия\n{text}").replace('\n', "\r\n");
    files.write(dir.path()).unwrap();
    let snap = capture(dir.path());
    let rust = discover_profiles(&snap).unwrap().remove(0);
    let lesson = recognize(&snap, &rust).unwrap().unwrap();
    assert!(lesson.after.0[path].starts_with("// Сохранить два нажатия\r\n"));
    assert!(lesson.after.0[path].contains("if self.held {\r\n"));
    assert!(files.unchanged(dir.path()));
    fs::write(
        dir.path().join(path),
        format!("// note\ninclude!(\"other.rs\");\n{}", files.0[path]),
    )
    .unwrap();
    let edited = capture(dir.path());
    assert!(recognize(&edited, &rust).unwrap().is_none());
}

#[test]
fn independent_comments_near_a_patch_stay_exact_and_a_real_overlap_blocks_it() {
    let mut files = exercise(Language::Rust);
    let path = "src/escape.rs";
    let note = "        // Сохранить замер нажатия";
    let text = files.0.get_mut(path).unwrap();
    *text = format!(
        "\u{feff}{}// End of module\n",
        text.replace(
            "        self.held = true;",
            &format!("{note}\n        self.held = true;")
        )
    )
    .replace('\n', "\r\n");
    let dir = tempfile::tempdir().unwrap();
    files.write(dir.path()).unwrap();
    let snap = capture(dir.path());
    let profile = discover_profiles(&snap).unwrap().remove(0);
    let lesson = recognize(&snap, &profile).unwrap().unwrap();
    assert!(lesson.after.0[path].contains(&format!("{note}\r\n        if self.held {{")));
    assert!(lesson.after.0[path].starts_with('\u{feff}'));
    assert!(lesson.after.0[path].ends_with("// End of module\r\n"));
    assert!(files.unchanged(dir.path()));
    fs::write(
        dir.path().join(path),
        files.0[path].replace("self.held = true;", "self.held = false;"),
    )
    .unwrap();
    let snap = capture(dir.path());
    assert!(recognize(&snap, &profile).unwrap().is_none());
}
