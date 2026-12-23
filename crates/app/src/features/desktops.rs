//! Virtual desktops: go to the requested number and take the window along.
//!
//! Windows doesn't offer this to other programs: Explorer does it over COM,
//! with undocumented interfaces that change their identifier when they change
//! inside. If it doesn't recognize the ones here, all that is left is going one
//! by one with the Windows keys, and moving windows is reported as not
//! possible.

use anyhow::{bail, Context, Result};
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, GUID, HRESULT};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, IServiceProvider, CLSCTX_LOCAL_SERVER};
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LEFT, VK_LWIN, VK_RIGHT};
use windows::Win32::UI::Shell::Common::IObjectArray;
use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetForegroundWindow, SetForegroundWindow, GA_ROOTOWNER};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Left,
    Right,
    /// The first one is 0.
    Number(usize),
}

const IMMERSIVE_SHELL: GUID = GUID::from_u128(0xc2f03a33_21f5_47fa_b4bb_156362a2f239);
const MANAGER: GUID = GUID::from_u128(0xc5e0cdca_7b6e_41b2_9fc4_d93975cc467b);

#[windows_core::interface("53F5CA0B-158F-4124-900C-057158060B27")]
unsafe trait IManager: IUnknown {
    unsafe fn count(&self, count: *mut i32) -> HRESULT;
    unsafe fn move_view(&self, view: *mut core::ffi::c_void, desktop: *mut core::ffi::c_void) -> HRESULT;
    unsafe fn can_move(&self, view: *mut core::ffi::c_void, can: *mut i32) -> HRESULT;
    unsafe fn current(&self, desktop: *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe fn all(&self, desktops: *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe fn adjacent(&self, from: *mut core::ffi::c_void, direction: i32, desktop: *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe fn switch(&self, desktop: *mut core::ffi::c_void) -> HRESULT;
}

#[windows_core::interface("3F07F4BE-B107-441A-AF0F-39D82529072C")]
unsafe trait IDesktop: IUnknown {
    unsafe fn is_view_visible(&self, view: *mut core::ffi::c_void, visible: *mut i32) -> HRESULT;
    unsafe fn id(&self, id: *mut GUID) -> HRESULT;
}

#[windows_core::interface("1841C6D7-4F9D-42C0-AF41-8747538F10E5")]
unsafe trait IViews: IUnknown {
    unsafe fn views(&self, all: *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe fn by_z_order(&self, all: *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe fn by_app(&self, id: *const u16, all: *mut *mut core::ffi::c_void) -> HRESULT;
    unsafe fn of_window(&self, hwnd: HWND, view: *mut *mut core::ffi::c_void) -> HRESULT;
}

struct Shell {
    manager: IManager,
    views: IViews,
    desktops: Vec<IDesktop>,
    current: usize,
}

impl Shell {
    /// COM has to be initialized on this thread.
    unsafe fn open() -> Result<Self> {
        let shell: IServiceProvider = CoCreateInstance(&IMMERSIVE_SHELL, None, CLSCTX_LOCAL_SERVER)?;
        let manager: IManager = shell.QueryService(&MANAGER)?;
        let views: IViews = shell.QueryService(&IViews::IID)?;
        let mut raw = std::ptr::null_mut();
        manager.all(&mut raw).ok()?;
        let list = own::<IObjectArray>(raw)?;
        let desktops = (0..list.GetCount()?).map(|i| list.GetAt::<IDesktop>(i)).collect::<windows::core::Result<Vec<_>>>()?;
        let mut raw = std::ptr::null_mut();
        manager.current(&mut raw).ok()?;
        let now = guid(&own::<IDesktop>(raw)?);
        let current = desktops.iter().position(|d| guid(d) == now).context("unknown current desktop")?;
        Ok(Self { manager, views, desktops, current })
    }

    unsafe fn go(&self, to: usize) -> Result<()> {
        self.manager.switch(self.desktops[to].as_raw()).ok()?;
        Ok(())
    }

    unsafe fn carry(&self, window: HWND, to: usize) -> Result<()> {
        let mut raw = std::ptr::null_mut();
        self.views.of_window(window, &mut raw).ok()?;
        let view = own::<IUnknown>(raw)?;
        let mut can = 0;
        self.manager.can_move(view.as_raw(), &mut can).ok()?;
        if can == 0 {
            bail!(t!("That window is on all desktops"));
        }
        self.manager.move_view(view.as_raw(), self.desktops[to].as_raw()).ok()?;
        Ok(())
    }
}

unsafe fn own<T: Interface>(raw: *mut core::ffi::c_void) -> Result<T> {
    if raw.is_null() {
        bail!("Explorer returned nothing");
    }
    Ok(T::from_raw(raw))
}

unsafe fn guid(desktop: &IDesktop) -> GUID {
    let mut id = GUID::zeroed();
    let _ = desktop.id(&mut id);
    id
}

/// Which position to go to, or what to say if it doesn't exist.
fn resolve(target: Target, current: usize, count: usize) -> Result<usize> {
    match target {
        Target::Left if current > 0 => Ok(current - 1),
        Target::Left => bail!(t!("There is no other desktop to the left")),
        Target::Right if current + 1 < count => Ok(current + 1),
        Target::Right => bail!(t!("There is no other desktop to the right. Win+Ctrl+D creates one")),
        Target::Number(n) if n < count => Ok(n),
        Target::Number(_) if count == 1 => bail!(t!("There is only one desktop. Win+Ctrl+D creates another")),
        Target::Number(_) => bail!(tf!("There are only {count} desktops. Win+Ctrl+D creates another")),
    }
}

/// Goes to a desktop. The error is meant to be shown.
pub fn go(target: Target) -> Result<()> {
    unsafe {
        match Shell::open() {
            Ok(shell) => {
                let to = resolve(target, shell.current, shell.desktops.len())?;
                if to != shell.current {
                    shell.go(to)?;
                }
            }
            Err(err) => {
                tracing::info!("virtual desktops without Explorer: {err:#}");
                let (current, count) = from_registry().context(t!("This version of Windows does not allow switching desktops"))?;
                walk(current, resolve(target, current, count)?);
            }
        }
    }
    Ok(())
}

/// Takes the window in front to another desktop and goes with it.
pub fn carry(target: Target) -> Result<()> {
    unsafe {
        let window = GetAncestor(GetForegroundWindow(), GA_ROOTOWNER);
        if window.is_invalid() || super::quit_app::is_shell(window) {
            bail!(t!("There is no window in front"));
        }
        let shell = Shell::open().map_err(|err| {
            tracing::info!("move to another desktop: {err:#}");
            anyhow::anyhow!(t!("This version of Windows does not allow moving windows between desktops"))
        })?;
        let to = resolve(target, shell.current, shell.desktops.len())?;
        if to != shell.current {
            shell.carry(window, to)?;
            shell.go(to)?;
            let _ = SetForegroundWindow(window);
        }
    }
    Ok(())
}

/// One by one, with Win+Ctrl+arrow.
fn walk(from: usize, to: usize) {
    super::paste_plain::wait_for_modifiers_released(std::time::Duration::from_millis(800));
    let arrow = if to > from { VK_RIGHT } else { VK_LEFT };
    for _ in 0..from.abs_diff(to) {
        super::paste_plain::press(&[VK_LWIN, VK_CONTROL, arrow]);
        std::thread::sleep(std::time::Duration::from_millis(60));
    }
}

/// Where we are and how many there are, according to the registry.
fn from_registry() -> Option<(usize, usize)> {
    use windows::core::w;
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY};
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops");
    let read = |name| unsafe {
        let mut data = vec![0u8; 16 * 64];
        let mut size = data.len() as u32;
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_BINARY, None, Some(data.as_mut_ptr().cast()), Some(&mut size)).ok().ok()?;
        data.truncate(size as usize);
        Some(data)
    };
    let all = read(w!("VirtualDesktopIDs"))?;
    let current = read(w!("CurrentVirtualDesktop"))?;
    Some((all.chunks_exact(16).position(|id| id == current)?, all.len() / 16))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targets_stay_inside() {
        assert_eq!(resolve(Target::Left, 1, 3).unwrap(), 0);
        assert_eq!(resolve(Target::Right, 1, 3).unwrap(), 2);
        assert_eq!(resolve(Target::Number(2), 0, 3).unwrap(), 2);
        for (target, current, count) in [(Target::Left, 0, 3), (Target::Right, 2, 3), (Target::Number(3), 0, 3), (Target::Number(1), 0, 1)] {
            assert!(resolve(target, current, count).is_err());
        }
    }

    /// It only asks: it doesn't change desktop or move anything.
    #[test]
    #[ignore]
    fn asks_this_windows() {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_APARTMENTTHREADED);
            println!("registry: {:?}", from_registry());
            let shell = Shell::open().unwrap();
            let mut count = 0;
            shell.manager.count(&mut count).ok().unwrap();
            println!("COM: current {} of {} ({count})", shell.current, shell.desktops.len());
            assert_eq!(count as usize, shell.desktops.len());
            // With a single desktop since always, Windows doesn't write it in the registry.
            if let Some(noted) = from_registry() {
                assert_eq!(noted, (shell.current, shell.desktops.len()));
            }
            // The neighbor is right before `switch` in the table: if it is right, the order
            // is ours.
            for (i, desktop) in shell.desktops.iter().enumerate() {
                let mut raw = std::ptr::null_mut();
                let ok = shell.manager.adjacent(desktop.as_raw(), 4, &mut raw).is_ok() && !raw.is_null();
                println!("neighbor of {i}: {ok}");
                if ok {
                    assert_eq!(guid(&own::<IDesktop>(raw).unwrap()), guid(&shell.desktops[i + 1]));
                }
            }
            let window = GetForegroundWindow();
            let mut raw = std::ptr::null_mut();
            let hr = shell.views.of_window(window, &mut raw);
            println!("view of the window: {hr:?}");
            if let Ok(view) = own::<IUnknown>(raw) {
                let mut can = 0;
                println!("can be moved: {:?} {can}", shell.manager.can_move(view.as_raw(), &mut can));
            }
        }
    }
}
