//! Battery of what isn't on Bluetooth and Windows can't read:
//!
//! - Logitech mice, keyboards and headsets with a USB receiver, asking over
//!   HID++ (the brand's protocol, documented by the brand itself).
//! - Xbox controllers, over XInput (it only gives four levels).
//! - PlayStation controllers, when some game has them in full mode.
//!
//! A sleeping device doesn't answer: the last thing it said is remembered.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE,
    DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows::Win32::Devices::HumanInterfaceDevice::{
    HidD_FreePreparsedData, HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps, HIDP_CAPS, HIDP_STATUS_SUCCESS, PHIDP_PREPARSED_DATA,
};
use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{CreateFileW, ReadFile, WriteFile, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::Input::XboxController::{
    XInputGetBatteryInformation, BATTERY_DEVTYPE_GAMEPAD, XINPUT_BATTERY_INFORMATION, BATTERY_TYPE_ALKALINE, BATTERY_TYPE_NIMH,
};

/// How long each device is given to answer.
const PATIENCE: Duration = Duration::from_millis(220);
/// The receiver speaks for up to six; a direct device is 0xFF.
const PAIRED: std::ops::RangeInclusive<u8> = 1..=6;
const DIRECT: u8 = 0xFF;
/// HID++ long report, and the mark our questions carry.
const LONG: u8 = 0x11;
const OURS: u8 = 0x0B;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Meter {
    /// 0x1004: percentage (or four levels).
    Unified,
    /// 0x1000: percentage in steps.
    Status,
    /// 0x1001: millivolts.
    Voltage,
}

struct Known {
    name: String,
    meter: Meter,
    /// Where that device has the battery feature.
    index: u8,
    level: Option<u8>,
}

#[derive(Default)]
pub struct Reader {
    /// By receiver and number.
    known: HashMap<(String, u8), Known>,
}

impl Reader {
    /// (name, level) of whatever there is now. It takes up to a couple of seconds.
    pub fn read(&mut self) -> Vec<(String, u8)> {
        let paths = hid_paths();
        let logitech: Vec<String> = paths.iter().filter(|p| vendor(p, "046d")).cloned().collect();
        self.known.retain(|(path, _), _| logitech.contains(path));
        for path in logitech {
            self.ask_logitech(&path);
        }
        let mut out: Vec<(String, u8)> = self.known.values().filter_map(|k| Some((k.name.clone(), k.level?))).collect();
        out.sort();
        out.extend(xbox());
        out.extend(paths.iter().filter(|p| vendor(p, "054c")).filter_map(|p| playstation(p)));
        out
    }

    fn ask_logitech(&mut self, path: &str) {
        let Some(device) = Hid::open(path) else { return };
        let numbers: Vec<u8> = match (device.usage_page, device.usage) {
            (0xFF00, 2) => PAIRED.collect(),
            (0xFF43, 0x0202) => vec![DIRECT],
            _ => return,
        };
        for number in numbers {
            let key = (path.to_string(), number);
            if !self.known.contains_key(&key) {
                let found = [(0x1004, Meter::Unified), (0x1000, Meter::Status), (0x1001, Meter::Voltage)]
                    .into_iter()
                    .try_fold(None, |none: Option<(u8, Meter)>, (feature, meter)| {
                        if none.is_some() {
                            return Some(none);
                        }
                        // No answer: nobody is there (or it is asleep). With a 0: it doesn't have
                        // it.
                        let reply = device.ask(number, 0, 0, &(feature as u16).to_be_bytes())?;
                        Some((reply[0] != 0).then_some((reply[0], meter)))
                    })
                    .flatten();
                let Some((index, meter)) = found else { continue };
                let name = name_of(&device, number).unwrap_or_else(|| "Logitech".into());
                self.known.insert(key.clone(), Known { name, meter, index, level: None });
            }
            if let Some(known) = self.known.get_mut(&key) {
                let function = if known.meter == Meter::Unified { 1 } else { 0 };
                if let Some(level) = device.ask(number, known.index, function, &[]).and_then(|r| level(known.meter, &r)) {
                    known.level = Some(level);
                }
            }
        }
    }
}

/// The name it has recorded (feature 0x0005).
fn name_of(device: &Hid, number: u8) -> Option<String> {
    let index = device.ask(number, 0, 0, &[0x00, 0x05])?[0];
    if index == 0 {
        return None;
    }
    let len = usize::from(device.ask(number, index, 0, &[])?[0]).min(48);
    let mut name = Vec::new();
    while name.len() < len {
        let part = device.ask(number, index, 1, &[name.len() as u8])?;
        name.extend(part.iter().take(len - name.len()));
    }
    let name: String = String::from_utf8_lossy(&name).chars().filter(|c| !c.is_control()).collect();
    let name = name.trim().to_string();
    (!name.is_empty()).then_some(name)
}

/// From a device's answer to a percentage.
fn level(meter: Meter, r: &[u8]) -> Option<u8> {
    match meter {
        Meter::Unified if r[0] > 0 => Some(r[0].min(100)),
        // Without a percentage: full, good, low or critical.
        Meter::Unified => [(8, 95), (4, 60), (2, 20), (1, 5)].into_iter().find(|(bit, _)| r[1] & bit != 0).map(|(_, v)| v),
        Meter::Status => (r[0] > 0).then(|| r[0].min(100)),
        Meter::Voltage => {
            let mv = u16::from_be_bytes([r[0], r[1]]);
            (3000..=4600).contains(&mv).then(|| from_voltage(mv))
        }
    }
}

/// Discharge curve of a lithium cell, in pieces.
fn from_voltage(mv: u16) -> u8 {
    const CURVE: [(u16, u8); 9] = [(3500, 0), (3610, 5), (3680, 10), (3740, 20), (3800, 40), (3870, 55), (3970, 75), (4080, 90), (4180, 100)];
    let above = CURVE.iter().position(|&(v, _)| mv < v).unwrap_or(CURVE.len());
    match above {
        0 => 0,
        n if n == CURVE.len() => 100,
        n => {
            let ((v0, p0), (v1, p1)) = (CURVE[n - 1], CURVE[n]);
            p0 + (u32::from(p1 - p0) * u32::from(mv - v0) / u32::from(v1 - v0)) as u8
        }
    }
}

fn xbox() -> Vec<(String, u8)> {
    (0..4)
        .filter_map(|i| {
            let mut info = XINPUT_BATTERY_INFORMATION::default();
            if unsafe { XInputGetBatteryInformation(i, BATTERY_DEVTYPE_GAMEPAD, &mut info) } != 0 {
                return None;
            }
            // Wired, or no controller: no level is of use.
            if info.BatteryType != BATTERY_TYPE_ALKALINE && info.BatteryType != BATTERY_TYPE_NIMH {
                return None;
            }
            let level = [5, 30, 65, 100][usize::from(info.BatteryLevel.0).min(3)];
            Some((if i == 0 { t!("Xbox controller").into() } else { tf!("Xbox controller {}", i + 1) }, level))
        })
        .collect()
}

fn playstation(path: &str) -> Option<(String, u8)> {
    let device = Hid::open(path)?;
    if (device.usage_page, device.usage) != (1, 5) {
        return None;
    }
    let mut report = vec![0u8; usize::from(device.input_len).max(78)];
    device.read(&mut report, PATIENCE)?;
    playstation_level(&report, path.contains("0ce6") || path.contains("0df2")).map(|level| (t!("PlayStation controller").into(), level))
}

/// Where the battery is in each report; the simple Bluetooth mode doesn't have
/// it.
fn playstation_level(report: &[u8], dualsense: bool) -> Option<u8> {
    let at = match (dualsense, report[0], report.len()) {
        (true, 0x31, 78..) => 54,
        (false, 0x11, 78..) => 32,
        _ => return None,
    };
    let steps = u32::from(report[at] & 0x0F);
    Some(((steps * if dualsense { 10 } else { 12 }) + 5).min(100) as u8)
}

/// Is it this brand? Over USB it is `vid_046d` and over Bluetooth
/// `vid&0002046d`.
fn vendor(path: &str, id: &str) -> bool {
    path.find("vid").is_some_and(|i| path[i..].chars().take(12).collect::<String>().contains(id))
}

/// The paths of everything that speaks HID, in lower case.
fn hid_paths() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(list) = SetupDiGetClassDevsW(Some(&guid), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE) else { return out };
        for index in 0.. {
            let mut data = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(list, None, &guid, index, &mut data).is_err() {
                break;
            }
            // The end of the structure is the path: in 4-byte steps, aligned.
            let mut buf = vec![0u32; 512];
            let detail = buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(list, &data, Some(detail), (buf.len() * 4) as u32, None, None).is_ok() {
                let path = PCWSTR(std::ptr::addr_of!((*detail).DevicePath) as *const u16);
                out.extend(path.to_string().map(|p| p.to_lowercase()));
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(list);
    }
    out
}

struct Hid {
    file: HANDLE,
    event: HANDLE,
    usage_page: u16,
    usage: u16,
    input_len: u16,
}

impl Drop for Hid {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.file);
            let _ = CloseHandle(self.event);
        }
    }
}

