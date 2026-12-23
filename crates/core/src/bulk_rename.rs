//! Cambiar el nombre a varios archivos con un patrón corto:
//!
//! - `viejo>nuevo` cambia ese trozo en cada nombre (sin mirar mayúsculas).
//! - `*` es el nombre de ahora y `#` un número (`##` = 01, 02…).
//! - Texto sin `*`, `#` ni `>`: ese nombre, y si hay varios archivos, " 1",
//!   " 2"… detrás.
//!
//! La extensión no cambia nunca. `*` y `>` no pueden ir en un nombre de
//! archivo de Windows, así que no se confunden con texto normal.

/// Caracteres que Windows no deja poner en un nombre.
const INVALID: &[char] = &['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// Nombres nuevos para `items` (nombre y si es carpeta), en el mismo orden.
/// Con el patrón vacío, los de ahora.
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
            // Windows no admite espacios ni puntos al final.
            let new_stem = new_stem.trim_end_matches([' ', '.']).trim_start();
            format!("{new_stem}{ext}")
        })
        .collect()
}

/// Por qué no se puede aplicar (`None` si se puede). `exists` dice si ya hay
/// algo con ese nombre en la carpeta.
pub fn problem(old: &[&str], new: &[String], exists: impl Fn(&str) -> bool) -> Option<String> {
    if old.iter().zip(new).all(|(a, b)| *a == b) {
        return Some(t!("Escribe cómo quieres que se llamen").into());
    }
    for name in new {
        if name.trim().is_empty() || name.starts_with('.') && name.len() <= 1 {
            return Some(t!("Algún archivo se quedaría sin nombre").into());
        }
        if name.contains(INVALID) {
            return Some(t!("Un nombre no puede llevar \\ / : * ? \" < > |").into());
        }
    }
    let lower: Vec<String> = new.iter().map(|n| n.to_lowercase()).collect();
    for (i, name) in lower.iter().enumerate() {
        if lower[..i].contains(name) {
            return Some(tf!("Dos archivos se llamarían «{}»", new[i]));
        }
    }
    let old_lower: Vec<String> = old.iter().map(|n| n.to_lowercase()).collect();
    for (name, low) in new.iter().zip(&lower) {
        if !old_lower.contains(low) && exists(name) {
            return Some(tf!("Ya hay algo que se llama «{name}»"));
        }
    }
    None
}

/// Nombre sin extensión y extensión con su punto (las carpetas no tienen).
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
    // Si cambiar a minúsculas cambia las longitudes (raro), sin mirar mayúsculas no se puede.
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
        assert_eq!(preview(&f, "Playa"), ["Playa 1.jpg", "Playa 2.JPG"]);
        assert_eq!(preview(&f[..1], "Playa"), ["Playa.jpg"]);
    }

    #[test]
    fn placeholders_and_padding() {
        let f = files(&["a.txt", "b.txt"]);
        assert_eq!(preview(&f, "viaje *"), ["viaje a.txt", "viaje b.txt"]);
        assert_eq!(preview(&f, "foto ##"), ["foto 01.txt", "foto 02.txt"]);
        assert_eq!(preview(&f, "#-*"), ["1-a.txt", "2-b.txt"]);
    }

    #[test]
    fn replace_ignores_case_and_keeps_extension() {
        let f = files(&["IMG_001.jpg", "notas img.img"]);
        assert_eq!(preview(&f, "img>Playa"), ["Playa_001.jpg", "notas Playa.img"]);
        assert_eq!(preview(&f, "_>"), ["IMG001.jpg", "notas img.img"]);
    }

    #[test]
    fn letters_that_change_size_do_not_break_it() {
        // «Ⱥ» crece en minúsculas y «K» (kelvin) encoge: el total queda igual.
        assert_eq!(preview(&[("ȺȺ\u{212a}ñ.txt", false)], "ñ>n"), ["ȺȺ\u{212a}n.txt"]);
    }

    #[test]
    fn folders_and_dotfiles_have_no_extension() {
        assert_eq!(preview(&[("v1.2", true)], "v2"), ["v2"]);
        assert_eq!(preview(&[(".gitignore", false)], "*.bak"), [".gitignore.bak"]);
    }

    #[test]
    fn trailing_spaces_and_dots_are_trimmed() {
        assert_eq!(preview(&files(&["a.txt"]), "nuevo. "), ["nuevo.txt"]);
    }

    #[test]
    fn problems_are_reported() {
        let old = ["a.txt", "b.txt"];
        let none = |_: &str| false;
        assert!(problem(&old, &["a.txt".into(), "b.txt".into()], none).is_some());
        assert!(problem(&old, &["x.txt".into(), "X.TXT".into()], none).unwrap().contains("Dos archivos"));
        assert!(problem(&old, &["x?.txt".into(), "y.txt".into()], none).is_some());
        assert!(problem(&old, &["c.txt".into(), "d.txt".into()], |n| n == "d.txt").unwrap().contains("Ya hay"));
        // Intercambiar nombres entre ellos sí se puede.
        assert_eq!(problem(&old, &["b.txt".into(), "a.txt".into()], |_| true), None);
    }
}
