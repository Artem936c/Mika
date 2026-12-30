//! A proof belongs to one continuous "finished" reading. Capture the
//! ticket before opening the file picker. A changed, later identical
//! indicator cannot use the older ticket.
use super::*;
use std::fs::{File, OpenOptions};
use std::path::Path;
use std::time::SystemTime;
pub(super) struct Export {
    opened: SystemTime,
    finished: Vec<Reading>,
    identity: Arc<()>,
    verified: bool,
}
impl Default for Export {
    fn default() -> Self {
        Self {
            opened: SystemTime::now(),
            finished: vec![],
            identity: Arc::new(()),
            verified: false,
        }
    }
}
impl Export {
    pub(super) fn track(&mut self, view: &View, action: Command) {
        let values = match view {
            View::Reading(v) => std::slice::from_ref(v),
            View::Combined { values, missing } if missing.is_empty() => values.as_slice(),
            _ => &[],
        };
        let complete = values.contains(&Reading::Status(Stage::Finished))
            && values.iter().all(|v| match v {
                Reading::Percent(n) => *n == 100,
                Reading::Seconds(n) => *n == 0,
                _ => true,
            });
        if !complete || self.finished != values || !matches!(action, Command::Sample) {
            self.identity = Arc::new(());
            self.verified = false;
            self.finished = if complete { values.to_vec() } else { vec![] };
        }
    }
}
pub struct Inspection {
    id: u64,
    identity: Arc<()>,
    opened: SystemTime,
}
pub struct Checked {
    id: u64,
    identity: Arc<()>,
    _handle: File,
}
impl Inspection {
    /// This path must originate from the user's native file picker. Keep
    /// the file open without sharing writes/deletion until revalidation.
    pub fn check(&self, path: &Path) -> Option<Checked> {
        let ext = path.extension()?.to_str()?;
        if !path.is_absolute() || path.symlink_metadata().ok()?.file_type().is_symlink() {
            return None;
        }
        let mut opts = OpenOptions::new();
        opts.read(true);
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt;
            use std::path::{Component, Prefix};
            if !matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)|Prefix::VerbatimDisk(_)))
            {
                return None;
            }
            opts.share_mode(1);
        }
        let mut file = opts.open(path).ok()?;
        let meta = file.metadata().ok()?;
        let time = meta.modified().ok()?;
        if !meta.is_file()
            || time > SystemTime::now()
            || self
                .opened
                .duration_since(time)
                .is_ok_and(|a| a > Duration::from_secs(2))
        {
            return None;
        }
        if !mika_core::widget_rules::container::complete(&mut file, ext) {
            return None;
        }
        let after = file.metadata().ok()?;
        if meta.len() != after.len() || after.modified().ok() != Some(time) {
            return None;
        }
        Some(Checked {
            id: self.id,
            identity: self.identity.clone(),
            _handle: file,
        })
    }
}
impl Slot {
    fn live(&self, id: u64) -> bool {
        self.id() == id && self.ctx.orders.field_source(self.ctx.stamp).is_some()
    }
}
impl FieldHub {
    pub fn live(&self, id: u64) -> bool {
        self.0.lock().slots.iter().any(|s| s.live(id))
    }
    pub fn inspect(&self, id: u64) -> Option<Inspection> {
        let state = self.0.lock();
        let export = &state.slots.iter().find(|s| s.live(id))?.export;
        (!export.finished.is_empty()).then(|| Inspection {
            id,
            identity: export.identity.clone(),
            opened: export.opened,
        })
    }
    pub fn verified(&self, id: u64) -> bool {
        self.0
            .lock()
            .slots
            .iter()
            .any(|s| s.live(id) && s.export.verified)
    }
    pub async fn confirm(&self, checked: Checked) -> bool {
        if matches!(self.ask(checked.id, Command::Sample).await, View::Stopped) {
            return false;
        }
        let mut state = self.0.lock();
        let Some(slot) = state.slots.iter_mut().find(|s| s.live(checked.id)) else {
            return false;
        };
        if !Arc::ptr_eq(&slot.export.identity, &checked.identity) {
            return false;
        }
        slot.export.verified = true;
        true
    }
}
