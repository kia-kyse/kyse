//! Iconos y nombres del Dock, en un hilo aparte: el Explorador tarda unos
//! milisegundos por icono y la interfaz no debe esperar. Cada icono se pide
//! una sola vez y al tamaño justo (el máximo de la ampliación).

use std::sync::mpsc::{self, Receiver, Sender};

use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{IShellItem, IShellItemImageFactory, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY, SIIGBF_ICONONLY};
use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, PostMessageW, HICON, ICONINFO};

use super::apps::{self, AppId};

/// «Aún no lo tengo» (no viene en la librería).
const E_PENDING: windows::core::HRESULT = windows::core::HRESULT(0x8000_000A_u32 as i32);

pub struct Request {
    /// Con qué se identifica la respuesta.
    pub key: String,
    /// Ruta, acceso directo o `shell:AppsFolder\…`.
    pub path: String,
    /// Si `path` no se encuentra, esto.
    pub fallback: Option<String>,
    /// Lado del icono en píxeles.
    pub size: u32,
}

pub struct Loaded {
    pub key: String,
    pub name: String,
    pub id: AppId,
    /// Valió `fallback`: se abre con esto.
    pub open: Option<String>,
    /// Píxeles BGRA premultiplicados y su lado.
    pub icon: Option<(Vec<u8>, u32)>,
}

pub struct Loader {
    tx: Sender<Request>,
    pub rx: Receiver<Loaded>,
}

impl Loader {
    /// Arranca el hilo. Al soltar el `Loader` el hilo termina solo.
    pub fn new(hwnd: HWND, wake: u32) -> Self {
        let (tx, requests) = mpsc::channel::<Request>();
        let (done, rx) = mpsc::channel();
        let target = hwnd.0 as isize;
        let _ = std::thread::Builder::new().name("dock-iconos".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            for req in requests {
                let loaded = load(req);
                if done.send(loaded).is_err() {
                    break;
                }
                unsafe {
                    let _ = PostMessageW(HWND(target as _), wake, WPARAM(0), LPARAM(0));
                }
            }
        });
        Self { tx, rx }
    }

    pub fn request(&self, req: Request) {
        let _ = self.tx.send(req);
    }
}

fn load(req: Request) -> Loaded {
    let find = |path: &str| -> Option<IShellItem> { unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None).ok() } };
    let mut item = find(&req.path);
    let mut open = None;
    if let (None, Some(other)) = (&item, req.fallback) {
        item = find(&other);
        open = item.is_some().then_some(other);
    }
    let path = open.as_ref().unwrap_or(&req.path);
    let id = apps::identify_path(path);
    let name = name_for(path, item.as_ref());
    let icon = item.as_ref().and_then(|item| image(item, req.size));
    Loaded { key: req.key, name, id, open, icon }
}

/// Los píxeles del icono de una ruta, y su lado.
pub fn pixels(path: &str, size: u32) -> Option<(Vec<u8>, u32)> {
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()? };
    image(&item, size)
}

fn name_for(path: &str, item: Option<&IShellItem>) -> String {
    let lower = path.to_lowercase();
    if lower.ends_with(".exe") {
        if let Some(desc) = apps::exe_description(path) {
            return desc;
        }
    }
    if let Some(item) = item {
        unsafe {
            if let Ok(name) = item.GetDisplayName(SIGDN_NORMALDISPLAY) {
                let text = name.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(name.0 as *const _));
                // Los accesos directos a veces conservan la extensión.
                let text = text.strip_suffix(".lnk").unwrap_or(&text).to_string();
                if !text.is_empty() {
                    return text;
                }
            }
        }
    }
    apps::file_name(path)
}

