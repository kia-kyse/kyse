//! Archivos repetidos: mismo tamaño, mismo principio y mismo contenido.
//!
//! Primero agrupa por tamaño (gratis: viene con el listado), luego por un
//! resumen de los primeros 64 KB y al final por el contenido entero. Así
//! solo se leen del todo los archivos que de verdad pueden ser iguales.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hasher};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Lo más pequeño que se compara: lo de menos no merece la pena.
pub const MIN_SIZE: u64 = 256 * 1024;
const MAX_GROUPS: usize = 200;
const HEAD: usize = 64 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub size: u64,
    pub files: Vec<PathBuf>,
}

impl Group {
    /// Lo que se liberaría dejando una sola copia.
    pub fn wasted(&self) -> u64 {
        self.size * self.files.len().saturating_sub(1) as u64
    }

    /// Sigue habiendo otra copia, además de `path`.
    pub fn another_copy(&self, path: &Path) -> bool {
        self.files.iter().any(|f| f != path && std::fs::metadata(f).is_ok_and(|m| m.is_file() && m.len() == self.size))
    }
}

/// Documentos, Descargas, Imágenes, Vídeos, Música y Escritorio.
pub fn home_folders() -> Vec<PathBuf> {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Videos, SHGetKnownFolderPath,
        KF_FLAG_DEFAULT,
    };
    let mut out: Vec<PathBuf> = Vec::new();
    for id in [FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Videos, FOLDERID_Music, FOLDERID_Desktop] {
        unsafe {
            let Ok(p) = SHGetKnownFolderPath(&id, KF_FLAG_DEFAULT, None) else { continue };
            if let Ok(s) = p.to_string() {
                let path = PathBuf::from(s);
                // Una carpeta dentro de otra ya elegida no se repite.
                if path.is_dir() && !out.iter().any(|o| path.starts_with(o)) {
                    out.retain(|o| !o.starts_with(&path));
                    out.push(path);
                }
            }
            CoTaskMemFree(Some(p.0 as *const _));
        }
    }
    out
}

/// Busca repetidos en estas carpetas. `seen` cuenta los archivos vistos.
pub fn find(roots: &[PathBuf], min_size: u64, seen: &AtomicU64, cancel: &AtomicBool) -> Vec<Group> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut visited = HashSet::new();
    for root in roots {
        walk(root, min_size, &mut by_size, &mut visited, seen, cancel);
    }
    let mut groups = Vec::new();
    for (size, files) in by_size {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        if files.len() < 2 {
            continue;
        }
        for same_head in split_by(files, |p| digest(p, Some(HEAD))) {
            let same = if size as usize <= HEAD { vec![same_head] } else { split_by(same_head, |p| digest(p, None)) };
            for mut files in same {
                files.sort();
                groups.push(Group { size, files });
            }
        }
    }
    groups.sort_by(|a, b| b.wasted().cmp(&a.wasted()).then_with(|| a.files.cmp(&b.files)));
    groups.truncate(MAX_GROUPS);
    groups
}

fn walk(root: &Path, min_size: u64, by_size: &mut HashMap<u64, Vec<PathBuf>>, visited: &mut HashSet<PathBuf>, seen: &AtomicU64, cancel: &AtomicBool) {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN: u32 = 0x2;
    const SYSTEM: u32 = 0x4;
    const REPARSE: u32 = 0x400;
    const OFFLINE: u32 = 0x1000;
    // Archivos de OneDrive que solo están en la nube: leerlos los descargaría.
    const RECALL_ON_OPEN: u32 = 0x4_0000;
    const RECALL_ON_DATA: u32 = 0x40_0000;
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            let attrs = meta.file_attributes();
            if attrs & (HIDDEN | SYSTEM | REPARSE | OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA) != 0 {
                continue;
            }
            let path = entry.path();
            if meta.is_dir() {
                let name = entry.file_name().to_string_lossy().to_lowercase();
                if !name.starts_with('.') && !matches!(name.as_str(), "node_modules" | "$recycle.bin" | "appdata" | "target") {
                    stack.push(path);
                }
            } else if meta.is_file() {
                seen.fetch_add(1, Ordering::Relaxed);
                if meta.len() >= min_size && visited.insert(path.clone()) {
                    by_size.entry(meta.len()).or_default().push(path);
                }
            }
        }
    }
}

/// Reparte los archivos según `key`, quedándose con los grupos de dos o más.
fn split_by(files: Vec<PathBuf>, key: impl Fn(&Path) -> Option<u64>) -> Vec<Vec<PathBuf>> {
    let mut map: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    for f in files {
        if let Some(k) = key(&f) {
            map.entry(k).or_default().push(f);
        }
    }
    map.into_values().filter(|g| g.len() > 1).collect()
}

/// Resumen del contenido (de los primeros `limit` bytes, o de todo).
fn digest(path: &Path, limit: Option<usize>) -> Option<u64> {
    let mut file = std::fs::File::open(path).ok()?;
    let mut hasher = DefaultHasher::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut left = limit.unwrap_or(usize::MAX);
    while left > 0 {
        let want = buf.len().min(left);
        let n = file.read(&mut buf[..want]).ok()?;
        if n == 0 {
            break;
        }
        hasher.write(&buf[..n]);
        left -= n;
    }
    Some(hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_same_content_with_other_names() {
        let dir = std::env::temp_dir().join(format!("kyse-dupes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let big: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        let mut other = big.clone();
        *other.last_mut().unwrap() ^= 1; // igual tamaño y principio, distinto final
        std::fs::write(dir.join("a.bin"), &big).unwrap();
        std::fs::write(dir.join("sub").join("copia de a.bin"), &big).unwrap();
        std::fs::write(dir.join("b.bin"), &other).unwrap();
        std::fs::write(dir.join("pequeño.txt"), b"hola").unwrap();
        std::fs::write(dir.join("pequeño2.txt"), b"hola").unwrap();
        let (seen, cancel) = (AtomicU64::new(0), AtomicBool::new(false));
        let groups = find(std::slice::from_ref(&dir), 1024, &seen, &cancel);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].wasted(), big.len() as u64);
        assert_eq!(seen.load(Ordering::Relaxed), 5);
        assert!(groups[0].another_copy(&dir.join("a.bin")));
        std::fs::remove_file(dir.join("sub").join("copia de a.bin")).unwrap();
        assert!(!groups[0].another_copy(&dir.join("a.bin")), "ya es la única");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
