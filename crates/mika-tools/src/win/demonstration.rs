//! Native passive demonstrations. Register only on selected subtrees,
//! on one dedicated MTA thread, for the lifetime of the current order.
//! No patterns for invoking controls, reading edit values or synthesizing
//! input are used here.
#![allow(non_upper_case_globals)]
use crate::demonstration::Feed;
use mika_core::demo::{Action, Role, Target};
use std::{
    sync::{Arc, Weak},
    time::Duration,
};
use windows::core::{implement, Ref};
use windows::Win32::{
    Foundation::HWND,
    System::{
        Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        Variant::VARIANT,
    },
    UI::{Accessibility::*, WindowsAndMessaging::GetForegroundWindow},
};

fn foreground() -> u64 {
    // SAFETY: returns only an opaque handle. Never enumerate the foreground tree.
    unsafe { GetForegroundWindow().0 as usize as u64 }
}

#[implement(IUIAutomationEventHandler, IUIAutomationPropertyChangedEventHandler)]
struct Sink {
    source: Weak<Feed>,
    handle: u64,
}
impl Sink {
    fn accept(&self, element: &IUIAutomationElement, action: Action) {
        if foreground() != self.handle {
            return;
        }
        let Some(feed) = self.source.upgrade() else {
            return;
        };
        // SAFETY: use the element only inside its event callback. Cached
        // metadata was explicitly requested on the registering thread.
        unsafe {
            let Ok(pid) = element.CachedProcessId() else {
                return;
            };
            if pid <= 0 {
                return;
            }
            let Some(ticket) = feed.ticket(self.handle, pid as u32) else {
                return;
            };
            if !element.CachedIsPassword().is_ok_and(|x| !x.as_bool())
                || !element.CachedIsOffscreen().is_ok_and(|x| !x.as_bool())
                || !element.CachedIsEnabled().is_ok_and(|x| x.as_bool())
            {
                return;
            }
            let role = match (action, element.CachedControlType()) {
                (Action::Press, Ok(UIA_ButtonControlTypeId)) => Role::Button,
                (Action::Press, Ok(UIA_MenuItemControlTypeId)) => Role::Menu,
                (Action::Toggle, Ok(UIA_CheckBoxControlTypeId)) => Role::Checkbox,
                (Action::Choose, Ok(UIA_TabItemControlTypeId)) => Role::Tab,
                (
                    Action::Choose,
                    Ok(
                        UIA_ListItemControlTypeId
                        | UIA_TreeItemControlTypeId
                        | UIA_DataItemControlTypeId,
                    ),
                ) => Role::Item,
                (Action::Fill, Ok(UIA_EditControlTypeId)) => Role::Edit,
                (Action::Fill, Ok(UIA_DocumentControlTypeId)) => Role::Document,
                _ => return,
            };
            if !feed.fresh(self.handle) || foreground() != self.handle {
                return;
            }
            let target = if action == Action::Fill {
                if !element.CachedHasKeyboardFocus().is_ok_and(|x| x.as_bool()) {
                    return;
                }
                // No entered text or document title. The automation ID
                // may name a known parameter, otherwise ask inside the editor.
                element.CurrentAutomationId()
            } else {
                element.CurrentName()
            }
            .ok()
            .map(|s| Target::from_label(&s.to_string()))
            .unwrap_or(Target::Unknown);
            feed.record(ticket, foreground(), role, action, target);
        }
    }
}
#[allow(non_snake_case)]
impl IUIAutomationEventHandler_Impl for Sink_Impl {
    fn HandleAutomationEvent(
        &self,
        sender: Ref<IUIAutomationElement>,
        eventid: UIA_EVENT_ID,
    ) -> windows_core::Result<()> {
        let action = match eventid {
            UIA_Invoke_InvokedEventId => Action::Press,
            UIA_SelectionItem_ElementSelectedEventId => Action::Choose,
            UIA_Text_TextChangedEventId => Action::Fill,
            _ => return Ok(()),
        };
        if let Some(e) = sender.as_ref() {
            self.accept(e, action)
        }
        Ok(())
    }
}
#[allow(non_snake_case)]
impl IUIAutomationPropertyChangedEventHandler_Impl for Sink_Impl {
    fn HandlePropertyChangedEvent(
        &self,
        sender: Ref<IUIAutomationElement>,
        id: UIA_PROPERTY_ID,
        _: &VARIANT,
    ) -> windows_core::Result<()> {
        if id == UIA_HasKeyboardFocusPropertyId && foreground() == self.handle {
            if let Some(feed) = self.source.upgrade() {
                feed.focus_boundary(self.handle);
            }
        } else if id == UIA_ToggleToggleStatePropertyId {
            if let Some(e) = sender.as_ref() {
                self.accept(e, Action::Toggle)
            }
        }
        Ok(())
    }
}
const EVENTS: [UIA_EVENT_ID; 3] = [
    UIA_Invoke_InvokedEventId,
    UIA_SelectionItem_ElementSelectedEventId,
    UIA_Text_TextChangedEventId,
];

