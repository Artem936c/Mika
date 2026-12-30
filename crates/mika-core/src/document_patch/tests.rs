use super::*;
use crate::work_order::WindowId;
fn fixture(text: &str, n: &str) -> (Version, Change) {
    let start = text[..text.rfind(n).unwrap()].encode_utf16().count();
    let base = Version {
        window: WindowId {
            handle: 4,
            pid: 75,
            started: 21,
        },
        document: 13,
        element: 17,
        text: text.into(),
        selection: Some(Span {
            start,
            end: start + n.encode_utf16().count(),
        }),
        modified: State::Yes,
        autosave: State::No,
    };
    let intent = base.propose("10 календарных дней").unwrap();
    (base, intent)
}

#[test]
fn open_edit_rebases_only_disjoint_changes() {
    let (base, intended) = fixture(
        "📎 Договор\r\n1.1 5 рабочих дней.\r\n2.1 5 рабочих дней.\r\n3.2 96 200 ₽\r\n4.1 Заметка",
        "5 рабочих дней",
    );
    assert_eq!(intended.before, "5 рабочих дней");
    let mut current = base.clone();
    // The same visible title never authorizes another editor, tab or process.
    for i in 0..5 {
        let mut other = base.clone();
        match i {
            0 => other.window.handle += 1,
            1 => other.window.pid += 1,
            2 => other.window.started += 1,
            3 => other.document += 1,
            _ => other.element += 1,
        }
        assert_eq!(
            preview_patch(&base, &intended, &other),
            Err(Conflict::DifferentTarget)
        );
    }
    let initial = preview_patch(&base, &intended, &current).unwrap();
    assert!(!initial.rebased);
    assert!(initial
        .expected
        .contains("1.1 5 рабочих дней.\r\n2.1 10 календарных дней."));
    current.selection = None;
    current.text = current
        .text
        .replace("Договор", "Договор № 21")
        .replace("Заметка", "Заметка пользователя");
    let fresh = preview_patch(&base, &intended, &current).unwrap();
    assert!(fresh.rebased);
    assert!(fresh.change.range.start > intended.range.start);
    assert!(fresh
        .expected
        .ends_with("3.2 96 200 ₽\r\n4.1 Заметка пользователя"));
    assert!(!initial.applies_to(&current));
    current.text = current.text.replace("2.1 5", "2.1 8");
    assert!(preview_patch(&base, &intended, &current).is_err());

    let applied = Version {
        text: fresh.expected.clone(),
        ..base
    };
    let mut later = applied.clone();
    later.text.push_str(" и коллеги");
    let undo = fresh.inverse();
    let restore = preview_patch(&applied, &undo, &later).unwrap();
    assert!(restore
        .expected
        .contains("1.1 5 рабочих дней.\r\n2.1 5 рабочих дней."));
    assert!(restore.expected.ends_with("Заметка пользователя и коллеги"));
    later.text = later.text.replace("10 календарных дней", "12 месяцев");
    assert!(preview_patch(&applied, &undo, &later).is_err());
    later.text = restore.expected;
    assert!(preview_patch(&applied, &undo, &later).is_err())
}

#[test]
fn utf16_boundaries_duplicates_and_readback_are_explicit() {
    let (mut base, request) = fixture("📌 Уточнить срок\r\nСрок", "Срок");
    for range in [
        Span { start: 1, end: 3 },
        Span { start: 0, end: 1 },
        Span { start: 2, end: 2 },
        Span {
            start: 0,
            end: usize::MAX,
        },
    ] {
        assert!(range.slice(&base.text).is_none());
    }
    let middle = base.text.split_once('\r').unwrap().0.encode_utf16().count() + 1;
    assert!(Span {
        start: 0,
        end: middle
    }
    .slice(&base.text)
    .is_none());
    let preview = preview_patch(&base, &request, &base).unwrap();
    assert!(preview.applies_to(&base));
    base.selection = None;
    assert!(!preview.applies_to(&base));
    base.text = preview.expected.clone();
    assert!(preview.verifies(&base));
    base.text.push('!');
    assert!(!preview.verifies(&base));
    let (a, edit) = fixture("Section\nSection", "Section");
    let b = Version {
        text: "Section".into(),
        ..a.clone()
    };
    assert!(matches!(
        preview_patch(&a, &edit, &b),
        Err(Conflict::Ambiguous | Conflict::Overlap)
    ));
    let mut bad = edit;
    bad.before = "forged".into();
    assert_eq!(preview_patch(&a, &bad, &a), Err(Conflict::InvalidRange));
}

#[test]
fn intervention_inside_selection_and_insertion_at_the_edges_are_distinct() {
    let (original, edit) = fixture("One ABC here", "ABC");
    for (now, ok) in [
        ("One ABC! here", true),
        ("One •ABC here", true),
        ("One AXBC here", false),
        ("One AC here", false),
        ("Two ABC there", true),
        ("One ABCABC here", false),
    ] {
        let current = Version {
            text: now.into(),
            ..original.clone()
        };
        assert_eq!(
            preview_patch(&original, &edit, &current).is_ok(),
            ok,
            "{now}"
        );
    }
}

