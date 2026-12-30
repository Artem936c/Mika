use super::*;
use crate::{flow::Library, hotkeys::HOTKEYS};
use chrono::{NaiveDate, NaiveTime};
use serde_json::json;
fn clock(day: u32, h: u32, m: u32) -> Clock {
    let wall = NaiveDate::from_ymd_opt(2026, 3, day)
        .unwrap()
        .and_time(NaiveTime::from_hms_opt(h, m, 0).unwrap());
    Clock::at(wall, wall.and_utc().timestamp_millis())
}
fn sample(db: &Db, phrase: &str) -> Version {
    let f=serde_json::from_value(json!({
        "v":1,"name":"Add up","phrase":phrase,"first":"s1","no_search":false,
        "params":[{"id":"p1","name":"Numbers","kind":"list","preset":"10;20"}],
        "nodes":[{"id":"s1","label":"","op":{"kind":"do","job":"sum","args":["p1"]},"next":"end","fallback":"stop"}]
    })).unwrap();
    Library::new(db).save(None, &f).unwrap()
}
fn custom() -> BTreeMap<String, String> {
    BTreeMap::new()
}
fn conf() -> Config {
    Config {
        enabled: true,
        say: true,
        widget: true,
        shortcut: Some("Ctrl+Alt+F8".into()),
        schedule: Some(When {
            days: 31,
            minute: 540,
        }),
        job: Some(Event::Finished),
    }
}
fn bind(db: &Db) -> Rule {
    let v = sample(db, "сумма за месяц");
    Book::new(db)
        .save(v, None, conf(), &custom(), clock(2, 8, 0))
        .unwrap()
}
#[test]
fn one_flow_four_manual_origins_and_no_fuzzy_match() {
    let db = Db::open_in_memory().unwrap();
    let rule = bind(&db);
    let b = Book::new(&db);
    assert_eq!(b.enabled().unwrap(), vec![rule.clone()]);
    for source in [Origin::Voice, Origin::Chat] {
        for text in [
            "Мика, запусти команду «Сумма за месяц»!",
            "Запусти команду сумма за месяц.",
        ] {
            let hits = b.words(source, text, &["Мика"]).unwrap().unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].id, rule.id);
        }
        assert!(b.words(source, "сумма за месяц", &[]).unwrap().is_none());
        assert!(b
            .words(source, "запусти команду сумма за месяц и отправь", &[])
            .unwrap()
            .unwrap()
            .is_empty());
        assert!(b
            .words(source, "не запусти команду сумма за месяц", &[])
            .unwrap()
            .is_none());
    }
    for source in [Origin::Widget, Origin::Shortcut] {
        assert_eq!(b.manual(rule.id, source).unwrap(), rule);
    }
    for source in [Origin::Job, Origin::Clock] {
        assert!(b.manual(rule.id, source).is_err());
        assert!(b
            .words(source, "запусти команду сумма за месяц", &[])
            .is_err());
    }
    let other = sample(&db, "сумма за месяц");
    assert!(matches!(
        b.save(other, None, conf(), &custom(), clock(2, 8, 1)),
        Err(Error::Collision)
    ));
    b.save(
        other,
        None,
        Config {
            shortcut: None,
            ..conf()
        },
        &custom(),
        clock(2, 8, 1),
    )
    .unwrap();
    assert_eq!(
        b.words(Origin::Chat, "запусти команду сумма за месяц", &[])
            .unwrap()
            .unwrap()
            .len(),
        2
    );
    let lib = Library::new(&db);
    let f = lib.read(rule.version).unwrap();
    let next = lib.save(Some(rule.version), &f).unwrap();
    assert!(b.manual(rule.id, Origin::Widget).is_err());
    assert!(b.get(next).unwrap().is_none());
    assert_eq!(b.enabled().unwrap().len(), 1);
    assert!(b
        .save(
            next,
            None,
            Config {
                shortcut: Some(HOTKEYS[0].defaults[0].into()),
                ..conf()
            },
            &custom(),
            clock(2, 8, 2)
        )
        .is_err());
}

