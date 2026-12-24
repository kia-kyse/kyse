//! What the launcher finds besides Kyse's features: the Start menu apps, files
//! and the result of a sum.
//!
//! Files are found by Everything if it is open (through its `WM_COPYDATA` IPC)
//! and, if not, by the Windows index. All on one thread: a new search arrives
//! with each key and only the last one counts.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use kyse_core::convert;
use kyse_core::reminders::When;
use kyse_ui::{glyph, PickerItem, StartApp, Thumb};
use windows::core::{w, BSTR, GUID, HSTRING, PCWSTR, VARIANT};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CLSIDFromProgID, CoCreateInstance, CoInitializeEx, IDispatch, CLSCTX_ALL, COINIT_APARTMENTTHREADED, DISPATCH_FLAGS,
    DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, MsgWaitForMultipleObjects, PeekMessageW, RegisterClassW,
    SendMessageTimeoutW, HWND_MESSAGE, MSG, PM_REMOVE, QS_ALLINPUT, SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_COPYDATA, WNDCLASSW,
};

use super::rates::Rates;
use super::{calendar, world_clock};

/// How many apps and files are shown.
const MAX_APPS: usize = 6;
const MAX_FILES: usize = 8;
/// Files wait for typing to stop for a moment.
const PAUSE: Duration = Duration::from_millis(110);
/// The list of apps is read again after this time.
const APPS_FRESH: Duration = Duration::from_secs(120);
/// If the Windows index doesn't answer, it is tried again after this time.
const INDEX_RETRY: Duration = Duration::from_secs(60);
/// With nobody typing for this long, the icons and the apps are let go.
const KEEP: Duration = Duration::from_secs(60);
/// Side of the icons, in pixels.
const ICON: u32 = 48;

/// What is searched.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub text: String,
    pub apps: bool,
    pub files: bool,
    pub math: bool,
    /// Convert currencies (uses the internet).
    pub money: bool,
    /// Offer a reminder with what was typed.
    pub remind: bool,
}

/// What happens when a result is chosen.
#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    /// An app or a file: it is opened.
    Open(String),
    /// A sum: it is copied.
    Copy(String),
    /// Save a reminder.
    Remind(When, String),
}

pub struct Found {
    pub items: Vec<PickerItem>,
    /// By the `id` of each row.
    pub hits: Vec<Hit>,
}

