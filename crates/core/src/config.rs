use std::fs;

use crate::zones::Zone;
use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::arrange::{self, Arrangement};
use crate::i18n::Language;
use crate::paths;

/// Only the language of a `config.toml`.
#[derive(Deserialize)]
struct Spoken {
    #[serde(default = "Language::before")]
    language: Language,
}

/// Full configuration. Each field has a default value, so an incomplete
/// `config.toml` (or one from an earlier version) still loads.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Config {
    /// Earlier configurations don't say it: they were in Spanish.
    #[serde(default = "Language::before")]
    pub language: Language,
    /// The welcome was already gone through (earlier configurations too).
    #[serde(default = "yes")]
    pub welcomed: bool,
    pub start_with_windows: bool,
    /// What to do when a new version of Kyse comes out.
    pub updates: SelfUpdate,
    /// Removed features (Settings › Features): they aren't shown or loaded.
    #[serde(deserialize_with = "crate::modules::read_removed")]
    pub removed: Vec<crate::modules::Module>,
    pub keep_awake: KeepAwakeConfig,
    pub paste_plain: PastePlainConfig,
    pub quit_app: QuitAppConfig,
    pub text_tools: TextToolsConfig,
    pub pin_window: PinWindowConfig,
    pub island: IslandConfig,
    pub hot_corners: HotCornersConfig,
    pub auto_theme: AutoThemeConfig,
    pub taskbar: TaskbarConfig,
    pub bar: BarConfig,
    pub menu_bar: MenuBarConfig,
    pub control_center: ControlCenterConfig,
    pub widgets: WidgetsConfig,
    pub timer: TimerConfig,
    pub input: InputConfig,
    pub audio: AudioConfig,
    pub clipboard: ClipboardConfig,
    pub tools: ToolsConfig,
    pub context_menu: crate::context_menu::ContextMenuConfig,
    pub appearance: AppearanceConfig,
    pub zones: ZonesConfig,
    pub calendar: CalendarConfig,
    pub dock: DockConfig,
    pub automations: AutomationsConfig,
    pub functions: FunctionsConfig,
    pub profiles: ProfilesConfig,
    pub monitors: MonitorsConfig,
    pub desktops: DesktopsConfig,
    pub panel: PanelConfig,
}

fn yes() -> bool {
    true
}

/// What is shown in the quick panel and in what order (Settings › Quick panel).
/// Nothing saved: the default. (`tab` and `collapsed` were already used.)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub tabs: Arrangement,
    /// The rows of all the tabs; each one is sorted within its own.
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub rows: Arrangement,
    /// The "Quick actions" buttons.
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub actions: Arrangement,
}

/// Brightness, contrast and input of the external monitors (over their cable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorsConfig {
    pub enabled: bool,
    pub brighter_hotkey: String,
    pub darker_hotkey: String,
    /// Opens the list with the brightness, contrast and inputs of each one.
    pub menu_hotkey: String,
}

impl Default for MonitorsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            brighter_hotkey: "Super+Alt+PageUp".into(),
            darker_hotkey: "Super+Alt+PageDown".into(),
            menu_hotkey: "Super+Alt+F3".into(),
        }
    }
}

/// Virtual desktops with shortcuts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopsConfig {
    pub enabled: bool,
    /// With a number, goes to that desktop; with Shift as well, takes the window.
    pub keys: DesktopKeys,
    /// Take the active window to the next desktop.
    pub move_left_hotkey: String,
    pub move_right_hotkey: String,
}

impl Default for DesktopsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            keys: DesktopKeys::default(),
            move_left_hotkey: "Super+Ctrl+Shift+Left".into(),
            move_right_hotkey: "Super+Ctrl+Shift+Right".into(),
        }
    }
}

/// The keys that, with a number, go to a desktop.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DesktopKeys {
    #[default]
    WinCtrlAlt,
    Alt,
    None,
}

impl DesktopKeys {
    pub const ALL: [Self; 3] = [Self::WinCtrlAlt, Self::Alt, Self::None];

    pub fn label(self) -> &'static str {
        match self {
            Self::WinCtrlAlt => t!("Win + Ctrl + Alt + number"),
            Self::Alt => t!("Alt + number"),
            Self::None => t!("None"),
        }
    }

    /// The combination for desktop `n` (1–9); with `shift`, the one that takes the
    /// window.
    pub fn combo(self, n: u8, shift: bool) -> Option<String> {
        let mods = match self {
            Self::WinCtrlAlt => "Super+Ctrl+Alt",
            Self::Alt => "Alt",
            Self::None => return None,
        };
        Some(format!("{mods}{}+{n}", if shift { "+Shift" } else { "" }))
    }
}

/// What a mouse side button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonAction {
    /// The usual (back or forward).
    #[default]
    Normal,
    Copy,
    Paste,
    PastePlain,
    ClipboardHistory,
    PlayPause,
    NextTrack,
    PreviousTrack,
    MuteMic,
    TaskView,
    Desktop,
    Capture,
    CommandBar,
    CloseTab,
}

impl ButtonAction {
    pub const ALL: [Self; 14] = [
        Self::Normal,
        Self::Copy,
        Self::Paste,
        Self::PastePlain,
        Self::ClipboardHistory,
        Self::PlayPause,
        Self::NextTrack,
        Self::PreviousTrack,
        Self::MuteMic,
        Self::TaskView,
        Self::Desktop,
        Self::Capture,
        Self::CommandBar,
        Self::CloseTab,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => t!("As usual"),
            Self::Copy => t!("Copy"),
            Self::Paste => t!("Paste"),
            Self::PastePlain => t!("Paste as plain text"),
            Self::ClipboardHistory => t!("Clipboard"),
            Self::PlayPause => t!("Play or pause"),
            Self::NextTrack => t!("Next track"),
            Self::PreviousTrack => t!("Previous track"),
            Self::MuteMic => t!("Mute the microphone"),
            Self::TaskView => t!("Task view"),
            Self::Desktop => t!("Show the desktop"),
            Self::Capture => t!("Quick capture"),
            Self::CommandBar => t!("Quick search"),
            Self::CloseTab => t!("Close the tab"),
        }
    }
}

/// What the Copilot key of new keyboards does; inside, it presses Shift + Win +
/// F23.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopilotKey {
    /// Whatever Windows says.
    #[default]
    Normal,
    CommandBar,
    /// What `copilot_open` has.
    Open,
    /// The key that used to be in that place.
    RightCtrl,
    ContextMenu,
    ClipboardHistory,
    PastePlain,
    Capture,
    CopyText,
    Notes,
    MuteMic,
    PlayPause,
    NextTrack,
    TaskView,
    Desktop,
    Nothing,
}

impl CopilotKey {
    pub const ALL: [Self; 16] = [
        Self::Normal,
        Self::CommandBar,
        Self::Open,
        Self::RightCtrl,
        Self::ContextMenu,
        Self::ClipboardHistory,
        Self::PastePlain,
        Self::Capture,
        Self::CopyText,
        Self::Notes,
        Self::MuteMic,
        Self::PlayPause,
        Self::NextTrack,
        Self::TaskView,
        Self::Desktop,
        Self::Nothing,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Normal => t!("As usual"),
            Self::CommandBar => t!("Quick search"),
            Self::Open => t!("Open an app or a link"),
            Self::RightCtrl => t!("Right Ctrl"),
            Self::ContextMenu => t!("Menu key"),
            Self::ClipboardHistory => t!("Clipboard"),
            Self::PastePlain => t!("Paste as plain text"),
            Self::Capture => t!("Quick capture"),
            Self::CopyText => t!("Copy text from the screen"),
            Self::Notes => t!("Quick note"),
            Self::MuteMic => t!("Mute the microphone"),
            Self::PlayPause => t!("Play or pause"),
            Self::NextTrack => t!("Next track"),
            Self::TaskView => t!("Task view"),
            Self::Desktop => t!("Show the desktop"),
            Self::Nothing => t!("Nothing"),
        }
    }
}

/// Profiles: several of the automations' actions at once, turned on by hand or
/// by a rule (`profile:<name>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfilesConfig {
    /// The one chosen by hand; empty if there is none.
    pub active: String,
    pub list: Vec<Profile>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// `work`, `game`, `study`, `home`, `moon` or `music`.
    pub icon: ProfileIcon,
    pub actions: Vec<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileIcon {
    Work,
    Game,
    Study,
    Home,
    Moon,
    Music,
    #[default]
    Star,
}

impl ProfileIcon {
    pub const ALL: [ProfileIcon; 7] =
        [ProfileIcon::Work, ProfileIcon::Game, ProfileIcon::Study, ProfileIcon::Home, ProfileIcon::Moon, ProfileIcon::Music, ProfileIcon::Star];
}

impl Default for ProfilesConfig {
    fn default() -> Self {
        Self { active: String::new(), list: Self::samples() }
    }
}

impl ProfilesConfig {
    /// The three default ones, with their name in the chosen language.
    pub fn samples() -> Vec<Profile> {
        Self::samples_in(crate::i18n::language())
    }

    fn samples_in(language: Language) -> Vec<Profile> {
        let profile = |name: &'static str, icon, actions: &[&str]| Profile {
            name: crate::i18n::tr_in(language, name).into(),
            icon,
            actions: actions.iter().map(|a| a.to_string()).collect(),
        };
        vec![
            profile(n!("Work"), ProfileIcon::Work, &["focus", "keep_awake"]),
            profile(n!("Gaming"), ProfileIcon::Game, &["focus", "no_dock", "no_island", "normal_taskbar", "light_effects"]),
            profile(n!("Class"), ProfileIcon::Study, &["focus", "mute", "keep_awake"]),
        ]
    }

    pub fn find(&self, name: &str) -> Option<&Profile> {
        self.list.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim()))
    }

    /// A name no other one has: "Profile", "Profile 2"…
    pub fn free_name(&self, base: &str) -> String {
        let base = if base.trim().is_empty() { t!("Profile") } else { base.trim() };
        (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|n| self.find(n).is_none()).unwrap_or_default()
    }
}

/// Custom functions (`functions.rs`). The ones that turn up in the folder
/// without having been created or imported from Kyse start turned off.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FunctionsConfig {
    pub enabled: bool,
    /// The ones turned on, by their file name.
    pub on: Vec<String>,
}

impl Default for FunctionsConfig {
    fn default() -> Self {
        Self { enabled: true, on: Vec::new() }
    }
}

impl FunctionsConfig {
    pub fn is_on(&self, id: &str) -> bool {
        self.on.iter().any(|o| o == id)
    }

    pub fn set(&mut self, id: &str, on: bool) {
        self.on.retain(|o| o != id);
        if on {
            self.on.push(id.to_string());
        }
    }
}

/// "When this happens, do that" rules.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutomationsConfig {
    pub enabled: bool,
    pub rules: Vec<Rule>,
}

/// A rule. `when` and each action in `actions` are short texts (see
/// `automations.rs`), so they can be written by hand in the file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub enabled: bool,
    pub when: String,
    pub actions: Vec<String>,
}