fn image(item: &IShellItem, size: u32) -> Option<(Vec<u8>, u32)> {
    unsafe {
        let factory: IShellItemImageFactory = item.cast().ok()?;
        let side = size as i32;
        // Si otro hilo está sacando el mismo icono, el Explorador contesta que
        // aún no lo tiene: se le vuelve a pedir durante medio segundo.
        let bitmap = (0..25).find_map(|_| match factory.GetImage(SIZE { cx: side, cy: side }, SIIGBF_ICONONLY) {
            Err(err) if err.code() == E_PENDING => {
                std::thread::sleep(std::time::Duration::from_millis(20));
                None
            }
            other => Some(other.ok()),
        })??;
        let pixels = read_bitmap(bitmap);
        let _ = DeleteObject(bitmap);
        pixels
    }
}

/// Los píxeles de un icono ya cargado.
pub(crate) unsafe fn icon_pixels(icon: HICON) -> Option<(Vec<u8>, u32)> {
    let mut info = ICONINFO::default();
    GetIconInfo(icon, &mut info).ok()?;
    let found = (!info.hbmColor.is_invalid()).then(|| read_bitmap(info.hbmColor)).flatten();
    for bitmap in [info.hbmColor, info.hbmMask] {
        if !bitmap.is_invalid() {
            let _ = DeleteObject(bitmap);
        }
    }
    found
}

/// Píxeles BGRA de arriba abajo, premultiplicados (como los quiere Direct2D).
unsafe fn read_bitmap(bitmap: HBITMAP) -> Option<(Vec<u8>, u32)> {
    let mut info = BITMAP::default();
    if GetObjectW(bitmap, std::mem::size_of::<BITMAP>() as i32, Some(&mut info as *mut BITMAP as *mut _)) == 0 {
        return None;
    }
    let (w, h) = (info.bmWidth, info.bmHeight.abs());
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut header = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let lines = GetDIBits(dc, bitmap, 0, h as u32, Some(pixels.as_mut_ptr().cast()), &mut header, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    if lines == 0 {
        return None;
    }
    // Sin canal alfa (iconos antiguos): opacos.
    if pixels.as_chunks::<4>().0.iter().all(|px| px[3] == 0) {
        for px in pixels.as_chunks_mut::<4>().0 {
            px[3] = 255;
        }
    }
    // El Explorador a veces lo da sin premultiplicar: se nota porque algún
    // color supera a su alfa.
    if pixels.as_chunks::<4>().0.iter().any(|px| px[0] > px[3] || px[1] > px[3] || px[2] > px[3]) {
        for px in pixels.as_chunks_mut::<4>().0 {
            let a = px[3] as u16;
            for c in &mut px[..3] {
                *c = (*c as u16 * a / 255) as u8;
            }
        }
    }
    // Cuadrado (el Dock los dibuja así); si no lo es, se recorta al centro.
    let side = w.min(h);
    if w != h {
        let (ox, oy) = ((w - side) / 2, (h - side) / 2);
        let mut square = Vec::with_capacity((side * side * 4) as usize);
        for y in oy..oy + side {
            let row = ((y * w + ox) * 4) as usize;
            square.extend_from_slice(&pixels[row..row + (side * 4) as usize]);
        }
        pixels = square;
    }
    Some((pixels, side as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_threads_can_ask_for_the_same_icon() {
        let exe = format!(r"{}\System32\notepad.exe", std::env::var("WINDIR").unwrap());
        let ask = |exe: String| {
            std::thread::spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                pixels(&exe, 48).is_some()
            })
        };
        let all: Vec<_> = (0..6).map(|_| ask(exe.clone())).collect();
        assert!(all.into_iter().all(|t| t.join().unwrap()));
    }

    #[test]
    fn an_app_without_a_shortcut_uses_its_exe() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let exe = format!(r"{}\explorer.exe", std::env::var("WINDIR").unwrap());
        let ask = |path: String, fallback| load(Request { key: "k".into(), path, fallback, size: 32 });
        let got = ask(format!("{}Kyse.No.Existe", apps::APPS_FOLDER), Some(exe.clone()));
        assert_eq!(got.open.as_deref(), Some(exe.as_str()));
        assert!(got.icon.is_some() && !got.name.is_empty());
        // La que sí se encuentra no cambia.
        assert_eq!(ask(exe.clone(), Some("otra".into())).open, None);
    }
}
