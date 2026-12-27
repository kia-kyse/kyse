//! The Dynamic Island: a pill that shows what is playing, the time when the
//! mouse goes over it, brief alerts, the file shelf and which app is using the
//! microphone or the camera. It can be anchored at the top (left, center,
//! right) or inside the taskbar on the left.

use kyse_core::i18n::percent;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use kyse_core::{Config, IslandConfig, IslandPosition};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{RECT, HWND, POINT};
use windows::Win32::Globalization::{GetDateFormatEx, GetTimeFormatEx, ENUM_DATE_FORMATS_FLAGS, TIME_FORMAT_FLAGS};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, SetWindowDisplayAffinity, ShowWindow, SW_HIDE, SW_SHOWNOACTIVATE, WDA_EXCLUDEFROMCAPTURE, WDA_NONE,
};

use crate::anim::{approach, Spring};
use crate::app_icons::{self, AppIcon};
use crate::gfx::{inflate, rect, Align, Color, Font, Gfx, Painter, Rect, Surface};
use crate::glyph;
use crate::audio::{self, AudioWatcher, Level, SharedLevel};
use crate::bluetooth::{self, BluetoothWatcher};
use crate::brightness::{self, BrightnessControl, SharedBrightness};
use crate::notices::{Notice, Notices, Sensor, Usage};
use crate::privacy::{self, PrivacyWatcher};
use crate::shelf::DropEvent;
use crate::media::{self, MediaCmd, MediaInfo, SharedMedia};
use crate::screen::{BarEdge, Geometry};
use crate::theme::{self, island::{AWAKE, BORDER, CAMERA, CONTROL, FILL, MICROPHONE, ON_LIGHT, PLAYING, TEXT, TEXT_SECONDARY}};

/// The window is fixed and transparent; the pill is drawn inside.
const WIN_W: f32 = 520.0;
const WIN_H: f32 = 368.0;
const TOP: f32 = 8.0;
/// The tallest it can be when open, with its items in any order.
#[cfg(test)]
pub const MAX_OPEN_H: f32 = WIN_H - 2.0 * TOP;
const SIDE: f32 = 12.0;

const IDLE: (f32, f32) = (116.0, 26.0);
/// The widest it can be with text, and the space on each side at rest.
const MAX_W: f32 = 460.0;
const IDLE_PAD: f32 = 14.0;
const PIECE_GAP: f32 = 12.0;
/// How long it waits before shrinking when a value takes less room: otherwise
/// the pill would jump a little with each measurement.
const SHRINK_AFTER: Duration = Duration::from_secs(4);
/// Opacity of the hidden island that still pays attention to the mouse (1/255
/// when presented).
const LURK_ALPHA: f32 = 0.004;
/// Width (DIPs) of the edge of the screen that opens the hidden island when the
/// settings button takes its place.
const CORNER_W: f32 = 4.0;
/// Time to get from the corner to the island once it is open.
const CORNER_GRACE: Duration = Duration::from_millis(900);
const EXPANDED: (f32, f32) = (440.0, 92.0);
/// Extra height of the open island for the lyrics line.
const LYRIC_H: f32 = 34.0;
/// In the taskbar, the pill is centered in the row up to this height; if it is
/// taller, it grows out of the taskbar (upward if the taskbar is at the
/// bottom).
const BAR_ROW: f32 = 36.0;

const HOVER_DELAY: Duration = Duration::from_millis(140);
const LEAVE_GRACE: Duration = Duration::from_millis(320);
/// How long the volume stays in view after the last change.
const LEVEL_TIME: Duration = Duration::from_millis(1500);
const PAUSED_LINGER: Duration = Duration::from_secs(20);
/// During a drag, at this distance from the island the shelf appears.
const DROP_REACH: f32 = 90.0;
/// Rows of files visible in the open shelf.
const SHELF_ROWS: usize = 3;
const SHELF_HEADER: f32 = 44.0;
const SHELF_ROW: f32 = 30.0;


#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Hidden,
    Idle,
    Compact,
    Expanded,
    Clock,
    Toast,
    /// Volume just changed.
    Level,
    /// Something is being dragged nearby: "drop it here".
    Drop,
    /// Files kept in the shelf.
    Shelf,
    /// The shelf when the mouse goes over it: one file per row.
    ShelfOpen,
    /// Opened with a click: tabs and pages.
    Open,
}

/// What the open island asks of the interface (it does the rest itself).
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum IslandAction {
    Output,
    StartTimer(u32),
    StopTimer,
    Clip(u64),
    WatchPick,
    WatchStop,
    CopyCode(String),
    /// "10 more min" on a reminder.
    Snooze(String),
    /// Send what is in the shelf to the phone.
    ShareShelf(Vec<PathBuf>),
}

/// How long the open island waits before closing by itself when the mouse
/// leaves.
const OPEN_LEAVE: Duration = Duration::from_millis(700);
/// How long it stays open if it shrinks and the still mouse is left outside.
const CLICK_HOLD: Duration = Duration::from_secs(8);

/// How long, at least, an alert with a code stays.
const CODE_TIME: Duration = Duration::from_secs(10);
/// A reminder waits for someone to close it, but not forever.
const REMINDER_TIME: Duration = Duration::from_secs(120);
/// Width of a reminder's "+10 min" button, from the right edge.
const SNOOZE_W: f32 = 104.0;

/// Where inside the shelf it was pressed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PressTarget {
    All,
    One(usize),
    Clear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LevelKind {
    Volume,
    Brightness,
}

/// Volume step for each notch of the wheel, and brightness step (in points).
const WHEEL_BRIGHTNESS: i32 = 5;

struct LevelState {
    kind: LevelKind,
    level: Level,
    /// What the bar measures now (it animates toward `level.volume`).
    shown: f32,
    until: Instant,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Anchor {
    TopLeft,
    TopCenter,
    /// In the middle of the menu bar: at rest it fits inside.
    MenuBar,
    TopRight,
    /// Alert pill at the bottom: it grows upward from above the taskbar.
    BottomCenter,
    /// `left` and `row_center` in DIPs inside the window. With `far`, `left` counts
    /// from the right: it goes before the clock.
    Bar { left: f32, far: bool, row_center: f32, grow_up: bool },
}

#[derive(Clone)]
struct Toast {
    icon: char,
    /// The app that alerts: its icon appears instead of the other one.
    app: AppIcon,
    text: String,
    /// Value on the right (icon + text), e.g. the battery.
    detail: Option<(char, String)>,
    /// What a click copies.
    code: Option<String>,
    /// It is a reminder: no other alert covers it.
    reminder: bool,
    until: Instant,
}

struct Target {
    mode: Mode,
    width: f32,
    height: f32,
    alpha: f32,
}

pub struct Island {
    pub hwnd: HWND,
    surface: Surface,
    pos: POINT,
    scale: f32,
    anchor: Anchor,

    shared_media: SharedMedia,
    /// Synced lyrics: those of the current track and the visible line.
    lyrics: crate::lyrics::Cache,
    lyrics_on: bool,
    lyrics_online: bool,
    show_media: bool,
    /// Corner roundness (0–100 %).
    roundness: u32,
    lyric_line: Option<String>,
    media: Option<MediaInfo>,
    paused_since: Option<Instant>,
    media_tx: Sender<MediaCmd>,
    /// Allowed music sources (read by the media thread).
    media_filter: media::SourceFilter,
    /// How long an alert stays (Settings › Dynamic Island).
    toast_time: Duration,

    hover_since: Option<Instant>,
    leave_at: Option<Instant>,
    /// Where and when something was pressed on the open island.
    clicked: Option<(POINT, Instant)>,
    toast: Option<Toast>,
    /// Reminders waiting for their turn.
    reminders: std::collections::VecDeque<String>,
    clock: (String, String),
    /// Next calendar meeting ("Daily, in 10 min").
    event: Option<String>,
    /// Countdown to the meeting on the closed island ("Daily 12 min").
    badge: Option<String>,
    /// What it shows at rest and the laptop's battery (level, charging).
    rest: kyse_core::IslandRest,
    /// Width of the content at rest, with how many things and since when.
    idle_width: std::cell::Cell<(f32, usize, Instant)>,

    shared_level: SharedLevel,
    level: Option<LevelState>,
    audio: Option<AudioWatcher>,
    shared_brightness: SharedBrightness,
    brightness: Option<BrightnessControl>,

    notices: Notices,
    _privacy: Option<PrivacyWatcher>,
    _bluetooth: Option<BluetoothWatcher>,
    privacy: Vec<Usage>,
    privacy_ready: bool,
    awake_until: Option<Instant>,
    /// Windows Kyse left always on top.
    pinned: usize,
    timer: Option<crate::TimerView>,
    meter: crate::meter::Meter,
    /// Smoothed sound level for the bars (0–1).
    bar_level: f32,

    shelf: Vec<PathBuf>,
    /// There is a drag in progress somewhere (the mouse hook says so).
    dragging: bool,
    /// Kyse paused: nothing is shown.
    paused: bool,
    hidden: bool,
    /// Opened with a click, and on which tab.
    pub open: bool,
    page: kyse_core::IslandPage,
    pages: Vec<kyse_core::IslandPage>,
    /// What is shown inside each tab, and in what order.
    parts: kyse_core::Arrangement,
    open_on: kyse_core::IslandOpen,
    /// Data for the tabs.
    events: Vec<crate::EventView>,
    calendar_ready: bool,
    system: Option<crate::panel::SystemStats>,
    clips: Vec<crate::Clip>,
    agents: Option<crate::AgentsView>,
    accessories: Vec<(String, u8)>,
    watch: Option<crate::WatchView>,
    /// It goes on the display with the mouse, and which one it is on now
    /// (HMONITOR).
    follow_pointer: bool,
    monitor: isize,
    /// The settings button goes after the island in the taskbar.
    launcher_after: bool,
    /// Before the clock: how far the window keeps from it (px).
    from_tray: i32,
    /// With the button after it and the island hidden in the taskbar: the corner of
    /// the screen (in pixels) that opens it, instead of its place.
    corner: Option<(i32, i32, i32, i32)>,
    corner_held: bool,
    drag_near: bool,
    /// The drag is over the island.
    drop_hover: bool,
    press: Option<(f32, f32, PressTarget)>,

    mode: Mode,
    width: Spring,
    height: Spring,
    alpha: f32,
    target_alpha: f32,
    content: f32,
    started: Instant,

