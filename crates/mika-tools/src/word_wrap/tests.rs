use super::*;
use crate::sys::{Rect, WindowInfo};
use crate::testing::Fakes;
use mika_core::tools::ToolRegistry;
use mika_core::word_wrap::{Action::*, Intent};
use mika_core::work_order::{Goal, OrderContext, Outcome, Scope, WorkOrders};
use std::sync::Arc;

fn setup() -> (ToolRegistry, Arc<Fakes>, WorkOrders, mika_core::EventBus) {
    let (env, f) = crate::testing::env();
    f.windows.lock().push(WindowInfo {
        id: 7,
        title: "Урок.txt — Блокнот".into(),
        process: "Notepad.exe".into(),
    });
    *f.foreground.lock() = f.windows.lock().first().cloned();
    f.window_bounds.lock().insert(
        7,
        Rect {
            x: 0,
            y: 10,
            w: 900,
            h: 580,
        },
    );
    let mut reg = ToolRegistry::new();
    crate::register_all(&mut reg, &env, &[]);
    assert!(reg.controls_desktop("notepad_wrap"));
    let bus = env.shared.bus.clone();
    (reg, f, WorkOrders::new(bus.clone()), bus)
}
fn task(orders: &WorkOrders, action: Action, again: bool) -> OrderContext {
    let id = orders.begin(
        Goal::for_notepad(
            "Настройка в Блокноте",
            Intent {
                action,
                continuation: again,
            },
        ),
        Scope::default(),
    );
    OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders: orders.clone(),
    }
}
fn view(place: Place, checked: Option<bool>) -> Reading {
    Reading {
        place,
        checked,
        rect: Rect {
            x: 110,
            y: 55,
            w: 160,
            h: 31,
        },
    }
}
async fn run(reg: &ToolRegistry, ctx: &OrderContext, focus: bool) -> Result<ToolOutput, ToolError> {
    let tool = reg.get("notepad_wrap").unwrap();
    ctx.during(async {
        let a = tool.assess(&json!({}))?;
        assert!(a.ephemeral);
        assert!(ctx.orders.allow_source(ctx.stamp, a.window.unwrap()));
        if focus {
            assert!(ctx.orders.allow_focus(ctx.stamp));
        }
        tool.run(json!({}), Approval::for_tests(), CancellationToken::new())
            .await
    })
    .await
}

#[tokio::test]
async fn notepad_wrap_local_show_enable_recheck_and_repeat() {
    let (reg, f, orders, bus) = setup();
    let mut events = bus.subscribe();
    let toggle = |v| Ok(view(Place::Setting, Some(v)));
    let show = task(&orders, Show, false);
    f.wrap_answers.lock().push_back(Ok(view(Place::View, None)));
    let output = run(&reg, &show, false).await.unwrap();
    assert_eq!(output.data.unwrap()["wrap"], "shown");
    assert_eq!(f.wrap_steps.lock().as_slice(), [Operation::Inspect]);
    assert!(
        std::iter::from_fn(|| events.try_recv().ok()).any(|e| matches!(
            e,
            mika_core::Event::UiGuide {
                area: [110, 55, 160, 31],
                ..
            }
        ))
    );
    assert!(orders.finish(show.stamp, Outcome::Completed));
    let windows = crate::testing::Fake(f.clone());
    let visible = || {
        guide_visible(
            &orders,
            show.stamp.task_id,
            &windows,
            [0, 10, 900, 580],
            [110, 55, 160, 31],
        )
    };
    assert!(visible());
    // GetWindowRect includes the invisible resize border. The same coordinate
    // system must be used when checking whether the frame moved.
    f.window_surfaces.lock().insert(
        7,
        Rect {
            x: -7,
            y: 10,
            w: 914,
            h: 587,
        },
    );
    assert!(!visible());
    assert!(guide_visible(
        &orders,
        show.stamp.task_id,
        &windows,
        [-7, 10, 914, 587],
        [110, 55, 160, 31]
    ));
    f.window_surfaces.lock().clear();
    f.window_bounds.lock().get_mut(&7).unwrap().x = 90;
    assert!(!visible());
    f.window_bounds.lock().get_mut(&7).unwrap().x = 0;
    *f.covered.lock() = true;
    assert!(!visible());
    *f.covered.lock() = false;
    let set = task(&orders, Enable, true);
    assert!(!visible());
    assert!(set.sources().is_empty());
    f.wrap_answers
        .lock()
        .extend([toggle(false), toggle(false), toggle(true)]);
    let output = run(&reg, &set, false).await.unwrap();
    assert_eq!(output.data.unwrap()["wrap"], "verified");
    assert!(orders.finish(set.stamp, Outcome::Completed));
    let again = task(&orders, Enable, true);
    f.wrap_answers.lock().push_back(toggle(true));
    let output = run(&reg, &again, false).await.unwrap();
    assert_eq!(output.data.unwrap()["wrap"], "unchanged");
    assert_eq!(
        f.wrap_steps.lock().as_slice(),
        [
            Operation::Inspect,
            Operation::Inspect,
            Operation::Ensure(true),
            Operation::Inspect,
            Operation::Inspect
        ]
    );
    assert!(
        f.chords.lock().is_empty() && f.clicks.lock().is_empty() && f.focused.lock().is_empty()
    );
    assert!(f.tree_reads.lock().is_empty() && f.captures.lock().is_empty());
}

