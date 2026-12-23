//! Brightness, contrast and input of the external monitors over DDC/CI
//! (`dxva2`). The calls take tens of milliseconds, so they live on their own
//! thread: the wheel's steps build up and are applied at once.
//!
//! Windows doesn't tell when the brightness changes from the monitor's buttons,
//! so the value that was read is trusted only for a few seconds.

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

/// VCP codes (MCCS standard) of the contrast and the input.
const VCP_CONTRAST: u8 = 0x12;
const VCP_INPUT: u8 = 0x60;

/// What the island has to show after a change.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Event {
    /// New brightness (0–1).
    Level(f32),
    /// New contrast, in %.
    Contrast(u8),
    /// New input (VCP code 0x60).
    Input(u8),
    /// The monitor doesn't answer to DDC/CI.
    Unsupported,
}

/// Which monitors a change goes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    All,
    Main,
    /// An `HMONITOR`.
    One(isize),
}

/// What is changed on a monitor (in %, except the input).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MonitorSet {
    Brightness(u8),
    Contrast(u8),
    Input(u8),
}

/// What a monitor says about itself.
#[derive(Debug, Clone, PartialEq)]
pub struct MonitorInfo {
    pub monitor: isize,
    /// In %; `None` if it doesn't say.
    pub brightness: Option<u8>,
    pub contrast: Option<u8>,
    /// Inputs it has and the one showing now (VCP codes 0x60).
    pub inputs: Vec<u8>,
    pub input: Option<u8>,
}

pub type SharedBrightness = Arc<Mutex<Option<Event>>>;

/// How long the value that was read is trusted before asking the monitor again.
const TRUST: Duration = Duration::from_secs(3);

#[derive(Debug, Clone, Copy, PartialEq)]
enum Cmd {
    /// Add `delta` points to the brightness.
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

/// The current displays, the main one first.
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

/// Asks all the monitors what they can do. It is slow (up to a couple of
/// seconds): on a separate thread.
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

/// The values a code accepts in a monitor's capabilities text:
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
        // Some write the codes without spaces: two digits at a time.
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

/// Physical monitors of an `HMONITOR`, with the last known brightness.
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

    /// (minimum, current, maximum) of the first monitor that answers.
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

    /// (current, maximum) of a VCP code.
    fn vcp(&self, code: u8) -> Option<(u32, u32)> {
        self.physical.iter().find_map(|pm| {
            let (mut cur, mut max) = (0u32, 0u32);
            let ok = unsafe { GetVCPFeatureAndVCPFeatureReply(pm.hPhysicalMonitor, code, None, &mut cur, Some(&mut max)) } != 0;
            ok.then_some((cur & 0xFFFF, max & 0xFFFF))
        })
    }

    fn set_vcp(&self, code: u8, value: u32) -> bool {
        // To all of them, even if the first one already answered: that is why it isn't
        // an `any`.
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

    /// Adds points to the brightness.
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

/// Joins consecutive steps on the same thing: the wheel and a held key send
/// more than the monitor can apply.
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
                // New, or the previous one is no longer valid (it was disconnected and came
                // back).
                let mut fresh = Target::open(monitor);
                got = act(&mut fresh);
                target = Some(fresh);
            }
            targets.extend(target);
            // The first one that answers is shown: the main one, if it can.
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
