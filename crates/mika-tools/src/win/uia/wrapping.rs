//! Dedicated, document-blind reader for the selected Notepad window.
//! WinUI exposes a menu through UIA. Classic Notepad also has an HMENU
//! with its own check state. The worker never synthesizes a shortcut.
use super::*;
use crate::desktop_route::QueuedAction;
use crate::word_wrap::{menu_label, Operation, Place, Reading};
use windows::core::PWSTR;
use windows::Win32::Foundation::{LPARAM, RECT, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMenu, GetMenuItemCount, GetMenuItemInfoW, GetMenuItemRect, SendMessageTimeoutW, HMENU,
    MENUITEMINFOW, MFS_CHECKED, MFS_DISABLED, MIIM_ID, MIIM_STATE, MIIM_STRING, MIIM_SUBMENU,
    SMTO_ABORTIFHUNG, SMTO_ERRORONEXIT, WM_COMMAND,
};

const UNCLEAR: &str = "Не удалось однозначно определить пункт переноса строк. Ничего не нажимаю.";
const UNCONFIRMED: &str = "Блокнот не подтвердил изменение. Проверь перенос вручную.";

struct Classic {
    item: u32,
    reading: Reading,
}
fn entry(menu: HMENU, pos: u32) -> Option<(Option<Place>, MENUITEMINFOW)> {
    let mut label = [0u16; 256];
    let mut info = MENUITEMINFOW {
        cbSize: std::mem::size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_STATE | MIIM_ID | MIIM_STRING | MIIM_SUBMENU,
        dwTypeData: PWSTR(label.as_mut_ptr()),
        cch: label.len() as u32,
        ..Default::default()
    };
    // SAFETY: label remains live for this synchronous call, cch is its length.
    unsafe { GetMenuItemInfoW(menu, pos, true, &mut info) }.ok()?;
    let value = String::from_utf16(label.get(..info.cch as usize)?).ok()?;
    info.dwTypeData = PWSTR::null();
    Some((menu_label(&value), info))
}
fn classic(root: HWND) -> Option<Classic> {
    // SAFETY: the owner supplies its current menu handle. No pointer is
    // retained and every child query is fallible on a stale handle.
    let menu = unsafe { GetMenu(root) };
    if menu.is_invalid() {
        return None;
    }
    let count = unsafe { GetMenuItemCount(Some(menu)) };
    if !(1..=32).contains(&count) {
        return None;
    }
    let mut found = None;
    for pos in 0..count as u32 {
        let (place, top) = entry(menu, pos)?;
        let Some(place @ (Place::Format | Place::View)) = place else {
            continue;
        };
        if top.hSubMenu.is_invalid() || top.fState.0 & MFS_DISABLED.0 != 0 {
            continue;
        }
        let children = unsafe { GetMenuItemCount(Some(top.hSubMenu)) };
        if !(0..=128).contains(&children) {
            return None;
        }
        for i in 0..children as u32 {
            let (label, item) = entry(top.hSubMenu, i)?;
            if label != Some(Place::Setting) {
                continue;
            }
            if found.is_some()
                || !item.hSubMenu.is_invalid()
                || item.fState.0 & MFS_DISABLED.0 != 0
                || !(1..65535).contains(&item.wID)
            {
                return None;
            }
            let mut area = RECT::default();
            // SAFETY: area is writable, the result is in physical screen pixels.
            unsafe { GetMenuItemRect(Some(root), menu, pos, &mut area) }.ok()?;
            let rect = Rect {
                x: area.left,
                y: area.top,
                w: area.right.checked_sub(area.left)?,
                h: area.bottom.checked_sub(area.top)?,
            };
            if rect.w <= 0 || rect.h <= 0 {
                return None;
            }
            found = Some(Classic {
                item: item.wID,
                reading: Reading {
                    place,
                    rect,
                    checked: Some(item.fState.0 & MFS_CHECKED.0 != 0),
                },
            });
        }
    }
    found
}

fn run_classic(
    hwnd: HWND,
    item: Classic,
    op: Operation,
    guard: &QueuedAction,
) -> Result<Reading, String> {
    if let Operation::Ensure(want) = op {
        let fresh = classic(hwnd).ok_or(UNCLEAR)?;
        if fresh.item != item.item || fresh.reading.place != item.reading.place {
            return Err(UNCLEAR.into());
        }
        if fresh.reading.checked == Some(!want) {
            verify(guard)?;
            // SAFETY: only a verified, enabled menu item in this Notepad
            // window. WM_COMMAND carries an integer menu ID and no pointers.
            let sent = unsafe {
                SendMessageTimeoutW(
                    hwnd,
                    WM_COMMAND,
                    WPARAM(fresh.item as usize),
                    LPARAM(0),
                    SMTO_ABORTIFHUNG | SMTO_ERRORONEXIT,
                    1200,
                    None,
                )
            };
            if sent.0 == 0 {
                return Err(UNCONFIRMED.into());
            }
        }
    }
    Ok(item.reading)
}

struct Control {
    element: IUIAutomationElement,
    place: Place,
    rect: Rect,
    process: i32,
}

