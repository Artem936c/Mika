//! Replay uses its own short-lived COM identity map. It never calls the
//! generic numbered UI tools, changes focus, synthesizes input, or presses
//! a button whose outcome cannot be read back.
use super::*;
use crate::{
    desktop_route::QueuedAction,
    replay::{
        driver::{self, State, Surface},
        month, Intent, Operation, Reply as Outcome,
    },
};
use mika_core::{
    demo::{DemoStep, Role, Target},
    flow_repair::{Anchor, Control, Error},
    work_order::{Stamp, WindowSource},
};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(1);
const LIMIT: usize = 1024;
struct Entry {
    control: Control,
    element: IUIAutomationElement,
}
#[derive(Default)]
pub(super) struct Cache {
    owner: Option<(Stamp, u64)>,
    entries: Vec<Entry>,
}

struct Desktop<'a> {
    uia: &'a IUIAutomation,
    guard: &'a QueuedAction,
    cache: &'a mut Cache,
    source: WindowSource,
    step: DemoStep,
    bounds: Rect,
}
pub(super) fn perform(
    uia: &IUIAutomation,
    guard: &QueuedAction,
    cache: &mut Cache,
    op: Operation,
) -> Result<Outcome, String> {
    const CHANGED: &str = "Источник изменился. Проверь окно и элемент.";
    verify(guard)?;
    if guard.stamp() != Some(op.stamp()) || !op.live() {
        return Err(CHANGED.into());
    }
    let owner = (op.stamp(), op.window());
    if cache.owner != Some(owner) {
        cache.entries.clear();
        cache.owner = Some(owner);
    }
    let source =
        crate::observation::probe(&super::super::wnd::WinWindows, op.window()).ok_or(CHANGED)?;
    // SAFETY: same worker, COM is initialized, and the handle is bound to
    // the live source. Bounds are used only to exclude hidden controls.
    let root = unsafe { uia.ElementFromHandle(hwnd(op.window())) }.map_err(|_| CHANGED)?;
    let bounds = rect_of(&root)?;
    let mut desktop = Desktop {
        uia,
        guard,
        cache,
        source,
        bounds,
        step: op.expected(),
    };
    driver::perform(op, &mut desktop).map_err(|_| CHANGED.to_owned())
}

