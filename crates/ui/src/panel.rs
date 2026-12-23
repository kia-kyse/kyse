//! Panel de ajustes que se despliega sobre el botón de la barra de tareas.
//!
//! Sigue el lenguaje de los menús flotantes de Windows 11: sigue el modo
//! claro/oscuro del sistema, iconos monocromos, interruptores con el color de
//! énfasis del usuario y un pie con un segundo neutro. Todos los colores
//! salen de [`crate::theme`].
//!
//! Las categorías son pestañas con icono bajo la cabecera; solo se ve una a
//! la vez. El panel mide siempre lo mismo (lo que la pestaña más alta) para
//! que la fila de iconos no se mueva bajo el ratón al cambiar de pestaña.
//!
//! Qué pestañas, filas y botones salen, y en qué orden, lo elige cada uno en
//! Ajustes › Panel rápido ([`crate::editor`]), que lo enseña con este dibujo.
//!
//! Teclado: Tab / Mayús+Tab y las flechas recorren los controles; las
//! pestañas y las posiciones de la isla son grupos de radio (una parada de
//! Tab, ← → eligen). Espacio o Intro activan, y en una fila de opciones abren
//! su menú desplegable (↑ ↓ eligen, Intro confirma, Escape cierra el menú).
//! Escape, sin menú abierto, cierra el panel.

use kyse_core::i18n::percent;
use std::time::Instant;

use anyhow::Result;
use kyse_core::text::pretty_hotkey;
use kyse_core::shortcuts::Shortcut;
use kyse_core::modules::Module;
use kyse_core::{BarFace, BarStyle, ButtonAction, CopilotKey, SelfUpdate, DesktopKeys, Language,
    AccentColor, ColorFormat, DockHide, DockPosition, IslandDisplay, IslandOpen, LauncherColor, LauncherIcon, LauncherPlace, LauncherSide, PeekKey, PillPosition,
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
/// Margen transparente alrededor del panel para la sombra.
const SH: f32 = 28.0;
/// Aire sobre la primera fila.
const TOP_PAD: f32 = 8.0;
const FOOTER: f32 = 60.0;
/// Fila de opciones (sin subtítulo): algo más baja que un interruptor.
const CHOICE_ROW: f32 = 40.0;
const GAP_TO_BAR: f32 = 8.0;
/// Menú desplegable.
const MENU_W: f32 = 236.0;
const OPTION_H: f32 = 32.0;
/// Ancho fijo de los botones desplegables, para que queden en columna.
const CHOICE_W: f32 = 160.0;

/// El desplegable se encoge si el nombre de la fila es largo y crece si lo
/// largo son sus opciones (cada idioma pide lo suyo).
fn choice_width(choice: Choice, cfg: &Config) -> f32 {
    use crate::gfx::width;
    let room = PW - 8.0 - 44.0 - 16.0;
    let label = width(Font::Label, choice.label());
    let widest = choice.options(cfg).iter().map(|o| width(Font::Body, o)).fold(0.0, f32::max);
    (widest + 42.0).max(CHOICE_W).min((room - label - 2.0).max(110.0))
}
/// Ancho de "Pausar" y "Salir" en el pie; el resto es "Ajustes".
const QUIT_W: f32 = 96.0;

/// Kyse en pausa (lo pone la app): el pie ofrece reanudar.
pub(crate) static PAUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub(crate) fn paused() -> bool {
    PAUSED.load(std::sync::atomic::Ordering::Relaxed)
}

/// Claude Code le cuenta a Kyse sus límites (lo dice la app).
pub(crate) static CLAUDE_LIMITS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// El perfil puesto ahora, aunque lo haya puesto una regla (lo dice la app).
static PROFILE: std::sync::RwLock<Option<String>> = std::sync::RwLock::new(None);

pub(crate) fn set_active_profile(name: Option<String>) {
    if let Ok(mut current) = PROFILE.write() {
        *current = name;
    }
}

/// Las pantallas conectadas (identificador y nombre), que dice la app.
static SCREENS: std::sync::RwLock<Vec<(String, String)>> = std::sync::RwLock::new(Vec::new());
/// La que se ajusta en Barra de tareas; `None`: todas.
static BAR_SCREEN: std::sync::RwLock<Option<(String, String)>> = std::sync::RwLock::new(None);

pub(crate) fn set_screens(screens: Vec<(String, String)>) {
    if let Ok(mut current) = SCREENS.write() {
        *current = screens;
    }
}

/// Las conectadas y las que tienen aspecto propio aunque ahora no estén.
fn bar_screens(c: &Config) -> Vec<(String, String)> {
    let mut list = SCREENS.read().map(|s| s.clone()).unwrap_or_default();
    for own in &c.bar.screens {
        if !list.iter().any(|(id, _)| id.eq_ignore_ascii_case(&own.screen)) {
            list.push((own.screen.clone(), own.name.clone()));
        }
    }
    list
}

/// Con una sola pantalla no hay nada que elegir.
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

fn bar_face(c: &Config) -> BarFace {
    c.bar.face(bar_screen(c).as_ref().map(|(id, _)| id.as_str()))
}

fn set_bar_face(c: &mut Config, change: impl FnOnce(&mut BarFace)) {
    let screen = bar_screen(c);
    let mut face = bar_face(c);
    change(&mut face);
    c.bar.set_face(screen.as_ref().map(|(id, name)| (id.as_str(), name.as_str())), face);
}

/// Su puesto en la lista.
pub(crate) fn active_profile(c: &Config) -> Option<usize> {
    let name = PROFILE.read().ok()?.clone()?;
    c.profiles.list.iter().position(|p| p.name == name)
}

/// Fila del monitor del sistema y fila de acciones rápidas.
const STATS_H: f32 = 52.0;
const ACTIONS_H: f32 = 72.0;
/// Fila de pestañas y nombre de la pestaña abierta.
const TABS_H: f32 = 44.0;
const TITLE_H: f32 = 30.0;

/// Interruptores del panel y su campo en la configuración.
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
    /// Oculta, reaparece al pasar el ratón.
    IslandRevealHover,
    IslandFullscreen,
    /// Píldora de avisos con la isla apagada.
    NoticePill,
    HotCorners,
    BarLook,
    BarHideLine,
    BarNormalMaximized,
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
    MonitorControl,
    PinCapture,
    SearchApps,
    SearchFiles,
    SearchMath,
    SearchMoney,
    Reminders,
    ConvertImages,
    TidyDownloads,
    EjectUsb,
    AppTime,
    BluetoothAudio,
    Notifications,
    NotificationCodes,
    VirtualDesktops,
    AgentAlerts,
}

