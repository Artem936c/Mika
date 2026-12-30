//! The Code page accepts a bounded description and sketch measurements.
//! Previews identify a numbered root. No source path or custom script is
//! accepted as part of the request.
use crate::{app::Ctx, projects::permitted};
use mika_core::project_brief::Brief;
use mika_tools::{
    project_preview::WebPreview,
    project_snapshot::{Overview, ProjectReviews, Reason},
};
use std::sync::Arc;

#[derive(serde::Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    Inspect {
        root: usize,
    },
    Filter {
        root: usize,
        version: String,
        approved: bool,
    },
}

#[tauri::command]
pub async fn project_draft(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
    brief: Brief,
) -> Result<Option<Overview>, Reason> {
    if !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    let result = reviews
        .open_draft(ctx.session.orders.clone(), key, brief)
        .await?;
    if !permitted(&window, &ctx) {
        reviews.close(key).await?;
        return Err(Reason::Revoked);
    }
    Ok(result)
}

#[tauri::command]
pub async fn project_preview(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
    request: Request,
) -> Result<WebPreview, Reason> {
    if !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    let reviews = reviews.inner().clone();
    let privacy = ctx.inner().clone();
    let answer = tauri::async_runtime::spawn_blocking(move || {
        if privacy.config.lock().voice.on_call {
            return Err(Reason::Revoked);
        }
        match request {
            Request::Inspect { root } => reviews.web_preview(key, root),
            Request::Filter {
                root,
                version,
                approved,
            } => reviews.web_filter(key, root, &version, approved),
        }
    })
    .await
    .map_err(|_| Reason::Unreadable)?;
    if !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    answer
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preview_bridge_cannot_choose_paths_or_executable_content() {
        for input in [
            serde_json::json!({"action":"inspect","root":0,"script":"my-script"}),
            serde_json::json!({"action":"filter","root":0,"version":"abc"}),
            serde_json::json!({"action":"filter","root":0,"version":"abc","approved":true,"path":"local"}),
        ] {
            assert!(serde_json::from_value::<Request>(input).is_err());
        }
        assert!(serde_json::from_value::<Brief>(serde_json::json!({
            "request":"List","title":"Panel","locale":"en","sketch":{"path":"owner.png"}
        }))
        .is_err());
    }
}
