//! Adapter boundary for Inbox. Notification titles are never fed to a
//! provider. Read only the exact message from the selected account / folder.
//! A provider must re-observe the account and parent on the returned item.
use mika_core::{
    widget_access::{Binding, SourceDecision, SourceKey},
    work_order::WorkOrders,
};
use std::future::Future;

#[derive(Clone, PartialEq, Eq)]
enum Item {
    Telegram(i64),
    Outlook(String),
}

#[derive(Clone, PartialEq, Eq)]
pub struct Route {
    source: SourceKey,
    item: Item,
}

impl Route {
    pub(crate) fn mail_id(&self) -> Option<&str> {
        match &self.item {
            Item::Outlook(v) => Some(v),
            _ => None,
        }
    }
    pub(crate) fn telegram_id(&self) -> Option<i64> {
        match self.item {
            Item::Telegram(v) => Some(v),
            _ => None,
        }
    }
    pub(crate) fn belongs_to(&self, source: &SourceKey) -> bool {
        self.source == *source
    }
    pub fn telegram(account: i64, chat: i64, message: i64) -> Option<Self> {
        if message == 0 {
            return None;
        }
        Some(Self {
            source: SourceKey::telegram(account, chat)?,
            item: Item::Telegram(message),
        })
    }

    pub fn outlook(mailbox: &str, folder: &str, message: &str) -> Option<Self> {
        if message.is_empty()
            || message.len() > 1024
            || message.chars().any(|c| c.is_whitespace() || c.is_control())
        {
            return None;
        }
        Some(Self {
            source: SourceKey::outlook(mailbox, folder)?,
            item: Item::Outlook(message.to_owned()),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Denial {
    SelectAgain,
    Mismatch,
    Expired,
    Unavailable,
}

fn check(orders: &WorkOrders, binding: Binding, route: Option<&Route>) -> Result<(), Denial> {
    match orders.authorize_source(binding, route.map(|r| &r.source)) {
        SourceDecision::Allow => Ok(()),
        SourceDecision::Expired => Err(Denial::Expired),
        SourceDecision::SelectAgain => Err(Denial::SelectAgain),
        SourceDecision::Mismatch => Err(Denial::Mismatch),
    }
}

/// The closure must open the body lazily. Consumers request a new check on
/// every refresh rather than retaining returned content as a reusable grant.
pub async fn read_verified<T, F: Future<Output = Option<(Route, T)>>>(
    orders: &WorkOrders,
    binding: Binding,
    route: Option<&Route>,
    fetch: impl FnOnce() -> F,
) -> Result<T, Denial> {
    check(orders, binding, route)?;
    let stop = orders.source_lifetime(binding).ok_or(Denial::Expired)?;
    let response = tokio::select! {
        biased;
        _ = stop.cancelled() => return Err(Denial::Expired),
        result = async {fetch().await} => result,
    };
    check(orders, binding, route)?;
    let (observed, body) = response.ok_or(Denial::Unavailable)?;
    if Some(&observed) != route {
        return Err(Denial::Mismatch);
    }
    Ok(body)
}

#[cfg(test)]
mod tests {
    use super::*;
    use async_trait::async_trait;
    use mika_core::{
        gate::{Approval, Gate, GateDecision},
        policy::gate::request_inbox_source,
        tools::{Assessment, Permission},
        work_order::{Goal, OrderContext, Scope},
        EventBus,
    };
    use serde_json::Value;
    use std::cell::Cell;

    struct Select;
    #[async_trait]
    impl Gate for Select {
        async fn check(&self, tool: &str, args: &Value, a: &Assessment) -> GateDecision {
            assert!(args.is_null());
            assert!(a.ephemeral && a.permission == Some(Permission::Inbox));
            assert_eq!(tool, "inbox_read");
            GateDecision::Approved(Approval::for_tests())
        }
    }

    async fn allow(orders: &WorkOrders, source: SourceKey) -> Binding {
        let id = orders.begin(Goal::new("Проверь входящие"), Scope::default());
        let ctx = OrderContext {
            orders: orders.clone(),
            stamp: orders.stamp(id).unwrap(),
        };
        ctx.during(request_inbox_source(
            &Select,
            source,
            "Учебная запись",
            "Релиз",
        ))
        .await
        .unwrap()
    }

    #[tokio::test]
    async fn matching_titles_do_not_open_message_bodies() {
        let orders = WorkOrders::new(EventBus::new(20));
        let reads = Cell::new(0);
        for (expected, wrong) in [
            (
                Route::telegram(5, 17, 90).unwrap(),
                Route::telegram(6, 17, 90).unwrap(),
            ),
            (
                Route::telegram(5, 17, 90).unwrap(),
                Route::telegram(5, 71, 90).unwrap(),
            ),
            (
                Route::outlook("box", "release-1", "M").unwrap(),
                Route::outlook("box", "release-2", "M").unwrap(),
            ),
            (
                Route::outlook("box", "release-1", "M").unwrap(),
                Route::outlook("other", "release-1", "M").unwrap(),
            ),
        ] {
            let key = allow(&orders, expected.source.clone()).await;
            let body = || {
                reads.set(reads.get() + 1);
                async { Some((expected.clone(), "документ")) }
            };
            let before = reads.get();
            assert_eq!(
                read_verified(&orders, key, None, body).await,
                Err(Denial::SelectAgain)
            );
            assert_eq!(
                read_verified(&orders, key, Some(&wrong), body).await,
                Err(Denial::Mismatch)
            );
            assert_eq!(reads.get(), before);
            assert_eq!(
                read_verified(&orders, key, Some(&expected), body).await,
                Ok("документ")
            );
            assert_eq!(reads.get(), before + 1);
            assert!(orders.revoke_widget(key));
            assert_eq!(
                read_verified(&orders, key, Some(&expected), body).await,
                Err(Denial::Expired)
            );
            assert_eq!(reads.get(), before + 1);
        }
        assert!(Route::telegram(5, 17, 0).is_none());
        assert!(Route::outlook("box", "release", "").is_none());
    }

    #[tokio::test]
    async fn withdrawal_interrupts_a_pending_adapter() {
        let orders = WorkOrders::new(EventBus::new(20));
        let route = Route::telegram(23, -102, 41).unwrap();
        let grant = allow(&orders, route.source.clone()).await;
        let read = read_verified(&orders, grant, Some(&route), || async {
            orders.revoke_widget(grant);
            std::future::pending::<Option<(Route, ())>>().await
        });
        assert_eq!(
            tokio::time::timeout(std::time::Duration::from_secs(1), read)
                .await
                .unwrap(),
            Err(Denial::Expired)
        );
    }

    #[tokio::test]
    async fn moved_message_and_revocation_during_read_discard_the_payload() {
        let orders = WorkOrders::new(EventBus::new(20));
        let expected = Route::outlook("box", "release-1", "M").unwrap();
        let key = allow(&orders, expected.source.clone()).await;
        for moved in [
            Route::outlook("box", "release-2", "M").unwrap(),
            Route::outlook("box", "release-1", "N").unwrap(),
        ] {
            let got = read_verified(&orders, key, Some(&expected), || async {
                Some((moved, "скрыто"))
            })
            .await;
            assert_eq!(got, Err(Denial::Mismatch));
        }
        let got = read_verified(&orders, key, Some(&expected), || async {
            assert!(orders.revoke_widget(key));
            Some((expected.clone(), "скрыто"))
        })
        .await;
        assert_eq!(got, Err(Denial::Expired));
    }
}
