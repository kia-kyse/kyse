//! Installable features: each one can be removed from Settings › Features. Once
//! removed, it disappears from the panel, from Settings and from the tray, and
//! isn't loaded (its switches are turned off, so neither its hook nor its
//! shortcut are registered).

use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::config::Config;

/// The app says it at startup: `core` doesn't ask Windows anything.
static WINDOWS_10: AtomicBool = AtomicBool::new(false);

pub fn set_windows_10(yes: bool) {
    WINDOWS_10.store(yes, Ordering::Relaxed);
}

pub fn windows_10() -> bool {
    WINDOWS_10.load(Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Module {
    // Windows
    PinWindow,
    CropLock,
    QuitApp,
    Zones,
    RestoreWindows,
    VirtualDesktops,
    // Mouse and keyboard
    Snippets,
    MouseTweaks,
    QuickAccent,
    FindMouse,
    Highlighter,
    MouseButtons,
    CopilotKey,
    // Clipboard and files
    PastePlain,
    TextTools,
    CleanUrls,
    ClipboardHistory,
    Shelf,
    Peek,
    // Sound
    MuteMic,
    SwitchOutput,
    FollowOutput,
    BluetoothAudio,
    // Power and screen
    KeepAwake,
    AutoTheme,
    MonitorControl,
    // Tools
    CommandBar,
    Processes,
    Notes,
    Reminders,
    FileLocks,
    EjectUsb,
    AppTime,
    Capture,
    PinCapture,
    TextActions,
    AltDrag,
    AppWindows,
    ShortcutSheet,
    ShareToPhone,
    BulkRename,
    ConvertImages,
    TidyDownloads,
    // Only in the right-click menu
    EmptyFolder,
    IntoNewFolder,
    UnpackFolder,
    EmptySubfolders,
    Automations,
    ColorPicker,
    ScreenRuler,
    CopyText,
    QuickActions,
    Cleaning,
    SystemMonitor,
    Timer,
    // Dynamic Island
    Island,
    Downloads,
    Calendar,
    Lyrics,
    Notifications,
    // Desktop
    HotCorners,
    TaskbarLook,
    MenuBar,
    Dock,
    ControlCenter,
    Widgets,
    // Maintenance: each tool, separately.
    CleanUp,
    DiskSpace,
    Performance,
    AppUpdates,
    Duplicates,
    PcHealth,
    Uninstaller,
    // Automation
    /// The ones each person writes or imports.
    Functions,
    Profiles,
}

impl Module {
    pub const ALL: [Module; 75] = [
        Module::PinWindow,
        Module::CropLock,
        Module::QuitApp,
        Module::Zones,
        Module::RestoreWindows,
        Module::VirtualDesktops,
        Module::Snippets,
        Module::MouseTweaks,
        Module::QuickAccent,
        Module::FindMouse,
        Module::Highlighter,
        Module::MouseButtons,
        Module::CopilotKey,
        Module::PastePlain,
        Module::TextTools,
        Module::CleanUrls,
        Module::ClipboardHistory,
        Module::Shelf,
        Module::Peek,
        Module::MuteMic,
        Module::SwitchOutput,
        Module::FollowOutput,
        Module::BluetoothAudio,
        Module::KeepAwake,
        Module::AutoTheme,
        Module::MonitorControl,
        Module::CommandBar,
        Module::Processes,
        Module::Notes,
        Module::Reminders,
        Module::FileLocks,
        Module::EjectUsb,
        Module::AppTime,
        Module::Capture,
        Module::PinCapture,
        Module::TextActions,
        Module::AltDrag,
        Module::AppWindows,
        Module::ShortcutSheet,
        Module::ShareToPhone,
        Module::BulkRename,
        Module::ConvertImages,
        Module::TidyDownloads,
        Module::EmptyFolder,
        Module::IntoNewFolder,
        Module::UnpackFolder,
        Module::EmptySubfolders,
        Module::ColorPicker,
        Module::ScreenRuler,
        Module::CopyText,
        Module::QuickActions,
        Module::Cleaning,
        Module::SystemMonitor,
        Module::Timer,
        Module::Island,
        Module::Downloads,
        Module::Calendar,
        Module::Lyrics,
        Module::Notifications,
        Module::HotCorners,
        Module::TaskbarLook,
        Module::MenuBar,
        Module::Dock,
        Module::ControlCenter,
        Module::Widgets,
        Module::Profiles,
        Module::Automations,
        Module::Functions,
        Module::CleanUp,
        Module::DiskSpace,
        Module::Performance,
        Module::AppUpdates,
        Module::Duplicates,
        Module::PcHealth,
        Module::Uninstaller,
    ];

    /// Group in the features page: the name of its page in the sidebar or, if it
    /// has one of its own, its group's. Whether this Windows can handle it: the
    /// transparent taskbar gets into the Windows 11 taskbar, and the Windows 10 one
    /// is something else.
    pub fn available(self) -> bool {
        self != Module::TaskbarLook || !windows_10()
    }

    /// The ones offered on this Windows.
    pub fn offered() -> impl Iterator<Item = Module> {
        Module::ALL.into_iter().filter(|m| m.available())
    }

    pub fn category(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow | CropLock | QuitApp | Zones | RestoreWindows | VirtualDesktops | AltDrag | AppWindows => t!("Windows|app windows"),
            Snippets | MouseTweaks | QuickAccent | FindMouse | Highlighter | MouseButtons | CopilotKey | ShortcutSheet => t!("Mouse and keyboard"),
            PastePlain | TextTools | CleanUrls | ClipboardHistory | Shelf | Peek | TextActions | ShareToPhone | BulkRename | ConvertImages | TidyDownloads => t!("Clipboard and files"),
            EmptyFolder | IntoNewFolder | UnpackFolder | EmptySubfolders => t!("Context menu"),
            MuteMic | SwitchOutput | FollowOutput | BluetoothAudio => t!("Sound"),
            KeepAwake | AutoTheme | MonitorControl => t!("Power and screen"),
            CommandBar | Processes | Notes | Reminders | FileLocks | EjectUsb | AppTime | Capture | PinCapture | ColorPicker | ScreenRuler | CopyText | QuickActions | Cleaning | SystemMonitor | Timer => {
                t!("Tools")
            }
            Island | Downloads | Calendar | Lyrics | Notifications => "Dynamic Island",
            HotCorners | TaskbarLook | MenuBar | Dock | ControlCenter | Widgets => t!("Desktop"),
            Automations | Functions | Profiles => t!("Automation"),
            CleanUp | DiskSpace | Performance | AppUpdates | Duplicates | PcHealth | Uninstaller => t!("Maintenance"),
        }
    }

    pub fn label(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow => t!("Pin windows on top"),
            CropLock => t!("Crop and pin"),
            QuitApp => t!("Close the active app"),
            Zones => t!("Window zones"),
            RestoreWindows => t!("Windows back in place"),
            VirtualDesktops => t!("Virtual desktops"),
            MouseButtons => t!("Mouse side buttons"),
            CopilotKey => t!("Copilot key"),
            BluetoothAudio => t!("Connect Bluetooth headphones"),
            MonitorControl => t!("Monitor control"),
            PinCapture => t!("Pin a capture"),
            Notifications => t!("Notifications on the island"),
            Snippets => t!("Text expansion"),
            MouseTweaks => t!("Mouse and keyboard tweaks"),
            QuickAccent => t!("Quick accents"),
            FindMouse => t!("Find the mouse"),
            Highlighter => t!("Highlight clicks"),
            PastePlain => t!("Paste as plain text"),
            TextTools => t!("Paste transformed"),
            CleanUrls => t!("Clean links"),
            ClipboardHistory => t!("Clipboard history"),
            Shelf => t!("File shelf"),
            Peek => t!("Preview with Space"),
            MuteMic => t!("Mute the microphone"),
            SwitchOutput => t!("Switch audio output"),
            FollowOutput => t!("Follow the new device"),
            KeepAwake => t!("Keep awake"),
            AutoTheme => t!("Automatic dark mode"),
            CommandBar => t!("Quick search"),
            Processes => t!("Processes"),
            Notes => t!("Quick note"),
            FileLocks => t!("Who's using this file"),
            Reminders => t!("Reminders"),
            ConvertImages => t!("Convert images"),
            TidyDownloads => t!("Tidy Downloads"),
            EmptyFolder => t!("Empty folder contents"),
            IntoNewFolder => t!("Move into a new folder"),
            UnpackFolder => t!("Take everything out of a folder"),
            EmptySubfolders => t!("Delete empty subfolders"),
            EjectUsb => t!("Eject USB"),
            AppTime => t!("Time per app"),
            Capture => t!("Quick capture"),
            TextActions => t!("Text actions"),
            AltDrag => t!("Alt + drag"),
            AppWindows => t!("Windows of the same app"),
            ShortcutSheet => t!("Shortcut cheat sheet"),
            ShareToPhone => t!("Send to phone"),
            BulkRename => t!("Rename many files"),
            Automations => t!("Automations"),
            ColorPicker => t!("Color picker"),
            ScreenRuler => t!("Screen ruler"),
            CopyText => t!("Copy text from the screen"),
            QuickActions => t!("Quick actions"),
            Cleaning => t!("Cleaning mode"),
            SystemMonitor => t!("System monitor"),
            Timer => t!("Timer"),
            Island => "Dynamic Island",
            Downloads => t!("Download alerts"),
            Calendar => t!("Calendar in the island"),
            Lyrics => t!("Lyrics of what's playing"),
            HotCorners => t!("Hot corners"),
            TaskbarLook => t!("Transparent taskbar"),
            MenuBar => t!("Mac-style menu bar"),
            Dock => "Dock",
            ControlCenter => t!("Control center"),
            Widgets => t!("Desktop widgets"),
            CleanUp => t!("Cleanup"),
            DiskSpace => t!("Disk space"),
            Performance => t!("Performance"),
            AppUpdates => t!("Updates"),
            Duplicates => t!("Duplicates"),
            PcHealth => t!("PC health"),
            Uninstaller => t!("Uninstall"),
            Functions => t!("Custom functions"),
            Profiles => t!("Profiles"),
        }
    }

    /// Words someone would search for it with and that aren't in its name:
    /// synonyms, what it is for and similar programs. Untranslated: the key passed
    /// to `tr` or `tr_in`.
    pub(crate) fn keywords(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow => n!("always on top pin window stay above float"),
            CropLock => n!("crop window thumbnail pip picture in picture live part floating"),
            QuitApp => n!("quit close exit app program mac alt q kill"),
            Zones => n!("snap tile layout split screen fancyzones columns grid arrange windows"),
            RestoreWindows => n!("remember window positions monitor dock undock restore layout sleep"),
            VirtualDesktops => n!("workspaces spaces switch desktop move window"),
            MouseButtons => n!("mouse extra side buttons remap assign x1 x2 back forward"),
            CopilotKey => n!("keyboard remap change assign button ai artificial intelligence right ctrl f23 microsoft"),
            BluetoothAudio => n!("headphones earbuds airpods pair wireless connect speaker headset"),
            MonitorControl => n!("brightness contrast external display ddc hdmi displayport input dim screen"),
            PinCapture => n!("pin screenshot float image reference snipaste on top"),
            Notifications => n!("notifications messages alerts whatsapp mail verification code otp 2fa"),
            Snippets => n!("snippets text expander abbreviation template autotext signature replace typing"),
            MouseTweaks => n!("mouse acceleration precision double click chatter debounce focus follows keyboard"),
            QuickAccent => n!("accents diacritics special characters symbols umlaut tilde euro letters"),
            FindMouse => n!("find mouse pointer cursor lost locate spotlight"),
            Highlighter => n!("highlight clicks presentation recording tutorial mouse demo screencast"),
            PastePlain => n!("paste plain text without formatting clipboard unformatted"),
            TextTools => n!("uppercase lowercase case convert transform join lines paste"),
            CleanUrls => n!("url link privacy tracking utm clean share strip"),
            ClipboardHistory => n!("clipboard history copied previous paste manager ditto"),
            Shelf => n!("file shelf drag drop tray temporary dropover hold move files"),
            Peek => n!("quick look preview file space mac pdf image"),
            MuteMic => n!("mute microphone mic call meeting zoom teams discord voice"),
            SwitchOutput => n!("audio output speakers headphones sound device switch change"),
            FollowOutput => n!("automatic audio device plugged headphones speakers sound new default"),
            KeepAwake => n!("caffeine keep awake prevent sleep screen on insomnia no suspend power"),
            AutoTheme => n!("dark mode light theme night sunset sunrise schedule appearance"),
            CommandBar => n!("spotlight launcher search open apps files calculator command palette raycast currency units"),
            Processes => n!("task manager kill frozen hung not responding end process memory"),
            Notes => n!("notes sticky note scratchpad write memo jot"),
            FileLocks => n!("locked file in use cannot delete unlock folder who uses unlocker"),
            Reminders => n!("reminder alarm alert remember task todo later time"),
            ConvertImages => n!("photo resize compress jpg jpeg png webp heic format shrink picture"),
            EmptyFolder => n!("clear delete contents inside right click context menu explorer recycle bin"),
            IntoNewFolder => n!("group files selection new folder right click context menu explorer"),
            UnpackFolder => n!("flatten unpack move up nested zip folder inside folder right click context menu explorer"),
            EmptySubfolders => n!("clean empty folders tidy delete right click context menu explorer"),
            TidyDownloads => n!("organize folder clean mess sort files declutter"),
            EjectUsb => n!("safely remove flash drive pendrive external disk unplug eject"),
            AppTime => n!("screen time usage statistics productivity hours tracking"),
            Capture => n!("screenshot snip print screen printscreen grab image region"),
            TextActions => n!("translate search google selection calculate popclip ai count words"),
            AltDrag => n!("move resize window alt drag linux anywhere altsnap"),
            AppWindows => n!("switch cycle windows same app alt tab mac next"),
            ShortcutSheet => n!("cheat sheet keyboard shortcuts hotkeys help guide keys"),
            ShareToPhone => n!("phone send files share qr wifi android iphone airdrop transfer photos receive"),
            BulkRename => n!("batch rename mass multiple files names number photos"),
            Automations => n!("rules automatic when then ifttt trigger macro schedule"),
            ColorPicker => n!("eyedropper hex rgb hsl design color code picker"),
            ScreenRuler => n!("measure pixels distance size width height design ruler"),
            CopyText => n!("ocr recognize read extract text image video"),
            QuickActions => n!("empty trash recycle bin hide desktop icons theme toggle buttons"),
            Cleaning => n!("clean keyboard mouse screen lock keys wipe dust"),
            SystemMonitor => n!("cpu ram gpu usage network speed resources stats performance"),
            Timer => n!("countdown stopwatch alarm pomodoro study focus minutes break"),
            Island => n!("notch iphone mac music player spotify volume clock battery media"),
            Downloads => n!("browser file finished notification progress chrome"),
            Calendar => n!("agenda meeting event appointment google outlook ical schedule"),
            Lyrics => n!("lyrics karaoke song music spotify sing words"),
            HotCorners => n!("hot corners edge gesture mac lock show desktop mouse"),
            TaskbarLook => n!("translucenttb transparent glass blur acrylic color customize"),
            MenuBar => n!("macos apple top bar menubar status icons hide taskbar seelen mydockfinder"),
            Dock => n!("mac app launcher icons favorites bar magnification rocketdock genie launchpad"),
            ControlCenter => n!("mac wifi bluetooth night light focus brightness volume quick settings toggles"),
            Widgets => n!("mac clock calendar weather forecast battery cpu wallpaper gadgets rainmeter"),
            CleanUp => n!("junk temp files cache free space ccleaner delete trash disk full"),
            DiskSpace => n!("storage full treesize windirstat large folders big files analyze"),
            Performance => n!("slow speed up optimize fast startup boot fps games tweak"),
            AppUpdates => n!("update upgrade new version winget programs install"),
            Duplicates => n!("duplicate files copies same photos free space identical"),
            PcHealth => n!("temperature smart hard drive ssd lifespan wear battery diagnostics heat"),
            Uninstaller => n!("uninstall remove delete programs leftovers revo apps"),
            Functions => n!("extensions plugins scripts powershell custom create import"),
            Profiles => n!("modes work gaming study night focus switch settings presets"),
        }
    }

    pub fn description(self) -> &'static str {
        use Module::*;
        match self {
            PinWindow => t!("A window that's always visible, with a shortcut"),
            CropLock => t!("Part of a window, floating on top"),
            QuitApp => t!("Alt+Q quits the app, like on a Mac"),
            Zones => t!("Drag a window with Shift and drop it in a zone"),
            RestoreWindows => t!("When you reconnect a screen, each window goes back to where it was"),
            VirtualDesktops => t!("Go to any desktop or take the window along, from the keyboard"),
            MouseButtons => t!("Make back and forward do something else: copy, pause, capture…"),
            CopilotKey => t!("Make it open the search, an app or a link, or be right Ctrl again"),
            BluetoothAudio => t!("Connect or disconnect them with a shortcut, without opening Settings"),
            MonitorControl => t!("Brightness, contrast and input of external monitors, from the keyboard"),
            PinCapture => t!("An area of the screen stays floating on top of everything"),
            Notifications => t!("The Windows ones, with codes ready to copy"),
            Snippets => t!("An abbreviation you type is replaced with text"),
            MouseTweaks => t!("No acceleration, focus that follows the mouse and filters"),
            QuickAccent => t!("Hold a letter to choose its accent"),
            FindMouse => t!("Ctrl twice points out the pointer"),
            Highlighter => t!("A circle marks each click"),
            PastePlain => t!("Pastes without formatting"),
            TextTools => t!("Uppercase, lowercase or single line"),
            CleanUrls => t!("Removes tracking from copied links"),
            ClipboardHistory => t!("What you last copied, searchable"),
            Shelf => t!("Leave files in the island for later"),
            Peek => t!("Look at a file in File Explorer without opening it"),
            MuteMic => t!("Mute or unmute from any app"),
            SwitchOutput => t!("Speakers, headphones… with a shortcut"),
            FollowOutput => t!("When you connect headphones, the sound moves to them"),
            KeepAwake => t!("Keep the PC from sleeping"),
            AutoTheme => t!("Light by day, dark by night"),
            CommandBar => t!("One field that finds and does anything in Kyse"),
            Processes => t!("Find a process and close it"),
            Notes => t!("A floating note that saves itself"),
            FileLocks => t!("Which program won't let you delete or move a file"),
            Reminders => t!("Type “in 20 min take the pizza out” in the finder and Kyse reminds you"),
            ConvertImages => t!("Turns the images selected in File Explorer into JPG or PNG, or shrinks them"),
            TidyDownloads => t!("Moves each loose file to the folder for its type, and you can undo it"),
            EmptyFolder => t!("Adds an option to the right-click menu of folders. It asks first and keeps the folder"),
            IntoNewFolder => t!("Adds an option to the right-click menu: puts what you selected in a new folder"),
            UnpackFolder => t!("Adds an option to the right-click menu of folders: moves what is inside one level up"),
            EmptySubfolders => t!("Adds an option to the right-click menu of folders. It shows which ones first"),
            EjectUsb => t!("Ejects a USB drive and, if it won’t go, says which program is using it"),
            AppTime => t!("How long you used each program today and this week. Stays on this PC"),
            Capture => t!("An area of the screen, straight to the island's shelf"),
            TextActions => t!("Select text and search, translate, calculate or change it"),
            AltDrag => t!("Move a window from any point while holding Alt; with the right button, resize it"),
            AppWindows => t!("Goes to the next window of the app you're using, like on a Mac"),
            ShortcutSheet => t!("Hold Ctrl for a moment to see the shortcuts of the app in front of you"),
            ShareToPhone => t!("Files from the PC to your phone with a QR code, over your home network, no cloud"),
            BulkRename => t!("Several files at once, with a preview: number, replace or add text"),
            Automations => t!("“When this happens, do that” rules: headphones, battery, games and apps"),
            ColorPicker => t!("Copies the color of any point"),
            ScreenRuler => t!("Measures in pixels"),
            CopyText => t!("The text in an image, to the clipboard"),
            QuickActions => t!("Theme, recycle bin and icons in one click"),
            Cleaning => t!("Locks keyboard and mouse so you can clean them"),
            SystemMonitor => t!("CPU, memory, network and battery"),
            Timer => t!("Countdown and pomodoro in the island"),
            Island => t!("Music, alerts and shelf at the top of the screen"),
            Downloads => t!("The island tells you when a download finishes"),
            Calendar => t!("The next meeting and how long until it starts"),
            Lyrics => t!("Lyrics in sync with the song"),
            HotCorners => t!("Actions when you move the mouse to a corner"),
            TaskbarLook => t!("Clear, a color or glass"),
            MenuBar => t!("The app in use, the icons and the clock at the top"),
            Dock => t!("Your apps in a bar with magnification, like on a Mac"),
            ControlCenter => t!("Connections, brightness, volume and music in one place"),
            Widgets => t!("Clock, calendar, weather and more on the wallpaper"),
            Profiles => t!("Work, Gaming, Class: several changes at once, with a click or a rule"),
            Functions => t!("Create your own or import others': links, templates and scripts"),
            CleanUp => t!("Clears temporary files, caches and the Recycle Bin"),
            DiskSpace => t!("A map of what takes up the most space"),
            Performance => t!("Apps that open at startup and tweaks that lighten Windows"),
            AppUpdates => t!("Brings installed apps up to date, with winget"),
            Duplicates => t!("Finds repeated files, even under another name"),
            PcHealth => t!("Disks, battery and temperatures"),
            Uninstaller => t!("Removes apps and what they leave behind"),
        }
    }

    /// Turns off its switches (when it is removed).
    pub fn turn_off(self, c: &mut Config) {
        use Module::*;
        match self {
            PinWindow => c.pin_window.enabled = false,
            CropLock => c.tools.crop_lock = false,
            QuitApp => c.quit_app.enabled = false,
            Zones => c.zones.enabled = false,
            RestoreWindows => c.zones.restore_windows = false,
            VirtualDesktops => c.desktops.enabled = false,
            MouseButtons => {
                c.input.back_button = Default::default();
                c.input.forward_button = Default::default();
            }
            CopilotKey => c.input.copilot_key = Default::default(),
            BluetoothAudio => c.audio.bluetooth = false,
            MonitorControl => c.monitors.enabled = false,
            PinCapture => c.tools.pin_capture = false,
            Notifications => c.island.notifications = false,
            Snippets => c.input.snippets_enabled = false,
            MouseTweaks => {
                c.input.no_acceleration = false;
                c.input.focus_follows_mouse = false;
                c.input.click_filter = false;
                c.input.key_filter = false;
            }
            QuickAccent => c.input.quick_accent = false,
            FindMouse => c.input.find_mouse = false,
            Highlighter => c.input.mouse_highlighter = false,
            PastePlain => c.paste_plain.enabled = false,
            TextTools => c.text_tools.enabled = false,
            CleanUrls => c.clipboard.clean_urls = false,
            ClipboardHistory => c.clipboard.history = false,
            Shelf => c.island.shelf = false,
            Peek => c.clipboard.peek = false,
            MuteMic => c.audio.mute_mic = false,
            SwitchOutput => c.audio.switch_output = false,
            FollowOutput => c.audio.follow_new_output = false,
            KeepAwake => c.keep_awake.enabled = false,
            AutoTheme => c.auto_theme.enabled = false,
            CommandBar => c.tools.command_bar = false,
            Processes => c.tools.processes = false,
            Notes => c.tools.notes = false,
            FileLocks => c.tools.file_locks = false,
            Reminders => c.tools.reminders = false,
            ConvertImages => c.tools.convert_images = false,
            TidyDownloads => c.tools.tidy_downloads = false,
            EmptyFolder => c.tools.empty_folder = false,
            IntoNewFolder => c.tools.into_new_folder = false,
            UnpackFolder => c.tools.unpack_folder = false,
            EmptySubfolders => c.tools.empty_subfolders = false,
            EjectUsb => c.tools.eject_usb = false,
            AppTime => c.tools.app_time = false,
            Capture => c.tools.capture = false,
            TextActions => c.tools.text_actions = false,
            AltDrag => c.input.alt_drag = false,
            AppWindows => c.input.app_windows = false,
            ShortcutSheet => c.input.shortcut_sheet = false,
            ShareToPhone => c.tools.share_phone = false,
            BulkRename => c.tools.bulk_rename = false,
            Automations => c.automations.enabled = false,
            Functions => c.functions.enabled = false,
            Profiles => c.profiles.active.clear(),
            ColorPicker => c.tools.color_picker = false,
            ScreenRuler => c.tools.screen_ruler = false,
            CopyText => c.tools.copy_text = false,
            QuickActions => c.tools.quick_actions = false,
            Cleaning => {}
            SystemMonitor => c.tools.monitor_in_panel = false,
            Timer => c.timer.running = false,
            Island => c.island.enabled = false,
            Downloads => c.island.downloads = false,
            Calendar => c.calendar.enabled = false,
            Lyrics => c.island.lyrics = false,
            HotCorners => c.hot_corners.enabled = false,
            TaskbarLook => c.bar.enabled = false,
            MenuBar => c.set_menu_bar(false),
            Dock => c.dock.enabled = false,
            ControlCenter => c.control_center.enabled = false,
            Widgets => c.widgets.enabled = false,
            // It only does something when asked: there is nothing to turn off.
            CleanUp | DiskSpace | Performance | AppUpdates | Duplicates | PcHealth | Uninstaller => {}
        }
    }

    /// Turns on its main switch (when it is installed again).
    pub fn turn_on(self, c: &mut Config) {
        use Module::*;
        let defaults = Config::default();
        match self {
            PinWindow => c.pin_window.enabled = true,
            CropLock => c.tools.crop_lock = true,
            QuitApp => c.quit_app.enabled = true,
            Zones => c.zones.enabled = true,
            RestoreWindows => c.zones.restore_windows = true,
            VirtualDesktops => c.desktops.enabled = true,
            BluetoothAudio => c.audio.bluetooth = true,
            MonitorControl => c.monitors.enabled = true,
            PinCapture => c.tools.pin_capture = true,
            Notifications => c.island.notifications = true,
            Snippets => c.input.snippets_enabled = true,
            MouseTweaks | MouseButtons | CopilotKey | Cleaning | Timer | Profiles => {}
            QuickAccent => c.input.quick_accent = true,
            FindMouse => c.input.find_mouse = true,
            Highlighter => c.input.mouse_highlighter = true,
            PastePlain => c.paste_plain.enabled = true,
            TextTools => c.text_tools.enabled = true,
            CleanUrls => c.clipboard.clean_urls = true,
            ClipboardHistory => c.clipboard.history = true,
            Shelf => c.island.shelf = true,
            Peek => c.clipboard.peek = true,
            MuteMic => c.audio.mute_mic = true,
            SwitchOutput => c.audio.switch_output = true,
            FollowOutput => c.audio.follow_new_output = true,
            KeepAwake => {}
            AutoTheme => c.auto_theme.enabled = true,
            CommandBar => c.tools.command_bar = true,
            Processes => c.tools.processes = true,
            Notes => c.tools.notes = true,
            FileLocks => c.tools.file_locks = true,
            Reminders => c.tools.reminders = true,
            ConvertImages => c.tools.convert_images = true,
            TidyDownloads => c.tools.tidy_downloads = true,
            EmptyFolder => c.tools.empty_folder = true,
            IntoNewFolder => c.tools.into_new_folder = true,
            UnpackFolder => c.tools.unpack_folder = true,
            EmptySubfolders => c.tools.empty_subfolders = true,
            EjectUsb => c.tools.eject_usb = true,
            AppTime => c.tools.app_time = true,
            Capture => c.tools.capture = true,
            TextActions => c.tools.text_actions = true,
            AltDrag => c.input.alt_drag = true,
            AppWindows => c.input.app_windows = true,
            ShortcutSheet => c.input.shortcut_sheet = true,
            ShareToPhone => c.tools.share_phone = true,
            BulkRename => c.tools.bulk_rename = true,
            Automations => c.automations.enabled = true,
            Functions => c.functions.enabled = true,
            ColorPicker => c.tools.color_picker = true,
            ScreenRuler => c.tools.screen_ruler = true,
            CopyText => c.tools.copy_text = true,
            QuickActions => c.tools.quick_actions = true,
            SystemMonitor => c.tools.monitor_in_panel = defaults.tools.monitor_in_panel,
            Island => c.island.enabled = true,
            Downloads => c.island.downloads = true,
            Calendar => c.calendar.enabled = true,
            Lyrics => c.island.lyrics = true,
            HotCorners => c.hot_corners.enabled = true,
            TaskbarLook => c.bar.enabled = true,
            MenuBar => c.set_menu_bar(true),
            Dock => c.dock.enabled = true,
            ControlCenter => c.control_center.enabled = true,
            Widgets => c.widgets.enabled = true,
            CleanUp | DiskSpace | Performance | AppUpdates | Duplicates | PcHealth | Uninstaller => {}
        }
    }
}

