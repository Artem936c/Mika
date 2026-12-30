//! Identity, complete output and parser controls are checked independently of
//! the process status. A target-only or empty run cannot authorize a transfer.
use super::*;
use std::io::Write;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Checked {
    id: usize,
    sha256: String,
    ok: bool,
    error: Option<Diagnostic>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Answer {
    version: String,
    audit: bool,
    control: bool,
    files: Vec<Checked>,
    types: Option<types::Receipt>,
}

pub(super) fn parse(
    files: &[&Source],
    version: &str,
    audit: bool,
    types: Option<types::Receipt>,
    output: &Transcript,
) -> Result<Vec<Finding>, Verdict> {
    if let Some(block) = blocked(output) {
        return Err(block);
    }
    if !output.stderr.is_empty() || files.is_empty() {
        return Err(Verdict::Incomplete);
    }
    let result: Answer = serde_json::from_str(&output.stdout).map_err(|_| Verdict::Incomplete)?;
    if result.version != version
        || result.audit != audit
        || result.types != types
        || !result.control
        || result.files.len() != files.len()
    {
        return Err(Verdict::Incomplete);
    }
    let mut seen = BTreeSet::new();
    let mut issues = vec![];
    for (checked, source) in result.files.into_iter().zip(files) {
        if checked.id != source.meta.id
            || !seen.insert(checked.id)
            || digest(source.text.as_bytes()) != checked.sha256
            || checked.ok != checked.error.is_none()
        {
            return Err(Verdict::Incomplete);
        }
        let Some(error) = checked.error else {
            continue;
        };
        if error.message.is_empty()
            || error.message.chars().count() > 320
            || error.code.is_empty()
            || error.code.len() > 64
            || !error
                .code
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            || error
                .line
                .is_some_and(|n| n == 0 || n > source.text.split(['\r', '\n']).count() + 1)
            || error
                .column
                .is_some_and(|n| n == 0 || n > source.text.len() + 1)
            || error
                .message
                .chars()
                .any(|c| matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'))
        {
            return Err(Verdict::Incomplete);
        }
        let proposed = correction(source, &error);
        issues.push(Finding {
            id: checked.id,
            error,
            proposed,
        });
    }
    if output.exit != Some(i32::from(!issues.is_empty())) {
        return Err(Verdict::Incomplete);
    }
    issues.sort_by_key(|issue| issue.id);
    Ok(issues)
}

fn folder() -> Result<tempfile::TempDir, Verdict> {
    private_folder(&std::env::temp_dir(), "mika-анализ ").map_err(|_| Verdict::Runtime)
}

pub(super) fn checked_folder<T>(
    operation: impl FnOnce(&std::path::Path) -> Result<T, Verdict>,
) -> Result<T, Verdict> {
    let dir = folder()?;
    let result = operation(dir.path());
    dir.close().map_err(|_| Verdict::Unconfirmed)?;
    result
}

pub(super) fn write_new(path: &std::path::Path, bytes: &[u8]) -> Result<(), Verdict> {
    std::fs::File::options()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(bytes))
        .map_err(|_| Verdict::Runtime)?;
    if !write::matches(path, Some(bytes)) {
        return Err(Verdict::Changed);
    }
    Ok(())
}

fn json_input(sources: &[&Source], version: &str, audit: bool) -> Result<Vec<u8>, Verdict> {
    #[derive(Serialize)]
    struct Data<'a> {
        id: usize,
        format: &'a str,
        source: &'a str,
    }
    #[derive(Serialize)]
    struct Bundle<'a> {
        version: &'a str,
        audit: bool,
        files: Vec<Data<'a>>,
    }
    let selected = sources
        .iter()
        .map(|file| Data {
            id: file.meta.id,
            format: &file.meta.format,
            source: &file.text,
        })
        .collect();
    serde_json::to_vec(&Bundle {
        version,
        audit,
        files: selected,
    })
    .map_err(|_| Verdict::Runtime)
}

