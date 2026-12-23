//! Custom functions: `.kyse` files anyone can write and share. They are TOML,
//! with the keys in English or in Spanish:
//!
//! ```toml
//! name = "Search Wikipedia"          # nombre
//! description = "The selected text"  # descripcion
//! icon = "E721"                      # icono: from Segoe Fluent Icons, optional
//! hotkey = "Ctrl+Alt+W"              # atajo, optional
//! input = "selection"                # entrada: none, selection, clipboard, ask, files
//! ask = ["client", "amount"]         # preguntas: more data typed when launching it
//! open = "https://en.wikipedia.org/w/index.php?search={text}"
//! ```
//!
//! It does one thing: `open` (link, program or path), `text` (a template),
//! `script` (code in `language`: powershell, python or node) or `function`
//! (another function). Or several in a row, each in its own `[[steps]]`: what
//! comes out of one step is the `{text}` of the next. `output` chooses what
//! happens to the result: paste, copy, notify or none.

use serde::Deserialize;

use crate::text_actions::percent_encode;

/// Extension of the files.
pub const EXTENSION: &str = "kyse";
/// Anything bigger than this isn't a function.
pub const MAX_FILE: u64 = 256 * 1024;
/// Steps and questions one can have.
const MAX_STEPS: usize = 20;
const MAX_ASK: usize = 8;

#[derive(Debug, Clone, PartialEq)]
pub struct Function {
    pub name: String,
    pub description: String,
    pub icon: Option<char>,
    /// Empty: no shortcut.
    pub hotkey: String,
    pub input: Input,
    /// The data that is asked for, one after another.
    pub ask: Vec<String>,
    /// At least one.
    pub steps: Vec<Step>,
    pub output: Output,
}

/// Where `{text}` comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Input {
    #[default]
    #[serde(alias = "nada")]
    None,
    #[serde(alias = "seleccion")]
    Selection,
    #[serde(alias = "portapapeles")]
    Clipboard,
    /// It is typed when launching it.
    #[serde(alias = "pregunta")]
    Ask,
    /// The ones selected in File Explorer, one per line.
    #[serde(alias = "archivos")]
    Files,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Open(String),
    Text(String),
    Script(Language, String),
    /// Another function, by its file or its name.
    Function(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    Powershell,
    Python,
    Node,
}

impl Language {
    pub fn label(self) -> &'static str {
        match self {
            Self::Powershell => "PowerShell",
            Self::Python => "Python",
            Self::Node => "Node.js",
        }
    }
}

/// What is done with the result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Output {
    /// In place of the selection (or where the cursor is).
    #[serde(alias = "pegar")]
    Paste,
    #[serde(alias = "copiar")]
    Copy,
    #[serde(alias = "avisar")]
    Notify,
    #[serde(alias = "nada")]
    None,
}

/// The file as is. An unknown key is an error: it is almost always a typo and,
/// if it were ignored, the function would do something else without saying so.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    #[serde(alias = "nombre")]
    name: String,
    #[serde(default, alias = "descripcion")]
    description: String,
    #[serde(default, alias = "icono")]
    icon: String,
    #[serde(default, alias = "atajo", alias = "shortcut")]
    hotkey: String,
    #[serde(default, alias = "entrada")]
    input: Input,
    #[serde(default, alias = "preguntas", alias = "preguntar")]
    ask: Vec<String>,
    #[serde(alias = "abrir")]
    open: Option<String>,
    #[serde(alias = "texto")]
    text: Option<String>,
    #[serde(alias = "guion")]
    script: Option<String>,
    #[serde(alias = "lenguaje")]
    language: Option<Language>,
    #[serde(alias = "funcion")]
    function: Option<String>,
    #[serde(default, alias = "pasos")]
    steps: Vec<StepFile>,
    #[serde(alias = "salida")]
    output: Option<Output>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct StepFile {
    #[serde(alias = "abrir")]
    open: Option<String>,
    #[serde(alias = "texto")]
    text: Option<String>,
    #[serde(alias = "guion")]
    script: Option<String>,
    #[serde(alias = "lenguaje")]
    language: Option<Language>,
    #[serde(alias = "funcion")]
    function: Option<String>,
}

