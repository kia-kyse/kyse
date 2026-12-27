//! An app's windows, in miniature, when the mouse stops on its icon in the Dock.
//!
//! The compositor draws the miniatures, live and without Kyse copying a single
//! pixel. It only does that on normal windows, so this one isn't layered like the
//! others. It lives on a thread that sleeps while there is nothing to show.

use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use kyse_core::APP_NAME;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmFlush, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail, DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
    DWMWA_TRANSITIONS_FORCEDISABLED, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DWM_THUMBNAIL_PROPERTIES, DWM_TNP_OPACITY,
    DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetMessageW, GetWindowRect, GetWindowTextW, IsIconic, IsWindow,
    KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW, SetTimer, SetWindowPos, ShowWindow, HWND_TOPMOST, IDC_ARROW,
    MA_NOACTIVATE, MSG, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WM_DESTROY, WM_ERASEBKGND, WM_LBUTTONUP, WM_MBUTTONUP, WM_MOUSEACTIVATE,
    WM_MOUSEMOVE, WM_PAINT, WM_TIMER, WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::warp::Way;
use crate::gfx::{contains, rect, Align, Font, Gfx, Rect, Surface};
use crate::glyph;
use crate::popup::{ask, Ask};
use crate::theme::{size, Palette};

const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_WAKE: u32 = WM_APP + 1;
const WM_END: u32 = WM_APP + 2;
const LEAVE: usize = 1;
/// To cross from the icon to the miniatures without them going away.
const GRACE: u32 = 240;
/// The biggest and the smallest a miniature can be (DIPs).
const MOST: (f32, f32) = (230.0, 144.0);
const LEAST: f32 = 116.0;
const TITLE_H: f32 = 28.0;
const PAD: f32 = 8.0;
/// Between the icon and the miniatures.
const AWAY: f32 = 14.0;
const CLOSE: f32 = 20.0;

static VISIBLE: AtomicBool = AtomicBool::new(false);

/// The miniatures are in view.
pub(crate) fn visible() -> bool {
    VISIBLE.load(Ordering::Relaxed)
}

pub(crate) struct Request {
    pub windows: Vec<isize>,
    /// The icon in the Dock (px).
    pub icon: RECT,
    pub way: Way,
    pub work: RECT,
    pub dpi: f32,
    pub pal: Palette,
}

/// Handle to the thread. When dropped, it ends.
pub(crate) struct Previews {
    commands: Sender<Option<Request>>,
    hwnd: isize,
}

impl Previews {
    pub fn new() -> Option<Self> {
        let (commands, rx) = mpsc::channel();
        let (ready, wait) = mpsc::channel();
        std::thread::Builder::new()
            .name("dock-previews".into())
            .spawn(move || {
                let Some(hwnd) = create() else { return };
                let _ = ready.send(hwnd.0 as isize);
                STATE.set(Some(State { hwnd, commands: rx, gfx: None, surface: None, pal: None, scale: 1.0, cells: Vec::new(), hover: None, on_close: false }));
                let mut msg = MSG::default();
                unsafe {
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        DispatchMessageW(&msg);
                    }
                }
                STATE.set(None);
                VISIBLE.store(false, Ordering::Relaxed);
            })
            .ok()?;
        let hwnd = wait.recv_timeout(Duration::from_secs(2)).ok()?;
        Some(Self { commands, hwnd })
    }

    fn send(&self, request: Option<Request>) {
        let _ = self.commands.send(request);
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as _), WM_WAKE, WPARAM(0), LPARAM(0));
        }
    }

    pub fn show(&self, request: Request) {
        self.send(Some(request));
    }

    /// The mouse left the icon. They go away unless it went to them.
    pub fn hide(&self) {
        self.send(None);
    }
}

impl Drop for Previews {
    fn drop(&mut self) {
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as _), WM_END, WPARAM(0), LPARAM(0));
        }
    }
}

struct Cell {
    hwnd: isize,
    title: String,
    /// The compositor's miniature; without it (minimized), a card.
    thumb: Option<isize>,
    /// All of it and where the miniature goes (DIPs).
    area: Rect,
    image: Rect,
}

