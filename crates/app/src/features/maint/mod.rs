//! Cleanup, disk space and performance (the maintenance pages in Settings).
//! Everything slow goes on threads; the main loop picks up the results with
//! [`Maint::poll`] and sends the view to the interface.

pub mod admin;
pub mod clean;
pub mod disk;
pub mod dupes;
pub mod health;
pub mod reg;
pub mod startup;
pub mod tweaks;
pub mod uninstall;
pub mod updates;

use kyse_core::i18n::tr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::{Duration, Instant};

use kyse_ui::{fmt_bytes, AppRow, DupFile, DupGroup, Leftovers, CleanRow, DiskEntry, DiskView, DriveRow, MaintAction, MaintPage, MaintView, StartupRow, TweakRow, UpdateRow};

use clean::{CleanId, Freed, Measure};

enum Msg {
    Measured(CleanId, Measure),
    Cleaned { freed: Freed, notes: Vec<String> },
    DiskDone,
    Picked(PathBuf),
    Recycled { generation: u32, parent: u32, entry: disk::Entry, ok: bool },
    Perf { status: Option<String>, startup: Vec<startup::Item>, tweaks: Vec<bool> },
    UpdatesFound(Result<Vec<updates::Update>, String>),
    UpdateProgress { index: usize, status: String, busy: Option<String> },
    UpdatesDone { done: usize, failed: usize },
    DupsFound { generation: u32, groups: Vec<dupes::Group> },
    DupPicked(PathBuf),
    DupRecycled { generation: u32, path: PathBuf, ok: bool },
    Health(Result<health::Report, String>),
    HealthDetails(Result<Vec<String>, String>),
    Apps(Vec<uninstall::App>),
    /// Uninstalling finished: `Ok` with what it left behind if the app is gone.
    Uninstalled { name: String, result: Result<Vec<uninstall::Leftover>, String>, apps: Vec<uninstall::App> },
    LeftoversDone { removed: usize, failed: usize },
}

/// A search for duplicates in progress.
struct DupScan {
    cancel: Arc<AtomicBool>,
    seen: Arc<AtomicU64>,
}

struct CleanState {
    id: CleanId,
    measure: Option<Measure>,
    measuring: bool,
    selected: bool,
}

/// How to wake the main loop from a thread.
#[derive(Clone, Copy)]
struct Waker {
    thread: u32,
    msg: u32,
}

impl Waker {
    fn wake(self) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW;
        unsafe {
            let _ = PostThreadMessageW(self.thread, self.msg, WPARAM(0), LPARAM(0));
        }
    }
}

/// With Settings closed, the map of a disk is let go after this time without use.
const KEEP_TREE: Duration = Duration::from_secs(30 * 60);

pub struct Maint {
    /// Last action, or last result that arrived.
    used: Instant,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
    waker: Waker,
    store_path: PathBuf,
    clean: Vec<CleanState>,
    measured_at: Option<Instant>,
    clean_busy: Option<String>,
    clean_status: Option<String>,
    drives: Vec<(PathBuf, String, u64, u64)>,
    scan: Option<disk::Scan>,
    tree: Option<disk::Tree>,
    /// Folder of the tree being shown.
    dir: u32,
    entries: Vec<disk::Entry>,
    denied: u64,
    disk_note: Option<String>,
    /// Goes up with each new scan (old results are ignored).
    generation: u32,
    startup: Vec<startup::Item>,
    tweaks: Vec<bool>,
    perf_busy: Option<String>,
    perf_status: Option<String>,
    updates: Vec<(updates::Update, Option<String>)>,
    updates_checked: Option<Instant>,
    updates_busy: Option<String>,
    updates_status: Option<String>,
    dup_scan: Option<DupScan>,
    dup_generation: u32,
    dups: Vec<dupes::Group>,
    dup_scope: Option<String>,
    dup_status: Option<String>,
    /// A copy is on its way to the Recycle Bin: until we know how it ended no other
    /// goes, or they could all go.
    dup_recycling: bool,
    health: Option<health::Report>,
    health_busy: Option<String>,
    health_status: Option<String>,
    apps: Vec<(uninstall::App, Option<String>)>,
    apps_read: Option<Instant>,
    apps_busy: Option<String>,
    apps_status: Option<String>,
    leftovers: Option<(String, Vec<uninstall::Leftover>)>,
}

impl Maint {
    pub fn new(main_thread: u32, wake_msg: u32) -> Self {
        let (tx, rx) = mpsc::channel();
        let clean = CleanId::ALL
            .into_iter()
            .filter(|id| id.applies())
            .map(|id| CleanState { id, measure: None, measuring: false, selected: id.default_selected() })
            .collect();
        Self {
            used: Instant::now(),
            tx,
            rx,
            waker: Waker { thread: main_thread, msg: wake_msg },
            store_path: kyse_core::paths::data_dir().join("originales.txt"),
            clean,
            measured_at: None,
            clean_busy: None,
            clean_status: None,
            drives: Vec::new(),
            scan: None,
            tree: None,
            dir: 0,
            entries: Vec::new(),
            denied: 0,
            disk_note: None,
            generation: 0,
            startup: Vec::new(),
            tweaks: Vec::new(),
            perf_busy: None,
            perf_status: None,
            updates: Vec::new(),
            updates_checked: None,
            updates_busy: None,
            updates_status: None,
            dup_scan: None,
            dup_generation: 0,
            dups: Vec::new(),
            dup_scope: None,
            dup_status: None,
            dup_recycling: false,
            health: None,
            health_busy: None,
            health_status: None,
            apps: Vec::new(),
            apps_read: None,
            apps_busy: None,
            apps_status: None,
            leftovers: None,
        }
    }

