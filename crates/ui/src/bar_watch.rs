//! What the menu bar needs to know and Windows is slow to say: the network and
//! how light the wallpaper is behind the bar. It is read on a separate thread,
//! which sleeps until something changes (and has a look every so often, for
//! what Windows doesn't announce).

use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use kyse_core::menu_bar::{behind, lightness, lightness_of, Fit};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Networking::Connectivity::{NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler};
use windows::Win32::Foundation::{GENERIC_READ, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
    WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::UI::Shell::{
    DesktopWallpaper, IDesktopWallpaper, DESKTOP_WALLPAPER_POSITION, DWPOS_CENTER, DWPOS_FIT, DWPOS_STRETCH, DWPOS_TILE,
};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// There is something new in [`seen`].
pub const WM_SEEN: u32 = windows::Win32::UI::WindowsAndMessaging::WM_APP + 14;
/// For the strength of the signal and slideshows.
const EVERY: Duration = Duration::from_secs(30);
/// The wallpaper is looked at this small: enough to tell light from dark.
const SAMPLE: (u32, u32) = (48, 270);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Link {
    /// How many bars, up to four.
    Wifi(u8),
    Mobile,
    Cable,
    None,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Network {
    pub link: Link,
    /// The name of the network, if it is known.
    pub name: String,
    /// It reaches the internet.
    pub online: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Seen {
    pub network: Option<Network>,
    /// From 0 (black) to 1 (white).
    pub wallpaper: Option<f32>,
}

static SEEN: Mutex<Option<Seen>> = Mutex::new(None);

pub fn seen() -> Seen {
    SEEN.lock().unwrap().clone().unwrap_or_default()
}

enum Ask {
    /// The bar is here: the display it is on and its height, in px.
    Bar(RECT, i32),
    /// Something changed: look again.
    Again,
    Quit,
}

/// While it exists, the thread watches.
pub struct Watch {
    tx: Sender<Ask>,
}

impl Watch {
    pub fn new(hwnd: HWND, monitor: RECT, height: i32) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let (hwnd, again) = (hwnd.0 as isize, tx.clone());
        std::thread::Builder::new().name("menu bar".into()).spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            let token = NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(move |_| {
                let _ = again.send(Ask::Again);
                Ok(())
            }));
            let mut place = (monitor, height);
            let mut known = Wallpaper::default();
            loop {
                let now = Seen { network: Some(network()), wallpaper: known.look(place.0, place.1) };
                let news = {
                    let mut seen = SEEN.lock().unwrap();
                    let news = seen.as_ref() != Some(&now);
                    *seen = Some(now);
                    news
                };
                if news {
                    unsafe {
                        let _ = PostMessageW(HWND(hwnd as _), WM_SEEN, WPARAM(0), LPARAM(0));
                    }
                }
                match rx.recv_timeout(EVERY) {
                    Ok(Ask::Bar(monitor, height)) => place = (monitor, height),
                    Ok(Ask::Again) => {
                        // Windows gives several notices in a row: one look is enough.
                        std::thread::sleep(Duration::from_millis(250));
                        let mut quit = false;
                        for ask in rx.try_iter() {
                            match ask {
                                Ask::Bar(monitor, height) => place = (monitor, height),
                                Ask::Again => {}
                                Ask::Quit => quit = true,
                            }
                        }
                        if quit {
                            break;
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Ok(Ask::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                }
            }
            if let Ok(token) = token {
                let _ = NetworkInformation::RemoveNetworkStatusChanged(token);
            }
            unsafe { CoUninitialize() };
        })?;
        Ok(Self { tx })
    }

    pub fn moved(&self, monitor: RECT, height: i32) {
        let _ = self.tx.send(Ask::Bar(monitor, height));
    }

    /// Windows' settings changed: the wallpaper may have too.
    pub fn look_again(&self) {
        let _ = self.tx.send(Ask::Again);
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.tx.send(Ask::Quit);
    }
}

fn network() -> Network {
    let read = || -> windows::core::Result<Network> {
        let profile = NetworkInformation::GetInternetConnectionProfile()?;
        let link = if profile.IsWlanConnectionProfile().unwrap_or(false) {
            // From 1 to 5; with no answer, as if it were full.
            let bars = profile.GetSignalBars().and_then(|b| b.Value()).unwrap_or(5);
            Link::Wifi(bars.saturating_sub(1).clamp(1, 4))
        } else if profile.IsWwanConnectionProfile().unwrap_or(false) {
            Link::Mobile
        } else {
            Link::Cable
        };
        let online = profile.GetNetworkConnectivityLevel().is_ok_and(|l| l == NetworkConnectivityLevel::InternetAccess);
        Ok(Network { link, name: profile.ProfileName().map(|n| n.to_string()).unwrap_or_default(), online })
    };
    // Without a connection there is no profile.
    read().unwrap_or(Network { link: Link::None, name: String::new(), online: false })
}

/// What decides how the wallpaper looks. If it is the same as last time, it isn't
/// read again.
#[derive(Debug, Clone, PartialEq)]
struct Key {
    image: Option<(PathBuf, Option<SystemTime>)>,
    fit: Fit,
    color: u32,
    place: ([i32; 4], i32),
}

#[derive(Default)]
struct Wallpaper {
    last: Option<(Key, Option<f32>)>,
}

impl Wallpaper {
    fn look(&mut self, monitor: RECT, height: i32) -> Option<f32> {
        let key = unsafe { ask_windows(monitor, height) }
            .map_err(|err| tracing::debug!("menu bar: which wallpaper there is isn't known: {err}"))
            .ok()?;
        if let Some((known, light)) = &self.last {
            if *known == key {
                return *light;
            }
        }
        let screen = ((monitor.right - monitor.left).max(1) as u32, (monitor.bottom - monitor.top).max(1) as u32);
        let light = match &key.image {
            // Without an image, only the background color.
            None => Some(lightness(key.color)),
            Some((path, _)) => match unsafe { sample(path) } {
                Ok((size, pixels)) => match behind(size, screen, height.max(1) as u32, key.fit) {
                    Some(part) => lightness_of(&pixels, SAMPLE.0 as usize, part),
                    None => Some(lightness(key.color)),
                },
                Err(err) => {
                    tracing::debug!("menu bar: couldn't read the wallpaper: {err}");
                    None
                }
            },
        };
        self.last = Some((key, light));
        light
    }
}

unsafe fn ask_windows(monitor: RECT, height: i32) -> windows::core::Result<Key> {
    let desktop: IDesktopWallpaper = CoCreateInstance(&DesktopWallpaper, None, CLSCTX_ALL)?;
    // The display whose corner is the bar's.
    let mut id = HSTRING::new();
    for i in 0..desktop.GetMonitorDevicePathCount()? {
        let Ok(path) = desktop.GetMonitorDevicePathAt(i).map(|p| take(p)) else { continue };
        let path = HSTRING::from(path);
        // One that isn't connected any more has no place.
        if desktop.GetMonitorRECT(&path).is_ok_and(|r| (r.left, r.top) == (monitor.left, monitor.top)) {
            id = path;
            break;
        }
    }
    let image = desktop.GetWallpaper(if id.is_empty() { PCWSTR::null() } else { PCWSTR(id.as_ptr()) }).map(|p| take(p)).unwrap_or_default();
    let image = (!image.is_empty()).then(|| {
        let path = PathBuf::from(image);
        let changed = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
        (path, changed)
    });
    // 0xBBGGRR.
    let c = desktop.GetBackgroundColor()?.0;
    Ok(Key {
        image,
        fit: fit(desktop.GetPosition()?),
        color: (c & 0xFF) << 16 | c & 0xFF00 | (c >> 16) & 0xFF,
        place: ([monitor.left, monitor.top, monitor.right, monitor.bottom], height),
    })
}

unsafe fn take(text: PWSTR) -> String {
    let out = text.to_string().unwrap_or_default();
    CoTaskMemFree(Some(text.0 as *const _));
    out
}

fn fit(position: DESKTOP_WALLPAPER_POSITION) -> Fit {
    match position {
        DWPOS_CENTER => Fit::Center,
        DWPOS_TILE => Fit::Tile,
        DWPOS_STRETCH => Fit::Stretch,
        DWPOS_FIT => Fit::Contain,
        // Across several displays it is close enough.
        _ => Fit::Fill,
    }
}

/// The size of the image and a small copy of it (BGRA, as big as [`SAMPLE`]).
unsafe fn sample(path: &std::path::Path) -> windows::core::Result<((u32, u32), Vec<u8>)> {
    let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL)?;
    let decoder = wic.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
    let frame = decoder.GetFrame(0)?;
    let (mut w, mut h) = (0, 0);
    frame.GetSize(&mut w, &mut h)?;
    let small = wic.CreateBitmapScaler()?;
    small.Initialize(&frame, SAMPLE.0, SAMPLE.1, WICBitmapInterpolationModeFant)?;
    let bgra = wic.CreateFormatConverter()?;
    bgra.Initialize(&small, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let mut pixels = vec![0u8; (SAMPLE.0 * SAMPLE.1 * 4) as usize];
    bgra.CopyPixels(std::ptr::null(), SAMPLE.0 * 4, &mut pixels)?;
    Ok(((w, h), pixels))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 24-bit BMP, white on top and black below.
    fn two_halves(w: u32, h: u32) -> Vec<u8> {
        let row = (w * 3).next_multiple_of(4);
        let mut out = b"BM".to_vec();
        out.extend((54 + row * h).to_le_bytes());
        out.extend([0; 4]);
        out.extend(54u32.to_le_bytes());
        for n in [40, w, h, 1 | 24 << 16, 0, row * h, 0, 0, 0, 0] {
            out.extend(n.to_le_bytes());
        }
        // From the bottom up.
        for y in 0..h {
            out.extend(std::iter::repeat_n(if y >= h / 2 { 255u8 } else { 0 }, row as usize));
        }
        out
    }

    #[test]
    fn the_wallpaper_is_read_where_the_bar_goes() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let path = std::env::temp_dir().join(format!("kyse-wallpaper-{}.bmp", std::process::id()));
        std::fs::write(&path, two_halves(640, 360)).unwrap();
        let read = unsafe { sample(&path) };
        let _ = std::fs::remove_file(&path);
        let (size, pixels) = read.unwrap();
        assert_eq!(size, (640, 360));
        let light = |fit, screen| lightness_of(&pixels, SAMPLE.0 as usize, behind(size, screen, 34, fit).unwrap()).unwrap();
        assert!(light(Fit::Fill, (1920, 1080)) > 0.95);
        assert!(light(Fit::Stretch, (1280, 1024)) > 0.95);
    }

    #[test]
    fn the_network_always_has_an_answer() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let network = network();
        assert!(network.link != Link::None || !network.online);
    }
}
