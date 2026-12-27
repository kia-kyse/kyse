//! Shared code without Win32 dependencies: configuration, paths and texts.

// `t!`, `tf!` and `n!` are used in here too.
extern crate self as kyse_core;
#[macro_use]
extern crate kyse_macros;

#[macro_use]
pub mod i18n;
pub mod annotate;
pub mod arrange;
pub mod config;
pub mod context_menu;
pub mod paths;
pub mod functions;
pub mod icon;
pub mod convert;
pub mod find;
pub mod json;
pub mod menu_bar;
pub mod reminders;
pub mod modules;
pub mod shortcuts;
pub mod sun;
pub mod text;
pub mod text_actions;
pub mod automations;
pub mod bulk_rename;
pub mod shortcut_sheets;
pub mod url;
pub mod weather;
pub mod zones;

pub use arrange::Arrangement;
pub use context_menu::MenuItem;
pub use i18n::Language;
pub use config::{
    ButtonAction, CopilotKey, SelfUpdate, DesktopKeys, DesktopsConfig, MonitorsConfig, Profile, ProfileIcon, ProfilesConfig,
    AccentColor, AppearanceConfig, ColorFormat, ThemeColors, UiTheme,
    awake_duration_label, cleaning_label, cycle_awake_duration, timer_label, AudioConfig, AutoThemeConfig,
    AutomationsConfig, BarConfig, BarFace, BarScreen, BarStyle, ClipboardConfig, Config, ControlCenterConfig, Corner, Rule, CornerAction, DockConfig, DockHide, DockItem, DockPosition, FunctionsConfig, HotCornersConfig, InputConfig, IslandConfig, IslandDisplay, IslandOpen, IslandPage, IslandPart, IslandPosition, IslandRest, PanelConfig,
    KeepAwakeConfig, LauncherColor, LauncherIcon, LauncherPlace, LauncherSide, MenuBarConfig, MinimizeEffect, PillPosition, PeekKey, ZoneLayout, ZoneScreen, ZonesConfig, CalendarConfig, MediaSources, PastePlainConfig, PinWindowConfig, QuitAppConfig, Snippet, TaskbarConfig, TextToolsConfig,
    TimerConfig, ToolsConfig, WidgetSide, WidgetsConfig, AWAKE_DURATIONS, CLEANING_DURATIONS, TIMER_PRESETS,
};

/// Visible name of the application. **It is the only place to touch to rename
/// it**: the texts in the UI, the configuration folder, the start with Windows
/// entry and the internal window names come from here. (On renaming, the
/// previous configuration stays in the old folder.)
pub const APP_NAME: &str = "Kyse";

/// Lower case and without accents, letter by letter: it doesn't change how many
/// there are.
pub(crate) fn fold(text: &str) -> String {
    text.chars()
        .map(|c| match c.to_lowercase().next().unwrap_or(c) {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            'ё' => 'е',
            c => c,
        })
        .collect()
}

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");
