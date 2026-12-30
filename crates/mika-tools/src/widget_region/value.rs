//! Only measurements cross the bridge. Provider names, labels, OCR output
//! and automation identifiers never become widget text, logs or commands.
use super::Rect;
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Waiting,
    Running,
    Paused,
    Error,
    Finished,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case", tag = "kind", content = "amount")]
pub enum Reading {
    Percent(u8),
    Seconds(u32),
    Number(u32),
    Status(Stage),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Unit {
    Percent,
    Seconds,
    Minutes,
    Clock,
    Number,
    Status,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Bar,
    Label,
    Crop,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Key {
    role: Role,
    label: String,
    automation_id: String,
    pub(super) unit: Unit,
}

#[derive(Clone)]
pub struct Indicator {
    pub(super) key: Key,
    pub(super) bounds: Rect,
    pub(super) value: Reading,
}

impl Indicator {
    fn make(
        label: &str,
        automation_id: &str,
        bounds: Rect,
        role: Role,
        unit: Unit,
        value: Reading,
    ) -> Option<Self> {
        let label = label.trim().trim_end_matches(':').trim_end();
        if label.chars().count() > 80
            || !label.chars().any(char::is_alphabetic)
            || label.chars().any(char::is_control)
            || automation_id.len() > 256
            || bounds.w <= 0
            || bounds.h <= 0
        {
            return None;
        }
        Some(Self {
            key: Key {
                role,
                label: label.to_lowercase(),
                automation_id: automation_id.into(),
                unit,
            },
            bounds,
            value,
        })
    }

    pub fn progress(
        label: &str,
        id: &str,
        bounds: Rect,
        (low, high, now): (f64, f64, f64),
    ) -> Option<Self> {
        let range = high - low;
        if !range.is_finite() || range <= 0. || !(low..=high).contains(&now) {
            return None;
        }
        let value = if now == high {
            100
        } else {
            (((now - low) / range * 100.).floor() as u8).min(99)
        };
        Self::make(
            label,
            id,
            bounds,
            Role::Bar,
            Unit::Percent,
            Reading::Percent(value),
        )
    }

    pub fn text(line: &str, id: &str, bounds: Rect) -> Option<Self> {
        Self::parse(line, id, bounds, Role::Label)
    }
    pub(super) fn crop(line: &str, bounds: Rect) -> Option<Self> {
        Self::parse(line, "", bounds, Role::Crop)
    }

    fn parse(input: &str, id: &str, bounds: Rect, role: Role) -> Option<Self> {
        let line = input.trim();
        if line.len() > 320 || line.chars().any(char::is_control) {
            return None;
        }
        let (label, raw) = line.split_once(':').or_else(|| {
            let start = line.find(|c: char| c.is_ascii_digit() || c == '№' || c == '#')?;
            let (a, b) = line.split_at(start);
            a.ends_with(char::is_whitespace).then_some((a, b))
        })?;
        if label.contains('%') {
            return None;
        }
        let s = raw.trim().to_lowercase();
        let (unit, value) = measurement(&s)?;
        Self::make(label, id, bounds, role, unit, value)
    }
}

fn number(s: &str) -> Option<u32> {
    let n = s.trim();
    if n.len() > 9 || !n.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    n.parse().ok()
}
fn measurement(s: &str) -> Option<(Unit, Reading)> {
    if let Some(p) = s.strip_suffix('%') {
        let n = number(p)?;
        return (n <= 100).then_some((Unit::Percent, Reading::Percent(n as u8)));
    }
    if let Some(p) = s.strip_prefix(['№', '#']) {
        return Some((Unit::Number, Reading::Number(number(p)?)));
    }
    if s.contains(':') {
        let digits = s.split(':').map(number).collect::<Option<Vec<_>>>()?;
        let (h, m, s) = match &digits[..] {
            [m, s] => (0, *m, *s),
            [h, m, s] => (*h, *m, *s),
            _ => return None,
        };
        if h > 999 || m > 59 || s > 59 {
            return None;
        }
        return Some((Unit::Clock, Reading::Seconds(h * 3600 + m * 60 + s)));
    }
    let status = match s {
        "в очереди" | "ожидание" | "waiting" | "queued" => Stage::Waiting,
        "в работе" | "экспорт" | "обработка" | "running" | "exporting" | "encoding" => {
            Stage::Running
        }
        "приостановлено" | "пауза" | "paused" => Stage::Paused,
        "ошибка" | "сбой" | "error" | "failed" => Stage::Error,
        "готово" | "завершено" | "done" | "finished" | "complete" => Stage::Finished,
        _ => {
            for suffix in ["сек", "с", "sec", "s", "мин", "min"] {
                if let Some(left) = s.strip_suffix(suffix) {
                    let n = number(left)?;
                    return Some(if suffix == "мин" || suffix == "min" {
                        (Unit::Minutes, Reading::Seconds(n.checked_mul(60)?))
                    } else {
                        (Unit::Seconds, Reading::Seconds(n))
                    });
                }
            }
            return None;
        }
    };
    Some((Unit::Status, Reading::Status(status)))
}