#[test]
fn bounded_rebase_stops_on_large_or_hostile_input() {
    let (v, edit) = fixture("old section", "old");
    assert_eq!(v.propose(""), Err(Conflict::InvalidRange));
    assert_eq!(v.propose("old"), Err(Conflict::InvalidRange));
    assert_eq!(v.propose("bad\0text"), Err(Conflict::InvalidRange));
    assert_eq!(
        v.propose(&"x".repeat(MAX_CHANGE + 1)),
        Err(Conflict::TooLarge)
    );
    let huge = Version {
        text: "x".repeat(MAX_TEXT + 1),
        ..v.clone()
    };
    assert_eq!(preview_patch(&v, &edit, &huge), Err(Conflict::TooLarge));
    let mut filled = v.clone();
    filled.text.push_str(&"a".repeat(30_000));
    let other = Version {
        text: filled.text.replace('a', "z"),
        ..filled.clone()
    };
    assert_eq!(
        preview_patch(&filled, &edit, &other),
        Err(Conflict::TooLarge)
    );
}

/// Enumerate every common subsequence for short texts. Accept the target
/// exactly when all longest alignments preserve the same contiguous span.
#[test]
fn every_optimal_alignment_must_agree_on_the_original_range() {
    type Pairs = Vec<(usize, usize)>;
    fn matches(a: &[u8], b: &[u8], pairs: &mut Pairs, choices: &mut Vec<Pairs>) {
        if choices.first().is_none_or(|v| pairs.len() >= v.len()) {
            if choices.first().is_some_and(|v| pairs.len() > v.len()) {
                choices.clear()
            }
            choices.push(pairs.clone());
        }
        let (from, to) = pairs.last().map_or((0, 0), |(i, j)| (i + 1, j + 1));
        for (i, x) in a.iter().enumerate().skip(from) {
            for (j, y) in b.iter().enumerate().skip(to) {
                if x == y {
                    pairs.push((i, j));
                    matches(a, b, pairs, choices);
                    pairs.pop();
                }
            }
        }
    }
    let words: Vec<_> = (1..32).map(|n| format!("{n:b}")[1..].to_owned()).collect();
    for a in &words {
        for b in &words {
            let mut choices = Vec::new();
            matches(a.as_bytes(), b.as_bytes(), &mut Vec::new(), &mut choices);
            for start in 0..a.len() {
                for end in start + 1..=a.len() {
                    let first = choices[0]
                        .iter()
                        .find_map(|(i, j)| (*i == start).then_some(*j));
                    let expected = first.filter(|&offset| {
                        choices
                            .iter()
                            .all(|p| (start..end).all(|i| p.contains(&(i, offset + i - start))))
                    });
                    assert_eq!(
                        alignment::map(a, b, start..end).ok(),
                        expected,
                        "{a:?}, {b:?}, {start}..{end}"
                    );
                }
            }
        }
    }
}

#[test]
fn open_edit_rebases_only_disjoint_changes_after_reacquiring_the_original_window() {
    use crate::{
        work_order::{WindowSource, WorkOrders},
        EventBus,
    };
    let (base, edit) = fixture("2.1 5 рабочих дней\n4.1 Заметка", "5 рабочих дней");
    let orders = WorkOrders::new(EventBus::new(16));
    let source = WindowSource {
        id: base.window,
        process: "winword.exe".into(),
        title: "Agreement.docx".into(),
        display: [0, 0, 1920, 1080],
    };
    let mut run = orders
        .queue_local()
        .visual("Review selection", true)
        .unwrap();
    let first = run.current().unwrap();
    assert!(orders.allow_source(first.stamp, source.clone()));
    let draft = preview_patch(&base, &edit, &base).unwrap();
    let guard = orders.watch_intervention(first.stamp, base.window).unwrap();
    assert_eq!(orders.human_input(), 1);
    assert!(!first.is_live());
    drop(guard);
    assert!(run.current().is_none());
    let mut same_title = source.clone();
    same_title.id.handle += 1;
    assert!(!run.resume(same_title));
    assert!(run.resume(source));
    let second = run.current().unwrap();
    assert_ne!(first.stamp, second.stamp);
    let changed = Version {
        text: format!("{} пользователя", base.text),
        ..base.clone()
    };
    assert!(!draft.applies_to(&changed));
    let reviewed = preview_patch(&base, &edit, &changed).unwrap();
    assert!(reviewed.rebased && reviewed.expected.ends_with("Заметка пользователя"));
    let stop = second.control_lifetime();
    orders.escape_control();
    assert!(stop.is_cancelled() && !second.is_live() && run.current().is_none());
    assert!(orders
        .watch_intervention(second.stamp, base.window)
        .is_err());
}
