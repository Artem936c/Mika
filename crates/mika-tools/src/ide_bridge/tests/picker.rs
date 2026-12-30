use super::*;
use mika_core::work_order::{current, WindowId, WindowSource};

fn window() -> WindowSource {
    WindowSource {
        id: WindowId {
            handle: 81,
            pid: 926,
            started: 8782,
        },
        title: "source.rs • demo".into(),
        process: "simple.exe".into(),
        display: [-1920, 0, 1920, 1080],
    }
}

#[tokio::test]
async fn ide_pick_binds_one_selection_to_its_own_window_and_copy() {
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("source.rs");
    fs::write(&file, "first\r\nheld = true;\r\nlast\r\n").unwrap();
    let (orders, reviews) = open(root.path()).await;
    let target = reviews.ide_target(45, 0).unwrap();
    let picker = WindowPicker::default();
    let issue = || {
        let mut secret = window();
        secret.title = "password=abc123".into();
        let mut choices = picker.offer(target.clone(), [secret, window()]).unwrap();
        assert_eq!(choices.len(), 1);
        assert_eq!(choices[0].display[0], -1920);
        choices.remove(0).token
    };
    let capture = |token| {
        picker.capture(&reviews, &orders, 45, 0, token, |source| async move {
            assert_eq!(source, window());
            let order = current().unwrap();
            assert!(order.orders.allow_source(order.stamp, source));
            Ok("held = true;\nlast".into())
        })
    };
    let token = issue();
    let read = capture(token.clone()).await.unwrap();
    assert!(read.disk && !read.limited);
    assert_eq!(read.lines, [2]);
    assert_eq!(read.text, "held = true;\nlast");
    assert!(orders
        .source(target.scope.owner(), window().id.handle)
        .is_none());
    assert!(capture(token).await.is_err());
    let token = issue();
    picker.cancel(45, 0);
    assert!(capture(token).await.is_err());

    let token = issue();
    assert!(picker
        .capture(&reviews, &orders, 45, 1, token, |_| async { panic!() })
        .await
        .is_err());
    let token = issue();
    assert!(picker
        .capture(&reviews, &orders, 45, 0, token, |_| async {
            Ok("password=abc123".into())
        })
        .await
        .is_err());
    let token = issue();
    fs::write(&file, "new disk content\n").unwrap();
    assert!(capture(token).await.is_err());
    reviews.shutdown().await.unwrap();
}

#[tokio::test]
async fn ide_stop_or_cancel_during_range_read_discards_late_text() {
    for emergency in [false, true] {
        let root = tempfile::tempdir().unwrap();
        fs::write(root.path().join("source.rs"), "abc\n").unwrap();
        let (orders, reviews) = open(root.path()).await;
        let target = reviews.ide_target(45, 0).unwrap();
        let picker = WindowPicker::default();
        let token = picker.offer(target, [window()]).unwrap().remove(0).token;
        let (ready, queued) = tokio::sync::oneshot::channel();
        let result = picker.capture(&reviews, &orders, 45, 0, token, |_| async move {
            ready.send(()).unwrap();
            tokio::time::sleep(Duration::from_secs(8)).await;
            Ok("late".into())
        });
        let stop = async {
            queued.await.unwrap();
            if emergency {
                assert!(orders.stop_control() > 0);
            } else {
                picker.cancel(45, 0);
            }
        };
        let (answer, ()) =
            tokio::time::timeout(Duration::from_secs(2), async { tokio::join!(result, stop) })
                .await
                .unwrap();
        assert!(answer.is_err());
        if !emergency {
            assert!(reviews.is_open(45));
        }
        reviews.shutdown().await.unwrap();
    }
}