impl Field {
    pub(crate) const ALL: [Field; 114] = [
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
        Field::MonitorControl,
        Field::PinCapture,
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
            Field::SearchApps => c.tools.search_apps,
            Field::SearchFiles => c.tools.search_files,
            Field::SearchMath => c.tools.search_math,
            Field::SearchMoney => c.tools.search_money,
            Field::Reminders => c.tools.reminders,
            Field::ConvertImages => c.tools.convert_images,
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
            Field::SearchApps => &mut c.tools.search_apps,
            Field::SearchFiles => &mut c.tools.search_files,
            Field::SearchMath => &mut c.tools.search_math,
            Field::SearchMoney => &mut c.tools.search_money,
            Field::Reminders => &mut c.tools.reminders,
            Field::ConvertImages => &mut c.tools.convert_images,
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

    /// Las opciones que dependen de otra se desactivan cuando esa está apagada.
    /// La función instalable a la que pertenece (si se quita, no se ve).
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
            DockEnabled | DockRunning | DockIndicators | DockLabels | DockBounce | DockAttention => Module::Dock,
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
            Autostart | Launcher | LauncherBackground | Animations => return None,
        })
    }

    /// Visible: su función está instalada (y, si es de la isla, también la isla).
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
            Field::HistoryImages => c.clipboard.history,
            Field::IslandRevealHover => c.island.enabled && c.island.hide_when_idle,
            Field::Downloads | Field::LaptopBattery | Field::Notifications | Field::AgentAlerts => c.island.notices_on(),
            Field::NotificationCodes => c.island.notices_on() && c.island.notifications,
            Field::SearchApps | Field::SearchFiles | Field::SearchMath | Field::SearchMoney => c.tools.command_bar,
            Field::Lyrics => c.island.enabled && c.island.show_media,
            Field::Calendar => c.island.enabled,
            Field::LyricsOnline => c.island.enabled && c.island.show_media && c.island.lyrics,
            Field::IslandInCaptures => c.island.enabled || c.island.notice_pill,
            Field::CalendarCountdown | Field::CalendarTimeLeft => c.island.enabled && c.calendar.enabled,
            Field::LauncherBackground => c.taskbar.launcher,
            Field::BarHideLine | Field::BarNormalMaximized => c.bar.enabled,
            Field::DockRunning | Field::DockIndicators | Field::DockLabels | Field::DockBounce | Field::DockAttention => c.dock.enabled,
            Field::MediaSpotify | Field::MediaYouTubeMusic | Field::MediaYouTube | Field::MediaWeb | Field::MediaApps => {
                c.island.enabled && c.island.show_media
            }
            _ => true,
        }
    }
}

/// Filas con un valor que se elige de una lista (menú desplegable).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    AwakeFor,
    Corner(Corner),
    ThemeMode,
    /// Duración del temporizador (o pomodoro).
    TimerFor,
    /// Cuánto dura el modo limpieza.
    CleaningFor,
    /// Icono y color del botón de la barra.
    LauncherIcon,
    LauncherColor,
    /// En qué parte de la barra va el botón.
    LauncherPlace,
    /// Lado del botón respecto a la isla en la barra.
    LauncherSide,
    /// Dónde sale la píldora de avisos.
    PillPosition,
    /// Qué muestra la isla en reposo, cómo se abre y en qué pantalla va.
    IslandOpen,
    IslandDisplay,
    /// Dónde va el Dock y cuándo se esconde.
    DockPosition,
    DockHide,
    /// Modo y color de énfasis de las ventanas de Kyse.
    UiTheme,
    Accent,
    /// Formato del color copiado.
    ColorFormat,
    /// Reparto de la pantalla en zonas.
    ZoneLayout,
    /// Tecla de la vista previa.
    PeekKey,
    /// Aspecto y color de la barra de tareas.
    BarStyle,
    BarColor,
    Language,
    /// Qué pantalla se ajusta en Barra de tareas. No es configuración.
    BarScreen,
    /// El perfil puesto (o ninguno). Lo cambia la app, no la configuración.
    Profile,
    /// Qué hace un botón lateral del ratón (`true`: el de adelante).
    MouseButton(bool),
    CopilotKey,
    /// Qué hacer con las versiones nuevas de Kyse.
    SelfUpdate,
    /// Las teclas que, con un número, llevan a un escritorio.
    DesktopKeys,
    /// Un número de una lista (segundos, porcentaje…).
    Num(Num),
}

/// Ajustes numéricos que se eligen de una lista.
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

/// Un valor que se elige con un slider en Ajustes.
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
            Slider::IslandRoundness => t!("Redondeo de las esquinas"),
            Slider::DockSize => t!("Tamaño de los iconos"),
            Slider::DockMagnification => t!("Ampliación"),
            Slider::DockOpacity => t!("Opacidad del fondo"),
            Slider::BarOpacity => t!("Intensidad del color"),
        }
    }

    pub(crate) fn sub(self) -> &'static str {
        match self {
            Slider::IslandRoundness => t!("De píldora a casi cuadrada. La isla cambia mientras arrastras"),
            Slider::DockSize => t!("En reposo. Si no caben, se encogen solos"),
            Slider::DockMagnification => t!("Cuánto crecen bajo el ratón. Al 0 %, nada"),
            Slider::DockOpacity => t!("Del todo transparente a sólido"),
            Slider::BarOpacity => t!("Al 0 % casi no se nota; al 100 %, color sólido"),
        }
    }

    /// Mínimo, máximo y paso (el de las flechas y al que se redondea).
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

    /// Lleva una vista previa encima de la barra.
    pub(crate) fn has_preview(self) -> bool {
        matches!(self, Slider::IslandRoundness | Slider::DockSize)
    }

    /// La función a la que pertenece.
    pub(crate) fn module(self) -> Module {
        match self {
            Slider::IslandRoundness => Module::Island,
            Slider::DockSize | Slider::DockMagnification | Slider::DockOpacity => Module::Dock,
            Slider::BarOpacity => Module::TaskbarLook,
        }
    }

    /// El valor en la fracción `t` (0–1) del recorrido, redondeado al paso.
    pub(crate) fn at(self, t: f32) -> u32 {
        let (min, max, step) = self.range();
        let raw = min as f32 + (max - min) as f32 * t.clamp(0.0, 1.0);
        ((raw / step as f32).round() as u32 * step).clamp(min, max)
    }

    /// Un paso más (`true`) o menos.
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
        assert_eq!(s.get(&c), 100, "de fábrica, píldora");
        assert_eq!(s.stepped(&c, true), 100);
        assert_eq!(s.stepped(&c, false), 95);
        s.set(&mut c, 400);
        assert_eq!(s.get(&c), 100);
        // 100 % es la forma de siempre; 0 % casi cuadrada pero no en punta.
        assert_eq!(crate::island::corner_radius(34.0, 100), 17.0);
        assert_eq!(crate::island::corner_radius(80.0, 100), 26.0);
        assert_eq!(crate::island::corner_radius(80.0, 0), 3.0);
    }
}

