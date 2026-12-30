use std::path::PathBuf;
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{
    GetLastError, GlobalFree, SetLastError, ERROR_SUCCESS, HANDLE, HGLOBAL, HWND,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, IsClipboardFormatAvailable, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};

use crate::sys::{Clipboard, SavedClip};
use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE};

/// EmptyClipboard needs an owner. The worker owns this message-only static
/// window until *after* CloseClipboard. All formats are rendered eagerly.
struct Owner(HWND);
impl Owner {
    fn new() -> Result<Self, String> {
        // SAFETY: system class, constant wide strings, no caller data.
        unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!(""),
                Default::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        }
        .map(Self)
        .map_err(|_| "Не удалось подготовить буфер обмена.".to_string())
    }
}
impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: valid window owned by this thread, destroyed exactly once.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// Standard clipboard format of a file list.
const CF_HDROP: u32 = 15;
/// Standard formats kept when she borrows the clipboard: text and its
/// language, a picture, files.
const KEPT: [u32; 5] = [
    13, // CF_UNICODETEXT
    16, // CF_LOCALE
    8,  // CF_DIB
    17, // CF_DIBV5
    CF_HDROP,
];
/// A bigger format is not kept.
const MAX_FORMAT_BYTES: usize = 128 << 20;

pub struct WinClipboard;

fn register(name: PCWSTR) -> u32 {
    // SAFETY: a constant wide string; registering an existing name returns its id.
    unsafe { RegisterClipboardFormatW(name) }
}

/// Named formats kept: the picture as PNG, rich text, and whether files were
/// copied or cut. Others are left out: a program may render dozens of them on
/// demand, slowly.
fn kept_named() -> [u32; 5] {
    [
        w!("PNG"),
        w!("HTML Format"),
        w!("Rich Text Format"),
        w!("Preferred DropEffect"),
        w!("Shell IDList Array"),
    ]
    .map(register)
}

/// Password managers mark their copies with these formats, so that clipboard
/// history and cloud clipboard leave them alone.
fn history_marks() -> [u32; 3] {
    [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("Clipboard Viewer Ignore"),
        w!("CanIncludeInClipboardHistory"),
    ]
    .map(register)
}

/// The clipboard opened by this thread, closed when dropped. Another program
/// may hold it for a moment, so it is tried a few times.
struct Opened;

