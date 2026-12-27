// No console in release; in debug we keep it to see the logs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[macro_use]
extern crate kyse_core;
#[macro_use]
extern crate kyse_macros;

mod features;
mod icon;
mod platform;
mod setup;

use std::collections::HashSet;
use std::fs::{self, File};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use kyse_core::shortcuts::Shortcut;
use kyse_core::text::{pretty_hotkey, Transform};
use kyse_core::{awake_duration_label, paths, Config, IslandPosition, APP_NAME, APP_VERSION, AWAKE_DURATIONS};
use kyse_ui::{glyph, AppIcon, IconSource, PickerItem, PickerKind, QuickAction, Secondary, TimerView, Ui, UiEvent};
use global_hotkey::hotkey::HotKey;
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
use tray_icon::menu::{CheckMenuItem, IsMenuItem, Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use kyse_core::modules::Module;
use tray_icon::{TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Diagnostics::Debug::MessageBeep;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetForegroundWindow, GetMessageW, KillTimer, PostQuitMessage, SetTimer, TranslateMessage,
    MB_ICONASTERISK, MSG, WM_APP, WM_TIMER,
};

use features::auto_theme::AutoTheme;
use features::cleaning::Cleaning;
use features::clipboard_watch::ClipboardWatch;
use features::hooks::{HookConfig, HookEvent, Hooks};
use features::mouse::Mouse;
use features::sysmon::Monitor;
use features::screen_pick::{self, Mode, Picked};
use features::{accent_bar, accessory_battery, audio_devices, crop_lock, mouse_fx, quick_actions};
use features::pin_window::{self, Pins};
use features::quit_app::{self, Outcome};
use features::capture_editor::Done;
use features::{autostart, calendar, capture, downloads, explorer, file_locks, focus, keep_awake, laptop_battery, paste_plain, peek, processes, zone_picker, zones};
use features::audio_devices::OutputWatch;
use features::switch::Switch;
use features::desktops::{self, Target as DesktopTarget};
use features::bluetooth_audio::{self, Headset};
use features::notes::Notes;

fn main() -> Result<()> {
    // The copy with administrator permission does its tasks and leaves.
    if let Some(code) = features::maint::admin::from_args() {
        std::process::exit(code);
    }
    // The one that gives the taskbar back if Kyse closes badly.
    if let Some(code) = kyse_ui::taskbar::from_args() {
        std::process::exit(code);
    }
    // The helper that loads the taskbar DLL, the same.
    if let Some(code) = features::taskbar_look::from_args() {
        std::process::exit(code);
    }
    // Claude Code asks for its status line.
    if let Some(code) = features::claude_limits::from_args() {
        std::process::exit(code);
    }
    // An option of the right-click menu, with Kyse open or closed.
    if let Some(code) = features::context_menu::from_args() {
        std::process::exit(code);
    }
    // Install or remove Kyse: its own window, and nothing else.
    if let Some(code) = setup::from_args() {
        std::process::exit(code);
    }
    // Just updated: the old version is still closing.
    let updated = features::self_update::wait_for_old();
    platform::enable_dpi_awareness();
    kyse_core::modules::set_windows_10(platform::build().is_some_and(|b| b < 22000));
    let Some(_instance) = platform::SingleInstance::acquire() else {
        return Ok(()); // there already is an instance running
    };
    // It used to be called Boris: its folders become Kyse's.
    paths::migrate_legacy();
    init_logging();
    tracing::info!("{APP_NAME} {APP_VERSION} starting");
    // COM for audio (microphone, outputs) on this thread.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }

    // In case last time there was no chance to undo a rule's or a profile's
    // changes, or to give the taskbar back.
    undo_leftovers();
    kyse_ui::on_session_end(undo_leftovers);

    features::self_update::clean_up();
    setup::refresh_entry();
    let mut app = App::new(Config::load())?;
    if let Some(version) = updated {
        app.notify(glyph::SPARKLE, tf!("Kyse was updated to version {version}"));
    }
    if !app.cfg.welcomed {
        if let Some(ui) = &app.ui {
            ui.open_welcome();
        }
    }
    app.run();

    keep_awake::apply(false, false);
    tracing::info!("{APP_NAME} closed");
    Ok(())
}

/// Leaves Windows as it was before Kyse.
fn undo_leftovers() {
    features::automations::undo_leftovers();
    kyse_ui::taskbar::undo_leftovers();
}

fn init_logging() {
    let path = paths::log_file();
    let _ = fs::create_dir_all(paths::data_dir());
    let level = if cfg!(debug_assertions) { tracing::Level::DEBUG } else { tracing::Level::INFO };
    // The previous one is kept: if Kyse closed because of a failure, the reason is
    // there.
    let _ = fs::rename(&path, path.with_extension("old.log"));
    match File::create(&path) {
        Ok(file) => tracing_subscriber::fmt().with_max_level(level).with_writer(Mutex::new(file)).init(),
        Err(_) => tracing_subscriber::fmt().with_max_level(level).init(),
    }
    std::panic::set_hook(Box::new(|info| tracing::error!("panic: {info}")));
}

/// A custom function halfway through its questions.
struct FunctionAsk {
    ready: features::functions::Ready,
    input: Option<String>,
    /// The input text is asked for too.
    ask_text: bool,
    asked: Vec<(String, String)>,
}

impl FunctionAsk {
    fn answer(&mut self, text: String) {
        if self.ask_text && self.input.is_none() {
            self.input = Some(text);
        } else if let Some(name) = self.ready.ask.get(self.asked.len()) {
            self.asked.push((name.clone(), text));
        }
    }
}

/// Where the action chosen when creating a rule goes.
enum RuleTarget {
    /// A new rule with this "when".
    New(String),
    /// The rule with that number, if its "when" is still this one.
    Existing(usize, String),
    /// A profile, by its position.
    Profile(usize),
}

/// Tray menu checkbox tied to a boolean field of the configuration.
struct Check {
    item: CheckMenuItem,
    get: fn(&Config) -> bool,
    set: fn(&mut Config, bool),
    /// Text that depends on the configuration (e.g. the shortcut).
    label: Option<fn(&Config) -> String>,
}

macro_rules! check {
    ($cfg:expr, $text:expr, $($field:ident).+) => {
        Check {
            item: CheckMenuItem::new($text, true, $cfg.$($field).+, None),
            get: |c| c.$($field).+,
            set: |c, v| c.$($field).+ = v,
            label: None,
        }
    };
}

/// Menu of the tray icon (an alternative to the taskbar panel).
struct Items {
    checks: Vec<Check>,
    durations: Vec<(u32, CheckMenuItem)>,
    island_positions: Vec<(IslandPosition, CheckMenuItem)>,
    /// None and each profile.
    profiles: Vec<(Option<usize>, CheckMenuItem)>,
    settings: MenuItem,
    pause: MenuItem,
    unpin_all: MenuItem,
    copy_text: MenuItem,
    color_picker: MenuItem,
    screen_ruler: MenuItem,
    crop_lock: MenuItem,
    cleaning: MenuItem,
    open_config: MenuItem,
    reload: MenuItem,
    quit: MenuItem,
}

/// The tray menu, with only the installed features.
fn build_menu(cfg: &Config) -> Result<(Menu, Items)> {
    let mut checks = vec![
        check!(cfg, t!("Keep awake"), keep_awake.enabled),
        check!(cfg, t!("…and the screen on"), keep_awake.keep_display_on),
        Check { label: Some(|c| hotkey_label(t!("Paste as plain text"), &c.paste_plain.hotkey)), ..check!(cfg, "", paste_plain.enabled) },
        Check { label: Some(|c| hotkey_label(t!("Transform text"), &c.text_tools.upper)), ..check!(cfg, "", text_tools.enabled) },
        Check { label: Some(|c| hotkey_label(t!("Close the active app"), &c.quit_app.hotkey)), ..check!(cfg, "", quit_app.enabled) },
        Check { label: Some(|c| hotkey_label(t!("Pin window on top"), &c.pin_window.hotkey)), ..check!(cfg, "", pin_window.enabled) },
        check!(cfg, t!("Show the island"), island.enabled),
        check!(cfg, t!("Show what's playing"), island.show_media),
        check!(cfg, t!("Show the volume when it changes"), island.show_volume),
        check!(cfg, t!("Scroll over the island: volume (Ctrl: brightness)"), island.scroll_volume),
        check!(cfg, t!("Caps Lock and Num Lock alerts"), island.show_lock_keys),
        check!(cfg, t!("Microphone and camera in use"), island.show_privacy),
        check!(cfg, t!("Bluetooth headphones"), island.show_devices),
        check!(cfg, t!("File shelf"), island.shelf),
        check!(cfg, t!("Hide when there's nothing"), island.hide_when_idle),
        check!(cfg, t!("Hide in full screen"), island.hide_in_fullscreen),
        check!(cfg, t!("Hot corners"), hot_corners.enabled),
        check!(cfg, t!("Automatic dark mode"), auto_theme.enabled),
        check!(cfg, t!("Start with Windows"), start_with_windows),
    ];
    for check in &mut checks {
        if let Some(label) = check.label {
            check.item.set_text(label(cfg));
        }
    }
    let items = Items {
        checks,
        durations: AWAKE_DURATIONS
            .iter()
            .map(|&m| (m, CheckMenuItem::new(awake_duration_label(m), true, cfg.keep_awake.duration_minutes == m, None)))
            .collect(),
        island_positions: IslandPosition::ALL
            .iter()
            .map(|&p| (p, CheckMenuItem::new(p.label(), true, cfg.island.position == p, None)))
            .collect(),
        profiles: std::iter::once((None, t!("None|profile")))
            .chain(cfg.profiles.list.iter().enumerate().map(|(i, p)| (Some(i), p.name.as_str())))
            .map(|(i, name)| (i, CheckMenuItem::new(name, true, false, None)))
            .collect(),
        settings: MenuItem::new(t!("Settings…"), true, None),
        pause: MenuItem::new(tf!("Pause {APP_NAME}"), true, None),
        unpin_all: MenuItem::new(t!("Unpin windows"), false, None),
        copy_text: MenuItem::new(t!("Copy text from the screen"), true, None),
        color_picker: MenuItem::new(t!("Color picker"), true, None),
        screen_ruler: MenuItem::new(t!("Screen ruler"), true, None),
        crop_lock: MenuItem::new(t!("Crop and pin window"), true, None),
        cleaning: MenuItem::new(t!("Cleaning mode"), true, None),
        open_config: MenuItem::new(t!("Edit configuration…"), true, None),
        reload: MenuItem::new(t!("Reload configuration"), true, None),
        quit: MenuItem::new(t!("Exit"), true, None),
    };

    let c = |i: usize| &items.checks[i].item;
    let duration_menu = Submenu::new(t!("Duration"), true);
    for (_, item) in &items.durations {
        duration_menu.append(item)?;
    }
    let position_menu = Submenu::new(t!("Position"), true);
    for (_, item) in &items.island_positions {
        position_menu.append(item)?;
    }
    let profile_menu = Submenu::new(t!("Profile"), true);
    for (_, item) in &items.profiles {
        profile_menu.append(item)?;
    }
    // Only what is installed (Settings › Features).
    let has = |m: Module| cfg.installed(m);
    fn pick(list: Vec<(bool, &dyn IsMenuItem)>) -> Vec<&dyn IsMenuItem> {
        list.into_iter().filter(|(on, _)| *on).map(|(_, i)| i).collect()
    }
    let shortcuts = pick(vec![
        (has(Module::PastePlain), c(2)),
        (has(Module::TextTools), c(3)),
        (has(Module::QuitApp), c(4)),
        (has(Module::PinWindow), c(5)),
    ]);
    let island = pick(vec![
        (true, c(6)),
        (true, &position_menu),
        (true, c(7)),
        (true, c(8)),
        (true, c(9)),
        (true, c(10)),
        (true, c(11)),
        (true, c(12)),
        (has(Module::Shelf), c(13)),
        (true, c(14)),
        (true, c(15)),
    ]);
    let desktop = pick(vec![(has(Module::HotCorners), c(16)), (has(Module::AutoTheme), c(17))]);
    let tools = pick(vec![
        (has(Module::CopyText), &items.copy_text),
        (has(Module::ColorPicker), &items.color_picker),
        (has(Module::ScreenRuler), &items.screen_ruler),
        (has(Module::CropLock), &items.crop_lock),
        (has(Module::Cleaning), &items.cleaning),
    ]);
    let shortcuts_menu = Submenu::with_items(t!("Keyboard shortcuts"), true, &shortcuts)?;
    let island_menu = Submenu::with_items("Dynamic Island", true, &island)?;
    let desktop_menu = Submenu::with_items(t!("Desktop"), true, &desktop)?;
    let tools_menu = Submenu::with_items(t!("Tools"), true, &tools)?;
    let title = MenuItem::new(format!("{APP_NAME} {APP_VERSION}"), false, None);
    let (sep1, sep2, sep3, sep4) =
        (PredefinedMenuItem::separator(), PredefinedMenuItem::separator(), PredefinedMenuItem::separator(), PredefinedMenuItem::separator());
    let top = pick(vec![
        (true, &title),
        (true, &sep1),
        (has(Module::KeepAwake), c(0)),
        (has(Module::KeepAwake), &duration_menu),
        (has(Module::KeepAwake), c(1)),
        (has(Module::KeepAwake), &sep2),
        (has(Module::Profiles) && !cfg.profiles.list.is_empty(), &profile_menu),
        (!shortcuts.is_empty(), &shortcuts_menu),
        (has(Module::Island), &island_menu),
        (!desktop.is_empty(), &desktop_menu),
        (!tools.is_empty(), &tools_menu),
        (has(Module::PinWindow), &items.unpin_all),
        (true, &sep3),
        (true, c(18)),
        (true, &items.pause),
        (true, &items.settings),
        (true, &items.open_config),
        (true, &items.reload),
        (true, &sep4),
        (true, &items.quit),
    ]);
    let menu = Menu::new();
    menu.append_items(&top)?;
    Ok((menu, items))
}

/// What each registered global shortcut does.
#[derive(Clone, Copy)]
enum Binding {
    Paste(Transform),
    Quit,
    Pin,
    MuteMic,
    NextOutput,
    CopyText,
    ColorPicker,
    ScreenRuler,
    CropLock,
    Highlighter,
    ClipboardHistory,
    CommandBar,
    Processes,
    Notes,
    FileLocks,
    Capture,
    TextActions,
    Layouts,
    SendToZone,
    ShareToPhone,
    BulkRename,
    Reminders,
    ConvertImages,
    TidyDownloads,
    EjectUsb,
    AppTime,
    /// Brightness of all the monitors, in points.
    Brightness(i32),
    Monitors,
    ControlCenter,
    AllApps,
    PinCapture,
    ReceiveFromPhone,
    Bluetooth,
    GoToDesktop(DesktopTarget),
    /// Takes the window in front (and goes with it).
    MoveToDesktop(DesktopTarget),
    /// A custom function, by its position in the list.
    Function(usize),
}

/// Leaves a result in the main thread's queue and wakes it.
fn poster(tx: &mpsc::Sender<Job>, main_thread: u32) -> impl Fn(Job) -> bool + Clone + Send + 'static {
    let tx = tx.clone();
    move |job| {
        let ok = tx.send(job).is_ok();
        unsafe {
            let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                main_thread,
                WM_APP_WAKE,
                windows::Win32::Foundation::WPARAM(0),
                windows::Win32::Foundation::LPARAM(0),
            );
        }
        ok
    }
}

fn binding_for(shortcut: Shortcut) -> Binding {
    match shortcut {
        Shortcut::PastePlain => Binding::Paste(Transform::Plain),
        Shortcut::PasteUpper => Binding::Paste(Transform::Upper),
        Shortcut::PasteLower => Binding::Paste(Transform::Lower),
        Shortcut::PasteSingleLine => Binding::Paste(Transform::SingleLine),
        Shortcut::PinWindow => Binding::Pin,
        Shortcut::MuteMic => Binding::MuteMic,
        Shortcut::SwitchOutput => Binding::NextOutput,
        Shortcut::CopyText => Binding::CopyText,
        Shortcut::ColorPicker => Binding::ColorPicker,
        Shortcut::ScreenRuler => Binding::ScreenRuler,
        Shortcut::CropLock => Binding::CropLock,
        Shortcut::Highlighter => Binding::Highlighter,
        Shortcut::QuitApp => Binding::Quit,
        Shortcut::ClipboardHistory => Binding::ClipboardHistory,
        Shortcut::CommandBar => Binding::CommandBar,
        Shortcut::Processes => Binding::Processes,
        Shortcut::Notes => Binding::Notes,
        Shortcut::FileLocks => Binding::FileLocks,
        Shortcut::Capture => Binding::Capture,
        Shortcut::TextActions => Binding::TextActions,
        Shortcut::Layouts => Binding::Layouts,
        Shortcut::SendToZone => Binding::SendToZone,
        Shortcut::ShareToPhone => Binding::ShareToPhone,
        Shortcut::BulkRename => Binding::BulkRename,
        Shortcut::Reminders => Binding::Reminders,
        Shortcut::ConvertImages => Binding::ConvertImages,
        Shortcut::TidyDownloads => Binding::TidyDownloads,
        Shortcut::EjectUsb => Binding::EjectUsb,
        Shortcut::AppTime => Binding::AppTime,
        Shortcut::Brighter => Binding::Brightness(BRIGHTNESS_STEP),
        Shortcut::Darker => Binding::Brightness(-BRIGHTNESS_STEP),
        Shortcut::Monitors => Binding::Monitors,
        Shortcut::ControlCenter => Binding::ControlCenter,
        Shortcut::AllApps => Binding::AllApps,
        Shortcut::PinCapture => Binding::PinCapture,
        Shortcut::ReceiveFromPhone => Binding::ReceiveFromPhone,
        Shortcut::Bluetooth => Binding::Bluetooth,
        Shortcut::DesktopLeft => Binding::MoveToDesktop(DesktopTarget::Left),
        Shortcut::DesktopRight => Binding::MoveToDesktop(DesktopTarget::Right),
    }
}

/// Current phase of the timer.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Countdown,
    /// Pomodoro: work or break of round `n`.
    Work(u32),
    Break(u32),
}

struct RunningTimer {
    ends: Instant,
    phase: Phase,
}

/// Threshold of the accessory battery alert, and when it is rearmed.
const BATTERY_REARM: u8 = 25;

/// How much each press raises or lowers the brightness, in points.
const BRIGHTNESS_STEP: i32 = 10;

