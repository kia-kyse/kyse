//! Temporary: opens and closes everything and prints the memory after each step.

use std::time::{Duration, Instant};

use kyse_core::Config;
use kyse_ui::{glyph, PickerItem, PickerKind, SystemStats, Ui};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, FindWindowW, MsgWaitForMultipleObjects, PeekMessageW, PostMessageW, TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT,
    WM_CLOSE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
};

#[repr(C)]
#[derive(Default)]
struct Counters {
    cb: u32,
    faults: u32,
    peak_ws: usize,
    ws: usize,
    a: [usize; 4],
    pagefile: usize,
    peak_pagefile: usize,
    private: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn K32GetProcessMemoryInfo(process: isize, counters: *mut Counters, size: u32) -> i32;
    fn GetProcessTimes(process: isize, a: *mut u64, b: *mut u64, k: *mut u64, u: *mut u64) -> i32;
}

fn report(label: &str) {
    let mut c = Counters::default();
    let size = std::mem::size_of::<Counters>() as u32;
    let (mut a, mut b, mut k, mut u) = (0, 0, 0, 0);
    unsafe {
        K32GetProcessMemoryInfo(-1, &mut c, size);
        GetProcessTimes(-1, &mut a, &mut b, &mut k, &mut u);
    }
    println!("MEASURE\t{label}\t{:.2} MB\tcpu {:.2} s", c.private as f64 / 1048576.0, (k + u) as f64 / 1e7);
}

fn pump(ui: &Ui, time: Duration) {
    let until = Instant::now() + time;
    while Instant::now() < until {
        unsafe {
            MsgWaitForMultipleObjects(None, false, 10, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        while ui.poll_event().is_some() {}
    }
}

fn click(hwnd: HWND, x: i32, y: i32) {
    let at = LPARAM(((y as isize) << 16) | x as isize);
    unsafe {
        let _ = PostMessageW(hwnd, WM_MOUSEMOVE, WPARAM(0), at);
        let _ = PostMessageW(hwnd, WM_LBUTTONDOWN, WPARAM(1), at);
        let _ = PostMessageW(hwnd, WM_LBUTTONUP, WPARAM(0), at);
    }
}

fn main() {
    let ms = Duration::from_millis;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut cfg = Config { welcomed: true, ..Config::default() };
    cfg.island.rest.cpu = true;
    cfg.island.rest.memory = true;
    let ui = Ui::new(&cfg).expect("ui");
    pump(&ui, ms(5000));
    report("just started");
    for round in 1..=3 {
        for _ in 0..3 {
            ui.toggle_panel();
            pump(&ui, ms(500));
            ui.toggle_panel();
            pump(&ui, ms(300));
        }
        ui.open_settings();
        pump(&ui, ms(1000));
        let settings = unsafe { FindWindowW(w!("Kyse.SettingsWindow"), None) }.expect("settings");
        for y in (60..760).step_by(20) {
            click(settings, 90, y);
            pump(&ui, ms(120));
        }
        report(&format!("round {round}: Settings open"));
        unsafe {
            let _ = PostMessageW(settings, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
        let items = |n: u64| (0..200u64).map(|i| PickerItem::new(glyph::PASTE, format!("Item {n} {i} of the list"), format!("{} characters", i * 7 + n), i)).collect::<Vec<_>>();
        ui.toggle_picker(PickerKind::Clipboard, items(0));
        pump(&ui, ms(500));
        for n in 1..40 {
            ui.update_picker(PickerKind::Clipboard, items(n));
            pump(&ui, ms(40));
        }
        ui.toggle_picker(PickerKind::Clipboard, Vec::new());
        pump(&ui, ms(500));
        report(&format!("round {round}: all closed"));
    }
    pump(&ui, ms(17_000));
    report("17 s after closing");
    for n in 0..900u32 {
        ui.set_stats(SystemStats { cpu: (n % 97) as f32, memory: (n % 89) as f32, ..Default::default() });
        if n % 60 == 0 {
            ui.notify(glyph::BELL, format!("Notice number {n} with a rather long text"));
        }
        pump(&ui, ms(60));
    }
    report("after 900 readings on the island");
    pump(&ui, ms(35_000));
    report("35 s later");
}
