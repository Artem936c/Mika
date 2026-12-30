//! Pinned, non-activating desktop widgets. Only the main window can add a
//! widget. A secondary webview can read its own rendering projection, ask to
//! reveal the source, or detach. All native identities come from Tauri.
use crate::app::Ctx;
use mika_core::desktop_widget::{Board, Frame, Placement, Row, Screen, KEYS};
use parking_lot::Mutex;
use std::{
    sync::{Arc, LazyLock},
    time::Instant,
};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const PREFIX: &str = "desk-";
const REFRESH: &str = "mika://desk-refresh";

#[derive(Default)]
pub struct Desktop {
    store: Mutex<Board>,
    updating: tokio::sync::Mutex<()>,
}
fn now() -> u64 {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    START.elapsed().as_millis() as u64
}
fn key(window: &WebviewWindow) -> Option<&str> {
    let k = window.label().strip_prefix(PREFIX)?;
    KEYS.contains(&k).then_some(k)
}
pub(crate) fn monitors(app: &AppHandle) -> Vec<Screen> {
    let primary = app.primary_monitor().ok().flatten();
    let mut list = app.available_monitors().unwrap_or_default();
    list.sort_by_key(|m| {
        !primary
            .as_ref()
            .is_some_and(|p| p.position() == m.position())
    });
    list.into_iter()
        .map(|m| {
            let r = m.work_area();
            Screen {
                x: r.position.x,
                y: r.position.y,
                width: r.size.width,
                height: r.size.height,
                scale: m.scale_factor(),
            }
        })
        .collect()
}
fn signal(app: &AppHandle, key: &str, action: &str, x: i32, y: i32) {
    let _ = app.emit_to(
        "island",
        "mika://desk",
        serde_json::json!({"action":action,"key":key,"x":x,"y":y}),
    );
}

fn present(
    app: &AppHandle,
    monitors: &[Screen],
    entry: &Placement,
    old: Option<&Placement>,
) -> Result<(), ()> {
    let label = format!("{PREFIX}{}", entry.key);
    let target = entry.fit(monitors).ok_or(())?;
    let (w, created) = match app.get_webview_window(&label) {
        Some(existing) => (existing, false),
        None => {
            let child = WebviewWindowBuilder::new(
                app,
                &label,
                WebviewUrl::App("index.html?view=desk".into()),
            )
            .title("Mika")
            .visible(false)
            .focused(false)
            .focusable(false)
            .resizable(false)
            .always_on_top(entry.top)
            .decorations(false)
            .shadow(false)
            .transparent(true)
            .skip_taskbar(true)
            .build()
            .map_err(|_| ())?;
            (child, true)
        }
    };
    // A heartbeat, title change or percentage update does not move, show or
    // focus the native window. Calls to the windowing system are reserved for
    // actual display and placement changes.
    let initial = created || old.is_none() || !w.is_visible().unwrap_or(false);
    if initial || old.is_some_and(|p| p.top != entry.top) {
        w.set_always_on_top(entry.top).map_err(|_| ())?;
    }
    if initial || old.is_some_and(|p| p.through != entry.through) {
        w.set_ignore_cursor_events(entry.through).map_err(|_| ())?;
    }
    let position = tauri::PhysicalPosition::new(target.x, target.y);
    let size = tauri::PhysicalSize::new(target.width, target.height);
    if (initial || old != Some(entry) || target.x != entry.x || target.y != entry.y)
        && w.outer_position().ok() != Some(position)
    {
        w.set_position(position).map_err(|_| ())?;
    }
    if w.outer_size().ok() != Some(size) {
        w.set_size(size).map_err(|_| ())?;
    }
    if initial {
        crate::window::show_without_activation(&w).map_err(|_| ())?;
    }
    if (target.x, target.y) != (entry.x, entry.y) {
        signal(app, &entry.key, "move", target.x, target.y);
    }
    let _ = w.emit_to(&label, REFRESH, ());
    Ok(())
}

#[tauri::command]
pub async fn desk_sync(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    desktop: tauri::State<'_, Desktop>,
    epoch: u64,
    seq: u64,
    rows: Vec<Row>,
) -> Result<(), ()> {
    if window.label() != "island" {
        return Err(());
    }
    let _serial = desktop.updating.lock().await;
    let app = window.app_handle();
    let quiet = ctx.config.lock().voice.on_call;
    let (old, new) = {
        let mut store = desktop.store.lock();
        let old = store.placements();
        if !store.replace(epoch, seq, rows, now(), quiet) {
            return Err(());
        }
        (old, store.placements())
    };
    // Includes orphaned windows if the main webview reloaded.
    for child in app.webview_windows().into_values() {
        let Some(k) = key(&child) else { continue };
        if !new.iter().any(|p| p.key == k) {
            let _ = child.hide();
            let _ = child.destroy();
        }
    }
    if new.is_empty() {
        return Ok(());
    }
    let screens = monitors(app);
    use mika_core::{widget_spec::personal::Profile, workplace::Mode};
    let (pins, profile) = {
        let c = ctx.config.lock();
        let p = if c.voice.on_call {
            Profile::Call
        } else if c.places.primary == Mode::Play {
            Profile::Play
        } else {
            Profile::Work
        };
        (c.personal_widgets.clone(), p)
    };
    let mut result = Ok(());
    for entry in new {
        let prev = old.iter().find(|p| p.key == entry.key);
        if present(
            app,
            pins.screens(&entry.key, profile, &screens),
            &entry,
            prev,
        )
        .is_err()
        {
            if let Some(w) = app.get_webview_window(&format!("{PREFIX}{}", entry.key)) {
                let _ = w.hide();
            }
            result = Err(());
        }
    }
    result
}

#[tauri::command]
pub fn desk_frame(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    desktop: tauri::State<'_, Desktop>,
) -> Option<Frame> {
    let k = key(&window)?;
    let quiet = ctx.config.lock().voice.on_call;
    desktop.store.lock().read(k, now(), quiet)
}

#[tauri::command]
pub async fn desk_gesture(
    window: WebviewWindow,
    desktop: tauri::State<'_, Desktop>,
    action: String,
) -> Result<(), ()> {
    let k = key(&window).ok_or(())?;
    let entry = desktop.store.lock().location(k).cloned().ok_or(())?;
    if action == "move" {
        let p = window.outer_position().map_err(|_| ())?;
        if (p.x, p.y) != (entry.x, entry.y) {
            signal(window.app_handle(), k, "move", p.x, p.y);
        }
        return Ok(());
    }
    if entry.through || !matches!(action.as_str(), "unpin" | "show") {
        return Err(());
    }
    signal(window.app_handle(), k, &action, 0, 0);
    Ok(())
}

/// Discard private text before notifying the webviews of a call change.
/// Wait for a fresh projection after switching back.
pub fn mask(app: &AppHandle) {
    if let Some(desktop) = app.try_state::<Desktop>() {
        desktop.store.lock().mask();
        let _ = app.emit(REFRESH, ());
    }
}
