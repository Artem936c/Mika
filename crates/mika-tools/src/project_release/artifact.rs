//! Build the fixed dependency-free Rust library and runner in two distinct
//! private directories. No copy of a prior target folder is ever consulted.
use super::*;
use crate::{
    document_probe::load_bytes,
    project_review::Verdict,
    project_run::{blocked, check_cargo_parents, invoke},
    project_snapshot::private_folder,
};
use std::{
    io::{Cursor, Write},
    time::Duration,
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

const DRIVER: &str = "src/bin/mika-esc.rs";
const LIB: &str = "libescape_demo.rlib";
const MAX_PRODUCT: u64 = 16 * 1024 * 1024;

fn problem(verdict: Verdict) -> Reason {
    match verdict {
        Verdict::Unconfirmed => Reason::Unconfirmed,
        Verdict::Cancelled => Reason::Revoked,
        Verdict::ToolChanged | Verdict::Runtime => Reason::MissingRuntime,
        _ => Reason::Changed,
    }
}

fn fixed_driver(version: &str) -> String {
    format!(
        r#"fn main() {{
    let edge = escape_demo::first_stop("D0 U150 D600");
    let hold = escape_demo::first_stop("D0 D65 D120 U400");
    assert_eq!(edge, 600);
    assert_eq!(hold, -1);
    println!("mika-esc {version} {{edge}} {{hold}}");
}}
"#
    )
}

fn instructions(version: &str, commands: &[Program; 3], expected: &str) -> String {
    let library = commands[0].args.join(" ");
    let build = commands[1].args.join(" ");
    let run = if cfg!(windows) {
        r".\mika-esc.exe"
    } else {
        "./mika-esc"
    };
    format!(
        r#"# Mika Esc · {version}

Сборка для {os} · {arch}. Установи Rust от 1.70 и системный линкер.
Распакуй архив в пустую папку. Для повторной сборки перейди в source.
Две команды rustc собирают библиотеку и программу. Последняя запускает проверку.
Сверь версию и вывод. Контрольные суммы файлов указаны в SHA256SUMS.

Built for {os} · {arch}. Use Rust 1.70 or newer and a system linker.
Extract into an empty folder. To rebuild, start in source.
The two rustc commands build the library and runner. Run the check and
compare the version and output. SHA256SUMS lists the packaged file digests.

```
rustc {library}
rustc {build}
{run}
```

## Ожидается · Expected

```
{expected}
```
"#,
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH
    )
}

impl Pending {
    pub(super) fn plan(snapshot: &ProjectSnapshot, material: Material) -> Result<Self, Reason> {
        let Material {
            edition,
            tree: mut src,
            profile,
        } = material;
        if edition.language != Language::Rust {
            return Err(Reason::Unsupported);
        }
        let runtime = Recheck::prepare(snapshot, edition.profile, profile)?;
        let commands = runtime
            .runtime()
            .rust_release()
            .ok_or(Reason::MissingRuntime)?;
        let expected = format!("mika-esc {} 600 -1", edition.version);
        let driver = fixed_driver(&edition.version);
        if src.0.insert(DRIVER.into(), driver.clone()).is_some() {
            return Err(Reason::Conflict);
        }
        let plan = BuildPlan {
            ticket: new_ticket()?,
            instructions: instructions(&edition.version, &commands, &expected),
            edition,
            tools: runtime.tools().to_vec(),
            probes: runtime.probes().to_vec(),
            commands,
            driver,
            expected,
        };
        Ok(Self {
            plan,
            src,
            runtime,
            created: Instant::now(),
        })
    }

