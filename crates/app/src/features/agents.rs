//! AI agents: how much Claude Code and Codex were used today on this PC, read
//! from their local logs (it doesn't connect to anything).
//!
//! - Claude Code: `~/.claude/projects/**/*.jsonl`, one line per message with
//!   its `usage` (input, output and cache tokens).
//! - Codex: `~/.codex/sessions/YYYY/MM/DD/*.jsonl`, with the session's token
//!   total in each `token_count`.
//!
//! The limits (5 hours, week) come from the same logs in Codex and, in Claude
//! Code, from what it tells its status line (`claude_limits`).
//!
//! It is read incrementally (only what was added since last time), on a
//! separate thread, and only while the tab is visible.

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use kyse_core::json;
use kyse_ui::{AgentLimit, AgentSession, AgentsView};

use super::calendar;

/// The date in the list of a folder can lag behind while a program keeps the
/// file open: only the ones older than this are left out without opening them.
const LIST_LAG: Duration = Duration::from_secs(2 * 86_400);

/// What was read from a file up to `offset`.
#[derive(Default, Clone)]
struct FileState {
    offset: u64,
    tool: &'static str,
    project: String,
    tokens: u64,
    cost: f64,
    /// Messages already counted (Claude Code repeats lines of the same message), by
    /// the hash of their id: in a long day there are thousands.
    seen: HashSet<u64>,
    modified: Option<SystemTime>,
    /// The last limits Codex wrote down: minutes of the window, percentage and when
    /// it resets.
    limits: Vec<(u32, f64, i64)>,
}

#[derive(Default)]
pub struct Agents {
    files: Arc<Mutex<HashMap<PathBuf, FileState>>>,
    result: Arc<Mutex<Option<AgentsView>>>,
    busy: Arc<AtomicBool>,
    /// (Local) day of what was read: when it changes, start from zero.
    day: i64,
}

impl Agents {
    /// Starts a read if none is running.
    pub fn refresh(&mut self) {
        let now = calendar::now_utc();
        let day = calendar::utc_to_local(now).div_euclid(86_400);
        if day != self.day {
            self.day = day;
            self.files.lock().unwrap().clear();
        }
        if self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        let (files, result, busy) = (self.files.clone(), self.result.clone(), self.busy.clone());
        std::thread::Builder::new()
            .name("agents".into())
            .spawn(move || {
                let view = scan(&mut files.lock().unwrap(), now);
                *result.lock().unwrap() = Some(view);
                busy.store(false, Ordering::Release);
            })
            .ok();
    }

    /// The last thing read (if it changed since last time, returned once).
    pub fn take(&self) -> Option<AgentsView> {
        self.result.lock().unwrap().take()
    }
}

fn home() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE").map(PathBuf::from)
}

