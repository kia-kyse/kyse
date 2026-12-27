//! Reads "what is playing" with the Windows API behind the system's media
//! controls (GlobalSystemMediaTransportControls). It works with Spotify,
//! browsers, the Windows media player, etc.
//!
//! It runs on its own MTA thread: blocking WinRT calls (`.get()`) must never be
//! made from the UI thread.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::RuntimeType;
use windows::Foundation::{EventRegistrationToken, TypedEventHandler};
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

/// Decoded cover art: premultiplied BGRA, short side = [`ART_SIZE`].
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
    /// Length of the track (0 if it isn't known).
    pub duration_ms: u64,
}

/// Where the track is at: position at `at` (and whether it moves).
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

/// The position of the track being shown (updated at each poll).
pub static TIMELINE: Mutex<Option<Timeline>> = Mutex::new(None);

/// Windows UTC time in units of 100 ns (like `DateTime`).
fn utc_now_ticks() -> i64 {
    let ft = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
    (u64::from(ft.dwHighDateTime) << 32 | u64::from(ft.dwLowDateTime)) as i64
}

fn read_timeline(session: &Session, playing: bool) -> Option<(Timeline, u64)> {
    let t = session.GetTimelineProperties().ok()?;
    let position = t.Position().ok()?.Duration;
    let end = t.EndTime().map(|e| e.Duration).unwrap_or(0);
    let updated = t.LastUpdatedTime().map(|d| d.UniversalTime).unwrap_or(0);
    // The app says where it was at `updated`; if it is playing, it has moved on
    // since then.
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
    /// Go to this point of the track (milliseconds).
    Seek(u64),
    /// Something changed: look again.
    Look,
    /// The island closed.
    Quit,
}

pub type SharedMedia = Arc<Mutex<Option<MediaInfo>>>;

/// Where a media session comes from.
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

/// Allowed sources, as a bit mask (set by the UI when the configuration
/// changes). 0: nobody shows what is playing.
pub type SourceFilter = Arc<AtomicU8>;

pub fn filter_bits(island: &kyse_core::IslandConfig) -> u8 {
    if !island.enabled || !island.show_media {
        return 0;
    }
    let s = &island.media_sources;
    [(s.spotify, Source::Spotify), (s.youtube_music, Source::YouTubeMusic), (s.youtube, Source::YouTube), (s.web, Source::Web), (s.apps, Source::App)]
        .iter()
        .filter(|(on, _)| *on)
        .map(|(_, src)| src.bit())
        .sum()
}

