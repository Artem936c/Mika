use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromRect, MonitorFromWindow, HDC, HMONITOR,
    MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled;
use windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetForegroundWindow, GetLastActivePopup, GetWindow, GetWindowRect,
    GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsHungAppWindow, IsIconic,
    IsWindow, IsWindowVisible, IsZoomed, PostMessageW, SendMessageTimeoutW, SetForegroundWindow,
    SetWindowPos, ShowWindow, ShowWindowAsync, SwitchToThisWindow, GA_ROOTOWNER, GW_OWNER,
    HWND_TOP, SMTO_ABORTIFHUNG, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
    SWP_NOZORDER, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE, WM_NULL,
};

use super::front::{
    attach_plan, bring_forward, is_in_front, Desk, Peer, Rung, Sight, Tried, FRONT_POLL,
};
use crate::sys::{Placement, Rect, WindowInfo, Windows};

fn title_of(h: HWND) -> String {
    // SAFETY: plain queries on a window handle; a stale handle gives an empty title.
    unsafe {
        let len = GetWindowTextLengthW(h);
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
}

/// Half of the work area of the monitor: (x, y, width, height).
pub fn half(work: (i32, i32, i32, i32), placement: Placement) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = work;
    match placement {
        Placement::Left => (x, y, w / 2, h),
        Placement::Right => (x + w / 2, y, w - w / 2, h),
        Placement::Top => (x, y, w, h / 2),
        Placement::Bottom => (x, y + h / 2, w, h - h / 2),
        _ => work,
    }
}

pub struct WinWindows;

fn hwnd(id: u64) -> HWND {
    HWND(id as usize as *mut core::ffi::c_void)
}

unsafe extern "system" fn collect(h: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: lparam is the &mut Vec passed by `list` for the duration of EnumWindows.
    let out = &mut *(lparam.0 as *mut Vec<HWND>);
    out.push(h);
    BOOL(1)
}

/// Top-level windows, from front to back.
pub(super) fn top_level() -> Vec<HWND> {
    let mut handles: Vec<HWND> = Vec::new();
    // SAFETY: the callback only pushes into `handles`, which outlives the call.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&mut handles as *mut _ as isize)) };
    handles
}

/// The process of a window; 0 for a closed one.
pub(super) fn process_id(h: HWND) -> u32 {
    let mut pid = 0u32;
    // SAFETY: plain query on a window handle; pid is a valid out pointer.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid
}

/// A PID and an HWND can both be reused. Windows reports the process birth
/// time in 100 ns ticks. Keep the full precision and recheck the owner.
pub(super) fn identity(id: u64) -> Option<mika_core::work_order::WindowId> {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::GetProcessTimes;
    let h = hwnd(id);
    let pid = process_id(h);
    if id == 0 || pid == 0 {
        return None;
    }
    let (mut created, mut end, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: query-only process handle and four initialized output buffers.
    // The handle is always closed before inspecting the result.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let result = GetProcessTimes(handle, &mut created, &mut end, &mut kernel, &mut user);
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    let started = (u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime);
    (started != 0 && process_id(h) == pid).then_some(mika_core::work_order::WindowId {
        handle: id,
        pid,
        started,
    })
}

fn process_name(h: HWND) -> String {
    let pid = process_id(h);
    if pid == 0 {
        return String::new();
    }
    // SAFETY: handle is closed below; buffer outlives the call.
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else {
            return String::new();
        };
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit('\\').next().unwrap_or("").to_lowercase()
    }
}

/// Layout changes can activate the window. DPI changes may move it to a
/// different monitor during this action, but may not change the document.
fn check_layout_target(id: u64) -> Result<(), String> {
    let Some(ctx) = mika_core::work_order::current() else {
        return Ok(());
    };
    let same = ctx.orders.source(ctx.stamp, id).is_some_and(|source| {
        ctx.orders.input_target(ctx.stamp) == Ok(Some(source.id))
            && front_of(hwnd(id)) == hwnd(id)
            && crate::observation::probe(&WinWindows, id).is_some_and(|now| {
                now.id == source.id && now.process == source.process && now.title == source.title
            })
    });
    if !same {
        return Err("Перемещение остановлено или окно изменилось.".into());
    }
    Ok(())
}

impl Windows for WinWindows {
    fn identity(&self, id: u64) -> Option<mika_core::work_order::WindowId> {
        identity(id)
    }
    fn details(&self, id: u64) -> Option<WindowInfo> {
        let h = hwnd(id);
        let title = title_of(h);
        (!title.is_empty()).then(|| WindowInfo {
            id,
            title,
            process: process_name(h),
        })
    }

