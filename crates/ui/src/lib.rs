//! Floating interface of the app: the Dynamic Island, the settings button in
//! the taskbar and the settings panel. The three are layered windows drawn with
//! Direct2D and share a single animation loop.
//!
//! Everything runs on the UI thread (the one with the app's message loop),
//! except reading media, which lives on its own thread.

#[macro_use]
extern crate kyse_core;
#[macro_use]
extern crate kyse_macros;

mod anim;
mod app_icons;
mod appbar;
mod audio;
mod bar_watch;
mod bluetooth;
mod brightness;
mod gfx;
mod glass;
mod island;
mod launcher;
mod launchpad;
mod media;
mod menubar;
mod notices;
mod meter;
mod panel;
mod picker;
mod popup;
mod card;
mod control;
mod privacy;
mod screen;
mod settings;
pub mod setup;
pub mod taskbar;
mod tooltip;
mod typed;
mod uia;
mod shelf;
mod island_open;
mod dock;
mod desktop_widgets;
mod editor;
mod maint;
mod menu_icon;
mod vsync;
pub mod http;
mod lyrics;
mod theme;
mod widgets;
mod window;

use std::cell::RefCell;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use anyhow::Result;
use kyse_core::text::pretty_hotkey;
use kyse_core::Config;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_DOWN, VK_END, VK_HOME, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, KillTimer, LoadCursorW, SetCursor, SetTimer, SetWindowTextW, EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_MINIMIZEEND, EVENT_SYSTEM_MINIMIZESTART, HTCLIENT,
    IDC_HAND, MA_NOACTIVATE, WA_INACTIVE, WINEVENT_OUTOFCONTEXT, WM_ACTIVATE, WM_APP, WM_DISPLAYCHANGE,
    WM_DPICHANGED, WM_ENDSESSION, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONUP, WM_RBUTTONUP, WM_MOUSEWHEEL, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_SETCURSOR, WM_SETTINGCHANGE,
    PostMessageW, RegisterWindowMessageW, WM_POWERBROADCAST, WM_TIMER,
};

use gfx::{Color, Gfx};
use island::Island;
use launcher::Launcher;
use menubar::MenuBar;
use panel::{Action, Key as PanelKey, Panel};
pub use settings::fold;
pub use tooltip::Tooltips;
pub use panel::{rate_label, QuickAction, SystemStats};
use settings::{Key as SettingsKey, Settings};
use theme::Palette;
use screen::Geometry;
pub use screen::{fullscreen_active, maximized_monitors};

/// How having the latest version of Kyse is going.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum UpdateState {
    /// Not checked, or there was no need to say anything.
    #[default]
    Idle,
    Checking,
    UpToDate,
    /// There is a new one, with this number.
    Available(String),
    Installing(String),
    /// Installed: Kyse has to be opened again.
    Ready(String),
    /// It couldn't be checked.
    Offline,
    /// It couldn't be installed.
    Failed(String),
}

/// A custom function, as it is shown.
#[derive(Debug, Clone, PartialEq)]
pub struct FunctionRow {
    pub icon: char,
    pub name: String,
    /// Description and shortcut or, if the file is wrong, what is the matter with
    /// it.
    pub sub: String,
    pub on: bool,
    pub ok: bool,
}

/// What can be done with them; the number is their position in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FunctionAction {
    Create,
    Import,
    Examples,
    OpenFolder,
    Run(usize),
    /// Run it without touching other windows: asks for the text and shows the
    /// result.
    Try(usize),
    Toggle(usize),
    Edit(usize),
    Export(usize),
    Delete(usize),
}

pub use app_icons::{start_apps, AppIcon, IconSource, StartApp};
pub use menu_icon::MenuIcons;
pub use maint::{fmt_bytes, AppRow, DupFile, DupGroup, HealthRow, Leftovers, CleanRow, DiskEntry, DiskView, DriveRow, MaintAction, MaintPage, MaintView, StartupRow, TweakRow, UpdateRow};
pub use media::MediaInfo;
pub use brightness::{list as list_monitors, MonitorInfo, MonitorSet, Which as WhichMonitor};
pub use picker::{PickerItem, PickerKind, Secondary, Thumb};

/// The last thing copied, on the open island.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    pub id: u64,
    pub text: String,
    pub thumb: Option<Thumb>,
}
pub use card::{QrView, SheetGroup, SheetView};
use picker::{Pick, Picker};

/// Segoe Fluent Icons icons.
pub mod glyph {
    /// Any app, when its own isn't found: "AppIconDefault".
    pub const APP: char = '\u{ECAA}';
    pub const USB: char = '\u{E88E}';
    pub const WIFI: char = '\u{E701}';
    pub const SIGNAL: char = '\u{E870}';
    pub const CABLE: char = '\u{E839}';
    pub const NO_NETWORK: char = '\u{F384}';
    pub const PROFILE: char = '\u{E748}';
    pub const WORK: char = '\u{E821}';
    pub const GAME: char = '\u{E7FC}';
    pub const STUDY: char = '\u{E7BE}';
    pub const HOME: char = '\u{E80F}';
    pub const STAR: char = '\u{E734}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const LANGUAGE: char = '\u{F2B7}';
    pub const SUN: char = '\u{E706}';
    pub const MOON: char = '\u{E708}';
    pub const MUTE: char = '\u{E74F}';
    pub const OPEN: char = '\u{E8A7}';
    pub const PASTE: char = '\u{E77F}';
    pub const CHECK: char = '\u{E73E}';
    pub const WARNING: char = '\u{E7BA}';
    pub const INFO: char = '\u{E946}';
    pub const SETTINGS: char = '\u{E713}';
    pub const DISPLAY: char = '\u{E7F4}';
    pub const POWER: char = '\u{E7E8}';
    pub const EYE: char = '\u{E890}';
    pub const MUSIC: char = '\u{EC4F}';
    pub const FULLSCREEN: char = '\u{E740}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const KEYBOARD: char = '\u{E765}';
    pub const MICROPHONE: char = '\u{E720}';
    pub const CAMERA: char = '\u{E714}';
    pub const HEADPHONES: char = '\u{E7F6}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const SAVE: char = '\u{E74E}';
    pub const REFRESH: char = '\u{E72C}';
    pub const DOCUMENT: char = '\u{E8A5}';
    pub const FONT: char = '\u{E8D2}';
    pub const TIMER: char = '\u{E916}';
    pub const THEME: char = '\u{E793}';
    pub const BROOM: char = '\u{EA99}';
    pub const EYEDROPPER: char = '\u{EF3C}';
    pub const TASK_VIEW: char = '\u{E7C4}';
    pub const CHEVRON_RIGHT: char = '\u{E76C}';
    pub const CHEVRON_LEFT: char = '\u{E76B}';
    pub const EDIT: char = '\u{E70F}';
    pub const LIST: char = '\u{E8FD}';
    pub const CLOSE: char = '\u{E711}';
    pub const CHEVRON_DOWN: char = '\u{E70D}';
    pub const CHEVRON_UP: char = '\u{E70E}';
    pub const VOLUME: char = '\u{E767}';
    pub const BRIGHTNESS: char = '\u{E706}';
    pub const MOUSE: char = '\u{E962}';
    pub const BELL: char = '\u{EA8F}';
    pub const SEARCH: char = '\u{E721}';
    pub const APPS: char = '\u{E71D}';
    pub const HISTORY: char = '\u{E81C}';
    pub const DOWNLOAD: char = '\u{E896}';
    pub const UPLOAD: char = '\u{E898}';
    pub const MEMORY: char = '\u{E964}';
    pub const ADD: char = '\u{E710}';
    pub const MINIMIZE: char = '\u{E921}';
    pub const MAXIMIZE: char = '\u{E922}';
    pub const RESTORE: char = '\u{E923}';
    pub const CHROME_CLOSE: char = '\u{E8BB}';
    pub const DEVELOPER: char = '\u{EC7A}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub(crate) const PREVIOUS: char = '\u{E892}';
    pub(crate) const NEXT: char = '\u{E893}';
    pub const STOPWATCH: char = '\u{E916}';
    pub const DELETE: char = '\u{E74D}';
    pub const DESKTOP_ICONS: char = '\u{E8A9}';
    pub const COPY: char = '\u{E8C8}';
    pub const LOCK: char = '\u{E72E}';
    pub const LINK: char = '\u{E71B}';
    pub const MIC_OFF: char = '\u{F781}';
    pub const SPEAKERS: char = '\u{E7F5}';
    pub const BATTERY_LOW: char = '\u{E851}';
    pub const BATTERY_FULL: char = '\u{E83F}';
    pub const BATTERY_CHARGING: char = '\u{EBB5}';
    pub const CALENDAR: char = '\u{E787}';
    pub const QUIET: char = '\u{E708}';
    pub const CPU: char = '\u{E950}';
    pub const SPARKLE: char = '\u{E945}';
    pub const REPAIR: char = '\u{E90F}';
    /// A pill: there is no island glyph.
    pub const ISLAND: char = '\u{EC12}';
    pub const DOCK: char = '\u{E75A}';
    pub const TASKBAR: char = '\u{E90E}';
    pub const SHIELD: char = '\u{EA18}';
    pub const DRIVE: char = '\u{EDA2}';
    pub const MOVE: char = '\u{E7C2}';
    pub const SWITCH_APPS: char = '\u{E8F9}';
    pub const PHONE: char = '\u{E8EA}';
    pub const SHARE: char = '\u{E72D}';
    pub const PUZZLE: char = '\u{EA86}';
    pub const RENAME: char = '\u{E8AC}';
    pub const AUTOMATION: char = '\u{E9F5}';
    pub const HEART: char = '\u{EB51}';
    pub const COPIES: char = '\u{E8C8}';
    pub const UNINSTALL: char = '\u{E74D}';
    pub const MAIL: char = '\u{E715}';
    pub const CALCULATOR: char = '\u{E8EF}';
    pub const TRANSLATE: char = '\u{E774}';
    pub const MONITOR: char = '\u{E7F4}';
    pub const SPEED: char = '\u{EC4A}';
    pub const COLOR: char = '\u{E790}';
    pub const RULER: char = '\u{ED5E}';
    pub const CROP: char = '\u{E7A8}';
    /// "Characters": the accents.
    pub const ACCENT: char = '\u{E8C1}';
    pub const LOCATE: char = '\u{E81D}';
    pub const HIGHLIGHT: char = '\u{E7E6}';
    /// A single window.
    pub const WINDOW: char = '\u{E737}';
    pub const GRID: char = '\u{E80A}';
    pub const TILES: char = '\u{ECA5}';
    pub const LAYOUT: char = '\u{ED35}';
    pub const BACK_IN_PLACE: char = '\u{E777}';
    pub const CORNER: char = '\u{E744}';
    pub const TOP_LEFT: char = '\u{ED70}';
    pub const TOP_RIGHT: char = '\u{ED6F}';
    pub const BOTTOM_LEFT: char = '\u{ED74}';
    pub const BOTTOM_RIGHT: char = '\u{ED73}';
    pub const TODAY: char = '\u{E8BF}';
    pub const CONTRAST: char = '\u{E7A1}';
    pub const IDEA: char = '\u{EA80}';
    /// The text cursor.
    pub const CARET: char = '\u{E933}';
    pub const TEXT_SIZE: char = '\u{E8E9}';
    pub const UPPERCASE: char = '\u{E8E8}';
    pub const LOWERCASE: char = '\u{E8E7}';
    pub const RETURN: char = '\u{E751}';
    pub const POINTER: char = '\u{E8B0}';
    pub const POINTERS: char = '\u{E7C9}';
    pub const TAP: char = '\u{E815}';
    pub const FILTER: char = '\u{E71C}';
    pub const UP_DOWN: char = '\u{EC8F}';
    pub const ARROW_LEFT: char = '\u{E72B}';
    pub const ARROW_RIGHT: char = '\u{E72A}';
    pub const ARROW_UP: char = '\u{E74A}';
    pub const ARROW_DOWN: char = '\u{E74B}';
    /// The shelf.
    pub const BOOKSHELF: char = '\u{E8F1}';
    pub const MOVE_TO_FOLDER: char = '\u{E8DE}';
    pub const FOLDER_OPEN: char = '\u{E838}';
    pub const NEW_FOLDER: char = '\u{E8F4}';
    /// "MoveUp"-like: out of the folder.
    pub const FOLDER_OUT: char = '\u{E8DA}';
    pub const FOLDER_LIST: char = '\u{F12B}';
    /// Three dots.
    pub const MORE: char = '\u{E712}';
    pub const BLUETOOTH: char = '\u{E702}';
    pub const DEVICES: char = '\u{E772}';
    pub const DIAGNOSTIC: char = '\u{E9D9}';
    pub const FILE_LOCK: char = '\u{E8A6}';
    pub const EFFECTS: char = '\u{E794}';
    pub const MESSAGE: char = '\u{E8BD}';
    pub const CHART: char = '\u{E9D2}';
    pub const PUSHPIN: char = '\u{E7B7}';
    pub const PHOTO: char = '\u{E722}';
    pub const IMAGE: char = '\u{E91B}';
    pub const SYNC: char = '\u{E895}';
    pub const SCAN: char = '\u{E799}';
    pub const COFFEE: char = '\u{EC32}';
    pub const DIMMER: char = '\u{EC8A}';
    pub const PANEL_LEFT: char = '\u{E8A0}';
    pub const PANEL_TOP: char = '\u{E90D}';
    pub const PANEL_RIGHT: char = '\u{E89F}';
    pub const KEY_COMBO: char = '\u{EDA7}';
    pub const CARD: char = '\u{E8C7}';
    pub const CLOCK: char = '\u{E823}';
    pub const EQUALIZER: char = '\u{E9E9}';
    pub const PLAYLIST: char = '\u{E90B}';
    pub const NOTES: char = '\u{E8D6}';
    pub const DISC: char = '\u{E958}';
    pub const VIDEO: char = '\u{E786}';
    pub const GLOBE: char = '\u{E774}';
    pub const EYE_OFF: char = '\u{ED1A}';
    pub const CAPS_LOCK: char = '\u{E752}';
    pub const ROBOT: char = '\u{E99A}';
    pub const CLOUD: char = '\u{E753}';
    pub const CONNECT: char = '\u{E703}';
    pub const EQUALS: char = '\u{E76F}';
    pub const LINE: char = '\u{E738}';
    pub const ZOOM_IN: char = '\u{E8A3}';
    pub const DOT: char = '\u{E915}';
    pub const BOUNCE: char = '\u{E8CB}';
    pub const OPEN_FILE: char = '\u{E8E5}';
}