// DataInputStream reads explicit lengths. No JSON library, classpath or
// project path is required by the fixed Java worker.
fn binary_input(sources: &[&Source], version: &str, audit: bool) -> Result<Vec<u8>, Verdict> {
    if version.len() != 64 || sources.is_empty() || sources.len() > MAX_FILES {
        return Err(Verdict::Incomplete);
    }
    let mut bytes = version.as_bytes().to_vec();
    bytes.push(u8::from(audit));
    bytes.extend_from_slice(&(sources.len() as u32).to_be_bytes());
    for file in sources {
        let id = u32::try_from(file.meta.id).map_err(|_| Verdict::Incomplete)?;
        let size = u32::try_from(file.text.len()).map_err(|_| Verdict::Incomplete)?;
        bytes.extend_from_slice(&id.to_be_bytes());
        bytes.extend_from_slice(&size.to_be_bytes());
        bytes.extend_from_slice(file.text.as_bytes());
    }
    Ok(bytes)
}

impl Prepared {
    fn probe(&self, report: &Mutex<Report>, stop: &impl Fn() -> bool) -> Result<(), Verdict> {
        let go = self.profile.language == Language::Go;
        if self.plan.probes.len() != if go { 2 } else { 1 } {
            return Err(Verdict::Runtime);
        }
        for (index, program) in self.plan.probes.iter().enumerate() {
            checked_folder(|dir| {
                let log = invoke(&self.runtime, program, dir, Duration::from_secs(15), stop)?;
                let issue = blocked(&log.transcript);
                let ok = log.transcript.exit == Some(0);
                let description = format!("{} {}", log.transcript.stdout, log.transcript.stderr);
                report.lock().probes.push(log);
                if let Some(error) = issue {
                    return Err(error);
                }
                if !ok {
                    return Err(Verdict::Runtime);
                }
                if index == 1 {
                    return if go && description.trim() == "off" {
                        Ok(())
                    } else {
                        Err(Verdict::Runtime)
                    };
                }
                if self.profile.language == Language::Rust {
                    return if description.trim() == format!("syn {}", embedded::VERSION) {
                        Ok(())
                    } else {
                        Err(Verdict::Runtime)
                    };
                }
                let version = description
                    .split_whitespace()
                    .find_map(|part| {
                        semver::Version::parse(
                            part.trim_matches(|c: char| !c.is_ascii_digit() && c != '.'),
                        )
                        .ok()
                    })
                    .ok_or(Verdict::Runtime)?;
                let minimum = match self.profile.language {
                    Language::Csharp => semver::Version::new(8, 0, 0),
                    Language::Go => semver::Version::new(1, 23, 0),
                    Language::Python => semver::Version::new(3, 10, 0),
                    Language::Java => semver::Version::new(17, 0, 0),
                    _ => semver::Version::new(22, 13, 0),
                };
                if version < minimum || self.profile.preferred(&[&version.to_string()]).is_none() {
                    return Err(Verdict::Runtime);
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    fn pass(
        &self,
        report: &Mutex<Report>,
        phase: Phase,
        worker: &compile::Worker<'_>,
        stop: &impl Fn() -> bool,
    ) -> Result<Vec<Finding>, Verdict> {
        let sources = self.files(phase);
        let version = self.version(phase);
        let audit = phase == Phase::Audit;
        let (input, bytes, types) = if let Some(check) = &self.plan.types {
            let (bytes, receipt) = self.typed_input(phase, &sources, check)?;
            ("sources.json", bytes, Some(receipt))
        } else if self.plan.language == Language::Java {
            ("sources.bin", binary_input(&sources, version, audit)?, None)
        } else {
            ("sources.json", json_input(&sources, version, audit)?, None)
        };
        checked_folder(|root| {
            let input = root.join(input);
            worker.install(root)?;
            write_new(&input, &bytes)?;
            let log = invoke(
                &self.runtime,
                &self.plan.command,
                root,
                Duration::from_secs(self.plan.timeout),
                stop,
            )?;
            let result = parse(&sources, version, audit, types, &log.transcript);
            let stable = worker.intact(root) && write::matches(&input, Some(&bytes));
            report.lock().checks.push(Pass {
                phase,
                version: version.into(),
                files: sources.iter().map(|f| f.meta.id).collect(),
                complete: result.is_ok() && stable,
                issues: result.clone().unwrap_or_default(),
                log,
            });
            if !stable && !matches!(result, Err(Verdict::Unconfirmed)) {
                return Err(Verdict::Changed);
            }
            result
        })
    }

    pub(super) fn execute(
        &self,
        report: &Mutex<Report>,
        ctx: &JobCtx,
        stop: &impl Fn() -> bool,
    ) -> Result<Verdict, Verdict> {
        if stop() {
            return Err(Verdict::Cancelled);
        }
        if !self.current() {
            return Err(Verdict::Changed);
        }
        self.probe(report, stop)?;
        let worker = self.worker(report, stop)?;
        let mut baseline = vec![];
        let mut failed = false;
        for (i, &phase) in self.plan.phases.iter().enumerate() {
            if stop() {
                return Err(Verdict::Cancelled);
            }
            report.lock().phase = Some(phase);
            let findings = self.pass(report, phase, &worker, stop)?;
            ctx.handle
                .set_share(((i + 1) * 95 / self.plan.phases.len()) as u8);
            if phase == Phase::Before {
                if self.plan.action != Action::Scan
                    && (self.expected.is_empty() || findings != self.expected)
                {
                    return Err(Verdict::NotReproduced);
                }
                baseline = findings;
            } else if self.plan.action == Action::Scan {
                if findings != baseline {
                    return Err(Verdict::Unstable);
                }
            } else if phase == Phase::Audit {
                let same = report
                    .lock()
                    .checks
                    .iter()
                    .find(|p| p.phase == Phase::Full)
                    .is_some_and(|p| p.issues == findings);
                if !same {
                    return Err(Verdict::Unstable);
                }
            } else {
                failed |= !findings.is_empty();
            }
        }
        if stop() {
            return Err(Verdict::Cancelled);
        }
        if !self.runtime.unchanged() {
            return Err(Verdict::ToolChanged);
        }
        if !self.current() {
            return Err(Verdict::Changed);
        }
        let state = report.lock();
        if state.product_sha256.is_some() != self.plan.setup.is_some()
            || state.build.is_some()
                != (self.plan.setup.is_some() && self.plan.action == Action::Scan)
            || state.checks.len() != self.plan.phases.len()
            || state
                .checks
                .iter()
                .zip(&self.plan.phases)
                .any(|(p, phase)| !p.complete || p.phase != *phase)
            || state
                .checks
                .iter()
                .map(|p| p.log.folder.as_str())
                .collect::<BTreeSet<_>>()
                .len()
                != state.checks.len()
        {
            return Err(Verdict::Incomplete);
        }
        let total = self.before.len();
        if self.plan.action == Action::Scan {
            ctx.handle
                .set_counts(total - baseline.len(), baseline.len(), total);
            return Ok(if baseline.is_empty() {
                Verdict::AlreadyPassing
            } else {
                Verdict::Failed
            });
        }
        let errors = state
            .checks
            .iter()
            .find(|p| p.phase == Phase::Full)
            .ok_or(Verdict::Incomplete)?
            .issues
            .len();
        ctx.handle.set_counts(total - errors, errors, total);
        if failed {
            return Ok(Verdict::Failed);
        }
        if self.plan.phases != Phase::ALL
            || self.plan.changes.is_empty()
            || self.plan.after.is_none()
            || self.before.len() != self.after.len()
        {
            return Err(Verdict::Incomplete);
        }
        Ok(Verdict::Verified)
    }
}
