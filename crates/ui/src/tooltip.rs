//! Native Windows tooltips (`tooltips_class32`): system delays, style of the
//! current theme and readable by Narrator. For controls that only have an icon
//! (the taskbar button, back and forward in Settings...).

use windows::core::PWSTR;
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::UI::Controls::{
    TOOLTIPS_CLASSW, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_DELTOOLW, TTM_NEWTOOLRECTW, TTM_SETMAXTIPWIDTH,
    TTM_UPDATETIPTEXTW, TTS_ALWAYSTIP, TTS_NOPREFIX, TTTOOLINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, SendMessageW, CW_USEDEFAULT, WINDOW_STYLE, WS_EX_TOPMOST, WS_POPUP,
};

/// A tooltips control for a window, with several areas (`id`).
pub struct Tooltips {
    tip: HWND,
    owner: HWND,
    /// Added areas: id, rectangle (client px) and current text.
    tools: Vec<(usize, RECT, String)>,
}

impl Tooltips {
    pub fn new(owner: HWND) -> Option<Self> {
        let tip = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST,
                TOOLTIPS_CLASSW,
                None,
                WINDOW_STYLE(WS_POPUP.0 | TTS_ALWAYSTIP | TTS_NOPREFIX),
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                owner,
                None,
                None,
                None,
            )
        };
        match tip {
            Ok(tip) => {
                // Allows two-line texts ("\n").
                unsafe { SendMessageW(tip, TTM_SETMAXTIPWIDTH, WPARAM(0), LPARAM(360)) };
                Some(Self { tip, owner, tools: Vec::new() })
            }
            Err(err) => {
                tracing::warn!("couldn't create the tooltips: {err}");
                None
            }
        }
    }

    /// Sets (or updates) the area `id`. `None` removes it.
    pub fn set(&mut self, id: usize, zone: Option<(RECT, &str)>) {
        let existing = self.tools.iter().position(|(i, ..)| *i == id);
        match (zone, existing) {
            (None, None) => {}
            (None, Some(i)) => {
                let mut info = self.info(id, RECT::default(), None);
                unsafe { SendMessageW(self.tip, TTM_DELTOOLW, WPARAM(0), LPARAM(&mut info as *mut _ as isize)) };
                self.tools.remove(i);
            }
            (Some((rect, text)), None) => {
                let mut wide = wide(text);
                let mut info = self.info(id, rect, Some(&mut wide));
                unsafe { SendMessageW(self.tip, TTM_ADDTOOLW, WPARAM(0), LPARAM(&mut info as *mut _ as isize)) };
                self.tools.push((id, rect, text.to_string()));
            }
            (Some((rect, text)), Some(i)) => {
                let (_, old_rect, old_text) = &self.tools[i];
                if !same_rect(old_rect, &rect) {
                    let mut info = self.info(id, rect, None);
                    unsafe { SendMessageW(self.tip, TTM_NEWTOOLRECTW, WPARAM(0), LPARAM(&mut info as *mut _ as isize)) };
                }
                if old_text != text {
                    let mut wide = wide(text);
                    let mut info = self.info(id, rect, Some(&mut wide));
                    unsafe { SendMessageW(self.tip, TTM_UPDATETIPTEXTW, WPARAM(0), LPARAM(&mut info as *mut _ as isize)) };
                }
                self.tools[i] = (id, rect, text.to_string());
            }
        }
    }

    fn info(&self, id: usize, rect: RECT, text: Option<&mut Vec<u16>>) -> TTTOOLINFOW {
        TTTOOLINFOW {
            cbSize: std::mem::size_of::<TTTOOLINFOW>() as u32,
            uFlags: TTF_SUBCLASS,
            hwnd: self.owner,
            uId: id,
            rect,
            lpszText: text.map(|t| PWSTR(t.as_mut_ptr())).unwrap_or(PWSTR::null()),
            ..Default::default()
        }
    }
}

impl Drop for Tooltips {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.tip);
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn same_rect(a: &RECT, b: &RECT) -> bool {
    (a.left, a.top, a.right, a.bottom) == (b.left, b.top, b.right, b.bottom)
}

/// Rectangle in client px from one in DIPs.
pub fn px(r: crate::gfx::Rect, scale: f32) -> RECT {
    RECT {
        left: (r.left * scale).floor() as i32,
        top: (r.top * scale).floor() as i32,
        right: (r.right * scale).ceil() as i32,
        bottom: (r.bottom * scale).ceil() as i32,
    }
}
