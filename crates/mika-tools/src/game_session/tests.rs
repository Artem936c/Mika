use super::*;
use crate::testing::env;
fn start(slot: &str, practice: bool) -> Request {
    Request::Start {
        key: PlaythroughKey {
            game: "Bay".into(),
            profile: "Private".into(),
            slot: slot.into(),
            practice,
        },
        scene: SceneRef {
            chapter: 2,
            place: "Wharf".into(),
        },
    }
}
#[tokio::test]
async fn never_restores_a_slot_or_a_spoiler_grant_on_a_switch() {
    let (env, f) = env();
    let db = Db::open_in_memory().unwrap();
    let orders = WorkOrders::new(env.shared.bus.clone());
    let host = Host::default();
    let go = |task, request| {
        host.ask(
            Desk {
                env: &env,
                orders: &orders,
                db: &db,
            },
            task,
            request,
            || Access::Notes,
        )
    };
    let a = go(0, start("I", true)).await.unwrap().task;
    assert!(host.background().is_none());
    let step = go(a, Request::Practice).await.unwrap();
    assert_eq!(step.seen, Some(Cue::Reflection));
    let h = go(
        a,
        Request::Hint {
            depth: Depth::Nudge,
        },
    )
    .await
    .unwrap();
    assert_eq!(h.hint.unwrap().origin, Origin::Practice);
    let next = go(a, Request::Hint { depth: Depth::Next })
        .await
        .unwrap()
        .offer
        .unwrap();
    let slot = go(a, start("II", true)).await.unwrap();
    assert!(slot.seen.is_none() && slot.saved.is_none() && slot.offer.is_none());
    let b = slot.task;
    assert_ne!(a, b);
    assert!(go(b, Request::Confirm { once: next }).await.is_err());
    assert!(go(a, Request::Confirm { once: next }).await.is_err());
    assert!(go(a, Request::End).await.is_err());
    assert!(go(
        b,
        Request::Hint {
            depth: Depth::Nudge
        }
    )
    .await
    .is_err());
    let live = go(b, start("III", false)).await.unwrap().task;
    assert!(go(live, Request::Practice).await.is_err());
    assert!(go(live, Request::Windows).await.is_err());
    assert!(go(live, Request::Verify { ticket: 1 }).await.is_err());
    assert!(f.captures.lock().is_empty());
    let notes = Notes {
        cue: Some(Cue::Map),
        goal: "Where next".into(),
        text: "".into(),
    };
    let saved = go(
        live,
        Request::Save {
            previous: None,
            notes,
        },
    )
    .await
    .unwrap()
    .saved
    .unwrap();
    let h = go(
        live,
        Request::Hint {
            depth: Depth::Nudge,
        },
    )
    .await
    .unwrap()
    .hint
    .unwrap();
    assert_eq!(h.origin, Origin::Note);
    go(live, Request::Forget { stamp: saved.stamp })
        .await
        .unwrap();
    assert!(go(
        live,
        Request::Hint {
            depth: Depth::Nudge
        }
    )
    .await
    .is_err());
    orders.stop_control();
    assert!(go(live, Request::Current).await.is_err());
    assert!(host.background().is_some());
    assert!(f.captures.lock().is_empty());
}
