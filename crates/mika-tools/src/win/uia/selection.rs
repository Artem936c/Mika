//! Keep a single COM range on the automation thread. It is never restored,
//! reselected or shared with a model. A restarted worker forgets the range.
use super::*;
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) struct Remembered {
    key: u64,
    field: IUIAutomationElement,
    document: Option<(IUIAutomationElement, String)>,
    range: IUIAutomationTextRange,
    marker: Option<IUIAutomationTextRange>,
}
const UNKNOWN: &str = "Не удалось проверить выделение. Выдели один фрагмент в текстовом поле.";
const CHANGED: &str = "Выделение изменилось. Выдели текст заново.";

pub(super) fn read(
    uia: &IUIAutomation,
    window: u64,
    previous: Option<u64>,
    guard: &crate::desktop_route::QueuedAction,
    saved: &mut Option<Remembered>,
) -> Result<(u64, String), String> {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let ready = || ready(window, guard);
    let Focused {
        field,
        document,
        range,
    } = focused(uia, window, guard)?;
    // SAFETY: the worker owns the COM objects and no pointer leaves its apartment.
    unsafe {
        let key = if let Some(key) = previous {
            let old = saved.as_ref().filter(|old| old.key == key).ok_or(CHANGED)?;
            if !same_document(uia, old, &field, &document)
                || !range.Compare(&old.range).is_ok_and(|same| same.as_bool())
            {
                return Err(CHANGED.into());
            }
            key
        } else {
            NEXT.fetch_add(1, Ordering::Relaxed)
        };
        ready()?;
        // Never paste over a partially read selection.
        let text = range.GetText(16_002).map_err(|_| UNKNOWN)?.to_string();
        ready()?;
        // Refresh a separate collapsed marker just before writing. Providers
        // without endpoint support can still be used to read a selection.
        let marker = range
            .Clone()
            .and_then(|start| {
                start.MoveEndpointByRange(END, &range, START)?;
                Ok(start)
            })
            .ok();
        if let Some(old) = saved.as_mut().filter(|_| previous.is_some()) {
            old.marker = marker;
        } else {
            *saved = Some(Remembered {
                key,
                field,
                document,
                range,
                marker,
            });
        }
        Ok((key, text))
    }
}

const START: TextPatternRangeEndpoint = TextPatternRangeEndpoint_Start;
const END: TextPatternRangeEndpoint = TextPatternRangeEndpoint_End;

struct Focused {
    field: IUIAutomationElement,
    document: Option<(IUIAutomationElement, String)>,
    range: IUIAutomationTextRange,
}

fn ready(window: u64, guard: &crate::desktop_route::QueuedAction) -> Result<(), String> {
    use crate::sys::Windows;
    verify(guard)?;
    if guard.stamp().is_none()
        || super::super::wnd::WinWindows
            .foreground()
            .is_none_or(|w| w.id != window)
    {
        return Err(CHANGED.to_owned());
    }
    Ok(())
}