    window_visible: bool,
    dirty: bool,
    /// What the last frame looked like: while it doesn't change there is nothing to
    /// draw again.
    looks: [i32; 6],
    /// The only thing that changed is the music bars.
    only_bars: bool,
    /// Height of the bars already drawn (in half pixels).
    last_bars: [i16; 3],
    /// What the last thing shown takes up in the window, and at what opacity.
    /// `None`: the whole window has to be handed over.
    painted: Option<(RECT, f32)>,
}

/// Room to leave before the island so that the button dropped there isn't under
/// it: hidden, it would take the button's mouse. `button` is how far its two
/// ends are from where the island starts counting. Further away it isn't in the
/// way.
fn past_button(room: f32, button: Option<(f32, f32)>) -> f32 {
    match button {
        Some((near, end)) if near < room + IDLE.0 + crate::launcher::GAP && end + crate::launcher::GAP > room => end + crate::launcher::GAP,
        _ => room,
    }
}

/// In the taskbar, the island starts after a gap (the margin and the button).
/// If it doesn't fit open in its window with it, part of the gap goes into
/// moving the window: (gap left inside, how much it moves).
fn fit_open(room: f32) -> (f32, f32) {
    let moved = (room + crate::island_open::OPEN_W + TOP - WIN_W).max(0.0);
    (room - moved, moved)
}

impl Drop for Island {
    fn drop(&mut self) {
        let _ = self.media_tx.send(MediaCmd::Quit);
    }
}

impl Island {
    pub fn new(hwnd: HWND, geo: &Geometry, cfg: &Config, notify_msg: u32, level_msg: u32, notice_msg: u32) -> Result<Self> {
        let shared: SharedMedia = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let media_filter: media::SourceFilter = Arc::new(std::sync::atomic::AtomicU8::new(media::filter_bits(&cfg.island)));
        {
            let shared = shared.clone();
            let raw = hwnd.0 as isize;
            let filter = media_filter.clone();
            let changes = tx.clone();
            std::thread::Builder::new()
                .name("island-media".into())
                .spawn(move || media::run(shared, rx, changes, raw, notify_msg, filter))
                .context("start the media thread")?;
        }
        let shared_level: SharedLevel = Arc::new(Mutex::new(None));
        let audio = match audio::spawn(shared_level.clone(), hwnd.0 as isize, level_msg) {
            Ok(watcher) => Some(watcher),
            Err(err) => {
                tracing::warn!("couldn't start the audio thread: {err}");
                None
            }
        };
        let shared_brightness: SharedBrightness = Arc::new(Mutex::new(None));
        let brightness = match brightness::spawn(shared_brightness.clone(), hwnd.0 as isize, level_msg) {
            Ok(control) => Some(control),
            Err(err) => {
                tracing::warn!("couldn't start the brightness thread: {err}");
                None
            }
        };
        let notices = Notices::new(hwnd, notice_msg);
        let privacy_watcher = privacy::spawn(notices.clone())
            .map_err(|err| tracing::warn!("couldn't watch the microphone/camera: {err}"))
            .ok();
        let bluetooth_watcher = bluetooth::spawn(notices.clone())
            .map_err(|err| tracing::warn!("couldn't watch Bluetooth: {err}"))
            .ok();
        let mut island = Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            pos: POINT::default(),
            scale: 1.0,
            anchor: Anchor::TopCenter,
            shared_media: shared,
            lyrics: crate::lyrics::Cache::default(),
            lyrics_on: false,
            lyrics_online: false,
            show_media: true,
            roundness: 100,
            lyric_line: None,
            event: None,
            badge: None,
            rest: cfg.island.rest,
            idle_width: std::cell::Cell::new((0.0, 0, Instant::now())),
            media_filter,
            toast_time: Duration::from_secs(u64::from(cfg.island.notice_seconds.clamp(1, 15))),
            reminders: Default::default(),
            media: None,
            paused_since: None,
            media_tx: tx,
            hover_since: None,
            leave_at: None,
            clicked: None,
            toast: None,
            clock: local_clock(),
            shared_level,
            level: None,
            audio,
            shared_brightness,
            brightness,
            notices,
            _privacy: privacy_watcher,
            _bluetooth: bluetooth_watcher,
            privacy: Vec::new(),
            privacy_ready: false,
            awake_until: None,
            timer: None,
            meter: Default::default(),
            bar_level: 0.0,
            pinned: 0,
            shelf: Vec::new(),
            dragging: false,
            paused: false,
            hidden: false,
            follow_pointer: false,
            monitor: 0,
            open: false,
            page: kyse_core::IslandPage::Music,
            pages: cfg.island.pages.clone(),
            parts: cfg.island.parts.clone(),
            open_on: cfg.island.open_on,
            events: Vec::new(),
            calendar_ready: false,
            system: None,
            clips: Vec::new(),
            agents: None,
            accessories: Vec::new(),
            watch: None,
            launcher_after: true,
            from_tray: 0,
            corner: None,
            corner_held: false,
            drag_near: false,
            drop_hover: false,
            press: None,
            mode: Mode::Hidden,
            width: Spring::new(IDLE.0),
            height: Spring::new(IDLE.1),
            alpha: 0.0,
            target_alpha: 0.0,
            content: 0.0,
            started: Instant::now(),
            window_visible: false,
            painted: None,
            dirty: true,
            looks: [0; 6],
            only_bars: false,
            last_bars: [0; 3],
        };
        island.relayout(geo, cfg)?;
        Ok(island)
    }

    /// Works out the window's position again according to the configuration and the
    /// screen.
    pub fn relayout(&mut self, geo: &Geometry, cfg: &Config) -> Result<()> {
        let sources = media::filter_bits(&cfg.island);
        if self.media_filter.swap(sources, std::sync::atomic::Ordering::Relaxed) != sources {
            let _ = self.media_tx.send(MediaCmd::Look);
        }
        self.lyrics_on = cfg.island.enabled && cfg.island.show_media && cfg.island.lyrics;
        self.lyrics_online = cfg.island.lyrics_online;
        self.show_media = cfg.island.show_media;
        self.roundness = cfg.island.roundness.min(100);
        self.rest = cfg.island.rest;
        self.open_on = cfg.island.open_on;
        self.pages = cfg.island.pages.clone();
        self.parts = cfg.island.parts.clone();
        if self.pages.is_empty() {
            self.open = false;
        } else if !self.pages.contains(&self.page) {
            self.page = self.pages[0];
        }
        self.calendar_ready = cfg.calendar.enabled && !cfg.calendar.ics_url.trim().is_empty();
        self.lyrics.track(self.media.as_ref(), self.lyrics_on, self.lyrics_online);
        self.toast_time = Duration::from_secs(u64::from(cfg.island.notice_seconds.clamp(1, 15)));
        let s = geo.scale();
        let w_px = (WIN_W * s).ceil() as i32;
        let h_px = (WIN_H * s).ceil() as i32;
        // Keep it out of screenshots and screen sharing, if that was asked for.
        unsafe {
            let affinity = if cfg.island.in_captures { WDA_NONE } else { WDA_EXCLUDEFROMCAPTURE };
            let _ = SetWindowDisplayAffinity(self.hwnd, affinity);
        }
        // At the top it can follow the display with the mouse; in the taskbar, always
        // the main one.
        self.follow_pointer = cfg.island.enabled
            && cfg.island.display == kyse_core::IslandDisplay::Pointer
            && cfg.island.position != IslandPosition::TaskbarLeft;
        let m = if self.follow_pointer { pointer_monitor().map_or(geo.monitor, |(_, r)| r) } else { geo.monitor };
        self.monitor = if self.follow_pointer { pointer_monitor().map_or(0, |(h, _)| h) } else { 0 };
        // When off, only the alert pill is left (at the top, or at the bottom above the
        // taskbar).
        let position = if cfg.island.enabled { Some(cfg.island.position) } else { cfg.island.notice_pill_position.island_position() };
        // If Start is at the start of the taskbar, the island goes to the other side,
        // before the clock, and grows to the left.
        let far = !geo.edge.vertical() && crate::screen::start_button_first();
        let beside = !far && crate::launcher::at_start(cfg);
        let launcher_first = beside && cfg.taskbar.launcher_side == kyse_core::LauncherSide::Left;
        self.launcher_after = beside && !launcher_first;
        self.corner = None;
        let Some(position) = position else {
            let bottom = match geo.edge {
                BarEdge::Bottom => geo.bar.top.min(m.bottom),
                BarEdge::Top | BarEdge::Left | BarEdge::Right => m.bottom,
            };
            let pos = POINT { x: m.left + ((m.right - m.left) - w_px) / 2, y: bottom - h_px };
            return self.place(pos, Anchor::BottomCenter, w_px, h_px, s);
        };
        // Taskbar on one side of the screen: the island doesn't fit inside; it goes at
        // the top, next to it. The corners also leave it room.
        let position = match (position, geo.edge) {
            (IslandPosition::TaskbarLeft, BarEdge::Left) => IslandPosition::TopLeft,
            (IslandPosition::TaskbarLeft, BarEdge::Right) => IslandPosition::TopRight,
            (position, _) => position,
        };
        let on_main = m == geo.monitor;
        let left = if on_main && geo.edge == BarEdge::Left { geo.bar.right } else { m.left };
        let right = if on_main && geo.edge == BarEdge::Right { geo.bar.left } else { m.right };
        let (pos, anchor) = match position {
            IslandPosition::TopLeft => (POINT { x: left, y: m.top }, Anchor::TopLeft),
            IslandPosition::TopCenter => {
                let x = m.left + ((m.right - m.left) - w_px) / 2;
                if on_main && cfg.menu_bar.enabled {
                    (POINT { x, y: geo.bar.top }, Anchor::MenuBar)
                } else {
                    (POINT { x, y: m.top }, Anchor::TopCenter)
                }
            }
            IslandPosition::TopRight => (POINT { x: right - w_px, y: m.top }, Anchor::TopRight),
            IslandPosition::TaskbarLeft => {
                let bar_h = geo.bar_height();
                // With the button on the left, the island goes after it.
                let left = cfg.taskbar.left_margin + if launcher_first { crate::launcher::SLOT } else { 0.0 };
                let button = crate::launcher::dropped(geo, cfg);
                if self.launcher_after {
                    let (x, w) = (geo.bar.left, (CORNER_W * s).ceil() as i32);
                    self.corner = Some((x, geo.bar.top, x + w, geo.bar.bottom));
                }
                let (left, x) = if far {
                    let end = crate::screen::tray_start(false).unwrap_or(geo.bar.right);
                    let button = button.map(|(start, stop)| ((end as f32 - stop) / s, (end as f32 - start) / s));
                    let (room, moved) = fit_open(past_button(crate::launcher::room_at_tray(cfg), button));
                    self.from_tray = (moved * s).round() as i32;
                    (room, (end - self.from_tray - w_px).max(geo.bar.left))
                } else {
                    let button = button.map(|(start, stop)| ((start - geo.bar.left as f32) / s, (stop - geo.bar.left as f32) / s));
                    let (room, moved) = fit_open(past_button(left, button));
                    (room, geo.bar.left + (moved * s).round() as i32)
                };
                match geo.edge {
                    BarEdge::Bottom | BarEdge::Left | BarEdge::Right => (
                        POINT { x, y: geo.bar.bottom - h_px },
                        Anchor::Bar { left, far, row_center: h_px as f32 / s - bar_h / 2.0, grow_up: true },
                    ),
                    BarEdge::Top => (
                        POINT { x, y: geo.bar.top },
                        Anchor::Bar { left, far, row_center: bar_h / 2.0, grow_up: false },
                    ),
                }
            }
        };
        self.place(pos, anchor, w_px, h_px, s)
    }

