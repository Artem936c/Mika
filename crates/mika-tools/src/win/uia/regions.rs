//! Isolated range scan. No accessible names, row values, edit contents,
//! pixels or external COM references are returned to the caller.
use super::*;
use crate::{desktop_route::QueuedAction, sys::Windows};
use mika_core::target_grid::Area;
const INVALID: &str = "Не могу сверить область прокрутки. Покажи её ещё раз.";
const LIMIT: &str = "В окне слишком много областей. Выбери окно поменьше.";

struct Visible {
    identity: RegionInfo,
    control: IUIAutomationElement,
}

fn available(el: &IUIAutomationElement, pid: u32, bounds: Rect) -> bool {
    // SAFETY: Read-only COM properties on this worker thread.
    unsafe {
        el.CurrentProcessId()
            .is_ok_and(|v| v > 0 && v as u32 == pid)
            && visible_control(el, bounds)
            && el.CurrentIsEnabled().is_ok_and(|v| v.as_bool())
    }
}

fn position(
    el: &IUIAutomationElement,
    pattern: &IUIAutomationScrollPattern,
) -> Result<RegionInfo, String> {
    let Rect { x, y, w, h } = rect_of(el)?;
    // SAFETY: This worker owns both interfaces for the enclosing call.
    unsafe {
        RegionInfo::new(
            hit::runtime_id(el)?,
            Area { x, y, w, h },
            pattern.CurrentVerticalScrollPercent().map_err(err)?,
            pattern.CurrentVerticalViewSize().map_err(err)?,
        )
        .ok_or_else(|| INVALID.into())
    }
}

fn visit(uia: &IUIAutomation, window: u64, guard: &QueuedAction) -> Result<Vec<Visible>, String> {
    verify(guard)?;
    let pid = super::super::wnd::process_id(hwnd(window));
    if guard.stamp().is_none() || pid == 0 || pid == std::process::id() {
        return Err(INVALID.into());
    }
    // SAFETY: COM stays on this UIA worker. Do not descend into protected
    // controls, other processes or individual list rows. The list itself
    // identifies the surface. Its descendants can be virtualized.
    unsafe {
        let root = uia.ElementFromHandle(hwnd(window)).map_err(err)?;
        let bounds = rect_of(&root)?;
        let walker = uia.ControlViewWalker().map_err(err)?;
        let mut stack = vec![(root, 0u8)];
        let mut out = vec![];
        let mut seen = 0;
        while let Some((el, depth)) = stack.pop() {
            seen += 1;
            verify(guard)?;
            if !available(&el, pid, bounds) {
                continue;
            }
            let kind = el.CurrentControlType().map_err(err)?;
            if matches!(
                kind,
                UIA_EditControlTypeId
                    | UIA_ComboBoxControlTypeId
                    | UIA_SpinnerControlTypeId
                    | UIA_SliderControlTypeId
                    | UIA_ListItemControlTypeId
                    | UIA_DataItemControlTypeId
                    | UIA_TreeItemControlTypeId
                    | UIA_ScrollBarControlTypeId
                    | UIA_TextControlTypeId
            ) {
                continue;
            }
            if let Ok(pattern) =
                el.GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            {
                if pattern
                    .CurrentVerticallyScrollable()
                    .map_err(err)?
                    .as_bool()
                {
                    let identity = position(&el, &pattern)?;
                    if !available(&el, pid, bounds) {
                        return Err(INVALID.into());
                    }
                    out.push(Visible {
                        identity,
                        control: el,
                    });
                    if out.len() > 99 {
                        return Err(LIMIT.into());
                    }
                    continue;
                }
            }
            let (children, partial) = children_of(&walker, &el);
            if partial
                || seen + stack.len() + children.len() > MAX_VISITED
                || depth >= MAX_DEPTH && !children.is_empty()
            {
                return Err(LIMIT.into());
            }
            stack.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
        }
        verify(guard)?;
        Ok(out)
    }
}

pub(super) fn read(
    uia: &IUIAutomation,
    window: u64,
    guard: &QueuedAction,
) -> Result<Vec<RegionInfo>, String> {
    visit(uia, window, guard).map(|items| items.into_iter().map(|v| v.identity).collect())
}

pub(super) fn shift(
    uia: &IUIAutomation,
    window: u64,
    target: &RegionInfo,
    lines: i8,
    guard: &QueuedAction,
) -> Result<(), String> {
    if !target.can_move(lines) {
        return Err(INVALID.into());
    }
    let mut candidates = visit(uia, window, guard)?
        .into_iter()
        .filter(|v| v.identity.key == target.key);
    let item = candidates.next().ok_or(INVALID)?;
    if item.identity != *target || candidates.next().is_some() {
        return Err(INVALID.into());
    }
    let el = item.control;
    let pid = super::super::wnd::process_id(hwnd(window));
    if pid == 0 {
        return Err(INVALID.into());
    }
    let direction = if lines < 0 {
        ScrollAmount_SmallDecrement
    } else {
        ScrollAmount_SmallIncrement
    };
    let (x, y) = target.area.center();
    // SAFETY: Use only this previously checked COM control. A failure,
    // including a timeout after a partial move, never switches to the wheel.
    unsafe {
        let pattern = el
            .GetCurrentPatternAs::<IUIAutomationScrollPattern>(UIA_ScrollPatternId)
            .map_err(err)?;
        for step in 0..lines.unsigned_abs() {
            verify(guard)?;
            let bounds = super::super::wnd::WinWindows
                .bounds(window)
                .ok_or(INVALID)?;
            if !available(&el, pid, bounds)
                || !pattern
                    .CurrentVerticallyScrollable()
                    .map_err(err)?
                    .as_bool()
            {
                return Err(INVALID.into());
            }
            let now = position(&el, &pattern)?;
            if !target.same_region(&now)
                || step == 0 && target != &now
                || !super::super::wnd::WinWindows.owns_point(window, x, y)
            {
                return Err(INVALID.into());
            }
            if !now.can_move(lines) {
                break;
            }
            verify(guard)?;
            pattern
                .Scroll(ScrollAmount_NoAmount, direction)
                .map_err(err)?;
        }
    }
    verify(guard)
}
