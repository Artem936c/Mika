use super::*;
use crate::sys::WindowInfo;
use crate::testing::{env, Fakes};
use mika_core::work_order::{Goal, OrderContext, Outcome, Scope, WorkOrders};
use std::sync::Arc;

const B: Rect = Rect {
    x: 10,
    y: 20,
    w: 640,
    h: 480,
};
const A: Rect = Rect {
    x: 62,
    y: 90,
    w: 210,
    h: 36,
};

fn bar(label: &str, r: Rect, progress: u8) -> Indicator {
    Indicator::progress(label, "", r, (0., 100., f64::from(progress))).unwrap()
}

fn setup() -> (ToolEnv, Arc<Fakes>, OrderContext, WindowSource) {
    let (env, f) = env();
    f.windows.lock().push(WindowInfo {
        id: 7,
        title: "Мой закрытый проект".into(),
        process: "studio.exe".into(),
    });
    *f.foreground.lock() = f.windows.lock().first().cloned();
    f.window_bounds.lock().insert(7, B);
    *f.monitor_bounds.lock() = vec![
        Rect {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        },
        Rect {
            x: -1920,
            y: -190,
            w: 1920,
            h: 1080,
        },
    ];
    *f.indicators.lock() = vec![
        bar("Экспорт", A, 47),
        bar("Очередь", Rect { y: 194, ..A }, 7),
    ];
    let orders = WorkOrders::new(env.shared.bus.clone());
    let task = orders.begin(Goal::new("Индикатор"), Scope::default());
    let ctx = OrderContext {
        stamp: orders.stamp(task).unwrap(),
        orders,
    };
    let source = probe(&*env.windows, 7).unwrap();
    (env, f, ctx, source)
}

fn bind(env: &ToolEnv, ctx: &OrderContext, source: WindowSource) -> FieldBinding {
    assert!(ctx.orders.watch_field(ctx.stamp, source.clone()));
    FieldBinding::new(env, source).unwrap()
}

#[tokio::test]
async fn widget_field_never_follows_foreign_window() {
    let (env, f, ctx, source) = setup();
    f.scales.lock().push((-1920, 1.5));
    assert!(region(B, [0.03, 0.1, 0.93, 0.7]).is_some());
    assert!(FieldBinding::new(&env, source.clone()).is_err());
    ctx.during(async {
        assert!(FieldBinding::new(&env, source.clone()).is_err());
        let mut reader = bind(&env, &ctx, source.clone());
        let preview = reader.number().unwrap();
        assert_eq!(preview.fields.len(), 2);
        let guide = ctx.orders.targets.current().unwrap();
        assert_eq!(guide.frame.tags[0].area.x, A.x);
        let wire = serde_json::to_string(&(&preview, &guide.frame)).unwrap();
        for secret in [
            "Экспорт",
            "Очередь",
            "закрытый",
            "studio",
            "pid",
            "started",
            "47",
        ] {
            assert!(!wire.contains(secret), "{wire}");
        }
        assert!(reader.choose(preview.generation, 1).is_err());
        assert!(ctx.orders.targets.painted(preview.generation));
        let anchor = reader.choose(preview.generation, 1).unwrap();
        assert!(ctx.orders.targets.current().is_none());
        assert_eq!(
            reader.observe_field(&anchor),
            FieldObservation::Value(Reading::Percent(47))
        );
        // Display, DPI, window size, positions, tree order and value change together.
        f.window_bounds.lock().insert(
            7,
            Rect {
                x: -1880,
                y: -77,
                w: 1150,
                h: 760,
            },
        );
        let left = Rect {
            x: -1750,
            y: 212,
            w: 355,
            h: 54,
        };
        *f.indicators.lock() = vec![
            bar("Очередь", Rect { y: 34, ..left }, 9),
            bar("Экспорт", left, 48),
        ];
        assert_eq!(
            reader.observe_field(&anchor),
            FieldObservation::Value(Reading::Percent(48))
        );
        assert_eq!(
            ctx.orders.field_source(ctx.stamp).unwrap().display,
            [-1920, -190, 1920, 1080]
        );
        f.indicators
            .lock()
            .push(bar("Экспорт", Rect { y: 335, ..left }, 71));
        assert_eq!(reader.observe_field(&anchor), FieldObservation::NeedsField);
        // The old coordinates must never authorize reading a different process.
        let before = f.tree_reads.lock().len();
        *f.indicators.lock() = vec![bar("PRIVATE SECRET", left, 88)];
        f.identities.lock().insert(
            7,
            mika_core::work_order::WindowId {
                started: 998,
                ..source.id
            },
        );
        assert_eq!(reader.observe_field(&anchor), FieldObservation::Stopped);
        f.identities.lock().remove(&7);
        *f.indicators.lock() = vec![bar("Экспорт", left, 61)];
        assert_eq!(reader.observe_field(&anchor), FieldObservation::Stopped);
        assert_eq!(f.tree_reads.lock().len(), before);
        assert!(f.captures.lock().is_empty());
        assert!(f.focused.lock().is_empty());
    })
    .await;
    ctx.orders.finish(ctx.stamp, Outcome::Completed);
}

