//! One private job per invocation. No inherited job handle, breakaway flag,
//! global process search, PID-based taskkill, or process that starts before
//! assignment. A job restricts lifetime and resources, not network access.
use std::{
    io,
    mem::{size_of, zeroed},
    os::windows::{
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    process::{Child, Command},
    ptr::{null, null_mut},
};
use windows_sys::Win32::Foundation::ERROR_NO_MORE_ITEMS;
use windows_sys::Win32::System::{
    Diagnostics::ProcessSnapshotting::{
        PssCaptureSnapshot, PssFreeSnapshot, PssWalkMarkerCreate, PssWalkMarkerFree,
        PssWalkSnapshot, PSS_CAPTURE_THREADS, PSS_THREAD_ENTRY, PSS_WALK_THREADS,
    },
    JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JobObjectBasicAccountingInformation,
        JobObjectExtendedLimitInformation, QueryInformationJobObject, SetInformationJobObject,
        TerminateJobObject, JOBOBJECT_BASIC_ACCOUNTING_INFORMATION,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
        JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_JOB_MEMORY,
        JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    },
    Threading::{
        GetCurrentProcess, GetProcessIdOfThread, OpenThread, ResumeThread, CREATE_NO_WINDOW,
        CREATE_SUSPENDED, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SUSPEND_RESUME,
    },
};

/// Rust's MSVC discovery needs the machine's Visual Studio instance catalogue.
/// Obtain the known folder from Windows instead of inheriting PATH, LIB,
/// INCLUDE, the user's Cargo settings or an arbitrary ProgramData override.
pub(super) fn rust_build_environment(cmd: &mut Command) -> io::Result<()> {
    use std::path::Path;
    use windows::Win32::{
        System::Com::CoTaskMemFree,
        UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath, KF_FLAG_DEFAULT},
    };

    let program = Path::new(cmd.get_program()).file_name().unwrap_or_default();
    if !program.eq_ignore_ascii_case("cargo.exe") && !program.eq_ignore_ascii_case("rustc.exe") {
        return Ok(());
    }
    // SAFETY: the known folder returns a COM-allocated, nul-terminated string.
    // Copy the string and release the allocation even on a conversion error.
    let folder = unsafe {
        let ptr = SHGetKnownFolderPath(&FOLDERID_ProgramData, KF_FLAG_DEFAULT, None)
            .map_err(io::Error::other)?;
        let value = ptr.to_string();
        CoTaskMemFree(Some(ptr.0.cast()));
        value.map_err(io::Error::other)?
    };
    if !Path::new(&folder).is_absolute() || folder.starts_with(r"\\") {
        return Err(io::ErrorKind::InvalidData.into());
    }
    cmd.env("ProgramData", folder);
    Ok(())
}

