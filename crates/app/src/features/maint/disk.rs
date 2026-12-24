//! What is taking up space: goes through a folder or a drive on several threads
//! and builds a tree of folders with their sizes.
//!
//! To avoid using memory with millions of files, the tree keeps every folder
//! but only the largest files in each one; the rest count in the size but
//! aren't listed. It doesn't follow links or junctions (C:\ has several that
//! point to other folders and would count twice).

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};

/// Files kept per folder (the largest ones).
const FILES_PER_DIR: usize = 24;

#[derive(Debug, Clone)]
pub struct Node {
    pub name: Box<str>,
    /// Total size (files and subfolders).
    pub size: u64,
    /// Files it contains, counting subfolders.
    pub files: u64,
    pub parent: u32,
    pub children: Vec<u32>,
    /// The largest files in this folder (not in the ones inside).
    pub top_files: Vec<(Box<str>, u64)>,
    /// It couldn't be read (no permission).
    pub denied: bool,
}

pub struct Tree {
    pub root_path: PathBuf,
    pub nodes: Vec<Node>,
}

impl Tree {
    /// Full path of a node.
    pub fn path(&self, mut id: u32) -> PathBuf {
        let mut parts = Vec::new();
        while id != 0 {
            let n = &self.nodes[id as usize];
            parts.push(n.name.to_string());
            id = n.parent;
        }
        let mut p = self.root_path.clone();
        for part in parts.into_iter().rev() {
            p.push(part);
        }
        p
    }

    /// What is inside a folder, largest first: (name, size, is a folder, files, id
    /// of the folder if it is one).
    pub fn entries(&self, id: u32) -> Vec<Entry> {
        let n = &self.nodes[id as usize];
        let mut out: Vec<Entry> = n
            .children
            .iter()
            .map(|&c| {
                let child = &self.nodes[c as usize];
                Entry { name: child.name.to_string(), size: child.size, dir: Some(c), files: child.files }
            })
            .chain(n.top_files.iter().map(|(name, size)| Entry { name: name.to_string(), size: *size, dir: None, files: 0 }))
            .collect();
        out.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        out
    }

    /// Folders without permission inside this one (to mention it).
    pub fn denied_inside(&self, id: u32) -> u64 {
        let mut count = 0;
        let mut stack = vec![id];
        while let Some(i) = stack.pop() {
            let n = &self.nodes[i as usize];
            count += u64::from(n.denied);
            stack.extend(n.children.iter().copied());
        }
        count
    }

