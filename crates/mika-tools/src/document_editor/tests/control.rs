use super::*;
use crate::document_editor::control::Live;
use mika_core::{
    work_order::{WindowSource, WorkOrders},
    EventBus,
};
use std::fs;

fn source() -> WindowSource {
    WindowSource {
        id: opened().window,
        title: "Agreement.docx".into(),
        process: "winword.exe".into(),
        display: [0, 0, 1920, 1080],
    }
}
fn current() -> Option<WindowSource> {
    Some(source())
}
fn enabled() -> bool {
    true
}
fn setup(orders: &WorkOrders, fixture: Fixture) -> Live<Fixture> {
    let request = orders.queue_local().visual("Editor", true).unwrap();
    Live::open(request, source(), &current, &enabled, || Ok(fixture)).unwrap()
}

#[test]
fn intervention_pauses_until_explicit_review_and_stop_revokes_fragment_recovery() {
    let orders = WorkOrders::new(EventBus::new(16));
    let mut bridge = Fixture::new();
    let trigger = orders.clone();
    bridge.interruption = Some(Box::new(move || assert_eq!(trigger.human_input(), 1)));
    let mut live = setup(&orders, bridge);
    let ready = live.view();
    let proof = live
        .step(ready.revision, propose(), &current, &enabled)
        .unwrap();
    let paused = live
        .step(proof.revision, apply(), &current, &enabled)
        .unwrap();
    assert_eq!(paused.stage, Stage::Paused);
    let temp = tempfile::tempdir().unwrap();
    let blocked = temp.path().join("paused.txt");
    assert!(matches!(
        live.save(paused.revision, Fragment::Before, &blocked, &enabled),
        Err(Error::Manual)
    ));
    assert!(!blocked.exists());
    assert!(live
        .step(paused.revision, apply(), &current, &enabled)
        .is_err());
    let next = live
        .step(paused.revision, Step::Continue, &current, &enabled)
        .unwrap();
    assert_eq!(next.stage, Stage::Review);
    let done = live
        .step(next.revision, apply(), &current, &enabled)
        .unwrap();
    assert_eq!(done.stage, Stage::Applied);
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("fragment.txt");
    let saved = live
        .save(done.revision, Fragment::Before, &path, &enabled)
        .unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), TERM);
    assert_eq!(saved.name, "fragment.txt");
    assert!(live
        .save(done.revision, Fragment::Proposal, &path, &enabled)
        .is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), TERM);
    assert_eq!(orders.stop_control(), 1);
    assert!(!live.active());
    let again = temp.path().join("after.txt");
    assert!(matches!(
        live.save(done.revision, Fragment::Proposal, &again, &enabled),
        Err(Error::Stopped)
    ));
    assert!(!again.exists());
    assert!(matches!(
        live.step(done.revision, Step::Undo, &current, &enabled),
        Err(Error::Stopped)
    ));
    live.finish(false);
}

#[test]
fn equal_title_and_reused_process_ids_never_retarget_a_write() {
    for n in 0..3 {
        let orders = WorkOrders::new(EventBus::new(16));
        let mut live = setup(&orders, Fixture::new());
        let proof = live
            .step(live.view().revision, propose(), &current, &enabled)
            .unwrap();
        let mut other = source();
        match n {
            0 => other.id.handle += 1,
            1 => other.id.started += 1,
            _ => other.title = "Other.docx".into(),
        }
        let detached = live
            .step(proof.revision, apply(), &|| Some(other.clone()), &enabled)
            .unwrap();
        assert_eq!(detached.stage, Stage::Detached);
        assert!(live
            .step(detached.revision, apply(), &current, &enabled)
            .is_err());
        live.finish(false);
    }
}

#[test]
fn denial_precedes_any_editor_read_and_guard_cancellation_precedes_write() {
    let orders = WorkOrders::new(EventBus::new(16));
    let request = orders.queue_local().visual("Editor", true).unwrap();
    assert!(matches!(
        Live::<Fixture>::open(request, source(), &current, &|| false, || panic!()),
        Err(Error::Stopped)
    ));
    let mut live = setup(&orders, Fixture::new());
    let proof = live
        .step(live.view().revision, propose(), &current, &enabled)
        .unwrap();
    let count = std::cell::Cell::new(0usize);
    let active = || {
        count.set(count.get() + 1);
        count.get() <= 1
    };
    assert!(matches!(
        live.step(proof.revision, apply(), &current, &active),
        Err(Error::Stopped)
    ));
    live.finish(false);
}

#[test]
fn a_stop_during_an_editor_listing_revokes_that_listing_before_any_choice() {
    let orders = WorkOrders::new(EventBus::new(16));
    let list = orders.queue_local();
    assert!(list.is_current());
    orders.stop_control();
    assert!(!list.is_current());
    assert!(list.visual("prior list", true).is_none());
    assert!(orders.queue_local().is_current());
}

#[test]
fn a_pause_during_readback_can_only_resume_as_a_fresh_verification() {
    let orders = WorkOrders::new(EventBus::new(16));
    let mut bridge = Fixture::new();
    let trigger = orders.clone();
    bridge.during_readback = Some(Box::new(move || assert_eq!(trigger.human_input(), 1)));
    let mut live = setup(&orders, bridge);
    let review = live
        .step(live.view().revision, propose(), &current, &enabled)
        .unwrap();
    let paused = live
        .step(review.revision, apply(), &current, &enabled)
        .unwrap();
    assert_eq!(paused.stage, Stage::Unverified);
    assert!(live
        .step(paused.revision, apply(), &current, &enabled)
        .is_err());
    let checked = live
        .step(paused.revision, Step::Verify, &current, &enabled)
        .unwrap();
    assert_eq!(checked.stage, Stage::Applied);
    let undo = live
        .step(checked.revision, Step::Undo, &current, &enabled)
        .unwrap();
    assert_eq!(undo.stage, Stage::Review);
    assert_eq!(undo.before, LATER);
    live.finish(false)
}