pub fn profile_glyph(icon: kyse_core::ProfileIcon) -> char {
    use kyse_core::ProfileIcon::*;
    match icon {
        Work => glyph::WORK,
        Game => glyph::GAME,
        Study => glyph::STUDY,
        Home => glyph::HOME,
        Moon => glyph::MOON,
        Music => glyph::MUSIC,
        Star => glyph::STAR,
    }
}

/// Buttons in Settings › Profiles; the number is their position in the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileAction {
    New,
    Edit(usize),
    Delete(usize),
    /// Put the three default ones back.
    Samples,
}

/// A window Kyse left always on top.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PinnedWindow {
    /// HWND of the window.
    pub id: isize,
    /// Name of the app ("Notepad").
    pub app: String,
    /// Title of the window.
    pub title: String,
}

/// What the UI asks of the app.
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// The user changed something in the panel; the app has to apply it and save
    /// it.
    ConfigChanged(Config),
    OpenConfigFile,
    OpenLogFile,
    /// Open a web page.
    OpenLink(&'static str),
    OpenDataFolder,
    NewRule,
    AddRuleAction(usize),
    /// Write an abbreviation (`None`) or change the one in that place.
    EditSnippet(Option<usize>),
    /// Draw the zones of a display (identifier and name), or the ones they all
    /// share.
    DrawZones(Option<(String, String)>),
    /// Custom functions (Settings or the launcher).
    Function(FunctionAction),
    /// Apply the profile in that position, or remove the current one.
    SetProfile(Option<usize>),
    Profile(ProfileAction),
    /// Leave only the features of a preset.
    UsePreset(kyse_core::modules::Preset),
    ExportConfig,
    ImportConfig,
    ResetConfig,
    /// Release a pinned window (or all of them, with `None`).
    Unpin(Option<isize>),
    /// A quick action button (panel or Settings).
    Quick(QuickAction),
    /// Settings is waiting for a new shortcut (`true`): the app has to release its
    /// own until `false` arrives, so the keys reach the window.
    PauseHotkeys(bool),
    /// Pause all of Kyse or resume it (without closing it).
    TogglePause,
    /// Use the link in the clipboard as the calendar.
    PasteCalendar,
    /// Choose the app the Copilot key opens.
    PickCopilotApp,
    /// Choose the city of the weather.
    PickCity,
    /// The button for new versions of Kyse.
    SelfUpdate,
    /// Connect (or disconnect) the Claude Code limits.
    ClaudeLimits,
    /// Open island › Watch: choose an area of the screen, or stop.
    WatchPick,
    WatchStop,
    /// Something from the maintenance pages in Settings.
    Maint(MaintAction),
    /// Put the windows back where they were with these displays.
    RestoreWindows,
    /// The same as pressing the shortcut (from the launcher).
    RunShortcut(kyse_core::shortcuts::Shortcut),
    /// A clipboard or process row was chosen.
    Picked(PickerKind, u64),
    /// Enter with what was typed in the launcher (create or apply a pattern).
    PickerCreated(PickerKind, String),
    /// What was typed changed in a `live` launcher: the app sends new rows.
    PickerQuery(PickerKind, String),
    /// "Stop sharing" was pressed on the QR card.
    StopSharing,
    /// Click on an alert with a verification code.
    CopyCode(String),
    /// Click on a reminder's button: bring it back in a while.
    Snooze(String),
    /// "To phone" on the island's shelf.
    ShareFiles(Vec<std::path::PathBuf>),
    /// Pin or delete a clipboard entry.
    PickerSecondary(PickerKind, u64, Secondary),
    /// Every ten minutes with everything closed: time to let go of what is no longer
    /// needed.
    Idle,
    Quit,
}

/// A meeting for the island's Calendar tab.
#[derive(Debug, Clone, PartialEq)]
pub struct EventView {
    pub title: String,
    /// "Today 9:00–9:15", "Now, until 10:45"…
    pub when: String,
    /// It is going on now.
    pub now: bool,
}

/// A session of an AI agent (Claude Code, Codex) from today.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentSession {
    pub tool: String,
    pub project: String,
    /// It wrote less than two minutes ago.
    pub active: bool,
    pub tokens: u64,
}

/// A usage limit of an AI agent.
#[derive(Debug, Clone, PartialEq)]
pub struct AgentLimit {
    /// "Claude Code · 5 h".
    pub label: String,
    /// Percentage used.
    pub used: f32,
    /// When it resets (UTC seconds) and how it is said ("16:30").
    pub resets_at: i64,
    pub resets: String,
}

/// Today's use of the AI agents, read from their local logs.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AgentsView {
    /// How much of each limit is used, if known.
    pub limits: Vec<AgentLimit>,
    pub today_tokens: u64,
    /// What it would cost at API prices (dollars), approximately.
    pub today_cost: f64,
    pub sessions: Vec<AgentSession>,
}

/// An area of the screen being watched.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct WatchView {
    pub active: bool,
    /// What it says now (OCR).
    pub text: String,
    /// "Changed 2 min ago".
    pub changed: Option<String>,
}

/// What the island shows of the running timer.
#[derive(Debug, Clone, PartialEq)]
pub struct TimerView {
    pub ends: Instant,
    /// "Break", "Work"… (pomodoro); `None` in a normal countdown.
    pub phase: Option<String>,
}

const TIMER_FRAME: usize = 1;
const TIMER_SLOW: usize = 2;
const WM_APP_MEDIA: u32 = WM_APP + 1;
const WM_APP_LEVEL: u32 = WM_APP + 2;
const WM_APP_NOTICE: u32 = WM_APP + 3;
const MK_LBUTTON: usize = 0x0001;
/// It lives in `Win32::UI::Controls`; we define it so as not to pull in that
/// feature.
const WM_MOUSELEAVE: u32 = 0x02A3;
const VK_ESCAPE: usize = 0x1B;
const WM_PICKER_CHAR: u32 = 0x0102; // WM_CHAR
/// How long after closing everything the memory is given back, in half seconds.
const TRIM_AFTER: u32 = 30;
/// And then every so often: with everything closed, the clock, the music and the
/// alerts on the island also leave texts and icons behind.
const TRIM_AGAIN: u32 = 1200;
/// After closing the panel with a click outside, ignore an immediate click on
/// the button.
const REOPEN_GUARD: Duration = Duration::from_millis(250);

// ---------------------------------------------------------------------------
// Public API

/// Handle to the interface. Create it and use it on the message loop's thread.
pub struct Ui {
    windows: [HWND; 8],
    hooks: [HWINEVENTHOOK; 2],
    events: Receiver<UiEvent>,
}

impl Ui {
    pub fn new(cfg: &Config) -> Result<Self> {
        let geo = Geometry::current();
        let gfx = Gfx::new(geo.dpi)?;
        let island_hwnd = window::create_layered("Island", false, Some(wndproc))?;
        let launcher_hwnd = window::create_layered("Settings", false, Some(wndproc))?;
        let panel_hwnd = window::create_layered("Panel", true, Some(wndproc))?;
        let picker_hwnd = window::create_layered("Launcher", true, Some(wndproc))?;
        let dock_hwnd = window::create_layered("Dock", false, Some(wndproc))?;
        let dock_trigger_hwnd = window::create_layered("Dock edge", false, Some(wndproc))?;
        let card_hwnd = window::create_layered("Card", false, Some(wndproc))?;
        let menubar_hwnd = window::create_layered("Menu bar", false, Some(wndproc))?;

        let island = Island::new(island_hwnd, &geo, cfg, WM_APP_MEDIA, WM_APP_LEVEL, WM_APP_NOTICE)?;
        let launcher = Launcher::new(launcher_hwnd, &geo, cfg)?;
        let panel = Panel::new(panel_hwnd)?;
        let picker = Picker::new(picker_hwnd)?;
        let card = card::Card::new(card_hwnd)?;
        let dock = dock::Dock::new(dock_hwnd, dock_trigger_hwnd)?;
        let menubar = MenuBar::new(menubar_hwnd)?;
        app_icons::start(island_hwnd);
        popup::set_desk(island_hwnd);
        let (tx, rx) = mpsc::channel();
        theme::refresh_motion();
        theme::set_animations(cfg.appearance.animations);

        let state = State {
            cfg: cfg.clone(),
            palette: Palette::with(&cfg.appearance),
            gfx_dpi: geo.dpi,
            gfx,
            geo,
            fullscreen: screen::fullscreen_active(),
            island,
            launcher,
            panel,
            picker,
            card,
            dock_hidden: false,
            functions: Vec::new(),
            update: UpdateState::default(),
            dock,
            menubar,
            main_screen: None,
            plain_bar: false,
            maximized: false,
            settings: None,
            pinned: Vec::new(),
            hotkey_conflicts: Vec::new(),
            hotkeys_paused: false,
            events: tx,
            frame_interval: None,
            last_frame: Instant::now(),
            slow_ticks: 0,
            closed_for: 0,
            above: Default::default(),
        };
        STATE.with(|cell| *cell.borrow_mut() = Some(state));
        with_state(|s| {
            s.relayout_dock();
            s.check_menu_bar();
            s.check_widgets();
            s.kick();
        });
        // Shelf: the island accepts files dropped on it.
        if let Err(err) = shelf::register(island_hwnd, |event| {
            with_state(|s| {
                s.island.on_drop(event);
                s.kick();
            });
        }) {
            tracing::warn!("no file shelf: {err}");
        }
        // Dock: dropping apps pins them; dropping documents on an app opens them with
        // it.
        if let Err(err) = shelf::register(dock_hwnd, |event| {
            with_state(|s| {
                if let Some(action) = s.dock.on_drop(event) {
                    s.on_dock_action(action);
                }
                s.kick();
            });
        }) {
            tracing::warn!("the Dock doesn't accept dropped files: {err}");
        }

        let hooks = unsafe {
            SetTimer(island_hwnd, TIMER_SLOW, 500, None);
            vsync::start(island_hwnd);
            // The taskbar goes on top when activated: we react at once.
            let watch = |from, to, f| SetWinEventHook(from, to, None, Some(f), 0, 0, WINEVENT_OUTOFCONTEXT);
            [
                watch(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, on_foreground_changed as _),
                watch(EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND, on_minimize as _),
            ]
        };
        with_state(|s| {
            s.name_windows();
            s.kick()
        });
        Ok(Self { windows: [island_hwnd, launcher_hwnd, panel_hwnd, picker_hwnd, dock_hwnd, dock_trigger_hwnd, card_hwnd, menubar_hwnd], hooks, events: rx })
    }

    /// Reflects a new configuration (changed from the tray or reloaded).
    pub fn set_config(&self, cfg: &Config) {
        with_state(|s| s.apply_config(cfg.clone()));
    }

    /// Shows a brief alert on the island (icon from [`glyph`] + text).
    pub fn notify(&self, icon: char, text: impl Into<String>) {
        let text = text.into();
        with_state(|s| {
            s.island.notify(icon, text);
            s.kick();
        });
    }

    /// An alert about an app: with its icon and, if it isn't found, `icon`.
    pub fn notify_app(&self, app: AppIcon, icon: char, text: impl Into<String>) {
        let text = text.into();
        with_state(|s| {
            s.island.notify_app(app, icon, text);
            s.kick();
        });
    }

    /// An alert with a code: a click on it copies it.
    pub fn notify_code(&self, app: AppIcon, icon: char, text: String, code: String) {
        with_state(|s| {
            s.island.notify_code(app, icon, text, code);
            s.kick();
        });
    }

    /// A reminder: it stays until it is closed (or a good while) and offers to put
    /// it off.
    pub fn remind(&self, text: String) {
        with_state(|s| {
            s.island.remind(text);
            s.kick();
        });
    }

    /// (name, level) of the accessories with a battery, for the open island.
    pub fn set_accessories(&self, levels: Vec<(String, u8)>) {
        with_state(|s| {
            desktop_widgets::set_accessories(levels.clone());
            s.island.set_accessories(levels);
            s.kick();
        });
    }

