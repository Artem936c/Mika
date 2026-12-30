use super::*;

impl<B: Bridge> Session<B> {
    pub(super) fn insert(
        &mut self,
        accept_autosave: bool,
        active: &dyn Fn() -> Result<()>,
    ) -> Result<()> {
        if self.view.autosave != State::No && !accept_autosave {
            return Err(Error::Autosave);
        }
        let draft = self.draft.as_ref().ok_or(Error::Stale)?;
        // Check the live version here as well as inside the adapter.
        // A lost object cannot be replaced with an adapter's cached state.
        match self.bridge.read() {
            Ok(now) if !self.original.same_target(&now) => {
                self.detached(Error::Unavailable);
                return Ok(());
            }
            Ok(now) if draft.patch.applies_to(&now) => {}
            Ok(_) | Err(Error::Manual) => {
                self.pause();
                return Ok(());
            }
            Err(e) => {
                self.detached(e);
                return Ok(());
            }
        }
        active()?;
        let mut sent = false;
        let result = self.bridge.write(&draft.patch.change, &mut |now, seal| {
            if sent {
                return Err(Error::Stale);
            }
            if !self.original.same_target(now) {
                return Err(Error::Unavailable);
            }
            if !draft.patch.applies_to(now) || seal != &draft.seal {
                return Err(Error::Manual);
            }
            active()?;
            sent = true;
            Ok(())
        });
        if !sent {
            match result {
                Err(Error::Stopped) => return Err(Error::Stopped),
                Err(Error::Manual) => self.pause(),
                Err(e) => self.detached(e),
                Ok(()) => self.detached(Error::Unavailable),
            }
            return Ok(());
        }
        // A late error may mean that the editor wrote successfully but
        // did not return a reply. Never dispatch a second replacement.
        self.view.stage = Stage::Unverified;
        self.view.reason = result.err();
        match active() {
            Ok(()) => self.verify(),
            Err(Error::Manual) => Ok(()),
            Err(e) => Err(e),
        }
    }
    pub(super) fn verify(&mut self) -> Result<()> {
        let draft = self.draft.as_ref().ok_or(Error::Stale)?;
        let Ok(now) = self.bridge.read() else {
            return Ok(());
        };
        if !draft.patch.verifies(&now) {
            return Ok(());
        }
        let inverse = draft.patch.inverse();
        let Ok(seal) = self.bridge.inspect(inverse.range) else {
            return Ok(());
        };
        if seal != draft.seal {
            return Ok(());
        }
        if !self
            .bridge
            .read()
            .is_ok_and(|fresh| draft.patch.verifies(&fresh))
        {
            return Ok(());
        }
        self.view.reason = None;
        self.view.context(&now, inverse.range);
        self.view.stage = if self.view.undo {
            Stage::Undone
        } else {
            self.inverse = Some(Plan {
                base: now,
                intended: inverse,
                undo_seal: Some(seal),
            });
            Stage::Applied
        };
        self.plan = None;
        // Live releases the verification draft after the input monitor
        // has closed. A late pause still needs it for a fresh read.
        Ok(())
    }
}
