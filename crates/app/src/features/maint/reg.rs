//! Leer y escribir el registro sin rodeos (valores sueltos y listas).

use windows::core::HSTRING;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteKeyValueW, RegEnumKeyExW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetKeyValueW, HKEY, HKEY_CURRENT_USER,
    HKEY_LOCAL_MACHINE, KEY_READ, REG_BINARY, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RRF_NOEXPAND, RRF_RT_ANY,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    User,
    Machine,
}

impl Root {
    pub fn hkey(self) -> HKEY {
        match self {
            Root::User => HKEY_CURRENT_USER,
            Root::Machine => HKEY_LOCAL_MACHINE,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Root::User => "HKCU",
            Root::Machine => "HKLM",
        }
    }

    pub fn from_key(s: &str) -> Option<Root> {
        match s {
            "HKCU" => Some(Root::User),
            "HKLM" => Some(Root::Machine),
            _ => None,
        }
    }
}

/// Un valor del registro.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Dword(u32),
    Sz(String),
    ExpandSz(String),
    Binary(Vec<u8>),
}

impl Value {
    /// "dword:1", "sz:texto", "expand:texto", "bin:0a0b".
    pub fn encode(&self) -> String {
        match self {
            Value::Dword(v) => format!("dword:{v}"),
            Value::Sz(s) => format!("sz:{}", escape(s)),
            Value::ExpandSz(s) => format!("expand:{}", escape(s)),
            Value::Binary(b) => format!("bin:{}", b.iter().map(|x| format!("{x:02x}")).collect::<String>()),
        }
    }

    pub fn decode(s: &str) -> Option<Value> {
        let (kind, rest) = s.split_once(':')?;
        Some(match kind {
            "dword" => Value::Dword(rest.parse().ok()?),
            "sz" => Value::Sz(unescape(rest)),
            "expand" => Value::ExpandSz(unescape(rest)),
            "bin" => {
                if rest.len() % 2 != 0 {
                    return None;
                }
                Value::Binary((0..rest.len()).step_by(2).map(|i| u8::from_str_radix(&rest[i..i + 2], 16)).collect::<Result<_, _>>().ok()?)
            }
            _ => return None,
        })
    }
}

fn escape(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n")
}

fn unescape(s: &str) -> String {
    let mut out = String::new();
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    out
}

pub fn get(root: Root, key: &str, name: &str) -> Option<Value> {
    let (k, n) = (HSTRING::from(key), HSTRING::from(name));
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    unsafe {
        let first = RegGetValueW(root.hkey(), &k, &n, RRF_RT_ANY | RRF_NOEXPAND, Some(&mut kind), None, Some(&mut size));
        if first.is_err() && first != ERROR_MORE_DATA {
            return None;
        }
        let mut buf = vec![0u8; size as usize + 2];
        let mut size = buf.len() as u32;
        RegGetValueW(root.hkey(), &k, &n, RRF_RT_ANY | RRF_NOEXPAND, Some(&mut kind), Some(buf.as_mut_ptr().cast()), Some(&mut size))
            .ok()
            .ok()?;
        buf.truncate(size as usize);
        decode_raw(kind, &buf)
    }
}

fn decode_raw(kind: REG_VALUE_TYPE, buf: &[u8]) -> Option<Value> {
    let text = || {
        let wide: Vec<u16> = buf.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
        String::from_utf16_lossy(&wide[..end])
    };
    Some(match kind {
        REG_DWORD => Value::Dword(u32::from_le_bytes(buf.get(..4)?.try_into().ok()?)),
        REG_SZ => Value::Sz(text()),
        REG_EXPAND_SZ => Value::ExpandSz(text()),
        REG_BINARY => Value::Binary(buf.to_vec()),
        _ => return None,
    })
}

pub fn get_dword(root: Root, key: &str, name: &str) -> Option<u32> {
    match get(root, key, name)? {
        Value::Dword(v) => Some(v),
        _ => None,
    }
}

/// Escribe un valor (crea la clave si hace falta).
pub fn set(root: Root, key: &str, name: &str, value: &Value) -> bool {
    let (k, n) = (HSTRING::from(key), HSTRING::from(name));
    let (kind, bytes): (REG_VALUE_TYPE, Vec<u8>) = match value {
        Value::Dword(v) => (REG_DWORD, v.to_le_bytes().to_vec()),
        Value::Sz(s) | Value::ExpandSz(s) => {
            let kind = if matches!(value, Value::Sz(_)) { REG_SZ } else { REG_EXPAND_SZ };
            (kind, s.encode_utf16().chain(Some(0)).flat_map(u16::to_le_bytes).collect())
        }
        Value::Binary(b) => (REG_BINARY, b.clone()),
    };
    let result = unsafe { RegSetKeyValueW(root.hkey(), &k, &n, kind.0, Some(bytes.as_ptr().cast()), bytes.len() as u32) };
    if result.is_err() {
        tracing::warn!("registro: no pude escribir {}\\{key}\\{name}: {result:?}", root.key());
    }
    result.is_ok()
}

