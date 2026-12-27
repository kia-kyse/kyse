//! Global keyboard and mouse hooks, on their own thread so they never delay the
//! system's input even if the UI is busy:
//!
//! - Caps Lock / Num Lock → alert on the island.
//! - Hot corners: leaving the mouse in a corner runs its action.
//! - Drags with the left button → the island offers itself as a shelf.
//! - Text expansion: a typed trigger (`;date`) is replaced by its text.
//! - Filters for unwanted repeated clicks and key presses.
//! - Cleaning mode: swallows the whole keyboard and mouse.
//! - Quick accents: hold a letter and press Space (or ← →).
//! - Ctrl twice in a row: find the mouse.
//! - Highlight clicks: where each button is pressed and released.
//! - Zones: dragging a window (with or without Shift) and where it is dropped.
//! - Preview: Space (or Ctrl+Space) on a file in File Explorer.
//! - Alt + drag: move a window (right button: resize it).
//! - Alt + `: next window of the same app.
//! - Holding only Ctrl: shortcut cheat sheet.
//! - Mouse side buttons: do what was chosen instead of back and forward.
//!
//! The hooks are only installed if some feature needs them.

use std::cell::RefCell;
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use kyse_core::{ButtonAction, CopilotKey, Corner, CornerAction, HotCornersConfig, PeekKey, Snippet};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, SendInput, ToUnicodeEx, INPUT, INPUT_0, INPUT_KEYBOARD,
    KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, VIRTUAL_KEY, VK_APPS, VK_BACK, VK_CAPITAL, VK_CONTROL,
    VK_DELETE, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LBUTTON, VK_LCONTROL, VK_LEFT, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_MENU,
    VK_NEXT, VK_NUMLOCK, VK_PRIOR, VK_RBUTTON, VK_RCONTROL, VK_RETURN, VK_RIGHT, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_SPACE,
    VK_TAB, VK_UP,
};
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetAncestor, GetClassNameW, GetWindowRect, IsZoomed, SetWindowPos, ShowWindowAsync, WindowFromPoint,
    GA_ROOT, SWP_ASYNCWINDOWPOS, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, GetForegroundWindow, GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId, KillTimer,
    PostMessageW, PostThreadMessageW, SetTimer, SetWindowsHookExW, UnhookWindowsHookEx, GUITHREADINFO, GUI_INMOVESIZE,
    HHOOK, HWND_BROADCAST, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG, MSLLHOOKSTRUCT, SC_MONITORPOWER, WH_KEYBOARD_LL,
    WH_MOUSE_LL, WM_APP, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEHWHEEL, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN,
    WM_RBUTTONUP, WM_SYSCOMMAND, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

/// What the hooks tell the main thread.
#[derive(Debug, Clone)]
pub enum HookEvent {
    LockKey { caps: bool, on: bool },
    Drag(bool),
    /// The left button went down, for the Dock's effect when minimizing.
    Pressed(POINT),
    /// In cleaning mode both Ctrl keys were held: leave.
    CleaningExit,
    /// Accent bar: variants and the chosen one (`None` = close it).
    Accent(Option<(Vec<char>, usize)>),
    /// Ctrl twice in a row.
    FindMouse,
    /// Highlight clicks: button pressed, movement while pressed, and released.
    ClickDown { pt: POINT, right: bool },
    ClickMove(POINT),
    ClickUp,
    /// A window is being dragged (and whether Shift is down).
    ZoneDrag { pt: POINT, shift: bool },
    /// The dragged window was dropped.
    ZoneDrop { pt: POINT, shift: bool },
    /// Preview of the file selected in File Explorer.
    Peek,
    /// Alt + ` (with Shift, backwards).
    AppWindows { back: bool },
    /// Only Ctrl is held (`true`) or it was released.
    Sheet(bool),
    /// A side button with another action was pressed.
    Button(ButtonAction),
    /// The Copilot key, which has another action, was pressed.
    Copilot(CopilotKey),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct HookConfig {
    pub lock_keys: bool,
    pub corners: Option<HotCornersConfig>,
    pub drags: bool,
    /// Text triggers (empty = off).
    pub snippets: Vec<Snippet>,
    /// Ignore a click that arrives less than this many ms after the previous one.
    pub click_filter_ms: Option<u32>,
    /// Ignore a key pressed again within this many ms.
    pub key_filter_ms: Option<u32>,
    /// Cleaning mode: no keyboard or mouse reaches anyone.
    pub cleaning: bool,
    pub quick_accent: bool,
    pub find_mouse: bool,
    pub highlight_clicks: bool,
    pub zones: bool,
    pub peek: Option<PeekKey>,
    pub alt_drag: bool,
    pub app_windows: bool,
    pub shortcut_sheet: bool,
    /// What the side buttons do: back and forward.
    pub side_buttons: [ButtonAction; 2],
    pub copilot: CopilotKey,
    /// Tell about every press of the left button.
    pub presses: bool,
}

const WM_RECONFIGURE: u32 = WM_APP + 1;
/// Type the text of trigger `wparam` (on the hooks' thread, outside the hook).
const WM_EXPAND: u32 = WM_APP + 2;
/// Replace the letter just typed with accent `wparam` (outside the hook).
const WM_ACCENT: u32 = WM_APP + 3;
/// Press and release an unused key so that letting go of Alt doesn't open the
/// app's menu.
const WM_MASK_ALT: u32 = WM_APP + 4;
/// The Copilot key went down (`wparam` 1) or up (0), outside the hook.
const WM_COPILOT: u32 = WM_APP + 5;
/// What the Copilot key presses, with left Shift and left Win already down.
const VK_COPILOT: u16 = 0x86; // F23
/// The key below Esc (º in Spanish, ` in English), by its position.
const SCAN_BELOW_ESC: u32 = 0x29;
/// Unassigned virtual key.
const VK_UNASSIGNED: u16 = 0xE8;
/// Holding Ctrl this long, touching nothing else, shows the cheat sheet.
const SHEET_HOLD_MS: u128 = 900;
/// At most one Alt + drag movement every so often.
const ALT_DRAG_MS: u128 = 8;
/// Smallest size when resizing with Alt + right button.
const MIN_W: i32 = 200;
const MIN_H: i32 = 120;
/// The accent bar appears if the letter has been held at least this long (when
/// typing fast, letter and Space overlap less).
const ACCENT_HOLD_MS: u128 = 300;
/// Ctrl twice: each press short, and the two close together.
const CTRL_TAP_MS: u128 = 300;
const CTRL_GAP_MS: u128 = 400;
/// At most one highlight movement every so often.
const CLICK_MOVE_MS: u128 = 12;
/// What text expansion remembers.
const TYPED_MAX: usize = Snippet::TRIGGER_MAX;
/// Holding both Ctrl keys this long leaves cleaning mode.
const CLEANING_EXIT_MS: u128 = 1500;
const LLMHF_INJECTED: u32 = 1;
/// From this distance on, a held click is a drag.
const DRAG_PX: i32 = 20;
/// You have to move this far from the corner for it to work again.
const CORNER_RESET_PX: i32 = 24;

pub struct Hooks {
    thread_id: u32,
    config: Arc<Mutex<HookConfig>>,
    current: HookConfig,
}

impl Hooks {
    /// `wake` is the thread message that wakes the main loop.
    pub fn spawn(events: Sender<HookEvent>, main_thread: u32, wake: u32) -> Option<Self> {
        let config = Arc::new(Mutex::new(HookConfig::default()));
        let (tx, rx) = std::sync::mpsc::channel();
        let shared = config.clone();
        let spawned = std::thread::Builder::new().name("hooks".into()).spawn(move || {
            let _ = tx.send(unsafe { GetCurrentThreadId() });
            run(shared, events, main_thread, wake);
        });
        if let Err(err) = spawned {
            tracing::warn!("couldn't start the hooks thread: {err}");
            return None;
        }
        let thread_id = rx.recv().ok()?;
        Some(Self { thread_id, config, current: HookConfig::default() })
    }

