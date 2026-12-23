use std::fs;

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::arrange::{self, Arrangement};
use crate::i18n::Language;
use crate::paths;

/// Configuración completa. Cada campo tiene valor por defecto, así que un
/// `config.toml` incompleto (o de una versión anterior) sigue cargando.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
#[derive(Default)]
pub struct Config {
    /// Las configuraciones de antes no lo dicen: estaban en español.
    #[serde(default = "Language::before")]
    pub language: Language,
    /// Ya pasó por la bienvenida (las configuraciones de antes, también).
    #[serde(default = "yes")]
    pub welcomed: bool,
    pub start_with_windows: bool,
    /// Qué hacer cuando sale una versión nueva de Kyse.
    pub updates: SelfUpdate,
    /// Funciones quitadas (Ajustes › Funciones): no se ven ni se cargan.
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
    pub timer: TimerConfig,
    pub input: InputConfig,
    pub audio: AudioConfig,
    pub clipboard: ClipboardConfig,
    pub tools: ToolsConfig,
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

/// Qué se ve en el panel rápido y en qué orden (Ajustes › Panel rápido).
/// Nada guardado: como de fábrica. (`tab` y `collapsed` ya se usaron.)
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub tabs: Arrangement,
    /// Las filas de todas las pestañas; cada una se ordena dentro de la suya.
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub rows: Arrangement,
    /// Los botones de «Acciones rápidas».
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub actions: Arrangement,
}

/// Brillo, contraste y entrada de los monitores externos (por su cable).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonitorsConfig {
    pub enabled: bool,
    pub brighter_hotkey: String,
    pub darker_hotkey: String,
    /// Abre la lista con el brillo, el contraste y las entradas de cada uno.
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

/// Escritorios virtuales con atajos.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DesktopsConfig {
    pub enabled: bool,
    /// Con un número, va a ese escritorio; con Mayús además, lleva la ventana.
    pub keys: DesktopKeys,
    /// Llevar la ventana activa al escritorio de al lado.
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

/// Las teclas que, con un número, llevan a un escritorio.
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
            Self::WinCtrlAlt => t!("Win + Ctrl + Alt + número"),
            Self::Alt => t!("Alt + número"),
            Self::None => t!("Ninguna"),
        }
    }

    /// La combinación para el escritorio `n` (1–9); con `shift`, la que lleva la ventana.
    pub fn combo(self, n: u8, shift: bool) -> Option<String> {
        let mods = match self {
            Self::WinCtrlAlt => "Super+Ctrl+Alt",
            Self::Alt => "Alt",
            Self::None => return None,
        };
        Some(format!("{mods}{}+{n}", if shift { "+Shift" } else { "" }))
    }
}

/// Lo que hace un botón lateral del ratón.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonAction {
    /// Lo de siempre (atrás o adelante).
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
            Self::Normal => t!("Lo de siempre"),
            Self::Copy => t!("Copiar"),
            Self::Paste => t!("Pegar"),
            Self::PastePlain => t!("Pegar como texto plano"),
            Self::ClipboardHistory => t!("Portapapeles"),
            Self::PlayPause => t!("Reproducir o pausar"),
            Self::NextTrack => t!("Canción siguiente"),
            Self::PreviousTrack => t!("Canción anterior"),
            Self::MuteMic => t!("Silenciar el micrófono"),
            Self::TaskView => t!("Vista de tareas"),
            Self::Desktop => t!("Mostrar el escritorio"),
            Self::Capture => t!("Captura rápida"),
            Self::CommandBar => t!("Buscador rápido"),
            Self::CloseTab => t!("Cerrar la pestaña"),
        }
    }
}

/// Lo que hace la tecla Copilot de los teclados nuevos, que por dentro pulsa
/// Mayús + Win + F23.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CopilotKey {
    /// Lo que diga Windows.
    #[default]
    Normal,
    CommandBar,
    /// Lo de `copilot_open`.
    Open,
    /// La tecla que había antes en ese sitio.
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
            Self::Normal => t!("Lo de siempre"),
            Self::CommandBar => t!("Buscador rápido"),
            Self::Open => t!("Abrir una app o un enlace"),
            Self::RightCtrl => t!("Ctrl derecho"),
            Self::ContextMenu => t!("Tecla de menú"),
            Self::ClipboardHistory => t!("Portapapeles"),
            Self::PastePlain => t!("Pegar como texto plano"),
            Self::Capture => t!("Captura rápida"),
            Self::CopyText => t!("Copiar texto de la pantalla"),
            Self::Notes => t!("Nota rápida"),
            Self::MuteMic => t!("Silenciar el micrófono"),
            Self::PlayPause => t!("Reproducir o pausar"),
            Self::NextTrack => t!("Canción siguiente"),
            Self::TaskView => t!("Vista de tareas"),
            Self::Desktop => t!("Mostrar el escritorio"),
            Self::Nothing => t!("Nada"),
        }
    }
}

/// Perfiles: varias acciones de las automatizaciones a la vez, encendidas a
/// mano o por una regla (`profile:<nombre>`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfilesConfig {
    /// El elegido a mano; vacío si no hay ninguno.
    pub active: String,
    pub list: Vec<Profile>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    /// `work`, `game`, `study`, `home`, `moon` o `music`.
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
    /// Los tres de fábrica, con el nombre en el idioma elegido.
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
            profile(n!("Trabajo"), ProfileIcon::Work, &["focus", "keep_awake"]),
            profile(n!("Juego"), ProfileIcon::Game, &["focus", "no_dock", "no_island", "normal_taskbar", "light_effects"]),
            profile(n!("Clase"), ProfileIcon::Study, &["focus", "mute", "keep_awake"]),
        ]
    }

    pub fn find(&self, name: &str) -> Option<&Profile> {
        self.list.iter().find(|p| p.name.eq_ignore_ascii_case(name.trim()))
    }

    /// Un nombre que no tenga otro: "Perfil", "Perfil 2"…
    pub fn free_name(&self, base: &str) -> String {
        let base = if base.trim().is_empty() { t!("Perfil") } else { base.trim() };
        (1..).map(|n| if n == 1 { base.to_string() } else { format!("{base} {n}") }).find(|n| self.find(n).is_none()).unwrap_or_default()
    }
}

