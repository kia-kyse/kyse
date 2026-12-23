//! Ajustes de Windows que se pueden deshacer de verdad.
//!
//! Antes de cambiar algo se apunta su valor de antes en un archivo de
//! originales; al apagar el ajuste se deja tal cual estaba (y si no se
//! apuntó, con el valor de fábrica de Windows). La lista sale de lo que
//! hacen Chris Titus WinUtil y similares, sin los trucos arriesgados o que
//! no sirven (limpiar la RAM, SysMain, archivo de paginación, HPET).

use std::path::{Path, PathBuf};

use super::reg::{self, Root, Value};

/// Un cambio pequeño dentro de un ajuste.
#[derive(Debug, Clone, Copy)]
pub enum Op {
    /// Un DWORD del registro; `default` es el de Windows (`None`: no existe).
    Reg { root: Root, key: &'static str, name: &'static str, on: u32, default: Option<u32> },
    /// Un efecto de SystemParametersInfo que se apaga (`get`/`set`).
    Spi { get: u32, set: u32 },
    /// La animación al minimizar y maximizar.
    Animation,
    PowerPlan,
    Hibernate,
}

impl Op {
    pub fn admin(&self) -> bool {
        matches!(self, Op::Reg { root: Root::Machine, .. } | Op::Hibernate)
    }
}

pub struct Tweak {
    pub key: &'static str,
    pub label: &'static str,
    pub sub: &'static str,
    pub ops: &'static [Op],
}

impl Tweak {
    pub fn admin(&self) -> bool {
        self.ops.iter().any(Op::admin)
    }
}

const ADV: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
const CDM: &str = r"Software\Microsoft\Windows\CurrentVersion\ContentDeliveryManager";

const fn user(key: &'static str, name: &'static str, on: u32) -> Op {
    Op::Reg { root: Root::User, key, name, on, default: None }
}

const fn machine(key: &'static str, name: &'static str, on: u32) -> Op {
    Op::Reg { root: Root::Machine, key, name, on, default: None }
}

/// Los que se ofrecen en este Windows. «Finalizar tarea» es de la barra de
/// Windows 11.
pub fn offered() -> Vec<&'static Tweak> {
    TWEAKS.iter().filter(|t| t.key != "end_task" || !kyse_core::modules::windows_10()).collect()
}