    /// The view has to be refreshed every second (scan counters).
    pub fn scanning(&self) -> bool {
        self.scan.is_some() || self.dup_scan.is_some()
    }

    /// Settings has been closed for a while. The map of a whole drive takes up tens
    /// of megabytes: it doesn't stay until Kyse closes. `true` if it was let go.
    pub fn rest(&mut self) -> bool {
        if self.tree.is_none() || self.used.elapsed() < KEEP_TREE {
            return false;
        }
        self.tree = None;
        self.dir = 0;
        self.entries = Vec::new();
        self.denied = 0;
        self.disk_note = None;
        true
    }

    pub fn on_action(&mut self, action: MaintAction) {
        self.used = Instant::now();
        match action {
            MaintAction::Opened(MaintPage::Clean) => {
                let stale = self.measured_at.is_none_or(|t| t.elapsed().as_secs() > 60);
                if stale && self.clean_busy.is_none() {
                    self.measure_all();
                }
            }
            MaintAction::Opened(MaintPage::Disk) => self.drives = disk::drives(),
            MaintAction::Opened(MaintPage::Performance) => {
                if self.perf_busy.is_none() {
                    self.refresh_perf(None);
                }
            }
            MaintAction::Opened(MaintPage::Updates) => {
                let stale = self.updates_checked.is_none_or(|t| t.elapsed().as_secs() > 30 * 60);
                if stale && self.updates_busy.is_none() {
                    self.check_updates();
                }
            }
            MaintAction::Opened(MaintPage::Duplicates) => {}
            MaintAction::Opened(MaintPage::Health) => {
                if self.health.is_none() && self.health_busy.is_none() {
                    self.read_health();
                }
            }
            MaintAction::Opened(MaintPage::Uninstall) => {
                if self.apps_busy.is_none() && self.apps_read.is_none_or(|t| t.elapsed().as_secs() > 60) {
                    self.read_apps();
                }
            }
            MaintAction::DupHome => {
                let roots = dupes::home_folders();
                self.start_dups(roots, t!("In Documents, Downloads, Pictures, Videos, Music and Desktop").into());
            }
            MaintAction::DupPick => {
                let (tx, waker) = (self.tx.clone(), self.waker);
                std::thread::spawn(move || {
                    if let Some(path) = pick_folder(t!("Choose which folder to analyze")) {
                        let _ = tx.send(Msg::DupPicked(path));
                        waker.wake();
                    }
                });
            }
            MaintAction::DupStop => {
                if let Some(scan) = self.dup_scan.take() {
                    scan.cancel.store(true, Ordering::Relaxed);
                    self.dup_generation += 1;
                    self.dup_status = Some(t!("Search stopped.").into());
                }
            }
            MaintAction::DupReveal(g, i) => {
                if let Some(path) = self.dup_path(g, i) {
                    reveal(&path);
                }
            }
            MaintAction::DupRecycle(g, i) => {
                let Some(path) = self.dup_path(g, i) else { return };
                if is_protected(&path) {
                    self.dup_status = Some(t!("Kyse doesn't move Windows or program files to the recycle bin.").into());
                    return;
                }
                if std::mem::replace(&mut self.dup_recycling, true) {
                    return;
                }
                let group = &self.dups[g as usize];
                // Since the search, the others may have been deleted or changed.
                if !group.another_copy(&path) {
                    self.dup_recycling = false;
                    self.dup_status = Some(t!("This is the only copy left, so it stays out of the Recycle Bin.").into());
                    return;
                }
                let (tx, waker, generation) = (self.tx.clone(), self.waker, self.dup_generation);
                std::thread::spawn(move || {
                    send_to_recycle_bin(&path);
                    let ok = !path.exists();
                    let _ = tx.send(Msg::DupRecycled { generation, path, ok });
                    waker.wake();
                });
            }
            MaintAction::HealthRefresh => {
                if self.health_busy.is_none() {
                    self.read_health();
                }
            }
            MaintAction::HealthDetails => {
                if self.health_busy.is_some() {
                    return;
                }
                self.health_busy = Some(t!("Reading disk wear and temperature…").into());
                self.health_status = None;
                let (tx, waker) = (self.tx.clone(), self.waker);
                std::thread::spawn(move || {
                    let result = match admin::run(&["health".to_string()]) {
                        Ok(lines) => Ok(lines),
                        Err(admin::Error::Cancelled) => Err(t!("Not read: permission is needed.").to_string()),
                        Err(admin::Error::Failed(e)) => Err(tf!("It didn't work: {e}")),
                    };
                    let _ = tx.send(Msg::HealthDetails(result));
                    waker.wake();
                });
            }
            MaintAction::AppsRefresh => {
                if self.apps_busy.is_none() {
                    self.read_apps();
                }
            }
            MaintAction::Uninstall(i) => self.uninstall(i as usize),
            MaintAction::LeftoversKeep => self.leftovers = None,
            MaintAction::LeftoversClean => {
                if self.apps_busy.is_some() {
                    return;
                }
                let Some((_, items)) = self.leftovers.take().filter(|(_, items)| !items.is_empty()) else { return };
                self.apps_busy = Some(t!("Removing the leftovers…").into());
                let (tx, waker) = (self.tx.clone(), self.waker);
                let backup = kyse_core::paths::data_dir().join("copias del registro");
                std::thread::spawn(move || {
                    let (removed, failed) = uninstall::remove(&items, &backup);
                    let _ = tx.send(Msg::LeftoversDone { removed, failed });
                    waker.wake();
                });
            }
            MaintAction::CheckUpdates => {
                if self.updates_busy.is_none() {
                    self.check_updates();
                }
            }
            MaintAction::Update(i) => self.run_updates(vec![i as usize]),
            MaintAction::UpdateAll => {
                let all = self.updates.iter().enumerate().filter(|(_, (_, s))| s.is_none()).map(|(i, _)| i).collect();
                self.run_updates(all);
            }
            MaintAction::ScanClean => {
                if self.clean_busy.is_none() {
                    self.clean_status = None;
                    self.measure_all();
                }
            }
            MaintAction::ToggleClean(i) => {
                if let Some(c) = self.clean.get_mut(i as usize) {
                    c.selected = !c.selected;
                }
            }
            MaintAction::Clean => self.clean_selected(),
            MaintAction::ScanDrive(i) => {
                if let Some((root, ..)) = self.drives.get(i as usize).cloned() {
                    self.start_scan(root);
                }
            }
            MaintAction::PickFolder => {
                let (tx, waker) = (self.tx.clone(), self.waker);
                std::thread::spawn(move || {
                    if let Some(path) = pick_folder(t!("Choose which folder to analyze")) {
                        let _ = tx.send(Msg::Picked(path));
                        waker.wake();
                    }
                });
            }
            MaintAction::DiskEnter(i) => {
                if let Some(id) = self.entries.get(i as usize).and_then(|e| e.dir) {
                    self.show_dir(id);
                }
            }
            MaintAction::DiskUp => {
                if let Some(tree) = &self.tree {
                    if self.dir != 0 {
                        let parent = tree.nodes[self.dir as usize].parent;
                        self.show_dir(parent);
                    }
                }
            }
            MaintAction::DiskReveal(i) => {
                if let Some(path) = self.entry_path(i) {
                    reveal(&path);
                }
            }
            MaintAction::DiskRecycle(i) => self.recycle(i),
            MaintAction::DiskStop => {
                if let Some(scan) = self.scan.take() {
                    scan.cancel();
                    self.generation += 1;
                    self.disk_note = Some(t!("Analysis stopped.").into());
                }
            }
            MaintAction::Startup(i) => self.toggle_startup(i),
            MaintAction::Tweak(i) => self.toggle_tweak(i),
            MaintAction::RestorePoint => {
                if self.perf_busy.is_some() {
                    return;
                }
                self.perf_busy = Some(t!("Creating the restore point…").into());
                let store = self.store_path.clone();
                self.perf_job(move || {
                    let lines = vec![format!("store\t{}", store.display()), "restore-point".into()];
                    Some(match admin::run(&lines) {
                        Ok(out) if out.iter().any(|l| l == "restore-point\tok") => t!("Restore point created.").into(),
                        Ok(_) => t!("Windows didn't create the restore point (it only allows one per day).").into(),
                        Err(admin::Error::Cancelled) => t!("Not done: permission is needed.").into(),
                        Err(admin::Error::Failed(e)) => tf!("It didn't work: {e}"),
                    })
                });
            }
        }
    }