struct Subscription {
    api: IUIAutomation,
    element: IUIAutomationElement,
    handler: IUIAutomationEventHandler,
    toggles: IUIAutomationPropertyChangedEventHandler,
    registered: usize,
    property: bool,
}
impl Drop for Subscription {
    fn drop(&mut self) {
        // SAFETY: still on the original MTA, using only this registration's
        // handlers, including during a partially failed setup.
        unsafe {
            for event in &EVENTS[..self.registered] {
                let _ = self
                    .api
                    .RemoveAutomationEventHandler(*event, &self.element, &self.handler);
            }
            if self.property {
                let _ = self
                    .api
                    .RemovePropertyChangedEventHandler(&self.element, &self.toggles);
            }
        }
    }
}

fn subscribe(feed: &Arc<Feed>) -> Option<Vec<Subscription>> {
    // SAFETY: called on one initialized MTA. Each handle is reprobed
    // before subscription and for every accepted event.
    unsafe {
        let api: IUIAutomation =
            CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER).ok()?;
        let cache = api.CreateCacheRequest().ok()?;
        for key in [
            UIA_ControlTypePropertyId,
            UIA_ProcessIdPropertyId,
            UIA_IsPasswordPropertyId,
            UIA_IsEnabledPropertyId,
            UIA_IsOffscreenPropertyId,
            UIA_HasKeyboardFocusPropertyId,
        ] {
            cache.AddProperty(key).ok()?;
        }
        let mut handlers = vec![];
        for handle in feed.selected() {
            if !feed.fresh(handle) {
                return None;
            }
            let element = api
                .ElementFromHandle(HWND(handle as usize as *mut _))
                .ok()?;
            let sink = || Sink {
                source: Arc::downgrade(feed),
                handle,
            };
            let mut s = Subscription {
                api: api.clone(),
                element,
                handler: sink().into(),
                toggles: sink().into(),
                registered: 0,
                property: false,
            };
            for id in EVENTS {
                api.AddAutomationEventHandler(
                    id,
                    &s.element,
                    TreeScope_Subtree,
                    &cache,
                    &s.handler,
                )
                .ok()?;
                s.registered += 1;
            }
            api.AddPropertyChangedEventHandlerNativeArray(
                &s.element,
                TreeScope_Subtree,
                &cache,
                &s.toggles,
                &[
                    UIA_ToggleToggleStatePropertyId,
                    UIA_HasKeyboardFocusPropertyId,
                ],
            )
            .ok()?;
            s.property = true;
            handlers.push(s);
        }
        Some(handlers)
    }
}

pub fn watch_demo(feed: Arc<Feed>, ready: impl FnOnce(bool)) {
    // SAFETY: this synchronous function is only entered from its dedicated
    // worker. The handlers and COM objects are released before CoUninitialize.
    if unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_err() {
        ready(false);
        return;
    }
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: paired with successful CoInitializeEx above.
            unsafe { CoUninitialize() }
        }
    }
    let _mta = Apartment;
    let Some(_subscriptions) = subscribe(&feed) else {
        ready(false);
        return;
    };
    ready(feed.live());
    while feed.live() {
        feed.observe(foreground());
        std::thread::sleep(Duration::from_millis(75));
    }
}
