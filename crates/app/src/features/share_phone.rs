//! Send files to the phone and receive them from it: a minimal web server on
//! the home network, only while something is shared, and a QR code with its
//! address. The address carries a random key so other devices on the network
//! can't guess it. What arrives goes to Downloads › From phone, always with a
//! new name. It is turned off with "Stop sharing" or after a while without
//! downloads.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};
use kyse_ui::QrView;

/// Without downloads in this time, sharing stops by itself.
const IDLE: Duration = Duration::from_secs(20 * 60);

/// At most this many headers are read in each request.
const MAX_HEADERS: usize = 100;

/// What the phone is offered.
enum Content {
    /// Files to download.
    Files(Vec<PathBuf>),
    /// A page to send its own: which folder they go to and who to tell.
    Inbox { folder: PathBuf, arrived: Box<dyn Fn(PathBuf) + Send + Sync> },
}

pub struct Share {
    stop: Arc<AtomicBool>,
    last_use: Arc<Mutex<Instant>>,
}

impl Share {
    /// Starts sharing `paths` (folders are ignored).
    pub fn start(paths: &[PathBuf]) -> Result<(Self, QrView)> {
        let files: Vec<PathBuf> = paths.iter().filter(|p| p.is_file()).cloned().collect();
        if files.is_empty() {
            bail!(t!("Elige archivos (las carpetas no se pueden pasar)"));
        }
        let count = files.len();
        let first = files[0].file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let title = if count == 1 { first } else { tf!("{count} archivos") };
        Self::open(Content::Files(files), title, t!("Escanéalo con la cámara del móvil (misma wifi)"))
    }

    /// Waits for files from the phone; `arrived` is called with each one, from
    /// another thread.
    pub fn receive(arrived: impl Fn(PathBuf) + Send + Sync + 'static) -> Result<(Self, QrView)> {
        let folder = super::downloads::downloads_dir().context("No encontré la carpeta Descargas")?.join(t!("Del móvil"));
        std::fs::create_dir_all(&folder).with_context(|| tf!("crear {}", folder.display()))?;
        let content = Content::Inbox { folder, arrived: Box::new(arrived) };
        Self::open(content, t!("Recibir del móvil").into(), t!("Escanéalo con la cámara del móvil (misma wifi) y elige qué enviar"))
    }

    fn open(content: Content, title: String, sub: &str) -> Result<(Self, QrView)> {
        let ip = local_ip().context("No encuentro la red de casa")?;
        let listener = TcpListener::bind(("0.0.0.0", 0)).context("No pude abrir el servidor")?;
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        let token = token();
        let url = format!("http://{ip}:{port}/{token}/");
        let qr = qrcodegen::QrCode::encode_text(&url, qrcodegen::QrCodeEcc::Medium).map_err(|e| anyhow::anyhow!("QR: {e:?}"))?;
        let size = qr.size() as usize;
        let modules = (0..size * size).map(|i| qr.get_module((i % size) as i32, (i / size) as i32)).collect();

        let stop = Arc::new(AtomicBool::new(false));
        let last_use = Arc::new(Mutex::new(Instant::now()));
        let (stop2, last2) = (stop.clone(), last_use.clone());
        let content = Arc::new(content);
        std::thread::Builder::new().name("share-phone".into()).spawn(move || serve(listener, token, content, stop2, last2))?;
        tracing::info!("compartiendo con el móvil en el puerto {port}");
        let view = QrView { title, sub: sub.into(), url, size, modules };
        Ok((Self { stop, last_use }, view))
    }

