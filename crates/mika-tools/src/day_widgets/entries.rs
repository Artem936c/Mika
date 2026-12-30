use super::*;
use mika_core::{
    daylog::{DayLog, TODO_DONE},
    storage::now,
};
use rusqlite::{params, Connection, OptionalExtension};

impl Excerpt {
    /// Called only on an owner's explicit "Save quote" or "Compare" click.
    /// The digest of the source is an association, not permission to open it.
    pub fn new(label: &str, quote: &str, source: &str) -> Result<Self> {
        name(label, 512)?;
        name(source, 2048)?;
        name(quote, 8000)?;
        Ok(Self {
            name: label.to_owned(),
            source: digest(&[source]),
            quote: quote.to_owned(),
            version: digest(&[source, quote]),
        })
    }
}

fn record_checks(c: &Connection, checks: &[Check]) -> Result<()> {
    for check in checks.iter().filter(|v| v.passed) {
        c.execute(
            "UPDATE todos SET verified=1 WHERE verified=0 AND check_run=?1",
            [&check.run],
        )?;
    }
    Ok(())
}

const READY:&str="(check_run IS NULL OR verified=1) AND
   (depends_on IS NULL OR EXISTS(SELECT 1 FROM todos AS parent WHERE parent.id=todos.depends_on AND parent.done=1))";
