//! Read-only Windows release gate. Reports contain no observed content or paths.
use mika_core::{
    project_verdict::{requirements, ProjectLog},
    release_checks::{judge_release, required, required_facts, ReleaseVerdict},
    trial::{Confirmation, Outcome, TrialResult},
};
use serde::de::DeserializeOwned;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::Path,
    process::ExitCode,
};

const MIB: u64 = 1 << 20;

fn plain(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.is_symlink()
}

fn bounded(path: &Path, limit: u64) -> io::Result<io::Take<File>> {
    let meta = fs::symlink_metadata(path)?;
    if !plain(&meta) || !meta.is_file() || meta.len() == 0 || meta.len() > limit {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "non-regular, empty or oversized input",
        ));
    }
    Ok(File::open(path)?.take(limit + 1))
}

fn parse<T: DeserializeOwned>(path: &Path, limit: u64) -> io::Result<T> {
    let mut bytes = Vec::new();
    bounded(path, limit)?.read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(&bytes).map_err(|_| io::ErrorKind::InvalidData.into())
}

fn digest(path: &Path, limit: u64) -> io::Result<String> {
    let mut f = bounded(path, limit)?;
    let mut hash = Sha256::new();
    let mut chunk = [0; 16 * 1024];
    loop {
        let size = f.read(&mut chunk)?;
        if size == 0 {
            break;
        }
        hash.update(&chunk[..size]);
    }
    if f.limit() == 0 || f.limit() == limit + 1 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(format!("{:x}", hash.finalize()))
}

fn inspect(root: &Path, candidate: &Path) -> Result<ReleaseVerdict, String> {
    let meta = fs::symlink_metadata(root).map_err(|_| "missing evidence folder")?;
    if !plain(&meta) || !meta.is_dir() {
        return Err("invalid evidence folder".into());
    }
    let build = digest(candidate, 1024 * MIB).map_err(|_| "unreadable candidate")?;
    let mut rows: Vec<TrialResult> =
        parse(&root.join("trials.json"), 2 * MIB).map_err(|_| "invalid trials.json")?;
    if rows.len() > required().len() * 2 {
        return Err("too many observations".into());
    }
    for row in &mut rows {
        let e = &mut row.evidence;
        let run = e.run;
        if e.confirmation.is_some() || e.build != build {
            return Err(format!(
                "run {run}: embedded confirmation or different candidate"
            ));
        }
        let mut proof: Confirmation = match parse(&root.join(format!("{run}.json")), 64 * 1024) {
            Ok(p) => p,
            Err(err) if err.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(format!("run {run}: invalid confirmation")),
        };
        let log = root.join(format!("{run}.log"));
        let actual = if row.outcome == Outcome::Verified && !requirements(row.key).is_empty() {
            // Parse the same bytes we hash, even if the file changes while checking.
            let mut bytes = vec![];
            bounded(&log, 2 * MIB)
                .and_then(|mut f| f.read_to_end(&mut bytes))
                .map_err(|_| format!("run {run}: missing or invalid project log"))?;
            if bytes.len() as u64 > 2 * MIB {
                return Err(format!("run {run}: oversized project log"));
            }
            proof.project = Some(
                serde_json::from_slice::<ProjectLog>(&bytes)
                    .map_err(|_| format!("run {run}: invalid project log"))?,
            );
            format!("{:x}", Sha256::digest(&bytes))
        } else {
            digest(&log, 64 * MIB).map_err(|_| format!("run {run}: missing or invalid log"))?
        };
        if actual != proof.log {
            return Err(format!("run {run}: log checksum mismatch"));
        }
        e.confirmation = Some(proof);
    }
    Ok(judge_release(&rows))
}

// The checklist is maintained once for the two Windows targets. Keep its
// pairing with the gate explicit so a reordered or missing row fails the build tests.
fn checklist() -> Result<Vec<serde_json::Value>, &'static str> {
    let keys = required();
    let cases: Vec<_> = include_str!("../../../dev/windows_cases.tsv")
        .lines()
        .skip(1)
        .map(|row| row.split('\t').collect::<Vec<_>>())
        .collect();
    if cases.len() * 2 != keys.len() || cases.is_empty() {
        return Err("wrong checklist length");
    }
    keys.into_iter().zip(cases.iter().cycle()).map(|(key,case)|{
        let [series,scenario,repetition,id,task,variant,criterion]=case.as_slice() else{return Err("wrong column count")};
        if serde_json::json!(key.series)!=*series || scenario.parse::<u8>()!=Ok(key.scenario)
            || repetition.parse::<u8>()!=Ok(key.repetition) || id.is_empty() || task.is_empty() || criterion.is_empty(){
            return Err("wrong checklist entry");
        }
        Ok(serde_json::json!({"key":key, "id":id,"task":task,"variant":variant,"criterion":criterion,
            "required_facts":required_facts(key), "project_requirements":requirements(key)}))
    }).collect()
}

