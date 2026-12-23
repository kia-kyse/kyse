//! Vista previa (como Peek o Quick Look): Espacio sobre un archivo del
//! Explorador lo muestra en grande sin abrirlo. Imágenes, PDF, vídeos y lo
//! que Windows sepa enseñar en miniatura salen como imagen; los archivos de
//! texto, como texto. Esc o Espacio cierran, Intro lo abre y ← → pasan por
//! lo seleccionado.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, FILETIME, HWND, LPARAM, LRESULT, RECT, SIZE, SYSTEMTIME, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    AlphaBlend, BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateFontIndirectW, CreateSolidBrush,
    DeleteDC, DeleteObject, DrawTextW, EndPaint, FillRect, GetMonitorInfoW, GetObjectW, InvalidateRect, MonitorFromWindow, SelectObject,
    SetBkMode, SetStretchBltMode, SetTextColor, StretchBlt, AC_SRC_ALPHA, AC_SRC_OVER, BITMAP, BLENDFUNCTION,
    DT_EDITCONTROL, DT_END_ELLIPSIS, DT_EXPANDTABS, DT_LEFT, DT_NOPREFIX, DT_RIGHT, DT_SINGLELINE, DT_VCENTER,
    DT_WORDBREAK, FW_NORMAL, FW_SEMIBOLD, HALFTONE, HBITMAP, HDC, HFONT, LOGFONTW, MONITORINFO,
    MONITOR_DEFAULTTONEAREST, PAINTSTRUCT, SRCCOPY, TRANSPARENT,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SHGetFileInfoW, ShellExecuteW, SHFILEINFOW, SHGFI_TYPENAME,
    SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetForegroundWindow, GetWindowThreadProcessId,
    LoadCursorW, RegisterClassW, SetForegroundWindow, ShowWindow, IDC_ARROW, SW_SHOW, SW_SHOWNORMAL, WM_ACTIVATE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_PAINT, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
};

const BACKGROUND: COLORREF = COLORREF(0x001F_1F1F);
const HEADER: COLORREF = COLORREF(0x0029_2929);
const TEXT: COLORREF = COLORREF(0x00F2_F2F2);
const TEXT_SECONDARY: COLORREF = COLORREF(0x00A8_A8A8);
const HEADER_H: f32 = 60.0;
const PAD: f32 = 20.0;
/// De un archivo de texto se leen como mucho estos bytes.
const TEXT_BYTES: usize = 96 * 1024;
const TEXT_EXTENSIONS: &[&str] = &[
    "txt", "md", "log", "csv", "tsv", "json", "toml", "yaml", "yml", "ini", "cfg", "conf", "xml", "html", "htm", "css",
    "js", "ts", "jsx", "tsx", "rs", "py", "c", "h", "cpp", "hpp", "cs", "java", "kt", "go", "rb", "php", "sh", "bat",
    "cmd", "ps1", "sql", "lua", "swift", "vue", "svelte", "gitignore", "env", "srt",
];

enum Content {
    Image(HBITMAP),
    Text(String),
    Nothing,
}

struct Peek {
    hwnd: HWND,
    paths: Vec<PathBuf>,
    index: usize,
    content: Content,
    title: String,
    details: String,
}

impl Drop for Peek {
    fn drop(&mut self) {
        if let Content::Image(bitmap) = self.content {
            unsafe {
                let _ = DeleteObject(bitmap);
            }
        }
    }
}

thread_local! {
    static PEEK: RefCell<Option<Peek>> = const { RefCell::new(None) };
}

fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

pub fn is_open() -> bool {
    PEEK.with(|p| p.borrow().is_some())
}

/// Muestra el primero de `paths` (o cierra la vista previa si ya estaba abierta).
pub fn toggle(paths: Vec<PathBuf>) {
    if is_open() {
        close();
        return;
    }
    if paths.is_empty() {
        return;
    }
    unsafe {
        let Some(hwnd) = create() else { return };
        PEEK.with(|p| {
            *p.borrow_mut() =
                Some(Peek { hwnd, paths, index: 0, content: Content::Nothing, title: String::new(), details: String::new() })
        });
        load_current();
        let _ = ShowWindow(hwnd, SW_SHOW);
        bring_to_front(hwnd);
    }
}