fn focused(
    uia: &IUIAutomation,
    window: u64,
    guard: &crate::desktop_route::QueuedAction,
) -> Result<Focused, String> {
    let ready = || ready(window, guard);
    ready()?;
    // SAFETY: all objects live in this worker's COM apartment. No raw data
    // is dereferenced; range indices are checked against the array length.
    unsafe {
        let root = uia.ElementFromHandle(hwnd(window)).map_err(|_| CHANGED)?;
        let field = uia.GetFocusedElement().map_err(|_| UNKNOWN)?;
        let walker = uia.RawViewWalker().map_err(|_| UNKNOWN)?;
        let mut node = field.clone();
        // A UIA provider may live in a different process. Verify actual
        // ancestry within the granted window before touching any content.
        let mut inside = false;
        let mut document = None;
        for _ in 0..48 {
            if document.is_none()
                && node.CurrentControlType().map_err(|_| UNKNOWN)? == UIA_DocumentControlTypeId
            {
                document = Some(node.clone());
            }
            if uia
                .CompareElements(&node, &root)
                .is_ok_and(|same| same.as_bool())
            {
                inside = true;
                break;
            }
            node = walker.GetParentElement(&node).map_err(|_| UNKNOWN)?;
        }
        if !inside
            || !field.CurrentIsPassword().is_ok_and(|p| !p.as_bool())
            || !field.CurrentHasKeyboardFocus().is_ok_and(|v| v.as_bool())
        {
            return Err(UNKNOWN.into());
        }
        ready()?;
        // Read document metadata only after proving the field belongs to
        // the selected window. Same title alone does not identify a tab.
        let document = match document {
            Some(doc) => {
                let name = doc.CurrentName().map_err(|_| UNKNOWN)?.to_string();
                Some((doc, name))
            }
            None => None,
        };
        let pattern = field
            .GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
            .map_err(|_| UNKNOWN)?;
        let ranges = pattern.GetSelection().map_err(|_| UNKNOWN)?;
        if ranges.Length().map_err(|_| UNKNOWN)? != 1 {
            return Err(UNKNOWN.into());
        }
        let range = ranges.GetElement(0).map_err(|_| UNKNOWN)?;
        ready()?;
        Ok(Focused {
            field,
            document,
            range,
        })
    }
}

fn same_document(
    uia: &IUIAutomation,
    old: &Remembered,
    field: &IUIAutomationElement,
    document: &Option<(IUIAutomationElement, String)>,
) -> bool {
    // SAFETY: both elements were obtained in this apartment.
    unsafe {
        let matched = match (&old.document, document) {
            (None, None) => true,
            (Some((previous, before)), Some((current, now))) => {
                before == now
                    && uia
                        .CompareElements(previous, current)
                        .is_ok_and(|same| same.as_bool())
            }
            _ => false,
        };
        matched
            && uia
                .CompareElements(field, &old.field)
                .is_ok_and(|same| same.as_bool())
    }
}

/// Read only the range from the pre-write marker to the resulting caret.
/// A provider may move the marker or invalidate all old text ranges. That
/// leaves the attempt unconfirmed. Never select text or send a second chord.
pub(super) fn confirm(
    uia: &IUIAutomation,
    window: u64,
    key: u64,
    expected: &str,
    guard: &crate::desktop_route::QueuedAction,
    saved: &mut Option<Remembered>,
) -> Result<bool, String> {
    if expected.is_empty()
        || expected.chars().count() > 24_000
        || saved.as_ref().is_none_or(|s| s.key != key)
    {
        return Ok(false);
    }
    let old = saved.take().ok_or(CHANGED)?;
    let Some(marker) = old.marker.as_ref() else {
        return Ok(false);
    };
    let Focused {
        field,
        document,
        range,
    } = focused(uia, window, guard)?;
    if !same_document(uia, &old, &field, &document) {
        return Ok(false);
    }
    ready(window, guard)?;
    // SAFETY: the candidate is a private range clone. MoveEndpointByRange
    // changes only this copy. It never modifies the user's selection.
    let equal = unsafe {
        if marker.CompareEndpoints(START, marker, END).ok() != Some(0)
            || !marker
                .CompareEndpoints(START, &range, END)
                .is_ok_and(|order| order < 0)
        {
            return Ok(false);
        }
        if range.CompareEndpoints(START, &range, END).ok() != Some(0)
            && range.CompareEndpoints(START, marker, START).ok() != Some(0)
        {
            return Ok(false);
        }
        let candidate = range.Clone().map_err(|_| UNKNOWN)?;
        candidate
            .MoveEndpointByRange(START, marker, START)
            .map_err(|_| UNKNOWN)?;
        if candidate.CompareEndpoints(START, marker, START).ok() != Some(0)
            || candidate.CompareEndpoints(END, &range, END).ok() != Some(0)
        {
            return Ok(false);
        }
        ready(window, guard)?;
        let answer = candidate
            .GetText(expected.encode_utf16().count() as i32 + 2)
            .map_err(|_| UNKNOWN)?;
        answer.iter().copied().eq(expected.encode_utf16())
    };
    ready(window, guard)?;
    Ok(equal)
}
