//! Lo seleccionado en el Explorador de archivos (o en el escritorio) que está
//! delante. Lo usan la vista previa y "quién usa este archivo".

use std::path::PathBuf;

use windows::core::{Interface, VARIANT};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    IFolderView2, IShellBrowser, IShellWindows, IWebBrowser2, ShellWindows, CSIDL_DESKTOP, SID_STopLevelBrowser,
    SIGDN_FILESYSPATH, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClassNameW, GetForegroundWindow};

fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}


/// Rutas de lo seleccionado en el Explorador de delante (vacío si no hay).
pub fn selection() -> Vec<PathBuf> {
    match unsafe { selection_inner() } {
        Ok(paths) => paths,
        Err(err) => {
            tracing::debug!("selección del Explorador: {err}");
            Vec::new()
        }
    }
}

unsafe fn selection_inner() -> windows::core::Result<Vec<PathBuf>> {
    let fg = GetForegroundWindow();
    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
    let browser = match class(fg).as_str() {
        "Progman" | "WorkerW" => desktop_browser(&windows)?,
        "CabinetWClass" | "ExploreWClass" => explorer_browser(&windows, fg)?,
        _ => return Ok(Vec::new()),
    };
    let view: IFolderView2 = browser.QueryActiveShellView()?.cast()?;
    let items = view.GetSelection(false)?;
    let mut paths = Vec::new();
    for i in 0..items.GetCount()? {
        let item = items.GetItemAt(i)?;
        if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
            if let Ok(path) = name.to_string() {
                paths.push(PathBuf::from(path));
            }
            CoTaskMemFree(Some(name.0 as *const _));
        }
    }
    Ok(paths)
}

unsafe fn desktop_browser(windows: &IShellWindows) -> windows::core::Result<IShellBrowser> {
    let location = VARIANT::from(CSIDL_DESKTOP as i32);
    let root = VARIANT::default();
    let mut hwnd = 0i32;
    let disp = windows.FindWindowSW(&location, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
    let provider: IServiceProvider = disp.cast()?;
    provider.QueryService(&SID_STopLevelBrowser)
}

/// La pestaña activa de la ventana del Explorador `fg` (Windows 11 tiene
/// pestañas: varias comparten la misma ventana).
unsafe fn explorer_browser(windows: &IShellWindows, fg: HWND) -> windows::core::Result<IShellBrowser> {
    let active_tab = FindWindowExW(fg, None, windows::core::w!("ShellTabWindowClass"), None).unwrap_or_default();
    let mut fallback = None;
    for i in 0..windows.Count()? {
        let Ok(disp) = windows.Item(&VARIANT::from(i)) else { continue };
        let Ok(web) = disp.cast::<IWebBrowser2>() else { continue };
        if web.HWND().map(|h| h.0) != Ok(fg.0 as isize) {
            continue;
        }
        let Ok(provider) = web.cast::<IServiceProvider>() else { continue };
        let Ok(browser) = provider.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
        if active_tab.is_invalid() || browser.GetWindow().is_ok_and(|tab| tab == active_tab) {
            return Ok(browser);
        }
        fallback.get_or_insert(browser);
    }
    fallback.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
}
