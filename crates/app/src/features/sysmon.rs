//! System monitor: CPU, memory, network and battery, measured every second with
//! the same sources as Task Manager, only while someone is looking at them. It
//! has its own thread: opening the counters takes a third of a second.

use std::collections::HashMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use kyse_ui::SystemStats;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

const EVERY: Duration = Duration::from_secs(1);
/// The first figure compares two measurements: this far apart.
const FIRST: Duration = Duration::from_millis(300);

/// What has to be measured: nothing or, with `Some`, whether the graphics card
/// too.
type Wanted = Option<bool>;

/// The thread that measures. It starts the first time it is needed.
#[derive(Default)]
pub struct Monitor {
    wanted: Wanted,
    thread: Option<Sender<Wanted>>,
}

impl Monitor {
    pub fn want<F: Fn(SystemStats) -> bool + Send + 'static>(&mut self, wanted: Wanted, send: impl FnOnce() -> F) {
        if wanted == self.wanted {
            return;
        }
        self.wanted = wanted;
        let thread = self.thread.get_or_insert_with(|| {
            let (tx, rx) = mpsc::channel();
            let send = send();
            let spawned = std::thread::Builder::new().name("sysmon".into()).spawn(move || measure(&rx, send));
            if let Err(err) = spawned {
                tracing::warn!("couldn't start the system monitor: {err}");
            }
            tx
        });
        let _ = thread.send(wanted);
    }
}

