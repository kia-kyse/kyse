//! Nivel del sonido que sale ahora por el dispositivo predeterminado
//! (`IAudioMeterInformation`), para que las barritas de la isla se muevan con
//! la música de verdad. Se lee en el hilo de la UI, solo mientras suena algo.

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};

/// Cada cuánto se vuelve a buscar el dispositivo (por si cambió).
const REFRESH: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Meter {
    enumerator: Option<IMMDeviceEnumerator>,
    meter: Option<IAudioMeterInformation>,
    since: Option<Instant>,
}

impl Meter {
    /// Pico actual (0–1) del sonido de salida, o `None` si no se puede leer.
    pub fn peak(&mut self) -> Option<f32> {
        if self.since.is_none_or(|t| t.elapsed() >= REFRESH) {
            self.since = Some(Instant::now());
            self.meter = self.attach();
        }
        let peak = unsafe { self.meter.as_ref()?.GetPeakValue() };
        match peak {
            Ok(value) => Some(value.clamp(0.0, 1.0)),
            Err(_) => {
                self.meter = None;
                None
            }
        }
    }

    fn attach(&mut self) -> Option<IAudioMeterInformation> {
        unsafe {
            if self.enumerator.is_none() {
                // Ya inicializado en este hilo: devuelve S_FALSE o "otro modo"; vale igual.
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                self.enumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            }
            let device = self.enumerator.as_ref()?.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok()
        }
    }
}