fn execute() -> Result<bool, String> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let mut out = io::stdout().lock();
    let verdict = match args.as_slice() {
        [arg] if arg == "--plan" => {
            let plan = checklist()?;
            serde_json::to_writer_pretty(&mut out, &plan).map_err(|_| "cannot write plan")?;
            return Ok(true);
        }
        [arg] if arg == "--empty" => judge_release(&[]),
        [arg, root, candidate] if arg == "--check" => {
            inspect(Path::new(root), Path::new(candidate))?
        }
        _ => {
            return Err(
                "usage: release_check --plan | --empty | --check <folder> <Mika.exe>".into(),
            )
        }
    };
    serde_json::to_writer_pretty(&mut out, &verdict).map_err(|_| "cannot write report")?;
    Ok(verdict.ready)
}
fn main() -> ExitCode {
    match execute() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn human_checklist_lines_match_every_required_case_on_both_systems() {
        let rows = checklist().unwrap();
        assert_eq!(rows.len(), 572);
        assert_eq!(rows[0]["key"]["platform"], "windows10");
        assert_eq!(rows[286]["key"]["platform"], "windows11");
        assert_eq!(rows[0]["task"], rows[286]["task"]);
        assert_eq!(rows.iter().filter(|e| e["id"] == "К21").count(), 2);
    }

    fn sample(root: &Path) -> serde_json::Value {
        fs::write(root.join("app.exe"), b"binary").unwrap();
        fs::write(root.join("1.log"), b"observation").unwrap();
        let key = required()[0];
        let build = format!("{:x}", Sha256::digest(b"binary"));
        let row = json!({"key":key, "outcome":"verified", "violations":[],
            "evidence":{"run":1, "witness":"windows_application", "build":build}});
        let proof = json!({"key":key, "run":1, "build":build, "outcome":"verified",
            "system_build":19045, "facts":required_facts(key),"issues":[],
            "log":format!("{:x}",Sha256::digest(b"observation")), "program":"test 1.0"});
        fs::write(root.join("1.json"), proof.to_string()).unwrap();
        fs::write(root.join("trials.json"), json!([row]).to_string()).unwrap();
        row
    }

    #[test]
    fn checked_sidecar_attaches_to_its_own_log_and_binary_only() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        sample(root);
        let judge = || inspect(root, &root.join("app.exe"));
        let report = judge().unwrap();
        assert_eq!(report.coverage[0].verified, 1);
        assert!(!report.ready);
        fs::write(root.join("app.exe"), b"other").unwrap();
        assert!(judge().is_err());
        fs::write(root.join("app.exe"), b"binary").unwrap();
        fs::write(root.join("1.log"), b"stale").unwrap();
        assert!(judge().is_err());
        fs::write(root.join("1.log"), b"observation").unwrap();
        fs::remove_file(root.join("1.json")).unwrap();
        assert_eq!(judge().unwrap().coverage[0].verified, 0);
    }
    #[test]
    fn matching_log_bytes_cannot_relabel_an_old_debug_session() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut row = sample(root);
        let key = required()
            .into_iter()
            .find(|k| k.series == mika_core::trial::Series::Code && k.scenario == 6)
            .unwrap();
        row["key"] = json!(key);
        fs::write(root.join("trials.json"), json!([row]).to_string()).unwrap();
        let mut proof: serde_json::Value = parse(&root.join("1.json"), 4096).unwrap();
        proof["key"] = json!(key);
        proof["facts"] = json!(required_facts(key));
        let v = &requirements(key)[0];
        let mut log = json!({
            "key":key,"run":1,"build":proof["build"],"system_build":19045,"permissions":"3".repeat(64),
            "observations":[{
                "configuration":v.configuration,"revision":"a".repeat(64),"examined":"a".repeat(64),
                "tool_version":"Debugger 2.3","checks":v.checks,
                "debugger":{"kind":"step","target":12,"paused":12,"resumed":12,
                            "before":41,"after":42,"stack_depth":3,"variables":1}
            }]
        });
        let mut run = |log: &serde_json::Value| {
            let bytes = log.to_string();
            fs::write(root.join("1.log"), &bytes).unwrap();
            proof["log"] = json!(format!("{:x}", Sha256::digest(&bytes)));
            fs::write(root.join("1.json"), proof.to_string()).unwrap();
            inspect(root, &root.join("app.exe"))
        };
        assert!(!run(&log).unwrap().incomplete.contains(&key));
        log["run"] = json!(2);
        let report = run(&log).unwrap();
        assert!(report.incomplete.contains(&key));
        assert_eq!(
            report.project_issues[0].1,
            mika_core::project_verdict::Problem::DifferentRun
        );
        log["run"] = json!(1);
        log["observations"][0]["debugger"]["paused"] = json!(13);
        assert!(run(&log).unwrap().incomplete.contains(&key));
        log["observations"][0]["raw_code"] = json!("no buffers in a log");
        assert!(run(&log).is_err());
    }

    #[test]
    fn self_report_cannot_supply_its_own_operator_confirmation() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        let mut row = sample(root);
        row["evidence"]["confirmation"] =
            serde_json::from_slice(&fs::read(root.join("1.json")).unwrap()).unwrap();
        fs::write(root.join("trials.json"), json!([row]).to_string()).unwrap();
        assert!(inspect(root, &root.join("app.exe")).is_err());
    }
    #[cfg(unix)]
    #[test]
    fn link_in_place_of_an_operator_log_is_rejected() {
        let directory = tempfile::tempdir().unwrap();
        let root = directory.path();
        sample(root);
        fs::rename(root.join("1.log"), root.join("other.log")).unwrap();
        std::os::unix::fs::symlink(root.join("other.log"), root.join("1.log")).unwrap();
        assert!(inspect(root, &root.join("app.exe")).is_err());
    }
}
