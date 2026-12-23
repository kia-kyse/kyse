//! Lo que el buscador rápido encuentra además de las funciones de Kyse: las
//! apps del menú Inicio, archivos y el resultado de una cuenta.
//!
//! Los archivos los busca Everything si está abierto (por su IPC de
//! `WM_COPYDATA`) y, si no, el índice de Windows. Todo en un hilo: con cada
//! tecla llega una búsqueda nueva y solo cuenta la última.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

use kyse_core::convert;
use kyse_core::reminders::When;
use kyse_ui::{glyph, PickerItem, StartApp, Thumb};
use windows::core::{w, BSTR, GUID, HSTRING, PCWSTR, VARIANT};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{
    CLSIDFromProgID, CoCreateInstance, CoInitializeEx, IDispatch, CLSCTX_ALL, COINIT_APARTMENTTHREADED, DISPATCH_FLAGS,
    DISPATCH_METHOD, DISPATCH_PROPERTYGET, DISPATCH_PROPERTYPUT, DISPPARAMS,
};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, MsgWaitForMultipleObjects, PeekMessageW, RegisterClassW,
    SendMessageTimeoutW, HWND_MESSAGE, MSG, PM_REMOVE, QS_ALLINPUT, SMTO_ABORTIFHUNG, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_COPYDATA, WNDCLASSW,
};

use super::rates::Rates;
use super::{calendar, world_clock};

/// Cuántas apps y archivos se enseñan.
const MAX_APPS: usize = 6;
const MAX_FILES: usize = 8;
/// Los archivos esperan a que se deje de escribir un momento.
const PAUSE: Duration = Duration::from_millis(110);
/// La lista de apps se vuelve a leer pasado este tiempo.
const APPS_FRESH: Duration = Duration::from_secs(120);
/// Si el índice de Windows no contesta, se vuelve a probar pasado este tiempo.
const INDEX_RETRY: Duration = Duration::from_secs(60);
/// Lado de los iconos, en píxeles.
const ICON: u32 = 48;

/// Qué se busca.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Query {
    pub text: String,
    pub apps: bool,
    pub files: bool,
    pub math: bool,
    /// Convertir monedas (usa internet).
    pub money: bool,
    /// Ofrecer un recordatorio con lo escrito.
    pub remind: bool,
}

/// Qué pasa al elegir un resultado.
#[derive(Debug, Clone, PartialEq)]
pub enum Hit {
    /// Una app o un archivo: se abre.
    Open(String),
    /// Una cuenta: se copia.
    Copy(String),
    /// Guardar un recordatorio.
    Remind(When, String),
}

pub struct Found {
    pub items: Vec<PickerItem>,
    /// Por el `id` de cada fila.
    pub hits: Vec<Hit>,
}

