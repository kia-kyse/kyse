//! El icono verdadero de cada app, donde se enseñe una: Desinstalar,
//! Actualizaciones, Rendimiento, los procesos, los avisos…
//!
//! Sacarlo del disco tarda, así que se hace en un hilo y solo para lo que se
//! ve: quien dibuja pide el icono en cada fotograma y, cuando llega, se
//! vuelve a dibujar.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHDefExtractIconW, SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, PostMessageW, HICON};

use crate::dock::{apps, icons};
use crate::gfx::{Painter, Rect};

/// De dónde sacar el icono de una app.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum IconSource {
    /// Un .exe, un .ico, un acceso directo o `shell:AppsFolder\…`.
    File(String),
    /// Uno de los iconos que lleva dentro un archivo.
    Inside(String, i32),
    /// La app de una ventana.
    Window(isize),
    Process(u32),
    /// El programa que se llama así (`"chrome"`): abierto, o conocido por Windows.
    Program(String),
    /// La app del menú Inicio con ese nombre.
    Named(String),
    /// El programa de una carpeta que más se parece a ese nombre.
    Folder(String, String),
    /// El que guardó Windows Installer, por el código `{…}` del producto.
    Msi(String),
}

/// Varios sitios donde mirar, del mejor al peor.
pub type AppIcon = Arc<[IconSource]>;

pub(crate) const WM_APP_ICONS: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 11;

type Pixels = Option<(Arc<[u8]>, u32)>;

enum Slot {
    Waiting,
    Ready(Pixels),
}

struct Store {
    tx: Sender<(AppIcon, u32)>,
    rx: Receiver<(AppIcon, u32, Pixels)>,
    slots: HashMap<(AppIcon, u32), Slot>,
}

thread_local! {
    static STORE: RefCell<Option<Store>> = const { RefCell::new(None) };
}

/// Hay un mensaje en camino: que cada icono no mande el suyo.
static TOLD: AtomicBool = AtomicBool::new(false);

/// Arranca el hilo. `hwnd` recibe `WM_APP_ICONS` cuando llegan iconos.
pub(crate) fn start(hwnd: HWND) {
    let (tx, requests) = mpsc::channel::<(AppIcon, u32)>();
    let (done, rx) = mpsc::channel();
    let target = hwnd.0 as isize;
    let _ = std::thread::Builder::new().name("iconos".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut finder = Finder::default();
        for (icon, side) in requests {
            let pixels = finder.load(&icon, side);
            if done.send((icon, side, pixels)).is_err() {
                break;
            }
            if !TOLD.swap(true, Ordering::AcqRel) {
                unsafe {
                    let _ = PostMessageW(HWND(target as _), WM_APP_ICONS, WPARAM(0), LPARAM(0));
                }
            }
        }
    });
    STORE.with_borrow_mut(|s| *s = Some(Store { tx, rx, slots: HashMap::new() }));
}

/// Los que llegaron ya se pueden dibujar.
pub(crate) fn arrived() {
    TOLD.store(false, Ordering::Release);
    STORE.with_borrow_mut(|store| {
        let Some(store) = store else { return };
        while let Ok((icon, side, pixels)) = store.rx.try_recv() {
            store.slots.insert((icon, side), Slot::Ready(pixels));
        }
    });
}

/// Dibuja el icono en `r`. `false`: no tiene, y toca dibujar otra cosa. Si
/// aún no llegó, se deja el hueco.
pub(crate) fn draw(p: &Painter, icon: &AppIcon, r: Rect, opacity: f32) -> bool {
    if icon.is_empty() {
        return false;
    }
    let side = p.pixels(r.right - r.left).clamp(16, 256);
    let found = STORE.with_borrow_mut(|store| {
        let store = store.as_mut()?;
        // Una lista larga recorrida entera no se queda para siempre.
        if store.slots.len() > 600 {
            store.slots.retain(|_, slot| matches!(slot, Slot::Waiting));
        }
        match store.slots.get(&(icon.clone(), side)) {
            Some(Slot::Ready(pixels)) => Some(Some(pixels.clone())),
            Some(Slot::Waiting) => Some(None),
            None => {
                store.tx.send((icon.clone(), side)).ok()?;
                store.slots.insert((icon.clone(), side), Slot::Waiting);
                Some(None)
            }
        }
    });
    match found {
        Some(Some(Some((pixels, side)))) => {
            if let Some(bitmap) = p.create_bitmap(&pixels, side) {
                p.bitmap(&bitmap, r, opacity);
            }
            true
        }
        // Todavía en camino.
        Some(None) => true,
        Some(Some(None)) | None => false,
    }
}

