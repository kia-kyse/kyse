//! Explorer's XAML tree: finding the background of each taskbar and painting
//! it.
#![allow(non_snake_case)] // the names in xamlOM.h

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use windows::core::{implement, interface, w, IInspectable, IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, E_FAIL, E_POINTER, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, S_OK, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::{GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT};
use windows::Win32::System::Ole::{IObjectWithSite, IObjectWithSite_Impl};
use windows::Win32::System::Threading::{
    OpenProcess, RegisterWaitForSingleObject, UnregisterWait, INFINITE, PROCESS_SYNCHRONIZE, WT_EXECUTEONLYONCE,
};
use windows::Win32::System::WinRT::RoGetActivationFactory;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetAncestor, PostMessageW, RegisterClassExW, GA_ROOT, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_COPYDATA,
    WNDCLASSEXW,
};

use crate::look::{Look, Looks, CLASS_NAME, COPYDATA_ID};

// ---- Interfaces from xamlOM.h and Windows.UI.Xaml ----
// `windows` 0.58 doesn't have them. Only the beginning of each table is
// declared: what is used and what comes before it.

type InstanceHandle = u64;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ParentChildRelation {
    parent: InstanceHandle,
    child: InstanceHandle,
    index: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct SourceInfo {
    file: *const u16,
    line: u32,
    column: u32,
    position: u32,
    hash: *const u16,
}

/// The texts belong to the caller: they are only read.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct VisualElement {
    handle: InstanceHandle,
    source: SourceInfo,
    kind: *const u16,
    name: *const u16,
    children: u32,
}

const MUTATION_ADD: i32 = 0;

#[interface("AA7A8931-80E4-4FEC-8F3B-553F87B4966E")]
unsafe trait IVisualTreeServiceCallback: IUnknown {
    fn OnVisualTreeChange(&self, relation: ParentChildRelation, element: VisualElement, mutation: i32) -> HRESULT;
}

#[interface("BAD9EB88-AE77-4397-B948-5FA2DB0A19EA")]
unsafe trait IVisualTreeServiceCallback2: IVisualTreeServiceCallback {
    fn OnElementStateChanged(&self, element: InstanceHandle, state: i32, context: PCWSTR) -> HRESULT;
}

#[interface("A593B11A-D17F-48BB-8F66-83910731C8A5")]
unsafe trait IVisualTreeService: IUnknown {
    fn AdviseVisualTreeChange(&self, callback: *mut c_void) -> HRESULT;
}

#[interface("18C9E2B6-3F43-4116-9F2B-FF935D7770D2")]
unsafe trait IXamlDiagnostics: IUnknown {
    fn GetDispatcher(&self, out: *mut *mut c_void) -> HRESULT;
    fn GetUiLayer(&self, out: *mut *mut c_void) -> HRESULT;
    fn GetApplication(&self, out: *mut *mut c_void) -> HRESULT;
    fn GetIInspectableFromHandle(&self, handle: InstanceHandle, out: *mut *mut c_void) -> HRESULT;
}

#[interface("786f2b75-9aa0-454d-ae06-a2466e37c832")]
unsafe trait IShape: IUnknown {
    fn GetIids(&self, count: *mut u32, out: *mut *mut GUID) -> HRESULT;
    fn GetRuntimeClassName(&self, out: *mut *mut c_void) -> HRESULT;
    fn GetTrustLevel(&self, out: *mut i32) -> HRESULT;
    fn get_Fill(&self, out: *mut *mut c_void) -> HRESULT;
    fn put_Fill(&self, brush: *mut c_void) -> HRESULT;
}

#[interface("9891c6bd-534f-4955-b85a-8a8dc0dca602")]
unsafe trait IXamlReaderStatics: IUnknown {
    fn GetIids(&self, count: *mut u32, out: *mut *mut GUID) -> HRESULT;
    fn GetRuntimeClassName(&self, out: *mut *mut c_void) -> HRESULT;
    fn GetTrustLevel(&self, out: *mut i32) -> HRESULT;
    fn Load(&self, xaml: *mut c_void, out: *mut *mut c_void) -> HRESULT;
}

/// From windows.ui.xaml.hosting.desktopwindowxamlsource.h.
#[interface("3cbcf1bf-2f76-4e9c-96ab-e84b37972554")]
unsafe trait IDesktopWindowXamlSourceNative: IUnknown {
    fn AttachToWindow(&self, parent: HWND) -> HRESULT;
    fn get_WindowHandle(&self, out: *mut HWND) -> HRESULT;
}

