//! "Kyse" in the right-click menu of File Explorer: a submenu with the options
//! chosen in Settings. The entries belong to this user, so they need no
//! administrator permission and work with Kyse closed. On choosing one, File
//! Explorer starts `kyse.exe --menu <option>` and hands it everything that is
//! selected at once (COM, `IExecuteCommand`): a plain command would start one
//! program per file. What concerns a folder is done right there; the rest is
//! handed to the Kyse that is running, which has the windows for it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use kyse_core::context_menu::On;
use kyse_core::{Config, MenuItem, APP_NAME};
use windows::core::{implement, w, IUnknown, Interface, GUID, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, CLASS_E_NOAGGREGATION, E_FAIL, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{
    CoInitializeEx, CoRegisterClassObject, CoRevokeClassObject, CoTaskMemFree, IClassFactory, IClassFactory_Impl, CLSCTX_LOCAL_SERVER,
    COINIT_APARTMENTTHREADED, REGCLS_SINGLEUSE,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Shell::{
    IExecuteCommand, IExecuteCommand_Impl, IObjectWithSelection, IObjectWithSelection_Impl, IShellItemArray, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DispatchMessageW, FindWindowExW, GetMessageW, GetWindowThreadProcessId, PostQuitMessage,
    PostThreadMessageW, RegisterClassW, SendMessageTimeoutW, SetTimer, HWND_MESSAGE, MB_ICONWARNING, MB_OK, MSG, SMTO_ABORTIFHUNG, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_COPYDATA, WM_TIMER, WNDCLASSW,
};

use super::folders;
use super::maint::reg::{self, Root, Value};

const ARG: &str = "--menu";
/// `*` is any file and `Directory` only folders: drives have their own class.
const FILES: &str = r"Software\Classes\*\shell\Kyse";
const FOLDERS: &str = r"Software\Classes\Directory\shell\Kyse";
const CLASSES: &str = r"Software\Classes\CLSID";
/// One per option, from this one on.
const FIRST_CLASS: u128 = 0x5f0c3a1e_7b2d_4c86_9e41_d3a8b7c26000;
/// The window of the running Kyse that takes the requests.
const WINDOW: PCWSTR = w!("Kyse.MenuRequests");
const REQUEST: usize = 0x4b79_7365;
/// If File Explorer regrets it, the program isn't left waiting.
const PATIENCE_MS: u32 = 30_000;

fn class_id(item: MenuItem) -> GUID {
    let i = MenuItem::ALL.iter().position(|i| *i == item).unwrap_or(0);
    GUID::from_u128(FIRST_CLASS + i as u128)
}

fn class_key(item: MenuItem) -> String {
    format!(r"{CLASSES}\{{{:?}}}", class_id(item))
}

/// The keys of the submenu are sorted by name.
fn verb(item: MenuItem) -> String {
    let i = MenuItem::ALL.iter().position(|i| *i == item).unwrap_or(0);
    format!("{i:02}{}", item.id())
}

fn places(item: MenuItem) -> &'static [&'static str] {
    match item.on() {
        On::Anything => &[FILES, FOLDERS],
        On::Files | On::Images => &[FILES],
        On::Folder => &[FOLDERS],
    }
}

/// Where the icon of an option is.
fn icon_file(item: MenuItem) -> PathBuf {
    kyse_core::paths::data_dir().join("menu").join(format!("{}.ico", item.id()))
}

/// Draws the ones that are missing or have changed. Without them the options
/// are there just the same.
fn draw_icons(items: &[MenuItem]) {
    if items.is_empty() {
        return;
    }
    let drawn = kyse_ui::MenuIcons::new().and_then(|mut icons| {
        for &item in items {
            let (file, data) = (icon_file(item), icons.draw(item)?);
            if std::fs::read(&file).ok().as_ref() != Some(&data) {
                kyse_core::paths::write_atomic(&file, data)?;
            }
        }
        Ok(())
    });
    if let Err(err) = drawn {
        tracing::warn!("icons of the right-click menu: {err:#}");
    }
}

/// Everything that has to be in the registry for these options.
fn entries(items: &[MenuItem], exe: &Path) -> Vec<(String, &'static str, String)> {
    let exe = exe.display();
    let mut all = Vec::new();
    for &item in items {
        let class = class_key(item);
        all.push((class.clone(), "", format!("{APP_NAME}: {}", item.id())));
        all.push((format!(r"{class}\LocalServer32"), "", format!("\"{exe}\" {ARG} {}", item.id())));
        for place in places(item) {
            all.push((place.to_string(), "MUIVerb", APP_NAME.into()));
            all.push((place.to_string(), "Icon", format!("\"{exe}\",0")));
            // Empty: the options are in its own `shell` key.
            all.push((place.to_string(), "SubCommands", String::new()));
            all.push((place.to_string(), "MultiSelectModel", "Player".into()));
            let key = format!(r"{place}\shell\{}", verb(item));
            all.push((key.clone(), "MUIVerb", item.label().into()));
            all.push((key.clone(), "Icon", icon_file(item).display().to_string()));
            // "Player" is any number of files at once.
            all.push((key.clone(), "MultiSelectModel", if item.on() == On::Folder { "Single" } else { "Player" }.into()));
            if item.on() == On::Images {
                let any: Vec<String> = super::images::KNOWN.iter().map(|e| format!("System.FileExtension:=\".{e}\"")).collect();
                all.push((key.clone(), "AppliesTo", any.join(" OR ")));
            }
            all.push((format!(r"{key}\command"), "DelegateExecute", format!("{{{:?}}}", class_id(item))));
        }
    }
    all
}

/// Leaves the menu with exactly these options (none: without the submenu). It
/// is written again at every start: the program may have moved and the language
/// may have changed.
pub fn apply(items: &[MenuItem]) -> bool {
    std::env::current_exe().is_ok_and(|exe| apply_for(items, &exe))
}

fn apply_for(items: &[MenuItem], exe: &Path) -> bool {
    // At start it is done on another thread.
    static ONE_AT_A_TIME: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _turn = ONE_AT_A_TIME.lock();
    draw_icons(items);
    let gone = |key: &str| !reg::key_exists(Root::User, key) || reg::delete_key(Root::User, key);
    let mut ok = true;
    for place in [FILES, FOLDERS] {
        let mine: Vec<String> = items.iter().filter(|i| places(**i).contains(&place)).map(|i| verb(*i)).collect();
        if mine.is_empty() {
            ok &= gone(place);
            continue;
        }
        let shell = format!(r"{place}\shell");
        for old in reg::subkeys(Root::User, &shell).iter().filter(|k| !mine.contains(k)) {
            ok &= gone(&format!(r"{shell}\{old}"));
        }
    }
    for item in MenuItem::ALL.into_iter().filter(|i| !items.contains(i)) {
        ok &= gone(&class_key(item));
        let _ = std::fs::remove_file(icon_file(item));
    }
    if items.is_empty() {
        let _ = std::fs::remove_dir(kyse_core::paths::data_dir().join("menu"));
    }
    entries(items, exe).into_iter().all(|(key, name, text)| {
        let value = Value::Sz(text);
        reg::get(Root::User, &key, name).as_ref() == Some(&value) || reg::set(Root::User, &key, name, &value)
    }) && ok
}

pub fn shown(cfg: &Config) -> Vec<MenuItem> {
    MenuItem::ALL.into_iter().filter(|i| i.shown(cfg)).collect()
}

/// Is there anything in the menu that opens this program?
pub fn opens(exe: &Path) -> bool {
    let start = format!("\"{}\"", exe.display()).to_lowercase();
    MenuItem::ALL.into_iter().any(|item| {
        let command = reg::get(Root::User, &format!(r"{}\LocalServer32", class_key(item)), "");
        matches!(command, Some(Value::Sz(c)) if c.to_lowercase().starts_with(&start))
    })
}

/// If File Explorer opened it for an option of the menu, does it and returns
/// the exit code. With paths after the option, those are used.
pub fn from_args() -> Option<i32> {
    let mut args = std::env::args_os().skip(1);
    if args.next()? != ARG {
        return None;
    }
    let Some(item) = args.next().and_then(|id| MenuItem::from_id(&id.to_string_lossy())) else { return Some(1) };
    crate::platform::enable_dpi_awareness();
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let _ = Config::reread(); // for the language
    let given: Vec<PathBuf> = args.filter(|a| !a.eq_ignore_ascii_case("-Embedding")).map(PathBuf::from).collect();
    let paths = if given.is_empty() { serve(item).unwrap_or_default() } else { given };
    if paths.is_empty() {
        return Some(1);
    }
    Some(match (item, &paths[..]) {
        (MenuItem::EmptyFolder, [folder]) => super::empty_folder::ask_and_empty(folder),
        (MenuItem::UnpackFolder, [folder]) => folders::unpack(folder),
        (MenuItem::EmptySubfolders, [folder]) => folders::delete_empty(folder),
        (MenuItem::IntoNewFolder, _) => folders::into_new(paths),
        _ => forward(item, &paths),
    })
}

// --- what File Explorer hands over

thread_local! {
    static TAKEN: RefCell<Option<Vec<PathBuf>>> = const { RefCell::new(None) };
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(&self, outer: Option<&IUnknown>, iid: *const GUID, object: *mut *mut core::ffi::c_void) -> windows::core::Result<()> {
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IExecuteCommand = Command::default().into();
        unsafe { command.query(iid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(IExecuteCommand, IObjectWithSelection)]
#[derive(Default)]
struct Command {
    items: RefCell<Option<IShellItemArray>>,
}

impl IObjectWithSelection_Impl for Command_Impl {
    fn SetSelection(&self, items: Option<&IShellItemArray>) -> windows::core::Result<()> {
        *self.items.borrow_mut() = items.cloned();
        Ok(())
    }

    fn GetSelection(&self, iid: *const GUID, object: *mut *mut core::ffi::c_void) -> windows::core::Result<()> {
        let items = self.items.borrow().clone().ok_or_else(|| windows::core::Error::from(E_FAIL))?;
        unsafe { items.query(iid, object).ok() }
    }
}

impl IExecuteCommand_Impl for Command_Impl {
    fn SetKeyState(&self, _keys: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn SetParameters(&self, _parameters: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn SetPosition(&self, _at: &POINT) -> windows::core::Result<()> {
        Ok(())
    }
    fn SetShowWindow(&self, _show: i32) -> windows::core::Result<()> {
        Ok(())
    }
    fn SetNoShowUI(&self, _quiet: BOOL) -> windows::core::Result<()> {
        Ok(())
    }
    fn SetDirectory(&self, _folder: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    /// File Explorer waits for this to return: here it is only noted.
    fn Execute(&self) -> windows::core::Result<()> {
        let paths = self.items.borrow().as_ref().map(|items| unsafe { read(items) });
        TAKEN.with_borrow_mut(|taken| *taken = Some(paths.unwrap_or_default()));
        unsafe { PostQuitMessage(0) };
        Ok(())
    }
}

unsafe fn read(items: &IShellItemArray) -> Vec<PathBuf> {
    let count = items.GetCount().unwrap_or(0);
    (0..count)
        .filter_map(|i| {
            let name = items.GetItemAt(i).ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0 as *const _));
            path
        })
        .collect()
}

/// Waits for File Explorer to say what was selected.
fn serve(item: MenuItem) -> Option<Vec<PathBuf>> {
    unsafe {
        let factory: IClassFactory = Factory.into();
        let cookie = CoRegisterClassObject(&class_id(item), &factory, CLSCTX_LOCAL_SERVER, REGCLS_SINGLEUSE).ok()?;
        let timer = SetTimer(None, 0, PATIENCE_MS, None);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            if msg.hwnd.is_invalid() && msg.message == WM_TIMER && msg.wParam.0 == timer {
                break;
            }
            DispatchMessageW(&msg);
        }
        let _ = CoRevokeClassObject(cookie);
    }
    TAKEN.take()
}

// --- from there to the running Kyse

fn pack(item: MenuItem, paths: &[PathBuf]) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    let mut data: Vec<u16> = item.id().encode_utf16().collect();
    for path in paths {
        data.push(0);
        data.extend(path.as_os_str().encode_wide());
    }
    data
}

fn unpack(data: &[u16]) -> Option<(MenuItem, Vec<PathBuf>)> {
    use std::os::windows::ffi::OsStringExt;
    let mut parts = data.split(|c| *c == 0);
    let item = MenuItem::from_id(&String::from_utf16_lossy(parts.next()?))?;
    let paths: Vec<PathBuf> = parts.filter(|p| !p.is_empty()).map(|p| std::ffi::OsString::from_wide(p).into()).collect();
    (!paths.is_empty()).then_some((item, paths))
}

fn window() -> Option<HWND> {
    unsafe { FindWindowExW(HWND_MESSAGE, None, WINDOW, None).ok().filter(|h| !h.is_invalid()) }
}

/// To the Kyse that is running; if there is none, it is opened.
fn forward(item: MenuItem, paths: &[PathBuf]) -> i32 {
    let target = window().or_else(|| {
        std::process::Command::new(std::env::current_exe().ok()?).spawn().ok()?;
        let start = Instant::now();
        while start.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(200));
            if let Some(found) = window() {
                return Some(found);
            }
        }
        None
    });
    let data = pack(item, paths);
    let taken = target.is_some_and(|target| unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(target, Some(&mut process));
        // Its window has to be able to come to the front.
        let _ = AllowSetForegroundWindow(process);
        let copy = COPYDATASTRUCT { dwData: REQUEST, cbData: (data.len() * 2) as u32, lpData: data.as_ptr() as *mut _ };
        let mut answer = 0usize;
        SendMessageTimeoutW(target, WM_COPYDATA, WPARAM(0), LPARAM(&copy as *const _ as isize), SMTO_ABORTIFHUNG, 5000, Some(&mut answer));
        answer == 1
    });
    if !taken {
        folders::say(item.label(), t!("Kyse isn't answering. Open it and try again."), MB_OK | MB_ICONWARNING);
        return 1;
    }
    0
}