pub const TWEAKS: [Tweak; 8] = [
    Tweak {
        key: "end_task",
        label: n!("«Finalizar tarea» en la barra de tareas"),
        sub: n!("Clic derecho en una app de la barra para cerrarla aunque no responda"),
        ops: &[user(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced\TaskbarDeveloperSettings", "TaskbarEndTask", 1)],
    },
    Tweak {
        key: "background_apps",
        label: n!("Sin apps en segundo plano"),
        sub: n!("Las apps de la Tienda no siguen funcionando cuando las cierras"),
        ops: &[
            user(r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications", "GlobalUserDisabled", 1),
            user(r"Software\Microsoft\Windows\CurrentVersion\Search", "BackgroundAppGlobalToggle", 0),
        ],
    },
    Tweak {
        key: "visual_effects",
        label: n!("Efectos visuales al mínimo"),
        sub: n!("Sin sombras, fundidos ni animaciones de menús y ventanas. Las de Kyse siguen"),
        ops: &[
            Op::Spi { get: 0x1002, set: 0x1003 }, // animación de menús
            Op::Spi { get: 0x1004, set: 0x1005 }, // listas desplegables
            Op::Spi { get: 0x1006, set: 0x1007 }, // desplazamiento suave de listas
            Op::Spi { get: 0x1012, set: 0x1013 }, // fundido de menús
            Op::Spi { get: 0x1014, set: 0x1015 }, // fundido de la selección
            Op::Spi { get: 0x1016, set: 0x1017 }, // animación de información sobre herramientas
            Op::Spi { get: 0x1018, set: 0x1019 }, // fundido de información sobre herramientas
            Op::Spi { get: 0x101A, set: 0x101B }, // sombra del cursor
            Op::Spi { get: 0x1024, set: 0x1025 }, // sombra de las ventanas
            Op::Animation,
            user(ADV, "TaskbarAnimations", 0),
            user(ADV, "ListviewAlphaSelect", 0),
            user(ADV, "ListviewShadow", 0),
            user(r"Software\Microsoft\Windows\DWM", "EnableAeroPeek", 0),
            user(r"Software\Microsoft\Windows\CurrentVersion\Explorer\VisualEffects", "VisualFXSetting", 3),
        ],
    },
    Tweak {
        key: "power_plan",
        label: n!("Plan de alto rendimiento"),
        sub: n!("El procesador baja menos de velocidad. En un portátil gasta más batería"),
        ops: &[Op::PowerPlan],
    },
    Tweak {
        key: "ads",
        label: n!("Sin anuncios ni sugerencias"),
        sub: n!("Quita apps sugeridas, consejos de Inicio y el identificador de publicidad"),
        ops: &[
            user(r"Software\Microsoft\Windows\CurrentVersion\AdvertisingInfo", "Enabled", 0),
            user(r"Software\Microsoft\Windows\CurrentVersion\Privacy", "TailoredExperiencesWithDiagnosticDataEnabled", 0),
            user(CDM, "SilentInstalledAppsEnabled", 0),
            user(CDM, "SystemPaneSuggestionsEnabled", 0),
            user(CDM, "SoftLandingEnabled", 0),
            user(CDM, "SubscribedContent-338388Enabled", 0),
            user(CDM, "SubscribedContent-338389Enabled", 0),
            user(CDM, "SubscribedContent-353694Enabled", 0),
            user(CDM, "SubscribedContent-353696Enabled", 0),
            user(ADV, "Start_IrisRecommendations", 0),
        ],
    },
    Tweak {
        key: "telemetry",
        label: n!("Menos telemetría"),
        sub: n!("Windows manda a Microsoft lo mínimo y no guarda tu historial de actividad"),
        ops: &[
            user(r"Software\Microsoft\Siuf\Rules", "NumberOfSIUFInPeriod", 0),
            machine(r"SOFTWARE\Policies\Microsoft\Windows\DataCollection", "AllowTelemetry", 0),
            machine(r"SOFTWARE\Policies\Microsoft\Windows\System", "EnableActivityFeed", 0),
            machine(r"SOFTWARE\Policies\Microsoft\Windows\System", "PublishUserActivities", 0),
            machine(r"SOFTWARE\Policies\Microsoft\Windows\System", "UploadUserActivities", 0),
            machine(r"SOFTWARE\Policies\Microsoft\Windows\CloudContent", "DisableWindowsConsumerFeatures", 1),
            // El servicio de telemetría, desactivado (de fábrica arranca solo).
            Op::Reg { root: Root::Machine, key: r"SYSTEM\CurrentControlSet\Services\DiagTrack", name: "Start", on: 4, default: Some(2) },
        ],
    },
    Tweak {
        key: "delivery_optimization",
        label: n!("Sin compartir actualizaciones"),
        sub: n!("Windows Update no sube trozos de actualizaciones a otros PC por internet"),
        ops: &[machine(r"SOFTWARE\Policies\Microsoft\Windows\DeliveryOptimization", "DODownloadMode", 0)],
    },
    Tweak {
        key: "hibernate",
        label: n!("Quitar la hibernación"),
        sub: n!("Libera hiberfil.sys (varios GB del disco). Se pierde el inicio rápido"),
        ops: &[Op::Hibernate],
    },
];

pub fn find(key: &str) -> Option<&'static Tweak> {
    TWEAKS.iter().find(|t| t.key == key)
}

/// Los valores de antes de cada ajuste.
pub struct Store {
    path: PathBuf,
    /// (ajuste, tipo, qué, valor)
    entries: Vec<[String; 4]>,
}

impl Store {
    pub fn load(path: &Path) -> Self {
        let entries = std::fs::read_to_string(path)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let p: Vec<&str> = l.splitn(4, '\t').collect();
                (p.len() == 4).then(|| [p[0].to_string(), p[1].to_string(), p[2].to_string(), p[3].to_string()])
            })
            .collect();
        Self { path: path.to_path_buf(), entries }
    }

    pub fn save(&self) {
        let text: String = self.entries.iter().map(|e| format!("{}\n", e.join("\t"))).collect();
        if let Err(err) = kyse_core::paths::write_atomic(&self.path, text) {
            tracing::warn!("no pude guardar los valores originales: {err}");
        }
    }

    /// Apunta el valor de antes, solo la primera vez.
    fn record(&mut self, tweak: &str, kind: &str, target: &str, value: String) {
        if !self.entries.iter().any(|e| e[0] == tweak && e[1] == kind && e[2] == target) {
            self.entries.push([tweak.into(), kind.into(), target.into(), value]);
        }
    }

    fn get(&self, tweak: &str, kind: &str, target: &str) -> Option<&str> {
        self.entries.iter().find(|e| e[0] == tweak && e[1] == kind && e[2] == target).map(|e| e[3].as_str())
    }

    fn forget(&mut self, tweak: &str, kind: &str, target: &str) {
        self.entries.retain(|e| !(e[0] == tweak && e[1] == kind && e[2] == target));
    }

    /// ¿Hay algún ajuste puesto, sin deshacer?
    pub fn pending(&self) -> bool {
        self.entries.iter().any(|e| e[0] != "_")
    }

    pub fn flag(&self, name: &str) -> bool {
        self.get("_", "flag", name).is_some()
    }

    pub fn set_flag(&mut self, name: &str) {
        self.record("_", "flag", name, "1".into());
    }
}

