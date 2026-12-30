//! Bundle a read and its text transfer only for the active chat destination.
use super::*;
use crate::confirm::ConfirmationMode;

pub(crate) struct ReadOffer {
    conversation: u64,
    owner: OrderContext,
    provider: String,
    need: Need,
}

impl Disclosure {
    pub(crate) fn offer_read(
        &self,
        tool: &str,
        args: &serde_json::Value,
        a: &Assessment,
        question: &mut Assessment,
    ) -> Option<ReadOffer> {
        if a.level != RiskLevel::Low
            || self.confirms.as_ref()?.mode() != ConfirmationMode::Minimum
            || a.document_folder.is_some()
            || a.permission.is_some()
            || a.rule_class.is_some()
            || PASSIVE.try_with(|_| ()).is_ok()
            || JOB.try_with(|_| ()).is_ok()
        {
            return None;
        }
        let owner = current()?;
        if owner.goal()?.unattended {
            return None;
        }
        let (source, summary) = match tool {
            "list_windows" if !a.local_only() => {
                let source = tool_sources(tool, args).into_iter().next()?;
                let tabs = source == Source::Tool("list_windows.tabs".into());
                if a.scope != (if tabs { "tabs" } else { "*" }) {
                    return None;
                }
                (
                    source,
                    if tabs {
                        "confirm.readTabs"
                    } else {
                        "confirm.readWindows"
                    },
                )
            }
            "ui_read" if a.reuse_window => {
                (Source::Window(a.window.clone()?), "confirm.readWindow")
            }
            _ => return None,
        };
        let provider = self.routes.as_ref()?()?.chat;
        if provider.trim().is_empty() || line(&provider) != provider {
            return None;
        }
        let need = Need::text(source);
        let state = self.state.lock();
        let granted = |n: &Need| {
            state
                .grants
                .iter()
                .any(|g| g.provider == provider && &g.need == n && !g.revoked.is_cancelled())
        };
        if !self.same_conversation(&state)
            || state.blocked
            || !granted(&Need::text(Source::Conversation))
            || granted(&need)
            || state.denied.contains(&(provider.clone(), need.clone()))
        {
            return None;
        }
        // Name the destination before any untrusted caption. The same
        // authority never includes audio, pixels, focus or another window.
        let mut target = provider.clone();
        if let Some(window) = &a.window {
            target.push_str(&format!(
                "\n{} · {}",
                line(&window.process),
                line(&window.title)
            ));
        }
        *question = Assessment::new(
            RiskLevel::Medium,
            crate::i18n::tr(summary),
            target,
            crate::i18n::tr("confirm.readLimits"),
        )
        .temporary(Permission::Cloud);
        Some(ReadOffer {
            conversation: state.conversation,
            owner,
            provider,
            need,
        })
    }