/// `send` hands over what was found; `false` if there is no one left to receive
/// it.
pub fn spawn(rx: Receiver<Query>, send: impl Fn(Found) -> bool + Send + 'static) {
    let _ = std::thread::Builder::new().name("search".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut finder = Finder { home: home_currency(), ..Default::default() };
        let mut next = rx.recv().ok();
        while let Some(query) = next.take() {
            let newest = rx.try_iter().last();
            if newest.is_some() {
                next = newest;
                continue;
            }
            let mut list = finder.quick(&query);
            if !send(finder.found(&list)) {
                return;
            }
            let rates = query.money && convert::money(&query.text, &finder.home).is_some() && finder.rates.outdated();
            if rates {
                match rx.recv_timeout(PAUSE) {
                    Ok(newer) => {
                        next = Some(newer);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                finder.rates.refresh();
                list = finder.quick(&query);
                if !send(finder.found(&list)) {
                    return;
                }
            }
            if query.files && query.text.trim().chars().count() >= 2 {
                match rx.recv_timeout(PAUSE) {
                    Ok(newer) => {
                        next = Some(newer);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                list.extend(finder.files(&query.text));
                if !send(finder.found(&list)) {
                    return;
                }
            }
            next = match rx.recv_timeout(KEEP) {
                Err(RecvTimeoutError::Timeout) => {
                    finder.rest();
                    rx.recv().ok()
                }
                newer => newer.ok(),
            };
        }
    });
}

/// A result before it gets an icon.
struct Candidate {
    icon: char,
    title: String,
    sub: String,
    rank: i8,
    loose: bool,
    hit: Hit,
}

#[derive(Default)]
struct Finder {
    /// The local currency, according to Windows (`"ARS"`).
    home: String,
    rates: Rates,
    apps: Vec<StartApp>,
    apps_read: Option<Instant>,
    icons: HashMap<String, Option<Thumb>>,
    index: Option<IDispatch>,
    /// When the index failed: it is slow to start after the PC is turned on.
    index_failed: Option<Instant>,
}

/// An answer: Enter copies it.
fn answer(icon: char, title: String, sub: String) -> Candidate {
    Candidate { icon, hit: Hit::Copy(title.clone()), title, sub, rank: -3, loose: true }
}

/// "15 km in miles": what is copied is the result.
fn conversion(text: &str) -> Option<Candidate> {
    let (asked, result) = convert::units(text)?;
    Some(answer(glyph::RULER, result, tf!("{asked}. Enter copies it")))
}

/// The time somewhere else ("time in Tokyo") or the time here when it is
/// another there ("15 h in Madrid").
fn time_in(asked: &convert::Clock, now: i64) -> Option<Candidate> {
    let place = kyse_core::i18n::tr(asked.place);
    let show = |local: i64| format!("{:02}:{:02}", local.rem_euclid(86_400) / 3600, local.rem_euclid(3600) / 60);
    // The day may be another: it says so.
    let day = |there: i64, here: i64| match there.div_euclid(86_400) - here.div_euclid(86_400) {
        d if d > 0 => t!(", tomorrow"),
        d if d < 0 => t!(", yesterday"),
        _ => "",
    };
    let here = calendar::utc_to_local(now);
    Some(match asked.minutes {
        None => {
            let there = world_clock::there(asked.zone, now)?;
            answer(glyph::TIMER, show(there), tf!("Now in {place}{}", day(there, here)))
        }
        Some(minutes) => {
            let local = calendar::utc_to_local(world_clock::when(asked.zone, minutes, now)?);
            let there = show(i64::from(minutes) * 60);
            answer(glyph::TIMER, show(local), tf!("Here, when it is {there} in {place}{}", day(local, here)))
        }
    })
}

/// The currency of the country set in Windows.
fn home_currency() -> String {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SINTLSYMBOL};
    let mut buf = [0u16; 16];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SINTLSYMBOL, Some(&mut buf)) }.max(1) as usize;
    let code: String = String::from_utf16_lossy(&buf[..n - 1]).chars().take(3).collect();
    if code.len() == 3 { code } else { "USD".into() }
}

impl Finder {
    /// The launcher closed a while ago: hundreds of icons don't stay for the next
    /// time.
    fn rest(&mut self) {
        self.icons = HashMap::new();
        self.apps = Vec::new();
        self.apps_read = None;
    }

    /// What is immediate: sums, conversions, reminders and apps.
    fn quick(&mut self, query: &Query) -> Vec<Candidate> {
        let mut list = Vec::new();
        if query.math {
            if let Some(result) = kyse_core::text_actions::calc(&query.text) {
                let asked = query.text.trim().trim_end_matches('=').trim();
                list.push(answer(glyph::CALCULATOR, result, tf!("{asked}. Enter copies it")));
            }
        }
        if query.math {
            list.extend(conversion(&query.text));
            list.extend(convert::place(&query.text).and_then(|asked| time_in(&asked, calendar::now_utc())));
        }
        if query.money {
            if let Some(money) = convert::money(&query.text, &self.home) {
                if let Some(result) = self.rates.known(&money) {
                    let title = format!("{} {}", convert::pretty(cents(result)), money.to);
                    let sub = tf!("{} {}, from exchangerate-api.com. Enter copies it", convert::pretty(money.amount), money.from);
                    list.push(answer(glyph::SWITCH_APPS, title, sub));
                }
            }
        }
        if query.remind {
            if let Some((when, what)) = kyse_core::reminders::parse(&query.text) {
                let now = calendar::now_utc();
                list.push(Candidate {
                    icon: glyph::BELL,
                    title: tf!("Remind me: {what}"),
                    sub: calendar::day_clock(super::reminders::due(when, now), now),
                    rank: -3,
                    loose: true,
                    hit: Hit::Remind(when, what),
                });
            }
        }
        if query.apps {
            if self.apps_read.is_none_or(|at| at.elapsed() > APPS_FRESH) {
                self.apps = kyse_ui::start_apps();
                self.apps_read = Some(Instant::now());
            }
            let words = words(&query.text);
            let mut apps: Vec<(u8, &StartApp)> = self.apps.iter().filter_map(|a| Some((closeness(&a.key, &words)?, a))).collect();
            apps.sort_by_key(|(near, a)| (*near, a.key.len()));
            list.extend(apps.into_iter().take(MAX_APPS).map(|(near, a)| Candidate {
                icon: glyph::APP,
                title: a.name.clone(),
                sub: t!("App").to_string(),
                rank: if near < 2 { -1 } else { 1 },
                loose: false,
                hit: Hit::Open(a.path.clone()),
            }));
        }
        list
    }

