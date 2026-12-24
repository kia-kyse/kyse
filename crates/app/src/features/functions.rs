//! Custom functions: the folder they live in, importing them and running them.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{bail, Context, Result};
use kyse_core::functions::{examples, file_stem, template, Function, Input, Language, Output, Step, Values, EXTENSION, MAX_FILE};
use kyse_core::paths;

use super::folder_watch::FolderWatch;

/// A script that takes longer is stopped.
const TIMEOUT: Duration = Duration::from_secs(60);
/// How much a script can write.
const MAX_OUTPUT: u64 = 1024 * 1024;

/// One of the folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Loaded {
    /// File name without extension: whether it is on is saved under it.
    pub id: String,
    /// The function, or what is wrong with the file.
    pub function: Result<Function, String>,
}

#[derive(Default)]
pub struct Library {
    pub list: Vec<Loaded>,
    /// Files and dates `list` was read with.
    seen: Option<Vec<(PathBuf, Option<SystemTime>, u64)>>,
    watch: Option<FolderWatch>,
    /// Something changed last time: a second look, in case it was still being
    /// written.
    again: bool,
}

pub fn dir() -> PathBuf {
    paths::config_dir().join("funciones")
}

fn path_of(id: &str) -> PathBuf {
    dir().join(format!("{id}.{EXTENSION}"))
}

impl Library {
    /// Like [`Library::refresh`], but it only reads if Windows says something
    /// changed.
    pub fn refresh_if_changed(&mut self) -> bool {
        let changed = match &self.watch {
            Some(watch) => {
                let changed = watch.changed(Duration::ZERO);
                if changed.is_none() {
                    self.watch = None;
                }
                changed != Some(false)
            }
            // Without the folder there is nothing to read either.
            None => {
                self.watch = FolderWatch::new(&dir());
                self.watch.is_some() || self.seen.as_ref().is_none_or(|s| !s.is_empty())
            }
        };
        let look = changed || self.again;
        self.again = changed;
        look && self.refresh()
    }

    /// Reads the folder again if something changed. `true` if there is news.
    pub fn refresh(&mut self) -> bool {
        let mut files: Vec<_> = std::fs::read_dir(dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case(EXTENSION)))
            .filter_map(|e| e.metadata().ok().filter(|m| m.is_file()).map(|m| (e.path(), m.modified().ok(), m.len())))
            .collect();
        files.sort();
        if self.seen.as_ref() == Some(&files) {
            return false;
        }
        let list = files
            .iter()
            .filter_map(|(path, _, size)| {
                let id = path.file_stem()?.to_str()?.to_string();
                let function = if *size > MAX_FILE { Err(t!("the file is too large").into()) } else { read(path) };
                Some(Loaded { id, function })
            })
            .collect();
        self.seen = Some(files);
        let changed = list != self.list;
        self.list = list;
        changed
    }

    pub fn get(&self, id: &str) -> Option<&Function> {
        self.list.iter().find(|l| l.id == id)?.function.as_ref().ok()
    }

    /// The one with this name, by its file or by its name.
    fn named(&self, name: &str) -> Option<&Function> {
        self.get(name).or_else(|| self.list.iter().filter_map(|l| l.function.as_ref().ok()).find(|f| f.name.eq_ignore_ascii_case(name)))
    }

    /// The function with everything it uses, or what it is missing.
    pub fn prepare(&self, id: &str) -> Result<Ready, String> {
        let function = self.get(id).ok_or_else(|| tf!("I can't find the function “{name}”", name = id))?.clone();
        let mut ready = Ready { ask: function.ask.clone(), parts: HashMap::new(), function };
        let mut path = vec![ready.function.name.clone()];
        self.collect(&ready.function.clone(), &mut ready, &mut path)?;
        Ok(ready)
    }

    fn collect(&self, f: &Function, ready: &mut Ready, path: &mut Vec<String>) -> Result<(), String> {
        for name in f.uses() {
            let part = self.named(name).ok_or_else(|| tf!("I can't find the function “{name}”"))?;
            if path.contains(&part.name) {
                return Err(tf!("“{name}” calls itself", name = part.name));
            }
            for ask in &part.ask {
                if !ready.ask.iter().any(|a| a.eq_ignore_ascii_case(ask)) {
                    ready.ask.push(ask.clone());
                }
            }
            ready.parts.insert(name.to_string(), part.clone());
            path.push(part.name.clone());
            self.collect(part, ready, path)?;
            path.pop();
        }
        Ok(())
    }
}

