//! Direct operations on a visible, explicitly selected control. All
//! apartment-bound Office objects and the session stay on one thread.
use crate::document_editor::{App, Authorize, Bridge, Error, Place, Result, Seal};
use mika_core::{
    document_patch::{Change, Span, State, Version, MAX_TEXT},
    work_order::{WindowId, WindowSource},
};
use windows::Win32::{
    Foundation::HWND,
    System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED},
};
mod dispatch;
mod notepad;
mod office;
mod target;

pub(crate) struct Apartment(#[allow(dead_code)] std::marker::PhantomData<*mut ()>);
impl Apartment {
    pub(crate) fn enter() -> Result<Self> {
        // SAFETY: the new worker owns one STA and releases all references
        // before the matching CoUninitialize on the same thread.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }
            .ok()
            .map_err(|_| Error::Unavailable)?;
        Ok(Self(std::marker::PhantomData))
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: successful initialization is paired on this worker.
        unsafe { CoUninitialize() }
    }
}

#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Target {
    pub app: App,
    pub release: String,
    window: WindowId,
    child: HWND,
}
enum Adapter {
    Notepad,
    Office(Box<office::Office>),
}
pub(crate) struct Native {
    target: Target,
    adapter: Adapter,
}
impl Native {
    pub(crate) fn attach(source: &WindowSource, expected: &Target) -> Result<Self> {
        let target = Target::probe(source)?;
        if target != *expected {
            return Err(Error::Unavailable);
        }
        let adapter = if target.app == App::Notepad {
            Adapter::Notepad
        } else {
            Adapter::Office(Box::new(office::Office::attach(&target)?))
        };
        Ok(Self { target, adapter })
    }
}
impl Bridge for Native {
    fn app(&self) -> App {
        self.target.app
    }
    fn read(&mut self) -> Result<Version> {
        self.target.check()?;
        match &self.adapter {
            Adapter::Notepad => notepad::read(&self.target),
            Adapter::Office(app) => app.read(),
        }
    }
    fn inspect(&mut self, range: Span) -> Result<Seal> {
        self.target.check()?;
        match &self.adapter {
            Adapter::Notepad => notepad::inspect(&notepad::read(&self.target)?, range),
            Adapter::Office(app) => app.inspect(range),
        }
    }
    fn write(&mut self, change: &Change, authorize: &mut Authorize<'_>) -> Result<()> {
        self.target.check()?;
        match &self.adapter {
            Adapter::Notepad => notepad::write(&self.target, change, authorize),
            Adapter::Office(app) => app.write(&self.target, change, authorize),
        }
    }
}
