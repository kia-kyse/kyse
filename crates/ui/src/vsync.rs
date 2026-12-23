//! Frames at the display's pace: while something is animated, a thread waits
//! for each refresh of the compositor (`DwmFlush`) and tells the island's
//! window. That way animations run at the monitor's Hz (60, 144, 240…) instead
//! of on the Windows timer, which doesn't go below ~15.6 ms and stutters.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Message the window receives at each refresh.
pub const WM_VSYNC: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 9;

static HWND_TARGET: AtomicIsize = AtomicIsize::new(0);
/// There is a notice in the queue not attended to yet: no more are sent (if a
/// frame is slow, a refresh is skipped instead of piling them up).
static PENDING: AtomicBool = AtomicBool::new(false);
static RUNNING: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

fn gate() -> &'static (Mutex<bool>, Condvar) {
    RUNNING.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

/// Starts the thread (once) for the window `hwnd`.
pub fn start(hwnd: HWND) {
    HWND_TARGET.store(hwnd.0 as isize, Ordering::Relaxed);
    static STARTED: AtomicBool = AtomicBool::new(false);
    if STARTED.swap(true, Ordering::AcqRel) {
        return;
    }
    let _ = std::thread::Builder::new().name("vsync".into()).spawn(|| {
        let (lock, cvar) = gate();
        loop {
            {
                let mut on = lock.lock().unwrap();
                while !*on {
                    on = cvar.wait(on).unwrap();
                }
            }
            // If the compositor doesn't answer, at least ~60 Hz.
            if unsafe { DwmFlush() }.is_err() {
                std::thread::sleep(Duration::from_millis(16));
            }
            if *lock.lock().unwrap() && !PENDING.swap(true, Ordering::AcqRel) {
                let hwnd = HWND(HWND_TARGET.load(Ordering::Relaxed) as _);
                unsafe {
                    if PostMessageW(hwnd, WM_VSYNC, WPARAM(0), LPARAM(0)).is_err() {
                        PENDING.store(false, Ordering::Release);
                    }
                }
            }
        }
    });
}

/// Turn the notices on or off (when off, the thread sleeps at no cost).
pub fn set(on: bool) {
    let (lock, cvar) = gate();
    let mut running = lock.lock().unwrap();
    if *running != on {
        *running = on;
        cvar.notify_one();
    }
}

/// The window attended to the notice: the next one can arrive.
pub fn done() {
    PENDING.store(false, Ordering::Release);
}
