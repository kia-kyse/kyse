//! Settings panel that opens above the taskbar button.
//!
//! It follows the language of Windows 11 flyouts: the system's light/dark mode,
//! monochrome icons, switches in the user's accent color and a footer in a
//! second neutral. All the colors come from [`crate::theme`].
//!
//! The categories are tabs with an icon below the header; only one is shown at
//! a time. The panel is always the same size (that of the tallest tab) so the
//! row of icons doesn't move under the mouse when switching tabs.
//!
//! Which tabs, rows and buttons appear, and in what order, is up to each person
//! in Settings › Quick panel ([`crate::editor`]), which shows it with this
//! drawing.
//!
//! Keyboard: Tab / Shift+Tab and the arrows go through the controls; the tabs
//! and the island's positions are radio groups (one Tab stop, ← → choose).
//! Space or Enter activate, and on an options row they open its drop-down menu
//! (↑ ↓ choose, Enter confirms, Escape closes the menu). Escape, with no menu
//! open, closes the panel.

use kyse_core::i18n::percent;
use std::time::Instant;

use anyhow::Result;
use kyse_core::text::pretty_hotkey;
use kyse_core::shortcuts::Shortcut;
use kyse_core::modules::Module;
use kyse_core::{BarFace, BarStyle, ButtonAction, CopilotKey, SelfUpdate, DesktopKeys, Language,
    AccentColor, ColorFormat, DockHide, DockPosition, MinimizeEffect, WidgetSide, IslandDisplay, IslandOpen, LauncherColor, LauncherIcon, LauncherPlace, LauncherSide, PeekKey, PillPosition,
    UiTheme, ZoneLayout,
};
use kyse_core::{
    awake_duration_label, cleaning_label, timer_label, Config, Corner, CornerAction, IslandPosition, AWAKE_DURATIONS,
    CLEANING_DURATIONS, TIMER_PRESETS,
};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};
use windows::Win32::UI::WindowsAndMessaging::{SetForegroundWindow, ShowWindow, SW_HIDE, SW_SHOW};

use crate::anim::{approach, Spring};
use crate::gfx::{contains, inflate, rect, Align, Font, Gfx, Painter, Rect, Surface};
use crate::glyph;
use crate::theme::{size, Palette};
use crate::widgets::{self, focus_ring, shadow, toggle_switch};

const PW: f32 = 360.0;
/// Transparent margin around the panel for the shadow.
const SH: f32 = 28.0;
/// Space above the first row.
const TOP_PAD: f32 = 8.0;
const FOOTER: f32 = 60.0;
/// Options row (without a subtitle): a bit shorter than a switch.
const CHOICE_ROW: f32 = 40.0;
const GAP_TO_BAR: f32 = 8.0;
/// Drop-down menu.
const MENU_W: f32 = 236.0;
const OPTION_H: f32 = 32.0;
/// Fixed width of the drop-down buttons, so they line up in a column.
const CHOICE_W: f32 = 160.0;

/// The drop-down shrinks if the row's name is long and grows if what is long
/// are its options (each language needs its own).
fn choice_width(choice: Choice, cfg: &Config) -> f32 {
    use crate::gfx::width;
    let room = PW - 8.0 - 44.0 - 16.0;
    let label = width(Font::Label, choice.label());
    let widest = choice.options(cfg).iter().map(|o| width(Font::Body, o)).fold(0.0, f32::max);
    (widest + 42.0).max(CHOICE_W).min((room - label - 2.0).max(110.0))
}
/// Width of "Pause" and "Quit" in the footer; the rest is "Settings".
const QUIT_W: f32 = 96.0;

/// Kyse paused (set by the app): the footer offers to resume.
pub(crate) static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn paused() -> bool {
    PAUSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Claude Code tells Kyse its limits (the app says so).
pub(crate) static CLAUDE_LIMITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The profile in use now, even if a rule applied it (the app says so).
static PROFILE: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub(crate) fn set_active_profile(name: Option<String>) {
    if let Ok(mut current) = PROFILE.write() {
        *current = name;
    }
}

/// The connected displays (identifier and name), given by the app.
static SCREENS: std::sync::RwLock<Vec<(String, String)>> = std::sync::RwLock::new(Vec::new());
/// The one being adjusted in Taskbar; `None`: all of them.
static BAR_SCREEN: std::sync::RwLock<Option<(String, String)>> = std::sync::RwLock::new(None);

pub(crate) fn set_screens(screens: Vec<(String, String)>) {
    if let Ok(mut current) = SCREENS.write() {
        *current = screens;
    }
}

/// The connected ones, and the ones with something of their own even if they
/// aren't there now.
fn screens_with<'a>(own: impl Iterator<Item = (&'a String, &'a String)>) -> Vec<(String, String)> {
    let mut list = SCREENS.read().map(|s| s.clone()).unwrap_or_default();
    for (id, name) in own {
        if !list.iter().any(|(other, _)| other.eq_ignore_ascii_case(id)) {
            list.push((id.clone(), name.clone()));
        }
    }
    list
}

fn bar_screens(c: &Config) -> Vec<(String, String)> {
    screens_with(c.bar.screens.iter().map(|s| (&s.screen, &s.name)))
}

fn zone_screens(c: &Config) -> Vec<(String, String)> {
    screens_with(c.zones.screens.iter().map(|s| (&s.screen, &s.name)))
}

/// “All” and the name of each one.
fn screen_names(list: Vec<(String, String)>) -> Vec<String> {
    let name = |(i, (_, name)): (usize, (String, String))| if name.is_empty() { tf!("Screen {}", i + 1) } else { format!("{}: {name}", i + 1) };
    std::iter::once(t!("All").to_string()).chain(list.into_iter().enumerate().map(name)).collect()
}

/// With a single display there is nothing to choose.
pub(crate) fn many_screens(c: &Config) -> bool {
    bar_screens(c).len() > 1
}

pub(crate) fn bar_screen(c: &Config) -> Option<(String, String)> {
    let current = BAR_SCREEN.read().ok()?.clone()?;
    (many_screens(c) && bar_screens(c).contains(&current)).then_some(current)
}

pub(crate) fn pick_bar_screen(c: &Config, index: usize) {
    if let Ok(mut current) = BAR_SCREEN.write() {
        *current = index.checked_sub(1).and_then(|i| bar_screens(c).into_iter().nth(i));
    }
}

/// The one whose zones are being adjusted; `None`: all of them.
static ZONE_SCREEN: std::sync::RwLock<Option<(String, String)>> = std::sync::RwLock::new(None);

pub(crate) fn many_zone_screens(c: &Config) -> bool {
    zone_screens(c).len() > 1
}

pub(crate) fn zone_screen(c: &Config) -> Option<(String, String)> {
    let current = ZONE_SCREEN.read().ok()?.clone()?;
    (many_zone_screens(c) && zone_screens(c).contains(&current)).then_some(current)
}

pub(crate) fn pick_zone_screen(c: &Config, index: usize) {
    if let Ok(mut current) = ZONE_SCREEN.write() {
        *current = index.checked_sub(1).and_then(|i| zone_screens(c).into_iter().nth(i));
    }
}

/// The layout of the one being adjusted, and whether it has zones drawn.
fn zone_layout(c: &Config) -> (ZoneLayout, bool) {
    let screen = zone_screen(c);
    let (layout, own) = c.zones.layout_of(screen.as_ref().map(|(id, _)| id.as_str()));
    (layout, !kyse_core::zones::usable(own).is_empty())
}

fn set_zone_layout(c: &mut Config, layout: ZoneLayout) {
    let screen = zone_screen(c);
    c.zones.set_layout(screen.as_ref().map(|(id, name)| (id.as_str(), name.as_str())), layout, None);
}

fn bar_face(c: &Config) -> BarFace {
    c.bar.face(bar_screen(c).as_ref().map(|(id, _)| id.as_str()))
}

fn set_bar_face(c: &mut Config, change: impl FnOnce(&mut BarFace)) {
    let screen = bar_screen(c);
    let mut face = bar_face(c);
    change(&mut face);
    c.bar.set_face(screen.as_ref().map(|(id, name)| (id.as_str(), name.as_str())), face);
}

/// Its place in the list.
pub(crate) fn active_profile(c: &Config) -> Option<usize> {
    let name = PROFILE.read().ok()?.clone()?;
    c.profiles.list.iter().position(|p| p.name == name)
}

/// Row of the system monitor and row of quick actions.
const STATS_H: f32 = 52.0;
const ACTIONS_H: f32 = 72.0;
/// Row of tabs and name of the open tab.
const TABS_H: f32 = 44.0;
const TITLE_H: f32 = 30.0;

/// The panel's switches and their field in the configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    KeepAwake,
    KeepDisplay,
    PastePlain,
    TextTools,
    QuitApp,
    PinWindow,
    Autostart,
    IslandEnabled,
    IslandMedia,
    IslandVolume,
    IslandScroll,
    IslandLockKeys,
    IslandPrivacy,
    IslandDevices,
    IslandShelf,
    IslandHideIdle,
    /// Hidden, it reappears when the mouse goes over it.
    IslandRevealHover,
    IslandFullscreen,
    /// Alert pill with the island off.
    NoticePill,
    HotCorners,
    BarLook,
    BarHideLine,
    BarNormalMaximized,
    /// The Mac-style menu bar, the taskbar hidden with it, and the window's title.
    MenuBar,
    MenuBarHideTaskbar,
    MenuBarTitle,
    AutoTheme,
    Timer,
    QuitHold,
    MuteMic,
    SwitchOutput,
    CopyText,
    Snippets,
    NoAcceleration,
    FocusFollowsMouse,
    ClickFilter,
    KeyFilter,
    CleanUrls,
    IslandMusicBars,
    IslandBattery,
    MonitorPanel,
    RestClock,
    RestDate,
    RestCpu,
    RestGpu,
    RestMemory,
    RestDownload,
    RestUpload,
    RestBattery,
    RestAccessories,
    RestAiLimit,
    RestAiTokens,
    QuickActions,
    ColorPicker,
    ScreenRuler,
    CropLock,
    QuickAccent,
    FindMouse,
    MouseHighlighter,
    Launcher,
    LauncherBackground,
    MediaSpotify,
    MediaYouTubeMusic,
    MediaYouTube,
    MediaWeb,
    MediaApps,
    Animations,
    ClipboardHistory,
    HistoryImages,
    FollowOutput,
    CommandBar,
    Processes,
    Notes,
    Downloads,
    Zones,
    Peek,
    FileLocks,
    TimerFocus,
    LaptopBattery,
    Lyrics,
    Calendar,
    Capture,
    TextActions,
    RestoreWindows,
    AltDrag,
    AppWindows,
    ShortcutSheet,
    ShareToPhone,
    BulkRename,
    Automations,
    Functions,
    LyricsOnline,
    IslandInCaptures,
    CalendarCountdown,
    CalendarTimeLeft,
    DockEnabled,
    DockRunning,
    DockIndicators,
    DockLabels,
    DockBounce,
    DockAttention,
    DockPreviews,
    DockAllApps,
    DockDownloads,
    DockBin,
    ControlCenter,
    Widgets,
    WidgetClock,
    WidgetMonth,
    WidgetWeather,
    WidgetFahrenheit,
    WidgetSystem,
    WidgetBatteries,
    WidgetAgenda,
    MonitorControl,
    PinCapture,
    EditCapture,
    SearchApps,
    SearchFiles,
    SearchMath,
    SearchMoney,
    Reminders,
    ConvertImages,
    TidyDownloads,
    /// An option of the right-click menu.
    Menu(kyse_core::MenuItem),
    EjectUsb,
    AppTime,
    BluetoothAudio,
    Notifications,
    NotificationCodes,
    VirtualDesktops,
    AgentAlerts,
}

impl Field {
    pub(crate) const ALL: [Field; 143] = [
        Field::KeepAwake,
        Field::KeepDisplay,
        Field::PastePlain,
        Field::TextTools,
        Field::QuitApp,
        Field::PinWindow,
        Field::Autostart,
        Field::IslandEnabled,
        Field::IslandMedia,
        Field::IslandVolume,
        Field::IslandScroll,
        Field::IslandLockKeys,
        Field::IslandPrivacy,
        Field::IslandDevices,
        Field::IslandShelf,
        Field::IslandHideIdle,
        Field::IslandRevealHover,
        Field::IslandFullscreen,
        Field::NoticePill,
        Field::HotCorners,
        Field::MenuBar,
        Field::MenuBarHideTaskbar,
        Field::MenuBarTitle,
        Field::BarLook,
        Field::BarHideLine,
        Field::BarNormalMaximized,
        Field::AutoTheme,
        Field::Timer,
        Field::QuitHold,
        Field::MuteMic,
        Field::SwitchOutput,
        Field::CopyText,
        Field::Snippets,
        Field::NoAcceleration,
        Field::FocusFollowsMouse,
        Field::ClickFilter,
        Field::KeyFilter,
        Field::CleanUrls,
        Field::IslandMusicBars,
        Field::IslandBattery,
        Field::MonitorPanel,
        Field::RestClock,
        Field::RestDate,
        Field::RestCpu,
        Field::RestGpu,
        Field::RestMemory,
        Field::RestDownload,
        Field::RestUpload,
        Field::RestBattery,
        Field::RestAccessories,
        Field::RestAiLimit,
        Field::RestAiTokens,
        Field::QuickActions,
        Field::ColorPicker,
        Field::ScreenRuler,
        Field::CropLock,
        Field::QuickAccent,
        Field::FindMouse,
        Field::MouseHighlighter,
        Field::Launcher,
        Field::LauncherBackground,
        Field::MediaSpotify,
        Field::MediaYouTubeMusic,
        Field::MediaYouTube,
        Field::MediaWeb,
        Field::MediaApps,
        Field::Animations,
        Field::ClipboardHistory,
        Field::HistoryImages,
        Field::FollowOutput,
        Field::CommandBar,
        Field::Processes,
        Field::Notes,
        Field::Downloads,
        Field::Zones,
        Field::Peek,
        Field::FileLocks,
        Field::TimerFocus,
        Field::LaptopBattery,
        Field::Lyrics,
        Field::Calendar,
        Field::Capture,
        Field::TextActions,
        Field::RestoreWindows,
        Field::AltDrag,
        Field::AppWindows,
        Field::ShortcutSheet,
        Field::ShareToPhone,
        Field::BulkRename,
        Field::Automations,
        Field::Functions,
        Field::LyricsOnline,
        Field::IslandInCaptures,
        Field::CalendarCountdown,
        Field::CalendarTimeLeft,
        Field::DockEnabled,
        Field::DockRunning,
        Field::DockIndicators,
        Field::DockLabels,
        Field::DockBounce,
        Field::DockAttention,
        Field::DockPreviews,
        Field::DockAllApps,
        Field::DockDownloads,
        Field::DockBin,
        Field::ControlCenter,
        Field::Widgets,
        Field::WidgetClock,
        Field::WidgetMonth,
        Field::WidgetWeather,
        Field::WidgetFahrenheit,
        Field::WidgetSystem,
        Field::WidgetBatteries,
        Field::WidgetAgenda,
        Field::MonitorControl,
        Field::PinCapture,
        Field::EditCapture,
        Field::SearchApps,
        Field::SearchFiles,
        Field::SearchMath,
        Field::SearchMoney,
        Field::Reminders,
        Field::ConvertImages,
        Field::TidyDownloads,
        Field::EjectUsb,
        Field::AppTime,
        Field::BluetoothAudio,
        Field::Notifications,
        Field::NotificationCodes,
        Field::VirtualDesktops,
        Field::AgentAlerts,
        Field::Menu(kyse_core::MenuItem::WhoUses),
        Field::Menu(kyse_core::MenuItem::ToPhone),
        Field::Menu(kyse_core::MenuItem::ToShelf),
        Field::Menu(kyse_core::MenuItem::Rename),
        Field::Menu(kyse_core::MenuItem::IntoNewFolder),
        Field::Menu(kyse_core::MenuItem::ConvertImage),
        Field::Menu(kyse_core::MenuItem::CopyText),
        Field::Menu(kyse_core::MenuItem::EmptyFolder),
        Field::Menu(kyse_core::MenuItem::UnpackFolder),
        Field::Menu(kyse_core::MenuItem::SortFiles),
        Field::Menu(kyse_core::MenuItem::EmptySubfolders),
        Field::Menu(kyse_core::MenuItem::Duplicates),
    ];

