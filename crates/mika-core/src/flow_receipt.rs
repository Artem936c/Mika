//! Publication receipts for an explicitly selected, byte-identical copy.
//! Only hashes, lengths, immutable version and attempt numbers are durable.
//! An in-progress effect stays uncertain across process restarts. There is
//! no way to recover an order, a path, or a write grant from this table.
use crate::{
    demo::Target,
    flow::{Library, Op, Version},
    storage::Db,
};
use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use sha2::{Digest, Sha256};
#[cfg(test)]
mod tests;

type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Stale,
    Storage,
    Uncertain,
    Earlier,
    Different,
    Gone,
    Unsupported,
}
impl From<rusqlite::Error> for Error {
    fn from(_: rusqlite::Error) -> Self {
        Self::Storage
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Evidence {
    digest: [u8; 32],
    length: u64,
}
impl Evidence {
    pub fn of(bytes: &[u8]) -> Self {
        Self {
            digest: Sha256::digest(bytes).into(),
            length: bytes.len() as u64,
        }
    }
}

#[derive(Clone)]
pub struct Identity {
    version: Version,
    recipe: [u8; 32],
    slot: [u8; 32],
    source: [u8; 32],
    destination: [u8; 32],
    expected: Evidence,
}
impl Identity {
    pub fn new(
        db: &Db,
        version: Version,
        node: &str,
        source: [u8; 32],
        destination: [u8; 32],
        expected: Evidence,
    ) -> Result<Self> {
        let flow = Library::new(db).read(version).map_err(|_| Error::Stale)?;
        let Some(Op::Element { step, .. }) = flow.node(node).map(|n| &n.op) else {
            return Err(Error::Unsupported);
        };
        if step.action != crate::demo::Action::Press
            || !matches!(
                step.target,
                Target::SaveCopy | Target::Save | Target::Export
            )
            || source == destination
            || expected.length == 0
        {
            return Err(Error::Unsupported);
        }
        let slot = Sha256::new()
            .chain_update(b"mika.copy.1")
            .chain_update(version.id.to_le_bytes())
            .chain_update(node.as_bytes())
            .finalize()
            .into();
        let body = serde_json::to_vec(&flow).map_err(|_| Error::Stale)?;
        let recipe = Sha256::digest(body).into();
        Ok(Self {
            version,
            recipe,
            slot,
            source,
            destination,
            expected,
        })
    }
    fn validate(&self, c: &Connection) -> Result<()> {
        if !c.table_exists(None, "flow_revisions")? {
            return Err(Error::Stale);
        }
        let data: Option<String> = c
            .query_row(
                "SELECT body FROM flow_revisions WHERE family=?1 AND revision=?2
             AND length(CAST(body AS BLOB))<=65536
             AND revision=(SELECT MAX(revision) FROM flow_revisions WHERE family=?1)",
                params![self.version.id, self.version.revision],
                |r| r.get(0),
            )
            .optional()?;
        if data.is_none_or(|body| <[u8; 32]>::from(Sha256::digest(body.as_bytes())) != self.recipe)
        {
            return Err(Error::Stale);
        }
        Ok(())
    }
}

pub enum Decision {
    Ready(Prepared),
    Verified(u64),
}
pub struct Prepared {
    number: u64,
    identity: Identity,
}
pub struct Begun(Prepared);

const INIT:&str="CREATE TABLE IF NOT EXISTS flow_effects(
    id INTEGER PRIMARY KEY AUTOINCREMENT CHECK(id BETWEEN 1 AND 9007199254740991),
    family INTEGER NOT NULL, revision INTEGER NOT NULL,
    recipe BLOB NOT NULL CHECK(length(recipe)=32),
    slot BLOB NOT NULL CHECK(length(slot)=32),
    source BLOB NOT NULL CHECK(length(source)=32),
    destination BLOB NOT NULL CHECK(length(destination)=32),
    digest BLOB NOT NULL CHECK(length(digest)=32),
    bytes INTEGER NOT NULL CHECK(bytes>0),
    state INTEGER NOT NULL CHECK(state IN(0,1,2))
);
CREATE UNIQUE INDEX IF NOT EXISTS flow_effect_slot ON flow_effects(slot) WHERE state=1;
CREATE UNIQUE INDEX IF NOT EXISTS flow_effect_destination ON flow_effects(destination) WHERE state=1;
CREATE INDEX IF NOT EXISTS flow_effect_source ON flow_effects(slot,source);
CREATE INDEX IF NOT EXISTS flow_effect_target ON flow_effects(destination);";

/// Evidence must have come from a new native selection on this task. A
/// missing or different file never clears a previous uncertain result.
pub fn reconcile_effect(db: &Db, id: &Identity, observed: Option<Evidence>) -> Result<Decision> {
    if observed.is_some_and(|actual| actual != id.expected) {
        return Err(Error::Different);
    }
    db.with_conn(|c| {
        let tx = Transaction::new_unchecked(c, TransactionBehavior::Immediate)?;
        id.validate(&tx)?;
        tx.execute_batch(INIT)?;
        let ready = review(&tx, id, observed.is_some())?;
        tx.commit()?;
        Ok(ready)
    })
}
fn review(c: &Connection, id: &Identity, exists: bool) -> Result<Decision> {
    let mut prepared = None;
    let mut rows = c.prepare(
        "SELECT id,state,destination=?1,slot=?2,source=?3,digest=?4 AND bytes=?5,
                family=?6 AND revision=?7,recipe=?8
         FROM flow_effects WHERE destination=?1 OR (slot=?2 AND (state=1 OR source=?3))
         ORDER BY state=1 DESC,state=2 DESC,id DESC",
    )?;
    let mut pending = None;
    let mut verified = None;
    {
        let mut matches = rows.query(params![
            id.destination,
            id.slot,
            id.source,
            id.expected.digest,
            id.expected.length,
            id.version.id,
            id.version.revision,
            id.recipe
        ])?;
        while let Some(row) = matches.next()? {
            let number: u64 = row.get(0)?;
            let state: u8 = row.get(1)?;
            let dest: bool = row.get(2)?;
            let step: bool = row.get(3)?;
            let source: bool = row.get(4)?;
            let bytes: bool = row.get(5)?;
            let version: bool = row.get(6)?;
            let recipe: bool = row.get(7)?;
            if version && !recipe {
                return Err(Error::Stale);
            }
            match state {
                1 if !dest => return Err(Error::Earlier),
                1 if !exists || !bytes || !source || !step => return Err(Error::Uncertain),
                1 => pending = Some(number),
                2 if dest && !exists => return Err(Error::Gone),
                2 if dest && bytes => verified = Some(number),
                2 if !dest && step && source && bytes && !exists => return Err(Error::Earlier),
                0 if dest && step && source && version && recipe && bytes => {
                    prepared = Some(number)
                }
                _ => {}
            }
        }
    }
    if let Some(n) = pending {
        if c.execute(
            "UPDATE flow_effects SET state=2 WHERE id=?1 AND state=1",
            [n],
        )? != 1
        {
            return Err(Error::Stale);
        }
        return Ok(Decision::Verified(n));
    }
    if let Some(n) = verified {
        return Ok(Decision::Verified(n));
    }
    // Invalidate only unstarted attempts affected by this input or output.
    c.execute(
        "DELETE FROM flow_effects WHERE state=0 AND id!=?1
        AND (destination=?2 OR (slot=?3 AND source=?4))",
        params![prepared.unwrap_or(0), id.destination, id.slot, id.source],
    )?;
    let number = if let Some(n) = prepared {
        if exists
            && c.execute(
                "UPDATE flow_effects SET state=2 WHERE id=?1 AND state=0",
                [n],
            )? != 1
        {
            return Err(Error::Stale);
        }
        n
    } else {
        c.execute("INSERT INTO flow_effects(family,revision,recipe,slot,source,destination,digest,bytes,state)
            VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![id.version.id,id.version.revision,id.recipe,id.slot,id.source,id.destination,id.expected.digest,id.expected.length,if exists{2}else{0}])?;
        c.last_insert_rowid() as u64
    };
    Ok(if exists {
        Decision::Verified(number)
    } else {
        Decision::Ready(Prepared {
            number,
            identity: id.clone(),
        })
    })
}
impl Prepared {
    pub fn number(&self) -> u64 {
        self.number
    }
    /// Persist the attempt before the first possible publication, even on
    /// abrupt termination where destructors never execute.
    pub fn begin(self, db: &Db) -> Result<Begun> {
        db.with_conn(|c|{
            let tx=Transaction::new_unchecked(c,TransactionBehavior::Immediate)?;
            self.identity.validate(&tx)?;
            if !tx.table_exists(None,"flow_effects")?{return Err(Error::Stale)}
            let pending:Option<u8>=tx.query_row("SELECT state FROM flow_effects WHERE id=?1",[self.number],|r|r.get(0)).optional()?;
            match pending{
                Some(0)=>{},
                Some(1)=>return Err(Error::Uncertain),
                _=>return Err(Error::Stale),
            }
            if !matches!(review(&tx,&self.identity,false)?,Decision::Ready(p) if p.number==self.number)
                || tx.execute("UPDATE flow_effects SET state=1 WHERE id=?1 AND state=0",[self.number])?!=1 {
                return Err(Error::Stale)
            }
            tx.commit()?;
            Ok(Begun(self))
        })
    }
}
impl Begun {
    pub fn number(&self) -> u64 {
        self.0.number
    }
    pub fn confirm(self, db: &Db, actual: Evidence) -> Result<u64> {
        if self.0.identity.expected != actual {
            return Err(Error::Different);
        }
        db.with_conn(|c| {
            let tx = Transaction::new_unchecked(c, TransactionBehavior::Immediate)?;
            let id = &self.0.identity;
            id.validate(&tx)?;
            if tx.execute(
                "UPDATE flow_effects SET state=2
              WHERE id=?1 AND state=1 AND family=?2 AND revision=?3 AND recipe=?4
               AND slot=?5 AND source=?6 AND destination=?7 AND digest=?8 AND bytes=?9",
                params![
                    self.0.number,
                    id.version.id,
                    id.version.revision,
                    id.recipe,
                    id.slot,
                    id.source,
                    id.destination,
                    actual.digest,
                    actual.length
                ],
            )? != 1
            {
                return Err(Error::Stale);
            }
            tx.commit()?;
            Ok(self.0.number)
        })
    }
}