#[tokio::test]
async fn notepad_wrap_declines_unknown_state_retargeting_and_ambiguous_input() {
    let (reg, f, orders, _) = setup();
    f.wrap_answers
        .lock()
        .push_back(Ok(view(Place::Setting, None)));
    let set = task(&orders, Enable, false);
    assert!(run(&reg, &set, false).await.is_err());
    assert_eq!(f.wrap_steps.lock().as_slice(), [Operation::Inspect]);
    let show = task(&orders, Show, false);
    f.wrap_answers
        .lock()
        .push_back(Ok(view(Place::Format, None)));
    run(&reg, &show, false).await.unwrap();
    assert!(orders.finish(show.stamp, Outcome::Completed));
    f.windows.lock()[0].title = "Другая вкладка".into();
    assert!(run(&reg, &task(&orders, Enable, true), false)
        .await
        .is_err());
    f.windows.lock().push(WindowInfo {
        id: 8,
        title: "Ещё один".into(),
        process: "notepad.exe".into(),
    });
    assert!(run(&reg, &task(&orders, Enable, false), false)
        .await
        .is_err());
    let tool = reg.get("notepad_wrap").unwrap();
    assert!(tool.assess(&json!({})).is_err());
    let show = task(&orders, Show, false);
    show.during(async { assert!(tool.assess(&json!({"enabled":true})).is_err()) })
        .await;
    assert_eq!(
        f.wrap_steps.lock().as_slice(),
        [Operation::Inspect, Operation::Inspect]
    );
}

#[tokio::test]
async fn notepad_wrap_opens_only_after_focus_and_does_not_retry_an_uncertain_change() {
    let (reg, f, orders, _) = setup();
    let ctx = task(&orders, Enable, false);
    let off = view(Place::Setting, Some(false));
    f.wrap_answers.lock().extend([
        Ok(view(Place::View, None)),
        Ok(view(Place::View, None)),
        Ok(off),
        Ok(off),
        Ok(off),
        Err("нет подтверждения".into()),
    ]);
    assert!(run(&reg, &ctx, true).await.is_err());
    let steps = f.wrap_steps.lock();
    assert_eq!(
        steps
            .iter()
            .filter(|op| matches!(op, Operation::Ensure(_)))
            .count(),
        1
    );
    assert_eq!(
        steps
            .iter()
            .filter(|op| matches!(op, Operation::Open))
            .count(),
        1
    );
    assert!(!f.focused.lock().is_empty());
    assert!(f.chords.lock().is_empty() && f.clicks.lock().is_empty());
}

#[test]
fn notepad_wrap_labels_are_exact_even_with_win32_mnemonics() {
    assert_eq!(
        menu_label("&Перенос по словам\tCtrl+W"),
        Some(Place::Setting)
    );
    assert_eq!(menu_label("Word &Wrap"), Some(Place::Setting));
    assert_eq!(menu_label("ПЕРЕНОС СТРОК"), Some(Place::Setting));
    assert_eq!(menu_label("&View"), Some(Place::View));
    assert_eq!(menu_label("Ф&ормат"), Some(Place::Format));
    for fake in [
        "Word Wrap Settings",
        "Word Wrap.txt",
        "Перенос по словам в Word",
        "Вид: текст",
        "Wrapped",
    ] {
        assert_eq!(menu_label(fake), None);
    }
}

struct NoModel;
#[async_trait]
impl mika_core::llm::LlmProvider for NoModel {
    fn name(&self) -> &str {
        "offline-test"
    }
    async fn stream(
        &self,
        _: mika_core::llm::LlmRequest,
    ) -> Result<mika_core::llm::LlmStream, mika_core::llm::LlmError> {
        panic!("the offline Notepad sequence attempted a model request")
    }
}

