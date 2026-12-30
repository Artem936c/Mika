//! Test-only adapter for our synthetic controls. The release build has no
//! external Linux converter. No real document enters this process.
use super::*;
use libc::{self as c, sock_filter};
use std::{
    os::unix::process::CommandExt,
    process::{Command, Stdio},
    thread,
};
use Error::{ImportConversion as failed, ImportIsolation as denied};

pub(super) fn test_installation() -> Option<PathBuf> {
    let path = PathBuf::from(std::env::var_os("MIKA_TEST_OFFICE")?)
        .canonicalize()
        .ok()?;
    (path.file_name()? == "soffice.bin"
        && path.parent()?.file_name()? == "program"
        && path.is_file())
    .then_some(path)
}
pub(super) struct Sandbox(tempfile::TempDir);
impl Sandbox {
    pub(super) fn new() -> Result<Self> {
        Ok(Self(tempfile::tempdir().map_err(|_| denied)?))
    }
    pub(super) fn root(&self) -> &Path {
        self.0.path()
    }
    pub(super) fn run(
        &self,
        exe: &Path,
        args: &[String],
        deadline: Instant,
        live: &dyn Fn() -> bool,
    ) -> Result<u32> {
        let mut cmd = Command::new(exe);
        cmd.args(args)
            .current_dir(self.root())
            .env_clear()
            .env("LANG", "C.UTF-8")
            .env("HOME", self.root())
            .env("TMPDIR", self.root())
            .env("XDG_CACHE_HOME", self.root())
            .env("SAL_USE_VCLPLUGIN", "svp")
            .env("MAX_CONCURRENCY", "1")
            .env("MALLOC_ARENA_MAX", "2")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        let mut rules = filter();
        unsafe {
            cmd.pre_exec(move || {
                // Only async-signal-safe system calls after the fork.
                let filter = c::sock_fprog {
                    len: rules.len() as _,
                    filter: rules.as_mut_ptr(),
                };
                for (resource, n) in [
                    (c::RLIMIT_AS, 1_300_000_000),
                    (c::RLIMIT_CPU, 40),
                    (c::RLIMIT_FSIZE, 50_000_000),
                ] {
                    if c::setrlimit(
                        resource,
                        &c::rlimit {
                            rlim_cur: n,
                            rlim_max: n,
                        },
                    ) != 0
                    {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                if c::prctl(c::PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) != 0
                    || c::prctl(c::PR_SET_SECCOMP, c::SECCOMP_MODE_FILTER, &filter, 0, 0) != 0
                {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn().map_err(|_| denied)?;
        loop {
            let active = live();
            if !active || Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                return Err(if !active { Error::Stopped } else { failed });
            }
            match child.try_wait() {
                Ok(Some(status)) => return status.code().map(|n| n as u32).ok_or(failed),
                Ok(None) => thread::sleep(Duration::from_millis(60)),
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(failed);
                }
            }
        }
    }
}
fn filter() -> Vec<sock_filter> {
    let op = |code, k, jt, jf| sock_filter { code, jt, jf, k };
    let deny = op(6, c::SECCOMP_RET_ERRNO | c::EPERM as u32, 0, 0);
    let mut rules = vec![
        op(0x20, 4, 0, 0),
        op(0x15, 0xc000003e, 1, 0),
        deny, // only x86-64
        op(0x20, 0, 0, 0),
        op(0x35, 0x40000000, 0, 1),
        deny,
        op(0x15, c::SYS_clone3 as u32, 0, 1),
        op(6, c::SECCOMP_RET_ERRNO | c::ENOSYS as u32, 0, 0),
        op(0x15, c::SYS_clone as u32, 0, 4),
        op(0x20, 16, 0, 0),
        op(0x45, c::CLONE_THREAD as u32, 1, 0),
        deny,
        op(6, c::SECCOMP_RET_ALLOW, 0, 0),
    ];
    for n in [
        c::SYS_socket,
        c::SYS_connect,
        c::SYS_bind,
        c::SYS_listen,
        c::SYS_sendto,
        c::SYS_sendmsg,
        c::SYS_sendmmsg,
        c::SYS_io_uring_setup,
        c::SYS_ptrace,
        c::SYS_fork,
        c::SYS_vfork,
        c::SYS_process_vm_writev,
        c::SYS_process_vm_readv,
        c::SYS_unshare,
        c::SYS_setns,
        c::SYS_pidfd_getfd,
    ] {
        rules.extend([op(0x15, n as u32, 0, 1), deny]);
    }
    rules.push(op(6, c::SECCOMP_RET_ALLOW, 0, 0));
    rules
}
