//! Narrow read-only walk. Do not materialize a general tree, fetch input
//! values, follow links outside the process or disturb stored action targets.
use super::*;
use crate::desktop_route::QueuedAction;

fn belongs(e: &IUIAutomationElement, pid: u32, bounds: Rect) -> bool {
    // SAFETY: on the COM owner thread. Fail closed on unsupported privacy queries.
    unsafe {
        e.CurrentProcessId().is_ok_and(|v| v > 0 && v as u32 == pid) && visible_control(e, bounds)
    }
}

fn read_one(
    el: &IUIAutomationElement,
    kind: UIA_CONTROLTYPE_ID,
    pid: u32,
    bounds: Rect,
) -> Option<Indicator> {
    // SAFETY: read-only calls on visible, unprotected controls of this process.
    unsafe {
        let area = rect_of(el).ok()?;
        let automation = el.CurrentAutomationId().ok()?.to_string();
        if kind == UIA_TextControlTypeId {
            return Indicator::text(&el.CurrentName().ok()?.to_string(), &automation, area);
        }
        if kind != UIA_ProgressBarControlTypeId {
            return None;
        }
        let label = match el.CurrentLabeledBy() {
            Ok(e)
                if belongs(&e, pid, bounds)
                    && e.CurrentControlType().ok()? == UIA_TextControlTypeId =>
            {
                e.CurrentName().ok()?
            }
            Ok(_) => return None,
            Err(_) => el.CurrentName().ok()?,
        };
        let p = el
            .GetCurrentPatternAs::<IUIAutomationRangeValuePattern>(UIA_RangeValuePatternId)
            .ok()?;
        let range = (
            p.CurrentMinimum().ok()?,
            p.CurrentMaximum().ok()?,
            p.CurrentValue().ok()?,
        );
        Indicator::progress(&label.to_string(), &automation, area, range)
    }
}

pub(super) fn read(
    uia: &IUIAutomation,
    window: u64,
    guard: &QueuedAction,
) -> Result<Vec<Indicator>, String> {
    const LIMIT: &str = "Нужен точнее выбранный фрагмент окна";
    verify(guard)?;
    let pid = super::super::wnd::process_id(hwnd(window));
    if pid == 0 || pid == std::process::id() {
        return Err(LIMIT.into());
    }
    // SAFETY: all COM objects live on this worker thread. Stop before reading
    // text after any change of the window, order or time budget.
    unsafe {
        let root = uia.ElementFromHandle(hwnd(window)).map_err(err)?;
        let bounds = rect_of(&root)?;
        let walker = uia.ControlViewWalker().map_err(err)?;
        let mut stack = vec![(root, 0u8)];
        let mut visited = 0;
        let mut out = Vec::new();
        while let Some((el, depth)) = stack.pop() {
            visited += 1;
            if visited % 16 == 1 {
                verify(guard)?
            }
            if visited > MAX_VISITED {
                return Err(LIMIT.into());
            }
            if !belongs(&el, pid, bounds) {
                continue;
            }
            let kind = el.CurrentControlType().map_err(err)?;
            if matches!(kind, UIA_TextControlTypeId | UIA_ProgressBarControlTypeId) {
                verify(guard)?;
                if let Some(item) = read_one(&el, kind, pid, bounds) {
                    if !belongs(&el, pid, bounds) {
                        return Err(LIMIT.into());
                    }
                    out.push(item);
                }
                continue;
            }
            // Text fields can contain sensitive or user-entered data.
            if matches!(kind, UIA_EditControlTypeId | UIA_ComboBoxControlTypeId) {
                continue;
            }
            let (children, partial) = children_of(&walker, &el);
            if partial
                || visited + stack.len() + children.len() > MAX_VISITED
                || depth >= MAX_DEPTH && !children.is_empty()
            {
                // A truncated scan cannot prove uniqueness.
                return Err(LIMIT.into());
            }
            stack.extend(children.into_iter().rev().map(|c| (c, depth + 1)));
        }
        verify(guard)?;
        Ok(out)
    }
}
