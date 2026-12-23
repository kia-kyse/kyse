//! Código compartido sin dependencias de Win32: configuración, rutas y textos.

// `t!`, `tf!` y `n!` se usan también aquí dentro.
extern crate self as kyse_core;
#[macro_use]
extern crate kyse_macros;

#[macro_use]
pub mod i18n;
pub mod arrange;
pub mod config;
pub mod paths;
pub mod functions;
pub mod icon;
pub mod convert;
pub mod find;
pub mod json;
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

pub use arrange::Arrangement;
pub use i18n::Language;
pub use config::{
    ButtonAction, CopilotKey, SelfUpdate, DesktopKeys, DesktopsConfig, MonitorsConfig, Profile, ProfileIcon, ProfilesConfig,
    AccentColor, AppearanceConfig, ColorFormat, ThemeColors, UiTheme,
    awake_duration_label, cleaning_label, cycle_awake_duration, timer_label, AudioConfig, AutoThemeConfig,
    AutomationsConfig, BarConfig, BarFace, BarScreen, BarStyle, ClipboardConfig, Config, Corner, Rule, CornerAction, DockConfig, DockHide, DockItem, DockPosition, FunctionsConfig, HotCornersConfig, InputConfig, IslandConfig, IslandDisplay, IslandOpen, IslandPage, IslandPart, IslandPosition, IslandRest, PanelConfig,
    KeepAwakeConfig, LauncherColor, LauncherIcon, LauncherPlace, LauncherSide, PillPosition, PeekKey, ZoneLayout, ZonesConfig, CalendarConfig, MediaSources, PastePlainConfig, PinWindowConfig, QuitAppConfig, Snippet, TaskbarConfig, TextToolsConfig,
    TimerConfig, ToolsConfig, AWAKE_DURATIONS, CLEANING_DURATIONS, TIMER_PRESETS,
};

/// Nombre visible de la aplicación. **Es el único sitio que hay que tocar
/// para renombrarla**: de aquí salen los textos de la UI, la carpeta de
/// configuración, la entrada de inicio con Windows y los nombres internos de
/// ventanas. (Al renombrar, la configuración anterior queda en la carpeta vieja.)
pub const APP_NAME: &str = "Kyse";

/// Minúsculas y sin tildes, letra a letra: no cambia cuántas hay.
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
