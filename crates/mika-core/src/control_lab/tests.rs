use super::*;
use crate::escape::{EscapeTracker, KeyEdge};
use crate::work_order::WindowId;
use crate::EventBus;

fn setup() -> (WorkOrders, WindowSource) {
    (
        WorkOrders::new(EventBus::new(128)),
        WindowSource {
            id: WindowId {
                handle: 242,
                pid: 5,
                started: 237,
            },
            process: "mika-gui.exe".into(),
            title: "Проверка остановки".into(),
            display: [0, 0, 1920, 1080],
        },
    )
}

fn escape(orders: &WorkOrders) {
    let mut tracker = EscapeTracker::default();
    assert!(!tracker.dispatch(orders, KeyEdge::Press, 10));
    assert!(!tracker.dispatch(orders, KeyEdge::Release, 170));
    assert!(tracker.dispatch(orders, KeyEdge::Press, 500));
}

#[test]
fn control_lab_requires_physical_esc_and_rejects_a_delayed_answer() {
    let (orders, source) = setup();
    let start = Instant::now();
    let mut lab = Run::begin(orders.clone(), source.clone(), false, start).unwrap();
    let view = lab.advance(start + Duration::from_millis(450));
    assert_eq!(view.phase, Stage::Scrolling);
    assert_eq!(view.count, 1);
    assert!(view.synthetic_ignored);
    assert_eq!(orders.human_input(), 0);
    let next = lab.advance(start + Duration::from_millis(900));
    assert_eq!(next.count, 2);
    escape(&orders);
    assert!(orders.active().is_empty());
    let stopped = lab.advance(start + Duration::from_secs(4));
    assert_eq!(stopped.count, 2);
    assert_eq!(stopped.phase, Stage::Waiting);
    let other = Run::begin(orders.clone(), source, false, start).unwrap();
    let done = lab.advance(start + Duration::from_secs(6));
    assert_eq!(done.phase, Stage::Passed);
    assert_eq!(done.stopped_at, Some(2));
    assert_eq!(done.count, 2);
    assert!(done.reply_denied);
    assert!(done.escaped);
    assert_eq!(orders.active()[0].task_id, other.stamp.task_id);
    assert_ne!(other.stamp.task_id, lab.stamp.task_id);
    assert_eq!(lab.advance(start + Duration::from_secs(200)).count, 2);
    drop(other);
    assert!(orders.active().is_empty());
}

#[test]
fn control_lab_pause_rechecks_the_same_window_and_fences_old_steps() {
    let (orders, source) = setup();
    let start = Instant::now();
    let mut lab = Run::begin(orders.clone(), source.clone(), true, start).unwrap();
    let previous = lab.stamp;
    assert_eq!(lab.advance(start + Duration::from_millis(450)).count, 1);
    assert_eq!(orders.human_input(), 1);
    assert_eq!(
        lab.advance(start + Duration::from_secs(1)).phase,
        Stage::Paused
    );
    let mut changed = source.clone();
    changed.id.started += 1;
    assert!(!lab.resume(&changed, start + Duration::from_secs(2)));
    assert_eq!(lab.advance(start + Duration::from_secs(3)).count, 1);
    assert!(lab.resume(&source, start + Duration::from_secs(4)));
    assert_ne!(lab.stamp, previous);
    assert_eq!(lab.advance(start + Duration::from_secs(5)).count, 2);
    assert_eq!(orders.human_input(), 1);
    escape(&orders);
    assert_eq!(
        lab.advance(start + Duration::from_secs(6)).phase,
        Stage::Waiting
    );
    assert_eq!(
        lab.advance(start + Duration::from_secs(8)).phase,
        Stage::Passed
    );
}

#[test]
fn control_lab_never_confuses_a_button_or_disabled_hook_with_a_physical_stop() {
    for mode in 0..3 {
        let (orders, source) = setup();
        let start = Instant::now();
        let mut lab = Run::begin(orders.clone(), source.clone(), false, start).unwrap();
        lab.advance(start + Duration::from_secs(1));
        match mode {
            0 => {
                lab.cancel();
            }
            1 => {
                orders.disable_control();
            }
            _ => {
                orders.stop_all();
            }
        }
        lab.advance(start + Duration::from_secs(2));
        let finish = lab.advance(start + Duration::from_secs(6));
        assert_ne!(finish.phase, Stage::Passed);
        assert!(!finish.escaped);
        assert_eq!(finish.count, 1);
        assert!(orders.active().is_empty());
        if mode == 1 {
            assert!(Run::begin(orders, source, false, start).is_err());
        }
    }
}

#[test]
fn control_lab_incomplete_or_early_stop_is_not_a_pass() {
    let (orders, source) = setup();
    let started = Instant::now();
    let mut early = Run::begin(orders.clone(), source.clone(), false, started).unwrap();
    escape(&orders);
    early.advance(started);
    assert_eq!(
        early.advance(started + Duration::from_secs(2)).phase,
        Stage::Failed
    );
    let mut next = Run::begin(orders.clone(), source.clone(), false, started).unwrap();
    assert!(Run::begin(orders.clone(), source, false, started).is_err());
    for n in 1..=60 {
        next.advance(started + Duration::from_secs(n));
    }
    assert_eq!(next.report().phase, Stage::Finished);
    assert_eq!(next.report().count, 48);
    assert!(orders.active().is_empty());
}
