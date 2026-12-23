//! Lectura de "lo que está sonando" con la API de Windows que alimenta los
//! controles multimedia del sistema (GlobalSystemMediaTransportControls).
//! Funciona con Spotify, navegadores, el reproductor de Windows, etc.
//!
//! Corre en su propio hilo MTA: las llamadas WinRT bloqueantes (`.get()`)
//! nunca deben hacerse desde el hilo de la UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Graphics::Imaging::{
    BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapTransform,
    ColorManagementMode, ExifOrientationMode,
};
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Manager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
};
use windows::Storage::Streams::IRandomAccessStreamReference;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::WinRT::{RoInitialize, RO_INIT_MULTITHREADED};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// Carátula decodificada: BGRA premultiplicado, lado corto = [`ART_SIZE`].
#[derive(Debug)]
pub struct Art {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

impl PartialEq for Art {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl Eq for Art {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MediaInfo {
    pub title: String,
    pub artist: String,
    pub app: String,
    pub playing: bool,
    pub art: Option<Arc<Art>>,
    pub album: String,
    /// Duración de la pista (0 si no se sabe).
    pub duration_ms: u64,
}

/// Por dónde va la pista: posición en `at` (y si avanza).
#[derive(Debug, Clone, Copy)]
pub struct Timeline {
    pub position_ms: u64,
    pub at: Instant,
    pub playing: bool,
}

impl Timeline {
    pub fn now_ms(&self) -> u64 {
        if self.playing {
            self.position_ms + self.at.elapsed().as_millis() as u64
        } else {
            self.position_ms
        }
    }
}

/// La posición de la pista que se muestra (se actualiza en cada sondeo).
pub static TIMELINE: Mutex<Option<Timeline>> = Mutex::new(None);

/// Hora UTC de Windows en unidades de 100 ns (como `DateTime`).
fn utc_now_ticks() -> i64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    (u64::from(ft.dwHighDateTime) << 32 | u64::from(ft.dwLowDateTime)) as i64
}

fn read_timeline(session: &Session, playing: bool) -> Option<(Timeline, u64)> {
    let t = session.GetTimelineProperties().ok()?;
    let position = t.Position().ok()?.Duration;
    let end = t.EndTime().map(|e| e.Duration).unwrap_or(0);
    let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
    // La app dice dónde estaba en `updated`; si está sonando, ha avanzado desde entonces.
    let drift = if playing && updated > 0 { (utc_now_ticks() - updated).clamp(0, 6 * 3600 * 10_000_000) } else { 0 };
    let mut ms = ((position + drift).max(0) / 10_000) as u64;
    let end_ms = (end.max(0) / 10_000) as u64;
    if end_ms > 0 {
        ms = ms.min(end_ms);
    }
    Some((Timeline { position_ms: ms, at: Instant::now(), playing }, end_ms))
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum MediaCmd {
    PlayPause,
    Next,
    Previous,
    /// Ir a este punto de la pista (milisegundos).
    Seek(u64),
}

pub type SharedMedia = Arc<Mutex<Option<MediaInfo>>>;

/// De dónde viene una sesión multimedia.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Spotify,
    YouTubeMusic,
    YouTube,
    Web,
    App,
}

impl Source {
    fn bit(self) -> u8 {
        match self {
            Source::Spotify => 1,
            Source::YouTubeMusic => 2,
            Source::YouTube => 4,
            Source::Web => 8,
            Source::App => 16,
        }
    }
}

/// Fuentes permitidas, como máscara de bits (la pone la UI al cambiar la config).
pub type SourceFilter = Arc<AtomicU8>;

pub fn filter_bits(s: &kyse_core::MediaSources) -> u8 {
    [(s.spotify, Source::Spotify), (s.youtube_music, Source::YouTubeMusic), (s.youtube, Source::YouTube), (s.web, Source::Web), (s.apps, Source::App)]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, src)| src.bit())
        .sum()
}

const BROWSERS: [&str; 8] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "zen"];
/// Id de las apps instaladas (PWA) de YouTube Music y YouTube en Chrome/Edge.
const YT_MUSIC_PWA: &str = "cinhimbnkkaeohfgghhklpknlkffjgod";
const YOUTUBE_PWA: &str = "agimnkijcaahngcdmfeangaknmldooml";

/// Clasifica una sesión. Una pestaña del navegador no dice su web, así que se
/// adivina: con álbum, música (YouTube Music); con carátula apaisada (16:9),
/// un vídeo de YouTube; si no, otra web.
pub fn classify(aumid: &str, album: &str, art_aspect: Option<f32>) -> Source {
    let id = aumid.to_ascii_lowercase();
    if id.contains("spotify") {
        return Source::Spotify;
    }
    if id.contains(YT_MUSIC_PWA) {
        return Source::YouTubeMusic;
    }
    if id.contains(YOUTUBE_PWA) {
        return Source::YouTube;
    }
    if !BROWSERS.iter().any(|b| id.contains(b)) {
        return Source::App;
    }
    if !album.trim().is_empty() {
        Source::YouTubeMusic
    } else if art_aspect.is_some_and(|a| a > 1.5) {
        Source::YouTube
    } else {
        Source::Web
    }
}