impl Default for Rule {
    fn default() -> Self {
        Self { enabled: true, when: String::new(), actions: Vec::new() }
    }
}

impl Default for AutomationsConfig {
    fn default() -> Self {
        let rule = |when: &str, actions: &[&str]| Rule { enabled: false, when: when.into(), actions: actions.iter().map(|a| a.to_string()).collect() };
        Self {
            enabled: true,
            rules: vec![
                rule("headphones", &["open:spotify:"]),
                rule("battery<20", &["light_effects"]),
                rule("fullscreen", &["focus", "no_dock"]),
            ],
        }
    }
}

/// Calendar on the island: the next meeting, from the calendar's iCal link.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarConfig {
    pub enabled: bool,
    /// (Private) iCal address of the calendar: Google, Outlook, iCloud…
    pub ics_url: String,
    /// Alert this many minutes before it starts (0 = only when it starts).
    pub remind_minutes: u32,
    /// Countdown on the closed island during the hour before each meeting.
    pub countdown: bool,
    /// On the closed island, how much is left of the current meeting.
    pub time_left: bool,
}

impl Default for CalendarConfig {
    fn default() -> Self {
        Self { enabled: true, ics_url: String::new(), remind_minutes: 5, countdown: false, time_left: false }
    }
}

/// A macOS-style Dock: pinned and open apps, magnified under the mouse.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    pub enabled: bool,
    pub position: DockPosition,
    pub hide: DockHide,
    /// Size of the icons at rest (DIPs).
    pub icon_size: u32,
    /// How much the icon under the mouse grows, in % (0 = no magnification).
    pub magnification: u32,
    /// Background opacity, in %.
    pub opacity: u32,
    /// Open apps that aren't pinned, after a separator.
    pub show_running: bool,
    /// Dot under open apps.
    pub indicators: bool,
    /// Bounce when an app opens.
    pub bounce: bool,
    /// Bounce when an app wants attention (it flashes in the taskbar).
    pub attention: bool,
    /// Name of the app above the icon when the mouse goes over it.
    pub labels: bool,
    /// How windows go into their icon when they are minimized.
    pub minimize: MinimizeEffect,
    /// The app's windows, in miniature, when the mouse stops on its icon.
    pub previews: bool,
    /// At the end of the Dock: every app, the Downloads folder and the Recycle Bin.
    pub all_apps: bool,
    pub all_apps_hotkey: String,
    pub downloads: bool,
    pub bin: bool,
    /// Pinned apps, folders or files, in order.
    pub items: Vec<DockItem>,
    /// The apps pinned to the taskbar were already copied (the first time).
    pub seeded: bool,
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            position: DockPosition::Bottom,
            hide: DockHide::Overlap,
            icon_size: 48,
            magnification: 60,
            opacity: 70,
            show_running: true,
            indicators: true,
            bounce: true,
            attention: true,
            labels: true,
            minimize: MinimizeEffect::Windows,
            previews: false,
            all_apps: false,
            all_apps_hotkey: "Super+Alt+Shift+A".into(),
            downloads: false,
            bin: false,
            items: Vec::new(),
            seeded: false,
        }
    }
}

/// How a window goes into its icon in the Dock.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MinimizeEffect {
    /// As Windows does it.
    #[default]
    Windows,
    /// The funnel of a Mac.
    Genie,
    /// It shrinks.
    Scale,
}

impl MinimizeEffect {
    pub const ALL: [Self; 3] = [Self::Windows, Self::Genie, Self::Scale];

    pub fn label(self) -> &'static str {
        match self {
            Self::Windows => t!("The Windows one"),
            Self::Genie => t!("Genie"),
            Self::Scale => t!("Scale|animation"),
        }
    }
}

/// Something pinned in the Dock: an .exe, a shortcut (.lnk), a folder, a file
/// or a Store app (`shell:AppsFolder\<AUMID>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockItem {
    pub path: String,
    /// Name shown (empty: the file's).
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockPosition {
    #[default]
    Bottom,
    Left,
    Right,
}

impl DockPosition {
    pub const ALL: [Self; 3] = [Self::Bottom, Self::Left, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Bottom => t!("Bottom"),
            Self::Left => t!("Left|side of the screen"),
            Self::Right => t!("Right|side of the screen"),
        }
    }
}

/// When the Dock hides (it comes back when the mouse goes to its edge).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockHide {
    /// Always visible.
    Never,
    /// When a window covers it.
    #[default]
    Overlap,
    /// Always, as soon as the mouse moves away (as on macOS).
    Always,
}

impl DockHide {
    pub const ALL: [Self; 3] = [Self::Never, Self::Overlap, Self::Always];

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => t!("Never"),
            Self::Overlap => t!("When a window covers it"),
            Self::Always => t!("Always, when mouse leaves"),
        }
    }
}

/// Zones: dragging a window with Shift places it in a zone of the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZonesConfig {
    pub enabled: bool,
    pub layout: ZoneLayout,
    /// Spacing between zones and with the edges, in pixels (at 100 %).
    pub gap: u32,
    /// Put windows back in place when a display is connected again.
    pub restore_windows: bool,
    /// Opens the named window layouts.
    pub layouts_hotkey: String,
    /// Shows the zones to send the active window to one with the keyboard.
    pub send_hotkey: String,
    /// The zones you drew, for `ZoneLayout::Own`: left, top, right and bottom,
    /// from 0 to 1.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<Zone>,
    /// Displays divided differently from the rest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub screens: Vec<ZoneScreen>,
}

/// How one display is divided.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZoneScreen {
    /// The identifier Windows gives it, and what it is called (as in `BarScreen`).
    pub screen: String,
    pub name: String,
    pub layout: ZoneLayout,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub own: Vec<Zone>,
}

impl ZonesConfig {
    fn of(&self, screen: &str) -> Option<&ZoneScreen> {
        self.screens.iter().find(|s| s.screen.eq_ignore_ascii_case(screen))
    }

    pub fn has_own(&self, screen: &str) -> bool {
        self.of(screen).is_some()
    }

    /// The layout of a display and the zones drawn for it: its own or everyone's
    /// (`None`).
    pub fn layout_of(&self, screen: Option<&str>) -> (ZoneLayout, &[Zone]) {
        match screen.and_then(|s| self.of(s)) {
            Some(s) => (s.layout, &s.own),
            None => (self.layout, &self.own),
        }
    }

    /// The zones of a display, as fractions. Without any drawn, the usual ones.
    pub fn zones_of(&self, screen: Option<&str>) -> Vec<Zone> {
        let (layout, own) = self.layout_of(screen);
        let own = if layout == ZoneLayout::Own { crate::zones::usable(own) } else { Vec::new() };
        if own.is_empty() { layout.fractions() } else { own }
    }

    /// Changes the layout of one display (identifier and name) or everyone's;
    /// `drawn`, if there are new ones.
    pub fn set_layout(&mut self, screen: Option<(&str, &str)>, layout: ZoneLayout, drawn: Option<Vec<Zone>>) {
        let own = drawn.unwrap_or_else(|| self.layout_of(screen.map(|(id, _)| id)).1.to_vec());
        let Some((id, name)) = screen else {
            (self.layout, self.own) = (layout, own);
            return;
        };
        self.screens.retain(|s| !s.screen.eq_ignore_ascii_case(id));
        self.screens.push(ZoneScreen { screen: id.into(), name: name.into(), layout, own });
    }
}

impl Default for ZonesConfig {
    fn default() -> Self {
        Self { enabled: true, layout: ZoneLayout::Columns2, gap: 8, restore_windows: true, layouts_hotkey: "Super+Alt+Shift+W".into(), send_hotkey: "Super+Alt+W".into(), own: Vec::new(), screens: Vec::new() }
    }
}

/// How the screen is split into zones.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneLayout {
    #[default]
    Columns2,
    Columns3,
    /// One wide column in the middle and two narrow ones on the sides.
    Priority,
    /// One large on the left and two stacked on the right.
    MainAndStack,
    Grid,
    Rows2,
    /// The ones you drew.
    Own,
}

impl ZoneLayout {
    /// The ready-made ones.
    pub const ALL: [Self; 6] = [Self::Columns2, Self::Columns3, Self::Priority, Self::MainAndStack, Self::Grid, Self::Rows2];

    pub fn label(self) -> &'static str {
        match self {
            Self::Columns2 => t!("Two columns"),
            Self::Columns3 => t!("Three columns"),
            Self::Priority => t!("Wide center column"),
            Self::MainAndStack => t!("One large and two stacked"),
            Self::Grid => t!("Four quarters"),
            Self::Rows2 => t!("Two rows"),
            Self::Own => t!("The ones you drew"),
        }
    }

    /// The zones as fractions (left, top, right, bottom) from 0 to 1.
    /// The drawn ones are in the configuration ([`ZonesConfig::zones_of`]).
    pub fn fractions(self) -> Vec<Zone> {
        match self {
            Self::Columns2 | Self::Own => vec![[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0]],
            Self::Columns3 => vec![[0.0, 0.0, 1.0 / 3.0, 1.0], [1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0], [2.0 / 3.0, 0.0, 1.0, 1.0]],
            Self::Priority => vec![[0.0, 0.0, 0.25, 1.0], [0.25, 0.0, 0.75, 1.0], [0.75, 0.0, 1.0, 1.0]],
            Self::MainAndStack => vec![[0.0, 0.0, 0.6, 1.0], [0.6, 0.0, 1.0, 0.5], [0.6, 0.5, 1.0, 1.0]],
            Self::Grid => vec![[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 1.0, 0.5], [0.0, 0.5, 0.5, 1.0], [0.5, 0.5, 1.0, 1.0]],
            Self::Rows2 => vec![[0.0, 0.0, 1.0, 0.5], [0.0, 0.5, 1.0, 1.0]],
        }
    }
}

/// Which key opens the preview in File Explorer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PeekKey {
    #[default]
    Space,
    CtrlSpace,
}

impl PeekKey {
    pub const ALL: [Self; 2] = [Self::Space, Self::CtrlSpace];

    pub fn label(self) -> &'static str {
        match self {
            Self::Space => t!("Space"),
            Self::CtrlSpace => t!("Ctrl+Space"),
        }
    }
}

/// Look of the quick panel and of Settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: UiTheme,
    pub accent: AccentColor,
    /// Kyse's animations (they are also off if Windows has them off).
    pub animations: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self { theme: UiTheme::System, accent: AccentColor::Windows, animations: true }
    }
}

/// Light or dark mode of Kyse's windows, or a color theme: the ones of its logo
/// and the most used in editors and terminals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTheme {
    #[default]
    System,
    Light,
    Dark,
    KyseDark,
    KyseLight,
    Black,
    CatppuccinMocha,
    CatppuccinLatte,
    Dracula,
    TokyoNight,
    Nord,
    OneDark,
    GruvboxDark,
    GruvboxLight,
    RosePine,
    SolarizedDark,
    SolarizedLight,
}

