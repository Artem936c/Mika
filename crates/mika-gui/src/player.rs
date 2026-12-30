//! Media controls bound to a single reviewed desktop session. The call
//! keeps one local order alive. Esc revokes both its initial and later work.
use crate::app::Ctx;
use mika_core::{
    policy::RuleDecision,
    work_order::{captured, current, LocalRequest, TaskId},
};
use mika_tools::live_widgets::{player::*, LiveError, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tauri::{Emitter, WebviewWindow};
use tokio::sync::oneshot;

#[derive(Default)]
pub struct Host {
    preview: Mutex<Option<(View, LocalRequest, Instant)>>,
    read: tokio::sync::Mutex<()>,
    active: Mutex<Option<(TaskId, oneshot::Sender<()>)>>,
    serial: std::sync::atomic::AtomicU64,
}
impl Host {
    pub fn changed(&self, quiet: bool) {
        *self.preview.lock() = None;
        if !quiet {
            if let Some((_, end)) = self.active.lock().take() {
                let _ = end.send(());
            }
        }
    }
    pub fn revoke(&self) {
        self.preview.lock().take();
        self.active.lock().take();
    }
    pub fn owns(&self, id: TaskId) -> bool {
        self.active
            .lock()
            .as_ref()
            .is_some_and(|(task, exit)| *task == id && !exit.is_closed())
    }
    fn take(&self, ticket: u64, slot: usize) -> Result<(LocalRequest, Player)> {
        let mut held = self.preview.lock();
        if !held
            .as_ref()
            .is_some_and(|(view, _, _)| view.ticket == ticket)
        {
            return Err(LiveError::Changed);
        }
        let (view, request, at) = held.take().ok_or(LiveError::Changed)?;
        if at.elapsed() > Duration::from_secs(45) || !request.is_current() {
            return Err(LiveError::Changed);
        }
        let player = view.players.into_iter().nth(slot).ok_or(LiveError::Input)?;
        Ok((request, player))
    }
}
pub fn offer(ctx: &Ctx) -> Result<()> {
    check(ctx, false)?;
    ctx.app
        .get()
        .ok_or(LiveError::Disabled)?
        .emit_to(
            "island",
            crate::tray::UI_CHANNEL,
            serde_json::json!({"action":"player_call"}),
        )
        .map_err(|_| LiveError::Changed)
}
fn policy(ctx: &Ctx, tool: &str, scope: &str) -> bool {
    matches!(
        ctx.rules.find(tool, scope),
        Ok(None | Some(RuleDecision::Allow))
    )
}
fn check(ctx: &Ctx, mixer: bool) -> Result<()> {
    let c = ctx.config.lock();
    if c.voice.on_call
        || c.tools
            .disabled_groups
            .iter()
            .any(|s| s == "media" || mixer && s == "system")
    {
        return Err(LiveError::Disabled);
    }
    drop(c);
    if !policy(ctx, "now_playing", "плеер") || !ctx.session.orders.control_available() {
        return Err(LiveError::Blocked);
    }
    Ok(())
}
pub fn permits_volume(ctx: &Ctx, program: &str) -> bool {
    check(ctx, true).is_ok()
        && ["set", "down", program]
            .into_iter()
            .all(|s| policy(ctx, "app_volume", s))
}
#[derive(Serialize, Clone)]
pub struct View {
    ticket: u64,
    players: Vec<Player>,
}
#[tauri::command]
pub async fn music_sessions(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
) -> Result<View> {
    if window.label() != "island" {
        return Err(LiveError::Blocked);
    }
    let _busy = ctx.music.read.try_lock().map_err(|_| LiveError::Busy)?;
    check(&ctx, false)?;
    let mixer = check(&ctx, true).is_ok() && policy(&ctx, "app_volume", "list");
    let request = ctx.session.orders.queue_local();
    let env = ctx.tool_env().clone();
    let (sources, routes) = tokio::task::spawn_blocking(move || {
        let sources = env.media.streams().map_err(|_| LiveError::NoSource)?;
        let audio = if mixer {
            env.volume.audio_sessions().unwrap_or_default()
        } else {
            vec![]
        };
        Ok((sources, audio))
    })
    .await
    .map_err(|_| LiveError::NoSource)??;
    check(&ctx, false)?;
    if !request.is_current() {
        return Err(LiveError::Changed);
    }
    let mut rows = players(&sources, &routes);
    rows.retain(|p| policy(&ctx, "now_playing", &p.stream.app));
    for row in &mut rows {
        if row
            .channel
            .as_ref()
            .is_some_and(|c| !permits_volume(&ctx, &c.process))
        {
            row.level = None;
            row.channel = None;
        }
        row.transport &= policy(&ctx, "media_control", "плеер")
            && policy(&ctx, "media_control", &row.stream.app);
    }
    let ticket = ctx
        .music
        .serial
        .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        + 1;
    let view = View {
        ticket,
        players: rows,
    };
    *ctx.music.preview.lock() = Some((view.clone(), request, Instant::now()));
    Ok(view)
}

#[derive(Clone, Copy, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Transport { command: Switch },
    Volume { percent: u8 },
    Call { percent: u8 },
}
fn verify(ctx: &Ctx, row: &Player) -> Result<()> {
    check(ctx, true)?;
    let source = &row.stream;
    let channel = row.channel.as_ref().ok_or(LiveError::Blocked)?;
    if !permits_volume(ctx, &channel.process)
        || !policy(ctx, "now_playing", &source.app)
        || ctx.media_ducked()
    {
        return Err(LiveError::Blocked);
    }
    let fresh = ctx
        .tool_env()
        .media
        .streams()
        .map_err(|_| LiveError::NoSource)?;
    let mut choices = fresh
        .iter()
        .filter(|s| s.id.eq_ignore_ascii_case(&source.id));
    if choices.next() != Some(source)
        || choices.next().is_some()
        || !current().is_some_and(|c| c.claim_control())
    {
        return Err(LiveError::Changed);
    }
    Ok(())
}