/// `send` entrega lo encontrado; `false` si ya no hay quien lo reciba.
pub fn spawn(rx: Receiver<Query>, send: impl Fn(Found) -> bool + Send + 'static) {
    let _ = std::thread::Builder::new().name("search".into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let mut finder = Finder { home: home_currency(), ..Default::default() };
        let mut next = rx.recv().ok();
        while let Some(query) = next.take() {
            let newest = rx.try_iter().last();
            if newest.is_some() {
                next = newest;
                continue;
            }
            let mut list = finder.quick(&query);
            if !send(finder.found(&list)) {
                return;
            }
            let rates = query.money && convert::money(&query.text, &finder.home).is_some() && finder.rates.outdated();
            if rates {
                match rx.recv_timeout(PAUSE) {
                    Ok(newer) => {
                        next = Some(newer);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                finder.rates.refresh();
                list = finder.quick(&query);
                if !send(finder.found(&list)) {
                    return;
                }
            }
            if query.files && query.text.trim().chars().count() >= 2 {
                match rx.recv_timeout(PAUSE) {
                    Ok(newer) => {
                        next = Some(newer);
                        continue;
                    }
                    Err(RecvTimeoutError::Disconnected) => return,
                    Err(RecvTimeoutError::Timeout) => {}
                }
                list.extend(finder.files(&query.text));
                if !send(finder.found(&list)) {
                    return;
                }
            }
            next = rx.recv().ok();
        }
    });
}

/// Un resultado antes de ponerle icono.
struct Candidate {
    icon: char,
    title: String,
    sub: String,
    rank: i8,
    loose: bool,
    hit: Hit,
}

#[derive(Default)]
struct Finder {
    /// La moneda de aquí, según Windows (`"ARS"`).
    home: String,
    rates: Rates,
    apps: Vec<StartApp>,
    apps_read: Option<Instant>,
    icons: HashMap<String, Option<Thumb>>,
    index: Option<IDispatch>,
    /// Cuándo falló el índice: al encender el PC tarda en arrancar.
    index_failed: Option<Instant>,
}

/// Una respuesta: Intro la copia.
fn answer(icon: char, title: String, sub: String) -> Candidate {
    Candidate { icon, hit: Hit::Copy(title.clone()), title, sub, rank: -3, loose: true }
}

/// «15 km en millas»: lo que se copia es el resultado.
fn conversion(text: &str) -> Option<Candidate> {
    let (asked, result) = convert::units(text)?;
    Some(answer(glyph::RULER, result, tf!("{asked}. Intro lo copia")))
}

/// La hora de otro sitio («hora en Tokio») o la de aquí cuando allí es otra
/// («15 h en Madrid»).
fn time_in(asked: &convert::Clock, now: i64) -> Option<Candidate> {
    let place = kyse_core::i18n::tr(asked.place);
    let show = |local: i64| format!("{:02}:{:02}", local.rem_euclid(86_400) / 3600, local.rem_euclid(3600) / 60);
    // El día puede ser otro: se dice.
    let day = |there: i64, here: i64| match there.div_euclid(86_400) - here.div_euclid(86_400) {
        d if d > 0 => t!(", mañana"),
        d if d < 0 => t!(", ayer"),
        _ => "",
    };
    let here = calendar::utc_to_local(now);
    Some(match asked.minutes {
        None => {
            let there = world_clock::there(asked.zone, now)?;
            answer(glyph::TIMER, show(there), tf!("Ahora en {place}{}", day(there, here)))
        }
        Some(minutes) => {
            let local = calendar::utc_to_local(world_clock::when(asked.zone, minutes, now)?);
            let there = show(i64::from(minutes) * 60);
            answer(glyph::TIMER, show(local), tf!("Aquí, cuando en {place} son las {there}{}", day(local, here)))
        }
    })
}

/// La moneda del país que hay en Windows.
fn home_currency() -> String {
    use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_SINTLSYMBOL};
    let mut buf = [0u16; 16];
    let n = unsafe { GetLocaleInfoEx(PCWSTR::null(), LOCALE_SINTLSYMBOL, Some(&mut buf)) }.max(1) as usize;
    let code: String = String::from_utf16_lossy(&buf[..n - 1]).chars().take(3).collect();
    if code.len() == 3 { code } else { "USD".into() }
}

impl Finder {
    /// Lo inmediato: cuentas, conversiones, recordatorios y apps.
    fn quick(&mut self, query: &Query) -> Vec<Candidate> {
        let mut list = Vec::new();
        if query.math {
            if let Some(result) = kyse_core::text_actions::calc(&query.text) {
                let asked = query.text.trim().trim_end_matches('=').trim();
                list.push(answer(glyph::CALCULATOR, result, tf!("{asked}. Intro lo copia")));
            }
        }
        if query.math {
            list.extend(conversion(&query.text));
            list.extend(convert::place(&query.text).and_then(|asked| time_in(&asked, calendar::now_utc())));
        }
        if query.money {
            if let Some(money) = convert::money(&query.text, &self.home) {
                if let Some(result) = self.rates.known(&money) {
                    let title = format!("{} {}", convert::pretty(cents(result)), money.to);
                    let sub = tf!("{} {}, según exchangerate-api.com. Intro lo copia", convert::pretty(money.amount), money.from);
                    list.push(answer(glyph::SWITCH_APPS, title, sub));
                }
            }
        }
        if query.remind {
            if let Some((when, what)) = kyse_core::reminders::parse(&query.text) {
                let now = calendar::now_utc();
                list.push(Candidate {
                    icon: glyph::BELL,
                    title: tf!("Recordar: {what}"),
                    sub: calendar::day_clock(super::reminders::due(when, now), now),
                    rank: -3,
                    loose: true,
                    hit: Hit::Remind(when, what),
                });
            }
        }
        if query.apps {
            if self.apps_read.is_none_or(|at| at.elapsed() > APPS_FRESH) {
                self.apps = kyse_ui::start_apps();
                self.apps_read = Some(Instant::now());
            }
            let words = words(&query.text);
            let mut apps: Vec<(u8, &StartApp)> = self.apps.iter().filter_map(|a| Some((closeness(&a.key, &words)?, a))).collect();
            apps.sort_by_key(|(near, a)| (*near, a.key.len()));
            list.extend(apps.into_iter().take(MAX_APPS).map(|(near, a)| Candidate {
                icon: glyph::APP,
                title: a.name.clone(),
                sub: t!("App").to_string(),
                rank: if near < 2 { -1 } else { 1 },
                loose: false,
                hit: Hit::Open(a.path.clone()),
            }));
        }
        list
    }

