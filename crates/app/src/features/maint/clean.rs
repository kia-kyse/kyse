//! Limpieza: qué se puede borrar, cuánto ocupa y borrarlo.
//!
//! Las rutas de los navegadores siguen las definiciones de BleachBit
//! (solo cachés: nunca historial, cookies ni contraseñas). Lo que está en
//! uso se salta, y un navegador abierto no se toca.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// Una categoría de limpieza.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CleanId {
    UserTemp,
    RecycleBin,
    Chrome,
    Edge,
    Brave,
    Firefox,
    Shaders,
    Thumbnails,
    CrashReports,
    WindowsTemp,
    UpdateCache,
    DeliveryOptimization,
    SystemDumps,
    Components,
}

impl CleanId {
    pub const ALL: [CleanId; 14] = [
        CleanId::UserTemp,
        CleanId::RecycleBin,
        CleanId::Chrome,
        CleanId::Edge,
        CleanId::Brave,
        CleanId::Firefox,
        CleanId::Shaders,
        CleanId::Thumbnails,
        CleanId::CrashReports,
        CleanId::WindowsTemp,
        CleanId::UpdateCache,
        CleanId::DeliveryOptimization,
        CleanId::SystemDumps,
        CleanId::Components,
    ];

    /// Nombre corto para la tarea de administrador.
    pub fn key(self) -> &'static str {
        match self {
            CleanId::UserTemp => "user_temp",
            CleanId::RecycleBin => "recycle_bin",
            CleanId::Chrome => "chrome",
            CleanId::Edge => "edge",
            CleanId::Brave => "brave",
            CleanId::Firefox => "firefox",
            CleanId::Shaders => "shaders",
            CleanId::Thumbnails => "thumbnails",
            CleanId::CrashReports => "crash_reports",
            CleanId::WindowsTemp => "windows_temp",
            CleanId::UpdateCache => "update_cache",
            CleanId::DeliveryOptimization => "delivery_optimization",
            CleanId::SystemDumps => "system_dumps",
            CleanId::Components => "components",
        }
    }

    pub fn from_key(key: &str) -> Option<CleanId> {
        CleanId::ALL.into_iter().find(|c| c.key() == key)
    }

    pub fn label(self) -> &'static str {
        match self {
            CleanId::UserTemp => t!("Archivos temporales"),
            CleanId::RecycleBin => t!("Papelera de reciclaje"),
            CleanId::Chrome => t!("Caché de Google Chrome"),
            CleanId::Edge => t!("Caché de Microsoft Edge"),
            CleanId::Brave => t!("Caché de Brave"),
            CleanId::Firefox => t!("Caché de Firefox"),
            CleanId::Shaders => t!("Caché de sombreadores"),
            CleanId::Thumbnails => t!("Caché de miniaturas"),
            CleanId::CrashReports => t!("Informes de errores"),
            CleanId::WindowsTemp => t!("Temporales de Windows"),
            CleanId::UpdateCache => t!("Descargas de Windows Update"),
            CleanId::DeliveryOptimization => t!("Optimización de distribución"),
            CleanId::SystemDumps => t!("Volcados de memoria del sistema"),
            CleanId::Components => t!("Componentes de Windows antiguos"),
        }
    }

    pub fn sub(self) -> &'static str {
        match self {
            CleanId::UserTemp => t!("Los de tu usuario que llevan más de un día"),
            CleanId::RecycleBin => t!("Lo que ya borraste. Después no se puede recuperar"),
            CleanId::Chrome | CleanId::Edge | CleanId::Brave => {
                t!("Imágenes y código de webs guardados. No toca historial, cookies ni contraseñas")
            }
            CleanId::Firefox => t!("Imágenes y código de webs guardados. No toca historial ni contraseñas"),
            CleanId::Shaders => t!("De DirectX y la tarjeta gráfica; los juegos los rehacen la primera vez"),
            CleanId::Thumbnails => t!("Las vistas previas del Explorador; las que esté usando se saltan"),
            CleanId::CrashReports => t!("Volcados e informes de apps que se cerraron solas"),
            CleanId::WindowsTemp => t!("Temporales de Windows y de instaladores, de más de un día"),
            CleanId::UpdateCache => t!("Actualizaciones ya instaladas; Windows baja otra vez lo que le falte"),
            CleanId::DeliveryOptimization => t!("Trozos de actualizaciones para compartir con otros PC"),
            CleanId::SystemDumps => t!("Informes de pantallazos azules y errores de Windows"),
            CleanId::Components => t!("Versiones viejas de actualizaciones (DISM). Tarda unos minutos"),
        }
    }

    /// Necesita administrador (se hace en la copia de Kyse con permiso).
    pub fn admin(self) -> bool {
        matches!(
            self,
            CleanId::WindowsTemp | CleanId::UpdateCache | CleanId::DeliveryOptimization | CleanId::SystemDumps | CleanId::Components
        )
    }

    /// Marcada de entrada (lo seguro y que más se nota).
    pub fn default_selected(self) -> bool {
        matches!(self, CleanId::UserTemp | CleanId::Chrome | CleanId::Edge | CleanId::Brave | CleanId::Firefox | CleanId::Shaders | CleanId::CrashReports)
    }

    /// El programa que, abierto, impide limpiarla.
    pub fn blocking_process(self) -> Option<&'static str> {
        match self {
            CleanId::Chrome => Some("chrome.exe"),
            CleanId::Edge => Some("msedge.exe"),
            CleanId::Brave => Some("brave.exe"),
            CleanId::Firefox => Some("firefox.exe"),
            _ => None,
        }
    }

    /// Se enseña: el navegador está instalado (los demás, siempre).
    pub fn applies(self) -> bool {
        match self {
            CleanId::Chrome | CleanId::Edge | CleanId::Brave => chromium_base(self).is_some_and(|b| b.exists()),
            CleanId::Firefox => local().join(r"Mozilla\Firefox\Profiles").exists(),
            _ => true,
        }
    }
}

