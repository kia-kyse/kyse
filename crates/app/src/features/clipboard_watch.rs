//! Clean links: when a URL with tracking (`utm_…`, `fbclid`…) is copied, it is
//! replaced in the clipboard by the same one without it.
//!
//! A message-only window receives `WM_CLIPBOARDUPDATE`. Rewriting the link
//! causes another notice, but by then the link is clean and isn't touched.
//!
//! It also keeps the history of copied texts and images (in memory; only pinned
//! entries are written to disk). What a password manager marks as private is
//! left out.

use std::cell::{Cell, RefCell};
use std::sync::{Arc, Mutex};

use kyse_core::url::clean_url;
use super::clipboard_image::{self, Image, Raw};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, IsClipboardFormatAvailable, RegisterClipboardFormatW, RemoveClipboardFormatListener,
};
use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, HWND_MESSAGE, KillTimer, PostMessageW, RegisterClassW, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP, WM_CLIPBOARDUPDATE, WM_TIMER, WNDCLASSW,
};

/// Until when to ignore what goes through the clipboard: Kyse uses it to read
/// the selected text and then leave it as it was.
static QUIET_UNTIL: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

/// Don't note or clean what is copied during `ms` milliseconds.
pub fn quiet_for(ms: u64) {
    if let Ok(mut q) = QUIET_UNTIL.lock() {
        *q = Some(std::time::Instant::now() + std::time::Duration::from_millis(ms));
    }
}

fn quiet() -> bool {
    QUIET_UNTIL.lock().ok().and_then(|q| *q).is_some_and(|t| std::time::Instant::now() < t)
}

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
    static CLEANED: Cell<bool> = const { Cell::new(false) };
    static HISTORY: RefCell<History> = RefCell::new(History::default());
}

/// Something copied.
#[derive(Debug, Clone)]
pub struct Entry {
    pub id: u64,
    /// Empty if it is an image.
    pub text: String,
    pub pinned: bool,
    pub image: Option<Arc<Image>>,
    /// Time at which the image was copied (empty if it comes from another day).
    pub time: String,
}

/// Images kept and how much they can take up all together (pinned ones apart).
const MAX_IMAGES: usize = 10;
const MAX_IMAGE_BYTES: usize = 60 * 1024 * 1024;

/// Images already prepared on another thread, waiting to enter the history.
static INBOX: Mutex<Vec<(Image, bool)>> = Mutex::new(Vec::new());
const WM_IMAGE: u32 = WM_APP + 1;

#[derive(Default)]
struct History {
    enabled: bool,
    size: usize,
    images: bool,
    /// Most recent first.
    entries: Vec<Entry>,
    next_id: u64,
    loaded: bool,
}

impl History {
    fn add(&mut self, text: String) {
        if text.trim().is_empty() || text.len() > 100_000 {
            return;
        }
        // Copying the same thing again moves it to the top (and keeps it pinned if it
        // was).
        let pinned = match self.entries.iter().position(|e| e.image.is_none() && e.text == text) {
            Some(i) => self.entries.remove(i).pinned,
            None => false,
        };
        self.next_id += 1;
        self.entries.insert(0, Entry { id: self.next_id, text, pinned, image: None, time: String::new() });
        self.trim();
    }

    fn add_image(&mut self, image: Image, time: String) {
        let pinned = match self.entries.iter().position(|e| e.image.as_ref().is_some_and(|i| i.hash == image.hash)) {
            Some(i) => self.entries.remove(i).pinned,
            None => false,
        };
        self.next_id += 1;
        self.entries.insert(0, Entry { id: self.next_id, text: String::new(), pinned, image: Some(Arc::new(image)), time });
        self.trim();
    }

    /// Out go the oldest unpinned ones, down to `size`.
    fn trim(&mut self) {
        // Images take up much more than text: they have their own limit.
        let (mut count, mut bytes) = (0, 0);
        self.entries.retain(|e| match &e.image {
            Some(image) if !e.pinned => {
                count += 1;
                bytes += image.png.len();
                count == 1 || count <= MAX_IMAGES && bytes <= MAX_IMAGE_BYTES
            }
            _ => true,
        });
        while self.entries.len() > self.size {
            // What was just copied stays even if the pinned ones already fill the list.
            match self.entries.iter().rposition(|e| !e.pinned) {
                Some(i) if i > 0 => {
                    self.entries.remove(i);
                }
                _ => break,
            }
        }
    }

