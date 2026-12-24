//! What the right-click menu does with folders: take out what is inside, group
//! the selection in a new one and delete the empty ones. Which folders can't be
//! touched is decided in `empty_folder`.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::core::HSTRING;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_SkyDrive, FOLDERID_Videos, SHGetKnownFolderPath,
    KF_FLAG_DEFAULT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MESSAGEBOX_STYLE,
};

use super::empty_folder::{check, contents, delete, untouchable};
use super::images::free_name;

/// Looking for empty folders in a whole drive isn't worth a longer wait.
const LOOKING: Duration = Duration::from_secs(20);
/// Names shown in a question.
const SHOWN: usize = 8;

pub fn say(title: &str, text: &str, look: MESSAGEBOX_STYLE) -> bool {
    let (text, title) = (HSTRING::from(text), HSTRING::from(title));
    unsafe { MessageBoxW(None, &text, &title, look | MB_TOPMOST | MB_SETFOREGROUND) == IDYES }
}

fn same(a: &Path, b: &Path) -> bool {
    a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
}

/// Folders that have to stay where they are: those that can't be emptied, the
/// ones hanging from the account's (Downloads, Documents…) and those Windows
/// moved elsewhere (OneDrive, another drive).
fn fixed(path: &Path) -> bool {
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    if untouchable(path) || home.is_some_and(|h| path.is_dir() && path.parent().is_some_and(|p| same(p, &h))) {
        return true;
    }
    account_folders().iter().any(|known| same(known, path))
}

/// Desktop, Documents, Downloads… where they really are.
fn account_folders() -> Vec<PathBuf> {
    [&FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Music, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_SkyDrive]
        .into_iter()
        .filter_map(|id| unsafe {
            let raw = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let known = raw.to_string().ok();
            CoTaskMemFree(Some(raw.0 as *const _));
            known.map(PathBuf::from)
        })
        .collect()
}

/// Whether one of the account's folders is somewhere inside: OneDrive or a folder
/// on another drive where they were moved. Taking it away would leave the person
/// without their desktop or their documents.
pub fn holds_account_folder(folder: &Path) -> bool {
    holds_any(folder, &account_folders())
}

fn holds_any(folder: &Path, known: &[PathBuf]) -> bool {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let folder = low(folder);
    known.iter().map(|k| low(k)).any(|k| k != folder && k.starts_with(&folder))
}

/// Moves into `folder` with its name, or with "(2)" if there already is one.
fn relocate(from: &Path, folder: &Path) -> std::io::Result<PathBuf> {
    let part = |p: Option<&std::ffi::OsStr>| p.map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    // The dots in a folder's name aren't an extension.
    let to = if from.is_dir() { free_name(folder, &part(from.file_name()), "") } else { free_name(folder, &part(from.file_stem()), &part(from.extension())) };
    std::fs::rename(from, &to).map(|()| to)
}

// --- take everything out

pub fn unpack(asked: &Path) -> i32 {
    let title = t!("Take everything out of this folder");
    let folder = match check(asked) {
        Ok(folder) if !fixed(&folder) && !holds_account_folder(&folder) => folder,
        Ok(_) => return refuse(title, t!("This folder has to stay where it is: Windows or your account use it.")),
        Err(why) => return refuse(title, why),
    };
    let Ok(items) = contents(&folder) else {
        return refuse(title, t!("Windows doesn't let Kyse see what is in this folder."));
    };
    let Some(parent) = folder.parent().filter(|_| !items.is_empty()) else {
        return refuse(title, t!("This folder is already empty."));
    };
    let question = format!(
        "{}\n\n{}\n\n{}",
        t!("Take everything out of this folder?"),
        folder.display(),
        tf!("{} go to {}, and this folder is removed.", things(items.len()), parent.display())
    );
    if !say(title, &question, MB_YESNO | MB_ICONQUESTION) {
        return 0;
    }
    match take_out(&folder, items) {
        0 => 0,
        left => {
            say(title, &tf!("Couldn't move everything: {left} are still there. Some program may be using them."), MB_OK | MB_ICONWARNING);
            1
        }
    }
}

fn things(n: usize) -> String {
    if n == 1 { t!("1 item").to_string() } else { tf!("{n} items") }
}

fn refuse(title: &str, why: &str) -> i32 {
    say(title, why, MB_OK | MB_ICONINFORMATION);
    1
}

