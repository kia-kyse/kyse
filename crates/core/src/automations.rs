//! "When this happens, do that" rules and profiles (what a rule does, but
//! turned on by hand). They are written as short texts in the configuration so
//! they can be edited there; English and Spanish both work:
//!
//! When: `headphones`, `output:<name>`, `battery<20`, `plugged`, `unplugged`,
//! `fullscreen`, `app:<program>`, `time:22:00-07:00`, `screens:2`,
//! `network:<name>`, `usb`, `usb:<name>`, `idle:10`, `back:10`.
//!
//! What to do: for as long as it lasts, `focus`, `no_dock`, `no_island`,
//! `normal_taskbar`, `light_effects`, `mute`, `keep_awake`, `light`, `dark` or
//! `profile:<name>` (undone at the end); once at the start,
//! `open:<path, app or link>`, `notice:<text>`, `volume:<0-100>`,
//! `brightness:<0-100>`, `contrast:<0-100>`, `input:<monitor input>` (`hdmi1`,
//! `dp1`, `usbc`…; `input:hdmi1@dell` for the monitor with that name),
//! `windows:<saved layout>` or `function:<file>`.


#[derive(Debug, Clone, PartialEq)]
pub enum When {
    Headphones,
    Output(String),
    BatteryBelow(u8),
    Plugged,
    Unplugged,
    Fullscreen,
    App(String),
    /// Minutes since midnight: from, to (it can cross midnight).
    Time(u32, u32),
    Screens(usize),
    /// Network (Wi-Fi or cable) with that name.
    Network(String),
    /// A USB drive or disk or, with a name, that device.
    Usb(Option<String>),
    /// Minutes without touching the PC.
    Idle(u32),
    /// It is touched again after that many minutes without doing so.
    Back(u32),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Do {
    Focus,
    HideDock,
    HideIsland,
    /// The Windows taskbar, without transparency.
    NormalBar,
    MinimalEffects,
    Mute,
    KeepAwake,
    /// Light mode (`true`) or dark.
    Theme(bool),
    /// A profile, by its name.
    Profile(String),
    Open(String),
    Notice(String),
    Volume(u8),
    /// Brightness and contrast of the external monitors.
    Brightness(u8),
    Contrast(u8),
    /// Monitor input (VCP code 0x60) and, if given, of which one.
    Input(u8, Option<String>),
    /// A custom function, by its file name.
    Function(String),
    /// A saved window layout.
    Windows(String),
}

impl Do {
    /// It undoes itself when the condition stops holding.
    pub fn lasting(&self) -> bool {
        matches!(
            self,
            Do::Focus | Do::HideDock | Do::HideIsland | Do::NormalBar | Do::MinimalEffects | Do::Mute | Do::KeepAwake | Do::Theme(_) | Do::Profile(_)
        )
    }
}

/// What the world says now, to check the rules.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// Name of the audio output and whether it is headphones.
    pub output: String,
    pub headphones: bool,
    /// Battery percentage (`None` without a battery) and whether it is plugged in.
    pub battery: Option<u8>,
    pub plugged: bool,
    pub fullscreen: bool,
    /// Running programs, in lower case and without ".exe".
    pub running: Vec<String>,
    pub minutes: u32,
    pub screens: usize,
    /// Names of the connected networks, in lower case.
    pub networks: Vec<String>,
    /// Names of the USB devices, in lower case, and whether there is a USB disk.
    pub usb: Vec<String>,
    pub usb_disk: bool,
    /// Seconds without touching the PC, and how many it had been right before
    /// coming back.
    pub idle: u32,
    pub away: Option<u32>,
}

impl When {
    /// It happens in a moment, it doesn't last: only the one-time actions are
    /// valid.
    pub fn instant(&self) -> bool {
        matches!(self, When::Back(_))
    }