impl UiTheme {
    pub const ALL: [Self; 17] = [
        Self::System,
        Self::Light,
        Self::Dark,
        Self::KyseDark,
        Self::KyseLight,
        Self::Black,
        Self::CatppuccinMocha,
        Self::CatppuccinLatte,
        Self::Dracula,
        Self::TokyoNight,
        Self::Nord,
        Self::OneDark,
        Self::GruvboxDark,
        Self::GruvboxLight,
        Self::RosePine,
        Self::SolarizedDark,
        Self::SolarizedLight,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::System => t!("Same as Windows"),
            Self::Light => t!("Light"),
            Self::Dark => t!("Dark"),
            Self::KyseDark => t!("Kyse dark"),
            Self::KyseLight => t!("Kyse light"),
            Self::Black => t!("Black"),
            Self::CatppuccinMocha => "Catppuccin Mocha",
            Self::CatppuccinLatte => "Catppuccin Latte",
            Self::Dracula => "Dracula",
            Self::TokyoNight => "Tokyo Night",
            Self::Nord => "Nord",
            Self::OneDark => "One Dark",
            Self::GruvboxDark => "Gruvbox Dark",
            Self::GruvboxLight => "Gruvbox Light",
            Self::RosePine => "Rosé Pine",
            Self::SolarizedDark => "Solarized Dark",
            Self::SolarizedLight => "Solarized Light",
        }
    }

    /// The colors of the theme. `None`: the Windows grays (or black) with the usual
    /// accent color.
    pub fn colors(self) -> Option<ThemeColors> {
        let (dark, layer, surface, text, accent, danger) = match self {
            Self::System | Self::Light | Self::Dark | Self::Black => return None,
            // The logo's: black, cream, amber and red.
            Self::KyseDark => (true, 0x15140F, 0x232118, 0xFEF7E5, 0xFDAD10, 0xFF7B73),
            Self::KyseLight => (false, 0xFEF7E5, 0xFFFDF7, 0x15140F, 0xC93536, 0xB3261E),
            Self::CatppuccinMocha => (true, 0x181825, 0x1E1E2E, 0xCDD6F4, 0xCBA6F7, 0xF38BA8),
            Self::CatppuccinLatte => (false, 0xE6E9EF, 0xEFF1F5, 0x4C4F69, 0x8839EF, 0xD20F39),
            Self::Dracula => (true, 0x21222C, 0x282A36, 0xF8F8F2, 0xBD93F9, 0xFF5555),
            Self::TokyoNight => (true, 0x16161E, 0x1A1B26, 0xC0CAF5, 0x7AA2F7, 0xF7768E),
            Self::Nord => (true, 0x2E3440, 0x3B4252, 0xECEFF4, 0x88C0D0, 0xBF616A),
            Self::OneDark => (true, 0x21252B, 0x282C34, 0xD7DAE0, 0x61AFEF, 0xE06C75),
            Self::GruvboxDark => (true, 0x1D2021, 0x282828, 0xEBDBB2, 0xFABD2F, 0xFB4934),
            Self::GruvboxLight => (false, 0xF2E5BC, 0xFBF1C7, 0x3C3836, 0xAF3A03, 0x9D0006),
            Self::RosePine => (true, 0x191724, 0x1F1D2E, 0xE0DEF4, 0xC4A7E7, 0xEB6F92),
            Self::SolarizedDark => (true, 0x002B36, 0x073642, 0xEEE8D5, 0x2AA198, 0xDC322F),
            Self::SolarizedLight => (false, 0xEEE8D5, 0xFDF6E3, 0x073642, 0x268BD2, 0xDC322F),
        };
        Some(ThemeColors { dark, layer, surface, text, accent, danger })
    }
}

/// The colors of a theme, in 0xRRGGBB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColors {
    pub dark: bool,
    /// Window background.
    pub layer: u32,
    /// Background of cards, panels and menus.
    pub surface: u32,
    pub text: u32,
    pub accent: u32,
    pub danger: u32,
}

/// Accent color of Kyse's windows (switches, selection, focus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    #[default]
    Windows,
    Blue,
    Teal,
    Green,
    Orange,
    Red,
    Pink,
    Purple,
}

impl AccentColor {
    pub const ALL: [Self; 8] = [Self::Windows, Self::Blue, Self::Teal, Self::Green, Self::Orange, Self::Red, Self::Pink, Self::Purple];

    pub fn label(self) -> &'static str {
        match self {
            Self::Windows => t!("Same as Windows"),
            Self::Blue => t!("Blue"),
            Self::Teal => t!("Turquoise"),
            Self::Green => t!("Green"),
            Self::Orange => t!("Orange"),
            Self::Red => t!("Red"),
            Self::Pink => t!("Pink"),
            Self::Purple => t!("Purple"),
        }
    }

    /// RGB (0xRRGGBB) for a dark background and for a light one, like Fluent: a
    /// light tone on dark and a dark one on light (AA contrast). `None`: the
    /// Windows one.
    pub fn rgb(self, dark: bool) -> Option<u32> {
        let (on_dark, on_light) = match self {
            Self::Windows => return None,
            Self::Blue => (0x60CDFF, 0x005FB8),
            Self::Teal => (0x4FD8C8, 0x00756A),
            Self::Green => (0x6CCB5F, 0x0F7B0F),
            Self::Orange => (0xFFB45C, 0xB34700),
            Self::Red => (0xFF99A4, 0xC42B1C),
            Self::Pink => (0xF7A1D8, 0xB4009E),
            Self::Purple => (0xC9A8FF, 0x7A3FD1),
        };
        Some(if dark { on_dark } else { on_light })
    }
}

/// The island's timer: a countdown or pomodoros.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimerConfig {
    /// Running now. It isn't saved: a timer doesn't survive a restart.
    #[serde(skip)]
    pub running: bool,
    /// Minutes of the countdown; 0 = pomodoro.
    pub minutes: u32,
    pub work_minutes: u32,
    pub break_minutes: u32,
    /// Focus mode: Do not disturb during the pomodoro's work phases.
    pub focus_dnd: bool,
}

impl Default for TimerConfig {
    fn default() -> Self {
        Self { running: false, minutes: 25, work_minutes: 25, break_minutes: 5, focus_dnd: true }
    }
}

/// Timer options; 0 is the pomodoro.
pub const TIMER_PRESETS: [u32; 7] = [5, 10, 15, 25, 45, 60, 0];

pub fn timer_label(minutes: u32, cfg: &TimerConfig) -> String {
    match minutes {
        0 => tf!("Pomodoro ({} + {})", cfg.work_minutes, cfg.break_minutes),
        m => awake_duration_label(m),
    }
}

/// A text shortcut: typing `trigger` replaces it with `text`. In `text`,
/// `{date}` (or `{fecha}`) and `{time}` (or `{hora}`) are replaced with the
/// date and the time.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

impl Snippet {
    /// The longest abbreviation: only this many of the last characters typed are
    /// remembered.
    pub const TRIGGER_MAX: usize = 48;

    /// Why it can't be saved among `others`. An abbreviation inside another one
    /// would be replaced first, and the long one could never be typed.
    pub fn problem(&self, others: &[Snippet]) -> Option<String> {
        if self.trigger.trim().is_empty() {
            return Some(t!("Type the abbreviation").into());
        }
        if self.trigger.chars().any(char::is_control) || self.trigger.trim() != self.trigger {
            return Some(t!("The abbreviation can't start or end with a space").into());
        }
        if self.trigger.chars().count() > Self::TRIGGER_MAX {
            return Some(tf!("The abbreviation is too long: up to {} characters", Self::TRIGGER_MAX));
        }
        if self.text.is_empty() {
            return Some(t!("Type the text that replaces it").into());
        }
        let others = || others.iter().map(|o| o.trigger.as_str()).filter(|o| !o.is_empty());
        if others().any(|o| o == self.trigger) {
            return Some(tf!("You already have {}", self.trigger));
        }
        let clash = others().find(|o| o.contains(&self.trigger) || self.trigger.contains(o))?;
        Some(tf!("It clashes with {clash}: one is inside the other"))
    }
}

/// The example ones, with the abbreviations in whichever language.
fn sample_snippets(language: Language) -> Vec<Snippet> {
    let word = |text| crate::i18n::tr_in(language, text);
    let snippet = |trigger: &'static str, text: &str| Snippet { trigger: word(trigger).into(), text: text.into() };
    let (date, time) = if language == Language::Spanish { ("{fecha}", "{hora}") } else { ("{date}", "{time}") };
    vec![snippet(n!(";date"), date), snippet(n!(";time"), time), snippet(n!(";thanks"), word(n!("Thank you very much!")))]
}

/// Mouse and keyboard.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    /// Text expansion with `snippets`.
    pub snippets_enabled: bool,
    pub snippets: Vec<Snippet>,
    /// Remove pointer acceleration (the previous one comes back when turned off).
    pub no_acceleration: bool,
    /// The window under the pointer is activated by itself.
    pub focus_follows_mouse: bool,
    /// Ignore phantom double clicks from worn buttons.
    pub click_filter: bool,
    pub click_filter_ms: u32,
    /// Ignore accidental double presses of a key.
    pub key_filter: bool,
    pub key_filter_ms: u32,
    /// Holding a letter and pressing Space (or ← →) chooses its accent.
    pub quick_accent: bool,
    /// Pressing Ctrl twice in a row points out where the pointer is.
    pub find_mouse: bool,
    /// Shortcut that turns highlighting clicks on or off.
    pub mouse_highlighter: bool,
    pub mouse_highlighter_hotkey: String,
    /// Wait before activating the window under the pointer.
    pub focus_delay_ms: u32,
    /// Alt + drag moves the window (right button: resizes it).
    pub alt_drag: bool,
    /// Go to the next window of the same app.
    pub app_windows: bool,
    /// Holding Ctrl shows the app's shortcuts.
    pub shortcut_sheet: bool,
    /// What the mouse side buttons do.
    pub back_button: ButtonAction,
    pub forward_button: ButtonAction,
    /// What the Copilot key does.
    pub copilot_key: CopilotKey,
    /// With `copilot_key = "open"`: what it opens (a program, a file, a folder or a
    /// link) and what it is called.
    pub copilot_open: String,
    pub copilot_open_name: String,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            snippets_enabled: false,
            snippets: sample_snippets(crate::i18n::language()),
            no_acceleration: false,
            focus_follows_mouse: false,
            click_filter: false,
            click_filter_ms: 60,
            key_filter: false,
            key_filter_ms: 35,
            quick_accent: false,
            find_mouse: true,
            mouse_highlighter: true,
            mouse_highlighter_hotkey: "Super+Alt+H".into(),
            focus_delay_ms: 250,
            alt_drag: false,
            app_windows: true,
            shortcut_sheet: true,
            back_button: ButtonAction::Normal,
            forward_button: ButtonAction::Normal,
            copilot_key: CopilotKey::Normal,
            copilot_open: String::new(),
            copilot_open_name: String::new(),
        }
    }
}