    fn owns_point(&self, id: u64, x: i32, y: i32) -> bool {
        use windows::Win32::Foundation::POINT;
        use windows::Win32::UI::WindowsAndMessaging::{WindowFromPoint, GA_ROOT};
        super::physical_pixels();
        // SAFETY: read-only hit test, valid even if the window closes.
        unsafe {
            let h = WindowFromPoint(POINT { x, y });
            !h.is_invalid() && GetAncestor(h, GA_ROOT) == hwnd(id)
        }
    }

    fn surface(&self, id: u64) -> Option<Rect> {
        self.bounds(id)?;
        let mut r = RECT::default();
        // SAFETY: GetWindowRect writes into a live stack value and rejects a stale HWND.
        unsafe { GetWindowRect(hwnd(id), &mut r) }.ok()?;
        (r.right > r.left && r.bottom > r.top).then(|| rect_of(r))
    }

    fn list(&self) -> Vec<WindowInfo> {
        top_level()
            .into_iter()
            .filter_map(|h| {
                // SAFETY: plain queries on a window handle from EnumWindows.
                unsafe {
                    if !IsWindowVisible(h).as_bool() {
                        return None;
                    }
                    if GetWindow(h, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
                        return None;
                    }
                    let len = GetWindowTextLengthW(h);
                    if len == 0 {
                        return None;
                    }
                    let mut buf = vec![0u16; len as usize + 1];
                    let n = GetWindowTextW(h, &mut buf);
                    let title = String::from_utf16_lossy(&buf[..n as usize]);
                    Some(WindowInfo {
                        id: h.0 as usize as u64,
                        title,
                        process: process_name(h),
                    })
                }
            })
            .collect()
    }

    fn focus(&self, id: u64) -> Result<(), String> {
        let window = hwnd(id);
        let outcome = bring_forward(&mut WinDesk::new(window));
        // The program only: a title may hold what the journal must not keep.
        let process = process_name(window);
        match outcome {
            Ok(None) => {
                log::debug!(target: "tool", "focus: {process} is in front already");
                Ok(())
            }
            Ok(Some(rung)) => {
                log::debug!(target: "tool", "focus: {process} came forward by {rung:?}");
                Ok(())
            }
            Err(why) => {
                log::warn!(target: "tool", "focus: {process} did not come forward: {why:?}");
                Err(why.text().into())
            }
        }
    }

    fn close(&self, id: u64) -> Result<(), String> {
        // SAFETY: posting WM_CLOSE to a window handle; a stale handle just fails.
        unsafe { PostMessageW(Some(hwnd(id)), WM_CLOSE, WPARAM(0), LPARAM(0)) }
            .map_err(|e| format!("не удалось закрыть окно: {}", e.message()))
    }

    fn foreground(&self) -> Option<WindowInfo> {
        // SAFETY: plain query.
        let h = unsafe { GetForegroundWindow() };
        if h.is_invalid() {
            return None;
        }
        Some(WindowInfo {
            id: h.0 as usize as u64,
            title: title_of(h),
            process: process_name(h),
        })
    }

    fn place(&self, id: u64, placement: Placement) -> Result<(), String> {
        super::physical_pixels();
        let h = hwnd(id);
        // SAFETY: plain calls on a window handle; a stale handle just fails.
        unsafe {
            match placement {
                Placement::Maximize => {
                    check_layout_target(id)?;
                    let _ = ShowWindow(h, SW_MAXIMIZE);
                }
                Placement::Minimize => {
                    check_layout_target(id)?;
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
                Placement::Restore => {
                    check_layout_target(id)?;
                    let _ = ShowWindow(h, SW_RESTORE);
                }
                side => {
                    let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                    let mut info = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    if !GetMonitorInfoW(monitor, &mut info).as_bool() {
                        return Err("не удалось узнать размер экрана".into());
                    }
                    let RECT {
                        left,
                        top,
                        right,
                        bottom,
                    } = info.rcWork;
                    let (x, y, w, hgt) = half((left, top, right - left, bottom - top), side);
                    // A maximized window ignores SetWindowPos until restored.
                    check_layout_target(id)?;
                    let _ = ShowWindow(h, SW_RESTORE);
                    check_layout_target(id)?;
                    SetWindowPos(h, None, x, y, w, hgt, SWP_NOZORDER | SWP_NOACTIVATE)
                        .map_err(|e| format!("не удалось переставить окно: {}", e.message()))?;
                }
            }
        }
        Ok(())
    }

    fn monitors(&self) -> usize {
        monitor_areas().len()
    }

    fn bounds(&self, id: u64) -> Option<Rect> {
        super::physical_pixels();
        let h = hwnd(id);
        // SAFETY: plain queries on a window handle; a stale handle gives no rectangle.
        unsafe {
            if IsIconic(h).as_bool() || !IsWindowVisible(h).as_bool() || cloaked(h) {
                return None;
            }
            // What is seen of the window. The rectangle Windows keeps for it
            // is wider by the unseen borders it is resized with.
            let mut r = match frame_bounds(h) {
                Some(r) => r,
                None => {
                    let mut r = RECT::default();
                    GetWindowRect(h, &mut r).ok()?;
                    r
                }
            };
            if IsZoomed(h).as_bool() {
                // A maximized window hangs over the edges of its monitor.
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..Default::default()
                };
                let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
                if GetMonitorInfoW(monitor, &mut info).as_bool() {
                    r = clip(r, info.rcMonitor);
                }
            }
            (r.right > r.left && r.bottom > r.top).then(|| rect_of(r))
        }
    }

