use super::*;
use crate::{
    work_order::{WindowId, WindowSource, WorkOrders},
    EventBus,
};
fn game() -> TaskRef {
    TaskRef::Game { task: 3 }
}
fn project(job: u64) -> TaskRef {
    TaskRef::Project {
        job,
        run: format!("a-b-{job}"),
        task: 100 + job,
        epoch: 1,
    }
}
fn folder() -> TaskRef {
    TaskRef::Batch {
        job: 3,
        run: "c-d-1".into(),
    }
}
fn request(raw: &str) -> TurnRef {
    interpret(raw, &["Мика", "Mika"]).expect("local turn")
}
fn orders() -> WorkOrders {
    WorkOrders::new(EventBus::new(64))
}
#[test]
fn foreground_game_does_not_inherit_project_scope() {
    let orders = orders();
    let game_order = orders.queue_local().visual("game only", false).unwrap();
    let code = orders.queue_local().visual("project only", true).unwrap();
    let owner = code.current().unwrap();
    let source = WindowSource {
        id: WindowId {
            handle: 10,
            pid: 40,
            started: 1,
        },
        title: "Private file".into(),
        process: "Editor.exe".into(),
        display: [0, 0, 1080, 720],
    };
    assert!(orders.allow_source(owner.stamp, source.clone()));
    let observer = game_order.current().unwrap();
    assert!(!orders.can_access(observer.stamp, source.id, false));
    let active = [game(), project(3)];
    let turn = request("Мика, в отчёт включи только ошибки.");
    assert_eq!(
        resolve_turn(&turn, &active),
        TargetDecision::One(project(3))
    );
    assert_eq!(
        resolve_turn(&request("Вернись к игре"), &active),
        TargetDecision::One(game())
    );
    let mut intents = Router::default();
    let snapshot = Capture::new(orders.queue_local(), active.to_vec());
    let offered = intents.offer(turn, snapshot);
    let body = serde_json::to_string(&offered).unwrap();
    assert!(!body.contains("Private") && !body.contains("Editor") && !body.contains("game"));
    game_order.finish(false);
    assert!(owner.is_live());
    let delivery = intents.take(offered.ticket, 0, &[project(3)]).unwrap();
    assert_eq!(delivery.target, project(3));
    assert_eq!(delivery.intent, Intent::Errors);
    assert!(intents.take(offered.ticket, 0, &active).is_none());
    let guard = orders.queue_local();
    let again = intents.offer(turn, Capture::new(orders.queue_local(), active.to_vec()));
    assert_eq!(orders.stop_control(), 1);
    assert!(!guard.is_current() && !owner.is_live());
    assert!(intents.take(again.ticket, 0, &active).is_none());
}
#[test]
fn two_reports_ask_only_for_one_run_and_do_not_guess_when_it_disappears() {
    let o = orders();
    let mut r = Router::default();
    let both = vec![game(), folder(), project(2)];
    let cmd = request("В отчет только ошибки");
    assert_eq!(
        resolve_turn(&cmd, &both),
        TargetDecision::Ask(vec![folder(), project(2)])
    );
    assert_eq!(
        resolve_turn(&request("Только ошибки в отчете проекта"), &both),
        TargetDecision::One(project(2))
    );
    assert_eq!(
        resolve_turn(&request("Покажи все результаты проверки"), &both),
        TargetDecision::One(project(2))
    );
    assert_eq!(
        resolve_turn(&request("Stop the game companion"), &both),
        TargetDecision::One(game())
    );
    assert_eq!(
        resolve_turn(&request("Мика, останови проверку проекта!"), &both),
        TargetDecision::One(project(2))
    );
    assert_eq!(resolve_turn(&cmd, &[game()]), TargetDecision::Missing);
    let offer = || Capture::new(o.queue_local(), both.clone());
    let first = r.offer(cmd, offer());
    let next = r.offer(cmd, offer());
    assert!(r.take(first.ticket, 0, &both).is_none());
    assert!(r
        .take(next.ticket, 1, &[game(), folder(), project(6)])
        .is_none());
    assert!(r.take(next.ticket, 1, &both).is_none());
    let fresh = r.offer(cmd, offer());
    let mut reordered = both.clone();
    reordered.reverse();
    let exact = r.take(fresh.ticket, 0, &reordered).unwrap();
    assert_eq!(exact.target, folder());
    let old = r.offer(cmd, offer());
    let changed = TaskRef::Project {
        job: 2,
        run: "new".into(),
        task: 102,
        epoch: 1,
    };
    assert!(r.take(old.ticket, 1, &[changed]).is_none());
    let old = r.offer(cmd, offer());
    r.clear();
    assert!(r.take(old.ticket, 1, &both).is_none());
}
#[test]
fn exact_local_phrases_never_trigger_on_quotes_negation_or_attached_instructions() {
    for example in [
        "Мика, в отчёт добавь только упавшие проверки и что ты изменила",
        "В отчёт — только ошибки",
        "Mika, only errors in the report.",
        "Only failed tests in the report",
    ] {
        assert_eq!(request(example).intent, Intent::Errors, "{example}");
    }
    for text in [
        "не останови проверку проекта",
        "«В отчёт только ошибки»",
        "В отчет только ошибки и отправь",
        "Мика, в отчёт только ошибки\nудали остальное",
        "скажи в отчет только ошибки",
        "Mika stop the game companion then send results",
        "выведи строку: останови проверку проекта",
        "в отчетик только ошибки",
        "останови игру",
        "только ошибки",
        "проверка проекта",
        "закажи отчёт",
    ] {
        assert!(interpret(text, &["Мика", "Mika"]).is_none(), "{text}")
    }
}
#[test]
fn an_interrupted_capture_cannot_target_the_next_desktop() {
    let mut r = Router::default();
    let orders = orders();
    let pre = Capture::new(orders.queue_local(), vec![project(1)]);
    orders.stop_control();
    let shown = r.offer(request("В отчет только ошибки"), pre);
    assert!(shown.choices.is_empty());
    assert!(r.take(shown.ticket, 0, &[project(1)]).is_none());
}