/// Sound shortcuts.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub mute_mic: bool,
    pub mute_mic_hotkey: String,
    /// Go to the next audio output (speakers, headphones…).
    pub switch_output: bool,
    pub switch_output_hotkey: String,
    /// When headphones or speakers are connected, move the sound to them.
    pub follow_new_output: bool,
    /// Connect or disconnect Bluetooth headphones that are already paired.
    pub bluetooth: bool,
    pub bluetooth_hotkey: String,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            mute_mic: true,
            mute_mic_hotkey: "Super+Alt+Shift+M".into(),
            switch_output: true,
            switch_output_hotkey: "Super+Alt+O".into(),
            follow_new_output: true,
            bluetooth: true,
            bluetooth_hotkey: "Super+Alt+Shift+O".into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ClipboardConfig {
    /// Remove the tracking (utm_…, fbclid…) from copied links.
    pub clean_urls: bool,
    /// History of what was copied (text), with its shortcut and how many it keeps.
    pub history: bool,
    pub history_hotkey: String,
    pub history_size: u32,
    /// Keep copied images too.
    pub history_images: bool,
    /// Preview of the file selected in File Explorer.
    pub peek: bool,
    pub peek_key: PeekKey,
}

impl Default for ClipboardConfig {
    fn default() -> Self {
        Self {
            clean_urls: true,
            history: true,
            history_hotkey: "Super+Alt+Z".into(),
            history_size: 50,
            history_images: true,
            peek: true,
            peek_key: PeekKey::Space,
        }
    }
}

/// Tools: system monitor, quick actions, copy text from the screen and cleaning
/// mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsConfig {
    /// CPU, memory, network and battery in the quick panel.
    pub monitor_in_panel: bool,
    /// CPU and memory on the island at rest. The old one: CPU and memory on the
    /// island. It moves to `[island.rest]`.
    #[serde(skip_serializing)]
    pub monitor_in_island: bool,
    /// Row of one-click actions in the quick panel.
    pub quick_actions: bool,
    pub copy_text: bool,
    pub copy_text_hotkey: String,
    /// Take the color of any point of the screen.
    pub color_picker: bool,
    pub color_picker_hotkey: String,
    /// Measure distances and areas in pixels.
    pub screen_ruler: bool,
    pub screen_ruler_hotkey: String,
    /// Crop a part of a window and leave it floating on top.
    pub crop_lock: bool,
    pub crop_lock_hotkey: String,
    /// Seconds cleaning mode lasts.
    pub cleaning_seconds: u32,
    /// Format of the color the picker copies.
    pub color_format: ColorFormat,
    /// Launcher: Kyse's features, open apps and actions.
    pub command_bar: bool,
    pub command_bar_hotkey: String,
    /// The launcher also finds installed apps and files, and does sums.
    pub search_apps: bool,
    pub search_files: bool,
    pub search_math: bool,
    /// Convert currencies (downloads the exchange table once a day).
    pub search_money: bool,
    /// List of processes to find and close.
    pub processes: bool,
    pub processes_hotkey: String,
    /// Floating quick note.
    pub notes: bool,
    pub notes_hotkey: String,
    /// Which programs have the selected file open.
    pub file_locks: bool,
    pub file_locks_hotkey: String,
    /// Quick capture: an area of the screen, saved and on the island's shelf.
    pub capture: bool,
    pub capture_hotkey: String,
    /// It opens in the editor before it is saved.
    pub edit_capture: bool,
    /// An area of the screen, floating on top of everything.
    pub pin_capture: bool,
    pub pin_capture_hotkey: String,
    /// Actions on the selected text (search, translate, calculate…).
    pub text_actions: bool,
    pub text_actions_hotkey: String,
    /// Send files to the phone with a QR code (home network).
    pub share_phone: bool,
    pub share_phone_hotkey: String,
    pub receive_phone_hotkey: String,
    /// Rename several files at once.
    pub bulk_rename: bool,
    pub bulk_rename_hotkey: String,
    /// Reminders typed in the launcher; the shortcut shows the pending ones.
    pub reminders: bool,
    pub reminders_hotkey: String,
    /// Convert or shrink the images selected in File Explorer.
    pub convert_images: bool,
    pub convert_images_hotkey: String,
    /// Tidy Downloads into folders by type.
    pub tidy_downloads: bool,
    pub tidy_downloads_hotkey: String,
    /// These only live in the right-click menu of File Explorer.
    pub into_new_folder: bool,
    pub empty_folder: bool,
    pub unpack_folder: bool,
    pub empty_subfolders: bool,
    /// Eject USB disks and see what keeps them busy.
    pub eject_usb: bool,
    pub eject_usb_hotkey: String,
    /// Count how much each program is used (only on this PC).
    pub app_time: bool,
    pub app_time_hotkey: String,
}

/// How the copied color is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ColorFormat {
    #[default]
    Hex,
    Rgb,
    Hsl,
}

impl ColorFormat {
    pub const ALL: [Self; 3] = [Self::Hex, Self::Rgb, Self::Hsl];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hex => "#RRGGBB",
            Self::Rgb => "rgb(r, g, b)",
            Self::Hsl => "hsl(h, s%, l%)",
        }
    }

    /// The color (0xRRGGBB) in this format.
    pub fn format(self, rgb: u32) -> String {
        let (r, g, b) = ((rgb >> 16) & 0xFF, (rgb >> 8) & 0xFF, rgb & 0xFF);
        match self {
            Self::Hex => format!("#{r:02X}{g:02X}{b:02X}"),
            Self::Rgb => format!("rgb({r}, {g}, {b})"),
            Self::Hsl => {
                let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
                let (max, min) = (r.max(g).max(b), r.min(g).min(b));
                let l = (max + min) / 2.0;
                let d = max - min;
                let (h, s) = if d == 0.0 {
                    (0.0, 0.0)
                } else {
                    let s = d / (1.0 - (2.0 * l - 1.0).abs());
                    let h = if max == r {
                        60.0 * (((g - b) / d).rem_euclid(6.0))
                    } else if max == g {
                        60.0 * ((b - r) / d + 2.0)
                    } else {
                        60.0 * ((r - g) / d + 4.0)
                    };
                    (h, s)
                };
                format!("hsl({}, {}%, {}%)", h.round() as i32, (s * 100.0).round() as i32, (l * 100.0).round() as i32)
            }
        }
    }
}

impl Default for ToolsConfig {
    fn default() -> Self {
        Self {
            monitor_in_panel: true,
            monitor_in_island: false,
            quick_actions: true,
            copy_text: true,
            copy_text_hotkey: "Super+Alt+Shift+T".into(),
            color_picker: true,
            color_picker_hotkey: "Super+Alt+C".into(),
            screen_ruler: true,
            screen_ruler_hotkey: "Super+Alt+E".into(),
            crop_lock: true,
            crop_lock_hotkey: "Super+Alt+X".into(),
            cleaning_seconds: 60,
            color_format: ColorFormat::Hex,
            command_bar: true,
            command_bar_hotkey: "Super+Alt+Space".into(),
            search_apps: true,
            search_files: true,
            search_math: true,
            search_money: false,
            processes: true,
            processes_hotkey: "Super+Alt+Delete".into(),
            notes: true,
            notes_hotkey: "Super+Alt+N".into(),
            file_locks: true,
            file_locks_hotkey: "Super+Alt+I".into(),
            capture: true,
            capture_hotkey: "Super+Alt+S".into(),
            edit_capture: true,
            pin_capture: true,
            pin_capture_hotkey: "Super+Alt+Shift+S".into(),
            text_actions: true,
            text_actions_hotkey: "Super+Alt+A".into(),
            share_phone: true,
            share_phone_hotkey: "Super+Alt+Q".into(),
            receive_phone_hotkey: "Super+Alt+Shift+Q".into(),
            bulk_rename: true,
            bulk_rename_hotkey: "Super+Alt+F2".into(),
            reminders: true,
            reminders_hotkey: "Super+Alt+Shift+R".into(),
            convert_images: true,
            convert_images_hotkey: "Super+Alt+Shift+I".into(),
            tidy_downloads: true,
            tidy_downloads_hotkey: "Super+Alt+Shift+D".into(),
            into_new_folder: false,
            empty_folder: false,
            unpack_folder: false,
            empty_subfolders: false,
            eject_usb: true,
            eject_usb_hotkey: "Super+Alt+Shift+E".into(),
            app_time: false,
            app_time_hotkey: "Super+Alt+Shift+U".into(),
        }
    }
}

/// Durations of cleaning mode, in seconds.
pub const CLEANING_DURATIONS: [u32; 3] = [30, 60, 120];

pub fn cleaning_label(seconds: u32) -> String {
    if seconds.is_multiple_of(60) {
        tf!("{} min", seconds / 60)
    } else {
        tf!("{seconds} s")
    }
}

/// Close the app in the foreground with a shortcut, like ⌘Q on a Mac.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuitAppConfig {
    pub enabled: bool,
    pub hotkey: String,
    /// The shortcut has to be held for a moment (protects from pressing it by
    /// accident).
    pub hold: bool,
    /// How long it has to be held, in milliseconds.
    pub hold_ms: u32,
}

impl Default for QuitAppConfig {
    fn default() -> Self {
        Self { enabled: true, hotkey: "Alt+Q".into(), hold: true, hold_ms: 700 }
    }
}

/// Paste the clipboard transformed (capitals, lower case, one line).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextToolsConfig {
    pub enabled: bool,
    pub upper: String,
    pub lower: String,
    pub single_line: String,
}

impl Default for TextToolsConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            upper: "Super+Alt+U".into(),
            lower: "Super+Alt+L".into(),
            single_line: "Super+Alt+J".into(),
        }
    }
}

/// Pin the active window on top of all.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PinWindowConfig {
    pub enabled: bool,
    pub hotkey: String,
}

impl Default for PinWindowConfig {
    fn default() -> Self {
        Self { enabled: true, hotkey: "Super+Alt+P".into() }
    }
}

/// What a hot corner does when the mouse is left in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CornerAction {
    #[default]
    None,
    TaskView,
    Desktop,
    StartMenu,
    Notifications,
    Lock,
    DisplayOff,
}

impl CornerAction {
    pub const ALL: [Self; 7] =
        [Self::None, Self::TaskView, Self::Desktop, Self::StartMenu, Self::Notifications, Self::Lock, Self::DisplayOff];

    pub fn label(self) -> &'static str {
        match self {
            Self::None => t!("Nothing"),
            Self::TaskView => t!("Task view"),
            Self::Desktop => t!("Show the desktop"),
            Self::StartMenu => t!("Start menu"),
            Self::Notifications => t!("Notifications"),
            Self::Lock => t!("Lock the PC"),
            Self::DisplayOff => t!("Turn off the screen"),
        }
    }

    /// The next (or previous) one in the list, going round.
    pub fn cycle(self, forward: bool) -> Self {
        cycle(&Self::ALL, self, forward)
    }
}

