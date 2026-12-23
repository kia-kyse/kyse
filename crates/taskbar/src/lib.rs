//! Windows 11 taskbar background.
//!
//! The taskbar is XAML inside Explorer: its background can only be changed from
//! there. This DLL gets in through the XAML diagnostics mechanism (the one
//! behind Visual Studio's "Live Visual Tree"), waits for the background
//! rectangle to appear and gives it another brush. Kyse tells it which one with
//! a `WM_COPYDATA`; if Kyse closes, the taskbar goes back to the Windows one.
//!
//! It runs in someone else's process: nothing here may panic. No indexing, no
//! `unwrap`, and on any failure the taskbar stays as it is.

#![allow(linker_messages)] // the linker prefers a .def for the two functions

mod look;
mod xaml;

pub use look::{Look, Looks, Style, CLASS_NAME, COPYDATA_ID, TAP_CLSID};

use std::ffi::c_void;

use windows::core::{implement, IUnknown, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_POINTER, S_FALSE};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};

/// What Windows asks for when loading the DLL: the factory of our object.
///
/// # Safety
/// Called by COM with valid pointers.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(clsid: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if clsid.is_null() || iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    *out = std::ptr::null_mut();
    if *clsid != TAP_CLSID {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory.into();
    factory.query(iid, out)
}

/// It stays loaded: there is a window and a tree that use it.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Option<&IUnknown>, iid: *const GUID, out: *mut *mut c_void) -> windows::core::Result<()> {
        if iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let tap: windows::Win32::System::Ole::IObjectWithSite = xaml::Tap::default().into();
        unsafe { tap.query(iid, out).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}
