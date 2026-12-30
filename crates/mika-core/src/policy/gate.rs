//! The gate every tool call passes: rule, question, audit.

use std::sync::Arc;
use std::time::{Duration, Instant};

use async_trait::async_trait;
use serde_json::Value;

use super::{AuditLog, RuleDecision, RuleStore};
use crate::confirm::{Answer, Confirmations, DecidedBy, CONFIRM_TIMEOUT};
use crate::gate::{Approval, Gate, GateDecision};
use crate::tools::{Assessment, RiskLevel};

/// Called only after the local adapter has resolved an explicit user selection.
/// No IPC or tool accepts account or chat identifiers. The prompt shows local
/// captions while the audit target contains only the provider.
pub async fn request_inbox_source(
    gate: &dyn Gate,
    source: crate::widget_access::SourceKey,
    account: &str,
    destination: &str,
) -> Result<crate::widget_access::Binding, String> {
    use crate::widget_access::Provider;
    let readable = |s: &str| {
        !s.trim().is_empty()
            && s.chars().count() <= 100
            && !s.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
    };
    if !readable(account) || !readable(destination) {
        return Err("Выбери аккаунт и точный источник во «Входящих».".into());
    }
    let ctx = crate::work_order::current()
        .filter(|c| c.claim_control())
        .ok_or("Нет активного поручения.")?;
    let (provider, kind) = match source.provider() {
        Provider::Telegram => ("Telegram", "чат"),
        Provider::Outlook => ("Outlook", "папку"),
    };
    let prompt = Assessment::new(
        RiskLevel::Medium,
        format!("Показать во «Входящих» {kind} «{destination}» аккаунта «{account}»?"),
        provider,
        "Только чтение до паузы или конца поручения. Можно отозвать в разрешениях.",
    )
    .temporary(crate::tools::Permission::Inbox);
    match gate.check("inbox_read", &Value::Null, &prompt).await {
        GateDecision::Approved(a) if a.explicit_once() => ctx
            .orders
            .bind_widget(ctx.stamp, source)
            .ok_or_else(|| "Поручение изменилось.".into()),
        GateDecision::Denied(reason) => Err(reason),
        _ => Err("Выбери источник для текущего поручения.".into()),
    }
}

/// Only native project selection may supply the absolute root. A file
/// mentioned in a message does not call this path.
pub fn selected_project(
    order: crate::work_order::OrderContext,
    roots: Vec<std::path::PathBuf>,
    exclude: Vec<std::path::PathBuf>,
) -> Option<crate::project_scope::ProjectScope> {
    crate::project_scope::ProjectScope::select(order, roots, exclude)
}

pub struct PolicyGate {
    rules: RuleStore,
    audit: AuditLog,
    confirms: Arc<Confirmations>,
    timeout: Duration,
}

impl PolicyGate {
    pub fn new(rules: RuleStore, audit: AuditLog, confirms: Arc<Confirmations>) -> Self {
        Self {
            rules,
            audit,
            confirms,
            timeout: CONFIRM_TIMEOUT,
        }
    }

    pub fn with_timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    fn log(&self, tool: &str, a: &Assessment, decision: &str, by: DecidedBy) {
        let target = if matches!(tool, "messenger_send" | "telegram_scroll") {
            "Telegram"
        } else {
            &a.target
        };
        self.audit
            .record(tool, target, a.level, decision, by.as_str());
    }
}