    /// The left button went down (only needed with the Dock's effect for minimizing).
    pub fn pressed(&self, at: windows::Win32::Foundation::POINT) {
        with_state(|s| s.dock.pressed_outside(at));
    }

    /// There is (or there is no longer) a drag with the left button in progress.
    pub fn set_dragging(&self, active: bool) {
        with_state(|s| {
            s.island.set_dragging(active);
            s.kick();
        });
    }

    /// End of the "keep awake" with a duration (for the countdown).
    pub fn set_awake_until(&self, until: Option<Instant>) {
        with_state(|s| {
            s.island.set_awake_until(until);
            s.launcher.set_awake_left(s.island.awake_text());
            s.menubar.set_awake_left(s.island.awake_text());
            s.kick();
        });
    }

    /// Next calendar meeting (or `None`), for the island.
    pub fn set_event(&self, event: Option<String>) {
        with_state(|s| {
            s.island.set_event(event);
            s.kick();
        });
    }

    /// Next meetings, for the island's Calendar tab.
    pub fn set_events(&self, events: Vec<EventView>) {
        with_state(|s| {
            desktop_widgets::set_events(events.clone());
            s.island.set_events(events);
            s.kick();
        });
    }

    /// The weather for its widget.
    pub fn set_weather(&self, weather: Option<kyse_core::weather::Weather>) {
        desktop_widgets::set_weather(weather);
    }

    /// The latest from the clipboard, for the open island.
    pub fn set_clips(&self, clips: Vec<Clip>) {
        with_state(|s| {
            s.island.set_clips(clips);
            s.kick();
        });
    }

    /// Use of the AI agents, for the open island.
    pub fn set_agents(&self, agents: Option<AgentsView>) {
        with_state(|s| {
            s.island.set_agents(agents);
            s.kick();
        });
    }

