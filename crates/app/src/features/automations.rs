//! Automations and profiles: every two seconds it looks at what each rule asks
//! for (headphones, battery, network, USB, open apps, time…) and at the chosen
//! profile, and does its part. What lasts while the condition holds (mute,
//! minimal effects, focus, no Dock…) is undone when it ends, when automations
//! are turned off or when Kyse is paused.

use std::time::{Duration, Instant};

use kyse_ui::MonitorSet;
use kyse_core::automations::{describe_rule, parse_rule, Do, Facts, When};
use kyse_core::config::Rule;
use kyse_core::{AutomationsConfig, ProfilesConfig};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS, SPI_GETCLIENTAREAANIMATION, SPI_SETCLIENTAREAANIMATION};

use super::maint::reg::{self, Root, Value};
use super::maint::tweaks::{animation_get, animation_set, spi_get, spi_set};

const EVERY: Duration = Duration::from_secs(2);
const PERSONALIZE: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";

/// What the app has to do (this module does the rest).
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Wants {
    pub focus: bool,
    pub hide_dock: bool,
    pub hide_island: bool,
    pub normal_bar: bool,
    pub keep_awake: bool,
    /// Light or dark mode for as long as it lasts (the automatic one waits).
    pub theme: Option<bool>,
    /// The profile in use now, by hand or by a rule.
    pub profile: Option<String>,
    // Once, at the start:
    pub notices: Vec<String>,
    pub functions: Vec<String>,
    pub windows: Vec<String>,
    /// What is changed on a monitor: the one with that name or the main one.
    pub monitors: Vec<(Option<String>, kyse_ui::MonitorSet)>,
}

impl Wants {
    /// Only what lasts, without the one-time things.
    pub fn lasting(&self) -> Self {
        Self { notices: Vec::new(), functions: Vec::new(), windows: Vec::new(), monitors: Vec::new(), ..self.clone() }
    }
}

#[derive(Default)]
pub struct Automations {
    /// Rules `active` was worked out with.
    rules: Option<AutomationsConfig>,
    active: Vec<bool>,
    last: Option<Instant>,
    /// How things were before minimal effects: window animations, control
    /// animations and transparency.
    effects_saved: Option<Effects>,
    /// The output that was muted and whether it already was before.
    mute_saved: Option<(String, bool)>,
    /// Whether the mode was light before changing it.
    theme_saved: Option<bool>,
    /// Profile in use the last time it looked (`None`: hasn't looked yet).
    profile: Option<Option<String>>,
    /// What a rule asks for, but the person chose something else by hand: it is
    /// ignored until the rule stops asking.
    overruled: Option<String>,
    input: Input,
    usb: super::usb::Usb,
    wants: Wants,
}

/// Window animations, control animations and transparency.
type Effects = (Option<bool>, Option<bool>, Option<u32>);

/// How the PC was before the things that last. It also goes to a file: if
/// Windows shuts down or Kyse closes suddenly, it is still undone (at shutdown
/// or when Kyse opens again) instead of leaving the PC without sound or
/// animations.
#[derive(Debug, Default, Clone, PartialEq)]
struct Before {
    effects: Option<Effects>,
    mute: Option<(String, bool)>,
    /// Whether it was light, and what was set.
    theme: Option<(bool, bool)>,
}

impl Before {
    fn file() -> std::path::PathBuf {
        kyse_core::paths::data_dir().join("antes.txt")
    }

    fn to_text(&self) -> String {
        let bit = |b: Option<bool>| b.map_or("-".to_string(), |b| u8::from(b).to_string());
        let mut text = String::new();
        if let Some((windows, controls, transparency)) = self.effects {
            let transparency = transparency.map_or("-".to_string(), |t| t.to_string());
            text.push_str(&format!("effects\t{}\t{}\t{transparency}\n", bit(windows), bit(controls)));
        }
        if let Some((id, was)) = &self.mute {
            text.push_str(&format!("mute\t{id}\t{}\n", u8::from(*was)));
        }
        if let Some((was, set)) = self.theme {
            text.push_str(&format!("theme\t{}\t{}\n", u8::from(was), u8::from(set)));
        }
        text
    }

