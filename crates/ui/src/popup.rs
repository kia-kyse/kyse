//! Windows with a thread of their own: the control center, the grid with every
//! app, the Downloads fan and the desktop widgets.
//!
//! Each one brings its drawing and its message loop, so opening one doesn't touch
//! the rest of the interface, and when it closes nothing of it stays in memory.
//! At rest the thread sleeps; it only draws when something changed, and at the
//! display's pace while something moves.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyhow::Result;
use kyse_core::{AppearanceConfig, APP_NAME};
use windows::core::HSTRING;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, LoadCursorW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW,
    RegisterClassExW, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage, HWND_BOTTOM, IDC_ARROW, MA_NOACTIVATE, MSG, PM_REMOVE,
    QS_ALLINPUT, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOWNOACTIVATE, WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_SETTINGCHANGE, WNDCLASSEXW,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use crate::gfx::{Gfx, Painter, Surface};
use crate::screen::Geometry;
use crate::theme::{self, Palette};

/// Lives in `Win32::UI::Controls`.
const WM_MOUSELEAVE: u32 = 0x02A3;
/// Something the view waits for arrived (from another thread).
pub(crate) const WM_WAKE: u32 = WM_APP + 1;
/// Close, with its animation.
const WM_LEAVE: u32 = WM_APP + 2;
/// From another thread to the interface: `lparam` is a `Box<Ask>`.
pub(crate) const WM_ASK: u32 = WM_APP + 16;
/// The click that takes the focus away closes it; if it was on what opens it, it
/// doesn't have to open again.
const REOPEN_GUARD: Duration = Duration::from_millis(250);

/// What one of these windows asks of the rest of Kyse.
pub(crate) enum Ask {
    Event(crate::UiEvent),
    Toggle(crate::panel::Field),
    Settings,
    /// Bring this window to the front.
    Bring(isize),
}

/// The window that attends to the [`Ask`]s.
static DESK: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

pub(crate) fn set_desk(hwnd: HWND) {
    DESK.store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
}

pub(crate) fn ask(what: Ask) {
    let desk = HWND(DESK.load(std::sync::atomic::Ordering::Relaxed) as _);
    let what = Box::into_raw(Box::new(what));
    unsafe {
        if desk.is_invalid() || PostMessageW(desk, WM_ASK, WPARAM(0), LPARAM(what as isize)).is_err() {
            drop(Box::from_raw(what));
        }
    }
}

/// Takes back what [`ask`] sent.
///
/// # Safety
/// `lparam` is the one of a [`WM_ASK`] and is used only once.
pub(crate) unsafe fn asked(lparam: LPARAM) -> Ask {
    *Box::from_raw(lparam.0 as *mut Ask)
}

/// What happens to the window. Positions in DIPs, from its corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Event {
    Move(f32, f32),
    Leave,
    Down(f32, f32),
    Up(f32, f32),
    /// Notches, positive upward.
    Wheel(f32),
    Char(char),
    Key(u16),
    /// Close: another window has the keyboard now, or it was asked for.
    Close,
    /// Something it waits for arrived.
    Wake,
    /// Every [`View::every`].
    Tick,
    /// Another size or place of the display.
    Screen,
}

/// The things that don't change while a window is open.
pub(crate) struct Env {
    pub hwnd: HWND,
    pub geo: Geometry,
    /// Pixels in each DIP, with Windows' text size.
    pub scale: f32,
}

impl Env {
    pub fn px(&self, dips: f32) -> i32 {
        (dips * self.scale).round() as i32
    }

    /// The main display without the taskbar, in DIPs.
    pub fn room(&self) -> (f32, f32) {
        let w = self.geo.work;
        ((w.right - w.left) as f32 / self.scale, (w.bottom - w.top) as f32 / self.scale)
    }
}