    fn place(&mut self, pos: POINT, anchor: Anchor, w_px: i32, h_px: i32, s: f32) -> Result<()> {
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px, h_px)?;
        }
        if (pos != self.pos || anchor != self.anchor) && self.window_visible {
            self.alpha = 0.0; // it fades in at its new place
        }
        self.pos = pos;
        self.painted = None;
        self.anchor = anchor;
        self.scale = s;
        self.dirty = true;
        Ok(())
    }

    /// With "the display with the mouse": did the mouse go to another display?
    /// (Then it has to be placed again.) While the island is in use it doesn't
    /// move.
    pub fn pointer_moved_screen(&self) -> bool {
        self.follow_pointer && self.hover_since.is_none() && pointer_monitor().is_some_and(|(h, _)| h != self.monitor)
    }

    /// A rule or a profile hides it for now.
    pub fn set_hidden(&mut self, hidden: bool) {
        self.hidden = hidden;
    }

    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        self.dirty = true;
    }

    /// Hidden (or paying attention to the mouse unseen): it takes no room in the
    /// taskbar.
    fn lurking(&self) -> bool {
        self.alpha < 0.05 && self.target_alpha < 0.05
    }

    pub fn in_bar(&self) -> bool {
        matches!(self.anchor, Anchor::Bar { .. })
    }

    /// Before the clock: it moves aside when icons come and go in its area.
    pub fn follow_tray(&mut self, geo: &Geometry) -> bool {
        if !matches!(self.anchor, Anchor::Bar { far: true, .. }) {
            return false;
        }
        let end = crate::screen::tray_start(false).unwrap_or(geo.bar.right);
        let x = (end - self.from_tray - self.surface.width).max(geo.bar.left);
        self.dirty |= x != self.pos.x;
        std::mem::replace(&mut self.pos.x, x) != x
    }

    /// Right edge of the pill in screen pixels, if it is visible in the taskbar (to
    /// place the settings button after it).
    pub fn bar_right_edge(&self) -> Option<f32> {
        if !matches!(self.anchor, Anchor::Bar { far: false, .. }) || self.lurking() {
            return None;
        }
        let (pill, _) = self.pill();
        Some(self.pos.x as f32 + pill.right * self.scale)
    }

    /// The system volume or the brightness changed (both use the same message). If
    /// the island is turned off for the volume, it shows nothing.
    pub fn on_level(&mut self, cfg: &IslandConfig) {
        let brightness_event = self.shared_brightness.lock().unwrap().take();
        if let Some(event) = brightness_event {
            match event {
                brightness::Event::Level(value) => self.show_level(LevelKind::Brightness, Level { volume: value, muted: false }),
                brightness::Event::Contrast(v) => self.notify(crate::glyph::BRIGHTNESS, tf!("Contrast to {v}%")),
                brightness::Event::Input(code) => {
                    self.notify(crate::glyph::MONITOR, tf!("Monitor to {}", kyse_core::automations::input_name(code)))
                }
                brightness::Event::Unsupported => {
                    self.notify(crate::glyph::WARNING, t!("The monitor does not allow changing that (DDC/CI)").into())
                }
            }
            return;
        }
        let level = self.shared_level.lock().unwrap().take();
        let Some(level) = level else { return };
        if cfg.show_volume {
            self.show_level(LevelKind::Volume, level);
        }
    }

    fn show_level(&mut self, kind: LevelKind, level: Level) {
        let until = Instant::now() + LEVEL_TIME;
        match &mut self.level {
            Some(state) if state.kind == kind => {
                state.level = level;
                state.until = until;
            }
            _ => self.level = Some(LevelState { kind, level, shown: level.volume, until }),
        }
        self.dirty = true;
    }

    /// Wheel over the island: volume, or brightness with Ctrl. `notches` > 0
    /// raises.
    pub fn on_wheel(&mut self, notches: f32, ctrl: bool, cfg: &IslandConfig) {
        if !cfg.enabled || !cfg.scroll_volume || !self.is_visible() {
            return;
        }
        if ctrl {
            if let Some(control) = &self.brightness {
                let monitor = unsafe { MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST) };
                control.step(brightness::Which::One(monitor.0 as isize), (notches * WHEEL_BRIGHTNESS as f32).round() as i32);
            }
        } else if let Some(audio) = &self.audio {
            audio.step(notches * cfg.volume_step.clamp(1, 20) as f32 / 100.0);
        }
    }

    /// The wheel over the menu bar's volume icon.
    pub fn step_volume(&self, notches: f32, cfg: &IslandConfig) {
        if let Some(audio) = &self.audio {
            audio.step(notches * cfg.volume_step.clamp(1, 20) as f32 / 100.0);
        }
    }

    /// What is playing and how to control it, for the control center.
    pub fn media_link(&self) -> Option<(SharedMedia, Sender<MediaCmd>)> {
        Some((self.shared_media.clone(), self.media_tx.clone()))
    }

    /// Brightness of all the external monitors, with a shortcut.
    pub fn step_brightness(&self, delta: i32) {
        if let Some(control) = &self.brightness {
            control.step(brightness::Which::All, delta);
        }
    }

    pub fn set_monitor(&self, which: brightness::Which, set: brightness::MonitorSet) {
        if let Some(control) = &self.brightness {
            control.set(which, set);
        }
    }

    /// Middle click: mute or unmute.
    pub fn on_middle_click(&mut self, cfg: &IslandConfig) {
        if cfg.enabled && cfg.scroll_volume && self.is_visible() {
            if let Some(audio) = &self.audio {
                audio.toggle_mute();
            }
        }
    }

    pub fn notify(&mut self, icon: char, text: String) {
        self.notify_detail(icon, text, None);
    }

    /// An alert about an app, with its icon (`icon`, if it isn't found).
    pub fn notify_app(&mut self, app: AppIcon, icon: char, text: String) {
        self.notify(icon, text);
        if let Some(toast) = &mut self.toast {
            toast.app = app;
        }
    }

    fn notify_detail(&mut self, icon: char, text: String, detail: Option<(char, String)>) {
        self.keep_reminder();
        self.toast = Some(Toast { icon, app: AppIcon::default(), text, detail, code: None, reminder: false, until: Instant::now() + self.toast_time });
        self.dirty = true;
    }

    /// A reminder. If there is another one in view, it waits.
    pub fn remind(&mut self, text: String) {
        self.reminders.push_back(text);
        self.next_reminder();
    }

    /// Another alert is going to cover it: it will come back when that ends.
    fn keep_reminder(&mut self) {
        if let Some(t) = self.toast.take_if(|t| t.reminder) {
            self.reminders.push_front(t.text);
        }
    }

    fn next_reminder(&mut self) {
        if self.toast.is_some() {
            return;
        }
        let Some(text) = self.reminders.pop_front() else { return };
        let detail = Some((glyph::STOPWATCH, "+10 min".to_string()));
        self.toast = Some(Toast { icon: glyph::BELL, app: AppIcon::default(), text, detail, code: None, reminder: true, until: Instant::now() + REMINDER_TIME });
        self.dirty = true;
    }

    /// An alert with a code: it stays a while longer and a click copies it.
    pub fn notify_code(&mut self, app: AppIcon, icon: char, text: String, code: String) {
        self.keep_reminder();
        let until = Instant::now() + self.toast_time.max(CODE_TIME);
        self.toast = Some(Toast { icon, app, text, detail: Some((glyph::COPY, code.clone())), code: Some(code), reminder: false, until });
        self.dirty = true;
    }

    /// Alerts from the watcher threads (microphone/camera, Bluetooth).
    pub fn on_notices(&mut self, cfg: &IslandConfig) {
        for notice in self.notices.drain() {
            match notice {
                Notice::Privacy(now) => {
                    // What was already in use at startup only turns on the indicator.
                    let first = !self.privacy_ready;
                    self.privacy_ready = true;
                    let started = now.iter().find(|u| !self.privacy.contains(u)).cloned().filter(|_| !first);
                    self.privacy = now;
                    if let (Some(u), true) = (started, cfg.show_privacy) {
                        let (icon, what) = match u.sensor {
                            Sensor::Microphone => (glyph::MICROPHONE, t!("the microphone")),
                            Sensor::Camera => (glyph::CAMERA, t!("the camera")),
                        };
                        self.notify(icon, tf!("{} is using {what}", u.app));
                    }
                }
                Notice::Device { name, connected, battery } if cfg.show_devices => {
                    let text = if connected { tf!("{name} connected") } else { tf!("{name} disconnected") };
                    let detail = battery.map(|b| (bluetooth::battery_glyph(b), percent(b)));
                    self.notify_detail(glyph::HEADPHONES, text, detail);
                }
                Notice::Device { .. } => {}
            }
        }
        self.dirty = true;
    }

    /// End of the "keep awake" with a duration, for the countdown.
    pub fn set_awake_until(&mut self, until: Option<Instant>) {
        self.awake_until = until;
        self.dirty = true;
    }

    /// How many windows are pinned on top (shown at rest).
    pub fn set_pinned(&mut self, count: usize) {
        if self.pinned != count {
            self.pinned = count;
            self.dirty = true;
        }
    }

    /// Timer running (or `None` to remove it).
    pub fn set_event(&mut self, event: Option<String>) {
        if self.event != event {
            self.event = event;
            self.dirty = true;
        }
    }

    /// Countdown to the meeting for the closed island (or `None`).
    pub fn set_badge(&mut self, badge: Option<String>) {
        if self.badge != badge {
            self.badge = badge;
            self.dirty = true;
        }
    }

    pub fn set_events(&mut self, events: Vec<crate::EventView>) {
        if self.events != events {
            self.events = events;
            self.dirty |= self.mode == Mode::Open;
        }
    }

    pub fn set_system(&mut self, stats: crate::panel::SystemStats) {
        let before = self.rest_pieces();
        self.system = Some(stats);
        self.dirty |= self.showing(kyse_core::IslandPage::System) || self.rest_changed(&before);
    }

    pub fn set_accessories(&mut self, levels: Vec<(String, u8)>) {
        if self.accessories != levels {
            self.accessories = levels;
            self.dirty = true;
        }
    }

    pub fn set_clips(&mut self, clips: Vec<crate::Clip>) {
        if self.clips != clips {
            self.clips = clips;
            self.dirty |= self.mode == Mode::Open;
        }
    }

    pub fn set_agents(&mut self, agents: Option<crate::AgentsView>) {
        if self.agents != agents {
            self.agents = agents;
            self.dirty = true;
        }
    }

    pub fn set_watch(&mut self, watch: Option<crate::WatchView>) {
        if self.watch != watch {
            self.watch = watch;
            self.dirty = true;
        }
    }

    /// The open island shows this tab.
    pub fn showing(&self, page: kyse_core::IslandPage) -> bool {
        self.open && self.page == page
    }

    pub fn wants_stats(&self) -> bool {
        self.showing(kyse_core::IslandPage::System)
    }

    /// Tab it opens with: whatever is going on (music, timer…).
    fn default_page(&self) -> kyse_core::IslandPage {
        use kyse_core::IslandPage as P;
        let want = if self.media.is_some() {
            P::Music
        } else if self.timer.is_some() {
            P::Timer
        } else if self.watch.as_ref().is_some_and(|w| w.active) {
            P::Watch
        } else if !self.events.is_empty() {
            P::Calendar
        } else {
            self.page
        };
        if self.pages.contains(&want) { want } else { self.pages.first().copied().unwrap_or(want) }
    }

    /// What the open island draws.
    fn open_view(&self, cfg: &IslandConfig) -> crate::island_open::OpenView {
        let music = self.visible_media(cfg).map(|m| {
            let (position, duration) = match *media::TIMELINE.lock().unwrap() {
                Some(t) => (t.now_ms().min(m.duration_ms.max(t.now_ms())), m.duration_ms),
                None => (0, m.duration_ms),
            };
            let lyrics = self.lyrics_around(position);
            crate::island_open::MusicView {
                title: m.title.clone(),
                artist: m.artist.clone(),
                app: m.app.clone(),
                playing: m.playing,
                has_art: m.art.is_some(),
                sample: false,
                position: if duration > 0 { position.min(duration) } else { position },
                duration,
                lyrics,
            }
        });
        let volume = audio::CURRENT.lock().unwrap().as_ref().map(|(l, name)| (l.volume, l.muted, name.clone()));
        crate::island_open::OpenView {
            pages: self.pages.clone(),
            page: self.page,
            parts: self.parts.visible(kyse_core::IslandPart::of(self.page), kyse_core::IslandPart::id),
            music,
            volume,
            events: self.events.clone(),
            calendar_ready: self.calendar_ready,
            stats: self.system,
            timer: self.timer.as_ref().and_then(|t| {
                let text = self.timer_text()?;
                let clock = text.rsplit(' ').next().unwrap_or(&text).to_string();
                Some((clock, t.phase.clone()))
            }),
            shelf: self.shelf.iter().map(|p| shelf_item(p)).collect(),
            clips: self.clips.clone(),
            agents: self.agents.clone(),
            accessories: self.accessories.clone(),
            watch: self.watch.clone(),
        }
    }

    /// The three lines of the lyrics around `ms` (if there are lyrics).
    fn lyrics_around(&self, ms: u64) -> Option<[String; 3]> {
        if !self.lyrics_on {
            return None;
        }
        let lyrics = self.lyrics.ready()?;
        let i = lyrics.lines.partition_point(|(t, _)| *t <= ms + 250);
        let line = |k: Option<usize>| k.and_then(|k| lyrics.lines.get(k)).map(|(_, t)| t.clone()).unwrap_or_default();
        Some([line(i.checked_sub(2)), line(i.checked_sub(1)), line(Some(i))])
    }

    /// What was chosen in "At rest it shows", with what is known now.
    fn rest_pieces(&self) -> Vec<Piece> {
        let mut out = Vec::new();
        let r = &self.rest;
        if r.clock {
            out.push(Piece::text(self.clock.0.clone()));
        }
        if r.date {
            out.push(Piece { dim: true, ..Piece::text(self.clock.1.clone()) });
        }
        if let Some(s) = &self.system {
            let gauge = |label: &'static str, v: f32| Piece { label, room: "88%", ..Piece::text(percent(v.round() as u32)) };
            if r.cpu {
                out.push(gauge("CPU", s.cpu));
            }
            if let (true, Some(gpu)) = (r.gpu, s.gpu) {
                out.push(gauge("GPU", gpu));
            }
            if r.memory {
                out.push(gauge("RAM", s.memory));
            }
            for (on, label, rate) in [(r.download, "↓", s.down), (r.upload, "↑", s.up)] {
                if on {
                    // Below 1 KB/s it is noise: the unit doesn't flicker.
                    let text = if rate < 1000 { "0 KB/s".to_string() } else { crate::panel::rate_label(rate) };
                    out.push(Piece { label, room: "88 KB/s", ..Piece::text(text) });
                }
            }
            if let (true, Some((level, charging))) = (r.battery, s.battery) {
                let icon = if charging { glyph::BATTERY_CHARGING } else { bluetooth::battery_glyph(level) };
                out.push(Piece::icon(icon, TEXT_SECONDARY, percent(level)));
            }
        }
        if let (true, Some((_, level))) = (r.accessories, self.accessories.iter().min_by_key(|(_, level)| *level)) {
            let tint = if *level <= 20 { AWAKE } else { TEXT_SECONDARY };
            out.push(Piece::icon(glyph::HEADPHONES, tint, percent(*level)));
        }
        if let Some(a) = &self.agents {
            // The one that will run out first.
            let limit = a.limits.iter().filter(|_| r.ai_limit).max_by(|x, y| x.used.total_cmp(&y.used));
            if let Some(limit) = limit {
                let tint = if limit.used >= 80.0 { AWAKE } else { TEXT_SECONDARY };
                out.push(Piece::icon(glyph::EFFECTS, tint, percent(limit.used.round() as u32)));
            }
            if r.ai_tokens && a.today_tokens > 0 {
                let text = tf!("{} tokens", crate::island_open::tokens_label(a.today_tokens));
                // With the limit next to it, the spark is already there.
                out.push(if limit.is_some() { Piece::text(text) } else { Piece::icon(glyph::EFFECTS, TEXT_SECONDARY, text) });
            }
        }
        out
    }

    fn rest_changed(&self, before: &[Piece]) -> bool {
        self.mode == Mode::Idle && self.rest_pieces() != before
    }

    /// Everything the pill has at rest: first whatever is going on.
    fn idle_pieces(&self, cfg: &IslandConfig) -> Vec<Piece> {
        let mut out = Vec::new();
        let (mic, cam) = self.sensors(cfg);
        for (on, icon, tint) in [(mic, glyph::MICROPHONE, MICROPHONE), (cam, glyph::CAMERA, CAMERA)] {
            if on {
                out.push(Piece::icon(icon, tint, String::new()));
            }
        }
        out.extend(self.pinned_text().map(|t| Piece::icon(glyph::PIN, TEXT, t)));
        out.extend(self.timer_text().map(|t| Piece::icon(glyph::STOPWATCH, AWAKE, t)));
        out.extend(self.awake_text().map(|t| Piece::icon(glyph::COFFEE, AWAKE, t)));
        out.extend(self.badge.clone().map(|t| Piece::icon(glyph::CALENDAR, AWAKE, t)));
        out.extend(self.rest_pieces());
        out
    }

    /// The width used for `need`: it grows at once and shrinks calmly.
    fn settled(&self, need: f32, count: usize) -> f32 {
        let (width, before, since) = self.idle_width.get();
        if need >= width || count != before || since.elapsed() >= SHRINK_AFTER {
            self.idle_width.set((need, count, Instant::now()));
            return need;
        }
        width
    }

    pub fn set_timer(&mut self, timer: Option<crate::TimerView>) {
        if self.timer != timer {
            self.timer = timer;
            self.dirty = true;
        }
    }

    /// "12:34" or "Break 4:59".
    pub(crate) fn timer_text(&self) -> Option<String> {
        let timer = self.timer.as_ref()?;
        let left = timer.ends.saturating_duration_since(Instant::now()).as_secs();
        let clock = if left >= 3600 {
            format!("{}:{:02}:{:02}", left / 3600, left / 60 % 60, left % 60)
        } else {
            format!("{}:{:02}", left / 60, left % 60)
        };
        Some(match &timer.phase {
            Some(phase) => format!("{phase} {clock}"),
            None => clock,
        })
    }

    fn pinned_text(&self) -> Option<String> {
        (self.pinned > 0).then(|| self.pinned.to_string())
    }

    /// Is there anything to draw in the pill at rest? (countdown or sensors)
    pub(crate) fn awake_text(&self) -> Option<String> {
        let left = self.awake_until?.checked_duration_since(Instant::now())?;
        let minutes = left.as_secs().div_ceil(60);
        Some(if minutes >= 60 { tf!("{} h {:02}", minutes / 60, minutes % 60) } else { tf!("{minutes} min") })
    }

    fn sensors(&self, cfg: &IslandConfig) -> (bool, bool) {
        if !cfg.show_privacy {
            return (false, false);
        }
        let mic = self.privacy.iter().any(|u| u.sensor == Sensor::Microphone);
        let cam = self.privacy.iter().any(|u| u.sensor == Sensor::Camera);
        (mic, cam)
    }

    // --- Shelf -------------------------------------------------------------

    pub fn set_dragging(&mut self, active: bool) {
        self.dragging = active;
        if !active {
            self.drag_near = false;
        }
        self.dirty = true;
    }

    pub fn on_drop(&mut self, event: DropEvent) {
        match event {
            DropEvent::Hover(over) => self.drop_hover = over,
            DropEvent::Over => return,
            DropEvent::Drop(paths) => {
                for path in paths {
                    if !self.shelf.contains(&path) {
                        self.shelf.push(path);
                    }
                }
                self.dragging = false;
                self.drag_near = false;
            }
        }
        self.dirty = true;
    }

    pub fn remove_files(&mut self, paths: &[PathBuf]) {
        self.shelf.retain(|p| !paths.contains(p));
        self.dirty = true;
        self.dirty = true;
    }

    fn shelf_layout(&self) -> Option<(Rect, Mode)> {
        matches!(self.mode, Mode::Shelf | Mode::ShelfOpen).then(|| (self.pill().0, self.mode))
    }

    /// Button pressed inside the shelf (in window pixels).
    pub fn on_press(&mut self, px: f32, py: f32) {
        self.press = None;
        if self.mode == Mode::Open {
            let (pill, _) = self.pill();
            let view = self.open_view_cached();
            if let Some(crate::island_open::Hit::ShelfRow(i)) = crate::island_open::hit(&pill, &view, px / self.scale, py / self.scale) {
                self.press = Some((px, py, PressTarget::One(i)));
            }
            return;
        }
        let Some((pill, mode)) = self.shelf_layout() else { return };
        if self.content < 0.5 {
            return;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        let (cx, cy, r) = clear_button(&pill, mode);
        let target = if (x - cx).powi(2) + (y - cy).powi(2) <= (r + 4.0).powi(2) {
            PressTarget::Clear
        } else if mode == Mode::ShelfOpen && y > pill.top + SHELF_HEADER {
            let row = ((y - pill.top - SHELF_HEADER) / SHELF_ROW) as usize;
            if row < SHELF_ROWS.min(self.shelf.len()) { PressTarget::One(row) } else { PressTarget::All }
        } else {
            PressTarget::All
        };
        self.press = Some((px, py, target));
    }

    /// With the button pressed: if it is a drag by now, returns which files to take
    /// out.
    pub fn on_drag_move(&mut self, px: f32, py: f32) -> Option<Vec<PathBuf>> {
        let (x0, y0, target) = self.press?;
        if target == PressTarget::Clear || (px - x0).abs().max((py - y0).abs()) < 6.0 * self.scale {
            return None;
        }
        self.press = None;
        match target {
            PressTarget::One(i) => self.shelf.get(i).map(|p| vec![p.clone()]),
            _ => Some(self.shelf.clone()),
        }
    }

    /// Is the cursor near the island? (during a drag)
    fn cursor_near(&self) -> bool {
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        let (pill, _) = self.pill();
        let s = self.scale;
        let reach = DROP_REACH * s;
        let (left, top) = (self.pos.x as f32 + pill.left * s - reach, self.pos.y as f32 + pill.top * s - reach);
        let (right, bottom) = (self.pos.x as f32 + pill.right * s + reach, self.pos.y as f32 + pill.bottom * s + reach);
        let (x, y) = (pt.x as f32, pt.y as f32);
        x >= left && x <= right && y >= top && y <= bottom
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    fn hovered(&self) -> bool {
        match (self.hover_since, self.leave_at) {
            (Some(since), None) => since.elapsed() >= HOVER_DELAY,
            (Some(since), Some(left)) => since.elapsed() >= HOVER_DELAY && left.elapsed() < LEAVE_GRACE,
            _ => false,
        }
    }

    fn visible_media<'a>(&'a self, cfg: &IslandConfig) -> Option<&'a MediaInfo> {
        if cfg.show_media {
            self.media.as_ref()
        } else {
            None
        }
    }

    fn target(&self, cfg: &IslandConfig, fullscreen: bool, gfx: &Gfx) -> Target {
        // Hidden but "lying in wait": almost transparent (1/255), invisible to the eye
        // but still receiving the mouse so it can open.
        let idle_alpha = match (cfg.hide_when_idle, cfg.reveal_on_hover) {
            (false, _) => 1.0,
            // It opens from the corner: its place doesn't take the mouse.
            (true, true) if self.corner_mode(cfg) => 0.0,
            (true, true) => LURK_ALPHA,
            (true, false) => 0.0,
        };
        let hidden = Target { mode: Mode::Hidden, width: IDLE.0, height: IDLE.1, alpha: 0.0 };
        if self.paused || self.hidden || !cfg.notices_on() || (cfg.hide_in_fullscreen && fullscreen) {
            return hidden;
        }
        if cfg.enabled && cfg.shelf && (self.drop_hover || (self.dragging && self.drag_near)) {
            return Target { mode: Mode::Drop, width: 300.0, height: 56.0, alpha: 1.0 };
        }
        if self.open && cfg.enabled {
            let height = crate::island_open::height(&self.open_view(cfg));
            return Target { mode: Mode::Open, width: crate::island_open::OPEN_W, height, alpha: 1.0 };
        }
        if self.level.is_some() {
            let muted = self.level.as_ref().is_some_and(|l| l.level.muted);
            let width = LEVEL_SIDES + LEVEL_TRACK + level_value_width(muted, |font, text| gfx.measure(font, text));
            return Target { mode: Mode::Level, width, height: 40.0, alpha: 1.0 };
        }
        if let Some(toast) = &self.toast {
            let detail = toast.detail.as_ref().map_or(0.0, |(_, d)| gfx.measure(Font::Body, d) + 34.0);
            let w = (gfx.measure(Font::Body, &toast.text) + 60.0 + detail).min(MAX_W);
            return Target { mode: Mode::Toast, width: w, height: 40.0, alpha: 1.0 };
        }
        // Alert pill: outside an alert it isn't visible.
        if !cfg.enabled {
            return hidden;
        }
        let media = self.visible_media(cfg);
        let shelf = cfg.shelf && !self.shelf.is_empty();
        // "Only with a click": when the mouse goes over it nothing opens.
        if self.hovered() && self.open_on == kyse_core::IslandOpen::Hover {
            if shelf {
                let rows = self.shelf.len().min(SHELF_ROWS) as f32;
                let more = if self.shelf.len() > SHELF_ROWS { 22.0 } else { 0.0 };
                return Target { mode: Mode::ShelfOpen, width: 340.0, height: SHELF_HEADER + rows * SHELF_ROW + more + 8.0, alpha: 1.0 };
            }
            if media.is_some() {
                let extra = if self.lyrics_on && self.lyrics.ready().is_some() { LYRIC_H } else { 0.0 };
                return Target { mode: Mode::Expanded, width: EXPANDED.0, height: EXPANDED.1 + extra, alpha: 1.0 };
            }
            let (time, date) = &self.clock;
            let mut w = (gfx.measure(Font::Clock, time) + gfx.measure(Font::Caption, date) + 68.0).min(MAX_W);
            if let Some(event) = &self.event {
                // Below the time, the next meeting.
                w = w.max((gfx.measure(Font::Caption, event) + 76.0).min(MAX_W));
                return Target { mode: Mode::Clock, width: w, height: 82.0, alpha: 1.0 };
            }
            return Target { mode: Mode::Clock, width: w, height: 52.0, alpha: 1.0 };
        }
        if shelf {
            let w = (gfx.measure(Font::Body, &shelf_label(&self.shelf)) + 72.0).min(MAX_W);
            return Target { mode: Mode::Shelf, width: w, height: 34.0, alpha: 1.0 };
        }
        if let Some(m) = media {
            let lingering = self.paused_since.is_none_or(|t| t.elapsed() < PAUSED_LINGER);
            if m.playing || lingering {
                // With cover art: cover on the left and equalizer on the right.
                let extra = if m.art.is_some() { 72.0 } else { 56.0 };
                let w = (gfx.measure(Font::Body, &m.title) + extra + 2.0).clamp(90.0, MAX_W);
                return Target { mode: Mode::Compact, width: w, height: 34.0, alpha: 1.0 };
            }
        }
        // At rest it can have the countdown and the sensors in use; with them it is
        // visible even if "hide when there's nothing" is on.
        let pieces = self.idle_pieces(cfg);
        if !pieces.is_empty() {
            let (count, need) = fitting(&pieces, |font, text| gfx.measure(font, text));
            return Target { mode: Mode::Idle, width: self.settled(need, count) + IDLE_PAD * 2.0, height: 28.0, alpha: 1.0 };
        }
        Target { mode: Mode::Idle, width: IDLE.0, height: IDLE.1, alpha: idle_alpha }
    }

    /// Would it change mode right now (e.g. when the pause ends)?
    pub fn mode_outdated(&self, cfg: &IslandConfig, fullscreen: bool, gfx: &Gfx) -> bool {
        self.target(cfg, fullscreen, gfx).mode != self.mode
    }

    /// Moves the animation forward. Returns the interval of the next frame, or
    /// `None` if it is still.
    pub fn tick(&mut self, dt: f32, cfg: &IslandConfig, fullscreen: bool, gfx: &Gfx) -> Option<u32> {
        let now = Instant::now();
        if self.toast.as_ref().is_some_and(|t| now >= t.until) {
            self.toast = None;
        }
        self.next_reminder();
        // Covered by a game or a full-screen video, it doesn't spend anything.
        if cfg.hide_in_fullscreen && fullscreen {
            if let Some(t) = self.toast.as_mut().filter(|t| t.reminder) {
                t.until = now + REMINDER_TIME;
            }
        }
        if self.level.as_ref().is_some_and(|l| now >= l.until || (l.kind == LevelKind::Volume && !cfg.show_volume)) {
            self.level = None;
        }
        let corner = self.corner_mode(cfg);
        if corner {
            if self.cursor_in_corner() {
                if self.hover_since.is_none() {
                    self.hover_since = Some(now);
                }
                self.leave_at = None;
                self.corner_held = true;
            } else if std::mem::take(&mut self.corner_held) && self.hover_since.is_some() {
                // Time to take the mouse from the corner to the island.
                self.leave_at = Some(now + CORNER_GRACE - LEAVE_GRACE.min(CORNER_GRACE));
            }
        }
        let grace = if self.open { OPEN_LEAVE } else { LEAVE_GRACE };
        if self.open && self.leave_at.is_some() && self.resting_on_click() {
            // The mouse didn't leave: the island changed height when switching tabs.
            self.leave_at = Some(now);
        }
        if self.leave_at.is_some_and(|t| t.elapsed() >= grace) {
            self.hover_since = None;
            self.leave_at = None;
            if self.open {
                self.open = false;
                self.dirty = true;
            }
        }

        if self.dragging && cfg.shelf {
            self.drag_near = self.cursor_near();
        }
        let target = self.target(cfg, fullscreen, gfx);
        self.target_alpha = target.alpha;
        if target.mode != self.mode {
            self.mode = target.mode;
            self.content = 0.0;
        }

        let mut moving = self.width.step(target.width, dt);
        if let Some(state) = &mut self.level {
            moving |= approach(&mut state.shown, state.level.volume, dt, 22.0);
        }
        moving |= self.height.step(target.height, dt);
        moving |= approach(&mut self.alpha, target.alpha, dt, 14.0);
        let near = (self.width.value - target.width).abs() < 30.0 && (self.height.value - target.height).abs() < 12.0;
        if near {
            moving |= approach(&mut self.content, 1.0, dt, 10.0);
        } else {
            moving = true;
        }

        let playing = self.visible_media(cfg).is_some_and(|m| m.playing);
        if playing && cfg.music_bars && matches!(self.mode, Mode::Compact | Mode::Expanded) {
            // Square root so that quiet music shows too; it rises fast and falls gently.
            let target = self.meter.peak().unwrap_or(0.0).sqrt();
            if target > self.bar_level {
                self.bar_level = target;
            } else {
                approach(&mut self.bar_level, target, dt, 9.0);
            }
        } else {
            self.bar_level = 0.0;
        }
        // With Windows animations turned off, the equalizer stays still.
        let live = matches!(self.mode, Mode::Compact | Mode::Expanded) && playing && self.alpha > 0.0 && !theme::reduced_motion();
        // Lyrics: the line changes with the song; while they are being looked for, keep
        // watching.
        let lyric = if self.mode == Mode::Expanded { self.current_lyric() } else { None };
        if lyric != self.lyric_line {
            self.lyric_line = lyric;
            self.dirty = true;
        }
        let lyric_live = (self.mode == Mode::Expanded && self.lyrics_on && self.media.is_some())
            || (self.mode == Mode::Open && self.page == kyse_core::IslandPage::Music && playing);
        let open_ticking = self.mode == Mode::Open && self.page == kyse_core::IslandPage::Timer && self.timer.is_some();
        if lyric_live || open_ticking {
            self.dirty = true;
        }
        let waiting = (self.hover_since.is_some() && !self.hovered())
            || self.leave_at.is_some()
            || self.toast.is_some()
            || self.level.is_some()
            || (self.dragging && cfg.shelf);

        // An alert on screen, or the last steps of an animation, look the same frame
        // after frame.
        let looks = self.looks_now();
        if looks != self.looks {
            self.looks = looks;
            self.dirty = true;
        }
        self.only_bars = false;
        if live {
            // It is redrawn if the bars change by at least half a pixel.
            let t = self.started.elapsed().as_secs_f32();
            let level = cfg.music_bars.then_some(self.bar_level);
            let key = bar_heights(true, t, level).map(|h| (h * self.scale * 2.0).round() as i16);
            if key != self.last_bars {
                self.last_bars = key;
                self.only_bars = !self.dirty;
                self.dirty = true;
            }
        }
        if moving {
            Some(16)
        } else if waiting {
            Some(33)
        } else if lyric_live {
            Some(150)
        } else if open_ticking {
            Some(500)
        } else if live {
            // The bars don't need more than 20 frames per second.
            Some(50)
        } else if corner {
            // Watches the corner cheaply: ten times per second.
            Some(100)
        } else {
            None
        }
    }

    /// Island hidden in the taskbar with the button in its place: it opens from the
    /// corner.
    fn corner_mode(&self, cfg: &IslandConfig) -> bool {
        self.corner.is_some() && cfg.enabled && cfg.hide_when_idle && cfg.reveal_on_hover && !self.paused && !self.hidden
    }

    fn cursor_in_corner(&self) -> bool {
        let Some((left, top, right, bottom)) = self.corner else { return false };
        let mut pt = POINT::default();
        if unsafe { GetCursorPos(&mut pt) }.is_err() {
            return false;
        }
        pt.x >= left && pt.x < right && pt.y >= top && pt.y < bottom
    }

    fn pill(&self) -> (Rect, f32) {
        let w = self.width.value.max(12.0);
        let h = self.height.value.max(8.0);
        let (left, top) = match self.anchor {
            Anchor::TopLeft => (SIDE, TOP),
            Anchor::TopCenter => ((WIN_W - w) / 2.0, TOP),
            // As it grows it comes away from the edge of the screen a little.
            Anchor::MenuBar => ((WIN_W - w) / 2.0, ((crate::menubar::HEIGHT - h) / 2.0).max(((h - crate::menubar::HEIGHT) / 6.0).min(TOP / 2.0))),
            Anchor::TopRight => (self.surface.width as f32 / self.scale - SIDE - w, TOP),
            Anchor::BottomCenter => ((WIN_W - w) / 2.0, self.surface.height as f32 / self.scale - TOP - h),
            Anchor::Bar { left, far, row_center, grow_up } => {
                // Hidden with the button after it: the button goes to the start and the area
                // that opens it comes next, without a gap.
                let left = if self.launcher_after && self.lurking() { left + crate::launcher::SLOT } else { left };
                let left = if far { self.surface.width as f32 / self.scale - left - w } else { left };
                let top = if h <= BAR_ROW {
                    row_center - h / 2.0
                } else if grow_up {
                    row_center + BAR_ROW / 2.0 - h
                } else {
                    row_center - BAR_ROW / 2.0
                };
                (left, top)
            }
        };
        (rect(left, top, left + w, top + h), corner_radius(h, self.roundness))
    }

    /// While the Settings slider is dragged: it changes at once, without saving or
    /// placing anything again.
    pub fn set_roundness(&mut self, pct: u32) {
        if self.roundness != pct.min(100) {
            self.roundness = pct.min(100);
            self.dirty = true;
        }
    }

    /// Everything that moves, rounded to what can be seen: a quarter of a pixel and
    /// one level of opacity.
    fn looks_now(&self) -> [i32; 6] {
        let px = |dips: f32| (dips * self.scale * 4.0).round() as i32;
        let level = |a: f32| (a * 255.0).round() as i32;
        [
            self.mode as i32,
            px(self.width.value),
            px(self.height.value),
            level(self.alpha),
            level(self.content),
            self.level.as_ref().map_or(-1, |l| px(l.shown * LEVEL_TRACK)),
        ]
    }

    /// Draws if something changed.
    pub fn render_if_needed(&mut self, gfx: &mut Gfx, cfg: &IslandConfig) {
        if self.dirty {
            self.render(gfx, cfg);
        }
        self.dirty = false;
    }

    fn render(&mut self, gfx: &mut Gfx, cfg: &IslandConfig) {
        if self.alpha <= 0.002 && self.target_alpha == 0.0 {
            if self.window_visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.window_visible = false;
            }
            return;
        }
        let (pill, radius) = self.pill();
        if self.only_bars && self.render_bars(gfx, pill, cfg) {
            return;
        }
        gfx.set_art(self.visible_media(cfg).and_then(|m| m.art.as_deref()));
        let scene = Scene {
            pill,
            radius,
            mode: self.mode,
            content: self.content,
            time: if theme::reduced_motion() { 0.0 } else { self.started.elapsed().as_secs_f32() },
            media: self.visible_media(cfg).cloned(),
            toast: self.toast.as_ref().map(|t| (t.icon, t.app.clone(), t.text.clone())),
            clock: self.clock.clone(),
            event: self.event.clone(),
            level: self.level.as_ref().map(|l| (l.kind, l.level, l.shown)),
            toast_detail: self.toast.as_ref().and_then(|t| t.detail.clone()),
            sensors: self.sensors(cfg),
            pieces: if self.mode == Mode::Idle { self.idle_pieces(cfg) } else { Vec::new() },
            open: (self.mode == Mode::Open).then(|| self.open_view_cached()),
            bars: cfg.music_bars.then_some(self.bar_level),
            shelf: self.shelf.iter().map(|p| shelf_item(p)).collect(),
            drop_hover: self.drop_hover,
            lyric: self.lyric_line.clone(),
        };
        // The pill is a small part of the window: only what it takes up and what it
        // took up before is drawn and handed over.
        let area = pixels(pill, self.scale, self.surface.width, self.surface.height);
        let shown = match self.painted.take() {
            Some((before, alpha)) if alpha == self.alpha && self.window_visible => {
                let dirty = union(before, area);
                gfx.frame_region(&self.surface, dirty, |p| draw(p, &scene))
                    .and_then(|()| self.surface.present_dirty(self.hwnd, self.pos, self.alpha, dirty))
            }
            _ => gfx.frame(&self.surface, |p| draw(p, &scene)).and_then(|()| self.surface.present(self.hwnd, self.pos, self.alpha)),
        };
        if let Err(err) = shown {
            tracing::warn!("couldn't draw the island: {err:#}");
            return;
        }
        self.painted = Some((area, self.alpha));
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.window_visible = true;
        }
    }

    /// With music only the bars change, 20 times per second: nothing else is drawn or
    /// handed over. `false` if the whole pill has to be drawn.
    fn render_bars(&mut self, gfx: &Gfx, pill: Rect, cfg: &IslandConfig) -> bool {
        let area = pixels(pill, self.scale, self.surface.width, self.surface.height);
        if !self.window_visible || self.content < 1.0 || self.painted != Some((area, self.alpha)) {
            return false;
        }
        let Some(art) = self.visible_media(cfg).map(|m| m.art.is_some()) else { return false };
        if art != gfx.has_art() {
            return false;
        }
        let Some((x, cy)) = bars_spot(&pill, self.mode, art) else { return false };
        let level = cfg.music_bars.then_some(self.bar_level);
        let k = self.scale;
        let bars = bar_rects(x, cy, true, self.started.elapsed().as_secs_f32(), level).map(|r| [r.left * k, r.top * k, r.right * k, r.bottom * k]);
        let spot = pixels(rect(x, cy - 7.0, x + 13.0, cy + 7.0), k, self.surface.width, self.surface.height);
        self.surface.paint_bars(spot, FILL, &bars, PLAYING);
        match self.surface.present_dirty(self.hwnd, self.pos, self.alpha, spot) {
            Ok(()) => true,
            Err(err) => {
                tracing::debug!("couldn't update the bars: {err:#}");
                false
            }
        }
    }

    /// The "keep awake" countdown is in view.
    pub fn counting_down(&self) -> bool {
        (self.awake_until.is_some() || self.timer.is_some()) && self.mode == Mode::Idle
    }

    pub fn is_visible(&self) -> bool {
        self.window_visible
    }

    /// Updates the clock; returns `true` if it has to be redrawn.
    pub fn update_clock(&mut self) -> bool {
        let clock = local_clock();
        if clock == self.clock {
            return false;
        }
        self.clock = clock;
        self.mode == Mode::Clock || (self.mode == Mode::Idle && (self.rest.clock || self.rest.date))
    }

    pub fn on_media(&mut self) {
        let fresh = self.shared_media.lock().unwrap().clone();
        match &fresh {
            Some(m) if m.playing => self.paused_since = None,
            Some(_) => {
                if self.paused_since.is_none() {
                    self.paused_since = Some(Instant::now());
                }
            }
            None => self.paused_since = None,
        }
        self.media = fresh;
        self.lyrics.track(self.media.as_ref(), self.lyrics_on, self.lyrics_online);
        self.dirty = true;
    }

    /// The line of the lyrics playing now (if there are lyrics for this track).
    fn current_lyric(&self) -> Option<String> {
        if !self.lyrics_on {
            return None;
        }
        let lyrics = self.lyrics.ready()?;
        let ms = media::TIMELINE.lock().unwrap().as_ref()?.now_ms();
        // A little early: the line appears when it starts being sung, not after.
        Some(lyrics.line_at(ms + 250).unwrap_or("").to_string())
    }

    fn track_leave(&self) {
        let mut tme = TRACKMOUSEEVENT {
            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: self.hwnd,
            dwHoverTime: 0,
        };
        unsafe {
            let _ = TrackMouseEvent(&mut tme);
        }
    }

    pub fn on_mouse_move(&mut self) {
        if self.hover_since.is_none() {
            self.hover_since = Some(Instant::now());
            self.track_leave();
        } else if self.leave_at.take().is_some() {
            self.track_leave();
        }
    }

    /// Is the mouse still where it pressed last time? It holds for a while, not
    /// forever.
    fn resting_on_click(&self) -> bool {
        let Some((at, when)) = self.clicked else { return false };
        let mut pt = POINT::default();
        let near = |a: i32, b: i32| (a - b).abs() as f32 <= 4.0 * self.scale;
        when.elapsed() < CLICK_HOLD && unsafe { GetCursorPos(&mut pt) }.is_ok() && near(pt.x, at.x) && near(pt.y, at.y)
    }

    pub fn on_mouse_leave(&mut self) {
        if self.hover_since.is_some() {
            self.leave_at = Some(Instant::now());
        }
    }

    pub(crate) fn on_click(&mut self, px: f32, py: f32) -> Option<IslandAction> {
        let press = self.press.take();
        if let Some((_, _, PressTarget::Clear)) = press {
            self.shelf.clear();
            self.dirty = true;
            return None;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        let (pill, _) = self.pill();
        if self.mode == Mode::Open {
            if self.content < 0.5 {
                return None;
            }
            let view = self.open_view_cached();
            return self.on_open_hit(crate::island_open::hit(&pill, &view, x, y)?, &view);
        }
        if self.mode == Mode::Expanded && self.content >= 0.5 {
            for (cx, cy, r, cmd) in media_buttons(&pill) {
                if (x - cx).powi(2) + (y - cy).powi(2) <= (r + 4.0).powi(2) {
                    self.send_media(cmd);
                    return None;
                }
            }
        }
        if self.mode == Mode::Toast && self.toast.as_ref().is_some_and(|t| t.reminder) {
            let text = self.toast.take()?.text;
            self.next_reminder();
            self.dirty = true;
            return (x >= pill.right - SNOOZE_W).then_some(IslandAction::Snooze(text));
        }
        if self.mode == Mode::Toast {
            let code = self.toast.as_mut().and_then(|t| t.code.take())?;
            self.toast = None;
            self.dirty = true;
            return Some(IslandAction::CopyCode(code));
        }
        // A click anywhere else opens it fully.
        if self.pages.is_empty() || matches!(self.mode, Mode::Hidden | Mode::Toast | Mode::Level | Mode::Drop) {
            return None;
        }
        self.page = if matches!(self.mode, Mode::Shelf | Mode::ShelfOpen) && self.pages.contains(&kyse_core::IslandPage::Files) {
            kyse_core::IslandPage::Files
        } else {
            self.default_page()
        };
        self.open = true;
        self.dirty = true;
        None
    }

    /// The view of the open island with last time's configuration.
    fn open_view_cached(&self) -> crate::island_open::OpenView {
        self.open_view(&IslandConfig { show_media: self.show_media, ..Default::default() })
    }

    fn send_media(&mut self, cmd: MediaCmd) {
        let _ = self.media_tx.send(cmd);
        if let (MediaCmd::PlayPause, Some(m)) = (cmd, self.media.as_mut()) {
            m.playing = !m.playing; // immediate response; the thread will confirm
        }
        self.dirty = true;
    }

    fn on_open_hit(&mut self, hit: crate::island_open::Hit, view: &crate::island_open::OpenView) -> Option<IslandAction> {
        use crate::island_open::Hit;
        self.dirty = true;
        let mut at = POINT::default();
        self.clicked = unsafe { GetCursorPos(&mut at) }.is_ok().then(|| (at, Instant::now()));
        match hit {
            Hit::Tab(page) => self.page = page,
            Hit::Media(cmd) => self.send_media(cmd),
            Hit::Seek(frac) => {
                let duration = view.music.as_ref().map_or(0, |m| m.duration);
                let ms = (duration as f32 * frac) as u64;
                let _ = self.media_tx.send(MediaCmd::Seek(ms));
                // Let the bar jump now; the media thread will confirm it.
                if let Some(t) = media::TIMELINE.lock().unwrap().as_mut() {
                    t.position_ms = ms;
                    t.at = Instant::now();
                }
            }
            Hit::Volume(v) => {
                if let Some(audio) = &self.audio {
                    audio.set(v);
                }
                if let Some((l, _)) = audio::CURRENT.lock().unwrap().as_mut() {
                    l.volume = v;
                }
            }
            Hit::Mute => {
                if let Some(audio) = &self.audio {
                    audio.toggle_mute();
                }
            }
            Hit::Output => return Some(IslandAction::Output),
            Hit::StartTimer(m) => return Some(IslandAction::StartTimer(m)),
            Hit::StopTimer => return Some(IslandAction::StopTimer),
            Hit::ShelfRow(_) => {}
            Hit::ClearShelf => self.shelf.clear(),
            Hit::ShareShelf => return Some(IslandAction::ShareShelf(self.shelf.clone())),
            Hit::Clip(id) => return Some(IslandAction::Clip(id)),
            Hit::WatchPick => {
                self.open = false;
                return Some(IslandAction::WatchPick);
            }
            Hit::WatchStop => return Some(IslandAction::WatchStop),
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Drawing

struct Scene {
    pill: Rect,
    radius: f32,
    mode: Mode,
    content: f32,
    time: f32,
    media: Option<MediaInfo>,
    toast: Option<(char, AppIcon, String)>,
    clock: (String, String),
    event: Option<String>,
    level: Option<(LevelKind, Level, f32)>,
    toast_detail: Option<(char, String)>,
    /// (microphone, camera) in use.
    sensors: (bool, bool),
    /// What is shown at rest.
    pieces: Vec<Piece>,
    open: Option<crate::island_open::OpenView>,
    /// Sound level for the bars, if they follow the music.
    bars: Option<f32>,
    /// (is a folder, name) of each file in the shelf.
    shelf: Vec<(bool, String)>,
    drop_hover: bool,
    /// Line of the lyrics playing (open island).
    lyric: Option<String>,
}

/// The volume or the brightness: icon and margins, the bar and its number next
/// to it.
const LEVEL_SIDES: f32 = 76.0;
const LEVEL_TRACK: f32 = 136.0;

fn level_value_width(muted: bool, measure: impl Fn(Font, &str) -> f32) -> f32 {
    measure(Font::Body, if muted { t!("Muted") } else { "100" })
}

/// A value of the pill at rest: icon or label, and its value.
#[derive(Debug, Clone, PartialEq, Default)]
struct Piece {
    icon: Option<(char, crate::gfx::Color)>,
    label: &'static str,
    text: String,
    dim: bool,
    /// Room it keeps even if the text is shorter, so the rest doesn't move with
    /// each measurement.
    room: &'static str,
}

impl Piece {
    fn text(text: String) -> Self {
        Self { text, ..Default::default() }
    }

    fn icon(icon: char, tint: crate::gfx::Color, text: String) -> Self {
        Self { icon: Some((icon, tint)), text, ..Default::default() }
    }

    fn width(&self, measure: &impl Fn(Font, &str) -> f32) -> f32 {
        let one = |text: &str| if text.is_empty() { 0.0 } else { measure(Font::Caption, text) };
        let text = one(&self.text).max(one(self.room));
        let label = if self.label.is_empty() { 0.0 } else { measure(Font::Caption, self.label) + 4.0 };
        let icon = match (&self.icon, self.text.is_empty()) {
            (None, _) => 0.0,
            (Some(_), true) => 16.0,
            (Some(_), false) => 21.0,
        };
        icon + label + text
    }
}

/// How many values fit whole (the last ones are left out) and what they take
/// up.
fn fitting(pieces: &[Piece], measure: impl Fn(Font, &str) -> f32) -> (usize, f32) {
    let mut total = 0.0;
    for (i, piece) in pieces.iter().enumerate() {
        let next = total + piece.width(&measure) + if i > 0 { PIECE_GAP } else { 0.0 };
        if i > 0 && next > MAX_W - IDLE_PAD * 2.0 {
            return (i, total);
        }
        total = next;
    }
    (pieces.len(), total)
}

/// "3 files" or the name of the only file.
fn shelf_label(paths: &[PathBuf]) -> String {
    match paths {
        [one] => shelf_item(one).1,
        many => tf!("{} files", many.len()),
    }
}

/// The display where the mouse is (HMONITOR and its rectangle).
fn pointer_monitor() -> Option<(isize, windows::Win32::Foundation::RECT)> {
    use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromPoint, MONITORINFO};
    unsafe {
        let mut pt = POINT::default();
        GetCursorPos(&mut pt).ok()?;
        let handle = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        GetMonitorInfoW(handle, &mut info).ok().ok()?;
        Some((handle.0 as isize, info.rcMonitor))
    }
}

fn shelf_item(path: &Path) -> (bool, String) {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string());
    (path.is_dir(), name)
}

/// The shelf's "empty" button: center and radius.
fn clear_button(pill: &Rect, mode: Mode) -> (f32, f32, f32) {
    if mode == Mode::ShelfOpen {
        (pill.right - 24.0, pill.top + SHELF_HEADER / 2.0, 12.0)
    } else {
        (pill.right - 18.0, (pill.top + pill.bottom) / 2.0, 10.0)
    }
}

/// Centers and radii of the previous / play / next buttons.
fn media_buttons(pill: &Rect) -> [(f32, f32, f32, MediaCmd); 3] {
    // In the top strip: the lyrics may go below.
    let cy = pill.top + EXPANDED.1 / 2.0;
    let next = pill.right - 38.0;
    let play = next - 46.0;
    let prev = play - 46.0;
    [(prev, cy, 16.0, MediaCmd::Previous), (play, cy, 20.0, MediaCmd::PlayPause), (next, cy, 16.0, MediaCmd::Next)]
}

/// Pill background shared with the settings button. Radius of the corners for
/// an island of height `h` with this roundness (%). At 100 % it is a pill (up
/// to 26 DIPs in the tall views).
pub fn corner_radius(h: f32, pct: u32) -> f32 {
    let full = (h / 2.0).min(26.0);
    (full * pct.min(100) as f32 / 100.0).max(3.0)
}

/// The pixels of the window `r` touches, with a margin for antialiasing.
fn pixels(r: Rect, scale: f32, width: i32, height: i32) -> RECT {
    RECT {
        left: ((r.left * scale).floor() as i32 - 2).clamp(0, width),
        top: ((r.top * scale).floor() as i32 - 2).clamp(0, height),
        right: ((r.right * scale).ceil() as i32 + 2).clamp(0, width),
        bottom: ((r.bottom * scale).ceil() as i32 + 2).clamp(0, height),
    }
}

fn union(a: RECT, b: RECT) -> RECT {
    RECT { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

pub fn pill_background(p: &Painter, r: Rect, radius: f32, fill: Color, border: Color) {
    p.fill_round_rect(r, radius, fill, 1.0);
    let inner = rect(r.left + 0.5, r.top + 0.5, r.right - 0.5, r.bottom - 0.5);
    p.stroke_round_rect(inner, (radius - 0.5).max(0.0), border, 1.0, 1.0);
}

fn draw(p: &Painter, s: &Scene) {
    let r = s.pill;
    pill_background(p, r, s.radius, FILL, BORDER);
    if s.content <= 0.01 {
        return;
    }
    let o = 1.0 - (1.0 - s.content).powi(3);
    let cy = (r.top + r.bottom) / 2.0;
    p.push_clip(r);
    match s.mode {
        Mode::Open => {
            if let Some(v) = &s.open {
                crate::island_open::draw(p, &r, v, o);
            }
        }
        Mode::Compact => {
            if let Some(m) = &s.media {
                let art = rect(r.left + 7.0, cy - 11.0, r.left + 29.0, cy + 11.0);
                if p.art(art, 6.0, o) {
                    p.text(&m.title, Font::Body, rect(r.left + 38.0, r.top, r.right - 34.0, r.bottom), Align::Left, TEXT, o);
                    eq_bars(p, r.right - 28.0, cy, m.playing, s.time, o, s.bars);
                } else {
                    eq_bars(p, r.left + 16.0, cy, m.playing, s.time, o, s.bars);
                    p.text(&m.title, Font::Body, rect(r.left + 38.0, r.top, r.right - 16.0, r.bottom), Align::Left, TEXT, o);
                }
            }
        }
        Mode::Expanded => {
            let cy = r.top + EXPANDED.1 / 2.0;
            if let (Some(line), true) = (&s.lyric, r.bottom - r.top > EXPANDED.1 + 8.0) {
                let band = rect(r.left + 22.0, r.top + EXPANDED.1 - 6.0, r.right - 22.0, r.bottom - 10.0);
                let (text, color) = if line.trim().is_empty() { ("\u{266A}", TEXT_SECONDARY) } else { (line.as_str(), TEXT) };
                p.text(text, Font::Body, band, Align::Center, color, o);
            }
            if let Some(m) = &s.media {
                let buttons = media_buttons(&r);
                let text_right = buttons[0].0 - buttons[0].2 - 14.0;
                let art = rect(r.left + 16.0, cy - 30.0, r.left + 76.0, cy + 30.0);
                let left = if p.art(art, 12.0, o) { r.left + 90.0 } else { r.left + 22.0 };
                eq_bars(p, left, r.top + 22.0, m.playing, s.time, o, s.bars);
                p.text(&m.app, Font::Tiny, rect(left + 20.0, r.top + 14.0, text_right, r.top + 30.0), Align::Left, TEXT_SECONDARY, o);
                p.text(&m.title, Font::Title, rect(left, r.top + 32.0, text_right, r.top + 55.0), Align::Left, TEXT, o);
                let sub = m.artist.as_str();
                p.text(sub, Font::Caption, rect(left, r.top + 55.0, text_right, r.top + 75.0), Align::Left, TEXT_SECONDARY, o);
                for (cx, by, radius, cmd) in buttons {
                    let icon = match cmd {
                        MediaCmd::Previous => glyph::PREVIOUS,
                        MediaCmd::Next => glyph::NEXT,
                        _ if m.playing => glyph::PAUSE,
                        _ => glyph::PLAY,
                    };
                    let area = rect(cx - radius, by - radius, cx + radius, by + radius);
                    if matches!(cmd, MediaCmd::PlayPause) {
                        p.fill_circle(cx, by, radius, TEXT, o);
                        p.text(&icon.to_string(), Font::Icon, area, Align::Center, ON_LIGHT, o);
                    } else {
                        p.fill_circle(cx, by, radius, CONTROL, o);
                        p.text(&icon.to_string(), Font::Icon, area, Align::Center, TEXT, o);
                    }
                }
            }
        }
        Mode::Clock => {
            let (time, date) = &s.clock;
            let top = if s.event.is_some() { rect(r.left, r.top, r.right, r.top + 52.0) } else { r };
            p.text(time, Font::Clock, rect(top.left + 24.0, top.top, top.right - 24.0, top.bottom), Align::Left, TEXT, o);
            p.text(date, Font::Caption, rect(top.left + 24.0, top.top, top.right - 24.0, top.bottom), Align::Right, TEXT_SECONDARY, o);
            if let Some(event) = &s.event {
                let row = rect(r.left + 24.0, r.top + 46.0, r.right - 24.0, r.bottom - 10.0);
                p.text(&glyph::CALENDAR.to_string(), Font::IconSmall, rect(row.left, row.top, row.left + 18.0, row.bottom), Align::Center, TEXT_SECONDARY, o);
                p.text(event, Font::Caption, rect(row.left + 26.0, row.top, row.right, row.bottom), Align::Left, TEXT, o);
            }
        }
        Mode::Toast => {
            if let Some((icon, app, text)) = &s.toast {
                let cx = r.left + 21.0;
                let place = rect(cx - 12.0, cy - 12.0, cx + 12.0, cy + 12.0);
                if !app_icons::draw(p, app, place, o) {
                    p.fill_circle(cx, cy, 12.0, theme::island::toast_tint(*icon), o);
                    p.text(&icon.to_string(), Font::IconSmall, place, Align::Center, ON_LIGHT, o);
                }
                let mut right = r.right - 16.0;
                if let Some((icon, detail)) = &s.toast_detail {
                    let w = p.measure(Font::Body, detail);
                    p.text(detail, Font::Body, rect(right - w, r.top, right, r.bottom), Align::Right, TEXT_SECONDARY, o);
                    let gx = right - w - 26.0;
                    p.text(&icon.to_string(), Font::IconSmall, rect(gx, r.top, gx + 20.0, r.bottom), Align::Center, TEXT_SECONDARY, o);
                    right = gx - 8.0;
                }
                p.text(text, Font::Body, rect(r.left + 42.0, r.top, right, r.bottom), Align::Left, TEXT, o);
            }
        }
        Mode::Drop => {
            let cx = r.left + 30.0;
            let ring = if s.drop_hover { TEXT } else { CONTROL };
            p.fill_circle(cx, cy, 16.0, ring, o);
            let fg = if s.drop_hover { ON_LIGHT } else { TEXT };
            p.text(&glyph::FOLDER.to_string(), Font::Icon, rect(cx - 16.0, cy - 16.0, cx + 16.0, cy + 16.0), Align::Center, fg, o);
            let title = if s.drop_hover { t!("Drop it") } else { t!("Drop here to keep it") };
            let sub = t!("Drag it out later");
            p.text(title, Font::Body, rect(r.left + 56.0, r.top + 9.0, r.right - 16.0, cy + 2.0), Align::Left, TEXT, o);
            p.text(sub, Font::Caption, rect(r.left + 56.0, cy + 1.0, r.right - 16.0, r.bottom - 8.0), Align::Left, TEXT_SECONDARY, o);
            if s.drop_hover {
                p.stroke_round_rect(inflate(r, -1.5), s.radius - 1.5, TEXT, o, 2.0);
            }
        }
        Mode::Shelf => {
            let cx = r.left + 18.0;
            p.fill_circle(cx, cy, 11.0, CONTROL, o);
            p.text(&glyph::FOLDER.to_string(), Font::IconSmall, rect(cx - 11.0, cy - 11.0, cx + 11.0, cy + 11.0), Align::Center, TEXT, o);
            let label = match s.shelf.as_slice() {
                [(_, one)] => one.clone(),
                many => tf!("{} files", many.len()),
            };
            p.text(&label, Font::Body, rect(r.left + 36.0, r.top, r.right - 34.0, r.bottom), Align::Left, TEXT, o);
            close_button(p, clear_button(&r, Mode::Shelf), o);
        }
        Mode::ShelfOpen => {
            let header_cy = r.top + SHELF_HEADER / 2.0;
            let cx = r.left + 24.0;
            p.fill_circle(cx, header_cy, 12.0, CONTROL, o);
            p.text(&glyph::FOLDER.to_string(), Font::IconSmall, rect(cx - 12.0, header_cy - 12.0, cx + 12.0, header_cy + 12.0), Align::Center, TEXT, o);
            let title = if s.shelf.len() == 1 { t!("1 file").to_string() } else { tf!("{} files", s.shelf.len()) };
            p.text(&title, Font::Body, rect(r.left + 44.0, r.top, r.right - 48.0, r.top + SHELF_HEADER), Align::Left, TEXT, o);
            p.text(t!("Drag to take them out"), Font::Caption, rect(r.left + 44.0, r.top, r.right - 48.0, r.top + SHELF_HEADER), Align::Right, TEXT_SECONDARY, o);
            close_button(p, clear_button(&r, Mode::ShelfOpen), o);
            for (i, (dir, name)) in s.shelf.iter().take(SHELF_ROWS).enumerate() {
                let top = r.top + SHELF_HEADER + i as f32 * SHELF_ROW;
                let row = rect(r.left + 12.0, top, r.right - 12.0, top + SHELF_ROW - 2.0);
                p.fill_round_rect(row, 8.0, CONTROL, o * 0.6);
                let icon = if *dir { glyph::FOLDER } else { glyph::DOCUMENT };
                p.text(&icon.to_string(), Font::IconSmall, rect(row.left + 6.0, row.top, row.left + 30.0, row.bottom), Align::Center, TEXT_SECONDARY, o);
                p.text(name, Font::Caption, rect(row.left + 36.0, row.top, row.right - 10.0, row.bottom), Align::Left, TEXT, o);
            }
            if s.shelf.len() > SHELF_ROWS {
                let top = r.top + SHELF_HEADER + SHELF_ROWS as f32 * SHELF_ROW;
                let more = tf!("and {} more", s.shelf.len() - SHELF_ROWS);
                p.text(&more, Font::Caption, rect(r.left + 48.0, top, r.right - 12.0, top + 20.0), Align::Left, TEXT_SECONDARY, o);
            }
        }
        Mode::Idle => {
            let measure = |font, text: &str| p.measure(font, text);
            let (count, width) = fitting(&s.pieces, measure);
            // Centered: while the pill changes width, it doesn't wobble.
            let mut x = (r.left + r.right - width) / 2.0;
            for piece in &s.pieces[..count] {
                let end = x + piece.width(&measure);
                if let Some((icon, tint)) = piece.icon {
                    p.text(&icon.to_string(), Font::IconSmall, rect(x, r.top, x + 16.0, r.bottom), Align::Center, tint, o);
                    x += 21.0;
                }
                if !piece.label.is_empty() {
                    p.text(piece.label, Font::Caption, rect(x, r.top, x + 60.0, r.bottom), Align::Left, TEXT_SECONDARY, o);
                    x += p.measure(Font::Caption, piece.label) + 4.0;
                }
                let color = if piece.dim { TEXT_SECONDARY } else { TEXT };
                p.text(&piece.text, Font::Caption, rect(x, r.top, end + 2.0, r.bottom), Align::Left, color, o);
                x = end + PIECE_GAP;
            }
        }
        Mode::Level => {
            if let Some((kind, level, shown)) = s.level {
                let icon = rect(r.left + 12.0, cy - 12.0, r.left + 40.0, cy + 12.0);
                let glyph = match kind {
                    LevelKind::Volume => audio::glyph(level),
                    LevelKind::Brightness => crate::glyph::BRIGHTNESS,
                };
                p.text(&glyph.to_string(), Font::Icon, icon, Align::Center, TEXT, o);
                let value_w = level_value_width(level.muted, |font, text| p.measure(font, text));
                let track = rect(r.left + 48.0, cy - 2.0, r.right - 28.0 - value_w, cy + 2.0);
                p.fill_round_rect(track, 2.0, CONTROL, o);
                let fill_w = (track.right - track.left) * shown.clamp(0.0, 1.0);
                if fill_w > 0.5 {
                    let fill = rect(track.left, track.top, track.left + fill_w.max(4.0), track.bottom);
                    p.fill_round_rect(fill, 2.0, if level.muted { TEXT_SECONDARY } else { TEXT }, o);
                }
                let value = if level.muted { t!("Muted").to_string() } else { format!("{}", (level.volume * 100.0).round() as u32) };
                p.text(&value, Font::Body, rect(r.right - 18.0 - value_w, r.top, r.right - 16.0, r.bottom), Align::Right, TEXT_SECONDARY, o);
            }
        }
        Mode::Hidden => {}
    }
    // Privacy dot in the other shapes: orange for microphone, green for camera.
    let (mic, cam) = s.sensors;
    if (mic || cam) && !matches!(s.mode, Mode::Idle | Mode::Hidden) {
        let tint = if cam { CAMERA } else { MICROPHONE };
        p.fill_circle(r.right - 9.0, r.top + 9.0, 3.5, tint, o);
    }
    p.pop_clip();
}

fn close_button(p: &Painter, (cx, cy, radius): (f32, f32, f32), o: f32) {
    p.fill_circle(cx, cy, radius, CONTROL, o);
    p.text(&glyph::CLOSE.to_string(), Font::IconSmall, rect(cx - radius, cy - radius, cx + radius, cy + radius), Align::Center, TEXT_SECONDARY, o);
}

/// Three equalizer-like bars; they move while something is playing. With
/// `level`, they follow the real sound; if not, a fixed animation. Height of
/// the three equalizer bars, in DIPs.
fn bar_heights(playing: bool, t: f32, level: Option<f32>) -> [f32; 3] {
    const WEIGHT: [f32; 3] = [0.8, 1.0, 0.7];
    std::array::from_fn(|i| {
        let fi = i as f32;
        let wobble = 0.5 + 0.5 * (t * (6.0 + fi * 1.4) + fi * 1.9).sin();
        let amp = match (playing, level) {
            (false, _) => 0.25,
            (true, Some(level)) => 0.18 + 0.82 * (level * WEIGHT[i] * (0.7 + 0.3 * wobble)).min(1.0),
            (true, None) => 0.3 + 0.7 * wobble,
        };
        14.0 * amp
    })
}

/// Where the bars go: their left edge and their middle.
fn bars_spot(r: &Rect, mode: Mode, art: bool) -> Option<(f32, f32)> {
    match mode {
        Mode::Compact => Some((if art { r.right - 28.0 } else { r.left + 16.0 }, (r.top + r.bottom) / 2.0)),
        Mode::Expanded => Some((r.left + if art { 90.0 } else { 22.0 }, r.top + 22.0)),
        _ => None,
    }
}

fn eq_bars(p: &Painter, x: f32, cy: f32, playing: bool, t: f32, opacity: f32, level: Option<f32>) {
    for bar in bar_rects(x, cy, playing, t, level) {
        p.fill_round_rect(bar, 1.5, PLAYING, opacity);
    }
}

fn bar_rects(x: f32, cy: f32, playing: bool, t: f32, level: Option<f32>) -> [Rect; 3] {
    let heights = bar_heights(playing, t, level);
    std::array::from_fn(|i| {
        let (left, h) = (x + i as f32 * 5.0, heights[i]);
        rect(left, cy - h / 2.0, left + 3.0, cy + h / 2.0)
    })
}

/// Time and date in the user's regional format.
fn local_clock() -> (String, String) {
    unsafe {
        let mut time = [0u16; 64];
        let n = GetTimeFormatEx(PCWSTR::null(), TIME_FORMAT_FLAGS(0), None, w!("HH:mm"), Some(&mut time));
        let mut date = [0u16; 128];
        let m = GetDateFormatEx(
            PCWSTR::null(),
            ENUM_DATE_FORMATS_FLAGS(0),
            None,
            w!("dddd d MMM"),
            Some(&mut date),
            PCWSTR::null(),
        );
        let to_string = |buf: &[u16], len: i32| {
            let len = (len.max(1) - 1) as usize;
            String::from_utf16_lossy(&buf[..len.min(buf.len())])
        };
        (to_string(&time, n), to_string(&date, m))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_button_dropped_on_the_island_pushes_it_aside() {
        // At the start of the taskbar, almost like the "at the start" option.
        assert_eq!(past_button(10.0, Some((17.0, 47.0))), 55.0);
        // Over the end of the hidden island.
        assert_eq!(past_button(10.0, Some((120.0, 150.0))), 158.0);
        // Far away, on the other side or without a button: as always.
        assert_eq!(past_button(10.0, Some((500.0, 530.0))), 10.0);
        assert_eq!(past_button(8.0, Some((-200.0, -170.0))), 8.0);
        assert_eq!(past_button(10.0, None), 10.0);
    }

    fn pieces() -> Vec<Piece> {
        let gauge = |label: &'static str, v: &str| Piece { label, room: "88%", ..Piece::text(v.into()) };
        vec![
            Piece::text("22:47".into()),
            Piece { dim: true, ..Piece::text("Monday 21 Dec".into()) },
            gauge("CPU", "7%"),
            gauge("GPU", "31%"),
            gauge("RAM", "48%"),
            Piece { label: "↓", room: "88 KB/s", ..Piece::text("1.2 MB/s".into()) },
            Piece { label: "↑", room: "88 KB/s", ..Piece::text("0 KB/s".into()) },
            Piece::icon(glyph::HEADPHONES, TEXT_SECONDARY, "80%".into()),
            Piece::icon(glyph::EFFECTS, AWAKE, "81%".into()),
            Piece::text("2.5 M tokens".into()),
        ]
    }

    #[test]
    fn the_open_island_fits_beside_the_button() {
        for room in [0.0, 10.0, 32.0, 48.0, 90.0, 400.0] {
            let (inside, moved) = fit_open(room);
            assert_eq!(inside + moved, room);
            assert!(moved >= 0.0 && inside + crate::island_open::OPEN_W < WIN_W, "{room}: it is cut");
        }
        assert_eq!(fit_open(10.0), (10.0, 0.0));
    }

    #[test]
    fn the_idle_pill_is_as_wide_as_its_text() {
        let measure = |_: Font, text: &str| text.chars().count() as f32 * 6.0;
        assert_eq!(fitting(&[], measure), (0, 0.0));
        assert_eq!(fitting(&pieces()[..1], measure), (1, 30.0));
        // It keeps room for two digits: 6 px per letter, "CPU" + 4 + "88%".
        assert_eq!(fitting(&pieces()[2..3], measure), (1, 18.0 + 4.0 + 18.0));
        // What doesn't fit whole isn't shown cut off.
        let (count, width) = fitting(&pieces(), measure);
        assert!(count < pieces().len() && width <= MAX_W - IDLE_PAD * 2.0, "{count} {width}");
        // A single one is always shown.
        assert_eq!(fitting(&[Piece::text("x".repeat(200))], measure).0, 1);
    }

    /// Drawing only the pill's area gives the same as drawing everything, also when
    /// shrinking, and on displays at 100, 125, 150, 175 and 200 %.
    #[test]
    fn drawing_only_the_pill_leaves_the_same_picture() {
        for dpi in [96.0, 120.0, 144.0, 168.0, 192.0] {
            let k = dpi / 96.0;
            let mut gfx = Gfx::new(dpi).unwrap();
            let (w, h) = ((WIN_W * k) as i32, (120.0 * k) as i32);
            let (whole, parts) = (Surface::new(w, h).unwrap(), Surface::new(w, h).unwrap());
            let pill = |w: f32, h: f32| rect((WIN_W - w) / 2.0, TOP, (WIN_W + w) / 2.0, TOP + h);
            let small = scene(pill(151.3, 28.4), Mode::Idle, pieces()[..2].to_vec());
            gfx.frame(&parts, |p| draw(p, &scene(pill(333.7, 61.2), Mode::Idle, pieces()))).unwrap();
            let dirty = union(pixels(pill(333.7, 61.2), k, w, h), pixels(small.pill, k, w, h));
            gfx.frame_region(&parts, dirty, |p| draw(p, &small)).unwrap();
            gfx.frame(&whole, |p| draw(p, &small)).unwrap();
            let (whole, parts) = (whole.pixels(), parts.pixels());
            let worst = whole.iter().zip(&parts).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
            assert!(worst <= 2, "{dpi} dpi: {worst}");
        }
    }

    /// The bars painted by hand look like the ones Direct2D draws, and nothing
    /// else changes.
    #[test]
    fn the_bars_alone_leave_the_same_picture() {
        for dpi in [96.0, 120.0, 144.0, 192.0] {
            let k = dpi / 96.0;
            let mut gfx = Gfx::new(dpi).unwrap();
            let (w, h) = ((WIN_W * k) as i32, (120.0 * k) as i32);
            for (mode, height, art) in [(Mode::Compact, 34.0, true), (Mode::Compact, 34.0, false), (Mode::Expanded, EXPANDED.1, true)] {
                let pill = rect(60.3, TOP, 420.3, TOP + height);
                let (x, cy) = bars_spot(&pill, mode, art).unwrap();
                let picture = |gfx: &mut Gfx, t: f32| {
                    let s = Surface::new(w, h).unwrap();
                    gfx.frame(&s, |p| {
                        pill_background(p, pill, 14.0, FILL, BORDER);
                        eq_bars(p, x, cy, true, t, 1.0, Some(0.8));
                    })
                    .unwrap();
                    s
                };
                let mut by_hand = picture(&mut gfx, 1.0);
                let bars = bar_rects(x, cy, true, 2.3, Some(0.8)).map(|r| [r.left * k, r.top * k, r.right * k, r.bottom * k]);
                let spot = pixels(rect(x, cy - 7.0, x + 13.0, cy + 7.0), k, w, h);
                by_hand.paint_bars(spot, FILL, &bars, PLAYING);
                let direct2d = picture(&mut gfx, 2.3);
                let (a, b) = (by_hand.pixels(), direct2d.pixels());
                let worst = a.iter().zip(&b).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
                // Only the round ends can differ, in how much of a pixel they cover.
                assert!(worst <= 70, "{dpi} dpi: {worst}");
                let sum = |v: &[u8]| v.iter().map(|v| *v as i64).sum::<i64>();
                assert!((sum(&a) - sum(&b)).abs() < 5000, "{dpi} dpi: {}", sum(&a) - sum(&b));
            }
        }
    }

    /// Pictures of the island at rest in target/photos.
    #[test]
    #[ignore]
    fn photos_of_the_idle_pill() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut gfx = Gfx::new(144.0).unwrap();
        let all = pieces();
        let pick = |ix: &[usize]| ix.iter().map(|&i| all[i].clone()).collect::<Vec<_>>();
        let rows = [pick(&[0]), pick(&[0, 1]), pick(&[2, 3, 4]), pick(&[5, 6]), pick(&[0, 7]), pick(&[8, 9]), pick(&[0, 2, 3, 8]), all.clone()];
        let surface = Surface::new((WIN_W * 1.5) as i32, (rows.len() as f32 * 40.0 * 1.5) as i32).unwrap();
        let widths: Vec<f32> = rows.iter().map(|row| fitting(row, |f, t| gfx.measure(f, t)).1 + IDLE_PAD * 2.0).collect();
        gfx.frame(&surface, |p| {
            for (i, (row, w)) in rows.iter().zip(&widths).enumerate() {
                let top = 6.0 + i as f32 * 40.0;
                draw(p, &scene(rect((WIN_W - w) / 2.0, top, (WIN_W + w) / 2.0, top + 28.0), Mode::Idle, row.clone()));
            }
        })
        .unwrap();
        surface.save(&dir.join("island-rest.bmp"));
    }

    /// Picture of a reminder in target/photos.
    #[test]
    #[ignore]
    fn photos_of_a_reminder() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = Config::default();
        let mut gfx = Gfx::new(144.0).unwrap();
        let surface = Surface::new((WIN_W * 1.5) as i32, 180).unwrap();
        let mut island = Island::new(HWND::default(), &Geometry::current(), &cfg, 0, 0, 0).unwrap();
        island.remind("take the pizza out".into());
        let short = island.target(&cfg.island, false, &gfx);
        island.toast.as_mut().unwrap().text = "a very long text that doesn't fit whole in the island even if it stretches as far as it can".into();
        let long = island.target(&cfg.island, false, &gfx);
        assert!(short.mode == Mode::Toast && long.width <= MAX_W);
        gfx.frame(&surface, |p| {
            for (i, (t, text)) in [(short, "take the pizza out"), (long, island.toast.as_ref().unwrap().text.as_str())].into_iter().enumerate() {
                let top = 6.0 + i as f32 * 56.0;
                let mut s = scene(rect((WIN_W - t.width) / 2.0, top, (WIN_W + t.width) / 2.0, top + t.height), Mode::Toast, Vec::new());
                s.toast = Some((glyph::BELL, AppIcon::default(), text.into()));
                s.toast_detail = Some((glyph::STOPWATCH, "+10 min".into()));
                draw(p, &s);
            }
        })
        .unwrap();
        surface.save(&dir.join("island-reminder.bmp"));
    }

    /// Reminders wait their turn and no other alert swallows them.
    #[test]
    fn reminders_are_not_lost() {
        let mut island = Island::new(HWND::default(), &Geometry::current(), &Config::default(), 0, 0, 0).unwrap();
        let shown = |i: &Island| i.toast.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        island.remind("a".into());
        island.remind("b".into());
        assert_eq!(shown(&island), "a");
        island.notify(glyph::INFO, "another".into());
        assert_eq!(shown(&island), "another");
        island.toast = None;
        island.next_reminder();
        assert_eq!(shown(&island), "a");
        island.toast = None;
        island.next_reminder();
        assert_eq!(shown(&island), "b");
    }

    fn scene(pill: Rect, mode: Mode, pieces: Vec<Piece>) -> Scene {
        Scene {
            pill,
            radius: 14.0,
            mode,
            content: 1.0,
            time: 0.0,
            media: None,
            toast: None,
            clock: Default::default(),
            event: None,
            level: None,
            toast_detail: None,
            sensors: (false, false),
            pieces,
            open: None,
            bars: None,
            shelf: Vec::new(),
            drop_hover: false,
            lyric: None,
        }
    }
}
