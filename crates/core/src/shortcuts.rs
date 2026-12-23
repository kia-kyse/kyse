//! Los atajos globales de Kyse: cuáles hay, dónde se guardan en la config y
//! qué combinaciones se pueden elegir.

use crate::config::Config;

/// Un atajo de teclado global.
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
}

impl Shortcut {
    pub const ALL: [Shortcut; 36] = [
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
    ];

    /// Qué hace, en pocas palabras.
    pub fn label(self) -> &'static str {
        match self {
            Shortcut::PastePlain => t!("Pegar como texto plano"),
            Shortcut::PasteUpper => t!("Pegar en mayúsculas"),
            Shortcut::PasteLower => t!("Pegar en minúsculas"),
            Shortcut::PasteSingleLine => t!("Pegar en una línea"),
            Shortcut::PinWindow => t!("Fijar la ventana encima"),
            Shortcut::MuteMic => t!("Silenciar el micrófono"),
            Shortcut::SwitchOutput => t!("Cambiar la salida de audio"),
            Shortcut::Bluetooth => t!("Conectar auriculares Bluetooth"),
            Shortcut::CopyText => t!("Copiar texto de la pantalla"),
            Shortcut::ColorPicker => t!("Selector de color"),
            Shortcut::ScreenRuler => t!("Regla de pantalla"),
            Shortcut::CropLock => t!("Recortar y fijar una ventana"),
            Shortcut::Highlighter => t!("Resaltar los clics"),
            Shortcut::QuitApp => t!("Cerrar la app activa"),
            Shortcut::ClipboardHistory => t!("Historial del portapapeles"),
            Shortcut::CommandBar => t!("Buscador rápido"),
            Shortcut::Processes => t!("Procesos"),
            Shortcut::Notes => t!("Nota rápida"),
            Shortcut::FileLocks => t!("Quién usa este archivo"),
            Shortcut::Capture => t!("Captura rápida"),
            Shortcut::PinCapture => t!("Fijar una captura"),
            Shortcut::TextActions => t!("Acciones con el texto"),
            Shortcut::Layouts => t!("Distribuciones de ventanas"),
            Shortcut::DesktopLeft => t!("Llevar la ventana al escritorio anterior"),
            Shortcut::DesktopRight => t!("Llevar la ventana al escritorio siguiente"),
            Shortcut::ShareToPhone => t!("Pasar al móvil"),
            Shortcut::ReceiveFromPhone => t!("Recibir del móvil"),
            Shortcut::BulkRename => t!("Cambiar el nombre a muchos"),
            Shortcut::Reminders => t!("Recordatorios"),
            Shortcut::ConvertImages => t!("Convertir imágenes"),
            Shortcut::TidyDownloads => t!("Ordenar Descargas"),
            Shortcut::EjectUsb => t!("Expulsar USB"),
            Shortcut::AppTime => t!("Tiempo por app"),
            Shortcut::Brighter => t!("Subir el brillo"),
            Shortcut::Darker => t!("Bajar el brillo"),
            Shortcut::Monitors => t!("Control del monitor"),
        }
    }

    /// La combinación guardada, en el formato de `global-hotkey` ("Super+Alt+V").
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
        };
        *slot = combo;
    }

    /// La combinación de fábrica.
    pub fn default_combo(self) -> String {
        self.get(&Config::default()).to_string()
    }

    /// Si su función está encendida (si no, el atajo no se registra).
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
        }
    }

    /// La función a la que pertenece.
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
        }
    }

    /// Otro atajo de Kyse que ya usa esa combinación.
    pub fn clash(self, c: &Config, combo: &str) -> Option<Shortcut> {
        let wanted = normalize(combo)?;
        Shortcut::ALL.into_iter().find(|&other| other != self && normalize(other.get(c)).as_ref() == Some(&wanted))
    }
}

/// Bits de los modificadores.
pub const CTRL: u8 = 1;
pub const ALT: u8 = 2;
pub const SHIFT: u8 = 4;
pub const WIN: u8 = 8;

/// Modificadores y tecla, en una forma comparable ("Win+Alt+KeyV" = "super+alt+v").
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

/// Nombre de la tecla (en el formato de `global-hotkey`) de un código virtual
/// de Windows; `None` si es un modificador o una tecla que no se admite.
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

/// Combinación en el formato de la config, a partir de lo que se pulsó.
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

/// Por qué no se puede usar una combinación (sin contar otras apps: eso solo
/// se sabe al intentar registrarla).
pub fn problem(combo: &str) -> Option<&'static str> {
    let Some((mods, key)) = normalize(combo) else {
        return Some(t!("Falta la tecla"));
    };
    if mods & (CTRL | ALT | WIN) == 0 {
        return Some(t!("Usa también Ctrl, Alt o Win"));
    }
    if mods == WIN {
        return Some(t!("Windows usa casi todas las de Win + una tecla: añade Alt, Ctrl o Shift"));
    }
    if (mods == CTRL || mods == CTRL | SHIFT) && (key.len() == 1 || key.starts_with('F')) {
        return Some(t!("Las apps la usan para sus funciones (copiar, guardar…)"));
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
        return Some(t!("Windows la reserva"));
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
        assert!(key_name(0x10).is_none(), "Shift solo no es una tecla");
        assert_eq!(key_name(0x71).as_deref(), Some("F2"));
    }
}