    pub fn get(self, c: &Config) -> bool {
        match self {
            Field::KeepAwake => c.keep_awake.enabled,
            Field::KeepDisplay => c.keep_awake.keep_display_on,
            Field::PastePlain => c.paste_plain.enabled,
            Field::TextTools => c.text_tools.enabled,
            Field::QuitApp => c.quit_app.enabled,
            Field::PinWindow => c.pin_window.enabled,
            Field::Autostart => c.start_with_windows,
            Field::IslandEnabled => c.island.enabled,
            Field::IslandMedia => c.island.show_media,
            Field::IslandVolume => c.island.show_volume,
            Field::IslandScroll => c.island.scroll_volume,
            Field::IslandLockKeys => c.island.show_lock_keys,
            Field::IslandPrivacy => c.island.show_privacy,
            Field::IslandDevices => c.island.show_devices,
            Field::IslandShelf => c.island.shelf,
            Field::IslandHideIdle => c.island.hide_when_idle,
            Field::IslandRevealHover => c.island.reveal_on_hover,
            Field::IslandFullscreen => c.island.hide_in_fullscreen,
            Field::NoticePill => c.island.notice_pill,
            Field::HotCorners => c.hot_corners.enabled,
            Field::BarLook => c.bar.enabled,
            Field::BarHideLine => c.bar.hide_line,
            Field::BarNormalMaximized => c.bar.normal_when_maximized,
            Field::MenuBar => c.menu_bar.enabled,
            Field::MenuBarHideTaskbar => c.menu_bar.hide_taskbar,
            Field::MenuBarTitle => c.menu_bar.title,
            Field::AutoTheme => c.auto_theme.enabled,
            Field::Timer => c.timer.running,
            Field::QuitHold => c.quit_app.hold,
            Field::MuteMic => c.audio.mute_mic,
            Field::SwitchOutput => c.audio.switch_output,
            Field::CopyText => c.tools.copy_text,
            Field::Snippets => c.input.snippets_enabled,
            Field::NoAcceleration => c.input.no_acceleration,
            Field::FocusFollowsMouse => c.input.focus_follows_mouse,
            Field::ClickFilter => c.input.click_filter,
            Field::KeyFilter => c.input.key_filter,
            Field::CleanUrls => c.clipboard.clean_urls,
            Field::IslandMusicBars => c.island.music_bars,
            Field::IslandBattery => c.island.battery_alerts,
            Field::MonitorPanel => c.tools.monitor_in_panel,
            Field::RestClock => c.island.rest.clock,
            Field::RestDate => c.island.rest.date,
            Field::RestCpu => c.island.rest.cpu,
            Field::RestGpu => c.island.rest.gpu,
            Field::RestMemory => c.island.rest.memory,
            Field::RestDownload => c.island.rest.download,
            Field::RestUpload => c.island.rest.upload,
            Field::RestBattery => c.island.rest.battery,
            Field::RestAccessories => c.island.rest.accessories,
            Field::RestAiLimit => c.island.rest.ai_limit,
            Field::RestAiTokens => c.island.rest.ai_tokens,
            Field::QuickActions => c.tools.quick_actions,
            Field::ColorPicker => c.tools.color_picker,
            Field::ScreenRuler => c.tools.screen_ruler,
            Field::CropLock => c.tools.crop_lock,
            Field::QuickAccent => c.input.quick_accent,
            Field::FindMouse => c.input.find_mouse,
            Field::MouseHighlighter => c.input.mouse_highlighter,
            Field::Launcher => c.taskbar.launcher,
            Field::LauncherBackground => c.taskbar.launcher_background,
            Field::MediaSpotify => c.island.media_sources.spotify,
            Field::MediaYouTubeMusic => c.island.media_sources.youtube_music,
            Field::MediaYouTube => c.island.media_sources.youtube,
            Field::MediaWeb => c.island.media_sources.web,
            Field::MediaApps => c.island.media_sources.apps,
            Field::Animations => c.appearance.animations,
            Field::ClipboardHistory => c.clipboard.history,
            Field::HistoryImages => c.clipboard.history_images,
            Field::FollowOutput => c.audio.follow_new_output,
            Field::CommandBar => c.tools.command_bar,
            Field::Processes => c.tools.processes,
            Field::Notes => c.tools.notes,
            Field::Zones => c.zones.enabled,
            Field::Peek => c.clipboard.peek,
            Field::FileLocks => c.tools.file_locks,
            Field::TimerFocus => c.timer.focus_dnd,
            Field::LaptopBattery => c.island.laptop_battery,
            Field::Lyrics => c.island.lyrics,
            Field::Calendar => c.calendar.enabled,
            Field::LyricsOnline => c.island.lyrics_online,
            Field::IslandInCaptures => c.island.in_captures,
            Field::CalendarCountdown => c.calendar.countdown,
            Field::CalendarTimeLeft => c.calendar.time_left,
            Field::DockEnabled => c.dock.enabled,
            Field::DockRunning => c.dock.show_running,
            Field::DockIndicators => c.dock.indicators,
            Field::DockLabels => c.dock.labels,
            Field::DockBounce => c.dock.bounce,
            Field::DockAttention => c.dock.attention,
            Field::DockPreviews => c.dock.previews,
            Field::DockAllApps => c.dock.all_apps,
            Field::DockDownloads => c.dock.downloads,
            Field::DockBin => c.dock.bin,
            Field::ControlCenter => c.control_center.enabled,
            Field::Widgets => c.widgets.enabled,
            Field::WidgetClock => c.widgets.clock,
            Field::WidgetMonth => c.widgets.month,
            Field::WidgetWeather => c.widgets.weather,
            Field::WidgetFahrenheit => c.widgets.fahrenheit,
            Field::WidgetSystem => c.widgets.system,
            Field::WidgetBatteries => c.widgets.batteries,
            Field::WidgetAgenda => c.widgets.agenda,
            Field::Capture => c.tools.capture,
            Field::TextActions => c.tools.text_actions,
            Field::RestoreWindows => c.zones.restore_windows,
            Field::AltDrag => c.input.alt_drag,
            Field::AppWindows => c.input.app_windows,
            Field::ShortcutSheet => c.input.shortcut_sheet,
            Field::ShareToPhone => c.tools.share_phone,
            Field::BulkRename => c.tools.bulk_rename,
            Field::Automations => c.automations.enabled,
            Field::Functions => c.functions.enabled,
            Field::Downloads => c.island.downloads,
            Field::MonitorControl => c.monitors.enabled,
            Field::PinCapture => c.tools.pin_capture,
            Field::EditCapture => c.tools.edit_capture,
            Field::SearchApps => c.tools.search_apps,
            Field::SearchFiles => c.tools.search_files,
            Field::SearchMath => c.tools.search_math,
            Field::SearchMoney => c.tools.search_money,
            Field::Reminders => c.tools.reminders,
            Field::ConvertImages => c.tools.convert_images,
            Field::Menu(item) => item.shown(c),
            Field::TidyDownloads => c.tools.tidy_downloads,
            Field::EjectUsb => c.tools.eject_usb,
            Field::AppTime => c.tools.app_time,
            Field::BluetoothAudio => c.audio.bluetooth,
            Field::Notifications => c.island.notifications,
            Field::NotificationCodes => c.island.notification_codes,
            Field::VirtualDesktops => c.desktops.enabled,
            Field::AgentAlerts => c.island.agent_alerts,
        }
    }

    pub fn set(self, c: &mut Config, value: bool) {
        let slot = match self {
            Field::KeepAwake => &mut c.keep_awake.enabled,
            Field::KeepDisplay => &mut c.keep_awake.keep_display_on,
            Field::PastePlain => &mut c.paste_plain.enabled,
            Field::TextTools => &mut c.text_tools.enabled,
            Field::QuitApp => &mut c.quit_app.enabled,
            Field::PinWindow => &mut c.pin_window.enabled,
            Field::Autostart => &mut c.start_with_windows,
            Field::IslandEnabled => &mut c.island.enabled,
            Field::IslandMedia => &mut c.island.show_media,
            Field::IslandVolume => &mut c.island.show_volume,
            Field::IslandScroll => &mut c.island.scroll_volume,
            Field::IslandLockKeys => &mut c.island.show_lock_keys,
            Field::IslandPrivacy => &mut c.island.show_privacy,
            Field::IslandDevices => &mut c.island.show_devices,
            Field::IslandShelf => &mut c.island.shelf,
            Field::IslandHideIdle => &mut c.island.hide_when_idle,
            Field::IslandRevealHover => &mut c.island.reveal_on_hover,
            Field::IslandFullscreen => &mut c.island.hide_in_fullscreen,
            Field::NoticePill => &mut c.island.notice_pill,
            Field::HotCorners => &mut c.hot_corners.enabled,
            Field::BarLook => &mut c.bar.enabled,
            Field::BarHideLine => &mut c.bar.hide_line,
            Field::BarNormalMaximized => &mut c.bar.normal_when_maximized,
            // The Dock comes with it.
            Field::MenuBar => return c.set_menu_bar(value),
            Field::MenuBarHideTaskbar => &mut c.menu_bar.hide_taskbar,
            Field::MenuBarTitle => &mut c.menu_bar.title,
            Field::AutoTheme => &mut c.auto_theme.enabled,
            Field::Timer => &mut c.timer.running,
            Field::QuitHold => &mut c.quit_app.hold,
            Field::MuteMic => &mut c.audio.mute_mic,
            Field::SwitchOutput => &mut c.audio.switch_output,
            Field::CopyText => &mut c.tools.copy_text,
            Field::Snippets => &mut c.input.snippets_enabled,
            Field::NoAcceleration => &mut c.input.no_acceleration,
            Field::FocusFollowsMouse => &mut c.input.focus_follows_mouse,
            Field::ClickFilter => &mut c.input.click_filter,
            Field::KeyFilter => &mut c.input.key_filter,
            Field::CleanUrls => &mut c.clipboard.clean_urls,
            Field::IslandMusicBars => &mut c.island.music_bars,
            Field::IslandBattery => &mut c.island.battery_alerts,
            Field::MonitorPanel => &mut c.tools.monitor_in_panel,
            Field::RestClock => &mut c.island.rest.clock,
            Field::RestDate => &mut c.island.rest.date,
            Field::RestCpu => &mut c.island.rest.cpu,
            Field::RestGpu => &mut c.island.rest.gpu,
            Field::RestMemory => &mut c.island.rest.memory,
            Field::RestDownload => &mut c.island.rest.download,
            Field::RestUpload => &mut c.island.rest.upload,
            Field::RestBattery => &mut c.island.rest.battery,
            Field::RestAccessories => &mut c.island.rest.accessories,
            Field::RestAiLimit => &mut c.island.rest.ai_limit,
            Field::RestAiTokens => &mut c.island.rest.ai_tokens,
            Field::QuickActions => &mut c.tools.quick_actions,
            Field::ColorPicker => &mut c.tools.color_picker,
            Field::ScreenRuler => &mut c.tools.screen_ruler,
            Field::CropLock => &mut c.tools.crop_lock,
            Field::QuickAccent => &mut c.input.quick_accent,
            Field::FindMouse => &mut c.input.find_mouse,
            Field::MouseHighlighter => &mut c.input.mouse_highlighter,
            Field::Launcher => &mut c.taskbar.launcher,
            Field::LauncherBackground => &mut c.taskbar.launcher_background,
            Field::MediaSpotify => &mut c.island.media_sources.spotify,
            Field::MediaYouTubeMusic => &mut c.island.media_sources.youtube_music,
            Field::MediaYouTube => &mut c.island.media_sources.youtube,
            Field::MediaWeb => &mut c.island.media_sources.web,
            Field::MediaApps => &mut c.island.media_sources.apps,
            Field::Animations => &mut c.appearance.animations,
            Field::ClipboardHistory => &mut c.clipboard.history,
            Field::HistoryImages => &mut c.clipboard.history_images,
            Field::FollowOutput => &mut c.audio.follow_new_output,
            Field::CommandBar => &mut c.tools.command_bar,
            Field::Processes => &mut c.tools.processes,
            Field::Notes => &mut c.tools.notes,
            Field::Zones => &mut c.zones.enabled,
            Field::Peek => &mut c.clipboard.peek,
            Field::FileLocks => &mut c.tools.file_locks,
            Field::TimerFocus => &mut c.timer.focus_dnd,
            Field::LaptopBattery => &mut c.island.laptop_battery,
            Field::Lyrics => &mut c.island.lyrics,
            Field::Calendar => &mut c.calendar.enabled,
            Field::LyricsOnline => &mut c.island.lyrics_online,
            Field::IslandInCaptures => &mut c.island.in_captures,
            Field::CalendarCountdown => &mut c.calendar.countdown,
            Field::CalendarTimeLeft => &mut c.calendar.time_left,
            Field::DockEnabled => &mut c.dock.enabled,
            Field::DockRunning => &mut c.dock.show_running,
            Field::DockIndicators => &mut c.dock.indicators,
            Field::DockLabels => &mut c.dock.labels,
            Field::DockBounce => &mut c.dock.bounce,
            Field::DockAttention => &mut c.dock.attention,
            Field::DockPreviews => &mut c.dock.previews,
            Field::DockAllApps => &mut c.dock.all_apps,
            Field::DockDownloads => &mut c.dock.downloads,
            Field::DockBin => &mut c.dock.bin,
            Field::ControlCenter => &mut c.control_center.enabled,
            Field::Widgets => &mut c.widgets.enabled,
            Field::WidgetClock => &mut c.widgets.clock,
            Field::WidgetMonth => &mut c.widgets.month,
            Field::WidgetWeather => &mut c.widgets.weather,
            Field::WidgetFahrenheit => &mut c.widgets.fahrenheit,
            Field::WidgetSystem => &mut c.widgets.system,
            Field::WidgetBatteries => &mut c.widgets.batteries,
            Field::WidgetAgenda => &mut c.widgets.agenda,
            Field::Capture => &mut c.tools.capture,
            Field::TextActions => &mut c.tools.text_actions,
            Field::RestoreWindows => &mut c.zones.restore_windows,
            Field::AltDrag => &mut c.input.alt_drag,
            Field::AppWindows => &mut c.input.app_windows,
            Field::ShortcutSheet => &mut c.input.shortcut_sheet,
            Field::ShareToPhone => &mut c.tools.share_phone,
            Field::BulkRename => &mut c.tools.bulk_rename,
            Field::Automations => &mut c.automations.enabled,
            Field::Functions => &mut c.functions.enabled,
            Field::Downloads => &mut c.island.downloads,
            Field::MonitorControl => &mut c.monitors.enabled,
            Field::PinCapture => &mut c.tools.pin_capture,
            Field::EditCapture => &mut c.tools.edit_capture,
            Field::SearchApps => &mut c.tools.search_apps,
            Field::SearchFiles => &mut c.tools.search_files,
            Field::SearchMath => &mut c.tools.search_math,
            Field::SearchMoney => &mut c.tools.search_money,
            Field::Reminders => &mut c.tools.reminders,
            Field::ConvertImages => &mut c.tools.convert_images,
            Field::Menu(item) => return item.show(c, value),
            Field::TidyDownloads => &mut c.tools.tidy_downloads,
            Field::EjectUsb => &mut c.tools.eject_usb,
            Field::AppTime => &mut c.tools.app_time,
            Field::BluetoothAudio => &mut c.audio.bluetooth,
            Field::Notifications => &mut c.island.notifications,
            Field::NotificationCodes => &mut c.island.notification_codes,
            Field::VirtualDesktops => &mut c.desktops.enabled,
            Field::AgentAlerts => &mut c.island.agent_alerts,
        };
        *slot = value;
    }

    /// Options that depend on another one are disabled when that one is off. The
    /// installable feature it belongs to (if it is removed, it isn't shown).
    pub(crate) fn module(self) -> Option<Module> {
        use Field::*;
        Some(match self {
            KeepAwake | KeepDisplay => Module::KeepAwake,
            PastePlain => Module::PastePlain,
            TextTools => Module::TextTools,
            QuitApp | QuitHold => Module::QuitApp,
            PinWindow => Module::PinWindow,
            IslandEnabled | IslandMedia | IslandVolume | IslandScroll | IslandLockKeys | IslandPrivacy | IslandDevices | IslandHideIdle | IslandRevealHover | NoticePill
            | IslandFullscreen | IslandMusicBars | IslandBattery | MediaSpotify | MediaYouTubeMusic | MediaYouTube | MediaWeb
            | MediaApps => Module::Island,
            RestClock | RestDate | RestCpu | RestGpu | RestMemory | RestDownload | RestUpload | RestBattery | RestAccessories | RestAiLimit | RestAiTokens => Module::Island,
            IslandShelf => Module::Shelf,
            HotCorners => Module::HotCorners,
            BarLook | BarHideLine | BarNormalMaximized => Module::TaskbarLook,
            MenuBar | MenuBarHideTaskbar | MenuBarTitle => Module::MenuBar,
            AutoTheme => Module::AutoTheme,
            Timer => Module::Timer,
            MuteMic => Module::MuteMic,
            SwitchOutput => Module::SwitchOutput,
            FollowOutput => Module::FollowOutput,
            CopyText => Module::CopyText,
            Snippets => Module::Snippets,
            NoAcceleration | FocusFollowsMouse | ClickFilter | KeyFilter => Module::MouseTweaks,
            CleanUrls => Module::CleanUrls,
            ClipboardHistory | HistoryImages => Module::ClipboardHistory,
            MonitorPanel => Module::SystemMonitor,
            QuickActions => Module::QuickActions,
            ColorPicker => Module::ColorPicker,
            ScreenRuler => Module::ScreenRuler,
            CropLock => Module::CropLock,
            QuickAccent => Module::QuickAccent,
            FindMouse => Module::FindMouse,
            MouseHighlighter => Module::Highlighter,
            CommandBar => Module::CommandBar,
            Processes => Module::Processes,
            Notes => Module::Notes,
            Zones => Module::Zones,
            Peek => Module::Peek,
            FileLocks => Module::FileLocks,
            TimerFocus => Module::Timer,
            LaptopBattery => Module::Island,
            Lyrics | LyricsOnline => Module::Lyrics,
            Calendar | CalendarCountdown | CalendarTimeLeft => Module::Calendar,
            IslandInCaptures => Module::Island,
            DockEnabled | DockRunning | DockIndicators | DockLabels | DockBounce | DockAttention | DockPreviews | DockAllApps | DockDownloads | DockBin => Module::Dock,
            ControlCenter => Module::ControlCenter,
            Widgets | WidgetClock | WidgetMonth | WidgetWeather | WidgetFahrenheit | WidgetSystem | WidgetBatteries | WidgetAgenda => Module::Widgets,
            Capture => Module::Capture,
            TextActions => Module::TextActions,
            RestoreWindows => Module::RestoreWindows,
            AltDrag => Module::AltDrag,
            AppWindows => Module::AppWindows,
            ShortcutSheet => Module::ShortcutSheet,
            ShareToPhone => Module::ShareToPhone,
            BulkRename => Module::BulkRename,
            Automations => Module::Automations,
            Functions => Module::Functions,
            Downloads => Module::Downloads,
            MonitorControl => Module::MonitorControl,
            PinCapture => Module::PinCapture,
            EditCapture => Module::Capture,
            SearchApps => Module::CommandBar,
            SearchFiles => Module::CommandBar,
            SearchMath | SearchMoney => Module::CommandBar,
            Reminders => Module::Reminders,
            ConvertImages => Module::ConvertImages,
            TidyDownloads => Module::TidyDownloads,
            EjectUsb => Module::EjectUsb,
            AppTime => Module::AppTime,
            BluetoothAudio => Module::BluetoothAudio,
            Notifications => Module::Notifications,
            NotificationCodes => Module::Notifications,
            VirtualDesktops => Module::VirtualDesktops,
            AgentAlerts => Module::Island,
            // Putting one in the menu adds its feature: they are always shown.
            Menu(_) => return None,
            Autostart | Launcher | LauncherBackground | Animations => return None,
        })
    }