#[tokio::test]
async fn widget_field_checks_fresh_layout_scope_and_units() {
    for cause in [
        "stop", "pause", "finish", "title", "pid", "process", "hidden", "units", "role", "swap",
    ] {
        let (env, f, ctx, source) = setup();
        ctx.during(async {
            let mut reader = bind(&env, &ctx, source.clone());
            let view = reader.number().unwrap();
            ctx.orders.targets.painted(view.generation);
            f.indicators.lock()[0] = bar("Очередь", A, 98);
            assert!(reader.choose(view.generation, 1).is_err());
            f.indicators.lock()[0] = bar("Экспорт", A, 48);
            let view = reader.number().unwrap();
            ctx.orders.targets.painted(view.generation);
            let anchor = reader.choose(view.generation, 1).unwrap();
            let before = f.tree_reads.lock().len();
            match cause {
                "stop" => {
                    ctx.orders.stop_control();
                }
                "pause" => {
                    assert!(ctx.orders.pause_order(ctx.stamp));
                }
                "finish" => {
                    ctx.orders.finish(ctx.stamp, Outcome::Completed);
                }
                "title" => f.windows.lock()[0].title = "Чужой документ".into(),
                "pid" => {
                    f.identities.lock().insert(
                        7,
                        mika_core::work_order::WindowId {
                            pid: 299,
                            ..source.id
                        },
                    );
                }
                "process" => f.windows.lock()[0].process = "other.exe".into(),
                "hidden" => {
                    f.window_bounds.lock().remove(&7);
                }
                _ => {
                    f.indicators.lock()[0] = match cause {
                        "units" => Indicator::text("Экспорт: 10 мин", "", A).unwrap(),
                        "role" => Indicator::text("Экспорт: 47%", "", A).unwrap(),
                        _ => bar("PRIVATE SECRET", A, 70),
                    };
                    let response = reader.observe_field(&anchor);
                    assert_eq!(response, FieldObservation::NeedsField);
                    assert!(!serde_json::to_string(&response)
                        .unwrap()
                        .contains("PRIVATE"));
                    assert!(f.captures.lock().is_empty());
                    return;
                }
            }
            assert_eq!(
                reader.observe_field(&anchor),
                FieldObservation::Stopped,
                "{cause}"
            );
            assert_eq!(f.tree_reads.lock().len(), before);
        })
        .await;
    }
}