    fn parse(text: &str) -> Self {
        let bit = |s: &str| match s {
            "0" => Some(false),
            "1" => Some(true),
            _ => None,
        };
        let mut before = Self::default();
        for line in text.lines() {
            match line.split('\t').collect::<Vec<_>>()[..] {
                ["effects", windows, controls, transparency] => before.effects = Some((bit(windows), bit(controls), transparency.parse().ok())),
                ["mute", id, was] => before.mute = bit(was).map(|was| (id.to_string(), was)),
                ["theme", was, set] => before.theme = bit(was).zip(bit(set)),
                _ => {}
            }
        }
        before
    }

    fn write(&self) {
        let file = Self::file();
        if *self == Self::default() {
            let _ = std::fs::remove_file(file);
        } else if let Err(err) = kyse_core::paths::write_atomic(&file, self.to_text()) {
            tracing::warn!("no pude apuntar cómo estaba el PC: {err}");
        }
    }
}

/// Undoes what was left from another time, or the current things if Windows
/// shuts down.
pub fn undo_leftovers() {
    let Ok(text) = std::fs::read_to_string(Before::file()) else { return };
    let mut before = Before::parse(&text);
    tracing::info!("dejo el PC como estaba antes de las automatizaciones");
    if let Some(effects) = before.effects.take() {
        restore_effects(effects);
    }
    // If that output isn't there now (headphones not connected), next time.
    if before.mute.as_ref().is_some_and(|(id, was)| super::audio_devices::set_mute_of(id, *was)) {
        before.mute = None;
    }
    if let Some((was, set)) = before.theme.take() {
        restore_theme(was, Some(set));
    }
    before.write();
}

fn restore_effects((windows_anim, controls, transparency): Effects) {
    if let Some(on) = windows_anim {
        animation_set(on);
    }
    if let Some(on) = controls {
        spi_set(SPI_SETCLIENTAREAANIMATION.0, on);
    }
    let value = transparency.map(Value::Dword);
    reg::restore(Root::User, PERSONALIZE, "EnableTransparency", value.as_ref());
    broadcast_colors();
}

/// If someone changed it meanwhile, that is respected.
fn restore_theme(was: bool, set: Option<bool>) {
    use super::auto_theme::{apply, current_light};
    if current_light() == set && current_light() != Some(was) {
        apply(was);
    }
}

/// When the PC was last touched.
#[derive(Default)]
struct Input {
    last: Option<u32>,
}

impl Input {
    /// Seconds without touching it and, if someone just came back, how long they
    /// were away.
    fn read(&mut self) -> (u32, Option<u32>) {
        use windows::Win32::System::SystemInformation::GetTickCount;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        if !unsafe { GetLastInputInfo(&mut info) }.as_bool() {
            return (0, None);
        }
        let idle = unsafe { GetTickCount() }.wrapping_sub(info.dwTime) / 1000;
        let before = self.last.replace(info.dwTime);
        (idle, before.map(|b| info.dwTime.wrapping_sub(b) / 1000))
    }
}