/// Funciones propias (`functions.rs`). Las que aparecen en la carpeta sin
/// haberlas creado o importado desde Kyse empiezan apagadas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct FunctionsConfig {
    pub enabled: bool,
    /// Las encendidas, por su nombre de archivo.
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

/// Reglas «cuando pase esto, haz aquello».
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutomationsConfig {
    pub enabled: bool,
    pub rules: Vec<Rule>,
}

/// Una regla. `when` y cada acción de `actions` son textos cortos (ver
/// `automations.rs`), para poder escribirlas a mano en el archivo.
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

/// Calendario en la isla: la próxima reunión, desde el enlace iCal del calendario.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalendarConfig {
    pub enabled: bool,
    /// Dirección iCal (privada) del calendario: Google, Outlook, iCloud…
    pub ics_url: String,
    /// Avisar estos minutos antes de empezar (0 = solo al empezar).
    pub remind_minutes: u32,
    /// Cuenta atrás en la isla cerrada durante la hora antes de cada reunión.
    pub countdown: bool,
    /// En la isla cerrada, cuánto le queda a la reunión en curso.
    pub time_left: bool,
}

impl Default for CalendarConfig {
    fn default() -> Self {
        Self { enabled: true, ics_url: String::new(), remind_minutes: 5, countdown: false, time_left: false }
    }
}

/// Dock al estilo de macOS: apps fijadas y abiertas, con ampliación al pasar
/// el ratón.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    pub enabled: bool,
    pub position: DockPosition,
    pub hide: DockHide,
    /// Tamaño de los iconos en reposo (DIPs).
    pub icon_size: u32,
    /// Cuánto crece el icono bajo el ratón, en % (0 = sin ampliación).
    pub magnification: u32,
    /// Opacidad del fondo, en %.
    pub opacity: u32,
    /// Apps abiertas que no están fijadas, tras un separador.
    pub show_running: bool,
    /// Punto debajo de las apps abiertas.
    pub indicators: bool,
    /// Rebote al abrir una app.
    pub bounce: bool,
    /// Rebote cuando una app pide atención (parpadea en la barra).
    pub attention: bool,
    /// Nombre de la app encima del icono al pasar el ratón.
    pub labels: bool,
    /// Apps, carpetas o archivos fijados, en orden.
    pub items: Vec<DockItem>,
    /// Ya se copiaron las apps ancladas a la barra de tareas (la primera vez).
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
            items: Vec::new(),
            seeded: false,
        }
    }
}

/// Algo fijado en el Dock: un .exe, un acceso directo (.lnk), una carpeta, un
/// archivo o una app de la Tienda (`shell:AppsFolder\<AUMID>`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DockItem {
    pub path: String,
    /// Nombre que se enseña (vacío: el del archivo).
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
            Self::Bottom => t!("Abajo"),
            Self::Left => t!("A la izquierda"),
            Self::Right => t!("A la derecha"),
        }
    }
}

/// Cuándo se esconde el Dock (vuelve al llevar el ratón a su borde).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DockHide {
    /// Siempre a la vista.
    Never,
    /// Cuando una ventana lo tapa.
    #[default]
    Overlap,
    /// Siempre, en cuanto se aparta el ratón (como en macOS).
    Always,
}

impl DockHide {
    pub const ALL: [Self; 3] = [Self::Never, Self::Overlap, Self::Always];

    pub fn label(self) -> &'static str {
        match self {
            Self::Never => t!("Nunca"),
            Self::Overlap => t!("Cuando una ventana lo tapa"),
            Self::Always => t!("Siempre, al apartar el ratón"),
        }
    }
}

/// Zonas: arrastrar una ventana con Mayús la coloca en una zona de la pantalla.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ZonesConfig {
    pub enabled: bool,
    pub layout: ZoneLayout,
    /// Separación entre zonas y con los bordes, en píxeles (a 100 %).
    pub gap: u32,
    /// Devolver las ventanas a su sitio al volver a conectar una pantalla.
    pub restore_windows: bool,
    /// Abre las distribuciones de ventanas con nombre.
    pub layouts_hotkey: String,
}

impl Default for ZonesConfig {
    fn default() -> Self {
        Self { enabled: true, layout: ZoneLayout::Columns2, gap: 8, restore_windows: true, layouts_hotkey: "Super+Alt+Shift+W".into() }
    }
}

/// Cómo se reparte la pantalla en zonas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ZoneLayout {
    #[default]
    Columns2,
    Columns3,
    /// Una columna ancha en medio y dos estrechas a los lados.
    Priority,
    /// Una grande a la izquierda y dos apiladas a la derecha.
    MainAndStack,
    Grid,
    Rows2,
}

impl ZoneLayout {
    pub const ALL: [Self; 6] = [Self::Columns2, Self::Columns3, Self::Priority, Self::MainAndStack, Self::Grid, Self::Rows2];

    pub fn label(self) -> &'static str {
        match self {
            Self::Columns2 => t!("Dos columnas"),
            Self::Columns3 => t!("Tres columnas"),
            Self::Priority => t!("Columna central ancha"),
            Self::MainAndStack => t!("Una grande y dos apiladas"),
            Self::Grid => t!("Cuatro cuartos"),
            Self::Rows2 => t!("Dos filas"),
        }
    }

    /// Las zonas como fracciones (izquierda, arriba, derecha, abajo) de 0 a 1.
    pub fn fractions(self) -> Vec<[f32; 4]> {
        match self {
            Self::Columns2 => vec![[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0]],
            Self::Columns3 => vec![[0.0, 0.0, 1.0 / 3.0, 1.0], [1.0 / 3.0, 0.0, 2.0 / 3.0, 1.0], [2.0 / 3.0, 0.0, 1.0, 1.0]],
            Self::Priority => vec![[0.0, 0.0, 0.25, 1.0], [0.25, 0.0, 0.75, 1.0], [0.75, 0.0, 1.0, 1.0]],
            Self::MainAndStack => vec![[0.0, 0.0, 0.6, 1.0], [0.6, 0.0, 1.0, 0.5], [0.6, 0.5, 1.0, 1.0]],
            Self::Grid => vec![[0.0, 0.0, 0.5, 0.5], [0.5, 0.0, 1.0, 0.5], [0.0, 0.5, 0.5, 1.0], [0.5, 0.5, 1.0, 1.0]],
            Self::Rows2 => vec![[0.0, 0.0, 1.0, 0.5], [0.0, 0.5, 1.0, 1.0]],
        }
    }
}