pub fn close() {
    if let Some(peek) = PEEK.with(|p| p.borrow_mut().take()) {
        unsafe {
            let _ = DestroyWindow(peek.hwnd);
        }
    }
}

/// Windows solo deja pasar al frente la ventana de quien recibió la última
/// tecla: aquí la recibió el Explorador, así que se toma su turno un momento.
unsafe fn bring_to_front(hwnd: HWND) {
    use windows::Win32::System::Threading::AttachThreadInput;
    let fg = GetForegroundWindow();
    let (theirs, mine) = (GetWindowThreadProcessId(fg, None), GetCurrentThreadId());
    let attached = theirs != mine && AttachThreadInput(mine, theirs, true).as_bool();
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(hwnd);
    if attached {
        let _ = AttachThreadInput(mine, theirs, false);
    }
}

unsafe fn create() -> Option<HWND> {
    let class: PCWSTR = w!("Kyse.Peek");
    let instance = GetModuleHandleW(None).ok()?;
    let wc = WNDCLASSW {
        lpfnWndProc: Some(wndproc),
        hInstance: instance.into(),
        lpszClassName: class,
        hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
        ..Default::default()
    };
    RegisterClassW(&wc);
    // Centrada en el monitor del Explorador, hasta 1200×860 a 100 %.
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = GetMonitorInfoW(MonitorFromWindow(GetForegroundWindow(), MONITOR_DEFAULTTONEAREST), &mut info);
    let work = info.rcWork;
    let s = scale();
    let (ww, wh) = (work.right - work.left, work.bottom - work.top);
    let w = ((ww as f32 * 0.72).min(1200.0 * s)) as i32;
    let h = ((wh as f32 * 0.82).min(860.0 * s)) as i32;
    let (x, y) = (work.left + (ww - w) / 2, work.top + (wh - h) / 2);
    let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW, class, &HSTRING::from(t!("Vista previa")), WS_POPUP, x, y, w, h, None, None, instance, None).ok()?;
    let dark = BOOL::from(true);
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const BOOL as *const _, 4);
    let corner = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &corner as *const _ as *const _, 4);
    Some(hwnd)
}

/// Carga el archivo de `index`: título, datos y lo que se enseña.
unsafe fn load_current() {
    let Some((hwnd, path, position)) = PEEK.with(|p| {
        p.borrow().as_ref().map(|peek| (peek.hwnd, peek.paths[peek.index].clone(), (peek.index, peek.paths.len())))
    }) else {
        return;
    };
    let mut client = RECT::default();
    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
    let s = scale();
    let area = SIZE {
        cx: (client.right as f32 - 2.0 * PAD * s).max(64.0) as i32,
        cy: (client.bottom as f32 - (HEADER_H + 2.0 * PAD) * s).max(64.0) as i32,
    };
    let content = load_content(&path, area);
    let title = path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned());
    let mut details = describe(&path);
    if position.1 > 1 {
        details = tf!("{details}      {} de {}", position.0 + 1, position.1);
    }
    PEEK.with(|p| {
        if let Some(peek) = p.borrow_mut().as_mut() {
            peek.content = content; // la anterior se libera al soltarla
            peek.title = title;
            peek.details = details;
        }
    });
    let _ = InvalidateRect(hwnd, None, false);
}

fn is_text(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_ascii_lowercase();
    TEXT_EXTENSIONS.contains(&ext.as_str()) || TEXT_EXTENSIONS.contains(&name.trim_start_matches('.'))
}

/// Texto legible de los primeros bytes de un archivo: UTF-8, UTF-16 o, si no
/// es ninguno, la codificación de siempre de este Windows (los .txt viejos y
/// los .csv de Excel).
pub fn decode_text(bytes: &[u8]) -> String {
    let text = if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect();
        String::from_utf16_lossy(&units)
    } else {
        let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        match std::str::from_utf8(bytes) {
            Ok(text) => text.to_string(),
            // Solo falla la última letra: se cortó al leer el principio.
            Err(err) if err.error_len().is_none() => String::from_utf8_lossy(&bytes[..err.valid_up_to()]).into_owned(),
            Err(_) => from_ansi(bytes),
        }
    };
    text.replace("\r\n", "\n")
}