    fn load(&mut self, hwnd: HWND) {
        if self.loaded {
            return;
        }
        self.loaded = true;
        load_images(hwnd);
        let Ok(bytes) = std::fs::read(pins_file()) else { return };
        let text = String::from_utf8_lossy(&bytes);
        for pin in text.split(PIN_SEPARATOR).filter(|t| !t.is_empty()) {
            self.next_id += 1;
            self.entries.push(Entry { id: self.next_id, text: pin.to_string(), pinned: true, image: None, time: String::new() });
        }
    }

    fn save_pins(&self) {
        let pins: Vec<&str> = self.entries.iter().filter(|e| e.pinned && e.image.is_none()).map(|e| e.text.as_str()).collect();
        if let Err(err) = kyse_core::paths::write_atomic(&pins_file(), pins.join(PIN_SEPARATOR)) {
            tracing::warn!("couldn't save the pinned entries: {err}");
        }
    }
}

/// ASCII record separator: it doesn't appear in normal text.
const PIN_SEPARATOR: &str = "\u{1E}";

fn pins_file() -> std::path::PathBuf {
    kyse_core::paths::config_dir().join("portapapeles-fijado.txt")
}

/// The pinned images, one per file.
fn images_dir() -> std::path::PathBuf {
    kyse_core::paths::config_dir().join("portapapeles-fijado")
}

fn image_file(image: &Image) -> std::path::PathBuf {
    images_dir().join(format!("{:016x}.png", image.hash))
}

/// Saves or deletes the file of an image that is pinned or unpinned.
fn keep_image(image: &Image, keep: bool) {
    let path = image_file(image);
    let result = if keep { std::fs::create_dir_all(images_dir()).and_then(|()| std::fs::write(&path, &image.png)) } else { std::fs::remove_file(&path) };
    if let Err(err) = result {
        tracing::warn!("pinned image {}: {err}", path.display());
    }
}

/// Prepares images on another thread (decompressing a capture is slow) and
/// tells the window when they are ready.
fn prepare(hwnd: HWND, images: impl FnOnce() -> Vec<Raw> + Send + 'static, pinned: bool) {
    let hwnd = hwnd.0 as isize;
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        for raw in images() {
            match clipboard_image::build(raw) {
                Ok(image) => {
                    if let Ok(mut inbox) = INBOX.lock() {
                        inbox.push((image, pinned));
                    }
                }
                Err(err) => tracing::debug!("clipboard image: {err}"),
            }
        }
        unsafe {
            let _ = PostMessageW(HWND(hwnd as *mut _), WM_IMAGE, WPARAM(0), LPARAM(0));
            CoUninitialize();
        }
    });
}

fn load_images(hwnd: HWND) {
    prepare(
        hwnd,
        || {
            let files = std::fs::read_dir(images_dir()).into_iter().flatten().flatten();
            files.filter(|f| f.path().extension().is_some_and(|x| x == "png")).filter_map(|f| std::fs::read(f.path()).ok()).map(Raw::Png).collect()
        },
        true,
    );
}

/// Puts the images that are ready into the history.
fn take_images() {
    let ready = INBOX.lock().map(|mut inbox| std::mem::take(&mut *inbox)).unwrap_or_default();
    HISTORY.with(|h| {
        let mut h = h.borrow_mut();
        for (image, pinned) in ready {
            if pinned {
                h.next_id += 1;
                let id = h.next_id;
                h.entries.push(Entry { id, text: String::new(), pinned, image: Some(Arc::new(image)), time: String::new() });
            } else if h.enabled && h.images {
                h.add_image(image, crate::platform::local_time());
            }
        }
    });
}

pub struct ClipboardWatch {
    hwnd: HWND,
}