impl Opened {
    fn new() -> Result<Self, String> {
        Self::open(None)
    }
    fn open(owner: Option<HWND>) -> Result<Self, String> {
        for _ in 0..10 {
            // SAFETY: no pointers; `Drop` closes it.
            if unsafe { OpenClipboard(owner) }.is_ok() {
                return Ok(Opened);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        Err("буфер обмена занят другой программой".into())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        // SAFETY: opened by this thread in `new`.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Bytes of one format of the open clipboard; `None` when it has none.
fn read(format: u32) -> Option<Vec<u8>> {
    // SAFETY: the clipboard is open and owns the handle; its memory is read
    // only between lock and unlock and within its size.
    unsafe {
        let mem = HGLOBAL(GetClipboardData(format).ok()?.0);
        let size = GlobalSize(mem);
        if size == 0 || size > MAX_FORMAT_BYTES {
            return None;
        }
        let ptr = GlobalLock(mem) as *const u8;
        if ptr.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(ptr, size).to_vec();
        let _ = GlobalUnlock(mem);
        Some(bytes)
    }
}

/// Allocate every block before emptying the clipboard. Blocks that were
/// not handed to Windows are freed even on a partial failure.
struct Block(u32, HGLOBAL);
impl Block {
    fn new(format: u32, bytes: &[u8]) -> Result<Self, String> {
        if format == 0 || bytes.is_empty() {
            return Err(UNSAFE.to_owned());
        }
        // SAFETY: copy within the allocated block while locked.
        unsafe {
            let block = Self(
                format,
                GlobalAlloc(GMEM_MOVEABLE, bytes.len())
                    .map_err(|_| "Не хватило памяти.".to_owned())?,
            );
            let ptr = GlobalLock(block.1) as *mut u8;
            if ptr.is_null() {
                return Err("Не хватило памяти.".into());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            let _ = GlobalUnlock(block.1);
            Ok(block)
        }
    }
    fn put(self) -> Result<(), String> {
        // SAFETY: holds the clipboard open. Ownership only changes on success.
        unsafe { SetClipboardData(self.0, Some(HANDLE(self.1 .0))) }
            .map_err(|_| "Windows не принял данные в буфер обмена.".to_string())?;
        std::mem::forget(self);
        Ok(())
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        // SAFETY: this handle belongs to us until a successful put.
        let _ = unsafe { GlobalFree(Some(self.1)) };
    }
}

const UNSAFE:&str="Буфер изменился или содержит данные, которые нельзя надёжно вернуть. Результат оставлен для просмотра.";

/// Strict mode is for a preview the user wants to apply. Avoid reading
/// unknown handle types or discarding custom data from the user's last copy.
fn save_open(strict: bool) -> Result<SavedClip, String> {
    let kept: Vec<u32> = KEPT.into_iter().chain(kept_named()).collect();
    let marks = history_marks();
    let cloud = register(w!("CanUploadToCloudClipboard"));
    let mut formats = Vec::new();
    let mut size = 0usize;
    let (mut text_alias, mut bitmap_alias) = (false, false);
    let mut format = 0;
    loop {
        // SAFETY: exclusive clipboard access. Distinguish an empty clipboard
        // from an enumeration failure before proceeding with a paste.
        unsafe {
            SetLastError(ERROR_SUCCESS);
            format = EnumClipboardFormats(format);
            if format == 0 {
                if strict && GetLastError() != ERROR_SUCCESS {
                    return Err(UNSAFE.into());
                }
                break;
            }
        }
        let data = if marks.contains(&format) || format == cloud {
            if strict && marks[..2].contains(&format) {
                return Err(UNSAFE.into());
            }
            Some(read(format).unwrap_or_else(|| 0u32.to_le_bytes().to_vec()))
        } else if kept.contains(&format) {
            read(format)
        } else {
            // Windows synthesizes legacy text/bitmap aliases automatically.
            if !strict {
                continue;
            }
            match format {
                1 | 7 => {
                    text_alias = true;
                    continue;
                }
                2 => {
                    bitmap_alias = true;
                    continue;
                }
                _ => {}
            }
            return Err(UNSAFE.into());
        };
        if let Some(bytes) = data {
            size = size.saturating_add(bytes.len());
            if strict && size > MAX_FORMAT_BYTES {
                return Err(UNSAFE.into());
            }
            formats.push((format, bytes));
        } else if strict {
            return Err(UNSAFE.into());
        }
    }
    if (text_alias && !formats.iter().any(|(f, _)| *f == 13))
        || (bitmap_alias && !formats.iter().any(|(f, _)| *f == 8 || *f == 17))
    {
        return Err(UNSAFE.into());
    }
    Ok(SavedClip { formats })
}
fn prepare(saved: &SavedClip) -> Result<Vec<Block>, String> {
    saved
        .formats
        .iter()
        .map(|(format, bytes)| Block::new(*format, bytes))
        .collect()
}
fn replace_open(blocks: Vec<Block>) -> Result<(), String> {
    empty()?;
    let mut lost = 0;
    for b in blocks {
        if b.put().is_err() {
            lost += 1;
        }
    }
    if lost > 0 {
        return Err(format!("В буфер обмена не вернулись {lost} форматов."));
    }
    Ok(())
}

/// Empties the open clipboard: this program owns it then.
fn empty() -> Result<(), String> {
    // SAFETY: the clipboard is open.
    unsafe { EmptyClipboard() }.map_err(|_| "Windows не дал очистить буфер обмена".to_string())
}

/// The `CF_HDROP` block: a `DROPFILES` head (offset of the list, a point,
/// two flags; the last one says the names are UTF-16), then each path with a
/// zero, then one more zero.
pub fn drop_files(paths: &[PathBuf]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(&20u32.to_le_bytes());
    out.extend_from_slice(&[0u8; 12]);
    out.extend_from_slice(&1u32.to_le_bytes());
    for p in paths {
        for unit in p.to_string_lossy().encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
    }
    out.extend_from_slice(&[0, 0]);
    out
}

impl Clipboard for WinClipboard {
    fn sequence(&self) -> Option<u32> {
        Some(sequence())
    }
    fn get(&self) -> Result<String, String> {
        arboard::Clipboard::new()
            .and_then(|mut c| c.get_text())
            .map_err(|e| format!("буфер обмена недоступен: {e}"))
    }

    fn set(&self, text: &str) -> Result<(), String> {
        arboard::Clipboard::new()
            .and_then(|mut c| c.set_text(text.to_string()))
            .map_err(|e| format!("буфер обмена недоступен: {e}"))
    }

    fn set_files(&self, paths: &[PathBuf]) -> Result<(), String> {
        let file_list = Block::new(CF_HDROP, &drop_files(paths))?;
        let owner = Owner::new()?;
        let _open = Opened::open(Some(owner.0))?;
        replace_open(vec![file_list])
    }
    fn save(&self) -> Result<SavedClip, String> {
        let _open = Opened::new()?;
        save_open(false)
    }
    fn restore(&self, saved: &SavedClip) -> Result<(), String> {
        let blocks = prepare(saved)?;
        let owner = Owner::new()?;
        let _open = Opened::open(Some(owner.0))?;
        replace_open(blocks)
    }

    fn stage_text(&self, expected: u32, text: &str) -> Result<(SavedClip, u32), String> {
        if expected == 0 || text.contains('\0') {
            return Err(UNSAFE.into());
        }
        let words: Vec<u8> = text
            .encode_utf16()
            .chain(Some(0))
            .flat_map(u16::to_le_bytes)
            .collect();
        let marks = history_marks();
        let staged = vec![
            Block::new(marks[0], &1u32.to_le_bytes())?,
            Block::new(marks[2], &0u32.to_le_bytes())?,
            Block::new(
                register(w!("CanUploadToCloudClipboard")),
                &0u32.to_le_bytes(),
            )?,
            Block::new(13, &words)?,
        ];
        let owner = Owner::new()?;
        let _open = Opened::open(Some(owner.0))?;
        if expected != sequence() {
            return Err(UNSAFE.into());
        }
        let saved = save_open(true)?;
        let rollback = prepare(&saved)?;
        // A delayed render can move the sequence while saving.
        if expected != sequence() {
            return Err(UNSAFE.into());
        }
        empty()?;
        for b in staged {
            if let Err(error) = b.put() {
                replace_open(rollback)?;
                return Err(error);
            }
        }
        let own = sequence();
        if own == 0 {
            replace_open(rollback)?;
            return Err(UNSAFE.into());
        }
        Ok((saved, own))
    }
    fn restore_staged(&self, expected: u32, saved: &SavedClip) -> Result<(), String> {
        let blocks = prepare(saved)?;
        let owner = Owner::new()?;
        let _open = Opened::open(Some(owner.0))?;
        if expected == sequence() {
            replace_open(blocks)?;
        }
        Ok(())
    }
}

/// Changes on every copy. Reading it opens nothing.
pub fn sequence() -> u32 {
    // SAFETY: no arguments, no state.
    unsafe { GetClipboardSequenceNumber() }
}

/// The clipboard holds a copy marked by a password manager.
pub fn excluded_from_history() -> bool {
    history_marks().into_iter().any(|id| {
        // SAFETY: only asks whether a format is present.
        id != 0 && unsafe { IsClipboardFormatAvailable(id) }.is_ok()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Puts this source file into the real clipboard; `Get-Clipboard -Format
    /// FileDropList` should show it afterwards.
    #[test]
    #[ignore = "changes the real clipboard"]
    fn live_file_into_the_clipboard() {
        let me = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src\\win\\clipboard.rs");
        WinClipboard.set_files(&[me]).unwrap();
    }

    /// Copy a picture or a password from a password manager first: after the
    /// test the clipboard holds it again, with its marks.
    #[test]
    #[ignore = "changes the real clipboard"]
    fn live_the_clipboard_comes_back_whole() {
        let saved = WinClipboard.save().unwrap();
        let marked = excluded_from_history();
        WinClipboard.set("тест Мики").unwrap();
        WinClipboard.restore(&saved).unwrap();
        let ids = |s: &SavedClip| s.formats.iter().map(|(f, _)| *f).collect::<Vec<_>>();
        assert_eq!(ids(&WinClipboard.save().unwrap()), ids(&saved));
        assert_eq!(excluded_from_history(), marked);
    }

    #[test]
    fn the_file_list_block_has_its_head_and_double_zero() {
        let b = drop_files(&[PathBuf::from("C:\\a.jpg")]);
        assert_eq!(&b[..4], &20u32.to_le_bytes());
        assert_eq!(&b[16..20], &1u32.to_le_bytes());
        let names: Vec<u16> = b[20..]
            .chunks(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        assert_eq!(String::from_utf16_lossy(&names[..8]), "C:\\a.jpg");
        assert_eq!(&names[8..], &[0, 0]);
    }
}
