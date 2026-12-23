/// `"Super+Alt+KeyV"` → `"Win+Alt+V"`, with the names the keys have in the
/// chosen language.
pub fn pretty_hotkey(hotkey: &str) -> String {
    let german = crate::i18n::language() == crate::Language::German;
    hotkey
        .split('+')
        .map(|part| {
            let part = part.trim();
            match part.to_ascii_lowercase().as_str() {
                "super" | "win" | "meta" | "cmd" | "command" => "Win".to_string(),
                "control" | "ctrl" if german => "Strg".to_string(),
                "control" | "ctrl" => "Ctrl".to_string(),
                "alt" | "option" => "Alt".to_string(),
                "shift" if german => "Umschalt".to_string(),
                "shift" => "Shift".to_string(),
                "space" => t!("Espacio").to_string(),
                "delete" => t!("Supr").to_string(),
                "pageup" => t!("Re Pág").to_string(),
                "pagedown" => t!("Av Pág").to_string(),
                "left" | "arrowleft" => "←".to_string(),
                "right" | "arrowright" => "→".to_string(),
                "up" | "arrowup" => "↑".to_string(),
                "down" | "arrowdown" => "↓".to_string(),
                _ => part.strip_prefix("Key").or_else(|| part.strip_prefix("Digit")).unwrap_or(part).to_string(),
            }
        })
        .collect::<Vec<_>>()
        .join("+")
}

/// Clipboard transformations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    /// Only removes the formatting.
    Plain,
    Upper,
    Lower,
    /// Joins the lines and leaves a single space between words.
    SingleLine,
}

impl Transform {
    pub fn apply(self, text: &str) -> String {
        match self {
            Transform::Plain => text.to_string(),
            Transform::Upper => text.to_uppercase(),
            Transform::Lower => text.to_lowercase(),
            Transform::SingleLine => text.split_whitespace().collect::<Vec<_>>().join(" "),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{pretty_hotkey, Transform};

    #[test]
    fn transforms() {
        assert_eq!(Transform::Upper.apply("árbol ñu"), "ÁRBOL ÑU");
        assert_eq!(Transform::Lower.apply("ÁRBOL Ñu"), "árbol ñu");
        assert_eq!(Transform::SingleLine.apply("  uno\r\n dos\t\ttres \n"), "uno dos tres");
        assert_eq!(Transform::Plain.apply("a\nb"), "a\nb");
    }

    #[test]
    fn hotkey_labels() {
        assert_eq!(pretty_hotkey("Super+Alt+V"), "Win+Alt+V");
        assert_eq!(pretty_hotkey("Super+Ctrl+Shift+Right"), "Win+Ctrl+Shift+→");
        assert_eq!(pretty_hotkey("ctrl+shift+KeyV"), "Ctrl+Shift+V");
    }
}
