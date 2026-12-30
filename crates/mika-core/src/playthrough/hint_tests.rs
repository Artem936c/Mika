use super::*;

#[test]
fn one_hint_omits_future_chapter() {
    let db = Db::open_in_memory().unwrap();
    let book = Diary::new(&db);
    let key = PlaythroughKey {
        game: "Bay".into(),
        profile: "Home".into(),
        slot: "1".into(),
        practice: false,
    };
    let now = SceneRef {
        chapter: 2,
        place: "Alcove".into(),
    };
    let future = SceneRef {
        chapter: 3,
        place: now.place.clone(),
    };
    let note = |cue| Notes {
        goal: "Unexpected spoiler".into(),
        text: "Next chapter".into(),
        cue: Some(cue),
    };
    let old = book.save(&key, &now, None, note(Cue::Ladder)).unwrap();
    book.save(&key, &future, None, note(Cue::Switch)).unwrap();
    let mut actor = Guide::new();
    let mut nudge = |depth| actor.hint(&book, &key, &now, depth);
    let a = nudge(Depth::Nudge).unwrap();
    assert_eq!(a.origin, Origin::Note);
    assert_eq!(a.cue, Cue::Ladder);
    assert_eq!(nudge(Depth::Nudge).unwrap(), a);
    assert_eq!(nudge(Depth::Next), Err(Fault::Confirm));
    let raw = serde_json::to_string(&a).unwrap();
    for word in [
        "Next chapter",
        "Unexpected",
        "switch",
        "click",
        "path",
        "slot",
    ] {
        assert!(!raw.contains(word))
    }
    let once = actor.offer().unwrap();
    let step = actor.confirm(&book, &key, &now, once).unwrap();
    assert_eq!((step.cue, step.depth), (Cue::Ladder, Depth::Next));
    assert!(actor.confirm(&book, &key, &now, once).is_err());
    assert_eq!(
        actor.hint(&book, &key, &now, Depth::Next),
        Err(Fault::Confirm)
    );
    let rerun = actor.offer().unwrap();
    book.forget(&key, &now, old.stamp).unwrap();
    assert!(actor.confirm(&book, &key, &now, rerun).is_err());
    assert_eq!(
        actor.hint(&book, &key, &now, Depth::Nudge),
        Err(Fault::Unknown)
    );
}

#[test]
fn no_shared_hints_when_a_slot_or_screen_is_switched() {
    let db = Db::open_in_memory().unwrap();
    let book = Diary::new(&db);
    let first = PlaythroughKey {
        game: "Bay".into(),
        profile: "Home".into(),
        slot: "1".into(),
        practice: true,
    };
    let second = PlaythroughKey {
        slot: "2".into(),
        ..first.clone()
    };
    let now = SceneRef {
        chapter: 2,
        place: "Pier".into(),
    };
    let mut helper = Guide::new();
    assert_eq!(
        helper.hint(&book, &first, &now, Depth::Next),
        Err(Fault::Unknown)
    );
    helper
        .observe(&first, &now, Cue::Reflection, Origin::Practice)
        .unwrap();
    let h = helper.hint(&book, &first, &now, Depth::Nudge).unwrap();
    assert_eq!((h.cue, h.origin), (Cue::Reflection, Origin::Practice));
    assert_eq!(
        helper.hint(&book, &first, &now, Depth::Next),
        Err(Fault::Confirm)
    );
    let once = helper.offer().unwrap();
    assert!(helper.confirm(&book, &second, &now, once).is_err());
    assert_eq!(
        helper.hint(&book, &second, &now, Depth::Nudge),
        Err(Fault::Unknown)
    );
    helper.clear();
    assert_eq!(
        helper.hint(&book, &first, &now, Depth::Nudge),
        Err(Fault::Unknown)
    );
    let live = PlaythroughKey {
        practice: false,
        ..second
    };
    assert!(helper
        .observe(&live, &now, Cue::Reflection, Origin::Practice)
        .is_err());
    helper
        .observe(&live, &now, Cue::Switch, Origin::Screen)
        .unwrap();
    let h = helper.hint(&book, &live, &now, Depth::Nudge).unwrap();
    assert_eq!(h.origin, Origin::Screen);
    helper.clear();
    assert_eq!(
        helper.hint(&book, &live, &now, Depth::Nudge),
        Err(Fault::Unknown)
    );
}