/// Corners of the screen, in reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Self; 4] = [Self::TopLeft, Self::TopRight, Self::BottomLeft, Self::BottomRight];

    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => t!("Top left"),
            Self::TopRight => t!("Top right"),
            Self::BottomLeft => t!("Bottom left"),
            Self::BottomRight => t!("Bottom right"),
        }
    }
}

/// Hot corners, as on macOS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotCornersConfig {
    pub enabled: bool,
    /// How long the mouse has to stay in the corner before it acts.
    pub delay_ms: u32,
    pub top_left: CornerAction,
    pub top_right: CornerAction,
    pub bottom_left: CornerAction,
    pub bottom_right: CornerAction,
}

impl Default for HotCornersConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            delay_ms: 300,
            top_left: CornerAction::TaskView,
            top_right: CornerAction::Desktop,
            bottom_left: CornerAction::None,
            bottom_right: CornerAction::None,
        }
    }
}

impl HotCornersConfig {
    pub fn get(&self, corner: Corner) -> CornerAction {
        match corner {
            Corner::TopLeft => self.top_left,
            Corner::TopRight => self.top_right,
            Corner::BottomLeft => self.bottom_left,
            Corner::BottomRight => self.bottom_right,
        }
    }

    pub fn set(&mut self, corner: Corner, action: CornerAction) {
        let slot = match corner {
            Corner::TopLeft => &mut self.top_left,
            Corner::TopRight => &mut self.top_right,
            Corner::BottomLeft => &mut self.bottom_left,
            Corner::BottomRight => &mut self.bottom_right,
        };
        *slot = action;
    }
}

/// Switch between light and dark mode automatically.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoThemeConfig {
    pub enabled: bool,
    /// With sunrise and sunset; if not, at the fixed times.
    pub follow_sun: bool,
    /// Coordinates for the sun. Without them, the center of the country set in
    /// Windows is used.
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// Fixed times, `"HH:MM"`.
    pub light_at: String,
    pub dark_at: String,
}

impl Default for AutoThemeConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            follow_sun: true,
            latitude: None,
            longitude: None,
            light_at: "07:00".into(),
            dark_at: "20:00".into(),
        }
    }
}

/// Durations that can be chosen for keeping awake (minutes; 0 = no limit).
pub const AWAKE_DURATIONS: [u32; 5] = [0, 30, 60, 120, 240];

/// `"Until I turn it off"`, `"30 min"`, `"1 h"`…
pub fn awake_duration_label(minutes: u32) -> String {
    match minutes {
        0 => t!("Until I turn it off").into(),
        m if m % 60 == 0 => tf!("{} h", m / 60),
        m => tf!("{m} min"),
    }
}

fn cycle<T: Copy + PartialEq>(all: &[T], current: T, forward: bool) -> T {
    let i = all.iter().position(|x| *x == current).unwrap_or(0);
    let n = all.len();
    all[if forward { (i + 1) % n } else { (i + n - 1) % n }]
}

/// Next duration in the list, going round.
pub fn cycle_awake_duration(minutes: u32, forward: bool) -> u32 {
    let current = if AWAKE_DURATIONS.contains(&minutes) { minutes } else { 0 };
    cycle(&AWAKE_DURATIONS, current, forward)
}

/// Where the Dynamic Island is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandPosition {
    TopLeft,
    #[default]
    TopCenter,
    TopRight,
    /// Inside the taskbar, on the left.
    TaskbarLeft,
}

impl IslandPosition {
    pub const ALL: [Self; 4] = [Self::TopLeft, Self::TopCenter, Self::TopRight, Self::TaskbarLeft];

    /// Short text for segmented controls.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::TopLeft => t!("Left"),
            Self::TopCenter => t!("Center"),
            Self::TopRight => t!("Right"),
            Self::TaskbarLeft => t!("Taskbar|island position"),
        }
    }

    /// Full text for menus.
    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => t!("Top left"),
            Self::TopCenter => t!("Top center"),
            Self::TopRight => t!("Top right"),
            Self::TaskbarLeft => t!("In the taskbar (left)"),
        }
    }
}

/// Floating items inside the taskbar (settings button, and the island when it
/// is in the taskbar).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    /// Distance from the left edge of the taskbar, in logical pixels. Raise it if
    /// it covers the Widgets or the Start button.
    pub left_margin: f32,
    /// Show the settings button in the taskbar (without it, the panel opens from
    /// the tray icon).
    pub launcher: bool,
    pub launcher_icon: LauncherIcon,
    /// Dark circle behind the icon; without it, only the icon is left.
    pub launcher_background: bool,
    pub launcher_color: LauncherColor,
    /// With the island in the taskbar: the button to its left or to its right.
    pub launcher_side: LauncherSide,
    /// Which part of the taskbar the button goes in.
    pub launcher_place: LauncherPlace,
    /// With `custom`, where it was dropped: 0 is the start of the taskbar and 1 the
    /// end.
    pub launcher_at: f32,
}

impl Default for TaskbarConfig {
    fn default() -> Self {
        Self {
            left_margin: 10.0,
            launcher: true,
            launcher_icon: LauncherIcon::default(),
            launcher_background: true,
            launcher_color: LauncherColor::default(),
            launcher_side: LauncherSide::default(),
            launcher_place: LauncherPlace::default(),
            launcher_at: 0.0,
        }
    }
}

/// Look of the Windows taskbar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    pub enabled: bool,
    pub style: BarStyle,
    /// Color and how strong it is (0–100), in the styles that have it.
    pub color: LauncherColor,
    pub opacity: u32,
    /// Without the line that separates it from the desktop.
    pub hide_line: bool,
    /// With a maximized window, the usual taskbar (on that display).
    pub normal_when_maximized: bool,
    /// Displays with a different look from the rest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub screens: Vec<BarScreen>,
}

/// What can change from one display to another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarFace {
    pub style: BarStyle,
    pub color: LauncherColor,
    pub opacity: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarScreen {
    /// The identifier Windows gives it: it doesn't change when it is unplugged.
    pub screen: String,
    /// What it is called, to show it even when it isn't connected.
    pub name: String,
    pub style: BarStyle,
    pub color: LauncherColor,
    pub opacity: u32,
}

impl Default for BarScreen {
    fn default() -> Self {
        let bar = BarConfig::default();
        Self { screen: String::new(), name: String::new(), style: bar.style, color: bar.color, opacity: bar.opacity }
    }
}

impl BarConfig {
    fn own(&self, screen: &str) -> Option<&BarScreen> {
        self.screens.iter().find(|s| s.screen.eq_ignore_ascii_case(screen))
    }

    pub fn has_own(&self, screen: &str) -> bool {
        self.own(screen).is_some()
    }

    /// The look on a display: its own or everyone's (`None`).
    pub fn face(&self, screen: Option<&str>) -> BarFace {
        match screen.and_then(|s| self.own(s)) {
            Some(s) => BarFace { style: s.style, color: s.color, opacity: s.opacity },
            None => BarFace { style: self.style, color: self.color, opacity: self.opacity },
        }
    }

    /// Changes the look of one display (identifier and name) or everyone's.
    pub fn set_face(&mut self, screen: Option<(&str, &str)>, face: BarFace) {
        let Some((id, name)) = screen else {
            (self.style, self.color, self.opacity) = (face.style, face.color, face.opacity);
            return;
        };
        self.screens.retain(|s| !s.screen.eq_ignore_ascii_case(id));
        self.screens.push(BarScreen { screen: id.into(), name: name.into(), style: face.style, color: face.color, opacity: face.opacity });
    }
}

impl Default for BarConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            style: BarStyle::default(),
            color: LauncherColor::Black,
            opacity: 40,
            hide_line: true,
            normal_when_maximized: false,
            screens: Vec::new(),
        }
    }
}

/// A Mac-style menu bar at the top, instead of the taskbar.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MenuBarConfig {
    pub enabled: bool,
    /// The Windows taskbar hides (with the Dock on).
    pub hide_taskbar: bool,
    /// The window's title, after the name of the app.
    pub title: bool,
}

impl Default for MenuBarConfig {
    fn default() -> Self {
        Self { enabled: false, hide_taskbar: true, title: true }
    }
}

/// Connections, sound, screen and what is playing, in a panel by the clock.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ControlCenterConfig {
    pub enabled: bool,
    pub hotkey: String,
}

impl Default for ControlCenterConfig {
    fn default() -> Self {
        Self { enabled: false, hotkey: "Super+Alt+Shift+C".into() }
    }
}

/// Widgets on the desktop, under the windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct WidgetsConfig {
    pub enabled: bool,
    pub side: WidgetSide,
    pub clock: bool,
    pub month: bool,
    /// It goes out to the internet: nothing is asked until there is a city.
    pub weather: bool,
    pub system: bool,
    pub batteries: bool,
    pub agenda: bool,
    pub city: String,
    pub latitude: f64,
    pub longitude: f64,
    pub fahrenheit: bool,
}

impl Default for WidgetsConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            side: WidgetSide::Left,
            clock: true,
            month: true,
            weather: true,
            system: true,
            batteries: true,
            agenda: false,
            city: String::new(),
            latitude: 0.0,
            longitude: 0.0,
            fahrenheit: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WidgetSide {
    #[default]
    Left,
    Right,
}

impl WidgetSide {
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => t!("Left"),
            Self::Right => t!("Right"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarStyle {
    /// The wallpaper shows as is.
    #[default]
    Clear,
    /// A color, more or less opaque.
    Tint,
    /// Blurred and with color.
    Acrylic,
}

impl BarStyle {
    pub const ALL: [Self; 3] = [Self::Clear, Self::Tint, Self::Acrylic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => t!("Clear"),
            Self::Tint => t!("A color"),
            Self::Acrylic => t!("Frosted glass"),
        }
    }
}

/// Where the alert pill appears when the island is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillPosition {
    Left,
    Center,
    Right,
    /// Bottom center, right above the taskbar (the usual).
    #[default]
    Bottom,
}

impl PillPosition {
    pub const ALL: [Self; 4] = [Self::Left, Self::Center, Self::Right, Self::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => t!("Top left"),
            Self::Center => t!("Top center"),
            Self::Right => t!("Top right"),
            Self::Bottom => t!("Bottom center"),
        }
    }

    /// The equivalent position of the island (`None`: at the bottom, which the
    /// island doesn't have).
    pub fn island_position(self) -> Option<IslandPosition> {
        match self {
            Self::Left => Some(IslandPosition::TopLeft),
            Self::Center => Some(IslandPosition::TopCenter),
            Self::Right => Some(IslandPosition::TopRight),
            Self::Bottom => None,
        }
    }
}

impl IslandConfig {
    /// There is something that shows alerts: the island or, without it, the pill.
    pub fn notices_on(&self) -> bool {
        self.enabled || self.notice_pill
    }
}

