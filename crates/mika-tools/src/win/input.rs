//! Keyboard and mouse emulation through `SendInput`.

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT,
    KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE,
    MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP,
    MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS,
    VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

use crate::pointer::{self, Motion, Point};
use crate::sys::{Input, MouseButton};

pub struct SendInputDevice;

/// Keys of the "extended" block: without the flag some programs read them as numpad keys.
fn is_extended(vk: u16) -> bool {
    matches!(vk, 0x21..=0x28 | 0x2D | 0x2E | 0x5B | 0x5C)
}

fn key(vk: u16, up: bool) -> INPUT {
    let mut flags = KEYBD_EVENT_FLAGS(0);
    if is_extended(vk) {
        flags |= KEYEVENTF_EXTENDEDKEY;
    }
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn unicode(unit: u16, up: bool) -> INPUT {
    let mut flags = KEYEVENTF_UNICODE;
    if up {
        flags |= KEYEVENTF_KEYUP;
    }
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(0),
                wScan: unit,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn mouse(flags: MOUSE_EVENT_FLAGS, data: i32) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: data as u32,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

fn ready() -> Result<(), String> {
    if let Some(order) = mika_core::work_order::current() {
        let target = order
            .orders
            .input_target(order.stamp)
            .ok()
            .flatten()
            .ok_or("Нет разрешения на общий ввод для этого шага.")?;
        // SAFETY: observing the foreground handle neither focuses nor modifies it.
        let front = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
        let valid = order
            .orders
            .source(order.stamp, target.handle)
            .is_some_and(|expected| {
                expected.id == target
                    && crate::observation::probe(&super::wnd::WinWindows, front.0 as u64)
                        == Some(expected)
            });
        if !valid || modifiers_held() {
            order.orders.pause_order(order.stamp);
            return Err("Активное окно или состояние клавиш изменилось. Ввод на паузе.".into());
        }
        if order.orders.input_target(order.stamp) != Ok(Some(target)) {
            return Err("Управление приостановлено или остановлено.".into());
        }
    }
    Ok(())
}

fn check_point(x: i32, y: i32, moved: bool) -> Result<(), String> {
    use crate::sys::Windows;
    ready()?;
    if let Some(order) = mika_core::work_order::current() {
        let mut p = windows::Win32::Foundation::POINT::default();
        // SAFETY: the cursor query writes to a valid stack value.
        let missed = moved && (unsafe { GetCursorPos(&mut p) }.is_err() || (p.x, p.y) != (x, y));
        let owned = order
            .orders
            .input_target(order.stamp)
            .ok()
            .flatten()
            .is_some_and(|id| super::wnd::WinWindows.owns_point(id.handle, x, y));
        if missed || !owned {
            order.orders.pause_order(order.stamp);
            return Err("Цель переместилась или перекрыта. Ввод на паузе.".into());
        }
    }
    Ok(())
}

fn move_to(x: i32, y: i32) -> Result<(), String> {
    use crate::desktop_route::absolute_axis;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_MOVE, MOUSEEVENTF_VIRTUALDESK,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN,
    };
    super::physical_pixels();
    check_point(x, y, false)?;
    let mut item = mouse(
        MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE | MOUSEEVENTF_VIRTUALDESK,
        0,
    );
    // SAFETY: mouse() initializes the mi union arm. The virtual desktop
    // can start at a negative origin on either axis.
    unsafe {
        item.Anonymous.mi.dx = absolute_axis(
            x,
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN),
        )
        .ok_or("Точка за пределами экрана.")?;
        item.Anonymous.mi.dy = absolute_axis(
            y,
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CYVIRTUALSCREEN),
        )
        .ok_or("Точка за пределами экрана.")?;
    }
    // An injected move is distinguishable from a real human intervention.
    send(&[item])?;
    std::thread::sleep(std::time::Duration::from_millis(40));
    check_point(x, y, true)
}

