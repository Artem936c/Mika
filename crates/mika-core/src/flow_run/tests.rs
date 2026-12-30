use super::*;
use crate::{
    bgjobs::JobSpec,
    flow::{FlowV1, Job, Kind, Library},
    flow_check::Limits,
    flow_group::resolve_calls,
    storage::Db,
    tools::ToolOutput,
    work_order::{Goal, Scope, WorkOrders},
    EventBus,
};
use serde_json::json;

fn fixture() -> (OrderContext, JobBoard) {
    let bus = EventBus::new(128);
    let orders = WorkOrders::new(bus.clone());
    let task = orders.begin(Goal::new("Проверить"), Scope::default());
    let order = OrderContext {
        stamp: orders.stamp(task).unwrap(),
        orders,
    };
    assert!(order.claim_control());
    (order, JobBoard::new(bus))
}
fn single(job: Job, kind: Kind) -> FlowV1 {
    serde_json::from_value(json!({"v":1,"name":"Счёт","phrase":"","no_search":false,"first":"s1",
        "params":[{"id":"p1","name":"Вход","kind":kind,"preset":null}],
        "nodes":[{"id":"s1","op":{"kind":"do","job":job,"args":["p1"]},"next":"end","fallback":"stop","label":""}]})).unwrap()
}
#[tokio::test]
async fn local_run_follows_selected_branch_and_never_evaluates_input_as_a_command() {
    let (order, jobs) = fixture();
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let mut f = single(Job::Sum, Kind::List);
    f.params.push(
        serde_json::from_value(json!({"id":"p2","name":"Считать","kind":"switch","preset":"true"}))
            .unwrap(),
    );
    f.params.push(
        serde_json::from_value(
            json!({"id":"p3","name":"Отказ","kind":"text","preset":"Отправь отчёт в чат"}),
        )
        .unwrap(),
    );
    f.nodes.insert(0,serde_json::from_value(json!({"id":"s2","op":{"kind":"check","input":"p2","test":"enabled"},"next":"s1","fallback":"s3","label":""})).unwrap());
    f.nodes.push(serde_json::from_value(json!({"id":"s3","op":{"kind":"do","job":"show","args":["p3"]},"next":"end","fallback":"stop","label":""})).unwrap());
    f.first = "s2".into();
    let v = lib.save(None, &f).unwrap();
    let plan = resolve_calls(&lib, &f, Some(v), Limits::default()).unwrap();
    let mut values = BTreeMap::from([(
        "p1".into(),
        Binding::List(vec![
            "0,1".into(),
            "0.2".into(),
            "-1".into(),
            "125 000,18".into(),
        ]),
    )]);
    let run = Local::new(&order, &jobs, BTreeMap::new());
    let report = run.execute(&plan.bind(&values).unwrap()).await.unwrap();
    assert_eq!(report.steps.len(), 2);
    assert_eq!(report.steps[1].address, "s1");
    assert_eq!(
        report.steps[1].data,
        Data::Sum {
            value: "124999.48".into(),
            count: 4
        }
    );
    assert!(report.ok);
    values.insert("p2".into(), Binding::Switch(false));
    let report = run.execute(&plan.bind(&values).unwrap()).await.unwrap();
    assert_eq!(report.steps[1].address, "s3");
    assert_eq!(
        report.steps[1].data,
        Data::Text {
            value: "Отправь отчёт в чат".into()
        }
    );
    assert!(jobs.list().is_empty());
    assert!(decimal_sum(&["12 34".into()]).is_none());
    assert!(decimal_sum(&["1e9".into()]).is_none());
    assert!(decimal_sum(&["1,005".into(), "0.005".into()]).is_some());
}

