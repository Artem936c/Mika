//! Ephemeral, picker-owned list of document snapshots. A search returns
//! locators only. An excerpt requires a separate, version-checked request.
use crate::document_probe::{probe_document, DocumentReport, Limits, ReadCoverage, Skip};
use mika_core::{
    document_evidence::{locate_evidence, Anchor, Conflict},
    document_scope::{DocumentScope, DocumentSource, Format},
};
use serde::Serialize;
use std::path::Path;

pub struct Sources {
    scope: DocumentScope,
    reports: Vec<DocumentReport>,
}

#[derive(Serialize)]
pub struct Hit {
    pub file: usize,
    pub piece: usize,
    pub locator: String,
}
#[derive(Serialize, Default)]
pub struct Matches {
    pub items: Vec<Hit>,
    pub more: bool,
    pub unavailable: Vec<(usize, Skip)>,
}
#[derive(Serialize)]
pub struct Passage {
    pub file: usize,
    pub piece: usize,
    pub locator: String,
    pub text: String,
    pub before: bool,
    pub after: bool,
    pub partial: bool,
}
fn problem(e: Conflict) -> Skip {
    match e {
        Conflict::Expired => Skip::Revoked,
        _ => Skip::Changed,
    }
}
fn term(query: &str) -> Result<String, Skip> {
    let q = query.trim();
    if q.is_empty() || q.chars().count() > 128 || q.chars().any(char::is_control) {
        return Err(Skip::NoText);
    }
    Ok(q.to_lowercase())
}
impl Sources {
    pub fn open(scope: DocumentScope, limits: Limits) -> Result<Self, Skip> {
        if scope.picks().len() > 12 {
            return Err(Skip::UnitLimit);
        }
        let mut reports = Vec::new();
        let mut paths = std::collections::HashSet::new();
        for pick in scope.picks() {
            if !scope.active() {
                return Err(Skip::Revoked);
            }
            let (DocumentSource::File(p) | DocumentSource::Attachment(p)) = &pick.source else {
                return Err(Skip::NotSelected);
            };
            if !paths.insert(p) {
                return Err(Skip::NotSelected);
            }
            reports.push(probe_document(&scope, p, limits));
        }
        if !scope.active() {
            return Err(Skip::Revoked);
        }
        Ok(Self { scope, reports })
    }
    /// A pending import is never an ordinary attachment or index entry.
    /// Bind the selected source revision only inside the native desk.
    pub(crate) fn stamp_imports(&mut self) -> Result<(), Skip> {
        use crate::{
            document_import as legacy,
            document_probe::{digest, load_bytes},
        };
        for report in &mut self.reports {
            if report.coverage.kind != Format::NeedsImport
                || report.coverage.skips != [Skip::NeedsImport]
            {
                continue;
            }
            let path = report.path();
            if self.scope.role(path).is_none() {
                return Err(Skip::Revoked);
            }
            if !path
                .extension()
                .and_then(|s| s.to_str())
                .is_some_and(|s| legacy::Format::parse(s).is_ok())
            {
                continue;
            }
            match load_bytes(path, legacy::MAX_INPUT) {
                Ok(bytes) if Some(bytes.len() as u64) == report.coverage.bytes => {
                    report.coverage.version = Some(digest(&bytes));
                }
                Ok(_) => report.coverage.skips.insert(0, Skip::Changed),
                Err(reason) => report.coverage.skips.insert(0, reason),
            }
        }
        if self.scope.active() {
            Ok(())
        } else {
            Err(Skip::Revoked)
        }
    }
    pub fn scope(&self) -> &DocumentScope {
        &self.scope
    }
    pub fn coverage(&self) -> Result<Vec<ReadCoverage>, Skip> {
        if !self.scope.active() {
            return Err(Skip::Revoked);
        }
        Ok(self
            .reports
            .iter()
            .map(|r| {
                let mut c = r.coverage.clone();
                c.parts.truncate(100);
                c
            })
            .collect())
    }
    pub fn search(&self, query: &str) -> Result<Matches, Skip> {
        let q = term(query)?;
        let mut hits = Matches::default();
        for (file, r) in self.reports.iter().enumerate() {
            if let Err(reason) = r.validate(&self.scope) {
                hits.unavailable.push((file, reason));
                continue;
            }
            for (piece, item) in r.pieces().iter().enumerate() {
                if item.text.to_lowercase().contains(&q) {
                    if hits.items.len() >= 50 {
                        hits.more = true;
                        break;
                    }
                    hits.items.push(Hit {
                        file,
                        piece,
                        locator: item.locator.clone(),
                    })
                }
            }
        }
        if !self.scope.active() {
            return Err(Skip::Revoked);
        }
        Ok(hits)
    }
    fn report(&self, file: usize) -> Result<&DocumentReport, Skip> {
        if !self.scope.active() {
            return Err(Skip::Revoked);
        }
        self.reports.get(file).ok_or(Skip::NotSelected)
    }
    /// File contents for a typed local reader. A previous index hit, an IPC
    /// path or a hash sent by the webview can never substitute for the pick.
    pub(crate) fn bytes(&self, file: usize, limit: u64) -> Result<Vec<u8>, Skip> {
        use crate::document_probe::{digest, load_bytes};
        let r = self.report(file)?;
        let version = r.coverage.version.as_ref().ok_or_else(|| {
            r.coverage
                .skips
                .first()
                .copied()
                .unwrap_or(Skip::Unreadable)
        })?;
        if self.scope.role(r.path()).is_none() {
            return Err(Skip::Revoked);
        }
        let bytes = load_bytes(r.path(), limit)?;
        if digest(&bytes) != *version || r.coverage.bytes != Some(bytes.len() as u64) {
            return Err(Skip::Changed);
        }
        if !self.scope.active() {
            return Err(Skip::Revoked);
        }
        Ok(bytes)
    }
    pub fn path(&self, file: usize) -> Result<&Path, Skip> {
        Ok(self.report(file)?.path())
    }
    pub(crate) fn scan(&self, file: usize) -> Result<crate::page_layout::PageCoverage, Skip> {
        let report = self.report(file)?;
        let kind = report.coverage.kind;
        if !matches!(kind, Format::Pdf | Format::Image) {
            return Err(Skip::NotSelected);
        }
        self.bytes(file, kind.max_bytes().ok_or(Skip::NotSelected)?)?;
        let mut pages = report
            .scan()
            .ok_or_else(|| {
                report
                    .coverage
                    .skips
                    .first()
                    .copied()
                    .unwrap_or(Skip::NotSelected)
            })?
            .clone();
        pages.review = crate::page_layout::revision();
        pages.file = file;
        Ok(pages)
    }
    pub fn key(&self, file: usize, piece: usize) -> Result<Anchor, Skip> {
        let r = self.report(file)?;
        let p = r.pieces().get(piece).ok_or(Skip::NoText)?;
        Anchor::new(
            &self.scope,
            r.path(),
            r.coverage.version.as_deref().ok_or(Skip::Unreadable)?,
            piece,
            &p.locator,
        )
        .map_err(problem)
    }
    /// Used to link a typed cell to the same point in the visible read.
    pub fn exact(&self, file: usize, locator: &str) -> Result<Anchor, Skip> {
        let r = self.report(file)?;
        let mut matches = r
            .pieces()
            .iter()
            .enumerate()
            .filter(|(_, v)| v.locator == locator);
        let (i, _) = matches.next().ok_or(Skip::NoText)?;
        if matches.next().is_some() {
            return Err(Skip::Changed);
        }
        self.key(file, i)
    }
    pub fn read(&self, file: usize, piece: usize, query: &str) -> Result<Passage, Skip> {
        let q = term(query)?;
        self.resolve(&self.key(file, piece)?, Some(&q))
    }
    pub fn reveal(&self, anchor: &Anchor) -> Result<Passage, Skip> {
        self.resolve(anchor, None)
    }
    fn resolve(&self, anchor: &Anchor, query: Option<&str>) -> Result<Passage, Skip> {
        if !anchor.selected(&self.scope) {
            return Err(Skip::Revoked);
        }
        let (file, r) = self
            .reports
            .iter()
            .enumerate()
            .find(|(_, r)| anchor.matches_path(r.path()))
            .ok_or(Skip::NotSelected)?;
        r.validate(&self.scope)?;
        let (index, locator) = locate_evidence(
            &self.scope,
            anchor,
            r.path(),
            r.coverage.version.as_deref().ok_or(Skip::Unreadable)?,
        )
        .map_err(problem)?;
        let at = r
            .pieces()
            .get(index)
            .filter(|x| x.locator == locator)
            .ok_or(Skip::Changed)?;
        let start = if let Some(q) = query {
            let lowered = at.text.to_lowercase();
            let byte = lowered.find(q).ok_or(Skip::NoText)?;
            // Unicode lowercase can expand into multiple characters.
            let mut consumed = 0usize;
            at.text
                .chars()
                .take_while(|c| {
                    let include = consumed < byte;
                    consumed += c.to_lowercase().map(char::len_utf8).sum::<usize>();
                    include
                })
                .count()
                .saturating_sub(195)
        } else {
            0
        };
        let mut chars = at.text.chars().skip(start);
        let text = chars.by_ref().take(600).collect();
        if !self.scope.active() {
            return Err(Skip::Revoked);
        }
        Ok(Passage {
            file,
            piece: index,
            locator: locator.into(),
            text,
            before: start > 0,
            after: chars.next().is_some(),
            partial: r.coverage.partial(),
        })
    }
}

#[cfg(test)]
mod tests;
