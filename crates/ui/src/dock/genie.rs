//! Windows go into their icon in the Dock when they are minimized and come out
//! of it, like on a Mac.
//!
//! Windows doesn't let anyone bend someone else's window, so what moves is a
//! picture of it, on a thread of its own: the picture is taken when the minimize
//! button is pressed (or the icon in the Dock clicked), the window minimizes
//! behind it with no animation, and the picture travels. The last ones are kept,
//! small, for the way back. With no picture there is no effect, and the window
//! just goes.

use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{DwmFlush, DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, GetMonitorInfoW, MonitorFromWindow, ReleaseDC, SelectObject,
    BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HDC, MONITORINFO, MONITOR_DEFAULTTONEAREST, SRCCOPY,
};
use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetAncestor, GetForegroundWindow, GetWindowLongPtrW, GetWindowPlacement,
    GetWindowRect, IsHungAppWindow, IsIconic, IsWindow, IsZoomed, PeekMessageW, PostMessageW, RegisterClassW, SetWindowPos, ShowWindow,
    SystemParametersInfoW, WindowFromPoint, ANIMATIONINFO, GA_ROOT, GWL_STYLE, HWND_TOPMOST, MSG, PM_REMOVE, SC_MINIMIZE, SPI_GETANIMATION,
    SPI_SETANIMATION, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, WINDOWPLACEMENT, WM_SYSCOMMAND,
    WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_MINIMIZEBOX, WS_POPUP,
};

use super::apps;
use super::warp::{self, Canvas, Effect, Path, Picture, Shape, Span, Way};
use crate::gfx::Surface;

/// How long it takes, in seconds. With Shift held, slowly, as on a Mac.
const DOWN: f32 = 0.42;
const UP: f32 = 0.36;
const SLOW: f32 = 7.0;
/// Pictures kept for the way back, and the most pixels in each one.
const KEPT: usize = 4;
const KEPT_PIXELS: usize = 1_100_000;
/// A picture taken when pressing the button is good for this long.
const FRESH: Duration = Duration::from_secs(3);
/// Where the minimize button can be: this far from the top and from the right
/// (DIPs).
const BUTTON_AREA: (i32, i32) = (56, 260);
/// `PW_RENDERFULLCONTENT`: also what is drawn with the graphics card.
const FULL_CONTENT: PRINT_WINDOW_FLAGS = PRINT_WINDOW_FLAGS(2);

/// Where a window goes: its icon (screen px) and the edge the Dock is on.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Goal {
    pub icon: RECT,
    pub way: Way,
}

enum Command {
    Effect(Effect),
    /// The left button went down there.
    Pressed(POINT),
    /// Minimize this window.
    Minimize(isize, Goal),
    /// It is being minimized by someone else.
    Minimizing(isize, Goal),
    Restore(isize, Goal),
    /// It came back by another way.
    Restored(isize),
}

