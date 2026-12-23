//! Barra de tareas transparente, tintada o de cristal.
//!
//! Kyse no toca el Explorador: un proceso suyo de un momento (`--barra`) pide
//! a Windows que cargue allí `kyse_taskbar.dll`, y a partir de ahí todo son
//! mensajes a la ventana que abre la DLL. Si el Explorador se reinicia, la
//! ventana desaparece y se repite.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use kyse_core::{paths, BarConfig, BarFace, BarStyle, Config};
use kyse_taskbar::{Look, Looks, Style, CLASS_NAME, COPYDATA_ID, TAP_CLSID};
use windows::core::{s, w, HRESULT, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, TRUE, WPARAM};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;

use super::screens::Screen;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, GetWindowThreadProcessId, IsIconic, IsWindowVisible, IsZoomed, SendMessageTimeoutW,
    HWND_MESSAGE, SMTO_ABORTIFHUNG, WM_COPYDATA,
};

const ARG: &str = "--barra";
/// Entre intentos de cargar la DLL. Recién abierto, el Explorador aún no
/// tiene barra y los primeros fallan.
const RETRY: Duration = Duration::from_secs(4);
const MAX_TRIES: u32 = 12;

#[derive(Default)]
pub struct TaskbarLook {
    /// Lo último que se mandó y a qué ventanas.
    sent: Option<(Looks, Vec<isize>)>,
    /// Los identificadores de las pantallas, mientras las barras sean las mismas.
    screens: Option<(Vec<Tray>, Vec<Screen>)>,
    tried: Option<Instant>,
    tries: u32,
    /// El Explorador en el que se contaron los intentos.
    explorer: u32,
}

/// Una barra: su ventana y el monitor en el que está.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Tray {
    window: u64,
    monitor: isize,
}

/// Lo que hay que contar a la persona.
#[derive(Debug, PartialEq)]
pub enum Trouble {
    /// No se pudo entrar en el Explorador.
    Failed,
}

impl TaskbarLook {
    /// Una vez por segundo y al cambiar los ajustes.
    pub fn tick(&mut self, cfg: &Config, paused: bool) -> Option<Trouble> {
        let bar = &cfg.bar;
        let wanted = bar.enabled && !paused && !kyse_core::modules::windows_10();
        // Apagada y sin nada puesto: no hay nada que mirar.
        if !wanted && self.sent.is_none() {
            return None;
        }
        let looks = if wanted { self.looks(bar, kyse_ui::accent_rgb(cfg)) } else { Looks { all: windows_look(), bars: Vec::new() } };
        let windows = receivers();
        if windows.is_empty() {
            self.sent = None;
            return if wanted { self.load() } else { None };
        }
        self.tries = 0;
        if !self.sent.as_ref().is_some_and(|(l, w)| *l == looks && *w == windows) {
            for &window in &windows {
                send(HWND(window as *mut _), &looks);
            }
        }
        self.sent = wanted.then_some((looks, windows));
        None
    }

    /// El aspecto general y el de cada barra que se ve de otra forma: porque su
    /// pantalla tiene el suyo o porque hay algo maximizado en ella.
    fn looks(&mut self, bar: &BarConfig, accent: u32) -> Looks {
        let all = look(bar, bar.face(None), accent);
        if bar.screens.is_empty() && !bar.normal_when_maximized {
            return Looks { all, bars: Vec::new() };
        }
        let trays = trays();
        if !bar.screens.is_empty() && !self.screens.as_ref().is_some_and(|(t, _)| *t == trays) {
            self.screens = Some((trays.clone(), super::screens::list()));
        }
        let maximized = if bar.normal_when_maximized { maximized_monitors() } else { Vec::new() };
        let face = |tray: &Tray| {
            let device = super::screens::device_of(HMONITOR(tray.monitor as *mut _))?;
            let (_, screens) = self.screens.as_ref().filter(|_| !bar.screens.is_empty())?;
            let screen = screens.iter().find(|s| s.device == device)?;
            Some(bar.face(Some(&screen.id)))
        };
        let own = |tray: &Tray| match maximized.contains(&tray.monitor) {
            true => windows_look(),
            false => face(tray).map_or(all, |face| look(bar, face, accent)),
        };
        let bars = trays.iter().map(|tray| (tray.window, own(tray))).filter(|(_, look)| *look != all).collect();
        Looks { all, bars }
    }

