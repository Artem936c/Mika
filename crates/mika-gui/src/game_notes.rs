//! Private save-slot notes and manual, read-only game observations.
//! Replies stay on the island. Never post notes to the conversation.
use crate::app::Ctx;
use mika_core::playthrough::{prompt::interpret, Fault};
use mika_tools::game_session::{Access, Desk, Request, View};
use std::sync::Arc;
use tauri::{Emitter, WebviewWindow};

fn access(ctx: &Ctx) -> Access {
    let c = ctx.config.lock();
    if c.voice.on_call || ctx.session.pause().is_on() {
        Access::Blocked
    } else if c.privacy.screen_enabled
        && !c
            .tools
            .disabled_groups
            .iter()
            .any(|g| matches!(&**g, "screen" | "windows"))
    {
        Access::Screen
    } else {
        Access::Notes
    }
}

pub fn prompt(ctx: &Ctx, text: &str) -> bool {
    if ctx.session.confirms.pending().is_some() || access(ctx) == Access::Blocked {
        return false;
    }
    let token = ctx.games.task();
    let act = {
        let c = ctx.config.lock();
        interpret(
            text,
            &[&c.assistant.name, &c.assistant.wake_phrase],
            token.is_some(),
        )
    };
    let Some(game) = act else { return false };
    if let Some(app) = ctx.app.get() {
        let _ = app.emit_to(
            "island",
            crate::tray::UI_CHANNEL,
            serde_json::json!({
                "action":"game_prompt","token":token,"game":game
            }),
        );
    }
    true
}

#[tauri::command]
pub async fn game_task(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    task: u64,
    request: Request,
) -> Result<View, Fault> {
    if window.label() != "island" {
        return Err(Fault::Blocked);
    }
    let check = ctx.inner().clone();
    ctx.games
        .ask(
            Desk {
                env: ctx.tool_env(),
                orders: &ctx.session.orders,
                db: &ctx.db,
            },
            task,
            request,
            move || access(&check),
        )
        .await
}