    pub fn configure(&mut self, cfg: HookConfig) {
        if cfg == self.current {
            return;
        }
        *self.config.lock().unwrap() = cfg.clone();
        self.current = cfg;
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_RECONFIGURE, WPARAM(0), LPARAM(0));
        }
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        unsafe {
            let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
}

// ---------------------------------------------------------------------------
// Hooks thread

struct HookState {
    cfg: HookConfig,
    events: Sender<HookEvent>,
    main_thread: u32,
    wake: u32,
    caps_on: bool,
    num_on: bool,
    caps_down: bool,
    num_down: bool,
    /// Left button pressed at this point.
    down_at: Option<POINT>,
    dragging: bool,
    /// Corner the mouse is in, since when, and whether it already acted.
    corner: Option<(Corner, POINT, Instant, bool)>,
    timer: usize,
    /// The last thing typed (for text expansion).
    typed: String,
    /// Key press filter, per key: down now, last time it was released and whether
    /// its press was ignored (then its release is ignored too).
    key_down: [bool; 256],
    key_up_at: [Option<Instant>; 256],
    key_swallowed: [bool; 256],
    /// Click filter: left and right buttons.
    button_up_at: [Option<Instant>; 2],
    button_swallowed: [bool; 2],
    /// Side buttons: the press was swallowed (the release too).
    side_swallowed: [bool; 2],
    /// Copilot key: the press was swallowed (the release too), and whether right
    /// Ctrl was pressed instead.
    copilot_down: bool,
    copilot_ctrl: bool,
    /// Cleaning mode: which Ctrl keys are down (left, right) and since when both are.
    cleaning_ctrl: [bool; 2],
    both_ctrl_since: Option<Instant>,
    cleaning_exit_sent: bool,
    /// Accents: letter being held (key, character, since when) and bar open.
    accent_held: Option<(u16, char, Instant)>,
    accent_open: Option<(Vec<char>, usize)>,
    /// Times the held letter was already typed (as the key repeats).
    accent_typed: usize,
    /// Ctrl twice: down now, since when, no other key in between, last press.
    ctrl_held: bool,
    ctrl_down_at: Option<Instant>,
    ctrl_alone: bool,
    ctrl_last_tap: Option<Instant>,
    /// Highlight clicks: buttons down and last movement sent.
    buttons_down: u8,
    click_move_at: Option<Instant>,
    /// Zones: a window is being dragged; last event sent (Shift and when).
    zone_active: bool,
    zone_sent: Option<(bool, Instant)>,
    /// Preview: Space swallowed (its release too) and last letter typed.
    peek_swallowed: bool,
    peek_typed_at: Option<Instant>,
    /// Alt + drag in progress.
    alt_drag: Option<AltDrag>,
    /// Alt + `: the press was swallowed (the release too).
    app_key_swallowed: bool,
    /// Cheat sheet: only Ctrl down since, already shown, or spoiled by another key.
    sheet_since: Option<Instant>,
    sheet_shown: bool,
    sheet_spoiled: bool,
}

#[derive(Clone, Copy)]
struct AltDrag {
    hwnd: HWND,
    resize: bool,
    start: POINT,
    rect: RECT,
    /// Edges that move when resizing: -1 left/top, 1 right/bottom.
    edges: (i32, i32),
    last: Option<Instant>,
}

thread_local! {
    static STATE: RefCell<Option<HookState>> = const { RefCell::new(None) };
}

fn with<R>(f: impl FnOnce(&mut HookState) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

impl HookState {
    fn new(events: Sender<HookEvent>, main_thread: u32, wake: u32) -> Self {
        let toggled = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk.0 as i32) } & 1 != 0;
        Self {
            cfg: HookConfig::default(),
            events,
            main_thread,
            wake,
            caps_on: toggled(VK_CAPITAL),
            num_on: toggled(VK_NUMLOCK),
            caps_down: false,
            num_down: false,
            down_at: None,
            dragging: false,
            corner: None,
            timer: 0,
            typed: String::new(),
            key_down: [false; 256],
            key_up_at: [None; 256],
            key_swallowed: [false; 256],
            button_up_at: [None; 2],
            button_swallowed: [false; 2],
            side_swallowed: [false; 2],
            copilot_down: false,
            copilot_ctrl: false,
            cleaning_ctrl: [false; 2],
            both_ctrl_since: None,
            cleaning_exit_sent: false,
            accent_held: None,
            accent_open: None,
            accent_typed: 0,
            ctrl_held: false,
            ctrl_down_at: None,
            ctrl_alone: false,
            ctrl_last_tap: None,
            buttons_down: 0,
            click_move_at: None,
            zone_active: false,
            zone_sent: None,
            peek_swallowed: false,
            peek_typed_at: None,
            alt_drag: None,
            app_key_swallowed: false,
            sheet_since: None,
            sheet_shown: false,
            sheet_spoiled: false,
        }
    }

    fn send(&self, event: HookEvent) {
        if self.events.send(event).is_ok() {
            unsafe {
                let _ = PostThreadMessageW(self.main_thread, self.wake, WPARAM(0), LPARAM(0));
            }
        }
    }
}

