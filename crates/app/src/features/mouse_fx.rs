//! Efectos del puntero, en ventanas por capas que dejan pasar los clics:
//! - Encontrar el ratón: la pantalla se oscurece salvo un círculo que se
//!   cierra sobre el puntero.
//! - Resaltar clics: un círculo bajo el puntero mientras se pulsa un botón
//!   (amarillo el izquierdo, azul el derecho), que se apaga al soltar.

use std::cell::RefCell;
use std::time::Instant;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreateSolidBrush, DeleteDC, DeleteObject,
    Ellipse, EndPaint, FillRect, GetStockObject, InvalidateRect, SelectObject, HBITMAP, HDC, HGDIOBJ, NULL_PEN,
    PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, KillTimer, RegisterClassW, SetLayeredWindowAttributes,
    SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    SW_HIDE, WM_PAINT, WM_TIMER, WNDCLASSW, WNDPROC, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::overlay;

/// Lo que se pinta en este color es transparente.
const KEY: COLORREF = COLORREF(0x00FF_00FF);
const SPOT_ALPHA: f32 = 170.0;
/// El círculo se cierra en este tiempo, se queda y luego se desvanece.
const SPOT_CLOSE_MS: f32 = 380.0;
const SPOT_HOLD_MS: f32 = 1100.0;
const SPOT_FADE_MS: f32 = 260.0;
const HIGHLIGHT_ALPHA: f32 = 150.0;
const HIGHLIGHT_FADE_MS: f32 = 320.0;
const FRAME_MS: u32 = 15;

fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

unsafe fn layered_window(class: PCWSTR, proc: WNDPROC, r: RECT) -> Option<HWND> {
    let instance = GetModuleHandleW(None).ok()?;
    let wc = WNDCLASSW { lpfnWndProc: proc, hInstance: instance.into(), lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc);
    let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let hwnd = CreateWindowExW(ex, class, w!("Kyse"), WS_POPUP, r.left, r.top, r.right - r.left, r.bottom - r.top, None, None, instance, None).ok()?;
    let _ = SetLayeredWindowAttributes(hwnd, KEY, 0, LWA_COLORKEY | LWA_ALPHA);
    Some(hwnd)
}

unsafe fn fill(dc: HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    let _ = DeleteObject(brush);
}

unsafe fn circle(dc: HDC, cx: i32, cy: i32, radius: i32, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, GetStockObject(NULL_PEN));
    let _ = Ellipse(dc, cx - radius, cy - radius, cx + radius + 1, cy + radius + 1);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    let _ = DeleteObject(brush);
}

/// Memoria donde se pinta cada fotograma antes de pasarlo a la ventana.
struct Buffer {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
}

