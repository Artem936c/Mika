use super::*;
use mika_core::work_order::WindowId;

fn panel(id: &str, work: Area) -> Display {
    Display {
        id: id.into(),
        full: work,
        work,
        scale: 100,
    }
}
fn window(i: u64, title: &str, frame: Area, screen: &Display) -> Candidate {
    Candidate {
        source: WindowSource {
            id: WindowId {
                handle: i,
                pid: i as u32 + 20,
                started: 42,
            },
            title: title.into(),
            process: "notepad.exe".into(),
            display: screen.full,
        },
        frame,
        movable: true,
    }
}

#[test]
fn missing_monitor_keeps_windows_reachable() {
    let main = panel("main", [0, 0, 1500, 900]);
    let left = panel("left", [-1920, -120, 1920, 1080]);
    let screens = [main.clone(), left.clone()];
    let w1 = window(1, "Расчёты.txt", [0, 0, 750, 900], &main);
    let w2 = window(2, "*Без имени — Блокнот", [-960, -120, 960, 1080], &left);
    let layout = save("День", Mode::Work, &screens, &[w1, w2]).unwrap();
    let wire = serde_json::to_string(&layout).unwrap();
    for forbidden in [
        "Без имени",
        "Расчёты",
        "pid",
        "handle",
        "started",
        "focus",
        "window_grant",
    ] {
        assert!(!wire.contains(forbidden));
    }
    let small = panel("main", [48, 0, 976, 730]);
    let p = restore_layout(&layout, std::slice::from_ref(&small));
    assert_eq!(p.len(), 2);
    assert!(!p[0].fallback && p[1].fallback);
    assert_eq!(p[1].frame, [536, 0, 488, 730]);
    for step in p {
        assert!(inside(step.frame, small.work));
    }
    let back = Display {
        scale: 150,
        ..panel("left", [-2560, -280, 2560, 1440])
    };
    let p = restore_layout(&layout, &[main, back]);
    assert_eq!(p[1].frame, [-1280, -280, 1280, 1440]);
    assert!(!p[1].fallback);
    assert_eq!(wire, serde_json::to_string(&layout).unwrap());
    assert!(restore_layout(&layout, &[]).is_empty());
}

#[test]
fn workspace_never_substitutes_a_new_document_or_relaunches_a_running_process() {
    let s = [panel("main", [0, 0, 1600, 900])];
    let a = window(1, "Draft A", [8, 10, 784, 880], &s[0]);
    let b = window(2, "Draft B", [800, 10, 784, 880], &s[0]);
    let layout = save("Work", Mode::Work, &s, &[a.clone(), b.clone()]).unwrap();
    let c = window(3, "Draft C", b.frame, &s[0]);
    let mut live = vec![c, a.clone()];
    let running = vec!["notepad.exe".to_owned()];
    let plan = resolve(&layout, &s, &live, &running);
    assert_eq!(plan[0].candidate, Some(1));
    assert_eq!(plan[1].status, Status::Choose);
    assert_eq!(plan[1].candidate, None);
    live.push(window(4, "Draft A", a.frame, &s[0]));
    assert_eq!(
        resolve(&layout, &s, &live, &running)[0].status,
        Status::Choose
    );
    assert!(resolve(&layout, &s, &[], &running)
        .iter()
        .all(|p| p.status == Status::Unavailable));
    let absent = resolve(&layout, &s, &[], &[]);
    assert_eq!(
        absent.iter().filter(|p| p.status == Status::Launch).count(),
        1
    );
    assert!(absent.iter().all(|p| p.candidate.is_none()));
}

#[test]
fn workspace_rejects_corrupt_layouts_or_empty_coordinates() {
    let s = [panel("home", [0, 0, 1366, 728])];
    let w = window(1, "*Draft", [0, 0, 1200, 600], &s[0]);
    assert!(save("", Mode::Play, &s, std::slice::from_ref(&w)).is_err());
    assert!(save("Game", Mode::Play, &s, &[w.clone(), w.clone()]).is_err());
    let mut layout = save("Game", Mode::Play, &s, &[w]).unwrap();
    for area in [[0, 0, 0, 0], [0, 0, i32::MAX, 400], [0, -1, 10000, 10000]] {
        layout.slots[0].units = area;
        assert!(restore_layout(&layout, &s).is_empty());
    }
}

