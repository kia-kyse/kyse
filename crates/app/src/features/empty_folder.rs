//! Empty a folder from its right-click menu: what is inside goes to the Recycle
//! Bin and the folder stays. The menu entry is a plain registry verb of this
//! user, so it needs no administrator permission and works with Kyse closed:
//! File Explorer opens `kyse.exe --empty-folder <folder>`, which asks, does it
//! and leaves.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kyse_core::Config;
use windows::core::{HSTRING, PCWSTR};
use windows::Win32::Storage::FileSystem::GetVolumePathNameW;
use windows::Win32::UI::Shell::{
    SHFileOperationW, SHQueryRecycleBinW, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW, SHQUERYRBINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MESSAGEBOX_STYLE};

use super::maint::{self, reg::{self, Root, Value}};

const ARG: &str = "--empty-folder";
/// `Directory` is only for folders: drives have a class of their own.
const VERB: &str = r"Software\Classes\Directory\shell\Kyse.EmptyFolder";
const COMMAND: &str = r"Software\Classes\Directory\shell\Kyse.EmptyFolder\command";
/// Counting a huge folder isn't worth a longer wait.
const COUNTING: Duration = Duration::from_secs(3);

/// Puts the entry in the menu, or takes it away. It is written again at every
/// start: the program may have moved and the language may have changed.
pub fn apply(enabled: bool) -> bool {
    if !enabled {
        return !reg::key_exists(Root::User, VERB) || reg::delete_key(Root::User, VERB);
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let exe = exe.display();
    let values = [
        (VERB, "MUIVerb", t!("Empty this folder").to_string()),
        (VERB, "Icon", format!("\"{exe}\",0")),
        // One at a time: each folder has its own question.
        (VERB, "MultiSelectModel", "Single".into()),
        (COMMAND, "", format!("\"{exe}\" {ARG} \"%1\"")),
    ];
    values.into_iter().all(|(key, name, text)| {
        let value = Value::Sz(text);
        reg::get(Root::User, key, name).as_ref() == Some(&value) || reg::set(Root::User, key, name, &value)
    })
}

/// Is the entry in the menu, and does it open this program?
pub fn opens(exe: &Path) -> bool {
    let command = reg::get(Root::User, COMMAND, "");
    matches!(command, Some(Value::Sz(c)) if c.to_lowercase().starts_with(&format!("\"{}\"", exe.display()).to_lowercase()))
}

/// If File Explorer opened it to empty a folder, does it and returns the exit
/// code.
pub fn from_args() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != ARG {
        return None;
    }
    crate::platform::enable_dpi_awareness();
    let _ = Config::reread(); // for the language
    Some(match args.next() {
        Some(folder) => ask_and_empty(Path::new(&folder)),
        None => 1,
    })
}

fn ask_and_empty(asked: &Path) -> i32 {
    let folder = match check(asked) {
        Ok(folder) => folder,
        Err(why) => {
            say(why, MB_OK | MB_ICONINFORMATION);
            return 1;
        }
    };
    let Ok(items) = contents(&folder) else {
        say(t!("Windows doesn't let Kyse see what is in this folder."), MB_OK | MB_ICONWARNING);
        return 1;
    };
    if items.is_empty() {
        say(t!("This folder is already empty."), MB_OK | MB_ICONINFORMATION);
        return 0;
    }
    let count = measure(&items, COUNTING);
    let more = if count.partial { "+" } else { "" };
    let size = kyse_ui::fmt_bytes(count.bytes);
    let inside = tf!("Files: {}{more} · Folders: {}{more} · {size}{more}", count.files, count.folders);
    let end = if has_recycle_bin(&folder) {
        t!("They go to the Recycle Bin. The folder stays.")
    } else {
        t!("This drive has no Recycle Bin: they are deleted for good and can't be recovered. The folder stays.")
    };
    let question = format!("{}\n\n{}\n\n{inside}\n\n{end}", t!("Empty this folder?"), folder.display());
    if !say(&question, MB_YESNO | MB_ICONWARNING | MB_DEFBUTTON2) {
        return 0;
    }
    if !delete(&items) {
        return 0; // stopped halfway in the Windows dialog
    }
    match items.iter().filter(|i| i.symlink_metadata().is_ok()).count() {
        0 => 0,
        left => {
            say(&tf!("Couldn't remove everything: {left} are still there. Some program may be using them."), MB_OK | MB_ICONWARNING);
            1
        }
    }
}

fn say(text: &str, look: MESSAGEBOX_STYLE) -> bool {
    let (text, title) = (HSTRING::from(text), HSTRING::from(t!("Empty folder")));
    unsafe { MessageBoxW(None, &text, &title, look | MB_TOPMOST | MB_SETFOREGROUND) == IDYES }
}

