use super::*;
use std::cell::RefCell;

#[derive(Default)]
struct Mock {
    log: RefCell<Vec<(&'static str, Point)>>,
    fail_at: Option<Point>,
}
impl Mock {
    fn record(&self, event: &'static str, at: Point) -> Result<(), String> {
        self.log.borrow_mut().push((event, at));
        if self.fail_at == Some(at) {
            return Err("intervened".into());
        }
        Ok(())
    }
    fn events(&self) -> Vec<&'static str> {
        self.log.borrow().iter().map(|x| x.0).collect()
    }
}
impl Driver for Mock {
    fn hover(&self, at: Point) -> Result<(), String> {
        self.record("move", at)
    }
    fn press(&self, at: Point) -> Result<(), String> {
        self.record("down", at)
    }
    fn release(&self) -> Result<(), String> {
        self.record("up", (0, 0))
    }
    fn wheel(&self, at: Point, _lines: i32) -> Result<(), String> {
        self.record("wheel", at)
    }
    fn tap(&self, at: Point, _button: MouseButton) -> Result<(), String> {
        self.record("tap", at)
    }
    fn between_clicks(&self) {}
}

const A: Point = (-900, 100);
const B: Point = (-200, 500);

#[test]
fn movement_reveals_a_different_button_or_scroll_area_so_no_input_is_sent() {
    for action in [Motion::Click(MouseButton::Left, false), Motion::Wheel(-2)] {
        let d = Mock::default();
        let run = drive(&d, A, action, &mut |_| Err("changed after movement".into()));
        assert!(run.is_err());
        assert_eq!(d.events(), ["move"]);
    }
}
#[test]
fn revalidate_each_half_of_a_double_click() {
    let d = Mock::default();
    let mut n = 0;
    let result = drive(&d, A, Motion::Click(MouseButton::Right, true), &mut |_| {
        n += 1;
        if n == 1 {
            Ok(())
        } else {
            Err("menu".into())
        }
    });
    assert!(result.is_err());
    assert_eq!(d.events(), ["move", "tap"]);
}
#[test]
fn an_interrupted_drag_releases_only_a_button_we_pressed() {
    let d = Mock {
        fail_at: Some(B),
        ..Default::default()
    };
    assert!(drive(&d, A, Motion::Drag(B), &mut |_| Ok(())).is_err());
    let events = d.events();
    assert_eq!(events[0..2], ["move", "down"]);
    assert_eq!(events.last(), Some(&"up"));
    assert_eq!(events.iter().filter(|e| **e == "up").count(), 1);
    let d = Mock {
        fail_at: Some(A),
        ..Default::default()
    };
    assert!(drive(&d, A, Motion::Drag(B), &mut |_| Ok(())).is_err());
    assert_eq!(d.events(), ["move"]);
}
#[test]
fn destination_replaced_before_or_during_a_drag() {
    for fail in [1, 2, 3] {
        let d = Mock::default();
        let mut b = 0;
        let result = drive(&d, A, Motion::Drag(B), &mut |p| {
            if p == B {
                b += 1
            }
            if b == fail {
                Err("replaced".into())
            } else {
                Ok(())
            }
        });
        assert!(result.is_err());
        let events = d.events();
        if fail == 1 {
            assert_eq!(events, ["move"])
        } else {
            assert_eq!(events.last(), Some(&"up"))
        }
        assert_eq!(d.log.borrow().iter().any(|e| e.1 == B), fail == 3);
    }
}
#[test]
fn a_valid_drag_has_one_down_finite_movement_and_one_up() {
    let d = Mock::default();
    drive(&d, A, Motion::Drag(B), &mut |_| Ok(())).unwrap();
    assert_eq!(d.events(), ["move", "down", "move", "move", "up"]);
    assert_eq!(d.log.borrow()[3].1, B);
    assert_ne!(d.log.borrow()[2].1, A);
    assert_ne!(d.log.borrow()[2].1, B);
}
#[test]
fn never_drag_to_the_source_even_on_invalid_input() {
    let d = Mock::default();
    assert!(drive(&d, A, Motion::Drag(A), &mut |_| Ok(())).is_err());
    assert!(d.events().is_empty());
}
