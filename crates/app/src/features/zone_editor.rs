//! Drawing your own window zones over the monitor they are for: dragging on an
//! empty spot makes one, a double click splits it in two and the borders are
//! dragged. What each gesture does to the zones is in `kyse_core::zones`.

use std::cell::RefCell;

use anyhow::{Context, Result};
use kyse_core::zones::{self as geometry, Grab, Zone};
use kyse_core::ZonesConfig;
use windows::core::w;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    InvalidateRect, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, FW_NORMAL, FW_SEMIBOLD, HDC, HMONITOR,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_DELETE, VK_ESCAPE, VK_RETURN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetClassLongPtrW, GetCursorPos, GetWindowLongPtrW, LoadCursorW, SetClassLongPtrW, SetCursor,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, CS_DBLCLKS, GCL_STYLE, GWL_EXSTYLE, HWND_TOPMOST, IDC_ARROW, IDC_CROSS,
    IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, LWA_ALPHA, SWP_NOACTIVATE, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DISPLAYCHANGE, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WS_EX_LAYERED,
};

use super::{overlay, zones};

const BACK: COLORREF = COLORREF(0x0014_1414);
const PANEL: COLORREF = COLORREF(0x0030_3030);
const SOFT: COLORREF = COLORREF(0x00B8_B8B8);
/// The desktop and the windows are still seen behind.
const ALPHA: u8 = 225;
/// How far a border can be grabbed from, and how far it sticks to a line (px at
/// 100 %).
const REACH: f32 = 9.0;
const MAGNET: f32 = 16.0;
/// Moving less than this is a click.
const CLICK: i32 = 4;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Button {
    Clear,
    Cancel,
    Save,
}

const BUTTONS: [Button; 3] = [Button::Clear, Button::Cancel, Button::Save];

/// What the mouse is on.
#[derive(Debug, Clone, PartialEq)]
enum Spot {
    Panel,
    Button(Button),
    /// The ✕ of a zone.
    Remove(usize),
    Zones(Grab),
}

struct Press {
    grab: Grab,
    from: POINT,
    /// How the zones were.
    zones: Vec<Zone>,
    moved: bool,
}

struct Editor {
    hwnd: HWND,
    area: RECT,
    /// Between zones, in pixels.
    gap: f32,
    scale: f32,
    zones: Vec<Zone>,
    history: Vec<Vec<Zone>>,
    press: Option<Press>,
    /// The zone under the mouse, and the button.
    zone: Option<usize>,
    button: Option<Button>,
    /// There was no room for another one.
    full: bool,
    save: Box<dyn Fn(Vec<Zone>)>,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
}

/// Opens it over a monitor, with the zones it has now. `save` receives the new
/// ones (none, if they were all deleted).
pub fn open(monitor: HMONITOR, zones: Vec<Zone>, cfg: &ZonesConfig, save: Box<dyn Fn(Vec<Zone>)>) -> Result<()> {
    if let Some(hwnd) = EDITOR.with_borrow(|e| e.as_ref().map(|e| e.hwnd)) {
        unsafe { DestroyWindow(hwnd)? };
    }
    let hwnd = overlay::create(w!("Kyse.ZoneEditor"), Some(wndproc)).context("window")?;
    let area = zones::work_area(monitor);
    unsafe {
        SetClassLongPtrW(hwnd, GCL_STYLE, (GetClassLongPtrW(hwnd, GCL_STYLE) | CS_DBLCLKS.0 as usize) as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, GetWindowLongPtrW(hwnd, GWL_EXSTYLE) | WS_EX_LAYERED.0 as isize);
        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), ALPHA, LWA_ALPHA);
        // Activated while still hidden, it would be shown without the keyboard.
        SetWindowPos(hwnd, HWND_TOPMOST, area.left, area.top, area.right - area.left, area.bottom - area.top, SWP_NOACTIVATE)?;
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
        let editor =
            Editor { hwnd, area, gap: zones::gap(cfg), scale, zones, history: Vec::new(), press: None, zone: None, button: None, full: false, save };
        EDITOR.set(Some(editor));
    }
    overlay::show(hwnd);
    Ok(())
}

impl Editor {
    fn size(&self) -> (i32, i32) {
        (self.area.right - self.area.left, self.area.bottom - self.area.top)
    }