    fn files(&mut self, text: &str) -> Vec<Candidate> {
        let paths = match everything(text) {
            Some(paths) => paths,
            None => self.windows_index(text),
        };
        paths
            .into_iter()
            .filter_map(|path| {
                let p = std::path::Path::new(&path);
                Some(Candidate {
                    icon: glyph::DOCUMENT,
                    title: p.file_name()?.to_string_lossy().into_owned(),
                    sub: p.parent().map(|d| d.display().to_string()).unwrap_or_default(),
                    rank: 2,
                    loose: false,
                    hit: Hit::Open(path),
                })
            })
            .collect()
    }

    fn found(&mut self, list: &[Candidate]) -> Found {
        if self.icons.len() > 400 {
            self.icons.clear();
        }
        let items = list
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let thumb = match &c.hit {
                    Hit::Open(path) => self.icons.entry(path.clone()).or_insert_with(|| kyse_ui::file_icon(path, ICON)).clone(),
                    Hit::Copy(_) | Hit::Remind(..) => None,
                };
                PickerItem { thumb, rank: c.rank, loose: c.loose, ..PickerItem::new(c.icon, c.title.clone(), c.sub.clone(), i as u64) }
            })
            .collect();
        Found { items, hits: list.iter().map(|c| c.hit.clone()).collect() }
    }

    /// El índice de Windows, por ADO (`Search.CollatorDSO`).
    fn windows_index(&mut self, text: &str) -> Vec<String> {
        let Some(sql) = index_query(text) else { return Vec::new() };
        if self.index.is_none() && self.index_failed.is_none_or(|at| at.elapsed() > INDEX_RETRY) {
            match open_index() {
                Ok(connection) => self.index = Some(connection),
                Err(err) => {
                    tracing::info!("el índice de Windows no responde: {err}");
                    self.index_failed = Some(Instant::now());
                }
            }
        }
        let Some(connection) = &self.index else { return Vec::new() };
        match run_index(connection, &sql) {
            Ok(paths) => paths,
            Err(err) => {
                tracing::debug!("índice de Windows: {err}");
                // La próxima vez, con una conexión nueva.
                self.index = None;
                Vec::new()
            }
        }
    }
}

/// Con céntimos; si no llega a uno entero («1 ars en usd»), con lo que haga falta
/// para que no salga cero.
fn cents(v: f64) -> f64 {
    if v.abs() < 1.0 { v } else { (v * 100.0).round() / 100.0 }
}

fn words(text: &str) -> Vec<String> {
    kyse_ui::fold(text).split_whitespace().map(str::to_string).collect()
}

/// Cuánto se parece un nombre a lo escrito: 0 empieza igual, 1 empieza así
/// alguna palabra, 2 lo contiene.
fn closeness(key: &str, words: &[String]) -> Option<u8> {
    let first = words.first()?;
    if !words.iter().all(|w| key.contains(w.as_str())) {
        return None;
    }
    Some(if key.starts_with(first.as_str()) {
        0
    } else if words.iter().all(|w| key.split(|c: char| !c.is_alphanumeric()).any(|k| k.starts_with(w.as_str()))) {
        1
    } else {
        2
    })
}

// ---------------------------------------------------------------------------
// Índice de Windows

/// La consulta para lo escrito. Solo letras y números: ni comillas ni
/// símbolos que cambien lo que pregunta. Se pide `ItemUrl`: la ruta «para
/// enseñar» lleva los nombres traducidos («C:\\Usuarios») y sin `.lnk`, y no se abre.
fn index_query(text: &str) -> Option<String> {
    let clean: String = text.chars().map(|c| if c.is_alphanumeric() { c } else { ' ' }).collect();
    let words: Vec<String> = clean.split_whitespace().map(|w| format!("CONTAINS(System.FileName, '\"{w}*\"')")).collect();
    (!words.is_empty()).then(|| {
        format!(
            "SELECT TOP {MAX_FILES} System.ItemUrl FROM SystemIndex WHERE SCOPE='file:' AND {} ORDER BY System.DateModified DESC",
            words.join(" AND ")
        )
    })
}

/// `file:C:/Users/ana/a b.txt` → `C:\\Users\\ana\\a b.txt` (no va codificada).
fn path_of_url(url: &str) -> Option<String> {
    let path = url.strip_prefix("file:")?;
    let path = path.strip_prefix("///").unwrap_or(path);
    (!path.is_empty()).then(|| path.replace('/', "\\"))
}

