//! Settings window: all the options, in a normal Windows window.
//!
//! Sidebar with a search box and the pages in groups; on the right, the history
//! (‹ ›) and the open page as a column of cards with smooth scrolling. The
//! quick panel is still the one-click access; this is "everything else". Both
//! share the live configuration.
//!
//! The search finds single options, not just pages: choosing a result opens its
//! page, scrolls it to the row and highlights it.
//!
//! Keyboard: Tab / Shift+Tab and ↑ ↓ go through the controls, Space or Enter
//! activate them (on an options row they open its menu), ← → change the value
//! of an options row, Ctrl+F goes to the search box (just starting to type
//! works too), Ctrl with the arrows moves what is focused in the panel and
//! island editors, Alt+← / Alt+→ go through the history and Escape closes the
//! menu or clears the search.

use std::time::Instant;

use anyhow::Result;
use kyse_core::shortcuts::{self, Shortcut};
use kyse_core::{text::pretty_hotkey, Config, Corner, IslandPosition, APP_NAME, APP_VERSION};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT};

use crate::anim::approach;
use crate::editor::{self, Edit, Kind, Slot};
use crate::gfx::{contains, inflate, lines, rect, Align, Font, Gfx, Painter, Rect, Surface};
use crate::glyph;
use crate::panel::{Action, Choice, Field, Num, QuickAction, Slider};
use kyse_core::modules::{Module, Preset};
use crate::theme::{size, Palette};
use crate::widgets::{self, focus_ring, position_preview, toggle_switch};
use crate::{FunctionAction, FunctionRow, ProfileAction, UpdateState};
use crate::maint::{self, ButtonKind, MaintAction, MaintPage, MaintRow, MaintView};
use crate::PinnedWindow;

/// Initial and minimum size of the window, in DIPs.
pub const DEFAULT_SIZE: (f32, f32) = (940.0, 680.0);
pub const MIN_SIZE: (f32, f32) = (700.0, 640.0);

const SIDEBAR_W: f32 = 264.0;
const TOP_BAR: f32 = 52.0;
/// Title strip in the sidebar (icon and name of the window).
const TITLE_H: f32 = 44.0;
/// Window buttons, like those of Windows 11.
const CAPTION_W: f32 = 46.0;
const CAPTION_H: f32 = 32.0;

/// Window buttons (drawn inside: there is no Windows title bar).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Caption {
    Minimize,
    Maximize,
    Close,
}
const PAD: f32 = 36.0;
const MAX_CONTENT_W: f32 = 800.0;
const SEARCH_H: f32 = 34.0;
const NAV_ITEM: f32 = 36.0;
const GROUP_HEADER: f32 = 30.0;
const RESULT_ITEM: f32 = 34.0;
const CARD_GAP: f32 = 28.0;
const CARD_TITLE: f32 = 34.0;
const DROPDOWN_W: f32 = 220.0;
const OPTION_H: f32 = 34.0;
const MENU_W: f32 = 260.0;
/// How long the highlight of a row found with the search lasts.
const FLASH_SECS: f32 = 1.6;

// ---------------------------------------------------------------------------
// Model: pages, cards and rows

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    General,
    Appearance,
    Features,
    Shortcuts,
    Windows,
    Input,
    Clipboard,
    /// Kyse's submenu in File Explorer.
    Menu,
    Sound,
    Tools,
    Island,
    /// Alert pill (with the island off).
    Pill,
    Dock,
    /// Widgets on the desktop.
    Widgets,
    Desktop,
    Advanced,
    Clean,
    Disk,
    Performance,
    Updates,
    Duplicates,
    Health,
    Uninstall,
    Automations,
    Functions,
    Profiles,
    /// Power and display: keep awake, dark mode and monitors.
    Power,
    Bar,
    About,
    /// The visual editors of the quick panel and the open island.
    QuickPanel,
    OpenIsland,
}

impl Page {
    /// "Essentials" is what belongs to Kyse itself and can't be removed. The rest
    /// are pages of installable features: each one goes away when everything in it
    /// is removed.
    const GROUPS: [(&'static str, &'static [Page]); 7] = [
        (n!("Essentials"), &[Page::General, Page::Appearance, Page::QuickPanel, Page::Features, Page::Shortcuts]),
        (n!("Island"), &[Page::Island, Page::OpenIsland, Page::Pill]),
        (n!("Desktop"), &[Page::Dock, Page::Bar, Page::Widgets, Page::Desktop, Page::Windows, Page::Power]),
        (n!("Utilities"), &[Page::Tools, Page::Clipboard, Page::Menu, Page::Input, Page::Sound]),
        (n!("Automation"), &[Page::Profiles, Page::Automations, Page::Functions]),
        (n!("Maintenance"), &[Page::Clean, Page::Disk, Page::Performance, Page::Updates, Page::Duplicates, Page::Health, Page::Uninstall]),
        // What is opened once in a while, at the very bottom.
        (APP_NAME, &[Page::Advanced, Page::About]),
    ];
    const ALL: [Page; 31] = [
        Page::General,
        Page::Appearance,
        Page::QuickPanel,
        Page::Features,
        Page::Shortcuts,
        Page::Island,
        Page::OpenIsland,
        Page::Pill,
        Page::Dock,
        Page::Bar,
        Page::Widgets,
        Page::Desktop,
        Page::Windows,
        Page::Power,
        Page::Tools,
        Page::Clipboard,
        Page::Menu,
        Page::Input,
        Page::Sound,
        Page::Profiles,
        Page::Automations,
        Page::Functions,
        Page::Clean,
        Page::Disk,
        Page::Performance,
        Page::Updates,
        Page::Duplicates,
        Page::Health,
        Page::Uninstall,
        Page::Advanced,
        Page::About,
    ];

    fn title(self) -> &'static str {
        match self {
            Page::General => t!("General"),
            Page::Appearance => t!("Appearance"),
            Page::Features => t!("Features"),
            Page::Shortcuts => t!("Keyboard shortcuts"),
            Page::Windows => t!("Windows|app windows"),
            Page::Input => t!("Mouse and keyboard"),
            Page::Clipboard => t!("Clipboard and files"),
            Page::Menu => t!("Context menu"),
            Page::Sound => t!("Sound"),
            Page::Tools => t!("Tools"),
            Page::Island => "Dynamic Island",
            Page::Pill => t!("Alert pill"),
            Page::Dock => "Dock",
            Page::Power => t!("Power and screen"),
            Page::Widgets => t!("Desktop widgets"),
            Page::Desktop => t!("Hot corners"),
            Page::Bar => t!("Taskbar"),
            Page::Advanced => t!("Advanced"),
            Page::About => t!("About"),
            Page::Clean => t!("Cleanup"),
            Page::Disk => t!("Disk space"),
            Page::Performance => t!("Performance"),
            Page::Updates => t!("Updates"),
            Page::Duplicates => t!("Duplicates"),
            Page::Health => t!("PC health"),
            Page::Uninstall => t!("Uninstall"),
            Page::Automations => t!("Automations"),
            Page::Functions => t!("Custom functions"),
            Page::Profiles => t!("Profiles"),
            Page::QuickPanel => t!("Quick panel"),
            Page::OpenIsland => t!("Open island"),
        }
    }

    fn description(self) -> &'static str {
        match self {
            Page::General => t!("The language, when Kyse starts and how to pause it."),
            Page::Appearance => t!("Colors of the panel and this window, animations and the taskbar button."),
            Page::Features => t!("Install only what you use. What you remove disappears from the panel, Settings and the tray, and is no longer loaded."),
            Page::Shortcuts => t!("Shortcuts that work in any app. Choose your own combinations."),
            Page::Windows => t!("Windows always on top, floating crops and closing apps with a shortcut."),
            Page::Input => t!("Text expansion and how the mouse and keyboard respond."),
            Page::Clipboard => t!("Clipboard history, pasting as plain text, clean links and the file shelf."),
            Page::Menu => t!("What Kyse adds when you right-click files and folders. Each option comes with its feature."),
            Page::Sound => t!("Microphone and audio outputs."),
            Page::Tools => t!("Search, processes, notes, timer, screen tools, monitor and quick actions."),
            Page::Island => t!("The pill with what's playing, alerts and the file shelf."),
            Page::Pill => t!("With the island off, the alerts you have turned on appear in a small pill and go away on their own."),
            Page::Dock => t!("Your apps in a bar that magnifies under the mouse, like on a Mac. It only uses power while it moves."),
            Page::Power => t!("Keep the PC awake, light mode by day and dark by night, and monitor brightness."),
            Page::Widgets => t!("Clock, calendar, weather and more on the wallpaper, under your windows."),
            Page::Desktop => t!("Rest the mouse in a corner of the screen to do something."),
            Page::Bar => t!("A Mac-style bar at the top, the control center, and the background of the Windows taskbar: clear, a color or glass."),
            Page::Advanced => t!("Kyse's files and the backup of your settings."),
            Page::About => t!("Which version of Kyse you have."),
            Page::Clean => t!("Temporary files, caches and recycle bin. It measures first; nothing is deleted until you press Clean."),
            Page::Disk => t!("Which folders and files take up the most, on a map. Click a block to go in."),
            Page::Performance => t!("Apps that open at startup and settings that make Windows lighter. Everything can be undone."),
            Page::Updates => t!("Installed apps with a new version, using winget. They update without windows or wizards."),
            Page::Duplicates => t!("Files with the same content even if their names differ. You choose which copy goes."),
            Page::Health => t!("Disk status, battery wear and temperatures."),
            Page::Uninstall => t!("Installed apps and what they leave behind when you remove them."),
            Page::Functions => t!("The ones you create or import: with a shortcut, from search or in a rule."),
            Page::Profiles => t!("Several changes at once for each moment. When you turn it off, everything goes back to how it was."),
            Page::QuickPanel => t!("What the quick panel shows and in what order. You change it on the panel itself."),
            Page::OpenIsland => t!("Which tabs and items appear when you click the island open, and in what order."),
            Page::Automations => t!("“When this happens, do that” rules: headphones, battery, games, apps and times."),
        }
    }

    /// The page's icon. The island's is drawn apart (a pill).
    fn icon(self) -> Option<char> {
        match self {
            Page::General => Some(glyph::SETTINGS),
            Page::Appearance => Some(glyph::COLOR),
            Page::Features => Some(glyph::APPS),
            Page::Shortcuts => Some(glyph::KEYBOARD),
            Page::Windows => Some(glyph::WINDOW),
            Page::Input => Some(glyph::MOUSE),
            Page::Clipboard => Some(glyph::PASTE),
            Page::Menu => Some(glyph::MORE),
            Page::Sound => Some(glyph::SPEAKERS),
            Page::Tools => Some(glyph::REPAIR),
            Page::Island => None,
            Page::Pill => Some(glyph::BELL),
            Page::Dock => Some(glyph::DOCK),
            Page::Power => Some(glyph::COFFEE),
            Page::Widgets => Some(glyph::TILES),
            Page::Desktop => Some(glyph::DISPLAY),
            Page::Bar => Some(glyph::TASKBAR),
            Page::Advanced => Some(glyph::DEVELOPER),
            Page::About => Some(glyph::INFO),
            Page::Clean => Some(glyph::BROOM),
            Page::Disk => Some(glyph::DRIVE),
            Page::Performance => Some(glyph::SPEED),
            Page::Updates => Some(glyph::SYNC),
            Page::Duplicates => Some(glyph::COPIES),
            Page::Health => Some(glyph::HEART),
            Page::Uninstall => Some(glyph::UNINSTALL),
            Page::Automations => Some(glyph::AUTOMATION),
            Page::Functions => Some(glyph::PUZZLE),
            Page::Profiles => Some(glyph::PROFILE),
            Page::QuickPanel => Some(glyph::LIST),
            Page::OpenIsland => Some(glyph::MOVE),
        }
    }

    /// The installable feature that is the whole page; in the others, each row says
    /// which one it belongs to ([`Item::visible`]).
    fn module(self) -> Option<Module> {
        Some(match self {
            Page::Clean => Module::CleanUp,
            Page::Disk => Module::DiskSpace,
            Page::Performance => Module::Performance,
            Page::Updates => Module::AppUpdates,
            Page::Duplicates => Module::Duplicates,
            Page::Health => Module::PcHealth,
            Page::Uninstall => Module::Uninstaller,
            Page::Profiles => Module::Profiles,
            Page::Automations => Module::Automations,
            Page::Functions => Module::Functions,
            _ => return None,
        })
    }

    /// The cards that are shown: without what belongs to removed features.
    fn cards(self, cfg: &Config, live: &Live) -> Vec<Card> {
        if self.module().is_some_and(|m| !cfg.installed(m)) {
            return Vec::new();
        }
        self.all_cards(cfg, live)
            .into_iter()
            .filter_map(|mut card| {
                if card.expander && card.items.first().is_some_and(|head| !head.visible(cfg)) {
                    return None;
                }
                card.items.retain(|item| item.visible(cfg));
                card.items.iter().any(|i| !matches!(i, Item::Note(_))).then_some(card)
            })
            .collect()
    }

    /// Whether there is anything left to see (if not, it doesn't appear in the
    /// sidebar).
    fn visible(self, cfg: &Config, live: &Live) -> bool {
        !self.cards(cfg, live).is_empty()
    }

    fn all_cards(self, cfg: &Config, live: &Live) -> Vec<Card> {
        let t = |field, icon, label, sub: &str| Item::Toggle { field, icon, label, sub: Some(sub.to_string()) };
        let n = |num, sub: Option<&'static str>| Item::Choice { choice: Choice::Num(num), icon: None, sub };
        let hk = |shortcut: Shortcut| format!("{}: ", pretty_hotkey(shortcut.get(cfg)));
        match self {
            Page::General => vec![
                Card::new(None, vec![Item::Choice { choice: Choice::Language, icon: Some(glyph::LANGUAGE), sub: None }]),
                Card::new(None, vec![t(Field::Autostart, glyph::POWER, t!("Start with Windows"), t!("Kyse opens by itself when you turn on the PC"))]),
                Card::new(None, vec![if crate::panel::paused() {
                    Item::Button { icon: glyph::PLAY, label: t!("Resume Kyse"), sub: t!("Kyse is paused: everything works again as before"), action: Action::TogglePause }
                } else {
                    Item::Button { icon: glyph::PAUSE, label: t!("Pause Kyse"), sub: t!("Turns off shortcuts, island and features without closing the app; your settings don't change"), action: Action::TogglePause }
                }]),
            ],
            Page::Appearance => vec![
                Card::new(
                    Some(t!("Kyse windows")),
                    vec![
                        Item::Choice { choice: Choice::UiTheme, icon: Some(glyph::THEME), sub: Some(t!("The quick panel and this window; the island is always dark")) },
                        Item::Choice { choice: Choice::Accent, icon: Some(glyph::COLOR), sub: Some(t!("Switches, selection and focus")) },
                        t(Field::Animations, glyph::PLAY, t!("Animations"), t!("If you turn them off, everything changes instantly (also if Windows has them off)")),
                    ],
                ),
                Card::expander(vec![
                    t(Field::Launcher, glyph::SETTINGS, t!("Taskbar button"), t!("Opens the quick panel; without it, click the tray icon to open it")),
                    Item::Choice { choice: Choice::LauncherPlace, icon: None, sub: Some(t!("You can also drag it along the taskbar")) },
                    Item::Choice { choice: Choice::LauncherIcon, icon: None, sub: None },
                    Item::Choice { choice: Choice::LauncherColor, icon: None, sub: None },
                    t(Field::LauncherBackground, glyph::EYE, t!("Button background"), t!("The dark circle; without it only the icon remains")),
                    Item::Choice { choice: Choice::LauncherSide, icon: None, sub: Some(t!("Only when the island is in the taskbar")) },
                ]),
            ],
            Page::QuickPanel | Page::OpenIsland => {
                let (kind, label, sub) = match self {
                    Page::QuickPanel => (Kind::Panel, t!("Reset the quick panel"), t!("Everything visible and in the default order")),
                    _ => (Kind::Island, t!("Reset the open island"), t!("Everything visible and in the default order")),
                };
                vec![
                    Card::new(None, vec![Item::Editor { kind, state: live.editor }]),
                    Card::new(None, vec![Item::Button { icon: glyph::REFRESH, label, sub, action: Action::Arrange(Edit::Reset(kind)) }]),
                ]
            }
            Page::Features if !live.filter.trim().is_empty() => found_features(cfg, &live.filter),
            Page::Features => {
                let current = cfg.preset();
                let lists = Preset::ALL.map(|preset| Item::Preset { preset, on: current == Some(preset) });
                let mut cards = vec![Card::new(Some(t!("Ready-made lists")), lists.to_vec())];
                cards.extend(module_cards(|module| Item::Module { module, installed: cfg.installed(module) }));
                cards
            }
            Page::Shortcuts => {
                let k = |shortcut| Item::Hotkey { shortcut, icon: shortcut_glyph(shortcut) };
                vec![
                    Card::new(
                        None,
                        vec![Item::Note(t!("Click a combination and press the new one. If another app already uses it, Kyse tells you here.").into())],
                    ),
                    Card::new(
                        Some(t!("Tools")),
                        vec![
                            k(Shortcut::CommandBar),
                            k(Shortcut::Processes),
                            k(Shortcut::Notes),
                            k(Shortcut::FileLocks),
                            k(Shortcut::Capture),
                            k(Shortcut::PinCapture),
                            k(Shortcut::TextActions),
                            k(Shortcut::Layouts),
                            k(Shortcut::ShareToPhone),
                            k(Shortcut::ReceiveFromPhone),
                            k(Shortcut::BulkRename),
                            k(Shortcut::Reminders),
                            k(Shortcut::ConvertImages),
                            k(Shortcut::TidyDownloads),
                            k(Shortcut::EjectUsb),
                            k(Shortcut::AppTime),
                            k(Shortcut::CopyText),
                            k(Shortcut::ColorPicker),
                            k(Shortcut::ScreenRuler),
                        ],
                    ),
                    Card::new(
                        Some(t!("Clipboard")),
                        vec![
                            k(Shortcut::ClipboardHistory),
                            k(Shortcut::PastePlain),
                            k(Shortcut::PasteUpper),
                            k(Shortcut::PasteLower),
                            k(Shortcut::PasteSingleLine),
                        ],
                    ),
                    Card::new(Some(t!("Windows|app windows")), vec![k(Shortcut::SendToZone), k(Shortcut::PinWindow), k(Shortcut::CropLock), k(Shortcut::QuitApp), k(Shortcut::DesktopLeft), k(Shortcut::DesktopRight)]),
                    Card::new(Some(t!("Sound and mouse")), vec![k(Shortcut::MuteMic), k(Shortcut::SwitchOutput), k(Shortcut::Bluetooth), k(Shortcut::Highlighter)]),
                    Card::new(Some(t!("Monitor")), vec![k(Shortcut::Brighter), k(Shortcut::Darker), k(Shortcut::Monitors)]),
                    Card::new(Some(t!("Desktop")), vec![k(Shortcut::ControlCenter), k(Shortcut::AllApps)]),
                ]
            }
            Page::Windows => vec![
                Card::new(
                    None,
                    vec![
                        t(Field::PinWindow, glyph::PIN, t!("Pin window on top"), &tf!("{}always visible; the same shortcut releases it", hk(Shortcut::PinWindow))),
                        t(Field::CropLock, glyph::CROP, t!("Crop and pin"), &tf!("{}mark part of the active window and it stays floating", hk(Shortcut::CropLock))),
                    ],
                ),
                Card::expander(vec![
                    t(Field::QuitApp, glyph::CLOSE, t!("Close the active app"), &tf!("{}like \u{2318}Q on a Mac", hk(Shortcut::QuitApp))),
                    t(Field::QuitHold, glyph::TIMER, t!("Hold to close"), t!("You have to hold it for a moment, so nothing closes by accident")),
                    n(Num::QuitHold, None),
                ]),
                Card::expander(vec![
                    t(Field::Zones, glyph::GRID, t!("Window zones"), &match cfg.zones.send_hotkey.trim() {
                        "" => t!("Drag a window while holding Shift and drop it in a zone").to_string(),
                        keys => tf!("Drag a window while holding Shift and drop it in a zone, or press {} and a number", pretty_hotkey(keys)),
                    }),
                    Item::Choice { choice: Choice::ZoneScreen, icon: Some(glyph::MONITOR), sub: Some(t!("Which one the settings below apply to")) },
                    Item::Choice { choice: Choice::ZoneLayout, icon: None, sub: Some(t!("How each screen is divided")) },
                    Item::Button { icon: glyph::EDIT, label: t!("Draw my zones"), sub: t!("Over the screen itself, with the mouse"), action: Action::DrawZones },
                    Item::Button { icon: glyph::EQUALS, label: t!("Same as the others"), sub: t!("This screen no longer has its own zones"), action: Action::ZonesSame },
                    n(Num::ZoneGap, None),
                ]),
                Card::new(
                    Some(t!("Move between windows")),
                    vec![
                        t(Field::AltDrag, glyph::MOVE, t!("Alt + drag"), t!("Move a window from any point while holding Alt; with the right button, resize it")),
                        t(Field::AppWindows, glyph::SWITCH_APPS, t!("Windows of the same app"), t!("Alt + ` (the key below Esc) goes to the next window of the app you're using")),
                    ],
                ),
                Card::expander(vec![
                    t(Field::VirtualDesktops, glyph::TASK_VIEW, t!("Virtual desktops"), &tf!("{}takes the window to the next one; with a number, go to any", hk(Shortcut::DesktopRight))),
                    Item::Choice { choice: Choice::DesktopKeys, icon: None, sub: Some(t!("With a number, go to that desktop; add Shift to take the window along")) },
                ]),
                Card::new(
                    Some(t!("Screens")),
                    vec![
                        t(Field::RestoreWindows, glyph::BACK_IN_PLACE, t!("Windows back in place"), t!("When you reconnect a screen or wake the PC, each window goes back to where it was")),
                        Item::Button { icon: glyph::REFRESH, label: t!("Rearrange now"), sub: t!("The way they were with these screens before the last change"), action: Action::RestoreWindows },
                        Item::Button {
                            icon: glyph::LAYOUT,
                            label: t!("Named layouts"),
                            sub: t!("Save how they are now (“Work”, “Home”) and go back to them whenever you want"),
                            action: Action::RunShortcut(Shortcut::Layouts),
                        },
                    ],
                ),
                Card::new(Some(t!("Pinned windows")), pinned_items(cfg, &live.pinned)),
            ],
            Page::Input => vec![
                Card::expander(snippet_rows(cfg, t(Field::Snippets, glyph::CARET, t!("Text expansion"), t!("Type an abbreviation and it's replaced with the full text")))),
                Card::new(
                    Some(t!("Mouse")),
                    vec![
                        t(Field::NoAcceleration, glyph::MOUSE, t!("No acceleration"), t!("The pointer travels the same distance at any speed")),
                        t(Field::FindMouse, glyph::LOCATE, t!("Find the mouse"), t!("Press Ctrl twice and the screen points out the pointer")),
                        t(Field::MouseHighlighter, glyph::HIGHLIGHT, t!("Highlight clicks"), &tf!("{}turns it on or off: a circle marks each click", hk(Shortcut::Highlighter))),
                    ],
                ),
                Card::new(
                    Some(t!("Side buttons")),
                    vec![
                        Item::Choice { choice: Choice::MouseButton(false), icon: Some(glyph::ARROW_LEFT), sub: Some(t!("The one closest to your wrist")) },
                        Item::Choice { choice: Choice::MouseButton(true), icon: Some(glyph::ARROW_RIGHT), sub: Some(t!("The farther one")) },
                    ],
                ),
                Card::expander(vec![
                    t(Field::FocusFollowsMouse, glyph::POINTER, t!("Focus follows the mouse"), t!("The window under the pointer activates by itself")),
                    n(Num::FocusDelay, Some(t!("Longer wait: fewer windows activated in passing"))),
                ]),
                Card::expander(vec![
                    t(Field::ClickFilter, glyph::FILTER, t!("Click filter"), t!("Ignores phantom double clicks from a worn button")),
                    n(Num::ClickFilter, None),
                ]),
                Card::new(Some(t!("Keyboard")), vec![
                        t(Field::ShortcutSheet, glyph::KEY_COMBO, t!("Shortcut cheat sheet"), t!("Hold Ctrl for a second without touching anything else to see the shortcuts of the app in front of you")),
                    t(Field::QuickAccent, glyph::ACCENT, t!("Quick accents"), t!("Hold a letter and press Space or ← → to choose á, ñ, ü…")),
                ]),
                Card::new(None, copilot_rows(cfg)),
                Card::expander(vec![
                    t(Field::KeyFilter, glyph::KEYBOARD, t!("Keystroke filter"), t!("Ignores a key that repeats by accident")),
                    n(Num::KeyFilter, None),
                ]),
            ],
            Page::Clipboard => vec![
                Card::expander(vec![
                    t(Field::ClipboardHistory, glyph::HISTORY, t!("Clipboard history"), &tf!("{}search what you last copied and paste it", hk(Shortcut::ClipboardHistory))),
                    n(Num::HistorySize, Some(t!("Forgotten when Kyse closes; what you pin stays on this PC"))),
                    t(Field::HistoryImages, glyph::IMAGE, t!("Images too"), t!("The last 10, with a thumbnail")),
                ]),
                Card::new(
                    Some(t!("Paste")),
                    vec![
                        t(Field::PastePlain, glyph::PASTE, t!("Paste as plain text"), &tf!("{}without bold, colors or links", hk(Shortcut::PastePlain))),
                        t(Field::TextTools, glyph::TEXT_SIZE, t!("Paste transformed"), t!("Uppercase, lowercase or on a single line (Settings › Shortcuts)")),
                        t(Field::CleanUrls, glyph::LINK, t!("Clean copied links"), t!("Removes tracking (utm, fbclid, si…) when you copy a link")),
                    ],
                ),
                Card::new(
                    Some(t!("Selected text")),
                    vec![t(
                        Field::TextActions,
                        glyph::EFFECTS,
                        t!("Text actions"),
                        &tf!("{}select text in any app: search, translate, calculate, open the link or change case", hk(Shortcut::TextActions)),
                    )],
                ),
                Card::new(
                    Some(t!("Files")),
                    vec![
                        t(Field::IslandShelf, glyph::BOOKSHELF, t!("File shelf"), t!("Drag files to the island and take them out later")),
                        t(Field::ShareToPhone, glyph::PHONE, t!("Send to phone"), &tf!("{}with files selected in File Explorer: shows a QR code to download them on your phone over your home Wi-Fi", hk(Shortcut::ShareToPhone))),
                        Item::Button { icon: glyph::DOWNLOAD, label: t!("Receive from phone"), sub: t!("A QR code appears: pick photos or files on the phone and they arrive in Downloads"), action: Action::RunShortcut(Shortcut::ReceiveFromPhone) },
                        t(Field::BulkRename, glyph::RENAME, t!("Rename many files"), &tf!("{}with several files selected in File Explorer: number, replace or add text, with a preview", hk(Shortcut::BulkRename))),
                        t(Field::FileLocks, glyph::FILE_LOCK, t!("Who's using this file"), &tf!("{}with a file selected in File Explorer, which program won't let you delete or move it", hk(Shortcut::FileLocks))),
                        t(Field::ConvertImages, glyph::PICTURE, t!("Convert images"), &tf!("{}with images selected in File Explorer: to JPG, PNG or smaller, originals untouched", hk(Shortcut::ConvertImages))),
                        t(Field::TidyDownloads, glyph::MOVE_TO_FOLDER, t!("Tidy Downloads"), &tf!("{}each loose file goes to the folder for its type; you see it first and can undo it", hk(Shortcut::TidyDownloads))),
                        t(Field::EjectUsb, glyph::USB, t!("Eject USB"), &tf!("{}ejects the drive and, if it won’t go, says which program is using it", hk(Shortcut::EjectUsb))),
                    ],
                ),
                Card::expander(vec![
                    t(Field::Peek, glyph::EYE, t!("Preview in File Explorer"), t!("Select a file and press the key to see it without opening it")),
                    Item::Choice { choice: Choice::PeekKey, icon: None, sub: Some(t!("With Space alone, typing to find a file still works")) },
                ]),
            ],
            Page::Menu => menu_cards(cfg),
            Page::Sound => vec![Card::new(
                None,
                vec![
                    t(Field::MuteMic, glyph::MIC_OFF, t!("Mute the microphone"), &tf!("{}mutes or unmutes, with an alert in the island", hk(Shortcut::MuteMic))),
                    t(Field::SwitchOutput, glyph::SPEAKERS, t!("Switch audio output"), &tf!("{}goes to the next speakers or headphones", hk(Shortcut::SwitchOutput))),
                    t(Field::FollowOutput, glyph::HEADPHONES, t!("Follow the new device"), t!("When you connect headphones or speakers, the sound moves to them")),
                    t(Field::BluetoothAudio, glyph::BLUETOOTH, t!("Connect Bluetooth headphones"), &tf!("{}connect or disconnect the ones already paired", hk(Shortcut::Bluetooth))),
                ],
            )],
            Page::Tools => vec![
                Card::new(
                    Some(t!("Search and take notes")),
                    vec![
                        t(Field::CommandBar, glyph::SEARCH, t!("Quick search"), &tf!("{}type to do anything in Kyse", hk(Shortcut::CommandBar))),
                        t(Field::SearchApps, glyph::APPS, t!("Find apps"), t!("The Start menu ones, in the launcher too")),
                        t(Field::SearchFiles, glyph::DOCUMENT, t!("Find files"), t!("With Everything if it is open; otherwise, with the Windows index")),
                        t(Field::SearchMath, glyph::CALCULATOR, t!("Math, units and times"), t!("Type 15 % of 80, 10 mi in km or time in Tokyo")),
                        t(Field::SearchMoney, glyph::CARD, t!("Convert currencies"), t!("Type 100 usd in euros. Downloads the day’s rates from exchangerate-api.com")),
                        t(Field::Reminders, glyph::BELL, t!("Reminders"), &tf!("Type “in 20 min take the pizza out” in the finder. {}shows the pending ones", hk(Shortcut::Reminders))),
                        t(Field::Processes, glyph::CPU, t!("Processes"), &tf!("{}find a program and close it", hk(Shortcut::Processes))),
                        t(Field::Notes, glyph::EDIT, t!("Quick note"), &tf!("{}a floating note that saves itself", hk(Shortcut::Notes))),
                    ],
                ),
                Card::expander(vec![
                    t(Field::Timer, glyph::STOPWATCH, t!("Timer"), t!("Countdown in the island, with an alert at the end")),
                    Item::Choice {
                        choice: Choice::TimerFor,
                        icon: None,
                        sub: Some(t!("Pomodoro: work and breaks in a loop until you stop it")),
                    },
                    t(Field::TimerFocus, glyph::QUIET, t!("Focus mode"), t!("With the pomodoro, Windows stays in Do not disturb while you work")),
                ]),
                Card::expander(vec![
                    t(Field::ColorPicker, glyph::EYEDROPPER, t!("Color picker"), &tf!("{}click anywhere and its color goes to the clipboard", hk(Shortcut::ColorPicker))),
                    Item::Choice { choice: Choice::ColorFormat, icon: None, sub: None },
                ]),
                Card::expander(vec![
                    t(Field::Capture, glyph::PHOTO, t!("Quick capture"), &tf!("{}mark an area: it's saved in Pictures and stays on the island's shelf", hk(Shortcut::Capture))),
                    t(Field::EditCapture, glyph::CROP, t!("Edit before saving"), t!("Crop it, add arrows or text and cover what's private. Enter saves it")),
                ]),
                Card::new(
                    Some(t!("Screen")),
                    vec![
                        t(Field::ScreenRuler, glyph::RULER, t!("Screen ruler"), &tf!("{}measures gaps and areas in pixels", hk(Shortcut::ScreenRuler))),
                        t(Field::CopyText, glyph::SCAN, t!("Copy text from the screen"), &tf!("{}mark an area and its text is copied", hk(Shortcut::CopyText))),
                        t(Field::PinCapture, glyph::PUSHPIN, t!("Pin a capture"), &tf!("{}mark an area and it stays floating: the wheel enlarges it and a double click closes it", hk(Shortcut::PinCapture))),
                    ],
                ),
                Card::new(
                    Some(t!("System monitor")),
                    vec![
                        t(Field::MonitorPanel, glyph::DIAGNOSTIC, t!("In the quick panel"), t!("CPU, memory, network and battery, live")),
                        t(Field::AppTime, glyph::CHART, t!("Time per app"), &tf!("{}how long you used each program today and this week. Stays on this PC", hk(Shortcut::AppTime))),
                    ],
                ),
                Card::new(
                    Some(t!("Quick actions")),
                    vec![
                        t(Field::QuickActions, glyph::SPARKLE, t!("In the quick panel"), t!("Theme, recycle bin, desktop icons, copy text and cleaning")),
                        Item::Button { icon: glyph::THEME, label: t!("Change the theme"), sub: t!("Switches between light and dark mode"), action: Action::Quick(QuickAction::Theme) },
                        Item::Button { icon: glyph::DESKTOP_ICONS, label: t!("Desktop icons"), sub: t!("Hides them or shows them again"), action: Action::Quick(QuickAction::DesktopIcons) },
                        Item::Button { icon: glyph::DELETE, label: t!("Empty the recycle bin"), sub: t!("Windows asks for confirmation first"), action: Action::Quick(QuickAction::EmptyBin) },
                    ],
                ),
                Card::new(
                    Some(t!("Cleaning mode")),
                    vec![
                        Item::Choice { choice: Choice::CleaningFor, icon: Some(glyph::CLOCK), sub: Some(t!("Keyboard and mouse stop responding for that time")) },
                        Item::Button { icon: glyph::LOCK, label: t!("Start now"), sub: t!("To leave early, hold down both Ctrl keys"), action: Action::Quick(QuickAction::Cleaning) },
                    ],
                ),
            ],
            Page::Island => vec![
                Card::new(None, vec![t(Field::IslandEnabled, glyph::EYE, t!("Show the island"), t!("What's playing, alerts and the shelf"))]),
                Card::new(Some(t!("Position")), vec![Item::Positions]),
                Card::new(Some(t!("Shape")), vec![Item::Slider { slider: Slider::IslandRoundness, icon: glyph::ISLAND }]),
                Card::new(
                    Some(t!("Behavior")),
                    vec![
                        Item::Choice { choice: Choice::IslandOpen, icon: Some(glyph::TAP), sub: Some(t!("One click opens it in full, with its tabs")) },
                        Item::Choice { choice: Choice::IslandDisplay, icon: Some(glyph::DISPLAY), sub: Some(t!("With the island on top; in the taskbar it's always on the main one")) },
                        t(Field::IslandScroll, glyph::UP_DOWN, t!("Scroll over the island"), t!("Volume; with Ctrl, brightness. Middle click: mute")),
                        n(Num::VolumeStep, None),
                        t(Field::IslandMusicBars, glyph::EQUALIZER, t!("Bars that follow the music"), t!("They move with the actual sound, not an animation")),
                        t(Field::IslandHideIdle, glyph::EYE_OFF, t!("Hide when there's nothing"), t!("Comes back with music, alerts or when you drag something")),
                        t(Field::IslandRevealHover, glyph::POINTER, t!("Show on hover"), t!("Even when hidden, it opens when you move the mouse to its place")),
                        t(Field::IslandFullscreen, glyph::FULLSCREEN, t!("Hide in full screen"), t!("Games, videos and presentations")),
                        t(Field::IslandInCaptures, glyph::CAMERA, t!("Show in captures and recordings"), t!("When off, the island doesn't appear in captures, recordings or screen sharing")),
                    ],
                ),
                Card::new(
                    Some(t!("At rest it shows")),
                    vec![
                        t(Field::RestClock, glyph::CLOCK, t!("The time"), t!("When nothing is playing and there are no alerts")),
                        Item::Toggle { field: Field::RestDate, icon: glyph::TODAY, label: t!("The date"), sub: None },
                        t(Field::RestCpu, glyph::CPU, "CPU", t!("How busy the processor is")),
                        t(Field::RestGpu, glyph::GAME, "GPU", t!("How busy the graphics card is")),
                        t(Field::RestMemory, glyph::MEMORY, t!("Memory"), t!("How much is in use")),
                        Item::Toggle { field: Field::RestDownload, icon: glyph::ARROW_DOWN, label: t!("Network download"), sub: None },
                        Item::Toggle { field: Field::RestUpload, icon: glyph::ARROW_UP, label: t!("Network upload"), sub: None },
                        t(Field::RestBattery, glyph::BATTERY_FULL, t!("The battery"), t!("Laptops only")),
                        t(Field::RestAccessories, glyph::DEVICES, t!("Accessory battery"), t!("The lowest of your headphones, mouse or controller")),
                        t(Field::RestAiLimit, glyph::SPEED, t!("AI limit"), t!("Whichever is most used, from Claude Code or Codex")),
                        t(Field::RestAiTokens, glyph::EFFECTS, t!("Today’s tokens"), t!("Claude Code and Codex combined")),
                    ],
                ),
                Card::new(
                    Some(t!("Alerts")),
                    vec![
                        n(Num::NoticeSeconds, Some(t!("How long each alert stays"))),
                        t(Field::IslandMedia, glyph::MUSIC, t!("What's playing"), t!("With the album cover and controls")),
                        t(Field::IslandVolume, glyph::VOLUME, t!("Volume"), t!("When you change it with the keyboard or an app")),
                        t(Field::IslandLockKeys, glyph::CAPS_LOCK, t!("Caps Lock and Num Lock"), t!("When you turn them on or off")),
                        t(Field::IslandPrivacy, glyph::MICROPHONE, t!("Microphone and camera in use"), t!("Which app is using them, while it does")),
                        t(Field::IslandDevices, glyph::HEADPHONES, t!("Bluetooth headphones"), t!("When they connect, with their battery")),
                        t(Field::Downloads, glyph::DOWNLOAD, t!("Downloads"), t!("When a file finishes arriving in Downloads")),
                        t(Field::LaptopBattery, glyph::BATTERY_CHARGING, t!("Laptop battery"), t!("When you plug it in or unplug it, and when it's low")),
                    ],
                ),
                Card::expander(vec![
                    t(Field::Notifications, glyph::MESSAGE, t!("Windows notifications"), t!("On the island too: who they are from and what they say. They never leave this PC")),
                    t(Field::NotificationCodes, glyph::COPY, t!("Copy codes with a click"), t!("If the notification has a verification code, click it on the island")),
                ]),
                Card::new(
                    Some(t!("AI agents")),
                    vec![
                        t(Field::AgentAlerts, glyph::ROBOT, t!("Warn when running low"), t!("At 80% and 95% of the Claude Code or Codex limit")),
                        Item::Button {
                            icon: glyph::CONNECT,
                            label: if claude_limits() { t!("Disconnect Claude Code") } else { t!("Show Claude Code limits") },
                            sub: if claude_limits() { t!("Kyse puts the Claude Code status line back as it was") } else { t!("Adds a status line to your Claude Code that tells Kyse how much is left") },
                            action: Action::ClaudeLimits,
                        },
                    ],
                ),
                Card::expander(vec![
                    t(Field::IslandBattery, glyph::BATTERY_LOW, t!("Low accessory battery"), t!("An alert when a mouse, headphones or a controller drops below the limit")),
                    n(Num::BatteryThreshold, None),
                ]),
                Card::new(
                    Some(t!("What's playing")),
                    vec![
                        t(Field::Lyrics, glyph::PLAYLIST, t!("Synced lyrics"), t!("The line being sung, when you open the island")),
                        t(Field::LyricsOnline, glyph::CLOUD, t!("Look up lyrics online"), t!("Sends the title, artist, album and duration to lrclib.net. What's downloaded stays on this PC")),
                    ],
                ),
                Card::expander(vec![
                    t(Field::Calendar, glyph::CALENDAR, t!("Calendar in the island"), t!("The next meeting and how long until it on hover, and an alert before it")),
                    n(Num::RemindMinutes, None),
                    t(Field::CalendarCountdown, glyph::TIMER, t!("Countdown in the closed island"), t!("The hour before each meeting. The title may show up in captures")),
                    t(Field::CalendarTimeLeft, glyph::HISTORY, t!("Time left in the meeting"), t!("In the closed island, during the last hour of the current meeting")),
                    Item::Button {
                        icon: glyph::LINK,
                        label: t!("Paste calendar link"),
                        sub: t!("Copy your calendar's private iCal address and press here"),
                        action: Action::PasteCalendar,
                    },
                    Item::Note(calendar_note(cfg)),
                ]),
                Card::new(
                    Some(t!("Which music shows in the island")),
                    vec![
                        t(Field::MediaSpotify, glyph::NOTES, "Spotify", t!("The desktop app")),
                        t(Field::MediaYouTubeMusic, glyph::DISC, "YouTube Music", t!("The app or a tab with music (with an album)")),
                        t(Field::MediaYouTube, glyph::VIDEO, "YouTube", t!("Videos in the browser or the YouTube app")),
                        t(Field::MediaWeb, glyph::GLOBE, t!("Other websites"), t!("Any other tab that plays something")),
                        t(Field::MediaApps, glyph::APPS, t!("Other apps"), t!("Windows Media Player, VLC, Apple Music…")),
                        Item::Note(t!("A tab doesn't say which website it's on: with an album it counts as YouTube Music and with a video image, as YouTube.").into()),
                    ],
                ),
            ],
            Page::Pill => vec![
                Card::new(
                    None,
                    vec![
                        t(Field::NoticePill, glyph::BELL, t!("Show the alert pill"), t!("Only appears when the island is off")),
                        Item::Choice { choice: Choice::PillPosition, icon: None, sub: Some(t!("At the bottom it sits right above the taskbar")) },
                        Item::Note(t!("It alerts you to the same things as the island: choose them in Dynamic Island › Alerts.").into()),
                    ],
                ),
            ],
            Page::Dock => vec![
                Card::new(None, vec![t(Field::DockEnabled, glyph::DOCK, t!("Show the Dock"), t!("Your pinned and open apps, magnified on hover"))]),
                Card::new(
                    Some(t!("Look")),
                    vec![
                        Item::Slider { slider: Slider::DockSize, icon: glyph::FULLSCREEN },
                        Item::Slider { slider: Slider::DockMagnification, icon: glyph::ZOOM_IN },
                        Item::Slider { slider: Slider::DockOpacity, icon: glyph::COLOR },
                    ],
                ),
                Card::new(
                    Some(t!("Behavior")),
                    vec![
                        Item::Choice { choice: Choice::DockPosition, icon: Some(glyph::DISPLAY), sub: None },
                        Item::Choice { choice: Choice::DockHide, icon: Some(glyph::EYE), sub: Some(t!("Comes back when you move the mouse to the edge of the screen")) },
                        t(Field::DockRunning, glyph::APPS, t!("Show open apps"), t!("Unpinned ones appear after a divider")),
                        t(Field::DockIndicators, glyph::DOT, t!("Dot under open apps"), t!("To see at a glance what's open")),
                        t(Field::DockLabels, glyph::FONT, t!("Name on hover"), t!("Above the icon, or next to it if the Dock is on a side")),
                        t(Field::DockBounce, glyph::BOUNCE, t!("Bounce when opening an app"), t!("Until its window appears")),
                        t(Field::DockAttention, glyph::BELL, t!("Bounce when an app calls you"), t!("When it would flash in the taskbar")),
                        Item::Choice { choice: Choice::DockMinimize, icon: Some(glyph::MINIMIZE), sub: Some(t!("How a window goes into its icon and comes back")) },
                        t(Field::DockPreviews, glyph::WINDOW, t!("Preview windows"), t!("Rest the mouse on an open app to see its windows")),
                    ],
                ),
                Card::new(
                    Some(t!("At the ends")),
                    vec![
                        t(Field::DockAllApps, glyph::GRID, t!("All the apps"), &tf!("{}a grid with everything installed. Type to search", hk(Shortcut::AllApps))),
                        t(Field::DockDownloads, glyph::DOWNLOAD, t!("Downloads"), t!("The latest ones open in a fan. Drag them out to use them")),
                        t(Field::DockBin, glyph::DELETE, t!("Recycle Bin"), t!("Drop files on it to delete them. Right-click to empty it")),
                    ],
                ),
                Card::new(
                    Some(t!("Apps")),
                    vec![
                        Item::Note(t!("Drag an icon to move it and out of the Dock to remove it. Drop an app, folder or file to pin it; a document dropped on an app opens with it. Right-click for more options.").into()),
                        Item::Button {
                            icon: glyph::REFRESH,
                            label: t!("Copy the taskbar ones again"),
                            sub: t!("Replaces the Dock's pinned apps with the ones pinned to the taskbar"),
                            action: Action::DockReseed,
                        },
                    ],
                ),
            ],
            Page::Widgets => {
                let mut weather = vec![t(Field::WidgetWeather, glyph::CLOUD, t!("Weather"), t!("From open-meteo.com. Only the place of your city is sent"))];
                weather.push(Item::Button {
                    icon: glyph::SEARCH,
                    label: t!("City"),
                    sub: if cfg.widgets.city.is_empty() { t!("Nothing is asked for until you choose one") } else { t!("Click to choose another one") },
                    action: Action::PickCity,
                });
                if !cfg.widgets.city.is_empty() {
                    weather.push(Item::Note(tf!("The weather is for {}.", cfg.widgets.city)));
                }
                weather.push(t(Field::WidgetFahrenheit, glyph::DOT, t!("In Fahrenheit"), t!("Instead of Celsius")));
                vec![
                    Card::new(
                        None,
                        vec![
                            t(Field::Widgets, glyph::TILES, t!("Show the widgets"), t!("On the main screen. Win+D brings them forward")),
                            Item::Choice { choice: Choice::WidgetSide, icon: Some(glyph::DISPLAY), sub: None },
                        ],
                    ),
                    Card::new(
                        Some(t!("Which ones")),
                        vec![
                            t(Field::WidgetClock, glyph::CLOCK, t!("Clock"), t!("With hands")),
                            t(Field::WidgetMonth, glyph::CALENDAR, t!("Month"), t!("The days of this month")),
                            t(Field::WidgetSystem, glyph::DIAGNOSTIC, t!("System"), t!("Processor, memory and network")),
                            t(Field::WidgetBatteries, glyph::BATTERY_CHARGING, t!("Batteries"), t!("The PC's and the ones of what is connected")),
                            t(Field::WidgetAgenda, glyph::LIST, t!("Agenda"), t!("The next events of the calendar you connected in Dynamic Island")),
                        ],
                    ),
                    Card::new(Some(t!("Weather")), weather),
                ]
            }
            Page::Desktop => {
                let mut corners = vec![
                    t(Field::HotCorners, glyph::CORNER, t!("Hot corners"), t!("Rest the mouse in a corner of the screen")),
                    n(Num::CornerDelay, Some(t!("How long to rest the mouse before it acts"))),
                ];
                corners.extend(Corner::ALL.map(|corner| Item::Choice { choice: Choice::Corner(corner), icon: None, sub: None }));
                vec![Card::expander(corners)]
            }
            Page::Power => vec![
                Card::expander(vec![
                    t(Field::KeepAwake, glyph::COFFEE, t!("Keep awake"), t!("Stops the PC from going to sleep")),
                    Item::Choice { choice: Choice::AwakeFor, icon: Some(glyph::CLOCK), sub: Some(t!("The island shows the countdown")) },
                    t(Field::KeepDisplay, glyph::DISPLAY, t!("Screen always on"), t!("Also keep the screen from turning off")),
                ]),
                Card::expander(vec![
                    t(Field::AutoTheme, glyph::THEME, t!("Automatic dark mode"), t!("Light in the day and dark at night")),
                    Item::Choice { choice: Choice::ThemeMode, icon: None, sub: Some(t!("At sunrise and sunset, or at set times")) },
                ]),
                Card::new(
                    None,
                    vec![
                        t(Field::MonitorControl, glyph::BRIGHTNESS, t!("Monitor control"), &tf!("{}raises the brightness of all of them. The monitor must support DDC/CI", hk(Shortcut::Brighter))),
                        Item::Button { icon: glyph::CONTRAST, label: t!("Brightness, contrast and input"), sub: t!("Choose from a list what to change on each monitor"), action: Action::RunShortcut(Shortcut::Monitors) },
                    ],
                ),
            ],
            Page::Bar => vec![
                Card::expander(vec![
                    t(Field::MenuBar, glyph::PANEL_TOP, t!("Mac-style menu bar"), t!("At the top: the app in use, the system icons and the clock. It turns on the Dock too")),
                    t(Field::MenuBarHideTaskbar, glyph::EYE_OFF, t!("Hide the Windows taskbar"), t!("While the Dock is on. The arrow in the menu bar shows it for a moment, and closing Kyse brings it back")),
                    t(Field::MenuBarTitle, glyph::FONT, t!("Window title"), t!("Next to the name of the app")),
                ]),
                Card::new(
                    None,
                    vec![
                        t(Field::ControlCenter, glyph::CONTRAST, t!("Control center"), &tf!("{}Wi-Fi, Bluetooth, brightness, volume and music. It also opens from the icons in the menu bar", hk(Shortcut::ControlCenter))),
                        Item::Button { icon: glyph::OPEN, label: t!("Open it"), sub: t!("Try it without the shortcut"), action: Action::RunShortcut(Shortcut::ControlCenter) },
                    ],
                ),
                Card::expander(vec![
                    t(Field::BarLook, glyph::TASKBAR, t!("Transparent taskbar"), t!("Turning it off or closing Kyse brings back the Windows one")),
                    Item::Choice { choice: Choice::BarScreen, icon: Some(glyph::MONITOR), sub: Some(t!("Which one the settings below apply to")) },
                    Item::Choice { choice: Choice::BarStyle, icon: None, sub: None },
                    Item::Choice { choice: Choice::BarColor, icon: None, sub: None },
                    Item::Slider { slider: Slider::BarOpacity, icon: glyph::COLOR },
                    Item::Button { icon: glyph::EQUALS, label: t!("Same as the others"), sub: t!("This screen no longer has its own look"), action: Action::BarSame },
                    t(Field::BarHideLine, glyph::LINE, t!("No top line"), t!("The one between the taskbar and the desktop")),
                    t(Field::BarNormalMaximized, glyph::MAXIMIZE, t!("Normal with a maximized window"), t!("While there's one on that screen, its taskbar looks the usual way")),
                ]),
                Card::new(None, vec![Item::Note(t!("If you use TranslucentTB, close one of the two: both change the same thing and clash.").into())]),
            ],
            Page::Clean => clean_cards(&live.maint),
            Page::Disk => disk_cards(&live.maint),
            Page::Performance => performance_cards(&live.maint),
            Page::Updates => update_cards(&live.maint),
            Page::Duplicates => dup_cards(&live.maint),
            Page::Health => health_cards(&live.maint),
            Page::Uninstall => uninstall_cards(&live.maint),
            Page::Automations => automation_cards(cfg),
            Page::Profiles => profile_cards(cfg),
            Page::Functions => function_cards(&live.functions),
            Page::Advanced => vec![
                Card::new(
                    Some(t!("Files")),
                    vec![
                        Item::Button { icon: glyph::EDIT, label: t!("Edit the configuration"), sub: t!("config.toml, in Notepad"), action: Action::EditConfig },
                        Item::Button { icon: glyph::DOCUMENT, label: t!("Open the log"), sub: t!("kyse.log: what Kyse did and what failed"), action: Action::OpenLog },
                        Item::Button { icon: glyph::FOLDER, label: t!("Open the data folder"), sub: t!("Where Kyse keeps its files"), action: Action::OpenDataFolder },
                    ],
                ),
                Card::new(
                    Some(t!("Backup")),
                    vec![
                        Item::Button { icon: glyph::SAVE, label: t!("Export settings"), sub: t!("Saves a file for another PC or for later"), action: Action::ExportConfig },
                        Item::Button { icon: glyph::OPEN_FILE, label: t!("Import settings"), sub: t!("Loads an exported file; anything missing goes back to default"), action: Action::ImportConfig },
                        Item::Button { icon: glyph::REFRESH, label: t!("Reset everything"), sub: t!("Goes back to the default settings (asks first)"), action: Action::ResetConfig },
                    ],
                ),
            ],
            Page::About => vec![
                Card::new(None, vec![Item::Logo]),
                Card::new(None, update_rows(&live.update)),
                Card::new(None, vec![Item::Button { icon: glyph::SPARKLE, label: t!("See the welcome again"), sub: t!("Choose the language, features and look again"), action: Action::Welcome }]),
                Card::new(
                    None,
                    vec![Item::Button {
                        icon: glyph::HEART,
                        label: t!("Inspired by Vorssaint"),
                        sub: t!("An app only for Mac, by someone else. Click to see it on GitHub"),
                        action: Action::OpenInspiration,
                    }],
                ),
            ],
        }
    }
}

