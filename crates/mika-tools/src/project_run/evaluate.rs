use super::*;
use crate::{
    project_contracts::{Observed, Trial},
    project_examples::Tree,
    project_process::{launch, End, Transcript},
    project_review::{parse_values, required, review_patch},
};
use std::{fs, io::Write, path::Path};

fn workspace() -> Result<tempfile::TempDir, Verdict> {
    crate::project_snapshot::private_folder(&std::env::temp_dir(), "mika-check-")
        .map_err(|_| Verdict::Runtime)
}

pub(crate) fn blocked(output: &Transcript) -> Option<Verdict> {
    match output.end {
        End::Unknown | End::Descendants => Some(Verdict::Unconfirmed),
        End::Cancelled => Some(Verdict::Cancelled),
        End::Timeout => Some(Verdict::TimedOut),
        End::SpawnFailed => Some(Verdict::Runtime),
        End::Exited if !output.evidence() => Some(Verdict::Incomplete),
        End::Exited => None,
    }
}

pub(crate) fn invoke(
    runtime: &Runtime,
    program: &Program,
    dir: &Path,
    timeout: Duration,
    stop: &impl Fn() -> bool,
) -> Result<CommandLog, Verdict> {
    if stop() {
        return Err(Verdict::Cancelled);
    }
    let executable = if program.product {
        let p = dir.join(&program.executable);
        if p.parent() != Some(dir)
            || !crate::document_probe::ordinary(&p).is_ok_and(|m| m.is_file())
        {
            return Err(Verdict::Changed);
        }
        p
    } else {
        if !runtime.tools.iter().any(|t| t.path == program.executable) || !runtime.unchanged() {
            return Err(Verdict::ToolChanged);
        }
        program.executable.clone()
    };
    let transcript = launch(
        &executable,
        &program.args,
        dir,
        &runtime.paths,
        timeout,
        stop,
    );
    Ok(CommandLog {
        program: executable.display().to_string(),
        args: program.args.clone(),
        folder: dir.display().to_string(),
        transcript,
    })
}

fn sql(
    tree: &Tree,
    phase: Phase,
    dir: &Path,
    stop: &impl Fn() -> bool,
) -> Result<CommandLog, Verdict> {
    // Only the compiled query or its known one-line variant can get here.
    // No database path, attachment, extension or user SQL crosses this API.
    let started = Instant::now();
    let db = rusqlite::Connection::open_in_memory().map_err(|_| Verdict::Runtime)?;
    db.execute_batch("PRAGMA temp_store=MEMORY; PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")
        .map_err(|_| Verdict::Runtime)?;
    let mut query = db
        .prepare(&tree.0["gesture.sql"])
        .map_err(|_| Verdict::Runtime)?;
    if !query.readonly() || query.column_count() != 1 {
        return Err(Verdict::Runtime);
    }
    let mut stdout = String::new();
    for (i, sample) in required(phase).iter().enumerate() {
        if stop() {
            return Err(Verdict::Cancelled);
        }
        let values = sample.events.split_whitespace().collect::<Vec<_>>();
        let arg = serde_json::to_string(&values).map_err(|_| Verdict::Runtime)?;
        let result: i64 = query
            .query_row([arg], |row| row.get(0))
            .map_err(|_| Verdict::Runtime)?;
        stdout.push_str(&format!("{i}\t{result}\n"));
    }
    Ok(CommandLog {
        program: format!("SQLite {}", rusqlite::version()),
        args: vec![":memory:".into(), "gesture.sql".into()],
        folder: dir.display().to_string(),
        transcript: Transcript {
            pid: None,
            end: End::Exited,
            exit: Some(rusqlite::ffi::SQLITE_OK),
            tree_empty: true,
            elapsed_ms: started.elapsed().as_millis() as u64,
            stdout,
            stderr: String::new(),
            complete: true,
            redacted: false,
        },
    })
}

fn valid_runtime(profile: &Profile, output: &Transcript) -> bool {
    let description = format!("{} {}", output.stdout, output.stderr);
    if description.trim().is_empty() {
        return false;
    }
    let version = description.split_whitespace().find_map(|token| {
        let digits = token.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
        semver::Version::parse(digits).ok()
    });
    let Some(version) = version else {
        return false;
    };
    if !match profile.language {
        Language::Rust => version >= semver::Version::new(1, 70, 0),
        Language::Typescript => version >= semver::Version::new(22, 6, 0),
        Language::Powershell => version.major >= 7,
        Language::Java => version.major >= 17,
        _ => true,
    } {
        return false;
    }
    profile.preferred(&[&version.to_string()]).is_some()
}

