//! Lo que se le puede cambiar a cada monitor (brillo, contraste y entrada),
//! como filas para el buscador. Quien habla con ellos es `kyse_ui`.

use kyse_core::automations::input_name;
use kyse_ui::{glyph, MonitorInfo, MonitorSet, PickerItem, WhichMonitor};
use windows::Win32::Graphics::Gdi::HMONITOR;

const BRIGHTNESS: [u8; 5] = [10, 30, 50, 75, 100];
const CONTRAST: [u8; 3] = [40, 60, 75];

/// Un cambio posible, por el `id` de su fila.
pub type Change = (WhichMonitor, MonitorSet);

/// El nombre que les pone el fabricante, o "Monitor 2".
pub fn names(monitors: &[MonitorInfo]) -> Vec<String> {
    let screens = super::screens::list();
    let name = |(i, m): (usize, &MonitorInfo)| {
        let device = super::screens::device_of(HMONITOR(m.monitor as _));
        let known = screens.iter().find(|s| Some(&s.device) == device.as_ref()).map(|s| s.name.clone());
        known.filter(|n| !n.is_empty()).unwrap_or_else(|| tf!("Monitor {}", i + 1))
    };
    monitors.iter().enumerate().map(name).collect()
}

/// El monitor que se llama así (o cuyo nombre lo contiene).
pub fn find(name: &str) -> Option<isize> {
    use windows::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, HDC};
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, out: LPARAM) -> BOOL {
        (*(out.0 as *mut Vec<isize>)).push(monitor.0 as isize);
        true.into()
    }
    let wanted = kyse_ui::fold(name);
    let device = super::screens::list().into_iter().find(|s| kyse_ui::fold(&s.name).contains(&wanted))?.device;
    let mut all: Vec<isize> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&mut all as *mut _ as isize));
    }
    all.into_iter().find(|&m| super::screens::device_of(HMONITOR(m as _)).as_deref() == Some(&device))
}

pub fn rows(monitors: &[MonitorInfo], names: &[String]) -> (Vec<PickerItem>, Vec<Change>) {
    let mut items = Vec::new();
    let mut changes = Vec::new();
    let mut add = |icon, title: String, sub: String, change: Change| {
        items.push(PickerItem::new(icon, title, sub, changes.len() as u64));
        changes.push(change);
    };
    if monitors.iter().filter(|m| m.brightness.is_some()).count() > 1 {
        for v in BRIGHTNESS {
            add(glyph::BRIGHTNESS, tf!("Brillo al {v} %"), t!("Todos los monitores").to_string(), (WhichMonitor::All, MonitorSet::Brightness(v)));
        }
    }
    for (m, name) in monitors.iter().zip(names) {
        let which = WhichMonitor::One(m.monitor);
        // La que ya se ve no se ofrece. Algunos no dicen cuáles tienen.
        for &code in m.inputs.iter().filter(|&&c| Some(c) != m.input) {
            add(glyph::MONITOR, tf!("Pasar a {}", input_name(code)), name.clone(), (which, MonitorSet::Input(code)));
        }
        if let Some(now) = m.brightness {
            for v in BRIGHTNESS {
                add(glyph::BRIGHTNESS, tf!("Brillo al {v} %"), tf!("{name}, ahora al {now} %"), (which, MonitorSet::Brightness(v)));
            }
        }
        if let Some(now) = m.contrast {
            for v in CONTRAST {
                add(glyph::PICTURE, tf!("Contraste al {v} %"), tf!("{name}, ahora al {now} %"), (which, MonitorSet::Contrast(v)));
            }
        }
    }
    (items, changes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_its_change() {
        let one = MonitorInfo { monitor: 7, brightness: Some(40), contrast: None, inputs: vec![0x0F, 0x11], input: Some(0x0F) };
        let mute = MonitorInfo { monitor: 8, brightness: None, contrast: None, inputs: vec![], input: None };
        let (items, changes) = rows(&[one.clone(), mute], &["A".into(), "B".into()]);
        assert_eq!(items.len(), changes.len());
        assert_eq!(changes[0], (WhichMonitor::One(7), MonitorSet::Input(0x11)), "solo la entrada que no se ve ya");
        assert_eq!(items.len(), 1 + BRIGHTNESS.len());
        let (_, two) = rows(&[one.clone(), one], &["A".into(), "B".into()]);
        assert_eq!(two[0], (WhichMonitor::All, MonitorSet::Brightness(10)));
    }
}