#[async_trait]
impl Gate for PolicyGate {
    async fn check(&self, tool: &str, _args: &Value, a: &Assessment) -> GateDecision {
        let risk = a.level.as_str();
        let read_failed = |e: super::PolicyError| {
            log::error!("cannot read rules, the action is asked about: tool={tool} error={e}");
            None
        };
        let lookup = self.rules.find(tool, &a.scope);
        let no_rule = matches!(lookup, Ok(None));
        let mut rule = lookup.unwrap_or_else(read_failed);
        // The rule of the call's class answers when the call has none of its own.
        let mut class = "none";
        if let (None, Some(c)) = (rule, a.rule_class) {
            rule = self.rules.find_class(tool, c).unwrap_or_else(read_failed);
            if rule.is_some() {
                class = c.as_str();
            }
        }
        match rule {
            Some(RuleDecision::Deny) => {
                log::info!("action denied by a rule: tool={tool} risk={risk} class={class}");
                self.log(tool, a, "deny", DecidedBy::Rule);
                return GateDecision::Denied("запрещено правилом пользователя".into());
            }
            // High risk always asks, even if a rule slipped in.
            Some(RuleDecision::Allow) if a.level != RiskLevel::High && !a.ephemeral => {
                // The record of the call itself says `decision=rule`.
                log::debug!("action allowed by a rule: tool={tool} risk={risk} class={class}");
                self.log(tool, a, "allow", DecidedBy::Rule);
                return GateDecision::Approved(Approval::given("rule"));
            }
            _ => {}
        }

        // These built-ins only read simple settings, update this chat's
        // plan or operate reversible local controls.
        // Low risk on its own is insufficient (clipboard, files, tabs, etc.).
        let routine = match tool {
            "get_time" | "settings_get" | "task_plan" | "task_step" | "media_control"
            | "avatar_gesture" => a.scope == "*",
            "volume" => matches!(
                a.scope.as_str(),
                "get" | "set" | "up" | "down" | "mute" | "unmute"
            ),
            _ => false,
        };
        if no_rule
            && self.confirms.simplified()
            && routine
            && a.level == RiskLevel::Low
            && !a.local_only()
            && a.rule_class.is_none()
        {
            self.log(tool, a, "allow", DecidedBy::Policy);
            return GateDecision::Approved(Approval::given("routine"));
        }
        let folder = if let Some(path) = &a.document_folder {
            let Some(ctx) = crate::work_order::current().filter(|ctx| ctx.claim_control()) else {
                return GateDecision::Denied("нет активного поручения".into());
            };
            if ctx.document_folder(path).is_some() {
                self.log(tool, a, "allow_task", DecidedBy::Rule);
                return GateDecision::Approved(Approval::given("task").for_folder(Some(path)));
            }
            Some((ctx, path.clone()))
        } else {
            None
        };
        let mut question = a.clone();
        let combine_send = self.confirms.simplified()
            && matches!(tool, "messenger_send" | "telegram_scroll")
            && a.scope == "telegram"
            && a.level == RiskLevel::High
            && a.window.is_some()
            && a.ephemeral;
        let mut approval = Approval::given("asked_yes").for_folder(a.document_folder.as_ref());
        let grant = if let Some(source) = &a.window {
            let Some(ctx) = crate::work_order::current().filter(|c| c.claim_control()) else {
                return GateDecision::Denied("нет активного поручения".into());
            };
            if combine_send {
                if !ctx.orders.may_offer_focus(ctx.stamp)
                    || !matches!(
                        source.process.to_ascii_lowercase().as_str(),
                        "telegram.exe" | "ayugram.exe" | "kotatogram.exe"
                    )
                {
                    return GateDecision::Denied(
                        "Для этой отправки нет доступа к окну Telegram.".into(),
                    );
                }
                question.target = format!("{} · {}\n{}", source.process, source.title, a.target);
                question.reason = crate::i18n::tr("confirm.sendAccess");
                Some((ctx, source))
            } else if ctx.orders.source(ctx.stamp, source.id.handle).as_ref() == Some(source) {
                if a.reuse_window && a.level != RiskLevel::High {
                    self.log(tool, a, "allow_task", DecidedBy::Rule);
                    return GateDecision::Approved(Approval::given("task"));
                }
                None
            } else {
                if a.level != RiskLevel::High {
                    question.permission = Some(crate::tools::Permission::Window);
                }
                question.reason = format!(
                    "До конца поручения. Для мыши и фокуса спрошу отдельно. {}",
                    question.reason
                );
                Some((ctx, source))
            }
        } else {
            None
        };
        let asked = Instant::now();
        let (answer, by) = self.confirms.ask(tool, &question, self.timeout).await;
        if answer == Answer::Once {
            if let Some((ctx, path)) = folder {
                if !ctx.allow_document_folder(path) {
                    self.log(tool, a, "deny", by);
                    return GateDecision::Denied("поручение изменилось".into());
                }
            }
            if let Some((ctx, source)) = grant {
                if combine_send {
                    if !self.confirms.simplified()
                        || !matches!(by, DecidedBy::Button | DecidedBy::Voice | DecidedBy::Chat)
                        || !ctx.orders.may_offer_focus(ctx.stamp)
                        || ctx
                            .orders
                            .probe()
                            .is_some_and(|p| p(source.id.handle).as_ref() != Some(source))
                    {
                        self.log(tool, a, "deny", by);
                        return GateDecision::Denied(
                            "Окно Telegram или разрешения изменились.".into(),
                        );
                    }
                    approval = approval.with_input(ctx.stamp, source);
                }
                if !ctx.orders.allow_source(ctx.stamp, source.clone()) {
                    self.log(tool, a, "deny", by);
                    return GateDecision::Denied("поручение изменилось".into());
                }
            }
        }
        log::info!(
            "question answered: tool={tool} risk={risk} answer={} by={} waited_ms={}",
            answer_name(answer),
            by.as_str(),
            asked.elapsed().as_millis()
        );
        match answer {
            Answer::Once => {
                self.log(tool, a, "allow_once", by);
                GateDecision::Approved(approval)
            }
            Answer::Always if a.ephemeral => {
                self.log(tool, a, "deny", by);
                GateDecision::Denied("нужен временный доступ".into())
            }
            Answer::Always => {
                let pattern = super::always_pattern(a);
                if let Err(e) = self.rules.add(tool, pattern, RuleDecision::Allow, a.level) {
                    log::error!(
                        "cannot save the rule, the action runs this once: tool={tool} error={e}"
                    );
                }
                self.log(tool, a, "allow_always", by);
                GateDecision::Approved(Approval::given("asked_always"))
            }
            Answer::Deny => {
                self.log(tool, a, "deny", by);
                GateDecision::Denied("пользователь отклонил действие".into())
            }
            Answer::Timeout => {
                self.log(tool, a, "timeout", by);
                GateDecision::Denied("нет ответа 60 секунд, действие отклонено".into())
            }
        }
    }
}

