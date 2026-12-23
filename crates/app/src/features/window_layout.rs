//! Windows back in place: Kyse remembers where each window is with each
//! combination of displays and, on returning to it (connecting a monitor,
//! waking up), puts back the windows Windows moved.
//!
//! Every few seconds it looks at the displays and, if they haven't changed,
//! notes the windows. When they change, it stops noting; if the new ones were
//! already known, it waits for Windows to finish moving everything and puts
//! them back.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::BOOL;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindow, GetWindowLongW, GetWindowPlacement, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId, IsWindow,
    IsWindowVisible, SetWindowPlacement, GWL_EXSTYLE, GW_OWNER, SW_SHOWMAXIMIZED, SW_SHOWMINIMIZED, SW_SHOWMINNOACTIVE,
    SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WPF_ASYNCWINDOWPLACEMENT, WS_EX_TOOLWINDOW,
};

/// How long to wait for the new displays to settle.
const SETTLE: Duration = Duration::from_secs(3);
/// How often the windows are noted.
const CAPTURE_EVERY: Duration = Duration::from_secs(5);

#[derive(Clone, Copy)]
struct Saved {
    hwnd: isize,
    pid: u32,
    placement: WINDOWPLACEMENT,
}

pub struct Layouts {
    /// Windows with each combination of displays (kept up to date).
    known: HashMap<String, Vec<Saved>>,
    /// How they were right before leaving each combination: what is put back.
    frozen: HashMap<String, Vec<Saved>>,
    current: String,
    /// The displays changed at this moment and nothing has been put back yet.
    changed_at: Option<Instant>,
    last_capture: Option<Instant>,
}

impl Default for Layouts {
    fn default() -> Self {
        Self { known: HashMap::new(), frozen: HashMap::new(), current: screens_key(), changed_at: None, last_capture: None }
    }
}

impl Layouts {
    /// Every second. With `auto`, puts windows back on returning to known displays;
    /// returns how many windows it moved.
    pub fn tick(&mut self, auto: bool) -> Option<usize> {
        let key = screens_key();
        if key != self.current {
            tracing::info!("pantallas: {} → {key}", self.current);
            if let Some(windows) = self.known.get(&self.current) {
                self.frozen.insert(self.current.clone(), windows.clone());
            }
            self.current = key;
            self.changed_at = Some(Instant::now());
            return None;
        }
        if let Some(at) = self.changed_at {
            if at.elapsed() < SETTLE {
                return None;
            }
            self.changed_at = None;
            self.last_capture = Some(Instant::now());
            if !auto {
                return None;
            }
            let moved = self.restore();
            return (moved > 0).then_some(moved);
        }
        if self.last_capture.is_none_or(|t| t.elapsed() >= CAPTURE_EVERY) {
            self.last_capture = Some(Instant::now());
            self.known.insert(self.current.clone(), windows());
        }
        None
    }

    /// Puts the windows back as they were with these displays before the last
    /// change. `None` if nothing was noted.
    pub fn restore_now(&mut self) -> Option<usize> {
        self.frozen.contains_key(&self.current).then(|| {
            let moved = self.restore();
            self.last_capture = None;
            moved
        })
    }

    fn restore(&self) -> usize {
        let Some(saved) = self.frozen.get(&self.current) else { return 0 };
        let mut moved = 0;
        for s in saved {
            let hwnd = HWND(s.hwnd as *mut _);
            if unsafe { !IsWindow(hwnd).as_bool() } || pid_of(hwnd) != s.pid {
                continue;
            }
            let Some(now) = placement(hwnd) else { continue };
            if same_place(&now, &s.placement) {
                continue;
            }
            let mut p = s.placement;
            // Without waiting for it: a hung app must not hang Kyse.
            p.flags |= WPF_ASYNCWINDOWPLACEMENT;
            // Without activating: it doesn't change which window has the focus.
            p.showCmd = match p.showCmd as i32 {
                x if x == SW_SHOWMAXIMIZED.0 => SW_SHOWMAXIMIZED.0 as u32,
                x if x == SW_SHOWMINIMIZED.0 || x == SW_SHOWMINNOACTIVE.0 => SW_SHOWMINNOACTIVE.0 as u32,
                _ => SW_SHOWNOACTIVATE.0 as u32,
            };
            if unsafe { SetWindowPlacement(hwnd, &p) }.is_ok() {
                moved += 1;
            }
        }
        moved
    }
}

