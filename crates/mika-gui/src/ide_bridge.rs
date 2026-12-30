//! Only the main Code page can open a pairing or approve one transfer.
//! Widget, model and shortcut payloads never become editor instructions.
use crate::app::Ctx;
use mika_tools::{
    ide_bridge::{
        Action, Choice, Failure, Fragment, IdeBridge, Invitation, Outcome, Status, WindowPicker,
    },
    project_snapshot::ProjectReviews,
};
use std::sync::Arc;

fn main_window(window: &tauri::WebviewWindow) -> Result<(), Failure> {
    if window.label() != "island" {
        return Err(Failure::Restricted);
    }
    Ok(())
}

fn private(ctx: &Ctx) -> bool {
    ctx.config.lock().voice.on_call
        || ctx.session.pause().is_on()
        || ctx.session.orders.requesting_quiet()
}

fn active(ctx: &Ctx, bridge: &IdeBridge, key: u64, id: &str) -> Result<(), Failure> {
    if private(ctx) {
        bridge.disconnect(key, id);
        return Err(Failure::Revoked);
    }
    Ok(())
}

#[tauri::command]
pub async fn ide_connect(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    bridge: tauri::State<'_, IdeBridge>,
    key: u64,
    file: usize,
) -> Result<Invitation, Failure> {
    main_window(&window)?;
    if private(&ctx) {
        return Err(Failure::Revoked);
    }
    let pair = bridge.pair(reviews.inner().clone(), key, file).await?;
    active(&ctx, &bridge, key, &pair.id)?;
    Ok(pair)
}

#[tauri::command]
pub fn ide_status(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    bridge: tauri::State<'_, IdeBridge>,
    key: u64,
    id: String,
) -> Result<Status, Failure> {
    main_window(&window)?;
    active(&ctx, &bridge, key, &id)?;
    bridge.status(key, &id)
}

#[tauri::command]
pub async fn ide_action(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    bridge: tauri::State<'_, IdeBridge>,
    key: u64,
    id: String,
    action: Action,
) -> Result<Outcome, Failure> {
    main_window(&window)?;
    active(&ctx, &bridge, key, &id)?;
    let result = bridge.call(key, &id, action).await;
    active(&ctx, &bridge, key, &id)?;
    result
}

#[tauri::command]
pub fn ide_disconnect(
    window: tauri::WebviewWindow,
    bridge: tauri::State<'_, IdeBridge>,
    key: u64,
    id: String,
) -> Result<bool, Failure> {
    main_window(&window)?;
    Ok(bridge.disconnect(key, &id))
}

fn windows_allowed(ctx: &Ctx) -> Result<(), Failure> {
    if private(ctx) || !ctx.session.orders.control_available() {
        return Err(Failure::Revoked);
    }
    let config = ctx.config.lock();
    if !config.privacy.screen_enabled
        || config
            .tools
            .disabled_groups
            .iter()
            .any(|group| matches!(group.as_str(), "screen" | "windows"))
    {
        return Err(Failure::WindowDisabled);
    }
    Ok(())
}

#[tauri::command]
pub async fn ide_window_choices(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    picker: tauri::State<'_, WindowPicker>,
    key: u64,
    file: usize,
) -> Result<Vec<Choice>, Failure> {
    main_window(&window)?;
    windows_allowed(&ctx)?;
    let env = ctx.tool_env().clone();
    let source = reviews.inner().clone();
    let list = picker.inner().clone();
    let choices = tokio::task::spawn_blocking(move || list.list(&source, &env, key, file))
        .await
        .map_err(|_| Failure::WindowError)??;
    if let Err(reason) = windows_allowed(&ctx) {
        picker.cancel(key, file);
        return Err(reason);
    }
    if !reviews.is_open(key) {
        picker.cancel(key, file);
        return Err(Failure::Revoked);
    }
    Ok(choices)
}

#[tauri::command]
pub async fn ide_window_read(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    picker: tauri::State<'_, WindowPicker>,
    key: u64,
    file: usize,
    token: String,
) -> Result<Fragment, Failure> {
    main_window(&window)?;
    if let Err(reason) = windows_allowed(&ctx) {
        picker.cancel(key, file);
        return Err(reason);
    }
    let read = picker.inspect(
        &reviews,
        &ctx.session.orders,
        ctx.direct(),
        key,
        file,
        token,
    );
    tokio::pin!(read);
    let mut check = tokio::time::interval(std::time::Duration::from_millis(75));
    loop {
        tokio::select! {
            biased;
            _ = check.tick() => {
                if let Err(reason) = windows_allowed(&ctx) {
                    picker.cancel(key, file);
                    return Err(reason);
                }
            }
            answer = &mut read => {
                windows_allowed(&ctx)?;
                return answer;
            }
        }
    }
}

#[tauri::command]
pub fn ide_window_cancel(
    window: tauri::WebviewWindow,
    picker: tauri::State<'_, WindowPicker>,
    key: u64,
    file: usize,
) -> Result<(), Failure> {
    main_window(&window)?;
    picker.cancel(key, file);
    Ok(())
}