/// The options of the right-click menu, by what they are offered on.
fn menu_cards(cfg: &Config) -> Vec<Card> {
    use kyse_core::MenuItem as M;
    let row = |item: M| {
        let what = match item {
            M::WhoUses => t!("Which program won't let you delete or move it"),
            M::ToPhone => t!("Shows a QR code to download the files on your phone over your home Wi-Fi"),
            M::ToShelf => t!("To take it out later, in another window or app"),
            M::Rename => t!("Number, replace or add text to all the selected names, with a preview"),
            M::IntoNewFolder => t!("Creates a folder with what you selected inside, ready for you to type its name"),
            M::ConvertImage => t!("To JPG, PNG or smaller. The original isn't touched"),
            M::CopyText => t!("Reads the text of a photo or a capture without opening it"),
            M::EmptyFolder => t!("Kyse asks first. The contents go to the Recycle Bin and the folder stays"),
            M::UnpackFolder => t!("Moves what is inside one level up and removes the empty folder. It asks first"),
            M::SortFiles => t!("Each loose file goes to a folder for its type; you see it first and can undo it"),
            M::EmptySubfolders => t!("Finds the folders with nothing inside and shows them before sending them to the Recycle Bin"),
            M::Duplicates => t!("Files with the same content, even if their names differ"),
        };
        let sub = match item.brings(cfg) {
            Some(module) => format!("{what}. {}", tf!("Adds “{}”", module.label())),
            None => what.to_string(),
        };
        Item::Toggle { field: Field::Menu(item), icon: module_icon(item.module()), label: item.label(), sub: Some(sub) }
    };
    let place = if kyse_core::modules::windows_10() {
        t!("They are grouped under “Kyse” when you right-click in File Explorer. If you turn them all off, “Kyse” isn't there either.")
    } else {
        t!("They are grouped under “Kyse”, in “Show more options” of the right-click menu. If you turn them all off, “Kyse” isn't there either.")
    };
    let mut first = vec![Item::Note(place.into())];
    first.extend([M::WhoUses, M::ToPhone, M::ToShelf, M::Rename, M::IntoNewFolder].map(row));
    vec![
        Card::new(Some(t!("Files and folders")), first),
        Card::new(Some(t!("Images")), [M::ConvertImage, M::CopyText].map(row).to_vec()),
        Card::new(Some(t!("Folders")), [M::EmptyFolder, M::UnpackFolder, M::SortFiles, M::EmptySubfolders, M::Duplicates].map(row).to_vec()),
    ]
}

/// New versions of Kyse: what to do with them and the button that applies.
fn update_rows(state: &UpdateState) -> Vec<Item> {
    use UpdateState as S;
    let (icon, label, sub) = match state {
        S::Available(_) | S::Installing(_) | S::Failed(_) => {
            (glyph::DOWNLOAD, t!("Install the new version"), t!("Downloads it from GitHub and reopens Kyse"))
        }
        S::Ready(_) => (glyph::POWER, t!("Reopen Kyse"), t!("To start using the new version")),
        S::Idle | S::Checking | S::UpToDate | S::Offline => (glyph::REFRESH, t!("Check now"), t!("Asks GitHub if there is a new version")),
    };
    let note = match state {
        S::Idle => None,
        S::Checking => Some(t!("Checking…").to_string()),
        S::UpToDate => Some(t!("You have the latest version.").to_string()),
        S::Available(version) => Some(tf!("There is a new version: {version}.")),
        S::Installing(version) => Some(tf!("Downloading version {version}…")),
        S::Ready(version) => Some(tf!("Version {version} is ready.")),
        S::Offline => Some(t!("Couldn't ask GitHub. Try again later.").to_string()),
        S::Failed(version) => Some(tf!("Couldn't install version {version}: the current one stays. The log says why.")),
    };
    let mut rows = vec![
        Item::Choice { choice: Choice::SelfUpdate, icon: Some(glyph::SYNC), sub: Some(t!("GitHub is asked once a day, without sending anything of yours")) },
        Item::Button { icon, label, sub, action: Action::SelfUpdate },
    ];
    rows.extend(note.map(Item::Note));
    rows
}

fn claude_limits() -> bool {
    crate::panel::CLAUDE_LIMITS.load(std::sync::atomic::Ordering::Relaxed)
}

pub(crate) fn module_icon(module: Module) -> char {
    use Module::*;
    match module {
        Module::Profiles => glyph::PROFILE,
        PinWindow => glyph::PIN,
        CropLock => glyph::CROP,
        QuitApp => glyph::CLOSE,
        Zones => glyph::GRID,
        Snippets => glyph::CARET,
        MouseTweaks => glyph::MOUSE,
        QuickAccent => glyph::ACCENT,
        FindMouse => glyph::LOCATE,
        Highlighter => glyph::HIGHLIGHT,
        PastePlain => glyph::PASTE,
        TextTools => glyph::TEXT_SIZE,
        CleanUrls => glyph::LINK,
        ClipboardHistory => glyph::HISTORY,
        Shelf => glyph::BOOKSHELF,
        Peek => glyph::EYE,
        MuteMic => glyph::MIC_OFF,
        SwitchOutput => glyph::SPEAKERS,
        FollowOutput => glyph::HEADPHONES,
        KeepAwake => glyph::COFFEE,
        AutoTheme => glyph::THEME,
        CommandBar => glyph::SEARCH,
        Processes => glyph::CPU,
        Notes => glyph::EDIT,
        FileLocks => glyph::FILE_LOCK,
        Capture => glyph::PHOTO,
        TextActions => glyph::EFFECTS,
        AltDrag => glyph::MOVE,
        AppWindows => glyph::SWITCH_APPS,
        ShortcutSheet => glyph::KEY_COMBO,
        ShareToPhone => glyph::PHONE,
        BulkRename => glyph::RENAME,
        Reminders => glyph::BELL,
        ConvertImages => glyph::PICTURE,
        TidyDownloads => glyph::MOVE_TO_FOLDER,
        EmptyFolder => glyph::FOLDER_OPEN,
        IntoNewFolder => glyph::NEW_FOLDER,
        UnpackFolder => glyph::FOLDER_OUT,
        EmptySubfolders => glyph::FOLDER_LIST,
        EjectUsb => glyph::USB,
        AppTime => glyph::CHART,
        Automations => glyph::AUTOMATION,
        RestoreWindows => glyph::BACK_IN_PLACE,
        VirtualDesktops => glyph::TASK_VIEW,
        MouseButtons => glyph::POINTERS,
        CopilotKey => glyph::ROBOT,
        BluetoothAudio => glyph::BLUETOOTH,
        MonitorControl => glyph::BRIGHTNESS,
        PinCapture => glyph::PUSHPIN,
        Notifications => glyph::MESSAGE,
        ColorPicker => glyph::EYEDROPPER,
        ScreenRuler => glyph::RULER,
        CopyText => glyph::SCAN,
        QuickActions => glyph::SPARKLE,
        Cleaning => glyph::LOCK,
        SystemMonitor => glyph::DIAGNOSTIC,
        Timer => glyph::STOPWATCH,
        Island => glyph::ISLAND,
        Downloads => glyph::DOWNLOAD,
        Calendar => glyph::CALENDAR,
        Lyrics => glyph::PLAYLIST,
        HotCorners => glyph::CORNER,
        TaskbarLook => glyph::TASKBAR,
        MenuBar => glyph::PANEL_TOP,
        Functions => glyph::PUZZLE,
        Dock => glyph::DOCK,
        ControlCenter => glyph::CONTRAST,
        Widgets => glyph::TILES,
        CleanUp => glyph::BROOM,
        DiskSpace => glyph::DRIVE,
        Performance => glyph::SPEED,
        AppUpdates => glyph::SYNC,
        Duplicates => glyph::COPIES,
        PcHealth => glyph::HEART,
        Uninstaller => glyph::UNINSTALL,
    }
}

pub(crate) fn shortcut_glyph(shortcut: Shortcut) -> char {
    match shortcut {
        Shortcut::PastePlain => glyph::PASTE,
        Shortcut::PasteUpper => glyph::UPPERCASE,
        Shortcut::PasteLower => glyph::LOWERCASE,
        Shortcut::PasteSingleLine => glyph::RETURN,
        Shortcut::ClipboardHistory => glyph::HISTORY,
        Shortcut::PinWindow => glyph::PIN,
        Shortcut::CropLock => glyph::CROP,
        Shortcut::QuitApp => glyph::CLOSE,
        Shortcut::MuteMic => glyph::MIC_OFF,
        Shortcut::SwitchOutput => glyph::SPEAKERS,
        Shortcut::Highlighter => glyph::HIGHLIGHT,
        Shortcut::CommandBar => glyph::SEARCH,
        Shortcut::Processes => glyph::CPU,
        Shortcut::Notes => glyph::EDIT,
        Shortcut::FileLocks => glyph::FILE_LOCK,
        Shortcut::Capture => glyph::PHOTO,
        Shortcut::PinCapture => glyph::PUSHPIN,
        Shortcut::ReceiveFromPhone => glyph::DOWNLOAD,
        Shortcut::Bluetooth => glyph::BLUETOOTH,
        Shortcut::DesktopLeft => glyph::PANEL_LEFT,
        Shortcut::DesktopRight => glyph::PANEL_RIGHT,
        Shortcut::Brighter => glyph::BRIGHTNESS,
        Shortcut::Darker => glyph::DIMMER,
        Shortcut::Monitors => glyph::MONITOR,
        Shortcut::ControlCenter => glyph::CONTRAST,
        Shortcut::AllApps => glyph::APPS,
        Shortcut::TextActions => glyph::EFFECTS,
        Shortcut::Layouts => glyph::LAYOUT,
        Shortcut::SendToZone => glyph::GRID,
        Shortcut::ShareToPhone => glyph::PHONE,
        Shortcut::BulkRename => glyph::RENAME,
        Shortcut::Reminders => glyph::BELL,
        Shortcut::ConvertImages => glyph::PICTURE,
        Shortcut::TidyDownloads => glyph::MOVE_TO_FOLDER,
        Shortcut::EjectUsb => glyph::USB,
        Shortcut::AppTime => glyph::CHART,
        Shortcut::CopyText => glyph::SCAN,
        Shortcut::ColorPicker => glyph::EYEDROPPER,
        Shortcut::ScreenRuler => glyph::RULER,
    }
}

/// The Copilot key and, if it opens something, what.
fn copilot_rows(cfg: &Config) -> Vec<Item> {
    use kyse_core::CopilotKey;
    let sub = match cfg.input.copilot_key {
        CopilotKey::RightCtrl => t!("Some keyboards release it at once, so it can't be held down there"),
        _ => t!("The one on newer keyboards, next to the arrows"),
    };
    let mut rows = vec![Item::Choice { choice: Choice::CopilotKey, icon: Some(glyph::ROBOT), sub: Some(sub) }];
    if cfg.input.copilot_key == CopilotKey::Open {
        let picked = !cfg.input.copilot_open.is_empty();
        rows.push(Item::Button {
            icon: glyph::OPEN,
            label: t!("What the Copilot key opens"),
            sub: if picked { t!("Click to pick another app or type a link") } else { t!("Nothing yet: pick an app or type a link") },
            action: Action::PickCopilotApp,
        });
        if picked {
            rows.push(Item::Note(tf!("It now opens {}.", cfg.input.copilot_open_name)));
        }
    }
    rows
}

/// The text shortcuts that are set up, for the page's note. State of the
/// calendar: where it is read from, or how to get the link.
fn calendar_note(cfg: &Config) -> String {
    let url = cfg.calendar.ics_url.trim();
    if url.is_empty() {
        return t!("No calendar. In Google Calendar: Settings › your calendar › Secret address in iCal format. In Outlook: Calendar › Shared calendars › Publish a calendar (ICS).").into();
    }
    let host = url.split("://").nth(1).unwrap_or(url).split('/').next().unwrap_or(url);
    tf!("Connected to {host}. It's read every 15 minutes from this PC; to remove it, turn off the calendar.")
}

/// Text expansion: its switch, one row for each abbreviation and the button for
/// another one.
fn snippet_rows(cfg: &Config, toggle: Item) -> Vec<Item> {
    let mut rows = vec![toggle, Item::Button { icon: glyph::ADD, label: t!("New abbreviation"), sub: t!("What you type and the text that replaces it"), action: Action::EditSnippet(None) }];
    rows.extend(cfg.input.snippets.iter().enumerate().map(|(index, s)| {
        // On one line: an address or a signature has several.
        let text = s.text.split_whitespace().collect::<Vec<_>>().join(" ");
        Item::Snippet { index, trigger: s.trigger.clone(), text }
    }));
    rows
}