impl Num {
    fn label(self) -> &'static str {
        match self {
            Num::NoticeSeconds => t!("Duración de los avisos"),
            Num::VolumeStep => t!("Paso de volumen de la rueda"),
            Num::BatteryThreshold => t!("Avisar por debajo de"),
            Num::CornerDelay => t!("Espera en la esquina"),
            Num::QuitHold => t!("Cuánto mantener"),
            Num::FocusDelay => t!("Espera antes de activar"),
            Num::ClickFilter => t!("Ignorar clics más seguidos que"),
            Num::KeyFilter => t!("Ignorar repeticiones más seguidas que"),
            Num::HistorySize => t!("Cuántos guarda"),
            Num::ZoneGap => t!("Separación entre zonas"),
            Num::RemindMinutes => t!("Avisar"),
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
            Num::CornerDelay if v == 0 => t!("Ninguna").into(),
            Num::CornerDelay | Num::QuitHold | Num::FocusDelay | Num::ClickFilter | Num::KeyFilter => {
                if v >= 1000 && v.is_multiple_of(1000) {
                    tf!("{} s", v / 1000)
                } else if v >= 1000 {
                    tf!("{} s", kyse_core::i18n::decimal(v as f64 / 1000.0, 1))
                } else {
                    tf!("{v} ms")
                }
            }
            Num::HistorySize => tf!("{v} elementos"),
            Num::ZoneGap if v == 0 => t!("Ninguna").into(),
            Num::ZoneGap => format!("{v} px"),
            Num::RemindMinutes if v == 0 => t!("Al empezar").into(),
            Num::RemindMinutes => tf!("{v} min antes"),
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

    /// La opción más cercana a lo guardado (por si se editó a mano).
    fn index(self, c: &Config) -> usize {
        let v = self.get(c);
        let values = self.values();
        (0..values.len()).min_by_key(|&i| values[i].abs_diff(v)).unwrap_or(0)
    }
}

impl Choice {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Choice::AwakeFor => t!("Duración"),
            Choice::Corner(corner) => corner.label(),
            Choice::ThemeMode => t!("Cuándo cambia"),
            Choice::TimerFor => t!("Cuenta atrás de"),
            Choice::CleaningFor => t!("Duración de la limpieza"),
            Choice::LauncherIcon => t!("Icono"),
            Choice::LauncherPlace => t!("Posición del botón"),
            Choice::LauncherSide => t!("Con la isla en la barra"),
            Choice::PillPosition => t!("Posición de la píldora"),
            Choice::IslandOpen => t!("Cómo se abre"),
            Choice::IslandDisplay => t!("Pantalla"),
            Choice::DockPosition => t!("Posición en la pantalla"),
            Choice::DockHide => t!("Ocultar solo"),
            Choice::UiTheme => t!("Modo"),
            Choice::Accent => t!("Color de énfasis"),
            Choice::LauncherColor => t!("Color del icono"),
            Choice::ColorFormat => t!("Formato del color"),
            Choice::ZoneLayout => t!("Zonas"),
            Choice::PeekKey => t!("Tecla"),
            Choice::BarStyle => t!("Aspecto"),
            Choice::BarColor => t!("Color"),
            Choice::BarScreen => t!("Pantalla"),
            Choice::Language => t!("Idioma"),
            Choice::Profile => t!("Perfil"),
            Choice::MouseButton(false) => t!("Botón de atrás"),
            Choice::MouseButton(true) => t!("Botón de adelante"),
            Choice::CopilotKey => t!("Tecla Copilot"),
            Choice::SelfUpdate => t!("Versiones nuevas de Kyse"),
            Choice::DesktopKeys => t!("Teclas"),
            Choice::Num(n) => n.label(),
        }
    }

    pub(crate) fn options(self, c: &Config) -> Vec<String> {
        match self {
            Choice::AwakeFor => AWAKE_DURATIONS.iter().map(|&m| awake_duration_label(m)).collect(),
            Choice::Corner(_) => CornerAction::ALL.iter().map(|a| a.label().to_string()).collect(),
            Choice::ThemeMode => {
                vec![t!("Con el sol").into(), tf!("A las {} y {}", c.auto_theme.light_at, c.auto_theme.dark_at)]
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
            Choice::UiTheme => UiTheme::ALL.iter().map(|t| t.label().to_string()).collect(),
            Choice::Accent => AccentColor::ALL
                .iter()
                .map(|a| match a {
                    // Un tema de colores trae el suyo.
                    AccentColor::Windows if c.appearance.theme.colors().is_some() => t!("El del tema").to_string(),
                    a => a.label().to_string(),
                })
                .collect(),
            Choice::LauncherColor => LauncherColor::ALL.iter().map(|c| c.label().to_string()).collect(),
            Choice::ColorFormat => ColorFormat::ALL.iter().map(|f| f.label().to_string()).collect(),
            Choice::ZoneLayout => ZoneLayout::ALL.iter().map(|z| z.label().to_string()).collect(),
            Choice::PeekKey => PeekKey::ALL.iter().map(|k| k.label().to_string()).collect(),
            Choice::BarStyle => BarStyle::ALL.iter().map(|b| b.label().to_string()).collect(),
            Choice::BarColor => LauncherColor::ALL.iter().map(|c| c.label().to_string()).collect(),
            Choice::Language => Language::ALL.iter().map(|l| l.label().to_string()).collect(),
            Choice::BarScreen => {
                let name = |(i, (_, name)): (usize, (String, String))| if name.is_empty() { tf!("Pantalla {}", i + 1) } else { format!("{}: {name}", i + 1) };
                std::iter::once(t!("Todas").to_string()).chain(bar_screens(c).into_iter().enumerate().map(name)).collect()
            }
            Choice::Profile => std::iter::once(t!("Ninguno").to_string()).chain(c.profiles.list.iter().map(|p| p.name.clone())).collect(),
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
            Choice::UiTheme => UiTheme::ALL.iter().position(|&t| t == c.appearance.theme).unwrap_or(0),
            Choice::Accent => AccentColor::ALL.iter().position(|&a| a == c.appearance.accent).unwrap_or(0),
            Choice::LauncherColor => LauncherColor::ALL.iter().position(|&k| k == c.taskbar.launcher_color).unwrap_or(0),
            Choice::ColorFormat => ColorFormat::ALL.iter().position(|&f| f == c.tools.color_format).unwrap_or(0),
            Choice::ZoneLayout => ZoneLayout::ALL.iter().position(|&z| z == c.zones.layout).unwrap_or(0),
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
            Choice::DockPosition | Choice::DockHide => c.dock.enabled,
            Choice::LauncherSide => {
                crate::launcher::at_start(c) && c.island.enabled && c.island.position == kyse_core::IslandPosition::TaskbarLeft
            }
            Choice::UiTheme | Choice::Accent => true,
            Choice::ColorFormat => c.tools.color_picker,
            Choice::ZoneLayout => c.zones.enabled,
            Choice::PeekKey => c.clipboard.peek,
            Choice::BarStyle | Choice::BarScreen => c.bar.enabled,
            Choice::BarColor => c.bar.enabled && bar_face(c).style != BarStyle::Clear,
            Choice::MouseButton(_) | Choice::CopilotKey | Choice::SelfUpdate => true,
            Choice::DesktopKeys => c.desktops.enabled,
            Choice::Num(n) => n.enabled(c),
        }
    }

    /// Muestra de color de una opción (fondo y color), si las de esta lista la llevan.
    pub(crate) fn sample(self, index: usize, c: &Config) -> Option<(crate::gfx::Color, crate::gfx::Color)> {
        match self {
            Choice::UiTheme => UiTheme::ALL.get(index).map(|&t| Palette::preview(t, AccentColor::Windows)),
            Choice::Accent => AccentColor::ALL.get(index).map(|&a| Palette::preview(c.appearance.theme, a)),
            _ => None,
        }
    }

    /// Elige la opción `index` de [`Choice::options`].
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
            Choice::UiTheme => c.appearance.theme = UiTheme::ALL[index.min(UiTheme::ALL.len() - 1)],
            Choice::Accent => c.appearance.accent = AccentColor::ALL[index.min(AccentColor::ALL.len() - 1)],
            Choice::LauncherColor => c.taskbar.launcher_color = LauncherColor::ALL[index.min(LauncherColor::ALL.len() - 1)],
            Choice::ColorFormat => c.tools.color_format = ColorFormat::ALL[index.min(ColorFormat::ALL.len() - 1)],
            Choice::ZoneLayout => c.zones.layout = ZoneLayout::ALL[index.min(ZoneLayout::ALL.len() - 1)],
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

    /// La función instalable a la que pertenece (si se quita, no se ve).
    pub(crate) fn module(self) -> Option<Module> {
        Some(match self {
            Choice::AwakeFor => Module::KeepAwake,
            Choice::Corner(_) => Module::HotCorners,
            Choice::ThemeMode => Module::AutoTheme,
            Choice::TimerFor => Module::Timer,
            Choice::CleaningFor => Module::Cleaning,
            Choice::ColorFormat => Module::ColorPicker,
            Choice::ZoneLayout | Choice::Num(Num::ZoneGap) => Module::Zones,
            Choice::PeekKey => Module::Peek,
            Choice::BarStyle | Choice::BarColor | Choice::BarScreen => Module::TaskbarLook,
            Choice::DockPosition | Choice::DockHide => Module::Dock,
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

    /// Opción siguiente o anterior (← → sobre la fila), dando la vuelta.
    pub fn step(self, c: &mut Config, forward: bool) {
        let n = self.options(c).len();
        let i = self.selected(c);
        self.choose(c, if forward { (i + 1) % n } else { (i + n - 1) % n });
    }
}

/// Categorías del panel rápido: una fila de iconos arriba y una sola a la
/// vista. Lo mismo, con más explicación, está en la ventana de Ajustes.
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
            Tab::Alerts => t!("Avisos en la isla"),
            Tab::Shortcuts => t!("Atajos de teclado"),
            Tab::Input => t!("Ratón y teclado"),
            Tab::Desktop => t!("Escritorio"),
            Tab::Tools => t!("Herramientas"),
            Tab::Utilities => t!("Utilidades"),
        }
    }

    /// El nombre con el que se guarda.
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

    /// La de al lado, entre las que se ven.
    fn step(self, cfg: &Config, forward: bool) -> Tab {
        let tabs = shown_tabs(cfg);
        let n = tabs.len();
        let Some(i) = tabs.iter().position(|t| *t == self) else { return tabs.first().copied().unwrap_or(self) };
        tabs[if forward { (i + 1) % n } else { (i + n - 1) % n }]
    }
}