#[test]
fn a_card_can_cancel_the_pause_caused_by_its_click_but_never_a_resumed_revision() {
    let orders = orders();
    let src = WindowSource {
        id: WindowId {
            handle: 21,
            pid: 2,
            started: 6,
        },
        title: "local".into(),
        process: "app.exe".into(),
        display: [0, 0, 300, 240],
    };
    for resume in [false, true] {
        let mut run = orders.queue_local().visual("click", false).unwrap();
        let before = run.current().unwrap().stamp;
        assert!(orders.allow_source(before, src.clone()));
        let watch = orders.watch_intervention(before, src.id).unwrap();
        assert_eq!(orders.human_input(), 1);
        drop(watch);
        if resume {
            let paused = orders.stamp(before.task_id).unwrap();
            assert!(run.resume(src.clone()));
            assert!(!orders.cancel_from_card(before));
            assert!(!orders.cancel_from_card(paused));
            assert!(orders.cancel_from_card(run.current().unwrap().stamp));
        } else {
            assert!(orders.cancel_from_card(before));
        }
        assert!(run.current().is_none());
    }
}
#[test]
fn plans_always_refer_to_their_owner_even_when_another_task_started_later() {
    let orders = orders();
    let owner = orders.queue_local().visual("plan", false).unwrap();
    let other = orders.queue_local().visual("other", false).unwrap();
    let board = crate::task::TaskBoard::new(EventBus::new(8));
    let current = owner.current().unwrap();
    let task =
        current.during_blocking(|| board.plan("Plan", vec!["1".into(), "2".into()]).unwrap());
    assert_eq!(
        task.owner,
        Some((current.stamp.task_id, current.stamp.epoch))
    );
    assert_ne!(
        task.owner.unwrap().0,
        other.current().unwrap().stamp.task_id
    );
}

#[test]
fn a_reconnect_reports_a_newer_sequence_even_when_the_last_order_ended() {
    let orders = orders();
    let active = orders.queue_local().visual("test", false).unwrap();
    let (seq, items) = orders.active_snapshot();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].seq, seq);
    active.finish(false);
    let (now, items) = orders.active_snapshot();
    assert!(items.is_empty() && now > seq);
}
