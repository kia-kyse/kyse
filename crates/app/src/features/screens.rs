//! The connected displays, with an identifier that doesn't change when they are
//! unplugged and the name the manufacturer gives them.

use windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig, DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
    DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME, DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_MODE_INFO, DISPLAYCONFIG_PATH_INFO,
    DISPLAYCONFIG_SOURCE_DEVICE_NAME, DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW};

#[derive(Debug, Clone, PartialEq)]
pub struct Screen {
    /// `\\\\.\\DISPLAY1`: valid while the displays don't change.
    pub device: String,
    pub id: String,
    pub name: String,
}

/// The ones there are now. It takes a few milliseconds.
pub fn list() -> Vec<Screen> {
    unsafe { query() }.unwrap_or_default()
}

unsafe fn query() -> Option<Vec<Screen>> {
    let (mut paths, mut modes) = (0u32, 0u32);
    GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut paths, &mut modes).ok().ok()?;
    let mut path_list = vec![DISPLAYCONFIG_PATH_INFO::default(); paths as usize];
    let mut mode_list = vec![DISPLAYCONFIG_MODE_INFO::default(); modes as usize];
    QueryDisplayConfig(QDC_ONLY_ACTIVE_PATHS, &mut paths, path_list.as_mut_ptr(), &mut modes, mode_list.as_mut_ptr(), None).ok().ok()?;
    let mut out: Vec<Screen> = Vec::new();
    for path in path_list.iter().take(paths as usize) {
        let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
                adapterId: path.sourceInfo.adapterId,
                id: path.sourceInfo.id,
            },
            ..Default::default()
        };
        let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
            header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
                r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
                size: std::mem::size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
                adapterId: path.targetInfo.adapterId,
                id: path.targetInfo.id,
            },
            ..Default::default()
        };
        if DisplayConfigGetDeviceInfo(&mut source.header) != 0 || DisplayConfigGetDeviceInfo(&mut target.header) != 0 {
            continue;
        }
        let device = text(&source.viewGdiDeviceName);
        // Duplicated: it is a single desktop, even if it shows on two displays.
        if !out.iter().any(|s| s.device == device) {
            out.push(Screen { device, id: text(&target.monitorDevicePath), name: text(&target.monitorFriendlyDeviceName) });
        }
    }
    out.sort_by(|a, b| a.device.cmp(&b.device));
    Some(out)
}

/// The monitors, from left to right.
pub fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, rect: *mut RECT, list: LPARAM) -> BOOL {
        (*(list.0 as *mut Vec<(i32, i32, HMONITOR)>)).push(((*rect).left, (*rect).top, monitor));
        true.into()
    }
    let mut list: Vec<(i32, i32, HMONITOR)> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|&(x, y, _)| (x, y));
    list.into_iter().map(|(_, _, monitor)| monitor).collect()
}

/// The monitor with that identifier, if it is connected.
pub fn monitor_of(id: &str) -> Option<HMONITOR> {
    let device = list().into_iter().find(|s| s.id.eq_ignore_ascii_case(id))?.device;
    monitors().into_iter().find(|&m| device_of(m).as_ref() == Some(&device))
}

/// The device name (`\\\\.\\DISPLAY1`) of a monitor.
pub fn device_of(monitor: HMONITOR) -> Option<String> {
    let mut info = MONITORINFOEXW { monitorInfo: MONITORINFO { cbSize: std::mem::size_of::<MONITORINFOEXW>() as u32, ..Default::default() }, ..Default::default() };
    unsafe { GetMonitorInfoW(monitor, &mut info as *mut _ as *mut MONITORINFO) }.as_bool().then(|| text(&info.szDevice))
}

/// The main display's.
pub fn main_device() -> Option<String> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
    device_of(unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) })
}

fn text(wide: &[u16]) -> String {
    String::from_utf16_lossy(&wide[..wide.iter().position(|&c| c == 0).unwrap_or(wide.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_main_screen_is_in_the_list() {
        let device = main_device().unwrap();
        let list = list();
        // In a remote session or without a display there is nothing to list.
        if !list.is_empty() {
            assert!(list.iter().any(|s| s.device == device && !s.id.is_empty()), "{device}: {list:?}");
        }
    }
}
