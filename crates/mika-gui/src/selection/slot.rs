//! One selected range in the current conversation. Reading an accessibility
//! provider can finish after the owner has changed the selection or stopped.
use std::sync::Arc;

pub(crate) struct Request(Arc<()>);
pub(crate) struct Slot<T> {
    pub(super) current: Option<T>,
    reading: Option<Arc<()>>,
}
impl<T> Default for Slot<T> {
    fn default() -> Self {
        Self {
            current: None,
            reading: None,
        }
    }
}
impl<T> Slot<T> {
    pub(super) fn begin(&mut self) -> (Request, Option<T>) {
        let old = self.clear();
        let reading = Arc::new(());
        self.reading = Some(reading.clone());
        (Request(reading), old)
    }
    pub(super) fn clear(&mut self) -> Option<T> {
        self.reading = None;
        self.current.take()
    }
    pub(super) fn finish(&mut self, request: &Request, value: T) -> bool {
        if self
            .reading
            .as_ref()
            .is_some_and(|r| Arc::ptr_eq(r, &request.0))
        {
            self.current = Some(value);
            self.reading = None;
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Preview(Arc<AtomicBool>);
    impl Drop for Preview {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    #[test]
    fn a_slow_read_cannot_publish_after_a_call_or_double_escape() {
        let mut slot = Slot::default();
        let (request, _) = slot.begin();
        assert!(slot.clear().is_none());
        assert!(!slot.finish(&request, "private"));
        assert!(slot.current.is_none());
        let (next, _) = slot.begin();
        assert!(slot.finish(&next, "new"));
        assert!(!slot.finish(&request, "old"));
        assert_eq!(slot.current, Some("new"));
    }
    #[test]
    fn a_new_shortcut_invalidates_the_old_preview_before_reading_and_wins_out_of_order() {
        let mut slot = Slot::default();
        let cancelled = Arc::new(AtomicBool::new(false));
        let (first, _) = slot.begin();
        assert!(slot.finish(&first, Preview(cancelled.clone())));
        let (second, _) = slot.begin();
        assert!(cancelled.load(Ordering::Acquire));
        let (third, _) = slot.begin();
        assert!(!slot.finish(&second, Preview(cancelled.clone())));
        assert!(slot.finish(&third, Preview(cancelled.clone())));
        assert!(!slot.finish(&third, Preview(cancelled)));
    }
}