fn run(shared: Arc<Mutex<HookConfig>>, events: Sender<HookEvent>, main_thread: u32, wake: u32) {
    let toggled = |vk: VIRTUAL_KEY| unsafe { GetKeyState(vk.0 as i32) } & 1 != 0;
    STATE.with(|cell| {
        *cell.borrow_mut() = Some(HookState::new(events, main_thread, wake));
    });
    let mut keyboard: Option<HHOOK> = None;
    let mut mouse: Option<HHOOK> = None;
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            match msg.message {
                WM_RECONFIGURE => {
                    let cfg = shared.lock().unwrap().clone();
                    let want_keyboard = cfg.lock_keys
                        || !cfg.snippets.is_empty()
                        || cfg.key_filter_ms.is_some()
                        || cfg.cleaning
                        || cfg.quick_accent
                        || cfg.find_mouse
                        || cfg.peek.is_some()
                        || cfg.app_windows
                        || cfg.shortcut_sheet
                        || cfg.copilot != CopilotKey::Normal;
                    let want_mouse = cfg.drags
                        || cfg.corners.is_some()
                        || cfg.click_filter_ms.is_some()
                        || cfg.cleaning
                        || cfg.highlight_clicks
                        || cfg.find_mouse
                        || cfg.zones
                        || cfg.alt_drag
                        || cfg.presses
                        || cfg.shortcut_sheet
                        || cfg.side_buttons != [ButtonAction::Normal; 2];
                    with(|s| {
                        if cfg.cleaning && !s.cfg.cleaning {
                            s.cleaning_ctrl = [false; 2];
                            s.both_ctrl_since = None;
                            s.cleaning_exit_sent = false;
                        }
                        s.typed.clear();
                        if s.accent_open.take().is_some() {
                            s.send(HookEvent::Accent(None));
                        }
                        s.accent_held = None;
                        s.buttons_down = 0;
                        s.alt_drag = None;
                        if s.sheet_shown && !cfg.shortcut_sheet {
                            s.sheet_shown = false;
                            s.send(HookEvent::Sheet(false));
                        }
                        // When turned back on, start from the real state of the keys.
                        if want_keyboard && !s.cfg.lock_keys {
                            s.caps_on = toggled(VK_CAPITAL);
                            s.num_on = toggled(VK_NUMLOCK);
                        }
                        // If it changed while the key was down, don't leave it pressed.
                        if s.copilot_down {
                            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_COPILOT, WPARAM(0), LPARAM(0));
                        }
                        s.cfg = cfg;
                    });
                    keyboard = set_hook(keyboard, want_keyboard, WH_KEYBOARD_LL, keyboard_proc);
                    mouse = set_hook(mouse, want_mouse, WH_MOUSE_LL, mouse_proc);
                }
                WM_TIMER if msg.hwnd.is_invalid() => on_corner_timer(msg.wParam.0),
                WM_MASK_ALT => {
                    let inputs = [key(VIRTUAL_KEY(VK_UNASSIGNED), false), key(VIRTUAL_KEY(VK_UNASSIGNED), true)];
                    SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
                }
                WM_COPILOT => copilot(msg.wParam.0 != 0),
                WM_ACCENT => {
                    if let Some(c) = char::from_u32(msg.wParam.0 as u32) {
                        type_accent(c, msg.lParam.0 as usize);
                    }
                }
                WM_EXPAND => {
                    let snippet = with(|s| s.cfg.snippets.get(msg.wParam.0).cloned()).flatten();
                    if let Some(snippet) = snippet {
                        expand(&snippet);
                    }
                }
                _ => {}
            }
        }
        for hook in [keyboard, mouse].into_iter().flatten() {
            let _ = UnhookWindowsHookEx(hook);
        }
    }
}

type HookProc = unsafe extern "system" fn(i32, WPARAM, LPARAM) -> LRESULT;

unsafe fn set_hook(
    current: Option<HHOOK>,
    want: bool,
    kind: windows::Win32::UI::WindowsAndMessaging::WINDOWS_HOOK_ID,
    proc: HookProc,
) -> Option<HHOOK> {
    match (current, want) {
        (Some(hook), false) => {
            let _ = UnhookWindowsHookEx(hook);
            None
        }
        (None, true) => match SetWindowsHookExW(kind, Some(proc), HINSTANCE::default(), 0) {
            Ok(hook) => Some(hook),
            Err(err) => {
                tracing::warn!("couldn't install the {kind:?} hook: {err}");
                None
            }
        },
        (current, _) => current,
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
        let vk = info.vkCode as u16;
        let down = matches!(wparam.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
        let up = matches!(wparam.0 as u32, WM_KEYUP | WM_SYSKEYUP);
        let injected = info.flags.0 & LLKHF_INJECTED.0 != 0;
        if with(|s| s.cfg.cleaning).unwrap_or(false) {
            with(|s| cleaning_key(s, vk, down, up));
            // Whatever was already down when it began (the shortcut that opened it) has to
            // be let go, or it would stay pressed for every app.
            if up && key_held(VIRTUAL_KEY(vk)) {
                return CallNextHookEx(None, code, wparam, lparam);
            }
            return LRESULT(1);
        }
        if !injected && with(|s| filter_key(s, vk, down, up)).unwrap_or(false) {
            return LRESULT(1);
        }
        if !injected {
            if with(|s| copilot_key(s, vk, down, up, || key_held(VK_LWIN) && key_held(VK_SHIFT))).unwrap_or(false) {
                return LRESULT(1);
            }
            if with(|s| quick_accent(s, vk, info.scanCode, down, up)).unwrap_or(false) {
                return LRESULT(1);
            }
            if with(|s| peek_key(s, vk, down, up)).unwrap_or(false) {
                return LRESULT(1);
            }
            if with(|s| app_windows_key(s, info.scanCode, info.flags.0, down, up)).unwrap_or(false) {
                return LRESULT(1);
            }
            with(|s| track_ctrl_taps(s, vk, down, up));
            with(|s| track_sheet(s, vk, down, up));
        }
        if down && !injected {
            with(|s| track_typing(s, vk, info.scanCode));
        }
        if vk == VK_CAPITAL.0 || vk == VK_NUMLOCK.0 {
            with(|s| {
                let caps = vk == VK_CAPITAL.0;
                let (held, on) = if caps { (&mut s.caps_down, &mut s.caps_on) } else { (&mut s.num_down, &mut s.num_on) };
                if down && !*held {
                    // The hook comes before Windows changes the state.
                    *held = true;
                    *on = !*on;
                    let on = *on;
                    // The hook is also in place for other features: with the alert off, it only
                    // keeps track.
                    if s.cfg.lock_keys {
                        s.send(HookEvent::LockKey { caps, on });
                    }
                } else if up {
                    *held = false;
                }
            });
        }
    }
    CallNextHookEx(None, code, wparam, lparam)
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 {
        let info = &*(lparam.0 as *const MSLLHOOKSTRUCT);
        let pt = info.pt;
        let message = wparam.0 as u32;
        if with(|s| s.cfg.cleaning).unwrap_or(false) {
            // The same with a button that was down when it began.
            if matches!(message, WM_LBUTTONUP | WM_RBUTTONUP) && (key_held(VK_LBUTTON) || key_held(VK_RBUTTON)) {
                return CallNextHookEx(None, code, wparam, lparam);
            }
            return LRESULT(1);
        }
        let injected = info.flags & LLMHF_INJECTED != 0;
        if !injected && with(|s| filter_click(s, message)).unwrap_or(false) {
            return LRESULT(1);
        }
        if !injected && with(|s| alt_drag(s, message, pt)).unwrap_or(false) {
            return LRESULT(1);
        }
        if !injected && matches!(message, WM_XBUTTONDOWN | WM_XBUTTONUP) && with(|s| side_button(s, message == WM_XBUTTONDOWN, info.mouseData)).unwrap_or(false) {
            return LRESULT(1);
        }
        if matches!(message, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
            // A click takes the cursor elsewhere: what was typed is no longer a trigger.
            with(|s| {
                s.typed.clear();
                // Ctrl+click is neither "Ctrl twice" nor the cheat sheet.
                s.ctrl_alone = false;
                s.ctrl_last_tap = None;
                spoil_sheet(s);
            });
        }
        if matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL | WM_MBUTTONDOWN) {
            // Neither is Ctrl+wheel, to zoom.
            with(|s| {
                s.ctrl_alone = false;
                s.ctrl_last_tap = None;
                spoil_sheet(s);
            });
        }
        with(|s| highlight(s, message, pt));
        with(|s| match message {
            WM_LBUTTONDOWN => {
                s.down_at = Some(pt);
                s.corner = None;
                if s.cfg.presses {
                    s.send(HookEvent::Pressed(pt));
                }
            }
            WM_LBUTTONUP => {
                s.down_at = None;
                if std::mem::take(&mut s.zone_active) {
                    s.zone_sent = None;
                    s.send(HookEvent::ZoneDrop { pt, shift: key_held(VK_SHIFT) });
                }
                if s.dragging {
                    s.dragging = false;
                    s.send(HookEvent::Drag(false));
                }
            }
            WM_MOUSEMOVE => {
                if let Some(start) = s.down_at {
                    let far = (pt.x - start.x).abs().max((pt.y - start.y).abs()) > DRAG_PX;
                    if s.cfg.drags && !s.dragging && far && !moving_a_window() {
                        s.dragging = true;
                        s.send(HookEvent::Drag(true));
                    }
                    if s.cfg.zones && !s.zone_active && far && moving_a_window() {
                        s.zone_active = true;
                    }
                    if s.zone_active {
                        // At most ~60 times per second, or when pressing/releasing Shift.
                        let shift = key_held(VK_SHIFT);
                        let due = s.zone_sent.is_none_or(|(was, at)| was != shift || at.elapsed().as_millis() >= 16);
                        if due {
                            s.zone_sent = Some((shift, Instant::now()));
                            s.send(HookEvent::ZoneDrag { pt, shift });
                        }
                    }
                } else if let Some(corners) = &s.cfg.corners {
                    track_corner(s, corners.clone(), pt);
                }
            }
            _ => {}
        });
    }
    CallNextHookEx(None, code, wparam, lparam)
}

