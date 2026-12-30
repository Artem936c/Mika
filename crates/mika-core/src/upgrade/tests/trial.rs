// A real local tool through Session and PolicyGate. No provider may receive a
// request, even by accident. Simulate one explicit click for the read only.
use super::*;
use crate::{
    agent::Agent,
    confirm::{Answer, Confirmations, DecidedBy},
    llm::{LlmError, LlmProvider, LlmRequest, LlmStream},
    policy::{AuditLog, PolicyGate, RuleStore},
    session::{QuickSetup, Session, Submitted},
    tools::{TimeTool, ToolRegistry},
    Event, EventBus, StateHandle,
};
use std::time::Duration;

struct NoModel;
#[async_trait::async_trait]
impl LlmProvider for NoModel {
    fn name(&self) -> &str {
        "unavailable"
    }
    async fn stream(&self, _: LlmRequest) -> Result<LlmStream, LlmError> {
        panic!("local command attempted to use a provider")
    }
}

pub(super) async fn local_clock(db: Arc<Db>, config: &Config) {
    let bus = EventBus::new(128);
    let state = StateHandle::new(bus.clone());
    let approvals = Confirmations::new(bus.clone(), state.clone());
    let policy = PolicyGate::new(
        RuleStore::new(db.clone()),
        AuditLog::new(db.clone()),
        approvals.clone(),
    );
    let mut tools = ToolRegistry::new();
    tools.register(Arc::new(TimeTool));
    let agent = Arc::new(Agent::new(
        Arc::new(NoModel),
        Arc::new(tools),
        Arc::new(policy),
        bus.clone(),
        state,
        String::new(),
    ));
    let session = Session::new(agent, approvals.clone(), bus.clone());
    let name = config.assistant.name.clone();
    let enabled = config.quick.enabled;
    session.set_quick(Arc::new(move || QuickSetup {
        enabled,
        names: vec![name.clone()],
    }));
    session.set_commands(crate::commands::CommandStore::new(db.clone()));
    session.set_skills(crate::skills::SkillStore::new(db.clone()));
    let mut events = bus.subscribe();
    assert_eq!(session.submit("Мика, сколько времени?"), Submitted::Started);
    tokio::time::timeout(Duration::from_secs(15), async {
        let mut allowed = false;
        let mut finished = false;
        loop {
            match events.recv().await.unwrap() {
                Event::ConfirmRequested { id, tool, .. } => {
                    assert_eq!(tool, "get_time");
                    assert!(!allowed);
                    approvals
                        .answer(id, Answer::Once, DecidedBy::Button)
                        .unwrap();
                    allowed = true;
                }
                Event::ToolFinished { name, ok, .. } => {
                    assert!(allowed && !finished && ok);
                    assert_eq!(name, "get_time");
                    finished = true;
                }
                Event::AssistantText { text, .. } => {
                    assert!(finished && text.contains(':'));
                    break;
                }
                _ => {}
            }
        }
    })
    .await
    .expect("the local command must finish without a key");
    assert_eq!(rights(&db), (0, 0, 0));
}
