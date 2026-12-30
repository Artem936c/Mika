use super::*;
use crate::storage::Db;

fn key(slot: &str) -> PlaythroughKey {
    PlaythroughKey {
        game: "The Long Road".into(),
        profile: "Home".into(),
        slot: slot.into(),
        practice: false,
    }
}
fn scene(chapter: u16) -> SceneRef {
    SceneRef {
        chapter,
        place: "The pier".into(),
    }
}
fn entry(n: &str) -> Notes {
    Notes {
        goal: "Return to shore".into(),
        text: n.into(),
        cue: Some(Cue::Reflection),
    }
}

#[test]
fn same_scene_different_slots_share_no_notes() {
    let db = Db::open_in_memory().unwrap();
    let book = Diary::new(&db);
    let (one, two) = (key("1"), key("2"));
    let pier = scene(2);
    let other = PlaythroughKey {
        profile: "Visitor".into(),
        ..one.clone()
    };
    let practice = PlaythroughKey {
        practice: true,
        ..one.clone()
    };
    let a = book
        .save(&one, &pier, None, entry("Guide by the water"))
        .unwrap();
    assert_eq!(book.recall_run(&one, &pier).unwrap(), Some(a.clone()));
    for k in [&other, &two, &practice] {
        assert!(book.recall_run(k, &pier).unwrap().is_none());
    }
    let b = book
        .save(&two, &pier, None, entry("Listen for a bell"))
        .unwrap();
    assert!(book
        .save(&two, &pier, Some(a.stamp), entry("Other slot"))
        .is_err());
    assert!(book.forget(&two, &pier, a.stamp).is_err());
    let changed = book
        .save(&one, &pier, Some(a.stamp), entry("At dawn"))
        .unwrap();
    assert_ne!(a.stamp, changed.stamp);
    assert!(book
        .save(&one, &pier, Some(a.stamp), entry("Stale"))
        .is_err());
    assert!(book.forget(&one, &pier, a.stamp).is_err());
    assert_eq!(book.recall_run(&two, &pier).unwrap(), Some(b));
    book.forget(&one, &pier, changed.stamp).unwrap();
    assert!(book.recall_run(&one, &pier).unwrap().is_none());
    let later = book.save(&one, &pier, None, entry("Other party")).unwrap();
    assert_ne!(later.stamp, a.stamp);
    assert!(book.forget(&one, &pier, changed.stamp).is_err());
    assert!(book.recall_run(&key(""), &pier).is_err());
}

#[test]
fn scene_and_chapter_filter_precedes_display_and_deletion() {
    let db = Db::open_in_memory().unwrap();
    let book = Diary::new(&db);
    let a = key("Evening");
    let b = key("evening");
    let mut later = scene(3);
    later.place = "Secret room".into();
    book.save(&a, &scene(2), None, entry("Early")).unwrap();
    book.save(&a, &later, None, entry("Do not show me"))
        .unwrap();
    assert_eq!(
        book.recall_run(&b, &scene(2)).unwrap().unwrap().notes.text,
        "Early"
    );
    assert!(book.recall_run(&a, &scene(3)).unwrap().is_none());
    assert_eq!(book.places(&a, 2).unwrap(), vec![scene(2)]);
    let list = book.keys().unwrap();
    assert_eq!(list.len(), 1);
    let selector = serde_json::to_string(&list).unwrap();
    assert!(!selector.contains("Secret") && !selector.contains("Early"));
    let current = book.recall_run(&a, &scene(2)).unwrap().unwrap();
    book.forget(&a, &scene(2), current.stamp).unwrap();
    assert!(book.places(&b, 2).unwrap().is_empty());
    assert_eq!(
        book.recall_run(&b, &later).unwrap().unwrap().notes.text,
        "Do not show me"
    );
}

#[test]
fn save_is_explicit_local_and_bounded() {
    let folder = tempfile::tempdir().unwrap();
    let tmp = folder.path().join("test.sqlite");
    let valid = key("1");
    let place = scene(1);
    let stamp = {
        let db = Db::open(&tmp).unwrap();
        let b = Diary::new(&db);
        assert!(b.keys().unwrap().is_empty());
        assert!(b.save(&valid, &scene(0), None, entry("invalid")).is_err());
        assert!(b
            .save(&valid, &place, None, entry(&"x".repeat(1100)))
            .is_err());
        assert!(b
            .save(&valid, &place, None, entry("hidden\u{202e}text"))
            .is_err());
        assert!(b.save(&key(" "), &place, None, entry("No slot")).is_err());
        let saved = b
            .save(
                &valid,
                &place,
                None,
                entry("Lighthouse 74563\nSeen from pier"),
            )
            .unwrap();
        assert!(b.save(&valid, &place, None, entry("duplicate")).is_err());
        saved.stamp
    };
    {
        let db = Db::open(&tmp).unwrap();
        let b = Diary::new(&db);
        assert_eq!(b.recall_run(&valid, &place).unwrap().unwrap().stamp, stamp);
        assert_eq!(
            b.recall_run(&valid, &place).unwrap().unwrap().notes.text,
            "Lighthouse 74563\nSeen from pier"
        );
        b.forget(&valid, &place, stamp).unwrap();
        assert!(b.keys().unwrap().is_empty());
    }
}
