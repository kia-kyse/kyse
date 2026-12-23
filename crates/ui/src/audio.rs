//! System volume: listens to changes of the default output device with Core
//! Audio (`IAudioEndpointVolumeCallback`), without polling. If the default
//! device changes (e.g. when headphones are connected), it attaches to the new
//! one.
//!
//! COM callbacks arrive on system threads: they only store the value and tell
//! the island's window with `PostMessage`.

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};

use windows::core::{implement, Result, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl,
    MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Master volume (0–1) and mute of the output device.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub volume: f32,
    pub muted: bool,
}

pub type SharedLevel = Arc<Mutex<Option<Level>>>;

/// The current volume and the name of the output (for the open island).
pub static CURRENT: Mutex<Option<(Level, String)>> = Mutex::new(None);

/// `PKEY_Device_FriendlyName`.
const FRIENDLY_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: windows::core::GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };

enum Cmd {
    /// The default device changed: attach to the new one.
    Reattach,
    /// Add to the volume (−1…1). Raising it unmutes, like the keys.
    Step(f32),
    /// Set the volume to a value (0–1).
    Set(f32),
    ToggleMute,
    Quit,
}

/// While it exists, the audio thread listens. When dropped, it stops.
pub struct AudioWatcher {
    tx: Sender<Cmd>,
}

impl AudioWatcher {
    pub fn step(&self, delta: f32) {
        let _ = self.tx.send(Cmd::Step(delta));
    }

    pub fn toggle_mute(&self) {
        let _ = self.tx.send(Cmd::ToggleMute);
    }

    pub fn set(&self, volume: f32) {
        let _ = self.tx.send(Cmd::Set(volume.clamp(0.0, 1.0)));
    }
}

impl Drop for AudioWatcher {
    fn drop(&mut self) {
        let _ = self.tx.send(Cmd::Quit);
    }
}

pub fn spawn(shared: SharedLevel, hwnd: isize, notify_msg: u32) -> std::io::Result<AudioWatcher> {
    let (tx, rx) = mpsc::channel();
    let client_tx = tx.clone();
    std::thread::Builder::new().name("island-audio".into()).spawn(move || {
        if let Err(err) = run(shared, rx, client_tx, hwnd, notify_msg) {
            tracing::warn!("no pude escuchar el volumen: {err}");
        }
    })?;
    Ok(AudioWatcher { tx })
}

fn run(
    shared: SharedLevel,
    rx: mpsc::Receiver<Cmd>,
    tx: Sender<Cmd>,
    hwnd: isize,
    notify_msg: u32,
) -> Result<()> {
    unsafe {
        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let client: IMMNotificationClient = DeviceClient { tx: Mutex::new(tx) }.into();
        enumerator.RegisterEndpointNotificationCallback(&client)?;
        let callback: IAudioEndpointVolumeCallback = VolumeCallback { shared, hwnd, notify_msg }.into();

        let mut endpoint = attach(&enumerator, &callback);
        'listen: while let Ok(first) = rx.recv() {
            // With the wheel or when dragging, many arrive together: the steps are added up
            // and, of the values set, the last one counts.
            let (mut delta, mut value) = (0.0, None);
            for cmd in std::iter::once(first).chain(rx.try_iter()) {
                match cmd {
                    Cmd::Step(d) => delta += d,
                    Cmd::Set(v) => (delta, value) = (0.0, Some(v)),
                    Cmd::ToggleMute => toggle_mute(endpoint.as_ref()),
                    Cmd::Reattach => {
                        detach(endpoint.take(), &callback);
                        endpoint = attach(&enumerator, &callback);
                    }
                    Cmd::Quit => break 'listen,
                }
            }
            if let Some(v) = value {
                set(endpoint.as_ref(), v);
            }
            if delta != 0.0 {
                step(endpoint.as_ref(), delta);
            }
        }
        detach(endpoint, &callback);
        let _ = enumerator.UnregisterEndpointNotificationCallback(&client);
    }
    Ok(())
}

