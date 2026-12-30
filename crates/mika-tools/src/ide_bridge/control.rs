//! One owner serializes refresh, reveal and transfer. No queued action can
//! change the active document or supply executable text.
use super::*;
use crate::project_debug::DebugRun;
use mika_core::ide_session::{IdeSession, Operation};
use wire::{random_id, Instruction, Wire};

pub(super) trait Evidence: Send + Sync {
    fn verified(&self, target: &Target) -> Option<String>;
    fn current(&self, target: &Target, hash: &str) -> bool;
}

impl Evidence for ProjectReviews {
    fn verified(&self, target: &Target) -> Option<String> {
        self.verified_text(target.key, target.file, &target.base.sha256)
    }
    fn current(&self, target: &Target, hash: &str) -> bool {
        self.verified_change(target.key, target.file, &target.base.sha256, hash)
    }
}

struct Connection {
    wire: Wire,
    target: Target,
    session: IdeSession,
    observed: Observed,
    stale: bool,
    debug: Option<DebugRun>,
    evidence: Box<dyn Evidence>,
    reviews: ProjectReviews,
    mutation: Arc<AtomicBool>,
    lease: Arc<AtomicBool>,
}

impl Connection {
    fn status(&self) -> Status {
        if self.stale {
            Status::empty(Phase::Changed)
        } else {
            let mut view = self.observed.view.clone();
            view.debug = self.debug.as_ref().map(DebugRun::view);
            Status {
                phase: Phase::Active,
                view: Some(view),
                reason: None,
            }
        }
    }

    fn changed(&mut self) {
        self.stale = true;
        self.observed.view.proposal = None;
        self.debug = None;
    }

    async fn pulse(&mut self) -> Result<(), Failure> {
        let (doc, _) = self.wire.exchange(&self.target, Instruction::Ping).await?;
        if doc.dirty {
            self.lease.store(true, Ordering::Release);
        }
        let stamp = self.target.scope.owner();
        if !self.session.permits(stamp, &doc, Operation::Refresh) {
            return Err(Failure::WrongEditor);
        }
        if !self.session.permits(stamp, &doc, Operation::Inspect) {
            self.changed();
        }
        Ok(())
    }

    /// Recheck the editor and disk immediately before any user action. A read
    /// may accept a new version. An existing proposal cannot migrate to it.
    async fn read(&mut self, refresh: bool) -> Result<(), Failure> {
        if self.stale && !refresh {
            return Err(Failure::Changed);
        }
        self.target.check_disk()?;
        let (doc, data) = self.wire.exchange(&self.target, Instruction::Read).await?;
        if doc.dirty {
            self.lease.store(true, Ordering::Release);
        }
        let owner = self.target.scope.owner();
        if !self.session.permits(owner, &doc, Operation::Refresh) {
            return Err(Failure::WrongEditor);
        }
        let next = Observed::read(&self.target, doc.clone(), data)?;
        if doc.version == self.session.document().version && next.text != self.observed.text {
            return Err(Failure::Invalid);
        }
        let unchanged = self.session.permits(owner, &doc, Operation::Inspect)
            && next.view.paused_line == self.observed.view.paused_line;
        if refresh {
            if !unchanged {
                self.debug = None;
            }
            if !self.session.accept(owner, &doc, Operation::Refresh) {
                return Err(Failure::Revoked);
            }
            self.observed = next;
            self.stale = false;
        } else if !unchanged {
            return Err(Failure::Changed);
        }
        Ok(())
    }

    fn offer(&self) -> Result<Proposal, Failure> {
        let view = &self.observed.view;
        if view.truncated
            || self.target.editor.is_some()
            || self.target.base != self.target.disk
            || !self
                .session
                .permits(self.target.scope.owner(), &view.document, Operation::Edit)
        {
            return Err(Failure::Restricted);
        }
        let raw = self
            .evidence
            .verified(&self.target)
            .ok_or(Failure::Unverified)?;
        let (_, candidate) = self.target.encode(&raw)?;
        let text = &self.observed.text;
        let normalized = if text.contains('\r') {
            raw
        } else {
            raw.replace("\r\n", "\n")
        };
        let after = replacement(text, view.document.selection, &normalized)?;
        if !self.evidence.current(&self.target, &candidate.sha256) {
            return Err(Failure::Unverified);
        }
        Ok(Proposal {
            id: random_id()?,
            before: view.selected.clone(),
            after: after.to_owned(),
            old_hash: self.target.base.sha256.clone(),
            new_hash: candidate.sha256,
        })
    }

    async fn apply(&mut self, id: &str) -> Result<(), Failure> {
        let proposal = self
            .observed
            .view
            .proposal
            .take()
            .filter(|p| p.id == id)
            .ok_or(Failure::Unverified)?;
        let current = self.offer()?;
        if proposal.old_hash != current.old_hash
            || proposal.new_hash != current.new_hash
            || proposal.before != current.before
            || proposal.after != current.after
        {
            return Err(Failure::Changed);
        }
        self.target.check_disk()?;
        let expected = self.session.document();
        // Losing the reply cannot make this file safe to overwrite on disk.
        self.lease.store(true, Ordering::Release);
        self.mutation.store(true, Ordering::Release);
        let (doc, data) = self
            .wire
            .exchange(
                &self.target,
                Instruction::Replace {
                    expected,
                    replacement: &proposal.after,
                },
            )
            .await
            .map_err(|_| Failure::Unknown)?;
        let after =
            Observed::read(&self.target, doc.clone(), data).map_err(|_| Failure::Unknown)?;
        let (_, version) = self
            .target
            .encode(&after.text)
            .map_err(|_| Failure::Unknown)?;
        let range = expected.selection;
        if version.sha256 != proposal.new_hash
            || !doc.dirty
            || replacement(&self.observed.text, range, &after.text).ok()
                != Some(proposal.after.as_str())
            || self.target.check_disk().is_err()
            || !self
                .session
                .accept(self.target.scope.owner(), &doc, Operation::Edit)
        {
            return Err(Failure::Unknown);
        }
        self.mutation.store(false, Ordering::Release);
        self.observed = after;
        Ok(())
    }

