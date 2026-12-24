//! Calendar on the island: reads the (private) iCal link of the user's calendar
//! every 15 minutes, on a separate thread, and says which meeting is next.
//! Without a package identity, Kyse can't read the Windows calendar; the iCal
//! link works for Google, Outlook, iCloud and almost all of them.
//!
//! Times are kept in UTC seconds since 1970. The ones with a zone (TZID) are
//! worked out with the rules in the file itself (`VTIMEZONE`); if it has none,
//! they are taken as this PC's local time.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::System::Time::{
    FileTimeToSystemTime, SystemTimeToFileTime, SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime,
};

const REFRESH: Duration = Duration::from_secs(15 * 60);
/// If it couldn't be read (there is no network yet when the PC starts), it
/// tries sooner.
const RETRY: Duration = Duration::from_secs(60);
/// Window of meetings that are worked out: from a day ago to two days ahead.
const WINDOW_BEFORE: i64 = 24 * 3600;
const WINDOW_AFTER: i64 = 48 * 3600;
/// At most this many repeats of a meeting are gone through.
const MAX_STEPS: usize = 20_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub title: String,
    pub start: i64,
    pub end: i64,
}

pub struct Calendar {
    url: String,
    events: Arc<Mutex<Vec<Event>>>,
    fetching: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
    last_fetch: Option<Instant>,
    /// Alerts already given: (start, title, whether it is the early one).
    notified: HashSet<(i64, String, bool)>,
}

impl Default for Calendar {
    fn default() -> Self {
        Self {
            url: String::new(),
            events: Arc::new(Mutex::new(Vec::new())),
            fetching: Arc::new(AtomicBool::new(false)),
            failed: Arc::new(AtomicBool::new(false)),
            last_fetch: None,
            notified: HashSet::new(),
        }
    }
}

pub fn now_utc() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// What the island says about the next meeting.
#[derive(Debug, Clone, PartialEq)]
pub enum Upcoming {
    /// It starts in this many minutes.
    Soon { title: String, start: i64, minutes: i64 },
    /// It already started; it ends at `end`.
    Now { title: String, end: i64 },
}

impl Calendar {
    /// Changes the link (empty = no calendar) and reads it if needed.
    pub fn poll(&mut self, url: &str) {
        if url != self.url {
            self.url = url.to_string();
            self.last_fetch = None;
            // Whatever is still downloading writes in its own list, not in this one.
            self.events = Arc::default();
            self.notified.clear();
        }
        if self.url.is_empty() || self.fetching.load(Ordering::Relaxed) {
            return;
        }
        let wait = if self.failed.load(Ordering::Relaxed) { RETRY } else { REFRESH };
        if self.last_fetch.is_some_and(|t| t.elapsed() < wait) {
            return;
        }
        self.last_fetch = Some(Instant::now());
        self.fetching.store(true, Ordering::Relaxed);
        let (url, events, fetching, failed) = (self.url.clone(), self.events.clone(), self.fetching.clone(), self.failed.clone());
        std::thread::Builder::new()
            .name("calendar".into())
            .spawn(move || {
                let answer = kyse_ui::http::get(&url, Duration::from_secs(20));
                failed.store(!matches!(answer, Ok((200, _))), Ordering::Relaxed);
                match answer {
                    Ok((200, body)) => {
                        let parsed = parse(&String::from_utf8_lossy(&body), now_utc());
                        tracing::info!("calendar: {} meetings in the next few days", parsed.len());
                        *events.lock().unwrap() = parsed;
                    }
                    Ok((code, _)) => tracing::warn!("calendar: the server answered {code}"),
                    Err(err) => tracing::warn!("calendar: {err:#}"),
                }
                fetching.store(false, Ordering::Relaxed);
            })
            .ok();
    }

    /// The current meeting or the next one in the following 12 hours.
    pub fn upcoming(&self, now: i64) -> Option<Upcoming> {
        let events = self.events.lock().unwrap();
        if let Some(e) = events.iter().filter(|e| e.start <= now && e.end > now).min_by_key(|e| e.end) {
            return Some(Upcoming::Now { title: e.title.clone(), end: e.end });
        }
        events.iter().filter(|e| e.start > now && e.start - now <= 12 * 3600).min_by_key(|e| e.start).map(|e| Upcoming::Soon {
            title: e.title.clone(),
            start: e.start,
            minutes: (e.start - now + 59) / 60,
        })
    }

    /// The current meetings and the next ones (at most `n`).
    pub fn list(&self, now: i64, n: usize) -> Vec<Event> {
        let events = self.events.lock().unwrap();
        events.iter().filter(|e| e.end > now).take(n).cloned().collect()
    }