fn measure(wanted: &mpsc::Receiver<Wanted>, send: impl Fn(SystemStats) -> bool) {
    let mut mon = SysMon::default();
    let mut now: Wanted = None;
    loop {
        let Some(gpu) = now else {
            // Nobody is looking: it sleeps.
            let Ok(next) = wanted.recv() else { return };
            now = next;
            if let Some(gpu) = now {
                mon.sample(gpu);
                std::thread::sleep(FIRST);
            }
            continue;
        };
        if !send(mon.sample(gpu)) {
            return;
        }
        match wanted.recv_timeout(EVERY) {
            Ok(next) => now = next,
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

#[derive(Default)]
struct SysMon {
    /// Task Manager's counter. `Some(None)`: it couldn't be opened.
    utility: Option<Option<CpuUtility>>,
    /// (idle, total) of the CPU at the previous measurement.
    cpu: Option<(u64, u64)>,
    /// (received, sent, when) of the network at the previous measurement.
    net: Option<(u64, u64, Instant)>,
    gpu: Option<Option<GpuLoad>>,
}

impl SysMon {
    fn sample(&mut self, gpu: bool) -> SystemStats {
        let (down, up) = self.network();
        let gpu = if gpu {
            self.gpu.get_or_insert_with(GpuLoad::open).as_ref().and_then(GpuLoad::sample)
        } else {
            self.gpu = None;
            None
        };
        SystemStats { cpu: self.cpu(), memory: memory(), down, up, battery: battery(), gpu }
    }

    /// The same figure as Task Manager. Since Windows 8 it is the "utility", which
    /// takes into account the frequency the CPU is running at: plain busy time
    /// gives several points less with turbo.
    fn cpu(&mut self) -> f32 {
        if let Some(counter) = self.utility.get_or_insert_with(CpuUtility::open) {
            return counter.sample();
        }
        self.busy_time()
    }

    /// Fallback if the counter isn't there: busy time between two measurements.
    fn busy_time(&mut self) -> f32 {
        let ticks = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
        let (mut idle, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
        if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_err() {
            return 0.0;
        }
        // Kernel time already includes idle time.
        let now = (ticks(idle), ticks(kernel) + ticks(user));
        let Some(before) = self.cpu.replace(now) else { return 0.0 };
        let total = now.1.saturating_sub(before.1);
        let idle = now.0.saturating_sub(before.0);
        if total == 0 {
            return 0.0;
        }
        (100.0 * (total - idle.min(total)) as f32 / total as f32).clamp(0.0, 100.0)
    }

    /// Bytes per second (download, upload) of the physical network cards.
    fn network(&mut self) -> (u64, u64) {
        let (mut received, mut sent) = (0u64, 0u64);
        unsafe {
            let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
            if GetIfTable2(&mut table).is_err() || table.is_null() {
                return (0, 0);
            }
            let rows = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
            for row in rows {
                // Only real cards: filters and virtual adapters repeat the traffic.
                // Disconnected ones too: otherwise, on coming back they would add all of theirs
                // at once.
                if row.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                    received += row.InOctets;
                    sent += row.OutOctets;
                }
            }
            FreeMibTable(table as *const _);
        }
        let now = Instant::now();
        let Some((r0, s0, t0)) = self.net.replace((received, sent, now)) else { return (0, 0) };
        let secs = now.duration_since(t0).as_secs_f64().max(0.001);
        let rate = |a: u64, b: u64| (a.saturating_sub(b) as f64 / secs) as u64;
        (rate(received, r0), rate(sent, s0))
    }
}

/// A Windows performance counter.
struct Counter {
    query: isize,
    counter: isize,
}

impl Counter {
    fn open(path: PCWSTR) -> Option<Self> {
        use windows::Win32::System::Performance::{PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhOpenQueryW};
        unsafe {
            let (mut query, mut counter) = (0isize, 0isize);
            if PdhOpenQueryW(None, 0, &mut query) != 0 {
                return None;
            }
            // In English it works in any Windows language.
            if PdhAddEnglishCounterW(query, path, 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        unsafe {
            windows::Win32::System::Performance::PdhCloseQuery(self.query);
        }
    }
}

/// "% Processor Utility" of the whole processor.
struct CpuUtility(Counter);

impl CpuUtility {
    fn open() -> Option<Self> {
        Counter::open(w!("\\Processor Information(_Total)\\% Processor Utility")).map(Self)
    }

    fn sample(&self) -> f32 {
        use windows::Win32::System::Performance::{PdhCollectQueryData, PdhGetFormattedCounterValue, PDH_FMT_COUNTERVALUE, PDH_FMT, PDH_FMT_DOUBLE};
        const PDH_FMT_NOCAP100: u32 = 0x8000;
        unsafe {
            let mut value = PDH_FMT_COUNTERVALUE::default();
            if PdhCollectQueryData(self.0.query) != 0 || PdhGetFormattedCounterValue(self.0.counter, PDH_FMT(PDH_FMT_DOUBLE.0 | PDH_FMT_NOCAP100), None, &mut value) != 0 {
                return 0.0; // the first time there is nothing to compare with yet
            }
            (value.Anonymous.doubleValue as f32).clamp(0.0, 100.0)
        }
    }
}

/// How hard the graphics card is working: like Task Manager, the busiest part
/// (3D, video, copy…) adding up all programs.
struct GpuLoad(Counter);

impl GpuLoad {
    fn open() -> Option<Self> {
        Counter::open(w!("\\GPU Engine(*)\\Utilization Percentage")).map(Self)
    }

    fn sample(&self) -> Option<f32> {
        use windows::Win32::System::Performance::{PdhCollectQueryData, PdhGetFormattedCounterArrayW, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE};
        unsafe {
            if PdhCollectQueryData(self.0.query) != 0 {
                return None;
            }
            let (mut bytes, mut count) = (0u32, 0u32);
            PdhGetFormattedCounterArrayW(self.0.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, None);
            if bytes == 0 {
                return None;
            }
            // The names come after the table, in the same block.
            let item = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let mut buf: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> = Vec::with_capacity(bytes as usize / item + 1);
            if PdhGetFormattedCounterArrayW(self.0.counter, PDH_FMT_DOUBLE, &mut bytes, &mut count, Some(buf.as_mut_ptr())) != 0 {
                return None; // the first time there is nothing to compare with yet
            }
            let items = std::slice::from_raw_parts(buf.as_ptr(), count as usize);
            // 0 and 1: valid data and new valid data.
            let uses = items.iter().filter(|i| i.FmtValue.CStatus <= 1).filter_map(|i| Some((i.szName.to_string().ok()?, i.FmtValue.Anonymous.doubleValue)));
            Some(busiest(uses))
        }
    }
}

/// `pid_1234_luid_0x0_0x1_phys_0_eng_3_engtype_3D`: everything but the program
/// says which part of which card it is.
fn busiest(uses: impl Iterator<Item = (String, f64)>) -> f32 {
    let mut engines: HashMap<String, f64> = HashMap::new();
    for (name, value) in uses {
        if let Some(i) = name.find("luid_") {
            *engines.entry(name[i..].to_string()).or_default() += value;
        }
    }
    engines.into_values().fold(0.0, f64::max).clamp(0.0, 100.0) as f32
}

fn memory() -> f32 {
    let mut status = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut status) }.is_err() {
        return 0.0;
    }
    status.dwMemoryLoad as f32
}

/// Level and whether it is charging; `None` on a PC without a battery.
fn battery() -> Option<(u8, bool)> {
    let mut status = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut status) }.ok()?;
    const NO_BATTERY: u8 = 128;
    const UNKNOWN: u8 = 255;
    const CHARGING: u8 = 8;
    if status.BatteryFlag & NO_BATTERY != 0 || status.BatteryFlag == UNKNOWN || status.BatteryLifePercent == UNKNOWN {
        return None;
    }
    Some((status.BatteryLifePercent.min(100), status.BatteryFlag & CHARGING != 0 || status.ACLineStatus == 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_only_measures_while_it_is_wanted() {
        let (tx, rx) = mpsc::channel();
        let mut monitor = Monitor::default();
        let mut want = |wanted| {
            let tx = tx.clone();
            monitor.want(wanted, move || move |stats| tx.send(stats).is_ok());
        };
        want(None);
        assert!(rx.recv_timeout(Duration::from_millis(200)).is_err());
        want(Some(false));
        let first = rx.recv_timeout(Duration::from_secs(20)).unwrap();
        assert!(first.memory > 1.0 && first.gpu.is_none());
        rx.recv_timeout(Duration::from_secs(5)).unwrap();
        want(None);
        std::thread::sleep(Duration::from_millis(300));
        while rx.try_recv().is_ok() {}
        assert!(rx.recv_timeout(Duration::from_millis(1500)).is_err());
    }

    #[test]
    fn cpu_utility_counter_opens_and_reads() {
        let counter = CpuUtility::open().expect("the counter exists on Windows 10 and 11");
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!((0.0..=100.0).contains(&counter.sample()));
        let mut mon = SysMon::default();
        mon.sample(true);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let start = Instant::now();
        let stats = mon.sample(true);
        println!("{stats:?} in {:?}", start.elapsed());
        assert!(stats.cpu > 0.0 && stats.memory > 1.0, "{} {}", stats.cpu, stats.memory);
        assert!(stats.gpu.is_none_or(|g| (0.0..=100.0).contains(&g)));
        assert_eq!(mon.sample(false).gpu, None);
    }

    /// With the graphics card working for a couple of seconds, the figure goes up.
    #[test]
    #[ignore]
    fn gpu_load_is_seen() {
        use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
        use windows::Win32::Graphics::Direct3D11::*;
        use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC};
        let mut mon = SysMon::default();
        mon.sample(true);
        unsafe {
            let (mut device, mut ctx) = (None, None);
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, windows::Win32::Foundation::HMODULE::default(), Default::default(), None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut ctx)).unwrap();
            let (device, ctx): (ID3D11Device, ID3D11DeviceContext) = (device.unwrap(), ctx.unwrap());
            let desc = D3D11_TEXTURE2D_DESC { Width: 4096, Height: 4096, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_R8G8B8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
            let (mut a, mut b) = (None, None);
            device.CreateTexture2D(&desc, None, Some(&mut a)).unwrap();
            device.CreateTexture2D(&desc, None, Some(&mut b)).unwrap();
            let (a, b) = (a.unwrap(), b.unwrap());
            let start = Instant::now();
            let mut measured = false;
            while start.elapsed().as_millis() < 2500 {
                // The first measurement with this program already running.
                if !measured && start.elapsed().as_millis() > 1000 {
                    mon.sample(true);
                    measured = true;
                }
                for _ in 0..8 {
                    ctx.CopyResource(&a, &b);
                }
                ctx.Flush();
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
            // Before letting go of the graphics card: its counters go with it.
            let gpu = mon.sample(true).gpu;
            println!("GPU {gpu:?}");
            assert!(gpu.unwrap() > 5.0);
        }
    }

    #[test]
    fn the_busiest_engine_is_the_load() {
        let uses = [("pid_1_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 20.0), ("pid_2_luid_0x0_0x1_phys_0_eng_0_engtype_3D", 15.0), ("pid_1_luid_0x0_0x1_phys_0_eng_5_engtype_VideoDecode", 30.0)];
        assert_eq!(busiest(uses.into_iter().map(|(n, v)| (n.to_string(), v))), 35.0);
        assert_eq!(busiest(std::iter::empty()), 0.0);
    }
}