/// A function ready to run.
#[derive(Debug, Clone)]
pub struct Ready {
    pub function: Function,
    /// The data that has to be asked for, also for the ones it uses.
    pub ask: Vec<String>,
    parts: HashMap<String, Function>,
}

fn read(path: &Path) -> Result<Function, String> {
    let text = std::fs::read_to_string(path).map_err(|_| t!("couldn't read the file").to_string())?;
    Function::parse(&text)
}

/// A free file name.
fn free_id(stem: &str) -> String {
    (1..).map(|n| if n == 1 { stem.to_string() } else { format!("{stem}-{n}") }).find(|id| !path_of(id).exists()).unwrap_or_else(|| stem.to_string())
}

fn add(stem: &str, text: &str) -> Result<String> {
    std::fs::create_dir_all(dir()).context("create the functions folder")?;
    let id = free_id(stem);
    std::fs::write(path_of(&id), text).with_context(|| tf!("write {id}"))?;
    Ok(id)
}

/// Creates one from the template and opens it for editing.
pub fn create() -> Result<String> {
    let id = add(&file_stem(t!("My function")), template())?;
    edit(&id);
    Ok(id)
}

pub fn edit(id: &str) -> bool {
    crate::platform::open_text(&path_of(id))
}

/// Adds the missing examples.
pub fn add_examples() -> Result<usize> {
    let mut added = 0;
    for (stem, text) in examples() {
        if !path_of(stem).exists() {
            add(stem, text)?;
            added += 1;
        }
    }
    Ok(added)
}

/// Asks for a file, shows what it does and, if accepted, copies it to the
/// folder. `Ok(None)` if canceled.
pub fn import() -> Result<Option<(String, String)>> {
    let Some(path) = super::config_io::pick_file(t!("Import a function"), &super::config_io::filter(&[(t!("Kyse functions"), "*.kyse;*.toml"), (t!("All files"), "*.*")])) else {
        return Ok(None);
    };
    if std::fs::metadata(&path)?.len() > MAX_FILE {
        bail!(t!("the file is too large"));
    }
    let text = std::fs::read_to_string(&path).context(t!("couldn't read the file"))?;
    let function = Function::parse(&text).map_err(anyhow::Error::msg)?;
    if !super::config_io::confirm(t!("Import a function"), &question(&function), !function.code().is_empty()) {
        return Ok(None);
    }
    let id = add(&file_stem(&function.name), &text)?;
    Ok(Some((id, function.name)))
}

/// What is asked before importing. A script is shown whole, or it says a piece
/// is missing: nobody should accept code without knowing.
fn question(f: &Function) -> String {
    let mut text = format!("«{}»\n{}\n\n{}.", f.name, f.description, f.summary());
    if !f.hotkey.is_empty() {
        text.push_str(&tf!("\nShortcut: {}.", kyse_core::text::pretty_hotkey(&f.hotkey)));
    }
    let uses: Vec<String> = f.uses().map(|name| format!("«{name}»")).collect();
    if !uses.is_empty() {
        text.push_str(&tf!("\nIt uses other functions you'll also need: {}.", uses.join(", ")));
    }
    let code: Vec<&str> = f.code().into_iter().map(|(_, code)| code.trim()).collect();
    if !code.is_empty() {
        const MAX_LINES: usize = 25;
        let code = code.join("\n\n");
        let lines: Vec<String> = code.lines().map(|l| l.chars().take(140).collect()).collect();
        text.push_str(t!("\n\nIt will be able to do anything on your PC that you can: import it only if you trust who made it. This is its code:\n\n"));
        text.push_str(&lines[..lines.len().min(MAX_LINES)].join("\n"));
        if lines.len() > MAX_LINES || code.lines().any(|l| l.chars().count() > 140) {
            text.push_str(&tf!("\n\n(It doesn't fit: it has {} lines. Look at the file before accepting.)", lines.len()));
        }
    }
    text.push_str(t!("\n\nImport it?"));
    text
}

