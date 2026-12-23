//! Eject a USB disk or drive and, if Windows won't allow it, say which program
//! keeps it busy: Windows writes it in its event log.

use std::path::PathBuf;
use std::time::Duration;

use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_Parent, CM_Request_Device_EjectW, SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, CR_SUCCESS, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, PNP_VETO_TYPE, SP_DEVICE_INTERFACE_DATA,
    SP_DEVICE_INTERFACE_DETAIL_DATA_W, SP_DEVINFO_DATA,
};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetVolumeInformationW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::EventLog::{EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath, EvtQueryReverseDirection, EvtRender, EvtRenderEventXml, EVT_HANDLE};
use windows::Win32::System::Ioctl::{GUID_DEVINTERFACE_DISK, IOCTL_STORAGE_GET_DEVICE_NUMBER, STORAGE_DEVICE_NUMBER};
use windows::Win32::System::IO::DeviceIoControl;

use super::file_locks::{self, Locker};

/// A USB disk, with all its letters.
#[derive(Debug, Clone, PartialEq)]
pub struct Drive {
    number: u32,
    pub letters: Vec<char>,
    /// "KINGSTON (E:)"
    pub name: String,
}

pub enum Outcome {
    /// It can be unplugged now.
    Done,
    /// These programs are using it.
    Busy(Vec<Locker>),
    /// There is a File Explorer window open on it.
    Explorer,
    /// Windows won't allow it and doesn't say who.
    Refused,
}