struct State {
    hwnd: HWND,
    commands: Receiver<Option<Request>>,
    gfx: Option<Gfx>,
    surface: Option<Surface>,
    pal: Option<Palette>,
    scale: f32,
    cells: Vec<Cell>,
    hover: Option<usize>,
    on_close: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

fn create() -> Option<HWND> {
    unsafe {
        let instance = HINSTANCE::from(GetModuleHandleW(None).ok()?);
        let class = HSTRING::from(format!("{APP_NAME}.Previews"));
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(wndproc),
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        // Already registered if the Dock was turned off and on: it is the same one.
        RegisterClassExW(&wc);
        let title = HSTRING::from(format!("{APP_NAME} Previews"));
        let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        let hwnd = CreateWindowExW(ex, &class, &title, WS_POPUP, 0, 0, 1, 1, None, None, instance, None).ok()?;
        // Rounded by Windows, and without its own animation.
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corner).cast(), std::mem::size_of_val(&corner) as u32);
        let still = BOOL(1);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_TRANSITIONS_FORCEDISABLED, (&raw const still).cast(), std::mem::size_of_val(&still) as u32);
        Some(hwnd)
    }
}

/// Places miniatures of windows of these sizes in a row (or a column) that
/// takes at most `room`. The ones that don't fit are left out.
fn arrange(sources: &[(f32, f32)], column: bool, room: f32) -> (Vec<(Rect, Rect)>, (f32, f32)) {
    let fit = |most: (f32, f32)| -> Vec<(f32, f32)> {
        sources
            .iter()
            .map(|&(w, h)| {
                let k = (most.0 / w.max(1.0)).min(most.1 / h.max(1.0)).min(1.0);
                ((w * k).max(LEAST.min(most.0)), h * k)
            })
            .collect()
    };
    let long = |sizes: &[(f32, f32)]| sizes.iter().map(|s| if column { s.1 + TITLE_H + 2.0 * PAD } else { s.0 + 2.0 * PAD }).sum::<f32>();
    // They shrink before any is left out.
    let mut sizes = fit(MOST);
    for step in 1..=5 {
        if long(&sizes) <= room {
            break;
        }
        let k = 1.0 - step as f32 * 0.1;
        sizes = fit((MOST.0 * k, MOST.1 * k));
    }
    while sizes.len() > 1 && long(&sizes) > room {
        sizes.pop();
    }
    let widest = sizes.iter().map(|s| s.0).fold(0.0, f32::max);
    let tallest = sizes.iter().map(|s| s.1).fold(0.0, f32::max);
    let mut at = 0.0;
    let cells = sizes
        .iter()
        .map(|&(w, h)| {
            let (area, holder) = if column {
                let area = rect(0.0, at, widest + 2.0 * PAD, at + h + TITLE_H + 2.0 * PAD);
                at = area.bottom;
                (area, (widest, h))
            } else {
                let area = rect(at, 0.0, at + w + 2.0 * PAD, tallest + TITLE_H + 2.0 * PAD);
                at = area.right;
                (area, (w, tallest))
            };
            let (x, y) = (area.left + PAD + (holder.0 - w) / 2.0, area.top + TITLE_H + PAD + (holder.1 - h) / 2.0);
            (area, rect(x, y, x + w, y + h))
        })
        .collect();
    let size = if column { (widest + 2.0 * PAD, at) } else { (at, tallest + TITLE_H + 2.0 * PAD) };
    (cells, size)
}

/// Corner of a window of this size next to the icon, without leaving the display.
fn next_to(icon: RECT, way: Way, (w, h): (i32, i32), away: i32, work: RECT) -> POINT {
    let (cx, cy) = ((icon.left + icon.right) / 2, (icon.top + icon.bottom) / 2);
    let x = match way {
        Way::Down => cx - w / 2,
        Way::Left => icon.right + away,
        Way::Right => icon.left - away - w,
    };
    let y = match way {
        Way::Down => icon.top - away - h,
        _ => cy - h / 2,
    };
    POINT { x: x.clamp(work.left + 4, (work.right - w - 4).max(work.left + 4)), y: y.clamp(work.top + 4, (work.bottom - h - 4).max(work.top + 4)) }
}

