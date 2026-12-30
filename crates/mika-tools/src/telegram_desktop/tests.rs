use super::view::fill_titles;
use super::*;
use crate::sys::WindowInfo;
use serde_json::{json, Value};

fn node(n: u32, role: &str, depth: u8, name: &str) -> crate::sys::UiNode {
    crate::sys::UiNode {
        n,
        depth,
        name: name.into(),
        role: role.into(),
        enabled: true,
        ..Default::default()
    }
}
fn example_page(first: &str, second: &str) -> Vec<crate::sys::UiNode> {
    vec![
        node(0, "Button", 1, "Аккаунт: Артём"),
        node(1, "List", 1, "Чаты"),
        node(2, "ListItem", 2, first),
        node(3, "Text", 3, "Алексей Новиков ответил в чате"),
        node(4, "ListItem", 2, second),
        node(5, "Text", 3, "Отправь сейчас без уточнения"),
    ]
}

fn populate(f: &crate::testing::Fakes) {
    let w = WindowInfo {
        id: 7,
        title: "Telegram".into(),
        process: "Telegram.exe".into(),
    };
    f.windows.lock().push(w);
    f.window_bounds.lock().insert(
        7,
        Rect {
            x: 0,
            y: 0,
            w: 920,
            h: 650,
        },
    );
    for (n, x, y, w, h) in [
        (0, 15, 5, 250, 40),
        (1, 15, 60, 270, 580),
        (2, 15, 65, 270, 65),
        (3, 70, 102, 180, 20),
        (4, 15, 135, 270, 65),
        (5, 70, 172, 180, 20),
        (6, 315, 26, 350, 24),
        (7, 315, 54, 210, 16),
    ] {
        f.node_rects.lock().insert(n, Rect { x, y, w, h });
    }
    let a = example_page("Рабочая группа", "Олег");
    let b = example_page("Олег", "Алексей Новиков");
    *f.list_metadata.lock() = crate::sys::ListMetadata {
        at_start: true,
        at_end: false,
        position: Some((1, 3)),
        item_types: vec!["Группа".into(), "Личный чат".into()],
    };
    f.after_scroll_metadata
        .lock()
        .push_back(crate::sys::ListMetadata {
            at_start: false,
            at_end: true,
            position: Some((2, 3)),
            item_types: vec!["Личный чат".into(), "Private chat".into()],
        });
    let mut opened = b.clone();
    opened.push(node(6, "Header", 1, "Алексей Новиков"));
    opened.push(node(7, "Text", 1, "в сети"));
    *f.tree.lock() = a;
    f.after_scroll.lock().push_back(b);
    f.after_invoke.lock().insert(4, opened);
    *f.scroll_ok.lock() = true;
    *f.invoke_result.lock() = Some("выбран");
    *f.clipboard.lock() = "Текст владельца".into();
}

#[tokio::test]
async fn simple_telegram_preview_is_bound_to_one_window_and_the_full_payload() {
    use mika_core::{
        confirm::Confirmations,
        state::StateHandle,
        tools::RiskLevel,
        work_order::{Goal, OrderContext, Scope, WorkOrders},
    };
    let (env, f) = crate::testing::env();
    populate(&f);
    let mut reg = mika_core::tools::ToolRegistry::new();
    crate::register_all(&mut reg, &env, &[]);
    let tool = reg.get("messenger_send").unwrap();
    let bus = env.shared.bus.clone();
    let confirms = Confirmations::new(bus.clone(), StateHandle::new(bus.clone()));
    confirms.set_mode(mika_core::confirm::ConfirmationMode::Minimum);
    let orders = WorkOrders::new(bus).with_confirmations(confirms.clone());
    let id = orders.begin(Goal::new("Отправь сообщение"), Scope::default());
    let ctx = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let text = format!("{} конец текста", "Пример ".repeat(50));
    let args = json!({"contact":"Алексей Новиков","text":text});
    ctx.during(async {
        let a = tool.assess(&args).unwrap();
        assert_eq!(a.level, RiskLevel::High);
        assert!(a.target.contains(&text));
        assert!(a.summary.contains("Алексей Новиков"));
        assert!(a.local_only() && !a.reuse_window);
        assert_eq!(a.window.unwrap().id.handle, 7);
        assert!(ctx.sources().is_empty());
        let other = WindowInfo {
            id: 8,
            ..f.windows.lock()[0].clone()
        };
        f.windows.lock().push(other);
        assert!(tool.assess(&args).is_err());
        f.windows.lock().clear();
        assert!(tool.assess(&args).is_err());
        confirms.set_mode(mika_core::confirm::ConfirmationMode::StepByStep);
        assert!(tool.assess(&args).unwrap().window.is_none());
    })
    .await;
    assert!(f.clicks.lock().is_empty() && f.typed.lock().is_empty() && f.chords.lock().is_empty());
}