impl ClipboardWatch {
    pub fn new() -> Option<Self> {
        unsafe {
            let instance = GetModuleHandleW(None).ok()?;
            let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: instance.into(), lpszClassName: w!("Kyse.Clipboard"), ..Default::default() };
            RegisterClassW(&class);
            let hwnd = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("Kyse.Clipboard"),
                None,
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                None,
                instance,
                None,
            )
            .ok()?;
            if let Err(err) = AddClipboardFormatListener(hwnd) {
                tracing::warn!("couldn't listen to the clipboard: {err}");
                let _ = DestroyWindow(hwnd);
                return None;
            }
            Some(Self { hwnd })
        }
    }

    pub fn set_enabled(&self, on: bool) {
        ENABLED.with(|e| e.set(on));
    }

    /// History on, and how many entries it keeps.
    pub fn set_history(&self, enabled: bool, size: usize, images: bool) {
        HISTORY.with(|h| {
            let mut h = h.borrow_mut();
            h.enabled = enabled;
            h.images = images;
            if !images {
                h.entries.retain(|e| e.pinned || e.image.is_none());
            }
            h.size = size.clamp(5, 500);
            if enabled {
                h.load(self.hwnd);
                h.trim();
            } else {
                // Off: what was copied is forgotten (what is pinned stays on disk).
                h.entries.retain(|e| e.pinned);
            }
        });
    }

    /// Kyse paused: it stops noting what is copied, without forgetting what is
    /// there.
    pub fn set_recording(&self, on: bool) {
        HISTORY.with(|h| h.borrow_mut().enabled = on);
    }

    /// What `show` makes of the last `most` entries, most recent first. Without
    /// copying them: each one can be 100 KB of text.
    pub fn list<T>(&self, most: usize, show: impl FnMut(&Entry) -> T) -> Vec<T> {
        HISTORY.with(|h| h.borrow().entries.iter().take(most).map(show).collect())
    }

    pub fn entry(&self, id: u64) -> Option<Entry> {
        HISTORY.with(|h| h.borrow().entries.iter().find(|e| e.id == id).cloned())
    }

    pub fn toggle_pin(&self, id: u64) {
        HISTORY.with(|h| {
            let mut h = h.borrow_mut();
            if let Some(e) = h.entries.iter_mut().find(|e| e.id == id) {
                e.pinned = !e.pinned;
                if let Some(image) = &e.image {
                    return keep_image(image, e.pinned);
                }
            }
            h.save_pins();
        });
    }

    pub fn delete(&self, id: u64) {
        HISTORY.with(|h| {
            let mut h = h.borrow_mut();
            let Some(i) = h.entries.iter().position(|e| e.id == id) else { return };
            let gone = h.entries.remove(i);
            match &gone.image {
                _ if !gone.pinned => {}
                Some(image) => keep_image(image, false),
                None => h.save_pins(),
            }
        });
    }

    /// Was a link cleaned since last time? (to tell it on the island)
    pub fn take_cleaned(&self) -> bool {
        CLEANED.with(|c| c.replace(false))
    }
}