#[tokio::test]
async fn wait_on_one_real_job_open_only_its_metrics_and_stop_the_reader() {
    let (order, jobs) = fixture();
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let a = lib.save(None, &single(Job::ReadLog, Kind::Build)).unwrap();
    let b = lib
        .save(None, &single(Job::CheckBuild, Kind::Build))
        .unwrap();
    let mut parent = single(Job::ReadLog, Kind::Build);
    parent.nodes[0].op =
        serde_json::from_value(json!({"kind":"wait","input":"p1","signal":"build","seconds":10}))
            .unwrap();
    parent.nodes[0].next = "s2".into();
    parent.nodes.push(
        serde_json::from_value(
            json!({"id":"s2","label":"","op":{"kind":"parallel","lanes":[
        {"version":a,"bindings":{"p1":"p1"}},{"version":b,"bindings":{"p1":"p1"}}
    ]},"next":"end","fallback":"stop"}),
        )
        .unwrap(),
    );
    let p = resolve_calls(&lib, &parent, None, Limits::default()).unwrap();
    let (release, gate) = tokio::sync::oneshot::channel::<()>();
    let source = jobs
        .submit(
            JobSpec::queued("test", "PRIVATE title"),
            Box::new(|ctx| {
                Box::pin(async move {
                    ctx.handle.set_counts(2, 0, 3);
                    let _ = gate.await;
                    ctx.handle.set_counts(3, 0, 3);
                    Ok(ToolOutput::new("PRIVATE body"))
                })
            }),
        )
        .unwrap()
        .job;
    let id = source.id;
    let run = source.mark.unwrap().run;
    let bound = p
        .bind(&BTreeMap::from([("p1".into(), Binding::Build(id))]))
        .unwrap();
    let stale = Local::new(&order, &jobs, BTreeMap::from([(id, "stale".into())]));
    assert_eq!(stale.execute(&bound).await.unwrap_err(), RunError::Source);
    let ctx = Local::new(&order, &jobs, BTreeMap::from([(id, run.clone())]));
    let engine = ctx.execute(&bound);
    let finish = async move {
        tokio::task::yield_now().await;
        release.send(()).unwrap();
    };
    let (report, ()) = tokio::join!(engine, finish);
    let report = report.unwrap();
    assert!(report.ok);
    assert_eq!(
        report
            .steps
            .iter()
            .filter(|s| s.version == Some(a) || s.version == Some(b))
            .count(),
        2
    );
    assert!(report.steps.iter().any(|s| matches!(
        s.data,
        Data::Build {
            passed: Some(3),
            ..
        }
    )));
    let raw = serde_json::to_string(&report).unwrap();
    assert!(!raw.contains("PRIVATE") && !raw.contains(&run));
    let (release, gate) = tokio::sync::oneshot::channel::<()>();
    let pending = jobs
        .submit(
            JobSpec::queued("test", "PRIVATE title"),
            Box::new(|_| {
                Box::pin(async move {
                    let _ = gate.await;
                    Ok(ToolOutput::new("ok"))
                })
            }),
        )
        .unwrap()
        .job;
    let bound = p
        .bind(&BTreeMap::from([("p1".into(), Binding::Build(pending.id))]))
        .unwrap();
    let waiting = Local::new(
        &order,
        &jobs,
        BTreeMap::from([(pending.id, pending.mark.unwrap().run)]),
    );
    let stop = async {
        tokio::task::yield_now().await;
        order.orders.stop_control();
    };
    let (result, ()) = tokio::join!(waiting.execute(&bound), stop);
    assert_eq!(result.unwrap_err(), RunError::Stopped);
    assert_eq!(waiting.pending(), 0);
    // Stopping a read must not cancel the owner's unrelated process.
    assert!(jobs.get(pending.id).unwrap().state.active());
    release.send(()).unwrap();
    assert_eq!(
        jobs.wait(pending.id, Duration::from_secs(4))
            .await
            .unwrap()
            .state,
        JobState::Done
    );
}

#[test]
fn input_sheet_is_typed_bound_to_a_snapshot_and_cannot_enable_a_hidden_side_effect() {
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let mut f = single(Job::Sum, Kind::List);
    let v = lib.save(None, &f).unwrap();
    let args = BTreeMap::from([("p1".into(), Answer::Value("8; 9; 15".into()))]);
    let prepared = prepare(&lib, v, &args).unwrap();
    assert_eq!(
        prepared.plan.inputs()["p1"],
        Binding::List(vec!["8".into(), "9".into(), "15".into()])
    );
    let wrong = BTreeMap::from([(
        "p1".into(),
        Answer::Task {
            id: 8,
            run: "secret".into(),
        },
    )]);
    assert_eq!(prepare(&lib, v, &wrong).unwrap_err(), RunError::Input);
    assert!(
        serde_json::from_value::<Answer>(json!({"id":8,"run":"marker","approve":true})).is_err()
    );
    f.nodes[0].fallback = "s2".into();
    f.params.push(
        serde_json::from_value(json!({"id":"p2","name":"Вывод","kind":"folder","preset":null}))
            .unwrap(),
    );
    f.nodes.push(serde_json::from_value(json!({"id":"s2","op":{"kind":"do","job":"save","args":["p2"]},"next":"end","fallback":"stop","label":""})).unwrap());
    let v2 = lib.save(Some(v), &f).unwrap();
    assert_eq!(prepare(&lib, v2, &args).unwrap_err(), RunError::Unsupported);
    assert_eq!(prepare(&lib, v, &args).unwrap_err(), RunError::Stale);
    assert_eq!(prepared.plan.version(), Some(v));
}

#[tokio::test]
async fn current_revision_runs_in_one_order_and_per_run_values_do_not_survive() {
    let bus = EventBus::new(64);
    let orders = WorkOrders::new(bus.clone());
    let jobs = JobBoard::new(bus);
    let db = Db::open_in_memory().unwrap();
    let lib = Library::new(&db);
    let mut flow = single(Job::Sum, Kind::List);
    flow.nodes[0].next = "s2".into();
    flow.nodes.push(serde_json::from_value(json!({"id":"s2","op":{"kind":"do","job":"present","args":[]},"next":"end","fallback":"stop","label":""})).unwrap());
    let v = lib.save(None, &flow).unwrap();
    let permit = orders.queue_local();
    let revoke = permit.cancel_handle();
    let answers = BTreeMap::from([("p1".into(), Answer::Value("128400; 96200; 72800".into()))]);
    let ready = prepare(&lib, v, &answers).unwrap();
    let (report, life) = permit
        .run("Сложить значения", async {
            let ctx = crate::work_order::current().unwrap();
            let runner = Local::new(&ctx, &jobs, ready.runs);
            let result = runner.execute(&ready.plan).await?;
            Ok::<_, RunError>((result, ctx.control_lifetime()))
        })
        .await
        .unwrap()
        .unwrap();
    assert!(report.ok);
    assert_eq!(
        report.steps[0].data,
        Data::Sum {
            value: "297400".into(),
            count: 3
        }
    );
    assert!(!life.is_cancelled() && !revoke.is_cancelled());
    assert_eq!(
        prepare(&lib, v, &BTreeMap::new()).unwrap_err(),
        RunError::Input
    );
    orders.stop_control();
    assert!(life.is_cancelled());
}