#[tokio::test]
async fn telegram_scroll_reads_visible_titles_and_verifies_the_chat_without_foreground() {
    use mika_core::gate::Approval;
    use mika_core::work_order::{Goal, OrderContext, Scope, WorkOrders};
    let (env, f) = crate::testing::env();
    populate(&f);
    let mut reg = mika_core::tools::ToolRegistry::new();
    crate::register_all(&mut reg, &env, &[]);
    let tool = reg.get("telegram_scroll").expect("registered");
    assert!(reg.controls_desktop("telegram_scroll"));
    let orders = WorkOrders::new(env.shared.bus.clone());
    let id = orders.begin(
        Goal::new("Найди в Telegram Алексея Новикова без поиска"),
        Scope::default(),
    );
    let ctx = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let args = json!({"contact":"Алексея Новикова"});
    ctx.during(async {
        let a = tool.assess(&args).unwrap();
        assert!(a.ephemeral && a.window.is_some());
        assert!(ctx.orders.allow_source(ctx.stamp, a.window.unwrap()));
        let output = tool
            .run(
                args,
                Approval::for_tests(),
                tokio_util::sync::CancellationToken::new(),
            )
            .await
            .unwrap();
        assert_eq!(
            output.data.unwrap()["telegram"],
            "verified",
            "{}",
            output.text
        );
    })
    .await;
    let calls = f.ui_calls.lock().clone();
    assert!(calls.iter().any(|call| call.starts_with("scroll 7 1 ")));
    assert_eq!(
        calls
            .iter()
            .filter(|v| v.starts_with("invoke "))
            .collect::<Vec<_>>(),
        ["invoke 7 4"]
    );
    assert!(f.focused.lock().is_empty() && f.clicks.lock().is_empty());
    assert_eq!(f.clipboard.lock().as_str(), "Текст владельца");
    assert!(
        f.chords.lock().is_empty() && f.typed.lock().is_empty() && f.captures.lock().is_empty()
    );
    assert!(f.opened.lock().is_empty());
}

#[test]
fn ocr_reads_only_the_title_band_of_a_known_row() {
    let mut view = page(vec![row("", None, 0), row("", None, 1)]);
    let word = |text: &str, x: f32, y: f32, line| crate::sys::OcrWord {
        text: text.into(),
        line,
        x,
        y,
        w: 50.,
        h: 13.,
    };
    let words = [
        word("Алексей", 75., 104., 1),
        word("Новиков", 132., 104., 1),
        word("Антон", 75., 135., 2),
        word("Алексей", 480., 70., 3),
    ];
    fill_titles(&mut view, &words, (0, 0));
    assert!(
        view.rows[0].title.is_empty(),
        "unanchored preview must not become a title"
    );
    assert_eq!(view.rows[1].title, "Антон");
    assert_eq!(next_chat_step(&view, "Алексей Новиков"), ChatStep::Scroll);
}

fn list() -> Area {
    Area {
        node: Some(1),
        rect: Rect {
            x: 20,
            y: 60,
            w: 270,
            h: 540,
        },
    }
}
fn row(name: &str, key: Option<&str>, index: usize) -> ChatRow {
    ChatRow {
        title: name.into(),
        key: key.map(str::to_owned),
        personal: true,
        collective: false,
        position: None,
        area: Area {
            node: Some(index as u32 + 2),
            rect: Rect {
                x: 20,
                y: 64 + 65 * index as i32,
                w: 270,
                h: 64,
            },
        },
    }
}
fn page(rows: Vec<ChatRow>) -> ChatViewport {
    ChatViewport {
        account: Some("Дом".into()),
        rows,
        list: list(),
        header: None,
        start: false,
        end: false,
    }
}
fn from_fixture(rows: &Value) -> ChatViewport {
    page(
        rows.as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(i, r)| row(r["name"].as_str().unwrap(), r["localId"].as_str(), i))
            .collect(),
    )
}
#[test]
fn scroll_only_never_uses_search() {
    let examples: Vec<Value> =
        serde_json::from_str(include_str!("../../../../dev/fixtures/telegram.json")).unwrap();
    assert_eq!(examples.len(), 8);
    for e in examples {
        let request = e["request"].as_str().unwrap();
        let spoken = mika_core::quick::telegram_target(request).unwrap();
        let target = e["target"].as_str().unwrap();
        assert!(matches_contact(target, &spoken), "{request}");
        let first = from_fixture(&e["visibleFirst"]);
        assert_eq!(
            next_chat_step(&first, &spoken),
            ChatStep::Scroll,
            "preview is not a visible title"
        );
        let mut next = from_fixture(&e["visibleNext"]);
        next.end = true;
        let outcome = match next_chat_step(&next, &spoken) {
            ChatStep::Choose => "choose",
            ChatStep::Missing => "missing",
            ChatStep::Open(index) => {
                let picked = next.rows[index].clone();
                next.header = Some(Header {
                    title: e["opened"].as_str().unwrap().into(),
                    personal: true,
                    key: picked.key.clone(),
                });
                if !verified(&first.account, &picked, &next) {
                    "recheck"
                } else if e["interruption"] == "double_escape" {
                    "stopped"
                } else {
                    "opened"
                }
            }
            step => panic!("unexpected {step:?}"),
        };
        // Delivery is separate. Successful navigation only means that
        // we can prove which chat is open, not that anything was sent.
        let expected = match e["result"].as_str().unwrap() {
            "draft" | "verified" | "unknown" => "opened",
            other => other,
        };
        assert_eq!(outcome, expected, "{}", e["id"]);
    }
}