struct CallGuard(Arc<Ctx>, TaskId);
impl Drop for CallGuard {
    fn drop(&mut self) {
        let mut active = self.0.music.active.lock();
        if active.as_ref().is_some_and(|(id, _)| *id == self.1) {
            active.take();
        }
    }
}
async fn on_call(
    ctx: Arc<Ctx>,
    row: Player,
    percent: u8,
    ready: oneshot::Sender<Result<()>>,
) -> Result<bool> {
    let task = current().ok_or(LiveError::Changed)?.stamp.task_id;
    let (release, wait) = oneshot::channel();
    {
        let mut active = ctx.music.active.lock();
        if active.is_some() {
            return Err(LiveError::Busy);
        }
        *active = Some((task, release));
    }
    let _guard = CallGuard(ctx.clone(), task);
    let host = ctx.clone();
    let result = tokio::task::spawn_blocking(captured(move || {
        verify(&host, &row)?;
        let target = row.channel.ok_or(LiveError::Changed)?;
        if percent >= target.percent() || target.muted {
            return Err(LiveError::Input);
        }
        // Enable privacy before the first volume write. A failed adjustment
        // leaves the call quiet. Never turn the microphone back on by retry.
        crate::coaching::call_profile(&host, true).map_err(|_| LiveError::Blocked)?;
        if !host.config.lock().voice.on_call || !current().is_some_and(|c| c.claim_control()) {
            return Err(LiveError::Changed);
        }
        lower_for_call(&*host.tool_env().volume, &target, percent)
    }))
    .await
    .map_err(|_| LiveError::NoSource)?;
    let _ = ready.send(result.as_ref().map(|_| ()).map_err(|e| *e));
    let receipt = result?;
    let volume = ctx.tool_env().volume.clone();
    restore_when_released(volume, receipt, wait, move |program| {
        permits_volume(&ctx, program)
    })
    .await
}
#[tauri::command]
pub async fn music_action(
    window: WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    ticket: u64,
    slot: usize,
    request: Action,
) -> Result<()> {
    if window.label() != "island" || ctx.session.confirms.pending().is_some() {
        return Err(LiveError::Blocked);
    }
    check(&ctx, false)?;
    let (grant, selected) = ctx.music.take(ticket, slot)?;
    let host = ctx.inner().clone();
    if let Action::Call { percent } = request {
        let (started, ack) = oneshot::channel();
        tauri::async_runtime::spawn(async move {
            let result = grant
                .run(
                    "Громкость плеера на время звонка",
                    on_call(host.clone(), selected, percent, started),
                )
                .await;
            if matches!(&result, Some(Err(_))) && host.config.lock().voice.on_call {
                host.remark(&crate::strings::tr("player.callFailure"), "player", false);
            }
            if let Some(Ok(restored)) = result {
                if !host.config.lock().voice.on_call {
                    let key = if restored {
                        "player.restored"
                    } else {
                        "player.kept"
                    };
                    host.remark(&crate::strings::tr(key), "player", false);
                }
            }
        });
        return ack.await.map_err(|_| LiveError::Changed)?;
    }
    grant
        .run("Плеер", async move {
            tokio::task::spawn_blocking(captured(move || {
                check(&host, false)?;
                let env = host.tool_env();
                match request {
                    Action::Transport { command } => {
                        if !selected.transport
                            || !policy(&host, "media_control", "плеер")
                            || !policy(&host, "media_control", &selected.stream.app)
                        {
                            return Err(LiveError::Blocked);
                        }
                        env.media
                            .switch(&selected.stream, command)
                            .map_err(|_| LiveError::Changed)
                    }
                    Action::Volume { percent } => {
                        verify(&host, &selected)?;
                        set_level(
                            &*env.volume,
                            selected.channel.as_ref().ok_or(LiveError::Changed)?,
                            percent,
                        )
                    }
                    Action::Call { .. } => unreachable!(),
                }
            }))
            .await
            .map_err(|_| LiveError::NoSource)?
        })
        .await
        .ok_or(LiveError::Changed)?
}