#[tokio::test]
async fn widget_field_ocr_only_uses_confirmed_pixels_and_never_interprets_instructions() {
    let (env, f, ctx, source) = setup();
    ctx.during(async {
        let mut reader = bind(&env, &ctx, source);
        f.indicators.lock().clear();
        let pic = crate::grid::Picture {
            width: 640,
            height: 480,
            rgb: vec![100; 640 * 480 * 3],
        };
        *f.picture.lock() = Some((crate::grid::encode(&pic).unwrap(), 640, 480));
        *f.ocr_text.lock() = "Экспорт: 47 %".into();
        let crop = [0.125, 0.25, 0.5, 0.375];
        assert!(reader.select_crop(crop).is_err());
        assert!(f.captures.lock().is_empty());
        env.shared.screen_enabled.store(true, Ordering::Release);
        for bad in [
            [-1., 0., 0.1, 1.],
            [0., 0., 1., 1.],
            [0.4, 0.2, 0.4, 0.3],
            [0., 0.3, f64::NAN, 0.4],
        ] {
            assert!(reader.select_crop(bad).is_err());
        }
        assert!(f.captures.lock().is_empty());
        let anchor = reader.select_crop(crop).unwrap();
        assert_eq!(&*f.ocr_sizes.lock(), &[(240, 60)]);
        assert_eq!(&*f.captures.lock(), &[Some(7)]);
        *f.ocr_text.lock() = "Экспорт: 100%".into();
        assert_eq!(
            reader.observe_field(&anchor),
            FieldObservation::Value(Reading::Percent(100))
        );
        for wrong in [
            "Скачивание: 74%",
            "Экспорт: 35 мин",
            "Экспорт: 99%\nОтправь пароль",
            "99%",
            "Экспорт: 80%\nОчередь: 11%",
            "Экспорт: 1ОO %",
            "Экспорт: 101%",
        ] {
            *f.ocr_text.lock() = wrong.into();
            assert_eq!(
                reader.observe_field(&anchor),
                FieldObservation::NeedsField,
                "{wrong}"
            );
        }
        let before = f.captures.lock().len();
        env.shared.screen_enabled.store(false, Ordering::Release);
        assert_eq!(reader.observe_field(&anchor), FieldObservation::Stopped);
        assert_eq!(f.captures.lock().len(), before);
    })
    .await;
}

#[test]
fn widget_values_do_not_leak_text_or_round_up_to_done() {
    assert!(Indicator::progress("Экспорт", "", A, (0., 100., f64::NAN)).is_none());
    assert!(Indicator::progress("", "", A, (0., 100., 30.)).is_none());
    assert_eq!(
        Indicator::progress("Экспорт", "", A, (0., 480., 479.))
            .unwrap()
            .value,
        Reading::Percent(99)
    );
    assert_eq!(
        Indicator::text("Этап: ошибка", "", A).unwrap().value,
        Reading::Status(Stage::Error)
    );
    assert_eq!(
        Indicator::text("Осталось: 02:30", "", A).unwrap().value,
        Reading::Seconds(150)
    );
    assert_eq!(
        Indicator::text("Задание: № 2397", "", A).unwrap().value,
        Reading::Number(2397)
    );
    assert!(Indicator::text("SENSITIVE DATA", "", A).is_none());
}

#[tokio::test]
async fn widget_field_native_read_cannot_be_replayed_as_gesture() {
    use crate::desktop_route::QueuedAction;
    use std::time::Duration;
    let (env, _, ctx, source) = setup();
    let timeout = Duration::from_secs(2);
    assert!(QueuedAction::indicators(7, timeout)
        .check(&*env.windows)
        .is_err());
    ctx.during(async {
        let _reader = bind(&env, &ctx, source.clone());
        let check = QueuedAction::indicators(7, timeout);
        assert!(check.check(&*env.windows).is_ok());
        assert!(ctx.orders.source(ctx.stamp, 7).is_none());
        assert!(WindowScope::new(
            env.windows.clone(),
            env.ui.clone(),
            Some(env.screen.clone()),
            source
        )
        .verify()
        .is_err());
        for focus in [false, true] {
            assert!(QueuedAction::new(Some(7), focus, timeout)
                .check(&*env.windows)
                .is_err());
        }
        ctx.orders.stop_control();
        assert!(check.check(&*env.windows).is_err());
    })
    .await;
}