    /// Visible: its feature is installed (and, if it belongs to the island, the
    /// island too).
    pub(crate) fn installed(self, c: &Config) -> bool {
        let island_part = matches!(self, Field::IslandShelf | Field::Downloads);
        self.module().is_none_or(|m| c.installed(m)) && (!island_part || c.installed(Module::Island))
    }

    pub(crate) fn enabled(self, c: &Config) -> bool {
        match self {
            Field::KeepDisplay => c.keep_awake.enabled,
            Field::IslandVolume | Field::IslandLockKeys | Field::IslandPrivacy | Field::IslandDevices | Field::IslandBattery => {
                c.island.notices_on()
            }
            Field::NoticePill => !c.island.enabled,
            Field::IslandMedia
            | Field::IslandScroll
            | Field::IslandShelf
            | Field::IslandHideIdle
            | Field::IslandFullscreen
            | Field::IslandMusicBars
            | Field::RestClock
            | Field::RestDate
            | Field::RestCpu
            | Field::RestGpu
            | Field::RestMemory
            | Field::RestDownload
            | Field::RestUpload
            | Field::RestBattery
            | Field::RestAccessories
            | Field::RestAiLimit
            | Field::RestAiTokens => c.island.enabled,
            Field::QuitHold => c.quit_app.enabled,
            Field::EditCapture => c.tools.capture,
            Field::HistoryImages => c.clipboard.history,
            Field::IslandRevealHover => c.island.enabled && c.island.hide_when_idle,
            Field::Downloads | Field::LaptopBattery | Field::Notifications | Field::AgentAlerts => c.island.notices_on(),
            Field::NotificationCodes => c.island.notices_on() && c.island.notifications,
            Field::SearchApps | Field::SearchFiles | Field::SearchMath | Field::SearchMoney => c.tools.command_bar,
            Field::Lyrics => c.island.enabled && c.island.show_media,
            Field::Calendar => c.island.enabled || c.widgets.enabled,
            Field::LyricsOnline => c.island.enabled && c.island.show_media && c.island.lyrics,
            Field::IslandInCaptures => c.island.enabled || c.island.notice_pill,
            Field::CalendarCountdown | Field::CalendarTimeLeft => c.island.enabled && c.calendar.enabled,
            Field::LauncherBackground => c.taskbar.launcher,
            Field::BarHideLine | Field::BarNormalMaximized => c.bar.enabled,
            Field::MenuBarHideTaskbar => c.menu_bar.enabled && c.dock.enabled,
            Field::MenuBarTitle => c.menu_bar.enabled,
            Field::DockRunning | Field::DockIndicators | Field::DockLabels | Field::DockBounce | Field::DockAttention => c.dock.enabled,
            Field::DockPreviews | Field::DockAllApps | Field::DockDownloads | Field::DockBin => c.dock.enabled,
            Field::WidgetFahrenheit => c.widgets.enabled && c.widgets.weather,
            Field::WidgetClock | Field::WidgetMonth | Field::WidgetWeather | Field::WidgetSystem | Field::WidgetBatteries | Field::WidgetAgenda => c.widgets.enabled,
            Field::MediaSpotify | Field::MediaYouTubeMusic | Field::MediaYouTube | Field::MediaWeb | Field::MediaApps => {
                c.island.enabled && c.island.show_media
            }
            _ => true,
        }
    }
}

/// Rows with a value chosen from a list (drop-down menu).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    AwakeFor,
    Corner(Corner),
    ThemeMode,
    /// Length of the timer (or pomodoro).
    TimerFor,
    /// How long the cleaning mode lasts.
    CleaningFor,
    /// Icon and color of the taskbar button.
    LauncherIcon,
    LauncherColor,
    /// Which part of the taskbar the button goes in.
    LauncherPlace,
    /// Side of the button relative to the island in the taskbar.
    LauncherSide,
    /// Where the alert pill comes out.
    PillPosition,
    /// What the island shows at rest, how it opens and which display it goes on.
    IslandOpen,
    IslandDisplay,
    /// Where the Dock goes and when it hides.
    DockPosition,
    DockHide,
    /// How windows go into the Dock.
    DockMinimize,
    /// Side of the desktop the widgets are on.
    WidgetSide,
    /// Mode and accent color of Kyse's windows.
    UiTheme,
    Accent,
    /// Format of the copied color.
    ColorFormat,
    /// How the screen is split into zones.
    ZoneLayout,
    /// Which display the zones are adjusted for. It isn't configuration.
    ZoneScreen,
    /// Preview key.
    PeekKey,
    /// Look and color of the taskbar.
    BarStyle,
    BarColor,
    Language,
    /// Which display is adjusted in Taskbar. It isn't configuration.
    BarScreen,
    /// The current profile (or none). The app changes it, not the configuration.
    Profile,
    /// What a side button of the mouse does (`true`: the forward one).
    MouseButton(bool),
    CopilotKey,
    /// What to do with new versions of Kyse.
    SelfUpdate,
    /// The keys that, with a number, go to a desktop.
    DesktopKeys,
    /// A number from a list (seconds, percentage…).
    Num(Num),
}

/// Numeric settings chosen from a list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Num {
    NoticeSeconds,
    VolumeStep,
    BatteryThreshold,
    CornerDelay,
    QuitHold,
    FocusDelay,
    ClickFilter,
    KeyFilter,
    HistorySize,
    ZoneGap,
    RemindMinutes,
}

/// A value chosen with a slider in Settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slider {
    IslandRoundness,
    DockSize,
    DockMagnification,
    DockOpacity,
    BarOpacity,
}

impl Slider {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Slider::IslandRoundness => t!("Corner rounding"),
            Slider::DockSize => t!("Icon size"),
            Slider::DockMagnification => t!("Magnification"),
            Slider::DockOpacity => t!("Background opacity"),
            Slider::BarOpacity => t!("Color strength"),
        }
    }

    pub(crate) fn sub(self) -> &'static str {
        match self {
            Slider::IslandRoundness => t!("From pill to almost square. The island changes as you drag"),
            Slider::DockSize => t!("At rest. If they don't fit, they shrink by themselves"),
            Slider::DockMagnification => t!("How much they grow under the mouse. At 0%, not at all"),
            Slider::DockOpacity => t!("From fully transparent to solid"),
            Slider::BarOpacity => t!("At 0% you barely notice it; at 100%, solid color"),
        }
    }

    /// Minimum, maximum and step (the one the arrows use and it is rounded to).
    pub(crate) fn range(self) -> (u32, u32, u32) {
        match self {
            Slider::IslandRoundness => (0, 100, 5),
            Slider::DockSize => (32, 96, 4),
            Slider::DockMagnification | Slider::DockOpacity | Slider::BarOpacity => (0, 100, 5),
        }
    }

    pub(crate) fn get(self, c: &Config) -> u32 {
        let (min, max, _) = self.range();
        match self {
            Slider::IslandRoundness => c.island.roundness.clamp(min, max),
            Slider::DockSize => c.dock.icon_size.clamp(min, max),
            Slider::DockMagnification => c.dock.magnification.clamp(min, max),
            Slider::DockOpacity => c.dock.opacity.clamp(min, max),
            Slider::BarOpacity => bar_face(c).opacity.clamp(min, max),
        }
    }

    pub(crate) fn set(self, c: &mut Config, v: u32) {
        let (min, max, _) = self.range();
        match self {
            Slider::IslandRoundness => c.island.roundness = v.clamp(min, max),
            Slider::DockSize => c.dock.icon_size = v.clamp(min, max),
            Slider::DockMagnification => c.dock.magnification = v.clamp(min, max),
            Slider::DockOpacity => c.dock.opacity = v.clamp(min, max),
            Slider::BarOpacity => set_bar_face(c, |f| f.opacity = v.clamp(min, max)),
        }
    }

    pub(crate) fn format(self, v: u32) -> String {
        match self {
            Slider::IslandRoundness | Slider::DockMagnification | Slider::DockOpacity | Slider::BarOpacity => percent(v),
            Slider::DockSize => format!("{v} px"),
        }
    }

    pub(crate) fn enabled(self, c: &Config) -> bool {
        match self {
            Slider::IslandRoundness => c.island.enabled,
            Slider::DockSize | Slider::DockMagnification | Slider::DockOpacity => c.dock.enabled,
            Slider::BarOpacity => c.bar.enabled && bar_face(c).style != BarStyle::Clear,
        }
    }

    /// It has a preview above the bar.
    pub(crate) fn has_preview(self) -> bool {
        matches!(self, Slider::IslandRoundness | Slider::DockSize)
    }

    /// The feature it belongs to.
    pub(crate) fn module(self) -> Module {
        match self {
            Slider::IslandRoundness => Module::Island,
            Slider::DockSize | Slider::DockMagnification | Slider::DockOpacity => Module::Dock,
            Slider::BarOpacity => Module::TaskbarLook,
        }
    }

    /// The value at the fraction `t` (0–1) of the track, rounded to the step.
    pub(crate) fn at(self, t: f32) -> u32 {
        let (min, max, step) = self.range();
        let raw = min as f32 + (max - min) as f32 * t.clamp(0.0, 1.0);
        ((raw / step as f32).round() as u32 * step).clamp(min, max)
    }

    /// One step more (`true`) or less.
    pub(crate) fn stepped(self, c: &Config, up: bool) -> u32 {
        let (min, max, step) = self.range();
        let v = self.get(c);
        if up { (v + step).min(max) } else { v.saturating_sub(step).max(min) }
    }
}

#[cfg(test)]
mod slider_tests {
    use super::*;

    #[test]
    fn slider_snaps_and_steps() {
        let s = Slider::IslandRoundness;
        assert_eq!(s.at(0.0), 0);
        assert_eq!(s.at(1.0), 100);
        assert_eq!(s.at(0.52), 50);
        assert_eq!(s.at(-3.0), 0);
        let mut c = Config::default();
        assert_eq!(s.get(&c), 100, "by default, a pill");
        assert_eq!(s.stepped(&c, true), 100);
        assert_eq!(s.stepped(&c, false), 95);
        s.set(&mut c, 400);
        assert_eq!(s.get(&c), 100);
        // 100 % is the usual shape; 0 % almost square but not pointed.
        assert_eq!(crate::island::corner_radius(34.0, 100), 17.0);
        assert_eq!(crate::island::corner_radius(80.0, 100), 26.0);
        assert_eq!(crate::island::corner_radius(80.0, 0), 3.0);
    }
}

impl Num {
    fn label(self) -> &'static str {
        match self {
            Num::NoticeSeconds => t!("Alert duration"),
            Num::VolumeStep => t!("Scroll wheel volume step"),
            Num::BatteryThreshold => t!("Alert below"),
            Num::CornerDelay => t!("Wait in the corner"),
            Num::QuitHold => t!("How long to hold"),
            Num::FocusDelay => t!("Wait before activating"),
            Num::ClickFilter => t!("Ignore clicks closer than"),
            Num::KeyFilter => t!("Ignore repeats closer than"),
            Num::HistorySize => t!("How many it keeps"),
            Num::ZoneGap => t!("Gap between zones"),
            Num::RemindMinutes => t!("Remind me|before a meeting"),
        }
    }

    fn values(self) -> &'static [u32] {
        match self {
            Num::NoticeSeconds => &[2, 3, 5, 8],
            Num::VolumeStep => &[1, 2, 5, 10],
            Num::BatteryThreshold => &[10, 15, 20, 30],
            Num::CornerDelay => &[0, 150, 300, 600, 1000],
            Num::QuitHold => &[400, 700, 1200],
            Num::FocusDelay => &[100, 250, 500, 1000],
            Num::ClickFilter => &[30, 60, 100, 150],
            Num::KeyFilter => &[30, 50, 80, 120],
            Num::HistorySize => &[25, 50, 100, 200],
            Num::ZoneGap => &[0, 4, 8, 16, 24],
            Num::RemindMinutes => &[0, 1, 5, 10, 15],
        }
    }

    fn format(self, v: u32) -> String {
        match self {
            Num::NoticeSeconds => tf!("{v} s"),
            Num::VolumeStep | Num::BatteryThreshold => percent(v),
            Num::CornerDelay if v == 0 => t!("None").into(),
            Num::CornerDelay | Num::QuitHold | Num::FocusDelay | Num::ClickFilter | Num::KeyFilter => {
                if v >= 1000 && v.is_multiple_of(1000) {
                    tf!("{} s", v / 1000)
                } else if v >= 1000 {
                    tf!("{} s", kyse_core::i18n::decimal(v as f64 / 1000.0, 1))
                } else {
                    tf!("{v} ms")
                }
            }
            Num::HistorySize => tf!("{v} items"),
            Num::ZoneGap if v == 0 => t!("None").into(),
            Num::ZoneGap => format!("{v} px"),
            Num::RemindMinutes if v == 0 => t!("When it starts").into(),
            Num::RemindMinutes => tf!("{v} min before"),
        }
    }

    fn get(self, c: &Config) -> u32 {
        match self {
            Num::NoticeSeconds => c.island.notice_seconds,
            Num::VolumeStep => c.island.volume_step,
            Num::BatteryThreshold => c.island.battery_threshold,
            Num::CornerDelay => c.hot_corners.delay_ms,
            Num::QuitHold => c.quit_app.hold_ms,
            Num::FocusDelay => c.input.focus_delay_ms,
            Num::ClickFilter => c.input.click_filter_ms,
            Num::KeyFilter => c.input.key_filter_ms,
            Num::HistorySize => c.clipboard.history_size,
            Num::ZoneGap => c.zones.gap,
            Num::RemindMinutes => c.calendar.remind_minutes,
        }
    }

    fn set(self, c: &mut Config, v: u32) {
        let slot = match self {
            Num::NoticeSeconds => &mut c.island.notice_seconds,
            Num::VolumeStep => &mut c.island.volume_step,
            Num::BatteryThreshold => &mut c.island.battery_threshold,
            Num::CornerDelay => &mut c.hot_corners.delay_ms,
            Num::QuitHold => &mut c.quit_app.hold_ms,
            Num::FocusDelay => &mut c.input.focus_delay_ms,
            Num::ClickFilter => &mut c.input.click_filter_ms,
            Num::KeyFilter => &mut c.input.key_filter_ms,
            Num::HistorySize => &mut c.clipboard.history_size,
            Num::ZoneGap => &mut c.zones.gap,
            Num::RemindMinutes => &mut c.calendar.remind_minutes,
        };
        *slot = v;
    }

    fn enabled(self, c: &Config) -> bool {
        match self {
            Num::NoticeSeconds => c.island.notices_on(),
            Num::VolumeStep => c.island.enabled && c.island.scroll_volume,
            Num::BatteryThreshold => c.island.notices_on() && c.island.battery_alerts,
            Num::CornerDelay => c.hot_corners.enabled,
            Num::QuitHold => c.quit_app.enabled && c.quit_app.hold,
            Num::FocusDelay => c.input.focus_follows_mouse,
            Num::ClickFilter => c.input.click_filter,
            Num::KeyFilter => c.input.key_filter,
            Num::HistorySize => c.clipboard.history,
            Num::ZoneGap => c.zones.enabled,
            Num::RemindMinutes => c.calendar.enabled && c.island.enabled,
        }
    }

    /// The option closest to what is saved (in case it was edited by hand).
    fn index(self, c: &Config) -> usize {
        let v = self.get(c);
        let values = self.values();
        (0..values.len()).min_by_key(|&i| values[i].abs_diff(v)).unwrap_or(0)
    }
}

