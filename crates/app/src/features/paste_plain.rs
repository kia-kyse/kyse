//! Paste as plain text: leaves only the text in the clipboard (no formatting,
//! colors or images), optionally transformed (capitals, lower case, one line),
//! and simulates Ctrl+V.

use std::thread;
use std::time::{Duration, Instant};

use anyhow::Result;
use kyse_core::text::Transform;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, VIRTUAL_KEY, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

/// It runs on a separate thread so the UI doesn't freeze while we wait for the
/// user to let go of the shortcut's keys.
pub fn trigger(transform: Transform) {
    thread::spawn(move || {
        if let Err(err) = run(transform) {
            tracing::warn!("pasting as plain text failed: {err:#}");
        }
    });
}

/// Pastes `text` into the active window (clipboard history). It leaves it in
/// the clipboard, as if it had been copied.
pub fn paste_text(text: String) {
    thread::spawn(move || {
        wait_for_modifiers_released(Duration::from_millis(1500));
        // The previous window takes a moment to get the focus back.
        thread::sleep(Duration::from_millis(60));
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
            Ok(()) => {
                thread::sleep(Duration::from_millis(30));
                send_ctrl_v();
            }
            Err(err) => tracing::warn!("couldn't paste from the history: {err}"),
        }
    });
}

/// The same, with an image.
pub fn paste_image(image: std::sync::Arc<super::clipboard_image::Image>) {
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        wait_for_modifiers_released(Duration::from_millis(1500));
        thread::sleep(Duration::from_millis(60));
        match super::clipboard_image::write(&image.png) {
            Ok(()) => {
                thread::sleep(Duration::from_millis(30));
                send_ctrl_v();
            }
            Err(err) => tracing::warn!("couldn't paste the image: {err}"),
        }
        unsafe { CoUninitialize() };
    });
}

fn run(transform: Transform) -> Result<()> {
    wait_for_modifiers_released(Duration::from_millis(1500));

    let mut clipboard = arboard::Clipboard::new()?;
    let Ok(text) = clipboard.get_text() else {
        return Ok(()); // there is no text in the clipboard
    };
    if transform != Transform::Plain {
        // The transformed text is only passing through: keep it out of the history.
        super::clipboard_watch::quiet_for(1000);
    }
    // `set_text` empties the clipboard before writing: the formatting is lost.
    clipboard.set_text(transform.apply(&text))?;

    thread::sleep(Duration::from_millis(30));
    send_ctrl_v();
    // Transformations must not change what the user copied: after pasting, the
    // clipboard has its text again (now without formatting).
    if transform != Transform::Plain {
        thread::sleep(Duration::from_millis(400));
        clipboard.set_text(text)?;
    }
    Ok(())
}

/// If we sent Ctrl+V with Win or Alt still pressed, the app would get another
/// combination. We wait for them to be released (up to a limit).
pub(crate) fn wait_for_modifiers_released(limit: Duration) {
    let start = Instant::now();
    let held = || {
        [VK_LWIN, VK_RWIN, VK_MENU, VK_SHIFT, VK_CONTROL]
            .iter()
            .any(|vk| unsafe { GetAsyncKeyState(vk.0 as i32) } as u16 & 0x8000 != 0)
    };
    while held() && start.elapsed() < limit {
        thread::sleep(Duration::from_millis(10));
    }
}

pub(crate) fn key(vk: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

/// Presses these keys at once and releases them in reverse.
pub(crate) fn press(keys: &[VIRTUAL_KEY]) {
    let inputs: Vec<INPUT> = keys.iter().map(|&k| key(k, false)).chain(keys.iter().rev().map(|&k| key(k, true))).collect();
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::warn!("SendInput only sent {sent} of {} events", inputs.len());
    }
}

pub(crate) fn send_ctrl_v() {
    let v = VIRTUAL_KEY(b'V' as u16);
    let inputs = [key(VK_CONTROL, false), key(v, false), key(v, true), key(VK_CONTROL, true)];
    let sent = unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        tracing::warn!("SendInput only sent {sent} of {} events", inputs.len());
    }
}