/// Handle to the thread. When dropped, everything is left as it was.
pub struct Genie {
    commands: Option<Sender<Command>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Genie {
    /// `dock`: the picture goes behind it.
    pub fn new(dock: HWND, effect: Effect) -> Option<Self> {
        let (tx, rx) = mpsc::channel();
        let dock = dock.0 as isize;
        let thread = std::thread::Builder::new().name("genie".into()).spawn(move || Worker::new(dock, effect).run(rx)).ok()?;
        Some(Self { commands: Some(tx), thread: Some(thread) })
    }

    fn send(&self, command: Command) {
        if let Some(tx) = &self.commands {
            let _ = tx.send(command);
        }
    }

    pub fn set_effect(&self, effect: Effect) {
        self.send(Command::Effect(effect));
    }

    pub fn pressed(&self, at: POINT) {
        self.send(Command::Pressed(at));
    }

    pub fn minimize(&self, hwnd: isize, goal: Goal) {
        self.send(Command::Minimize(hwnd, goal));
    }

    pub fn minimizing(&self, hwnd: isize, goal: Goal) {
        self.send(Command::Minimizing(hwnd, goal));
    }

    pub fn restore(&self, hwnd: isize, goal: Goal) {
        self.send(Command::Restore(hwnd, goal));
    }

    pub fn restored(&self, hwnd: isize) {
        self.send(Command::Restored(hwnd));
    }
}

impl Drop for Genie {
    fn drop(&mut self) {
        self.commands = None;
        if let Some(thread) = self.thread.take() {
            // It may be waiting for this one to bring a window: don't wait forever.
            let limit = Instant::now() + Duration::from_millis(600);
            while !thread.is_finished() && Instant::now() < limit {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
    }
}

/// The Windows animation for minimizing, which would be seen behind the picture.
/// It isn't saved anywhere: at worst it lasts until signing out.
struct WindowsAnimation {
    was_on: bool,
}

impl WindowsAnimation {
    fn take() -> Self {
        let mut info = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
        let read = unsafe { SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, Some((&raw mut info).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        let this = Self { was_on: read.is_ok() && info.iMinAnimate != 0 };
        this.set(false);
        this
    }

    fn set(&self, on: bool) {
        if !self.was_on {
            return;
        }
        let mut info = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: i32::from(on) };
        let set = unsafe { SystemParametersInfoW(SPI_SETANIMATION, info.cbSize, Some((&raw mut info).cast()), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)) };
        if let Err(err) = set {
            tracing::debug!("minimize animation: {err}");
        }
    }
}

impl Drop for WindowsAnimation {
    fn drop(&mut self) {
        self.set(true);
    }
}

/// A picture of a window and where it was (screen px).
struct Shot {
    hwnd: isize,
    rect: RECT,
    /// Where Windows would put it back, to know whether it is still the same place.
    place: Place,
    picture: Picture,
    at: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Place {
    normal: RECT,
    maximized: bool,
}

struct Worker {
    dock: isize,
    effect: Effect,
    animation: WindowsAnimation,
    /// Taken when pressing, in case the click minimizes the window.
    ready: Option<Shot>,
    kept: Vec<Shot>,
    /// Commands that arrived in the middle of an animation.
    waiting: std::collections::VecDeque<Command>,
    /// The window minimized from here: Windows will tell about it too.
    own: Option<isize>,
}

impl Worker {
    fn new(dock: isize, effect: Effect) -> Self {
        Self { dock, effect, animation: WindowsAnimation::take(), ready: None, kept: Vec::new(), waiting: Default::default(), own: None }
    }

    fn run(mut self, commands: Receiver<Command>) {
        loop {
            let command = match self.waiting.pop_front() {
                Some(command) => command,
                None if self.ready.is_some() => match commands.recv_timeout(FRESH) {
                    Ok(command) => command,
                    Err(mpsc::RecvTimeoutError::Timeout) => {
                        self.ready = None;
                        continue;
                    }
                    Err(mpsc::RecvTimeoutError::Disconnected) => return,
                },
                None => match commands.recv() {
                    Ok(command) => command,
                    Err(_) => return,
                },
            };
            self.attend(command, &commands);
        }
    }

    fn attend(&mut self, command: Command, commands: &Receiver<Command>) {
        match command {
            Command::Effect(effect) => self.effect = effect,
            Command::Pressed(at) => self.ready = window_with_button(at).and_then(shoot),
            Command::Minimize(hwnd, goal) => {
                let shot = shoot(HWND(hwnd as _));
                self.own = Some(hwnd);
                match shot {
                    Some(shot) => self.travel(shot, goal, true, true, commands),
                    None => minimize(hwnd),
                }
            }
            Command::Minimizing(hwnd, _) if self.own == Some(hwnd) => self.own = None,
            Command::Minimizing(hwnd, goal) => {
                if let Some(shot) = self.ready.take_if(|s| s.hwnd == hwnd && s.at.elapsed() < FRESH) {
                    self.travel(shot, goal, true, false, commands);
                }
            }
            Command::Restore(hwnd, goal) => {
                let found = self.kept.iter().position(|s| s.hwnd == hwnd).map(|i| self.kept.remove(i));
                match found.filter(|s| place_of(hwnd) == Some(s.place)) {
                    Some(shot) => self.travel(shot, goal, false, false, commands),
                    None => {
                        // Without a picture, as Windows does it.
                        self.animation.set(true);
                        apps::bring(HWND(hwnd as _));
                        std::thread::sleep(Duration::from_millis(350));
                        self.animation.set(false);
                    }
                }
            }
            Command::Restored(hwnd) => self.kept.retain(|s| s.hwnd != hwnd),
        }
    }

    /// The picture goes to the Dock (`down`) or comes back from it. `minimize_it`:
    /// the window is still there and has to go behind the picture.
    fn travel(&mut self, shot: Shot, goal: Goal, mut down: bool, minimize_it: bool, commands: &Receiver<Command>) {
        let hwnd = shot.hwnd;
        let Some(mut sheet) = Sheet::new(self.dock, &shot, goal, self.effect) else {
            if minimize_it {
                minimize(hwnd);
            } else if !down {
                apps::bring(HWND(hwnd as _));
            }
            return;
        };
        let slow = if unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) } < 0 { SLOW } else { 1.0 };
        let mut t = if down { 0.0 } else { 1.0 };
        sheet.show(&shot.picture, t);
        if minimize_it {
            // The picture has to be on screen before the window goes.
            flush();
            flush();
            minimize(hwnd);
        }
        let mut last = Instant::now();
        loop {
            flush();
            pump();
            // Clicked again on the way: it turns around.
            let gone = loop {
                let command = match commands.try_recv() {
                    Ok(command) => command,
                    Err(err) => break err == mpsc::TryRecvError::Disconnected,
                };
                match command {
                    Command::Minimizing(h, _) if h == hwnd => self.own = None,
                    Command::Restore(h, _) if h == hwnd => down = false,
                    Command::Minimize(h, _) if h == hwnd => down = true,
                    // The pictures aren't taken in the middle of the way.
                    Command::Pressed(_) => {}
                    other => self.waiting.push_back(other),
                }
            };
            let now = Instant::now();
            // A late frame doesn't skip a piece of the way.
            let dt = (now - last).as_secs_f32().min(0.034);
            last = now;
            t += if down { dt / (DOWN * slow) } else { -dt / (UP * slow) };
            t = t.clamp(0.0, 1.0);
            sheet.show(&shot.picture, t);
            // If something else is waiting, this one is over.
            if (down && t >= 1.0) || (!down && t <= 0.0) || !self.waiting.is_empty() || gone {
                break;
            }
        }
        if down {
            drop(sheet);
            self.keep(shot);
            return;
        }
        apps::bring(HWND(hwnd as _));
        // The picture stays until the window is drawn below it.
        let limit = Instant::now() + Duration::from_millis(250);
        while unsafe { IsIconic(HWND(hwnd as _)) }.as_bool() && Instant::now() < limit {
            flush();
            pump();
        }
        for _ in 0..3 {
            flush();
        }
    }

    fn keep(&mut self, shot: Shot) {
        self.kept.retain(|s| s.hwnd != shot.hwnd && unsafe { IsWindow(HWND(s.hwnd as _)) }.as_bool());
        if self.kept.len() >= KEPT {
            self.kept.remove(0);
        }
        self.kept.push(Shot { picture: shot.picture.small(KEPT_PIXELS), ..shot });
    }
}

/// Waits for the next refresh of the screen.
fn flush() {
    if unsafe { DwmFlush() }.is_err() {
        std::thread::sleep(Duration::from_millis(16));
    }
}

/// Attends to what Windows says to the picture's window.
fn pump() {
    let mut msg = MSG::default();
    unsafe {
        while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
            DispatchMessageW(&msg);
        }
    }
}

fn minimize(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(HWND(hwnd as _), WM_SYSCOMMAND, windows::Win32::Foundation::WPARAM(SC_MINIMIZE as usize), None);
    }
}

