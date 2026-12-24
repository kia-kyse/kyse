//! What can be done with a selected text: what it is (link, path, email, sum)
//! decides the first actions; then come the usual ones. All pure, without
//! Win32.

/// An action for the selected text.
#[derive(Debug, Clone, PartialEq)]
pub enum TextAction {
    OpenUrl(String),
    /// A folder or a file (the app checks that it exists).
    OpenPath(String),
    Email(String),
    /// The result of the sum, already written out.
    Calc(String),
    Search,
    Translate,
    AskClaude,
    Upper,
    Lower,
    Title,
    SingleLine,
    CopyPlain,
    /// Words and characters (information only).
    Count { words: usize, chars: usize },
}

/// The actions for `text`, most useful first. `path_exists` says whether a path
/// exists on this PC.
pub fn actions(text: &str, path_exists: impl Fn(&str) -> bool) -> Vec<TextAction> {
    let t = text.trim();
    let mut out = Vec::new();
    if t.is_empty() {
        return out;
    }
    if let Some(url) = as_url(t) {
        out.push(TextAction::OpenUrl(url));
    } else if let Some(mail) = as_email(t) {
        out.push(TextAction::Email(mail));
    } else if let Some(path) = as_path(t) {
        if path_exists(&path) {
            out.push(TextAction::OpenPath(path));
        }
    }
    if let Some(result) = calc(t) {
        out.push(TextAction::Calc(result));
    }
    out.extend([TextAction::Search, TextAction::Translate, TextAction::AskClaude]);
    let has_letters = t.chars().any(char::is_alphabetic);
    if has_letters {
        if t.to_uppercase() != t {
            out.push(TextAction::Upper);
        }
        if t.to_lowercase() != t {
            out.push(TextAction::Lower);
        }
        if title_case(t) != t {
            out.push(TextAction::Title);
        }
    }
    if t.contains('\n') || t.contains("  ") {
        out.push(TextAction::SingleLine);
    }
    out.push(TextAction::CopyPlain);
    out.push(TextAction::Count { words: t.split_whitespace().count(), chars: t.chars().count() });
    out
}

/// A link: with a scheme or starting with `www.`.
pub fn as_url(t: &str) -> Option<String> {
    if t.contains(char::is_whitespace) || t.len() > 2048 {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    if (lower.starts_with("https://") || lower.starts_with("http://")) && t.len() > 8 {
        return Some(t.to_string());
    }
    if lower.starts_with("www.") && t[4..].contains('.') {
        return Some(format!("https://{t}"));
    }
    None
}

pub fn as_email(t: &str) -> Option<String> {
    let t = t.strip_prefix("mailto:").unwrap_or(t);
    let (user, domain) = t.split_once('@')?;
    let ok = !user.is_empty()
        && !t.contains(char::is_whitespace)
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
        && !domain.contains('@');
    ok.then(|| t.to_string())
}

/// Something that looks like a Windows path (`C:\…`, `\\server\…`, `%VAR%\…`),
/// without quotes around it.
pub fn as_path(t: &str) -> Option<String> {
    let t = t.trim_matches('"');
    if t.contains('\n') || t.len() > 400 {
        return None;
    }
    let b = t.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/');
    let unc = t.starts_with("\\\\");
    let env = t.starts_with('%') && t[1..].contains('%');
    (drive || unc || env).then(|| t.to_string())
}

/// "hola mundo" → "Hola Mundo".
pub fn title_case(t: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut start = true;
    for c in t.chars() {
        if c.is_alphabetic() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = c.is_whitespace() || c == '-' || c == '(' || c == '"' || c == '¿' || c == '¡';
        }
    }
    out
}

