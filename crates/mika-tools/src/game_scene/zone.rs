//! The player picks a small area and may name a familiar label in advance.
//! A mark contains no recognised strings. Never quote neighbouring UI text.
use super::{glints, label, Cue, Fault, Picture, Result};
use crate::sys::{OcrWord, Rect};
use serde::{Deserialize, Serialize};

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Zone {
    Objective,
    Journal,
    Map,
}
impl Zone {
    fn heading(self, word: &str) -> bool {
        match self {
            Self::Objective => matches!(word, "цель" | "задача" | "objective" | "goal"),
            Self::Journal => matches!(word, "журнал" | "дневник" | "journal" | "log"),
            Self::Map => matches!(word, "карта" | "map"),
        }
    }
    fn cue(self) -> Cue {
        match self {
            Self::Objective => Cue::Objective,
            Self::Journal => Cue::Journal,
            Self::Map => Cue::Map,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Probe {
    pub zone: Zone,
    pub label: String,
    /// All four numbers are percentages of the chosen window.
    pub x: u8,
    pub y: u8,
    pub w: u8,
    pub h: u8,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub(super) struct Mark {
    pub cue: Cue,
    /// A relative position inside the selected area, never an input point.
    pub x: u8,
    pub y: u8,
}
impl Mark {
    pub fn matches(self, other: Self) -> bool {
        self.cue == other.cue && self.x.abs_diff(other.x) <= 2 && self.y.abs_diff(other.y) <= 2
    }
}

fn folded(s: &str) -> String {
    s.to_lowercase().replace('ё', "е").replace('’', "'")
}

fn valid_label(label: &str) -> bool {
    label.is_empty()
        || (label == label.trim()
            && (3..=56).contains(&label.chars().count())
            && label.chars().filter(|c| c.is_alphabetic()).count() >= 2
            && label
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '\'' | '’'))
            && label.split(' ').count() <= 6
            && folded(label).split(' ').all(|word| {
                !matches!(
                    word,
                    "" | "глава" | "главы" | "chapter" | "spoiler" | "спойлер"
                )
            }))
}

impl Probe {
    pub(super) fn area(&self, surface: Rect) -> Result<Rect> {
        let (x, y, w, h) = (
            i32::from(self.x),
            i32::from(self.y),
            i32::from(self.w),
            i32::from(self.h),
        );
        if !(128..=8192).contains(&surface.w)
            || !(96..=8192).contains(&surface.h)
            || surface.w * surface.h > 36_000_000
            || !(10..=80).contains(&w)
            || !(5..=75).contains(&h)
            || x + w > 100
            || y + h > 100
            || w * h > 5000
            || !valid_label(&self.label)
        {
            return Err(Fault::Invalid);
        }
        let part = Rect {
            x: x * surface.w / 100,
            y: y * surface.h / 100,
            w: w * surface.w / 100,
            h: h * surface.h / 100,
        };
        if part.w < 32 || part.h < 16 || part.w.max(part.h) > 4096 || part.w * part.h > 8_000_000 {
            return Err(Fault::Invalid);
        }
        Ok(part)
    }

    pub(super) fn recognize(&self, picture: &Picture, words: &[OcrWord]) -> Option<Mark> {
        if words.is_empty() {
            return if self.label.is_empty() {
                glints(picture)
            } else {
                None
            };
        }
        if words.len() > 8 || !words.iter().all(|word| credible(picture, word)) {
            return None;
        }
        let mut sorted: Vec<_> = words.iter().collect();
        sorted.sort_by(|a, b| a.line.cmp(&b.line).then_with(|| a.x.total_cmp(&b.x)));
        let mut body = &sorted[..];
        // Permit one matching heading followed by exactly one line. Any
        // additional line, including a different objective or chapter, vetoes it.
        if let [first, next, rest @ ..] = body {
            let title = folded(&first.text);
            let named = self.zone.heading(title.trim_end_matches(':'));
            if first.line != next.line {
                if !named || first.y + first.h > next.y + 1.0 {
                    return None;
                }
                body = &body[1..];
            } else if named
                && title.ends_with(':')
                && adjacent(first, next)
                && !rest.iter().any(|w| w.line != next.line)
            {
                body = &body[1..];
            }
        }
        if !body.windows(2).all(|pair| adjacent(pair[0], pair[1])) {
            return None;
        }
        let line = body
            .iter()
            .map(|w| w.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        let cue = if self.label.is_empty() {
            label(&line)?
        } else {
            (folded(&line) == folded(&self.label)).then(|| self.zone.cue())?
        };
        let first = *body.first()?;
        let last = *body.last()?;
        let percent = |v: f32, n: u32| (100.0 * v / n as f32).round().clamp(0., 100.) as u8;
        Some(Mark {
            cue,
            x: percent((first.x + last.x + last.w) / 2., picture.width),
            y: percent(first.y + first.h / 2., picture.height),
        })
    }
}

fn adjacent(a: &OcrWord, b: &OcrWord) -> bool {
    let gap = b.x - a.x - a.w;
    a.line == b.line
        && gap >= -1.0
        && gap <= 3. * a.h.max(b.h)
        && ((a.y + a.h / 2.) - (b.y + b.h / 2.)).abs() <= a.h.max(b.h) * 0.55
}

// Reject stale OCR, uniform frames and malformed or out-of-area boxes before
// trusting their text. Require contrasting strokes on several rows per word.
fn credible(picture: &Picture, word: &OcrWord) -> bool {
    let (x, y, w, h) = (word.x, word.y, word.w, word.h);
    if word.text.is_empty()
        || word.text.len() > 224
        || word.text.chars().any(|c| c.is_control())
        || ![x, y, w, h].iter().all(|n| n.is_finite())
        || x < 0.
        || y < 0.
        || w < 2.
        || h < 5.
        || x + w > picture.width as f32
        || y + h > picture.height as f32
    {
        return false;
    }
    let mut strokes = 0;
    for row in y as usize..(y + h).ceil() as usize {
        let start = (row * picture.width as usize + x as usize) * 3;
        let end = (row * picture.width as usize + (x + w).ceil() as usize) * 3;
        let Some(pixels) = picture.rgb.get(start..end) else {
            return false;
        };
        let (mut low, mut high) = (u16::MAX, 0);
        for px in pixels.as_chunks::<3>().0 {
            let luma = u16::from(px[0]) + 2 * u16::from(px[1]) + u16::from(px[2]);
            low = low.min(luma);
            high = high.max(luma);
        }
        strokes += usize::from(high.saturating_sub(low) >= 4 * 36);
    }
    strokes >= 2 && strokes * 3 >= h as usize
}
