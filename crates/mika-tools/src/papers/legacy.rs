//! Typed, native desk operations. The webview can choose a slot and target
//! type. It cannot supply an input, output path or helper executable.
use super::*;
use crate::{
    document_fidelity::FidelityReport,
    document_import::{self as import, Capabilities, Engines, Format, Plan},
};
use std::mem;

#[derive(Serialize)]
pub struct ImportPreview {
    pub ticket: u64,
    pub report: FidelityReport,
}
impl From<import::Error> for Error {
    fn from(value: import::Error) -> Self {
        match value {
            import::Error::Stopped => Self::Stopped,
            other => Self::Import(other),
        }
    }
}
impl Desk {
    fn legacy_source(&self, file: usize) -> Result<Format> {
        if !self.live() {
            return Err(Error::Stopped);
        }
        let path = self.sources.path(file)?;
        if mika_core::document_scope::Format::of(path)
            != mika_core::document_scope::Format::NeedsImport
        {
            return Err(Error::Selection);
        }
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .ok_or(Error::Selection)?;
        Ok(Format::parse(ext)?)
    }
    fn legacy_bytes(&self, file: usize) -> Result<Vec<u8>> {
        self.sources
            .bytes(file, import::MAX_INPUT)
            .map_err(|reason| match reason {
                Skip::ByteLimit => Error::Import(import::Error::ImportLimit),
                other => Error::from(other),
            })
    }
    pub fn legacy_status(&mut self, file: usize) -> Result<Capabilities> {
        self.forget_copy();
        let source = self.legacy_source(file)?;
        let engines = Engines::check(source, &|| self.live())?;
        if engines.capabilities(source).available {
            self.legacy_bytes(file)?;
        }
        Ok(engines.capabilities(source))
    }
    pub fn legacy_copy(&mut self, file: usize, pdf: bool) -> Result<ImportPreview> {
        self.forget_copy();
        let source = self.legacy_source(file)?;
        let engines = Engines::check(source, &|| self.live())?;
        let support = engines.capabilities(source);
        if !support.available || pdf && !support.pdf {
            return Err(import::Error::ImportUnavailable.into());
        }
        let data = self.legacy_bytes(file)?;
        let scope = self.sources.scope().clone();
        let plan = Plan {
            source,
            bytes: &data,
            pdf,
        };
        let mut report = import::import_copy(plan, &engines, move || scope.active())?;
        self.legacy_bytes(file)?;
        let ticket = self.prepare(file, report.extension, mem::take(&mut report.bytes))?;
        Ok(ImportPreview { ticket, report })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::papers::tests::order;
    use std::fs;

    fn ods(id: &str) -> Vec<u8> {
        let mut parts = crate::office_package::Parts::new();
        parts.insert(
            "mimetype".into(),
            b"application/vnd.oasis.opendocument.spreadsheet".to_vec(),
        );
        parts.insert("content.xml".into(),format!("<document-content><body><spreadsheet><table name=\"Items\"><table-row><table-cell value-type=\"string\"><p>{id}</p></table-cell></table-row></table></spreadsheet></body></document-content>").into_bytes());
        crate::office_package::write(&parts).unwrap()
    }

    #[test]
    fn import_is_a_checked_copy_without_reused_permissions_for_the_native_picker() {
        let temp = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        let source = temp.path().join("source.ods");
        let next = elsewhere.path().join("source.ods");
        let target = temp.path().join("copy.xlsx");
        let original = ods("017");
        fs::write(&source, &original).unwrap();
        let other = ods("018");
        fs::write(&next, &other).unwrap();
        let mut first = Desk::open(order(), vec![source.clone()]).unwrap();
        assert!(first.legacy_status(0).unwrap().available);
        assert!(first.legacy_status(1).is_err());
        let preview = first.legacy_copy(0, false).unwrap();
        assert_eq!(preview.report.extension, "xlsx");
        assert!(!serde_json::to_string(&preview).unwrap().contains("017"));
        assert!(first.save_prepared(preview.ticket, &source).is_err());
        assert_eq!(fs::read(&source).unwrap(), original);
        fs::write(&source, ods("999")).unwrap();
        assert!(matches!(
            first.save_prepared(preview.ticket, &target),
            Err(Error::Changed)
        ));
        assert!(!target.exists());
        first.close();
        let mut second = Desk::open(order(), vec![next.clone()]).unwrap();
        assert!(matches!(first.legacy_copy(0, false), Err(Error::Stopped)));
        assert!(second.save_prepared(preview.ticket, &target).is_err());
        let review = second.legacy_copy(0, false).unwrap();
        second.save_prepared(review.ticket, &target).unwrap();
        assert!(second
            .save_prepared(review.ticket, &elsewhere.path().join("again.xlsx"))
            .is_err());
        assert_eq!(fs::read(next).unwrap(), other);
        let saved = fs::read(target).unwrap();
        assert!(saved.windows(5).any(|v| v == b">018<"));
        assert!(!saved.windows(5).any(|v| v == b">017<"));
    }

    #[test]
    fn macro_extensions_and_non_selected_sources_never_get_a_converter() {
        let temp = tempfile::tempdir().unwrap();
        let source = temp.path().join("source.docm");
        let other = temp.path().join("file.txt");
        fs::write(&source, b"passive").unwrap();
        fs::write(&other, b"passive").unwrap();
        let mut first = Desk::open(order(), vec![source, other]).unwrap();
        for call in [
            first.legacy_status(0).err(),
            first.legacy_copy(0, false).err(),
        ] {
            assert_eq!(
                call,
                Some(Error::Import(crate::document_import::Error::ImportMacro))
            );
        }
        assert!(first.legacy_copy(1, false).is_err());
        assert!(first.pending.is_none());
    }
}
