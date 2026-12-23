//! Zonas para ventanas (como FancyZones): al arrastrar una ventana con Mayús
//! pulsada, la pantalla muestra sus zonas; al soltarla sobre una, la ventana
//! ocupa esa zona. Sin Mayús, Windows arrastra como siempre.

use std::cell::RefCell;

use kyse_core::ZonesConfig;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, CreatePen, CreateSolidBrush, DeleteDC, DeleteObject,
    DrawTextW, EndPaint, FillRect, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, RoundRect, SelectObject, SetBkMode,
    SetTextColor, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, MONITORINFO, MONITOR_DEFAULTTONEAREST, PAINTSTRUCT,
    PS_SOLID, SRCCOPY, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetForegroundWindow, GetWindowRect, IsZoomed, KillTimer, RegisterClassW,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::overlay;

/// Lo que se pinta en este color es transparente.
const KEY: COLORREF = COLORREF(0x00FF_00FF);
const ALPHA: u8 = 215;
const ZONE: COLORREF = COLORREF(0x0026_2626);
const ZONE_BORDER: COLORREF = COLORREF(0x0050_5050);
/// Azul de Windows (BGR).
const ACTIVE: COLORREF = COLORREF(0x00D4_7800);
const ACTIVE_BORDER: COLORREF = COLORREF(0x00FF_B060);
const TEXT: COLORREF = COLORREF(0x00F0_F0F0);
/// La ventana se coloca un momento después de soltarla, cuando Windows ya
/// terminó de moverla.
const SNAP_DELAY_MS: u32 = 40;
const SNAP_TIMER: usize = 1;

