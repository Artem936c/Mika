//! Portable validation host. A private process group with hard resource
//! limits is suitable for the trusted exercises only. There is no sandbox
//! for a foreign script, nor permission to execute one.
use rustix::process::{
    kill_process_group, setrlimit, test_kill_process_group, Pid, Resource, Rlimit, Signal,
};
use std::{
    fs, io,
    os::unix::process::CommandExt,
    process::{Child, Command},
};

pub(super) struct Tree(Option<Pid>);

impl Tree {
    pub(super) fn create(command: &mut Command) -> io::Result<Self> {
        command.process_group(0);
        // The .NET 8 runtime reserves a sparse 2 TiB anonymous memfd for
        // write-xor-execute. Keep the inherited file limit for this trusted
        // driver rather than weakening executable memory protections.
        let clr = std::path::Path::new(command.get_program())
            .file_name()
            .is_some_and(|s| s == "dotnet");
        // SAFETY: the callback only sets hard rlimits with direct system
        // calls, with no heap allocation or locks after fork.
        unsafe {
            command.pre_exec(move || {
                for (resource, amount) in [
                    (Resource::Core, 0),
                    (Resource::Cpu, 90),
                    (Resource::Fsize, 256 * 1024 * 1024),
                ] {
                    if clr && resource == Resource::Fsize {
                        continue;
                    }
                    setrlimit(
                        resource,
                        Rlimit {
                            current: Some(amount),
                            maximum: Some(amount),
                        },
                    )?;
                }
                Ok(())
            });
        }
        Ok(Self(None))
    }

    pub(super) fn own(&mut self, child: &Child) -> io::Result<()> {
        self.0 = Pid::from_raw(child.id() as i32);
        self.0.map(|_| ()).ok_or(io::ErrorKind::InvalidData.into())
    }

    pub(super) fn resume(&self, _: &Child) -> io::Result<()> {
        Ok(())
    }

    pub(super) fn terminate(&self) {
        if let Some(group) = self.0 {
            let _ = kill_process_group(group, Signal::KILL);
        }
    }

    pub(super) fn empty(&self) -> io::Result<bool> {
        let Some(group) = self.0 else { return Ok(true) };
        match test_kill_process_group(group) {
            Err(rustix::io::Errno::SRCH) => return Ok(true),
            Err(e) => return Err(e.into()),
            Ok(()) => {}
        }
        // Some container init processes leave dead orphaned grandchildren
        // unreaped. Zombies are unable to write, hold files or execute.
        let mut zombie = false;
        for proc in fs::read_dir("/proc")? {
            let proc = proc?;
            if proc.file_name().to_string_lossy().parse::<u32>().is_err() {
                continue;
            }
            let Ok(stat) = fs::read_to_string(proc.path().join("stat")) else {
                continue;
            };
            let Some((_, status)) = stat.rsplit_once(')') else {
                continue;
            };
            let mut cols = status.split_whitespace();
            let state = cols.next();
            if cols.nth(1).and_then(|s| s.parse::<i32>().ok()) == Some(group.as_raw_nonzero().get())
            {
                if state != Some("Z") {
                    return Ok(false);
                }
                zombie = true;
            }
        }
        Ok(zombie)
    }
}
