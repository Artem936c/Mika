use super::*;
use crate::{direct::Direct, sys::WindowInfo, testing};

#[tokio::test]
async fn ide_unfamiliar_editor_observes_only_a_chosen_selection_without_focus_or_writes() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("source.rs");
    let original = "first\nheld = true;\nlast\n";
    fs::write(&path, original).unwrap();
    let (orders, reviews) = open(root.path()).await;
    let (env, fake) = testing::env();
    let window = WindowInfo {
        id: 7,
        title: "source.rs • demo".into(),
        process: "notepad.exe".into(),
    };
    *fake.foreground.lock() = Some(window.clone());
    fake.windows.lock().push(window);
    fake.window_bounds.lock().insert(7, testing::FAKE_RECT);
    *fake.clipboard.lock() = "private".into();
    let direct = Direct::new(&env).with_orders(orders.clone());
    let picker = WindowPicker::default();
    let grab = |token| picker.inspect(&reviews, &orders, &direct, 45, 0, token);

    let pick = || picker.list(&reviews, &env, 45, 0).unwrap().remove(0).token;
    *fake.selected_range.lock() = Some((81, "held = true;".into()));
    let key = pick();
    let read = grab(key.clone()).await.unwrap();
    assert_eq!(read.lines, [2]);
    assert_eq!(read.text, "held = true;");
    assert!(grab(key).await.is_err());

    *fake.selected_range.lock() = Some((82, "changed inside editor".into()));
    let changed = grab(pick()).await.unwrap();
    assert!(changed.lines.is_empty());
    let key = pick();
    fake.foreground.lock().as_mut().unwrap().title = "another tab".into();
    assert!(grab(key).await.is_err());
    fake.foreground.lock().as_mut().unwrap().title = "source.rs • demo".into();

    *fake.focused_password.lock() = true;
    assert!(grab(pick()).await.is_err());
    *fake.focused_password.lock() = false;
    *fake.password_unknown.lock() = true;
    assert!(grab(pick()).await.is_err());
    *fake.password_unknown.lock() = false;
    let old = pick();
    fake.identities.lock().insert(
        7,
        mika_core::work_order::WindowId {
            handle: 7,
            pid: 120,
            started: 46,
        },
    );
    assert!(grab(old).await.is_err());
    *fake.selected_range.lock() = Some((83, "password=abc123".into()));
    assert!(grab(pick()).await.is_err());
    let key = pick();
    orders.stop_control();
    assert!(grab(key).await.is_err());
    assert!(fake.chords.lock().is_empty());
    assert!(fake.focused.lock().is_empty());
    assert_eq!(*fake.clipboard.lock(), "private");
    assert_eq!(fs::read_to_string(path).unwrap(), original);
    reviews.shutdown().await.unwrap();
}
