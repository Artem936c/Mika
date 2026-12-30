//! Only the local Code page may start the exact recipe it just displayed.
//! The WebView cannot send a path, shell, command, patch, process ID or log.
use crate::{app::Ctx, projects::permitted};
use mika_tools::{
    project_profiles::{Language, Profile},
    project_review_notes::ReviewSheet,
    project_run::{Plan, RunView},
    project_snapshot::{Overview, ProjectReviews, Reason},
};
use std::sync::Arc;

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Resume,
    Profiles,
    Review { profile: usize },
    Prepare { profile: usize },
    Begin { ticket: String, approved: bool },
    Status,
    Stop { run: String },
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Reply {
    Resumed(Box<Overview>),
    Profiles(Vec<Profile>),
    Review(Option<ReviewSheet>),
    Plan(Box<Plan>),
    Started(u64),
    Status(Option<Box<RunView>>),
    Stopped(bool),
}

#[tauri::command]
pub async fn project_exercise(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
    language: Language,
    review: Option<bool>,
) -> Result<Option<Overview>, Reason> {
    if !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    let orders = ctx.session.orders.clone();
    let result = if review == Some(true) {
        if language != Language::Rust {
            return Err(Reason::Unsupported);
        }
        reviews.open_review_sample(orders, key).await?
    } else {
        reviews.open_exercise(orders, key, language).await?
    };
    if !permitted(&window, &ctx) {
        reviews.close(key).await?;
        return Err(Reason::Revoked);
    }
    Ok(result)
}

#[tauri::command]
pub async fn project_checks(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
    request: Request,
) -> Result<Reply, Reason> {
    let stopping = matches!(request, Request::Stop { .. });
    if window.label() != "island" || (!stopping && !permitted(&window, &ctx)) {
        return Err(Reason::Revoked);
    }
    let reviews = reviews.inner().clone();
    let ctx = ctx.inner().clone();
    let privacy = ctx.clone();
    let board = ctx.jobs.clone();
    let answer = tauri::async_runtime::spawn_blocking(move || {
        if !stopping && privacy.config.lock().voice.on_call {
            return Err(Reason::Revoked);
        }
        match request {
            Request::Resume => reviews
                .resume_copy(key)
                .map(|v| Reply::Resumed(Box::new(v))),
            Request::Profiles => reviews.profiles(key).map(Reply::Profiles),
            Request::Review { profile } => reviews.code_review(key, profile).map(Reply::Review),
            Request::Prepare { profile } => reviews
                .plan_checks(key, profile)
                .map(|p| Reply::Plan(Box::new(p))),
            Request::Begin {
                ticket,
                approved: true,
            } if ticket.len() == 64 => reviews
                .begin_checks(key, &ticket, board)
                .map(Reply::Started),
            Request::Begin { .. } => Err(Reason::Unapproved),
            Request::Status => reviews
                .check_status(key)
                .map(|v| Reply::Status(v.map(Box::new))),
            Request::Stop { run } => reviews.stop_checks(key, &run).map(Reply::Stopped),
        }
    })
    .await
    .map_err(|_| Reason::Unreadable)?;
    if !stopping && !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_bridge_never_accepts_a_shell_or_a_substitute_for_consent() {
        for value in [
            serde_json::json!({"action":"begin","ticket":"abc"}),
            serde_json::json!({"action":"begin","ticket":"abc","approved":true,"command":"run"}),
            serde_json::json!({"action":"prepare","profile":0,"cwd":"elsewhere"}),
            serde_json::json!({"action":"stop","pid":13}),
            serde_json::json!({"action":"review","profile":0,"run":true}),
        ] {
            assert!(serde_json::from_value::<Request>(value).is_err());
        }
        assert!(matches!(
            serde_json::from_value::<Request>(serde_json::json!({
                "action":"prepare","profile":0
            })),
            Ok(Request::Prepare { profile: 0 })
        ));
    }
}