    /// The custom functions, for Settings and the launcher.
    pub fn set_functions(&self, rows: Vec<FunctionRow>) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_functions(rows.clone());
            }
            s.functions = rows;
            s.kick();
        });
    }

    /// What About says about new versions.
    pub fn set_update(&self, state: UpdateState) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_update(state.clone());
            }
            s.update = state;
            s.kick();
        });
    }

    /// What the maintenance pages in Settings show.
    pub fn set_maint(&self, view: MaintView) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_maint(view);
            }
            s.kick();
        });
    }

    /// The watched area, for the island (open and closed).
    pub fn set_watch(&self, watch: Option<WatchView>) {
        with_state(|s| {
            s.island.set_watch(watch);
            s.kick();
        });
    }

    pub fn panel_open(&self) -> bool {
        with_state(|s| s.panel.open).unwrap_or(false)
    }

    /// Is the open island showing the system? (Then it has to be measured.)
    pub fn island_wants_stats(&self) -> bool {
        with_state(|s| s.island.wants_stats()).unwrap_or(false)
    }

    /// Is the open island showing this tab? (To read its data only then.)
    pub fn island_showing(&self, page: kyse_core::IslandPage) -> bool {
        with_state(|s| s.island.showing(page)).unwrap_or(false)
    }

    /// Countdown to the meeting on the closed island (or `None`).
    pub fn set_event_badge(&self, badge: Option<String>) {
        with_state(|s| {
            s.island.set_badge(badge);
            s.kick();
        });
    }

    /// Leaves files on the island's shelf (e.g. a capture just taken).
    pub fn add_to_shelf(&self, paths: Vec<std::path::PathBuf>) {
        with_state(|s| {
            s.island.on_drop(shelf::DropEvent::Drop(paths));
            s.kick();
        });
    }

    /// Timer running (or `None` when stopping it), for the island.
    pub fn set_timer(&self, timer: Option<TimerView>) {
        with_state(|s| {
            s.island.set_timer(timer);
            s.kick();
        });
    }

    /// System monitor values (every second) for the panel and the island.
    pub fn set_stats(&self, stats: SystemStats) {
        with_state(|s| {
            s.panel.set_stats(stats);
            s.island.set_system(stats);
            desktop_widgets::set_stats(stats);
            s.kick();
        });
    }

    /// Windows pinned on top right now (for the island and Settings).
    pub fn set_pinned(&self, pinned: Vec<PinnedWindow>) {
        with_state(|s| {
            s.island.set_pinned(pinned.len());
            s.panel.set_pinned(pinned.len());
            if let Some(settings) = &mut s.settings {
                settings.set_pinned(pinned.clone());
            }
            s.pinned = pinned;
            s.kick();
        });
    }

    /// Opens or closes the control center: under its icons in the menu bar, or in
    /// the corner by the clock.
    pub fn toggle_control_center(&self) {
        with_state(|s| s.toggle_control_center());
    }

    /// Opens or closes the grid with every app.
    pub fn toggle_all_apps(&self) {
        with_state(|s| launchpad::toggle(&s.cfg.appearance));
    }

    /// Opens or closes the quick panel (from the tray, if the button is off).
    pub fn toggle_panel(&self) {
        with_state(|s| {
            s.toggle_panel();
            s.kick();
        });
    }

    /// Shortcuts the app couldn't register because another app uses them.
    pub fn set_hotkey_conflicts(&self, conflicts: Vec<kyse_core::shortcuts::Shortcut>) {
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.set_conflicts(conflicts.clone());
            }
            s.hotkey_conflicts = conflicts;
            s.kick();
        });
    }

    /// Kyse paused: the island hides and the button shows it.
    pub fn set_paused(&self, paused: bool) {
        panel::PAUSED.store(paused, std::sync::atomic::Ordering::Relaxed);
        with_state(|s| {
            s.island.set_paused(paused);
            s.launcher.set_paused(paused);
            s.dock.set_paused(paused);
            s.check_menu_bar();
            s.check_widgets();
            s.panel.mark_dirty();
            let dark = s.palette.dark;
            if let Some(settings) = &mut s.settings {
                window::set_app_icon(settings.hwnd, dark);
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// Opens the command launcher (or closes it if it was already open).
    pub fn toggle_commands(&self) {
        with_state(|s| {
            if s.picker.kind() == Some(PickerKind::Commands) {
                s.picker.close();
            } else {
                let rows = s.command_rows();
                s.show_picker(PickerKind::Commands, rows);
            }
            s.kick();
        });
    }

    /// Opens the launcher with a list from the app (or closes it if it was already
    /// showing that one).
    pub fn toggle_picker(&self, kind: PickerKind, items: Vec<PickerItem>) {
        with_state(|s| {
            if s.picker.kind() == Some(kind) {
                s.picker.close();
            } else {
                s.show_picker(kind, item_rows(items));
            }
            s.kick();
        });
    }

    /// New list for the open launcher (after pinning or deleting).
    pub fn update_picker(&self, kind: PickerKind, items: Vec<PickerItem>) {
        with_state(|s| {
            if s.picker.kind() == Some(kind) {
                s.picker.replace_rows(item_rows(items));
                s.kick();
            }
        });
    }

    /// The apps, the files and the sum that match what was typed in the launcher,
    /// along with the usual. `false` if it is already closed.
    pub fn set_found(&self, items: Vec<PickerItem>) -> bool {
        with_state(|s| {
            let open = s.picker.kind() == Some(PickerKind::Commands);
            if open {
                let mut rows = s.command_rows();
                rows.extend(item_rows(items));
                s.picker.replace_rows(rows);
                s.kick();
            }
            open
        })
        .unwrap_or(false)
    }

    /// Raises or lowers the brightness of all the external monitors (in points).
    pub fn step_brightness(&self, delta: i32) {
        with_state(|s| s.island.step_brightness(delta));
    }

    pub fn set_monitor(&self, which: WhichMonitor, set: MonitorSet) {
        with_state(|s| s.island.set_monitor(which, set));
    }

    /// Claude Code tells Kyse its limits (or no longer does).
    pub fn set_claude_limits(&self, on: bool) {
        panel::CLAUDE_LIMITS.store(on, std::sync::atomic::Ordering::Relaxed);
        with_state(|s| {
            if let Some(settings) = &mut s.settings {
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// Shows the QR code of what is being shared with the phone.
    pub fn show_qr(&self, view: QrView) {
        with_state(|s| {
            if let Err(err) = s.card.show_qr(view, &s.geo) {
                tracing::warn!("couldn't show the QR code: {err:#}");
            }
            s.kick();
        });
    }

    /// Shortcut cheat sheet for the app in front (`None` closes it).
    pub fn show_sheet(&self, view: Option<SheetView>) {
        with_state(|s| {
            match view {
                Some(view) => {
                    if let Err(err) = s.card.show_sheet(view, &s.geo) {
                        tracing::warn!("couldn't show the shortcuts: {err:#}");
                    }
                }
                None if s.card.showing_sheet() => s.card.close(),
                None => return,
            }
            s.kick();
        });
    }

    /// The profile in use now (also if a rule applied it).
    pub fn set_profile(&self, name: Option<String>) {
        panel::set_active_profile(name);
        with_state(|s| {
            s.panel.mark_dirty();
            if let Some(settings) = &mut s.settings {
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// The connected displays (identifier and name), for Settings, and which one is
    /// the main one, where the menu bar goes.
    pub fn set_screens(&self, screens: Vec<(String, String)>, main: Option<String>) {
        panel::set_screens(screens);
        with_state(|s| {
            s.main_screen = main;
            s.refresh_bar_style();
            if let Some(settings) = &mut s.settings {
                settings.mark_dirty();
            }
            s.kick();
        });
    }

    /// A rule asks for the usual taskbar: the menu bar follows it.
    pub fn set_plain_bar(&self, plain: bool) {
        with_state(|s| {
            if s.plain_bar != plain {
                s.plain_bar = plain;
                s.refresh_bar_style();
                s.kick();
            }
        });
    }

    /// Hides the island (or shows it again) without changing the configuration.
    pub fn set_island_hidden(&self, hidden: bool) {
        with_state(|s| {
            s.island.set_hidden(hidden);
            s.kick();
        });
    }

    /// Removes the Dock (or puts it back) without changing the configuration.
    pub fn set_dock_hidden(&self, hidden: bool) {
        with_state(|s| {
            if s.dock_hidden != hidden {
                s.dock_hidden = hidden;
                s.relayout_dock();
                s.kick();
            }
        });
    }

    /// Closes the QR card (sharing was stopped).
    pub fn hide_qr(&self) {
        with_state(|s| {
            if s.card.showing_qr() {
                s.card.close();
                s.kick();
            }
        });
    }

    /// Opens (or brings to the front) the Settings window.
    pub fn open_settings(&self) {
        with_state(|s| s.open_settings());
    }

    /// Settings, on the duplicates page.
    pub fn open_duplicates(&self) {
        with_state(|s| {
            s.open_settings();
            if let Some(settings) = &mut s.settings {
                settings.open_duplicates_page();
            }
            s.kick();
        });
    }

    /// The welcome of the first start, in the Settings window.
    pub fn open_welcome(&self) {
        with_state(|s| s.open_welcome());
    }

    /// Next pending event, if there is one.
    pub fn poll_event(&self) -> Option<UiEvent> {
        self.events.try_recv().ok()
    }
}

impl Drop for Ui {
    fn drop(&mut self) {
        for hook in self.hooks {
            unsafe {
                let _ = UnhookWinEvent(hook);
            }
        }
        // Windows gets its taskbar and its strip of the screen back.
        taskbar::restore();
        appbar::release(self.windows[7]);
        shelf::unregister(self.windows[0]);
        shelf::unregister(self.windows[4]);
        // Dropping the state closes the channel and ends the media thread.
        let settings = with_state(|s| s.settings.as_ref().map(|w| w.hwnd)).flatten();
        STATE.with(|cell| cell.borrow_mut().take());
        if let Some(hwnd) = settings {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
        for hwnd in self.windows {
            unsafe {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

/// The accent color of Kyse's windows, `0xRRGGBB`.
pub fn accent_rgb(cfg: &Config) -> u32 {
    let c = Palette::with(&cfg.appearance).accent;
    [c.r, c.g, c.b].iter().fold(0, |v, x| v << 8 | (x.clamp(0.0, 1.0) * 255.0).round() as u32)
}

/// Whether the Windows taskbar is light.
pub fn light_taskbar() -> bool {
    theme::system_uses_light_theme()
}

/// Whether Kyse's windows are in dark mode (Settings › Appearance or Windows).
pub fn dark_mode(cfg: &Config) -> bool {
    Palette::with(&cfg.appearance).dark
}

/// The icon of a file or an app (path or `shell:AppsFolder\\…`), for the
/// launcher. It reads from the disk: on a separate thread and with COM
/// initialized.
pub fn file_icon(path: &str, side: u32) -> Option<Thumb> {
    use std::hash::{Hash, Hasher};
    let (pixels, side) = dock::icon_pixels(path, side)?;
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hash);
    Some(Thumb { id: hash.finish(), side, pixels: pixels.into() })
}

/// Launcher rows from what the app sends.
fn item_rows(items: Vec<PickerItem>) -> Vec<picker::Row> {
    items
        .into_iter()
        .map(|i| {
            let pick = if i.id == PickerItem::CREATE { Pick::Create } else { Pick::Item(i.id) };
            let mut row = picker::Row::new(i.icon, i.title, i.sub, pick, i.pinned);
            row.thumb = i.thumb;
            row.app = i.app;
            (row.rank, row.loose) = (i.rank, i.loose);
            row
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Shared state

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// Runs `f` with the state if it is available. If it is already borrowed (a
/// message sent synchronously while we use it), it does nothing.
fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|cell| cell.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(f)))
}

struct State {
    cfg: Config,
    /// Panel colors according to the Windows theme.
    palette: Palette,
    gfx: Gfx,
    gfx_dpi: f32,
    geo: Geometry,
    fullscreen: bool,
    island: Island,
    launcher: Launcher,
    panel: Panel,
    picker: Picker,
    card: card::Card,
    /// An automation removes the Dock for now (without touching the configuration).
    dock_hidden: bool,
    functions: Vec<FunctionRow>,
    update: UpdateState,
    dock: dock::Dock,
    /// Settings window; created the first time it is opened.
    settings: Option<Settings>,
    pinned: Vec<PinnedWindow>,
    /// Shortcuts the app couldn't register, and whether we asked it to release its
    /// own.
    hotkey_conflicts: Vec<kyse_core::shortcuts::Shortcut>,
    hotkeys_paused: bool,
    events: Sender<UiEvent>,
    frame_interval: Option<u32>,
    last_frame: Instant,
    slow_ticks: u32,
    /// Half seconds with Settings, the panel, the launcher and the island closed.
    closed_for: u32,
    /// What stayed on top of the menu bar, the Dock, the button and the island in
    /// spite of raising them.
    above: [Vec<isize>; 4],
    menubar: MenuBar,
    /// The identifier of the main display, for the look the taskbar has there.
    main_screen: Option<String>,
    /// A rule asks for the usual taskbar.
    plain_bar: bool,
    /// There is a maximized window on the main display (only if it matters).
    maximized: bool,
}

/// What was freed goes back to Windows instead of being kept for later.
fn give_back_memory() {
    use windows::Win32::System::Memory::{HeapOptimizeResources, HeapSetInformation};
    // HEAP_OPTIMIZE_RESOURCES_INFORMATION: version 1, no flags.
    let what = [1u32, 0];
    // Without a heap, all of them.
    let done = unsafe { HeapSetInformation(None, HeapOptimizeResources, Some((&raw const what).cast()), std::mem::size_of_val(&what)) };
    if let Err(err) = done {
        tracing::debug!("couldn't give memory back: {err}");
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Island,
    Launcher,
    Panel,
    Picker,
    Card,
    Dock,
    DockTrigger,
    MenuBar,
}

impl State {
    fn target(&self, hwnd: HWND) -> Option<Target> {
        if hwnd == self.island.hwnd {
            Some(Target::Island)
        } else if hwnd == self.launcher.hwnd {
            Some(Target::Launcher)
        } else if hwnd == self.panel.hwnd {
            Some(Target::Panel)
        } else if hwnd == self.card.hwnd {
            Some(Target::Card)
        } else if hwnd == self.picker.hwnd {
            Some(Target::Picker)
        } else if hwnd == self.dock.hwnd {
            Some(Target::Dock)
        } else if hwnd == self.dock.trigger_hwnd {
            Some(Target::DockTrigger)
        } else if hwnd == self.menubar.hwnd {
            Some(Target::MenuBar)
        } else {
            None
        }
    }

    /// One animation frame for the three windows.
    fn frame(&mut self) {
        let now = Instant::now();
        let dt = (now - self.last_frame).as_secs_f32().min(0.05);
        self.last_frame = now;

        let i = self.island.tick(dt, &self.cfg.island, self.fullscreen, &self.gfx);
        // The button is placed after the island if it is in the taskbar.
        let l = self.launcher.tick(dt, self.island.bar_right_edge(), self.fullscreen);
        let p = self.panel.tick(dt, &self.cfg);
        // The countdown in the button's tooltip follows the island's.
        self.launcher.set_awake_left(self.island.awake_text());
        self.menubar.set_awake_left(self.island.awake_text());
        let m = self.menubar.tick(dt, self.fullscreen);
        let w = self.settings.as_mut().and_then(|w| w.tick(dt, &self.cfg));
        let k = self.picker.tick(dt);
        let c = self.card.tick(dt);
        // With the Windows taskbar in view for a while, it makes room for it.
        let d = self.dock.tick(dt, self.fullscreen || taskbar::peeking());

        self.island.render_if_needed(&mut self.gfx, &self.cfg.island);
        self.launcher.render_if_needed(&mut self.gfx, l);
        self.panel.render_if_needed(&mut self.gfx, p, &self.cfg, &self.palette);
        if let Some(settings) = &mut self.settings {
            if let Some(page) = settings.take_opened() {
                let _ = self.events.send(UiEvent::Maint(MaintAction::Opened(page)));
            }
            settings.render_if_needed(&mut self.gfx, w, &self.cfg, &self.palette);
        }
        self.picker.render_if_needed(&mut self.gfx, k, &self.palette);
        self.card.render_if_needed(&mut self.gfx, c, &self.palette);
        self.dock.render_if_needed(&mut self.gfx, d);
        self.menubar.render_if_needed(&mut self.gfx, m);
        if self.menubar.take_shown() {
            screen::raise(self.island.hwnd);
        }

        let next = [i, l, p, w, k, c, d, m].into_iter().flatten().min();
        self.set_frame_timer(next);
    }

    /// Something changed: start the animation if it was still.
    fn kick(&mut self) {
        // While Settings waits for a shortcut, the app releases its own.
        let capturing = self.settings.as_ref().is_some_and(|w| w.capturing());
        if capturing != self.hotkeys_paused {
            self.hotkeys_paused = capturing;
            let _ = self.events.send(UiEvent::PauseHotkeys(capturing));
        }
        if self.frame_interval.is_none() {
            self.last_frame = Instant::now();
        }
        // It already animates at the display's pace: the next refresh draws it.
        // (Drawing here too makes a fine wheel or a touchpad, which send many small
        // steps, pile up frames and stutter.)
        if self.frame_interval.is_some_and(|ms| ms <= 20) {
            return;
        }
        self.frame();
    }

    fn set_frame_timer(&mut self, interval: Option<u32>) {
        if interval == self.frame_interval {
            return;
        }
        // Animations (≤ 20 ms): at the display's pace. Slow things (bars, clocks,
        // waits) stay on the timer, which uses less.
        let smooth = interval.is_some_and(|ms| ms <= 20);
        vsync::set(smooth);
        unsafe {
            match interval {
                Some(ms) if !smooth => {
                    SetTimer(self.island.hwnd, TIMER_FRAME, ms, None);
                }
                _ => {
                    let _ = KillTimer(self.island.hwnd, TIMER_FRAME);
                }
            }
        }
        self.frame_interval = interval;
    }

    fn slow_tick(&mut self) {
        self.slow_ticks = self.slow_ticks.wrapping_add(1);
        self.trim_when_closed();
        let mut changed = self.dock.slow_tick(self.slow_ticks);
        changed |= self.check_fullscreen();
        changed |= self.menubar.look(self.slow_ticks.is_multiple_of(20));
        if self.slow_ticks.is_multiple_of(2) {
            changed |= self.check_maximized();
        }
        if self.slow_ticks.is_multiple_of(4) {
            self.check_menu_bar();
        }
        if self.island.update_clock() || self.island.counting_down() {
            self.island.mark_dirty();
            changed = true;
        }
        // Resolution, scale, or taskbar moved/resized. Windows says so when it happens
        // (WM_SETTINGCHANGE); this is in case it doesn't.
        if self.slow_ticks.is_multiple_of(12) {
            let geo = self.geometry();
            if geo != self.geo {
                self.geo = geo;
                self.relayout();
                changed = true;
            }
        }
        if self.slow_ticks.is_multiple_of(4) {
            changed |= self.launcher.follow_tray();
            changed |= self.island.follow_tray(&self.geo);
        }
        if self.island.pointer_moved_screen() {
            self.relayout();
            changed = true;
        }
        self.raise_bar_windows();
        changed |= self.island.mode_outdated(&self.cfg.island, self.fullscreen, &self.gfx);
        if changed {
            self.kick();
        }
    }

    /// Is there something in full screen now? Says whether it changed.
    fn check_fullscreen(&mut self) -> bool {
        let fullscreen = screen::fullscreen_active();
        if fullscreen == self.fullscreen {
            return false;
        }
        self.fullscreen = fullscreen;
        if fullscreen {
            self.close_panel();
        }
        true
    }

    // -----------------------------------------------------------------------
    // Menu bar

    /// Whether there has to be a menu bar: on, and with Kyse not paused.
    fn wants_menu_bar(&self) -> bool {
        let installed = self.cfg.installed(kyse_core::modules::Module::MenuBar);
        self.cfg.menu_bar.enabled && installed && !panel::paused() && !SESSION_ENDING.load(Ordering::Relaxed)
    }

    /// The widgets of the desktop, if they have to be there.
    fn check_widgets(&self) {
        let installed = self.cfg.installed(kyse_core::modules::Module::Widgets);
        let on = self.cfg.widgets.enabled && installed && !panel::paused() && !SESSION_ENDING.load(Ordering::Relaxed);
        desktop_widgets::apply(on.then_some(&self.cfg.widgets), &self.cfg.appearance);
    }

    /// If the menu bar or the Windows taskbar aren't as they should, asks for it to
    /// be sorted out in a moment, without the state borrowed.
    fn check_menu_bar(&mut self) {
        let wanted = self.wants_menu_bar();
        let right = wanted == self.menubar.bar().is_some()
            && (!wanted || (appbar::claimed() && self.menubar.fits(self.geo.monitor, self.geo.scale())))
            && (wanted && self.cfg.hides_taskbar()) == taskbar::hidden();
        if !right {
            unsafe {
                let _ = PostMessageW(self.menubar.hwnd, menubar::WM_SYNC, WPARAM(0), LPARAM(0));
            }
        }
    }

    /// Explorer answered: the bar goes there (or is gone), and the rest is placed
    /// around it.
    fn menu_bar_placed(&mut self, bar: Option<RECT>, monitor: RECT, scale: f32) {
        let changed = self.menubar.set_place(bar, monitor, scale).unwrap_or_else(|err| {
            tracing::warn!("menu bar: {err:#}");
            false
        });
        self.menubar.mark_dirty();
        self.maximized = false;
        self.check_maximized();
        self.refresh_bar_style();
        let geo = self.geometry();
        if changed || geo != self.geo {
            self.geo = geo;
            self.relayout();
        }
        self.kick();
    }

    /// The displays and the taskbar. With the menu bar on, that is the bar for
    /// everything that is placed next to it.
    fn geometry(&self) -> Geometry {
        let geo = Geometry::current();
        match self.menubar.bar() {
            Some(bar) => Geometry { bar, edge: screen::BarEdge::Top, ..geo },
            None => geo,
        }
    }

    /// The configuration as it is laid out: with the menu bar, the island goes in the
    /// middle of it and the taskbar button isn't needed.
    fn laid_out(&self) -> std::borrow::Cow<'_, Config> {
        use std::borrow::Cow;
        let on = self.menubar.bar().is_some();
        if !on && !self.cfg.menu_bar.enabled {
            return Cow::Borrowed(&self.cfg);
        }
        let mut cfg = self.cfg.clone();
        cfg.menu_bar.enabled = on;
        if on {
            cfg.island.position = kyse_core::IslandPosition::TopCenter;
            cfg.taskbar.launcher = false;
        }
        Cow::Owned(cfg)
    }

    /// Says whether the look has to change because of a maximized window.
    fn check_maximized(&mut self) -> bool {
        let matters = self.menubar.bar().is_some() && self.cfg.bar.enabled && self.cfg.bar.normal_when_maximized;
        let maximized = matters && screen::maximized_on_main();
        if maximized == self.maximized {
            return false;
        }
        self.maximized = maximized;
        self.refresh_bar_style();
        true
    }

    /// The look of the menu bar, and of the Dock with it.
    fn refresh_bar_style(&mut self) {
        use kyse_core::menu_bar::{follows_taskbar, paint, Around, Paint};
        if self.menubar.bar().is_none() {
            self.dock.set_look(None);
            return;
        }
        let around = Around {
            dark: !theme::system_uses_light_theme(),
            accent: accent_rgb(&self.cfg),
            wallpaper: self.menubar.wallpaper(),
            maximized: self.maximized,
            plain: self.plain_bar,
        };
        let mut look = paint(&self.cfg, self.cfg.bar.face(self.main_screen.as_deref()), &around);
        let contrast = theme::high_contrast();
        if contrast {
            // Only the colors of the theme, and opaque.
            let Color { r, g, b, .. } = self.palette.surface;
            let color = [r, g, b].iter().fold(0, |v, c| v << 8 | (c * 255.0).round() as u32);
            look = Paint { color, opacity: 1.0, blur: false, light_text: self.palette.dark, line: true };
        }
        self.dock.set_look((!contrast && follows_taskbar(&self.cfg, &around)).then(|| menubar::dock_look(&look)));
        self.menubar.set_style(menubar::Style {
            paint: look,
            title: self.cfg.menu_bar.title,
            island: self.cfg.island.enabled,
            awake: self.cfg.keep_awake.enabled,
        });
    }

    /// A while after closing Settings, the panel, the launcher or the island, gives
    /// back the memory they needed; and again every so often.
    fn trim_when_closed(&mut self) {
        let open = self.panel.open || self.picker.open || self.island.open || self.settings.as_ref().is_some_and(|s| s.visible);
        if open {
            self.closed_for = 0;
            return;
        }
        self.closed_for = self.closed_for.wrapping_add(1);
        let again = self.closed_for.is_multiple_of(TRIM_AGAIN);
        if self.closed_for == TRIM_AFTER || again {
            self.gfx.forget_texts();
            app_icons::forget();
            give_back_memory();
        }
        if again {
            let _ = self.events.send(UiEvent::Idle);
        }
    }

    fn relayout(&mut self) {
        if self.geo.dpi != self.gfx_dpi {
            if let Err(err) = self.gfx.reset(self.geo.dpi) {
                tracing::warn!("couldn't recreate the render target: {err:#}");
            }
            self.gfx_dpi = self.geo.dpi;
        }
        self.relayout_bar_windows();
        self.check_menu_bar();
        self.close_panel();
    }

    /// The island, the button and the Dock, in their place.
    fn relayout_bar_windows(&mut self) {
        let cfg = self.laid_out().into_owned();
        if let Err(err) = self.island.relayout(&self.geo, &cfg) {
            tracing::warn!("island relayout: {err:#}");
        }
        if let Err(err) = self.launcher.relayout(&self.geo, &cfg) {
            tracing::warn!("button relayout: {err:#}");
        }
        self.relayout_dock();
    }

    /// Works out the colors again (Windows or Settings › Appearance); says whether
    /// they changed.
    fn refresh_palette(&mut self) -> bool {
        let palette = Palette::with(&self.cfg.appearance);
        if palette == self.palette {
            return false;
        }
        self.palette = palette;
        if let Some(settings) = &mut self.settings {
            window::set_dark_title_bar(settings.hwnd, palette.dark);
            window::set_app_icon(settings.hwnd, palette.dark);
            settings.mark_dirty();
        }
        self.panel.mark_dirty();
        self.picker.mark_dirty();
        self.card.mark_dirty();
        self.island.mark_dirty();
        self.dock.set_dark(palette.dark);
        true
    }

    /// The title is what a screen reader reads: it goes in the chosen language.
    fn name_windows(&self) {
        for (hwnd, title) in [(self.launcher.hwnd, t!("Quick panel")), (self.panel.hwnd, t!("Quick panel")), (self.picker.hwnd, t!("Quick search"))] {
            let _ = unsafe { SetWindowTextW(hwnd, &windows::core::HSTRING::from(format!("{} {title}", kyse_core::APP_NAME))) };
        }
        if let Some(settings) = &self.settings {
            use kyse_core::APP_NAME;
            let title = tf!("{APP_NAME} Settings");
            let _ = unsafe { SetWindowTextW(settings.hwnd, &windows::core::HSTRING::from(title)) };
        }
    }

    fn apply_config(&mut self, cfg: Config) {
        let translated = cfg.language != self.cfg.language;
        kyse_core::i18n::set_language(cfg.language);
        if translated {
            self.gfx.refresh_language();
        }
        self.cfg = cfg;
        self.name_windows();
        theme::set_animations(self.cfg.appearance.animations);
        self.refresh_palette();
        self.relayout_bar_windows();
        self.check_maximized();
        self.refresh_bar_style();
        self.check_menu_bar();
        self.check_widgets();
        self.menubar.mark_dirty();
        self.island.mark_dirty();
        self.panel.mark_dirty();
        if let Some(settings) = &mut self.settings {
            settings.mark_dirty();
        }
        self.kick();
    }

    fn open_settings(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{
            IsIconic, SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOP, SWP_NOZORDER, SW_RESTORE, SW_SHOW,
        };
        self.close_panel();
        if self.settings.is_none() {
            let created = window::create_settings(Some(settings_wndproc), self.palette.dark)
                .and_then(|hwnd| Settings::new(hwnd, &self.cfg));
            match created {
                Ok(mut settings) => {
                    settings.set_pinned(self.pinned.clone());
                    settings.set_functions(self.functions.clone());
                    settings.set_update(self.update.clone());
                    settings.set_conflicts(self.hotkey_conflicts.clone());
                    let (pos, (w, h)) = settings::initial_rect(self.geo.monitor, self.geo.scale() * theme::text_scale());
                    unsafe {
                        let _ = SetWindowPos(settings.hwnd, HWND_TOP, pos.x, pos.y, w, h, SWP_NOZORDER);
                    }
                    self.settings = Some(settings);
                }
                Err(err) => {
                    tracing::warn!("couldn't open Settings: {err:#}");
                    return;
                }
            }
        }
        let Some(settings) = &mut self.settings else { return };
        let hwnd = settings.hwnd;
        if !settings.visible {
            settings.reopen();
        }
        settings.visible = true;
        settings.mark_dirty();
        unsafe {
            let _ = ShowWindow(hwnd, if IsIconic(hwnd).as_bool() { SW_RESTORE } else { SW_SHOW });
            let _ = SetForegroundWindow(hwnd);
        }
        // The WM_SIZE messages above arrive with the state borrowed and are lost.
        self.refit_settings();
        self.kick();
    }

    /// Finished or closed: it doesn't come up by itself again.
    fn end_welcome(&mut self) {
        if let Some(settings) = &mut self.settings {
            settings.end_welcome();
        }
        if !self.cfg.welcomed {
            let mut cfg = self.cfg.clone();
            cfg.welcomed = true;
            self.emit_config(cfg);
        }
    }

    fn open_welcome(&mut self) {
        self.open_settings();
        if let Some(settings) = &mut self.settings {
            settings.start_welcome();
        }
    }

    /// Lays out Settings again with the size of its client area (and the current
    /// Windows text size).
    fn refit_settings(&mut self) {
        let scale = self.geo.scale();
        let Some(settings) = &mut self.settings else { return };
        let mut client = windows::Win32::Foundation::RECT::default();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(settings.hwnd, &mut client);
        }
        settings.resize(client.right - client.left, client.bottom - client.top, scale);
    }

    /// The windows inside the taskbar have to stay above it. Places the Dock again
    /// and, the first time, gives it the taskbar's apps.
    fn relayout_dock(&mut self) {
        let hidden;
        let cfg = if self.dock_hidden {
            hidden = Config { dock: kyse_core::DockConfig { enabled: false, ..self.cfg.dock.clone() }, ..self.cfg.clone() };
            &hidden
        } else {
            &self.cfg
        };
        if let Err(err) = self.dock.relayout(&self.geo, cfg, self.palette.dark) {
            tracing::warn!("relayout Dock: {err:#}");
        }
        if let Some(items) = self.dock.take_seed() {
            let mut cfg = self.cfg.clone();
            cfg.dock.items = items;
            cfg.dock.seeded = true;
            self.emit_config(cfg);
        }
    }

    fn on_dock_action(&mut self, action: dock::DockAction) {
        match action {
            dock::DockAction::SetItems(items) => {
                let mut cfg = self.cfg.clone();
                cfg.dock.items = items;
                cfg.dock.seeded = true;
                self.emit_config(cfg);
            }
            dock::DockAction::EmptyBin => {
                let _ = self.events.send(UiEvent::Quick(QuickAction::EmptyBin));
            }
            dock::DockAction::OpenSettings => {
                self.open_settings();
                if let Some(settings) = &mut self.settings {
                    settings.open_dock_page();
                }
            }
        }
    }

    fn raise_bar_windows(&mut self) {
        let bar = self.menubar.is_visible();
        let windows = [
            (self.menubar.hwnd, bar),
            // While the Windows taskbar is in view, nothing covers it.
            (self.dock.hwnd, self.dock.is_visible() && !taskbar::peeking()),
            (self.launcher.hwnd, self.launcher.is_visible()),
            (self.island.hwnd, (self.island.in_bar() || bar) && self.island.is_visible()),
        ];
        let mut bar_moved = false;
        for (i, ((hwnd, wanted), above)) in windows.into_iter().zip(&mut self.above).enumerate() {
            if wanted {
                bar_moved |= screen::keep_on_top(hwnd, above) && i == 0;
            }
        }
        if bar_moved {
            // Its glass goes right below.
            self.menubar.raised();
        }
        // The island goes in the bar: always above it.
        if bar && self.island.is_visible() && screen::is_below(self.island.hwnd, self.menubar.hwnd) {
            screen::raise(self.island.hwnd);
        }
    }

    fn has_control_center(&self) -> bool {
        self.cfg.control_center.enabled && self.cfg.installed(kyse_core::modules::Module::ControlCenter)
    }

    fn toggle_control_center(&mut self) {
        let work = self.geo.work;
        let under = [menubar::Item::Volume, menubar::Item::Network].into_iter().find_map(|i| self.menubar.below(i));
        // Without the menu bar, where Windows puts its own.
        let at = under.unwrap_or(POINT { x: work.right, y: if self.geo.edge == screen::BarEdge::Top { work.top } else { work.bottom } });
        control::toggle(at, &self.cfg, self.island.media_link());
    }

    fn close_panel(&mut self) {
        self.panel.close();
        self.menubar.set_open(None);
        self.launcher.open = false;
        self.launcher.mark_dirty();
    }

    fn toggle_panel(&mut self) {
        if self.panel.open {
            self.close_panel();
            return;
        }
        if self.panel.closed_at.is_some_and(|t| t.elapsed() < REOPEN_GUARD) {
            return; // the click that closed it from outside was on this button
        }
        // Without the taskbar button, the panel appears next to the pointer (the tray
        // icon).
        let anchor = if let Some(at) = self.menubar.below(menubar::Item::Panel) {
            at.x
        } else if self.cfg.taskbar.launcher {
            self.launcher.start_px()
        } else {
            let mut p = windows::Win32::Foundation::POINT::default();
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut p);
            }
            let at = if self.geo.edge.vertical() { p.y } else { p.x };
            at - (200.0 * self.geo.scale()) as i32
        };
        match self.panel.show(anchor, &self.geo, &self.cfg) {
            Ok(()) => {
                self.menubar.set_open(Some(menubar::Item::Panel));
                self.launcher.open = true;
                self.launcher.mark_dirty();
            }
            Err(err) => tracing::warn!("couldn't open the panel: {err:#}"),
        }
    }

    fn on_panel_action(&mut self, action: Action) {
        match action {
            Action::Toggle(field) => {
                let mut cfg = self.cfg.clone();
                let value = !field.get(&cfg);
                field.set(&mut cfg, value);
                self.emit_config(cfg);
            }
            Action::Position(position) => {
                if self.cfg.island.position != position {
                    let mut cfg = self.cfg.clone();
                    cfg.island.position = position;
                    self.emit_config(cfg);
                }
            }
            Action::Slide(slider, value, commit) => {
                if commit {
                    let mut cfg = self.cfg.clone();
                    slider.set(&mut cfg, value);
                    self.emit_config(cfg);
                } else {
                    slider.set(&mut self.cfg, value);
                    match slider {
                        panel::Slider::IslandRoundness => self.island.set_roundness(value),
                        // The Dock changes size live (it is placed again).
                        panel::Slider::DockSize | panel::Slider::DockMagnification | panel::Slider::DockOpacity => self.relayout_dock(),
                        // The taskbar belongs to Windows: it changes on release.
                        panel::Slider::BarOpacity => {}
                    }
                    if let Some(settings) = &mut self.settings {
                        settings.mark_dirty();
                    }
                }
            }
            Action::Arrange(edit) => {
                let mut cfg = self.cfg.clone();
                editor::apply(&mut cfg, edit);
                if cfg != self.cfg {
                    self.emit_config(cfg);
                }
            }
            Action::Welcome => self.open_welcome(),
            Action::WelcomeStep(forward) => {
                let done = self.settings.as_mut().is_some_and(|s| s.welcome_step(forward));
                if done {
                    self.end_welcome();
                }
            }
            Action::BarSame => {
                if let Some((id, _)) = panel::bar_screen(&self.cfg) {
                    let mut cfg = self.cfg.clone();
                    cfg.bar.screens.retain(|s| !s.screen.eq_ignore_ascii_case(&id));
                    self.emit_config(cfg);
                }
            }
            Action::ZonesSame => {
                if let Some((id, _)) = panel::zone_screen(&self.cfg) {
                    let mut cfg = self.cfg.clone();
                    cfg.zones.screens.retain(|s| !s.screen.eq_ignore_ascii_case(&id));
                    self.emit_config(cfg);
                }
            }
            // Only what is being adjusted changes.
            Action::Choose(choice @ (panel::Choice::BarScreen | panel::Choice::ZoneScreen), i) => {
                choice.choose(&mut self.cfg.clone(), i);
                if let Some(settings) = &mut self.settings {
                    settings.mark_dirty();
                }
                self.kick();
            }
            // A rule may have chosen the current one: the app decides.
            Action::Step(panel::Choice::Profile, forward) => {
                let n = self.cfg.profiles.list.len() + 1;
                let i = panel::Choice::Profile.selected(&self.cfg);
                let i = if forward { (i + 1) % n } else { (i + n - 1) % n };
                let _ = self.events.send(UiEvent::SetProfile(i.checked_sub(1)));
            }
            Action::Choose(panel::Choice::Profile, i) => {
                let _ = self.events.send(UiEvent::SetProfile(i.checked_sub(1)));
            }
            Action::SetProfile(index) => {
                let _ = self.events.send(UiEvent::SetProfile(index));
            }
            Action::Profile(action) => {
                let _ = self.events.send(UiEvent::Profile(action));
            }
            Action::UsePreset(preset) => {
                let _ = self.events.send(UiEvent::UsePreset(preset));
            }
            Action::Step(choice, forward) => {
                let mut cfg = self.cfg.clone();
                choice.step(&mut cfg, forward);
                self.emit_config(cfg);
            }
            Action::Choose(choice, index) => {
                let mut cfg = self.cfg.clone();
                choice.choose(&mut cfg, index);
                if cfg != self.cfg {
                    self.emit_config(cfg);
                }
            }
            // The panel opens its own menu; it doesn't get here.
            Action::Open(_) | Action::Tab(_) => {}
            // `kick` tells the app about the pause when it sees that Settings is waiting
            // for keys.
            Action::Capture(_) => {}
            Action::SetHotkey(shortcut, mods, vk) => {
                let Some(key) = kyse_core::shortcuts::key_name(vk) else { return };
                let mut cfg = self.cfg.clone();
                shortcut.set(&mut cfg, kyse_core::shortcuts::combo_from_mods(mods, &key));
                self.emit_config(cfg);
            }
            Action::Install(module, install) => {
                let mut cfg = self.cfg.clone();
                cfg.set_installed(module, install);
                self.emit_config(cfg);
            }
            Action::ResetHotkey(shortcut) => {
                let mut cfg = self.cfg.clone();
                shortcut.set(&mut cfg, shortcut.default_combo());
                self.emit_config(cfg);
            }
            Action::OpenSettings => self.open_settings(),
            Action::EditConfig => {
                self.close_panel();
                let _ = self.events.send(UiEvent::OpenConfigFile);
            }
            Action::OpenLog => {
                let _ = self.events.send(UiEvent::OpenLogFile);
            }
            Action::OpenInspiration => {
                let _ = self.events.send(UiEvent::OpenLink("https://github.com/vorssaint/vorssaint-utils"));
            }
            Action::ExportConfig => {
                let _ = self.events.send(UiEvent::ExportConfig);
            }
            Action::ImportConfig => {
                let _ = self.events.send(UiEvent::ImportConfig);
            }
            Action::ResetConfig => {
                let _ = self.events.send(UiEvent::ResetConfig);
            }
            Action::OpenDataFolder => {
                let _ = self.events.send(UiEvent::OpenDataFolder);
            }
            Action::Unpin(id) => {
                let _ = self.events.send(UiEvent::Unpin(id));
            }
            Action::Quick(action) => {
                self.close_panel();
                let _ = self.events.send(UiEvent::Quick(action));
            }
            Action::Quit => {
                let _ = self.events.send(UiEvent::Quit);
            }
            Action::TogglePause => {
                self.close_panel();
                let _ = self.events.send(UiEvent::TogglePause);
            }
            Action::SelfUpdate => {
                let _ = self.events.send(UiEvent::SelfUpdate);
            }
            Action::PickCity => {
                let _ = self.events.send(UiEvent::PickCity);
            }
            Action::PickCopilotApp => {
                let _ = self.events.send(UiEvent::PickCopilotApp);
            }
            Action::PasteCalendar => {
                let _ = self.events.send(UiEvent::PasteCalendar);
            }
            Action::ClaudeLimits => {
                let _ = self.events.send(UiEvent::ClaudeLimits);
            }
            Action::RestoreWindows => {
                let _ = self.events.send(UiEvent::RestoreWindows);
            }
            Action::RunShortcut(shortcut) => {
                let _ = self.events.send(UiEvent::RunShortcut(shortcut));
            }
            Action::NewRule => {
                let _ = self.events.send(UiEvent::NewRule);
            }
            Action::AddRuleAction(index) => {
                let _ = self.events.send(UiEvent::AddRuleAction(index));
            }
            Action::Function(action) => {
                let _ = self.events.send(UiEvent::Function(action));
            }
            Action::DrawZones => {
                let _ = self.events.send(UiEvent::DrawZones(panel::zone_screen(&self.cfg)));
            }
            Action::EditSnippet(index) => {
                let _ = self.events.send(UiEvent::EditSnippet(index));
            }
            Action::DeleteSnippet(index) => {
                let mut cfg = self.cfg.clone();
                if index < cfg.input.snippets.len() {
                    cfg.input.snippets.remove(index);
                    self.emit_config(cfg);
                }
            }
            Action::DeleteRule(index) => {
                let mut cfg = self.cfg.clone();
                if index < cfg.automations.rules.len() {
                    cfg.automations.rules.remove(index);
                    self.emit_config(cfg);
                }
            }
            Action::ToggleRule(index) => {
                let mut cfg = self.cfg.clone();
                if let Some(rule) = cfg.automations.rules.get_mut(index) {
                    rule.enabled = !rule.enabled;
                    self.emit_config(cfg);
                }
            }
            Action::Maint(action) => {
                let _ = self.events.send(UiEvent::Maint(action));
            }
            Action::DockReseed => {
                let mut cfg = self.cfg.clone();
                cfg.dock.items = dock::taskbar_items();
                cfg.dock.seeded = true;
                self.emit_config(cfg);
            }
        }
    }

    /// Applies the change in the UI at once and tells the app. In a `live`
    /// launcher, the app works out the rows again with what was typed.
    fn picker_query_changed(&self) {
        if let Some(kind) = self.picker.kind().filter(|k| k.listens()) {
            let _ = self.events.send(UiEvent::PickerQuery(kind, self.picker.query().to_string()));
        }
    }

    fn show_picker(&mut self, kind: PickerKind, rows: Vec<picker::Row>) {
        self.close_panel();
        if let Err(err) = self.picker.show(kind, rows, &self.geo) {
            tracing::warn!("couldn't open the launcher: {err:#}");
        }
    }

    /// What can be done from the launcher: tools, actions, switches and Settings.
    /// Only what is installed.
    fn command_rows(&self) -> Vec<picker::Row> {
        use kyse_core::shortcuts::Shortcut;
        use picker::Row;
        let cfg = &self.cfg;
        let mut rows = Vec::new();
        for shortcut in Shortcut::ALL {
            let tool = matches!(
                shortcut,
                Shortcut::ColorPicker
                    | Shortcut::ScreenRuler
                    | Shortcut::CopyText
                    | Shortcut::CropLock
                    | Shortcut::ClipboardHistory
                    | Shortcut::Processes
                    | Shortcut::Reminders
                    | Shortcut::ConvertImages
                    | Shortcut::TidyDownloads
                    | Shortcut::EjectUsb
                    | Shortcut::AppTime
                    | Shortcut::Notes
                    | Shortcut::SwitchOutput
                    | Shortcut::MuteMic
                    | Shortcut::Highlighter
                    | Shortcut::ControlCenter
                    | Shortcut::AllApps
            );
            if tool && cfg.installed(shortcut.module()) && shortcut.active(cfg) {
                rows.push(Row::new(settings::shortcut_glyph(shortcut), shortcut.label(), pretty_hotkey(shortcut.get(cfg)), Pick::Shortcut(shortcut), false));
            }
        }
        for (i, f) in self.functions.iter().enumerate().filter(|(_, f)| f.on && f.ok && cfg.functions.enabled) {
            rows.push(Row::new(f.icon, f.name.clone(), f.sub.clone(), Pick::Function(i), false));
        }
        if cfg.installed(kyse_core::modules::Module::Profiles) {
            let active = panel::Choice::Profile.selected(cfg);
            for (i, p) in cfg.profiles.list.iter().enumerate() {
                let (sub, pick) = if active == i + 1 { (t!("On now: choose to turn it off"), None) } else { (t!("Use this profile"), Some(i)) };
                rows.push(Row::new(profile_glyph(p.icon), tf!("{} profile", p.name), sub, Pick::Profile(pick), false));
            }
        }
        for q in [QuickAction::Theme, QuickAction::DesktopIcons, QuickAction::EmptyBin, QuickAction::Cleaning] {
            let module = if q == QuickAction::Cleaning { kyse_core::modules::Module::Cleaning } else { kyse_core::modules::Module::QuickActions };
            if cfg.installed(module) {
                rows.push(Row::new(q.icon(), q.description(), t!("Quick action"), Pick::Quick(q), false));
            }
        }
        picker::add_toggles(&mut rows, cfg);
        rows.push(Row::new(glyph::SETTINGS, t!("Open Settings"), t!("All the options"), Pick::Settings, false));
        if panel::paused() {
            rows.insert(0, Row::new(glyph::PLAY, t!("Resume Kyse"), t!("Everything works again as before"), Pick::Pause, false));
        } else {
            rows.push(Row::new(glyph::PAUSE, t!("Pause Kyse"), t!("Turns everything off without closing the app"), Pick::Pause, false));
        }
        rows
    }

    fn on_picker(&mut self, outcome: picker::Outcome) {
        match outcome {
            picker::Outcome::Chosen(_, Pick::Toggle(field)) => self.on_panel_action(Action::Toggle(field)),
            picker::Outcome::Chosen(_, Pick::Quick(q)) => {
                let _ = self.events.send(UiEvent::Quick(q));
            }
            picker::Outcome::Chosen(_, Pick::Shortcut(shortcut)) => {
                let _ = self.events.send(UiEvent::RunShortcut(shortcut));
            }
            picker::Outcome::Chosen(_, Pick::Settings) => self.open_settings(),
            picker::Outcome::Chosen(_, Pick::Pause) => {
                let _ = self.events.send(UiEvent::TogglePause);
            }
            picker::Outcome::Chosen(_, Pick::Profile(index)) => {
                let _ = self.events.send(UiEvent::SetProfile(index));
            }
            picker::Outcome::Chosen(_, Pick::Function(i)) => {
                let _ = self.events.send(UiEvent::Function(FunctionAction::Run(i)));
            }
            picker::Outcome::Chosen(kind, Pick::Item(id)) => {
                let _ = self.events.send(UiEvent::Picked(kind, id));
            }
            picker::Outcome::Chosen(_, Pick::Create) => {}
            picker::Outcome::Created(kind, text) => {
                let _ = self.events.send(UiEvent::PickerCreated(kind, text));
            }
            picker::Outcome::Secondary(kind, id, action) => {
                let _ = self.events.send(UiEvent::PickerSecondary(kind, id, action));
            }
        }
    }

    fn on_island_action(&mut self, action: island::IslandAction) {
        use island::IslandAction;
        match action {
            IslandAction::Output => {
                let _ = self.events.send(UiEvent::RunShortcut(kyse_core::shortcuts::Shortcut::SwitchOutput));
            }
            IslandAction::StartTimer(minutes) => {
                let mut cfg = self.cfg.clone();
                cfg.timer.minutes = minutes;
                cfg.timer.running = true;
                self.emit_config(cfg);
            }
            IslandAction::StopTimer => {
                let mut cfg = self.cfg.clone();
                cfg.timer.running = false;
                self.emit_config(cfg);
            }
            IslandAction::Clip(id) => {
                let _ = self.events.send(UiEvent::Picked(PickerKind::Clipboard, id));
            }
            IslandAction::WatchPick => {
                let _ = self.events.send(UiEvent::WatchPick);
            }
            IslandAction::WatchStop => {
                let _ = self.events.send(UiEvent::WatchStop);
            }
            IslandAction::CopyCode(code) => {
                let _ = self.events.send(UiEvent::CopyCode(code));
            }
            IslandAction::Snooze(text) => {
                let _ = self.events.send(UiEvent::Snooze(text));
            }
            IslandAction::ShareShelf(paths) => {
                let _ = self.events.send(UiEvent::ShareFiles(paths));
            }
        }
    }

    fn emit_config(&mut self, cfg: Config) {
        self.apply_config(cfg.clone());
        let _ = self.events.send(UiEvent::ConfigChanged(cfg));
    }
}

// ---------------------------------------------------------------------------
// Win32 messages

fn mouse_pos(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    (x, y)
}

static SESSION_END: std::sync::OnceLock<fn()> = std::sync::OnceLock::new();
static SESSION_ENDING: AtomicBool = AtomicBool::new(false);

/// Explorer started (again): the taskbar is another one.
fn taskbar_created() -> u32 {
    static MSG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(windows::core::w!("TaskbarCreated")) })
}

/// Puts the menu bar and the Windows taskbar as the configuration says. Explorer
/// answers by sending messages to Kyse's windows: the state isn't borrowed
/// meanwhile.
fn sync_menu_bar(hwnd: HWND) {
    let wanted = with_state(|s| {
        let on = s.wants_menu_bar();
        (on, on && s.cfg.hides_taskbar(), s.geo.monitor, s.geo.scale())
    });
    let Some((on, hide, monitor, scale)) = wanted else { return };
    let bar = on.then(|| appbar::claim(hwnd, monitor, (menubar::HEIGHT * scale).round() as i32));
    if !on {
        appbar::release(hwnd);
    }
    if hide {
        taskbar::hide();
    } else {
        taskbar::restore();
    }
    with_state(|s| s.menu_bar_placed(bar, monitor, scale));
}

/// A click on the menu bar. The menus have their own message loop: they open
/// without the state borrowed, so everything keeps animating.
fn menu_bar_click(hwnd: HWND, x: f32, y: f32) {
    use menubar::{Item, System};
    let clicked = with_state(|s| {
        let item = s.menubar.item_at(x, y)?;
        Some((item, s.menubar.below(item)?, s.menubar.front()))
    });
    let Some((item, at, front)) = clicked.flatten() else { return };
    let set_open = |open: Option<Item>| {
        with_state(|s| {
            s.menubar.set_open(open);
            s.kick();
        });
    };
    match item {
        Item::Panel => {
            with_state(|s| {
                s.toggle_panel();
                s.kick();
            });
        }
        Item::Menu => {
            set_open(Some(item));
            let chosen = menubar::system_menu(hwnd, at);
            set_open(None);
            match chosen {
                Some(System::KyseSettings) => {
                    with_state(|s| s.open_settings());
                }
                Some(other) => other.run(),
                None => {}
            }
        }
        Item::App => {
            set_open(Some(item));
            menubar::app_menu(hwnd, at, front);
            set_open(None);
        }
        Item::Taskbar => {
            taskbar::peek();
            with_state(|s| s.kick());
        }
        Item::Network | Item::Volume | Item::Battery if with_state(|s| s.has_control_center()).unwrap_or(false) => {
            with_state(|s| s.toggle_control_center());
        }
        Item::Network | Item::Volume | Item::Battery | Item::Clock => menubar::open_windows_panel(item),
    }
}

/// What to do when Windows shuts down or the session ends: the process ends
/// right there, without going through the usual exit.
pub fn on_session_end(f: fn()) {
    let _ = SESSION_END.set(f);
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_ENDSESSION {
        if wparam.0 != 0 {
            // From here on the taskbar doesn't hide again.
            SESSION_ENDING.store(true, Ordering::Relaxed);
            if let Some(f) = SESSION_END.get() {
                f();
            }
        }
        return LRESULT(0);
    }
    // Someone outside asks Kyse to close (the installer, to replace the files):
    // like "Quit", which leaves Windows as it was.
    if msg == windows::Win32::UI::WindowsAndMessaging::WM_CLOSE {
        with_state(|s| {
            let _ = s.events.send(UiEvent::Quit);
        });
        return LRESULT(0);
    }
    // Explorer restarted: what was reserved and hidden has to be done again.
    if msg == taskbar_created() && msg != 0 {
        if with_state(|s| s.target(hwnd) == Some(Target::MenuBar)).unwrap_or(false) {
            appbar::forget();
            sync_menu_bar(hwnd);
        }
        return LRESULT(0);
    }
    // Windows that open, close or want attention (for the Dock).
    if msg == dock::shell_message() && msg != 0 {
        with_state(|s| {
            s.dock.on_shell(wparam.0, lparam.0);
            s.kick();
        });
        return LRESULT(0);
    }
    let handled: Option<LRESULT> = match msg {
        app_icons::WM_APP_ICONS => {
            app_icons::arrived();
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.mark_dirty();
                }
                s.picker.mark_dirty();
                s.island.mark_dirty();
                s.kick();
            });
            Some(LRESULT(0))
        }
        dock::WM_DOCK_ICONS => {
            with_state(|s| {
                s.dock.mark_dirty();
                s.kick();
            });
            Some(LRESULT(0))
        }
        menubar::WM_SYNC => {
            sync_menu_bar(hwnd);
            Some(LRESULT(0))
        }
        appbar::WM_APPBAR => {
            use windows::Win32::UI::Shell::{ABN_FULLSCREENAPP, ABN_POSCHANGED, ABN_STATECHANGE};
            match wparam.0 as u32 {
                ABN_FULLSCREENAPP => {
                    with_state(|s| {
                        if s.check_fullscreen() {
                            s.kick();
                        }
                    });
                }
                // Another bar moved, or the taskbar changed: check, but not in the
                // middle of whatever caused it.
                ABN_POSCHANGED | ABN_STATECHANGE => {
                    let _ = PostMessageW(hwnd, menubar::WM_SYNC, WPARAM(0), LPARAM(0));
                }
                _ => {}
            }
            Some(LRESULT(0))
        }
        bar_watch::WM_SEEN => {
            with_state(|s| {
                s.menubar.look(false);
                s.refresh_bar_style();
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_POWERBROADCAST => {
            with_state(|s| {
                if s.menubar.look(true) {
                    s.kick();
                }
            });
            None
        }
        WM_RBUTTONUP if with_state(|s| s.target(hwnd) == Some(Target::MenuBar)).unwrap_or(false) => {
            let mut at = windows::Win32::Foundation::POINT::default();
            let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut at);
            if menubar::bar_menu(hwnd, at) {
                with_state(|s| {
                    s.open_settings();
                    if let Some(settings) = &mut s.settings {
                        settings.open_menu_bar_page();
                    }
                    s.kick();
                });
            }
            Some(LRESULT(0))
        }
        WM_RBUTTONUP => {
            let (x, y) = mouse_pos(lparam);
            // The menu has its own message loop: it opens without the state borrowed so
            // everything keeps animating.
            let spec = with_state(|s| (s.target(hwnd) == Some(Target::Dock)).then(|| s.dock.menu_for(x, y)).flatten()).flatten();
            match spec {
                Some(spec) => {
                    with_state(|s| s.dock.menu_open = true);
                    let chosen = dock::show_menu(hwnd, &spec);
                    with_state(|s| {
                        s.dock.menu_open = false;
                        if let Some(action) = chosen.and_then(|c| s.dock.on_menu(&spec, c)) {
                            s.on_dock_action(action);
                        }
                        s.kick();
                    });
                    Some(LRESULT(0))
                }
                None => None,
            }
        }
        WM_MOUSEACTIVATE => with_state(|s| {
            // The island and the button never take the focus from the active window.
            (!matches!(s.target(hwnd), Some(Target::Panel | Target::Picker))).then_some(LRESULT(MA_NOACTIVATE as isize))
        })
        .flatten(),
        WM_TIMER => {
            match wparam.0 {
                TIMER_FRAME => with_state(|s| s.frame()),
                TIMER_SLOW => {
                    taskbar::keep_hidden();
                    with_state(|s| s.slow_tick())
                }
                _ => None,
            };
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse_pos(lparam);
            // Taking files out of the shelf: the drag runs outside the state's borrow so
            // the UI keeps animating while it lasts.
            if wparam.0 & MK_LBUTTON != 0 {
                let paths = with_state(|s| (s.target(hwnd) == Some(Target::Island)).then(|| s.island.on_drag_move(x, y)).flatten()).flatten();
                if let Some(paths) = paths {
                    let dropped = shelf::drag_out(hwnd, &paths);
                    with_state(|s| {
                        if dropped {
                            s.island.remove_files(&paths);
                        }
                        s.kick();
                    });
                    return LRESULT(0);
                }
            }
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => s.island.on_mouse_move(),
                    Some(Target::Launcher) => s.launcher.on_mouse_move(wparam.0 & MK_LBUTTON != 0),
                    Some(Target::Panel) => s.panel.on_mouse_move(x, y, &s.cfg),
                    Some(Target::Picker) => s.picker.on_mouse_move(x, y),
                    Some(Target::Card) => s.card.on_mouse_move(x, y),
                    Some(Target::Dock) => s.dock.on_mouse_move(x, y),
                    Some(Target::MenuBar) => s.menubar.on_mouse_move(x, y),
                    Some(Target::DockTrigger) => {
                        s.dock.on_trigger_move();
                        let mut tme = windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<windows::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT>() as u32,
                            dwFlags: windows::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        let _ = windows::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent(&mut tme);
                    }
                    None => return,
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => s.island.on_mouse_leave(),
                    Some(Target::Launcher) => s.launcher.on_mouse_leave(),
                    Some(Target::Panel) => s.panel.on_mouse_leave(),
                    Some(Target::Picker) => s.picker.on_mouse_move(-1.0, -1.0),
                    Some(Target::Card) => s.card.on_mouse_move(-1.0, -1.0),
                    Some(Target::Dock) => s.dock.on_mouse_leave(),
                    Some(Target::DockTrigger) => s.dock.on_trigger_leave(),
                    Some(Target::MenuBar) => s.menubar.on_mouse_leave(),
                    None => return,
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => s.island.on_press(x, y),
                    Some(Target::Launcher) => s.launcher.on_press(),
                    Some(Target::Dock) => {
                        s.dock.on_press(x, y);
                        s.kick();
                    }
                    _ => {}
                }
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONUP if with_state(|s| s.target(hwnd) == Some(Target::MenuBar)).unwrap_or(false) => {
            let (x, y) = mouse_pos(lparam);
            menu_bar_click(hwnd, x, y);
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Island) => {
                        if let Some(action) = s.island.on_click(x, y) {
                            s.on_island_action(action);
                        }
                    }
                    Some(Target::Launcher) => match s.launcher.on_release() {
                        Some(at) => {
                            let mut cfg = s.cfg.clone();
                            cfg.taskbar.launcher_place = kyse_core::LauncherPlace::Custom;
                            cfg.taskbar.launcher_at = at;
                            s.close_panel();
                            s.emit_config(cfg);
                        }
                        None => s.toggle_panel(),
                    },
                    Some(Target::Dock) => {
                        if let Some(action) = s.dock.on_release(x, y) {
                            s.on_dock_action(action);
                        }
                    }
                    Some(Target::DockTrigger | Target::MenuBar) => {}
                    Some(Target::Panel) => {
                        if let Some(action) = s.panel.on_click(x, y, &s.cfg) {
                            s.on_panel_action(action);
                        }
                    }
                    Some(Target::Picker) => {
                        if let Some(outcome) = s.picker.on_click(x, y) {
                            s.on_picker(outcome);
                        }
                    }
                    Some(Target::Card) => match s.card.on_click(x, y) {
                        Some(card::CardAction::StopSharing) => {
                            let _ = s.events.send(UiEvent::StopSharing);
                        }
                        None => {}
                    },
                    None => return,
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSEWHEEL => with_state(|s| {
            if s.target(hwnd) == Some(Target::Picker) {
                let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                s.picker.on_wheel(delta as f32 / 120.0);
                s.kick();
                return Some(LRESULT(0));
            }
            if s.target(hwnd) == Some(Target::MenuBar) {
                if s.menubar.hovered() == Some(menubar::Item::Volume) {
                    let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
                    s.island.step_volume(delta as f32 / 120.0, &s.cfg.island);
                }
                return Some(LRESULT(0));
            }
            if s.target(hwnd) != Some(Target::Island) {
                return None;
            }
            const MK_CONTROL: usize = 0x0008;
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
            let ctrl = wparam.0 & MK_CONTROL != 0;
            s.island.on_wheel(delta as f32 / 120.0, ctrl, &s.cfg.island);
            Some(LRESULT(0))
        })
        .flatten(),
        WM_MBUTTONUP => with_state(|s| {
            if s.target(hwnd) == Some(Target::Dock) {
                let (x, y) = mouse_pos(lparam);
                s.dock.on_middle(x, y);
                s.kick();
                return Some(LRESULT(0));
            }
            if s.target(hwnd) != Some(Target::Island) {
                return None;
            }
            s.island.on_middle_click(&s.cfg.island);
            Some(LRESULT(0))
        })
        .flatten(),
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => with_state(|s| {
            let hand = match s.target(hwnd) {
                Some(Target::Launcher) => true,
                Some(Target::Panel) => s.panel.hovering(),
                Some(Target::Picker) => s.picker.hovering(),
                Some(Target::Card) => s.card.hovering(),
                _ => false,
            };
            if hand {
                if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                    SetCursor(cursor);
                }
            }
            hand.then_some(LRESULT(1))
        })
        .flatten(),
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            // The panel lost the focus: click outside, Alt+Tab, etc.
            with_state(|s| {
                match s.target(hwnd) {
                    Some(Target::Panel) => s.close_panel(),
                    Some(Target::Picker) => s.picker.close(),
                    _ => return,
                }
                s.kick();
            });
            None
        }
        WM_KEYDOWN if wparam.0 == VK_ESCAPE => {
            with_state(|s| {
                if s.target(hwnd) == Some(Target::Picker) {
                    s.picker.close();
                    s.kick();
                    return;
                }
                // First close the drop-down menu, if there is one.
                if !s.panel.close_menu() {
                    s.close_panel();
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_KEYDOWN if with_state(|s| s.target(hwnd) == Some(Target::Picker)).unwrap_or(false) => with_state(|s| {
            use windows::Win32::UI::Input::KeyboardAndMouse::{VK_BACK, VK_CONTROL, VK_DELETE, VK_NEXT, VK_PRIOR};
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let vk = wparam.0 as u16;
            let mut outcome = None;
            match vk {
                v if v == VK_DOWN.0 || (v == VK_TAB.0 && GetKeyState(VK_SHIFT.0 as i32) >= 0) => s.picker.move_by(1),
                v if v == VK_UP.0 || v == VK_TAB.0 => s.picker.move_by(-1),
                v if v == VK_NEXT.0 => s.picker.move_by(8),
                v if v == VK_PRIOR.0 => s.picker.move_by(-8),
                v if v == VK_HOME.0 && ctrl => s.picker.move_to(false),
                v if v == VK_END.0 && ctrl => s.picker.move_to(true),
                v if v == VK_RETURN.0 => outcome = s.picker.choose(),
                v if v == VK_BACK.0 => {
                    s.picker.on_backspace(ctrl);
                    s.picker_query_changed();
                }
                v if v == VK_DELETE.0 => outcome = s.picker.secondary(Secondary::Delete),
                v if v == u16::from(b'P') && ctrl => outcome = s.picker.secondary(Secondary::Pin),
                _ => return None,
            }
            if let Some(outcome) = outcome {
                s.on_picker(outcome);
            }
            s.kick();
            Some(LRESULT(0))
        })
        .flatten(),
        WM_PICKER_CHAR => with_state(|s| {
            if s.target(hwnd) != Some(Target::Picker) {
                return None;
            }
            // Ctrl+letter arrives as a control character: `on_char` ignores it.
            let text = typed::text(hwnd, wparam.0 as u16);
            if !text.is_empty() {
                text.chars().for_each(|ch| s.picker.on_char(ch));
                s.picker_query_changed();
                s.kick();
            }
            Some(LRESULT(0))
        })
        .flatten(),
        WM_KEYDOWN => with_state(|s| {
            if s.target(hwnd) != Some(Target::Panel) {
                return None;
            }
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let vk = wparam.0 as u16;
            let key = match vk {
                v if v == VK_TAB.0 && shift => PanelKey::Previous,
                v if v == VK_TAB.0 || v == VK_DOWN.0 => PanelKey::Next,
                v if v == VK_UP.0 => PanelKey::Previous,
                v if v == VK_HOME.0 => PanelKey::First,
                v if v == VK_END.0 => PanelKey::Last,
                v if v == VK_LEFT.0 => PanelKey::Left,
                v if v == VK_RIGHT.0 => PanelKey::Right,
                v if v == VK_SPACE.0 || v == VK_RETURN.0 => PanelKey::Activate,
                _ => return None,
            };
            if let Some(action) = s.panel.on_key(key, &s.cfg) {
                s.on_panel_action(action);
            }
            s.kick();
            Some(LRESULT(0))
        })
        .flatten(),
        vsync::WM_VSYNC => {
            with_state(|s| {
                if s.frame_interval.is_some_and(|ms| ms <= 20) {
                    s.frame();
                }
            });
            // After drawing: if the frame was slow, there is no other notice waiting ahead
            // of the wheel and the clicks.
            vsync::done();
            Some(LRESULT(0))
        }
        // From the windows with their own thread.
        popup::WM_ASK => {
            let what = popup::asked(lparam);
            with_state(|s| {
                match what {
                    popup::Ask::Event(event) => {
                        let _ = s.events.send(event);
                    }
                    popup::Ask::Toggle(field) => s.on_panel_action(Action::Toggle(field)),
                    popup::Ask::Settings => s.open_settings(),
                    popup::Ask::Bring(hwnd) => s.dock.bring(hwnd),
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_APP_LEVEL => {
            with_state(|s| {
                s.island.on_level(&s.cfg.island);
                s.menubar.look(false);
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_APP_NOTICE => {
            with_state(|s| {
                s.island.on_notices(&s.cfg.island);
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_APP_MEDIA => {
            with_state(|s| {
                s.island.on_media();
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            with_state(|s| {
                // Light/dark mode, accent color or "Animation effects".
                let motion_changed = theme::refresh_motion();
                if motion_changed {
                    s.dock.refresh_genie();
                }
                if s.refresh_palette() || motion_changed {
                    s.kick();
                }
                if s.target(hwnd) == Some(Target::MenuBar) {
                    s.menubar.look_again();
                    s.refresh_bar_style();
                }
                let geo = s.geometry();
                if geo != s.geo {
                    s.geo = geo;
                    s.relayout();
                    s.kick();
                }
                // The Windows text size may have changed.
                s.refit_settings();
                s.kick();
            });
            None
        }
        _ => None,
    };
    match handled {
        Some(result) => result,
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn on_foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    desktop_widgets::on_foreground(hwnd);
    let peeking = taskbar::peeking();
    taskbar::keep_hidden();
    with_state(|s| {
        s.above = Default::default();
        s.raise_bar_windows();
        let mut changed = s.dock.check_overlap() || peeking != taskbar::peeking();
        changed |= s.menubar.look(false);
        changed |= s.check_maximized();
        if changed {
            s.kick();
        }
    });
}

/// Windows that go away and come back, for the Dock's effect.
unsafe extern "system" fn on_minimize(_hook: HWINEVENTHOOK, event: u32, hwnd: HWND, _object: i32, _child: i32, _thread: u32, _time: u32) {
    with_state(|s| s.dock.on_minimize(hwnd.0 as isize, event == EVENT_SYSTEM_MINIMIZESTART));
}

/// Messages of the Settings window (a normal window, not a layered one).
unsafe extern "system" fn settings_wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    use windows::Win32::Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT};
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_ESCAPE as VK_ESC};
    use windows::Win32::UI::WindowsAndMessaging::{
        ShowWindow, IDC_IBEAM, MINMAXINFO, SW_HIDE, WM_CHAR, WM_CLOSE, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_PAINT,
        WM_SIZE, WM_SYSKEYDOWN, WM_XBUTTONUP,
    };
    use windows::Win32::UI::WindowsAndMessaging::{WM_SYSCHAR, WM_SYSKEYUP};
    // Waiting for a new shortcut: all the keys are for it (Alt included, or it
    // would open the system menu).
    let capturing = matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN | WM_CHAR | WM_SYSCHAR | WM_SYSKEYUP)
        && with_state(|s| s.settings.as_ref().is_some_and(|w| w.capturing())).unwrap_or(false);
    if capturing {
        if matches!(msg, WM_KEYDOWN | WM_SYSKEYDOWN) {
            use kyse_core::shortcuts::{ALT, CTRL, SHIFT, WIN};
            use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_MENU, VK_RWIN};
            let down = |vk: u16| GetKeyState(vk as i32) < 0;
            let mut mods = 0;
            for (on, bit) in [
                (down(VK_CONTROL.0), CTRL),
                (down(VK_MENU.0), ALT),
                (down(VK_SHIFT.0), SHIFT),
                (down(VK_LWIN.0) || down(VK_RWIN.0), WIN),
            ] {
                if on {
                    mods |= bit;
                }
            }
            let vk = wparam.0 as u16;
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_capture_key(vk, mods, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
        }
        return LRESULT(0);
    }
    let handled: Option<LRESULT> = match msg {
        // The whole window is client area: Settings draws the title bar. When
        // maximized, Windows pushes the border off the screen: it is trimmed.
        windows::Win32::UI::WindowsAndMessaging::WM_NCCALCSIZE if wparam.0 != 0 => {
            use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, NCCALCSIZE_PARAMS};
            if IsZoomed(hwnd).as_bool() {
                let params = &mut *(lparam.0 as *mut NCCALCSIZE_PARAMS);
                let inset = window::maximized_inset(hwnd);
                let r = &mut params.rgrc[0];
                r.left += inset;
                r.top += inset;
                r.right -= inset;
                r.bottom -= inset;
            }
            Some(LRESULT(0))
        }
        windows::Win32::UI::WindowsAndMessaging::WM_NCHITTEST => {
            use windows::Win32::Graphics::Gdi::ScreenToClient;
            let mut pt = windows::Win32::Foundation::POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
            let _ = ScreenToClient(hwnd, &mut pt);
            let hit = with_state(|s| s.settings.as_ref().and_then(|w| w.frame_hit(pt.x as f32, pt.y as f32, &s.cfg))).flatten();
            Some(LRESULT(hit.unwrap_or(1) as isize)) // 1 = HTCLIENT
        }
        // If the window loses the focus while waiting for a shortcut, it is canceled.
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE => {
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.cancel_capture();
                }
                s.kick();
            });
            None
        }
        WM_SIZE => {
            let (w, h) = ((lparam.0 & 0xFFFF) as i32, ((lparam.0 >> 16) & 0xFFFF) as i32);
            with_state(|s| {
                let scale = s.geo.scale();
                if let Some(settings) = &mut s.settings {
                    settings.resize(w, h, scale);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            with_state(|s| {
                if let Some(settings) = &s.settings {
                    settings.paint(hdc);
                }
            });
            let _ = EndPaint(hwnd, &ps);
            Some(LRESULT(0))
        }
        WM_ERASEBKGND => Some(LRESULT(1)),
        // UI Automation: Narrator asks for the window's provider.
        windows::Win32::UI::WindowsAndMessaging::WM_GETOBJECT
            if lparam.0 as i32 == windows::Win32::UI::Accessibility::UiaRootObjectId =>
        {
            let root = with_state(|s| s.settings.as_mut().map(|w| w.uia_root())).flatten();
            root.map(|root| windows::Win32::UI::Accessibility::UiaReturnRawElementProvider(hwnd, wparam, lparam, &root))
        }
        uia::WM_UIA_ACTION => {
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_uia(wparam.0, lparam.0, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut MINMAXINFO);
            let scale = with_state(|s| s.geo.scale()).unwrap_or(1.0);
            info.ptMinTrackSize.x = (settings::MIN_SIZE.0 * scale) as i32;
            info.ptMinTrackSize.y = (settings::MIN_SIZE.1 * scale) as i32;
            Some(LRESULT(0))
        }
        WM_CLOSE => {
            // It is hidden, not destroyed: opening it again is instant and keeps the page.
            let _ = ShowWindow(hwnd, SW_HIDE);
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.visible = false;
                    settings.cancel_capture();
                    settings.release_surface();
                    if settings.welcoming() {
                        s.end_welcome();
                    }
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                let mut action = None;
                if let Some(settings) = &mut s.settings {
                    // The button was released outside, without the message arriving.
                    if wparam.0 & 1 == 0 {
                        action = settings.lost_button(&s.cfg);
                    }
                    settings.on_mouse_move(x, y, &s.cfg);
                    action = action.or_else(|| settings.on_drag(x, &s.cfg));
                }
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_MOUSELEAVE => {
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_mouse_leave();
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_press(x, y, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_pos(lparam);
            with_state(|s| {
                let action = s.settings.as_mut().and_then(|w| w.on_click(x, y, &s.cfg));
                if let Some(action) = action {
                    s.on_panel_action(action);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_XBUTTONUP => {
            // Mouse side buttons: back and forward.
            let back = (wparam.0 >> 16) & 0xFFFF == 1;
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_key(if back { SettingsKey::Back } else { SettingsKey::Forward }, &s.cfg);
                }
                s.kick();
            });
            Some(LRESULT(1))
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as u16 as i16;
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_wheel(delta as f32 / 120.0, &s.cfg);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_SETCURSOR if (lparam.0 & 0xFFFF) as u32 == HTCLIENT => with_state(|s| {
            let settings = s.settings.as_ref()?;
            let cursor = if settings.over_search() {
                IDC_IBEAM
            } else if settings.hovering_link() {
                IDC_HAND
            } else {
                return None;
            };
            if let Ok(cursor) = LoadCursorW(None, cursor) {
                SetCursor(cursor);
            }
            Some(LRESULT(1))
        })
        .flatten(),
        WM_SYSKEYDOWN if wparam.0 == VK_LEFT.0 as usize || wparam.0 == VK_RIGHT.0 as usize => {
            let back = wparam.0 == VK_LEFT.0 as usize;
            with_state(|s| {
                if let Some(settings) = &mut s.settings {
                    settings.on_key(if back { SettingsKey::Back } else { SettingsKey::Forward }, &s.cfg);
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_CHAR => {
            let text = typed::text(hwnd, wparam.0 as u16);
            with_state(|s| {
                for ch in text.chars() {
                    let action = s.settings.as_mut().and_then(|w| w.on_char(ch, &s.cfg));
                    if let Some(action) = action {
                        s.on_panel_action(action);
                    }
                }
                s.kick();
            });
            Some(LRESULT(0))
        }
        WM_KEYDOWN => with_state(|s| {
            let shift = GetKeyState(VK_SHIFT.0 as i32) < 0;
            let ctrl = GetKeyState(VK_CONTROL.0 as i32) < 0;
            let vk = wparam.0 as u16;
            let moves = ctrl && s.settings.as_ref().is_some_and(|w| w.on_slot());
            let key = match vk {
                v if moves && (v == VK_LEFT.0 || v == VK_UP.0) => SettingsKey::MoveBack,
                v if moves && (v == VK_RIGHT.0 || v == VK_DOWN.0) => SettingsKey::MoveForward,
                v if v == VK_TAB.0 && shift => SettingsKey::Previous,
                v if v == VK_TAB.0 || v == VK_DOWN.0 => SettingsKey::Next,
                v if v == VK_UP.0 => SettingsKey::Previous,
                v if v == VK_HOME.0 => SettingsKey::First,
                v if v == VK_END.0 => SettingsKey::Last,
                v if v == VK_LEFT.0 => SettingsKey::Left,
                v if v == VK_RIGHT.0 => SettingsKey::Right,
                v if v == VK_SPACE.0 || v == VK_RETURN.0 => SettingsKey::Activate,
                v if v == VK_ESC.0 => SettingsKey::Escape,
                0x46 if ctrl => SettingsKey::Find, // Ctrl+F
                _ => return None,
            };
            let settings = s.settings.as_mut()?;
            // While typing in the search box, those keys are text (WM_CHAR).
            if settings.wants_key(key) {
                return None;
            }
            if let Some(action) = settings.on_key(key, &s.cfg) {
                s.on_panel_action(action);
            }
            s.kick();
            Some(LRESULT(0))
        })
        .flatten(),
        _ => None,
    };
    match handled {
        Some(result) => result,
        None => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