// ---------------------------------------------------------------------------
// Filters

/// Key press too close to the previous one: `true` = ignore it.
fn filter_key(s: &mut HookState, vk: u16, down: bool, up: bool) -> bool {
    let Some(ms) = s.cfg.key_filter_ms else { return false };
    let i = (vk as usize).min(255);
    if down {
        // The repeats of a held key have no release in between.
        let fresh = !s.key_down[i];
        let bounce = s.key_up_at[i].is_some_and(|t| t.elapsed().as_millis() < ms as u128);
        if fresh && bounce {
            s.key_swallowed[i] = true;
            return true;
        }
        s.key_down[i] = true;
    } else if up {
        // If the press was ignored and nothing happened after it, so is the release.
        let swallow = s.key_swallowed[i] && !s.key_down[i];
        s.key_swallowed[i] = false;
        s.key_down[i] = false;
        if swallow {
            return true;
        }
        s.key_up_at[i] = Some(Instant::now());
    }
    false
}

/// Phantom click (worn button): `true` = ignore it.
fn filter_click(s: &mut HookState, message: u32) -> bool {
    let Some(ms) = s.cfg.click_filter_ms else { return false };
    let (button, down) = match message {
        WM_LBUTTONDOWN => (0, true),
        WM_LBUTTONUP => (0, false),
        WM_RBUTTONDOWN => (1, true),
        WM_RBUTTONUP => (1, false),
        _ => return false,
    };
    if down {
        if s.button_up_at[button].is_some_and(|t| t.elapsed().as_millis() < ms as u128) {
            s.button_swallowed[button] = true;
            return true;
        }
    } else {
        if std::mem::take(&mut s.button_swallowed[button]) {
            return true;
        }
        s.button_up_at[button] = Some(Instant::now());
    }
    false
}

/// Side button with another action: `true` = don't let it reach anyone. In a
/// full-screen game they do what they always do.
fn side_button(s: &mut HookState, down: bool, data: u32) -> bool {
    let button = match data >> 16 {
        1 => 0,
        2 => 1,
        _ => return false,
    };
    if !down {
        return std::mem::take(&mut s.side_swallowed[button]);
    }
    let action = s.cfg.side_buttons[button];
    if action == ButtonAction::Normal || fullscreen_app() {
        return false;
    }
    s.side_swallowed[button] = true;
    s.send(HookEvent::Button(action));
    true
}

/// Copilot key with another action: `true` = don't let it reach anyone.
fn copilot_key(s: &mut HookState, vk: u16, down: bool, up: bool, chord: impl Fn() -> bool) -> bool {
    if vk != VK_COPILOT {
        return false;
    }
    if up {
        let swallow = std::mem::take(&mut s.copilot_down);
        if swallow {
            post_self(WM_COPILOT, 0);
        }
        return swallow;
    }
    if !down || s.cfg.copilot == CopilotKey::Normal {
        return false;
    }
    // When held, it repeats: it counts once.
    if !s.copilot_down {
        if !chord() {
            return false;
        }
        s.copilot_down = true;
        post_self(WM_COPILOT, 1);
    }
    true
}

fn post_self(message: u32, wparam: usize) {
    unsafe {
        let _ = PostThreadMessageW(GetCurrentThreadId(), message, WPARAM(wparam), LPARAM(0));
    }
}

/// What has to be done when the Copilot key goes down or up. On the way down,
/// the Shift and Win it pressed itself are released so they don't mix with the
/// action; the unused key keeps the release of Win from opening the Start menu.
fn copilot(down: bool) {
    let send = |inputs: &[INPUT]| unsafe {
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32);
    };
    let far = |vk, up| {
        // Right Ctrl and the menu key are "extended".
        let mut input = key(vk, up);
        unsafe { input.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
        input
    };
    let Some((action, ctrl)) = with(|s| {
        let ctrl = std::mem::replace(&mut s.copilot_ctrl, down && s.cfg.copilot == CopilotKey::RightCtrl);
        (s.cfg.copilot, ctrl)
    }) else {
        return;
    };
    if !down {
        if ctrl {
            send(&[far(VK_RCONTROL, true)]);
        }
        return;
    }
    let unused = VIRTUAL_KEY(VK_UNASSIGNED);
    send(&[key(unused, false), key(unused, true), key(VK_LSHIFT, true), far(VK_LWIN, true)]);
    match action {
        CopilotKey::Normal | CopilotKey::Nothing => {}
        CopilotKey::RightCtrl => send(&[far(VK_RCONTROL, false)]),
        CopilotKey::ContextMenu => send(&[far(VK_APPS, false), far(VK_APPS, true)]),
        action => {
            with(|s| s.send(HookEvent::Copilot(action)));
        }
    }
}

