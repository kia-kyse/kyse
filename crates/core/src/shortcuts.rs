//! Kyse's global shortcuts: which ones there are, where they are saved in the
//! configuration and which combinations can be chosen.

use crate::config::Config;

/// A global keyboard shortcut.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Shortcut {
    PastePlain,
    PasteUpper,
    PasteLower,
    PasteSingleLine,
    PinWindow,
    MuteMic,
    SwitchOutput,
    Bluetooth,
    CopyText,
    ColorPicker,
    ScreenRuler,
    CropLock,
    Highlighter,
    QuitApp,
    ClipboardHistory,
    CommandBar,
    Processes,
    Notes,
    FileLocks,
    Capture,
    PinCapture,
    TextActions,
    Layouts,
    SendToZone,
    DesktopLeft,
    DesktopRight,
    ShareToPhone,
    ReceiveFromPhone,
    BulkRename,
    Reminders,
    ConvertImages,
    TidyDownloads,
    EjectUsb,
    AppTime,
    Brighter,
    Darker,
    Monitors,
    ControlCenter,
    AllApps,
}

impl Shortcut {
    pub const ALL: [Shortcut; 39] = [
        Shortcut::PastePlain,
        Shortcut::PasteUpper,
        Shortcut::PasteLower,
        Shortcut::PasteSingleLine,
        Shortcut::PinWindow,
        Shortcut::MuteMic,
        Shortcut::SwitchOutput,
        Shortcut::Bluetooth,
        Shortcut::CopyText,
        Shortcut::ColorPicker,
        Shortcut::ScreenRuler,
        Shortcut::CropLock,
        Shortcut::Highlighter,
        Shortcut::QuitApp,
        Shortcut::ClipboardHistory,
        Shortcut::CommandBar,
        Shortcut::Processes,
        Shortcut::Notes,
        Shortcut::FileLocks,
        Shortcut::Capture,
        Shortcut::PinCapture,
        Shortcut::TextActions,
        Shortcut::Layouts,
        Shortcut::SendToZone,
        Shortcut::DesktopLeft,
        Shortcut::DesktopRight,
        Shortcut::ShareToPhone,
        Shortcut::ReceiveFromPhone,
        Shortcut::BulkRename,
        Shortcut::Reminders,
        Shortcut::ConvertImages,
        Shortcut::TidyDownloads,
        Shortcut::EjectUsb,
        Shortcut::AppTime,
        Shortcut::Brighter,
        Shortcut::Darker,
        Shortcut::Monitors,
        Shortcut::ControlCenter,
        Shortcut::AllApps,
    ];