/// Today's local midnight, in UTC, as ISO text ("2026-12-20T03:00:00").
fn midnight_iso(now: i64) -> (String, SystemTime) {
    let offset = calendar::utc_to_local(now) - now;
    let local_midnight = calendar::utc_to_local(now).div_euclid(86_400) * 86_400;
    let utc = local_midnight - offset;
    let (y, m, d) = calendar::civil_from_days(utc.div_euclid(86_400));
    let s = utc.rem_euclid(86_400);
    let iso = format!("{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60);
    (iso, SystemTime::UNIX_EPOCH + Duration::from_secs(utc.max(0) as u64))
}

fn scan(files: &mut HashMap<PathBuf, FileState>, now: i64) -> AgentsView {
    let (since, since_time) = midnight_iso(now);
    let Some(home) = home() else { return AgentsView::default() };
    let mut found = Vec::new();
    if let Some(dir) = super::claude_limits::claude_dir() {
        // Every session there ever was is in here.
        walk(&dir.join("projects"), 3, Some(since_time - LIST_LAG), &mut found);
    }
    for path in found {
        read_new(files, &path, "Claude Code", since_time, |st, line| claude_line(st, line, &since));
    }
    let local = calendar::utc_to_local(now).div_euclid(86_400);
    let (y, m, d) = calendar::civil_from_days(local);
    let day_dir = home.join(".codex").join("sessions").join(format!("{y:04}")).join(format!("{m:02}")).join(format!("{d:02}"));
    let mut found = Vec::new();
    walk(&day_dir, 0, None, &mut found);
    for path in found {
        read_new(files, &path, "Codex", since_time, codex_line);
    }

    let recent = SystemTime::now() - Duration::from_secs(120);
    let mut sessions: Vec<(SystemTime, AgentSession)> = files
        .values()
        .filter(|f| f.tokens > 0)
        .map(|f| {
            let modified = f.modified.unwrap_or(SystemTime::UNIX_EPOCH);
            let project = if f.project.is_empty() { t!("no project").to_string() } else { f.project.clone() };
            (modified, AgentSession { tool: f.tool.to_string(), project, active: modified >= recent, tokens: f.tokens })
        })
        .collect();
    sessions.sort_by_key(|s| std::cmp::Reverse(s.0));
    let newest = files.values().filter(|f| !f.limits.is_empty()).max_by_key(|f| f.modified);
    let codex = newest.into_iter().flat_map(|f| f.limits.iter().map(|&(minutes, used, at)| limit("Codex", minutes, used, at, now)));
    let claude = super::claude_limits::read().into_iter().zip([300, 10_080]);
    let claude = claude.filter_map(|(w, minutes)| w.map(|w| limit("Claude Code", minutes, w.used, w.resets_at, now)));
    AgentsView {
        // The ones that already reset say nothing.
        limits: claude.chain(codex).filter(|l| l.resets_at > now).collect(),
        today_tokens: files.values().map(|f| f.tokens).sum(),
        today_cost: files.values().map(|f| f.cost).sum(),
        sessions: sessions.into_iter().map(|(_, s)| s).take(3).collect(),
    }
}

fn limit(tool: &str, minutes: u32, used: f64, resets_at: i64, now: i64) -> AgentLimit {
    let window = match minutes {
        10_080 => t!("week").to_string(),
        m if m % 1440 == 0 => tf!("{} d", m / 1440),
        m => tf!("{} h", (m + 30) / 60),
    };
    AgentLimit { label: format!("{tool} · {window}"), used: used.clamp(0.0, 100.0) as f32, resets_at, resets: tf!("until {}", calendar::day_clock(resets_at, now)) }
}

/// The limits that just went over 80 % or 95 %, once per window.
pub fn crossed<'a>(limits: &'a [AgentLimit], warned: &mut HashMap<String, (i64, u32)>) -> Vec<&'a AgentLimit> {
    limits
        .iter()
        .filter(|l| {
            let step = if l.used >= 95.0 { 95 } else if l.used >= 80.0 { 80 } else { 0 };
            // A few minutes of difference are the same window.
            let before = warned.get(&l.label).filter(|(at, _)| (l.resets_at - at).abs() < 600).map_or(0, |w| w.1);
            warned.insert(l.label.clone(), (l.resets_at, step.max(before)));
            step > before
        })
        .collect()
}

/// `.jsonl` files under `dir`, up to `depth` folders further down. With `since`,
/// only the ones touched after it: the list of the folder already says so, and
/// nothing has to be opened to find out.
fn walk(dir: &Path, depth: u32, since: Option<SystemTime>, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let old = || since.is_some_and(|since| entry.metadata().and_then(|m| m.modified()).is_ok_and(|m| m < since));
        match entry.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => walk(&entry.path(), depth - 1, since, out),
            Ok(t) if t.is_file() && Path::new(&entry.file_name()).extension().is_some_and(|e| e == "jsonl") && !old() => out.push(entry.path()),
            _ => {}
        }
    }
}

