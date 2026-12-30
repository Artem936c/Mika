//! Coordinate-only guidance. The avatar gets a direction, never an input grant.
use crate::{app::Ctx, bridge::EVENT_CHANNEL, window::AVATAR_LABEL};
use mika_core::{coaching::Action, events::display_frame, target_grid::Area};
use std::sync::Arc;
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};

fn bounds(w: &WebviewWindow) -> Option<Area> {
    if !w.is_visible().ok()? || w.is_minimized().ok()? {
        return None;
    }
    let pos = w.inner_position().ok()?;
    let size = w.inner_size().ok()?;
    Some(Area {
        x: pos.x,
        y: pos.y,
        w: size.width.try_into().ok()?,
        h: size.height.try_into().ok()?,
    })
}

pub fn target(app: &AppHandle, source: &'static str, revision: u64, at: Option<(i32, i32)>) {
    let Some(w) = app.get_webview_window(AVATAR_LABEL) else {
        return;
    };
    let relative = at.and_then(|p| bounds(&w)?.relative(p));
    let packet = serde_json::json!({
        "type":"body_target", "source":source, "revision":revision, "relative":relative
    });
    let _ = app.emit_to(AVATAR_LABEL, EVENT_CHANNEL, display_frame(packet));
}

pub fn reset(app: &AppHandle) {
    let _ = app.emit(
        EVENT_CHANNEL,
        display_frame(serde_json::json!({"type":"motion_reset"})),
    );
}

/// Only an active lesson's highlighted control in the island can attract
/// attention. It cannot pick a microphone, move a cursor or open a device.
#[tauri::command]
pub fn mic_hint(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    revision: u64,
    position: Option<[f64; 2]>,
) -> bool {
    if window.label() != "island" {
        return false;
    }
    let lesson = &ctx.session.orders.lesson;
    let at = position.and_then(|p| bounds(&window)?.local_point(p));
    if position.is_some() && at.is_none() {
        return false;
    }
    if lesson
        .view()
        .is_none_or(|v| v.revision != revision || v.action != Action::Point)
    {
        return false;
    }
    target(window.app_handle(), "lesson", revision, at);
    true
}