// ---------------------------------------------------------------------------
// Layouts with a name ("Work", "Home"): they are saved in a file and each
// window is recognized by its program (and its title, if it matches).

#[derive(Debug, Clone, PartialEq)]
pub struct Named {
    pub name: String,
    windows: Vec<NamedWindow>,
}

#[derive(Debug, Clone, PartialEq)]
struct NamedWindow {
    exe: String,
    title: String,
    show: u32,
    rect: RECT,
}

impl Named {
    pub fn len(&self) -> usize {
        self.windows.len()
    }

    /// Different programs it has, to show them ("Code, Edge, Spotify").
    pub fn apps(&self) -> String {
        let mut names: Vec<String> = Vec::new();
        for w in &self.windows {
            let stem = std::path::Path::new(&w.exe).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let pretty = super::quit_app::pretty_name(&stem);
            if !names.contains(&pretty) {
                names.push(pretty);
            }
        }
        names.join(", ")
    }

    /// How the windows are now.
    pub fn capture(name: &str) -> Self {
        let windows = windows()
            .into_iter()
            .filter_map(|w| {
                let hwnd = HWND(w.hwnd as *mut _);
                Some(NamedWindow { exe: exe_path(w.pid)?, title: title_of(hwnd), show: w.placement.showCmd, rect: w.placement.rcNormalPosition })
            })
            .collect();
        Self { name: name.trim().to_string(), windows }
    }

    /// Places the open windows; returns how many it moved and how many it didn't
    /// find (closed programs).
    pub fn apply(&self) -> (usize, usize) {
        let open: Vec<(HWND, String, String)> = windows()
            .into_iter()
            .filter_map(|w| {
                let hwnd = HWND(w.hwnd as *mut _);
                Some((hwnd, exe_path(w.pid)?, title_of(hwnd)))
            })
            .collect();
        let targets: Vec<(String, String)> = self.windows.iter().map(|w| (w.exe.clone(), w.title.clone())).collect();
        let pairs = match_windows(&targets, &open.iter().map(|(_, e, t)| (e.clone(), t.clone())).collect::<Vec<_>>());
        let (mut moved, mut missing) = (0, 0);
        for (saved, found) in self.windows.iter().zip(pairs) {
            let Some(index) = found else {
                missing += 1;
                continue;
            };
            let hwnd = open[index].0;
            let Some(mut p) = placement(hwnd) else { continue };
            p.rcNormalPosition = saved.rect;
            p.flags |= WPF_ASYNCWINDOWPLACEMENT;
            p.showCmd = match saved.show as i32 {
                x if x == SW_SHOWMAXIMIZED.0 => SW_SHOWMAXIMIZED.0 as u32,
                x if x == SW_SHOWMINIMIZED.0 || x == SW_SHOWMINNOACTIVE.0 => SW_SHOWMINNOACTIVE.0 as u32,
                _ => SW_SHOWNOACTIVATE.0 as u32,
            };
            if unsafe { SetWindowPlacement(hwnd, &p) }.is_ok() {
                moved += 1;
            }
        }
        (moved, missing)
    }
}

