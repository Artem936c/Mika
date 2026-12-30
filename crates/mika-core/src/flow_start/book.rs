//! Machine-local bindings never live on a reusable FlowV1 or in a backup.
//! A new version or another explicit edit retires the old binding ID.
use super::*;
use rusqlite::{params, Connection, OptionalExtension};
use sha2::{Digest, Sha256};

const DDL: &str = "CREATE TABLE IF NOT EXISTS flow_bindings(
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id BETWEEN 1 AND 9007199254740991),
    family INTEGER NOT NULL UNIQUE,rev INTEGER NOT NULL,
    wall INTEGER NOT NULL,ms INTEGER NOT NULL,
    settings TEXT NOT NULL CHECK(length(CAST(settings AS BLOB))<=1024)
);
CREATE TABLE IF NOT EXISTS flow_events(
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id BETWEEN 1 AND 9007199254740991),
    binding INTEGER NOT NULL,stamp BLOB NOT NULL CHECK(length(stamp)=32),
    job INTEGER CHECK(job>0),at INTEGER NOT NULL,late INTEGER NOT NULL,
    state INTEGER NOT NULL CHECK(state IN(0,1,2,3)),
    UNIQUE(binding,stamp)
);
CREATE INDEX IF NOT EXISTS flow_suggestions ON flow_events(state,id);";
const TABLE: &str = "flow_bindings";
pub(crate) fn invalidate(c: &Connection, family: u64) -> rusqlite::Result<()> {
    if c.table_exists(None, TABLE)? {
        c.execute("DELETE FROM flow_events WHERE binding IN(SELECT id FROM flow_bindings WHERE family=?1)",[family])?;
        c.execute("DELETE FROM flow_bindings WHERE family=?1", [family])?;
    }
    Ok(())
}

fn latest(c: &Connection, v: Version) -> Result<bool> {
    if !v.valid() || !c.table_exists(None, "flow_revisions")? {
        return Ok(false);
    }
    let rev: Option<u32> = c.query_row(
        "SELECT MAX(revision) FROM flow_revisions WHERE family=?1",
        [v.id],
        |r| r.get(0),
    )?;
    Ok(rev == Some(v.revision))
}

impl Config {
    fn checked(mut self) -> Result<Self> {
        if self.schedule.is_some_and(|s| !s.valid())
            || self.shortcut.as_ref().is_some_and(|s| s.len() > 64)
            || self.enabled
                && !self.say
                && !self.widget
                && self.shortcut.is_none()
                && self.schedule.is_none()
                && self.job.is_none()
        {
            return Err(Error::Format);
        }
        if let Some(key) = &self.shortcut {
            self.shortcut = Some(hotkeys::combo(key).map_err(|_| Error::Format)?.to_string());
        }
        Ok(self)
    }
}

fn load(c: &Connection, id: Option<u64>) -> Result<Vec<Rule>> {
    if !c.table_exists(None, TABLE)? || !c.table_exists(None, "flow_revisions")? {
        return Ok(vec![]);
    }
    let mut q=c.prepare("SELECT b.id,b.family,b.rev,b.wall,b.ms,b.settings,f.body FROM flow_bindings b
        JOIN flow_revisions f ON b.family=f.family AND b.rev=f.revision
        WHERE (?1 IS NULL OR b.id=?1) AND b.rev=(SELECT MAX(revision) FROM flow_revisions WHERE family=b.family)
        AND length(CAST(f.body AS BLOB))<=65536 AND length(CAST(b.settings AS BLOB))<=1024
        ORDER BY b.id DESC LIMIT 65")?;
    let mut rows = q.query([id])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        let config: Config =
            serde_json::from_str(&r.get::<_, String>(5)?).map_err(|_| Error::Storage)?;
        let def: crate::flow::FlowV1 =
            serde_json::from_str(&r.get::<_, String>(6)?).map_err(|_| Error::Stale)?;
        let v = Version {
            id: r.get(1)?,
            revision: r.get(2)?,
        };
        if !v.valid() || crate::flow::validate_flow(&def).is_err() {
            return Err(Error::Stale);
        }
        out.push(Rule {
            id: r.get(0)?,
            version: v,
            name: def.name,
            phrase: def.phrase,
            config: config.checked()?,
            armed: Clock {
                wall: r.get(3)?,
                ms: r.get(4)?,
            },
        })
    }
    if out.len() > 64 {
        return Err(Error::Limit);
    }
    Ok(out)
}

