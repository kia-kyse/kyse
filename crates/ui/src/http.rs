//! Peticiones GET sencillas con WinHTTP (el cliente HTTP de Windows, con su
//! proxy y sus certificados): para la letra de las canciones y el calendario.

use std::ffi::c_void;
use std::time::Duration;

use anyhow::{anyhow, bail, Result};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Networking::WinHttp::{
    WinHttpCloseHandle, WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable,
    WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_OPEN_REQUEST_FLAGS,
    WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
};

/// Como mucho se leen estos bytes de una respuesta.
const MAX_BYTES: usize = 8 * 1024 * 1024;

struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

fn handle(raw: *mut c_void, what: &str) -> Result<Handle> {
    if raw.is_null() {
        Err(anyhow!("{what}: {}", windows::core::Error::from_win32()))
    } else {
        Ok(Handle(raw))
    }
}

/// Descarga `url` (http o https). Devuelve el código HTTP y el cuerpo.
pub fn get(url: &str, timeout: Duration) -> Result<(u32, Vec<u8>)> {
    get_up_to(url, timeout, MAX_BYTES)
}

/// Lo mismo, para lo que ocupa más.
pub fn get_up_to(url: &str, timeout: Duration, max: usize) -> Result<(u32, Vec<u8>)> {
    let wide: Vec<u16> = url.encode_utf16().collect();
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        dwSchemeLength: u32::MAX,
        ..Default::default()
    };
    unsafe { WinHttpCrackUrl(&wide, 0, &mut parts) }.map_err(|e| anyhow!("dirección no válida: {e}"))?;
    let slice = |p: windows::core::PWSTR, len: u32| -> String {
        if p.is_null() || len == 0 {
            String::new()
        } else {
            String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p.0, len as usize) })
        }
    };
    let host = slice(parts.lpszHostName, parts.dwHostNameLength);
    let path = slice(parts.lpszUrlPath, parts.dwUrlPathLength) + &slice(parts.lpszExtraInfo, parts.dwExtraInfoLength);
    let secure = slice(parts.lpszScheme, parts.dwSchemeLength).eq_ignore_ascii_case("https");
    if host.is_empty() {
        bail!("dirección sin servidor");
    }
    let ms = timeout.as_millis().min(i32::MAX as u128) as i32;
    unsafe {
        let session = handle(WinHttpOpen(w!("Kyse/0.1"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0), "WinHttpOpen")?;
        let _ = WinHttpSetTimeouts(session.0, ms, ms, ms, ms);
        let connect = handle(WinHttpConnect(session.0, &HSTRING::from(host.as_str()), parts.nPort, 0), "conectar")?;
        let flags = if secure { WINHTTP_FLAG_SECURE } else { WINHTTP_OPEN_REQUEST_FLAGS(0) };
        let path = HSTRING::from(if path.is_empty() { "/" } else { path.as_str() });
        let request = handle(WinHttpOpenRequest(connect.0, w!("GET"), &path, PCWSTR::null(), PCWSTR::null(), std::ptr::null(), flags), "petición")?;
        WinHttpSendRequest(request.0, None, None, 0, 0, 0)?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let mut status = 0u32;
        let mut size = 4u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some(&mut status as *mut u32 as *mut c_void),
            &mut size,
            std::ptr::null_mut(),
        )?;
        let mut body = Vec::new();
        loop {
            let mut available = 0u32;
            WinHttpQueryDataAvailable(request.0, &mut available)?;
            if available == 0 {
                break;
            }
            let start = body.len();
            body.resize(start + available as usize, 0);
            let mut read = 0u32;
            WinHttpReadData(request.0, body[start..].as_mut_ptr() as *mut c_void, available, &mut read)?;
            body.truncate(start + read as usize);
            if read == 0 || body.len() > max {
                break;
            }
        }
        Ok((status, body))
    }
}

/// Codifica un texto para ponerlo en la parte de consulta de una URL.
pub fn encode(text: &str) -> String {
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
    #[test]
    fn query_encoding() {
        assert_eq!(super::encode("Sigur Rós & co"), "Sigur%20R%C3%B3s%20%26%20co");
    }
}