/// For each saved window (program, title), the open one that matches it: first
/// the ones with the same title, then any of the same program and finally those
/// of a program with the same name (many have the version in their path and it
/// changes when they update: `Discord\app-1.0.9\Discord.exe`).
fn match_windows(saved: &[(String, String)], open: &[(String, String)]) -> Vec<Option<usize>> {
    let mut used = vec![false; open.len()];
    let mut out = vec![None; saved.len()];
    let file = |path: &str| path.rsplit('\\').next().unwrap_or(path).to_lowercase();
    for (same_path, same_title) in [(true, true), (true, false), (false, true), (false, false)] {
        for (i, (exe, title)) in saved.iter().enumerate() {
            if out[i].is_some() {
                continue;
            }
            let found = open.iter().enumerate().position(|(j, (e, t))| !used[j] && (e.eq_ignore_ascii_case(exe) || !same_path && file(e) == file(exe)) && (!same_title || t == title));
            if let Some(j) = found {
                used[j] = true;
                out[i] = Some(j);
            }
        }
    }
    out
}

fn layouts_file() -> std::path::PathBuf {
    kyse_core::paths::data_dir().join("distribuciones.txt")
}

/// Format: a line `[name]` and below it one per window, separated by tabs:
/// program, state, left, top, right, bottom, title.
pub fn load_named() -> Vec<Named> {
    parse_named(&std::fs::read_to_string(layouts_file()).unwrap_or_default())
}

pub fn save_named(list: &[Named]) {
    let path = layouts_file();
    if let Err(err) = kyse_core::paths::write_atomic(&path, format_named(list)) {
        tracing::warn!("no pude guardar las distribuciones: {err}");
    }
}

fn parse_named(text: &str) -> Vec<Named> {
    let mut out: Vec<Named> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            out.push(Named { name: name.to_string(), windows: Vec::new() });
            continue;
        }
        let parts: Vec<&str> = line.splitn(7, '\t').collect();
        let (Some(last), [exe, show, l, t, r, b, title]) = (out.last_mut(), parts.as_slice()) else { continue };
        let num = |s: &str| s.parse::<i32>().ok();
        let (Some(show), Some(left), Some(top), Some(right), Some(bottom)) = (show.parse::<u32>().ok(), num(l), num(t), num(r), num(b)) else { continue };
        last.windows.push(NamedWindow { exe: exe.to_string(), title: title.to_string(), show, rect: RECT { left, top, right, bottom } });
    }
    out
}

fn format_named(list: &[Named]) -> String {
    let mut text = String::new();
    for n in list {
        text.push_str(&format!("[{}]\n", n.name.replace(['[', ']', '\n'], "")));
        for w in &n.windows {
            let r = w.rect;
            let title = w.title.replace(['\t', '\n', '\r'], " ");
            text.push_str(&format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", w.exe, w.show, r.left, r.top, r.right, r.bottom, title));
        }
    }
    text
}

fn title_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(hwnd, &mut buf) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}

/// Full path of a process's executable.
pub(crate) fn exe_path(pid: u32) -> Option<String> {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(process);
        ok.then(|| String::from_utf16_lossy(&buf[..len as usize]))
    }
}

/// Windows of the taskbar, front to back.
pub(crate) fn app_windows() -> Vec<(HWND, u32)> {
    windows().into_iter().map(|w| (HWND(w.hwnd as *mut _), w.pid)).collect()
}

fn same_place(a: &WINDOWPLACEMENT, b: &WINDOWPLACEMENT) -> bool {
    let (ra, rb) = (a.rcNormalPosition, b.rcNormalPosition);
    let max = |p: &WINDOWPLACEMENT| p.showCmd as i32 == SW_SHOWMAXIMIZED.0;
    let min = |p: &WINDOWPLACEMENT| p.showCmd as i32 == SW_SHOWMINIMIZED.0;
    (ra.left, ra.top, ra.right, ra.bottom) == (rb.left, rb.top, rb.right, rb.bottom) && max(a) == max(b) && min(a) == min(b)
}

/// The connected displays, as text ("0,0,1920,1080|1920,0,…").
pub fn screens_key() -> String {
    let mut rects: Vec<RECT> = Vec::new();
    unsafe extern "system" fn each(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let rects = &mut *(data.0 as *mut Vec<RECT>);
        let mut info = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            rects.push(info.rcMonitor);
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut rects as *mut _ as isize));
    }
    key_of(&rects)
}

