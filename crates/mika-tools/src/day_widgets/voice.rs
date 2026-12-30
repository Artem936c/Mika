//! A read-only local answer to "What can I do before my next meeting?".
use super::*;
use crate::calendar::CalendarState;
use chrono::Local;
use mika_core::{
    gate::Approval,
    i18n::{tr, tr_args},
    llm::ToolSpec,
    tools::{spec, Assessment, RiskLevel, Tool, ToolError, ToolOutput},
};
use serde_json::Value;
use tokio_util::sync::CancellationToken;
pub struct BeforeMeeting(pub Planner, pub CalendarState);

#[async_trait::async_trait]
impl Tool for BeforeMeeting {
    fn spec(&self) -> ToolSpec {
        spec(
            "day_plan",
            "Что успею до ближайшей встречи. Проверить интервалы и оценки личных дел.",
            crate::util::schema(&[], &[]),
        )
    }
    fn assess(&self, _: &Value) -> std::result::Result<Assessment, ToolError> {
        Ok(Assessment::new(
            RiskLevel::Low,
            "Что успею до встречи",
            "Календарь и дела",
            "только чтение",
        ))
    }
    async fn run(
        &self,
        _: Value,
        _: Approval,
        stop: CancellationToken,
    ) -> std::result::Result<ToolOutput, ToolError> {
        let now = Local::now();
        let stamp = now.timestamp();
        let status = self.1.status();
        if status.2.is_some()
            || status
                .1
                .is_none_or(|t| !(0..1200).contains(&stamp.saturating_sub(t)))
        {
            return Ok(ToolOutput::new(tr("plan.missing")));
        }
        let end = now
            .date_naive()
            .succ_opt()
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .ok_or_else(|| crate::util::failed(tr("plan.missing")))?;
        let items = self
            .1
            .between(now.naive_local(), end)
            .ok_or_else(|| crate::util::failed(tr("plan.missing")))?;
        if stop.is_cancelled() {
            return Err(ToolError::Cancelled);
        }
        if self.1.status() != status {
            return Ok(ToolOutput::new(tr("plan.missing")));
        }
        let tasks = self
            .0
            .db
            .with_conn(super::entries::tasks)
            .map_err(|_| crate::util::failed(tr("plan.missing")))?;
        let facts = DayWidgets {
            now: stamp,
            until: None,
            calendar: CalendarStatus::Fresh,
            buffer: self.1.preparation(),
            meetings: appointments("local", items),
            tasks,
            signals: vec![],
            notes: vec![],
            checks: vec![],
            gaps: vec![],
            fit: vec![],
        };
        let v = derive_day_widgets(facts, stamp, &Local);
        if v.until.is_none() {
            return Ok(ToolOutput::new(tr("plan.noUpcoming")));
        }
        let n = v
            .gaps
            .iter()
            .map(|g| (g.to - g.from) / 60)
            .max()
            .unwrap_or_default();
        let slots = tr_args(
            "plan.before",
            &[("n", &n.to_string()), ("k", &v.buffer.to_string())],
        );
        let names = v
            .tasks
            .iter()
            .filter(|t| v.fit.contains(&t.id))
            .take(3)
            .map(|t| crate::util::truncate(&t.text, 120))
            .collect::<Vec<_>>()
            .join(", ");
        let next = if names.is_empty() {
            tr("plan.noneFit")
        } else {
            tr_args("plan.fitting", &[("tasks", &names)])
        };
        Ok(ToolOutput::new(format!("{slots} {next}")))
    }
}