pub(super) fn probe(
    prepared: &Prepared,
    mut observe: impl FnMut(CommandLog),
    stop: &impl Fn() -> bool,
) -> Result<(), Verdict> {
    let dir = workspace()?;
    for (i, command) in prepared.runtime.probes.iter().enumerate() {
        let entry = invoke(
            &prepared.runtime,
            command,
            dir.path(),
            Duration::from_secs(15),
            stop,
        )?;
        let mut verdict = blocked(&entry.transcript);
        if verdict.is_none()
            && (entry.transcript.exit != Some(0)
                || (i == 1
                    && prepared.profile.language == Language::Go
                    && entry.transcript.stdout.trim() != "off")
                || ((i == 0 || prepared.profile.language == Language::Rust)
                    && !valid_runtime(&prepared.profile, &entry.transcript)))
        {
            verdict = Some(Verdict::Runtime);
        }
        observe(entry);
        if let Some(problem) = verdict {
            return Err(problem);
        }
    }
    dir.close().map_err(|_| Verdict::Unconfirmed)
}

pub(crate) fn check_cargo_parents(dir: &Path) -> Result<(), Verdict> {
    // Cargo reads ancestor configuration independently of CARGO_HOME.
    for ancestor in dir.ancestors() {
        for file in [".cargo/config", ".cargo/config.toml"] {
            if ancestor.join(file).try_exists().unwrap_or(true) {
                return Err(Verdict::Runtime);
            }
        }
    }
    Ok(())
}

fn extra_checks(
    prepared: &Prepared,
    view: &Mutex<RunView>,
    phase: Phase,
    stop: &impl Fn() -> bool,
) -> Result<(), Verdict> {
    let Some(contract) = &prepared.plan.contract else {
        return Ok(());
    };
    for step in contract
        .steps
        .iter()
        .filter(|step| step.kind.stage() == phase)
    {
        if stop() {
            return Err(Verdict::Cancelled);
        }
        if !prepared.input.current() {
            return Err(Verdict::Changed);
        }
        let tree = step
            .kind
            .tree(&prepared.lesson)
            .map_err(|_| Verdict::Changed)?;
        let outcome = trial(prepared, step, &tree, stop)?;
        let ok = outcome.accepted;
        view.lock()
            .contract
            .as_mut()
            .ok_or(Verdict::Incomplete)?
            .checks
            .push(outcome);
        if !ok {
            return Err(Verdict::Failed);
        }
    }
    Ok(())
}

pub(super) fn trial(
    prepared: &Prepared,
    step: &Trial,
    tree: &Tree,
    stop: &impl Fn() -> bool,
) -> Result<Observed, Verdict> {
    if tree.version() != step.version {
        return Err(Verdict::Changed);
    }
    let dir = crate::project_snapshot::private_folder(&std::env::temp_dir(), "mika-проверка ")
        .map_err(|_| Verdict::Runtime)?;
    check_cargo_parents(dir.path())?;
    tree.write(dir.path()).map_err(|_| Verdict::Runtime)?;
    if !tree.unchanged(dir.path()) {
        return Err(Verdict::Changed);
    }
    let log = invoke(
        &prepared.runtime,
        &step.command,
        dir.path(),
        Duration::from_secs(MAX_PHASE),
        stop,
    )?;
    let failure = blocked(&log.transcript);
    let outcome = step.observe(log);

    if !tree.unchanged(dir.path()) {
        return Err(Verdict::Changed);
    }
    dir.close().map_err(|_| Verdict::Unconfirmed)?;
    if let Some(issue) = failure {
        return Err(issue);
    }
    Ok(outcome)
}

