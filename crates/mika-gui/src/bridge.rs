//! Event bridge from the core bus to the Svelte UI, and UI commands.

use std::sync::Arc;

use mika_core::{AssistantState, EventBus, StateHandle};
use parking_lot::Mutex;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::broadcast::error::RecvError;

use crate::window::IslandRect;

pub const EVENT_CHANNEL: &str = "mika://event";

/// How often a failing emit is written to the journal, in failures in a row.
const EMIT_NOTE_EVERY: u64 = 500;

/// Forwards every bus event to the UI as JSON.
pub fn spawn_bridge(app: AppHandle, bus: EventBus) {
    let mut rx = bus.subscribe();
    tauri::async_runtime::spawn(async move {
        // Events come with every piece of a reply: a window that takes none
        // is told at the first failure and then once in a while.
        let mut failed: u64 = 0;
        loop {
            match rx.recv().await {
                Ok(mut event) => {
                    use mika_core::Event;
                    use tauri::Manager;
                    let on_call = || {
                        app.state::<Arc<crate::app::Ctx>>()
                            .config
                            .lock()
                            .voice
                            .on_call
                    };
                    match &mut event {
                        Event::OrderUpdated { order } if on_call() => order.title.clear(),
                        Event::TaskUpdated { task } if on_call() => {
                            task.title.clear();
                            task.steps.clear()
                        }
                        Event::BgJobUpdated { job } if on_call() => job.redact_for_call(),
                        Event::ToolFinished {
                            data: Some(card),
                            output,
                            ..
                        } if card["kind"] == "bg_job" && on_call() => {
                            if let Ok(mut job) = serde_json::from_value::<mika_core::bgjobs::JobView>(
                                card["job"].clone(),
                            ) {
                                job.redact_for_call();
                                *card = serde_json::json!({"kind":"bg_job","job":job});
                            } else {
                                *card = serde_json::Value::Null;
                            }
                            output.clear();
                        }
                        _ => (),
                    }
                    match app.emit(EVENT_CHANNEL, mika_core::events::display_frame(&event)) {
                        Ok(()) => failed = 0,
                        Err(e) => {
                            if failed.is_multiple_of(EMIT_NOTE_EVERY) {
                                log::warn!(
                                "the window does not take events, the chat may show nothing: failed_in_a_row={failed} error={e}"
                            );
                            }
                            failed += 1;
                        }
                    }
                }
                Err(RecvError::Lagged(n)) => {
                    crate::body::reset(&app);
                    let _ = app.emit(
                        crate::tray::UI_CHANNEL,
                        serde_json::json!({"action":"jobs_refresh"}),
                    );
                    log::warn!("the window fell behind, the chat lost something: lost_events={n}")
                }
                Err(RecvError::Closed) => break,
            }
        }
    });
}

#[tauri::command]
pub fn get_state(state: tauri::State<'_, StateHandle>) -> AssistantState {
    state.get()
}

#[tauri::command]
pub fn debug_set_state(state: tauri::State<'_, StateHandle>, next: AssistantState) -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    state.set(next)
}

#[tauri::command]
pub fn set_island_rect(rect: tauri::State<'_, Arc<Mutex<IslandRect>>>, value: IslandRect) {
    *rect.lock() = value;
}

// ---- chat ----

type CtxState<'a> = tauri::State<'a, Arc<crate::app::Ctx>>;

/// Recover live indicators after the webview reloads. Grants never leave Rust.
#[tauri::command]
pub fn active_orders(ctx: CtxState<'_>) -> Vec<mika_core::work_order::OrderView> {
    let mut list = ctx.session.orders.active();
    if ctx.config.lock().voice.on_call {
        for order in &mut list {
            order.title.clear();
        }
    }
    list
}

#[derive(serde::Serialize)]
pub struct Snapshot {
    seq: u64,
    orders: Vec<mika_core::work_order::OrderView>,
}
#[tauri::command]
pub fn order_snapshot(window: tauri::WebviewWindow, ctx: CtxState<'_>) -> Option<Snapshot> {
    if window.label() != "island" || ctx.config.lock().voice.on_call {
        return None;
    }
    let (seq, orders) = ctx.session.orders.active_snapshot();
    (!ctx.config.lock().voice.on_call).then_some(Snapshot { seq, orders })
}