    /// Alerts due now: "in 5 min" and "starting now" (each one once).
    pub fn reminders(&mut self, now: i64, remind_minutes: u32) -> Vec<String> {
        let lead = i64::from(remind_minutes) * 60;
        let events = self.events.lock().unwrap().clone();
        let mut out = Vec::new();
        for e in events {
            let until = e.start - now;
            if lead > 0 && until > 60 && until <= lead && self.notified.insert((e.start, e.title.clone(), true)) {
                out.push(tf!("{} in {} min", e.title, (until + 59) / 60));
            } else if (-60..=0).contains(&until) && self.notified.insert((e.start, e.title.clone(), false)) {
                out.push(tf!("Starts: {}", e.title));
            }
        }
        self.notified.retain(|(start, _, _)| *start > now - WINDOW_BEFORE);
        out
    }
}

// ---------------------------------------------------------------------------
// Dates

/// Days since 1970-01-01 (Gregorian calendar).
fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (i64::from(m) + 9) % 12;
    let doy = (153 * mp + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

pub fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn days_in_month(y: i64, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        _ => 28,
    }
}

/// Monday = 0 … Sunday = 6.
fn weekday(days: i64) -> u32 {
    ((days + 3).rem_euclid(7)) as u32
}

/// Wall-clock date and time (no zone).
#[derive(Debug, Clone, Copy, PartialEq)]
struct Wall {
    days: i64,
    secs: i64,
}

impl Wall {
    fn seconds(self) -> i64 {
        self.days * 86_400 + self.secs
    }
}

/// How a time in the file is to be read.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Frame<'a> {
    Utc,
    Local,
    Zone(&'a Zone),
}

fn to_utc(w: Wall, frame: Frame) -> i64 {
    match frame {
        Frame::Utc => w.seconds(),
        Frame::Local => local_to_utc(w.seconds()),
        Frame::Zone(zone) => w.seconds() - zone.offset(w),
    }
}

/// A time zone in the file (`VTIMEZONE`).
#[derive(Debug, Clone, Default, PartialEq)]
struct Zone {
    id: String,
    rules: Vec<Change>,
}

/// A clock change (`STANDARD` or `DAYLIGHT`): from when and at what time it
/// happens.
#[derive(Debug, Clone, Default, PartialEq)]
struct Change {
    start: Option<Wall>,
    /// Seconds relative to UTC, before and after.
    before: i64,
    after: i64,
    /// Every year: month, which week (`-1`, the last one) and which day.
    yearly: Option<(u32, i32, u32)>,
    until: Option<i64>,
}

impl Zone {
    /// How far ahead of UTC it is when its clocks show `at`.
    fn offset(&self, at: Wall) -> i64 {
        let (year, ..) = civil_from_days(at.days);
        let last = self.rules.iter().flat_map(|r| [year - 1, year].into_iter().filter_map(move |y| Some((r.happens(y)?, r.after))));
        let last = last.filter(|(when, _)| *when <= at.seconds()).max_by_key(|(when, _)| *when);
        // Before the first change, whatever there was until then.
        let first = || self.rules.iter().min_by_key(|r| r.start.map(Wall::seconds)).map_or(0, |r| r.before);
        last.map_or_else(first, |(_, offset)| offset)
    }
}

impl Change {
    /// The last time it happens up to the end of that year, in its wall-clock time.
    fn happens(&self, year: i64) -> Option<i64> {
        let start = self.start?;
        let Some((month, week, day)) = self.yearly else { return Some(start.seconds()) };
        let from = civil_from_days(start.days).0;
        // A rule that already expired still counts because of its last time.
        let end = self.until.map_or(year, |u| civil_from_days(u.div_euclid(86_400)).0);
        let on = |y: i64| Some(Wall { days: nth_weekday(y, month, week, day)?, secs: start.secs }.seconds());
        let when = on(year.min(end))?;
        // `UNTIL` is in UTC.
        let when = if self.until.is_some_and(|u| when - self.before > u) { on(year.min(end) - 1)? } else { when };
        (year >= from && when >= start.seconds()).then_some(when)
    }
}

/// The second Tuesday (`2`) or the last Friday (`-1`) of a month.
fn nth_weekday(y: i64, m: u32, n: i32, wd: u32) -> Option<i64> {
    let first = days_from_civil(y, m, 1);
    let mut days = (first..first + i64::from(days_in_month(y, m))).filter(|&d| weekday(d) == wd);
    if n > 0 { days.nth(n as usize - 1) } else { days.rev().nth((-n - 1).max(0) as usize) }
}

