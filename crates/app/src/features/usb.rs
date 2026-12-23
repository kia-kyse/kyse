//! What is connected over USB: the name of each device and whether there is a
//! disk. It only looks again when something changes.

use windows::core::{w, GUID, HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Device_ID_List_SizeW, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW, CM_GETIDLIST_FILTER_ENUMERATOR,
    CM_GETIDLIST_FILTER_PRESENT, CR_SUCCESS, DIGCF_ALLCLASSES, DIGCF_PRESENT, SP_DEVINFO_DATA,
};
use windows::Win32::Devices::Properties::DEVPROPKEY;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY,
};
use windows::Win32::System::IO::DeviceIoControl;

use super::accessory_battery::string_prop;

/// The name the device itself gives ("DataTraveler 3.0"), the same in every
/// Windows language.
const REPORTED_NAME: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x540b947e_8b40_45bc_a8a2_6a0b894cbda2), pid: 4 };
const FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
const DRIVE_REMOVABLE: u32 = 2;
const DRIVE_FIXED: u32 = 3;
/// `STORAGE_BUS_TYPE::BusTypeUsb`.
const BUS_USB: i32 = 7;
/// A card in a reader changes neither the letters nor the devices.
const RECHECK: u32 = 5;

#[derive(Default)]
pub struct Usb {
    /// Drive letters and size of the device list: if they don't change, nothing
    /// changed.
    key: Option<(u32, u32)>,
    asked: u32,
    names: Vec<String>,
    disk: bool,
}

impl Usb {
    /// The names in lower case and whether there is a disk or a drive with
    /// something in it.
    pub fn now(&mut self) -> (Vec<String>, bool) {
        let key = (unsafe { GetLogicalDrives() }, list_size());
        let changed = self.key.replace(key) != Some(key);
        if changed {
            self.names = devices().into_iter().map(|n| n.to_lowercase()).collect();
        }
        self.asked = self.asked.wrapping_add(1);
        if changed || self.asked.is_multiple_of(RECHECK) {
            self.disk = letters(key.0).any(is_usb_disk);
        }
        (self.names.clone(), self.disk)
    }
}

/// The letters of the USB disks there are.
pub fn disk_letters() -> Vec<char> {
    letters(unsafe { GetLogicalDrives() }).filter(|l| is_usb_disk(*l)).collect()
}

fn letters(mask: u32) -> impl Iterator<Item = char> {
    ('A'..='Z').enumerate().filter(move |(i, _)| mask & (1 << i) != 0).map(|(_, c)| c)
}

fn list_size() -> u32 {
    let mut len = 0u32;
    let flags = CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT;
    match unsafe { CM_Get_Device_ID_List_SizeW(&mut len, w!("USB"), flags) } {
        CR_SUCCESS => len,
        _ => 0,
    }
}

/// The connected devices, without hubs or names that say nothing.
pub fn devices() -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    unsafe {
        let Ok(set) = SetupDiGetClassDevsW(None, w!("USB"), None, DIGCF_PRESENT | DIGCF_ALLCLASSES) else { return names };
        for index in 0.. {
            let mut data = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInfo(set, index, &mut data).is_err() {
                break;
            }
            let name = string_prop(set, &data, &REPORTED_NAME).or_else(|| string_prop(set, &data, &FRIENDLY_NAME));
            let Some(name) = name.map(|n| n.trim().to_string()).filter(|n| telling(n)) else { continue };
            if !names.contains(&name) {
                names.push(name);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    names.sort_by_key(|n| n.to_lowercase());
    names
}

/// "USB Hub" or "Composite Device" don't help to choose.
fn telling(name: &str) -> bool {
    let n = name.to_lowercase();
    n.chars().filter(|c| c.is_alphabetic()).count() > 2 && !["hub", "composite", "root", "billboard"].iter().any(|w| n.contains(w))
}

fn is_usb_disk(letter: char) -> bool {
    let root = HSTRING::from(format!("{letter}:\\"));
    if !matches!(unsafe { GetDriveTypeW(&root) }, DRIVE_REMOVABLE | DRIVE_FIXED) || bus(letter) != Some(BUS_USB) {
        return false;
    }
    // An empty card reader has a letter too.
    unsafe { GetVolumeInformationW(&root, None, None, None, None, None) }.is_ok()
}

fn bus(letter: char) -> Option<i32> {
    let path = HSTRING::from(format!(r"\\.\{letter}:"));
    unsafe {
        // Without asking for access: it doesn't need administrator or wake the disk.
        let disk = CreateFileW(PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceProperty, QueryType: PropertyStandardQuery, ..Default::default() };
        let mut out = [0u64; 128];
        let mut read = 0u32;
        let ok = DeviceIoControl(
            disk,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&query as *const _ as *const _),
            std::mem::size_of_val(&query) as u32,
            Some(out.as_mut_ptr() as *mut _),
            std::mem::size_of_val(&out) as u32,
            Some(&mut read),
            None,
        );
        let _ = CloseHandle(disk);
        ok.ok()?;
        (read as usize >= std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>()).then(|| (*(out.as_ptr() as *const STORAGE_DEVICE_DESCRIPTOR)).BusType.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hubs_are_not_offered() {
        assert!(telling("DataTraveler 3.0") && telling("Logitech G502"));
        assert!(!telling("USB2.0 Hub") && !telling("USB Composite Device") && !telling("0x1"));
    }

    #[test]
    fn reads_this_pc() {
        let mut usb = Usb::default();
        let (names, disk) = usb.now();
        assert_eq!(usb.now(), (names.clone(), disk));
        assert!(names.iter().all(|n| *n == n.to_lowercase()));
        // The system disk isn't on USB.
        assert_ne!(bus('C'), None);
        assert!(!is_usb_disk('C'));
    }
}
