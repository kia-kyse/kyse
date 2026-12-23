//! Las apps del Dock en Windows: qué ventanas hay abiertas y de qué app son,
//! abrir, traer al frente, minimizar y cerrar.
//!
//! Una app se reconoce por su AUMID (el identificador que usa la barra de
//! tareas para agrupar; lo tienen las apps de la Tienda y muchas otras, como
//! Chrome) o, si no lo tiene, por la ruta de su .exe.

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

/// Prefijo para abrir una app por su AUMID.
pub const APPS_FOLDER: &str = "shell:AppsFolder\\";

/// Quién es una app: su AUMID, su .exe, o los dos (en minúsculas).
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct AppId {
    pub aumid: Option<String>,
    pub exe: Option<String>,
}

impl AppId {
    /// ¿Es la misma app? Si las dos tienen AUMID, manda el AUMID; si no, el .exe.
    pub fn matches(&self, other: &AppId) -> bool {
        if let (Some(a), Some(b)) = (&self.aumid, &other.aumid) {
            return a == b;
        }
        matches!((&self.exe, &other.exe), (Some(a), Some(b)) if a == b)
    }

    pub fn is_empty(&self) -> bool {
        self.aumid.is_none() && self.exe.is_none()
    }

    /// Clave estable para las apps abiertas que no están fijadas.
    pub fn key(&self) -> String {
        match (&self.aumid, &self.exe) {
            (Some(a), _) => format!("aumid:{a}"),
            (None, Some(e)) => format!("exe:{e}"),
            _ => String::new(),
        }
    }
}

/// Una app con ventanas abiertas.
#[derive(Debug, Clone)]
pub struct Running {
    pub id: AppId,
    /// Sus ventanas, de la de más arriba a la de más abajo.
    pub windows: Vec<isize>,
    /// Para abrir otra ventana y sacar el icono: el AUMID tal cual o el .exe.
    pub aumid: Option<String>,
    pub exe: Option<String>,
}

impl Running {
    /// Cómo se abre otra (o se pide su icono y nombre).
    pub fn launch_path(&self) -> Option<String> {
        match (&self.aumid, &self.exe) {
            (Some(a), _) => Some(format!("{APPS_FOLDER}{a}")),
            (None, Some(e)) => Some(e.clone()),
            _ => None,
        }
    }

    /// Su .exe, para las que tienen identificador pero no acceso directo (las
    /// portátiles): Windows no sabe abrirlas por él. En las de la Tienda, el
    /// proceso puede ser el marco común a todas.
    pub fn fallback(&self) -> Option<String> {
        self.aumid.as_ref()?;
        self.exe.clone().filter(|e| !e.to_lowercase().ends_with("applicationframehost.exe"))
    }
}

/// Recuerda de qué app es cada ventana (abrir el proceso cuesta algo).
#[derive(Default)]
pub struct Cache {
    windows: HashMap<isize, (AppId, Option<String>, Option<String>)>,
}

/// Las apps con ventanas que saldrían en la barra de tareas, agrupadas y en
/// el orden de su ventana más reciente.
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
    // Lo de ventanas que ya no están, fuera.
    cache.windows.retain(|h, _| seen.contains(h));
    apps
}

unsafe extern "system" fn collect(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<isize>);
    list.push(hwnd.0 as isize);
    BOOL(1)
}

/// Las mismas reglas que la barra de tareas: visible, sin dueña, que no sea de
/// herramientas ni esté oculta (escritorios virtuales, apps suspendidas).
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

/// De qué app es una ventana: (identidad, AUMID tal cual, ruta del .exe).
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

fn process_path(hwnd: HWND) -> Option<String> {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    program_path(pid)
}

/// La ruta del .exe de un proceso.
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

/// Quién es lo fijado en `path`: un acceso directo (su destino y su AUMID),
/// una app de la Tienda o un .exe. Una carpeta o un documento no es una app.
/// Llamar desde un hilo con COM.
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

/// `%ProgramFiles%\...` → la ruta de verdad.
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

/// Nombre bonito de un .exe ("Google Chrome"), de su información de versión.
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

/// Nombre de algo fijado a partir de su ruta: el del archivo sin extensión.
pub fn file_name(path: &str) -> String {
    if let Some(aumid) = path.strip_prefix(APPS_FOLDER) {
        return aumid.split('!').next().unwrap_or(aumid).split('_').next().unwrap_or(aumid).to_string();
    }
    let p = Path::new(path);
    p.file_stem().or_else(|| p.file_name()).map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| path.to_string())
}

/// Abre algo (app, acceso directo, carpeta, archivo o `shell:AppsFolder\…`),
/// con estos archivos como argumentos si los hay.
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
        // ShellExecute devuelve > 32 si fue bien.
        let ok = result.0 as isize > 32;
        if !ok {
            tracing::warn!("Dock: no pude abrir {path}");
        }
        ok
    }
}

/// Clic en una app abierta: si está delante, se minimiza; si tiene varias
/// ventanas y una ya está delante, pasa a la siguiente; si no, la trae.
pub fn activate(windows: &[isize]) {
    if windows.is_empty() {
        return;
    }
    unsafe {
        let fg = GetForegroundWindow().0 as isize;
        let target = match windows.iter().position(|w| *w == fg) {
            Some(i) if windows.len() == 1 => {
                let _ = ShowWindow(HWND(windows[i] as _), SW_MINIMIZE);
                return;
            }
            // Varias: la siguiente (la última que se usó queda abajo).
            Some(_) => windows[windows.len() - 1],
            None => windows[0],
        };
        bring(HWND(target as _));
    }
}

/// Trae una ventana al frente (restaurándola si está minimizada).
pub fn bring(hwnd: HWND) {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        // Acabamos de recibir el clic, así que Windows deja cambiar el primer
        // plano; si aun así se niega, SwitchToThisWindow lo consigue.
        if !SetForegroundWindow(hwnd).as_bool() {
            SwitchToThisWindow(hwnd, true);
        }
    }
}

/// Pide a las ventanas que se cierren (como la X: la app puede preguntar).
pub fn close(windows: &[isize]) {
    for w in windows {
        unsafe {
            let _ = PostMessageW(HWND(*w as _), WM_CLOSE, None, None);
        }
    }
}

/// Rectángulo de la ventana activa si es de una app (para "cuando una
/// ventana lo tapa"); el escritorio y las ventanas de Kyse no cuentan.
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

/// Las apps ancladas a la barra de tareas (para llenar el Dock la primera
/// vez). Si no hay ninguna, el Explorador.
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
        items.push(kyse_core::DockItem { path: format!(r"{windir}\explorer.exe"), name: t!("Explorador de archivos").into() });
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
        assert!(!chrome_link.matches(&profile2), "con AUMID distinto son apps distintas");
        assert!(plain.matches(&profile2), "sin AUMID, el .exe");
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