pub(crate) trait View {
    /// Corner on screen (px), size in DIPs and opacity.
    fn place(&self, env: &Env) -> (POINT, (f32, f32), f32);
    /// Time went by. `true` while something is still moving.
    fn step(&mut self, dt: f32) -> bool;
    fn draw(&self, p: &Painter, pal: &Palette);
    /// `true` if it has to be drawn again.
    fn on(&mut self, event: Event, env: &Env, gfx: &Gfx) -> bool;
    /// It finished closing.
    fn over(&self) -> bool;
    /// To look at something every so often.
    fn every(&self) -> Option<Duration> {
        None
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Takes the keyboard, and closes when it loses it.
    Menu,
    /// Goes with a menu: the mouse on it is the menu's.
    Behind,
    /// On the desktop, under every window.
    Desktop,
}

struct Open {
    title: &'static str,
    hwnd: isize,
    closed: Option<Instant>,
}

static OPEN: Mutex<Vec<Open>> = Mutex::new(Vec::new());

fn note(title: &'static str, hwnd: isize) {
    let mut all = OPEN.lock().unwrap();
    all.retain(|o| o.title != title);
    all.push(Open { title, hwnd, closed: (hwnd == 0).then(Instant::now) });
}

/// The window with this title, if it is open.
pub(crate) fn window(title: &str) -> Option<HWND> {
    let all = OPEN.lock().unwrap();
    all.iter().find(|o| o.title == title && o.hwnd != 0).map(|o| HWND(o.hwnd as _))
}

/// Tells it that something it waits for arrived.
pub(crate) fn wake(title: &str) {
    if let Some(hwnd) = window(title) {
        post_wake(hwnd.0 as isize);
    }
}

pub(crate) fn post_wake(hwnd: isize) {
    unsafe {
        let _ = PostMessageW(HWND(hwnd as _), WM_WAKE, WPARAM(0), LPARAM(0));
    }
}

/// Closes it. `false` if it wasn't open.
pub(crate) fn close(title: &str) -> bool {
    let Some(hwnd) = window(title) else { return false };
    unsafe { PostMessageW(hwnd, WM_LEAVE, WPARAM(0), LPARAM(0)).is_ok() }
}

/// Opens it, or closes it if it was open. `make` runs on its thread.
pub(crate) fn toggle<V: View>(title: &'static str, look: &AppearanceConfig, make: impl FnOnce(&Env, &Gfx) -> Option<V> + Send + 'static) {
    let just_closed = OPEN.lock().unwrap().iter().any(|o| o.title == title && o.closed.is_some_and(|t| t.elapsed() < REOPEN_GUARD));
    if close(title) || just_closed {
        return;
    }
    open(title, Kind::Menu, look, make);
}

pub(crate) fn open<V: View>(title: &'static str, kind: Kind, look: &AppearanceConfig, make: impl FnOnce(&Env, &Gfx) -> Option<V> + Send + 'static) {
    let look = look.clone();
    let started = std::thread::Builder::new().name(title.to_lowercase()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        if let Err(err) = run(title, kind, &look, make) {
            tracing::warn!("{title}: {err:#}");
        }
        note(title, 0);
        unsafe { CoUninitialize() };
    });
    if let Err(err) = started {
        tracing::warn!("{title}: {err}");
    }
}

thread_local! {
    static EVENTS: RefCell<VecDeque<Raw>> = const { RefCell::new(VecDeque::new()) };
}

/// Like [`Event`], still in px.
enum Raw {
    Mouse(fn(f32, f32) -> Event, i32, i32),
    Plain(Event),
    Setting,
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let push = |raw: Raw| EVENTS.with_borrow_mut(|q| q.push_back(raw));
    let at = |event: fn(f32, f32) -> Event| Raw::Mouse(event, (lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32);
    match msg {
        WM_MOUSEMOVE => {
            let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            let _ = TrackMouseEvent(&mut track);
            push(at(Event::Move));
        }
        WM_MOUSELEAVE => push(Raw::Plain(Event::Leave)),
        WM_LBUTTONDOWN => {
            SetCapture(hwnd);
            push(at(Event::Down));
        }
        WM_LBUTTONUP => {
            let _ = ReleaseCapture();
            push(at(Event::Up));
        }
        WM_MOUSEWHEEL => push(Raw::Plain(Event::Wheel((wparam.0 >> 16) as i16 as f32 / 120.0))),
        WM_CHAR => {
            for c in crate::typed::text(hwnd, wparam.0 as u16).chars() {
                push(Raw::Plain(Event::Char(c)));
            }
        }
        WM_KEYDOWN => push(Raw::Plain(Event::Key(wparam.0 as u16))),
        // It lost the keyboard to a window that isn't one of its own.
        WM_ACTIVATE if wparam.0 & 0xFFFF == 0 => {
            push(Raw::Plain(Event::Close));
        }
        WM_LEAVE | WM_CLOSE => push(Raw::Plain(Event::Close)),
        WM_WAKE => push(Raw::Plain(Event::Wake)),
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => push(Raw::Setting),
        WM_MOUSEACTIVATE if crate::window::never_activates(hwnd) => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(hwnd, msg, wparam, lparam),
    }
    LRESULT(0)
}

/// A layered window that sends its messages to the view of this thread.
pub(crate) fn create(title: &str, kind: Kind) -> Result<HWND> {
    static CLASS: OnceLock<HSTRING> = OnceLock::new();
    unsafe {
        let instance = HINSTANCE::from(GetModuleHandleW(None)?);
        let class = CLASS.get_or_init(|| {
            let name = HSTRING::from(format!("{APP_NAME}.Popup"));
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(wndproc),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: windows::core::PCWSTR(name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            name
        });
        let more = match kind {
            Kind::Menu => WS_EX_TOPMOST,
            Kind::Behind => WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            Kind::Desktop => WS_EX_NOACTIVATE,
        };
        let title = HSTRING::from(format!("{APP_NAME} {title}"));
        Ok(CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | more, class, &title, WS_POPUP, 0, 0, 1, 1, None, None, instance, None)?)
    }
}

/// Waits for the next refresh of the screen.
fn flush() {
    if unsafe { DwmFlush() }.is_err() {
        std::thread::sleep(Duration::from_millis(16));
    }
}

fn environment(hwnd: HWND) -> Env {
    let geo = Geometry::current();
    Env { hwnd, geo, scale: geo.scale() * theme::text_scale() }
}

struct OwnWindow(HWND);

impl Drop for OwnWindow {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.0);
        }
    }
}