/// Saves a copy to share it. `Ok(false)` if canceled.
pub fn export(id: &str) -> Result<bool> {
    let filter = &super::config_io::filter(&[(t!("Kyse functions"), "*.kyse")]);
    let Some(target) = super::config_io::pick_save(t!("Share the function"), filter, &format!("{id}.{EXTENSION}"), EXTENSION) else {
        return Ok(false);
    };
    std::fs::copy(path_of(id), target).context("save the copy")?;
    Ok(true)
}

/// To the Recycle Bin (Windows asks if it doesn't fit).
pub fn delete(id: &str) -> bool {
    super::maint::send_to_recycle_bin(&path_of(id));
    !path_of(id).exists()
}

/// What happened when it ran.
#[derive(Debug)]
pub enum Outcome {
    /// An alert for the island.
    Notice(String),
    Failed(String),
    Quiet,
}

/// Runs the function with the input text and the answers. It blocks: on a
/// thread.
pub fn run(ready: &Ready, input: String, asked: Vec<(String, String)>) -> Outcome {
    let f = &ready.function;
    let values = Values { original: input.clone(), text: input, date: crate::platform::local_date(), time: crate::platform::local_time(), asked };
    let result = match run_steps(f, values, &ready.parts) {
        Ok(result) => result,
        Err(err) => return Outcome::Failed(format!("{}: {err}", f.name)),
    };
    // Opening something is already visible: there is no result to report.
    if f.output == Output::None || f.steps.len() == 1 && matches!(f.steps[0], Step::Open(_)) {
        return Outcome::Quiet;
    }
    let empty = result.trim().is_empty();
    match f.output {
        Output::None => Outcome::Quiet,
        _ if empty => Outcome::Notice(tf!("{}: done, no result", f.name)),
        Output::Paste => {
            super::text_actions::replace_selection(result);
            Outcome::Quiet
        }
        Output::Copy => {
            super::text_actions::set_clipboard(&result);
            Outcome::Notice(tf!("{}: copied", f.name))
        }
        Output::Notify => {
            let one: String = result.split_whitespace().collect::<Vec<_>>().join(" ");
            let short: String = one.chars().take(120).collect();
            Outcome::Notice(if short.len() < one.len() { format!("{short}…") } else { short })
        }
    }
}

/// The steps, one after another: what comes out of each one goes into the next.
/// (`Library::prepare` already checked that no function ends up in itself.)
fn run_steps(f: &Function, mut values: Values, parts: &HashMap<String, Function>) -> Result<String, String> {
    for step in &f.steps {
        match step {
            Step::Open(target) => {
                let filled = values.fill_link(target);
                let target = if filled == *target { super::text_actions::expand_env(target) } else { filled };
                if !crate::platform::open(&target, None) {
                    return Err(t!("couldn't open it").into());
                }
            }
            Step::Text(template) => values.text = values.fill_text(template),
            Step::Script(language, code) => values.text = run_script(*language, code, &values, TIMEOUT)?,
            Step::Function(name) => {
                let part = parts.get(name).ok_or_else(|| tf!("I can't find the function “{name}”"))?;
                values.text = run_steps(part, Values { original: values.text.clone(), ..values.clone() }, parts)?;
            }
        }
    }
    Ok(values.text)
}

/// The input, when it can be known without asking. It blocks: on a thread.
pub fn gather(input: Input) -> Result<String, &'static str> {
    match input {
        Input::None | Input::Ask => Ok(String::new()),
        Input::Selection => super::text_actions::grab_selection().ok_or(t!("Select some text first")),
        Input::Clipboard => arboard::Clipboard::new()
            .and_then(|mut c| c.get_text())
            .ok()
            .filter(|t| !t.trim().is_empty())
            .ok_or(t!("There's no text in the clipboard")),
        Input::Files => {
            let paths = super::explorer::selection();
            if paths.is_empty() {
                return Err(t!("Select files in File Explorer"));
            }
            Ok(paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join("\n"))
        }
    }
}

