//! Sends the active window to a zone with the keyboard: a shortcut shows the
//! zones and a number, or the arrows and Enter, chooses one. Tab goes to the
//! next monitor.

use std::cell::RefCell;

use kyse_core::zones::{next, Zone};
use kyse_core::ZonesConfig;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{InvalidateRect, MonitorFromWindow, HMONITOR, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_0, VK_1, VK_9, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NUMPAD0, VK_NUMPAD1, VK_NUMPAD9, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, GetWindowRect, IsWindow, KillTimer, SetForegroundWindow, SetLayeredWindowAttributes,
    SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, GWL_EXSTYLE, HWND_TOPMOST, LWA_ALPHA, LWA_COLORKEY, SWP_NOACTIVATE, SW_HIDE, WA_INACTIVE,
    WM_ACTIVATE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
    WM_TIMER, WS_EX_LAYERED,
};

use super::{overlay, screens, zones};

struct Picker {
    hwnd: HWND,
    /// The window that is sent.
    window: HWND,
    cfg: ZonesConfig,
    monitors: Vec<HMONITOR>,
    monitor: usize,
    area: RECT,
    zones: Vec<RECT>,
    selected: Option<usize>,
    /// Where the mouse was: it opens under it, and that chooses nothing.
    mouse: Option<(i32, i32)>,
    /// The zone was chosen: it only waits to place the window again.
    done: Option<RECT>,
}

thread_local! {
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

/// It was open and closes.
pub fn close() -> bool {
    let open = PICKER.with_borrow(|p| p.as_ref().map(|p| p.hwnd));
    if let Some(hwnd) = open {
        unsafe {
            let _ = DestroyWindow(hwnd);
        }
    }
    open.is_some()
}

/// Shows the zones of the monitor `window` is on.
pub fn open(window: isize, cfg: &ZonesConfig) {
    close();
    let window = HWND(window as _);
    let Some(hwnd) = overlay::create(w!("Kyse.ZonePicker"), Some(wndproc)) else { return };
    let monitors = screens::monitors();
    let current = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    let monitor = monitors.iter().position(|&m| m == current).unwrap_or(0);
    let picker = Picker { hwnd, window, cfg: cfg.clone(), monitors, monitor, area: RECT::default(), zones: Vec::new(), selected: None, mouse: None, done: None };
    PICKER.set(Some(picker));
    unsafe {
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | WS_EX_LAYERED.0 as isize);
        let _ = SetLayeredWindowAttributes(hwnd, zones::KEY, zones::ALPHA, LWA_COLORKEY | LWA_ALPHA);
        cover(hwnd);
        // The zone it is on now is the starting point for the arrows.
        let mut r = RECT::default();
        let _ = GetWindowRect(window, &mut r);
        let center = POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 };
        PICKER.with_borrow_mut(|p| {
            if let Some(p) = p {
                p.selected = zones::at(&p.zones, center).or(Some(0));
            }
        });
    }
    overlay::show(hwnd);
}

/// Covers the chosen monitor and shows its zones.
unsafe fn cover(hwnd: HWND) {
    let area = PICKER.with_borrow_mut(|p| {
        let p = p.as_mut()?;
        let monitor = *p.monitors.get(p.monitor)?;
        (p.area, p.zones) = zones::of_screen(monitor, zones::screen_id(monitor, &p.cfg).as_deref(), &p.cfg);
        p.selected = Some(0);
        p.mouse = None;
        Some(p.area)
    });
    if let Some(r) = area {
        // Activated while still hidden, it would be shown without the keyboard.
        let _ = SetWindowPos(hwnd, HWND_TOPMOST, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOACTIVATE);
        let _ = InvalidateRect(hwnd, None, false);
    }
}

#[derive(Debug, PartialEq)]
enum Step {
    Close,
    Choose(usize),
    Accept,
    Arrow(i32, i32),
    Monitor { back: bool },
}

fn step(key: u16, shift: bool) -> Option<Step> {
    Some(match key {
        k if (VK_1.0..=VK_9.0).contains(&k) => Step::Choose((k - VK_0.0) as usize - 1),
        k if (VK_NUMPAD1.0..=VK_NUMPAD9.0).contains(&k) => Step::Choose((k - VK_NUMPAD0.0) as usize - 1),
        k if k == VK_ESCAPE.0 => Step::Close,
        k if k == VK_RETURN.0 || k == VK_SPACE.0 => Step::Accept,
        k if k == VK_LEFT.0 => Step::Arrow(-1, 0),
        k if k == VK_RIGHT.0 => Step::Arrow(1, 0),
        k if k == VK_UP.0 => Step::Arrow(0, -1),
        k if k == VK_DOWN.0 => Step::Arrow(0, 1),
        k if k == VK_TAB.0 => Step::Monitor { back: shift },
        _ => return None,
    })
}

