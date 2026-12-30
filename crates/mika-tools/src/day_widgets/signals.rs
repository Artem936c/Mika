use super::*;
use chrono::{Local, NaiveDateTime};
use mika_core::schedule::{next_due, Repeat};
use rusqlite::{params, Connection, OptionalExtension};

const MAX_SECONDS: u32 = 366 * 86400;
const SQL: &str = "SELECT id,text,due_at,CASE WHEN kind='task' THEN 'offer' ELSE signal END,
    repeat,sound,paused_sec,event_key,lead_min FROM reminders WHERE done=0 AND suspended=0";
fn row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Signal> {
    Ok(Signal {
        id: r.get(0)?,
        title: r.get(1)?,
        due: r.get(2)?,
        mode: r.get(3)?,
        repeat: r.get(4)?,
        sound: Sound::parse(&r.get::<_, String>(5)?),
        paused: r.get(6)?,
        event: r.get(7)?,
        lead: r.get(8)?,
    })
}
pub(super) fn list(c: &Connection) -> Result<Vec<Signal>> {
    let mut q = c.prepare(&format!(
        "{SQL} ORDER BY paused_sec IS NOT NULL,due_at,id LIMIT 200"
    ))?;
    let result = q.query_map([], row)?.collect::<rusqlite::Result<_>>()?;
    Ok(result)
}
fn plus(due: i64, seconds: u32) -> Result<i64> {
    if !(1..=MAX_SECONDS).contains(&seconds) {
        return Err(DayError::Invalid);
    }
    due.checked_add(i64::from(seconds)).ok_or(DayError::Invalid)
}