/// "+0530", "-0300" → seconds.
fn parse_offset(v: &str) -> Option<i64> {
    let v = v.trim();
    let sign = if v.starts_with('-') { -1 } else { 1 };
    let digits = v.trim_start_matches(['+', '-']);
    let two = |at: usize| digits.get(at..at + 2).map_or(Some(0), |t| t.parse::<i64>().ok());
    (digits.len() >= 4).then_some(())?;
    Some(sign * (two(0)? * 3600 + two(2)? * 60 + two(4)?))
}

/// The time zones the file defines.
fn zones(lines: &[String]) -> Vec<Zone> {
    let mut out: Vec<Zone> = Vec::new();
    let mut zone: Option<Zone> = None;
    let mut change: Option<Change> = None;
    for line in lines {
        match line.as_str() {
            "BEGIN:VTIMEZONE" => zone = Some(Zone::default()),
            "END:VTIMEZONE" => out.extend(zone.take().filter(|z| !z.rules.is_empty())),
            "BEGIN:STANDARD" | "BEGIN:DAYLIGHT" => change = Some(Change::default()),
            "END:STANDARD" | "END:DAYLIGHT" => {
                if let (Some(z), Some(c)) = (&mut zone, change.take()) {
                    z.rules.push(c);
                }
            }
            _ => {
                let (Some(z), Some((key, value))) = (&mut zone, line.split_once(':')) else { continue };
                let name = key.split(';').next().unwrap_or(key);
                match (name, &mut change) {
                    ("TZID", None) => z.id = value.trim().to_string(),
                    ("DTSTART", Some(c)) => c.start = parse_time("", value, &[]).map(|(w, ..)| w),
                    ("TZOFFSETFROM", Some(c)) => c.before = parse_offset(value).unwrap_or(0),
                    ("TZOFFSETTO", Some(c)) => c.after = parse_offset(value).unwrap_or(0),
                    ("RRULE", Some(c)) => {
                        let part = |k: &str| value.split(';').find_map(|p| p.strip_prefix(k));
                        let month = part("BYMONTH=").and_then(|m| m.parse().ok()).filter(|m| (1..=12).contains(m));
                        c.yearly = month.zip(part("BYDAY=").and_then(parse_byday)).map(|(m, (n, d))| (m, if n == 0 { 1 } else { n }, d));
                        c.until = part("UNTIL=").and_then(|u| parse_time("", u, &[])).map(|(w, ..)| w.seconds());
                    }
                    _ => {}
                }
            }
        }
    }
    out
}

/// "2TU" → second Tuesday; "MO" → every Monday (`0`).
fn parse_byday(text: &str) -> Option<(i32, u32)> {
    let text = text.trim();
    let (n, name) = text.split_at_checked(text.len().checked_sub(2)?)?;
    let day = ["MO", "TU", "WE", "TH", "FR", "SA", "SU"].iter().position(|x| x.eq_ignore_ascii_case(name))?;
    Some((n.parse().unwrap_or(0), day as u32))
}

pub fn st_from_seconds(s: i64) -> Option<SYSTEMTIME> {
    let ticks = (s + 11_644_473_600).checked_mul(10_000_000)?;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut st = SYSTEMTIME::default();
    unsafe { FileTimeToSystemTime(&ft, &mut st) }.ok()?;
    Some(st)
}

pub fn seconds_from_st(st: &SYSTEMTIME) -> Option<i64> {
    let mut ft = FILETIME::default();
    unsafe { SystemTimeToFileTime(st, &mut ft) }.ok()?;
    let ticks = (u64::from(ft.dwHighDateTime) << 32 | u64::from(ft.dwLowDateTime)) as i64;
    Some(ticks / 10_000_000 - 11_644_473_600)
}

/// Local time of this PC (as if it were UTC) → real UTC.
pub fn local_to_utc(local: i64) -> i64 {
    (|| {
        let st = st_from_seconds(local)?;
        let mut utc = SYSTEMTIME::default();
        unsafe { TzSpecificLocalTimeToSystemTime(None, &st, &mut utc) }.ok()?;
        seconds_from_st(&utc)
    })()
    .unwrap_or(local)
}

/// UTC → local time of this PC (as if it were UTC), to show it.
pub fn utc_to_local(utc: i64) -> i64 {
    (|| {
        let st = st_from_seconds(utc)?;
        let mut local = SYSTEMTIME::default();
        unsafe { SystemTimeToTzSpecificLocalTime(None, &st, &mut local) }.ok()?;
        seconds_from_st(&local)
    })()
    .unwrap_or(utc)
}

