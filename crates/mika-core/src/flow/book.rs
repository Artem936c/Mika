//! Local, immutable snapshots. Editing and restoring use the same optimistic
//! transaction. Deleting a copy cannot make an old reference point elsewhere.
use super::{validate_flow, FlowError, FlowV1, Version};
use crate::storage::Db;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("stale")]
    Stale,
    #[error("format")]
    Format,
    #[error("storage")]
    Storage(#[from] rusqlite::Error),
    #[error(transparent)]
    Invalid(#[from] FlowError),
}
#[derive(Debug, Clone, Serialize)]
pub struct Head {
    pub version: Version,
    pub name: String,
    pub phrase: String,
    pub count: usize,
    pub changed: i64,
}
type Result<T> = std::result::Result<T, StoreError>;
pub(crate) fn make_tables(c: &Connection) -> rusqlite::Result<()> {
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS flow_revisions(
        family INTEGER NOT NULL CHECK(family BETWEEN 1 AND 9007199254740991),
        revision INTEGER NOT NULL CHECK(revision>0),
        changed INTEGER NOT NULL, body TEXT NOT NULL,
        PRIMARY KEY (family,revision))",
    )
}
fn head(c: &Connection, id: u64) -> Result<Option<Version>> {
    if id == 0 || id > 9_007_199_254_740_991 {
        return Err(StoreError::Stale);
    }
    let last: Option<u32> = c.query_row(
        "SELECT max(revision) FROM flow_revisions WHERE family=?1",
        [id],
        |r| r.get(0),
    )?;
    Ok(last.map(|revision| Version { id, revision }))
}
fn decode(body: &str) -> Result<FlowV1> {
    if body.len() > 65536 {
        return Err(StoreError::Format);
    }
    let mut f: FlowV1 = serde_json::from_str(body).map_err(|_| StoreError::Format)?;
    validate_flow(&f)?;
    // The graph editor receives editable steps only. A checked run rebuilds
    // the same recipe, including for revisions predating document snapshots.
    f.documents = None;
    Ok(f)
}
fn get(c: &Connection, v: Version) -> Result<FlowV1> {
    if !v.valid() || !c.table_exists(None, "flow_revisions")? {
        return Err(StoreError::Stale);
    }
    let raw:String=c.query_row("SELECT body FROM flow_revisions WHERE family=?1 AND revision=?2 AND length(CAST(body AS BLOB))<=65536",
        params![v.id,v.revision], |r|r.get(0)).optional()?.ok_or(StoreError::Stale)?;
    decode(&raw)
}
fn append(c: &Connection, base: Option<Version>, f: &FlowV1) -> Result<Version> {
    validate_flow(f)?;
    let v = if let Some(base) = base {
        if head(c, base.id)? != Some(base) {
            return Err(StoreError::Stale);
        }
        Version {
            id: base.id,
            revision: base.revision.checked_add(1).ok_or(StoreError::Stale)?,
        }
    } else {
        // Random identity is not an access token. It only needs to be
        // JSON-safe, never recycled by deleting or reordering library rows.
        let id = c.query_row("SELECT abs(random()%9007199254740991)+1", [], |r| {
            r.get::<_, u64>(0)
        })?;
        if head(c, id)?.is_some() {
            return Err(StoreError::Stale);
        }
        Version { id, revision: 1 }
    };
    crate::flow_start::invalidate(c, v.id)?;
    let mut saved = f.clone();
    saved.documents = super::MonthlyPath::shape(f).map(|path| path.documents);
    if saved.documents.is_some() {
        validate_flow(&saved)?;
    }
    let raw = serde_json::to_string(&saved).map_err(|_| StoreError::Format)?;
    c.execute(
        "INSERT INTO flow_revisions (family,revision,changed,body) VALUES (?1,?2,?3,?4)",
        params![v.id, v.revision, chrono::Utc::now().timestamp_millis(), raw],
    )?;
    Ok(v)
}
pub struct Library<'a>(&'a Db);
impl<'a> Library<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self(db)
    }
    fn list(&self, only: Option<u64>) -> Result<Vec<Head>> {
        self.0.with_conn(|c|{
            if !c.table_exists(None,"flow_revisions")?{return Ok(vec![])}
            let mut st=c.prepare("SELECT f.family,f.revision,f.changed,f.body FROM flow_revisions f
                WHERE (?1 IS NULL AND f.revision=(SELECT MAX(revision) FROM flow_revisions WHERE family=f.family)) OR f.family=?1
                ORDER BY f.changed DESC, f.family, f.revision DESC")?;
            let mut cursor=st.query([only])?;
            let mut out=vec![];
            while let Some(row)=cursor.next()?{
                let v=Version{id:row.get(0)?,revision:row.get(1)?};
                let f=decode(row.get_ref(3)?.as_str().map_err(|_|StoreError::Format)?)?;
                out.push(Head{version:v,name:f.name,phrase:f.phrase,count:f.nodes.len(),changed:row.get(2)?});
            }
            Ok(out)
        })
    }
    pub fn heads(&self) -> Result<Vec<Head>> {
        self.list(None)
    }
    pub fn history(&self, id: u64) -> Result<Vec<Head>> {
        self.list(Some(id))
    }
    pub fn current(&self, version: Version) -> Result<bool> {
        self.0.with_conn(|c| {
            Ok(version.valid()
                && c.table_exists(None, "flow_revisions")?
                && head(c, version.id)? == Some(version))
        })
    }
    pub fn read(&self, v: Version) -> Result<FlowV1> {
        self.0.with_conn(|c| get(c, v))
    }
    pub fn save(&self, base: Option<Version>, f: &FlowV1) -> Result<Version> {
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            make_tables(&tx)?;
            let v = append(&tx, base, f)?;
            tx.commit()?;
            Ok(v)
        })
    }
    pub fn restore(&self, base: Version, chosen: Version) -> Result<Version> {
        if base.id != chosen.id || chosen.revision >= base.revision {
            return Err(StoreError::Stale);
        }
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let f = get(&tx, chosen)?;
            let v = append(&tx, Some(base), &f)?;
            tx.commit()?;
            Ok(v)
        })
    }
    pub fn remove(&self, base: Version) -> Result<()> {
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            if !tx.table_exists(None, "flow_revisions")? || head(&tx, base.id)? != Some(base) {
                return Err(StoreError::Stale);
            }
            crate::flow_start::invalidate(&tx, base.id)?;
            tx.execute("DELETE FROM flow_revisions WHERE family=?1", [base.id])?;
            tx.commit()?;
            Ok(())
        })
    }
}