thread_local! {
    static REQUESTS: RefCell<VecDeque<(MenuItem, Vec<PathBuf>)>> = const { RefCell::new(VecDeque::new()) };
    static WAKE: Cell<u32> = const { Cell::new(0) };
}

/// Starts taking requests, on the main thread. `wake` is the thread message that
/// says there is one.
pub fn listen(wake: u32) -> windows::core::Result<()> {
    WAKE.set(wake);
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: WINDOW, ..Default::default() };
        RegisterClassW(&class);
        CreateWindowExW(WINDOW_EX_STYLE(0), WINDOW, &HSTRING::new(), WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, instance, None)?;
    }
    Ok(())
}

pub fn next_request() -> Option<(MenuItem, Vec<PathBuf>)> {
    REQUESTS.with_borrow_mut(VecDeque::pop_front)
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let copy = &*(lparam.0 as *const COPYDATASTRUCT);
        if copy.dwData == REQUEST && !copy.lpData.is_null() {
            // It may not be aligned for u16.
            let bytes = std::slice::from_raw_parts(copy.lpData as *const u8, copy.cbData as usize);
            let data: Vec<u16> = bytes.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
            if let Some(request) = unpack(&data) {
                REQUESTS.with_borrow_mut(|r| r.push_back(request));
                let _ = PostThreadMessageW(GetCurrentThreadId(), WAKE.get(), WPARAM(0), LPARAM(0));
                return LRESULT(1);
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requests_survive_the_trip() {
        let paths = vec![PathBuf::from(r"C:\ñandú 日本\a b.txt"), PathBuf::from(r"\\server\share\x")];
        assert_eq!(unpack(&pack(MenuItem::Rename, &paths)), Some((MenuItem::Rename, paths)));
        assert_eq!(unpack(&pack(MenuItem::Rename, &[])), None);
        assert_eq!(unpack(&"nothing\0C:\\x".encode_utf16().collect::<Vec<_>>()), None);
    }

    #[test]
    fn each_option_is_only_where_it_makes_sense() {
        let all = entries(&MenuItem::ALL, Path::new(r"C:\Kyse\kyse.exe"));
        let has = |place: &str, item: MenuItem| all.iter().any(|(key, ..)| *key == format!(r"{place}\shell\{}", verb(item)));
        assert!(has(FILES, MenuItem::Rename) && has(FOLDERS, MenuItem::Rename));
        assert!(has(FILES, MenuItem::CopyText) && !has(FOLDERS, MenuItem::CopyText));
        assert!(!has(FILES, MenuItem::EmptyFolder) && has(FOLDERS, MenuItem::EmptyFolder));
        assert!(entries(&[MenuItem::EmptyFolder], Path::new("x")).iter().all(|(key, ..)| !key.starts_with(FILES)));
        let classes: std::collections::HashSet<String> = MenuItem::ALL.into_iter().map(class_key).collect();
        assert_eq!(classes.len(), MenuItem::ALL.len());
    }

    /// Changes this account's menu for a moment. It isn't done if the entries are
    /// already there.
    #[test]
    #[ignore]
    fn the_submenu_comes_and_goes() {
        let there = |key: &str| reg::key_exists(Root::User, key);
        assert!(!there(FILES) && !there(FOLDERS), "the submenu is already there");
        let exe = std::env::current_exe().unwrap();
        assert!(apply(&MenuItem::ALL) && apply(&MenuItem::ALL) && opens(&exe) && !opens(Path::new(r"C:\other\kyse.exe")));
        assert_eq!(reg::subkeys(Root::User, &format!(r"{FOLDERS}\shell")).len(), 9);
        assert!(apply(&[MenuItem::EmptyFolder]) && !there(FILES) && !there(&class_key(MenuItem::Rename)));
        assert_eq!(reg::subkeys(Root::User, &format!(r"{FOLDERS}\shell")), [verb(MenuItem::EmptyFolder)]);
        assert!(apply(&[]) && !there(FOLDERS) && !there(&class_key(MenuItem::EmptyFolder)) && !opens(&exe));
    }

    /// Opens the right-click menu of three files like File Explorer does and
    /// chooses "Move into a new folder", with the program in `KYSE_EXE`. The
    /// registry has to be the real one: not from a packaged app.
    #[test]
    #[ignore]
    fn file_explorer_hands_over_the_whole_selection() {
        use windows::Win32::UI::Shell::Common::ITEMIDLIST;
        use windows::Win32::UI::Shell::{
            BHID_SFUIObject, IContextMenu, IContextMenu2, SHCreateShellItemArrayFromIDLists, SHParseDisplayName, CMF_NORMAL, CMINVOKECOMMANDINFO,
        };
        use windows::Win32::UI::WindowsAndMessaging::{
            CreatePopupMenu, GetMenuItemCount, GetMenuItemID, GetMenuStringW, GetSubMenu, PeekMessageW, HMENU, MF_BYPOSITION, PM_REMOVE, SW_SHOWNORMAL, WM_INITMENUPOPUP,
        };
        let exe = PathBuf::from(std::env::var_os("KYSE_EXE").expect("KYSE_EXE"));
        assert!(!reg::key_exists(Root::User, FILES) && !reg::key_exists(Root::User, FOLDERS), "the submenu is already there");
        let root = std::env::temp_dir().join(format!("kyse-menu-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        for name in ["a.txt", "ñ 日本.jpg", "c.png"] {
            std::fs::write(root.join(name), name).unwrap();
        }
        std::fs::create_dir(root.join("folder")).unwrap();
        assert!(apply_for(&MenuItem::ALL, &exe));
        let texts = |menu: HMENU| -> Vec<String> {
            (0..unsafe { GetMenuItemCount(menu) } as u32)
                .map(|i| {
                    let mut text = [0u16; 200];
                    let n = unsafe { GetMenuStringW(menu, i, Some(&mut text), MF_BYPOSITION) };
                    String::from_utf16_lossy(&text[..n as usize])
                })
                .collect()
        };
        let open = |names: &[&str]| unsafe {
            let ids: Vec<*const ITEMIDLIST> = names
                .iter()
                .map(|n| {
                    let mut id = std::ptr::null_mut();
                    SHParseDisplayName(&HSTRING::from(root.join(n).as_os_str()), None, &mut id, 0, None).unwrap();
                    id as *const _
                })
                .collect();
            let menu: IContextMenu = SHCreateShellItemArrayFromIDLists(&ids).unwrap().BindToHandler(None, &BHID_SFUIObject).unwrap();
            let popup = CreatePopupMenu().unwrap();
            menu.QueryContextMenu(popup, 0, 1, 0x7fff, CMF_NORMAL).ok().unwrap();
            let at = texts(popup).iter().position(|t| t == APP_NAME).expect("the submenu is there") as i32;
            let sub = GetSubMenu(popup, at);
            let _ = menu.cast::<IContextMenu2>().unwrap().HandleMenuMsg(WM_INITMENUPOPUP, WPARAM(sub.0 as usize), LPARAM(at as isize));
            (menu, sub)
        };
        let seen = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let folder = texts(open(&["folder"]).1);
            let picture = texts(open(&["c.png"]).1);
            let text = texts(open(&["a.txt"]).1);
            let (menu, sub) = open(&["a.txt", "ñ 日本.jpg", "c.png"]);
            let many = texts(sub);
            let at = many.iter().position(|t| *t == MenuItem::IntoNewFolder.label()).unwrap() as i32;
            let info = CMINVOKECOMMANDINFO {
                cbSize: std::mem::size_of::<CMINVOKECOMMANDINFO>() as u32,
                lpVerb: windows::core::PCSTR((GetMenuItemID(sub, at) - 1) as usize as *const u8),
                nShow: SW_SHOWNORMAL.0,
                ..Default::default()
            };
            menu.InvokeCommand(&info).unwrap();
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(10) && root.join("a.txt").exists() {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            std::thread::sleep(Duration::from_millis(500));
            (folder, picture, text, many)
        }));
        assert!(apply(&[]));
        let moved: Vec<bool> = ["a.txt", "ñ 日本.jpg", "c.png"].iter().map(|n| root.join(t!("New folder")).join(n).exists() || root.join("Carpeta nueva").join(n).exists()).collect();
        let _ = std::fs::remove_dir_all(&root);
        let (folder, picture, text, many) = seen.unwrap();
        println!("folder: {folder:?}\npicture: {picture:?}\ntext: {text:?}\nmany: {many:?}\nmoved: {moved:?}");
        assert_eq!((folder.len(), picture.len(), text.len()), (9, 7, 5));
        assert_eq!(moved, [true; 3], "all of them, in the same folder");
    }
}
