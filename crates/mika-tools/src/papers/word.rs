use super::*;
use crate::{
    report_content::{ComposeError, Meeting, Note, Role},
    text_document::Charset,
    word_document::{compose_word, patch_paragraph, sections, Outline, Section, WordPatch},
};
use serde::Deserialize;

impl From<ComposeError> for Error {
    fn from(e: ComposeError) -> Self {
        Self::Compose(e)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub line: usize,
    pub role: Role,
}
#[derive(Serialize)]
pub struct WordPreview {
    pub ticket: u64,
    pub outline: Outline,
}

impl Desk {
    pub fn minutes(
        &mut self,
        file: usize,
        charset: Charset,
        title: &str,
        choices: &[Choice],
    ) -> Result<WordPreview> {
        self.pending = None;
        if choices.len() > 12 {
            return Err(ComposeError::Layout.into());
        }
        let doc = self.text_view(file, charset)?;
        let mut notes = Vec::new();
        for ch in choices {
            let text = doc
                .content(ch.line)?
                .lines()
                .map(str::trim)
                .collect::<Vec<_>>()
                .join(" ");
            notes.push(Note {
                line: ch.line,
                role: ch.role,
                text,
            })
        }
        let meeting = Meeting::from_notes(title, &notes)?;
        let outline = Outline::minutes(&meeting)?;
        let data = compose_word(&outline, None)?;
        let ticket = self.prepare(file, "docx", data)?;
        Ok(WordPreview { ticket, outline })
    }
    fn docx(&self, file: usize) -> Result<Vec<u8>> {
        let source = self.sources.path(file)?;
        if !source
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("docx"))
        {
            return Err(Error::Selection);
        }
        Ok(self.sources.bytes(file, 12_000_000)?)
    }
    pub fn word_sections(&mut self, file: usize) -> Result<Vec<Section>> {
        self.pending = None;
        Ok(sections(&self.docx(file)?)?)
    }
    pub fn word_change(&mut self, file: usize, patch: &WordPatch) -> Result<Revision> {
        self.pending = None;
        let base = self.docx(file)?;
        let next = patch_paragraph(&base, patch)?;
        let ticket = self.prepare(file, "docx", next)?;
        Ok(Revision {
            ticket,
            before: patch.before.clone(),
            after: patch.after.clone(),
        })
    }
}