    pub fn parse(text: &str) -> Option<Self> {
        let t = fold(text.trim());
        if let Some(n) = t.strip_prefix("bateria<").or_else(|| t.strip_prefix("battery<")) {
            return n.trim_end_matches('%').trim().parse().ok().map(When::BatteryBelow);
        }
        if let Some((key, value)) = t.split_once(':') {
            let raw = text.trim().split_once(':').map(|(_, v)| v.trim()).unwrap_or_default();
            let minutes = || value.trim().parse().ok().filter(|&m: &u32| m > 0);
            return match key.trim() {
                "output" | "salida" if !raw.is_empty() => Some(When::Output(raw.to_lowercase())),
                "app" if !raw.is_empty() => Some(When::App(raw.to_lowercase().trim_end_matches(".exe").to_string())),
                "network" | "wifi" | "red" if !raw.is_empty() => Some(When::Network(raw.to_lowercase())),
                "usb" if !raw.is_empty() => Some(When::Usb(Some(raw.to_lowercase()))),
                "time" | "hora" => {
                    let (a, b) = value.split_once('-')?;
                    Some(When::Time(crate::sun::parse_hhmm(a.trim())?, crate::sun::parse_hhmm(b.trim())?))
                }
                "screens" | "pantallas" => value.trim().parse().ok().map(When::Screens),
                "idle" | "inactivo" => minutes().map(When::Idle),
                "back" | "vuelta" => minutes().map(When::Back),
                _ => None,
            };
        }
        match t.as_str() {
            "headphones" | "auriculares" | "cascos" => Some(When::Headphones),
            "plugged" | "enchufado" | "cargando" => Some(When::Plugged),
            "unplugged" | "sin_enchufe" | "bateria" => Some(When::Unplugged),
            "fullscreen" | "pantalla_completa" | "juego" => Some(When::Fullscreen),
            "usb" => Some(When::Usb(None)),
            _ => None,
        }
    }

    pub fn holds(&self, f: &Facts) -> bool {
        match self {
            When::Headphones => f.headphones,
            When::Output(name) => f.output.to_lowercase().contains(name.as_str()),
            When::BatteryBelow(n) => f.battery.is_some_and(|b| b < *n) && !f.plugged,
            When::Plugged => f.battery.is_some() && f.plugged,
            When::Unplugged => f.battery.is_some() && !f.plugged,
            When::Fullscreen => f.fullscreen,
            When::App(name) => f.running.iter().any(|r| r == name),
            When::Time(from, to) => {
                if from <= to {
                    (*from..*to).contains(&f.minutes)
                } else {
                    f.minutes >= *from || f.minutes < *to
                }
            }
            When::Screens(n) => f.screens == *n,
            When::Network(name) => f.networks.iter().any(|n| n == name),
            When::Usb(None) => f.usb_disk,
            When::Usb(Some(name)) => f.usb.iter().any(|n| n.contains(name.as_str())),
            When::Idle(m) => f.idle >= m * 60,
            When::Back(m) => f.away.is_some_and(|s| s >= m * 60),
        }
    }

    /// "With headphones on".
    pub fn describe(&self) -> String {
        match self {
            When::Headphones => t!("Con auriculares puestos").into(),
            When::Output(name) => tf!("Con la salida de audio «{name}»"),
            When::BatteryBelow(n) => tf!("Con la batería por debajo del {n} %"),
            When::Plugged => t!("Con el cargador enchufado").into(),
            When::Unplugged => t!("Sin el cargador").into(),
            When::Fullscreen => t!("Con un juego o vídeo a pantalla completa").into(),
            When::App(name) => tf!("Con {name} abierto"),
            When::Time(a, b) => tf!("De {from} a {to}", from = format!("{:02}:{:02}", a / 60, a % 60), to = format!("{:02}:{:02}", b / 60, b % 60)),
            When::Screens(1) => t!("Con una sola pantalla").into(),
            When::Screens(n) => tf!("Con {n} pantallas"),
            When::Network(name) => tf!("En la red «{name}»"),
            When::Usb(None) => t!("Con una memoria USB conectada").into(),
            When::Usb(Some(name)) => tf!("Con «{name}» conectado"),
            When::Idle(1) => t!("Tras un minuto sin tocar el PC").into(),
            When::Idle(n) => tf!("Tras {n} minutos sin tocar el PC"),
            When::Back(1) => t!("Al volver tras un minuto fuera").into(),
            When::Back(n) => tf!("Al volver tras {n} minutos fuera"),
        }
    }
}

