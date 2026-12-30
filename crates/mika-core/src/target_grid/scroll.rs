//! Bounded, single-use local scrolling. Element identities never leave the
//! process. The overlay receives only a number and a rectangle.

use super::{numeric, Area};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Destination {
    Region(u8),
    Cell(u8),
    Here,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Gesture {
    pub to: Destination,
    pub lines: i8,
}

pub(super) fn parse(w: &[&str]) -> Option<Gesture> {
    use Destination::*;
    let (verb, words) = w.split_first()?;
    let en = match *verb {
        "прокрути" | "пролистай" => false,
        "scroll" => true,
        _ => return None,
    };
    let (to, tail) = match words {
        ["здесь" | "тут", rest @ ..] if !en => (Here, rest),
        ["here", rest @ ..] if en => (Here, rest),
        ["ячейку", n, rest @ ..] if !en => (Cell(numeric(n, 9)?), rest),
        ["cell", n, rest @ ..] if en => (Cell(numeric(n, 9)?), rest),
        ["список" | "область", "номер", n, rest @ ..] | ["список" | "область", n, rest @ ..]
            if !en =>
        {
            (Region(numeric(n, 99)?), rest)
        }
        ["list" | "area", "number", n, rest @ ..] | ["list" | "area", n, rest @ ..] if en => {
            (Region(numeric(n, 99)?), rest)
        }
        _ => return None,
    };
    let (direction, count) = tail.split_first()?;
    let sign = match (en, *direction) {
        (false, "вниз" | "ниже") | (true, "down") => 1,
        (false, "вверх" | "выше") | (true, "up") => -1,
        _ => return None,
    };
    let n = match count {
        [] => 3,
        ["на", n] | ["на", n, "шаг" | "шага" | "шагов"] if !en => numeric(n, 9)?,
        ["by", n] | ["by", n, "step" | "steps"] if en => numeric(n, 9)?,
        _ => return None,
    };
    Some(Gesture {
        to,
        lines: sign * n as i8,
    })
}

/// Called only after a complete quick command has failed to match.
/// Never guess a direction, retry an input, or send these fragments to a
/// model that might interpret them as a sequence of desktop actions.
pub(crate) fn resembles_request(words: &[&str]) -> bool {
    let w = match words {
        ["не" | "никогда", "прокрути" | "пролистай", ..]
        | ["не", "прокручивай" | "пролистывай", ..]
        | ["never" | "dont", "scroll", ..]
        | ["do", "not", "scroll", ..] => return true,
        ["в", "окне", "написано", tail @ ..]
        | ["на", "экране", "написано", tail @ ..]
        | ["the", "window", "says", tail @ ..] => tail,
        _ => words,
    };
    matches!(
        w,
        [
            "прокрути" | "пролистай",
            "список" | "область" | "здесь" | "тут" | "ячейку",
            ..
        ] | ["scroll", "list" | "area" | "here" | "cell", ..]
    )
}

/// UIA percentages in ten-thousandths. The key is valid only for the
/// displayed window instance. It is never sent to the webview or persisted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegionInfo {
    pub key: Vec<i32>,
    pub area: Area,
    at: u32,
    view: u32,
}

