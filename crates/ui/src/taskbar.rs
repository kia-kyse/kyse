//! Hides the Windows taskbar while the Mac-style menu bar takes its place, and
//! always gives it back.
//!
//! It is set to hide automatically (that way windows can use its space) and, on
//! the main display, it becomes see-through and lets clicks pass. Nothing of
//! Explorer's is touched beyond that. What it was like is saved in a file before
//! starting: if Kyse closes badly, a small process of its own (`--guard`) puts
//! it back, and if that fails too, Kyse does when it opens again.

use std::path::PathBuf;
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, COLORREF, HWND, LPARAM};
use windows::Win32::System::Threading::{OpenProcess, WaitForSingleObject, INFINITE, PROCESS_SYNCHRONIZE};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_B, VK_LWIN,
};
use windows::Win32::UI::Shell::{SHAppBarMessage, ABM_GETSTATE, ABM_SETSTATE, ABS_AUTOHIDE, APPBARDATA};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW, SetLayeredWindowAttributes, SetWindowLongPtrW, GWL_EXSTYLE, LWA_ALPHA,
    WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

const ARG: &str = "--guard";
/// How long the taskbar has to receive the keyboard after being asked to show.
const SHOW_GRACE: Duration = Duration::from_millis(1200);

/// What the taskbar was like before hiding it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Before {
    /// `ABS_AUTOHIDE` and the like.
    state: u32,
    /// It already was a layered window.
    layered: bool,
    /// The process that hid it.
    owner: u32,
}

impl Before {
    fn file() -> PathBuf {
        kyse_core::paths::data_dir().join("taskbar-before.txt")
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split_whitespace();
        let state = parts.next()?.parse().ok()?;
        Some(Self { state, layered: parts.next()? == "layered", owner: parts.next()?.parse().ok()? })
    }

    fn text(self) -> String {
        format!("{} {} {}\n", self.state, if self.layered { "layered" } else { "normal" }, self.owner)
    }

    fn read() -> Option<Self> {
        Self::parse(&std::fs::read_to_string(Self::file()).ok()?)
    }
}

// While Explorer answers, it sends messages to Kyse's windows, which look at this:
// nothing stays locked in the meantime.
static ON: AtomicBool = AtomicBool::new(false);
/// Shown for a while, since then.
static PEEK: Mutex<Option<Instant>> = Mutex::new(None);
static GUARD: Mutex<Option<Child>> = Mutex::new(None);

/// Whether it is hidden now (or shown only for a while).
pub fn hidden() -> bool {
    ON.load(Ordering::Relaxed)
}

/// Whether it is being shown for a while.
pub fn peeking() -> bool {
    peek_since().is_some()
}

fn peek_since() -> Option<Instant> {
    *PEEK.lock().unwrap()
}

fn set_peek(since: Option<Instant>) {
    *PEEK.lock().unwrap() = since;
}

/// Hides it, or hides it again if Windows brought it back. Asking twice costs
/// almost nothing.
pub fn hide() {
    let Some(tray) = tray() else { return };
    if !hidden() {
        // From a time when it couldn't be given back: what counts is what it was like
        // then.
        let owner = std::process::id();
        let before = Before::read().map_or_else(
            || Before { state: state(), layered: ex_style(tray) & WS_EX_LAYERED.0 != 0, owner },
            |before| Before { owner, ..before },
        );
        let _ = std::fs::create_dir_all(kyse_core::paths::data_dir());
        if let Err(err) = std::fs::write(Before::file(), before.text()) {
            // Without being able to write it down, it wouldn't be safe.
            tracing::warn!("taskbar: it stays, there is nowhere to save what it was like: {err}");
            return;
        }
        ON.store(true, Ordering::Relaxed);
        *GUARD.lock().unwrap() = start_guard();
        tracing::info!("taskbar hidden");
    }
    let state = state();
    if state & ABS_AUTOHIDE == 0 {
        set_state(state | ABS_AUTOHIDE);
    }
    if !peeking() {
        see_through(tray);
    }
}

/// After a change of the window in front: hides it again if it was showing for a
/// while and is no longer in use, or if Windows brought it back.
pub fn keep_hidden() {
    if !hidden() || peek_since().is_some_and(|since| in_use() || since.elapsed() < SHOW_GRACE) {
        return;
    }
    set_peek(None);
    if let Some(tray) = tray().filter(|&t| ex_style(t) & SEE_THROUGH != SEE_THROUGH) {
        see_through(tray);
    }
}

/// Shows it until something else is clicked, with the keyboard in the icons next
/// to the clock.
pub fn peek() {
    let Some(tray) = tray().filter(|_| hidden()) else { return };
    set_peek(Some(Instant::now()));
    unsafe {
        let _ = SetLayeredWindowAttributes(tray, COLORREF(0), 255, LWA_ALPHA);
        SetWindowLongPtrW(tray, GWL_EXSTYLE, (ex_style(tray) & !WS_EX_TRANSPARENT.0) as isize);
    }
    // Win+B: Windows brings it out from the edge and leaves it out while it has the
    // keyboard.
    press(&[VK_LWIN, VK_B]);
}

/// Leaves it as it was. Without having hidden it, it does nothing.
pub fn restore() {
    if !ON.swap(false, Ordering::Relaxed) {
        return;
    }
    set_peek(None);
    give_back();
    let guard = GUARD.lock().unwrap().take();
    if let Some(mut guard) = guard {
        let _ = guard.kill();
        let _ = guard.wait();
    }
    tracing::info!("taskbar back");
}

