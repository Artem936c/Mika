use super::*;
use crate::sys::UiNode;
use crate::testing::{env, Fakes};
use mika_core::tools::ToolRegistry;
use mika_core::work_order::{Goal, Outcome, Scope, WorkOrders};
use std::sync::Arc;

const LEFT: Rect = Rect {
    x: -1920,
    y: 0,
    w: 1920,
    h: 1080,
};
const WINDOW: Rect = Rect {
    x: -1820,
    y: 110,
    w: 1420,
    h: 900,
};

struct Desk {
    reg: ToolRegistry,
    f: Arc<Fakes>,
    orders: WorkOrders,
}

fn setup() -> Desk {
    let (env, f) = env();
    let mut reg = ToolRegistry::new();
    crate::register_all(&mut reg, &env, &[]);
    f.windows.lock().push(WindowInfo {
        id: 7,
        title: "private window".into(),
        process: "sample.exe".into(),
    });
    *f.foreground.lock() = f.windows.lock().first().cloned();
    f.window_bounds.lock().insert(7, WINDOW);
    *f.monitor_bounds.lock() = vec![Rect { x: 0, ..LEFT }, LEFT];
    f.tree.lock().push(UiNode {
        n: 32,
        depth: 1,
        enabled: true,
        role: "Button".into(),
        name: "Сохранить".into(),
        value: "PRIVATE".into(),
    });
    f.node_rects.lock().insert(
        32,
        Rect {
            x: -1650,
            y: 120,
            w: 115,
            h: 32,
        },
    );
    Desk {
        reg,
        f,
        orders: WorkOrders::new(env.shared.bus.clone()),
    }
}

impl Desk {
    async fn local(&self, s: &str, focus: bool) -> Result<ToolOutput, ToolError> {
        let tool = self.reg.get("target_grid").unwrap();
        let goal = Goal::test_target(s, self.orders.targets.revision());
        let id = self.orders.begin(goal, Scope::default());
        let ctx = OrderContext {
            stamp: self.orders.stamp(id).unwrap(),
            orders: self.orders.clone(),
        };
        assert!(ctx.claim_control());
        let result = ctx
            .during(async {
                assert!(tool.assess(&json!({"x":123})).is_err());
                let a = tool.assess(&json!({}))?;
                if let Some(w) = a.window {
                    assert!(self.orders.allow_source(ctx.stamp, w));
                    if focus {
                        assert!(self.orders.allow_focus(ctx.stamp))
                    }
                }
                tool.run(json!({}), Approval::for_tests(), CancellationToken::new())
                    .await
            })
            .await;
        self.orders.finish(ctx.stamp, Outcome::Completed);
        result
    }
    async fn show(&self, s: &str) -> Frame {
        self.local(s, false).await.unwrap();
        let book = &self.orders.targets;
        let frame = book.current().unwrap().frame.clone();
        assert!(book.painted(frame.generation));
        let raw = serde_json::to_string(&frame).unwrap();
        for text in [
            "Сохранить",
            "private",
            "PRIVATE",
            "sample.exe",
            "started",
            "title",
        ] {
            assert!(!raw.contains(text))
        }
        frame
    }
}
const GRID: &str = "покажи сетку на втором мониторе";
#[tokio::test]
async fn target_grid_no_window_read_on_zoom_then_explicit_click_once() {
    let d = setup();
    let f = d.show(GRID).await;
    assert_eq!(f.display.id, 2);
    assert_eq!(d.show("приблизь 7").await.path, [7]);
    let p = d.show("покажи точку 3").await.point.unwrap();
    assert_eq!((p.x, p.y), (-1387, 780));
    assert!(
        d.f.tree_reads.lock().is_empty()
            && d.f.captures.lock().is_empty()
            && d.f.clicks.lock().is_empty()
    );
    d.local("сделай", true).await.unwrap();
    assert!(d.orders.targets.current().is_none());
    assert!(d.local("сделай", true).await.is_err());
    assert_eq!(*d.f.clicks.lock(), [(-1387, 780, MouseButton::Left, false)]);
}

