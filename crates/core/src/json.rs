//! Just enough JSON to read a single value or change one field in someone
//! else's file without touching the rest: not the order, the spaces or anything
//! it doesn't understand.

use std::ops::Range;

/// A field of an object: where its name is and where its value is.
struct Member {
    name: Range<usize>,
    value: Range<usize>,
}

struct Scan<'a> {
    text: &'a [u8],
    at: usize,
}

impl Scan<'_> {
    fn space(&mut self) {
        while self.text.get(self.at).is_some_and(u8::is_ascii_whitespace) {
            self.at += 1;
        }
    }

    fn eat(&mut self, c: u8) -> Option<()> {
        self.space();
        (self.text.get(self.at) == Some(&c)).then(|| self.at += 1)
    }

    fn string(&mut self) -> Option<Range<usize>> {
        self.eat(b'"')?;
        let start = self.at - 1;
        loop {
            match self.text.get(self.at)? {
                b'"' => {
                    self.at += 1;
                    return Some(start..self.at);
                }
                b'\\' => self.at += 2,
                _ => self.at += 1,
            }
        }
    }

    /// Skips a whole value.
    fn value(&mut self) -> Option<Range<usize>> {
        self.space();
        let start = self.at;
        match self.text.get(self.at)? {
            b'"' => return self.string(),
            b'{' => {
                self.members()?;
            }
            b'[' => {
                self.at += 1;
                if self.eat(b']').is_none() {
                    loop {
                        self.value()?;
                        if self.eat(b']').is_some() {
                            break;
                        }
                        self.eat(b',')?;
                    }
                }
            }
            _ => {
                while self.text.get(self.at).is_some_and(|c| c.is_ascii_alphanumeric() || b"+-.".contains(c)) {
                    self.at += 1;
                }
                let word = &self.text[start..self.at];
                let ok = matches!(word, b"true" | b"false" | b"null") || std::str::from_utf8(word).is_ok_and(|w| w.parse::<f64>().is_ok());
                if !ok {
                    return None;
                }
            }
        }
        Some(start..self.at)
    }

    fn members(&mut self) -> Option<Vec<Member>> {
        self.eat(b'{')?;
        let mut out = Vec::new();
        if self.eat(b'}').is_some() {
            return Some(out);
        }
        loop {
            self.space();
            let name = self.string()?;
            self.eat(b':')?;
            out.push(Member { name, value: self.value()? });
            if self.eat(b'}').is_some() {
                return Some(out);
            }
            self.eat(b',')?;
        }
    }
}

/// The fields of an object that takes up the whole text; `None` if it isn't
/// JSON.
fn object(text: &str) -> Option<Vec<Member>> {
    let mut scan = Scan { text: text.as_bytes(), at: 0 };
    let members = scan.members()?;
    scan.space();
    (scan.at == text.len()).then_some(members)
}

/// The value of a field, as it is written.
pub fn get<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let text = text.trim_start_matches('\u{feff}');
    let member = object(text)?.into_iter().find(|m| string(&text[m.name.clone()]).as_deref() == Some(key))?;
    Some(&text[member.value])
}

/// A field inside others: `["rate_limits", "five_hour"]`.
pub fn path<'a>(text: &'a str, keys: &[&str]) -> Option<&'a str> {
    keys.iter().try_fold(text, |t, key| get(t, key))
}

/// A JSON text (with its quotes), unescaped.
pub fn string(raw: &str) -> Option<String> {
    let inside = raw.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            't' => out.push('\t'),
            'r' => out.push('\r'),
            'b' => out.push('\u{8}'),
            'f' => out.push('\u{c}'),
            'u' => {
                let mut unit = || u16::from_str_radix(&chars.by_ref().take(4).collect::<String>(), 16).ok();
                let first = unit()?;
                let mut units = vec![first];
                if (0xD800..0xDC00).contains(&first) {
                    let skip: String = chars.by_ref().take(2).collect();
                    if skip != "\\u" {
                        return None;
                    }
                    units.push(u16::from_str_radix(&chars.by_ref().take(4).collect::<String>(), 16).ok()?);
                }
                out.push_str(&String::from_utf16(&units).ok()?);
            }
            other => out.push(other),
        }
    }
    Some(out)
}