/// Encodes to go in a web address (`?q=…`).
pub fn percent_encode(t: &str) -> String {
    let mut out = String::new();
    for b in t.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// If `t` is a sum (`12*3+4`, `(1,5 + 2) / 3`, `2^10`, `15 %`), its result
/// written the way the person would (a comma if they used a comma).
pub fn calc(t: &str) -> Option<String> {
    if t.len() > 200 {
        return None;
    }
    let src = t.trim().trim_end_matches('=').trim();
    let ok_chars = src.chars().all(|c| c.is_ascii_digit() || " .,+-*/^%()x×÷·".contains(c));
    let has_op = src.chars().skip(1).any(|c| "+-*/^x×÷·%".contains(c));
    let has_digit = src.chars().any(|c| c.is_ascii_digit());
    if !ok_chars || !has_op || !has_digit {
        return None;
    }
    // Dates and phone numbers (20/12/2026, 600-123-456) aren't sums.
    let ops: Vec<char> = src.chars().filter(|c| "+-*/^x×÷·%".contains(*c)).collect();
    if !src.contains(' ') && ops.len() >= 2 && ops.iter().all(|c| *c == ops[0]) && (ops[0] == '-' || ops[0] == '/') {
        return None;
    }
    let comma = decimal_comma(src);
    let mut p = Parser { s: src.chars().filter(|c| !c.is_whitespace()).collect(), i: 0, comma };
    let v = p.expr()?;
    if p.i != p.s.len() || !v.is_finite() {
        return None;
    }
    Some(format_number(v, comma))
}

/// Is the comma the decimal mark of this sum? Whichever number makes it clear
/// decides for all of them; "1,234" alone could be either, and then the language
/// does.
fn decimal_comma(src: &str) -> bool {
    let mut unclear = false;
    for number in src.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')) {
        let Some(last) = number.rfind(['.', ',']) else { continue };
        let comma = number[last..].starts_with(',');
        if number.contains('.') && number.contains(',') {
            return comma;
        }
        // Repeated, it separates thousands: the decimal mark is the other one.
        if number.find(['.', ',']) != Some(last) {
            return !comma;
        }
        if number.len() - last != 4 || last == 0 || last > 3 || number.starts_with('0') {
            return comma;
        }
        unclear = true;
    }
    unclear && crate::i18n::language().decimal_comma()
}