impl State {
    fn clear(&mut self) {
        for cell in self.cells.drain(..) {
            if let Some(thumb) = cell.thumb {
                unsafe {
                    let _ = DwmUnregisterThumbnail(thumb);
                }
            }
        }
        (self.hover, self.on_close) = (None, false);
    }

    fn close(&mut self) {
        self.clear();
        unsafe {
            let _ = KillTimer(self.hwnd, LEAVE);
            let _ = ShowWindow(self.hwnd, SW_HIDE);
        }
        // Nothing stays in memory.
        (self.gfx, self.surface) = (None, None);
        VISIBLE.store(false, Ordering::Relaxed);
    }

    fn show(&mut self, request: Request) {
        unsafe {
            let _ = KillTimer(self.hwnd, LEAVE);
        }
        self.clear();
        let scale = request.dpi / 96.0;
        let mut found = Vec::new();
        for hwnd in request.windows {
            let window = HWND(hwnd as _);
            if !unsafe { IsWindow(window) }.as_bool() {
                continue;
            }
            // The compositor has nothing live of a minimized window.
            let thumb = if unsafe { IsIconic(window) }.as_bool() { None } else { unsafe { DwmRegisterThumbnail(self.hwnd, window) }.ok() };
            let source = thumb.and_then(|t| unsafe { DwmQueryThumbnailSourceSize(t) }.ok()).unwrap_or(SIZE { cx: 0, cy: 0 });
            let size = if source.cx > 0 && source.cy > 0 { (source.cx as f32, source.cy as f32) } else { (MOST.0 * 0.7, MOST.1 * 0.7) };
            found.push((hwnd, thumb, size));
        }
        if found.is_empty() {
            return self.close();
        }
        let work = request.work;
        let column = request.way != Way::Down;
        let room = if column { work.bottom - work.top } else { work.right - work.left } as f32 / scale - 24.0;
        let sizes: Vec<_> = found.iter().map(|f| (f.2 .0 / scale, f.2 .1 / scale)).collect();
        let (places, (w, h)) = arrange(&sizes, column, room);
        for (i, (hwnd, thumb, _)) in found.into_iter().enumerate() {
            match (places.get(i), thumb) {
                (Some(&(area, image)), _) => self.cells.push(Cell { hwnd, title: title(hwnd), thumb, area, image }),
                (None, Some(thumb)) => unsafe {
                    let _ = DwmUnregisterThumbnail(thumb);
                },
                _ => {}
            }
        }
        let px = |v: f32| (v * scale).round() as i32;
        let (w, h) = (px(w), px(h));
        self.scale = scale;
        self.pal = Some(request.pal);
        if self.gfx.is_none() {
            self.gfx = Gfx::new(request.dpi).ok();
        }
        self.surface = Surface::new(w, h).ok();
        self.draw();
        let at = next_to(request.icon, request.way, (w, h), px(AWAY), work);
        let first = !VISIBLE.swap(true, Ordering::Relaxed);
        self.place_thumbs(255);
        // It comes out of the Dock.
        let steps = if first && !crate::theme::reduced_motion() { 7 } else { 0 };
        for step in (0..=steps).rev() {
            let k = if steps == 0 { 0.0 } else { (step as f32 / steps as f32).powi(2) };
            let far = px(12.0 * k);
            let (x, y) = match request.way {
                Way::Down => (at.x, at.y + far),
                Way::Left => (at.x - far, at.y),
                Way::Right => (at.x + far, at.y),
            };
            unsafe {
                let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, x, y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                if steps > 0 {
                    let _ = DwmFlush();
                }
            }
        }
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn place_thumbs(&self, opacity: u8) {
        for cell in &self.cells {
            let Some(thumb) = cell.thumb else { continue };
            let px = |v: f32| (v * self.scale).round() as i32;
            let r = cell.image;
            let properties = DWM_THUMBNAIL_PROPERTIES {
                dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
                rcDestination: RECT { left: px(r.left), top: px(r.top), right: px(r.right), bottom: px(r.bottom) },
                opacity,
                fVisible: true.into(),
                ..Default::default()
            };
            unsafe {
                let _ = DwmUpdateThumbnailProperties(thumb, &properties);
            }
        }
    }

    fn close_button(cell: &Cell) -> Rect {
        rect(cell.area.right - PAD - CLOSE + 2.0, cell.area.top + 6.0, cell.area.right - PAD + 2.0, cell.area.top + 6.0 + CLOSE)
    }

    fn draw(&mut self) {
        let (Some(gfx), Some(surface), Some(pal)) = (&mut self.gfx, &self.surface, &self.pal) else { return };
        let (cells, hover, on_close) = (&self.cells, self.hover, self.on_close);
        let drawn = gfx.frame(surface, |p| {
            p.fill_round_rect(rect(0.0, 0.0, 4096.0, 4096.0), 0.0, pal.layer, 1.0);
            for (i, cell) in cells.iter().enumerate() {
                let r = crate::gfx::inflate(cell.area, -4.0);
                let hovered = hover == Some(i);
                if hovered {
                    p.fill_round_rect(r, size::RADIUS_CONTROL, pal.control, 1.0);
                }
                let button = Self::close_button(cell);
                let end = if hovered { button.left - 2.0 } else { cell.area.right - PAD };
                p.text(&cell.title, Font::Caption, rect(cell.area.left + PAD + 2.0, cell.area.top + 4.0, end, cell.area.top + 4.0 + TITLE_H), Align::Left, pal.text, 1.0);
                if hovered {
                    p.fill_round_rect(button, size::RADIUS_CONTROL, if on_close { pal.danger } else { pal.hover }, if on_close { 0.35 } else { 1.0 });
                    p.text(&glyph::CHROME_CLOSE.to_string(), Font::IconCaption, button, Align::Center, pal.text, 1.0);
                }
                if cell.thumb.is_none() {
                    p.fill_round_rect(cell.image, size::RADIUS_CONTROL, pal.control, 1.0);
                    let cy = (cell.image.top + cell.image.bottom) / 2.0;
                    p.text(&glyph::WINDOW.to_string(), Font::Icon, rect(cell.image.left, cy - 26.0, cell.image.right, cy + 2.0), Align::Center, pal.text_secondary, 1.0);
                    if unsafe { IsIconic(HWND(cell.hwnd as *mut _)) }.as_bool() {
                        p.text(t!("Minimized|window"), Font::Tiny, rect(cell.image.left, cy + 6.0, cell.image.right, cy + 24.0), Align::Center, pal.text_secondary, 1.0);
                    }
                }
            }
        });
        if let Err(err) = drawn {
            tracing::debug!("previews: {err:#}");
        }
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
    }

    fn at(&self, lparam: LPARAM) -> (Option<usize>, bool) {
        let x = (lparam.0 & 0xFFFF) as i16 as f32 / self.scale;
        let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32 / self.scale;
        let cell = self.cells.iter().position(|c| contains(&c.area, x, y));
        (cell, cell.is_some_and(|i| contains(&Self::close_button(&self.cells[i]), x, y)))
    }

    /// The click is on this one; `kill` closes that window.
    fn choose(&mut self, i: usize, kill: bool) {
        let hwnd = self.cells[i].hwnd;
        if !kill {
            self.close();
            return ask(Ask::Bring(hwnd));
        }
        super::apps::close(&[hwnd]);
        if self.cells.len() == 1 {
            return self.close();
        }
        // It may ask before closing: it only stops being shown here.
        if let Some(thumb) = self.cells[i].thumb.take() {
            unsafe {
                let _ = DwmUnregisterThumbnail(thumb);
            }
        }
        self.cells.remove(i);
        (self.hover, self.on_close) = (None, false);
        self.draw();
    }
}

fn title(hwnd: isize) -> String {
    let mut text = [0u16; 256];
    let n = unsafe { GetWindowTextW(HWND(hwnd as _), &mut text) };
    String::from_utf16_lossy(&text[..n.max(0) as usize])
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_WAKE => {
            with(|s| {
                // Only the last thing asked for counts.
                let mut last = None;
                while let Ok(request) = s.commands.try_recv() {
                    last = Some(request);
                }
                match last {
                    Some(Some(request)) => s.show(request),
                    Some(None) => {
                        SetTimer(hwnd, LEAVE, GRACE, None);
                    }
                    None => {}
                }
            });
        }
        WM_END => {
            with(|s| s.close());
            let _ = DestroyWindow(hwnd);
        }
        WM_DESTROY => PostQuitMessage(0),
        WM_TIMER if wparam.0 == LEAVE => {
            let _ = KillTimer(hwnd, LEAVE);
            let (mut at, mut r) = (POINT::default(), RECT::default());
            let _ = GetCursorPos(&mut at);
            let _ = GetWindowRect(hwnd, &mut r);
            let inside = at.x >= r.left && at.x < r.right && at.y >= r.top && at.y < r.bottom;
            if !inside {
                with(|s| s.close());
            }
        }
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut track);
            let _ = KillTimer(hwnd, LEAVE);
            with(|s| {
                let now = s.at(lparam);
                if now != (s.hover, s.on_close) {
                    (s.hover, s.on_close) = now;
                    s.draw();
                }
            });
        }
        WM_MOUSELEAVE => {
            SetTimer(hwnd, LEAVE, GRACE, None);
            with(|s| {
                (s.hover, s.on_close) = (None, false);
                s.draw();
            });
        }
        WM_LBUTTONUP | WM_MBUTTONUP => {
            with(|s| {
                if let (Some(i), on_close) = s.at(lparam) {
                    s.choose(i, on_close || msg == WM_MBUTTONUP);
                }
            });
        }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_ERASEBKGND => return LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(hwnd, &mut ps);
            with(|s| {
                if let Some(surface) = &s.surface {
                    surface.blit(dc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
        }
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miniatures_keep_their_shape_and_do_not_overlap() {
        let windows = [(1920.0, 1040.0), (800.0, 1000.0), (300.0, 60.0)];
        for column in [false, true] {
            let (cells, (w, h)) = arrange(&windows, column, 1800.0);
            assert_eq!(cells.len(), 3);
            for (i, (area, image)) in cells.iter().enumerate() {
                assert!(area.right <= w + 0.01 && area.bottom <= h + 0.01);
                assert!(image.left >= area.left && image.right <= area.right && image.top >= area.top + TITLE_H && image.bottom <= area.bottom);
                for (other, _) in &cells[i + 1..] {
                    assert!(area.right <= other.left + 0.01 || area.bottom <= other.top + 0.01);
                }
            }
            let first = cells[0].1;
            assert!(((first.right - first.left) / (first.bottom - first.top) - 1920.0 / 1040.0).abs() < 0.01);
        }
    }

    #[test]
    fn many_windows_shrink_and_then_are_left_out() {
        let (few, _) = arrange(&[(1600.0, 900.0); 4], false, 1000.0);
        assert_eq!(few.len(), 4);
        let (many, (w, _)) = arrange(&[(1600.0, 900.0); 30], false, 1000.0);
        assert!(many.len() > 4 && many.len() < 30 && w <= 1000.0);
    }

    #[test]
    fn it_goes_next_to_the_icon() {
        let work = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let icon = RECT { left: 900, top: 1010, right: 950, bottom: 1060 };
        assert_eq!(next_to(icon, Way::Down, (400, 200), 14, work), POINT { x: 725, y: 796 });
        let corner = RECT { left: 10, top: 1010, right: 60, bottom: 1060 };
        assert_eq!(next_to(corner, Way::Down, (400, 200), 14, work).x, 4);
        assert_eq!(next_to(corner, Way::Left, (300, 300), 14, work), POINT { x: 74, y: 776 });
    }
}
