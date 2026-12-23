//! Shortcut cheat sheet for the app in front: the known ones for the most
//! common apps or, if not, the ones the window's menu shows; and the Windows
//! ones.

use kyse_core::i18n::tr;
use kyse_core::shortcut_sheets::{for_app, from_menu_item, keys, Group, WINDOWS};
use kyse_ui::{SheetGroup, SheetView};
use windows::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetForegroundWindow, GetMenu, GetMenuItemCount, GetMenuStringW, GetSubMenu, GetWindowThreadProcessId,
    GA_ROOT, HMENU, MF_BYPOSITION,
};

use super::window_layout::exe_path;

/// At most this many lines taken from a menu.
const MENU_MAX: usize = 30;

pub fn for_foreground() -> Option<SheetView> {
    let fg = unsafe { GetAncestor(GetForegroundWindow(), GA_ROOT) };
    if fg.is_invalid() {
        return None;
    }
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(fg, Some(&mut pid)) };
    if pid == std::process::id() {
        return None;
    }
    let stem = exe_path(pid)
        .and_then(|p| std::path::Path::new(&p).file_stem().map(|s| s.to_string_lossy().into_owned()))
        .unwrap_or_default();
    let mut groups: Vec<SheetGroup> = Vec::new();
    let app = match for_app(&stem) {
        Some((name, known)) => {
            groups.extend(known.iter().map(to_group));
            name.to_string()
        }
        None => {
            groups.extend(menu_groups(unsafe { GetMenu(fg) }));
            if stem.is_empty() {
                "Windows".into()
            } else {
                super::quit_app::pretty_name(&stem)
            }
        }
    };
    groups.extend(WINDOWS.iter().map(to_group));
    Some(SheetView { app, groups })
}

fn to_group(g: &Group) -> SheetGroup {
    SheetGroup { title: tr(g.0).to_string(), keys: g.1.iter().map(|(k, d)| (keys(k), tr(d).to_string())).collect() }
}

/// One group per menu of the bar ("File", "Edit"…) with the lines that have a
/// shortcut.
fn menu_groups(menu: HMENU) -> Vec<SheetGroup> {
    let mut out = Vec::new();
    if menu.is_invalid() {
        return out;
    }
    let mut total = 0;
    unsafe {
        let count = GetMenuItemCount(menu);
        for i in 0..count.max(0) {
            let title = menu_text(menu, i as u32);
            let sub = GetSubMenu(menu, i);
            if sub.is_invalid() {
                continue;
            }
            let mut keys = Vec::new();
            for j in 0..GetMenuItemCount(sub).max(0) {
                if total >= MENU_MAX {
                    break;
                }
                if let Some(item) = from_menu_item(&menu_text(sub, j as u32)) {
                    keys.push(item);
                    total += 1;
                }
            }
            if !keys.is_empty() {
                let title = title.replace('&', "");
                out.push(SheetGroup { title, keys });
            }
        }
    }
    out
}

fn menu_text(menu: HMENU, index: u32) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetMenuStringW(menu, index, Some(&mut buf), MF_BYPOSITION) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