pub struct Book<'a>(&'a Db);
impl<'a> Book<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self(db)
    }
    pub fn get(&self, v: Version) -> Result<Option<Rule>> {
        self.0.with_conn(|c| {
            if !latest(c, v)? {
                return Err(Error::Stale);
            }
            Ok(load(c, None)?.into_iter().find(|r| r.version == v))
        })
    }
    pub fn enabled(&self) -> Result<Vec<Rule>> {
        self.0.with_conn(|c| {
            Ok(load(c, None)?
                .into_iter()
                .filter(|r| r.config.enabled)
                .collect())
        })
    }
    pub fn binding(&self, id: u64) -> Result<Rule> {
        self.0.with_conn(|c| {
            load(c, Some(id))?
                .pop()
                .filter(|r| r.config.enabled)
                .ok_or(Error::Stale)
        })
    }
    pub fn save(
        &self,
        v: Version,
        previous: Option<u64>,
        config: Config,
        custom: &BTreeMap<String, String>,
        now: Clock,
    ) -> Result<Rule> {
        let config = config.checked()?;
        let flow = Library::new(self.0).read(v)?;
        if config.say && config.enabled && crate::quick::trimmed(&flow.phrase, &[]).is_empty() {
            return Err(Error::Format);
        }
        let settings = serde_json::to_string(&config).map_err(|_| Error::Format)?;
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            if !latest(&tx, v)? {
                return Err(Error::Stale);
            }
            tx.execute_batch(DDL)?;
            let rules = load(&tx, None)?;
            if rules.iter().find(|r| r.version == v).map(|r| r.id) != previous {
                return Err(Error::Stale);
            }
            if previous.is_none() && rules.len() >= 64 {
                return Err(Error::Limit);
            }
            if let Some(key) = config.shortcut.as_ref().filter(|_| config.enabled) {
                let combo = hotkeys::combo(key).map_err(|_| Error::Format)?;
                if hotkeys::owner(&combo, custom, "").is_some()
                    || hotkeys::owner(&combo, &BTreeMap::new(), "").is_some()
                    || rules.iter().any(|r| {
                        r.version != v
                            && r.config.enabled
                            && r.config.shortcut.as_ref() == Some(key)
                    })
                {
                    return Err(Error::Collision);
                }
            }
            invalidate(&tx, v.id)?;
            tx.execute(
                "INSERT INTO flow_bindings(family,rev,wall,ms,settings) VALUES(?1,?2,?3,?4,?5)",
                params![v.id, v.revision, now.wall, now.ms, settings],
            )?;
            let id = tx.last_insert_rowid() as u64;
            tx.commit()?;
            Ok(Rule {
                id,
                version: v,
                config,
                name: flow.name,
                phrase: flow.phrase,
                armed: now,
            })
        })
    }
    pub fn forget(&self, version: Version, id: u64) -> Result<()> {
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            if !latest(&tx, version)? || !load(&tx, Some(id))?.iter().any(|r| r.version == version)
            {
                return Err(Error::Stale);
            }
            invalidate(&tx, version.id)?;
            tx.commit()?;
            Ok(())
        })
    }
    pub fn words(&self, source: Origin, text: &str, names: &[&str]) -> Result<Option<Vec<Rule>>> {
        if !matches!(source, Origin::Voice | Origin::Chat) {
            return Err(Error::Blocked);
        }
        if text.len() > 640 {
            return Ok(None);
        }
        let words = crate::quick::trimmed(text, names);
        let [a, b, phrase @ ..] = &words[..] else {
            return Ok(None);
        };
        if !matches!(
            (a.as_str(), b.as_str()),
            ("запусти", "команду") | ("run", "command")
        ) {
            return Ok(None);
        }
        if text.to_lowercase().contains("[unk]") || phrase.is_empty() {
            return Ok(Some(vec![]));
        }
        Ok(Some(
            self.enabled()?
                .into_iter()
                .filter(|r| r.config.say && crate::quick::trimmed(&r.phrase, &[]) == phrase)
                .collect(),
        ))
    }
    pub fn manual(&self, id: u64, source: Origin) -> Result<Rule> {
        let r = self.binding(id)?;
        if !match source {
            Origin::Voice | Origin::Chat => r.config.say,
            Origin::Shortcut => r.config.shortcut.is_some(),
            Origin::Widget => r.config.widget,
            _ => false,
        } {
            return Err(Error::Blocked);
        }
        Ok(r)
    }

    /// Only native completion events and local calendar slots can enter
    /// this table. An occurrence is consumed transactionally before dispatch.
    pub fn receive(&self, signal: &Signal, permit: Option<&Permit>) -> Result<Route> {
        let mut h = Sha256::new();
        let job = match &signal.signal {
            Target::Clock(minute) => {
                h.update(b"clock");
                h.update(minute.to_le_bytes());
                None
            }
            Target::Job { job, run } => {
                h.update(b"job");
                h.update(job.to_le_bytes());
                h.update(run.as_bytes());
                Some(*job)
            }
        };
        let stamp: [u8; 32] = h.finalize().into();
        let result = route_start(signal, permit);
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            if !tx.table_exists(None, TABLE)? || !latest(&tx, signal.version)? {
                return Err(Error::Stale);
            }
            let id: Option<u64> = tx
                .query_row(
                    "SELECT id FROM flow_bindings WHERE family=?1 AND rev=?2",
                    params![signal.version.id, signal.version.revision],
                    |r| r.get(0),
                )
                .optional()?;
            if id != Some(signal.rule) {
                return Err(Error::Stale);
            }
            let seen: bool = tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM flow_events WHERE binding=?1 AND stamp=?2)",
                params![signal.rule, &stamp],
                |r| r.get(0),
            )?;
            if seen {
                return Ok(Route::Duplicate);
            }
            let state = if result == Route::Run { 3 } else { 0 };
            let count = tx.execute(
                "INSERT INTO flow_events(binding,stamp,job,at,late,state)
                 VALUES(?1,?2,?3,?4,?5,?6) ON CONFLICT(binding,stamp) DO NOTHING",
                params![signal.rule, &stamp, job, signal.at, signal.late, state],
            )?;
            tx.commit()?;
            Ok(if count == 0 { Route::Duplicate } else { result })
        })
    }
    pub fn offers(&self) -> Result<Vec<Offer>> {
        self.0.with_conn(|c| {
            if !c.table_exists(None, TABLE)? {
                return Ok(vec![]);
            }
            let rules = load(c, None)?;
            let mut q = c.prepare(
                "SELECT id,binding,at,late,job FROM flow_events
                 WHERE state=0 ORDER BY id DESC LIMIT 48",
            )?;
            let mut rows = q.query([])?;
            let mut out = vec![];
            while let Some(r) = rows.next()? {
                let id = r.get::<_, u64>(1)?;
                if let Some(rule) = rules.iter().find(|v| v.config.enabled && v.id == id) {
                    let job: Option<u64> = r.get(4)?;
                    out.push(Offer {
                        id: r.get(0)?,
                        rule: rule.clone(),
                        origin: if job.is_some() {
                            Origin::Job
                        } else {
                            Origin::Clock
                        },
                        at: r.get(2)?,
                        late: r.get(3)?,
                        job,
                    });
                }
            }
            Ok(out)
        })
    }
    /// Only an explicit manual button can resolve an offer. Never reuse
    /// the job arguments, window scope or lifetime of a previous turn.
    pub fn resolve(&self, id: u64, accept: bool) -> Result<Offer> {
        let hit = self
            .offers()?
            .into_iter()
            .find(|v| v.id == id)
            .ok_or(Error::Stale)?;
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            if !latest(&tx, hit.rule.version)?
                || tx.execute(
                    "UPDATE flow_events SET state=?1
                WHERE id=?2 AND binding=?3 AND state=0",
                    params![if accept { 1 } else { 2 }, id, hit.rule.id],
                )? != 1
            {
                return Err(Error::Stale);
            }
            tx.commit()?;
            Ok(hit)
        })
    }
}
