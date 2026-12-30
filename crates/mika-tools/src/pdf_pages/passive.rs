use super::*;
use lopdf::Object;

pub(super) fn check(pdf: &Pdf) -> Result<()> {
    if pdf.signed {
        return Err(Error::PdfSignature);
    }
    let catalog = pdf.doc.catalog().map_err(|_| Error::PdfPage)?;
    if catalog.has(b"Outlines") || catalog.has(b"PageLabels") {
        return Err(Error::PdfBookmark);
    }
    if catalog.has(b"AcroForm") {
        let form = catalog
            .get_deref(b"AcroForm", &pdf.doc)
            .and_then(Object::as_dict)
            .map_err(|_| Error::PdfForm)?;
        if form.has(b"XFA") || form.has(b"CO") {
            return Err(Error::PdfForm);
        }
    }
    if [
        b"OCProperties".as_slice(),
        b"Collection",
        b"StructTreeRoot",
        b"Names",
        b"Dests",
    ]
    .iter()
    .any(|name| catalog.has(name))
    {
        return Err(Error::PdfActive);
    }
    if pdf
        .doc
        .objects
        .values()
        .any(|value| unsafe_feature(value, false))
    {
        return Err(Error::PdfActive);
    }
    Ok(())
}

/// A fresh raster copy can safely drop ordinary comments and attachments.
/// Active and signed inputs remain ineligible before the renderer is used.
pub(crate) fn check_for_removal(pdf: &Pdf) -> Result<()> {
    if pdf.signed {
        return Err(Error::PdfSignature);
    }
    if pdf.doc.objects.values().any(|v| unsafe_feature(v, true)) {
        return Err(Error::PdfActive);
    }
    Ok(())
}
fn unsafe_feature(value: &Object, flatten: bool) -> bool {
    let d = match value {
        Object::Dictionary(d) => d,
        Object::Stream(s) => {
            if s.dict.has(b"F") || !flatten && s.dict.has_type(b"EmbeddedFile") {
                return true;
            }
            &s.dict
        }
        Object::Array(a) => return a.iter().any(|v| unsafe_feature(v, flatten)),
        _ => return false,
    };
    let action = d.get(b"S").and_then(Object::as_name).ok();
    matches!(
        action,
        Some(
            b"JavaScript"
                | b"GoToR"
                | b"GoToE"
                | b"URI"
                | b"Launch"
                | b"SubmitForm"
                | b"ImportData"
                | b"ResetForm"
                | b"Rendition"
                | b"Sound"
                | b"Movie"
        )
    ) || d.has_type(b"Action")
        || !flatten && (d.has_type(b"Filespec") || d.has(b"AF") || d.has(b"EmbeddedFiles"))
        || [
            b"OpenAction".as_slice(),
            b"AA",
            b"JS",
            b"RichMediaContent",
            b"XFA",
        ]
        .iter()
        .any(|key| d.has(key))
        || (d.has(b"A") && (d.has_type(b"Annot") || d.has(b"FT") || d.has(b"Subtype")))
        || d.iter().any(|(_, v)| unsafe_feature(v, flatten))
}
