use super::*;
use crate::calendar::Calendar;
use chrono::{Local, NaiveDate, TimeZone};
use mika_core::schedule::ReminderStore;
use std::sync::Arc;

fn at(day: u32, h: u32, m: u32) -> i64 {
    Local
        .with_ymd_and_hms(2026, 11, day, h, m, 0)
        .single()
        .unwrap()
        .timestamp()
}

fn meetings(extra: &str) -> Vec<Appointment> {
    let source = format!(
        "BEGIN:VCALENDAR
BEGIN:VEVENT
UID:review
SUMMARY:Обзор
DTSTART:20261110T190000
DURATION:PT30M
RRULE:FREQ=DAILY;COUNT=3
END:VEVENT
{extra}
END:VCALENDAR"
    );
    let d = NaiveDate::from_ymd_opt(2026, 11, 10).unwrap();
    let items = Calendar::parse(&source).between(
        d.and_hms_opt(0, 0, 0).unwrap(),
        (d + chrono::Duration::days(4))
            .and_hms_opt(0, 0, 0)
            .unwrap(),
    );
    appointments("calendar", items)
}
const MOVED: &str = "BEGIN:VEVENT
UID:review
SUMMARY:Обзор
RECURRENCE-ID:20261110T190000
DTSTART:20261110T193000
DURATION:PT30M
END:VEVENT";
const CANCEL: &str = "BEGIN:VEVENT
UID:review
RECURRENCE-ID:20261110T190000
STATUS:CANCELLED
END:VEVENT";
const BLOCK: &str = "BEGIN:VEVENT
UID:extra
SUMMARY:Забрать заказ
DTSTART:20261110T184000
DURATION:PT5M
END:VEVENT";
fn day() -> Planner {
    Planner::new(Arc::new(mika_core::storage::Db::open_in_memory().unwrap()))
}
fn available(now: i64, items: Vec<Appointment>) -> Agenda {
    Agenda {
        now,
        until: items.first().map(|m| m.key.clone()),
        items,
        calendar: CalendarStatus::Fresh,
        checks: vec![],
        buffer: 5,
    }
}
fn task(label: &str, minutes: Option<u32>, after: Option<i64>) -> TaskEntry {
    TaskEntry {
        id: None,
        text: label.into(),
        due: None,
        owner: Owner::Me,
        minutes,
        after,
        run: None,
    }
}

#[test]
fn day_widgets_preserve_independent_timer() {
    let store = day();
    let now = at(10, 18, 35);
    let mut agenda = available(now, meetings(""));
    let first = agenda.items[0].clone();
    let second = agenda.items[1].clone();
    assert_ne!(first.key, second.key);
    let link = store
        .signal(
            &agenda,
            SignalEntry::Before {
                event: first.key.clone(),
                lead: 5,
                sound: Sound::Bell,
            },
        )
        .unwrap();
    let other = store
        .signal(
            &agenda,
            SignalEntry::Before {
                event: second.key.clone(),
                lead: 5,
                sound: Sound::Quiet,
            },
        )
        .unwrap();
    let timer = store
        .signal(
            &agenda,
            SignalEntry::Timer {
                title: "Чай".into(),
                seconds: 1500,
                sound: Sound::Bell,
            },
        )
        .unwrap();
    let initial = store.view(&agenda, &Local).unwrap();
    let due = |v: &DayWidgets, id| v.signals.iter().find(|s| s.id == id).map(|s| s.due);
    assert_eq!(due(&initial, link), Some(at(10, 18, 55)));
    assert_eq!(due(&initial, timer), Some(at(10, 19, 0)));
    agenda.items = meetings(MOVED);
    assert_eq!(agenda.items[0].key, first.key);
    let moved = store.view(&agenda, &Local).unwrap();
    assert_eq!(due(&moved, link), Some(at(10, 19, 25)));
    assert_eq!(due(&moved, other), Some(at(11, 18, 55)));
    assert_eq!(due(&moved, timer), Some(at(10, 19, 0)));
    let clock = ReminderStore::new(store.db.clone());
    assert!(clock.take_due(at(10, 18, 55)).unwrap().is_empty());
    agenda.items = meetings(CANCEL);
    let after = store.view(&agenda, &Local).unwrap();
    assert_eq!(due(&after, link), None);
    assert_eq!(due(&after, other), Some(at(11, 18, 55)));
    assert_eq!(due(&after, timer), Some(at(10, 19, 0)));
    let fired = clock.take_due(at(10, 19, 35)).unwrap();
    assert_eq!(fired.len(), 1);
    assert_eq!(fired[0].id, timer);
    assert!(clock.take_due(at(10, 19, 35)).unwrap().is_empty());
}

