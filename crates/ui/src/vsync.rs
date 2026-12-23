//! Fotogramas al ritmo de la pantalla: mientras algo se anima, un hilo espera
//! a cada refresco del compositor (`DwmFlush`) y avisa a la ventana de la
//! isla. Así las animaciones van a los Hz del monitor (60, 144, 240…) en vez
//! de al temporizador de Windows, que no baja de ~15,6 ms y da tirones.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Mensaje que recibe la ventana en cada refresco.
pub const WM_VSYNC: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 9;

static HWND_TARGET: AtomicIsize = AtomicIsize::new(0);
/// Hay un aviso en la cola sin atender: no se mandan más (si un fotograma
/// tarda, se salta un refresco en vez de acumularlos).
static PENDING: AtomicBool = AtomicBool::new(false);
static RUNNING: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

fn gate() -> &'static (Mutex<bool>, Condvar) {
    RUNNING.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

/// Arranca el hilo (una vez) para la ventana `hwnd`.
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
            // Si el compositor no responde, al menos ~60 Hz.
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

/// Encender o apagar los avisos (apagado, el hilo duerme sin gastar).
pub fn set(on: bool) {
    let (lock, cvar) = gate();
    let mut running = lock.lock().unwrap();
    if *running != on {
        *running = on;
        cvar.notify_one();
    }
}

/// La ventana atendió el aviso: puede llegar el siguiente.
pub fn done() {
    PENDING.store(false, Ordering::Release);
}