/// The answer to a question as the journal names it.
fn answer_name(answer: Answer) -> &'static str {
    match answer {
        Answer::Once => "once",
        Answer::Always => "always",
        Answer::Deny => "deny",
        Answer::Timeout => "timeout",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::events::{Event, EventBus};
    use crate::policy::RuleClass;
    use crate::state::{AssistantState, StateHandle};
    use crate::storage::Db;

    struct Fixture {
        gate: Arc<PolicyGate>,
        confirms: Arc<Confirmations>,
        rules: RuleStore,
        audit: AuditLog,
        state: StateHandle,
        bus: EventBus,
    }

    fn fixture(timeout: Duration) -> Fixture {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let bus = EventBus::new(64);
        let state = StateHandle::new(bus.clone());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let rules = RuleStore::new(db.clone());
        let audit = AuditLog::new(db);
        let gate = Arc::new(
            PolicyGate::new(rules.clone(), audit.clone(), confirms.clone()).with_timeout(timeout),
        );
        Fixture {
            gate,
            confirms,
            rules,
            audit,
            state,
            bus,
        }
    }

    fn a(level: RiskLevel, scope: &str) -> Assessment {
        Assessment::new(level, "Сделать", scope, "причина").with_scope(scope)
    }

    #[tokio::test]
    async fn simple_mode_allows_only_reviewed_reads_and_keeps_explicit_denials() {
        let f = fixture(Duration::from_millis(4));
        f.confirms.set_simplified(true);
        for name in [
            "get_time",
            "settings_get",
            "task_plan",
            "task_step",
            "media_control",
            "avatar_gesture",
            "volume",
        ] {
            let read = a(RiskLevel::Low, if name == "volume" { "get" } else { "*" });
            let decision = f.gate.check(name, &serde_json::json!({}), &read).await;
            assert!(matches!(decision, GateDecision::Approved(a) if a.how() == "routine"));
            f.rules
                .add(name, "*", RuleDecision::Deny, RiskLevel::Low)
                .unwrap();
            let denied = f.gate.check(name, &Value::Null, &read).await;
            assert!(matches!(denied, GateDecision::Denied(_)));
        }
        let f = fixture(Duration::from_millis(4));
        f.confirms.set_simplified(true);
        for (tool, question) in [
            ("messenger_send", a(RiskLevel::High, "telegram")),
            ("settings_get", a(RiskLevel::Medium, "*")),
            ("get_time", a(RiskLevel::High, "*")),
            ("settings_set", a(RiskLevel::Low, "*")),
            ("list_windows", a(RiskLevel::Low, "tabs")),
            ("read_file", a(RiskLevel::Low, "private")),
            ("clipboard", a(RiskLevel::Low, "*")),
            ("volume", a(RiskLevel::Low, "unknown")),
            ("now_playing", a(RiskLevel::Low, "*")),
            ("mcp_demo_settings_get", a(RiskLevel::Low, "*")),
            (
                "get_time",
                a(RiskLevel::Low, "*").temporary(crate::tools::Permission::Window),
            ),
        ] {
            assert!(
                matches!(
                    f.gate.check(tool, &Value::Null, &question).await,
                    GateDecision::Denied(_)
                ),
                "{tool}"
            );
        }
        f.confirms.set_simplified(false);
        assert!(matches!(
            f.gate
                .check("get_time", &Value::Null, &a(RiskLevel::Low, "*"))
                .await,
            GateDecision::Denied(_)
        ));
    }

    /// Runs a check and answers the question with `answer` once it appears.
    async fn check_answering(
        f: &Fixture,
        level: RiskLevel,
        answer: Option<Answer>,
    ) -> GateDecision {
        let gate = f.gate.clone();
        let assessment = a(level, "x");
        let task = tokio::spawn(async move { gate.check("t", &Value::Null, &assessment).await });
        if let Some(ans) = answer {
            loop {
                if let Some(p) = f.confirms.pending() {
                    f.confirms.answer(p.id, ans, DecidedBy::Button).unwrap();
                    break;
                }
                tokio::task::yield_now().await;
            }
        }
        task.await.unwrap()
    }

    #[tokio::test]
    async fn inbox_requires_explicit_selection_and_rechecks_after_the_prompt() {
        use crate::widget_access::{SourceDecision, SourceKey};
        use crate::work_order::{Goal, OrderContext, Scope, WorkOrders};
        let f = fixture(Duration::from_secs(2));
        let orders = WorkOrders::new(f.bus.clone());
        let source = SourceKey::telegram(6, 912).unwrap();
        f.rules
            .add("inbox_read", "*", RuleDecision::Allow, RiskLevel::Low)
            .unwrap();
        for stop in [false, true] {
            let id = orders.begin(Goal::new("Покажи чат"), Scope::default());
            let ctx = OrderContext {
                orders: orders.clone(),
                stamp: orders.stamp(id).unwrap(),
            };
            let gate = f.gate.clone();
            let key = source.clone();
            let task = tokio::spawn(async move {
                ctx.during(request_inbox_source(&*gate, key, "Работа", "Анна"))
                    .await
            });
            while !task.is_finished() && f.confirms.pending().is_none() {
                tokio::task::yield_now().await;
            }
            let p = f
                .confirms
                .pending()
                .expect("a permanent rule cannot pick an inbox source");
            assert!(!p.allow_always);
            assert!(
                p.assessment.summary.contains("Работа") && p.assessment.summary.contains("Анна")
            );
            if stop {
                assert!(orders.cancel_order(id));
            }
            f.confirms
                .answer(p.id, Answer::Once, DecidedBy::Button)
                .unwrap();
            let result = task.await.unwrap();
            if stop {
                assert!(result.is_err());
            } else {
                let grant = result.unwrap();
                assert_eq!(
                    orders.authorize_source(grant, Some(&source)),
                    SourceDecision::Allow
                );
                assert!(orders.cancel_order(id));
            }
            assert!(orders.widget_views().is_empty());
        }
    }

    #[tokio::test]
    async fn telegram_combined_approval_is_local_and_cannot_be_reused_for_other_input() {
        use crate::work_order::{Goal, OrderContext, Scope, WindowId, WindowSource, WorkOrders};
        let f = fixture(Duration::from_secs(1));
        f.confirms.set_simplified(true);
        let orders = WorkOrders::new(f.bus.clone()).with_confirmations(f.confirms.clone());
        let task = orders.begin(Goal::new("Отправь сообщение"), Scope::default());
        let stamp = orders.stamp(task).unwrap();
        let ctx = OrderContext {
            orders: orders.clone(),
            stamp,
        };
        let source = WindowSource {
            id: WindowId {
                handle: 3,
                pid: 4,
                started: 5,
            },
            title: "Test account".into(),
            process: "telegram.exe".into(),
            display: [0, 0, 1920, 1080],
        };
        let other = WindowSource {
            id: WindowId {
                handle: 4,
                ..source.id
            },
            ..source.clone()
        };
        assert!(orders.allow_source(stamp, other.clone()));
        let action = a(RiskLevel::High, "telegram").for_window(source.clone(), false);
        for answer in [Answer::Deny, Answer::Once, Answer::Deny] {
            let prompt = async {
                while f.confirms.pending().is_none() {
                    tokio::task::yield_now().await;
                }
                let p = f.confirms.pending().unwrap();
                assert!(p.assessment.target.contains(&source.title));
                assert!(p.assessment.local_only() && !p.allow_always);
                assert_eq!(p.assessment.level, RiskLevel::High);
                assert!(p.assessment.permission.is_none());
                assert!(!f.confirms.sent_to_phone(p.id));
                f.confirms.answer(p.id, answer, DecidedBy::Button).unwrap();
            };
            let run = ctx.during(f.gate.check("messenger_send", &Value::Null, &action));
            let (decision, ()) = tokio::join!(run, prompt);
            if answer == Answer::Deny {
                assert!(matches!(decision, GateDecision::Denied(_)));
                assert!(orders.share(stamp, source.id).is_err());
                continue;
            }
            let GateDecision::Approved(proof) = decision else {
                panic!("explicit consent required")
            };
            assert!(orders.share(stamp, source.id).is_err());
            let late_worker = ctx
                .during(proof.for_window(Some(&source)).during(|_| async {
                    assert!(orders.share(stamp, other.id).is_err());
                    orders
                        .request_focus(stamp, source.id, "test")
                        .await
                        .unwrap();
                    let _lease = orders.share(stamp, source.id).unwrap();
                    assert_eq!(orders.input_target(stamp), Ok(Some(source.id)));
                    assert!(f.confirms.pending().is_none());
                    crate::work_order::captured(|| orders.share(stamp, source.id).is_ok())
                }))
                .await;
            assert!(!late_worker());
            assert!(orders.share(stamp, source.id).is_err());
            assert!(orders.share(stamp, other.id).is_err());
            assert!(!orders.can_access(stamp, source.id, true));
        }
        // The same handle with a changed title is no longer this selection.
        let replaced = WindowSource {
            title: "Other account".into(),
            ..source.clone()
        };
        orders.set_probe(Arc::new(move |_| Some(replaced.clone())));
        let change = async {
            while f.confirms.pending().is_none() {
                tokio::task::yield_now().await;
            }
            f.confirms
                .answer(
                    f.confirms.pending().unwrap().id,
                    Answer::Once,
                    DecidedBy::Button,
                )
                .unwrap();
        };
        let (result, ()) = tokio::join!(
            ctx.during(f.gate.check("messenger_send", &Value::Null, &action)),
            change
        );
        assert!(matches!(result, GateDecision::Denied(_)));
        assert!(orders.share(stamp, source.id).is_err());
        assert!(orders.update(stamp, |e| {
            e.scope.focus_asked = true;
            true
        }));
        assert!(matches!(
            ctx.during(f.gate.check("messenger_send", &Value::Null, &action))
                .await,
            GateDecision::Denied(_)
        ));
        assert!(f.confirms.pending().is_none());
    }

    #[tokio::test]
    async fn a_durable_rule_never_selects_a_window_or_a_new_document() {
        use crate::work_order::{Goal, OrderContext, Scope, WindowId, WindowSource, WorkOrders};
        let f = fixture(Duration::from_millis(240));
        let orders = WorkOrders::new(f.bus.clone());
        let id = orders.begin(Goal::new("покажи отчёт"), Scope::default());
        let stamp = orders.stamp(id).unwrap();
        f.rules
            .add("ui_read", "editor.exe", RuleDecision::Allow, RiskLevel::Low)
            .unwrap();
        let source = WindowSource {
            id: WindowId {
                handle: 7,
                pid: 2,
                started: 103,
            },
            title: "Отчёт".into(),
            process: "editor.exe".into(),
            display: [0, 0, 1920, 1080],
        };
        let ctx = OrderContext {
            orders: orders.clone(),
            stamp,
        };
        let read = a(RiskLevel::Low, "editor.exe").for_window(source.clone(), true);
        assert!(!serde_json::to_string(&read).unwrap().contains("started"));
        let gate = f.gate.clone();
        let ask = read.clone();
        let ctx2 = ctx.clone();
        let task =
            tokio::spawn(
                async move { ctx2.during(gate.check("ui_read", &Value::Null, &ask)).await },
            );
        while !task.is_finished() && f.confirms.pending().is_none() {
            tokio::task::yield_now().await;
        }
        let p = f
            .confirms
            .pending()
            .expect("first read requires selecting this window");
        assert!(!p.allow_always);
        assert!(p.assessment.reason.contains("поручения"));
        f.confirms
            .answer(p.id, Answer::Once, DecidedBy::Button)
            .unwrap();
        assert!(matches!(task.await.unwrap(), GateDecision::Approved(_)));
        assert_eq!(orders.source(stamp, 7), Some(source.clone()));
        assert!(!orders.can_access(stamp, source.id, true));
        let check = |assessment: Assessment| {
            let gate = f.gate.clone();
            let ctx = ctx.clone();
            async move {
                ctx.during(gate.check("ui_read", &Value::Null, &assessment))
                    .await
            }
        };
        assert!(matches!(
            check(read.clone()).await,
            GateDecision::Approved(_)
        ));
        let changed = WindowSource {
            title: "Другой отчёт".into(),
            ..source.clone()
        };
        assert!(matches!(
            check(a(RiskLevel::Low, "editor.exe").for_window(changed, true)).await,
            GateDecision::Denied(_)
        ));
        assert!(matches!(
            check(a(RiskLevel::High, "editor.exe").for_window(source.clone(), true)).await,
            GateDecision::Denied(_)
        ));
        assert!(matches!(
            check(a(RiskLevel::Medium, "editor.exe").for_window(source, false)).await,
            GateDecision::Denied(_)
        ));
        f.rules
            .add("ui_read", "editor.exe", RuleDecision::Deny, RiskLevel::Low)
            .unwrap();
        assert!(matches!(check(read).await, GateDecision::Denied(_)));
        orders.cancel_order(id);
        assert!(orders.source(stamp, 7).is_none());
    }

    #[tokio::test]
    async fn no_rule_asks_even_for_low_risk() {
        let f = fixture(CONFIRM_TIMEOUT);
        let mut rx = f.bus.subscribe();
        let d = check_answering(&f, RiskLevel::Low, Some(Answer::Once)).await;
        assert!(matches!(d, GateDecision::Approved(_)));
        assert!(matches!(
            rx.recv().await.unwrap(),
            Event::StateChanged {
                to: AssistantState::AwaitingConfirm,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn once_runs_without_creating_rule() {
        let f = fixture(CONFIRM_TIMEOUT);
        check_answering(&f, RiskLevel::Medium, Some(Answer::Once)).await;
        assert!(f.rules.list().unwrap().is_empty());
    }

    #[tokio::test]
    async fn always_creates_rule_and_next_call_skips_question() {
        let f = fixture(CONFIRM_TIMEOUT);
        check_answering(&f, RiskLevel::Medium, Some(Answer::Always)).await;
        assert_eq!(f.rules.list().unwrap().len(), 1);
        // No answer given this time: it must pass on the rule alone.
        let d = check_answering(&f, RiskLevel::Medium, None).await;
        assert!(matches!(d, GateDecision::Approved(_)));
        assert_eq!(f.audit.recent(1)[0].decided_by, "rule");
    }

    /// Runs a check of `assessment` for `run_shell` and answers with `answer`.
    async fn check_shell(
        f: &Fixture,
        assessment: Assessment,
        answer: Option<Answer>,
    ) -> GateDecision {
        let gate = f.gate.clone();
        let task =
            tokio::spawn(async move { gate.check("run_shell", &Value::Null, &assessment).await });
        if let Some(ans) = answer {
            loop {
                if let Some(p) = f.confirms.pending() {
                    f.confirms.answer(p.id, ans, DecidedBy::Button).unwrap();
                    break;
                }
                tokio::task::yield_now().await;
            }
        }
        task.await.unwrap()
    }

    fn info(scope: &str) -> Assessment {
        a(RiskLevel::Medium, scope).with_rule_class(RuleClass::SystemInfo)
    }

    #[tokio::test]
    async fn always_on_a_class_makes_one_rule_for_the_whole_class() {
        let f = fixture(Duration::from_millis(30));
        let d = check_shell(&f, info("get-process"), Some(Answer::Always)).await;
        assert!(matches!(d, GateDecision::Approved(_)));
        let rules = f.rules.list().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].pattern, "class:system-info");
        // Another command of the class runs without a question.
        for scope in ["tasklist", "ipconfig /all", r"get-childitem c:\*.txt"] {
            let d = check_shell(&f, info(scope), None).await;
            assert!(matches!(d, GateDecision::Approved(_)), "{scope}");
            assert_eq!(f.audit.recent(1)[0].decided_by, "rule");
            assert_eq!(f.audit.recent(1)[0].decision, "allow");
        }
    }

    #[tokio::test]
    async fn a_class_rule_leaves_everything_else_asking() {
        let f = fixture(Duration::from_millis(30));
        f.rules
            .add(
                "run_shell",
                RuleClass::SystemInfo.pattern(),
                RuleDecision::Allow,
                RiskLevel::Medium,
            )
            .unwrap();
        // A reader of contents is medium but not in the class.
        let d = check_shell(&f, a(RiskLevel::Medium, "get-content x"), None).await;
        assert!(matches!(d, GateDecision::Denied(_)));
        // A call whose scope is the very text of the rule.
        let d = check_shell(&f, a(RiskLevel::Medium, "class:system-info"), None).await;
        assert!(matches!(d, GateDecision::Denied(_)));
        // High asks even if a class slipped onto it.
        let high = a(RiskLevel::High, r"remove-item c:\x").with_rule_class(RuleClass::SystemInfo);
        let d = check_shell(&f, high, None).await;
        assert!(matches!(d, GateDecision::Denied(_)));
        // Another tool does not share the rule.
        let gate = f.gate.clone();
        let d = gate.check("t", &Value::Null, &info("get-process")).await;
        assert!(matches!(d, GateDecision::Denied(_)));
        assert_eq!(f.audit.recent(1)[0].decision, "timeout");
    }

    #[tokio::test]
    async fn always_without_a_class_keeps_the_exact_command() {
        let f = fixture(Duration::from_millis(30));
        check_shell(
            &f,
            a(RiskLevel::Medium, "get-content x"),
            Some(Answer::Always),
        )
        .await;
        let rules = f.rules.list().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].pattern, "get-content x");
        let d = check_shell(&f, a(RiskLevel::Medium, "get-content y"), None).await;
        assert!(matches!(d, GateDecision::Denied(_)));
    }

    #[tokio::test]
    async fn a_deny_of_the_command_wins_over_the_class() {
        let f = fixture(CONFIRM_TIMEOUT);
        f.rules
            .add(
                "run_shell",
                RuleClass::SystemInfo.pattern(),
                RuleDecision::Allow,
                RiskLevel::Medium,
            )
            .unwrap();
        f.rules
            .add(
                "run_shell",
                "tasklist",
                RuleDecision::Deny,
                RiskLevel::Medium,
            )
            .unwrap();
        let d = check_shell(&f, info("tasklist"), None).await;
        assert!(matches!(d, GateDecision::Denied(_)));
    }

    #[tokio::test]
    async fn high_risk_asks_even_with_allow_rule_in_db() {
        let f = fixture(Duration::from_millis(30));
        // Bypass RuleStore::add to simulate a rule written by hand.
        f.rules
            .add("t", "x", RuleDecision::Allow, RiskLevel::Low)
            .unwrap();
        let d = check_answering(&f, RiskLevel::High, None).await;
        assert!(matches!(d, GateDecision::Denied(_)));
    }

    #[tokio::test]
    async fn deny_rule_blocks_without_question() {
        let f = fixture(CONFIRM_TIMEOUT);
        f.rules
            .add("t", "*", RuleDecision::Deny, RiskLevel::Low)
            .unwrap();
        let d = check_answering(&f, RiskLevel::Low, None).await;
        assert!(matches!(d, GateDecision::Denied(_)));
        assert_eq!(f.state.get(), AssistantState::Idle);
    }

    #[tokio::test]
    async fn timeout_denies() {
        let f = fixture(Duration::from_millis(20));
        let d = check_answering(&f, RiskLevel::Low, None).await;
        match d {
            GateDecision::Denied(reason) => assert!(reason.contains("60 секунд")),
            _ => panic!("expected deny"),
        }
        assert_eq!(f.audit.recent(1)[0].decision, "timeout");
    }

    #[tokio::test]
    async fn an_approval_remembers_how_it_was_given() {
        let f = fixture(CONFIRM_TIMEOUT);
        let how = |d: GateDecision| match d {
            GateDecision::Approved(a) => a.how(),
            GateDecision::Denied(_) => "denied",
        };
        assert_eq!(
            how(check_answering(&f, RiskLevel::Medium, Some(Answer::Once)).await),
            "asked_yes"
        );
        assert_eq!(
            how(check_answering(&f, RiskLevel::Medium, Some(Answer::Always)).await),
            "asked_always"
        );
        // The rule just made answers from now on.
        assert_eq!(
            how(check_answering(&f, RiskLevel::Medium, None).await),
            "rule"
        );
        assert_eq!(
            how(check_answering(&f, RiskLevel::High, Some(Answer::Deny)).await),
            "denied"
        );
    }

    #[tokio::test]
    async fn every_decision_is_audited() {
        let f = fixture(CONFIRM_TIMEOUT);
        check_answering(&f, RiskLevel::Low, Some(Answer::Once)).await;
        check_answering(&f, RiskLevel::Low, Some(Answer::Deny)).await;
        let log = f.audit.recent(10);
        assert_eq!(log.len(), 2);
        assert_eq!(log[0].decision, "deny");
        assert_eq!(log[1].decision, "allow_once");
        assert_eq!(log[1].decided_by, "button");
    }
}
