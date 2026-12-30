//! Background events have no chat channel and cannot acquire a task.
//! The job board is in memory. Only opaque occurrence keys go to SQLite.
use super::*;
use mika_core::{
    bgjobs::JobState,
    flow::Library,
    flow_run::RunError,
    flow_start::{Completed, Route, Signal, Target},
    work_order::{OrderContext, Phase},
};
use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    rule: u64,
    origin: Origin,
}
pub async fn wait_for(
    ctx: &Ctx,
    order: &OrderContext,
    version: Version,
    runs: &BTreeMap<u64, String>,
    arm: Arm,
) -> Result<(), RunError> {
    let book = Book::new(&ctx.db);
    let rule = book.binding(arm.rule).map_err(|_| RunError::Stale)?;
    if rule.version != version || !allowed(ctx) {
        return Err(RunError::Stopped);
    }
    let target = match arm.origin {
        Origin::Clock => Target::Clock(rule.next_clock(Clock::now()).ok_or(RunError::Source)?),
        Origin::Job if rule.config.job.is_some() && runs.len() == 1 => {
            let (&job, run) = runs.first_key_value().ok_or(RunError::Source)?;
            if !active(ctx, job, run) {
                return Err(RunError::Source);
            }
            Target::Job {
                job,
                run: run.clone(),
            }
        }
        _ => return Err(RunError::Source),
    };
    let waiting = ctx
        .starts
        .gate
        .arm(order, &rule, target.clone())
        .map_err(|_| RunError::Conflict)?;
    // Force reconciliation if the job crossed the finish line while arming.
    ctx.starts.refresh.notify_one();
    order.progress(Phase::Waiting);
    waiting.ready(&book).await.map_err(|_| RunError::Stopped)?;
    if !allowed(ctx) || !Library::new(&ctx.db).current(version).unwrap_or(false) || !order.is_live()
    {
        return Err(RunError::Stopped);
    }
    order.progress(Phase::Doing);
    Ok(())
}
fn active(ctx: &Ctx, id: u64, run: &str) -> bool {
    ctx.jobs.get(id).is_some_and(|j| {
        !j.remote
            && matches!(j.state, JobState::Queued | JobState::Running)
            && j.mark.is_some_and(|m| m.run == run)
    })
}

type Seen = BTreeSet<(u64, Target)>;
#[derive(Default)]
struct Pump {
    rules: Vec<Rule>,
    previous: Seen,
}
impl Pump {
    fn refresh(&mut self, ctx: &Ctx) -> Result<(), Error> {
        let book = Book::new(&ctx.db);
        self.rules = book.enabled()?;
        ctx.starts.gate.retain(&self.rules);
        self.previous.clear();
        Ok(())
    }
    fn tick(&mut self, ctx: &Ctx) {
        if self.rules.is_empty() {
            return;
        }
        let gate = &ctx.starts.gate;
        let mut next = Seen::default();
        let book = Book::new(&ctx.db);
        let now = Clock::now();
        let mut update = false;
        let mut submit = |signal: Signal| {
            let key = (signal.rule(), signal.target().clone());
            if !self.previous.contains(&key) {
                match gate.notify(&book, &signal, allowed(ctx)) {
                    Ok(Route::Offer) => update = true,
                    Err(_) => return,
                    _ => {}
                }
            }
            next.insert(key);
        };
        let watching = gate.target();
        // Take the snapshot before looking at terminal states. If the task
        // finished later, it belongs to the next tick.
        let jobs = if self.rules.iter().any(|r| r.config.job.is_some()) {
            ctx.jobs.list()
        } else {
            vec![]
        };
        let completed = jobs
            .iter()
            .filter_map(Completed::from_job)
            .collect::<Vec<_>>();
        for rule in &self.rules {
            if let Some(signal) = rule.due(now) {
                submit(signal)
            }
            if rule.config.job.is_some() {
                for j in &completed {
                    if let Some(signal) = rule.event(j) {
                        submit(signal)
                    }
                }
            }
        }
        self.previous = next;
        gate.expire(now);
        if let Some(target @ Target::Job { .. }) = watching.as_ref() {
            let pending = jobs.iter().any(|j| {
                matches!(target,Target::Job{job,run}
                if *job==j.id && !j.remote && j.mark.as_ref().is_some_and(|m|&m.run==run)
                    && matches!(j.state,JobState::Queued|JobState::Running))
            });
            // Stopped, replaced, or the job succeeded under a failure-only rule.
            if !pending {
                gate.close_target(target)
            }
        }
        if update {
            refresh(ctx)
        }
    }
}
impl Ctx {
    pub fn start_flow_sources(self: &Arc<Self>) {
        let signal = self.starts.refresh.clone();
        let owner = Arc::downgrade(self);
        tauri::async_runtime::spawn(async move {
            let mut pump = Pump::default();
            let mut changed = true;
            loop {
                let Some(ctx) = owner.upgrade() else { break };
                if changed || !pump.rules.is_empty() {
                    let Ok(result) = tokio::task::spawn_blocking(move || {
                        let retry = changed && pump.refresh(&ctx).is_err();
                        if retry {
                            ctx.starts.gate.stop();
                            pump = Pump::default()
                        } else {
                            pump.tick(&ctx)
                        }
                        (pump, retry)
                    })
                    .await
                    else {
                        break;
                    };
                    (pump, changed) = result;
                }
                tokio::select! {
                    _=signal.notified()=>changed=true,
                    _=tokio::time::sleep(Duration::from_millis(1500))=>{}
                }
            }
        });
    }
}