/// Una carpeta que limpiar y qué de ella.
#[derive(Debug, Clone)]
struct Target {
    dir: PathBuf,
    /// Solo los archivos de esta carpeta cuyo nombre empiece así (sin bajar).
    prefix: Option<&'static str>,
    /// Solo lo que no se tocó en este tiempo.
    min_age: Option<Duration>,
}

impl Target {
    fn all(dir: PathBuf) -> Self {
        Self { dir, prefix: None, min_age: None }
    }
}

fn env_dir(name: &str, fallback: &str) -> PathBuf {
    std::env::var_os(name).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(fallback))
}

fn local() -> PathBuf {
    env_dir("LOCALAPPDATA", r"C:\Users\Default\AppData\Local")
}

fn windir() -> PathBuf {
    env_dir("WINDIR", r"C:\Windows")
}

fn chromium_base(id: CleanId) -> Option<PathBuf> {
    let rel = match id {
        CleanId::Chrome => r"Google\Chrome\User Data",
        CleanId::Edge => r"Microsoft\Edge\User Data",
        CleanId::Brave => r"BraveSoftware\Brave-Browser\User Data",
        _ => return None,
    };
    Some(local().join(rel))
}

/// Carpetas de perfil de un navegador Chromium: Default y Profile N.
fn chromium_profiles(base: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = std::fs::read_dir(base) {
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if (name == "Default" || name.starts_with("Profile ")) && e.path().is_dir() {
                out.push(e.path());
            }
        }
    }
    out
}

const DAY: Duration = Duration::from_secs(24 * 3600);