/// Cleaning mode: only checks whether both Ctrl keys are down for a while. They
/// are counted here because Windows never hears about a swallowed key: for it,
/// neither is down.
fn cleaning_key(s: &mut HookState, vk: u16, down: bool, up: bool) {
    let side = match VIRTUAL_KEY(vk) {
        VK_LCONTROL => 0,
        VK_RCONTROL => 1,
        _ => return,
    };
    if down || up {
        s.cleaning_ctrl[side] = down;
    }
    if s.cleaning_ctrl != [true; 2] {
        s.both_ctrl_since = None;
        return;
    }
    let since = *s.both_ctrl_since.get_or_insert_with(Instant::now);
    if since.elapsed().as_millis() >= CLEANING_EXIT_MS && !s.cleaning_exit_sent {
        s.cleaning_exit_sent = true;
        s.send(HookEvent::CleaningExit);
    }
}

// ---------------------------------------------------------------------------
// Quick accents

/// Variants of a character (in capitals if the letter is).
pub fn accents(c: char) -> Vec<char> {
    let lower = c.to_lowercase().next().unwrap_or(c);
    let set = match lower {
        'a' => "áàâäãåæ",
        'e' => "éèêë€",
        'i' => "íìîï",
        'o' => "óòôöõøœ",
        'u' => "úùûü",
        'n' => "ñ",
        'c' => "ç",
        's' => "ßš",
        'y' => "ýÿ",
        'z' => "ž",
        '?' => "¿",
        '!' => "¡",
        '$' => "€£¥¢",
        '-' => "–—",
        '.' => "…",
        '<' => "«",
        '>' => "»",
        _ => "",
    };
    if c.is_uppercase() {
        // Only the ones with a one-character capital (not ß).
        set.chars()
            .filter_map(|a| {
                let mut up = a.to_uppercase();
                let first = up.next()?;
                up.next().is_none().then_some(first)
            })
            .collect()
    } else {
        set.chars().collect()
    }
}

fn is_modifier(vk: u16) -> bool {
    [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CAPITAL, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN]
        .iter()
        .any(|k| k.0 == vk)
}

/// Hold a letter and press Space, ← or →: choose its accent. `true` = swallow
/// the key.
fn quick_accent(s: &mut HookState, vk: u16, scan: u32, down: bool, up: bool) -> bool {
    if !s.cfg.quick_accent {
        return false;
    }
    let Some((held, base, since)) = s.accent_held else {
        if down && !is_modifier(vk) {
            if let Some(c) = key_char(vk, scan).filter(|c| !accents(*c).is_empty()) {
                s.accent_held = Some((vk, c, Instant::now()));
                s.accent_typed = 1;
            }
        }
        return false;
    };
    if vk == held {
        if up {
            s.accent_held = None;
            if let Some((choices, i)) = s.accent_open.take() {
                s.send(HookEvent::Accent(None));
                s.typed.clear();
                unsafe {
                    let _ = PostThreadMessageW(GetCurrentThreadId(), WM_ACCENT, WPARAM(choices[i] as usize), LPARAM(s.accent_typed as isize));
                }
            }
            return false;
        }
        // With the bar open, the letter's repeats don't type.
        if down && s.accent_open.is_none() {
            s.accent_typed += 1;
        }
        return down && s.accent_open.is_some();
    }
    let key = VIRTUAL_KEY(vk);
    if key == VK_SPACE || key == VK_LEFT || key == VK_RIGHT {
        if !down {
            return s.accent_open.is_some();
        }
        let back = key == VK_LEFT;
        match s.accent_open.as_mut() {
            Some((choices, i)) => {
                let n = choices.len();
                *i = if back { (*i + n - 1) % n } else { (*i + 1) % n };
            }
            // Letter and Space almost at once is fast typing; in games, moving and jumping.
            None if since.elapsed().as_millis() >= ACCENT_HOLD_MS && !fullscreen_app() => {
                let choices = accents(base);
                let i = if back { choices.len() - 1 } else { 0 };
                s.accent_open = Some((choices, i));
            }
            None => return false,
        }
        s.send(HookEvent::Accent(s.accent_open.clone()));
        return true;
    }
    if down && !is_modifier(vk) {
        let open = s.accent_open.take().is_some();
        if open {
            s.send(HookEvent::Accent(None));
        }
        s.accent_held = None;
        // Esc only closes the bar.
        return open && key == VK_ESCAPE;
    }
    false
}

/// Deletes the typed letter (and its repeats) and types the chosen accent.
fn type_accent(c: char, typed: usize) {
    let mut inputs: Vec<INPUT> = (0..typed.max(1)).flat_map(|_| [key(VK_BACK, false), key(VK_BACK, true)]).collect();
    let mut buf = [0u16; 2];
    for unit in c.encode_utf16(&mut buf).iter() {
        for up in [false, true] {
            let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: *unit, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
            });
        }
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

// ---------------------------------------------------------------------------
// Find the mouse and highlight clicks

/// Two short presses of Ctrl, alone and close together.
fn track_ctrl_taps(s: &mut HookState, vk: u16, down: bool, up: bool) {
    if !s.cfg.find_mouse {
        return;
    }
    let ctrl = vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 || vk == VK_CONTROL.0;
    if !ctrl {
        if down {
            s.ctrl_alone = false;
            s.ctrl_last_tap = None;
        }
        return;
    }
    if down && !s.ctrl_held {
        s.ctrl_held = true;
        s.ctrl_down_at = Some(Instant::now());
        s.ctrl_alone = true;
    } else if up {
        s.ctrl_held = false;
        let short = s.ctrl_down_at.is_some_and(|t| t.elapsed().as_millis() < CTRL_TAP_MS);
        if s.ctrl_alone && short {
            if s.ctrl_last_tap.is_some_and(|t| t.elapsed().as_millis() < CTRL_GAP_MS) {
                s.ctrl_last_tap = None;
                s.send(HookEvent::FindMouse);
            } else {
                s.ctrl_last_tap = Some(Instant::now());
            }
        } else {
            s.ctrl_last_tap = None;
        }
    }
}

fn highlight(s: &mut HookState, message: u32, pt: POINT) {
    if !s.cfg.highlight_clicks {
        return;
    }
    match message {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            s.buttons_down = s.buttons_down.saturating_add(1);
            s.send(HookEvent::ClickDown { pt, right: message == WM_RBUTTONDOWN });
        }
        WM_LBUTTONUP | WM_RBUTTONUP => {
            s.buttons_down = s.buttons_down.saturating_sub(1);
            if s.buttons_down == 0 {
                s.send(HookEvent::ClickUp);
            }
        }
        WM_MOUSEMOVE if s.buttons_down > 0 && s.click_move_at.is_none_or(|t| t.elapsed().as_millis() >= CLICK_MOVE_MS) => {
            s.click_move_at = Some(Instant::now());
            s.send(HookEvent::ClickMove(pt));
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Text expansion

fn track_typing(s: &mut HookState, vk: u16, scan: u32) {
    if s.cfg.snippets.is_empty() {
        return;
    }
    let key = VIRTUAL_KEY(vk);
    if key == VK_BACK {
        s.typed.pop();
        return;
    }
    let pressed = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) < 0 };
    let resets = [VK_RETURN, VK_TAB, VK_ESCAPE, VK_LEFT, VK_RIGHT, VK_UP, VK_DOWN, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_DELETE];
    // Ctrl+something or Alt+something is a shortcut, not text (AltGr does type:
    // Ctrl+Alt at once).
    let ctrl = pressed(VK_CONTROL);
    let alt = pressed(VK_MENU);
    if resets.contains(&key) || (ctrl != alt) {
        s.typed.clear();
        return;
    }
    let Some(c) = key_char(vk, scan) else { return };
    s.typed.push(c);
    if s.typed.chars().count() > TYPED_MAX {
        let cut = s.typed.char_indices().nth(s.typed.chars().count() - TYPED_MAX).map(|(i, _)| i).unwrap_or(0);
        s.typed.drain(..cut);
    }
    if let Some(i) = s.cfg.snippets.iter().position(|sn| !sn.trigger.is_empty() && s.typed.ends_with(&sn.trigger)) {
        s.typed.clear();
        unsafe {
            // It is typed outside the hook, once the last key has reached its window.
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_EXPAND, WPARAM(i), LPARAM(0));
        }
    }
}

