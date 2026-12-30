//! Manual account connection in Settings. No operations for bots or sending
//! messages are exposed to the webview.
use crate::app::Ctx;
use mika_core::secrets::Secret;
use mika_tools::personal_telegram::Status;
use std::sync::Arc;

fn owner(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "island" {
        Ok(())
    } else {
        Err("window".into())
    }
}

#[tauri::command]
pub async fn personal_telegram_status(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
) -> Result<Status, String> {
    owner(&window)?;
    let client = ctx.tool_env().shared.voice_notes.personal.clone();
    let secrets = ctx.secrets.clone();
    tokio::task::spawn_blocking(move || client.status(&*secrets))
        .await
        .map_err(|_| "status".into())
}

#[tauri::command]
pub async fn personal_telegram_connect(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    api_id: i32,
    api_hash: String,
    remember: bool,
) -> Result<Status, String> {
    owner(&window)?;
    if api_hash.len() > 32 {
        return Err("credentials".into());
    }
    let client = ctx.tool_env().shared.voice_notes.personal.clone();
    let secrets = ctx.secrets.clone();
    tokio::task::spawn_blocking(move || {
        client.connect(secrets, api_id, Secret::new(api_hash), remember)
    })
    .await
    .map_err(|_| "connect".into())
}

#[tauri::command]
pub fn personal_telegram_password(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    password: String,
) -> bool {
    owner(&window).is_ok()
        && !password.is_empty()
        && password.len() <= 1024
        && ctx
            .tool_env()
            .shared
            .voice_notes
            .personal
            .password(Secret::new(password))
}

#[tauri::command]
pub async fn personal_telegram_disconnect(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
) -> Result<Status, String> {
    owner(&window)?;
    let client = ctx.tool_env().shared.voice_notes.personal.clone();
    let secrets = ctx.secrets.clone();
    ctx.inbox.disconnect_telegram(&ctx);
    tokio::task::spawn_blocking(move || client.disconnect(&*secrets))
        .await
        .map_err(|_| "disconnect".into())
}
