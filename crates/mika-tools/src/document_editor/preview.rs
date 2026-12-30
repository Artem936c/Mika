use super::*;

impl View {
    pub(super) fn context(&mut self, version: &Version, range: Span) {
        let Some(value) = range.slice(&version.text) else {
            return;
        };
        let offset = version
            .text
            .chars()
            .scan(0usize, |n, c| {
                *n += c.len_utf16();
                (*n <= range.start).then_some(c.len_utf8())
            })
            .sum::<usize>();
        let clean = |ch: &char| !ch.is_control();
        self.prefix = version.text[..offset]
            .chars()
            .rev()
            .take_while(clean)
            .take(48)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.suffix = version.text[offset + value.len()..]
            .chars()
            .take_while(clean)
            .take(48)
            .collect();
        self.modified = version.modified;
        self.autosave = version.autosave;
        self.range = range;
    }
}

/// This text is for the conflict side-by-side only. Never use it to
/// authorize a replacement. Ambiguous surrounding edits get no guess.
fn changed_text(plan: &Plan, current: &Version) -> Option<String> {
    let mut around = plan.base.text.split(&plan.intended.before);
    let prefix = around.next()?;
    let suffix = around.next()?;
    if around.next().is_some() {
        return None;
    }
    let now = current
        .text
        .strip_prefix(prefix)
        .and_then(|part| part.strip_suffix(suffix))
        .or_else(|| {
            // A nearby note can also have changed. Only display a whole
            // numbered clause with a unique label in both versions.
            let before = &plan.intended.before;
            let number = before.split_whitespace().next()?;
            if !number.contains('.')
                || number
                    .split('.')
                    .any(|n| n.is_empty() || !n.bytes().all(|b| b.is_ascii_digit()))
                || unique_clause(&plan.base.text, number)? != before
            {
                return None;
            }
            unique_clause(&current.text, number)
        })?;
    if now.is_empty() {
        return Some(String::new());
    }
    simple(now).ok()?;
    Some(now.to_string())
}

fn unique_clause<'a>(text: &'a str, number: &str) -> Option<&'a str> {
    let mut lines = text
        .split(['\r', '\n'])
        .filter(|line| line.split_whitespace().next() == Some(number));
    let clause = lines.next()?;
    lines.next().is_none().then_some(clause)
}

impl<B: Bridge> Session<B> {
    pub(super) fn propose(&mut self, after: String) -> Result<()> {
        if self.view.undo || !matches!(self.view.stage, Stage::Ready | Stage::Review) {
            return Err(Error::Stale);
        }
        simple(&after)?;
        if !self.bridge.app().allows(&after) {
            return Err(Error::Invalid);
        }
        let mut anchor = self.original.clone();
        anchor.selection = Some(self.range);
        let intended = anchor.propose(&after).map_err(|_| Error::Invalid)?;
        self.begin(Plan {
            base: self.original.clone(),
            intended,
            undo_seal: None,
        });
        self.review(true)
    }

    pub(super) fn review(&mut self, first: bool) -> Result<()> {
        self.view.conflict = None;
        self.view.reason = None;
        self.view.current = None;
        self.view.rebased = false;
        let current = match self.bridge.read() {
            Ok(v) if self.original.same_target(&v) => v,
            Ok(_) => {
                self.detached(Error::Unavailable);
                return Ok(());
            }
            Err(e) => {
                self.detached(e);
                return Ok(());
            }
        };
        let plan = self.plan.as_ref().ok_or(Error::Stale)?;
        self.view.modified = current.modified;
        self.view.autosave = current.autosave;
        if first && plan.base != current {
            self.pause();
            return Ok(());
        }
        let patch = match preview_patch(&plan.base, &plan.intended, &current) {
            Ok(p) => p,
            Err(e) => {
                self.view.current = changed_text(plan, &current);
                self.view.conflict = Some(e);
                self.view.stage = Stage::Conflict;
                return Ok(());
            }
        };
        let seal = match self.bridge.inspect(patch.change.range) {
            Ok(s) => s,
            Err(e) => {
                self.detached(e);
                return Ok(());
            }
        };
        if plan
            .undo_seal
            .as_ref()
            .is_some_and(|s| s.attributes != seal.attributes)
        {
            self.view.current = Some(plan.intended.before.clone());
            self.view.conflict = Some(Conflict::Overlap);
            self.view.stage = Stage::Conflict;
            return Ok(());
        }
        self.view.place = seal.place;
        self.view.context(&current, patch.change.range);
        self.view.rebased = patch.rebased;
        if self.bridge.app() == App::Notepad && current.selection != Some(patch.change.range) {
            self.pause();
            self.view.reason = Some(Error::Reselect);
            return Ok(());
        }
        self.view.stage = Stage::Review;
        self.draft = Some(Draft { patch, seal });
        Ok(())
    }
}