    /// The zones in pixels of the window.
    fn rects(&self) -> Vec<RECT> {
        let (w, h) = self.size();
        zones::place(RECT { left: 0, top: 0, right: w, bottom: h }, &self.zones, self.gap)
    }

    /// A point of the window as a fraction of the space the zones share.
    fn fraction(&self, pt: POINT) -> (f32, f32) {
        let (w, h) = self.size();
        let part = |v: i32, all: i32| (v as f32 - self.gap / 2.0) / (all as f32 - self.gap).max(1.0);
        (part(pt.x, w), part(pt.y, h))
    }

    /// So many pixels at 100 %, as fractions.
    fn reach(&self, px: f32) -> (f32, f32) {
        let (w, h) = self.size();
        let px = (px * self.scale).max(self.gap / 2.0 + 3.0);
        (px / w.max(1) as f32, px / h.max(1) as f32)
    }

    /// The panel at the bottom, and its buttons.
    fn panel(&self) -> (RECT, [RECT; 3]) {
        let s = |v: f32| (v * self.scale) as i32;
        let (w, h) = self.size();
        let width = s(620.0).min(w - s(32.0));
        let left = (w - width) / 2;
        let panel = RECT { left, top: h - s(24.0) - s(136.0), right: left + width, bottom: h - s(24.0) };
        let button = |x: i32| RECT { left: x, top: panel.bottom - s(50.0), right: x + s(120.0), bottom: panel.bottom - s(16.0) };
        (panel, [button(panel.left + s(20.0)), button(panel.right - s(268.0)), button(panel.right - s(140.0))])
    }

    fn cross(&self, zone: RECT) -> RECT {
        let (side, margin) = ((30.0 * self.scale) as i32, (12.0 * self.scale) as i32);
        RECT { left: zone.right - margin - side, top: zone.top + margin, right: zone.right - margin, bottom: zone.top + margin + side }
    }

    fn spot(&self, pt: POINT, alone: bool) -> Spot {
        let (panel, buttons) = self.panel();
        if let Some(i) = buttons.iter().position(|b| zones::contains(b, pt)) {
            return Spot::Button(BUTTONS[i]);
        }
        if zones::contains(&panel, pt) {
            return Spot::Panel;
        }
        let rects = self.rects();
        if let Some(i) = zones::at(&rects, pt).filter(|&i| zones::contains(&self.cross(rects[i]), pt)) {
            return Spot::Remove(i);
        }
        let (x, y) = self.fraction(pt);
        Spot::Zones(geometry::grab(&self.zones, x, y, self.reach(REACH), alone))
    }

    fn change(&mut self, zones: Vec<Zone>) {
        if zones != self.zones {
            self.history.push(std::mem::replace(&mut self.zones, zones));
        }
    }

    fn remove(&mut self, zone: usize) {
        let mut zones = self.zones.clone();
        if zone < zones.len() {
            zones.remove(zone);
            self.change(zones);
            self.zone = None;
        }
    }

    fn undo(&mut self) {
        if let Some(zones) = self.history.pop() {
            self.zones = zones;
            self.zone = None;
        }
    }

    /// Splits the zone at that point, along its longest side.
    fn split(&mut self, pt: POINT, other_way: bool) {
        let rects = self.rects();
        let Some(i) = zones::at(&rects, pt) else { return };
        let wide = rects[i].right - rects[i].left >= rects[i].bottom - rects[i].top;
        let (x, y) = self.fraction(pt);
        match geometry::split(&self.zones, i, x, y, wide != other_way, self.reach(MAGNET)) {
            Some(zones) => self.change(zones),
            None => self.full = self.zones.len() >= geometry::MAX,
        }
    }

    fn drag(&mut self, pt: POINT) {
        let (reach, to) = (self.reach(MAGNET), self.fraction(pt));
        let Some(press) = &mut self.press else { return };
        press.moved |= (pt.x - press.from.x).abs() > CLICK || (pt.y - press.from.y).abs() > CLICK;
        if press.moved {
            self.full = matches!(press.grab, Grab::New { .. }) && press.zones.len() >= geometry::MAX;
            self.zones = geometry::drag(&press.zones, &press.grab, to.0, to.1, reach);
        }
    }

