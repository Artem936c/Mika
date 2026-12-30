//! A user's folder index is a hint, not authority to deliver its old text.
//! Parse one bounded snapshot. Check its identity again before using excerpts.
use mika_core::document_scope::{DocumentRole, DocumentScope, Format};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::Metadata,
    io::Read,
    path::{Path, PathBuf},
};

pub(crate) mod office;
mod render;
pub(crate) mod search;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy)]
pub struct Limits {
    pub bytes: u64,
    pub pages: u32,
    pub units: usize,
    pub characters: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            bytes: 50 * 1024 * 1024,
            pages: 60,
            units: 100_000,
            characters: 2_000_000,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Skip {
    NotSelected,
    Revoked,
    LinkedPath,
    Changed,
    Unreadable,
    Hidden,
    External,
    Protected,
    NeedsImport,
    NoText,
    Unsupported,
    NoOcr,
    NeedsReview,
    MissingPart,
    ByteLimit,
    PageLimit,
    UnitLimit,
    TextLimit,
    NotEvaluated,
}
impl Skip {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotSelected => "вне выбранной области",
            Self::Revoked => "доступ закрыт",
            Self::LinkedPath => "связанный путь",
            Self::Changed => "файл изменился",
            Self::Unreadable => "не удалось прочитать",
            Self::Hidden => "скрытые данные пропущены",
            Self::External => "внешняя ссылка пропущена",
            Self::Protected => "документ защищён",
            Self::NeedsImport => "требуется проверяемый импорт",
            Self::NoText => "нет доступного текста",
            Self::Unsupported => "формат не поддержан",
            Self::NoOcr => "распознавание недоступно",
            Self::NeedsReview => "требуется сверка по изображению",
            Self::MissingPart => "часть документа отсутствует",
            Self::ByteLimit => "лимит размера файла",
            Self::PageLimit => "лимит страниц",
            Self::UnitLimit => "лимит частей",
            Self::TextLimit => "лимит текста",
            Self::NotEvaluated => "формулы не пересчитывались",
        }
    }
}

#[derive(Clone, Serialize)]
pub struct Part {
    pub label: String,
    pub units: usize,
    pub skipped: Option<Skip>,
}

/// Safe for a local coverage view. Excerpts themselves never serialize here.
#[derive(Clone, Serialize)]
pub struct ReadCoverage {
    pub name: String,
    pub role: Option<DocumentRole>,
    pub kind: Format,
    pub bytes: Option<u64>,
    pub version: Option<String>,
    pub parts: Vec<Part>,
    pub skips: Vec<Skip>,
}

impl ReadCoverage {
    pub fn partial(&self) -> bool {
        !self.skips.is_empty()
    }
    pub fn reasons(&self) -> String {
        self.skips
            .iter()
            .map(|s| s.label())
            .collect::<Vec<_>>()
            .join(", ")
    }
    fn skip(&mut self, reason: Skip) {
        if !self.skips.contains(&reason) {
            self.skips.push(reason);
        }
    }
}

pub struct Excerpt {
    pub locator: String,
    pub text: String,
}

#[derive(Default)]
struct Visible {
    scan: Option<crate::page_layout::PageCoverage>,
    pages: Vec<(u32, String)>,
    pieces: Vec<Excerpt>,
    chars: usize,
    skips: Vec<Skip>,
    parts: Vec<Part>,
}