    /// Removes an entry sent to the Recycle Bin (and subtracts its size above).
    pub fn remove(&mut self, parent: u32, entry: &Entry) {
        let (size, files) = (entry.size, if entry.dir.is_some() { entry.files } else { 1 });
        match entry.dir {
            Some(child) => self.nodes[parent as usize].children.retain(|c| *c != child),
            None => self.nodes[parent as usize].top_files.retain(|(n, s)| !(n.as_ref() == entry.name && *s == size)),
        }
        let mut id = parent;
        loop {
            let n = &mut self.nodes[id as usize];
            n.size = n.size.saturating_sub(size);
            n.files = n.files.saturating_sub(files);
            if id == 0 {
                break;
            }
            id = n.parent;
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub dir: Option<u32>,
    pub files: u64,
}

/// A scan in progress (or finished).
pub struct Scan {
    pub files: Arc<AtomicU64>,
    pub bytes: Arc<AtomicU64>,
    cancel: Arc<AtomicBool>,
    result: Arc<Mutex<Option<Tree>>>,
    pub root: PathBuf,
}

impl Scan {
    /// Starts scanning `root` on separate threads; `wake` tells when it ends.
    pub fn start(root: PathBuf, wake: impl Fn() + Send + 'static) -> Self {
        let files = Arc::new(AtomicU64::new(0));
        let bytes = Arc::new(AtomicU64::new(0));
        let cancel = Arc::new(AtomicBool::new(false));
        let result = Arc::new(Mutex::new(None));
        let (f, b, c, r, path) = (files.clone(), bytes.clone(), cancel.clone(), result.clone(), root.clone());
        let _ = std::thread::Builder::new().name("disk".into()).spawn(move || {
            let tree = scan(&path, &f, &b, &c);
            if !c.load(Ordering::Relaxed) {
                *r.lock().unwrap() = Some(tree);
            }
            wake();
        });
        Self { files, bytes, cancel, result, root }
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    /// The tree, once it has finished.
    pub fn take(&self) -> Option<Tree> {
        self.result.lock().ok()?.take()
    }
}

struct Shared {
    nodes: Vec<Node>,
    queue: VecDeque<(PathBuf, u32)>,
    /// Folders taken from the queue that are still being read.
    busy: usize,
}

/// Goes through `root` with several threads. Each thread takes a folder from
/// the queue, reads it whole without locking and then adds its subfolders to
/// the tree and the queue in one go.
pub fn scan(root: &Path, files: &AtomicU64, bytes: &AtomicU64, cancel: &AtomicBool) -> Tree {
    let root_node = Node { name: "".into(), size: 0, files: 0, parent: 0, children: Vec::new(), top_files: Vec::new(), denied: false };
    let shared = Mutex::new(Shared { nodes: vec![root_node], queue: VecDeque::from([(root.to_path_buf(), 0)]), busy: 0 });
    let ready = Condvar::new();
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get()).clamp(2, 8);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| loop {
                let (dir, id) = {
                    let mut st = shared.lock().unwrap();
                    loop {
                        if cancel.load(Ordering::Relaxed) {
                            st.queue.clear();
                        }
                        if let Some(job) = st.queue.pop_front() {
                            st.busy += 1;
                            break job;
                        }
                        if st.busy == 0 {
                            ready.notify_all();
                            return;
                        }
                        st = ready.wait(st).unwrap();
                    }
                };
                let read = read_dir(&dir, files, bytes);
                let mut st = shared.lock().unwrap();
                let base = st.nodes.len() as u32;
                let subdirs: Vec<u32> = (0..read.dirs.len() as u32).map(|i| base + i).collect();
                for (i, name) in read.dirs.into_iter().enumerate() {
                    st.queue.push_back((dir.join(&name), base + i as u32));
                    st.nodes.push(Node {
                        name: name.into_boxed_str(),
                        size: 0,
                        files: 0,
                        parent: id,
                        children: Vec::new(),
                        top_files: Vec::new(),
                        denied: false,
                    });
                }
                let node = &mut st.nodes[id as usize];
                node.children = subdirs;
                node.size = read.bytes;
                node.files = read.files;
                node.top_files = read.top;
                node.denied = read.denied;
                st.busy -= 1;
                ready.notify_all();
            });
        }
    });
    let mut nodes = shared.into_inner().unwrap().nodes;
    // Children always come after the parent: from back to front, each one adds its
    // share to the one above.
    for i in (1..nodes.len()).rev() {
        let (size, count, parent) = (nodes[i].size, nodes[i].files, nodes[i].parent as usize);
        nodes[parent].size += size;
        nodes[parent].files += count;
    }
    nodes.shrink_to_fit();
    Tree { root_path: root.to_path_buf(), nodes }
}

struct Read {
    dirs: Vec<String>,
    bytes: u64,
    files: u64,
    top: Vec<(Box<str>, u64)>,
    denied: bool,
}

fn read_dir(dir: &Path, files: &AtomicU64, bytes: &AtomicU64) -> Read {
    let mut out = Read { dirs: Vec::new(), bytes: 0, files: 0, top: Vec::new(), denied: false };
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => {
            out.denied = true;
            return out;
        }
    };
    for entry in entries.flatten() {
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_symlink() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if kind.is_dir() {
            out.dirs.push(name);
            continue;
        }
        // On Windows the size comes with the listing: it doesn't open the file.
        let len = entry.metadata().map(|m| m.len()).unwrap_or(0);
        out.bytes += len;
        out.files += 1;
        keep_top(&mut out.top, name, len);
    }
    // There is one for each folder of the drive: without room to spare.
    out.top.shrink_to_fit();
    files.fetch_add(out.files, Ordering::Relaxed);
    bytes.fetch_add(out.bytes, Ordering::Relaxed);
    out
}