fn job(run: &str) -> Completed {
    Completed {
        job: 12,
        run: run.into(),
        seq: 31,
        at: clock(2, 8, 30).ms,
        failed: false,
    }
}
#[test]
fn event_offers_outside_matching_task() {
    let db = Db::open_in_memory().unwrap();
    let rule = bind(&db);
    let b = Book::new(&db);
    let event = rule.event(&job("a")).unwrap();
    assert_eq!(route_start(&event, None), Route::Offer);
    let matching = Permit {
        rule: rule.id,
        version: rule.version,
        signal: Target::Job {
            job: 12,
            run: "a".into(),
        },
        live: true,
    };
    assert_eq!(route_start(&event, Some(&matching)), Route::Run);
    for p in [
        Permit {
            live: false,
            ..matching.clone()
        },
        Permit {
            rule: 88,
            ..matching.clone()
        },
        Permit {
            version: Version { id: 4, revision: 1 },
            ..matching.clone()
        },
        Permit {
            signal: Target::Job {
                job: 12,
                run: "b".into(),
            },
            ..matching.clone()
        },
        Permit {
            signal: Target::Clock(1),
            ..matching.clone()
        },
    ] {
        assert_eq!(route_start(&event, Some(&p)), Route::Offer)
    }
    assert_eq!(b.receive(&event, Some(&matching)).unwrap(), Route::Run);
    assert_eq!(b.receive(&event, None).unwrap(), Route::Duplicate);
    assert!(b.offers().unwrap().is_empty());
    let fresh = rule.event(&job("b")).unwrap();
    assert_eq!(b.receive(&fresh, Some(&matching)).unwrap(), Route::Offer);
    assert_eq!(
        b.receive(&fresh, Some(&matching)).unwrap(),
        Route::Duplicate
    );
    let offer = b.offers().unwrap().remove(0);
    assert_eq!(offer.rule.id, rule.id);
    assert_eq!(offer.origin, Origin::Job);
    b.resolve(offer.id, true).unwrap();
    assert!(b.resolve(offer.id, true).is_err());
    assert!(b.offers().unwrap().is_empty());
    assert!(rule
        .event(&Completed {
            at: clock(2, 7, 59).ms,
            ..job("early")
        })
        .is_none());
    let again = b
        .save(
            rule.version,
            Some(rule.id),
            Config {
                enabled: false,
                ..conf()
            },
            &custom(),
            clock(2, 9, 1),
        )
        .unwrap();
    assert!(b.receive(&event, Some(&matching)).is_err());
    assert!(b.enabled().unwrap().is_empty());
    assert!(b.manual(again.id, Origin::Shortcut).is_err());
    assert!(b
        .save(
            rule.version,
            Some(rule.id),
            conf(),
            &custom(),
            clock(2, 9, 2)
        )
        .is_err());
    assert!(Library::new(&db).current(rule.version).unwrap());
}
#[test]
fn one_weekday_offer_survives_restart_oversleep_and_repeated_wall_time() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("days.db");
    let rule;
    {
        let db = Db::open(&file).unwrap();
        rule = bind(&db);
        assert!(rule.due(clock(2, 8, 59)).is_none());
        let due = rule.due(clock(2, 9, 0)).unwrap();
        let key = rule.next_clock(clock(2, 8, 59)).unwrap();
        let permit = Permit {
            rule: rule.id,
            version: rule.version,
            signal: Target::Clock(key),
            live: true,
        };
        assert_eq!(
            Book::new(&db).receive(&due, Some(&permit)).unwrap(),
            Route::Run
        )
    }
    let db = Db::open(&file).unwrap();
    let b = Book::new(&db);
    let mut repeated = clock(2, 9, 0);
    repeated.ms += 3600000;
    assert_eq!(
        b.receive(&rule.due(repeated).unwrap(), None).unwrap(),
        Route::Duplicate
    );
    let missed = rule.due(clock(3, 12, 37)).unwrap();
    assert!(missed.late);
    let key = rule.next_clock(clock(2, 14, 0)).unwrap();
    let permit = Permit {
        rule: rule.id,
        version: rule.version,
        signal: Target::Clock(key),
        live: true,
    };
    assert_eq!(b.receive(&missed, Some(&permit)).unwrap(), Route::Offer);
    assert_eq!(b.receive(&missed, None).unwrap(), Route::Duplicate);
    assert!(rule.due(clock(8, 9, 0)).is_none());
    let monday = rule.due(clock(9, 9, 0)).unwrap();
    assert_eq!(b.receive(&monday, Some(&permit)).unwrap(), Route::Offer);
    assert_eq!(b.offers().unwrap().len(), 2);
    let off = b
        .save(
            rule.version,
            Some(rule.id),
            Config {
                enabled: false,
                ..conf()
            },
            &custom(),
            clock(10, 9, 0),
        )
        .unwrap();
    assert!(b.offers().unwrap().is_empty());
    assert!(!off.config.enabled);
}