impl Visible {
    fn skip(&mut self, why: Skip) {
        if !self.skips.contains(&why) {
            self.skips.push(why);
        }
    }
    fn part(&mut self, label: String, from: usize, skipped: Option<Skip>) {
        if let Some(reason) = skipped {
            self.skip(reason);
        }
        self.parts.push(Part {
            label,
            units: self.pieces.len().saturating_sub(from),
            skipped,
        });
    }
    fn add(&mut self, locator: String, mut text: String, limits: Limits) -> bool {
        if text.trim().is_empty() {
            return true;
        }
        if self.pieces.len() >= limits.units {
            self.skip(Skip::UnitLimit);
            return false;
        }
        let left = limits.characters.saturating_sub(self.chars);
        if left == 0 {
            self.skip(Skip::TextLimit);
            return false;
        }
        let len = text.chars().count();
        let complete = len <= left;
        if !complete {
            self.skip(Skip::TextLimit);
            text = text.chars().take(left).collect();
        }
        self.chars += left.min(len);
        self.pieces.push(Excerpt { locator, text });
        complete
    }
    fn page(&mut self, number: u32, from: usize, joiner: &str) {
        let text = self.pieces[from..]
            .iter()
            .map(|p| p.text.as_str())
            .collect::<Vec<_>>()
            .join(joiner);
        self.pages.push((number, text));
    }
    fn notice(&self) -> Option<String> {
        (!self.skips.is_empty()).then(|| {
            format!(
                "[Прочитано частично — {}]",
                self.skips
                    .iter()
                    .map(|s| s.label())
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        })
    }
}

pub struct DocumentReport {
    pub coverage: ReadCoverage,
    path: PathBuf,
    scope: u64,
    data: Visible,
}

impl DocumentReport {
    pub(crate) fn scan(&self) -> Option<&crate::page_layout::PageCoverage> {
        self.data.scan.as_ref()
    }
    pub(crate) fn validate(&self, scope: &DocumentScope) -> Result<(), Skip> {
        if scope.id() != self.scope || !scope.active() {
            return Err(Skip::Revoked);
        }
        if scope.role(&self.path).is_none() {
            return Err(Skip::NotSelected);
        }
        if self.data.pieces.is_empty() {
            return Err(self.coverage.skips.first().copied().unwrap_or(Skip::NoText));
        }
        let expected = self.coverage.version.as_ref().ok_or(Skip::Unreadable)?;
        if !same_file(
            &self.path,
            self.coverage.bytes.unwrap_or_default(),
            expected,
        ) {
            return Err(Skip::Changed);
        }
        if !scope.active() {
            return Err(Skip::Revoked);
        }
        Ok(())
    }

    pub(crate) fn pieces(&self) -> &[Excerpt] {
        &self.data.pieces
    }
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
    pub fn checked_text(&self, scope: &DocumentScope) -> Result<String, Skip> {
        self.validate(scope)?;
        Ok(self
            .data
            .pages
            .iter()
            .map(|(_, p)| p.as_str())
            .collect::<Vec<_>>()
            .join("\n"))
    }
    pub fn find<'a>(
        &'a self,
        scope: &DocumentScope,
        query: &str,
    ) -> Result<Vec<&'a Excerpt>, Skip> {
        self.validate(scope)?;
        let term = query.trim().to_lowercase();
        Ok(self
            .data
            .pieces
            .iter()
            .filter(|p| !term.is_empty() && p.text.to_lowercase().contains(&term))
            .collect())
    }
}

pub(crate) fn linked(meta: &Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if meta.is_file() && meta.nlink() != 1 {
            return true;
        }
    }
    false
}

pub(crate) fn ordinary(path: &Path) -> Result<Metadata, Skip> {
    if !mika_core::document_scope::absolute_path(path) {
        return Err(Skip::NotSelected);
    }
    for parent in path
        .ancestors()
        .skip(1)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        let meta = std::fs::symlink_metadata(parent).map_err(|_| Skip::Unreadable)?;
        if linked(&meta) {
            return Err(Skip::LinkedPath);
        }
    }
    let meta = std::fs::symlink_metadata(path).map_err(|_| Skip::Unreadable)?;
    if linked(&meta) {
        return Err(Skip::LinkedPath);
    }
    Ok(meta)
}

pub(crate) fn load_bytes(path: &Path, limit: u64) -> Result<Vec<u8>, Skip> {
    let initial = ordinary(path)?;
    if !initial.is_file() {
        return Err(Skip::Unreadable);
    }
    if initial.len() > limit {
        return Err(Skip::ByteLimit);
    }
    let file = crate::read_guard::open_single(path, &initial).ok_or(Skip::LinkedPath)?;
    ordinary(path)?;
    let opened = file.metadata().map_err(|_| Skip::Unreadable)?;
    if linked(&opened) || !opened.is_file() {
        return Err(Skip::LinkedPath);
    }
    let mut buf = Vec::new();
    file.take(limit.saturating_add(1))
        .read_to_end(&mut buf)
        .map_err(|_| Skip::Unreadable)?;
    if buf.len() as u64 > limit {
        return Err(Skip::ByteLimit);
    }
    let now = ordinary(path)?;
    if now.len() != buf.len() as u64
        || initial.len() != now.len()
        || initial.modified().ok() != now.modified().ok()
    {
        return Err(Skip::Changed);
    }
    Ok(buf)
}
pub(crate) fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub(crate) fn same_file(path: &Path, size: u64, expected: &str) -> bool {
    load_bytes(path, size)
        .is_ok_and(|bytes| bytes.len() as u64 == size && digest(&bytes) == expected)
}