impl Drop for ClipboardWatch {
    fn drop(&mut self) {
        unsafe {
            let _ = RemoveClipboardFormatListener(self.hwnd);
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// Timer that waits for the copy to finish, and how long it waits.
const SETTLED: usize = 1;
const SETTLE_MS: u32 = 100;

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_CLIPBOARDUPDATE {
        // Whoever just copied may still be using the clipboard: reading it at that very
        // moment would make their copy fail. Wait for it to settle.
        if !quiet() {
            SetTimer(hwnd, SETTLED, SETTLE_MS, None);
        }
        return LRESULT(0);
    }
    if msg == WM_IMAGE {
        take_images();
        return LRESULT(0);
    }
    if msg == WM_TIMER && wparam.0 == SETTLED {
        let _ = KillTimer(hwnd, SETTLED);
        if quiet() {
            return LRESULT(0);
        }
        let (clean, keep) = (ENABLED.with(Cell::get), HISTORY.with(|h| h.borrow().enabled));
        // Looked at before cleaning the link: rewriting it loses the mark.
        if !(clean || keep) || private_copy(hwnd) {
            return LRESULT(0);
        }
        let mut text = arboard::Clipboard::new().and_then(|mut c| c.get_text()).ok();
        if clean {
            if let Some(link) = text.as_deref().and_then(clean_link) {
                CLEANED.with(|c| c.set(true));
                text = Some(link);
            }
        }
        if keep {
            if let Some(text) = text {
                HISTORY.with(|h| h.borrow_mut().add(text));
            } else if HISTORY.with(|h| h.borrow().images) {
                // Only without text: Excel and others also copy a picture of the cells.
                if let Some(raw) = clipboard_image::read(hwnd) {
                    prepare(hwnd, move || vec![raw], false);
                }
            }
        }
        return LRESULT(0);
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Password managers mark what they copy so that it isn't kept.
fn private_copy(hwnd: HWND) -> bool {
    let marked = |name| unsafe {
        let format = RegisterClipboardFormatW(name);
        (format != 0 && IsClipboardFormatAvailable(format).is_ok()).then_some(format)
    };
    if marked(w!("ExcludeClipboardContentFromMonitorProcessing")).or_else(|| marked(w!("Clipboard Viewer Ignore"))).is_some() {
        return true;
    }
    // This one carries a number: 0 is "don't keep it" and 1, "yes, keep it".
    marked(w!("CanIncludeInClipboardHistory")).is_some_and(|format| clipboard_image::read_number(hwnd, format) != Some(1))
}

/// Leaves the copied link in the clipboard without its tracking, if it had any.
fn clean_link(text: &str) -> Option<String> {
    // Long texts aren't a single link.
    if text.len() > 4096 {
        return None;
    }
    let clean = clean_url(text)?;
    match arboard::Clipboard::new().and_then(|mut c| c.set_text(clean.as_str())) {
        Ok(()) => Some(clean),
        Err(err) => {
            tracing::debug!("couldn't rewrite the link: {err}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(hash: u64, bytes: usize) -> Image {
        Image { png: vec![0; bytes], width: 1, height: 1, hash, thumb: kyse_ui::Thumb { id: hash, side: 1, pixels: [0; 4].into() } }
    }

    #[test]
    fn images_have_their_own_limit() {
        let mut h = History { enabled: true, images: true, size: 50, loaded: true, ..Default::default() };
        h.add("text".into());
        for i in 0..MAX_IMAGES as u64 + 5 {
            h.add_image(image(i, 10), String::new());
        }
        assert_eq!(h.entries.iter().filter(|e| e.image.is_some()).count(), MAX_IMAGES);
        assert_eq!(h.entries.last().unwrap().text, "text", "text doesn't pay for the images");
        h.add_image(image(12, 10), String::new());
        assert_eq!(h.entries.len(), MAX_IMAGES + 1, "a repeated one just goes to the top");
        h.add_image(image(99, MAX_IMAGE_BYTES + 1), String::new());
        assert_eq!(h.entries.iter().filter(|e| e.image.is_some()).count(), 1, "a huge one is left alone");
    }

    #[test]
    fn history_moves_repeats_up_and_keeps_pins_when_full() {
        let mut h = History { enabled: true, size: 3, loaded: true, ..Default::default() };
        for t in ["a", "b", "c"] {
            h.add(t.into());
        }
        h.entries[2].pinned = true; // "a"
        h.add("d".into());
        let texts: Vec<&str> = h.entries.iter().map(|e| e.text.as_str()).collect();
        assert_eq!(texts, ["d", "c", "a"], "the oldest unpinned one goes out");
        h.add("a".into());
        assert_eq!(h.entries[0].text, "a");
        assert!(h.entries[0].pinned, "repeating doesn't unpin it");
        for e in &mut h.entries {
            e.pinned = true;
        }
        h.add("e".into());
        h.add("f".into());
        assert_eq!(h.entries[0].text, "f", "with everything pinned, the last thing copied still appears");
        assert_eq!(h.entries.len(), 4);
        h.entries.remove(0);
        h.add("   ".into());
        assert_eq!(h.entries.len(), 3, "spaces don't count");
    }
}