fn place_of(hwnd: isize) -> Option<Place> {
    let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(HWND(hwnd as _), &mut p) }.ok()?;
    /// `WPF_RESTORETOMAXIMIZED` and `SW_SHOWMAXIMIZED`.
    const TO_MAXIMIZED: u32 = 2;
    const SHOW_MAXIMIZED: u32 = 3;
    Some(Place { normal: p.rcNormalPosition, maximized: p.showCmd == SHOW_MAXIMIZED || (p.showCmd == 2 && p.flags.0 & TO_MAXIMIZED != 0) })
}

/// The window whose minimize button may be there. Many draw their own, so any
/// click in that corner counts.
fn window_with_button(at: POINT) -> Option<HWND> {
    unsafe {
        let root = GetAncestor(WindowFromPoint(at), GA_ROOT);
        if root.is_invalid() || GetWindowLongPtrW(root, GWL_STYLE) as u32 & WS_MINIMIZEBOX.0 == 0 {
            return None;
        }
        let frame = frame_of(root)?;
        let dip = |v: i32| v * GetDpiForWindow(root).max(96) as i32 / 96;
        let near = at.y - frame.top <= dip(BUTTON_AREA.0) && frame.right - at.x <= dip(BUTTON_AREA.1);
        near.then_some(root)
    }
}