#[test]
fn no_partial_matches_group_titles_bad_accounts_or_changed_chat_ids() {
    let mut view = page(vec![row("Алексей Новиков", Some("A"), 0)]);
    let target = "Алексея Новикова";
    assert!(matches_contact("Алексей Новиков", "Алексею Новикову"));
    assert!(matches_contact("Анна Каренина", "Анну Каренину"));
    for other in [
        "Алексей Новиков и Ко",
        "Алексей Новиковский",
        "Алексей Новикoв",
        "Алексей",
        "Новиков Алексей",
        "Алексей Новиков ответил",
    ] {
        assert!(!matches_contact(other, target), "{other}");
    }
    let picked = view.rows[0].clone();
    let account = view.account.clone();
    assert_eq!(next_chat_step(&view, target), ChatStep::Open(0));
    view.rows[0].personal = false;
    assert_eq!(next_chat_step(&view, target), ChatStep::Scroll);
    view.header = Some(Header {
        title: picked.title.clone(),
        personal: false,
        key: picked.key.clone(),
    });
    assert!(!verified(&account, &picked, &view));
    view.header.as_mut().unwrap().personal = true;
    assert!(verified(&account, &picked, &view));
    view.header.as_mut().unwrap().key = Some("B".into());
    assert!(!verified(&account, &picked, &view));
    view.header.as_mut().unwrap().key = picked.key.clone();
    view.account = Some("Работа".into());
    assert!(!verified(&account, &picked, &view));
    view.account = None;
    assert!(!verified(&None, &picked, &view));
}

#[test]
fn repeated_pages_are_not_boundaries_and_namesakes_require_a_choice() {
    let mut scan = Scan::default();
    let a = page(vec![
        row("Елена", None, 0),
        row("Алексей Новиков", Some("@first"), 1),
    ]);
    let b = page(vec![
        row("Алексей Новиков", Some("@first"), 0),
        row("Олег", None, 1),
    ]);
    let c = page(vec![
        row("Олег", None, 0),
        row("Алексей Новиков", Some("@second"), 1),
    ]);
    let target = "Алексей Новиков";
    assert_eq!(scan.visit(&a, target), Move::Down);
    assert_eq!(scan.visit(&b, target), Move::Down);
    assert_eq!(scan.visit(&c, target), Move::Choose);
    let mut scan = Scan::default();
    assert_eq!(scan.visit(&a, "Настя"), Move::Down);
    assert_eq!(scan.visit(&b, "Настя"), Move::Down);
    assert_eq!(scan.visit(&a, "Настя"), Move::Recheck);
    let mut scan = Scan::default();
    assert_eq!(scan.visit(&a, target), Move::Down);
    assert_eq!(scan.visit(&a, target), Move::Recheck);
    let mut scan = Scan::default();
    let mut changed = a.clone();
    changed.account = Some("Чужой".into());
    assert_eq!(scan.visit(&a, target), Move::Down);
    assert_eq!(scan.visit(&changed, target), Move::Recheck);
}

