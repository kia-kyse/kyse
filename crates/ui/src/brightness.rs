//! Brillo, contraste y entrada de los monitores externos por DDC/CI
//! (`dxva2`). Las llamadas tardan decenas de milisegundos, así que viven en
//! su propio hilo: los pasos de la rueda se acumulan y se aplican de una vez.
//!
//! Windows no avisa cuando el brillo cambia desde los botones del monitor,
//! así que el valor leído se da por bueno solo unos segundos.

use std::collections::VecDeque;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Devices::Display::{
    CapabilitiesRequestAndCapabilitiesReply, DestroyPhysicalMonitors, GetCapabilitiesStringLength, GetMonitorBrightness,
    GetNumberOfPhysicalMonitorsFromHMONITOR, GetPhysicalMonitorsFromHMONITOR, GetVCPFeatureAndVCPFeatureReply,
    SetMonitorBrightness, SetVCPFeature, PHYSICAL_MONITOR,
};
use windows::Win32::Foundation::{BOOL, HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, MonitorFromPoint, HDC, HMONITOR, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Códigos VCP (norma MCCS) del contraste y de la entrada.
const VCP_CONTRAST: u8 = 0x12;
const VCP_INPUT: u8 = 0x60;

/// Lo que la isla debe mostrar tras un cambio.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// Brillo nuevo (0–1).
    Level(f32),
    /// Contraste nuevo, en %.
    Contrast(u8),
    /// Entrada nueva (código VCP 0x60).
    Input(u8),
    /// El monitor no responde a DDC/CI.
    Unsupported,
}

/// A qué monitores va un cambio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    All,
    Main,
    /// Un `HMONITOR`.
    One(isize),
}

/// Lo que se le cambia a un monitor (en %, salvo la entrada).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorSet {
    Brightness(u8),
    Contrast(u8),
    Input(u8),
}

/// Lo que cuenta de sí mismo un monitor.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    pub monitor: isize,
    /// En %; `None` si no lo dice.
    pub brightness: Option<u8>,
    pub contrast: Option<u8>,
    /// Entradas que tiene y la que se ve ahora (códigos VCP 0x60).
    pub inputs: Vec<u8>,
    pub input: Option<u8>,
}

pub type SharedBrightness = Arc<Mutex<Option<Event>>>;

/// Cuánto se fía del valor leído antes de volver a preguntarle al monitor.
const TRUST: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cmd {
    /// Sumar `delta` puntos al brillo.
    Step { which: Which, delta: i32 },
    Set { which: Which, set: MonitorSet },
    Quit,
}

pub struct BrightnessControl {
    tx: Sender<Cmd>,
}

impl BrightnessControl {
    pub fn step(&self, which: Which, delta: i32) {
        let _ = self.tx.send(Cmd::Step { which, delta });
    }

    pub fn set(&self, which: Which, set: MonitorSet) {
        let _ = self.tx.send(Cmd::Set { which, set });
    }
}

impl Drop for BrightnessControl {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
    }
}

pub fn spawn(shared: SharedBrightness, hwnd: isize, notify_msg: u32) -> std::io::Result<BrightnessControl> {
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("island-brightness".into())
        .spawn(move || run(shared, rx, hwnd, notify_msg))?;
    Ok(BrightnessControl { tx })
}

/// Las pantallas de ahora, la principal primero.
fn monitors() -> Vec<isize> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        (*(out.0 as *mut Vec<isize>)).push(monitor.0 as isize);
        true.into()
    }
    let mut list: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize));
        let main = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY).0 as isize;
        list.sort_by_key(|&m| m != main);
    }
    list
}

fn resolve(which: Which) -> Vec<isize> {
    match which {
        Which::One(monitor) => vec![monitor],
        Which::Main => monitors().into_iter().take(1).collect(),
        Which::All => monitors(),
    }
}

/// Pregunta a todos los monitores qué saben hacer. Tarda (hasta un par de
/// segundos): en un hilo aparte.
pub fn list() -> Vec<MonitorInfo> {
    monitors()
        .into_iter()
        .map(|monitor| {
            let mut target = Target::open(monitor);
            let brightness = target.read().map(|(min, cur, max)| (fraction(min, cur, max) * 100.0).round() as u8);
            let contrast = target.vcp(VCP_CONTRAST).filter(|&(_, max)| max > 0).map(|(cur, max)| (cur * 100 / max).min(100) as u8);
            let inputs = target.capabilities().map(|text| vcp_values(&text, VCP_INPUT)).unwrap_or_default();
            let input = target.vcp(VCP_INPUT).map(|(cur, _)| cur as u8).filter(|&c| c > 0);
            MonitorInfo { monitor, brightness, contrast, inputs, input }
        })
        .collect()
}

