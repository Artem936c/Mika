//! The local user selects a range. A tool-free rewrite is tied to that range
//! and this card; another assistant message can never become the paste value.
use crate::app::Ctx;
use crate::strings::tr;
use mika_core::disclosure::{with_sources, Source};
use mika_core::skills::{Skill, SkillStore};
use mika_tools::{direct::SelectedText, selection_ref};
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio_util::sync::CancellationToken;

use mika_core::flow::{Library, SelectionPath, Version};

mod review;
mod slot;
pub(crate) type SelectionSlot = slot::Slot<Selection>;

pub struct Selection {
    range: SelectedText,
    pending: CancellationToken,
    review: review::Review,
    version: Option<Version>,
}
impl Drop for Selection {
    fn drop(&mut self) {
        self.pending.cancel();
    }
}

/// What to do with the selected text. Returns the request and whether the
/// answer replaces the selection.
pub fn instruction(action: &str) -> Option<(&'static str, bool)> {
    if let Some(found) = crate::lang::selection_instruction(action) {
        return Some(found);
    }
    Some(match action {
        "translate" => (
            "Переведи текст ниже: русский на английский, любой другой язык на русский. Ответь только переводом, без пояснений и кавычек.",
            true,
        ),
        "fix" => (
            "Исправь в тексте ниже орфографию, пунктуацию и грамматику, смысл и стиль не меняй. Ответь только исправленным текстом, без пояснений и кавычек.",
            true,
        ),
        "rephrase" => (
            "Перепиши текст ниже понятнее и вежливее, смысл не меняй. Ответь только новым текстом, без пояснений и кавычек.",
            true,
        ),
        "shorter" => (
            "Сократи текст ниже вдвое. Обязательно сохрани главное, все числа, суммы, единицы и ссылки в исходном виде и порядке. Ответь только новым текстом, без пояснений и кавычек.",
            true,
        ),
        "explain" => ("Объясни простыми словами, что значит текст ниже.", false),
        _ => return None,
    })
}

fn retire(ctx: &Ctx, previous: Option<Selection>) {
    if let Some(old) = previous {
        let id = old.range.key.to_string();
        drop(old);
        if let Some(app) = ctx.app.get() {
            let _ = app.emit_to(
                "island",
                crate::tray::UI_CHANNEL,
                serde_json::json!({
                    "action":"selection_revoked", "id":id
                }),
            );
        }
    }
}

pub(crate) fn revoke(ctx: &Ctx) {
    let previous = ctx.selection.lock().clear();
    retire(ctx, previous);
}

/// Only the matching visual command loses its range. A read or a different
/// command must not be stopped by an unrelated library edit.
pub(crate) fn changed(ctx: &Ctx, id: u64) {
    let previous = {
        let mut slot = ctx.selection.lock();
        if !slot
            .current
            .as_ref()
            .is_some_and(|s| s.version.is_some_and(|v| v.id == id))
        {
            return;
        }
        slot.clear()
    };
    retire(ctx, previous);
}

/// Pin the source metadata and the stop generation on the calling thread.
pub fn on_shortcut(app: &AppHandle, ctx: Arc<Ctx>) {
    let request = ctx.session.orders.queue_local();
    let (ticket, previous) = {
        let configuration = ctx.config.lock();
        if configuration.voice.on_call {
            return;
        }
        ctx.selection.lock().begin()
    };
    retire(&ctx, previous);
    let source = ctx.direct().selection_target();
    let app = app.clone();
    let conversation = ctx.session.agent.conversation();
    tauri::async_runtime::spawn(async move {
        let Some(result) = request
            .run(&tr("selection.read"), async {
                ctx.direct().read_selection(source?).await
            })
            .await
        else {
            return;
        };
        if ctx.session.agent.conversation() != conversation {
            return;
        }
        match result {
            Ok(range) => {
                let payload = serde_json::json!({
                    "action":"selection", "id":range.key.to_string(),
                    "text":range.text, "app":range.source.process,
                });
                {
                    let configuration = ctx.config.lock();
                    if configuration.voice.on_call {
                        return;
                    }
                    let mut slot = ctx.selection.lock();
                    if !slot.finish(
                        &ticket,
                        Selection {
                            range,
                            pending: CancellationToken::new(),
                            review: review::Review::default(),
                            version: None,
                        },
                    ) {
                        return;
                    }
                    // Queue the card before a following revocation can reach the window.
                    let _ = app.emit_to("island", crate::tray::UI_CHANNEL, payload);
                }
                crate::tray::show_window(&app);
            }
            Err(message) => {
                ctx.bus.publish(mika_core::Event::Error { message });
            }
        }
    });
}
type CtxState<'a> = tauri::State<'a, Arc<Ctx>>;
fn matching<'a>(slot: &'a mut SelectionSlot, id: &str) -> Result<&'a mut Selection, String> {
    slot.current
        .as_mut()
        .filter(|s| s.range.key.to_string() == id)
        .ok_or_else(|| tr("selection.none"))
}