/// What is seen of a window: without the invisible borders and, maximized,
/// without what is left outside the screen.
fn frame_of(hwnd: HWND) -> Option<RECT> {
    let mut r = RECT::default();
    unsafe {
        let frame = DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, (&raw mut r).cast(), std::mem::size_of::<RECT>() as u32);
        if frame.is_err() {
            GetWindowRect(hwnd, &mut r).ok()?;
        }
        if IsZoomed(hwnd).as_bool() {
            let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            if GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool() {
                let m = info.rcMonitor;
                r = RECT { left: r.left.max(m.left), top: r.top.max(m.top), right: r.right.min(m.right), bottom: r.bottom.min(m.bottom) };
            }
        }
    }
    (r.right - r.left > 40 && r.bottom - r.top > 20).then_some(r)
}

/// Takes the picture of a window.
fn shoot(hwnd: HWND) -> Option<Shot> {
    unsafe {
        if IsIconic(hwnd).as_bool() || IsHungAppWindow(hwnd).as_bool() {
            return None;
        }
        let place = place_of(hwnd.0 as isize)?;
        let rect = frame_of(hwnd)?;
        let mut whole = RECT::default();
        GetWindowRect(hwnd, &mut whole).ok()?;
        let (w, h) = ((rect.right - rect.left) as usize, (rect.bottom - rect.top) as usize);
        let mut pixels = grab(whole, rect, |dc| PrintWindow(hwnd, dc, FULL_CONTENT).as_bool()).filter(|p| !blank(p));
        if pixels.is_none() && GetForegroundWindow() == hwnd {
            // Some don't let themselves be drawn: what is seen on the screen.
            pixels = grab(rect, rect, |dc| {
                let screen = GetDC(None);
                let done = BitBlt(dc, 0, 0, w as i32, h as i32, screen, rect.left, rect.top, SRCCOPY).is_ok();
                ReleaseDC(None, screen);
                done
            })
            .filter(|p| !blank(p));
        }
        let mut pixels = pixels?;
        if !IsZoomed(hwnd).as_bool() && !kyse_core::modules::windows_10() {
            round_corners(&mut pixels, w, h, 8.0 * GetDpiForWindow(hwnd).max(96) as f32 / 96.0);
        }
        Some(Shot { hwnd: hwnd.0 as isize, rect, place, picture: Picture::new(w, h, pixels)?, at: Instant::now() })
    }
}

/// Draws in a bitmap the size of `whole` and keeps the part in `part`, opaque.
unsafe fn grab(whole: RECT, part: RECT, draw: impl FnOnce(HDC) -> bool) -> Option<Vec<u32>> {
    let (w, h) = (whole.right - whole.left, whole.bottom - whole.top);
    if w <= 0 || h <= 0 || w as i64 * h as i64 > 64_000_000 {
        return None;
    }
    let dc = CreateCompatibleDC(None);
    let info = BITMAPINFO {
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
    let mut bits = std::ptr::null_mut();
    let Ok(bitmap) = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, None, 0) else {
        let _ = DeleteDC(dc);
        return None;
    };
    let old = SelectObject(dc, bitmap);
    let done = draw(dc);
    let _ = windows::Win32::Graphics::Gdi::GdiFlush();
    let out = done.then(|| {
        let all = std::slice::from_raw_parts(bits as *const u32, (w * h) as usize);
        let mut out = Vec::with_capacity(((part.right - part.left) * (part.bottom - part.top)) as usize);
        for y in part.top..part.bottom {
            for x in part.left..part.right {
                let (x, y) = ((x - whole.left).clamp(0, w - 1), (y - whole.top).clamp(0, h - 1));
                out.push(all[(y * w + x) as usize] | 0xff00_0000);
            }
        }
        out
    });
    SelectObject(dc, old);
    let _ = DeleteObject(bitmap);
    let _ = DeleteDC(dc);
    out
}

/// A single color everywhere: the window didn't draw itself.
fn blank(pixels: &[u32]) -> bool {
    let step = (pixels.len() / 4096).max(1);
    pixels.iter().step_by(step).all(|p| *p == pixels[0])
}

/// The rounded corners of Windows 11, which aren't in the picture.
fn round_corners(pixels: &mut [u32], w: usize, h: usize, radius: f32) {
    let r = radius.ceil() as usize;
    if w < 2 * r || h < 2 * r {
        return;
    }
    for y in 0..r {
        for x in 0..r {
            let (dx, dy) = (radius - x as f32 - 0.5, radius - y as f32 - 0.5);
            let cover = (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0);
            if cover >= 1.0 {
                continue;
            }
            for i in [y * w + x, y * w + w - 1 - x, (h - 1 - y) * w + x, (h - 1 - y) * w + w - 1 - x] {
                pixels[i] = warp::fade(pixels[i], (cover * 256.0) as u32);
            }
        }
    }
}