/// Reads what was added to `path` since last time (only if it was touched
/// today), a line at a time: a long session can be hundreds of megabytes.
fn read_new(
    files: &mut HashMap<PathBuf, FileState>,
    path: &Path,
    tool: &'static str,
    since: SystemTime,
    mut line_fn: impl FnMut(&mut FileState, &str),
) {
    let Ok(meta) = std::fs::metadata(path) else { return };
    let modified = meta.modified().ok();
    if modified.is_some_and(|m| m < since) {
        return;
    }
    let st = files.entry(path.to_path_buf()).or_insert_with(|| FileState { tool, ..Default::default() });
    st.modified = modified;
    if meta.len() <= st.offset {
        return;
    }
    let Ok(mut file) = File::open(path) else { return };
    if file.seek(SeekFrom::Start(st.offset)).is_err() {
        return;
    }
    let mut reader = BufReader::with_capacity(64 << 10, file);
    let mut line = Vec::new();
    while let Ok(n) = reader.read_until(b'\n', &mut line) {
        // Only whole lines: the last one may still be being written.
        if line.pop() != Some(b'\n') {
            return;
        }
        st.offset += n as u64;
        line_fn(st, &String::from_utf8_lossy(&line));
        line.clear();
    }
}

fn claude_line(st: &mut FileState, line: &str, since: &str) {
    if st.project.is_empty() {
        if let Some(cwd) = string_after(line, "\"cwd\":\"") {
            st.project = last_component(&cwd);
        }
    }
    if !line.contains("\"usage\"") {
        return;
    }
    if string_after(line, "\"timestamp\":\"").is_some_and(|t| t.as_str() < since) {
        return;
    }
    if let Some(id) = string_after(line, "\"id\":\"msg_") {
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        if !st.seen.insert(hasher.finish()) {
            return;
        }
    }
    let input = number_after(line, "\"input_tokens\":");
    let output = number_after(line, "\"output_tokens\":");
    let write = number_after(line, "\"cache_creation_input_tokens\":");
    let read = number_after(line, "\"cache_read_input_tokens\":");
    st.tokens += input + output + write;
    let model = string_after(line, "\"model\":\"").unwrap_or_default();
    let (price_in, price_out) = price(&model);
    st.cost += (input as f64 * price_in + write as f64 * price_in * 1.25 + read as f64 * price_in * 0.1 + output as f64 * price_out) / 1e6;
}

fn codex_line(st: &mut FileState, line: &str) {
    if st.project.is_empty() {
        if let Some(cwd) = string_after(line, "\"cwd\":\"") {
            st.project = last_component(&cwd);
        }
    }
    if line.contains("\"rate_limits\"") {
        if let Some(limits) = codex_limits(line) {
            st.limits = limits;
        }
    }
    // The session's total: the last one counts.
    if let Some(i) = line.find("\"total_token_usage\"") {
        let total = number_after(&line[i..], "\"total_tokens\":");
        if total > 0 {
            st.tokens = total;
        }
    }
}

fn codex_limits(line: &str) -> Option<Vec<(u32, f64, i64)>> {
    let limits = json::path(line, &["payload", "rate_limits"]).filter(|l| l.starts_with('{'))?;
    let found: Vec<_> = ["primary", "secondary"]
        .into_iter()
        .filter_map(|name| {
            let window = json::get(limits, name)?;
            let number = |key: &str| json::get(window, key)?.parse::<f64>().ok();
            // Depending on the version, it says when or how long is left.
            let at = number("resets_at").or_else(|| {
                let since = calendar::parse_iso(&json::string(json::get(line, "timestamp")?)?)?;
                Some(since as f64 + number("resets_in_seconds")?)
            })?;
            Some((number("window_minutes")? as u32, number("used_percent")?, at as i64))
        })
        .collect();
    (!found.is_empty()).then_some(found)
}

/// Approximate price per million tokens (input, output), at API prices.
fn price(model: &str) -> (f64, f64) {
    if model.contains("haiku") {
        (1.0, 5.0)
    } else if model.contains("sonnet") {
        (3.0, 15.0)
    } else if model.contains("opus") || model.contains("fable") {
        (5.0, 25.0)
    } else {
        (0.0, 0.0)
    }
}

fn number_after(line: &str, key: &str) -> u64 {
    let Some(i) = line.find(key) else { return 0 };
    let rest = line[i + key.len()..].trim_start();
    rest.bytes().take_while(u8::is_ascii_digit).fold(0u64, |n, b| n * 10 + (b - b'0') as u64)
}

/// The JSON text that starts right after `key` (without the quotes, with `\\`
/// resolved).
fn string_after(line: &str, key: &str) -> Option<String> {
    let i = line.find(key)? + key.len();
    let mut out = String::new();
    let mut chars = line[i..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some(out),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                't' => out.push('\t'),
                other => out.push(other),
            },
            c => out.push(c),
        }
    }
    None
}

