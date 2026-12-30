use super::*;
use crate::workbook::{values::money, BookReadback};
use mika_core::document_bundle::Readback;
use sha2::{Digest, Sha256};

fn amount(v: &str) -> Result<i64> {
    let plain = v
        .strip_suffix(" ₽")
        .ok_or(Error::Incomplete)?
        .replace([' ', '\u{a0}'], "")
        .replace('−', "-")
        .replace(',', ".");
    money(&plain).ok_or(Error::Incomplete)
}
fn table(rows: &[Vec<String>], n: usize) -> Result<(Vec<i64>, i64)> {
    if rows.len() != n + 2 {
        return Err(Error::Incomplete);
    }
    let mut values = rows[1..]
        .iter()
        .map(|r| amount(r.get(2).ok_or(Error::Incomplete)?))
        .collect::<Result<Vec<_>>>()?;
    let total = values.pop().ok_or(Error::Incomplete)?;
    Ok((values, total))
}

impl Staged {
    pub(super) fn read(&self, sources: &Sources, files: &Four) -> Result<(Claims, Vec<Readback>)> {
        let [book, word, ppt, pdf] = files;
        let receipt = self.report.verify_xlsx(sources, book)?;
        let n = self.sales.lines.len();
        let x = BookReadback::read(book)?;
        let detail = (3..3 + n)
            .map(|i| x.amount(&format!("C{i}")))
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let observed = word_document::verify_word(word, &Outline::sales(&self.sales)?)?;
        let slides = presentation::verify_slides(ppt, &self.sales)?;
        let exported = report_pdf::verify_export(pdf, &observed)?;
        if exported.pages != 1 || exported.rows != n + 2 {
            return Err(Error::Incomplete);
        }
        let (lines, word_total) = table(&observed.rows, n)?;
        let (regions, slide_total) = table(&slides.rows, n)?;
        if amount(&slides.cover)? != slide_total {
            return Err(Error::Cover);
        }
        // The PDF reader compared all printed text, in order, to the actual
        // verified Word slots, including every amount, date and source.
        let records = [
            (detail, receipt.kopecks),
            (lines.clone(), word_total),
            (regions, slide_total),
            (lines, word_total),
        ];
        let mut checks = Vec::new();
        for ((kind, bytes), (measurements, total)) in
            Format::ALL.into_iter().zip(files).zip(records)
        {
            let delta = measurements[0]
                .checked_sub(measurements[1])
                .ok_or(Error::Incomplete)?;
            if delta != receipt.delta {
                return Err(Error::Incomplete);
            }
            checks.push(Readback {
                kind,
                total,
                delta,
                measurements,
                digest: Sha256::digest(bytes).into(),
            })
        }
        let claims = Claims::review(sources.scope(), &receipt.sum, &receipt.difference, &checks)
            .map_err(|_| Error::Incomplete)?;
        Ok((claims, checks))
    }
    pub(super) fn check(
        &self,
        sources: &Sources,
        claims: &Claims,
        readers: &[Readback],
    ) -> Result<()> {
        let evidence = claims
            .check(sources.scope(), readers, |point, expected| {
                sources.reveal(point).is_ok_and(|v| {
                    v.locator == "Данные!C4" && !v.partial && money(&v.text) == Some(expected)
                })
            })
            .map_err(|_| Error::Changed)?;
        if evidence.kopecks != self.sales.total || evidence.delta != self.sales.delta {
            return Err(Error::Incomplete);
        }
        self.verify_inputs(sources)
    }
}