/// Interruptores instalados (uno por campo), con su nombre e icono: los
/// comandos "activar/desactivar" del buscador.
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

/// Las filas de una pestaña, sin las de funciones quitadas (pero con las que
/// se hayan escondido).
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

/// Si se ve una fila. El monitor y las acciones ya tenían su interruptor.
pub(crate) fn row_shown(cfg: &Config, id: &str) -> bool {
    match id {
        STATS => cfg.tools.monitor_in_panel,
        ACTIONS => cfg.tools.quick_actions,
        _ => cfg.panel.rows.shows(id),
    }
}

/// Los nombres de todas las filas de una pestaña, en su orden de fábrica.
pub(crate) fn row_ids(cfg: &Config, tab: Tab) -> Vec<&'static str> {
    all_tab_rows(cfg, tab).iter().map(Row::id).collect()
}

/// Lo que se ve en una pestaña, en el orden elegido.
fn shown_rows(cfg: &Config, tab: Tab) -> Vec<Row> {
    let mut rows = tab_rows(cfg, tab);
    rows.retain(|row| row_shown(cfg, row.id()) && (!matches!(row, Row::Actions) || !shown_actions(cfg).is_empty()));
    if !cfg.panel.rows.order.is_empty() {
        let order = cfg.panel.rows.sorted(&row_ids(cfg, tab), |id| id);
        rows.sort_by_key(|row| order.iter().position(|id| *id == row.id()));
    }
    rows
}

/// Las pestañas que se ven, en el orden elegido; las vacías no salen.
pub(crate) fn shown_tabs(cfg: &Config) -> Vec<Tab> {
    let mut tabs = cfg.panel.tabs.visible(&Tab::ALL, Tab::id);
    tabs.retain(|&tab| !shown_rows(cfg, tab).is_empty());
    tabs
}

pub(crate) fn shown_actions(cfg: &Config) -> Vec<QuickAction> {
    cfg.panel.actions.visible(&QuickAction::ALL, QuickAction::id)
}

/// Cuántas filas instaladas tiene una pestaña, escondidas o no.
pub(crate) fn installed_rows(cfg: &Config, tab: Tab) -> usize {
    tab_rows(cfg, tab).len()
}

/// Las filas instaladas que se han escondido, con su pestaña.
pub(crate) fn hidden_rows(cfg: &Config) -> Vec<(Tab, &'static str)> {
    Tab::ALL
        .into_iter()
        .flat_map(|tab| tab_rows(cfg, tab).into_iter().map(move |row| (tab, row.id())))
        .filter(|(_, id)| !row_shown(cfg, id))
        .collect()
}

