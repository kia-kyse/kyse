//! Tidy Downloads (or another folder, from its right-click menu): each loose file to the folder for its type. It is shown
//! before doing it, it doesn't delete or overwrite anything and it can be
//! undone (on another day too: what was moved is written to a file).

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use kyse_ui::{glyph, PickerItem};

/// What just arrived stays where you expect to find it.
const FRESH: Duration = Duration::from_secs(3600);
/// Launcher rows that aren't a type.
pub const ALL: u64 = 100;
pub const UNDO: u64 = 101;

struct Group {
    folder: &'static str,
    icon: char,
    extensions: &'static [&'static str],
}

const GROUPS: [Group; 6] = [
    Group {
        folder: n!("Pictures"),
        icon: glyph::PICTURE,
        extensions: &["jpg", "jpeg", "jfif", "png", "gif", "webp", "bmp", "svg", "heic", "heif", "avif", "tif", "tiff", "ico", "psd", "ai", "raw", "cr2", "nef"],
    },
    Group {
        folder: n!("Documents"),
        icon: glyph::DOCUMENT,
        extensions: &["pdf", "doc", "docx", "odt", "rtf", "txt", "md", "xls", "xlsx", "ods", "csv", "ppt", "pptx", "odp", "epub", "mobi"],
    },
    Group { folder: n!("Videos"), icon: glyph::PLAY, extensions: &["mp4", "mkv", "mov", "avi", "webm", "wmv", "m4v", "mpg", "mpeg"] },
    Group { folder: n!("Music"), icon: glyph::MUSIC, extensions: &["mp3", "wav", "flac", "m4a", "ogg", "opus", "aac", "wma", "mid"] },
    Group { folder: n!("Compressed"), icon: glyph::FOLDER, extensions: &["zip", "rar", "7z", "tar", "gz", "bz2", "xz", "zst"] },
    Group { folder: n!("Installers"), icon: glyph::APPS, extensions: &["exe", "msi", "msix", "msixbundle", "appx", "appxbundle", "iso", "apk"] },
];

/// What would be moved: the file and the position of its group.
pub struct Plan {
    dir: PathBuf,
    files: Vec<(PathBuf, usize)>,
}

fn group_of(name: &str) -> Option<usize> {
    let ext = Path::new(name).extension()?.to_string_lossy().to_lowercase();
    GROUPS.iter().position(|g| g.extensions.contains(&ext.as_str()))
}

fn log_file() -> PathBuf {
    kyse_core::paths::data_dir().join("descargas-ordenadas.txt")
}

impl Plan {
    pub fn new() -> Option<Self> {
        super::downloads::downloads_dir().map(|dir| Self::of(dir, SystemTime::now()))
    }

    /// A folder chosen on purpose: what just arrived too.
    pub fn in_folder(dir: PathBuf) -> Self {
        Self::of(dir, SystemTime::now() + FRESH * 2)
    }

    fn of(dir: PathBuf, now: SystemTime) -> Self {
        use std::os::windows::fs::MetadataExt;
        const HIDDEN_OR_SYSTEM: u32 = 0x2 | 0x4;
        let entries = std::fs::read_dir(&dir).map(|e| e.flatten().collect::<Vec<_>>()).unwrap_or_default();
        let mut files: Vec<(PathBuf, usize)> = entries
            .into_iter()
            .filter_map(|e| {
                let meta = e.metadata().ok()?;
                let name = e.file_name().to_string_lossy().into_owned();
                let touched = meta.created().ok().max(meta.modified().ok())?;
                let fresh = now.duration_since(touched).map_or(true, |age| age < FRESH);
                let skip = !meta.is_file() || meta.file_attributes() & HIDDEN_OR_SYSTEM != 0 || fresh || super::downloads::ignored(&name);
                if skip { None } else { Some((e.path(), group_of(&name)?)) }
            })
            .collect();
        files.sort();
        Self { dir, files }
    }

    pub fn rows(&self) -> Vec<PickerItem> {
        let mut rows = Vec::new();
        let count = |n: usize| if n == 1 { t!("1 file").to_string() } else { tf!("{n} files") };
        if !self.files.is_empty() {
            rows.push(PickerItem::new(glyph::CHECK, t!("Tidy everything"), tf!("{} to the folder for their type", count(self.files.len())), ALL));
        }
        for (i, g) in GROUPS.iter().enumerate() {
            let mine: Vec<&PathBuf> = self.files.iter().filter(|(_, of)| *of == i).map(|(p, _)| p).collect();
            if !mine.is_empty() {
                let some: Vec<String> = mine.iter().take(3).filter_map(|p| Some(p.file_name()?.to_string_lossy().into_owned())).collect();
                let title = tf!("Only {}: {}", kyse_core::i18n::tr(g.folder), count(mine.len()));
                rows.push(PickerItem::new(g.icon, title, some.join(", "), i as u64));
            }
        }
        let undo = moved(&log_file()).len();
        if undo > 0 {
            rows.push(PickerItem::new(glyph::HISTORY, t!("Undo the last time"), tf!("{} back where they were", count(undo)), UNDO));
        }
        rows
    }

