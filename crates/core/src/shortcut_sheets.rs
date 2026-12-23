//! Shortcut cheat sheet: the most useful ones of the most common apps, in
//! groups. For the rest, Kyse reads the ones in the window's menu (if it has
//! one) and adds the Windows ones.

pub type Group = (&'static str, &'static [(&'static str, &'static str)]);

const BROWSER: &[Group] = &[
    (
        n!("Tabs"),
        &[
            ("Ctrl+T", n!("New tab")),
            ("Ctrl+W", n!("Close tab")),
            ("Ctrl+Shift+T", n!("Reopen the closed one")),
            ("Ctrl+Tab", n!("Next tab")),
            ("Ctrl+1…8", n!("Go to that tab")),
            ("Ctrl+9", n!("Last tab")),
        ],
    ),
    (
        n!("Page"),
        &[
            ("Ctrl+L", n!("Go to the address bar")),
            ("Ctrl+F", n!("Find on page")),
            ("Ctrl+R", n!("Reload")),
            ("Alt+←", n!("Back")),
            ("Ctrl+D", n!("Add to favorites")),
            ("Ctrl+0", n!("Normal size")),
        ],
    ),
    (
        n!("Windows|app windows"),
        &[
            ("Ctrl+N", n!("New window")),
            ("Ctrl+Shift+N", n!("Private window")),
            ("Ctrl+H", n!("History")),
            ("Ctrl+J", n!("Downloads")),
            ("F12", n!("Developer tools")),
        ],
    ),
];

const EXPLORER: &[Group] = &[
    (
        n!("Move around"),
        &[
            ("Alt+↑", n!("Parent folder")),
            ("Alt+←", n!("Back")),
            ("Ctrl+L", n!("Type a path")),
            ("Ctrl+F", n!("Search")),
            ("Ctrl+T", n!("New tab")),
            ("Ctrl+W", n!("Close tab")),
        ],
    ),
    (
        n!("Files"),
        &[
            ("F2", n!("Rename")),
            ("Ctrl+Shift+N", n!("New folder")),
            ("Alt+Enter", n!("Properties")),
            ("Ctrl+Shift+C", n!("Copy as path")),
            ("Shift+Del", n!("Delete without recycle bin")),
            ("Ctrl+Z", n!("Undo")),
        ],
    ),
    (
        n!("View"),
        &[("Alt+P", n!("Preview pane")), ("Ctrl+Shift+6", n!("Details")), ("Ctrl+wheel", n!("Icon size")), ("F11", n!("Full screen"))],
    ),
];

const VSCODE: &[Group] = &[
    (
        "General",
        &[
            ("Ctrl+P", n!("Open file")),
            ("Ctrl+Shift+P", n!("Command palette")),
            ("Ctrl+B", n!("Sidebar")),
            ("Ctrl+`", "Terminal"),
            ("Ctrl+,", n!("Settings")),
        ],
    ),
    (
        n!("Edit"),
        &[
            ("Ctrl+D", n!("Next match")),
            ("Alt+↑ ↓", n!("Move the line")),
            ("Shift+Alt+↓", n!("Duplicate the line")),
            ("Ctrl+Shift+K", n!("Delete the line")),
            ("Ctrl+/", n!("Comment")),
            ("Shift+Alt+F", n!("Format")),
        ],
    ),
    (
        n!("Code"),
        &[
            ("F12", n!("Go to definition")),
            ("Shift+F12", n!("References")),
            ("F2", n!("Rename")),
            ("Ctrl+.", n!("Quick fixes")),
            ("Ctrl+Shift+F", n!("Search everywhere")),
        ],
    ),
];

const OFFICE: &[Group] = &[
    (
        n!("Text"),
        &[
            ("Ctrl+N", n!("Bold")),
            ("Ctrl+K", n!("Italic")),
            ("Ctrl+S", n!("Underline")),
            ("Ctrl+Shift+V", n!("Paste text only")),
            ("Shift+F3", n!("Change case")),
        ],
    ),
    (
        n!("Document"),
        &[
            ("Ctrl+S", n!("Save")),
            ("F12", n!("Save as")),
            ("Ctrl+B", n!("Search")),
            ("Ctrl+L", n!("Replace")),
            ("Ctrl+P", n!("Print")),
            ("Ctrl+Z / Ctrl+Y", n!("Undo / redo")),
        ],
    ),
];