/// New versions of Kyse.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SelfUpdate {
    #[default]
    Notify,
    Auto,
    Off,
}

impl SelfUpdate {
    pub const ALL: [Self; 3] = [Self::Notify, Self::Auto, Self::Off];

    pub fn label(self) -> &'static str {
        match self {
            Self::Notify => t!("Notify me"),
            Self::Auto => t!("Install by itself"),
            Self::Off => t!("Never check"),
        }
    }
}

/// Which part of the taskbar the quick panel button goes in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherPlace {
    /// At the start; if Start is there (Windows 10, or icons aligned to the left),
    /// next to the clock.
    #[default]
    Auto,
    Start,
    Center,
    Tray,
    /// Where it was dropped when dragged.
    Custom,
}

impl LauncherPlace {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Start, Self::Center, Self::Tray, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => t!("Automatic"),
            Self::Start => t!("At the start"),
            Self::Center => t!("In the center"),
            Self::Tray => t!("Next to the clock"),
            Self::Custom => t!("Where you dropped it"),
        }
    }
}

/// Side of the settings button when the island is in the taskbar too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherSide {
    /// Before the island (the usual).
    #[default]
    Left,
    /// After the island.
    Right,
}

impl LauncherSide {
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => t!("Left of the island"),
            Self::Right => t!("Right of the island"),
        }
    }
}

/// Icon of the settings button in the taskbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherIcon {
    /// The Kyse logo.
    #[default]
    Kyse,
    Gear,
    Grid,
    Bolt,
    Star,
    Heart,
    Home,
    Dots,
    Robot,
}

impl LauncherIcon {
    /// "Glyph" of the logo: it isn't in the font, it is drawn separately.
    pub const LOGO: char = '\u{F8FF}';

    pub const ALL: [Self; 9] =
        [Self::Kyse, Self::Gear, Self::Grid, Self::Bolt, Self::Star, Self::Heart, Self::Home, Self::Dots, Self::Robot];

    pub fn label(self) -> &'static str {
        match self {
            Self::Kyse => t!("Kyse logo"),
            Self::Gear => t!("Gear"),
            Self::Grid => t!("Grid"),
            Self::Bolt => t!("Bolt"),
            Self::Star => t!("Star"),
            Self::Heart => t!("Heart"),
            Self::Home => t!("Home"),
            Self::Dots => t!("Three dots"),
            Self::Robot => t!("Robot"),
        }
    }

    /// Segoe Fluent Icons glyph.
    pub fn glyph(self) -> char {
        match self {
            Self::Kyse => Self::LOGO,
            Self::Gear => '\u{E713}',
            Self::Grid => '\u{E80A}',
            Self::Bolt => '\u{E945}',
            Self::Star => '\u{E734}',
            Self::Heart => '\u{EB51}',
            Self::Home => '\u{E80F}',
            Self::Dots => '\u{E712}',
            Self::Robot => '\u{E99A}',
        }
    }
}

/// Color of the settings button's icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherColor {
    #[default]
    White,
    /// The Windows accent color.
    Accent,
    Blue,
    Green,
    Orange,
    Pink,
    Purple,
    Red,
    Yellow,
    Black,
}

impl LauncherColor {
    pub const ALL: [Self; 10] = [
        Self::White,
        Self::Accent,
        Self::Blue,
        Self::Green,
        Self::Orange,
        Self::Pink,
        Self::Purple,
        Self::Red,
        Self::Yellow,
        Self::Black,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::White => t!("White"),
            Self::Accent => t!("Windows accent color"),
            Self::Blue => t!("Blue"),
            Self::Green => t!("Green"),
            Self::Orange => t!("Orange"),
            Self::Pink => t!("Pink"),
            Self::Purple => t!("Purple"),
            Self::Red => t!("Red"),
            Self::Yellow => t!("Yellow"),
            Self::Black => t!("Black"),
        }
    }

    /// RGB (0xRRGGBB); `None` for the accent color, which the UI provides.
    pub fn rgb(self) -> Option<u32> {
        match self {
            Self::White => Some(0xFFFFFF),
            Self::Accent => None,
            Self::Blue => Some(0x4CA3FF),
            Self::Green => Some(0x4ADE80),
            Self::Orange => Some(0xFB923C),
            Self::Pink => Some(0xF472B6),
            Self::Purple => Some(0xA78BFA),
            Self::Red => Some(0xF87171),
            Self::Yellow => Some(0xFACC15),
            Self::Black => Some(0x111111),
        }
    }
}

/// Where the music the island shows can come from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaSources {
    pub spotify: bool,
    pub youtube_music: bool,
    pub youtube: bool,
    /// Other websites (Twitch, SoundCloud, other tabs…).
    pub web: bool,
    /// Other apps (Windows media player, VLC, Apple Music…).
    pub apps: bool,
}

impl Default for MediaSources {
    fn default() -> Self {
        Self { spotify: true, youtube_music: true, youtube: true, web: true, apps: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KeepAwakeConfig {
    pub enabled: bool,
    /// Besides preventing sleep, keep the screen on.
    pub keep_display_on: bool,
    /// Minutes it lasts when turned on (0 = until turned off). It doesn't survive
    /// restarting the app.
    pub duration_minutes: u32,
    /// Also while any of these programs is open (`"vlc.exe"`).
    pub while_running: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PastePlainConfig {
    pub enabled: bool,
    /// `global-hotkey` format, e.g. `"Super+Alt+V"` or `"Ctrl+Shift+Alt+V"`.
    pub hotkey: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    pub enabled: bool,
    pub position: IslandPosition,
    /// Show what is playing (Spotify, browser, media player…).
    pub show_media: bool,
    /// Show the volume on the island when it changes.
    pub show_volume: bool,
    /// Wheel over the island: volume (with Ctrl, brightness); middle click mutes.
    pub scroll_volume: bool,
    /// Alert when Caps Lock or Num Lock is pressed.
    pub show_lock_keys: bool,
    /// Show which app is using the microphone or the camera.
    pub show_privacy: bool,
    /// Alert when Bluetooth headphones connect, with their battery.
    pub show_devices: bool,
    /// Shelf: drag files to the island and take them out later.
    pub shelf: bool,
    /// Hide the pill when there is nothing to show.
    pub hide_when_idle: bool,
    /// Hidden, it comes back when the mouse goes over where it would be.
    pub reveal_on_hover: bool,
    /// With the island off, a pill shows only the alerts.
    pub notice_pill: bool,
    pub notice_pill_position: PillPosition,
    /// Hide it with games, full-screen videos or presentations.
    pub hide_in_fullscreen: bool,
    /// The bars move with the real sound.
    pub music_bars: bool,
    /// Alert once when a Bluetooth accessory drops below 20 %.
    pub battery_alerts: bool,
    /// Which music sources wake the island.
    pub media_sources: MediaSources,
    /// How long an alert stays, in seconds.
    pub notice_seconds: u32,
    /// How much each step of the wheel raises or lowers the volume (in %).
    pub volume_step: u32,
    /// Battery percentage of an accessory that triggers the alert.
    pub battery_threshold: u32,
    /// Alert for each file that finishes arriving in Downloads.
    pub downloads: bool,
    /// Laptop battery: when plugged in or unplugged, and when little is left.
    pub laptop_battery: bool,
    /// Synced lyrics of what is playing on the open island.
    pub lyrics: bool,
    /// Look for the lyrics on lrclib.net (sends title, artist, album and length).
    /// When off, only the ones already downloaded are used.
    pub lyrics_online: bool,
    /// Corner roundness of the island, in % (100 = pill; 0 = almost square).
    pub roundness: u32,
    /// What the island shows at rest, when there is nothing else.
    pub rest: IslandRest,
    /// The old one: a single thing ("clock", "battery"). It moves to `rest`.
    #[serde(skip_serializing)]
    pub at_rest: Option<String>,
    /// How it opens: preview when the mouse goes over it, or only with a click.
    pub open_on: IslandOpen,
    /// Which display it goes on.
    pub display: IslandDisplay,
    /// Whether it appears in screenshots and recordings.
    pub in_captures: bool,
    /// Windows notifications also show on the island.
    pub notifications: bool,
    /// With a verification code, a click on the alert copies it.
    pub notification_codes: bool,
    /// Alert when little is left of Claude Code or Codex.
    pub agent_alerts: bool,
    /// Tabs of the open island (with a click), in order.
    pub pages: Vec<IslandPage>,
    /// The order of all of them, hidden ones too, so they come back to their place.
    /// It only counts if it agrees with `pages`, which is in charge.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub page_order: Vec<String>,
    /// What is shown inside each tab, and in what order.
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub parts: Arrangement,
}

/// What the island shows at rest, in this order. With nothing, an empty pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandRest {
    pub clock: bool,
    pub date: bool,
    pub cpu: bool,
    pub gpu: bool,
    pub memory: bool,
    pub download: bool,
    pub upload: bool,
    /// The laptop's battery (on a desktop PC, nothing).
    pub battery: bool,
    /// The lowest of the accessories.
    pub accessories: bool,
    /// How much of the Claude Code or Codex limit is used.
    pub ai_limit: bool,
    /// Today's tokens.
    pub ai_tokens: bool,
}

impl IslandRest {
    /// Something that has to be measured every second.
    pub fn stats(&self) -> bool {
        self.cpu || self.gpu || self.memory || self.download || self.upload || self.battery
    }

    pub fn ai(&self) -> bool {
        self.ai_limit || self.ai_tokens
    }
}

/// How the island opens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandOpen {
    /// When the mouse goes over it, a preview; with a click, fully.
    #[default]
    Hover,
    /// Only with a click.
    Click,
}

impl IslandOpen {
    pub const ALL: [Self; 2] = [Self::Hover, Self::Click];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hover => t!("Preview on hover"),
            Self::Click => t!("Only with a click"),
        }
    }
}

/// Which display the island goes on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandDisplay {
    /// The main one.
    #[default]
    Main,
    /// The one with the mouse.
    Pointer,
}

impl IslandDisplay {
    pub const ALL: [Self; 2] = [Self::Main, Self::Pointer];

    pub fn label(self) -> &'static str {
        match self {
            Self::Main => t!("The main one"),
            Self::Pointer => t!("The one with the mouse"),
        }
    }
}

/// A tab of the open island.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandPage {
    Music,
    Calendar,
    System,
    Timer,
    Files,
    Clipboard,
    Agents,
    Watch,
}

impl IslandPage {
    pub const ALL: [Self; 8] =
        [Self::Music, Self::Calendar, Self::System, Self::Timer, Self::Files, Self::Clipboard, Self::Agents, Self::Watch];

