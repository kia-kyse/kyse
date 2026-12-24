//! Sound shortcuts: mute the microphone and go to the next audio output
//! (speakers → headphones → …).
//!
//! Windows has no public API to change the default device; this uses
//! `IPolicyConfig`, the internal interface the Sound panel itself uses (and
//! apps like EarTrumpet or SoundSwitch).

#![allow(non_snake_case)]

use anyhow::{Context, Result};
use windows::core::{interface, IUnknown, IUnknown_Vtbl, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, eConsole, eMultimedia, eRender, ERole, IMMDevice, IMMDeviceEnumerator,
    MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Com::StructuredStorage::{PropVariantToStringAlloc, PropVariantToUInt32};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

/// `PKEY_Device_FriendlyName`.
const FRIENDLY_NAME: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
/// `PKEY_AudioEndpoint_FormFactor`: 3 = headphones, 5 = headset.
const FORM_FACTOR: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x1da5d803_d492_4edd_8c23_e0c0ffee7f0e), pid: 0 };
/// `CPolicyConfigClient`.
const POLICY_CONFIG: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// Only `SetDefaultEndpoint` is called; the rest hold their place in the table.
#[interface("f8679f50-850a-41cf-9c72-430f290290c8")]
unsafe trait IPolicyConfig: IUnknown {
    fn GetMixFormat(&self) -> HRESULT;
    fn GetDeviceFormat(&self) -> HRESULT;
    fn ResetDeviceFormat(&self) -> HRESULT;
    fn SetDeviceFormat(&self) -> HRESULT;
    fn GetProcessingPeriod(&self) -> HRESULT;
    fn SetProcessingPeriod(&self) -> HRESULT;
    fn GetShareMode(&self) -> HRESULT;
    fn SetShareMode(&self) -> HRESULT;
    fn GetPropertyValue(&self) -> HRESULT;
    fn SetPropertyValue(&self) -> HRESULT;
    fn SetDefaultEndpoint(&self, id: PCWSTR, role: ERole) -> HRESULT;
    fn SetEndpointVisibility(&self) -> HRESULT;
}

fn enumerator() -> Result<IMMDeviceEnumerator> {
    unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).context("MMDeviceEnumerator") }
}

pub(super) fn take_pwstr(p: PWSTR) -> String {
    unsafe {
        let text = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        text
    }
}

fn device_id(device: &IMMDevice) -> Result<String> {
    Ok(take_pwstr(unsafe { device.GetId()? }))
}

/// Name shown in Windows ("Headphones (WH-1000XM4)").
pub(super) fn device_name(device: &IMMDevice) -> String {
    let name = || -> Result<String> {
        unsafe {
            let store = device.OpenPropertyStore(STGM_READ)?;
            let value = store.GetValue(&FRIENDLY_NAME)?;
            Ok(take_pwstr(PropVariantToStringAlloc(&value)?))
        }
    };
    name().unwrap_or_else(|_| t!("Audio device").into())
}

/// Default audio output: name and whether it is headphones.
pub fn default_output() -> Option<(String, bool)> {
    let enumerator = enumerator().ok()?;
    unsafe {
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let name = device_name(&device);
        let form = device
            .OpenPropertyStore(STGM_READ)
            .and_then(|store| store.GetValue(&FORM_FACTOR))
            .and_then(|value| PropVariantToUInt32(&value))
            .unwrap_or(0);
        let lower = name.to_lowercase();
        let by_name = ["auricular", "headphone", "headset", "airpods", "buds", "cascos"].iter().any(|w| lower.contains(w));
        Some((name, form == 3 || form == 5 || by_name))
    }
}

fn output_volume() -> Option<IAudioEndpointVolume> {
    let enumerator = enumerator().ok()?;
    unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?.Activate(CLSCTX_ALL, None).ok() }
}

/// Mutes the audio output. Returns which one it was and whether it already was
/// muted.
pub fn mute_output() -> Option<(String, bool)> {
    unsafe {
        let device = enumerator().ok()?.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        let was = volume.GetMute().ok()?.as_bool();
        volume.SetMute(true, std::ptr::null()).ok()?;
        Some((device_id(&device).ok()?, was))
    }
}

/// Mutes or unmutes that output, even if it is no longer the default (other
/// headphones were plugged in meanwhile).
pub fn set_mute_of(id: &str, muted: bool) -> bool {
    let set = || -> Result<()> {
        unsafe {
            let device = enumerator()?.GetDevice(&windows::core::HSTRING::from(id))?;
            let volume: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None)?;
            Ok(volume.SetMute(muted, std::ptr::null())?)
        }
    };
    set().is_ok()
}