    /// The button was released: what was dragged can be undone.
    fn release(&mut self) {
        if let Some(press) = self.press.take() {
            if press.zones != self.zones {
                self.history.push(press.zones);
            }
        }
    }

    unsafe fn draw(&self, dc: HDC, w: i32, h: i32) {
        let s = self.scale;
        zones::fill(dc, RECT { left: 0, top: 0, right: w, bottom: h }, BACK);
        let rects = self.rects();
        let center = DT_CENTER.0 | DT_VCENTER.0 | DT_SINGLELINE.0;
        for i in zones::back_to_front(&rects) {
            let r = rects[i];
            let hot = self.zone == Some(i);
            let border = if hot { zones::ACTIVE_BORDER } else { zones::ZONE_BORDER };
            zones::rounded(dc, r, 16.0 * s, if hot { COLORREF(0x0036_2C22) } else { zones::ZONE }, border, 2.0 * s);
            let up = RECT { bottom: r.bottom - (26.0 * s) as i32, ..r };
            zones::write(dc, &(i + 1).to_string(), up, 40.0 * s, FW_SEMIBOLD.0 as i32, zones::TEXT, center);
            let down = RECT { top: r.top + (40.0 * s) as i32, ..r };
            let size = format!("{} × {}", r.right - r.left, r.bottom - r.top);
            zones::write(dc, &size, down, 14.0 * s, FW_NORMAL.0 as i32, SOFT, center);
            if hot && self.press.is_none() {
                let cross = self.cross(r);
                zones::rounded(dc, cross, 8.0 * s, PANEL, zones::ZONE_BORDER, s);
                zones::write(dc, "×", cross, 20.0 * s, FW_NORMAL.0 as i32, zones::TEXT, center);
            }
        }
        // While something is dragged, what is under the panel can be seen.
        if self.press.is_some() {
            return;
        }
        let (panel, buttons) = self.panel();
        zones::rounded(dc, panel, 20.0 * s, PANEL, zones::ZONE_BORDER, s);
        let inside = RECT { left: panel.left + (20.0 * s) as i32, top: panel.top + (14.0 * s) as i32, right: panel.right - (20.0 * s) as i32, bottom: buttons[0].top - (8.0 * s) as i32 };
        let hint = if self.full {
            t!("There is one zone for each number key, from 1 to 9. Delete one to add another.")
        } else {
            t!("Drag on an empty spot to draw a zone, or drag the borders. Double click splits a zone in two (with Shift, the other way) and right click deletes it.")
        };
        let color = if self.full { zones::ACTIVE_BORDER } else { zones::TEXT };
        zones::write(dc, hint, inside, 14.0 * s, FW_NORMAL.0 as i32, color, DT_WORDBREAK.0 | DT_NOPREFIX.0);
        for (button, r) in BUTTONS.into_iter().zip(buttons) {
            let label = match button {
                Button::Clear => t!("Start over"),
                Button::Cancel => t!("Cancel"),
                Button::Save => t!("Save"),
            };
            let back = match (button, self.button == Some(button)) {
                (Button::Save, false) => zones::ACTIVE,
                (Button::Save, true) => COLORREF(0x00E8_8A18),
                (_, false) => COLORREF(0x0040_4040),
                (_, true) => COLORREF(0x0050_5050),
            };
            zones::rounded(dc, r, 8.0 * s, back, back, s);
            zones::write(dc, label, r, 14.0 * s, FW_SEMIBOLD.0 as i32, zones::TEXT, center);
        }
    }
}

fn with<R>(hwnd: HWND, change: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    let out = EDITOR.with_borrow_mut(|e| e.as_mut().filter(|e| e.hwnd == hwnd).map(change));
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
    out
}

fn press_button(hwnd: HWND, button: Button) {
    match button {
        Button::Clear => {
            with(hwnd, |e| {
                e.change(Vec::new());
                (e.zone, e.full) = (None, false);
            });
        }
        Button::Cancel | Button::Save => {
            // Out of the way before anything it calls.
            let done = EDITOR.take();
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
            if let Some(e) = done.filter(|_| button == Button::Save) {
                (e.save)(e.zones);
            }
        }
    }
}

