//! A hint is a single enum, never a quote from OCR or a completion supplied
//! with a walkthrough. Future chapters and other slots are not read.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

#[derive(Clone, Debug, PartialEq, Eq)]
struct Evidence {
    key: PlaythroughKey,
    scene: SceneRef,
    cue: Cue,
    origin: Origin,
    source: u64,
}
impl Evidence {
    fn line(&self, depth: Depth) -> Hint {
        Hint {
            origin: self.origin,
            cue: self.cue,
            depth,
        }
    }
}
#[derive(Default)]
pub struct Guide {
    seen: Option<Evidence>,
    last: Option<Evidence>,
    offered: Option<(u64, Instant)>,
}
fn token() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Guide {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn clear(&mut self) {
        *self = Self::default()
    }
    pub fn observe(
        &mut self,
        k: &PlaythroughKey,
        s: &SceneRef,
        cue: Cue,
        origin: Origin,
    ) -> Result<()> {
        self.clear();
        if !k.valid()
            || !s.valid()
            || origin == Origin::Note
            || k.practice != (origin == Origin::Practice)
        {
            return Err(Fault::Invalid);
        }
        self.seen = Some(Evidence {
            key: k.clone(),
            scene: s.clone(),
            cue,
            origin,
            source: token(),
        });
        Ok(())
    }
    fn proof(&mut self, book: &Diary<'_>, k: &PlaythroughKey, s: &SceneRef) -> Result<Evidence> {
        let matches = |x: &Evidence| &x.key == k && &x.scene == s;
        if self.seen.as_ref().is_some_and(|x| !matches(x))
            || self.last.as_ref().is_some_and(|x| !matches(x))
        {
            self.clear()
        }
        if let Some(e) = &self.seen {
            return Ok(e.clone());
        }
        let n = book.recall_run(k, s)?.ok_or(Fault::Unknown)?;
        Ok(Evidence {
            key: k.clone(),
            scene: s.clone(),
            cue: n.notes.cue.ok_or(Fault::Unknown)?,
            origin: Origin::Note,
            source: n.stamp,
        })
    }
    pub fn hint(
        &mut self,
        book: &Diary<'_>,
        k: &PlaythroughKey,
        s: &SceneRef,
        depth: Depth,
    ) -> Result<Hint> {
        self.offered = None;
        let proof = self.proof(book, k, s)?;
        if depth == Depth::Nudge {
            let hint = proof.line(depth);
            self.last = Some(proof);
            return Ok(hint);
        }
        if self.last.as_ref() != Some(&proof) {
            return Err(Fault::First);
        }
        self.offered = Some((token(), Instant::now()));
        Err(Fault::Confirm)
    }
    pub fn offer(&self) -> Option<u64> {
        self.offered.map(|(n, _)| n)
    }
    pub fn confirm(
        &mut self,
        book: &Diary<'_>,
        k: &PlaythroughKey,
        s: &SceneRef,
        once: u64,
    ) -> Result<Hint> {
        let (id, at) = self.offered.take().ok_or(Fault::Stale)?;
        if once != id || at.elapsed() > Duration::from_secs(45) {
            return Err(Fault::Stale);
        }
        let proof = self.proof(book, k, s)?;
        if self.last.as_ref() != Some(&proof) {
            return Err(Fault::Stale);
        }
        Ok(proof.line(Depth::Next))
    }
}