    /// Picks up what the threads finished. `true` if something changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Ok(msg) = self.rx.try_recv() {
            changed = true;
            self.used = Instant::now();
            match msg {
                Msg::Measured(id, m) => {
                    if let Some(c) = self.clean.iter_mut().find(|c| c.id == id) {
                        c.measure = Some(m);
                        c.measuring = false;
                    }
                }
                Msg::Cleaned { freed, notes } => {
                    self.clean_busy = None;
                    let mut status = if freed.bytes > 0 { tf!("Freed {}.", fmt_bytes(freed.bytes)) } else { t!("Done.").to_string() };
                    if freed.skipped > 0 {
                        status.push_str(&tf!(" {} files in use were left alone.", freed.skipped));
                    }
                    for n in notes {
                        status.push(' ');
                        status.push_str(&n);
                    }
                    self.clean_status = Some(status);
                    self.measure_all();
                }
                Msg::DiskDone => {
                    if let Some(tree) = self.scan.as_ref().and_then(disk::Scan::take) {
                        self.scan = None;
                        self.tree = Some(tree);
                        self.show_dir(0);
                    }
                }
                Msg::Picked(path) => self.start_scan(path),
                Msg::Recycled { generation, parent, entry, ok } => {
                    if !ok {
                        self.disk_note = Some(tf!("“{}” wasn't moved to the recycle bin.", entry.name));
                    } else if generation == self.generation {
                        if let Some(tree) = &mut self.tree {
                            tree.remove(parent, &entry);
                        }
                        self.disk_note = Some(tf!("“{}” is in the recycle bin ({}).", entry.name, fmt_bytes(entry.size)));
                        let dir = self.dir;
                        self.show_dir(dir);
                    }
                }
                Msg::UpdatesFound(result) => {
                    self.updates_busy = None;
                    self.updates_checked = Some(Instant::now());
                    match result {
                        Ok(list) => {
                            self.updates = list.into_iter().map(|u| (u, None)).collect();
                            self.updates_status = None;
                        }
                        Err(e) => {
                            self.updates.clear();
                            self.updates_status = Some(e);
                        }
                    }
                }
                Msg::UpdateProgress { index, status, busy } => {
                    if let Some(u) = self.updates.get_mut(index) {
                        u.1 = Some(status);
                    }
                    if busy.is_some() {
                        self.updates_busy = busy;
                    }
                }
                Msg::UpdatesDone { done, failed } => {
                    self.updates_busy = None;
                    self.updates_status = Some(match (done, failed) {
                        (1, 0) => t!("1 app updated.").into(),
                        (d, 0) => tf!("{d} apps updated."),
                        (0, f) => tf!("Couldn't be updated: {f}. They may be open: close them and try again."),
                        (d, f) => tf!("{d} updated; {f} couldn't be (maybe they were open)."),
                    });
                }
                Msg::DupsFound { generation, groups } => {
                    if generation == self.dup_generation {
                        self.dup_scan = None;
                        self.dup_status = None;
                        self.dups = groups;
                    }
                }
                Msg::DupPicked(path) => {
                    self.duplicates_in(path);
                }
                Msg::DupRecycled { generation, path, ok } => {
                    self.dup_recycling = false;
                    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    if !ok {
                        self.dup_status = Some(tf!("“{name}” wasn't moved to the recycle bin."));
                    } else if generation == self.dup_generation {
                        for g in &mut self.dups {
                            g.files.retain(|f| f != &path);
                        }
                        self.dups.retain(|g| g.files.len() > 1);
                        self.dup_status = Some(tf!("“{name}” is in the recycle bin."));
                    }
                }
                Msg::Health(result) => {
                    self.health_busy = None;
                    match result {
                        Ok(report) => self.health = Some(report),
                        Err(e) => self.health_status = Some(e),
                    }
                }
                Msg::HealthDetails(result) => {
                    self.health_busy = None;
                    match (result, &mut self.health) {
                        (Ok(lines), Some(report)) => {
                            report.apply(&lines);
                            if !report.detailed {
                                self.health_status = Some(t!("This PC doesn't report its disks' wear or temperature.").into());
                            }
                        }
                        (Err(e), _) => self.health_status = Some(e),
                        _ => {}
                    }
                }
                Msg::Apps(list) => {
                    self.apps_busy = None;
                    self.apps_read = Some(Instant::now());
                    self.apps = list.into_iter().map(|a| (a, None)).collect();
                }
                Msg::Uninstalled { name, result, apps } => {
                    self.apps_busy = None;
                    self.apps_read = Some(Instant::now());
                    self.apps = apps.into_iter().map(|a| (a, None)).collect();
                    match result {
                        Ok(items) => {
                            self.apps_status = None;
                            self.leftovers = Some((name, items));
                        }
                        Err(e) => self.apps_status = Some(e),
                    }
                }
                Msg::LeftoversDone { removed, failed } => {
                    self.apps_busy = None;
                    self.apps_status = Some(match failed {
                        0 => tf!("Leftovers removed ({removed}). The folders are in the recycle bin."),
                        f => tf!("{removed} removed; {f} couldn't be (maybe they were in use or you said no)."),
                    });
                }
                Msg::Perf { status, startup, tweaks } => {
                    self.perf_busy = None;
                    if status.is_some() {
                        self.perf_status = status;
                    }
                    self.startup = startup;
                    self.tweaks = tweaks;
                }
            }
        }
        changed
    }

    pub fn view(&self) -> MaintView {
        let clean = self
            .clean
            .iter()
            .map(|c| CleanRow {
                label: c.id.label().into(),
                sub: c.id.sub().into(),
                size: c.measure.and_then(|m| m.bytes),
                measuring: c.measuring,
                partial: c.measure.is_some_and(|m| m.partial),
                admin: c.id.admin(),
                selected: c.selected,
            })
            .collect();
        let drives = self.drives.iter().map(|(_, label, free, total)| DriveRow { label: label.clone(), free: *free, total: *total }).collect();
        let disk = if let Some(scan) = &self.scan {
            Some(DiskView {
                path: scan.root.display().to_string(),
                total: 0,
                entries: Vec::new(),
                scanning: Some((scan.files.load(Ordering::Relaxed), scan.bytes.load(Ordering::Relaxed))),
                can_up: false,
                note: None,
            })
        } else {
            self.tree.as_ref().map(|tree| {
                let node = &tree.nodes[self.dir as usize];
                let mut note = self.disk_note.clone();
                if self.denied > 0 && note.is_none() {
                    note = Some(tf!("{} folders without permission aren't counted (they belong to Windows or other users).", self.denied));
                }
                DiskView {
                    path: tree.path(self.dir).display().to_string(),
                    total: node.size,
                    entries: self
                        .entries
                        .iter()
                        .map(|e| DiskEntry { name: e.name.clone(), size: e.size, is_dir: e.dir.is_some(), items: e.files })
                        .collect(),
                    scanning: None,
                    can_up: self.dir != 0,
                    note,
                }
            })
        };
        let disk = match (disk, &self.disk_note) {
            (None, Some(note)) => Some(DiskView { path: t!("Nothing analyzed").into(), note: Some(note.clone()), ..Default::default() }),
            (d, _) => d,
        };
        let startup = self
            .startup
            .iter()
            .map(|s| StartupRow { name: s.name.clone(), icon: s.icon(), command: s.command.clone(), enabled: s.enabled, admin: s.admin() })
            .collect();
        let offered = tweaks::offered();
        let tweaks = if self.tweaks.len() == offered.len() {
            offered
                .iter()
                .zip(&self.tweaks)
                .map(|(t, on)| TweakRow { label: tr(t.label).into(), sub: tr(t.sub).into(), on: *on, admin: t.admin() })
                .collect()
        } else {
            Vec::new()
        };
        let updates = self
            .updates
            .iter()
            .map(|(u, status)| UpdateRow { name: u.name.clone(), icon: u.icon.clone(), version: u.version.clone(), available: u.available.clone(), status: status.clone() })
            .collect();
        let dups = self
            .dups
            .iter()
            .map(|g| DupGroup {
                size: g.size,
                files: g
                    .files
                    .iter()
                    .map(|f| DupFile {
                        name: f.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
                        sub: f.parent().map(|p| p.display().to_string()).unwrap_or_default(),
                    })
                    .collect(),
            })
            .collect();
        let dup_busy = self.dup_scan.as_ref().map(|s| tf!("Looking for repeats… {} files seen", s.seen.load(Ordering::Relaxed)));
        let apps = self
            .apps
            .iter()
            .map(|(a, status)| AppRow {
                name: a.name.clone(),
                icon: a.icon.clone(),
                sub: if a.lost { t!("No longer on the disk: only the list entry is left").into() } else { match (a.publisher.is_empty(), a.version.is_empty()) {
                    (false, false) => tf!("{}, version {}", a.publisher, a.version),
                    (false, true) => a.publisher.clone(),
                    (true, false) => tf!("Version {}", a.version),
                    (true, true) => String::new(),
                } },
                size: a.size,
                status: status.clone(),
                lost: a.lost,
            })
            .collect();
        let leftovers = self.leftovers.as_ref().map(|(app, items)| Leftovers { app: app.clone(), items: items.iter().map(|i| (i.label(), i.size())).collect() });
        MaintView {
            dups,
            dup_scope: self.dup_scope.clone(),
            dup_busy,
            dup_status: self.dup_status.clone(),
            health: self.health.as_ref().map(health::Report::rows).unwrap_or_default(),
            health_busy: self.health_busy.clone(),
            health_status: self.health_status.clone(),
            apps,
            apps_busy: self.apps_busy.clone(),
            apps_status: self.apps_status.clone(),
            leftovers,
            updates,
            updates_checked: self.updates_checked.is_some(),
            updates_busy: self.updates_busy.clone(),
            updates_status: self.updates_status.clone(),
            clean,
            clean_busy: self.clean_busy.clone(),
            clean_status: self.clean_status.clone(),
            drives,
            disk,
            startup,
            tweaks,
            perf_busy: self.perf_busy.clone(),
            perf_status: self.perf_status.clone(),
        }
    }

    /// Looks for duplicates in this folder (from the right-click menu).
    pub fn duplicates_in(&mut self, folder: PathBuf) {
        let scope = tf!("In {}", folder.display());
        self.start_dups(vec![folder], scope);
    }

    fn start_dups(&mut self, roots: Vec<PathBuf>, scope: String) {
        if let Some(old) = self.dup_scan.take() {
            old.cancel.store(true, Ordering::Relaxed);
        }
        self.dup_generation += 1;
        let scan = DupScan { cancel: Arc::new(AtomicBool::new(false)), seen: Arc::new(AtomicU64::new(0)) };
        let (cancel, seen) = (scan.cancel.clone(), scan.seen.clone());
        self.dup_scan = Some(scan);
        self.dups.clear();
        self.dup_status = None;
        self.dup_scope = Some(scope);
        let (tx, waker, generation) = (self.tx.clone(), self.waker, self.dup_generation);
        std::thread::spawn(move || {
            let groups = dupes::find(&roots, dupes::MIN_SIZE, &seen, &cancel);
            if !cancel.load(Ordering::Relaxed) {
                let _ = tx.send(Msg::DupsFound { generation, groups });
                waker.wake();
            }
        });
    }

    fn dup_path(&self, g: u16, i: u16) -> Option<PathBuf> {
        self.dups.get(g as usize)?.files.get(i as usize).cloned()
    }

    fn read_health(&mut self) {
        self.health_busy = Some(t!("Asking Windows…").into());
        self.health_status = None;
        let (tx, waker) = (self.tx.clone(), self.waker);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Health(health::read()));
            waker.wake();
        });
    }

    fn read_apps(&mut self) {
        self.apps_busy = Some(t!("Reading the installed apps…").into());
        let (tx, waker) = (self.tx.clone(), self.waker);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::Apps(uninstall::list()));
            waker.wake();
        });
    }

    /// Opens the uninstaller, waits for the app to disappear (up to five minutes:
    /// some uninstallers carry on by themselves after closing) and looks for what
    /// it left.
    fn uninstall(&mut self, i: usize) {
        if self.apps_busy.is_some() {
            return;
        }
        let Some((app, status)) = self.apps.get_mut(i) else { return };
        if status.is_some() {
            return;
        }
        *status = Some(if app.lost { t!("Removing from the list…") } else { t!("Uninstalling…") }.into());
        let app = app.clone();
        self.apps_busy = Some(if app.lost { t!("Removing from the list…").into() } else { tf!("Uninstalling {}…", app.name) });
        self.apps_status = None;
        self.leftovers = None;
        let (tx, waker) = (self.tx.clone(), self.waker);
        std::thread::spawn(move || {
            let mut result = if app.lost { app.forget(&kyse_core::paths::data_dir().join("copias del registro")) } else { app.run_uninstaller() };
            if result.is_ok() {
                let start = Instant::now();
                while app.installed() && start.elapsed().as_secs() < 300 {
                    std::thread::sleep(std::time::Duration::from_secs(1));
                }
                if app.installed() {
                    result = Err(tf!("{} is still installed. If you canceled the uninstaller, that's fine.", app.name));
                }
            }
            let apps = uninstall::list();
            let result = result.map(|()| app.leftovers(&apps));
            let _ = tx.send(Msg::Uninstalled { name: app.name.clone(), result, apps });
            waker.wake();
        });
    }

    fn check_updates(&mut self) {
        self.updates_busy = Some(t!("Looking for new versions…").into());
        self.updates_status = None;
        let (tx, waker) = (self.tx.clone(), self.waker);
        std::thread::spawn(move || {
            let _ = tx.send(Msg::UpdatesFound(updates::check()));
            waker.wake();
        });
    }

    /// Updates these apps one after another, telling how far along it is.
    fn run_updates(&mut self, indices: Vec<usize>) {
        if self.updates_busy.is_some() || indices.is_empty() {
            return;
        }
        let jobs: Vec<(usize, updates::Update)> =
            indices.into_iter().filter_map(|i| self.updates.get(i).filter(|(_, s)| s.is_none()).map(|(u, _)| (i, u.clone()))).collect();
        if jobs.is_empty() {
            return;
        }
        self.updates_busy = Some(t!("Updating…").into());
        self.updates_status = None;
        let (tx, waker) = (self.tx.clone(), self.waker);
        std::thread::spawn(move || {
            let total = jobs.len();
            let (mut done, mut failed) = (0, 0);
            for (n, (index, u)) in jobs.into_iter().enumerate() {
                let busy = if total == 1 { tf!("Updating {}…", u.name) } else { tf!("Updating {} of {total}: {}…", n + 1, u.name) };
                let _ = tx.send(Msg::UpdateProgress { index, status: t!("Updating…").into(), busy: Some(busy) });
                waker.wake();
                let ok = updates::upgrade(&u.id);
                if ok {
                    done += 1;
                } else {
                    failed += 1;
                }
                let status = if ok { tf!("Updated to {}", u.available) } else { t!("Couldn't be updated").to_string() };
                let _ = tx.send(Msg::UpdateProgress { index, status, busy: None });
                waker.wake();
            }
            let _ = tx.send(Msg::UpdatesDone { done, failed });
            waker.wake();
        });
    }

    fn measure_all(&mut self) {
        self.measured_at = Some(Instant::now());
        for c in &mut self.clean {
            if c.measuring {
                continue;
            }
            c.measuring = true;
            let (id, tx, waker) = (c.id, self.tx.clone(), self.waker);
            // One thread per category: there are few and almost all of it is waiting for
            // the disk.
            std::thread::spawn(move || {
                let m = clean::measure(id);
                let _ = tx.send(Msg::Measured(id, m));
                waker.wake();
            });
        }
    }

    fn clean_selected(&mut self) {
        if self.clean_busy.is_some() {
            return;
        }
        let picked: Vec<CleanId> = self.clean.iter().filter(|c| c.selected).map(|c| c.id).collect();
        if picked.is_empty() {
            return;
        }
        self.clean_busy = Some(t!("Cleaning…").into());
        self.clean_status = None;
        let (tx, waker) = (self.tx.clone(), self.waker);
        std::thread::spawn(move || {
            let running = clean::running_processes();
            let mut notes = Vec::new();
            let mut freed = Freed::default();
            let (admin_ids, user_ids): (Vec<CleanId>, Vec<CleanId>) = picked.into_iter().partition(|id| id.admin());
            for id in user_ids {
                if let Some(exe) = id.blocking_process() {
                    if running.iter().any(|p| p == exe) {
                        notes.push(tf!("{} is open: close it to clean it.", browser_name(id)));
                        continue;
                    }
                }
                freed += clean::clean(id);
            }
            if !admin_ids.is_empty() {
                let lines: Vec<String> = admin_ids.iter().map(|id| format!("clean\t{}", id.key())).collect();
                match admin::run(&lines) {
                    Ok(out) => {
                        for line in out {
                            let p: Vec<&str> = line.split('\t').collect();
                            if let ["clean", _, bytes, files, skipped] = p.as_slice() {
                                freed += Freed {
                                    bytes: bytes.parse().unwrap_or(0),
                                    files: files.parse().unwrap_or(0),
                                    skipped: skipped.parse().unwrap_or(0),
                                };
                            }
                        }
                    }
                    Err(admin::Error::Cancelled) => notes.push(t!("The Windows part wasn't cleaned: permission is needed.").into()),
                    Err(admin::Error::Failed(e)) => notes.push(tf!("The Windows part wasn't cleaned: {e}")),
                }
            }
            let _ = tx.send(Msg::Cleaned { freed, notes });
            waker.wake();
        });
    }

    fn start_scan(&mut self, root: PathBuf) {
        if let Some(old) = self.scan.take() {
            old.cancel();
        }
        self.generation += 1;
        self.tree = None;
        self.entries.clear();
        self.disk_note = None;
        self.dir = 0;
        let (tx, waker) = (self.tx.clone(), self.waker);
        self.scan = Some(disk::Scan::start(root, move || {
            let _ = tx.send(Msg::DiskDone);
            waker.wake();
        }));
    }

    fn show_dir(&mut self, id: u32) {
        let Some(tree) = &self.tree else { return };
        if self.dir != id {
            self.disk_note = None;
        }
        self.dir = id;
        self.entries = tree.entries(id);
        self.denied = tree.denied_inside(id);
    }

    fn entry_path(&self, i: u16) -> Option<PathBuf> {
        let tree = self.tree.as_ref()?;
        let e = self.entries.get(i as usize)?;
        Some(match e.dir {
            Some(id) => tree.path(id),
            None => tree.path(self.dir).join(&e.name),
        })
    }

    fn recycle(&mut self, i: u16) {
        let (Some(path), Some(entry)) = (self.entry_path(i), self.entries.get(i as usize).cloned()) else { return };
        if is_protected(&path) {
            self.disk_note = Some(t!("Kyse doesn't move Windows or program folders to the recycle bin.").into());
            return;
        }
        let (tx, waker, generation, parent) = (self.tx.clone(), self.waker, self.generation, self.dir);
        std::thread::spawn(move || {
            send_to_recycle_bin(&path);
            let ok = !path.exists();
            let _ = tx.send(Msg::Recycled { generation, parent, entry, ok });
            waker.wake();
        });
    }

    fn toggle_startup(&mut self, i: u16) {
        if self.perf_busy.is_some() {
            return;
        }
        let Some(item) = self.startup.get(i as usize).cloned() else { return };
        let enable = !item.enabled;
        self.perf_busy = Some(if enable { tf!("Turning on {}…", item.name) } else { tf!("Turning off {}…", item.name) });
        self.perf_job(move || {
            if item.admin() {
                let line = format!("startup\t{}\t{}\t{}\t{}", item.root.key(), item.approved, item.value, u8::from(enable));
                match admin::run(&[line]) {
                    Ok(_) => None,
                    Err(admin::Error::Cancelled) => Some(t!("Not changed: permission is needed.").into()),
                    Err(admin::Error::Failed(e)) => Some(tf!("It didn't work: {e}")),
                }
            } else if startup::set_enabled(item.root, &item.approved, &item.value, enable) {
                None
            } else {
                Some(tf!("Couldn't change {}.", item.name))
            }
        });
    }

    fn toggle_tweak(&mut self, i: u16) {
        if self.perf_busy.is_some() {
            return;
        }
        let (Some(tweak), Some(&on)) = (tweaks::offered().get(i as usize).copied(), self.tweaks.get(i as usize)) else { return };
        let enable = !on;
        self.perf_busy = Some(if enable { tf!("Applying “{}”…", tr(tweak.label)) } else { tf!("Undoing “{}”…", tr(tweak.label)) });
        let store_path = self.store_path.clone();
        self.perf_job(move || {
            // The administrator part first: if the answer is no, nothing is touched.
            if tweak.admin() {
                let first = !tweaks::Store::load(&store_path).flag("restore_point");
                let mut lines = vec![format!("store\t{}", store_path.display())];
                if enable && first {
                    lines.push("restore-point".into());
                }
                lines.push(format!("tweak\t{}\t{}", tweak.key, u8::from(enable)));
                match admin::run(&lines) {
                    Ok(out) => {
                        if !out.iter().any(|l| l.starts_with("tweak\t") && l.ends_with("\tok")) {
                            return Some(tf!("“{}” couldn't be changed completely.", tr(tweak.label)));
                        }
                    }
                    Err(admin::Error::Cancelled) => return Some(t!("Not changed: permission is needed.").into()),
                    Err(admin::Error::Failed(e)) => return Some(tf!("It didn't work: {e}")),
                }
            }
            let mut store = tweaks::Store::load(&store_path);
            let ok = tweaks::run(tweak, enable, false, &mut store);
            store.save();
            if !ok {
                return Some(tf!("“{}” couldn't be changed completely.", tr(tweak.label)));
            }
            Some(if enable { tf!("“{}” applied. Turn it off to leave it as before.", tr(tweak.label)) } else { tf!("“{}” is back to how it was.", tr(tweak.label)) })
        });
    }

    /// Does `job` on a thread and then reads startup and tweaks again.
    fn perf_job(&mut self, job: impl FnOnce() -> Option<String> + Send + 'static) {
        let (tx, waker, store) = (self.tx.clone(), self.waker, self.store_path.clone());
        std::thread::spawn(move || {
            let status = job();
            let _ = tx.send(read_perf(status, &store));
            waker.wake();
        });
    }

    fn refresh_perf(&mut self, status: Option<String>) {
        self.perf_job(move || status);
    }
}