/// Qué tecla abre la vista previa en el Explorador.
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
            Self::Space => t!("Espacio"),
            Self::CtrlSpace => t!("Ctrl+Espacio"),
        }
    }
}

/// Aspecto del panel rápido y de Ajustes.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub theme: UiTheme,
    pub accent: AccentColor,
    /// Animaciones de Kyse (además, se apagan si Windows las tiene apagadas).
    pub animations: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self { theme: UiTheme::System, accent: AccentColor::Windows, animations: true }
    }
}

/// Modo claro u oscuro de las ventanas de Kyse, o un tema de colores: los de
/// su logo y los que más se usan en editores y terminales.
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
            Self::System => t!("Como Windows"),
            Self::Light => t!("Claro"),
            Self::Dark => t!("Oscuro"),
            Self::KyseDark => t!("Kyse oscuro"),
            Self::KyseLight => t!("Kyse claro"),
            Self::Black => t!("Negro"),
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

    /// Los colores del tema. `None`: los grises de Windows (o el negro) con el
    /// color de énfasis de siempre.
    pub fn colors(self) -> Option<ThemeColors> {
        let (dark, layer, surface, text, accent, danger) = match self {
            Self::System | Self::Light | Self::Dark | Self::Black => return None,
            // Los del logo: negro, crema, ámbar y rojo.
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

/// Los colores de un tema, en 0xRRGGBB.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeColors {
    pub dark: bool,
    /// Fondo de la ventana.
    pub layer: u32,
    /// Fondo de tarjetas, paneles y menús.
    pub surface: u32,
    pub text: u32,
    pub accent: u32,
    pub danger: u32,
}

/// Color de énfasis de las ventanas de Kyse (interruptores, selección, foco).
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
            Self::Windows => t!("Como Windows"),
            Self::Blue => t!("Azul"),
            Self::Teal => t!("Turquesa"),
            Self::Green => t!("Verde"),
            Self::Orange => t!("Naranja"),
            Self::Red => t!("Rojo"),
            Self::Pink => t!("Rosa"),
            Self::Purple => t!("Morado"),
        }
    }

    /// RGB (0xRRGGBB) para fondo oscuro y para fondo claro, como Fluent: un
    /// tono claro sobre oscuro y uno oscuro sobre claro (contraste AA).
    /// `None`: el de Windows.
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

/// Temporizador de la isla: una cuenta atrás o pomodoros.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimerConfig {
    /// En marcha ahora. No se guarda: un temporizador no sobrevive a reiniciar.
    #[serde(skip)]
    pub running: bool,
    /// Minutos de la cuenta atrás; 0 = pomodoro.
    pub minutes: u32,
    pub work_minutes: u32,
    pub break_minutes: u32,
    /// Modo concentración: No molestar durante los ratos de trabajo del pomodoro.
    pub focus_dnd: bool,
}

impl Default for TimerConfig {
    fn default() -> Self {
        Self { running: false, minutes: 25, work_minutes: 25, break_minutes: 5, focus_dnd: true }
    }
}

/// Opciones del temporizador; 0 es el pomodoro.
pub const TIMER_PRESETS: [u32; 7] = [5, 10, 15, 25, 45, 60, 0];

pub fn timer_label(minutes: u32, cfg: &TimerConfig) -> String {
    match minutes {
        0 => tf!("Pomodoro ({} + {})", cfg.work_minutes, cfg.break_minutes),
        m => awake_duration_label(m),
    }
}

/// Un atajo de texto: al escribir `trigger` se sustituye por `text`.
/// En `text`, `{date}` (o `{fecha}`) y `{time}` (o `{hora}`) se cambian por la fecha y la hora.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub trigger: String,
    pub text: String,
}

/// Los de ejemplo, con las abreviaturas en el idioma que sea.
fn sample_snippets(language: Language) -> Vec<Snippet> {
    let word = |text| crate::i18n::tr_in(language, text);
    let snippet = |trigger: &'static str, text: &str| Snippet { trigger: word(trigger).into(), text: text.into() };
    let (date, time) = if language == Language::Spanish { ("{fecha}", "{hora}") } else { ("{date}", "{time}") };
    vec![snippet(n!(";fecha"), date), snippet(n!(";hora"), time), snippet(n!(";gracias"), word(n!("¡Muchas gracias!")))]
}

/// Ratón y teclado.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    /// Expansión de texto con `snippets`.
    pub snippets_enabled: bool,
    pub snippets: Vec<Snippet>,
    /// Quitar la aceleración del puntero (vuelve la de antes al apagarlo).
    pub no_acceleration: bool,
    /// La ventana bajo el puntero se activa sola.
    pub focus_follows_mouse: bool,
    /// Ignorar dobles clics fantasma de botones gastados.
    pub click_filter: bool,
    pub click_filter_ms: u32,
    /// Ignorar pulsaciones dobles accidentales de una tecla.
    pub key_filter: bool,
    pub key_filter_ms: u32,
    /// Mantener una letra y pulsar Espacio (o ← →) elige su acento.
    pub quick_accent: bool,
    /// Pulsar Ctrl dos veces seguidas señala dónde está el puntero.
    pub find_mouse: bool,
    /// Atajo que enciende o apaga el resaltado de los clics.
    pub mouse_highlighter: bool,
    pub mouse_highlighter_hotkey: String,
    /// Espera antes de activar la ventana bajo el puntero.
    pub focus_delay_ms: u32,
    /// Alt + arrastrar mueve la ventana (botón derecho: la cambia de tamaño).
    pub alt_drag: bool,
    /// Pasar a la siguiente ventana de la misma app.
    pub app_windows: bool,
    /// Mantener Ctrl enseña los atajos de la app.
    pub shortcut_sheet: bool,
    /// Qué hacen los botones laterales del ratón.
    pub back_button: ButtonAction,
    pub forward_button: ButtonAction,
    /// Qué hace la tecla Copilot.
    pub copilot_key: CopilotKey,
    /// Con `copilot_key = "open"`: qué abre (un programa, un archivo, una
    /// carpeta o un enlace) y cómo se llama.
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