fn island(window: &tauri::WebviewWindow) -> Result<(), String> {
    if window.label() == "island" {
        Ok(())
    } else {
        Err(tr("selection.none"))
    }
}

#[derive(serde::Serialize)]
pub struct Recipe {
    id: i64,
    name: String,
    operation: String,
}
fn store(ctx: &Ctx) -> Result<SkillStore, String> {
    if ctx
        .config
        .lock()
        .tools
        .disabled_groups
        .iter()
        .any(|g| g == "commands")
    {
        return Err(tr("selection.off"));
    }
    Ok(SkillStore::new(ctx.db.clone()))
}

#[tauri::command]
pub fn selection_recipes(
    window: tauri::WebviewWindow,
    ctx: CtxState<'_>,
    id: String,
    name: Option<String>,
    operation: Option<String>,
) -> Result<Vec<Recipe>, String> {
    island(&window)?;
    let store = store(&ctx)?;
    let mut slot = ctx.selection.lock();
    matching(&mut slot, &id)?;
    match (name, operation) {
        (Some(name), Some(op)) => {
            let skill =
                selection_ref::recipe(name.trim(), &op).ok_or_else(|| tr("selection.off"))?;
            store.create(skill).map_err(|_| tr("selection.off"))?;
        }
        (None, None) => {}
        _ => return Err(tr("selection.off")),
    }
    drop(slot);
    Ok(store
        .list()
        .map_err(|_| tr("selection.off"))?
        .into_iter()
        .filter_map(|r| {
            let operation = selection_ref::operation(&r)?.to_owned();
            Some(Recipe {
                id: r.id,
                name: r.name,
                operation,
            })
        })
        .collect())
}

#[derive(Debug, serde::Serialize)]
pub struct Rewrite {
    text: String,
    can_replace: bool,
    local: bool,
    facts_changed: bool,
    preview_id: Option<String>,
}

fn check_command(ctx: &Ctx, version: Option<Version>) -> Result<bool, String> {
    let Some(v) = version else { return Ok(true) };
    let config = ctx.config.lock();
    if config.voice.on_call || config.tools.disabled_groups.iter().any(|g| g == "commands") {
        return Err(tr("selection.off"));
    }
    drop(config);
    SelectionPath::current(&Library::new(&ctx.db), v)
        .map(|path| path.apply.is_some())
        .ok_or_else(|| tr("selectionFlow.changed"))
}

fn preview(
    sel: &mut Selection,
    action: &str,
    text: String,
    local: bool,
    may_apply: bool,
) -> Rewrite {
    let range = &sel.range;
    let shortening = matches!(action, "shorter" | "compact_local");
    let facts_changed = shortening && !selection_ref::keeps_facts(&range.text, &text);
    let can_replace = may_apply
        && !facts_changed
        && text != range.text
        && (!shortening || text.chars().count() < range.text.chars().count())
        && !text.trim().is_empty()
        && !text.contains('\0')
        && text.chars().count() <= 24000
        && range.clipboard_revision.is_some();
    Rewrite {
        preview_id: can_replace.then(|| sel.review.prepare(&text, sel.version)),
        text,
        can_replace,
        local,
        facts_changed,
    }
}

fn selected_skill(ctx: &Ctx, suffix: &str) -> Result<Skill, String> {
    let Some((id, op)) = suffix.split_once('/') else {
        return Err(tr("selection.off"));
    };
    let skill_list = store(ctx)?.list().map_err(|_| tr("selection.off"))?;
    skill_list
        .into_iter()
        .find(|s| s.id.to_string() == id && selection_ref::operation(s) == Some(op))
        .ok_or_else(|| tr("selection.off"))
}