const POLL: Duration = Duration::from_millis(700);
const ART_SIZE: f32 = 128.0;
/// Algunas apps publican la carátula un poco después del título.
const ART_RETRIES: u32 = 4;

/// Bucle del hilo multimedia. Avisa a la ventana `hwnd` con `notify_msg`
/// cada vez que cambia la información.
pub fn run(shared: SharedMedia, commands: Receiver<MediaCmd>, hwnd: isize, notify_msg: u32, filter: SourceFilter) {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let mut manager: Option<Manager> = None;
    let mut last_attempt = Instant::now() - Duration::from_secs(60);
    let mut last: Option<MediaInfo> = None;
    let mut track = TrackArt::default();
    // Clasificación por pista (mirar la carátula cuesta: una vez basta).
    let mut sources: HashMap<(String, String), Source> = HashMap::new();

    loop {
        let cmd = match commands.recv_timeout(POLL) {
            Ok(cmd) => Some(cmd),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break, // la UI se cerró
        };

        if manager.is_none() && last_attempt.elapsed() > Duration::from_secs(5) {
            last_attempt = Instant::now();
            manager = Manager::RequestAsync().and_then(|op| op.get()).ok();
            if manager.is_none() {
                tracing::warn!("no pude obtener el gestor de sesiones multimedia");
            }
        }
        let Some(mgr) = &manager else { continue };

        let allowed = filter.load(Ordering::Relaxed);
        let chosen = choose(mgr, allowed, &mut sources);
        if sources.len() > 200 {
            sources.clear();
        }
        if let (Some(cmd), Some((session, _))) = (cmd, &chosen) {
            if let Err(err) = execute(session, cmd) {
                tracing::debug!("comando multimedia {cmd:?} falló: {err}");
            }
        }

        let info = chosen.map(|(session, (mut info, thumbnail))| {
            info.art = track.art_for(&info, thumbnail.as_ref());
            let timeline = read_timeline(&session, info.playing);
            if let Some((_, end)) = timeline {
                info.duration_ms = end;
            }
            *TIMELINE.lock().unwrap() = timeline.map(|(t, _)| t);
            info
        });
        if info.is_none() {
            *TIMELINE.lock().unwrap() = None;
        }
        if info != last {
            *shared.lock().unwrap() = info.clone();
            last = info;
            unsafe {
                let _ = PostMessageW(HWND(hwnd as _), notify_msg, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Recuerda la carátula de la pista actual para no decodificarla en cada sondeo.
#[derive(Default)]
struct TrackArt {
    key: (String, String, String),
    art: Option<Arc<Art>>,
    attempts: u32,
}

impl TrackArt {
    fn art_for(&mut self, info: &MediaInfo, thumbnail: Option<&IRandomAccessStreamReference>) -> Option<Arc<Art>> {
        let key = (info.title.clone(), info.artist.clone(), info.app.clone());
        if key != self.key {
            self.key = key;
            self.art = None;
            self.attempts = 0;
        }
        if self.art.is_none() && self.attempts < ART_RETRIES {
            self.attempts += 1;
            self.art = thumbnail.and_then(decode_art).map(Arc::new);
        }
        self.art.clone()
    }
}

fn execute(session: &Session, cmd: MediaCmd) -> windows::core::Result<()> {
    let op = match cmd {
        MediaCmd::PlayPause => session.TryTogglePlayPauseAsync()?,
        MediaCmd::Next => session.TrySkipNextAsync()?,
        MediaCmd::Previous => session.TrySkipPreviousAsync()?,
        MediaCmd::Seek(ms) => session.TryChangePlaybackPositionAsync(ms as i64 * 10_000)?,
    };
    op.get()?;
    Ok(())
}

type Read = (MediaInfo, Option<IRandomAccessStreamReference>);

/// La sesión que se muestra: la actual de Windows si su fuente está permitida
/// y suena; si no, la primera permitida que suene; si no, la primera permitida.
fn choose(mgr: &Manager, allowed: u8, sources: &mut HashMap<(String, String), Source>) -> Option<(Session, Read)> {
    let mut check = |session: &Session| -> Option<Read> {
        let (read, album, aumid) = read_info(session)?;
        let key = (aumid.clone(), read.0.title.clone());
        let source = *sources
            .entry(key)
            .or_insert_with(|| classify(&aumid, &album, read.1.as_ref().and_then(art_aspect)));
        (source.bit() & allowed != 0).then_some(read)
    };
    let current = mgr.GetCurrentSession().ok();
    let current_read = current.as_ref().and_then(&mut check);
    if let (Some(session), Some(read)) = (&current, &current_read) {
        if read.0.playing {
            return Some((session.clone(), read.clone()));
        }
    }
    let mut paused = None;
    for session in mgr.GetSessions().ok()? {
        if current.as_ref().is_some_and(|c| *c == session) {
            continue;
        }
        if let Some(read) = check(&session) {
            if read.0.playing {
                return Some((session, read));
            }
            paused.get_or_insert((session, read));
        }
    }
    match (current, current_read) {
        (Some(session), Some(read)) => Some((session, read)),
        _ => paused,
    }
}

/// Proporción ancho/alto de la carátula, leyendo solo su cabecera.
fn art_aspect(reference: &IRandomAccessStreamReference) -> Option<f32> {
    let stream = reference.OpenReadAsync().ok()?.get().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    (h > 0).then(|| w as f32 / h as f32)
}

/// Información, álbum y AUMID de la app.
fn read_info(session: &Session) -> Option<(Read, String, String)> {
    let props = session.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
    let title = props.Title().ok()?.to_string();
    if title.trim().is_empty() {
        return None;
    }
    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
    let playing = session
        .GetPlaybackInfo()
        .and_then(|p| p.PlaybackStatus())
        .map(|s| s == Status::Playing)
        .unwrap_or(false);
    let aumid = session.SourceAppUserModelId().map(|s| s.to_string()).unwrap_or_default();
    let app = pretty_app_name(&aumid);
    let album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();
    let thumbnail = props.Thumbnail().ok();
    let info = MediaInfo { title, artist, app, playing, art: None, album: album.clone(), duration_ms: 0 };
    Some(((info, thumbnail), album, aumid))
}

/// Decodifica la miniatura y la escala para que su lado corto mida `ART_SIZE`.
fn decode_art(reference: &IRandomAccessStreamReference) -> Option<Art> {
    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let result = (|| -> windows::core::Result<Option<Art>> {
        let stream = reference.OpenReadAsync()?.get()?;
        let decoder = BitmapDecoder::CreateAsync(&stream)?.get()?;
        let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
        if w == 0 || h == 0 {
            return Ok(None);
        }
        let scale = ART_SIZE / w.min(h) as f32;
        let width = ((w as f32 * scale).round() as u32).max(1);
        let height = ((h as f32 * scale).round() as u32).max(1);
        let transform = BitmapTransform::new()?;
        transform.SetScaledWidth(width)?;
        transform.SetScaledHeight(height)?;
        transform.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
        let provider = decoder
            .GetPixelDataTransformedAsync(
                BitmapPixelFormat::Bgra8,
                BitmapAlphaMode::Premultiplied,
                &transform,
                ExifOrientationMode::IgnoreExifOrientation,
                ColorManagementMode::DoNotColorManage,
            )?
            .get()?;
        let pixels = provider.DetachPixelData()?.to_vec();
        if pixels.len() != (width * height * 4) as usize {
            return Ok(None);
        }
        Ok(Some(Art { id: NEXT_ID.fetch_add(1, Ordering::Relaxed), width, height, pixels }))
    })();
    match result {
        Ok(art) => art,
        Err(err) => {
            tracing::debug!("no pude decodificar la carátula: {err}");
            None
        }
    }
}

/// `"Spotify.exe"` → `"Spotify"`, `"Microsoft.ZuneMusic_8wekyb…!Microsoft.ZuneMusic"` → `"ZuneMusic"`.
fn pretty_app_name(aumid: &str) -> String {
    let s = aumid.rsplit('!').next().unwrap_or(aumid);
    let s = s.strip_suffix(".exe").or_else(|| s.strip_suffix(".EXE")).unwrap_or(s);
    let s = s.rsplit(['.', '\\']).next().unwrap_or(s);
    match s.to_ascii_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "firefox" => "Firefox".into(),
        "zunemusic" => t!("Reproductor multimedia").into(),
        _ => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{classify, pretty_app_name, Source};

    #[test]
    fn sources() {
        assert_eq!(classify("Spotify.exe", "", None), Source::Spotify);
        assert_eq!(classify("Chrome", "Un álbum", Some(1.0)), Source::YouTubeMusic);
        assert_eq!(classify("Chrome", "", Some(16.0 / 9.0)), Source::YouTube);
        assert_eq!(classify("MSEdge", "", Some(1.0)), Source::Web);
        assert_eq!(classify("Chrome._crx_cinhimbnkkaeohfgghhklpknlkffjgod", "", None), Source::YouTubeMusic);
        assert_eq!(classify("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic", "", None), Source::App);
    }

    #[test]
    fn app_names() {
        assert_eq!(pretty_app_name("Spotify.exe"), "Spotify");
        assert_eq!(pretty_app_name("MSEdge"), "Edge");
        assert_eq!(
            pretty_app_name("Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic"),
            "Reproductor multimedia"
        );
    }
}