impl Do {
    pub fn parse(text: &str) -> Option<Self> {
        let t = fold(text.trim());
        if let Some((key, _)) = t.split_once(':') {
            let raw = text.trim().split_once(':').map(|(_, v)| v.trim()).unwrap_or_default();
            return match key.trim() {
                "open" | "abrir" if !raw.is_empty() => Some(Do::Open(raw.to_string())),
                "notice" | "aviso" if !raw.is_empty() => Some(Do::Notice(raw.to_string())),
                "function" | "funcion" if !raw.is_empty() => Some(Do::Function(raw.to_string())),
                "profile" | "perfil" if !raw.is_empty() => Some(Do::Profile(raw.to_string())),
                "windows" | "ventanas" if !raw.is_empty() => Some(Do::Windows(raw.to_string())),
                "volume" | "volumen" => percent(raw).map(Do::Volume),
                "brightness" | "brillo" => percent(raw).map(Do::Brightness),
                "contrast" | "contraste" => percent(raw).map(Do::Contrast),
                "input" | "entrada" => {
                    let (input, name) = raw.split_once('@').unwrap_or((raw, ""));
                    let name = name.trim().to_lowercase();
                    input_code(input).map(|code| Do::Input(code, (!name.is_empty()).then_some(name)))
                }
                _ => None,
            };
        }
        match t.as_str() {
            "focus" | "concentracion" => Some(Do::Focus),
            "no_dock" | "sin_dock" => Some(Do::HideDock),
            "no_island" | "sin_isla" => Some(Do::HideIsland),
            "normal_taskbar" | "barra_normal" => Some(Do::NormalBar),
            "light_effects" | "efectos_minimos" => Some(Do::MinimalEffects),
            "mute" | "silencio" | "silenciar" => Some(Do::Mute),
            "keep_awake" | "despierto" => Some(Do::KeepAwake),
            "light" | "modo_claro" => Some(Do::Theme(true)),
            "dark" | "modo_oscuro" => Some(Do::Theme(false)),
            _ => None,
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Do::Focus => t!("modo concentración").into(),
            Do::HideDock => t!("sin el Dock").into(),
            Do::HideIsland => t!("sin la isla").into(),
            Do::NormalBar => t!("barra de tareas normal").into(),
            Do::MinimalEffects => t!("sin transparencias ni animaciones").into(),
            Do::Mute => t!("sin sonido").into(),
            Do::KeepAwake => t!("PC despierto").into(),
            Do::Theme(true) => t!("modo claro").into(),
            Do::Theme(false) => t!("modo oscuro").into(),
            Do::Profile(name) => tf!("perfil «{name}»"),
            Do::Open(what) => tf!("abrir {what}", what = open_name(what)),
            Do::Notice(text) => tf!("avisar «{text}»"),
            Do::Volume(v) => tf!("volumen al {v} %"),
            Do::Brightness(v) => tf!("brillo al {v} %"),
            Do::Contrast(v) => tf!("contraste al {v} %"),
            Do::Input(code, None) => tf!("monitor a {}", input_name(*code)),
            Do::Input(code, Some(name)) => tf!("monitor «{name}» a {input}", input = input_name(*code)),
            Do::Function(id) => tf!("tu función «{id}»"),
            Do::Windows(name) => tf!("ventanas como en «{name}»"),
        }
    }
}

fn percent(text: &str) -> Option<u8> {
    text.trim_end_matches('%').trim().parse::<u8>().ok().map(|v| v.min(100))
}

/// A monitor's inputs, by their VCP code 0x60 (MCCS standard).
const INPUTS: [(u8, &str, &str); 12] = [
    (0x0F, "dp1", "DisplayPort 1"),
    (0x10, "dp2", "DisplayPort 2"),
    (0x11, "hdmi1", "HDMI 1"),
    (0x12, "hdmi2", "HDMI 2"),
    (0x1B, "usbc", "USB-C"),
    (0x03, "dvi1", "DVI 1"),
    (0x04, "dvi2", "DVI 2"),
    (0x01, "vga1", "VGA 1"),
    (0x02, "vga2", "VGA 2"),
    (0x05, "video1", "Video 1"),
    (0x07, "svideo1", "S-Video 1"),
    (0x0C, "component1", "Component 1"),
];

/// "HDMI 1", "hdmi-1", "17" or "0x11" → 0x11.
pub fn input_code(text: &str) -> Option<u8> {
    let key: String = text.to_lowercase().replace("displayport", "dp").chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    if let Some((code, ..)) = INPUTS.iter().find(|(_, k, _)| *k == key || k.strip_suffix('1') == Some(key.as_str())) {
        return Some(*code);
    }
    let code = match key.strip_prefix("0x") {
        Some(hex) => u8::from_str_radix(hex, 16).ok(),
        None => key.parse().ok(),
    };
    code.filter(|&c| c > 0)
}

