//! Creation of the windows: the layered ones (island, button and panel) and the
//! normal Settings window.

use std::sync::OnceLock;

use anyhow::Result;
use kyse_core::APP_NAME;
use windows::core::HSTRING;
use kyse_core::icon::Logo;
use windows::Win32::Foundation::{HINSTANCE, HWND};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, LoadCursorW, RegisterClassExW, IDC_ARROW, WINDOW_EX_STYLE, WNDCLASSEXW, WNDPROC,
    WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

fn class_name() -> &'static HSTRING {
    static NAME: OnceLock<HSTRING> = OnceLock::new();
    NAME.get_or_init(|| HSTRING::from(format!("{APP_NAME}.LayeredWindow")))
}

/// Creates a layered pop-up window, always on top and out of the taskbar and
/// Alt+Tab. If `activatable` is `false`, it never steals the focus.
pub fn create_layered(title: &str, activatable: bool, wndproc: WNDPROC) -> Result<HWND> {
    unsafe {
        let instance = HINSTANCE::from(GetModuleHandleW(None)?);
        let class = class_name();
        static REGISTERED: OnceLock<()> = OnceLock::new();
        REGISTERED.get_or_init(|| {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: wndproc,
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: windows::core::PCWSTR(class.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });

        let mut ex: WINDOW_EX_STYLE = WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        if !activatable {
            ex |= WS_EX_NOACTIVATE;
        }
        let hwnd = CreateWindowExW(
            ex,
            class,
            &HSTRING::from(format!("{APP_NAME} {title}")),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            instance,
            None,
        )?;
        Ok(hwnd)
    }
}

/// It was made so as never to take the keyboard.
pub(crate) fn never_activates(hwnd: HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowLongPtrW, GWL_EXSTYLE};
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_NOACTIVATE.0 != 0 }
}

/// Creates the normal Settings window (hidden): with a border, in the taskbar
/// and in Alt+Tab, with the app's icon and the title bar following Windows'
/// light or dark mode.
pub fn create_settings(wndproc: WNDPROC, dark: bool) -> Result<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{WS_OVERLAPPEDWINDOW, CW_USEDEFAULT};
    unsafe {
        let instance = HINSTANCE::from(GetModuleHandleW(None)?);
        static CLASS: OnceLock<HSTRING> = OnceLock::new();
        let class = CLASS.get_or_init(|| {
            let name = HSTRING::from(format!("{APP_NAME}.SettingsWindow"));
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: wndproc,
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpszClassName: windows::core::PCWSTR(name.as_ptr()),
                ..Default::default()
            };
            RegisterClassExW(&wc);
            name
        });
        let hwnd = CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            class,
            &HSTRING::from(tf!("{APP_NAME} Settings")),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            900,
            640,
            None,
            None,
            instance,
            None,
        )?;
        set_dark_title_bar(hwnd, dark);
        set_app_icon(hwnd, dark);
        round_corners(hwnd);
        // No Windows title bar: Settings draws it (WM_NCCALCSIZE).
        use windows::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER};
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        Ok(hwnd)
    }
}

/// The installer's window (hidden): fixed size, with the title bar drawn inside
/// like the one in Settings.
pub fn create_setup(wndproc: WNDPROC, title: &str, dark: bool) -> Result<HWND> {
    use windows::Win32::UI::WindowsAndMessaging::{
        SetWindowPos, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_CAPTION, WS_MINIMIZEBOX, WS_SYSMENU,
    };
    unsafe {
        let instance = HINSTANCE::from(GetModuleHandleW(None)?);
        let class = HSTRING::from(format!("{APP_NAME}.SetupWindow"));
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: wndproc,
            hInstance: instance,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: windows::core::PCWSTR(class.as_ptr()),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        let style = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(WINDOW_EX_STYLE::default(), &class, &HSTRING::from(title), style, 0, 0, 100, 100, None, None, instance, None)?;
        set_dark_title_bar(hwnd, dark);
        set_app_icon(hwnd, dark);
        round_corners(hwnd);
        let _ = SetWindowPos(hwnd, None, 0, 0, 0, 0, SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER);
        Ok(hwnd)
    }
}