/// Files of a running script, deleted when it ends.
struct Temp(PathBuf);

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the script without a window and returns what it writes. The input text
/// and the answers each go in a file, never inside the code or on the command
/// line: whatever they contain, they are only text.
fn run_script(language: Language, code: &str, values: &Values, timeout: Duration) -> Result<String, String> {
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temp = Temp(paths::data_dir().join("guiones").join(format!("{}-{n}", std::process::id())));
    // Variable and content. The names of the answers are already checked.
    let mut vars: Vec<(&str, &str)> = vec![("text", &values.text), ("texto", &values.text), ("original", &values.original)];
    vars.extend(values.asked.iter().map(|(name, value)| (name.as_str(), value.as_str())));
    let (program, args, extension, setup): (&str, &[&str], &str, &str) = match language {
        Language::Powershell => (
            "powershell.exe",
            &["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"],
            "ps1",
            "$ErrorActionPreference = 'Stop'; [Console]::OutputEncoding = New-Object Text.UTF8Encoding $false; ",
        ),
        Language::Python => ("python.exe", &[], "py", "import os, sys; sys.stdout.reconfigure(encoding='utf-8'); sys.stderr.reconfigure(encoding='utf-8'); "),
        Language::Node => ("node.exe", &[], "js", ""),
    };
    // All on one line: the line numbers of errors are only off by one.
    let mut prelude = setup.to_string();
    for (i, (name, _)) in vars.iter().enumerate() {
        prelude.push_str(&match language {
            Language::Powershell => format!("${name} = [IO.File]::ReadAllText(\"$env:KYSE_DATA\\{i}.txt\"); "),
            Language::Python => format!("{name} = open(os.environ['KYSE_DATA'] + '/{i}.txt', encoding='utf-8', newline='').read(); "),
            // In the global scope: the script can declare its own with the same name.
            Language::Node => format!("globalThis.{name} = require('fs').readFileSync(process.env.KYSE_DATA + '/{i}.txt', 'utf8'); "),
        });
    }
    prelude.push('\n');
    let write = || -> std::io::Result<PathBuf> {
        std::fs::create_dir_all(&temp.0)?;
        for (i, (_, value)) in vars.iter().enumerate() {
            std::fs::write(temp.0.join(format!("{i}.txt")), value)?;
        }
        let script = temp.0.join(format!("script.{extension}"));
        let mut file = std::fs::File::create(&script)?;
        if language == Language::Powershell {
            file.write_all(&[0xEF, 0xBB, 0xBF])?; // without the mark, PowerShell 5 reads it as ANSI
        }
        file.write_all(prelude.as_bytes())?;
        file.write_all(code.as_bytes())?;
        Ok(script)
    };
    let script = write().map_err(|e| tf!("couldn't prepare the script ({e})"))?;
    let mut command = Command::new(program);
    command.args(args).arg(&script).env("KYSE_DATA", &temp.0).creation_flags(CREATE_NO_WINDOW);
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if let Some(home) = std::env::var_os("USERPROFILE") {
        command.current_dir(home);
    }
    let mut child = command.spawn().map_err(|_| tf!("I can't find {}: is it installed?", language.label()))?;
    let out = drain(child.stdout.take());
    let err = drain(child.stderr.take());
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(tf!("it was taking more than {} s, so I stopped it", timeout.as_secs()));
            }
        }
    };
    // A program the script leaves open can hold on to the output: it isn't waited
    // for.
    let read = |rx: mpsc::Receiver<String>| rx.recv_timeout(Duration::from_secs(2)).unwrap_or_default();
    let (out, err) = (read(out), read(err));
    if !status.success() {
        tracing::warn!("script of {}: {status}\n{err}", language.label());
        // Python ends with the error; PowerShell starts with it.
        let mut lines = err.lines().map(str::trim).filter(|l| !l.is_empty());
        let line = if language == Language::Python { lines.next_back() } else { lines.next() };
        return Err(line.map_or_else(|| t!("the script failed").into(), |l| l.chars().take(120).collect()));
    }
    let end = out.trim_end_matches(['\r', '\n']).len();
    Ok(out[..end].to_string())
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            let _ = pipe.by_ref().take(MAX_OUTPUT).read_to_end(&mut bytes);
            let _ = tx.send(String::from_utf8_lossy(&bytes).into_owned());
            // The rest is read and thrown away: otherwise the script would be left waiting.
            let _ = std::io::copy(&mut pipe, &mut std::io::sink());
        }
    });
    rx
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(text: &str) -> Values {
        Values { text: text.into(), original: text.into(), ..Default::default() }
    }

    fn library(files: &[(&str, &str)]) -> Library {
        let list = files.iter().map(|(id, text)| Loaded { id: id.to_string(), function: Function::parse(text) }).collect();
        Library { list, ..Default::default() }
    }

    #[test]
    fn scripts_get_the_text_as_text() {
        // Quotes, dollars and accents: none of that may be executed or lost.
        let input = "ñandú \"; Write-Output $(1+1) '`\nline 2";
        let mut values = text(input);
        values.asked = vec![("client".into(), "$(1+1) \"Ñu\"".into())];
        let out = run_script(Language::Powershell, "$texto + '|' + $text + '|' + $client", &values, TIMEOUT).unwrap();
        assert_eq!(out.replace("\r\n", "\n"), format!("{input}|{input}|$(1+1) \"Ñu\""));
        let example = Function::parse(examples()[2].1).unwrap();
        let (language, code) = example.code()[0];
        assert_eq!(run_script(language, code, &text("pear\néclair\n\npear\nboat"), TIMEOUT).unwrap().replace("\r\n", "\n"), "boat\néclair\npear");
    }

    #[test]
    fn scripts_fail_and_time_out_with_a_reason() {
        let err = run_script(Language::Powershell, "throw 'it broke'", &text(""), TIMEOUT).unwrap_err();
        assert!(err.contains("it broke"), "{err}");
        let start = Instant::now();
        let err = run_script(Language::Powershell, "Start-Sleep 30", &text(""), Duration::from_secs(1)).unwrap_err();
        assert!(err.contains("I stopped it") && start.elapsed() < Duration::from_secs(10), "{err}");
    }

    #[test]
    fn steps_pass_their_result_on() {
        let lib = library(&[
            ("a", "name='A'\nask=['who']\n[[steps]]\ntext='{text}!'\n[[steps]]\nfunction='Double'\n[[steps]]\ntext='{who}: {text} ({original})'"),
            ("b", "name='Double'\nask=['day', 'Who']\ntext='{text}{text}{day}{original}'"),
        ]);
        let ready = lib.prepare("a").unwrap();
        assert_eq!(ready.ask, ["who", "day"]);
        let values = Values { asked: vec![("who".into(), "Ana".into()), ("day".into(), "-".into())], ..text("x") };
        assert_eq!(run_steps(&ready.function, values, &ready.parts).unwrap(), "Ana: x!x!-x! (x)");
    }

    #[test]
    fn functions_cannot_call_themselves() {
        let lib = library(&[("a", "name='A'\nfunction='b'"), ("b", "name='B'\nfunction='a'"), ("c", "name='C'\nfunction='nothing'")]);
        assert!(lib.prepare("a").unwrap_err().contains("calls itself"));
        assert!(lib.prepare("c").unwrap_err().contains("“nothing”"));
    }

    #[test]
    fn importing_a_script_shows_its_code() {
        let script = Function::parse(examples()[2].1).unwrap();
        let text = question(&script);
        assert!(text.contains("Sort-Object -Unique") && text.contains("only if you trust"));
        assert!(!question(&Function::parse(examples()[0].1).unwrap()).contains("you trust"));
        let long = Function::parse(&format!("nombre='x'\nguion='''{}'''", "a\n".repeat(60))).unwrap();
        assert!(question(&long).contains("It doesn't fit:"));
        // The code of every step, not only the first one's.
        let two = Function::parse("name='x'\n[[steps]]\nscript='one'\n[[steps]]\nscript='two'\n[[steps]]\nfunction='another'").unwrap();
        let text = question(&two);
        assert!(text.contains("one") && text.contains("two") && text.contains("«another»"));
    }
}
