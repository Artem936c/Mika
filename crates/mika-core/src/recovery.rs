//! Restart-safe record of a reviewed publication. It is impossible to obtain
//! a write handle from a summary or recover an earlier run's grants.
use crate::{flow::Version, storage::Db};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
#[cfg(test)]
mod tests;
type Result<T> = std::result::Result<T, Error>;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Storage,
    Stale,
    CheckFirst,
    Invalid,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Error {
        Error::Storage
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
#[repr(i64)]
pub enum State {
    Prepared = 0,
    Started = 1,
    Confirmed = 2,
    Unknown = 3,
    NotDone = 4,
}
impl State {
    fn read(n: i64) -> Result<Self> {
        match n {
            0 => Ok(Self::Prepared),
            1 => Ok(Self::Started),
            2 => Ok(Self::Confirmed),
            3 => Ok(Self::Unknown),
            4 => Ok(Self::NotDone),
            _ => Err(Error::Invalid),
        }
    }
}
#[derive(Serialize)]
pub struct SavedRun {
    pub id: u64,
    pub at: i64,
    pub version: Option<Version>,
    pub current: bool,
    pub state: State,
    pub extra: bool,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Evidence {
    pub folder: [u8; 32],
    pub content: [u8; 32],
}
#[derive(Clone, Copy)]
pub struct Intent {
    pub version: Option<Version>,
    pub source: [u8; 32],
    pub base: [u8; 32],
    pub expected: Evidence,
    pub extra: bool,
}
pub struct Receipts<'a>(&'a Db);
pub struct Prepared<'a> {
    db: &'a Db,
    id: u64,
    plan: Intent,
}
pub struct Attempt<'a>(Prepared<'a>, bool);
const TABLE: &str = "bundle_attempts";
const INIT:&str="CREATE TABLE IF NOT EXISTS bundle_attempts(
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id BETWEEN 1 AND 9007199254740991),
    at INTEGER NOT NULL, state INTEGER NOT NULL CHECK(state BETWEEN 0 AND 4),
    family INTEGER, revision INTEGER, extra INTEGER NOT NULL CHECK(extra IN(0,1)),
    src BLOB NOT NULL CHECK(length(src)=32), base BLOB NOT NULL CHECK(length(base)=32),
    target BLOB NOT NULL CHECK(length(target)=32), content BLOB NOT NULL CHECK(length(content)=32),
    CHECK((family IS NULL)=(revision IS NULL))
);
CREATE UNIQUE INDEX IF NOT EXISTS bundle_pending_target ON bundle_attempts(target) WHERE state IN(1,3);
CREATE UNIQUE INDEX IF NOT EXISTS bundle_pending_group ON bundle_attempts(base) WHERE state IN(1,3);";

pub(crate) fn recover(c: &Connection) -> rusqlite::Result<()> {
    if c.table_exists(None, TABLE)? {
        // A process can die between promotion and the final database commit.
        c.execute("UPDATE bundle_attempts SET state=3 WHERE state=1", [])?;
    }
    Ok(())
}

fn current(c: &Connection, version: Option<Version>) -> Result<bool> {
    let Some(v) = version else { return Ok(true) };
    if !v.valid() || !c.table_exists(None, "flow_revisions")? {
        return Ok(false);
    }
    let latest: Option<u32> = c.query_row(
        "SELECT MAX(revision) FROM flow_revisions WHERE family=?1",
        [v.id],
        |r| r.get(0),
    )?;
    Ok(latest == Some(v.revision))
}
fn allow(c: &Connection, p: &Intent) -> Result<()> {
    if !current(c, p.version)? {
        return Err(Error::Stale);
    }
    // A numbered export must not sidestep the missing acknowledgement of
    // its original. Check both the logical group and final destination.
    if c.query_row(
        "SELECT EXISTS(SELECT 1 FROM bundle_attempts
        WHERE state IN(1,3) AND (base=?1 OR target=?2))",
        params![p.base, p.expected.folder],
        |r| r.get::<_, bool>(0),
    )? {
        return Err(Error::CheckFirst);
    }
    Ok(())
}

