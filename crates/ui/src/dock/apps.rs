//! The Dock's apps in Windows: which windows are open and which app they belong
//! to, opening, bringing to the front, minimizing and closing.
//!
//! An app is recognized by its AUMID (the identifier the taskbar uses for
//! grouping; Store apps and many others, such as Chrome, have it) or, if it has
//! none, by the path of its .exe.

use std::collections::HashMap;
use std::path::Path;

use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, MAX_PATH, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow, PROPERTYKEY};
use windows::Win32::UI::Shell::{IShellLinkW, ShellExecuteW, ShellLink, SLGP_RAWPATH};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetForegroundWindow, ShowWindow,
    SwitchToThisWindow, GWL_EXSTYLE, GW_OWNER, SW_MINIMIZE, SW_RESTORE, SW_SHOWNORMAL, WM_CLOSE, WS_EX_APPWINDOW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

/// `PKEY_AppUserModel_ID`.
const AUMID: PROPERTYKEY =
    PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };

/// Prefix for opening an app by its AUMID.
pub const APPS_FOLDER: &str = "shell:AppsFolder\\";

/// Who an app is: its AUMID, its .exe, or both (in lower case).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct AppId {
    pub aumid: Option<String>,
    pub exe: Option<String>,
}

impl AppId {
    /// Is it the same app? If both have an AUMID, the AUMID decides; if not, the
    /// .exe.
    pub fn matches(&self, other: &AppId) -> bool {
        if let (Some(a), Some(b)) = (&self.aumid, &other.aumid) {
            return a == b;
        }
        matches!((&self.exe, &other.exe), (Some(a), Some(b)) if a == b)
    }

    pub fn is_empty(&self) -> bool {
        self.aumid.is_none() && self.exe.is_none()
    }

    /// Stable key for open apps that aren't pinned.
    pub fn key(&self) -> String {
        match (&self.aumid, &self.exe) {
            (Some(a), _) => format!("aumid:{a}"),
            (None, Some(e)) => format!("exe:{e}"),
            _ => String::new(),
        }
    }
}

/// An app with open windows.
#[derive(Debug, Clone)]
pub struct Running {
    pub id: AppId,
    /// Its windows, from top to bottom.
    pub windows: Vec<isize>,
    /// To open another window and get the icon: the AUMID as is, or the .exe.
    pub aumid: Option<String>,
    pub exe: Option<String>,
}

impl Running {
    /// How another one is opened (or its icon and name are requested).
    pub fn launch_path(&self) -> Option<String> {
        match (&self.aumid, &self.exe) {
            (Some(a), _) => Some(format!("{APPS_FOLDER}{a}")),
            (None, Some(e)) => Some(e.clone()),
            _ => None,
        }
    }

    /// Its .exe, for the ones with an identifier but no shortcut (portable ones):
    /// Windows can't open them by it. For Store apps, the process may be the frame
    /// they all share.
    pub fn fallback(&self) -> Option<String> {
        self.aumid.as_ref()?;
        self.exe.clone().filter(|e| !e.to_lowercase().ends_with("applicationframehost.exe"))
    }
}

/// Remembers which app each window belongs to (opening the process costs
/// something).
#[derive(Default)]
pub struct Cache {
    windows: HashMap<isize, (AppId, Option<String>, Option<String>)>,
}

/// The apps with windows that would show in the taskbar, grouped and in the
/// order of their most recent window.
pub fn scan(cache: &mut Cache) -> Vec<Running> {
    let mut hwnds: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut hwnds as *mut Vec<isize> as isize));
    }
    let own = unsafe { GetCurrentProcessId() };
    let mut apps: Vec<Running> = Vec::new();
    let mut seen = Vec::with_capacity(hwnds.len());
    for hwnd in hwnds {
        let h = HWND(hwnd as _);
        if !is_app_window(h, own) {
            continue;
        }
        seen.push(hwnd);
        let (id, aumid, exe) = cache.windows.entry(hwnd).or_insert_with(|| identify(h)).clone();
        if id.is_empty() {
            continue;
        }
        match apps.iter_mut().find(|a| a.id.matches(&id)) {
            Some(app) => app.windows.push(hwnd),
            None => apps.push(Running { id, windows: vec![hwnd], aumid, exe }),
        }
    }
    // Out with what belongs to windows that are gone.
    cache.windows.retain(|h, _| seen.contains(h));
    apps
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<isize>);
    list.push(hwnd.0 as isize);
    BOOL(1)
}

