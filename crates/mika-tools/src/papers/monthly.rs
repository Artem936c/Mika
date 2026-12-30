use super::*;
use mika_core::flow::{Library, MonthlyRun};

impl Desk {
    /// A saved recipe never supplies a selected path. Recheck its version on
    /// both sides of the native picker and before exposing any readback.
    pub fn start_monthly(
        order: OrderContext,
        stop: CancellationToken,
        book: &Library<'_>,
        run: &MonthlyRun,
        pick: impl FnOnce() -> Result<Vec<PathBuf>>,
    ) -> Result<Self> {
        let current = || {
            if !order.is_live() || stop.is_cancelled() {
                Err(Error::Stopped)
            } else if !run.current(book) {
                Err(Error::Stale)
            } else {
                Ok(())
            }
        };
        current()?;
        let paths = pick()?;
        current()?;
        if paths.is_empty() {
            return Err(Error::Cancelled);
        }
        if !(3..=12).contains(&paths.len())
            || paths.iter().any(|path| {
                path.extension()
                    .is_none_or(|v| !v.eq_ignore_ascii_case("xlsx"))
            })
        {
            return Err(Error::Selection);
        }
        let desk = Self::start(order.clone(), paths, stop.clone())?;
        current()?;
        Ok(desk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{papers::tests::order, workbook::tests::sample};
    use mika_core::{flow::FlowV1, storage::Db};
    use std::{cell::Cell, fs};

    fn recipe() -> FlowV1 {
        serde_json::from_value(serde_json::json!({
            "v":1,"name":"Report","phrase":"","first":"s1","no_search":true,
            "params":[
                {"id":"p1","name":"Month","kind":"month","preset":"3"},
                {"id":"p2","name":"Files","kind":"files","preset":null},
                {"id":"p3","name":"Folder","kind":"folder","preset":null}
            ],
            "nodes":[
                {"id":"s1","label":"","op":{"kind":"check","input":"p2","test":"available"},"next":"s2","fallback":"s5"},
                {"id":"s2","label":"","op":{"kind":"do","job":"report","args":["p2","p1"]},"next":"s3","fallback":"stop"},
                {"id":"s3","label":"","op":{"kind":"do","job":"save","args":["p3"]},"next":"s4","fallback":"stop"},
                {"id":"s4","label":"","op":{"kind":"do","job":"present","args":[]},"next":"end","fallback":"stop"},
                {"id":"s5","label":"","op":{"kind":"ask","input":"p2"},"next":"s2","fallback":"stop"}
            ]
        })).unwrap()
    }

    #[test]
    fn import_is_a_checked_copy_without_reused_permissions_for_a_restarted_monthly_command() {
        let db = Db::open_in_memory().unwrap();
        let library = Library::new(&db);
        let v = library.save(None, &recipe()).unwrap();
        let run = MonthlyRun::prepare(&library, v, "2026-03").unwrap();
        let previous = tempfile::tempdir().unwrap();
        let next = tempfile::tempdir().unwrap();
        let count = Cell::new(0);
        let start = |files| {
            Desk::start_monthly(order(), CancellationToken::new(), &library, &run, || {
                count.set(count.get() + 1);
                Ok(files)
            })
        };
        let mut prior = start(sample(previous.path(), false)).unwrap();
        let id = prior.id();
        assert_eq!(
            prior
                .assess(0, &run.period)
                .unwrap()
                .totals
                .unwrap()
                .kopecks,
            29_740_000
        );
        let draft = prior.stage_bundle(vec![]).unwrap();
        let receipt = prior
            .commit_bundle(draft.ticket, previous.path(), false)
            .unwrap();
        let old_pdf = previous.path().join(receipt.folder).join("Отчёт.pdf");
        let saved = fs::read(&old_pdf).unwrap();
        prior.close();
        assert!(matches!(start(vec![]), Err(Error::Cancelled)));
        let mut active = start(sample(next.path(), true)).unwrap();
        assert_eq!(count.get(), 3);
        assert_ne!(id, active.id());
        assert!(!active.published());
        assert!(active.state().unwrap().review.is_none());
        assert!(active.cell(2, "B4").is_err());
        assert!(prior.cell(2, "B4").is_err());
        assert!(active.bundle_ready(draft.ticket).is_err());
        let result = active.assess(0, &run.period).unwrap();
        assert!(result.totals.is_none());
        assert_eq!(result.issues[0].at, "Данные!B4");
        assert!(active.stage_bundle(vec![]).is_err());
        assert_eq!(fs::read(old_pdf).unwrap(), saved);
        let stale = Desk::start_monthly(order(), CancellationToken::new(), &library, &run, || {
            library.save(Some(v), &recipe()).unwrap();
            Ok(vec![next.path().join("source.xlsx")])
        });
        assert!(matches!(stale, Err(Error::Stale)));
        assert!(matches!(start(vec![]), Err(Error::Stale)));
        assert_eq!(count.get(), 3);
    }

    #[test]
    fn replacing_a_stale_template_rechecks_and_preserves_the_selected_regions() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let original = sample(first.path(), false);
        let template = sample(second.path(), false);
        let mut desk = Desk::open(order(), original.clone()).unwrap();
        let first_review = desk.assess(0, "2026-03").unwrap();
        let id = desk.id();
        let draft = desk.stage_bundle(vec![]).unwrap();
        fs::write(&original[0], b"stale").unwrap();
        let changed = desk.refresh().unwrap().review.unwrap();
        assert!(changed.totals.is_none());
        assert_eq!(changed.issues.len(), 1);
        assert_eq!(changed.issues[0].file, 0);
        assert_eq!(changed.issues[0].reason, Mismatch::Revision);
        assert!(desk.replace(0, template[1].clone()).is_err());
        assert_eq!(desk.id(), id);
        let again = desk.replace(0, template[0].clone()).unwrap();
        assert_ne!(again.id, id);
        assert_eq!(again.review.unwrap(), first_review);
        assert!(desk.bundle_ready(draft.ticket).is_err());
        assert_eq!(desk.cell(2, "C4").unwrap().text, "96200");
        assert_eq!(desk.attest_report(None), Ok(()));
    }
}