/// Returns how many couldn't be moved. Nothing is overwritten and the folder
/// only goes if it ended up empty.
fn take_out(folder: &Path, items: Vec<PathBuf>) -> usize {
    let Some(parent) = folder.parent() else { return items.len() };
    // "photos\photos", what many .zip files leave: it needs the name of the folder.
    let (twin, rest): (Vec<PathBuf>, Vec<PathBuf>) = items.into_iter().partition(|i| i.file_name().zip(folder.file_name()).is_some_and(|(a, b)| same(Path::new(a), Path::new(b))));
    let mut left = rest.iter().filter(|item| relocate(item, parent).inspect_err(|err| tracing::info!("take out {}: {err}", item.display())).is_err()).count();
    let mut folder = folder.to_path_buf();
    if let Some(twin) = twin.first() {
        let name = folder.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let aside = free_name(parent, &name, "");
        let moved = if left == 0 && std::fs::rename(&folder, &aside).is_ok() {
            folder = aside;
            relocate(&folder.join(twin.file_name().unwrap_or_default()), parent)
        } else {
            relocate(twin, parent)
        };
        left += usize::from(moved.is_err());
    }
    // It can only be removed if there is nothing inside; with just its
    // `desktop.ini`, it goes to the Recycle Bin.
    if left == 0 && std::fs::remove_dir(&folder).is_err() && contents(&folder).is_ok_and(|c| c.is_empty()) {
        delete(&[folder]);
    }
    left
}

// --- into a new folder

pub fn into_new(paths: Vec<PathBuf>) -> i32 {
    let title = t!("Move into a new folder");
    if paths.iter().any(|p| fixed(p) || holds_account_folder(p)) {
        return refuse(title, t!("Something you selected has to stay where it is: Windows or your account use it."));
    }
    let Some((folder, left)) = group(&paths) else {
        return refuse(title, t!("Couldn't create a folder here."));
    };
    if left > 0 {
        say(title, &tf!("Couldn't move everything: {left} are still there. Some program may be using them."), MB_OK | MB_ICONWARNING);
    }
    if folder.is_dir() {
        super::explorer::edit_name(&folder);
    }
    i32::from(left > 0)
}

/// The new folder and how many couldn't be moved to it.
fn group(paths: &[PathBuf]) -> Option<(PathBuf, usize)> {
    // Search results can come from several folders: it is created next to the first.
    let parent = paths.first()?.parent()?;
    let folder = free_name(parent, t!("New folder"), "");
    std::fs::create_dir(&folder).ok()?;
    let left = paths.iter().filter(|p| relocate(p, &folder).inspect_err(|err| tracing::info!("group {}: {err}", p.display())).is_err()).count();
    if left == paths.len() {
        let _ = std::fs::remove_dir(&folder);
    }
    Some((folder, left))
}

// --- empty ones

pub fn delete_empty(asked: &Path) -> i32 {
    let title = t!("Delete empty subfolders");
    let folder = match check(asked) {
        Ok(folder) => folder,
        Err(why) => return refuse(title, why),
    };
    let mut found = Vec::new();
    let deadline = Instant::now() + LOOKING;
    empty_ones(&folder, deadline, &mut found);
    // An empty Documents or Pictures that was moved here is still needed.
    found.retain(|f| !fixed(f) && !holds_account_folder(f));
    let cut = Instant::now() >= deadline;
    if found.is_empty() {
        let text = if cut { t!("This folder is too big to go through whole. Try with one inside it.") } else { t!("There are no empty folders in here.") };
        return refuse(title, text);
    }
    found.sort();
    let name = |p: &PathBuf| p.strip_prefix(&folder).unwrap_or(p).display().to_string();
    let mut list: Vec<String> = found.iter().take(SHOWN).map(name).collect();
    if found.len() > SHOWN {
        list.push(tf!("and {} more", found.len() - SHOWN));
    }
    if cut {
        list.push(t!("There may be more: this folder is very big.").into());
    }
    let count = if found.len() == 1 { t!("Delete 1 empty folder?").to_string() } else { tf!("Delete {} empty folders?", found.len()) };
    let question = format!("{count}\n\n{}\n\n{}\n\n{}", folder.display(), list.join("\n"), t!("There are no files inside them."));
    if !say(title, &question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) {
        return 0;
    }
    // Something may have arrived while the question was open.
    found.retain(|f| empty_ones(f, Instant::now() + LOOKING, &mut Vec::new()));
    if !found.is_empty() {
        delete(&found);
    }
    0
}

