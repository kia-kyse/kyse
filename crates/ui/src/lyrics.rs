//! Synced lyrics of what is playing, from lrclib.net (free, no account): they
//! are requested with the title, the artist, the album and the length, on a
//! separate thread, only if the user allows it. What is downloaded is saved to
//! disk (data folder › letras) and reused without a connection.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::http;
use crate::media::MediaInfo;

/// Lines with their start time, in order.
#[derive(Debug, Clone, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<(u64, String)>,
}

impl Lyrics {
    /// The line playing at `ms` (empty in the silences between verses).
    pub fn line_at(&self, ms: u64) -> Option<&str> {
        let i = self.lines.partition_point(|(t, _)| *t <= ms);
        let (_, text) = self.lines.get(i.checked_sub(1)?)?;
        Some(text.as_str())
    }
}

#[derive(Debug, Clone, PartialEq)]
enum State {
    Loading,
    Ready(Arc<Lyrics>),
    Missing,
}

/// Remembers the lyrics of the current track and requests them when the track
/// changes.
#[derive(Default)]
pub struct Cache {
    key: Option<(String, String)>,
    /// The last search was made with permission to use the internet.
    online: bool,
    state: Arc<Mutex<Option<State>>>,
}

/// File with a track's lyrics in the data folder.
fn cache_file(q: &Query) -> std::path::PathBuf {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (q.title.to_lowercase(), q.artist.to_lowercase()).hash(&mut h);
    kyse_core::paths::data_dir().join("letras").join(format!("{:016x}.lrc", h.finish()))
}

impl Cache {
    /// Call when what is playing changes. Looks for the lyrics if it is another
    /// track: on the disk and, with `online`, on lrclib.net.
    pub fn track(&mut self, media: Option<&MediaInfo>, enabled: bool, online: bool) {
        let key = media.filter(|_| enabled).map(|m| (m.title.clone(), m.artist.clone()));
        if key == self.key && (self.online || !online) {
            return;
        }
        self.online = online;
        self.key = key;
        // An old thread that ends late writes in its own state, not in this one.
        self.state = Arc::new(Mutex::new(None));
        let Some(m) = media.filter(|_| enabled) else { return };
        *self.state.lock().unwrap() = Some(State::Loading);
        let (state, query) = (self.state.clone(), Query::from(m));
        std::thread::Builder::new()
            .name("lyrics".into())
            .spawn(move || {
                let file = cache_file(&query);
                let found = match std::fs::read_to_string(&file) {
                    Ok(lrc) => Some(parse_lrc(&lrc)),
                    Err(_) if online => fetch(&query).map(|(lyrics, lrc)| {
                        if let Some(dir) = file.parent() {
                            let _ = std::fs::create_dir_all(dir);
                        }
                        let _ = std::fs::write(&file, lrc);
                        lyrics
                    }),
                    Err(_) => None,
                };
                *state.lock().unwrap() = Some(match found {
                    Some(lyrics) if !lyrics.lines.is_empty() => State::Ready(Arc::new(lyrics)),
                    _ => State::Missing,
                });
            })
            .ok();
    }

    pub fn ready(&self) -> Option<Arc<Lyrics>> {
        match &*self.state.lock().unwrap() {
            Some(State::Ready(l)) => Some(l.clone()),
            _ => None,
        }
    }
}

struct Query {
    title: String,
    artist: String,
    album: String,
    seconds: u64,
}

impl From<&MediaInfo> for Query {
    fn from(m: &MediaInfo) -> Self {
        Self { title: clean_title(&m.title), artist: m.artist.clone(), album: m.album.clone(), seconds: m.duration_ms / 1000 }
    }
}

/// Removes what videos add: "(Official Video)", "[Lyrics]", "| …".
pub fn clean_title(title: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in title.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = (depth - 1).max(0),
            '|' if depth == 0 => break,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    let out = out.split_whitespace().collect::<Vec<_>>().join(" ");
    // A title that is all in brackets ("[Interlude]") stays as it is: without it,
    // every one of them would share the same lyrics.
    if out.is_empty() { title.trim().to_string() } else { out }
}