    pub fn label(self) -> &'static str {
        match self {
            Self::Music => t!("Music"),
            Self::Calendar => t!("Calendar"),
            Self::System => t!("System"),
            Self::Timer => t!("Timer"),
            Self::Files => t!("Shelf"),
            Self::Clipboard => t!("Clipboard"),
            Self::Agents => t!("AI agents"),
            Self::Watch => t!("Watch"),
        }
    }

    /// The name it is saved under.
    pub fn id(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Calendar => "calendar",
            Self::System => "system",
            Self::Timer => "timer",
            Self::Files => "files",
            Self::Clipboard => "clipboard",
            Self::Agents => "agents",
            Self::Watch => "watch",
        }
    }
}

/// An item in a tab of the open island that can be removed or moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IslandPart {
    Track,
    Transport,
    Volume,
    Output,
    Lyrics,
    Cpu,
    Gpu,
    Memory,
    Battery,
    Download,
    Upload,
    Accessories,
    Timer5,
    Timer15,
    Timer25,
    Timer45,
    Pomodoro,
    Phone,
    Clear,
    AgentsToday,
    AgentsLimits,
    AgentsSessions,
}

impl IslandPart {
    /// The ones in a tab, in their default order. The tabs that aren't here
    /// (calendar, clipboard, watch) are a list and nothing else.
    pub fn of(page: IslandPage) -> &'static [Self] {
        match page {
            IslandPage::Music => &[Self::Track, Self::Transport, Self::Volume, Self::Output, Self::Lyrics],
            IslandPage::System => {
                &[Self::Cpu, Self::Gpu, Self::Memory, Self::Battery, Self::Download, Self::Upload, Self::Accessories]
            }
            IslandPage::Timer => &[Self::Timer5, Self::Timer15, Self::Timer25, Self::Timer45, Self::Pomodoro],
            IslandPage::Files => &[Self::Phone, Self::Clear],
            IslandPage::Agents => &[Self::AgentsToday, Self::AgentsLimits, Self::AgentsSessions],
            IslandPage::Calendar | IslandPage::Clipboard | IslandPage::Watch => &[],
        }
    }

    pub fn page(self) -> IslandPage {
        IslandPage::ALL.into_iter().find(|&p| Self::of(p).contains(&self)).unwrap_or(IslandPage::Music)
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::Track => "track",
            Self::Transport => "transport",
            Self::Volume => "volume",
            Self::Output => "output",
            Self::Lyrics => "lyrics",
            Self::Cpu => "cpu",
            Self::Gpu => "gpu",
            Self::Memory => "memory",
            Self::Battery => "battery",
            Self::Download => "download",
            Self::Upload => "upload",
            Self::Accessories => "accessories",
            Self::Timer5 => "timer_5",
            Self::Timer15 => "timer_15",
            Self::Timer25 => "timer_25",
            Self::Timer45 => "timer_45",
            Self::Pomodoro => "pomodoro",
            Self::Phone => "phone",
            Self::Clear => "clear",
            Self::AgentsToday => "agents_today",
            Self::AgentsLimits => "agents_limits",
            Self::AgentsSessions => "agents_sessions",
        }
    }
}

impl IslandConfig {
    /// All the tabs in their order, and whether they are shown.
    pub fn page_slots(&self) -> Vec<(IslandPage, bool)> {
        let mut pages: Vec<IslandPage> = Vec::new();
        for &p in &self.pages {
            if !pages.contains(&p) {
                pages.push(p);
            }
        }
        let shown = |order: &[String]| {
            let all = arrange::sorted(order, &IslandPage::ALL, IslandPage::id);
            all.into_iter().map(|p| (p, pages.contains(&p))).collect::<Vec<_>>()
        };
        let slots = shown(&self.page_order);
        if slots.iter().filter(|s| s.1).map(|s| s.0).eq(pages.iter().copied()) {
            return slots;
        }
        // `pages` was edited by hand: it is in charge.
        shown(&pages.iter().map(|p| p.id().to_string()).collect::<Vec<_>>())
    }

    fn set_page_slots(&mut self, slots: &[(IslandPage, bool)]) {
        self.pages = slots.iter().filter(|s| s.1).map(|s| s.0).collect();
        self.page_order = if slots.iter().map(|s| s.0).eq(IslandPage::ALL) {
            Vec::new()
        } else {
            slots.iter().map(|s| s.0.id().to_string()).collect()
        };
    }

    pub fn toggle_page(&mut self, page: IslandPage) {
        let mut slots = self.page_slots();
        if let Some(slot) = slots.iter_mut().find(|s| s.0 == page) {
            slot.1 = !slot.1;
        }
        self.set_page_slots(&slots);
    }

    pub fn move_page(&mut self, page: IslandPage, anchor: IslandPage, after: bool) {
        let slots = self.page_slots();
        let mut order: Vec<IslandPage> = slots.iter().map(|s| s.0).collect();
        if arrange::move_next_to(&mut order, page, anchor, after) {
            let slots: Vec<_> = order.into_iter().map(|p| (p, slots.contains(&(p, true)))).collect();
            self.set_page_slots(&slots);
        }
    }

    /// The items of a tab that are shown, in their order.
    pub fn shown_parts(&self, page: IslandPage) -> Vec<IslandPart> {
        self.parts.visible(IslandPart::of(page), IslandPart::id)
    }

    /// Tabs and items back to the default.
    pub fn reset_layout(&mut self) {
        self.pages = IslandPage::ALL.to_vec();
        self.page_order.clear();
        self.parts = Arrangement::default();
    }
}


impl Default for KeepAwakeConfig {
    fn default() -> Self {
        Self { enabled: false, keep_display_on: true, duration_minutes: 0, while_running: Vec::new() }
    }
}

impl Default for PastePlainConfig {
    fn default() -> Self {
        Self { enabled: true, hotkey: "Super+Alt+V".into() }
    }
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            position: IslandPosition::default(),
            show_media: true,
            show_volume: true,
            scroll_volume: true,
            show_lock_keys: true,
            show_privacy: true,
            show_devices: true,
            shelf: true,
            hide_when_idle: false,
            reveal_on_hover: true,
            notice_pill: true,
            notice_pill_position: PillPosition::default(),
            hide_in_fullscreen: true,
            music_bars: true,
            battery_alerts: true,
            media_sources: MediaSources::default(),
            notice_seconds: 3,
            volume_step: 2,
            battery_threshold: 20,
            downloads: true,
            laptop_battery: true,
            lyrics: true,
            lyrics_online: false,
            roundness: 100,
            rest: IslandRest::default(),
            at_rest: None,
            open_on: IslandOpen::default(),
            display: IslandDisplay::default(),
            in_captures: true,
            notifications: false,
            notification_codes: true,
            agent_alerts: true,
            pages: IslandPage::ALL.to_vec(),
            page_order: Vec::new(),
            parts: Arrangement::default(),
        }
    }
}

impl Config {
    /// Changes the language. Default profiles that weren't touched change their
    /// name.
    pub fn set_language(&mut self, language: Language) {
        if self.profiles.list == ProfilesConfig::samples_in(self.language) {
            for (i, profile) in ProfilesConfig::samples_in(language).into_iter().enumerate() {
                self.rename_profile(i, &profile.name);
            }
        }
        if self.input.snippets == sample_snippets(self.language) {
            self.input.snippets = sample_snippets(language);
        }
        self.language = language;
    }

    /// Renames a profile, also where it is used.
    pub fn rename_profile(&mut self, index: usize, name: &str) {
        use crate::automations::Do;
        let Some(profile) = self.profiles.list.get_mut(index) else { return };
        let old = std::mem::replace(&mut profile.name, name.to_string());
        if self.profiles.active.eq_ignore_ascii_case(&old) {
            self.profiles.active = name.to_string();
        }
        for action in self.automations.rules.iter_mut().flat_map(|r| &mut r.actions) {
            if matches!(Do::parse(action), Some(Do::Profile(p)) if p.eq_ignore_ascii_case(&old)) {
                *action = format!("profile:{name}");
            }
        }
    }

    /// The one for the first start: in English and with few features, so as not to
    /// overwhelm.
    fn first() -> Self {
        crate::i18n::set_language(Language::default());
        let mut cfg = Self::default();
        cfg.use_preset(crate::modules::Preset::Essentials);
        cfg
    }

    /// Loads the configuration; if it doesn't exist or is broken, uses the defaults
    /// (and keeps a copy of the broken file next to it, `config.broken.toml`).
    pub fn load() -> Self {
        let path = paths::config_file();
        // What the file lacks is filled in in its own language.
        if let Some(Spoken { language }) = fs::read_to_string(&path).ok().and_then(|text| toml::from_str(&text).ok()) {
            crate::i18n::set_language(language);
        }
        let cfg = Self::load_from(&path);
        crate::i18n::set_language(cfg.language);
        cfg
    }

    /// Reads the file again with the app running. If it can't be read or is badly
    /// written it is an error, and the caller goes on with what it had.
    pub fn reread() -> anyhow::Result<Self> {
        let cfg = Self::parse(&fs::read_to_string(paths::config_file()).context("read the configuration")?)?;
        crate::i18n::set_language(cfg.language);
        Ok(cfg)
    }

    fn load_from(path: &std::path::Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<Self>(&text) {
                Ok(cfg) => cfg.modernized(),
                Err(err) => {
                    tracing::warn!("invalid config in {}: {err}; using the defaults", path.display());
                    keep_broken(path);
                    Self::default()
                }
            },
            // It is there but can't be read: this isn't the first start.
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!("couldn't read {}: {err}; using the defaults", path.display());
                keep_broken(path);
                Self::default()
            }
            Err(_) => {
                let cfg = Self::first();
                if let Err(err) = cfg.save() {
                    tracing::warn!("couldn't create {}: {err:#}", path.display());
                }
                cfg
            }
        }
    }

    /// The text that is saved (and exported).
    pub fn to_toml(&self) -> anyhow::Result<String> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Reads a configuration (exported or written by hand). Whatever is missing
    /// takes the default value; a file that is empty or isn't TOML is an error.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let table: toml::Table = toml::from_str(text).context("it isn't a TOML file")?;
        if table.is_empty() {
            anyhow::bail!(t!("the file is empty"));
        }
        toml::from_str(text).map(Self::modernized).context("it isn't a Kyse configuration")
    }

    /// Moves what earlier versions saved to its new place.
    fn modernized(mut self) -> Self {
        let rest = &mut self.island.rest;
        match self.island.at_rest.take().as_deref() {
            Some("clock") => rest.clock = true,
            Some("battery") => rest.battery = true,
            _ => {}
        }
        if std::mem::take(&mut self.tools.monitor_in_island) {
            (rest.cpu, rest.memory) = (true, true);
        }
        self
    }

    /// Saves atomically (writes a temporary file and renames it).
    pub fn save(&self) -> anyhow::Result<()> {
        let path = paths::config_file();
        fs::create_dir_all(paths::config_dir()).context("create the configuration folder")?;
        let text = toml::to_string_pretty(self)?;
        paths::write_atomic(&path, text).context("write the configuration")
    }
}

