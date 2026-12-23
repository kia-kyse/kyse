//! Bluetooth headphones: tells when they connect and disconnect, with the
//! battery Windows knows (the one shown in Settings › Bluetooth).
//!
//! A WinRT `DeviceWatcher` watches the paired audio devices; the battery comes
//! from the PnP property `{104EA319-…} 2` of some node of the same container
//! (usually the hands-free one).

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows::core::{Interface, GUID, HSTRING, IInspectable};
use windows::Devices::Enumeration::Pnp::{PnpObject, PnpObjectType};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
};
use windows::Foundation::Collections::{IIterable, IMapView};
use windows::Foundation::{IPropertyValue, PropertyType, TypedEventHandler};

use crate::notices::{Notice, Notices};

const CONNECTED: &str = "System.Devices.Aep.IsConnected";
const CONTAINER: &str = "System.Devices.Aep.ContainerId";
const MAJOR_CLASS: &str = "System.Devices.Aep.Bluetooth.Cod.Major";
const BATTERY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";
/// Paired classic Bluetooth.
const SELECTOR: &str = "System.Devices.Aep.ProtocolId:=\"{e0cbf06c-cd8b-4647-bb8a-263b43f0f974}\" AND System.Devices.Aep.IsPaired:=System.StructuredQueryType.Boolean#True";
/// "Audio/Video" class of classic Bluetooth.
const AUDIO: u32 = 4;

struct Device {
    name: String,
    connected: bool,
    container: Option<GUID>,
    audio: bool,
}

#[derive(Default)]
struct State {
    devices: HashMap<String, Device>,
    /// Nothing is announced until the first enumeration ends (they are the ones
    /// already connected).
    ready: bool,
}

pub struct BluetoothWatcher {
    watcher: DeviceWatcher,
}

impl Drop for BluetoothWatcher {
    fn drop(&mut self) {
        let _ = self.watcher.Stop();
    }
}

pub fn spawn(notices: Notices) -> windows::core::Result<BluetoothWatcher> {
    let props: Vec<HSTRING> = [CONNECTED, CONTAINER, MAJOR_CLASS].iter().map(|p| HSTRING::from(*p)).collect();
    let props = IIterable::<HSTRING>::try_from(props)?;
    let watcher = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
        &HSTRING::from(SELECTOR),
        &props,
        DeviceInformationKind::AssociationEndpoint,
    )?;
    let state = Arc::new(Mutex::new(State::default()));

    let s = state.clone();
    watcher.Added(&TypedEventHandler::<DeviceWatcher, DeviceInformation>::new(move |_, info| {
        if let Some(info) = info.as_ref() {
            let props = info.Properties()?;
            let device = Device {
                name: info.Name()?.to_string(),
                connected: prop_bool(&props, CONNECTED).unwrap_or(false),
                container: prop_guid(&props, CONTAINER),
                audio: prop_u32(&props, MAJOR_CLASS) == Some(AUDIO),
            };
            s.lock().unwrap().devices.insert(info.Id()?.to_string(), device);
        }
        Ok(())
    }))?;

    // Without listening to removals too, Windows doesn't promise to report the
    // rest.
    let s = state.clone();
    watcher.Removed(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, gone| {
        if let Some(gone) = gone.as_ref() {
            s.lock().unwrap().devices.remove(&gone.Id()?.to_string());
        }
        Ok(())
    }))?;

    let s = state.clone();
    watcher.EnumerationCompleted(&TypedEventHandler::<DeviceWatcher, IInspectable>::new(move |_, _| {
        s.lock().unwrap().ready = true;
        Ok(())
    }))?;

    let s = state.clone();
    watcher.Updated(&TypedEventHandler::<DeviceWatcher, DeviceInformationUpdate>::new(move |_, update| {
        let Some(update) = update.as_ref() else { return Ok(()) };
        let Some(connected) = prop_bool(&update.Properties()?, CONNECTED) else { return Ok(()) };
        let mut state = s.lock().unwrap();
        let ready = state.ready;
        let Some(device) = state.devices.get_mut(&update.Id()?.to_string()) else { return Ok(()) };
        if device.connected == connected {
            return Ok(());
        }
        device.connected = connected;
        if ready && device.audio {
            let (name, container) = (device.name.clone(), device.container);
            let notices = notices.clone();
            // The battery takes a moment to appear after connecting.
            std::thread::spawn(move || {
                let battery = if connected { wait_for_battery(container) } else { None };
                notices.push(Notice::Device { name, connected, battery });
            });
        }
        Ok(())
    }))?;

    watcher.Start()?;
    Ok(BluetoothWatcher { watcher })
}

fn wait_for_battery(container: Option<GUID>) -> Option<u8> {
    let container = container?;
    for delay in [0u64, 1500, 2000] {
        std::thread::sleep(Duration::from_millis(delay));
        if let Some(level) = battery(container) {
            return Some(level);
        }
    }
    None
}

/// Battery (0–100) of some PnP node of the device's container.
fn battery(container: GUID) -> Option<u8> {
    let props = IIterable::<HSTRING>::try_from(vec![HSTRING::from(BATTERY)]).ok()?;
    let filter = HSTRING::from(format!("System.Devices.ContainerId:=\"{{{container:?}}}\""));
    let objects = PnpObject::FindAllAsyncAqsFilter(PnpObjectType::Device, &props, &filter).ok()?.get().ok()?;
    for object in objects {
        if let Some(level) = object.Properties().ok().and_then(|p| prop_u32(&p, BATTERY)) {
            return Some(level.min(100) as u8);
        }
    }
    None
}

fn prop(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<IPropertyValue> {
    let key = HSTRING::from(key);
    if !props.HasKey(&key).ok()? {
        return None;
    }
    props.Lookup(&key).ok()?.cast::<IPropertyValue>().ok()
}

fn prop_bool(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<bool> {
    prop(props, key)?.GetBoolean().ok()
}

fn prop_guid(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<GUID> {
    prop(props, key)?.GetGuid().ok()
}

fn prop_u32(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<u32> {
    let value = prop(props, key)?;
    match value.Type().ok()? {
        PropertyType::UInt8 => value.GetUInt8().ok().map(u32::from),
        PropertyType::UInt16 => value.GetUInt16().ok().map(u32::from),
        PropertyType::UInt32 => value.GetUInt32().ok(),
        PropertyType::Int32 => value.GetInt32().ok().map(|v| v.max(0) as u32),
        _ => None,
    }
}

/// Segoe Fluent battery icon for a level 0–100.
pub fn battery_glyph(level: u8) -> char {
    match level / 10 {
        10.. => '\u{E83F}',
        n => char::from_u32(0xE850 + n as u32).unwrap_or('\u{E83F}'),
    }
}

#[cfg(test)]
mod tests {
    use super::battery_glyph;

    #[test]
    fn battery_glyphs() {
        assert_eq!(battery_glyph(0), '\u{E850}');
        assert_eq!(battery_glyph(95), '\u{E859}');
        assert_eq!(battery_glyph(100), '\u{E83F}');
    }
}
