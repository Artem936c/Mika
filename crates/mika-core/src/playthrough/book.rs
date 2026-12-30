//! A row holds one current note. Edits replace a version atomically.
//! Global selectors never return text, goals, location names or chapter numbers.
use super::*;
use rusqlite::{params, Connection, OptionalExtension};

const MAX_NOTES: i64 = 2048;
const TABLE: &str = "game_checkpoints";
const CREATE: &str = "CREATE TABLE IF NOT EXISTS game_checkpoints(
    stamp INTEGER PRIMARY KEY AUTOINCREMENT CHECK(stamp BETWEEN 1 AND 9007199254740991),
    owner TEXT NOT NULL, chapter INTEGER NOT NULL, location TEXT NOT NULL,
    selector TEXT NOT NULL, place TEXT NOT NULL, notes TEXT NOT NULL,
    UNIQUE(owner,chapter,location))";
fn encode(v: &impl Serialize) -> Result<String> {
    serde_json::to_string(v).map_err(|_| Fault::Invalid)
}
fn owner(k: &PlaythroughKey) -> Result<String> {
    if !k.valid() {
        return Err(Fault::Invalid);
    }
    let fold = |s: &str| s.trim().to_lowercase();
    encode(&(k.practice, fold(&k.game), fold(&k.profile), fold(&k.slot)))
}
fn address(s: &SceneRef) -> Result<String> {
    if !s.valid() {
        return Err(Fault::Invalid);
    }
    Ok(s.place.trim().to_lowercase())
}

fn fetch(c: &Connection, id: &str, chapter: u16, location: &str) -> Result<Option<Saved>> {
    if !c.table_exists(None, TABLE)? {
        return Ok(None);
    }
    let row: Option<(u64, String)> = c
        .query_row(
            "SELECT stamp,notes FROM game_checkpoints WHERE owner=?1 AND chapter=?2 AND location=?3
            AND length(CAST(notes AS BLOB))<=8192",
            params![id, chapter, location],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    row.map(|(stamp, data)| {
        let notes: Notes = serde_json::from_str(&data).map_err(|_| Fault::Storage)?;
        if !notes.valid() {
            return Err(Fault::Storage);
        }
        Ok(Saved { stamp, notes })
    })
    .transpose()
}
pub struct Diary<'a>(&'a Db);
impl<'a> Diary<'a> {
    pub fn new(db: &'a Db) -> Self {
        Self(db)
    }
    pub fn keys(&self) -> Result<Vec<PlaythroughKey>> {
        self.0.with_conn(|c| {
            if !c.table_exists(None, TABLE)? {
                return Ok(vec![]);
            }
            let mut st = c.prepare(
                "SELECT owner,selector,max(stamp) FROM game_checkpoints
                WHERE length(CAST(selector AS BLOB))<=2048 AND length(CAST(owner AS BLOB))<=4096
                GROUP BY owner ORDER BY max(stamp) DESC LIMIT ?1",
            )?;
            let mut rows = st.query([MAX_NOTES])?;
            let mut result = Vec::new();
            while let Some(row) = rows.next()? {
                let k: PlaythroughKey =
                    serde_json::from_str(&row.get::<_, String>(1)?).map_err(|_| Fault::Storage)?;
                if owner(&k)? != row.get::<_, String>(0)? {
                    return Err(Fault::Storage);
                }
                result.push(k)
            }
            Ok(result)
        })
    }
    pub fn places(&self, k: &PlaythroughKey, chapter: u16) -> Result<Vec<SceneRef>> {
        let id = owner(k)?;
        if !(1..=9999).contains(&chapter) {
            return Err(Fault::Invalid);
        }
        self.0.with_conn(|c| {
            if !c.table_exists(None, TABLE)? {
                return Ok(vec![]);
            }
            let mut st = c.prepare(
                "SELECT location,place FROM game_checkpoints WHERE owner=?1 AND chapter=?2
                AND length(CAST(place AS BLOB))<=512 AND length(CAST(location AS BLOB))<=1024
                ORDER BY stamp DESC LIMIT ?3",
            )?;
            let mut rows = st.query(params![id, chapter, MAX_NOTES])?;
            let mut result = Vec::new();
            while let Some(row) = rows.next()? {
                let s = SceneRef {
                    chapter,
                    place: row.get(1)?,
                };
                if address(&s)? != row.get::<_, String>(0)? {
                    return Err(Fault::Storage);
                }
                result.push(s);
            }
            Ok(result)
        })
    }
    pub fn recall_run(&self, k: &PlaythroughKey, s: &SceneRef) -> Result<Option<Saved>> {
        let id = owner(k)?;
        let at = address(s)?;
        self.0.with_conn(|c| fetch(c, &id, s.chapter, &at))
    }
    pub fn save(
        &self,
        k: &PlaythroughKey,
        s: &SceneRef,
        previous: Option<u64>,
        notes: Notes,
    ) -> Result<Saved> {
        let id = owner(k)?;
        let at = address(s)?;
        if !notes.valid() {
            return Err(Fault::Invalid);
        }
        self.0.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            tx.execute_batch(CREATE)?;
            if previous != fetch(&tx, &id, s.chapter, &at)?.map(|r| r.stamp) {
                return Err(Fault::Stale);
            }
            if let Some(stamp) = previous {
                if tx.execute("DELETE FROM game_checkpoints WHERE stamp=?1", [stamp])? != 1 {
                    return Err(Fault::Stale);
                }
            } else if tx.query_row("SELECT count(*) FROM game_checkpoints", [], |r| {
                r.get::<_, i64>(0)
            })? >= MAX_NOTES
            {
                return Err(Fault::Limit);
            }
            tx.execute(
                "INSERT INTO game_checkpoints(owner,chapter,location,selector,place,notes)
              VALUES(?1,?2,?3,?4,?5,?6)",
                params![id, s.chapter, at, encode(k)?, s.place, encode(&notes)?],
            )?;
            let stored = fetch(&tx, &id, s.chapter, &at)?
                .filter(|v| v.notes == notes)
                .ok_or(Fault::Storage)?;
            tx.commit()?;
            Ok(stored)
        })
    }
    pub fn forget(&self, k: &PlaythroughKey, s: &SceneRef, stamp: u64) -> Result<()> {
        let id = owner(k)?;
        let at = address(s)?;
        self.0.with_conn(|c|{
            if !c.table_exists(None,TABLE)?||c.execute(
                "DELETE FROM game_checkpoints WHERE owner=?1 AND chapter=?2 AND location=?3 AND stamp=?4",
                params![id,s.chapter,at,stamp])?!=1{return Err(Fault::Stale)}
            Ok(())
        })
    }
}
