//! Idiomas. Los textos del código están en español y son la clave: `t!("…")`
//! devuelve el texto en el idioma elegido, `tf!("… {n} …")` además rellena los
//! huecos, y `n!("…")` solo marca un texto que se traduce más tarde con
//! [`tr`]. Cada idioma es un archivo de `crates/core/lang`, con una línea
//! `español<TAB>traducción`; una prueba avisa de lo que falte.

use std::collections::HashMap;
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};

/// Texto fijo en el idioma elegido.
#[macro_export]
macro_rules! t {
    ($text:literal) => {
        $crate::i18n::tr($text)
    };
}

/// Marca un texto para traducir (en constantes); se enseña con `tr`.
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

    /// El único que había antes de poder elegir.
    pub(crate) fn before() -> Language {
        Language::Spanish
    }

    /// Cómo se llama en su propio idioma.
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

    /// "Usa Kyse en español", en ese idioma.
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

    /// Para elegir fuentes: el chino va en simplificado.
    pub fn locale(self) -> &'static str {
        if self == Language::Chinese { "zh-Hans" } else { self.code() }
    }

    /// El que corresponde a un código de Windows ("es-AR", "zh-Hans-CN").
    pub fn from_locale(locale: &str) -> Option<Language> {
        let code = locale.split(['-', '_']).next()?.to_lowercase();
        Language::ALL.into_iter().find(|l| l.code() == code)
    }

    /// Coma decimal (todos menos inglés, chino y japonés).
    pub fn decimal_comma(self) -> bool {
        !matches!(self, Language::English | Language::Chinese | Language::Japanese)
    }

    fn file(self) -> &'static str {
        match self {
            Language::Spanish => "",
            Language::English => include_str!("../lang/en.tsv"),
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

static CURRENT: RwLock<Language> = RwLock::new(Language::Spanish);
/// La tabla del idioma elegido; nula en español. Las que se cargan no se
/// liberan: los textos que ya se repartieron apuntan a ellas.
static TABLE: AtomicPtr<Table> = AtomicPtr::new(std::ptr::null_mut());

pub fn language() -> Language {
    CURRENT.read().map_or(Language::Spanish, |l| *l)
}

/// Cambia el idioma de todos los textos a partir de ahora.
pub fn set_language(language: Language) {
    static LOADED: RwLock<Vec<(Language, &'static Table)>> = RwLock::new(Vec::new());
    let Ok(mut current) = CURRENT.write() else { return };
    *current = language;
    if language == Language::Spanish {
        TABLE.store(std::ptr::null_mut(), Ordering::Release);
        return;
    }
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

/// El texto en un idioma concreto.
pub fn tr_in(language: Language, text: &'static str) -> &'static str {
    let line = language.file().lines().find_map(|line| line.split_once('\t').filter(|(key, _)| *key == text));
    line.map_or(text, |(_, value)| value)
}

/// El texto en el idioma elegido (o el mismo, si falta su traducción).
pub fn tr(text: &'static str) -> &'static str {
    let table = TABLE.load(Ordering::Acquire);
    // Solo se guardan punteros a tablas que no se liberan nunca.
    match unsafe { table.as_ref() } {
        Some(table) => table.get(text).copied().unwrap_or(text),
        None => text,
    }
}

/// Un número con decimales, con la coma o el punto del idioma.
pub fn decimal(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    if language().decimal_comma() {
        text.replace('.', ",")
    } else {
        text
    }
}

/// Rellena los huecos de una plantilla: `{nombre}`, o `{}` por orden.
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

/// "30 %", o "30%" donde se escribe junto.
pub fn percent(value: impl std::fmt::Display) -> String {
    match language() {
        Language::English | Language::Italian | Language::Portuguese | Language::Chinese | Language::Japanese => format!("{value}%"),
        _ => format!("{value} %"),
    }
}

/// "120.345", con el separador de miles del idioma.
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

/// `\n`, `\t` y `\\` se escriben así en los archivos.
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

    /// Los textos marcados en el código de todos los crates, con sus huecos.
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

    /// Un literal de Rust, desde detrás de sus comillas.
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

    /// Los ejemplos de recordatorios que se enseñan tienen que funcionar.
    #[test]
    fn reminder_examples_work_in_every_language() {
        let key = "Escribe cuándo y qué: en 20 min sacar la pizza";
        for language in Language::ALL.into_iter().filter(|l| *l != Language::Spanish) {
            let text = parse(language.file())[key];
            let example = text.split_once([':', '：']).unwrap().1;
            let found = crate::reminders::parse(example);
            assert!(matches!(found, Some((crate::reminders::When::In(1200), _))), "{}: {example:?} → {found:?}", language.code());
        }
    }

    #[test]
    fn every_text_has_every_language() {
        let marked = marked();
        let mut bad = Vec::new();
        for language in Language::ALL.into_iter().filter(|l| *l != Language::Spanish) {
            let table = parse(language.file());
            for key in &marked {
                match table.get(key.as_str()) {
                    None => bad.push(format!("{}: falta {key:?}", language.code())),
                    Some(text) if holes(text) != holes(key) => bad.push(format!("{}: los huecos de {key:?} no coinciden: {text:?}", language.code())),
                    _ => {}
                }
            }
            for key in table.keys().filter(|k| !marked.contains(**k)) {
                bad.push(format!("{}: sobra {key:?}", language.code()));
            }
        }
        assert!(bad.is_empty(), "{} textos:\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn fills_by_name_and_by_order() {
        let args = [("0", "a".to_string()), ("n", "7".to_string())];
        assert_eq!(fill("{} y {n}", &args), "a y 7");
        assert_eq!(fill("{n:02} / {0} {{x}}", &args), "7 / a {x}");
        assert_eq!(fill("50 % }", &args), "50 % }");
        let n = 3;
        assert_eq!(tf!("{n:02} de {}, {total}", "x", total = 2 + 2), "03 de x, 4");
    }

    #[test]
    fn locales_map_to_languages() {
        assert_eq!(Language::from_locale("es-AR"), Some(Language::Spanish));
        assert_eq!(Language::from_locale("zh-Hans-CN"), Some(Language::Chinese));
        assert_eq!(Language::from_locale("ko-KR"), None);
    }
}
