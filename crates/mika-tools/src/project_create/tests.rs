use super::*;
use mika_core::project_brief::{Assumption, Locale, Sketch};

fn brief(cards: bool) -> Brief {
    Brief {
        request: if cards {
            "Show checks as cards, with a logo"
        } else {
            "Тёмная таблица запусков с фильтром ошибок"
        }
        .into(),
        title: if cards {
            "Release checks"
        } else {
            "Перед выпуском"
        }
        .into(),
        locale: if cards { Locale::En } else { Locale::Ru },
        filter: None,
        sketch: cards.then_some(Sketch {
            width: 1440,
            height: 850,
            columns: 3,
            dark: false,
            rgb: [25, 135, 118],
            graphic: true,
        }),
    }
}

#[test]
fn project_from_sketch_keeps_output_scoped_and_tests_empty_view() {
    let tmp = tempfile::tempdir().unwrap();
    let outside = tmp.path().join("owner.txt");
    fs::write(&outside, "owner").unwrap();
    let panel = build_from_brief(&brief(false), Language::Web).unwrap();
    let folder = panel.materialize(tmp.path()).unwrap();
    assert_eq!(folder, tmp.path().join(NAME));
    assert!(panel.spec.assumptions.contains(&Assumption::Empty));
    let view = panel.preview();
    assert!(view.contains("Нет данных") && view.contains("Ошибок нет"));
    assert!(view.contains("Перед выпуском") && view.contains("aria-pressed"));
    assert!(!view.contains("src=\"results.js\""));
    assert!(panel.tree.unchanged(&folder));
    fs::write(folder.join("custom.css"), ":root { --round: 12px; }\n").unwrap();
    assert!(panel.materialize(tmp.path()).is_err());
    assert_eq!(
        fs::read_to_string(folder.join("custom.css")).unwrap(),
        ":root { --round: 12px; }\n"
    );
    assert_eq!(fs::read_to_string(outside).unwrap(), "owner");
    assert!(build_from_brief(&brief(false), Language::Java).is_err());
    let mut styled = build_from_brief(&brief(true), Language::Web).unwrap();
    styled.user_style(":root { --round: 12px; }\n").unwrap();
    let filtered = styled.add_filter().unwrap();
    assert!(filtered.spec.filter);
    assert!(!styled.spec.filter);
    assert_eq!(styled.tree.0["custom.css"], filtered.tree.0["custom.css"]);
    assert_eq!(styled.tree.0["style.css"], filtered.tree.0["style.css"]);
    assert!(filtered.add_filter().is_err());
    assert!(styled
        .user_style("@import 'https://invalid.local';")
        .is_err());
}

#[test]
fn title_is_only_text_and_existing_scripts_cannot_run_in_a_preview() {
    let mut input = brief(true);
    input.title = "A</title><script>bad()</script>".into();
    let draft = build_from_brief(&input, Language::Web).unwrap();
    assert!(!draft.preview().contains("<script>bad()"));
    let dir = tempfile::tempdir().unwrap();
    let folder = draft.materialize(dir.path()).unwrap();
    let snap = crate::project_examples::tests::capture(&folder);
    let loaded = ProjectDraft::recognize(&snap, 0).unwrap();
    assert_eq!(draft.tree.version(), loaded.tree.version());
    fs::write(folder.join("results.js"), "bad();").unwrap();
    let changed = crate::project_examples::tests::capture(&folder);
    assert!(ProjectDraft::recognize(&changed, 0).is_err());
}

