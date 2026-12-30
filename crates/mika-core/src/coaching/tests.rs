use super::*;

fn evidence(selected: &str, meter: Meter) -> Evidence {
    Evidence {
        devices: vec!["Headset".into(), "Микрофон (USB Audio)".into()],
        selected: selected.into(),
        allowed: true,
        meter,
        quiet: false,
    }
}

#[test]
fn manual_selection_skips_second_click() {
    let mut step = CoachStep::default();
    let mut obs = evidence("Headset", Meter::Unknown);
    let guide = coach_next(&step, &obs, CoachMode::Explain);
    assert_eq!(guide.action, Action::Point);
    assert!(!guide.verified);
    step.last = Some(guide.action);
    assert!(!coach_next(&step, &obs, CoachMode::Explain).speak);
    obs.selected = obs.devices[1].clone();
    obs.quiet = true;
    let next = coach_next(&step, &obs, CoachMode::TakeOver);
    assert_eq!(next.action, Action::Measure);
    assert!(!next.speak);
    assert!(!next.verified);
    obs.meter = Meter::Flat;
    let flat = coach_next(&step, &obs, CoachMode::TakeOver);
    assert_eq!(flat.action, Action::NoSignal);
    assert!(!flat.verified && !flat.speak);
    obs.meter = Meter::Responding;
    let verified = coach_next(&step, &obs, CoachMode::TakeOver);
    assert!(verified.verified && !verified.speak);
    assert_ne!(verified.action, Action::Select);
}

#[test]
fn permission_and_unique_device_are_independent_of_preference() {
    let mut step = CoachStep::default();
    let mut obs = evidence("Headset", Meter::Responding);
    assert_eq!(
        coach_next(&step, &obs, CoachMode::TakeOver).action,
        Action::Select
    );
    step.attempted = true;
    assert_eq!(
        coach_next(&step, &obs, CoachMode::TakeOver).action,
        Action::Changed
    );
    obs.allowed = false;
    assert_eq!(
        coach_next(&step, &obs, CoachMode::TakeOver).action,
        Action::Permission
    );
    obs.allowed = true;
    obs.devices.push("USB Audio 2".into());
    assert_eq!(
        coach_next(&step, &obs, CoachMode::TakeOver).action,
        Action::Choose
    );
    obs.devices.truncate(1);
    assert_eq!(
        coach_next(&step, &obs, CoachMode::TakeOver).action,
        Action::Missing
    );
    step.target = Some("Headset".into());
    assert!(coach_next(&step, &obs, CoachMode::TakeOver).verified);
    obs.devices.push("Headset".into());
    assert_eq!(
        coach_next(&step, &obs, CoachMode::TakeOver).action,
        Action::Choose
    );
}

#[test]
fn meter_needs_multiple_finite_changes_above_the_noise_floor() {
    for levels in [
        &[][..],
        &[0.; 12],
        &[1.; 12],
        &[0.00001, 0.00003, 0.00001, 0.00005],
        &[0.01, 0.01, 0.02],
        &[0., f32::NAN, 0.2, 0., 0.1, 0.01],
        &[0., 1., 0., 0., 0., 0.],
    ] {
        assert_ne!(meter(levels), Meter::Responding);
    }
    assert_eq!(
        meter(&[0.001, 0.004, 0.03, 0.08, 0.03, 0.005, 0.001]),
        Meter::Responding
    );
}

#[test]
fn coaching_phrases_are_direct_local_and_scoped() {
    for (phrase, intent) in [
        ("Мика, объясни как настроить микрофон", Intent::Explain),
        ("покажи где USB Audio", Intent::Explain),
        ("проверь микрофон", Intent::Check),
        ("запомни этот микрофон для дома", Intent::Remember),
        ("забудь домашний микрофон", Intent::Forget),
        ("я на звонке", Intent::Quiet(true)),
        ("звонок окончен", Intent::Quiet(false)),
        ("use my home microphone", Intent::Home),
    ] {
        assert_eq!(parse(phrase, &["мика"], false), Some(intent), "{phrase}")
    }
    assert_eq!(parse("дальше сама", &[], true), Some(Intent::TakeOver));
    for phrase in [
        "дальше сама",
        "не проверяй микрофон",
        "проверь микрофон?",
        "включи микрофон",
        "скажи я на звонке",
    ] {
        assert_eq!(parse(phrase, &[], false), None, "{phrase}");
    }
}
use crate::gate::Approval;
use crate::tools::{Tool, ToolError};
use crate::work_order::{Goal, OrderContext, Outcome, Scope, WorkOrders};
use async_trait::async_trait;
use parking_lot::Mutex;
use serde_json::json;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;