/// The character this key types with the active window's keyboard layout.
fn key_char(vk: u16, scan: u32) -> Option<char> {
    unsafe {
        let mut state = [0u8; 256];
        for k in [VK_SHIFT, VK_LSHIFT, VK_RSHIFT, VK_CONTROL, VK_LCONTROL, VK_RCONTROL, VK_MENU, VK_LMENU, VK_RMENU] {
            if GetAsyncKeyState(k.0 as i32) < 0 {
                state[k.0 as usize] = 0x80;
            }
        }
        if GetKeyState(VK_CAPITAL.0 as i32) & 1 != 0 {
            state[VK_CAPITAL.0 as usize] = 1;
        }
        let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
        let layout = GetKeyboardLayout(thread);
        let mut buf = [0u16; 4];
        // Flag 4: don't touch the keyboard state (it doesn't break dead keys).
        let n = ToUnicodeEx(vk as u32, scan, &state, &mut buf, 4, layout);
        if n != 1 {
            return None;
        }
        char::from_u32(buf[0] as u32).filter(|c| !c.is_control())
    }
}

/// The text of a trigger, with the date and time filled in.
fn snippet_text(text: &str) -> String {
    let (date, time) = (crate::platform::local_date(), crate::platform::local_time());
    text.replace("{fecha}", &date).replace("{date}", &date).replace("{hora}", &time).replace("{time}", &time)
}

/// Deletes the trigger and types its text.
fn expand(snippet: &Snippet) {
    let text = snippet_text(&snippet.text);
    let mut inputs = Vec::new();
    // If its last character is typed with AltGr ("@@"), it is still down: with it,
    // Backspace would delete a whole word and Enter would be another shortcut.
    if key_held(VK_CONTROL) && key_held(VK_MENU) {
        let mut alt_gr = key(VK_RMENU, true);
        unsafe { alt_gr.Anonymous.ki.dwFlags |= KEYEVENTF_EXTENDEDKEY };
        inputs.extend([alt_gr, key(VK_LCONTROL, true)]);
    }
    for _ in 0..snippet.trigger.chars().count() {
        inputs.push(key(VK_BACK, false));
        inputs.push(key(VK_BACK, true));
    }
    for unit in text.replace("\r\n", "\n").encode_utf16() {
        if unit == '\n' as u16 {
            inputs.push(key(VK_RETURN, false));
            inputs.push(key(VK_RETURN, true));
            continue;
        }
        for up in [false, true] {
            let flags = if up { KEYEVENTF_UNICODE | KEYEVENTF_KEYUP } else { KEYEVENTF_UNICODE };
            inputs.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(0), wScan: unit, dwFlags: flags, time: 0, dwExtraInfo: 0 } },
            });
        }
    }
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn key_held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) < 0 }
}

/// Preview: Space (or Ctrl+Space) with a File Explorer file focused. `true` =
/// swallow the key.
fn peek_key(s: &mut HookState, vk: u16, down: bool, up: bool) -> bool {
    let Some(key) = s.cfg.peek else { return false };
    if vk != VK_SPACE.0 {
        // Typing to jump to a file ("my file"): the space is part of the name.
        let typing = (0x30..=0x5A).contains(&vk) || (0xBA..=0xE2).contains(&vk);
        if down && typing && !key_held(VK_CONTROL) {
            s.peek_typed_at = Some(Instant::now());
        }
        return false;
    }
    if up {
        return std::mem::take(&mut s.peek_swallowed);
    }
    if !down {
        return false;
    }
    if s.peek_swallowed {
        return true; // repeat of the held key
    }
    let ctrl = key_held(VK_CONTROL);
    let others = key_held(VK_SHIFT) || key_held(VK_MENU) || key_held(VK_LWIN) || key_held(VK_RWIN);
    let wanted = match key {
        PeekKey::Space => !ctrl && s.peek_typed_at.is_none_or(|t| t.elapsed().as_millis() > 1000),
        PeekKey::CtrlSpace => ctrl,
    };
    if others || !wanted || !explorer_items_focused() {
        return false;
    }
    s.peek_swallowed = true;
    s.send(HookEvent::Peek);
    true
}

/// File Explorer's (or the desktop's) file list has the focus, not a text field
/// like the one for renaming or the address bar.
fn explorer_items_focused() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    unsafe fn class(hwnd: windows::Win32::Foundation::HWND) -> String {
        let mut buf = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut buf);
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }
    unsafe {
        let fg = GetForegroundWindow();
        if !matches!(class(fg).as_str(), "CabinetWClass" | "ExploreWClass" | "Progman" | "WorkerW") {
            return false;
        }
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        if GetGUIThreadInfo(thread, &mut info).is_err() || info.hwndFocus.is_invalid() {
            return false;
        }
        matches!(class(info.hwndFocus).as_str(), "DirectUIHWND" | "SysListView32")
    }
}

/// Dragging a window by its title isn't a file drag.
fn moving_a_window() -> bool {
    unsafe {
        let fg = GetForegroundWindow();
        let thread = GetWindowThreadProcessId(fg, None);
        let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
        GetGUIThreadInfo(thread, &mut info).is_ok() && info.flags.contains(GUI_INMOVESIZE)
    }
}

fn corner_at(pt: POINT) -> Option<(Corner, POINT)> {
    unsafe {
        let monitor = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let m = info.rcMonitor;
        let (left, right) = (pt.x <= m.left, pt.x >= m.right - 1);
        let (top, bottom) = (pt.y <= m.top, pt.y >= m.bottom - 1);
        let (corner, at) = match (left, right, top, bottom) {
            (true, _, true, _) => (Corner::TopLeft, POINT { x: m.left, y: m.top }),
            (_, true, true, _) => (Corner::TopRight, POINT { x: m.right - 1, y: m.top }),
            (true, _, _, true) => (Corner::BottomLeft, POINT { x: m.left, y: m.bottom - 1 }),
            (_, true, _, true) => (Corner::BottomRight, POINT { x: m.right - 1, y: m.bottom - 1 }),
            _ => return None,
        };
        Some((corner, at))
    }
}

