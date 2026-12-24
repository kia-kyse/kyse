//! Rename several files with a short pattern:
//!
//! - `old>new` changes that piece in each name (ignoring case).
//! - `*` is the current name and `#` a number (`##` = 01, 02…).
//! - Text without `*`, `#` or `>`: that name and, if there are several files, "
//!   1", " 2"… after it.
//!
//! The extension never changes. `*` and `>` can't be in a Windows file name, so
//! they aren't confused with normal text.

/// Characters Windows doesn't allow in a name.
const INVALID: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// New names for `items` (name and whether it is a folder), in the same order.
/// With an empty pattern, the current ones.
pub fn preview(items: &[(&str, bool)], pattern: &str) -> Vec<String> {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return items.iter().map(|(n, _)| n.to_string()).collect();
    }
    let count = items.len();
    items
        .iter()
        .enumerate()
        .map(|(i, (name, dir))| {
            let (stem, ext) = split(name, *dir);
            let new_stem = if let Some((old, new)) = pattern.split_once('>') {
                replace_ci(stem, old, new)
            } else if pattern.contains('*') || pattern.contains('#') {
                fill(pattern, stem, i + 1)
            } else if count > 1 {
                format!("{pattern} {}", i + 1)
            } else {
                pattern.to_string()
            };
            // Windows doesn't accept spaces or dots at the end.
            let new_stem = new_stem.trim_end_matches([' ', '.']).trim_start();
            format!("{new_stem}{ext}")
        })
        .collect()
}

/// Why it can't be applied (`None` if it can). `exists` says whether something
/// with that name is already in the folder.
pub fn problem(old: &[&str], new: &[String], exists: impl Fn(&str) -> bool) -> Option<String> {
    if old.iter().zip(new).all(|(a, b)| *a == b) {
        return Some(t!("Type how you want them to be named").into());
    }
    for (old, name) in old.iter().zip(new) {
        // With only the extension left (".jpg") it has no name either.
        let bare = name == split(old, false).1;
        if name.trim().is_empty() || name == "." || bare {
            return Some(t!("A file would be left without a name").into());
        }
        if name.contains(INVALID) {
            return Some(t!("A name can't contain \\ / : * ? \" < > |").into());
        }
    }
    let lower: Vec<String> = new.iter().map(|n| n.to_lowercase()).collect();
    for (i, name) in lower.iter().enumerate() {
        if lower[..i].contains(name) {
            return Some(tf!("Two files would be named “{}”", new[i]));
        }
    }
    let old_lower: Vec<String> = old.iter().map(|n| n.to_lowercase()).collect();
    for (name, low) in new.iter().zip(&lower) {
        if !old_lower.contains(low) && exists(name) {
            return Some(tf!("There's already something named “{name}”"));
        }
    }
    None
}

/// Name without extension, and extension with its dot (folders have none).
fn split(name: &str, dir: bool) -> (&str, &str) {
    if dir {
        return (name, "");
    }
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

fn fill(pattern: &str, stem: &str, n: usize) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '*' => out.push_str(stem),
            '#' => {
                let mut width = 1;
                while chars.peek() == Some(&'#') {
                    chars.next();
                    width += 1;
                }
                out.push_str(&format!("{n:0width$}"));
            }
            c => out.push(c),
        }
    }
    out
}

fn replace_ci(text: &str, old: &str, new: &str) -> String {
    if old.is_empty() {
        return text.to_string();
    }
    let lower_text = text.to_lowercase();
    let lower_old = old.to_lowercase();
    // If changing to lower case changes the lengths (rare), ignoring case isn't
    // possible.
    let same_places = |t: &str| t.chars().all(|c| c.to_lowercase().map(char::len_utf8).sum::<usize>() == c.len_utf8());
    if !same_places(text) || !same_places(old) {
        return text.replace(old, new);
    }
    let mut out = String::new();
    let mut last = 0;
    for (i, _) in lower_text.match_indices(&lower_old) {
        out.push_str(&text[last..i]);
        out.push_str(new);
        last = i + old.len();
    }
    out.push_str(&text[last..]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(names: &[&'static str]) -> Vec<(&'static str, bool)> {
        names.iter().map(|n| (*n, false)).collect()
    }

    #[test]
    fn plain_text_numbers_several_files() {
        let f = files(&["IMG_1.jpg", "IMG_2.JPG"]);
        assert_eq!(preview(&f, "Beach"), ["Beach 1.jpg", "Beach 2.JPG"]);
        assert_eq!(preview(&f[..1], "Beach"), ["Beach.jpg"]);
    }

    #[test]
    fn placeholders_and_padding() {
        let f = files(&["a.txt", "b.txt"]);
        assert_eq!(preview(&f, "trip *"), ["trip a.txt", "trip b.txt"]);
        assert_eq!(preview(&f, "photo ##"), ["photo 01.txt", "photo 02.txt"]);
        assert_eq!(preview(&f, "#-*"), ["1-a.txt", "2-b.txt"]);
    }

    #[test]
    fn replace_ignores_case_and_keeps_extension() {
        let f = files(&["IMG_001.jpg", "notes img.img"]);
        assert_eq!(preview(&f, "img>Beach"), ["Beach_001.jpg", "notes Beach.img"]);
        assert_eq!(preview(&f, "_>"), ["IMG001.jpg", "notes img.img"]);
    }

    #[test]
    fn letters_that_change_size_do_not_break_it() {
        // "Ⱥ" grows in lower case and "K" (kelvin) shrinks: the total stays the same.
        assert_eq!(preview(&[("ȺȺ\u{212a}ñ.txt", false)], "ñ>n"), ["ȺȺ\u{212a}n.txt"]);
    }

    #[test]
    fn folders_and_dotfiles_have_no_extension() {
        assert_eq!(preview(&[("v1.2", true)], "v2"), ["v2"]);
        assert_eq!(preview(&[(".gitignore", false)], "*.bak"), [".gitignore.bak"]);
    }

    #[test]
    fn trailing_spaces_and_dots_are_trimmed() {
        assert_eq!(preview(&files(&["a.txt"]), "new. "), ["new.txt"]);
    }

    #[test]
    fn problems_are_reported() {
        let old = ["a.txt", "b.txt"];
        let none = |_: &str| false;
        assert!(problem(&old, &["a.txt".into(), "b.txt".into()], none).is_some());
        assert!(problem(&old, &["x.txt".into(), "X.TXT".into()], none).unwrap().contains("Two files"));
        assert!(problem(&old, &["x?.txt".into(), "y.txt".into()], none).is_some());
        assert!(problem(&old, &["c.txt".into(), "d.txt".into()], |n| n == "d.txt").unwrap().contains("There's already"));
        // Taking out the whole name leaves just ".txt"; a file can be called ".env".
        let left = preview(&files(&["a.txt", "b.txt"]), "a>");
        assert!(problem(&old, &left, none).unwrap().contains("without a name"));
        assert_eq!(problem(&["env"], &[".env".into()], none), None);
        // Swapping names among themselves is allowed.
        assert_eq!(problem(&old, &["b.txt".into(), "a.txt".into()], |_| true), None);
    }
}
