//! Temporary: memory of the island after many different texts.

use std::time::{Duration, Instant};

use kyse_core::Config;
use kyse_ui::{SystemStats, Ui};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{DispatchMessageW, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG, PM_REMOVE, QS_ALLINPUT};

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
    println!("MEASURE\t{}\t{label}\t{:.2} MB\tcpu {:.2} s", std::env::args().nth(1).unwrap_or_default(), c.private as f64 / 1048576.0, (k + u) as f64 / 1e7);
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

fn main() {
    let ms = Duration::from_millis;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    let mut cfg = Config { welcomed: true, ..Config::default() };
    cfg.island.rest.download = true;
    cfg.island.rest.upload = true;
    let ui = Ui::new(&cfg).expect("ui");
    pump(&ui, ms(4000));
    report("just started");
    // Every reading is a new text, like hours of clock, music and network.
    for n in 0..1000u64 {
        ui.set_stats(SystemStats { down: 100_000 + n * 1_234_567, up: 100_000 + n * 7_654_321, ..Default::default() });
        pump(&ui, ms(30));
    }
    report("1000 new texts");
    pump(&ui, ms(35_000));
    report("35 s later");
    for n in 0..20u64 {
        ui.set_stats(SystemStats { down: n * 1000, up: n * 3000, ..Default::default() });
        pump(&ui, ms(1000));
    }
    report("20 s of normal use");
}