/// The window with the picture. It is only there while something moves.
struct Sheet {
    hwnd: HWND,
    surface: Surface,
    origin: POINT,
    way: Way,
    path: Path,
    /// The rows drawn in the last frame.
    drawn: Option<(usize, usize)>,
}

impl Sheet {
    fn new(dock: isize, shot: &Shot, goal: Goal, effect: Effect) -> Option<Self> {
        // From the window to its icon.
        let (r, i) = (shot.rect, goal.icon);
        let area = RECT { left: r.left.min(i.left), top: r.top.min(i.top), right: r.right.max(i.right), bottom: r.bottom.max(i.bottom) };
        let (w, h) = (area.right - area.left, area.bottom - area.top);
        let surface = Surface::new(w, h).ok()?;
        let down = |v: i32, from: i32| (v - from) as f32;
        let rows = |r: &RECT| Span::new(down(r.top, area.top), down(r.bottom, area.top));
        let columns = |r: &RECT| match goal.way {
            Way::Left => Span::new(down(area.right, r.right), down(area.right, r.left)),
            _ => Span::new(down(r.left, area.left), down(r.right, area.left)),
        };
        let middle = |s: Span| (s.from + s.to) / 2.0;
        let path = match goal.way {
            Way::Down => Path { effect, along: rows(&r), across: columns(&r), icon: middle(rows(&i)), icon_across: columns(&i) },
            Way::Left | Way::Right => Path { effect, along: columns(&r), across: rows(&r), icon: middle(columns(&i)), icon_across: rows(&i) },
        };
        let hwnd = create_window()?;
        unsafe {
            let above = if IsWindow(HWND(dock as _)).as_bool() { HWND(dock as _) } else { HWND_TOPMOST };
            let _ = SetWindowPos(hwnd, above, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
        Some(Self { hwnd, surface, origin: POINT { x: area.left, y: area.top }, way: goal.way, path, drawn: None })
    }

    fn show(&mut self, picture: &Picture, t: f32) {
        let shape = self.path.at(t);
        let all = if self.way == Way::Down { self.surface.height } else { self.surface.width } as usize;
        let now = rows_of(&shape, all);
        let rows = self.drawn.map_or((0, all), |was| (was.0.min(now.0), was.1.max(now.1)));
        let (w, h) = (self.surface.width, self.surface.height);
        // The surface stays put while the canvas is used.
        let canvas = unsafe { Canvas::new(self.surface.bits(), w as usize, h as usize) };
        warp::draw(&canvas, self.way, picture, &shape, rows);
        let (from, to) = (rows.0 as i32, rows.1 as i32);
        let dirty = match self.way {
            Way::Down => RECT { left: 0, top: from, right: w, bottom: to },
            Way::Right => RECT { left: from, top: 0, right: to, bottom: h },
            Way::Left => RECT { left: w - to, top: 0, right: w - from, bottom: h },
        };
        let done = match self.drawn {
            Some(_) if to > from => self.surface.present_dirty(self.hwnd, self.origin, 1.0, dirty),
            Some(_) => Ok(()),
            None => self.surface.present(self.hwnd, self.origin, 1.0),
        };
        if let Err(err) = done {
            tracing::debug!("minimizing: {err:#}");
        }
        if self.drawn.is_none() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        self.drawn = Some(now);
    }
}

fn rows_of(shape: &Shape, all: usize) -> (usize, usize) {
    let from = shape.along.from.floor().max(0.0) as usize;
    let to = shape.along.to.ceil().max(0.0) as usize;
    (from.min(all), to.min(all))
}

impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
        pump();
    }
}

/// Clicks go through it.
fn create_window() -> Option<HWND> {
    unsafe {
        let instance = windows::Win32::System::LibraryLoader::GetModuleHandleW(None).ok()?;
        let class = w!("Kyse.Minimizing");
        // From the second time on it already exists.
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(sheet_proc), hInstance: instance.into(), lpszClassName: class, ..Default::default() });
        let ex = WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
        CreateWindowExW(ex, class, w!(""), WS_POPUP, 0, 0, 1, 1, None, None, instance, None).ok()
    }
}

unsafe extern "system" fn sheet_proc(
    hwnd: HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