pub(super) fn batch(
    prepared: &Prepared,
    step: &Batch,
    phase_tree: &Tree,
    result: &mut TestResult,
    stop: &impl Fn() -> bool,
) -> Result<(), Verdict> {
    let dir = workspace()?;
    let tree = if step.phase == Phase::Audit {
        phase_tree.with_audit(prepared.lesson.language)
    } else {
        phase_tree.clone()
    };
    tree.write(dir.path()).map_err(|_| Verdict::Runtime)?;
    if prepared.profile.language == Language::Rust {
        check_cargo_parents(dir.path())?;
    }
    if let Some(config) = &prepared.runtime.dotnet_config {
        fs::File::options()
            .create_new(true)
            .write(true)
            .open(dir.path().join("gesture.runtimeconfig.json"))
            .and_then(|mut f| f.write_all(config.as_bytes()))
            .map_err(|_| Verdict::Runtime)?;
    }
    if prepared.profile.language == Language::Sql {
        result.log.push(sql(&tree, step.phase, dir.path(), stop)?);
    }
    let started = Instant::now();
    for (i, program) in step.commands.iter().enumerate() {
        if !tree.unchanged(dir.path()) {
            return Err(Verdict::Changed);
        }
        let limit = Duration::from_secs(MAX_PHASE)
            .checked_sub(started.elapsed())
            .ok_or(Verdict::TimedOut)?;
        let log = invoke(&prepared.runtime, program, dir.path(), limit, stop)?;
        result.exit = log.transcript.exit;
        let failed = blocked(&log.transcript);
        result.log.push(log);
        if let Some(problem) = failed {
            return Err(problem);
        }
        if i + 1 < step.commands.len() && result.exit != Some(0) {
            return Err(Verdict::Runtime);
        }
    }
    if !tree.unchanged(dir.path()) {
        return Err(Verdict::Changed);
    }
    let run = &result.log.last().ok_or(Verdict::Incomplete)?.transcript;
    let parsed = if prepared.lesson.language == Language::Rust {
        prepared.lesson.regression().parse(&run.stdout, step.phase)
    } else {
        parse_values(&run.stdout, step.phase)
    };
    result.exit = run.exit;
    result.cases = parsed.cases;
    result.filtered = parsed.filtered;
    result.report_complete = parsed.complete && run.evidence();
    dir.close().map_err(|_| Verdict::Unconfirmed)?;
    if !result.report_complete {
        return Err(Verdict::Incomplete);
    }
    if step.phase == Phase::Before && result.failed() > 0 {
        let expected_exit = if prepared.profile.language == Language::Rust {
            101
        } else {
            0
        };
        if result.exit != Some(expected_exit) {
            return Err(Verdict::NotReproduced);
        }
    }
    Ok(())
}

pub(super) fn test_result(prepared: &Prepared, phase: Phase, tree: &Tree) -> TestResult {
    TestResult {
        libtest: prepared.lesson.language == Language::Rust,
        regression: prepared.lesson.regression(),
        phase,
        version: tree.version(),
        suite: prepared.plan.suite.clone(),
        filter: prepared.lesson.regression().filter(phase),
        filtered: 0,
        exit: None,
        report_complete: false,
        cases: vec![],
        log: vec![],
    }
}

pub(super) fn execute(
    prepared: &Prepared,
    view: &Mutex<RunView>,
    ctx: &JobCtx,
    stop: impl Fn() -> bool,
) -> Verdict {
    if stop() {
        return Verdict::Cancelled;
    }
    if prepared.created.elapsed() > TICKET_TTL || !prepared.input.current() {
        return Verdict::Changed;
    }
    if let Err(failure) = probe(prepared, |log| view.lock().probes.push(log), &stop) {
        return failure;
    }
    let plan = &prepared.plan;
    let before = &prepared.lesson.before;
    let after = &prepared.lesson.after;
    for (i, step) in plan.batches.iter().enumerate() {
        if stop() {
            return Verdict::Cancelled;
        }
        if !prepared.input.current() {
            return Verdict::Changed;
        }
        let phase = step.phase;
        let tree = if phase == Phase::Before {
            before
        } else {
            after
        };
        view.lock().phase = Some(phase);
        ctx.handle
            .set_note(&format!("{} / {}", i + 1, plan.batches.len()));
        ctx.handle.set_share((90 * i / plan.batches.len()) as u8);
        let mut test = test_result(prepared, phase, tree);
        let attempt = batch(prepared, step, tree, &mut test, &stop);
        let baseline = (phase == Phase::Before).then(|| test.baseline()).flatten();
        view.lock().tests.push(test);
        if let Err(verdict) = attempt {
            return verdict;
        }
        if let Err(verdict) = extra_checks(prepared, view, phase, &stop) {
            return verdict;
        }
        if phase == Phase::Before {
            match (baseline, &plan.diff) {
                (None, Some(diff)) => view.lock().diff = Some(diff.clone()),
                (Some(Verdict::AlreadyPassing), None) => {}
                (Some(Verdict::AlreadyPassing), Some(_)) | (None, None) => {
                    return Verdict::NotReproduced
                }
                (Some(other), _) => return other,
            }
        }
    }
    if stop() {
        return Verdict::Cancelled;
    }
    if !prepared.input.current() {
        return Verdict::Changed;
    }
    if !prepared.runtime.unchanged() {
        return Verdict::ToolChanged;
    }
    let report = view.lock();
    if plan.contract.is_some()
        && !report
            .contract
            .as_ref()
            .is_some_and(ContractReport::complete)
    {
        return Verdict::Incomplete;
    }
    if plan.diff.is_none() {
        if report
            .tests
            .iter()
            .all(|t| t.complete() && t.failed() == 0 && t.exit == Some(0))
        {
            return Verdict::AlreadyPassing;
        }
        return Verdict::Failed;
    }
    review_patch(
        &plan.version,
        &before.version(),
        &after.version(),
        &plan.suite,
        &report.tests,
    )
}
