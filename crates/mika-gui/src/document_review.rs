//! One-off local inspection. Only the native picker supplies names. The
//! webview receives a bounded table of contents and no extracted passages.
use crate::{app::Ctx, strings::tr};
use mika_core::{
    document_scope::{DocumentPick, DocumentScope},
    work_order::{current, Outcome, Stamp},
};
use mika_tools::document_probe::{probe_document, Limits, ReadCoverage};
use parking_lot::Mutex;
use std::sync::Arc;

#[derive(Default)]
pub struct Review(Mutex<Option<Stamp>>);

struct Active<'a>(&'a Review);
impl Drop for Active<'_> {
    fn drop(&mut self) {
        self.0 .0.lock().take();
    }
}

#[derive(serde::Serialize)]
pub struct Summary {
    #[serde(flatten)]
    report: ReadCoverage,
    total_parts: usize,
    units: usize,
}

#[tauri::command]
pub fn cancel_document_review(
    ctx: tauri::State<'_, Arc<Ctx>>,
    review: tauri::State<'_, Review>,
) -> bool {
    let stamp = *review.0.lock();
    stamp.is_some_and(|s| ctx.session.orders.finish(s, Outcome::Stopped))
}

#[tauri::command]
pub async fn review_documents(
    window: tauri::WebviewWindow,
    ctx: tauri::State<'_, Arc<Ctx>>,
    review: tauri::State<'_, Review>,
) -> Result<Vec<Summary>, String> {
    let owner = window.hwnd().map(|h| h.0 as isize).unwrap_or(0);
    let title = tr("review.title");
    ctx.session
        .orders
        .local_control(&title, async {
            let order = current().ok_or_else(|| tr("review.stopped"))?;
            {
                let mut slot = review.0.lock();
                if slot.is_some() {
                    return Err(tr("review.busy"));
                }
                *slot = Some(order.stamp);
            }
            let _active = Active(&review);
            tauri::async_runtime::spawn_blocking(move || {
                let paths = crate::file_dialog::pick_documents(owner, &tr("review.title"))?;
                if paths.is_empty() {
                    return Ok(vec![]);
                }
                if paths.len() > 12 {
                    return Err(tr("review.many"));
                }
                let selected = paths.iter().cloned().map(DocumentPick::file).collect();
                let scope =
                    DocumentScope::select(order, selected).ok_or_else(|| tr("review.stopped"))?;
                let mut result = Vec::new();
                for path in paths {
                    if !scope.active() {
                        return Err(tr("review.stopped"));
                    }
                    let mut report = probe_document(&scope, &path, Limits::default()).coverage;
                    let total_parts = report.parts.len();
                    let units = report.parts.iter().map(|p| p.units).sum();
                    report.parts.truncate(100);
                    result.push(Summary {
                        report,
                        total_parts,
                        units,
                    });
                }
                if !scope.active() {
                    return Err(tr("review.stopped"));
                }
                Ok(result)
            })
            .await
            .map_err(|_| tr("review.failed"))?
        })
        .await
        .unwrap_or_else(|| Err(tr("review.stopped")))
}
