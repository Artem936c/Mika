use super::*;
use crate::{
    demo::{typed_step, Action, Role, Target},
    flow::{FlowV1, Library},
    flow_check::Limits,
    flow_group::resolve_calls,
    flow_trial::evaluate_trial,
    storage::Db,
    work_order::{Goal, OrderContext, Scope, WindowId, WindowSource, WorkOrders},
    EventBus,
};
use serde_json::json;
fn source() -> WindowSource {
    WindowSource {
        id: WindowId {
            handle: 12,
            pid: 52,
            started: 300,
        },
        process: "Editor.exe".into(),
        title: "Budget".into(),
        display: [0, 0, 960, 800],
    }
}
fn allowed(s: &WindowSource) -> OrderContext {
    let orders = WorkOrders::new(EventBus::new(16));
    let id = orders.begin(Goal::new("Save"), Scope::default());
    let o = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    assert!(o.orders.allow_source(o.stamp, s.clone()));
    o
}
fn flow() -> FlowV1 {
    let step = typed_step(1, Role::Button, Action::Press, Target::Save).unwrap();
    serde_json::from_value(json!({
        "v":1,"name":"Save","phrase":"","no_search":true,"first":"s1",
        "params":[{"id":"p1","name":"One","kind":"window","preset":null}],
        "nodes":[
          {"id":"s1","label":"","op":{"kind":"element","step":step,"window":"p1","value":null},"next":"s2","fallback":"stop"},
          {"id":"s2","label":"","op":{"kind":"do","job":"present","args":[]},"next":"end","fallback":"stop"}
        ]
    })).unwrap()
}
fn item(id: u64, name: &str) -> Control {
    Control {
        key: id,
        role: Role::Button,
        target: Target::Save,
        month: None,
        enabled: true,
        visible: true,
        protected: false,
        region: [10, 20, 60, 70],
        anchor: Anchor::new("Editor.exe", name, Role::Button, Target::Save),
    }
}
#[test]
fn trial_has_no_effect_and_repair_needs_consent() {
    let db = Db::open_in_memory().unwrap();
    let book = Library::new(&db);
    let f = flow();
    let v = book.save(None, &f).unwrap();
    let plan = resolve_calls(&book, &f, Some(v), Limits::default()).unwrap();
    let proof = evaluate_trial(&plan, &[]).unwrap();
    assert!(proof.visits[0]
        .effects
        .contains(&crate::flow::Effect::Write));
    let mut moved = source();
    let order = allowed(&moved);
    moved.display = [-2300, 120, 1800, 1350];
    let a = item(201, "PrivateAutomationId123");
    let b = item(202, "Second");
    let candidates = vec![a.clone(), b.clone()];
    let step = Locator::from_node(&f, "s1", None).unwrap();
    assert_eq!(
        step.find(&order, &moved, std::slice::from_ref(&a), false)
            .unwrap(),
        Match::Exact(201)
    );
    assert_eq!(
        step.find(&order, &moved, &candidates, false).unwrap(),
        Match::Choose(vec![201, 202])
    );
    let one = step
        .select(&order, &moved, &candidates, false, 201)
        .unwrap();
    assert_eq!(one.id(), 201);
    assert!(step.select(&order, &moved, &candidates, false, 20).is_err());
    assert_eq!(book.read(v).unwrap(), f);
    assert!(one.remember(&book, v, false).is_err());
    assert_eq!(book.history(v.id).unwrap().len(), 1);
    let next = one.remember(&book, v, true).unwrap();
    assert_eq!(next.revision, 2);
    assert_eq!(book.read(v).unwrap(), f);
    let saved = book.read(next).unwrap();
    assert_eq!(saved.nodes[1], f.nodes[1]);
    assert_ne!(saved.nodes[0], f.nodes[0]);
    let json = serde_json::to_string(&saved).unwrap();
    for secret in ["PrivateAutomationId123", "Budget", "Editor.exe", "-2300"] {
        assert!(!json.contains(secret))
    }
    let repaired = Locator::from_node(&saved, "s1", None).unwrap();
    assert_eq!(
        repaired.find(&order, &moved, &candidates, false).unwrap(),
        Match::Exact(201)
    );
    assert_eq!(
        repaired.find(&order, &moved, &[b], false).unwrap(),
        Match::Choose(vec![202])
    );
    moved.id.started += 1;
    assert!(step.find(&order, &moved, &candidates, false).is_err());
    assert!(one.remember(&book, v, true).is_err());
}

#[test]
fn incomplete_ambiguous_and_reused_controls_never_inherit_an_old_choice() {
    let s = source();
    let o = allowed(&s);
    let mut a = item(1, "a");
    let b = item(2, "b");
    let f = flow();
    let locator = Locator::from_node(&f, "s1", None).unwrap();
    assert!(locator
        .find(&o, &s, std::slice::from_ref(&a), true)
        .is_err());
    let mut clone = a.clone();
    clone.key = 3;
    let one = locator
        .select(&o, &s, &[a.clone(), clone], false, 1)
        .unwrap();
    assert!(!one.can_remember());
    assert!(one.check(&o, &s, &[b], false).is_err());
    for i in 0..3 {
        let mut c = a.clone();
        if i == 0 {
            c.enabled = false
        }
        if i == 1 {
            c.protected = true
        }
        if i == 2 {
            c.visible = false
        }
        assert_eq!(locator.find(&o, &s, &[c], false).unwrap(), Match::Missing);
    }
    a.target = Target::Search;
    assert!(locator.select(&o, &s, &[a], false, 1).is_err());
    o.orders.stop_control();
    assert!(locator.find(&o, &s, &[item(1, "a")], false).is_err());
}

#[test]
fn fresh_duplicate_between_scan_and_press_cancels_automatic_match() {
    let s = source();
    let o = allowed(&s);
    let f = flow();
    let loc = Locator::from_node(&f, "s1", None).unwrap();
    let a = item(1, "a");
    let selected = loc
        .select(&o, &s, std::slice::from_ref(&a), false, 1)
        .unwrap();
    let mut moved = a.clone();
    moved.region = [-500, 160, 55, 45];
    selected
        .check(&o, &s, std::slice::from_ref(&moved), false)
        .unwrap();
    assert!(selected
        .check(&o, &s, &[moved, item(2, "b")], false)
        .is_err());
}

#[test]
fn pending_visual_sequence_pauses_on_input_and_only_resumes_the_same_live_source() {
    let orders = WorkOrders::new(EventBus::new(16));
    let grant = orders.queue_local();
    let mut seq = grant.visual("Apply", true).unwrap();
    let source = source();
    let o = seq.current().unwrap();
    assert!(o.orders.allow_source(o.stamp, source.clone()));
    assert!(check_scope(&o, &source, true).is_err());
    let monitoring = orders.watch_intervention(o.stamp, source.id).unwrap();
    assert_eq!(orders.human_input(), 1);
    drop(monitoring);
    assert!(!o.is_live());
    assert!(seq.current().is_none());
    assert_eq!(seq.paused(), Some(source.id));
    let mut other = source.clone();
    other.title.push('?');
    assert!(!seq.resume(other));
    assert!(seq.resume(source.clone()));
    let next = seq.current().unwrap();
    assert_ne!(o.stamp, next.stamp);
    assert!(check_scope(&next, &source, false).is_ok());
    assert!(!o.is_live());
    orders.stop_control();
    assert!(seq.current().is_none());
    assert!(!seq.resume(source));
}
