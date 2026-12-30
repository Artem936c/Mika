//! Rebuild the exact disk-bound candidate with the same three-version merge
//! used by project_apply. An owner edit is never silently included in a prior
//! approval. A different plan and four new phases are required for the write.
use super::*;
use crate::document_probe::load_bytes;

pub(super) fn clear_editors(snapshot: &ProjectSnapshot, plan: &Plan) -> Result<(), Reason> {
    if plan
        .files
        .iter()
        .chain(&plan.configs)
        .any(|file| file.editor.is_some() || snapshot.editor_paired(file.id))
    {
        return Err(Reason::Conflict);
    }
    Ok(())
}

impl Prepared {
    pub(super) fn repair(mut self, issues: &[Finding], ids: &[usize]) -> Result<Self, Reason> {
        if ids.is_empty()
            || ids.len() > 16
            || ids.iter().collect::<BTreeSet<_>>().len() != ids.len()
        {
            return Err(Reason::Unapproved);
        }
        if let Some(setup) = &mut self.plan.setup {
            let verified = self.compiled.get().ok_or(Reason::Unapproved)?;
            setup.reuse = Some(verified.sha256.clone());
        }
        self.after = self.before.clone();
        for &id in ids {
            let fix = issues
                .iter()
                .find(|issue| issue.id == id)
                .and_then(|issue| issue.proposed.clone())
                .ok_or(Reason::Unapproved)?;
            let file = self
                .after
                .iter_mut()
                .find(|file| file.meta.id == id)
                .ok_or(Reason::Changed)?;
            *file = file.amend(&fix)?;
            if file.meta.sha256 != fix.next {
                return Err(Reason::Changed);
            }
            self.plan.changes.push(fix);
        }
        self.expected = issues.to_owned();
        self.plan.action = Action::Repair;
        self.plan.phases = Phase::ALL.to_vec();
        self.plan.after = Some(source::version(&self.plan, &self.after)?);
        self.plan.ticket = new_ticket()?;
        self.refresh_types()?;
        self.created = Instant::now();
        Ok(self)
    }

    pub(super) fn transfer(mut self, snapshot: &ProjectSnapshot) -> Result<Self, Reason> {
        clear_editors(snapshot, &self.plan)?;
        if self.plan.action != Action::Repair || self.plan.changes.is_empty() {
            return Err(Reason::Unapproved);
        }
        let mut actual = current_overview(self.scope.clone())?;
        let root = self.plan.root;
        let current_hash = original(&actual, root).ok_or(Reason::Changed)?;
        let mut baseline = actual.clone();
        for change in &mut self.plan.changes {
            let file = self
                .before
                .iter_mut()
                .find(|f| f.meta.id == change.id)
                .ok_or(Reason::Outside)?;
            let updated = self
                .after
                .iter_mut()
                .find(|f| f.meta.id == change.id)
                .ok_or(Reason::Outside)?;
            let entry = |f: &&mut crate::project_snapshot::FileRecord| {
                f.root == root && f.path == file.meta.path
            };
            let base = baseline
                .files
                .iter_mut()
                .find(entry)
                .ok_or(Reason::Changed)?;
            let now = actual.files.iter_mut().find(entry).ok_or(Reason::Changed)?;
            let path = write::target(&self.scope, root, &file.meta.path)?;
            let bytes = load_bytes(&path, MAX_SOURCE as u64)?;
            let selected = plan_apply(&file.raw, &bytes, &updated.raw)?;
            if now
                .disk
                .as_ref()
                .is_none_or(|v| v.sha256 != selected.before)
            {
                return Err(Reason::Changed);
            }
            base.disk = Some(filters::inspect(&file.raw)?);
            now.disk = Some(filters::inspect(&selected.bytes)?);
            if selected.merged {
                *file = file.changed(bytes)?;
                *updated = updated.changed(selected.bytes)?;
                let text = file.text.replace("\r\n", "\n").replace('\r', "\n");
                let mut positions = text
                    .split('\n')
                    .enumerate()
                    .filter(|(_, line)| *line == change.before);
                let line = positions.next().ok_or(Reason::Conflict)?.0 + 1;
                if positions.next().is_some() {
                    return Err(Reason::Conflict);
                }
                let expected = self
                    .expected
                    .iter_mut()
                    .find(|e| e.id == change.id)
                    .ok_or(Reason::Conflict)?;
                let reported = expected.error.line.ok_or(Reason::Conflict)?;
                let delta = reported.checked_sub(change.line).ok_or(Reason::Conflict)?;
                expected.error.line = Some(line.checked_add(delta).ok_or(Reason::Conflict)?);
                let fresh = correction(file, &expected.error).ok_or(Reason::Conflict)?;
                if fresh.next != updated.meta.sha256 || fresh.after != change.after {
                    return Err(Reason::Conflict);
                }
                expected.proposed = Some(fresh.clone());
                *change = Correction {
                    merged: true,
                    ..fresh
                };
            }
        }
        // Replacing only our selected bytes with their original values must
        // reproduce the old checkout, including its HEAD and staged index.
        if original(&baseline, root).as_ref() != Some(&self.identity) {
            return Err(Reason::Changed);
        }
        self.plan.files = self.before.iter().map(|file| file.meta.clone()).collect();
        self.plan.version = source::version(&self.plan, &self.before)?;
        self.plan.after = Some(source::version(&self.plan, &self.after)?);
        self.plan.action = Action::Transfer;
        self.plan.ticket = new_ticket()?;
        self.identity = current_hash;
        self.installed = Some(original(&actual, root).ok_or(Reason::Changed)?);
        self.refresh_types()?;
        self.created = Instant::now();
        Ok(self)
    }

    pub(super) fn install(
        &self,
        snapshot: &ProjectSnapshot,
        stop: &impl Fn() -> bool,
    ) -> Result<write::Undo, Reason> {
        clear_editors(snapshot, &self.plan)?;
        if self.plan.action != Action::Transfer
            || self.installed.is_none()
            || !self.current()
            || !self.runtime.unchanged()
        {
            return Err(Reason::Changed);
        }
        let edits = self
            .plan
            .changes
            .iter()
            .map(|change| {
                let old = self
                    .before
                    .iter()
                    .find(|src| src.meta.id == change.id)
                    .ok_or(Reason::Changed)?;
                let new = self
                    .after
                    .iter()
                    .find(|src| src.meta.id == change.id)
                    .ok_or(Reason::Changed)?;
                if change.previous != old.meta.sha256 || change.next != new.meta.sha256 {
                    return Err(Reason::Changed);
                }
                Ok(Edit {
                    path: old.meta.path.clone(),
                    before: Some((*old.raw).clone()),
                    after: (*new.raw).clone(),
                })
            })
            .collect::<Result<Vec<_>, Reason>>()?;
        let undo = write::apply(&self.scope, self.plan.root, &edits, |_| {
            if stop() {
                return Err(Reason::Revoked);
            }
            clear_editors(snapshot, &self.plan)
        })?;
        let exact = current_overview(self.scope.clone())
            .is_ok_and(|view| original(&view, self.plan.root) == self.installed);
        if !exact || stop() {
            undo.rollback()?;
            return Err(if stop() {
                Reason::Revoked
            } else {
                Reason::Changed
            });
        }
        Ok(undo)
    }
}