/// In English (and in the languages that use its shortcuts).
const OFFICE_EN: &[Group] = &[
    (
        n!("Text"),
        &[
            ("Ctrl+B", n!("Bold")),
            ("Ctrl+I", n!("Italic")),
            ("Ctrl+U", n!("Underline")),
            ("Ctrl+Shift+V", n!("Paste text only")),
            ("Shift+F3", n!("Change case")),
        ],
    ),
    (
        n!("Document"),
        &[
            ("Ctrl+S", n!("Save")),
            ("F12", n!("Save as")),
            ("Ctrl+F", n!("Search")),
            ("Ctrl+H", n!("Replace")),
            ("Ctrl+P", n!("Print")),
            ("Ctrl+Z / Ctrl+Y", n!("Undo / redo")),
        ],
    ),
];

/// Office changes its shortcuts with the language: where they aren't known,
/// only the ones that are the same in all.
const OFFICE_ANY: &[Group] = &[(
    n!("Document"),
    &[
        ("Ctrl+Shift+V", n!("Paste text only")),
        ("Shift+F3", n!("Change case")),
        ("F12", n!("Save as")),
        ("Ctrl+P", n!("Print")),
        ("Ctrl+Z / Ctrl+Y", n!("Undo / redo")),
    ],
)];

const EXCEL: &[Group] = &[
    (
        n!("Cells"),
        &[
            ("F2", n!("Edit the cell")),
            ("Alt+Enter", n!("Line break in the cell")),
            ("Ctrl+;", n!("Today's date")),
            ("Ctrl+1", n!("Format cells")),
            ("Alt+=", n!("AutoSum")),
            ("F4", n!("Lock the reference ($)")),
        ],
    ),
    (
        n!("Move around"),
        &[
            ("Ctrl+arrows", n!("To the end of the data")),
            ("Ctrl+Home", n!("Cell A1")),
            ("Ctrl+PgDn", n!("Next sheet")),
            (n!("Ctrl+Space"), n!("Whole column")),
            ("Shift+Space", n!("Whole row")),
        ],
    ),
    (
        n!("Data"),
        &[("Ctrl+Shift+L", n!("Filters")), ("Ctrl+T", n!("Convert to table")), ("Ctrl+E", n!("Flash fill"))],
    ),
];

const TERMINAL: &[Group] = &[
    (
        n!("Tabs"),
        &[
            ("Ctrl+Shift+T", n!("New tab")),
            ("Ctrl+Shift+W", n!("Close tab")),
            ("Ctrl+Tab", n!("Next tab")),
            ("Alt+Shift+D", n!("Split the pane")),
        ],
    ),
    (
        n!("Text"),
        &[
            ("Ctrl+Shift+C", n!("Copy")),
            ("Ctrl+Shift+V", n!("Paste")),
            ("Ctrl+Shift+F", n!("Search")),
            ("Ctrl+wheel", n!("Text size")),
            ("Ctrl+,", n!("Settings")),
        ],
    ),
];

const NOTEPAD: &[Group] = &[
    (
        n!("File"),
        &[("Ctrl+N", n!("New tab")), ("Ctrl+S", n!("Save")), ("Ctrl+Shift+S", n!("Save as")), ("Ctrl+W", n!("Close tab"))],
    ),
    (
        n!("Edit"),
        &[("Ctrl+F", n!("Search")), ("Ctrl+H", n!("Replace")), ("Ctrl+S", n!("Go to line")), ("F5", n!("Date and time")), ("Ctrl+wheel", "Zoom")],
    ),
];

const CHAT: &[Group] = &[
    (
        "Chats",
        &[
            ("Ctrl+K", n!("Find or jump to a chat")),
            ("Alt+↑ ↓", n!("Previous or next chat")),
            ("Shift+Enter", n!("Line break")),
            ("Ctrl+Shift+M", n!("Mute the microphone")),
            ("Esc", n!("Mark as read")),
        ],
    ),
];

const SPOTIFY: &[Group] = &[
    (
        n!("Music"),
        &[
            ("Space", n!("Play or pause")),
            ("Ctrl+→", n!("Next")),
            ("Ctrl+←", n!("Previous")),
            ("Ctrl+↑ ↓", n!("Volume")),
            ("Ctrl+S", n!("Shuffle")),
            ("Ctrl+R", n!("Repeat")),
            ("Ctrl+K", n!("Search")),
        ],
    ),
];