fn from_ansi(bytes: &[u8]) -> String {
    use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
    unsafe {
        let size = MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, None);
        let mut wide = vec![0u16; size.max(0) as usize];
        MultiByteToWideChar(CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), bytes, Some(&mut wide));
        String::from_utf16_lossy(&wide)
    }
}

unsafe fn load_content(path: &Path, area: SIZE) -> Content {
    if path.is_file() && is_text(path) {
        if let Ok(mut file) = std::fs::File::open(path) {
            use std::io::Read;
            let mut bytes = Vec::new();
            let _ = (&mut file).take(TEXT_BYTES as u64).read_to_end(&mut bytes);
            return Content::Text(decode_text(&bytes));
        }
    }
    let name = HSTRING::from(path.as_os_str());
    let Ok(factory) = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(&name, None) else {
        return Content::Nothing;
    };
    match factory.GetImage(area, SIIGBF_RESIZETOFIT).or_else(|_| factory.GetImage(area, SIIGBF_ICONONLY)) {
        Ok(bitmap) => Content::Image(bitmap),
        Err(_) => Content::Nothing,
    }
}

/// "Imagen JPEG, 2,4 MB, modificado el 20/12/2026 06:16".
fn describe(path: &Path) -> String {
    let mut parts = Vec::new();
    unsafe {
        let mut info = SHFILEINFOW::default();
        let name = HSTRING::from(path.as_os_str());
        if SHGetFileInfoW(&name, FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_TYPENAME) != 0 {
            let raw = &info.szTypeName;
            let len = raw.iter().position(|&c| c == 0).unwrap_or(raw.len());
            if len > 0 {
                parts.push(String::from_utf16_lossy(&raw[..len]));
            }
        }
    }
    if let Ok(meta) = std::fs::metadata(path) {
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(path) {
                let n = entries.count();
                parts.push(if n == 1 { t!("1 elemento").into() } else { tf!("{n} elementos") });
            }
        } else {
            parts.push(pretty_size(meta.len()));
        }
        if let Some(date) = meta.modified().ok().and_then(local_date) {
            parts.push(tf!("modificado el {date}"));
        }
    }
    parts.join(", ")
}

pub fn pretty_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1024 {
        return tf!("{bytes} bytes");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    format!("{} {}", kyse_core::i18n::decimal(value, usize::from(value < 10.0)), UNITS[unit])
}

fn local_date(time: std::time::SystemTime) -> Option<String> {
    let since = time.duration_since(std::time::UNIX_EPOCH).ok()?;
    let ticks = (since.as_secs() + 11_644_473_600) * 10_000_000 + u64::from(since.subsec_nanos() / 100);
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local) = (SYSTEMTIME::default(), SYSTEMTIME::default());
    unsafe {
        FileTimeToSystemTime(&ft, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).ok()?;
    }
    Some(short_date(&local))
}

/// Con el orden de día y mes de la región de Windows.
fn short_date(t: &SYSTEMTIME) -> String {
    use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, DATE_SHORTDATE, TIME_NOSECONDS};
    let (mut date, mut time) = ([0u16; 80], [0u16; 80]);
    let text = |buf: &[u16], n: i32| String::from_utf16_lossy(&buf[..(n - 1).max(0) as usize]);
    unsafe {
        let d = GetDateFormatEx(PCWSTR::null(), DATE_SHORTDATE, Some(t), None, Some(&mut date), None);
        let h = GetTimeFormatEx(PCWSTR::null(), TIME_NOSECONDS, Some(t), None, Some(&mut time));
        format!("{} {}", text(&date, d), text(&time, h))
    }
}

fn font(face: &str, height: i32, weight: i32) -> HFONT {
    let mut lf = LOGFONTW { lfHeight: -height, lfWeight: weight, ..Default::default() };
    for (slot, unit) in lf.lfFaceName.iter_mut().zip(face.encode_utf16()) {
        *slot = unit;
    }
    unsafe { CreateFontIndirectW(&lf) }
}

