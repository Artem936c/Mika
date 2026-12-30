//! The lifetime of an isolated project copy is one explicit task.
use crate::{
    policy::paths::project_path,
    work_order::{OrderContext, Stamp},
};
use std::path::{Path, PathBuf};
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProjectAccess {
    InspectCopy,
}

#[derive(Clone)]
pub struct ProjectScope {
    owner: Stamp,
    roots: Vec<PathBuf>,
    excluded: Vec<PathBuf>,
    stop: CancellationToken,
}

fn under(child: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let child = child.to_string_lossy().to_lowercase();
        let root = root.to_string_lossy().to_lowercase();
        Path::new(&child).starts_with(Path::new(&root))
    }
    #[cfg(not(windows))]
    child.starts_with(root)
}

impl ProjectScope {
    pub(crate) fn select(
        ctx: OrderContext,
        roots: Vec<PathBuf>,
        excluded: Vec<PathBuf>,
    ) -> Option<Self> {
        if roots.is_empty()
            || roots.len() > 8
            || excluded.len() > 128
            || roots.iter().any(|p| !project_path(p))
        {
            return None;
        }
        for (i, root) in roots.iter().enumerate() {
            if roots[..i].iter().any(|p| under(p, root) || under(root, p)) {
                return None;
            }
        }
        if excluded.iter().any(|p| {
            !project_path(p) || !roots.iter().any(|root| under(p, root) && !under(root, p))
        }) {
            return None;
        }
        if !ctx.claim_control() {
            return None;
        }
        let stop = ctx
            .orders
            .state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(ctx.stamp))?
            .revision
            .child_token();
        Some(Self {
            owner: ctx.stamp,
            roots,
            excluded,
            stop,
        })
    }
    pub fn owner(&self) -> Stamp {
        self.owner
    }
    pub fn access(&self) -> ProjectAccess {
        ProjectAccess::InspectCopy
    }
    pub fn roots(&self) -> &[PathBuf] {
        &self.roots
    }
    pub fn excluded(&self) -> &[PathBuf] {
        &self.excluded
    }
    pub fn active(&self) -> bool {
        !self.stop.is_cancelled()
    }
    /// Wake in-flight local adapters immediately on pause or task revocation.
    pub async fn revoked(&self) {
        self.stop.cancelled().await;
    }
    pub fn revoke(&self) {
        self.stop.cancel();
    }
    pub fn permits(&self, path: &Path) -> bool {
        self.active()
            && project_path(path)
            && self.roots.iter().any(|r| path.starts_with(r))
            && !self.excluded.iter().any(|p| under(path, p))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        policy::gate::selected_project,
        work_order::{Goal, OrderContext, Scope, WorkOrders},
        EventBus,
    };
    use std::path::PathBuf;
    fn current() -> OrderContext {
        let orders = WorkOrders::new(EventBus::new(32));
        let id = orders.begin(Goal::new("Посмотри проект в копии"), Scope::default());
        OrderContext {
            stamp: orders.stamp(id).unwrap(),
            orders,
        }
    }

    #[test]
    fn project_selection_has_exact_roots_and_no_shell_or_network_rights() {
        let c = current();
        let tmp = std::env::temp_dir();
        let chosen = tmp.join("left").join("Mika");
        let denied = tmp.join("right").join("Mika");
        let excluded = chosen.join("private");
        let grant =
            selected_project(c.clone(), vec![chosen.clone()], vec![excluded.clone()]).unwrap();
        assert_eq!(grant.roots(), std::slice::from_ref(&chosen));
        assert_eq!(grant.owner(), c.stamp);
        assert_eq!(grant.access(), ProjectAccess::InspectCopy);
        assert!(grant.permits(&chosen.join("src/lib.rs")));
        for invalid in [
            denied.join("src/lib.rs"),
            excluded.join("src/lib.rs"),
            chosen.join("src/../private/data"),
            chosen.join("file.rs:other"),
            chosen.join("folder\\..\\private"),
            chosen.join("app. "),
            chosen.join("PRN.txt"),
            chosen.join("src/COM1.LOG"),
            chosen.join("bad\u{202e}name"),
        ] {
            assert!(!grant.permits(&invalid), "{invalid:?}");
        }
        for root in [
            PathBuf::from("relative"),
            chosen.join("../Mika"),
            tmp.ancestors().last().unwrap().to_owned(),
        ] {
            assert!(selected_project(c.clone(), vec![root], vec![]).is_none());
        }
        assert!(selected_project(
            c.clone(),
            vec![chosen.clone(), chosen.join("nested")],
            vec![]
        )
        .is_none());
        assert!(selected_project(c.clone(), vec![chosen.clone()], vec![denied]).is_none());
        c.orders.stop_control();
        assert!(!grant.permits(&chosen.join("src/lib.rs")));
        assert!(!grant.active());
        assert!(!current().orders.active().is_empty());
        assert!(!grant.active());
    }
}