/// The Windows ones, which work in any app.
pub const WINDOWS: &[Group] = &[
    (
        "Windows",
        &[
            ("Win+V", n!("Clipboard history")),
            ("Win+Shift+S", n!("Capture an area")),
            ("Win+.", n!("Emoji and symbols")),
            ("Win+D", n!("See the desktop")),
            ("Win+←→↑", n!("Snap the window")),
            ("Win+Shift+←→", n!("Window to the other screen")),
            ("Alt+F4", n!("Close window")),
            ("Win+Tab", n!("Task view")),
            ("Ctrl+Win+←→", n!("Virtual desktop")),
        ],
    ),
];

/// Nice name and shortcuts of an app, by the name of its executable.
pub fn for_app(exe_stem: &str) -> Option<(&'static str, &'static [Group])> {
    let found = match exe_stem.to_ascii_lowercase().as_str() {
        "chrome" => ("Chrome", BROWSER),
        "msedge" => ("Edge", BROWSER),
        "firefox" => ("Firefox", BROWSER),
        "brave" => ("Brave", BROWSER),
        "opera" | "opera_gx" => ("Opera", BROWSER),
        "vivaldi" => ("Vivaldi", BROWSER),
        "explorer" => (t!("File Explorer|in a sentence"), EXPLORER),
        "code" | "code - insiders" | "cursor" | "windsurf" => ("VS Code", VSCODE),
        "winword" => ("Word", office()),
        "powerpnt" => ("PowerPoint", office()),
        "excel" => ("Excel", EXCEL),
        "windowsterminal" | "wt" => ("Terminal", TERMINAL),
        "notepad" => (t!("Notepad|in a sentence"), NOTEPAD),
        "discord" => ("Discord", CHAT),
        "slack" => ("Slack", CHAT),
        "ms-teams" | "teams" => ("Teams", CHAT),
        "whatsapp" | "whatsapp.root" => ("WhatsApp", CHAT),
        "spotify" => ("Spotify", SPOTIFY),
        _ => return None,
    };
    Some(found)
}

/// The Office ones, which depend on its language: Kyse's is assumed.
fn office() -> &'static [Group] {
    use crate::Language::*;
    match crate::i18n::language() {
        Spanish => OFFICE,
        English | Russian | Chinese | Japanese => OFFICE_EN,
        Portuguese | French | German | Italian => OFFICE_ANY,
    }
}

/// The keys of a shortcut in the tables, with their names in the chosen
/// language.
pub fn keys(text: &str) -> String {
    let mut out = text.to_string();
    if crate::i18n::language() == crate::Language::Spanish {
        for (from, to) in [("Shift", "Mayús"), ("Del", "Supr"), ("Enter", "Intro"), ("Home", "Inicio"), ("PgDn", "Av Pág"), ("`", "ñ")] {
            out = out.replace(from, to);
        }
    }
    out.replace("Space", t!("Space")).replace("arrows", t!("arrows")).replace("wheel", t!("wheel"))
}

/// The shortcut in a Win32 menu line ("&Save\tCtrl+S" → "Ctrl+S") and its text
/// without the `&`.
pub fn from_menu_item(text: &str) -> Option<(String, String)> {
    let (label, keys) = text.split_once('\t')?;
    let keys = keys.trim();
    if keys.is_empty() {
        return None;
    }
    let label = label.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
    let label = label.trim().trim_end_matches("...").trim_end_matches('…').trim().to_string();
    (!label.is_empty()).then(|| (keys.to_string(), label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_apps_have_sheets() {
        assert_eq!(for_app("CHROME").unwrap().0, "Chrome");
        assert!(for_app("explorer").unwrap().1.len() >= 2);
        assert!(for_app("unknown").is_none());
    }

    #[test]
    fn menu_items_give_their_accelerator() {
        assert_eq!(from_menu_item("&Save\tCtrl+S"), Some(("Ctrl+S".into(), "Save".into())));
        assert_eq!(from_menu_item("Find &and replace...\tCtrl+H"), Some(("Ctrl+H".into(), "Find and replace".into())));
        assert_eq!(from_menu_item("Copy && paste\tCtrl+C"), Some(("Ctrl+C".into(), "Copy & paste".into())));
        assert_eq!(from_menu_item("&Quit"), None);
    }
}