pub fn input_name(code: u8) -> String {
    match INPUTS.iter().find(|(c, ..)| *c == code) {
        Some((_, _, name)) => name.to_string(),
        None => tf!("Entrada {code}"),
    }
}

/// "spotify:" → "spotify"; of a path, only the program.
fn open_name(what: &str) -> &str {
    let what = what.trim_end_matches(':');
    match what.contains("://") {
        true => what,
        false => what.rsplit(['\\', '/']).next().map(|n| n.trim_end_matches(".exe")).filter(|n| !n.is_empty()).unwrap_or(what),
    }
}

/// What someone types when creating a rule: the configuration syntax or, if it
/// isn't that, the name of a program.
pub fn when_from_words(text: &str) -> String {
    let text = text.trim();
    match When::parse(text) {
        Some(_) => text.to_string(),
        None => format!("app:{}", text.trim_end_matches(".exe")),
    }
}

/// The same with what has to be done: whatever looks like a link, a path or a
/// program is opened; the rest is an alert.
pub fn do_from_words(text: &str) -> String {
    let text = text.trim();
    if Do::parse(text).is_some() {
        return text.to_string();
    }
    let lower = text.to_lowercase();
    let opens = lower.contains("://") || lower.starts_with("www.") || lower.ends_with(".exe") || text.contains('\\') || (!text.contains(' ') && text.ends_with(':'));
    let target = if lower.starts_with("www.") { format!("https://{text}") } else { text.to_string() };
    if opens {
        format!("open:{target}")
    } else {
        format!("notice:{text}")
    }
}

/// A rule already understood. `None` if something isn't understood (Settings
/// says so).
pub fn parse_rule(when: &str, actions: &[String]) -> Option<(When, Vec<Do>)> {
    let when = When::parse(when)?;
    let actions: Option<Vec<Do>> = actions.iter().map(|a| Do::parse(a)).collect();
    let actions = actions?;
    (!actions.is_empty()).then_some((when, actions))
}

/// "With headphones on: open spotify, focus mode".
pub fn describe_rule(when: &When, actions: &[Do]) -> String {
    format!("{}: {}", when.describe(), describe_actions(actions))
}

/// "open spotify, focus mode".
pub fn describe_actions(actions: &[Do]) -> String {
    let list: Vec<String> = actions.iter().map(Do::describe).collect();
    list.join(t!(", "))
}

/// The first letter in capitals.
pub fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