impl StepFile {
    fn read(self, ask: &[String]) -> Result<Step, String> {
        let step = match (self.open, self.text, self.script, self.function) {
            (Some(target), None, None, None) => Step::Open(check_target(target.trim(), ask)?),
            (None, Some(text), None, None) => Step::Text(text),
            (None, None, Some(code), None) if !code.trim().is_empty() => Step::Script(self.language.unwrap_or_default(), code),
            (None, None, Some(_), None) => return Err(t!("“script” is empty").into()),
            (None, None, None, Some(name)) if !name.trim().is_empty() => Step::Function(name.trim().to_string()),
            (None, None, None, _) => return Err(t!("it doesn't say what to do: use “open”, “text”, “script” or “function”").into()),
            _ => return Err(t!("it can only have one: “open”, “text”, “script” or “function”; to do several, use [[steps]]").into()),
        };
        if self.language.is_some() && !matches!(step, Step::Script(..)) {
            return Err(t!("“language” only works with “script”").into());
        }
        Ok(step)
    }

    fn is_empty(&self) -> bool {
        self.open.is_none() && self.text.is_none() && self.script.is_none() && self.language.is_none() && self.function.is_none()
    }
}

impl Function {
    /// Reads a file. The error is meant to be shown to the person.
    pub fn parse(text: &str) -> Result<Self, String> {
        let file: File = toml::from_str(text.trim_start_matches('\u{FEFF}')).map_err(|err| explain(&err, text))?;
        let name = one_line(&file.name, 60);
        if name.is_empty() {
            return Err(t!("its name is missing (“name”)").into());
        }
        let ask = check_ask(file.ask)?;
        let only = StepFile { open: file.open, text: file.text, script: file.script, language: file.language, function: file.function };
        let steps = match (file.steps.is_empty(), only.is_empty()) {
            (true, _) => vec![only.read(&ask)?],
            (false, false) => return Err(t!("what it does goes inside [[steps]] or outside, not in both places").into()),
            (false, true) if file.steps.len() > MAX_STEPS => return Err(tf!("it has too many steps: the maximum is {max}", max = MAX_STEPS)),
            (false, true) => {
                let read = |(i, step): (usize, StepFile)| step.read(&ask).map_err(|err| tf!("step {n}: {err}", n = i + 1));
                file.steps.into_iter().enumerate().map(read).collect::<Result<_, _>>()?
            }
        };
        let icon = match file.icon.trim() {
            "" => None,
            code => Some(
                u32::from_str_radix(code.trim_start_matches("U+"), 16)
                    .ok()
                    .filter(|c| (0xE000..=0xF8FF).contains(c))
                    .and_then(char::from_u32)
                    .ok_or_else(|| tf!("the icon “{code}” isn't a Segoe Fluent Icons code, like E721"))?,
            ),
        };
        let output = file.output.unwrap_or(match (steps.last(), file.input) {
            (Some(Step::Open(_)), _) => Output::None,
            (_, Input::Selection) => Output::Paste,
            _ => Output::Copy,
        });
        Ok(Self { name, description: one_line(&file.description, 120), icon, hotkey: file.hotkey.trim().to_string(), input: file.input, ask, steps, output })
    }

    /// The code it runs: it has to be shown when importing it.
    pub fn code(&self) -> Vec<(Language, &str)> {
        let code = |step| match step {
            &Step::Script(language, ref code) => Some((language, code.as_str())),
            _ => None,
        };
        self.steps.iter().filter_map(code).collect()
    }

    /// The other functions it uses.
    pub fn uses(&self) -> impl Iterator<Item = &str> {
        self.steps.iter().filter_map(|step| if let Step::Function(name) = step { Some(name.as_str()) } else { None })
    }

    /// "Opens https://…", to show what it does without reading the file.
    pub fn summary(&self) -> String {
        self.steps.iter().map(Step::summary).collect::<Vec<_>>().join(" \u{2192} ")
    }
}

impl Step {
    fn summary(&self) -> String {
        match self {
            Step::Open(target) => tf!("Opens {name}", name = one_line(target, 80)),
            Step::Text(_) => t!("Types a text").into(),
            Step::Script(language, _) => tf!("Runs {language} code", language = language.label()),
            Step::Function(name) => tf!("Does “{name}”"),
        }
    }
}