/// If the last time there was no chance to give it back, now.
pub fn undo_leftovers() {
    if Before::file().exists() {
        give_back();
    }
    ON.store(false, Ordering::Relaxed);
    set_peek(None);
}

fn give_back() {
    let before = Before::read();
    if let Some(tray) = tray() {
        let ex = ex_style(tray);
        unsafe {
            if ex & WS_EX_LAYERED.0 != 0 {
                let _ = SetLayeredWindowAttributes(tray, COLORREF(0), 255, LWA_ALPHA);
            }
            let mut wanted = ex & !WS_EX_TRANSPARENT.0;
            if before.is_some_and(|b| !b.layered) {
                wanted &= !WS_EX_LAYERED.0;
            }
            if wanted != ex {
                SetWindowLongPtrW(tray, GWL_EXSTYLE, wanted as isize);
            }
        }
        if let Some(before) = before {
            set_state(before.state);
        }
        let _ = std::fs::remove_file(Before::file());
    }
    // Without a taskbar (Explorer is restarting) the file stays for next time.
}

/// `kyse --guard <process>`: waits for Kyse to end and, if it left the taskbar
/// hidden, gives it back.
pub fn from_args() -> Option<i32> {
    let mut args = std::env::args().skip(1);
    if args.next()? != ARG {
        return None;
    }
    let Some(pid) = args.next().and_then(|p| p.parse::<u32>().ok()) else { return Some(2) };
    unsafe {
        // If it can't be opened it is because it has already ended.
        if let Ok(kyse) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(kyse, INFINITE);
            let _ = CloseHandle(kyse);
        }
    }
    // Explorer may be restarting too.
    for _ in 0..40 {
        // Another Kyse may have started since: what it hides is its own business.
        if Before::read().is_none_or(|before| before.owner != pid) {
            break;
        }
        undo_leftovers();
        std::thread::sleep(Duration::from_millis(500));
    }
    Some(0)
}

fn start_guard() -> Option<Child> {
    // In the tests there is no Kyse to start.
    if cfg!(test) {
        return None;
    }
    let started = std::env::current_exe().and_then(|exe| Command::new(exe).arg(ARG).arg(std::process::id().to_string()).spawn());
    started.map_err(|err| tracing::warn!("taskbar: nobody will watch over it: {err}")).ok()
}

fn tray() -> Option<HWND> {
    unsafe { FindWindowW(w!("Shell_TrayWnd"), None) }.ok().filter(|h| !h.is_invalid())
}

fn ex_style(hwnd: HWND) -> u32 {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 }
}

const SEE_THROUGH: u32 = WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0;

/// It can't be seen, and the clicks go to whatever is below.
fn see_through(tray: HWND) {
    unsafe {
        let ex = ex_style(tray);
        if ex & SEE_THROUGH != SEE_THROUGH {
            SetWindowLongPtrW(tray, GWL_EXSTYLE, (ex | SEE_THROUGH) as isize);
        }
        if let Err(err) = SetLayeredWindowAttributes(tray, COLORREF(0), 0, LWA_ALPHA) {
            tracing::warn!("taskbar: it can't be made see-through: {err}");
        }
    }
}

fn data() -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: tray().unwrap_or_default(), ..Default::default() }
}

fn state() -> u32 {
    unsafe { SHAppBarMessage(ABM_GETSTATE, &mut data()) as u32 }
}

fn set_state(state: u32) {
    let mut data = APPBARDATA { lParam: LPARAM(state as isize), ..data() };
    unsafe { SHAppBarMessage(ABM_SETSTATE, &mut data) };
}

/// The taskbar, or something that comes out of it, has the keyboard.
fn in_use() -> bool {
    let mut class = [0u16; 64];
    let len = unsafe { GetClassNameW(GetForegroundWindow(), &mut class) };
    is_taskbar_class(&String::from_utf16_lossy(&class[..len.max(0) as usize]))
}

fn is_taskbar_class(class: &str) -> bool {
    matches!(
        class,
        // The taskbar, the hidden icons on Windows 11 and 10, and the thumbnails.
        "Shell_TrayWnd" | "TopLevelWindowForOverflowXamlIsland" | "NotifyIconOverflowWindow" | "XamlExplorerHostIslandWindow" | "TaskListThumbnailWnd"
    )
}

/// Presses these keys at once and releases them.
pub fn press(keys: &[VIRTUAL_KEY]) {
    let key = |vk: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: vk, dwFlags: flags, ..Default::default() } },
    };
    let down = keys.iter().map(|&k| key(k, KEYBD_EVENT_FLAGS(0)));
    let up = keys.iter().rev().map(|&k| key(k, KEYEVENTF_KEYUP));
    let inputs: Vec<INPUT> = down.chain(up).collect();
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::warn!("the keys didn't go through ({sent} of {})", inputs.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_it_was_like_survives_the_file() {
        for before in [Before { state: 0, layered: false, owner: 7 }, Before { state: 3, layered: true, owner: 4100 }] {
            assert_eq!(Before::parse(&before.text()), Some(before));
        }
        // Half written or by hand: better not to guess.
        for text in ["", "layered", "2", "2 normal", "x normal 7"] {
            assert_eq!(Before::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn without_hiding_it_there_is_nothing_to_undo() {
        restore();
        keep_hidden();
        peek();
        assert!(!hidden() && !peeking());
    }

    #[test]
    fn only_the_taskbar_keeps_it_in_view() {
        assert!(is_taskbar_class("Shell_TrayWnd") && is_taskbar_class("NotifyIconOverflowWindow"));
        assert!(!is_taskbar_class("Notepad") && !is_taskbar_class(""));
    }
}