impl Hid {
    fn open(path: &str) -> Option<Self> {
        unsafe {
            let access = GENERIC_READ.0 | GENERIC_WRITE.0;
            let file = CreateFileW(&HSTRING::from(path), access, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).ok()?;
            let Ok(event) = CreateEventW(None, true, false, None) else {
                let _ = CloseHandle(file);
                return None;
            };
            let mut hid = Self { file, event, usage_page: 0, usage: 0, input_len: 0 };
            let mut data = PHIDP_PREPARSED_DATA::default();
            if !HidD_GetPreparsedData(file, &mut data).as_bool() {
                return None;
            }
            let mut caps = HIDP_CAPS::default();
            let ok = HidP_GetCaps(data, &mut caps) == HIDP_STATUS_SUCCESS;
            HidD_FreePreparsedData(data);
            (hid.usage_page, hid.usage, hid.input_len) = (caps.UsagePage, caps.Usage, caps.InputReportByteLength);
            ok.then_some(hid)
        }
    }

    /// Waits for what was started to end (or cancels it). Bytes transferred.
    unsafe fn finish(&self, work: &mut OVERLAPPED, limit: Duration) -> Option<usize> {
        if WaitForSingleObject(self.event, limit.as_millis() as u32) != WAIT_OBJECT_0 {
            let _ = CancelIoEx(self.file, Some(work));
        }
        // Until it really ends, Windows can write to `work`.
        let mut done = 0;
        GetOverlappedResult(self.file, work, &mut done, true).ok()?;
        Some(done as usize)
    }

