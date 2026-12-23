//! Recortar y fijar: una ventana flotante que muestra en vivo una parte de
//! otra ventana (con una miniatura de DWM, sin capturas). Doble clic sobre el
//! recorte trae la ventana original; se cierra con su ✕ o al cerrar la original.

use std::cell::RefCell;

use anyhow::{bail, Context, Result};
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmRegisterThumbnail, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties, DWM_THUMBNAIL_PROPERTIES,
    DWM_TNP_RECTDESTINATION, DWM_TNP_RECTSOURCE, DWM_TNP_VISIBLE,
};
use windows::Win32::Graphics::Gdi::{GetStockObject, BLACK_BRUSH, HBRUSH};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::WindowsAndMessaging::{
    AdjustWindowRectEx, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClassNameW, GetClientRect,
    GetForegroundWindow, GetShellWindow, GetWindowRect, GetWindowTextW, GetWindowThreadProcessId, IsIconic,
    IsWindow, KillTimer, LoadCursorW, RegisterClassW, SetForegroundWindow, SetTimer, ShowWindow, CS_DBLCLKS,
    IDC_ARROW, SW_RESTORE, SW_SHOWNORMAL, WM_DESTROY, WM_LBUTTONDBLCLK, WM_SIZE, WM_TIMER, WNDCLASSW, WS_CAPTION,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_SYSMENU, WS_THICKFRAME,
};

/// DWM_TNP_OPACITY: con opacidad 255, la miniatura se ve tal cual.
const DWM_TNP_OPACITY: u32 = 4;

struct Crop {
    hwnd: isize,
    target: isize,
    thumb: isize,
    /// Zona de la ventana original, relativa a su esquina.
    source: RECT,
}

thread_local! {
    static CROPS: RefCell<Vec<Crop>> = const { RefCell::new(Vec::new()) };
}

/// La ventana activa, si se puede recortar (no el escritorio, la barra de tareas ni Kyse).
pub fn target() -> Option<isize> {
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() || hwnd == GetShellWindow() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == GetCurrentProcessId() {
            return None;
        }
        let mut class = [0u16; 64];
        let n = GetClassNameW(hwnd, &mut class) as usize;
        let class = String::from_utf16_lossy(&class[..n]);
        if matches!(class.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") {
            return None;
        }
        Some(hwnd.0 as isize)
    }
}

fn title(hwnd: HWND) -> String {
    let mut buf = [0u16; 256];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) } as usize;
    let text = String::from_utf16_lossy(&buf[..n]);
    let text: String = text.chars().take(60).collect();
    if text.is_empty() {
        t!("Recorte").into()
    } else {
        tf!("Recorte de {text}")
    }
}

/// Abre un recorte de `rect` (coordenadas de pantalla) de la ventana `target`.
pub fn open(target: isize, rect: RECT) -> Result<()> {
    let source_hwnd = HWND(target as _);
    unsafe {
        if !IsWindow(source_hwnd).as_bool() {
            bail!(t!("La ventana ya no está abierta"));
        }
        let mut wr = RECT::default();
        GetWindowRect(source_hwnd, &mut wr).context("GetWindowRect")?;
        // Solo cuenta lo que cae sobre la ventana.
        let r = RECT {
            left: rect.left.max(wr.left),
            top: rect.top.max(wr.top),
            right: rect.right.min(wr.right),
            bottom: rect.bottom.min(wr.bottom),
        };
        if r.right - r.left < 8 || r.bottom - r.top < 8 {
            bail!(t!("La zona no está sobre la ventana activa"));
        }
        let source = RECT { left: r.left - wr.left, top: r.top - wr.top, right: r.right - wr.left, bottom: r.bottom - wr.top };

        let instance = GetModuleHandleW(None)?;
        let class = w!("Kyse.CropLock");
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(wndproc),
            hInstance: instance.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let (style, ex) = (WS_CAPTION | WS_SYSMENU | WS_THICKFRAME, WS_EX_TOPMOST | WS_EX_TOOLWINDOW);
        // El recorte aparece justo encima de la zona elegida.
        let mut outer = r;
        AdjustWindowRectEx(&mut outer, style, false, ex)?;
        let hwnd = CreateWindowExW(
            ex,
            class,
            &HSTRING::from(title(source_hwnd)),
            style,
            outer.left,
            outer.top,
            outer.right - outer.left,
            outer.bottom - outer.top,
            None,
            None,
            instance,
            None,
        )?;
        let thumb = match DwmRegisterThumbnail(hwnd, source_hwnd) {
            Ok(thumb) => thumb,
            Err(err) => {
                let _ = DestroyWindow(hwnd);
                return Err(err).context("DwmRegisterThumbnail");
            }
        };
        CROPS.with(|c| c.borrow_mut().push(Crop { hwnd: hwnd.0 as isize, target, thumb, source }));
        update(hwnd);
        // Cada segundo: si la original se cerró, el recorte también.
        SetTimer(hwnd, 1, 1000, None);
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
    }
    Ok(())
}

/// Coloca la miniatura en la ventana, sin deformarla (bandas negras si sobra sitio).
fn update(hwnd: HWND) {
    let Some((thumb, source)) =
        CROPS.with(|c| c.borrow().iter().find(|c| c.hwnd == hwnd.0 as isize).map(|c| (c.thumb, c.source)))
    else {
        return;
    };
    let mut client = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut client);
    }
    let (sw, sh) = ((source.right - source.left) as f32, (source.bottom - source.top) as f32);
    let (cw, ch) = (client.right as f32, client.bottom as f32);
    let scale = (cw / sw).min(ch / sh);
    let (dw, dh) = (sw * scale, sh * scale);
    let (dx, dy) = ((cw - dw) / 2.0, (ch - dh) / 2.0);
    let props = DWM_THUMBNAIL_PROPERTIES {
        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY,
        rcDestination: RECT { left: dx as i32, top: dy as i32, right: (dx + dw) as i32, bottom: (dy + dh) as i32 },
        rcSource: source,
        opacity: 255,
        fVisible: true.into(),
        fSourceClientAreaOnly: false.into(),
    };
    unsafe {
        if let Err(err) = DwmUpdateThumbnailProperties(thumb, &props) {
            tracing::warn!("recorte: {err}");
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            update(hwnd);
            LRESULT(0)
        }
        WM_TIMER => {
            let target = CROPS.with(|c| c.borrow().iter().find(|c| c.hwnd == hwnd.0 as isize).map(|c| c.target));
            if target.is_some_and(|t| !IsWindow(HWND(t as _)).as_bool()) {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            let target = CROPS.with(|c| c.borrow().iter().find(|c| c.hwnd == hwnd.0 as isize).map(|c| c.target));
            if let Some(t) = target {
                let t = HWND(t as _);
                if IsIconic(t).as_bool() {
                    let _ = ShowWindow(t, SW_RESTORE);
                }
                let _ = SetForegroundWindow(t);
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, 1);
            CROPS.with(|c| {
                let mut c = c.borrow_mut();
                if let Some(i) = c.iter().position(|c| c.hwnd == hwnd.0 as isize) {
                    let crop = c.remove(i);
                    let _ = DwmUnregisterThumbnail(crop.thumb);
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
