use super::*;
use serde_json::json;

fn pinned_document() -> Document {
    serde_json::from_value(json!({
        "identity": {"product":"vscode", "pid":100, "window":"first", "root":"/demo","path":"/demo/gesture.mjs"},
        "trusted":true, "dirty":false, "selection":[0,0], "version":8, "features":{"reveal":true}
    })).unwrap()
}

fn observed_stop() -> Stop {
    serde_json::from_value(json!({
        "pid":381, "module":BEFORE, "driver":driver_digest(), "build":"v24.22.3",
        "script":"150", "breakpoint":"4:6:0:150", "bound":7,
        "frames":[
            {"name":"firstStop","source":"gesture","line":7},
            {"name":"runGesture","source":"driver","line":caller_line()}
        ],
        "locals":{"event":"D65","held":true,"previous":0}
    }))
    .unwrap()
}

#[test]
fn debug_step_requires_verified_target_and_keeps_user_breakpoints() {
    let document = pinned_document();
    let mut run = Binding {
        document: document.clone(),
        pid: 381,
        build: "v24.22.3".into(),
        pause: None,
    };
    assert!(resolve_debug_target(&run, &document).is_none());
    run.pause = Some(observed_stop());
    let own = resolve_debug_target(&run, &document).unwrap();
    assert_eq!(own.breakpoint, "4:6:0:150");
    // The same breakpoint identifier can exist in another process.
    let mut user = run.clone();
    user.pid = 382;
    assert!(resolve_debug_target(&user, &document).is_none());
    assert_eq!(user.pause.as_ref().unwrap().breakpoint, "4:6:0:150");
    for edit in [
        |d: &mut Document| d.identity.window = "second".into(),
        |d: &mut Document| d.identity.path = "/other/gesture.mjs".into(),
        |d: &mut Document| d.identity.pid += 1,
        |d: &mut Document| d.version += 1,
        |d: &mut Document| d.dirty = true,
        |d: &mut Document| d.trusted = false,
    ] {
        let mut changed = document.clone();
        edit(&mut changed);
        assert!(resolve_debug_target(&run, &changed).is_none());
    }
    for mismatch in [
        |s: &mut Stop| s.bound = 0,
        |s: &mut Stop| s.breakpoint.clear(),
        |s: &mut Stop| s.build = "v25.0.1".into(),
        |s: &mut Stop| s.module = AFTER.into(),
        |s: &mut Stop| s.driver = BEFORE.into(),
        |s: &mut Stop| s.pid = 382,
        |s: &mut Stop| s.frames[0].line += 1,
        |s: &mut Stop| s.locals.held = Some(false),
        |s: &mut Stop| s.locals.event = Some("D0".into()),
    ] {
        let mut changed = run.clone();
        mismatch(changed.pause.as_mut().unwrap());
        assert!(resolve_debug_target(&changed, &document).is_none());
    }
    let mut after = own.clone();
    after.frames[0].line += 1;
    after.step = Some(Direction::Over);
    after.removed = true;
    after.locals.ms = Some(65);
    assert!(own.confirms(&after, Direction::Over));
    assert!(!own.confirms(&after, Direction::Into));
    after.breakpoint = "user".into();
    assert!(!own.confirms(&after, Direction::Over));
    after.breakpoint.clone_from(&own.breakpoint);
    after.script = "151".into();
    assert!(!own.confirms(&after, Direction::Over));
    run.pause = None;
    assert!(resolve_debug_target(&run, &document).is_none());
}

use crate::{project_profiles::Language, project_snapshot::ProjectReviews};
use mika_core::{bgjobs::JobBoard, work_order::WorkOrders, EventBus};
use std::time::Duration;

#[tokio::test]
async fn debug_needs_completed_local_proof_before_any_child_can_start() {
    let reviews = ProjectReviews::default();
    let orders = WorkOrders::new(EventBus::new(32));
    let view = reviews
        .open_exercise(orders, 79, Language::Javascript)
        .await
        .unwrap()
        .unwrap();
    let id = view
        .files
        .iter()
        .find(|file| file.path == "gesture.mjs")
        .unwrap()
        .id;
    let target = reviews.ide_target(79, id).unwrap();
    let mut doc = pinned_document();
    doc.identity.path = target.path.clone();
    doc.identity.root = target.root.clone();
    assert!(eligible(&target, &doc));
    let trace = DebugRun::prepare(
        reviews.clone(),
        target.clone(),
        doc.clone(),
        "ticket".into(),
    )
    .unwrap();
    assert!(!trace.start("ticket", &doc));
    wait(&trace, Phase::Unverified).await;
    assert!(trace.view().pid.is_none());
    assert!(!trace.busy());
    trace.state.lock().phase = Phase::Unknown;
    assert!(trace.busy());
    assert!(!trace.stop("ticket"));
    assert!(!trace.start("ticket", &doc));
    doc.dirty = true;
    assert!(!eligible(&target, &doc));
    assert!(DebugRun::prepare(reviews.clone(), target, doc, "other".into()).is_none());
    reviews.shutdown().await.unwrap();
}

