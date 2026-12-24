//! A sheet of frosted glass behind the menu bar: a layered window can't blur
//! what is behind it, so the glass is another window, right below.

use std::sync::OnceLock;

use windows::core::{s, w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{BOOL, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassExW, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_ERASEBKGND,
    WNDCLASSEXW, WS_DISABLED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// What `SetWindowCompositionAttribute` expects. It isn't documented, but it is
/// the only one that blurs on Windows 10 too, and with the window inactive.
#[repr(C)]
struct AccentPolicy {
    state: u32,
    flags: u32,
    /// `0xAABBGGRR`.
    color: u32,
    animation: u32,
}

#[repr(C)]
struct CompositionData {
    attribute: u32,
    data: *mut AccentPolicy,
    size: usize,
}

const ACCENT_POLICY: u32 = 19;
const ACRYLIC: u32 = 4;
const WITH_COLOR: u32 = 2;

type SetCompositionAttribute = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

fn set_attribute() -> Option<SetCompositionAttribute> {
    static FOUND: OnceLock<Option<SetCompositionAttribute>> = OnceLock::new();
    *FOUND.get_or_init(|| unsafe {
        let user32 = GetModuleHandleW(w!("user32.dll")).ok()?;
        let found = GetProcAddress(user32, s!("SetWindowCompositionAttribute"))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, SetCompositionAttribute>(found))
    })
}

pub struct Glass {
    hwnd: HWND,
    /// What is applied now.
    color: Option<u32>,
    place: Option<RECT>,
}

impl Glass {
    /// `None` if this Windows can't make it.
    pub fn new() -> Option<Self> {
        set_attribute()?;
        unsafe {
            let instance = HINSTANCE::from(GetModuleHandleW(None).ok()?);
            static CLASS: OnceLock<HSTRING> = OnceLock::new();
            let class = CLASS.get_or_init(|| {
                let name = HSTRING::from(format!("{}.Glass", kyse_core::APP_NAME));
                RegisterClassExW(&WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(wndproc),
                    hInstance: instance,
                    lpszClassName: PCWSTR(name.as_ptr()),
                    ..Default::default()
                });
                name
            });
            let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
            let hwnd = CreateWindowExW(ex, class, None, WS_POPUP | WS_DISABLED, 0, 0, 1, 1, None, None, instance, None);
            let hwnd = hwnd.map_err(|err| tracing::warn!("menu bar: without glass: {err}")).ok()?;
            Some(Self { hwnd, color: None, place: None })
        }
    }

    /// Puts it there, right below `above`, with that color (`0xRRGGBB`) on top of
    /// the blur.
    pub fn show(&mut self, place: RECT, rgb: u32, opacity: f32, above: HWND) {
        // Without any color, Windows doesn't blur.
        let alpha = ((opacity.clamp(0.0, 1.0) * 255.0) as u32).max(1);
        let color = alpha << 24 | (rgb & 0xFF) << 16 | rgb & 0xFF00 | (rgb >> 16) & 0xFF;
        if self.color != Some(color) {
            let mut policy = AccentPolicy { state: ACRYLIC, flags: WITH_COLOR, color, animation: 0 };
            let mut data = CompositionData { attribute: ACCENT_POLICY, data: &mut policy, size: std::mem::size_of::<AccentPolicy>() };
            if let Some(set) = set_attribute() {
                unsafe {
                    let _ = set(self.hwnd, &mut data);
                }
            }
            self.color = Some(color);
        }
        if self.place != Some(place) {
            self.place = Some(place);
            let (w, h) = (place.right - place.left, place.bottom - place.top);
            unsafe {
                let _ = SetWindowPos(self.hwnd, above, place.left, place.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
    }

    /// The bar went above the others: the glass follows it.
    pub fn follow(&mut self) {
        self.place = None;
    }

    pub fn hide(&mut self) {
        if self.place.take().is_some() {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
        }
    }
}

impl Drop for Glass {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// It draws nothing: what is seen is what Windows blurs.
unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_ERASEBKGND {
        return LRESULT(1);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}