fn role_of(kind: UIA_CONTROLTYPE_ID) -> Option<Role> {
    Some(match kind {
        UIA_ButtonControlTypeId => Role::Button,
        UIA_MenuItemControlTypeId => Role::Menu,
        UIA_TabItemControlTypeId => Role::Tab,
        UIA_ListItemControlTypeId | UIA_TreeItemControlTypeId | UIA_DataItemControlTypeId => {
            Role::Item
        }
        UIA_CheckBoxControlTypeId => Role::Checkbox,
        UIA_EditControlTypeId => Role::Edit,
        UIA_DocumentControlTypeId => Role::Document,
        _ => return None,
    })
}
impl Desktop<'_> {
    fn active(&self) -> Result<(), Error> {
        verify(self.guard).map_err(|_| Error::Stopped)
    }
    fn describe(&self, element: &IUIAutomationElement, key: u64) -> Result<Option<Control>, Error> {
        // SAFETY: only current properties of an element in this apartment.
        // Edit and document names can themselves contain the field text.
        unsafe {
            let role = role_of(
                element
                    .CurrentControlType()
                    .map_err(|_| Error::Incomplete)?,
            );
            if role != Some(self.step.role)
                || !visible_control(element, self.bounds)
                || !element.CurrentIsEnabled().is_ok_and(|b| b.as_bool())
                || element.CurrentProcessId().ok() != Some(self.source.id.pid as i32)
            {
                return Ok(None);
            }
            let role = self.step.role;
            let id = element
                .CurrentAutomationId()
                .map_err(|_| Error::Incomplete)?
                .to_string();
            let label = if matches!(role, Role::Edit | Role::Document) {
                id.clone()
            } else {
                element
                    .CurrentName()
                    .map_err(|_| Error::Incomplete)?
                    .to_string()
            };
            let target = Target::from_label(&label);
            if target != self.step.target {
                return Ok(None);
            }
            let r = rect_of(element).map_err(|_| Error::Incomplete)?;
            Ok(Some(Control {
                key,
                role,
                target,
                month: if target == Target::Month {
                    month(&label)
                } else {
                    None
                },
                enabled: true,
                visible: true,
                protected: false,
                region: [r.x, r.y, r.w, r.h],
                anchor: Anchor::new(&self.source.process, &id, role, target),
            }))
        }
    }
    fn target(&self, id: u64) -> Result<&IUIAutomationElement, Error> {
        self.active()?;
        let e = self
            .cache
            .entries
            .iter()
            .find(|e| e.control.key == id)
            .ok_or(Error::Stale)?;
        let now = self.describe(&e.element, id)?.ok_or(Error::Stale)?;
        if now.anchor != e.control.anchor || now.month != e.control.month {
            return Err(Error::Stale);
        }
        self.active()?;
        Ok(&e.element)
    }
    fn key(&self, el: &IUIAutomationElement) -> Result<u64, Error> {
        for old in &self.cache.entries {
            // SAFETY: both providers were obtained on this MTA thread.
            if unsafe { self.uia.CompareElements(el, &old.element) }
                .is_ok_and(|same| same.as_bool())
            {
                return Ok(old.control.key);
            }
        }
        NEXT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
            .map_err(|_| Error::Stale)
    }
}
impl Surface for Desktop<'_> {
    fn check(&self, op: &Operation) -> Result<WindowSource, Error> {
        self.active()?;
        if self.guard.stamp() != Some(op.stamp()) || op.window() != self.source.id.handle {
            return Err(Error::Window);
        }
        Ok(self.source.clone())
    }
    fn scan(&mut self, op: &Operation) -> Result<(Vec<Control>, bool), Error> {
        self.check(op)?;
        let mut next: Vec<Entry> = Vec::new();
        // SAFETY: bounded child scans in this worker. A failed enumeration
        // is incomplete, never evidence that a candidate is unique.
        unsafe {
            let root = self
                .uia
                .ElementFromHandle(hwnd(op.window()))
                .map_err(|_| Error::Window)?;
            if root.CurrentProcessId().ok() != Some(self.source.id.pid as i32) {
                return Err(Error::Window);
            }
            self.bounds = rect_of(&root).map_err(|_| Error::Window)?;
            let condition = self
                .uia
                .CreateTrueCondition()
                .map_err(|_| Error::Incomplete)?;
            let mut stack = vec![root];
            let mut budget = LIMIT;
            while let Some(parent) = stack.pop() {
                self.active()?;
                let children = parent
                    .FindAll(TreeScope_Children, &condition)
                    .map_err(|_| Error::Incomplete)?;
                let n = children.Length().map_err(|_| Error::Incomplete)?;
                budget = budget.checked_sub(n as usize).ok_or(Error::Incomplete)?;
                for i in 0..n {
                    if i % 16 == 0 {
                        self.active()?;
                    }
                    let el = children.GetElement(i).map_err(|_| Error::Incomplete)?;
                    if el.CurrentProcessId().ok() != Some(self.source.id.pid as i32)
                        || !el.CurrentIsPassword().is_ok_and(|b| !b.as_bool())
                    {
                        continue;
                    }
                    if let Some(mut control) = self.describe(&el, 0)? {
                        if next.len() >= 256 {
                            return Err(Error::Incomplete);
                        }
                        control.key = self.key(&el)?;
                        if next.iter().any(|v| v.control.key == control.key) {
                            return Err(Error::Incomplete);
                        }
                        next.push(Entry {
                            control,
                            element: el.clone(),
                        });
                    }
                    // Descendant names inside edit controls may contain
                    // arbitrary typed content. Do not enumerate them.
                    if el
                        .CurrentControlType()
                        .is_ok_and(|kind| kind != UIA_EditControlTypeId)
                    {
                        stack.push(el);
                    }
                }
            }
        }
        self.active()?;
        let rows = next.iter().map(|v| v.control.clone()).collect();
        self.cache.entries = next;
        Ok((rows, false))
    }
    fn read(&self, id: u64, want: &Intent) -> Result<State, Error> {
        let element = self.target(id)?;
        // SAFETY: query the exact supported pattern on this apartment.
        unsafe {
            match want {
                Intent::Text(_) => {
                    let value = element
                        .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                        .map_err(|_| Error::Stale)?;
                    if value
                        .CurrentIsReadOnly()
                        .map_err(|_| Error::Stale)?
                        .as_bool()
                    {
                        return Err(Error::Stale);
                    }
                    self.active()?;
                    let text = value.CurrentValue().map_err(|_| Error::Stale)?;
                    if text.len() > 1024 {
                        return Err(Error::Input);
                    }
                    Ok(State::Text(
                        String::from_utf16(&text).map_err(|_| Error::Stale)?,
                    ))
                }
                Intent::Set(_) => {
                    let toggle = element
                        .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                        .map_err(|_| Error::Stale)?;
                    match toggle.CurrentToggleState().map_err(|_| Error::Stale)? {
                        ToggleState_On => Ok(State::Enabled(true)),
                        ToggleState_Off => Ok(State::Enabled(false)),
                        _ => Err(Error::Stale),
                    }
                }
                Intent::Select => {
                    let item = element
                        .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                            UIA_SelectionItemPatternId,
                        )
                        .map_err(|_| Error::Stale)?;
                    Ok(State::Enabled(
                        item.CurrentIsSelected()
                            .map_err(|_| Error::Stale)?
                            .as_bool(),
                    ))
                }
                Intent::Handoff => Err(Error::Input),
            }
        }
    }
    fn write(&mut self, id: u64, want: &Intent, before: &State) -> bool {
        let Ok(element) = self.target(id) else {
            return false;
        };
        let granted =
            || self.read(id, want).is_ok_and(|now| now == *before) && self.active().is_ok();
        // SAFETY: recheck capability, identity and prior state after pattern
        // lookup. One provider call only, without a keyboard/mouse fallback.
        unsafe {
            match want {
                Intent::Text(text) => element
                    .GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
                    .is_ok_and(|p| granted() && p.SetValue(&BSTR::from(text.as_str())).is_ok()),
                Intent::Set(_) => element
                    .GetCurrentPatternAs::<IUIAutomationTogglePattern>(UIA_TogglePatternId)
                    .is_ok_and(|p| granted() && p.Toggle().is_ok()),
                Intent::Select => element
                    .GetCurrentPatternAs::<IUIAutomationSelectionItemPattern>(
                        UIA_SelectionItemPatternId,
                    )
                    .is_ok_and(|p| granted() && p.Select().is_ok()),
                Intent::Handoff => false,
            }
        }
    }
}
