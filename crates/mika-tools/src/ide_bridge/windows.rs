//! The owner brings the selected window forward. No fallback here may obtain
//! focus, synthesize a shortcut, capture pixels or return a paste handle.
use super::{Choice, Failure, Fragment, ProjectReviews, WindowPicker};
use crate::{direct::Direct, observation, ToolEnv};
use mika_core::work_order::WorkOrders;

impl WindowPicker {
    pub fn list(
        &self,
        reviews: &ProjectReviews,
        env: &ToolEnv,
        key: u64,
        file: usize,
    ) -> Result<Vec<Choice>, Failure> {
        let target = reviews.ide_target(key, file)?;
        let own = crate::own_process();
        let windows = &*env.windows;
        let sources = windows
            .list()
            .into_iter()
            .take(96)
            .filter(|w| !w.process.eq_ignore_ascii_case(&own))
            .filter_map(|info| observation::select(windows, &info).ok());
        self.offer(target, sources)
    }

    pub async fn inspect(
        &self,
        reviews: &ProjectReviews,
        orders: &WorkOrders,
        direct: &Direct,
        key: u64,
        file: usize,
        token: String,
    ) -> Result<Fragment, Failure> {
        self.capture(reviews, orders, key, file, token, |source| async move {
            if direct.selection_target().as_ref() != Ok(&source) {
                return Err(Failure::WindowError);
            }
            let range = direct
                .read_selection(source.clone())
                .await
                .map_err(|_| Failure::WindowError)?;
            if range.source != source || direct.selection_target().as_ref() != Ok(&source) {
                return Err(Failure::WindowError);
            }
            Ok(range.text)
        })
        .await
    }
}
