use super::*;
use crate::{
    work_order::{Goal, Scope, WorkOrders},
    EventBus,
};
fn context() -> OrderContext {
    let orders = WorkOrders::new(EventBus::new(32));
    let id = orders.begin(Goal::new("Дождаться проверки"), Scope::default());
    let order = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    assert!(order.claim_control());
    order
}
#[tokio::test]
async fn waits_close_on_timeout_cancel_or_receipt_for_the_right_build() {
    let order = context();
    let other = context();
    let hub = WaitHub::default();
    let wait = hub
        .observe(&order, 185, Signal::Build, Duration::from_secs(2))
        .unwrap();
    assert_eq!(hub.pending(), 1);
    assert!(!hub.finish(&other, 185, Signal::Build, true));
    assert!(!hub.finish(&order, 184, Signal::Build, true));
    assert!(!hub.finish(&order, 185, Signal::Created, true));
    assert!(hub.finish(&order, 185, Signal::Build, true));
    assert!(!hub.finish(&order, 185, Signal::Build, false));
    assert_eq!(wait.receive().await, WaitResult::Ready);
    assert_eq!(hub.pending(), 0);
    let late = hub
        .observe(&order, 185, Signal::Build, Duration::from_millis(1))
        .unwrap();
    assert_eq!(late.receive().await, WaitResult::Timeout);
    assert!(!hub.finish(&order, 185, Signal::Build, true));
    let wait = hub
        .observe(&order, 186, Signal::Build, Duration::from_secs(60))
        .unwrap();
    drop(wait);
    assert_eq!(hub.pending(), 0);
    let wait = hub
        .observe(&order, 185, Signal::Build, Duration::from_secs(60))
        .unwrap();
    assert!(hub.finish(&order, 185, Signal::Build, true));
    order.orders.stop_control();
    assert_eq!(wait.receive().await, WaitResult::Stopped);
    assert!(hub
        .observe(&order, 185, Signal::Build, Duration::from_secs(2))
        .is_none());
    assert_eq!(hub.pending(), 0);
}