/// Borra un valor; que no exista cuenta como hecho.
pub fn delete(root: Root, key: &str, name: &str) -> bool {
    let result = unsafe { RegDeleteKeyValueW(root.hkey(), &HSTRING::from(key), &HSTRING::from(name)) };
    result.is_ok() || result == ERROR_FILE_NOT_FOUND
}

/// Borra una clave entera, con lo que tenga dentro.
pub fn delete_key(root: Root, key: &str) -> bool {
    let result = unsafe { windows::Win32::System::Registry::RegDeleteTreeW(root.hkey(), &HSTRING::from(key)) };
    result.is_ok() || result == ERROR_FILE_NOT_FOUND
}

/// Deja un valor como estaba: `None` es que no existía.
pub fn restore(root: Root, key: &str, name: &str, value: Option<&Value>) -> bool {
    match value {
        Some(v) => set(root, key, name, v),
        None => delete(root, key, name),
    }
}

/// Los valores de una clave: (nombre, valor).
pub fn values(root: Root, key: &str) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(root.hkey(), &HSTRING::from(key), 0, KEY_READ, &mut hkey).is_err() {
            return out;
        }
        let mut index = 0;
        loop {
            let mut name = vec![0u16; 512];
            let mut name_len = name.len() as u32;
            let mut kind = 0u32;
            let mut data = vec![0u8; 8192];
            let mut data_len = data.len() as u32;
            let result = RegEnumValueW(
                hkey,
                index,
                windows::core::PWSTR(name.as_mut_ptr()),
                &mut name_len,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut data_len),
            );
            if result == ERROR_NO_MORE_ITEMS {
                break;
            }
            index += 1;
            if result.is_err() {
                continue;
            }
            data.truncate(data_len as usize);
            if let Some(v) = decode_raw(REG_VALUE_TYPE(kind), &data) {
                out.push((String::from_utf16_lossy(&name[..name_len as usize]), v));
            }
        }
        let _ = RegCloseKey(hkey);
    }
    out
}

/// Los nombres de las subclaves de una clave.
pub fn subkeys(root: Root, key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(root.hkey(), &HSTRING::from(key), 0, KEY_READ, &mut hkey).is_err() {
            return out;
        }
        let mut index = 0;
        loop {
            let mut name = vec![0u16; 512];
            let mut name_len = name.len() as u32;
            let result = RegEnumKeyExW(hkey, index, windows::core::PWSTR(name.as_mut_ptr()), &mut name_len, None, windows::core::PWSTR::null(), None, None);
            if result == ERROR_NO_MORE_ITEMS {
                break;
            }
            index += 1;
            if result.is_ok() {
                out.push(String::from_utf16_lossy(&name[..name_len as usize]));
            }
        }
        let _ = RegCloseKey(hkey);
    }
    out
}

/// ¿Existe la clave?
pub fn key_exists(root: Root, key: &str) -> bool {
    let mut hkey = HKEY::default();
    unsafe {
        let ok = RegOpenKeyExW(root.hkey(), &HSTRING::from(key), 0, KEY_READ, &mut hkey).is_ok();
        if ok {
            let _ = RegCloseKey(hkey);
        }
        ok
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_encode_and_decode() {
        for v in [
            Value::Dword(7),
            Value::Sz("C:\\Archivos\\a\tb".into()),
            Value::ExpandSz("%TEMP%\\x".into()),
            Value::Binary(vec![3, 0, 0, 0, 255]),
        ] {
            assert_eq!(Value::decode(&v.encode()), Some(v));
        }
        assert_eq!(Value::decode("bin:abc"), None);
    }

    #[test]
    fn user_keys_round_trip() {
        let key = "Software\\Kyse\\PruebaRegistro";
        assert!(set(Root::User, key, "n", &Value::Dword(5)));
        assert_eq!(get_dword(Root::User, key, "n"), Some(5));
        assert!(set(Root::User, key, "s", &Value::Sz("hola".into())));
        assert!(values(Root::User, key).iter().any(|(n, v)| n == "s" && *v == Value::Sz("hola".into())));
        assert!(restore(Root::User, key, "n", None));
        assert_eq!(get(Root::User, key, "n"), None);
        assert!(delete(Root::User, key, "s"));
        unsafe {
            let _ = windows::Win32::System::Registry::RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key));
        }
    }
}
