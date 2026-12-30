use super::*;
use crate::{
    flow::{FlowV1, Library},
    flow_check::Limits,
    flow_group::resolve_calls,
    storage::Db,
};
use serde_json::json;
fn make(params: serde_json::Value, steps: serde_json::Value) -> FlowV1 {
    let mut f: FlowV1 = serde_json::from_value(json!({
        "v":1,"name":"Trial","phrase":"","first":"s1","no_search":true,
        "params":[],"nodes":[]
    }))
    .unwrap();
    for (i, k) in params.as_array().unwrap().iter().enumerate() {
        let id = format!("p{}", i + 1);
        f.params.push(
            serde_json::from_value(json!({"id":id,"name":id,"kind":k,"preset":null})).unwrap(),
        )
    }
    for (i, step) in steps.as_array().unwrap().iter().enumerate() {
        f.nodes.push(
            serde_json::from_value(json!({
                "id":format!("s{}",i+1),"label":"","op":step[0],"next":step[1],"fallback":step[2]
            }))
            .unwrap(),
        )
    }
    f
}
fn fixture(address: &str, pass: bool, attempt: u16) -> Fixture {
    Fixture {
        address: address.into(),
        pass,
        attempt,
    }
}
#[test]
fn trial_traces_a_nested_failure_without_an_executor_or_grants() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let child = make(
        json!(["chat", "folder", "selection"]),
        json!([
            [{"kind":"do","job":"save","args":["p2"]},"s2","s3"],
            [{"kind":"do","job":"apply","args":["p3"]},"end","stop"],
            [{"kind":"do","job":"send","args":["p1"]},"stop","stop"]
        ]),
    );
    let v = lib.save(None, &child).unwrap();
    let root = make(
        json!(["chat", "folder", "selection", "window"]),
        json!([
            [{"kind":"call","link":{"version":v,"bindings":{"p1":"p1","p2":"p2","p3":"p3"}}},"end","s2"],
            [{"kind":"repeat","job":"scroll","input":"p4","limit":6,"seconds":25,"until":"found"},"end","stop"]
        ]),
    );
    let checked = resolve_calls(&lib, &root, None, Limits::default()).unwrap();
    let trial = evaluate_trial(&checked, &[]).unwrap();
    assert!(trial.complete);
    assert_eq!(trial.unseen, ["s1/1/s3", "s2"]);
    assert_eq!(trial.visits.len(), 3);
    assert_eq!(trial.visits[1].effects, [Effect::Write]);
    assert_eq!(trial.visits[2].effects, [Effect::Input]);
    let trace = evaluate_trial(
        &checked,
        &[fixture("s1/1/s1", false, 1), fixture("s2", true, 3)],
    )
    .unwrap();
    assert!(trace.complete);
    assert_eq!(trace.visits[0].to, "s2");
    assert_eq!(trace.visits[2].effects, [Effect::Network, Effect::Send]);
    assert_eq!(trace.visits[3].count, 3);
    assert_eq!(trace.actions, 6);
    assert_eq!(trace.unseen, ["s1/1/s2"]);
    assert!(!trace.other.is_empty());
    let fail = evaluate_trial(
        &checked,
        &[fixture("s1/1/s1", false, 1), fixture("s2", false, 1)],
    )
    .unwrap();
    assert!(!fail.complete);
    assert_eq!(fail.visits[3].count, 6);
    for m in [
        vec![fixture("s1", false, 1)],
        vec![fixture("s2", true, 7)],
        vec![fixture("s2", false, 1), fixture("s2", false, 1)],
        vec![fixture("missing", true, 1)],
    ] {
        assert!(evaluate_trial(&checked, &m).is_err());
    }
    // There was no device, account, dialog, file path or active work order.
    assert_eq!(lib.heads().unwrap().len(), 1);
}

#[test]
fn trial_keeps_sibling_lanes_visible_and_names_the_outcome_the_user_can_change() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let child = make(
        json!(["build"]),
        json!([
            [{"kind":"check","input":"p1","test":"complete"},"s2","stop"],
            [{"kind":"wait","input":"p1","seconds":40,"signal":"build"},"end","stop"]
        ]),
    );
    let v = lib.save(None, &child).unwrap();
    let link = json!({"version":v,"bindings":{"p1":"p1"}});
    let parent = make(
        json!(["build"]),
        json!([
            [{"kind":"parallel","lanes":[link,link]},"end","stop"]
        ]),
    );
    let checked = resolve_calls(&lib, &parent, None, Limits::default()).unwrap();
    let trace = evaluate_trial(&checked, &[fixture("s1/1/s1", false, 1)]).unwrap();
    assert!(!trace.complete);
    assert_eq!(trace.visits.len(), 4);
    assert_eq!(trace.visits[1].kind, Kind::Check);
    assert_eq!(trace.visits[3].kind, Kind::Wait);
    assert_eq!(trace.visits[3].address, "s1/2/s2");
    assert_eq!(trace.unseen, ["s1/1/s2"]);
    assert!(serde_json::from_value::<Fixture>(json!({
        "address":"s1","pass":true,"attempt":1,"command":"run"
    }))
    .is_err());
}