impl Buffer {
    unsafe fn new(like: HDC, w: i32, h: i32) -> Self {
        let dc = CreateCompatibleDC(like);
        let bitmap = CreateCompatibleBitmap(like, w, h);
        let old = SelectObject(dc, bitmap);
        Self { dc, bitmap, old }
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

// ---------------------------------------------------------------------------
// Encontrar el ratón

struct Spot {
    origin: POINT,
    size: (i32, i32),
    started: Instant,
    buffer: Option<Buffer>,
}

thread_local! {
    static SPOT: RefCell<Option<Spot>> = const { RefCell::new(None) };
    static MARK: RefCell<Option<Mark>> = const { RefCell::new(None) };
}

/// Oscurece la pantalla y cierra un círculo sobre el puntero.
pub fn find_mouse() {
    let restarted = SPOT.with(|s| {
        if let Some(s) = s.borrow_mut().as_mut() {
            s.started = Instant::now();
            return true;
        }
        false
    });
    if restarted {
        return;
    }
    let r = overlay::virtual_screen();
    unsafe {
        let Some(hwnd) = layered_window(w!("Kyse.FindMouse"), Some(spot_proc), r) else { return };
        SPOT.with(|s| {
            *s.borrow_mut() = Some(Spot {
                origin: POINT { x: r.left, y: r.top },
                size: (r.right - r.left, r.bottom - r.top),
                started: Instant::now(),
                buffer: None,
            })
        });
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOMOVE | SWP_NOSIZE);
        SetTimer(hwnd, 1, FRAME_MS, None);
        spot_frame(hwnd);
    }
}

/// Avanza la animación: alfa de la ventana y repintado.
unsafe fn spot_frame(hwnd: HWND) {
    let t = SPOT.with(|s| s.borrow().as_ref().map(|s| s.started.elapsed().as_secs_f32() * 1000.0));
    let Some(t) = t else { return };
    if t >= SPOT_HOLD_MS + SPOT_FADE_MS {
        let _ = KillTimer(hwnd, 1);
        SPOT.with(|s| s.borrow_mut().take());
        let _ = DestroyWindow(hwnd);
        return;
    }
    let fade = if t > SPOT_HOLD_MS { 1.0 - (t - SPOT_HOLD_MS) / SPOT_FADE_MS } else { (t / 120.0).min(1.0) };
    let _ = SetLayeredWindowAttributes(hwnd, KEY, (SPOT_ALPHA * fade) as u8, LWA_COLORKEY | LWA_ALPHA);
    let _ = InvalidateRect(hwnd, None, false);
}

unsafe fn spot_paint(dc: HDC) {
    SPOT.with(|s| {
        let mut s = s.borrow_mut();
        let Some(s) = s.as_mut() else { return };
        let (w, h) = s.size;
        let buffer = s.buffer.get_or_insert_with(|| Buffer::new(dc, w, h));
        let t = s.started.elapsed().as_secs_f32() * 1000.0;
        // De grande a pequeño, frenando al final.
        let k = (t / SPOT_CLOSE_MS).min(1.0);
        let ease = 1.0 - (1.0 - k).powi(3);
        let small = 70.0 * scale();
        let radius = (small + (600.0 * scale() - small) * (1.0 - ease)) as i32;
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let (x, y) = (p.x - s.origin.x, p.y - s.origin.y);
        fill(buffer.dc, RECT { left: 0, top: 0, right: w, bottom: h }, COLORREF(0));
        circle(buffer.dc, x, y, radius + (6.0 * scale()) as i32, COLORREF(0x00C0_C0C0));
        circle(buffer.dc, x, y, radius, KEY);
        let _ = BitBlt(dc, 0, 0, w, h, buffer.dc, 0, 0, SRCCOPY);
    });
}

unsafe extern "system" fn spot_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            spot_frame(hwnd);
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            spot_paint(dc);
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------------------
// Resaltar clics

struct Mark {
    hwnd: HWND,
    radius: i32,
    color: COLORREF,
    /// Botón soltado en este momento (empieza a desvanecerse).
    released: Option<Instant>,
}

/// Botón pulsado (`right`: el derecho) en `pt`, en coordenadas de pantalla.
pub fn click_down(pt: POINT, right: bool) {
    let color = if right { COLORREF(0x00F6_823B) } else { COLORREF(0x0000_D4FF) };
    let radius = (26.0 * scale()) as i32;
    let created = MARK.with(|m| m.borrow().is_some());
    if !created {
        let r = RECT { left: 0, top: 0, right: radius * 2 + 2, bottom: radius * 2 + 2 };
        let Some(hwnd) = (unsafe { layered_window(w!("Kyse.ClickMark"), Some(mark_proc), r) }) else { return };
        MARK.with(|m| *m.borrow_mut() = Some(Mark { hwnd, radius, color, released: None }));
    }
    let hwnd = MARK.with(|m| {
        let mut m = m.borrow_mut();
        let m = m.as_mut()?;
        m.color = color;
        m.radius = radius;
        m.released = None;
        Some(m.hwnd)
    });
    let Some(hwnd) = hwnd else { return };
    unsafe {
        let _ = KillTimer(hwnd, 1);
        let _ = SetLayeredWindowAttributes(hwnd, KEY, HIGHLIGHT_ALPHA as u8, LWA_COLORKEY | LWA_ALPHA);
        let _ = InvalidateRect(hwnd, None, false);
    }
    click_move(pt);
}

/// El puntero se mueve con el botón pulsado: el círculo lo sigue.
pub fn click_move(pt: POINT) {
    MARK.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            let d = m.radius * 2 + 2;
            unsafe {
                let flags = SWP_NOACTIVATE | if m.released.is_none() { SWP_SHOWWINDOW } else { Default::default() };
                let _ = SetWindowPos(m.hwnd, HWND_TOPMOST, pt.x - m.radius - 1, pt.y - m.radius - 1, d, d, flags);
            }
        }
    });
}

/// Botón soltado: el círculo se desvanece.
pub fn click_up() {
    MARK.with(|m| {
        if let Some(m) = m.borrow_mut().as_mut() {
            m.released = Some(Instant::now());
            unsafe {
                SetTimer(m.hwnd, 1, FRAME_MS, None);
            }
        }
    });
}

/// Se apagó el resaltado: fuera la ventana.
pub fn stop_highlighting() {
    if let Some(m) = MARK.with(|m| m.borrow_mut().take()) {
        unsafe {
            let _ = DestroyWindow(m.hwnd);
        }
    }
}

unsafe extern "system" fn mark_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            let left = MARK.with(|m| {
                let m = m.borrow();
                let released = m.as_ref()?.released?;
                Some(1.0 - released.elapsed().as_secs_f32() * 1000.0 / HIGHLIGHT_FADE_MS)
            });
            match left {
                Some(left) if left > 0.0 => {
                    let _ = SetLayeredWindowAttributes(hwnd, KEY, (HIGHLIGHT_ALPHA * left) as u8, LWA_COLORKEY | LWA_ALPHA);
                }
                _ => {
                    let _ = KillTimer(hwnd, 1);
                    if MARK.with(|m| m.borrow().as_ref().is_some_and(|m| m.released.is_some())) {
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    }
                }
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            if let Some((radius, color)) = MARK.with(|m| m.borrow().as_ref().map(|m| (m.radius, m.color))) {
                let d = radius * 2 + 2;
                fill(dc, RECT { left: 0, top: 0, right: d, bottom: d }, KEY);
                circle(dc, radius + 1, radius + 1, radius, color);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
