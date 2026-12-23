//! The Kyse installer. It only unpacks the app into a temporary folder, opens
//! it with `--instalar` (the window and everything else are the app's), waits
//! and cleans up. The arguments go through as they are: `/S` installs without a
//! window.
#![windows_subsystem = "windows"]

use std::io;
use std::path::Path;
use std::process::Command;

use windows::core::{w, PCWSTR};
use windows::Win32::Storage::Compression::{CloseDecompressor, CreateDecompressor, Decompress, COMPRESS_ALGORITHM_LZMS, DECOMPRESSOR_HANDLE};
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

static FILES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/files.lzms"));

fn main() {
    std::process::exit(match run() {
        Ok(code) => code,
        Err(_) => {
            // There are no languages here yet: in the author's two.
            complain(w!(
                "Kyse could not be unpacked. Check that the disk has free space and download the installer again.\n\n\
                 No se pudo descomprimir Kyse. Mira si queda espacio en el disco y vuelve a descargar el instalador."
            ));
            1
        }
    });
}

fn complain(text: PCWSTR) {
    // Without a window (`/S`) nobody could close the message.
    if !std::env::args().any(|a| a.eq_ignore_ascii_case("/S")) {
        unsafe { MessageBoxW(None, text, w!("Kyse"), MB_ICONERROR) };
    }
}

fn run() -> io::Result<i32> {
    let folder = fresh_folder()?;
    let result = unpack(&decompress(FILES)?, &folder)
        .and_then(|()| Command::new(folder.join("kyse.exe")).arg("--instalar").args(std::env::args_os().skip(1)).current_dir(&folder).status());
    // On exit, Windows may take a moment to let go of the program.
    for _ in 0..20 {
        if std::fs::remove_dir_all(&folder).is_ok() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(result?.code().unwrap_or(1))
}

/// A new folder: if it already exists it is someone else's, and another name is
/// tried.
fn fresh_folder() -> io::Result<std::path::PathBuf> {
    let base = std::env::temp_dir();
    let mut last = io::Error::from(io::ErrorKind::AlreadyExists);
    for i in 0..50 {
        let folder = base.join(format!("Kyse-instalar-{}-{i}", std::process::id()));
        match std::fs::create_dir(&folder) {
            Ok(()) => return Ok(folder),
            Err(err) => last = err,
        }
    }
    Err(last)
}

fn decompress(packed: &[u8]) -> io::Result<Vec<u8>> {
    if packed.is_empty() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut size = 0;
    unsafe {
        let mut handle = DECOMPRESSOR_HANDLE::default();
        CreateDecompressor(COMPRESS_ALGORITHM_LZMS, None, &mut handle)?;
        // The first time it only says how much it takes up.
        let _ = Decompress(handle, Some(packed.as_ptr().cast()), packed.len(), None, 0, Some(&mut size));
        let mut out = vec![0u8; size];
        let result = Decompress(handle, Some(packed.as_ptr().cast()), packed.len(), Some(out.as_mut_ptr().cast()), out.len(), Some(&mut size));
        let _ = CloseDecompressor(handle);
        result?;
        out.truncate(size);
        Ok(out)
    }
}

/// Undoes what `bundle` did in build.rs.
fn unpack(mut all: &[u8], folder: &Path) -> io::Result<()> {
    fn take<'a>(all: &mut &'a [u8]) -> Option<&'a [u8]> {
        let (size, rest) = all.split_first_chunk::<4>()?;
        let (data, rest) = rest.split_at_checked(u32::from_le_bytes(*size) as usize)?;
        *all = rest;
        Some(data)
    }
    let broken = || io::Error::from(io::ErrorKind::InvalidData);
    while !all.is_empty() {
        let name = std::str::from_utf8(take(&mut all).ok_or_else(broken)?).map_err(|_| broken())?;
        std::fs::write(folder.join(name), take(&mut all).ok_or_else(broken)?)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_come_out_as_they_went_in() {
        let mut all = Vec::new();
        for (name, data) in [("a.txt", &b"hello"[..]), ("empt\u{fd}", b"")] {
            all.extend((name.len() as u32).to_le_bytes());
            all.extend(name.as_bytes());
            all.extend((data.len() as u32).to_le_bytes());
            all.extend(data);
        }
        let folder = fresh_folder().unwrap();
        unpack(&all, &folder).unwrap();
        assert_eq!(std::fs::read(folder.join("a.txt")).unwrap(), b"hello");
        assert_eq!(std::fs::read(folder.join("empt\u{fd}")).unwrap(), b"");
        assert!(unpack(&all[..all.len() - 6], &folder).is_err(), "halfway");
        std::fs::remove_dir_all(folder).unwrap();
        assert!(decompress(b"this isn't it").is_err());
    }
}