/// `Windows.UI.Xaml.Media.IBrush`: `put_Fill` expects exactly this interface.
const IID_BRUSH: GUID = GUID::from_u128(0x8806a321_1e06_422c_a1cc_01696559e021);

// ---- The object Windows creates inside Explorer ----

#[implement(IObjectWithSite, IVisualTreeServiceCallback, IVisualTreeServiceCallback2)]
#[derive(Default)]
pub struct Tap {
    site: Mutex<Option<IUnknown>>,
    diagnostics: OnceLock<IXamlDiagnostics>,
    /// The taskbar backgrounds and their direct children: the rectangle hangs from
    /// them.
    backgrounds: Mutex<HashSet<InstanceHandle>>,
    /// The elements at the top of the tree and which window they hang from: that is
    /// how we know which display each taskbar belongs to.
    sources: Mutex<HashMap<InstanceHandle, (InstanceHandle, u8)>>,
}

/// How deep it notes elements: the background is near the root, and the icons
/// (which are almost everything) far below.
const MAX_DEPTH: u8 = 8;

/// To pass interfaces to another thread. The diagnostics ones are valid from
/// any: that is how Visual Studio uses them.
struct AnyThread<T>(T);
unsafe impl<T> Send for AnyThread<T> {}

impl IObjectWithSite_Impl for Tap_Impl {
    fn SetSite(&self, site: Option<&IUnknown>) -> windows::core::Result<()> {
        if let Ok(mut current) = self.site.lock() {
            *current = site.cloned();
        }
        let Some(site) = site else { return Ok(()) };
        let _ = self.diagnostics.set(site.cast()?);
        let service: IVisualTreeService = site.cast()?;
        let callback: IVisualTreeServiceCallback = unsafe { self.cast_callback() }?;
        // Subscribing from this thread (the interface one) can leave it hung waiting
        // for itself: it is done from another.
        let job = AnyThread((service, callback));
        let _ = std::thread::Builder::new().name("kyse".into()).spawn(move || {
            let job = job;
            let AnyThread((service, callback)) = &job;
            unsafe {
                let _ = service.AdviseVisualTreeChange(callback.as_raw());
            }
        });
        Ok(())
    }

    fn GetSite(&self, iid: *const GUID, out: *mut *mut c_void) -> windows::core::Result<()> {
        if iid.is_null() || out.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe { *out = std::ptr::null_mut() };
        let site = self.site.lock().ok().and_then(|s| s.clone()).ok_or(E_FAIL)?;
        unsafe { site.query(iid, out).ok() }
    }
}

impl Tap_Impl {
    unsafe fn cast_callback(&self) -> windows::core::Result<IVisualTreeServiceCallback> {
        use windows::core::ComObjectInterface;
        let this: windows::core::InterfaceRef<IVisualTreeServiceCallback> = self.as_interface_ref();
        this.cast()
    }
}

impl IVisualTreeServiceCallback_Impl for Tap_Impl {
    unsafe fn OnVisualTreeChange(&self, relation: ParentChildRelation, element: VisualElement, mutation: i32) -> HRESULT {
        if mutation != MUTATION_ADD {
            if let Ok(mut known) = self.backgrounds.lock() {
                known.remove(&element.handle);
            }
            if let Ok(mut sources) = self.sources.lock() {
                sources.remove(&element.handle);
            }
            forget(element.handle);
            return S_OK;
        }
        #[cfg(feature = "dump")]
        dump(&relation, &element);
        if let Ok(mut sources) = self.sources.lock() {
            if same(element.kind, "Windows.UI.Xaml.Hosting.DesktopWindowXamlSource") {
                sources.insert(element.handle, (element.handle, 0));
            } else if let Some((source, depth)) = sources.get(&relation.parent).copied().filter(|(_, d)| *d < MAX_DEPTH) {
                sources.insert(element.handle, (source, depth + 1));
            }
        }
        // This runs for each element that appears in the taskbar: the first thing is to
        // discard without allocating memory.
        if same(element.kind, "Taskbar.TaskbarBackground") {
            // The other one belongs to the thumbnails on hover: that one stays.
            if same(element.name, "BackgroundControl") {
                if let Ok(mut known) = self.backgrounds.lock() {
                    known.insert(element.handle);
                }
            }
            return S_OK;
        }
        let inside = self.backgrounds.lock().is_ok_and(|known| known.contains(&relation.parent));
        if !inside {
            return S_OK;
        }
        let line = same(element.name, "BackgroundStroke");
        if line || same(element.name, "BackgroundFill") {
            if let Some(shape) = self.shape(element.handle) {
                found(element.handle, shape, line, self.source(element.handle));
            }
        } else if let Ok(mut known) = self.backgrounds.lock() {
            // The grid between the background and its rectangles.
            known.insert(element.handle);
        }
        S_OK
    }
}