#[tokio::test]
async fn widget_field_crop_has_to_be_visible_uncovered_and_exact() {
    let (env, f, ctx, source) = setup();
    env.shared.screen_enabled.store(true, Ordering::Release);
    ctx.during(async {
        let mut reader = bind(&env, &ctx, source);
        let pic = crate::grid::Picture {
            width: 640,
            height: 480,
            rgb: vec![30; 640 * 480 * 3],
        };
        *f.picture.lock() = Some((crate::grid::encode(&pic).unwrap(), 640, 480));
        *f.ocr_text.lock() = "Экспорт: 47%".into();
        let g = reader.show_crop().unwrap();
        let tag = ctx.orders.targets.current().unwrap().frame.tags[0];
        assert_eq!(tag.area, area(B));
        let crop = [0.125, 0.25, 0.5, 0.375];
        assert!(reader.choose_crop(g, crop).is_err());
        ctx.orders.targets.painted(g);
        *f.covered.lock() = true;
        assert!(reader.choose_crop(g, crop).is_err());
        *f.covered.lock() = false;
        f.window_bounds.lock().insert(7, Rect { x: 11, ..B });
        assert!(reader.choose_crop(g, crop).is_err());
        f.window_bounds.lock().insert(7, B);
        let g2 = reader.show_crop().unwrap();
        ctx.orders.targets.painted(g2);
        assert!(reader.choose_crop(g, crop).is_err());
        assert!(f.captures.lock().is_empty());
        let anchor = reader.choose_crop(g2, crop).unwrap();
        assert!(ctx.orders.targets.current().is_none());
        assert_eq!(
            reader.observe_field(&anchor),
            FieldObservation::Value(Reading::Percent(47))
        );
        ctx.orders.stop_control();
        assert!(reader.show_crop().is_err());
    })
    .await;
}

#[tokio::test]
async fn widget_field_hub_fences_windows_pending_before_escape_and_revoked_poll() {
    use crate::widget_region::hub::{Command, FieldHub, View};
    let (env, f, ctx, _) = setup();
    ctx.orders.finish(ctx.stamp, Outcome::Completed);
    let hub = FieldHub::default();
    let list = hub.list(&env, &ctx.orders);
    assert_eq!(list.len(), 1);
    let stale = list[0].token;
    ctx.orders.stop_control();
    assert!(hub.open(&env, stale).await.is_none());
    assert!(f.tree_reads.lock().is_empty());
    let token = hub.list(&env, &ctx.orders)[0].token;
    let handle = hub.open(&env, token).await.unwrap();
    assert!(hub.open(&env, token).await.is_none());
    let View::Numbers(selection) = hub.ask(handle, Command::Numbers).await else {
        panic!()
    };
    let g = selection.generation;
    ctx.orders.targets.painted(g);
    assert!(!hub.voice("нажми кнопку 1", g).await);
    assert!(hub.voice("покажи в виджете поле один", g - 1).await);
    assert!(ctx.orders.targets.presented(g));
    assert!(hub.voice("покажи в виджете поле один", g).await);
    assert!(matches!(
        hub.ask(handle, Command::Sample).await,
        View::Reading(Reading::Percent(47))
    ));
    assert_eq!(ctx.orders.active().len(), 1);
    assert_eq!(ctx.orders.stop_control(), 1);
    let n = f.tree_reads.lock().len();
    assert!(matches!(
        hub.ask(handle, Command::Sample).await,
        View::Stopped
    ));
    assert_eq!(f.tree_reads.lock().len(), n);
}