/// The real folder, if it is one that can be emptied.
fn check(asked: &Path) -> Result<PathBuf, &'static str> {
    let gone = t!("That folder no longer exists.");
    let data = asked.symlink_metadata().map_err(|_| gone)?;
    // It would empty another folder, somewhere else.
    if data.file_type().is_symlink() {
        return Err(t!("This is a link to another folder. Open it and empty the original one."));
    }
    if !data.is_dir() {
        return Err(gone);
    }
    // Without `..`, short names, links on the way or drives made up with `subst`.
    let folder = plain(asked.canonicalize().map_err(|_| gone)?);
    if untouchable(&folder) {
        return Err(t!("Kyse doesn't empty this folder: Windows, your apps or your account need what is inside."));
    }
    Ok(folder)
}

/// `canonicalize` adds `\\?\`, which the Recycle Bin doesn't understand.
fn plain(path: PathBuf) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => path,
    }
}

/// Whole drives, Windows, the programs, and the folders of the accounts and
/// those where apps keep their things. What a person has inside theirs is fine.
fn untouchable(folder: &Path) -> bool {
    if folder.parent().is_none() || maint::is_protected(folder) {
        return true;
    }
    let same = |a: &Path, b: &Path| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy());
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from);
    let users = home.as_deref().and_then(Path::parent);
    let account = users.is_some_and(|u| folder.parent().is_some_and(|p| same(p, u)));
    let low = home.as_ref().is_some_and(|h| same(folder, &h.join(r"AppData\LocalLow")));
    let hidden = folder.components().any(|c| {
        let name = c.as_os_str().to_string_lossy().to_lowercase();
        name == "$recycle.bin" || name == "system volume information"
    });
    account || low || hidden
}

/// What hangs from the folder, except the `desktop.ini` that gives it its name
/// or its icon: it is part of the folder.
fn contents(folder: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut items = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_name().eq_ignore_ascii_case("desktop.ini") {
            items.push(entry.path());
        }
    }
    Ok(items)
}

#[derive(Debug, Default, PartialEq)]
struct Count {
    files: u64,
    folders: u64,
    bytes: u64,
    /// It took too long: there is more.
    partial: bool,
}

/// Links count as one file: what they lead to isn't touched.
fn measure(items: &[PathBuf], limit: Duration) -> Count {
    let start = Instant::now();
    let mut count = Count::default();
    let mut left = items.to_vec();
    while let Some(path) = left.pop() {
        if start.elapsed() > limit {
            count.partial = true;
            break;
        }
        let Ok(data) = path.symlink_metadata() else { continue };
        if data.is_dir() {
            count.folders += 1;
            left.extend(std::fs::read_dir(&path).into_iter().flatten().flatten().map(|e| e.path()));
        } else {
            count.files += 1;
            count.bytes += data.len();
        }
    }
    count
}

/// USB sticks and network folders don't have one, and there Windows deletes
/// for good without saying so.
fn has_recycle_bin(folder: &Path) -> bool {
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    const DRIVE_FIXED: u32 = 3;
    let mut root = [0u16; 1024];
    unsafe {
        if GetVolumePathNameW(&HSTRING::from(folder.as_os_str()), &mut root).is_err() {
            return false;
        }
        let root = PCWSTR(root.as_ptr());
        let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
        GetDriveTypeW(root) == DRIVE_FIXED && SHQueryRecycleBinW(root, &mut info).is_ok()
    }
}