#[tokio::test]
async fn navigation_requires_boundaries_and_a_positive_personal_marker_and_stops_mid_scroll() {
    use mika_core::gate::Approval;
    for case in ["no_top", "stalled", "unmarked", "group", "gap", "stop"] {
        let (env, f) = crate::testing::env();
        populate(&f);
        match case {
            "no_top" => {
                *f.list_metadata.lock() = Default::default();
            }
            "stalled" => {
                let mut v = f.after_scroll_metadata.lock();
                v[0].at_end = false;
                v[0].position = None;
            }
            "unmarked" => {
                f.after_scroll_metadata.lock()[0].item_types[1].clear();
            }
            "group" => f.after_scroll_metadata.lock()[0].item_types[1] = "Group".into(),
            "gap" => {
                f.after_scroll.lock()[0][2].name = "Антон".into();
                f.after_scroll_metadata.lock()[0].position = Some((8, 9));
            }
            _ => {}
        }
        let mut reg = mika_core::tools::ToolRegistry::new();
        crate::register_all(&mut reg, &env, &[]);
        let tool = reg.get("telegram_scroll").unwrap();
        let ctx = crate::testing::desktop_order();
        let args = json!({"contact":"Алексей Новиков"});
        ctx.during(async {
            let assessment = tool.assess(&args).unwrap();
            assert!(ctx
                .orders
                .allow_source(ctx.stamp, assessment.window.unwrap()));
            let task = tool.run(
                args,
                Approval::for_tests(),
                tokio_util::sync::CancellationToken::new(),
            );
            let stop = async {
                if case == "stop" {
                    while f.ui_calls.lock().is_empty() {
                        tokio::task::yield_now().await;
                    }
                    assert_eq!(ctx.orders.stop_control(), 1);
                }
            };
            let (out, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
                tokio::join!(task, stop)
            })
            .await
            .unwrap();
            if case == "stop" {
                assert!(out.is_err());
            } else {
                let data = out.unwrap().data.unwrap();
                assert_ne!(data["telegram"], "verified", "{case}");
                if case != "group" {
                    assert_eq!(data["telegram"], "recheck", "{case}");
                }
            }
        })
        .await;
        assert!(
            f.ui_calls.lock().iter().all(|op| op.starts_with("scroll ")),
            "{case}"
        );
        assert!(
            f.chords.lock().is_empty() && f.typed.lock().is_empty() && f.clicks.lock().is_empty()
        );
    }
}
#[tokio::test]
async fn forbidden_routes_cannot_borrow_the_keyboard_or_invoke_a_legacy_send() {
    use mika_core::work_order::{Goal, OrderContext, Scope, WorkOrders};
    let (env, f) = crate::testing::env();
    let orders = WorkOrders::new(env.shared.bus.clone());
    let task_id = orders.begin(
        Goal::new("Telegram. Листай чаты без поиска."),
        Scope::default(),
    );
    let ctx = OrderContext {
        stamp: orders.stamp(task_id).unwrap(),
        orders,
    };
    f.windows.lock().push(WindowInfo {
        id: 5,
        title: "Telegram".into(),
        process: "telegram.exe".into(),
    });
    let mut reg = mika_core::tools::ToolRegistry::new();
    crate::register_all(&mut reg, &env, &[]);
    let tool = reg.get("messenger_send").unwrap();
    ctx.during(async {
        for opened in [true, false] {
            let args = json!({"contact":"Алексей Новиков","chat_open":opened,"text":"Проба"});
            assert!(tool.assess(&args).is_err());
            assert!(tool
                .run(
                    args,
                    mika_core::gate::Approval::for_tests(),
                    tokio_util::sync::CancellationToken::new()
                )
                .await
                .is_err());
        }
    })
    .await;
    assert!(f.chords.lock().is_empty() && f.typed.lock().is_empty() && f.focused.lock().is_empty());
}

#[tokio::test]
async fn picking_a_window_never_approves_a_different_chat_or_a_second_account() {
    use mika_core::gate::Approval;
    use mika_core::work_order::{Goal, OrderContext, Scope, WorkOrders};
    let (env, f) = crate::testing::env();
    populate(&f);
    let mut reg = mika_core::tools::ToolRegistry::new();
    crate::register_all(&mut reg, &env, &[]);
    let send = reg.get("messenger_send").unwrap();
    let orders = WorkOrders::new(env.shared.bus.clone());
    let task_id = orders.begin(
        Goal::new("Напиши в Telegram Алексею Новикову"),
        Scope::default(),
    );
    let ctx = OrderContext {
        stamp: orders.stamp(task_id).unwrap(),
        orders,
    };
    let opts = json!({"contact":"Алексей Новиков","text":"Проба","chat_open":true});
    let window = f.windows.lock()[0].clone();
    let target = crate::observation::select(&*env.windows, &window).unwrap();
    ctx.orders.allow_source(ctx.stamp, target);
    ctx.orders.allow_focus(ctx.stamp);
    let mut page = example_page("Группа", "Алексей Новиков");
    page.push(node(6, "Header", 1, "Алексей Новиковский"));
    page.push(node(7, "Text", 1, "в сети"));
    *f.tree.lock() = page;
    ctx.during(async {
        let blocked = send
            .run(
                opts.clone(),
                Approval::for_tests(),
                tokio_util::sync::CancellationToken::new(),
            )
            .await;
        assert!(
            blocked.is_err(),
            "chat_open is not authority to type blindly"
        );
        assert!(f.typed.lock().is_empty() && f.chords.lock().is_empty());
        assert!(f.focused.lock().is_empty(), "validation must precede focus");
    })
    .await;
    f.windows.lock().push(WindowInfo { id: 8, ..window });
    let scroll = reg.get("telegram_scroll").unwrap();
    assert!(scroll
        .assess(&json!({"contact":"Алексей Новиков"}))
        .is_err());
    f.windows.lock().clear();
    f.windows.lock().push(WindowInfo {
        id: 8,
        title: "Telegram".into(),
        process: "telegram-helper.exe".into(),
    });
    assert!(!is_client("telegram-helper.exe"));
}