/// Names that already mean something, in the templates or in some language.
const TAKEN: &str = " text texto original date fecha time hora input entrada and as assert async await break case catch class const continue \
debugger def default del delete do elif else enum error except export extends false finally for from function global globalthis home host if \
import in instanceof interface is lambda let matches new none nonlocal not null or os outvar package pass print private process profile \
protected psitem public pwd pid raise require return self static super switch sys this throw true try typeof undefined var void while with yield args event exports module foreach ";

/// The data that is asked for: each name is a `{name}` placeholder in the texts
/// and a variable in the code, so only letters without accents, numbers and
/// `_`.
fn check_ask(names: Vec<String>) -> Result<Vec<String>, String> {
    if names.len() > MAX_ASK {
        return Err(tf!("it asks for too many values: the maximum is {max}", max = MAX_ASK));
    }
    let mut out: Vec<String> = Vec::new();
    for name in names {
        let name = name.trim().to_string();
        let letters = name.starts_with(|c: char| c.is_ascii_alphabetic()) && name.len() <= 30 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if !letters {
            return Err(tf!("“{name}” isn't a valid name in “ask”: use plain letters, numbers and _"));
        }
        if TAKEN.contains(&format!(" {} ", name.to_lowercase())) || out.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            return Err(tf!("“{name}” is already taken: use another name in “ask”"));
        }
        out.push(name);
    }
    Ok(out)
}

/// A program followed by a placeholder would let the selection slip in as
/// options of its own: they are only allowed in links, where they are encoded.
fn check_target(target: &str, ask: &[String]) -> Result<String, String> {
    if target.is_empty() {
        return Err(t!("“open” is empty").into());
    }
    let known = |name: &str| ["text", "texto", "original", "date", "fecha", "time", "hora"].contains(&name) || ask.iter().any(|a| a == name);
    let hole = target.match_indices('{').map(|(i, _)| i).find(|&i| target[i + 1..].split_once('}').is_some_and(|(name, _)| known(name)));
    if let Some(at) = hole {
        let fixed = &target[..at];
        let scheme = fixed.split_once(':').map(|(s, _)| s).unwrap_or_default();
        let link = scheme.len() > 1 && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
        if !link {
            return Err(t!("placeholders like {text} can only be used in links, like https://…; to pass them to a program, use “script”").into());
        }
        let web = scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https");
        // Without this, the text would choose which website to go to.
        if web && !fixed.split_once("://").is_some_and(|(_, rest)| rest.contains(['/', '?', '#'])) {
            return Err(t!("{text} has to go after the address: https://web.com/{text}").into());
        }
    }
    Ok(target.to_string())
}

/// What fills in the placeholders.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Values {
    /// What goes into the step: the starting text or what came out of the previous
    /// one.
    pub text: String,
    /// The starting text.
    pub original: String,
    pub date: String,
    pub time: String,
    pub asked: Vec<(String, String)>,
}

impl Values {
    fn get(&self, name: &str) -> Option<&str> {
        match name {
            "text" | "texto" => Some(&self.text),
            "original" => Some(&self.original),
            "date" | "fecha" => Some(&self.date),
            "time" | "hora" => Some(&self.time),
            _ => self.asked.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str()),
        }
    }

    /// The link with the values inside.
    pub fn fill_link(&self, target: &str) -> String {
        self.fill(target, |value| percent_encode(value.trim()))
    }

    /// A template with its placeholders filled in.
    pub fn fill_text(&self, template: &str) -> String {
        self.fill(template, str::to_string)
    }

    /// In one pass: whatever the values bring inside isn't looked at again. Braces
    /// with anything else stay as they are.
    fn fill(&self, template: &str, write: impl Fn(&str) -> String) -> String {
        let mut out = String::with_capacity(template.len());
        let mut rest = template;
        while let Some(i) = rest.find('{') {
            out.push_str(&rest[..i]);
            let tail = &rest[i + 1..];
            match tail.split_once('}').and_then(|(name, after)| Some((self.get(name)?, after))) {
                Some((value, after)) => {
                    out.push_str(&write(value));
                    rest = after;
                }
                None => {
                    out.push('{');
                    rest = tail;
                }
            }
        }
        out.push_str(rest);
        out
    }
}