/// Atajos de sonido.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    pub mute_mic: bool,
    pub mute_mic_hotkey: String,
    /// Pasar a la siguiente salida de audio (altavoces, auriculares…).
    pub switch_output: bool,
    pub switch_output_hotkey: String,
    /// Al conectar unos auriculares o altavoces, pasar el sonido a ellos.
    pub follow_new_output: bool,
    /// Conectar o desconectar unos auriculares Bluetooth ya emparejados.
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
    /// Quitar el rastreo (utm_…, fbclid…) de los enlaces copiados.
    pub clean_urls: bool,
    /// Historial de lo copiado (texto), con su atajo y cuántos guarda.
    pub history: bool,
    pub history_hotkey: String,
    pub history_size: u32,
    /// Guardar también las imágenes copiadas.
    pub history_images: bool,
    /// Vista previa del archivo seleccionado en el Explorador.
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

/// Herramientas: monitor del sistema, acciones rápidas, copiar texto de la
/// pantalla y modo limpieza.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ToolsConfig {
    /// CPU, memoria, red y batería en el panel rápido.
    pub monitor_in_panel: bool,
    /// CPU y memoria en la isla en reposo.
    /// Lo de antes: CPU y memoria en la isla. Pasa a `[island.rest]`.
    #[serde(skip_serializing)]
    pub monitor_in_island: bool,
    /// Fila de acciones de un clic en el panel rápido.
    pub quick_actions: bool,
    pub copy_text: bool,
    pub copy_text_hotkey: String,
    /// Tomar el color de cualquier punto de la pantalla.
    pub color_picker: bool,
    pub color_picker_hotkey: String,
    /// Medir distancias y zonas en píxeles.
    pub screen_ruler: bool,
    pub screen_ruler_hotkey: String,
    /// Recortar una parte de una ventana y dejarla flotando encima.
    pub crop_lock: bool,
    pub crop_lock_hotkey: String,
    /// Segundos que dura el modo limpieza.
    pub cleaning_seconds: u32,
    /// Formato del color que copia el selector.
    pub color_format: ColorFormat,
    /// Buscador rápido: funciones de Kyse, apps abiertas y acciones.
    pub command_bar: bool,
    pub command_bar_hotkey: String,
    /// El buscador también encuentra apps instaladas, archivos y hace cuentas.
    pub search_apps: bool,
    pub search_files: bool,
    pub search_math: bool,
    /// Convertir monedas (descarga la tabla de cambio una vez al día).
    pub search_money: bool,
    /// Lista de procesos para buscar y cerrar.
    pub processes: bool,
    pub processes_hotkey: String,
    /// Nota rápida flotante.
    pub notes: bool,
    pub notes_hotkey: String,
    /// Qué programas tienen abierto el archivo seleccionado.
    pub file_locks: bool,
    pub file_locks_hotkey: String,
    /// Captura rápida: una zona de la pantalla, guardada y al estante de la isla.
    pub capture: bool,
    pub capture_hotkey: String,
    /// Una zona de la pantalla, flotando encima de todo.
    pub pin_capture: bool,
    pub pin_capture_hotkey: String,
    /// Acciones sobre el texto seleccionado (buscar, traducir, calcular…).
    pub text_actions: bool,
    pub text_actions_hotkey: String,
    /// Pasar archivos al móvil con un QR (red de casa).
    pub share_phone: bool,
    pub share_phone_hotkey: String,
    pub receive_phone_hotkey: String,
    /// Cambiar el nombre a varios archivos a la vez.
    pub bulk_rename: bool,
    pub bulk_rename_hotkey: String,
    /// Recordatorios que se escriben en el buscador; el atajo enseña los pendientes.
    pub reminders: bool,
    pub reminders_hotkey: String,
    /// Convertir o achicar las imágenes seleccionadas en el Explorador.
    pub convert_images: bool,
    pub convert_images_hotkey: String,
    /// Ordenar Descargas en carpetas por tipo.
    pub tidy_downloads: bool,
    pub tidy_downloads_hotkey: String,
    /// Expulsar discos USB y ver qué los tiene ocupados.
    pub eject_usb: bool,
    pub eject_usb_hotkey: String,
    /// Contar cuánto se usa cada programa (solo en este PC).
    pub app_time: bool,
    pub app_time_hotkey: String,
}

/// Cómo se escribe el color copiado.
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

    /// El color (0xRRGGBB) en este formato.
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
            eject_usb: true,
            eject_usb_hotkey: "Super+Alt+Shift+E".into(),
            app_time: false,
            app_time_hotkey: "Super+Alt+Shift+U".into(),
        }
    }
}

/// Duraciones del modo limpieza, en segundos.
pub const CLEANING_DURATIONS: [u32; 3] = [30, 60, 120];

pub fn cleaning_label(seconds: u32) -> String {
    if seconds.is_multiple_of(60) {
        tf!("{} min", seconds / 60)
    } else {
        tf!("{seconds} s")
    }
}

/// Cerrar la app en primer plano con un atajo, como ⌘Q en Mac.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct QuitAppConfig {
    pub enabled: bool,
    pub hotkey: String,
    /// Hay que mantener el atajo un momento (protege de pulsarlo sin querer).
    pub hold: bool,
    /// Cuánto hay que mantenerlo, en milisegundos.
    pub hold_ms: u32,
}