/// To the Recycle Bin, all in one go so that Ctrl+Z in File Explorer brings
/// everything back. The question was already asked; Windows only adds its own
/// if something is so big that it would be deleted for good. `false` if it was
/// stopped there.
fn delete(items: &[PathBuf]) -> bool {
    use std::os::windows::ffi::OsStrExt;
    let mut from: Vec<u16> = Vec::new();
    for item in items {
        from.extend(item.as_os_str().encode_wide());
        from.push(0);
    }
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_WANTNUKEWARNING.0 | FOF_NOCONFIRMATION.0) as u16,
        ..Default::default()
    };
    unsafe {
        let _ = SHFileOperationW(&mut op);
    }
    !op.fAnyOperationsAborted.as_bool()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("kyse-empty-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        plain(root.canonicalize().unwrap())
    }

    /// A junction, which needs no permission to be made.
    fn junction(link: &Path, to: &Path) {
        assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(link).arg(to).output().unwrap().status.success());
    }

    #[test]
    fn important_folders_are_left_alone() {
        let var = |name: &str| PathBuf::from(std::env::var_os(name).unwrap());
        let home = var("USERPROFILE");
        let users = home.parent().unwrap().to_path_buf();
        let system = var("WINDIR");
        for folder in [
            PathBuf::from(r"C:\"),
            PathBuf::from(r"\\server\share"),
            system.clone(),
            system.join("System32"),
            var("ProgramFiles"),
            var("ProgramData"),
            users.join("Public"),
            users,
            home.clone(),
            home.join("AppData"),
            home.join(r"AppData\Local"),
            home.join(r"AppData\LocalLow"),
            home.join(r"appdata\ROAMING"),
            PathBuf::from(r"D:\$RECYCLE.BIN\S-1"),
        ] {
            assert!(untouchable(&folder), "{}", folder.display());
        }
        for folder in [home.join("Downloads"), home.join(r"Documents\Old"), PathBuf::from(r"D:\Games"), PathBuf::from(r"\\server\share\x")] {
            assert!(!untouchable(&folder), "{}", folder.display());
        }
    }

    #[test]
    fn roundabout_paths_dont_get_past_the_check() {
        let windows = std::env::var("WINDIR").unwrap();
        assert!(check(Path::new(&format!(r"{windows}\System32\..\Fonts"))).is_err());
        assert!(check(Path::new(&windows.to_uppercase())).is_err());
        assert!(check(Path::new(r"C:\does-not-exist-kyse")).is_err());
        let root = scratch("check");
        assert_eq!(check(&root), Ok(root.clone()));
        // Neither a file nor a link to another folder.
        std::fs::write(root.join("a.txt"), "x").unwrap();
        assert!(check(&root.join("a.txt")).is_err());
        std::fs::create_dir(root.join("real")).unwrap();
        junction(&root.join("link"), &root.join("real"));
        assert!(check(&root.join("link")).is_err());
        assert_eq!(check(&root.join("link").join("..").join("real")), Ok(root.join("real")));
        std::fs::remove_dir(root.join("link")).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn counts_what_is_inside_without_following_links() {
        let root = scratch("count");
        let (inside, outside) = (root.join("inside"), root.join("outside"));
        std::fs::create_dir_all(inside.join("sub")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("big.txt"), [0; 1000]).unwrap();
        std::fs::write(inside.join("a.txt"), "12345").unwrap();
        std::fs::write(inside.join("sub").join("b.txt"), "123").unwrap();
        std::fs::write(inside.join("Desktop.ini"), "[x]").unwrap();
        junction(&inside.join("link"), &outside);
        let items = contents(&inside).unwrap();
        assert_eq!(items.len(), 3);
        let count = measure(&items, COUNTING);
        assert_eq!((count.files, count.folders, count.partial), (3, 1, false));
        assert!(count.bytes < 1000);
        assert!(measure(&items, Duration::ZERO).partial);
        std::fs::remove_dir(inside.join("link")).unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Leaves its files in the Recycle Bin: `cargo test -p kyse
    /// the_folder_stays -- --ignored`.
    #[test]
    #[ignore]
    fn the_folder_stays_and_links_are_not_followed() {
        let root = scratch("delete");
        let (inside, outside) = (root.join("inside"), root.join("outside"));
        std::fs::create_dir_all(inside.join("sub").join("deeper")).unwrap();
        std::fs::create_dir(&outside).unwrap();
        std::fs::write(outside.join("mine.txt"), "mine").unwrap();
        std::fs::write(inside.join("kyse test ñ.txt"), "x").unwrap();
        std::fs::write(inside.join("sub").join("deeper").join("b.txt"), "x").unwrap();
        std::fs::write(inside.join("desktop.ini"), "[x]").unwrap();
        let mut read_only = std::fs::metadata(inside.join("kyse test ñ.txt")).unwrap().permissions();
        read_only.set_readonly(true);
        std::fs::set_permissions(inside.join("kyse test ñ.txt"), read_only).unwrap();
        junction(&inside.join("link"), &outside);
        junction(&inside.join("sub").join("link"), &outside);
        assert!(has_recycle_bin(&inside));
        assert!(delete(&contents(&inside).unwrap()));
        assert_eq!(contents(&inside).unwrap(), Vec::<PathBuf>::new());
        assert!(inside.join("desktop.ini").is_file());
        assert_eq!(std::fs::read_to_string(outside.join("mine.txt")).unwrap(), "mine");
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Changes this account's menu for a moment. It isn't done if the entry is
    /// already there.
    #[test]
    #[ignore]
    fn the_menu_entry_comes_and_goes() {
        assert!(!reg::key_exists(Root::User, VERB), "the entry is already there");
        let exe = std::env::current_exe().unwrap();
        assert!(apply(true) && apply(true) && opens(&exe) && !opens(Path::new(r"C:\other\kyse.exe")));
        assert!(apply(false) && apply(false) && !reg::key_exists(Root::User, VERB));
    }
}
