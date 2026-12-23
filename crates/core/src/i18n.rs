//! Languages. The texts in the code are in English and are the key: `t!("…")`
//! returns the text in the chosen language, `tf!("… {n} …")` also fills in the
//! placeholders, and `n!("…")` only marks a text that is translated later with
//! [`tr`]. Each other language is a file in `crates/core/lang`, with one line
//! per text, `English<TAB>translation`; a test tells which ones are missing.
//!
//! When the same English text needs two translations, one of the keys carries a
//! note after a `|` (`t!("Left|side of the screen")`), and `en.tsv` says what is
//! shown in English. It only has those.

use std::collections::HashMap;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// A fixed text in the chosen language.
#[macro_export]
macro_rules! t {
    ($text:literal) => {
        $crate::i18n::tr($text)
    };
}

/// Marks a text to translate (in constants); it is shown with `tr`.
#[macro_export]
macro_rules! n {
    ($text:literal) => {
        $text
    };
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum Language {
    #[default]
    #[serde(rename = "en")]
    English,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "pt")]
    Portuguese,
    #[serde(rename = "fr")]
    French,
    #[serde(rename = "de")]
    German,
    #[serde(rename = "it")]
    Italian,
    #[serde(rename = "ru")]
    Russian,
    #[serde(rename = "zh")]
    Chinese,
    #[serde(rename = "ja")]
    Japanese,
}

impl Language {
    pub const ALL: [Language; 9] = [
        Language::English,
        Language::Spanish,
        Language::Portuguese,
        Language::French,
        Language::German,
        Language::Italian,
        Language::Russian,
        Language::Chinese,
        Language::Japanese,
    ];

    /// The only one there was before it could be chosen.
    pub(crate) fn before() -> Language {
        Language::Spanish
    }

    /// What it is called in its own language.
    pub fn label(self) -> &'static str {
        match self {
            Language::English => "English",
            Language::Spanish => "Español",
            Language::Portuguese => "Português (Brasil)",
            Language::French => "Français",
            Language::German => "Deutsch",
            Language::Italian => "Italiano",
            Language::Russian => "Русский",
            Language::Chinese => "简体中文",
            Language::Japanese => "日本語",
        }
    }

    /// "Use Kyse in English", in that language.
    pub fn invite(self) -> &'static str {
        match self {
            Language::English => "Use Kyse in English",
            Language::Spanish => "Usa Kyse en español",
            Language::Portuguese => "Use o Kyse em português",
            Language::French => "Utiliser Kyse en français",
            Language::German => "Kyse auf Deutsch verwenden",
            Language::Italian => "Usa Kyse in italiano",
            Language::Russian => "Использовать Kyse на русском",
            Language::Chinese => "使用中文版 Kyse",
            Language::Japanese => "Kyse を日本語で使う",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Spanish => "es",
            Language::Portuguese => "pt",
            Language::French => "fr",
            Language::German => "de",
            Language::Italian => "it",
            Language::Russian => "ru",
            Language::Chinese => "zh",
            Language::Japanese => "ja",
        }
    }

    /// For choosing fonts: Chinese is simplified.
    pub fn locale(self) -> &'static str {
        if self == Language::Chinese { "zh-Hans" } else { self.code() }
    }

    /// The one for a Windows code ("es-AR", "zh-Hans-CN").
    pub fn from_locale(locale: &str) -> Option<Language> {
        let code = locale.split(['-', '_']).next()?.to_lowercase();
        Language::ALL.into_iter().find(|l| l.code() == code)
    }

    /// Decimal comma (all but English, Chinese and Japanese).
    pub fn decimal_comma(self) -> bool {
        !matches!(self, Language::English | Language::Chinese | Language::Japanese)
    }

    fn file(self) -> &'static str {
        match self {
            Language::English => include_str!("../lang/en.tsv"),
            Language::Spanish => include_str!("../lang/es.tsv"),
            Language::Portuguese => include_str!("../lang/pt.tsv"),
            Language::French => include_str!("../lang/fr.tsv"),
            Language::German => include_str!("../lang/de.tsv"),
            Language::Italian => include_str!("../lang/it.tsv"),
            Language::Russian => include_str!("../lang/ru.tsv"),
            Language::Chinese => include_str!("../lang/zh.tsv"),
            Language::Japanese => include_str!("../lang/ja.tsv"),
        }
    }
}

