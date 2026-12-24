//! Rename several files from File Explorer: a preview in the launcher while the
//! pattern is typed and, with Enter, it is applied.

use std::path::{Path, PathBuf};

use kyse_core::bulk_rename::{preview, problem};
use kyse_ui::PickerItem;
use windows::core::HSTRING;
use windows::Win32::UI::Shell::StrCmpLogicalW;

use kyse_ui::glyph;

/// Rows shown at once as a preview.
const SHOWN: usize = 60;

pub struct Pending {
    paths: Vec<PathBuf>,
}

impl Pending {
    pub fn new(mut paths: Vec<PathBuf>) -> Option<Self> {
        paths.retain(|p| p.file_name().is_some() && p.parent().is_some());
        // Only those in one folder (search results can come from several).
        let dir = paths.first()?.parent()?.to_path_buf();
        paths.retain(|p| p.parent() == Some(dir.as_path()));
        // The way File Explorer shows them sorted by name: 2 goes before 10.
        let mut named: Vec<(HSTRING, PathBuf)> = paths.into_iter().map(|p| (HSTRING::from(p.file_name().unwrap_or_default()), p)).collect();
        named.sort_by(|(a, _), (b, _)| unsafe { StrCmpLogicalW(a, b) }.cmp(&0));
        let paths: Vec<PathBuf> = named.into_iter().map(|(_, p)| p).collect();
        (!paths.is_empty()).then_some(Self { paths })
    }

    fn names(&self) -> Vec<String> {
        self.paths.iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect()
    }

    fn new_names(&self, pattern: &str) -> Vec<String> {
        let names = self.names();
        let items: Vec<(&str, bool)> = names.iter().zip(&self.paths).map(|(n, p)| (n.as_str(), p.is_dir())).collect();
        preview(&items, pattern)
    }

    fn check(&self, pattern: &str) -> Result<Vec<String>, String> {
        let names = self.names();
        let new = self.new_names(pattern);
        let old: Vec<&str> = names.iter().map(String::as_str).collect();
        let dir = self.paths[0].parent().map(Path::to_path_buf).unwrap_or_default();
        match problem(&old, &new, |name| dir.join(name).exists()) {
            Some(text) => Err(text),
            None => Ok(new),
        }
    }

    /// Launcher rows for what was typed.
    pub fn rows(&self, pattern: &str) -> Vec<PickerItem> {
        let names = self.names();
        let new = self.new_names(pattern);
        let head = match self.check(pattern) {
            Err(text) if pattern.trim().is_empty() => PickerItem::new(glyph::RENAME, tf!("{} items", names.len()), text, 0),
            Err(text) => PickerItem::new(glyph::WARNING, text, t!("Change the pattern to continue"), 0),
            Ok(_) => {
                let n = names.len();
                let title = if n == 1 { t!("Enter: rename").to_string() } else { tf!("Enter: rename all {n}") };
                PickerItem::new(glyph::CHECK, title, t!("The extension doesn't change; to go back, apply another pattern"), 0)
            }
        };
        let mut rows = vec![head];
        rows.extend(names.iter().zip(&new).take(SHOWN).enumerate().map(|(i, (old, new))| {
            let changed = old != new;
            let icon = if self.paths[i].is_dir() { glyph::FOLDER } else { glyph::DOCUMENT };
            let sub = if changed { tf!("Before: {old}") } else { t!("No changes").into() };
            PickerItem::new(icon, new.clone(), sub, i as u64 + 1)
        }));
        rows
    }

    /// Applies the pattern. Returns how many it changed or why it couldn't.
    pub fn apply(&self, pattern: &str) -> Result<usize, String> {
        let new = self.check(pattern)?;
        let moves: Vec<(PathBuf, PathBuf)> = self
            .paths
            .iter()
            .zip(&new)
            .filter(|(p, n)| p.file_name().map(|f| f.to_string_lossy() != n.as_str()).unwrap_or(false))
            .map(|(p, n)| (p.clone(), p.with_file_name(n)))
            .collect();
        rename_all(&moves).map_err(|e| tf!("Couldn't rename: {e}"))
    }
}

/// First to temporary names and then to the final ones, so that swapping names
/// (a → b, b → a) works. If something fails, it is undone.
fn rename_all(moves: &[(PathBuf, PathBuf)]) -> std::io::Result<usize> {
    let stamp = std::process::id();
    let temps: Vec<PathBuf> = moves.iter().enumerate().map(|(i, (from, _))| from.with_file_name(format!(".kyse-{stamp}-{i}.tmp"))).collect();
    let mut done: Vec<usize> = Vec::new();
    for (i, (from, _)) in moves.iter().enumerate() {
        if let Err(err) = std::fs::rename(from, &temps[i]) {
            for &j in done.iter().rev() {
                let _ = std::fs::rename(&temps[j], &moves[j].0);
            }
            return Err(err);
        }
        done.push(i);
    }
    let mut finished = Vec::new();
    for (i, (_, to)) in moves.iter().enumerate() {
        if to.exists() {
            undo(moves, &temps, &finished, i);
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, tf!("{} already exists", to.display())));
        }
        if let Err(err) = std::fs::rename(&temps[i], to) {
            undo(moves, &temps, &finished, i);
            return Err(err);
        }
        finished.push(i);
    }
    Ok(moves.len())
}

fn undo(moves: &[(PathBuf, PathBuf)], temps: &[PathBuf], finished: &[usize], from: usize) {
    for &j in finished.iter().rev() {
        let _ = std::fs::rename(&moves[j].1, &moves[j].0);
    }
    for j in from..moves.len() {
        let _ = std::fs::rename(&temps[j], &moves[j].0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, files: &[&str]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kyse-rename-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for f in files {
            std::fs::write(dir.join(f), f.as_bytes()).unwrap();
        }
        dir
    }

    #[test]
    fn renames_and_swaps_names() {
        let dir = folder("swap", &["a.txt", "b.txt"]);
        let pending = Pending::new(vec![dir.join("a.txt"), dir.join("b.txt")]).unwrap();
        assert_eq!(pending.apply("a>z"), Ok(1));
        assert!(dir.join("z.txt").exists());
        let pending = Pending::new(vec![dir.join("z.txt"), dir.join("b.txt")]).unwrap();
        // b.txt, z.txt → "foto 1", "foto 2" in name order.
        assert_eq!(pending.apply("photo #"), Ok(2));
        assert_eq!(std::fs::read_to_string(dir.join("photo 1.txt")).unwrap(), "b.txt");
        assert_eq!(std::fs::read_to_string(dir.join("photo 2.txt")).unwrap(), "a.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn numbers_them_in_file_explorers_order() {
        let dir = folder("order", &["img10.jpg", "IMG2.jpg", "img1.jpg"]);
        let pending = Pending::new(["img10.jpg", "IMG2.jpg", "img1.jpg"].map(|n| dir.join(n)).to_vec()).unwrap();
        assert_eq!(pending.names(), ["img1.jpg", "IMG2.jpg", "img10.jpg"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_to_overwrite_other_files() {
        let dir = folder("clash", &["a.txt", "other.txt"]);
        let pending = Pending::new(vec![dir.join("a.txt")]).unwrap();
        assert!(pending.apply("other").unwrap_err().contains("There's already"));
        assert!(dir.join("a.txt").exists());
        let rows = pending.rows("new");
        assert_eq!(rows[1].title, "new.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