impl Choice {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Choice::AwakeFor => t!("Duration"),
            Choice::Corner(corner) => corner.label(),
            Choice::ThemeMode => t!("When it changes"),
            Choice::TimerFor => t!("Timer duration"),
            Choice::CleaningFor => t!("Cleaning duration"),
            Choice::LauncherIcon => t!("Icon"),
            Choice::LauncherPlace => t!("Button position"),
            Choice::LauncherSide => t!("With the island in the taskbar"),
            Choice::PillPosition => t!("Pill position"),
            Choice::IslandOpen => t!("How it opens"),
            Choice::IslandDisplay => t!("Screen"),
            Choice::DockPosition => t!("Position on the screen"),
            Choice::DockHide => t!("Auto-hide"),
            Choice::DockMinimize => t!("Effect when minimizing"),
            Choice::WidgetSide => t!("Side of the screen"),
            Choice::UiTheme => t!("Mode"),
            Choice::Accent => t!("Accent color"),
            Choice::LauncherColor => t!("Icon color"),
            Choice::ColorFormat => t!("Color format"),
            Choice::ZoneLayout => t!("Zones"),
            Choice::ZoneScreen => t!("Screen"),
            Choice::PeekKey => t!("Key"),
            Choice::BarStyle => t!("Look"),
            Choice::BarColor => t!("Color"),
            Choice::BarScreen => t!("Screen"),
            Choice::Language => t!("Language"),
            Choice::Profile => t!("Profile"),
            Choice::MouseButton(false) => t!("Back button"),
            Choice::MouseButton(true) => t!("Forward button"),
            Choice::CopilotKey => t!("Copilot key"),
            Choice::SelfUpdate => t!("New versions of Kyse"),
            Choice::DesktopKeys => t!("Keys"),
            Choice::Num(n) => n.label(),
        }
    }

    pub(crate) fn options(self, c: &Config) -> Vec<String> {
        match self {
            Choice::AwakeFor => AWAKE_DURATIONS.iter().map(|&m| awake_duration_label(m)).collect(),
            Choice::Corner(_) => CornerAction::ALL.iter().map(|a| a.label().to_string()).collect(),
            Choice::ThemeMode => {
                vec![t!("With the sun").into(), tf!("At {} and {}", c.auto_theme.light_at, c.auto_theme.dark_at)]
            }
            Choice::TimerFor => TIMER_PRESETS.iter().map(|&m| timer_label(m, &c.timer)).collect(),
            Choice::CleaningFor => CLEANING_DURATIONS.iter().map(|&s| cleaning_label(s)).collect(),
            Choice::LauncherIcon => LauncherIcon::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::LauncherPlace => LauncherPlace::ALL.iter().map(|p| p.label().to_string()).collect(),
            Choice::LauncherSide => LauncherSide::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::PillPosition => PillPosition::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::IslandOpen => IslandOpen::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::IslandDisplay => IslandDisplay::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::DockPosition => DockPosition::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::DockHide => DockHide::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::DockMinimize => MinimizeEffect::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::WidgetSide => WidgetSide::ALL.iter().map(|i| i.label().to_string()).collect(),
            Choice::UiTheme => UiTheme::ALL.iter().map(|t| t.label().to_string()).collect(),
            Choice::Accent => AccentColor::ALL
                .iter()
                .map(|a| match a {
                    // A color theme brings its own.
                    AccentColor::Windows if c.appearance.theme.colors().is_some() => t!("The theme's own").to_string(),
                    a => a.label().to_string(),
                })
                .collect(),
            Choice::LauncherColor => LauncherColor::ALL.iter().map(|c| c.label().to_string()).collect(),
            Choice::ColorFormat => ColorFormat::ALL.iter().map(|f| f.label().to_string()).collect(),
            // The drawn ones, once there are some.
            Choice::ZoneLayout => ZoneLayout::ALL.iter().chain(zone_layout(c).1.then_some(&ZoneLayout::Own)).map(|z| z.label().to_string()).collect(),
            Choice::ZoneScreen => screen_names(zone_screens(c)),
            Choice::PeekKey => PeekKey::ALL.iter().map(|k| k.label().to_string()).collect(),
            Choice::BarStyle => BarStyle::ALL.iter().map(|b| b.label().to_string()).collect(),
            Choice::BarColor => LauncherColor::ALL.iter().map(|c| c.label().to_string()).collect(),
            Choice::Language => Language::ALL.iter().map(|l| l.label().to_string()).collect(),
            Choice::BarScreen => screen_names(bar_screens(c)),
            Choice::Profile => std::iter::once(t!("None|profile").to_string()).chain(c.profiles.list.iter().map(|p| p.name.clone())).collect(),
            Choice::SelfUpdate => SelfUpdate::ALL.iter().map(|a| a.label().to_string()).collect(),
            Choice::CopilotKey => CopilotKey::ALL.iter().map(|a| a.label().to_string()).collect(),
            Choice::MouseButton(_) => ButtonAction::ALL.iter().map(|a| a.label().to_string()).collect(),
            Choice::DesktopKeys => DesktopKeys::ALL.iter().map(|k| k.label().to_string()).collect(),
            Choice::Num(n) => n.values().iter().map(|&v| n.format(v)).collect(),
        }
    }

    pub(crate) fn selected(self, c: &Config) -> usize {
        match self {
            Choice::AwakeFor => AWAKE_DURATIONS.iter().position(|&m| m == c.keep_awake.duration_minutes).unwrap_or(0),
            Choice::Corner(corner) => CornerAction::ALL.iter().position(|&a| a == c.hot_corners.get(corner)).unwrap_or(0),
            Choice::ThemeMode => usize::from(!c.auto_theme.follow_sun),
            Choice::TimerFor => TIMER_PRESETS.iter().position(|&m| m == c.timer.minutes).unwrap_or(3),
            Choice::CleaningFor => CLEANING_DURATIONS.iter().position(|&s| s == c.tools.cleaning_seconds).unwrap_or(1),
            Choice::LauncherIcon => LauncherIcon::ALL.iter().position(|&i| i == c.taskbar.launcher_icon).unwrap_or(0),
            Choice::LauncherPlace => LauncherPlace::ALL.iter().position(|&p| p == c.taskbar.launcher_place).unwrap_or(0),
            Choice::LauncherSide => LauncherSide::ALL.iter().position(|&i| i == c.taskbar.launcher_side).unwrap_or(0),
            Choice::PillPosition => PillPosition::ALL.iter().position(|&i| i == c.island.notice_pill_position).unwrap_or(1),
            Choice::IslandOpen => IslandOpen::ALL.iter().position(|&i| i == c.island.open_on).unwrap_or(0),
            Choice::IslandDisplay => IslandDisplay::ALL.iter().position(|&i| i == c.island.display).unwrap_or(0),
            Choice::DockPosition => DockPosition::ALL.iter().position(|&i| i == c.dock.position).unwrap_or(0),
            Choice::DockHide => DockHide::ALL.iter().position(|&i| i == c.dock.hide).unwrap_or(0),
            Choice::DockMinimize => MinimizeEffect::ALL.iter().position(|&i| i == c.dock.minimize).unwrap_or(0),
            Choice::WidgetSide => WidgetSide::ALL.iter().position(|&i| i == c.widgets.side).unwrap_or(0),
            Choice::UiTheme => UiTheme::ALL.iter().position(|&t| t == c.appearance.theme).unwrap_or(0),
            Choice::Accent => AccentColor::ALL.iter().position(|&a| a == c.appearance.accent).unwrap_or(0),
            Choice::LauncherColor => LauncherColor::ALL.iter().position(|&k| k == c.taskbar.launcher_color).unwrap_or(0),
            Choice::ColorFormat => ColorFormat::ALL.iter().position(|&f| f == c.tools.color_format).unwrap_or(0),
            Choice::ZoneLayout => match zone_layout(c) {
                (ZoneLayout::Own, true) => ZoneLayout::ALL.len(),
                (layout, _) => ZoneLayout::ALL.iter().position(|&z| z == layout).unwrap_or(0),
            },
            Choice::ZoneScreen => zone_screen(c).and_then(|s| zone_screens(c).iter().position(|b| *b == s)).map_or(0, |i| i + 1),
            Choice::PeekKey => PeekKey::ALL.iter().position(|&k| k == c.clipboard.peek_key).unwrap_or(0),
            Choice::BarStyle => BarStyle::ALL.iter().position(|&b| b == bar_face(c).style).unwrap_or(0),
            Choice::BarColor => LauncherColor::ALL.iter().position(|&k| k == bar_face(c).color).unwrap_or(0),
            Choice::Language => Language::ALL.iter().position(|&l| l == c.language).unwrap_or(0),
            Choice::BarScreen => bar_screen(c).and_then(|s| bar_screens(c).iter().position(|b| *b == s)).map_or(0, |i| i + 1),
            Choice::Profile => active_profile(c).map_or(0, |i| i + 1),
            Choice::SelfUpdate => SelfUpdate::ALL.iter().position(|&a| a == c.updates).unwrap_or(0),
            Choice::CopilotKey => CopilotKey::ALL.iter().position(|&a| a == c.input.copilot_key).unwrap_or(0),
            Choice::MouseButton(forward) => {
                let action = if forward { c.input.forward_button } else { c.input.back_button };
                ButtonAction::ALL.iter().position(|&a| a == action).unwrap_or(0)
            }
            Choice::DesktopKeys => DesktopKeys::ALL.iter().position(|&k| k == c.desktops.keys).unwrap_or(0),
            Choice::Num(n) => n.index(c),
        }
    }

    pub(crate) fn value(self, c: &Config) -> String {
        self.options(c).swap_remove(self.selected(c))
    }

    pub(crate) fn enabled(self, c: &Config) -> bool {
        match self {
            Choice::AwakeFor | Choice::TimerFor | Choice::CleaningFor | Choice::Profile | Choice::Language => true,
            Choice::Corner(_) => c.hot_corners.enabled,
            Choice::ThemeMode => c.auto_theme.enabled,
            Choice::LauncherIcon | Choice::LauncherColor | Choice::LauncherPlace => c.taskbar.launcher,
            Choice::PillPosition => !c.island.enabled && c.island.notice_pill,
            Choice::IslandOpen => c.island.enabled,
            Choice::IslandDisplay => c.island.enabled && c.island.position != kyse_core::IslandPosition::TaskbarLeft,
            Choice::DockPosition | Choice::DockHide | Choice::DockMinimize => c.dock.enabled,
            Choice::WidgetSide => c.widgets.enabled,
            Choice::LauncherSide => {
                crate::launcher::at_start(c) && c.island.enabled && c.island.position == kyse_core::IslandPosition::TaskbarLeft
            }
            Choice::UiTheme | Choice::Accent => true,
            Choice::ColorFormat => c.tools.color_picker,
            Choice::ZoneLayout | Choice::ZoneScreen => c.zones.enabled,
            Choice::PeekKey => c.clipboard.peek,
            Choice::BarStyle | Choice::BarScreen => c.bar.enabled,
            Choice::BarColor => c.bar.enabled && bar_face(c).style != BarStyle::Clear,
            Choice::MouseButton(_) | Choice::CopilotKey | Choice::SelfUpdate => true,
            Choice::DesktopKeys => c.desktops.enabled,
            Choice::Num(n) => n.enabled(c),
        }
    }

    /// An option's color sample (background and color), if the ones in this list
    /// have it.
    pub(crate) fn sample(self, index: usize, c: &Config) -> Option<(crate::gfx::Color, crate::gfx::Color)> {
        match self {
            Choice::UiTheme => UiTheme::ALL.get(index).map(|&t| Palette::preview(t, AccentColor::Windows)),
            Choice::Accent => AccentColor::ALL.get(index).map(|&a| Palette::preview(c.appearance.theme, a)),
            _ => None,
        }
    }

    /// Chooses option `index` of [`Choice::options`].
    pub fn choose(self, c: &mut Config, index: usize) {
        match self {
            Choice::AwakeFor => c.keep_awake.duration_minutes = AWAKE_DURATIONS[index.min(AWAKE_DURATIONS.len() - 1)],
            Choice::Corner(corner) => c.hot_corners.set(corner, CornerAction::ALL[index.min(CornerAction::ALL.len() - 1)]),
            Choice::ThemeMode => c.auto_theme.follow_sun = index == 0,
            Choice::TimerFor => c.timer.minutes = TIMER_PRESETS[index.min(TIMER_PRESETS.len() - 1)],
            Choice::CleaningFor => c.tools.cleaning_seconds = CLEANING_DURATIONS[index.min(CLEANING_DURATIONS.len() - 1)],
            Choice::LauncherIcon => c.taskbar.launcher_icon = LauncherIcon::ALL[index.min(LauncherIcon::ALL.len() - 1)],
            Choice::LauncherPlace => c.taskbar.launcher_place = LauncherPlace::ALL[index.min(LauncherPlace::ALL.len() - 1)],
            Choice::LauncherSide => c.taskbar.launcher_side = LauncherSide::ALL[index.min(LauncherSide::ALL.len() - 1)],
            Choice::PillPosition => c.island.notice_pill_position = PillPosition::ALL[index.min(PillPosition::ALL.len() - 1)],
            Choice::IslandOpen => c.island.open_on = IslandOpen::ALL[index.min(IslandOpen::ALL.len() - 1)],
            Choice::IslandDisplay => c.island.display = IslandDisplay::ALL[index.min(IslandDisplay::ALL.len() - 1)],
            Choice::DockPosition => c.dock.position = DockPosition::ALL[index.min(DockPosition::ALL.len() - 1)],
            Choice::DockHide => c.dock.hide = DockHide::ALL[index.min(DockHide::ALL.len() - 1)],
            Choice::DockMinimize => c.dock.minimize = MinimizeEffect::ALL[index.min(MinimizeEffect::ALL.len() - 1)],
            Choice::WidgetSide => c.widgets.side = WidgetSide::ALL[index.min(WidgetSide::ALL.len() - 1)],
            Choice::UiTheme => c.appearance.theme = UiTheme::ALL[index.min(UiTheme::ALL.len() - 1)],
            Choice::Accent => c.appearance.accent = AccentColor::ALL[index.min(AccentColor::ALL.len() - 1)],
            Choice::LauncherColor => c.taskbar.launcher_color = LauncherColor::ALL[index.min(LauncherColor::ALL.len() - 1)],
            Choice::ColorFormat => c.tools.color_format = ColorFormat::ALL[index.min(ColorFormat::ALL.len() - 1)],
            Choice::ZoneLayout => set_zone_layout(c, ZoneLayout::ALL.get(index).copied().unwrap_or(ZoneLayout::Own)),
            Choice::ZoneScreen => pick_zone_screen(c, index),
            Choice::PeekKey => c.clipboard.peek_key = PeekKey::ALL[index.min(PeekKey::ALL.len() - 1)],
            Choice::BarStyle => set_bar_face(c, |f| f.style = BarStyle::ALL[index.min(BarStyle::ALL.len() - 1)]),
            Choice::BarColor => set_bar_face(c, |f| f.color = LauncherColor::ALL[index.min(LauncherColor::ALL.len() - 1)]),
            Choice::BarScreen => pick_bar_screen(c, index),
            Choice::Language => c.set_language(Language::ALL[index.min(Language::ALL.len() - 1)]),
            Choice::Profile => c.profiles.active = index.checked_sub(1).and_then(|i| c.profiles.list.get(i)).map(|p| p.name.clone()).unwrap_or_default(),
            Choice::SelfUpdate => c.updates = SelfUpdate::ALL[index.min(SelfUpdate::ALL.len() - 1)],
            Choice::CopilotKey => c.input.copilot_key = CopilotKey::ALL[index.min(CopilotKey::ALL.len() - 1)],
            Choice::MouseButton(forward) => {
                let slot = if forward { &mut c.input.forward_button } else { &mut c.input.back_button };
                *slot = ButtonAction::ALL[index.min(ButtonAction::ALL.len() - 1)];
            }
            Choice::DesktopKeys => c.desktops.keys = DesktopKeys::ALL[index.min(DesktopKeys::ALL.len() - 1)],
            Choice::Num(n) => {
                let values = n.values();
                n.set(c, values[index.min(values.len() - 1)]);
            }
        }
    }

    /// The installable feature it belongs to (if it is removed, it isn't shown).
    pub(crate) fn module(self) -> Option<Module> {
        Some(match self {
            Choice::AwakeFor => Module::KeepAwake,
            Choice::Corner(_) => Module::HotCorners,
            Choice::ThemeMode => Module::AutoTheme,
            Choice::TimerFor => Module::Timer,
            Choice::CleaningFor => Module::Cleaning,
            Choice::ColorFormat => Module::ColorPicker,
            Choice::ZoneLayout | Choice::ZoneScreen | Choice::Num(Num::ZoneGap) => Module::Zones,
            Choice::PeekKey => Module::Peek,
            Choice::BarStyle | Choice::BarColor | Choice::BarScreen => Module::TaskbarLook,
            Choice::DockPosition | Choice::DockHide | Choice::DockMinimize => Module::Dock,
            Choice::WidgetSide => Module::Widgets,
            Choice::Profile => Module::Profiles,
            Choice::MouseButton(_) => Module::MouseButtons,
            Choice::CopilotKey => Module::CopilotKey,
            Choice::DesktopKeys => Module::VirtualDesktops,
            Choice::Num(Num::RemindMinutes) => Module::Calendar,
            Choice::Num(Num::NoticeSeconds | Num::VolumeStep | Num::BatteryThreshold) => Module::Island,
            Choice::Num(Num::CornerDelay) => Module::HotCorners,
            Choice::Num(Num::QuitHold) => Module::QuitApp,
            Choice::Num(Num::FocusDelay | Num::ClickFilter | Num::KeyFilter) => Module::MouseTweaks,
            Choice::Num(Num::HistorySize) => Module::ClipboardHistory,
            Choice::LauncherIcon | Choice::LauncherColor | Choice::LauncherPlace | Choice::SelfUpdate | Choice::UiTheme | Choice::Accent | Choice::Language => return None,
            Choice::LauncherSide | Choice::PillPosition | Choice::IslandOpen | Choice::IslandDisplay => {
                Module::Island
            }
        })
    }

    /// Next or previous option (← → on the row), wrapping around.
    pub fn step(self, c: &mut Config, forward: bool) {
        let n = self.options(c).len();
        let i = self.selected(c);
        self.choose(c, if forward { (i + 1) % n } else { (i + n - 1) % n });
    }
}

/// Quick panel categories: a row of icons at the top and only one in view. The
/// same, with more explanation, is in the Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    General,
    Island,
    Alerts,
    Shortcuts,
    Input,
    Desktop,
    Tools,
    Utilities,
}

impl Tab {
    pub const ALL: [Tab; 8] =
        [Tab::General, Tab::Island, Tab::Alerts, Tab::Shortcuts, Tab::Input, Tab::Desktop, Tab::Tools, Tab::Utilities];

    pub fn icon(self) -> char {
        match self {
            Tab::General => glyph::SUN,
            Tab::Island => glyph::ISLAND,
            Tab::Alerts => glyph::BELL,
            Tab::Shortcuts => glyph::KEYBOARD,
            Tab::Input => glyph::MOUSE,
            Tab::Desktop => glyph::DISPLAY,
            Tab::Tools => glyph::REPAIR,
            Tab::Utilities => glyph::COLOR,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tab::General => t!("General"),
            Tab::Island => "Dynamic Island",
            Tab::Alerts => t!("Alerts in the island"),
            Tab::Shortcuts => t!("Keyboard shortcuts"),
            Tab::Input => t!("Mouse and keyboard"),
            Tab::Desktop => t!("Desktop"),
            Tab::Tools => t!("Tools"),
            Tab::Utilities => t!("Utilities"),
        }
    }