    /// It has been too long without anyone downloading anything.
    pub fn idle(&self) -> bool {
        self.last_use.lock().map(|t| t.elapsed() > IDLE).unwrap_or(true)
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The PC's IP on the local network. A UDP socket "connected" to a
/// documentation address (which is never routed) sends nothing: it only asks
/// Windows which interface it would go out through.
fn local_ip() -> Option<std::net::IpAddr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

fn token() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    let mut n = h.finish();
    const ALPHABET: &[u8] = b"abcdefghijkmnpqrstuvwxyz23456789";
    (0..12)
        .map(|_| {
            let c = ALPHABET[(n % ALPHABET.len() as u64) as usize] as char;
            n /= ALPHABET.len() as u64;
            if n == 0 {
                n = h.finish().rotate_left(17) | 1;
            }
            c
        })
        .collect()
}

fn serve(listener: TcpListener, token: String, content: Arc<Content>, stop: Arc<AtomicBool>, last_use: Arc<Mutex<Instant>>) {
    while !stop.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _)) => {
                let (token, content, stop, last) = (token.clone(), content.clone(), stop.clone(), last_use.clone());
                let _ = std::thread::Builder::new().name("share-phone-conn".into()).spawn(move || {
                    keep_private(&stream);
                    let end = stream.try_clone();
                    if let Err(err) = handle(stream, &token, &content, &stop, &last) {
                        tracing::debug!("pasar al móvil: {err:#}");
                    }
                    // It says goodbye even if another program inherited the connection.
                    if let Ok(end) = end {
                        let _ = end.shutdown(Shutdown::Write);
                    }
                });
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(150)),
            Err(err) => {
                tracing::warn!("pasar al móvil: {err}");
                std::thread::sleep(Duration::from_millis(500));
            }
        }
    }
    tracing::info!("se dejó de compartir con el móvil");
}

/// Windows lets the programs Kyse opens (a script, for example) inherit the
/// accepted connections: the phone would be left waiting for them to end.
fn keep_private(stream: &TcpStream) {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Foundation::{SetHandleInformation, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT};
    let handle = HANDLE(stream.as_raw_socket() as *mut _);
    unsafe {
        let _ = SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0));
    }
}

fn handle(stream: TcpStream, token: &str, content: &Content, stop: &AtomicBool, last_use: &Mutex<Instant>) -> Result<()> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(10)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut line = String::new();
    reader.by_ref().take(8192).read_line(&mut line)?;
    // Of the headers, only the size of what they send matters.
    let mut length = None;
    for n in 0.. {
        // A browser sends about twenty; without a limit, the connection would never
        // end.
        if n == MAX_HEADERS {
            bail!("demasiadas cabeceras");
        }
        let mut header = String::new();
        if reader.by_ref().take(8192).read_line(&mut header)? == 0 || header.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = header.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<u64>().ok();
            }
        }
    }
    let mut out = stream;
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or("/");
    let route = match content {
        Content::Files(files) => route(path, token, files.len()),
        Content::Inbox { .. } => inbox_route(&method, path, token),
    };
    if !matches!(route, Route::NotFound) {
        if let Ok(mut t) = last_use.lock() {
            *t = Instant::now();
        }
    }
    match route {
        Route::Index => {
            let body = match content {
                Content::Files(files) => index_page(token, files),
                Content::Inbox { .. } => inbox_page(token),
            };
            write!(out, "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len())?;
            out.write_all(body.as_bytes())?;
        }
        Route::Upload(name) => {
            let Content::Inbox { folder, arrived } = content else { return Ok(()) };
            let result = match length {
                Some(length) => receive(&mut reader, folder, &name, length, stop, last_use),
                None => Err(anyhow::anyhow!("sin tamaño")),
            };
            let status = if result.is_ok() { "200 OK" } else { "500 Internal Server Error" };
            write!(out, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
            arrived(result?);
        }
        Route::File(i) => {
            let Content::Files(files) = content else { return Ok(()) };
            let file = &files[i];
            let mut f = std::fs::File::open(file)?;
            let len = f.metadata()?.len();
            let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| t!("archivo").into());
            let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() && c != '"' && c != '\\' || c == ' ' { c } else { '_' }).collect();
            write!(
                out,
                "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nContent-Disposition: attachment; filename=\"{ascii}\"; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n",
                percent(&name)
            )?;
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let n = f.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                out.write_all(&buf[..n])?;
                if let Ok(mut t) = last_use.lock() {
                    *t = Instant::now();
                }
            }
        }
        Route::NotFound => {
            let body = t!("No encontrado");
            write!(out, "HTTP/1.1 404 Not Found\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())?;
        }
    }
    out.flush()?;
    Ok(())
}

#[derive(Debug, PartialEq)]
enum Route {
    Index,
    File(usize),
    /// The phone sends a file with this name.
    Upload(String),
    NotFound,
}