#[derive(Default)]
struct State {
    hwnd: Option<HWND>,
    /// La ventana que se está arrastrando.
    window: Option<HWND>,
    /// Zona de trabajo del monitor que se ve y sus zonas (píxeles de pantalla).
    area: RECT,
    zones: Vec<RECT>,
    hovered: Option<usize>,
    visible: bool,
    /// Ventana y zona a la que va al terminar el arrastre.
    pending: Option<(HWND, RECT)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

/// Las zonas del monitor en el que está `pt`, con la separación pedida.
fn zones_at(pt: POINT, cfg: &ZonesConfig) -> (RECT, Vec<RECT>) {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    let work = info.rcWork;
    (work, layout(work, cfg, scale()))
}

/// Reparte `work` en zonas: `gap` entre ellas y con los bordes.
pub fn layout(work: RECT, cfg: &ZonesConfig, scale: f32) -> Vec<RECT> {
    let gap = cfg.gap.min(64) as f32 * scale;
    let half = gap / 2.0;
    let (x0, y0) = (work.left as f32 + half, work.top as f32 + half);
    let (w, h) = ((work.right - work.left) as f32 - gap, (work.bottom - work.top) as f32 - gap);
    cfg.layout
        .fractions()
        .into_iter()
        .map(|[l, t, r, b]| RECT {
            left: (x0 + l * w + half).round() as i32,
            top: (y0 + t * h + half).round() as i32,
            right: (x0 + r * w - half).round() as i32,
            bottom: (y0 + b * h - half).round() as i32,
        })
        .collect()
}

fn contains(r: &RECT, pt: POINT) -> bool {
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// El ratón se mueve arrastrando una ventana.
pub fn drag(pt: POINT, shift: bool, cfg: &ZonesConfig) {
    STATE.with(|cell| {
        let mut s = cell.borrow_mut();
        if s.window.is_none() {
            let fg = unsafe { GetForegroundWindow() };
            s.window = (!fg.is_invalid()).then_some(fg);
        }
        if !shift {
            hide_overlay(&mut s);
            return;
        }
        let (area, zones) = zones_at(pt, cfg);
        let hovered = zones.iter().position(|z| contains(z, pt));
        let moved = area != s.area || !s.visible;
        let changed = moved || hovered != s.hovered || zones != s.zones;
        s.area = area;
        s.zones = zones;
        s.hovered = hovered;
        let Some(hwnd) = s.hwnd.or_else(|| unsafe { create() }) else { return };
        s.hwnd = Some(hwnd);
        unsafe {
            if moved {
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    area.left,
                    area.top,
                    area.right - area.left,
                    area.bottom - area.top,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
                s.visible = true;
            }
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
    });
}

/// Se soltó la ventana: si fue sobre una zona con Mayús, va a esa zona.
pub fn drop(pt: POINT, shift: bool, cfg: &ZonesConfig) {
    STATE.with(|cell| {
        let mut s = cell.borrow_mut();
        let window = s.window.take();
        let target = if shift && s.visible {
            let (_, zones) = zones_at(pt, cfg);
            zones.into_iter().find(|z| contains(z, pt))
        } else {
            None
        };
        hide_overlay(&mut s);
        if let (Some(window), Some(zone), Some(hwnd)) = (window, target, s.hwnd) {
            s.pending = Some((window, zone));
            unsafe {
                SetTimer(hwnd, SNAP_TIMER, SNAP_DELAY_MS, None);
            }
        }
    });
}

fn hide_overlay(s: &mut State) {
    if s.visible {
        s.visible = false;
        s.hovered = None;
        if let Some(hwnd) = s.hwnd {
            unsafe {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}

/// Coloca la ventana en la zona, contando el borde invisible de Windows 11.
fn snap(window: HWND, zone: RECT) {
    unsafe {
        if IsZoomed(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        let mut outer = RECT::default();
        if GetWindowRect(window, &mut outer).is_err() {
            return;
        }
        let mut frame = outer;
        let _ = DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut frame as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        );
        let (l, t) = (frame.left - outer.left, frame.top - outer.top);
        let (r, b) = (outer.right - frame.right, outer.bottom - frame.bottom);
        let _ = SetWindowPos(
            window,
            None,
            zone.left - l,
            zone.top - t,
            (zone.right - zone.left) + l + r,
            (zone.bottom - zone.top) + t + b,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

unsafe fn create() -> Option<HWND> {
    let class: PCWSTR = w!("Kyse.Zones");
    let instance = GetModuleHandleW(None).ok()?;
    let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: class, ..Default::default() };
    RegisterClassW(&wc);
    let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
    let hwnd = CreateWindowExW(ex, class, w!("Kyse"), WS_POPUP, 0, 0, 1, 1, None, None, instance, None).ok()?;
    let _ = SetLayeredWindowAttributes(hwnd, KEY, ALPHA, LWA_COLORKEY | LWA_ALPHA);
    Some(hwnd)
}

unsafe fn paint(hwnd: HWND) {
    let mut ps = PAINTSTRUCT::default();
    let dc = BeginPaint(hwnd, &mut ps);
    let (area, zones, hovered) = STATE.with(|c| {
        let s = c.borrow();
        (s.area, s.zones.clone(), s.hovered)
    });
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    let mem = CreateCompatibleDC(dc);
    let bitmap = CreateCompatibleBitmap(dc, w, h);
    let old = SelectObject(mem, bitmap);

    let key = CreateSolidBrush(KEY);
    FillRect(mem, &RECT { left: 0, top: 0, right: w, bottom: h }, key);
    let _ = DeleteObject(key);

    let s = scale();
    let radius = (16.0 * s) as i32;
    let font = overlay::font((40.0 * s) as i32, FW_SEMIBOLD.0 as i32);
    let old_font = SelectObject(mem, font);
    SetBkMode(mem, TRANSPARENT);
    SetTextColor(mem, TEXT);
    for (i, zone) in zones.iter().enumerate() {
        let active = hovered == Some(i);
        let (fill, border) = if active { (ACTIVE, ACTIVE_BORDER) } else { (ZONE, ZONE_BORDER) };
        let brush = CreateSolidBrush(fill);
        let pen = CreatePen(PS_SOLID, (2.0 * s).max(1.0) as i32, border);
        let (old_brush, old_pen) = (SelectObject(mem, brush), SelectObject(mem, pen));
        let mut r = RECT {
            left: zone.left - area.left,
            top: zone.top - area.top,
            right: zone.right - area.left,
            bottom: zone.bottom - area.top,
        };
        let _ = RoundRect(mem, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(mem, old_brush);
        SelectObject(mem, old_pen);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(pen);
        let mut label: Vec<u16> = (i + 1).to_string().encode_utf16().collect();
        DrawTextW(mem, &mut label, &mut r, DT_CENTER | DT_VCENTER | DT_SINGLELINE);
    }
    SelectObject(mem, old_font);
    let _ = DeleteObject(font);

    let _ = BitBlt(dc, 0, 0, w, h, mem, 0, 0, SRCCOPY);
    SelectObject(mem, old);
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(mem);
    let _ = EndPaint(hwnd, &ps);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == SNAP_TIMER => {
            let _ = KillTimer(hwnd, SNAP_TIMER);
            if let Some((window, zone)) = STATE.with(|c| c.borrow_mut().pending.take()) {
                snap(window, zone);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kyse_core::ZoneLayout;

    #[test]
    fn zones_fill_the_screen_with_even_gaps() {
        let work = RECT { left: 0, top: 0, right: 1000, bottom: 600 };
        for kind in ZoneLayout::ALL {
            let cfg = ZonesConfig { enabled: true, layout: kind, gap: 10, ..Default::default() };
            let zones = layout(work, &cfg, 1.0);
            assert_eq!(zones.len(), kind.fractions().len());
            for z in &zones {
                assert!(z.left >= 10 && z.top >= 10 && z.right <= 990 && z.bottom <= 590, "{kind:?}: {z:?}");
                assert!(z.right > z.left && z.bottom > z.top);
            }
        }
        let cfg = ZonesConfig { enabled: true, layout: ZoneLayout::Columns2, gap: 10, ..Default::default() };
        let z = layout(work, &cfg, 1.0);
        assert_eq!(z[1].left - z[0].right, 10, "separación entre columnas");
    }
}
