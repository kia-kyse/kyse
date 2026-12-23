//! El buscador de funciones: por su nombre, por lo que hacen o por palabras
//! parecidas («pantallazo» encuentra Captura rápida), con erratas y en el
//! idioma elegido o en inglés.

use std::sync::OnceLock;

use crate::i18n::{language, tr, tr_in, Language};
use crate::modules::Module;

/// Palabras que no ayudan a elegir. Si se escribe solo una de estas, cuenta.
const FILLER: &[&str] = &[
    "sacar", "tomar", "usar", "poner", "se", "no", "me", "take", "make", "get",
    "a", "al", "con", "de", "del", "el", "en", "la", "las", "lo", "los", "mi", "mis", "o", "para", "por", "que", "un", "una", "y", "como", "quiero", "hacer",
    "an", "and", "for", "how", "i", "in", "my", "of", "on", "or", "the", "to", "with", "want",
    "da", "do", "das", "dos", "com", "e", "em", "meu", "minha", "no", "na", "os", "um", "uma",
    "au", "avec", "des", "du", "et", "le", "les", "mon", "ma", "mes", "pour", "sur", "une",
    "der", "den", "die", "ein", "eine", "fur", "im", "mein", "meine", "mit", "und", "zu",
    "di", "gli", "i", "il", "mio", "mia", "per", "un",
    "в", "для", "и", "как", "мой", "на", "с",
];

/// Dónde coincide, de mejor a peor.
const NAME: u32 = 0;
const KEYWORD: u32 = 1;
const DESCRIPTION: u32 = 2;
const ENGLISH: u32 = 2;
const CATEGORY: u32 = 4;
/// Lo que suma una errata: más que cualquier parecido de familia.
const TYPO: u32 = 8;

/// Una función encontrada. `exact`: lo escrito está tal cual en su nombre o
/// en su descripción; si no, está relacionada.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub module: Module,
    pub exact: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Care {
    /// Palabras enteras, su principio o su familia.
    Exact,
    /// También con una errata.
    Typos,
}

fn words(text: &str) -> Vec<String> {
    crate::fold(text).split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_string).collect()
}

/// Chino y japonés no separan las palabras con espacios.
fn joined(word: &str) -> bool {
    word.chars().any(|c| c as u32 >= 0x3000)
}

/// Cuánto se aleja la palabra escrita de una de la función (0: es ella o
/// empieza así).
fn distance(word: &str, token: &str, care: Care) -> Option<u32> {
    if token.starts_with(word) {
        return Some(0);
    }
    if joined(word) || joined(token) {
        let inside = token.contains(word) || (token.chars().count() > 1 && word.contains(token));
        return inside.then_some(1);
    }
    let (a, b): (Vec<char>, Vec<char>) = (word.chars().collect(), token.chars().collect());
    // De la misma familia: capturar y captura, silenciar y silencio.
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let longest = a.len().max(b.len());
    if same >= 4 && longest - same <= 3 && same * 10 >= longest * 6 {
        return Some(1 + (longest - same) as u32);
    }
    let allowed = match a.len().min(b.len()) {
        _ if care == Care::Exact => return None,
        0..=4 => return None,
        5..=7 => 1,
        _ => 2,
    };
    // Una errata vale también a medio escribir: se compara con el principio.
    let cut = b.len().min(a.len() + 1);
    [b.len(), cut, cut.saturating_sub(1)].into_iter().any(|n| typos(&a, &b[..n]) <= allowed).then_some(TYPO)
}

/// Letras cambiadas, de más, de menos o del revés entre dos palabras.
fn typos(a: &[char], b: &[char]) -> usize {
    let mut before: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let changed = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + changed);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before[j - 2] + 1);
            }
            row.push(best);
        }
        before = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

/// Las palabras de una función, con lo que cuesta encontrarla por ahí.
struct Entry {
    module: Module,
    tokens: Vec<(String, u32)>,
    /// Cuántas de las primeras son de su nombre, su descripción y su categoría.
    own: usize,
}

impl Entry {
    /// Todas las palabras están, tal cual, en su nombre o su descripción.
    fn says(&self, asked: &[String]) -> bool {
        asked.iter().all(|w| {
            let here = |(token, base): &(String, u32)| (*base == NAME || *base == DESCRIPTION) && (token.starts_with(w.as_str()) || (joined(w) && token.contains(w.as_str())));
            self.own().any(here)
        })
    }

    /// Las de su nombre, lo que hace y su categoría, sin las parecidas.
    fn own(&self) -> impl Iterator<Item = &(String, u32)> {
        self.tokens[..self.own].iter()
    }
}

fn entries() -> Vec<Entry> {
    static IN_ENGLISH: OnceLock<Vec<Vec<String>>> = OnceLock::new();
    let english = IN_ENGLISH.get_or_init(|| Module::ALL.iter().map(|m| words(tr_in(Language::English, m.keywords()))).collect());
    let current = language();
    Module::ALL
        .into_iter()
        .zip(english)
        .map(|(module, english)| {
            let parts = [(module.label(), NAME), (module.description(), DESCRIPTION), (module.category(), CATEGORY)];
            let mut tokens: Vec<(String, u32)> = parts.into_iter().flat_map(|(text, cost)| words(text).into_iter().map(move |w| (w, cost))).collect();
            let own = tokens.len();
            tokens.extend(words(tr(module.keywords())).into_iter().map(|w| (w, KEYWORD)));
            if current != Language::English {
                tokens.extend(english.iter().map(|w| (w.clone(), ENGLISH)));
            }
            Entry { module, tokens, own }
        })
        .filter(|entry| entry.module.available())
        .collect()
}

