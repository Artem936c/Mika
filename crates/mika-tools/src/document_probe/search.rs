//! The tool looks at a bounded set inside the selected folder only. Existing
//! owner index rows are never substituted for unreadable current documents.
use super::*;
use mika_core::document_scope::DocumentProof;
use std::collections::BTreeMap;
use tokio_util::sync::CancellationToken;

const FILES: usize = 96;
const DIRECTORY_ENTRIES: usize = 5000;
const TOTAL: u64 = 64 * 1024 * 1024;
const MAX_DEPTH: usize = 8;

#[derive(Default)]
struct Walk {
    paths: Vec<PathBuf>,
    inspected: usize,
    truncated: bool,
    missed: usize,
}
impl Walk {
    fn visit(
        &mut self,
        scope: &DocumentScope,
        root: &Path,
        depth: usize,
        cancel: &CancellationToken,
    ) -> Result<(), Skip> {
        if !scope.active() || cancel.is_cancelled() {
            return Err(Skip::Revoked);
        }
        if depth > MAX_DEPTH {
            self.truncated = true;
            return Ok(());
        }
        if !ordinary(root)?.is_dir() {
            return Err(Skip::Unreadable);
        }
        let files = std::fs::read_dir(root).map_err(|_| Skip::Unreadable)?;
        let mut dirs = Vec::new();
        for entry in files {
            if !scope.active() || cancel.is_cancelled() {
                return Err(Skip::Revoked);
            }
            if self.paths.len() >= FILES || self.inspected >= DIRECTORY_ENTRIES {
                self.truncated = true;
                return Ok(());
            }
            self.inspected += 1;
            let Ok(entry) = entry else {
                self.missed += 1;
                continue;
            };
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.')
                || name.starts_with("~$")
                || crate::files::SKIP_DIRS.contains(&name.as_str())
            {
                continue;
            }
            let path = entry.path();
            if scope.role(&path).is_none() {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                self.missed += 1;
                continue;
            };
            if linked(&meta) {
                self.missed += 1;
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x6 != 0 {
                    self.missed += 1;
                    continue;
                }
            }
            if meta.is_dir() {
                dirs.push(path);
            } else if meta.is_file() && Format::of(&path) != Format::Unknown {
                self.paths.push(path);
            }
        }
        dirs.sort();
        for dir in dirs {
            if self.paths.len() >= FILES || self.inspected >= DIRECTORY_ENTRIES {
                self.truncated = true;
                break;
            }
            match self.visit(scope, &dir, depth + 1, cancel) {
                Ok(()) => {}
                Err(Skip::Revoked) => return Err(Skip::Revoked),
                Err(_) => self.missed += 1,
            }
        }
        Ok(())
    }
}

pub(crate) struct Answer {
    pub text: String,
    pub proof: DocumentProof,
}

struct Match {
    score: usize,
    name: String,
    locator: String,
    content: String,
}

pub(crate) fn query(
    scope: DocumentScope,
    root: &Path,
    query: &str,
    limit: usize,
    cancel: CancellationToken,
) -> Result<Answer, Skip> {
    use mika_core::document_scope::DocumentSource;
    if !scope
        .picks()
        .iter()
        .any(|p| matches!(&p.source,DocumentSource::Folder(path) if path==root))
    {
        return Err(Skip::NotSelected);
    }
    let mut walker = Walk::default();
    walker.visit(&scope, root, 0, &cancel)?;
    walker.paths.sort();
    let mut hits = Vec::<Match>::new();
    let mut issues = Vec::new();
    let mut versions = BTreeMap::new();
    let terms = crate::docs::stems(query);
    let phrase = query.trim().to_lowercase();
    let mut remaining = TOTAL;
    let mut pages = 60;
    for file in walker.paths {
        if !scope.active() || cancel.is_cancelled() {
            return Err(Skip::Revoked);
        }
        let name = file
            .strip_prefix(root)
            .unwrap_or(&file)
            .to_string_lossy()
            .to_string();
        let kind = Format::of(&file);
        let mut limits = Limits::default();
        if remaining == 0 {
            walker.truncated = true;
            break;
        }
        limits.bytes = limits.bytes.min(remaining);
        if matches!(kind, Format::Pdf | Format::Image) {
            if pages == 0 {
                issues.push(format!("{name} — лимит распознавания"));
                continue;
            }
            limits.pages = pages;
        }
        let report = probe_document(&scope, &file, limits);
        let meta = &report.coverage;
        if meta.skips.contains(&Skip::Revoked) {
            return Err(Skip::Revoked);
        }
        if meta.partial() {
            issues.push(format!("{name} — {}", meta.reasons()));
        }
        if let (Some(size), Some(version)) = (meta.bytes, &meta.version) {
            remaining = remaining.saturating_sub(size);
            versions.insert(file.clone(), (size, version.clone()));
        }
        if matches!(kind, Format::Pdf | Format::Image) {
            pages = pages.saturating_sub((report.data.pages.len() as u32).max(1));
        }
        for piece in &report.data.pieces {
            let lower = piece.text.to_lowercase();
            let score = terms.iter().filter(|s| lower.contains(s.as_str())).count()
                + usize::from(lower.contains(&phrase)) * 4;
            if score == 0 {
                continue;
            }
            hits.push(Match {
                score,
                name: name.clone(),
                locator: piece.locator.clone(),
                content: crate::util::truncate(&piece.text, 800),
            });
            if hits.len() > limit * 2 {
                hits.sort_by_key(|h| std::cmp::Reverse(h.score));
                hits.truncate(limit);
            }
        }
    }
    if walker.truncated {
        issues.push("достигнут предел одного прохода".into());
    }
    if walker.missed > 0 {
        issues.push(format!(
            "связанных или недоступных объектов — {}",
            walker.missed
        ));
    }
    hits.sort_by_key(|h| std::cmp::Reverse(h.score));
    hits.truncate(limit);
    let mut lines = hits
        .iter()
        .enumerate()
        .map(|(i, h)| format!("[{}] {} — {}\n{}", i + 1, h.name, h.locator, h.content))
        .collect::<Vec<_>>();
    if lines.is_empty() {
        lines.push("В прочитанных частях совпадений нет.".into());
    }
    if !issues.is_empty() {
        lines.push(format!(
            "Прочитано частично. Причины пропуска ({}) — {}",
            issues.len(),
            issues.into_iter().take(12).collect::<Vec<_>>().join(" · ")
        ));
    }
    let mut hash = Sha256::new();
    hash.update(root.as_os_str().as_encoded_bytes());
    for (file, (_, version)) in &versions {
        hash.update(file.as_os_str().as_encoded_bytes());
        hash.update(version.as_bytes());
    }
    let key = format!("{:x}", hash.finalize());
    let label = format!("поиск в папке «{}»", root.display());
    let guard = scope.clone();
    let proof = DocumentProof::new(&scope, label, key, move || {
        versions.iter().all(|(path, (bytes, digest))| {
            guard.role(path).is_some() && same_file(path, *bytes, digest)
        })
    });
    if cancel.is_cancelled() || !scope.active() {
        return Err(Skip::Revoked);
    }
    if !proof.current() {
        return Err(Skip::Changed);
    }
    Ok(Answer {
        text: lines.join("\n\n"),
        proof,
    })
}
