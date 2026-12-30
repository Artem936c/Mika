//! A one-use selection grant for an editor without a paired extension.
//! No source, range ID or clipboard revision leaves the local request.
use super::{wire, Failure, ProjectReviews, Target};
use crate::project_snapshot::ide_visible;
use mika_core::work_order::{WindowSource, WorkOrders};
use parking_lot::Mutex;
use serde::Serialize;
use std::{
    future::Future,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio_util::sync::CancellationToken;

#[derive(Serialize)]
pub struct Choice {
    pub token: String,
    pub title: String,
    pub process: String,
    pub pid: u32,
    pub display: [i32; 4],
}

#[derive(Serialize)]
pub struct Fragment {
    pub text: String,
    pub lines: Vec<u32>,
    pub limited: bool,
    pub disk: bool,
}

struct Offered {
    target: Target,
    choices: Vec<(String, WindowSource)>,
    until: Instant,
    stop: CancellationToken,
}

impl Drop for Offered {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

#[derive(Clone, Default)]
pub struct WindowPicker(Arc<Mutex<Option<Offered>>>);

impl WindowPicker {
    pub(super) fn offer(
        &self,
        target: Target,
        sources: impl IntoIterator<Item = WindowSource>,
    ) -> Result<Vec<Choice>, Failure> {
        let mut choices = vec![];
        let mut visible = vec![];
        for source in sources.into_iter().take(96) {
            if source.id.pid == std::process::id()
                || source.id.pid == 0
                || source.id.started == 0
                || source.id.handle == 0
                || source.process.trim().is_empty()
                || source.process.len() > 160
                || source.title.trim().is_empty()
                || source.title.len() > 600
                || [&source.title, &source.process]
                    .into_iter()
                    .any(|label| !ide_visible(label) || label.chars().any(char::is_control))
            {
                continue;
            }
            let token = wire::random_id()?;
            visible.push(Choice {
                token: token.clone(),
                title: source.title.clone(),
                process: source.process.clone(),
                pid: source.id.pid,
                display: source.display,
            });
            choices.push((token, source));
        }
        if !target.active() {
            return Err(Failure::Revoked);
        }
        *self.0.lock() = Some(Offered {
            target,
            choices,
            until: Instant::now() + Duration::from_secs(75),
            stop: CancellationToken::new(),
        });
        Ok(visible)
    }

    pub fn cancel(&self, key: u64, file: usize) {
        let mut slot = self.0.lock();
        if slot
            .as_ref()
            .is_some_and(|s| s.target.key == key && s.target.file == file)
        {
            *slot = None;
        }
    }

    pub(super) async fn capture<F, R>(
        &self,
        reviews: &ProjectReviews,
        orders: &WorkOrders,
        key: u64,
        file: usize,
        token: String,
        read: F,
    ) -> Result<Fragment, Failure>
    where
        F: FnOnce(WindowSource) -> R,
        R: Future<Output = Result<String, Failure>>,
    {
        let request = orders.queue_local();
        let (target, source, stop) = {
            let mut slot = self.0.lock();
            let offered = slot
                .as_mut()
                .filter(|s| {
                    s.target.key == key
                        && s.target.file == file
                        && s.target.active()
                        && s.until > Instant::now()
                })
                .ok_or(Failure::Expired)?;
            let (_, source) = std::mem::take(&mut offered.choices)
                .into_iter()
                .find(|(id, _)| id == &token)
                .ok_or(Failure::Expired)?;
            (offered.target.clone(), source, offered.stop.clone())
        };
        let work = async {
            let expected = target.clone();
            tokio::task::spawn_blocking(move || expected.check_disk())
                .await
                .map_err(|_| Failure::Revoked)??;
            let text = request
                .run("Выделение в редакторе", read(source))
                .await
                .ok_or(Failure::Revoked)??;
            if text.trim().is_empty() || text.chars().count() > 8000 || !ide_visible(&text) {
                return Err(Failure::Private);
            }
            let reviews = reviews.clone();
            let expected = target.clone();
            tokio::task::spawn_blocking(move || compare(&reviews, expected, text))
                .await
                .map_err(|_| Failure::Revoked)?
        };
        tokio::select! {
            biased;
            _ = stop.cancelled() => Err(Failure::Revoked),
            _ = target.closed.cancelled() => Err(Failure::Revoked),
            _ = target.scope.revoked() => Err(Failure::Revoked),
            _ = tokio::time::sleep(Duration::from_secs(8)) => Err(Failure::WindowError),
            answer = work => {
                if !target.active() || stop.is_cancelled() { return Err(Failure::Revoked); }
                answer
            }
        }
    }
}

fn compare(reviews: &ProjectReviews, target: Target, text: String) -> Result<Fragment, Failure> {
    let preview = reviews.read(target.key, target.file)?;
    let current = reviews.ide_target(target.key, target.file)?;
    if current.scope.owner() != target.scope.owner()
        || current.editor != target.editor
        || current.disk != target.disk
        || current.base != target.base
        || current.path != target.path
    {
        return Err(Failure::Changed);
    }
    let normalize = |value: &str| value.replace("\r\n", "\n").replace('\r', "\n");
    let source = normalize(&preview.text);
    let needle = normalize(&text);
    let mut lines = vec![];
    let mut limited = preview.truncated;
    let mut line = 1;
    let mut offset = 0;
    for (index, _) in source.match_indices(&needle) {
        line += source[offset..index].matches('\n').count() as u32;
        offset = index;
        if lines.last() == Some(&line) {
            continue;
        }
        if lines.len() == 8 {
            limited = true;
            break;
        }
        lines.push(line);
    }
    Ok(Fragment {
        text,
        lines,
        limited,
        disk: current.editor.is_none() && current.base == current.disk,
    })
}
