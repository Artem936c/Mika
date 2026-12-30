use super::*;
use crate::win::wnd::{identity, process_id};
use windows::{
    core::{w, BOOL, GUID, PCWSTR, PWSTR},
    Win32::{
        Foundation::{CloseHandle, LPARAM},
        Storage::FileSystem::{
            GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW, VS_FIXEDFILEINFO,
        },
        System::{
            Com::CoTaskMemFree,
            Threading::{
                OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
                PROCESS_QUERY_LIMITED_INFORMATION,
            },
        },
        UI::{
            Input::KeyboardAndMouse::IsWindowEnabled,
            Shell::{
                FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, FOLDERID_Windows,
                SHGetKnownFolderPath, KF_FLAG_DEFAULT,
            },
            WindowsAndMessaging::{
                EnumChildWindows, GetAncestor, GetClassNameW, IsIconic, IsWindowVisible, GA_ROOT,
            },
        },
    },
};

fn known(folder: &GUID) -> String {
    // SAFETY: fixed OS folder IDs. The result uses the COM allocator.
    unsafe {
        let Ok(ptr) = SHGetKnownFolderPath(folder, KF_FLAG_DEFAULT, None) else {
            return String::new();
        };
        let value = ptr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(ptr.0.cast()));
        value
    }
}

fn installation(id: WindowId, app: App) -> Result<String> {
    let mut buf = vec![0u16; 32_768];
    let mut size = buf.len() as u32;
    // SAFETY: query-only handle. All output buffers live through the calls.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id.pid)
            .map_err(|_| Error::Unavailable)?;
        let query = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        );
        let _ = CloseHandle(handle);
        query.map_err(|_| Error::Unavailable)?;
    }
    let len = size as usize;
    if len == 0 || len >= buf.len() {
        return Err(Error::Unsupported);
    }
    buf[len] = 0;
    let path = String::from_utf16(&buf[..len]).map_err(|_| Error::Unsupported)?;
    if !app.accepts(
        &path,
        &[
            &known(&FOLDERID_ProgramFiles),
            &known(&FOLDERID_ProgramFilesX86),
            &known(&FOLDERID_Windows),
        ],
    ) {
        return Err(Error::Unsupported);
    }
    // SAFETY: a checked local image and a NUL-terminated UTF-16 path.
    // Query only its fixed version resource. No module is executed.
    let info = unsafe {
        let name = PCWSTR(buf.as_ptr());
        let count = GetFileVersionInfoSizeW(name, None);
        if !(1..=4_194_304).contains(&count) {
            return Err(Error::Unsupported);
        }
        let mut data = vec![0u8; count as usize];
        GetFileVersionInfoW(name, None, count, data.as_mut_ptr().cast())
            .map_err(|_| Error::Unsupported)?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0;
        if !VerQueryValueW(data.as_ptr().cast(), w!("\\"), &mut ptr, &mut len).as_bool()
            || ptr.is_null()
            || (len as usize) < std::mem::size_of::<VS_FIXEDFILEINFO>()
        {
            return Err(Error::Unsupported);
        }
        let offset = (ptr as usize)
            .checked_sub(data.as_ptr() as usize)
            .ok_or(Error::Unsupported)?;
        if offset.saturating_add(len as usize) > data.len() {
            return Err(Error::Unsupported);
        }
        ptr.cast::<VS_FIXEDFILEINFO>().read_unaligned()
    };
    if info.dwSignature != 0xfeef04bd || info.dwFileVersionMS == 0 {
        return Err(Error::Unsupported);
    }
    let (high, low) = (info.dwFileVersionMS, info.dwFileVersionLS);
    Ok(format!(
        "{}.{}.{}.{}",
        high >> 16,
        high & 65535,
        low >> 16,
        low & 65535
    ))
}

fn class(hwnd: HWND) -> String {
    let mut text = [0u16; 96];
    // SAFETY: the returned count is bounded by the output slice.
    let n = unsafe { GetClassNameW(hwnd, &mut text) }.max(0) as usize;
    String::from_utf16_lossy(&text[..n])
}
struct Children {
    app: App,
    pid: u32,
    found: Option<HWND>,
    count: usize,
    ambiguous: bool,
}
unsafe extern "system" fn visit(hwnd: HWND, ptr: LPARAM) -> BOOL {
    // SAFETY: EnumChildWindows is synchronous, ptr points at our live stack.
    let state = unsafe { &mut *(ptr.0 as *mut Children) };
    state.count += 1;
    if state.count > 4096 {
        state.ambiguous = true;
        return BOOL(0);
    }
    // SAFETY: read-only queries never activate this control.
    if unsafe { IsWindowVisible(hwnd).as_bool() } && process_id(hwnd) == state.pid {
        let name = class(hwnd);
        let supported = match state.app {
            App::Word => name == "_WwG",
            App::Excel => name == "EXCEL7",
            App::PowerPoint => name == "paneClassDC",
            App::Notepad => name == "Edit" || name == "RichEditD2DPT",
        };
        if supported && state.found.replace(hwnd).is_some() {
            state.ambiguous = true;
            return BOOL(0);
        }
    }
    BOOL(1)
}
fn child(window: WindowId, app: App) -> Result<HWND> {
    if identity(window.handle) != Some(window) {
        return Err(Error::Unavailable);
    }
    let root = HWND(window.handle as usize as *mut _);
    let expected = match app {
        App::Word => "OpusApp",
        App::Excel => "XLMAIN",
        App::PowerPoint => "PPTFrameClass",
        App::Notepad => "Notepad",
    };
    if !class(root).eq_ignore_ascii_case(expected) {
        return Err(Error::Unsupported);
    }
    let mut state = Children {
        app,
        pid: window.pid,
        found: None,
        count: 0,
        ambiguous: false,
    };
    // SAFETY: synchronous enumeration. No retained callback pointer,
    // activation, scrolling, focus change or message to another sibling.
    unsafe {
        if !IsWindowEnabled(root).as_bool()
            || !IsWindowVisible(root).as_bool()
            || IsIconic(root).as_bool()
        {
            return Err(Error::Unavailable);
        }
        let _ = EnumChildWindows(
            Some(root),
            Some(visit),
            LPARAM((&mut state as *mut Children) as isize),
        );
        let chosen = state.found.ok_or(Error::Unavailable)?;
        if state.ambiguous
            || GetAncestor(chosen, GA_ROOT) != root
            || !IsWindowEnabled(chosen).as_bool()
            || identity(window.handle) != Some(window)
        {
            return Err(Error::Unavailable);
        }
        Ok(chosen)
    }
}
impl Target {
    pub(crate) fn probe(source: &WindowSource) -> Result<Self> {
        let app = App::named(&source.process).ok_or(Error::Unsupported)?;
        let window = source.id;
        let child = child(window, app)?;
        let release = installation(window, app)?;
        let target = Self {
            app,
            window,
            release,
            child,
        };
        target.check()?;
        Ok(target)
    }
    pub(super) fn check(&self) -> Result<()> {
        if child(self.window, self.app)? != self.child {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
}
