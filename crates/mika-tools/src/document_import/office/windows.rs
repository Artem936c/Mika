//! One Windows AppContainer with no capabilities per operation. The job
//! admits a single process. No inherited environment, handles or shell.
//! Any missing isolation primitive disables this route.
use super::*;
use crate::document_probe::ordinary;
use ring::rand::{SecureRandom, SystemRandom};
use std::{
    ffi::OsString,
    mem::{size_of, zeroed},
    os::windows::ffi::OsStringExt,
    ptr::{null, null_mut},
};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT},
        Security::{
            Authorization::ConvertSidToStringSidW,
            EqualSid, FreeSid, GetTokenInformation,
            Isolation::{
                CreateAppContainerProfile, DeleteAppContainerProfile, GetAppContainerFolderPath,
            },
            TokenAppContainerSid, TokenCapabilities, TokenIsAppContainer, PSID,
            SECURITY_CAPABILITIES, TOKEN_APPCONTAINER_INFORMATION, TOKEN_QUERY,
        },
        System::{
            Com::CoTaskMemFree, JobObjects::*, SystemInformation::GetSystemWindowsDirectoryW,
            Threading::*,
        },
        UI::Shell::{FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, SHGetKnownFolderPath},
    },
};
use Error::ImportIsolation as DENIED;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
/// Take ownership of a null-terminated CoTaskMem string returned by the OS.
unsafe fn system_path(raw: *mut u16) -> Option<PathBuf> {
    if raw.is_null() {
        return None;
    }
    let mut len = 0;
    while len < 32_767 && *raw.add(len) != 0 {
        len += 1
    }
    let value = OsString::from_wide(std::slice::from_raw_parts(raw, len));
    CoTaskMemFree(raw.cast());
    let path = PathBuf::from(value);
    (len < 32_767 && path.is_absolute() && !path.as_os_str().to_string_lossy().starts_with("\\\\"))
        .then_some(path)
}
fn program(folder: GUID) -> Option<PathBuf> {
    let mut raw = null_mut();
    // SAFETY: SHGetKnownFolderPath provides a CoTaskMem string on success.
    let root = unsafe {
        if SHGetKnownFolderPath(&folder, 0, null_mut(), &mut raw) < 0 {
            return None;
        }
        system_path(raw)?
    };
    let exe = root.join("LibreOffice/program/soffice.bin");
    ordinary(&exe).ok()?.is_file().then_some(exe)
}
pub(super) fn installed() -> Option<PathBuf> {
    program(FOLDERID_ProgramFiles).or_else(|| program(FOLDERID_ProgramFilesX86))
}

