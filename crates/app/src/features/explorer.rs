//! What is selected in the File Explorer window (or on the desktop) in front.
//! Used by the preview and by "who's using this file".

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::{Interface, VARIANT};
use windows::Win32::Foundation::{E_FAIL, HWND};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::UI::Shell::{
    IFolderView2, IShellBrowser, IShellItem, IShellWindows, IWebBrowser2, ShellWindows, CSIDL_DESKTOP, SID_STopLevelBrowser,
    SIGDN_FILESYSPATH, SVGIO_ALLVIEW, SVSI_DESELECTOTHERS, SVSI_EDIT, SVSI_ENSUREVISIBLE, SVSI_FOCUSED, SVSI_SELECT, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowExW, GetClassNameW, GetForegroundWindow};

fn class(hwnd: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}


/// Paths of what is selected in the File Explorer window in front (empty if
/// there is none).
pub fn selection() -> Vec<PathBuf> {
    match unsafe { selection_inner() } {
        Ok(paths) => paths,
        Err(err) => {
            tracing::debug!("Explorer selection: {err}");
            Vec::new()
        }
    }
}

/// The File Explorer in front, if it is the one in front.
unsafe fn front_browser() -> windows::core::Result<Option<IShellBrowser>> {
    let fg = GetForegroundWindow();
    let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL)?;
    Ok(match class(fg).as_str() {
        "Progman" | "WorkerW" => Some(desktop_browser(&windows)?),
        "CabinetWClass" | "ExploreWClass" => Some(explorer_browser(&windows, fg)?),
        _ => None,
    })
}

unsafe fn selection_inner() -> windows::core::Result<Vec<PathBuf>> {
    let Some(browser) = front_browser()? else { return Ok(Vec::new()) };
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

/// Selects something just created in the File Explorer window in front and
/// starts changing its name, like "New folder" does. If that window shows
/// something else, nothing is done.
pub fn edit_name(path: &Path) {
    let start = Instant::now();
    // It takes a moment to notice what is new.
    while start.elapsed() < Duration::from_secs(3) {
        std::thread::sleep(Duration::from_millis(150));
        match unsafe { edit_name_inner(path) } {
            Ok(()) => return,
            Err(err) => tracing::debug!("change the name of {}: {err}", path.display()),
        }
    }
}

unsafe fn edit_name_inner(path: &Path) -> windows::core::Result<()> {
    let view: IFolderView2 = front_browser()?.ok_or(E_FAIL)?.QueryActiveShellView()?.cast()?;
    for i in 0..view.ItemCount(SVGIO_ALLVIEW)? {
        let item: IShellItem = view.GetItem(i)?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let found = name.to_string().is_ok_and(|n| Path::new(&n) == path);
        CoTaskMemFree(Some(name.0 as *const _));
        if found {
            return view.SelectItem(i, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_ENSUREVISIBLE.0 | SVSI_FOCUSED.0 | SVSI_EDIT.0) as u32);
        }
    }
    Err(E_FAIL.into())
}

unsafe fn desktop_browser(windows: &IShellWindows) -> windows::core::Result<IShellBrowser> {
    let location = VARIANT::from(CSIDL_DESKTOP as i32);
    let root = VARIANT::default();
    let mut hwnd = 0i32;
    let disp = windows.FindWindowSW(&location, &root, SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH)?;
    let provider: IServiceProvider = disp.cast()?;
    provider.QueryService(&SID_STopLevelBrowser)
}

/// The active tab of the File Explorer window `fg` (Windows 11 has tabs:
/// several share the same window).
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
