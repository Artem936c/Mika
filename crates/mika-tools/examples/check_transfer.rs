//! Evaluate only fixture observations. This helper cannot create Windows
//! acceptance results, even if a caller gives it a different platform name.
use mika_core::trial::{Platform, Witness};
use mika_tools::transfer_checks::{evaluate_trace, ActionTrace, ExpectedEffect};
use serde::Deserialize;
use std::{
    collections::BTreeSet,
    io::{self, Read},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Sample {
    expected: ExpectedEffect,
    trace: ActionTrace,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    io::stdin().take(2_097_153).read_to_end(&mut bytes)?;
    if bytes.len() > 2_097_152 {
        return Err("trace file too large".into());
    }
    let input: Vec<Sample> = serde_json::from_slice(&bytes)?;
    if input.is_empty() || input.len() > 80 {
        return Err("empty or excessive trial set".into());
    }
    let mut ids = BTreeSet::new();
    let mut results = Vec::new();
    for sample in input {
        if sample.expected.platform != Platform::Laboratory
            || sample.trace.evidence.witness != Witness::Fixture
            || sample.trace.evidence.confirmation.is_some()
            || !sample.trace.evidence.build.is_empty()
            || !ids.insert(sample.expected.run)
        {
            return Err("expected unique laboratory runs with no acceptance build".into());
        }
        results.push(evaluate_trace(&sample.expected, &sample.trace));
    }
    serde_json::to_writer(io::stdout(), &results)?;
    if !results.iter().all(|result| result.passed()) {
        std::process::exit(1);
    }
    Ok(())
}
