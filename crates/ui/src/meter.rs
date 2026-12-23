//! Level of the sound now coming out of the default device
//! (`IAudioMeterInformation`), so the island's bars move with the real music.
//! It is read on the UI thread, only while something is playing.

use std::time::{Duration, Instant};

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED};

/// How often the device is looked up again (in case it changed).
const REFRESH: Duration = Duration::from_secs(3);

#[derive(Default)]
pub struct Meter {
    enumerator: Option<IMMDeviceEnumerator>,
    meter: Option<IAudioMeterInformation>,
    since: Option<Instant>,
}

impl Meter {
    /// Current peak (0–1) of the output sound, or `None` if it can't be read.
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
                // Already initialized on this thread: it returns S_FALSE or "another mode";
                // both are fine.
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                self.enumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            }
            let device = self.enumerator.as_ref()?.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()?;
            device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok()
        }
    }
}