const BROWSERS: [&str; 8] = ["chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "zen"];
/// Ids of the YouTube Music and YouTube apps (PWA) installed in Chrome/Edge.
const YT_MUSIC_PWA: &str = "cinhimbnkkaeohfgghhklpknlkffjgod";
const YOUTUBE_PWA: &str = "agimnkijcaahngcdmfeangaknmldooml";

/// Classifies a session. A browser tab doesn't say its website, so it is a
/// guess: with an album, music (YouTube Music); with wide cover art (16:9), a
/// YouTube video; if not, another website.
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

/// Windows says when something changes ([`Listening`]); this is in case it stops
/// saying it, which happens after hours or when an app restarts.
const POLL: Duration = Duration::from_secs(4);
/// While the cover art hasn't arrived.
const POLL_ART: Duration = Duration::from_millis(700);
const ART_SIZE: f32 = 128.0;
/// Some apps publish the cover art a little after the title.
const ART_RETRIES: u32 = 4;

/// Loop of the media thread. Tells the window `hwnd` with `notify_msg` every
/// time the information changes.
pub fn run(shared: SharedMedia, commands: Receiver<MediaCmd>, changes: Sender<MediaCmd>, hwnd: isize, notify_msg: u32, filter: SourceFilter) {
    unsafe {
        let _ = RoInitialize(RO_INIT_MULTITHREADED);
    }

    let mut listening: Option<Listening> = None;
    let mut last_attempt: Option<Instant> = None;
    let mut last: Option<MediaInfo> = None;
    let mut track = TrackArt::default();
    // Classification per track (looking at the cover art is costly: once is
    // enough).
    let mut sources: HashMap<(String, String), Source> = HashMap::new();

    loop {
        // Nobody shows it: there is nothing to do until that changes.
        let next = if listening.is_none() && filter.load(Ordering::Relaxed) == 0 {
            commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            commands.recv_timeout(if track.missing() || listening.is_none() { POLL_ART } else { POLL })
        };
        let mut cmd = match next {
            Ok(MediaCmd::Quit) | Err(RecvTimeoutError::Disconnected) => break, // the UI closed
            Ok(cmd) => Some(cmd),
            Err(RecvTimeoutError::Timeout) => None,
        };
        // A new track sends several notices together: one look is enough.
        for _ in 0..10 {
            if cmd != Some(MediaCmd::Look) {
                break;
            }
            match commands.recv_timeout(Duration::from_millis(40)) {
                Ok(next) => cmd = Some(next),
                Err(_) => break,
            }
        }
        if cmd == Some(MediaCmd::Quit) {
            break;
        }

        if filter.load(Ordering::Relaxed) == 0 {
            listening = None;
            last_attempt = None;
            track = TrackArt::default();
            *TIMELINE.lock().unwrap() = None;
            if last.take().is_some() {
                *shared.lock().unwrap() = None;
                unsafe {
                    let _ = PostMessageW(HWND(hwnd as _), notify_msg, WPARAM(0), LPARAM(0));
                }
            }
            continue;
        }

        if listening.is_none() && last_attempt.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
            last_attempt = Some(Instant::now());
            listening = Manager::RequestAsync().and_then(|op| op.get()).ok().map(|m| Listening::new(m, changes.clone()));
            if listening.is_none() {
                tracing::warn!("couldn't get the media session manager");
            }
        }
        let Some(current) = &mut listening else { continue };
        let answers = current.follow();
        let mgr = &current.manager;

        let allowed = filter.load(Ordering::Relaxed);
        let chosen = choose(mgr, allowed, &mut sources);
        if sources.len() > 200 {
            sources.clear();
        }
        if let (Some(cmd), Some((session, _))) = (cmd.filter(|c| *c != MediaCmd::Look), &chosen) {
            if let Err(err) = execute(session, cmd) {
                tracing::debug!("media command {cmd:?} failed: {err}");
            }
        }

        // The Windows service behind it restarted: this one won't say anything again.
        if !answers {
            tracing::info!("the media session manager stopped answering");
            listening = None;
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
            track = TrackArt::default();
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

/// The sessions there are, telling the thread when something changes.
struct Listening {
    manager: Manager,
    changes: Sender<MediaCmd>,
    sessions: Vec<(Session, [Option<EventRegistrationToken>; 3])>,
}

impl Listening {
    fn new(manager: Manager, changes: Sender<MediaCmd>) -> Self {
        let _ = manager.SessionsChanged(&notifier(&changes));
        let _ = manager.CurrentSessionChanged(&notifier(&changes));
        Self { manager, changes, sessions: Vec::new() }
    }

    /// Listens to the sessions that opened and lets go of the ones that closed.
    /// `false` if the manager no longer answers.
    fn follow(&mut self) -> bool {
        let Ok(now) = self.manager.GetSessions() else { return false };
        let now: Vec<Session> = now.into_iter().collect();
        self.sessions.retain(|(session, tokens)| {
            let open = now.contains(session);
            if !open {
                let_go(session, tokens);
            }
            open
        });
        for session in now {
            if self.sessions.iter().any(|(s, _)| *s == session) {
                continue;
            }
            let tokens = [
                session.MediaPropertiesChanged(&notifier(&self.changes)).ok(),
                session.PlaybackInfoChanged(&notifier(&self.changes)).ok(),
                session.TimelinePropertiesChanged(&notifier(&self.changes)).ok(),
            ];
            self.sessions.push((session, tokens));
        }
        true
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        for (session, tokens) in &self.sessions {
            let_go(session, tokens);
        }
    }
}

fn let_go(session: &Session, [media, playback, timeline]: &[Option<EventRegistrationToken>; 3]) {
    if let Some(t) = media {
        let _ = session.RemoveMediaPropertiesChanged(*t);
    }
    if let Some(t) = playback {
        let _ = session.RemovePlaybackInfoChanged(*t);
    }
    if let Some(t) = timeline {
        let _ = session.RemoveTimelinePropertiesChanged(*t);
    }
}

fn notifier<S: RuntimeType, A: RuntimeType>(changes: &Sender<MediaCmd>) -> TypedEventHandler<S, A> {
    let changes = changes.clone();
    TypedEventHandler::new(move |_, _| {
        let _ = changes.send(MediaCmd::Look);
        Ok(())
    })
}

/// Remembers the current track's cover art so it isn't decoded at each poll.
#[derive(Default)]
struct TrackArt {
    key: (String, String, String),
    art: Option<Arc<Art>>,
    attempts: u32,
    tried: Option<Instant>,
}

impl TrackArt {
    fn missing(&self) -> bool {
        !self.key.0.is_empty() && self.art.is_none() && self.attempts < ART_RETRIES
    }

    fn art_for(&mut self, info: &MediaInfo, thumbnail: Option<&IRandomAccessStreamReference>) -> Option<Arc<Art>> {
        let key = (info.title.clone(), info.artist.clone(), info.app.clone());
        if key != self.key {
            self.key = key;
            self.art = None;
            self.attempts = 0;
            self.tried = None;
        }
        // Several notices together don't use up the attempts.
        if self.missing() && self.tried.is_none_or(|t| t.elapsed() >= POLL_ART / 2) {
            self.attempts += 1;
            self.tried = Some(Instant::now());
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
        MediaCmd::Look | MediaCmd::Quit => return Ok(()),
    };
    op.get()?;
    Ok(())
}

type Read = (MediaInfo, Option<IRandomAccessStreamReference>);

/// The session shown: Windows' current one if its source is allowed and it is
/// playing; if not, the first allowed one that is playing; if not, the first
/// allowed one.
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

/// Width/height ratio of the cover art, reading only its header.
fn art_aspect(reference: &IRandomAccessStreamReference) -> Option<f32> {
    let stream = reference.OpenReadAsync().ok()?.get().ok()?;
    let decoder = BitmapDecoder::CreateAsync(&stream).ok()?.get().ok()?;
    let (w, h) = (decoder.PixelWidth().ok()?, decoder.PixelHeight().ok()?);
    (h > 0).then_some(w as f32 / h as f32)
}

/// Information, album and AUMID of the app.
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

/// Decodes the thumbnail and scales it so its short side is `ART_SIZE`.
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
            tracing::debug!("couldn't decode the cover art: {err}");
            None
        }
    }
}

/// `"Spotify.exe"` → `"Spotify"`,
/// `"Microsoft.ZuneMusic_8wekyb…!Microsoft.ZuneMusic"` → `"ZuneMusic"`.
fn pretty_app_name(aumid: &str) -> String {
    let s = aumid.rsplit('!').next().unwrap_or(aumid);
    let s = s.strip_suffix(".exe").or_else(|| s.strip_suffix(".EXE")).unwrap_or(s);
    let s = s.rsplit(['.', '\\']).next().unwrap_or(s);
    match s.to_ascii_lowercase().as_str() {
        "msedge" => "Edge".into(),
        "chrome" => "Chrome".into(),
        "firefox" => "Firefox".into(),
        "zunemusic" => t!("Media player").into(),
        _ => s.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::{classify, pretty_app_name, Source};

    #[test]
    fn sources() {
        assert_eq!(classify("Spotify.exe", "", None), Source::Spotify);
        assert_eq!(classify("Chrome", "An album", Some(1.0)), Source::YouTubeMusic);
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
            "Media player"
        );
    }
}
