//! A replacement is for one specific review, never the most recent answer
//! in general. Its handle is meaningful only within the owning selection.
use mika_core::flow::Version;

use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Default)]
pub(super) struct Review(Option<Answer>);

pub(super) struct Answer {
    handle: String,
    pub text: String,
    pub version: Option<Version>,
}

impl Review {
    pub(super) fn prepare(&mut self, text: &str, version: Option<Version>) -> String {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        // This is a correlation id. The native range, window, permissions and
        // live version are rechecked separately before input is permitted.
        let handle = NEXT.fetch_add(1, Ordering::Relaxed).to_string();
        self.0 = Some(Answer {
            handle: handle.clone(),
            text: text.to_owned(),
            version,
        });
        handle
    }
    pub(super) fn clear(&mut self) {
        self.0 = None;
    }
    pub(super) fn take(&mut self, handle: &str) -> Option<Answer> {
        self.0.take_if(|value| value.handle == handle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_late_paste_button_cannot_consume_a_different_answer() {
        let mut review = Review::default();
        let old = review.prepare("старый вариант", None);
        let version = Version { id: 7, revision: 4 };
        let new = review.prepare("проверенный вариант", Some(version));
        assert_ne!(old, new);
        assert!(review.take(&old).is_none());
        assert!(review.take("").is_none());
        let result = review.take(&new).unwrap();
        assert_eq!(result.text, "проверенный вариант");
        assert_eq!(result.version, Some(version));
        assert!(review.take(&new).is_none());
    }

    #[test]
    fn starting_over_invalidates_even_an_identical_answer() {
        let mut review = Review::default();
        let old = review.prepare("ответ", None);
        review.clear();
        assert!(review.take(&old).is_none());
        let new = review.prepare("ответ", None);
        assert_ne!(old, new);
        assert!(review.take(&old).is_none());
        assert!(review.take(&new).is_some());
    }
}