    async fn run(&mut self, action: Action) -> Result<Outcome, Failure> {
        if !matches!(action, Action::StopDebug { .. }) {
            self.read(matches!(action, Action::Read)).await?;
        }
        if matches!(
            action,
            Action::Import | Action::Offer | Action::Apply { .. } | Action::PrepareDebug
        ) && self.debug.as_ref().is_some_and(DebugRun::busy)
        {
            return Err(Failure::Busy);
        }
        let mut report = None;
        match action {
            Action::Read => {}
            Action::Reveal { line } => {
                let owner = self.target.scope.owner();
                let expected = self.session.document();
                if !(1..=self.observed.view.line_count).contains(&line)
                    || !self.session.permits(owner, expected, Operation::Reveal)
                {
                    return Err(Failure::Unsupported);
                }
                let (doc, _) = self
                    .wire
                    .exchange(&self.target, Instruction::Reveal { expected, line })
                    .await?;
                if !self.session.accept(owner, &doc, Operation::Reveal) {
                    return Err(Failure::Changed);
                }
            }
            Action::Import => {
                let doc = self.session.document();
                if !doc.dirty {
                    return Err(Failure::Restricted);
                }
                let copy =
                    self.reviews
                        .adopt_ide(&self.target, doc.version, &self.observed.text)?;
                self.target
                    .base
                    .clone_from(&copy.files[self.target.file].active);
                self.target.editor = Some(doc.version);
                self.observed.view.proposal = None;
                report = Some(copy);
            }
            Action::PrepareDebug => {
                if !self.observed.view.debug_possible || self.observed.view.proposal.is_some() {
                    return Err(Failure::Restricted);
                }
                let run = DebugRun::prepare(
                    self.reviews.clone(),
                    self.target.clone(),
                    self.session.document().clone(),
                    random_id()?,
                )
                .ok_or(Failure::Unverified)?;
                self.debug = Some(run);
            }
            Action::StartDebug { id } => {
                if !self
                    .debug
                    .as_ref()
                    .is_some_and(|run| run.start(&id, self.session.document()))
                {
                    return Err(Failure::Unverified);
                }
            }
            Action::StepDebug { id, step } => {
                if !self
                    .debug
                    .as_ref()
                    .is_some_and(|run| run.step(&id, step, self.session.document()))
                {
                    return Err(Failure::Unverified);
                }
            }
            Action::StopDebug { id } => {
                if !self.debug.as_ref().is_some_and(|run| run.stop(&id)) {
                    return Err(Failure::Unverified);
                }
            }
            Action::Offer => {
                self.observed.view.proposal = Some(self.offer()?);
                self.debug = None;
            }
            Action::Apply { proposal } => self.apply(&proposal).await?,
        }
        Ok(Outcome {
            status: self.status(),
            report,
        })
    }
}

pub(super) struct Broker {
    pub target: Target,
    pub evidence: Box<dyn Evidence>,
    pub reviews: ProjectReviews,
    pub mutation: Arc<AtomicBool>,
    pub lease: Arc<AtomicBool>,
    pub state: watch::Sender<Status>,
    pub calls: mpsc::Receiver<Call>,
}

impl Broker {
    pub async fn serve(mut self, pending: wire::Pending) -> Result<(), Failure> {
        let mut wire = pending.accept().await?;
        let target = self.target;
        target.check_disk()?;
        let (doc, data) = wire.exchange(&target, Instruction::Read).await?;
        let session = IdeSession::start(
            target.scope.clone(),
            &target.root,
            &target.path,
            doc.clone(),
        )
        .ok_or(Failure::WrongEditor)?;
        if doc.dirty {
            self.lease.store(true, Ordering::Release);
        }
        let observed = Observed::read(&target, doc, data)?;
        let mut link = Connection {
            wire,
            session,
            target,
            observed,
            stale: false,
            debug: None,
            reviews: self.reviews,
            evidence: self.evidence,
            mutation: self.mutation,
            lease: self.lease,
        };
        self.state.send_replace(link.status());
        let mut heartbeat = tokio::time::interval(Duration::from_millis(900));
        heartbeat.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        loop {
            tokio::select! {
                call = self.calls.recv() => {
                    let Some(call) = call else { return Ok(()); };
                    if call.answer.is_closed() { continue; }
                    let answer = link.run(call.action).await;
                    if let Err(error) = &answer {
                        match error {
                            Failure::Changed => link.changed(),
                            Failure::Restricted | Failure::Unsupported | Failure::Unverified | Failure::Busy => {}
                            _ => {
                                let _ = call.answer.send(Err(*error));
                                return Err(*error);
                            }
                        }
                    }
                    self.state.send_replace(link.status());
                    let _ = call.answer.send(answer);
                }
                _ = heartbeat.tick() => {
                    let before = link.stale;
                    link.pulse().await?;
                    let previous = self.state.borrow().view.as_ref()
                        .and_then(|view|view.debug.as_ref()).map(|trace|trace.phase);
                    let next = link.debug.as_ref().map(|run|run.view().phase);
                    if before != link.stale || previous != next {
                        self.state.send_replace(link.status());
                    }
                }
            }
        }
    }
}
