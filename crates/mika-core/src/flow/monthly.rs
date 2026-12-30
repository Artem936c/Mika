//! Compile the guarded monthly workflow to its interactive document steps.
//! Only the exact control flow is executable. Never infer effects from labels,
//! a template name, the order of the array, or the editor's preview.
use super::{validate_flow, FlowV1, Job, Kind, Library, Node, Op, Test, Version};
use crate::document_flow::DocumentFlow;
use serde::Serialize;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct MonthlyPath {
    pub documents: Box<DocumentFlow>,
    pub month: String,
    pub check: String,
    pub ask: String,
    pub report: String,
    pub save: String,
    pub present: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct MonthlyRun {
    pub name: String,
    pub version: Version,
    pub period: String,
    pub path: MonthlyPath,
}

fn args(node: &Node, expected: Job) -> Option<&[String]> {
    match &node.op {
        Op::Do { job, args } if *job == expected && node.fallback == "stop" => Some(args),
        _ => None,
    }
}
impl MonthlyPath {
    pub fn recognize(f: &FlowV1) -> Option<Self> {
        validate_flow(f).ok()?;
        Self::shape(f)
    }

    pub(crate) fn shape(f: &FlowV1) -> Option<Self> {
        if f.nodes.len() != 5 || f.params.len() != 3 {
            return None;
        }
        let check = f.node(&f.first)?;
        let Op::Check {
            input: files,
            test: Test::Available,
        } = &check.op
        else {
            return None;
        };
        if f.param(files)?.kind != Kind::Files {
            return None;
        }
        let ask = f.node(&check.fallback)?;
        if !matches!(&ask.op,Op::Ask{input} if input==files)
            || ask.fallback != "stop"
            || ask.next != check.next
        {
            return None;
        }
        let report = f.node(&check.next)?;
        let [input, month] = args(report, Job::Report)? else {
            return None;
        };
        if input != files || f.param(month)?.kind != Kind::Month {
            return None;
        }
        let save = f.node(&report.next)?;
        let [dir] = args(save, Job::Save)? else {
            return None;
        };
        if f.param(dir)?.kind != Kind::Folder {
            return None;
        }
        let present = f.node(&save.next)?;
        if present.next != "end" || !args(present, Job::Present)?.is_empty() {
            return None;
        }
        Some(Self {
            documents: Box::new(DocumentFlow::monthly(files, month, dir)),
            month: month.clone(),
            check: check.id.clone(),
            ask: ask.id.clone(),
            report: report.id.clone(),
            save: save.id.clone(),
            present: present.id.clone(),
        })
    }
}

impl MonthlyRun {
    pub fn prepare(book: &Library<'_>, version: Version, period: &str) -> Option<Self> {
        let (year, month) = period.split_once('-')?;
        if year.len() != 4
            || month.len() != 2
            || !year
                .bytes()
                .chain(month.bytes())
                .all(|n| n.is_ascii_digit())
            || year.parse::<u16>().ok()? < 1900
            || !(1..=12).contains(&month.parse::<u8>().ok()?)
        {
            return None;
        }
        let flow = book.read(version).ok()?;
        let path = MonthlyPath::recognize(&flow)?;
        let run = Self {
            name: flow.name,
            version,
            period: period.into(),
            path,
        };
        run.current(book).then_some(run)
    }
    pub fn current(&self, book: &Library<'_>) -> bool {
        book.current(self.version).unwrap_or(false)
    }
}