impl Default for QuitAppConfig {
    fn default() -> Self {
        Self { enabled: true, hotkey: "Alt+Q".into(), hold: true, hold_ms: 700 }
    }
}

/// Pegar el portapapeles transformado (mayúsculas, minúsculas, una línea).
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

/// Fijar la ventana activa por encima de todas.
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

/// Qué hace una esquina activa al dejar el ratón en ella.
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
            Self::None => t!("Nada"),
            Self::TaskView => t!("Vista de tareas"),
            Self::Desktop => t!("Mostrar el escritorio"),
            Self::StartMenu => t!("Menú Inicio"),
            Self::Notifications => t!("Notificaciones"),
            Self::Lock => t!("Bloquear el PC"),
            Self::DisplayOff => t!("Apagar la pantalla"),
        }
    }

    /// La siguiente (o anterior) de la lista, dando la vuelta.
    pub fn cycle(self, forward: bool) -> Self {
        cycle(&Self::ALL, self, forward)
    }
}

/// Esquinas de la pantalla, en el orden de lectura.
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
            Self::TopLeft => t!("Arriba a la izquierda"),
            Self::TopRight => t!("Arriba a la derecha"),
            Self::BottomLeft => t!("Abajo a la izquierda"),
            Self::BottomRight => t!("Abajo a la derecha"),
        }
    }
}

/// Esquinas activas, como en macOS.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotCornersConfig {
    pub enabled: bool,
    /// Cuánto hay que dejar el ratón en la esquina antes de que actúe.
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

/// Cambiar entre modo claro y oscuro solo.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoThemeConfig {
    pub enabled: bool,
    /// Con el amanecer y el atardecer; si no, a las horas fijas.
    pub follow_sun: bool,
    /// Coordenadas para el sol. Sin ellas se usa el centro del país de Windows.
    pub latitude: Option<f64>,
    pub longitude: Option<f64>,
    /// Horas fijas, `"HH:MM"`.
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

/// Duraciones que se pueden elegir para mantener despierto (minutos; 0 = sin límite).
pub const AWAKE_DURATIONS: [u32; 5] = [0, 30, 60, 120, 240];

/// `"Hasta desactivarlo"`, `"30 min"`, `"1 h"`…
pub fn awake_duration_label(minutes: u32) -> String {
    match minutes {
        0 => t!("Hasta desactivarlo").into(),
        m if m % 60 == 0 => tf!("{} h", m / 60),
        m => tf!("{m} min"),
    }
}

fn cycle<T: Copy + PartialEq>(all: &[T], current: T, forward: bool) -> T {
    let i = all.iter().position(|x| *x == current).unwrap_or(0);
    let n = all.len();
    all[if forward { (i + 1) % n } else { (i + n - 1) % n }]
}

/// Siguiente duración de la lista, dando la vuelta.
pub fn cycle_awake_duration(minutes: u32, forward: bool) -> u32 {
    let current = if AWAKE_DURATIONS.contains(&minutes) { minutes } else { 0 };
    cycle(&AWAKE_DURATIONS, current, forward)
}

/// Dónde se dibuja la Dynamic Island.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandPosition {
    TopLeft,
    #[default]
    TopCenter,
    TopRight,
    /// Dentro de la barra de tareas, a la izquierda.
    TaskbarLeft,
}

impl IslandPosition {
    pub const ALL: [Self; 4] = [Self::TopLeft, Self::TopCenter, Self::TopRight, Self::TaskbarLeft];

    /// Texto corto para controles segmentados.
    pub fn short_label(self) -> &'static str {
        match self {
            Self::TopLeft => t!("Izquierda"),
            Self::TopCenter => t!("Centro"),
            Self::TopRight => t!("Derecha"),
            Self::TaskbarLeft => t!("Barra"),
        }
    }

    /// Texto completo para menús.
    pub fn label(self) -> &'static str {
        match self {
            Self::TopLeft => t!("Arriba a la izquierda"),
            Self::TopCenter => t!("Arriba al centro"),
            Self::TopRight => t!("Arriba a la derecha"),
            Self::TaskbarLeft => t!("En la barra de tareas (izquierda)"),
        }
    }
}

/// Elementos flotantes dentro de la barra de tareas (botón de ajustes y la
/// isla cuando está en la barra).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TaskbarConfig {
    /// Separación desde el borde izquierdo de la barra, en píxeles lógicos.
    /// Súbela si tapa el botón de Widgets o el de Inicio.
    pub left_margin: f32,
    /// Mostrar el botón de ajustes en la barra (sin él, el panel se abre
    /// desde el icono de la bandeja).
    pub launcher: bool,
    pub launcher_icon: LauncherIcon,
    /// Círculo oscuro detrás del icono; sin él queda solo el icono.
    pub launcher_background: bool,
    pub launcher_color: LauncherColor,
    /// Con la isla en la barra: el botón a su izquierda o a su derecha.
    pub launcher_side: LauncherSide,
    /// En qué parte de la barra va el botón.
    pub launcher_place: LauncherPlace,
    /// Con `custom`, dónde se soltó: 0 es el principio de la barra y 1 el final.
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

/// Aspecto de la barra de tareas de Windows.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarConfig {
    pub enabled: bool,
    pub style: BarStyle,
    /// Color y cuánto se nota (0–100), en los estilos que lo llevan.
    pub color: LauncherColor,
    pub opacity: u32,
    /// Sin la línea que la separa del escritorio.
    pub hide_line: bool,
    /// Con una ventana maximizada, la barra de siempre (en esa pantalla).
    pub normal_when_maximized: bool,
    /// Pantallas con otro aspecto que las demás.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub screens: Vec<BarScreen>,
}

