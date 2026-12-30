//! Evidence for a monthly report is useful only for one live task, one
//! version of the underlying inputs and exactly four independently read files.

use crate::{
    document_evidence::{Anchor, Conflict, Finding, Origin},
    document_scope::DocumentScope,
};
use serde::Serialize;
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Xlsx,
    Docx,
    Pptx,
    Pdf,
}
impl Format {
    pub const ALL: [Self; 4] = [Self::Xlsx, Self::Docx, Self::Pptx, Self::Pdf];
    pub fn name(self) -> &'static str {
        match self {
            Self::Xlsx => "Продажи.xlsx",
            Self::Docx => "Отчёт.docx",
            Self::Pptx => "Продажи.pptx",
            Self::Pdf => "Отчёт.pdf",
        }
    }
}

/// A format reader supplies its observations only after checking every
/// placement of the claim, including the table and excluded-period text.
#[derive(Clone, PartialEq, Eq)]
pub struct Readback {
    pub kind: Format,
    pub total: i64,
    pub delta: i64,
    pub measurements: Vec<i64>,
    pub digest: [u8; 32],
}
pub struct Claims {
    sum: Finding,
    difference: Finding,
    review: Vec<Readback>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Checked {
    pub kopecks: i64,
    pub delta: i64,
}
fn period<'a>(finding: &'a Finding, formula: &str) -> Result<&'a str, Conflict> {
    match finding.origin() {
        Origin::Calculation { period, unit, rule } if rule == formula && unit == "RUB" => {
            Ok(period)
        }
        _ => Err(Conflict::Different),
    }
}
impl Claims {
    pub fn review(
        scope: &DocumentScope,
        sum: &Finding,
        difference: &Finding,
        readers: &[Readback],
    ) -> Result<Self, Conflict> {
        if !scope.active() || sum.sources().iter().any(|point| !point.selected(scope)) {
            return Err(Conflict::Expired);
        }
        let n = sum.sources().len();
        if !(2..=11).contains(&n)
            || difference.sources() != &sum.sources()[..2]
            || period(sum, &format!("SUM(C3:C{})", n + 2))? != period(difference, "C3-C4")?
            || readers.len() != 4
        {
            return Err(Conflict::Different);
        }
        let original = &readers[0].measurements;
        if original.len() != n {
            return Err(Conflict::Different);
        }
        let total = original.iter().map(|&v| i128::from(v)).sum::<i128>();
        let delta = original[0]
            .checked_sub(original[1])
            .ok_or(Conflict::Different)?;
        for (r, kind) in readers.iter().zip(Format::ALL) {
            if r.kind != kind
                || r.digest == [0; 32]
                || original != &r.measurements
                || total != i128::from(r.total)
                || delta != r.delta
            {
                return Err(Conflict::Different);
            }
        }
        Ok(Self {
            sum: sum.clone(),
            difference: difference.clone(),
            review: readers.to_vec(),
        })
    }
    pub fn check(
        &self,
        scope: &DocumentScope,
        readers: &[Readback],
        mut fresh: impl FnMut(&Anchor, i64) -> bool,
    ) -> Result<Checked, Conflict> {
        if self.review != readers {
            return Err(Conflict::Changed);
        }
        Self::review(scope, &self.sum, &self.difference, readers)?;
        let r = &readers[0];
        for (anchor, &value) in self.sum.sources().iter().zip(&r.measurements) {
            if !scope.active() || !fresh(anchor, value) {
                return Err(Conflict::Changed);
            }
        }
        if !scope.active() {
            return Err(Conflict::Expired);
        }
        Ok(Checked {
            kopecks: r.total,
            delta: r.delta,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        document_scope::DocumentPick,
        work_order::{Goal, OrderContext, Scope, WorkOrders},
        EventBus,
    };
    fn order() -> DocumentScope {
        let orders = WorkOrders::new(EventBus::new(16));
        let id = orders.begin(Goal::new("Отчёт"), Scope::default());
        let task = OrderContext {
            stamp: orders.stamp(id).unwrap(),
            orders,
        };
        let root = std::env::temp_dir();
        let inputs = ["north", "center", "south"]
            .map(|n| DocumentPick::file(root.join(format!("{n}.xlsx"))));
        DocumentScope::select(task, inputs.to_vec()).unwrap()
    }
    fn findings(scope: &DocumentScope) -> (Finding, Finding) {
        let a = ["north", "center", "south"].map(|n| {
            Anchor::new(
                scope,
                &std::env::temp_dir().join(format!("{n}.xlsx")),
                &"b".repeat(64),
                3,
                "Данные!C4",
            )
            .unwrap()
        });
        (
            Finding::derive(scope, "RUB", "2026-03", "SUM(C3:C5)", a.to_vec()).unwrap(),
            Finding::derive(scope, "RUB", "2026-03", "C3-C4", a[..2].to_vec()).unwrap(),
        )
    }
    fn sample() -> [Readback; 4] {
        Format::ALL.map(|kind| Readback {
            kind,
            total: 29_740_000,
            delta: 3_220_000,
            measurements: vec![12_840_000, 9_620_000, 7_280_000],
            digest: [kind as u8 + 1; 32],
        })
    }
    #[test]
    fn bundle_commit_requires_fresh_verified_claims() {
        let scope = order();
        let (sum, diff) = findings(&scope);
        let inspect = |report: &[Readback]| Claims::review(&scope, &sum, &diff, report);
        for i in 0..4 {
            let mut incorrect = sample();
            incorrect[i].total = 29_704_000;
            assert!(inspect(&incorrect).is_err());
            let mut changed = sample();
            changed[i].measurements[1] = 9_750_000;
            assert!(inspect(&changed).is_err());
        }
        let v = sample();
        assert!(inspect(&v[..3]).is_err());
        let mut dup = v.clone();
        dup[2] = dup[0].clone();
        assert!(inspect(&dup).is_err());
        let old = inspect(&v).unwrap();
        let mut changed = v.clone();
        changed[3].digest = [42; 32];
        assert!(old.check(&scope, &changed, |_, _| true).is_err());
        assert!(old.check(&scope, &v, |_, _| false).is_err());
        assert!(old.check(&order(), &v, |_, _| true).is_err());
        let ready = old.check(&scope, &v, |_, _| true).unwrap();
        assert_eq!((ready.kopecks, ready.delta), (29_740_000, 3_220_000));
        scope.revoke();
        assert!(old.check(&scope, &v, |_, _| true).is_err());
    }
}
