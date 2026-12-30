//! Exact, local inbox bindings. Identifiers live in RAM inside a single
//! revision. An old callback cannot borrow the next binding of the same chat.
use crate::work_order::{Stamp, TaskId, WorkOrders};
use serde::Serialize;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio_util::sync::CancellationToken;

#[derive(Clone, PartialEq, Eq)]
enum Route {
    Telegram { account: i64, chat: i64 },
    Outlook { mailbox: String, folder: String },
}

/// Only authenticated adapter metadata can supply these values. Deliberately
/// no Debug, FromStr or serde implementation. Never convert a title to an ID.
#[derive(Clone, PartialEq, Eq)]
pub struct SourceKey(Route);

#[derive(Clone, Copy, Debug, Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Telegram,
    Outlook,
}

impl SourceKey {
    pub fn telegram(account: i64, chat: i64) -> Option<Self> {
        (account > 0 && chat != 0).then_some(Self(Route::Telegram { account, chat }))
    }

    pub fn outlook(mailbox: &str, folder: &str) -> Option<Self> {
        let valid = |s: &str| {
            !s.is_empty()
                && s.len() <= 1024
                && !s.chars().any(|c| c.is_whitespace() || c.is_control())
        };
        (valid(mailbox) && valid(folder)).then(|| {
            Self(Route::Outlook {
                mailbox: mailbox.to_owned(),
                folder: folder.to_owned(),
            })
        })
    }

