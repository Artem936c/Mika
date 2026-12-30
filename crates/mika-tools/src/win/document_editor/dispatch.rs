//! Narrow Office Automation calls. Only static member names, integer
//! coordinates and a reviewed BSTR are passed to Office. No evaluation,
//! document opening, application activation or late lookup of user input.
use super::*;
use windows::{
    core::{IUnknown, Interface, BSTR, GUID, PCWSTR},
    Win32::{
        System::{
            Com::{
                IDispatch, DISPATCH_FLAGS, DISPATCH_METHOD, DISPATCH_PROPERTYGET,
                DISPATCH_PROPERTYPUT, DISPPARAMS,
            },
            Ole::DISPID_PROPERTYPUT,
            Variant::{
                VARIANT, VT_BOOL, VT_BSTR, VT_DISPATCH, VT_I2, VT_I4, VT_INT, VT_R4, VT_R8, VT_UI2,
                VT_UI4,
            },
        },
        UI::{Accessibility::AccessibleObjectFromWindow, WindowsAndMessaging::OBJID_NATIVEOM},
    },
};

const LOCALE: u32 = 0x0409;
#[derive(Clone)]
pub(super) struct Object {
    object: IDispatch,
    identity: IUnknown,
}
pub(super) struct Setter {
    destination: Object,
    id: i32,
    value: VARIANT,
}
impl Setter {
    /// The DISPID and all input data have already been obtained before
    /// the final authorization. This is the only Office mutation site.
    pub(super) fn set(mut self) -> Result<()> {
        self.destination
            .invoke(
                self.id,
                DISPATCH_PROPERTYPUT,
                std::slice::from_mut(&mut self.value),
            )
            .map(|_| ())
    }
}
impl Object {
    fn new(object: IDispatch) -> Result<Self> {
        let identity = object.cast::<IUnknown>().map_err(|_| Error::Unavailable)?;
        Ok(Self { object, identity })
    }
    pub(super) fn window(hwnd: HWND) -> Result<Self> {
        let mut raw = std::ptr::null_mut();
        // SAFETY: native object model of one validated Office pane.
        // A successful query owns a reference to the requested interface.
        let object = unsafe {
            AccessibleObjectFromWindow(hwnd, OBJID_NATIVEOM.0 as u32, &IDispatch::IID, &mut raw)
                .map_err(|_| Error::Unavailable)?;
            if raw.is_null() {
                return Err(Error::Unavailable);
            }
            IDispatch::from_raw(raw)
        };
        Self::new(object)
    }
    pub(super) fn id(&self) -> u64 {
        self.identity.as_raw() as usize as u64
    }
    pub(super) fn same(&self, other: &Self) -> Result<()> {
        if self.id() != other.id() {
            return Err(Error::Unavailable);
        }
        Ok(())
    }
    fn member(&self, name: &'static str) -> Result<i32> {
        let wide = name.encode_utf16().chain(Some(0)).collect::<Vec<_>>();
        let mut id = -1;
        // SAFETY: one null-terminated static property name, one output ID.
        unsafe {
            self.object
                .GetIDsOfNames(&GUID::zeroed(), &PCWSTR(wide.as_ptr()), 1, LOCALE, &mut id)
        }
        .map_err(|_| Error::Unsupported)?;
        Ok(id)
    }
    fn invoke(&self, id: i32, flags: DISPATCH_FLAGS, args: &mut [VARIANT]) -> Result<VARIANT> {
        let mut property = DISPID_PROPERTYPUT;
        let mut params = DISPPARAMS::default();
        if !args.is_empty() {
            params.rgvarg = args.as_mut_ptr();
            params.cArgs = args.len() as u32;
        }
        if flags == DISPATCH_PROPERTYPUT {
            params.rgdispidNamedArgs = &mut property;
            params.cNamedArgs = 1;
        }
        let mut value = VARIANT::default();
        let output = (flags != DISPATCH_PROPERTYPUT).then_some(&mut value as *mut VARIANT);
        // SAFETY: arguments are live, reversed for COM, and cleared by
        // their VARIANT destructors. No user string becomes a method name.
        unsafe {
            self.object.Invoke(
                id,
                &GUID::zeroed(),
                LOCALE,
                flags,
                &params,
                output,
                None,
                None,
            )
        }
        .map_err(|_| Error::Unavailable)?;
        Ok(value)
    }
    fn get(&self, name: &'static str) -> Result<VARIANT> {
        self.invoke(self.member(name)?, DISPATCH_PROPERTYGET, &mut [])
    }
    fn dispatch(value: VARIANT) -> Result<Self> {
        if value.vt() != VT_DISPATCH {
            return Err(Error::Unsupported);
        }
        Self::new(IDispatch::try_from(&value).map_err(|_| Error::Unavailable)?)
    }
    pub(super) fn object(&self, name: &'static str) -> Result<Self> {
        Self::dispatch(self.get(name)?)
    }
    pub(super) fn call(&self, name: &'static str, args: &[usize]) -> Result<Self> {
        let mut args = args
            .iter()
            .rev()
            .map(|&v| {
                i32::try_from(v)
                    .map(VARIANT::from)
                    .map_err(|_| Error::TooLarge)
            })
            .collect::<Result<Vec<_>>>()?;
        Self::dispatch(self.invoke(
            self.member(name)?,
            DISPATCH_METHOD | DISPATCH_PROPERTYGET,
            &mut args,
        )?)
    }
    pub(super) fn text(&self, name: &'static str) -> Result<String> {
        let value = self.get(name)?;
        if value.vt() != VT_BSTR {
            return Err(Error::Unsupported);
        }
        let text = BSTR::try_from(&value).map_err(|_| Error::Unsupported)?;
        if text.len() > MAX_TEXT {
            return Err(Error::TooLarge);
        }
        String::from_utf16(&text).map_err(|_| Error::Unsupported)
    }
    pub(super) fn int(&self, name: &'static str) -> Result<i32> {
        let value = self.get(name)?;
        if !matches!(value.vt(), VT_I2 | VT_I4 | VT_INT | VT_UI2 | VT_UI4) {
            return Err(Error::Unsupported);
        }
        i32::try_from(&value).map_err(|_| Error::Unsupported)
    }
    pub(super) fn size(&self, name: &'static str) -> Result<usize> {
        self.int(name)?.try_into().map_err(|_| Error::Unsupported)
    }
    pub(super) fn number(&self, name: &'static str) -> Result<f64> {
        let value = self.get(name)?;
        if !matches!(
            value.vt(),
            VT_I2 | VT_I4 | VT_INT | VT_UI2 | VT_UI4 | VT_R4 | VT_R8
        ) {
            return Err(Error::Unsupported);
        }
        f64::try_from(&value).map_err(|_| Error::Unsupported)
    }
    pub(super) fn flag(&self, name: &'static str) -> Result<bool> {
        let value = self.get(name)?;
        match value.vt() {
            VT_BOOL => bool::try_from(&value).map_err(|_| Error::Unsupported),
            VT_I2 | VT_I4 | VT_INT => {
                match i32::try_from(&value).map_err(|_| Error::Unsupported)? {
                    0 => Ok(false),
                    -1 | 1 => Ok(true),
                    _ => Err(Error::Unsupported),
                }
            }
            _ => Err(Error::Unsupported),
        }
    }
    pub(super) fn count(&self, name: &'static str) -> Result<usize> {
        self.object(name)?.size("Count")
    }
    pub(super) fn setter(&self, app: App, text: &str) -> Result<Setter> {
        if !app.allows(text) {
            return Err(Error::Invalid);
        }
        let name = if app == App::Excel { "Value2" } else { "Text" };
        Ok(Setter {
            destination: self.clone(),
            id: self.member(name)?,
            value: VARIANT::from(text),
        })
    }
}