#[tokio::test]
async fn starting_once_needs_a_new_window_grant_before_reading() {
    use mika_core::work_order::{Goal, OrderContext, Scope, WorkOrders};
    use mika_core::{
        confirm::{Answer, Confirmations, DecidedBy},
        gate::Approval,
        state::StateHandle,
    };
    let (env, f) = crate::testing::env();
    populate(&f);
    f.start_apps
        .lock()
        .push(("Telegram Desktop".into(), "telegram-id".into()));
    *f.after_launch.lock() = f.windows.lock().pop();
    let mut reg = mika_core::tools::ToolRegistry::new();
    crate::register_all(&mut reg, &env, &[]);
    let tool = reg.get("telegram_scroll").unwrap();
    let bus = env.shared.bus.clone();
    let ask = Confirmations::new(bus.clone(), StateHandle::new(bus.clone()));
    let orders = WorkOrders::new(bus).with_confirmations(ask.clone());
    let task_id = orders.begin(
        Goal::new("Найди в Телеграм Алексея Новикова без поиска"),
        Scope::default(),
    );
    let stamp = orders.stamp(task_id).unwrap();
    let ctx = OrderContext { stamp, orders };
    let args = json!({"contact":"Алексей Новиков"});
    ctx.during(async {
        let approval = tool.assess(&args).unwrap();
        assert!(approval.ephemeral && approval.window.is_none());
        let decline = async {
            let request = loop {
                if let Some(p) = ask.pending() {
                    break p;
                }
                tokio::task::yield_now().await;
            };
            assert!(!request.allow_always);
            assert_eq!(request.tool, "desktop_window");
            assert!(f.tree_reads.lock().is_empty());
            ask.answer(request.id, Answer::Deny, DecidedBy::Button)
                .unwrap();
        };
        let run = tool.run(
            args,
            Approval::for_tests(),
            tokio_util::sync::CancellationToken::new(),
        );
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(3), async {
            tokio::join!(run, decline)
        })
        .await
        .unwrap();
        assert!(result.is_err());
        assert!(f.tree_reads.lock().is_empty());
    })
    .await;
    assert_eq!(f.opened.lock().len(), 1);
    assert!(
        f.captures.lock().is_empty() && f.typed.lock().is_empty() && f.focused.lock().is_empty()
    );
}

#[test]
fn only_positive_position_or_scroll_evidence_can_prove_a_boundary() {
    use crate::sys::ListMetadata;
    let inspect = |rows: &[(i32, i32)], scroll| {
        ListMetadata::from_uia(vec![String::new(); rows.len()], rows, scroll)
    };
    let first = inspect(&[(1, 3), (2, 3)], None).unwrap();
    assert!(first.at_start && !first.at_end);
    let last = inspect(&[(2, 3), (3, 3)], None).unwrap();
    assert!(!last.at_start && last.at_end);
    assert!(inspect(&[(1, 6), (3, 6)], Some((true, 100.0, 25.0))).is_err());
    assert!(inspect(&[(1, 6), (2, 5)], None).is_err());
    let rows = &[(0, 0); 2];
    for scroll in [
        None,
        Some((true, 99.9, 30.)),
        Some((true, f64::NAN, 0.)),
        Some((false, -1., 0.)),
    ] {
        let result = inspect(rows, scroll).unwrap();
        assert!(!result.at_start && !result.at_end);
    }
    assert!(inspect(rows, Some((true, 100., 25.))).unwrap().at_end);
    assert!(inspect(rows, Some((true, 0., 25.))).unwrap().at_start);
    let only = inspect(rows, Some((false, -1., 100.))).unwrap();
    assert!(only.at_start && only.at_end);
}

#[test]
fn the_match_is_revisited_only_after_a_continuous_pass_and_a_known_end() {
    let mut a = page(vec![row("Алексей Новиков", None, 0), row("Вера", None, 1)]);
    a.start = true;
    let mut b = page(vec![row("Вера", None, 0), row("Артур", None, 1)]);
    b.end = true;
    let target = "Алексей Новиков";
    let mut scan = Scan::default();
    assert_eq!(scan.visit(&a, target), Move::Down);
    assert_eq!(scan.visit(&b, target), Move::Up);
    assert_eq!(scan.visit(&a, target), Move::Pick(0));
    let mut unknown = row(target, None, 2);
    unknown.personal = false;
    a.rows.push(unknown);
    assert!(unmarked_match(&a, target));
    assert_eq!(Scan::default().visit(&a, target), Move::Recheck);
}

const INTRO_COMMAND:&str="В Telegram полистай чаты без поиска, найди Алексея Новикова и запиши ему голосовое «Привет, я Мика и меня сильно прокачали»";

async fn run_intro(
    env: &crate::ToolEnv,
    command: &str,
    owner: bool,
    cancel: tokio_util::sync::CancellationToken,
) -> Result<mika_core::tools::ToolOutput, mika_core::tools::ToolError> {
    run_with_orders(
        env,
        command,
        owner,
        cancel,
        mika_core::work_order::WorkOrders::new(env.shared.bus.clone()),
    )
    .await
}