fn targets(id: CleanId) -> Vec<Target> {
    let mut t = Vec::new();
    match id {
        CleanId::UserTemp => {
            let dir = std::env::temp_dir();
            if is_temp(&dir) {
                t.push(Target { dir, prefix: None, min_age: Some(DAY) });
            }
        }
        CleanId::RecycleBin | CleanId::Components => {}
        CleanId::Chrome | CleanId::Edge | CleanId::Brave => {
            if let Some(base) = chromium_base(id) {
                for profile in chromium_profiles(&base) {
                    for sub in ["Cache", "Code Cache", "GPUCache", "DawnWebGPUCache", "DawnGraphiteCache", "Media Cache", "Application Cache"] {
                        t.push(Target::all(profile.join(sub)));
                    }
                }
                for sub in ["ShaderCache", "GrShaderCache", "GraphiteDawnCache", r"Crashpad\reports", "Crash Reports"] {
                    t.push(Target::all(base.join(sub)));
                }
            }
        }
        CleanId::Firefox => {
            if let Ok(entries) = std::fs::read_dir(local().join(r"Mozilla\Firefox\Profiles")) {
                for e in entries.flatten() {
                    for sub in ["cache2", "startupCache", "jumpListCache", "OfflineCache"] {
                        t.push(Target::all(e.path().join(sub)));
                    }
                }
            }
        }
        CleanId::Shaders => {
            let l = local();
            for rel in [r"D3DSCache", r"NVIDIA\DXCache", r"NVIDIA\GLCache", r"AMD\DxCache", r"AMD\DxcCache", r"AMD\GLCache", r"Intel\ShaderCache"] {
                t.push(Target::all(l.join(rel)));
            }
        }
        CleanId::Thumbnails => {
            t.push(Target { dir: local().join(r"Microsoft\Windows\Explorer"), prefix: Some("thumbcache_"), min_age: None });
        }
        CleanId::CrashReports => {
            let l = local();
            for rel in [r"CrashDumps", r"Microsoft\Windows\WER\ReportArchive", r"Microsoft\Windows\WER\ReportQueue"] {
                t.push(Target::all(l.join(rel)));
            }
        }
        CleanId::WindowsTemp => t.push(Target { dir: windir().join("Temp"), prefix: None, min_age: Some(DAY) }),
        CleanId::UpdateCache => t.push(Target::all(windir().join(r"SoftwareDistribution\Download"))),
        CleanId::DeliveryOptimization => {
            t.push(Target::all(windir().join(r"SoftwareDistribution\DeliveryOptimization")));
            t.push(Target::all(windir().join(r"ServiceProfiles\NetworkService\AppData\Local\Microsoft\Windows\DeliveryOptimization\Cache")));
        }
        CleanId::SystemDumps => {
            let program_data = env_dir("PROGRAMDATA", r"C:\ProgramData");
            t.push(Target::all(program_data.join(r"Microsoft\Windows\WER\ReportArchive")));
            t.push(Target::all(program_data.join(r"Microsoft\Windows\WER\ReportQueue")));
            t.push(Target::all(windir().join("Minidump")));
            t.push(Target::all(windir().join("LiveKernelReports")));
            t.push(Target { dir: windir(), prefix: Some("MEMORY.DMP"), min_age: None });
        }
    }
    t
}

/// Que de verdad sea una carpeta de temporales: sin la variable TEMP, Windows
/// contesta con la carpeta del usuario, y ahí no se borra nada.
fn is_temp(dir: &Path) -> bool {
    let name = dir.components().next_back().map(|c| c.as_os_str().to_string_lossy().to_lowercase()).unwrap_or_default();
    let holds = ["USERPROFILE", "WINDIR", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).any(|v| Path::new(&v).starts_with(dir));
    // `%TEMP%` puede acabar en el número de la sesión (`Temp\\2`, por escritorio remoto).
    let parent = dir.parent().and_then(Path::file_name).map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let temp = |n: &str| n.contains("temp") || n.contains("tmp");
    dir.parent().is_some() && !holds && (temp(&name) || temp(&parent) && name.chars().all(|c| c.is_ascii_digit()))
}

/// Lo que ocupa una categoría.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Measure {
    /// `None`: no se sabe antes de limpiar (componentes de Windows).
    pub bytes: Option<u64>,
    /// Faltó permiso para leer algo: es "al menos".
    pub partial: bool,
}