    fn load(&mut self) -> Option<Trouble> {
        let explorer = explorer_pid()?;
        if explorer != self.explorer {
            // Explorador nuevo: cuenta nueva.
            (self.explorer, self.tries) = (explorer, 0);
        }
        if self.tries > MAX_TRIES || self.tried.is_some_and(|t| t.elapsed() < RETRY && self.tries > 0) {
            return None;
        }
        self.tries += 1;
        self.tried = Some(Instant::now());
        if self.tries > MAX_TRIES {
            tracing::warn!("barra de tareas: la DLL no responde tras {MAX_TRIES} intentos");
            return Some(Trouble::Failed);
        }
        match install_dll().and_then(|dll| Ok(Command::new(std::env::current_exe()?).arg(ARG).arg(explorer.to_string()).arg(dll).spawn()?)) {
            Ok(mut child) => {
                std::thread::spawn(move || match child.wait() {
                    Ok(status) if status.success() => tracing::info!("barra de tareas: DLL cargada en el Explorador"),
                    Ok(status) => tracing::warn!("barra de tareas: no pude cargar la DLL ({status})"),
                    Err(err) => tracing::warn!("barra de tareas: {err}"),
                });
                None
            }
            Err(err) => {
                tracing::warn!("barra de tareas: {err:#}");
                self.tries = MAX_TRIES + 1;
                Some(Trouble::Failed)
            }
        }
    }
}

/// La barra tal como la pinta Windows.
fn windows_look() -> Look {
    Look { owner: std::process::id(), ..Look::default() }
}

fn look(bar: &BarConfig, face: BarFace, accent: u32) -> Look {
    let rgb = face.color.rgb().unwrap_or(accent);
    Look {
        style: match face.style {
            BarStyle::Clear => Style::Clear,
            BarStyle::Tint => Style::Tint,
            BarStyle::Acrylic => Style::Acrylic,
        },
        color: (face.opacity.min(100) * 255 / 100) << 24 | rgb & 0xFF_FFFF,
        hide_line: bar.hide_line,
        owner: std::process::id(),
    }
}

/// Las ventanas de la DLL (una por hilo del Explorador con barra).
fn receivers() -> Vec<isize> {
    let class = HSTRING::from(CLASS_NAME);
    let mut found = Vec::new();
    let mut after = HWND::default();
    while let Ok(hwnd) = unsafe { FindWindowExW(HWND_MESSAGE, after, &class, PCWSTR::null()) } {
        if hwnd.is_invalid() || found.contains(&(hwnd.0 as isize)) {
            break;
        }
        found.push(hwnd.0 as isize);
        after = hwnd;
    }
    found
}

fn send(hwnd: HWND, looks: &Looks) {
    let bytes = looks.to_bytes();
    let data = COPYDATASTRUCT { dwData: COPYDATA_ID, cbData: bytes.len() as u32, lpData: bytes.as_ptr() as *mut _ };
    unsafe {
        SendMessageTimeoutW(hwnd, WM_COPYDATA, WPARAM(0), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 500, None);
    }
}

fn explorer_pid() -> Option<u32> {
    unsafe {
        let tray = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        let mut pid = 0;
        GetWindowThreadProcessId(tray, Some(&mut pid));
        (pid != 0).then_some(pid)
    }
}

/// Las barras de tareas: la principal y las de las otras pantallas.
fn trays() -> Vec<Tray> {
    let mut found = Vec::new();
    for class in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
        let mut after = HWND::default();
        while let Ok(hwnd) = unsafe { FindWindowExW(None, after, class, PCWSTR::null()) } {
            let window = hwnd.0 as u64;
            if hwnd.is_invalid() || found.iter().any(|t: &Tray| t.window == window) {
                break;
            }
            let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) };
            found.push(Tray { window, monitor: monitor.0 as isize });
            after = hwnd;
        }
    }
    found
}