fn read_perf(status: Option<String>, store: &Path) -> Msg {
    let store = tweaks::Store::load(store);
    Msg::Perf { status, startup: startup::list(), tweaks: tweaks::offered().iter().map(|t| tweaks::is_on(t, &store)).collect() }
}

fn browser_name(id: CleanId) -> &'static str {
    match id {
        CleanId::Chrome => "Chrome",
        CleanId::Edge => "Edge",
        CleanId::Brave => "Brave",
        CleanId::Firefox => "Firefox",
        _ => t!("The app"),
    }
}

/// Folders that can't be sent to the Recycle Bin from here.
pub(crate) fn is_protected(path: &Path) -> bool {
    let p = path.to_string_lossy().to_lowercase();
    let under = |var: &str| std::env::var(var).is_ok_and(|d| !d.is_empty() && p.starts_with(&d.to_lowercase()));
    // Not the users' ones either, whole: inside them is fine.
    let whole = std::env::var("USERPROFILE").is_ok_and(|home| {
        let home = Path::new(&home);
        [home.to_path_buf(), home.join("AppData"), home.join(r"AppData\Local"), home.join(r"AppData\Roaming")]
            .iter()
            .chain(home.parent().map(Path::to_path_buf).iter())
            .any(|d| d.to_string_lossy().to_lowercase() == p)
    });
    path.parent().is_none() || whole || under("WINDIR") || under("ProgramFiles") || under("ProgramFiles(x86)") || under("ProgramData")
}

