//! A direct, user-selected local instruction. This endpoint accepts no paths,
//! shell text, patch bytes, remote URLs, push flags or editor buffer IDs.
use crate::{app::Ctx, projects::permitted};
use mika_tools::{
    project_apply::{Catalog, ChangePreview, ChangeReceipt, Selection},
    project_snapshot::{ProjectReviews, Reason},
};
use std::sync::Arc;

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Catalog {
        profile: usize,
    },
    Preview {
        selection: Selection,
    },
    Execute {
        ticket: String,
        instruction: Selection,
    },
    Undo {
        ticket: String,
    },
    Stop {
        ticket: String,
    },
}

#[derive(serde::Serialize)]
#[serde(untagged)]
pub enum Reply {
    Catalog(Box<Catalog>),
    Preview(Box<ChangePreview>),
    Receipt(Box<ChangeReceipt>),
    Accepted(bool),
}

#[tauri::command]
pub async fn project_changes(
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
    let privacy = ctx.inner().clone();
    let reply = tauri::async_runtime::spawn_blocking(move || {
        let revoked = || privacy.config.lock().voice.on_call;
        if !stopping && revoked() {
            return Err(Reason::Revoked);
        }
        match request {
            Request::Catalog { profile } => reviews
                .change_catalog(key, profile)
                .map(|v| Reply::Catalog(Box::new(v))),
            Request::Preview { selection } => reviews
                .prepare_changes(key, selection)
                .map(|v| Reply::Preview(Box::new(v))),
            Request::Execute {
                ticket,
                instruction,
            } if ticket.len() == 64 => reviews
                .execute_changes(key, &ticket, instruction, revoked)
                .map(|v| Reply::Receipt(Box::new(v))),
            Request::Undo { ticket } if ticket.len() == 64 => reviews
                .undo_changes(key, &ticket)
                .map(|()| Reply::Accepted(true)),
            Request::Stop { ticket } if ticket.len() == 64 => {
                reviews.stop_changes(key, &ticket).map(Reply::Accepted)
            }
            _ => Err(Reason::Unapproved),
        }
    })
    .await
    .map_err(|_| Reason::Unconfirmed)?;
    if !stopping && !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    reply
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn changes_bridge_requires_a_complete_local_instruction() {
        let selection = serde_json::json!({"profile":0,"changes":["fix"],"write":true,"branch":null,"create_branch":false,"message":null});
        assert!(matches!(
            serde_json::from_value::<Request>(
                serde_json::json!({"action":"preview","selection":selection})
            ),
            Ok(Request::Preview { .. })
        ));
        for value in [
            serde_json::json!({"action":"execute","ticket":"a","approved":true}),
            serde_json::json!({"action":"execute","ticket":"a","instruction":selection,"push":true}),
            serde_json::json!({"action":"preview","selection":{"profile":0,"changes":["fix"],"write":true,"create_branch":false,"path":"outside"}}),
            serde_json::json!({"action":"execute","ticket":"a","instruction":{"profile":0,"changes":["fix"],"approved":true}}),
            serde_json::json!({"action":"stop","pid":1}),
            serde_json::json!({"action":"undo","ticket":"a","branch":"main"}),
        ] {
            assert!(serde_json::from_value::<Request>(value).is_err());
        }
    }
}