// Stable Rust does not expose Child's primary thread handle. Capture only the
// suspended child's threads, never a system-wide list. Fail closed if we cannot
// identify a single thread or its ID was reused before we opened the handle.
fn initial_thread(child: &Child) -> io::Result<OwnedHandle> {
    let mut snapshot = null_mut();
    let mut marker = null_mut();
    // SAFETY: the child owns a live process handle and snapshot is an out pointer.
    let status =
        unsafe { PssCaptureSnapshot(child.as_raw_handle(), PSS_CAPTURE_THREADS, 0, &mut snapshot) };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    // SAFETY: use the default allocator. Both handles belong to this process.
    let status = unsafe { PssWalkMarkerCreate(null(), &mut marker) };
    if status != 0 {
        unsafe { PssFreeSnapshot(GetCurrentProcess(), snapshot) };
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    let next = |entry: &mut PSS_THREAD_ENTRY| unsafe {
        // The marker and snapshot live through both walks. No context data
        // or pointers into the snapshot are read after freeing it.
        PssWalkSnapshot(
            snapshot,
            PSS_WALK_THREADS,
            marker,
            (entry as *mut PSS_THREAD_ENTRY).cast(),
            size_of::<PSS_THREAD_ENTRY>() as u32,
        )
    };
    // SAFETY: zero is valid for the integers and raw pointers in these records.
    let mut first = unsafe { zeroed() };
    let mut extra = unsafe { zeroed() };
    let status = next(&mut first);
    let single = status == 0 && next(&mut extra) == ERROR_NO_MORE_ITEMS;
    // SAFETY: release our local marker and snapshot exactly once.
    unsafe {
        PssWalkMarkerFree(marker);
        PssFreeSnapshot(GetCurrentProcess(), snapshot);
    }
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    if !single || first.ProcessId != child.id() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // SAFETY: request only query and resume access to this thread.
    let raw = unsafe {
        OpenThread(
            THREAD_QUERY_LIMITED_INFORMATION | THREAD_SUSPEND_RESUME,
            0,
            first.ThreadId,
        )
    };
    if raw.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: OpenThread returned a fresh handle. Keep it open through resume.
    let thread = unsafe { OwnedHandle::from_raw_handle(raw) };
    if unsafe { GetProcessIdOfThread(thread.as_raw_handle()) } != child.id() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(thread)
}

pub(super) struct Tree(OwnedHandle);

impl Tree {
    pub(super) fn create(command: &mut Command) -> io::Result<Self> {
        // SAFETY: unnamed job with a non-inheritable handle and default ACL.
        let raw = unsafe { CreateJobObjectW(null(), null()) };
        if raw.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: successful creation returns a new handle, closed by Tree.
        let owner = Self(unsafe { OwnedHandle::from_raw_handle(raw) });
        // SAFETY: all-zero is a valid initial value for these integer fields.
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { zeroed() };
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
            | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION
            | JOB_OBJECT_LIMIT_ACTIVE_PROCESS
            | JOB_OBJECT_LIMIT_JOB_MEMORY;
        limits.BasicLimitInformation.ActiveProcessLimit = 32;
        limits.JobMemoryLimit = 2 * 1024 * 1024 * 1024;
        // SAFETY: the buffer stays alive until this synchronous call returns.
        if unsafe {
            SetInformationJobObject(
                raw,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        command.creation_flags(CREATE_SUSPENDED | CREATE_NO_WINDOW);
        Ok(owner)
    }

    pub(super) fn own(&mut self, child: &Child) -> io::Result<()> {
        // SAFETY: both handle owners outlive this call. No child code can
        // run until the initial thread has been resumed below.
        if unsafe { AssignProcessToJobObject(self.0.as_raw_handle(), child.as_raw_handle()) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn resume(&self, child: &Child) -> io::Result<()> {
        let thread = initial_thread(child)?;
        // SAFETY: the initial thread belongs to the child assigned to our job.
        match unsafe { ResumeThread(thread.as_raw_handle()) } {
            1 => Ok(()),
            u32::MAX => Err(io::Error::last_os_error()),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    pub(super) fn terminate(&self) {
        // SAFETY: the handle identifies only this invocation's job. The
        // caller independently waits for ActiveProcesses to reach zero.
        unsafe {
            TerminateJobObject(self.0.as_raw_handle(), 1);
        }
    }

    pub(super) fn empty(&self) -> io::Result<bool> {
        // SAFETY: all-zero initializes an accounting structure. The query
        // writes at most the size of the provided structure.
        let mut result: JOBOBJECT_BASIC_ACCOUNTING_INFORMATION = unsafe { zeroed() };
        if unsafe {
            QueryInformationJobObject(
                self.0.as_raw_handle(),
                JobObjectBasicAccountingInformation,
                (&mut result as *mut JOBOBJECT_BASIC_ACCOUNTING_INFORMATION).cast(),
                size_of::<JOBOBJECT_BASIC_ACCOUNTING_INFORMATION>() as u32,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(result.ActiveProcesses == 0)
    }
}
