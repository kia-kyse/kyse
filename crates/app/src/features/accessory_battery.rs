//! Accessory battery: every two minutes it reads the level Windows knows for
//! each connected device (the PnP property `{104EA319-…} 2`, the one in
//! Settings › Bluetooth) and that of the ones with a receiver
//! (`wireless_battery`). The app alerts once when one drops below the
//! threshold, and the island shows them on its System page.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;

use windows::core::GUID;
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, SetupDiGetDevicePropertyW,
    DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::{DEVPROPKEY, DEVPROPTYPE, DEVPROP_TYPE_BYTE, DEVPROP_TYPE_STRING};
use windows::Win32::Foundation::{LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;

const BATTERY: DEVPROPKEY =
    DEVPROPKEY { fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5), pid: 2 };
const FRIENDLY_NAME: DEVPROPKEY =
    DEVPROPKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
const DEVICE_NAME: DEVPROPKEY =
    DEVPROPKEY { fmtid: GUID::from_u128(0xb725f130_47ef_101a_a5f1_02608c9eebac), pid: 10 };
const EVERY: Duration = Duration::from_secs(120);
/// Names of the profile nodes that aren't wanted ("… Hands-Free AG").
const SUFFIXES: [&str; 5] = [" Hands-Free AG", " Hands-Free", " Avrcp Transport", " Stereo", " A2DP SNK"];

/// Watcher thread. `enabled` can be switched off and on while it runs.
pub fn spawn(tx: Sender<Vec<(String, u8)>>, main_thread: u32, wake: u32, enabled: Arc<AtomicBool>) {
    let spawned = std::thread::Builder::new().name("battery".into()).spawn(move || {
        // A little after startup, so as not to compete with it.
        std::thread::sleep(Duration::from_secs(20));
        let mut wireless = super::wireless_battery::Reader::default();
        loop {
            if enabled.load(Ordering::Relaxed) {
                let mut found = levels();
                for (name, level) in wireless.read() {
                    if !found.iter().any(|(n, _)| *n == name) {
                        found.push((name, level));
                    }
                }
                if tx.send(found).is_err() {
                    return;
                }
                unsafe {
                    let _ = PostThreadMessageW(main_thread, wake, WPARAM(0), LPARAM(0));
                }
            }
            std::thread::sleep(EVERY);
        }
    });
    if let Err(err) = spawned {
        tracing::warn!("couldn't start the battery thread: {err}");
    }
}

/// (name, level 0–100) of each present device that reports its battery.
pub fn levels() -> Vec<(String, u8)> {
    let mut found: Vec<(String, u8)> = Vec::new();
    unsafe {
        let Ok(devices) = SetupDiGetClassDevsW(None, None, None, DIGCF_PRESENT | DIGCF_ALLCLASSES) else {
            return found;
        };
        let mut index = 0;
        loop {
            let mut data = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(devices, index, &mut data).is_err() {
                break;
            }
            index += 1;
            let mut kind = DEVPROPTYPE::default();
            let mut level = [0u8; 1];
            let ok = SetupDiGetDevicePropertyW(devices, &data, &BATTERY, &mut kind, Some(&mut level), None, 0).is_ok();
            if !ok || kind != DEVPROP_TYPE_BYTE {
                continue;
            }
            let name = string_prop(devices, &data, &FRIENDLY_NAME)
                .or_else(|| string_prop(devices, &data, &DEVICE_NAME))
                .unwrap_or_else(|| t!("Accessory").into());
            let name = SUFFIXES.iter().fold(name, |n, s| n.strip_suffix(s).map(str::to_string).unwrap_or(n));
            // One device has several nodes: one per name.
            if !found.iter().any(|(n, _)| *n == name) {
                found.push((name, level[0].min(100)));
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(devices);
    }
    found
}

pub(super) unsafe fn string_prop(
    devices: windows::Win32::Devices::DeviceAndDriverInstallation::HDEVINFO,
    data: &SP_DEVINFO_DATA,
    key: &DEVPROPKEY,
) -> Option<String> {
    let mut kind = DEVPROPTYPE::default();
    let mut buf = [0u8; 512];
    SetupDiGetDevicePropertyW(devices, data, key, &mut kind, Some(&mut buf), None, 0).ok()?;
    if kind != DEVPROP_TYPE_STRING {
        return None;
    }
    let wide: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|&u| u != 0).collect();
    let text = String::from_utf16_lossy(&wide).trim().to_string();
    (!text.is_empty()).then_some(text)
}