    fn files(&mut self, text: &str) -> Vec<Candidate> {
        let paths = match everything(text) {
            Some(paths) => paths,
            None => self.windows_index(text),
        };
        paths
            .into_iter()
            .filter_map(|path| {
                let p = std::path::Path::new(&path);
                Some(Candidate {
                    icon: glyph::DOCUMENT,
                    title: p.file_name()?.to_string_lossy().into_owned(),
                    sub: p.parent().map(|d| d.display().to_string()).unwrap_or_default(),
                    rank: 2,
                    loose: false,
                    hit: Hit::Open(path),
                })
            })
            .collect()
    }

    fn found(&mut self, list: &[Candidate]) -> Found {
        if self.icons.len() > 400 {
            self.icons.clear();
        }
        let items = list
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let thumb = match &c.hit {
                    Hit::Open(path) => self.icons.entry(path.clone()).or_insert_with(|| kyse_ui::file_icon(path, ICON)).clone(),
                    Hit::Copy(_) | Hit::Remind(..) => None,
                };
                PickerItem { thumb, rank: c.rank, loose: c.loose, ..PickerItem::new(c.icon, c.title.clone(), c.sub.clone(), i as u64) }
            })
            .collect();
        Found { items, hits: list.iter().map(|c| c.hit.clone()).collect() }
    }

    /// The Windows index, over ADO (`Search.CollatorDSO`).
    fn windows_index(&mut self, text: &str) -> Vec<String> {
        let Some(sql) = index_query(text) else { return Vec::new() };
        if self.index.is_none() && self.index_failed.is_none_or(|at| at.elapsed() > INDEX_RETRY) {
            match open_index() {
                Ok(connection) => self.index = Some(connection),
                Err(err) => {
                    tracing::info!("the Windows index doesn't answer: {err}");
                    self.index_failed = Some(Instant::now());
                }
            }
        }
        let Some(connection) = &self.index else { return Vec::new() };
        match run_index(connection, &sql) {
            Ok(paths) => paths,
            Err(err) => {
                tracing::debug!("Windows index: {err}");
                // Next time, with a new connection.
                self.index = None;
                Vec::new()
            }
        }
    }
}

/// With cents; if it doesn't reach a whole one ("1 ars in usd"), with as many
/// decimals as needed so it doesn't come out as zero.
fn cents(v: f64) -> f64 {
    if v.abs() < 1.0 { v } else { (v * 100.0).round() / 100.0 }
}

fn words(text: &str) -> Vec<String> {
    kyse_ui::fold(text).split_whitespace().map(str::to_string).collect()
}

/// How much a name looks like what was typed: 0 starts the same, 1 some word
/// starts that way, 2 contains it.
fn closeness(key: &str, words: &[String]) -> Option<u8> {
    let first = words.first()?;
    if !words.iter().all(|w| key.contains(w.as_str())) {
        return None;
    }
    Some(if key.starts_with(first.as_str()) {
        0
    } else if words.iter().all(|w| key.split(|c: char| !c.is_alphanumeric()).any(|k| k.starts_with(w.as_str()))) {
        1
    } else {
        2
    })
}

// ---------------------------------------------------------------------------
// Windows index

/// The query for what was typed. Only letters and numbers: no quotes or symbols
/// that change what it asks. It asks for `ItemUrl`: the "display" path has
/// translated names ("C:\\Usuarios") and no `.lnk`, and can't be opened.
fn index_query(text: &str) -> Option<String> {
    let clean: String = text.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let words: Vec<String> = clean.split_whitespace().map(|w| format!("CONTAINS(System.FileName, '\"{w}*\"')")).collect();
    (!words.is_empty()).then(|| {
        format!(
            "SELECT TOP {MAX_FILES} System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND {} ORDER BY System.DateModified DESC",
            words.join(" AND ")
        )
    })
}