/// Accept only the task and its revision. Probe the real target on this PC.
#[tauri::command]
pub fn order_action(ctx: CtxState<'_>, task_id: u64, epoch: u64, action: String) -> bool {
    use mika_core::work_order::{Stamp, TaskId};
    let stamp = Stamp {
        task_id: TaskId(task_id),
        epoch,
    };
    match action.as_str() {
        "pause" => ctx.session.orders.pause_order(stamp),
        "resume" => ctx.session.resume_order(stamp),
        "cancel" => ctx.session.orders.cancel_from_card(stamp),
        _ => false,
    }
}

/// Answers an open question or starts a reply in the background.
/// The files attached in the chat go with it (decision 0053).
#[tauri::command]
pub fn send_message(app: AppHandle, ctx: CtxState<'_>, text: String) -> bool {
    if ctx.session.confirms.pending().is_none() {
        ctx.end_voice_dialog();
    }
    let ctx = ctx.inner().clone();
    if ctx.attachments.is_empty()
        && crate::task_routes::prompt(&ctx, &text, crate::task_routes::capture(&ctx))
    {
        return true;
    }
    // Session::submit spawns on tokio; run it inside the Tauri runtime.
    tauri::async_runtime::spawn(async move {
        if let Some(view) = crate::attachments::send_with_files(&ctx, &text) {
            crate::attachments::changed(&app, &view);
        }
    });
    false
}

/// A click on the avatar: the emotion core shows the reaction for a few seconds.
#[tauri::command]
pub fn poke_avatar(
    ctx: CtxState<'_>,
    part: Option<mika_core::emotion::TouchPart>,
) -> mika_core::emotion::Emotion {
    static POKES: std::sync::OnceLock<parking_lot::Mutex<mika_core::emotion::Pokes>> =
        std::sync::OnceLock::new();
    // Read on its own: the settings lock is not held under the other one.
    let persona = ctx.config.lock().assistant.persona;
    let emotion =
        POKES
            .get_or_init(Default::default)
            .lock()
            .poke(std::time::Instant::now(), part, persona);
    ctx.bus.publish(mika_core::Event::EmotionCue { emotion });
    // The page moves her body to the face she makes (decision 0055).
    emotion
}

/// The Stop button: a full stop, then the pause until she is addressed
/// (decision 0045). `pause: false` (a new chat) stops without the pause.
#[tauri::command]
pub fn stop(ctx: CtxState<'_>, pause: Option<bool>) {
    ctx.full_stop(pause.unwrap_or(true));
}

/// Whether she is in the pause after a full stop: the island shows it.
#[tauri::command]
pub fn get_paused(ctx: CtxState<'_>) -> bool {
    ctx.session.pause().is_on()
}

/// Whether she sleeps (decision 0050): the island says so.
#[tauri::command]
pub fn get_sleeping(ctx: CtxState<'_>) -> bool {
    ctx.session.pause().is_sleeping()
}

#[derive(serde::Serialize)]
pub struct HistoryItem {
    role: &'static str,
    text: String,
    /// Files attached to a user message (decision 0053).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    attachments: Vec<mika_core::attach::AttachmentCard>,
}

#[tauri::command]
pub fn get_history(ctx: CtxState<'_>) -> Vec<HistoryItem> {
    use mika_core::llm::Role;
    ctx.session
        .agent
        .history()
        .into_iter()
        .filter(|m| !m.content.trim().is_empty() || !m.attachments.is_empty())
        .filter_map(|m| match m.role {
            Role::User => Some(HistoryItem {
                role: "user",
                attachments: mika_core::attach::cards(&m.attachments),
                text: m.content,
            }),
            Role::Assistant => Some(HistoryItem {
                role: "assistant",
                text: m.content,
                attachments: Vec::new(),
            }),
            _ => None,
        })
        .collect()
}