/// `/<key>/` is the list and `/<key>/<n>/<name>` each file.
fn route(path: &str, token: &str, count: usize) -> Route {
    let path = path.split('?').next().unwrap_or("");
    let Some(rest) = path.strip_prefix('/').and_then(|p| p.strip_prefix(token)) else { return Route::NotFound };
    if rest.is_empty() || rest == "/" {
        return Route::Index;
    }
    let index = rest.trim_start_matches('/').split('/').next().and_then(|n| n.parse::<usize>().ok());
    match index {
        Some(i) if i < count => Route::File(i),
        _ => Route::NotFound,
    }
}

/// `/<key>/` is the page for sending and `POST /<key>/<name>` each file.
fn inbox_route(method: &str, path: &str, token: &str) -> Route {
    let path = path.split('?').next().unwrap_or("");
    let Some(rest) = path.strip_prefix('/').and_then(|p| p.strip_prefix(token)) else { return Route::NotFound };
    match (method, rest.strip_prefix('/').unwrap_or(rest)) {
        ("GET", "") => Route::Index,
        ("POST", name) if rest.starts_with('/') && !name.is_empty() => Route::Upload(unescape_url(name)),
        _ => Route::NotFound,
    }
}

fn unescape_url(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let code = (bytes[i] == b'%').then(|| bytes.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(code.unwrap_or(bytes[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A name Windows accepts and that doesn't leave its folder, whatever comes in.
fn safe_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let clean: String = last.chars().map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let clean = clean.trim_matches([' ', '.']);
    if clean.is_empty() {
        return t!("archivo").into();
    }
    // Trimmed before the extension.
    let (stem, ext) = match clean.rsplit_once('.') {
        Some((stem, ext)) if ext.chars().count() <= 12 => (stem, format!(".{ext}")),
        _ => (clean, String::new()),
    };
    let stem: String = stem.chars().take(120).collect();
    let device = stem.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |p: &str| device.strip_prefix(p).is_some_and(|n| n.chars().count() == 1);
    let reserved = matches!(device.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT");
    format!("{}{stem}{ext}", if reserved { "_" } else { "" })
}

/// Saves what arrives. Meanwhile it is called `.part`, and when it ends it
/// takes its name, or "foto (2).jpg" if there already is one.
fn receive(from: &mut impl Read, folder: &Path, name: &str, length: u64, stop: &AtomicBool, last_use: &Mutex<Instant>) -> Result<PathBuf> {
    let name = safe_name(name);
    let part = folder.join(format!("{}.part", token()));
    let mut save = || -> Result<()> {
        let mut file = std::fs::File::create_new(&part)?;
        let mut left = length;
        let mut buf = vec![0u8; 256 * 1024];
        while left > 0 {
            if stop.load(Ordering::Relaxed) {
                bail!("se dejó de compartir");
            }
            let want = left.min(buf.len() as u64) as usize;
            let n = from.read(&mut buf[..want])?;
            if n == 0 {
                bail!("se cortó");
            }
            file.write_all(&buf[..n])?;
            left -= n as u64;
            if let Ok(mut t) = last_use.lock() {
                *t = Instant::now();
            }
        }
        Ok(())
    };
    let moved = save().and_then(|()| {
        let path = Path::new(&name);
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
        for n in 1..1000 {
            let target = folder.join(if n == 1 { name.clone() } else { format!("{stem} ({n}){ext}") });
            // Reserve the name: two at once don't overwrite each other.
            if std::fs::File::create_new(&target).is_ok() {
                std::fs::rename(&part, &target)?;
                return Ok(target);
            }
        }
        bail!("demasiados con el mismo nombre")
    });
    if moved.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    moved
}

/// What the two pages share.
const STYLE: &str = ":root{color-scheme:light dark;--bg:#f3f3f3;--card:#fff;--text:#1b1b1b;--sub:#616161;--accent:#005fb8;--on:#fff}\
@media (prefers-color-scheme:dark){:root{--bg:#202020;--card:#2c2c2c;--text:#fff;--sub:#c5c5c5;--accent:#60cdff;--on:#000}}\
body{margin:0;font:16px system-ui,sans-serif;background:var(--bg);color:var(--text)}main{max-width:560px;margin:0 auto;padding:24px 16px}\
h1{font-size:20px;font-weight:600;margin:0 0 4px}p{color:var(--sub);margin:0 0 20px}ul{list-style:none;padding:0;margin:0}";

fn inbox_page(token: &str) -> String {
    let text = |t: &str| escape(t).replace('\'', "&#39;");
    format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>Kyse</title><style>{STYLE}\
label{{display:block;padding:18px;margin-bottom:20px;border-radius:8px;background:var(--accent);color:var(--on);text-align:center;font-weight:600}}\
label:focus-within{{outline:2px solid var(--text);outline-offset:2px}}input{{position:absolute;opacity:0;width:1px;height:1px}}\
li{{padding:14px 16px;margin-bottom:8px;background:var(--card);border-radius:8px}}li div{{display:flex;justify-content:space-between;gap:12px}}\
.n{{overflow-wrap:anywhere}}.s{{color:var(--sub);white-space:nowrap}}progress{{width:100%;height:6px;margin-top:10px;accent-color:var(--accent)}}\
</style></head><body><main><h1>{title}</h1><p>{sub}</p><label>{pick}<input type=\"file\" multiple></label><ul aria-live=\"polite\"></ul></main>\
<script>\
const list=document.querySelector('ul'),input=document.querySelector('input');let queue=Promise.resolve();\
function send(f){{const li=document.createElement('li');li.innerHTML='<div><span class=n></span><span class=s></span></div><progress max=1 value=0></progress>';\
li.querySelector('.n').textContent=f.name;list.prepend(li);const s=li.querySelector('.s'),b=li.querySelector('progress');\
queue=queue.then(()=>new Promise(done=>{{const x=new XMLHttpRequest();x.open('POST','/{token}/'+encodeURIComponent(f.name));\
x.upload.onprogress=e=>{{if(e.lengthComputable){{b.value=e.loaded/e.total;s.textContent=Math.round(100*e.loaded/e.total)+' %'}}}};\
x.onload=()=>{{s.textContent=x.status===200?'{ok}':'{bad}';b.remove();done()}};x.onerror=()=>{{s.textContent='{bad}';b.remove();done()}};x.send(f)}}))}}\
input.onchange=()=>{{[...input.files].forEach(send);input.value=''}};\
</script></body></html>",
        lang = kyse_core::i18n::language().code(),
        title = text(t!("Enviar al PC")),
        sub = text(t!("Llegan a la carpeta Descargas del PC.")),
        pick = text(t!("Elegir fotos o archivos")),
        ok = text(t!("Enviado")),
        bad = text(t!("No llegó")),
    )
}

fn index_page(token: &str, files: &[PathBuf]) -> String {
    let mut rows = String::new();
    for (i, f) in files.iter().enumerate() {
        let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let size = f.metadata().map(|m| kyse_ui::fmt_bytes(m.len())).unwrap_or_default();
        rows.push_str(&format!(
            "<li><a href=\"/{token}/{i}/{}\" download><span class=\"n\">{}</span><span class=\"s\">{size}</span></a></li>",
            percent(&name),
            escape(&name)
        ));
    }
    format!(
        "<!DOCTYPE html><html lang=\"{lang}\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>Kyse</title><style>{STYLE}\
li a{{display:flex;justify-content:space-between;gap:12px;padding:16px;margin-bottom:8px;background:var(--card);border-radius:8px;color:var(--text);text-decoration:none}}\
li a:focus-visible{{outline:2px solid var(--accent)}}.n{{overflow-wrap:anywhere}}.s{{color:var(--sub);white-space:nowrap}}\
</style></head><body><main><h1>{title}</h1><p>{text}</p><ul>{rows}</ul></main></body></html>",
        lang = kyse_core::i18n::language().code(),
        title = t!("Archivos desde el PC"),
        text = t!("Toca uno para descargarlo."),
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn percent(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_need_the_token() {
        assert_eq!(route("/abc/", "abc", 2), Route::Index);
        assert_eq!(route("/abc", "abc", 2), Route::Index);
        assert_eq!(route("/abc/1/foto.jpg", "abc", 2), Route::File(1));
        assert_eq!(route("/abc/2/x", "abc", 2), Route::NotFound);
        assert_eq!(route("/otra/0/x", "abc", 2), Route::NotFound);
        assert_eq!(route("/", "abc", 2), Route::NotFound);
    }

    #[test]
    fn tokens_are_random_and_url_safe() {
        let (a, b) = (token(), token());
        assert_eq!(a.len(), 12);
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn names_are_escaped() {
        assert_eq!(percent("año 1.jpg"), "a%C3%B1o%201.jpg");
        assert_eq!(escape("<a&b>"), "&lt;a&amp;b&gt;");
    }

    #[test]
    fn names_from_the_phone_are_harmless() {
        assert_eq!(safe_name("foto 1.jpg"), "foto 1.jpg");
        assert_eq!(safe_name("../../Windows/x.exe"), "x.exe");
        assert_eq!(safe_name("..\\..\\x"), "x");
        assert_eq!(safe_name("a:b?.txt"), "a_b_.txt");
        assert_eq!(safe_name("con.txt"), "_con.txt");
        assert_eq!(safe_name("LPT1"), "_LPT1");
        assert_eq!(safe_name("..."), "archivo");
        assert!(safe_name(&format!("{}.jpg", "ñ".repeat(400))).ends_with("ñ.jpg"));
        assert_eq!(unescape_url("a%C3%B1o%201%"), "año 1%");
    }

    #[test]
    fn receives_files_and_never_overwrites() {
        let dir = std::env::temp_dir().join(format!("kyse-inbox-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let last = Arc::new(Mutex::new(Instant::now()));
        let got = Arc::new(Mutex::new(Vec::new()));
        let got2 = got.clone();
        let inbox = Content::Inbox { folder: dir.clone(), arrived: Box::new(move |p| got2.lock().unwrap().push(p)) };
        let (s2, l2) = (stop.clone(), last.clone());
        let server = std::thread::spawn(move || serve(listener, "tok".into(), Arc::new(inbox), s2, l2));
        let ask = |request: &str| {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            c.write_all(request.as_bytes()).unwrap();
            let _ = c.shutdown(Shutdown::Write);
            let mut reply = String::new();
            c.read_to_string(&mut reply).unwrap();
            reply
        };
        assert!(ask("GET /tok/ HTTP/1.1\r\n\r\n").contains("type=\"file\""));
        for body in ["uno", "dos!"] {
            let reply = ask(&format!("POST /tok/mi%20foto.jpg HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()));
            assert!(reply.starts_with("HTTP/1.1 200"), "{reply}");
        }
        assert_eq!(std::fs::read(dir.join("mi foto.jpg")).unwrap(), b"uno");
        assert_eq!(std::fs::read(dir.join("mi foto (2).jpg")).unwrap(), b"dos!");
        // Cut halfway, without a size or without the key: it leaves nothing.
        assert!(ask("POST /tok/x HTTP/1.1\r\nContent-Length: 9\r\n\r\nabc").starts_with("HTTP/1.1 500"));
        assert!(ask("POST /tok/x HTTP/1.1\r\n\r\nabc").starts_with("HTTP/1.1 500"));
        assert!(ask("POST /mal/x HTTP/1.1\r\nContent-Length: 0\r\n\r\n").starts_with("HTTP/1.1 404"));
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
        assert_eq!(got.lock().unwrap().len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn serves_a_file_end_to_end() {
        let dir = std::env::temp_dir().join(format!("kyse-share-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("hola.txt");
        std::fs::write(&file, b"contenido").unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = Arc::new(AtomicBool::new(false));
        let last = Arc::new(Mutex::new(Instant::now()));
        let (s2, l2) = (stop.clone(), last.clone());
        let files = Arc::new(Content::Files(vec![file.clone()]));
        let server = std::thread::spawn(move || serve(listener, "tok".into(), files, s2, l2));
        let get = |path: &str| {
            let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
            write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut body = String::new();
            c.read_to_string(&mut body).unwrap();
            body
        };
        assert!(get("/tok/").contains("hola.txt"));
        let reply = get("/tok/0/hola.txt");
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert!(reply.ends_with("contenido"));
        assert!(get("/mal/0/hola.txt").starts_with("HTTP/1.1 404"));
        // Whoever keeps sending headers gets no answer.
        let mut c = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(c, "GET /tok/ HTTP/1.1\r\n{}\r\n", "X: y\r\n".repeat(MAX_HEADERS + 1)).unwrap();
        let mut body = Vec::new();
        let _ = c.read_to_end(&mut body);
        assert!(body.is_empty());
        stop.store(true, Ordering::Relaxed);
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
