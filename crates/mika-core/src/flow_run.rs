//! Local, read-only path for verified flows. The dispatcher below has no
//! tools for input, file changes, downloads or sends. Unsupported actions
//! block *before* any branch is started, even if they are on a failure exit.
use crate::{
    bgjobs::{JobBoard, JobState, JobView},
    flow::{Job, Op, Signal, Test, Version},
    flow_check::Binding,
    flow_group::{resolve_calls_and_join, Bound, Completed, JoinError},
    flow_wait::{WaitHub, WaitResult},
    work_order::{OrderContext, Phase},
};
use futures::future::BoxFuture;
use serde::Serialize;
use std::{collections::BTreeMap, time::Duration};
mod prepare;
pub use prepare::{available, local_step, prepare, Answer, Prepared};
mod sum;
pub use sum::decimal_sum;
#[cfg(test)]
mod tests;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunError {
    Stopped,
    Source,
    Unsupported,
    Input,
    Conflict,
    Timeout,
    Stale,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Data {
    Text {
        value: String,
    },
    Sum {
        value: String,
        count: usize,
    },
    Condition {
        yes: bool,
    },
    Ready,
    Failed,
    Timeout,
    Build {
        id: u64,
        state: JobState,
        passed: Option<u32>,
        failed: Option<u32>,
        events: usize,
        omitted: u64,
    },
    Joined {
        count: usize,
    },
    Shown,
}
#[derive(Debug, Serialize)]
pub struct Step {
    pub address: String,
    pub version: Option<Version>,
    pub data: Data,
    pub success: bool,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub steps: Vec<Step>,
    pub ok: bool,
    #[serde(skip)]
    source: Option<u64>,
}
pub struct Local<'a> {
    order: &'a OrderContext,
    jobs: &'a JobBoard,
    runs: BTreeMap<u64, String>,
    waits: WaitHub,
}
impl<'a> Local<'a> {
    pub fn new(order: &'a OrderContext, jobs: &'a JobBoard, runs: BTreeMap<u64, String>) -> Self {
        Self {
            order,
            jobs,
            runs,
            waits: WaitHub::default(),
        }
    }
    pub fn pending(&self) -> usize {
        self.waits.pending()
    }
    fn live(&self) -> Result<(), RunError> {
        if self.order.is_live() {
            Ok(())
        } else {
            Err(RunError::Stopped)
        }
    }
    fn source(&self, id: u64) -> Result<JobView, RunError> {
        self.live()?;
        let expected = self.runs.get(&id).ok_or(RunError::Source)?;
        self.jobs
            .get(id)
            .filter(|job| !job.remote && job.mark.as_ref().is_some_and(|m| &m.run == expected))
            .ok_or(RunError::Source)
    }
    fn validate(&self, flow: &Bound) -> Result<(), RunError> {
        for node in &flow.flow().nodes {
            match &node.op {
                op if local_step(op) => {}
                Op::Call { .. } | Op::Parallel { .. } => {
                    let mut source = None;
                    for child in flow.children(&node.id) {
                        self.validate(child)?;
                        if let Some(s) = bound_source(child)? {
                            if source.replace(s).is_some_and(|id| id != s) {
                                return Err(RunError::Conflict);
                            }
                        }
                    }
                }
                _ => return Err(RunError::Unsupported),
            }
        }
        for value in flow.inputs().values() {
            match value {
                Binding::Build(id) => {
                    self.source(*id)?;
                }
                Binding::Text(_)
                | Binding::List(_)
                | Binding::Month(_)
                | Binding::Number(_)
                | Binding::Switch(_) => {}
                _ => return Err(RunError::Unsupported),
            }
        }
        Ok(())
    }
    pub async fn execute(&self, plan: &Bound) -> Result<Report, RunError> {
        self.live()?;
        self.validate(plan)?;
        let report = tokio::select! {biased;
            _=self.order.revoked()=>return Err(RunError::Stopped),
            result=self.branch(plan,String::new())=>result?,
        };
        self.live()?;
        Ok(report)
    }
    async fn wait(&self, id: u64, seconds: u16) -> Result<WaitResult, RunError> {
        self.source(id)?;
        let timeout = Duration::from_secs(u64::from(seconds));
        let sub = self
            .waits
            .observe(self.order, id, Signal::Build, timeout)
            .ok_or(RunError::Stopped)?;
        self.order.progress(Phase::Waiting);
        // Subscribe before reading the current state. Both the job board and
        // our one-shot receiver are dropped on cancellation.
        let bridge = async {
            let Some(_) = self.jobs.wait(id, timeout).await else {
                return Ok::<(), RunError>(());
            };
            let job = self.source(id)?;
            self.waits
                .finish(self.order, id, Signal::Build, job.state == JobState::Done);
            Ok(())
        };
        let (result, ()) =
            tokio::try_join!(async { Ok::<_, RunError>(sub.receive().await) }, bridge)?;
        self.live()?;
        Ok(result)
    }
    fn branch<'b>(
        &'b self,
        plan: &'b Bound,
        prefix: String,
    ) -> BoxFuture<'b, Result<Report, RunError>> {
        Box::pin(async move {
            let f = plan.flow();
            let mut id = f.first.as_str();
            let mut steps = vec![];
            let mut source = None;
            while let Some(n) = f.node(id) {
                self.live()?;
                self.order.step();
                let address = format!("{prefix}{id}");
                let value = |key: &str| plan.inputs().get(key).ok_or(RunError::Input);
                let (success, data) = match &n.op {
                    Op::Check { input, test } => {
                        let yes = match (test, value(input)?) {
                            (Test::Enabled, Binding::Switch(v)) => *v,
                            (Test::Complete, Binding::Build(i)) => {
                                source = Some(*i);
                                self.source(*i)?.state == JobState::Done
                            }
                            (Test::NotEmpty, Binding::List(list)) => !list.is_empty(),
                            (Test::NotEmpty, Binding::Text(s)) => !s.trim().is_empty(),
                            (Test::Available, _) => true,
                            _ => return Err(RunError::Unsupported),
                        };
                        (yes, Data::Condition { yes })
                    }
                    Op::Ask { input } => {
                        value(input)?;
                        (true, Data::Ready)
                    }
                    Op::Wait {
                        input,
                        seconds,
                        signal: Signal::Build,
                    } => {
                        let Binding::Build(i) = value(input)? else {
                            return Err(RunError::Input);
                        };
                        source = Some(*i);
                        match self.wait(*i, *seconds).await? {
                            WaitResult::Ready => (true, Data::Ready),
                            WaitResult::Failed => (false, Data::Failed),
                            WaitResult::Timeout => (false, Data::Timeout),
                            WaitResult::Stopped => return Err(RunError::Stopped),
                        }
                    }
                    Op::Do {
                        job: Job::Present, ..
                    } => (true, Data::Shown),
                    Op::Do { job, args } => {
                        let key = args.first().ok_or(RunError::Input)?;
                        match (job, value(key)?) {
                            (Job::Sum, Binding::List(list)) => match decimal_sum(list) {
                                Some(v) => (
                                    true,
                                    Data::Sum {
                                        value: v,
                                        count: list.len(),
                                    },
                                ),
                                None => (false, Data::Failed),
                            },
                            (Job::Show, Binding::Text(v)) => {
                                (true, Data::Text { value: v.clone() })
                            }
                            (Job::CheckBuild | Job::ReadLog, Binding::Build(id)) => {
                                let job_view = self.source(*id)?;
                                let mark = job_view.mark.ok_or(RunError::Source)?;
                                let trail =
                                    self.jobs.trail(*id, &mark.run).ok_or(RunError::Source)?;
                                if trail.points.last().is_none_or(|p| p.seq != mark.seq) {
                                    return Err(RunError::Source);
                                }
                                source = Some(*id);
                                let ok = match job {
                                    Job::ReadLog => true,
                                    _ => {
                                        job_view.state == JobState::Done
                                            && mark.counts.is_none_or(|c| {
                                                c.failed == 0 && c.total == c.passed
                                            })
                                    }
                                };
                                (
                                    ok,
                                    Data::Build {
                                        id: *id,
                                        state: job_view.state,
                                        passed: mark.counts.map(|c| c.passed),
                                        failed: mark.counts.map(|c| c.failed),
                                        events: trail.points.len(),
                                        omitted: trail.omitted,
                                    },
                                )
                            }
                            _ => return Err(RunError::Unsupported),
                        }
                    }
                    Op::Call { .. } | Op::Parallel { .. } => {
                        let lanes = plan.children(id);
                        let expected = lanes
                            .iter()
                            .map(bound_source)
                            .collect::<Result<Vec<_>, _>>()?
                            .into_iter()
                            .flatten()
                            .next();
                        let reports = resolve_calls_and_join(
                            self.order,
                            lanes,
                            expected,
                            |lane, child, stamp| {
                                let sub = format!("{address}/{}/", lane + 1);
                                async move {
                                    let value = self.branch(&child, sub).await.map_err(|e| {
                                        if e == RunError::Stopped {
                                            JoinError::Stopped
                                        } else {
                                            JoinError::Failed
                                        }
                                    })?;
                                    Ok(Completed {
                                        lane,
                                        stamp,
                                        version: child.version(),
                                        source: value.source,
                                        value,
                                    })
                                }
                            },
                        )
                        .await
                        .map_err(|e| match e {
                            JoinError::Stopped => RunError::Stopped,
                            _ => RunError::Conflict,
                        })?;
                        let ok = reports.iter().all(|r| r.ok);
                        for r in reports {
                            steps.extend(r.steps)
                        }
                        source = expected;
                        (ok, Data::Joined { count: lanes.len() })
                    }
                    _ => return Err(RunError::Unsupported),
                };
                self.live()?;
                steps.push(Step {
                    address,
                    version: plan.version(),
                    success,
                    data,
                });
                id = if success { &n.next } else { &n.fallback };
            }
            self.live()?;
            Ok(Report {
                ok: id == "end",
                steps,
                source,
            })
        })
    }
}
fn bound_source(plan: &Bound) -> Result<Option<u64>, RunError> {
    let mut found = None;
    for v in plan.inputs().values() {
        if let Binding::Build(id) = v {
            if found.replace(*id).is_some_and(|old| old != *id) {
                return Err(RunError::Conflict);
            }
        }
    }
    Ok(found)
}