    /// What it does, in a few words.
    pub fn label(self) -> &'static str {
        match self {
            Shortcut::PastePlain => t!("Paste as plain text"),
            Shortcut::PasteUpper => t!("Paste in uppercase"),
            Shortcut::PasteLower => t!("Paste in lowercase"),
            Shortcut::PasteSingleLine => t!("Paste on one line"),
            Shortcut::PinWindow => t!("Pin the window on top"),
            Shortcut::MuteMic => t!("Mute the microphone"),
            Shortcut::SwitchOutput => t!("Switch audio output"),
            Shortcut::Bluetooth => t!("Connect Bluetooth headphones"),
            Shortcut::CopyText => t!("Copy text from the screen"),
            Shortcut::ColorPicker => t!("Color picker"),
            Shortcut::ScreenRuler => t!("Screen ruler"),
            Shortcut::CropLock => t!("Crop and pin a window"),
            Shortcut::Highlighter => t!("Highlight clicks|shortcut"),
            Shortcut::QuitApp => t!("Close the active app"),
            Shortcut::ClipboardHistory => t!("Clipboard history"),
            Shortcut::CommandBar => t!("Quick search"),
            Shortcut::Processes => t!("Processes"),
            Shortcut::Notes => t!("Quick note"),
            Shortcut::FileLocks => t!("Who's using this file"),
            Shortcut::Capture => t!("Quick capture"),
            Shortcut::PinCapture => t!("Pin a capture"),
            Shortcut::TextActions => t!("Text actions"),
            Shortcut::Layouts => t!("Window layouts"),
            Shortcut::SendToZone => t!("Send the window to a zone"),
            Shortcut::DesktopLeft => t!("Move the window to the previous desktop"),
            Shortcut::DesktopRight => t!("Move the window to the next desktop"),
            Shortcut::ShareToPhone => t!("Send to phone"),
            Shortcut::ReceiveFromPhone => t!("Receive from phone"),
            Shortcut::BulkRename => t!("Rename many files"),
            Shortcut::Reminders => t!("Reminders"),
            Shortcut::ConvertImages => t!("Convert images"),
            Shortcut::TidyDownloads => t!("Tidy Downloads"),
            Shortcut::EjectUsb => t!("Eject USB"),
            Shortcut::AppTime => t!("Time per app"),
            Shortcut::Brighter => t!("Raise the brightness"),
            Shortcut::Darker => t!("Lower the brightness"),
            Shortcut::Monitors => t!("Monitor control"),
            Shortcut::ControlCenter => t!("Control center"),
            Shortcut::AllApps => t!("All the apps"),
        }
    }

    /// The saved combination, in the `global-hotkey` format ("Super+Alt+V").
    pub fn get(self, c: &Config) -> &str {
        match self {
            Shortcut::PastePlain => &c.paste_plain.hotkey,
            Shortcut::PasteUpper => &c.text_tools.upper,
            Shortcut::PasteLower => &c.text_tools.lower,
            Shortcut::PasteSingleLine => &c.text_tools.single_line,
            Shortcut::PinWindow => &c.pin_window.hotkey,
            Shortcut::MuteMic => &c.audio.mute_mic_hotkey,
            Shortcut::SwitchOutput => &c.audio.switch_output_hotkey,
            Shortcut::Bluetooth => &c.audio.bluetooth_hotkey,
            Shortcut::CopyText => &c.tools.copy_text_hotkey,
            Shortcut::ColorPicker => &c.tools.color_picker_hotkey,
            Shortcut::ScreenRuler => &c.tools.screen_ruler_hotkey,
            Shortcut::CropLock => &c.tools.crop_lock_hotkey,
            Shortcut::Highlighter => &c.input.mouse_highlighter_hotkey,
            Shortcut::QuitApp => &c.quit_app.hotkey,
            Shortcut::ClipboardHistory => &c.clipboard.history_hotkey,
            Shortcut::CommandBar => &c.tools.command_bar_hotkey,
            Shortcut::Processes => &c.tools.processes_hotkey,
            Shortcut::Notes => &c.tools.notes_hotkey,
            Shortcut::FileLocks => &c.tools.file_locks_hotkey,
            Shortcut::Capture => &c.tools.capture_hotkey,
            Shortcut::PinCapture => &c.tools.pin_capture_hotkey,
            Shortcut::TextActions => &c.tools.text_actions_hotkey,
            Shortcut::Layouts => &c.zones.layouts_hotkey,
            Shortcut::SendToZone => &c.zones.send_hotkey,
            Shortcut::DesktopLeft => &c.desktops.move_left_hotkey,
            Shortcut::DesktopRight => &c.desktops.move_right_hotkey,
            Shortcut::ShareToPhone => &c.tools.share_phone_hotkey,
            Shortcut::ReceiveFromPhone => &c.tools.receive_phone_hotkey,
            Shortcut::BulkRename => &c.tools.bulk_rename_hotkey,
            Shortcut::Reminders => &c.tools.reminders_hotkey,
            Shortcut::ConvertImages => &c.tools.convert_images_hotkey,
            Shortcut::TidyDownloads => &c.tools.tidy_downloads_hotkey,
            Shortcut::EjectUsb => &c.tools.eject_usb_hotkey,
            Shortcut::AppTime => &c.tools.app_time_hotkey,
            Shortcut::Brighter => &c.monitors.brighter_hotkey,
            Shortcut::Darker => &c.monitors.darker_hotkey,
            Shortcut::Monitors => &c.monitors.menu_hotkey,
            Shortcut::ControlCenter => &c.control_center.hotkey,
            Shortcut::AllApps => &c.dock.all_apps_hotkey,
        }
    }

    pub fn set(self, c: &mut Config, combo: String) {
        let slot = match self {
            Shortcut::PastePlain => &mut c.paste_plain.hotkey,
            Shortcut::PasteUpper => &mut c.text_tools.upper,
            Shortcut::PasteLower => &mut c.text_tools.lower,
            Shortcut::PasteSingleLine => &mut c.text_tools.single_line,
            Shortcut::PinWindow => &mut c.pin_window.hotkey,
            Shortcut::MuteMic => &mut c.audio.mute_mic_hotkey,
            Shortcut::SwitchOutput => &mut c.audio.switch_output_hotkey,
            Shortcut::Bluetooth => &mut c.audio.bluetooth_hotkey,
            Shortcut::CopyText => &mut c.tools.copy_text_hotkey,
            Shortcut::ColorPicker => &mut c.tools.color_picker_hotkey,
            Shortcut::ScreenRuler => &mut c.tools.screen_ruler_hotkey,
            Shortcut::CropLock => &mut c.tools.crop_lock_hotkey,
            Shortcut::Highlighter => &mut c.input.mouse_highlighter_hotkey,
            Shortcut::QuitApp => &mut c.quit_app.hotkey,
            Shortcut::ClipboardHistory => &mut c.clipboard.history_hotkey,
            Shortcut::CommandBar => &mut c.tools.command_bar_hotkey,
            Shortcut::Processes => &mut c.tools.processes_hotkey,
            Shortcut::Notes => &mut c.tools.notes_hotkey,
            Shortcut::FileLocks => &mut c.tools.file_locks_hotkey,
            Shortcut::Capture => &mut c.tools.capture_hotkey,
            Shortcut::PinCapture => &mut c.tools.pin_capture_hotkey,
            Shortcut::TextActions => &mut c.tools.text_actions_hotkey,
            Shortcut::Layouts => &mut c.zones.layouts_hotkey,
            Shortcut::SendToZone => &mut c.zones.send_hotkey,
            Shortcut::DesktopLeft => &mut c.desktops.move_left_hotkey,
            Shortcut::DesktopRight => &mut c.desktops.move_right_hotkey,
            Shortcut::ShareToPhone => &mut c.tools.share_phone_hotkey,
            Shortcut::ReceiveFromPhone => &mut c.tools.receive_phone_hotkey,
            Shortcut::BulkRename => &mut c.tools.bulk_rename_hotkey,
            Shortcut::Reminders => &mut c.tools.reminders_hotkey,
            Shortcut::ConvertImages => &mut c.tools.convert_images_hotkey,
            Shortcut::TidyDownloads => &mut c.tools.tidy_downloads_hotkey,
            Shortcut::EjectUsb => &mut c.tools.eject_usb_hotkey,
            Shortcut::AppTime => &mut c.tools.app_time_hotkey,
            Shortcut::Brighter => &mut c.monitors.brighter_hotkey,
            Shortcut::Darker => &mut c.monitors.darker_hotkey,
            Shortcut::Monitors => &mut c.monitors.menu_hotkey,
            Shortcut::ControlCenter => &mut c.control_center.hotkey,
            Shortcut::AllApps => &mut c.dock.all_apps_hotkey,
        };
        *slot = combo;
    }

    /// The default combination.
    pub fn default_combo(self) -> String {
        self.get(&Config::default()).to_string()
    }

    /// Whether its feature is on (if not, the shortcut isn't registered).
    pub fn active(self, c: &Config) -> bool {
        match self {
            Shortcut::PastePlain => c.paste_plain.enabled,
            Shortcut::PasteUpper | Shortcut::PasteLower | Shortcut::PasteSingleLine => c.text_tools.enabled,
            Shortcut::PinWindow => c.pin_window.enabled,
            Shortcut::MuteMic => c.audio.mute_mic,
            Shortcut::SwitchOutput => c.audio.switch_output,
            Shortcut::Bluetooth => c.audio.bluetooth,
            Shortcut::CopyText => c.tools.copy_text,
            Shortcut::ColorPicker => c.tools.color_picker,
            Shortcut::ScreenRuler => c.tools.screen_ruler,
            Shortcut::CropLock => c.tools.crop_lock,
            Shortcut::Highlighter => c.input.mouse_highlighter,
            Shortcut::QuitApp => c.quit_app.enabled,
            Shortcut::ClipboardHistory => c.clipboard.history,
            Shortcut::CommandBar => c.tools.command_bar,
            Shortcut::Processes => c.tools.processes,
            Shortcut::Notes => c.tools.notes,
            Shortcut::FileLocks => c.tools.file_locks,
            Shortcut::Capture => c.tools.capture,
            Shortcut::PinCapture => c.tools.pin_capture,
            Shortcut::TextActions => c.tools.text_actions,
            Shortcut::Layouts => true,
            Shortcut::SendToZone => c.zones.enabled,
            Shortcut::DesktopLeft => c.desktops.enabled,
            Shortcut::DesktopRight => c.desktops.enabled,
            Shortcut::ShareToPhone => c.tools.share_phone,
            Shortcut::ReceiveFromPhone => c.tools.share_phone,
            Shortcut::BulkRename => c.tools.bulk_rename,
            Shortcut::Reminders => c.tools.reminders,
            Shortcut::ConvertImages => c.tools.convert_images,
            Shortcut::TidyDownloads => c.tools.tidy_downloads,
            Shortcut::EjectUsb => c.tools.eject_usb,
            Shortcut::AppTime => c.tools.app_time,
            Shortcut::Brighter => c.monitors.enabled,
            Shortcut::Darker => c.monitors.enabled,
            Shortcut::Monitors => c.monitors.enabled,
            Shortcut::ControlCenter => c.control_center.enabled,
            Shortcut::AllApps => c.dock.enabled && c.dock.all_apps,
        }
    }

    /// The feature it belongs to.
    pub fn module(self) -> crate::modules::Module {
        use crate::modules::Module;
        match self {
            Shortcut::PastePlain => Module::PastePlain,
            Shortcut::PasteUpper | Shortcut::PasteLower | Shortcut::PasteSingleLine => Module::TextTools,
            Shortcut::PinWindow => Module::PinWindow,
            Shortcut::MuteMic => Module::MuteMic,
            Shortcut::SwitchOutput => Module::SwitchOutput,
            Shortcut::Bluetooth => Module::BluetoothAudio,
            Shortcut::CopyText => Module::CopyText,
            Shortcut::ColorPicker => Module::ColorPicker,
            Shortcut::ScreenRuler => Module::ScreenRuler,
            Shortcut::CropLock => Module::CropLock,
            Shortcut::Highlighter => Module::Highlighter,
            Shortcut::QuitApp => Module::QuitApp,
            Shortcut::ClipboardHistory => Module::ClipboardHistory,
            Shortcut::CommandBar => Module::CommandBar,
            Shortcut::Processes => Module::Processes,
            Shortcut::Notes => Module::Notes,
            Shortcut::FileLocks => Module::FileLocks,
            Shortcut::Capture => Module::Capture,
            Shortcut::PinCapture => Module::PinCapture,
            Shortcut::TextActions => Module::TextActions,
            Shortcut::Layouts => Module::RestoreWindows,
            Shortcut::SendToZone => Module::Zones,
            Shortcut::DesktopLeft => Module::VirtualDesktops,
            Shortcut::DesktopRight => Module::VirtualDesktops,
            Shortcut::ShareToPhone => Module::ShareToPhone,
            Shortcut::ReceiveFromPhone => Module::ShareToPhone,
            Shortcut::BulkRename => Module::BulkRename,
            Shortcut::Reminders => Module::Reminders,
            Shortcut::ConvertImages => Module::ConvertImages,
            Shortcut::TidyDownloads => Module::TidyDownloads,
            Shortcut::EjectUsb => Module::EjectUsb,
            Shortcut::AppTime => Module::AppTime,
            Shortcut::Brighter => Module::MonitorControl,
            Shortcut::Darker => Module::MonitorControl,
            Shortcut::Monitors => Module::MonitorControl,
            Shortcut::ControlCenter => Module::ControlCenter,
            Shortcut::AllApps => Module::Dock,
        }
    }

    /// Another Kyse shortcut that already uses that combination.
    pub fn clash(self, c: &Config, combo: &str) -> Option<Shortcut> {
        let wanted = normalize(combo)?;
        Shortcut::ALL.into_iter().find(|&other| other != self && normalize(other.get(c)).as_ref() == Some(&wanted))
    }
}