/// Where the list of pages starts.
const NAV_TOP: f32 = TITLE_H + SEARCH_H + 14.0;
/// When scrolled, it is clipped here, right below the search box.
const NAV_EDGE: f32 = NAV_TOP - 8.0;

/// Height of the whole list of pages.
fn nav_height(cfg: &Config, live: &Live) -> f32 {
    Page::GROUPS
        .iter()
        .map(|(_, pages)| pages.iter().filter(|p| p.visible(cfg, live)).count())
        .filter(|&n| n > 0)
        .map(|n| GROUP_HEADER + n as f32 * NAV_ITEM + 6.0)
        .sum()
}

/// Where a page falls in that list, from its beginning.
fn nav_offset(cfg: &Config, live: &Live, page: Page) -> Option<f32> {
    let mut y = 0.0;
    for (_, pages) in Page::GROUPS {
        let shown: Vec<Page> = pages.iter().copied().filter(|p| p.visible(cfg, live)).collect();
        if shown.is_empty() {
            continue;
        }
        y += GROUP_HEADER;
        if let Some(i) = shown.iter().position(|p| *p == page) {
            return Some(y + i as f32 * NAV_ITEM);
        }
        y += shown.len() as f32 * NAV_ITEM + 6.0;
    }
    None
}

/// Cleanup: the total with its buttons and one row per category.
fn clean_cards(m: &MaintView) -> Vec<Card> {
    let busy = m.clean_busy.is_some();
    let picked: Vec<&maint::CleanRow> = m.clean.iter().filter(|c| c.selected).collect();
    let mut head = vec![Item::Maint(MaintRow::CleanTotal {
        selected: picked.iter().filter_map(|c| c.size).sum(),
        unknown: picked.iter().any(|c| c.size.is_none()),
        count: picked.len(),
        busy: m.clean_busy.clone(),
    })];
    if let Some(status) = &m.clean_status {
        head.push(Item::Note(status.clone()));
    }
    let mut cards = vec![Card::new(None, head)];
    let rows: Vec<Item> = m
        .clean
        .iter()
        .enumerate()
        .map(|(i, row)| Item::Maint(MaintRow::Clean { index: i as u16, row: row.clone(), busy }))
        .collect();
    if rows.is_empty() {
        cards.push(Card::new(Some(t!("What to delete")), vec![Item::Note(t!("Measuring what can be deleted…").into())]));
    } else {
        let mut rows = rows;
        rows.push(Item::Note(t!("The shield means Windows will ask for administrator permission. Caches are created again on their own; the recycle bin can't be recovered afterwards.").into()));
        cards.push(Card::new(Some(t!("What to delete")), rows));
    }
    cards
}

/// Disk space: the drives and, if something was scanned, its map and what takes
/// up the most.
fn disk_cards(m: &MaintView) -> Vec<Card> {
    let mut drives: Vec<Item> = m.drives.iter().enumerate().map(|(i, d)| Item::Maint(MaintRow::Drive { index: i as u16, row: d.clone() })).collect();
    drives.push(Item::Button {
        icon: glyph::FOLDER,
        label: t!("Choose a folder…"),
        sub: t!("Analyzes only that folder, faster than a whole drive"),
        action: Action::Maint(MaintAction::PickFolder),
    });
    let mut cards = vec![Card::new(Some(t!("Drives")), drives)];
    if let Some(d) = &m.disk {
        let sub = match d.scanning {
            Some((files, bytes)) => tf!("Analyzing… {} files, {}", maint::fmt_count(files), maint::fmt_bytes(bytes)),
            None => tf!("{} in total", maint::fmt_bytes(d.total)),
        };
        let mut items = vec![Item::Maint(MaintRow::DiskHeader { path: d.path.clone(), sub, can_up: d.can_up, scanning: d.scanning.is_some() })];
        if !d.entries.is_empty() {
            items.push(Item::Maint(MaintRow::DiskMap { entries: d.entries.clone(), total: d.total }));
        }
        if let Some(note) = &d.note {
            items.push(Item::Note(note.clone()));
        }
        cards.push(Card::new(None, items));
        let top = d.entries.first().map_or(1, |e| e.size.max(1));
        let rows: Vec<Item> = d
            .entries
            .iter()
            .take(40)
            .enumerate()
            .map(|(i, e)| Item::Maint(MaintRow::DiskEntry { index: i as u16, entry: e.clone(), frac: e.size as f32 / top as f32 }))
            .collect();
        if !rows.is_empty() {
            cards.push(Card::new(Some(t!("What takes up the most")), rows));
        }
    }
    cards
}

/// Performance: startup apps, Windows tweaks and restore point.
fn performance_cards(m: &MaintView) -> Vec<Card> {
    let busy = m.perf_busy.is_some();
    let mut status = Vec::new();
    if let Some(b) = &m.perf_busy {
        status.push(Item::Note(b.clone()));
    } else if let Some(s) = &m.perf_status {
        status.push(Item::Note(s.clone()));
    }
    let mut startup: Vec<Item> = m
        .startup
        .iter()
        .enumerate()
        .map(|(i, row)| Item::Maint(MaintRow::Startup { index: i as u16, row: row.clone(), busy }))
        .collect();
    startup.push(Item::Note(if m.startup.is_empty() {
        t!("Looking for apps that open at startup…").into()
    } else {
        t!("When off, the app doesn't open by itself when you sign in (same as in Task Manager). You can still open it whenever you want.").into()
    }));
    let mut tweaks: Vec<Item> =
        m.tweaks.iter().enumerate().map(|(i, row)| Item::Maint(MaintRow::Tweak { index: i as u16, row: row.clone(), busy })).collect();
    tweaks.extend(status);
    vec![
        Card::new(Some(t!("At Windows startup")), startup),
        Card::new(Some(t!("Windows settings")), tweaks),
        Card::new(
            Some(t!("Go back")),
            vec![
                Item::Button {
                    icon: glyph::RESTORE,
                    label: t!("Create a restore point"),
                    sub: t!("A copy of the state of Windows in case something goes wrong. Kyse makes one before the first setting with a shield"),
                    action: Action::Maint(MaintAction::RestorePoint),
                },
                Item::Note(t!("Turning a setting off leaves things as they were before you turned it on: Kyse saves the original value of everything it changes. Useless or risky tricks (cleaning RAM, disabling SysMain, touching the page file) aren't included.").into()),
            ],
        ),
    ]
}

/// Updates: the summary with its buttons and one row per app.
fn update_cards(m: &MaintView) -> Vec<Card> {
    let busy = m.updates_busy.is_some();
    let mut head = vec![Item::Maint(MaintRow::UpdatesHeader { count: m.updates.iter().filter(|u| u.status.is_none()).count(), checked: m.updates_checked, busy: m.updates_busy.clone() })];
    if let Some(status) = &m.updates_status {
        head.push(Item::Note(status.clone()));
    }
    let mut cards = vec![Card::new(None, head)];
    let rows: Vec<Item> =
        m.updates.iter().enumerate().map(|(i, row)| Item::Maint(MaintRow::Update { index: i as u16, row: row.clone(), busy })).collect();
    if !rows.is_empty() {
        cards.push(Card::new(Some(t!("New version available")), rows));
    }
    cards
}

fn dup_cards(m: &MaintView) -> Vec<Card> {
    let wasted = m.dups.iter().map(|g| g.size * (g.files.len().saturating_sub(1)) as u64).sum();
    let mut head = vec![Item::Maint(MaintRow::DupHeader { scope: m.dup_scope.clone(), busy: m.dup_busy.clone(), groups: m.dups.len(), wasted })];
    if let Some(status) = &m.dup_status {
        head.push(Item::Note(status.clone()));
    }
    let mut cards = vec![Card::new(None, head)];
    let mut rows = Vec::new();
    for (g, group) in m.dups.iter().enumerate() {
        rows.push(Item::Maint(MaintRow::DupGroupHead { size: group.size, count: group.files.len() }));
        for (i, file) in group.files.iter().enumerate() {
            rows.push(Item::Maint(MaintRow::DupFile { group: g as u16, index: i as u16, file: file.clone() }));
        }
    }
    if !rows.is_empty() {
        cards.push(Card::new(Some(t!("Repeated")), rows));
    }
    cards
}

fn health_cards(m: &MaintView) -> Vec<Card> {
    let mut head = vec![Item::Maint(MaintRow::HealthHeader { busy: m.health_busy.clone() })];
    if let Some(status) = &m.health_status {
        head.push(Item::Note(status.clone()));
    }
    let mut cards = vec![Card::new(None, head)];
    if !m.health.is_empty() {
        cards.push(Card::new(Some(t!("Status")), m.health.iter().map(|row| Item::Maint(MaintRow::Health { row: row.clone() })).collect()));
    }
    cards
}

fn uninstall_cards(m: &MaintView) -> Vec<Card> {
    let mut cards = Vec::new();
    if let Some(left) = &m.leftovers {
        let size = left.items.iter().map(|(_, s)| s).sum();
        let mut items = vec![Item::Maint(MaintRow::LeftoversHead { app: left.app.clone(), count: left.items.len(), size })];
        items.extend(left.items.iter().map(|(path, size)| Item::Maint(MaintRow::Leftover { path: path.clone(), size: *size })));
        cards.push(Card::new(Some(t!("Leftovers")), items));
    }
    let busy = m.apps_busy.is_some();
    let mut head = vec![Item::Maint(MaintRow::AppsHeader { count: m.apps.len(), busy: m.apps_busy.clone() })];
    if let Some(status) = &m.apps_status {
        head.push(Item::Note(status.clone()));
    }
    cards.push(Card::new(None, head));
    let rows: Vec<Item> = m.apps.iter().enumerate().map(|(i, row)| Item::Maint(MaintRow::App { index: i as u16, row: row.clone(), busy })).collect();
    if !rows.is_empty() {
        cards.push(Card::new(Some(t!("Installed")), rows));
    }
    cards
}

/// One card per category, with one row per feature.
fn module_cards(row: impl Fn(Module) -> Item) -> Vec<Card> {
    let mut cards: Vec<Card> = Vec::new();
    for module in Module::offered() {
        let category = module.category();
        match cards.iter_mut().find(|card| card.title == Some(category)) {
            Some(card) => card.items.push(row(module)),
            None => cards.push(Card::new(Some(category), vec![row(module)])),
        }
    }
    cards
}

/// What the search in Features finds: what says exactly that and, apart, what
/// is related.
fn found_features(cfg: &Config, query: &str) -> Vec<Card> {
    let (exact, related): (Vec<_>, Vec<_>) = kyse_core::find::modules(query).into_iter().partition(|m| m.exact);
    let mut cards = Vec::new();
    for (title, found) in [(t!("Matches"), exact), (t!("Related"), related)] {
        if !found.is_empty() {
            let rows = found.into_iter().map(|m| Item::Module { module: m.module, installed: cfg.installed(m.module) }).collect();
            cards.push(Card::new(Some(title), rows));
        }
    }
    if cards.is_empty() {
        let text = tf!("Nothing matches “{}”", query.trim());
        cards.push(Card::new(None, vec![Item::Note(format!("{text}. {}", t!("Try another word, such as “screenshot”, “sound” or “battery”")))]));
    }
    cards
}

/// The pages of the welcome: title, explanation and rows.
const WELCOME_STEPS: u8 = 4;
/// The ones with something of their own: features, appearance and shortcuts.
const WELCOME_FEATURES: u8 = 1;
const WELCOME_LOOK: u8 = 2;
const WELCOME_KEYS: u8 = WELCOME_STEPS - 1;

/// How long everything takes to settle when turning the page.
const ENTER_SECS: f32 = 0.9;

/// Where the welcome is at and its animations.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Welcome {
    step: u8,
    /// Where the page comes in from, and since when (seconds).
    from: (f32, f32),
    age: f32,
    /// The dots in the footer: they follow `step`.
    progress: f32,
    /// The list of features is expanded, and how much of it is visible by now
    /// (0..1).
    manual: bool,
    expand: f32,
    /// Page of shortcuts, and how far the slide is.
    keys: usize,
    slide: f32,
}

impl Welcome {
    fn new() -> Self {
        Self { step: 0, from: (0.0, 18.0), age: 0.0, progress: 0.0, manual: false, expand: 0.0, keys: 0, slide: 0.0 }
    }

    /// Moves the animations forward; `true` if something is still moving.
    fn tick(&mut self, dt: f32) -> bool {
        if crate::theme::reduced_motion() {
            self.age = ENTER_SECS;
        }
        let mut moving = self.age < ENTER_SECS;
        if moving {
            self.age += dt;
        }
        moving |= approach(&mut self.progress, self.step as f32, dt, 12.0);
        moving |= approach(&mut self.expand, if self.manual { 1.0 } else { 0.0 }, dt, 12.0);
        moving |= approach(&mut self.slide, self.keys as f32, dt, 11.0);
        moving
    }

    /// Whether it is the first page just opened or the last one: the logo hops.
    fn greets(&self) -> bool {
        self.step == WELCOME_KEYS || (self.step == 0 && self.from.0 == 0.0)
    }

    /// How much of block `i` of the page has come in by now: they go one after
    /// another.
    fn entered(&self, i: usize) -> f32 {
        let wait = if self.greets() { 0.12 } else { 0.0 } + 0.055 * i.min(5) as f32;
        let t = ((self.age - wait) / 0.42).clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }

    /// Size of the logo: it grows, overshoots a little and settles.
    fn logo(&self) -> f32 {
        if !self.greets() {
            return 1.0;
        }
        let t = (self.age / 0.5).clamp(0.0, 1.0) - 1.0;
        let k = 1.0 + 2.7 * t.powi(3) + 1.7 * t * t;
        0.5 + 0.5 * k
    }

    fn sliding(&self) -> bool {
        self.step == WELCOME_KEYS && self.slide != self.keys as f32
    }
}

/// Shortcuts shown at a time.
const KEYS_PER_PAGE: usize = 5;

/// The shortcuts in the welcome, from most to least used.
const WELCOME_SHORTCUTS: [Shortcut; Shortcut::ALL.len()] = [
    Shortcut::CommandBar,
    Shortcut::ClipboardHistory,
    Shortcut::Capture,
    Shortcut::PastePlain,
    Shortcut::CopyText,
    Shortcut::PinWindow,
    Shortcut::Layouts,
    Shortcut::MuteMic,
    Shortcut::SwitchOutput,
    Shortcut::Notes,
    Shortcut::TextActions,
    Shortcut::ColorPicker,
    Shortcut::Bluetooth,
    Shortcut::ShareToPhone,
    Shortcut::Monitors,
    Shortcut::ControlCenter,
    Shortcut::AllApps,
    Shortcut::QuitApp,
    Shortcut::PinCapture,
    Shortcut::Brighter,
    Shortcut::Darker,
    Shortcut::Processes,
    Shortcut::Reminders,
    Shortcut::ConvertImages,
    Shortcut::DesktopLeft,
    Shortcut::DesktopRight,
    Shortcut::BulkRename,
    Shortcut::TidyDownloads,
    Shortcut::EjectUsb,
    Shortcut::AppTime,
    Shortcut::ReceiveFromPhone,
    Shortcut::ScreenRuler,
    Shortcut::CropLock,
    Shortcut::Highlighter,
    Shortcut::PasteUpper,
    Shortcut::PasteLower,
    Shortcut::PasteSingleLine,
    Shortcut::FileLocks,
    Shortcut::SendToZone,
];

/// The ones that work with what was chosen, in pages (at least one).
fn welcome_shortcuts(cfg: &Config) -> Vec<Vec<Shortcut>> {
    let on: Vec<Shortcut> = WELCOME_SHORTCUTS.into_iter().filter(|s| cfg.installed(s.module()) && s.active(cfg)).collect();
    if on.is_empty() { vec![on] } else { on.chunks(KEYS_PER_PAGE).map(<[_]>::to_vec).collect() }
}

fn welcome_text(step: u8) -> (&'static str, &'static str) {
    match step {
        0 => (t!("Welcome to Kyse"), t!("Choose your language and colors. You can change everything later in Settings.")),
        WELCOME_FEATURES => (t!("What do you want to use?"), t!("Start small if you like: features can be added and removed whenever you need.")),
        WELCOME_LOOK => (t!("Make it yours"), t!("You'll see the changes on the desktop as you make them.")),
        _ => (t!("All set"), t!("Click a shortcut to change it. Settings live in the Kyse icon next to the clock: double-click to open them.")),
    }
}

fn welcome_cards(w: &Welcome, cfg: &Config) -> Vec<Card> {
    let t = |field, icon, label, sub: &str| Item::Toggle { field, icon, label, sub: Some(sub.to_string()) };
    let cards = match w.step {
        0 => {
            let mut first = vec![Item::Choice { choice: Choice::Language, icon: Some(glyph::LANGUAGE), sub: None }];
            if let Some(other) = crate::theme::system_language().filter(|l| *l != cfg.language) {
                let index = kyse_core::Language::ALL.iter().position(|l| *l == other).unwrap_or(0);
                first.push(Item::Button { icon: glyph::LANGUAGE, label: other.invite(), sub: t!("Your Windows language"), action: Action::Choose(Choice::Language, index) });
            }
            vec![
                Card::new(None, first),
                Card::new(
                    None,
                    vec![
                        Item::Choice { choice: Choice::UiTheme, icon: Some(glyph::THEME), sub: None },
                        Item::Choice { choice: Choice::Accent, icon: Some(glyph::COLOR), sub: None },
                        t(Field::Autostart, glyph::POWER, t!("Start with Windows"), t!("Kyse opens by itself when you turn on the PC")),
                    ],
                ),
            ]
        }
        WELCOME_FEATURES => {
            let current = cfg.preset();
            let (n, total) = (Module::offered().filter(|m| cfg.installed(*m)).count(), Module::offered().count());
            let sub = tf!("{n} of {total} chosen. What you don't choose isn't loaded and uses nothing");
            let mut cards = vec![
                Card::new(None, Preset::ALL.map(|preset| Item::Preset { preset, on: current == Some(preset) }).to_vec()),
                Card::new(None, vec![Item::Expander { label: t!("Choose feature by feature"), sub, open: w.manual }]),
            ];
            // When closed it stays there until it finishes leaving.
            if w.manual || w.expand > 0.0 {
                cards.extend(module_cards(|module| Item::Feature { module, on: cfg.installed(module) }));
            }
            cards
        }
        WELCOME_LOOK => {
            // The island is optional: without it, alerts can come out in the pill.
            let mut island = vec![t(Field::IslandEnabled, glyph::ISLAND, t!("Use the Dynamic Island"), t!("What's playing and alerts, at the top of the screen. It's optional"))];
            island.push(if cfg.island.enabled {
                Item::Positions
            } else {
                t(Field::NoticePill, glyph::BELL, t!("Alerts in a small pill"), t!("Volume or battery, for a moment and then gone"))
            });
            vec![
                Card::new(None, island),
                Card::new(
                    None,
                    vec![
                        t(Field::Launcher, glyph::SETTINGS, t!("Taskbar button"), t!("Opens the quick panel; without it, click the tray icon to open it")),
                        t(Field::BarLook, glyph::TASKBAR, t!("Transparent taskbar"), t!("Turning it off or closing Kyse brings back the Windows one")),
                        t(Field::DockEnabled, glyph::DOCK, "Dock", t!("Your apps in a bar that magnifies under the mouse")),
                    ],
                ),
            ]
        }
        _ => {
            let pages = welcome_shortcuts(cfg);
            let page = &pages[w.keys.min(pages.len() - 1)];
            vec![Card::new(None, page.iter().map(|&s| hotkey_item(s)).collect())]
        }
    };
    // What the chosen preset doesn't bring isn't offered.
    let mut cards = cards;
    for card in &mut cards {
        card.items.retain(|item| item.visible(cfg));
    }
    cards.retain(|card| !card.items.is_empty());
    cards
}

fn hotkey_item(shortcut: Shortcut) -> Item {
    Item::Hotkey { shortcut, icon: shortcut_glyph(shortcut) }
}

/// Width of the content and height of the footer of the welcome.
const WELCOME_W: f32 = 600.0;
const WELCOME_FOOT: f32 = 76.0;
/// Between cards: each page has to fit without scrolling.
const WELCOME_GAP: f32 = 12.0;
/// The arrows and the dots below the shortcuts.
const PAGER_H: f32 = 32.0;
const PAGER_DOT: f32 = 22.0;

/// The welcome: no sidebar, one page per question and the buttons at the
/// bottom.
fn walk_welcome(cfg: &Config, v: &View, state: &Welcome, f: &mut dyn FnMut(El)) -> f32 {
    let step = state.step;
    let w = WELCOME_W.min(v.width - 2.0 * PAD);
    let x0 = (v.width - w) / 2.0;
    let x1 = x0 + w;
    let top = TOP_BAR - v.scroll;
    let mut y = top;
    let head = 117.0 + 19.0 * lines(Font::Label, welcome_text(step).1, w) as f32;
    f(El::WelcomeHead { rect: rect(x0, y, x1, y + head), step });
    y += head + 12.0;
    let cards_top = y;
    walk_cards(cfg, v, welcome_cards(state, cfg), (x0, x1), &mut y, f);
    let pages = if step == WELCOME_KEYS { welcome_shortcuts(cfg).len() } else { 1 };
    if pages > 1 {
        // Always in the same place, even if the last page has fewer.
        let row = hotkey_item(Shortcut::CommandBar).height();
        y = cards_top + KEYS_PER_PAGE as f32 * row + WELCOME_GAP;
        let dots = pages as f32 * PAGER_DOT;
        let left = (x0 + x1 - dots) / 2.0;
        let page = state.keys.min(pages - 1);
        f(El::Pager { rect: rect(left, y, left + dots, y + PAGER_H), page, pages });
        for index in 0..pages {
            let dot = left + index as f32 * PAGER_DOT;
            f(El::PagerDot { rect: rect(dot, y, dot + PAGER_DOT, y + PAGER_H), index });
        }
        f(El::PagerStep { rect: rect(left - 8.0 - PAGER_H, y, left - 8.0, y + PAGER_H), forward: false });
        f(El::PagerStep { rect: rect(left + dots + 8.0, y, left + dots + 8.0 + PAGER_H, y + PAGER_H), forward: true });
        y += PAGER_H + WELCOME_GAP;
    }
    let content_h = y - top + WELCOME_FOOT;

    f(El::TopBar(rect(0.0, 0.0, v.width, TOP_BAR)));
    walk_caption(v, f);
    let foot = rect(0.0, v.height - WELCOME_FOOT, v.width, v.height);
    f(El::WelcomeFoot { rect: foot, step });
    let cy = (foot.top + foot.bottom) / 2.0;
    let next = rect(x1 - widgets::button_width(if step + 1 == WELCOME_STEPS { t!("Get started") } else { t!("Next") }, 132.0), cy - 18.0, x1, cy + 18.0);
    if step > 0 {
        f(El::WelcomeButton { rect: rect(next.left - 8.0 - widgets::button_width(t!("Back"), 108.0), next.top, next.left - 8.0, next.bottom), forward: false, last: false });
    }
    f(El::WelcomeButton { rect: next, forward: true, last: step + 1 == WELCOME_STEPS });
    content_h
}

fn automation_cards(cfg: &Config) -> Vec<Card> {
    use kyse_core::automations::{describe_actions, parse_rule, sentence};
    let mut rules: Vec<Item> = cfg
        .automations
        .rules
        .iter()
        .enumerate()
        .map(|(i, rule)| match parse_rule(&rule.when, &rule.actions) {
            Some((when, actions)) => Item::Rule { index: i, text: when.describe(), sub: sentence(&describe_actions(&actions)), ok: true },
            None => Item::Rule { index: i, text: t!("I don't understand this rule").into(), sub: format!("{} → {}", rule.when, rule.actions.join(", ")), ok: false },
        })
        .collect();
    rules.insert(0, Item::Button { icon: glyph::ADD, label: t!("New rule"), sub: t!("Choose when and what to do; it turns on when you save it"), action: Action::NewRule });
    rules.push(Item::Button { icon: glyph::EDIT, label: t!("Edit as text"), sub: t!("In the configuration, [automations] section"), action: Action::EditConfig });
    vec![
        Card::new(None, vec![Item::Toggle { field: Field::Automations, icon: glyph::AUTOMATION, label: t!("Automations"), sub: Some(t!("Rules that are on act by themselves; anything ongoing is undone at the end").into()) }]),
        Card::new(Some(t!("Rules")), rules),
    ]
}

fn profile_cards(cfg: &Config) -> Vec<Card> {
    use kyse_core::automations::{describe_actions, sentence, Do};
    let active = crate::panel::active_profile(cfg);
    let button = |icon, label, sub, action| Item::Button { icon, label, sub, action };
    let mut list: Vec<Item> = cfg
        .profiles
        .list
        .iter()
        .enumerate()
        .map(|(index, p)| {
            let actions: Vec<Do> = p.actions.iter().filter_map(|a| Do::parse(a)).collect();
            let sub = if actions.is_empty() { t!("Doesn't do anything yet: edit it to choose").to_string() } else { sentence(&describe_actions(&actions)) };
            Item::Profile { index, icon: crate::profile_glyph(p.icon), name: p.name.clone(), sub, on: active == Some(index) }
        })
        .collect();
    list.push(button(glyph::ADD, t!("New profile"), t!("Name it and choose what changes while it's on"), Action::Profile(ProfileAction::New)));
    if cfg.profiles.list.is_empty() {
        list.push(button(glyph::REFRESH, t!("Bring back the default ones"), t!("Work, Gaming and Class"), Action::Profile(ProfileAction::Samples)));
    }
    vec![
        Card::new(Some(t!("Your profiles")), list),
        Card::new(
            None,
            vec![button(glyph::AUTOMATION, t!("Turn it on automatically"), t!("Create a rule: with a game open, on the office Wi-Fi, at night…"), Action::NewRule)],
        ),
    ]
}

/// Custom functions: create, import and one row for each.
fn function_cards(functions: &[FunctionRow]) -> Vec<Card> {
    let button = |icon, label, sub, action| Item::Button { icon, label, sub, action: Action::Function(action) };
    let mut list: Vec<Item> = functions.iter().enumerate().map(|(index, row)| Item::Function { index, row: row.clone() }).collect();
    if list.is_empty() {
        list.push(Item::Note(t!("You don't have any yet. Create one, import someone else's or start with the examples.").into()));
        list.push(button(glyph::IDEA, t!("Add examples"), t!("Search Wikipedia, type the date and sort lines; off until you want them"), FunctionAction::Examples));
    }
    vec![
        Card::new(None, vec![Item::Toggle { field: Field::Functions, icon: glyph::PUZZLE, label: t!("Custom functions"), sub: Some(t!("When off, none of them work, nor their shortcuts").into()) }]),
        Card::new(
            None,
            vec![
                button(glyph::ADD, t!("Create a function"), t!("Opens a file with the instructions inside; it works as soon as you save it"), FunctionAction::Create),
                button(glyph::DOWNLOAD, t!("Import"), t!("A .kyse file. If it contains code, you see it before accepting"), FunctionAction::Import),
                button(glyph::FOLDER, t!("Open the folder"), t!("One file per function"), FunctionAction::OpenFolder),
            ],
        ),
        Card::new(Some(t!("Your functions")), list),
    ]
}

/// Rows of the "Pinned windows" card: one per window, or a note if there are
/// none.
fn pinned_items(cfg: &Config, pinned: &[PinnedWindow]) -> Vec<Item> {
    if pinned.is_empty() {
        return vec![Item::Note(tf!(
            "No pinned windows. Press {} in a window to keep it always on top.",
            pretty_hotkey(&cfg.pin_window.hotkey)
        ))];
    }
    let mut items: Vec<Item> =
        pinned.iter().map(|w| Item::Pinned { id: w.id, app: w.app.clone(), title: w.title.clone() }).collect();
    if pinned.len() > 1 {
        items.push(Item::Button { icon: glyph::UNPIN, label: t!("Unpin all"), sub: t!("They behave like any other window again"), action: Action::Unpin(None) });
    }
    items
}

/// What Settings shows and isn't in the config.
#[derive(Default)]
struct Live {
    pinned: Vec<PinnedWindow>,
    maint: MaintView,
    functions: Vec<FunctionRow>,
    update: UpdateState,
    /// The open tab in the visual editors and what is being dragged.
    editor: editor::State,
    /// What was typed in the search box of the Features page.
    filter: String,
}

/// Which search box is receiving what is typed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Typing {
    /// The one in the sidebar.
    Settings,
    /// The one on the Features page.
    Features,
}

struct Card {
    title: Option<&'static str>,
    items: Vec<Item>,
    /// The first row (a switch) is the card's header and the rest are options that
    /// depend on it: they go indented below, like the expanders in Windows 11
    /// Settings. No separate title.
    expander: bool,
}

impl Card {
    fn new(title: Option<&'static str>, items: Vec<Item>) -> Self {
        Self { title, items, expander: false }
    }

    fn expander(items: Vec<Item>) -> Self {
        Self { title: None, items, expander: true }
    }
}

/// Indentation of the options that depend on an expander.
const NESTED_INDENT: f32 = 36.0;