#[test]
fn day_widgets_reserve_one_buffer_and_never_merge_separate_gaps() {
    let store = day();
    let mut agenda = available(at(10, 18, 35), meetings(""));
    let slides = store.task(&agenda, task("Слайды", Some(15), None)).unwrap();
    let call = store
        .task(&agenda, task("Набрать номер", Some(5), None))
        .unwrap();
    store.task(&agenda, task("Без оценки", None, None)).unwrap();
    let long = store.view(&agenda, &Local).unwrap();
    assert_eq!(
        long.gaps,
        vec![Span {
            from: agenda.now,
            to: at(10, 18, 55)
        }]
    );
    assert_eq!(long.fit, vec![slides, call]);
    agenda.items = meetings(BLOCK);
    let short = store.view(&agenda, &Local).unwrap();
    assert_eq!(
        short.gaps,
        vec![
            Span {
                from: agenda.now,
                to: at(10, 18, 40)
            },
            Span {
                from: at(10, 18, 45),
                to: at(10, 18, 55)
            }
        ]
    );
    assert_eq!(short.fit, vec![call]);
    agenda.items = meetings(&format!("{BLOCK}\n{}", BLOCK.replace("extra", "more")));
    let conflict = store.view(&agenda, &Local).unwrap();
    assert_eq!(conflict.meetings.iter().filter(|m| m.conflict).count(), 2);
    agenda.calendar = CalendarStatus::Stale;
    assert!(store.view(&agenda, &Local).unwrap().fit.is_empty());
}

#[test]
fn day_widgets_checks_gate_readiness_and_reject_cycles_and_stale_commands() {
    let store = day();
    let mut a = available(at(10, 18, 35), meetings(""));
    let first = store.task(&a, task("Слайды", Some(15), None)).unwrap();
    let report = store
        .task(&a, task("Отчёт", Some(10), Some(first)))
        .unwrap();
    let mut cyclic = task("Слайды", Some(15), Some(report));
    cyclic.id = Some(first);
    assert!(store.task(&a, cyclic).is_err());
    assert!(store.toggle(&a, report, true).is_err());
    let view = store.view(&a, &Local).unwrap();
    assert!(view.tasks.iter().find(|t| t.id == first).unwrap().available);
    assert!(
        !view
            .tasks
            .iter()
            .find(|t| t.id == report)
            .unwrap()
            .available
    );
    store.toggle(&a, first, true).unwrap();
    let check = |ok| Check {
        run: "i11".into(),
        job: 31,
        title: "Тесты".into(),
        passed: ok,
    };
    a.checks.push(check(false));
    let mut entry = task("Отчёт", Some(10), Some(first));
    entry.id = Some(report);
    entry.run = Some("i11".into());
    store.task(&a, entry).unwrap();
    assert!(store.toggle(&a, report, true).is_err());
    assert!(!store.view(&a, &Local).unwrap().fit.contains(&report));
    a.checks = vec![check(true)];
    let v = store.view(&a, &Local).unwrap();
    let t = v.tasks.iter().find(|t| t.id == report).unwrap();
    assert!(t.available && !t.done);
    assert!(v.fit.contains(&report));
    a.checks.clear();
    // Persist actual success even when the run leaves the in-memory journal.
    store.toggle(&a, report, true).unwrap();
    assert!(
        store
            .view(&a, &Local)
            .unwrap()
            .tasks
            .iter()
            .find(|t| t.id == report)
            .unwrap()
            .done
    );
}

#[test]
fn day_widgets_timer_pause_extend_and_skip_are_independent_of_other_alarms() {
    let store = day();
    let mut a = available(at(10, 12, 0), vec![]);
    let id = store
        .signal(
            &a,
            SignalEntry::Timer {
                title: "Чай".into(),
                seconds: 240,
                sound: Sound::Quiet,
            },
        )
        .unwrap();
    let daily = store
        .signal(
            &a,
            SignalEntry::Alarm {
                title: "Выходить".into(),
                when: "2026-11-10T18:10".into(),
                repeat: "daily".into(),
                sound: Sound::Bell,
            },
        )
        .unwrap();
    a.now += 90;
    let edit = |now: i64, id, change| {
        let seen = store
            .view(&available(now, vec![]), &Local)?
            .signals
            .into_iter()
            .find(|s| s.id == id)
            .ok_or(DayError::Changed)?;
        store.adjust(now, id, seen.stamp(), change)
    };
    edit(a.now, id, Adjust::Pause).unwrap();
    assert!(edit(a.now, id, Adjust::Pause).is_err());
    edit(a.now, id, Adjust::Extend { seconds: 300 }).unwrap();
    edit(a.now, daily, Adjust::Skip).unwrap();
    let clock = ReminderStore::new(store.db.clone());
    a.now += 3600;
    assert!(clock.take_due(a.now).unwrap().is_empty());
    let paused = store.view(&a, &Local).unwrap();
    assert_eq!(
        paused.signals.iter().find(|s| s.id == id).unwrap().paused,
        Some(450)
    );
    assert_eq!(
        paused.signals.iter().find(|s| s.id == daily).unwrap().due,
        at(11, 18, 10)
    );
    edit(a.now, id, Adjust::Resume).unwrap();
    assert!(clock.take_due(a.now + 449).unwrap().is_empty());
    let due = clock.take_due(a.now + 450).unwrap();
    assert_eq!(due[0].text, "Чай");
    assert_eq!(due[0].sound, Sound::Quiet);
    assert!(edit(a.now, id, Adjust::Resume).is_err());
    assert!(store
        .signal(
            &a,
            SignalEntry::Timer {
                title: " ".into(),
                seconds: 0,
                sound: Sound::Voice
            }
        )
        .is_err());
}

