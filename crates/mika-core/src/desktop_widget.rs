//! Desktop widgets receive a bounded projection of one source, never a tool,
//! raw job record, credential, or command. Geometry is in physical pixels
//! except for the user-selected width and height in device independent units.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const KEYS: [&str; 16] = [
    "today", "todos", "time", "notes", "weather", "rates", "player", "inbox", "load", "places",
    "quick", "region", "orders", "runs", "report", "game",
];

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Placement {
    pub key: String,
    pub size: String,
    pub width: u32,
    pub height: u32,
    pub x: i32,
    pub y: i32,
    pub top: bool,
    pub through: bool,
    pub pinned: bool,
    pub hidden: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Live,
    Empty,
    Unlinked,
    Offline,
    Masked,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    pub key: String,
    pub status: Status,
    pub headline: String,
    pub lines: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub progress: Option<u8>,
}
impl Frame {
    fn clear(&mut self, status: Status) {
        self.status = status;
        self.headline.clear();
        self.lines.clear();
        self.progress = None;
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    pub entry: Placement,
    pub projection: Frame,
}
impl Row {
    fn valid(&self) -> bool {
        let f = &self.projection;
        let e = &self.entry;
        KEYS.contains(&e.key.as_str())
            && f.key == e.key
            && matches!(e.size.as_str(), "S" | "M" | "L")
            && e.pinned
            && !e.hidden
            && e.x.unsigned_abs() <= 99999
            && e.y.unsigned_abs() <= 99999
            && (224..=960).contains(&e.width)
            && (144..=900).contains(&e.height)
            && f.progress.is_none_or(|n| n <= 100)
            && f.lines.len() <= 5
            && std::iter::once(&f.headline)
                .chain(f.lines.iter())
                .all(|s| s.chars().count() <= 160 && !s.chars().any(char::is_control))
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub scale: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl Screen {
    /// Initial logical window size, only used in absence of a saved location.
    pub fn home_size(self) -> (f64, f64) {
        let scale = if self.scale.is_finite() && self.scale > 0. {
            self.scale
        } else {
            1.
        };
        let span =
            |px: u32, min: f64, max: f64| (f64::from(px) / scale - 48.).floor().clamp(min, max);
        (span(self.width, 620., 1380.), span(self.height, 460., 866.))
    }
}

impl Placement {
    /// Select the display by intersection. No overlap defaults to the primary
    /// screen (first). Negative coordinates are legal. Respect its work area.
    pub fn fit(&self, screens: &[Screen]) -> Option<Position> {
        let mut best = None;
        let mut area = 0;
        for s in screens {
            if s.width == 0 || s.height == 0 || !s.scale.is_finite() || s.scale <= 0. {
                continue;
            }
            let width = ((self.width as f64 * s.scale).round() as u32)
                .max(1)
                .min(s.width);
            let height = ((self.height as f64 * s.scale).round() as u32)
                .max(1)
                .min(s.height);
            let overlap = |a: i32, w: u32, b: i32, z: u32| {
                let l = i64::from(a).max(i64::from(b));
                let r = (i64::from(a) + i64::from(w)).min(i64::from(b) + i64::from(z));
                (r - l).max(0) as u64
            };
            let score =
                overlap(self.x, width, s.x, s.width) * overlap(self.y, height, s.y, s.height);
            if best.is_some() && score <= area {
                continue;
            }
            area = score;
            let threshold = (14. * s.scale).round() as u32;
            let snap = |n: i32, l: i32, r: i32| {
                if n < l.saturating_add_unsigned(threshold) {
                    l
                } else if n > r.saturating_sub_unsigned(threshold) {
                    r
                } else {
                    n
                }
            };
            best = Some(Position {
                x: snap(self.x, s.x, s.x.saturating_add_unsigned(s.width - width)),
                y: snap(self.y, s.y, s.y.saturating_add_unsigned(s.height - height)),
                width,
                height,
            });
        }
        best
    }
}

#[derive(Default)]
pub struct Board {
    revision: (u64, u64),
    seen_at: u64,
    rows: BTreeMap<String, Row>,
}

impl Board {
    pub fn replace(&mut self, epoch: u64, seq: u64, rows: Vec<Row>, now: u64, quiet: bool) -> bool {
        if epoch == 0 || seq == 0 || (epoch, seq) <= self.revision || rows.len() > KEYS.len() {
            return false;
        }
        let mut accepted = BTreeMap::new();
        for mut row in rows {
            if !row.valid() {
                return false;
            }
            let status = row.projection.status;
            if quiet || status != Status::Live {
                row.projection
                    .clear(if quiet { Status::Masked } else { status });
            }
            if accepted.insert(row.entry.key.clone(), row).is_some() {
                return false;
            }
        }
        self.rows = accepted;
        self.seen_at = now;
        self.revision = (epoch, seq);
        true
    }
    pub fn read(&self, key: &str, now: u64, quiet: bool) -> Option<Frame> {
        let mut view = self.rows.get(key)?.projection.clone();
        if quiet {
            view.clear(Status::Masked);
        } else if now.saturating_sub(self.seen_at) > 7500 {
            view.clear(Status::Offline);
        }
        Some(view)
    }
    pub fn mask(&mut self) {
        for row in self.rows.values_mut() {
            row.projection.clear(Status::Masked);
        }
    }
    pub fn placements(&self) -> Vec<Placement> {
        self.rows.values().map(|row| row.entry.clone()).collect()
    }
    pub fn location(&self, key: &str) -> Option<&Placement> {
        self.rows.get(key).map(|row| &row.entry)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_widget_start_size_prefers_home_without_covering_the_taskbar() {
        let s = Screen {
            x: -1280,
            y: 0,
            width: 1280,
            height: 680,
            scale: 1.25,
        };
        assert_eq!(s.home_size(), (976., 496.));
        assert_eq!(
            Screen {
                width: 3840,
                height: 2040,
                scale: 1.5,
                ..s
            }
            .home_size(),
            (1380., 866.)
        );
        assert_eq!(
            Screen {
                width: 800,
                height: 600,
                scale: 1.5,
                ..s
            }
            .home_size(),
            (620., 460.)
        );
    }
    fn sample() -> Row {
        serde_json::from_value(serde_json::json!({
            "entry":{"key":"inbox","pinned":true,"hidden":false,"size":"M","through":false,
                "top":true,"x":-1587,"y":-113,"width":360,"height":202},
            "projection":{"key":"inbox","status":"live","headline":"PRIVATE","lines":["SECRET"]}
        }))
        .unwrap()
    }
    #[test]
    fn desktop_widget_on_removed_monitor_snaps_without_crossing_the_taskbar() {
        let before = Screen {
            x: -1600,
            y: -120,
            width: 1600,
            height: 820,
            scale: 1.5,
        };
        let primary = Screen {
            x: 0,
            y: 0,
            width: 1024,
            height: 728,
            scale: 1.,
        };
        let p = sample().entry;
        assert_eq!(
            p.fit(&[primary, before]),
            Some(Position {
                x: -1600,
                y: -120,
                width: 540,
                height: 303
            })
        );
        assert_eq!(
            p.fit(&[primary]),
            Some(Position {
                x: 0,
                y: 0,
                width: 360,
                height: 202
            })
        );
        assert_eq!(
            Placement {
                x: 900,
                y: 650,
                ..p.clone()
            }
            .fit(&[primary]),
            Some(Position {
                x: 664,
                y: 526,
                width: 360,
                height: 202
            })
        );
        assert_eq!(p.fit(&[]), None);
        assert_eq!(
            p.fit(&[Screen {
                x: 2,
                y: 3,
                width: 224,
                height: 144,
                scale: 2.
            }]),
            Some(Position {
                x: 2,
                y: 3,
                width: 224,
                height: 144
            })
        );
    }
    #[test]
    fn desktop_widget_stale_call_and_hidden_never_expose_the_payload() {
        let mut b = Board::default();
        assert!(b.replace(1, 1, vec![sample()], 100, false));
        let tile = b.read("inbox", 101, false).unwrap();
        assert_eq!(tile.headline, "PRIVATE");
        assert!(b.read("jobs", 101, false).is_none());
        assert!(b.read("../inbox", 101, false).is_none());
        assert!(!b.replace(1, 1, vec![], 200, false));
        assert!(!b.replace(0, 3, vec![], 201, false));
        let offline = b.read("inbox", 9000, false).unwrap();
        assert_eq!(offline.status, Status::Offline);
        assert!(offline.headline.is_empty() && offline.lines.is_empty());
        assert!(b.replace(1, 2, vec![sample()], 10000, false));
        let quiet = b.read("inbox", 10050, true).unwrap();
        assert_eq!(quiet.status, Status::Masked);
        assert!(!serde_json::to_string(&quiet).unwrap().contains("PRIVATE"));
        assert!(b.replace(2, 1, vec![sample()], 12000, true));
        assert_eq!(
            b.read("inbox", 12001, false).unwrap().status,
            Status::Masked
        );
        assert!(!b.replace(1, 6, vec![sample()], 12100, false));
        assert!(b.replace(2, 2, vec![], 12200, false));
        assert!(b.read("inbox", 12201, false).is_none());
    }

    #[test]
    fn desktop_widget_rejects_invalid_or_duplicate_sources_and_no_hidden_state_enters_cache() {
        let mut b = Board::default();
        assert!(!b.replace(1, 1, vec![sample(), sample()], 10, false));
        for bad in 0..7 {
            let mut s = sample();
            match bad {
                0 => s.entry.key = "unknown".into(),
                1 => s.entry.hidden = true,
                2 => s.entry.width = 99999,
                3 => s.projection.key = "todos".into(),
                4 => s.projection.progress = Some(105),
                5 => s.projection.headline = "w".repeat(161),
                _ => s.entry.pinned = false,
            }
            assert!(!b.replace(1, 2, vec![s], 10, false));
        }
        let mut s = sample();
        s.projection.status = Status::Masked;
        assert!(b.replace(1, 2, vec![s], 11, false));
        let frame = b.read("inbox", 12, false).unwrap();
        assert!(frame.headline.is_empty() && frame.lines.is_empty());
    }
}