#[derive(Clone)]
enum Item {
    Toggle { field: Field, icon: char, label: &'static str, sub: Option<String> },
    Choice { choice: Choice, icon: Option<char>, sub: Option<&'static str> },
    Positions,
    Button { icon: char, label: &'static str, sub: &'static str, action: Action },
    /// A pinned window, with its "Release" button.
    Pinned { id: isize, app: String, title: String },
    /// Informative text (e.g. "No pinned windows").
    Note(String),
    /// A global shortcut, with its combination to change it.
    Hotkey { shortcut: Shortcut, icon: char },
    /// An installable feature, with its Install or Remove button.
    Module { module: Module, installed: bool },
    /// A value with a slider and a preview.
    Slider { slider: Slider, icon: char },
    /// Maintenance row (cleanup, disk, performance).
    Maint(MaintRow),
    /// The logo, the name and the version.
    Logo,
    /// A custom function, with its switch.
    Function { index: usize, row: FunctionRow },
    /// A profile, with its switch.
    Profile { index: usize, icon: char, name: String, sub: String, on: bool },
    /// A preset of features.
    Preset { preset: Preset, on: bool },
    /// In the welcome: expands the list of features, and one of them.
    Expander { label: &'static str, sub: String, open: bool },
    Feature { module: Module, on: bool },
    /// An automation rule, with its switch.
    Rule { index: usize, text: String, sub: String, ok: bool },
    /// An abbreviation of the text expansion.
    Snippet { index: usize, trigger: String, text: String },
    /// The editable preview of the quick panel or the open island.
    Editor { kind: Kind, state: editor::State },
}

impl Item {
    /// It is shown if its feature is installed.
    fn visible(&self, cfg: &Config) -> bool {
        let installed = |m: Module| cfg.installed(m);
        match self {
            // Windows 10 doesn't let another app turn on Do not disturb.
            Item::Toggle { field: Field::TimerFocus, .. } => installed(Module::Timer) && !kyse_core::modules::windows_10(),
            Item::Toggle { field, .. } => field.installed(cfg),
            Item::Choice { choice: Choice::BarScreen, .. } => installed(Module::TaskbarLook) && crate::panel::many_screens(cfg),
            Item::Choice { choice: Choice::ZoneScreen, .. } => installed(Module::Zones) && crate::panel::many_zone_screens(cfg),
            Item::Choice { choice, .. } => choice.module().is_none_or(installed),
            Item::Hotkey { shortcut, .. } => installed(shortcut.module()),
            Item::Positions | Item::Editor { kind: Kind::Island, .. } | Item::Button { action: Action::Arrange(Edit::Reset(Kind::Island)), .. } => installed(Module::Island),
            Item::Slider { slider, .. } => installed(slider.module()),
            Item::Pinned { .. } => installed(Module::PinWindow),
            Item::Button { action: Action::Quick(q), .. } => installed(match q {
                QuickAction::Cleaning => Module::Cleaning,
                QuickAction::CopyText => Module::CopyText,
                _ => Module::QuickActions,
            }),
            Item::Button { action: Action::RunShortcut(shortcut), .. } => installed(shortcut.module()),
            Item::Button { action: Action::ClaudeLimits, .. } => installed(Module::Island),
            Item::Button { action: Action::BarSame, .. } => crate::panel::bar_screen(cfg).is_some_and(|(id, _)| cfg.bar.has_own(&id)),
            Item::Button { action: Action::DrawZones, .. } => installed(Module::Zones),
            Item::Button { action: Action::ZonesSame, .. } => {
                installed(Module::Zones) && crate::panel::zone_screen(cfg).is_some_and(|(id, _)| cfg.zones.has_own(&id))
            }
            Item::Button { action: Action::Unpin(_), .. } => installed(Module::PinWindow),
            Item::Button { action: Action::RestoreWindows, .. } => installed(Module::RestoreWindows),
            Item::Button { action: Action::PickCopilotApp, .. } => installed(Module::CopilotKey),
            Item::Button { action: Action::PasteCalendar, .. } => installed(Module::Calendar),
            Item::Button { action: Action::PickCity, .. } => installed(Module::Widgets),
            Item::Button { action: Action::DockReseed, .. } => installed(Module::Dock),
            Item::Rule { .. } | Item::Button { action: Action::NewRule, .. } => installed(Module::Automations),
            Item::Snippet { .. } | Item::Button { action: Action::EditSnippet(_), .. } => installed(Module::Snippets),
            Item::Profile { .. } | Item::Button { action: Action::Profile(_), .. } => installed(Module::Profiles),
            Item::Button { action: Action::Function(_), .. } | Item::Function { .. } => installed(Module::Functions),
            _ => true,
        }
    }

    fn height(&self) -> f32 {
        match self {
            Item::Toggle { sub: Some(_), .. } | Item::Choice { sub: Some(_), .. } | Item::Button { .. } | Item::Hotkey { .. } | Item::Module { .. } => 64.0,
            Item::Toggle { .. } | Item::Choice { .. } => 52.0,
            Item::Pinned { .. } | Item::Snippet { .. } => 60.0,
            Item::Rule { .. } | Item::Function { .. } | Item::Profile { .. } | Item::Preset { .. } | Item::Expander { .. } | Item::Feature { .. } => 64.0,
            Item::Logo => 112.0,
            Item::Note(_) => 56.0,
            Item::Positions => 20.0 + 64.0 + 30.0 + 8.0,
            Item::Slider { slider, .. } => if slider.has_preview() { SLIDER_ROW_H } else { SLIDER_ROW_SHORT_H },
            Item::Maint(row) => row.height(),
            // It depends on the width: `height_in` measures it.
            Item::Editor { .. } => 0.0,
        }
    }

    /// The row's description and how much the control on the right takes from it.
    fn sub_and_reserve(&self) -> Option<(&str, f32)> {
        let field = DROPDOWN_W + 32.0;
        match self {
            Item::Toggle { sub, .. } => sub.as_deref().map(|s| (s, 80.0)),
            Item::Choice { sub, .. } => sub.map(|s| (s, field)),
            Item::Button { sub, .. } => Some((sub, 56.0)),
            Item::Module { module, .. } => Some((module.description(), release_width() + 32.0)),
            Item::Profile { sub, .. } | Item::Rule { sub, .. } => Some((sub, 148.0)),
            Item::Preset { preset, .. } => Some((preset.description(), 172.0)),
            Item::Expander { sub, .. } => Some((sub, 56.0)),
            Item::Feature { module, .. } => Some((module.description(), 80.0)),
            Item::Function { row, .. } => Some((&row.sub, 220.0)),
            Item::Maint(MaintRow::Tweak { row, .. }) => Some((&row.sub, if row.admin { 106.0 } else { 80.0 })),
            Item::Maint(MaintRow::Startup { row, .. }) => Some((&row.command, if row.admin { 106.0 } else { 80.0 })),
            _ => None,
        }
    }

    /// Height of the row at that width: it grows if the description needs another
    /// line.
    fn height_in(&self, width: f32, cfg: &Config) -> f32 {
        if let Item::Editor { kind, state } = self {
            return editor::stage(cfg, *kind, state, (0.0, width), 0.0).bottom;
        }
        if let Item::Note(text) = self {
            return 39.0 + 17.0 * lines(Font::Body, text, width - 72.0) as f32;
        }
        let extra = match self.sub_and_reserve() {
            Some((sub, reserve)) if widgets::sub_wraps(sub, width - 52.0 - reserve) => widgets::SECOND_LINE,
            _ => 0.0,
        };
        self.height() + extra
    }

    /// Text the row is found by in the search.
    fn search_text(&self, cfg: &Config) -> Option<(String, String)> {
        match self {
            Item::Toggle { label, sub, .. } => Some((label.to_string(), sub.clone().unwrap_or_default())),
            Item::Choice { choice, sub, .. } => Some((choice.label().to_string(), format!("{} {}", sub.unwrap_or(""), choice.options(cfg).join(" ")))),
            Item::Positions => Some((t!("Island position").into(), t!("left center right taskbar").into())),
            Item::Button { label, sub, .. } => Some((label.to_string(), sub.to_string())),
            Item::Logo => Some((APP_NAME.to_string(), tf!("Version {APP_VERSION}"))),
            Item::Pinned { app, title, .. } => Some((app.clone(), tf!("{title} pinned on top"))),
            Item::Hotkey { shortcut, .. } => Some((shortcut.label().to_string(), tf!("shortcut {}", pretty_hotkey(shortcut.get(cfg))))),
            Item::Module { module, .. } => Some((module.label().to_string(), tf!("{} feature install remove", module.description()))),
            Item::Slider { slider, .. } => Some((slider.label().to_string(), format!("{} {}", slider.sub(), match slider {
                Slider::IslandRoundness => t!("rounding edges corners shape radius"),
                Slider::BarOpacity => t!("taskbar opacity transparency tint"),
                _ => t!("dock icons size magnification zoom opacity transparency"),
            }))),
            Item::Maint(row) => row.search_text(),
            Item::Function { row, .. } => Some((row.name.clone(), tf!("{} custom function", row.sub))),
            Item::Profile { name, sub, .. } => Some((name.clone(), tf!("{sub} profile mode"))),
            // They only appear in the welcome, which has no search.
            Item::Expander { .. } | Item::Feature { .. } => None,
            Item::Preset { preset, .. } => Some((preset.label().to_string(), tf!("{} list features", preset.description()))),
            Item::Rule { text, sub, .. } => Some((text.clone(), tf!("{sub} automation rule"))),
            Item::Snippet { trigger, text, .. } => Some((trigger.clone(), text.clone())),
            Item::Editor { kind, .. } => {
                let (label, more) = editor::search_text(*kind);
                Some((label.into(), more.into()))
            }
            Item::Note(_) => None,
        }
    }
}

/// Height of a row with a slider: title, preview and the bar.
const SLIDER_ROW_H: f32 = 184.0;
/// Slider row without a preview.
const SLIDER_ROW_SHORT_H: f32 = 104.0;

/// A slider's bar inside its row.
fn slider_track(row: Rect) -> Rect {
    let cy = row.bottom - 26.0;
    rect(row.left + 24.0, cy - 2.0, row.right - 24.0, cy + 2.0)
}

/// Where the slider can be pressed or dragged (the bar, with a margin).
fn slider_zone(row: Rect) -> Rect {
    let t = slider_track(row);
    rect(t.left - 12.0, t.top - 14.0, t.right + 12.0, t.bottom + 14.0)
}

/// Preview area, between the title and the bar.
fn slider_preview(row: Rect) -> Rect {
    rect(row.left + 16.0, row.top + 64.0, row.right - 16.0, row.bottom - 50.0)
}

/// Identifies a row: page, card and position in the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct RowKey {
    page: Page,
    card: usize,
    row: usize,
}

/// Card that is really the whole page.
const WHOLE_PAGE: usize = usize::MAX;

/// A search result.
#[derive(Debug, Clone, PartialEq)]
struct Found {
    key: RowKey,
    label: String,
}

/// Lower case and no accents, so that "camara" finds "Cámara".
pub fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .map(|c| match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            c => c,
        })
        .collect()
}

/// Rows that contain all the words of `query` (in their text, their card or
/// their page). First the ones that have it in the title.
fn search(cfg: &Config, live: &Live, query: &str) -> Vec<Found> {
    let words: Vec<String> = fold(query).split_whitespace().map(str::to_string).collect();
    if words.is_empty() {
        return Vec::new();
    }
    let mut found = Vec::new();
    let related: Vec<Module> = kyse_core::find::modules(query).into_iter().map(|m| m.module).collect();
    for page in Page::ALL {
        let page_title = fold(page.title());
        let mut whole = page.visible(cfg, live) && words.iter().all(|w| page_title.contains(w.as_str()));
        let place = found.len();
        for (c, card) in page.cards(cfg, live).iter().enumerate() {
            // In an expander, the header acts as the card's title.
            let context = match (card.title, card.expander) {
                (Some(title), _) => title.to_string(),
                (None, true) => card.items.first().and_then(|i| i.search_text(cfg)).map(|(l, _)| l).unwrap_or_default(),
                (None, false) => String::new(),
            };
            for (r, item) in card.items.iter().enumerate() {
                let Some((label, sub)) = item.search_text(cfg) else { continue };
                let title = fold(&label);
                let haystack = format!("{title} {} {} {}", fold(&sub), fold(&context), page_title);
                // If a row is named like the page, it already leads to it.
                whole &= title != page_title;
                if words.iter().all(|w| haystack.contains(w.as_str())) {
                    let in_title = words.iter().all(|w| title.contains(w.as_str()));
                    let starts = words.first().is_some_and(|w| title.starts_with(w.as_str()));
                    // Installing or removing the feature goes after its settings.
                    found.push(((!in_title, !starts, page == Page::Features, 0), Found { key: RowKey { page, card: c, row: r }, label }));
                } else if let Item::Module { module, .. } = item {
                    // The features that don't say it but are related, at the end.
                    if let Some(place) = related.iter().position(|m| m == module) {
                        found.push(((true, true, true, 1 + place), Found { key: RowKey { page, card: c, row: r }, label }));
                    }
                }
            }
        }
        if whole {
            let starts = page_title.starts_with(words[0].as_str());
            let key = RowKey { page, card: WHOLE_PAGE, row: 0 };
            found.insert(place, ((false, !starts, false, 0), Found { key, label: t!("Go to the page").into() }));
        }
    }
    // Stable: within each group the order of the pages is kept.
    found.sort_by_key(|(rank, _)| *rank);
    found.into_iter().map(|(_, f)| f).collect()
}

// ---------------------------------------------------------------------------
// Layout

/// What a node of the accessibility snapshot answers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccTarget {
    Hit(Hit),
    /// Option `i` of the open drop-down menu.
    Option(usize),
    /// Text: does nothing.
    None,
}

/// What can be pointed at with the mouse or focused with the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Hit {
    Nav(Page),
    Search,
    Clear,
    /// The search box of the Features page.
    Filter,
    ClearFilter,
    Result(usize),
    Toggle(Field),
    Open(Choice),
    Position(IslandPosition),
    Command(Action),
    Hotkey(Shortcut),
    Caption(Caption),
    Slider(Slider),
    /// Something in a visual editor, and its × button.
    Slot(Slot),
    HideSlot(Slot),
    /// In the welcome: expand the features, turn one on and page through the
    /// shortcuts.
    Expand,
    Feature(Module),
    KeysPage(usize),
    KeysStep(bool),
}

enum El {
    Sidebar(Rect),
    SearchBox { rect: Rect, clear: Option<Rect> },
    FilterBox { rect: Rect, clear: Option<Rect> },
    GroupHeader { rect: Rect, text: &'static str },
    NavItem { rect: Rect, page: Page, selected: bool },
    ResultHeader { rect: Rect, page: Page },
    Result { rect: Rect, index: usize, label: String },
    NoResults(Rect),
    /// Title of a page of the welcome, with the logo on the first one.
    WelcomeHead { rect: Rect, step: u8 },
    WelcomeFoot { rect: Rect, step: u8 },
    /// Shortcut pages of the welcome: the dots and the arrows.
    Pager { rect: Rect, page: usize, pages: usize },
    PagerDot { rect: Rect, index: usize },
    PagerStep { rect: Rect, forward: bool },
    WelcomeButton { rect: Rect, forward: bool, last: bool },
    TopBar(Rect),
    /// Icon and name of the window, at the top of the sidebar.
    WindowTitle(Rect),
    CaptionButton { rect: Rect, kind: Caption },
    TopTitle { rect: Rect, alpha: f32 },
    PageTitle { rect: Rect, page: Page },
    CardTitle { rect: Rect, text: &'static str },
    Card(Rect),
    /// Area of the options that depend on an expander.
    Nested(Rect),
    Divider(Rect),
    Row { rect: Rect, key: RowKey, item: Item, enabled: bool },
    /// Button inside a maintenance row (or a block of the map).
    MaintButton { rect: Rect, action: Action, kind: ButtonKind },
    Position { rect: Rect, screen: Rect, pos: IslandPosition, enabled: bool },
    /// Something in a visual editor. `idle`: a tab that isn't the open one.
    Slot { rect: Rect, slot: Slot, shown: bool, idle: bool },
    SlotBadge { rect: Rect, slot: Slot },
}

impl El {
    /// Whether an element of the content is entirely above or below.
    fn outside(&self, top: f32, bottom: f32) -> bool {
        // Margin for what is drawn outside the rectangle (focus, highlight).
        const MARGIN: f32 = 12.0;
        let r = match self {
            // An editor also draws what is being dragged.
            El::Row { item: Item::Editor { .. }, .. } => return false,
            El::Card(r) | El::Nested(r) | El::Divider(r) => r,
            El::PageTitle { rect, .. }
            | El::CardTitle { rect, .. }
            | El::FilterBox { rect, .. }
            | El::Row { rect, .. }
            | El::MaintButton { rect, .. }
            | El::Position { rect, .. }
            | El::Slot { rect, .. }
            | El::SlotBadge { rect, .. } => rect,
            _ => return false,
        };
        r.bottom + MARGIN < top || r.top - MARGIN > bottom
    }

    /// Which control it is, its focus rectangle and its click area.
    fn hit(&self) -> Option<(Hit, Rect, Rect)> {
        match self {
            El::SearchBox { rect, .. } => Some((Hit::Search, *rect, *rect)),
            El::FilterBox { rect, .. } => Some((Hit::Filter, *rect, *rect)),
            // What is clipped below the search box doesn't respond.
            El::NavItem { rect: r, page, .. } => Some((Hit::Nav(*page), *r, rect(r.left, r.top.max(NAV_EDGE), r.right, r.bottom))),
            El::Result { rect, index, .. } => Some((Hit::Result(*index), *rect, *rect)),
            El::CaptionButton { rect, kind } => Some((Hit::Caption(*kind), *rect, *rect)),
            El::Row { rect, item, enabled: true, .. } => {
                let hit = match item {
                    Item::Toggle { field, .. } => Hit::Toggle(*field),
                    Item::Choice { choice, .. } => Hit::Open(*choice),
                    Item::Button { action, .. } => Hit::Command(*action),
                    Item::Hotkey { shortcut, .. } => Hit::Hotkey(*shortcut),
                    Item::Module { module, installed } => {
                        let button = release_rect(*rect);
                        return Some((Hit::Command(Action::Install(*module, !installed)), button, button));
                    }
                    Item::Pinned { id, .. } => {
                        let button = release_rect(*rect);
                        return Some((Hit::Command(Action::Unpin(Some(*id))), button, button));
                    }
                    Item::Slider { slider, .. } => {
                        let zone = slider_zone(*rect);
                        return Some((Hit::Slider(*slider), zone, zone));
                    }
                    Item::Maint(row) => {
                        let action = row.action()?;
                        Hit::Command(Action::Maint(action))
                    },
                    Item::Rule { index, .. } => Hit::Command(Action::ToggleRule(*index)),
                    Item::Snippet { index, .. } => Hit::Command(Action::EditSnippet(Some(*index))),
                    Item::Profile { index, on, .. } => Hit::Command(Action::SetProfile((!on).then_some(*index))),
                    Item::Preset { preset, .. } => Hit::Command(Action::UsePreset(*preset)),
                    Item::Expander { .. } => Hit::Expand,
                    Item::Feature { module, .. } => Hit::Feature(*module),
                    // With a wrong file there is nothing to turn on: it is opened to fix it.
                    Item::Function { index, row } => {
                        Hit::Command(Action::Function(if row.ok { FunctionAction::Toggle(*index) } else { FunctionAction::Edit(*index) }))
                    }
                    Item::Positions | Item::Logo | Item::Note(_) | Item::Editor { .. } => return None,
                };
                Some((hit, inflate(*rect, -2.0), *rect))
            }
            El::Position { rect, screen, pos, enabled: true } => Some((Hit::Position(*pos), *screen, *rect)),
            El::MaintButton { rect, action, .. } => Some((Hit::Command(*action), *rect, *rect)),
            El::Slot { rect, slot, .. } => Some((Hit::Slot(*slot), *rect, *rect)),
            El::SlotBadge { rect, slot } => Some((Hit::HideSlot(*slot), *rect, inflate(*rect, 2.0))),
            El::PagerDot { rect, index } => Some((Hit::KeysPage(*index), *rect, *rect)),
            El::PagerStep { rect, forward } => Some((Hit::KeysStep(*forward), *rect, *rect)),
            El::WelcomeButton { rect, forward, .. } => Some((Hit::Command(Action::WelcomeStep(*forward)), *rect, *rect)),
            _ => None,
        }
    }
}

/// State the layout needs (all in DIPs).
struct View<'a> {
    width: f32,
    height: f32,
    page: Page,
    scroll: f32,
    query: &'a str,
    maximized: bool,
    live: &'a Live,
    /// Scroll of the list of pages (if it doesn't fit).
    nav_scroll: f32,
    /// Emit the pages the list can't show too: the keyboard and screen readers have
    /// to be able to reach them all.
    whole_nav: bool,
    /// The welcome, if it is being shown.
    welcome: Option<Welcome>,
}

impl View<'_> {
    /// Width of the sidebar (the welcome has none).
    fn side(&self) -> f32 {
        if self.welcome.is_some() { 0.0 } else { SIDEBAR_W }
    }

    /// Where the content that scrolls ends.
    fn bottom(&self) -> f32 {
        if self.welcome.is_some() { self.height - WELCOME_FOOT } else { self.height }
    }

    fn content_x(&self) -> (f32, f32) {
        let left = SIDEBAR_W + PAD;
        let right = (self.width - PAD).min(left + MAX_CONTENT_W).max(left + 200.0);
        (left, right)
    }
}

/// The cards, one below another from `y`.
fn walk_cards(cfg: &Config, v: &View, cards: Vec<Card>, (x0, x1): (f32, f32), y: &mut f32, f: &mut dyn FnMut(El)) {
    for (c, card) in cards.into_iter().enumerate() {
        if let Some(title) = card.title {
            f(El::CardTitle { rect: rect(x0, *y, x1, *y + CARD_TITLE), text: title });
            *y += CARD_TITLE;
        }
        let card_top = *y;
        let indent_of = |r: usize| if card.expander && r > 0 { NESTED_INDENT } else { 0.0 };
        let heights: Vec<f32> = card.items.iter().enumerate().map(|(r, item)| item.height_in(x1 - x0 - indent_of(r), cfg)).collect();
        let h: f32 = heights.iter().sum();
        f(El::Card(rect(x0, card_top, x1, card_top + h)));
        if card.expander && card.items.len() > 1 {
            let head = heights[0];
            f(El::Nested(rect(x0, card_top + head, x1, card_top + h)));
        }
        for (r, item) in card.items.into_iter().enumerate() {
            let ih = heights[r];
            let indent = indent_of(r);
            let row = rect(x0 + indent, *y, x1, *y + ih);
            // Between the header and its indented area the change of background is enough.
            if r > 0 && !(card.expander && r == 1) {
                f(El::Divider(rect(x0 + 16.0 + indent, *y, x1 - 16.0, *y + 1.0)));
            }
            let enabled = match &item {
                Item::Toggle { field, .. } => field.enabled(cfg),
                Item::Choice { choice, .. } => choice.enabled(cfg),
                Item::Hotkey { shortcut, .. } => shortcut.active(cfg),
                Item::Positions => cfg.island.enabled,
                Item::Slider { slider, .. } => slider.enabled(cfg),
                Item::Rule { .. } => cfg.automations.enabled,
                Item::Function { .. } => cfg.functions.enabled,
                _ => true,
            };
            if let Item::Positions = item {
                let n = IslandPosition::ALL.len() as f32;
                let gap = 12.0;
                let w = ((x1 - x0 - 32.0) - gap * (n - 1.0)) / n;
                for (i, pos) in IslandPosition::ALL.into_iter().enumerate() {
                    let left = x0 + 16.0 + i as f32 * (w + gap);
                    let screen = rect(left, *y + 16.0, left + w, *y + 16.0 + 64.0);
                    f(El::Position { rect: rect(left, screen.top, left + w, screen.bottom + 30.0), screen, pos, enabled });
                }
            }
            // The row's buttons go after: they win over the row's click.
            let buttons: Vec<(Rect, Action, ButtonKind)> = match &item {
                Item::Maint(m) => m.buttons(row).into_iter().map(|(r, a, k)| (r, Action::Maint(a), k)).collect(),
                Item::Rule { index, ok, .. } => {
                    let cy = (row.top + row.bottom) / 2.0;
                    let at = |right: f32| rect(right - 32.0, cy - 16.0, right, cy + 16.0);
                    let mut list = vec![(at(row.right - 72.0), Action::DeleteRule(*index), ButtonKind::Icon { icon: glyph::DELETE, name: t!("Remove the rule") })];
                    if *ok {
                        list.push((at(row.right - 108.0), Action::AddRuleAction(*index), ButtonKind::Icon { icon: glyph::EDIT, name: t!("Change what it does") }));
                    }
                    list
                }
                Item::Snippet { index, .. } => {
                    let cy = (row.top + row.bottom) / 2.0;
                    let delete = rect(row.right - 52.0, cy - 16.0, row.right - 20.0, cy + 16.0);
                    vec![(delete, Action::DeleteSnippet(*index), ButtonKind::Icon { icon: glyph::DELETE, name: t!("Remove the abbreviation") })]
                }
                Item::Profile { index, .. } => {
                    let cy = (row.top + row.bottom) / 2.0;
                    let at = |right: f32| rect(right - 32.0, cy - 16.0, right, cy + 16.0);
                    vec![
                        (at(row.right - 72.0), Action::Profile(ProfileAction::Delete(*index)), ButtonKind::Icon { icon: glyph::DELETE, name: t!("Delete the profile") }),
                        (at(row.right - 108.0), Action::Profile(ProfileAction::Edit(*index)), ButtonKind::Icon { icon: glyph::EDIT, name: t!("Change what it does") }),
                    ]
                }
                Item::Function { index, row: function } => {
                    let cy = (row.top + row.bottom) / 2.0;
                    [
                        (FunctionAction::Delete(*index), glyph::DELETE, t!("Remove the function")),
                        (FunctionAction::Export(*index), glyph::SHARE, t!("Share the function")),
                        (FunctionAction::Edit(*index), glyph::EDIT, t!("Edit the function")),
                        (FunctionAction::Try(*index), glyph::PLAY, t!("Try the function")),
                    ]
                    .into_iter()
                    .filter(|(action, ..)| function.ok || !matches!(action, FunctionAction::Try(_)))
                    .enumerate()
                    .map(|(i, (action, icon, name))| {
                        let right = row.right - 72.0 - i as f32 * 36.0;
                        (rect(right - 32.0, cy - 16.0, right, cy + 16.0), Action::Function(action), ButtonKind::Icon { icon, name })
                    })
                    .collect()
                }
                _ => Vec::new(),
            };
            let stage = match &item {
                Item::Editor { kind, state } => Some((editor::stage(cfg, *kind, state, (row.left, row.right), row.top), *state)),
                _ => None,
            };
            f(El::Row { rect: row, key: RowKey { page: v.page, card: c, row: r }, item, enabled });
            if let Some((stage, state)) = stage {
                for placed in stage.slots {
                    let (slot, rect) = (placed.slot, placed.rect);
                    f(El::Slot { rect, slot, shown: placed.shown, idle: placed.shown && state.idle(cfg, slot) });
                    if placed.shown {
                        f(El::SlotBadge { rect: editor::badge(slot, rect), slot });
                    }
                }
            }
            for (rect, action, kind) in buttons {
                f(El::MaintButton { rect, action, kind });
            }
            *y += ih;
        }
        *y += if v.welcome.is_some() { WELCOME_GAP } else { CARD_GAP };
    }
}

/// Minimize, maximize and close. Returns where they start.
fn walk_caption(v: &View, f: &mut dyn FnMut(El)) -> f32 {
    let buttons = [Caption::Minimize, Caption::Maximize, Caption::Close];
    let caption_left = v.width - CAPTION_W * buttons.len() as f32;
    for (i, kind) in buttons.into_iter().enumerate() {
        let left = caption_left + i as f32 * CAPTION_W;
        f(El::CaptionButton { rect: rect(left, 0.0, left + CAPTION_W, CAPTION_H), kind });
    }
    caption_left
}

/// The clear button of a search box, if something is typed.
fn clear_rect(field: Rect, text: &str) -> Option<Rect> {
    (!text.is_empty()).then(|| rect(field.right - 32.0, field.top + 3.0, field.right - 4.0, field.bottom - 3.0))
}

/// Goes through the window emitting each element with its rectangle. Returns
/// the total height of the page's content (unscrolled), to limit the scroll.
fn walk(cfg: &Config, v: &View, f: &mut dyn FnMut(El)) -> f32 {
    if let Some(state) = &v.welcome {
        return walk_welcome(cfg, v, state, f);
    }
    // Page content (below the top bar, scrolled).
    let (x0, x1) = v.content_x();
    let top = TOP_BAR - v.scroll;
    let mut y = top + 4.0;
    let head = 45.0 + 19.0 * lines(Font::Label, v.page.description(), x1 - x0) as f32;
    f(El::PageTitle { rect: rect(x0, y, x1, y + head), page: v.page });
    y += head + 20.0;
    if v.page == Page::Features {
        let field = rect(x0, y, x1, y + SEARCH_H);
        f(El::FilterBox { rect: field, clear: clear_rect(field, &v.live.filter) });
        y += SEARCH_H + CARD_GAP;
    }
    walk_cards(cfg, v, v.page.cards(cfg, v.live), (x0, x1), &mut y, f);
    let content_h = y - top + PAD;

    // Top bar (above the content).
    f(El::TopBar(rect(SIDEBAR_W, 0.0, v.width, TOP_BAR)));
    let caption_left = walk_caption(v, f);
    // The small title appears when the large one leaves at the top.
    let alpha = ((v.scroll - 40.0) / 30.0).clamp(0.0, 1.0);
    f(El::TopTitle { rect: rect(SIDEBAR_W + PAD, 0.0, caption_left - 16.0, TOP_BAR), alpha });

    // Sidebar (on top of everything).
    f(El::Sidebar(rect(0.0, 0.0, SIDEBAR_W, v.height)));
    f(El::WindowTitle(rect(16.0, 0.0, SIDEBAR_W - 16.0, TITLE_H)));
    let field = rect(16.0, TITLE_H, SIDEBAR_W - 16.0, TITLE_H + SEARCH_H);
    f(El::SearchBox { rect: field, clear: clear_rect(field, v.query) });
    let mut y = field.bottom + 14.0;
    if v.query.trim().is_empty() {
        // Only what peeks out is emitted; `draw` clips what is left halfway.
        y -= v.nav_scroll;
        for (group, pages) in Page::GROUPS {
            let pages: Vec<Page> = pages.iter().copied().filter(|p| p.visible(cfg, v.live)).collect();
            if pages.is_empty() {
                continue;
            }
            if y + GROUP_HEADER > NAV_EDGE && y < v.height {
                f(El::GroupHeader { rect: rect(20.0, y, SIDEBAR_W - 16.0, y + GROUP_HEADER), text: kyse_core::i18n::tr(group) });
            }
            y += GROUP_HEADER;
            for page in pages {
                if v.whole_nav || (y + NAV_ITEM - 2.0 > NAV_EDGE && y < v.height) {
                    f(El::NavItem { rect: rect(8.0, y, SIDEBAR_W - 8.0, y + NAV_ITEM - 2.0), page, selected: page == v.page });
                }
                y += NAV_ITEM;
            }
            y += 6.0;
        }
    } else {
        let results = search(cfg, v.live, v.query);
        if results.is_empty() {
            f(El::NoResults(rect(20.0, y, SIDEBAR_W - 16.0, y + 60.0)));
        }
        let mut last_page = None;
        for (index, found) in results.into_iter().enumerate() {
            if y + RESULT_ITEM > v.height - 8.0 {
                break;
            }
            if last_page != Some(found.key.page) {
                f(El::ResultHeader { rect: rect(20.0, y, SIDEBAR_W - 16.0, y + GROUP_HEADER), page: found.key.page });
                y += GROUP_HEADER;
                last_page = Some(found.key.page);
            }
            f(El::Result { rect: rect(8.0, y, SIDEBAR_W - 8.0, y + RESULT_ITEM - 2.0), index, label: found.label });
            y += RESULT_ITEM;
        }
    }
    content_h
}

/// "Release" button of a pinned window.
fn caption_name(kind: Caption, maximized: bool) -> &'static str {
    match kind {
        Caption::Minimize => t!("Minimize"),
        Caption::Maximize if maximized => t!("Restore"),
        Caption::Maximize => t!("Maximize"),
        Caption::Close => t!("Close"),
    }
}

fn clash_msg(other: Shortcut) -> String {
    tf!("It's already the shortcut for “{}”", other.label())
}

/// Tries to register the combination for an instant: if it fails, another app
/// has it. (While choosing, Kyse has released its own, so they don't count.)
fn taken_by_other_app(mods: u8, vk: u16) -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
    };
    if cfg!(test) {
        return false;
    }
    let mut m = MOD_NOREPEAT;
    for (bit, flag) in [(shortcuts::CTRL, MOD_CONTROL), (shortcuts::ALT, MOD_ALT), (shortcuts::SHIFT, MOD_SHIFT), (shortcuts::WIN, MOD_WIN)] {
        if mods & bit != 0 {
            m = HOT_KEY_MODIFIERS(m.0 | flag.0);
        }
    }
    const PROBE_ID: i32 = 0xB0B0;
    unsafe {
        if RegisterHotKey(None, PROBE_ID, m, vk as u32).is_ok() {
            let _ = UnregisterHotKey(None, PROBE_ID);
            false
        } else {
            true
        }
    }
}

fn release_width() -> f32 {
    [t!("Remove"), t!("Install"), t!("Unpin")].into_iter().fold(88.0, |w, label| widgets::button_width(label, w))
}

fn release_rect(row: Rect) -> Rect {
    let cy = (row.top + row.bottom) / 2.0;
    rect(row.right - 16.0 - release_width(), cy - 16.0, row.right - 16.0, cy + 16.0)
}

/// Click area of a row's control (switch or drop-down), for the menu.
fn dropdown_rect(row: Rect) -> Rect {
    let cy = (row.top + row.bottom) / 2.0;
    rect(row.right - 16.0 - DROPDOWN_W, cy - 16.0, row.right - 16.0, cy + 16.0)
}

// ---------------------------------------------------------------------------

/// Keys the window understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Next,
    Previous,
    First,
    Last,
    Left,
    Right,
    Activate,
    Escape,
    Find,
    Back,
    Forward,
    /// Ctrl with the arrows: move what is focused in a visual editor.
    MoveBack,
    MoveForward,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct Menu {
    choice: Choice,
    /// Box of the drop-down button that opened it (in DIPs of the window).
    anchor: Rect,
    highlight: Option<usize>,
}

pub struct Settings {
    pub hwnd: HWND,
    surface: Surface,
    scale: f32,
    width: f32,
    height: f32,

    page: Page,
    back: Vec<Page>,
    forward: Vec<Page>,
    scroll: f32,
    scroll_target: f32,
    content_h: f32,

