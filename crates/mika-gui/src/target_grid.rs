//! Geometry-only guides. Mouse input passes through except during an explicit
//! field selection, limited to the visible portion of its source window.
use crate::app::Ctx;
use mika_core::target_grid::{Area, Frame, Mode};
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, WebviewWindow};

const LABEL: &str = "guide";
const EVENT: &str = "mika://grid";

#[tauri::command]
pub fn target_grid_frame(window: WebviewWindow, ctx: tauri::State<'_, Arc<Ctx>>) -> Option<Frame> {
    if window.label() != LABEL {
        return None;
    }
    ctx.session
        .orders
        .targets
        .current()
        .map(|g| g.frame.clone())
}

fn viewport(f: &Frame) -> Area {
    if f.mode == Mode::Fragment {
        f.tags.first().map(|t| t.area).unwrap_or(Area {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
        })
    } else {
        f.display.bounds
    }
}

pub(crate) fn matches_monitor(window: &WebviewWindow, f: &Frame) -> bool {
    let r = viewport(f);
    window.is_visible().unwrap_or(false)
        && window
            .inner_position()
            .is_ok_and(|p| p.x == r.x && p.y == r.y)
        && window
            .inner_size()
            .is_ok_and(|s| s.width == r.w as u32 && s.height == r.h as u32)
}

#[tauri::command]
pub fn target_grid_painted(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    generation: u64,
) -> bool {
    if window.label() != LABEL {
        return false;
    }
    let book = &ctx.session.orders.targets;
    let Some(g) = book.current() else {
        return false;
    };
    if g.frame.generation != generation
        || !matches_monitor(&window, &g.frame)
        || !book.painted(generation)
    {
        return false;
    }
    if window
        .set_ignore_cursor_events(g.frame.mode != Mode::Fragment)
        .is_err()
    {
        book.dismiss(generation);
        return false;
    }
    crate::body::target(
        window.app_handle(),
        "grid",
        generation,
        g.frame.point.map(|p| (p.x, p.y)),
    );
    true
}

fn show(app: &tauri::AppHandle, f: &Frame) -> tauri::Result<()> {
    let window = if let Some(w) = app.get_webview_window(LABEL) {
        w
    } else {
        tauri::WebviewWindowBuilder::new(
            app,
            LABEL,
            tauri::WebviewUrl::App("index.html?view=target&grid=1".into()),
        )
        .title("Mika · Guide")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .resizable(false)
        .focused(false)
        .focusable(false)
        .visible(false)
        .build()?
    };
    window.set_ignore_cursor_events(true)?;
    if !matches_monitor(&window, f) {
        let r = viewport(f);
        window.hide()?;
        window.set_position(tauri::PhysicalPosition::new(r.x, r.y))?;
        window.set_size(tauri::PhysicalSize::new(r.w as u32, r.h as u32))?;
        window.set_position(tauri::PhysicalPosition::new(r.x, r.y))?;
        crate::window::show_without_activation(&window)?;
    }
    app.emit_to(LABEL, EVENT, f.generation)
}

pub fn watch(ctx: &Arc<Ctx>) {
    let Some(app) = ctx.app.get().cloned() else {
        return;
    };
    let windows = ctx.tool_env().windows.clone();
    let book = ctx.session.orders.targets.clone();
    tauri::async_runtime::spawn(async move {
        let mut last = None;
        loop {
            let Some(guide) = book.current() else {
                if let Some(previous) = last.take() {
                    crate::body::target(&app, "grid", previous, None);
                    if let Some(w) = app.get_webview_window(LABEL) {
                        let _ = w.hide();
                    }
                    let _ = app.emit_to(LABEL, EVENT, 0u64);
                }
                book.changed().await;
                continue;
            };
            let rev = guide.frame.generation;
            if last != Some(rev) {
                last = Some(rev);
                if let Err(e) = show(&app, &guide.frame) {
                    log::warn!(target:"app","guide could not be shown: {e}");
                    book.dismiss(rev);
                    continue;
                }
            }
            tokio::select! {
                _=book.changed()=>continue,
                _=tokio::time::sleep(Duration::from_millis(220))=>{}
            }
            let native = windows.clone();
            let present = app
                .get_webview_window(LABEL)
                .is_some_and(|w| matches_monitor(&w, &guide.frame));
            if !present
                || !tokio::task::spawn_blocking(move || {
                    mika_tools::target_grid::unchanged(&*native, &guide)
                })
                .await
                .unwrap_or(false)
            {
                book.dismiss(rev);
            }
        }
    });
}
