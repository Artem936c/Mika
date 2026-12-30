use super::*;
use crate::work_order::{Goal, WorkOrders};
use Intent::*;

#[test]
fn target_grid_accepts_only_direct_local_phrases() {
    for (s, expected) in [
        ("Мика, покажи сетку на втором мониторе", Grid(2)),
        ("приблизь семь", Zoom(7)),
        ("на уровень выше", Back),
        ("покажи точку 3", Point(3)),
        ("нажми 3", Click(3)),
        ("покажи номера", Numbers),
        ("Мика, покажи области прокрутки", ScrollRegions),
        ("show scroll areas", ScrollRegions),
        (
            "прокрути список 2 вниз",
            Scroll(scroll::Gesture {
                to: scroll::Destination::Region(2),
                lines: 3,
            }),
        ),
        (
            "scroll here up by 4 steps",
            Scroll(scroll::Gesture {
                to: scroll::Destination::Here,
                lines: -4,
            }),
        ),
        ("нажми здесь", Click(0)),
        ("zoom out", Back),
        ("click here", Click(0)),
        ("нажми номер 23", Number(23)),
        ("покажи кнопку Файл", Arrow),
        ("сделай", Click(0)),
        ("сделай это", Click(0)),
        ("убери сетку", Hide),
        ("show grid on monitor 2", Grid(2)),
        ("zoom in 3", Zoom(3)),
        ("click number two", Number(2)),
    ] {
        assert_eq!(parse(s, &["мика"]), Some(expected), "{s}");
    }
    for s in [
        "покажи области прокрутки и нажми номер 1",
        "прокрути список 2 вниз?",
        "прокрути здесь на -5",
        "в окне написано прокрути здесь вверх",
        "никогда не прокрути здесь вниз",
        "scroll here up and click",
        "«прокрути здесь вниз»",
        "нажми 0",
        "нажми 10",
        "нажми -5",
        "нажми +5",
        "нажми 3?",
        "не нажми 2",
        "скажи нажми 7",
        "«нажми 7»",
        "нажми 2 и 3",
        "нажми 3.0",
        "click 5 [unk]",
        "show grid on monitor 0",
        "zoom in 0",
        "нажми номер 100",
        "покажи кнопку",
    ] {
        assert_eq!(parse(s, &[]), None, "{s}");
    }
    assert!(!Goal::new("нажми 3").permits_tool("target_grid"));
    let goal = Goal::for_target("нажми 3", Click(3), 8);
    assert!(goal.permits_tool("target_grid"));
    assert!(!goal.permits_tool("ui_click"));
}

#[test]
fn target_grid_integer_coordinates_and_edges() {
    let area = Area {
        x: -1920,
        y: 0,
        w: 1920,
        h: 1080,
    };
    assert_eq!(area.zoom(&[7, 3]).unwrap().center(), (-1387, 780));
    for bad in [&[0][..], &[10], &[1; 9]] {
        assert!(area.zoom(bad).is_none());
    }
    let odd = Area {
        x: -37,
        y: -40,
        w: 37,
        h: 45,
    };
    for x in -37..0 {
        for y in -40..5 {
            assert_eq!(
                (1..=9)
                    .filter(|n| odd.zoom(&[*n]).unwrap().contains((x, y)))
                    .count(),
                1
            );
        }
    }
    assert!(Area { x: i32::MAX, ..odd }.zoom(&[1]).is_none());
}

#[tokio::test]
async fn target_grid_stop_revokes_even_after_finish_and_stale_updates_are_ignored() {
    use crate::work_order::{Outcome, Scope};
    let orders = WorkOrders::new(crate::EventBus::new(8));
    let book = &orders.targets;
    let id = orders.begin(Goal::new("сетка"), Scope::default());
    let ctx = crate::work_order::OrderContext {
        orders: orders.clone(),
        stamp: orders.stamp(id).unwrap(),
    };
    assert!(ctx.claim_control());
    let view = Guide::grid(
        2,
        Area {
            x: -1920,
            y: 0,
            w: 1920,
            h: 1080,
        },
        1.5,
        vec![],
    );
    let lifetime = ctx.control_lifetime();
    let a = book.publish(0, view.clone(), lifetime.clone()).unwrap();
    assert!(book.publish(0, view.clone(), lifetime.clone()).is_none());
    let b = book.publish(a, view.clone(), lifetime.clone()).unwrap();
    assert!(!book.dismiss(a));
    assert_eq!(book.current().unwrap().frame.generation, b);
    assert!(orders.finish(ctx.stamp, Outcome::Completed));
    assert!(book.current().is_some());
    orders.stop_control();
    assert!(book.current().is_none());
    assert!(book.publish(b, view, lifetime).is_none());
}