fn controls(
    uia: &IUIAutomation,
    window: HWND,
    guard: &QueuedAction,
) -> Result<Option<Control>, String> {
    // SAFETY: the apartment and all its COM objects live on this UIA
    // worker. Do not request document values, text patterns, or edit names.
    unsafe {
        let root = uia.ElementFromHandle(window).map_err(err)?;
        let walker = uia.ControlViewWalker().map_err(err)?;
        let area = rect_of(&root)?;
        let process = root.CurrentProcessId().map_err(err)?;
        let mut stack = vec![(root, 0usize)];
        let mut setting = None;
        let mut menus = Vec::new();
        let mut visited = 0;
        while let Some((el, depth)) = stack.pop() {
            visited += 1;
            if visited > 600 || depth > MAX_DEPTH as usize {
                return Err(UNCLEAR.into());
            }
            if visited % 16 == 1 {
                verify(guard)?;
            }
            let kind = el.CurrentControlType().map_err(err)?;
            if matches!(
                kind,
                UIA_EditControlTypeId
                    | UIA_DocumentControlTypeId
                    | UIA_TabControlTypeId
                    | UIA_TabItemControlTypeId
                    | UIA_TextControlTypeId
            ) || el.CurrentProcessId().ok() != Some(process)
            {
                continue;
            }
            if matches!(
                kind,
                UIA_MenuItemControlTypeId | UIA_ButtonControlTypeId | UIA_CheckBoxControlTypeId
            ) && visible_control(&el, area)
                && el.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
            {
                if let Some(place) = el
                    .CurrentName()
                    .ok()
                    .and_then(|n| menu_label(&n.to_string()))
                {
                    let control = Control {
                        element: el.clone(),
                        place,
                        rect: rect_of(&el)?,
                        process,
                    };
                    match place {
                        Place::Setting if setting.is_some() => return Err(UNCLEAR.into()),
                        Place::Setting => setting = Some(control),
                        _ => menus.push(control),
                    }
                }
            }
            let (children, cut) = children_of(&walker, &el);
            if cut {
                return Err(UNCLEAR.into());
            }
            stack.extend(children.into_iter().map(|child| (child, depth + 1)));
        }
        match (setting, menus.len()) {
            (Some(s), _) => Ok(Some(s)),
            (_, 1) => Ok(menus.pop()),
            (_, 0) => Ok(None),
            _ => Err(UNCLEAR.into()),
        }
    }
}

fn toggle_state(p: &IUIAutomationTogglePattern) -> Option<bool> {
    // SAFETY: pattern obtained from a live control on this thread.
    match unsafe { p.CurrentToggleState() }.ok()? {
        ToggleState_On => Some(true),
        ToggleState_Off => Some(false),
        _ => None,
    }
}

fn modern(control: Control, op: Operation, guard: &QueuedAction) -> Result<Reading, String> {
    let Control {
        element: e,
        place,
        rect,
        process,
    } = control;
    // SAFETY: use only the live control, verify identity and geometry again
    // immediately before a possible change. Fail closed on an unknown state.
    unsafe {
        if !visible_control(&e, rect)
            || rect_of(&e)? != rect
            || e.CurrentProcessId().ok() != Some(process)
            || e.CurrentName()
                .ok()
                .and_then(|v| menu_label(&v.to_string()))
                != Some(place)
            || !e.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
        {
            return Err(UNCLEAR.into());
        }
        let mut checked = None;
        if place == Place::Setting {
            let toggle = e
                .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                .ok();
            checked = toggle.as_ref().and_then(toggle_state);
            if let Operation::Ensure(want) = op {
                let toggle = toggle.ok_or(UNCLEAR)?;
                if toggle_state(&toggle).ok_or(UNCLEAR)? != want {
                    verify(guard)?;
                    toggle.Toggle().map_err(|_| UNCONFIRMED)?;
                }
            }
        } else if matches!(op, Operation::Open) {
            if let Ok(menu) = e.GetCurrentPatternAs::<IUIAutomationExpandCollapsePattern>(
                UIA_ExpandCollapsePatternId,
            ) {
                match menu.CurrentExpandCollapseState().map_err(err)? {
                    ExpandCollapseState_Collapsed => {
                        verify(guard)?;
                        menu.Expand().map_err(err)?;
                    }
                    ExpandCollapseState_Expanded => {}
                    _ => return Err(UNCLEAR.into()),
                }
            } else {
                let button = e
                    .GetCurrentPatternAs::<IUIAutomationInvokePattern>(UIA_InvokePatternId)
                    .map_err(|_| UNCLEAR)?;
                verify(guard)?;
                button.Invoke().map_err(err)?;
            }
        } else if matches!(op, Operation::Ensure(_)) {
            return Err(UNCLEAR.into());
        }
        Ok(Reading {
            place,
            rect,
            checked,
        })
    }
}

pub(super) fn perform(
    uia: &IUIAutomation,
    window: u64,
    op: Operation,
    guard: &QueuedAction,
) -> Result<Reading, String> {
    verify(guard)?;
    let handle = hwnd(window);
    let control = controls(uia, handle, guard);
    // On a classic window the native menu identifies the exact command
    // and its check state, even when only the top-level item is visible.
    if let Some(item) = classic(handle) {
        if op == Operation::Inspect {
            if let Ok(Some(control)) = control.as_ref() {
                if control.place == Place::Setting {
                    return Ok(Reading {
                        place: control.place,
                        rect: control.rect,
                        checked: item.reading.checked,
                    });
                }
            }
        }
        return run_classic(handle, item, op, guard);
    }
    modern(control?.ok_or(UNCLEAR)?, op, guard)
}