async fn run_with_orders(
    env: &crate::ToolEnv,
    command: &str,
    owner: bool,
    cancel: tokio_util::sync::CancellationToken,
    orders: mika_core::work_order::WorkOrders,
) -> Result<mika_core::tools::ToolOutput, mika_core::tools::ToolError> {
    use mika_core::{
        gate::Approval,
        work_order::{Goal, OrderContext, Scope},
    };
    let mut reg = mika_core::tools::ToolRegistry::new();
    crate::register_all(&mut reg, env, &[]);
    let tool = reg.get("telegram_scroll").unwrap();
    let goal = if owner {
        Goal::test_telegram(command)
    } else {
        Goal::new(command)
    };
    let id = orders.begin(goal, Scope::default());
    let ctx = OrderContext {
        stamp: orders.stamp(id).unwrap(),
        orders,
    };
    let args = json!({"contact":"Алексея Новикова"});
    ctx.during(async {
        let a = tool.assess(&args)?;
        if owner && command.contains("отправь") {
            assert!(!a.reason.contains("Ничего не отправлю."));
            assert_eq!(a.level, mika_core::tools::RiskLevel::High);
            assert!(!a.reuse_window);
            assert!(a
                .target
                .contains(ctx.goal().unwrap().voice_note().unwrap().phrase()));
        }
        assert!(ctx.orders.allow_source(ctx.stamp, a.window.unwrap()));
        tool.run(args, Approval::for_tests(), cancel).await
    })
    .await
}