unsafe fn attach(enumerator: &IMMDeviceEnumerator, callback: &IAudioEndpointVolumeCallback) -> Option<IAudioEndpointVolume> {
    let result = (|| -> Result<IAudioEndpointVolume> {
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
        volume.RegisterControlChangeNotify(callback)?;
        let name = (|| -> Result<String> {
            let store = device.OpenPropertyStore(STGM_READ)?;
            let value = store.GetValue(&FRIENDLY_NAME)?;
            let text = PropVariantToStringAlloc(&value)?;
            let out = text.to_string().unwrap_or_default();
            CoTaskMemFree(Some(text.0 as *const _));
            Ok(out)
        })()
        .unwrap_or_default();
        let level = Level {
            volume: volume.GetMasterVolumeLevelScalar().unwrap_or(0.0),
            muted: volume.GetMute().is_ok_and(|m| m.as_bool()),
        };
        *CURRENT.lock().unwrap() = Some((level, name));
        Ok(volume)
    })();
    match result {
        Ok(volume) => Some(volume),
        Err(err) => {
            // No output device (e.g. none connected): wait for the next one.
            tracing::debug!("sin dispositivo de salida de audio: {err}");
            *CURRENT.lock().unwrap() = None;
            None
        }
    }
}

/// The volume change callback takes care of showing the new level.
unsafe fn step(endpoint: Option<&IAudioEndpointVolume>, delta: f32) {
    let Some(endpoint) = endpoint else { return };
    let Ok(current) = endpoint.GetMasterVolumeLevelScalar() else { return };
    // Round to steps of 1 % so decimals don't build up.
    let next = ((current + delta) * 100.0).round().clamp(0.0, 100.0) / 100.0;
    let _ = endpoint.SetMasterVolumeLevelScalar(next, std::ptr::null());
    if delta > 0.0 && endpoint.GetMute().is_ok_and(|m| m.as_bool()) {
        let _ = endpoint.SetMute(false, std::ptr::null());
    }
}

unsafe fn set(endpoint: Option<&IAudioEndpointVolume>, volume: f32) {
    let Some(endpoint) = endpoint else { return };
    let _ = endpoint.SetMasterVolumeLevelScalar((volume * 100.0).round() / 100.0, std::ptr::null());
    if volume > 0.0 && endpoint.GetMute().is_ok_and(|m| m.as_bool()) {
        let _ = endpoint.SetMute(false, std::ptr::null());
    }
}

unsafe fn toggle_mute(endpoint: Option<&IAudioEndpointVolume>) {
    let Some(endpoint) = endpoint else { return };
    if let Ok(muted) = endpoint.GetMute() {
        let _ = endpoint.SetMute(!muted.as_bool(), std::ptr::null());
    }
}

unsafe fn detach(endpoint: Option<IAudioEndpointVolume>, callback: &IAudioEndpointVolumeCallback) {
    if let Some(endpoint) = endpoint {
        let _ = endpoint.UnregisterControlChangeNotify(callback);
    }
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    shared: SharedLevel,
    hwnd: isize,
    notify_msg: u32,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
        let Some(data) = (unsafe { data.as_ref() }) else { return Ok(()) };
        let level = Level { volume: data.fMasterVolume.clamp(0.0, 1.0), muted: data.bMuted.as_bool() };
        if let Ok(mut slot) = self.shared.lock() {
            *slot = Some(level);
        }
        if let Ok(mut current) = CURRENT.lock() {
            if let Some((l, _)) = current.as_mut() {
                *l = level;
            }
        }
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as _), self.notify_msg, WPARAM(0), LPARAM(0));
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceClient {
    tx: Mutex<Sender<Cmd>>,
}

impl IMMNotificationClient_Impl for DeviceClient_Impl {
    fn OnDeviceStateChanged(&self, _id: &PCWSTR, _state: DEVICE_STATE) -> Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _id: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _id: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _id: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            if let Ok(tx) = self.tx.lock() {
                let _ = tx.send(Cmd::Reattach);
            }
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _id: &PCWSTR, _key: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}

/// Segoe Fluent icon for a volume level.
pub fn glyph(level: Level) -> char {
    match level.volume {
        _ if level.muted => '\u{E74F}',
        v if v <= 0.001 => '\u{E992}',
        v if v < 0.34 => '\u{E993}',
        v if v < 0.67 => '\u{E994}',
        _ => '\u{E995}',
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_follows_level() {
        let at = |volume, muted| glyph(Level { volume, muted });
        assert_eq!(at(0.8, true), '\u{E74F}');
        assert_eq!(at(0.0, false), '\u{E992}');
        assert_eq!(at(0.2, false), '\u{E993}');
        assert_eq!(at(0.5, false), '\u{E994}');
        assert_eq!(at(1.0, false), '\u{E995}');
    }
}