/// Lo que puede cambiar de una pantalla a otra.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BarFace {
    pub style: BarStyle,
    pub color: LauncherColor,
    pub opacity: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BarScreen {
    /// El identificador que le da Windows: no cambia al desenchufarla.
    pub screen: String,
    /// Cómo se llama, para enseñarla aunque no esté conectada.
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

    /// El aspecto en una pantalla: el suyo o el de todas (`None`).
    pub fn face(&self, screen: Option<&str>) -> BarFace {
        match screen.and_then(|s| self.own(s)) {
            Some(s) => BarFace { style: s.style, color: s.color, opacity: s.opacity },
            None => BarFace { style: self.style, color: self.color, opacity: self.opacity },
        }
    }

    /// Cambia el aspecto de una pantalla (identificador y nombre) o el de todas.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BarStyle {
    /// Se ve el fondo de pantalla tal cual.
    #[default]
    Clear,
    /// Un color, más o menos opaco.
    Tint,
    /// Desenfocada y con color.
    Acrylic,
}

impl BarStyle {
    pub const ALL: [Self; 3] = [Self::Clear, Self::Tint, Self::Acrylic];

    pub fn label(self) -> &'static str {
        match self {
            Self::Clear => t!("Transparente"),
            Self::Tint => t!("De un color"),
            Self::Acrylic => t!("Cristal esmerilado"),
        }
    }
}

/// Dónde sale la píldora de avisos cuando la isla está apagada.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PillPosition {
    Left,
    Center,
    Right,
    /// Abajo al centro, justo encima de la barra de tareas (lo normal).
    #[default]
    Bottom,
}

impl PillPosition {
    pub const ALL: [Self; 4] = [Self::Left, Self::Center, Self::Right, Self::Bottom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => t!("Arriba a la izquierda"),
            Self::Center => t!("Arriba al centro"),
            Self::Right => t!("Arriba a la derecha"),
            Self::Bottom => t!("Abajo al centro"),
        }
    }

    /// La posición equivalente de la isla (`None`: abajo, que la isla no tiene).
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
    /// Hay algo que muestra avisos: la isla o, sin ella, la píldora.
    pub fn notices_on(&self) -> bool {
        self.enabled || self.notice_pill
    }
}

/// Las versiones nuevas de Kyse.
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
            Self::Notify => t!("Avisarme"),
            Self::Auto => t!("Instalarlas solas"),
            Self::Off => t!("No buscarlas"),
        }
    }
}

/// En qué parte de la barra de tareas va el botón del panel rápido.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherPlace {
    /// Al principio; si ahí está Inicio (Windows 10, o los iconos alineados a
    /// la izquierda), junto al reloj.
    #[default]
    Auto,
    Start,
    Center,
    Tray,
    /// Donde se soltó al arrastrarlo.
    Custom,
}

impl LauncherPlace {
    pub const ALL: [Self; 5] = [Self::Auto, Self::Start, Self::Center, Self::Tray, Self::Custom];

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => t!("Automática"),
            Self::Start => t!("Al principio"),
            Self::Center => t!("En el centro"),
            Self::Tray => t!("Junto al reloj"),
            Self::Custom => t!("Donde lo soltaste"),
        }
    }
}

/// Lado del botón de ajustes cuando la isla también está en la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherSide {
    /// Delante de la isla (lo normal).
    #[default]
    Left,
    /// Detrás de la isla.
    Right,
}

impl LauncherSide {
    pub const ALL: [Self; 2] = [Self::Left, Self::Right];

    pub fn label(self) -> &'static str {
        match self {
            Self::Left => t!("A la izquierda de la isla"),
            Self::Right => t!("A la derecha de la isla"),
        }
    }
}

/// Icono del botón de ajustes de la barra.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherIcon {
    /// El logo de Kyse.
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
    /// "Glifo" del logo: no es de la fuente, se dibuja aparte.
    pub const LOGO: char = '\u{F8FF}';

    pub const ALL: [Self; 9] =
        [Self::Kyse, Self::Gear, Self::Grid, Self::Bolt, Self::Star, Self::Heart, Self::Home, Self::Dots, Self::Robot];

    pub fn label(self) -> &'static str {
        match self {
            Self::Kyse => t!("Logo de Kyse"),
            Self::Gear => t!("Rueda"),
            Self::Grid => t!("Cuadrícula"),
            Self::Bolt => t!("Rayo"),
            Self::Star => t!("Estrella"),
            Self::Heart => t!("Corazón"),
            Self::Home => t!("Casa"),
            Self::Dots => t!("Tres puntos"),
            Self::Robot => t!("Robot"),
        }
    }

    /// Glifo de Segoe Fluent Icons.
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

/// Color del icono del botón de ajustes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LauncherColor {
    #[default]
    White,
    /// El color de énfasis de Windows.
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
            Self::White => t!("Blanco"),
            Self::Accent => t!("Color de énfasis de Windows"),
            Self::Blue => t!("Azul"),
            Self::Green => t!("Verde"),
            Self::Orange => t!("Naranja"),
            Self::Pink => t!("Rosa"),
            Self::Purple => t!("Morado"),
            Self::Red => t!("Rojo"),
            Self::Yellow => t!("Amarillo"),
            Self::Black => t!("Negro"),
        }
    }

    /// RGB (0xRRGGBB); `None` para el color de énfasis, que pone la UI.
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

