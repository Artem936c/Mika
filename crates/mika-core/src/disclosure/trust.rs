//! Persist only the exact origin labels shown on the local card. No URL
//! paths, contents, tool arguments, or personal source grants are stored.
use super::*;
use crate::storage::Db;
use rusqlite::OptionalExtension;

const ROUTINE: [&str; 3] = ["get_time", "settings_get", "volume"];

impl Disclosure {
    pub fn with_trust_store(mut self, db: Arc<Db>) -> Self {
        let loaded = db.with(|c| {
            c.execute_batch(
                "CREATE TABLE IF NOT EXISTS chat_trust (
                id INTEGER PRIMARY KEY CHECK(id=1),
                chat TEXT NOT NULL,
                speech TEXT
            )",
            )?;
            c.query_row("SELECT chat,speech FROM chat_trust WHERE id=1", [], |r| {
                Ok(ChatRoutes {
                    chat: r.get(0)?,
                    speech: r.get(1)?,
                })
            })
            .optional()
        });
        match loaded {
            Ok(value) => {
                self.state.lock().trusted = value;
                self.store = Some(db);
            }
            Err(_) => log::warn!("cannot read chat trust, using temporary permissions"),
        }
        self
    }

    pub(super) fn clear_saved(&self) -> Result<(), String> {
        if let Some(db) = &self.store {
            db.with(|c| c.execute("DELETE FROM chat_trust", []))
                .map_err(|_| crate::i18n::tr("confirm.forgetError"))?;
        }
        Ok(())
    }

    pub(super) fn save_trust(&self, routes: &ChatRoutes) -> Result<(), String> {
        self.store
            .as_ref()
            .ok_or(BLOCKED)?
            .with(|c| {
                c.execute(
                    "INSERT OR REPLACE INTO chat_trust (id,chat,speech) VALUES (1,?1,?2)",
                    rusqlite::params![routes.chat, routes.speech],
                )
            })
            .map_err(|_| crate::i18n::tr("confirm.trustError"))?;
        Ok(())
    }

    /// Never make an omitted or previously refused part of a bundle permanent.
    pub(super) fn rememberable(
        &self,
        provider: &str,
        extras: &[(String, Need)],
    ) -> Option<ChatRoutes> {
        self.store.as_ref()?;
        if extras.is_empty() {
            return None;
        }
        let routes = self.routes.as_ref()?()?;
        if provider != routes.chat || extras != routes.extras() {
            return None;
        }
        Some(routes)
    }

    /// Only an active chat request opens the next conversation. A speculative
    /// task or a standalone upload cannot reactivate saved permissions.
    pub(super) fn restore_chat(&self, provider: &str, needs: &[Need], generation: u64) {
        let Some(confirms) = self.confirms.as_ref() else {
            return;
        };
        if confirms.mode() != crate::confirm::ConfirmationMode::Minimum
            || !needs.contains(&Need::text(Source::Conversation))
        {
            return;
        }
        let Some(routes) = self.routes.as_ref().and_then(|resolve| resolve()) else {
            return;
        };
        let mut state = self.state.lock();
        if state.conversation != generation || state.blocked || routes.chat != provider {
            return;
        }
        let Some(saved) = state.trusted.as_ref().filter(|s| s.chat == provider) else {
            return;
        };
        let mut active = saved.clone();
        if active.speech != routes.speech {
            active.speech = None;
        }
        let key = (active.chat.clone(), Need::text(Source::Conversation));
        if state.denied.contains(&key) {
            return;
        }
        for (provider, need) in std::iter::once(key).chain(active.extras()) {
            if state
                .denied
                .iter()
                .any(|(p, n)| p == &provider && n == &need)
                || state
                    .grants
                    .iter()
                    .any(|g| g.provider == provider && g.need == need)
            {
                continue;
            }
            let revoked = state.revoked.clone();
            state.grants.push(CloudGrant {
                conversation: generation,
                provider,
                need,
                revoked,
            });
        }
    }
}

impl ChatRoutes {
    pub(super) fn extras(&self) -> Vec<(String, Need)> {
        let mut entries: Vec<_> = ROUTINE
            .into_iter()
            .map(|name| (self.chat.clone(), Need::text(Source::Tool(name.into()))))
            .collect();
        entries.push((self.chat.clone(), Need::text(Source::ActionStatus)));
        if let Some(dest) = &self.speech {
            entries.push((dest.clone(), Need::text(Source::Speech)));
        }
        entries
    }
}