fn run<V: View>(title: &'static str, kind: Kind, look: &AppearanceConfig, make: impl FnOnce(&Env, &Gfx) -> Option<V>) -> Result<()> {
    let own = OwnWindow(create(title, kind)?);
    let hwnd = own.0;
    note(title, hwnd.0 as isize);
    let mut env = environment(hwnd);
    let mut gfx = Gfx::new(env.geo.dpi)?;
    let mut pal = Palette::with(look);
    let Some(mut view) = make(&env, &gfx) else { return Ok(()) };
    let mut surface = Surface::new(1, 1)?;
    let (mut visible, mut dirty, mut moving) = (false, true, true);
    let mut last = Instant::now();
    let mut ticked = Instant::now();
    loop {
        // Messages first.
        let mut msg = MSG::default();
        while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
            if msg.message == WM_QUIT {
                return Ok(());
            }
            unsafe {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while let Some(raw) = EVENTS.with_borrow_mut(|q| q.pop_front()) {
            let event = match raw {
                Raw::Mouse(event, x, y) => event(x as f32 / env.scale, y as f32 / env.scale),
                Raw::Plain(event) => event,
                Raw::Setting => {
                    theme::refresh_motion();
                    let now = environment(hwnd);
                    let new = Palette::with(look);
                    if now.geo == env.geo && now.scale == env.scale && new == pal {
                        continue;
                    }
                    if now.geo.dpi != env.geo.dpi {
                        gfx = Gfx::new(now.geo.dpi)?;
                    }
                    (env, pal) = (now, new);
                    dirty = true;
                    Event::Screen
                }
            };
            dirty |= view.on(event, &env, &gfx);
        }
        if let Some(every) = view.every() {
            if ticked.elapsed() >= every {
                ticked = Instant::now();
                dirty |= view.on(Event::Tick, &env, &gfx);
            }
        }
        if dirty || moving {
            let now = Instant::now();
            // After being still, the first step is a normal one.
            let dt = if moving { (now - last).as_secs_f32().min(0.05) } else { 1.0 / 60.0 };
            last = now;
            moving = view.step(dt);
            dirty = false;
            if view.over() {
                return Ok(());
            }
            let (corner, (w, h), alpha) = view.place(&env);
            let (w, h) = (env.px(w).max(1), env.px(h).max(1));
            if (surface.width, surface.height) != (w, h) {
                surface = Surface::new(w, h)?;
            }
            gfx.frame_zoomed(&surface, env.scale / env.geo.scale(), |p| view.draw(p, &pal))?;
            surface.present(hwnd, corner, alpha)?;
            if !visible {
                visible = true;
                unsafe {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    match kind {
                        Kind::Menu => {
                            let _ = SetForegroundWindow(hwnd);
                        }
                        Kind::Behind => {}
                        Kind::Desktop => {
                            let _ = SetWindowPos(hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                        }
                    }
                }
            }
        }
        if moving {
            flush();
        } else if !dirty {
            let wait = view.every().map_or(u32::MAX, |e| e.saturating_sub(ticked.elapsed()).as_millis() as u32 + 1);
            unsafe { MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT) };
        }
    }
}

/// Where a menu of this width goes under (or over) a point, without leaving the
/// display. `room`: what the shadow takes on each side, in px.
pub(crate) fn beside(at: POINT, size: (i32, i32), room: i32, work: RECT) -> POINT {
    let x = (at.x - size.0 / 2).clamp(work.left - room, (work.right - size.0 + room).max(work.left - room));
    let y = if at.y < (work.top + work.bottom) / 2 { at.y - room } else { at.y - size.1 + room };
    POINT { x, y: y.clamp(work.top - room, (work.bottom - size.1 + room).max(work.top - room)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_menu_stays_on_the_display() {
        let work = RECT { left: 0, top: 34, right: 1920, bottom: 1080 };
        assert_eq!(beside(POINT { x: 1900, y: 40 }, (400, 500), 24, work), POINT { x: 1544, y: 16 });
        assert_eq!(beside(POINT { x: 5, y: 1070 }, (400, 500), 24, work), POINT { x: -24, y: 594 });
        // Taller than the display: from the top.
        assert_eq!(beside(POINT { x: 900, y: 40 }, (400, 2000), 24, work).y, 10);
    }
}
