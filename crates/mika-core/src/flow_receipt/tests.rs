use super::*;
use crate::{
    demo::{typed_step, Action, Role, Target},
    flow::{FlowV1, Library},
};
use serde_json::json;
fn flow() -> FlowV1 {
    let step = typed_step(1, Role::Button, Action::Press, Target::SaveCopy).unwrap();
    serde_json::from_value(json!({
        "v":1,"name":"Private Budget","phrase":"","no_search":true,"first":"s1",
        "params":[{"id":"p1","name":"Financials","kind":"window","preset":null}],
        "nodes":[{"id":"s1","label":"","op":{"kind":"element","step":step,"window":"p1","value":null},"next":"end","fallback":"stop"}]
    })).unwrap()
}
fn ident(db: &Db) -> Identity {
    let version = Library::new(db).save(None, &flow()).unwrap();
    Identity::new(db, version, "s1", [1; 32], [2; 32], Evidence::of(b"report")).unwrap()
}
fn prepare(db: &Db, id: &Identity) -> Prepared {
    let Decision::Ready(p) = reconcile_effect(db, id, None).unwrap() else {
        panic!()
    };
    p
}
#[test]
fn crash_after_begin_never_replays_unknown_effect() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("local.sqlite");
    let (id, attempt) = {
        let db = Db::open(&path).unwrap();
        let id = ident(&db);
        let p = prepare(&db, &id);
        (id, p.number())
    };
    {
        let db = Db::open(&path).unwrap();
        let p = prepare(&db, &id);
        assert_eq!(p.number(), attempt);
        let other = prepare(&db, &id);
        let _started = p.begin(&db).unwrap();
        assert!(matches!(other.begin(&db), Err(Error::Uncertain)));
    }
    let db = Db::open(&path).unwrap();
    for _ in 0..2 {
        assert!(matches!(
            reconcile_effect(&db, &id, None),
            Err(Error::Uncertain)
        ));
        let moved = Identity {
            destination: [8; 32],
            ..id.clone()
        };
        assert!(matches!(
            reconcile_effect(&db, &moved, None),
            Err(Error::Earlier)
        ));
    }
    assert!(matches!(
        reconcile_effect(&db, &id, Some(Evidence::of(b"edited"))),
        Err(Error::Different)
    ));
    let actual = Evidence::of(b"report");
    assert!(
        matches!(reconcile_effect(&db,&id,Some(actual)),Ok(Decision::Verified(i)) if i==attempt)
    );
    assert!(matches!(reconcile_effect(&db, &id, None), Err(Error::Gone)));
    assert!(
        matches!(reconcile_effect(&db,&id,Some(actual)),Ok(Decision::Verified(i)) if i==attempt)
    );
    db.with(|c| {
        assert_eq!(
            c.query_row("SELECT count(*) FROM flow_effects", [], |r| r
                .get::<_, u32>(0))?,
            1
        );
        Ok(())
    })
    .unwrap();
}
#[test]
fn existing_manual_output_is_checked_byte_for_byte_and_no_write_handle_is_issued() {
    let db = Db::open_in_memory().unwrap();
    let id = ident(&db);
    let p = prepare(&db, &id);
    let no = p.number();
    assert!(matches!(
        reconcile_effect(&db, &id, Some(Evidence::of(b"Report"))),
        Err(Error::Different)
    ));
    assert!(
        matches!(reconcile_effect(&db,&id,Some(Evidence::of(b"report"))),Ok(Decision::Verified(i)) if i==no)
    );
    assert!(p.begin(&db).is_err());
    assert!(matches!(reconcile_effect(&db, &id, None), Err(Error::Gone)));
}
#[test]
fn changed_revision_or_input_revokes_prepared_copy_and_unknown_survives_a_new_version() {
    let db = Db::open_in_memory().unwrap();
    let book = Library::new(&db);
    let id = ident(&db);
    let p = prepare(&db, &id);
    let updated = Identity {
        expected: Evidence::of(b"next month"),
        ..id.clone()
    };
    let next = prepare(&db, &updated);
    assert!(p.begin(&db).is_err());
    let mut f = flow();
    f.name = "New".into();
    let version = book.save(Some(id.version), &f).unwrap();
    assert!(matches!(next.begin(&db), Err(Error::Stale)));
    assert!(matches!(
        reconcile_effect(&db, &id, None),
        Err(Error::Stale)
    ));
    let fresh = Identity::new(
        &db,
        version,
        "s1",
        id.source,
        id.destination,
        updated.expected,
    )
    .unwrap();
    let opened = prepare(&db, &fresh).begin(&db).unwrap();
    assert!(opened.confirm(&db, Evidence::of(b"wrong")).is_err());
    f.name = "Newer".into();
    let v2 = book.save(Some(version), &f).unwrap();
    let latest = Identity::new(&db, v2, "s1", id.source, id.destination, updated.expected).unwrap();
    assert!(matches!(
        reconcile_effect(&db, &latest, None),
        Err(Error::Uncertain)
    ));
    assert!(matches!(
        reconcile_effect(&db, &latest, Some(updated.expected)),
        Ok(Decision::Verified(_))
    ));
}