/// Neither the selected text nor the result to paste is accepted from JS.
/// Pure saved operations never instantiate a provider or run other tools.
#[tauri::command]
pub async fn selection_action(
    window: tauri::WebviewWindow,
    ctx: CtxState<'_>,
    id: String,
    action: String,
    version: Option<Version>,
) -> Result<Option<Rewrite>, String> {
    island(&window)?;
    if version.is_some() && !matches!(action.as_str(), "shorter" | "compact_local") {
        return Err(tr("selection.off"));
    }
    check_command(&ctx, version)?;
    let compact = action == "compact_local";
    let local = action
        .strip_prefix("skill/")
        .map(|suffix| selected_skill(&ctx, suffix))
        .transpose()?;
    let (task, replace) = if compact || local.is_some() {
        ("", true)
    } else {
        instruction(&action).ok_or("unknown action")?
    };
    let (range, pending) = {
        let mut slot = ctx.selection.lock();
        let sel = matching(&mut slot, &id)?;
        sel.pending.cancel();
        sel.pending = CancellationToken::new();
        sel.review.clear();
        sel.version = version;
        (sel.range.clone(), sel.pending.clone())
    };
    ctx.end_voice_dialog();
    if compact || local.is_some() {
        let request = ctx.session.orders.queue_local();
        return request
            .run(&tr("selection.read"), async {
                let text = if let Some(skill) = local {
                    selection_ref::run_recipe(&skill, &range.text)
                        .ok_or_else(|| tr("selection.off"))?
                } else {
                    selection_ref::condense(&range.text).unwrap_or_else(|| range.text.clone())
                };
                let may_apply = check_command(&ctx, version)?;
                let mut slot = ctx.selection.lock();
                let sel = matching(&mut slot, &id)?;
                if pending.is_cancelled() {
                    return Err(tr("selection.none"));
                }
                Ok(Some(preview(sel, &action, text, true, may_apply)))
            })
            .await
            .unwrap_or_else(|| Err(tr("selection.stopped")));
    }
    let source = Source::Selection {
        id: range.key,
        process: range.source.process.clone(),
    };
    let shown = format!(
        "{} · {}",
        tr("selection.read"),
        tr(&format!("selection.{action}"))
    );
    let owner = ctx.inner().clone();
    let (send, receive) = tokio::sync::oneshot::channel();
    let submitted=ctx.session.submit_direct(&shown,async move {
        check_command(&owner,version)?;
        let model=&owner.tool_env().shared.text_model;
        let output=tokio::select!{
            biased;
            _=pending.cancelled()=>return Err(tr("selection.none")),
            answer=with_sources(vec![source],model.complete("",task,&range.text,8000))=>answer.map_err(|e|e.reason)?,
        };
        let answer=output.text.trim().to_owned();
        if answer.is_empty(){return Err(tr("selection.no_answer"));}
        let may_apply=check_command(&owner,version)?;
        let mut slot=owner.selection.lock();
        let sel=matching(&mut slot,&id)?;
        if pending.is_cancelled(){return Err(tr("selection.none"));}
        if !replace{
            let _=send.send(None);
            return Ok(answer);
        }
        let result=preview(sel,&action,answer,false,may_apply);
        let _=send.send(Some(result));
        Ok(tr("selection.review"))
    });
    if !matches!(submitted, mika_core::session::Submitted::Started) {
        return Err(tr("selection.no_answer"));
    }
    receive.await.map_err(|_| tr("selection.no_answer"))
}

#[tauri::command]
pub async fn selection_paste(
    window: tauri::WebviewWindow,
    ctx: CtxState<'_>,
    id: String,
    preview: String,
) -> Result<(), String> {
    island(&window)?;
    let request = ctx.session.orders.queue_local();
    let (original, answer, pending) = {
        let mut slot = ctx.selection.lock();
        let sel = matching(&mut slot, &id)?;
        let answer = sel
            .review
            .take(&preview)
            .ok_or_else(|| tr("selectionFlow.expired"))?;
        (sel.range.clone(), answer, sel.pending.clone())
    };
    let shown = tr("selection.paste");
    let owner = ctx.inner().clone();
    let active = pending.clone();
    let version = answer.version;
    let permit = move || !active.is_cancelled() && check_command(&owner, version).unwrap_or(false);
    if !permit() {
        return Err(tr("selectionFlow.expired"));
    }
    tokio::select! {
        biased;
        _=pending.cancelled()=>Err(tr("selection.none")),
        result=request.run(&shown,ctx.direct().paste_selection_if(&original,&answer.text,permit))=>result.unwrap_or_else(||Err(tr("selection.stopped"))),
    }
}

#[tauri::command]
pub fn selection_clear(window: tauri::WebviewWindow, ctx: CtxState<'_>, id: String) {
    if island(&window).is_err() {
        return;
    }
    let mut slot = ctx.selection.lock();
    if matching(&mut slot, &id).is_ok() {
        drop(slot.clear());
    }
}

/// Persist a quote only from the current shortcut's native range. A document
/// title is a hint for manual comparison, never permission to reopen a file.
pub fn excerpt(
    ctx: &Ctx,
    id: &str,
) -> Result<mika_tools::day_widgets::Excerpt, mika_tools::day_widgets::DayError> {
    use mika_tools::day_widgets::{DayError, Excerpt};
    let mut slot = ctx.selection.lock();
    let range = &matching(&mut slot, id)
        .map_err(|_| DayError::Changed)?
        .range;
    let source = &range.source;
    let title = source.title.trim().trim_matches('*').trim();
    let id = format!(
        "{}|{}|{}|{}|{}",
        source.id.handle, source.id.started, source.id.pid, source.process, title
    );
    let shown = format!("{} · {}", source.process, title);
    Excerpt::new(&shown, &range.text, &id)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_transforms_can_replace_the_original() {
        for a in ["translate", "fix", "rephrase", "shorter"] {
            assert!(instruction(a).unwrap().1);
        }
        assert!(!instruction("explain").unwrap().1);
        assert!(instruction("delete").is_none());
        assert!(instruction("fix").unwrap().0.starts_with("Исправь"));
    }
}