unsafe fn fill(dc: HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    let _ = DeleteObject(brush);
}

unsafe fn text(dc: HDC, s: &str, mut r: RECT, font: HFONT, color: COLORREF, flags: windows::Win32::Graphics::Gdi::DRAW_TEXT_FORMAT) {
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    let mut units: Vec<u16> = s.encode_utf16().collect();
    if !units.is_empty() {
        DrawTextW(dc, &mut units, &mut r, flags | DT_NOPREFIX);
    }
    SelectObject(dc, old);
}

/// Pinta el mapa de bits centrado en `area`, más pequeño si no cabe.
unsafe fn draw_bitmap(dc: HDC, bitmap: HBITMAP, area: RECT) {
    let mut bm = BITMAP::default();
    if GetObjectW(bitmap, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut BITMAP as *mut _)) == 0 {
        return;
    }
    let (bw, bh) = (bm.bmWidth, bm.bmHeight.abs());
    if bw <= 0 || bh <= 0 {
        return;
    }
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    let k = (aw as f32 / bw as f32).min(ah as f32 / bh as f32).min(1.0);
    let (w, h) = ((bw as f32 * k) as i32, (bh as f32 * k) as i32);
    let (x, y) = (area.left + (aw - w) / 2, area.top + (ah - h) / 2);
    // Las miniaturas de fotos no traen transparencia (alfa a 0): se copian tal cual.
    let has_alpha = bm.bmBitsPixel == 32 && !bm.bmBits.is_null() && {
        let pixels = std::slice::from_raw_parts(bm.bmBits as *const u8, (bm.bmWidthBytes * bh) as usize);
        pixels.chunks_exact(4).any(|p| p[3] != 0)
    };
    let src = CreateCompatibleDC(dc);
    let old = SelectObject(src, bitmap);
    if has_alpha {
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = AlphaBlend(dc, x, y, w, h, src, 0, 0, bw, bh, blend);
    } else {
        SetStretchBltMode(dc, HALFTONE);
        let _ = StretchBlt(dc, x, y, w, h, src, 0, 0, bw, bh, SRCCOPY);
    }
    SelectObject(src, old);
    let _ = DeleteDC(src);
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let mut client = RECT::default();
    let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(hwnd, &mut client);
    let (w, h) = (client.right, client.bottom);
    let mem = CreateCompatibleDC(dc);
    let buffer = CreateCompatibleBitmap(dc, w, h);
    let old = SelectObject(mem, buffer);
    SetBkMode(mem, TRANSPARENT);

    let s = scale();
    let (header_h, pad) = ((HEADER_H * s) as i32, (PAD * s) as i32);
    fill(mem, client, BACKGROUND);
    fill(mem, RECT { left: 0, top: 0, right: w, bottom: header_h }, HEADER);
    let title_font = font("Segoe UI", (15.0 * s) as i32, FW_SEMIBOLD.0 as i32);
    let small_font = font("Segoe UI", (12.5 * s) as i32, FW_NORMAL.0 as i32);
    let mono_font = font("Cascadia Mono", (13.5 * s) as i32, FW_NORMAL.0 as i32);
    let hint_w = (260.0 * s) as i32;
    PEEK.with(|p| {
        let p = p.borrow();
        let Some(peek) = p.as_ref() else { return };
        let mid = header_h / 2;
        text(mem, &peek.title, RECT { left: pad, top: (8.0 * s) as i32, right: w - pad - hint_w, bottom: mid + (2.0 * s) as i32 }, title_font, TEXT, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        text(mem, &peek.details, RECT { left: pad, top: mid, right: w - pad - hint_w, bottom: header_h - (8.0 * s) as i32 }, small_font, TEXT_SECONDARY, DT_LEFT | DT_SINGLELINE | DT_VCENTER | DT_END_ELLIPSIS);
        let hint = if peek.paths.len() > 1 { t!("← → cambiar   Intro abrir   Esc cerrar") } else { t!("Intro abrir   Esc cerrar") };
        text(mem, hint, RECT { left: w - pad - hint_w, top: 0, right: w - pad, bottom: header_h }, small_font, TEXT_SECONDARY, DT_RIGHT | DT_SINGLELINE | DT_VCENTER);
        let body = RECT { left: pad, top: header_h + pad, right: w - pad, bottom: h - pad };
        match &peek.content {
            Content::Image(bitmap) => draw_bitmap(mem, *bitmap, body),
            Content::Text(t) if t.trim().is_empty() => {
                text(mem, t!("El archivo está vacío"), body, small_font, TEXT_SECONDARY, DT_LEFT | DT_WORDBREAK);
            }
            Content::Text(t) => text(mem, t, body, mono_font, TEXT, DT_LEFT | DT_WORDBREAK | DT_EXPANDTABS | DT_EDITCONTROL),
            Content::Nothing => text(mem, t!("No hay vista previa para este archivo"), body, small_font, TEXT_SECONDARY, DT_LEFT | DT_WORDBREAK),
        }
    });
    for f in [title_font, small_font, mono_font] {
        let _ = DeleteObject(f);
    }
    let _ = BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    let _ = DeleteObject(buffer);
    let _ = DeleteDC(mem);
    let _ = EndPaint(hwnd, &ps);
}

