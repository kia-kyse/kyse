//! Claude Code limits (how much of the 5 hours and of the week is used). Claude
//! Code tells its "status line", a program each person chooses: Kyse offers
//! itself as one (`kyse.exe --statusline`), saves the percentages in
//! `~/.claude/kyse-limits.json` and answers with one line.
//!
//! If there already was a status line, Kyse goes in front and passes everything
//! through as is (`--statusline-tee | the previous one`): the same one is still
//! shown.

use std::io::{Read, Write};
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use kyse_core::json;

const SHOW: &str = "--statusline";
const PASS: &str = "--statusline-tee";

pub(super) fn claude_dir() -> Option<PathBuf> {
    // Claude Code lets you change its folder with this variable.
    std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).or_else(|| Some(PathBuf::from(std::env::var_os("USERPROFILE")?).join(".claude")))
}

fn limits_file() -> Option<PathBuf> {
    Some(claude_dir()?.join("kyse-limits.json"))
}

fn settings_file() -> Option<PathBuf> {
    Some(claude_dir()?.join("settings.json"))
}

/// A limit: how much is used and when it resets (UTC seconds).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Window {
    pub used: f64,
    pub resets_at: i64,
}

/// `kyse.exe --statusline`, called by Claude Code. `None` if that isn't the
/// case.
pub fn from_args() -> Option<i32> {
    let mode = std::env::args().nth(1)?;
    if mode != SHOW && mode != PASS {
        return None;
    }
    let mut input = String::new();
    let _ = std::io::stdin().take(1 << 20).read_to_string(&mut input);
    // The limits don't come until the first answer of each session: this way the
    // previous ones aren't erased.
    if let (Some(limits), Some(file)) = (json::get(&input, "rate_limits"), limits_file()) {
        if limits.starts_with('{') {
            let _ = std::fs::write(file, limits);
        }
    }
    let out = if mode == PASS { input } else { status_line(&input) };
    let mut stdout = std::io::stdout();
    let _ = stdout.write_all(out.as_bytes()).and_then(|()| stdout.flush());
    Some(0)
}

/// What Claude Code shows: the model and the limits.
fn status_line(input: &str) -> String {
    let model = json::path(input, &["model", "display_name"]).and_then(json::string);
    let limits = json::get(input, "rate_limits").map(windows).unwrap_or_default();
    let part = |label: &str, w: Option<Window>| w.map(|w| format!("{label} {:.0} %", w.used));
    let parts: Vec<String> = [model, part("5 h", limits[0]), part("7 d", limits[1])].into_iter().flatten().collect();
    parts.join("  ")
}

/// The 5 hours and the week.
fn windows(limits: &str) -> [Option<Window>; 2] {
    ["five_hour", "seven_day"].map(|name| {
        let window = json::get(limits, name)?;
        let used = json::get(window, "used_percentage")?.parse().ok()?;
        let resets_at = json::get(window, "resets_at")?;
        let resets_at = match json::string(resets_at) {
            Some(iso) => super::calendar::parse_iso(&iso)?,
            None => resets_at.parse::<f64>().ok()? as i64,
        };
        Some(Window { used, resets_at })
    })
}

/// The last thing Claude Code told us.
pub fn read() -> [Option<Window>; 2] {
    limits_file().and_then(|f| std::fs::read_to_string(f).ok()).map(|t| windows(&t)).unwrap_or_default()
}

fn command() -> Option<String> {
    let text = std::fs::read_to_string(settings_file()?).ok()?;
    json::string(json::path(&text, &["statusLine", "command"])?)
}

/// Is it connected?
pub fn connected() -> bool {
    command().is_some_and(|c| c.contains(SHOW))
}

/// Is what is connected this program, and not another copy of Kyse?
pub fn connected_to(exe: &std::path::Path) -> bool {
    let exe = exe.display().to_string().replace('\\', "/").to_lowercase();
    command().is_some_and(|c| c.contains(SHOW) && c.to_lowercase().contains(&exe))
}

/// The status line with Kyse in front.
fn with_kyse(before: Option<&str>, exe: &str) -> String {
    // With forward slashes and, if possible, without quotes: Git Bash and
    // PowerShell both understand it that way.
    let exe = exe.replace('\\', "/");
    let exe = if exe.contains(' ') { format!("\"{exe}\"") } else { exe };
    match before {
        Some(other) => format!("{exe} {PASS} | {other}"),
        None => format!("{exe} {SHOW}"),
    }
}