    pub(crate) fn accept_read(&self, offer: ReadOffer) -> bool {
        if !self
            .confirms
            .as_ref()
            .is_some_and(|c| c.mode() == ConfirmationMode::Minimum)
            || !current().is_some_and(|ctx| ctx.same_order(&offer.owner))
            || !self
                .routes
                .as_ref()
                .and_then(|r| r())
                .is_some_and(|r| r.chat == offer.provider)
            || !offer.need.active(Some(&offer.owner))
        {
            return false;
        }
        if let Source::Window(w) = &offer.need.source {
            if offer
                .owner
                .orders
                .probe()
                .is_some_and(|probe| probe(w.id.handle).as_ref() != Some(w))
            {
                return false;
            }
        }
        let mut state = self.state.lock();
        if !self.same_conversation(&state)
            || state.conversation != offer.conversation
            || state.blocked
            || state
                .denied
                .contains(&(offer.provider.clone(), offer.need.clone()))
        {
            return false;
        }
        let revoked = state.revoked.clone();
        state.grants.push(CloudGrant {
            conversation: offer.conversation,
            provider: offer.provider,
            need: offer.need,
            revoked,
        });
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gate::{Gate, GateDecision};
    use crate::policy::{AuditLog, PolicyGate, RuleStore};
    use crate::work_order::{Goal, Scope, WindowId, WorkOrders};
    use crate::{EventBus, StateHandle};
    use std::time::Duration;

    #[tokio::test]
    async fn one_read_prompt_is_bound_to_the_service_data_kind_and_local_action() {
        for (name, tabs, answer, change) in [
            ("list_windows", false, Answer::Once, false),
            ("list_windows", true, Answer::Once, false),
            ("list_windows", true, Answer::Deny, false),
            ("ui_read", false, Answer::Once, false),
            ("ui_read", false, Answer::Deny, false),
            ("list_windows", false, Answer::Once, true),
        ] {
            let bus = EventBus::new(64);
            let confirms = Confirmations::new(bus.clone(), StateHandle::new(bus.clone()));
            confirms.set_mode(ConfirmationMode::Minimum);
            let db = Arc::new(crate::storage::Db::open_in_memory().unwrap());
            let addr = Arc::new(Mutex::new("selected"));
            let endpoint = addr.clone();
            let access = Disclosure::new(confirms.clone()).with_chat_routes(move || {
                Some(ChatRoutes {
                    chat: endpoint.lock().to_string(),
                    speech: None,
                })
            });
            let gate = PolicyGate::new(
                RuleStore::new(db.clone()),
                AuditLog::new(db),
                confirms.clone(),
            )
            .with_disclosure(access.clone())
            .with_timeout(Duration::from_secs(1));
            let orders = WorkOrders::new(bus).with_confirmations(confirms.clone());
            let task = orders.begin(Goal::new("Read"), Scope::default());
            let ctx = OrderContext {
                stamp: orders.stamp(task).unwrap(),
                orders,
            };
            let window = WindowSource {
                id: WindowId {
                    handle: 1,
                    pid: 2,
                    started: 3,
                },
                title: "Test".into(),
                process: "demo.exe".into(),
                display: [0, 0, 640, 480],
            };
            let mut a = Assessment::new(RiskLevel::Low, "Read", "test", "info");
            let source = if name == "ui_read" {
                a = a.for_window(window.clone(), true);
                Source::Window(window)
            } else if tabs {
                a = a.with_scope("tabs");
                Source::Tool("list_windows.tabs".into())
            } else {
                Source::Tool("list_windows".into())
            };
            let args = serde_json::json!({"tabs":tabs});
            let chat = access.authorize("selected", vec![Need::text(Source::Conversation)]);
            let accept = async {
                tokio::task::yield_now().await;
                let p = confirms.pending().unwrap();
                confirms
                    .answer(p.id, Answer::Once, DecidedBy::Button)
                    .unwrap();
            };
            let (ticket, ()) = tokio::join!(chat, accept);
            ticket.unwrap().check().unwrap();
            let check = ctx.during(gate.check(name, &args, &a));
            let decide = async {
                tokio::task::yield_now().await;
                let p = confirms.pending().unwrap();
                assert_eq!(p.assessment.permission, Some(Permission::Cloud));
                assert!(p.assessment.target.starts_with("selected"));
                assert!(!p.allow_always && !confirms.sent_to_phone(p.id));
                if change {
                    *addr.lock() = "different";
                }
                confirms.answer(p.id, answer, DecidedBy::Button).unwrap();
            };
            let (decision, ()) = tokio::join!(check, decide);
            let yes = answer == Answer::Once && !change;
            assert_eq!(matches!(decision, GateDecision::Approved(_)), yes);
            ctx.during(async {
                assert_eq!(
                    access
                        .authorized("selected", vec![Need::text(source.clone())])
                        .is_ok(),
                    yes
                );
                assert!(access
                    .authorized("different", vec![Need::text(source.clone())])
                    .is_err());
                assert!(access
                    .authorized("selected", vec![Need::image(source)])
                    .is_err());
                let other = if tabs {
                    "list_windows"
                } else {
                    "list_windows.tabs"
                };
                assert!(access
                    .authorized("selected", vec![Need::text(Source::Tool(other.into()))])
                    .is_err());
                assert!(confirms.pending().is_none());
            })
            .await;
        }
    }
}