    fn read(&self, buf: &mut [u8], limit: Duration) -> Option<usize> {
        unsafe {
            let _ = ResetEvent(self.event);
            let mut work = OVERLAPPED { hEvent: self.event, ..Default::default() };
            let started = ReadFile(self.file, Some(buf), None, Some(&mut work));
            if started.is_err_and(|e| e.code() != windows::Win32::Foundation::ERROR_IO_PENDING.to_hresult()) {
                return None;
            }
            self.finish(&mut work, limit)
        }
    }

    fn write(&self, buf: &[u8]) -> Option<usize> {
        unsafe {
            let _ = ResetEvent(self.event);
            let mut work = OVERLAPPED { hEvent: self.event, ..Default::default() };
            let started = WriteFile(self.file, Some(buf), None, Some(&mut work));
            if started.is_err_and(|e| e.code() != windows::Win32::Foundation::ERROR_IO_PENDING.to_hresult()) {
                return None;
            }
            self.finish(&mut work, PATIENCE)
        }
    }

    /// A HID++ 2.0 question. The 16 bytes of the answer.
    fn ask(&self, number: u8, index: u8, function: u8, params: &[u8]) -> Option<[u8; 16]> {
        let mut request = [0u8; 20];
        request[..4].copy_from_slice(&[LONG, number, index, function << 4 | OURS]);
        request[4..4 + params.len()].copy_from_slice(params);
        self.write(&request)?;
        let end = Instant::now() + PATIENCE;
        let mut buf = vec![0u8; usize::from(self.input_len).max(20)];
        // What other programs ask comes through the same place.
        while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
            self.read(&mut buf, left)?;
            if buf[..4] == request[..4] {
                return buf[4..20].try_into().ok();
            }
            // 0xFF instead of the feature: an error for our question.
            if buf[1] == number && buf[2] == 0xFF && buf[3] == index && buf[4] == request[3] {
                return None;
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_become_percentages() {
        assert_eq!(level(Meter::Unified, &[73, 4, 0]), Some(73));
        assert_eq!(level(Meter::Unified, &[0, 2, 0]), Some(20));
        assert_eq!(level(Meter::Unified, &[0, 0, 0]), None);
        assert_eq!(level(Meter::Status, &[50, 30, 0]), Some(50));
        assert_eq!(level(Meter::Status, &[0, 0, 0]), None, "charging: it doesn't know");
        assert_eq!(level(Meter::Voltage, &4180u16.to_be_bytes()), Some(100));
        assert_eq!(level(Meter::Voltage, &3400u16.to_be_bytes()), Some(0));
        assert_eq!(level(Meter::Voltage, &[0, 0]), None);
        let steps: Vec<u8> = (3500..4200).map(from_voltage).collect();
        assert!(steps.windows(2).all(|w| w[0] <= w[1]));
    }

    #[test]
    fn playstation_reports() {
        let mut report = vec![0u8; 78];
        (report[0], report[54], report[32]) = (0x31, 0x07, 0x05);
        assert_eq!(playstation_level(&report, true), Some(75));
        report[0] = 0x11;
        assert_eq!(playstation_level(&report, false), Some(65));
        report[0] = 0x01;
        assert_eq!(playstation_level(&report, true), None, "the simple mode doesn't have it");
    }

    #[test]
    fn brands_come_from_the_path() {
        assert!(vendor(r"\\?\hid#vid_046d&pid_c547&mi_02&col02#8&1", "046d"));
        assert!(vendor(r"\\?\hid#{00001812-0000-1000-8000-00805f9b34fb}_dev_vid&02046d_pid&b034", "046d"));
        assert!(!vendor(r"\\?\hid#vid_1532&pid_046d&mi_02", "046d"));
    }

    /// With whatever is plugged in: it doesn't hang.
    #[test]
    fn reading_this_pc_ends() {
        let start = Instant::now();
        let levels = Reader::default().read();
        println!("{} devices in {:?}", levels.len(), start.elapsed());
        assert!(levels.iter().all(|(n, l)| !n.is_empty() && *l <= 100));
        assert!(start.elapsed() < Duration::from_secs(20));
    }
}