/// What a thread finishes and the main one shows.
enum Job {
    Found(features::search::Found),
    Stats(kyse_ui::SystemStats),
    Monitors(Vec<kyse_ui::MonitorInfo>, Vec<String>),
    /// A file the phone sent.
    Received(std::path::PathBuf),
    /// The headphones there are, and whether the list was asked for.
    Headsets(Vec<Headset>),
    Toast(features::notifications::Event),
    /// The apps the Copilot key can open.
    CopilotApps(Vec<kyse_ui::StartApp>),
    /// The places with the name that was typed.
    Places(String, Vec<kyse_core::weather::Place>),
    /// The weather that was asked for, or `None` if it couldn't be.
    Weather((f64, f64, bool), Option<kyse_core::weather::Weather>),
    /// The text read in some images.
    ImageText(Result<String>),
    /// Something went wrong (or there is something to say).
    Notice(char, String),
    Ejected(String, features::eject::Outcome),
    /// A reminder wanted again in a while.
    Snooze(String),
    /// What GitHub answered, and whether it was asked by hand.
    Update(anyhow::Result<Option<String>>, bool),
    /// That version was installed (or not).
    Updated(String, anyhow::Result<()>),
    /// An abbreviation was written: the one it replaces (if any) and the new one.
    Snippet(Option<kyse_core::Snippet>, kyse_core::Snippet),
    /// A capture came out of the editor.
    Edited(Done),
    /// The zones drawn for a display (identifier and name), or for all.
    Zones(Option<(String, String)>, Vec<kyse_core::zones::Zone>),
}

/// Thread message with which the hooks thread wakes the main loop.
const WM_APP_WAKE: u32 = WM_APP + 50;
/// From here on, the positions of custom functions in the text actions.
const FUNCTION_IDS: usize = 1000;
/// Rows of the profile editor that aren't actions.
const EDIT_NAME: &str = "\u{1}name";
const EDIT_ICON: &str = "\u{1}icon";

struct App {
    cfg: Config,
    items: Items,
    tray: TrayIcon,
    /// Light taskbar and paused: what the tray icon shows now.
    tray_look: (bool, bool),
    hotkeys: GlobalHotKeyManager,
    bindings: Vec<(HotKey, Binding)>,
    /// Settings is waiting for a new shortcut: ours are released.
    hotkeys_paused: bool,
    /// Shortcuts another app already had the last time they were registered.
    hotkey_conflicts: Vec<Shortcut>,
    ui: Option<Ui>,
    pins: Pins,
    hooks: Option<Hooks>,
    hook_events: Receiver<HookEvent>,
    auto_theme: AutoTheme,
    bar_look: features::taskbar_look::TaskbarLook,
    /// How many displays, and of what size, there were last time.
    screens_seen: (i32, i32, i32),
    /// End of the "keep awake" with a duration.
    awake_until: Option<Instant>,
    /// Program from `while_running` that keeps it awake now.
    awake_app: Option<String>,
    ticks: u32,
    main_thread: u32,
    mouse: Mouse,
    clipboard: Option<ClipboardWatch>,
    sysmon: Monitor,
    /// What is offered when creating a rule, and which one it goes to.
    rule_choices: Vec<features::automations::RuleChoice>,
    rule_target: Option<RuleTarget>,
    timer: Option<RunningTimer>,
    /// Win32 timer while the shortcut for closing the app is held.
    quit_hold: Option<usize>,
    /// The window that was in front when the hold began.
    quit_target: isize,
    cleaning: Option<Cleaning>,
    pick_tx: Sender<Picked>,
    pick_rx: Receiver<Picked>,
    /// Selected text copied by a thread (text actions).
    job_tx: mpsc::Sender<Job>,
    job_rx: Receiver<Job>,
    /// What the launcher searches and what each result does.
    search_tx: mpsc::Sender<features::search::Query>,
    search_hits: Vec<features::search::Hit>,
    /// The monitors from last time, and what each row of their list changes.
    monitors: (Vec<kyse_ui::MonitorInfo>, Vec<String>),
    monitor_changes: Vec<features::monitors::Change>,
    /// The apps in the Copilot key's list.
    copilot_apps: Vec<kyse_ui::StartApp>,
    /// The places in the open list, and what was last typed there.
    places: Vec<kyse_core::weather::Place>,
    place_typed: String,
    weather: features::weather::Watch,
    /// How the new version of Kyse is going, and whether it installs because it was
    /// asked for.
    update: kyse_ui::UpdateState,
    update_by_hand: bool,
    /// The headphones in the open list.
    headsets: Vec<Headset>,
    desktop_keys_warned: bool,
    text_tx: mpsc::Sender<Option<String>>,
    text_rx: Receiver<Option<String>>,
    /// The text and its actions while the launcher shows them.
    text_pending: Option<(String, Vec<kyse_core::text_actions::TextAction>)>,
    /// Custom functions: the folder, their alerts when done, the one waiting for
    /// typed text and the ones whose shortcut is taken.
    functions: features::functions::Library,
    function_tx: mpsc::Sender<features::functions::Outcome>,
    function_rx: Receiver<features::functions::Outcome>,
    function_ask: Option<FunctionAsk>,
    function_conflicts: Vec<String>,
    /// Taken shortcuts that are already in the log.
    hotkey_failures: std::cell::RefCell<std::collections::HashSet<String>>,
    layouts: features::window_layout::Layouts,
    /// Named window layouts ("Work", "Home").
    named_layouts: Vec<features::window_layout::Named>,
    app_switch: features::app_switch::AppSwitch,
    /// Files being renamed while the launcher is open.
    rename: Option<features::bulk_rename::Pending>,
    reminders: features::reminders::Reminders,
    /// The images to convert, what would be tidied and the disks in the list.
    pictures: Vec<std::path::PathBuf>,
    tidy: Option<features::tidy::Plan>,
    drives: Vec<features::eject::Drive>,
    app_time: features::app_time::AppTime,
    /// What is being sent to the phone (the server lives as long as this does).
    share: Option<features::share_phone::Share>,
    automations: features::automations::Automations,
    /// An automation asks for focus mode.
    wants: features::automations::Wants,
    /// Profile whose name is being changed (`None`: a new one).
    profile_edit: Option<usize>,
    /// Highlight clicks turned on with its shortcut (not saved).
    highlighting: bool,
    battery_rx: Receiver<Vec<(String, u8)>>,
    battery_on: Switch,
    toasts_on: Switch,
    /// AI limits already announced: when they reset and up to what percentage.
    limits_warned: std::collections::HashMap<String, (i64, u32)>,
    /// Accessories already announced (until they recharge).
    battery_warned: HashSet<String>,
    /// Quick note; created the first time it is opened.
    notes: Option<Notes>,
    downloads_rx: Receiver<String>,
    maint: features::maint::Maint,
    downloads_on: Switch,
    outputs: OutputWatch,
    /// Name of each process in the last list (for the alert when closing it).
    process_names: Vec<(u32, String)>,
    battery: laptop_battery::Watch,
    calendar: calendar::Calendar,
    watch: Option<features::watch::Watch>,
    agents: features::agents::Agents,
    /// The last thing sent to the open island (clipboard).
    island_clips: Vec<kyse_ui::Clip>,
    /// The last thing sent to the island about the next meeting.
    event_text: Option<String>,
    event_badge: Option<String>,
    event_list: Vec<kyse_ui::EventView>,
    /// Kyse paused: everything off without touching the saved configuration.
    paused: bool,
    /// Last time the configuration couldn't be saved.
    save_failed: bool,
}

impl App {
    fn new(mut cfg: Config) -> Result<Self> {
        cfg.enforce_removed();
        // A "for 1 h" doesn't survive restarting the app.
        if cfg.keep_awake.enabled && cfg.keep_awake.duration_minutes > 0 {
            cfg.keep_awake.enabled = false;
        }
        let (menu, items) = build_menu(&cfg)?;

        let tray_light = kyse_ui::light_taskbar();
        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip(APP_NAME)
            .with_icon(icon::tray_icon(tray_light, false))
            .build()
            .context("create the tray icon")?;

        let ui = match Ui::new(&cfg) {
            Ok(ui) => Some(ui),
            Err(err) => {
                tracing::error!("couldn't create the floating interface: {err:#}");
                None
            }
        };

        let main_thread = unsafe { GetCurrentThreadId() };
        let (hook_tx, hook_events) = mpsc::channel();
        let hooks = Hooks::spawn(hook_tx, main_thread, WM_APP_WAKE);
        let (pick_tx, pick_rx) = mpsc::channel();
        let (text_tx, text_rx) = mpsc::channel();
        let (job_tx, job_rx) = mpsc::channel();
        let (search_tx, search_rx) = mpsc::channel();
        let post = poster(&job_tx, main_thread);
        features::search::spawn(search_rx, move |found| post(Job::Found(found)));
        let (function_tx, function_rx) = mpsc::channel();
        let (battery_tx, battery_rx) = mpsc::channel();
        let battery_on = Switch::default();
        accessory_battery::spawn(battery_tx, main_thread, WM_APP_WAKE, battery_on.clone());
        let toasts_on = Switch::default();
        let post = poster(&job_tx, main_thread);
        features::notifications::spawn(toasts_on.clone(), move |event| post(Job::Toast(event)));
        let (downloads_tx, downloads_rx) = mpsc::channel();
        let downloads_on = Switch::default();
        downloads::spawn(downloads_tx, main_thread, WM_APP_WAKE, downloads_on.clone());
        let mut app = Self {
            cfg,
            items,
            tray,
            tray_look: (tray_light, false),
            hotkeys: GlobalHotKeyManager::new().context("hotkey manager")?,
            bindings: Vec::new(),
            hotkeys_paused: false,
            hotkey_conflicts: Vec::new(),
            ui,
            pins: Pins::default(),
            hooks,
            hook_events,
            auto_theme: AutoTheme::default(),
            bar_look: Default::default(),
            screens_seen: Default::default(),
            awake_until: None,
            awake_app: None,
            ticks: 0,
            main_thread,
            mouse: Mouse::default(),
            clipboard: ClipboardWatch::new(),
            sysmon: Monitor::default(),
            rule_choices: Vec::new(),
            rule_target: None,
            timer: None,
            quit_hold: None,
            quit_target: 0,
            cleaning: None,
            pick_tx,
            pick_rx,
            job_tx,
            job_rx,
            search_tx,
            search_hits: Vec::new(),
            monitors: Default::default(),
            monitor_changes: Vec::new(),
            copilot_apps: Vec::new(),
            places: Vec::new(),
            place_typed: String::new(),
            weather: Default::default(),
            update: kyse_ui::UpdateState::default(),
            update_by_hand: false,
            headsets: Vec::new(),
            desktop_keys_warned: false,
            text_tx,
            text_rx,
            text_pending: None,
            functions: Default::default(),
            function_tx,
            function_rx,
            function_ask: None,
            function_conflicts: Vec::new(),
            hotkey_failures: Default::default(),
            layouts: features::window_layout::Layouts::default(),
            named_layouts: features::window_layout::load_named(),
            app_switch: Default::default(),
            rename: None,
            reminders: features::reminders::Reminders::load(),
            pictures: Vec::new(),
            tidy: None,
            drives: Vec::new(),
            app_time: Default::default(),
            share: None,
            automations: Default::default(),
            wants: Default::default(),
            profile_edit: None,
            highlighting: false,
            battery_rx,
            battery_on,
            toasts_on,
            limits_warned: Default::default(),
            battery_warned: HashSet::new(),
            notes: None,
            downloads_rx,
            maint: features::maint::Maint::new(main_thread, WM_APP_WAKE),
            downloads_on,
            outputs: OutputWatch::default(),
            process_names: Vec::new(),
            battery: laptop_battery::Watch::default(),
            calendar: calendar::Calendar::default(),
            watch: None,
            agents: Default::default(),
            island_clips: Vec::new(),
            event_text: None,
            event_badge: None,
            event_list: Vec::new(),
            paused: false,
            save_failed: false,
        };
        app.apply_keep_awake();
        app.apply_system();
        app.apply_hotkeys();
        app.apply_hooks();
        if app.cfg.start_with_windows {
            // Rewrites the path in case the executable moved.
            if let Err(err) = autostart::apply(true) {
                tracing::warn!("autostart: {err:#}");
            }
        }
        // The same for the File Explorer menu.
        let menu = features::context_menu::shown(&app.cfg);
        std::thread::spawn(move || features::context_menu::apply(&menu));
        if let Err(err) = features::context_menu::listen(WM_APP_WAKE) {
            tracing::warn!("right-click menu: {err}");
        }
        app.notify(glyph::CHECK, tf!("{APP_NAME} is ready"));
        if let Some(ui) = &app.ui {
            ui.set_claude_limits(features::claude_limits::connected());
        }
        app.on_tick();
        Ok(app)
    }

    /// Win32 message loop. The tray, the shortcuts and the UI create windows on
    /// this thread, so their events arrive here.
    fn run(&mut self) {
        let mut msg = MSG::default();
        unsafe {
            let timer = SetTimer(None, 0, 1000, None);
            while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                if msg.hwnd.is_invalid() && msg.message == WM_TIMER && msg.wParam.0 == timer {
                    self.on_tick();
                    continue;
                }
                if msg.hwnd.is_invalid() && msg.message == WM_TIMER && Some(msg.wParam.0) == self.quit_hold {
                    self.on_quit_held();
                    continue;
                }
                if self.notes.as_ref().is_some_and(|n| n.pre_translate(&msg)) {
                    continue;
                }
                if features::snippet_editor::pre_translate(&msg) {
                    self.drain_events();
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
                self.drain_events();
                self.want_stats();
            }
            let _ = KillTimer(None, timer);
        }
        self.app_time.stop();
        self.pins.release_all();
        focus::apply(None);
        // Leaves the mouse as it was (acceleration, focus).
        self.mouse.apply(false, false, 0);
    }