struct Profile {
    name: Vec<u16>,
    sid: PSID,
}
impl Drop for Profile {
    fn drop(&mut self) {
        // SAFETY: a Profile owns exactly one successful profile creation.
        unsafe {
            DeleteAppContainerProfile(self.name.as_ptr());
            FreeSid(self.sid);
        }
    }
}
impl Profile {
    fn create() -> Result<Self> {
        let mut nonce = [0u8; 16];
        SystemRandom::new().fill(&mut nonce).map_err(|_| DENIED)?;
        let name = wide(&format!("Mika.Import.{:032x}", u128::from_le_bytes(nonce)));
        let mut sid = null_mut();
        // SAFETY: all strings live across the call, the capability array is empty.
        unsafe {
            if CreateAppContainerProfile(
                name.as_ptr(),
                name.as_ptr(),
                name.as_ptr(),
                null(),
                0,
                &mut sid,
            ) < 0
                || sid.is_null()
            {
                return Err(DENIED);
            }
        }
        Ok(Self { name, sid })
    }
    fn directory(&self) -> Result<PathBuf> {
        let (mut text, mut raw) = (null_mut(), null_mut());
        // SAFETY: SID outlives the calls. Each string is freed by its allocator.
        let path = unsafe {
            if ConvertSidToStringSidW(self.sid, &mut text) == 0 {
                return Err(DENIED);
            }
            let status = GetAppContainerFolderPath(text, &mut raw);
            LocalFree(text.cast());
            if status < 0 {
                return Err(DENIED);
            }
            system_path(raw).ok_or(DENIED)?
        };
        if !ordinary(&path).is_ok_and(|m| m.is_dir()) {
            return Err(DENIED);
        }
        let scratch = path.join("TempState");
        fs::create_dir_all(&scratch).map_err(|_| DENIED)?;
        if !ordinary(&scratch).is_ok_and(|m| m.is_dir()) {
            return Err(DENIED);
        }
        Ok(scratch)
    }
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: only owning, non-null handles are wrapped.
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn job() -> Result<Handle> {
    // SAFETY: the job starts empty and its handle is private to the parent.
    unsafe {
        let handle = CreateJobObjectW(null(), null());
        if handle.is_null() {
            return Err(DENIED);
        }
        let job = Handle(handle);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = zeroed();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_JOB_MEMORY
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS;
        limits.BasicLimitInformation.ActiveProcessLimit = 1;
        limits.JobMemoryLimit = 1 << 30;
        if SetInformationJobObject(
            job.0,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
        ) == 0
        {
            return Err(DENIED);
        }
        Ok(job)
    }
}
/// Verify the suspended process actually received the intended lowbox token.
fn isolated(process: HANDLE, sid: PSID) -> bool {
    let mut token = null_mut();
    // SAFETY: the process and its token remain open throughout the checks.
    // All output buffers have native alignment and a bounded explicit size.
    unsafe {
        if OpenProcessToken(process, TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let token = Handle(token);
        let mut size = 0;
        let mut is_container = 0u32;
        if GetTokenInformation(
            token.0,
            TokenIsAppContainer,
            (&raw mut is_container).cast(),
            4,
            &mut size,
        ) == 0
            || is_container == 0
        {
            return false;
        }
        let mut groups = [0usize; 32];
        if GetTokenInformation(
            token.0,
            TokenCapabilities,
            groups.as_mut_ptr().cast(),
            size_of::<[usize; 32]>() as u32,
            &mut size,
        ) == 0
            || groups[0] as u32 != 0
        {
            return false;
        }
        let mut info = [0usize; 32];
        if GetTokenInformation(
            token.0,
            TokenAppContainerSid,
            info.as_mut_ptr().cast(),
            size_of::<[usize; 32]>() as u32,
            &mut size,
        ) == 0
        {
            return false;
        }
        let actual = (*info.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer;
        !actual.is_null() && EqualSid(actual, sid) != 0
    }
}
fn environment(home: &str) -> Result<Vec<u16>> {
    let mut buffer = [0u16; 512];
    // SAFETY: GetSystemWindowsDirectoryW writes at most the supplied length.
    let len =
        unsafe { GetSystemWindowsDirectoryW(buffer.as_mut_ptr(), buffer.len() as u32) } as usize;
    if len == 0 || len >= buffer.len() {
        return Err(DENIED);
    }
    let root = String::from_utf16(&buffer[..len]).map_err(|_| DENIED)?;
    Ok(wide(&format!("APPDATA={home}\0HOME={home}\0LOCALAPPDATA={home}\0MAX_CONCURRENCY=2\0SystemRoot={root}\0TEMP={home}\0TMP={home}\0USERPROFILE={home}\0WINDIR={root}\0")))
}
fn spawn(exe: &Path, home: &Path, args: &[String], sid: PSID) -> Result<(Handle, Handle)> {
    let path = exe.to_str().ok_or(DENIED)?;
    let root = home.to_str().ok_or(DENIED)?;
    if !ordinary(exe).is_ok_and(|m| m.is_file())
        || path.contains('"')
        || args.iter().any(|arg| arg.contains(['"', '\0']))
    {
        return Err(DENIED);
    }
    let mut cmd = wide(&format!("\"{path}\" \"{}\"", args.join("\" \"")));
    let exe = wide(path);
    let env = environment(root)?;
    let cwd = wide(root);
    // SAFETY: STARTUPINFOEXW, its sole attribute, the SID, UTF-16 strings
    // and the aligned backing block are all valid through CreateProcessW.
    unsafe {
        let mut size = 0;
        InitializeProcThreadAttributeList(null_mut(), 1, 0, &mut size);
        if !(1..=65536).contains(&size) {
            return Err(DENIED);
        }
        let mut storage = vec![0usize; size.div_ceil(size_of::<usize>())];
        let list = storage.as_mut_ptr().cast();
        let caps = SECURITY_CAPABILITIES {
            AppContainerSid: sid,
            Capabilities: null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        };
        if InitializeProcThreadAttributeList(list, 1, 0, &mut size) == 0 {
            return Err(DENIED);
        }
        let mut start: STARTUPINFOEXW = zeroed();
        start.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        start.lpAttributeList = list;
        let mut info: PROCESS_INFORMATION = zeroed();
        let ok = UpdateProcThreadAttribute(
            list,
            0,
            PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES as usize,
            (&raw const caps).cast(),
            size_of::<SECURITY_CAPABILITIES>(),
            null_mut(),
            null(),
        ) != 0
            && CreateProcessW(
                exe.as_ptr(),
                cmd.as_mut_ptr(),
                null(),
                null(),
                0,
                EXTENDED_STARTUPINFO_PRESENT
                    | CREATE_SUSPENDED
                    | CREATE_NO_WINDOW
                    | CREATE_UNICODE_ENVIRONMENT,
                env.as_ptr().cast(),
                cwd.as_ptr(),
                &start.StartupInfo,
                &mut info,
            ) != 0;
        DeleteProcThreadAttributeList(list);
        if !ok {
            return Err(DENIED);
        }
        Ok((Handle(info.hProcess), Handle(info.hThread)))
    }
}
pub(super) struct Sandbox {
    // Drop contents before removing the temporary package profile.
    root: tempfile::TempDir,
    profile: Profile,
}
impl Sandbox {
    pub(super) fn new() -> Result<Self> {
        let profile = Profile::create()?;
        let root = tempfile::tempdir_in(profile.directory()?).map_err(|_| DENIED)?;
        Ok(Self { root, profile })
    }
    pub(super) fn root(&self) -> &Path {
        self.root.path()
    }
    pub(super) fn run(
        &self,
        exe: &Path,
        args: &[String],
        deadline: Instant,
        live: &dyn Fn() -> bool,
    ) -> Result<u32> {
        let job = job()?;
        let (process, thread) = spawn(exe, self.root(), args, self.profile.sid)?;
        // SAFETY: always terminate a failed suspended launch, even before it
        // joins the job. Closing the private job also kills any live process.
        unsafe {
            if AssignProcessToJobObject(job.0, process.0) == 0
                || !isolated(process.0, self.profile.sid)
                || !live()
                || ResumeThread(thread.0) != 1
            {
                TerminateProcess(process.0, 1);
                WaitForSingleObject(process.0, 3000);
                return Err(if live() { DENIED } else { Error::Stopped });
            }
            loop {
                let active = live();
                if !active || Instant::now() >= deadline {
                    TerminateJobObject(job.0, 1);
                    WaitForSingleObject(process.0, 3000);
                    return Err(if active {
                        Error::ImportConversion
                    } else {
                        Error::Stopped
                    });
                }
                match WaitForSingleObject(process.0, 60) {
                    WAIT_OBJECT_0 => {
                        let mut code = 0;
                        if GetExitCodeProcess(process.0, &mut code) == 0 {
                            return Err(DENIED);
                        }
                        return Ok(code);
                    }
                    WAIT_TIMEOUT => {}
                    _ => return Err(DENIED),
                }
            }
        }
    }
}