#[test]
fn deleting_and_restoring_a_command_never_restarts_its_binding() {
    let db = Db::open_in_memory().unwrap();
    let b = Book::new(&db);
    let rule = bind(&db);
    let event = rule.event(&job("a")).unwrap();
    assert_eq!(b.receive(&event, None).unwrap(), Route::Offer);
    let raw: String = db
        .with(|c| c.query_row("SELECT body FROM flow_revisions", [], |r| r.get(0)))
        .unwrap();
    Library::new(&db).remove(rule.version).unwrap();
    assert!(b.enabled().unwrap().is_empty());
    db.with(|c| {
        c.execute(
            "INSERT INTO flow_revisions VALUES(?1,?2,?3,?4)",
            rusqlite::params![rule.version.id, rule.version.revision, 1, raw],
        )
    })
    .unwrap();
    assert!(b.enabled().unwrap().is_empty());
    assert!(b.offers().unwrap().is_empty());
    assert!(b.manual(rule.id, Origin::Shortcut).is_err());
}
#[test]
fn disabled_rules_do_not_fire_even_if_the_same_time_or_job_is_seen_again() {
    let db = Db::open_in_memory().unwrap();
    let v = sample(&db, "ready");
    let b = Book::new(&db);
    let no = Config {
        enabled: false,
        ..conf()
    };
    let rule = b
        .save(v, None, no.clone(), &custom(), clock(2, 7, 0))
        .unwrap();
    assert!(rule.event(&job("a")).is_none());
    assert!(rule.due(clock(2, 9, 0)).is_none());
    for schedule in [
        When { days: 0, minute: 1 },
        When {
            days: 128,
            minute: 0,
        },
        When {
            days: 15,
            minute: 1440,
        },
    ] {
        assert!(b
            .save(
                v,
                Some(rule.id),
                Config {
                    schedule: Some(schedule),
                    ..conf()
                },
                &custom(),
                clock(2, 7, 1)
            )
            .is_err());
    }
    let updated = b
        .save(
            v,
            Some(rule.id),
            Config {
                job: Some(Event::Failed),
                ..conf()
            },
            &custom(),
            clock(2, 7, 2),
        )
        .unwrap();
    let mut done = job("complete");
    assert!(updated.event(&done).is_none());
    done.failed = true;
    let signal = updated.event(&done).unwrap();
    assert_eq!(b.receive(&signal, None).unwrap(), Route::Offer);
    assert_eq!(b.receive(&signal, None).unwrap(), Route::Duplicate);
    let offered = b.offers().unwrap().pop().unwrap();
    b.resolve(offered.id, false).unwrap();
    assert!(b.resolve(offered.id, true).is_err());
    assert!(b.offers().unwrap().is_empty())
}

fn order() -> crate::work_order::OrderContext {
    use crate::work_order::{Goal, OrderContext, Scope, WorkOrders};
    let orders = WorkOrders::new(crate::EventBus::new(16));
    let id = orders.begin(Goal::new("Sum"), Scope::default());
    let owner = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    assert!(owner.claim_control());
    owner
}
#[tokio::test]
async fn an_active_binding_allows_one_exact_job_then_the_lease_is_gone() {
    let db = Db::open_in_memory().unwrap();
    let book = Book::new(&db);
    let rule = bind(&db);
    let o = order();
    let gate = Gate::default();
    let one = rule.event(&job("right")).unwrap();
    let two = rule.event(&job("other")).unwrap();
    let t = gate.arm(&o, &rule, one.target().clone()).unwrap();
    assert_eq!(gate.notify(&book, &two, true).unwrap(), Route::Offer);
    assert_eq!(gate.notify(&book, &one, true).unwrap(), Route::Run);
    assert_eq!(gate.notify(&book, &one, true).unwrap(), Route::Duplicate);
    assert!(t.ready(&book).await.is_ok());
    assert_eq!(book.offers().unwrap().len(), 1);
    let third = rule.event(&job("third")).unwrap();
    let pending = gate.arm(&o, &rule, third.target().clone()).unwrap();
    o.orders.stop_control();
    assert_eq!(gate.notify(&book, &third, true).unwrap(), Route::Offer);
    assert!(pending.ready(&book).await.is_err());
    assert_eq!(book.offers().unwrap().len(), 2);
}
#[tokio::test]
async fn a_late_wake_or_a_changed_flow_revokes_the_wait_instead_of_running() {
    let db = Db::open_in_memory().unwrap();
    let book = Book::new(&db);
    let rule = bind(&db);
    let o = order();
    let gate = Gate::default();
    let late = rule.due(clock(2, 9, 3)).unwrap();
    let t = gate.arm(&o, &rule, late.target().clone()).unwrap();
    assert_eq!(gate.notify(&book, &late, true).unwrap(), Route::Offer);
    assert!(t.ready(&book).await.is_err());
    let when = rule.event(&job("next")).unwrap();
    let t = gate.arm(&o, &rule, when.target().clone()).unwrap();
    Library::new(&db).remove(rule.version).unwrap();
    gate.retain(&book.enabled().unwrap());
    assert!(t.ready(&book).await.is_err());
    assert!(gate.notify(&book, &when, true).is_err());
}