impl Automations {
    /// Every second (it looks every two). `None` if there is nothing new.
    /// `rules_on` and `profiles_on` say whether those features are installed and
    /// on.
    pub fn tick(&mut self, cfg: &AutomationsConfig, rules_on: bool, profiles: &ProfilesConfig, profiles_on: bool) -> Option<Wants> {
        let rules_on = rules_on && cfg.enabled;
        if !rules_on && (!profiles_on || profiles.active.is_empty() && self.wants == Wants::default()) {
            if profiles.active.is_empty() {
                self.profile = Some(None);
            }
            return self.stop();
        }
        if self.last.is_some_and(|t| t.elapsed() < EVERY) {
            return None;
        }
        self.last = Some(Instant::now());
        if self.rules.as_ref() != Some(cfg) {
            let old = self.rules.replace(cfg.clone()).unwrap_or_default();
            self.active = carry_over(&old.rules, &self.active, &cfg.rules);
        }
        let parsed: Vec<Option<(When, Vec<Do>)>> =
            cfg.rules.iter().map(|r| if r.enabled && rules_on { parse_rule(&r.when, &r.actions) } else { None }).collect();
        let facts = self.facts(&parsed);
        // What has to be done now, and whether it just began.
        let mut todo: Vec<(&Do, bool)> = Vec::new();
        let mut asked: Option<&str> = None;
        for (i, rule) in parsed.iter().enumerate() {
            let Some((when, actions)) = rule else {
                self.active[i] = false;
                continue;
            };
            let holds = when.holds(&facts);
            let started = holds && !self.active[i];
            if started {
                tracing::info!("automatización: {}", describe_rule(when, actions));
            }
            self.active[i] = holds;
            for action in actions.iter().filter(|a| holds && !(when.instant() && a.lasting())) {
                match action {
                    Do::Profile(name) => asked = asked.or(Some(name)),
                    _ => todo.push((action, started)),
                }
            }
        }
        // The profile: what a rule asks for wins over the chosen one, unless another
        // was chosen meanwhile.
        if self.overruled.as_deref() != asked {
            self.overruled = None;
        }
        let by_rule = asked.filter(|_| self.overruled.is_none()).and_then(|name| profiles.find(name));
        let current = by_rule.or_else(|| profiles.find(&profiles.active)).filter(|_| profiles_on);
        let name = current.map(|p| p.name.clone());
        // When starting with a profile already in use, the one-time things aren't
        // repeated.
        let changed = self.profile.as_ref().is_some_and(|last| *last != name);
        self.profile = Some(name.clone());
        let own: Vec<Do> = current.map(|p| p.actions.iter().filter_map(|a| Do::parse(a)).collect()).unwrap_or_default();
        todo.extend(own.iter().map(|a| (a, changed)));

        let mut wants = Wants { profile: name, ..Wants::default() };
        let (mut effects, mut mute) = (false, false);
        for (action, started) in todo {
            match action {
                Do::Focus => wants.focus = true,
                Do::HideDock => wants.hide_dock = true,
                Do::HideIsland => wants.hide_island = true,
                Do::NormalBar => wants.normal_bar = true,
                Do::KeepAwake => wants.keep_awake = true,
                Do::Theme(light) => wants.theme = Some(*light),
                Do::MinimalEffects => effects = true,
                Do::Mute => mute = true,
                Do::Open(what) if started => open(what),
                Do::Notice(text) if started => wants.notices.push(text.clone()),
                Do::Function(id) if started => wants.functions.push(id.clone()),
                Do::Windows(name) if started => wants.windows.push(name.clone()),
                Do::Volume(v) if started => super::audio_devices::set_output_volume(*v),
                Do::Brightness(v) if started => wants.monitors.push((None, MonitorSet::Brightness(*v))),
                Do::Contrast(v) if started => wants.monitors.push((None, MonitorSet::Contrast(*v))),
                Do::Input(code, monitor) if started => wants.monitors.push((monitor.clone(), MonitorSet::Input(*code))),
                _ => {}
            }
        }
        self.set_effects(effects);
        self.set_mute(mute);
        self.set_theme(wants.theme);
        self.publish(wants)
    }

    /// A profile (or none) was chosen by hand: it counts more than a rule's.
    pub fn chosen(&mut self) {
        self.overruled = self.rules.as_ref().and_then(|cfg| {
            let on = cfg.rules.iter().zip(&self.active).filter(|(_, on)| **on);
            on.filter_map(|(r, _)| parse_rule(&r.when, &r.actions)).flat_map(|(_, a)| a).find_map(|a| match a {
                Do::Profile(name) => Some(name),
                _ => None,
            })
        });
        self.last = None;
    }

    /// Undoes what lasts (when turning off, pausing or quitting).
    pub fn stop(&mut self) -> Option<Wants> {
        self.set_effects(false);
        self.set_mute(false);
        self.set_theme(None);
        self.rules = None;
        self.active.clear();
        self.last = None;
        self.input = Input::default();
        self.publish(Wants::default())
    }

    fn publish(&mut self, wants: Wants) -> Option<Wants> {
        let lasting = wants.lasting();
        let changed = lasting != self.wants || wants != lasting;
        self.wants = lasting;
        changed.then_some(wants)
    }