/// La pestaña de una fila, con el nombre y el icono de la fila.
pub(crate) fn row_info(cfg: &Config, id: &str) -> Option<(Tab, String, char)> {
    Tab::ALL.into_iter().find_map(|tab| {
        let row = all_tab_rows(cfg, tab).into_iter().find(|row| row.id() == id)?;
        let (label, icon) = match row {
            Row::Toggle { label, icon, .. } => (label.to_string(), icon),
            Row::Choice { choice, icon } => {
                // Las que van debajo de otra no enseñan icono en la pestaña.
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
            Row::Stats => (t!("Monitor del sistema").to_string(), glyph::DIAGNOSTIC),
            Row::Actions => (t!("Acciones rápidas").to_string(), glyph::SPARKLE),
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
            t(Field::KeepAwake, glyph::COFFEE, t!("Mantener despierto"), Some(t!("Evita que el PC se suspenda"))),
            Row::Choice { choice: Choice::AwakeFor, icon: Some(glyph::CLOCK) },
            t(Field::KeepDisplay, glyph::DISPLAY, t!("Pantalla siempre encendida"), None),
            t(Field::Timer, glyph::STOPWATCH, t!("Temporizador"), Some(t!("La cuenta atrás se ve en la isla"))),
            Row::Choice { choice: Choice::TimerFor, icon: None },
            t(Field::Autostart, glyph::POWER, t!("Iniciar con Windows"), None),
        ],
        Tab::Island => vec![
            t(Field::IslandEnabled, glyph::EYE, t!("Mostrar la isla"), Some(t!("Lo que suena, avisos y el reloj"))),
            t(Field::IslandMedia, glyph::MUSIC, t!("Lo que suena"), None),
            t(Field::IslandMusicBars, glyph::EQUALIZER, t!("Barras al ritmo de la música"), None),
            t(Field::IslandScroll, glyph::UP_DOWN, t!("Rueda: volumen y brillo"), None),
            t(Field::IslandShelf, glyph::BOOKSHELF, t!("Estante de archivos"), None),
            t(Field::IslandHideIdle, glyph::EYE_OFF, t!("Ocultar cuando no hay nada"), None),
            t(Field::IslandFullscreen, glyph::FULLSCREEN, t!("Ocultar en pantalla completa"), None),
        ],
        Tab::Alerts => vec![
            t(Field::IslandVolume, glyph::VOLUME, t!("Volumen"), None),
            t(Field::IslandLockKeys, glyph::CAPS_LOCK, t!("Bloq Mayús y Bloq Num"), None),
            t(Field::IslandPrivacy, glyph::MICROPHONE, t!("Micrófono y cámara en uso"), None),
            t(Field::IslandDevices, glyph::HEADPHONES, t!("Auriculares Bluetooth"), None),
            t(Field::IslandBattery, glyph::BATTERY_LOW, t!("Batería baja de accesorios"), None),
            t(Field::Downloads, glyph::DOWNLOAD, t!("Descargas"), None),
            t(Field::NoticePill, glyph::BELL, t!("Sin la isla: píldora de avisos"), None),
        ],
        Tab::Shortcuts => vec![
            t(Field::PastePlain, glyph::PASTE, t!("Pegar como texto plano"), Some(&pretty_hotkey(&cfg.paste_plain.hotkey))),
            t(Field::TextTools, glyph::TEXT_SIZE, t!("Pegar transformado"), Some(t!("Mayúsculas, minúsculas, una línea"))),
            t(Field::QuitApp, glyph::CLOSE, t!("Cerrar la app activa"), Some(&pretty_hotkey(&cfg.quit_app.hotkey))),
            t(Field::PinWindow, glyph::PIN, t!("Fijar ventana encima"), Some(&pretty_hotkey(&cfg.pin_window.hotkey))),
            t(Field::MuteMic, glyph::MIC_OFF, t!("Silenciar el micrófono"), Some(&pretty_hotkey(&cfg.audio.mute_mic_hotkey))),
            t(Field::SwitchOutput, glyph::SPEAKERS, t!("Cambiar la salida de audio"), Some(&pretty_hotkey(&cfg.audio.switch_output_hotkey))),
            t(Field::FollowOutput, glyph::HEADPHONES, t!("Pasar a los auriculares al conectarlos"), None),
            t(Field::CopyText, glyph::SCAN, t!("Copiar texto de la pantalla"), Some(&pretty_hotkey(&cfg.tools.copy_text_hotkey))),
        ],
        Tab::Input => vec![
            t(Field::Snippets, glyph::CARET, t!("Expansión de texto"), cfg.input.snippets.first().map(|s| tf!("Escribe {} y se cambia", s.trigger)).as_deref()),
            t(Field::NoAcceleration, glyph::MOUSE, t!("Ratón sin aceleración"), None),
            t(Field::FocusFollowsMouse, glyph::POINTER, t!("El foco sigue al ratón"), None),
            t(Field::ClickFilter, glyph::FILTER, t!("Filtro de clics fantasma"), None),
            t(Field::KeyFilter, glyph::KEYBOARD, t!("Filtro de pulsaciones"), None),
            t(Field::QuitHold, glyph::TIMER, t!("Mantener para cerrar apps"), None),
            t(Field::CleanUrls, glyph::LINK, t!("Limpiar enlaces copiados"), None),
        ],
        Tab::Desktop => {
            let mut rows = vec![t(Field::HotCorners, glyph::CORNER, t!("Esquinas activas"), Some(t!("Deja el ratón en una esquina")))];
            rows.extend(Corner::ALL.map(|corner| Row::Choice { choice: Choice::Corner(corner), icon: None }));
            rows.push(t(Field::BarLook, glyph::TASKBAR, t!("Barra de tareas transparente"), None));
            rows.push(t(Field::AutoTheme, glyph::THEME, t!("Modo oscuro automático"), None));
            rows.push(Row::Choice { choice: Choice::ThemeMode, icon: None });
            rows
        }
        Tab::Utilities => vec![
            t(Field::ColorPicker, glyph::EYEDROPPER, t!("Selector de color"), Some(&pretty_hotkey(&cfg.tools.color_picker_hotkey))),
            t(Field::ScreenRuler, glyph::RULER, t!("Regla de pantalla"), Some(&pretty_hotkey(&cfg.tools.screen_ruler_hotkey))),
            t(Field::CropLock, glyph::CROP, t!("Recortar y fijar ventana"), Some(&pretty_hotkey(&cfg.tools.crop_lock_hotkey))),
            t(Field::QuickAccent, glyph::ACCENT, t!("Acentos rápidos"), Some(t!("Mantén una letra y pulsa Espacio"))),
            t(Field::FindMouse, glyph::LOCATE, t!("Encontrar el ratón"), Some(t!("Pulsa Ctrl dos veces"))),
            t(Field::MouseHighlighter, glyph::HIGHLIGHT, t!("Resaltar clics"), Some(&pretty_hotkey(&cfg.input.mouse_highlighter_hotkey))),
        ],
        Tab::Tools => vec![
            Row::Stats,
            Row::Actions,
            t(Field::MonitorPanel, glyph::DIAGNOSTIC, t!("Monitor del sistema"), None),
            t(Field::QuickActions, glyph::SPARKLE, t!("Acciones rápidas"), None),
            Row::Choice { choice: Choice::CleaningFor, icon: Some(glyph::LOCK) },
        ],
    }
}

/// Alto de las filas de la pestaña más alta: el panel mide siempre eso.
fn body_height(cfg: &Config, tabs: &[Tab]) -> f32 {
    tabs.iter().map(|&tab| shown_rows(cfg, tab).iter().map(Row::height).sum::<f32>()).fold(0.0, f32::max)
}

/// Acciones de un clic de la fila de botones del panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuickAction {
    /// Cambiar entre modo claro y oscuro.
    Theme,
    /// Vaciar la papelera (Windows pide confirmación).
    EmptyBin,
    /// Mostrar u ocultar los iconos del escritorio.
    DesktopIcons,
    /// Copiar el texto de una zona de la pantalla.
    CopyText,
    /// Bloquear teclado y ratón un rato para limpiarlos.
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
            QuickAction::Theme => t!("Tema"),
            QuickAction::EmptyBin => t!("Papelera"),
            QuickAction::DesktopIcons => t!("Iconos"),
            QuickAction::CopyText => t!("Texto"),
            QuickAction::Cleaning => t!("Limpiar"),
        }
    }

    /// El nombre con el que se guarda.
    pub fn id(self) -> &'static str {
        match self {
            QuickAction::Theme => "theme",
            QuickAction::EmptyBin => "empty_bin",
            QuickAction::DesktopIcons => "desktop_icons",
            QuickAction::CopyText => "copy_text",
            QuickAction::Cleaning => "cleaning",
        }
    }

    /// Nombre completo (lector de pantalla, búsqueda).
    pub fn description(self) -> &'static str {
        match self {
            QuickAction::Theme => t!("Cambiar entre modo claro y oscuro"),
            QuickAction::EmptyBin => t!("Vaciar la papelera"),
            QuickAction::DesktopIcons => t!("Mostrar u ocultar los iconos del escritorio"),
            QuickAction::CopyText => t!("Copiar texto de la pantalla"),
            QuickAction::Cleaning => t!("Modo limpieza: bloquea teclado y ratón"),
        }
    }
}

/// CPU, memoria, red y batería para la fila del monitor del sistema.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SystemStats {
    /// 0–100.
    pub cpu: f32,
    pub memory: f32,
    /// Bytes por segundo.
    pub down: u64,
    pub up: u64,
    /// Nivel y si está cargando (solo en portátiles).
    pub battery: Option<(u8, bool)>,
    /// 0–100; solo se mide si se va a ver.
    pub gpu: Option<f32>,
}

