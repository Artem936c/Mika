//! Banded insert/delete distance. In addition to the cheapest cost, every
//! cell carries the agreement of *all* cheapest paths about the target.
//! Equal copies can otherwise turn an edit inside the selection into an
//! apparently safe change next to the other occurrence.
use super::Conflict;
use std::ops::Range;
const MAX_CELLS: usize = 12_000_000;
const MAX_SHIFT: usize = 4096;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mark {
    Pending,
    At(usize),
    Touched,
    Multiple,
}
#[derive(Clone, Copy)]
struct Cell {
    cost: usize,
    mark: Mark,
}
const FAR: Cell = Cell {
    cost: usize::MAX / 2,
    mark: Mark::Pending,
};
impl Cell {
    fn edit(self, touches: bool) -> Self {
        Self {
            cost: self.cost + 1,
            mark: if touches { Mark::Touched } else { self.mark },
        }
    }
    fn best(self, other: Self) -> Self {
        if self.cost < other.cost {
            return self;
        }
        if self.cost > other.cost {
            return other;
        }
        if self.mark == other.mark {
            return self;
        }
        Self {
            cost: self.cost,
            mark: Mark::Multiple,
        }
    }
}

fn band(a: &[char], b: &[char], target: &Range<usize>, width: usize) -> Option<Mark> {
    let mut above = vec![FAR; b.len() + 1];
    let mut next = above.clone();
    for (j, cell) in above.iter_mut().enumerate().take(width + 1) {
        *cell = Cell {
            cost: j,
            mark: Mark::Pending,
        };
    }
    for (item, &ch) in a.iter().enumerate() {
        let i = item + 1;
        let left = i.saturating_sub(width);
        let right = (i + width).min(b.len());
        if left > 0 {
            next[left - 1] = FAR
        }
        if right < b.len() {
            next[right + 1] = FAR
        }
        let deleting = target.contains(&item);
        let inserting = i > target.start && i < target.end;
        let mut reachable = false;
        for j in left..=right {
            let mut best = above[j].edit(deleting);
            if j > 0 {
                best = best.best(next[j - 1].edit(inserting));
                if ch == b[j - 1] {
                    let mut aligned = above[j - 1];
                    if item == target.start {
                        aligned.mark = Mark::At(j - 1)
                    }
                    best = best.best(aligned);
                }
            }
            if best.cost <= width {
                reachable = true;
                next[j] = best
            } else {
                next[j] = FAR
            }
        }
        if !reachable {
            return None;
        }
        std::mem::swap(&mut above, &mut next)
    }
    let result = above[b.len()];
    (result.cost <= width).then_some(result.mark)
}

pub(super) fn map(before: &str, after: &str, target: Range<usize>) -> Result<usize, Conflict> {
    let a: Vec<_> = before.chars().collect();
    let b: Vec<_> = after.chars().collect();
    // A path that costs at most d never leaves the band of radius d.
    // Increase the band only within a deterministic work budget.
    let mut remaining = MAX_CELLS;
    let mut width = a.len().abs_diff(b.len()).max(8);
    while width <= MAX_SHIFT {
        let columns = (width * 2 + 1).min(b.len() + 1);
        remaining = remaining
            .checked_sub((a.len() + 1) * columns)
            .ok_or(Conflict::TooLarge)?;
        match band(&a, &b, &target, width) {
            Some(Mark::At(pos)) => return Ok(pos),
            Some(Mark::Touched) => return Err(Conflict::Overlap),
            Some(Mark::Multiple) => return Err(Conflict::Ambiguous),
            Some(Mark::Pending) => return Err(Conflict::InvalidRange),
            None => width *= 2,
        }
    }
    Err(Conflict::TooLarge)
}