impl<'a> Receipts<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self(db)
    }
    pub fn prepare(&self, plan: Intent) -> Result<Prepared<'a>> {
        self.0.with_conn(|c|{
            let tx=c.unchecked_transaction()?;
            tx.execute_batch(INIT)?;
            allow(&tx,&plan)?;
            tx.execute("INSERT INTO bundle_attempts(at,state,family,revision,extra,src,base,target,content)
                VALUES(?1,0,?2,?3,?4,?5,?6,?7,?8)",
                params![chrono::Utc::now().timestamp_millis(),plan.version.map(|v|v.id),
                    plan.version.map(|v|v.revision),plan.extra,plan.source,plan.base,plan.expected.folder,plan.expected.content])?;
            let id=tx.last_insert_rowid() as u64;
            tx.commit()?;
            Ok(Prepared{db:self.0,id,plan})
        })
    }
    /// Compare an opaque native path before any content read.
    pub fn expects(&self, id: u64, target: [u8; 32]) -> Result<bool> {
        self.0.with_conn(|c| {
            if !c.table_exists(None, TABLE)? {
                return Err(Error::Stale);
            }
            let same: Option<bool> = c
                .query_row(
                    "SELECT target=?2 FROM bundle_attempts
                WHERE id=?1 AND state IN(2,3)",
                    params![id, target],
                    |r| r.get(0),
                )
                .optional()?;
            same.ok_or(Error::Stale)
        })
    }
    /// A fresh command may discover its exact output already in place.
    pub fn reused(&self, actual: Evidence) -> Result<()> {
        self.0.with_conn(|c| {
            if !c.table_exists(None, TABLE)? {
                return Ok(());
            }
            c.execute(
                "UPDATE bundle_attempts SET state=2 WHERE state=3 AND target=?1 AND content=?2",
                params![actual.folder, actual.content],
            )?;
            Ok(())
        })
    }
    pub fn rows(&self) -> Result<Vec<SavedRun>> {
        self.0.with_conn(|c| {
            if !c.table_exists(None, TABLE)? {
                return Ok(vec![]);
            }
            let mut stmt = c.prepare(
                "SELECT id,at,family,revision,extra,state FROM bundle_attempts
                ORDER BY (state IN(1,3)) DESC,id DESC LIMIT 64",
            )?;
            let mut rows = stmt.query([])?;
            let mut out = vec![];
            while let Some(r) = rows.next()? {
                let version = match (r.get::<_, Option<u64>>(2)?, r.get::<_, Option<u32>>(3)?) {
                    (None, None) => None,
                    (Some(id), Some(revision)) if (Version { id, revision }).valid() => {
                        Some(Version { id, revision })
                    }
                    _ => return Err(Error::Invalid),
                };
                out.push(SavedRun {
                    id: r.get(0)?,
                    at: r.get(1)?,
                    version,
                    extra: r.get(4)?,
                    state: State::read(r.get(5)?)?,
                    current: current(c, version)?,
                })
            }
            Ok(out)
        })
    }
    pub fn waiting_messages(&self) -> Result<u32> {
        self.0.with_conn(|c| {
            if !c.table_exists(None, "telegram_voice_attempt")? {
                return Ok(0);
            }
            Ok(c.query_row(
                "SELECT count(*) FROM telegram_voice_attempt WHERE state=0",
                [],
                |r| r.get(0),
            )?)
        })
    }

    /// Native code supplies an independently re-read destination. No text
    /// field, time stamp, file name or button can stand in for that proof.
    pub fn confirm(&self, id: u64, actual: Evidence) -> Result<bool> {
        self.0.with_conn(|c| {
            if !c.table_exists(None, TABLE)? {
                return Err(Error::Stale);
            }
            let tx = c.unchecked_transaction()?;
            let matches: Option<(i64, bool)> = tx
                .query_row(
                    "SELECT state,target=?2 AND content=?3 FROM bundle_attempts WHERE id=?1",
                    params![id, actual.folder, actual.content],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let (state, same) = matches.ok_or(Error::Stale)?;
            let state = State::read(state)?;
            if !matches!(state, State::Confirmed | State::Unknown) {
                return Err(Error::Stale);
            }
            if !same {
                return Ok(false);
            }
            if state == State::Unknown
                && tx.execute(
                    "UPDATE bundle_attempts SET state=2 WHERE state=3 AND id=?1",
                    [id],
                )? != 1
            {
                return Err(Error::Stale);
            }
            tx.commit()?;
            Ok(true)
        })
    }
}

impl<'a> Prepared<'a> {
    pub fn id(&self) -> u64 {
        self.id
    }
    pub fn begin(self) -> Result<Attempt<'a>> {
        self.db.with_conn(|c|->Result<()>{
            let tx=c.unchecked_transaction()?;
            allow(&tx,&self.plan)?;
            let p=self.plan;
            if tx.execute("UPDATE bundle_attempts SET state=1 WHERE state=0 AND id=?1 AND src=?2
                    AND base=?3 AND target=?4 AND content=?5 AND extra=?6 AND family IS ?7 AND revision IS ?8",
                    params![self.id,p.source,p.base,p.expected.folder,p.expected.content,p.extra,
                        p.version.map(|v|v.id),p.version.map(|v|v.revision)])?!=1{
                return Err(Error::Stale)
            }
            tx.commit()?;
            Ok(())
        })?;
        Ok(Attempt(self, false))
    }
}

impl Attempt<'_> {
    pub fn id(&self) -> u64 {
        self.0.id
    }
    fn finish(mut self, state: State) -> Result<()> {
        self.0.db.with_conn(|c| {
            if c.execute(
                "UPDATE bundle_attempts SET state=?1 WHERE state=1 AND id=?2",
                params![state as i64, self.id()],
            )? != 1
            {
                return Err(Error::Stale);
            }
            Ok(())
        })?;
        self.1 = true;
        Ok(())
    }
    pub fn checked(self, output: Evidence) -> Result<()> {
        if self.0.plan.expected != output {
            self.unknown()?;
            return Err(Error::CheckFirst);
        }
        self.finish(State::Confirmed)
    }
    pub fn not_done(self) -> Result<()> {
        self.finish(State::NotDone)
    }
    pub fn unknown(self) -> Result<()> {
        self.finish(State::Unknown)
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        if !self.1 {
            let _ = self.0.db.with(|c| {
                c.execute(
                    "UPDATE bundle_attempts SET state=3 WHERE state=1 AND id=?1",
                    [self.id()],
                )
            });
        }
    }
}