    query: String,
    searching: Option<Typing>,
    hover: Option<Hit>,
    focus: Option<Hit>,
    focus_visible: bool,
    menu: Option<Menu>,
    menu_alpha: f32,
    knobs: [f32; Field::ALL.len()],
    /// Those of the features and the presets, in the welcome.
    features: [f32; Module::ALL.len()],
    presets: [f32; Preset::ALL.len()],
    flash: Option<(RowKey, Instant)>,
    tracking: bool,
    /// Slider being dragged.
    sliding: Option<Slider>,
    /// What doesn't come from the config: pinned windows and maintenance.
    live: Live,
    /// Maintenance page just opened (the app has to measure it).
    opened: Option<MaintPage>,
    /// The list of pages, scrolled when it doesn't fit in the window.
    nav_scroll: f32,
    /// The page changed: the list of pages has to show it.
    follow_page: bool,
    /// Where the mouse is (to know what the wheel scrolls).
    cursor_x: f32,
    /// Shortcut waiting for its new combination, and why it rejected the last one.
    capture: Option<Shortcut>,
    capture_msg: Option<String>,
    /// Shortcuts that couldn't be registered because another app uses them.
    conflicts: Vec<Shortcut>,
    /// Windows text size: zoom of the whole window.
    zoom: f32,
    /// Tooltips of the controls that only have an icon.
    tips: Option<crate::tooltip::Tooltips>,
    /// Snapshot of the controls for UI Automation (Narrator) and, in parallel, what
    /// each one answers to.
    acc: crate::uia::Shared,
    acc_targets: Vec<AccTarget>,
    uia_root: Option<windows::Win32::UI::Accessibility::IRawElementProviderSimple>,

    pub visible: bool,
    dirty: bool,
    /// The welcome, if it is being shown.
    welcome: Option<Welcome>,
    was_animating: bool,
}

impl Settings {
    pub fn new(hwnd: HWND, cfg: &Config) -> Result<Self> {
        let mut knobs = [0.0; Field::ALL.len()];
        for (knob, field) in knobs.iter_mut().zip(Field::ALL) {
            *knob = if field.get(cfg) { 1.0 } else { 0.0 };
        }
        Ok(Self {
            hwnd,
            surface: Surface::new(1, 1)?,
            scale: 1.0,
            width: DEFAULT_SIZE.0,
            height: DEFAULT_SIZE.1,
            page: Page::General,
            back: Vec::new(),
            forward: Vec::new(),
            scroll: 0.0,
            scroll_target: 0.0,
            content_h: 0.0,
            query: String::new(),
            searching: None,
            hover: None,
            focus: None,
            focus_visible: false,
            menu: None,
            menu_alpha: 0.0,
            knobs,
            features: Module::ALL.map(|m| if cfg.installed(m) { 1.0 } else { 0.0 }),
            presets: [0.0; Preset::ALL.len()],
            flash: None,
            tracking: false,
            sliding: None,
            live: Live::default(),
            opened: None,
            nav_scroll: 0.0,
            follow_page: false,
            welcome: None,
            cursor_x: 0.0,
            capture: None,
            capture_msg: None,
            conflicts: Vec::new(),
            zoom: 1.0,
            tips: if hwnd.is_invalid() { None } else { crate::tooltip::Tooltips::new(hwnd) },
            acc: std::sync::Arc::new(std::sync::Mutex::new(crate::uia::Tree { hwnd: hwnd.0 as isize, ..Default::default() })),
            acc_targets: Vec::new(),
            uia_root: None,
            visible: false,
            dirty: true,
            was_animating: false,
        })
    }

    /// The client area changed size (in pixels).
    pub fn resize(&mut self, width_px: i32, height_px: i32, scale: f32) {
        let (w, h) = (width_px.max(1), height_px.max(1));
        if self.surface.width != w || self.surface.height != h {
            match Surface::new(w, h) {
                Ok(surface) => self.surface = surface,
                Err(err) => tracing::warn!("couldn't resize Settings: {err:#}"),
            }
        }
        // The Windows text size enlarges everything: that way nothing is cut.
        self.zoom = if self.hwnd.is_invalid() { 1.0 } else { crate::theme::text_scale() };
        self.scale = scale * self.zoom;
        self.width = w as f32 / self.scale;
        self.height = h as f32 / self.scale;
        self.menu = None;
        self.dirty = true;
    }

    pub fn mark_dirty(&mut self) {
        self.dirty = true;
    }

    /// Hidden window: lets go of the bitmap (when it is opened again, `resize`
    /// creates it anew).
    pub fn release_surface(&mut self) {
        if let Ok(surface) = Surface::new(1, 1) {
            self.surface = surface;
        }
    }

    /// When the window is opened again: same page, but without the previous search.
    pub fn reopen(&mut self) {
        self.query.clear();
        self.live.filter.clear();
        self.searching = None;
        self.menu = None;
        self.focus = None;
        self.dirty = true;
    }

    pub fn set_pinned(&mut self, pinned: Vec<PinnedWindow>) {
        if pinned != self.live.pinned {
            self.live.pinned = pinned;
            self.menu = None;
            self.dirty = true;
        }
    }

    pub fn set_functions(&mut self, functions: Vec<FunctionRow>) {
        if functions != self.live.functions {
            self.live.functions = functions;
            self.dirty = true;
        }
    }

    pub fn set_update(&mut self, state: UpdateState) {
        if state != self.live.update {
            self.live.update = state;
            self.dirty = true;
        }
    }

    pub fn set_maint(&mut self, maint: MaintView) {
        if maint != self.live.maint {
            self.live.maint = maint;
            self.dirty = true;
        }
    }

    pub fn start_welcome(&mut self) {
        self.welcome = Some(Welcome::new());
        self.query.clear();
        self.live.filter.clear();
        self.searching = None;
        self.turn_page();
    }

    pub fn welcoming(&self) -> bool {
        self.welcome.is_some()
    }

    /// Next or previous page; `true` if it finished.
    pub fn welcome_step(&mut self, forward: bool) -> bool {
        let Some(old) = self.welcome else { return false };
        let step = if forward { old.step + 1 } else { old.step.saturating_sub(1) };
        if step >= WELCOME_STEPS {
            return true;
        }
        if step == old.step {
            return false;
        }
        let from = (if forward { 36.0 } else { -36.0 }, 0.0);
        self.welcome = Some(Welcome { step, from, progress: old.progress, ..Welcome::new() });
        self.turn_page();
        false
    }

    /// Expand or collapse the list of features.
    fn toggle_manual(&mut self, cfg: &Config) {
        let Some(state) = &mut self.welcome else { return };
        state.manual = !state.manual;
        if !state.manual {
            self.scroll_target = 0.0;
            return;
        }
        // The list ends up below the footer: it is scrolled up so it can be seen.
        let mut top = TOP_BAR;
        let content_h = walk(cfg, &self.view(), &mut |el| {
            if let El::Row { rect, item: Item::Expander { .. }, .. } = el {
                top = rect.top;
            }
        });
        self.content_h = content_h;
        self.scroll_target = (self.scroll + top - TOP_BAR - 12.0).clamp(0.0, self.max_scroll());
    }

    /// Another page of shortcuts; after the last comes the first.
    fn keys_page(&mut self, cfg: &Config, page: impl Fn(usize, usize) -> usize) {
        let pages = welcome_shortcuts(cfg).len();
        if let Some(state) = &mut self.welcome {
            state.keys = page(state.keys.min(pages - 1), pages);
        }
    }

    pub fn end_welcome(&mut self) {
        self.welcome = None;
        self.turn_page();
    }

    fn turn_page(&mut self) {
        self.cancel_capture();
        self.scroll = 0.0;
        self.scroll_target = 0.0;
        self.menu = None;
        self.hover = None;
        // With the keyboard, Enter keeps turning pages.
        self.focus = self.welcome.map(|_| Hit::Command(Action::WelcomeStep(true)));
        self.dirty = true;
    }

    /// The maintenance page just opened, once.
    pub fn take_opened(&mut self) -> Option<MaintPage> {
        self.opened.take()
    }