fn desktop() -> (
    crate::ToolEnv,
    std::sync::Arc<crate::testing::Fakes>,
    WorkOrders,
) {
    let (env, f) = crate::testing::env();
    f.windows.lock().push(crate::sys::WindowInfo {
        id: 17,
        title: "*Draft".into(),
        process: "notepad.exe".into(),
    });
    f.window_bounds.lock().insert(
        17,
        Rect {
            x: 0,
            y: 0,
            w: 960,
            h: 840,
        },
    );
    let orders = WorkOrders::new(mika_core::EventBus::new(40));
    (env, f, orders)
}
#[tokio::test]
async fn workspace_revalidates_before_every_move_and_undo_grants_are_fresh() {
    let (env, f, orders) = desktop();
    let saved = Capture::new(&env, &orders)
        .unwrap()
        .layout("Work", Mode::Work, &[0])
        .unwrap();
    f.window_bounds.lock().get_mut(&17).unwrap().x = 231;
    let before = Capture::new(&env, &orders).unwrap();
    let draft = before.plan(&saved);
    let selection = vec![Pick {
        slot: 0,
        candidate: 0,
    }];
    assert_eq!(draft[0].candidate, Some(0));
    orders.stop_control();
    assert!(before
        .arrange(&env, &saved, selection.clone())
        .await
        .is_err());
    assert_eq!(f.window_bounds.lock()[&17].x, 231);
    let before = Capture::new(&env, &orders).unwrap();
    f.windows.lock()[0].title = "Different".into();
    assert!(before
        .arrange(&env, &saved, selection.clone())
        .await
        .is_err());
    assert_eq!(f.window_bounds.lock()[&17].x, 231);
    f.windows.lock()[0].title = "*Draft".into();
    let before = Capture::new(&env, &orders).unwrap();
    let restore = before
        .arrange(&env, &saved, selection.clone())
        .await
        .unwrap();
    assert_eq!(f.window_bounds.lock()[&17].x, 0);
    assert!(orders.active().is_empty());
    let undo = Capture::new(&env, &orders).unwrap();
    undo.arrange(&env, &restore, selection).await.unwrap();
    assert_eq!(f.window_bounds.lock()[&17].x, 231);
    assert!(orders.active().is_empty());
    assert!(
        f.closed.lock().is_empty() && f.focused.lock().is_empty() && f.opened.lock().is_empty()
    );
}

#[tokio::test]
async fn workspace_denied_rules_and_recycled_handles_stop_a_preview() {
    let (env, f, orders) = desktop();
    let saved = Capture::new(&env, &orders)
        .unwrap()
        .layout("Work", Mode::Work, &[0])
        .unwrap();
    let selection = vec![Pick {
        slot: 0,
        candidate: 0,
    }];
    f.window_bounds.lock().get_mut(&17).unwrap().y = 27;
    let pending = Capture::new(&env, &orders).unwrap();
    f.identities.lock().insert(
        17,
        WindowId {
            handle: 17,
            pid: 120,
            started: 52,
        },
    );
    assert!(pending
        .arrange(&env, &saved, selection.clone())
        .await
        .is_err());
    let pending = Capture::new(&env, &orders).unwrap();
    mika_core::policy::RuleStore::new(env.db.clone())
        .add(
            "arrange_window",
            "notepad.exe",
            mika_core::policy::RuleDecision::Deny,
            mika_core::tools::RiskLevel::Medium,
        )
        .unwrap();
    assert!(pending.arrange(&env, &saved, selection).await.is_err());
    assert_eq!(f.window_bounds.lock()[&17].y, 27);
}

#[tokio::test]
async fn workspace_stop_revokes_saving_and_opening_and_racing_process_never_doubles() {
    let (env, f, orders) = desktop();
    let sample = Capture::new(&env, &orders).unwrap();
    let saved = sample.layout("Desk", Mode::Work, &[0]).unwrap();
    orders.stop_control();
    assert!(!sample.current(&env));
    assert!(sample.layout("Desk", Mode::Work, &[0]).is_err());
    let info = f.windows.lock().pop().unwrap();
    let stale = Capture::new(&env, &orders).unwrap();
    assert_eq!(stale.plan(&saved)[0].status, Status::Launch);
    orders.stop_control();
    assert!(stale.launch(&env, &saved, 0).await.is_err());
    let through_menu = Capture::new(&env, &orders).unwrap();
    f.windows.lock().push(info);
    assert_eq!(
        through_menu.launch(&env, &saved, 0).await,
        Err(Error::Changed)
    );
    assert!(f.opened.lock().is_empty());
    f.windows.lock().clear();
    Capture::new(&env, &orders)
        .unwrap()
        .launch(&env, &saved, 0)
        .await
        .unwrap();
    assert_eq!(*f.opened.lock(), vec![("notepad.exe".into(), None)]);
    assert!(orders.active().is_empty());
    let mut untrusted = saved;
    untrusted.slots[0].process = "new.exe".into();
    assert!(Capture::new(&env, &orders)
        .unwrap()
        .launch(&env, &untrusted, 0)
        .await
        .is_err());
    assert_eq!(f.opened.lock().len(), 1);
}

#[tokio::test]
async fn workspace_writes_undo_only_during_change_and_honours_call_revocation() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    };
    let (env, f, orders) = desktop();
    let layout = Capture::new(&env, &orders)
        .unwrap()
        .layout("A", Mode::Work, &[0])
        .unwrap();
    let count = Arc::new(AtomicUsize::new(0));
    let record = || {
        let count = count.clone();
        move |_: &Layout| {
            count.fetch_add(1, Ordering::Relaxed);
        }
    };
    let selection = vec![Pick {
        slot: 0,
        candidate: 0,
    }];
    Capture::new(&env, &orders)
        .unwrap()
        .arrange_guarded(&env, &layout, selection.clone(), record())
        .await
        .unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 0);
    f.window_bounds.lock().get_mut(&17).unwrap().x = 123;
    let request = orders.queue_local();
    let revoke = request.cancel_handle();
    let preview = Capture::scan(&env, request).unwrap();
    revoke.cancel();
    assert!(preview
        .arrange_guarded(&env, &layout, selection.clone(), record())
        .await
        .is_err());
    assert_eq!(count.load(Ordering::Relaxed), 0);
    assert_eq!(f.window_bounds.lock()[&17].x, 123);
    Capture::new(&env, &orders)
        .unwrap()
        .arrange_guarded(&env, &layout, selection, record())
        .await
        .unwrap();
    assert_eq!(count.load(Ordering::Relaxed), 1);
    assert_eq!(f.window_bounds.lock()[&17].x, 0);
}
