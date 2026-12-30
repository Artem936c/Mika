//! Fixed commands run in a fresh directory and private process tree. This is
//! deliberately not a Tool. No shell, cwd, environment or command line may
//! come from the webview, a tool argument, or the project being inspected.
use serde::Serialize;
use std::{
    fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux::Tree;
#[cfg(windows)]
#[path = "win/project_environment.rs"]
mod windows;
#[cfg(windows)]
use windows::Tree;
#[cfg(test)]
mod tests;

const PIPE_LIMIT: usize = 256 * 1024;
const POLL: Duration = Duration::from_millis(10);

#[derive(Debug, Copy, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum End {
    Exited,
    Cancelled,
    Timeout,
    SpawnFailed,
    Descendants,
    Unknown,
}

#[derive(Debug, Clone, Serialize)]
pub struct Transcript {
    pub pid: Option<u32>,
    pub end: End,
    pub exit: Option<i32>,
    pub tree_empty: bool,
    pub elapsed_ms: u64,
    pub stdout: String,
    pub stderr: String,
    pub complete: bool,
    pub redacted: bool,
}

impl Transcript {
    fn refused(end: End) -> Self {
        Self {
            pid: None,
            end,
            exit: None,
            tree_empty: true,
            elapsed_ms: 0,
            stdout: String::new(),
            stderr: String::new(),
            complete: false,
            redacted: false,
        }
    }

    pub fn evidence(&self) -> bool {
        self.tree_empty
            && self.end == End::Exited
            && self.exit.is_some()
            && self.complete
            && !self.redacted
    }
}

struct Pipe {
    text: String,
    complete: bool,
    redacted: bool,
}

fn read_pipe(mut reader: impl Read) -> Pipe {
    let mut bytes = Vec::with_capacity(4096);
    let mut buf = [0; 8192];
    let mut complete = true;
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                let keep = n.min(PIPE_LIMIT - bytes.len());
                complete &= keep == n;
                bytes.extend_from_slice(&buf[..keep]);
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(_) => {
                complete = false;
                break;
            }
        }
    }
    if !complete {
        // A cut through a credential could defeat a whole-token filter.
        bytes.truncate(bytes.iter().rposition(|b| *b == b'\n').unwrap_or(0));
    }
    let Ok(mut text) = String::from_utf8(bytes) else {
        return Pipe {
            text: String::new(),
            complete: false,
            redacted: true,
        };
    };
    let redacted = crate::project_snapshot::sensitive(&text);
    if redacted {
        text.clear();
    }
    Pipe {
        text,
        complete,
        redacted,
    }
}

fn drain(reader: impl Read + Send + 'static) -> io::Result<mpsc::Receiver<Pipe>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .name("project-output".into())
        .spawn(move || {
            let _ = tx.send(read_pipe(reader));
        })?;
    Ok(rx)
}

fn private_env(cmd: &mut Command, cwd: &Path, paths: &[PathBuf]) -> io::Result<()> {
    let home = cwd.join(".mika-home");
    fs::create_dir_all(&home)?;
    // Go reads the mode under UserConfigDir even for "go version". Setting
    // GOTELEMETRY in the environment does not change that read-only setting.
    // Default local mode can leave a background collector holding the folder.
    {
        let directory = home.join("go/telemetry");
        fs::create_dir_all(&directory)?;
        let mode = directory.join("mode");
        match fs::File::options().write(true).create_new(true).open(&mode) {
            Ok(mut file) => std::io::Write::write_all(&mut file, b"off\n")?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
        if !crate::document_probe::load_bytes(&mode, 4).is_ok_and(|bytes| bytes == b"off\n") {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    let mut path = paths.to_vec();
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
        let mut buffer = [0u16; 32768];
        // SAFETY: buffer has the number of UTF-16 units advertised to Windows.
        let len = unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) }
            as usize;
        if len == 0 || len >= buffer.len() {
            return Err(io::Error::last_os_error());
        }
        let root = PathBuf::from(
            String::from_utf16(&buffer[..len]).map_err(|_| io::ErrorKind::InvalidData)?,
        );
        path.push(root.join("System32"));
        cmd.env("SystemRoot", &root).env("WINDIR", &root);
        windows::rust_build_environment(cmd)?;
    }
    #[cfg(target_os = "linux")]
    {
        path.push(PathBuf::from("/usr/bin"));
        // Some private SDK bundles ship PHP and libargon2 in a common
        // prefix, without a system-wide installation or rpath.
        let program = Path::new(cmd.get_program());
        if program
            .file_name()
            .is_some_and(|n| n.to_string_lossy().starts_with("php"))
        {
            if let Some(prefix) = program.parent().and_then(Path::parent) {
                let library = prefix.join("lib/x86_64-linux-gnu");
                if library.join("libargon2.so.1").is_file() {
                    cmd.env("LD_LIBRARY_PATH", library);
                }
            }
        }
    }
    let bin = std::env::join_paths(path).map_err(|_| io::ErrorKind::InvalidInput)?;
    cmd.env("PATH", bin).env("LANG", "C.UTF-8");
    for var in [
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "TEMP",
        "TMP",
        "TMPDIR",
        "DOTNET_CLI_HOME",
        "XDG_CACHE_HOME",
        "XDG_CONFIG_HOME",
    ] {
        cmd.env(var, &home);
    }
    cmd.env("CARGO_HOME", home.join("cargo"))
        .env("CARGO_NET_OFFLINE", "true")
        .env("CARGO_TERM_COLOR", "never")
        .env("CARGO_BUILD_JOBS", "2")
        .env("RUST_TEST_THREADS", "1")
        .env("GOTOOLCHAIN", "local")
        .env("GOENV", "off")
        .env("GOPROXY", "off")
        .env("GOWORK", "off")
        .env("GOSUMDB", "off")
        .env("GOCACHE", home.join("go-cache"))
        .env("GOMAXPROCS", "2")
        .env("DOTNET_CLI_TELEMETRY_OPTOUT", "1")
        .env("DOTNET_NOLOGO", "1")
        .env("DOTNET_PROCESSOR_COUNT", "1")
        .env("DOTNET_GENERATE_ASPNET_CERTIFICATE", "false")
        .env("DOTNET_SKIP_FIRST_TIME_EXPERIENCE", "1")
        .env("DOTNET_CLI_WORKLOAD_UPDATE_NOTIFY_DISABLE", "1")
        .env("POWERSHELL_TELEMETRY_OPTOUT", "1")
        .env("POWERSHELL_UPDATECHECK", "Off");
    Ok(())
}

