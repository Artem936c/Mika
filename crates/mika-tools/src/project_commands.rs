//! Immutable offline command recipes. This file has no command parser.
//! Every executable and argument comes from an installed SDK, a known
//! output of a fixed compiler, or the test contract compiled into Mika.
mod typescript;

use crate::{
    project_profiles::{Language, Profile},
    project_review::{required, Phase},
    project_snapshot::sensitive,
};
use serde::Serialize;
use std::{
    env, fs,
    io::Read,
    path::{Path, PathBuf},
};

#[derive(Debug, Clone, Serialize)]
pub struct Tool {
    pub path: PathBuf,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Program {
    pub executable: PathBuf,
    pub args: Vec<String>,
    pub product: bool,
}

impl Program {
    fn new(executable: &Path, args: &[&str]) -> Self {
        Self {
            executable: executable.to_owned(),
            args: args.iter().map(|s| s.to_string()).collect(),
            product: false,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Runtime {
    pub tools: Vec<Tool>,
    pub probes: Vec<Program>,
    pub paths: Vec<PathBuf>,
    commands: Vec<Program>,
    language: Language,
    pub dotnet_config: Option<String>,
}

fn local(path: &Path) -> bool {
    let Some(raw) = path.to_str() else {
        return false;
    };
    path.is_absolute()
        && crate::project_snapshot::local_drive(path)
        && !raw.starts_with(r"\\")
        && !raw.starts_with("//")
        && !sensitive(raw)
        && !raw.chars().any(char::is_control)
}

fn resolve(path: &Path, roots: &[String]) -> Option<PathBuf> {
    if !local(path) {
        return None;
    }
    #[cfg(windows)]
    if crate::document_probe::ordinary(path).is_err() {
        return None;
    }
    let path = fs::canonicalize(path).ok()?;
    #[cfg(windows)]
    let path = PathBuf::from(
        path.to_str()?
            .strip_prefix(r"\\?\")
            .unwrap_or(path.to_str()?),
    );
    if !local(&path)
        || roots.iter().any(|r| {
            let parent = Path::new(r);
            let canonical = fs::canonicalize(parent).ok();
            path.starts_with(parent)
                || canonical.is_some_and(|p| {
                    #[cfg(windows)]
                    let p = PathBuf::from(p.to_string_lossy().trim_start_matches(r"\\?\"));
                    path.starts_with(p)
                })
        })
    {
        return None;
    }
    Some(path)
}

fn native(name: &str) -> String {
    format!("{name}{}", env::consts::EXE_SUFFIX)
}

fn locate(name: &str, roots: &[String]) -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .take(128)
        .find_map(|dir| {
            let p = resolve(&dir.join(native(name)), roots)?;
            if !p.is_file() {
                return None;
            }
            #[cfg(windows)]
            if p.extension()
                .is_none_or(|ext| !ext.eq_ignore_ascii_case("exe"))
            {
                return None;
            }
            Some(p)
        })
}

fn rust_bin(profile: &Profile, roots: &[String]) -> Option<PathBuf> {
    // Never call a rustup proxy. A proxy may fetch a toolchain on first use
    // or use a directory override. Select an installed pair directly.
    let home = env::var_os("RUSTUP_HOME").map(PathBuf::from).or_else(|| {
        env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
            .map(|home| PathBuf::from(home).join(".rustup"))
    });
    let mut bins = vec![];
    if let Some(home) = home.and_then(|p| resolve(&p.join("toolchains"), roots)) {
        for dir in fs::read_dir(home).ok()?.flatten().take(64) {
            let label = dir.file_name().to_string_lossy().to_string();
            if cfg!(windows) != label.contains("windows")
                || cfg!(target_arch = "x86_64") != label.contains("x86_64")
            {
                continue;
            }
            if !label.starts_with("stable-")
                && profile.preferred(&[label.split('-').next()?]).is_none()
            {
                continue;
            }
            if let Some(bin) = resolve(&dir.path().join("bin"), roots) {
                if bin.join(native("rustc")).is_file() && bin.join(native("cargo")).is_file() {
                    let pinned = profile
                        .sdk
                        .as_deref()
                        .is_some_and(|s| s.starts_with(|c: char| c.is_ascii_digit()));
                    bins.push((label.starts_with("stable-") == pinned, bin));
                }
            }
        }
    }
    bins.sort();
    if let Some((_, bin)) = bins.first() {
        return Some(bin.clone());
    }
    let cargo = locate("cargo", roots)?;
    let bin = cargo.parent()?;
    (!bin.join(native("rustup")).exists() && bin.join(native("rustc")).is_file())
        .then(|| bin.to_owned())
}

fn version_dir(root: &Path) -> Option<(semver::Version, PathBuf)> {
    fs::read_dir(root)
        .ok()?
        .flatten()
        .take(64)
        .filter_map(|item| {
            let v = semver::Version::parse(item.file_name().to_str()?).ok()?;
            v.pre.is_empty().then(|| (v, item.path()))
        })
        .max_by(|a, b| a.0.cmp(&b.0))
}

fn kotlin_files(roots: &[String]) -> Option<(Vec<PathBuf>, PathBuf)> {
    let home = env::var_os("KOTLIN_HOME").map(PathBuf::from).or_else(|| {
        env::split_paths(&env::var_os("PATH")?)
            .take(128)
            .find_map(|dir| {
                let bin = resolve(&dir, roots)?;
                let home = bin.parent()?;
                home.join("lib/kotlin-compiler.jar")
                    .is_file()
                    .then(|| home.to_owned())
            })
    })?;
    let home = resolve(&home, roots)?;
    let lib = if home.join("lib").is_dir() {
        home.join("lib")
    } else {
        home
    };
    let stdlib = resolve(&lib.join("kotlin-stdlib.jar"), roots)?;
    let mut jars = vec![];
    for name in [
        "kotlin-compiler.jar",
        "kotlin-compiler-embeddable.jar",
        "kotlin-stdlib.jar",
        "kotlin-script-runtime.jar",
        "kotlin-reflect.jar",
        "kotlin-daemon-embeddable.jar",
        "trove4j.jar",
        "kotlinx-coroutines-core-jvm.jar",
        "annotations.jar",
        "annotations-13.0.jar",
    ] {
        if let Some(path) = resolve(&lib.join(name), roots) {
            jars.push(path);
        }
    }
    if !jars.iter().any(|p| {
        p.file_name()
            .is_some_and(|s| s.to_string_lossy().starts_with("kotlin-compiler"))
    }) {
        return None;
    }
    Some((jars, stdlib))
}

fn fingerprint(path: &Path) -> Option<String> {
    let mut file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() == 0 || meta.len() > 256 * 1024 * 1024 {
        return None;
    }
    let mut digest = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = [0; 32 * 1024];
    let mut read = 0;
    loop {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            break;
        }
        read += n as u64;
        if read > meta.len() {
            return None;
        }
        digest.update(&buf[..n]);
    }
    let now = fs::metadata(path).ok()?;
    if read != meta.len()
        || now.len() != meta.len()
        || now.modified().ok()? != meta.modified().ok()?
    {
        return None;
    }
    let digest = digest.finish();
    use std::fmt::Write;
    let mut out = String::with_capacity(64);
    for b in digest.as_ref() {
        write!(out, "{b:02x}").ok()?;
    }
    Some(out)
}

impl Runtime {
    fn pin(&mut self, path: &Path, roots: &[String]) -> Option<PathBuf> {
        let path = resolve(path, roots)?;
        let sha256 = fingerprint(&path)?;
        self.tools.push(Tool {
            path: path.clone(),
            sha256,
        });
        Some(path)
    }

    pub fn resolve(profile: &Profile, roots: &[String]) -> Option<Self> {
        use Language::*;
        let language = profile.language;
        let mut r = Self {
            tools: vec![],
            probes: vec![],
            paths: vec![],
            commands: vec![],
            language,
            dotnet_config: None,
        };
        if language == Sql {
            return Some(r);
        }
        let name = language.tool();
        let driver = if language == Rust {
            rust_bin(profile, roots)?.join(native("cargo"))
        } else {
            locate(name, roots)?
        };
        let driver = r.pin(&driver, roots)?;
        let bin = driver.parent()?;
        r.paths.push(bin.to_owned());
        let probe: &[&str] = match language {
            Php => &["-n", "--version"],
            Go => &["version"],
            Java | Kotlin => &["-version"],
            Python => &["-I", "-S", "--version"],
            Powershell => &["-NoLogo", "-NoProfile", "-NonInteractive", "-Version"],
            _ => &["--version"],
        };
        r.probes.push(Program::new(&driver, probe));
        let args: &[&str] = match language {
            Rust => {
                let rustc = r.pin(&bin.join(native("rustc")), roots)?;
                r.probes.push(Program::new(&rustc, &["--version"]));
                &["test", "--locked", "--offline", "--test"]
            }
            Python => &["-I", "-S", "gesture.py"],
            Javascript | Web => &["check.mjs"],
            Typescript => &["--experimental-strip-types", "gesture.ts"],
            Php => &["-n", "gesture.php"],
            Go => {
                r.probes
                    .push(Program::new(&driver, &["env", "GOTELEMETRY"]));
                &["run", "gesture.go"]
            }
            Java => &["Gesture.java"],
            Powershell => &[
                "-NoLogo",
                "-NoProfile",
                "-NonInteractive",
                "-File",
                "gesture.ps1",
            ],
            C | Cpp => {
                let product = native("gesture");
                let (standard, source) = if language == C {
                    ("-std=c17", "gesture.c")
                } else {
                    ("-std=c++17", "gesture.cpp")
                };
                r.commands
                    .push(Program::new(&driver, &[standard, source, "-o", &product]));
                r.commands.push(Program {
                    executable: PathBuf::from(product),
                    args: vec![],
                    product: true,
                });
                return Some(r);
            }
            Csharp => {
                let (_, sdk) = version_dir(&bin.join("sdk"))?;
                let (version, dotnet) = version_dir(&bin.join("shared/Microsoft.NETCore.App"))?;
                let compiler = r.pin(&sdk.join("Roslyn/bincore/csc.dll"), roots)?;
                let mut build = Program::new(
                    &driver,
                    &[
                        compiler.to_str()?,
                        "/nologo",
                        "/target:exe",
                        "/out:gesture.dll",
                    ],
                );
                for dependency in [
                    "System.Runtime.dll",
                    "System.Private.CoreLib.dll",
                    "System.Console.dll",
                ] {
                    let reference = r.pin(&dotnet.join(dependency), roots)?;
                    build.args.push(format!("/r:{}", reference.to_str()?));
                }
                build.args.push("Gesture.cs".into());
                r.commands.push(build);
                r.dotnet_config = Some(serde_json::json!({
                    "runtimeOptions":{"tfm":format!("net{}.{}",version.major,version.minor),
                        "framework":{"name":"Microsoft.NETCore.App","version":version.to_string()}}
                }).to_string());
                &["gesture.dll"]
            }
            Kotlin => {
                let (jars, stdlib) = kotlin_files(roots)?;
                for jar in &jars {
                    r.pin(jar, roots)?;
                }
                let cp = env::join_paths(&jars).ok()?;
                let classes = env::join_paths([Path::new("classes"), &stdlib]).ok()?;
                let mut compiler = Program::new(
                    &driver,
                    &[
                        "-Xmx512m",
                        "-cp",
                        cp.to_str()?,
                        "org.jetbrains.kotlin.cli.jvm.K2JVMCompiler",
                    ],
                );
                let mut version = compiler.clone();
                version.args.push("-version".into());
                r.probes.push(version);
                compiler.args.extend(
                    [
                        "-no-stdlib",
                        "-no-reflect",
                        "-cp",
                        stdlib.to_str()?,
                        "-d",
                        "classes",
                        "Gesture.kt",
                    ]
                    .into_iter()
                    .map(str::to_string),
                );
                r.commands.push(compiler);
                r.commands.push(Program::new(
                    &driver,
                    &["-cp", classes.to_str()?, "GestureKt"],
                ));
                return Some(r);
            }
            Sql => unreachable!(),
        };
        r.commands.push(Program::new(&driver, args));
        Some(r)
    }

    pub fn unchanged(&self) -> bool {
        self.tools
            .iter()
            .all(|t| fingerprint(&t.path).as_deref() == Some(t.sha256.as_str()))
    }

    /// Compile only a built-in parser, before project data is present.
    /// No package importer, project file or build script participates.
    pub(crate) fn inspection(
        profile: &Profile,
        roots: &[String],
    ) -> Option<(Self, Option<Program>, Program)> {
        if profile.language == Language::Rust {
            use crate::project_inspect::RUST_WORKER;
            // Never invoke a Cargo build, rustup or an executable from the
            // chosen project. In a desktop build this is Mika itself.
            #[cfg(not(test))]
            let executable = env::current_exe().ok()?;
            #[cfg(test)]
            let executable = PathBuf::from(env::var_os("MIKA_TEST_RUST_PARSER")?);
            let mut runtime = Self {
                tools: vec![],
                probes: vec![],
                paths: vec![],
                commands: vec![],
                language: Language::Rust,
                dotnet_config: None,
            };
            let path = runtime.pin(&executable, roots)?;
            runtime.paths.push(path.parent()?.to_owned());
            runtime
                .probes
                .push(Program::new(&path, &[RUST_WORKER, "--version"]));
            return Some((runtime, None, Program::new(&path, &[RUST_WORKER])));
        }
        let mut runtime = Self::resolve(profile, roots)?;
        let driver = runtime.tools.first()?.path.clone();
        let (build, parse) = match profile.language {
            Language::Go => {
                let product = native("Inspector");
                let build = Program::new(
                    &driver,
                    &[
                        "build",
                        "-p=1",
                        "-trimpath",
                        "-buildvcs=false",
                        "-o",
                        &product,
                        "Inspector.go",
                    ],
                );
                (
                    Some(build),
                    Program {
                        executable: PathBuf::from(product),
                        args: vec![],
                        product: true,
                    },
                )
            }
            Language::Csharp => {
                let compiler = runtime.tools.get(1)?.path.clone();
                let roslyn = compiler.parent()?;
                let references = runtime.tools.get(2)?.path.parent()?.to_owned();
                for name in [
                    "System.Collections",
                    "System.Collections.Immutable",
                    "System.Text.Json",
                    "System.Security.Cryptography",
                    "System.Memory",
                    "System.Threading",
                    "System.Text.Encodings.Web",
                ] {
                    runtime.pin(&references.join(format!("{name}.dll")), roots)?;
                }
                for name in [
                    "Microsoft.CodeAnalysis.dll",
                    "Microsoft.CodeAnalysis.CSharp.dll",
                ] {
                    runtime.pin(&roslyn.join(name), roots)?;
                }
                let mut build = Program::new(
                    &driver,
                    &[
                        compiler.to_str()?,
                        "/noconfig",
                        "/nostdlib+",
                        "/t:exe",
                        "/out:Inspector.dll",
                        "/deterministic+",
                        "/nologo",
                        "/debug-",
                        "/utf8output",
                    ],
                );
                for reference in &runtime.tools[2..] {
                    let path = reference.path.to_str()?;
                    if path.contains([',', ';']) {
                        return None;
                    }
                    build.args.push(format!("/r:{path}"));
                }
                build.args.push("Inspector.cs".into());
                (Some(build), Program::new(&driver, &["Inspector.dll"]))
            }
            _ => (None, runtime.parser()?),
        };
        Some((runtime, build, parse))
    }

    /// Grammar checkers consume text as data. Neither the filename nor a
    /// project command or script is ever placed on the command line.
    pub(crate) fn parser(&self) -> Option<Program> {
        let args: &[&str] = match self.language {
            Language::Java => &[
                "-XX:ActiveProcessorCount=1",
                "-Xms16m",
                "-Xmx256m",
                "-Dfile.encoding=UTF-8",
                "-Djava.awt.headless=true",
                "Inspector.java",
            ],
            Language::Python => &["-I", "-S", "-B", "-X", "utf8", "python.py"],
            Language::Javascript | Language::Typescript => &[
                "--permission",
                "--allow-fs-read=.",
                "--no-addons",
                "--disable-proto=throw",
                "--max-old-space-size=256",
                "--no-warnings",
                "--experimental-vm-modules",
                "node.cjs",
            ],
            _ => return None,
        };
        Some(Program::new(&self.tools.first()?.path, args))
    }

    pub(crate) fn rust_release(&self) -> Option<[Program; 3]> {
        if self.language != Language::Rust {
            return None;
        }
        let rustc = &self.probes.get(1)?.executable;
        let binary = native("mika-esc");
        let library = Program::new(
            rustc,
            &[
                "--edition",
                "2021",
                "--crate-name",
                "escape_demo",
                "--crate-type",
                "lib",
                "-O",
                "src/lib.rs",
                "-o",
                "libescape_demo.rlib",
            ],
        );
        let build = Program::new(
            rustc,
            &[
                "--edition",
                "2021",
                "--crate-name",
                "mika_esc",
                "-O",
                "src/bin/mika-esc.rs",
                "--extern",
                "escape_demo=libescape_demo.rlib",
                "-o",
                &binary,
            ],
        );
        let smoke = Program {
            executable: binary.into(),
            args: vec![],
            product: true,
        };
        Some([library, build, smoke])
    }

    pub(crate) fn rust_test(
        &self,
        target: &str,
        case: Option<crate::project_review::Regression>,
    ) -> Option<Program> {
        if self.language != Language::Rust
            || !matches!(target, "control" | "gestures" | "client" | "contract")
        {
            return None;
        }
        let mut command = self.commands.first()?.clone();
        command.args.extend(
            [target, "--", "--test-threads=1"]
                .into_iter()
                .map(str::to_owned),
        );
        if let Some(filter) = case {
            command
                .args
                .extend(["--exact".to_owned(), filter.id().to_owned()]);
        }
        Some(command)
    }

    pub(crate) fn commands_for(
        &self,
        phase: Phase,
        regression: crate::project_review::Regression,
    ) -> Vec<Program> {
        if self.language == Language::Rust {
            let test = if phase == Phase::Audit {
                "control"
            } else {
                "gestures"
            };
            return self
                .rust_test(test, (phase == Phase::Target).then_some(regression))
                .into_iter()
                .collect();
        }
        let mut commands = self.commands.clone();
        if let Some(last) = commands.last_mut() {
            last.args
                .extend(required(phase).iter().map(|s| s.events.clone()));
        }
        commands
    }
}