fn reg_target(root: Root, key: &str, name: &str) -> String {
    format!("{}|{key}|{name}", root.key())
}

/// ¿Está puesto este cambio?
fn op_on(op: &Op, store: &Store) -> bool {
    match *op {
        Op::Reg { root, key, name, on, .. } => reg::get_dword(root, key, name) == Some(on),
        Op::Spi { get, .. } => spi_get(get) == Some(false),
        Op::Animation => animation_get() == Some(false),
        Op::PowerPlan => {
            let active = active_scheme();
            active.is_some() && (active.as_deref() == Some(HIGH_PERFORMANCE) || active.as_deref() == store.get("power_plan", "plan_new", "-"))
        }
        Op::Hibernate => reg::get_dword(Root::Machine, r"SYSTEM\CurrentControlSet\Control\Power", "HibernateEnabled") == Some(0),
    }
}

/// Un ajuste está encendido si están puestos todos sus cambios.
pub fn is_on(tweak: &Tweak, store: &Store) -> bool {
    tweak.ops.iter().all(|op| op_on(op, store))
}

/// Pone (o quita) los cambios de un ajuste: los de administrador si `admin`,
/// si no los demás. Devuelve si fue todo bien.
pub fn run(tweak: &Tweak, enable: bool, admin: bool, store: &mut Store) -> bool {
    let mut ok = true;
    for op in tweak.ops.iter().filter(|op| op.admin() == admin) {
        ok &= if enable { apply(tweak.key, op, store) } else { undo(tweak.key, op, store) };
    }
    if tweak.ops.iter().any(|op| matches!(op, Op::Reg { root: Root::User, key, .. } if key.contains("Explorer"))) && !admin {
        broadcast_settings();
    }
    ok
}

fn apply(tk: &str, op: &Op, store: &mut Store) -> bool {
    match *op {
        Op::Reg { root, key, name, on, .. } => {
            let before = reg::get(root, key, name);
            store.record(tk, "reg", &reg_target(root, key, name), before.map_or("none".into(), |v| v.encode()));
            reg::set(root, key, name, &Value::Dword(on))
        }
        Op::Spi { get, set } => {
            let Some(before) = spi_get(get) else { return false };
            store.record(tk, "spi", &set.to_string(), u8::from(before).to_string());
            spi_set(set, false)
        }
        Op::Animation => {
            let Some(before) = animation_get() else { return false };
            store.record(tk, "anim", "-", u8::from(before).to_string());
            animation_set(false)
        }
        Op::PowerPlan => {
            let Some(before) = active_scheme() else { return false };
            if before != HIGH_PERFORMANCE && store.get(tk, "plan_new", "-") != Some(before.as_str()) {
                store.record(tk, "plan", "-", before);
            }
            if powercfg(&["/setactive", HIGH_PERFORMANCE]).is_some() {
                return true;
            }
            // Sin el plan de fábrica (portátiles nuevos): una copia suya.
            let copy = match store.get(tk, "plan_new", "-") {
                Some(g) => g.to_string(),
                None => match powercfg(&["-duplicatescheme", HIGH_PERFORMANCE]).as_deref().and_then(find_guid) {
                    Some(g) => {
                        store.record(tk, "plan_new", "-", g.clone());
                        g
                    }
                    None => return false,
                },
            };
            powercfg(&["/setactive", &copy]).is_some()
        }
        Op::Hibernate => {
            store.record(tk, "hibernate", "-", "1".into());
            powercfg(&["/hibernate", "off"]).is_some()
        }
    }
}

