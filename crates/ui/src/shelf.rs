//! File shelf: files are dropped on the island (OLE `IDropTarget`) and taken
//! out by dragging them to any folder or app (`SHDoDragDrop`). Only the paths
//! are kept: the files are neither copied nor moved.

use std::cell::Cell;
use std::os::windows::ffi::OsStrExt;
use std::path::PathBuf;

use windows::core::{implement, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, POINTL};
use windows::Win32::System::Com::{IDataObject, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP,
    DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE, DROPEFFECT_NONE,
};
use windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS;
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{DragQueryFileW, ILCreateFromPathW, ILFree, SHCreateDataObject, SHDoDragDrop, HDROP};

/// What happens over the island while something is dragged on top.
pub enum DropEvent {
    Hover(bool),
    /// The drag moves over it (for whoever wants to follow it).
    Over,
    Drop(Vec<PathBuf>),
}

#[implement(IDropTarget)]
struct DropTarget {
    accept: Cell<bool>,
    on_event: Box<dyn Fn(DropEvent)>,
}

fn file_format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Option<&IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let accept = data.is_some_and(|d| unsafe { d.QueryGetData(&file_format()) }.is_ok());
        self.accept.set(accept);
        if accept {
            (self.on_event)(DropEvent::Hover(true));
        }
        unsafe { *effect = if accept { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        if self.accept.get() {
            (self.on_event)(DropEvent::Over);
        }
        // Never "move": the source would delete the file.
        unsafe { *effect = if self.accept.get() { DROPEFFECT_COPY } else { DROPEFFECT_NONE } };
        Ok(())
    }

    fn DragLeave(&self) -> Result<()> {
        if self.accept.get() {
            (self.on_event)(DropEvent::Hover(false));
        }
        Ok(())
    }

    fn Drop(&self, data: Option<&IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let paths = data.map(|d| unsafe { dropped_files(d) }).unwrap_or_default();
        (self.on_event)(DropEvent::Hover(false));
        unsafe { *effect = if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY } };
        if !paths.is_empty() {
            (self.on_event)(DropEvent::Drop(paths));
        }
        Ok(())
    }
}

unsafe fn dropped_files(data: &IDataObject) -> Vec<PathBuf> {
    let Ok(mut medium) = data.GetData(&file_format()) else { return Vec::new() };
    let drop = HDROP(medium.u.hGlobal.0);
    let count = DragQueryFileW(drop, u32::MAX, None);
    let mut paths = Vec::with_capacity(count as usize);
    for i in 0..count {
        let len = DragQueryFileW(drop, i, None) as usize;
        let mut buf = vec![0u16; len + 1];
        DragQueryFileW(drop, i, Some(&mut buf));
        paths.push(PathBuf::from(String::from_utf16_lossy(&buf[..len])));
    }
    ReleaseStgMedium(&mut medium);
    paths
}

/// Registers the island as a drop target. It must be called on the UI thread.
pub fn register(hwnd: HWND, on_event: impl Fn(DropEvent) + 'static) -> Result<()> {
    unsafe {
        // It can fail if the thread already had COM in MTA mode: then there is no
        // shelf.
        OleInitialize(None)?;
        let target: IDropTarget = DropTarget { accept: Cell::new(false), on_event: Box::new(on_event) }.into();
        RegisterDragDrop(hwnd, &target)
    }
}

pub fn unregister(hwnd: HWND) {
    unsafe {
        let _ = RevokeDragDrop(hwnd);
    }
}

/// Drags these files out of the island. It blocks until they are dropped.
/// Returns `true` if they were dropped somewhere.
pub fn drag_out(hwnd: HWND, paths: &[PathBuf]) -> bool {
    unsafe {
        let pidls: Vec<*mut ITEMIDLIST> = paths
            .iter()
            .filter_map(|p| {
                let wide: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
                let pidl = ILCreateFromPathW(PCWSTR(wide.as_ptr()));
                (!pidl.is_null()).then_some(pidl)
            })
            .collect();
        if pidls.is_empty() {
            return false;
        }
        let items: Vec<*const ITEMIDLIST> = pidls.iter().map(|p| *p as *const _).collect();
        let result = SHCreateDataObject::<_, IDataObject>(None, Some(&items), None).and_then(|data| {
            SHDoDragDrop(hwnd, &data, None, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK)
        });
        for pidl in pidls {
            ILFree(Some(pidl));
        }
        match result {
            Ok(effect) => effect != DROPEFFECT_NONE,
            Err(err) => {
                tracing::debug!("arrastre cancelado: {err}");
                false
            }
        }
    }
}