/// The same rules as the taskbar: visible, without an owner, not a tool window
/// and not hidden (virtual desktops, suspended apps).
fn is_app_window(hwnd: HWND, own_pid: u32) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return false;
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        let app_window = ex & WS_EX_APPWINDOW.0 != 0;
        if !app_window && (ex & WS_EX_TOOLWINDOW.0 != 0 || ex & WS_EX_NOACTIVATE.0 != 0) {
            return false;
        }
        let mut cloaked = 0u32;
        let _ = DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4);
        if cloaked != 0 || GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return false;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        pid != own_pid
    }
}

/// Which app a window belongs to: (identity, AUMID as is, path of the .exe).
pub(crate) fn identify(hwnd: HWND) -> (AppId, Option<String>, Option<String>) {
    let aumid = unsafe { SHGetPropertyStoreForWindow::<_, IPropertyStore>(hwnd) }.ok().and_then(|store| read_aumid(&store));
    let exe = process_path(hwnd);
    let id = AppId { aumid: aumid.as_ref().map(|a| a.to_lowercase()), exe: exe.as_ref().map(|e| e.to_lowercase()) };
    (id, aumid, exe)
}

fn read_aumid(store: &IPropertyStore) -> Option<String> {
    unsafe {
        let value = store.GetValue(&AUMID).ok()?;
        let text = PropVariantToStringAlloc(&value).ok()?;
        let out = text.to_string().unwrap_or_default();
        CoTaskMemFree(Some(text.0 as *const _));
        (!out.trim().is_empty()).then_some(out)
    }
}

pub(crate) fn process_path(hwnd: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    program_path(pid)
}

/// The path of a process's .exe.
pub(crate) fn program_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; MAX_PATH as usize * 2];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Who is pinned at `path`: a shortcut (its target and its AUMID), a Store app
/// or an .exe. A folder or a document isn't an app. Call from a thread with
/// COM.
pub fn identify_path(path: &str) -> AppId {
    if let Some(aumid) = path.strip_prefix(APPS_FOLDER) {
        return AppId { aumid: Some(aumid.to_lowercase()), exe: None };
    }
    let lower = path.to_lowercase();
    if lower.ends_with(".exe") {
        return AppId { aumid: None, exe: Some(lower) };
    }
    if lower.ends_with(".lnk") {
        return resolve_link(path).unwrap_or_default();
    }
    AppId::default()
}

fn resolve_link(path: &str) -> Option<AppId> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(path), STGM_READ).ok()?;
        let mut buf = [0u16; MAX_PATH as usize * 2];
        let _ = link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32);
        let end = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let target = String::from_utf16_lossy(&buf[..end]);
        let target = expand_env(&target);
        let aumid = link.cast::<IPropertyStore>().ok().and_then(|s| read_aumid(&s));
        let exe = target.to_lowercase().ends_with(".exe").then(|| target.to_lowercase());
        Some(AppId { aumid: aumid.map(|a| a.to_lowercase()), exe })
    }
}