    fn once(&self, stop: &impl Fn() -> bool) -> Result<(Attempt, Vec<u8>), Reason> {
        let folder = private_folder(&std::env::temp_dir(), "mika-сборка ")?;
        let root = folder.path();
        check_cargo_parents(root).map_err(problem)?;
        self.src.write(root)?;
        let [library, compile, smoke] = &self.plan.commands;
        let product = root.join(&smoke.executable);
        let lib = root.join(LIB);
        if lib.try_exists().unwrap_or(true) || product.try_exists().unwrap_or(true) {
            return Err(Reason::Conflict);
        }
        let execute = |command: &Program| -> Result<CommandLog, Reason> {
            if !self.src.unchanged(root) {
                return Err(Reason::Changed);
            }
            let log = invoke(
                self.runtime.runtime(),
                command,
                root,
                Duration::from_secs(90),
                stop,
            )
            .map_err(problem)?;
            if let Some(failure) = blocked(&log.transcript) {
                return Err(problem(failure));
            }
            if log.transcript.exit != Some(0) || !self.src.unchanged(root) {
                return Err(Reason::Changed);
            }
            Ok(log)
        };
        let library = execute(library)?;
        let rlib = load_bytes(&lib, MAX_PRODUCT)?;
        if rlib.is_empty() || product.try_exists().unwrap_or(true) {
            return Err(Reason::Changed);
        }
        let build = execute(compile)?;
        let binary = load_bytes(&product, MAX_PRODUCT)?;
        if binary.is_empty() || load_bytes(&lib, MAX_PRODUCT)? != rlib {
            return Err(Reason::Changed);
        }
        let smoke = execute(smoke)?;
        if smoke.transcript.stdout.trim_end_matches(['\r', '\n']) != self.plan.expected
            || !smoke.transcript.stderr.is_empty()
            || load_bytes(&product, MAX_PRODUCT)? != binary
        {
            return Err(Reason::Changed);
        }
        let attempt = Attempt {
            library,
            build,
            smoke,
            sha256: digest(&binary),
        };
        folder.close().map_err(|_| Reason::Unconfirmed)?;
        Ok((attempt, binary))
    }

    pub(super) fn build(&self, stop: impl Fn() -> bool) -> Result<Package, Reason> {
        let probes = self.runtime.probe(&stop).map_err(problem)?;
        let (first, binary) = self.once(&stop)?;
        let (second, _) = self.once(&stop)?;
        if stop() {
            return Err(Reason::Revoked);
        }
        if !self.runtime.runtime().unchanged() || first.build.folder == second.build.folder {
            return Err(Reason::Changed);
        }
        let name = self.plan.commands[2]
            .executable
            .to_str()
            .ok_or(Reason::Unsupported)?;
        let product = FileEvidence::of(&format!("bin/{name}"), &binary);
        let bytes = archive(&self.plan, &self.src, &product, &binary)?;
        let evidence = ReleaseEvidence {
            ticket: self.plan.ticket.clone(),
            edition: self.plan.edition.clone(),
            probes,
            runs: vec![first, second],
            expected: self.plan.expected.clone(),
            instructions: self.plan.instructions.clone(),
            product,
            archive: FileEvidence::of(
                &format!("mika-esc-{}.zip", &self.plan.edition.version[..12]),
                &bytes,
            ),
        };
        Ok(Package { evidence, bytes })
    }
}

fn archive(
    plan: &BuildPlan,
    src: &Tree,
    product: &FileEvidence,
    binary: &[u8],
) -> Result<Vec<u8>, Reason> {
    use std::collections::BTreeMap;
    let mut parts: BTreeMap<_, _> = src
        .0
        .iter()
        .map(|(path, text)| (format!("source/{path}"), text.as_bytes()))
        .collect();
    parts.insert(product.name.clone(), binary);
    parts.insert("README.md".into(), plan.instructions.as_bytes());
    let sums = parts
        .iter()
        .map(|(path, bytes)| format!("{}  {path}\n", digest(bytes)))
        .collect::<String>();
    parts.insert("SHA256SUMS".into(), sums.as_bytes());
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    for (path, bytes) in &parts {
        if path.contains(['\\', ':', '\0']) || path.split('/').any(|p| matches!(p, "" | "." | ".."))
        {
            return Err(Reason::Outside);
        }
        let mode = if *path == product.name { 0o755 } else { 0o644 };
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .unix_permissions(mode);
        zip.start_file(path, options)
            .map_err(|_| Reason::CopyFailed)?;
        zip.write_all(bytes).map_err(|_| Reason::CopyFailed)?;
    }
    let payload = zip.finish().map_err(|_| Reason::CopyFailed)?.into_inner();
    let mut check = zip::ZipArchive::new(Cursor::new(&payload)).map_err(|_| Reason::CopyFailed)?;
    for (name, expected) in parts {
        let mut entry = check.by_name(&name).map_err(|_| Reason::CopyFailed)?;
        if entry.size() != expected.len() as u64 {
            return Err(Reason::Changed);
        }
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|_| Reason::CopyFailed)?;
        if bytes != expected {
            return Err(Reason::Changed);
        }
    }
    drop(check);
    Ok(payload)
}
