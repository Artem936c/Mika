//! The native list owns identities and pane handles. A webview can only
//! refer to a numbered item in this particular worker's current list.
use super::{control::Live, *};
use crate::{
    observation, papers,
    sys::Windows,
    win::document_editor::{Apartment, Native, Target},
};
use mika_core::work_order::{VisualOrder, WindowSource};
use std::{path::Path, sync::Arc};

#[derive(Clone, Serialize)]
pub struct Candidate {
    pub slot: usize,
    pub app: App,
    pub release: Option<String>,
    pub title: String,
    pub bounds: [i32; 4],
    pub issue: Option<Error>,
}
struct Item {
    view: Candidate,
    source: WindowSource,
    target: Result<Target>,
}
pub struct Editors {
    live: Option<Live<Native>>,
    windows: Arc<dyn Windows>,
    items: Vec<Item>,
    handle: u64,
    // Last to drop. Every COM reference above is released before teardown.
    _apartment: Apartment,
}

fn canonical(mut source: WindowSource) -> WindowSource {
    // Only Notepad's native unsaved marker may change after insertion.
    // The PID, process birth time and exact child HWND stay pinned.
    if App::named(&source.process) == Some(App::Notepad) && source.title.starts_with('*') {
        source.title.remove(0);
    }
    source
}

impl Editors {
    pub(crate) fn list(windows: Arc<dyn Windows>) -> Result<Self> {
        let apartment = Apartment::enter()?;
        let mut items = Vec::new();
        for window in windows.list().into_iter().take(512) {
            let Some(app) = App::named(&window.process) else {
                continue;
            };
            let Ok(source) = observation::select(&*windows, &window) else {
                continue;
            };
            let Some(rect) = windows.surface(window.id) else {
                continue;
            };
            let source = canonical(source);
            if source.title.trim().is_empty()
                || source.title.chars().count() > 240
                || source.title.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
            {
                continue;
            }
            let target = Target::probe(&source);
            let view = Candidate {
                slot: items.len(),
                app,
                release: target.as_ref().ok().map(|t| t.release.clone()),
                title: source.title.clone(),
                bounds: [rect.x, rect.y, rect.w, rect.h],
                issue: target.as_ref().err().copied(),
            };
            items.push(Item {
                view,
                source,
                target,
            });
            if items.len() >= 24 {
                break;
            }
        }
        Ok(Self {
            live: None,
            windows,
            items,
            handle: 0,
            _apartment: apartment,
        })
    }
    pub fn choices(&self) -> Vec<Candidate> {
        self.items.iter().map(|i| i.view.clone()).collect()
    }
    pub fn active(&self) -> bool {
        self.live.as_ref().is_none_or(Live::active)
    }
    pub fn choose(
        &mut self,
        slot: usize,
        order: VisualOrder,
        enabled: &dyn Fn() -> bool,
    ) -> Result<View> {
        if self.live.is_some() {
            return Err(Error::Stale);
        }
        let selected = self.items.get(slot).ok_or(Error::Stale)?;
        let target = selected.target.as_ref().map_err(|e| *e)?;
        let source = &selected.source;
        let handle = source.id.handle;
        let probe = || observation::probe(&*self.windows, handle).map(canonical);
        let live = Live::open(order, source.clone(), &probe, enabled, || {
            Native::attach(source, target)
        })?;
        let view = live.view();
        self.items.clear();
        self.handle = handle;
        self.live = Some(live);
        Ok(view)
    }
    pub fn step(&mut self, revision: u64, step: Step, enabled: &dyn Fn() -> bool) -> Result<View> {
        let probe = || observation::probe(&*self.windows, self.handle).map(canonical);
        let writing = matches!(step, Step::Insert { .. });
        let before = writing.then(|| self.windows.foreground().map(|w| w.id));
        let mut view = self
            .live
            .as_mut()
            .ok_or(Error::Stale)?
            .step(revision, step, &probe, enabled)?;
        if let Some(front) = before {
            view.focus_changed = self.windows.foreground().map(|w| w.id) != front;
        }
        Ok(view)
    }
    pub fn check_fragment(&self, revision: u64, fragment: Fragment) -> Result<()> {
        self.live
            .as_ref()
            .ok_or(Error::Stale)?
            .fragment(revision, fragment)
            .map(|_| ())
    }
    pub fn save(
        &self,
        revision: u64,
        fragment: Fragment,
        path: &Path,
        enabled: &dyn Fn() -> bool,
    ) -> Result<papers::Saved> {
        self.live
            .as_ref()
            .ok_or(Error::Stale)?
            .save(revision, fragment, path, enabled)
    }
    pub fn finish(mut self, success: bool) {
        if let Some(live) = self.live.take() {
            live.finish(success)
        }
    }
}