fn open_index() -> windows::core::Result<IDispatch> {
    unsafe {
        let class = CLSIDFromProgID(w!("ADODB.Connection"))?;
        let connection: IDispatch = CoCreateInstance(&class, None, CLSCTX_ALL)?;
        let source = "Provider=Search.CollatorDSO;Extended Properties='Application=Windows';";
        call(&connection, "Open", DISPATCH_METHOD, &mut [VARIANT::from(source)])?;
        // Que un índice atascado no deje el hilo esperando.
        let _ = call(&connection, "CommandTimeout", DISPATCH_PROPERTYPUT, &mut [VARIANT::from(3i32)]);
        Ok(connection)
    }
}

fn run_index(connection: &IDispatch, sql: &str) -> windows::core::Result<Vec<String>> {
    unsafe {
        let result = call(connection, "Execute", DISPATCH_METHOD, &mut [VARIANT::from(sql)])?;
        let records = IDispatch::try_from(&result)?;
        if bool::try_from(&call(&records, "EOF", DISPATCH_PROPERTYGET, &mut [])?)? {
            return Ok(Vec::new());
        }
        // Los argumentos van al revés: adClipString, filas y separadores.
        let mut args = [VARIANT::from("\n"), VARIANT::from("\t"), VARIANT::from(MAX_FILES as i32), VARIANT::from(2i32)];
        let text = BSTR::try_from(&call(&records, "GetString", DISPATCH_METHOD, &mut args)?)?.to_string();
        Ok(text.lines().filter_map(path_of_url).collect())
    }
}

/// Llama a un método o propiedad por su nombre (los argumentos, al revés).
unsafe fn call(object: &IDispatch, name: &str, kind: DISPATCH_FLAGS, args: &mut [VARIANT]) -> windows::core::Result<VARIANT> {
    let name = HSTRING::from(name);
    let mut id = 0;
    object.GetIDsOfNames(&GUID::zeroed(), &PCWSTR(name.as_ptr()), 1, 0, &mut id)?;
    // DISPID_PROPERTYPUT: poner una propiedad necesita nombrar su argumento.
    let mut put = -3;
    let params = DISPPARAMS {
        rgvarg: args.as_mut_ptr(),
        cArgs: args.len() as u32,
        rgdispidNamedArgs: if kind == DISPATCH_PROPERTYPUT { &mut put } else { std::ptr::null_mut() },
        cNamedArgs: u32::from(kind == DISPATCH_PROPERTYPUT),
    };
    let mut result = VARIANT::default();
    object.Invoke(id, &GUID::zeroed(), 0, kind, &params, Some(&mut result), None, None)?;
    Ok(result)
}

// ---------------------------------------------------------------------------
// Everything

/// Pide a Everything una lista (versión Unicode de su IPC).
const EVERYTHING_QUERY_W: usize = 2;
/// Número con el que contesta (cualquiera).
const REPLY: u32 = 0x4B59;

thread_local! {
    static ANSWER: std::cell::RefCell<Option<Vec<String>>> = const { std::cell::RefCell::new(None) };
}

/// `None` si Everything no está abierto o no contesta.
fn everything(text: &str) -> Option<Vec<String>> {
    unsafe {
        let target = FindWindowW(w!("EVERYTHING_TASKBAR_NOTIFICATION"), None).ok()?;
        let class = w!("KyseEverythingReply");
        let wc = WNDCLASSW { lpfnWndProc: Some(on_reply), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        let window = CreateWindowExW(WINDOW_EX_STYLE(0), class, None, WINDOW_STYLE(0), 0, 0, 0, 0, HWND_MESSAGE, None, None, None).ok()?;
        let query = everything_query(window.0 as usize as u32, text);
        let data = COPYDATASTRUCT { dwData: EVERYTHING_QUERY_W, cbData: query.len() as u32, lpData: query.as_ptr() as *mut _ };
        ANSWER.with(|a| a.borrow_mut().take());
        let mut taken = 0usize;
        SendMessageTimeoutW(target, WM_COPYDATA, WPARAM(window.0 as usize), LPARAM(&data as *const _ as isize), SMTO_ABORTIFHUNG, 500, Some(&mut taken));
        let limit = Instant::now() + Duration::from_millis(800);
        let mut answer = None;
        while taken != 0 && Instant::now() < limit {
            answer = ANSWER.with(|a| a.borrow_mut().take());
            if answer.is_some() {
                break;
            }
            MsgWaitForMultipleObjects(None, false, 50, QS_ALLINPUT);
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                DispatchMessageW(&msg);
            }
        }
        let _ = DestroyWindow(window);
        answer
    }
}

