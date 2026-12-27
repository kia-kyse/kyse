//! What the control center turns on and off. Asking Windows takes from
//! milliseconds to a second, so everything happens on a thread of its own, which
//! ends when the control center closes.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{w, PCWSTR};
use windows::Devices::Radios::{Radio, RadioKind, RadioState};
use windows::Foundation::DateTime;
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_BINARY, RRF_RT_REG_BINARY};
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED};
use windows::Win32::System::IO::DeviceIoControl;
use windows::UI::Shell::FocusSessionManager;

use crate::brightness;

/// How long "Do not disturb" lasts when it is turned on from here.
const FOCUS: Duration = Duration::from_secs(4 * 3600);

/// `None` in each one: this PC doesn't have it, or it can't be known.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Facts {
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
    pub night_light: Option<bool>,
    pub focus: Option<bool>,
    /// From 0 to 1.
    pub brightness: Option<f32>,
    /// The first look is finished.
    pub ready: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Job {
    Look,
    Wifi(bool),
    Bluetooth(bool),
    NightLight(bool),
    Focus(bool),
    Brightness(f32),
}

pub struct Switches {
    pub facts: Arc<Mutex<Facts>>,
    jobs: Sender<Job>,
}

impl Switches {
    /// Every time something changes, the window `hwnd` wakes up.
    pub fn new(hwnd: isize) -> Self {
        let facts = Arc::new(Mutex::new(Facts::default()));
        let (jobs, todo) = mpsc::channel();
        let shared = facts.clone();
        let started = std::thread::Builder::new().name("control-switches".into()).spawn(move || {
            let com = unsafe { RoInitialize(RO_INIT_MULTITHREADED) }.is_ok();
            work(&shared, &todo, hwnd);
            if com {
                unsafe { RoUninitialize() };
            }
        });
        if let Err(err) = started {
            tracing::warn!("control center: {err}");
        }
        let _ = jobs.send(Job::Look);
        Self { facts, jobs }
    }

    pub fn ask(&self, job: Job) {
        let _ = self.jobs.send(job);
    }
}