fn track_corner(s: &mut HookState, corners: HotCornersConfig, pt: POINT) {
    if let Some((_, at, _, _)) = s.corner {
        // Still near the corner: it isn't rearmed until it moves away.
        if (pt.x - at.x).abs() < CORNER_RESET_PX && (pt.y - at.y).abs() < CORNER_RESET_PX {
            return;
        }
        s.corner = None;
        unsafe {
            let _ = KillTimer(None, s.timer);
        }
        return;
    }
    let Some((corner, at)) = corner_at(pt) else { return };
    if corners.get(corner) == CornerAction::None {
        return;
    }
    s.corner = Some((corner, at, Instant::now(), false));
    s.timer = unsafe { SetTimer(None, 0, corners.delay_ms.max(50), None) };
}

fn on_corner_timer(id: usize) {
    let action = with(|s| {
        unsafe {
            let _ = KillTimer(None, id);
        }
        // An old one (it left the corner with a click and came back): just stop it.
        if id != s.timer {
            return None;
        }
        let corners = s.cfg.corners.clone()?;
        let (corner, _, _, fired) = s.corner.as_mut()?;
        if *fired || s.down_at.is_some() {
            return None;
        }
        *fired = true;
        Some(corners.get(*corner))
    })
    .flatten();
    if let Some(action) = action {
        if !fullscreen_app() {
            run_corner_action(action);
        }
    }
}

// ---------------------------------------------------------------------------
// Windows: Alt + drag and Alt + `

/// Alt pressed (without Ctrl or Win).
fn alt_only() -> bool {
    key_held(VK_MENU) && !key_held(VK_CONTROL) && !key_held(VK_LWIN) && !key_held(VK_RWIN)
}

/// Alt + button starts moving (left) or resizing (right) the window below;
/// movement follows it. `true` = swallow the event.
fn alt_drag(s: &mut HookState, message: u32, pt: POINT) -> bool {
    if !s.cfg.alt_drag {
        return false;
    }
    match message {
        WM_LBUTTONDOWN | WM_RBUTTONDOWN if s.alt_drag.is_none() && alt_only() => {
            let Some(drag) = start_alt_drag(pt, message == WM_RBUTTONDOWN) else { return false };
            s.alt_drag = Some(drag);
            unsafe {
                let _ = PostThreadMessageW(GetCurrentThreadId(), WM_MASK_ALT, WPARAM(0), LPARAM(0));
            }
            true
        }
        WM_MOUSEMOVE => {
            if let Some(drag) = &mut s.alt_drag {
                if drag.last.is_none_or(|t| t.elapsed().as_millis() >= ALT_DRAG_MS) {
                    drag.last = Some(Instant::now());
                    follow(drag, pt);
                }
            }
            false
        }
        WM_LBUTTONUP | WM_RBUTTONUP => match s.alt_drag {
            Some(drag) if drag.resize == (message == WM_RBUTTONUP) => {
                follow(&drag, pt);
                s.alt_drag = None;
                true
            }
            _ => false,
        },
        _ => false,
    }
}

fn start_alt_drag(pt: POINT, resize: bool) -> Option<AltDrag> {
    unsafe {
        if fullscreen_app() {
            return None;
        }
        let hwnd = GetAncestor(WindowFromPoint(pt), GA_ROOT);
        if hwnd.is_invalid() || is_shell_window(hwnd) {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == std::process::id() {
            return None;
        }
        let mut rect = RECT::default();
        GetWindowRect(hwnd, &mut rect).ok()?;
        if IsZoomed(hwnd).as_bool() {
            if resize {
                return None;
            }
            // A maximized window is restored under the pointer, in the same horizontal
            // proportion it was grabbed at.
            let mut p = windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT {
                length: std::mem::size_of::<windows::Win32::UI::WindowsAndMessaging::WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            windows::Win32::UI::WindowsAndMessaging::GetWindowPlacement(hwnd, &mut p).ok()?;
            let normal = p.rcNormalPosition;
            let (w, h) = (normal.right - normal.left, normal.bottom - normal.top);
            let frac = (pt.x - rect.left) as f32 / (rect.right - rect.left).max(1) as f32;
            let left = pt.x - (w as f32 * frac) as i32;
            let top = pt.y - 16;
            let _ = ShowWindowAsync(hwnd, SW_RESTORE);
            rect = RECT { left, top, right: left + w, bottom: top + h };
            let _ = SetWindowPos(hwnd, None, left, top, w, h, SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
        }
        let third = |v: i32, a: i32, b: i32| {
            let f = (v - a) as f32 / (b - a).max(1) as f32;
            if f < 1.0 / 3.0 {
                -1
            } else if f > 2.0 / 3.0 {
                1
            } else {
                0
            }
        };
        let mut edges = (third(pt.x, rect.left, rect.right), third(pt.y, rect.top, rect.bottom));
        if edges == (0, 0) {
            edges = (1, 1);
        }
        Some(AltDrag { hwnd, resize, start: pt, rect, edges, last: None })
    }
}

/// New rectangle of the window depending on how far the pointer moved.
fn dragged_rect(drag: &AltDrag, pt: POINT) -> RECT {
    let (dx, dy) = (pt.x - drag.start.x, pt.y - drag.start.y);
    let r = drag.rect;
    if !drag.resize {
        return RECT { left: r.left + dx, top: r.top + dy, right: r.right + dx, bottom: r.bottom + dy };
    }
    let mut out = r;
    match drag.edges.0 {
        -1 => out.left = (r.left + dx).min(r.right - MIN_W),
        1 => out.right = (r.right + dx).max(r.left + MIN_W),
        _ => {}
    }
    match drag.edges.1 {
        -1 => out.top = (r.top + dy).min(r.bottom - MIN_H),
        1 => out.bottom = (r.bottom + dy).max(r.top + MIN_H),
        _ => {}
    }
    out
}

fn follow(drag: &AltDrag, pt: POINT) {
    let r = dragged_rect(drag, pt);
    // Asynchronous: the hook never waits for another app's window.
    let mut flags = SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    if !drag.resize {
        flags |= SWP_NOSIZE;
    }
    unsafe {
        let _ = SetWindowPos(drag.hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, flags);
    }
}

/// The desktop and the taskbar don't move.
fn is_shell_window(hwnd: HWND) -> bool {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) };
    let class = String::from_utf16_lossy(&buf[..n.max(0) as usize]);
    matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd")
}

/// Alt + `: reports it and swallows the key. `true` = swallow the event.
fn app_windows_key(s: &mut HookState, scan: u32, flags: u32, down: bool, up: bool) -> bool {
    const LLKHF_EXTENDED: u32 = 0x01;
    if !s.cfg.app_windows || scan != SCAN_BELOW_ESC || flags & LLKHF_EXTENDED != 0 {
        return false;
    }
    if up && std::mem::take(&mut s.app_key_swallowed) {
        return true;
    }
    if down && alt_only() {
        s.app_key_swallowed = true;
        s.send(HookEvent::AppWindows { back: key_held(VK_SHIFT) });
        unsafe {
            let _ = PostThreadMessageW(GetCurrentThreadId(), WM_MASK_ALT, WPARAM(0), LPARAM(0));
        }
        return true;
    }
    false
}

// ---------------------------------------------------------------------------
// Shortcut cheat sheet

fn is_ctrl(vk: u16) -> bool {
    vk == VK_LCONTROL.0 || vk == VK_RCONTROL.0 || vk == VK_CONTROL.0
}

/// Only Ctrl, held: shows the cheat sheet (Windows repeats the press while it
/// is held). Another key or a click turns it into a shortcut.
fn track_sheet(s: &mut HookState, vk: u16, down: bool, up: bool) {
    if !s.cfg.shortcut_sheet {
        return;
    }
    if is_ctrl(vk) {
        if down {
            let others = key_held(VK_SHIFT) || key_held(VK_MENU) || key_held(VK_LWIN) || key_held(VK_RWIN);
            if others {
                spoil_sheet(s);
            } else if s.sheet_spoiled {
            } else if let Some(since) = s.sheet_since {
                if !s.sheet_shown && since.elapsed().as_millis() >= SHEET_HOLD_MS && !fullscreen_app() {
                    s.sheet_shown = true;
                    s.send(HookEvent::Sheet(true));
                }
            } else {
                s.sheet_since = Some(Instant::now());
            }
        } else if up {
            s.sheet_since = None;
            s.sheet_spoiled = false;
            if std::mem::take(&mut s.sheet_shown) {
                s.send(HookEvent::Sheet(false));
            }
        }
    } else if down {
        spoil_sheet(s);
    }
}

fn spoil_sheet(s: &mut HookState) {
    if s.sheet_since.is_some() || s.sheet_shown {
        s.sheet_spoiled = true;
    }
    s.sheet_since = None;
    if std::mem::take(&mut s.sheet_shown) {
        s.send(HookEvent::Sheet(false));
    }
}

/// Games, full-screen videos and presentations: the corners don't act.
fn fullscreen_app() -> bool {
    unsafe {
        SHQueryUserNotificationState()
            .map(|state| matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE))
            .unwrap_or(false)
    }
}

fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Presses Win (+ another key).
fn win_combo(other: Option<VIRTUAL_KEY>) {
    let mut inputs = vec![key(VK_LWIN, false)];
    if let Some(vk) = other {
        inputs.push(key(vk, false));
        inputs.push(key(vk, true));
    }
    inputs.push(key(VK_LWIN, true));
    unsafe {
        SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn run_corner_action(action: CornerAction) {
    tracing::debug!("hot corner: {action:?}");
    match action {
        CornerAction::None => {}
        CornerAction::TaskView => win_combo(Some(VK_TAB)),
        CornerAction::Desktop => win_combo(Some(VIRTUAL_KEY(b'D' as u16))),
        CornerAction::StartMenu => win_combo(None),
        CornerAction::Notifications => win_combo(Some(VIRTUAL_KEY(b'N' as u16))),
        CornerAction::Lock => unsafe {
            let _ = LockWorkStation();
        },
        CornerAction::DisplayOff => unsafe {
            let _ = PostMessageW(HWND_BROADCAST, WM_SYSCOMMAND, WPARAM(SC_MONITORPOWER as usize), LPARAM(2));
        },
    }
}

#[cfg(test)]
mod tests {
    use super::accents;

    #[test]
    fn accents_follow_the_case_of_the_letter() {
        assert_eq!(accents('n'), ['ñ']);
        assert_eq!(accents('N'), ['Ñ']);
        assert_eq!(accents('a')[0], 'á', "the Spanish one, first");
        assert!(!accents('S').contains(&'ß'), "ß has no one-character capital");
        assert_eq!(accents('?'), ['¿']);
        assert!(accents('k').is_empty());
    }
}

#[cfg(test)]
mod alt_drag_tests {
    use super::*;

    fn drag(resize: bool, edges: (i32, i32)) -> AltDrag {
        AltDrag { hwnd: HWND::default(), resize, start: POINT { x: 500, y: 500 }, rect: RECT { left: 100, top: 100, right: 900, bottom: 700 }, edges, last: None }
    }

    #[test]
    fn moving_shifts_the_whole_rect() {
        let r = dragged_rect(&drag(false, (0, 0)), POINT { x: 530, y: 480 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (130, 80, 930, 680));
    }

    #[test]
    fn resizing_moves_only_the_grabbed_edges_and_keeps_a_minimum() {
        let r = dragged_rect(&drag(true, (1, 1)), POINT { x: 550, y: 520 });
        assert_eq!((r.left, r.top, r.right, r.bottom), (100, 100, 950, 720));
        let r = dragged_rect(&drag(true, (-1, 0)), POINT { x: 1400, y: 900 });
        assert_eq!((r.left, r.right, r.top, r.bottom), (900 - MIN_W, 900, 100, 700));
    }
}

#[cfg(test)]
mod copilot_tests {
    use super::*;

    #[test]
    fn the_copilot_key_is_swallowed_once_and_only_with_its_chord() {
        let (tx, _rx) = std::sync::mpsc::channel();
        let mut s = HookState::new(tx, 0, 0);
        let (chord, alone) = (|| true, || false);
        // With no other action, it is up to Windows.
        assert!(!copilot_key(&mut s, VK_COPILOT, true, false, chord));
        s.cfg.copilot = CopilotKey::CommandBar;
        // A lone F23, or another key, isn't the Copilot key.
        assert!(!copilot_key(&mut s, VK_COPILOT, true, false, alone));
        assert!(!copilot_key(&mut s, VK_COPILOT, false, true, alone));
        assert!(!copilot_key(&mut s, b'A' as u16, true, false, chord));
        // When it repeats, Shift and Win are no longer down: Kyse released them.
        assert!(copilot_key(&mut s, VK_COPILOT, true, false, chord));
        assert!(copilot_key(&mut s, VK_COPILOT, true, false, alone));
        assert!(copilot_key(&mut s, VK_COPILOT, false, true, alone));
        assert!(!s.copilot_down);
    }
}

#[cfg(test)]
mod cleaning_tests {
    use super::*;

    #[test]
    fn holding_both_ctrl_keys_ends_cleaning_mode() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut s = HookState::new(tx, 0, 0);
        let (left, right) = (VK_LCONTROL.0, VK_RCONTROL.0);
        cleaning_key(&mut s, left, true, false);
        assert!(s.both_ctrl_since.is_none(), "one isn't enough");
        cleaning_key(&mut s, right, true, false);
        assert!(s.both_ctrl_since.is_some());
        // Letting one go starts over.
        cleaning_key(&mut s, left, false, true);
        assert!(s.both_ctrl_since.is_none());
        cleaning_key(&mut s, left, true, false);
        assert!(rx.try_recv().is_err(), "not yet");
        s.both_ctrl_since = Instant::now().checked_sub(std::time::Duration::from_millis(CLEANING_EXIT_MS as u64 + 1));
        cleaning_key(&mut s, left, true, false);
        cleaning_key(&mut s, left, true, false);
        assert!(matches!(rx.try_recv(), Ok(HookEvent::CleaningExit)));
        assert!(rx.try_recv().is_err(), "only once");
    }
}
