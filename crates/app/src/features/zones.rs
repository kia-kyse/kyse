//! Window zones (like FancyZones): when dragging a window with Shift pressed,
//! the screen shows its zones; dropped on one, the window fills that zone.
//! Without Shift, Windows drags as usual.

use std::cell::RefCell;

use kyse_core::zones::Zone;
use kyse_core::ZonesConfig;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    CreatePen, CreateSolidBrush, DeleteObject, DrawTextW, FillRect, GetMonitorInfoW, InvalidateRect, MonitorFromPoint, RoundRect,
    SelectObject, SetTextColor, DRAW_TEXT_FORMAT, DT_CENTER, DT_SINGLELINE, DT_VCENTER, FW_SEMIBOLD, HDC, HMONITOR, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PS_SOLID,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, GetForegroundWindow, GetWindowRect, IsZoomed, KillTimer, RegisterClassW,
    SetLayeredWindowAttributes, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY,
    SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW, SW_HIDE, SW_RESTORE, WM_PAINT, WM_TIMER, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

use super::{overlay, screens};

/// Whatever is painted in this color is transparent.
pub(super) const KEY: COLORREF = COLORREF(0x00FF_00FF);
pub(super) const ALPHA: u8 = 215;
pub(super) const ZONE: COLORREF = COLORREF(0x0026_2626);
pub(super) const ZONE_BORDER: COLORREF = COLORREF(0x0050_5050);
/// Windows blue (BGR).
pub(super) const ACTIVE: COLORREF = COLORREF(0x00D4_7800);
pub(super) const ACTIVE_BORDER: COLORREF = COLORREF(0x00FF_B060);
pub(super) const TEXT: COLORREF = COLORREF(0x00F0_F0F0);
/// The window is placed a moment after it is dropped, once Windows has finished
/// moving it.
pub(super) const SNAP_DELAY_MS: u32 = 40;
const SNAP_TIMER: usize = 1;

#[derive(Default)]
struct State {
    hwnd: Option<HWND>,
    /// The window being dragged.
    window: Option<HWND>,
    /// Work area of the monitor being shown and its zones (screen pixels).
    area: RECT,
    zones: Vec<RECT>,
    /// The monitor the mouse is on and its identifier, while a window is dragged:
    /// finding it out takes a moment.
    screen: Option<(HMONITOR, Option<String>)>,
    hovered: Option<usize>,
    visible: bool,
    /// Window, and the zone it goes to when the drag ends.
    pending: Option<(HWND, RECT)>,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

pub(super) fn scale() -> f32 {
    unsafe { GetDpiForSystem() as f32 / 96.0 }
}

/// The part of a monitor that windows can use.
pub(super) fn work_area(monitor: HMONITOR) -> RECT {
    let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    unsafe {
        let _ = GetMonitorInfoW(monitor, &mut info);
    }
    info.rcWork
}

/// The identifier of a monitor, only if some are divided differently: finding
/// it out takes a moment.
pub(super) fn screen_id(monitor: HMONITOR, cfg: &ZonesConfig) -> Option<String> {
    if cfg.screens.is_empty() {
        return None;
    }
    let device = screens::device_of(monitor)?;
    screens::list().into_iter().find(|s| s.device == device).map(|s| s.id)
}

/// The zones of a monitor, in screen pixels.
pub(super) fn of_screen(monitor: HMONITOR, id: Option<&str>, cfg: &ZonesConfig) -> (RECT, Vec<RECT>) {
    let work = work_area(monitor);
    (work, place(work, &cfg.zones_of(id), gap(cfg)))
}

/// The space between zones, in pixels.
pub(super) fn gap(cfg: &ZonesConfig) -> f32 {
    cfg.gap.min(64) as f32 * scale()
}

/// The zones inside `work`, with `gap` between them and with the edges.
pub(super) fn place(work: RECT, zones: &[Zone], gap: f32) -> Vec<RECT> {
    let half = gap / 2.0;
    let (x0, y0) = (work.left as f32 + half, work.top as f32 + half);
    let (w, h) = ((work.right - work.left) as f32 - gap, (work.bottom - work.top) as f32 - gap);
    zones
        .iter()
        .map(|[l, t, r, b]| RECT {
            left: (x0 + l * w + half).round() as i32,
            top: (y0 + t * h + half).round() as i32,
            right: (x0 + r * w - half).round() as i32,
            bottom: (y0 + b * h - half).round() as i32,
        })
        .collect()
}

/// The zone at a point: of two drawn one over the other, the smallest.
pub(super) fn at(zones: &[RECT], pt: POINT) -> Option<usize> {
    (0..zones.len()).filter(|&i| contains(&zones[i], pt)).min_by_key(|&i| area(&zones[i]))
}

fn area(r: &RECT) -> i64 {
    (r.right - r.left) as i64 * (r.bottom - r.top) as i64
}

/// The smallest ones go last, on top, so all of them are seen.
pub(super) fn back_to_front(zones: &[RECT]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..zones.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(area(&zones[i])));
    order
}