/// Bits of the modifiers.
pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const WIN: u8 = 8;

/// Modifiers and key, in a comparable form ("Win+Alt+KeyV" = "super+alt+v").
pub fn normalize(combo: &str) -> Option<(u8, String)> {
    let (mut mods, mut key) = (0u8, None);
    for part in combo.split('+').map(str::trim).filter(|p| !p.is_empty()) {
        match part.to_ascii_uppercase().as_str() {
            "CTRL" | "CONTROL" => mods |= CTRL,
            "ALT" | "OPTION" => mods |= ALT,
            "SHIFT" => mods |= SHIFT,
            "SUPER" | "WIN" | "META" | "CMD" | "COMMAND" => mods |= WIN,
            other => {
                let other = other.strip_prefix("KEY").filter(|k| k.len() == 1).unwrap_or(other);
                let other = other.strip_prefix("DIGIT").filter(|k| k.len() == 1).unwrap_or(other);
                let other = other.strip_prefix("ARROW").unwrap_or(other);
                key = Some(other.to_string());
            }
        }
    }
    Some((mods, key?))
}

/// Name of the key (in the `global-hotkey` format) for a Windows virtual code;
/// `None` if it is a modifier or a key that isn't accepted.
pub fn key_name(vk: u16) -> Option<String> {
    let name = match vk {
        0x41..=0x5A | 0x30..=0x39 => (vk as u8 as char).to_string(),
        0x70..=0x87 => format!("F{}", vk - 0x6F),
        0x60..=0x69 => format!("Numpad{}", vk - 0x60),
        0x20 => "Space".into(),
        0x25 => "Left".into(),
        0x26 => "Up".into(),
        0x27 => "Right".into(),
        0x28 => "Down".into(),
        0x21 => "PageUp".into(),
        0x22 => "PageDown".into(),
        0x23 => "End".into(),
        0x24 => "Home".into(),
        0x2D => "Insert".into(),
        0x2E => "Delete".into(),
        0x2C => "PrintScreen".into(),
        0x0D => "Enter".into(),
        _ => return None,
    };
    Some(name)
}

