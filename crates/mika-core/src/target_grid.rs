//! Local visual targeting. A frame is a revision of a drawing, never an
//! input grant. Only the physical geometry goes to the overlay.
use crate::work_order::{WindowId, WindowSource};
use parking_lot::Mutex;
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

pub mod scroll;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Grid(u8),
    Zoom(u8),
    Back,
    Point(u8),
    Click(u8),
    Numbers,
    Number(u8),
    ScrollRegions,
    Scroll(scroll::Gesture),
    Arrow,
    Hide,
}

impl Intent {
    pub fn needs_frame(self) -> bool {
        !matches!(
            self,
            Self::Grid(_) | Self::Numbers | Self::Arrow | Self::ScrollRegions
        )
    }
}

pub fn numeric(s: &str, max: u8) -> Option<u8> {
    let n = match s {
        "один" | "одну" | "первом" | "one" | "first" => 1,
        "два" | "две" | "втором" | "two" | "second" => 2,
        "три" | "третьем" | "three" | "third" => 3,
        "четыре" | "четвертом" | "four" | "fourth" => 4,
        "пять" | "пятом" | "five" | "fifth" => 5,
        "шесть" | "шестом" | "six" | "sixth" => 6,
        "семь" | "седьмом" | "seven" | "seventh" => 7,
        "восемь" | "восьмом" | "eight" | "eighth" => 8,
        "девять" | "девятом" | "nine" | "ninth" => 9,
        "десять" | "ten" => 10,
        _ if s.len() <= 2 && !s.starts_with('0') => s.parse().ok()?,
        _ => return None,
    };
    (1..=max).contains(&n).then_some(n)
}

/// Do not turn punctuation removal into an action, e.g. quoted or negative
/// numbers, questions, multiple sentences, or incomplete speech transcripts.
pub fn parse(text: &str, names: &[&str]) -> Option<Intent> {
    use Intent::*;
    let plain = text.trim().trim_end_matches(['.', '!']);
    if plain
        .chars()
        .any(|c| !c.is_alphanumeric() && !c.is_whitespace() && c != ',')
        || plain
            .split_whitespace()
            .any(|w| w.eq_ignore_ascii_case("unk"))
    {
        return None;
    }
    let words = crate::quick::trimmed(plain, names);
    let w: Vec<_> = words.iter().map(String::as_str).collect();
    if let Some(action) = scroll::parse(&w) {
        return Some(Scroll(action));
    }
    Some(match w.as_slice() {
        ["покажи" | "включи", "сетку"] | ["show", "grid"] | ["show", "the", "grid"] => {
            Grid(1)
        }
        ["покажи" | "включи", "сетку", "на", n, "мониторе" | "экране"]
        | ["покажи" | "включи", "сетку", "на", "мониторе" | "экране", n]
        | ["show", "grid", "on", "monitor" | "screen", n]
        | ["show", "grid", "on", "the", n, "monitor" | "screen"] => Grid(numeric(n, 64)?),
        ["на", "уровень", "выше"] | ["сетка", "назад"] | ["zoom", "out"] => {
            Back
        }
        ["приблизь" | "увеличь" | "zoom", n] | ["приблизь", "ячейку", n] | ["zoom", "in", n] => {
            Zoom(numeric(n, 9)?)
        }
        ["покажи", "точку" | "ячейку", n] | ["show", "point" | "cell", n] => {
            Point(numeric(n, 9)?)
        }
        ["нажми", "здесь" | "сюда"]
        | ["сделай"]
        | ["сделай", "это"]
        | ["click", "here"]
        | ["do", "it"] => Click(0),
        ["нажми" | "кликни" | "click", n] | ["нажми", "ячейку", n] => {
            Click(numeric(n, 9)?)
        }
        ["покажи", "области", "прокрутки"]
        | ["покажи", "списки", "для", "прокрутки"]
        | ["show", "scroll", "areas"]
        | ["show", "scrollable", "areas"] => ScrollRegions,
        ["покажи", "номера"] | ["show", "numbers"] => Numbers,
        ["нажми" | "кликни", "номер", n] | ["click", "number", n] => {
            Number(numeric(n, 99)?)
        }
        ["покажи", "кнопку", _, ..] | ["show", "button", _, ..] if text.chars().count() <= 96 => {
            Arrow
        }
        ["убери" | "скрой", "сетку" | "номера" | "указатель" | "подсказки"]
        | ["убери" | "скрой", "области", "прокрутки"]
        | ["hide", "scroll", "areas"]
        | ["hide", "grid" | "numbers" | "pointer"] => Hide,
        _ => return None,
    })
}

#[derive(Debug, Clone)]
pub struct Request {
    pub intent: Intent,
    pub revision: u64,
    pub label: Option<String>,
}

impl Request {
    pub(crate) fn new(shown: &str, intent: Intent, revision: u64) -> Self {
        let label = (intent == Intent::Arrow)
            .then(|| {
                let words = crate::quick::trimmed(shown, &[]);
                let pos = words.iter().position(|v| v == "кнопку" || v == "button")?;
                Some(words[pos + 1..].join(" "))
            })
            .flatten();
        Self {
            intent,
            revision,
            label,
        }
    }
}