pub(super) fn contains(r: &RECT, pt: POINT) -> bool {
    pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
}

/// The mouse moves dragging a window.
pub fn drag(pt: POINT, shift: bool, cfg: &ZonesConfig) {
    STATE.with(|cell| {
        let mut s = cell.borrow_mut();
        if s.window.is_none() {
            let fg = unsafe { GetForegroundWindow() };
            s.window = (!fg.is_invalid()).then_some(fg);
            s.screen = None;
        }
        if !shift {
            hide_overlay(&mut s);
            return;
        }
        let monitor = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
        if s.screen.as_ref().is_none_or(|(m, _)| *m != monitor) {
            s.screen = Some((monitor, screen_id(monitor, cfg)));
        }
        let (area, zones) = of_screen(monitor, s.screen.as_ref().and_then(|(_, id)| id.as_deref()), cfg);
        let hovered = at(&zones, pt);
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

/// The window was dropped: if it was on a zone with Shift, it goes to that
/// zone.
pub fn drop(pt: POINT, shift: bool, cfg: &ZonesConfig) {
    STATE.with(|cell| {
        let mut s = cell.borrow_mut();
        let window = s.window.take();
        let target = if shift && s.visible {
            let monitor = unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
            let zones = of_screen(monitor, screen_id(monitor, cfg).as_deref(), cfg).1;
            at(&zones, pt).map(|i| zones[i])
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

/// Places the window in the zone, counting the invisible border of Windows 11.
pub(super) fn snap(window: HWND, zone: RECT) {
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

/// Paints the zones, with their numbers, on a window that covers `area`.
pub(super) unsafe fn draw(dc: HDC, area: RECT, zones: &[RECT], active: Option<usize>) {
    let s = scale();
    fill(dc, RECT { left: 0, top: 0, right: area.right - area.left, bottom: area.bottom - area.top }, KEY);
    for i in back_to_front(zones) {
        let zone = zones[i];
        let r = RECT { left: zone.left - area.left, top: zone.top - area.top, right: zone.right - area.left, bottom: zone.bottom - area.top };
        let colors = if active == Some(i) { (ACTIVE, ACTIVE_BORDER) } else { (ZONE, ZONE_BORDER) };
        rounded(dc, r, 16.0 * s, colors.0, colors.1, 2.0 * s);
        write(dc, &(i + 1).to_string(), r, 40.0 * s, FW_SEMIBOLD.0 as i32, TEXT, DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0);
    }
}

pub(super) unsafe fn fill(dc: HDC, r: RECT, color: COLORREF) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, &r, brush);
    let _ = DeleteObject(brush);
}

pub(super) unsafe fn rounded(dc: HDC, r: RECT, radius: f32, back: COLORREF, border: COLORREF, width: f32) {
    let (brush, pen) = (CreateSolidBrush(back), CreatePen(PS_SOLID, width.max(1.0) as i32, border));
    let (old_brush, old_pen) = (SelectObject(dc, brush), SelectObject(dc, pen));
    let _ = RoundRect(dc, r.left, r.top, r.right, r.bottom, radius as i32, radius as i32);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    let _ = DeleteObject(brush);
    let _ = DeleteObject(pen);
}

/// Writes with `format` (DT_…) and returns the height of the text.
pub(super) unsafe fn write(dc: HDC, text: &str, mut r: RECT, size: f32, weight: i32, color: COLORREF, format: u32) -> i32 {
    let font = overlay::font(size as i32, weight);
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    let mut text: Vec<u16> = text.encode_utf16().collect();
    let height = DrawTextW(dc, &mut text, &mut r, DRAW_TEXT_FORMAT(format));
    SelectObject(dc, old);
    let _ = DeleteObject(font);
    height
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let (area, zones, hovered) = STATE.with_borrow(|s| (s.area, s.zones.clone(), s.hovered));
            overlay::paint(hwnd, |dc, _, _| draw(dc, area, &zones, hovered));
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
            let zones = place(work, &kind.fractions(), 10.0);
            assert_eq!(zones.len(), kind.fractions().len());
            for z in &zones {
                assert!(z.left >= 10 && z.top >= 10 && z.right <= 990 && z.bottom <= 590, "{kind:?}: {z:?}");
                assert!(z.right > z.left && z.bottom > z.top);
            }
        }
        let z = place(work, &ZoneLayout::Columns2.fractions(), 10.0);
        assert_eq!(z[1].left - z[0].right, 10, "gap between columns");
    }
}