/// Volume of the output, 0 to 100.
pub fn set_output_volume(percent: u8) {
    if let Some(volume) = output_volume() {
        unsafe {
            let _ = volume.SetMasterVolumeLevelScalar(f32::from(percent.min(100)) / 100.0, std::ptr::null());
        }
    }
}

/// Mutes (or unmutes) the default microphone. Returns whether it ended up muted
/// and its name.
pub fn toggle_mic_mute() -> Result<(bool, String)> {
    let enumerator = enumerator()?;
    unsafe {
        let main = enumerator.GetDefaultAudioEndpoint(eCapture, eConsole).context("there is no microphone")?;
        let volume: IAudioEndpointVolume = main.Activate(CLSCTX_ALL, None)?;
        let muted = !volume.GetMute()?.as_bool();
        volume.SetMute(muted, std::ptr::null())?;
        // The communications one (Teams, Discord…) may be another: same thing.
        if let Ok(calls) = enumerator.GetDefaultAudioEndpoint(eCapture, eCommunications) {
            if device_id(&calls).ok() != device_id(&main).ok() {
                if let Ok(volume) = calls.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = volume.SetMute(muted, std::ptr::null());
                }
            }
        }
        Ok((muted, device_name(&main)))
    }
}

/// Active audio outputs and their ids.
fn active_outputs(enumerator: &IMMDeviceEnumerator) -> Result<Vec<(String, IMMDevice)>> {
    unsafe {
        let all = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut devices = Vec::new();
        for i in 0..all.GetCount()? {
            let device = all.Item(i)?;
            devices.push((device_id(&device)?, device));
        }
        Ok(devices)
    }
}

/// Active audio outputs: (id, name).
pub fn outputs() -> Result<Vec<(String, String)>> {
    Ok(active_outputs(&enumerator()?)?.into_iter().map(|(id, device)| (id, device_name(&device))).collect())
}

/// Makes `id` the default output (for everything: games, music and calls).
pub fn set_default_output(id: &str) -> Result<()> {
    unsafe {
        let policy: IPolicyConfig = CoCreateInstance(&POLICY_CONFIG, None, CLSCTX_ALL).context("IPolicyConfig")?;
        let wide: Vec<u16> = id.encode_utf16().chain(Some(0)).collect();
        for role in [eConsole, eMultimedia, eCommunications] {
            policy.SetDefaultEndpoint(PCWSTR(wide.as_ptr()), role).ok()?;
        }
        Ok(())
    }
}

/// Goes to the next active audio output. Returns its name, or `None` if there
/// is only one.
pub fn next_output() -> Result<Option<String>> {
    let devices = outputs()?;
    if devices.len() < 2 {
        return Ok(None);
    }
    let current = unsafe { enumerator()?.GetDefaultAudioEndpoint(eRender, eConsole).ok().and_then(|d| device_id(&d).ok()) };
    let at = devices.iter().position(|(id, _)| Some(id) == current.as_ref()).unwrap_or(devices.len() - 1);
    let (id, name) = devices[(at + 1) % devices.len()].clone();
    set_default_output(&id)?;
    Ok(Some(name))
}

/// Remembers which outputs there were and says which one is new (headphones
/// just connected). The first time it only learns.
#[derive(Default)]
pub struct OutputWatch {
    known: Option<Vec<String>>,
    /// It looks every two seconds: the same one every time.
    enumerator: Option<IMMDeviceEnumerator>,
}

impl OutputWatch {
    pub fn poll(&mut self) -> Option<(String, String)> {
        if self.enumerator.is_none() {
            self.enumerator = enumerator().ok();
        }
        let Ok(now) = active_outputs(self.enumerator.as_ref()?) else {
            self.enumerator = None;
            return None;
        };
        // Its name has to be read from the registry: only the new one's.
        let fresh = match &self.known {
            Some(known) => now.iter().find(|(id, _)| !known.contains(id)).map(|(id, device)| (id.clone(), device_name(device))),
            None => None,
        };
        self.known = Some(now.into_iter().map(|(id, _)| id).collect());
        fresh
    }

    /// Off: forgets what it saw so it doesn't jump when turned back on.
    pub fn reset(&mut self) {
        self.known = None;
    }
}

