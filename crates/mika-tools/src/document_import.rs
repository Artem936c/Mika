//! Checked local import. Only a validated, bounded byte snapshot enters the
//! converter. Output always goes back through an independent reader.
use crate::{
    document_fidelity::{self as fidelity, FidelityReport},
    document_probe::Skip,
};
use serde::Serialize;
mod binary;
mod book;
mod office;
mod package;
mod sheet;
#[cfg(test)]
mod tests;

pub(crate) const MAX_INPUT: u64 = 12 * 1024 * 1024;
const MAX_OUTPUT: usize = 30 * 1024 * 1024;
const MAX_TEXT: usize = 1_000_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Error {
    Stopped,
    ImportUnavailable,
    ImportMacro,
    ImportObject,
    ImportExternal,
    ImportProtected,
    ImportHidden,
    ImportFormula,
    ImportLayout,
    ImportUnreadable,
    ImportLimit,
    ImportConversion,
    ImportCheck,
    ImportIsolation,
}
type Result<T> = std::result::Result<T, Error>;
impl From<Skip> for Error {
    fn from(skip: Skip) -> Self {
        match skip {
            Skip::Protected => Self::ImportProtected,
            Skip::External => Self::ImportExternal,
            Skip::UnitLimit | Skip::TextLimit | Skip::PageLimit | Skip::ByteLimit => {
                Self::ImportLimit
            }
            _ => Self::ImportUnreadable,
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Doc,
    Odt,
    Xls,
    Ods,
    Ppt,
    Odp,
}
impl Format {
    #[cfg(test)]
    pub(crate) const ALL: [Self; 6] = [
        Self::Doc,
        Self::Odt,
        Self::Xls,
        Self::Ods,
        Self::Ppt,
        Self::Odp,
    ];
    pub(crate) fn parse(ext: &str) -> Result<Self> {
        Ok(match ext.to_ascii_lowercase().as_str() {
            "doc" => Self::Doc,
            "odt" => Self::Odt,
            "xls" => Self::Xls,
            "ods" => Self::Ods,
            "ppt" => Self::Ppt,
            "odp" => Self::Odp,
            "docm" | "xlsm" | "pptm" => return Err(Error::ImportMacro),
            _ => return Err(Error::ImportUnreadable),
        })
    }
    fn name(self) -> &'static str {
        match self {
            Self::Doc => "doc",
            Self::Xls => "xls",
            Self::Ppt => "ppt",
            Self::Odt => "odt",
            Self::Ods => "ods",
            Self::Odp => "odp",
        }
    }
    fn modern(self) -> &'static str {
        match self {
            Self::Doc | Self::Odt => "docx",
            Self::Xls | Self::Ods => "xlsx",
            Self::Ppt | Self::Odp => "pptx",
        }
    }
    fn odf(self) -> bool {
        matches!(self, Self::Odt | Self::Ods | Self::Odp)
    }
    fn book(self) -> bool {
        matches!(self, Self::Xls | Self::Ods)
    }
}

#[derive(Debug, Default, PartialEq)]
pub(super) struct Pages {
    pub text: Vec<String>,
    pub pictures: Option<usize>,
    pub tables: Option<usize>,
    pub footnotes: Option<usize>,
    pub slides: Option<usize>,
    pub page_hint: Option<usize>,
}
enum Inventory {
    Book(sheet::Workbook),
    Pages(Pages),
}
#[derive(Serialize)]
pub struct Capabilities {
    pub source: Format,
    pub modern: &'static str,
    pub available: bool,
    pub pdf: bool,
    pub native_sheet: bool,
}
pub(crate) struct Engines {
    sheet: bool,
    office: Option<office::Office>,
}
impl Engines {
    #[cfg(test)]
    fn none() -> Self {
        Self {
            sheet: false,
            office: None,
        }
    }
    pub(crate) fn local() -> Self {
        Self {
            sheet: true,
            office: office::Office::installed(),
        }
    }
    // A missing converter or an unusable sandbox is known before any
    // selected bytes are handed to the worker.
    pub(crate) fn check(source: Format, live: &dyn Fn() -> bool) -> Result<Self> {
        if !live() {
            return Err(Error::Stopped);
        }
        let mut engines = Self::local();
        if !source.book()
            && engines
                .office
                .as_ref()
                .is_some_and(|v| v.probe(live).is_err())
        {
            engines.office = None;
        }
        if !live() {
            return Err(Error::Stopped);
        }
        Ok(engines)
    }
    pub(crate) fn capabilities(&self, source: Format) -> Capabilities {
        let available = if source.book() {
            self.sheet
        } else {
            self.office.is_some()
        };
        Capabilities {
            source,
            modern: source.modern(),
            available,
            pdf: available && source.odf(),
            native_sheet: source.book(),
        }
    }
}
pub(crate) struct Plan<'a> {
    pub source: Format,
    pub bytes: &'a [u8],
    pub pdf: bool,
}
fn inspect(source: Format, bytes: &[u8]) -> Result<Inventory> {
    if bytes.is_empty() || bytes.len() > MAX_INPUT as usize {
        return Err(Error::ImportLimit);
    }
    if source.odf() {
        package::odf(source, bytes)
    } else {
        binary::input(source, bytes)
    }
}
pub(crate) fn import_copy(
    plan: Plan<'_>,
    engines: &Engines,
    live: impl Fn() -> bool + Clone + Send + 'static,
) -> Result<FidelityReport> {
    if !live() {
        return Err(Error::Stopped);
    }
    let support = engines.capabilities(plan.source);
    if !support.available || plan.pdf && !support.pdf {
        return Err(Error::ImportUnavailable);
    }
    let source = inspect(plan.source, plan.bytes)?;
    if !live() {
        return Err(Error::Stopped);
    }
    let copy = match source {
        Inventory::Book(original) => book::convert(original, plan.pdf)?,
        Inventory::Pages(original) => engines
            .office
            .as_ref()
            .ok_or(Error::ImportUnavailable)?
            .convert(&plan, original, live.clone())?,
    };
    if !live() {
        return Err(Error::Stopped);
    }
    if copy.bytes.is_empty() || copy.bytes.len() > MAX_OUTPUT {
        return Err(Error::ImportLimit);
    }
    Ok(copy)
}