#[test]
fn day_widgets_do_not_turn_quotes_into_summaries_or_reassign_sources() {
    let store = day();
    let a = available(at(10, 18, 35), meetings(""));
    let source = Excerpt::new("Смета • Writer", "Итого 80 ₽", "instance-a").unwrap();
    let id = store
        .note(
            &a,
            NoteEntry {
                id: None,
                title: "Смысл".into(),
                body: "Мой вывод".into(),
                event: a.until.clone(),
            },
            Some(source),
        )
        .unwrap();
    let new = Excerpt::new("Смета • Writer", "Итого 90 ₽", "instance-a").unwrap();
    let other = Excerpt::new("Смета • Writer", "Итого 100 ₽", "instance-b").unwrap();
    assert!(store.compare(id, other).is_err());
    store.compare(id, new).unwrap();
    let v = store.view(&a, &Local).unwrap();
    let note = &v.notes[0];
    assert_eq!(note.body, "Мой вывод");
    assert_eq!(note.quote.as_deref(), Some("Итого 80 ₽"));
    assert_eq!(note.latest.as_deref(), Some("Итого 90 ₽"));
    assert_ne!(note.version, note.revision);
    assert_eq!(note.event, a.until);
    let todo = store.note_task(id).unwrap();
    assert!(store
        .view(&a, &Local)
        .unwrap()
        .tasks
        .iter()
        .any(|t| t.id == todo && t.text == "Смысл" && !t.done));
    assert_eq!(store.view(&a, &Local).unwrap().notes[0].quote, note.quote);
}

#[test]
fn day_widgets_sleep_does_not_release_an_obsolete_event_alarm_or_rebind_a_new_feed() {
    let store = day();
    let mut a = available(at(10, 18, 35), meetings(""));
    let first = a.items[0].key.clone();
    let id = store
        .signal(
            &a,
            SignalEntry::Before {
                event: first,
                lead: 5,
                sound: Sound::Quiet,
            },
        )
        .unwrap();
    let tea = store
        .signal(
            &a,
            SignalEntry::Timer {
                title: "Чай".into(),
                seconds: 30,
                sound: Sound::Bell,
            },
        )
        .unwrap();
    let clock = ReminderStore::new(store.db.clone());
    let after = at(10, 19, 5);
    let got = clock.take_ready(after, false).unwrap();
    assert_eq!(got.iter().map(|r| r.id).collect::<Vec<_>>(), [tea]);
    a.items = meetings(MOVED);
    a.now = after;
    store.sync_events(&a).unwrap();
    assert!(clock.take_ready(after, true).unwrap().is_empty());
    assert!(store
        .view(&a, &Local)
        .unwrap()
        .signals
        .iter()
        .any(|s| s.id == id));
    a.items[0].key = "different-feed".to_string();
    store.sync_events(&a).unwrap();
    assert!(clock.take_ready(at(10, 20, 0), true).unwrap().is_empty());
}

#[test]
fn day_widgets_late_click_cannot_skip_two_occurrences_or_report_success_before_the_run() {
    assert!(!clock_gap(None, 100));
    assert!(!clock_gap(Some(100), 101));
    assert!(clock_gap(Some(100), 108));
    assert!(clock_gap(Some(100), 90));
    let a = available(at(10, 12, 0), vec![]);
    let store = day();
    let id = store
        .signal(
            &a,
            SignalEntry::Alarm {
                title: "Проверка".into(),
                when: "2026-11-10T18:10".into(),
                repeat: "daily".into(),
                sound: Sound::Quiet,
            },
        )
        .unwrap();
    let before = store.view(&a, &Local).unwrap().signals.remove(0).stamp();
    store.adjust(a.now, id, before, Adjust::Skip).unwrap();
    assert!(store.adjust(a.now, id, before, Adjust::Skip).is_err());
    assert_eq!(
        store.view(&a, &Local).unwrap().signals[0].due,
        at(11, 18, 10)
    );
    let mut v = available(a.now, vec![]);
    v.checks.push(Check {
        run: "ver".into(),
        job: 12,
        title: "Сборка".into(),
        passed: false,
    });
    let mut t = task("Подписать", Some(5), None);
    t.run = Some("ver".into());
    let task_id = store.task(&v, t).unwrap();
    assert!(store.finish_task(task_id, true, &[]).is_err());
    store.record_pass("unrelated").unwrap();
    assert!(store.finish_task(task_id, true, &[]).is_err());
    store.record_pass("ver").unwrap();
    store.finish_task(task_id, true, &[]).unwrap();
}