/// Los valores que admite un código en el texto de capacidades de un monitor:
/// `(prot(monitor)…vcp(10 12 60(0F 11 12) …)…)`.
fn vcp_values(capabilities: &str, code: u8) -> Vec<u8> {
    let text = capabilities.to_ascii_lowercase();
    let Some(start) = text.find("vcp(").map(|i| i + 4) else { return Vec::new() };
    let mut depth = 0;
    let mut current = None;
    let mut values = Vec::new();
    let mut word = String::new();
    for c in text[start..].chars().chain(std::iter::once(')')) {
        if c.is_ascii_hexdigit() {
            word.push(c);
            continue;
        }
        // Algunos escriben los códigos sin espacios: de dos en dos cifras.
        for pair in word.as_bytes().chunks(2) {
            let Some(n) = std::str::from_utf8(pair).ok().and_then(|p| u8::from_str_radix(p, 16).ok()) else { continue };
            match depth {
                0 => current = Some(n),
                1 if current == Some(code) && !values.contains(&n) => values.push(n),
                _ => {}
            }
        }
        word.clear();
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => break,
            ')' => depth -= 1,
            _ => {}
        }
    }
    values
}

/// Monitores físicos de un `HMONITOR`, con el último brillo conocido.
struct Target {
    monitor: isize,
    physical: Vec<PHYSICAL_MONITOR>,
    range: Option<(u32, u32, u32)>,
    read_at: Instant,
}

impl Drop for Target {
    fn drop(&mut self) {
        if !self.physical.is_empty() {
            unsafe {
                let _ = DestroyPhysicalMonitors(&self.physical);
            }
        }
    }
}

impl Target {
    fn open(monitor: isize) -> Self {
        let mut physical = Vec::new();
        unsafe {
            let hmon = HMONITOR(monitor as _);
            let mut count = 0u32;
            if GetNumberOfPhysicalMonitorsFromHMONITOR(hmon, &mut count).is_ok() && count > 0 {
                physical = vec![PHYSICAL_MONITOR::default(); count as usize];
                if GetPhysicalMonitorsFromHMONITOR(hmon, &mut physical).is_err() {
                    physical.clear();
                }
            }
        }
        Self { monitor, physical, range: None, read_at: Instant::now() }
    }

    /// (mínimo, actual, máximo) del primer monitor que responde.
    fn read(&mut self) -> Option<(u32, u32, u32)> {
        if self.range.is_some() && self.read_at.elapsed() < TRUST {
            return self.range;
        }
        self.range = self.physical.iter().find_map(|pm| {
            let (mut min, mut cur, mut max) = (0u32, 0u32, 0u32);
            let ok = unsafe { GetMonitorBrightness(pm.hPhysicalMonitor, &mut min, &mut cur, &mut max) } != 0;
            (ok && max > min).then_some((min, cur, max))
        });
        self.read_at = Instant::now();
        self.range
    }

    /// (actual, máximo) de un código VCP.
    fn vcp(&self, code: u8) -> Option<(u32, u32)> {
        self.physical.iter().find_map(|pm| {
            let (mut cur, mut max) = (0u32, 0u32);
            let ok = unsafe { GetVCPFeatureAndVCPFeatureReply(pm.hPhysicalMonitor, code, None, &mut cur, Some(&mut max)) } != 0;
            ok.then_some((cur & 0xFFFF, max & 0xFFFF))
        })
    }

    fn set_vcp(&self, code: u8, value: u32) -> bool {
        // A todas, aunque la primera ya haya respondido: por eso no es un `any`.
        let done = self.physical.iter().filter(|pm| unsafe { SetVCPFeature(pm.hPhysicalMonitor, code, value) } != 0).count();
        done > 0
    }

    fn capabilities(&self) -> Option<String> {
        self.physical.iter().find_map(|pm| unsafe {
            let mut len = 0u32;
            if GetCapabilitiesStringLength(pm.hPhysicalMonitor, &mut len) == 0 || len == 0 {
                return None;
            }
            let mut buf = vec![0u8; len as usize];
            if CapabilitiesRequestAndCapabilitiesReply(pm.hPhysicalMonitor, &mut buf) == 0 {
                return None;
            }
            let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
            Some(String::from_utf8_lossy(&buf[..end]).into_owned())
        })
    }

    /// Suma puntos al brillo.
    fn step(&mut self, delta: i32) -> Event {
        let Some((min, cur, max)) = self.read() else { return Event::Unsupported };
        self.brightness((min, (cur as i32 + delta).clamp(min as i32, max as i32) as u32, max))
    }

    fn set(&mut self, set: MonitorSet) -> Event {
        match set {
            MonitorSet::Brightness(percent) => {
                let Some((min, _, max)) = self.read() else { return Event::Unsupported };
                self.brightness((min, min + (max - min) * u32::from(percent.min(100)) / 100, max))
            }
            MonitorSet::Contrast(percent) => {
                let percent = percent.min(100);
                let max = self.vcp(VCP_CONTRAST).map_or(0, |(_, max)| max);
                if max == 0 || !self.set_vcp(VCP_CONTRAST, max * u32::from(percent) / 100) {
                    return Event::Unsupported;
                }
                Event::Contrast(percent)
            }
            MonitorSet::Input(code) => {
                if self.set_vcp(VCP_INPUT, u32::from(code)) { Event::Input(code) } else { Event::Unsupported }
            }
        }
    }

