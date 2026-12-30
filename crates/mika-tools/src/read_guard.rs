//! Confirm the opened object is the chosen, single-link file before
//! reading any bytes. Recheck the path again in the caller after reading.
use std::{
    fs::{File, Metadata},
    path::Path,
};

#[cfg(unix)]
pub(crate) fn open_single(path: &Path, initial: &Metadata) -> Option<File> {
    use std::os::unix::fs::MetadataExt;
    let file = File::open(path).ok()?;
    let now = file.metadata().ok()?;
    (now.is_file() && now.nlink() == 1 && now.dev() == initial.dev() && now.ino() == initial.ino())
        .then_some(file)
}

#[cfg(windows)]
pub(crate) fn open_single(path: &Path, _initial: &Metadata) -> Option<File> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows::core::HSTRING;
    use windows::Win32::{
        Foundation::HANDLE,
        Storage::FileSystem::{
            GetFileInformationByHandle, GetFinalPathNameByHandleW, GetLongPathNameW,
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
            FILE_NAME_NORMALIZED,
        },
    };
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
        .ok()?;
    let handle = HANDLE(file.as_raw_handle());
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file owns this handle throughout. The output values are valid
    // initialized storage, and the second call receives the full buffer length.
    unsafe { GetFileInformationByHandle(handle, &mut info) }.ok()?;
    if info.nNumberOfLinks != 1 || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 {
        return None;
    }
    let mut name = vec![0u16; 32_768];
    let n = unsafe { GetFinalPathNameByHandleW(handle, &mut name, FILE_NAME_NORMALIZED) } as usize;
    if n == 0 || n >= name.len() {
        return None;
    }
    let actual = String::from_utf16(&name[..n]).ok()?;
    fn dos(s: &str) -> String {
        if let Some(share) = s.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{share}")
        } else {
            s.strip_prefix(r"\\?\").unwrap_or(s).replace('/', r"\")
        }
    }
    let actual = dos(&actual);
    let requested = dos(path.to_str()?);
    if actual.eq_ignore_ascii_case(&requested) {
        return Some(file);
    }
    // TEMP can contain an 8.3 profile name. Expand only the spelling of
    // the requested path, without resolving junctions or symbolic links.
    // The normalized handle path must still match and links remain forbidden.
    if !requested.contains('~') {
        return None;
    }
    let short = HSTRING::from(path.as_os_str());
    // SAFETY: the input and UTF-16 output remain valid for the entire call.
    let len = unsafe { GetLongPathNameW(&short, Some(&mut name)) } as usize;
    if len == 0 || len >= name.len() {
        return None;
    }
    let expanded = String::from_utf16(&name[..len]).ok()?;
    actual.eq_ignore_ascii_case(&dos(&expanded)).then_some(file)
}

#[cfg(all(test, windows))]
#[test]
fn short_profile_names_do_not_bypass_single_link_validation() {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::GetShortPathNameW};

    let dir = tempfile::tempdir().unwrap();
    let file = dir
        .path()
        .join("a long file name for the selected document.txt");
    std::fs::write(&file, b"one").unwrap();
    let mut short = vec![0; 32_768];
    // SAFETY: both buffers live until GetShortPathNameW returns.
    let len =
        unsafe { GetShortPathNameW(&HSTRING::from(file.as_os_str()), Some(&mut short)) } as usize;
    assert!(len > 0 && len < short.len());
    // Volumes with 8.3 disabled return the original path.
    let name = std::path::PathBuf::from(String::from_utf16(&short[..len]).unwrap());
    assert_eq!(crate::document_probe::load_bytes(&name, 3).unwrap(), b"one");
    std::fs::hard_link(&file, dir.path().join("second.txt")).unwrap();
    assert_eq!(
        crate::document_probe::load_bytes(&name, 3),
        Err(crate::document_probe::Skip::LinkedPath)
    );
}

#[cfg(unix)]
pub(crate) struct Handle(File);

#[cfg(unix)]
impl PartialEq for Handle {
    fn eq(&self, other: &Self) -> bool {
        use std::os::unix::fs::MetadataExt;
        match (self.0.metadata(), other.0.metadata()) {
            (Ok(a), Ok(b)) => a.dev() == b.dev() && a.ino() == b.ino(),
            _ => false,
        }
    }
}
#[cfg(unix)]
impl Handle {
    pub(crate) fn from_file(file: &File) -> std::io::Result<Self> {
        // Keep the inode live through cleanup, even after unlink.
        file.try_clone().map(Self)
    }
    pub(crate) fn from_path(p: &Path) -> std::io::Result<Self> {
        File::open(p).map(Self)
    }
}

// Windows may refuse a directory move while a child is open. Compare
// volume, index and creation time, closing each handle before the rename.
#[cfg(windows)]
#[derive(PartialEq)]
pub(crate) struct Handle(u32, u32, u32, u32, u32);
#[cfg(windows)]
impl Handle {
    pub(crate) fn from_file(file: &File) -> std::io::Result<Self> {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::{
            Foundation::HANDLE,
            Storage::FileSystem::{
                GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
                FILE_ATTRIBUTE_REPARSE_POINT,
            },
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: file owns the open handle through this call and info is
        // writable storage for exactly one native record.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }?;
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
            || (info.nFileIndexHigh, info.nFileIndexLow) == (0, 0)
        {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        Ok(Self(
            info.dwVolumeSerialNumber,
            info.nFileIndexHigh,
            info.nFileIndexLow,
            info.ftCreationTime.dwHighDateTime,
            info.ftCreationTime.dwLowDateTime,
        ))
    }
    pub(crate) fn from_path(p: &Path) -> std::io::Result<Self> {
        use std::os::windows::fs::OpenOptionsExt;
        use windows::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        };
        let file = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(p)?;
        Self::from_file(&file)
    }
}

// Publish once within the selected parent, without replacing a concurrent file.
#[cfg(target_os = "linux")]
pub(crate) fn install_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use rustix::fs::{renameat_with, RenameFlags, CWD};
    renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE).map_err(std::io::Error::from)
}
#[cfg(windows)]
pub(crate) fn install_new(from: &Path, to: &Path) -> std::io::Result<()> {
    use windows::{
        core::HSTRING,
        Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_WRITE_THROUGH},
    };
    // SAFETY: both paths are native selections or generated child names.
    // The two strings outlive the call. Replacing and copying are disabled.
    unsafe {
        MoveFileExW(
            &HSTRING::from(from.as_os_str()),
            &HSTRING::from(to.as_os_str()),
            MOVEFILE_WRITE_THROUGH,
        )
    }
    .map_err(std::io::Error::other)
}
#[cfg(not(any(windows, target_os = "linux")))]
pub(crate) fn install_new(_from: &Path, _to: &Path) -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}