/// `%ProgramFiles%\...` → the real path.
fn expand_env(path: &str) -> String {
    let mut out = String::new();
    let mut rest = path;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('%') {
            Some(end) => {
                let name = &after[..end];
                match std::env::var(name) {
                    Ok(v) => out.push_str(&v),
                    Err(_) => {
                        out.push('%');
                        out.push_str(name);
                        out.push('%');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Nice name of an .exe ("Google Chrome"), from its version information.
pub fn exe_description(path: &str) -> Option<String> {
    unsafe {
        let wide = HSTRING::from(path);
        let size = GetFileVersionInfoSizeW(&wide, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&wide, 0, size, data.as_mut_ptr().cast()).ok()?;
        let mut ptr = std::ptr::null_mut();
        let mut len = 0u32;
        let lang = if VerQueryValueW(data.as_ptr().cast(), w!("\\VarFileInfo\\Translation"), &mut ptr, &mut len).as_bool() && len >= 4 {
            let pair = std::slice::from_raw_parts(ptr as *const u16, 2);
            format!("{:04x}{:04x}", pair[0], pair[1])
        } else {
            "040904b0".to_string()
        };
        let key = HSTRING::from(format!("\\StringFileInfo\\{lang}\\FileDescription"));
        if !VerQueryValueW(data.as_ptr().cast(), &key, &mut ptr, &mut len).as_bool() || len == 0 {
            return None;
        }
        let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr as *const u16, len as usize));
        let text = text.trim_end_matches('\0').trim().to_string();
        (!text.is_empty()).then_some(text)
    }
}

/// Name of something pinned from its path: the file's, without extension.
pub fn file_name(path: &str) -> String {
    if let Some(aumid) = path.strip_prefix(APPS_FOLDER) {
        return aumid.split('!').next().unwrap_or(aumid).split('_').next().unwrap_or(aumid).to_string();
    }
    let p = Path::new(path);
    p.file_stem().or_else(|| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// Opens something (app, shortcut, folder, file or `shell:AppsFolder\…`), with
/// these files as arguments if there are any.
pub fn open(path: &str, files: &[std::path::PathBuf]) -> bool {
    let params: String = files.iter().map(|f| format!("\"{}\" ", f.display())).collect();
    let params = HSTRING::from(params.trim_end());
    unsafe {
        let result = ShellExecuteW(
            None,
            w!("open"),
            &HSTRING::from(path),
            if params.is_empty() { PCWSTR::null() } else { PCWSTR(params.as_ptr()) },
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        // ShellExecute returns > 32 if it went well.
        let ok = result.0 as isize > 32;
        if !ok {
            tracing::warn!("Dock: couldn't open {path}");
        }
        ok
    }
}

/// The Recycle Bin, as Explorer calls it.
pub const BIN: &str = "shell:RecycleBinFolder";

pub fn bin_is_empty() -> bool {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(None, &mut info) }.is_ok() && info.i64NumItems == 0
}

/// Sends these files to the Recycle Bin, on another thread: Windows asks if some
/// of them would be deleted for good.
pub fn recycle(files: Vec<std::path::PathBuf>) {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
    std::thread::spawn(move || {
        // Each path ends in a zero, and the list in another one.
        let from: Vec<u16> = files.iter().flat_map(|f| f.as_os_str().encode_wide().chain(Some(0))).chain(Some(0)).collect();
        let mut op = SHFILEOPSTRUCTW {
            wFunc: FO_DELETE,
            pFrom: PCWSTR(from.as_ptr()),
            fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING).0 as u16,
            ..Default::default()
        };
        let code = unsafe { SHFileOperationW(&mut op) };
        if code != 0 {
            tracing::warn!("Dock: couldn't send to the Recycle Bin ({code})");
        }
    });
}

/// What a click on an open app does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Click {
    Minimize(isize),
    /// Bring it to the front; `true` if it is minimized.
    Bring(isize, bool),
}

/// Click on an open app: if it is in front, it is minimized; if it has several
/// windows and one is already in front, go to the next; if not, bring it.
pub fn click(windows: &[isize]) -> Option<Click> {
    let (first, last) = (*windows.first()?, *windows.last()?);
    let fg = unsafe { GetForegroundWindow() }.0 as isize;
    let target = match windows.contains(&fg) {
        true if windows.len() == 1 => return Some(Click::Minimize(fg)),
        // Several: the next one (the last one used ends up at the bottom).
        true => last,
        false => first,
    };
    Some(Click::Bring(target, unsafe { IsIconic(HWND(target as _)) }.as_bool()))
}

pub fn minimize(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_MINIMIZE);
    }
}

/// Brings a window to the front (restoring it if it is minimized).
pub fn bring(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        // We just received the click, so Windows allows changing the foreground; if it
        // still refuses, SwitchToThisWindow manages.
        if !SetForegroundWindow(hwnd).as_bool() {
            SwitchToThisWindow(hwnd, true);
        }
    }
}