pub(super) fn tasks(c: &Connection) -> Result<Vec<Task>> {
    let mut q = c.prepare(&format!(
        "SELECT id, text,due,assignee,minutes,depends_on,check_run,verified,done,
        (done=0 AND {READY}) FROM todos ORDER BY done,due IS NULL,due,id LIMIT 500"
    ))?;
    let tasks = q
        .query_map([], |r| {
            Ok(Task {
                id: r.get(0)?,
                text: r.get(1)?,
                due: r.get(2)?,
                owner: match r.get::<_, String>(3)?.as_str() {
                    "me" => Owner::Me,
                    "mika" => Owner::Mika,
                    _ => Owner::Other,
                },
                minutes: r.get(4)?,
                after: r.get(5)?,
                run: r.get(6)?,
                verified: r.get(7)?,
                done: r.get(8)?,
                available: r.get(9)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(tasks)
}

fn notes(c: &Connection) -> Result<Vec<Note>> {
    let mut q = c.prepare(
        "SELECT id,title,body,event_key,source_name,quote,quote_version,latest,latest_version
        FROM notes ORDER BY id DESC LIMIT 100",
    )?;
    let notes = q
        .query_map([], |r| {
            Ok(Note {
                id: r.get(0)?,
                title: r.get(1)?,
                body: r.get(2)?,
                event: r.get(3)?,
                source: r.get(4)?,
                quote: r.get(5)?,
                version: r.get(6)?,
                latest: r.get(7)?,
                revision: r.get(8)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(notes)
}

fn validate_chain(c: &Connection, id: Option<i64>, mut after: Option<i64>) -> Result<()> {
    let mut visited = HashSet::new();
    let mut q = c.prepare("SELECT depends_on FROM todos WHERE id=?1")?;
    while let Some(parent) = after {
        if id == Some(parent) || !visited.insert(parent) {
            return Err(DayError::Cycle);
        }
        if parent <= 0 || visited.len() > 500 {
            return Err(DayError::Blocked);
        }
        after = q
            .query_row([parent], |r| r.get(0))
            .optional()?
            .ok_or(DayError::Changed)?;
    }
    Ok(())
}

impl Planner {
    pub(super) fn facts(&self, a: &Agenda) -> Result<DayWidgets> {
        self.db.with_conn(|c| {
            let tx = c.unchecked_transaction()?;
            record_checks(&tx, &a.checks)?;
            let view = DayWidgets {
                now: a.now,
                calendar: a.calendar,
                until: a.until.clone(),
                buffer: a.buffer.min(120),
                meetings: a.items.clone(),
                tasks: tasks(&tx)?,
                notes: notes(&tx)?,
                checks: a.checks.clone(),
                signals: signals::list(&tx)?,
                gaps: Vec::new(),
                fit: Vec::new(),
            };
            tx.commit()?;
            Ok(view)
        })
    }
    pub fn task(&self, a: &Agenda, t: TaskEntry) -> Result<i64> {
        let text = name(&t.text, 500)?;
        if t.minutes.is_some_and(|m| !(1..=1440).contains(&m))
            || t.due.as_deref().is_some_and(|s| {
                s.len() != 10 || chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").is_err()
            })
        {
            return Err(DayError::Invalid);
        }
        self.db.with_conn(|c|{
            let tx=c.unchecked_transaction()?;
            validate_chain(&tx,t.id,t.after)?;
            let verified=if let Some(run)=&t.run{
                if let Some(check)=a.checks.iter().find(|c|c.run==*run){check.passed}
                else if let Some(id)=t.id{
                    tx.query_row("SELECT verified FROM todos WHERE id=?1 AND check_run=?2",params![id,run],|r|r.get(0))
                        .optional()?.ok_or(DayError::Changed)?
                }else{return Err(DayError::Changed);}
            }else{false};
            let id=if let Some(id)=t.id{
                changed(tx.execute("UPDATE todos SET text=?2,due=?3,assignee=?4,minutes=?5,depends_on=?6,check_run=?7,verified=?8
                    WHERE id=?1 AND done=0",params![id,text,t.due,t.owner.id(),t.minutes,t.after,t.run,verified])?)?;
                id
            }else{
                tx.execute("INSERT INTO todos(created_at,text,due,assignee,minutes,depends_on,check_run,verified)
                    VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",params![now(),text,t.due,t.owner.id(),t.minutes,t.after,t.run,verified])?;
                tx.last_insert_rowid()
            };
            tx.commit()?;
            Ok(id)
        })
    }

    pub fn toggle(&self, a: &Agenda, id: i64, done: bool) -> Result<()> {
        self.finish_task(id, done, &a.checks)
    }

    /// Shared by the widget and the existing assistant tool. Finishing a
    /// prerequisite never marks the dependent task as completed.
    pub(crate) fn finish_task(&self, id: i64, done: bool, checks: &[Check]) -> Result<()> {
        let updated = self.db.with_conn(|c| -> Result<Option<String>> {
            let tx = c.unchecked_transaction()?;
            record_checks(&tx, checks)?;
            let (text, before, ready): (String, bool, bool) = tx
                .query_row(
                    &format!("SELECT text,done,({READY}) FROM todos WHERE id=?1"),
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(DayError::Changed)?;
            if before == done {
                return Ok(None);
            }
            if done && !ready {
                return Err(DayError::Blocked);
            }
            changed(tx.execute("UPDATE todos SET done=?2 WHERE id=?1", params![id, done])?)?;
            tx.commit()?;
            Ok(done.then_some(text))
        })?;
        if let Some(text) = updated {
            if DayLog(self.db.clone()).add(TODO_DONE, &text, 0).is_err() {
                log::warn!("completed todo could not be recorded in the day log");
            }
        }
        Ok(())
    }

    pub fn note(&self, a: &Agenda, n: NoteEntry, q: Option<Excerpt>) -> Result<i64> {
        let title = name(&n.title, 240)?;
        if n.body.contains('\0') || n.body.chars().count() > 16_000 {
            return Err(DayError::Invalid);
        }
        self.db.with_conn(|c|{
            if let Some(id)=n.id{
                // Editing the owner's words must not alter the quoted material.
                if q.is_some(){return Err(DayError::Invalid);}
                if let Some(key)=&n.event{
                    let unchanged=c.query_row("SELECT EXISTS(SELECT 1 FROM notes WHERE id=?1 AND event_key=?2)",
                        params![id,key],|r|r.get::<_,bool>(0))?;
                    if !unchanged{a.meeting(key)?;}
                }
                changed(c.execute("UPDATE notes SET title=?2,body=?3,event_key=?4 WHERE id=?1",params![id,title,n.body,n.event])?)?;
                return Ok(id);
            }
            if let Some(key)=&n.event{a.meeting(key)?;}
            if let Some(q)=q{
                c.execute("INSERT INTO notes(created_at,title,body,event_key,source_name,source_key,quote,quote_version)
                    VALUES (?1,?2,?3,?4,?5,?6,?7,?8)",params![now(),title,n.body,n.event,q.name,q.source,q.quote,q.version])?;
            }else{
                name(&n.body,16_000)?;
                c.execute("INSERT INTO notes(created_at,title,body,event_key) VALUES (?1,?2,?3,?4)",params![now(),title,n.body,n.event])?;
            }
            Ok(c.last_insert_rowid())
        })
    }

    pub fn compare(&self, id: i64, q: Excerpt) -> Result<()> {
        let rows=self.db.with(|c|c.execute("UPDATE notes SET
            latest=CASE WHEN quote_version<>?4 THEN ?3 END,latest_version=CASE WHEN quote_version<>?4 THEN ?4 END
            WHERE id=?1 AND source_key=?2 AND quote IS NOT NULL",params![id,q.source,q.quote,q.version]))?;
        if rows == 1 {
            Ok(())
        } else {
            Err(DayError::Source)
        }
    }

    pub fn note_task(&self, id: i64) -> Result<i64> {
        self.db.with_conn(|c| {
            changed(c.execute(
                "INSERT INTO todos(created_at,text) SELECT ?2,title FROM notes WHERE id=?1",
                params![id, now()],
            )?)?;
            Ok(c.last_insert_rowid())
        })
    }
}