    fn drain_events(&mut self) {
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            self.on_menu(event.id);
        }
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            let binding = self.bindings.iter().find(|(h, _)| h.id() == event.id).map(|(_, b)| *b);
            if event.state == HotKeyState::Released {
                // Letting go of the close shortcut early: nothing is closed.
                if matches!(binding, Some(Binding::Quit)) {
                    self.cancel_quit_hold();
                }
                continue;
            }
            if let Some(binding) = binding {
                self.run_binding(binding, true);
            }
        }
        while let Ok(name) = self.downloads_rx.try_recv() {
            self.notify(glyph::DOWNLOAD, tf!("Downloaded: {name}"));
        }
        if self.maint.poll() {
            self.push_maint();
        }
        while let Ok(outcome) = self.function_rx.try_recv() {
            use features::functions::Outcome;
            match outcome {
                Outcome::Notice(text) => self.notify(glyph::PUZZLE, text),
                Outcome::Failed(text) => {
                    tracing::warn!("custom function: {text}");
                    self.notify(glyph::WARNING, text);
                }
                Outcome::Quiet => {}
            }
        }
        while let Ok(text) = self.text_rx.try_recv() {
            self.show_text_actions(text);
        }
        while let Ok(picked) = self.pick_rx.try_recv() {
            self.on_picked(picked);
        }
        while let Ok(levels) = self.battery_rx.try_recv() {
            self.on_battery(levels);
        }
        if self.clipboard.as_ref().is_some_and(ClipboardWatch::take_cleaned) {
            self.notify(glyph::LINK, t!("Link copied without tracking"));
        }
        while let Ok(event) = self.hook_events.try_recv() {
            self.on_hook(event);
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            // Double click on the tray icon: Settings.
            if matches!(event, TrayIconEvent::DoubleClick { .. }) {
                if let Some(ui) = &self.ui {
                    ui.open_settings();
                }
            }
            // Without the taskbar button, a click on the icon opens the quick panel.
            let left_up = matches!(
                event,
                TrayIconEvent::Click { button: tray_icon::MouseButton::Left, button_state: tray_icon::MouseButtonState::Up, .. }
            );
            if left_up && !self.cfg.taskbar.launcher {
                if let Some(ui) = &self.ui {
                    ui.toggle_panel();
                }
            }
        }
        while let Some(event) = self.ui.as_ref().and_then(Ui::poll_event) {
            match event {
                UiEvent::ConfigChanged(cfg) => self.update_config(cfg),
                UiEvent::OpenConfigFile => self.open_config_file(),
                UiEvent::OpenLogFile => {
                    if !platform::open_text(&paths::log_file()) {
                        self.notify(glyph::WARNING, t!("Couldn't open the log"));
                    }
                }
                UiEvent::OpenLink(url) => {
                    if !platform::open(url, None) {
                        self.notify(glyph::WARNING, tf!("Couldn't open {}", url));
                    }
                }
                UiEvent::Unpin(id) => self.unpin(id),
                UiEvent::ExportConfig => match features::config_io::export(&self.cfg) {
                    Ok(Some(_)) => self.notify(glyph::SAVE, t!("Settings exported")),
                    Ok(None) => {}
                    Err(err) => {
                        tracing::warn!("export: {err:#}");
                        self.notify(glyph::WARNING, t!("Couldn't export the settings"));
                    }
                },
                UiEvent::ImportConfig => match features::config_io::import() {
                    Ok(Some(cfg)) => {
                        self.update_config(cfg);
                        self.notify(glyph::FOLDER, t!("Settings imported"));
                    }
                    Ok(None) => {}
                    Err(err) => {
                        tracing::warn!("import: {err:#}");
                        self.notify(glyph::WARNING, t!("That file isn't a Kyse configuration"));
                    }
                },
                UiEvent::ResetConfig => {
                    if features::config_io::confirm_reset() {
                        // Like a new installation: only the "Essentials" preset.
                        let mut cfg = Config { language: self.cfg.language, welcomed: true, ..Config::default() };
                        cfg.use_preset(kyse_core::modules::Preset::Essentials);
                        self.update_config(cfg);
                        self.notify(glyph::REFRESH, t!("Default settings"));
                    }
                }
                UiEvent::OpenDataFolder => {
                    if !platform::open(&paths::config_dir().display().to_string(), None) {
                        self.notify(glyph::WARNING, t!("Couldn't open the folder"));
                    }
                }
                UiEvent::Quick(action) => self.quick(action),
                UiEvent::PauseHotkeys(paused) => {
                    self.hotkeys_paused = paused;
                    self.apply_hotkeys();
                }
                UiEvent::TogglePause => self.toggle_pause(),
                UiEvent::PasteCalendar => self.paste_calendar(),
                UiEvent::PickCopilotApp => self.pick_copilot_app(),
                UiEvent::PickCity => {
                    self.places.clear();
                    self.place_typed.clear();
                    if let Some(ui) = &self.ui {
                        ui.toggle_picker(PickerKind::City, Vec::new());
                    }
                }
                UiEvent::SelfUpdate => self.update_button(),
                UiEvent::WatchPick => self.pick(Mode::Watch),
                UiEvent::RestoreWindows => {
                    let text = match self.layouts.restore_now() {
                        None => t!("There's nothing to rearrange with these screens yet").to_string(),
                        Some(0) => t!("The windows were already in place").to_string(),
                        Some(1) => t!("1 window rearranged").to_string(),
                        Some(n) => tf!("{n} windows rearranged"),
                    };
                    self.notify(glyph::MONITOR, text);
                }
                UiEvent::Maint(action) => {
                    self.maint.on_action(action);
                    self.push_maint();
                }
                UiEvent::WatchStop => {
                    self.watch = None;
                    if let Some(ui) = &self.ui {
                        ui.set_watch(None);
                    }
                }
                UiEvent::RunShortcut(shortcut) => self.run_binding(binding_for(shortcut), false),
                UiEvent::Picked(kind, id) => self.on_picked_item(kind, id),
                UiEvent::PickerSecondary(PickerKind::Clipboard, id, action) => {
                    if let Some(clipboard) = &self.clipboard {
                        match action {
                            Secondary::Pin => clipboard.toggle_pin(id),
                            Secondary::Delete => clipboard.delete(id),
                        }
                    }
                    if let Some(ui) = &self.ui {
                        ui.update_picker(PickerKind::Clipboard, self.clipboard_items());
                    }
                }
                UiEvent::PickerSecondary(PickerKind::Layouts, id, Secondary::Delete) => {
                    if (id as usize) < self.named_layouts.len() {
                        let gone = self.named_layouts.remove(id as usize);
                        features::window_layout::save_named(&self.named_layouts);
                        self.notify(glyph::DELETE, tf!("“{}” deleted", gone.name));
                    }
                    if let Some(ui) = &self.ui {
                        ui.update_picker(PickerKind::Layouts, self.layout_items());
                    }
                }
                UiEvent::PickerSecondary(PickerKind::Reminders, id, Secondary::Delete) => {
                    if let Some(gone) = self.reminders.remove(id as usize) {
                        self.notify(glyph::DELETE, tf!("“{}” deleted|reminder", gone.text));
                    }
                    if let Some(ui) = &self.ui {
                        ui.update_picker(PickerKind::Reminders, self.reminders.rows(calendar::now_utc()));
                    }
                }
                UiEvent::PickerSecondary(..) => {}
                UiEvent::PickerCreated(PickerKind::Reminders, text) => match kyse_core::reminders::parse(&text) {
                    Some((when, what)) => self.add_reminder(when, &what),
                    None => self.notify(glyph::INFO, t!("Type when and what: in 20 min take the pizza out")),
                },
                UiEvent::Snooze(text) => self.snooze(&text),
                UiEvent::PickerCreated(PickerKind::Layouts, name) => self.save_layout(&name),
                UiEvent::PickerCreated(PickerKind::CopilotApp, text) => {
                    let text = text.trim().to_string();
                    // "claude.ai" is a link too.
                    let bare = !text.contains([':', '\\', '/', '%', ' ']) && text.contains('.') && !text.ends_with(".exe");
                    self.set_copilot_app(if bare { format!("https://{text}") } else { text.clone() }, text);
                }
                UiEvent::PickerCreated(PickerKind::Rename, pattern) => self.apply_rename(&pattern),
                UiEvent::PickerCreated(PickerKind::RuleWhen, text) => self.rule_part(PickerKind::RuleWhen, kyse_core::automations::when_from_words(&text)),
                UiEvent::PickerCreated(PickerKind::RuleDo, text) => self.rule_part(PickerKind::RuleDo, kyse_core::automations::do_from_words(&text)),
                UiEvent::PickerCreated(PickerKind::Ask, text) => {
                    if let Some(ask) = &mut self.function_ask {
                        ask.answer(text);
                        self.next_function_step();
                    }
                }
                UiEvent::Function(action) => self.on_function(action),
                UiEvent::PickerCreated(PickerKind::Profile, text) => self.rule_part(PickerKind::Profile, kyse_core::automations::do_from_words(&text)),
                UiEvent::PickerCreated(PickerKind::ProfileName, name) => self.on_profile_name(&name),
                UiEvent::SetProfile(index) => self.set_profile(index),
                UiEvent::Profile(action) => self.on_profile(action),
                UiEvent::UsePreset(preset) => self.use_preset(preset),
                UiEvent::NewRule => self.new_rule(),
                UiEvent::AddRuleAction(i) => self.add_rule_action(i),
                UiEvent::EditSnippet(index) => self.edit_snippet(index),
                UiEvent::DrawZones(screen) => self.draw_zones(screen),
                UiEvent::PickerCreated(..) => {}
                UiEvent::PickerQuery(PickerKind::Rename, pattern) => {
                    if let (Some(ui), Some(pending)) = (&self.ui, &self.rename) {
                        ui.update_picker(PickerKind::Rename, pending.rows(&pattern));
                    }
                }
                UiEvent::PickerQuery(PickerKind::Commands, text) => self.search(text),
                UiEvent::PickerQuery(PickerKind::City, text) => self.place_typed = text.trim().to_string(),
                UiEvent::PickerQuery(..) => {}
                UiEvent::ClaudeLimits => self.toggle_claude_limits(),
                UiEvent::CopyCode(code) => self.copy_code(code),
                UiEvent::StopSharing => {
                    if self.share.take().is_some() {
                        self.notify(glyph::PHONE, t!("No longer shared with your phone"));
                    }
                }
                UiEvent::ShareFiles(paths) => self.share_files(paths),
                UiEvent::Idle => {
                    if self.maint.rest() {
                        self.push_maint();
                    }
                }
                UiEvent::Quit => unsafe { PostQuitMessage(0) },
            }
        }
        while let Ok(job) = self.job_rx.try_recv() {
            self.on_job(job);
        }
        while let Some((item, paths)) = features::context_menu::next_request() {
            self.on_right_click(item, paths);
        }
    }

    /// An option of the right-click menu, on what was selected.
    fn on_right_click(&mut self, item: kyse_core::MenuItem, paths: Vec<std::path::PathBuf>) {
        use kyse_core::MenuItem as M;
        tracing::info!("right-click menu: {} on {}", item.id(), paths.len());
        match item {
            M::WhoUses => self.show_file_locks(paths),
            M::ToPhone => self.share_files(paths),
            M::ToShelf => {
                if let Some(ui) = &self.ui {
                    ui.add_to_shelf(paths);
                }
            }
            M::Rename => self.start_rename(paths),
            M::ConvertImage => self.show_images(paths),
            M::CopyText => {
                let pictures = features::images::pictures(paths);
                let post = poster(&self.job_tx, self.main_thread);
                std::thread::spawn(move || post(Job::ImageText(screen_pick::image_text(&pictures))));
            }
            M::SortFiles => {
                if let Some(folder) = paths.into_iter().next() {
                    match features::empty_folder::check(&folder) {
                        Ok(folder) => self.show_plan(features::tidy::Plan::in_folder(folder)),
                        Err(why) => self.notify(glyph::WARNING, why),
                    }
                }
            }
            M::Duplicates => {
                if let Some(folder) = paths.into_iter().next() {
                    self.maint.duplicates_in(folder);
                    if let Some(ui) = &self.ui {
                        ui.open_duplicates();
                    }
                }
            }
            // Those are done where they are chosen, without going through here.
            M::IntoNewFolder | M::EmptyFolder | M::UnpackFolder | M::EmptySubfolders => {}
        }
    }

    /// What a mouse side button does.
    fn side_button(&mut self, action: kyse_core::ButtonAction) {
        use kyse_core::ButtonAction as A;
        use windows::Win32::UI::Input::KeyboardAndMouse as vk;
        let letter = |c: u8| vk::VIRTUAL_KEY(u16::from(c));
        let keys: &[vk::VIRTUAL_KEY] = match action {
            A::Normal => return,
            A::PastePlain => return self.run_binding(Binding::Paste(Transform::Plain), false),
            A::ClipboardHistory => return self.run_binding(Binding::ClipboardHistory, false),
            A::MuteMic => return self.run_binding(Binding::MuteMic, false),
            A::Capture => return self.run_binding(Binding::Capture, false),
            A::CommandBar => return self.run_binding(Binding::CommandBar, false),
            A::Copy => &[vk::VK_CONTROL, letter(b'C')],
            A::Paste => &[vk::VK_CONTROL, letter(b'V')],
            A::CloseTab => &[vk::VK_CONTROL, letter(b'W')],
            A::PlayPause => &[vk::VK_MEDIA_PLAY_PAUSE],
            A::NextTrack => &[vk::VK_MEDIA_NEXT_TRACK],
            A::PreviousTrack => &[vk::VK_MEDIA_PREV_TRACK],
            A::TaskView => &[vk::VK_LWIN, vk::VK_TAB],
            A::Desktop => &[vk::VK_LWIN, letter(b'D')],
        };
        paste_plain::press(keys);
    }

    /// What the Copilot key does.
    fn set_update(&mut self, state: kyse_ui::UpdateState) {
        self.update = state.clone();
        if let Some(ui) = &self.ui {
            ui.set_update(state);
        }
    }

    /// Every minute: check once a day and, if it installs itself, open again when
    /// nobody is there and nothing is half done.
    fn update_tick(&mut self) {
        use kyse_core::SelfUpdate;
        use kyse_ui::UpdateState as S;
        if self.cfg.updates == SelfUpdate::Off || self.paused {
            return;
        }
        if let S::Ready(version) = &self.update {
            let free = self.timer.is_none() && !self.cfg.keep_awake.enabled && self.awake_app.is_none();
            if self.cfg.updates == SelfUpdate::Auto && free && features::app_time::idle_seconds() > 300 && !kyse_ui::fullscreen_active() {
                self.reopen_updated(&version.clone());
            }
            return;
        }
        let busy = matches!(self.update, S::Checking | S::Installing(_));
        if !busy && features::self_update::due(calendar::now_utc()) {
            self.look_for_update(false);
        }
    }

    fn look_for_update(&mut self, by_hand: bool) {
        // The daily check goes unnoticed as long as there is nothing to say.
        if by_hand {
            self.set_update(kyse_ui::UpdateState::Checking);
        }
        let post = poster(&self.job_tx, self.main_thread);
        std::thread::spawn(move || {
            post(Job::Update(features::self_update::check(calendar::now_utc()), by_hand));
        });
    }

    fn on_update_found(&mut self, found: anyhow::Result<Option<String>>, by_hand: bool) {
        use kyse_ui::UpdateState as S;
        match found {
            Ok(Some(version)) => {
                if self.cfg.updates == kyse_core::SelfUpdate::Auto {
                    self.install_update(version, false);
                    return;
                }
                // With Settings in front it is already visible: alerts are for the daily check.
                if !by_hand {
                    self.notify(glyph::DOWNLOAD, tf!("There is a new version of Kyse, {version}: see Settings › About"));
                }
                self.set_update(S::Available(version));
            }
            Ok(None) if by_hand => self.set_update(S::UpToDate),
            Ok(None) => {}
            Err(err) => {
                tracing::info!("couldn't check for new versions: {err:#}");
                if by_hand {
                    self.set_update(S::Offline);
                }
            }
        }
    }

    /// The About button does whatever is due at each moment.
    fn update_button(&mut self) {
        use kyse_ui::UpdateState as S;
        match self.update.clone() {
            S::Checking | S::Installing(_) => {}
            S::Available(version) | S::Failed(version) => self.install_update(version, true),
            S::Ready(version) => self.reopen_updated(&version),
            S::Idle | S::UpToDate | S::Offline => self.look_for_update(true),
        }
    }

    fn install_update(&mut self, version: String, by_hand: bool) {
        self.update_by_hand = by_hand;
        self.set_update(kyse_ui::UpdateState::Installing(version.clone()));
        let post = poster(&self.job_tx, self.main_thread);
        std::thread::spawn(move || {
            let done = features::self_update::install(&version);
            post(Job::Updated(version, done));
        });
    }

    fn on_updated(&mut self, version: String, done: anyhow::Result<()>) {
        match done {
            Ok(()) => {
                tracing::info!("version {version} installed");
                self.set_update(kyse_ui::UpdateState::Ready(version.clone()));
                if self.update_by_hand {
                    self.reopen_updated(&version);
                } else {
                    self.notify(glyph::DOWNLOAD, tf!("Kyse {version} is installed: it will be used next time it opens"));
                }
            }
            Err(err) => {
                tracing::warn!("couldn't install version {version}: {err:#}");
                self.set_update(kyse_ui::UpdateState::Failed(version));
            }
        }
    }

    fn reopen_updated(&mut self, version: &str) {
        match features::self_update::reopen(version) {
            Ok(()) => unsafe { PostQuitMessage(0) },
            Err(err) => {
                tracing::warn!("couldn't open the new version: {err:#}");
                self.set_update(kyse_ui::UpdateState::Failed(version.to_string()));
            }
        }
    }

    fn copilot_key(&mut self, action: kyse_core::CopilotKey) {
        use kyse_core::{ButtonAction, CopilotKey as K};
        match action {
            // The hook does these.
            K::Normal | K::Nothing | K::RightCtrl | K::ContextMenu => {}
            K::Open if self.cfg.input.copilot_open.is_empty() => self.pick_copilot_app(),
            K::Open => {
                let target = features::text_actions::expand_env(&self.cfg.input.copilot_open);
                if !platform::open(&target, None) {
                    self.notify(glyph::WARNING, tf!("Couldn't open {}", self.cfg.input.copilot_open_name));
                }
            }
            K::CopyText => self.run_binding(Binding::CopyText, false),
            K::Notes => self.run_binding(Binding::Notes, false),
            K::CommandBar => self.side_button(ButtonAction::CommandBar),
            K::ClipboardHistory => self.side_button(ButtonAction::ClipboardHistory),
            K::PastePlain => self.side_button(ButtonAction::PastePlain),
            K::Capture => self.side_button(ButtonAction::Capture),
            K::MuteMic => self.side_button(ButtonAction::MuteMic),
            K::PlayPause => self.side_button(ButtonAction::PlayPause),
            K::NextTrack => self.side_button(ButtonAction::NextTrack),
            K::TaskView => self.side_button(ButtonAction::TaskView),
            K::Desktop => self.side_button(ButtonAction::Desktop),
        }
    }

    /// The list of apps for the Copilot key (reading it takes a moment).
    fn pick_copilot_app(&self) {
        self.in_background(|post| {
            let mut apps = kyse_ui::start_apps();
            apps.sort_by(|a, b| a.key.cmp(&b.key));
            post(Job::CopilotApps(apps));
        });
    }

    fn set_copilot_app(&mut self, target: String, name: String) {
        let mut cfg = self.cfg.clone();
        cfg.input.copilot_key = kyse_core::CopilotKey::Open;
        self.notify_app([IconSource::File(target.clone())], glyph::CHECK, tf!("The Copilot key opens {name}"));
        cfg.input.copilot_open = target;
        cfg.input.copilot_open_name = name;
        self.update_config(cfg);
    }

    fn on_hook(&mut self, event: HookEvent) {
        match event {
            HookEvent::LockKey { caps, on } => {
                let text = match (caps, on) {
                    (true, true) => t!("Caps Lock on"),
                    (true, false) => t!("Caps Lock off"),
                    (false, true) => t!("Num Lock on"),
                    (false, false) => t!("Num Lock off"),
                };
                self.notify(glyph::KEYBOARD, text);
            }
            HookEvent::Pressed(at) => {
                if let Some(ui) = &self.ui {
                    ui.pressed(at);
                }
            }
            HookEvent::Drag(active) => {
                if let Some(ui) = &self.ui {
                    ui.set_dragging(active);
                }
            }
            HookEvent::CleaningExit => self.stop_cleaning(),
            HookEvent::Accent(Some((choices, i))) => accent_bar::show(choices, i),
            HookEvent::Accent(None) => accent_bar::hide(),
            HookEvent::FindMouse => mouse_fx::find_mouse(),
            HookEvent::ClickDown { pt, right } => mouse_fx::click_down(pt, right),
            HookEvent::ClickMove(pt) => mouse_fx::click_move(pt),
            HookEvent::ClickUp => mouse_fx::click_up(),
            HookEvent::ZoneDrag { pt, shift } => zones::drag(pt, shift, &self.cfg.zones),
            HookEvent::ZoneDrop { pt, shift } => zones::drop(pt, shift, &self.cfg.zones),
            HookEvent::AppWindows { back } => {
                self.app_switch.next(back);
            }
            HookEvent::Button(action) => self.side_button(action),
            HookEvent::Copilot(action) => self.copilot_key(action),
            HookEvent::Sheet(show) => {
                if let Some(ui) = &self.ui {
                    ui.show_sheet(if show { features::shortcut_sheet::for_foreground() } else { None });
                }
            }
            HookEvent::Peek => {
                if peek::is_open() {
                    peek::close();
                } else {
                    peek::toggle(explorer::selection());
                }
            }
        }
    }

    /// Every second: end of the timer, programs that keep the PC awake and the
    /// automatic theme. Sends Settings what the maintenance pages show.
    fn push_maint(&self) {
        if let Some(ui) = &self.ui {
            ui.set_maint(self.maint.view());
        }
    }

    fn on_tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
        if self.ticks % 60 == 59 {
            self.update_tick();
        }
        if self.ticks.is_multiple_of(2) {
            self.refresh_tray_icon();
        }
        if self.maint.scanning() {
            self.push_maint();
        }
        if self.cfg.installed(Module::RestoreWindows) && !self.paused {
            if let Some(n) = self.layouts.tick(self.cfg.zones.restore_windows) {
                let text = if n == 1 { t!("1 window back in place").to_string() } else { tf!("{n} windows back in place") };
                self.notify(glyph::MONITOR, text);
            }
        }
        self.tick_automations();
        self.tick_reminders();
        if self.ticks.is_multiple_of(5) {
            if self.cfg.tools.app_time && self.cfg.installed(Module::AppTime) && !self.paused {
                self.app_time.tick();
            } else {
                self.app_time.stop();
            }
        }
        if self.ticks.is_multiple_of(2) {
            self.refresh_functions();
        }
        if self.share.as_ref().is_some_and(|s| s.idle()) {
            self.share = None;
            if let Some(ui) = &self.ui {
                ui.hide_qr();
            }
            self.notify(glyph::PHONE, t!("Sharing stopped: nobody downloaded anything for a while"));
        }
        if self.ticks.is_multiple_of(10) {
            self.tick_calendar();
        }
        self.tick_island_pages();
        if self.ticks.is_multiple_of(3) && !self.paused && self.cfg.island.laptop_battery && self.cfg.island.notices_on() {
            if let Some(notice) = self.battery.poll() {
                use laptop_battery::{pretty_time, Notice};
                let (icon, text) = match notice {
                    Notice::Plugged(p) => (glyph::BATTERY_CHARGING, tf!("Charging: {p}%")),
                    Notice::Unplugged(p, Some(left)) => (glyph::BATTERY_FULL, tf!("On battery: {p}%, {} left", pretty_time(left))),
                    Notice::Unplugged(p, None) => (glyph::BATTERY_FULL, tf!("On battery: {p}%")),
                    Notice::Low(p) => (glyph::BATTERY_LOW, tf!("Low battery: {p}%. Plug in the laptop")),
                };
                self.notify(icon, text);
            }
        }
        if self.awake_until.is_some_and(|t| Instant::now() >= t) {
            let mut cfg = self.cfg.clone();
            cfg.keep_awake.enabled = false;
            self.update_config(cfg);
            self.notify(glyph::MOON, t!("Keep awake: time's up"));
        }
        if self.ticks % 5 == 1 && !self.paused {
            let running = keep_awake::running_any(&self.cfg.keep_awake.while_running);
            if running != self.awake_app {
                if let (Some(exe), false) = (&running, self.cfg.keep_awake.enabled) {
                    let name = quit_app::pretty_name(exe.trim_end_matches(".exe").trim_end_matches(".EXE"));
                    let stem = exe.rsplit_once('.').map_or(exe.as_str(), |(n, _)| n).to_string();
                    self.notify_app([IconSource::Program(stem)], glyph::COFFEE, tf!("Awake while {name} is open"));
                }
                self.awake_app = running;
                self.apply_keep_awake();
            }
        }
        // Pinned windows that were closed or lost their "always on top".
        if self.ticks.is_multiple_of(2) && self.pins.prune() {
            self.publish_pins();
        }
        // Headphones or speakers just connected: the sound moves to them.
        if self.cfg.audio.follow_new_output && !self.paused && self.ticks.is_multiple_of(2) {
            if let Some((id, name)) = self.outputs.poll() {
                match audio_devices::set_default_output(&id) {
                    Ok(()) => self.notify(glyph::HEADPHONES, tf!("Sound through {name}")),
                    Err(err) => tracing::warn!("follow the new output: {err:#}"),
                }
            }
        }
        self.tick_timer();
        self.tick_screens();
        self.tick_bar_look();
        if self.cleaning.as_ref().is_some_and(Cleaning::finished) {
            self.stop_cleaning();
        }
        self.want_stats();
        self.tick_weather();
        self.tick_places();
        if self.ticks % 30 == 1 && !self.paused && self.wants.theme.is_none() {
            if let Some(light) = self.auto_theme.tick(&self.cfg.auto_theme) {
                let (icon, text) = if light { (glyph::SUN, t!("Light mode")) } else { (glyph::MOON, t!("Dark mode")) };
                self.notify(icon, text);
            }
        }
    }

    fn widgets_on(&self) -> bool {
        self.cfg.widgets.enabled && self.cfg.installed(Module::Widgets) && !self.paused
    }

    /// Asks for the weather, if it is time.
    fn tick_weather(&mut self) {
        let on = self.widgets_on();
        let (wanted, changed) = self.weather.due(on.then_some(&self.cfg.widgets));
        if let (Some(ui), true) = (&self.ui, changed) {
            ui.set_weather(None);
        }
        if let Some(wanted) = wanted {
            self.in_background(move |post| {
                post(Job::Weather(wanted, features::weather::ask(wanted)));
            });
        }
    }

    /// Looks for the city that was typed, once typing stops for a moment.
    fn tick_places(&mut self) {
        let name = std::mem::take(&mut self.place_typed);
        if name.chars().count() >= 2 {
            self.in_background(move |post| {
                let places = features::weather::find(&name);
                post(Job::Places(name, places));
            });
        }
    }

    fn on_places(&mut self, name: &str, places: Vec<kyse_core::weather::Place>) {
        // Something else was typed meanwhile: its answer is on its way.
        if !self.place_typed.is_empty() && self.place_typed != name {
            return;
        }
        let row = |(i, p): (usize, &kyse_core::weather::Place)| PickerItem::new(glyph::CLOUD, p.name.clone(), p.region.clone(), i as u64);
        let rows = places.iter().enumerate().map(row).collect();
        self.places = places;
        if let Some(ui) = &self.ui {
            ui.update_picker(PickerKind::City, rows);
        }
    }

    /// Measures the system while it is in view: in the panel, on the island or in
    /// its widget.
    fn want_stats(&mut self) {
        let Some(ui) = &self.ui else { return };
        let rest = &self.cfg.island.rest;
        let island = self.cfg.island.enabled && (rest.stats() || ui.island_wants_stats());
        let panel = self.cfg.tools.monitor_in_panel && ui.panel_open();
        // The graphics card costs a bit more: only if it is being shown.
        let gpu = island && (rest.gpu || ui.island_showing(kyse_core::IslandPage::System));
        let post = || {
            let post = poster(&self.job_tx, self.main_thread);
            move |stats| post(Job::Stats(stats))
        };
        let widget = self.widgets_on() && self.cfg.widgets.system;
        self.sysmon.want((island || panel || widget).then_some(gpu), post);
    }

    /// What the rules and the profile ask for now, without touching the
    /// configuration.
    fn apply_wants(&mut self, wants: &features::automations::Wants) {
        let old = std::mem::replace(
            &mut self.wants,
            wants.lasting(),
        );
        if wants.focus != old.focus {
            self.publish_timer();
        }
        if wants.keep_awake != old.keep_awake {
            self.apply_keep_awake();
        }
        if wants.normal_bar != old.normal_bar {
            self.tick_bar_look();
        }
        if wants.theme.is_none() && old.theme.is_some() {
            // The automatic mode is in charge again.
            self.auto_theme = AutoTheme::default();
        }
        if let Some(ui) = &self.ui {
            ui.set_plain_bar(wants.normal_bar);
            ui.set_dock_hidden(wants.hide_dock);
            ui.set_island_hidden(wants.hide_island);
            ui.set_profile(wants.profile.clone());
        }
        if wants.profile != old.profile {
            self.sync_menu();
            match (&wants.profile, &old.profile) {
                (Some(name), _) => {
                    let icon = self.cfg.profiles.find(name).map_or(glyph::PROFILE, |p| kyse_ui::profile_glyph(p.icon));
                    self.notify(icon, tf!("{name} profile"));
                }
                (None, Some(name)) if !self.paused => self.notify(glyph::PROFILE, tf!("{name} profile off")),
                _ => {}
            }
        }
    }

    /// Applies the profile chosen by hand (or removes the current one).
    fn set_profile(&mut self, index: Option<usize>) {
        let mut cfg = self.cfg.clone();
        cfg.profiles.active = index.and_then(|i| cfg.profiles.list.get(i)).map(|p| p.name.clone()).unwrap_or_default();
        self.automations.chosen();
        self.update_config(cfg);
        self.tick_automations();
    }

    fn tick_automations(&mut self) {
        if let Some(wants) = self.automations.tick(
            &self.cfg.automations,
            self.cfg.installed(Module::Automations) && !self.paused,
            &self.cfg.profiles,
            self.cfg.installed(Module::Profiles) && !self.paused,
        ) {
            self.apply_wants(&wants);
            for text in wants.notices {
                self.notify(glyph::AUTOMATION, text);
            }
            for (name, set) in wants.monitors {
                let which = match &name {
                    None => Some(kyse_ui::WhichMonitor::Main),
                    Some(name) => features::monitors::find(name).map(kyse_ui::WhichMonitor::One),
                };
                if let (Some(ui), Some(which)) = (&self.ui, which) {
                    ui.set_monitor(which, set);
                }
            }
            for id in wants.functions {
                // Nobody asked for it right now: whatever is selected isn't touched.
                self.run_function(&id, Some(String::new()), false);
            }
            for name in wants.windows {
                match self.named_layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&name)) {
                    Some(i) => self.apply_layout(i),
                    None => self.notify(glyph::WARNING, tf!("There's no layout called “{name}”")),
                }
            }
        }
    }

    /// Buttons in Settings › Profiles.
    fn on_profile(&mut self, action: kyse_ui::ProfileAction) {
        use kyse_ui::ProfileAction as A;
        match action {
            A::New => self.ask_profile_name(None),
            A::Edit(i) => self.edit_profile(i),
            A::Delete(i) => {
                let Some(profile) = self.cfg.profiles.list.get(i) else { return };
                let text = tf!("The “{}” profile will be deleted.", profile.name);
                if !features::config_io::confirm(t!("Delete the profile"), &text, false) {
                    return;
                }
                let mut cfg = self.cfg.clone();
                let gone = cfg.profiles.list.remove(i);
                if cfg.profiles.active.eq_ignore_ascii_case(&gone.name) {
                    cfg.profiles.active.clear();
                }
                self.update_config(cfg);
            }
            A::Samples => {
                let mut cfg = self.cfg.clone();
                cfg.profiles.list = kyse_core::ProfilesConfig::samples();
                self.update_config(cfg);
            }
        }
    }

    /// Asks for the name of a new profile or of an existing one.
    fn ask_profile_name(&mut self, index: Option<usize>) {
        self.profile_edit = index;
        let title = if index.is_some() { t!("Rename to") } else { t!("Create the profile") };
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::ProfileName, vec![PickerItem::new(glyph::PROFILE, title, "", PickerItem::CREATE)]);
        }
    }

    fn on_profile_name(&mut self, name: &str) {
        let name = name.trim();
        if name.is_empty() {
            return;
        }
        let mut cfg = self.cfg.clone();
        let index = match self.profile_edit {
            Some(i) => {
                let old = cfg.profiles.list.get(i).map(|p| p.name.clone()).unwrap_or_default();
                if old == name {
                    return self.edit_profile(i);
                }
                // Only the capitals change: it doesn't clash with itself.
                let new = if old.eq_ignore_ascii_case(name) { name.to_string() } else { cfg.profiles.free_name(name) };
                cfg.rename_profile(i, &new);
                i
            }
            None => {
                let name = cfg.profiles.free_name(name);
                cfg.profiles.list.push(kyse_core::Profile { name, ..Default::default() });
                cfg.profiles.list.len() - 1
            }
        };
        self.update_config(cfg);
        self.edit_profile(index);
    }

    /// What a profile does: chosen in the launcher, which stays open.
    fn edit_profile(&mut self, index: usize) {
        use features::automations::RuleChoice;
        let Some(profile) = self.cfg.profiles.list.get(index).cloned() else { return };
        let mut list = self.current_actions(&profile.actions);
        list.push(RuleChoice::new(glyph::RENAME, t!("Rename"), profile.name.clone(), EDIT_NAME));
        list.push(RuleChoice::new(kyse_ui::profile_glyph(profile.icon), t!("Change the icon"), t!("Goes to the next one"), EDIT_ICON));
        list.extend(self.rule_do_choices(false, &profile.actions).into_iter().filter(|c| !c.value.starts_with("profile:")));
        self.rule_target = Some(RuleTarget::Profile(index));
        self.rule_choices = list;
        self.show_rule_choices(PickerKind::Profile);
    }

    /// An action chosen for the profile: it is added, or removed if it was already
    /// there.
    fn profile_part(&mut self, index: usize, text: String) {
        if text == EDIT_NAME {
            return self.ask_profile_name(Some(index));
        }
        let mut cfg = self.cfg.clone();
        let Some(profile) = cfg.profiles.list.get_mut(index) else { return };
        if text == EDIT_ICON {
            let all = kyse_core::ProfileIcon::ALL;
            let i = all.iter().position(|i| *i == profile.icon).unwrap_or(0);
            profile.icon = all[(i + 1) % all.len()];
        } else {
            toggle_action(&mut profile.actions, text);
        }
        self.update_config(cfg);
        self.edit_profile(index);
    }

    /// The actions already there, to remove them.
    fn current_actions(&self, actions: &[String]) -> Vec<features::automations::RuleChoice> {
        use kyse_core::automations::Do;
        let name = |a: &String| Do::parse(a).map_or_else(|| a.clone(), |d| d.describe());
        actions
            .iter()
            .map(|a| features::automations::RuleChoice::new(glyph::DELETE, tf!("Remove “{}”", name(a)), t!("Does it now"), a.clone()))
            .collect()
    }

    /// Leaves only the features of a preset, if confirmed.
    fn use_preset(&mut self, preset: kyse_core::modules::Preset) {
        if self.cfg.preset() == Some(preset) {
            return;
        }
        // In the welcome there is nothing to give up yet.
        if !self.cfg.welcomed {
            let mut cfg = self.cfg.clone();
            cfg.use_preset(preset);
            return self.update_config(cfg);
        }
        let gone: Vec<&str> = Module::offered().filter(|m| self.cfg.installed(*m) && !preset.has(*m)).map(|m| m.label()).collect();
        if !gone.is_empty() {
            let text = tf!(
                "{n} features will be removed: {list}.\n\nTheir settings are kept and you can install them again whenever you want. Continue?",
                n = gone.len(),
                list = gone.join(", ")
            );
            if !features::config_io::confirm(&tf!("“{}” list", preset.label()), &text, false) {
                return;
            }
        }
        let mut cfg = self.cfg.clone();
        cfg.use_preset(preset);
        self.update_config(cfg);
        self.notify(glyph::APPS, tf!("“{}” list in use", preset.label()));
    }

    /// Places the windows as in a saved layout.
    fn apply_layout(&self, index: usize) {
        let Some(layout) = self.named_layouts.get(index) else { return };
        let (moved, missing) = layout.apply();
        let mut text = match moved {
            0 => tf!("“{}”: the windows were already like that", layout.name),
            1 => tf!("“{}”: 1 window arranged", layout.name),
            n => tf!("“{}”: {n} windows arranged", layout.name),
        };
        if missing > 0 {
            text.push_str(&tf!(" ({missing} not open)"));
        }
        self.notify(glyph::MONITOR, text);
    }

    fn on_menu(&mut self, id: MenuId) {
        let items = &self.items;
        if let Some((i, _)) = items.profiles.iter().find(|(_, item)| id == *item.id()) {
            let i = *i;
            return self.set_profile(i);
        }
        if id == *items.quit.id() {
            unsafe { PostQuitMessage(0) };
            return;
        }
        if id == *items.pause.id() {
            self.toggle_pause();
            return;
        }
        if id == *items.unpin_all.id() {
            self.unpin(None);
            return;
        }
        if id == *items.settings.id() {
            if let Some(ui) = &self.ui {
                ui.open_settings();
            }
            return;
        }
        if id == *items.copy_text.id() {
            self.quick(QuickAction::CopyText);
            return;
        }
        if id == *items.color_picker.id() {
            self.pick(Mode::Color);
            return;
        }
        if id == *items.screen_ruler.id() {
            self.pick(Mode::Ruler);
            return;
        }
        if id == *items.crop_lock.id() {
            self.start_crop();
            return;
        }
        if id == *items.cleaning.id() {
            self.quick(QuickAction::Cleaning);
            return;
        }
        if id == *items.open_config.id() {
            self.open_config_file();
            return;
        }
        if id == *items.reload.id() {
            match Config::reread() {
                Ok(cfg) => {
                    self.update_config(cfg);
                    self.notify(glyph::CHECK, t!("Configuration reloaded"));
                }
                Err(err) => {
                    tracing::warn!("reload the configuration: {err:#}");
                    self.notify(glyph::WARNING, t!("The file has an error: keeping the previous configuration"));
                }
            }
            return;
        }

        let mut cfg = self.cfg.clone();
        if let Some(check) = items.checks.iter().find(|c| id == *c.item.id()) {
            (check.set)(&mut cfg, check.item.is_checked());
        } else if let Some((minutes, _)) = items.durations.iter().find(|(_, item)| id == *item.id()) {
            cfg.keep_awake.duration_minutes = *minutes;
        } else if let Some((position, _)) = items.island_positions.iter().find(|(_, item)| id == *item.id()) {
            cfg.island.position = *position;
        } else {
            return;
        }
        self.update_config(cfg);
    }

    /// Single entry point for changing the configuration (tray, panel or reload):
    /// applies only what changed, saves it and syncs the UI.
    fn update_config(&mut self, mut new: Config) {
        new.enforce_removed();
        if new.start_with_windows != self.cfg.start_with_windows {
            if let Err(err) = autostart::apply(new.start_with_windows) {
                tracing::warn!("autostart: {err:#}");
                new.start_with_windows = self.cfg.start_with_windows;
                self.notify(glyph::WARNING, t!("Couldn't change starting with Windows"));
            }
        }
        kyse_core::i18n::set_language(new.language);
        let menu = features::context_menu::shown(&new);
        // Its texts are in the language of Kyse.
        if (menu != features::context_menu::shown(&self.cfg) || new.language != self.cfg.language) && !features::context_menu::apply(&menu) {
            self.notify(glyph::WARNING, t!("Couldn't change the File Explorer menu"));
        }
        let old = std::mem::replace(&mut self.cfg, new);
        let (was, now) = (&old.input, &self.cfg.input);
        if now.copilot_key == kyse_core::CopilotKey::Open && was.copilot_key != now.copilot_key && now.copilot_open.is_empty() {
            self.pick_copilot_app();
        }

        let (was, now) = (&old.keep_awake, &self.cfg.keep_awake);
        if was != now {
            let restarted = now.enabled && (!was.enabled || was.duration_minutes != now.duration_minutes);
            // When the time runs out, that has its own alert.
            let time_up = self.awake_until.is_some_and(|t| Instant::now() >= t);
            if !now.enabled {
                self.awake_until = None;
            } else if restarted {
                self.awake_until = (now.duration_minutes > 0)
                    .then(|| Instant::now() + Duration::from_secs(now.duration_minutes as u64 * 60));
            }
            self.apply_keep_awake();
            if restarted {
                let text = match now.duration_minutes {
                    0 => t!("Keep awake: on").to_string(),
                    m => tf!("Awake for {}", awake_duration_label(m)),
                };
                self.notify(glyph::COFFEE, text);
            } else if was.enabled && !now.enabled && !time_up {
                self.notify(glyph::MOON, t!("Keep awake: off"));
            }
        }
        let (was, now) = (&old.timer, &self.cfg.timer);
        if was != now {
            if now.running && (!was.running || was.minutes != now.minutes) {
                self.start_timer();
            } else if !now.running && self.timer.take().is_some() {
                self.notify(glyph::STOPWATCH, t!("Timer stopped"));
                self.publish_timer();
            } else if was.focus_dnd != now.focus_dnd {
                self.publish_timer();
            }
        }
        if !self.cfg.installed(kyse_core::modules::Module::PinCapture) {
            features::pin_capture::close_all();
        }
        let functions_changed = old.functions != self.cfg.functions;
        let hotkeys_changed =
            Shortcut::ALL.iter().any(|s| s.get(&old) != s.get(&self.cfg) || s.active(&old) != s.active(&self.cfg));
        if !self.cfg.input.mouse_highlighter && self.highlighting {
            self.highlighting = false;
            mouse_fx::stop_highlighting();
        }
        if self.paused {
            self.apply_live();
        } else {
            if hotkeys_changed || functions_changed {
                self.apply_hotkeys();
            }
            self.apply_hooks();
            self.apply_system();
        }
        if functions_changed {
            self.push_functions();
        }
        if old.bar != self.cfg.bar {
            if self.cfg.bar.enabled && !old.bar.enabled && features::taskbar_look::rival_running() {
                self.notify(glyph::WARNING, t!("TranslucentTB is open: close one of the two"));
            }
            self.tick_bar_look();
        }
        if old.auto_theme != self.cfg.auto_theme {
            self.auto_theme = AutoTheme::default();
            if let Some(light) = self.auto_theme.tick(&self.cfg.auto_theme) {
                self.notify(if light { glyph::SUN } else { glyph::MOON }, if light { t!("Light mode") } else { t!("Dark mode") });
            }
        }

        let names = |c: &Config| c.profiles.list.iter().map(|p| p.name.clone()).collect::<Vec<_>>();
        if old.removed != self.cfg.removed || old.language != self.cfg.language || names(&old) != names(&self.cfg) {
            // What was removed leaves the tray: the menu is rebuilt.
            match build_menu(&self.cfg) {
                Ok((menu, items)) => {
                    self.tray.set_menu(Some(Box::new(menu)));
                    self.items = items;
                    // What the new menu doesn't know: the pause and the pinned windows.
                    if self.paused {
                        self.items.pause.set_text(tf!("Resume {APP_NAME}"));
                    }
                    self.publish_pins();
                }
                Err(err) => tracing::warn!("tray menu: {err:#}"),
            }
        }
        self.sync_menu();
        if let Some(ui) = &self.ui {
            ui.set_config(&self.cfg);
            ui.set_awake_until(self.awake_until);
        }
        match self.cfg.save() {
            Ok(()) => self.save_failed = false,
            Err(err) => {
                tracing::warn!("couldn't save the configuration: {err:#}");
                // Once: otherwise it would come up with every change.
                if !std::mem::replace(&mut self.save_failed, true) {
                    self.notify(glyph::WARNING, t!("Couldn't save the settings: they will be lost when Kyse closes"));
                }
            }
        }
    }

    fn apply_keep_awake(&self) {
        let on = !self.paused && (self.cfg.keep_awake.enabled || self.awake_app.is_some() || self.wants.keep_awake);
        keep_awake::apply(on, self.cfg.keep_awake.keep_display_on);
    }

    fn apply_hooks(&mut self) {
        let island = &self.cfg.island;
        let input = &self.cfg.input;
        let cfg = HookConfig {
            lock_keys: island.notices_on() && island.show_lock_keys,
            corners: self.cfg.hot_corners.enabled.then(|| self.cfg.hot_corners.clone()),
            drags: island.enabled && island.shelf,
            snippets: if input.snippets_enabled { input.snippets.clone() } else { Vec::new() },
            click_filter_ms: input.click_filter.then_some(input.click_filter_ms.clamp(10, 300)),
            key_filter_ms: input.key_filter.then_some(input.key_filter_ms.clamp(10, 300)),
            cleaning: self.cleaning.is_some(),
            quick_accent: input.quick_accent,
            find_mouse: input.find_mouse,
            highlight_clicks: input.mouse_highlighter && self.highlighting,
            zones: self.cfg.zones.enabled,
            peek: self.cfg.clipboard.peek.then_some(self.cfg.clipboard.peek_key),
            alt_drag: input.alt_drag,
            app_windows: input.app_windows,
            shortcut_sheet: input.shortcut_sheet,
            side_buttons: [input.back_button, input.forward_button],
            copilot: input.copilot_key,
            presses: self.cfg.dock.enabled && self.cfg.dock.minimize != kyse_core::MinimizeEffect::Windows,
        };
        if let Some(hooks) = &mut self.hooks {
            hooks.configure(cfg);
        }
    }

    fn quit_foreground(&self) {
        let app = foreground_icon();
        match quit_app::quit_foreground() {
            Outcome::Closing(name) => self.notify_app(app, glyph::CLOSE, tf!("Closing {name}")),
            Outcome::Denied(name) => self.notify(glyph::WARNING, tf!("{name} runs as administrator")),
            Outcome::Ignored => {}
        }
    }

    fn toggle_pin(&mut self) {
        let app = foreground_icon();
        match self.pins.toggle_foreground() {
            pin_window::Outcome::Pinned(name) => self.notify_app(app, glyph::PIN, tf!("{name}: always on top")),
            pin_window::Outcome::Unpinned(name) => self.notify_app(app, glyph::UNPIN, tf!("{name}: no longer pinned")),
            pin_window::Outcome::Denied(name) => self.notify_app(app, glyph::WARNING, tf!("{name} runs as administrator")),
            pin_window::Outcome::Ignored => {}
        }
        self.publish_pins();
    }

    /// Releases a pinned window (or all of them) from Settings or the tray.
    fn unpin(&mut self, id: Option<isize>) {
        match id {
            Some(id) => {
                if let Some(name) = self.pins.release(id) {
                    self.notify(glyph::UNPIN, tf!("{name}: no longer pinned"));
                }
            }
            None => {
                let n = self.pins.count();
                self.pins.release_all();
                if n > 0 {
                    let text = if n == 1 { t!("1 window unpinned").to_string() } else { tf!("{n} windows unpinned") };
                    self.notify(glyph::UNPIN, text);
                }
            }
        }
        self.publish_pins();
    }

    /// Tells the island, Settings and the tray which windows are still pinned.
    fn publish_pins(&mut self) {
        let list = self.pins.list();
        let n = list.len();
        self.items.unpin_all.set_enabled(n > 0);
        self.items.unpin_all.set_text(if n > 0 { tf!("Unpin windows ({n})") } else { t!("Unpin windows").into() });
        if let Some(ui) = &self.ui {
            ui.set_pinned(list.into_iter().map(|(id, app, title)| kyse_ui::PinnedWindow { id, app, title }).collect());
        }
    }

    /// Registers the global shortcuts again according to the configuration.
    fn apply_hotkeys(&mut self) {
        for (old, _) in self.bindings.drain(..) {
            let _ = self.hotkeys.unregister(old);
        }
        if self.hotkeys_paused {
            return;
        }
        let c = self.cfg.clone();
        let mut conflicts = Vec::new();
        for shortcut in Shortcut::ALL.into_iter().filter(|s| s.active(&c)) {
            let text = shortcut.get(&c);
            match self.register_hotkey(text) {
                Some(hotkey) => self.bindings.push((hotkey, binding_for(shortcut))),
                None => conflicts.push(shortcut),
            }
        }
        if c.desktops.enabled && c.installed(Module::VirtualDesktops) {
            let mut taken = 0;
            for n in 1..=9u8 {
                for shift in [false, true] {
                    let Some(text) = c.desktops.keys.combo(n, shift) else { continue };
                    let target = DesktopTarget::Number(usize::from(n) - 1);
                    match self.register_hotkey(&text) {
                        Some(hotkey) => self.bindings.push((hotkey, if shift { Binding::MoveToDesktop(target) } else { Binding::GoToDesktop(target) })),
                        None => taken += 1,
                    }
                }
            }
            if taken > 0 && !self.desktop_keys_warned {
                self.desktop_keys_warned = true;
                self.notify(glyph::WARNING, t!("Another app uses the desktop keys: choose others in Settings › Windows"));
            }
        } else {
            self.desktop_keys_warned = false;
        }
        self.function_conflicts.clear();
        if c.functions.enabled {
            for (i, item) in self.functions.list.iter().enumerate() {
                let Ok(f) = &item.function else { continue };
                if f.hotkey.is_empty() || !c.functions.is_on(&item.id) {
                    continue;
                }
                match self.register_hotkey(&f.hotkey) {
                    Some(hotkey) => self.bindings.push((hotkey, Binding::Function(i))),
                    None => self.function_conflicts.push(item.id.clone()),
                }
            }
        }
        // Alert only about the ones that weren't failing already (otherwise every
        // change would repeat the same one).
        let new: Vec<Shortcut> = conflicts.iter().copied().filter(|s| !self.hotkey_conflicts.contains(s)).collect();
        match new.as_slice() {
            [] => {}
            [one] => self.notify(
                glyph::WARNING,
                tf!("Another app already uses {}: change it in Settings › Shortcuts", pretty_hotkey(one.get(&c))),
            ),
            many => self.notify(glyph::WARNING, tf!("Other apps already use {} shortcuts: change them in Settings › Shortcuts", many.len())),
        }
        if let Some(ui) = &self.ui {
            ui.set_hotkey_conflicts(conflicts.clone());
        }
        self.hotkey_conflicts = conflicts;
    }

    /// Registers a shortcut; `None` if it isn't valid or another app already has
    /// it.
    fn register_hotkey(&self, text: &str) -> Option<HotKey> {
        let hotkey: HotKey = match text.parse() {
            Ok(h) => h,
            Err(err) => {
                tracing::warn!("invalid shortcut {text:?}: {err}");
                return None;
            }
        };
        match self.hotkeys.register(hotkey) {
            Ok(()) => {
                self.hotkey_failures.borrow_mut().remove(text);
                Some(hotkey)
            }
            Err(err) => {
                // It is retried every time something changes: it is logged only once.
                if self.hotkey_failures.borrow_mut().insert(text.to_string()) {
                    tracing::warn!("couldn't register {text:?}: {err}");
                }
                None
            }
        }
    }

    /// Reflects `self.cfg` in the tray menu's checkboxes.
    fn sync_menu(&self) {
        let (i, c) = (&self.items, &self.cfg);
        for check in &i.checks {
            check.item.set_checked((check.get)(c));
            if let Some(label) = check.label {
                check.item.set_text(label(c));
            }
        }
        for (minutes, item) in &i.durations {
            item.set_checked(c.keep_awake.duration_minutes == *minutes);
        }
        for (position, item) in &i.island_positions {
            item.set_checked(c.island.position == *position);
        }
        let active = self.wants.profile.as_ref().and_then(|name| c.profiles.list.iter().position(|p| p.name == *name));
        for (i, item) in &i.profiles {
            item.set_checked(*i == active);
        }
    }

    /// Settings that live outside the hooks: mouse, clipboard and battery.
    fn apply_system(&mut self) {
        let input = &self.cfg.input;
        self.mouse.apply(input.no_acceleration, input.focus_follows_mouse, input.focus_delay_ms);
        if let Some(clipboard) = &self.clipboard {
            clipboard.set_enabled(self.cfg.clipboard.clean_urls);
        }
        let island = &self.cfg.island;
        let shown = island.enabled && (island.rest.accessories || island.pages.contains(&kyse_core::IslandPage::System));
        let widget = self.widgets_on() && self.cfg.widgets.batteries;
        let battery = !self.paused && (shown || widget || (island.notices_on() && island.battery_alerts));
        self.toasts_on.set(!self.paused && island.notices_on() && island.notifications);
        self.battery_on.set(battery);
        if let Some(clipboard) = &self.clipboard {
            if self.paused {
                clipboard.set_recording(false);
            } else {
                clipboard.set_history(self.cfg.clipboard.history, self.cfg.clipboard.history_size as usize, self.cfg.clipboard.history_images);
            }
        }
        let downloads = self.cfg.island.notices_on() && self.cfg.island.downloads;
        self.downloads_on.set(downloads);
        if !self.cfg.audio.follow_new_output {
            self.outputs.reset();
        }
    }

    /// Tells Settings which displays there are, when they change.
    fn tick_screens(&mut self) {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CMONITORS, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN};
        let now = unsafe { (GetSystemMetrics(SM_CMONITORS), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN)) };
        if now == self.screens_seen {
            return;
        }
        self.screens_seen = now;
        if let Some(ui) = &self.ui {
            let screens = features::screens::list();
            let main = features::screens::main_device();
            let main = screens.iter().find(|s| Some(&s.device) == main.as_ref()).map(|s| s.id.clone());
            ui.set_screens(screens.into_iter().map(|s| (s.id, s.name)).collect(), main);
        }
    }

    fn tick_bar_look(&mut self) {
        if self.bar_look.tick(&self.cfg, self.paused || self.wants.normal_bar).is_some() {
            self.notify(glyph::WARNING, t!("Couldn't change the taskbar"));
        }
    }

    /// The tray icon follows the taskbar's theme and the pause.
    fn refresh_tray_icon(&mut self) {
        let look = (kyse_ui::light_taskbar(), self.paused);
        if look != self.tray_look {
            self.tray_look = look;
            let _ = self.tray.set_icon(Some(icon::tray_icon(look.0, look.1)));
        }
    }

    /// Pause all of Kyse or resume it, without closing the app or changing the
    /// configuration.
    fn toggle_pause(&mut self) {
        self.paused = !self.paused;
        tracing::info!("{}", if self.paused { "paused" } else { "resumed" });
        if self.paused && self.highlighting {
            self.highlighting = false;
            mouse_fx::stop_highlighting();
        }
        if self.paused {
            self.apply_live();
        } else {
            self.apply_keep_awake();
            self.apply_hotkeys();
            self.apply_hooks();
            self.apply_system();
        }
        let (menu, tip) = if self.paused {
            (tf!("Resume {APP_NAME}"), tf!("{APP_NAME} (paused)"))
        } else {
            (tf!("Pause {APP_NAME}"), APP_NAME.to_string())
        };
        self.items.pause.set_text(menu);
        let _ = self.tray.set_tooltip(Some(tip));
        self.refresh_tray_icon();
        if let Some(ui) = &self.ui {
            ui.set_paused(self.paused);
        }
        self.publish_timer();
        if !self.paused {
            self.notify(glyph::PLAY, tf!("{APP_NAME} is working again"));
        }
    }

    /// Applies what stays on while paused: nothing. The saved configuration doesn't
    /// change; only a copy with every feature off is applied.
    fn apply_live(&mut self) {
        let real = self.cfg.clone();
        let mut live = real.clone();
        for module in Module::ALL {
            module.turn_off(&mut live);
        }
        live.island.notice_pill = false;
        self.cfg = live;
        self.apply_keep_awake();
        self.apply_hotkeys();
        self.apply_hooks();
        self.apply_system();
        self.cfg = real;
    }

    /// What a shortcut does (or the same command from the launcher).
    fn run_binding(&mut self, binding: Binding, from_hotkey: bool) {
        match binding {
            Binding::Paste(transform) => paste_plain::trigger(transform),
            // From the launcher there is no key to hold.
            Binding::Quit if self.cfg.quit_app.hold && from_hotkey => self.begin_quit_hold(),
            Binding::Quit => self.quit_foreground(),
            Binding::Pin => self.toggle_pin(),
            Binding::MuteMic => self.toggle_mic(),
            Binding::NextOutput => self.next_output(),
            Binding::CopyText => self.quick(QuickAction::CopyText),
            Binding::ColorPicker => self.pick(Mode::Color),
            Binding::ScreenRuler => self.pick(Mode::Ruler),
            Binding::CropLock => self.start_crop(),
            Binding::Highlighter => self.toggle_highlighter(),
            Binding::CommandBar => {
                if let Some(ui) = &self.ui {
                    ui.toggle_commands();
                }
            }
            Binding::ClipboardHistory => {
                if self.clipboard.is_none() {
                    self.notify(glyph::WARNING, t!("The history isn't available"));
                } else if let Some(ui) = &self.ui {
                    ui.toggle_picker(PickerKind::Clipboard, self.clipboard_items());
                }
            }
            Binding::Processes => self.show_processes(),
            Binding::Notes => self.toggle_notes(),
            Binding::Function(i) => {
                if let Some(id) = self.functions.list.get(i).map(|f| f.id.clone()) {
                    self.run_function(&id, None, false);
                }
            }
            Binding::FileLocks => self.show_file_locks(explorer::selection()),
            Binding::Capture => self.pick(Mode::Capture),
            Binding::TextActions => self.grab_text(),
            Binding::Layouts => {
                if let Some(ui) = &self.ui {
                    ui.toggle_picker(PickerKind::Layouts, self.layout_items());
                }
            }
            Binding::SendToZone => {
                // The same shortcut closes it.
                if !zone_picker::close() {
                    match crop_lock::target() {
                        Some(window) => zone_picker::open(window, &self.cfg.zones),
                        None => self.notify(glyph::GRID, t!("First activate the window you want to move")),
                    }
                }
            }
            Binding::ShareToPhone => {
                let paths = explorer::selection();
                if paths.is_empty() {
                    self.notify(glyph::INFO, t!("Select files in File Explorer"));
                } else {
                    self.share_files(paths);
                }
            }
            Binding::BulkRename => self.start_rename(explorer::selection()),
            Binding::Reminders => self.show_reminders(),
            Binding::ConvertImages => self.show_images(explorer::selection()),
            Binding::TidyDownloads => self.show_tidy(),
            Binding::EjectUsb => self.show_eject(),
            Binding::AppTime => self.show_app_time(),
            Binding::Brightness(delta) => {
                if let Some(ui) = &self.ui {
                    ui.step_brightness(delta);
                }
            }
            Binding::Monitors => self.show_monitors(),
            Binding::ControlCenter => {
                if let Some(ui) = &self.ui {
                    ui.toggle_control_center();
                }
            }
            Binding::AllApps => {
                if let Some(ui) = &self.ui {
                    ui.toggle_all_apps();
                }
            }
            Binding::PinCapture => self.pick(Mode::Pin),
            Binding::ReceiveFromPhone => self.receive_files(),
            Binding::Bluetooth => self.find_headsets(),
            Binding::GoToDesktop(target) => self.on_desktop(move || desktops::go(target)),
            Binding::MoveToDesktop(target) => self.on_desktop(move || desktops::carry(target)),
        }
    }

    /// What was typed in the launcher: apps, files and sums.
    fn search(&mut self, text: String) {
        let c = &self.cfg.tools;
        let query = features::search::Query { text, apps: c.search_apps, files: c.search_files, math: c.search_math, money: c.search_money, remind: c.reminders && self.cfg.installed(Module::Reminders) };
        let _ = self.search_tx.send(query);
    }

    fn on_job(&mut self, job: Job) {
        match job {
            Job::Found(found) => {
                // If something was already chosen, `search_hits` is what was being shown.
                if self.ui.as_ref().is_some_and(|ui| ui.set_found(found.items)) {
                    self.search_hits = found.hits;
                }
            }
            Job::Notice(icon, text) => self.notify(icon, text),
            Job::ImageText(text) => self.on_picked(Picked::Text(text)),
            Job::CopilotApps(apps) => {
                let row = |(i, a): (usize, &kyse_ui::StartApp)| PickerItem::new(glyph::APP, a.name.clone(), "", i as u64).of_app([IconSource::File(a.path.clone())]);
                let mut items: Vec<PickerItem> = apps.iter().enumerate().map(row).collect();
                items.push(PickerItem::new(glyph::LINK, t!("Open:"), t!("A link, a program, a file or a folder"), PickerItem::CREATE));
                self.copilot_apps = apps;
                if let Some(ui) = &self.ui {
                    ui.toggle_picker(PickerKind::CopilotApp, items);
                }
            }
            Job::Places(name, places) => self.on_places(&name, places),
            Job::Weather(asked, answer) => {
                let answer = self.weather.answered(asked, answer);
                if let (Some(ui), Some(answer)) = (&self.ui, answer) {
                    ui.set_weather(Some(answer));
                }
            }
            Job::Ejected(name, outcome) => self.on_ejected(name, outcome),
            Job::Snooze(text) => self.snooze(&text),
            Job::Snippet(old, new) => self.save_snippet(old, new),
            Job::Edited(done) => self.edited_capture(done),
            Job::Zones(screen, zones) => self.save_zones(screen, zones),
            Job::Update(found, by_hand) => self.on_update_found(found, by_hand),
            Job::Updated(version, done) => self.on_updated(version, done),
            Job::Headsets(list) => self.on_headsets(list),
            Job::Toast(event) => self.on_toast(event),
            Job::Received(path) => self.on_received(path),
            Job::Stats(stats) => {
                if let Some(ui) = &self.ui {
                    ui.set_stats(stats);
                }
            }
            Job::Monitors(list, names) => {
                self.monitors = (list, names);
                let items = self.monitor_items();
                let none = items.is_empty();
                if let Some(ui) = &self.ui {
                    ui.update_picker(PickerKind::Monitors, items);
                }
                if none {
                    self.notify(glyph::MONITOR, t!("No monitor allows changing brightness or input (DDC/CI)"));
                }
            }
        }
    }

    /// Does something on a thread with COM: it can be slow.
    fn in_background(&self, work: impl FnOnce(&dyn Fn(Job) -> bool) + Send + 'static) {
        let post = poster(&self.job_tx, self.main_thread);
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            work(&post);
        });
    }

    fn on_desktop(&self, work: impl FnOnce() -> Result<()> + Send + 'static) {
        self.in_background(move |post| {
            if let Err(err) = work() {
                post(Job::Notice(glyph::LAYOUT, err.to_string()));
            }
        });
    }

    fn find_headsets(&self) {
        self.in_background(|post| {
            let list = bluetooth_audio::list().unwrap_or_else(|err| {
                tracing::warn!("headphones: {err:#}");
                Vec::new()
            });
            post(Job::Headsets(list));
        });
    }

    /// With only one pair, it is connected or disconnected; with several, you
    /// choose.
    fn on_headsets(&mut self, list: Vec<Headset>) {
        match list.as_slice() {
            [] => self.notify(glyph::HEADPHONES, t!("No headphones are paired with this PC")),
            [one] => self.toggle_headset(one.clone()),
            many => {
                let row = |(i, h): (usize, &Headset)| {
                    let sub = if h.connected { t!("Connected: choose to disconnect") } else { t!("Choose to connect") };
                    PickerItem::new(glyph::HEADPHONES, h.name.clone(), sub, i as u64)
                };
                let items = many.iter().enumerate().map(row).collect();
                if let Some(ui) = &self.ui {
                    ui.toggle_picker(PickerKind::Bluetooth, items);
                }
                self.headsets = list;
            }
        }
    }

    fn toggle_headset(&self, headset: Headset) {
        let (name, connect) = (headset.name.clone(), !headset.connected);
        self.notify(glyph::HEADPHONES, if connect { tf!("Connecting {name}…") } else { tf!("Disconnecting {name}…") });
        self.in_background(move |post| {
            let text = match bluetooth_audio::set(&headset, connect) {
                Ok(()) if connect => tf!("{name}: connected"),
                Ok(()) => tf!("{name}: disconnected"),
                Err(err) => {
                    tracing::info!("headphones {name}: {err:#}");
                    if connect { tf!("I could not connect {name}: is it on and nearby?") } else { tf!("I could not disconnect {name}") }
                }
            };
            post(Job::Notice(glyph::HEADPHONES, text));
        });
    }

    fn monitor_items(&mut self) -> Vec<PickerItem> {
        let (items, changes) = features::monitors::rows(&self.monitors.0, &self.monitors.1);
        self.monitor_changes = changes;
        items
    }

    /// The list of what can be changed on each monitor. Asking them is slow:
    /// meanwhile, what they said last time.
    fn show_monitors(&mut self) {
        let items = self.monitor_items();
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Monitors, items);
        }
        let post = poster(&self.job_tx, self.main_thread);
        std::thread::spawn(move || {
            let list = kyse_ui::list_monitors();
            let names = features::monitors::names(&list);
            post(Job::Monitors(list, names))
        });
    }

    fn clipboard_items(&self) -> Vec<PickerItem> {
        let Some(clipboard) = &self.clipboard else { return Vec::new() };
        clipboard.list(usize::MAX, |e| {
            let title = clip_title(e, 90);
            let sub = match &e.image {
                Some(image) => {
                    let size = features::peek::pretty_size(image.png.len() as u64);
                    if e.time.is_empty() { size } else { tf!("Copied at {}, {size}", e.time) }
                }
                None => {
                    let (lines, chars) = (e.text.lines().count(), e.text.chars().count());
                    if lines > 1 { tf!("{chars} characters in {lines} lines") } else { tf!("{chars} characters") }
                }
            };
            PickerItem { pinned: e.pinned, thumb: e.image.as_ref().map(|i| i.thumb.clone()), ..PickerItem::new(glyph::PASTE, title, sub, e.id) }
        })
    }

    fn show_processes(&mut self) {
        let list = match processes::list() {
            Ok(list) => list,
            Err(err) => {
                tracing::warn!("processes: {err:#}");
                self.notify(glyph::WARNING, t!("Couldn't read the processes"));
                return;
            }
        };
        self.process_names = list.iter().map(|p| (p.pid, p.exe.clone())).collect();
        let items = list
            .into_iter()
            .map(|p| {
                let name = quit_app::pretty_name(p.exe.trim_end_matches(".exe").trim_end_matches(".EXE"));
                let memory = if p.memory > 0 { format!(", {}", processes::pretty_memory(p.memory)) } else { String::new() };
                PickerItem::new(glyph::APP, name, tf!("{} (PID {}){memory}", p.exe, p.pid), u64::from(p.pid)).of_app([IconSource::Process(p.pid)])
            })
            .collect();
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Processes, items);
        }
    }

    /// Calendar: reads it if due, alerts before each meeting and puts the next one
    /// on the island.
    fn tick_calendar(&mut self) {
        let widget = self.widgets_on() && self.cfg.widgets.agenda;
        let on = self.cfg.calendar.enabled && (self.cfg.island.enabled || widget) && !self.paused;
        self.calendar.poll(if on { self.cfg.calendar.ics_url.trim() } else { "" });
        let now = calendar::now_utc();
        if on {
            for text in self.calendar.reminders(now, self.cfg.calendar.remind_minutes) {
                self.notify(glyph::CALENDAR, text);
            }
        }
        let text = if on { self.calendar.upcoming(now) } else { None }.map(|next| match next {
            calendar::Upcoming::Now { title, end } => tf!("{title}, until {}", calendar::clock(end)),
            calendar::Upcoming::Soon { title, minutes, .. } if minutes < 60 => tf!("{title}, in {minutes} min"),
            calendar::Upcoming::Soon { title, start, .. } => tf!("{title}, at {}", calendar::clock(start)),
        });
        if text != self.event_text {
            self.event_text = text.clone();
            if let Some(ui) = &self.ui {
                ui.set_event(text);
            }
        }
        // On the closed island: the time before the meeting, or how much is left of it.
        let cal = &self.cfg.calendar;
        let badge = if on { self.calendar.upcoming(now) } else { None }.and_then(|next| match next {
            calendar::Upcoming::Soon { title, minutes, .. } if cal.countdown && minutes <= 60 => {
                Some(tf!("{} {minutes} min", short_title(&title)))
            }
            calendar::Upcoming::Now { title, end } if cal.time_left && end - now <= 3600 => {
                Some(tf!("{}: {} min left", short_title(&title), (end - now + 59) / 60))
            }
            _ => None,
        });
        // The next meetings, for the island's Calendar tab.
        let events: Vec<kyse_ui::EventView> = if on {
            self.calendar
                .list(now, 6)
                .into_iter()
                .map(|e| kyse_ui::EventView {
                    title: e.title.clone(),
                    when: calendar::when_label(&e, now),
                    now: e.start <= now && e.end > now,
                })
                .collect()
        } else {
            Vec::new()
        };
        if badge != self.event_badge || events != self.event_list {
            self.event_badge = badge.clone();
            self.event_list = events.clone();
            if let Some(ui) = &self.ui {
                ui.set_event_badge(badge);
                ui.set_events(events);
            }
        }
    }

    /// Data for the tabs of the open island: the watched area, the AI agents and
    /// the clipboard (these two, only if they are visible).
    fn tick_island_pages(&mut self) {
        if self.ui.is_none() || !self.cfg.island.enabled || self.paused {
            return;
        }
        if let Some(watch) = self.watch.as_mut() {
            if let Some(text) = watch.poll() {
                let first: String = text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
                let shown = if first.is_empty() { t!("(no text)").to_string() } else { first };
                self.notify(glyph::EYE, tf!("The watched area changed: {shown}"));
            }
            if self.ticks.is_multiple_of(2) {
                if let (Some(ui), Some(w)) = (&self.ui, &self.watch) {
                    ui.set_watch(Some(w.view()));
                }
            }
        }
        let Some(ui) = &self.ui else { return };
        // Agents: often if the tab is visible; if not, now and then so it doesn't start
        // empty.
        let every = if ui.island_showing(kyse_core::IslandPage::Agents) { 15 } else if self.cfg.island.rest.ai() { 30 } else { 60 };
        let agents = self.cfg.island.rest.ai() || self.cfg.island.pages.contains(&kyse_core::IslandPage::Agents) || self.cfg.island.agent_alerts;
        if agents && self.ticks % every == 1 {
            self.agents.refresh();
        }
        if let Some(view) = self.agents.take() {
            if self.cfg.island.agent_alerts {
                for l in features::agents::crossed(&view.limits, &mut self.limits_warned) {
                    ui.notify(glyph::EFFECTS, tf!("{}: {}% used, {}", l.label, l.used.round() as u32, l.resets));
                }
            }
            ui.set_agents(Some(view));
        }
        if ui.island_showing(kyse_core::IslandPage::Clipboard) || self.ticks % 10 == 5 {
            let clips: Vec<kyse_ui::Clip> = self
                .clipboard
                .as_ref()
                .map(|c| c.list(5, |e| kyse_ui::Clip { id: e.id, text: clip_title(e, 80), thumb: e.image.as_ref().map(|i| i.thumb.clone()) }))
                .unwrap_or_default();
            if clips != self.island_clips {
                self.island_clips = clips.clone();
                ui.set_clips(clips);
            }
        }
    }

    /// Saves the copied iCal link as the calendar.
    fn paste_calendar(&mut self) {
        let text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).unwrap_or_default();
        let text = text.trim();
        let url = if let Some(rest) = text.strip_prefix("webcal://") { format!("https://{rest}") } else { text.to_string() };
        let looks_ok = (url.starts_with("https://") || url.starts_with("http://")) && !url.contains(char::is_whitespace);
        if !looks_ok {
            self.notify(glyph::WARNING, t!("Copy the calendar's iCal address first"));
            return;
        }
        let mut cfg = self.cfg.clone();
        cfg.calendar.ics_url = url;
        cfg.calendar.enabled = true;
        self.update_config(cfg);
        self.event_text = None;
        self.tick_calendar();
        self.notify(glyph::CALENDAR, t!("Calendar connected"));
    }

    /// Copies the selection on another thread; it arrives at `show_text_actions`.
    fn grab_text(&mut self) {
        let (tx, thread) = (self.text_tx.clone(), self.main_thread);
        std::thread::spawn(move || {
            let text = features::text_actions::grab_selection();
            let _ = tx.send(text);
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    thread,
                    WM_APP_WAKE,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        });
    }

    fn show_text_actions(&mut self, text: Option<String>) {
        let Some(text) = text else {
            self.notify(glyph::INFO, t!("Select some text first"));
            return;
        };
        let actions = kyse_core::text_actions::actions(&text, features::text_actions::path_exists);
        let mut items: Vec<PickerItem> = actions
            .iter()
            .enumerate()
            .map(|(i, a)| {
                let (icon, title, sub) = features::text_actions::describe(a, &text);
                PickerItem::new(icon, title, sub, i as u64)
            })
            .collect();
        if self.cfg.functions.enabled {
            use kyse_core::functions::Input;
            items.extend(self.functions.list.iter().enumerate().filter(|(_, f)| self.cfg.functions.is_on(&f.id)).filter_map(|(i, f)| {
                let f = f.function.as_ref().ok().filter(|f| f.input == Input::Selection)?;
                Some(PickerItem::new(f.icon.unwrap_or(glyph::PUZZLE), f.name.clone(), f.description.clone(), (FUNCTION_IDS + i) as u64))
            }));
        }
        self.text_pending = Some((text, actions));
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Text, items);
        }
    }

    /// Pending reminders; what is typed is a new one.
    fn show_reminders(&mut self) {
        let items = self.reminders.rows(calendar::now_utc());
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Reminders, items);
        }
    }

    fn add_reminder(&mut self, when: kyse_core::reminders::When, what: &str) {
        let now = calendar::now_utc();
        let due = features::reminders::due(when, now);
        self.reminders.add(due, what);
        self.notify(glyph::BELL, tf!("I’ll remind you: {}", calendar::day_clock(due, now)));
    }

    /// The ones due now: to the island or, if alerts are off, in a window, so they
    /// aren't missed.
    fn tick_reminders(&mut self) {
        if self.paused || !self.cfg.tools.reminders || !self.cfg.installed(Module::Reminders) {
            return;
        }
        let due = self.reminders.take_due(calendar::now_utc());
        // With the list open, the remaining rows change position.
        if let (false, Some(ui)) = (due.is_empty(), &self.ui) {
            ui.update_picker(PickerKind::Reminders, self.reminders.rows(calendar::now_utc()));
        }
        for reminder in due {
            unsafe {
                let _ = MessageBeep(MB_ICONASTERISK);
            }
            match &self.ui {
                Some(ui) if self.cfg.island.notices_on() => ui.remind(reminder.text),
                _ => self.in_background(move |post| {
                    if features::config_io::confirm(t!("Reminder"), &tf!("{}\n\nRemind you again in 10 minutes?", reminder.text), true) {
                        post(Job::Snooze(reminder.text));
                    }
                }),
            }
        }
    }

    fn snooze(&mut self, text: &str) {
        self.add_reminder(kyse_core::reminders::When::In(features::reminders::SNOOZE), text);
    }

    /// What to convert the selected images to.
    fn show_images(&mut self, paths: Vec<std::path::PathBuf>) {
        self.pictures = features::images::pictures(paths);
        if self.pictures.is_empty() {
            self.notify(glyph::INFO, t!("Select images in File Explorer"));
            return;
        }
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Images, features::images::rows(self.pictures.len()));
        }
    }

    fn convert_pictures(&mut self, index: usize) {
        let Some(&job) = features::images::JOBS.get(index) else { return };
        let pictures = std::mem::take(&mut self.pictures);
        if pictures.len() > 3 {
            self.notify(glyph::PICTURE, t!("Converting…"));
        }
        self.in_background(move |post| {
            let (mut done, mut same, mut failed) = (0, 0, Vec::new());
            for picture in &pictures {
                match features::images::convert(picture, job) {
                    Ok(Some(_)) => done += 1,
                    Ok(None) => same += 1,
                    Err(err) => {
                        tracing::warn!("convert {}: {err}", picture.display());
                        failed.push(picture);
                    }
                }
            }
            let heic = failed.iter().any(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("heic") || e.eq_ignore_ascii_case("heif")));
            let (icon, text) = match (done, failed.len()) {
                (_, 1..) if heic => (glyph::WARNING, t!("To open HEIC, install “HEIF Image Extensions” from the Microsoft Store").to_string()),
                (_, n @ 1..) => (glyph::WARNING, tf!("{done} ready, {n} could not be converted")),
                (0, _) => (glyph::INFO, t!("Already like that: nothing to change").to_string()),
                (1, _) if same == 0 => (glyph::CHECK, t!("Image ready, next to the original").to_string()),
                _ => (glyph::CHECK, tf!("{done} images ready, next to the originals")),
            };
            post(Job::Notice(icon, text));
        });
    }

    fn show_tidy(&mut self) {
        let Some(plan) = features::tidy::Plan::new() else {
            self.notify(glyph::WARNING, t!("Can’t find the Downloads folder"));
            return;
        };
        self.show_plan(plan);
    }

    fn show_plan(&mut self, plan: features::tidy::Plan) {
        let items = plan.rows();
        if items.is_empty() {
            self.notify(glyph::CHECK, t!("There are no loose files to sort"));
            return;
        }
        self.tidy = Some(plan);
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Tidy, items);
        }
    }

    fn tidy_downloads(&mut self, id: u64) {
        use features::tidy::{undo, ALL, UNDO};
        let Some(plan) = self.tidy.take() else { return };
        self.in_background(move |post| {
            let (done, failed) = match id {
                UNDO => undo(),
                ALL => plan.apply(None),
                group => plan.apply(Some(group as usize)),
            };
            let text = match (id == UNDO, failed) {
                (true, 0) => tf!("Files back where they were: {done}"),
                (false, 0) => tf!("Files tidied: {done}. Undo with the same shortcut"),
                _ => tf!("Moved: {done}. Not moved because they are in use: {failed}"),
            };
            post(Job::Notice(if failed == 0 { glyph::CHECK } else { glyph::WARNING }, text));
        });
    }

    /// With a single USB disk, it ejects it; with several, you choose.
    fn show_eject(&mut self) {
        self.drives = features::eject::list();
        match self.drives.len() {
            0 => self.notify(glyph::USB, t!("No USB drives connected")),
            1 => self.eject(0),
            _ => {
                let items = self.drives.iter().enumerate().map(|(i, d)| PickerItem::new(glyph::USB, d.name.clone(), t!("Eject"), i as u64)).collect();
                if let Some(ui) = &self.ui {
                    ui.toggle_picker(PickerKind::Eject, items);
                }
            }
        }
    }

    fn eject(&mut self, index: usize) {
        let Some(drive) = self.drives.get(index).cloned() else { return };
        self.in_background(move |post| {
            let outcome = features::eject::eject(&drive);
            post(Job::Ejected(drive.name, outcome));
        });
    }

    fn on_ejected(&mut self, name: String, outcome: features::eject::Outcome) {
        use features::eject::Outcome;
        match outcome {
            Outcome::Done => self.notify(glyph::USB, tf!("You can unplug {name} now")),
            Outcome::Explorer => self.notify(glyph::WARNING, tf!("Close the File Explorer windows showing {name}")),
            Outcome::Refused => self.notify(glyph::WARNING, tf!("Windows won’t let {name} go yet")),
            Outcome::Busy(lockers) => {
                self.notify(glyph::WARNING, tf!("{name} is in use"));
                self.process_names = lockers.iter().map(|l| (l.pid, l.name.clone())).collect();
                let items = lockers.into_iter().map(|l| PickerItem::new(glyph::APP, l.name, tf!("Using {name} (PID {})", l.pid), u64::from(l.pid)).of_app([IconSource::Process(l.pid)])).collect();
                if let Some(ui) = &self.ui {
                    ui.toggle_picker(PickerKind::Locks, items);
                }
            }
        }
    }

    fn show_app_time(&mut self) {
        let items = self.app_time.rows();
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::AppTime, items);
        }
    }

    /// Which programs are using what is selected in File Explorer.
    fn show_file_locks(&mut self, paths: Vec<std::path::PathBuf>) {
        let Some(first) = paths.first() else {
            self.notify(glyph::INFO, t!("Select a file in File Explorer"));
            return;
        };
        let what = if paths.len() == 1 {
            first.file_name().map_or_else(|| first.display().to_string(), |n| n.to_string_lossy().into_owned())
        } else {
            tf!("{} items", paths.len())
        };
        let lockers = match file_locks::who_uses(&paths) {
            Ok(lockers) => lockers,
            Err(err) => {
                tracing::warn!("who is using {what}: {err:#}");
                self.notify(glyph::WARNING, tf!("Couldn't see who's using {what}"));
                return;
            }
        };
        if lockers.is_empty() {
            self.notify(glyph::CHECK, tf!("No program is using {what}"));
            return;
        }
        self.process_names = lockers.iter().map(|l| (l.pid, l.name.clone())).collect();
        let items = lockers
            .into_iter()
            .map(|l| {
                let kind = if l.service { t!("Windows service") } else { t!("Program") };
                PickerItem::new(glyph::APP, l.name, tf!("{kind} (PID {}) using {what}", l.pid), u64::from(l.pid)).of_app([IconSource::Process(l.pid)])
            })
            .collect();
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Locks, items);
        }
    }

    fn on_picked_item(&mut self, kind: PickerKind, id: u64) {
        match kind {
            PickerKind::Clipboard => {
                if let Some(entry) = self.clipboard.as_ref().and_then(|c| c.entry(id)) {
                    match entry.image {
                        Some(image) => paste_plain::paste_image(image),
                        None => paste_plain::paste_text(entry.text),
                    }
                }
            }
            PickerKind::Processes | PickerKind::Locks => {
                let pid = id as u32;
                let name = self.process_names.iter().find(|(p, _)| *p == pid).map(|(_, n)| n.clone()).unwrap_or_else(|| format!("PID {pid}"));
                // In "Who's using this file" the name isn't the executable's.
                match processes::kill(pid, (kind == PickerKind::Processes).then_some(name.as_str()).filter(|n| !n.starts_with("PID "))) {
                    Ok(()) => self.notify(glyph::CLOSE, tf!("{name} closed")),
                    Err(err) => {
                        tracing::warn!("close {name}: {err:#}");
                        self.notify(glyph::WARNING, tf!("Couldn't close {name}"));
                    }
                }
            }
            PickerKind::Text => {
                if let Some((text, actions)) = self.text_pending.take() {
                    if let Some(own) = (id as usize).checked_sub(FUNCTION_IDS).and_then(|i| self.functions.list.get(i)).map(|f| f.id.clone()) {
                        self.run_function(&own, Some(text), false);
                        return;
                    }
                    if let Some(note) = actions.get(id as usize).and_then(|a| features::text_actions::run(a, &text)) {
                        self.notify(glyph::CHECK, note);
                    }
                }
            }
            PickerKind::Layouts => {
                self.apply_layout(id as usize);
            }
            PickerKind::CopilotApp => {
                if let Some(app) = self.copilot_apps.get(id as usize).cloned() {
                    self.set_copilot_app(app.path, app.name);
                }
            }
            PickerKind::City => {
                if let Some(place) = self.places.get(id as usize).cloned() {
                    let mut cfg = self.cfg.clone();
                    (cfg.widgets.city, cfg.widgets.latitude, cfg.widgets.longitude) = (place.name, place.latitude, place.longitude);
                    self.update_config(cfg);
                    self.tick_weather();
                }
            }
            PickerKind::RuleWhen | PickerKind::RuleDo | PickerKind::Profile => {
                if let Some(value) = self.rule_choices.get(id as usize).map(|c| c.value.clone()) {
                    self.rule_part(kind, value);
                }
            }
            PickerKind::Commands => {
                use features::search::Hit;
                match self.search_hits.get(id as usize) {
                    Some(Hit::Open(path)) => {
                        if !platform::open(path, None) {
                            self.notify(glyph::WARNING, t!("I could not open it"));
                        }
                    }
                    Some(Hit::Copy(text)) => {
                        features::text_actions::set_clipboard(text);
                        self.notify(glyph::COPY, tf!("{text} copied"));
                    }
                    Some(Hit::Remind(when, what)) => {
                        let (when, what) = (*when, what.clone());
                        self.add_reminder(when, &what);
                    }
                    None => {}
                }
            }
            PickerKind::Images => self.convert_pictures(id as usize),
            PickerKind::Tidy => self.tidy_downloads(id),
            PickerKind::Eject => self.eject(id as usize),
            PickerKind::AppTime => {
                let forget = id == features::app_time::FORGET;
                if forget && features::config_io::confirm(t!("Time per app"), t!("Delete the recorded time of every program? This can’t be undone."), true) {
                    self.app_time.forget();
                }
            }
            PickerKind::Monitors => {
                if let (Some(ui), Some(&(which, set))) = (&self.ui, self.monitor_changes.get(id as usize)) {
                    ui.set_monitor(which, set);
                }
            }
            PickerKind::Bluetooth => {
                if let Some(headset) = self.headsets.get(id as usize).cloned() {
                    self.toggle_headset(headset);
                }
            }
            PickerKind::Reminders | PickerKind::Rename | PickerKind::Ask | PickerKind::ProfileName => {}
        }
    }

    /// Reads the folder of custom functions and, if it changed, updates the
    /// shortcuts, Settings and the launcher.
    fn refresh_functions(&mut self) {
        if self.cfg.installed(Module::Functions) && self.functions.refresh_if_changed() {
            if !self.paused {
                self.apply_hotkeys();
            }
            self.push_functions();
        }
    }

    fn push_functions(&self) {
        let Some(ui) = &self.ui else { return };
        let row = |item: &features::functions::Loaded| {
            let on = self.cfg.functions.is_on(&item.id);
            match &item.function {
                Ok(f) => {
                    let mut sub = if f.description.is_empty() { f.summary() } else { f.description.clone() };
                    if self.function_conflicts.contains(&item.id) {
                        sub = tf!("{} can't be used: another app has it or it isn't valid", pretty_hotkey(&f.hotkey));
                    } else if !f.hotkey.is_empty() {
                        sub = format!("{}: {sub}", pretty_hotkey(&f.hotkey));
                    }
                    kyse_ui::FunctionRow { icon: f.icon.unwrap_or(glyph::PUZZLE), name: f.name.clone(), sub, on, ok: true }
                }
                Err(err) => kyse_ui::FunctionRow { icon: glyph::WARNING, name: item.id.clone(), sub: tf!("There's a mistake in it: {err}"), on, ok: false },
            }
        };
        ui.set_functions(self.functions.list.iter().map(row).collect());
    }

    /// Runs a custom function. With `input`, that is its text; without it, the text
    /// is taken from where the function says (selection, clipboard, files or
    /// asking). In a trial (`trial`) the text is always asked for and the result is
    /// only shown; it also works with the function turned off.
    fn run_function(&mut self, id: &str, input: Option<String>, trial: bool) {
        use kyse_core::functions::{Input, Output};
        if !trial && (self.paused || !self.cfg.functions.enabled || !self.cfg.functions.is_on(id)) {
            return;
        }
        let mut ready = match self.functions.prepare(id) {
            Ok(ready) => ready,
            Err(err) => {
                self.notify(glyph::WARNING, err);
                return;
            }
        };
        if trial {
            ready.function.output = Output::Notify;
        }
        let entry = ready.function.input;
        let ask_text = input.is_none() && (entry == Input::Ask || trial && entry != Input::None);
        self.function_ask = Some(FunctionAsk { ready, input, ask_text, asked: Vec::new() });
        self.next_function_step();
    }

    /// Asks for the next thing the function is missing or, if everything is there,
    /// runs it.
    fn next_function_step(&mut self) {
        use features::functions::{gather, run, Outcome};
        let Some(ask) = &self.function_ask else { return };
        let f = &ask.ready.function;
        let total = ask.ready.ask.len() + usize::from(ask.ask_text);
        let done = ask.asked.len() + usize::from(ask.ask_text && ask.input.is_some());
        let title = if ask.ask_text && ask.input.is_none() {
            Some(format!("{}:", f.name))
        } else {
            ask.ready.ask.get(ask.asked.len()).map(|name| format!("{}:", name.replace('_', " ")))
        };
        if let Some(title) = title {
            let sub = if total > 1 { tf!("{} ({} of {total})", f.name, done + 1) } else { f.description.clone() };
            if let Some(ui) = &self.ui {
                ui.toggle_picker(PickerKind::Ask, vec![PickerItem::new(f.icon.unwrap_or(glyph::PUZZLE), title, sub, PickerItem::CREATE)]);
            }
            return;
        }
        let Some(FunctionAsk { ready, input, asked, .. }) = self.function_ask.take() else { return };
        let (tx, thread) = (self.function_tx.clone(), self.main_thread);
        std::thread::spawn(move || {
            // File Explorer is queried over COM.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let outcome = match input.map_or_else(|| gather(ready.function.input), Ok) {
                Ok(text) => run(&ready, text, asked),
                Err(why) => Outcome::Notice(why.to_string()),
            };
            let _ = tx.send(outcome);
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::PostThreadMessageW(
                    thread,
                    WM_APP_WAKE,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        });
    }

    /// Buttons in Settings › Custom functions (and choosing one in the launcher).
    fn on_function(&mut self, action: kyse_ui::FunctionAction) {
        use features::functions as own;
        use kyse_ui::FunctionAction as A;
        let id_of = |i: usize| self.functions.list.get(i).map(|f| f.id.clone());
        match action {
            A::Create => match own::create() {
                Ok(id) => self.switch_function(&id, true),
                Err(err) => {
                    tracing::warn!("create function: {err:#}");
                    self.notify(glyph::WARNING, t!("Couldn't create the function"));
                }
            },
            A::Import => match own::import() {
                Ok(Some((id, name))) => {
                    self.switch_function(&id, true);
                    self.notify(glyph::PUZZLE, tf!("“{name}” imported"));
                }
                Ok(None) => {}
                Err(err) => {
                    tracing::warn!("import function: {err:#}");
                    self.notify(glyph::WARNING, tf!("I can't import it: {err}"));
                }
            },
            A::Examples => {
                if let Err(err) = own::add_examples() {
                    tracing::warn!("examples: {err:#}");
                    self.notify(glyph::WARNING, t!("Couldn't add the examples"));
                }
                self.refresh_functions();
            }
            A::OpenFolder => {
                let dir = own::dir();
                let _ = fs::create_dir_all(&dir);
                if !platform::open(&dir.display().to_string(), None) {
                    self.notify(glyph::WARNING, t!("Couldn't open the folder"));
                }
            }
            A::Run(i) => {
                if let Some(id) = id_of(i) {
                    self.run_function(&id, None, false);
                }
            }
            A::Try(i) => {
                if let Some(id) = id_of(i) {
                    self.run_function(&id, None, true);
                }
            }
            A::Toggle(i) => {
                if let Some(id) = id_of(i) {
                    let on = !self.cfg.functions.is_on(&id);
                    self.switch_function(&id, on);
                }
            }
            A::Edit(i) => {
                if id_of(i).is_some_and(|id| !own::edit(&id)) {
                    self.notify(glyph::WARNING, t!("Couldn't open the file"));
                }
            }
            A::Export(i) => {
                let Some(id) = id_of(i) else { return };
                match own::export(&id) {
                    Ok(true) => self.notify(glyph::SAVE, t!("Copy saved: send it to anyone you like")),
                    Ok(false) => {}
                    Err(err) => {
                        tracing::warn!("export function: {err:#}");
                        self.notify(glyph::WARNING, t!("Couldn't save the copy"));
                    }
                }
            }
            A::Delete(i) => {
                let Some(id) = id_of(i) else { return };
                if own::delete(&id) {
                    self.switch_function(&id, false);
                }
            }
        }
    }

    /// Turns a custom function on or off and reads the folder again.
    fn switch_function(&mut self, id: &str, on: bool) {
        self.functions.refresh();
        let mut cfg = self.cfg.clone();
        cfg.functions.set(id, on);
        self.update_config(cfg);
        if !self.paused {
            self.apply_hotkeys();
        }
        self.push_functions();
    }

    /// The configuration in Notepad (created if it doesn't exist).
    fn open_config_file(&self) {
        let path = paths::config_file();
        if !path.is_file() {
            if let Err(err) = self.cfg.save() {
                tracing::warn!("couldn't create {}: {err:#}", path.display());
            }
        }
        if !platform::open_text(&paths::config_file()) {
            self.notify(glyph::WARNING, t!("Couldn't open the configuration"));
        }
    }

    /// New rule: first when, then what to do.
    fn new_rule(&mut self) {
        self.rule_choices = features::automations::when_choices();
        self.rule_target = None;
        self.show_rule_choices(PickerKind::RuleWhen);
    }

    /// Change what an existing rule does.
    fn add_rule_action(&mut self, index: usize) {
        let Some(rule) = self.cfg.automations.rules.get(index).cloned() else { return };
        self.rule_choices = self.current_actions(&rule.actions);
        self.rule_choices.extend(self.rule_do_choices(is_instant(&rule.when), &rule.actions));
        self.rule_target = Some(RuleTarget::Existing(index, rule.when));
        self.show_rule_choices(PickerKind::RuleDo);
    }

    /// What a rule or a profile can do besides what it already does (`skip`), with
    /// the profiles, the layouts and the custom functions.
    fn rule_do_choices(&self, once: bool, skip: &[String]) -> Vec<features::automations::RuleChoice> {
        use features::automations::{do_choices, RuleChoice};
        use kyse_core::automations::Do;
        let mut list = do_choices(once);
        if !once && self.cfg.installed(Module::Profiles) {
            let profiles = self.cfg.profiles.list.iter();
            list.extend(profiles.map(|p| RuleChoice::new(kyse_ui::profile_glyph(p.icon), tf!("Use the {} profile", p.name), t!("While it lasts"), format!("profile:{}", p.name))));
        }
        list.extend(self.named_layouts.iter().map(|l| RuleChoice::new(glyph::LAYOUT, tf!("Windows as in “{}”", l.name), l.apps(), format!("windows:{}", l.name))));
        let own = self.functions.list.iter().filter(|f| self.cfg.functions.is_on(&f.id)).filter_map(|item| {
            let f = item.function.as_ref().ok()?;
            Some(RuleChoice::new(f.icon.unwrap_or(glyph::PUZZLE), f.name.clone(), t!("Custom function"), format!("function:{}", item.id)))
        });
        list.extend(own);
        let have: Vec<Option<Do>> = skip.iter().map(|a| Do::parse(a)).collect();
        list.retain(|c| !have.contains(&Do::parse(&c.value)));
        list
    }

    fn show_rule_choices(&self, kind: PickerKind) {
        let mut items: Vec<PickerItem> = self
            .rule_choices
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let item = PickerItem::new(c.icon, c.title.clone(), c.sub.clone(), i as u64);
                match c.value.strip_prefix("app:") {
                    Some(program) => item.of_app([IconSource::Program(program.trim_end_matches(".exe").to_string())]),
                    None => item,
                }
            })
            .collect();
        let (title, sub) = match kind {
            PickerKind::RuleWhen => (t!("With this program open:"), t!("You can also type time:22:00-07:00, battery<30, screens:2, network:<name> or usb:<name>")),
            _ => (t!("Open or say:"), t!("A link, program or path is opened; any other text appears as an alert")),
        };
        items.push(PickerItem::new(glyph::EDIT, title, sub, PickerItem::CREATE));
        if let Some(ui) = &self.ui {
            ui.toggle_picker(kind, items);
        }
    }

    /// A part of the rule or profile was chosen (or typed).
    fn rule_part(&mut self, kind: PickerKind, text: String) {
        if kind == PickerKind::RuleWhen {
            self.rule_choices = self.rule_do_choices(is_instant(&text), &[]);
            self.rule_target = Some(RuleTarget::New(text));
            self.show_rule_choices(PickerKind::RuleDo);
            return;
        }
        let mut cfg = self.cfg.clone();
        match self.rule_target.take() {
            Some(RuleTarget::New(when)) => cfg.automations.rules.push(kyse_core::Rule { enabled: true, when, actions: vec![text] }),
            Some(RuleTarget::Existing(i, when)) => match cfg.automations.rules.get_mut(i).filter(|r| r.when == when) {
                Some(rule) => {
                    toggle_action(&mut rule.actions, text);
                    // With nothing to do it isn't a rule.
                    if rule.actions.is_empty() {
                        cfg.automations.rules.remove(i);
                        self.update_config(cfg);
                        self.notify(glyph::DELETE, t!("Rule removed: it had nothing left to do"));
                        return;
                    }
                }
                None => return,
            },
            Some(RuleTarget::Profile(i)) => return self.profile_part(i, text),
            None => return,
        }
        cfg.automations.enabled = true;
        self.update_config(cfg);
        self.notify(glyph::AUTOMATION, t!("Rule saved"));
    }

    fn layout_items(&self) -> Vec<PickerItem> {
        let mut items = vec![PickerItem::new(glyph::SAVE, t!("Save how they are now as"), t!("If there's already one with that name, it's replaced"), PickerItem::CREATE)];
        items.extend(self.named_layouts.iter().enumerate().map(|(i, l)| PickerItem::new(glyph::LAYOUT, l.name.clone(), tf!("{} windows: {}", l.len(), l.apps()), i as u64)));
        items
    }

    fn save_layout(&mut self, name: &str) {
        let layout = features::window_layout::Named::capture(name);
        if layout.name.is_empty() {
            return;
        }
        let text = tf!("“{}” saved with {} windows", layout.name, layout.len());
        match self.named_layouts.iter().position(|l| l.name.eq_ignore_ascii_case(&layout.name)) {
            Some(i) => self.named_layouts[i] = layout,
            None => self.named_layouts.push(layout),
        }
        features::window_layout::save_named(&self.named_layouts);
        self.notify(glyph::SAVE, text);
    }

    /// Rename what is selected in File Explorer.
    fn start_rename(&mut self, paths: Vec<std::path::PathBuf>) {
        let Some(pending) = features::bulk_rename::Pending::new(paths) else {
            self.notify(glyph::INFO, t!("Select files in File Explorer"));
            return;
        };
        let rows = pending.rows("");
        self.rename = Some(pending);
        if let Some(ui) = &self.ui {
            ui.toggle_picker(PickerKind::Rename, rows);
        }
    }

    fn apply_rename(&mut self, pattern: &str) {
        let Some(pending) = self.rename.take() else { return };
        match pending.apply(pattern) {
            Ok(1) => self.notify(glyph::RENAME, t!("1 name changed")),
            Ok(n) => self.notify(glyph::RENAME, tf!("{n} names changed")),
            Err(text) => {
                self.notify(glyph::WARNING, text);
                // It opens again to fix the pattern.
                let rows = pending.rows(pattern);
                self.rename = Some(pending);
                if let Some(ui) = &self.ui {
                    ui.toggle_picker(PickerKind::Rename, rows);
                }
            }
        }
    }

    /// Send files to the phone with a QR code.
    fn share_files(&mut self, paths: Vec<std::path::PathBuf>) {
        if !self.cfg.tools.share_phone || !self.cfg.installed(Module::ShareToPhone) {
            self.notify(glyph::INFO, t!("Turn on “Send to phone” in Settings"));
            return;
        }
        self.share = None;
        self.show_share(features::share_phone::Share::start(&paths));
    }

    /// A QR code so the phone can send files to the PC.
    fn receive_files(&mut self) {
        self.share = None;
        let post = Mutex::new(poster(&self.job_tx, self.main_thread));
        self.show_share(features::share_phone::Share::receive(move |path| {
            if let Ok(post) = post.lock() {
                post(Job::Received(path));
            }
        }));
    }

    fn on_received(&mut self, path: std::path::PathBuf) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.notify(glyph::PHONE, tf!("Arrived from the phone: {name}"));
        if self.cfg.island.enabled && self.cfg.island.shelf {
            if let Some(ui) = &self.ui {
                ui.add_to_shelf(vec![path]);
            }
        }
    }

    fn show_share(&mut self, result: Result<(features::share_phone::Share, kyse_ui::QrView)>) {
        match result {
            Ok((share, view)) => {
                self.share = Some(share);
                if let Some(ui) = &self.ui {
                    ui.show_qr(view);
                }
            }
            Err(err) => {
                tracing::warn!("send to phone: {err:#}");
                self.notify(glyph::WARNING, format!("{err}"));
            }
        }
    }

    fn toggle_notes(&mut self) {
        if self.notes.is_none() {
            match Notes::new() {
                Ok(notes) => self.notes = Some(notes),
                Err(err) => {
                    tracing::warn!("quick note: {err:#}");
                    self.notify(glyph::WARNING, t!("Couldn't open the note"));
                    return;
                }
            }
        }
        let dark = kyse_ui::dark_mode(&self.cfg);
        if let Some(notes) = &mut self.notes {
            notes.toggle(dark);
        }
    }

    /// Opens the window where an abbreviation is written.
    fn edit_snippet(&self, index: Option<usize>) {
        let list = &self.cfg.input.snippets;
        let old = index.and_then(|i| list.get(i).cloned());
        let others = list.iter().enumerate().filter(|(i, _)| Some(*i) != index).map(|(_, s)| s.clone()).collect();
        let post = poster(&self.job_tx, self.main_thread);
        let replaced = old.clone();
        let save = move |new| {
            post(Job::Snippet(replaced.clone(), new));
        };
        if let Err(err) = features::snippet_editor::open(old, others, kyse_ui::dark_mode(&self.cfg), Box::new(save)) {
            tracing::warn!("abbreviation: {err:#}");
            self.notify(glyph::WARNING, t!("Couldn't open the abbreviation"));
        }
    }

    fn save_snippet(&mut self, old: Option<kyse_core::Snippet>, new: kyse_core::Snippet) {
        let mut cfg = self.cfg.clone();
        let list = &mut cfg.input.snippets;
        // By what it said: the list may have changed while it was being written.
        match old.and_then(|old| list.iter().position(|s| *s == old)) {
            Some(i) => list[i] = new,
            None => list.push(new),
        }
        self.update_config(cfg);
    }

    /// Draws the zones of one display (identifier and name), or the ones they all
    /// share, over the one the mouse is on.
    fn draw_zones(&self, screen: Option<(String, String)>) {
        use windows::Win32::Graphics::Gdi::{MonitorFromPoint, MONITOR_DEFAULTTOPRIMARY};
        let monitor = match &screen {
            Some((id, _)) => features::screens::monitor_of(id),
            None => Some(unsafe {
                let mut pt = Default::default();
                let _ = windows::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut pt);
                MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY)
            }),
        };
        let Some(monitor) = monitor else {
            self.notify(glyph::MONITOR, t!("Connect that screen to draw its zones"));
            return;
        };
        let zones = self.cfg.zones.zones_of(screen.as_ref().map(|(id, _)| id.as_str()));
        let post = poster(&self.job_tx, self.main_thread);
        let save = move |zones| {
            post(Job::Zones(screen.clone(), zones));
        };
        if let Err(err) = features::zone_editor::open(monitor, zones, &self.cfg.zones, Box::new(save)) {
            tracing::warn!("zones: {err:#}");
            self.notify(glyph::WARNING, t!("Couldn't open the zones"));
        }
    }

    fn save_zones(&mut self, screen: Option<(String, String)>, zones: Vec<kyse_core::zones::Zone>) {
        let mut cfg = self.cfg.clone();
        let screen = screen.as_ref().map(|(id, name)| (id.as_str(), name.as_str()));
        // With all of them deleted, the usual ones.
        let layout = if zones.is_empty() { kyse_core::ZoneLayout::default() } else { kyse_core::ZoneLayout::Own };
        cfg.zones.set_layout(screen, layout, Some(zones));
        self.update_config(cfg);
    }

    // --- Timer -------------------------------------------------------------

    fn start_timer(&mut self) {
        let t = &self.cfg.timer;
        let now = Instant::now();
        let minutes = |m: u32| Duration::from_secs(m.max(1) as u64 * 60);
        let (timer, text) = if t.minutes == 0 {
            let text = tf!("Pomodoro: {} min of work", t.work_minutes);
            (RunningTimer { ends: now + minutes(t.work_minutes), phase: Phase::Work(1) }, text)
        } else {
            let text = tf!("Timer: {}", kyse_core::timer_label(t.minutes, t));
            (RunningTimer { ends: now + minutes(t.minutes), phase: Phase::Countdown }, text)
        };
        self.timer = Some(timer);
        self.notify(glyph::STOPWATCH, text);
        self.publish_timer();
    }

    fn tick_timer(&mut self) {
        let Some(timer) = &self.timer else { return };
        if Instant::now() < timer.ends {
            return;
        }
        let t = self.cfg.timer.clone();
        let minutes = |m: u32| Duration::from_secs(m.max(1) as u64 * 60);
        unsafe {
            let _ = MessageBeep(MB_ICONASTERISK);
        }
        match timer.phase {
            Phase::Countdown => {
                self.timer = None;
                let mut cfg = self.cfg.clone();
                cfg.timer.running = false;
                self.update_config(cfg);
                self.notify(glyph::STOPWATCH, t!("Timer: time's up"));
            }
            Phase::Work(round) => {
                self.timer = Some(RunningTimer { ends: Instant::now() + minutes(t.break_minutes), phase: Phase::Break(round) });
                self.notify(glyph::STOPWATCH, tf!("{} min break", t.break_minutes));
            }
            Phase::Break(round) => {
                self.timer = Some(RunningTimer { ends: Instant::now() + minutes(t.work_minutes), phase: Phase::Work(round + 1) });
                self.notify(glyph::STOPWATCH, tf!("Back to work: pomodoro {} of {} min", round + 1, t.work_minutes));
            }
        }
        self.publish_timer();
    }

    fn publish_timer(&self) {
        // Focus mode: Do not disturb during the work phase.
        let focus_for = match &self.timer {
            Some(t) if self.cfg.timer.focus_dnd && !self.paused && matches!(t.phase, Phase::Work(_)) => {
                Some(t.ends.saturating_duration_since(Instant::now()))
            }
            _ => None,
        };
        // An automation can ask for it too (until it stops holding).
        let focus_for = focus_for.or((self.wants.focus && !self.paused).then(|| Duration::from_secs(4 * 3600)));
        focus::apply(focus_for);
        let view = self.timer.as_ref().map(|t| TimerView {
            ends: t.ends,
            phase: match t.phase {
                Phase::Countdown => None,
                Phase::Work(_) => Some(t!("Work").into()),
                Phase::Break(_) => Some(t!("Break").into()),
            },
        });
        if let Some(ui) = &self.ui {
            ui.set_timer(view);
        }
    }

    // --- Closing the app by holding the shortcut ---------------------------

    fn begin_quit_hold(&mut self) {
        if self.quit_hold.is_some() {
            return;
        }
        let fg = unsafe { GetForegroundWindow() };
        if fg.0.is_null() || quit_app::is_shell(fg) {
            return;
        }
        self.quit_target = fg.0 as isize;
        let name = quit_app::window_app_name(fg).unwrap_or_else(|| t!("the app").into());
        self.notify(glyph::CLOSE, tf!("Hold {} to close {name}", pretty_hotkey(&self.cfg.quit_app.hotkey)));
        self.quit_hold = Some(unsafe { SetTimer(None, 0, self.cfg.quit_app.hold_ms.clamp(200, 3000), None) });
    }

    fn cancel_quit_hold(&mut self) {
        if let Some(timer) = self.quit_hold.take() {
            unsafe {
                let _ = KillTimer(None, timer);
            }
        }
    }

    /// The shortcut was held long enough.
    fn on_quit_held(&mut self) {
        // "Released" arrives through a channel without waking the loop: read it before
        // deciding.
        self.drain_events();
        if self.quit_hold.is_none() {
            return;
        }
        self.cancel_quit_hold();
        // If another window came up meanwhile, that one isn't closed.
        if unsafe { GetForegroundWindow() }.0 as isize == self.quit_target {
            self.quit_foreground();
        }
    }

    // --- Sound ---------------------------------------------------------------

    fn toggle_mic(&self) {
        match audio_devices::toggle_mic_mute() {
            Ok((true, _)) => self.notify(glyph::MIC_OFF, t!("Microphone muted")),
            Ok((false, _)) => self.notify(glyph::MICROPHONE, t!("Microphone on")),
            Err(err) => {
                tracing::warn!("mute the microphone: {err:#}");
                self.notify(glyph::WARNING, t!("I can't find a microphone"));
            }
        }
    }

    fn next_output(&self) {
        match audio_devices::next_output() {
            Ok(Some(name)) => self.notify(glyph::SPEAKERS, tf!("Sound through {name}")),
            Ok(None) => self.notify(glyph::SPEAKERS, t!("There's only one audio output")),
            Err(err) => {
                tracing::warn!("switch the audio output: {err:#}");
                self.notify(glyph::WARNING, t!("Couldn't change the audio output"));
            }
        }
    }

    // --- Tools -----------------------------------------------------------------

    fn quick(&mut self, action: QuickAction) {
        match action {
            QuickAction::Theme => match quick_actions::toggle_theme() {
                Some(true) => self.notify(glyph::SUN, t!("Light mode")),
                Some(false) => self.notify(glyph::MOON, t!("Dark mode")),
                None => self.notify(glyph::WARNING, t!("Couldn't change the theme")),
            },
            QuickAction::EmptyBin => quick_actions::empty_recycle_bin(),
            QuickAction::DesktopIcons => match quick_actions::toggle_desktop_icons() {
                Some(true) => self.notify(glyph::DESKTOP_ICONS, t!("Desktop icons visible")),
                Some(false) => self.notify(glyph::DESKTOP_ICONS, t!("Desktop icons hidden")),
                None => self.notify(glyph::WARNING, t!("I can't find the desktop")),
            },
            QuickAction::CopyText => self.pick(Mode::Text),
            QuickAction::Cleaning => self.start_cleaning(),
        }
    }

    /// Freezes the screen to choose text, a color, a measurement or an area.
    fn pick(&self, mode: Mode) {
        screen_pick::start(mode, self.pick_tx.clone(), self.main_thread, WM_APP_WAKE);
    }

    fn start_crop(&self) {
        match crop_lock::target() {
            Some(target) => self.pick(Mode::Crop { target }),
            None => self.notify(glyph::CROP, t!("First activate the window you want to crop")),
        }
    }

    fn toggle_highlighter(&mut self) {
        self.highlighting = !self.highlighting;
        if self.highlighting {
            self.notify(glyph::HIGHLIGHT, t!("Highlight clicks on"));
        } else {
            mouse_fx::stop_highlighting();
            self.notify(glyph::HIGHLIGHT, t!("Highlight clicks off"));
        }
        self.apply_hooks();
    }

    /// Copies `text` and says so on the island.
    fn copy(&self, icon: char, text: String, done: String) {
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(text)) {
            Ok(()) => self.notify(icon, done),
            Err(err) => {
                tracing::warn!("clipboard: {err}");
                self.notify(glyph::WARNING, t!("Couldn't copy to the clipboard"));
            }
        }
    }

    fn on_picked(&mut self, picked: Picked) {
        match picked {
            Picked::Text(Ok(text)) if text.is_empty() => self.notify(glyph::COPY, t!("I found no text there")),
            Picked::Text(Ok(text)) => {
                let n = text.chars().count();
                self.copy(glyph::COPY, text, tf!("Text copied ({n} characters)"));
            }
            Picked::Text(Err(err)) => {
                tracing::warn!("frozen screen: {err:#}");
                self.notify(glyph::WARNING, err.to_string());
            }
            Picked::Color(rgb) => {
                let text = self.cfg.tools.color_format.format(rgb);
                self.copy(glyph::COLOR, text.clone(), tf!("{text} copied"));
            }
            Picked::Watch(rect) => {
                self.watch = Some(features::watch::Watch::start(rect));
                self.notify(glyph::EYE, t!("Watching the area: I'll tell you when it changes"));
                if let (Some(ui), Some(w)) = (&self.ui, &self.watch) {
                    ui.set_watch(Some(w.view()));
                }
            }
            Picked::Capture(pixels, w, h) if self.cfg.tools.edit_capture => self.edit_capture(pixels, w, h),
            Picked::Capture(pixels, w, h) => self.save_capture(&pixels, w, h),
            Picked::Pin(pixels, w, h, at) => {
                if let Err(err) = features::pin_capture::open(pixels, w, h, at, kyse_ui::dark_mode(&self.cfg), kyse_ui::accent_rgb(&self.cfg)) {
                    tracing::warn!("pin capture: {err:#}");
                    self.notify(glyph::WARNING, t!("I could not pin the capture"));
                }
            }
            Picked::Measure(w, h) => {
                let text = format!("{w} × {h}");
                self.copy(glyph::RULER, text.clone(), tf!("{text} px copied"));
            }
            Picked::Region { target, rect } => match crop_lock::open(target, rect) {
                Ok(()) => self.notify(glyph::CROP, t!("Crop pinned. Double-click brings the original window")),
                Err(err) => {
                    tracing::warn!("crop window: {err:#}");
                    self.notify(glyph::WARNING, err.to_string());
                }
            },
        }
    }

    fn edit_capture(&self, pixels: Vec<u8>, w: u32, h: u32) {
        let post = poster(&self.job_tx, self.main_thread);
        let done = move |done| {
            post(Job::Edited(done));
        };
        let (dark, accent) = (kyse_ui::dark_mode(&self.cfg), kyse_ui::accent_rgb(&self.cfg));
        // If the window can't be opened, at least the capture isn't lost.
        if let Err(err) = features::capture_editor::open(pixels.clone(), w, h, dark, accent, Box::new(done)) {
            tracing::warn!("edit the capture: {err:#}");
            self.save_capture(&pixels, w, h);
        }
    }

    fn edited_capture(&self, done: Done) {
        match done {
            Done::Save(pixels, w, h) => self.save_capture(&pixels, w, h),
            Done::Copy(pixels, w, h) => match features::clipboard_image::write_pixels(pixels, w, h) {
                Ok(()) => self.notify(glyph::COPY, t!("Capture copied")),
                Err(err) => {
                    tracing::warn!("copy the capture: {err}");
                    self.notify(glyph::WARNING, t!("Couldn't copy the capture"));
                }
            },
        }
    }

    fn save_capture(&self, pixels: &[u8], w: u32, h: u32) {
        match capture::save(pixels, w, h) {
            Ok(path) => {
                let island = &self.cfg.island;
                if island.enabled && island.shelf {
                    if let Some(ui) = &self.ui {
                        ui.add_to_shelf(vec![path]);
                    }
                    self.notify(glyph::CAMERA, t!("Capture on the shelf: drag it wherever you want"));
                } else {
                    self.notify(glyph::CAMERA, t!("Capture saved in Pictures › Kyse Captures"));
                }
            }
            Err(err) => {
                tracing::warn!("capture: {err:#}");
                self.notify(glyph::WARNING, t!("Couldn't save the capture"));
            }
        }
    }

    fn start_cleaning(&mut self) {
        if self.cleaning.is_some() {
            return;
        }
        let seconds = self.cfg.tools.cleaning_seconds.clamp(10, 600);
        self.cleaning = Cleaning::start(seconds);
        if self.cleaning.is_some() {
            self.apply_hooks();
        }
    }

    fn stop_cleaning(&mut self) {
        if self.cleaning.take().is_some() {
            self.apply_hooks();
            self.notify(glyph::CHECK, t!("Cleaning mode finished"));
        }
    }

    /// A Windows notification, told on the island.
    fn on_toast(&mut self, event: features::notifications::Event) {
        use features::notifications::Event;
        if self.paused || !(self.cfg.island.notices_on() && self.cfg.island.notifications) {
            return;
        }
        let toast = match event {
            Event::Arrived(toast) => toast,
            Event::Denied => {
                self.notify(glyph::BELL, t!("Windows does not allow reading notifications: Settings › Privacy › Notifications"));
                return;
            }
        };
        let code = self.cfg.island.notification_codes.then(|| toast.code()).flatten();
        match (code, &self.ui) {
            (Some(code), Some(ui)) => ui.notify_code(toast.icon(), glyph::BELL, toast.app, code),
            _ => self.notify_app(toast.icon(), glyph::BELL, toast.line()),
        }
    }

    fn copy_code(&self, code: String) {
        match arboard::Clipboard::new().and_then(|mut c| c.set_text(code)) {
            Ok(()) => self.notify(glyph::CHECK, t!("Code copied")),
            Err(err) => tracing::warn!("copy the code: {err}"),
        }
    }

    /// Connects the Claude Code limits, or disconnects them.
    fn toggle_claude_limits(&mut self) {
        use features::claude_limits as limits;
        let on = !limits::connected();
        match limits::set_connected(on) {
            Ok(()) if on => self.notify(glyph::EFFECTS, t!("Done: the limits arrive with your next message in Claude Code")),
            Ok(()) => self.notify(glyph::EFFECTS, t!("Claude Code is back to how it was")),
            Err(err) => self.notify(glyph::WARNING, err.to_string()),
        }
        if let Some(ui) = &self.ui {
            ui.set_claude_limits(limits::connected());
        }
    }

    fn on_battery(&mut self, levels: Vec<(String, u8)>) {
        if let Some(ui) = &self.ui {
            ui.set_accessories(levels.clone());
        }
        if !(self.cfg.island.notices_on() && self.cfg.island.battery_alerts) {
            return;
        }
        for (name, level) in levels {
            if u32::from(level) <= self.cfg.island.battery_threshold && self.battery_warned.insert(name.clone()) {
                self.notify(glyph::BATTERY_LOW, tf!("{name}: {level}% battery left"));
            } else if level >= BATTERY_REARM {
                self.battery_warned.remove(&name);
            }
        }
    }

    fn notify(&self, icon: char, text: impl Into<String>) {
        if let Some(ui) = &self.ui {
            ui.notify(icon, text);
        }
    }

    /// An alert about an app: with its icon, if it can be found.
    fn notify_app(&self, app: impl Into<AppIcon>, icon: char, text: impl Into<String>) {
        if let Some(ui) = &self.ui {
            ui.notify_app(app.into(), icon, text);
        }
    }
}

