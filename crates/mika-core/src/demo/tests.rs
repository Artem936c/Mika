use super::*;
use crate::escape::{EscapeTracker, KeyEdge};
use crate::work_order::{Goal, WindowId, WindowSource, WorkOrders};
use crate::EventBus;

fn window(n: u32) -> WindowSource {
    WindowSource {
        id: WindowId {
            handle: u64::from(n),
            pid: n + 30,
            started: 7000,
        },
        process: "tester.exe".into(),
        title: format!("Окно SECRET {n}"),
        display: [0, 0, 1920, 1080],
    }
}
fn input(w: u32, role: Role, name: &str) -> ObservedInput {
    ObservedInput {
        window: window(w),
        role,
        target: Target::from_label(name),
        action: Action::Press,
        protected: false,
        injected: false,
    }
}
#[test]
fn demo_never_replays_user_input() {
    let orders = WorkOrders::new(EventBus::new(64));
    let task = orders.begin(Goal::new("Показ"), Scope::default());
    let stamp = orders.stamp(task).unwrap();
    let mut demo = Recorder::start(orders.clone(), stamp, vec![window(1), window(2)]).unwrap();
    assert!(!orders.allow_focus(stamp));
    assert!(!orders.allow_window(stamp, window(1).id));
    assert!(!orders.allow_source(stamp, window(1)));
    assert!(!orders.watch_field(stamp, window(1)));
    assert!(!orders.can_access(stamp, window(1).id, false));
    assert_eq!(demo.enter(Some(&window(1))), Status::Watching);
    assert!(demo.push(input(1, Role::Button, "Экспорт")));
    assert!(!demo.push(ObservedInput {
        injected: true,
        ..input(1, Role::Button, "Открыть")
    }));
    assert!(!demo.push(ObservedInput {
        protected: true,
        action: Action::Fill,
        ..input(1, Role::Edit, "SECRET")
    }));
    assert!(!demo.push(ObservedInput {
        action: Action::Move,
        ..input(1, Role::Other, "Сохранить")
    }));
    assert_eq!(demo.enter(Some(&window(2))), Status::Watching);
    assert!(demo.push(ObservedInput {
        action: Action::Fill,
        ..input(2, Role::Edit, "Имя файла")
    }));
    assert!(demo.push(ObservedInput {
        action: Action::Fill,
        ..input(2, Role::Edit, "Имя файла")
    }));
    assert!(demo.push(input(2, Role::Button, "Сохранить копию")));
    assert_eq!(demo.steps().len(), 3);
    assert_eq!(demo.steps()[1].effect, Effect::Parameter);
    assert_eq!(demo.steps()[2].target, Target::SaveCopy);
    assert_eq!(demo.enter(Some(&window(3))), Status::Outside);
    assert!(!demo.push(input(3, Role::Button, "SECRET")));
    assert_eq!(demo.enter(Some(&window(1))), Status::Outside);
    assert!(!demo.push(input(1, Role::Button, "Открыть")));
    assert!(demo.resume());
    assert_eq!(demo.enter(Some(&window(1))), Status::Watching);
    let mut esc = EscapeTracker::default();
    assert!(!esc.dispatch(&orders, KeyEdge::Press, 30));
    assert!(!esc.dispatch(&orders, KeyEdge::Release, 79));
    assert!(esc.dispatch(&orders, KeyEdge::Press, 260));
    assert!(!demo.push(input(1, Role::Button, "Открыть")));
    assert_eq!(demo.status(), Status::Stopped);
    assert!(!demo.resume());
    assert_eq!(demo.steps().len(), 3);
    let json = serde_json::to_string(demo.steps()).unwrap();
    for raw in [
        "SECRET",
        "tester.exe",
        "7000",
        "Имя файла",
        "handle",
        "pid",
        "value",
        "text",
        "coords",
    ] {
        assert!(!json.contains(raw));
    }
}
#[test]
fn ambiguous_step_can_be_repaired_in_isolation_without_changing_its_siblings() {
    let orders = WorkOrders::new(EventBus::new(32));
    let task = orders.begin(Goal::new("Показ"), Scope::default());
    let stamp = orders.stamp(task).unwrap();
    let mut d = Recorder::start(orders.clone(), stamp, vec![window(1)]).unwrap();
    assert_eq!(d.enter(Some(&window(1))), Status::Watching);
    assert!(d.push(input(1, Role::Button, "Открыть")));
    assert!(d.push(input(1, Role::Button, "SECRET")));
    assert!(d.push(input(1, Role::Button, "Сохранить")));
    let list = d.steps().to_vec();
    assert!(list[1].unclear());
    assert!(d.repeat(1));
    assert_eq!(d.enter(Some(&window(1))), Status::Watching);
    assert!(d.push(input(1, Role::Button, "Проверить")));
    assert_eq!(d.status(), Status::Paused);
    assert_eq!(d.steps().len(), 3);
    assert_eq!(d.steps()[1].target, Target::Check);
    for i in [0, 2] {
        assert_eq!(d.steps()[i], list[i])
    }
    let repaired = d.steps()[1];
    assert!(d.remove(0));
    assert_eq!(d.steps(), &[repaired, list[2]]);
    assert!(d.resume());
    let mut other = window(1);
    other.id.started += 1;
    assert_eq!(d.enter(Some(&other)), Status::Replaced);
    assert!(!d.resume());
}

#[test]
fn physical_permission_expires_and_movement_cannot_seed_a_demo() {
    let p = Activity::default();
    assert!(p.recent(100).is_none());
    p.human(10);
    assert!(p.recent(20).is_none());
    let permit = p.arm(9).unwrap();
    assert!(p.arm(10).is_none());
    assert!(p.recent(30).is_none());
    permit.enable(true);
    p.human(31);
    let first = p.recent(50).unwrap();
    assert!(p.recent(950).is_none());
    assert!(p.recent(10).is_none());
    p.human(1001);
    assert_ne!(first, p.recent(1002).unwrap());
    drop(permit);
    assert!(p.recent(1010).is_none());
    let _next = p.arm(11).unwrap();
    assert!(p.recent(1012).is_none());
}

#[test]
fn fills_only_collapse_within_one_continuous_visit_to_the_field() {
    let orders = WorkOrders::new(EventBus::new(32));
    let task = orders.begin(Goal::new("Показ"), Scope::default());
    let mut d = Recorder::start(
        orders.clone(),
        orders.stamp(task).unwrap(),
        vec![window(1), window(2)],
    )
    .unwrap();
    let fill = || ObservedInput {
        action: Action::Fill,
        ..input(1, Role::Edit, "")
    };
    assert_eq!(d.enter(Some(&window(1))), Status::Watching);
    assert!(d.push(fill()));
    assert_eq!(d.enter(Some(&window(1))), Status::Watching);
    assert!(d.push(fill()));
    assert_eq!(d.steps().len(), 1);
    assert!(d.pause() && d.resume());
    assert_eq!(d.enter(Some(&window(1))), Status::Watching);
    assert!(d.push(fill()));
    assert_eq!(d.steps().len(), 2);
    assert_eq!(d.enter(Some(&window(2))), Status::Watching);
    assert_eq!(d.enter(Some(&window(1))), Status::Watching);
    assert!(d.push(fill()));
    assert_eq!(d.steps().len(), 3);
}
