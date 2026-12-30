//! Hit testing happens on the COM worker, not on the thread injecting input.
//! Only values from the verified window leave this apartment.
use super::{element, err, hwnd, rect_of, verify, Snapshot};
use crate::{
    desktop_route::QueuedAction,
    pointer::{Hit, Identity},
    sys::Windows,
};
use windows::Win32::{
    Foundation::POINT,
    System::Ole::{
        SafeArrayDestroy, SafeArrayGetDim, SafeArrayGetElement, SafeArrayGetElemsize,
        SafeArrayGetLBound, SafeArrayGetUBound,
    },
    UI::Accessibility::{IUIAutomation, IUIAutomationElement},
};

const UNKNOWN: &str = "Не удалось подтвердить элемент под указателем. Проверь окно.";

pub(super) fn runtime_id(element: &IUIAutomationElement) -> Result<Vec<i32>, String> {
    // SAFETY: GetRuntimeId transfers ownership of an array of 32-bit integers
    // to this caller. Read individual checked elements, then dispose the array
    // even if the provider returned unsupported dimensions or an invalid range.
    unsafe {
        let id = element.GetRuntimeId().map_err(err)?;
        if id.is_null() {
            return Err(UNKNOWN.into());
        }
        let result = (|| {
            if SafeArrayGetDim(id) != 1 || SafeArrayGetElemsize(id) != 4 {
                return Err(UNKNOWN.into());
            }
            let first = SafeArrayGetLBound(id, 1).map_err(err)?;
            let last = SafeArrayGetUBound(id, 1).map_err(err)?;
            if !(0..64).contains(&(i64::from(last) - i64::from(first))) {
                return Err(UNKNOWN.into());
            }
            let mut values = Vec::new();
            for i in first..=last {
                let mut value = 0i32;
                SafeArrayGetElement(id, &i, (&raw mut value).cast()).map_err(err)?;
                values.push(value);
            }
            Ok(values)
        })();
        SafeArrayDestroy(id).map_err(err)?;
        result
    }
}

pub(super) fn read(
    uia: &IUIAutomation,
    snapshot: &Option<Snapshot>,
    window: u64,
    hit: Hit,
    guard: &QueuedAction,
) -> Result<Identity, String> {
    let (x, y) = hit.point;
    let ready = || {
        verify(guard)?;
        if guard.stamp().is_none() || !super::super::wnd::WinWindows.owns_point(window, x, y) {
            return Err(UNKNOWN.to_owned());
        }
        Ok(())
    };
    ready()?;
    // SAFETY: all UIA interfaces live on this thread. Walk only upwards and
    // establish membership before reading control contents. For an indexed
    // target the hit may be its label or icon, but never a sibling.
    unsafe {
        let root = uia.ElementFromHandle(hwnd(window)).map_err(err)?;
        let target = if let Some((n, bounds)) = hit.node {
            let control = element(uia, snapshot, window, n, guard)?;
            if rect_of(&control)? != bounds
                || !control.CurrentIsEnabled().is_ok_and(|e| e.as_bool())
            {
                return Err(UNKNOWN.into());
            }
            Some(control)
        } else {
            None
        };
        let walker = uia.RawViewWalker().map_err(err)?;
        let leaf = uia.ElementFromPoint(POINT { x, y }).map_err(err)?;
        let mut node = leaf.clone();
        let mut within = false;
        let mut matches = target.is_none();
        for _ in 0..48 {
            verify(guard)?;
            if !node.CurrentIsPassword().is_ok_and(|e| !e.as_bool()) {
                return Err(UNKNOWN.into());
            }
            if let Some(want) = &target {
                matches |= uia.CompareElements(&node, want).map_err(err)?.as_bool();
            }
            if uia.CompareElements(&node, &root).map_err(err)?.as_bool() {
                within = true;
                break;
            }
            node = walker.GetParentElement(&node).map_err(err)?;
        }
        if !within || !matches || !leaf.CurrentIsEnabled().is_ok_and(|e| e.as_bool()) {
            return Err(UNKNOWN.into());
        }
        let bounds = rect_of(&leaf)?;
        if x < bounds.x
            || y < bounds.y
            || x >= bounds.x.saturating_add(bounds.w)
            || y >= bounds.y.saturating_add(bounds.h)
        {
            return Err(UNKNOWN.into());
        }
        ready()?;
        let proof = Identity {
            path: runtime_id(&leaf)?,
            bounds,
            role: leaf.CurrentControlType().map_err(err)?.0,
            name: leaf.CurrentName().map_err(err)?.to_string(),
        };
        ready()?;
        Ok(proof)
    }
}
