//! Narrow, reproducible read-only diagnostics. Findings are derived from
//! reviewed source and a fixed input, never from the name of a file alone.
use crate::{
    project_contracts::{review_kit, SOURCE},
    project_examples::{exercise, normalized, rust_body},
    project_profiles::{Language, Profile},
    project_review::{Regression, Sample},
    project_snapshot::{FileRecord, ProjectReviews, ProjectSnapshot, Reason},
};
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Finding {
    Boundary,
    Repeat,
    Style,
    OldPath,
}

#[derive(Debug, Clone, Serialize)]
pub struct Note {
    pub finding: Finding,
    pub file: usize,
    pub path: String,
    pub sha256: String,
    pub first: usize,
    pub last: usize,
    pub line: String,
    pub sample: Option<Sample>,
    pub observed: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ReviewSheet {
    pub task_id: u64,
    pub epoch: u64,
    pub root: usize,
    pub notes: Vec<Note>,
}

fn note(
    file: &FileRecord,
    text: &str,
    prefix: &str,
    finding: Finding,
    case: Option<Regression>,
) -> Result<Note, Reason> {
    let (index, line) = text
        .lines()
        .enumerate()
        .find(|(_, line)| line.trim_start().starts_with(prefix))
        .ok_or(Reason::Changed)?;
    Ok(Note {
        finding,
        file: file.id,
        path: file.path.clone(),
        sha256: file.active.sha256.clone(),
        first: index + 1,
        last: index + 1,
        line: line.to_owned(),
        sample: case.map(|c| c.sample().clone()),
        observed: case.map(Regression::observed),
    })
}

pub(crate) fn source<'a>(
    snap: &'a ProjectSnapshot,
    profile: &Profile,
    name: &str,
) -> Result<Option<(&'a FileRecord, String)>, Reason> {
    let path = if profile.directory.is_empty() {
        name.to_owned()
    } else {
        format!("{}/{name}", profile.directory)
    };
    let Some(row) = snap
        .overview()
        .files
        .iter()
        .find(|item| item.root == profile.root && item.path == path)
    else {
        return Ok(None);
    };
    if row.active.bytes > 48 * 1024 {
        return Err(Reason::TooLarge);
    }
    let text = String::from_utf8(snap.read_file(row.id)?).map_err(|_| Reason::Unsupported)?;
    Ok(Some((row, text)))
}

pub(crate) fn review_module(
    snapshot: &ProjectSnapshot,
    profile: &Profile,
) -> Result<Option<ReviewSheet>, Reason> {
    if profile.language != Language::Rust {
        return Ok(None);
    }
    let Some((file, text)) = source(snapshot, profile, SOURCE)? else {
        return Ok(None);
    };
    let Some(clean) = normalized(&text) else {
        return Ok(None);
    };
    let Some(body) = rust_body(&clean) else {
        return Ok(None);
    };
    let mut notes = vec![];
    if Some(&body) == rust_body(&review_kit().0[SOURCE]).as_ref() {
        notes.push(note(
            file,
            &clean,
            "p.is_some_and(",
            Finding::Boundary,
            Some(Regression::Boundary),
        )?);
        notes.push(note(file, &clean, "let p =", Finding::Style, None)?);
    } else if Some(&body) == rust_body(&exercise(Language::Rust).0[SOURCE]).as_ref() {
        notes.push(note(
            file,
            &clean,
            "self.held = true;",
            Finding::Repeat,
            Some(Regression::Held),
        )?);
    } else {
        return Ok(None);
    }
    if let Some((docs, readme)) = source(snapshot, profile, "README.md")? {
        if let Some(plain) = normalized(&readme) {
            if plain
                .lines()
                .any(|line| line.trim() == "Module: `src/gesture.rs`")
            {
                notes.push(note(
                    docs,
                    &plain,
                    "Module: `src/gesture.rs`",
                    Finding::OldPath,
                    None,
                )?);
            }
        }
    }
    let view = snapshot.overview();
    Ok(Some(ReviewSheet {
        task_id: view.task_id,
        epoch: view.epoch,
        root: profile.root,
        notes,
    }))
}

impl ProjectReviews {
    pub fn code_review(&self, key: u64, profile: usize) -> Result<Option<ReviewSheet>, Reason> {
        self.with_checks(key, |runs, snapshot, _| {
            let profile = runs
                .profiles(snapshot)?
                .into_iter()
                .nth(profile)
                .ok_or(Reason::Outside)?;
            review_module(snapshot, &profile)
        })
    }
}