// ---------------------------------------------------------------------------
// En el hilo

/// Una app del menú Inicio.
#[derive(Debug, Clone)]
pub struct StartApp {
    pub name: String,
    /// El nombre, sin tildes y en minúsculas.
    pub key: String,
    /// `shell:AppsFolder\…`
    pub path: String,
}

#[derive(Default)]
struct Finder {
    start: Option<(Instant, Vec<StartApp>)>,
}

impl Finder {
    fn load(&mut self, icon: &AppIcon, side: u32) -> Pixels {
        icon.iter().find_map(|source| self.pixels(source, side)).map(|(pixels, side)| (pixels.into(), side))
    }

    fn pixels(&mut self, source: &IconSource, side: u32) -> Option<(Vec<u8>, u32)> {
        match source {
            IconSource::File(path) => file(path, side),
            IconSource::Inside(path, index) => inside(path, *index, side),
            IconSource::Window(hwnd) => {
                let (_, aumid, exe) = apps::identify(HWND(*hwnd as _));
                aumid.and_then(|a| file(&format!("{}{a}", apps::APPS_FOLDER), side)).or_else(|| file(&exe?, side))
            }
            IconSource::Process(pid) => process(*pid, side),
            IconSource::Program(stem) => {
                if let Some(found) = running(stem).and_then(|pid| process(pid, side)) {
                    return Some(found);
                }
                let known = app_path(stem).and_then(|path| file(&path, side));
                known.or_else(|| self.named(stem, side))
            }
            IconSource::Named(name) => self.named(name, side),
            IconSource::Msi(code) => product_icon(code).and_then(|(path, index)| inside(&path, index, side)),
            IconSource::Folder(folder, name) => file(&main_program(Path::new(folder), name)?, side),
        }
    }

    fn named(&mut self, name: &str, side: u32) -> Option<(Vec<u8>, u32)> {
        if self.start.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(300)) {
            self.start = Some((Instant::now(), start_apps()));
        }
        let (_, list) = self.start.as_ref()?;
        file(&closest(list, name)?.path, side)
    }
}

fn file(path: &str, side: u32) -> Option<(Vec<u8>, u32)> {
    // Una ruta que no existe daría el icono de «archivo desconocido».
    if !path.starts_with("shell:") && !Path::new(path).is_file() {
        return None;
    }
    icons::pixels(path, side)
}

fn inside(path: &str, index: i32, side: u32) -> Option<(Vec<u8>, u32)> {
    // Un .ico solo tiene uno, y del primero de un .exe se encarga Windows.
    if index == 0 && !path.to_lowercase().ends_with(".dll") {
        return file(path, side);
    }
    unsafe {
        let mut icon = HICON::default();
        // `S_FALSE` si no lo hay: el icono se queda sin asignar.
        let done = SHDefExtractIconW(&HSTRING::from(path), index, 0, Some(&mut icon), None, side);
        if done.is_err() || icon.is_invalid() {
            return None;
        }
        let found = icons::icon_pixels(icon);
        let _ = DestroyIcon(icon);
        found
    }
}

/// El icono que Windows Installer enseña en «Agregar o quitar programas».
fn product_icon(code: &str) -> Option<(String, i32)> {
    use windows::Win32::System::ApplicationInstallationAndServicing::{MsiGetProductInfoW, INSTALLPROPERTY_PRODUCTICON};
    use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
    let mut text = [0u16; 1024];
    let mut len = text.len() as u32;
    let read = unsafe { MsiGetProductInfoW(&HSTRING::from(code), INSTALLPROPERTY_PRODUCTICON, PWSTR(text.as_mut_ptr()), Some(&mut len)) };
    if read != 0 || len == 0 {
        return None;
    }
    // Los instalados para un solo usuario empiezan por «%APPDATA%».
    let mut full = [0u16; 1024];
    let len = unsafe { ExpandEnvironmentStringsW(PCWSTR(text.as_ptr()), Some(&mut full)) } as usize;
    let place = String::from_utf16_lossy(full.get(..len.checked_sub(1)?)?);
    match place.rsplit_once(',').map(|(path, n)| (path, n.trim().parse())) {
        Some((path, Ok(index))) => Some((path.to_string(), index)),
        _ => Some((place, 0)),
    }
}

