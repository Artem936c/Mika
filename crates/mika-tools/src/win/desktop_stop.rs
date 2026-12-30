//! Emergency desktop stop. Unlike RegisterHotKey, this passes a single Esc
//! through to the foreground app. No keyboard text is decoded or stored.

use std::cell::RefCell;
use std::io;
use std::ptr::null_mut;
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

use mika_core::escape::{EscapeTracker, KeyEdge};
use mika_core::work_order::WorkOrders;
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetMessageW, PeekMessageW, PostThreadMessageW, SetWindowsHookExW,
    UnhookWindowsHookEx, HC_ACTION, KBDLLHOOKSTRUCT, LLKHF_INJECTED, LLKHF_LOWER_IL_INJECTED,
    LLKHF_UP, LLMHF_INJECTED, LLMHF_LOWER_IL_INJECTED, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_LBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN,
};

struct Listener {
    orders: WorkOrders,
    tracker: EscapeTracker,
    start: Instant,
}

thread_local! {
    // Windows dispatches low level callbacks on the installing thread.
    static LOCAL: RefCell<Option<Listener>> = const { RefCell::new(None) };
}

unsafe extern "system" fn keyboard(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data != 0 {
        // SAFETY: for HC_ACTION Windows supplies a KBDLLHOOKSTRUCT valid for this call.
        let edge = unsafe { &*(data as *const KBDLLHOOKSTRUCT) };
        if edge.flags & (LLKHF_INJECTED | LLKHF_LOWER_IL_INJECTED) == 0 {
            LOCAL.with_borrow_mut(|local| {
                let Some(listener) = local else {
                    return;
                };
                let down = edge.flags & LLKHF_UP == 0;
                if edge.vkCode == u32::from(VK_ESCAPE) {
                    let kind = if down {
                        KeyEdge::Press
                    } else {
                        KeyEdge::Release
                    };
                    let ms = listener.start.elapsed().as_millis() as u64;
                    if listener.tracker.dispatch(&listener.orders, kind, ms) {
                        return;
                    }
                }
                // For every other key retain only the fact of a real press.
                if down {
                    if edge.vkCode != u32::from(VK_ESCAPE) {
                        listener.orders.demo_activity.note_interaction();
                    }
                    listener.orders.human_input();
                }
            });
        }
    }
    // SAFETY: pass all three parameters unmodified, even on a double press.
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

unsafe extern "system" fn mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && data != 0 {
        // SAFETY: the OS owns this structure for the duration of the callback.
        // No point, key or button identity is retained by the demo.
        let flags = unsafe { (*(data as *const MSLLHOOKSTRUCT)).flags };
        if flags & (LLMHF_INJECTED | LLMHF_LOWER_IL_INJECTED) == 0 {
            LOCAL.with_borrow(|local| {
                if let Some(listener) = local {
                    if matches!(message as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
                        listener.orders.demo_activity.note_interaction();
                    }
                    listener.orders.human_input();
                }
            });
        }
    }
    // SAFETY: never consume a user's input.
    unsafe { CallNextHookEx(null_mut(), code, message, data) }
}

/// The listener is independent from the WebView and the async runtime. Dropping
/// this handle only ever notifies our own message queue.
pub struct DesktopStop {
    thread_id: u32,
    worker: Option<thread::JoinHandle<()>>,
}

impl DesktopStop {
    pub fn install(orders: WorkOrders) -> io::Result<Self> {
        let (ready, wait) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("desktop-stop".into())
            .spawn(move || {
                // SAFETY: a zeroed MSG can be passed to PeekMessage/GetMessage.
                // Peek creates the thread queue before its id is published.
                let mut msg: MSG = unsafe { std::mem::zeroed() };
                // SAFETY: valid MSG, current module and a static hook callback.
                let hook = unsafe {
                    PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
                    SetWindowsHookExW(
                        WH_KEYBOARD_LL,
                        Some(keyboard),
                        GetModuleHandleW(std::ptr::null()),
                        0,
                    )
                };
                if hook.is_null() {
                    let _ = ready.send(Err(io::Error::last_os_error()));
                    return;
                }
                // SAFETY: same module, callback lifetime and message thread as the keyboard.
                let pointer = unsafe {
                    SetWindowsHookExW(
                        WH_MOUSE_LL,
                        Some(mouse),
                        GetModuleHandleW(std::ptr::null()),
                        0,
                    )
                };
                if pointer.is_null() {
                    let error = io::Error::last_os_error();
                    // SAFETY: only the first registration succeeded.
                    unsafe {
                        UnhookWindowsHookEx(hook);
                    }
                    let _ = ready.send(Err(error));
                    return;
                }
                LOCAL.replace(Some(Listener {
                    orders: orders.clone(),
                    tracker: EscapeTracker::default(),
                    start: Instant::now(),
                }));
                // SAFETY: reading this thread's own id cannot fail.
                let id = unsafe { GetCurrentThreadId() };
                if ready.send(Ok(id)).is_ok() {
                    // SAFETY: no GUI windows on this thread; low-level callbacks
                    // are delivered by the OS inside GetMessageW.
                    while unsafe { GetMessageW(&mut msg, null_mut(), 0, 0) } > 0 {}
                }
                orders.disable_control();
                LOCAL.replace(None);
                // SAFETY: installed here and removed exactly once.
                unsafe {
                    UnhookWindowsHookEx(pointer);
                    UnhookWindowsHookEx(hook);
                }
            })?;
        let thread_id = wait.recv().map_err(io::Error::other)??;
        Ok(Self {
            thread_id,
            worker: Some(worker),
        })
    }
}

impl Drop for DesktopStop {
    fn drop(&mut self) {
        if let Some(worker) = self.worker.take() {
            // SAFETY: the queue was created before the handle was returned.
            if !worker.is_finished()
                && unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, 0, 0) } != 0
            {
                let _ = worker.join();
            }
        }
    }
}