    fn monitor_bounds(&self) -> Vec<Rect> {
        super::physical_pixels();
        monitors()
            .into_iter()
            .map(|(_, whole)| rect_of(whole))
            .collect()
    }

    fn monitor_scale(&self, bounds: Rect) -> f64 {
        super::physical_pixels();
        let r = RECT {
            left: bounds.x,
            top: bounds.y,
            right: bounds.x.saturating_add(bounds.w),
            bottom: bounds.y.saturating_add(bounds.h),
        };
        // SAFETY: read-only query, the input rectangle lives through the call.
        let h = unsafe { MonitorFromRect(&r, MONITOR_DEFAULTTONEAREST) };
        f64::from(monitor_dpi(h).unwrap_or(96)) / 96.
    }

    fn work_areas(&self) -> Vec<crate::workspace::Display> {
        use sha2::{Digest, Sha256};
        use windows::core::PCWSTR;
        use windows::Win32::Graphics::Gdi::{EnumDisplayDevicesW, DISPLAY_DEVICEW, MONITORINFOEXW};
        use windows::Win32::UI::WindowsAndMessaging::EDD_GET_DEVICE_INTERFACE_NAME;
        super::physical_pixels();
        monitors()
            .into_iter()
            .filter_map(|(work, full)| {
                // SAFETY: the MONITORINFO prefix supplies the true size of its
                // containing MONITORINFOEXW. All buffers outlive each query.
                let (mark, scale) = unsafe {
                    let h = MonitorFromRect(&full, MONITOR_DEFAULTTONEAREST);
                    let mut info = MONITORINFOEXW::default();
                    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
                    if !GetMonitorInfoW(h, &mut info.monitorInfo).as_bool() {
                        return None;
                    }
                    let mut dev = DISPLAY_DEVICEW {
                        cb: std::mem::size_of::<DISPLAY_DEVICEW>() as u32,
                        ..Default::default()
                    };
                    let present = EnumDisplayDevicesW(
                        PCWSTR(info.szDevice.as_ptr()),
                        0,
                        &mut dev,
                        EDD_GET_DEVICE_INTERFACE_NAME,
                    )
                    .as_bool();
                    let key = if present && dev.DeviceID[0] != 0 {
                        &dev.DeviceID[..]
                    } else {
                        &info.szDevice[..]
                    };
                    let end = key.iter().position(|v| *v == 0).unwrap_or(key.len());
                    let name = String::from_utf16_lossy(&key[..end]);
                    (
                        format!("{:x}", Sha256::digest(name.as_bytes())),
                        ((monitor_dpi(h).unwrap_or(96) * 100 + 48) / 96) as u16,
                    )
                };
                let area = |r: RECT| [r.left, r.top, r.right - r.left, r.bottom - r.top];
                Some(crate::workspace::Display {
                    id: mark,
                    work: area(work),
                    full: area(full),
                    scale,
                })
            })
            .collect()
    }

    fn repositionable(&self, id: u64) -> bool {
        let h = hwnd(id);
        // SAFETY: read-only queries on a handle revalidated before each move.
        unsafe {
            IsWindow(Some(h)).as_bool()
                && IsWindowVisible(h).as_bool()
                && !IsIconic(h).as_bool()
                && !IsZoomed(h).as_bool()
                && !IsHungAppWindow(h).as_bool()
                && IsWindowEnabled(h).as_bool()
                && front_of(h) == h
                && !cloaked(h)
        }
    }