fn work(shared: &Mutex<Facts>, todo: &Receiver<Job>, hwnd: isize) {
    let mut screen = Screen::Unknown;
    let tell = |change: &dyn Fn(&mut Facts)| {
        change(&mut shared.lock().unwrap());
        crate::popup::post_wake(hwnd);
    };
    while let Ok(first) = todo.recv() {
        // While dragging, only the last brightness counts.
        let mut jobs = vec![first];
        while let Ok(next) = todo.try_recv() {
            if matches!((jobs.last(), next), (Some(Job::Brightness(_)), Job::Brightness(_))) {
                jobs.pop();
            }
            jobs.push(next);
        }
        for job in jobs {
            match job {
                Job::Look => {
                    let (wifi, bluetooth) = (radio(RadioKind::WiFi), radio(RadioKind::Bluetooth));
                    tell(&|f| (f.wifi, f.bluetooth, f.night_light, f.focus) = (wifi, bluetooth, night_light(), focus()));
                    // Monitors take a while to answer.
                    let level = screen.read();
                    tell(&|f| (f.brightness, f.ready) = (level, true));
                }
                Job::Wifi(on) => {
                    let now = set_radio(RadioKind::WiFi, on);
                    tell(&|f| f.wifi = now);
                }
                Job::Bluetooth(on) => {
                    let now = set_radio(RadioKind::Bluetooth, on);
                    tell(&|f| f.bluetooth = now);
                }
                Job::NightLight(on) => {
                    set_night_light(on);
                    tell(&|f| f.night_light = night_light());
                }
                Job::Focus(on) => {
                    if let Err(err) = set_focus(on) {
                        tracing::debug!("focus session: {err}");
                    }
                    tell(&|f| f.focus = focus());
                }
                Job::Brightness(level) => screen.set(level),
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Wi-Fi and Bluetooth

fn radios(kind: RadioKind) -> windows::core::Result<Vec<Radio>> {
    let all = Radio::GetRadiosAsync()?.get()?;
    Ok(all.into_iter().filter(|r| r.Kind() == Ok(kind)).collect())
}

fn radio(kind: RadioKind) -> Option<bool> {
    let all = radios(kind).ok()?;
    let states: Vec<RadioState> = all.iter().filter_map(|r| r.State().ok()).collect();
    (!states.is_empty()).then(|| states.contains(&RadioState::On))
}

fn set_radio(kind: RadioKind, on: bool) -> Option<bool> {
    let _ = Radio::RequestAccessAsync().and_then(|a| a.get());
    for r in radios(kind).ok()? {
        let state = if on { RadioState::On } else { RadioState::Off };
        if let Err(err) = r.SetStateAsync(state).and_then(|a| a.get()) {
            tracing::warn!("couldn't change the radio: {err}");
        }
    }
    radio(kind)
}

// ---------------------------------------------------------------------------
// Night light. Windows has no function for it: its state is a value in the
// registry that Windows watches. If it doesn't look exactly as expected, it
// isn't touched and the button isn't shown.

const NIGHT_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\CloudStore\\Store\\DefaultAccount\\Current\\default$windows.data.bluelightreduction.bluelightreductionstate\\windows.data.bluelightreduction.bluelightreductionstate");
const NIGHT_VALUE: PCWSTR = w!("Data");

fn read_night_light() -> Option<Vec<u8>> {
    let mut data = vec![0u8; 512];
    let mut size = data.len() as u32;
    unsafe { RegGetValueW(HKEY_CURRENT_USER, NIGHT_KEY, NIGHT_VALUE, RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)) }.ok().ok()?;
    data.truncate(size as usize);
    Some(data)
}

fn night_light() -> Option<bool> {
    night_state(&read_night_light()?)
}

fn set_night_light(on: bool) {
    let Some(new) = read_night_light().and_then(|data| night_switched(&data, on)) else { return };
    let done = unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, NIGHT_KEY, NIGHT_VALUE, REG_BINARY.0, Some(new.as_ptr().cast()), new.len() as u32) };
    if let Err(err) = done.ok() {
        tracing::warn!("night light: {err}");
    }
}

/// Where it says whether it is on, and the two bytes that are only there when it
/// is.
const NIGHT_STATE: usize = 18;
const NIGHT_MARK: usize = 23;
const NIGHT_ON: u8 = 0x15;
const NIGHT_OFF: u8 = 0x13;

fn night_state(data: &[u8]) -> Option<bool> {
    if data.len() < 25 || data[..4] != [0x43, 0x42, 0x01, 0x00] {
        return None;
    }
    match data[NIGHT_STATE] {
        NIGHT_ON if data[NIGHT_MARK..NIGHT_MARK + 2] == [0x10, 0x00] => Some(true),
        NIGHT_OFF => Some(false),
        _ => None,
    }
}

/// The same value with the night light changed; `None` if there is nothing to
/// change.
fn night_switched(data: &[u8], on: bool) -> Option<Vec<u8>> {
    if night_state(data)? == on {
        return None;
    }
    let mut new = data.to_vec();
    if on {
        new[NIGHT_STATE] = NIGHT_ON;
        new.splice(NIGHT_MARK..NIGHT_MARK, [0x10, 0x00]);
    } else {
        new[NIGHT_STATE] = NIGHT_OFF;
        new.drain(NIGHT_MARK..NIGHT_MARK + 2);
    }
    // The date of the change has to move forward, or Windows ignores it.
    if let Some(byte) = new[10..15].iter_mut().find(|b| **b != 0xFF) {
        *byte += 1;
    }
    Some(new)
}

// ---------------------------------------------------------------------------
// Do not disturb: a focus session, as the Clock app does

fn focus() -> Option<bool> {
    if !FocusSessionManager::IsSupported().unwrap_or(false) {
        return None;
    }
    FocusSessionManager::GetDefault().and_then(|m| m.IsFocusActive()).ok()
}

fn set_focus(on: bool) -> windows::core::Result<()> {
    let manager = FocusSessionManager::GetDefault()?;
    if !on {
        return manager.DeactivateFocus();
    }
    let now = unsafe { GetSystemTimeAsFileTime() };
    let now = (u64::from(now.dwHighDateTime) << 32 | u64::from(now.dwLowDateTime)) as i64;
    manager.TryStartFocusSession2(DateTime { UniversalTime: now + FOCUS.as_millis() as i64 * 10_000 }).map(|_| ())
}

// ---------------------------------------------------------------------------
// Brightness: the laptop's own screen, or the monitor over DDC/CI

enum Screen {
    Unknown,
    Laptop,
    Monitor(brightness::BrightnessControl),
    None,
}

impl Screen {
    fn read(&mut self) -> Option<f32> {
        if let Some(level) = laptop_screen(None) {
            *self = Screen::Laptop;
            return Some(level);
        }
        let level = brightness::list().first().and_then(|m| m.brightness);
        *self = match level.and_then(|_| brightness::spawn(Default::default(), 0, 0).ok()) {
            Some(control) => Screen::Monitor(control),
            None => Screen::None,
        };
        level.map(|v| f32::from(v) / 100.0)
    }

    fn set(&self, level: f32) {
        let percent = (level.clamp(0.0, 1.0) * 100.0).round() as u8;
        match self {
            Screen::Laptop => {
                laptop_screen(Some(percent));
            }
            Screen::Monitor(control) => control.set(brightness::Which::All, brightness::MonitorSet::Brightness(percent)),
            Screen::Unknown | Screen::None => {}
        }
    }
}

/// Reads the brightness of the built-in screen, or changes it (in %).
fn laptop_screen(set: Option<u8>) -> Option<f32> {
    /// `IOCTL_VIDEO_QUERY_DISPLAY_BRIGHTNESS` and `IOCTL_VIDEO_SET_DISPLAY_BRIGHTNESS`.
    const QUERY: u32 = 0x0023_0498;
    const SET: u32 = 0x0023_049C;
    /// On battery and plugged in.
    const BOTH: u8 = 3;
    unsafe {
        let device = CreateFileW(
            w!("\\\\.\\LCD"),
            (GENERIC_READ | GENERIC_WRITE).0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .ok()?;
        let mut returned = 0u32;
        let level = match set {
            Some(percent) => {
                let new = [BOTH, percent, percent];
                let done = DeviceIoControl(device, SET, Some(new.as_ptr().cast()), 3, None, 0, Some(&mut returned), None);
                done.ok().map(|()| percent)
            }
            None => {
                // Which one is in use, on battery and plugged in.
                let mut now = [0u8; 3];
                let done = DeviceIoControl(device, QUERY, None, 0, Some(now.as_mut_ptr().cast()), 3, Some(&mut returned), None);
                done.ok().filter(|()| returned >= 3).map(|()| if now[0] == 2 { now[2] } else { now[1] })
            }
        };
        let _ = CloseHandle(device);
        level.map(|v| f32::from(v.min(100)) / 100.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn off() -> Vec<u8> {
        let mut data = vec![0x43, 0x42, 0x01, 0x00, 0x0A, 0x02, 0x01, 0x00, 0x2A, 0x06, 0xFF, 0x91, 0xA2, 0xB3, 0x06, 0x2A, 0x2B, 0x0E];
        data.extend([NIGHT_OFF, 0x43, 0x42, 0x01, 0x00, 0xD0, 0x0A, 0x02, 0xC6, 0x14, 0x00, 0x00]);
        data
    }

    #[test]
    fn night_light_goes_on_and_off() {
        let start = off();
        assert_eq!(night_state(&start), Some(false));
        let on = night_switched(&start, true).unwrap();
        assert_eq!((night_state(&on), on.len()), (Some(true), start.len() + 2));
        // The first byte of the date is full: the next one goes up.
        assert_eq!((on[10], on[11]), (0xFF, 0x92));
        let back = night_switched(&on, false).unwrap();
        assert_eq!(night_state(&back), Some(false));
        assert_eq!(back[15..], start[15..]);
        assert_eq!(night_switched(&start, false), None);
    }

    #[test]
    fn an_unknown_night_light_is_left_alone() {
        assert_eq!(night_switched(&[], true), None);
        let mut odd = off();
        odd[NIGHT_STATE] = 0x20;
        assert_eq!(night_switched(&odd, true), None);
        // "On" without its mark.
        odd[NIGHT_STATE] = NIGHT_ON;
        assert_eq!(night_state(&odd), None);
    }
}