fn cost(entry: &Entry, word: &str, care: Care) -> Option<u32> {
    entry.tokens.iter().filter_map(|(token, base)| Some(base + distance(word, token, care)?)).min()
}

/// Las funciones que encajan con lo escrito: primero las exactas y después
/// las relacionadas, de más a menos parecidas. Tienen que encajar todas las
/// palabras; si ninguna función las tiene todas, se perdonan erratas y, por
/// último, basta con alguna.
pub fn modules(query: &str) -> Vec<Match> {
    let all = words(query);
    let useful: Vec<String> = all.iter().filter(|w| !FILLER.contains(&w.as_str())).cloned().collect();
    let asked = if useful.is_empty() { all } else { useful };
    if asked.is_empty() {
        return Vec::new();
    }
    let entries = entries();
    for care in [Care::Exact, Care::Typos] {
        let mut found: Vec<(bool, u32, Module)> = entries
            .iter()
            .filter_map(|e| {
                let cost = asked.iter().map(|w| cost(e, w, care)).sum::<Option<u32>>()?;
                Some((!e.says(&asked), cost, e.module))
            })
            .collect();
        if !found.is_empty() {
            // Estable: a igual parecido, el orden de siempre.
            found.sort_by_key(|(related, cost, _)| (*related, *cost));
            return found.into_iter().map(|(related, _, module)| Match { module, exact: !related }).collect();
        }
    }
    let mut found: Vec<(usize, u32, Module)> = entries
        .iter()
        .filter_map(|e| {
            let costs: Vec<u32> = asked.iter().filter(|w| joined(w) || w.chars().count() > 2).filter_map(|w| cost(e, w, Care::Typos)).collect();
            (!costs.is_empty()).then(|| (asked.len() - costs.len(), costs.iter().sum(), e.module))
        })
        .collect();
    found.sort_by_key(|(missing, cost, _)| (*missing, *cost));
    found.into_iter().map(|(_, _, module)| Match { module, exact: false }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_by_name_meaning_and_typos() {
        let first = |q: &str| modules(q).first().map(|m| m.module);
        for (query, module) in [
            ("captura rápida", Module::Capture),
            ("pantallazo", Module::Capture),
            ("screenshot", Module::Capture),
            ("sacar pantallazos", Module::Capture),
            ("dark mode", Module::AutoTheme),
            ("modo noche", Module::AutoTheme),
            ("cafeina", Module::KeepAwake),
            ("que no se duerma", Module::KeepAwake),
            ("pendrive", Module::EjectUsb),
            ("celular", Module::ShareToPhone),
            ("OCR", Module::CopyText),
            ("achicar fotos", Module::ConvertImages),
            ("traducir", Module::TextActions),
            ("karaoke", Module::Lyrics),
            ("programa colgado", Module::Processes),
            ("renombrar", Module::BulkRename),
            ("cuentagotas", Module::ColorPicker),
            ("silenciar", Module::MuteMic),
            ("portapaples", Module::ClipboardHistory),
            ("recordatroio", Module::Reminders),
            ("pomodoro", Module::Timer),
            ("Dock", Module::Dock),
        ] {
            assert_eq!(first(query), Some(module), "{query}: {:?}", modules(query));
        }
        // Lo relacionado también sale, detrás.
        let sound: Vec<Module> = modules("auriculares").iter().map(|m| m.module).collect();
        assert!([Module::BluetoothAudio, Module::SwitchOutput, Module::FollowOutput].iter().all(|m| sound.contains(m)), "{sound:?}");
        assert!(sound.len() < 10, "{sound:?}");
        assert_eq!(modules("brillo")[0], Match { module: Module::MonitorControl, exact: true });
        assert!(modules("pantallazo").iter().all(|m| !m.exact));
    }

    #[test]
    fn nonsense_finds_nothing_and_blank_is_not_a_search() {
        for query in ["", "  ", "?!", "xyzzy", "qqqqqqqq"] {
            assert!(modules(query).is_empty(), "{query}: {:?}", modules(query));
        }
    }

    #[test]
    fn close_words() {
        assert_eq!(distance("cap", "captura", Care::Exact), Some(0));
        assert_eq!(distance("capturar", "captura", Care::Exact), Some(2));
        assert_eq!(distance("captrua", "captura", Care::Exact), None);
        assert_eq!(distance("captrua", "captura", Care::Typos), Some(TYPO));
        assert_eq!(distance("color", "reloj", Care::Typos), None);
        assert_eq!(distance("截图工具", "截图", Care::Exact), Some(1));
        assert_eq!(typos(&['a', 'b'], &['b', 'a']), 1);
    }

    /// En cada idioma, cada función se encuentra con sus propias palabras.
    #[test]
    fn every_language_finds_each_feature_by_its_words() {
        for language in Language::ALL {
            for module in Module::ALL {
                let keywords = tr_in(language, module.keywords());
                let tokens = words(keywords);
                assert!(tokens.len() >= 4, "{language:?} {module:?}: pocas palabras");
                let entry = Entry { module, tokens: tokens.iter().map(|w| (w.clone(), KEYWORD)).collect(), own: 0 };
                assert!(tokens.iter().all(|w| cost(&entry, w, Care::Exact) == Some(KEYWORD)), "{language:?} {module:?}");
            }
        }
    }
}