#[tokio::test]
async fn target_grid_refuses_unseen_moved_covered_or_cancelled_input() {
    let d = setup();
    d.local(GRID, false).await.unwrap();
    assert!(d.local("нажми 5", true).await.is_err());
    d.show(GRID).await;
    d.f.window_bounds.lock().get_mut(&7).unwrap().x += 1;
    assert!(d.local("нажми 5", true).await.is_err());
    d.show(GRID).await;
    *d.f.covered.lock() = true;
    assert!(d.local("нажми 5", true).await.is_err());
    *d.f.covered.lock() = false;
    d.show(GRID).await;
    d.orders.stop_control();
    assert!(d.local("нажми 5", true).await.is_err());
    d.show(GRID).await;
    assert!(d.local("нажми 3", true).await.is_err()); // desktop outside selected window
    assert!(d.f.clicks.lock().is_empty());
}

#[tokio::test]
async fn target_grid_numbered_controls_recheck_name_and_use_background_first() {
    let d = setup();
    *d.f.invoke_result.lock() = Some("invoke");
    d.f.after_invoke.lock().insert(32, vec![]);
    let f = d.show("покажи номера").await;
    assert_eq!(f.mode, Mode::Numbers);
    assert_eq!(f.tags.len(), 1);
    assert_eq!(f.tags[0].n, 1);
    d.f.tree.lock()[0].name = "Удалить".into();
    assert!(d.local("нажми номер 1", false).await.is_err());
    assert!(d.f.ui_calls.lock().is_empty());
    d.f.tree.lock()[0].name = "Сохранить".into();
    assert_eq!(d.show("покажи кнопку сохранить").await.mode, Mode::Arrow);
    d.local("сделай", false).await.unwrap();
    assert_eq!(*d.f.ui_calls.lock(), ["invoke 7 32"]);
    assert!(d.f.clicks.lock().is_empty());
}