    fn set_theme(&mut self, light: Option<bool>) {
        use super::auto_theme::{apply, current_light};
        match (light, self.theme_saved) {
            (Some(light), None) => {
                self.theme_saved = current_light();
                self.remember(Some(light));
                if self.theme_saved != Some(light) {
                    apply(light);
                }
            }
            // Two in a row (another profile): the state before the first one is kept.
            (Some(light), Some(_)) if self.wants.theme != Some(light) => {
                self.remember(Some(light));
                apply(light);
            }
            (None, Some(was)) => {
                self.theme_saved = None;
                restore_theme(was, self.wants.theme);
                self.remember(None);
            }
            _ => {}
        }
    }

    fn set_effects(&mut self, on: bool) {
        match (on, self.effects_saved.is_some()) {
            (true, false) => {
                // First write it down, then change it.
                let saved = (animation_get(), spi_get(SPI_GETCLIENTAREAANIMATION.0), reg::get_dword(Root::User, PERSONALIZE, "EnableTransparency"));
                self.effects_saved = Some(saved);
                self.remember(self.wants.theme);
                animation_set(false);
                spi_set(SPI_SETCLIENTAREAANIMATION.0, false);
                reg::set(Root::User, PERSONALIZE, "EnableTransparency", &Value::Dword(0));
                broadcast_colors();
            }
            (false, true) => {
                if let Some(effects) = self.effects_saved.take() {
                    restore_effects(effects);
                }
                self.remember(self.wants.theme);
            }
            _ => {}
        }
    }

    fn set_mute(&mut self, on: bool) {
        match (on, self.mute_saved.is_some()) {
            (true, false) => {
                self.mute_saved = super::audio_devices::mute_output();
                self.remember(self.wants.theme);
            }
            (false, true) => {
                if let Some((id, was)) = self.mute_saved.take() {
                    super::audio_devices::set_mute_of(&id, was);
                }
                self.remember(self.wants.theme);
            }
            _ => {}
        }
    }

    /// Writes to disk how everything was; `set` is the mode that is in use.
    fn remember(&self, set: Option<bool>) {
        Before { effects: self.effects_saved, mute: self.mute_saved.clone(), theme: self.theme_saved.zip(set) }.write();
    }
}

impl Drop for Automations {
    fn drop(&mut self) {
        self.set_effects(false);
        self.set_mute(false);
        self.set_theme(None);
    }
}

/// Rules that weren't touched stay as they were: changing one doesn't trigger
/// the others again.
fn carry_over(old: &[Rule], active: &[bool], new: &[Rule]) -> Vec<bool> {
    let mut left: Vec<(&Rule, bool)> = old.iter().zip(active.iter().copied()).collect();
    new.iter().map(|rule| left.iter().position(|(o, _)| *o == rule).is_some_and(|i| left.remove(i).1)).collect()
}

impl Automations {
/// Only what some rule needs is looked at.
fn facts(&mut self, rules: &[Option<(When, Vec<Do>)>]) -> Facts {
    let needs = |f: &dyn Fn(&When) -> bool| rules.iter().flatten().any(|(w, _)| f(w));
    let mut facts = Facts::default();
    if needs(&|w| matches!(w, When::Headphones | When::Output(_))) {
        if let Some((name, headphones)) = super::audio_devices::default_output() {
            facts.output = name;
            facts.headphones = headphones;
        }
    }
    if needs(&|w| matches!(w, When::BatteryBelow(_) | When::Plugged | When::Unplugged)) {
        let mut status = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut status) }.is_ok() {
            // 128 = no battery; 255 = unknown.
            facts.battery = (status.BatteryFlag & 128 == 0 && status.BatteryLifePercent <= 100).then_some(status.BatteryLifePercent);
            facts.plugged = status.ACLineStatus == 1;
        }
    }
    if needs(&|w| matches!(w, When::Fullscreen)) {
        facts.fullscreen = unsafe { SHQueryUserNotificationState() }
            .map(|s| matches!(s, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE))
            .unwrap_or(false);
    }
    if needs(&|w| matches!(w, When::App(_))) {
        facts.running = running();
    }
    if needs(&|w| matches!(w, When::Time(..))) {
        let t = unsafe { GetLocalTime() };
        facts.minutes = u32::from(t.wHour) * 60 + u32::from(t.wMinute);
    }
    if needs(&|w| matches!(w, When::Screens(_))) {
        facts.screens = unsafe { GetSystemMetrics(SM_CMONITORS) }.max(0) as usize;
    }
    if needs(&|w| matches!(w, When::Network(_))) {
        facts.networks = networks().into_iter().map(|n| n.to_lowercase()).collect();
    }
    if needs(&|w| matches!(w, When::Usb(_))) {
        (facts.usb, facts.usb_disk) = self.usb.now();
    }
    if needs(&|w| matches!(w, When::Idle(_) | When::Back(_))) {
        (facts.idle, facts.away) = self.input.read();
    }
    facts
}
}