    /// The name it is saved with.
    pub fn id(self) -> &'static str {
        match self {
            Tab::General => "general",
            Tab::Island => "island",
            Tab::Alerts => "alerts",
            Tab::Shortcuts => "shortcuts",
            Tab::Input => "input",
            Tab::Desktop => "desktop",
            Tab::Tools => "tools",
            Tab::Utilities => "utilities",
        }
    }

    /// The one next to it, among the visible ones.
    fn step(self, cfg: &Config, forward: bool) -> Tab {
        let tabs = shown_tabs(cfg);
        let n = tabs.len();
        let Some(i) = tabs.iter().position(|t| *t == self) else { return tabs.first().copied().unwrap_or(self) };
        tabs[if forward { (i + 1) % n } else { (i + n - 1) % n }]
    }
}

/// Installed switches (one per field), with their name and icon: the launcher's
/// "turn on/off" commands.
pub(crate) fn toggle_commands(cfg: &Config) -> Vec<(Field, char, &'static str)> {
    let mut out: Vec<(Field, char, &'static str)> = Vec::new();
    for tab in Tab::ALL {
        for row in tab_rows(cfg, tab) {
            if let Row::Toggle { field, icon, label, .. } = row {
                if !out.iter().any(|(f, ..)| *f == field) {
                    out.push((field, icon, label));
                }
            }
        }
    }
    out
}

/// The rows of a tab, without those of removed features (but with the ones that
/// were hidden).
fn tab_rows(cfg: &Config, tab: Tab) -> Vec<Row> {
    let mut rows = all_tab_rows(cfg, tab);
    rows.retain(|row| match row {
        Row::Toggle { field, .. } => field.installed(cfg),
        Row::Choice { choice, .. } => choice.module().is_none_or(|m| cfg.installed(m)),
        Row::Pinned(_) => cfg.installed(Module::PinWindow),
        Row::Stats => cfg.installed(Module::SystemMonitor),
        Row::Actions => cfg.installed(Module::QuickActions),
    });
    rows
}

/// Whether a row is shown. The monitor and the actions already had their own
/// switch.
pub(crate) fn row_shown(cfg: &Config, id: &str) -> bool {
    match id {
        STATS => cfg.tools.monitor_in_panel,
        ACTIONS => cfg.tools.quick_actions,
        _ => cfg.panel.rows.shows(id),
    }
}

/// The names of all the rows of a tab, in their default order.
pub(crate) fn row_ids(cfg: &Config, tab: Tab) -> Vec<&'static str> {
    all_tab_rows(cfg, tab).iter().map(Row::id).collect()
}

/// What is shown in a tab, in the chosen order.
fn shown_rows(cfg: &Config, tab: Tab) -> Vec<Row> {
    let mut rows = tab_rows(cfg, tab);
    rows.retain(|row| row_shown(cfg, row.id()) && (!matches!(row, Row::Actions) || !shown_actions(cfg).is_empty()));
    if !cfg.panel.rows.order.is_empty() {
        let order = cfg.panel.rows.sorted(&row_ids(cfg, tab), |id| id);
        rows.sort_by_key(|row| order.iter().position(|id| *id == row.id()));
    }
    rows
}

/// The visible tabs, in the chosen order; empty ones don't appear.
pub(crate) fn shown_tabs(cfg: &Config) -> Vec<Tab> {
    let mut tabs = cfg.panel.tabs.visible(&Tab::ALL, Tab::id);
    tabs.retain(|&tab| !shown_rows(cfg, tab).is_empty());
    tabs
}

pub(crate) fn shown_actions(cfg: &Config) -> Vec<QuickAction> {
    cfg.panel.actions.visible(&QuickAction::ALL, QuickAction::id)
}

/// How many installed rows a tab has, hidden or not.
pub(crate) fn installed_rows(cfg: &Config, tab: Tab) -> usize {
    tab_rows(cfg, tab).len()
}

/// The installed rows that were hidden, with their tab.
pub(crate) fn hidden_rows(cfg: &Config) -> Vec<(Tab, &'static str)> {
    Tab::ALL
        .into_iter()
        .flat_map(|tab| tab_rows(cfg, tab).into_iter().map(move |row| (tab, row.id())))
        .filter(|(_, id)| !row_shown(cfg, id))
        .collect()
}

/// A row's tab, with the row's name and icon.
pub(crate) fn row_info(cfg: &Config, id: &str) -> Option<(Tab, String, char)> {
    Tab::ALL.into_iter().find_map(|tab| {
        let row = all_tab_rows(cfg, tab).into_iter().find(|row| row.id() == id)?;
        let (label, icon) = match row {
            Row::Toggle { label, icon, .. } => (label.to_string(), icon),
            Row::Choice { choice, icon } => {
                // The ones that go under another don't show an icon in the tab.
                let own = icon.unwrap_or(match choice {
                    Choice::Corner(Corner::TopLeft) => glyph::TOP_LEFT,
                    Choice::Corner(Corner::TopRight) => glyph::TOP_RIGHT,
                    Choice::Corner(Corner::BottomLeft) => glyph::BOTTOM_LEFT,
                    Choice::Corner(Corner::BottomRight) => glyph::BOTTOM_RIGHT,
                    Choice::ThemeMode => glyph::CLOCK,
                    Choice::TimerFor => glyph::HISTORY,
                    _ => tab.icon(),
                });
                (choice.label().to_string(), own)
            }
            Row::Stats => (t!("System monitor").to_string(), glyph::DIAGNOSTIC),
            Row::Actions => (t!("Quick actions").to_string(), glyph::SPARKLE),
            Row::Pinned(_) => return None,
        };
        Some((tab, label, icon))
    })
}

fn all_tab_rows(cfg: &Config, tab: Tab) -> Vec<Row> {
    let t = |field, icon, label, sub: Option<&str>| toggle(field, icon, label, sub.map(str::to_string));
    match tab {
        Tab::General => vec![
            Row::Choice { choice: Choice::Profile, icon: Some(glyph::PROFILE) },
            t(Field::KeepAwake, glyph::COFFEE, t!("Keep awake"), Some(t!("Stops the PC from going to sleep"))),
            Row::Choice { choice: Choice::AwakeFor, icon: Some(glyph::CLOCK) },
            t(Field::KeepDisplay, glyph::DISPLAY, t!("Screen always on"), None),
            t(Field::Timer, glyph::STOPWATCH, t!("Timer"), Some(t!("The countdown shows in the island"))),
            Row::Choice { choice: Choice::TimerFor, icon: None },
            t(Field::Autostart, glyph::POWER, t!("Start with Windows"), None),
        ],
        Tab::Island => vec![
            t(Field::IslandEnabled, glyph::EYE, t!("Show the island"), Some(t!("What's playing, alerts and the clock"))),
            t(Field::IslandMedia, glyph::MUSIC, t!("What's playing"), None),
            t(Field::IslandMusicBars, glyph::EQUALIZER, t!("Bars that follow the music"), None),
            t(Field::IslandScroll, glyph::UP_DOWN, t!("Scroll: volume and brightness"), None),
            t(Field::IslandShelf, glyph::BOOKSHELF, t!("File shelf"), None),
            t(Field::IslandHideIdle, glyph::EYE_OFF, t!("Hide when there's nothing"), None),
            t(Field::IslandFullscreen, glyph::FULLSCREEN, t!("Hide in full screen"), None),
        ],
        Tab::Alerts => vec![
            t(Field::IslandVolume, glyph::VOLUME, t!("Volume"), None),
            t(Field::IslandLockKeys, glyph::CAPS_LOCK, t!("Caps Lock and Num Lock"), None),
            t(Field::IslandPrivacy, glyph::MICROPHONE, t!("Microphone and camera in use"), None),
            t(Field::IslandDevices, glyph::HEADPHONES, t!("Bluetooth headphones"), None),
            t(Field::IslandBattery, glyph::BATTERY_LOW, t!("Low accessory battery"), None),
            t(Field::Downloads, glyph::DOWNLOAD, t!("Downloads"), None),
            t(Field::NoticePill, glyph::BELL, t!("Without the island: alert pill"), None),
        ],
        Tab::Shortcuts => vec![
            t(Field::PastePlain, glyph::PASTE, t!("Paste as plain text"), Some(&pretty_hotkey(&cfg.paste_plain.hotkey))),
            t(Field::TextTools, glyph::TEXT_SIZE, t!("Paste transformed"), Some(t!("Uppercase, lowercase, single line"))),
            t(Field::QuitApp, glyph::CLOSE, t!("Close the active app"), Some(&pretty_hotkey(&cfg.quit_app.hotkey))),
            t(Field::PinWindow, glyph::PIN, t!("Pin window on top"), Some(&pretty_hotkey(&cfg.pin_window.hotkey))),
            t(Field::MuteMic, glyph::MIC_OFF, t!("Mute the microphone"), Some(&pretty_hotkey(&cfg.audio.mute_mic_hotkey))),
            t(Field::SwitchOutput, glyph::SPEAKERS, t!("Switch audio output"), Some(&pretty_hotkey(&cfg.audio.switch_output_hotkey))),
            t(Field::FollowOutput, glyph::HEADPHONES, t!("Use headphones when connected"), None),
            t(Field::CopyText, glyph::SCAN, t!("Copy text from the screen"), Some(&pretty_hotkey(&cfg.tools.copy_text_hotkey))),
        ],
        Tab::Input => vec![
            t(Field::Snippets, glyph::CARET, t!("Text expansion"), cfg.input.snippets.first().map(|s| tf!("Type {} and it's replaced", s.trigger)).as_deref()),
            t(Field::NoAcceleration, glyph::MOUSE, t!("Mouse without acceleration"), None),
            t(Field::FocusFollowsMouse, glyph::POINTER, t!("Focus follows the mouse"), None),
            t(Field::ClickFilter, glyph::FILTER, t!("Phantom click filter"), None),
            t(Field::KeyFilter, glyph::KEYBOARD, t!("Keystroke filter"), None),
            t(Field::QuitHold, glyph::TIMER, t!("Hold to close apps"), None),
            t(Field::CleanUrls, glyph::LINK, t!("Clean copied links"), None),
        ],
        Tab::Desktop => {
            let mut rows = vec![t(Field::HotCorners, glyph::CORNER, t!("Hot corners"), Some(t!("Rest the mouse in a corner")))];
            rows.extend(Corner::ALL.map(|corner| Row::Choice { choice: Choice::Corner(corner), icon: None }));
            rows.push(t(Field::BarLook, glyph::TASKBAR, t!("Transparent taskbar"), None));
            rows.push(t(Field::AutoTheme, glyph::THEME, t!("Automatic dark mode"), None));
            rows.push(Row::Choice { choice: Choice::ThemeMode, icon: None });
            rows
        }
        Tab::Utilities => vec![
            t(Field::ColorPicker, glyph::EYEDROPPER, t!("Color picker"), Some(&pretty_hotkey(&cfg.tools.color_picker_hotkey))),
            t(Field::ScreenRuler, glyph::RULER, t!("Screen ruler"), Some(&pretty_hotkey(&cfg.tools.screen_ruler_hotkey))),
            t(Field::CropLock, glyph::CROP, t!("Crop and pin window"), Some(&pretty_hotkey(&cfg.tools.crop_lock_hotkey))),
            t(Field::QuickAccent, glyph::ACCENT, t!("Quick accents"), Some(t!("Hold a letter and press Space"))),
            t(Field::FindMouse, glyph::LOCATE, t!("Find the mouse"), Some(t!("Press Ctrl twice"))),
            t(Field::MouseHighlighter, glyph::HIGHLIGHT, t!("Highlight clicks"), Some(&pretty_hotkey(&cfg.input.mouse_highlighter_hotkey))),
        ],
        Tab::Tools => vec![
            Row::Stats,
            Row::Actions,
            t(Field::MonitorPanel, glyph::DIAGNOSTIC, t!("System monitor"), None),
            t(Field::QuickActions, glyph::SPARKLE, t!("Quick actions"), None),
            Row::Choice { choice: Choice::CleaningFor, icon: Some(glyph::LOCK) },
        ],
    }
}

/// Height of the rows of the tallest tab: the panel always measures that.
fn body_height(cfg: &Config, tabs: &[Tab]) -> f32 {
    tabs.iter().map(|&tab| shown_rows(cfg, tab).iter().map(Row::height).sum::<f32>()).fold(0.0, f32::max)
}

/// One-click actions of the panel's row of buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    /// Switch between light and dark mode.
    Theme,
    /// Empty the Recycle Bin (Windows asks for confirmation).
    EmptyBin,
    /// Show or hide the desktop icons.
    DesktopIcons,
    /// Copy the text of an area of the screen.
    CopyText,
    /// Lock the keyboard and mouse for a while to clean them.
    Cleaning,
}

impl QuickAction {
    pub const ALL: [QuickAction; 5] =
        [QuickAction::Theme, QuickAction::EmptyBin, QuickAction::DesktopIcons, QuickAction::CopyText, QuickAction::Cleaning];

    pub fn icon(self) -> char {
        match self {
            QuickAction::Theme => glyph::THEME,
            QuickAction::EmptyBin => glyph::DELETE,
            QuickAction::DesktopIcons => glyph::DESKTOP_ICONS,
            QuickAction::CopyText => glyph::SCAN,
            QuickAction::Cleaning => glyph::LOCK,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            QuickAction::Theme => t!("Theme"),
            QuickAction::EmptyBin => t!("Recycle bin|button"),
            QuickAction::DesktopIcons => t!("Icons"),
            QuickAction::CopyText => t!("Text"),
            QuickAction::Cleaning => t!("Clean"),
        }
    }

    /// The name it is saved with.
    pub fn id(self) -> &'static str {
        match self {
            QuickAction::Theme => "theme",
            QuickAction::EmptyBin => "empty_bin",
            QuickAction::DesktopIcons => "desktop_icons",
            QuickAction::CopyText => "copy_text",
            QuickAction::Cleaning => "cleaning",
        }
    }

    /// Full name (screen reader, search).
    pub fn description(self) -> &'static str {
        match self {
            QuickAction::Theme => t!("Switch between light and dark mode"),
            QuickAction::EmptyBin => t!("Empty the recycle bin"),
            QuickAction::DesktopIcons => t!("Show or hide the desktop icons"),
            QuickAction::CopyText => t!("Copy text from the screen"),
            QuickAction::Cleaning => t!("Cleaning mode: locks keyboard and mouse"),
        }
    }
}

/// CPU, memory, network and battery for the system monitor row.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SystemStats {
    /// 0–100.
    pub cpu: f32,
    pub memory: f32,
    /// Bytes per second.
    pub down: u64,
    pub up: u64,
    /// Level and whether it is charging (laptops only).
    pub battery: Option<(u8, bool)>,
    /// 0–100; only measured if it is going to be seen.
    pub gpu: Option<f32>,
}

/// "1.2 MB/s", "80 KB/s".
pub fn rate_label(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 1_000_000.0 {
        format!("{} MB/s", kyse_core::i18n::decimal(b / 1_000_000.0, 1))
    } else if b >= 1_000.0 {
        format!("{} KB/s", (b / 1_000.0).round())
    } else {
        format!("{} B/s", bytes)
    }
}

impl SystemStats {
    /// (label, value) of each column.
    pub fn columns(&self) -> Vec<(&'static str, String)> {
        let mut cols = vec![
            ("CPU", percent(self.cpu.round() as u32)),
            (t!("Memory"), percent(self.memory.round() as u32)),
            (t!("Download"), rate_label(self.down)),
            (t!("Upload"), rate_label(self.up)),
        ];
        if let Some((level, charging)) = self.battery {
            cols.push((if charging { t!("Charging") } else { t!("Battery") }, percent(level)));
        }
        cols
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Toggle(Field),
    /// Pause all of Kyse or resume it.
    TogglePause,
    /// Save the iCal link in the clipboard as the calendar.
    PasteCalendar,
    /// Choose the app the Copilot key opens.
    PickCopilotApp,
    /// Choose the city of the weather.
    PickCity,
    /// Look for a new version of Kyse, install it or open it: whatever comes next.
    SelfUpdate,
    /// Have Claude Code tell Kyse how much of the limits is left (or stop doing
    /// it).
    ClaudeLimits,
    /// Fill the Dock again with the apps pinned to the taskbar.
    DockReseed,
    /// Put the windows back where they were with these displays.
    RestoreWindows,
    /// Do the same as a shortcut (Settings buttons).
    RunShortcut(Shortcut),
    /// Turn an automation rule on or off.
    ToggleRule(usize),
    /// Create a rule, add an action to it or remove one.
    NewRule,
    AddRuleAction(usize),
    DeleteRule(usize),
    /// Write an abbreviation of the text expansion (`None`: a new one) or remove it.
    EditSnippet(Option<usize>),
    /// Draws the zones of the display being adjusted.
    DrawZones,
    /// The display being adjusted no longer has its own zones.
    ZonesSame,
    DeleteSnippet(usize),
    /// Something from the custom functions.
    Function(crate::FunctionAction),
    /// Show the welcome again; turn its pages and finish it.
    Welcome,
    WelcomeStep(bool),
    /// The taskbar of the display being adjusted goes back to being like the
    /// others.
    BarSame,
    /// Apply a profile (by its place) or remove it, and edit them.
    SetProfile(Option<usize>),
    Profile(crate::ProfileAction),
    /// Leave only the features of a preset.
    UsePreset(kyse_core::modules::Preset),
    /// Something from the maintenance pages.
    Maint(crate::maint::MaintAction),
    /// Sent by the Settings window (island position picker).
    Position(IslandPosition),
    /// Opens the drop-down menu of an options row (the panel handles it).
    Open(Choice),
    /// Option chosen in a drop-down menu.
    Choose(Choice, usize),
    /// Next (`true`) or previous option with ← → on the row.
    Step(Choice, bool),
    /// Value of a slider in Settings. With `false` it is being dragged (applied
    /// without saving); with `true`, it is saved.
    Slide(Slider, u32, bool),
    /// Opens the Settings window.
    OpenSettings,
    /// These three are sent by the Settings window (Advanced page).
    EditConfig,
    OpenLog,
    /// The page of Vorssaint, the Mac app Kyse is inspired by.
    OpenInspiration,
    OpenDataFolder,
    /// Save a copy of the settings, load one or go back to the defaults.
    ExportConfig,
    ImportConfig,
    ResetConfig,
    /// Release a window pinned on top (or all of them, with `None`).
    Unpin(Option<isize>),
    /// Button in the quick actions row (or in Settings).
    Quick(QuickAction),
    /// Switch tabs (the panel itself handles it).
    Tab(Tab),
    /// Settings starts (`Some`) or stops waiting for a new shortcut: while it
    /// waits, the app releases its own so they reach the window.
    Capture(Option<Shortcut>),
    /// New shortcut: modifiers (`shortcuts::mods`) and virtual key.
    SetHotkey(Shortcut, u8, u16),
    /// Go back to the default combination.
    ResetHotkey(Shortcut),
    /// Install (`true`) or remove a feature.
    Install(Module, bool),
    /// Hide, move or reset something in the quick panel or the open island.
    Arrange(crate::editor::Edit),
    Quit,
}

// ---------------------------------------------------------------------------
// Layout: a single pass serves for drawing, detecting clicks and ordering the
// keyboard focus.

#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    top: f32,
    /// Windows pinned when the panel was opened (the "Release" row only appears if
    /// there are any).
    pinned: usize,
    tab: Tab,
}