impl IVisualTreeServiceCallback2_Impl for Tap_Impl {
    unsafe fn OnElementStateChanged(&self, _element: InstanceHandle, _state: i32, _context: PCWSTR) -> HRESULT {
        S_OK
    }
}

impl Tap {
    unsafe fn shape(&self, handle: InstanceHandle) -> Option<IShape> {
        self.object(handle)?.cast().ok()
    }

    /// The XAML island an element hangs from: it knows its window.
    unsafe fn source(&self, handle: InstanceHandle) -> Option<IDesktopWindowXamlSourceNative> {
        let (source, _) = self.sources.lock().ok()?.get(&handle).copied()?;
        self.object(source)?.cast().ok()
    }

    unsafe fn object(&self, handle: InstanceHandle) -> Option<IInspectable> {
        let mut out = std::ptr::null_mut();
        self.diagnostics.get()?.GetIInspectableFromHandle(handle, &mut out).ok().ok()?;
        if out.is_null() {
            return None;
        }
        Some(IInspectable::from_raw(out))
    }
}

/// Compares a XAML text with one of ours (ASCII).
unsafe fn same(text: *const u16, expected: &str) -> bool {
    if text.is_null() {
        return false;
    }
    let mut p = text;
    for c in expected.bytes() {
        if *p != c as u16 {
            return false; // also stops at the final zero
        }
        p = p.add(1);
    }
    *p == 0
}

#[cfg(feature = "dump")]
unsafe fn dump(relation: &ParentChildRelation, element: &VisualElement) {
    use std::io::Write;
    let text = |p: *const u16| if p.is_null() { String::new() } else { PCWSTR(p).to_string().unwrap_or_default() };
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("kyse-arbol.txt")) {
        let _ = writeln!(f, "{:x} < {:x} {} [{}]", element.handle, relation.parent, text(element.kind), text(element.name));
    }
}

// ---- The taskbars of this thread ----

struct Part {
    handle: InstanceHandle,
    shape: IShape,
    /// The Windows brush, to give it back.
    original: Option<IUnknown>,
    line: bool,
    painted: bool,
    source: Option<IDesktopWindowXamlSourceNative>,
    /// The window of its taskbar; 0 while it isn't known.
    bar: u64,
}

impl Part {
    /// The island attaches to its window after being created: it is looked at when
    /// painting.
    unsafe fn bar(&mut self) -> u64 {
        if self.bar == 0 {
            let mut hwnd = HWND::default();
            let known = self.source.as_ref().is_some_and(|s| s.get_WindowHandle(&mut hwnd).is_ok());
            if known && !hwnd.is_invalid() {
                self.bar = GetAncestor(hwnd, GA_ROOT).0 as u64;
            }
        }
        self.bar
    }
}

#[derive(Default)]
struct Bars {
    parts: Vec<Part>,
    looks: Looks,
    window: Option<HWND>,
    /// Waits for Kyse to end: the process and the registered wait.
    owner: Option<(u32, HANDLE, HANDLE)>,
}

thread_local! {
    static BARS: RefCell<Bars> = RefCell::new(Bars::default());
}

/// Works with the taskbars of this thread. If they are already in use (one call
/// inside another), it does nothing: better that than bringing Explorer down.
fn with_bars(f: impl FnOnce(&mut Bars)) {
    let _ = BARS.try_with(|bars| {
        if let Ok(mut bars) = bars.try_borrow_mut() {
            f(&mut bars);
        }
    });
}

unsafe fn found(handle: InstanceHandle, shape: IShape, line: bool, source: Option<IDesktopWindowXamlSourceNative>) {
    with_bars(|bars| {
        if bars.parts.iter().any(|p| p.handle == handle) {
            return;
        }
        let mut out = std::ptr::null_mut();
        let original = match shape.get_Fill(&mut out).is_ok() && !out.is_null() {
            true => Some(IUnknown::from_raw(out)),
            false => None,
        };
        bars.parts.push(Part { handle, shape, original, line, painted: false, source, bar: 0 });
        if bars.window.is_none() {
            bars.window = create_window();
        }
        bars.paint();
    });
}