    /// Moves the ones in a group (or all). Returns how many it moved and how many
    /// not.
    pub fn apply(&self, only: Option<usize>) -> (usize, usize) {
        self.apply_to(only, &log_file())
    }

    fn apply_to(&self, only: Option<usize>, log: &Path) -> (usize, usize) {
        let (mut done, mut failed) = (Vec::new(), 0);
        for (from, group) in self.files.iter().filter(|(_, g)| only.is_none_or(|o| o == *g)) {
            let folder = self.dir.join(kyse_core::i18n::tr(GROUPS[*group].folder));
            match std::fs::create_dir_all(&folder).and_then(|()| relocate(from, &folder)) {
                Ok(to) => done.push((from.clone(), to)),
                // Open in a program, usually.
                Err(err) => {
                    tracing::info!("tidy up {}: {err}", from.display());
                    failed += 1;
                }
            }
        }
        if !done.is_empty() {
            let text: String = done.iter().map(|(from, to)| format!("{}\t{}\n", from.display(), to.display())).collect();
            let saved = log.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(log, text));
            if let Err(err) = saved {
                tracing::warn!("note what was tidied up: {err}");
            }
        }
        (done.len(), failed)
    }
}

/// To `folder` with its name, or with "(2)" if there already is one.
fn relocate(from: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    let part = |p: Option<&std::ffi::OsStr>| p.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let to = super::images::free_name(folder, &part(from.file_stem()), &part(from.extension()));
    std::fs::rename(from, &to)?;
    Ok(to)
}

fn moved(log: &Path) -> Vec<(PathBuf, PathBuf)> {
    std::fs::read_to_string(log)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .map(|(from, to)| (PathBuf::from(from), PathBuf::from(to)))
        .filter(|(_, to)| to.is_file())
        .collect()
}

/// Puts what was moved last time back where it was. Folders left empty are
/// removed.
pub fn undo() -> (usize, usize) {
    undo_from(&log_file())
}

fn undo_from(log: &Path) -> (usize, usize) {
    let (mut done, mut failed) = (0, Vec::new());
    for (from, to) in moved(log) {
        let back = from.parent().map(|dir| std::fs::create_dir_all(dir).and_then(|()| if from.exists() { relocate(&to, dir) } else { std::fs::rename(&to, &from).map(|()| from.clone()) }));
        match back {
            Some(Ok(_)) => {
                done += 1;
                if let Some(folder) = to.parent() {
                    // It can only be removed if there is nothing inside.
                    let _ = std::fs::remove_dir(folder);
                }
            }
            _ => failed.push(format!("{}\t{}\n", from.display(), to.display())),
        }
    }
    let _ = if failed.is_empty() { std::fs::remove_file(log) } else { std::fs::write(log, failed.concat()) };
    (done, failed.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_and_puts_everything_back() {
        let dir = std::env::temp_dir().join(format!("kyse-tidy-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Pictures")).unwrap();
        let log = dir.join("log.tsv");
        for name in ["a.JPG", "b.pdf", "c.xyz", "d.zip.crdownload", "no extension", "Pictures/a.JPG"] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        assert!(Plan::of(dir.clone(), SystemTime::now()).files.is_empty(), "what just arrived isn't touched");
        let plan = Plan::of(dir.clone(), SystemTime::now() + FRESH * 2);
        assert_eq!(plan.files.len(), 2);
        assert_eq!(plan.apply_to(Some(1), &log), (1, 0));
        assert!(dir.join("Documents/b.pdf").exists() && dir.join("a.JPG").exists());
        assert_eq!(undo_from(&log), (1, 0));
        assert!(dir.join("b.pdf").exists() && !dir.join("Documents").exists() && !log.exists());
        assert_eq!(plan.apply_to(None, &log), (2, 0));
        let read = |p: &str| std::fs::read_to_string(dir.join(p)).unwrap();
        assert_eq!((read("Pictures/a.JPG"), read("Pictures/a (2).JPG")), ("Pictures/a.JPG".into(), "a.JPG".into()), "it doesn't overwrite");
        // Meanwhile another one arrived with the same name.
        std::fs::write(dir.join("a.JPG"), "new").unwrap();
        assert_eq!(undo_from(&log), (2, 0));
        assert_eq!((read("a.JPG"), read("a (2).JPG"), read("Pictures/a.JPG")), ("new".into(), "a.JPG".into(), "Pictures/a.JPG".into()));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
