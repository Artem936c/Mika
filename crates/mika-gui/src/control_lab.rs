//! A local-only exercise window. Its native handle is obtained from Tauri,
//! never from the webview. Every effect stays in the sample list.
use crate::{app::Ctx, strings::tr};
use mika_core::control::Admission;
use mika_core::control_lab::{Report, Run};
use parking_lot::Mutex;
use std::{sync::Arc, time::Instant};
use tauri::{Manager, WebviewWindow, WindowEvent};

const LABEL: &str = "control-lab";

#[derive(Clone, Default)]
pub struct Lab(Arc<Mutex<Option<Run>>>);

#[derive(serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Start,
    Read,
    Cancel,
    Resume,
}

#[tauri::command]
pub async fn open_control_lab(
    window: WebviewWindow,
    lab: tauri::State<'_, Lab>,
) -> Result<(), String> {
    if window.label() != "island" {
        return Err(tr("lab.unavailable"));
    }
    let app = window.app_handle();
    if let Some(existing) = app.get_webview_window(LABEL) {
        let _ = existing.unminimize();
        return existing.set_focus().map_err(|_| tr("lab.unavailable"));
    }
    let exercise = tauri::WebviewWindowBuilder::new(
        app,
        LABEL,
        tauri::WebviewUrl::App("index.html?view=control-lab".into()),
    )
    .title(tr("lab.title"))
    .inner_size(860., 590.)
    .min_inner_size(560., 480.)
    .center()
    .build()
    .map_err(|_| tr("lab.unavailable"))?;
    let state = lab.inner().clone();
    exercise.on_window_event(move |event| {
        if let WindowEvent::Destroyed = event {
            // Drop cancels only the exercise, including a paused revision.
            state.0.lock().take();
        }
    });
    Ok(())
}

#[tauri::command]
pub fn control_lab(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    lab: tauri::State<'_, Lab>,
    action: Action,
    key: u64,
    shared: bool,
) -> Result<Report, String> {
    if window.label() != LABEL {
        return Err(tr("lab.unavailable"));
    }
    let source = || {
        let hwnd = window.hwnd().map_err(|_| tr("lab.unavailable"))?.0 as u64;
        mika_tools::observation::probe(&*ctx.tool_env().windows, hwnd)
            .ok_or_else(|| tr("lab.unavailable"))
    };
    let mut slot = lab.0.lock();
    let now = Instant::now();
    if matches!(action, Action::Start) {
        if slot.as_ref().is_some_and(Run::active) {
            return Err(tr("lab.busy"));
        }
        let item =
            Run::begin(ctx.session.orders.clone(), source()?, shared, now).map_err(|err| {
                tr(if err == Admission::Focus {
                    "lab.busy"
                } else {
                    "lab.unavailable"
                })
            })?;
        return Ok(slot.insert(item).report());
    }
    let current = slot
        .as_mut()
        .filter(|run| run.key() == key)
        .ok_or_else(|| tr("lab.unavailable"))?;
    match action {
        Action::Cancel => current.cancel(),
        Action::Resume => {
            if !current.resume(&source()?, now) {
                return Err(tr("lab.changed"));
            }
        }
        _ => {}
    }
    Ok(current.advance(now))
}