#[tokio::test]
#[ignore = "emit a fresh disposable directory for Chromium verification"]
async fn export_local_web_examples() {
    use crate::project_snapshot::ProjectReviews;
    use mika_core::{work_order::WorkOrders, EventBus};
    let base = std::path::PathBuf::from(std::env::var_os("MIKA_TEST_WEB_DRAFT").unwrap());
    assert!(base.is_absolute());
    fs::create_dir(&base).unwrap();
    let mut rows_input = brief(false);
    rows_input.sketch = Some(Sketch {
        width: 360,
        height: 760,
        columns: 1,
        dark: true,
        rgb: [91, 73, 188],
        graphic: false,
    });
    let rows = build_from_brief(&rows_input, Language::Web).unwrap();
    let mut cards = build_from_brief(&brief(true), Language::Web).unwrap();
    cards.user_style(":root { --round: 12px; }\n").unwrap();
    let upgraded = cards.add_filter().unwrap();
    for (name, draft) in [
        ("строки и фильтр", rows),
        ("cards", cards),
        ("cards-filter", upgraded),
    ] {
        let parent = base.join(name);
        fs::create_dir(&parent).unwrap();
        draft.materialize(&parent).unwrap();
        fs::write(parent.join("preview.html"), draft.preview()).unwrap();
    }
    let reviews = ProjectReviews::default();
    let orders = WorkOrders::new(EventBus::new(128));
    for (key, name, input) in [(1, "ru", rows_input), (2, "en", brief(true))] {
        let mut view = reviews
            .open_draft(orders.clone(), key, input)
            .await
            .unwrap()
            .unwrap();
        view.roots = vec![NAME.to_string()];
        let preview = reviews.web_preview(key, 0).unwrap();
        let upgrade = (!preview.spec.filter)
            .then(|| reviews.web_filter(key, 0, &preview.version, true).unwrap());
        let bytes = serde_json::to_vec(&serde_json::json!({
            "view": view, "preview": preview, "upgrade": upgrade
        }))
        .unwrap();
        fs::write(base.join(format!("{name}.json")), bytes).unwrap();
        reviews.close(key).await.unwrap();
    }
}

#[tokio::test]
async fn preview_binds_to_one_review_and_its_original_styles() {
    use crate::project_snapshot::ProjectReviews;
    use mika_core::{work_order::WorkOrders, EventBus};
    let reviews = ProjectReviews::default();
    let orders = WorkOrders::new(EventBus::new(128));
    let view = reviews
        .open_draft(orders.clone(), 24, brief(true))
        .await
        .unwrap()
        .unwrap();
    let source = PathBuf::from(&view.roots[0]);
    assert!(source.is_dir());
    let panel = reviews.web_preview(24, 0).unwrap();
    assert_eq!(panel.epoch, view.epoch);
    assert_eq!(panel.task_id, view.task_id);
    assert!(!panel.spec.filter);
    assert!(reviews.web_preview(25, 0).is_err());
    assert!(reviews.web_preview(24, 1).is_err());
    assert!(reviews.web_filter(24, 0, "outdated", true).is_err());
    assert!(reviews.web_filter(24, 0, &panel.version, false).is_err());
    let updated = reviews.web_filter(24, 0, &panel.version, true).unwrap();
    assert!(updated.spec.filter && updated.version != panel.version);
    assert_eq!(updated.original, panel.version);
    assert!(updated.changes.iter().any(|f| f == "results.js"));
    assert!(updated.changes.iter().all(|f| !f.ends_with(".css")));
    assert_eq!(panel.files["custom.css"], updated.files["custom.css"]);
    assert_eq!(reviews.web_preview(24, 0).unwrap().version, updated.version);
    assert!(reviews.web_filter(24, 0, &panel.version, true).is_err());
    assert!(fs::read_to_string(source.join("results.js"))
        .unwrap()
        .contains("ENABLE_FILTER = false"));
    assert!(reviews.close(24).await.unwrap());
    assert!(!source.exists());
    assert!(reviews.web_preview(24, 0).is_err());

    let outside = tempfile::tempdir().unwrap();
    let mut styled = build_from_brief(&brief(true), Language::Web).unwrap();
    styled.user_style(":root { --space: 27px; }\n").unwrap();
    let folder = styled.materialize(outside.path()).unwrap();
    fs::write(folder.join("owner.txt"), "owner").unwrap();
    let selected = folder.clone();
    reviews
        .open(orders, 25, move || Ok(Some((vec![selected], vec![]))))
        .await
        .unwrap();
    let version = reviews.web_preview(25, 0).unwrap().version;
    let changed = reviews.web_filter(25, 0, &version, true).unwrap();
    assert_eq!(changed.files["custom.css"], styled.tree.0["custom.css"]);
    assert!(reviews.close(25).await.unwrap());
    assert!(styled.tree.unchanged(&folder));
    assert_eq!(
        fs::read_to_string(folder.join("owner.txt")).unwrap(),
        "owner"
    );
}