impl Layout {
    fn new(pinned: usize, tab: Tab) -> Self {
        Self { top: SH, pinned, tab }
    }
}

enum El {
    Toggle { rect: Rect, field: Field, icon: char, label: &'static str, sub: Option<String>, enabled: bool },
    Choice { rect: Rect, choice: Choice, icon: Option<char>, value: String, enabled: bool },
    Pinned { rect: Rect, count: usize, button: Rect },
    /// Tab in the row of icons.
    Tab { rect: Rect, tab: Tab, selected: bool },
    /// Name of the open tab.
    Title { rect: Rect, text: &'static str },
    /// System monitor row.
    Stats(Rect),
    /// Quick action button (icon with the name below).
    Quick { rect: Rect, action: QuickAction },
    Footer(Rect),
    Button { rect: Rect, action: Action, icon: char, label: &'static str },
}

impl El {
    /// Action, focus rectangle and click area if the element is an active control.
    fn control(&self) -> Option<(Action, Rect, Rect)> {
        match self {
            El::Toggle { rect, field, enabled: true, .. } => Some((Action::Toggle(*field), row_highlight(*rect), *rect)),
            El::Choice { rect, choice, enabled: true, .. } => Some((Action::Open(*choice), row_highlight(*rect), *rect)),
            El::Pinned { button, .. } => Some((Action::Unpin(None), *button, *button)),
            El::Quick { rect, action } => Some((Action::Quick(*action), *rect, *rect)),
            El::Tab { rect, tab, .. } => Some((Action::Tab(*tab), *rect, *rect)),
            El::Button { rect, action, .. } => Some((*action, *rect, *rect)),
            _ => None,
        }
    }
}

enum Row {
    Toggle { field: Field, icon: char, label: &'static str, sub: Option<String> },
    Choice { choice: Choice, icon: Option<char> },
    /// "2 pinned windows" with a button to release them.
    Pinned(usize),
    Stats,
    Actions,
}

/// The names of the rows that are neither a switch nor a list.
const STATS: &str = "stats";
const ACTIONS: &str = "actions";

impl Row {
    /// The name it is saved with (that of its field in the configuration).
    fn id(&self) -> &'static str {
        match self {
            Row::Toggle { field, .. } => match field {
                Field::KeepAwake => "keep_awake",
                Field::KeepDisplay => "keep_display",
                Field::Timer => "timer",
                Field::Autostart => "autostart",
                Field::IslandEnabled => "island_enabled",
                Field::IslandMedia => "island_media",
                Field::IslandMusicBars => "island_music_bars",
                Field::IslandScroll => "island_scroll",
                Field::IslandShelf => "island_shelf",
                Field::IslandHideIdle => "island_hide_idle",
                Field::IslandFullscreen => "island_fullscreen",
                Field::IslandVolume => "island_volume",
                Field::IslandLockKeys => "island_lock_keys",
                Field::IslandPrivacy => "island_privacy",
                Field::IslandDevices => "island_devices",
                Field::IslandBattery => "island_battery",
                Field::Downloads => "downloads",
                Field::NoticePill => "notice_pill",
                Field::PastePlain => "paste_plain",
                Field::TextTools => "text_tools",
                Field::QuitApp => "quit_app",
                Field::PinWindow => "pin_window",
                Field::MuteMic => "mute_mic",
                Field::SwitchOutput => "switch_output",
                Field::FollowOutput => "follow_output",
                Field::CopyText => "copy_text",
                Field::Snippets => "snippets",
                Field::NoAcceleration => "no_acceleration",
                Field::FocusFollowsMouse => "focus_follows_mouse",
                Field::ClickFilter => "click_filter",
                Field::KeyFilter => "key_filter",
                Field::QuitHold => "quit_hold",
                Field::CleanUrls => "clean_urls",
                Field::HotCorners => "hot_corners",
                Field::BarLook => "bar_look",
                Field::AutoTheme => "auto_theme",
                Field::ColorPicker => "color_picker",
                Field::ScreenRuler => "screen_ruler",
                Field::CropLock => "crop_lock",
                Field::QuickAccent => "quick_accent",
                Field::FindMouse => "find_mouse",
                Field::MouseHighlighter => "mouse_highlighter",
                Field::MonitorPanel => "monitor_panel",
                Field::QuickActions => "quick_actions",
                // They are only in Settings.
                _ => "",
            },
            Row::Choice { choice, .. } => match choice {
                Choice::Profile => "profile",
                Choice::AwakeFor => "awake_for",
                Choice::TimerFor => "timer_for",
                Choice::Corner(Corner::TopLeft) => "corner_top_left",
                Choice::Corner(Corner::TopRight) => "corner_top_right",
                Choice::Corner(Corner::BottomLeft) => "corner_bottom_left",
                Choice::Corner(Corner::BottomRight) => "corner_bottom_right",
                Choice::ThemeMode => "theme_mode",
                Choice::CleaningFor => "cleaning_for",
                _ => "",
            },
            Row::Pinned(_) => "",
            Row::Stats => STATS,
            Row::Actions => ACTIONS,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Row::Toggle { .. } => size::ROW,
            Row::Choice { .. } | Row::Pinned(_) => CHOICE_ROW,
            Row::Stats => STATS_H,
            Row::Actions => ACTIONS_H,
        }
    }
}

fn toggle(field: Field, icon: char, label: &'static str, sub: Option<String>) -> Row {
    Row::Toggle { field, icon, label, sub }
}

/// Goes through the panel emitting each element with its rectangle (in DIPs of
/// the window). Returns the bottom edge of the panel.
fn walk(cfg: &Config, lay: &Layout, f: &mut dyn FnMut(El)) -> f32 {
    let (x0, x1) = (SH, SH + PW);
    let mut y = lay.top + TOP_PAD;
    let tabs = shown_tabs(cfg);
    // The one in view may have been left without rows.
    let open = tabs.iter().copied().find(|tab| *tab == lay.tab).or(tabs.first().copied());
    let mut rows = Vec::new();
    if let Some(open) = open {
        let w = ((PW - 16.0) / tabs.len() as f32).min(72.0);
        for (i, &tab) in tabs.iter().enumerate() {
            let left = x0 + 8.0 + i as f32 * w;
            f(El::Tab { rect: rect(left + 2.0, y, left + w - 2.0, y + TABS_H - 4.0), tab, selected: tab == open });
        }
        y += TABS_H;
        f(El::Title { rect: rect(x0 + 16.0, y, x1 - 16.0, y + TITLE_H), text: open.label() });
        y += TITLE_H;
        rows = shown_rows(cfg, open);
    }
    let body_end = y + body_height(cfg, &tabs);
    if lay.pinned > 0 {
        rows.push(Row::Pinned(lay.pinned));
    }
    for row in rows {
        if matches!(row, Row::Pinned(_)) {
            y = y.max(body_end);
        }
        let h = row.height();
        match row {
            Row::Toggle { field, icon, label, sub } => {
                let r = rect(x0 + 4.0, y, x1 - 4.0, y + h);
                f(El::Toggle { rect: r, field, icon, label, sub, enabled: field.enabled(cfg) });
            }
            Row::Choice { choice, icon } => {
                let r = rect(x0 + 4.0, y, x1 - 4.0, y + h);
                f(El::Choice { rect: r, choice, icon, value: choice.value(cfg), enabled: choice.enabled(cfg) });
            }
            Row::Pinned(count) => {
                let r = rect(x0 + 4.0, y, x1 - 4.0, y + h);
                let cy = (r.top + r.bottom) / 2.0;
                let button = rect(r.right - 8.0 - 88.0, cy - 14.0, r.right - 8.0, cy + 14.0);
                f(El::Pinned { rect: r, count, button });
            }
            Row::Stats => f(El::Stats(rect(x0 + 12.0, y + 4.0, x1 - 12.0, y + h - 8.0))),
            Row::Actions => {
                let actions = shown_actions(cfg);
                let n = actions.len() as f32;
                let w = (PW - 24.0 - 4.0 * (n - 1.0)) / n;
                for (i, action) in actions.into_iter().enumerate() {
                    let left = x0 + 12.0 + i as f32 * (w + 4.0);
                    f(El::Quick { rect: rect(left, y + 6.0, left + w, y + h - 6.0), action });
                }
            }
        }
        y += h;
    }
    y = y.max(body_end) + 8.0;

    let footer = rect(x0, y, x1, y + FOOTER);
    f(El::Footer(footer));
    // "Settings" takes the width; "Pause" and "Quit" stay discreet, without red.
    let (top, bottom) = (y + 12.0, y + 12.0 + 36.0);
    let (icon, label) = if paused() { (glyph::PLAY, t!("Resume")) } else { (glyph::PAUSE, t!("Pause")) };
    let split = x1 - 12.0 - widgets::button_width(t!("Exit"), QUIT_W);
    let pause = split - 8.0 - widgets::button_width(label, QUIT_W) - 8.0;
    f(El::Button { rect: rect(x0 + 12.0, top, pause - 8.0, bottom), action: Action::OpenSettings, icon: glyph::SETTINGS, label: t!("Settings") });
    f(El::Button { rect: rect(pause, top, split - 8.0, bottom), action: Action::TogglePause, icon, label });
    f(El::Button { rect: rect(split, top, x1 - 12.0, bottom), action: Action::Quit, icon: glyph::POWER, label: t!("Exit") });
    y + FOOTER
}

/// Hover/focus background of a row.
fn row_highlight(r: Rect) -> Rect {
    rect(r.left, r.top + 2.0, r.right, r.bottom - 2.0)
}

fn hit_test(cfg: &Config, lay: &Layout, x: f32, y: f32) -> Option<Action> {
    let mut found = None;
    walk(cfg, lay, &mut |el| {
        if let Some((action, _, hit)) = el.control() {
            if contains(&hit, x, y) {
                found = Some(action);
            }
        }
    });
    found
}

/// Active controls in reading order (focus order).
fn focus_order(cfg: &Config, lay: &Layout) -> Vec<Action> {
    let mut order = Vec::new();
    walk(cfg, lay, &mut |el| {
        if let Some((action, ..)) = el.control() {
            order.push(action);
        }
    });
    order
}

/// A row's drop-down menu: its box and each option's. It opens below the row,
/// or above if it doesn't fit before the footer.
fn menu_layout(cfg: &Config, lay: &Layout, choice: Choice) -> Option<(Rect, Vec<Rect>)> {
    let mut row = None;
    let mut footer_top = f32::MAX;
    walk(cfg, lay, &mut |el| match el {
        El::Choice { rect, choice: c, .. } if c == choice => row = Some(rect),
        El::Footer(r) => footer_top = r.top,
        _ => {}
    });
    let row = row?;
    let n = choice.options(cfg).len();
    let h = n as f32 * OPTION_H + 8.0;
    let right = row.right - 6.0;
    let left = right - MENU_W;
    let below = row.bottom - 2.0;
    let top = if below + h <= footer_top { below } else { (row.top + 2.0 - h).max(lay.top + 6.0) };
    let menu = rect(left, top, right, top + h);
    let options = (0..n)
        .map(|i| {
            let t = top + 4.0 + i as f32 * OPTION_H;
            rect(left + 4.0, t, right - 4.0, t + OPTION_H)
        })
        .collect();
    Some((menu, options))
}

// ---------------------------------------------------------------------------

/// Keys the panel understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Next,
    Previous,
    First,
    Last,
    Left,
    Right,
    Activate,
}

/// Open drop-down menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Menu {
    choice: Choice,
    /// Highlighted option (mouse on top or chosen with ↑ ↓).
    highlight: Option<usize>,
}

pub struct Panel {
    pub hwnd: HWND,
    surface: Surface,
    scale: f32,
    pos: POINT,
    /// Windows text size when opening (zoom of the whole panel).
    zoom: f32,
    /// Height of the window (DIPs): the panel plus its shadow margin.
    height: f32,
    /// Where it comes in from: (0, 1) with the taskbar at the bottom, (-1, 0) with
    /// it on the left…
    direction: (f32, f32),

    pub open: bool,
    pub closed_at: Option<Instant>,
    alpha: f32,
    slide: Spring,
    knobs: [f32; Field::ALL.len()],
    hover: Option<Action>,
    focus: Option<Action>,
    menu: Option<Menu>,
    /// The menu's appearance (0 → 1).
    menu_alpha: f32,
    /// The focus ring is only seen after using the keyboard (like
    /// `:focus-visible`).
    focus_visible: bool,
    tracking: bool,
    needs_activation: bool,
    /// Windows pinned now, and the ones there were when opening (the ones it lays
    /// out).
    pinned: usize,
    pinned_shown: usize,
    /// Last reading of the system monitor.
    stats: Option<SystemStats>,
    /// Open tab (remembered while Kyse stays open).
    tab: Tab,
    tips: Option<crate::tooltip::Tooltips>,

    window_visible: bool,
    was_animating: bool,
    dirty: bool,
}

impl Panel {
    pub fn new(hwnd: HWND) -> Result<Self> {
        Ok(Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            scale: 1.0,
            pos: POINT::default(),
            zoom: 1.0,
            height: 0.0,
            direction: (0.0, 1.0),
            open: false,
            closed_at: None,
            alpha: 0.0,
            slide: Spring::new(0.0),
            knobs: [0.0; Field::ALL.len()],
            hover: None,
            focus: None,
            menu: None,
            menu_alpha: 0.0,
            focus_visible: false,
            tracking: false,
            needs_activation: false,
            pinned: 0,
            pinned_shown: 0,
            stats: None,
            tab: Tab::General,
            tips: if hwnd.is_invalid() { None } else { crate::tooltip::Tooltips::new(hwnd) },
            window_visible: false,
            was_animating: false,
            dirty: false,
        })
    }

    /// Opens the panel next to the taskbar, aligned to `anchor` (px): the left edge
    /// or, with a vertical taskbar, the top one.
    pub fn show(&mut self, anchor: i32, geo: &crate::screen::Geometry, cfg: &Config) -> Result<()> {
        use crate::screen::BarEdge;
        self.zoom = crate::theme::text_scale();
        let s = geo.scale() * self.zoom;
        self.pinned_shown = self.pinned;
        let tabs = shown_tabs(cfg);
        if !tabs.contains(&self.tab) {
            self.tab = tabs.first().copied().unwrap_or(self.tab);
        }
        self.height = walk(cfg, &self.layout(), &mut |_| {}) + SH;
        let w_px = ((PW + 2.0 * SH) * s).ceil() as i32;
        let h_px = (self.height * s).ceil() as i32;
        if self.surface.width != w_px || self.surface.height != h_px {
            self.surface = Surface::new(w_px, h_px)?;
        }
        let margin = (SH * s).round() as i32;
        let gap = (GAP_TO_BAR * s).round() as i32;
        let m = geo.monitor;
        let along_x = || (anchor - margin).clamp(m.left - margin, (m.right - w_px + margin).max(m.left - margin));
        let along_y = || (anchor - margin).clamp(m.top - margin, (m.bottom - h_px + margin).max(m.top - margin));
        let (x, y, direction) = match geo.edge {
            BarEdge::Bottom => (along_x(), geo.bar.top - gap + margin - h_px, (0.0, 1.0)),
            BarEdge::Top => (along_x(), geo.bar.bottom + gap - margin, (0.0, -1.0)),
            BarEdge::Left => (geo.bar.right + gap - margin, along_y(), (-1.0, 0.0)),
            BarEdge::Right => (geo.bar.left - gap + margin - w_px, along_y(), (1.0, 0.0)),
        };
        self.pos = POINT { x, y: y.max(m.top - margin) };
        self.scale = s;
        self.direction = direction;
        for (knob, field) in self.knobs.iter_mut().zip(Field::ALL) {
            *knob = if field.get(cfg) { 1.0 } else { 0.0 };
        }
        self.open = true;
        self.alpha = 0.0;
        self.slide = Spring::new(12.0);
        self.hover = None;
        self.focus = None;
        self.menu = None;
        self.focus_visible = false;
        self.needs_activation = true;
        self.dirty = true;
        self.update_tooltips(cfg);
        Ok(())
    }

    pub fn close(&mut self) {
        self.menu = None;
        if self.open {
            self.open = false;
            self.closed_at = Some(Instant::now());
            self.dirty = true;
        }
    }

