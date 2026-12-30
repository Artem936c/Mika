//! The only way to get permission to run a tool.
//!
//! `Tool::run` takes an `Approval`. Only code inside `mika-core` can create one,
//! so a tool cannot be run without passing a `Gate`.

use async_trait::async_trait;
use serde_json::Value;

use crate::tools::Assessment;
#[cfg(test)]
use crate::tools::RiskLevel;

use crate::work_order::{WindowId, WindowSource};

tokio::task_local! {pub(crate) static CALL_WINDOW: WindowSource;}

pub(crate) fn permits_window(id: WindowId) -> bool {
    CALL_WINDOW.try_with(|w| w.id == id).unwrap_or(true)
}

/// Proof that a gate approved one tool call. Not `Clone`, not `Default`.
#[derive(Debug)]
pub struct Approval {
    /// How it was given, for the journal: `rule`, `asked_yes`, `asked_always`.
    how: &'static str,
    document: Option<std::path::PathBuf>,
    window: Option<WindowSource>,
}

impl Approval {
    /// An approval that remembers how it was given.
    pub(crate) fn given(how: &'static str) -> Self {
        Self {
            how,
            document: None,
            window: None,
        }
    }

    /// Restrict this call to the assessed window even when the same task
    /// has permission to work in other windows.
    pub(crate) fn for_window(mut self, source: Option<&WindowSource>) -> Self {
        self.window = source.cloned();
        self
    }

    pub(crate) async fn during<F: std::future::Future>(
        mut self,
        run: impl FnOnce(Self) -> F,
    ) -> F::Output {
        match self.window.take() {
            Some(source) => CALL_WINDOW.scope(source, run(self)).await,
            None => run(self).await,
        }
    }

    pub(crate) fn for_folder(mut self, path: Option<&std::path::PathBuf>) -> Self {
        self.document = path.cloned();
        self
    }

    pub fn matches_folder(&self, path: &std::path::Path) -> bool {
        self.document.as_deref() == Some(path)
            || (cfg!(any(test, feature = "testing")) && self.how == "test")
    }

    pub fn how(&self) -> &'static str {
        self.how
    }

    /// A permanent rule or an approval cached for another capability
    /// cannot select a new private data source.
    pub(crate) fn explicit_once(&self) -> bool {
        self.how == "asked_yes" || (cfg!(any(test, feature = "testing")) && self.how == "test")
    }

    /// Lets tool crates unit-test `run` without a gate.
    #[cfg(any(test, feature = "testing"))]
    pub fn for_tests() -> Self {
        Self::given("test")
    }
}

#[derive(Debug)]
pub enum GateDecision {
    Approved(Approval),
    Denied(String),
}

#[async_trait]
pub trait Gate: Send + Sync {
    async fn check(&self, tool: &str, args: &Value, assessment: &Assessment) -> GateDecision;
}

/// Approves low risk, denies everything else. Tests only; the product uses `PolicyGate`.
#[cfg(test)]
pub struct LowRiskOnlyGate;

#[cfg(test)]
#[async_trait]
impl Gate for LowRiskOnlyGate {
    async fn check(&self, _tool: &str, _args: &Value, assessment: &Assessment) -> GateDecision {
        if assessment.level == RiskLevel::Low {
            GateDecision::Approved(Approval::given("test"))
        } else {
            GateDecision::Denied("действие требует подтверждения".into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assessment(level: RiskLevel) -> Assessment {
        Assessment::new(level, "x", "x", "x")
    }

    #[tokio::test]
    async fn one_call_cannot_swap_two_permitted_windows_even_on_a_worker() {
        use crate::control::{ActionKind, Admission};
        use crate::work_order::{captured, Goal, Scope, WindowId, WindowSource, WorkOrders};
        let orders = WorkOrders::new(crate::EventBus::new(16));
        let id = orders.begin(Goal::new("Два документа"), Scope::default());
        let stamp = orders.stamp(id).unwrap();
        let a = WindowSource {
            id: WindowId {
                handle: 7,
                pid: 42,
                started: 100,
            },
            title: "A".into(),
            process: "edit.exe".into(),
            display: [0, 0, 900, 700],
        };
        let b = WindowSource {
            id: WindowId { handle: 8, ..a.id },
            title: "B".into(),
            ..a.clone()
        };
        assert!(orders.allow_source(stamp, a.clone()));
        assert!(orders.allow_source(stamp, b.clone()));
        let approval = Approval::given("asked_yes").for_window(Some(&a));
        let another = orders.clone();
        approval
            .during(|_| async {
                assert!(orders.source(stamp, a.id.handle).is_some());
                assert!(orders.source(stamp, b.id.handle).is_none());
                assert_eq!(
                    orders.admit(id, stamp.epoch, ActionKind::Window(b.id)),
                    Admission::Scope
                );
                assert!(tokio::task::spawn_blocking(captured(
                    move || another.source(stamp, b.id.handle)
                ))
                .await
                .unwrap()
                .is_none());
            })
            .await;
        assert!(orders.source(stamp, 8).is_some());
    }

    #[tokio::test]
    async fn low_risk_gate_approves_low_and_denies_medium() {
        let g = LowRiskOnlyGate;
        let args = serde_json::json!({});
        assert!(matches!(
            g.check("t", &args, &assessment(RiskLevel::Low)).await,
            GateDecision::Approved(_)
        ));
        assert!(matches!(
            g.check("t", &args, &assessment(RiskLevel::Medium)).await,
            GateDecision::Denied(_)
        ));
    }
}