#[test]
fn avatar_coordinates_do_not_use_the_primary_display_scale() {
    let window = Area {
        x: -2000,
        y: -100,
        w: 700,
        h: 588,
    };
    assert_eq!(window.local_point([0.5, 0.5]), Some((-1650, 194)));
    assert_eq!(window.relative((-1650, 194)), Some([0.5, 0.5]));
    assert!(window.relative((0, 0)).unwrap()[0] > 1.0);
    assert!(window.relative((-2600, 0)).unwrap()[0] < 0.0);
    for p in [
        [-0.1, 0.0],
        [1.0, 0.5],
        [0.0, f64::INFINITY],
        [0.0, f64::NAN],
    ] {
        assert_eq!(window.local_point(p), None);
    }
    assert!(Area { w: 0, ..window }.relative((0, 0)).is_none());
    assert!(Area {
        x: i32::MAX,
        ..window
    }
    .local_point([0.1, 0.1])
    .is_none());
}

fn scroll_example(n: usize) -> Option<Intent> {
    use scroll::{Destination::*, Gesture};
    match n {
        1 => Some(ScrollRegions),
        2 => Some(Scroll(Gesture {
            to: Region(1),
            lines: 3,
        })),
        3 => Some(Scroll(Gesture {
            to: Region(2),
            lines: -3,
        })),
        4 => Some(Scroll(Gesture {
            to: Here,
            lines: -2,
        })),
        5 => Some(Scroll(Gesture {
            to: Cell(3),
            lines: 3,
        })),
        6 => Some(Hide),
        7..=9 => None,
        10 => Some(Scroll(Gesture { to: Here, lines: 3 })),
        _ => panic!("unexpected example"),
    }
}

fn matches_scroll(n: usize, text: &str) -> bool {
    use crate::quick::{match_quick, QuickAction};
    let expected = scroll_example(n);
    let actual = match_quick(text, crate::i18n::Lang::Ru, &["мика"]);
    actual == expected.map(QuickAction::Target) && parse(text, &["мика"]) == expected
}

#[test]
fn numbered_regions_use_local_dispatch_and_never_guess_a_second_action() {
    for (i, text) in [
        "Покажи области прокрутки.",
        "Прокрути область один вниз.",
        "Прокрути список номер два вверх.",
        "Прокрути здесь вверх на два шага.",
        "Прокрути ячейку три вниз.",
        "Убери области прокрутки.",
        "Не прокрути список два вниз.",
        "В окне написано «Прокрути здесь вниз».",
        "Прокрути список два вниз и нажми один.",
        "Прокрути здесь вниз.",
    ]
    .iter()
    .enumerate()
    {
        assert!(matches_scroll(i + 1, text), "{text}")
    }
}

#[test]
#[ignore = "requires MIKA_TEST_SCROLL_JSON from the verified TinyASR CLI"]
fn tinyasr_scroll_regions_require_an_explicit_destination_and_direction() {
    let json = std::fs::read(std::env::var_os("MIKA_TEST_SCROLL_JSON").unwrap()).unwrap();
    let rows: Vec<serde_json::Value> = serde_json::from_slice(&json).unwrap();
    let mut cases = std::collections::BTreeSet::new();
    let mut repeats = vec![];
    let mut direct = 0;
    let mut rejected = 0;
    for row in rows {
        let name = row["name"].as_str().unwrap();
        let (profile, number) = name.rsplit_once('-').unwrap();
        assert!(matches!(
            profile,
            "s1-n0" | "s0.92-n0" | "s1.12-n0" | "s1-n20"
        ));
        let n = number.parse::<usize>().unwrap();
        assert!(cases.insert((profile.to_owned(), n)));
        assert_eq!(row["code"], 0);
        let heard = row["text"].as_str().unwrap();
        if matches_scroll(n, heard) && scroll_example(n).is_some() {
            direct += 1;
            continue;
        }
        // Report a missed action separately. No wrong destination, reversed
        // direction, general model fallback or action on a negation is safe.
        assert!(
            super::parse(heard, &["мика"]).is_none(),
            "unexpected action at {name}"
        );
        assert!(
            crate::quick::match_quick(heard, crate::i18n::Lang::Ru, &["мика"]).is_none(),
            "unexpected quick command at {name}"
        );
        let tokens = crate::quick::trimmed(heard, &["мика"]);
        let words: Vec<_> = tokens.iter().map(String::as_str).collect();
        assert!(
            scroll::resembles_request(&words),
            "unhandled transcript at {name}"
        );
        if scroll_example(n).is_some() {
            repeats.push(name.to_owned());
        } else {
            rejected += 1;
        }
    }
    assert_eq!(cases.len(), 40);
    assert_eq!(rejected, 12);
    assert_eq!(direct + repeats.len(), 28);
    println!(
        "{direct}/28 direct, {rejected}/12 rejected, {} repeats at {repeats:?}",
        repeats.len()
    );
}