fn last_component(path: &str) -> String {
    path.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(path).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_lines_are_counted_once() {
        let mut st = FileState::default();
        let line = r#"{"cwd":"C:\\Projects\\Kyse","timestamp":"2026-12-20T10:00:00.000Z","message":{"id":"msg_1","model":"claude-sonnet-5-5","usage":{"input_tokens":100,"cache_creation_input_tokens":50,"cache_read_input_tokens":1000,"output_tokens":20}}}"#;
        claude_line(&mut st, line, "2026-12-20T03:00:00");
        claude_line(&mut st, line, "2026-12-20T03:00:00");
        assert_eq!(st.tokens, 170);
        assert_eq!(st.project, "Kyse");
        assert!(st.cost > 0.0);
        // From yesterday: it doesn't count.
        let mut st = FileState::default();
        claude_line(&mut st, &line.replace("msg_1", "msg_2"), "2026-12-21T03:00:00");
        assert_eq!(st.tokens, 0);
    }

    #[test]
    fn only_whole_new_lines_are_read() {
        let dir = std::env::temp_dir().join(format!("Kyse-agents-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("project")).unwrap();
        let path = dir.join("project").join("a.jsonl");
        std::fs::write(&path, "one\ntwo\nthr").unwrap();
        std::fs::write(dir.join("project").join("notes.txt"), "no\n").unwrap();
        let now = SystemTime::now();
        let day = Duration::from_secs(86_400);
        let list = |since| {
            let mut found = Vec::new();
            walk(&dir, 1, since, &mut found);
            found
        };
        assert_eq!([list(Some(now - day)), list(None)], [[path.clone()], [path.clone()]]);
        assert!(list(Some(now + day)).is_empty(), "too old");

        let mut files = HashMap::new();
        let mut read = |since| {
            let mut lines = Vec::new();
            read_new(&mut files, &path, "Codex", since, |_, line| lines.push(line.to_string()));
            lines
        };
        assert!(read(now + day).is_empty(), "not from today");
        assert_eq!(read(now - day), ["one", "two"]);
        assert!(read(now - day).is_empty(), "nothing new");
        std::fs::write(&path, "one\ntwo\nthree\nfour\n").unwrap();
        assert_eq!(read(now - day), ["three", "four"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn codex_keeps_the_last_total() {
        let mut st = FileState::default();
        codex_line(&mut st, r#"{"payload":{"cwd":"C:\\code\\api"}}"#);
        codex_line(&mut st, r#"{"payload":{"info":{"total_token_usage":{"input_tokens":5,"total_tokens":900}}}}"#);
        codex_line(&mut st, r#"{"payload":{"info":{"total_token_usage":{"input_tokens":9,"total_tokens":1500}}}}"#);
        assert_eq!(st.tokens, 1500);
        assert_eq!(st.project, "api");
        codex_line(&mut st, r#"{"timestamp":"2025-02-01T16:00:00Z","payload":{"rate_limits":{"primary":{"used_percent":12.5,"window_minutes":300,"resets_in_seconds":60},"secondary":{"used_percent":40,"window_minutes":10080,"resets_at":1738500000}}}}"#);
        assert_eq!(st.limits, [(300, 12.5, 1_738_425_660), (10_080, 40.0, 1_738_500_000)]);
        codex_line(&mut st, r#"{"payload":{"rate_limits":null}}"#);
        assert_eq!(st.limits.len(), 2, "no data: the previous ones count");
    }

    #[test]
    fn each_limit_warns_once_per_step() {
        let mut warned = HashMap::new();
        let mut at = |used: f32, resets_at: i64| {
            let l = [AgentLimit { label: "x".into(), used, resets_at, resets: String::new() }];
            crossed(&l, &mut warned).len()
        };
        assert_eq!([at(50.0, 9000), at(81.0, 9000), at(85.0, 9010), at(96.0, 9000), at(99.0, 9000)], [0, 1, 0, 1, 0]);
        assert_eq!([at(10.0, 27_000), at(97.0, 27_000)], [0, 1], "new window");
    }
}