/// Reads the removed features. Until 2026-12-22 maintenance was a single one
/// (`maintenance`): it becomes the seven. An unknown name is ignored, instead
/// of treating the whole configuration as broken.
pub(crate) fn read_removed<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Module>, D::Error> {
    use serde::de::{value, IntoDeserializer};
    use Module::*;
    let mut removed = Vec::new();
    for name in Vec::<String>::deserialize(d)? {
        let found: Vec<Module> = if name == "maintenance" {
            vec![CleanUp, DiskSpace, Performance, AppUpdates, Duplicates, PcHealth, Uninstaller]
        } else {
            let de: value::StrDeserializer<value::Error> = name.as_str().into_deserializer();
            Module::deserialize(de).into_iter().collect()
        };
        for module in found {
            if !removed.contains(&module) {
                removed.push(module);
            }
        }
    }
    Ok(removed)
}

/// Presets of features, so they don't have to be chosen one by one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Essentials,
    Productivity,
    Everything,
}

impl Preset {
    pub const ALL: [Preset; 3] = [Preset::Essentials, Preset::Productivity, Preset::Everything];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Essentials => t!("Essentials"),
            Preset::Productivity => t!("Productivity"),
            Preset::Everything => t!("Everything"),
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Preset::Essentials => t!("The island, search, clipboard, captures and little else"),
            Preset::Productivity => t!("The essentials plus windows, notes, calendar, text and files"),
            Preset::Everything => t!("Every Kyse feature"),
        }
    }

    pub fn has(self, module: Module) -> bool {
        use Module::*;
        let essential = matches!(
            module,
            Island | Shelf | CommandBar | ClipboardHistory | PastePlain | Capture | CopyText | PinWindow | KeepAwake | SwitchOutput | QuickActions
        );
        match self {
            Preset::Essentials => essential,
            Preset::Productivity => {
                essential
                    || matches!(
                        module,
                        Zones | RestoreWindows
                            | AppWindows
                            | Snippets
                            | ShortcutSheet
                            | TextTools
                            | CleanUrls
                            | TextActions
                            | BulkRename
                            | Peek
                            | FileLocks
                            | Reminders
                            | ConvertImages
                            | TidyDownloads
                            | EmptyFolder
                            | IntoNewFolder
                            | UnpackFolder
                            | EmptySubfolders
                            | EjectUsb
                            | ShareToPhone
                            | MuteMic
                            | FollowOutput
                            | Notes
                            | Timer
                            | Calendar
                            | Downloads
                            | Automations
                            | Profiles
                            | AutoTheme
                            | PinCapture
                            | MonitorControl
                            | BluetoothAudio
                            | VirtualDesktops
                            | CleanUp
                            | DiskSpace
                            | Performance
                            | AppUpdates
                            | Duplicates
                            | PcHealth
                            | Uninstaller
                    )
            }
            Preset::Everything => true,
        }
    }

    pub fn count(self) -> usize {
        Module::offered().filter(|m| self.has(*m)).count()
    }
}