fn run(hwnd: HWND, step: Step) {
    match step {
        Step::Close => {
            // While this one is in front, it can choose which one follows.
            if let Some(window) = PICKER.with_borrow(|p| p.as_ref().map(|p| p.window)) {
                unsafe {
                    let _ = SetForegroundWindow(window);
                }
            }
            close();
        }
        Step::Choose(i) => send(hwnd, i),
        Step::Accept => {
            if let Some(i) = PICKER.with_borrow(|p| p.as_ref().and_then(|p| p.selected)) {
                send(hwnd, i);
            }
        }
        Step::Arrow(dx, dy) => {
            PICKER.with_borrow_mut(|p| {
                if let Some(p) = p {
                    let list: Vec<Zone> = p.zones.iter().map(|r| [r.left, r.top, r.right, r.bottom].map(|v| v as f32)).collect();
                    p.selected = p.selected.map_or(Some(0), |from| next(&list, from, dx, dy).or(Some(from)));
                }
            });
            unsafe {
                let _ = InvalidateRect(hwnd, None, false);
            }
        }
        Step::Monitor { back } => {
            PICKER.with_borrow_mut(|p| {
                if let Some(p) = p {
                    let n = p.monitors.len().max(1);
                    p.monitor = (p.monitor + if back { n - 1 } else { 1 }) % n;
                }
            });
            unsafe { cover(hwnd) };
        }
    }
}

/// Takes the window to that zone.
fn send(hwnd: HWND, zone: usize) {
    let to = PICKER.with_borrow_mut(|p| {
        let p = p.as_mut().filter(|p| p.done.is_none())?;
        p.done = p.zones.get(zone).copied();
        Some((p.window, p.done?))
    });
    let Some((window, zone)) = to else { return };
    unsafe {
        if !IsWindow(window).as_bool() {
            close();
            return;
        }
        let _ = SetForegroundWindow(window);
        let _ = ShowWindow(hwnd, SW_HIDE);
        zones::snap(window, zone);
        // On a monitor with another scale, the window changes its own size when
        // it arrives.
        SetTimer(hwnd, 1, zones::SNAP_DELAY_MS, None);
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = || POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: (lparam.0 >> 16 & 0xFFFF) as i16 as i32 };
    // The zone under the mouse; the window starts at the corner of the area.
    let hit = |p: &Picker| zones::at(&p.zones, POINT { x: point().x + p.area.left, y: point().y + p.area.top });
    match msg {
        WM_PAINT => {
            let shown = PICKER.with_borrow(|p| p.as_ref().map(|p| (p.area, p.zones.clone(), p.selected)));
            if let Some((area, zones, selected)) = shown {
                overlay::paint(hwnd, |dc, _, _| zones::draw(dc, area, &zones, selected));
                return LRESULT(0);
            }
        }
        WM_ERASEBKGND => return LRESULT(1),
        // The shortcut has Alt: it may still be down.
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if let Some(step) = step(wparam.0 as u16, GetKeyState(VK_SHIFT.0 as i32) < 0) {
                run(hwnd, step);
                return LRESULT(0);
            }
        }
        // Releasing Alt would open a menu that isn't there, and the next key
        // would be lost.
        WM_SYSKEYUP => return LRESULT(0),
        WM_MOUSEMOVE => {
            let changed = PICKER.with_borrow_mut(|p| {
                let Some(p) = p else { return false };
                let at = (point().x, point().y);
                let moved = p.mouse.replace(at).is_some_and(|old| old != at);
                let zone = hit(p).filter(|_| moved);
                zone.is_some() && std::mem::replace(&mut p.selected, zone) != zone
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            return LRESULT(0);
        }
        WM_LBUTTONUP => {
            match PICKER.with_borrow(|p| p.as_ref().and_then(hit)) {
                Some(zone) => send(hwnd, zone),
                None => run(hwnd, Step::Close),
            }
            return LRESULT(0);
        }
        WM_RBUTTONUP => {
            run(hwnd, Step::Close);
            return LRESULT(0);
        }
        // Another window was chosen meanwhile.
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            if PICKER.with_borrow(|p| p.as_ref().is_some_and(|p| p.hwnd == hwnd && p.done.is_none())) {
                close();
            }
            return LRESULT(0);
        }
        WM_TIMER => {
            let _ = KillTimer(hwnd, 1);
            if let Some((window, zone)) = PICKER.with_borrow(|p| p.as_ref().and_then(|p| Some((p.window, p.done?)))) {
                zones::snap(window, zone);
            }
            close();
            return LRESULT(0);
        }
        WM_DESTROY => {
            PICKER.set(None);
            return LRESULT(0);
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_arrows_and_tab() {
        assert_eq!(step(b'1' as u16, false), Some(Step::Choose(0)));
        assert_eq!(step(b'9' as u16, false), Some(Step::Choose(8)));
        assert_eq!(step(b'0' as u16, false), None);
        assert_eq!(step(VK_NUMPAD0.0, false), None);
        assert_eq!(step(VK_NUMPAD0.0 + 3, false), Some(Step::Choose(2)));
        assert_eq!(step(VK_UP.0, false), Some(Step::Arrow(0, -1)));
        assert_eq!(step(VK_TAB.0, true), Some(Step::Monitor { back: true }));
    }
}
