//! Avisos que llegan de hilos vigilantes (micrófono/cámara, Bluetooth) a la
//! isla. Cada hilo deja el suyo en la cola y despierta a la UI con un mensaje.

use std::sync::{Arc, Mutex};

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sensor {
    Microphone,
    Camera,
}

/// Una app usando el micrófono o la cámara.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Usage {
    pub sensor: Sensor,
    pub app: String,
}

#[derive(Debug, Clone)]
pub enum Notice {
    /// Lista completa de usos activos (sustituye a la anterior).
    Privacy(Vec<Usage>),
    Device { name: String, connected: bool, battery: Option<u8> },
}

#[derive(Clone)]
pub struct Notices {
    queue: Arc<Mutex<Vec<Notice>>>,
    hwnd: isize,
    msg: u32,
}

impl Notices {
    pub fn new(hwnd: HWND, msg: u32) -> Self {
        Self { queue: Arc::new(Mutex::new(Vec::new())), hwnd: hwnd.0 as isize, msg }
    }

    pub fn push(&self, notice: Notice) {
        self.queue.lock().unwrap().push(notice);
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as *mut _), self.msg, WPARAM(0), LPARAM(0));
        }
    }

    pub fn drain(&self) -> Vec<Notice> {
        std::mem::take(&mut *self.queue.lock().unwrap())
    }
}