    fn view(&self) -> View<'_> {
        View {
            width: self.width,
            height: self.height,
            page: self.page,
            scroll: self.scroll,
            query: &self.query,
            maximized: !self.hwnd.is_invalid() && unsafe { windows::Win32::UI::WindowsAndMessaging::IsZoomed(self.hwnd).as_bool() },
            live: &self.live,
            nav_scroll: self.nav_scroll,
            whole_nav: false,
            welcome: self.welcome,
        }
    }

    fn max_scroll(&self) -> f32 {
        (self.content_h - (self.height - TOP_BAR)).max(0.0)
    }

    pub fn tick(&mut self, dt: f32, cfg: &Config) -> Option<u32> {
        if !self.visible {
            return None;
        }
        let mut moving = approach(&mut self.scroll, self.scroll_target, dt, 18.0);
        for (knob, field) in self.knobs.iter_mut().zip(Field::ALL) {
            moving |= approach(knob, if field.get(cfg) { 1.0 } else { 0.0 }, dt, 20.0);
        }
        if let Some(state) = &mut self.welcome {
            moving |= state.tick(dt);
            for (knob, module) in self.features.iter_mut().zip(Module::ALL) {
                moving |= approach(knob, if cfg.installed(module) { 1.0 } else { 0.0 }, dt, 20.0);
            }
            let current = cfg.preset();
            for (knob, preset) in self.presets.iter_mut().zip(Preset::ALL) {
                moving |= approach(knob, if current == Some(preset) { 1.0 } else { 0.0 }, dt, 16.0);
            }
        }
        moving |= approach(&mut self.menu_alpha, if self.menu.is_some() { 1.0 } else { 0.0 }, dt, 24.0);
        if let Some((_, start)) = self.flash {
            if start.elapsed().as_secs_f32() < FLASH_SECS {
                moving = true;
            } else {
                self.flash = None;
                self.dirty = true;
            }
        }
        moving.then_some(16)
    }

    pub fn render_if_needed(&mut self, gfx: &mut Gfx, interval: Option<u32>, cfg: &Config, pal: &Palette) {
        if self.visible && (interval.is_some() || self.was_animating || self.dirty) {
            self.render(gfx, cfg, pal);
            self.present();
            // They go through the whole page: only when it is still (the last frame of an
            // animation counts too), not at each refresh.
            if interval.is_none() {
                self.update_tooltips(cfg);
                self.update_accessibility(cfg);
            }
        }
        self.was_animating = interval.is_some();
        self.dirty = false;
    }

    /// The window buttons and clearing the search only have an icon.
    fn update_tooltips(&mut self, cfg: &Config) {
        const CLEAR: usize = 3;
        const CLEAR_FILTER: usize = 4;
        /// The editors' tabs only have an icon.
        const TABS: usize = 40;
        let (mut buttons, mut clear, mut clear_filter, mut tabs) = (Vec::new(), None, None, Vec::new());
        let view = self.view();
        let maximized = view.maximized;
        walk(cfg, &view, &mut |el| match el {
            El::CaptionButton { rect, kind } => buttons.push((rect, kind)),
            El::SearchBox { clear: c, .. } => clear = c,
            El::FilterBox { clear: c, .. } => clear_filter = c.filter(|c| c.top > TOP_BAR),
            El::Slot { rect, slot: slot @ (Slot::Tab(_) | Slot::Page(_)), shown: true, .. } if rect.top > TOP_BAR => {
                tabs.push((rect, editor::name(cfg, slot)));
            }
            _ => {}
        });
        let scale = self.scale;
        let Some(tips) = &mut self.tips else { return };
        for (i, (r, kind)) in buttons.into_iter().enumerate() {
            tips.set(10 + i, Some((crate::tooltip::px(r, scale), caption_name(kind, maximized))));
        }
        for i in 0..8 {
            tips.set(TABS + i, tabs.get(i).map(|(r, name)| (crate::tooltip::px(*r, scale), name.as_str())));
        }
        for (id, r) in [(CLEAR, clear), (CLEAR_FILTER, clear_filter)] {
            tips.set(id, r.map(|r| (crate::tooltip::px(r, scale), t!("Clear search (Esc)"))));
        }
    }

    /// What is under the pointer, for `WM_NCHITTEST` (in pixels of the window):
    /// borders to resize, the title bar to drag or `None` if it is a control.
    pub fn frame_hit(&self, px: f32, py: f32, cfg: &Config) -> Option<u32> {
        const HTCAPTION: u32 = 2;
        const HTLEFT: u32 = 10;
        const HTRIGHT: u32 = 11;
        const HTTOP: u32 = 12;
        const HTTOPLEFT: u32 = 13;
        const HTTOPRIGHT: u32 = 14;
        const HTBOTTOM: u32 = 15;
        const HTBOTTOMLEFT: u32 = 16;
        const HTBOTTOMRIGHT: u32 = 17;
        let (x, y) = (px / self.scale, py / self.scale);
        if !self.view().maximized {
            let b = 6.0;
            let (left, right) = (x < b, x > self.width - b);
            let (top, bottom) = (y < b, y > self.height - b);
            match (left, right, top, bottom) {
                (true, _, true, _) => return Some(HTTOPLEFT),
                (_, true, true, _) => return Some(HTTOPRIGHT),
                (true, _, _, true) => return Some(HTBOTTOMLEFT),
                (_, true, _, true) => return Some(HTBOTTOMRIGHT),
                (true, ..) => return Some(HTLEFT),
                (_, true, ..) => return Some(HTRIGHT),
                (_, _, true, _) if self.hit_test(cfg, x, y).is_none() => return Some(HTTOP),
                (_, _, _, true) => return Some(HTBOTTOM),
                _ => {}
            }
        }
        let in_title = if x < self.view().side() { y < TITLE_H } else { y < TOP_BAR };
        (in_title && self.menu.is_none() && self.hit_test(cfg, x, y).is_none()).then_some(HTCAPTION)
    }

    /// The window's UIA provider (for `WM_GETOBJECT`).
    pub fn uia_root(&mut self) -> windows::Win32::UI::Accessibility::IRawElementProviderSimple {
        self.uia_root.get_or_insert_with(|| crate::uia::root_provider(&self.acc)).clone()
    }

    /// Rebuilds the snapshot of controls that screen readers read and reports the
    /// changes of focus and of the switches.
    fn update_accessibility(&mut self, cfg: &Config) {
        use crate::uia::{Node, Role};
        let scale = self.scale;
        let view = View { whole_nav: true, ..self.view() };
        let (height, menu, focus, query) = (self.height, self.menu, self.focus, self.query.clone());
        let mut nodes = Vec::new();
        let mut targets = Vec::new();
        let mut push = |nodes: &mut Vec<Node>, name: String, help: &str, role: Role, r: Rect, enabled: bool, target: Option<AccTarget>| {
            let offscreen = match role {
                Role::ListItem { .. } if r.left < view.side() => r.bottom <= NAV_EDGE || r.top >= height,
                _ => r.left >= view.side() && (r.bottom <= TOP_BAR || r.top >= height),
            };
            nodes.push(Node {
                name,
                help: help.to_string(),
                role,
                rect: crate::tooltip::px(r, scale),
                enabled,
                offscreen,
            });
            targets.push(target.unwrap_or(AccTarget::None));
        };
        walk(cfg, &view, &mut |el| {
            let hit = el.hit().map(|(h, _, zone)| (h, zone));
            let target = hit.map(|(h, _)| AccTarget::Hit(h));
            match &el {
                El::SearchBox { rect, clear } => {
                    push(&mut nodes, t!("Search settings").into(), "", Role::Edit(query.clone()), *rect, true, Some(AccTarget::Hit(Hit::Search)));
                    if let Some(c) = clear {
                        push(&mut nodes, t!("Clear search").into(), "", Role::Button, *c, true, Some(AccTarget::Hit(Hit::Clear)));
                    }
                }
                El::FilterBox { rect, clear } => {
                    push(&mut nodes, t!("Search features").into(), t!("Also by similar words"), Role::Edit(view.live.filter.clone()), *rect, true, target);
                    if let Some(c) = clear {
                        push(&mut nodes, t!("Clear search").into(), "", Role::Button, *c, true, Some(AccTarget::Hit(Hit::ClearFilter)));
                    }
                }
                El::NavItem { rect, page, selected } => {
                    push(&mut nodes, page.title().into(), page.description(), Role::ListItem { selected: *selected }, *rect, true, target);
                }
                El::Result { rect, label, .. } => {
                    push(&mut nodes, label.clone(), "", Role::ListItem { selected: false }, *rect, true, target);
                }
                El::NoResults(r) => {
                    push(&mut nodes, tf!("Nothing matches “{}”", query.trim()), "", Role::Text, *r, true, None);
                }
                El::CaptionButton { rect, kind } => {
                    push(&mut nodes, caption_name(*kind, view.maximized).into(), "", Role::Button, *rect, true, target);
                }
                El::WelcomeHead { rect, step } => {
                    let (title, text) = welcome_text(*step);
                    push(&mut nodes, title.into(), text, Role::Heading, *rect, true, None);
                }
                El::WelcomeFoot { rect, step } => {
                    push(&mut nodes, tf!("{} of {}", step + 1, WELCOME_STEPS), "", Role::Text, *rect, true, None);
                }
                El::Pager { rect, page, pages } => {
                    push(&mut nodes, tf!("Page {} of {}", page + 1, pages), "", Role::Text, *rect, true, None);
                }
                El::PagerStep { rect, forward } => {
                    let name = if *forward { t!("Next shortcuts") } else { t!("Previous shortcuts") };
                    push(&mut nodes, name.into(), "", Role::Button, *rect, true, target);
                }
                El::WelcomeButton { rect, forward, last } => {
                    let name = match (forward, last) {
                        (false, _) => t!("Back"),
                        (true, false) => t!("Next"),
                        (true, true) => t!("Get started"),
                    };
                    push(&mut nodes, name.into(), "", Role::Button, *rect, true, target);
                }
                El::PageTitle { rect, page } => {
                    push(&mut nodes, page.title().into(), page.description(), Role::Heading, *rect, true, None);
                }
                El::CardTitle { rect, text } => push(&mut nodes, text.to_string(), "", Role::Heading, *rect, true, None),
                El::Row { rect, item, enabled, .. } => {
                    let zone = hit.map(|(_, z)| z).unwrap_or(*rect);
                    match item {
                        Item::Toggle { field, label, sub, .. } => {
                            let help = sub.clone().unwrap_or_default();
                            push(&mut nodes, label.to_string(), &help, Role::Toggle(field.get(cfg)), zone, *enabled, target);
                        }
                        Item::Choice { choice, sub, .. } => {
                            let expanded = menu.is_some_and(|m| m.choice == *choice);
                            let role = Role::Combo { value: choice.value(cfg), expanded };
                            push(&mut nodes, choice.label().into(), sub.unwrap_or(""), role, zone, *enabled, target);
                        }
                        Item::Button { label, sub, .. } => {
                            push(&mut nodes, label.to_string(), sub, Role::Button, zone, true, target);
                        }
                        Item::Pinned { app, title, .. } => {
                            push(&mut nodes, tf!("Unpin {app}"), title, Role::Button, zone, true, target);
                        }
                        Item::Module { module, installed } => {
                            let name = format!("{} {}", if *installed { t!("Remove") } else { t!("Install") }, module.label());
                            push(&mut nodes, name, module.description(), Role::Button, zone, true, target);
                        }
                        Item::Slider { slider, .. } => {
                            // The closest thing there is: it announces the value; ← → change it.
                            let role = Role::Combo { value: slider.format(slider.get(cfg)), expanded: false };
                            push(&mut nodes, slider.label().into(), t!("Use the left and right arrows"), role, zone, *enabled, target);
                        }
                        Item::Hotkey { shortcut, .. } => {
                            let name = format!("{}: {}", shortcut.label(), pretty_hotkey(shortcut.get(cfg)));
                            push(&mut nodes, name, t!("Press Enter and then the new combination"), Role::Button, zone, *enabled, target);
                        }
                        Item::Logo => push(&mut nodes, tf!("{APP_NAME}, version {APP_VERSION}"), "", Role::Text, *rect, true, None),
                        Item::Note(text) => push(&mut nodes, text.clone(), "", Role::Text, *rect, true, None),
                        Item::Maint(row) => {
                            let (name, help) = row.access();
                            let role = if row.action().is_some() { Role::Button } else { Role::Text };
                            push(&mut nodes, name, &help, role, zone, true, target);
                        }
                        Item::Rule { index, text, sub, .. } => {
                            let on = cfg.automations.rules.get(*index).is_some_and(|rule| rule.enabled);
                            push(&mut nodes, text.clone(), sub, Role::Toggle(on), zone, *enabled, target);
                        }
                        Item::Snippet { trigger, text, .. } => push(&mut nodes, trigger.clone(), text, Role::Button, zone, true, target),
                        Item::Profile { name, sub, on, .. } => push(&mut nodes, name.clone(), sub, Role::Toggle(*on), zone, true, target),
                        Item::Preset { preset, on } => {
                            push(&mut nodes, preset.label().to_string(), preset.description(), Role::Radio { selected: *on }, zone, true, target);
                        }
                        Item::Expander { label, sub, open } => push(&mut nodes, label.to_string(), sub, Role::Toggle(*open), zone, true, target),
                        Item::Feature { module, on } => {
                            push(&mut nodes, module.label().into(), module.description(), Role::Toggle(*on), zone, true, target);
                        }
                        Item::Function { row, .. } => {
                            let role = if row.ok { Role::Toggle(row.on) } else { Role::Button };
                            push(&mut nodes, row.name.clone(), &row.sub, role, zone, *enabled, target);
                        }
                        Item::Positions | Item::Editor { .. } => {}
                    }
                }
                El::Slot { rect, slot, shown, .. } => {
                    let help = t!("Space hides or shows it; Ctrl with the arrows moves it");
                    push(&mut nodes, editor::name(cfg, *slot), help, Role::Toggle(*shown), *rect, true, target);
                }
                El::MaintButton { rect, kind, .. } => {
                    let name = match kind {
                        ButtonKind::Text { label, .. } => label.to_string(),
                        ButtonKind::Icon { name, .. } => name.to_string(),
                        ButtonKind::Tile { name } => name.clone(),
                    };
                    push(&mut nodes, name, "", Role::Button, *rect, true, target);
                }
                El::Position { rect, pos, enabled, .. } => {
                    let role = Role::Radio { selected: cfg.island.position == *pos };
                    push(&mut nodes, pos.label().into(), t!("Island position"), role, *rect, *enabled, target);
                }
                _ => {}
            }
        });
        // The open menu goes last: it is on top of everything.
        let mut menu_focus = None;
        if let Some(menu) = menu {
            let (_, rows) = menu_layout(&menu, cfg, height);
            let selected = menu.choice.selected(cfg);
            for (i, (r, label)) in rows.iter().zip(menu.choice.options(cfg)).enumerate() {
                if menu.highlight == Some(i) {
                    menu_focus = Some(nodes.len());
                }
                push(&mut nodes, label, "", Role::ListItem { selected: i == selected }, *r, true, Some(AccTarget::Option(i)));
            }
        }
        let focus_index = menu_focus.or_else(|| focus.and_then(|f| targets.iter().position(|t| *t == AccTarget::Hit(f))));

        let (old_focus, toggled) = {
            let mut tree = self.acc.lock().unwrap_or_else(|e| e.into_inner());
            let toggled = focus_index.and_then(|i| match (tree.nodes.get(i), nodes.get(i)) {
                (Some(old), Some(new)) if old.name == new.name => match (&old.role, &new.role) {
                    (Role::Toggle(a), Role::Toggle(b)) if a != b => Some((i, *b)),
                    _ => None,
                },
                _ => None,
            });
            let old_focus = tree.focus;
            tree.nodes = nodes;
            tree.focus = focus_index;
            (old_focus, toggled)
        };
        self.acc_targets = targets;
        let foreground = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow() } == self.hwnd;
        if foreground && focus_index != old_focus {
            if let Some(i) = focus_index {
                crate::uia::raise_focus(&self.acc, i);
            }
        }
        if let Some((i, on)) = toggled {
            crate::uia::raise_toggled(&self.acc, i, on);
        }
    }

    /// What a screen reader asks for on control `index` of the snapshot.
    pub fn on_uia(&mut self, index: usize, kind: isize, cfg: &Config) -> Option<Action> {
        let target = *self.acc_targets.get(index)?;
        self.dirty = true;
        match (target, kind) {
            (AccTarget::Hit(hit), crate::uia::FOCUS) => {
                self.focus = Some(hit);
                self.focus_visible = true;
                self.follow_slot(cfg);
                self.scroll_into_view(cfg);
                None
            }
            (_, crate::uia::COLLAPSE) => {
                self.menu = None;
                None
            }
            (AccTarget::Hit(hit), _) => {
                self.focus = Some(hit);
                self.activate(hit, cfg)
            }
            (AccTarget::Option(i), _) => {
                let menu = self.menu.take()?;
                Some(Action::Choose(menu.choice, i))
            }
            (AccTarget::None, _) => None,
        }
    }

    /// Copies again the last thing drawn (WM_PAINT).
    pub fn paint(&self, hdc: windows::Win32::Graphics::Gdi::HDC) {
        self.surface.blit(hdc);
    }

    fn present(&self) {
        use windows::Win32::Graphics::Gdi::{GetDC, ReleaseDC};
        unsafe {
            let hdc = GetDC(self.hwnd);
            self.surface.blit(hdc);
            ReleaseDC(self.hwnd, hdc);
        }
    }

    fn render(&mut self, gfx: &mut Gfx, cfg: &Config, pal: &Palette) {
        // If all the features of this page were removed, go to the features page.
        if !self.page.visible(cfg, &self.live) {
            self.page = Page::Features;
            self.scroll = 0.0;
            self.scroll_target = 0.0;
        }
        // If the window grew, the list of pages doesn't stay scrolled too far.
        let nav_max = (NAV_TOP + nav_height(cfg, &self.live) + 8.0 - self.height).max(0.0);
        self.nav_scroll = self.nav_scroll.min(nav_max);
        // When a page is reached through the search or the history, make it visible in
        // the list.
        if std::mem::take(&mut self.follow_page) {
            self.show_in_nav(self.page, cfg);
        }
        let flash = self.flash.map(|(key, start)| (key, 1.0 - (start.elapsed().as_secs_f32() / FLASH_SECS).min(1.0)));
        let ui = Ui {
            knobs: self.knobs,
            features: self.features,
            presets: self.welcome.map(|_| self.presets),
            hover: if self.menu.is_some() { None } else { self.hover },
            focus: if self.focus_visible && self.menu.is_none() { self.focus } else { None },
            searching: self.searching,
            query: self.query.clone(),
            flash,
            menu: self.menu.map(|m| (m, self.menu_alpha)),
            menu_keyboard: self.focus_visible,
            capture: self.capture.map(|s| (s, self.capture_msg.clone())),
            conflicts: self.conflicts.clone(),
        };
        let mut content_h = 0.0;
        let view = self.view();
        if let Err(err) = gfx.frame_zoomed(&self.surface, self.zoom, |p| content_h = draw(p, cfg, pal, &ui, &view)) {
            tracing::warn!("couldn't draw Settings: {err:#}");
        }
        self.content_h = content_h;
        // If the page shrank (another tab, a taller window), don't leave a gap.
        let max = self.max_scroll();
        if self.scroll_target > max {
            self.scroll_target = max;
        }
    }

    // --- navigation

    /// Opens the Dock's page (from its context menu).
    pub fn open_dock_page(&mut self) {
        self.go(Page::Dock);
    }

    /// The menu bar's settings (from its context menu).
    pub fn open_menu_bar_page(&mut self) {
        self.go(Page::Bar);
    }

    pub fn open_duplicates_page(&mut self) {
        self.go(Page::Duplicates);
    }

    fn go(&mut self, page: Page) {
        if page != Page::Features {
            self.live.filter.clear();
        }
        if page != self.page {
            self.back.push(self.page);
            self.forward.clear();
            self.show_page(page);
        }
    }

    fn show_page(&mut self, page: Page) {
        self.opened = match page {
            Page::Clean => Some(MaintPage::Clean),
            Page::Disk => Some(MaintPage::Disk),
            Page::Performance => Some(MaintPage::Performance),
            Page::Updates => Some(MaintPage::Updates),
            Page::Duplicates => Some(MaintPage::Duplicates),
            Page::Health => Some(MaintPage::Health),
            Page::Uninstall => Some(MaintPage::Uninstall),
            _ => None,
        };
        self.page = page;
        self.follow_page = true;
        self.scroll = 0.0;
        self.scroll_target = 0.0;
        self.menu = None;
        self.flash = None;
        self.dirty = true;
    }

    fn history(&mut self, back: bool) {
        let (from, to) = if back { (&mut self.back, &mut self.forward) } else { (&mut self.forward, &mut self.back) };
        if let Some(page) = from.pop() {
            to.push(self.page);
            self.show_page(page);
        }
    }

    /// Opens a result's page, scrolls to the row and highlights it.
    fn reveal(&mut self, key: RowKey, cfg: &Config) {
        self.live.filter.clear();
        self.go(key.page);
        // Lay out without scrolling to know where the row falls.
        let view = View { scroll: 0.0, ..self.view() };
        let mut row_top = None;
        self.content_h = walk(cfg, &view, &mut |el| {
            if let El::Row { rect, key: k, .. } = el {
                if k == key {
                    row_top = Some(rect.top);
                }
            }
        });
        if let Some(top) = row_top {
            self.scroll_target = (top - TOP_BAR - 96.0).clamp(0.0, self.max_scroll());
        }
        self.flash = Some((key, Instant::now()));
        self.dirty = true;
    }

    /// Scrolls the list of pages just enough for that one to be seen whole.
    fn show_in_nav(&mut self, page: Page, cfg: &Config) {
        if self.welcome.is_some() || !self.query.trim().is_empty() {
            return;
        }
        let Some(top) = nav_offset(cfg, &self.live, page) else { return };
        // The first one of each group is shown with its title.
        let above = (top - GROUP_HEADER).max(0.0);
        let below = top + NAV_ITEM + 8.0 - (self.height - NAV_TOP);
        if self.nav_scroll > above {
            self.nav_scroll = above;
        } else if self.nav_scroll < below {
            self.nav_scroll = below;
        }
    }

    /// Scrolls just enough for the focused control to be seen whole.
    fn scroll_into_view(&mut self, cfg: &Config) {
        let Some(focus) = self.focus else { return };
        if let Hit::Nav(page) = focus {
            self.show_in_nav(page, cfg);
            return;
        }
        let view = self.view();
        let mut target = None;
        walk(cfg, &view, &mut |el| {
            if let (Some((hit, r, _)), El::FilterBox { .. } | El::Row { .. } | El::Position { .. } | El::MaintButton { .. } | El::Slot { .. } | El::PagerStep { .. }) = (el.hit(), &el) {
                if hit == focus {
                    target = Some(r);
                }
            }
        });
        if let Some(r) = target {
            let (top, bottom) = (TOP_BAR + 12.0, view.bottom() - 12.0);
            if r.top < top {
                self.scroll_target = (self.scroll - (top - r.top)).max(0.0);
            } else if r.bottom > bottom {
                self.scroll_target = (self.scroll + (r.bottom - bottom)).min(self.max_scroll());
            }
        }
    }

    fn hit_test(&self, cfg: &Config, x: f32, y: f32) -> Option<Hit> {
        let mut found = None;
        let view = self.view();
        walk(cfg, &view, &mut |el| {
            if let Some((hit, _, zone)) = el.hit() {
                // Scrolled content doesn't respond below the top bar.
                let content = matches!(
                    el,
                    El::FilterBox { .. } | El::Row { .. } | El::Position { .. } | El::MaintButton { .. } | El::Slot { .. } | El::SlotBadge { .. } | El::PagerDot { .. } | El::PagerStep { .. }
                );
                if contains(&zone, x, y) && !(content && (y < TOP_BAR || x < view.side() || (view.welcome.is_some() && y >= view.bottom()))) {
                    found = Some(hit);
                }
            }
            if let El::SearchBox { clear: Some(c), .. } = el {
                if contains(&c, x, y) {
                    found = Some(Hit::Clear);
                }
            }
            if let El::FilterBox { clear: Some(c), .. } = el {
                if contains(&c, x, y) && y >= TOP_BAR {
                    found = Some(Hit::ClearFilter);
                }
            }
        });
        found
    }

    /// Controls in focus order: sidebar, history and content.
    fn focus_order(&self, cfg: &Config) -> Vec<Hit> {
        let mut order = Vec::new();
        let mut sidebar = Vec::new();
        let mut top = Vec::new();
        let view = View { whole_nav: true, ..self.view() };
        walk(cfg, &view, &mut |el| match (el.hit(), &el) {
            (Some((Hit::Position(pos), ..)), _) if pos != cfg.island.position => {}
            (_, El::Slot { idle: true, .. } | El::SlotBadge { .. } | El::PagerDot { .. }) => {}
            (Some((hit, ..)), El::SearchBox { .. } | El::NavItem { .. } | El::Result { .. }) => sidebar.push(hit),
            (Some((hit, ..)), El::CaptionButton { .. }) => top.push(hit),
            (Some((hit, ..)), _) => order.push(hit),
            (None, _) => {}
        });
        sidebar.into_iter().chain(top).chain(order).collect()
    }

    // --- input

    pub fn hovering_link(&self) -> bool {
        self.hover.is_some_and(|h| !matches!(h, Hit::Search | Hit::Filter)) || self.menu.is_some_and(|m| m.highlight.is_some())
    }

    pub fn over_search(&self) -> bool {
        matches!(self.hover, Some(Hit::Search | Hit::Filter))
    }

    pub fn on_mouse_move(&mut self, px: f32, py: f32, cfg: &Config) {
        if !self.tracking {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
            self.tracking = true;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        self.cursor_x = x;
        if let Some(drag) = &mut self.live.editor.drag {
            drag.at = (x, y);
            drag.moving |= (x - drag.from.0).hypot(y - drag.from.1) > 5.0;
            if drag.moving {
                // Near an edge, the page follows along.
                let push = if y > self.height - 48.0 { 28.0 } else if y < TOP_BAR + 36.0 { -28.0 } else { 0.0 };
                self.scroll_target = (self.scroll_target + push).clamp(0.0, self.max_scroll());
                self.hover = None;
                self.dirty = true;
            }
            return;
        }
        if let Some(menu) = &mut self.menu {
            let (_, rows) = menu_layout(menu, cfg, self.height);
            let over = rows.iter().position(|r| contains(r, x, y));
            if over.is_some() && over != menu.highlight {
                menu.highlight = over;
                self.focus_visible = false;
                self.dirty = true;
            }
            return;
        }
        let hover = self.hit_test(cfg, x, y);
        if hover != self.hover {
            self.hover = hover;
            self.dirty = true;
        }
    }

    /// Left button down: on a slider it starts dragging it.
    pub fn on_press(&mut self, px: f32, py: f32, cfg: &Config) -> Option<Action> {
        if self.menu.is_some() {
            return None;
        }
        let (x, y) = (px / self.scale, py / self.scale);
        let slider = match self.hit_test(cfg, x, y) {
            Some(Hit::Slider(slider)) => slider,
            Some(Hit::Slot(slot)) => {
                self.live.editor.drag = Some(editor::Drag { slot, from: (x, y), at: (x, y), moving: false });
                unsafe {
                    SetCapture(self.hwnd);
                }
                return None;
            }
            _ => return None,
        };
        self.sliding = Some(slider);
        self.focus = Some(Hit::Slider(slider));
        self.focus_visible = false;
        self.dirty = true;
        unsafe {
            SetCapture(self.hwnd);
        }
        self.slider_value(slider, x, cfg).map(|v| Action::Slide(slider, v, false))
    }

    /// What was being dragged in an editor stays where it was.
    pub fn cancel_drag(&mut self) -> bool {
        if self.live.editor.drag.take().is_none() {
            return false;
        }
        unsafe {
            let _ = ReleaseCapture();
        }
        self.dirty = true;
        true
    }

    /// The button was released without the message arriving (Alt+Tab, a notice
    /// from Windows): nothing keeps following the mouse, and the slider stays at
    /// the value it had.
    pub fn lost_button(&mut self, cfg: &Config) -> Option<Action> {
        self.cancel_drag();
        let slider = self.sliding.take()?;
        unsafe {
            let _ = ReleaseCapture();
        }
        Some(Action::Slide(slider, slider.get(cfg), true))
    }

    /// The button was released over an editor: a click, or dropping what is being
    /// dragged.
    fn drop_slot(&mut self, drag: editor::Drag, at: (f32, f32), cfg: &Config) -> Option<Action> {
        self.searching = None;
        self.focus = Some(Hit::Slot(drag.slot));
        self.focus_visible = false;
        let edit = if drag.moving {
            let mut drop = None;
            walk(cfg, &self.view(), &mut |el| {
                if let El::Row { rect, item: Item::Editor { kind, state }, .. } = el {
                    let stage = editor::stage(cfg, kind, &state, (rect.left, rect.right), rect.top);
                    drop = editor::drop_at(cfg, &stage, drag.slot, at);
                }
            });
            drop?.edit
        } else if editor::shown(cfg, drag.slot) {
            self.live.editor.select(cfg, drag.slot);
            return None;
        } else {
            Edit::Toggle(drag.slot)
        };
        if !editor::shown(cfg, drag.slot) {
            self.live.editor.select(cfg, drag.slot);
        }
        Some(Action::Arrange(edit))
    }

    /// Whether the arrows with Ctrl have something to move.
    pub fn on_slot(&self) -> bool {
        matches!(self.focus, Some(Hit::Slot(_))) && self.menu.is_none()
    }

    /// The editors show the tab of what has the focus.
    fn follow_slot(&mut self, cfg: &Config) {
        if let Some(Hit::Slot(slot)) = self.focus {
            if editor::shown(cfg, slot) {
                self.live.editor.select(cfg, slot);
            }
        }
    }

    /// Mouse moved with a slider grabbed: its new value.
    pub fn on_drag(&mut self, px: f32, cfg: &Config) -> Option<Action> {
        let slider = self.sliding?;
        let v = self.slider_value(slider, px / self.scale, cfg)?;
        (v != slider.get(cfg)).then_some(Action::Slide(slider, v, false))
    }

    /// The slider's value with the mouse at `x` (DIPs).
    fn slider_value(&self, slider: Slider, x: f32, cfg: &Config) -> Option<u32> {
        let mut track = None;
        walk(cfg, &self.view(), &mut |el| {
            if let El::Row { rect, item: Item::Slider { slider: s, .. }, .. } = el {
                if s == slider {
                    track = Some(slider_track(rect));
                }
            }
        });
        let t = track?;
        Some(slider.at((x - t.left) / (t.right - t.left)))
    }

    pub fn on_mouse_leave(&mut self) {
        self.tracking = false;
        if self.hover.take().is_some() {
            self.dirty = true;
        }
    }

    pub fn on_wheel(&mut self, notches: f32, cfg: &Config) {
        if self.menu.take().is_some() {
            self.dirty = true;
        }
        // Over the sidebar, the wheel moves the list of pages.
        if self.cursor_x < self.view().side() {
            let max = (NAV_TOP + nav_height(cfg, &self.live) + 8.0 - self.height).max(0.0);
            self.nav_scroll = (self.nav_scroll - notches * NAV_ITEM * 2.0).clamp(0.0, max);
            self.dirty = true;
            return;
        }
        self.scroll_target = (self.scroll_target - notches * 64.0).clamp(0.0, self.max_scroll());
        self.dirty = true;
    }

    pub fn on_click(&mut self, px: f32, py: f32, cfg: &Config) -> Option<Action> {
        let (x, y) = (px / self.scale, py / self.scale);
        self.dirty = true;
        if let Some(drag) = self.live.editor.drag {
            self.cancel_drag();
            return self.drop_slot(drag, (x, y), cfg);
        }
        // End of the drag: the value where it was released is saved.
        if let Some(slider) = self.sliding.take() {
            unsafe {
                let _ = ReleaseCapture();
            }
            let v = self.slider_value(slider, x, cfg).unwrap_or(slider.get(cfg));
            return Some(Action::Slide(slider, v, true));
        }
        if let Some(menu) = self.menu.take() {
            let (_, rows) = menu_layout(&menu, cfg, self.height);
            return rows.iter().position(|r| contains(r, x, y)).map(|i| Action::Choose(menu.choice, i));
        }
        let hit = self.hit_test(cfg, x, y);
        // A click outside the shortcut that is waiting for keys cancels it.
        if let Some(waiting) = self.capture {
            if hit != Some(Hit::Hotkey(waiting)) {
                self.cancel_capture();
            }
        }
        self.searching = typing(hit);
        self.focus_visible = false;
        let hit = hit?;
        self.focus = Some(hit);
        self.activate(hit, cfg)
    }

    fn activate(&mut self, hit: Hit, cfg: &Config) -> Option<Action> {
        match hit {
            Hit::Nav(page) => self.go(page),
            Hit::Caption(kind) => {
                self.window_button(kind);
                return None;
            }
            Hit::Search | Hit::Filter => self.searching = typing(Some(hit)),
            Hit::Clear => {
                self.query.clear();
                self.start_typing(Typing::Settings);
            }
            Hit::ClearFilter => {
                self.live.filter.clear();
                self.start_typing(Typing::Features);
            }
            Hit::Result(i) => {
                if let Some(found) = search(cfg, &self.live, &self.query).get(i) {
                    let key = found.key;
                    self.reveal(key, cfg);
                }
            }
            Hit::Open(choice) => self.open_menu(choice, cfg),
            Hit::Toggle(field) => return Some(Action::Toggle(field)),
            Hit::Position(pos) => return Some(Action::Position(pos)),
            // Enter on the slider does nothing: it moves with ← →.
            Hit::Slider(_) => return None,
            Hit::Slot(slot) | Hit::HideSlot(slot) => {
                if !editor::shown(cfg, slot) {
                    self.live.editor.select(cfg, slot);
                }
                // The focus stays on the same thing, which changes place.
                self.focus = Some(Hit::Slot(slot));
                return Some(Action::Arrange(Edit::Toggle(slot)));
            }
            Hit::Command(action) => return Some(action),
            Hit::Expand => self.toggle_manual(cfg),
            Hit::Feature(module) => return Some(Action::Install(module, !cfg.installed(module))),
            Hit::KeysPage(_) | Hit::KeysStep(_) => {
                match hit {
                    Hit::KeysPage(i) => self.keys_page(cfg, |_, pages| i.min(pages - 1)),
                    _ => self.keys_page(cfg, |page, pages| if hit == Hit::KeysStep(true) { (page + 1) % pages } else { (page + pages - 1) % pages }),
                }
                // The shortcuts change: no combination is awaited any longer.
                if self.cancel_capture() {
                    return Some(Action::Capture(None));
                }
            }
            Hit::Hotkey(shortcut) => {
                self.dirty = true;
                if self.capture == Some(shortcut) {
                    return self.cancel_capture().then_some(Action::Capture(None));
                }
                self.capture = Some(shortcut);
                self.capture_msg = None;
                return Some(Action::Capture(Some(shortcut)));
            }
        }
        self.dirty = true;
        None
    }

    /// Minimize, maximize (or restore) and close.
    fn window_button(&mut self, kind: Caption) {
        use windows::Win32::Foundation::{LPARAM, WPARAM};
        use windows::Win32::UI::WindowsAndMessaging::{IsZoomed, PostMessageW, ShowWindow, SW_MAXIMIZE, SW_MINIMIZE, SW_RESTORE, WM_CLOSE};
        self.hover = None;
        self.dirty = true;
        if self.hwnd.is_invalid() {
            return;
        }
        unsafe {
            match kind {
                Caption::Minimize => {
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                Caption::Maximize => {
                    let _ = ShowWindow(self.hwnd, if IsZoomed(self.hwnd).as_bool() { SW_RESTORE } else { SW_MAXIMIZE });
                }
                Caption::Close => {
                    let _ = PostMessageW(self.hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            }
        }
    }

    /// Whether it is waiting for a new shortcut (then all the keys are for it).
    pub fn capturing(&self) -> bool {
        self.capture.is_some()
    }

    /// Stops waiting for the shortcut; says whether it was waiting.
    pub fn cancel_capture(&mut self) -> bool {
        self.capture_msg = None;
        self.dirty = true;
        self.capture.take().is_some()
    }

    /// Shortcuts the app couldn't register (another app has them).
    pub fn set_conflicts(&mut self, conflicts: Vec<Shortcut>) {
        if self.conflicts != conflicts {
            self.conflicts = conflicts;
            self.dirty = true;
        }
    }

    /// A key while the new shortcut is awaited.
    pub fn on_capture_key(&mut self, vk: u16, mods: u8, cfg: &Config) -> Option<Action> {
        let shortcut = self.capture?;
        self.dirty = true;
        const ESC: u16 = 0x1B;
        const BACK: u16 = 0x08;
        if mods == 0 && vk == ESC {
            self.cancel_capture();
            return Some(Action::Capture(None));
        }
        if mods == 0 && vk == BACK {
            let default = shortcut.default_combo();
            if let Some(other) = shortcut.clash(cfg, &default) {
                self.capture_msg = Some(clash_msg(other));
                return None;
            }
            self.cancel_capture();
            return Some(Action::ResetHotkey(shortcut));
        }
        // Only modifiers: the key is still missing.
        if matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return None;
        }
        let Some(key) = shortcuts::key_name(vk) else {
            self.capture_msg = Some(t!("That key doesn't work: try a letter, a number or F1–F12").into());
            return None;
        };
        let combo = shortcuts::combo_from_mods(mods, &key);
        if shortcuts::normalize(&combo) == shortcuts::normalize(shortcut.get(cfg)) && !self.conflicts.contains(&shortcut) {
            self.cancel_capture();
            return Some(Action::Capture(None));
        }
        if let Some(problem) = shortcuts::problem(&combo) {
            self.capture_msg = Some(problem.into());
            return None;
        }
        if let Some(other) = shortcut.clash(cfg, &combo) {
            self.capture_msg = Some(clash_msg(other));
            return None;
        }
        if taken_by_other_app(mods, vk) {
            self.capture_msg = Some(t!("Another app already uses that combination: choose another").into());
            return None;
        }
        self.cancel_capture();
        Some(Action::SetHotkey(shortcut, mods, vk))
    }

    fn open_menu(&mut self, choice: Choice, cfg: &Config) {
        let view = self.view();
        let mut anchor = None;
        walk(cfg, &view, &mut |el| {
            if let El::Row { rect, item: Item::Choice { choice: c, .. }, .. } = el {
                if c == choice {
                    anchor = Some(dropdown_rect(rect));
                }
            }
        });
        if let Some(anchor) = anchor {
            self.menu = Some(Menu { choice, anchor, highlight: Some(choice.selected(cfg)) });
            self.menu_alpha = 0.0;
        }
    }

    /// Typed text (WM_CHAR). Starting to type goes to the search box.
    pub fn on_char(&mut self, ch: char, cfg: &Config) -> Option<Action> {
        if self.welcome.is_some() {
            return None;
        }
        if self.searching.is_none() {
            // In Features, to its own search box.
            if ch.is_control() || ch == ' ' || self.menu.is_some() {
                return None;
            }
            self.start_typing(if self.page == Page::Features { Typing::Features } else { Typing::Settings });
        }
        let features = self.searching == Some(Typing::Features);
        let text = if features { &mut self.live.filter } else { &mut self.query };
        match ch {
            '\u{8}' => {
                text.pop();
            }
            // Ctrl+Backspace: deletes the last word.
            '\u{7f}' => {
                let keep = text.trim_end().rfind(' ').map_or(0, |i| i + 1);
                text.truncate(keep);
            }
            '\r' if !features => {
                if let Some(found) = search(cfg, &self.live, &self.query).first() {
                    let key = found.key;
                    self.searching = None;
                    self.focus = None;
                    self.reveal(key, cfg);
                }
            }
            c if !c.is_control() => {
                text.push(c);
                // The rows of the other search are those of the unfiltered page.
                if !features {
                    self.live.filter.clear();
                }
            }
            _ => return None,
        }
        if features {
            // The results appear at the very top.
            self.scroll_target = 0.0;
        }
        self.dirty = true;
        None
    }

    fn start_typing(&mut self, which: Typing) {
        self.searching = Some(which);
        self.focus = Some(match which {
            Typing::Settings => Hit::Search,
            Typing::Features => Hit::Filter,
        });
    }

    /// `true` if the search box keeps the key (it isn't for moving the focus).
    pub fn wants_key(&self, key: Key) -> bool {
        self.searching.is_some() && matches!(key, Key::Left | Key::Right | Key::First | Key::Last | Key::Activate)
    }

    pub fn on_key(&mut self, key: Key, cfg: &Config) -> Option<Action> {
        self.dirty = true;
        match key {
            Key::Find | Key::Forward if self.welcome.is_some() => return None,
            Key::Back if self.welcome.is_some() => return Some(Action::WelcomeStep(false)),
            Key::Find => {
                self.start_typing(Typing::Settings);
                self.focus_visible = true;
                return None;
            }
            Key::Back | Key::Forward => {
                self.history(key == Key::Back);
                return None;
            }
            Key::Escape => {
                if self.cancel_drag() {
                    return None;
                }
                if self.menu.take().is_none() {
                    // First the one being typed in.
                    if self.searching == Some(Typing::Features) || self.query.is_empty() {
                        self.live.filter.clear();
                    } else {
                        self.query.clear();
                    }
                }
                return None;
            }
            _ => {}
        }
        self.focus_visible = true;
        if let Some(menu) = &mut self.menu {
            let n = menu.choice.options(cfg).len();
            let i = menu.highlight.unwrap_or(0);
            match key {
                Key::Next => menu.highlight = Some((i + 1) % n),
                Key::Previous => menu.highlight = Some((i + n - 1) % n),
                Key::First => menu.highlight = Some(0),
                Key::Last => menu.highlight = Some(n - 1),
                Key::Activate => {
                    let choice = menu.choice;
                    self.menu = None;
                    return Some(Action::Choose(choice, i));
                }
                _ => {}
            }
            return None;
        }
        let order = self.focus_order(cfg);
        if order.is_empty() {
            return None;
        }
        let current = self.focus.and_then(|f| order.iter().position(|h| *h == f));
        let last = order.len() - 1;
        let step = |forward: bool| match (current, forward) {
            (None, true) => 0,
            (None, false) => last,
            (Some(i), true) => if i == last { 0 } else { i + 1 },
            (Some(i), false) => if i == 0 { last } else { i - 1 },
        };
        let action = match key {
            Key::Next => {
                self.focus = Some(order[step(true)]);
                None
            }
            Key::Previous => {
                self.focus = Some(order[step(false)]);
                None
            }
            Key::First => {
                self.focus = Some(order[0]);
                None
            }
            Key::Last => {
                self.focus = Some(order[last]);
                None
            }
            Key::Left | Key::Right => {
                let forward = key == Key::Right;
                match self.focus {
                    Some(Hit::Open(choice)) => Some(Action::Step(choice, forward)),
                    Some(Hit::Slider(slider)) => Some(Action::Slide(slider, slider.stepped(cfg, forward), true)),
                    Some(Hit::Slot(slot @ (Slot::Tab(_) | Slot::Page(_)))) if editor::shown(cfg, slot) => {
                        if let Some(next) = editor::neighbour(cfg, slot, forward) {
                            self.focus = Some(Hit::Slot(next));
                        }
                        None
                    }
                    Some(Hit::Hotkey(_) | Hit::KeysStep(_)) if self.welcome.is_some() && welcome_shortcuts(cfg).len() > 1 => {
                        self.focus = Some(Hit::KeysStep(forward));
                        self.activate(Hit::KeysStep(forward), cfg)
                    }
                    Some(Hit::Position(pos)) => {
                        let all = IslandPosition::ALL;
                        let i = all.iter().position(|p| *p == pos).unwrap_or(0);
                        let next = all[if forward { (i + 1) % all.len() } else { (i + all.len() - 1) % all.len() }];
                        self.focus = Some(Hit::Position(next));
                        Some(Action::Position(next))
                    }
                    _ => {
                        self.focus = Some(order[step(forward)]);
                        None
                    }
                }
            }
            Key::Activate => match self.focus {
                Some(hit) => self.activate(hit, cfg),
                None => {
                    self.focus = Some(order[0]);
                    None
                }
            },
            Key::MoveBack | Key::MoveForward => match self.focus {
                Some(Hit::Slot(slot)) if editor::shown(cfg, slot) => editor::step(cfg, slot, key == Key::MoveForward).map(Action::Arrange),
                _ => None,
            },
            _ => None,
        };
        self.searching = typing(self.focus);
        self.follow_slot(cfg);
        self.scroll_into_view(cfg);
        action
    }
}

/// The search box that control is, if it is one.
fn typing(hit: Option<Hit>) -> Option<Typing> {
    match hit? {
        Hit::Search | Hit::Clear => Some(Typing::Settings),
        Hit::Filter | Hit::ClearFilter => Some(Typing::Features),
        _ => None,
    }
}

/// A drop-down's menu: below its button, or above if it doesn't fit in the
/// window.
fn menu_layout(menu: &Menu, cfg: &Config, window_h: f32) -> (Rect, Vec<Rect>) {
    let options = menu.choice.options(cfg);
    let n = options.len();
    let widest = options.iter().map(|o| crate::gfx::width(Font::Label, o)).fold(0.0, f32::max);
    // A long list in a short window is squeezed to fit whole.
    let option_h = OPTION_H.min((window_h - 24.0) / n.max(1) as f32);
    let h = n as f32 * option_h + 8.0;
    let samples = if menu.choice.sample(0, cfg).is_some() { 28.0 } else { 0.0 };
    let right = menu.anchor.right;
    let left = right - MENU_W.max(menu.anchor.right - menu.anchor.left).max(widest + 48.0 + samples).min(right - 8.0);
    let below = menu.anchor.bottom + 4.0;
    let top = if below + h <= window_h - 8.0 { below } else { (menu.anchor.top - 4.0 - h).min(window_h - 8.0 - h).max(8.0) };
    let rows = (0..n)
        .map(|i| {
            let t = top + 4.0 + i as f32 * option_h;
            rect(left + 4.0, t, right - 4.0, t + option_h)
        })
        .collect();
    (rect(left, top, right, top + h), rows)
}

// ---------------------------------------------------------------------------
// Drawing

struct Ui {
    knobs: [f32; Field::ALL.len()],
    features: [f32; Module::ALL.len()],
    /// Only in the welcome; if not, the chosen one is already fully marked.
    presets: Option<[f32; Preset::ALL.len()]>,
    hover: Option<Hit>,
    focus: Option<Hit>,
    searching: Option<Typing>,
    query: String,
    flash: Option<(RowKey, f32)>,
    menu: Option<(Menu, f32)>,
    menu_keyboard: bool,
    capture: Option<(Shortcut, Option<String>)>,
    conflicts: Vec<Shortcut>,
}

fn page_icon(p: &Painter, page: Page, r: Rect, color: crate::gfx::Color) {
    match page.icon() {
        Some(icon) => p.text(&icon.to_string(), Font::Icon, r, Align::Center, color, 1.0),
        None => {
            let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
            p.fill_round_rect(rect(cx - 8.0, cy - 3.5, cx + 8.0, cy + 3.5), 3.5, color, 1.0);
        }
    }
}

fn draw(p: &Painter, cfg: &Config, pal: &Palette, ui: &Ui, v: &View) -> f32 {
    // Background of the content area (the window is opaque).
    p.fill_round_rect(rect(0.0, 0.0, v.width, v.height), 0.0, pal.surface, 1.0);
    let content_clip = rect(v.side(), TOP_BAR, v.width, v.bottom());
    let mut clipped = false;
    let mut editing = None;
    // Welcome: cards drawn, and whether the shortcuts are sliding.
    let (mut cards, mut sliding) = (0, false);

    let content_h = walk(cfg, v, &mut |el| {
        // The page's content is clipped below the top bar.
        let is_content = matches!(
            el,
            El::PageTitle { .. }
                | El::WelcomeHead { .. }
                | El::CardTitle { .. }
                | El::FilterBox { .. }
                | El::Card(_)
                | El::Nested(_)
                | El::Divider(_)
                | El::Row { .. }
                | El::Position { .. }
                | El::MaintButton { .. }
                | El::Slot { .. }
                | El::SlotBadge { .. }
                | El::Pager { .. }
                | El::PagerDot { .. }
                | El::PagerStep { .. }
        );
        // What is out of view isn't drawn: laying out its text costs the same. In the
        // welcome the cards move and are counted: everything goes.
        if is_content && v.welcome.is_none() && el.outside(content_clip.top, content_clip.bottom) {
            return;
        }
        if is_content && !clipped {
            p.push_clip(content_clip);
            clipped = true;
        } else if !is_content && clipped {
            p.pop_clip();
            clipped = false;
        }
        let hit = el.hit();
        let hovered = hit.is_some_and(|(h, ..)| ui.hover == Some(h));
        // The sliding shortcuts were already drawn with their card.
        if sliding && matches!(el, El::Row { .. } | El::Divider(_)) {
            return;
        }
        let placement = v.welcome.filter(|_| is_content).map(|state| {
            let block = match el {
                El::WelcomeHead { .. } => 0,
                El::CardTitle { .. } | El::Card(_) | El::Pager { .. } | El::PagerDot { .. } | El::PagerStep { .. } => cards + 1,
                _ => cards,
            };
            let k = state.entered(block);
            let (mut dy, mut alpha) = (state.from.1 * (1.0 - k), k);
            if state.step == WELCOME_FEATURES && block > 2 {
                // The list of features comes down from its header.
                dy -= 20.0 * (1.0 - state.expand);
                alpha *= state.expand;
            }
            if state.step == WELCOME_LOOK {
                // When the island is turned on or off, what hangs from it appears.
                let island = ui.knobs[Field::ALL.iter().position(|f| *f == Field::IslandEnabled).unwrap_or(0)];
                match &el {
                    El::Position { .. } => alpha *= island,
                    El::Row { item: Item::Toggle { field: Field::NoticePill, .. }, .. } => alpha *= 1.0 - island,
                    _ => {}
                }
            }
            p.enter(state.from.0 * (1.0 - k), dy, 1.0, alpha)
        });
        let in_nav = matches!(el, El::GroupHeader { .. } | El::NavItem { .. });
        if in_nav {
            p.push_clip(rect(0.0, NAV_EDGE, SIDEBAR_W, v.height));
        }
        match &el {
            El::WelcomeHead { rect: r, step } => {
                let (title, text) = welcome_text(*step);
                let (logo, tint) = crate::window::app_logo(pal.dark);
                let state = v.welcome.unwrap_or(Welcome::new());
                // The logo doesn't move with the page: it hops in place.
                if let Some(placement) = placement {
                    p.leave(placement);
                }
                let (cx, cy, k) = (r.left + 22.0, r.top + 30.0, state.logo());
                if state.greets() && state.age < 0.8 {
                    let t = state.age / 0.8;
                    let grow = 20.0 + 12.0 * t;
                    p.stroke_round_rect(rect(cx - grow, cy - grow, cx + grow, cy + grow), 10.0 + 6.0 * t, pal.accent, 0.6 * (1.0 - t), 2.0);
                }
                let shown = if state.greets() { (state.age / 0.2).min(1.0) } else { 1.0 };
                let popped = p.enter(cx, cy, k, shown);
                p.logo(logo, rect(-22.0, -22.0, 22.0, 22.0), tint, 1.0);
                p.leave(popped);
                let k = state.entered(0);
                let entering = p.enter(state.from.0 * (1.0 - k), state.from.1 * (1.0 - k), 1.0, k);
                p.text(title, Font::Display, rect(r.left, r.top + 66.0, r.right, r.top + 102.0), Align::Left, pal.text, 1.0);
                p.paragraph(text, Font::Label, rect(r.left, r.top + 110.0, r.right, r.bottom + 4.0), pal.text_secondary, 1.0);
                p.leave(entering);
                return;
            }
            El::WelcomeFoot { rect: r, step } => {
                p.fill_round_rect(*r, 0.0, pal.layer, 1.0);
                p.fill_round_rect(rect(r.left, r.top, r.right, r.top + 1.0), 0.0, pal.divider, 1.0);
                let left = (v.width - WELCOME_W.min(v.width - 2.0 * PAD)) / 2.0;
                // One dot per page; this one's stretches.
                let (progress, cy) = (v.welcome.map_or(0.0, |w| w.progress), (r.top + r.bottom) / 2.0);
                let mut x = left;
                for i in 0..WELCOME_STEPS {
                    let on = (1.0 - (progress - i as f32).abs()).max(0.0);
                    let w = 8.0 + 16.0 * on;
                    p.fill_round_rect(rect(x, cy - 4.0, x + w, cy + 4.0), 4.0, pal.text_tertiary, 0.5 * (1.0 - on));
                    p.fill_round_rect(rect(x, cy - 4.0, x + w, cy + 4.0), 4.0, pal.accent, on);
                    x += w + 6.0;
                }
                let left = x + 8.0;
                let text = tf!("{} of {}", step + 1, WELCOME_STEPS);
                p.text(&text, Font::Label, rect(left, r.top, left + 160.0, r.bottom), Align::Left, pal.text_secondary, 1.0);
            }
            El::WelcomeButton { rect: r, forward, last } => {
                let label = match (forward, last) {
                    (false, _) => t!("Back"),
                    (true, false) => t!("Next"),
                    (true, true) => t!("Get started"),
                };
                let (fill, text) = match forward {
                    true => (pal.accent, pal.on_accent),
                    false => (pal.control, pal.text),
                };
                p.fill_round_rect(*r, size::RADIUS_CONTROL, fill, 1.0);
                if hovered {
                    p.fill_round_rect(*r, size::RADIUS_CONTROL, pal.hover, 1.0);
                }
                p.text(label, Font::Body, *r, Align::Center, text, 1.0);
            }
            El::PageTitle { rect: r, page } => {
                p.text(page.title(), Font::Display, rect(r.left, r.top + 4.0, r.right, r.top + 40.0), Align::Left, pal.text, 1.0);
                p.paragraph(page.description(), Font::Label, rect(r.left, r.top + 43.0, r.right, r.bottom + 4.0), pal.text_secondary, 1.0);
            }
            El::CardTitle { rect: r, text } => {
                p.text(text, Font::Section, rect(r.left + 2.0, r.top, r.right, r.bottom - 6.0), Align::Left, pal.text, 1.0);
            }
            El::Pager { .. } => {}
            El::PagerDot { rect: r, index } => {
                let (cx, cy) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
                let on = v.welcome.map_or(0.0, |w| (1.0 - (w.slide - *index as f32).abs()).max(0.0));
                let dot = rect(cx - 4.0 - 5.0 * on, cy - 4.0, cx + 4.0 + 5.0 * on, cy + 4.0);
                p.fill_round_rect(dot, 4.0, if hovered { pal.text_secondary } else { pal.text_tertiary }, (1.0 - on) * if hovered { 1.0 } else { 0.5 });
                p.fill_round_rect(dot, 4.0, pal.accent, on);
            }
            El::PagerStep { rect: r, forward } => {
                p.fill_round_rect(*r, (r.bottom - r.top) / 2.0, if hovered { pal.control_strong } else { pal.control }, 1.0);
                let icon = if *forward { glyph::CHEVRON_RIGHT } else { glyph::CHEVRON_LEFT };
                p.text(&icon.to_string(), Font::IconSmall, *r, Align::Center, pal.text, 1.0);
            }
            El::Card(r) if v.welcome.is_some_and(|w| w.sliding()) => {
                sliding = true;
                cards += 1;
                let slide = v.welcome.map_or(0.0, |w| w.slide);
                draw_sliding_keys(p, cfg, pal, ui, *r, slide);
            }
            El::Card(r) => {
                cards += 1;
                p.fill_round_rect(*r, size::RADIUS_CONTROL + 2.0, pal.layer, 1.0);
                p.stroke_round_rect(inflate(*r, -0.5), size::RADIUS_CONTROL + 1.5, pal.stroke, 1.0, 1.0);
            }
            El::Nested(r) => {
                // One step below the header, with the card's bottom corners.
                let card = rect(r.left, r.top - 200.0, r.right, r.bottom);
                p.push_clip(*r);
                p.fill_round_rect(inflate(card, -1.0), size::RADIUS_CONTROL + 1.0, pal.control, 0.6);
                p.pop_clip();
                p.fill_round_rect(rect(r.left + 1.0, r.top, r.right - 1.0, r.top + 1.0), 0.0, pal.divider, 1.0);
            }
            El::Divider(r) => p.fill_round_rect(*r, 0.0, pal.divider, 1.0),
            El::Row { rect: r, key, item, enabled } => {
                if let Some((k, t)) = ui.flash {
                    if k == *key {
                        p.fill_round_rect(inflate(*r, -2.0), size::RADIUS_CONTROL, pal.accent, 0.22 * t);
                    }
                }
                if hovered && !matches!(item, Item::Choice { .. } | Item::Pinned { .. }) {
                    p.fill_round_rect(inflate(*r, -2.0), size::RADIUS_CONTROL, pal.hover, 1.0);
                }
                draw_row(p, cfg, pal, ui, *r, item, *enabled);
                if let Item::Editor { kind, .. } = item {
                    editing = Some((*kind, *r));
                }
            }
            El::Slot { rect: r, slot, shown, .. } => {
                let dragged = v.live.editor.drag.is_some_and(|d| d.moving && d.slot == *slot);
                editor::draw_slot(p, cfg, pal, *slot, *r, *shown, hovered || ui.hover == Some(Hit::HideSlot(*slot)), dragged);
            }
            El::SlotBadge { rect: r, slot } => {
                if hovered || ui.hover == Some(Hit::Slot(*slot)) || ui.focus == Some(Hit::Slot(*slot)) {
                    editor::draw_badge(p, pal, *r, hovered);
                }
            }
            El::MaintButton { rect: r, kind, .. } => maint::draw_button(p, pal, *r, kind, hovered),
            El::Position { rect: hit_r, screen, pos, enabled } => {
                let selected = cfg.island.position == *pos;
                position_preview(p, pal, *screen, *pos, selected && *enabled, hovered, *enabled);
                let fg = match (*enabled, selected) {
                    (false, _) => pal.text_disabled,
                    (true, true) => pal.text,
                    (true, false) => pal.text_secondary,
                };
                p.text(pos.short_label(), Font::Caption, rect(hit_r.left, screen.bottom + 6.0, hit_r.right, hit_r.bottom), Align::Center, fg, 1.0);
            }
            El::TopBar(r) => {
                p.fill_round_rect(*r, 0.0, pal.surface, 1.0);
            }
            El::CaptionButton { rect: r, kind } => {
                // As in Windows 11: close turns red; the others, faint gray.
                let close = *kind == Caption::Close;
                let mut fg = pal.text;
                if hovered && close {
                    p.fill_round_rect(*r, 0.0, crate::gfx::rgba(0.769, 0.169, 0.110, 1.0), 1.0);
                    fg = crate::gfx::rgba(1.0, 1.0, 1.0, 1.0);
                } else if hovered {
                    p.fill_round_rect(*r, 0.0, pal.hover, 1.0);
                }
                let icon = match kind {
                    Caption::Minimize => glyph::MINIMIZE,
                    Caption::Maximize if v.maximized => glyph::RESTORE,
                    Caption::Maximize => glyph::MAXIMIZE,
                    Caption::Close => glyph::CHROME_CLOSE,
                };
                p.text(&icon.to_string(), Font::IconCaption, *r, Align::Center, fg, 1.0);
            }
            El::WindowTitle(r) => {
                let cy = (r.top + r.bottom) / 2.0;
                let (logo, tint) = crate::window::app_logo(pal.dark);
                p.logo(logo, rect(r.left + 5.0, cy - 9.0, r.left + 23.0, cy + 9.0), tint, 1.0);
                p.text(&tf!("{APP_NAME} Settings"), Font::Caption, rect(r.left + 32.0, r.top, r.right, r.bottom), Align::Left, pal.text_secondary, 1.0);
            }
            El::TopTitle { rect: r, alpha } => {
                if *alpha > 0.0 {
                    p.text(v.page.title(), Font::Section, *r, Align::Left, pal.text, *alpha);
                    p.fill_round_rect(rect(SIDEBAR_W, r.bottom - 1.0, v.width, r.bottom), 0.0, pal.divider, *alpha);
                }
            }
            El::Sidebar(r) => {
                p.fill_round_rect(*r, 0.0, pal.layer, 1.0);
                p.fill_round_rect(rect(r.right - 1.0, r.top, r.right, r.bottom), 0.0, pal.divider, 1.0);
                // A line where the list is clipped, if it is scrolled.
                if v.nav_scroll > 0.0 && ui.query.trim().is_empty() {
                    p.fill_round_rect(rect(r.left, NAV_EDGE - 1.0, r.right - 1.0, NAV_EDGE), 0.0, pal.divider, 1.0);
                }
            }
            El::SearchBox { rect: r, clear } => {
                let state = (ui.searching == Some(Typing::Settings), ui.hover == Some(Hit::Clear));
                search_box(p, pal, *r, *clear, &ui.query, t!("Search settings"), state);
            }
            El::FilterBox { rect: r, clear } => {
                let state = (ui.searching == Some(Typing::Features), ui.hover == Some(Hit::ClearFilter));
                search_box(p, pal, *r, *clear, &v.live.filter, t!("Search features: screenshot, sound, battery…"), state);
            }
            El::GroupHeader { rect: r, text } => {
                p.text(text, Font::Caption, rect(r.left, r.top + 10.0, r.right, r.bottom), Align::Left, pal.text_tertiary, 1.0);
            }
            El::NavItem { rect: r, page, selected } => {
                if *selected || hovered {
                    p.fill_round_rect(*r, size::RADIUS_CONTROL, pal.hover, 1.0);
                }
                if *selected {
                    // Windows 11 indicator: small accent bar on the left.
                    let cy = (r.top + r.bottom) / 2.0;
                    p.fill_round_rect(rect(r.left, cy - 8.0, r.left + 3.0, cy + 8.0), 1.5, pal.accent, 1.0);
                }
                let fg = if *selected { pal.accent } else { pal.text_secondary };
                page_icon(p, *page, rect(r.left + 12.0, r.top, r.left + 36.0, r.bottom), fg);
                p.text(page.title(), Font::Label, rect(r.left + 46.0, r.top, r.right - 8.0, r.bottom), Align::Left, pal.text, 1.0);
            }
            El::ResultHeader { rect: r, page } => {
                p.text(page.title(), Font::Caption, rect(r.left, r.top + 10.0, r.right, r.bottom), Align::Left, pal.text_tertiary, 1.0);
            }
            El::Result { rect: r, label, .. } => {
                if hovered {
                    p.fill_round_rect(*r, size::RADIUS_CONTROL, pal.hover, 1.0);
                }
                p.text(label, Font::Label, rect(r.left + 16.0, r.top, r.right - 8.0, r.bottom), Align::Left, pal.text, 1.0);
            }
            El::NoResults(r) => {
                let text = tf!("Nothing matches “{}”", ui.query.trim());
                p.text(&text, Font::Body, rect(r.left, r.top, r.right, r.top + 24.0), Align::Left, pal.text_secondary, 1.0);
            }
        }
        if let Some((h, r, _)) = hit {
            if ui.focus == Some(h) {
                let ring = match el {
                    El::Row { rect: row, item: Item::Choice { .. }, .. } => dropdown_rect(row),
                    _ => r,
                };
                focus_ring(p, pal, ring);
            }
        }
        if in_nav {
            p.pop_clip();
        }
        if let Some(placement) = placement {
            p.leave(placement);
        }
    });
    if clipped {
        p.pop_clip();
    }
    if let Some((kind, row)) = editing {
        p.push_clip(content_clip);
        editor::draw_drag(p, cfg, pal, kind, &v.live.editor, row);
        p.pop_clip();
    }
    if let Some((menu, alpha)) = ui.menu {
        let (r, rows) = menu_layout(&menu, cfg, v.height);
        let labels = menu.choice.options(cfg);
        widgets::menu(p, pal, r, &rows, &labels, menu.choice.selected(cfg), menu.highlight, ui.menu_keyboard, alpha, |i| menu.choice.sample(i, cfg));
    }
    content_h
}

/// A search box; `state`: it is being typed in, and the mouse is over its clear
/// button.
fn search_box(p: &Painter, pal: &Palette, r: Rect, clear: Option<Rect>, text: &str, hint: &str, (typing, over_clear): (bool, bool)) {
    p.fill_round_rect(r, size::RADIUS_CONTROL, if typing { pal.surface } else { pal.control }, 1.0);
    p.stroke_round_rect(inflate(r, -0.5), size::RADIUS_CONTROL - 0.5, pal.stroke, 1.0, 1.0);
    if typing {
        // Fluent text box: accent line at the bottom while typing.
        p.push_clip(rect(r.left, r.bottom - 2.0, r.right, r.bottom));
        p.fill_round_rect(r, size::RADIUS_CONTROL, pal.accent, 1.0);
        p.pop_clip();
    }
    p.text(&glyph::SEARCH.to_string(), Font::IconSmall, rect(r.left + 8.0, r.top, r.left + 30.0, r.bottom), Align::Center, pal.text_secondary, 1.0);
    let text_r = rect(r.left + 36.0, r.top, r.right - 36.0, r.bottom);
    if text.is_empty() {
        p.text(hint, Font::Body, text_r, Align::Left, pal.text_tertiary, 1.0);
    } else {
        p.text(text, Font::Body, text_r, Align::Left, pal.text, 1.0);
    }
    if typing {
        let x = (text_r.left + p.measure(Font::Body, text) + 1.0).min(text_r.right);
        p.fill_round_rect(rect(x, r.top + 9.0, x + 1.0, r.bottom - 9.0), 0.0, pal.text, 1.0);
    }
    if let Some(c) = clear {
        if over_clear {
            p.fill_round_rect(c, size::RADIUS_CONTROL - 2.0, pal.hover, 1.0);
        }
        p.text(&glyph::CLOSE.to_string(), Font::IconSmall, c, Align::Center, pal.text_secondary, 1.0);
    }
}

/// The shortcut pages of the welcome moving from one to another. `r` is the
/// card of the page it is going to.
fn draw_sliding_keys(p: &Painter, cfg: &Config, pal: &Palette, ui: &Ui, r: Rect, slide: f32) {
    let pages = welcome_shortcuts(cfg);
    let first = (slide.max(0.0) as usize).min(pages.len() - 1);
    let next = (first + 1).min(pages.len() - 1);
    let t = slide - first as f32;
    let row = hotkey_item(Shortcut::CommandBar).height();
    let rows = pages[first].len() as f32 * (1.0 - t) + pages[next].len() as f32 * t;
    let card = rect(r.left, r.top, r.right, r.top + rows * row);
    p.fill_round_rect(card, size::RADIUS_CONTROL + 2.0, pal.layer, 1.0);
    p.push_clip(inflate(card, -1.0));
    let w = r.right - r.left;
    for (page, keys) in pages.iter().enumerate().take(next + 1).skip(first) {
        let dx = (page as f32 - slide) * w;
        // The one leaving fades a little; the one arriving lights up.
        let old = p.enter(dx, 0.0, 1.0, 1.0 - 0.6 * (page as f32 - slide).abs().min(1.0));
        for (i, &shortcut) in keys.iter().enumerate() {
            let top = r.top + i as f32 * row;
            if i > 0 {
                p.fill_round_rect(rect(r.left + 16.0, top, r.right - 16.0, top + 1.0), 0.0, pal.divider, 1.0);
            }
            draw_row(p, cfg, pal, ui, rect(r.left, top, r.right, top + row), &hotkey_item(shortcut), true);
        }
        p.leave(old);
    }
    p.pop_clip();
    p.stroke_round_rect(inflate(card, -0.5), size::RADIUS_CONTROL + 1.5, pal.stroke, 1.0, 1.0);
}

fn draw_row(p: &Painter, cfg: &Config, pal: &Palette, ui: &Ui, r: Rect, item: &Item, enabled: bool) {
    let cy = (r.top + r.bottom) / 2.0;
    let (fg, fg_sub, fg_icon) =
        if enabled { (pal.text, pal.text_tertiary, pal.text_secondary) } else { (pal.text_disabled, pal.text_disabled, pal.text_disabled) };
    let text_l = r.left + 52.0;
    let icon_r = rect(r.left + 16.0, cy - 10.0, r.left + 36.0, cy + 10.0);
    let label = |label: &str, sub: Option<&str>, right: f32| match sub {
        Some(sub) => widgets::row_text(p, label, sub, (text_l, right), cy, fg, fg_sub),
        None => p.text(label, Font::Label, rect(text_l, r.top, right, r.bottom), Align::Left, fg, 1.0),
    };
    match item {
        Item::Toggle { field, icon, label: l, sub } => {
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, fg_icon, 1.0);
            label(l, sub.as_deref(), r.right - 80.0);
            let k = ui.knobs[Field::ALL.iter().position(|f| f == field).unwrap_or(0)];
            toggle_switch(p, pal, rect(r.right - 60.0, cy - 10.0, r.right - 20.0, cy + 10.0), k, enabled);
        }
        Item::Choice { choice, icon, sub } => {
            if let Some(icon) = icon {
                p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, fg_icon, 1.0);
            }
            let field = dropdown_rect(r);
            label(choice.label(), *sub, field.left - 16.0);
            let open = ui.menu.is_some_and(|(m, _)| m.choice == *choice);
            widgets::dropdown(p, pal, field, &choice.value(cfg), enabled, open);
        }
        Item::Positions => {}
        Item::Editor { kind, state } => editor::draw(p, cfg, pal, *kind, state, r),
        Item::Maint(row) => maint::draw_row(p, pal, r, row),
        Item::Function { row, .. } => {
            let icon_fg = if row.ok { fg_icon } else { pal.danger };
            let icon = if row.ok { row.icon } else { glyph::WARNING };
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, icon_fg, 1.0);
            label(&row.name, Some(&row.sub), r.right - 220.0);
            if row.ok {
                toggle_switch(p, pal, rect(r.right - 60.0, cy - 10.0, r.right - 20.0, cy + 10.0), if row.on { 1.0 } else { 0.0 }, enabled);
            }
        }
        Item::Profile { icon, name, sub, on, .. } => {
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, if *on { pal.accent } else { fg_icon }, 1.0);
            label(name, Some(sub), r.right - 148.0);
            toggle_switch(p, pal, rect(r.right - 60.0, cy - 10.0, r.right - 20.0, cy + 10.0), if *on { 1.0 } else { 0.0 }, enabled);
        }
        Item::Preset { preset, on } => {
            let icon = match preset {
                Preset::Essentials => glyph::STAR,
                Preset::Productivity => glyph::WORK,
                Preset::Everything => glyph::APPS,
            };
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, if *on { pal.accent } else { fg_icon }, 1.0);
            label(preset.label(), Some(preset.description()), r.right - 172.0);
            p.text(&tf!("{} features", preset.count()), Font::Caption, rect(r.right - 164.0, r.top, r.right - 52.0, r.bottom), Align::Right, fg_sub, 1.0);
            // Fluent radio button: the chosen one, filled with a dot.
            let cx = r.right - 30.0;
            let index = Preset::ALL.iter().position(|x| x == preset).unwrap_or(0);
            let k = ui.presets.map_or(if *on { 1.0 } else { 0.0 }, |all| all[index]);
            if k < 1.0 {
                let ring = rect(cx - 9.5, cy - 9.5, cx + 9.5, cy + 9.5);
                p.fill_round_rect(ring, 9.5, pal.control, 1.0);
                p.stroke_round_rect(ring, 9.5, pal.text_tertiary, 1.0, 1.0);
            }
            if k > 0.0 {
                p.fill_circle(cx, cy, 10.0 * (0.6 + 0.4 * k), pal.accent, k);
                p.fill_circle(cx, cy, 4.0 * k, pal.on_accent, k);
            }
        }
        Item::Expander { label: l, sub, open } => {
            p.text(&glyph::LIST.to_string(), Font::Icon, icon_r, Align::Center, fg_icon, 1.0);
            label(l, Some(sub), r.right - 56.0);
            let icon = if *open { glyph::CHEVRON_UP } else { glyph::CHEVRON_DOWN };
            p.text(&icon.to_string(), Font::IconSmall, rect(r.right - 44.0, r.top, r.right - 16.0, r.bottom), Align::Center, pal.text_secondary, 1.0);
        }
        Item::Feature { module, on } => {
            p.text(&module_icon(*module).to_string(), Font::Icon, icon_r, Align::Center, if *on { pal.accent } else { fg_icon }, 1.0);
            label(module.label(), Some(module.description()), r.right - 80.0);
            let k = ui.features[Module::ALL.iter().position(|m| m == module).unwrap_or(0)];
            toggle_switch(p, pal, rect(r.right - 60.0, cy - 10.0, r.right - 20.0, cy + 10.0), k, true);
        }
        Item::Rule { index, text, sub, ok } => {
            let icon_fg = if *ok { fg_icon } else { pal.danger };
            p.text(&glyph::AUTOMATION.to_string(), Font::Icon, icon_r, Align::Center, icon_fg, 1.0);
            label(text, Some(sub), r.right - 148.0);
            let on = cfg.automations.rules.get(*index).is_some_and(|rule| rule.enabled);
            toggle_switch(p, pal, rect(r.right - 60.0, cy - 10.0, r.right - 20.0, cy + 10.0), if on { 1.0 } else { 0.0 }, enabled);
        }
        Item::Snippet { trigger, text, .. } => {
            // Always on one line: the whole text is seen when it is edited.
            let right = r.right - 64.0;
            p.text(trigger, Font::Label, rect(text_l, cy - 20.0, right, cy + 1.0), Align::Left, fg, 1.0);
            p.text(text, Font::Caption, rect(text_l, cy + 2.0, right, cy + 20.0), Align::Left, fg_sub, 1.0);
        }
        Item::Slider { slider, icon } => {
            let top = r.top + 32.0;
            p.text(&icon.to_string(), Font::Icon, rect(r.left + 16.0, top - 10.0, r.left + 36.0, top + 10.0), Align::Center, fg_icon, 1.0);
            let value = slider.get(cfg);
            p.text(&slider.format(value), Font::Label, rect(r.right - 120.0, r.top, r.right - 20.0, r.top + 64.0), Align::Right, fg, 1.0);
            p.text(slider.label(), Font::Label, rect(text_l, top - 20.0, r.right - 130.0, top + 1.0), Align::Left, fg, 1.0);
            p.text(slider.sub(), Font::Caption, rect(text_l, top + 2.0, r.right - 130.0, top + 20.0), Align::Left, fg_sub, 1.0);
            match slider {
                Slider::IslandRoundness => island_shape_preview(p, pal, slider_preview(r), value, enabled),
                Slider::DockSize => dock_preview(p, pal, slider_preview(r), cfg, enabled),
                Slider::DockMagnification | Slider::DockOpacity | Slider::BarOpacity => {}
            }
            let dragging = ui.hover == Some(Hit::Slider(*slider)) || ui.focus == Some(Hit::Slider(*slider));
            let (min, max, _) = slider.range();
            let frac = (value - min) as f32 / (max - min).max(1) as f32;
            widgets::slider(p, pal, slider_track(r), frac, enabled, dragging);
        }
        Item::Button { icon, label: l, sub, .. } => {
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, fg_icon, 1.0);
            label(l, Some(sub), r.right - 56.0);
            let chevron = rect(r.right - 44.0, r.top, r.right - 16.0, r.bottom);
            p.text(&glyph::CHEVRON_RIGHT.to_string(), Font::IconSmall, chevron, Align::Center, pal.text_secondary, 1.0);
        }
        Item::Pinned { id, app, title } => {
            let source = [crate::app_icons::IconSource::Window(*id)].into();
            if !crate::app_icons::draw(p, &source, rect(r.left + 14.0, cy - 12.0, r.left + 38.0, cy + 12.0), 1.0) {
                p.text(&glyph::PIN.to_string(), Font::Icon, icon_r, Align::Center, pal.accent, 1.0);
            }
            let button = release_rect(r);
            label(app, Some(title), button.left - 16.0);
            widgets::button(p, pal, button, glyph::UNPIN, t!("Unpin"), ui.hover == Some(Hit::Command(Action::Unpin(Some(*id)))));
        }
        Item::Module { module, installed } => {
            let button = release_rect(r);
            let icon_fg = if *installed { pal.accent } else { pal.text_disabled };
            p.text(&module_icon(*module).to_string(), Font::Icon, icon_r, Align::Center, icon_fg, 1.0);
            let title_fg = if *installed { fg } else { pal.text_secondary };
            widgets::row_text(p, module.label(), module.description(), (text_l, button.left - 16.0), cy, title_fg, fg_sub);
            let hovered = ui.hover == Some(Hit::Command(Action::Install(*module, !installed)));
            if *installed {
                widgets::button(p, pal, button, glyph::DELETE, t!("Remove"), hovered);
            } else {
                // Installing is the main action: accent button.
                p.fill_round_rect(button, size::RADIUS_CONTROL, pal.accent, if hovered { 0.9 } else { 1.0 });
                let label_r = rect(button.left + 8.0, button.top, button.right - 8.0, button.bottom);
                p.text(t!("Install"), Font::Body, label_r, Align::Center, pal.on_accent, 1.0);
            }
        }
        Item::Hotkey { shortcut, icon } => {
            p.text(&icon.to_string(), Font::Icon, icon_r, Align::Center, fg_icon, 1.0);
            let key = dropdown_rect(r);
            let capturing = ui.capture.as_ref().filter(|(s, _)| s == shortcut);
            let conflict = ui.conflicts.contains(shortcut) && enabled;
            let combo = shortcut.get(cfg);
            let (status, warn) = match capturing {
                Some((_, Some(msg))) => (msg.to_string(), true),
                Some((_, None)) => (t!("Press the new combination. Esc cancels and Backspace restores the default").to_string(), false),
                None if conflict => (t!("Another app already uses it, so it doesn't work: click to change it").to_string(), true),
                None if !enabled => (t!("The feature is off").to_string(), false),
                None if shortcuts::normalize(combo) != shortcuts::normalize(&shortcut.default_combo()) => {
                    (tf!("Default: {}", pretty_hotkey(&shortcut.default_combo())), false)
                }
                // With nothing to tell, only the name: the key already looks like a button.
                None => (String::new(), false),
            };
            let status_fg = if warn { pal.danger } else { fg_sub };
            if status.is_empty() {
                label(shortcut.label(), None, key.left - 16.0);
            } else {
                widgets::row_text(p, shortcut.label(), &status, (text_l, key.left - 16.0), cy, fg, status_fg);
            }
            // The "key": the current combination, or the wait for a new one.
            let hovered = ui.hover == Some(Hit::Hotkey(*shortcut));
            let fill = if hovered && enabled { pal.control_strong } else { pal.control };
            p.fill_round_rect(key, size::RADIUS_CONTROL, fill, 1.0);
            let (stroke, width) = match (capturing.is_some(), conflict) {
                (true, _) => (pal.accent, 2.0),
                (false, true) => (pal.danger, 1.0),
                _ => (pal.stroke, 1.0),
            };
            p.stroke_round_rect(inflate(key, -width / 2.0), size::RADIUS_CONTROL - width / 2.0, stroke, width, 1.0);
            let (text, text_fg) = if capturing.is_some() { (t!("Waiting for keys…").to_string(), pal.accent) } else { (pretty_hotkey(combo), fg) };
            p.text(&text, Font::Body, inflate(key, -8.0), Align::Center, text_fg, 1.0);
        }
        Item::Note(text) => {
            p.text(&glyph::INFO.to_string(), Font::Icon, icon_r, Align::Center, pal.text_tertiary, 1.0);
            p.paragraph(text, Font::Body, rect(text_l, r.top + 19.0, r.right - 20.0, r.bottom - 12.0), pal.text_secondary, 1.0);
        }
        Item::Logo => {
            let (logo, tint) = crate::window::app_logo(pal.dark);
            p.logo(logo, rect(r.left + 20.0, cy - 36.0, r.left + 92.0, cy + 36.0), tint, 1.0);
            p.text(APP_NAME, Font::Title, rect(r.left + 112.0, cy - 26.0, r.right - 20.0, cy + 2.0), Align::Left, pal.text, 1.0);
            p.text(&tf!("Version {APP_VERSION}"), Font::Label, rect(r.left + 112.0, cy + 2.0, r.right - 20.0, cy + 24.0), Align::Left, pal.text_secondary, 1.0);
        }
    }
}