#[tokio::test]
async fn target_grid_back_and_hide_invalidate_preceding_choice() {
    let d = setup();
    let first = d.show(GRID).await;
    let zoom = d.show("приблизь 7").await;
    assert!(!d.orders.targets.painted(first.generation));
    assert!(d.show("на уровень выше").await.path.is_empty());
    assert!(!d.orders.targets.dismiss(zoom.generation));
    d.local("убери сетку", false).await.unwrap();
    assert!(d.orders.targets.current().is_none());
    assert!(d.f.clicks.lock().is_empty());
}
#[tokio::test]
async fn target_grid_offline_r11_chat_and_speech_no_carry_or_remote_click() {
    use mika_core::agent::Agent;
    use mika_core::confirm::{Answer, Confirmations, DecidedBy};
    use mika_core::policy::{AuditLog, PolicyGate, RuleStore};
    use mika_core::session::{Origin, QuickSetup, Session, Submitted};
    use mika_core::storage::Db;
    use mika_core::StateHandle;
    use std::time::Duration;
    struct Offline;
    #[async_trait]
    impl mika_core::llm::LlmProvider for Offline {
        fn name(&self) -> &str {
            "offline-test"
        }
        async fn stream(
            &self,
            _: mika_core::llm::LlmRequest,
        ) -> Result<mika_core::llm::LlmStream, mika_core::llm::LlmError> {
            panic!("Unexpected model request during grid control")
        }
    }
    let Desk { reg, f, .. } = setup();
    let bus = mika_core::EventBus::new(64);
    let db = Arc::new(Db::open_in_memory().unwrap());
    let state = StateHandle::new(bus.clone());
    let confirms = Confirmations::new(bus.clone(), state.clone());
    let gate = Arc::new(PolicyGate::new(
        RuleStore::new(db.clone()),
        AuditLog::new(db),
        confirms.clone(),
    ));
    let agent = Arc::new(Agent::new(
        Arc::new(Offline),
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
    let mut events = bus.subscribe();
    for (i, command) in [GRID, "приблизь семь", "нажми 3"].into_iter().enumerate()
    {
        if i == 2 {
            assert_eq!(
                session.submit_from(command, Origin::Telegram),
                Submitted::Hinted
            );
            assert!(confirms.pending().is_none());
        }
        let mut prompts = 0;
        assert_eq!(
            session.submit_from(command, if i == 0 { Origin::Local } else { Origin::Voice }),
            Submitted::Started
        );
        tokio::time::timeout(Duration::from_secs(4), async {
            let mut done = false;
            loop {
                if let Some(req) = confirms.pending() {
                    // On a clean installation even low-risk actions ask.
                    // An explicit rule for drawing can never cover a later click.
                    let answer = if i == 0 {
                        assert!(req.assessment.window.is_none() && req.allow_always);
                        assert_eq!(req.assessment.scope, "drawing");
                        Answer::Always
                    } else {
                        assert_eq!(i, 2, "Zoom should reuse the saved drawing rule");
                        assert!(req.assessment.local_only() && !req.allow_always);
                        Answer::Once
                    };
                    assert!(f.clicks.lock().is_empty());
                    prompts += 1;
                    confirms.answer(req.id, answer, DecidedBy::Button).unwrap();
                }
                while let Ok(event) = events.try_recv() {
                    if let mika_core::Event::ToolFinished { name, ok, .. } = event {
                        assert_eq!(name, "target_grid");
                        assert!(ok, "step failed during {command}");
                        done = true;
                    }
                }
                if done && session.orders.active().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
        })
        .await
        .unwrap();
        if i < 2 {
            assert_eq!(prompts, usize::from(i == 0));
            let book = &session.orders.targets;
            assert!(book.painted(book.revision()));
        } else {
            assert_eq!(prompts, 2, "One window grant, then one shared-input grant");
        }
    }
    assert_eq!(*f.clicks.lock(), [(-1387, 780, MouseButton::Left, false)]);

    // The previous drawing rule and foreground approval cannot be reused
    // for a new window. Showing and acting each need a fresh window grant.
    *f.scroll_regions.lock() = vec![panel(1, 30.), panel(2, 18.)];
    *f.after_region_scroll.lock() = Some(Ok(vec![panel(1, 30.), panel(2, 8.)]));
    for (i, command) in [PANES, "прокрути список номер два вверх"]
        .iter()
        .enumerate()
    {
        assert_eq!(
            session.submit_from(command, Origin::Telegram),
            Submitted::Hinted
        );
        assert!(confirms.pending().is_none());
        assert_eq!(
            session.submit_from(command, Origin::Voice),
            Submitted::Started
        );
        tokio::time::timeout(Duration::from_secs(8), async {
            let mut granted = false;
            let mut done = false;
            while !done || !session.orders.active().is_empty() {
                if let Some(req) = confirms.pending() {
                    assert!(!granted && req.assessment.local_only() && !req.allow_always);
                    assert_eq!(req.assessment.window.as_ref().unwrap().id.handle, 7);
                    assert!(f.ui_calls.lock().is_empty() && f.wheels.lock().is_empty());
                    confirms
                        .answer(req.id, Answer::Once, DecidedBy::Button)
                        .unwrap();
                    granted = true;
                }
                while let Ok(event) = events.try_recv() {
                    if let mika_core::Event::ToolFinished { name, ok, .. } = event {
                        assert_eq!(name, "target_grid");
                        assert!(ok, "failed scroll command {i}");
                        done = true;
                    }
                }
                tokio::time::sleep(Duration::from_millis(2)).await;
            }
            assert!(granted);
        })
        .await
        .unwrap();
        if i == 0 {
            let book = &session.orders.targets;
            assert!(book.painted(book.revision()));
        }
    }
    assert_eq!(*f.ui_calls.lock(), ["region 7 2 -3"]);
    assert_eq!(f.clicks.lock().len(), 1);
    assert!(f.wheels.lock().is_empty());
}

const PANES: &str = "покажи области прокрутки";

fn panel(key: i32, at: f64) -> RegionInfo {
    RegionInfo::new(
        vec![42, key],
        Area {
            x: -1790 + 410 * key,
            y: 170,
            w: 400,
            h: 610,
        },
        at,
        30.,
    )
    .unwrap()
}

fn lists() -> Desk {
    let d = setup();
    *d.f.scroll_regions.lock() = vec![panel(2, 50.), panel(1, 1.)];
    d
}

#[tokio::test]
async fn scroll_areas_show_no_contents_and_verify_just_one_moved() {
    let d = lists();
    let f = d.show(PANES).await;
    assert_eq!(f.mode, Mode::Scroll);
    assert_eq!(f.tags.len(), 2);
    assert_eq!(f.tags[0].area, panel(1, 1.).area);
    assert!(d.f.tree_reads.lock().is_empty());
    assert!(d.f.captures.lock().is_empty());
    assert!(d.local("нажми номер 1", true).await.is_err());
    assert!(d.f.clicks.lock().is_empty());
    *d.f.after_region_scroll.lock() = Some(Ok(vec![panel(1, 1.), panel(2, 62.)]));
    let out = d.local("прокрути список 2 вниз на 4", false).await.unwrap();
    assert_eq!(out.data.unwrap()["scroll"], "verified");
    assert_eq!(*d.f.ui_calls.lock(), ["region 7 2 4"]);
    assert!(d.f.focused.lock().is_empty() && d.f.wheels.lock().is_empty());
    assert!(d.orders.targets.current().is_none());
    assert!(d.local("прокрути список 2 вниз", true).await.is_err());
    assert_eq!(d.f.ui_calls.lock().len(), 1);
}

#[tokio::test]
async fn scroll_areas_no_retry_when_a_provider_is_silent_or_changes_the_wrong_area() {
    for replacement in [
        Err("lost response".to_owned()),
        Ok(vec![panel(1, 1.), panel(2, 50.)]),
        Ok(vec![panel(1, 6.), panel(2, 60.)]),
        Ok(vec![panel(1, 1.), panel(2, 38.)]),
        Ok(vec![panel(1, 1.), panel(2, 60.), panel(0, 4.)]),
    ] {
        let d = lists();
        d.show("show scroll areas").await;
        *d.f.after_region_scroll.lock() = Some(replacement);
        assert!(d.local("scroll area number 2 down", true).await.is_err());
        assert_eq!(*d.f.ui_calls.lock(), ["region 7 2 3"]);
        assert!(d.f.wheels.lock().is_empty() && d.f.clicks.lock().is_empty());
        assert!(d.orders.targets.current().is_none());
    }
}

#[tokio::test]
async fn scroll_areas_reject_movement_replacement_and_stale_confirmation() {
    for reason in [
        "position", "identity", "view", "covered", "stop", "other", "edge",
    ] {
        let d = lists();
        if reason == "edge" {
            d.f.scroll_regions.lock()[0] = panel(2, 100.)
        }
        d.show(PANES).await;
        match reason {
            "identity" => d.f.scroll_regions.lock()[0].key = vec![3, 4],
            "position" => d.f.scroll_regions.lock()[0] = panel(2, 54.),
            "view" => d.f.scroll_regions.lock()[0].area.x += 2,
            "covered" => d.f.window_bounds.lock().get_mut(&7).unwrap().w -= 20,
            "stop" => {
                d.orders.targets.dismiss(d.orders.targets.revision());
            }
            "other" => {
                d.show("покажи номера").await;
            }
            _ => {}
        }
        assert!(
            d.local("прокрути область 2 вниз", true).await.is_err(),
            "{reason}"
        );
        assert!(
            d.f.wheels.lock().is_empty()
                && d.f.ui_calls.lock().is_empty()
                && d.f.focused.lock().is_empty(),
            "{reason}"
        );
    }
}

#[tokio::test]
async fn grid_wheel_only_at_the_displayed_point_with_focus_and_never_a_click() {
    let d = setup();
    d.show(GRID).await;
    d.show("покажи точку 5").await;
    let out = d
        .local("прокрути здесь вверх на два шага", true)
        .await
        .unwrap();
    assert_eq!(out.data.unwrap()["scroll"], "wheel");
    assert_eq!(*d.f.wheels.lock(), [(-960, 540, -2)]);
    assert!(d.f.clicks.lock().is_empty() && d.f.ui_calls.lock().is_empty());
    assert!(d.local("прокрути здесь вверх", true).await.is_err());
    let d = lists();
    d.show(GRID).await;
    *d.f.after_region_scroll.lock() = Some(Ok(vec![panel(1, 1.), panel(2, 30.)]));
    let out = d.local("прокрути ячейку пять вверх", false).await.unwrap();
    assert_eq!(out.data.unwrap()["scroll"], "verified");
    assert_eq!(*d.f.ui_calls.lock(), ["region 7 2 -3"]);
    assert!(d.f.wheels.lock().is_empty());
}