    fn brightness(&mut self, (min, next, max): (u32, u32, u32)) -> Event {
        for pm in &self.physical {
            unsafe {
                let _ = SetMonitorBrightness(pm.hPhysicalMonitor, next);
            }
        }
        self.range = Some((min, next, max));
        self.read_at = Instant::now();
        Event::Level(fraction(min, next, max))
    }
}

fn fraction(min: u32, value: u32, max: u32) -> f32 {
    if max <= min {
        return 0.0;
    }
    (value.saturating_sub(min)) as f32 / (max - min) as f32
}

/// Junta los pasos seguidos sobre lo mismo: la rueda y la tecla mantenida
/// mandan más de los que el monitor puede aplicar.
fn merge(queue: &mut VecDeque<Cmd>) -> Option<Cmd> {
    let first = queue.pop_front()?;
    let Cmd::Step { which, mut delta } = first else { return Some(first) };
    while let Some(&Cmd::Step { which: w, delta: d }) = queue.front() {
        if w != which {
            break;
        }
        delta += d;
        queue.pop_front();
    }
    Some(Cmd::Step { which, delta })
}

fn run(shared: SharedBrightness, rx: Receiver<Cmd>, hwnd: isize, notify_msg: u32) {
    let mut targets: Vec<Target> = Vec::new();
    let mut queue: VecDeque<Cmd> = VecDeque::new();
    loop {
        if queue.is_empty() {
            let Ok(cmd) = rx.recv() else { return };
            queue.push_back(cmd);
        }
        queue.extend(rx.try_iter());
        let Some(cmd) = merge(&mut queue) else { continue };
        let which = match cmd {
            Cmd::Step { which, .. } | Cmd::Set { which, .. } => which,
            Cmd::Quit => return,
        };
        let mut event = Event::Unsupported;
        for monitor in resolve(which) {
            let act = |t: &mut Target| match cmd {
                Cmd::Step { delta, .. } => t.step(delta),
                Cmd::Set { set, .. } => t.set(set),
                Cmd::Quit => Event::Unsupported,
            };
            let known = targets.iter().position(|t| t.monitor == monitor);
            let mut target = known.map(|i| targets.swap_remove(i));
            let mut got = target.as_mut().map_or(Event::Unsupported, act);
            if got == Event::Unsupported {
                // Nuevo, o el de antes ya no vale (se desconectó y volvió).
                let mut fresh = Target::open(monitor);
                got = act(&mut fresh);
                target = Some(fresh);
            }
            targets.extend(target);
            // Se enseña el primero que responde: el principal, si puede.
            if event == Event::Unsupported {
                event = got;
            }
        }
        if let Ok(mut slot) = shared.lock() {
            *slot = Some(event);
        }
        unsafe {
            let _ = PostMessageW(HWND(hwnd as _), notify_msg, WPARAM(0), LPARAM(0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fraction_maps_monitor_range() {
        assert_eq!(fraction(0, 70, 100), 0.7);
        assert_eq!(fraction(10, 10, 60), 0.0);
        assert_eq!(fraction(10, 60, 60), 1.0);
        assert_eq!(fraction(5, 5, 5), 0.0);
    }

    #[test]
    fn inputs_come_from_the_capabilities() {
        let text = "(prot(monitor)type(lcd)model(U2720Q)cmds(01 02 03 07)vcp(02 04 10 12 14(05 08) 60(0F 11 1B ) 62 D6(01 04 05))mswhql(1))";
        assert_eq!(vcp_values(text, VCP_INPUT), [0x0F, 0x11, 0x1B]);
        assert_eq!(vcp_values("(vcp(1012 60(0f1112)))", VCP_INPUT), [0x0F, 0x11, 0x12]);
        assert_eq!(vcp_values("(vcp(10 12 60(11", VCP_INPUT), [0x11]);
        assert!(vcp_values("(prot(monitor))", VCP_INPUT).is_empty());
        assert!(vcp_values(text, 0x99).is_empty());
    }

    #[test]
    fn steps_pile_up_but_keep_the_order() {
        let step = |delta| Cmd::Step { which: Which::All, delta };
        let set = Cmd::Set { which: Which::Main, set: MonitorSet::Brightness(50) };
        let mut queue = VecDeque::from([step(5), step(5), set, step(-5), Cmd::Quit]);
        assert_eq!(merge(&mut queue), Some(step(10)));
        assert_eq!(merge(&mut queue), Some(set));
        assert_eq!(merge(&mut queue), Some(step(-5)));
        assert_eq!(merge(&mut queue), Some(Cmd::Quit));
        assert_eq!(merge(&mut queue), None);
    }
}