/// Opens File Explorer with the file or folder selected.
fn reveal(path: &Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe").raw_arg(format!("/select,\"{}\"", path.display())).spawn();
}

/// To the Recycle Bin, with the Windows confirmation (and its warning if it is
/// so big it would be deleted for good).
pub(crate) fn send_to_recycle_bin(path: &Path) {
    use windows::Win32::UI::Shell::{SHFileOperationW, FOF_ALLOWUNDO, FOF_WANTNUKEWARNING, FO_DELETE, SHFILEOPSTRUCTW};
    let from: Vec<u16> = path.as_os_str().encode_wide_nul2();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: windows::core::PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO.0 | FOF_WANTNUKEWARNING.0) as u16,
        ..Default::default()
    };
    unsafe {
        let _ = SHFileOperationW(&mut op);
    }
}

trait WideNul2 {
    fn encode_wide_nul2(&self) -> Vec<u16>;
}

impl WideNul2 for std::ffi::OsStr {
    /// UTF-16 with two NULs at the end (SHFileOperation path list).
    fn encode_wide_nul2(&self) -> Vec<u16> {
        use std::os::windows::ffi::OsStrExt;
        self.encode_wide().chain([0, 0]).collect()
    }
}

/// The Windows dialog for choosing a folder.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let options = dialog.GetOptions().ok()?;
        dialog.SetOptions(options | FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        let _ = dialog.SetTitle(&windows::core::HSTRING::from(title));
        dialog.Show(None).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_folders_are_protected() {
        if let Ok(win) = std::env::var("WINDIR") {
            assert!(is_protected(&Path::new(&win).join("System32")));
        }
        assert!(is_protected(Path::new("C:\\")));
        assert!(!is_protected(Path::new("D:\\Downloads\\video.mkv")));
        let home = PathBuf::from(std::env::var("USERPROFILE").unwrap());
        assert!(is_protected(&home) && is_protected(home.parent().unwrap()) && is_protected(&home.join("AppData")));
        assert!(!is_protected(&home.join(r"Downloads\video.mkv")));
    }
}