    pub fn provider(&self) -> Provider {
        match self.0 {
            Route::Telegram { .. } => Provider::Telegram,
            Route::Outlook { .. } => Provider::Outlook,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SourceDecision {
    Allow,
    SelectAgain,
    Mismatch,
    Expired,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Binding {
    stamp: Stamp,
    serial: u64,
}

pub(crate) struct Grant {
    binding: Binding,
    source: SourceKey,
    stop: CancellationToken,
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.stop.cancel();
    }
}

/// The UI can enumerate and revoke, but cannot supply a source or forge
/// a capability. A local sequence number is never a provider identifier.
#[derive(Serialize)]
pub struct GrantView {
    pub task_id: TaskId,
    pub serial: u64,
    pub provider: Provider,
}

impl WorkOrders {
    pub(crate) fn bind_widget(&self, stamp: Stamp, source: SourceKey) -> Option<Binding> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        if !self.claim_control(stamp) {
            return None;
        }
        let mut result = None;
        self.update(stamp, |entry| {
            let list = &mut entry.scope.inbox;
            if let Some(grant) = list.iter().find(|g| g.source == source) {
                result = Some(grant.binding);
                return false;
            }
            let binding = Binding {
                stamp,
                serial: NEXT.fetch_add(1, Ordering::Relaxed),
            };
            list.push(Grant {
                binding,
                source,
                stop: entry.revision.child_token(),
            });
            result = Some(binding);
            true
        });
        result
    }

    pub fn authorize_source(
        &self,
        binding: Binding,
        observed: Option<&SourceKey>,
    ) -> SourceDecision {
        let state = self.state.lock();
        let grant = state
            .entries
            .iter()
            .find(|e| e.accepts(binding.stamp))
            .and_then(|e| e.scope.inbox.iter().find(|g| g.binding == binding));
        match (grant, observed) {
            (None, _) => SourceDecision::Expired,
            (_, None) => SourceDecision::SelectAgain,
            (Some(g), Some(key)) if &g.source == key => SourceDecision::Allow,
            _ => SourceDecision::Mismatch,
        }
    }

    /// Cancels pending adapter I/O on revoke, pause, stop or completion.
    pub fn source_lifetime(&self, binding: Binding) -> Option<CancellationToken> {
        self.state
            .lock()
            .entries
            .iter()
            .find(|e| e.accepts(binding.stamp))
            .and_then(|e| e.scope.inbox.iter().find(|g| g.binding == binding))
            .map(|g| g.stop.child_token())
    }

    pub fn widget_views(&self) -> Vec<GrantView> {
        self.state
            .lock()
            .entries
            .iter()
            .filter(|e| e.accepts(e.stamp()))
            .flat_map(|e| {
                e.scope.inbox.iter().map(|g| GrantView {
                    task_id: g.binding.stamp.task_id,
                    serial: g.binding.serial,
                    provider: g.source.provider(),
                })
            })
            .collect()
    }

    pub fn revoke_widget(&self, binding: Binding) -> bool {
        self.update(binding.stamp, |e| {
            let list = &mut e.scope.inbox;
            let size = list.len();
            list.retain(|g| g.binding != binding);
            list.len() < size
        })
    }

    pub fn revoke_widget_view(&self, task: TaskId, serial: u64) -> bool {
        self.stamp(task)
            .is_some_and(|stamp| self.revoke_widget(Binding { stamp, serial }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget_spec::WidgetTemplate;
    use crate::{
        work_order::{Goal, Outcome, Scope, WindowId},
        EventBus,
    };

    fn task(orders: &WorkOrders) -> Stamp {
        let id = orders.begin(Goal::new("Покажи входящие"), Scope::default());
        orders.stamp(id).unwrap()
    }

    #[test]
    fn widget_binding_dies_with_task() {
        let orders = WorkOrders::new(EventBus::new(24));
        let first = task(&orders);
        // Both accounts call the same chat "Алексей Новиков". Neither a
        // display name nor a row in the chat list is an account identity.
        let chat = SourceKey::telegram(10, 41).unwrap();
        let namesake = SourceKey::telegram(11, 41).unwrap();
        let mail = SourceKey::outlook("owner", "release-A").unwrap();
        let other = SourceKey::outlook("owner", "release-B").unwrap();
        let one = orders.bind_widget(first, chat.clone()).unwrap();
        let folder = orders.bind_widget(first, mail.clone()).unwrap();
        let access =
            |binding, observed: Option<&SourceKey>| orders.authorize_source(binding, observed);
        assert_eq!(access(one, None), SourceDecision::SelectAgain);
        assert_eq!(access(one, Some(&namesake)), SourceDecision::Mismatch);
        assert_eq!(access(one, Some(&chat)), SourceDecision::Allow);
        assert_eq!(access(folder, Some(&other)), SourceDecision::Mismatch);
        assert_eq!(access(folder, Some(&mail)), SourceDecision::Allow);
        assert_eq!(access(folder, Some(&chat)), SourceDecision::Mismatch);
        assert!(orders.allow_window(
            first,
            WindowId {
                handle: 11,
                pid: 11,
                started: 11
            }
        ));
        assert!(orders.pause_order(first));
        assert_eq!(access(one, Some(&chat)), SourceDecision::Expired);
        assert!(orders.widget_views().is_empty());
        let paused = orders.stamp(first.task_id).unwrap();
        assert!(orders.bind_widget(paused, mail.clone()).is_none());
        assert!(orders.cancel_order(first.task_id));
        let second = task(&orders);
        assert_eq!(access(folder, Some(&mail)), SourceDecision::Expired);
        let grant = orders.bind_widget(second, mail.clone()).unwrap();
        assert!(orders.revoke_widget(grant));
        let newer = orders.bind_widget(second, mail.clone()).unwrap();
        assert!(!orders.revoke_widget(grant));
        assert_eq!(access(grant, Some(&mail)), SourceDecision::Expired);
        assert_eq!(access(newer, Some(&mail)), SourceDecision::Allow);
        assert!(orders.finish(second, Outcome::Completed));
        assert_eq!(access(newer, Some(&mail)), SourceDecision::Expired);

        let template = WidgetTemplate::default();
        let raw = serde_json::to_string(&template).unwrap();
        assert_eq!(template, serde_json::from_str(&raw).unwrap());
        assert!(serde_json::from_str::<WidgetTemplate>(
            r#"{"content":"counter","account":"owner"}"#
        )
        .is_err());
        assert!(orders.widget_views().is_empty());
        assert!(!raw.contains("owner") && !raw.contains("release"));
    }

    #[test]
    fn widget_grants_expire_on_stop_and_never_match_incomplete_identifiers() {
        assert!(SourceKey::telegram(0, 1).is_none());
        assert!(SourceKey::telegram(1, 0).is_none());
        assert!(SourceKey::outlook("", "folder").is_none());
        assert!(SourceKey::outlook("owner", " ").is_none());
        assert!(SourceKey::outlook("owner", "A\nB").is_none());
        let orders = WorkOrders::new(EventBus::new(12));
        let source = SourceKey::telegram(23, -100013).unwrap();
        let first = task(&orders);
        let binding = orders.bind_widget(first, source.clone()).unwrap();
        assert_eq!(orders.bind_widget(first, source.clone()), Some(binding));
        assert_eq!(orders.widget_views().len(), 1);
        assert_eq!(orders.stop_control(), 1);
        assert_eq!(
            orders.authorize_source(binding, Some(&source)),
            SourceDecision::Expired
        );
        assert!(orders.widget_views().is_empty());
    }
}
