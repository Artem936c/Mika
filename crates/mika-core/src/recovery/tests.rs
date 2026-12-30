use super::*;
use crate::flow::{FlowV1, Library};
fn output(n: u8) -> Evidence {
    Evidence {
        folder: [n; 32],
        content: [5; 32],
    }
}
fn plan(folder: u8) -> Intent {
    Intent {
        version: None,
        source: [3; 32],
        base: [4; 32],
        expected: output(folder),
        extra: false,
    }
}
#[test]
fn restart_drops_grants_keeps_receipts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("recover.sqlite");
    let attempt;
    {
        let db = Db::open(&path).unwrap();
        let r = Receipts::new(&db);
        let step = r.prepare(plan(1)).unwrap();
        attempt = step.id();
        assert_eq!(r.rows().unwrap()[0].state, State::Prepared);
        let active = step.begin().unwrap();
        assert_eq!(r.rows().unwrap()[0].state, State::Started);
        assert!(r.confirm(attempt, output(1)).is_err());
        active.unknown().unwrap();
    }
    let db = Db::open(&path).unwrap();
    let r = Receipts::new(&db);
    let rows = r.rows().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].id, attempt);
    assert_eq!(rows[0].state, State::Unknown);
    let json = serde_json::to_value(&rows).unwrap();
    let row = json[0].as_object().unwrap();
    for key in row.keys() {
        assert!(matches!(
            &**key,
            "id" | "at" | "version" | "current" | "state" | "extra" | "kind"
        ))
    }
    assert!(r.prepare(plan(1)).is_err());
    assert!(!r.confirm(attempt, output(8)).unwrap());
    let changed = Evidence {
        content: [7; 32],
        ..output(1)
    };
    assert!(!r.confirm(attempt, changed).unwrap());
    assert_eq!(r.rows().unwrap()[0].state, State::Unknown);
    assert!(r.confirm(attempt, output(1)).unwrap());
    assert!(r.confirm(attempt, output(1)).unwrap());
    assert_eq!(r.rows().unwrap()[0].state, State::Confirmed);
    assert_eq!(r.rows().unwrap().len(), 1);
}
#[test]
fn crash_after_begin_never_replays_unknown_effect() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("attempt.db");
    let id;
    {
        let db = Db::open(&path).unwrap();
        let receipts = Receipts::new(&db);
        let first = receipts.prepare(plan(1)).unwrap();
        let again = receipts.prepare(plan(1)).unwrap();
        id = first.id();
        let active = first.begin().unwrap();
        assert!(again.begin().is_err());
        // A process dies with no reply, without running any destructor.
        std::mem::forget(active);
    }
    let db = Db::open(&path).unwrap();
    let ledger = Receipts::new(&db);
    let rows = ledger.rows().unwrap();
    assert_eq!(
        rows.iter().find(|r| r.id == id).unwrap().state,
        State::Unknown
    );
    assert!(ledger.prepare(plan(1)).is_err());
    let numbered = Intent {
        extra: true,
        ..plan(2)
    };
    assert!(ledger.prepare(numbered).is_err());
    assert!(ledger.confirm(id, output(1)).unwrap());
    ledger
        .prepare(numbered)
        .unwrap()
        .begin()
        .unwrap()
        .not_done()
        .unwrap();
}
#[test]
fn revision_checked_at_begin_and_old_receipt_cannot_grant_a_new_execution() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let f:FlowV1=serde_json::from_value(serde_json::json!({
      "v":1,"name":"Local","phrase":"report","first":"s1","no_search":true,
      "params":[{"id":"p1","name":"Month","kind":"month","preset":"3"},{"id":"p2","name":"Files","kind":"files","preset":null}],
      "nodes":[
       {"id":"s1","label":"","op":{"kind":"check","input":"p2","test":"available"},"next":"s2","fallback":"s3"},
       {"id":"s2","label":"","op":{"kind":"do","job":"report","args":["p2","p1"]},"next":"end","fallback":"stop"},
       {"id":"s3","label":"","op":{"kind":"ask","input":"p2"},"next":"s2","fallback":"stop"}
      ]
    })).unwrap();
    let v = lib.save(None, &f).unwrap();
    let r = Receipts::new(&db);
    let plan = Intent {
        version: Some(v),
        ..plan(3)
    };
    let before = r.prepare(plan).unwrap();
    lib.save(Some(v), &f).unwrap();
    assert!(before.begin().is_err());
    let old = r.rows().unwrap().pop().unwrap();
    assert_eq!(old.version, Some(v));
    assert!(!old.current);
    assert!(r.prepare(plan).is_err());
    assert!(r.confirm(old.id, output(3)).is_err());
}

#[test]
fn unresolved_outbound_messages_are_counted_without_their_address_or_body() {
    use crate::{
        dispatch_once::{Delivery, ReplyAttempt},
        widget_access::Provider,
    };
    let db = Db::open_in_memory().unwrap();
    let ledger = Receipts::new(&db);
    assert_eq!(ledger.waiting_messages().unwrap(), 0);
    let ticket = ReplyAttempt::new().unwrap();
    let attempt = ticket
        .reserve(&db, Provider::Telegram, "recipient")
        .unwrap();
    assert_eq!(ledger.waiting_messages().unwrap(), 1);
    assert!(ticket
        .reserve(&db, Provider::Telegram, "recipient")
        .is_err());
    assert!(ledger.rows().unwrap().is_empty());
    attempt.resolve(&db, Delivery::Confirmed).unwrap();
    assert_eq!(ledger.waiting_messages().unwrap(), 0);
}