fn format_number(v: f64, comma: bool) -> String {
    let mut s = if v.fract() == 0.0 && v.abs() < 1e15 { format!("{v:.0}") } else { format!("{v:.10}") };
    if s.contains('.') {
        s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if s == "-0" {
        s = "0".into();
    }
    if comma {
        s = s.replace('.', ",");
    }
    s
}

struct Parser {
    s: Vec<char>,
    i: usize,
    comma: bool,
}

impl Parser {
    fn peek(&self) -> Option<char> {
        self.s.get(self.i).copied()
    }

    fn expr(&mut self) -> Option<f64> {
        let mut v = self.term()?;
        while let Some(c) = self.peek() {
            match c {
                '+' => {
                    self.i += 1;
                    v += self.term()?;
                }
                '-' => {
                    self.i += 1;
                    v -= self.term()?;
                }
                _ => break,
            }
        }
        Some(v)
    }

    fn term(&mut self) -> Option<f64> {
        let mut v = self.power()?;
        while let Some(c) = self.peek() {
            match c {
                '*' | 'x' | '×' | '·' => {
                    self.i += 1;
                    v *= self.power()?;
                }
                '/' | '÷' => {
                    self.i += 1;
                    let d = self.power()?;
                    if d == 0.0 {
                        return None;
                    }
                    v /= d;
                }
                _ => break,
            }
        }
        Some(v)
    }

    fn power(&mut self) -> Option<f64> {
        let base = self.unary()?;
        if self.peek() == Some('^') {
            self.i += 1;
            let exp = self.power()?; // to the right: 2^3^2 = 2^9
            return Some(base.powf(exp));
        }
        Some(base)
    }

    fn unary(&mut self) -> Option<f64> {
        match self.peek()? {
            '-' => {
                self.i += 1;
                Some(-self.unary()?)
            }
            '+' => {
                self.i += 1;
                self.unary()
            }
            _ => self.postfix(),
        }
    }

    fn postfix(&mut self) -> Option<f64> {
        let mut v = self.atom()?;
        while self.peek() == Some('%') {
            self.i += 1;
            v /= 100.0;
        }
        Some(v)
    }

    fn atom(&mut self) -> Option<f64> {
        if self.peek()? == '(' {
            self.i += 1;
            let v = self.expr()?;
            if self.peek()? != ')' {
                return None;
            }
            self.i += 1;
            return Some(v);
        }
        let start = self.i;
        while let Some(c) = self.peek() {
            // With a decimal point, the comma separates thousands (1,234.5); with a comma,
            // the point does (1.234,5).
            if c.is_ascii_digit() || c == '.' || c == ',' {
                self.i += 1;
            } else {
                break;
            }
        }
        let raw: String = self.s[start..self.i].iter().collect();
        if raw.is_empty() {
            return None;
        }
        let normal: String = if self.comma {
            raw.chars().filter(|c| *c != '.').map(|c| if c == ',' { '.' } else { c }).collect()
        } else {
            raw.chars().filter(|c| *c != ',').collect()
        };
        normal.parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_are_worked_out() {
        assert_eq!(calc("12*3+4").as_deref(), Some("40"));
        assert_eq!(calc("(1,5 + 2) / 2").as_deref(), Some("1,75"));
        assert_eq!(calc("2^10").as_deref(), Some("1024"));
        assert_eq!(calc("2^3^2").as_deref(), Some("512"));
        assert_eq!(calc("200 * 15%").as_deref(), Some("30"));
        assert_eq!(calc("10 / 4 =").as_deref(), Some("2.5"));
        assert_eq!(calc("1,234.5 + 1").as_deref(), Some("1235.5"));
        assert_eq!(calc("1.234,5 + 1").as_deref(), Some("1235,5"));
        assert_eq!(calc("1,234,567 + 1").as_deref(), Some("1234568"));
        assert_eq!(calc("1.234.567 + 0,5").as_deref(), Some("1234567,5"));
        assert_eq!(calc("1,234 * 2").as_deref(), Some("2468"));
        assert_eq!(calc("0,125 * 2").as_deref(), Some("0,25"));
        assert_eq!(calc("3.142 * 2").as_deref(), Some("6.284"));
        assert_eq!(calc("-3 x 4").as_deref(), Some("-12"));
        assert_eq!(calc("1/3").as_deref(), Some("0.3333333333"));
        // They aren't sums.
        assert_eq!(calc("2026"), None);
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("hello + 1"), None);
        assert_eq!(calc("-5"), None);
        assert_eq!(calc("(1+2"), None);
        assert_eq!(calc("20/12/2026"), None);
        assert_eq!(calc("600-123-456"), None);
        assert_eq!(calc("10 - 5 - 2").as_deref(), Some("3"));
    }

    #[test]
    fn what_the_text_is_comes_first() {
        let never = |_: &str| false;
        assert_eq!(actions("www.kyse.app", never)[0], TextAction::OpenUrl("https://www.kyse.app".into()));
        assert_eq!(actions("ana@example.com", never)[0], TextAction::Email("ana@example.com".into()));
        assert_eq!(actions("C:\\Users", |_| true)[0], TextAction::OpenPath("C:\\Users".into()));
        assert_eq!(actions("C:\\DoesNotExist", never)[0], TextAction::Search, "a path that doesn't exist isn't offered");
        assert_eq!(actions("3+4", never)[0], TextAction::Calc("7".into()));
        assert!(actions("   ", never).is_empty());
        // Without letters there are no capitals; on one line there is no "single line".
        let a = actions("hello world", never);
        assert!(a.contains(&TextAction::Upper) && a.contains(&TextAction::Title) && !a.contains(&TextAction::Lower));
        assert!(!a.contains(&TextAction::SingleLine));
        assert!(actions("one\ntwo", never).contains(&TextAction::SingleLine));
        assert_eq!(*a.last().unwrap(), TextAction::Count { words: 2, chars: 11 });
    }

    #[test]
    fn detection_and_helpers() {
        assert_eq!(as_url("https://a.b/c?d=1").as_deref(), Some("https://a.b/c?d=1"));
        assert_eq!(as_url("ver https://a.b"), None);
        assert_eq!(as_email("a@b"), None);
        assert_eq!(as_path("\"D:\\Photos\\x.jpg\"").as_deref(), Some("D:\\Photos\\x.jpg"));
        assert_eq!(as_path("%TEMP%\\a").as_deref(), Some("%TEMP%\\a"));
        assert_eq!(as_path("hello"), None);
        assert_eq!(title_case("hola MUNDO ¿qué tal? el-niño"), "Hola Mundo ¿Qué Tal? El-Niño");
        assert_eq!(percent_encode("á b&c"), "%C3%A1%20b%26c");
    }
}