fn number_of(path: &HSTRING) -> Option<u32> {
    unsafe {
        let disk = CreateFileW(PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let mut out = STORAGE_DEVICE_NUMBER::default();
        let mut read = 0;
        let ok = DeviceIoControl(
            disk,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(&mut out as *mut _ as *mut _),
            std::mem::size_of_val(&out) as u32,
            Some(&mut read),
            None,
        );
        let _ = CloseHandle(disk);
        ok.ok()?;
        Some(out.DeviceNumber)
    }
}

fn label(letter: char) -> String {
    let mut name = [0u16; 64];
    let _ = unsafe { GetVolumeInformationW(&HSTRING::from(format!("{letter}:\\")), Some(&mut name), None, None, None, None) };
    let len = name.iter().position(|&c| c == 0).unwrap_or(0);
    String::from_utf16_lossy(&name[..len])
}

/// The USB disks there are now.
pub fn list() -> Vec<Drive> {
    let mut drives: Vec<Drive> = Vec::new();
    for letter in super::usb::disk_letters() {
        let Some(number) = number_of(&HSTRING::from(format!(r"\\.\{letter}:"))) else { continue };
        let name = match label(letter) {
            l if l.is_empty() => tf!("Disco USB ({letter}:)"),
            l => format!("{l} ({letter}:)"),
        };
        match drives.iter_mut().find(|d| d.number == number) {
            Some(d) => {
                d.letters.push(letter);
                d.name = format!("{}, {name}", d.name);
            }
            None => drives.push(Drive { number, letters: vec![letter], name }),
        }
    }
    drives
}

/// The USB device that disk hangs from.
fn device(number: u32) -> Option<u32> {
    unsafe {
        let set = SetupDiGetClassDevsW(Some(&GUID_DEVINTERFACE_DISK), None, None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE).ok()?;
        let mut found = None;
        for index in 0.. {
            let mut interface = SP_DEVICE_INTERFACE_DATA { cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
            if SetupDiEnumDeviceInterfaces(set, None, &GUID_DEVINTERFACE_DISK, index, &mut interface).is_err() {
                break;
            }
            // The path comes after the header, in the same block (aligned to 8).
            let mut block = [0u64; 256];
            let detail = block.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            let mut info = SP_DEVINFO_DATA { cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32, ..Default::default() };
            if SetupDiGetDeviceInterfaceDetailW(set, &interface, Some(detail), std::mem::size_of_val(&block) as u32, None, Some(&mut info)).is_err() {
                continue;
            }
            let path = PCWSTR(std::ptr::addr_of!((*detail).DevicePath).cast());
            if path.to_hstring().is_ok_and(|p| number_of(&p) == Some(number)) {
                let mut parent = 0;
                found = (CM_Get_Parent(&mut parent, info.DevInst, 0) == CR_SUCCESS).then_some(parent);
                break;
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
        found
    }
}

/// Ejects it. It can take a few seconds: better on another thread.
pub fn eject(drive: &Drive) -> Outcome {
    // It may have changed since the list was shown: it has to still be a USB one.
    if !list().contains(drive) {
        return Outcome::Refused;
    }
    let Some(device) = device(drive.number) else { return Outcome::Refused };
    for attempt in 0..3 {
        let mut veto = PNP_VETO_TYPE::default();
        let mut name = [0u16; 260];
        let result = unsafe { CM_Request_Device_EjectW(device, Some(&mut veto), Some(&mut name), 0) };
        if result == CR_SUCCESS && veto == PNP_VETO_TYPE::default() {
            return Outcome::Done;
        }
        tracing::info!("expulsar {}: intento {attempt}, {result:?}, veto {veto:?}", drive.name);
        // An antivirus or the index usually lets go of it right away.
        std::thread::sleep(Duration::from_millis(600));
    }
    let mut busy = blamed();
    let roots: Vec<PathBuf> = drive.letters.iter().map(|l| PathBuf::from(format!("{l}:\\"))).collect();
    for locker in file_locks::who_uses(&roots).unwrap_or_default() {
        if !busy.iter().any(|b| b.pid == locker.pid) {
            busy.push(locker);
        }
    }
    let exe = |l: &Locker| super::processes::exe_name(l.pid).unwrap_or_else(|| l.name.clone());
    let explorer = busy.iter().any(|l| is_explorer(&exe(l)));
    busy.retain(|l| !is_explorer(&exe(l)) && !super::processes::protected(&exe(l)) && l.pid > 4);
    match (busy.is_empty(), explorer) {
        (false, _) => Outcome::Busy(busy),
        (true, true) => Outcome::Explorer,
        (true, false) => Outcome::Refused,
    }
}

/// Force-closing it takes the taskbar away: it is never offered. By its file,
/// since the name it shows changes with the Windows language.
fn is_explorer(exe: &str) -> bool {
    exe.eq_ignore_ascii_case("explorer.exe")
}

/// Who Windows blames at the last moment (Kernel-PnP event 225).
fn blamed() -> Vec<Locker> {
    let query = w!("*[System[Provider[@Name='Microsoft-Windows-Kernel-PnP'] and EventID=225 and TimeCreated[timediff(@SystemTime) <= 15000]]]");
    let mut out: Vec<Locker> = Vec::new();
    unsafe {
        let Ok(results) = EvtQuery(None, w!("System"), query, EvtQueryChannelPath.0 | EvtQueryReverseDirection.0) else { return out };
        loop {
            let mut events = [0isize; 8];
            let mut count = 0;
            if EvtNext(results, &mut events, 1000, 0, &mut count).is_err() {
                break;
            }
            for &event in &events[..count as usize] {
                let event = EVT_HANDLE(event);
                if let Some(locker) = xml(event).as_deref().and_then(culprit) {
                    if !out.iter().any(|l| l.pid == locker.pid) {
                        out.push(locker);
                    }
                }
                let _ = EvtClose(event);
            }
        }
        let _ = EvtClose(results);
    }
    out
}

unsafe fn xml(event: EVT_HANDLE) -> Option<String> {
    let mut text = vec![0u16; 16 * 1024];
    let (mut used, mut properties) = (0, 0);
    EvtRender(None, event, EvtRenderEventXml.0, (text.len() * 2) as u32, Some(text.as_mut_ptr().cast()), &mut used, &mut properties).ok()?;
    Some(String::from_utf16_lossy(&text[..(used as usize / 2).min(text.len())]).trim_end_matches('\0').to_string())
}

fn culprit(xml: &str) -> Option<Locker> {
    let data = |name: &str| {
        let rest = ['\'', '"'].into_iter().find_map(|q| xml.split_once(&format!("Name={q}{name}{q}>")))?.1;
        Some(rest.split('<').next()?.replace("&amp;", "&").trim().to_string())
    };
    let path = data("ProcessName")?;
    let name = path.rsplit('\\').next().filter(|n| !n.is_empty())?.to_string();
    Some(Locker { pid: data("ProcessId")?.parse().ok()?, name, service: false })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_who_windows_blames() {
        let xml = r"<Event><EventData><Data Name='ProcessId'>4321</Data><Data Name='ProcessNameLength'>9</Data><Data Name='ProcessName'>\Device\HarddiskVolume3\A&amp;B\vlc.exe</Data></EventData></Event>";
        let l = culprit(xml).unwrap();
        assert_eq!((l.pid, l.name.as_str()), (4321, "vlc.exe"));
        assert!(culprit("<Event/>").is_none());
        assert!(is_explorer("Explorer.EXE"));
    }

    /// It only looks: finding the system disk tests the path without ejecting
    /// anything.
    #[test]
    fn finds_the_device_behind_a_letter() {
        let number = number_of(&HSTRING::from(r"\\.\C:")).unwrap();
        assert!(device(number).is_some());
        assert!(list().iter().all(|d| !d.letters.contains(&'C')));
        let _ = blamed();
    }
}