#[derive(Debug, Copy, Clone, Serialize, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Area {
    pub fn valid(&self) -> bool {
        self.w > 0
            && self.h > 0
            && self.x.checked_add(self.w).is_some()
            && self.y.checked_add(self.h).is_some()
    }
    pub fn center(self) -> (i32, i32) {
        (
            self.x.saturating_add(self.w / 2),
            self.y.saturating_add(self.h / 2),
        )
    }
    pub fn contains(self, (x, y): (i32, i32)) -> bool {
        self.valid() && x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    /// Physical position of a visible point sent as fractions of this window.
    /// Reject out-of-bounds input, never project a hidden element elsewhere.
    pub fn local_point(self, [x, y]: [f64; 2]) -> Option<(i32, i32)> {
        if !self.valid() || !(0.0..1.0).contains(&x) || !(0.0..1.0).contains(&y) {
            return None;
        }
        let point = (
            self.x + (x * f64::from(self.w)) as i32,
            self.y + (y * f64::from(self.h)) as i32,
        );
        self.contains(point).then_some(point)
    }

    /// Drawing only. Fractions can be negative or greater than 1 when a
    /// control is on another screen. Never use these values to click.
    pub fn relative(self, (x, y): (i32, i32)) -> Option<[f64; 2]> {
        self.valid().then(|| {
            [
                (f64::from(x) - f64::from(self.x)) / f64::from(self.w),
                (f64::from(y) - f64::from(self.y)) / f64::from(self.h),
            ]
        })
    }

    pub fn zoom(mut self, path: &[u8]) -> Option<Self> {
        if !self.valid() || path.len() > 8 {
            return None;
        }
        for &n in path {
            if !(1..=9).contains(&n) || self.w < 3 || self.h < 3 {
                return None;
            }
            fn third(start: i32, size: i32, index: u8) -> (i32, i32) {
                let edge = |i: u8| (i64::from(size) * i64::from(i) / 3) as i32;
                (start + edge(index), edge(index + 1) - edge(index))
            }
            (self.x, self.w) = third(self.x, self.w, (n - 1) % 3);
            (self.y, self.h) = third(self.y, self.h, (n - 1) / 3);
        }
        Some(self)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Display {
    pub id: u8,
    #[serde(flatten)]
    pub bounds: Area,
    pub scale: f64,
    pub generation: u64,
}
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Fragment,
    Fields,
    Grid,
    Point,
    Numbers,
    Scroll,
    Arrow,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Point {
    pub x: i32,
    pub y: i32,
}
#[derive(Debug, Clone, Copy, Serialize)]
pub struct Tag {
    pub n: u8,
    #[serde(flatten)]
    pub area: Area,
}
#[derive(Debug, Clone, Serialize)]
pub struct Frame {
    pub display: Display,
    pub generation: u64,
    pub mode: Mode,
    pub path: Vec<u8>,
    pub point: Option<Point>,
    pub tags: Vec<Tag>,
}

/// Temporary UIA identity. Never serialized or emitted, no field contents.
#[derive(Clone)]
pub struct Mark {
    pub n: u32,
    pub name: String,
    pub role: String,
    pub area: Area,
}

#[derive(Clone)]
pub struct Guide {
    pub frame: Frame,
    pub layout: Vec<(WindowId, Area)>,
    pub source: Option<WindowSource>,
    pub marks: Vec<Mark>,
    pub regions: Vec<scroll::RegionInfo>,
}

impl Guide {
    pub fn grid(id: u8, bounds: Area, scale: f64, layout: Vec<(WindowId, Area)>) -> Self {
        let display = Display {
            id,
            bounds,
            scale,
            generation: 0,
        };
        Self {
            frame: Frame {
                display,
                generation: 0,
                mode: Mode::Grid,
                path: vec![],
                point: None,
                tags: vec![],
            },
            layout,
            source: None,
            marks: vec![],
            regions: vec![],
        }
    }
}

#[derive(Default)]
struct Slot {
    shown: u64,
    revision: u64,
    visible: Option<(Arc<Guide>, CancellationToken, Instant)>,
}

#[derive(Default, Clone)]
pub struct GuideBook {
    slot: Arc<Mutex<Slot>>,
    changed: Arc<Notify>,
}

impl GuideBook {
    pub async fn changed(&self) {
        self.changed.notified().await
    }
    pub fn revision(&self) -> u64 {
        self.slot.lock().revision
    }
    pub fn current(&self) -> Option<Arc<Guide>> {
        let mut slot = self.slot.lock();
        let (guide, stop, when) = slot.visible.as_ref()?;
        if !stop.is_cancelled() && when.elapsed() < Duration::from_secs(90) {
            return Some(guide.clone());
        }
        slot.visible = None;
        slot.revision += 1;
        self.changed.notify_one();
        None
    }
    pub fn publish(
        &self,
        previous: u64,
        mut guide: Guide,
        until: CancellationToken,
    ) -> Option<u64> {
        let mut slot = self.slot.lock();
        if until.is_cancelled() || previous != slot.revision {
            return None;
        }
        slot.revision += 1;
        guide.frame.generation = slot.revision;
        guide.frame.display.generation = slot.revision;
        slot.visible = Some((Arc::new(guide), until, Instant::now()));
        self.changed.notify_one();
        Some(slot.revision)
    }
    /// The native overlay acknowledges the revision after its first paint.
    /// If a webview fails to open there must be no invisible input targets.
    pub fn painted(&self, generation: u64) -> bool {
        let mut slot = self.slot.lock();
        if slot.revision != generation || slot.visible.is_none() {
            return false;
        }
        slot.shown = generation;
        true
    }
    pub fn presented(&self, generation: u64) -> bool {
        let slot = self.slot.lock();
        slot.revision == generation && slot.shown == generation && slot.visible.is_some()
    }
    pub fn dismiss(&self, generation: u64) -> bool {
        let mut slot = self.slot.lock();
        if slot.revision != generation || slot.visible.take().is_none() {
            return false;
        }
        slot.revision += 1;
        self.changed.notify_one();
        true
    }
    pub(crate) fn stop(&self) {
        let mut slot = self.slot.lock();
        slot.revision += 1;
        slot.visible = None;
        self.changed.notify_one();
    }
}