fn fold(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' => 'a',
            'é' => 'e',
            'í' => 'i',
            'ó' => 'o',
            'ú' | 'ü' => 'u',
            ' ' => '_',
            c => c,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_triggers() {
        assert_eq!(When::parse("auriculares"), Some(When::Headphones));
        assert_eq!(When::parse("Batería<20"), Some(When::BatteryBelow(20)));
        assert_eq!(When::parse("bateria<15%"), Some(When::BatteryBelow(15)));
        assert_eq!(When::parse("app:Steam.exe"), Some(When::App("steam".into())));
        assert_eq!(When::parse("hora:22:00-07:30"), Some(When::Time(22 * 60, 7 * 60 + 30)));
        assert_eq!(When::parse("pantalla completa"), Some(When::Fullscreen));
        assert_eq!(When::parse("salida:Altavoces"), Some(When::Output("altavoces".into())));
        assert_eq!(When::parse("lluvia"), None);
        assert_eq!(When::parse("wifi:Casa 5G"), Some(When::Network("casa 5g".into())));
        assert_eq!(When::parse("usb"), Some(When::Usb(None)));
        assert_eq!(When::parse("usb:Kingston"), Some(When::Usb(Some("kingston".into()))));
        assert_eq!(When::parse("back:10"), When::parse("vuelta:10"));
        assert_eq!(When::parse("back:0"), None);
        for (en, es) in [("headphones", "auriculares"), ("battery<20", "bateria<20"), ("time:09:00-18:00", "hora:09:00-18:00"), ("fullscreen", "pantalla completa")] {
            assert!(When::parse(en).is_some());
            assert_eq!(When::parse(en), When::parse(es));
        }
    }

    #[test]
    fn parses_actions() {
        assert_eq!(Do::parse("abrir:spotify:"), Some(Do::Open("spotify:".into())));
        assert_eq!(Do::parse("Concentración"), Some(Do::Focus));
        assert_eq!(Do::parse("volumen:150"), Some(Do::Volume(100)));
        assert_eq!(Do::parse("brillo:40 %"), Some(Do::Brightness(40)));
        assert_eq!(Do::parse("input:HDMI 1"), Some(Do::Input(0x11, None)));
        assert_eq!(Do::parse("entrada:DisplayPort-2@Dell U27"), Some(Do::Input(0x10, Some("dell u27".into()))));
        assert_eq!(Do::parse("input:0x1b"), Do::parse("input:usb-c"));
        assert_eq!(Do::parse("input:hdmi"), Some(Do::Input(0x11, None)));
        assert_eq!(Do::parse("input:marte"), None);
        assert!(!Do::parse("brightness:40").unwrap().lasting());
        assert!(Do::parse("sin_dock").unwrap().lasting());
        assert!(!Do::parse("aviso:hola").unwrap().lasting());
        assert_eq!(Do::parse("función:ordenar-lineas"), Some(Do::Function("ordenar-lineas".into())));
        assert_eq!(Do::parse("volar"), None);
        assert_eq!(Do::parse("perfil:Juego"), Some(Do::Profile("Juego".into())));
        for (en, es) in [("focus", "concentración"), ("no_dock", "sin dock"), ("dark", "modo oscuro"), ("volume:30", "volumen:30")] {
            assert!(Do::parse(en).is_some());
            assert_eq!(Do::parse(en), Do::parse(es));
        }
        assert!(parse_rule("auriculares", &["volar".into()]).is_none());
        assert!(parse_rule("auriculares", &[]).is_none());
    }

    #[test]
    fn checks_facts() {
        let mut f = Facts { battery: Some(15), plugged: false, minutes: 23 * 60, ..Default::default() };
        assert!(When::BatteryBelow(20).holds(&f));
        f.plugged = true;
        assert!(!When::BatteryBelow(20).holds(&f));
        assert!(When::Time(22 * 60, 7 * 60).holds(&f));
        f.minutes = 12 * 60;
        assert!(!When::Time(22 * 60, 7 * 60).holds(&f));
        assert!(When::Time(9 * 60, 18 * 60).holds(&f));
        f.running = vec!["steam".into()];
        assert!(When::App("steam".into()).holds(&f));
        assert!(!When::Plugged.holds(&Facts { plugged: true, ..Default::default() }));
        f.networks = vec!["casa".into()];
        f.usb = vec!["kingston datatraveler".into()];
        f.idle = 9 * 60;
        assert!(When::Network("casa".into()).holds(&f) && !When::Network("cas".into()).holds(&f));
        assert!(When::Usb(Some("kingston".into())).holds(&f) && !When::Usb(None).holds(&f));
        assert!(!When::Idle(10).holds(&f) && !When::Back(5).holds(&f));
        f.away = Some(10 * 60);
        assert!(When::Back(10).holds(&f) && !When::Back(11).holds(&f));
    }

    #[test]
    fn words_become_rules() {
        assert_eq!(when_from_words("steam.exe"), "app:steam");
        assert_eq!(when_from_words("bateria<30"), "bateria<30");
        assert_eq!(when_from_words("hora:22:00-07:00"), "hora:22:00-07:00");
        assert_eq!(do_from_words("www.kyse.app"), "open:https://www.kyse.app");
        assert_eq!(do_from_words("spotify:"), "open:spotify:");
        assert_eq!(do_from_words(r"C:\Juegos\x.exe"), r"open:C:\Juegos\x.exe");
        assert_eq!(do_from_words("Bebe agua: ya toca"), "notice:Bebe agua: ya toca");
        assert_eq!(do_from_words("volumen:30"), "volumen:30");
    }

    #[test]
    fn describes_rules() {
        let (w, d) = parse_rule("auriculares", &["abrir:spotify:".into(), "concentracion".into()]).unwrap();
        assert_eq!(describe_rule(&w, &d), "Con auriculares puestos: abrir spotify, modo concentración");
    }
}
