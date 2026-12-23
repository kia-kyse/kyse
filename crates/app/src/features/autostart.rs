//! Start with Windows through `HKCU\...\CurrentVersion\Run` (it needs no
//! administrator permission).

use anyhow::{Context, Result};
use kyse_core::APP_NAME;
use windows::core::{w, HSTRING};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};

const RUN_KEY: windows::core::PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

pub fn apply(enabled: bool) -> Result<()> {
    let name = HSTRING::from(APP_NAME);
    unsafe {
        // The entry with the old name would open the old executable.
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, &HSTRING::from(kyse_core::paths::LEGACY_NAME));
        if enabled {
            let exe = std::env::current_exe().context("path of the executable")?;
            let value = HSTRING::from(format!("\"{}\"", exe.display()));
            let bytes = ((value.len() + 1) * 2) as u32; // UTF-16 with a final NUL
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                RUN_KEY,
                &name,
                REG_SZ.0,
                Some(value.as_ptr().cast()),
                bytes,
            )
            .ok()
            .context("write the Run key")?;
        } else {
            let result = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, &name);
            if result != ERROR_FILE_NOT_FOUND {
                result.ok().context("delete the Run key")?;
            }
        }
    }
    Ok(())
}