fn one_line(text: &str, max: usize) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(max).collect()
}

/// The TOML error, short and in the person's language.
fn explain(err: &toml::de::Error, text: &str) -> String {
    let line = err.span().map(|s| text.get(..s.start).map_or(1, |t| t.matches('\n').count() + 1));
    let message = err.message();
    let quoted = message.split('`').nth(1).unwrap_or_default();
    let what = if message.starts_with("unknown field") {
        tf!("I don't know “{quoted}”")
    } else if message.starts_with("missing field") {
        return tf!("“{quoted}” is missing");
    } else if message.starts_with("duplicate field") {
        tf!("“{quoted}” appears twice")
    } else if message.starts_with("unknown variant") {
        tf!("“{quoted}” isn't a valid option")
    } else {
        t!("it can't be understood (missing quotes?)").into()
    };
    match line {
        Some(line) => tf!("line {line}: {what}"),
        None => what,
    }
}

/// The file that opens when creating a function: it works as is.
pub fn template() -> &'static str {
    if crate::i18n::language() == crate::Language::Spanish { TEMPLATE_ES } else { TEMPLATE_EN }
}

const TEMPLATE_EN: &str = r#"# Your own Kyse function. Save the file and Kyse loads it right away.
# To share it, send this file: others add it with "Import".

name = "My function"
description = "Puts the selected text in quotes"

# Optional: a Segoe Fluent Icons code and a keyboard shortcut.
icon = "E8D2"
hotkey = ""

# Where {text} comes from:
#   none, selection, clipboard, ask (you type it when it runs)
#   or files (the ones selected in File Explorer, one per line)
input = "selection"

# Optional: more things to ask for. Each one becomes {client}, {amount}…
# ask = ["client", "amount"]

# What it does. Just one of these:
#
#   open = "https://en.wikipedia.org/w/index.php?search={text}"
#
#   text = "Template with {text}, {client}, {date} and {time}"
#
#   language = "powershell"   # powershell, python or node
#   script = '''
#   $text.ToUpper()
#   '''
#   (the script gets the variable "text" and whatever you ask for;
#   what it prints is the result)
#
#   function = "sort-lines"   # another function of yours
text = "“{text}”"

# What happens with the result: paste, copy, notify or none
output = "paste"

# To do several things in a row, delete the line that says what it does
# and put each thing in its own [[steps]] at the end of the file.
# {text} is what came out of the previous step; {original}, the initial text.
#
# [[steps]]
# function = "sort-lines"
#
# [[steps]]
# text = "{date}\n{text}"
"#;

const TEMPLATE_ES: &str = r#"# Una función propia de Kyse. Guarda el archivo y Kyse la carga al momento.
# Para compartirla, manda este archivo: se añade con «Importar».

name = "Mi función"
description = "Escribe el texto seleccionado entre comillas"

# Opcional: código de Segoe Fluent Icons y atajo de teclado.
icon = "E8D2"
hotkey = ""

# De dónde sale {text}:
#   none (nada), selection, clipboard, ask (se escribe al lanzarla)
#   o files (los archivos seleccionados en el Explorador, uno por línea)
input = "selection"

# Opcional: más datos que preguntar. Cada uno es un hueco: {cliente}, {importe}…
# ask = ["cliente", "importe"]

# Qué hace. Solo una de estas:
#
#   open = "https://es.wikipedia.org/w/index.php?search={text}"
#
#   text = "Plantilla con {text}, {cliente}, {date} y {time}"
#
#   language = "powershell"   # powershell, python o node
#   script = '''
#   $text.ToUpper()
#   '''
#   (el código recibe la variable «text» y los datos que preguntes;
#   lo que escribe es el resultado)
#
#   function = "ordenar-lineas"   # otra de tus funciones
text = "«{text}»"

# Qué pasa con el resultado: paste (pegar), copy, notify (avisar) o none
output = "paste"

# Para hacer varias cosas seguidas, borra la línea que dice qué hace
# y pon cada cosa en su [[steps]], al final del archivo.
# {text} es lo que salió del paso anterior; {original}, el texto de partida.
#
# [[steps]]
# function = "ordenar-lineas"
#
# [[steps]]
# text = "{date}\n{text}"
"#;