/// Asks the windows to close (like the X: the app may ask).
pub fn close(windows: &[isize]) {
    for w in windows {
        unsafe {
            let _ = PostMessageW(HWND(*w as _), WM_CLOSE, None, None);
        }
    }
}

/// Rectangle of the active window if it belongs to an app (for "when a window
/// covers it"); the desktop and Kyse's windows don't count.
pub fn foreground_rect() -> Option<RECT> {
    unsafe {
        let fg = GetForegroundWindow();
        if fg.is_invalid() || IsIconic(fg).as_bool() || !is_app_window(fg, GetCurrentProcessId()) {
            return None;
        }
        let mut r = RECT::default();
        GetWindowRect(fg, &mut r).ok()?;
        Some(r)
    }
}

/// The apps pinned to the taskbar (to fill the Dock the first time). If there
/// are none, File Explorer.
pub fn taskbar_pins() -> Vec<kyse_core::DockItem> {
    let mut items = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = Path::new(&appdata).join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar");
        if let Ok(entries) = std::fs::read_dir(dir) {
            let mut paths: Vec<_> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))).collect();
            paths.sort();
            for p in paths {
                items.push(kyse_core::DockItem { path: p.to_string_lossy().into_owned(), name: String::new() });
            }
        }
    }
    if items.is_empty() {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        items.push(kyse_core::DockItem { path: format!(r"{windir}\explorer.exe"), name: t!("File Explorer").into() });
    }
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identities_match_by_aumid_then_exe() {
        let chrome_link = AppId { aumid: Some("chrome".into()), exe: Some(r"c:\chrome.exe".into()) };
        let chrome_window = AppId { aumid: Some("chrome".into()), exe: Some(r"c:\chrome.exe".into()) };
        let profile2 = AppId { aumid: Some("chrome.profile2".into()), exe: Some(r"c:\chrome.exe".into()) };
        let plain = AppId { aumid: None, exe: Some(r"c:\chrome.exe".into()) };
        assert!(chrome_link.matches(&chrome_window));
        assert!(!chrome_link.matches(&profile2), "with a different AUMID they are different apps");
        assert!(plain.matches(&profile2), "without an AUMID, the .exe");
        assert!(!AppId::default().matches(&AppId::default()));
    }

    #[test]
    fn paths_give_names_and_ids() {
        assert_eq!(file_name(r"C:\x\Google Chrome.lnk"), "Google Chrome");
        assert_eq!(file_name(r"shell:AppsFolder\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "Microsoft.WindowsCalculator");
        assert_eq!(identify_path(r"C:\A\App.EXE").exe.as_deref(), Some(r"c:\a\app.exe"));
        assert_eq!(identify_path(r"shell:AppsFolder\X!App").aumid.as_deref(), Some("x!app"));
        assert!(identify_path(r"C:\Users\me\Documents").is_empty());
    }

    #[test]
    fn env_vars_expand() {
        std::env::set_var("KYSE_TEST_DIR", r"C:\Prog");
        assert_eq!(expand_env(r"%KYSE_TEST_DIR%\a.exe"), r"C:\Prog\a.exe");
        assert_eq!(expand_env(r"%NO_SUCH_VAR_KYSE%\a"), r"%NO_SUCH_VAR_KYSE%\a");
        assert_eq!(expand_env("50%"), "50%");
    }
}