fn shift() -> bool {
    unsafe { GetKeyState(VK_SHIFT.0 as i32) < 0 }
}

unsafe fn set_cursor(hwnd: HWND) {
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let spot = EDITOR.with_borrow(|e| {
        let e = e.as_ref().filter(|e| e.hwnd == hwnd)?;
        let pt = POINT { x: pt.x - e.area.left, y: pt.y - e.area.top };
        Some(e.press.as_ref().map_or_else(|| e.spot(pt, false), |p| Spot::Zones(p.grab.clone())))
    });
    let cursor = match spot {
        Some(Spot::Button(_) | Spot::Remove(_)) => IDC_HAND,
        Some(Spot::Zones(Grab::New { .. })) => IDC_CROSS,
        Some(Spot::Zones(Grab::Move { .. })) => IDC_SIZEALL,
        Some(Spot::Zones(Grab::Borders(sides))) => {
            let has = |side: usize| sides.iter().any(|&(_, s)| s % 2 == side);
            match (has(0), has(1)) {
                // The corner of the zone that was grabbed.
                (true, true) => {
                    let zone = sides[0].0;
                    let of_zone = |side: usize| sides.contains(&(zone, side));
                    if of_zone(0) == of_zone(1) { IDC_SIZENWSE } else { IDC_SIZENESW }
                }
                (true, false) => IDC_SIZEWE,
                _ => IDC_SIZENS,
            }
        }
        Some(Spot::Panel) | None => IDC_ARROW,
    };
    SetCursor(LoadCursorW(None, cursor).unwrap_or_default());
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let point = || POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: (lparam.0 >> 16 & 0xFFFF) as i16 as i32 };
    match msg {
        WM_PAINT => {
            overlay::paint(hwnd, |dc, w, h| {
                EDITOR.with_borrow(|e| {
                    if let Some(e) = e {
                        e.draw(dc, w, h);
                    }
                })
            });
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            set_cursor(hwnd);
            LRESULT(1)
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let pt = point();
            let spot = with(hwnd, |e| {
                e.full = false;
                e.spot(pt, shift())
            });
            match spot {
                Some(Spot::Button(button)) => press_button(hwnd, button),
                Some(Spot::Remove(zone)) => {
                    with(hwnd, |e| e.remove(zone));
                }
                Some(Spot::Zones(Grab::Move { .. })) if msg == WM_LBUTTONDBLCLK => {
                    with(hwnd, |e| e.split(pt, shift()));
                }
                Some(Spot::Zones(grab)) => {
                    SetCapture(hwnd);
                    with(hwnd, |e| e.press = Some(Press { grab, from: pt, zones: e.zones.clone(), moved: false }));
                }
                Some(Spot::Panel) | None => {}
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let pt = point();
            let changed = EDITOR.with_borrow_mut(|e| {
                let Some(e) = e else { return false };
                if e.press.is_some() {
                    e.drag(pt);
                    return true;
                }
                let spot = e.spot(pt, false);
                let button = if let Spot::Button(b) = spot { Some(b) } else { None };
                let zone = zones::at(&e.rects(), pt).filter(|_| matches!(spot, Spot::Zones(_) | Spot::Remove(_)));
                let changed = (zone, button) != (e.zone, e.button);
                (e.zone, e.button) = (zone, button);
                changed
            });
            if changed {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP | WM_CAPTURECHANGED => {
            with(hwnd, Editor::release);
            if msg == WM_LBUTTONUP {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let pt = point();
            with(hwnd, |e| {
                let zone = zones::at(&e.rects(), pt).filter(|_| e.press.is_none() && matches!(e.spot(pt, false), Spot::Zones(_) | Spot::Remove(_)));
                if let Some(zone) = zone {
                    e.full = false;
                    e.remove(zone);
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let key = wparam.0 as u16;
            if key == VK_ESCAPE.0 {
                // First what is being dragged goes back to its place.
                let dragging = with(hwnd, |e| e.press.take().map(|p| e.zones = p.zones).is_some());
                if dragging == Some(false) {
                    press_button(hwnd, Button::Cancel);
                }
            } else if key == VK_RETURN.0 {
                press_button(hwnd, Button::Save);
            } else if key == VK_DELETE.0 {
                with(hwnd, |e| e.zone.filter(|_| e.press.is_none()).map(|zone| e.remove(zone)));
            } else if key == b'Z' as u16 && GetKeyState(VK_CONTROL.0 as i32) < 0 {
                with(hwnd, |e| e.press.is_none().then(|| e.undo()));
            }
            LRESULT(0)
        }
        // The monitor may no longer be there, or have another size.
        WM_CLOSE | WM_DISPLAYCHANGE => {
            press_button(hwnd, Button::Cancel);
            LRESULT(0)
        }
        WM_DESTROY => {
            // Unless another one has already taken its place.
            EDITOR.with_borrow_mut(|e| {
                if e.as_ref().is_some_and(|e| e.hwnd == hwnd) {
                    *e = None;
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::rc::Rc;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
    use windows::Win32::UI::WindowsAndMessaging::SendMessageW;

    #[test]
    fn draws_splits_undoes_and_saves() {
        let saved: Rc<RefCell<Vec<Vec<Zone>>>> = Rc::default();
        let start = |zones: Vec<Zone>| {
            let saved = saved.clone();
            let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
            open(monitor, zones, &ZonesConfig { gap: 0, ..Default::default() }, Box::new(move |z| saved.borrow_mut().push(z))).unwrap();
            EDITOR.with_borrow(|e| e.as_ref().map(|e| (e.hwnd, e.size())).unwrap())
        };
        let count = || EDITOR.with_borrow(|e| e.as_ref().map(|e| e.zones.len()));
        let mouse = |(hwnd, (w, h)): (HWND, (i32, i32)), msg: u32, x: f32, y: f32| unsafe {
            let (x, y) = ((x * w as f32) as i32, (y * h as f32) as i32);
            SendMessageW(hwnd, msg, WPARAM(0), LPARAM((y << 16 | x) as isize));
        };
        let key = |hwnd: HWND, key: u16| unsafe {
            SendMessageW(hwnd, WM_KEYDOWN, WPARAM(key as usize), LPARAM(0));
        };

        let editor = start(vec![[0.0, 0.0, 0.5, 1.0]]);
        // A new one on the empty half, sticking to the borders. In pixels: too close
        // to the other zone, on a small screen, it would grab its border.
        let beside = 0.5 + 12.0 / editor.1 .0 as f32;
        mouse(editor, WM_LBUTTONDOWN, beside, 0.01);
        mouse(editor, WM_MOUSEMOVE, 0.7, 0.3);
        assert_eq!(count(), Some(2));
        mouse(editor, WM_MOUSEMOVE, 0.995, 0.502);
        mouse(editor, WM_LBUTTONUP, 0.995, 0.502);
        // A click moves nothing; a double one splits.
        mouse(editor, WM_LBUTTONDOWN, 0.2, 0.5);
        mouse(editor, WM_LBUTTONUP, 0.2, 0.5);
        mouse(editor, WM_LBUTTONDBLCLK, 0.2, 0.5);
        assert_eq!(count(), Some(3));
        mouse(editor, WM_RBUTTONUP, 0.2, 0.2);
        assert_eq!(count(), Some(2));
        EDITOR.with_borrow_mut(|e| {
            let e = e.as_mut().unwrap();
            e.undo();
            e.undo();
        });
        assert_eq!(count(), Some(2));
        key(editor.0, VK_RETURN.0);
        let zones = saved.borrow_mut().pop().unwrap();
        assert_eq!(zones[0], [0.0, 0.0, 0.5, 1.0]);
        assert!((zones[1][2] - 1.0).abs() < 0.001 && (zones[1][3] - 0.5).abs() < 0.001, "{zones:?}");
        assert_eq!(count(), None, "it closes");

        // Escape first leaves what is being dragged, then the editor.
        let editor = start(zones);
        mouse(editor, WM_LBUTTONDOWN, 0.5, 0.75);
        mouse(editor, WM_MOUSEMOVE, 0.3, 0.75);
        key(editor.0, VK_ESCAPE.0);
        assert_eq!(EDITOR.with_borrow(|e| e.as_ref().unwrap().zones[0][2]), 0.5);
        key(editor.0, VK_ESCAPE.0);
        assert_eq!(count(), None);
        assert!(saved.borrow().is_empty());
    }
}
