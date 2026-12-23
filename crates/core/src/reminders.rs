//! Reminders written in words: "in 20 min take the pizza out" or "at 18 call
//! Ana", in any of Kyse's languages.

/// When to alert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum When {
    /// In this many seconds.
    In(i64),
    /// At that time (minutes since midnight): today or, if it already passed,
    /// tomorrow.
    At { minutes: u32, tomorrow: bool },
}

const AFTER: &[&str] = &["en", "in", "em", "dentro de", "daqui a", "dans", "tra", "fra", "через"];
const TOMORROW: &[&str] = &["manana", "amanha", "tomorrow", "demain", "morgen", "domani", "завтра", "明天", "明日"];
const AT: &[&str] = &["a las", "a la", "as", "at", "um", "alle", "a", "в"];
/// After the number: seconds each one is worth.
const SPANS: &[(&str, i64)] = &[
    ("minutos", 60), ("minuto", 60), ("minutes", 60), ("minute", 60), ("minuten", 60), ("minuti", 60), ("mins", 60), ("min", 60), ("m", 60),
    ("минут", 60), ("минуты", 60), ("минуту", 60), ("мин", 60),
    ("horas", 3600), ("hora", 3600), ("hours", 3600), ("hour", 3600), ("heures", 3600), ("heure", 3600), ("stunden", 3600), ("stunde", 3600),
    ("ore", 3600), ("ora", 3600), ("hs", 3600), ("h", 3600), ("часов", 3600), ("часа", 3600), ("час", 3600),
];
/// Chinese and Japanese: the number goes first and "in", after it.
const SPANS_AFTER: &[(&str, i64)] = &[
    ("分钟后", 60), ("分鐘後", 60), ("分後", 60), ("小时后", 3600), ("時間後", 3600),
];
/// The furthest an "in…" alert can be.
const LONGEST: i64 = 7 * 24 * 3600;

/// `text` starts with `word`, as a whole word.
fn strip_word<'a>(text: &'a str, word: &str) -> Option<&'a str> {
    let rest = text.strip_prefix(word)?;
    let joined = word.chars().next_back().is_some_and(|c| c as u32 >= 0x3000);
    (joined || rest.is_empty() || rest.starts_with(char::is_whitespace)).then(|| rest.trim_start())
}

fn number(text: &str) -> Option<(i64, &str)> {
    let end = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    let n = text[..end].parse().ok().filter(|n| (1..=9999).contains(n))?;
    Some((n, text[end..].trim_start()))
}

fn after(text: &str) -> Option<(When, &str)> {
    let within = |s: i64| (s <= LONGEST).then_some(When::In(s));
    if let Some((n, rest)) = number(text) {
        let (rest, unit) = SPANS_AFTER.iter().find_map(|(w, s)| Some((rest.strip_prefix(w)?, s)))?;
        return Some((within(n * unit)?, rest));
    }
    let rest = AFTER.iter().find_map(|w| strip_word(text, w))?;
    let (n, rest) = number(rest)?;
    let (rest, unit) = SPANS.iter().find_map(|(w, s)| Some((strip_word(rest, w)?, s)))?;
    Some((within(n * unit)?, rest))
}

fn at(text: &str) -> Option<(When, &str)> {
    let day = TOMORROW.iter().find_map(|w| strip_word(text, w));
    let text = day.unwrap_or(text);
    let said = AT.iter().find_map(|w| strip_word(text, w));
    let rest = said.unwrap_or(text);
    let (minutes, rest) = match crate::convert::clock(rest) {
        Some(found) => found,
        // "at 18 call": with these words, the number alone is already the time.
        None if ["a las", "a la", "at", "um", "alle"].iter().any(|w| strip_word(text, w).is_some()) => {
            let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
            let hour: u32 = rest[..end].parse().ok().filter(|h| *h < 24)?;
            let rest = &rest[end..];
            if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
                return None;
            }
            (hour * 60, rest)
        }
        None => return None,
    };
    Some((When::At { minutes, tomorrow: day.is_some() }, rest))
}

/// When and what. It has to say what: "in 20 min" alone isn't a reminder.
pub fn parse(text: &str) -> Option<(When, String)> {
    let text = text.trim();
    // It is understood without accents or capitals, but what is remembered stays as
    // is.
    let folded = crate::fold(text);
    let (when, rest) = after(&folded).or_else(|| at(&folded))?;
    let kept = rest.trim_start_matches([',', ':', '.', ' ', '，', '、']).chars().count();
    // Folding doesn't change the number of letters: what is left at the end is the
    // text.
    let total = text.chars().count();
    if kept == 0 || folded.chars().count() != total {
        return None;
    }
    Some((when, text.chars().skip(total - kept).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn after_a_while() {
        let p = |t: &str| parse(t);
        let after = |s: i64, t: &str| Some((When::In(s), t.to_string()));
        assert_eq!(p("en 20 min sacar la pizza"), after(1200, "sacar la pizza"));
        assert_eq!(p("En 2 horas Llamar a Ñata"), after(7200, "Llamar a Ñata"));
        assert_eq!(p("in 5m tea"), after(300, "tea"));
        assert_eq!(p("dans 1 heure appeler Zoé"), after(3600, "appeler Zoé"));
        assert_eq!(p("через 10 минут чай"), after(600, "чай"));
        assert_eq!(p("20分钟后 关火"), after(1200, "关火"));
        assert_eq!(p("20分後にお茶"), after(1200, "にお茶"));
        assert_eq!(p("en 20 min"), None, "the what is missing");
        assert_eq!(p("en 20 metros girar"), None);
        assert_eq!(p("en 9999 horas nada"), None);
        assert_eq!(p("informe en 20 min"), None);
    }

    #[test]
    fn at_an_hour() {
        let at = |minutes, tomorrow, t: &str| Some((When::At { minutes, tomorrow }, t.to_string()));
        assert_eq!(parse("a las 18 llamar a Ana"), at(1080, false, "llamar a Ana"));
        assert_eq!(parse("a las 6 pm llamar"), at(1080, false, "llamar"));
        assert_eq!(parse("mañana a las 9:30 médico"), at(570, true, "médico"));
        assert_eq!(parse("tomorrow at 9 dentist"), at(540, true, "dentist"));
        assert_eq!(parse("18:30 reunión"), at(1110, false, "reunión"));
        assert_eq!(parse("um 18 Uhr Oma anrufen"), at(1080, false, "Oma anrufen"));
        assert_eq!(parse("à 18h appeler"), at(1080, false, "appeler"));
        for text in ["alle 18 chiama Ana", "às 18h ligar para Ana", "в 18:00 позвонить Ане", "18点 给安娜打电话", "18時 アナに電話", "à 18h appeler Ana", "at 18 call Ana"] {
            assert!(matches!(parse(text), Some((When::At { minutes: 1080, tomorrow: false }, _))), "{text}");
        }
        assert_eq!(parse("a 3 cuadras de casa"), None);
        assert_eq!(parse("a las 30 algo"), None);
        assert_eq!(parse("fotos 2024"), None);
        assert_eq!(parse(""), None);
    }
}