/// The icon of the app in front. Its program, in case the window closes before
/// the icon is taken.
fn foreground_icon() -> Vec<IconSource> {
    let window = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() };
    let program = quit_app::program_of(window).map(IconSource::Program);
    std::iter::once(IconSource::Window(window.0 as isize)).chain(program).collect()
}

/// One line to recognize what was copied.
fn clip_title(entry: &features::clipboard_watch::Entry, max: usize) -> String {
    match &entry.image {
        Some(image) => tf!("Image, {} × {}", image.width, image.height),
        // Each word takes up at least one character: no more than `max` are needed.
        None => entry.text.split_whitespace().take(max).collect::<Vec<_>>().join(" ").chars().take(max).collect(),
    }
}

/// Adds the action or, if it is already there (even written another way),
/// removes it.
fn toggle_action(actions: &mut Vec<String>, text: String) {
    use kyse_core::automations::Do;
    let wanted = Do::parse(&text);
    match actions.iter().position(|a| *a == text || wanted.is_some() && Do::parse(a) == wanted) {
        Some(i) => {
            actions.remove(i);
        }
        None => actions.push(text),
    }
}

/// The condition happens in a moment: there is no "while it lasts".
fn is_instant(when: &str) -> bool {
    kyse_core::automations::When::parse(when).is_some_and(|w| w.instant())
}

fn hotkey_label(text: &str, hotkey: &str) -> String {
    format!("{text}\t{}", pretty_hotkey(hotkey))
}

/// Short title for the closed island: at most 18 letters.
fn short_title(title: &str) -> String {
    let mut out: String = title.chars().take(18).collect();
    if title.chars().count() > 18 {
        out.push('…');
    }
    out
}