/// Keeps only the `FILES_PER_DIR` largest files.
fn keep_top(top: &mut Vec<(Box<str>, u64)>, name: String, len: u64) {
    if top.len() < FILES_PER_DIR {
        top.push((name.into_boxed_str(), len));
        return;
    }
    if let Some((i, smallest)) = top.iter().enumerate().min_by_key(|(_, (_, s))| *s).map(|(i, (_, s))| (i, *s)) {
        if len > smallest {
            top[i] = (name.into_boxed_str(), len);
        }
    }
}

/// The fixed and removable drives: (letter, name, free, total).
pub fn drives() -> Vec<(PathBuf, String, u64, u64)> {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
    const DRIVE_REMOVABLE: u32 = 2;
    const DRIVE_FIXED: u32 = 3;
    let mut out = Vec::new();
    let mask = unsafe { GetLogicalDrives() };
    for i in 0..26u32 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root = format!("{letter}:\\");
        let wide = HSTRING::from(root.as_str());
        let kind = unsafe { GetDriveTypeW(&wide) };
        if kind != DRIVE_FIXED && kind != DRIVE_REMOVABLE {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        if unsafe { GetDiskFreeSpaceExW(&wide, None, Some(&mut total), Some(&mut free)) }.is_err() {
            continue;
        }
        let mut label = [0u16; 128];
        let _ = unsafe { GetVolumeInformationW(&wide, Some(&mut label), None, None, None, None) };
        let end = label.iter().position(|c| *c == 0).unwrap_or(0);
        let label = String::from_utf16_lossy(&label[..end]);
        let fallback = if kind == DRIVE_REMOVABLE { t!("Removable drive") } else { t!("Local disk") };
        let name = format!("{} ({letter}:)", if label.is_empty() { fallback } else { label.as_str() });
        out.push((PathBuf::from(root), name, free, total));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_adds_up_sizes_and_keeps_the_biggest_files() {
        let dir = std::env::temp_dir().join(format!("kyse-disk-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a").join("b")).unwrap();
        std::fs::write(dir.join("root.bin"), vec![0u8; 1000]).unwrap();
        std::fs::write(dir.join("a").join("x.bin"), vec![0u8; 300]).unwrap();
        std::fs::write(dir.join("a").join("b").join("y.bin"), vec![0u8; 200]).unwrap();
        let (f, b, c) = (AtomicU64::new(0), AtomicU64::new(0), AtomicBool::new(false));
        let tree = scan(&dir, &f, &b, &c);
        assert_eq!(tree.nodes[0].size, 1500);
        assert_eq!(tree.nodes[0].files, 3);
        assert_eq!(f.load(Ordering::Relaxed), 3);
        let top = tree.entries(0);
        assert_eq!(top[0].name, "root.bin");
        assert_eq!((top[1].name.as_str(), top[1].size), ("a", 500));
        let a = top[1].dir.unwrap();
        assert_eq!(tree.path(a), dir.join("a"));
        let inner = tree.entries(a);
        assert_eq!(inner[0].name, "x.bin");
        // Removing an entry subtracts its size all the way up.
        let mut tree = tree;
        let b_entry = inner.iter().find(|e| e.name == "b").unwrap().clone();
        tree.remove(a, &b_entry);
        assert_eq!(tree.nodes[0].size, 1300);
        assert_eq!(tree.nodes[a as usize].files, 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_the_biggest_files_are_kept() {
        let mut top = Vec::new();
        for i in 0..100u64 {
            keep_top(&mut top, format!("f{i}"), i);
        }
        assert_eq!(top.len(), FILES_PER_DIR);
        assert!(top.iter().all(|(_, s)| *s >= 100 - FILES_PER_DIR as u64));
    }
}