/// The examples that can be added: file name and content.
pub fn examples() -> [(&'static str, &'static str); 4] {
    if crate::i18n::language() == crate::Language::Spanish { EXAMPLES_ES } else { EXAMPLES_EN }
}

const EXAMPLES_EN: [(&str, &str); 4] = [
    (
        "search-wikipedia",
        r#"name = "Search Wikipedia"
description = "The selected text"
icon = "E721"
input = "selection"
open = "https://en.wikipedia.org/w/index.php?search={text}"
"#,
    ),
    (
        "date-and-time",
        r#"name = "Type the date and time"
description = "Wherever the cursor is"
icon = "E787"
text = "{date}, {time}"
output = "paste"
"#,
    ),
    (
        "sort-lines",
        r#"name = "Sort lines"
description = "Alphabetically and without repeats"
icon = "E8CB"
input = "selection"
language = "powershell"
script = '''
$text -split "\r?\n" | Where-Object { $_.Trim() } | Sort-Object -Unique
'''
output = "paste"
"#,
    ),
    (
        "reply-to-a-client",
        r#"name = "Reply to a client"
description = "Asks for two things and pastes the message"
icon = "E8BD"
ask = ["client", "day"]
output = "paste"

[[steps]]
text = "Hi {client}, your order will arrive on {day}."

[[steps]]
text = "{text}\n\nThanks!"
"#,
    ),
];

const EXAMPLES_ES: [(&str, &str); 4] = [
    (
        "buscar-en-la-wikipedia",
        r#"name = "Buscar en la Wikipedia"
description = "El texto seleccionado"
icon = "E721"
input = "selection"
open = "https://es.wikipedia.org/w/index.php?search={text}"
"#,
    ),
    (
        "firma-con-fecha",
        r#"name = "Escribir fecha y hora"
description = "Donde esté el cursor"
icon = "E787"
text = "{date}, {time}"
output = "paste"
"#,
    ),
    (
        "ordenar-lineas",
        r#"name = "Ordenar líneas"
description = "Alfabéticamente y sin repetidas"
icon = "E8CB"
input = "selection"
language = "powershell"
script = '''
$text -split "\r?\n" | Where-Object { $_.Trim() } | Sort-Object -Unique
'''
output = "paste"
"#,
    ),
    (
        "responder-a-un-cliente",
        r#"name = "Responder a un cliente"
description = "Pregunta dos datos y pega el mensaje"
icon = "E8BD"
ask = ["cliente", "dia"]
output = "paste"

[[steps]]
text = "Hola, {cliente}: tu pedido llega el {dia}."

[[steps]]
text = "{text}\n\n¡Gracias!"
"#,
    ),
];

