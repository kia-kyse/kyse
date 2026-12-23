//! Cambiar el nombre a varios archivos del Explorador: vista previa en el
//! buscador mientras se escribe el patrón y, con Intro, se aplica.

use std::path::{Path, PathBuf};

use kyse_core::bulk_rename::{preview, problem};
use kyse_ui::PickerItem;

use kyse_ui::glyph;

/// Filas que se enseñan a la vez como vista previa.
const SHOWN: usize = 60;

pub struct Pending {
    paths: Vec<PathBuf>,
}

impl Pending {
    pub fn new(mut paths: Vec<PathBuf>) -> Option<Self> {
        paths.retain(|p| p.file_name().is_some() && p.parent().is_some());
        // Solo los de una carpeta (en resultados de búsqueda pueden venir de varias).
        let dir = paths.first()?.parent()?.to_path_buf();
        paths.retain(|p| p.parent() == Some(dir.as_path()));
        // Como se ven en el Explorador ordenado por nombre.
        paths.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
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

    /// Filas del buscador para lo escrito.
    pub fn rows(&self, pattern: &str) -> Vec<PickerItem> {
        let names = self.names();
        let new = self.new_names(pattern);
        let head = match self.check(pattern) {
            Err(text) if pattern.trim().is_empty() => PickerItem::new(glyph::RENAME, tf!("{} elementos", names.len()), text, 0),
            Err(text) => PickerItem::new(glyph::WARNING, text, t!("Cambia el patrón para seguir"), 0),
            Ok(_) => {
                let n = names.len();
                let title = if n == 1 { t!("Intro: cambiar el nombre").to_string() } else { tf!("Intro: cambiar el nombre a los {n}") };
                PickerItem::new(glyph::CHECK, title, t!("La extensión no cambia; para volver atrás, aplica otro patrón"), 0)
            }
        };
        let mut rows = vec![head];
        rows.extend(names.iter().zip(&new).take(SHOWN).enumerate().map(|(i, (old, new))| {
            let changed = old != new;
            let icon = if self.paths[i].is_dir() { glyph::FOLDER } else { glyph::DOCUMENT };
            let sub = if changed { tf!("Antes: {old}") } else { t!("Sin cambios").into() };
            PickerItem::new(icon, new.clone(), sub, i as u64 + 1)
        }));
        rows
    }

    /// Aplica el patrón. Devuelve cuántos cambió o por qué no pudo.
    pub fn apply(&self, pattern: &str) -> Result<usize, String> {
        let new = self.check(pattern)?;
        let moves: Vec<(PathBuf, PathBuf)> = self
            .paths
            .iter()
            .zip(&new)
            .filter(|(p, n)| p.file_name().map(|f| f.to_string_lossy() != n.as_str()).unwrap_or(false))
            .map(|(p, n)| (p.clone(), p.with_file_name(n)))
            .collect();
        rename_all(&moves).map_err(|e| tf!("No pude cambiar el nombre: {e}"))
    }
}

/// Primero a nombres temporales y luego a los definitivos, para que
/// intercambiar nombres (a → b, b → a) funcione. Si algo falla, deshace.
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
            return Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, tf!("ya existe {}", to.display())));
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
        // b.txt, z.txt → "foto 1", "foto 2" en orden de nombre.
        assert_eq!(pending.apply("foto #"), Ok(2));
        assert_eq!(std::fs::read_to_string(dir.join("foto 1.txt")).unwrap(), "b.txt");
        assert_eq!(std::fs::read_to_string(dir.join("foto 2.txt")).unwrap(), "a.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuses_to_overwrite_other_files() {
        let dir = folder("clash", &["a.txt", "otro.txt"]);
        let pending = Pending::new(vec![dir.join("a.txt")]).unwrap();
        assert!(pending.apply("otro").unwrap_err().contains("Ya hay"));
        assert!(dir.join("a.txt").exists());
        let rows = pending.rows("nuevo");
        assert_eq!(rows[1].title, "nuevo.txt");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