    /// Escape: closes the drop-down menu if there is one. Returns `true` if it
    /// closed it.
    pub fn close_menu(&mut self) -> bool {
        let had = self.menu.take().is_some();
        self.dirty |= had;
        had
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// How many windows are pinned. With the panel open, the row is updated when it
    /// is opened again (its height is the window's).
    pub fn set_pinned(&mut self, count: usize) {
        self.pinned = count;
        if self.open && count == 0 && self.pinned_shown > 0 {
            // They were released from here: the button has nothing left to do.
            self.dirty = true;
        }
    }

    /// New reading of the system monitor (every second).
    pub fn set_stats(&mut self, stats: SystemStats) {
        if self.stats != Some(stats) {
            self.stats = Some(stats);
            self.dirty |= self.open;
        }
    }

    fn layout(&self) -> Layout {
        Layout::new(self.pinned_shown, self.tab)
    }

    fn select_tab(&mut self, tab: Tab) {
        if self.tab != tab {
            self.tab = tab;
            self.menu = None;
            self.dirty = true;
        }
    }

    /// Tooltips with the name of each tab (they only have an icon).
    fn update_tooltips(&mut self, cfg: &Config) {
        let Some(tips) = &mut self.tips else { return };
        let (scale, lay) = (self.scale, Layout::new(self.pinned_shown, self.tab));
        let mut names = [None; Tab::ALL.len()];
        walk(cfg, &lay, &mut |el| {
            if let El::Tab { rect, tab, .. } = el {
                let i = Tab::ALL.iter().position(|t| *t == tab).unwrap_or(0);
                names[i] = Some((crate::tooltip::px(rect, scale), tab.label()));
            }
        });
        for (i, name) in names.into_iter().enumerate() {
            tips.set(i + 1, name);
        }
    }

    pub fn tick(&mut self, dt: f32, cfg: &Config) -> Option<u32> {
        if !self.open && !self.window_visible {
            return None;
        }
        // Closing is faster than opening.
        let fade = if self.open { 16.0 } else { 24.0 };
        let mut moving = approach(&mut self.alpha, if self.open { 1.0 } else { 0.0 }, dt, fade);
        moving |= self.slide.step(if self.open { 0.0 } else { 6.0 }, dt);
        for (knob, field) in self.knobs.iter_mut().zip(Field::ALL) {
            moving |= approach(knob, if field.get(cfg) { 1.0 } else { 0.0 }, dt, 20.0);
        }
        moving |= approach(&mut self.menu_alpha, if self.menu.is_some() { 1.0 } else { 0.0 }, dt, 24.0);
        moving.then_some(16)
    }

    pub fn render_if_needed(&mut self, gfx: &mut Gfx, interval: Option<u32>, cfg: &Config, pal: &Palette) {
        if interval.is_some() || self.was_animating || self.dirty {
            self.render(gfx, cfg, pal);
        }
        self.was_animating = interval.is_some();
        self.dirty = false;
    }

    fn render(&mut self, gfx: &mut Gfx, cfg: &Config, pal: &Palette) {
        if !self.open && self.alpha <= 0.002 {
            if self.window_visible {
                unsafe {
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                }
                self.window_visible = false;
                // Closed: out with its bitmap (`show` creates it again).
                if let Ok(surface) = Surface::new(1, 1) {
                    self.surface = surface;
                }
            }
            return;
        }
        let ui = UiState {
            knobs: self.knobs,
            hover: if self.menu.is_some() { None } else { self.hover },
            focus: if self.focus_visible && self.menu.is_none() { self.focus } else { None },
            menu: self.menu.map(|m| (m, self.menu_alpha)),
            menu_focus: self.focus_visible,
            stats: self.stats,
        };
        let lay = self.layout();
        if let Err(err) = gfx.frame_zoomed(&self.surface, self.zoom, |p| draw(p, cfg, pal, &ui, &lay)) {
            tracing::warn!("couldn't draw the panel: {err:#}");
            return;
        }
        let slide = |axis: f32| (self.slide.value * self.scale * axis).round() as i32;
        let pos = POINT { x: self.pos.x + slide(self.direction.0), y: self.pos.y + slide(self.direction.1) };
        if let Err(err) = self.surface.present(self.hwnd, pos, self.alpha) {
            tracing::warn!("UpdateLayeredWindow (panel) failed: {err:#}");
            return;
        }
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
            }
            self.window_visible = true;
        }
        if self.needs_activation {
            // With the focus, a click outside (WM_ACTIVATE) or Escape closes it.
            unsafe {
                let _ = SetForegroundWindow(self.hwnd);
            }
            self.needs_activation = false;
        }
    }

    pub fn hovering(&self) -> bool {
        self.hover.is_some() || self.menu.is_some_and(|m| m.highlight.is_some())
    }

    fn open_menu(&mut self, choice: Choice, cfg: &Config) {
        self.menu = Some(Menu { choice, highlight: Some(choice.selected(cfg)) });
        self.menu_alpha = 0.0;
        self.dirty = true;
    }

    pub fn on_mouse_move(&mut self, px: f32, py: f32, cfg: &Config) {
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking = true;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        let lay = self.layout();
        if let Some(menu) = &mut self.menu {
            if let Some((_, options)) = menu_layout(cfg, &lay, menu.choice) {
                let over = options.iter().position(|r| contains(r, x, y));
                if over.is_some() && over != menu.highlight {
                    menu.highlight = over;
                    self.focus_visible = false;
                    self.dirty = true;
                }
            }
            return;
        }
        let hover = hit_test(cfg, &lay, x, y);
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
        }
    }

    pub fn on_mouse_leave(&mut self) {
        self.tracking = false;
        if self.hover.take().is_some() {
            self.dirty = true;
        }
    }

    pub fn on_click(&mut self, px: f32, py: f32, cfg: &Config) -> Option<Action> {
        if !self.open {
            return None;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        let lay = self.layout();
        // With a menu open, the click is for it: choose or close it.
        if let Some(menu) = self.menu.take() {
            self.dirty = true;
            let (_, options) = menu_layout(cfg, &lay, menu.choice)?;
            return options.iter().position(|r| contains(r, x, y)).map(|i| Action::Choose(menu.choice, i));
        }
        let action = hit_test(cfg, &lay, x, y)?;
        // The mouse moves the focus but doesn't show the ring.
        self.focus = Some(action);
        if self.focus_visible {
            self.focus_visible = false;
            self.dirty = true;
        }
        match action {
            Action::Open(choice) => {
                self.open_menu(choice, cfg);
                None
            }
            Action::Tab(tab) => {
                self.select_tab(tab);
                None
            }
            _ => Some(action),
        }
    }

    /// Moves the focus or activates the focused control.
    pub fn on_key(&mut self, key: Key, cfg: &Config) -> Option<Action> {
        if !self.open {
            return None;
        }
        self.focus_visible = true;
        self.dirty = true;
        if let Some(menu) = &mut self.menu {
            let n = menu.choice.options(cfg).len();
            let i = menu.highlight.unwrap_or(0);
            match key {
                Key::Next => menu.highlight = Some((i + 1) % n),
                Key::Previous => menu.highlight = Some((i + n - 1) % n),
                Key::First => menu.highlight = Some(0),
                Key::Last => menu.highlight = Some(n - 1),
                Key::Activate => {
                    let choice = menu.choice;
                    self.menu = None;
                    return Some(Action::Choose(choice, i));
                }
                Key::Left | Key::Right => {}
            }
            return None;
        }
        let lay = self.layout();
        let order = focus_order(cfg, &lay);
        if order.is_empty() {
            return None;
        }
        let current = self.focus.and_then(|f| order.iter().position(|a| *a == f));
        let last = order.len() - 1;
        let step = |forward: bool| match (current, forward) {
            (None, true) => 0,
            (None, false) => last,
            (Some(i), true) => if i == last { 0 } else { i + 1 },
            (Some(i), false) => if i == 0 { last } else { i - 1 },
        };
        match key {
            Key::Next => self.focus = Some(order[step(true)]),
            Key::Previous => self.focus = Some(order[step(false)]),
            Key::First => self.focus = Some(order[0]),
            Key::Last => self.focus = Some(order[last]),
            Key::Left | Key::Right => {
                let forward = key == Key::Right;
                match self.focus {
                    // On an options row, ← → change the value without opening the menu.
                    Some(Action::Open(choice)) => return Some(Action::Step(choice, forward)),
                    // The tabs are a group: ← → switch tabs.
                    Some(Action::Tab(tab)) => {
                        let next = tab.step(cfg, forward);
                        self.select_tab(next);
                        self.focus = Some(Action::Tab(next));
                    }
                    _ => self.focus = Some(order[step(forward)]),
                }
            }
            Key::Activate => {
                let Some(focus) = self.focus else {
                    self.focus = Some(order[0]);
                    return None;
                };
                match focus {
                    Action::Open(choice) => self.open_menu(choice, cfg),
                    Action::Tab(tab) => self.select_tab(tab),
                    _ => return Some(focus),
                }
                return None;
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Drawing

struct UiState {
    knobs: [f32; Field::ALL.len()],
    hover: Option<Action>,
    focus: Option<Action>,
    menu: Option<(Menu, f32)>,
    /// The menu is used with the keyboard: ring on the highlighted option.
    menu_focus: bool,
    stats: Option<SystemStats>,
}

/// The panel's measurements in the Settings preview, without the shadow margin.
pub(crate) const PREVIEW_W: f32 = PW;
/// Handle of the actions row: its buttons leave no room to grab it.
pub(crate) const PREVIEW_GRIP: f32 = 26.0;

/// Where each thing that can be moved or hidden is, with the panel's corner at
/// (0, 0), and the panel's height.
pub(crate) fn preview_slots(cfg: &Config, tab: Tab) -> (Vec<(crate::editor::Slot, Rect)>, f32) {
    use crate::editor::Slot;
    let mut slots: Vec<(Slot, Rect)> = Vec::new();
    let bottom = walk(cfg, &Layout::new(0, tab), &mut |el| {
        let (slot, r) = match el {
            El::Tab { rect, tab, .. } => (Slot::Tab(tab), rect),
            El::Toggle { rect, field, icon, label, sub, .. } => (Slot::Row(toggle(field, icon, label, sub).id()), row_highlight(rect)),
            El::Choice { rect, choice, icon, .. } => (Slot::Row(Row::Choice { choice, icon }.id()), row_highlight(rect)),
            El::Stats(r) => (Slot::Row(STATS), rect(r.left - 8.0, r.top - 2.0, r.right + 8.0, r.bottom + 4.0)),
            El::Quick { rect: r, action } => {
                if !slots.iter().any(|(s, _)| *s == Slot::Row(ACTIONS)) {
                    let row = rect(SH - PREVIEW_GRIP, r.top - 5.0, SH + PW - 4.0, r.bottom + 5.0);
                    slots.push((Slot::Row(ACTIONS), row));
                }
                (Slot::Quick(action), r)
            }
            _ => return,
        };
        slots.push((slot, r));
    });
    for (_, r) in &mut slots {
        *r = rect(r.left - SH, r.top - SH, r.right - SH, r.bottom - SH);
    }
    (slots, bottom - SH)
}

/// The panel as it appears, with the corner at (0, 0).
pub(crate) fn draw_preview(p: &Painter, cfg: &Config, pal: &Palette, tab: Tab, stats: SystemStats) {
    let knobs = Field::ALL.map(|field| if field.get(cfg) { 1.0 } else { 0.0 });
    let ui = UiState { knobs, hover: None, focus: None, menu: None, menu_focus: false, stats: Some(stats) };
    p.placed(-SH, -SH, 1.0, |p| draw(p, cfg, pal, &ui, &Layout::new(0, tab)));
}

fn draw(p: &Painter, cfg: &Config, pal: &Palette, ui: &UiState, lay: &Layout) {
    let bottom = walk(cfg, lay, &mut |_| {});
    let panel = rect(SH, lay.top, SH + PW, bottom);
    let radius = size::RADIUS_PANEL;
    shadow(p, pal, panel, radius, 1.0);
    p.fill_round_rect(panel, radius, pal.surface, 1.0);

    walk(cfg, lay, &mut |el| {
        if let Some((action, r, _)) = el.control() {
            if ui.hover == Some(action) && !matches!(el, El::Pinned { .. }) {
                p.fill_round_rect(r, size::RADIUS_CONTROL, pal.hover, 1.0);
            }
        }
        match &el {
            El::Toggle { rect: r, field, icon, label, sub, enabled } => {
                let cy = (r.top + r.bottom) / 2.0;
                let (fg, fg_sub, fg_icon) = if *enabled {
                    (pal.text, pal.text_tertiary, pal.text_secondary)
                } else {
                    (pal.text_disabled, pal.text_disabled, pal.text_disabled)
                };
                let icon_r = rect(r.left + 12.0, cy - 10.0, r.left + 12.0 + 20.0, cy + 10.0);
                p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, fg_icon, 1.0);
                let (text_l, text_r) = (r.left + 44.0, r.right - 64.0);
                match sub {
                    Some(sub) => {
                        p.text(label, Font::Label, rect(text_l, cy - 18.0, text_r, cy + 1.0), Align::Left, fg, 1.0);
                        p.text(sub, Font::Caption, rect(text_l, cy + 1.0, text_r, cy + 18.0), Align::Left, fg_sub, 1.0);
                    }
                    None => p.text(label, Font::Label, rect(text_l, r.top, text_r, r.bottom), Align::Left, fg, 1.0),
                }
                let k = ui.knobs[Field::ALL.iter().position(|f| f == field).unwrap_or(0)];
                toggle_switch(p, pal, rect(r.right - 52.0, cy - 10.0, r.right - 12.0, cy + 10.0), k, *enabled);
            }
            El::Choice { rect: r, choice, icon, value, enabled } => {
                let fg = if *enabled { pal.text } else { pal.text_disabled };
                let cy = (r.top + r.bottom) / 2.0;
                if let Some(icon) = icon {
                    let icon_r = rect(r.left + 12.0, cy - 10.0, r.left + 32.0, cy + 10.0);
                    p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, if *enabled { pal.text_secondary } else { fg }, 1.0);
                }
                let field_w = choice_width(*choice, cfg);
                p.text(choice.label(), Font::Label, rect(r.left + 44.0, r.top, r.right - 16.0 - field_w, r.bottom), Align::Left, fg, 1.0);
                let field = rect(r.right - 8.0 - field_w, cy - 14.0, r.right - 8.0, cy + 14.0);
                let open = ui.menu.is_some_and(|(m, _)| m.choice == *choice);
                widgets::dropdown(p, pal, field, value, *enabled, open);
            }
            El::Pinned { rect: r, count, button } => {
                let cy = (r.top + r.bottom) / 2.0;
                let icon_r = rect(r.left + 12.0, cy - 10.0, r.left + 32.0, cy + 10.0);
                p.text(&glyph::PIN.to_string(), Font::Icon, icon_r, Align::Center, pal.accent, 1.0);
                let label = if *count == 1 { t!("1 pinned window").to_string() } else { tf!("{count} pinned windows") };
                p.text(&label, Font::Label, rect(r.left + 44.0, r.top, button.left - 8.0, r.bottom), Align::Left, pal.text, 1.0);
                widgets::button(p, pal, *button, glyph::UNPIN, t!("Unpin"), ui.hover == Some(Action::Unpin(None)));
            }
            El::Tab { rect: r, tab, selected } => {
                if *selected {
                    p.fill_round_rect(*r, size::RADIUS_CONTROL, pal.control, 1.0);
                    let cx = (r.left + r.right) / 2.0;
                    p.fill_round_rect(rect(cx - 8.0, r.bottom - 3.0, cx + 8.0, r.bottom), 1.5, pal.accent, 1.0);
                }
                let fg = if *selected { pal.accent } else { pal.text_secondary };
                p.text(&tab.icon().to_string(), Font::Icon, *r, Align::Center, fg, 1.0);
            }
            El::Title { rect: r, text } => {
                p.text(text, Font::Body, *r, Align::Left, pal.text, 1.0);
            }
            El::Stats(r) => {
                let cols = ui.stats.unwrap_or_default().columns();
                let w = (r.right - r.left) / cols.len() as f32;
                for (i, (label, value)) in cols.iter().enumerate() {
                    let left = r.left + i as f32 * w;
                    let value = if ui.stats.is_some() { value.as_str() } else { "—" };
                    p.text(label, Font::Caption, rect(left, r.top, left + w, r.top + 18.0), Align::Left, pal.text_secondary, 1.0);
                    p.text(value, Font::Body, rect(left, r.top + 18.0, left + w - 4.0, r.bottom), Align::Left, pal.text, 1.0);
                }
                p.fill_round_rect(rect(r.left, r.bottom + 7.0, r.right, r.bottom + 8.0), 0.0, pal.divider, 1.0);
            }
            El::Quick { rect: r, action } => {
                if ui.hover != Some(Action::Quick(*action)) {
                    p.fill_round_rect(*r, size::RADIUS_CONTROL, pal.control, 1.0);
                }
                let icon = rect(r.left, r.top + 8.0, r.right, r.top + 32.0);
                p.text(&action.icon().to_string(), Font::Icon, icon, Align::Center, pal.text, 1.0);
                p.text(action.label(), Font::Caption, rect(r.left, r.top + 34.0, r.right, r.bottom - 4.0), Align::Center, pal.text_secondary, 1.0);
            }
            El::Footer(r) => {
                // Second neutral with the panel's bottom corners.
                p.push_clip(*r);
                p.fill_round_rect(panel, radius, pal.layer, 1.0);
                p.pop_clip();
                p.fill_round_rect(rect(r.left, r.top, r.right, r.top + 1.0), 0.0, pal.divider, 1.0);
            }
            El::Button { rect: r, icon, label, .. } => {
                let fg = pal.text;
                let total = 16.0 + 8.0 + p.measure(Font::Body, label);
                let start = (r.left + r.right) / 2.0 - total / 2.0;
                p.text(&icon.to_string(), Font::IconSmall, rect(start, r.top, start + 16.0, r.bottom), Align::Center, fg, 1.0);
                p.text(label, Font::Body, rect(start + 24.0, r.top, r.right, r.bottom), Align::Left, fg, 1.0);
            }
        }
        // Focus ring: it appears instantly, only with the keyboard.
        if let Some((action, r, _)) = el.control() {
            if ui.focus == Some(action) {
                focus_ring(p, pal, r);
            }
        }
    });
    // Thin border on top of everything (over the footer too).
    p.stroke_round_rect(inflate(panel, -0.5), radius - 0.5, pal.stroke, 1.0, 1.0);

    if let Some((menu, alpha)) = ui.menu {
        draw_menu(p, cfg, pal, lay, menu, alpha, ui.menu_focus);
    }
}

fn draw_menu(p: &Painter, cfg: &Config, pal: &Palette, lay: &Layout, menu: Menu, alpha: f32, keyboard: bool) {
    let Some((r, options)) = menu_layout(cfg, lay, menu.choice) else { return };
    let labels = menu.choice.options(cfg);
    widgets::menu(p, pal, r, &options, &labels, menu.choice.selected(cfg), menu.highlight, keyboard, alpha, |i| menu.choice.sample(i, cfg));
}


#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is cut in any language. It changes the language of the whole
    /// process, so it goes apart: `cargo test -p kyse-ui --lib every_language --
    /// --ignored --test-threads=1`.
    #[test]
    #[ignore]
    fn every_language_fits_the_panel() {
        let mut bad: Vec<String> = Vec::new();
        let mut cfg = Config::default();
        cfg.removed.clear();
        for lang in kyse_core::Language::ALL {
            kyse_core::i18n::set_language(lang);
            let w = crate::gfx::width;
            for tab in Tab::ALL {
                for row in tab_rows(&cfg, tab) {
                    match row {
                        Row::Toggle { label, sub, .. } => {
                            if w(Font::Label, label) > 244.0 { bad.push(format!("{lang:?} P-TITLE {} {label}", w(Font::Label, label))); }
                            if let Some(sub) = sub { if w(Font::Caption, &sub) > 244.0 { bad.push(format!("{lang:?} P-SUB {} {sub}", w(Font::Caption, &sub))); } }
                        }
                        Row::Choice { choice, .. } => {
                            if w(Font::Label, choice.label()) > 352.0 - 60.0 - choice_width(choice, &cfg) { bad.push(format!("{lang:?} P-CHOICE {} {}", w(Font::Label, choice.label()), choice.label())); }
                            for o in choice.options(&cfg) { if w(Font::Body, &o) > choice_width(choice, &cfg) - 40.0 { bad.push(format!("{lang:?} P-OPTION {} {o}", w(Font::Body, &o))); } }
                        }
                        _ => {}
                    }
                }
            }
            walk(&cfg, &Layout::new(0, Tab::General), &mut |el| if let El::Button { rect: r, label, .. } = el { if w(Font::Body, label) + 32.0 > r.right - r.left { bad.push(format!("{lang:?} P-BUTTON {label} {}", r.right - r.left)); } });
            for q in QuickAction::ALL { if w(Font::Caption, q.label()) > 64.0 { bad.push(format!("{lang:?} P-QUICK {} {}", w(Font::Caption, q.label()), q.label())); } }
        }
        kyse_core::i18n::set_language(kyse_core::Language::English);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// The pictures of the panel in the README, with made-up data: in target/photos
    /// (`photo_for_the_readme -- --ignored --test-threads=1`).
    #[test]
    #[ignore]
    fn panel_photo_for_the_readme() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.removed.clear();
        cfg.appearance.theme = kyse_core::UiTheme::KyseDark;
        let pal = Palette::with(&cfg.appearance);
        let stats = SystemStats { cpu: 12.0, memory: 48.0, down: 1_200_000, up: 80_000, battery: Some((76, true)), gpu: Some(31.0) };
        let mut gfx = Gfx::new(192.0).unwrap();
        for (language, name) in [(kyse_core::Language::Spanish, "es"), (kyse_core::Language::English, "en")] {
            kyse_core::i18n::set_language(language);
            for tab in [Tab::Island, Tab::Input, Tab::Desktop, Tab::Tools] {
                let (_, h) = preview_slots(&cfg, tab);
                let surface = Surface::new((PW * 2.0) as i32, (h * 2.0) as i32).unwrap();
                gfx.frame(&surface, |p| draw_preview(p, &cfg, &pal, tab, stats)).unwrap();
                surface.save(&dir.join(format!("readme-panel-{}-{name}.bmp", tab.id())));
            }
        }
    }

    fn lay(pinned: usize) -> Layout {
        Layout::new(pinned, Tab::General)
    }

    fn center(r: Rect) -> (f32, f32) {
        ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0)
    }

    #[test]
    fn every_field_roundtrips() {
        let mut cfg = Config::default();
        for field in Field::ALL {
            let before = field.get(&cfg);
            field.set(&mut cfg, !before);
            assert_eq!(field.get(&cfg), !before, "{field:?}");
        }
    }

    #[test]
    fn tabs_show_one_category_at_a_time() {
        let mut cfg = Config::default();
        // "Screen always on" depends on "Keep awake".
        cfg.keep_awake.enabled = true;
        let mut heights = Vec::new();
        let mut seen = Vec::new();
        for tab in Tab::ALL {
            let lay = Layout::new(0, tab);
            let (mut tabs, mut toggles, mut buttons) = (Vec::new(), Vec::new(), Vec::new());
            heights.push(walk(&cfg, &lay, &mut |el| match el {
                El::Tab { rect, tab, selected } => tabs.push((rect, tab, selected)),
                El::Toggle { rect, field, enabled: true, .. } => toggles.push((rect, field)),
                El::Toggle { field, .. } => seen.push(field),
                El::Button { action, .. } => buttons.push(action),
                _ => {}
            }));
            assert_eq!(tabs.iter().map(|t| t.1).collect::<Vec<_>>(), Tab::ALL, "{tab:?}: always all the tabs");
            assert_eq!(tabs.iter().filter(|t| t.2).map(|t| t.1).collect::<Vec<_>>(), [tab], "only one marked");
            assert_eq!(buttons, [Action::OpenSettings, Action::TogglePause, Action::Quit]);
            for (r, t, _) in tabs {
                let (x, y) = center(r);
                assert_eq!(hit_test(&cfg, &lay, x, y), Some(Action::Tab(t)));
            }
            for (r, field) in toggles {
                let (x, y) = center(r);
                assert_eq!(hit_test(&cfg, &lay, x, y), Some(Action::Toggle(field)), "{tab:?}");
                seen.push(field);
            }
        }
        // The row of tabs doesn't move: they all measure the same.
        assert!(heights.windows(2).all(|h| h[0] == h[1]), "{heights:?}");
        assert!(heights[0] < 600.0, "reasonable panel: {}", heights[0]);
        // Each switch appears in a single tab.
        let mut sorted = seen.clone();
        sorted.sort_by_key(|f| Field::ALL.iter().position(|a| a == f));
        sorted.dedup();
        assert_eq!(sorted.len(), seen.len(), "no repeats");
        assert!(seen.len() >= 35, "almost everything is in the panel: {}", seen.len());

        // Tools: monitor and quick actions, which can be removed.
        let tools = Layout::new(0, Tab::Tools);
        let mut quick = Vec::new();
        walk(&cfg, &tools, &mut |el| if let El::Quick { rect, action } = el { quick.push((rect, action)) });
        assert_eq!(quick.iter().map(|(_, a)| *a).collect::<Vec<_>>(), QuickAction::ALL);
        for (r, action) in quick {
            let (x, y) = center(r);
            assert_eq!(hit_test(&cfg, &tools, x, y), Some(Action::Quick(action)));
        }
        assert_eq!(hit_test(&cfg, &tools, 1.0, 1.0), None);
    }

    /// Each row has a name of its own to be saved with.
    #[test]
    fn icons_are_not_repeated() {
        let cfg = Config::default();
        for tab in Tab::ALL {
            let mut seen = std::collections::HashMap::new();
            for row in all_tab_rows(&cfg, tab) {
                let Some((_, label, icon)) = row_info(&cfg, row.id()) else { continue };
                // The monitor appears twice: its view and its switch.
                if let Some(other) = seen.insert(icon, label.clone()).filter(|other| *other != label) {
                    panic!("{tab:?}: “{other}” and “{label}” have the same icon ({:X})", icon as u32);
                }
            }
        }
        let tabs: std::collections::HashSet<char> = Tab::ALL.iter().map(|t| t.icon()).collect();
        assert_eq!(tabs.len(), Tab::ALL.len());
    }

    #[test]
    fn rows_have_their_own_name() {
        let cfg = Config::default();
        let mut ids: Vec<_> = Tab::ALL.into_iter().flat_map(|tab| row_ids(&cfg, tab)).collect();
        assert!(ids.iter().all(|id| !id.is_empty()), "{ids:?}");
        ids.sort_unstable();
        assert!(ids.windows(2).all(|w| w[0] != w[1]), "{ids:?}");
    }

    #[test]
    fn the_panel_follows_the_chosen_order() {
        let mut cfg = Config::default();
        let full = walk(&cfg, &lay(0), &mut |_| {});
        // Tabs: Tools first and without Alerts.
        cfg.panel.tabs.move_next_to(&Tab::ALL, Tab::id, Tab::Tools, Tab::General, false);
        cfg.panel.tabs.toggle("alerts");
        let tabs = shown_tabs(&cfg);
        assert_eq!((tabs.len(), tabs[0], tabs[1]), (7, Tab::Tools, Tab::General));
        assert_eq!(Tab::Tools.step(&cfg, false), Tab::Utilities, "the arrows follow the new order");
        // Rows: start with Windows at the top, without profiles.
        let ids = row_ids(&cfg, Tab::General);
        cfg.panel.rows.move_next_to(&ids, |id| id, "autostart", "keep_awake", false);
        cfg.panel.rows.toggle("profile");
        assert_eq!(focus_order(&cfg, &lay(0))[7], Action::Toggle(Field::Autostart));
        assert_eq!(hidden_rows(&cfg), [(Tab::General, "profile")]);
        assert!(toggle_commands(&cfg).iter().any(|c| c.0 == Field::Autostart), "the launcher doesn't change");
        // Buttons: only two, and with none the row doesn't appear.
        for action in [QuickAction::Theme, QuickAction::CopyText, QuickAction::Cleaning] {
            cfg.panel.actions.toggle(action.id());
        }
        assert_eq!(shown_actions(&cfg), [QuickAction::EmptyBin, QuickAction::DesktopIcons]);
        cfg.panel.actions.toggle("empty_bin");
        cfg.panel.actions.toggle("desktop_icons");
        assert!(!shown_rows(&cfg, Tab::Tools).iter().any(|r| matches!(r, Row::Actions)));
        // A tab without rows doesn't appear; without any, the footer is left.
        for id in row_ids(&cfg, Tab::Input) {
            cfg.panel.rows.toggle(id);
        }
        assert!(!shown_tabs(&cfg).contains(&Tab::Input));
        for tab in shown_tabs(&cfg) {
            cfg.panel.tabs.toggle(tab.id());
        }
        assert_eq!(focus_order(&cfg, &lay(0)), [Action::OpenSettings, Action::TogglePause, Action::Quit]);
        assert!(walk(&cfg, &lay(0), &mut |_| {}) < full);
    }

    #[test]
    fn clicking_a_tab_switches_it() {
        let cfg = Config::default();
        let mut panel = Panel::new(HWND::default()).unwrap();
        panel.open = true;
        let mut target = None;
        walk(&cfg, &panel.layout(), &mut |el| {
            if let El::Tab { rect, tab: Tab::Desktop, .. } = el {
                target = Some(rect);
            }
        });
        let (x, y) = center(target.unwrap());
        assert_eq!(panel.on_click(x, y, &cfg), None, "switching tabs isn't a change of settings");
        assert_eq!(panel.tab, Tab::Desktop);
        // ← → on a tab go through the group.
        panel.focus = Some(Action::Tab(Tab::Desktop));
        assert_eq!(panel.on_key(Key::Right, &cfg), None);
        assert_eq!(panel.tab, Tab::Tools);
        assert_eq!(panel.on_key(Key::Right, &cfg), None);
        assert_eq!(panel.tab, Tab::Utilities);
        assert_eq!(panel.on_key(Key::Right, &cfg), None);
        assert_eq!(panel.tab, Tab::General, "it wraps around");
    }

    #[test]
    fn pinned_row_appears_only_with_pinned_windows() {
        let cfg = Config::default();
        let count = |pinned| {
            let mut n = None;
            walk(&cfg, &lay(pinned), &mut |el| if let El::Pinned { count, button, .. } = el { n = Some((count, button)) });
            n
        };
        assert!(count(0).is_none());
        let (n, button) = count(2).expect("row of pinned windows");
        assert_eq!(n, 2);
        let (x, y) = center(button);
        assert_eq!(hit_test(&cfg, &lay(2), x, y), Some(Action::Unpin(None)));
        assert!(walk(&cfg, &lay(2), &mut |_| {}) > walk(&cfg, &lay(0), &mut |_| {}), "the panel grows with the row");
        // What it lays out is what there was when opening.
        let mut panel = Panel::new(HWND::default()).unwrap();
        panel.set_pinned(3);
        assert_eq!(panel.layout().pinned, 0);
        panel.pinned_shown = panel.pinned;
        assert_eq!(panel.layout().pinned, 3);
    }

    #[test]
    fn keyboard_walks_rows() {
        let cfg = Config::default();
        let mut panel = Panel::new(HWND::default()).unwrap();
        panel.open = true;
        assert_eq!(panel.on_key(Key::Activate, &cfg), None, "the first Enter only focuses");
        assert_eq!(panel.focus, Some(Action::Tab(Tab::General)), "it starts on the tabs");
        panel.focus = Some(Action::Tab(*Tab::ALL.last().unwrap()));
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Open(Choice::Profile)), "Tab jumps from the tabs to the first row");
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Toggle(Field::KeepAwake)));
        assert_eq!(panel.on_key(Key::Activate, &cfg), Some(Action::Toggle(Field::KeepAwake)));
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Open(Choice::AwakeFor)));
        assert_eq!(panel.on_key(Key::Right, &cfg), Some(Action::Step(Choice::AwakeFor, true)));
        panel.focus = Some(Action::Tab(Tab::General));
        assert_eq!(panel.on_key(Key::Previous, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Quit), "Shift+Tab from the first goes to the last");
        assert_eq!(panel.on_key(Key::Previous, &cfg), None);
        assert_eq!(panel.focus, Some(Action::TogglePause));
    }

    #[test]
    fn disabled_rows_ignore_focus() {
        let mut cfg = Config::default();
        cfg.keep_awake.enabled = false;
        let order = focus_order(&cfg, &lay(0));
        // Duration always works (it is chosen before turning it on), so it stays in the
        // focus order.
        assert!(order.contains(&Action::Open(Choice::AwakeFor)));
        assert_eq!(order.first(), Some(&Action::Tab(Tab::General)));
        assert!(!order.contains(&Action::Toggle(Field::KeepDisplay)), "it depends on keep awake");
        assert_eq!(order.last(), Some(&Action::Quit));
    }

    #[test]
    fn dropdown_opens_chooses_and_closes() {
        let mut cfg = Config::default();
        let mut panel = Panel::new(HWND::default()).unwrap();
        panel.open = true;
        // Keyboard: Enter opens, ↓ goes down, Enter chooses.
        panel.focus = Some(Action::Open(Choice::AwakeFor));
        assert_eq!(panel.on_key(Key::Activate, &cfg), None);
        assert_eq!(panel.menu.map(|m| m.highlight), Some(Some(0)), "it highlights the current option");
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.on_key(Key::Activate, &cfg), Some(Action::Choose(Choice::AwakeFor, 1)));
        assert!(panel.menu.is_none());
        Choice::AwakeFor.choose(&mut cfg, 1);
        assert_eq!(Choice::AwakeFor.value(&cfg), "30 min");
        // Escape closes only the menu.
        panel.focus = Some(Action::Open(Choice::AwakeFor));
        panel.on_key(Key::Activate, &cfg);
        assert!(panel.close_menu());
        assert!(!panel.close_menu());
        // Mouse: a click on the row opens; a click on an option chooses; a click
        // outside closes.
        let lay = lay(0);
        let (menu, options) = menu_layout(&cfg, &lay, Choice::AwakeFor).unwrap();
        assert_eq!(options.len(), AWAKE_DURATIONS.len());
        let bottom = walk(&cfg, &lay, &mut |_| {});
        assert!(menu.top >= lay.top && menu.bottom <= bottom - FOOTER, "the menu fits: {menu:?}");
        let mut row = None;
        walk(&cfg, &lay, &mut |el| {
            if let El::Choice { rect, choice: Choice::AwakeFor, .. } = el {
                row = Some(rect);
            }
        });
        let row = row.unwrap();
        assert_eq!(panel.on_click(row.right - 20.0, (row.top + row.bottom) / 2.0, &cfg), None);
        assert!(panel.menu.is_some());
        let pick = options[3];
        assert_eq!(panel.on_click(pick.left + 40.0, (pick.top + pick.bottom) / 2.0, &cfg), Some(Action::Choose(Choice::AwakeFor, 3)));
        panel.on_click(row.right - 20.0, (row.top + row.bottom) / 2.0, &cfg);
        assert_eq!(panel.on_click(1.0, 1.0, &cfg), None);
        assert!(panel.menu.is_none());
    }

    #[test]
    fn choices_step_and_follow_their_switch() {
        let mut cfg = Config::default();
        Choice::AwakeFor.step(&mut cfg, false);
        assert_eq!(Choice::AwakeFor.value(&cfg), "4 h");
        assert!(!Choice::Corner(Corner::TopLeft).enabled(&cfg), "without hot corners, their rows are disabled");
        Choice::Corner(Corner::TopLeft).step(&mut cfg, true);
        assert_eq!(Choice::Corner(Corner::TopLeft).value(&cfg), "Show the desktop");
        assert_eq!(Choice::ThemeMode.value(&cfg), "With the sun");
        Choice::ThemeMode.choose(&mut cfg, 1);
        assert_eq!(Choice::ThemeMode.value(&cfg), "At 07:00 and 20:00");
    }
}
