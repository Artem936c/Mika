use super::*;
use crate::{
    flow::{Job, Kind, Library, Link, Node, Op, Param, Version},
    flow_check::Binding,
    storage::Db,
    work_order::{Goal, OrderContext, Scope, Stamp, WorkOrders},
    EventBus,
};
use serde_json::json;
use std::{collections::BTreeMap, sync::Arc};

fn example(job: Job, kind: Kind) -> FlowV1 {
    FlowV1 {
        documents: None,
        v: 1,
        name: "Проверка".into(),
        phrase: String::new(),
        no_search: false,
        first: "s1".into(),
        params: vec![Param {
            id: "p1".into(),
            name: "Источник".into(),
            kind,
            preset: None,
        }],
        nodes: vec![Node {
            id: "s1".into(),
            label: "".into(),
            op: Op::Do {
                job,
                args: vec!["p1".into()],
            },
            next: "end".into(),
            fallback: "stop".into(),
        }],
    }
}
fn link(v: Version) -> Link {
    Link {
        version: v,
        bindings: BTreeMap::from([("p1".into(), "p1".into())]),
    }
}
fn task() -> OrderContext {
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(Goal::new("Сверить сборку"), Scope::default());
    let stamp = orders.stamp(id).unwrap();
    let order = OrderContext { orders, stamp };
    assert!(order.claim_control());
    order
}
fn group(op: Op, kind: Kind) -> FlowV1 {
    let mut f = example(Job::CheckBuild, kind);
    f.nodes[0].op = op;
    f
}
#[test]
fn graph_expansion_pins_revisions_and_rejects_nested_recursion_before_effects() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let first = example(Job::CheckBuild, Kind::Build);
    let a = lib.save(None, &first).unwrap();
    let b = lib
        .save(Some(a), &example(Job::ReadLog, Kind::Build))
        .unwrap();
    let parent = group(Op::Call { link: link(a) }, Kind::Build);
    let v = lib.save(None, &parent).unwrap();
    let plan = resolve_calls(&lib, &parent, Some(v), Limits::default()).unwrap();
    assert_eq!(plan.cost(), 2);
    assert_eq!(plan.children("s1")[0].flow(), &first);
    assert!(resolve_calls(&lib, &parent, Some(b), Limits::default()).is_err());
    let mismatch = group(Op::Call { link: link(a) }, Kind::Text);
    assert_eq!(
        resolve_calls(&lib, &mismatch, None, Limits::default())
            .unwrap_err()
            .reason,
        Reason::Type
    );
    let mutual = group(Op::Call { link: link(v) }, Kind::Build);
    assert_eq!(
        resolve_calls(&lib, &mutual, Some(b), Limits::default())
            .unwrap_err()
            .reason,
        Reason::Cycle
    );
    assert_eq!(
        resolve_calls(
            &lib,
            &parent,
            None,
            Limits {
                actions: 1,
                ..Limits::default()
            }
        )
        .unwrap_err()
        .reason,
        Reason::Budget
    );
    lib.remove(b).unwrap();
    assert_eq!(
        resolve_calls(&lib, &parent, None, Limits::default())
            .unwrap_err()
            .reason,
        Reason::Version
    );
}
#[test]
fn whole_trial_visits_inactive_exits_without_opening_a_source() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let mut f = example(Job::Send, Kind::Chat);
    f.nodes[0].fallback = "s2".into();
    f.nodes.push(serde_json::from_value(json!({"id":"s2","label":"","op":{"kind":"do","job":"save","args":["p2"]},"next":"end","fallback":"stop"})).unwrap());
    f.params.push(Param {
        id: "p2".into(),
        name: "Папка".into(),
        kind: Kind::Folder,
        preset: None,
    });
    let v = lib.save(None, &f).unwrap();
    let mut root = f.clone();
    root.nodes.truncate(1);
    let mut sub = link(v);
    sub.bindings.insert("p2".into(), "p2".into());
    root.nodes[0].op = Op::Call { link: sub };
    root.nodes[0].fallback = "stop".into();
    let p = resolve_calls(&lib, &root, None, Limits::default()).unwrap();
    let result = p.preview();
    assert_eq!(result.steps.len(), 3);
    assert!(result
        .steps
        .iter()
        .any(|s| s.effects.contains(&Effect::Network)));
    assert!(result
        .steps
        .iter()
        .any(|s| s.effects.contains(&Effect::Write) && s.version == Some(v)));
    assert_eq!(result.cost, 3);
    assert!(!serde_json::to_string(&result).unwrap().contains("Папка"));
}

