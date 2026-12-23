//! Close the app in the foreground (like ⌘Q on a Mac).
//!
//! `WM_CLOSE` is sent to all the main windows of the process, just like
//! pressing the X on each one: the app can ask to save changes. The process is
//! never killed.

use std::path::Path;

use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, PostMessageW, GA_ROOTOWNER, GW_OWNER, WM_CLOSE,
};

/// Desktop and taskbar windows: they are never closed.
const SHELL_CLASSES: &[&str] = &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// Processes that host windows of many "apps": only the active window is closed
/// (otherwise Alt+Q in File Explorer would also close the taskbar).
const SINGLE_WINDOW_HOSTS: &[&str] = &["explorer", "applicationframehost"];

pub enum Outcome {
    /// The app with this name was asked to close.
    Closing(String),
    /// The app runs as administrator and Windows doesn't allow sending it messages.
    Denied(String),
    /// Desktop, taskbar or our own app: nothing is done.
    Ignored,
}

pub fn quit_foreground() -> Outcome {
    unsafe {
        let foreground = GetForegroundWindow();
        if foreground.0.is_null() {
            return Outcome::Ignored;
        }
        let root = GetAncestor(foreground, GA_ROOTOWNER);
        let root = if root.0.is_null() { foreground } else { root };
        if SHELL_CLASSES.contains(&class_name(root).as_str()) {
            return Outcome::Ignored;
        }

        let mut pid = 0u32;
        GetWindowThreadProcessId(root, Some(&mut pid));
        if pid == 0 || pid == GetCurrentProcessId() {
            return Outcome::Ignored;
        }

        let exe = process_stem(pid).unwrap_or_default();
        let single = SINGLE_WINDOW_HOSTS.contains(&exe.to_ascii_lowercase().as_str());
        let targets = if single { vec![root] } else { main_windows(pid, root) };

        let name = if single || exe.is_empty() { window_title(root) } else { pretty_name(&exe) };
        let posted = targets
            .iter()
            .filter(|&&hwnd| PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok())
            .count();
        tracing::info!("Alt+Q: {name} ({exe}, pid {pid}) — WM_CLOSE a {posted}/{} ventanas", targets.len());
        if posted == 0 {
            Outcome::Denied(name)
        } else {
            Outcome::Closing(name)
        }
    }
}

/// Desktop or taskbar.
pub fn is_shell(hwnd: HWND) -> bool {
    unsafe {
        let root = GetAncestor(hwnd, GA_ROOTOWNER);
        let root = if root.0.is_null() { hwnd } else { root };
        SHELL_CLASSES.contains(&class_name(root).as_str())
    }
}

/// Readable name of the app that owns the window (`"Chrome"`, or the title for
/// File Explorer).
pub fn window_app_name(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let exe = process_stem(pid)?;
        if SINGLE_WINDOW_HOSTS.contains(&exe.to_ascii_lowercase().as_str()) {
            Some(window_title(hwnd))
        } else {
            Some(pretty_name(&exe))
        }
    }
}

/// The window's program, as is (`"chrome"`), or the name of the Store app
/// inside its frame.
pub fn program_of(hwnd: HWND) -> Option<String> {
    let mut pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let exe = process_stem(pid)?;
        Some(if exe.eq_ignore_ascii_case("applicationframehost") { window_title(hwnd) } else { exe })
    }
}

struct Search {
    pid: u32,
    found: Vec<HWND>,
}

/// Visible windows of the process without an owner (dialogs close with the
/// window that owns them).
unsafe fn main_windows(pid: u32, root: HWND) -> Vec<HWND> {
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = &mut *(lparam.0 as *mut Search);
        let mut owner_pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut owner_pid));
        let unowned = GetWindow(hwnd, GW_OWNER).map_or(true, |h| h.0.is_null());
        if owner_pid == search.pid && unowned && IsWindowVisible(hwnd).as_bool() {
            search.found.push(hwnd);
        }
        BOOL(1)
    }
    let mut search = Search { pid, found: Vec::new() };
    let _ = EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize));
    if !search.found.contains(&root) {
        search.found.push(root);
    }
    search.found
}

unsafe fn class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = GetClassNameW(hwnd, &mut buf);
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

unsafe fn window_title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = GetWindowTextW(hwnd, &mut buf);
    let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    if title.is_empty() {
        t!("la ventana").into()
    } else {
        title
    }
}

/// Name of the executable without extension (`"chrome"`).
unsafe fn process_stem(pid: u32) -> Option<String> {
    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
    let _ = CloseHandle(process);
    if !ok {
        return None;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    Path::new(&path).file_stem().map(|s| s.to_string_lossy().into_owned())
}

pub fn pretty_name(stem: &str) -> String {
    match stem.to_ascii_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "firefox" => "Firefox".into(),
        "code" => "VS Code".into(),
        "winword" => "Word".into(),
        "excel" => "Excel".into(),
        "powerpnt" => "PowerPoint".into(),
        "notepad" => t!("Bloc de notas").into(),
        _ => {
            let mut chars = stem.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().chain(chars).collect(),
                None => stem.to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pretty_name;

    #[test]
    fn names() {
        assert_eq!(pretty_name("chrome"), "Chrome");
        assert_eq!(pretty_name("spotify"), "Spotify");
        assert_eq!(pretty_name("Discord"), "Discord");
    }
}