    fn reposition(&self, id: u64, expected: Rect, to: Rect) -> bool {
        use mika_core::{
            control::{ActionKind, Admission},
            work_order::current,
        };
        super::physical_pixels();
        let Some(ctx) = current() else {
            return false;
        };
        let Some(w) = ctx.orders.source(ctx.stamp, id) else {
            return false;
        };
        let valid = || {
            self.repositionable(id)
                && crate::observation::probe(self, id)
                    .is_some_and(|s| s.id == w.id && s.process == w.process && s.title == w.title)
                && ctx
                    .orders
                    .admit(ctx.stamp.task_id, ctx.stamp.epoch, ActionKind::Window(w.id))
                    == Admission::Allowed
        };
        if self.surface(id) != Some(expected) || to.w <= 0 || to.h <= 0 {
            return false;
        }
        let move_once = || {
            if !valid() {
                return false;
            }
            // SAFETY: background-only move, no owner, focus or stacking change.
            unsafe {
                SetWindowPos(
                    hwnd(id),
                    None,
                    to.x,
                    to.y,
                    to.w,
                    to.h,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .is_ok()
            }
        };
        if !move_once() {
            return false;
        }
        let new = self.surface(id);
        if new == Some(to) {
            return true;
        }
        // A per-monitor DPI transition can rescale the window at the target.
        // Never chase a separate move or reactivate a hidden window.
        let Some(after) = new else {
            return false;
        };
        if after.x != to.x
            || after.y != to.y
            || self.monitor_scale(expected) == self.monitor_scale(to)
        {
            return false;
        }
        self.surface(id) == Some(after) && move_once() && self.surface(id) == Some(to)
    }

    fn on_screen(&self) -> Vec<(String, Rect)> {
        // Owned windows too: a dialog that asks for a password is one.
        top_level()
            .into_iter()
            .filter_map(|h| {
                let place = self.bounds(h.0 as usize as u64)?;
                let title = title_of(h);
                (!title.is_empty()).then_some((title, place))
            })
            .collect()
    }

    fn to_monitor(&self, id: u64, n: usize) -> Result<(), String> {
        super::physical_pixels();
        let areas = monitor_areas();
        let count = areas.len();
        let target = n
            .checked_sub(1)
            .and_then(|i| areas.get(i))
            .ok_or_else(|| format!("монитора {n} нет: их {count}"))?;
        let h = hwnd(id);
        // SAFETY: plain calls on a window handle; a stale handle just fails.
        unsafe {
            let monitor = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            let from = if GetMonitorInfoW(monitor, &mut info).as_bool() {
                info.rcWork
            } else {
                RECT::default()
            };
            // A maximized window keeps its old monitor until restored.
            check_layout_target(id)?;
            let _ = ShowWindow(h, SW_RESTORE);
            let mut r = RECT::default();
            GetWindowRect(h, &mut r).map_err(|_| "окно закрыто или недоступно".to_string())?;
            let to = rect_tuple(*target);
            let placed = moved(rect_tuple(r), rect_tuple(from), to);
            let (x, y, w, hgt) = placed;
            check_layout_target(id)?;
            SetWindowPos(h, None, x, y, w, hgt, SWP_NOZORDER | SWP_NOACTIVATE)
                .map_err(|e| format!("не удалось перенести окно: {}", e.message()))?;
            // On a monitor with another scale the window resizes itself
            // (WM_DPICHANGED), maybe after SetWindowPos returns: fit it again.
            let to_monitor = MonitorFromRect(target, MONITOR_DEFAULTTONEAREST);
            let rescales = match (monitor_dpi(monitor), monitor_dpi(to_monitor)) {
                (Some(a), Some(b)) => a != b,
                _ => true,
            };
            if rescales {
                for _ in 0..6 {
                    let mut now = RECT::default();
                    if GetWindowRect(h, &mut now).is_err() {
                        break;
                    }
                    if let Some((x, y, w, hgt)) = refit(rect_tuple(now), to) {
                        check_layout_target(id)?;
                        SetWindowPos(h, None, x, y, w, hgt, SWP_NOZORDER | SWP_NOACTIVATE)
                            .map_err(|e| format!("не удалось перенести окно: {}", e.message()))?;
                        break;
                    }
                    if rect_tuple(now) != placed {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
            }
        }
        Ok(())
    }
}

/// What the user gets when the window is activated: the dialog it owns and
/// that was active last (a "Save as" over an editor), else the window itself.
fn front_of(window: HWND) -> HWND {
    // SAFETY: plain queries on a window handle; a stale handle gives a null one.
    unsafe {
        let popup = GetLastActivePopup(window);
        if !popup.is_invalid() && popup != window && IsWindowVisible(popup).as_bool() {
            popup
        } else {
            window
        }
    }
}

/// How long a window is given to answer an empty message before it is taken
/// for one that does not answer.
const ANSWER_WAIT_MS: u32 = 150;

/// A minimized window is given this long to come back: 6 looks, 20 ms apart.
const RESTORE_CHECKS: u32 = 6;
const RESTORE_POLL: std::time::Duration = std::time::Duration::from_millis(20);

/// The thread of a window and whether the window answers now; `None` for a
/// window that is gone.
///
/// `IsHungAppWindow` alone is not enough: it turns true only after five
/// seconds of silence. So the window is also sent an empty message
/// (`WM_NULL`: it does nothing and reads nothing) with a short wait.
fn peer_of(window: HWND) -> Option<Peer> {
    if window.is_invalid() {
        return None;
    }
    // SAFETY: plain queries on a window handle; a stale handle gives thread 0.
    unsafe {
        let thread = GetWindowThreadProcessId(window, None);
        if thread == 0 {
            return None;
        }
        let answers = !IsHungAppWindow(window).as_bool()
            && SendMessageTimeoutW(
                window,
                WM_NULL,
                WPARAM(0),
                LPARAM(0),
                SMTO_ABORTIFHUNG,
                ANSWER_WAIT_MS,
                None,
            )
            .0 != 0;
        Some(Peer { thread, answers })
    }
}

/// Input queues attached to this thread. They are detached when this is
/// dropped, on every way out.
struct AttachedInput {
    me: u32,
    threads: Vec<u32>,
}

impl AttachedInput {
    fn attach(&mut self, thread: u32) {
        if self.threads.contains(&thread) {
            return;
        }
        // SAFETY: plain call with two thread ids; it fails for a thread that
        // is gone or has no message queue, and nothing is attached then.
        if unsafe { AttachThreadInput(self.me, thread, true) }.as_bool() {
            self.threads.push(thread);
        }
    }
}

impl Drop for AttachedInput {
    fn drop(&mut self) {
        for thread in self.threads.drain(..) {
            // SAFETY: undoes the attach above; a thread that ended meanwhile
            // makes the call fail, and its queue is gone with it.
            let _ = unsafe { AttachThreadInput(self.me, thread, false) };
        }
    }
}

/// The real desktop for the ladder of `front.rs`.
struct WinDesk {
    window: HWND,
    /// The window in front before anything was tried.
    before: HWND,
}

impl WinDesk {
    fn new(window: HWND) -> Self {
        WinDesk {
            window,
            // SAFETY: plain query.
            before: unsafe { GetForegroundWindow() },
        }
    }

    /// The OS may delay foreground changes. Never continue an earlier
    /// attempt after Esc, a pause, a changed source or a modal dialog.
    fn permitted(&self) -> bool {
        mika_core::work_order::current().is_none_or(|ctx| {
            let id = self.window.0 as u64;
            front_of(self.window) == self.window
                && ctx.orders.source(ctx.stamp, id).is_some_and(|source| {
                    crate::observation::probe(&WinWindows, id).as_ref() == Some(&source)
                        && ctx.orders.input_target(ctx.stamp) == Ok(Some(source.id))
                })
        })
    }

    fn set_foreground(&self) -> Tried {
        if !self.permitted() {
            return Tried::Skipped;
        }
        // SAFETY: plain call on a window handle; a stale handle just fails.
        if unsafe { SetForegroundWindow(front_of(self.window)) }.as_bool() {
            Tried::Sent
        } else {
            Tried::Refused
        }
    }
}

impl Desk for WinDesk {
    fn exists(&mut self) -> bool {
        if !self.permitted() {
            return false;
        }
        // SAFETY: plain query on a window handle.
        unsafe { IsWindow(Some(self.window)) }.as_bool()
    }

    fn restore(&mut self) {
        if !self.permitted() {
            return;
        }
        // SAFETY: plain calls on a window handle; a stale handle just fails.
        unsafe {
            if IsIconic(self.window).as_bool() {
                // A window minimized from the maximized state comes back
                // maximized. The request is posted, not sent: a window that
                // does not answer must not hold this thread.
                let _ = ShowWindowAsync(self.window, SW_RESTORE);
                // A window that answers is back in a moment; one that does
                // not is given no more than this.
                for _ in 0..RESTORE_CHECKS {
                    std::thread::sleep(RESTORE_POLL);
                    if !IsIconic(self.window).as_bool() {
                        break;
                    }
                }
            }
        }
    }

    fn in_front(&mut self) -> bool {
        // SAFETY: plain queries on window handles.
        unsafe {
            let front = GetForegroundWindow();
            if front.is_invalid() {
                return false;
            }
            let thread = GetWindowThreadProcessId(self.window, None);
            is_in_front(Sight {
                own: front == self.window
                    || front == front_of(self.window)
                    // A dialog of the window, whatever its depth.
                    || GetAncestor(front, GA_ROOTOWNER) == self.window,
                same_thread: thread != 0 && GetWindowThreadProcessId(front, None) == thread,
                came: front != self.before,
                blocked: !IsWindowEnabled(self.window).as_bool(),
            })
        }
    }

    fn input_allowed(&mut self) -> bool {
        if mika_core::work_order::current().is_some() {
            return false;
        }
        // The event goes to the window in front. It does nothing there, but a
        // window of the blind zone gets no input from the assistant at all,
        // and keys the user holds are left alone.
        // SAFETY: plain query.
        let front = unsafe { GetForegroundWindow() };
        let blind =
            !front.is_invalid() && mika_core::policy::blind::is_blind_title(&title_of(front));
        !blind && !super::input::modifiers_held()
    }

    fn attempt(&mut self, rung: Rung) -> Tried {
        if !self.permitted() {
            return Tried::Skipped;
        }
        match rung {
            Rung::Plain => self.set_foreground(),
            Rung::Attached if mika_core::work_order::current().is_some() => Tried::Skipped,
            Rung::Attached => {
                // A thread that shares the input queue of the foreground
                // window counts as the foreground program, and may hand the
                // foreground over. The price: Windows resets the key state of
                // attached threads, so a key held meanwhile reads as released
                // until it is pressed again. The attach lasts milliseconds.
                // SAFETY: plain queries.
                let (me, front) = unsafe { (GetCurrentThreadId(), GetForegroundWindow()) };
                let target = front_of(self.window);
                let Some(plan) = peer_of(target).and_then(|t| attach_plan(me, peer_of(front), t))
                else {
                    return Tried::Skipped;
                };
                let mut attached = AttachedInput {
                    me,
                    threads: Vec::new(),
                };
                for thread in &plan.threads {
                    attached.attach(*thread);
                }
                if attached.threads.is_empty() {
                    return Tried::Skipped;
                }
                if plan.raise {
                    // Above the other windows, like `BringWindowToTop`, but
                    // posted when the window's thread is not the attached one.
                    // SAFETY: plain call on a window handle; a stale handle just fails.
                    let _ = unsafe {
                        SetWindowPos(
                            target,
                            Some(HWND_TOP),
                            0,
                            0,
                            0,
                            0,
                            SWP_NOMOVE | SWP_NOSIZE | SWP_ASYNCWINDOWPOS,
                        )
                    };
                }
                let tried = self.set_foreground();
                drop(attached);
                tried
            }
            Rung::AfterInput => {
                if !super::input::nudge() {
                    return Tried::Skipped;
                }
                self.set_foreground()
            }
            Rung::Switch => {
                // SAFETY: plain call on a window handle; it returns nothing.
                unsafe { SwitchToThisWindow(front_of(self.window), true) };
                Tried::Sent
            }
        }
    }

    fn pause(&mut self) {
        std::thread::sleep(FRONT_POLL);
    }
}

fn rect_tuple(r: RECT) -> (i32, i32, i32, i32) {
    (r.left, r.top, r.right - r.left, r.bottom - r.top)
}

// Two questions to the window manager. Declared here: the `windows` crate of
// the workspace is built without its DWM module.
#[link(name = "dwmapi")]
extern "system" {
    fn DwmGetWindowAttribute(
        window: *mut std::ffi::c_void,
        attribute: u32,
        value: *mut std::ffi::c_void,
        size: u32,
    ) -> i32;
}

/// `DWMWA_EXTENDED_FRAME_BOUNDS`: the visible frame, in physical pixels.
const DWM_FRAME_BOUNDS: u32 = 9;
/// `DWMWA_CLOAKED`: not zero for a window that is kept but not shown (on
/// another virtual desktop, a suspended app).
const DWM_CLOAKED: u32 = 14;

/// The visible frame of a window, when the window manager tells it.
fn frame_bounds(h: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    // SAFETY: the attribute is a RECT and `r` is one; a stale handle gives an error code.
    let hr = unsafe {
        DwmGetWindowAttribute(
            h.0,
            DWM_FRAME_BOUNDS,
            (&mut r as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    };
    (hr == 0 && r.right > r.left && r.bottom > r.top).then_some(r)
}

/// The window exists and counts as visible, but nothing of it is on the screen.
fn cloaked(h: HWND) -> bool {
    let mut value = 0u32;
    // SAFETY: the attribute is a DWORD and `value` is one.
    let hr = unsafe {
        DwmGetWindowAttribute(
            h.0,
            DWM_CLOAKED,
            (&mut value as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    hr == 0 && value != 0
}

/// The part of `r` inside `within`.
fn clip(r: RECT, within: RECT) -> RECT {
    RECT {
        left: r.left.max(within.left),
        top: r.top.max(within.top),
        right: r.right.min(within.right),
        bottom: r.bottom.min(within.bottom),
    }
}

fn rect_of(r: RECT) -> Rect {
    Rect {
        x: r.left,
        y: r.top,
        w: r.right - r.left,
        h: r.bottom - r.top,
    }
}

/// Effective scale of a monitor in DPI; `None` when Windows does not say.
fn monitor_dpi(m: HMONITOR) -> Option<u32> {
    let (mut x, mut y) = (0u32, 0u32);
    // SAFETY: plain query; the out pointers live through the call.
    unsafe { GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut x, &mut y) }.ok()?;
    Some(x)
}

/// A new box when the window no longer fits the work area `to`: shrunk and
/// pulled in, its offset kept. `None` when it fits.
pub fn refit(
    window: (i32, i32, i32, i32),
    to: (i32, i32, i32, i32),
) -> Option<(i32, i32, i32, i32)> {
    let fits = window.0 >= to.0
        && window.1 >= to.1
        && window.0 + window.2 <= to.0 + to.2
        && window.1 + window.3 <= to.1 + to.3;
    (!fits).then(|| moved(window, to, to))
}

/// The window's box on another monitor: the same offset from the corner of
/// the work area, shrunk and pulled in to fit.
pub fn moved(
    window: (i32, i32, i32, i32),
    from: (i32, i32, i32, i32),
    to: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    let w = window.2.min(to.2);
    let h = window.3.min(to.3);
    let x = (to.0 + (window.0 - from.0).max(0)).min(to.0 + to.2 - w);
    let y = (to.1 + (window.1 - from.1).max(0)).min(to.1 + to.3 - h);
    (x, y, w, h)
}

unsafe extern "system" fn collect_monitor(
    m: HMONITOR,
    _dc: HDC,
    _r: *mut RECT,
    lparam: LPARAM,
) -> BOOL {
    // SAFETY: lparam is the &mut Vec passed by `monitors` for the duration of the call.
    let out = &mut *(lparam.0 as *mut Vec<(bool, RECT, RECT)>);
    let mut info = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    if GetMonitorInfoW(m, &mut info).as_bool() {
        out.push((
            info.dwFlags & MONITORINFOF_PRIMARY != 0,
            info.rcWork,
            info.rcMonitor,
        ));
    }
    BOOL(1)
}

/// The monitors, the main one first, the rest from left to right: the work
/// area and the whole area of each.
fn monitors() -> Vec<(RECT, RECT)> {
    let mut found: Vec<(bool, RECT, RECT)> = Vec::new();
    // SAFETY: the callback only pushes into `found`, which outlives the call.
    let _ = unsafe {
        EnumDisplayMonitors(
            None,
            None,
            Some(collect_monitor),
            LPARAM(&mut found as *mut _ as isize),
        )
    };
    found.sort_by_key(|(primary, work, _)| (!primary, work.left, work.top));
    found
        .into_iter()
        .map(|(_, work, whole)| (work, whole))
        .collect()
}

/// Work areas of the monitors: the main one first, the rest from left to right.
fn monitor_areas() -> Vec<RECT> {
    monitors().into_iter().map(|(work, _)| work).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_keeps_its_offset_and_fits_the_other_monitor() {
        let left = (0, 0, 1920, 1040);
        let right = (1920, 0, 2560, 1400);
        assert_eq!(
            moved((100, 50, 800, 600), left, right),
            (2020, 50, 800, 600)
        );
        // Too big for a small monitor: shrunk and pulled in.
        assert_eq!(
            moved((2000, 100, 2400, 1300), right, left),
            (0, 0, 1920, 1040)
        );
        assert_eq!(
            moved((1800, 10, 400, 300), left, right),
            (3720, 10, 400, 300)
        );
    }

    #[test]
    fn monitors_are_listed_whole_with_the_main_one_first() {
        let all = WinWindows.monitor_bounds();
        // A session without a display has none; nothing to check there.
        if all.is_empty() {
            return;
        }
        let main = all[0];
        assert_eq!((main.x, main.y), (0, 0), "the main monitor starts at 0,0");
        assert!(main.w > 0 && main.h > 0, "{main:?}");
        assert_eq!(
            all.len(),
            WinWindows.monitors(),
            "the order of `to_monitor`"
        );
        // The whole area holds the work area.
        let work = rect_of(monitor_areas()[0]);
        assert!(work.w <= main.w && work.h <= main.h, "{work:?} in {main:?}");
        // A handle that is no window has no place.
        assert_eq!(WinWindows.bounds(0), None);
        assert_eq!(frame_bounds(hwnd(0)), None);
        assert!(!cloaked(hwnd(0)));
    }

    #[test]
    fn windows_on_the_screen_have_a_title_and_a_place() {
        let shown = WinWindows.on_screen();
        for (title, place) in &shown {
            assert!(!title.is_empty());
            assert!(place.w > 0 && place.h > 0, "{place:?}");
        }
        // Every listed window that has a place is among them.
        for w in WinWindows.list() {
            if let Some(place) = WinWindows.bounds(w.id) {
                assert!(
                    shown.iter().any(|(_, p)| *p == place),
                    "a listed window is on the screen"
                );
            }
        }
    }

    #[test]
    fn the_place_of_a_window_is_what_is_seen_of_it() {
        // Every window that has a place lies inside the rectangle Windows
        // keeps for it: the unseen resize borders are not part of it.
        for w in WinWindows.list() {
            let Some(seen) = WinWindows.bounds(w.id) else {
                continue;
            };
            assert!(seen.w > 0 && seen.h > 0, "{seen:?}");
            let mut whole = RECT::default();
            // SAFETY: a plain query on a window handle from the list.
            if unsafe { GetWindowRect(hwnd(w.id), &mut whole) }.is_err() {
                continue;
            }
            let whole = rect_of(whole);
            // Two pixels of slack: the two answers are rounded apart on a
            // scaled monitor.
            assert!(
                seen.x >= whole.x - 2
                    && seen.y >= whole.y - 2
                    && seen.x + seen.w <= whole.x + whole.w + 2
                    && seen.y + seen.h <= whole.y + whole.h + 2,
                "{seen:?} in {whole:?}"
            );
        }
    }

    #[test]
    fn a_handle_that_is_no_window_is_closed_and_never_in_front() {
        // Nothing on the desktop is touched: the handle is no window.
        let mut desk = WinDesk::new(hwnd(0));
        assert!(!desk.exists());
        assert!(!desk.in_front());
        assert_eq!(front_of(hwnd(0)), hwnd(0));
        // No thread to attach to: the attached way would be skipped.
        assert_eq!(peer_of(hwnd(0)), None);
        assert_eq!(WinWindows.focus(0), Err("окно закрыто".to_string()));
    }

    #[test]
    #[ignore = "changes the foreground window of the live desktop and sends it one key release"]
    fn the_input_way_alone_brings_a_window_forward() {
        // Tells whether the event of `input::nudge` gives the right to change
        // the foreground window: the documentation does not promise it.
        let list = WinWindows.list();
        let Some(first) = WinWindows.foreground() else {
            return;
        };
        let Some(back) = list.iter().rev().find(|w| w.id != first.id) else {
            return;
        };
        let mut desk = WinDesk::new(hwnd(back.id));
        desk.restore();
        assert!(desk.input_allowed(), "no keys held, no blind window");
        assert_eq!(desk.attempt(Rung::AfterInput), Tried::Sent);
        let came = (0..10).any(|_| {
            desk.pause();
            desk.in_front()
        });
        let _ = WinWindows.focus(first.id);
        assert!(came, "the window did not come forward after the input");
    }

    #[test]
    #[ignore = "changes the foreground window of the live desktop"]
    fn a_window_from_the_back_comes_forward_and_the_first_one_returns() {
        let list = WinWindows.list();
        let Some(first) = WinWindows.foreground() else {
            return;
        };
        let Some(back) = list.iter().rev().find(|w| w.id != first.id) else {
            return;
        };
        WinWindows.focus(back.id).expect("the window comes forward");
        let mut desk = WinDesk::new(hwnd(back.id));
        assert!(desk.in_front());
        WinWindows
            .focus(first.id)
            .expect("the first window returns");
    }

    #[test]
    fn a_rectangle_is_clipped_to_another() {
        let monitor = RECT {
            left: 0,
            top: 0,
            right: 1920,
            bottom: 1080,
        };
        // A maximized window: eight pixels over every edge.
        let window = RECT {
            left: -8,
            top: -8,
            right: 1928,
            bottom: 1048,
        };
        let seen = clip(window, monitor);
        assert_eq!(
            (seen.left, seen.top, seen.right, seen.bottom),
            (0, 0, 1920, 1048)
        );
        let inside = RECT {
            left: 100,
            top: 50,
            right: 900,
            bottom: 650,
        };
        let same = clip(inside, monitor);
        assert_eq!(
            (same.left, same.top, same.right, same.bottom),
            (100, 50, 900, 650)
        );
    }

    #[test]
    fn a_window_grown_by_the_new_scale_is_fitted_again() {
        let right = (1920, 0, 2560, 1400);
        // 1800×1000 placed at 100 % grows to 2700×1500 at 150 %.
        assert_eq!(
            refit((2020, 50, 2700, 1500), right),
            Some((1920, 0, 2560, 1400))
        );
        assert_eq!(refit((2020, 50, 1200, 700), right), None);
        assert_eq!(
            refit((4000, 900, 600, 600), right),
            Some((3880, 800, 600, 600))
        );
    }
}