/// De dónde puede venir la música que muestra la isla.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaSources {
    pub spotify: bool,
    pub youtube_music: bool,
    pub youtube: bool,
    /// El resto de webs (Twitch, SoundCloud, otras pestañas…).
    pub web: bool,
    /// El resto de apps (reproductor de Windows, VLC, Apple Music…).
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
    /// Además de evitar la suspensión, mantener la pantalla encendida.
    pub keep_display_on: bool,
    /// Minutos que dura al activarlo (0 = hasta desactivarlo). No sobrevive a
    /// un reinicio de la app.
    pub duration_minutes: u32,
    /// También mientras esté abierto alguno de estos programas (`"vlc.exe"`).
    pub while_running: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PastePlainConfig {
    pub enabled: bool,
    /// Formato de `global-hotkey`, p. ej. `"Super+Alt+V"` o `"Ctrl+Shift+Alt+V"`.
    pub hotkey: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    pub enabled: bool,
    pub position: IslandPosition,
    /// Mostrar lo que suena (Spotify, navegador, reproductor…).
    pub show_media: bool,
    /// Mostrar el volumen en la isla cuando cambia.
    pub show_volume: bool,
    /// Rueda sobre la isla: volumen (con Ctrl, brillo); clic central silencia.
    pub scroll_volume: bool,
    /// Avisar al pulsar Bloq Mayús o Bloq Num.
    pub show_lock_keys: bool,
    /// Indicar qué app usa el micrófono o la cámara.
    pub show_privacy: bool,
    /// Avisar al conectar auriculares Bluetooth, con su batería.
    pub show_devices: bool,
    /// Estante: arrastra archivos a la isla y sácalos luego.
    pub shelf: bool,
    /// Ocultar la píldora cuando no hay nada que mostrar.
    pub hide_when_idle: bool,
    /// Oculta, reaparece al pasar el ratón por donde estaría.
    pub reveal_on_hover: bool,
    /// Con la isla apagada, una píldora arriba muestra solo los avisos.
    pub notice_pill: bool,
    pub notice_pill_position: PillPosition,
    /// Ocultarla con juegos, vídeos a pantalla completa o presentaciones.
    pub hide_in_fullscreen: bool,
    /// Las barritas se mueven con el sonido real.
    pub music_bars: bool,
    /// Avisar una vez cuando un accesorio Bluetooth baja del 20 %.
    pub battery_alerts: bool,
    /// Qué fuentes de música activan la isla.
    pub media_sources: MediaSources,
    /// Cuánto se ve un aviso, en segundos.
    pub notice_seconds: u32,
    /// Cuánto sube o baja el volumen cada paso de la rueda (en %).
    pub volume_step: u32,
    /// Porcentaje de batería de un accesorio que dispara el aviso.
    pub battery_threshold: u32,
    /// Avisar de cada archivo que termina de llegar a Descargas.
    pub downloads: bool,
    /// Batería del portátil: al enchufar o desenchufar, y cuando queda poca.
    pub laptop_battery: bool,
    /// Letra sincronizada de lo que suena en la isla abierta.
    pub lyrics: bool,
    /// Buscar la letra en lrclib.net (envía título, artista, álbum y
    /// duración). Apagado, solo se usa la que ya se descargó antes.
    pub lyrics_online: bool,
    /// Redondeo de las esquinas de la isla, en % (100 = píldora; 0 = casi
    /// cuadrada).
    pub roundness: u32,
    /// Qué muestra la isla en reposo, cuando no hay nada más.
    pub rest: IslandRest,
    /// Lo de antes: una sola cosa ("clock", "battery"). Pasa a `rest`.
    #[serde(skip_serializing)]
    pub at_rest: Option<String>,
    /// Cómo se abre: vista previa al pasar el ratón, o solo con un clic.
    pub open_on: IslandOpen,
    /// En qué pantalla va.
    pub display: IslandDisplay,
    /// Si sale en capturas de pantalla y grabaciones.
    pub in_captures: bool,
    /// Las notificaciones de Windows también salen en la isla.
    pub notifications: bool,
    /// Con un código de verificación, un clic en el aviso lo copia.
    pub notification_codes: bool,
    /// Avisar cuando queda poco de Claude Code o Codex.
    pub agent_alerts: bool,
    /// Pestañas de la isla abierta (con un clic), en orden.
    pub pages: Vec<IslandPage>,
    /// El orden de todas, también las escondidas, para que vuelvan a su sitio.
    /// Solo cuenta si está de acuerdo con `pages`, que es la que manda.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub page_order: Vec<String>,
    /// Lo que se ve dentro de cada pestaña, y en qué orden.
    #[serde(skip_serializing_if = "Arrangement::is_empty")]
    pub parts: Arrangement,
}

/// Qué enseña la isla en reposo, en este orden. Sin nada, una píldora vacía.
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
    /// La batería del portátil (en un sobremesa, nada).
    pub battery: bool,
    /// La más baja de los accesorios.
    pub accessories: bool,
    /// Lo gastado del límite de Claude Code o de Codex.
    pub ai_limit: bool,
    /// Los tokens de hoy.
    pub ai_tokens: bool,
}

impl IslandRest {
    /// Algo que hay que medir cada segundo.
    pub fn stats(&self) -> bool {
        self.cpu || self.gpu || self.memory || self.download || self.upload || self.battery
    }

    pub fn ai(&self) -> bool {
        self.ai_limit || self.ai_tokens
    }
}

/// Cómo se abre la isla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandOpen {
    /// Al pasar el ratón, una vista previa; con un clic, entera.
    #[default]
    Hover,
    /// Solo con un clic.
    Click,
}

impl IslandOpen {
    pub const ALL: [Self; 2] = [Self::Hover, Self::Click];

    pub fn label(self) -> &'static str {
        match self {
            Self::Hover => t!("Vista previa al pasar el ratón"),
            Self::Click => t!("Solo con un clic"),
        }
    }
}

/// En qué pantalla va la isla.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandDisplay {
    /// La principal.
    #[default]
    Main,
    /// La que tiene el ratón.
    Pointer,
}

impl IslandDisplay {
    pub const ALL: [Self; 2] = [Self::Main, Self::Pointer];

    pub fn label(self) -> &'static str {
        match self {
            Self::Main => t!("La principal"),
            Self::Pointer => t!("La que tiene el ratón"),
        }
    }
}

/// Una pestaña de la isla abierta.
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
            Self::Music => t!("Música"),
            Self::Calendar => t!("Calendario"),
            Self::System => t!("Sistema"),
            Self::Timer => t!("Temporizador"),
            Self::Files => t!("Estante"),
            Self::Clipboard => t!("Portapapeles"),
            Self::Agents => t!("Agentes de IA"),
            Self::Watch => t!("Vigilar"),
        }
    }

    /// El nombre con el que se guarda.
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