/// Windows 11 rounded corners and shadow. The client area takes the whole
/// window (own title bar): without extending the frame by 1 px, DWM removes
/// both.
fn round_corners(hwnd: HWND) {
    use windows::Win32::Graphics::Dwm::{
        DwmExtendFrameIntoClientArea, DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    use windows::Win32::UI::Controls::MARGINS;
    unsafe {
        let margins = MARGINS { cxLeftWidth: 0, cxRightWidth: 0, cyTopHeight: 1, cyBottomHeight: 0 };
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        let corner = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &corner as *const _ as *const _,
            std::mem::size_of_val(&corner) as u32,
        );
    }
}

/// Thickness of the border Windows hides off the screen when maximizing.
pub fn maximized_inset(hwnd: HWND) -> i32 {
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{SM_CXFRAME, SM_CXPADDEDBORDER};
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        GetSystemMetricsForDpi(SM_CXFRAME, dpi) + GetSystemMetricsForDpi(SM_CXPADDEDBORDER, dpi)
    }
}

/// Dark or light title bar (Windows 11).
pub fn set_dark_title_bar(hwnd: HWND, dark: bool) {
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
    let value = BOOL::from(dark);
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &value as *const BOOL as *const _,
            std::mem::size_of::<BOOL>() as u32,
        );
    }
}

/// The logo that goes on a window's background, and its color if it doesn't
/// bring its own: with Kyse paused, the closed knife.
pub(crate) fn app_logo(dark: bool) -> (Logo, Option<[u8; 3]>) {
    match (crate::panel::paused(), dark) {
        (false, true) => (Logo::Dark, None),
        (false, false) => (Logo::Main, None),
        (true, true) => (Logo::Paused, None),
        // The drawing's light gray wouldn't be seen on a light background.
        (true, false) => (Logo::Paused, Some([0x50, 0x50, 0x50])),
    }
}

/// Sets the logo on the window (taskbar, Alt+Tab and thumbnails): on black in
/// dark mode and on cream in light mode, each size drawn separately so it looks
/// sharp.
pub fn set_app_icon(hwnd: HWND, dark: bool) {
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi};
    use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, SendMessageW, HICON, ICON_BIG, ICON_SMALL, SM_CXICON, SM_CXSMICON, WM_SETICON};
    // The closed knife has no background: the one that counts is the taskbar's.
    let on_dark = if crate::panel::paused() { !crate::theme::system_uses_light_theme() } else { dark };
    let (logo, tint) = app_logo(on_dark);
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        for (which, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let Some(icon) = logo_icon(logo, tint, GetSystemMetricsForDpi(metric, dpi).max(16)) else { continue };
            let old = SendMessageW(hwnd, WM_SETICON, WPARAM(which as usize), LPARAM(icon.0 as isize));
            if old.0 != 0 {
                let _ = DestroyIcon(HICON(old.0 as *mut _));
            }
        }
    }
}

fn logo_icon(logo: Logo, tint: Option<[u8; 3]>, n: i32) -> Option<windows::Win32::UI::WindowsAndMessaging::HICON> {
    use windows::Win32::Graphics::Gdi::{CreateBitmap, CreateDIBSection, DeleteObject, GetDC, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, ICONINFO};
    let rgba = logo.rgba(n as u32, tint);
    unsafe {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n,
                biHeight: -n,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let screen = GetDC(None);
        let color = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, None, 0);
        ReleaseDC(None, screen);
        let color = color.ok()?;
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, rgba.len());
        for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(rgba.chunks_exact(4)) {
            d.copy_from_slice(&[s[2], s[1], s[0], s[3]]); // RGBA → BGRA
        }
        let mask = CreateBitmap(n, n, 1, 1, None);
        let icon = CreateIconIndirect(&ICONINFO { fIcon: true.into(), xHotspot: 0, yHotspot: 0, hbmMask: mask, hbmColor: color });
        let _ = DeleteObject(color);
        let _ = DeleteObject(mask);
        icon.ok()
    }
}