fn process(pid: u32, side: u32) -> Option<(Vec<u8>, u32)> {
    // Las de la Tienda llevan el icono en su paquete, no en el .exe.
    package_app(pid).and_then(|a| file(&format!("{}{a}", apps::APPS_FOLDER), side)).or_else(|| file(&apps::program_path(pid)?, side))
}

fn package_app(pid: u32) -> Option<String> {
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut text = [0u16; 256];
        let mut len = text.len() as u32;
        let found = GetApplicationUserModelId(process, &mut len, PWSTR(text.as_mut_ptr())).is_ok();
        let _ = CloseHandle(process);
        (found && len > 1).then(|| String::from_utf16_lossy(&text[..len as usize - 1]))
    }
}

/// Un proceso abierto de ese programa.
fn running(stem: &str) -> Option<u32> {
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = None;
        let mut more = Process32FirstW(all, &mut entry).is_ok();
        while more && found.is_none() {
            let len = entry.szExeFile.iter().position(|c| *c == 0).unwrap_or(entry.szExeFile.len());
            let exe = String::from_utf16_lossy(&entry.szExeFile[..len]);
            let name = exe.rsplit_once('.').map_or(exe.as_str(), |(n, _)| n);
            found = name.eq_ignore_ascii_case(stem).then_some(entry.th32ProcessID);
            more = Process32NextW(all, &mut entry).is_ok();
        }
        let _ = CloseHandle(all);
        found
    }
}

/// Dónde está un programa que Windows conoce por su nombre (`App Paths`).
fn app_path(stem: &str) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let key = HSTRING::from(format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{stem}.exe"));
    [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| unsafe {
        let mut text = [0u16; 1024];
        let mut size = std::mem::size_of_val(&text) as u32;
        let read = RegGetValueW(root, &key, None, RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size));
        let len = text.iter().position(|c| *c == 0)?;
        (read.is_ok() && len > 0).then(|| String::from_utf16_lossy(&text[..len]).trim_matches('"').to_string())
    })
}

/// El programa principal de una carpeta (o de su `app-1.2.3`, como instalan
/// Discord o Slack): el que se llama como la app o, si no, el único que hay.
fn main_program(folder: &Path, name: &str) -> Option<String> {
    let list = |dir: &Path| -> Vec<std::path::PathBuf> { std::fs::read_dir(dir).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default() };
    let here = list(folder);
    let inner = here.iter().filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("app-"))).max().map(|p| list(p)).unwrap_or_default();
    let programs: Vec<(String, &std::path::PathBuf)> = here
        .iter()
        .chain(&inner)
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")))
        .map(|p| (letters(&p.file_stem().unwrap_or_default().to_string_lossy()), p))
        .filter(|(stem, _)| !["unins", "setup", "update", "crash", "helper", "install"].iter().any(|w| stem.contains(w)))
        .collect();
    let wanted = letters(name);
    let same = programs.iter().find(|(stem, _)| *stem == wanted);
    let near = || programs.iter().find(|(stem, _)| stem.len() > 2 && (wanted.contains(stem.as_str()) || stem.contains(&wanted)));
    let only = || programs.first().filter(|_| programs.len() == 1);
    same.or_else(near).or_else(only).map(|(_, p)| p.display().to_string())
}

/// Solo letras y números, sin tildes ni mayúsculas.
fn letters(text: &str) -> String {
    crate::fold(text).chars().filter(|c| c.is_alphanumeric()).collect()
}

/// La app que se llama así, o la que empieza así: «Mozilla Firefox (x64
/// es-ES)» es «Firefox», y winget corta los nombres largos con «…».
fn closest<'a>(list: &'a [StartApp], name: &str) -> Option<&'a StartApp> {
    let cut = name.split(" (").next().unwrap_or(name).trim_end_matches('…').trim();
    let wanted = letters(cut);
    if wanted.len() < 3 {
        return list.iter().find(|a| letters(&a.name) == wanted);
    }
    let same = list.iter().find(|a| letters(&a.name) == wanted);
    let longer = || list.iter().filter(|a| letters(&a.name).starts_with(&wanted)).min_by_key(|a| a.name.len());
    // «Mozilla Firefox» dice «Firefox» como palabra suelta; «Notas» no es «Notas de versión».
    let words: Vec<String> = cut.split_whitespace().map(letters).collect();
    let inside = || {
        let whole = |a: &&StartApp| {
            let own: Vec<String> = a.name.split_whitespace().map(letters).collect();
            own.iter().map(String::len).sum::<usize>() > 3 && words.windows(own.len().max(1)).any(|w| w == own)
        };
        list.iter().filter(whole).max_by_key(|a| a.name.len())
    };
    same.or_else(longer).or_else(inside)
}