/// The connected networks, by the name Windows gives them (the Wi-Fi's).
fn networks() -> Vec<String> {
    use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation};
    let Ok(profiles) = NetworkInformation::GetConnectionProfiles() else { return Vec::new() };
    let mut names: Vec<String> = profiles
        .into_iter()
        .filter(|p| p.GetNetworkConnectivityLevel().is_ok_and(|l| l != NetworkConnectivityLevel::None))
        .filter_map(|p| p.ProfileName().ok().map(|n| n.to_string()))
        .filter(|n| !n.is_empty())
        .collect();
    names.dedup();
    names
}

/// A choice when creating a rule in Kyse.
#[derive(Debug, Clone)]
pub struct RuleChoice {
    pub icon: char,
    pub title: String,
    pub sub: String,
    /// What is written in the configuration.
    pub value: String,
}

impl RuleChoice {
    pub fn new(icon: char, title: impl Into<String>, sub: impl Into<String>, value: impl Into<String>) -> Self {
        Self { icon, title: title.into(), sub: sub.into(), value: value.into() }
    }
}

/// The apps with an open window: nice name and program path.
fn open_apps() -> Vec<(String, String, String)> {
    let mut out: Vec<(String, String, String)> = Vec::new();
    for (_, pid) in super::window_layout::app_windows() {
        let Some(path) = super::window_layout::exe_path(pid) else { continue };
        let Some(stem) = std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        if !out.iter().any(|(_, s, _)| s.eq_ignore_ascii_case(&stem)) {
            out.push((super::quit_app::pretty_name(&stem), stem.to_lowercase(), path));
        }
    }
    out.sort_by_key(|(name, ..)| name.to_lowercase());
    out
}

/// When a rule can act. The battery ones, only on laptops.
pub fn when_choices() -> Vec<RuleChoice> {
    use kyse_ui::glyph;
    let mut list = vec![
        RuleChoice::new(glyph::HEADPHONES, t!("Con auriculares puestos"), t!("Con cable o Bluetooth, al ser la salida de audio"), "headphones"),
        RuleChoice::new(glyph::FULLSCREEN, t!("Con un juego o vídeo a pantalla completa"), t!("Mientras tape toda la pantalla"), "fullscreen"),
        RuleChoice::new(glyph::MOON, t!("Por la noche"), tf!("De {from} a {to}", from = "22:00", to = "07:00"), "time:22:00-07:00"),
        RuleChoice::new(glyph::WORK, t!("En horario de trabajo"), tf!("De {from} a {to}", from = "09:00", to = "18:00"), "time:09:00-18:00"),
        RuleChoice::new(glyph::MONITOR, t!("Con dos pantallas"), t!("Al conectar la segunda"), "screens:2"),
        RuleChoice::new(glyph::USB, t!("Con una memoria USB conectada"), t!("También un disco externo"), "usb"),
        RuleChoice::new(glyph::POINTER, t!("Al volver tras 10 minutos fuera"), t!("En cuanto tocas el ratón o el teclado"), "back:10"),
        RuleChoice::new(glyph::TIMER, t!("Tras 10 minutos sin tocar el PC"), t!("Hasta que vuelvas"), "idle:10"),
    ];
    let mut power = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut power) }.is_ok() && power.BatteryFlag & 128 == 0 {
        list.push(RuleChoice::new(glyph::BATTERY_LOW, t!("Con la batería por debajo del 20 %"), t!("Sin el cargador"), "battery<20"));
        list.push(RuleChoice::new(glyph::BATTERY_CHARGING, t!("Con el cargador enchufado"), "", "plugged"));
        list.push(RuleChoice::new(glyph::BATTERY_FULL, t!("Sin el cargador"), "", "unplugged"));
    }
    list.extend(networks().into_iter().map(|name| RuleChoice::new(glyph::WIFI, tf!("En la red «{name}»"), t!("Conectada ahora"), format!("network:{name}"))));
    list.extend(open_apps().into_iter().map(|(name, stem, _)| RuleChoice::new(glyph::SWITCH_APPS, tf!("Con {name} abierto"), t!("Está abierto ahora"), format!("app:{stem}"))));
    list.extend(super::usb::devices().into_iter().map(|name| RuleChoice::new(glyph::USB, tf!("Con «{name}» conectado"), t!("Conectado ahora"), format!("usb:{name}"))));
    list
}