#[derive(Default)]
struct Fake {
    selected: Mutex<String>,
    writes: Mutex<Vec<String>>,
    quiet: Mutex<bool>,
    unplug: Mutex<bool>,
    flat: Mutex<bool>,
    granted: Mutex<bool>,
    changed: Mutex<bool>,
    pause: Mutex<Option<tokio::sync::oneshot::Sender<CancellationToken>>>,
    home: Mutex<Option<Preference>>,
}
#[async_trait]
impl Port for Fake {
    async fn read(&self) -> Result<Inputs, ToolError> {
        let mut devices = vec![("Headset".to_string(), "ID_A".to_string())];
        if !*self.unplug.lock() {
            devices.push((
                "USB Audio".to_string(),
                if *self.changed.lock() {
                    "ID_OTHER".into()
                } else {
                    "ID_B".into()
                },
            ))
        }
        let selected = self.selected.lock().clone();
        Ok(Inputs {
            configured: selected.clone(),
            devices,
            selected,
            allowed: *self.granted.lock(),
            quiet: *self.quiet.lock(),
            home: self.home.lock().clone(),
        })
    }
    fn apply(&self, change: Change, _: &Inputs, _: &CancellationToken) -> Result<(), ToolError> {
        match change {
            Change::Select(name) => {
                self.writes.lock().push(name.clone());
                *self.selected.lock() = name;
            }
            Change::Profile(_)
            | Change::Workday
            | Change::Player
            | Change::Load
            | Change::Inbox
            | Change::EndInbox => {}
            Change::Quiet(value) => *self.quiet.lock() = value,
            Change::Remember(preference) => *self.home.lock() = preference,
        }
        Ok(())
    }
    async fn measure(
        &self,
        device: &str,
        identity: &str,
        progress: Progress,
        stop: CancellationToken,
    ) -> Result<Vec<f32>, ToolError> {
        assert_eq!((device, identity), ("USB Audio", "ID_B"));
        progress(40);
        let pending = self.pause.lock().take();
        if let Some(notify) = pending {
            let _ = notify.send(stop);
            std::future::pending::<()>().await;
        }
        Ok(if *self.flat.lock() {
            vec![0.; 12]
        } else {
            vec![0.01, 0.03, 0.05, 0.001, 0.01, 0.005]
        })
    }
}

async fn execute(orders: &WorkOrders, io: &Arc<Fake>, intent: Intent) -> Result<bool, ToolError> {
    let tool = CoachTool(io.clone());
    let goal = Goal::for_coach(
        "test",
        intent,
        orders.lesson.revision(),
        PreferenceSource::Voice,
    );
    assert!(goal.permits_tool("mic_coach") && !goal.permits_tool("settings_set"));
    let id = orders.begin(goal, Scope::default());
    let ctx = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders: orders.clone(),
    };
    assert!(ctx.claim_control());
    let result = ctx
        .during(async {
            assert!(tool.assess(&json!({"microphone":true})).is_err());
            let a = tool.assess(&json!({}))?;
            assert!(a.ephemeral);
            let out = tool
                .run(json!({}), Approval::for_tests(), CancellationToken::new())
                .await?;
            Ok(out.data.unwrap()["verified"] == true)
        })
        .await;
    orders.finish(ctx.stamp, Outcome::Completed);
    result
}

#[tokio::test]
async fn coach_transfer_checks_the_device_again_and_does_not_replay() {
    let orders = WorkOrders::new(crate::EventBus::new(32));
    let io = Arc::new(Fake::default());
    *io.granted.lock() = true;
    *io.selected.lock() = "Headset".into();
    assert!(!Goal::new("проверь").permits_tool("mic_coach"));
    assert!(!execute(&orders, &io, Intent::Explain).await.unwrap());
    let initial = orders.lesson.view().unwrap();
    assert_eq!(initial.action, Action::Point);
    assert!(!serde_json::to_string(&initial).unwrap().contains("ID_B"));
    *io.selected.lock() = "USB Audio".into();
    assert!(execute(&orders, &io, Intent::TakeOver).await.unwrap());
    assert!(io.writes.lock().is_empty());
    assert!(!orders.lesson.dismiss(initial.revision));
    *io.flat.lock() = true;
    assert!(!execute(&orders, &io, Intent::Check).await.unwrap());
    assert_eq!(orders.lesson.view().unwrap().action, Action::NoSignal);
    orders.stop_control();
    assert!(orders.lesson.view().is_none());
    assert!(execute(&orders, &io, Intent::TakeOver).await.is_err());
}