/// Las apps del menú Inicio, sin desinstaladores ni enlaces web. Lee del
/// Explorador: en un hilo aparte y con COM iniciado.
pub fn start_apps() -> Vec<StartApp> {
    let mut out: Vec<StartApp> = Vec::new();
    unsafe {
        let Ok(folder) = SHGetKnownFolderItem::<_, IShellItem>(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) else { return out };
        let Ok(list) = folder.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return out };
        loop {
            let mut item = [None::<IShellItem>];
            if list.Next(&mut item, None).is_err() {
                break;
            }
            let Some(item) = item[0].take() else { break };
            let (Some(name), Some(id)) = (display_name(&item, SIGDN_NORMALDISPLAY), display_name(&item, SIGDN_PARENTRELATIVEPARSING)) else { continue };
            let key = crate::fold(&name);
            let junk = ["uninstall", "desinstal"].iter().any(|w| key.contains(w)) || id.starts_with("http");
            if !junk && !out.iter().any(|a| a.key == key) {
                out.push(StartApp { name, key, path: format!("{}{id}", apps::APPS_FOLDER) });
            }
        }
    }
    out
}

unsafe fn display_name(item: &IShellItem, form: SIGDN) -> Option<String> {
    let name: PWSTR = item.GetDisplayName(form).ok()?;
    let text = name.to_string().ok();
    CoTaskMemFree(Some(name.0 as *const _));
    text.filter(|t| !t.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_find_their_app() {
        let list: Vec<StartApp> = ["Firefox", "Visual Studio Code", "Visual Studio 2022", "Steam", "Git GUI", "Paint"]
            .iter()
            .map(|n| StartApp { name: n.to_string(), key: crate::fold(n), path: String::new() })
            .collect();
        let find = |name: &str| closest(&list, name).map(|a| a.name.as_str());
        assert_eq!(find("steam"), Some("Steam"));
        assert_eq!(find("Mozilla Firefox (x64 es-ES)"), Some("Firefox"));
        assert_eq!(find("Microsoft Visual Studio Code (User)"), Some("Visual Studio Code"));
        assert_eq!(find("Visual Studio Co…"), Some("Visual Studio Code"));
        assert_eq!(find("Git"), Some("Git GUI"));
        for other in ["Windows SDK", "Steamworks Common", "Paintings", ""] {
            assert_eq!(find(other), None, "{other}");
        }
    }

    #[test]
    fn the_main_program_of_a_folder() {
        let dir = std::env::temp_dir().join(format!("kyse-iconos-{}", std::process::id()));
        let inner = dir.join("app-1.0.2");
        std::fs::create_dir_all(&inner).unwrap();
        for f in [dir.join("Update.exe"), dir.join("unins000.exe"), inner.join("Discord.exe"), inner.join("otra cosa.exe")] {
            std::fs::write(f, "").unwrap();
        }
        let found = main_program(&dir, "Discord");
        let none = main_program(&dir, "Slack");
        let _ = std::fs::remove_dir_all(&dir);
        assert!(found.is_some_and(|p| p.ends_with("Discord.exe")));
        assert_eq!(none, None, "con varios, mejor ninguno que uno cualquiera");
    }

    /// Los iconos de verdad de este PC.
    #[test]
    fn windows_programs_have_an_icon() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut finder = Finder::default();
        let windir = std::env::var("WINDIR").unwrap();
        let explorer = finder.load(&[IconSource::File(format!(r"{windir}\explorer.exe"))].into(), 32);
        assert!(explorer.is_some_and(|(px, side)| side == 32 && px.len() == 32 * 32 * 4 && px.iter().any(|b| *b != 0)));
        // El segundo sitio vale si el primero no tiene nada.
        let second = [IconSource::File(r"C:\no\existe.exe".into()), IconSource::Inside(format!(r"{windir}\System32\shell32.dll"), 4)];
        assert!(finder.load(&second.into(), 32).is_some());
        assert!(finder.load(&[IconSource::File(r"C:\no\existe.exe".into())].into(), 32).is_none());
        assert!(finder.load(&[IconSource::Process(std::process::id())].into(), 32).is_some());
    }
}