/// Combination in the configuration format, from what was pressed.
pub fn combo(ctrl: bool, alt: bool, shift: bool, win: bool, key: &str) -> String {
    let mut parts = Vec::new();
    if win {
        parts.push("Super");
    }
    if ctrl {
        parts.push("Ctrl");
    }
    if alt {
        parts.push("Alt");
    }
    if shift {
        parts.push("Shift");
    }
    parts.push(key);
    parts.join("+")
}

pub fn combo_from_mods(mods: u8, key: &str) -> String {
    combo(mods & CTRL != 0, mods & ALT != 0, mods & SHIFT != 0, mods & WIN != 0, key)
}

/// Why a combination can't be used (not counting other apps: that is only known
/// when trying to register it).
pub fn problem(combo: &str) -> Option<&'static str> {
    let Some((mods, key)) = normalize(combo) else {
        return Some(t!("The key is missing"));
    };
    if mods & (CTRL | ALT | WIN) == 0 {
        return Some(t!("Also use Ctrl, Alt or Win"));
    }
    if mods == WIN {
        return Some(t!("Windows uses almost all the Win + key ones: add Alt, Ctrl or Shift"));
    }
    if (mods == CTRL || mods == CTRL | SHIFT) && (key.len() == 1 || key.starts_with('F')) {
        return Some(t!("Apps use it for their own features (copy, save…)"));
    }
    const RESERVED: [(u8, &str); 16] = [
        (ALT, "TAB"),
        (ALT, "F4"),
        (ALT, "ESCAPE"),
        (ALT, "SPACE"),
        (CTRL | ALT, "DELETE"),
        (CTRL | SHIFT, "ESCAPE"),
        (WIN | SHIFT, "S"),
        (WIN | SHIFT, "LEFT"),
        (WIN | SHIFT, "RIGHT"),
        (WIN | CTRL, "D"),
        (WIN | CTRL, "F4"),
        (WIN | CTRL, "LEFT"),
        (WIN | CTRL, "RIGHT"),
        (WIN | ALT, "R"),
        (WIN | ALT, "G"),
        (WIN | ALT, "B"),
    ];
    if RESERVED.iter().any(|&(m, k)| m == mods && k == key) || (mods == WIN | ALT && matches!(key.as_str(), "PRINTSCREEN" | "D" | "K")) {
        return Some(t!("Windows reserves it"));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combos_compare_regardless_of_spelling() {
        assert_eq!(normalize("Super+Alt+KeyV"), normalize("win+alt+v"));
        assert_ne!(normalize("Super+Alt+V"), normalize("Super+Shift+V"));
        assert_eq!(combo(true, true, false, true, "K"), "Super+Ctrl+Alt+K");
    }

    #[test]
    fn rejects_combos_windows_or_apps_already_use() {
        assert!(problem("Super+L").is_some());
        assert!(problem("Ctrl+C").is_some());
        assert!(problem("Shift+A").is_some());
        assert!(problem("Alt+Tab").is_some());
        assert!(problem("Super+Alt+R").is_some());
        assert!(problem("Super+Alt+V").is_none());
        assert!(problem("Ctrl+Alt+K").is_none());
        assert!(problem("Alt+Q").is_none());
    }

    #[test]
    fn defaults_never_clash() {
        let c = Config::default();
        for s in Shortcut::ALL {
            assert_eq!(s.clash(&c, s.get(&c)), None, "{s:?}");
            assert_eq!(problem(s.get(&c)), None, "{s:?}");
        }
        assert_eq!(Shortcut::PastePlain.clash(&c, "win+alt+p"), Some(Shortcut::PinWindow));
        assert!(key_name(0x10).is_none(), "Shift alone isn't a key");
        assert_eq!(key_name(0x71).as_deref(), Some("F2"));
    }
}