/// What a rule or a profile can do. With `once`, only what is done one time
/// (the condition doesn't last).
pub fn do_choices(once: bool) -> Vec<RuleChoice> {
    use kyse_ui::glyph;
    let mut list = vec![
        RuleChoice::new(glyph::MOON, t!("Modo concentración"), t!("No molestar mientras dure"), "focus"),
        RuleChoice::new(glyph::MUTE, t!("Silenciar el sonido"), t!("Vuelve como estaba al acabar"), "mute"),
        RuleChoice::new(glyph::COFFEE, t!("Mantener despierto el PC"), t!("Mientras dure"), "keep_awake"),
        RuleChoice::new(glyph::SPEED, t!("Sin transparencias ni animaciones"), t!("Para que el PC vaya más suelto mientras dure"), "light_effects"),
        RuleChoice::new(glyph::ISLAND, t!("Esconder la isla"), t!("Mientras dure"), "no_island"),
        RuleChoice::new(glyph::DOCK, t!("Esconder el Dock"), t!("Mientras dure"), "no_dock"),
        RuleChoice::new(glyph::TASKBAR, t!("Barra de tareas normal"), t!("Sin transparencia mientras dure"), "normal_taskbar"),
        RuleChoice::new(glyph::THEME, t!("Modo oscuro"), t!("Vuelve como estaba al acabar"), "dark"),
        RuleChoice::new(glyph::SUN, t!("Modo claro"), t!("Vuelve como estaba al acabar"), "light"),
        RuleChoice::new(glyph::SPEAKERS, t!("Volumen al 30 %"), t!("Una vez, al empezar"), "volume:30"),
        RuleChoice::new(glyph::VOLUME, t!("Volumen al 60 %"), t!("Una vez, al empezar"), "volume:60"),
        RuleChoice::new(glyph::DIMMER, t!("Brillo del monitor al 30 %"), t!("Una vez, al empezar"), "brightness:30"),
        RuleChoice::new(glyph::BRIGHTNESS, t!("Brillo del monitor al 60 %"), t!("Una vez, al empezar"), "brightness:60"),
        RuleChoice::new(glyph::BRIGHTNESS, t!("Brillo del monitor al 100 %"), t!("Una vez, al empezar"), "brightness:100"),
    ];
    if kyse_core::modules::windows_10() {
        list.retain(|c| !matches!(c.value.as_str(), "focus" | "normal_taskbar"));
    }
    list.extend([0x11, 0x12, 0x0F, 0x1B].map(|code| {
        let name = kyse_core::automations::input_name(code);
        RuleChoice::new(glyph::MONITOR, tf!("Monitor a {name}"), t!("Una vez, al empezar"), format!("input:{name}"))
    }));
    list.retain(|c| !once || Do::parse(&c.value).is_some_and(|d| !d.lasting()));
    list.extend(open_apps().into_iter().map(|(name, _, path)| {
        // Store apps have the version in their path: they are opened by name.
        let target = if path.contains(r"\WindowsApps\") { std::path::Path::new(&path).file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or(path) } else { path };
        RuleChoice::new(glyph::OPEN, tf!("Abrir {name}"), target.clone(), format!("open:{target}"))
    }));
    list
}

/// Names of the running programs, in lower case and without ".exe".
fn running() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut entry = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snapshot, &mut entry).is_ok();
        while ok {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            let name = name.strip_suffix(".exe").unwrap_or(&name).to_string();
            if !out.contains(&name) {
                out.push(name);
            }
            ok = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    out
}

