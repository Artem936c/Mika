//! Device access for the local microphone lesson. Only meter readings reach
//! the UI. No recording file, recognition engine or network request is used.
use crate::app::Ctx;
use mika_core::coaching::{
    level_percent, Change, Inputs, Intent, Port, Preference, PreferenceSource, Progress, View,
};
use mika_core::tools::ToolError;
use std::sync::{Arc, OnceLock, Weak};
use std::time::{Duration, Instant};
use tauri::{Emitter, WebviewWindow};
use tokio_util::sync::CancellationToken;

#[derive(Default)]
pub struct Host(OnceLock<Weak<Ctx>>);

fn changed() -> ToolError {
    ToolError::Failed(
        "Устройство изменилось или недоступно. Открой настройку микрофона заново.".into(),
    )
}

impl Host {
    fn get(&self) -> Result<Arc<Ctx>, ToolError> {
        self.0
            .get()
            .and_then(Weak::upgrade)
            .ok_or(ToolError::Cancelled)
    }
    pub fn silent(&self) -> bool {
        self.get()
            .map(|ctx| {
                ctx.config
                    .try_lock()
                    .is_none_or(|c| c.tuning().volume == Some(0))
                    || ctx.session.orders.requesting_quiet()
            })
            .unwrap_or(true)
    }
}

#[async_trait::async_trait]
impl Port for Host {
    async fn read(&self) -> Result<Inputs, ToolError> {
        let ctx = self.get()?;
        let mic = ctx.system_mic.clone();
        let configured = ctx.config.lock().voice.input_device.clone();
        let (devices, selected) = tokio::task::spawn_blocking(move || mic.inputs())
            .await
            .map_err(|_| changed())?;
        let c = ctx.config.lock();
        if c.voice.input_device != configured {
            return Err(changed());
        }
        Ok(Inputs {
            devices,
            selected,
            configured,
            allowed: c.privacy.microphone_enabled,
            quiet: c.voice.on_call,
            home: c.voice.home_input.clone(),
        })
    }
    fn apply(
        &self,
        change: Change,
        expected: &Inputs,
        stop: &CancellationToken,
    ) -> Result<(), ToolError> {
        let ctx = self.get()?;
        if matches!(change, Change::EndInbox) {
            ctx.inbox.stop();
            return Ok(());
        }
        if matches!(change, Change::Inbox) {
            if stop.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            return crate::inbox::offer(&ctx).map_err(|_| changed());
        }
        if matches!(change, Change::Load) {
            if stop.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            return crate::load::offer(&ctx).map_err(|_| changed());
        }
        if matches!(change, Change::Player) {
            if stop.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            return crate::player::offer(&ctx).map_err(|_| changed());
        }
        if matches!(change, Change::Workday) {
            if stop.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            return crate::places::workday(&ctx).map_err(|_| changed());
        }
        let profile = matches!(change, Change::Profile(_) | Change::Quiet(_));
        let (input, quiet) = {
            let mut c = ctx.config.lock();
            if c.voice.input_device != expected.configured
                || c.privacy.microphone_enabled != expected.allowed
                || c.voice.home_input != expected.home
                || c.voice.on_call != expected.quiet
                || stop.is_cancelled()
            {
                return Err(changed());
            }
            let mut next = c.clone();
            let input = match change {
                Change::Workday
                | Change::Player
                | Change::Load
                | Change::Inbox
                | Change::EndInbox => unreachable!(),
                Change::Profile(mode) => {
                    if next.voice.on_call {
                        return Err(changed());
                    }
                    next.places.primary = mode;
                    false
                }
                Change::Quiet(value) => {
                    next.voice.on_call = value;
                    false
                }
                Change::Remember(value) => {
                    next.voice.home_input = value;
                    false
                }
                Change::Select(name) => {
                    if expected.identity(&name).is_none() {
                        return Err(changed());
                    }
                    next.voice.input_device = name;
                    true
                }
            };
            if stop.is_cancelled() {
                return Err(ToolError::Cancelled);
            }
            // Same atomic save path as settings. Don't change the running
            // microphone after a failed write or clobber another preference.
            let result = next
                .save(&mika_core::paths::config_path())
                .map_err(|e| e.to_string());
            crate::app::note_save(&next, &result);
            result.map_err(|_| ToolError::Failed("Не удалось сохранить настройку Мики.".into()))?;
            *c = next;
            if input {
                ctx.set_input_device(&c.voice.input_device)
            }
            (input, c.voice.on_call)
        };
        if profile {
            crate::places::update(&ctx, quiet != expected.quiet);
            return Ok(());
        }
        if input {
            ctx.restart_wake();
        }
        if let Some(app) = ctx.app.get() {
            crate::bridge::settings_changed_by_talk(app, "mic_coach");
        }
        Ok(())
    }