fn undo(tk: &str, op: &Op, store: &mut Store) -> bool {
    match *op {
        Op::Reg { root, key, name, default, .. } => {
            let target = reg_target(root, key, name);
            let before = match store.get(tk, "reg", &target) {
                Some("none") => None,
                Some(v) => Value::decode(v),
                None => default.map(Value::Dword),
            };
            let ok = reg::restore(root, key, name, before.as_ref());
            store.forget(tk, "reg", &target);
            ok
        }
        Op::Spi { set, .. } => {
            let before = store.get(tk, "spi", &set.to_string()).is_none_or(|v| v == "1");
            store.forget(tk, "spi", &set.to_string());
            spi_set(set, before)
        }
        Op::Animation => {
            let before = store.get(tk, "anim", "-").is_none_or(|v| v == "1");
            store.forget(tk, "anim", "-");
            animation_set(before)
        }
        Op::PowerPlan => {
            let before = store.get(tk, "plan", "-").unwrap_or(BALANCED).to_string();
            let ok = powercfg(&["/setactive", &before]).is_some();
            if let Some(copy) = store.get(tk, "plan_new", "-").map(str::to_string) {
                if ok {
                    let _ = powercfg(&["/delete", &copy]);
                    store.forget(tk, "plan_new", "-");
                }
            }
            store.forget(tk, "plan", "-");
            ok
        }
        Op::Hibernate => {
            store.forget(tk, "hibernate", "-");
            powercfg(&["/hibernate", "on"]).is_some()
        }
    }
}

const HIGH_PERFORMANCE: &str = "8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";
const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";

/// Ejecuta powercfg sin ventana; su salida si acabó bien.
fn powercfg(args: &[&str]) -> Option<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = std::process::Command::new("powercfg.exe").args(args).creation_flags(CREATE_NO_WINDOW).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

fn active_scheme() -> Option<String> {
    find_guid(&powercfg(&["/getactivescheme"])?)
}

/// El primer GUID de un texto (powercfg escribe en el idioma del sistema).
fn find_guid(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let groups = [8, 4, 4, 4, 12];
    'start: for start in 0..bytes.len() {
        let mut i = start;
        for (g, len) in groups.iter().enumerate() {
            for _ in 0..*len {
                if !bytes.get(i).is_some_and(u8::is_ascii_hexdigit) {
                    continue 'start;
                }
                i += 1;
            }
            if g < 4 {
                if bytes.get(i) != Some(&b'-') {
                    continue 'start;
                }
                i += 1;
            }
        }
        return Some(text[start..i].to_ascii_lowercase());
    }
    None
}

