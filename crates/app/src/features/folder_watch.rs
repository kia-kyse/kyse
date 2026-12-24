//! Windows says when something changes in a folder: that way nobody has to read
//! it again every couple of seconds.

use std::path::Path;
use std::time::Duration;

use windows::core::HSTRING;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification, FILE_NOTIFY_CHANGE_FILE_NAME,
    FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
};
use windows::Win32::System::Threading::WaitForSingleObject;

pub struct FolderWatch(HANDLE);

// The handle can be used from any thread.
unsafe impl Send for FolderWatch {}

impl FolderWatch {
    /// `None` if the folder doesn't exist or its disk doesn't give notice.
    pub fn new(dir: &Path) -> Option<Self> {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
        unsafe { FindFirstChangeNotificationW(&HSTRING::from(dir), false, what) }.ok().map(Self)
    }

    /// Waits at most `time` and says whether something changed. `None`: it can't
    /// be watched any more.
    pub fn changed(&self, time: Duration) -> Option<bool> {
        unsafe {
            if WaitForSingleObject(self.0, time.as_millis() as u32) != WAIT_OBJECT_0 {
                return Some(false);
            }
            FindNextChangeNotification(self.0).ok().map(|()| true)
        }
    }
}

impl Drop for FolderWatch {
    fn drop(&mut self) {
        let _ = unsafe { FindCloseChangeNotification(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changes_are_noticed_once() {
        let dir = std::env::temp_dir().join(format!("Kyse-watch-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let watch = FolderWatch::new(&dir).unwrap();
        assert_eq!(watch.changed(Duration::ZERO), Some(false));
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        assert_eq!(watch.changed(Duration::from_secs(5)), Some(true));
        // Creating and writing can be several notices, but they end.
        while watch.changed(Duration::from_millis(200)) == Some(true) {}
        std::fs::write(dir.join("a.txt"), "longer").unwrap();
        assert_eq!(watch.changed(Duration::from_secs(5)), Some(true));
        drop(watch);
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(FolderWatch::new(&dir).is_none());
    }
}
