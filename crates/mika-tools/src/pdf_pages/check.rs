//! Independent readback. Check the reconstructed page tree and logical
//! fields, then check the actual appearance, resources and stream bytes.
use super::*;
use lopdf::{Dictionary, Object};

fn same_dictionary(a: &Dictionary, b: &Dictionary) -> bool {
    a.len() == b.len()
        && a.iter()
            .all(|(key, v)| b.get(key).is_ok_and(|u| same(v, u)))
}
fn same(a: &Object, b: &Object) -> bool {
    match (a, b) {
        (Object::Stream(s), Object::Stream(t)) => {
            s.content == t.content && same_dictionary(&s.dict, &t.dict)
        }
        (Object::Dictionary(d), Object::Dictionary(e)) => same_dictionary(d, e),
        (Object::Array(x), Object::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(u, v)| same(u, v))
        }
        (Object::String(x, _), Object::String(y, _)) => x == y,
        (Object::Real(x), Object::Integer(n)) | (Object::Integer(n), Object::Real(x)) => {
            *x == *n as f64
        }
        _ => a == b,
    }
}
pub(super) fn verify(job: &Job<'_>, built: &build::Built, bytes: &[u8]) -> Result<()> {
    let source = Source::open(0, bytes).map_err(|_| Error::PdfCheck)?;
    let doc = &source.pdf.doc;
    if source.pdf.ids != built.ids
        || source.pdf.ids.len() != job.pages.len()
        || source.fields != job.fields
        || doc.objects.len() != built.doc.objects.len()
        || !built
            .doc
            .objects
            .iter()
            .all(|(id, obj)| doc.objects.get(id).is_some_and(|found| same(obj, found)))
    {
        return Err(Error::PdfCheck);
    }
    if !pdf_forms::verify_appearances(&source.pdf, &source.fields) {
        return Err(Error::PdfCheck);
    }
    for (index, page) in job.pages.iter().enumerate() {
        if page.sheet != source.sheets[index] {
            return Err(Error::PdfCheck);
        }
        let before = page
            .source
            .pdf
            .contents(page.index)
            .ok_or(Error::PdfCheck)?;
        let after = source.pdf.contents(index).ok_or(Error::PdfCheck)?;
        if page.overlays.is_empty() {
            if before != after {
                return Err(Error::PdfCheck);
            }
        } else {
            let Some(prior) = after
                .strip_prefix(b"q\n")
                .and_then(|body| body.strip_prefix(before.as_slice()))
            else {
                return Err(Error::PdfCheck);
            };
            if !prior.starts_with(b"\nQ\n") {
                return Err(Error::PdfCheck);
            }
            let text = source.pdf.layer(index).ok_or(Error::PdfCheck)?.text;
            let labels = page
                .overlays
                .iter()
                .map(|o| o.value.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            if !text.ends_with(&labels) {
                return Err(Error::PdfCheck);
            }
        }
    }
    Ok(())
}