/// The previous one; `None` if there was none.
fn without_kyse(now: &str) -> Option<String> {
    now.split_once(PASS).and_then(|(_, rest)| rest.trim_start().strip_prefix('|')).map(|other| other.trim_start().to_string())
}

/// Connects it to or removes it from the Claude Code configuration, without
/// touching anything else in that file.
pub fn set_connected(on: bool) -> Result<()> {
    let dir = claude_dir().filter(|d| d.is_dir()).context(t!("No encuentro Claude Code en este PC"))?;
    let file = dir.join("settings.json");
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound && on => "{}\n".into(),
        Err(err) => return Err(err).context(t!("No pude leer la configuración de Claude Code")),
    };
    let exe = std::env::current_exe()?.display().to_string();
    let Some(edited) = edit(&text, on, &exe) else { bail!(t!("La configuración de Claude Code tiene algo que no entiendo: no la toqué")) };
    if edited == text {
        return Ok(());
    }
    // All or nothing: first next to it and then in its place.
    let fresh = dir.join("settings.json.kyse-new");
    std::fs::write(&fresh, edited).and_then(|()| std::fs::rename(&fresh, &file)).context(t!("No pude guardar la configuración de Claude Code"))?;
    tracing::info!("límites de Claude Code: {}", if on { "conectados" } else { "desconectados" });
    Ok(())
}

fn edit(text: &str, on: bool, exe: &str) -> Option<String> {
    // It has to be a valid object before anything else.
    json::set(text, "statusLine", json::get(text, "statusLine"))?;
    let line = json::get(text, "statusLine");
    let command = line.and_then(|l| json::string(json::get(l, "command")?));
    let ours = command.as_deref().is_some_and(|c| c.contains(SHOW));
    match (on, ours) {
        (true, true) | (false, false) => Some(text.to_string()),
        (true, false) => {
            let command = json::quote(&with_kyse(command.as_deref(), exe));
            let value = match line.filter(|l| l.starts_with('{')) {
                Some(line) => json::set(line, "command", Some(&command))?,
                None => format!("{{ \"type\": \"command\", \"command\": {command} }}"),
            };
            json::set(text, "statusLine", Some(&value))
        }
        (false, true) => match without_kyse(command.as_deref()?) {
            Some(other) => {
                let value = json::set(line?, "command", Some(&json::quote(&other)))?;
                json::set(text, "statusLine", Some(&value))
            }
            None => json::set(text, "statusLine", None),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Kyse\kyse.exe";

    #[test]
    fn connecting_and_disconnecting_leaves_the_file_as_it_was() {
        for text in [
            "{\n  \"model\": \"opus\"\n}\n",
            "{\n  \"statusLine\": {\n    \"type\": \"command\",\n    \"command\": \"~/linea.sh \\\"x\\\"\",\n    \"padding\": 0\n  },\n  \"a\": [1, 2]\n}\n",
        ] {
            let on = edit(text, true, EXE).unwrap();
            assert_ne!(on, text);
            assert!(on.contains("C:/Kyse/kyse.exe"));
            assert_eq!(edit(&on, true, EXE).unwrap(), on, "dos veces es lo mismo");
            assert_eq!(edit(&on, false, EXE).unwrap(), text);
        }
        assert_eq!(edit("{ // nota\n}", true, EXE), None);
        assert_eq!(edit("{}", false, EXE).unwrap(), "{}");
    }

    #[test]
    fn the_line_shows_the_limits() {
        let input = r#"{"model":{"display_name":"Opus"},"rate_limits":{"five_hour":{"used_percentage":23.5,"resets_at":1738425600},"seven_day":{"used_percentage":41.2,"resets_at":"2025-02-01T16:00:00Z"}}}"#;
        assert_eq!(status_line(input), "Opus  5 h 24 %  7 d 41 %");
        let limits = windows(json::get(input, "rate_limits").unwrap());
        assert_eq!(limits[0], Some(Window { used: 23.5, resets_at: 1_738_425_600 }));
        assert_eq!(limits[1].unwrap().resets_at, 1_738_425_600);
        assert_eq!(status_line("{}"), "");
        assert_eq!(windows("{\"five_hour\":{}}"), [None, None]);
    }
}
