//! Local build, native Save dialog and an in-memory delivery exercise.
//! A URL, remote name, credential, shell, source path or patch cannot be
//! supplied to this bridge.
use crate::{app::Ctx, file_dialog, projects::permitted, strings::tr};
use mika_tools::{
    project_release::{BuildPlan, PublishStatus, ReleaseEvidence},
    project_remote::{Intent, Offer, Report},
    project_snapshot::{ProjectReviews, Reason},
};
use std::sync::Arc;

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status {
        profile: usize,
    },
    Plan {
        profile: usize,
    },
    Build {
        ticket: String,
        approved: bool,
    },
    Save {
        archive: String,
    },
    Stop {
        ticket: String,
    },
    Offer {
        profile: usize,
        intent: Intent,
    },
    Confirm {
        profile: usize,
        ticket: String,
        intent: Intent,
        approved: bool,
    },
    Reconcile,
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Reply {
    Status(Box<PublishStatus>),
    Plan(Box<BuildPlan>),
    Package(Box<ReleaseEvidence>),
    Offer(Box<Offer>),
    Report(Box<Report>),
    Accepted(bool),
}

#[tauri::command]
pub async fn project_publish(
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
    let owner = window.hwnd().map(|hwnd| hwnd.0 as isize).unwrap_or(0);
    let privacy = ctx.inner().clone();
    let reviews = reviews.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let revoked = || privacy.config.lock().voice.on_call;
        if !stopping && revoked() {
            return Err(Reason::Revoked);
        }
        match request {
            Request::Status { profile } => reviews
                .publish_status(key, profile)
                .map(|s| Reply::Status(Box::new(s))),
            Request::Plan { profile } => reviews
                .prepare_release(key, profile)
                .map(|s| Reply::Plan(Box::new(s))),
            Request::Build { ticket, approved } if ticket.len() == 64 => reviews
                .build_release(key, &ticket, approved, revoked)
                .map(|s| Reply::Package(Box::new(s))),
            Request::Save { archive } if archive.len() == 64 => {
                let name = reviews.release_name(key, &archive)?;
                if revoked() {
                    return Err(Reason::Revoked);
                }
                let Some(path) = file_dialog::pick_save(
                    owner,
                    &tr("publish.save"),
                    (&tr("publish.archive"), "*.zip"),
                    &name,
                    "zip",
                )
                .map_err(|_| Reason::CopyFailed)?
                else {
                    return Ok(Reply::Accepted(false));
                };
                if revoked() {
                    return Err(Reason::Revoked);
                }
                reviews
                    .export_release(key, &archive, &path, revoked)
                    .map(|()| Reply::Accepted(true))
            }
            Request::Stop { ticket } if ticket.len() == 64 => {
                reviews.stop_release(key, &ticket).map(Reply::Accepted)
            }
            Request::Offer { profile, intent } => reviews
                .prepare_delivery(key, profile, intent)
                .map(|s| Reply::Offer(Box::new(s))),
            Request::Confirm {
                profile,
                ticket,
                intent,
                approved,
            } if ticket.len() <= 80 => reviews
                .confirm_delivery(key, profile, &ticket, intent, approved)
                .map(|s| Reply::Report(Box::new(s))),
            Request::Reconcile => reviews
                .reconcile_delivery(key)
                .map(|s| Reply::Report(Box::new(s))),
            _ => Err(Reason::Unapproved),
        }
    })
    .await
    .map_err(|_| Reason::Unconfirmed)?;
    if !stopping && !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publishing_has_no_live_endpoint_or_unreviewed_input() {
        for request in [
            serde_json::json!({"action":"offer","profile":0,"intent":{"kind":"push","recipient":"remote","branch":"test","lose_reply":false}}),
            serde_json::json!({"action":"build","ticket":"t","approved":true,"command":"rustc"}),
            serde_json::json!({"action":"confirm","profile":0,"ticket":"t","approved":true}),
            serde_json::json!({"action":"save","archive":"abc","path":"elsewhere"}),
            serde_json::json!({"action":"push","url":"https://example.invalid/demo"}),
        ] {
            assert!(serde_json::from_value::<Request>(request).is_err());
        }
    }
}