/// Whether there isn't a single file in `folder`. Those of its subfolders where
/// there isn't one are noted, without what hangs from them. Links and what
/// can't be read count as something, and what other programs keep for
/// themselves (`.git`, hidden or system folders) isn't gone into.
fn empty_ones(folder: &Path, deadline: Instant, found: &mut Vec<PathBuf>) -> bool {
    use std::os::windows::fs::MetadataExt;
    const HIDDEN_SYSTEM_OR_LINK: u32 = 0x2 | 0x4 | 0x400;
    let Ok(entries) = std::fs::read_dir(folder) else { return false };
    let (mut empty, mut inside) = (true, Vec::new());
    for entry in entries {
        let Some((path, data)) = entry.ok().and_then(|e| Some((e.path(), e.metadata().ok()?))) else {
            empty = false;
            continue;
        };
        let private = data.file_attributes() & HIDDEN_SYSTEM_OR_LINK != 0 || path.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'));
        if !data.is_dir() || private || Instant::now() >= deadline {
            empty = false;
        } else if empty_ones(&path, deadline, &mut inside) {
            inside.retain(|p: &PathBuf| !p.starts_with(&path));
            inside.push(path);
        } else {
            empty = false;
        }
    }
    found.extend(inside);
    empty
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kyse-folders-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn file(path: PathBuf, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn takes_everything_out_without_overwriting() {
        let root = scratch("out");
        let photos = root.join("photos v1.2");
        file(root.join("a.txt"), "old");
        file(photos.join("a.txt"), "new");
        file(photos.join("sub").join("b.txt"), "b");
        // The folder inside a folder that a .zip leaves.
        file(photos.join("Photos v1.2").join("c.txt"), "c");
        assert_eq!(take_out(&photos, contents(&photos).unwrap()), 0);
        let read = |p: &str| std::fs::read_to_string(root.join(p)).unwrap();
        assert_eq!((read("a.txt"), read("a (2).txt"), read("sub/b.txt"), read("photos v1.2/c.txt")), ("old".into(), "new".into(), "b".into(), "c".into()));
        assert_eq!(std::fs::read_dir(&root).unwrap().count(), 4, "nothing else is left");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn what_is_in_use_stays_and_so_does_the_folder() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = scratch("busy");
        let folder = root.join("x");
        file(folder.join("busy.txt"), "1");
        file(folder.join("free.txt"), "2");
        let open = std::fs::OpenOptions::new().read(true).share_mode(0).open(folder.join("busy.txt")).unwrap();
        assert_eq!(take_out(&folder, contents(&folder).unwrap()), 1);
        assert!(folder.join("busy.txt").exists() && root.join("free.txt").exists());
        drop(open);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn groups_the_selection() {
        let root = scratch("group");
        file(root.join("a.txt"), "a");
        file(root.join("b").join("b.txt"), "b");
        std::fs::create_dir(root.join(t!("New folder"))).unwrap();
        let (folder, left) = group(&[root.join("a.txt"), root.join("b")]).unwrap();
        assert_eq!((folder.file_name().unwrap().to_string_lossy().into_owned(), left), (format!("{} (2)", t!("New folder")), 0));
        assert!(folder.join("a.txt").exists() && folder.join("b").join("b.txt").exists() && !root.join("a.txt").exists());
        // If nothing could be moved, no empty folder is left behind.
        let (none, left) = group(&[root.join("gone.txt")]).unwrap();
        assert!(left == 1 && !none.exists());
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn finds_only_the_folders_without_files() {
        let root = scratch("empty");
        std::fs::create_dir_all(root.join("a").join("deep").join("deeper")).unwrap();
        std::fs::create_dir_all(root.join("b").join("empty")).unwrap();
        file(root.join("b").join("file.txt"), "x");
        std::fs::create_dir_all(root.join(".git").join("refs")).unwrap();
        std::fs::create_dir_all(root.join("project").join(".git").join("refs")).unwrap();
        let look = |limit| {
            let mut found = Vec::new();
            empty_ones(&root, Instant::now() + limit, &mut found);
            found.sort();
            found
        };
        assert_eq!(look(LOOKING), [root.join("a"), root.join("b").join("empty")]);
        assert!(look(Duration::ZERO).is_empty(), "without time, nothing is taken for empty");
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn the_folders_of_the_account_stay_put() {
        let home = PathBuf::from(std::env::var_os("USERPROFILE").unwrap());
        assert!(fixed(&home.join("Downloads")) && fixed(&home.join("Documents")) && fixed(&home) && fixed(Path::new(r"C:\Windows")));
        let root = scratch("fixed");
        assert!(!fixed(&root));
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn notices_the_folders_of_the_account_inside_others() {
        let known = [PathBuf::from(r"D:\Data\Mine\Documents"), PathBuf::from(r"C:\Users\x\OneDrive\Desktop")];
        for folder in [r"D:\Data", r"d:\data\MINE", r"C:\Users\x\OneDrive"] {
            assert!(holds_any(Path::new(folder), &known), "{folder}");
        }
        // The folder itself isn't inside itself, and a similar name isn't it.
        for folder in [r"D:\Data\Mine\Documents", r"D:\Data\Mi", r"D:\Data\Mine\Documents\Old", r"E:\Data"] {
            assert!(!holds_any(Path::new(folder), &known), "{folder}");
        }
    }
}