/// `file:C:/Users/ana/a b.txt` → `C:\\Users\\ana\\a b.txt` (it isn't encoded).
fn path_of_url(url: &str) -> Option<String> {
    let path = url.strip_prefix("file:")?;
    let path = path.strip_prefix("///").unwrap_or(path);
    (!path.is_empty()).then(|| path.replace('/', "\\"))
}

fn open_index() -> windows::core::Result<IDispatch> {
    unsafe {
        let class = CLSIDFromProgID(w!("ADODB.Connection"))?;
        let connection: IDispatch = CoCreateInstance(&class, None, CLSCTX_ALL)?;
        let source = "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';";
        call(&connection, "Open", DISPATCH_METHOD, &mut [VARIANT::from(source)])?;
        // Don't let a stuck index keep the thread waiting.
        let _ = call(&connection, "CommandTimeout", DISPATCH_PROPERTYPUT, &mut [VARIANT::from(3i32)]);
        Ok(connection)
    }
}

fn run_index(connection: &IDispatch, sql: &str) -> windows::core::Result<Vec<String>> {
    unsafe {
        let result = call(connection, "Execute", DISPATCH_METHOD, &mut [VARIANT::from(sql)])?;
        let records = IDispatch::try_from(&result)?;
        if bool::try_from(&call(&records, "EOF", DISPATCH_PROPERTYGET, &mut [])?)? {
            return Ok(Vec::new());
        }
        // The arguments go backwards: adClipString, rows and separators.
        let mut args = [VARIANT::from("\n"), VARIANT::from("\t"), VARIANT::from(MAX_FILES as i32), VARIANT::from(2i32)];
        let text = BSTR::try_from(&call(&records, "GetString", DISPATCH_METHOD, &mut args)?)?.to_string();
        Ok(text.lines().filter_map(path_of_url).collect())
    }
}

/// Calls a method or property by name (the arguments, backwards).
unsafe fn call(object: &IDispatch, name: &str, kind: DISPATCH_FLAGS, args: &mut [VARIANT]) -> windows::core::Result<VARIANT> {
    let name = HSTRING::from(name);
    let mut id = 0;
    object.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, 0, &mut id)?;
    // DISPID_PROPERTYPUT: setting a property requires naming its argument.
    let mut put = -3;
    let params = DISPPARAMS {
        rgvarg: args.as_mut_ptr(),
        cArgs: args.len() as u32,
        rgdispidNamedArgs: if kind == DISPATCH_PROPERTYPUT { &mut put } else { std::ptr::null_mut() },
        cNamedArgs: u32::from(kind == DISPATCH_PROPERTYPUT),
    };
    let mut result = VARIANT::default();
    object.Invoke(id, &GUID::zeroed(), 0, kind, &params, Some(&mut result), None, None)?;
    Ok(result)
}

// ---------------------------------------------------------------------------
// Everything

/// Asks Everything for a list (Unicode version of its IPC).
const EVERYTHING_QUERY_W: usize = 2;
/// Number it answers with (any).
const REPLY: u32 = 0x4B59;

thread_local! {
    static ANSWER: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// `None` if Everything isn't open or doesn't answer.
fn everything(text: &str) -> Option<Vec<String>> {
    unsafe {
        let target = FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), None).ok()?;
        let class = w!("KyseEverythingReply");
        let wc = WNDCLASSW { lpfnWndProc: Some(on_reply), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, None, None).ok()?;
        let query = everything_query(window.0 as usize as u32, text);
        let data = COPYDATASTRUCT { dwData: EVERYTHING_QUERY_W, cbData: query.len() as u32, lpData: query.as_ptr() as *mut _ };
        ANSWER.with(|a| a.borrow_mut().take());
        let mut taken = 0usize;
        SendMessageTimeoutW(target, WM_COPYDATA, WPARAM(window.0 as usize), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 500, Some(&mut taken));
        let limit = Instant::now() + Duration::from_millis(800);
        let mut answer = None;
        while taken != 0 && Instant::now() < limit {
            answer = ANSWER.with(|a| a.borrow_mut().take());
            if answer.is_some() {
                break;
            }
            MsgWaitForMultipleObjects(None, false, 50, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        let _ = DestroyWindow(window);
        answer
    }
}

/// `EVERYTHING_IPC_QUERYW`: who to answer, with which number, options, from
/// which one, how many, and the text.
fn everything_query(reply_to: u32, text: &str) -> Vec<u8> {
    let mut out: Vec<u8> = [reply_to, REPLY, 0, 0, MAX_FILES as u32].iter().flat_map(|n| n.to_le_bytes()).collect();
    out.extend(text.trim().encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes));
    out
}