    async fn measure(
        &self,
        device: &str,
        identity: &str,
        progress: Progress,
        stop: CancellationToken,
    ) -> Result<Vec<f32>, ToolError> {
        let ctx = self.get()?;
        let name = device.to_owned();
        let id = identity.to_owned();
        tokio::task::spawn_blocking(move || {
            let selected = ctx.config.lock().voice.input_device.clone();
            let valid = || {
                if stop.is_cancelled() || ctx.is_recording() {
                    return false;
                }
                let c = ctx.config.lock();
                c.auto_listen() && c.voice.input_device == selected
            };
            if !valid() {
                return Err(ToolError::Cancelled);
            }
            let (tx, rx) = std::sync::mpsc::channel();
            let (_stream, rate) = ctx
                .system_mic
                .open_exact(&name, &id, tx)
                .map_err(|_| changed())?;
            let length = usize::try_from(rate / 20).unwrap_or(0).clamp(1, 96_000);
            let mut samples = Vec::with_capacity(length);
            let mut levels = Vec::with_capacity(40);
            let end = Instant::now() + Duration::from_millis(2350);
            while Instant::now() < end && levels.len() < 40 {
                if !valid() {
                    return Err(ToolError::Cancelled);
                }
                let chunk = match rx.recv_timeout(Duration::from_millis(40)) {
                    Ok(v) => v,
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(_) => return Err(changed()),
                };
                for sample in chunk {
                    samples.push(sample);
                    if samples.len() == length {
                        if !valid() {
                            return Err(ToolError::Cancelled);
                        }
                        let level = mika_audio::mic::rms(&samples);
                        progress(level_percent(level));
                        levels.push(level);
                        samples.clear();
                        if levels.len() == 40 {
                            break;
                        }
                    }
                }
            }
            if !valid() {
                return Err(ToolError::Cancelled);
            }
            Ok(levels)
        })
        .await
        .map_err(|_| changed())?
    }
}

pub fn watch(ctx: &Arc<Ctx>) {
    let _ = ctx.coach.0.set(Arc::downgrade(ctx));
    let Some(app) = ctx.app.get().cloned() else {
        return;
    };
    let book = ctx.session.orders.lesson.clone();
    tauri::async_runtime::spawn(async move {
        let mut shown = false;
        let mut pointing = None;
        loop {
            if book.view().is_none() {
                book.changed().await;
            } else {
                tokio::select! {
                    _=book.changed()=>{},
                    _=tokio::time::sleep(Duration::from_secs(1))=>{
                        if book.view().is_some(){continue}
                    }
                }
            }
            let view = book.view();
            let now = view
                .as_ref()
                .filter(|v| v.action == mika_core::coaching::Action::Point)
                .map(|v| v.revision);
            if pointing != now {
                if let Some(previous) = pointing.take() {
                    crate::body::target(&app, "lesson", previous, None);
                }
                pointing = now;
            }
            let visible = view.is_some();
            let _ = app.emit_to(
                "island",
                crate::tray::UI_CHANNEL,
                serde_json::json!({"action":"mic_lesson","available":visible && !shown}),
            );
            shown = visible;
        }
    });
}

type State<'a> = tauri::State<'a, Arc<Ctx>>;

#[tauri::command]
pub fn mic_lesson(window: WebviewWindow, ctx: State<'_>) -> Option<View> {
    if window.label() != "island" {
        return None;
    }
    ctx.session.orders.lesson.view()
}