/// Initial position: centered on the work monitor, without leaving it.
pub fn initial_rect(monitor: windows::Win32::Foundation::RECT, scale: f32) -> (POINT, (i32, i32)) {
    let mw = monitor.right - monitor.left;
    let mh = monitor.bottom - monitor.top;
    let w = ((DEFAULT_SIZE.0 * scale) as i32).min(mw - 40);
    let h = ((DEFAULT_SIZE.1 * scale) as i32).min(mh - 40);
    (POINT { x: monitor.left + (mw - w) / 2, y: monitor.top + (mh - h) / 2 }, (w, h))
}

/// A miniature Dock with the chosen size, magnification and opacity, with the
/// mouse over the third icon.
fn dock_preview(p: &Painter, pal: &Palette, area: Rect, cfg: &Config, enabled: bool) {
    use crate::dock::layout::{layout, rest, Params, Slot};
    use crate::gfx::rgba;
    p.fill_round_rect(area, size::RADIUS_CONTROL, pal.control, 1.0);
    p.push_clip(area);
    let o = if enabled { 1.0 } else { 0.45 };
    let real = Params::new(cfg.dock.icon_size.clamp(32, 96) as f32, cfg.dock.magnification);
    let h = area.bottom - area.top;
    let k = 0.5f32.min((h - 10.0) / (real.max + 2.0 * real.pad()));
    let params = Params::new(real.base * k, cfg.dock.magnification);
    let slots = [Slot::Icon; 7];
    let (lefts, _) = rest(&slots, &params);
    let placed = layout(&slots, &params, Some(lefts[2] + params.base / 2.0), 1.0);
    let (Some(first), Some(last)) = (placed.first(), placed.last()) else {
        p.pop_clip();
        return;
    };
    let mid = (area.left + area.right) / 2.0;
    let bottom = area.bottom - 5.0;
    let pad = params.pad();
    let shelf = rect(mid + first.0 - pad, bottom - params.thickness(), mid + last.0 + last.1 + pad, bottom);
    let bg = if pal.dark { rgba(0.14, 0.14, 0.15, 1.0) } else { rgba(0.96, 0.96, 0.97, 1.0) };
    let radius = (params.thickness() * 0.3).min(22.0);
    p.fill_round_rect(shelf, radius, bg, o * cfg.dock.opacity.min(100) as f32 / 100.0);
    p.stroke_round_rect(inflate(shelf, -0.5), radius - 0.5, pal.stroke, o, 1.0);
    // Sample icons: muted colors, like any app.
    let tones = [
        rgba(0.30, 0.56, 0.95, 1.0),
        rgba(0.95, 0.62, 0.25, 1.0),
        rgba(0.36, 0.75, 0.45, 1.0),
        rgba(0.86, 0.36, 0.42, 1.0),
        rgba(0.62, 0.52, 0.90, 1.0),
        rgba(0.30, 0.72, 0.78, 1.0),
        rgba(0.55, 0.57, 0.62, 1.0),
    ];
    for (i, (left, side)) in placed.iter().enumerate() {
        let r = rect(mid + left, bottom - pad - side, mid + left + side, bottom - pad);
        p.fill_round_rect(r, side * 0.22, tones[i % tones.len()], o);
    }
    p.pop_clip();
}

