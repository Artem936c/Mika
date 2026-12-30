//! One visible, editable Notepad child. No synthesized input, clipboard,
//! automatic re-selection, or general undo. A new selection needs review.
use super::*;
use windows::Win32::{
    Foundation::{LPARAM, WPARAM},
    UI::WindowsAndMessaging::{
        GetWindowLongW, SendMessageTimeoutW, ES_PASSWORD, ES_READONLY, GWL_STYLE, SMTO_ABORTIFHUNG,
        SMTO_BLOCK, SMTO_ERRORONEXIT, WM_GETTEXT, WM_GETTEXTLENGTH,
    },
};
// System messages below WM_USER, marshalled by Windows across processes.
const EM_GETSEL: u32 = 0x00b0;
const EM_GETMODIFY: u32 = 0x00b8;
const EM_REPLACESEL: u32 = 0x00c2;
const EM_GETPASSWORDCHAR: u32 = 0x00d2;

fn send(hwnd: HWND, msg: u32, w: usize, l: isize) -> Result<usize> {
    let mut result = 0;
    // SAFETY: synchronous system messages only. Text buffers at the two
    // call sites remain live until the marshalled call has returned.
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            msg,
            WPARAM(w),
            LPARAM(l),
            SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
            1200,
            Some(&mut result),
        )
    };
    if ok.0 == 0 {
        Err(Error::Unavailable)
    } else {
        Ok(result)
    }
}
pub(super) fn read(target: &Target) -> Result<Version> {
    let hwnd = target.child;
    // SAFETY: read the edit-control style, never a process address.
    let style = unsafe { GetWindowLongW(hwnd, GWL_STYLE) };
    if style == 0
        || style & (ES_PASSWORD | ES_READONLY) != 0
        || send(hwnd, EM_GETPASSWORDCHAR, 0, 0)? != 0
    {
        return Err(Error::Protected);
    }
    let count = send(hwnd, WM_GETTEXTLENGTH, 0, 0)?;
    if count > 65_534 {
        return Err(Error::TooLarge);
    }
    let mut chars = vec![0u16; count + 1];
    let read = send(hwnd, WM_GETTEXT, chars.len(), chars.as_mut_ptr() as isize)?;
    if count != read || chars[count] != 0 {
        return Err(Error::Manual);
    }
    let text = String::from_utf16(&chars[..count]).map_err(|_| Error::Unsupported)?;
    let marks = send(hwnd, EM_GETSEL, 0, 0)?;
    let (start, end) = (marks & 65535, (marks >> 16) & 65535);
    if start > end || end > count {
        return Err(Error::Selection);
    }
    let selection = (start < end).then_some(Span { start, end });
    let modified = if send(hwnd, EM_GETMODIFY, 0, 0)? == 0 {
        State::No
    } else {
        State::Yes
    };
    target.check()?;
    Ok(Version {
        window: target.window,
        document: target.window.handle,
        element: hwnd.0 as usize as u64,
        text,
        selection,
        modified,
        autosave: State::Unknown,
    })
}
pub(super) fn inspect(version: &Version, range: Span) -> Result<Seal> {
    range.slice(&version.text).ok_or(Error::Selection)?;
    let line = 1 + version
        .text
        .encode_utf16()
        .take(range.start)
        .filter(|n| *n == 10)
        .count();
    Ok(Seal {
        place: Place::Line { line },
        attributes: Vec::new(),
    })
}
pub(super) fn write(target: &Target, change: &Change, authorize: &mut Authorize<'_>) -> Result<()> {
    let replacement = change
        .after
        .encode_utf16()
        .chain(Some(0))
        .collect::<Vec<_>>();
    let now = read(target)?;
    if now.selection != Some(change.range) {
        return Err(Error::Manual);
    }
    if now.text.encode_utf16().count() - (change.range.end - change.range.start) + replacement.len()
        > 65_535
    {
        return Err(Error::TooLarge);
    }
    authorize(&now, &inspect(&now, change.range)?)?;
    send(
        target.child,
        EM_REPLACESEL,
        1,
        replacement.as_ptr() as isize,
    )?;
    Ok(())
}
