//! A project parser can only inspect a numbered package, recheck a subset of
//! its identified corrections, and revalidate a displayed disk transfer.
//! There is no channel here for a command, program, path, patch or environment.
use crate::{app::Ctx, projects::permitted};
use mika_tools::{
    project_inspect::{Plan, Report, SourceView},
    project_review::Phase,
    project_snapshot::{ProjectReviews, Reason},
};
use std::sync::Arc;

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Status,
    Receipt {
        profile: usize,
    },
    Plan {
        profile: usize,
    },
    Typecheck {
        profile: usize,
    },
    Repair {
        run: String,
        files: Vec<usize>,
    },
    Transfer {
        run: String,
    },
    Begin {
        ticket: String,
        approved: bool,
    },
    Stop {
        ticket: String,
    },
    Source {
        run: String,
        phase: Phase,
        file: usize,
    },
    Undo {
        ticket: String,
        approved: bool,
    },
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Reply {
    Status(Option<Box<Report>>),
    Receipt(Option<Box<Plan>>),
    Plan(Box<Plan>),
    Started(u64),
    Source(SourceView),
    Accepted(bool),
}

#[tauri::command]
pub async fn project_inspection(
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
    let privacy = ctx.inner().clone();
    let reviews = reviews.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        if !stopping && privacy.config.lock().voice.on_call {
            return Err(Reason::Revoked);
        }
        let plan = |value| Reply::Plan(Box::new(value));
        match request {
            Request::Receipt { profile } => reviews
                .inspection_receipt(key, profile)
                .map(|p| Reply::Receipt(p.map(Box::new))),
            Request::Status => reviews
                .inspection_status(key)
                .map(|s| Reply::Status(s.map(Box::new))),
            Request::Plan { profile } => reviews.plan_inspection(key, profile).map(plan),
            Request::Typecheck { profile } => reviews.plan_typecheck(key, profile).map(plan),
            Request::Repair { run, files }
                if run.len() == 64 && !files.is_empty() && files.len() <= 16 =>
            {
                reviews.plan_repair(key, &run, &files).map(plan)
            }
            Request::Transfer { run } if run.len() == 64 => {
                reviews.plan_inspection_transfer(key, &run).map(plan)
            }
            Request::Begin { ticket, approved } if ticket.len() == 64 => reviews
                .start_inspection_guarded(key, &ticket, approved, privacy.jobs.clone(), move || {
                    privacy.config.lock().voice.on_call
                })
                .map(Reply::Started),
            Request::Stop { ticket } if ticket.len() == 64 => {
                reviews.stop_inspection(key, &ticket).map(Reply::Accepted)
            }
            Request::Source { run, phase, file } if run.len() == 64 => reviews
                .inspection_source(key, &run, phase, file)
                .map(Reply::Source),
            Request::Undo {
                ticket,
                approved: true,
            } if ticket.len() == 64 => reviews
                .undo_inspection(key, &ticket)
                .map(|_| Reply::Accepted(true)),
            _ => Err(Reason::Unapproved),
        }
    })
    .await
    .map_err(|_| Reason::Unreadable)?;
    if !stopping && !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn parser_bridge_has_no_execution_or_patch_arguments() {
        use serde_json::json;
        for payload in [
            json!({"action":"plan","profile":0,"command":"npm test"}),
            json!({"action":"repair","run":"a","files":[0],"replacement":"x"}),
            json!({"action":"begin","ticket":"x"}),
            json!({"action":"begin","ticket":"x","approved":true,"program":"python"}),
            json!({"action":"undo","ticket":"a"}),
            json!({"action":"source","run":"a","file":1,"phase":"before","path":"x"}),
            json!({"action":"transfer","run":"a","commit":true}),
        ] {
            assert!(serde_json::from_value::<Request>(payload).is_err());
        }
        assert!(matches!(
            serde_json::from_value::<Request>(
                json!({"action":"begin","ticket":"known","approved":true})
            ),
            Ok(Request::Begin { approved: true, .. })
        ));
    }
}