/// "1,2 MB/s", "80 KB/s".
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
    /// (etiqueta, valor) de cada columna.
    pub fn columns(&self) -> Vec<(&'static str, String)> {
        let mut cols = vec![
            ("CPU", percent(self.cpu.round() as u32)),
            (t!("Memoria"), percent(self.memory.round() as u32)),
            (t!("Bajada"), rate_label(self.down)),
            (t!("Subida"), rate_label(self.up)),
        ];
        if let Some((level, charging)) = self.battery {
            cols.push((if charging { t!("Cargando") } else { t!("Batería") }, percent(level)));
        }
        cols
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Toggle(Field),
    /// Pausar todo Kyse o reanudarlo.
    TogglePause,
    /// Guardar como calendario el enlace iCal que hay en el portapapeles.
    PasteCalendar,
    /// Elegir la app que abre la tecla Copilot.
    PickCopilotApp,
    /// Buscar una versión nueva de Kyse, instalarla o abrirla: lo que toque.
    SelfUpdate,
    /// Que Claude Code le cuente a Kyse cuánto queda de los límites (o dejar de hacerlo).
    ClaudeLimits,
    /// Volver a llenar el Dock con las apps ancladas a la barra de tareas.
    DockReseed,
    /// Devolver las ventanas a donde estaban con estas pantallas.
    RestoreWindows,
    /// Hacer lo mismo que un atajo (botones de Ajustes).
    RunShortcut(Shortcut),
    /// Encender o apagar una regla de automatización.
    ToggleRule(usize),
    /// Crear una regla, sumarle una acción o quitarla.
    NewRule,
    AddRuleAction(usize),
    DeleteRule(usize),
    /// Algo de las funciones propias.
    Function(crate::FunctionAction),
    /// Enseñar otra vez la bienvenida; pasar de página y acabarla.
    Welcome,
    WelcomeStep(bool),
    /// La barra de la pantalla que se ajusta vuelve a ser como las demás.
    BarSame,
    /// Poner un perfil (por su puesto) o quitarlo, y editarlos.
    SetProfile(Option<usize>),
    Profile(crate::ProfileAction),
    /// Dejar solo las funciones de una lista preparada.
    UsePreset(kyse_core::modules::Preset),
    /// Algo de las páginas de mantenimiento.
    Maint(crate::maint::MaintAction),
    /// La emite la ventana de Ajustes (selector de posición de la isla).
    Position(IslandPosition),
    /// Abre el menú desplegable de una fila de opciones (lo gestiona el panel).
    Open(Choice),
    /// Opción elegida en un menú desplegable.
    Choose(Choice, usize),
    /// Opción siguiente (`true`) o anterior con ← → sobre la fila.
    Step(Choice, bool),
    /// Valor de un slider de Ajustes. Con `false` se está arrastrando (se
    /// aplica sin guardar); con `true`, se guarda.
    Slide(Slider, u32, bool),
    /// Abre la ventana de Ajustes.
    OpenSettings,
    /// Estas tres las emite la ventana de Ajustes (página Avanzado).
    EditConfig,
    OpenLog,
    /// La página de Vorssaint, la app para Mac en la que se inspira Kyse.
    OpenInspiration,
    OpenDataFolder,
    /// Guardar una copia de los ajustes, cargar una o volver a los de fábrica.
    ExportConfig,
    ImportConfig,
    ResetConfig,
    /// Soltar una ventana fijada encima (o todas, con `None`).
    Unpin(Option<isize>),
    /// Botón de la fila de acciones rápidas (o de Ajustes).
    Quick(QuickAction),
    /// Cambiar de pestaña (lo gestiona el propio panel).
    Tab(Tab),
    /// Ajustes empieza (`Some`) o deja de esperar un atajo nuevo: mientras
    /// espera, la app suelta los suyos para que lleguen a la ventana.
    Capture(Option<Shortcut>),
    /// Atajo nuevo: modificadores (`shortcuts::mods`) y tecla virtual.
    SetHotkey(Shortcut, u8, u16),
    /// Volver a la combinación de fábrica.
    ResetHotkey(Shortcut),
    /// Instalar (`true`) o quitar una función.
    Install(Module, bool),
    /// Esconder, mover o restablecer algo del panel rápido o de la isla abierta.
    Arrange(crate::editor::Edit),
    Quit,
}

// ---------------------------------------------------------------------------
// Maquetación: un único recorrido sirve para dibujar, detectar clics y
// ordenar el foco del teclado.