/// Un elemento de una pestaña de la isla abierta que se puede quitar o mover.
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
    /// Los de una pestaña, en su orden de fábrica. Las que no están aquí
    /// (calendario, portapapeles, vigilar) son una lista y nada más.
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
    /// Todas las pestañas en su orden, y si se ven.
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
        // Se editó `pages` a mano: manda ella.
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

    /// Los elementos de una pestaña que se ven, en su orden.
    pub fn shown_parts(&self, page: IslandPage) -> Vec<IslandPart> {
        self.parts.visible(IslandPart::of(page), IslandPart::id)
    }

    /// Pestañas y elementos como de fábrica.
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
    /// Cambia de idioma. Los perfiles de fábrica que no se tocaron cambian de nombre.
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

    /// Cambia el nombre de un perfil, también donde se usa.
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

    /// La del primer arranque: en inglés y con pocas funciones, para no abrumar.
    fn first() -> Self {
        crate::i18n::set_language(Language::default());
        let mut cfg = Self::default();
        cfg.use_preset(crate::modules::Preset::Essentials);
        cfg
    }

    /// Carga la configuración; si no existe o está rota, usa valores por defecto
    /// (y del archivo roto guarda una copia al lado, `config.broken.toml`).
    pub fn load() -> Self {
        let path = paths::config_file();
        let cfg = Self::load_from(&path);
        crate::i18n::set_language(cfg.language);
        cfg
    }

    /// Vuelve a leer el archivo con la aplicación en marcha. Si no se puede
    /// leer o está mal escrito es un error, y quien llama sigue con lo que tenía.
    pub fn reread() -> anyhow::Result<Self> {
        let cfg = Self::parse(&fs::read_to_string(paths::config_file()).context("leer la configuración")?)?;
        crate::i18n::set_language(cfg.language);
        Ok(cfg)
    }

    fn load_from(path: &std::path::Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => match toml::from_str::<Self>(&text) {
                Ok(cfg) => cfg.modernized(),
                Err(err) => {
                    tracing::warn!("config inválida en {}: {err}; uso valores por defecto", path.display());
                    keep_broken(path);
                    Self::default()
                }
            },
            // Está pero no se deja leer: no es el primer arranque.
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
                tracing::warn!("no pude leer {}: {err}; uso valores por defecto", path.display());
                keep_broken(path);
                Self::default()
            }
            Err(_) => {
                let cfg = Self::first();
                if let Err(err) = cfg.save() {
                    tracing::warn!("no pude crear {}: {err:#}", path.display());
                }
                cfg
            }
        }
    }

    /// El texto que se guarda (y se exporta).
    pub fn to_toml(&self) -> anyhow::Result<String> {
        Ok(toml::to_string_pretty(self)?)
    }

    /// Lee una configuración (exportada o escrita a mano). Lo que falte toma
    /// el valor de fábrica; un archivo vacío o que no es TOML es un error.
    pub fn parse(text: &str) -> anyhow::Result<Self> {
        let table: toml::Table = toml::from_str(text).context("no es un archivo TOML")?;
        if table.is_empty() {
            anyhow::bail!(t!("el archivo está vacío"));
        }
        toml::from_str(text).map(Self::modernized).context("no es una configuración de Kyse")
    }

    /// Pasa a su sitio nuevo lo que guardaron versiones anteriores.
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

    /// Guarda de forma atómica (escribe un temporal y lo renombra).
    pub fn save(&self) -> anyhow::Result<()> {
        let path = paths::config_file();
        fs::create_dir_all(paths::config_dir()).context("crear carpeta de configuración")?;
        let text = toml::to_string_pretty(self)?;
        paths::write_atomic(&path, text).context("escribir la configuración")
    }
}

/// Copia el archivo que no se pudo entender, porque al guardar los próximos
/// cambios se escribe encima.
fn keep_broken(path: &std::path::Path) {
    let copy = path.with_extension("broken.toml");
    match fs::copy(path, &copy) {
        Ok(_) => tracing::warn!("copia del archivo original en {}", copy.display()),
        Err(err) => tracing::warn!("no pude copiar {}: {err}", path.display()),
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
        // Mal escrita, y con bytes que no son texto.
        for bytes in [&b"language = \"es\"\n[island\n"[..], b"\xff\xfe\x00"] {
            fs::write(&path, bytes).unwrap();
            assert_eq!(Config::load_from(&path), Config::default());
            assert_eq!(fs::read(dir.join("config.broken.toml")).unwrap(), bytes);
            assert_eq!(fs::read(&path).unwrap(), bytes, "leer no cambia el archivo");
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
        assert!(Config::parse("hola, esto no es toml").is_err());
    }

    #[test]
    fn renaming_a_profile_follows_it_everywhere() {
        let mut c = Config::default();
        c.profiles.active = "Juego".into();
        c.automations.rules[0].actions = vec!["profile:juego".into(), "mute".into()];
        c.rename_profile(1, "Partida");
        assert_eq!((c.profiles.active.as_str(), c.profiles.list[1].name.as_str()), ("Partida", "Partida"));
        assert_eq!(c.automations.rules[0].actions, ["profile:Partida", "mute"]);
        // Con uno cambiado ya no son los de fábrica: el idioma no los toca.
        c.set_language(Language::English);
        assert_eq!((c.language, c.profiles.list[0].name.as_str()), (Language::English, "Trabajo"));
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
        // Las configs de antes guardaban la pestaña del panel (y antes, las secciones plegadas).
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
        // Una escondida también se mueve, y sigue escondida.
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
        assert_eq!(cycle_awake_duration(7, true), 30, "un valor raro vuelve al principio");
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
        // ("while_running" de mantener despierto es otra cosa.)
        let saved: toml::Table = toml::from_str(&text).unwrap();
        assert!(!saved["timer"].as_table().unwrap().contains_key("running"));
        assert!(!toml::from_str::<Config>(&text).unwrap().timer.running);
        assert_eq!(timer_label(0, &cfg.timer), "Pomodoro (25 + 5)");
        assert_eq!(cleaning_label(120), "2 min");
    }
}