fn key_of(rects: &[RECT]) -> String {
    let mut parts: Vec<String> = rects.iter().map(|r| format!("{},{},{},{}", r.left, r.top, r.right - r.left, r.bottom - r.top)).collect();
    parts.sort();
    parts.join("|")
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn placement(hwnd: HWND) -> Option<WINDOWPLACEMENT> {
    let mut p = WINDOWPLACEMENT { length: std::mem::size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    unsafe { GetWindowPlacement(hwnd, &mut p) }.ok()?;
    Some(p)
}

/// Hidden by Windows: on another virtual desktop, or a suspended app.
pub fn cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    let _ = unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4) };
    cloaked != 0
}

/// App windows (the ones in the taskbar), except Kyse's.
fn windows() -> Vec<Saved> {
    let mut out: Vec<Saved> = Vec::new();
    unsafe extern "system" fn each(hwnd: HWND, data: LPARAM) -> BOOL {
        let out = &mut *(data.0 as *mut Vec<Saved>);
        if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
            return BOOL(1);
        }
        if GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW.0 != 0 {
            return BOOL(1);
        }
        if GetWindow(hwnd, GW_OWNER).is_ok_and(|o| !o.is_invalid()) {
            return BOOL(1);
        }
        if cloaked(hwnd) {
            return BOOL(1);
        }
        let pid = pid_of(hwnd);
        if pid == std::process::id() {
            return BOOL(1);
        }
        if let Some(placement) = placement(hwnd) {
            out.push(Saved { hwnd: hwnd.0 as isize, pid, placement });
        }
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut out as *mut _ as isize));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn screen_keys_ignore_order() {
        let a = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let b = RECT { left: 1920, top: 0, right: 4480, bottom: 1440 };
        assert_eq!(key_of(&[a, b]), key_of(&[b, a]));
        assert_ne!(key_of(&[a]), key_of(&[a, b]));
        assert!(!screens_key().is_empty());
    }

    #[test]
    fn named_layouts_round_trip() {
        let list = vec![Named {
            name: "Trabajo".into(),
            windows: vec![NamedWindow { exe: r"C:\Apps\code.exe".into(), title: "main.rs — Kyse\tx".into(), show: 3, rect: RECT { left: -8, top: 0, right: 960, bottom: 1040 } }],
        }];
        let back = parse_named(&format_named(&list));
        assert_eq!(back.len(), 1);
        assert_eq!(back[0].windows[0].title, "main.rs — Kyse x");
        assert_eq!(back[0].windows[0].rect.left, -8);
        assert_eq!(back[0].windows[0].show, 3);
    }

    #[test]
    fn windows_match_by_title_first() {
        let s = |e: &str, t: &str| (e.to_string(), t.to_string());
        let saved = [s("a.exe", "Uno"), s("a.exe", "Dos"), s("b.exe", "X")];
        let open = [s("A.EXE", "Dos"), s("a.exe", "Tres"), s("c.exe", "X")];
        assert_eq!(match_windows(&saved, &open), vec![Some(1), Some(0), None]);
        // Updated: another folder, the same program.
        let saved = [s(r"C:\D\app-1\Discord.exe", "Amigos"), s(r"C:\X\otra.exe", "Y")];
        assert_eq!(match_windows(&saved, &[s(r"C:\D\app-2\discord.exe", "General")]), vec![Some(0), None]);
    }

    #[test]
    fn places_compare_by_rect_and_state() {
        let mut a = WINDOWPLACEMENT { rcNormalPosition: RECT { left: 10, top: 10, right: 500, bottom: 400 }, ..Default::default() };
        a.showCmd = 1;
        let mut b = a;
        assert!(same_place(&a, &b));
        b.showCmd = SW_SHOWMAXIMIZED.0 as u32;
        assert!(!same_place(&a, &b));
        b = a;
        b.rcNormalPosition.left = 2000;
        assert!(!same_place(&a, &b));
    }
}
