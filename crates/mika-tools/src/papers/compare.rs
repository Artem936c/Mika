//! Compare only fixed, version-stamped slots. The UI can pick change IDs,
//! never a replacement string, path or output payload.
use super::*;
use crate::document_compare::{self, Kind, Pair, Review};
use std::sync::atomic::{AtomicU64, Ordering};

impl From<document_compare::Error> for Error {
    fn from(e: document_compare::Error) -> Self {
        Self::Compare(e)
    }
}
#[derive(Clone, Copy)]
pub(super) struct Binding {
    id: u64,
    files: [usize; 2],
    kind: Kind,
}
#[derive(Serialize)]
pub struct Comparison {
    pub review: u64,
    pub extension: &'static str,
    pub changes: Review,
}
#[derive(Serialize)]
pub struct ComparedCopy {
    pub ticket: u64,
    pub taken: Vec<usize>,
}

impl Desk {
    fn pair(&self, binding: Binding) -> Result<Pair> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        let [base, other] = binding.files;
        let limit = binding.kind.limit();
        let pair = Pair::read(
            &self.sources.bytes(base, limit)?,
            &self.sources.bytes(other, limit)?,
            binding.kind,
        )?;
        if !self.live() {
            return Err(Error::Stopped);
        }
        Ok(pair)
    }
    pub fn compare(&mut self, base: usize, other: usize) -> Result<Comparison> {
        self.forget_copy();
        let format = |slot| -> Result<Kind> {
            let ext = self
                .sources
                .path(slot)?
                .extension()
                .ok_or(Error::Selection)?;
            if ext.eq_ignore_ascii_case("docx") {
                Ok(Kind::Word)
            } else if ext.eq_ignore_ascii_case("txt") {
                Ok(Kind::Text)
            } else {
                Err(Error::Selection)
            }
        };
        let kind = format(base)?;
        if base == other || kind != format(other)? {
            return Err(Error::Selection);
        }
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let binding = Binding {
            id: NEXT.fetch_add(1, Ordering::Relaxed),
            files: [base, other],
            kind,
        };
        let pair = self.pair(binding)?;
        self.comparison = Some(binding);
        Ok(Comparison {
            review: binding.id,
            extension: kind.extension(),
            changes: pair.review().clone(),
        })
    }
    pub fn compare_copy(&mut self, review: u64, take: &[usize]) -> Result<ComparedCopy> {
        let binding = self
            .comparison
            .filter(|r| r.id == review)
            .ok_or(Error::Stale)?;
        self.pending = None;
        let bytes = self.pair(binding)?.copy(take)?;
        let ticket =
            self.prepare_inputs(binding.files.to_vec(), binding.kind.extension(), bytes)?;
        Ok(ComparedCopy {
            ticket,
            taken: take.to_vec(),
        })
    }
}

#[cfg(test)]
mod tests {
    use crate::papers::{tests::order, Desk, Error};
    use std::fs;

    #[test]
    fn picks_bind_both_versions_review_choices_and_the_single_save() {
        let temp = tempfile::tempdir().unwrap();
        let first = temp.path().join("mine.txt");
        let other = temp.path().join("other.txt");
        let output = temp.path().join("ready.txt");
        let mine = "2.1 Срок 5 рабочих дней\n3.2 Сумма 96 200 ₽\n";
        let next = "2.1 Срок 10 календарных дней\n3.2 Сумма 98 200 ₽\n";
        fs::write(&first, mine).unwrap();
        fs::write(&other, next).unwrap();
        let mut desk = Desk::open(order(), vec![first.clone(), other.clone()]).unwrap();
        assert!(desk.compare(0, 0).is_err());
        assert!(desk.compare(0, 2).is_err());
        let old = desk.compare(0, 1).unwrap();
        assert_eq!(old.changes.items.len(), 2);
        let review = desk.compare(0, 1).unwrap();
        assert!(matches!(
            desk.compare_copy(old.review, &[0]),
            Err(Error::Stale)
        ));
        assert!(desk.compare_copy(review.review, &[9]).is_err());
        let proof = desk.compare_copy(review.review, &[0]).unwrap();
        assert_eq!(proof.taken, [0]);
        assert!(matches!(
            desk.save_prepared(proof.ticket, &other),
            Err(Error::Destination)
        ));
        desk.save_prepared(proof.ticket, &output).unwrap();
        assert!(desk.copy_extension(proof.ticket).is_err());
        assert_eq!(fs::read_to_string(&first).unwrap(), mine);
        assert_eq!(fs::read_to_string(&other).unwrap(), next);
        assert_eq!(
            fs::read_to_string(&output).unwrap(),
            next.replace("98 200", "96 200")
        );
        let review = desk.compare(0, 1).unwrap();
        desk.forget_copy();
        assert!(desk.compare_copy(review.review, &[0]).is_err());
        let review = desk.compare(0, 1).unwrap();
        let proof = desk.compare_copy(review.review, &[0, 1]).unwrap();
        fs::write(&other, next.replace("10", "20")).unwrap();
        let changed = temp.path().join("changed.txt");
        assert!(matches!(
            desk.save_prepared(proof.ticket, &changed),
            Err(Error::Changed)
        ));
        assert!(!changed.exists());
        assert!(desk.compare(0, 1).is_err());
        desk.close();
        assert!(desk.compare(0, 1).is_err());
    }
}