/// "Now · until 10:45", "Today 9:00–9:15", "Tomorrow 11:00", "Wed 16:30".
pub fn when_label(e: &Event, now: i64) -> String {
    if e.start <= now {
        return tf!("Now, until {}", clock(e.end));
    }
    let day = |t: i64| utc_to_local(t).div_euclid(86_400);
    let range = format!("{}–{}", clock(e.start), clock(e.end));
    match day(e.start) - day(now) {
        0 => tf!("Today {range}"),
        1 => tf!("Tomorrow {range}"),
        _ => {
            const DAYS: [&str; 7] = [n!("Mon"), n!("Tue"), n!("Wed"), n!("Thu"), n!("Fri"), n!("Sat"), n!("Sun")];
            format!("{} {range}", kyse_core::i18n::tr(DAYS[weekday(day(e.start)) as usize]))
        }
    }
}

/// "16:30" if it is today; otherwise, "Wed 16:30".
pub fn day_clock(utc: i64, now: i64) -> String {
    let day = |t: i64| utc_to_local(t).div_euclid(86_400);
    if day(utc) == day(now) {
        return clock(utc);
    }
    const DAYS: [&str; 7] = [n!("Mon"), n!("Tue"), n!("Wed"), n!("Thu"), n!("Fri"), n!("Sat"), n!("Sun")];
    format!("{} {}", kyse_core::i18n::tr(DAYS[weekday(day(utc)) as usize]), clock(utc))
}

/// "2025-02-01T16:00:00.123Z" or with a zone ("+01:00") → UTC seconds.
pub fn parse_iso(text: &str) -> Option<i64> {
    let number = |a: usize, b: usize| text.get(a..b)?.parse::<i64>().ok();
    let (y, m, d) = (number(0, 4)?, number(5, 7)? as u32, number(8, 10)? as u32);
    let (hour, minute, second) = (number(11, 13)?, number(14, 16)?, number(17, 19)?);
    if !(1..=12).contains(&m) || !(1..=days_in_month(y, m)).contains(&d) || hour > 23 || minute > 59 || second > 60 {
        return None;
    }
    let zone = text.get(19..)?.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match zone {
        "" | "Z" | "z" => 0,
        _ => {
            let sign = if zone.starts_with('-') { -1 } else { 1 };
            let digits: String = zone.chars().filter(char::is_ascii_digit).collect();
            sign * (digits.get(0..2)?.parse::<i64>().ok()? * 3600 + digits.get(2..4)?.parse::<i64>().ok()? * 60)
        }
    };
    Some(days_from_civil(y, m, d) * 86_400 + hour * 3600 + minute * 60 + second - offset)
}

/// "10:30" in local time.
pub fn clock(utc: i64) -> String {
    let local = utc_to_local(utc).rem_euclid(86_400);
    format!("{:02}:{:02}", local / 3600, local % 3600 / 60)
}

// ---------------------------------------------------------------------------
// iCal

/// An iCal date: value, whether it is only a day, and its frame.
fn parse_time<'a>(params: &str, value: &str, zones: &'a [Zone]) -> Option<(Wall, bool, Frame<'a>)> {
    let value = value.trim();
    let date = value.get(0..8)?;
    let (y, m, d) = (date.get(0..4)?.parse().ok()?, date.get(4..6)?.parse().ok()?, date.get(6..8)?.parse().ok()?);
    let days = days_from_civil(y, m, d);
    if value.len() == 8 || params.contains("VALUE=DATE") && !value.contains('T') {
        return Some((Wall { days, secs: 0 }, true, Frame::Local));
    }
    let time = value.get(9..15)?;
    let (h, mi, s): (i64, i64, i64) = (time.get(0..2)?.parse().ok()?, time.get(2..4)?.parse().ok()?, time.get(4..6)?.parse().ok()?);
    let zone = params.split(';').find_map(|p| p.strip_prefix("TZID=")).map(|id| id.trim_matches('"'));
    let frame = match zone.and_then(|id| zones.iter().find(|z| z.id == id)) {
        _ if value.ends_with('Z') => Frame::Utc,
        Some(zone) => Frame::Zone(zone),
        None => Frame::Local,
    };
    Some((Wall { days, secs: h * 3600 + mi * 60 + s }, false, frame))
}

/// "PT1H30M", "P1D" → seconds.
fn parse_duration(v: &str) -> Option<i64> {
    let v = v.trim().trim_start_matches('+');
    let v = v.strip_prefix('P')?;
    let (mut total, mut num, mut in_time) = (0i64, String::new(), false);
    for c in v.chars() {
        match c {
            'T' => in_time = true,
            '0'..='9' => num.push(c),
            unit => {
                let n: i64 = num.parse().ok()?;
                num.clear();
                total += n * match (unit, in_time) {
                    ('W', _) => 7 * 86_400,
                    ('D', _) => 86_400,
                    ('H', true) => 3600,
                    ('M', true) => 60,
                    ('S', true) => 1,
                    _ => return None,
                };
            }
        }
    }
    Some(total)
}

