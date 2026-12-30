//! Pass-through physical Esc tracker. Does not inspect or retain other keys.
//! The interval is measured between two down edges with a real release.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyEdge {
    Press,
    Release,
    Injected,
}

pub const DEFAULT_INTERVAL_MS: u64 = 600;

#[derive(Debug)]
pub struct EscapeTracker {
    first: Option<u64>,
    held: bool,
    interval_ms: u64,
}

impl Default for EscapeTracker {
    fn default() -> Self {
        Self::new(DEFAULT_INTERVAL_MS)
    }
}

impl EscapeTracker {
    pub fn new(interval_ms: u64) -> Self {
        Self {
            first: None,
            held: false,
            interval_ms,
        }
    }

    /// The hook and the built-in diagnostic use the same source filter.
    /// No keyboard hook, shortcut or generated key is needed for a dry run.
    pub fn dispatch(
        &mut self,
        orders: &crate::work_order::WorkOrders,
        edge: KeyEdge,
        now_ms: u64,
    ) -> bool {
        if self.observe(edge, now_ms) {
            orders.escape_control();
            return true;
        }
        false
    }

    pub fn observe(&mut self, edge: KeyEdge, now_ms: u64) -> bool {
        match edge {
            KeyEdge::Injected => return false,
            KeyEdge::Release => {
                self.held = false;
                return false;
            }
            KeyEdge::Press if self.held => return false,
            KeyEdge::Press => self.held = true,
        }
        let hit = self
            .first
            .take()
            .and_then(|first| now_ms.checked_sub(first))
            .is_some_and(|delta| delta <= self.interval_ms);
        if !hit {
            self.first = Some(now_ms);
        }
        hit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use KeyEdge::*;

    #[test]
    fn double_escape_requires_release() {
        #[derive(serde::Deserialize)]
        struct Case {
            id: String,
            events: String,
            expected: i64,
        }
        let rows: Vec<Case> =
            serde_json::from_str(include_str!("../../../dev/fixtures/escape.json")).unwrap();
        assert_eq!(rows.len(), 48);
        for row in rows {
            let mut tracker = EscapeTracker::default();
            let mut hit = -1;
            for event in row.events.split_whitespace() {
                let (kind, t) = event.split_at(1);
                let edge = match kind {
                    "D" => Press,
                    "U" => Release,
                    "d" | "u" => Injected,
                    _ => panic!("{event}"),
                };
                let ms = t.parse::<u64>().unwrap();
                if tracker.observe(edge, ms) && hit < 0 {
                    hit = ms as i64;
                }
            }
            assert_eq!(hit, row.expected, "{}", row.id);
        }
    }

    #[test]
    fn each_press_counts_at_most_once() {
        let mut t = EscapeTracker::new(300);
        let mut hits = vec![];
        for ms in [0, 301, 601, 650, 652] {
            if t.observe(Press, ms) {
                hits.push(ms);
            }
            assert!(!t.observe(Release, ms + 1));
        }
        assert_eq!(hits, [601, 652]);
    }
}