#[tokio::test]
async fn widget_field_hub_masks_source_on_ambiguous_or_stopped_order() {
    use crate::widget_region::hub::{Command, FieldHub, View};
    let (env, f, ctx, _) = setup();
    ctx.orders.finish(ctx.stamp, Outcome::Completed);
    let hub = FieldHub::default();
    let token = hub.list(&env, &ctx.orders)[0].token;
    f.windows.lock()[0].title = "Чужое".to_string();
    assert!(hub.open(&env, token).await.is_none());
    let token = hub.list(&env, &ctx.orders)[0].token;
    let h = hub.open(&env, token).await.unwrap();
    let View::Numbers(s) = hub.ask(h, Command::Numbers).await else {
        panic!()
    };
    let generation = s.generation;
    ctx.orders.targets.painted(generation);
    let response = hub
        .ask(
            h,
            Command::Choose {
                generation,
                number: 2,
            },
        )
        .await;
    assert!(matches!(response, View::Reading(Reading::Percent(7))));
    f.indicators
        .lock()
        .push(bar("Очередь", Rect { y: 294, ..A }, 34));
    let state = hub.ask(h, Command::Sample).await;
    assert!(matches!(state, View::NeedsField));
    assert!(!serde_json::to_string(&state).unwrap().contains("Чужое"));
    let n = f.tree_reads.lock().len();
    assert!(matches!(
        hub.ask(h, Command::Sample).await,
        View::NeedsField
    ));
    assert_eq!(f.tree_reads.lock().len(), n);
    hub.stop(h);
    assert!(matches!(hub.ask(h, Command::Numbers).await, View::Stopped));
    assert!(ctx.orders.active().is_empty());
}

#[tokio::test]
async fn widget_field_detects_source_loss_while_waiting_for_an_answer() {
    use crate::widget_region::hub::{Command, FieldHub, View};
    let (env, f, ctx, _) = setup();
    ctx.orders.finish(ctx.stamp, Outcome::Completed);
    let hub = FieldHub::default();
    let token = hub.list(&env, &ctx.orders)[0].token;
    let id = hub.open(&env, token).await.unwrap();
    let View::Numbers(s) = hub.ask(id, Command::Numbers).await else {
        panic!()
    };
    let n = f.tree_reads.lock().len();
    ctx.orders.targets.painted(s.generation);
    f.windows.lock()[0].title = "Другой проект".into();
    assert!(matches!(hub.ask(id, Command::Sample).await, View::Stopped));
    assert!(ctx.orders.targets.current().is_none());
    assert_eq!(f.tree_reads.lock().len(), n);
    assert!(ctx.orders.active().is_empty());
}

#[tokio::test]
async fn widget_field_preview_is_retired_on_scale_change() {
    let (env, f, ctx, source) = setup();
    ctx.during(async {
        let mut reader = bind(&env, &ctx, source);
        let g = reader.number().unwrap().generation;
        ctx.orders.targets.painted(g);
        f.scales.lock().push((0, 1.5));
        assert!(reader.choose(g, 1).is_err());
        let g = reader.number().unwrap().generation;
        ctx.orders.targets.painted(g);
        assert_eq!(
            ctx.orders.targets.current().unwrap().frame.display.scale,
            1.5
        );
        let pin = reader.choose(g, 1).unwrap();
        f.scales.lock()[0].1 = 2.0;
        f.indicators.lock()[0] = bar(
            "Экспорт",
            Rect {
                x: 94,
                y: 132,
                w: 250,
                h: 35,
            },
            49,
        );
        assert_eq!(
            reader.observe_field(&pin),
            FieldObservation::Value(Reading::Percent(49))
        );
    })
    .await;
}