/// Opens a path, an app (by its registered name) or a link (`spotify:`).
fn open(what: &str) {
    crate::platform::open(&super::text_actions::expand_env(what), None);
}

fn broadcast_colors() {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
    unsafe {
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn touching_a_rule_leaves_the_others_as_they_were() {
        let rule = |when: &str| Rule { when: when.into(), enabled: true, ..Rule::default() };
        let old = [rule("a"), rule("b"), rule("c")];
        // "a" was deleted and "c" was changed: only "b" was still running and stays
        // that way.
        assert_eq!(carry_over(&old, &[true, true, true], &[rule("b"), rule("d")]), [true, false]);
        assert_eq!(carry_over(&[], &[], &[rule("a")]), [false]);
    }

    #[test]
    fn what_was_before_survives_a_restart() {
        let before = Before { effects: Some((Some(true), None, Some(1))), mute: Some(("{0.0.0}.{a-b}".into(), false)), theme: Some((true, false)) };
        assert_eq!(Before::parse(&before.to_text()), before);
        let absent = Before { effects: Some((None, Some(false), None)), ..Before::default() };
        assert_eq!(Before::parse(&absent.to_text()), absent);
        assert_eq!(Before::parse("effects\nmute\tx\ty\nbasura"), Before::default());
        assert!(Before::default().to_text().is_empty());
    }

    #[test]
    fn every_choice_is_a_valid_rule() {
        for c in when_choices() {
            assert!(When::parse(&c.value).is_some(), "{}", c.value);
        }
        for c in do_choices(false) {
            assert!(Do::parse(&c.value).is_some(), "{}", c.value);
        }
        assert!(do_choices(true).iter().all(|c| !Do::parse(&c.value).unwrap().lasting()));
    }

    /// Only with actions the app applies (nothing in this module changes Windows).
    fn profiles(active: &str) -> ProfilesConfig {
        let profile = |name: &str, action: &str| kyse_core::Profile { name: name.into(), actions: vec![action.into(), "notice:hola".into()], ..Default::default() };
        ProfilesConfig { active: active.into(), list: vec![profile("Uno", "focus"), profile("Dos", "no_dock")] }
    }

    #[test]
    fn profiles_hold_and_undo() {
        let (mut a, rules) = (Automations::default(), AutomationsConfig::default());
        let mut go = |p: &ProfilesConfig| {
            a.last = None;
            a.tick(&rules, false, p, true)
        };
        // It was already in use at startup: it lasts, but doesn't repeat the alert.
        let w = go(&profiles("Uno")).unwrap();
        assert!(w.focus && w.notices.is_empty() && w.profile.as_deref() == Some("Uno"));
        assert_eq!(go(&profiles("Uno")), None);
        let w = go(&profiles("Dos")).unwrap();
        assert!(!w.focus && w.hide_dock && w.notices == ["hola"]);
        assert_eq!(go(&profiles("")).unwrap(), Wants::default());
    }

    #[test]
    fn a_hand_picked_profile_beats_the_rule() {
        // A single condition that always holds: all day.
        let rule = Rule { enabled: true, when: "time:00:00-23:59".into(), actions: vec!["profile:Dos".into()] };
        let rules = AutomationsConfig { enabled: true, rules: vec![rule] };
        let mut a = Automations::default();
        let w = a.tick(&rules, true, &profiles("Uno"), true);
        if w.as_ref().and_then(|w| w.profile.as_deref()) == Some("Uno") {
            return; // exactly at 23:59
        }
        assert_eq!(w.unwrap().profile.as_deref(), Some("Dos"));
        a.chosen();
        assert_eq!(a.tick(&rules, true, &profiles("Uno"), true).unwrap().profile.as_deref(), Some("Uno"));
        a.last = None;
        assert_eq!(a.tick(&rules, true, &profiles("Uno"), true), None);
    }
}