#[tauri::command]
pub async fn mic_action(
    window: WebviewWindow,
    ctx: State<'_>,
    revision: u64,
    action: String,
    name: Option<String>,
) -> Result<bool, String> {
    if window.label() != "island" {
        return Ok(false);
    }
    let lesson = &ctx.session.orders.lesson;
    if lesson.view().is_none_or(|v| v.revision != revision) {
        return Ok(false);
    }
    match action.as_str() {
        "close" => Ok(lesson.dismiss(revision)),
        "choose"
            if ctx.session.confirms.pending().is_none()
                && ctx.session.orders.active().is_empty() =>
        {
            let device = name.ok_or_else(|| changed().to_string())?;
            lesson
                .choose(revision, &device, &*ctx.coach)
                .await
                .map_err(|e| e.to_string())?;
            Ok(true)
        }
        "next" => Ok(ctx
            .session
            .coach_button(Intent::TakeOver, "Дальше сама", revision)),
        "retry" => Ok(ctx
            .session
            .coach_button(Intent::Check, "Проверь микрофон", revision)),
        "refresh" => {
            Ok(ctx
                .session
                .coach_button(Intent::Explain, "Покажи, где USB Audio", revision))
        }
        _ => Ok(false),
    }
}

#[derive(serde::Serialize)]
pub struct Profile {
    quiet: bool,
    home: Option<Preference>,
}

#[tauri::command]
pub fn mic_profile(window: WebviewWindow, ctx: State<'_>) -> Option<Profile> {
    if window.label() != "island" {
        return None;
    }
    let c = ctx.config.lock();
    Some(Profile {
        quiet: c.voice.on_call,
        home: c.voice.home_input.clone(),
    })
}

fn profile_inputs(ctx: &Ctx) -> Inputs {
    let c = ctx.config.lock();
    Inputs {
        devices: Vec::new(),
        selected: String::new(),
        configured: c.voice.input_device.clone(),
        allowed: c.privacy.microphone_enabled,
        quiet: c.voice.on_call,
        home: c.voice.home_input.clone(),
    }
}

pub fn call_profile(ctx: &Ctx, on: bool) -> Result<(), ToolError> {
    let obs = profile_inputs(ctx);
    if obs.quiet == on {
        return Err(changed());
    }
    ctx.coach
        .apply(Change::Quiet(on), &obs, &ctx.session.stop_token())
}

#[tauri::command]
pub async fn mic_preference(
    window: WebviewWindow,
    ctx: State<'_>,
    action: String,
    name: Option<String>,
) -> Result<bool, String> {
    if window.label() != "island"
        || (action != "quiet"
            && (ctx.session.confirms.pending().is_some()
                || ctx
                    .session
                    .orders
                    .active()
                    .iter()
                    .any(|o| action != "resume" || !ctx.music.owns(o.task_id))))
    {
        return Ok(false);
    }
    let lesson = &ctx.session.orders.lesson;
    let revision = lesson.revision();
    let intent = match action.as_str() {
        "explain" => Some((Intent::Explain, "Объясни, как настроить микрофон")),
        "home" => Some((Intent::Home, "Выбери домашний микрофон")),
        _ => None,
    };
    if let Some((intent, text)) = intent {
        return Ok(ctx.session.coach_button(intent, text, revision));
    }
    let stop = ctx.session.stop_token();
    // Never wait for an audio driver when muting for a call.
    let obs = if matches!(action.as_str(), "quiet" | "resume") {
        profile_inputs(&ctx)
    } else {
        ctx.coach.read().await.map_err(|e| e.to_string())?
    };
    let change = match action.as_str() {
        "quiet" => Change::Quiet(true),
        "resume" => Change::Quiet(false),
        "forget" if name.as_deref() == obs.home.as_ref().map(|p| p.name.as_str()) => {
            Change::Remember(None)
        }
        "remember"
            if name.as_deref() == Some(&obs.selected) && obs.identity(&obs.selected).is_some() =>
        {
            Change::Remember(Some(Preference {
                name: obs.selected.clone(),
                source: PreferenceSource::Settings,
            }))
        }
        _ => return Ok(false),
    };
    ctx.coach
        .apply(change, &obs, &stop)
        .map_err(|e| e.to_string())?;
    lesson.dismiss(revision);
    Ok(true)
}