/// Los monitores con alguna ventana maximizada a la vista (en este escritorio).
fn maximized_monitors() -> Vec<isize> {
    unsafe extern "system" fn each(hwnd: HWND, found: LPARAM) -> BOOL {
        if IsZoomed(hwnd).as_bool() && IsWindowVisible(hwnd).as_bool() && !IsIconic(hwnd).as_bool() && !super::window_layout::cloaked(hwnd) {
            let mut class = [0u16; 32];
            let n = GetClassNameW(hwnd, &mut class) as usize;
            // El escritorio también dice estar maximizado.
            if !matches!(String::from_utf16_lossy(&class[..n]).as_str(), "Progman" | "WorkerW") {
                (*(found.0 as *mut Vec<isize>)).push(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST).0 as isize);
            }
        }
        TRUE
    }
    let mut found: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut found as *mut _ as isize));
    }
    found
}

/// Si TranslucentTB está abierto: los dos a la vez se pisan.
pub fn rival_running() -> bool {
    unsafe { FindWindowW(w!("TTB_WorkerWindow"), None) }.is_ok_and(|h| !h.is_invalid())
}

/// Copia la DLL a la carpeta de datos: el Explorador la tiene abierta hasta
/// que se cierra, y así la de junto al .exe se puede actualizar.
fn install_dll() -> anyhow::Result<PathBuf> {
    use anyhow::Context;
    let source = std::env::current_exe()?.with_file_name("kyse_taskbar.dll");
    let bytes = std::fs::read(&source).with_context(|| format!("falta {}", source.display()))?;
    let mut hasher = std::hash::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let dir = paths::data_dir().join("barra");
    std::fs::create_dir_all(&dir)?;
    let name = format!("kyse_taskbar-{:016x}.dll", hasher.finish());
    let target = dir.join(&name);
    if !std::fs::read(&target).is_ok_and(|old| old == bytes) {
        std::fs::write(&target, &bytes).context("copiar la DLL")?;
    }
    // Las de otras versiones, si ya no las usa nadie.
    for old in std::fs::read_dir(&dir)?.flatten().filter(|e| e.file_name() != *name) {
        let _ = std::fs::remove_file(old.path());
    }
    Ok(target)
}

/// `kyse --barra <proceso> <dll>`: carga la DLL y termina. Va aparte para no
/// dejar cargado en Kyse todo el XAML de Windows.
pub fn from_args() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != ARG {
        return None;
    }
    let pid = args.next().and_then(|p| p.to_str()?.parse().ok());
    let dll = args.next().map(PathBuf::from);
    Some(match (pid, dll) {
        (Some(pid), Some(dll)) if dll.is_file() => match unsafe { inject(pid, &dll) } {
            Ok(()) => 0,
            Err(hr) => hr.0,
        },
        _ => 2,
    })
}

type InitializeXamlDiagnosticsEx =
    unsafe extern "system" fn(PCWSTR, u32, PCWSTR, PCWSTR, windows::core::GUID, PCWSTR) -> HRESULT;

unsafe fn inject(pid: u32, dll: &Path) -> Result<(), HRESULT> {
    /// Ese nombre de conexión no se puede usar: se prueba el siguiente.
    const NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
    let module = LoadLibraryExW(w!("Windows.UI.Xaml.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| e.code())?;
    let Some(proc) = GetProcAddress(module, s!("InitializeXamlDiagnosticsEx")) else { return Err(HRESULT(3)) };
    let start: InitializeXamlDiagnosticsEx = std::mem::transmute(proc);
    let dll = HSTRING::from(dll);
    let mut last = NOT_FOUND;
    // Cada programa que mira el XAML del Explorador ocupa un nombre.
    for n in 1..=64 {
        let name = HSTRING::from(format!("VisualDiagConnection{n}"));
        last = start(PCWSTR(name.as_ptr()), pid, w!(""), PCWSTR(dll.as_ptr()), TAP_CLSID, PCWSTR::null());
        if last != NOT_FOUND {
            break;
        }
    }
    last.ok().map_err(|e| e.code())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn look_mixes_colour_and_opacity() {
        let bar = BarConfig { style: BarStyle::Tint, color: kyse_core::LauncherColor::Accent, opacity: 50, ..BarConfig::default() };
        let look = look(&bar, bar.face(None), 0x10_2030);
        assert_eq!((look.style, look.color, look.hide_line), (Style::Tint, 0x7F10_2030, true));
    }

    #[test]
    fn off_touches_nothing() {
        let mut bar = TaskbarLook::default();
        assert_eq!(bar.tick(&Config::default(), false), None);
        assert!(bar.sent.is_none() && bar.tried.is_none());
    }
}