/// Starts a new conversation; kept for older callers, the chat calls
/// `new_conversation` (decision 0052). The old one stays in the list.
#[tauri::command]
pub async fn clear_history(ctx: tauri::State<'_, Arc<crate::app::Ctx>>) -> Result<(), String> {
    ctx.new_conversation(true).await
}

// ---- confirmations and permissions ----

#[tauri::command]
pub fn answer_confirm(
    ctx: CtxState<'_>,
    id: u64,
    answer: mika_core::confirm::Answer,
) -> Result<(), String> {
    ctx.session
        .confirms
        .answer(id, answer, mika_core::confirm::DecidedBy::Button)
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn get_pending_confirm(ctx: CtxState<'_>) -> Option<mika_core::confirm::PendingView> {
    ctx.session.confirms.pending()
}

#[tauri::command]
pub fn list_rules(ctx: CtxState<'_>) -> Result<Vec<mika_core::policy::Rule>, String> {
    ctx.rules.list().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn remove_rule(ctx: CtxState<'_>, id: i64) -> Result<bool, String> {
    ctx.rules.remove(id).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn recent_audit(ctx: CtxState<'_>, limit: usize) -> Vec<mika_core::policy::AuditEntry> {
    ctx.audit.recent(limit.min(200))
}

// ---- settings ----

#[derive(serde::Serialize)]
pub struct LlmSettingsView {
    kind: mika_core::config::ProviderKind,
    base_url: String,
    default_base_url: &'static str,
    model: String,
    has_key: bool,
    reasoning_effort: Option<String>,
}

#[tauri::command]
pub fn get_llm_settings(ctx: CtxState<'_>) -> LlmSettingsView {
    let llm = ctx.config.lock().llm.clone();
    let has_key = matches!(ctx.secrets.get(&llm.kind.secret_key()), Ok(Some(_)));
    LlmSettingsView {
        reasoning_effort: llm.active_reasoning().map(|s| s.effort.clone()),
        kind: llm.kind,
        default_base_url: llm.kind.default_base_url(),
        base_url: llm.base_url,
        model: llm.model,
        has_key,
    }
}

/// `api_key`: `None` keeps the stored key, an empty string deletes it.
#[tauri::command]
pub fn save_llm_settings(
    ctx: CtxState<'_>,
    kind: mika_core::config::ProviderKind,
    base_url: String,
    model: String,
    api_key: Option<String>,
    reasoning_effort: Option<String>,
) -> Result<(), String> {
    let reasoning = crate::catalog::selected_effort(
        &ctx.config.lock().llm,
        kind,
        &base_url,
        &model,
        reasoning_effort,
    )?;
    if let Some(key) = api_key {
        ctx.secrets
            .set(
                &kind.secret_key(),
                &mika_core::secrets::Secret::new(key.trim()),
            )
            .map_err(|e| e.to_string())?;
    }
    let changed = {
        let cfg = ctx.config.lock();
        cfg.llm.kind != kind
            || cfg.llm.base_url.trim_end_matches('/') != base_url.trim().trim_end_matches('/')
    };
    if changed {
        ctx.disclosure().forget_trust()?;
    }
    {
        let mut cfg = ctx.config.lock();
        cfg.llm.kind = kind;
        cfg.llm.base_url = base_url.trim().to_string();
        cfg.llm.model = model.trim().to_string();
        cfg.llm.reasoning = reasoning;
    }
    ctx.save_config()?;
    ctx.reload_provider();
    Ok(())
}

#[tauri::command]
pub fn inbox_sources(ctx: CtxState<'_>) -> Vec<mika_core::widget_access::GrantView> {
    ctx.session.orders.widget_views()
}

/// IPC may close an existing source. Grants cannot be opened from a string,
/// notification, template, rule, or model-supplied command.
#[tauri::command]
pub fn revoke_inbox_source(ctx: CtxState<'_>, task_id: u64, serial: u64) {
    ctx.session
        .orders
        .revoke_widget_view(mika_core::work_order::TaskId(task_id), serial);
    ctx.inbox.changed(&ctx);
}

#[tauri::command]
pub fn cloud_status(ctx: CtxState<'_>) -> mika_core::disclosure::CloudView {
    ctx.disclosure().status()
}

/// The owner selects the mode in the main webview. An ordinary answer, a
/// remote message or a settings tool cannot opt in to automatic actions.
#[tauri::command]
pub fn set_confirmation_mode(
    window: tauri::WebviewWindow,
    ctx: CtxState<'_>,
    mode: mika_core::confirm::ConfirmationMode,
    acknowledged: bool,
) -> Result<mika_core::disclosure::CloudView, String> {
    use mika_core::confirm::ConfirmationMode;
    static CHANGING: Mutex<()> = Mutex::new(());
    let _change = CHANGING.lock();
    if window.label() != "island" || (mode == ConfirmationMode::AllowAll && !acknowledged) {
        return Err(mika_core::i18n::tr("permissions.local_only"));
    }
    let previous = ctx.session.confirms.mode();
    if previous != mode {
        // A pending question and its input leases are never promoted to the
        // new policy. Keep any explicit block on cloud transfers in force.
        ctx.stop_for_switch();
        ctx.disclosure().forget_trust()?;
        ctx.config.lock().privacy.confirmation_mode = mode;
        if let Err(error) = ctx.save_config() {
            ctx.config.lock().privacy.confirmation_mode = previous;
            return Err(error);
        }
        ctx.session.confirms.set_mode(mode);
        ctx.disclosure().end_conversation();
        settings_changed(window.app_handle());
    }
    Ok(ctx.disclosure().status())
}

/// Only the local UI can revoke consent or re-enable the question. This
/// command has no way of granting access.
#[tauri::command]
pub fn set_cloud_access(
    ctx: CtxState<'_>,
    ask: bool,
) -> Result<mika_core::disclosure::CloudView, String> {
    if ask {
        ctx.disclosure().ask_again()?;
    } else {
        ctx.disclosure().revoke()?;
    }
    Ok(ctx.disclosure().status())
}

/// Milliseconds to the first chunk of a tiny request.
#[tauri::command]
pub async fn test_provider(ctx: tauri::State<'_, Arc<crate::app::Ctx>>) -> Result<u64, String> {
    let cfg = ctx.config.lock().llm.clone();
    let provider =
        mika_providers::build_provider_with(&cfg, ctx.secrets.as_ref(), ctx.disclosure().clone())
            .map_err(|e| e.to_string())?;
    mika_providers::probe(provider.as_ref())
        .await
        .map(|d| d.as_millis() as u64)
        .map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
pub struct UiSettings {
    confirmation_mode: mika_core::confirm::ConfirmationMode,
    web_enabled: bool,
    name: String,
    speak_replies: bool,
    on_call: bool,
    microphone_enabled: bool,
    screen_enabled: bool,
    avatar_in_island: bool,
    avatar_on_desktop: bool,
    /// True when the main window is an ordinary window instead of the island.
    windowed: bool,
    /// False until the first-run screen is passed.
    onboarded: bool,
}

#[tauri::command]
pub fn get_ui_settings(ctx: CtxState<'_>) -> UiSettings {
    let c = ctx.config.lock();
    UiSettings {
        confirmation_mode: ctx.session.confirms.mode(),
        web_enabled: c.tools.web_enabled,
        name: c.assistant.name.clone(),
        speak_replies: c.voice.speak_replies,
        on_call: c.voice.on_call,
        microphone_enabled: c.privacy.microphone_enabled,
        screen_enabled: c.privacy.screen_enabled,
        avatar_in_island: c.avatar.in_island,
        avatar_on_desktop: c.avatar.on_desktop,
        windowed: c.window.mode == mika_core::config::WindowMode::Window,
        onboarded: c.assistant.onboarded,
    }
}

/// Switches between the island and an ordinary window and remembers the choice.
pub fn apply_window_mode(
    app: &AppHandle,
    ctx: &crate::app::Ctx,
    windowed: bool,
) -> Result<(), String> {
    use mika_core::config::WindowMode;
    use tauri::Manager;
    let window = app
        .get_webview_window("island")
        .ok_or("main window is gone")?;
    if windowed {
        let saved = ctx.config.lock().window.rect;
        crate::window::enter_window_mode(&window, saved).map_err(|e| e.to_string())?;
        ctx.config.lock().window.mode = WindowMode::Window;
    } else {
        let (rect, monitor) = {
            let c = ctx.config.lock();
            (
                crate::window::window_rect(&window),
                c.window.monitor.clone(),
            )
        };
        crate::window::enter_island_mode(&window, monitor.as_deref()).map_err(|e| e.to_string())?;
        let mut c = ctx.config.lock();
        c.window.mode = WindowMode::Pinned;
        if rect.is_some() {
            c.window.rect = rect;
        }
    }
    ctx.save_config()?;
    settings_changed(app);
    Ok(())
}

/// The user let go of the dragged window: snap the island to a monitor, turn it
/// into an ordinary window, or turn the window back into the island.
pub fn handle_drop(app: &AppHandle, ctx: &crate::app::Ctx) {
    use crate::window::DropAction;
    use tauri::Manager;
    let Some(window) = app.get_webview_window("island") else {
        return;
    };
    let windowed = crate::window::WINDOWED.load(std::sync::atomic::Ordering::Relaxed);
    let scale = window.scale_factor().unwrap_or(1.0);
    // The window keeps the size it had last time, whatever monitor it lands on.
    let saved_size = ctx
        .config
        .lock()
        .window
        .rect
        .map(|r| (r[2] as f64 / scale, r[3] as f64 / scale));
    let result = match crate::window::drop_action(&window, saved_size) {
        DropAction::Stay => Ok(()),
        DropAction::Island { monitor } => {
            ctx.config.lock().window.monitor = monitor.clone();
            if windowed {
                apply_window_mode(app, ctx, false)
            } else {
                crate::window::place_on(&window, monitor.as_deref())
                    .map(|_| ())
                    .map_err(|e| e.to_string())
                    .and_then(|()| ctx.save_config())
            }
        }
        DropAction::Window { rect } => {
            ctx.config.lock().window.rect = Some(rect);
            apply_window_mode(app, ctx, true)
        }
    };
    if let Err(e) = result {
        log::warn!("cannot place the dropped window: {e}");
    }
}

/// Async: window style changes must not run inside a synchronous command on Windows.
#[tauri::command]
pub async fn set_window_mode(
    app: AppHandle,
    ctx: tauri::State<'_, Arc<crate::app::Ctx>>,
    windowed: bool,
) -> Result<(), String> {
    apply_window_mode(&app, &ctx, windowed)
}

/// Longest assistant name, characters.
pub const MAX_NAME: usize = 24;

/// Trimmed name, or the reason it cannot be used.
pub fn clean_name(value: &str) -> Result<String, String> {
    let name = value.trim();
    match name.chars().count() {
        0 => Err(crate::strings::tr("error.name_empty")),
        n if n > MAX_NAME => Err(crate::strings::tr("error.name_long")),
        _ => Ok(name.to_string()),
    }
}

/// Tells every window to read the settings again.
pub fn settings_changed(app: &AppHandle) {
    crate::widget_window::mask(app);
    let _ = app.emit(
        crate::tray::UI_CHANNEL,
        serde_json::json!({ "action": "settings_changed" }),
    );
}

/// A setting changed by conversation (decision 0046). Every window reads its
/// settings again, and an open settings page draws itself anew.
pub fn settings_changed_by_talk(app: &AppHandle, key: &str) {
    crate::widget_window::mask(app);
    let _ = app.emit(
        crate::tray::UI_CHANNEL,
        serde_json::json!({ "action": "settings_changed", "by": "talk", "key": key }),
    );
}

#[tauri::command]
pub fn set_assistant_name(app: AppHandle, ctx: CtxState<'_>, value: String) -> Result<(), String> {
    let name = clean_name(&value)?;
    ctx.config.lock().assistant.name = name;
    ctx.save_config()?;
    ctx.refresh_prompt();
    settings_changed(&app);
    Ok(())
}

/// Async: a window must not be created from a synchronous command on Windows.
#[tauri::command]
pub async fn set_avatar_placement(
    app: AppHandle,
    ctx: tauri::State<'_, Arc<crate::app::Ctx>>,
    in_island: bool,
    on_desktop: bool,
) -> Result<(), String> {
    {
        let mut cfg = ctx.config.lock();
        cfg.avatar.in_island = in_island;
        cfg.avatar.on_desktop = on_desktop;
    }
    ctx.save_config()?;
    crate::window::set_desktop_avatar(&app, on_desktop).map_err(|e| e.to_string())?;
    settings_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn get_emotion(
    emotion: tauri::State<'_, mika_core::emotion::EmotionHandle>,
) -> mika_core::Emotion {
    emotion.get()
}

#[tauri::command]
pub fn set_speak_replies(app: AppHandle, ctx: CtxState<'_>, value: bool) -> Result<(), String> {
    ctx.config.lock().voice.speak_replies = value;
    ctx.speaker.set(value);
    if !value {
        ctx.voice.stop();
    }
    ctx.save_config()?;
    settings_changed(&app);
    Ok(())
}

#[tauri::command]
pub fn set_web_enabled(ctx: CtxState<'_>, value: bool) -> Result<(), String> {
    ctx.set_web_enabled(value)
}

// ---- general ----

/// Gives the island keyboard focus so the chat input can be typed in.
#[tauri::command]
pub fn focus_island(window: tauri::WebviewWindow) {
    if let Err(e) = window.set_focus() {
        log::warn!("set_focus failed: {e}");
    }
}

#[derive(serde::Serialize)]
pub struct GeneralSettings {
    version: &'static str,
    autostart: bool,
    shortcut: String,
    selection_shortcut: String,
    data_dir: String,
    logs_dir: String,
}

#[tauri::command]
pub fn get_general_settings() -> GeneralSettings {
    GeneralSettings {
        version: env!("CARGO_PKG_VERSION"),
        autostart: crate::platform::autostart_enabled(),
        shortcut: crate::tray::shortcut_label(),
        selection_shortcut: crate::tray::selection_shortcut_label(),
        data_dir: mika_core::paths::data_dir().display().to_string(),
        logs_dir: mika_core::paths::logs_dir().display().to_string(),
    }
}

#[tauri::command]
pub fn set_autostart(value: bool) -> Result<(), String> {
    crate::platform::set_autostart(value)
}

#[tauri::command]
pub fn open_folder(which: String) -> Result<(), String> {
    let dir = match which.as_str() {
        "logs" => mika_core::paths::logs_dir(),
        _ => mika_core::paths::data_dir(),
    };
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::process::Command::new("explorer.exe")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Deletes keys, autostart, settings, history, rules and logs, then quits.
#[tauri::command]
pub fn wipe_all_data(app: AppHandle, ctx: CtxState<'_>) -> Result<(), String> {
    ctx.session.stop();
    let servers: Vec<String> = ctx
        .config
        .lock()
        .mcp
        .servers
        .iter()
        .map(|s| s.name.clone())
        .collect();
    for name in servers {
        ctx.secrets
            .delete(&mika_core::config::mcp_token_key(&name))
            .map_err(|e| e.to_string())?;
    }
    crate::platform::wipe_all_data(ctx.secrets.as_ref())?;
    log::warn!(target: "app", "all data wiped on the user's request, exiting");
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn name_is_trimmed_and_limited() {
        assert_eq!(clean_name("  Айри \n"), Ok("Айри".into()));
        assert_eq!(clean_name(&"я".repeat(MAX_NAME)), Ok("я".repeat(MAX_NAME)));
        assert!(clean_name("   ").is_err());
        assert!(clean_name(&"я".repeat(MAX_NAME + 1)).is_err());
    }
}