pub fn measure(id: CleanId) -> Measure {
    match id {
        CleanId::Components => return Measure { bytes: None, partial: false },
        CleanId::RecycleBin => return Measure { bytes: Some(recycle_bin_size()), partial: false },
        _ => {}
    }
    let now = SystemTime::now();
    let mut total = Walk::default();
    for target in targets(id) {
        walk(&target, now, false, &mut total);
    }
    Measure { bytes: Some(total.bytes), partial: total.denied }
}

/// Lo que se borró.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Freed {
    pub bytes: u64,
    pub files: u64,
    /// Archivos que no se pudieron borrar (en uso o sin permiso).
    pub skipped: u64,
}

impl std::ops::AddAssign for Freed {
    fn add_assign(&mut self, o: Freed) {
        self.bytes += o.bytes;
        self.files += o.files;
        self.skipped += o.skipped;
    }
}

/// Borra una categoría. Las de administrador solo funcionan del todo desde
/// la copia de Kyse con permiso.
pub fn clean(id: CleanId) -> Freed {
    match id {
        CleanId::RecycleBin => {
            let bytes = recycle_bin_size();
            empty_recycle_bin();
            return Freed { bytes, files: 0, skipped: 0 };
        }
        CleanId::Components => {
            // Sin /ResetBase: las actualizaciones instaladas se pueden seguir quitando.
            let ok = run_hidden("Dism.exe", &["/Online", "/Cleanup-Image", "/StartComponentCleanup", "/Quiet", "/NoRestart"]);
            return Freed { bytes: 0, files: 0, skipped: u64::from(!ok) };
        }
        CleanId::DeliveryOptimization => {
            // La forma oficial; si no está, se borran sus carpetas.
            let _ = run_hidden("powershell.exe", &["-NoProfile", "-NonInteractive", "-Command", "Delete-DeliveryOptimizationCache -Force"]);
        }
        _ => {}
    }
    let now = SystemTime::now();
    let mut total = Walk::default();
    for target in targets(id) {
        walk(&target, now, true, &mut total);
    }
    Freed { bytes: total.freed, files: total.files, skipped: total.skipped }
}

#[derive(Default)]
struct Walk {
    bytes: u64,
    freed: u64,
    files: u64,
    skipped: u64,
    denied: bool,
}