impl Config {
    /// The preset that matches what is installed, if any.
    pub fn preset(&self) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| Module::offered().all(|m| p.has(m) == self.installed(m)))
    }

    /// Leaves exactly what is in the preset installed. What was already there stays
    /// as is; what comes back is turned on only if it is on by default.
    pub fn use_preset(&mut self, preset: Preset) {
        let factory = Config::default();
        for module in Module::offered() {
            match (preset.has(module), self.installed(module)) {
                (true, false) => {
                    let mut off = factory.clone();
                    module.turn_off(&mut off);
                    self.removed.retain(|&m| m != module);
                    if off != factory {
                        module.turn_on(self);
                    }
                }
                (false, true) => self.set_installed(module, false),
                _ => {}
            }
        }
    }

    pub fn installed(&self, module: Module) -> bool {
        module.available() && !self.removed.contains(&module)
    }

    /// Installs or removes a feature.
    pub fn set_installed(&mut self, module: Module, installed: bool) {
        self.removed.retain(|&m| m != module);
        if installed {
            module.turn_on(self);
        } else {
            self.removed.push(module);
            module.turn_off(self);
        }
    }

    /// In case the file was edited by hand: what was removed stays off.
    pub fn enforce_removed(&mut self) {
        for module in self.removed.clone() {
            module.turn_off(self);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_leave_exactly_their_list() {
        let mut c = Config::default();
        assert_eq!(c.preset(), Some(Preset::Everything));
        for preset in [Preset::Essentials, Preset::Productivity, Preset::Everything, Preset::Essentials] {
            c.use_preset(preset);
            assert_eq!(c.preset(), Some(preset));
            assert_eq!(c.removed.len(), Module::ALL.len() - preset.count());
        }
        assert!(c.island.enabled && !c.tools.notes);
        // What was on by default comes back; the Dock, off by default, doesn't.
        c.use_preset(Preset::Everything);
        assert!(c.tools.notes && !c.dock.enabled && c.installed(Module::Dock));
        assert!(Module::ALL.into_iter().all(|m| !Preset::Essentials.has(m) || Preset::Productivity.has(m)));
    }

    /// Process-wide things aren't touched here: it would spoil the other tests.
    #[test]
    fn everything_is_offered_on_windows_11() {
        assert!(!windows_10());
        assert_eq!(Module::offered().count(), Module::ALL.len());
    }

    #[test]
    fn maintenance_split_keeps_what_was_removed() {
        let old = Config::parse("removed = [\"notes\", \"maintenance\", \"something_future\"]\n").unwrap();
        assert_eq!(old.removed.len(), 8);
        assert!(!old.installed(Module::Notes) && !old.installed(Module::CleanUp) && !old.installed(Module::Uninstaller));
        let mut one = Config::parse("removed = [\"notes\"]\n").unwrap();
        assert!(one.installed(Module::PcHealth));
        one.set_installed(Module::Duplicates, false);
        assert!(one.installed(Module::CleanUp) && !one.installed(Module::Duplicates));
        // None come by default.
        assert!(Module::ALL.into_iter().all(|m| m.category() != Module::CleanUp.category() || !Preset::Essentials.has(m)));
    }

    #[test]
    fn removing_turns_off_and_survives_a_save() {
        let mut c = Config::default();
        c.set_installed(Module::Island, false);
        assert!(!c.island.enabled && !c.installed(Module::Island));
        let back = Config::parse(&c.to_toml().unwrap()).unwrap();
        assert_eq!(back.removed, vec![Module::Island]);
        c.set_installed(Module::Island, true);
        assert!(c.island.enabled && c.installed(Module::Island));
        for m in Module::ALL {
            assert!(!m.label().is_empty() && !m.category().is_empty());
        }
    }
}