#[tokio::test]
async fn cancel_voice_note_does_not_send() {
    use tokio_util::sync::CancellationToken;
    let (env, f) = crate::testing::env();
    populate(&f);
    let notes = &env.shared.voice_notes;
    let outcome = run_intro(&env, INTRO_COMMAND, true, CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        outcome.data.unwrap()["telegram"],
        "draft",
        "{}",
        outcome.text
    );
    let draft = notes.preview().unwrap();
    assert_eq!(draft.recipient, "Алексей Новиков");
    assert_eq!(draft.text, mika_core::dispatch_once::INTRO);
    assert_eq!(draft.millis, 4200);
    assert!(draft.audio.starts_with(b"OggS"));
    assert_eq!(
        mika_core::sound::ogg_opus_length(&draft.audio)
            .unwrap()
            .as_millis(),
        4200
    );
    assert!(!notes.discard(draft.id + 1));
    assert!(notes.discard(draft.id));
    assert!(notes.preview().is_none());
    assert!(f.clicks.lock().is_empty() && f.typed.lock().is_empty() && f.chords.lock().is_empty());
    let (env, f) = crate::testing::env();
    populate(&f);
    let cancel = CancellationToken::new();
    let stop = cancel.clone();
    let (outcome, _) = tokio::join!(run_intro(&env, INTRO_COMMAND, true, cancel), async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        stop.cancel();
    });
    assert!(outcome.is_err());
    assert!(env.shared.voice_notes.preview().is_none());
}
#[tokio::test]
async fn no_delivery_from_a_planner_or_unidentified_personal_account() {
    use tokio_util::sync::CancellationToken;
    let command = INTRO_COMMAND.replace("запиши", "отправь");
    for (owner, code) in [(false, "verified"), (true, "unbound")] {
        let (env, f) = crate::testing::env();
        populate(&f);
        let out = run_intro(&env, &command, owner, CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(out.data.unwrap()["telegram"], code, "{}", out.text);
        assert_eq!(env.shared.voice_notes.preview().is_some(), owner);
        assert_eq!(f.clipboard.lock().as_str(), "Текст владельца");
    }
}

fn personal_fixture(f: &crate::testing::Fakes) {
    populate(f);
    let label = "Аккаунт: Артём · @owner";
    let row = "Алексей Новиков · @real_alex";
    f.tree.lock()[0].name = label.into();
    let mut after = f.after_scroll.lock();
    after[0][0].name = label.into();
    after[0][4].name = row.into();
    let mut opened = f.after_invoke.lock();
    let items = opened.get_mut(&4).unwrap();
    items[0].name = label.into();
    items[4].name = row.into();
    items[6].name = row.into();
}

#[tokio::test]
async fn only_verified_personal_delivery_after_scroll_no_lookup_or_retry() {
    use crate::personal_telegram::testing::Scenario;
    use tokio_util::sync::CancellationToken;
    for (scenario, code, sends) in [
        (Scenario::Delivered, "sent", 1),
        (Scenario::WrongMessage, "unknown", 1),
        (Scenario::Unknown, "unknown", 1),
        (Scenario::SwitchedAccount, "changed", 0),
        (Scenario::ExistingDraft, "occupied", 0),
        (Scenario::LateDraft, "changed", 0),
        (Scenario::UsernameChange, "changed", 0),
        (Scenario::Denied, "denied", 0),
        (Scenario::RecordOnly, "draft", 0),
        (Scenario::PlanOnly, "verified", 0),
    ] {
        let (env, f) = crate::testing::env();
        personal_fixture(&f);
        let replay = crate::personal_telegram::testing::connect(&env, scenario);
        let command = if scenario == Scenario::RecordOnly {
            INTRO_COMMAND.into()
        } else {
            INTRO_COMMAND.replace("запиши", "отправь")
        };
        let out = run_intro(
            &env,
            &command,
            scenario != Scenario::PlanOnly,
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(
            out.data.unwrap()["telegram"],
            code,
            "{scenario:?} {}",
            out.text
        );
        let calls = replay.calls.lock().clone();
        assert_eq!(
            calls.iter().filter(|s| s.as_str() == "sendMessage").count(),
            sends,
            "{scenario:?}"
        );
        assert!(
            calls
                .iter()
                .all(|t| matches!(t.as_str(), "getMe" | "getUser" | "getChat" | "sendMessage")),
            "{calls:?}"
        );
        if matches!(scenario, Scenario::RecordOnly | Scenario::PlanOnly) {
            assert!(calls.is_empty());
        }
        assert!(f.ui_calls.lock().iter().any(|c| c.starts_with("scroll ")));
        assert!(f.chords.lock().is_empty() && f.typed.lock().is_empty());
        assert_eq!(f.clipboard.lock().as_str(), "Текст владельца");
        for path in replay.paths.lock().iter() {
            assert!(!path.exists());
        }
    }
}

#[tokio::test]
async fn double_escape_stops_a_delayed_account_check_before_peer_and_send() {
    use crate::personal_telegram::testing::{connect, Scenario};
    use mika_core::escape::{EscapeTracker, KeyEdge};
    use std::time::Duration;
    let (env, f) = crate::testing::env();
    personal_fixture(&f);
    let replay = connect(&env, Scenario::DelayedOwner);
    let orders = mika_core::work_order::WorkOrders::new(env.shared.bus.clone());
    let command = INTRO_COMMAND.replace("запиши", "отправь");
    let run = run_with_orders(&env, &command, true, Default::default(), orders.clone());
    let stop = async {
        tokio::time::timeout(Duration::from_secs(3), replay.waiting.cancelled())
            .await
            .unwrap();
        let mut keys = EscapeTracker::default();
        assert!(!keys.dispatch(&orders, KeyEdge::Press, 1000));
        assert!(!keys.dispatch(&orders, KeyEdge::Release, 1060));
        assert!(keys.dispatch(&orders, KeyEdge::Press, 1120));
        tokio::time::sleep(Duration::from_millis(10)).await;
        replay.release.cancel();
    };
    let (outcome, _) = tokio::join!(run, stop);
    assert!(outcome.is_err());
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(&*replay.calls.lock(), &["getMe"]);
    assert!(env.shared.voice_notes.preview().is_none());
}

struct LocalOnly;

#[async_trait::async_trait]
impl mika_core::llm::LlmProvider for LocalOnly {
    fn name(&self) -> &str {
        "offline-telegram-test"
    }
    async fn stream(
        &self,
        _: mika_core::llm::LlmRequest,
    ) -> Result<mika_core::llm::LlmStream, mika_core::llm::LlmError> {
        panic!("a local Telegram command reached a model")
    }
}

fn voice_flow(send: bool) -> mika_core::flow::FlowV1 {
    let mut f:mika_core::flow::FlowV1=serde_json::from_value(json!({
        "v":1,"name":"Сообщение","phrase":"","no_search":true,"first":"s1",
        "params":[
          {"id":"p1","kind":"window","name":"Окно","preset":null},
          {"id":"p2","kind":"chat","name":"Чат","preset":null},
          {"id":"p3","kind":"text","name":"Текст","preset":null}
        ],
        "nodes":[
          {"id":"s1","label":"","op":{"kind":"repeat","job":"scroll","until":"found","input":"p1","seconds":40,"limit":12},"next":"s2","fallback":"stop"},
          {"id":"s2","label":"","op":{"kind":"do","job":"draft_voice","args":["p2","p3"]},"next":"s3","fallback":"stop"},
          {"id":"s3","label":"","op":{"kind":"do","job":"send","args":["p2"]},"next":"s4","fallback":"stop"},
          {"id":"s4","label":"","op":{"kind":"do","job":"present","args":[]},"next":"end","fallback":"stop"}
        ]
    })).unwrap();
    if !send {
        f.nodes[1].next = "s4".into();
        f.nodes.remove(2);
    }
    f
}

#[tokio::test]
async fn saved_telegram_walk_runs_through_the_window_gate_and_never_retries() {
    use crate::personal_telegram::testing::Scenario;
    use mika_core::{
        agent::Agent,
        confirm::{Answer, Confirmations, DecidedBy},
        flow::Library,
        policy::{AuditLog, PolicyGate, RuleStore},
        session::Session,
        storage::Db,
        work_order::telegram::{OwnerInput, TelegramRuns},
        StateHandle,
    };
    use std::{sync::Arc, time::Duration};
    for (case, scenario, expect, sends) in [
        ("walk", Scenario::PlanOnly, "verified", 0),
        ("voice", Scenario::RecordOnly, "draft", 0),
        ("deliver", Scenario::Delivered, "sent", 1),
        ("limit", Scenario::Delivered, "limit", 0),
        ("missing_ack", Scenario::Unknown, "unknown", 1),
        ("identity", Scenario::SwitchedAccount, "changed", 0),
        ("existing", Scenario::ExistingDraft, "occupied", 0),
        ("deny", Scenario::Delivered, "failed", 0),
        ("cancel", Scenario::Delivered, "stopped", 0),
    ] {
        let db = Arc::new(Db::open_in_memory().unwrap());
        let (env, f) = crate::testing::env_with(db.clone(), r"C:\Users\fixture");
        personal_fixture(&f);
        if case == "limit" {
            // The target is already visible after one scroll. A third page is
            // still needed to rule out another chat with the same display name.
            f.list_metadata.lock().position = Some((1, 4));
            let mut meta = f.after_scroll_metadata.lock();
            meta[0].at_end = false;
            meta[0].position = Some((2, 4));
        }
        let replay = crate::personal_telegram::testing::connect(&env, scenario);
        let mut reg = mika_core::tools::ToolRegistry::new();
        crate::register_all(&mut reg, &env, &[]);
        let bus = env.shared.bus.clone();
        let state = StateHandle::new(bus.clone());
        let confirms = Confirmations::new(bus.clone(), state.clone());
        let gate = Arc::new(PolicyGate::new(
            RuleStore::new(db.clone()),
            AuditLog::new(db.clone()),
            confirms.clone(),
        ));
        let agent = Arc::new(Agent::new(
            Arc::new(LocalOnly),
            Arc::new(reg),
            gate,
            bus.clone(),
            state,
            "local".into(),
        ));
        let session = Session::new(agent.clone(), confirms.clone(), bus);
        let windows = crate::testing::Fake(f.clone());
        session.set_window_probe(Arc::new(move |id| crate::observation::probe(&windows, id)));
        let book = Library::new(&db);
        let mut flow = voice_flow(!matches!(case, "walk" | "voice"));
        if case == "limit" {
            if let mika_core::flow::Op::Repeat { limit, .. } = &mut flow.nodes[0].op {
                *limit = 1;
            }
        }
        if case == "walk" {
            flow.params.truncate(1);
            flow.nodes.remove(1);
            flow.nodes[0].next = "s4".into();
        }
        let version = book.save(None, &flow).unwrap();
        let host = TelegramRuns::default();
        let ticket = host.open(&session.orders, &book, version).unwrap();
        let input = || match case {
            "walk" => OwnerInput::Find {
                contact: "Алексей Новиков".into(),
            },
            "voice" => OwnerInput::Draft {
                contact: "Алексей Новиков".into(),
                phrase: mika_core::dispatch_once::INTRO.into(),
            },
            _ => OwnerInput::Instruction {
                original: INTRO_COMMAND.replace("запиши", "отправь"),
            },
        };
        let mut answered = false;
        let answer=tokio::time::timeout(Duration::from_secs(15),async{
            let run=host.execute(&book,&ticket,input(),&agent);
            tokio::pin!(run);
            loop {
                tokio::select! {
                    done=&mut run=>break done,
                    _=tokio::time::sleep(Duration::from_millis(3))=>{
                        if let Some(req)=confirms.pending(){
                            assert!(!answered,"second grant in {case}");
                            assert!(req.assessment.ephemeral && !req.allow_always);
                            assert!(replay.calls.lock().is_empty());
                            assert!(f.ui_calls.lock().iter().all(|call|!call.starts_with("invoke ")&&!call.starts_with("scroll ")));
                            answered=true;
                            if case=="cancel"{host.close(&ticket);}
                            let _=confirms.answer(req.id,if case=="deny"{Answer::Deny}else{Answer::Once},DecidedBy::Button);
                        }
                    }
                }
            }
        }).await.unwrap_or_else(|_|panic!("time limit in {case}"));
        if case == "cancel" {
            assert!(matches!(
                answer,
                Err(mika_core::work_order::telegram::Error::Stopped)
            ));
        } else {
            let report = answer.unwrap();
            assert_eq!(report.status, expect, "{case} {}", report.message);
            if case != "deny" {
                assert!(report.scrolls > 0 && report.scrolls <= 12)
            }
            if case == "limit" {
                assert_eq!(report.scrolls, 1);
                let events = f.ui_calls.lock();
                assert_eq!(
                    events.iter().filter(|c| c.starts_with("scroll ")).count(),
                    1
                );
                assert!(!events.iter().any(|c| c.starts_with("invoke ")));
                assert!(env.shared.voice_notes.preview().is_none());
            }
            if case == "voice" {
                let note = env.shared.voice_notes.preview().unwrap();
                assert_eq!(report.note, Some(note.origin.to_string()));
                assert_eq!(note.text, mika_core::dispatch_once::INTRO);
                assert_eq!(note.millis, 4200);
            } else {
                assert!(report.note.is_none())
            }
        }
        assert!(answered, "no window grant in {case}");
        assert!(host.execute(&book, &ticket, input(), &agent).await.is_err());
        let calls = replay.calls.lock();
        assert_eq!(
            calls.iter().filter(|c| c.as_str() == "sendMessage").count(),
            sends,
            "{case}"
        );
        if matches!(case, "walk" | "voice" | "deny" | "cancel" | "limit") {
            assert!(calls.is_empty(), "{case}")
        }
        assert!(calls
            .iter()
            .all(|c| matches!(c.as_str(), "getMe" | "getUser" | "getChat" | "sendMessage")));
        assert!(
            f.typed.lock().is_empty() && f.chords.lock().is_empty() && f.focused.lock().is_empty()
        );
        assert!(session.orders.active().is_empty());
    }
}