type Table = HashMap<&'static str, &'static str>;

static CURRENT: RwLock<Language> = RwLock::new(Language::English);
/// The table of the chosen language; null until one is chosen. The ones that are
/// loaded are never freed: the texts already handed out point to them.
static TABLE: AtomicPtr<Table> = AtomicPtr::new(std::ptr::null_mut());

pub fn language() -> Language {
    CURRENT.read().map_or(Language::English, |l| *l)
}

/// Changes the language of all the texts from now on.
pub fn set_language(language: Language) {
    static LOADED: RwLock<Vec<(Language, &'static Table)>> = RwLock::new(Vec::new());
    let Ok(mut current) = CURRENT.write() else { return };
    *current = language;
    let Ok(mut loaded) = LOADED.write() else { return };
    let table = match loaded.iter().find(|(l, _)| *l == language) {
        Some((_, table)) => *table,
        None => {
            let table: &'static Table = Box::leak(Box::new(parse(language.file())));
            loaded.push((language, table));
            table
        }
    };
    TABLE.store(table as *const Table as *mut Table, Ordering::Release);
}

/// The text in a given language.
pub fn tr_in(language: Language, text: &'static str) -> &'static str {
    let line = language.file().lines().find_map(|line| line.split_once('\t').filter(|(key, _)| *key == text));
    line.map_or(text, |(_, value)| value)
}

/// The text in the chosen language (or the English one, if its translation is
/// missing).
pub fn tr(text: &'static str) -> &'static str {
    let table = TABLE.load(Ordering::Acquire);
    // Only pointers to tables that are never freed are stored.
    match unsafe { table.as_ref() } {
        Some(table) => table.get(text).copied().unwrap_or(text),
        None => tr_in(Language::English, text),
    }
}

/// A number with decimals, with the language's comma or period.
pub fn decimal(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    if language().decimal_comma() {
        text.replace('.', ",")
    } else {
        text
    }
}

/// Fills in the placeholders of a template: `{name}`, or `{}` in order.
pub fn fill(template: &str, args: &[(&str, String)]) -> String {
    let mut out = String::with_capacity(template.len() + 16);
    let mut rest = template;
    let mut next = 0usize;
    while let Some(i) = rest.find(['{', '}']) {
        out.push_str(&rest[..i]);
        let tail = &rest[i..];
        if tail.starts_with("{{") || tail.starts_with("}}") {
            out.push_str(&tail[..1]);
            rest = &tail[2..];
            continue;
        }
        let Some(end) = tail.find('}').filter(|_| tail.starts_with('{')) else {
            out.push_str(&tail[..1]);
            rest = &tail[1..];
            continue;
        };
        let name = tail[1..end].split(':').next().unwrap_or("");
        let key = if name.is_empty() {
            next += 1;
            (next - 1).to_string()
        } else {
            name.to_string()
        };
        if let Some((_, value)) = args.iter().find(|(n, _)| *n == key) {
            out.push_str(value);
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// "30 %", or "30%" where it is written together.
pub fn percent(value: impl std::fmt::Display) -> String {
    match language() {
        Language::English | Language::Italian | Language::Portuguese | Language::Chinese | Language::Japanese => format!("{value}%"),
        _ => format!("{value} %"),
    }
}

/// "120.345", with the language's thousands separator.
pub fn thousands(n: u64) -> String {
    let separator = match language() {
        Language::English | Language::Chinese | Language::Japanese => ',',
        Language::French | Language::Russian => '\u{202f}',
        _ => '.',
    };
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(c);
    }
    out
}

fn parse(file: &'static str) -> Table {
    file.lines()
        .filter_map(|line| line.split_once('\t'))
        .filter(|(_, text)| !text.is_empty())
        .map(|(key, text)| (unescape(key), unescape(text)))
        .collect()
}

/// `\n`, `\t` and `\\` are written like that in the files.
fn unescape(text: &'static str) -> &'static str {
    if !text.contains('\\') {
        return text;
    }
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match (c, c == '\\') {
            (_, true) => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => {}
            },
            (c, _) => out.push(c),
        }
    }
    Box::leak(out.into_boxed_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The texts marked in the code of all the crates, with their placeholders.
    fn marked() -> BTreeSet<String> {
        fn visit(dir: &std::path::Path, out: &mut BTreeSet<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    visit(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("i18n.rs") {
                    let source = std::fs::read_to_string(&path).unwrap();
                    collect(&source, out);
                }
            }
        }
        let mut out = BTreeSet::new();
        for name in ["core", "ui", "app"] {
            visit(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(name).join("src"), &mut out);
        }
        out
    }

    fn collect(source: &str, out: &mut BTreeSet<String>) {
        for mark in ["t!(", "tf!(", "n!("] {
            for (i, _) in source.match_indices(mark) {
                let before = source[..i].chars().next_back();
                if before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '!') {
                    continue;
                }
                let rest = source[i + mark.len()..].trim_start();
                if let Some(text) = rest.strip_prefix('"').and_then(literal) {
                    out.insert(text);
                }
            }
        }
    }

    /// A Rust literal, from after its quotes.
    fn literal(source: &str) -> Option<String> {
        let mut out = String::new();
        let mut chars = source.chars().peekable();
        loop {
            match chars.next()? {
                '"' => return Some(out),
                '\\' => match chars.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    '\n' => while chars.next_if(|c| c.is_whitespace()).is_some() {},
                    'u' => {
                        chars.next();
                        let hex: String = chars.by_ref().take_while(|&c| c != '}').collect();
                        out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
                    }
                    c => out.push(c),
                },
                c => out.push(c),
            }
        }
    }

    fn holes(text: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut next = 0;
        for part in text.replace("{{", "").replace("}}", "").split('{').skip(1) {
            let name = part.split(['}', ':']).next().unwrap_or("").to_string();
            out.push(if name.is_empty() {
                next += 1;
                (next - 1).to_string()
            } else {
                name
            });
        }
        out.sort();
        out.dedup();
        out
    }

    /// "Left|side of the screen": a letter on each side of the bar.
    fn has_note(key: &str) -> bool {
        key.split_once('|').is_some_and(|(text, note)| !text.ends_with(' ') && note.starts_with(char::is_alphabetic))
    }

    /// The reminder examples that are shown have to work.
    #[test]
    fn reminder_examples_work_in_every_language() {
        let key = "Type when and what: in 20 min take the pizza out";
        for language in Language::ALL {
            let text = tr_in(language, key);
            let example = text.split_once([':', '：']).unwrap().1;
            let found = crate::reminders::parse(example);
            assert!(matches!(found, Some((crate::reminders::When::In(1200), _))), "{}: {example:?} → {found:?}", language.code());
        }
    }

    #[test]
    fn every_text_has_every_language() {
        let marked = marked();
        let mut bad = Vec::new();
        for language in Language::ALL {
            let table = parse(language.file());
            for key in &marked {
                match table.get(key.as_str()) {
                    // English only has the ones with a note.
                    None if language == Language::English && !has_note(key) => {}
                    None => bad.push(format!("{}: {key:?} is missing", language.code())),
                    Some(text) if holes(text) != holes(key) => bad.push(format!("{}: the placeholders of {key:?} don't match: {text:?}", language.code())),
                    _ => {}
                }
            }
            for key in table.keys().filter(|k| !marked.contains(**k)) {
                bad.push(format!("{}: {key:?} isn't used", language.code()));
            }
        }
        assert!(bad.is_empty(), "{} texts:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn fills_by_name_and_by_order() {
        let args = [("0", "a".to_string()), ("n", "7".to_string())];
        assert_eq!(fill("{} and {n}", &args), "a and 7");
        assert_eq!(fill("{n:02} / {0} {{x}}", &args), "7 / a {x}");
        assert_eq!(fill("50 % }", &args), "50 % }");
        let n = 3;
        assert_eq!(tf!("{n:02} of {}, {total}", "x", total = 2 + 2), "03 of x, 4");
    }

    #[test]
    fn locales_map_to_languages() {
        assert_eq!(Language::from_locale("es-AR"), Some(Language::Spanish));
        assert_eq!(Language::from_locale("zh-Hans-CN"), Some(Language::Chinese));
        assert_eq!(Language::from_locale("ko-KR"), None);
    }
}