/// A text as a JSON string, with quotes.
pub fn quote(text: &str) -> String {
    let mut out = String::from('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The same text with that field changed, added at the end or (`None`) removed.
/// `None` if it isn't a valid JSON object: then it is better not to touch it.
pub fn set(text: &str, key: &str, value: Option<&str>) -> Option<String> {
    let bom = if text.starts_with('\u{feff}') { "\u{feff}" } else { "" };
    let text = &text[bom.len()..];
    let members = object(text)?;
    let found = members.iter().position(|m| string(&text[m.name.clone()]).as_deref() == Some(key));
    let edited = match (found, value) {
        (Some(i), Some(value)) => replace(text, members[i].value.clone(), value),
        (None, None) => text.to_string(),
        (None, Some(value)) => {
            let line = format!("{}: {value}", quote(key));
            match members.last() {
                Some(last) => replace(text, last.value.end..last.value.end, &format!(",{}{line}", indent(text, last.name.start))),
                None => {
                    let open = text.find('{')?;
                    let close = text.rfind('}')?;
                    replace(text, open + 1..close, &format!("\n  {line}\n"))
                }
            }
        }
        // It goes together with the comma that separates it from its neighbor.
        (Some(i), None) => {
            let range = match (i.checked_sub(1).map(|p| &members[p]), members.get(i + 1)) {
                (Some(before), _) => before.value.end..members[i].value.end,
                (None, Some(after)) => members[i].name.start..after.name.start,
                (None, None) => members[i].name.start..members[i].value.end,
            };
            replace(text, range, "")
        }
    };
    object(&edited)?;
    Some(format!("{bom}{edited}"))
}

fn replace(text: &str, range: Range<usize>, with: &str) -> String {
    format!("{}{with}{}", &text[..range.start], &text[range.end..])
}

/// The line break and indentation right before `at`.
fn indent(text: &str, at: usize) -> &str {
    let start = text[..at].trim_end().len();
    if start == at { " " } else { &text[start..at] }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SETTINGS: &str = "{\n  \"model\": \"opus\",\n  \"permissions\": {\n    \"allow\": [\"Bash(ls:*)\", \"a \\\" }\"]\n  }\n}\n";

    #[test]
    fn values_are_found_by_path() {
        let text = r#"{"a":{"b":[1,{"x":2}],"used":41.5},"c":null}"#;
        assert_eq!(path(text, &["a", "used"]), Some("41.5"));
        assert_eq!(path(text, &["a", "x"]), None, "only the ones in that object");
        assert_eq!(get(text, "c"), Some("null"));
        assert_eq!(get("{\"a\":1", "a"), None);
        assert_eq!(string(r#""\u00f1 \ud83d\ude00 \\ \"""#).as_deref(), Some("ñ 😀 \\ \""));
        assert_eq!(string(&quote("ñ\\\"\n\u{1}")).as_deref(), Some("ñ\\\"\n\u{1}"));
    }

    #[test]
    fn a_field_comes_and_goes_without_touching_the_rest() {
        let with = set(SETTINGS, "statusLine", Some("{\"type\": \"command\"}")).unwrap();
        assert!(with.ends_with("  },\n  \"statusLine\": {\"type\": \"command\"}\n}\n"), "{with}");
        assert_eq!(set(&with, "statusLine", None).unwrap(), SETTINGS);
        let other = set(&with, "statusLine", Some("1")).unwrap();
        assert_eq!(get(&other, "statusLine"), Some("1"));
        // The first one, the only one and the empty one.
        assert_eq!(get(&set(SETTINGS, "model", None).unwrap(), "model"), None);
        assert_eq!(set("{\"a\": 1}", "a", None).unwrap(), "{}");
        assert_eq!(set("{}", "a", Some("1")).unwrap(), "{\n  \"a\": 1\n}");
        assert_eq!(set("\u{feff}{}", "a", None).unwrap(), "\u{feff}{}");
    }

    #[test]
    fn broken_files_are_left_alone() {
        for bad in ["", "{", "{\"a\": }", "{\"a\": 1,}", "// note\n{}", "{\"a\": 1} x", "[1]", "{\"a\": tru}"] {
            assert_eq!(set(bad, "b", Some("1")), None, "{bad}");
        }
    }
}
