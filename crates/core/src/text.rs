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
                "space" => t!("Space").to_string(),
                "delete" => t!("Del").to_string(),
                "pageup" => t!("PgUp").to_string(),
                "pagedown" => t!("PgDn").to_string(),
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

/// Chinese and Japanese are written without spaces, but Windows text
/// recognition puts one between every two characters ("你 好").
pub fn without_cjk_gaps(text: &str) -> String {
    let cjk = |c: char| matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' | '\u{20000}'..='\u{3ffff}');
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let between = c == ' ' && out.chars().next_back().is_some_and(cjk) && chars.peek().is_some_and(|&next| cjk(next));
        if !between {
            out.push(c);
        }
    }
    out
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
    use super::{pretty_hotkey, without_cjk_gaps, Transform};

    #[test]
    fn recognized_chinese_and_japanese_lose_their_gaps() {
        assert_eq!(without_cjk_gaps("你 好 ， 世 界"), "你好，世界");
        assert_eq!(without_cjk_gaps("テ ス ト Windows 11 の 設 定"), "テスト Windows 11 の設定");
        assert_eq!(without_cjk_gaps("two words, año 1"), "two words, año 1");
    }

    #[test]
    fn transforms() {
        assert_eq!(Transform::Upper.apply("árbol ñu"), "ÁRBOL ÑU");
        assert_eq!(Transform::Lower.apply("ÁRBOL Ñu"), "árbol ñu");
        assert_eq!(Transform::SingleLine.apply("  one\r\n two\t\tthree \n"), "one two three");
        assert_eq!(Transform::Plain.apply("a\nb"), "a\nb");
    }

    #[test]
    fn hotkey_labels() {
        assert_eq!(pretty_hotkey("Super+Alt+V"), "Win+Alt+V");
        assert_eq!(pretty_hotkey("Super+Ctrl+Shift+Right"), "Win+Ctrl+Shift+→");
        assert_eq!(pretty_hotkey("ctrl+shift+KeyV"), "Ctrl+Shift+V");
    }
}