#[test]
fn nested_permissions_and_search_only_narrow() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let child = example(Job::Search, Kind::Window);
    let v = lib.save(None, &child).unwrap();
    let mut parent = group(Op::Call { link: link(v) }, Kind::Window);
    parent.no_search = true;
    assert_eq!(
        resolve_calls(&lib, &parent, None, Limits::default())
            .unwrap_err()
            .reason,
        Reason::Search
    );
    let a = example(Job::Apply, Kind::Selection);
    let l = lib.save(None, &a).unwrap();
    let parallel = group(
        Op::Parallel {
            lanes: vec![link(l), link(l)],
        },
        Kind::Selection,
    );
    assert_eq!(
        resolve_calls(&lib, &parallel, None, Limits::default())
            .unwrap_err()
            .reason,
        Reason::Resource
    );
    let mut deep = example(Job::ReadLog, Kind::Build);
    for _ in 0..6 {
        let v = lib.save(None, &deep).unwrap();
        deep = group(Op::Call { link: link(v) }, Kind::Build);
    }
    assert_eq!(
        resolve_calls(&lib, &deep, None, Limits::default())
            .unwrap_err()
            .reason,
        Reason::Limit
    );
}

#[tokio::test]
async fn join_only_matching_results_without_permission_growth() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let a = lib
        .save(None, &example(Job::CheckBuild, Kind::Build))
        .unwrap();
    let b = lib.save(None, &example(Job::ReadLog, Kind::Build)).unwrap();
    let parent = group(
        Op::Parallel {
            lanes: vec![link(a), link(b)],
        },
        Kind::Build,
    );
    let order = task();
    let plan = resolve_calls(&lib, &parent, None, Limits::default()).unwrap();
    let inputs = BTreeMap::from([
        ("p1".into(), Binding::Build(185)),
        ("p2".into(), Binding::Window(99)),
    ]);
    let bound = plan.bind(&inputs).unwrap_err();
    assert_eq!(bound.reason, Reason::Missing);
    let bound = plan
        .bind(&BTreeMap::from([("p1".into(), Binding::Build(185))]))
        .unwrap();
    assert_eq!(bound.children("s1")[0].inputs().len(), 1);
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let start = |lane: usize, child: Bound, stamp: Stamp| {
        let together = barrier.clone();
        async move {
            together.wait().await;
            if lane == 0 {
                tokio::task::yield_now().await;
            }
            Ok(Completed {
                stamp,
                lane,
                version: child.version(),
                source: Some(185),
                value: lane,
            })
        }
    };
    let joined = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        resolve_calls_and_join(&order, bound.children("s1"), Some(185), start),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(joined, [0, 1]);
    for (wrong_source, wrong_lane, wrong_stamp) in [
        (true, false, false),
        (false, true, false),
        (false, false, true),
    ] {
        let result = resolve_calls_and_join(
            &order,
            bound.children("s1"),
            Some(185),
            |lane, child, mut stamp| async move {
                if wrong_stamp {
                    stamp.epoch += 1;
                }
                Ok(Completed {
                    stamp,
                    lane: if wrong_lane { 0 } else { lane },
                    version: child.version(),
                    source: Some(if wrong_source { 184 } else { 185 }),
                    value: (),
                })
            },
        )
        .await;
        assert_eq!(result.unwrap_err(), JoinError::Mismatch);
    }
    let cancel = order.orders.clone();
    let result = resolve_calls_and_join(
        &order,
        bound.children("s1"),
        Some(185),
        |lane, child, stamp| {
            let cancel = cancel.clone();
            async move {
                if lane == 1 {
                    cancel.stop_control();
                }
                Ok(Completed {
                    stamp,
                    lane,
                    version: child.version(),
                    source: Some(185),
                    value: (),
                })
            }
        },
    )
    .await;
    assert_eq!(result.unwrap_err(), JoinError::Stopped);
}

#[test]
fn child_params_are_explicit_default_or_a_projection_of_caller_inputs() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let mut child = example(Job::Report, Kind::Files);
    child.params.push(Param {
        id: "p2".into(),
        name: "Месяц".into(),
        kind: Kind::Month,
        preset: Some("3".into()),
    });
    child.nodes[0].op = Op::Do {
        job: Job::Report,
        args: vec!["p1".into(), "p2".into()],
    };
    let v = lib.save(None, &child).unwrap();
    let mut parent = group(Op::Call { link: link(v) }, Kind::Files);
    parent.params.push(Param {
        id: "p2".into(),
        name: "Свой чат".into(),
        kind: Kind::Chat,
        preset: None,
    });
    let plan = resolve_calls(&lib, &parent, None, Limits::default()).unwrap();
    let bound = plan
        .bind(&BTreeMap::from([
            ("p1".into(), Binding::Files(vec![8, 9])),
            ("p2".into(), Binding::Chat(4)),
        ]))
        .unwrap();
    let nested = &bound.children("s1")[0];
    assert_eq!(nested.inputs()["p1"], Binding::Files(vec![8, 9]));
    assert_eq!(nested.inputs()["p2"], Binding::Month(3));
    if let Op::Call { link } = &mut parent.nodes[0].op {
        link.bindings.insert("p2".into(), "p2".into());
    }
    assert_eq!(
        resolve_calls(&lib, &parent, None, Limits::default())
            .unwrap_err()
            .reason,
        Reason::Type
    );
}