/// Windows may accept only a prefix of one SendInput call. Reconstruct the
/// releases for that prefix only. Never query or release unrelated keys.
fn missing_releases(sent: &[INPUT]) -> Vec<INPUT> {
    #[derive(PartialEq, Eq)]
    enum Stroke {
        Virtual(u16),
        Unicode(u16),
        Button(u32),
    }
    let mut held = mika_core::control::Held::default();
    for event in sent {
        match event.r#type {
            INPUT_KEYBOARD => {
                // SAFETY: the tag selects the keyboard arm.
                let ki = unsafe { event.Anonymous.ki };
                let stroke = if ki.dwFlags.contains(KEYEVENTF_UNICODE) {
                    Stroke::Unicode(ki.wScan)
                } else {
                    Stroke::Virtual(ki.wVk.0)
                };
                if ki.dwFlags.contains(KEYEVENTF_KEYUP) {
                    held.up(&stroke)
                } else {
                    held.down(stroke)
                }
            }
            INPUT_MOUSE => {
                // SAFETY: the tag selects the mouse arm.
                let flags = unsafe { event.Anonymous.mi.dwFlags };
                for (down, up) in [
                    (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
                    (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
                    (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
                ] {
                    if flags.contains(down) {
                        held.down(Stroke::Button(up.0));
                    }
                    if flags.contains(up) {
                        held.up(&Stroke::Button(up.0));
                    }
                }
            }
            _ => {}
        }
    }
    let mut releases = Vec::new();
    held.release(|stroke| {
        releases.push(match stroke {
            Stroke::Virtual(vk) => key(vk, true),
            Stroke::Unicode(unit) => unicode(unit, true),
            Stroke::Button(flags) => mouse(MOUSE_EVENT_FLAGS(flags), 0),
        })
    });
    releases
}

fn send(inputs: &[INPUT]) -> Result<(), String> {
    if inputs.is_empty() {
        return Ok(());
    }
    ready()?;
    submit(inputs)
}

/// Dedicated OS media keys do not borrow a document's input focus.
pub(super) fn media_key(vk: u16) -> Result<(), String> {
    if !(0xB0..=0xB3).contains(&vk)
        || mika_core::work_order::current().is_some_and(|ctx| ctx.goal().is_none())
    {
        return Err("Команда плеера недоступна.".into());
    }
    if let Some(combo) = crate::direct::own_hotkey_in(&[vk]) {
        return Err(crate::direct::own_hotkey_refusal(&combo));
    }
    let _own = super::sensors::own_input();
    submit(&[key(vk, false), key(vk, true)])
}

fn submit(inputs: &[INPUT]) -> Result<(), String> {
    // SAFETY: the slice holds fully initialised INPUT structures.
    let sent = unsafe { SendInput(inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        Ok(())
    } else {
        let releases = missing_releases(&inputs[..sent as usize]);
        if !releases.is_empty() {
            // SAFETY: cleanup bypasses the cancelled order but contains only
            // key/button ups matching accepted presses. No new input can start.
            let released = unsafe { SendInput(&releases, std::mem::size_of::<INPUT>() as i32) };
            if released as usize != releases.len() {
                return Err("Windows не принял отпускание клавиш. Проверьте клавиатуру.".into());
            }
        }
        Err("Windows не принял ввод: так бывает, когда впереди окно администратора".into())
    }
}

/// Shift, Ctrl, Alt, left Win, right Win.
const MODIFIER_KEYS: [u16; 5] = [0x10, 0x11, 0x12, 0x5B, 0x5C];

/// `GetAsyncKeyState` sets the high bit while the key is down.
fn is_down(state: i16) -> bool {
    state < 0
}

/// Whether the user holds Ctrl, Alt, Shift or Win now.
pub(super) fn modifiers_held() -> bool {
    MODIFIER_KEYS.iter().any(|vk| {
        // SAFETY: plain call that reads the state of one key.
        is_down(unsafe { GetAsyncKeyState(i32::from(*vk)) })
    })
}

/// A virtual key that no keyboard has and no program reacts to: 0xE8 is
/// "unassigned" in the Windows table of virtual-key codes.
const UNASSIGNED_KEY: u16 = 0xE8;

/// The one event of `nudge`: the release of the unassigned key.
fn nudge_input() -> INPUT {
    key(UNASSIGNED_KEY, true)
}

/// Sends one input event that changes nothing, so that this process is the
/// one the last input came from. False when Windows did not take the event.
///
/// Whether that gives the right to change the foreground window is not
/// promised anywhere: the documentation names "the process received the last
/// input event" and a press of Alt by the user. Programs are known to get
/// the right after any input they send themselves, and that is what this
/// relies on; it was not measured here (the ignored test
/// `the_input_way_alone_brings_a_window_forward` in `wnd.rs` measures it).
/// If it gives nothing, the way costs one look-around and the next one is tried.
///
/// Why this event is safe. It is the release of a key that was never pressed
/// and that stands for nothing: no character is typed, no shortcut and no
/// global hotkey starts on a release, nothing is left held. The usual trick, a
/// press of Alt, is not used: a lone Alt opens the menu bar of the program in
/// front, and Alt with a key the user is typing would become a shortcut.
/// The event is sent under the same mark as all her input (`own_input`), so
/// the watcher of events does not take it for the user being at the computer.
pub(super) fn nudge() -> bool {
    let _own = super::sensors::own_input();
    send(&[nudge_input()]).is_ok()
}

/// The sequence for one chord: every key down in order, then up in reverse.
pub fn chord_inputs(keys: &[u16]) -> Vec<(u16, bool)> {
    keys.iter()
        .map(|k| (*k, false))
        .chain(keys.iter().rev().map(|k| (*k, true)))
        .collect()
}

fn free_buttons() -> Result<(), String> {
    // SAFETY: reading the held state of the five mouse buttons only.
    if [1, 2, 4, 5, 6]
        .into_iter()
        .any(|vk| is_down(unsafe { GetAsyncKeyState(vk) }))
    {
        return Err("Кнопка мыши уже зажата. Управление остаётся у тебя.".into());
    }
    Ok(())
}

impl pointer::Driver for SendInputDevice {
    fn hover(&self, (x, y): Point) -> Result<(), String> {
        move_to(x, y)
    }
    fn tap(&self, (x, y): Point, button: MouseButton) -> Result<(), String> {
        let (down, up) = match button {
            MouseButton::Left => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
            MouseButton::Right => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
            MouseButton::Middle => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        };
        free_buttons()?;
        check_point(x, y, true)?;
        send(&[mouse(down, 0), mouse(up, 0)])
    }
    fn wheel(&self, (x, y): Point, lines: i32) -> Result<(), String> {
        free_buttons()?;
        check_point(x, y, true)?;
        // One wheel notch is 120. A positive amount scrolls up.
        send(&[mouse(
            MOUSEEVENTF_WHEEL,
            lines.checked_mul(-120).ok_or("Неверная прокрутка.")?,
        )])
    }
    fn press(&self, (x, y): Point) -> Result<(), String> {
        free_buttons()?;
        check_point(x, y, true)?;
        send(&[mouse(MOUSEEVENTF_LEFTDOWN, 0)])
    }
    fn release(&self) -> Result<(), String> {
        // Allowed even after revocation, but only paired with our accepted down.
        submit(&[mouse(MOUSEEVENTF_LEFTUP, 0)])
    }
    fn between_clicks(&self) {
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

impl Input for SendInputDevice {
    fn chord(&self, keys: &[u16]) -> Result<(), String> {
        // Whoever built the chord: her own input never presses her own global
        // hotkey. What a hotkey does is the user's action and passes no gate.
        if let Some(combo) = crate::direct::own_hotkey_in(keys) {
            return Err(crate::direct::own_hotkey_refusal(&combo));
        }
        let _own = super::sensors::own_input();
        let inputs: Vec<INPUT> = chord_inputs(keys)
            .into_iter()
            .map(|(vk, up)| key(vk, up))
            .collect();
        // Noted before and after: a hotkey that fires around these presses
        // (a key of hers with Ctrl or Alt the user holds) is not the user's.
        crate::direct::keys_pressed();
        let sent = send(&inputs);
        crate::direct::keys_pressed();
        sent
    }

    fn text(&self, text: &str) -> Result<(), String> {
        let _own = super::sensors::own_input();
        let mut batch: Vec<INPUT> = Vec::new();
        for ch in text.chars() {
            match ch {
                '\r' => {}
                '\n' => {
                    batch.push(key(0x0D, false));
                    batch.push(key(0x0D, true));
                }
                '\t' => {
                    batch.push(key(0x09, false));
                    batch.push(key(0x09, true));
                }
                c => {
                    let mut units = [0u16; 2];
                    for unit in c.encode_utf16(&mut units) {
                        batch.push(unicode(*unit, false));
                        batch.push(unicode(*unit, true));
                    }
                }
            }
            // Small batches: a long text in one call can overflow the input queue of a slow program.
            if batch.len() >= 8 {
                send(&batch)?;
                batch.clear();
                std::thread::sleep(std::time::Duration::from_millis(8));
            }
        }
        send(&batch)
    }

    fn pointer(
        &self,
        at: Point,
        motion: Motion,
        check: &mut pointer::Check<'_>,
    ) -> Result<(), String> {
        free_buttons()?;
        let _own = super::sensors::own_input();
        pointer::drive(self, at, motion, check)
    }

    fn modifiers_down(&self) -> bool {
        modifiers_held()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_incomplete_batch_releases_only_the_presses_windows_accepted() {
        let mut events = vec![
            key(0x11, false),
            key(0x41, false),
            key(0x41, true),
            unicode(0x432, false),
            mouse(MOUSEEVENTF_LEFTDOWN, 0),
            mouse(MOUSEEVENTF_MIDDLEDOWN, 0),
            mouse(MOUSEEVENTF_MIDDLEUP, 0),
        ];
        let keys = missing_releases(&events);
        assert_eq!(keys.len(), 3);
        // SAFETY: the input tags are checked before reading the matching arm.
        unsafe {
            assert_eq!(keys[0].r#type, INPUT_MOUSE);
            assert_eq!(keys[0].Anonymous.mi.dwFlags, MOUSEEVENTF_LEFTUP);
            assert_eq!(keys[1].r#type, INPUT_KEYBOARD);
            assert_eq!(keys[1].Anonymous.ki.wScan, 0x432);
            assert!(keys[1].Anonymous.ki.dwFlags.contains(KEYEVENTF_KEYUP));
            assert_eq!(keys[2].r#type, INPUT_KEYBOARD);
            assert_eq!(keys[2].Anonymous.ki.wVk, VIRTUAL_KEY(0x11));
        }
        events.extend(keys);
        assert!(missing_releases(&events).is_empty());
    }

    #[test]
    fn chord_presses_in_order_and_releases_in_reverse() {
        assert_eq!(
            chord_inputs(&[0x11, 0x10, 0x53]),
            vec![
                (0x11, false),
                (0x10, false),
                (0x53, false),
                (0x53, true),
                (0x10, true),
                (0x11, true)
            ]
        );
    }

    #[test]
    fn a_held_key_is_told_by_the_high_bit() {
        // Down now; pressed since the last call but up now; untouched.
        assert!(is_down(i16::MIN) && is_down(i16::MIN | 1));
        assert!(!is_down(1) && !is_down(0));
        // VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN.
        assert_eq!(MODIFIER_KEYS, [0x10, 0x11, 0x12, 0x5B, 0x5C]);
    }

    #[test]
    fn the_nudge_is_one_release_of_a_key_that_stands_for_nothing() {
        // Built only, never sent: a test does not type into the live desktop.
        let input = nudge_input();
        assert_eq!(input.r#type, INPUT_KEYBOARD);
        // SAFETY: the union was filled as a keyboard event just above.
        let ki = unsafe { input.Anonymous.ki };
        assert_eq!(ki.wVk, VIRTUAL_KEY(0xE8));
        assert_eq!(ki.dwFlags, KEYEVENTF_KEYUP, "a release, never a press");
        assert_eq!(ki.wScan, 0);
        assert!(!MODIFIER_KEYS.contains(&UNASSIGNED_KEY));
    }

    #[test]
    fn arrows_and_delete_are_extended_keys() {
        assert!(is_extended(0x25) && is_extended(0x2E) && is_extended(0x5B));
        assert!(!is_extended(0x41) && !is_extended(0x0D));
    }
}