/// Recorre una carpeta midiendo (y borrando si `delete`). No sigue enlaces
/// ni uniones (podrían llevar fuera de la caché). Al borrar, las subcarpetas
/// que quedan vacías se quitan; la carpeta de arriba se deja.
fn walk(target: &Target, now: SystemTime, delete: bool, out: &mut Walk) {
    let entries = match std::fs::read_dir(&target.dir) {
        Ok(e) => e,
        Err(err) => {
            if err.kind() == std::io::ErrorKind::PermissionDenied {
                out.denied = true;
            }
            return;
        }
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        if let Some(prefix) = target.prefix {
            if !name.to_string_lossy().to_ascii_lowercase().starts_with(&prefix.to_ascii_lowercase()) {
                continue;
            }
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let path = entry.path();
        if kind.is_dir() {
            if target.prefix.is_some() {
                continue;
            }
            let sub = Target { dir: path.clone(), prefix: None, min_age: target.min_age };
            walk(&sub, now, delete, out);
            if delete {
                // Solo si quedó vacía (falla sola si no).
                let _ = std::fs::remove_dir(&path);
            }
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if let Some(age) = target.min_age {
            let recent = meta.modified().ok().and_then(|m| now.duration_since(m).ok()).is_some_and(|d| d < age);
            if recent {
                continue;
            }
        }
        let len = meta.len();
        out.bytes += len;
        if delete {
            if remove_file(&path, &meta) {
                out.freed += len;
                out.files += 1;
            } else {
                out.skipped += 1;
            }
        }
    }
}

fn remove_file(path: &Path, meta: &std::fs::Metadata) -> bool {
    if std::fs::remove_file(path).is_ok() {
        return true;
    }
    // Los de solo lectura se dejan borrar quitándoles el atributo.
    if meta.permissions().readonly() {
        let mut perms = meta.permissions();
        #[allow(clippy::permissions_set_readonly_false)]
        perms.set_readonly(false);
        if std::fs::set_permissions(path, perms).is_ok() {
            return std::fs::remove_file(path).is_ok();
        }
    }
    false
}

fn recycle_bin_size() -> u64 {
    use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe {
        if SHQueryRecycleBinW(None, &mut info).is_ok() {
            info.i64Size.max(0) as u64
        } else {
            0
        }
    }
}

fn empty_recycle_bin() {
    use windows::Win32::UI::Shell::{SHEmptyRecycleBinW, SHERB_NOCONFIRMATION, SHERB_NOPROGRESSUI, SHERB_NOSOUND};
    unsafe {
        let _ = SHEmptyRecycleBinW(None, None, SHERB_NOCONFIRMATION | SHERB_NOPROGRESSUI | SHERB_NOSOUND);
    }
}

/// Ejecuta un programa sin ventana y espera; dice si acabó bien.
pub fn run_hidden(program: &str, args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    std::process::Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// Nombres (en minúsculas) de los procesos en marcha.
pub fn running_processes() -> Vec<String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
                out.push(String::from_utf16_lossy(&entry.szExeFile[..end]).to_lowercase());
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_round_trip_and_admin_ones_are_system_wide() {
        for id in CleanId::ALL {
            assert_eq!(CleanId::from_key(id.key()), Some(id));
        }
        assert!(CleanId::WindowsTemp.admin() && CleanId::Components.admin());
        assert!(!CleanId::UserTemp.admin() && !CleanId::Chrome.admin());
        // Nada de lo marcado de entrada pide permiso ni es irrecuperable.
        for id in CleanId::ALL.into_iter().filter(|c| c.default_selected()) {
            assert!(!id.admin() && id != CleanId::RecycleBin, "{id:?}");
        }
    }

    #[test]
    fn only_a_temp_folder_is_cleaned() {
        assert!(is_temp(Path::new(r"C:\Users\x\AppData\Local\Temp")));
        assert!(is_temp(Path::new(r"C:\Users\x\AppData\Local\Temp\3")));
        assert!(is_temp(Path::new(r"R:\tmp\")));
        assert!(!is_temp(Path::new(r"R:\")));
        assert!(!is_temp(Path::new(r"C:\Users\x")));
        let home = std::env::var_os("USERPROFILE").unwrap();
        assert!(!is_temp(Path::new(&home)));
    }

    #[test]
    fn walk_measures_deletes_and_respects_age_and_prefix() {
        let dir = std::env::temp_dir().join(format!("kyse-clean-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.tmp"), vec![0u8; 100]).unwrap();
        std::fs::write(dir.join("sub").join("b.tmp"), vec![0u8; 50]).unwrap();
        std::fs::write(dir.join("thumbcache_1.db"), vec![0u8; 10]).unwrap();
        let now = SystemTime::now();

        // Recién creados: con antigüedad mínima no cuentan.
        let mut w = Walk::default();
        walk(&Target { dir: dir.clone(), prefix: None, min_age: Some(DAY) }, now, false, &mut w);
        assert_eq!(w.bytes, 0);

        let mut w = Walk::default();
        walk(&Target { dir: dir.clone(), prefix: Some("thumbcache_"), min_age: None }, now, false, &mut w);
        assert_eq!(w.bytes, 10);

        let mut w = Walk::default();
        walk(&Target::all(dir.clone()), now, true, &mut w);
        assert_eq!((w.bytes, w.freed, w.files), (160, 160, 3));
        assert!(dir.exists(), "la carpeta de arriba se queda");
        assert!(!dir.join("sub").exists(), "las vacías se van");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
