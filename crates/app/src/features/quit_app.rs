//! Cerrar la app en primer plano (como ⌘Q en Mac).
//!
//! Se envía `WM_CLOSE` a todas las ventanas principales del proceso, igual
//! que pulsar la X de cada una: la app puede pedir guardar cambios. Nunca
//! se mata el proceso a la fuerza.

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

/// Ventanas del escritorio y de la barra de tareas: nunca se cierran.
const SHELL_CLASSES: &[&str] = &["Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"];

/// Procesos que alojan ventanas de muchas "apps": solo se cierra la ventana
/// activa (si no, Alt+Q en el Explorador cerraría también la barra de tareas).
const SINGLE_WINDOW_HOSTS: &[&str] = &["explorer", "applicationframehost"];

pub enum Outcome {
    /// Se pidió cerrar la app con este nombre.
    Closing(String),
    /// La app corre como administrador y Windows no deja enviarle mensajes.
    Denied(String),
    /// Escritorio, barra de tareas o nuestra propia app: no se hace nada.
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

/// Escritorio o barra de tareas.
pub fn is_shell(hwnd: HWND) -> bool {
    unsafe {
        let root = GetAncestor(hwnd, GA_ROOTOWNER);
        let root = if root.0.is_null() { hwnd } else { root };
        SHELL_CLASSES.contains(&class_name(root).as_str())
    }
}

/// Nombre legible de la app dueña de la ventana (`"Chrome"`, o el título
/// para el Explorador).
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

/// El programa de la ventana, tal cual (`"chrome"`), o el nombre de la app
/// de la Tienda que hay dentro de su marco.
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

/// Ventanas visibles sin propietario del proceso (las de diálogo se cierran
/// con su ventana dueña).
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

/// Nombre del ejecutable sin extensión (`"chrome"`).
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