/// The lyrics and their original LRC text (to save it).
fn fetch(q: &Query) -> Option<(Lyrics, String)> {
    let timeout = Duration::from_secs(8);
    let mut exact = format!(
        "https://lrclib.net/api/get?track_name={}&artist_name={}",
        http::encode(&q.title),
        http::encode(&q.artist)
    );
    if !q.album.is_empty() {
        exact.push_str(&format!("&album_name={}", http::encode(&q.album)));
    }
    if q.seconds > 0 {
        exact.push_str(&format!("&duration={}", q.seconds));
    }
    if let Ok((200, body)) = http::get(&exact, timeout) {
        if let Some(lrc) = json_string(&String::from_utf8_lossy(&body), "syncedLyrics") {
            return Some((parse_lrc(&lrc), lrc));
        }
    }
    // Without an exact match (videos, a different album…): the first one of a
    // search.
    let words = if q.artist.is_empty() || q.title.contains(" - ") { q.title.clone() } else { format!("{} {}", q.artist, q.title) };
    let search = format!("https://lrclib.net/api/search?q={}", http::encode(&words));
    match http::get(&search, timeout) {
        Ok((200, body)) => json_string(&String::from_utf8_lossy(&body), "syncedLyrics").map(|lrc| (parse_lrc(&lrc), lrc)),
        Ok((code, _)) => {
            tracing::debug!("lyrics: lrclib answered {code}");
            None
        }
        Err(err) => {
            tracing::debug!("lyrics: {err:#}");
            None
        }
    }
}

/// The first (non-null) text value of `"key": "…"` in a JSON.
pub fn json_string(json: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\"");
    let mut rest = json;
    while let Some(i) = rest.find(&needle) {
        rest = &rest[i + needle.len()..];
        let after = rest.trim_start().strip_prefix(':')?.trim_start();
        if let Some(body) = after.strip_prefix('"') {
            return Some(unescape(body));
        }
    }
    None
}

fn unescape(body: &str) -> String {
    let mut out = String::new();
    let mut chars = body.chars();
    let mut pending_high: Option<u32> = None;
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => {}
                Some('u') => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let Ok(code) = u32::from_str_radix(&hex, 16) else { continue };
                    if (0xD800..0xDC00).contains(&code) {
                        pending_high = Some(code);
                        continue;
                    }
                    let code = match pending_high.take() {
                        Some(high) if (0xDC00..0xE000).contains(&code) => 0x10000 + ((high - 0xD800) << 10) + (code - 0xDC00),
                        _ => code,
                    };
                    out.extend(char::from_u32(code));
                }
                Some(other) => out.push(other),
                None => break,
            },
            c => out.push(c),
        }
    }
    out
}

/// "[01:23.45] text" → (83450, "text"). A line can have several marks.
pub fn parse_lrc(lrc: &str) -> Lyrics {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut stamps = Vec::new();
        while let Some(body) = rest.strip_prefix('[') {
            let Some(end) = body.find(']') else { break };
            let Some(ms) = stamp(&body[..end]) else { break };
            stamps.push(ms);
            rest = body[end + 1..].trim_start();
        }
        for ms in stamps {
            lines.push((ms, rest.trim().to_string()));
        }
    }
    lines.sort_by_key(|(t, _)| *t);
    Lyrics { lines }
}

fn stamp(s: &str) -> Option<u64> {
    let (min, sec) = s.split_once(':')?;
    let min: u64 = min.trim().parse().ok()?;
    let sec: f64 = sec.trim().parse().ok()?;
    Some(min * 60_000 + (sec * 1000.0).round() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_lrc_and_finds_the_current_line() {
        let l = parse_lrc("[ar: x]\n[00:01.00]Hello\n[00:04.50][00:20.00]Chorus\n[00:08.00]\n");
        assert_eq!(l.line_at(500), None);
        assert_eq!(l.line_at(1000), Some("Hello"));
        assert_eq!(l.line_at(5000), Some("Chorus"));
        assert_eq!(l.line_at(9000), Some(""), "silence between verses");
        assert_eq!(l.line_at(25_000), Some("Chorus"));
    }

    #[test]
    fn reads_json_strings() {
        let json = r#"[{"id":1,"syncedLyrics":null},{"syncedLyrics":"[00:01.00]Caf\u00e9 \"ya\"\n[00:02.00]\ud83c\udfb5"}]"#;
        assert_eq!(json_string(json, "syncedLyrics").as_deref(), Some("[00:01.00]Café \"ya\"\n[00:02.00]🎵"));
        assert_eq!(clean_title("Song (Official Video) [4K]"), "Song");
        assert_eq!(clean_title("Track | Live"), "Track");
        assert_eq!(clean_title("[Interlude]"), "[Interlude]");
    }
}