/// Check authorization before touching metadata, and again after extraction.
/// Even a denied file does not disclose its name, size or existence.
pub fn probe_document(scope: &DocumentScope, path: &Path, limits: Limits) -> DocumentReport {
    let mut r = DocumentReport {
        path: path.to_owned(),
        scope: scope.id(),
        data: Visible::default(),
        coverage: ReadCoverage {
            name: String::new(),
            role: None,
            kind: Format::Unknown,
            bytes: None,
            version: None,
            parts: vec![],
            skips: vec![],
        },
    };
    let Some(role) = scope.role(path) else {
        r.coverage.skip(if scope.active() {
            Skip::NotSelected
        } else {
            Skip::Revoked
        });
        return r;
    };
    r.coverage.role = Some(role);
    r.coverage.kind = Format::of(path);
    r.coverage.name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let result = (|| {
        let meta = ordinary(path)?;
        r.coverage.bytes = Some(meta.len());
        let kind = r.coverage.kind;
        let limit = kind.max_bytes().ok_or(if kind == Format::NeedsImport {
            Skip::NeedsImport
        } else {
            Skip::Unsupported
        })?;
        if !scope.active() {
            return Err(Skip::Revoked);
        }
        let bytes = load_bytes(path, limits.bytes.min(limit))?;
        let version = digest(&bytes);
        r.coverage.version = Some(version.clone());
        let visible = render::extract(kind, &bytes, limits, Some(scope.clone()))?;
        if !scope.active() {
            return Err(Skip::Revoked);
        }
        if !same_file(path, meta.len(), &version) {
            return Err(Skip::Changed);
        }
        r.coverage.parts = visible.parts.clone();
        r.coverage.skips = visible.skips.clone();
        if visible.pieces.is_empty() {
            r.coverage.skip(Skip::NoText);
        }
        r.data = visible;
        Ok(())
    })();
    if let Err(reason) = result {
        r.coverage.skip(reason);
    }
    r
}

pub(crate) type SelectedText = (Vec<(u32, String)>, Option<String>);
pub(crate) struct SelectedRead {
    pub pages: Vec<(u32, String)>,
    pub note: Option<String>,
    pub version: String,
    pub size: u64,
}

/// The paperclip is an explicit one-file selection by the owner. Keep
/// support for individual plain source files without crawling unknown types.
pub(crate) fn read_selected(path: &Path) -> Result<SelectedText, Skip> {
    read_versioned(path).map(|read| (read.pages, read.note))
}

pub(crate) fn read_versioned(path: &Path) -> Result<SelectedRead, Skip> {
    let kind = Format::of(path);
    let limits = Limits::default();
    let path = if path.is_absolute() {
        path.to_owned()
    } else {
        std::path::absolute(path).map_err(|_| Skip::Unreadable)?
    };
    let bytes = load_bytes(&path, kind.max_bytes().unwrap_or(limits.bytes))?;
    let version = digest(&bytes);
    let visible = render::extract(kind, &bytes, limits, None)?;
    if !same_file(&path, bytes.len() as u64, &version) {
        return Err(Skip::Changed);
    }
    let note = visible.notice();
    if visible.pieces.is_empty() {
        return Err(visible.skips.first().copied().unwrap_or(Skip::NoText));
    }
    // A compacted table loses absolute row numbers. Label every value with
    // its original sheet and cell for both the paperclip and the index.
    let pages = if matches!(kind, Format::Xlsx) {
        let mut cells = String::new();
        for piece in visible.pieces {
            cells.push_str(&piece.locator);
            cells.push('\t');
            cells.push_str(&piece.text);
            cells.push('\n');
        }
        vec![(0, cells)]
    } else {
        visible.pages
    };
    Ok(SelectedRead {
        pages,
        note,
        version,
        size: bytes.len() as u64,
    })
}

pub(crate) fn workbook_text(bytes: &[u8]) -> Result<String, String> {
    let visible = render::extract(Format::Xlsx, bytes, Limits::default(), None)
        .map_err(|s| s.label().to_owned())?;
    Ok(visible.pages.into_iter().map(|(_, s)| s).collect())
}

pub(crate) fn archive_part(bytes: &[u8], path: &str) -> Result<Vec<u8>, String> {
    office::archive::Archive::open(bytes)
        .and_then(|mut archive| archive.member(path))
        .map_err(|e| e.label().to_owned())
}
