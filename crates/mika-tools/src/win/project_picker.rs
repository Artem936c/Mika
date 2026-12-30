//! Windows supplies the folder paths directly, without accepting a path
//! from a chat message or JavaScript.
use std::path::PathBuf;
use windows::{
    core::{HRESULT, HSTRING},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        Storage::FileSystem::GetDriveTypeW,
        System::{
            Com::{
                CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED,
            },
            WindowsProgramming::{DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
        },
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, FOS_ALLOWMULTISELECT, FOS_DONTADDTORECENT,
            FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NODEREFERENCELINKS, FOS_PATHMUSTEXIST,
            FOS_PICKFOLDERS, SIGDN_FILESYSPATH,
        },
    },
};

pub fn pick_project_roots(owner: isize, title: String) -> Result<Vec<PathBuf>, String> {
    super::with_com(COINIT_APARTMENTTHREADED, move || {
        choose(owner, &title, true).map_err(|e| e.to_string())
    })
}

pub fn pick_report_folder(owner: isize, title: String) -> Result<Option<PathBuf>, String> {
    super::with_com(COINIT_APARTMENTTHREADED, move || {
        let mut result = choose(owner, &title, false).map_err(|e| e.to_string())?;
        if result.len() > 1 {
            return Err("multiple folders".into());
        }
        Ok(result.pop())
    })
}

fn choose(owner: isize, title: &str, multi: bool) -> windows::core::Result<Vec<PathBuf>> {
    // SAFETY: a dedicated STA creates and drops every COM object here.
    // HWND is borrowed for the modal call. Each shell string is released
    // exactly once, including the case of an invalid UTF-16 sequence.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
        let mut options = dialog.GetOptions()?
            | FOS_PICKFOLDERS
            | FOS_NOCHANGEDIR
            | FOS_DONTADDTORECENT
            | FOS_FORCEFILESYSTEM
            | FOS_PATHMUSTEXIST
            | FOS_NODEREFERENCELINKS;
        if multi {
            options |= FOS_ALLOWMULTISELECT;
        }
        dialog.SetOptions(options)?;
        dialog.SetTitle(&HSTRING::from(title))?;
        if let Err(e) = dialog.Show((owner != 0).then_some(HWND(owner as *mut _))) {
            if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
                return Ok(Vec::new());
            }
            return Err(e);
        }
        let result = dialog.GetResults()?;
        let mut roots = Vec::new();
        for i in 0..result.GetCount()? {
            let item = result.GetItemAt(i)?;
            let raw = item.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = raw.to_string();
            CoTaskMemFree(Some(raw.0.cast()));
            let path = PathBuf::from(path?);
            let drive = path.ancestors().last().unwrap_or(&path);
            let allowed = if multi {
                mika_core::policy::paths::project_path(&path)
            } else {
                mika_core::document_scope::absolute_path(&path)
            };
            if !allowed
                || !matches!(
                    GetDriveTypeW(&HSTRING::from(drive.as_os_str())),
                    DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_RAMDISK
                )
            {
                return Err(windows::Win32::Foundation::E_ACCESSDENIED.into());
            }
            roots.push(path);
        }
        Ok(roots)
    }
}
