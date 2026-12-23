//! Conectar o soltar auriculares Bluetooth ya emparejados sin abrir
//! Configuración. Windows los conserva como dispositivos de audio aunque no
//! estén conectados; a su controlador se le puede pedir que lo haga
//! (`KSPROPERTY_ONESHOT_RECONNECT`), igual que el botón «Conectar» del
//! panel de Sonido.

use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use windows::core::{GUID, HSTRING};
use windows::Win32::Media::Audio::{
    eAll, IDeviceTopology, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE, DEVICE_STATE_UNPLUGGED,
};
use windows::Win32::Media::KernelStreaming::{IKsControl, KSIDENTIFIER, KSIDENTIFIER_0, KSIDENTIFIER_0_0, KSPROPERTY_TYPE_GET};
use windows::Win32::System::Com::StructuredStorage::PropVariantToGUID;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, STGM_READ};
use windows::Win32::UI::Shell::PropertiesSystem::PROPERTYKEY;

/// `KSPROPSETID_BtAudio`.
const BT_AUDIO: GUID = GUID::from_u128(0x7fa06c40_b8f6_4c7e_8556_e8c33a12e54d);
const RECONNECT: u32 = 0;
const DISCONNECT: u32 = 1;
/// `PKEY_Device_ContainerId`: el mismo en todo lo de un aparato.
const CONTAINER: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x8c7ed206_3f8a_4827_b3ab_ae9e1faefc6c), pid: 2 };
/// Lo que se le da para conectarse.
const PATIENCE: Duration = Duration::from_secs(9);

#[derive(Debug, Clone, PartialEq)]
pub struct Headset {
    pub name: String,
    pub connected: bool,
    container: GUID,
    /// Los controladores a los que se les pide (música y llamadas).
    drivers: Vec<String>,
}

/// Los que están emparejados, los conectados primero.
pub fn list() -> Result<Vec<Headset>> {
    let mut out: Vec<Headset> = Vec::new();
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).context("MMDeviceEnumerator")?;
        let all = enumerator.EnumAudioEndpoints(eAll, windows::Win32::Media::Audio::DEVICE_STATE(DEVICE_STATE_ACTIVE.0 | DEVICE_STATE_UNPLUGGED.0))?;
        for i in 0..all.GetCount()? {
            let device = all.Item(i)?;
            let Some(driver) = driver_of(&device).filter(|d| is_bluetooth(d)) else { continue };
            let Ok(container) = container_of(&device) else { continue };
            let connected = device.GetState().is_ok_and(|s| s == DEVICE_STATE_ACTIVE);
            match out.iter_mut().find(|h| h.container == container) {
                Some(headset) => {
                    headset.connected |= connected;
                    if !headset.drivers.contains(&driver) {
                        headset.drivers.push(driver);
                    }
                }
                None => {
                    let name = short_name(&super::audio_devices::device_name(&device));
                    out.push(Headset { name, connected, container, drivers: vec![driver] });
                }
            }
        }
    }
    out.sort_by_key(|h| (!h.connected, h.name.to_lowercase()));
    Ok(out)
}

/// El dispositivo que hay detrás de una salida o un micrófono.
unsafe fn driver_of(device: &IMMDevice) -> Option<String> {
    let topology: IDeviceTopology = device.Activate(CLSCTX_ALL, None).ok()?;
    let id = topology.GetConnector(0).ok()?.GetDeviceIdConnectedTo().ok()?;
    Some(super::audio_devices::take_pwstr(id))
}

/// Los controladores de audio Bluetooth cuelgan de `BTHENUM` o `BTHHFENUM`.
fn is_bluetooth(driver: &str) -> bool {
    let id = driver.to_ascii_lowercase();
    id.contains("bthenum") || id.contains("bthhfenum") || id.contains("bthleaudio")
}

unsafe fn container_of(device: &IMMDevice) -> Result<GUID> {
    let value = device.OpenPropertyStore(STGM_READ)?.GetValue(&CONTAINER)?;
    Ok(PropVariantToGUID(&value)?)
}

/// "Auriculares (WH-1000XM4 Hands-Free AG Audio)" → "WH-1000XM4".
fn short_name(name: &str) -> String {
    let inside = name.split_once('(').and_then(|(_, rest)| rest.trim_end().strip_suffix(')')).unwrap_or(name);
    let mut short = inside.trim();
    for tail in ["AG Audio", "Hands-Free", "Hands Free", "Stereo", "A2DP SNK", "Avrcp Transport"] {
        short = short.strip_suffix(tail).unwrap_or(short).trim_end();
    }
    if short.is_empty() { name.to_string() } else { short.to_string() }
}

/// Lo conecta o lo suelta y espera a que pase. Tarda: en un hilo con COM.
pub fn set(headset: &Headset, connect: bool) -> Result<()> {
    unsafe {
        let enumerator: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let mut asked = 0;
        for driver in &headset.drivers {
            let property = KSIDENTIFIER {
                Anonymous: KSIDENTIFIER_0 {
                    Anonymous: KSIDENTIFIER_0_0 { Set: BT_AUDIO, Id: if connect { RECONNECT } else { DISCONNECT }, Flags: KSPROPERTY_TYPE_GET },
                },
            };
            let mut returned = 0;
            let result = enumerator
                .GetDevice(&HSTRING::from(driver.as_str()))
                .and_then(|d| d.Activate::<IKsControl>(CLSCTX_ALL, None))
                .and_then(|ks| ks.KsProperty(&property, std::mem::size_of::<KSIDENTIFIER>() as u32, std::ptr::null_mut(), 0, &mut returned));
            match result {
                Ok(()) => asked += 1,
                Err(err) => tracing::debug!("auriculares ({}): {err}", headset.name),
            }
        }
        if asked == 0 {
            bail!("ningún controlador lo admite");
        }
    }
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(300));
        if list()?.iter().any(|h| h.container == headset.container && h.connected == connect) {
            return Ok(());
        }
    }
    bail!("no respondió a tiempo")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_lose_what_windows_adds() {
        assert_eq!(short_name("Auriculares (WH-1000XM4 Hands-Free AG Audio)"), "WH-1000XM4");
        assert_eq!(short_name("Headphones (AirPods Pro Stereo)"), "AirPods Pro");
        assert_eq!(short_name("Auriculares (AirPods de Ana (2))"), "AirPods de Ana (2)");
        assert_eq!(short_name("Altavoz raro"), "Altavoz raro");
    }

    #[test]
    fn only_bluetooth_drivers_count() {
        assert!(is_bluetooth(r"{2}.\\?\bthenum#{0000110b-0000-1000-8000-00805f9b34fb}_vid&0001004c#7&1#{6994ad04}\src"));
        assert!(is_bluetooth(r"{2}.\\?\bthhfenum#bthhfpaudio#8&1#{6994ad04}\ga"));
        assert!(!is_bluetooth(r"{2}.\\?\hdaudio#func_01&ven_10ec#{6994ad04}\elineouttopo"));
    }

    /// Solo pregunta; no conecta nada.
    #[test]
    fn listing_works_on_this_pc() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        // Un PC sin audio no tiene enumerador que preguntar.
        if let Ok(list) = list() {
            assert!(list.iter().all(|h| !h.name.is_empty() && !h.drivers.is_empty()));
        }
    }
}
