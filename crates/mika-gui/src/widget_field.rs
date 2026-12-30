//! Local, read-only indicators. Window names are available only to the
//! explicit picker in the owner's main window, never to an overlay.
use crate::app::Ctx;
use mika_tools::widget_region::hub::{Choice, Command, View};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tauri::WebviewWindow;

type State<'a> = tauri::State<'a, Arc<Ctx>>;

#[derive(Serialize)]
pub struct Picker {
    available: bool,
    pixels: bool,
    windows: Vec<Choice>,
}

fn allowed(ctx: &Ctx, pixels: bool) -> bool {
    let c = ctx.config.lock();
    let enabled = |group: &str| !c.tools.disabled_groups.iter().any(|g| g == group);
    !c.voice.on_call
        && enabled("windows")
        && (!pixels || c.privacy.screen_enabled && enabled("screen"))
}

#[tauri::command]
pub async fn widget_windows(window: WebviewWindow, ctx: State<'_>) -> Result<Picker, ()> {
    if window.label() != "island" {
        return Err(());
    }
    let fields = ctx.fields.clone();
    let available = allowed(&ctx, false) && ctx.session.orders.control_available();
    let windows = if available {
        let env = ctx.tool_env().clone();
        let orders = ctx.session.orders.clone();
        tokio::task::spawn_blocking(move || fields.list(&env, &orders))
            .await
            .map_err(|_| ())?
    } else {
        vec![]
    };
    if !allowed(&ctx, false) || !ctx.session.orders.control_available() {
        ctx.fields.forget_choices();
        return Ok(Picker {
            available: false,
            pixels: false,
            windows: vec![],
        });
    }
    Ok(Picker {
        available,
        pixels: allowed(&ctx, true),
        windows,
    })
}

#[tauri::command]
pub async fn widget_open(window: WebviewWindow, ctx: State<'_>, token: u64) -> Result<u64, ()> {
    if window.label() != "island" || !allowed(&ctx, false) {
        return Err(());
    }
    let id = ctx.fields.open(ctx.tool_env(), token).await.ok_or(())?;
    if !allowed(&ctx, false) {
        ctx.fields.stop(id);
        return Err(());
    }
    Ok(id)
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Numbers,
    AddNumbers,
    AddDraw,
    Draw,
    Choose { generation: u64, number: u8 },
    Sample,
    Stop,
}

#[derive(Serialize)]
pub struct ReadingReply {
    #[serde(flatten)]
    reply: View,
    verified: bool,
}
#[tauri::command]
pub async fn widget_field(
    window: WebviewWindow,
    ctx: State<'_>,
    task: u64,
    request: Request,
) -> Result<ReadingReply, ()> {
    if window.label() != "island" {
        return Err(());
    }
    if !allowed(&ctx, false) || matches!(request, Request::Stop) {
        ctx.fields.stop(task);
        return Ok(ReadingReply {
            reply: View::Stopped,
            verified: false,
        });
    }
    let cmd = match request {
        Request::Sample => Command::Sample,
        Request::Numbers => Command::Numbers,
        Request::AddNumbers => Command::AddNumbers,
        Request::AddDraw if allowed(&ctx, true) => Command::AddDraw,
        Request::Choose { generation, number } => Command::Choose { generation, number },
        Request::Draw if allowed(&ctx, true) => Command::Draw,
        _ => return Err(()),
    };
    let reply = ctx.fields.ask(task, cmd).await;
    if !allowed(&ctx, false) {
        ctx.fields.stop(task);
        return Ok(ReadingReply {
            reply: View::Stopped,
            verified: false,
        });
    }
    crate::personal_widgets::field(&ctx, task, &reply);
    Ok(ReadingReply {
        reply,
        verified: ctx.fields.verified(task),
    })
}

#[tauri::command]
pub fn widget_forget(window: WebviewWindow, ctx: State<'_>) {
    if window.label() == "island" {
        ctx.fields.forget_choices();
    }
}

/// The crop view has neither a task id nor a command interface. A bounded
/// selection is tied to its already painted frame. No value is returned.
#[tauri::command]
pub async fn widget_fragment(
    window: WebviewWindow,
    ctx: State<'_>,
    generation: u64,
    area: Option<[f64; 4]>,
) -> Result<(), ()> {
    use mika_core::target_grid::Mode;
    let book = &ctx.session.orders.targets;
    if window.label() != "guide"
        || !book.presented(generation)
        || !book.current().is_some_and(|g| {
            g.frame.generation == generation
                && g.frame.mode == Mode::Fragment
                && crate::target_grid::matches_monitor(&window, &g.frame)
        })
    {
        return Err(());
    }
    // Release hit testing before checking which application owns the points.
    window.set_ignore_cursor_events(true).map_err(|_| ())?;
    let action = match area {
        Some(fractions) if allowed(&ctx, true) => Command::Crop {
            generation,
            fractions,
        },
        _ => Command::Dismiss { generation },
    };
    let _ = ctx.fields.for_guide(generation, action).await;
    book.dismiss(generation);
    Ok(())
}

#[tauri::command]
pub async fn widget_verify(window: WebviewWindow, ctx: State<'_>, task: u64) -> Result<bool, ()> {
    if window.label() != "island" || !allowed(&ctx, false) {
        return Err(());
    }
    let ticket = ctx.fields.inspect(task).ok_or(())?;
    let owner = window.hwnd().map_err(|_| ())?.0 as isize;
    let host = ctx.inner().clone();
    let result = tokio::task::spawn_blocking(move || {
        let path = crate::file_dialog::pick_open(
            owner,
            &crate::strings::tr("pw.pickFile"),
            ("MP4, MOV, M4V, WAV", "*.mp4;*.mov;*.m4v;*.wav"),
        )
        .ok()??;
        if !allowed(&host, false) || !host.fields.live(task) {
            return None;
        }
        ticket.check(&path)
    })
    .await
    .map_err(|_| ())?;
    let Some(checked) = result else {
        return Ok(false);
    };
    Ok(allowed(&ctx, false) && ctx.fields.confirm(checked).await && allowed(&ctx, false))
}
