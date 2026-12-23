//! Vigilar: lee cada pocos segundos el texto de una zona de la pantalla
//! (con el OCR de Windows) y avisa cuando cambia. Sirve para una barra de
//! progreso, un marcador, una cola de espera…

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;

use super::screen_pick;

const EVERY: Duration = Duration::from_secs(4);

#[derive(Default)]
struct Snapshot {
    text: String,
    seq: u64,
}

pub struct Watch {
    stop: Arc<AtomicBool>,
    shared: Arc<Mutex<Snapshot>>,
    seen: u64,
    /// Texto de la última lectura (normalizado para comparar).
    last: Option<String>,
    text: String,
    changed_at: Option<Instant>,
}

impl Watch {
    pub fn start(rect: RECT) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let shared = Arc::new(Mutex::new(Snapshot::default()));
        let (stop2, shared2) = (stop.clone(), shared.clone());
        std::thread::Builder::new()
            .name("vigilar".into())
            .spawn(move || {
                while !stop2.load(Ordering::Relaxed) {
                    match screen_pick::grab_text(rect) {
                        Ok(text) => {
                            let mut s = shared2.lock().unwrap();
                            s.text = text;
                            s.seq += 1;
                        }
                        Err(err) => tracing::debug!("vigilar: {err:#}"),
                    }
                    let until = Instant::now() + EVERY;
                    while Instant::now() < until && !stop2.load(Ordering::Relaxed) {
                        std::thread::sleep(Duration::from_millis(250));
                    }
                }
            })
            .ok();
        Self { stop, shared, seen: 0, last: None, text: String::new(), changed_at: None }
    }

    /// Mira la última lectura. Devuelve el texto nuevo si cambió.
    pub fn poll(&mut self) -> Option<String> {
        let (seq, text) = {
            let s = self.shared.lock().unwrap();
            (s.seq, s.text.clone())
        };
        if seq == self.seen {
            return None;
        }
        self.seen = seq;
        let norm = normalize(&text);
        self.text = text.clone();
        match &self.last {
            None => {
                self.last = Some(norm);
                None
            }
            Some(old) if *old != norm => {
                self.last = Some(norm);
                self.changed_at = Some(Instant::now());
                Some(text)
            }
            _ => None,
        }
    }

    pub fn view(&self) -> kyse_ui::WatchView {
        kyse_ui::WatchView {
            active: true,
            text: self.text.clone(),
            changed: self.changed_at.map(|t| match t.elapsed().as_secs() / 60 {
                0 => t!("Cambió hace un momento").to_string(),
                1 => t!("Cambió hace 1 min").to_string(),
                m => tf!("Cambió hace {m} min"),
            }),
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Sin espacios de más: el OCR baila un poco entre lecturas.
fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whitespace_is_not_a_change() {
        assert_eq!(normalize(" 42 %\n listo "), normalize("42 % listo"));
        assert_ne!(normalize("42 %"), normalize("43 %"));
    }
}