impl RegionInfo {
    pub fn new(key: Vec<i32>, area: Area, percent: f64, visible: f64) -> Option<Self> {
        if !(1..=64).contains(&key.len())
            || !area.valid()
            || !(0.0..=100.).contains(&percent)
            || !(visible > 0. && visible < 100.)
        {
            return None;
        }
        let view = (visible * 10000.).round() as u32;
        (view > 0 && view < 1_000_000).then_some(Self {
            key,
            area,
            at: (percent * 10000.).round() as u32,
            view,
        })
    }
    pub fn can_move(&self, lines: i8) -> bool {
        match lines {
            1..=9 => self.at < 1_000_000,
            -9..=-1 => self.at > 0,
            _ => false,
        }
    }
    pub fn same_region(&self, other: &Self) -> bool {
        self.area == other.area && self.key == other.key && self.view == other.view
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Moved,
    Waiting,
    Unexpected,
}

/// A successful method call alone cannot tell which region moved. Refuse
/// replaced controls and changes elsewhere, even if the chosen one moved too.
pub fn verify_change(
    before: &[RegionInfo],
    after: &[RegionInfo],
    chosen: &RegionInfo,
    gesture: Gesture,
) -> Change {
    if before.len() != after.len()
        || before.is_empty()
        || before.len() > 99
        || !chosen.can_move(gesture.lines)
    {
        return Change::Unexpected;
    }
    let mut selected = None;
    for (i, old) in before.iter().enumerate() {
        if before[..i].iter().any(|r| r.key == old.key) {
            return Change::Unexpected;
        }
        let Some(new) = after.iter().find(|r| r.same_region(old)) else {
            return Change::Unexpected;
        };
        if old == chosen {
            selected = Some(match (old.at.cmp(&new.at), gesture.lines.is_positive()) {
                (std::cmp::Ordering::Less, true) | (std::cmp::Ordering::Greater, false) => {
                    Change::Moved
                }
                (std::cmp::Ordering::Equal, _) => Change::Waiting,
                _ => Change::Unexpected,
            });
        } else if old != new {
            return Change::Unexpected;
        }
    }
    selected.unwrap_or(Change::Unexpected)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Destination::*;

    #[test]
    fn a_scroll_is_never_a_button_press_or_an_unbounded_loop() {
        for (text, to, lines) in [
            ("прокрути список номер два вниз", Region(2), 3),
            ("прокрути область 4 вверх на один шаг", Region(4), -1),
            ("прокрути ячейку три вниз на 8", Cell(3), 8),
            ("прокрути здесь вверх", Here, -3),
            ("прокрути область два выше", Region(2), -3),
            ("прокрути здесь ниже на три шага", Here, 3),
            ("scroll list 2 down by 4", Region(2), 4),
            ("scroll area number 19 down", Region(19), 3),
            ("scroll cell 8 up", Cell(8), -3),
            ("scroll here up by one step", Here, -1),
        ] {
            assert_eq!(
                parse(&text.split_whitespace().collect::<Vec<_>>()),
                Some(Gesture { to, lines }),
                "{text}"
            );
        }
        for text in [
            "не прокрути список 2 вниз",
            "прокрути вниз",
            "прокрути здесь",
            "прокрути ячейку ноль вниз",
            "прокрути область 02 вверх",
            "прокрути область 1 вниз до конца",
            "scroll 3 down",
            "scroll cell 10 down",
            "scroll list 2 up by 0",
            "scroll list 3 down by 31",
            "scroll here down and click",
            "scroll here down up",
            "scroll area 100 down",
        ] {
            assert_eq!(
                parse(&text.split_whitespace().collect::<Vec<_>>()),
                None,
                "{text}"
            );
        }
    }

    #[test]
    fn unclear_speech_is_a_request_to_repeat_not_a_phonetic_alias() {
        for text in [
            "прокрути список номер два в эх",
            "прокрути список номер два вэх",
            "прокрути здесь веб на два штага",
            "прокрути здесь вверх на два штага",
            "прокрути область 1 вниз и нажми 1",
            "в окне написано прокрути здесь вниз",
            "не прокрути область один вниз",
            "не прокрути с 52 вниз",
            "не прокручивай список вниз",
            "do not scroll here down",
            "scroll list 5",
        ] {
            let words = text.split_whitespace().collect::<Vec<_>>();
            assert!(resembles_request(&words), "{text}");
            assert_eq!(parse(&words), None, "{text}");
        }
        for text in [
            "как прокрутить область",
            "что значит прокрути",
            "напиши прокрути область",
            "прокрути музыку",
            "пролистай чаты в телеграм",
        ] {
            assert!(
                !resembles_request(&text.split_whitespace().collect::<Vec<_>>()),
                "{text}"
            );
        }
    }
    fn sample(id: i32, at: f64) -> RegionInfo {
        RegionInfo::new(
            vec![1, id],
            Area {
                x: -1200 + id * 110,
                y: 34,
                w: 100,
                h: 190,
            },
            at,
            30.,
        )
        .unwrap()
    }
    #[test]
    fn only_one_region_moves_in_the_requested_direction() {
        let before = [sample(1, 0.), sample(2, 50.)];
        let down = Gesture {
            to: Region(2),
            lines: 3,
        };
        let compare = |a, b| verify_change(&before, &[b, a], &before[1], down);
        assert_eq!(compare(sample(1, 0.), sample(2, 60.)), Change::Moved);
        assert_eq!(compare(sample(1, 0.), sample(2, 50.)), Change::Waiting);
        assert_eq!(compare(sample(1, 0.), sample(2, 49.)), Change::Unexpected);
        assert_eq!(compare(sample(1, 1.), sample(2, 60.)), Change::Unexpected);
        assert_eq!(compare(sample(1, 0.), sample(3, 60.)), Change::Unexpected);
        assert_eq!(compare(sample(2, 50.), sample(2, 60.)), Change::Unexpected);
        let mut different = sample(2, 60.);
        different.area.x += 1;
        assert_eq!(compare(sample(1, 0.), different), Change::Unexpected);
        assert_eq!(
            verify_change(&before, &before[..1], &before[1], down),
            Change::Unexpected
        );
        let mut up = down;
        up.lines = -1;
        assert_eq!(
            verify_change(&before, &[sample(1, 0.), sample(2, 30.)], &before[1], up),
            Change::Moved
        );
    }

    #[test]
    fn no_unknown_positions_identifiers_or_wraparound() {
        let sample = sample(1, 90.);
        let area = sample.area;
        for (p, size) in [
            (f64::NAN, 1.),
            (f64::INFINITY, 1.),
            (-1., 1.),
            (100.1, 1.),
            (1., 0.),
            (2., 100.),
            (3., f64::NAN),
        ] {
            assert!(RegionInfo::new(vec![7], area, p, size).is_none())
        }
        for key in [vec![], vec![8; 65]] {
            assert!(RegionInfo::new(key, area, 0., 10.).is_none())
        }
        assert!(RegionInfo::new(
            vec![7],
            Area {
                x: i32::MAX,
                ..area
            },
            0.,
            10.
        )
        .is_none());
        assert!(!RegionInfo::new(vec![7], area, 0., 10.)
            .unwrap()
            .can_move(-1));
        assert!(!RegionInfo::new(vec![7], area, 100., 10.)
            .unwrap()
            .can_move(3));
        assert!(!sample.can_move(0));
        assert!(sample.can_move(1) && sample.can_move(-1));
    }
}