fn forget(handle: InstanceHandle) {
    with_bars(|bars| bars.parts.retain(|p| p.handle != handle));
}

impl Bars {
    unsafe fn paint(&mut self) {
        for part in &mut self.parts {
            let look = self.looks.of(part.bar());
            let look = match part.line {
                // The line is removed or left; it never has color.
                true if look.hide_line && look.style != crate::Style::Normal => Look { style: crate::Style::Clear, ..look },
                true => Look::default(),
                false => look,
            };
            let brush = look.brush().and_then(|xaml| load_brush(&xaml));
            match brush {
                Some(brush) => {
                    let _ = part.shape.put_Fill(brush.as_raw());
                    part.painted = true;
                }
                None if part.painted => {
                    let _ = part.shape.put_Fill(part.original.as_ref().map_or(std::ptr::null_mut(), |b| b.as_raw()));
                    part.painted = false;
                }
                None => {}
            }
        }
    }

    /// Watches Kyse's process to undo everything if it ends.
    unsafe fn watch_owner(&mut self, pid: u32) {
        if self.owner.is_some_and(|(p, ..)| p == pid) {
            return;
        }
        self.drop_owner();
        let Some(window) = self.window else { return };
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        let mut wait = HANDLE::default();
        let context = window.0 as *const c_void;
        if RegisterWaitForSingleObject(&mut wait, process, Some(owner_gone), Some(context), INFINITE, WT_EXECUTEONLYONCE).is_ok() {
            self.owner = Some((pid, process, wait));
        } else {
            let _ = CloseHandle(process);
        }
    }

    unsafe fn drop_owner(&mut self) {
        if let Some((_, process, wait)) = self.owner.take() {
            let _ = UnregisterWait(wait);
            let _ = CloseHandle(process);
        }
    }
}

const WM_OWNER_GONE: u32 = WM_APP + 1;

unsafe extern "system" fn owner_gone(context: *mut c_void, _timed_out: windows::Win32::Foundation::BOOLEAN) {
    let _ = PostMessageW(HWND(context), WM_OWNER_GONE, WPARAM(0), LPARAM(0));
}

unsafe fn load_brush(xaml: &str) -> Option<IUnknown> {
    let reader: IXamlReaderStatics = RoGetActivationFactory(&HSTRING::from("Windows.UI.Xaml.Markup.XamlReader")).ok()?;
    let text = HSTRING::from(xaml);
    let mut out = std::ptr::null_mut();
    // An HSTRING is a pointer: the function gets it borrowed.
    reader.Load(std::mem::transmute_copy(&text), &mut out).ok().ok()?;
    if out.is_null() {
        return None;
    }
    let object = IUnknown::from_raw(out);
    let mut brush = std::ptr::null_mut();
    object.query(&IID_BRUSH, &mut brush).ok().ok()?;
    if brush.is_null() {
        return None;
    }
    Some(IUnknown::from_raw(brush))
}

unsafe fn create_window() -> Option<HWND> {
    let mut module = Default::default();
    GetModuleHandleExW(
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
        PCWSTR(wndproc as *const () as *const u16),
        &mut module,
    )
    .ok()?;
    let class = HSTRING::from(CLASS_NAME);
    // It fails if it is already registered (another thread with a taskbar): it
    // doesn't matter.
    RegisterClassExW(&WNDCLASSEXW {
        cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(wndproc),
        hInstance: HINSTANCE(module.0),
        lpszClassName: PCWSTR(class.as_ptr()),
        ..Default::default()
    });
    CreateWindowExW(WINDOW_EX_STYLE(0), &class, w!(""), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, HINSTANCE(module.0), None).ok()
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_COPYDATA => {
            let data = lparam.0 as *const COPYDATASTRUCT;
            if data.is_null() || (*data).dwData != COPYDATA_ID || (*data).lpData.is_null() || (*data).cbData > 4096 {
                return LRESULT(0);
            }
            let bytes = std::slice::from_raw_parts((*data).lpData as *const u8, (*data).cbData as usize);
            let Some(looks) = Looks::from_bytes(bytes) else { return LRESULT(0) };
            with_bars(|bars| {
                bars.watch_owner(looks.all.owner);
                bars.looks = looks;
                bars.paint();
            });
            LRESULT(1)
        }
        WM_OWNER_GONE => {
            with_bars(|bars| {
                bars.drop_owner();
                bars.looks = Looks::default();
                bars.paint();
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