impl Planner {
    /// Only matching occurrences in the current feed are allowed to fire.
    /// If an event is cancelled, or while the feed is stale, suspend the
    /// associated alert. No independent timer can match this update.
    pub fn sync_events(&self, a: &Agenda) -> Result<()> {
        self.db.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            let items = {
                let mut q = tx.prepare(
                    "SELECT id,event_key,lead_min,suspended,due_at FROM reminders
                    WHERE done=0 AND event_key IS NOT NULL",
                )?;
                let rows = q.query_map([], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, i64>(2)?,
                        r.get::<_, bool>(3)?,
                        r.get::<_, i64>(4)?,
                    ))
                })?;
                rows.collect::<rusqlite::Result<Vec<_>>>()?
            };
            let lookup: HashMap<_, _> = a
                .items
                .iter()
                .filter(|e| e.linkable)
                .map(|e| (&e.key, e.start))
                .collect();
            for (id, key, lead, suspended, old) in items {
                if let Some(start) = lookup
                    .get(&key)
                    .filter(|_| a.calendar == CalendarStatus::Fresh && (0..=1440).contains(&lead))
                {
                    let due = *start - lead * 60;
                    if old != due || suspended {
                        tx.execute(
                            "UPDATE reminders SET due_at=?2,suspended=0 WHERE id=?1",
                            params![id, due],
                        )?;
                    }
                } else if !suspended {
                    tx.execute("UPDATE reminders SET suspended=1 WHERE id=?1", [id])?;
                }
            }
            tx.commit()?;
            Ok(())
        })
    }

    pub fn has_event_signal(&self, key: &str) -> bool {
        self.db
            .with(|c| {
                c.query_row(
                    "SELECT EXISTS(SELECT 1 FROM reminders WHERE event_key=?1)",
                    [key],
                    |r| r.get(0),
                )
            })
            .unwrap_or(false)
    }
    pub fn signal(&self, a: &Agenda, entry: SignalEntry) -> Result<i64> {
        let (title, due, mode, repeat, sound, event, lead) = match entry {
            SignalEntry::Timer {
                title,
                seconds,
                sound,
            } => (
                name(&title, 200)?.to_owned(),
                plus(a.now, seconds)?,
                "timer",
                Repeat::None,
                sound,
                None,
                None,
            ),
            SignalEntry::Alarm {
                title,
                when,
                repeat,
                sound,
            } => {
                let date = NaiveDateTime::parse_from_str(&when, "%Y-%m-%dT%H:%M")
                    .map_err(|_| DayError::Invalid)?;
                // A typed wall time in a DST gap or fold needs clarification.
                let due = Local
                    .from_local_datetime(&date)
                    .single()
                    .ok_or(DayError::Invalid)?
                    .timestamp();
                let repeat = Repeat::parse(&repeat).ok_or(DayError::Invalid)?;
                if matches!(repeat,Repeat::Every(n) if n>525_600) {
                    return Err(DayError::Invalid);
                }
                (
                    name(&title, 200)?.to_owned(),
                    due,
                    "alarm",
                    repeat,
                    sound,
                    None,
                    None,
                )
            }
            SignalEntry::Before { event, lead, sound } => {
                let m = a.meeting(&event)?;
                if m.all_day || lead > 1440 {
                    return Err(DayError::Invalid);
                }
                (
                    m.title.clone(),
                    m.start - i64::from(lead) * 60,
                    "before",
                    Repeat::None,
                    sound,
                    Some(event),
                    Some(lead),
                )
            }
        };
        if due <= a.now {
            return Err(DayError::Past);
        }
        self.db.with_conn(|c|{
            let tx=c.unchecked_transaction()?;
            if event.is_some()&&tx.query_row("SELECT EXISTS(SELECT 1 FROM reminders WHERE event_key=?1 AND lead_min=?2 AND done=0)",
                params![event,lead],|r|r.get::<_,bool>(0))?{return Err(DayError::Busy);}
            tx.execute("INSERT INTO reminders(created_at,due_at,text,kind,repeat,signal,sound,event_key,lead_min)
                VALUES (?1,?2,?3,'remind',?4,?5,?6,?7,?8)",
                params![mika_core::storage::now(),due,title,repeat.encode(),mode,sound.as_str(),event,lead])?;
            let id=tx.last_insert_rowid();
            if event.is_some(){
                // Insert triggers suspend imported links. This one has just
                // been checked against a current, unique calendar occurrence.
                tx.execute("UPDATE reminders SET suspended=0 WHERE id=?1",[id])?;
            }
            tx.commit()?;
            Ok(id)
        })
    }

    pub fn adjust(&self, now: i64, id: i64, seen: SignalStamp, edit: Adjust) -> Result<()> {
        self.db.with_conn(|c|{
            let tx=c.unchecked_transaction()?;
            let mut current=tx.query_row(&format!("{SQL} AND id=?1"),[id],row).optional()?.ok_or(DayError::Changed)?;
            if current.stamp()!=seen{return Err(DayError::Changed);}
            let mut done=false;
            if current.paused.is_none()&&current.due<=now && !matches!(edit,Adjust::Cancel){return Err(DayError::Changed);}
            match edit{
                Adjust::Pause if current.mode=="timer"&&current.paused.is_none()=>current.paused=Some(current.due-now),
                Adjust::Resume if current.mode=="timer"=>{
                    let left=current.paused.take().ok_or(DayError::Changed)?;
                    current.due=now.checked_add(left).ok_or(DayError::Invalid)?;
                },
                Adjust::Extend{seconds} if current.mode=="timer"=>{
                    if let Some(left)=current.paused{
                        current.paused=Some(plus(left,seconds)?);
                    }else{current.due=plus(current.due,seconds)?;}
                    if current.paused.unwrap_or(current.due-now)>i64::from(MAX_SECONDS){return Err(DayError::Invalid);}
                },
                Adjust::Skip if current.repeat!="none"=>{
                    current.due=next_due(current.due,Repeat::parse(&current.repeat).ok_or(DayError::Invalid)?,now).ok_or(DayError::Invalid)?;
                },
                Adjust::Cancel=>done=true,
                Adjust::Sound{value}=>current.sound=value,
                _=>return Err(DayError::Changed),
            }
            changed(tx.execute("UPDATE reminders SET done=?2, due_at=?3,paused_sec=?4,sound=?5 WHERE id=?1 AND done=0",
                params![id,done,current.due,current.paused,current.sound.as_str()])?)?;
            tx.commit()?;
            Ok(())
        })
    }
}