/// `EVERYTHING_IPC_LISTW`: seven numbers (the sixth, how many there are) and
/// for each one its flags and where its name and folder start.
fn everything_list(data: &[u8]) -> Vec<String> {
    let number = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let text = |at: usize| -> Option<String> {
        let units: Vec<u16> = data.get(at..)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&u| u != 0).collect();
        Some(String::from_utf16_lossy(&units))
    };
    let count = number(20).unwrap_or(0).min(MAX_FILES);
    (0..count)
        .filter_map(|i| {
            let at = 28 + i * 12;
            let (name, folder) = (text(number(at + 4)?)?, text(number(at + 8)?)?);
            Some(if folder.is_empty() { name } else { format!("{}\\{name}", folder.trim_end_matches('\\')) })
        })
        .collect()
}

unsafe extern "system" fn on_reply(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let data = &*(lparam.0 as *const COPYDATASTRUCT);
        if data.dwData == REPLY as usize && !data.lpData.is_null() {
            let bytes = std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize);
            ANSWER.with(|a| *a.borrow_mut() = Some(everything_list(bytes)));
            return LRESULT(1);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_copies_the_converted_measure() {
        let found = conversion("15 km in miles").unwrap();
        assert!(found.title.ends_with("mi"), "{}", found.title);
        assert!(found.sub.starts_with("15 km"), "{}", found.sub);
        assert!(matches!(found.hit, Hit::Copy(c) if c == found.title));
    }

    #[test]
    fn the_closest_names_go_first() {
        let near = |key: &str, text: &str| closeness(key, &words(text));
        assert_eq!(near("photoshop", "Phot"), Some(0));
        assert_eq!(near("visual studio code", "code"), Some(1));
        assert_eq!(near("photoshop", "shop"), Some(2));
        assert_eq!(near("photoshop", "word"), None);
        assert_eq!(near("photoshop", ""), None);
    }

    #[test]
    fn the_index_query_cannot_be_broken() {
        let sql = index_query("fac'tura\" 2026%").unwrap();
        assert!(sql.contains("'\"fac*\"'") && sql.contains("'\"tura*\"'") && sql.contains("'\"2026*\"'"), "{sql}");
        assert_eq!(index_query("'\"--"), None);
    }

    #[test]
    fn everything_answers_are_read() {
        let mut data: Vec<u8> = [0u32, 2, 2, 0, 0, 2, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        let base = 28 + 24;
        let texts = ["a.txt", "C:\\x", "b.txt", "D:\\"];
        let mut offsets = Vec::new();
        let mut tail = Vec::new();
        for t in texts {
            offsets.push((base + tail.len()) as u32);
            tail.extend(t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        for i in 0..2 {
            for n in [0, offsets[i * 2], offsets[i * 2 + 1]] {
                data.extend(n.to_le_bytes());
            }
        }
        data.extend(tail);
        assert_eq!(everything_list(&data), ["C:\\x\\a.txt", "D:\\b.txt"]);
        assert!(everything_list(&data[..30]).is_empty(), "an answer cut short breaks nothing");
        assert_eq!(everything_query(7, " hello ").len(), 20 + 12);
    }

    /// With the apps and the index on this PC.
    #[test]
    fn finds_what_is_on_this_pc() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        assert!(kyse_ui::start_apps().len() > 5);
        // There may be no index, or it may be off, and then even the simplest thing
        // fails. If it answers, the query has to be valid.
        if let Ok(connection) = open_index() {
            if run_index(&connection, "SELECT TOP 1 System.ItemUrl FROM SystemIndex").is_ok() {
                run_index(&connection, &index_query("a").unwrap()).unwrap();
            }
        }
    }
}