/// `EVERYTHING_IPC_QUERYW`: a quién contestar, con qué número, opciones,
/// desde cuál, cuántos y el texto.
fn everything_query(reply_to: u32, text: &str) -> Vec<u8> {
    let mut out: Vec<u8> = [reply_to, REPLY, 0, 0, MAX_FILES as u32].iter().flat_map(|n| n.to_le_bytes()).collect();
    out.extend(text.trim().encode_utf16().chain(std::iter::once(0)).flat_map(u16::to_le_bytes));
    out
}

/// `EVERYTHING_IPC_LISTW`: siete números (el sexto, cuántos vienen) y por
/// cada uno sus marcas y dónde empiezan su nombre y su carpeta.
fn everything_list(data: &[u8]) -> Vec<String> {
    let number = |at: usize| data.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    let text = |at: usize| -> Option<String> {
        let units: Vec<u16> = data.get(at..)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|&u| u != 0).collect();
        Some(String::from_utf16_lossy(&units))
    };
    let count = number(20).unwrap_or(0).min(MAX_FILES);
    (0..count)
        .filter_map(|i| {
            let at = 28 + i * 12;
            let (name, folder) = (text(number(at + 4)?)?, text(number(at + 8)?)?);
            Some(if folder.is_empty() { name } else { format!("{}\\{name}", folder.trim_end_matches('\\')) })
        })
        .collect()
}

unsafe extern "system" fn on_reply(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_COPYDATA && lparam.0 != 0 {
        let data = &*(lparam.0 as *const COPYDATASTRUCT);
        if data.dwData == REPLY as usize && !data.lpData.is_null() {
            let bytes = std::slice::from_raw_parts(data.lpData as *const u8, data.cbData as usize);
            ANSWER.with(|a| *a.borrow_mut() = Some(everything_list(bytes)));
            return LRESULT(1);
        }
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_copies_the_converted_measure() {
        let found = conversion("15 km en millas").unwrap();
        assert!(found.title.ends_with("mi"), "{}", found.title);
        assert!(found.sub.starts_with("15 km"), "{}", found.sub);
        assert!(matches!(found.hit, Hit::Copy(c) if c == found.title));
    }

    #[test]
    fn the_closest_names_go_first() {
        let near = |key: &str, text: &str| closeness(key, &words(text));
        assert_eq!(near("photoshop", "Phot"), Some(0));
        assert_eq!(near("visual studio code", "code"), Some(1));
        assert_eq!(near("photoshop", "shop"), Some(2));
        assert_eq!(near("photoshop", "word"), None);
        assert_eq!(near("photoshop", ""), None);
    }

    #[test]
    fn the_index_query_cannot_be_broken() {
        let sql = index_query("fac'tura\" 2026%").unwrap();
        assert!(sql.contains("'\"fac*\"'") && sql.contains("'\"tura*\"'") && sql.contains("'\"2026*\"'"), "{sql}");
        assert_eq!(index_query("'\"--"), None);
    }

    #[test]
    fn everything_answers_are_read() {
        let mut data: Vec<u8> = [0u32, 2, 2, 0, 0, 2, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        let base = 28 + 24;
        let texts = ["a.txt", "C:\\x", "b.txt", "D:\\"];
        let mut offsets = Vec::new();
        let mut tail = Vec::new();
        for t in texts {
            offsets.push((base + tail.len()) as u32);
            tail.extend(t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
        }
        for i in 0..2 {
            for n in [0, offsets[i * 2], offsets[i * 2 + 1]] {
                data.extend(n.to_le_bytes());
            }
        }
        data.extend(tail);
        assert_eq!(everything_list(&data), ["C:\\x\\a.txt", "D:\\b.txt"]);
        assert!(everything_list(&data[..30]).is_empty(), "una respuesta cortada no rompe nada");
        assert_eq!(everything_query(7, " hola ").len(), 20 + 10);
    }

    /// Con las apps y el índice de este PC.
    #[test]
    fn finds_what_is_on_this_pc() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        assert!(kyse_ui::start_apps().len() > 5);
        // Puede no haber índice, o estar apagado, y entonces falla hasta lo más
        // simple. Si responde, la consulta tiene que ser válida.
        if let Ok(connection) = open_index() {
            if run_index(&connection, "SELECT TOP 1 System.ItemUrl FROM SystemIndex").is_ok() {
                run_index(&connection, &index_query("a").unwrap()).unwrap();
            }
        }
    }
}