fn unescape_text(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n' | 'N') => out.push(' '),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out.trim().to_string()
}

#[derive(Default, Clone)]
struct Raw<'a> {
    uid: String,
    summary: String,
    start: Option<(Wall, bool, Frame<'a>)>,
    end: Option<(Wall, bool, Frame<'a>)>,
    duration: Option<i64>,
    rrule: Option<String>,
    exdates: Vec<i64>,
    recurrence_id: Option<i64>,
    cancelled: bool,
}

/// The meetings (without the all-day ones) between `now - 1 day` and
/// `now + 2 days`.
pub fn parse(ics: &str, now: i64) -> Vec<Event> {
    // Long lines continue on the next one if it starts with a space.
    let mut lines: Vec<String> = Vec::new();
    for raw in ics.lines() {
        if let Some(rest) = raw.strip_prefix(' ').or_else(|| raw.strip_prefix('\t')) {
            if let Some(last) = lines.last_mut() {
                last.push_str(rest);
                continue;
            }
        }
        lines.push(raw.trim_end_matches('\r').to_string());
    }
    let zones = zones(&lines);
    let mut raws = Vec::new();
    let mut current: Option<Raw> = None;
    let mut depth = 0; // VALARM and the like inside a VEVENT
    for line in &lines {
        match line.as_str() {
            "BEGIN:VEVENT" => {
                current = Some(Raw::default());
                depth = 0;
                continue;
            }
            "END:VEVENT" => {
                raws.extend(current.take());
                continue;
            }
            _ => {}
        }
        let Some(ev) = current.as_mut() else { continue };
        if line.starts_with("BEGIN:") {
            depth += 1;
            continue;
        }
        if line.starts_with("END:") {
            depth -= 1;
            continue;
        }
        if depth > 0 {
            continue;
        }
        let Some((key, value)) = line.split_once(':') else { continue };
        let (name, params) = key.split_once(';').unwrap_or((key, ""));
        match name.to_ascii_uppercase().as_str() {
            "UID" => ev.uid = value.to_string(),
            "SUMMARY" => ev.summary = unescape_text(value),
            "DTSTART" => ev.start = parse_time(params, value, &zones),
            "DTEND" => ev.end = parse_time(params, value, &zones),
            "DURATION" => ev.duration = parse_duration(value),
            "RRULE" => ev.rrule = Some(value.to_string()),
            "STATUS" => ev.cancelled = value.trim().eq_ignore_ascii_case("CANCELLED"),
            "EXDATE" => {
                for v in value.split(',') {
                    if let Some((w, _, frame)) = parse_time(params, v, &zones) {
                        ev.exdates.push(to_utc(w, frame));
                    }
                }
            }
            "RECURRENCE-ID" => ev.recurrence_id = parse_time(params, value, &zones).map(|(w, _, f)| to_utc(w, f)),
            _ => {}
        }
    }
    // Repeats changed by hand replace the original one on that date.
    let moved: HashSet<(String, i64)> = raws.iter().filter_map(|r| Some((r.uid.clone(), r.recurrence_id?))).collect();
    let (from, to) = (now - WINDOW_BEFORE, now + WINDOW_AFTER);
    let mut events = Vec::new();
    for r in &raws {
        let Some((start, all_day, frame)) = r.start else { continue };
        if all_day || r.cancelled {
            continue;
        }
        let length = match (r.end, r.duration) {
            (Some((end, _, end_frame)), _) => (to_utc(end, end_frame) - to_utc(start, frame)).max(0),
            (None, Some(d)) => d,
            _ => 0,
        };
        let title = if r.summary.is_empty() { t!("Meeting").to_string() } else { r.summary.clone() };
        let mut push = |s: i64| {
            if s + length >= from && s <= to && !r.exdates.contains(&s) && (r.recurrence_id.is_some() || !moved.contains(&(r.uid.clone(), s))) {
                events.push(Event { title: title.clone(), start: s, end: s + length.max(60) });
            }
        };
        match (&r.rrule, r.recurrence_id) {
            (Some(rule), None) => expand(rule, start, frame, to, &mut push),
            _ => push(to_utc(start, frame)),
        }
    }
    events.sort_by_key(|e| e.start);
    events.dedup();
    events
}

/// Goes through the repeats of `rule` from `start` to `to` (UTC).
fn expand(rule: &str, start: Wall, frame: Frame, to: i64, push: &mut impl FnMut(i64)) {
    let mut freq = "";
    let (mut interval, mut count, mut until) = (1i64, None::<usize>, None::<i64>);
    let mut byday: Vec<(i32, u32)> = Vec::new();
    let mut bymonthday: Vec<i32> = Vec::new();
    let mut bymonth: Vec<u32> = Vec::new();
    let mut setpos: Vec<i32> = Vec::new();
    let mut week_start = 0;
    for part in rule.split(';') {
        let Some((k, v)) = part.split_once('=') else { continue };
        match k.to_ascii_uppercase().as_str() {
            "FREQ" => freq = v,
            "INTERVAL" => interval = v.parse().unwrap_or(1).max(1),
            "COUNT" => count = v.parse().ok(),
            "UNTIL" => until = parse_time("", v, &[]).map(|(w, all_day, f)| if all_day { to_utc(w, f) + 86_399 } else { to_utc(w, f) }),
            "BYDAY" => {
                byday = v.split(',').filter_map(parse_byday).collect();
            }
            "BYSETPOS" => setpos = v.split(',').filter_map(|p| p.parse().ok()).collect(),
            "WKST" => week_start = parse_byday(v).map_or(0, |(_, d)| d),
            "BYMONTH" => bymonth = v.split(',').filter_map(|m| m.parse().ok()).filter(|m| (1..=12).contains(m)).collect(),
            "BYMONTHDAY" => bymonthday = v.split(',').filter_map(|d| d.parse().ok()).collect(),
            _ => {}
        }
    }
    let limit = until.unwrap_or(i64::MAX).min(to);
    let mut emitted = 0usize;
    let mut emit = |days: i64| -> bool {
        let s = to_utc(Wall { days, secs: start.secs }, frame);
        if s > limit || count.is_some_and(|c| emitted >= c) {
            return false;
        }
        if days >= start.days {
            emitted += 1;
            push(s);
        }
        true
    };
    let (y0, m0, d0) = civil_from_days(start.days);
    // The days of a month the rule falls on.
    let in_month = |y: i64, m: u32| -> Vec<i64> {
        let first = days_from_civil(y, m, 1);
        let len = days_in_month(y, m);
        let mut days: Vec<i64> = Vec::new();
        for &(n, wd) in &byday {
            // "2TU" = second Tuesday; "-1FR" = last Friday.
            match n {
                0 => days.extend((0..i64::from(len)).map(|i| first + i).filter(|&d| weekday(d) == wd)),
                n => days.extend(nth_weekday(y, m, n, wd)),
            }
        }
        for &md in &bymonthday {
            let d = if md > 0 { md as u32 } else { (len as i32 + md + 1).max(1) as u32 };
            if d <= len {
                days.push(first + i64::from(d) - 1);
            }
        }
        if byday.is_empty() && bymonthday.is_empty() && d0 <= len {
            days.push(first + i64::from(d0) - 1);
        }
        days.sort_unstable();
        // Outlook writes "the second Tuesday" as Tuesdays, position 2.
        if !setpos.is_empty() {
            let place = |p: i32| if p > 0 { Some(p as usize - 1) } else { days.len().checked_sub(p.unsigned_abs() as usize) };
            let mut picked: Vec<i64> = setpos.iter().filter_map(|&p| days.get(place(p)?).copied()).collect();
            picked.sort_unstable();
            days = picked;
        }
        days
    };
    for step in 0..MAX_STEPS as i64 {
        let more = match freq {
            "DAILY" => {
                let day = start.days + step * interval;
                // "Every weekday" is also written like this.
                if byday.is_empty() || byday.iter().any(|&(_, d)| d == weekday(day)) { emit(day) } else { day <= limit / 86_400 + 1 }
            }
            "WEEKLY" => {
                // With alternate weeks it matters whether they start on Monday or Sunday.
                let place = |d: u32| i64::from((d + 7 - week_start) % 7);
                let week = start.days - place(weekday(start.days)) + step * interval * 7;
                let mut days: Vec<i64> = if byday.is_empty() {
                    vec![week + place(weekday(start.days))]
                } else {
                    byday.iter().map(|&(_, d)| week + place(d)).collect()
                };
                days.sort_unstable();
                days.into_iter().all(&mut emit)
            }
            "MONTHLY" => {
                let months = i64::from(m0) - 1 + step * interval;
                let (y, m) = (y0 + months.div_euclid(12), (months.rem_euclid(12) + 1) as u32);
                // A month without a valid day (February 31) doesn't end the series.
                let due = bymonth.is_empty() || bymonth.contains(&m);
                let days = if due { in_month(y, m) } else { Vec::new() };
                days.into_iter().all(&mut emit) && days_from_civil(y, m, 1) <= limit / 86_400 + 1
            }
            "YEARLY" => {
                let y = y0 + step * interval;
                // "The last Friday of November" also says the month and the day.
                let months = if bymonth.is_empty() { vec![m0] } else { bymonth.clone() };
                let mut days: Vec<i64> = months.into_iter().flat_map(|m| in_month(y, m)).collect();
                days.sort_unstable();
                days.into_iter().all(&mut emit) && days_from_civil(y, 1, 1) <= limit / 86_400 + 1
            }
            _ => {
                emit(start.days);
                false
            }
        };
        if !more {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i64, m: u32, d: u32, h: i64, mi: i64) -> i64 {
        days_from_civil(y, m, d) * 86_400 + h * 3600 + mi * 60
    }

    #[test]
    fn dates_round_trip() {
        for days in [-1000, 0, 19_000, 20_807] {
            let (y, m, d) = civil_from_days(days);
            assert_eq!(days_from_civil(y, m, d), days);
        }
        assert_eq!(weekday(days_from_civil(2026, 12, 21)), 0, "21/12/2026 is a Monday");
        assert_eq!(parse_iso("2025-02-01T16:00:00Z"), Some(1_738_425_600));
        assert_eq!(parse_iso("2025-02-01T17:00:00.250+01:00"), Some(1_738_425_600));
        assert_eq!(parse_iso("2025-13-01T16:00:00Z"), None);
        assert_eq!(parse_iso("tomorrow"), None);
        assert_eq!(parse_duration("PT1H30M"), Some(5400));
    }

    #[test]
    fn reads_single_weekly_and_cancelled_events() {
        let now = utc(2026, 12, 21, 9, 0);
        let ics = "BEGIN:VCALENDAR\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Daily\\, team\r\nDTSTART:20261201T093000Z\r\nDTEND:20261201T094500Z\r\nRRULE:FREQ=WEEKLY;BYDAY=MO,WE\r\nEXDATE:20261223T093000Z\r\nBEGIN:VALARM\r\nSUMMARY:no\r\nEND:VALARM\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:b\r\nSUMMARY:Canceled\r\nSTATUS:CANCELLED\r\nDTSTART:20261221T100000Z\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:c\r\nSUMMARY:One on\r\n  one\r\nDTSTART:20261221T150000Z\r\nDURATION:PT30M\r\nEND:VEVENT\r\n\
BEGIN:VEVENT\r\nUID:d\r\nSUMMARY:Vacaciones\r\nDTSTART;VALUE=DATE:20261221\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";
        let events = parse(ics, now);
        let titles: Vec<_> = events.iter().map(|e| (e.title.as_str(), e.start)).collect();
        assert_eq!(
            titles,
            [("Daily, team", utc(2026, 12, 21, 9, 30)), ("One on one", utc(2026, 12, 21, 15, 0))],
            "Wednesday 23 is excluded, the canceled and the all-day ones aren't shown"
        );
        assert_eq!(events[0].end - events[0].start, 15 * 60);

        let mut cal = Calendar::default();
        *cal.events.lock().unwrap() = events;
        assert_eq!(cal.upcoming(now), Some(Upcoming::Soon { title: "Daily, team".into(), start: utc(2026, 12, 21, 9, 30), minutes: 30 }));
        assert!(matches!(cal.upcoming(utc(2026, 12, 21, 9, 35)), Some(Upcoming::Now { .. })));
        assert_eq!(cal.reminders(utc(2026, 12, 21, 9, 26), 5), ["Daily, team in 4 min"]);
        assert!(cal.reminders(utc(2026, 12, 21, 9, 27), 5).is_empty(), "only once");
        assert_eq!(cal.reminders(utc(2026, 12, 21, 9, 30), 5), ["Starts: Daily, team"]);
    }

    #[test]
    fn monthly_rules_and_moved_instances() {
        let now = utc(2027, 1, 12, 8, 0);
        let ics = "BEGIN:VEVENT\nUID:m\nSUMMARY:Review\nDTSTART:20261110T100000Z\nDTEND:20261110T110000Z\nRRULE:FREQ=MONTHLY;BYDAY=2TU\nEND:VEVENT\n\
BEGIN:VEVENT\nUID:m\nSUMMARY:Review (moved)\nRECURRENCE-ID:20270112T100000Z\nDTSTART:20270112T120000Z\nDTEND:20270112T130000Z\nEND:VEVENT\n";
        let events = parse(ics, now);
        assert_eq!(events.len(), 1, "{events:?}");
        assert_eq!(events[0].title, "Review (moved)");
        assert_eq!(events[0].start, utc(2027, 1, 12, 12, 0));
    }

    #[test]
    fn hours_from_another_zone_are_converted() {
        let zone = "BEGIN:VTIMEZONE\nTZID:America/New_York\nBEGIN:DAYLIGHT\nTZOFFSETFROM:-0500\nTZOFFSETTO:-0400\nDTSTART:19700308T020000\nRRULE:FREQ=YEARLY;BYMONTH=3;BYDAY=2SU\nEND:DAYLIGHT\n\
BEGIN:STANDARD\nTZOFFSETFROM:-0400\nTZOFFSETTO:-0500\nDTSTART:19701101T020000\nRRULE:FREQ=YEARLY;BYMONTH=11;BYDAY=1SU\nEND:STANDARD\nEND:VTIMEZONE\n";
        let ics = format!("{zone}BEGIN:VEVENT\nUID:z\nSUMMARY:Team\nDTSTART;TZID=America/New_York:20260601T100000\nDTEND;TZID=America/New_York:20260601T103000\nRRULE:FREQ=DAILY;BYDAY=MO,TU,WE,TH,FR\nEND:VEVENT\n");
        // In July they are 4 hours behind UTC; in December, 5.
        let starts = |now: i64| parse(&ics, now).iter().map(|e| e.start).collect::<Vec<_>>();
        assert_eq!(starts(utc(2026, 7, 2, 9, 0)), [utc(2026, 7, 1, 14, 0), utc(2026, 7, 2, 14, 0), utc(2026, 7, 3, 14, 0)]);
        // There is none on Saturday and Sunday.
        assert_eq!(starts(utc(2026, 12, 18, 20, 0)), [utc(2026, 12, 18, 15, 0)]);
        // The weekend of the change (March 8, 2026 and November 1).
        let lines: Vec<String> = zone.lines().map(str::to_string).collect();
        let zones = zones(&lines);
        let at = |m, d, h: i64| zones[0].offset(Wall { days: days_from_civil(2026, m, d), secs: h * 3600 }) / 3600;
        assert_eq!([at(1, 5, 0), at(3, 8, 1), at(3, 8, 3), at(10, 31, 12), at(11, 1, 3)], [-5, -5, -4, -4, -5]);
        // A zone without clock changes, and a rule that already expired.
        let fixed = Zone { id: String::new(), rules: vec![Change { start: parse_time("", "19700101T000000", &[]).map(|t| t.0), before: -10_800, after: -10_800, ..Default::default() }] };
        assert_eq!(fixed.offset(Wall { days: 20_000, secs: 0 }), -10_800);
        let mut old = zones[0].clone();
        old.rules[0].until = Some(utc(2006, 4, 2, 7, 0));
        old.rules[1].until = Some(utc(2006, 11, 5, 6, 0));
        assert_eq!(old.offset(Wall { days: days_from_civil(2026, 7, 1), secs: 0 }), -18_000);
        assert_eq!(parse_offset("+0530"), Some(19_800));
        assert_eq!(parse_offset("x"), None);
    }

    #[test]
    fn outlook_writes_its_rules_another_way() {
        let starts = |rule: &str, now: i64| {
            let ics = format!("BEGIN:VEVENT\nUID:o\nDTSTART:20260106T100000Z\nDTEND:20260106T110000Z\nRRULE:{rule}\nEND:VEVENT\n");
            parse(&ics, now).iter().map(|e| e.start).collect::<Vec<_>>()
        };
        // The second Tuesday and the last weekday of the month.
        assert_eq!(starts("FREQ=MONTHLY;BYDAY=TU;BYSETPOS=2", utc(2026, 12, 8, 8, 0)), [utc(2026, 12, 8, 10, 0)]);
        assert_eq!(starts("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", utc(2026, 5, 29, 8, 0)), [utc(2026, 5, 29, 10, 0)]);
        // Once a year: the fourth Thursday and the last Friday of November.
        assert_eq!(starts("FREQ=YEARLY;BYMONTH=11;BYDAY=4TH", utc(2026, 11, 26, 8, 0)), [utc(2026, 11, 26, 10, 0)]);
        assert_eq!(starts("FREQ=YEARLY;BYDAY=FR;BYSETPOS=-1;BYMONTH=11", utc(2027, 11, 26, 8, 0)), [utc(2027, 11, 26, 10, 0)]);
        assert_eq!(starts("FREQ=YEARLY", utc(2027, 1, 6, 8, 0)), [utc(2027, 1, 6, 10, 0)]);
        // Alternate Sundays from Tuesday the 6th: with the week starting on Sunday, the
        // 18th; on Monday, the 11th.
        assert_eq!(starts("FREQ=WEEKLY;INTERVAL=2;WKST=SU;BYDAY=SU,TU", utc(2026, 1, 11, 8, 0)), []);
        assert_eq!(starts("FREQ=WEEKLY;INTERVAL=2;BYDAY=SU,TU", utc(2026, 1, 11, 8, 0)), [utc(2026, 1, 11, 10, 0)]);
    }
}
