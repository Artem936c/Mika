use super::*;
use crate::{
    project_debug::{Direction, Phase as Stage, Trace},
    project_examples::exercise,
    project_profiles::Language,
};
use mika_core::bgjobs::JobBoard;

async fn status(hub: &IdeBridge, id: &str, stage: Stage) -> Trace {
    tokio::time::timeout(Duration::from_secs(80), async {
        loop {
            let state = hub.status(89, id).unwrap();
            assert_eq!(state.phase, Phase::Active, "{:?}", state.reason);
            let view = state.view.unwrap();
            let trace = view.debug.expect("trace connected");
            if trace.phase == stage {
                return trace;
            }
            assert!(
                !matches!(
                    trace.phase,
                    Stage::Stopped | Stage::Unverified | Stage::Failed | Stage::Unknown
                ),
                "unexpected phase {:?}",
                trace.phase
            );
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
    })
    .await
    .unwrap()
}

/// No substitute editor or verification source. The temporary workspace,
/// independent test suite, approved Node child and extension run together.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires an installed VS Code desktop host and Node.js 24"]
async fn ide_bridge_live_vscode_exercise() {
    let host = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../integrations/vscode/host.cjs");
    assert!(host.is_file() && std::env::var_os("VSCODE_PATH").is_some());
    let root = tempfile::Builder::new()
        .prefix("mika-ide-host-")
        .tempdir()
        .unwrap();
    exercise(Language::Javascript).write(root.path()).unwrap();
    let chosen = root.path().to_owned();
    let reviews = ProjectReviews::default();
    let bus = EventBus::new(128);
    let orders = WorkOrders::new(bus.clone());
    let jobs = JobBoard::new(bus);
    let overview = reviews
        .open(orders, 89, move || Ok(Some((vec![chosen], vec![]))))
        .await
        .unwrap()
        .unwrap();
    let file = overview
        .files
        .iter()
        .find(|f| f.path == "gesture.mjs")
        .unwrap()
        .id;
    let profile = reviews
        .profiles(89)
        .unwrap()
        .iter()
        .position(|p| p.language == Language::Javascript)
        .unwrap();
    let plan = reviews.plan_checks(89, profile).unwrap();
    let job = reviews
        .begin_checks(89, &plan.ticket, jobs.clone())
        .unwrap();
    jobs.wait(job, Duration::from_secs(120)).await.unwrap();
    let verified = reviews.check_status(89).unwrap().unwrap().diff.unwrap();
    assert!(reviews.verified_change(89, file, &verified.before, &verified.after));
    let hub = IdeBridge::default();
    let pair = hub.pair(reviews.clone(), 89, file).await.unwrap();
    let mut host = tokio::process::Command::new("node")
        .arg(host)
        .arg("--paired-exercise")
        .env("MIKA_FIXTURE", root.path())
        .env("MIKA_PAIR_CODE", pair.code)
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let key = &pair.id;
    let view = tokio::time::timeout(Duration::from_secs(85), async {
        loop {
            let state = hub.status(89, key).unwrap();
            if state.phase != Phase::Pairing {
                assert_eq!(state.phase, Phase::Active, "{:?}", state.reason);
                break state.view.unwrap();
            }
            assert!(host.try_wait().unwrap().is_none());
            tokio::time::sleep(Duration::from_millis(35)).await;
        }
    })
    .await
    .unwrap();
    assert!(view.debug_possible && view.debug.is_none() && !view.document.dirty);
    assert!(reviews.has_editor(89, file));
    hub.call(89, key, Action::PrepareDebug).await.unwrap();
    let trace = status(&hub, key, Stage::Ready).await;
    assert_eq!(trace.launch.as_ref().unwrap().job, job);
    assert!(trace.pid.is_none());
    assert!(hub
        .call(89, key, Action::StartDebug { id: "wrong".into() })
        .await
        .is_err());
    let id = trace.id;
    hub.call(89, key, Action::StartDebug { id: id.clone() })
        .await
        .unwrap();
    let observed = status(&hub, key, Stage::Paused).await;
    assert_eq!(observed.hit.unwrap().frames[0].line, 7);
    assert!(hub.call(89, key, Action::Offer).await.is_err());
    hub.call(
        89,
        key,
        Action::StepDebug {
            id,
            step: Direction::Over,
        },
    )
    .await
    .unwrap();
    let result = status(&hub, key, Stage::Done).await;
    assert!(result.removed && result.pid == observed.pid);
    assert_eq!(result.after.unwrap().locals.ms, Some(65));
    let offered = hub.call(89, key, Action::Offer).await.unwrap();
    let proposal = offered.status.view.unwrap().proposal.unwrap();
    assert_eq!(proposal.old_hash, verified.before);
    assert_eq!(proposal.new_hash, verified.after);
    let edited = hub
        .call(
            89,
            key,
            Action::Apply {
                proposal: proposal.id,
            },
        )
        .await
        .unwrap();
    assert!(edited.status.view.unwrap().document.dirty);
    hub.call(89, key, Action::Import).await.unwrap();
    assert_eq!(
        reviews.read(89, file).unwrap().text,
        include_str!("../../project_examples/templates/gesture.mjs")
    );
    hub.disconnect(89, key);
    assert!(tokio::time::timeout(Duration::from_secs(25), host.wait())
        .await
        .unwrap()
        .unwrap()
        .success());
    assert_eq!(
        fs::read_to_string(root.path().join("gesture.mjs")).unwrap(),
        exercise(Language::Javascript).0["gesture.mjs"]
    );
    assert!(reviews.has_editor(89, file));
    reviews.shutdown().await.unwrap();
}
