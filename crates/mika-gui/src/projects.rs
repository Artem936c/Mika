//! The one-off project viewer. The only frontend inputs are session and
//! file numbers, and whether to prompt for excluded folders as well.
use crate::{app::Ctx, strings::tr};
use mika_tools::{
    project_snapshot::{Overview, Preview, ProjectReviews, Reason},
    win::pick_project_roots,
};
use std::sync::Arc;

pub(super) fn permitted(window: &tauri::WebviewWindow, ctx: &Ctx) -> bool {
    window.label() == "island" && !ctx.config.lock().voice.on_call
}

#[tauri::command]
pub async fn review_project(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
    exclude: bool,
) -> Result<Option<Overview>, Reason> {
    if !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let result = reviews
        .open(ctx.session.orders.clone(), key, move || {
            let roots =
                pick_project_roots(owner, tr("project.pick")).map_err(|_| Reason::InvalidRoot)?;
            if roots.is_empty() {
                return Ok(None);
            }
            let skipped = if exclude {
                if !mika_core::work_order::current().is_some_and(|order| order.claim_control()) {
                    return Err(Reason::Revoked);
                }
                let paths = pick_project_roots(owner, tr("project.pick_excluded"))
                    .map_err(|_| Reason::InvalidRoot)?;
                // Cancelling an exclusion must never widen the selection.
                if paths.is_empty() {
                    return Ok(None);
                }
                paths
            } else {
                vec![]
            };
            Ok(Some((roots, skipped)))
        })
        .await?;
    if !permitted(&window, &ctx) {
        reviews.close(key).await?;
        return Err(Reason::Revoked);
    }
    Ok(result)
}

#[tauri::command]
pub async fn project_is_open(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
) -> Result<bool, Reason> {
    if !permitted(&window, &ctx) {
        return Ok(false);
    }
    let reviews = reviews.inner().clone();
    let active = tauri::async_runtime::spawn_blocking(move || reviews.is_open(key))
        .await
        .map_err(|_| Reason::Unreadable)?;
    Ok(active && permitted(&window, &ctx))
}

#[tauri::command]
pub async fn project_excerpt(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
    file: usize,
) -> Result<Preview, Reason> {
    if !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    let reviews = reviews.inner().clone();
    let result = tauri::async_runtime::spawn_blocking(move || reviews.read(key, file))
        .await
        .map_err(|_| Reason::Unreadable)?;
    if !permitted(&window, &ctx) {
        return Err(Reason::Revoked);
    }
    result
}

#[tauri::command]
pub async fn close_project(
    window: tauri::WebviewWindow,
    reviews: tauri::State<'_, ProjectReviews>,
    key: u64,
) -> Result<bool, Reason> {
    if window.label() != "island" {
        return Err(Reason::Revoked);
    }
    reviews.close(key).await
}
