//! The document recipe stored with a checked monthly command. Only parameter
//! ids and the supported workbook layout are portable. A picker supplies the
//! real files, template slot and destination afresh on each run.
use crate::document_bundle::Format;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Template,
    Regions,
    Destination,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Check {
    Revisions,
    Period,
    UniqueRegions,
    Layout,
    Totals,
    Readback,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Columns {
    region: Address,
    date: Address,
    amount: Address,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Address {
    A4,
    B4,
    C4,
}
impl Address {
    pub const REGION: Self = Self::A4;
    pub const DATE: Self = Self::B4;
    pub const AMOUNT: Self = Self::C4;

    pub fn cell(self) -> &'static str {
        match self {
            Self::A4 => "A4",
            Self::B4 => "B4",
            Self::C4 => "C4",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentFlow {
    files: String,
    period: String,
    folder: String,
    roles: [Role; 3],
    columns: Columns,
    checks: [Check; 6],
    outputs: [Format; 4],
}
impl DocumentFlow {
    pub(crate) fn monthly(files: &str, period: &str, folder: &str) -> Self {
        use Check::*;
        Self {
            files: files.into(),
            period: period.into(),
            folder: folder.into(),
            roles: [Role::Template, Role::Regions, Role::Destination],
            columns: Columns {
                region: Address::REGION,
                date: Address::DATE,
                amount: Address::AMOUNT,
            },
            checks: [Revisions, Period, UniqueRegions, Layout, Totals, Readback],
            outputs: Format::ALL,
        }
    }
}