async fn wait(trace: &DebugRun, phase: Phase) -> Trace {
    tokio::time::timeout(Duration::from_secs(90), async {
        loop {
            let status = trace.view();
            if status.phase == phase {
                return status;
            }
            assert!(
                !status.phase.final_state(),
                "wanted {phase:?}, got {:?}",
                status.phase
            );
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires local Node.js 24 and the offline exercise runner"]
async fn debug_approved_exercise_binds_process_confirms_step_and_honors_stop() {
    let reviews = ProjectReviews::default();
    let bus = EventBus::new(128);
    let orders = WorkOrders::new(bus.clone());
    let jobs = JobBoard::new(bus);
    let view = reviews
        .open_exercise(orders.clone(), 80, Language::Javascript)
        .await
        .unwrap()
        .unwrap();
    let file = view
        .files
        .iter()
        .find(|file| file.path == "gesture.mjs")
        .unwrap()
        .id;
    let profile = reviews
        .profiles(80)
        .unwrap()
        .iter()
        .position(|p| p.language == Language::Javascript)
        .unwrap();
    let plan = reviews.plan_checks(80, profile).unwrap();
    let job = reviews
        .begin_checks(80, &plan.ticket, jobs.clone())
        .unwrap();
    jobs.wait(job, Duration::from_secs(160)).await.unwrap();
    let report = reviews.check_status(80).unwrap().unwrap();
    assert!(
        reviews.verified_change(80, file, BEFORE, AFTER),
        "actual {:?}",
        report.verdict
    );
    assert_eq!(
        report.runtime.as_ref().unwrap().sha256,
        plan.tools[0].sha256
    );
    let target = reviews.ide_target(80, file).unwrap();
    let mut doc = pinned_document();
    doc.identity.path = target.path.clone();
    doc.identity.root = target.root.clone();
    for (i, direction) in [
        Some(Direction::Over),
        Some(Direction::Into),
        Some(Direction::Out),
        None,
        None,
    ]
    .into_iter()
    .enumerate()
    {
        let id = format!("local-{i}");
        let trace =
            DebugRun::prepare(reviews.clone(), target.clone(), doc.clone(), id.clone()).unwrap();
        let status = wait(&trace, Phase::Ready).await;
        let launch = status.launch.unwrap();
        assert_eq!(launch.sha256, plan.tools[0].sha256);
        assert!(status.pid.is_none());
        assert!(!trace.start("other", &doc));
        assert!(trace.start(&id, &doc));
        assert!(!trace.start(&id, &doc));
        let pause = wait(&trace, Phase::Paused).await;
        let pid = pause.pid.unwrap();
        assert_ne!(pid, std::process::id());
        let hit = pause.hit.unwrap();
        assert_eq!(hit.frames[0].line, 7);
        assert_eq!(hit.locals.event.as_deref(), Some("D65"));
        assert_eq!(hit.locals.held, Some(true));
        assert_eq!(hit.locals.previous, Some(0));
        let mut stale = doc.clone();
        stale.version += 1;
        assert!(!trace.step(&id, Direction::Over, &stale));
        assert!(!trace.step("other", Direction::Over, &doc));
        if let Some(direction) = direction {
            assert!(trace.step(&id, direction, &doc));
            assert!(!trace.step(&id, direction, &doc));
            let done = wait(&trace, Phase::Done).await;
            assert_eq!(done.pid, Some(pid));
            assert_eq!(done.direction, Some(direction));
            assert_eq!(done.exit, Some(0));
            assert!(done.removed);
            if direction == Direction::Out {
                assert_eq!(done.after.unwrap().frames[0].name, "runGesture");
            } else {
                assert_eq!(done.after.unwrap().locals.ms, Some(65));
            }
        } else {
            if i == 3 {
                assert!(!trace.stop("other"));
                assert!(trace.stop(&id));
            } else {
                assert_eq!(orders.stop_control(), 1);
            }
            let stopped = wait(&trace, Phase::Stopped).await;
            assert!(stopped.after.is_none());
            assert!(!trace.step(&id, Direction::Over, &doc));
        }
        if i < 4 {
            target.check_disk().unwrap();
        }
    }
    reviews.shutdown().await.unwrap();
}
