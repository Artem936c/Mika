use super::{Bound, Version};
use crate::work_order::{OrderContext, Stamp};
use std::future::Future;
#[derive(Debug, PartialEq, Eq)]
pub enum JoinError {
    Mismatch,
    Stopped,
    Failed,
}
pub struct Completed<T> {
    pub lane: usize,
    pub stamp: Stamp,
    pub version: Option<Version>,
    pub source: Option<u64>,
    pub value: T,
}
/// No detached tasks. Dropping this future revokes the entire join. Results
/// are returned in definition order even if the last read completed first.
pub async fn resolve_calls_and_join<T, F, Fut>(
    order: &OrderContext,
    children: &[Bound],
    source: Option<u64>,
    run: F,
) -> Result<Vec<T>, JoinError>
where
    F: Fn(usize, Bound, Stamp) -> Fut,
    Fut: Future<Output = Result<Completed<T>, JoinError>>,
{
    if !order.is_live() {
        return Err(JoinError::Stopped);
    }
    if !(1..=4).contains(&children.len())
        || children.len() > 1 && children.iter().any(|b| !b.parallel_safe)
    {
        return Err(JoinError::Mismatch);
    }
    let pending = children.iter().enumerate().map(|(lane, branch)| {
        let run = &run;
        async move {
            if !order.is_live() {
                return Err(JoinError::Stopped);
            }
            let report = run(lane, branch.clone(), order.stamp).await?;
            if report.stamp != order.stamp
                || report.source != source
                || report.version != branch.version()
                || report.lane != lane
            {
                return Err(JoinError::Mismatch);
            }
            Ok(report.value)
        }
    });
    let values = tokio::select! {biased;
        _=order.revoked()=>return Err(JoinError::Stopped),
        r=futures::future::try_join_all(pending)=>r?,
    };
    if order.is_live() {
        Ok(values)
    } else {
        Err(JoinError::Stopped)
    }
}