#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    top: f32,
    /// Ventanas fijadas al abrir el panel (la fila "Soltar" solo sale si hay).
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
    /// Pestaña de la fila de iconos.
    Tab { rect: Rect, tab: Tab, selected: bool },
    /// Nombre de la pestaña abierta.
    Title { rect: Rect, text: &'static str },
    /// Fila del monitor del sistema.
    Stats(Rect),
    /// Botón de acción rápida (icono y nombre debajo).
    Quick { rect: Rect, action: QuickAction },
    Footer(Rect),
    Button { rect: Rect, action: Action, icon: char, label: &'static str },
}

impl El {
    /// Acción, rectángulo de foco y zona de clic si el elemento es un control activo.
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
    /// "2 ventanas fijadas" con un botón para soltarlas.
    Pinned(usize),
    Stats,
    Actions,
}

/// Los nombres de las filas que no son un interruptor ni una lista.
const STATS: &str = "stats";
const ACTIONS: &str = "actions";

impl Row {
    /// El nombre con el que se guarda (el de su campo en la configuración).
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
                // Solo están en Ajustes.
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

/// Recorre el panel emitiendo cada elemento con su rectángulo (en DIPs de la
/// ventana). Devuelve el borde inferior del panel.
fn walk(cfg: &Config, lay: &Layout, f: &mut dyn FnMut(El)) -> f32 {
    let (x0, x1) = (SH, SH + PW);
    let mut y = lay.top + TOP_PAD;
    let tabs = shown_tabs(cfg);
    // La que se veía pudo quedarse sin filas.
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
    // "Ajustes" se lleva el ancho; "Pausar" y "Salir" quedan discretos, sin rojo.
    let (top, bottom) = (y + 12.0, y + 12.0 + 36.0);
    let (icon, label) = if paused() { (glyph::PLAY, t!("Reanudar")) } else { (glyph::PAUSE, t!("Pausar")) };
    let split = x1 - 12.0 - widgets::button_width(t!("Salir"), QUIT_W);
    let pause = split - 8.0 - widgets::button_width(label, QUIT_W) - 8.0;
    f(El::Button { rect: rect(x0 + 12.0, top, pause - 8.0, bottom), action: Action::OpenSettings, icon: glyph::SETTINGS, label: t!("Ajustes") });
    f(El::Button { rect: rect(pause, top, split - 8.0, bottom), action: Action::TogglePause, icon, label });
    f(El::Button { rect: rect(split, top, x1 - 12.0, bottom), action: Action::Quit, icon: glyph::POWER, label: t!("Salir") });
    y + FOOTER
}

/// Fondo de hover/foco de una fila.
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

/// Controles activos en orden de lectura (orden del foco).
fn focus_order(cfg: &Config, lay: &Layout) -> Vec<Action> {
    let mut order = Vec::new();
    walk(cfg, lay, &mut |el| {
        if let Some((action, ..)) = el.control() {
            order.push(action);
        }
    });
    order
}

/// Menú desplegable de una fila: su caja y la de cada opción. Se abre bajo
/// la fila, o encima si no cabe antes del pie.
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

/// Teclas que entiende el panel.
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

/// Menú desplegable abierto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Menu {
    choice: Choice,
    /// Opción resaltada (ratón encima o elegida con ↑ ↓).
    highlight: Option<usize>,
}

pub struct Panel {
    pub hwnd: HWND,
    surface: Surface,
    scale: f32,
    pos: POINT,
    /// Tamaño del texto de Windows al abrir (zoom de todo el panel).
    zoom: f32,
    /// Alto de la ventana (DIPs): el panel más su margen de sombra.
    height: f32,
    /// Desde dónde entra: (0, 1) con la barra abajo, (-1, 0) con ella a la izquierda…
    direction: (f32, f32),

    pub open: bool,
    pub closed_at: Option<Instant>,
    alpha: f32,
    slide: Spring,
    knobs: [f32; Field::ALL.len()],
    hover: Option<Action>,
    focus: Option<Action>,
    menu: Option<Menu>,
    /// Aparición del menú (0 → 1).
    menu_alpha: f32,
    /// El anillo de foco solo se ve tras usar el teclado (como `:focus-visible`).
    focus_visible: bool,
    tracking: bool,
    needs_activation: bool,
    /// Ventanas fijadas ahora, y las que había al abrir (las que maqueta).
    pinned: usize,
    pinned_shown: usize,
    /// Último dato del monitor del sistema.
    stats: Option<SystemStats>,
    /// Pestaña abierta (se recuerda mientras Kyse siga abierto).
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

    /// Abre el panel junto a la barra, alineado a `anchor` (px): el borde
    /// izquierdo o, con la barra vertical, el de arriba.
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

    /// Escape: cierra el menú desplegable si hay uno. Devuelve `true` si lo cerró.
    pub fn close_menu(&mut self) -> bool {
        let had = self.menu.take().is_some();
        self.dirty |= had;
        had
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Cuántas ventanas hay fijadas. Con el panel abierto, la fila se
    /// actualiza al volver a abrirlo (su alto es el de la ventana).
    pub fn set_pinned(&mut self, count: usize) {
        self.pinned = count;
        if self.open && count == 0 && self.pinned_shown > 0 {
            // Se soltaron desde aquí: el botón ya no tiene nada que hacer.
            self.dirty = true;
        }
    }

    /// Nuevo dato del monitor del sistema (cada segundo).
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

    /// Tooltips con el nombre de cada pestaña (solo tienen icono).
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
        // Al cerrar, más rápido que al abrir.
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
                // Cerrado: fuera su mapa de bits (`show` lo vuelve a crear).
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
            tracing::warn!("no pude dibujar el panel: {err:#}");
            return;
        }
        let slide = |axis: f32| (self.slide.value * self.scale * axis).round() as i32;
        let pos = POINT { x: self.pos.x + slide(self.direction.0), y: self.pos.y + slide(self.direction.1) };
        if let Err(err) = self.surface.present(self.hwnd, pos, self.alpha) {
            tracing::warn!("UpdateLayeredWindow (panel) falló: {err:#}");
            return;
        }
        if !self.window_visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOW);
            }
            self.window_visible = true;
        }
        if self.needs_activation {
            // Con el foco, un clic fuera (WM_ACTIVATE) o Escape lo cierran.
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
        // Con un menú abierto, el clic es para él: elegir o cerrarlo.
        if let Some(menu) = self.menu.take() {
            self.dirty = true;
            let (_, options) = menu_layout(cfg, &lay, menu.choice)?;
            return options.iter().position(|r| contains(r, x, y)).map(|i| Action::Choose(menu.choice, i));
        }
        let action = hit_test(cfg, &lay, x, y)?;
        // El ratón mueve el foco pero no muestra el anillo.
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

    /// Mueve el foco o activa el control enfocado.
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
                    // En una fila de opciones, ← → cambian el valor sin abrir el menú.
                    Some(Action::Open(choice)) => return Some(Action::Step(choice, forward)),
                    // Las pestañas son un grupo: ← → cambian de pestaña.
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
// Dibujo

struct UiState {
    knobs: [f32; Field::ALL.len()],
    hover: Option<Action>,
    focus: Option<Action>,
    menu: Option<(Menu, f32)>,
    /// El menú se maneja con el teclado: anillo en la opción resaltada.
    menu_focus: bool,
    stats: Option<SystemStats>,
}

/// Medidas del panel en la vista previa de Ajustes, sin el margen de la sombra.
pub(crate) const PREVIEW_W: f32 = PW;
/// Asa de la fila de acciones: sus botones no dejan sitio para agarrarla.
pub(crate) const PREVIEW_GRIP: f32 = 26.0;

/// Dónde está cada cosa que se puede mover o esconder, con la esquina del
/// panel en (0, 0), y el alto del panel.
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

/// El panel tal como sale, con la esquina en (0, 0).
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
                let label = if *count == 1 { t!("1 ventana fijada").to_string() } else { tf!("{count} ventanas fijadas") };
                p.text(&label, Font::Label, rect(r.left + 44.0, r.top, button.left - 8.0, r.bottom), Align::Left, pal.text, 1.0);
                widgets::button(p, pal, *button, glyph::UNPIN, t!("Soltar"), ui.hover == Some(Action::Unpin(None)));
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
                // Segundo neutro con las esquinas inferiores del panel.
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
        // Anillo de foco: aparece al instante, solo con teclado.
        if let Some((action, r, _)) = el.control() {
            if ui.focus == Some(action) {
                focus_ring(p, pal, r);
            }
        }
    });
    // Borde fino encima de todo (también sobre el pie).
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

    /// Nada se corta en ningún idioma. Cambia el idioma de todo el proceso, así
    /// que va aparte: `cargo test -p kyse-ui --lib every_language -- --ignored --test-threads=1`.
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
                            if w(Font::Label, label) > 244.0 { bad.push(format!("{lang:?} P-TITULO {} {label}", w(Font::Label, label))); }
                            if let Some(sub) = sub { if w(Font::Caption, &sub) > 244.0 { bad.push(format!("{lang:?} P-SUB {} {sub}", w(Font::Caption, &sub))); } }
                        }
                        Row::Choice { choice, .. } => {
                            if w(Font::Label, choice.label()) > 352.0 - 60.0 - choice_width(choice, &cfg) { bad.push(format!("{lang:?} P-CHOICE {} {}", w(Font::Label, choice.label()), choice.label())); }
                            for o in choice.options(&cfg) { if w(Font::Body, &o) > choice_width(choice, &cfg) - 40.0 { bad.push(format!("{lang:?} P-OPCION {} {o}", w(Font::Body, &o))); } }
                        }
                        _ => {}
                    }
                }
            }
            walk(&cfg, &Layout::new(0, Tab::General), &mut |el| if let El::Button { rect: r, label, .. } = el { if w(Font::Body, label) + 32.0 > r.right - r.left { bad.push(format!("{lang:?} P-BOTON {label} {}", r.right - r.left)); } });
            for q in QuickAction::ALL { if w(Font::Caption, q.label()) > 64.0 { bad.push(format!("{lang:?} P-QUICK {} {}", w(Font::Caption, q.label()), q.label())); } }
        }
        kyse_core::i18n::set_language(kyse_core::Language::Spanish);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    /// Las fotos del panel que salen en el README, con datos inventados: en
    /// target/fotos (`photo_for_the_readme -- --ignored --test-threads=1`).
    #[test]
    #[ignore]
    fn panel_photo_for_the_readme() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fotos");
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
        // "Pantalla siempre encendida" depende de "Mantener despierto".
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
            assert_eq!(tabs.iter().map(|t| t.1).collect::<Vec<_>>(), Tab::ALL, "{tab:?}: siempre todas las pestañas");
            assert_eq!(tabs.iter().filter(|t| t.2).map(|t| t.1).collect::<Vec<_>>(), [tab], "una sola marcada");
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
        // La fila de pestañas no se mueve: todas miden lo mismo.
        assert!(heights.windows(2).all(|h| h[0] == h[1]), "{heights:?}");
        assert!(heights[0] < 600.0, "panel razonable: {}", heights[0]);
        // Cada interruptor sale en una sola pestaña.
        let mut sorted = seen.clone();
        sorted.sort_by_key(|f| *f as usize);
        sorted.dedup();
        assert_eq!(sorted.len(), seen.len(), "sin repetidos");
        assert!(seen.len() >= 35, "casi todo está en el panel: {}", seen.len());

        // Herramientas: monitor y acciones rápidas, que se pueden quitar.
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

    /// Cada fila tiene un nombre propio con el que guardarla.
    #[test]
    fn icons_are_not_repeated() {
        let cfg = Config::default();
        for tab in Tab::ALL {
            let mut seen = std::collections::HashMap::new();
            for row in all_tab_rows(&cfg, tab) {
                let Some((_, label, icon)) = row_info(&cfg, row.id()) else { continue };
                // El monitor sale dos veces: su vista y su interruptor.
                if let Some(other) = seen.insert(icon, label.clone()).filter(|other| *other != label) {
                    panic!("{tab:?}: «{other}» y «{label}» llevan el mismo icono ({:X})", icon as u32);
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
        // Pestañas: Herramientas la primera y sin Avisos.
        cfg.panel.tabs.move_next_to(&Tab::ALL, Tab::id, Tab::Tools, Tab::General, false);
        cfg.panel.tabs.toggle("alerts");
        let tabs = shown_tabs(&cfg);
        assert_eq!((tabs.len(), tabs[0], tabs[1]), (7, Tab::Tools, Tab::General));
        assert_eq!(Tab::Tools.step(&cfg, false), Tab::Utilities, "las flechas siguen el orden nuevo");
        // Filas: arrancar con Windows arriba, sin perfiles.
        let ids = row_ids(&cfg, Tab::General);
        cfg.panel.rows.move_next_to(&ids, |id| id, "autostart", "keep_awake", false);
        cfg.panel.rows.toggle("profile");
        assert_eq!(focus_order(&cfg, &lay(0))[7], Action::Toggle(Field::Autostart));
        assert_eq!(hidden_rows(&cfg), [(Tab::General, "profile")]);
        assert!(toggle_commands(&cfg).iter().any(|c| c.0 == Field::Autostart), "el buscador no cambia");
        // Botones: solo dos, y sin ninguno la fila no sale.
        for action in [QuickAction::Theme, QuickAction::CopyText, QuickAction::Cleaning] {
            cfg.panel.actions.toggle(action.id());
        }
        assert_eq!(shown_actions(&cfg), [QuickAction::EmptyBin, QuickAction::DesktopIcons]);
        cfg.panel.actions.toggle("empty_bin");
        cfg.panel.actions.toggle("desktop_icons");
        assert!(!shown_rows(&cfg, Tab::Tools).iter().any(|r| matches!(r, Row::Actions)));
        // Una pestaña sin filas no sale; sin ninguna, queda el pie.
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
        assert_eq!(panel.on_click(x, y, &cfg), None, "cambiar de pestaña no es un cambio de ajustes");
        assert_eq!(panel.tab, Tab::Desktop);
        // ← → sobre una pestaña recorren el grupo.
        panel.focus = Some(Action::Tab(Tab::Desktop));
        assert_eq!(panel.on_key(Key::Right, &cfg), None);
        assert_eq!(panel.tab, Tab::Tools);
        assert_eq!(panel.on_key(Key::Right, &cfg), None);
        assert_eq!(panel.tab, Tab::Utilities);
        assert_eq!(panel.on_key(Key::Right, &cfg), None);
        assert_eq!(panel.tab, Tab::General, "da la vuelta");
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
        let (n, button) = count(2).expect("fila de ventanas fijadas");
        assert_eq!(n, 2);
        let (x, y) = center(button);
        assert_eq!(hit_test(&cfg, &lay(2), x, y), Some(Action::Unpin(None)));
        assert!(walk(&cfg, &lay(2), &mut |_| {}) > walk(&cfg, &lay(0), &mut |_| {}), "el panel crece con la fila");
        // Lo que maqueta es lo que había al abrir.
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
        assert_eq!(panel.on_key(Key::Activate, &cfg), None, "el primer Intro solo enfoca");
        assert_eq!(panel.focus, Some(Action::Tab(Tab::General)), "empieza en las pestañas");
        panel.focus = Some(Action::Tab(*Tab::ALL.last().unwrap()));
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Open(Choice::Profile)), "Tab salta de las pestañas a la primera fila");
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Toggle(Field::KeepAwake)));
        assert_eq!(panel.on_key(Key::Activate, &cfg), Some(Action::Toggle(Field::KeepAwake)));
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Open(Choice::AwakeFor)));
        assert_eq!(panel.on_key(Key::Right, &cfg), Some(Action::Step(Choice::AwakeFor, true)));
        panel.focus = Some(Action::Tab(Tab::General));
        assert_eq!(panel.on_key(Key::Previous, &cfg), None);
        assert_eq!(panel.focus, Some(Action::Quit), "Mayús+Tab desde el primero va al último");
        assert_eq!(panel.on_key(Key::Previous, &cfg), None);
        assert_eq!(panel.focus, Some(Action::TogglePause));
    }

    #[test]
    fn disabled_rows_ignore_focus() {
        let mut cfg = Config::default();
        cfg.keep_awake.enabled = false;
        let order = focus_order(&cfg, &lay(0));
        // Duración vale siempre (se elige antes de activar), así que sigue en el foco.
        assert!(order.contains(&Action::Open(Choice::AwakeFor)));
        assert_eq!(order.first(), Some(&Action::Tab(Tab::General)));
        assert!(!order.contains(&Action::Toggle(Field::KeepDisplay)), "depende de mantener despierto");
        assert_eq!(order.last(), Some(&Action::Quit));
    }

    #[test]
    fn dropdown_opens_chooses_and_closes() {
        let mut cfg = Config::default();
        let mut panel = Panel::new(HWND::default()).unwrap();
        panel.open = true;
        // Teclado: Intro abre, ↓ baja, Intro elige.
        panel.focus = Some(Action::Open(Choice::AwakeFor));
        assert_eq!(panel.on_key(Key::Activate, &cfg), None);
        assert_eq!(panel.menu.map(|m| m.highlight), Some(Some(0)), "resalta la opción actual");
        assert_eq!(panel.on_key(Key::Next, &cfg), None);
        assert_eq!(panel.on_key(Key::Activate, &cfg), Some(Action::Choose(Choice::AwakeFor, 1)));
        assert!(panel.menu.is_none());
        Choice::AwakeFor.choose(&mut cfg, 1);
        assert_eq!(Choice::AwakeFor.value(&cfg), "30 min");
        // Escape cierra solo el menú.
        panel.focus = Some(Action::Open(Choice::AwakeFor));
        panel.on_key(Key::Activate, &cfg);
        assert!(panel.close_menu());
        assert!(!panel.close_menu());
        // Ratón: clic en la fila abre; clic en una opción elige; clic fuera cierra.
        let lay = lay(0);
        let (menu, options) = menu_layout(&cfg, &lay, Choice::AwakeFor).unwrap();
        assert_eq!(options.len(), AWAKE_DURATIONS.len());
        let bottom = walk(&cfg, &lay, &mut |_| {});
        assert!(menu.top >= lay.top && menu.bottom <= bottom - FOOTER, "el menú cabe: {menu:?}");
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
        assert!(!Choice::Corner(Corner::TopLeft).enabled(&cfg), "sin esquinas activas, sus filas se apagan");
        Choice::Corner(Corner::TopLeft).step(&mut cfg, true);
        assert_eq!(Choice::Corner(Corner::TopLeft).value(&cfg), "Mostrar el escritorio");
        assert_eq!(Choice::ThemeMode.value(&cfg), "Con el sol");
        Choice::ThemeMode.choose(&mut cfg, 1);
        assert_eq!(Choice::ThemeMode.value(&cfg), "A las 07:00 y 20:00");
    }
}