/// A drop during setup, an error collecting output or a panic also closes
/// ownership. No PID found by name or command line is ever signalled.
struct OwnedRun {
    child: Child,
    tree: Tree,
    drained: bool,
}

impl OwnedRun {
    fn stop(&mut self) -> bool {
        self.tree.terminate();
        let _ = self.child.kill();
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            if matches!(self.child.try_wait(), Ok(Some(_))) && self.tree.empty().is_ok_and(|e| e) {
                self.drained = true;
                return true;
            }
            thread::sleep(POLL);
        }
        false
    }
}

impl Drop for OwnedRun {
    fn drop(&mut self) {
        if !self.drained {
            self.tree.terminate();
            let _ = self.child.kill();
            let _ = self.child.try_wait();
        }
    }
}

pub(crate) fn launch(
    program: &Path,
    args: &[String],
    cwd: &Path,
    paths: &[PathBuf],
    timeout: Duration,
    cancelled: impl Fn() -> bool,
) -> Transcript {
    launch_tracked(program, args, cwd, paths, timeout, cancelled, |_| {})
}

/// Notify the local debugger only after the child is bound to our process
/// tree. A PID is evidence of ownership here, never authority to attach.
pub(crate) fn launch_tracked(
    program: &Path,
    args: &[String],
    cwd: &Path,
    paths: &[PathBuf],
    timeout: Duration,
    cancelled: impl Fn() -> bool,
    registered: impl FnOnce(u32),
) -> Transcript {
    if cancelled() {
        return Transcript::refused(End::Cancelled);
    }
    let started = Instant::now();
    let failed = || Transcript::refused(End::SpawnFailed);
    if !program.is_absolute() || !program.is_file() || !cwd.is_absolute() || !cwd.is_dir() {
        return failed();
    }
    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(cwd)
        .env_clear()
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if private_env(&mut cmd, cwd, paths).is_err() {
        return failed();
    }
    let Ok(tree) = Tree::create(&mut cmd) else {
        return failed();
    };
    if cancelled() {
        return Transcript::refused(End::Cancelled);
    }
    let Ok(child) = cmd.spawn() else {
        return failed();
    };
    let mut run = OwnedRun {
        child,
        tree,
        drained: false,
    };
    let mut result = failed();
    result.pid = Some(run.child.id());
    let mut stdout = None;
    let mut stderr = None;
    let configure = (|| {
        run.tree.own(&run.child)?;
        stdout = Some(drain(
            run.child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?,
        )?);
        stderr = Some(drain(
            run.child.stderr.take().ok_or(io::ErrorKind::BrokenPipe)?,
        )?);
        if !cancelled() {
            registered(run.child.id());
            if !cancelled() {
                run.tree.resume(&run.child)?;
            }
        }
        io::Result::Ok(())
    })();
    let mut exited = None;
    result.end = loop {
        if configure.is_err() {
            break End::SpawnFailed;
        }
        if cancelled() {
            break End::Cancelled;
        }
        if started.elapsed() >= timeout {
            break End::Timeout;
        }
        match run.child.try_wait() {
            Ok(None) => {}
            Ok(Some(exit)) => {
                result.exit = exit.code();
                match run.tree.empty() {
                    Ok(true) => {
                        run.drained = true;
                        break End::Exited;
                    }
                    Err(_) => break End::Unknown,
                    Ok(false) => {
                        if exited.get_or_insert_with(Instant::now).elapsed()
                            > Duration::from_millis(150)
                        {
                            break End::Descendants;
                        }
                    }
                }
            }
            Err(_) => break End::Unknown,
        }
        thread::sleep(POLL);
    };
    result.tree_empty = run.drained || run.stop();
    if !result.tree_empty {
        result.end = End::Unknown;
    }
    result.complete = result.tree_empty && result.end == End::Exited;
    for (rx, target) in [(stdout, &mut result.stdout), (stderr, &mut result.stderr)] {
        if let Some(pipe) = rx.and_then(|r| r.recv_timeout(Duration::from_millis(600)).ok()) {
            *target = pipe.text;
            result.complete &= pipe.complete;
            result.redacted |= pipe.redacted;
        } else {
            result.complete = false;
        }
    }
    result.elapsed_ms = started.elapsed().as_millis() as u64;
    result
}