unsafe fn step(forward: bool) {
    let moved = PEEK.with(|p| {
        let mut p = p.borrow_mut();
        let Some(peek) = p.as_mut() else { return false };
        let n = peek.paths.len();
        if n < 2 {
            return false;
        }
        peek.index = if forward { (peek.index + 1) % n } else { (peek.index + n - 1) % n };
        true
    });
    if moved {
        load_current();
    }
}

unsafe fn open_current() {
    let path = PEEK.with(|p| p.borrow().as_ref().map(|peek| peek.paths[peek.index].clone()));
    close();
    if let Some(path) = path {
        let file = HSTRING::from(path.as_os_str());
        ShellExecuteW(None, w!("open"), &file, None, None, SW_SHOWNORMAL);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 || vk == VK_SPACE.0 {
                close();
            } else if vk == VK_RETURN.0 {
                open_current();
            } else if vk == VK_RIGHT.0 || vk == VK_DOWN.0 {
                step(true);
            } else if vk == VK_LEFT.0 || vk == VK_UP.0 {
                step(false);
            }
            LRESULT(0)
        }
        // Al pulsar fuera se cierra, como un menú.
        WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
            if PEEK.with(|p| p.borrow().as_ref().is_some_and(|peek| peek.hwnd == hwnd)) {
                close();
            }
            LRESULT(0)
        }
        WM_DESTROY => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_in_any_encoding() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFhola\r\nmundo"), "hola\nmundo");
        assert_eq!(decode_text(&[0xFF, 0xFE, b'o', 0, b'k', 0]), "ok");
        assert_eq!(decode_text(&[0xFE, 0xFF, 0, b'o', 0, b'k']), "ok");
        assert_eq!(decode_text("año ñ".as_bytes().split_last().unwrap().1), "año ", "cortado a mitad de una letra");
        // Un .txt antiguo: ni una letra perdida (cuál es depende de Windows).
        assert!(!decode_text(b"a\xF1o 1").contains('\u{fffd}'));
        assert!(is_text(Path::new("C:/a/notas.MD")));
        assert!(is_text(Path::new("C:/a/.gitignore")));
        assert!(!is_text(Path::new("C:/a/foto.jpg")));
    }

    #[test]
    fn dates_follow_the_region() {
        let text = short_date(&SYSTEMTIME { wYear: 2026, wMonth: 12, wDay: 20, wHour: 6, wMinute: 16, ..Default::default() });
        assert!(text.contains("20") && text.contains("12") && text.contains("16") && !text.contains('\0'), "{text:?}");
    }

    #[test]
    fn sizes_read_like_explorer() {
        assert_eq!(pretty_size(512), "512 bytes");
        assert_eq!(pretty_size(2_500_000), "2,4 MB");
        assert_eq!(pretty_size(50 * 1024), "50 KB");
    }
}
