//! Fondo de la barra de tareas de Windows 11.
//!
//! La barra es XAML dentro del Explorador: su fondo solo se puede cambiar
//! desde allí. Esta DLL entra con el mecanismo de diagnóstico de XAML (el del
//! «Árbol visual dinámico» de Visual Studio), espera a que aparezca el
//! rectángulo del fondo y le pone otro pincel. Kyse le dice cuál con un
//! `WM_COPYDATA`; si Kyse se cierra, la barra vuelve a ser la de Windows.
//!
//! Corre en un proceso ajeno: aquí nada puede entrar en pánico. Sin índices,
//! sin `unwrap`, y ante cualquier fallo la barra se queda como está.

#![allow(linker_messages)] // el enlazador prefiere un .def para las dos funciones

mod look;
mod xaml;

pub use look::{Look, Looks, Style, CLASS_NAME, COPYDATA_ID, TAP_CLSID};

use std::ffi::c_void;

use windows::core::{implement, IUnknown, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{BOOL, CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_POINTER, S_FALSE};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};

/// Lo que Windows pide al cargar la DLL: la fábrica de nuestro objeto.
///
/// # Safety
/// La llama COM con punteros válidos.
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

/// Se queda cargada: hay una ventana y un árbol que la usan.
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