#[tokio::test]
async fn notepad_wrap_offline_chat_sequence_has_no_model_and_no_transferred_grants() {
    use mika_core::agent::Agent;
    use mika_core::confirm::{Answer, Confirmations, DecidedBy};
    use mika_core::policy::{AuditLog, PolicyGate, RuleStore};
    use mika_core::session::{Origin, QuickSetup, Session, Submitted};
    use mika_core::storage::Db;
    use mika_core::StateHandle;
    let (reg, f, _, bus) = setup();
    let db = Arc::new(Db::open_in_memory().unwrap());
    let state = StateHandle::new(bus.clone());
    let confirms = Confirmations::new(bus.clone(), state.clone());
    let gate = Arc::new(PolicyGate::new(
        RuleStore::new(db.clone()),
        AuditLog::new(db),
        confirms.clone(),
    ));
    let agent = Arc::new(Agent::new(
        Arc::new(NoModel),
        Arc::new(reg),
        gate,
        bus.clone(),
        state,
        "local".into(),
    ));
    let session = Session::new(agent, confirms.clone(), bus.clone());
    session.set_quick(Arc::new(|| QuickSetup {
        enabled: true,
        names: vec!["Мика".into()],
    }));
    let windows = crate::testing::Fake(f.clone());
    session.set_window_probe(Arc::new(move |id| crate::observation::probe(&windows, id)));
    let toggle = |v| Ok(view(Place::Setting, Some(v)));
    f.wrap_answers.lock().extend([
        Ok(view(Place::View, None)),
        toggle(false),
        toggle(false),
        toggle(true),
        toggle(true),
    ]);
    let mut events = bus.subscribe();
    for (i, (command, origin)) in [
        (
            "Мика, покажи, где в Блокноте включить перенос строк",
            Origin::Local,
        ),
        ("включи", Origin::Voice),
        ("включи перенос строк", Origin::Local),
    ]
    .into_iter()
    .enumerate()
    {
        let steps = f.wrap_steps.lock().len();
        assert_eq!(session.submit_from(command, origin), Submitted::Started);
        tokio::time::timeout(Duration::from_secs(4), async {
            let mut answered = false;
            let mut done = false;
            loop {
                if let Some(req) = confirms.pending() {
                    assert!(!answered, "unexpected second prompt");
                    assert!(req.assessment.ephemeral && !req.allow_always);
                    assert_eq!(
                        f.wrap_steps.lock().len(),
                        steps,
                        "desktop accessed before a fresh grant"
                    );
                    confirms
                        .answer(req.id, Answer::Once, DecidedBy::Button)
                        .unwrap();
                    answered = true;
                }
                while let Ok(event) = events.try_recv() {
                    if let mika_core::Event::ToolFinished { name, ok, .. } = event {
                        assert_eq!(name, "notepad_wrap");
                        assert!(ok, "tool failed during {command}");
                        done = true;
                    }
                }
                if done && session.orders.active().is_empty() {
                    assert!(answered);
                    assert_eq!(session.orders.history().len(), i + 1);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timeout during {command}, {:?}", session.orders.history()));
    }
    assert_eq!(
        f.wrap_steps
            .lock()
            .iter()
            .filter(|op| matches!(op, Operation::Ensure(_)))
            .count(),
        1
    );
    assert!(f.wrap_answers.lock().is_empty());
    assert_eq!(
        session.submit_from("включи", Origin::Telegram),
        Submitted::Hinted
    );
    assert!(confirms.pending().is_none());
    assert_eq!(session.agent.history().len(), 6);
}

#[tokio::test]
async fn notepad_wrap_reassessment_never_retries_the_same_write() {
    let (reg, f, orders, _) = setup();
    let ctx = task(&orders, Enable, false);
    let off = view(Place::Setting, Some(false));
    f.wrap_answers.lock().extend([
        Ok(off),
        Err("ответ потерян".into()),
        Ok(off),
        Ok(off),
        Ok(view(Place::Setting, Some(true))),
    ]);
    assert!(run(&reg, &ctx, false).await.is_err());
    assert!(run(&reg, &ctx, false).await.is_err());
    assert_eq!(
        f.wrap_steps
            .lock()
            .iter()
            .filter(|s| matches!(s, Operation::Ensure(_)))
            .count(),
        1
    );
}

#[tokio::test]
async fn notepad_wrap_original_window_does_not_follow_a_replacement() {
    let (reg, f, orders, _) = setup();
    let ctx = task(&orders, Enable, false);
    ctx.during(async {
        let tool = reg.get("notepad_wrap").unwrap();
        let assessment = tool.assess(&json!({})).unwrap();
        assert!(ctx
            .orders
            .allow_source(ctx.stamp, assessment.window.unwrap()));
        f.windows.lock()[0].id = 22;
        let other = *f.window_bounds.lock().get(&7).unwrap();
        f.window_bounds.lock().insert(22, other);
        assert!(tool.assess(&json!({})).is_err());
    })
    .await;
}