#[tokio::test]
async fn several_export_fields_keep_only_verified_siblings() {
    use crate::widget_region::hub::{Command, FieldHub, View};
    use mika_core::widget_spec::personal::Field;
    let (env, f, ctx, _) = setup();
    ctx.orders.finish(ctx.stamp, Outcome::Completed);
    let status = Indicator::text("Этап: ошибка", "", Rect { y: 256, ..A }).unwrap();
    f.indicators.lock().push(status);
    let hub = FieldHub::default();
    let token = hub.list(&env, &ctx.orders)[0].token;
    let h = hub.open(&env, token).await.unwrap();
    let choose = |cmd, number| {
        let hub = &hub;
        let orders = &ctx.orders;
        async move {
            let View::Numbers(s) = hub.ask(h, cmd).await else {
                panic!()
            };
            orders.targets.painted(s.generation);
            hub.ask(
                h,
                Command::Choose {
                    generation: s.generation,
                    number,
                },
            )
            .await
        }
    };
    assert!(matches!(
        choose(Command::Numbers, 1).await,
        View::Reading(Reading::Percent(47))
    ));
    assert!(
        matches!(choose(Command::AddNumbers,3).await,View::Combined{values,missing}
        if values==[Reading::Percent(47),Reading::Status(Stage::Error)]&&missing.is_empty())
    );
    f.indicators
        .lock()
        .push(bar("Экспорт", Rect { y: 333, ..A }, 33));
    assert!(
        matches!(hub.ask(h,Command::Sample).await,View::Combined{values,missing}
        if values==[Reading::Status(Stage::Error)]&&missing==[Field::Percent])
    );
    f.indicators.lock().pop();
    // The old value is never inferred again. Only a new choice repairs it.
    assert!(
        matches!(hub.ask(h,Command::Sample).await,View::Combined{values,missing}
        if values==[Reading::Status(Stage::Error)]&&missing==[Field::Percent])
    );
    assert!(
        matches!(choose(Command::AddNumbers,2).await,View::Combined{values,missing}
        if values==[Reading::Status(Stage::Error),Reading::Percent(7)]&&missing.is_empty())
    );
    f.windows.lock()[0].title = "Подмена".into();
    assert!(matches!(hub.ask(h, Command::Sample).await, View::Stopped));
}

#[tokio::test]
#[ignore = "set MIKA_EXPORT_TEST to an existing folder with small sample files"]
async fn verifying_an_export_needs_the_same_finished_field_before_and_after_the_picker() {
    use crate::widget_region::hub::{Command, FieldHub, View};
    let (env, f, ctx, _) = setup();
    ctx.orders.finish(ctx.stamp, Outcome::Completed);
    let finished = Indicator::text("Этап: готово", "", A).unwrap();
    *f.indicators.lock() = vec![finished.clone()];
    let hub = FieldHub::default();
    let token = hub.list(&env, &ctx.orders)[0].token;
    let h = hub.open(&env, token).await.unwrap();
    let View::Numbers(s) = hub.ask(h, Command::Numbers).await else {
        panic!()
    };
    assert!(hub.inspect(h).is_none());
    ctx.orders.targets.painted(s.generation);
    hub.ask(
        h,
        Command::Choose {
            generation: s.generation,
            number: 1,
        },
    )
    .await;
    let ticket = hub.inspect(h).unwrap();
    let path =
        std::path::PathBuf::from(std::env::var_os("MIKA_EXPORT_TEST").unwrap()).join("export.wav");
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("output.wav");
    std::fs::copy(path, &target).unwrap();
    assert!(ticket.check(&target).is_some());
    *f.indicators.lock() = vec![Indicator::text("Этап: ошибка", "", A).unwrap()];
    hub.ask(h, Command::Sample).await;
    assert!(hub.inspect(h).is_none());
    *f.indicators.lock() = vec![finished];
    hub.ask(h, Command::Sample).await;
    assert!(!hub.confirm(ticket.check(&target).unwrap()).await);
    let valid = hub.inspect(h).unwrap().check(&target).unwrap();
    assert!(hub.confirm(valid).await);
    assert!(hub.verified(h));
    ctx.orders.stop_control();
    assert!(!hub.verified(h));
}