#[tokio::test]
async fn coach_unplug_and_disabled_input_never_fall_back_to_another_mic() {
    let orders = WorkOrders::new(crate::EventBus::new(32));
    let io = Arc::new(Fake::default());
    *io.selected.lock() = "Headset".into();
    execute(&orders, &io, Intent::Explain).await.unwrap();
    assert_eq!(orders.lesson.view().unwrap().action, Action::Permission);
    *io.granted.lock() = true;
    *io.unplug.lock() = true;
    assert!(!execute(&orders, &io, Intent::TakeOver).await.unwrap());
    assert_eq!(orders.lesson.view().unwrap().action, Action::Missing);
    assert!(io.writes.lock().is_empty());
    *io.unplug.lock() = false;
    execute(&orders, &io, Intent::Explain).await.unwrap();
    assert!(execute(&orders, &io, Intent::TakeOver).await.unwrap());
    assert_eq!(*io.writes.lock(), ["USB Audio"]);
    execute(&orders, &io, Intent::Quiet(true)).await.unwrap();
    assert!(*io.quiet.lock());
}

#[tokio::test]
async fn manual_coach_card_picks_once_and_old_cards_cannot_edit() {
    let orders = WorkOrders::new(crate::EventBus::new(48));
    let io = Arc::new(Fake::default());
    *io.selected.lock() = "Headset".into();
    *io.granted.lock() = true;
    execute(&orders, &io, Intent::Explain).await.unwrap();
    let original = orders.lesson.revision();
    orders
        .lesson
        .choose(original, "USB Audio", &*io)
        .await
        .unwrap();
    assert_eq!(orders.lesson.view().unwrap().action, Action::Ready);
    assert!(orders
        .lesson
        .choose(original, "Headset", &*io)
        .await
        .is_err());
    *io.changed.lock() = true;
    assert!(execute(&orders, &io, Intent::TakeOver).await.is_err());
    *io.changed.lock() = false;
    assert!(execute(&orders, &io, Intent::TakeOver).await.unwrap());
    assert_eq!(*io.writes.lock(), ["USB Audio"]);
}

#[tokio::test]
async fn escape_cancels_live_measurement_and_removes_cue() {
    let orders = WorkOrders::new(crate::EventBus::new(32));
    let io = Arc::new(Fake::default());
    *io.selected.lock() = "USB Audio".into();
    *io.granted.lock() = true;
    let (tx, rx) = tokio::sync::oneshot::channel();
    *io.pause.lock() = Some(tx);
    let running = tokio::spawn({
        let orders = orders.clone();
        let io = io.clone();
        async move { execute(&orders, &io, Intent::Check).await }
    });
    let token = tokio::time::timeout(std::time::Duration::from_secs(2), rx)
        .await
        .unwrap()
        .unwrap();
    assert!(!token.is_cancelled());
    let shown = orders.lesson.view().unwrap();
    assert_eq!(shown.action, Action::Measure);
    assert_eq!(shown.levels, [40]);
    assert_eq!(orders.stop_control(), 1);
    assert!(token.is_cancelled());
    assert!(running.await.unwrap().is_err());
    assert!(orders.lesson.view().is_none());
}

#[tokio::test]
async fn home_preference_records_its_source_and_never_enables_input() {
    let orders = WorkOrders::new(crate::EventBus::new(32));
    let io = Arc::new(Fake::default());
    *io.selected.lock() = "USB Audio".into();
    execute(&orders, &io, Intent::Remember).await.unwrap();
    assert_eq!(
        *io.home.lock(),
        Some(Preference {
            name: "USB Audio".into(),
            source: PreferenceSource::Voice
        })
    );
    *io.selected.lock() = "Headset".into();
    assert!(!execute(&orders, &io, Intent::Home).await.unwrap());
    assert!(io.writes.lock().is_empty() && !*io.granted.lock());
    execute(&orders, &io, Intent::Forget).await.unwrap();
    assert!(io.home.lock().is_none());
    assert!(execute(&orders, &io, Intent::Home).await.is_err());
}

#[test]
fn inbox_intent_never_turns_a_question_or_a_quote_into_a_send() {
    assert_eq!(
        parse("Мика, кому я ещё не ответил?", &["мика"], false),
        Some(Intent::Inbox)
    );
    assert_eq!(
        parse("Перестань следить за входящими", &[], false),
        Some(Intent::EndInbox)
    );
    assert_eq!(parse("Перестань следить?", &[], false), None);
    for words in [
        "Отправь ему черновик",
        "Кому я ещё не ответил? Отправь ответ.",
        "В письме написано «Покажи входящие»",
    ] {
        assert_eq!(parse(words, &[], false), None);
    }
}