/// Copies the file that couldn't be understood, because saving the next changes
/// writes over it.
fn keep_broken(path: &std::path::Path) {
    let copy = path.with_extension("broken.toml");
    match fs::copy(path, &copy) {
        Ok(_) => tracing::warn!("copy of the original file in {}", copy.display()),
        Err(err) => tracing::warn!("couldn't copy {}: {err}", path.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_config_with_a_typo_is_not_lost() {
        let dir = std::env::temp_dir().join(format!("kyse-config-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("config.toml");
        // Badly written, and with bytes that aren't text.
        for bytes in [&b"language = \"es\"\n[island\n"[..], b"\xff\xfe\x00"] {
            fs::write(&path, bytes).unwrap();
            assert_eq!(Config::load_from(&path), Config::default());
            assert_eq!(fs::read(dir.join("config.broken.toml")).unwrap(), bytes);
            assert_eq!(fs::read(&path).unwrap(), bytes, "reading doesn't change the file");
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn what_the_island_showed_at_rest_is_kept() {
        let old = Config::parse("[island]\nat_rest = \"clock\"\n[tools]\nmonitor_in_island = true\n").unwrap();
        assert_eq!(old.island.rest, IslandRest { clock: true, cpu: true, memory: true, ..Default::default() });
        let text = old.to_toml().unwrap();
        assert!(!text.contains("at_rest") && !text.contains("monitor_in_island"));
        assert_eq!(Config::parse(&text).unwrap(), old);
        assert_eq!(Config::parse("[island]\nat_rest = \"nothing\"\n").unwrap().island.rest, IslandRest::default());
    }

    #[test]
    fn exported_config_reads_back_and_junk_is_refused() {
        let mut cfg = Config::default();
        cfg.island.show_media = false;
        assert_eq!(Config::parse(&cfg.to_toml().unwrap()).unwrap(), cfg);
        assert!(Config::parse("").is_err());
        assert!(Config::parse("hello, this isn't toml").is_err());
    }

    #[test]
    fn renaming_a_profile_follows_it_everywhere() {
        let mut c = Config::default();
        c.profiles.active = "Gaming".into();
        c.automations.rules[0].actions = vec!["profile:gaming".into(), "mute".into()];
        c.rename_profile(1, "Match");
        assert_eq!((c.profiles.active.as_str(), c.profiles.list[1].name.as_str()), ("Match", "Match"));
        assert_eq!(c.automations.rules[0].actions, ["profile:Match", "mute"]);
        // With one changed they are no longer the default ones: the language doesn't
        // touch them.
        c.set_language(Language::Spanish);
        assert_eq!((c.language, c.profiles.list[0].name.as_str()), (Language::Spanish, "Work"));
    }

    #[test]
    fn untouched_samples_follow_the_language() {
        let mut c = Config { language: Language::Spanish, ..Config::default() };
        c.profiles.list = ProfilesConfig::samples_in(Language::Spanish);
        c.input.snippets = sample_snippets(Language::Spanish);
        c.set_language(Language::English);
        assert_eq!((c.profiles.list[0].name.as_str(), c.input.snippets[0].trigger.as_str()), ("Work", ";date"));
        c.input.snippets[0].trigger = ";hoy".into();
        c.set_language(Language::French);
        assert_eq!((c.profiles.list[0].name.as_str(), c.input.snippets[0].trigger.as_str()), ("Travail", ";hoy"));
    }

    #[test]
    fn an_abbreviation_that_could_never_be_typed_is_not_saved() {
        let snippet = |trigger: &str, text: &str| Snippet { trigger: trigger.into(), text: text.into() };
        let others = [snippet(";date", "{date}"), snippet("", "written by hand and left empty")];
        assert_eq!(snippet(";mail", "me@example.com").problem(&others), None);
        assert_eq!(snippet("best regards", "Best regards,\nKia").problem(&others), None);
        for (trigger, text) in [("", "x"), ("  ", "x"), (" ;a", "x"), (";a ", "x"), (";a", ""), (";date", "x"), (";dates", "x"), (";da", "x"), ("date", "x")] {
            assert!(snippet(trigger, text).problem(&others).is_some(), "{trigger:?} {text:?}");
        }
        assert!(snippet(&"a".repeat(Snippet::TRIGGER_MAX + 1), "x").problem(&[]).is_some());
    }

    #[test]
    fn each_screen_can_have_its_own_zones() {
        let mut c = Config::default();
        assert!(!c.to_toml().unwrap().contains("[[zones.screens]]"));
        let drawn = vec![[0.0, 0.0, 0.3, 1.0], [0.3, 0.0, 1.0, 1.0]];
        c.zones.set_layout(Some(("A", "Dell")), ZoneLayout::Own, Some(drawn.clone()));
        let mut c = Config::parse(&c.to_toml().unwrap()).unwrap();
        assert_eq!(c.zones.zones_of(Some("a")), drawn);
        assert_eq!(c.zones.zones_of(Some("B")), ZoneLayout::Columns2.fractions());
        assert_eq!(c.zones.zones_of(None), ZoneLayout::Columns2.fractions());
        // Trying another layout doesn't lose the drawing.
        c.zones.set_layout(Some(("A", "Dell")), ZoneLayout::Grid, None);
        assert_eq!(c.zones.zones_of(Some("A")).len(), 4);
        c.zones.set_layout(Some(("A", "Dell")), ZoneLayout::Own, None);
        assert_eq!((c.zones.zones_of(Some("A")), c.zones.screens.len()), (drawn, 1));
        // With nothing drawn there are zones all the same.
        c.zones.set_layout(None, ZoneLayout::Own, None);
        assert_eq!(c.zones.zones_of(None), ZoneLayout::Columns2.fractions());
    }

    #[test]
    fn each_screen_can_have_its_own_bar() {
        let mut c = Config::default();
        let red = BarFace { style: BarStyle::Tint, color: LauncherColor::White, opacity: 70 };
        c.bar.set_face(Some(("A", "Dell")), red);
        let c = Config::parse(&c.to_toml().unwrap()).unwrap();
        assert_eq!(c.bar.face(Some("a")), red);
        assert_eq!(c.bar.face(Some("B")), c.bar.face(None));
        assert_eq!(c.bar.style, BarStyle::Clear);
    }

    #[test]
    fn old_panel_table_is_ignored() {
        // Older configurations saved the panel's tab (and before that, the folded
        // sections).
        let old: Config = toml::from_str("[panel]\ntab = \"desktop\"\ncollapsed = [\"general\"]\n").unwrap();
        assert_eq!(old, Config { language: Language::Spanish, welcomed: true, ..Config::default() });
    }

    #[test]
    fn hidden_island_tabs_keep_their_place() {
        use IslandPage::*;
        let mut c = Config::default();
        c.island.move_page(System, Music, false);
        c.island.toggle_page(Music);
        assert_eq!(c.island.pages[..2], [System, Calendar]);
        let mut c = Config::parse(&c.to_toml().unwrap()).unwrap();
        assert_eq!(c.island.page_slots()[..3], [(System, true), (Music, false), (Calendar, true)]);
        // A hidden one moves too, and stays hidden.
        c.island.move_page(Music, Watch, true);
        assert_eq!(c.island.page_slots()[7], (Music, false));
        c.island.toggle_page(Music);
        assert_eq!(c.island.pages.last(), Some(&Music));
        c.island.reset_layout();
        assert_eq!(c.island, IslandConfig::default());
    }

    #[test]
    fn island_pages_written_by_hand_win() {
        use IslandPage::*;
        let old = Config::parse("[island]\npages = [\"timer\", \"music\"]\npage_order = [\"music\", \"timer\"]\n").unwrap();
        let shown: Vec<_> = old.island.page_slots().into_iter().filter(|s| s.1).map(|s| s.0).collect();
        assert_eq!(shown, [Timer, Music]);
        assert_eq!(old.island.page_slots().len(), IslandPage::ALL.len());
        assert!(Config::parse("[island]\npages = []\n").unwrap().island.page_slots().iter().all(|s| !s.1));
    }

    #[test]
    fn island_parts_are_named_once() {
        let mut ids: Vec<_> = IslandPage::ALL.into_iter().flat_map(IslandPart::of).map(|p| p.id()).collect();
        for page in IslandPage::ALL {
            assert!(IslandPart::of(page).iter().all(|p| p.page() == page));
        }
        ids.sort_unstable();
        assert!(ids.windows(2).all(|w| w[0] != w[1]));
    }

    #[test]
    fn untouched_layouts_are_not_saved() {
        let text = Config::default().to_toml().unwrap();
        assert!(!text.contains("page_order") && !text.contains("[island.parts]") && !text.contains("[panel."));
        let mut c = Config::default();
        c.panel.tabs.toggle("tools");
        c.island.parts.toggle("gpu");
        assert_eq!(Config::parse(&c.to_toml().unwrap()).unwrap(), c);
        assert!(!c.island.shown_parts(IslandPage::System).contains(&IslandPart::Gpu));
    }

    #[test]
    fn roundtrip_with_position() {
        let mut cfg = Config::default();
        cfg.island.position = IslandPosition::TaskbarLeft;
        let text = toml::to_string_pretty(&cfg).unwrap();
        assert!(text.contains("position = \"taskbar_left\""));
        assert_eq!(toml::from_str::<Config>(&text).unwrap(), cfg);
    }

    #[test]
    fn cycles_wrap_around() {
        assert_eq!(cycle_awake_duration(0, true), 30);
        assert_eq!(cycle_awake_duration(0, false), 240);
        assert_eq!(cycle_awake_duration(7, true), 30, "an odd value goes back to the first one");
        assert_eq!(CornerAction::DisplayOff.cycle(true), CornerAction::None);
        assert_eq!(awake_duration_label(90), "90 min");
        assert_eq!(awake_duration_label(120), "2 h");
        let mut corners = HotCornersConfig::default();
        corners.set(Corner::BottomRight, CornerAction::Lock);
        assert_eq!(corners.get(Corner::BottomRight), CornerAction::Lock);
        let text = toml::to_string_pretty(&Config { hot_corners: corners, ..Config::default() }).unwrap();
        assert!(text.contains("bottom_right = \"lock\""));
    }

    #[test]
    fn old_config_without_new_fields_still_loads() {
        let cfg: Config = toml::from_str("[island]\nenabled = false\n").unwrap();
        assert!(!cfg.island.enabled);
        assert_eq!(cfg.island.position, IslandPosition::TopCenter);
        assert_eq!(cfg.taskbar, TaskbarConfig::default());
    }

    #[test]
    fn running_timer_is_not_saved() {
        let mut cfg = Config::default();
        cfg.timer.running = true;
        let text = toml::to_string_pretty(&cfg).unwrap();
        // (Keep awake's "while_running" is something else.)
        let saved: toml::Table = toml::from_str(&text).unwrap();
        assert!(!saved["timer"].as_table().unwrap().contains_key("running"));
        assert!(!toml::from_str::<Config>(&text).unwrap().timer.running);
        assert_eq!(timer_label(0, &cfg.timer), "Pomodoro (25 + 5)");
        assert_eq!(cleaning_label(120), "2 min");
    }
}
