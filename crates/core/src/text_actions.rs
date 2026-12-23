//! Qué se puede hacer con un texto seleccionado: lo que es (enlace, ruta,
//! correo, cuenta) decide las primeras acciones; después van las de siempre.
//! Todo puro, sin Win32.

/// Una acción para el texto seleccionado.
#[derive(Debug, Clone, PartialEq)]
pub enum TextAction {
    OpenUrl(String),
    /// Una carpeta o un archivo (la app comprueba que existe).
    OpenPath(String),
    Email(String),
    /// El resultado de la cuenta, ya escrito.
    Calc(String),
    Search,
    Translate,
    AskClaude,
    Upper,
    Lower,
    Title,
    SingleLine,
    CopyPlain,
    /// Palabras y caracteres (solo informa).
    Count { words: usize, chars: usize },
}

/// Las acciones para `text`, las más útiles primero. `path_exists` dice si
/// una ruta existe en este PC.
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

/// Un enlace: con esquema o que empieza por `www.`.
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

/// Algo que parece una ruta de Windows (`C:\…`, `\\servidor\…`, `%VAR%\…`),
/// sin comillas alrededor.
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

/// Codifica para ir en una dirección web (`?q=…`).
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

/// Si `t` es una cuenta (`12*3+4`, `(1,5 + 2) / 3`, `2^10`, `15 %`), su
/// resultado escrito como lo escribiría la persona (coma si usó coma).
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
    // Fechas y teléfonos (20/12/2026, 600-123-456) no son cuentas.
    let ops: Vec<char> = src.chars().filter(|c| "+-*/^x×÷·%".contains(*c)).collect();
    if !src.contains(' ') && ops.len() >= 2 && ops.iter().all(|c| *c == ops[0]) && (ops[0] == '-' || ops[0] == '/') {
        return None;
    }
    let comma = src.contains(',') && !src.contains('.');
    let mut p = Parser { s: src.chars().filter(|c| !c.is_whitespace()).collect(), i: 0, comma };
    let v = p.expr()?;
    if p.i != p.s.len() || !v.is_finite() {
        return None;
    }
    Some(format_number(v, comma))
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
            let exp = self.power()?; // a la derecha: 2^3^2 = 2^9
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
        let decimal = if self.comma { ',' } else { '.' };
        while let Some(c) = self.peek() {
            // Con punto decimal, la coma separa miles (1,234.5); con coma, el punto.
            if c.is_ascii_digit() || c == decimal || (c == '.' && self.comma) || (c == ',' && !self.comma) {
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
        assert_eq!(calc("-3 x 4").as_deref(), Some("-12"));
        assert_eq!(calc("1/3").as_deref(), Some("0.3333333333"));
        // No son cuentas.
        assert_eq!(calc("2026"), None);
        assert_eq!(calc("1/0"), None);
        assert_eq!(calc("hola + 1"), None);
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
        assert_eq!(actions("ana@correo.es", never)[0], TextAction::Email("ana@correo.es".into()));
        assert_eq!(actions("C:\\Users", |_| true)[0], TextAction::OpenPath("C:\\Users".into()));
        assert_eq!(actions("C:\\NoExiste", never)[0], TextAction::Search, "una ruta que no existe no se ofrece");
        assert_eq!(actions("3+4", never)[0], TextAction::Calc("7".into()));
        assert!(actions("   ", never).is_empty());
        // Sin letras no hay mayúsculas; en una línea no hay "una sola línea".
        let a = actions("hola mundo", never);
        assert!(a.contains(&TextAction::Upper) && a.contains(&TextAction::Title) && !a.contains(&TextAction::Lower));
        assert!(!a.contains(&TextAction::SingleLine));
        assert!(actions("uno\ndos", never).contains(&TextAction::SingleLine));
        assert_eq!(*a.last().unwrap(), TextAction::Count { words: 2, chars: 10 });
    }

    #[test]
    fn detection_and_helpers() {
        assert_eq!(as_url("https://a.b/c?d=1").as_deref(), Some("https://a.b/c?d=1"));
        assert_eq!(as_url("ver https://a.b"), None);
        assert_eq!(as_email("a@b"), None);
        assert_eq!(as_path("\"D:\\Fotos\\x.jpg\"").as_deref(), Some("D:\\Fotos\\x.jpg"));
        assert_eq!(as_path("%TEMP%\\a").as_deref(), Some("%TEMP%\\a"));
        assert_eq!(as_path("hola"), None);
        assert_eq!(title_case("hola MUNDO ¿qué tal? el-niño"), "Hola Mundo ¿Qué Tal? El-Niño");
        assert_eq!(percent_encode("á b&c"), "%C3%A1%20b%26c");
    }
}