/// Preview of the roundness: the closed island and the open one, in its usual
/// black over a piece of "screen".
fn island_shape_preview(p: &Painter, pal: &Palette, area: Rect, pct: u32, enabled: bool) {
    use crate::theme::island::{BORDER, CONTROL, FILL, TEXT, TEXT_SECONDARY};
    p.fill_round_rect(area, size::RADIUS_CONTROL, pal.control, 1.0);
    p.push_clip(area);
    let o = if enabled { 1.0 } else { 0.45 };
    let cy = (area.top + area.bottom) / 2.0;
    let mid = (area.left + area.right) / 2.0;
    // Closed: 150 × 34, with cover art and title.
    let closed = rect(mid - 190.0, cy - 17.0, mid - 40.0, cy + 17.0);
    // Open: 200 × 76 (here the maximum radius shows).
    let open = rect(mid - 10.0, cy - 38.0, mid + 190.0, cy + 38.0);
    for (r, big) in [(closed, false), (open, true)] {
        let h = r.bottom - r.top;
        let radius = crate::island::corner_radius(h, pct);
        p.fill_round_rect(r, radius, FILL, o);
        p.stroke_round_rect(inflate(r, -0.5), (radius - 0.5).max(0.0), BORDER, o, 1.0);
        let art_size = if big { 44.0 } else { 22.0 };
        let pad = (h - art_size) / 2.0;
        let art = rect(r.left + pad, r.top + pad, r.left + pad + art_size, r.top + pad + art_size);
        p.fill_round_rect(art, (art_size / 2.0 * pct as f32 / 100.0).clamp(3.0, art_size / 4.0), CONTROL, o);
        let text_l = art.right + 10.0;
        if big {
            p.text(t!("Now playing"), Font::Label, rect(text_l, cy - 18.0, r.right - 12.0, cy), Align::Left, TEXT, o);
            p.text(t!("Artist"), Font::Caption, rect(text_l, cy, r.right - 12.0, cy + 18.0), Align::Left, TEXT_SECONDARY, o);
        } else {
            p.text(t!("Now playing"), Font::Caption, rect(text_l, r.top, r.right - 10.0, r.bottom), Align::Left, TEXT, o);
        }
    }
    p.pop_clip();
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is cut in any language. It changes the language of the whole
    /// process, so it goes apart: `cargo test -p kyse-ui --lib every_language --
    /// --ignored --test-threads=1`.
    #[test]
    #[ignore]
    fn every_language_fits_settings() {
        let mut bad: Vec<String> = Vec::new();
        let mut cfg = Config::default();
        cfg.removed.clear();
        for lang in kyse_core::Language::ALL {
            kyse_core::i18n::set_language(lang);
            let w = |t: &str| crate::gfx::width(Font::Body, t);
            for page in Page::GROUPS.iter().flat_map(|(_, p)| p.iter().copied()) {
                if w(page.title()) > 200.0 { bad.push(format!("{lang:?} NAV {} {}", w(page.title()), page.title())); }
                for card in page.cards(&cfg, &Live::default()) {
                    for item in card.items {
                        let room = 604.0 - 36.0 - 52.0;
                        if let Item::Choice { choice, .. } = &item {
                            for o in choice.options(&cfg) { if w(&o) > 180.0 { bad.push(format!("{lang:?} OPTION {} {o}", w(&o))); } }
                            if crate::gfx::width(Font::Label, choice.label()) > room - 252.0 { bad.push(format!("{lang:?} TITLE {}", choice.label())); }
                        }
                        if let Some((sub, reserve)) = item.sub_and_reserve() {
                            if lines(Font::Caption, sub, room - reserve) > 2 { bad.push(format!("{lang:?} 3LINES {sub}")); }
                        }
                        match &item {
                            Item::Toggle { label, .. } if crate::gfx::width(Font::Label, label) > room - 80.0 => bad.push(format!("{lang:?} TITLE {label}")),
                            Item::Button { label, .. } if crate::gfx::width(Font::Label, label) > room - 56.0 => bad.push(format!("{lang:?} TITLE {label}")),
                            Item::Module { module, .. } if crate::gfx::width(Font::Label, module.label()) > room - 120.0 => bad.push(format!("{lang:?} TITLE {}", module.label())),
                            Item::Hotkey { shortcut, .. } => {
                                if crate::gfx::width(Font::Label, shortcut.label()) > 604.0 - 52.0 - 252.0 { bad.push(format!("{lang:?} TITLE {}", shortcut.label())); }
                                let k = pretty_hotkey(shortcut.get(&cfg));
                                if w(&k) > 200.0 { bad.push(format!("{lang:?} KEY {k}")); }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
        kyse_core::i18n::set_language(kyse_core::Language::English);
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }

    fn view(cfg: &Config, page: Page, query: &str) -> (Vec<El>, f32) {
        let _ = cfg;
        let v = View { width: DEFAULT_SIZE.0, height: DEFAULT_SIZE.1, page, scroll: 0.0, query, maximized: false, welcome: None, live: &Live::default(), nav_scroll: 0.0, whole_nav: false };
        let mut els = Vec::new();
        let h = walk(cfg, &v, &mut |el| els.push(el));
        (els, h)
    }

    #[test]
    fn the_welcome_walks_its_pages_and_ends() {
        let mut cfg = Config::default();
        cfg.use_preset(Preset::Essentials);
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.resize(DEFAULT_SIZE.0 as i32, DEFAULT_SIZE.1 as i32, 1.0);
        s.start_welcome();
        for step in 0..WELCOME_STEPS {
            assert_eq!(s.welcome.map(|w| w.step), Some(step));
            let (mut rows, mut buttons) = (0, 0);
            let height = walk(&cfg, &s.view(), &mut |el| match el {
                El::Row { .. } => rows += 1,
                El::WelcomeButton { .. } => buttons += 1,
                El::NavItem { .. } | El::SearchBox { .. } => panic!("no sidebar"),
                _ => {}
            });
            assert!(rows > 0 && buttons == if step == 0 { 1 } else { 2 });
            assert!(TOP_BAR + height <= DEFAULT_SIZE.1, "page {step} fits without scrolling: {height}");
            // Enter turns the page: the focus is already on Next.
            assert_eq!(s.on_key(Key::Activate, &cfg), Some(Action::WelcomeStep(true)));
            assert_eq!(s.welcome_step(true), step + 1 == WELCOME_STEPS);
        }
        s.end_welcome();
        assert!(!s.welcoming());
    }

    #[test]
    fn the_welcome_lets_you_pick_by_hand() {
        let mut cfg = Config::default();
        cfg.use_preset(Preset::Essentials);
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.resize(DEFAULT_SIZE.0 as i32, DEFAULT_SIZE.1 as i32, 1.0);
        s.start_welcome();
        s.welcome_step(true);
        let features = |s: &Settings| {
            let mut all = Vec::new();
            walk(&cfg, &s.view(), &mut |el| {
                if let El::Row { item: Item::Feature { module, on }, .. } = el {
                    all.push((module, on));
                }
            });
            all
        };
        assert!(features(&s).is_empty(), "the list starts closed");
        assert_eq!(s.activate(Hit::Expand, &cfg), None);
        let all = features(&s);
        assert_eq!(all.len(), Module::ALL.len());
        assert!(all.contains(&(Module::Island, true)) && all.contains(&(Module::Dock, false)));
        assert!(s.scroll_target > 0.0, "it is scrolled up so it can be seen");
        assert_eq!(s.activate(Hit::Feature(Module::Dock), &cfg), Some(Action::Install(Module::Dock, true)));
        assert_eq!(s.activate(Hit::Feature(Module::Island), &cfg), Some(Action::Install(Module::Island, false)));
    }

    #[test]
    fn the_island_is_optional_in_the_welcome() {
        let mut cfg = Config::default();
        let state = Welcome { step: WELCOME_LOOK, ..Welcome::new() };
        let has = |cfg: &Config, wanted: Field| {
            let cards = welcome_cards(&state, cfg);
            let items = cards.iter().flat_map(|c| &c.items);
            (items.clone().any(|i| matches!(i, Item::Toggle { field, .. } if *field == wanted)), items.clone().any(|i| matches!(i, Item::Positions)))
        };
        assert_eq!(has(&cfg, Field::IslandEnabled), (true, true));
        assert_eq!(has(&cfg, Field::NoticePill), (false, true));
        cfg.island.enabled = false;
        assert_eq!(has(&cfg, Field::IslandEnabled), (true, false));
        assert_eq!(has(&cfg, Field::NoticePill), (true, false));
    }

    #[test]
    fn welcome_shortcuts_come_in_pages_of_five() {
        assert!(Shortcut::ALL.iter().all(|s| WELCOME_SHORTCUTS.contains(s)), "they are all there");
        let cfg = Config::default();
        let pages = welcome_shortcuts(&cfg);
        assert_eq!(pages[0][..3], [Shortcut::CommandBar, Shortcut::ClipboardHistory, Shortcut::Capture]);
        assert!(pages.len() > 1 && pages.iter().rev().skip(1).all(|p| p.len() == KEYS_PER_PAGE));
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.start_welcome();
        for _ in 1..WELCOME_STEPS {
            s.welcome_step(true);
        }
        let shown = |s: &Settings| {
            let mut all = Vec::new();
            walk(&cfg, &s.view(), &mut |el| {
                if let El::Row { item: Item::Hotkey { shortcut, .. }, .. } = el {
                    all.push(shortcut);
                }
            });
            all
        };
        assert_eq!(shown(&s), pages[0]);
        s.activate(Hit::KeysStep(true), &cfg);
        assert_eq!(shown(&s), pages[1]);
        s.activate(Hit::KeysPage(0), &cfg);
        s.activate(Hit::KeysStep(false), &cfg);
        assert_eq!(shown(&s), *pages.last().unwrap(), "it wraps around");
    }

    #[test]
    fn every_field_has_a_row_somewhere() {
        let cfg = Config::default();
        let mut seen = Vec::new();
        for page in Page::ALL {
            for card in page.cards(&cfg, &Live::default()) {
                for item in card.items {
                    if let Item::Toggle { field, .. } = item {
                        seen.push(field);
                    }
                }
            }
        }
        seen.sort_by_key(|f| Field::ALL.iter().position(|a| a == f));
        assert_eq!(seen, Field::ALL.to_vec(), "each option is on a single page");
        assert!(Page::GROUPS.iter().flat_map(|(_, p)| p.iter()).eq(Page::ALL.iter()));
    }

    #[test]
    fn only_the_essentials_cannot_be_removed() {
        let mut cfg = Config::default();
        let live = Live::default();
        for (_, pages) in Page::GROUPS {
            for page in pages {
                assert!(page.visible(&cfg, &live), "{page:?}");
            }
        }
        for module in Module::ALL {
            cfg.set_installed(module, false);
        }
        for (i, (name, pages)) in Page::GROUPS.iter().enumerate() {
            for page in *pages {
                // Without any feature there are no shortcuts to show, and the context menu is
                // where its options are added.
                assert!(page.visible(&cfg, &live) == (i == 0 || i == Page::GROUPS.len() - 1) || matches!(page, Page::Shortcuts | Page::Menu), "{name}: {page:?}");
            }
        }
        // Maintenance is removed tool by tool.
        cfg.set_installed(Module::DiskSpace, true);
        assert!(Page::Disk.visible(&cfg, &live) && !Page::Clean.visible(&cfg, &live));
    }

    #[test]
    fn search_ignores_case_and_accents_and_ranks_titles_first() {
        let cfg = Config::default();
        let found = search(&cfg, &Live::default(), "cámera");
        assert_eq!(found.first().map(|f| f.label.as_str()), Some("Microphone and camera in use"));
        let found = search(&cfg, &Live::default(), "HOT CORNER");
        assert_eq!(found[0].label, "Hot corners");
        assert!(found.iter().any(|f| f.label == "Top left"), "the rows of its card too");
        assert!(search(&cfg, &Live::default(), "   ").is_empty());
        assert!(search(&cfg, &Live::default(), "xyzzy").is_empty());
        // It also searches by the values of a drop-down.
        assert!(search(&cfg, &Live::default(), "task view").iter().any(|f| f.label == "Top left"));
        assert_eq!(fold("Ñandú ÁÉÍÓÚ"), "nandu aeiou");
    }

    #[test]
    fn layout_hits_rows_and_sidebar() {
        let cfg = Config::default();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.visible = true;
        let (els, h) = view(&cfg, Page::Desktop, "");
        assert!(h > 300.0);
        for el in &els {
            if let El::NavItem { rect: r, page, .. } = el {
                assert_eq!(s.hit_test(&cfg, (r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0), Some(Hit::Nav(*page)));
            }
        }
        s.page = Page::Desktop;
        let toggle = els.iter().find_map(|el| match el {
            El::Row { rect, item: Item::Toggle { field: Field::HotCorners, .. }, .. } => Some(*rect),
            _ => None,
        });
        let r = toggle.expect("corners row");
        assert_eq!(s.hit_test(&cfg, r.right - 40.0, (r.top + r.bottom) / 2.0), Some(Hit::Toggle(Field::HotCorners)));
        // The corners are off by default: their drop-downs don't respond.
        let corner = els.iter().find_map(|el| match el {
            El::Row { rect, item: Item::Choice { choice: Choice::Corner(_), .. }, .. } => Some(*rect),
            _ => None,
        });
        let c = corner.unwrap();
        assert_eq!(s.hit_test(&cfg, c.right - 40.0, (c.top + c.bottom) / 2.0), None);
    }

    /// Pictures of the pages in target/photos, to look at them without opening
    /// windows: `cargo test -p kyse-ui --lib photos -- --ignored`.
    #[test]
    #[ignore]
    fn photos_of_settings() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.removed.clear();
        let mut gfx = Gfx::new(96.0).unwrap();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.visible = true;
        for dark in [true, false] {
            let pal = Palette::new(dark, crate::gfx::rgba(0.4, 0.6, 1.0, 1.0));
            for page in Page::ALL {
                s.show_page(page);
                s.resize(1000, 700, 1.0);
                s.render(&mut gfx, &cfg, &pal);
                s.resize(1000, (s.content_h + 80.0).clamp(700.0, 4000.0) as i32, 1.0);
                s.render(&mut gfx, &cfg, &pal);
                s.surface.save(&dir.join(format!("settings-{page:?}-{}.bmp", if dark { "dark" } else { "light" })));
            }
        }
    }

    /// The Features page for the README: in target/photos (`photo_for_the_readme --
    /// --ignored --test-threads=1`).
    #[test]
    #[ignore]
    fn features_photo_for_the_readme() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut cfg = Config::default();
        cfg.removed.clear();
        cfg.appearance.theme = kyse_core::UiTheme::KyseDark;
        let pal = Palette::with(&cfg.appearance);
        let mut gfx = Gfx::new(192.0).unwrap();
        for (language, name) in [(kyse_core::Language::Spanish, "es"), (kyse_core::Language::English, "en")] {
            kyse_core::i18n::set_language(language);
            let mut s = Settings::new(HWND::default(), &cfg).unwrap();
            s.visible = true;
            s.show_page(Page::Features);
            s.resize(2000, 1360, 2.0);
            s.render(&mut gfx, &cfg, &pal);
            s.surface.save(&dir.join(format!("readme-features-{name}.bmp")));
        }
    }

    /// What each frame and each mouse move cost, page by page: `cargo test -p
    /// kyse-ui --lib cost_of -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn cost_of_settings() {
        let mut cfg = Config::default();
        cfg.removed.clear();
        let mut gfx = Gfx::new(96.0).unwrap();
        let pal = Palette::new(true, crate::gfx::rgba(0.4, 0.6, 1.0, 1.0));
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.visible = true;
        s.resize(1000, 700, 1.0);
        let time = |f: &mut dyn FnMut()| {
            f(); // so the caches don't count
            let start = Instant::now();
            for _ in 0..50 {
                f();
            }
            start.elapsed().as_secs_f64() * 1e6 / 50.0
        };
        println!("{:<14}{:>10}{:>10}{:>10} us", "page", "mouse", "draw", "readers");
        for page in Page::ALL {
            s.show_page(page);
            let hit = time(&mut || {
                std::hint::black_box(s.hit_test(&cfg, 600.0, 400.0));
            });
            let draw = time(&mut || s.render(&mut gfx, &cfg, &pal));
            let acc = time(&mut || s.update_accessibility(&cfg));
            println!("{:<14}{hit:>10.0}{draw:>10.0}{acc:>10.0}", format!("{page:?}"));
        }
    }

    /// The longest list (the mouse buttons), in a short window.
    #[test]
    #[ignore]
    fn photos_of_the_longest_menu() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let cfg = Config::default();
        let mut gfx = Gfx::new(96.0).unwrap();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.visible = true;
        s.show_page(Page::Input);
        s.resize(1000, 640, 1.0);
        s.open_menu(Choice::MouseButton(true), &cfg);
        s.menu_alpha = 1.0;
        s.render(&mut gfx, &cfg, &Palette::new(true, crate::gfx::rgba(0.4, 0.6, 1.0, 1.0)));
        s.surface.save(&dir.join("long-menu.bmp"));
    }

    /// A repeated icon doesn't help to find anything.
    #[test]
    fn icons_are_not_repeated() {
        fn unique(place: &str, icons: impl IntoIterator<Item = (char, String)>, problems: &mut Vec<String>) {
            let mut seen = std::collections::HashMap::new();
            for (icon, name) in icons {
                if let Some(other) = seen.insert(icon, name.clone()) {
                    problems.push(format!("{place}: “{other}” and “{name}” ({:X})", icon as u32));
                }
            }
        }
        let mut cfg = Config::default();
        cfg.removed.clear();
        let live = Live::default();
        let mut problems = Vec::new();
        unique("pages", Page::ALL.iter().filter_map(|p| Some((p.icon()?, format!("{p:?}")))), &mut problems);
        unique("features", Module::ALL.iter().map(|&m| (module_icon(m), format!("{m:?}"))), &mut problems);
        unique("shortcuts", Shortcut::ALL.iter().map(|&s| (shortcut_glyph(s), format!("{s:?}"))), &mut problems);
        for page in Page::ALL {
            let rows = page.all_cards(&cfg, &live).into_iter().flat_map(|c| c.items).filter_map(|item| {
                Some(match item {
                    Item::Toggle { icon, label, .. } | Item::Button { icon, label, .. } => (icon, label.to_string()),
                    Item::Choice { choice, icon, .. } => (icon?, choice.label().to_string()),
                    Item::Slider { slider, icon } => (icon, slider.label().to_string()),
                    _ => return None,
                })
            });
            unique(page.title(), rows, &mut problems);
        }
        assert!(problems.is_empty(), "\n{}", problems.join("\n"));
    }

    #[test]
    fn history_and_reveal() {
        let cfg = Config::default();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.go(Page::Island);
        s.go(Page::Desktop);
        s.history(true);
        assert_eq!(s.page, Page::Island);
        s.history(false);
        assert_eq!(s.page, Page::Desktop);
        assert!(s.forward.is_empty());
        // A result opens its page and leaves the row highlighted.
        let found = search(&cfg, &Live::default(), "headphones with their")[0].key;
        s.reveal(found, &cfg);
        assert_eq!(s.page, Page::Island);
        assert_eq!(s.flash.map(|(k, _)| k), Some(found));
        assert_eq!(s.back.last(), Some(&Page::Desktop));
    }

    #[test]
    fn typing_searches_and_keyboard_walks() {
        let cfg = Config::default();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.visible = true;
        // Typing without focus starts a search; space alone doesn't.
        assert_eq!(s.on_char(' ', &cfg), None);
        assert!(s.query.is_empty());
        s.on_char('b', &cfg);
        s.on_char('l', &cfg);
        assert_eq!(s.searching, Some(Typing::Settings));
        assert_eq!(s.query, "bl");
        s.on_char('\u{8}', &cfg);
        assert_eq!(s.query, "b");
        s.on_key(Key::Escape, &cfg);
        assert!(s.query.is_empty());
        // The focus goes through the search box, the pages and then the controls.
        s.searching = None;
        s.focus = None;
        s.on_key(Key::Next, &cfg);
        assert_eq!(s.focus, Some(Hit::Search));
        s.on_key(Key::Next, &cfg);
        assert_eq!(s.focus, Some(Hit::Nav(Page::General)));
        s.show_page(Page::Power);
        s.focus = Some(Hit::Toggle(Field::KeepAwake));
        assert_eq!(s.on_key(Key::Activate, &cfg), Some(Action::Toggle(Field::KeepAwake)));
        s.focus = Some(Hit::Open(Choice::AwakeFor));
        assert_eq!(s.on_key(Key::Right, &cfg), Some(Action::Step(Choice::AwakeFor, true)));
        assert_eq!(s.on_key(Key::Activate, &cfg), None);
        assert!(s.menu.is_some(), "Enter opens the menu");
        s.on_key(Key::Next, &cfg);
        assert_eq!(s.on_key(Key::Activate, &cfg), Some(Action::Choose(Choice::AwakeFor, 1)));
    }

    #[test]
    fn every_shortcut_can_be_changed_and_bad_combos_are_refused() {
        use kyse_core::shortcuts::{ALT, CTRL, WIN};
        let cfg = Config::default();
        let mut rows = Vec::new();
        for page in Page::ALL {
            for card in page.cards(&cfg, &Live::default()) {
                rows.extend(card.items.iter().filter_map(|i| match i {
                    Item::Hotkey { shortcut, .. } => Some(*shortcut),
                    _ => None,
                }));
            }
        }
        rows.sort_by_key(|s| Shortcut::ALL.iter().position(|x| x == s));
        assert_eq!(rows, Shortcut::ALL.to_vec(), "one row per shortcut");

        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        assert_eq!(s.activate(Hit::Hotkey(Shortcut::MuteMic), &cfg), Some(Action::Capture(Some(Shortcut::MuteMic))));
        assert!(s.capturing());
        // Only modifiers: it keeps waiting, without complaint.
        assert_eq!(s.on_capture_key(0x12, ALT, &cfg), None);
        assert!(s.capture_msg.is_none());
        // Apps use Ctrl+C; Win+Alt+P already belongs to "Pin window".
        assert_eq!(s.on_capture_key(0x43, CTRL, &cfg), None);
        assert!(s.capture_msg.is_some() && s.capturing());
        assert_eq!(s.on_capture_key(0x50, WIN | ALT, &cfg), None);
        assert!(s.capture_msg.clone().unwrap().contains("Pin"));
        assert_eq!(s.on_capture_key(0x4B, CTRL | ALT, &cfg), Some(Action::SetHotkey(Shortcut::MuteMic, CTRL | ALT, 0x4B)));
        assert!(!s.capturing());
        // Esc cancels and Backspace goes back to the default.
        s.activate(Hit::Hotkey(Shortcut::CropLock), &cfg);
        assert_eq!(s.on_capture_key(0x1B, 0, &cfg), Some(Action::Capture(None)));
        s.activate(Hit::Hotkey(Shortcut::CropLock), &cfg);
        assert_eq!(s.on_capture_key(0x08, 0, &cfg), Some(Action::ResetHotkey(Shortcut::CropLock)));
        // A click elsewhere cancels too.
        s.activate(Hit::Hotkey(Shortcut::CropLock), &cfg);
        s.on_click(1.0, 1.0, &cfg);
        assert!(!s.capturing());
    }

    #[test]
    fn expanders_nest_their_options_without_repeating_titles() {
        let cfg = Config::default();
        let s = Settings::new(HWND::default(), &cfg).unwrap();
        for page in [Page::Desktop, Page::Power] {
            let view = View { page, ..s.view() };
            let (mut titles, mut nested, mut rows) = (Vec::new(), 0, Vec::new());
            walk(&cfg, &view, &mut |el| match el {
                El::CardTitle { text, .. } => titles.push(text),
                El::Nested(_) => nested += 1,
                El::Row { rect, item, .. } => rows.push((rect.left, matches!(item, Item::Choice { .. }))),
                _ => {}
            });
            assert!(titles.is_empty(), "{page:?}: no titles that repeat the row ({titles:?})");
            assert!(nested >= 1, "{page:?}: there is an indented area");
            let header_left = rows[0].0;
            assert!(rows.iter().filter(|(_, choice)| *choice).all(|(left, _)| *left > header_left), "{page:?}: indented options");
        }
    }

    #[test]
    fn accessibility_snapshot_names_controls_and_acts() {
        use crate::uia::{Role, ACT, FOCUS};
        let mut cfg = Config::default();
        cfg.keep_awake.enabled = true;
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.show_page(Page::Power);
        s.update_accessibility(&cfg);
        let nodes = s.acc.lock().unwrap().nodes.clone();
        let find = |name: &str| nodes.iter().position(|n| n.name == name).unwrap_or_else(|| panic!("{name} is missing"));
        let awake = find("Keep awake");
        assert_eq!(nodes[awake].role, Role::Toggle(true));
        assert_eq!(nodes[awake].help, "Stops the PC from going to sleep");
        let duration = find("Duration");
        assert!(matches!(&nodes[duration].role, Role::Combo { expanded: false, .. }));
        let nav = nodes.iter().position(|n| n.name == "Power and screen" && n.role != Role::Heading).expect("the page in the sidebar");
        assert_eq!(nodes[nav].role, Role::ListItem { selected: true });
        assert!(matches!(nodes[find("Search settings")].role, Role::Edit(_)));
        assert!(nodes[find("Close")].enabled, "the window buttons have a name");
        // What the reader asks for becomes the same actions as a click.
        assert_eq!(s.on_uia(awake, ACT, &cfg), Some(Action::Toggle(Field::KeepAwake)));
        assert_eq!(s.on_uia(duration, FOCUS, &cfg), None);
        assert_eq!(s.focus, Some(Hit::Open(Choice::AwakeFor)));
        assert_eq!(s.on_uia(duration, ACT, &cfg), None);
        assert!(s.menu.is_some(), "expanding opens the menu");
        s.update_accessibility(&cfg);
        let nodes = s.acc.lock().unwrap().nodes.clone();
        assert!(matches!(&nodes[duration].role, Role::Combo { expanded: true, .. }));
        let option = nodes.iter().rposition(|n| n.name == "30 min").expect("the menu's options are in the snapshot");
        assert_eq!(s.on_uia(option, ACT, &cfg), Some(Action::Choose(Choice::AwakeFor, 1)));
        assert_eq!(s.on_uia(usize::MAX, ACT, &cfg), None);
    }

    /// Really still: if something never finished moving, Settings would draw
    /// nonstop while it is open.
    #[test]
    fn every_page_comes_to_rest() {
        let mut cfg = Config::default();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.visible = true;
        let rests = |s: &mut Settings, cfg: &Config, what: &str| {
            let frames = (0..600).take_while(|_| s.tick(1.0 / 60.0, cfg).is_some()).count();
            assert!(frames < 600, "{what} never stops moving");
        };
        for page in Page::ALL {
            s.show_page(page);
            s.cursor_x = 600.0;
            s.on_wheel(-40.0, &cfg);
            rests(&mut s, &cfg, &format!("{page:?}"));
        }
        cfg.use_preset(Preset::Everything);
        rests(&mut s, &cfg, "all the features");
        s.start_welcome();
        rests(&mut s, &cfg, "the welcome");
    }

    #[test]
    fn the_features_page_has_its_own_search() {
        let cfg = Config::default();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.resize(DEFAULT_SIZE.0 as i32, DEFAULT_SIZE.1 as i32, 1.0);
        s.visible = true;
        s.show_page(Page::Features);
        let rows = |s: &Settings| {
            let (mut titles, mut found) = (Vec::new(), Vec::new());
            walk(&cfg, &s.view(), &mut |el| match el {
                El::CardTitle { text, .. } => titles.push(text),
                El::Row { item: Item::Module { module, .. }, .. } => found.push(module),
                _ => {}
            });
            (titles, found)
        };
        assert_eq!(rows(&s).1.len(), Module::ALL.len());
        // Typing on this page goes to its search box, not the sidebar's.
        "screenshot".chars().for_each(|c| {
            s.on_char(c, &cfg);
        });
        assert_eq!((s.query.as_str(), s.live.filter.as_str()), ("", "screenshot"));
        assert_eq!(s.focus, Some(Hit::Filter));
        let (titles, found) = rows(&s);
        assert_eq!((titles, found[0]), (vec!["Related"], Module::Capture));
        // What is exact, apart and first.
        s.live.filter = "mac".into();
        assert_eq!(rows(&s).0, ["Matches", "Related"]);
        s.live.filter = "zzzz".into();
        assert_eq!(rows(&s), (Vec::new(), Vec::new()));
        // Esc clears it; going to another page does too.
        s.on_key(Key::Escape, &cfg);
        assert_eq!(rows(&s).1.len(), Module::ALL.len());
        s.live.filter = "capture".into();
        s.go(Page::General);
        assert!(s.live.filter.is_empty());
        // The one in the sidebar also finds what is related.
        assert!(search(&cfg, &s.live, "screenshot").iter().any(|f| f.label == Module::Capture.label()));
    }

    #[test]
    fn features_are_grouped_once_per_category() {
        let cards = module_cards(|module| Item::Module { module, installed: true });
        let titles: std::collections::HashSet<_> = cards.iter().map(|c| c.title).collect();
        assert_eq!(titles.len(), cards.len(), "no title is repeated");
        assert_eq!(cards.iter().map(|c| c.items.len()).sum::<usize>(), Module::ALL.len(), "they are all there");
    }

    #[test]
    fn keyboard_and_readers_reach_every_page() {
        let mut cfg = Config::default();
        cfg.removed.clear();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        let shown = |s: &Settings, page: Page| {
            let mut seen = None;
            walk(&cfg, &s.view(), &mut |el| {
                if let El::NavItem { rect, page: p, .. } = el {
                    if p == page {
                        seen = Some(rect);
                    }
                }
            });
            seen.is_some_and(|r| r.top >= NAV_EDGE && r.bottom <= s.height)
        };
        let order = s.focus_order(&cfg);
        for page in Page::ALL {
            assert!(order.contains(&Hit::Nav(page)), "{page:?} can be reached with the keyboard");
            s.focus = Some(Hit::Nav(page));
            s.scroll_into_view(&cfg);
            assert!(shown(&s, page), "{page:?}: focused, it is visible");
        }
        // What doesn't peek out is reported to readers as off screen.
        s.nav_scroll = 0.0;
        s.update_accessibility(&cfg);
        let nodes = s.acc.lock().unwrap().nodes.clone();
        let hidden = |name: &str| nodes.iter().find(|n| n.name == name).map(|n| n.offscreen);
        assert_eq!(hidden("Uninstall"), Some(true));
        assert_eq!(hidden("General"), Some(false));
        // Reaching a page some other way also shows it in the list.
        s.resize(940, 680, 1.0);
        s.show_page(Page::Uninstall);
        s.render(&mut Gfx::new(96.0).unwrap(), &cfg, &Palette::new(true, crate::gfx::rgba(0.4, 0.6, 1.0, 1.0)));
        assert!(shown(&s, Page::Uninstall));
    }

    #[test]
    fn clicking_a_result_reveals_its_row() {
        let cfg = Config::default();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.visible = true;
        s.page = Page::Desktop;
        for ch in "camera".chars() {
            s.on_char(ch, &cfg);
        }
        let mut result = None;
        let view = s.view();
        walk(&cfg, &view, &mut |el| {
            if let El::Result { rect, index: 0, .. } = el {
                result = Some(rect);
            }
        });
        let r = result.expect("there is a result");
        let (x, y) = ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        assert_eq!(s.hit_test(&cfg, x, y), Some(Hit::Result(0)), "result in {r:?}");
        s.on_click(x, y, &cfg);
        assert_eq!(s.page, Page::Island);
        assert!(s.flash.is_some());
    }

    #[test]
    fn a_page_is_found_by_its_name() {
        let mut cfg = Config::default();
        cfg.removed.clear();
        let first = |cfg: &Config, query| search(cfg, &Live::default(), query).into_iter().next().map(|f| (f.key.page, f.key.card));
        assert_eq!(first(&cfg, "uninstall"), Some((Page::Uninstall, WHOLE_PAGE)));
        assert_eq!(first(&cfg, "mouse"), Some((Page::Input, WHOLE_PAGE)));
        // This one already has a row with its name.
        assert!(first(&cfg, "hot corners").is_some_and(|(page, card)| page == Page::Desktop && card != WHOLE_PAGE));
        // And if the feature was removed, there is no page to go to.
        cfg.removed.push(Module::Uninstaller);
        assert_eq!(first(&cfg, "uninstall").map(|(page, _)| page), Some(Page::Features));
    }

    #[test]
    fn pinned_windows_card_lists_and_releases() {
        let cfg = Config::default();
        assert!(matches!(pinned_items(&cfg, &[])[..], [Item::Note(_)]), "without windows, a note");
        let pinned = vec![
            PinnedWindow { id: 7, app: "Notepad".into(), title: "notes.txt".into() },
            PinnedWindow { id: 9, app: "Calculator".into(), title: "Calculator".into() },
        ];
        let items = pinned_items(&cfg, &pinned);
        assert_eq!(items.len(), 3, "two windows and Release all");
        assert!(matches!(items[2], Item::Button { action: Action::Unpin(None), .. }));
        let live = Live { pinned: pinned.clone(), ..Live::default() };
        assert_eq!(search(&cfg, &live, "notep")[0].label, "Notepad");
        // Each row's Release button answers with its window.
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.set_pinned(pinned);
        s.page = Page::Windows;
        let mut button = None;
        let view = s.view();
        walk(&cfg, &view, &mut |el| {
            if let El::Row { rect, item: Item::Pinned { id: 9, .. }, .. } = el {
                button = Some(release_rect(rect));
            }
        });
        let b = button.expect("calculator row");
        assert_eq!(s.hit_test(&cfg, (b.left + b.right) / 2.0, (b.top + b.bottom) / 2.0), Some(Hit::Command(Action::Unpin(Some(9)))));
    }

    #[test]
    fn maintenance_buttons_win_over_their_row() {
        use crate::maint::{CleanRow, DiskEntry, DiskView};
        let cfg = Config::default();
        let mut s = Settings::new(HWND::default(), &cfg).unwrap();
        s.set_maint(MaintView {
            clean: vec![CleanRow { label: "Temporary files".into(), size: Some(1 << 30), selected: true, ..Default::default() }],
            disk: Some(DiskView {
                path: "C:\\".into(),
                total: 300,
                entries: vec![
                    DiskEntry { name: "Users".into(), size: 200, is_dir: true, items: 9 },
                    DiskEntry { name: "big.iso".into(), size: 100, is_dir: false, items: 0 },
                ],
                ..Default::default()
            }),
            ..Default::default()
        });
        // Cleanup: the Clean button and the category's row.
        s.show_page(Page::Clean);
        assert_eq!(s.take_opened(), Some(MaintPage::Clean), "it tells once when opening");
        assert_eq!(s.take_opened(), None);
        let (mut clean_btn, mut row) = (None, None);
        let view = s.view();
        walk(&cfg, &view, &mut |el| match el {
            El::MaintButton { rect, action: Action::Maint(MaintAction::Clean), .. } => clean_btn = Some(rect),
            El::Row { rect, item: Item::Maint(MaintRow::Clean { .. }), .. } => row = Some(rect),
            _ => {}
        });
        let center = |r: Rect| ((r.left + r.right) / 2.0, (r.top + r.bottom) / 2.0);
        let (x, y) = center(clean_btn.expect("Clean button"));
        assert_eq!(s.hit_test(&cfg, x, y), Some(Hit::Command(Action::Maint(MaintAction::Clean))));
        let r = row.expect("temporary files row");
        assert_eq!(s.hit_test(&cfg, r.left + 40.0, (r.top + r.bottom) / 2.0), Some(Hit::Command(Action::Maint(MaintAction::ToggleClean(0)))));
        // Disk: the map's block goes into the folder and the row's bin sends it to the
        // Recycle Bin.
        s.show_page(Page::Disk);
        let (mut tile, mut recycle) = (None, None);
        let view = s.view();
        walk(&cfg, &view, &mut |el| match el {
            El::MaintButton { rect, action: Action::Maint(MaintAction::DiskEnter(0)), kind: ButtonKind::Tile { .. } } => tile = Some(rect),
            El::MaintButton { rect, action: Action::Maint(MaintAction::DiskRecycle(1)), .. } => recycle = Some(rect),
            _ => {}
        });
        let (x, y) = center(tile.expect("Users block"));
        assert_eq!(s.hit_test(&cfg, x, y), Some(Hit::Command(Action::Maint(MaintAction::DiskEnter(0)))));
        let (x, y) = center(recycle.expect("bin of big.iso"));
        assert_eq!(s.hit_test(&cfg, x, y), Some(Hit::Command(Action::Maint(MaintAction::DiskRecycle(1)))));
        // The list of pages doesn't fit at the usual height: the wheel moves it.
        let last_visible = |s: &Settings| {
            let mut seen = false;
            let view = s.view();
            walk(&cfg, &view, &mut |el| seen |= matches!(el, El::NavItem { page: Page::Uninstall, .. }));
            seen
        };
        assert!(!last_visible(&s), "at a height of 680, Uninstall is below");
        s.cursor_x = 20.0;
        s.on_wheel(-10.0, &cfg);
        assert!(s.nav_scroll > 0.0);
        assert!(last_visible(&s), "scrolled, it is visible");
        // At any height, the list reaches the edge: no gaps.
        for scroll in 0..60 {
            s.nav_scroll = scroll as f32;
            let mut first = f32::MAX;
            walk(&cfg, &s.view(), &mut |el| {
                if let El::NavItem { rect, .. } | El::GroupHeader { rect, .. } = el {
                    first = first.min(rect.top);
                }
            });
            assert!(first <= NAV_TOP + 2.0, "a {scroll}: {first}");
        }
        // Without data yet, the pages aren't empty.
        let empty = Live::default();
        for page in [Page::Clean, Page::Disk, Page::Performance] {
            assert!(page.visible(&cfg, &empty), "{page:?}");
        }
    }

    /// A picture of Settings with each color theme.
    #[test]
    #[ignore]
    fn photos_of_themes() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/photos");
        std::fs::create_dir_all(&dir).unwrap();
        let mut gfx = Gfx::new(96.0).unwrap();
        for theme in kyse_core::UiTheme::ALL {
            let mut cfg = Config::default();
            cfg.appearance.theme = theme;
            let mut s = Settings::new(HWND::default(), &cfg).unwrap();
            s.visible = true;
            s.show_page(Page::Appearance);
            s.resize(1000, 700, 1.0);
            s.open_menu(Choice::UiTheme, &cfg);
            s.menu_alpha = 1.0;
            s.render(&mut gfx, &cfg, &Palette::with(&cfg.appearance));
            s.surface.save(&dir.join(format!("theme-{theme:?}.bmp")));
        }
    }

    #[test]
    fn menu_stays_inside_the_window() {
        let cfg = Config::default();
        let low = Menu { choice: Choice::Corner(Corner::BottomRight), anchor: rect(500.0, 640.0, 720.0, 672.0), highlight: None };
        let (r, rows) = menu_layout(&low, &cfg, 680.0);
        assert!(r.bottom <= 680.0 && r.top >= 8.0, "{r:?}");
        assert_eq!(rows.len(), kyse_core::CornerAction::ALL.len());
    }
}