/// File name from the function's name: "¡Hola, tú!" → "hola-tu".
pub fn file_stem(name: &str) -> String {
    let mut out = String::new();
    for c in name.to_lowercase().chars() {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'ç' => 'c',
            c => c,
        };
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let stem: String = out.trim_end_matches('-').chars().take(40).collect();
    // Names Windows reserves, and the ones that end up empty.
    let reserved = matches!(stem.as_str(), "" | "con" | "prn" | "aux" | "nul") || (stem.len() == 4 && (stem.starts_with("com") || stem.starts_with("lpt")));
    if reserved { format!("function{}{stem}", if stem.is_empty() { "" } else { "-" }) } else { stem }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_and_examples_work_as_they_are() {
        for (template, text) in [(TEMPLATE_ES, "«{text}»"), (TEMPLATE_EN, "“{text}”")] {
            let f = Function::parse(template).unwrap();
            assert_eq!((f.input, f.output), (Input::Selection, Output::Paste));
            assert_eq!(f.steps, [Step::Text(text.into())]);
        }
        for (stem, text) in EXAMPLES_ES.into_iter().chain(EXAMPLES_EN) {
            let f = Function::parse(text).unwrap_or_else(|e| panic!("{stem}: {e}"));
            assert!(f.icon.is_some() && !f.description.is_empty());
            assert_eq!(file_stem(stem), stem);
        }
        assert_eq!(Function::parse(EXAMPLES_ES[2].1).unwrap().code().len(), 1);
        assert_eq!(Function::parse(EXAMPLES_ES[3].1).unwrap().steps.len(), 2);
    }

    #[test]
    fn spanish_files_still_work() {
        let old = "nombre = \"a\"\ndescripcion = \"b\"\nicono = \"E721\"\natajo = \"Ctrl+Alt+W\"\nentrada = \"seleccion\"\nlenguaje = \"python\"\nguion = \"print(texto)\"\nsalida = \"avisar\"";
        let f = Function::parse(old).unwrap();
        assert_eq!((f.input, f.output, f.hotkey.as_str()), (Input::Selection, Output::Notify, "Ctrl+Alt+W"));
        assert_eq!(f.steps, [Step::Script(Language::Python, "print(texto)".into())]);
        let steps = Function::parse("nombre = \"a\"\npreguntas = [\"cliente\"]\n[[pasos]]\ntexto = \"{cliente}\"\n[[pasos]]\nabrir = \"https://a.b/?q={texto}\"").unwrap();
        assert_eq!((steps.steps.len(), steps.output), (2, Output::None));
    }

    #[test]
    fn errors_say_what_is_wrong() {
        let err = |t: &str| Function::parse(t).unwrap_err();
        assert_eq!(err("text = \"a\""), "“name” is missing");
        assert!(err("name = \"a\"").starts_with("it doesn't say what to do"));
        assert_eq!(err("name = \"a\"\nopne = \"x\""), "line 2: I don't know “opne”");
        assert!(err("name = \"a\"\ntext = \"x\"\noutput = \"fly\"").contains("“fly” isn't"));
        assert!(err("name = a").starts_with("line 1"));
        assert!(err("name = \"a\"\ntext = \"x\"\nopen = \"y\"").contains("it can only have one"));
        assert!(err("name = \"a\"\ntext = \"x\"\nicon = \"zz\"").contains("icon"));
        assert!(err("name = \"a\"\ntext = \"x\"\n[[steps]]\ntext = \"y\"").contains("[[steps]]"));
        assert!(err("name = \"a\"\n[[steps]]\ntext = \"y\"\n[[steps]]").starts_with("step 2: it doesn't"));
        assert!(err("name = \"a\"\ntext = \"x\"\nask = [\"class\"]").contains("taken"));
        assert!(err("name = \"a\"\ntext = \"x\"\nask = [\"a\", \"A\"]").contains("taken"));
        assert!(err("name = \"a\"\ntext = \"x\"\nask = [\"a; rm\"]").contains("isn't a valid name"));
    }

    #[test]
    fn selected_text_cannot_become_a_program_or_another_site() {
        let open = |t: &str| Function::parse(&format!("name = \"a\"\nask = [\"who\"]\nopen = '{t}'"));
        for bad in ["notepad.exe {text}", r"C:\Windows\{texto}", "{text}", "{who}", "{original}", "https://{who}", "https://{text}", "{x} {who}"] {
            assert!(open(bad).is_err(), "{bad}");
        }
        for good in ["https://web.com/?q={text}&w={who}", "mailto:{text}", "notepad.exe", "app.exe {x}"] {
            assert!(open(good).is_ok(), "{good}");
        }
        let v = Values { text: " a&b=c ñ ".into(), ..Default::default() };
        assert_eq!(v.fill_link("https://w.com/?q={texto}"), "https://w.com/?q=a%26b%3Dc%20%C3%B1");
    }

    #[test]
    fn text_inside_the_input_is_not_expanded() {
        let v = Values { text: "{time} {who}".into(), date: "1/1".into(), time: "10:00".into(), asked: vec![("who".into(), "{text}".into())], ..Default::default() };
        assert_eq!(v.fill_text("{date}: {text} {who} { a: {x} } {"), "1/1: {time} {who} {text} { a: {x} } {");
    }

    #[test]
    fn file_names_are_safe() {
        assert_eq!(file_stem("¡Hola, tú! Ñu"), "hola-tu-nu");
        assert_eq!(file_stem("../../x"), "x");
        assert_eq!(file_stem("???"), "function");
        assert_eq!(file_stem("CON"), "function-con");
    }
}