#[tokio::test]
async fn after_suspend_no_wait_can_inherit_a_later_day_or_retry() {
    let db = Db::open_in_memory().unwrap();
    let book = Book::new(&db);
    let rule = bind(&db);
    let o = order();
    let gate = Gate::default();
    let target = Target::Clock(rule.next_clock(clock(2, 8, 30)).unwrap());
    let t = gate.arm(&o, &rule, target.clone()).unwrap();
    assert_eq!(gate.target(), Some(target));
    gate.expire(clock(3, 9, 0));
    assert_eq!(gate.target(), None);
    assert!(t.ready(&book).await.is_err());
    let target = rule.event(&job("first")).unwrap().target().clone();
    let t = gate.arm(&o, &rule, target.clone()).unwrap();
    drop(t);
    assert_eq!(gate.target(), None);
    let t = gate.arm(&o, &rule, target).unwrap();
    gate.stop();
    assert!(t.ready(&book).await.is_err());
}

#[tokio::test]
async fn real_local_sum_consumes_one_ticket_for_each_manual_path() {
    use crate::{
        bgjobs::JobBoard,
        flow_run::{prepare, Data, Local},
        work_order::WorkOrders,
        EventBus,
    };
    let db = Db::open_in_memory().unwrap();
    let rule = bind(&db);
    let book = Book::new(&db);
    let manual = Manual::default();
    let bus = EventBus::new(20);
    let orders = WorkOrders::new(bus.clone());
    let jobs = JobBoard::new(bus);
    for source in [
        Origin::Widget,
        Origin::Chat,
        Origin::Voice,
        Origin::Shortcut,
    ] {
        let id = manual.store(orders.queue_local(), source, vec![rule.clone()]);
        assert_eq!(manual.candidates(&book, id).unwrap().0, source);
        assert!(manual.take(&book, id, rule.version).is_err());
        let launch = manual.choose(&book, id, rule.id).unwrap();
        assert_ne!(id, launch.ticket);
        assert!(manual.choose(&book, id, rule.id).is_err());
        let (grant, bound) = manual
            .take(&book, launch.ticket, launch.rule.version)
            .unwrap();
        assert_eq!(bound, rule.id);
        let prepared = prepare(&Library::new(&db), launch.rule.version, &BTreeMap::new()).unwrap();
        let report = grant
            .run("sum", async {
                let order = crate::work_order::current().unwrap();
                let runtime = Local::new(&order, &jobs, prepared.runs);
                runtime.execute(&prepared.plan).await
            })
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            report.steps[0].data,
            Data::Sum {
                value: "30".into(),
                count: 2
            }
        );
        assert!(manual.take(&book, launch.ticket, rule.version).is_err());
    }
    let id = manual.store(orders.queue_local(), Origin::Voice, vec![rule.clone()]);
    orders.stop_control();
    assert!(manual.choose(&book, id, rule.id).is_err());
    let id = manual.store(orders.queue_local(), Origin::Chat, vec![rule.clone()]);
    let ticket = manual.choose(&book, id, rule.id).unwrap().ticket;
    orders.stop_control();
    assert!(manual.take(&book, ticket, rule.version).is_err());
}

#[test]
fn removing_only_the_launch_rule_clears_proposals_and_leaves_the_command() {
    let db = Db::open_in_memory().unwrap();
    let book = Book::new(&db);
    let rule = bind(&db);
    let signal = rule.event(&job("never-store-this-run")).unwrap();
    book.receive(&signal, None).unwrap();
    let offer = book.offers().unwrap().pop().unwrap();
    assert_eq!(offer.job, Some(12));
    assert!(!serde_json::to_string(&offer)
        .unwrap()
        .contains("never-store-this-run"));
    assert!(book.forget(rule.version, rule.id + 1).is_err());
    assert_eq!(book.offers().unwrap().len(), 1);
    book.forget(rule.version, rule.id).unwrap();
    assert!(book.offers().unwrap().is_empty());
    assert!(book.resolve(offer.id, true).is_err());
    assert!(book.get(rule.version).unwrap().is_none());
    assert!(Library::new(&db).read(rule.version).is_ok());
}