pub(crate) fn spi_get(action: u32) -> Option<bool> {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SYSTEM_PARAMETERS_INFO_ACTION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut value = BOOL(0);
    unsafe {
        SystemParametersInfoW(
            SYSTEM_PARAMETERS_INFO_ACTION(action),
            0,
            Some(&mut value as *mut BOOL as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
        .ok()?;
    }
    Some(value.as_bool())
}

pub(crate) fn spi_set(action: u32, on: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SYSTEM_PARAMETERS_INFO_ACTION};
    unsafe {
        SystemParametersInfoW(
            SYSTEM_PARAMETERS_INFO_ACTION(action),
            0,
            Some(usize::from(on) as *mut _),
            SPIF_UPDATEINIFILE | SPIF_SENDCHANGE,
        )
        .is_ok()
    }
}

pub(crate) fn animation_get() -> Option<bool> {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, ANIMATIONINFO, SPI_GETANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS};
    let mut info = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: 0 };
    unsafe {
        SystemParametersInfoW(SPI_GETANIMATION, info.cbSize, Some(&mut info as *mut _ as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
    }
    Some(info.iMinAnimate != 0)
}

pub(crate) fn animation_set(on: bool) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{SystemParametersInfoW, ANIMATIONINFO, SPIF_SENDCHANGE, SPIF_UPDATEINIFILE, SPI_SETANIMATION};
    let mut info = ANIMATIONINFO { cbSize: std::mem::size_of::<ANIMATIONINFO>() as u32, iMinAnimate: i32::from(on) };
    unsafe { SystemParametersInfoW(SPI_SETANIMATION, info.cbSize, Some(&mut info as *mut _ as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE).is_ok() }
}

/// Avisa al Explorador de que cambiaron ajustes suyos.
fn broadcast_settings() {
    use windows::core::w;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST,
            WM_SETTINGCHANGE,
            WPARAM(0),
            LPARAM(w!("TraySettings").as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            200,
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guids_are_found_in_any_language() {
        let es = "GUID del plan de energía: 381b4222-f694-41f0-9685-ff5bb260df2e  (Equilibrado)";
        assert_eq!(find_guid(es).as_deref(), Some(BALANCED));
        assert_eq!(find_guid("Power Scheme GUID: 8C5E7FDA-E8BF-4A96-9A85-A6E23A8C635C").as_deref(), Some(HIGH_PERFORMANCE));
        assert_eq!(find_guid("sin guid 1234-5678"), None);
    }

    #[test]
    fn every_tweak_has_a_unique_key_and_admin_is_where_expected() {
        for (i, t) in TWEAKS.iter().enumerate() {
            assert!(TWEAKS[i + 1..].iter().all(|o| o.key != t.key));
            assert_eq!(find(t.key).map(|f| f.key), Some(t.key));
        }
        assert!(!find("visual_effects").unwrap().admin());
        assert!(!find("ads").unwrap().admin());
        assert!(find("telemetry").unwrap().admin());
        assert!(find("hibernate").unwrap().admin());
    }

    #[test]
    fn store_keeps_the_first_value_and_survives_a_reload() {
        let path = std::env::temp_dir().join(format!("kyse-originales-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut s = Store::load(&path);
        s.record("t", "reg", "HKCU|k|n", "dword:1".into());
        s.record("t", "reg", "HKCU|k|n", "dword:0".into());
        s.set_flag("restore_point");
        s.save();
        let s = Store::load(&path);
        assert_eq!(s.get("t", "reg", "HKCU|k|n"), Some("dword:1"));
        assert!(s.flag("restore_point"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn a_user_tweak_goes_on_and_comes_back_exactly() {
        // Un valor de prueba en HKCU, no uno de Windows.
        const KEY: &str = r"Software\Kyse\PruebaAjustes";
        static OPS: [Op; 1] = [Op::Reg { root: Root::User, key: KEY, name: "v", on: 1, default: None }];
        let tweak = Tweak { key: "prueba", label: "", sub: "", ops: &OPS };
        let path = std::env::temp_dir().join(format!("kyse-ajuste-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let mut store = Store::load(&path);
        reg::set(Root::User, KEY, "v", &Value::Dword(7));
        assert!(!is_on(&tweak, &store));
        assert!(run(&tweak, true, false, &mut store));
        assert!(is_on(&tweak, &store));
        assert!(run(&tweak, false, false, &mut store));
        assert_eq!(reg::get_dword(Root::User, KEY, "v"), Some(7), "vuelve el valor de antes, no el de fábrica");
        unsafe {
            let _ = windows::Win32::System::Registry::RegDeleteTreeW(
                windows::Win32::System::Registry::HKEY_CURRENT_USER,
                &windows::core::HSTRING::from(KEY),
            );
        }
        let _ = std::fs::remove_file(&path);
    }
}
