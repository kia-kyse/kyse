//! Puts the already built files in the `KYSE_ARCHIVOS` folder inside the
//! installer, compressed with what Windows brings (LZMS). Without that variable
//! (when building or testing the whole project) it makes an empty installer,
//! which says so.

#[path = "../../assets/recursos.rs"]
mod recursos;

use std::path::Path;

use windows::Win32::Storage::Compression::{CloseCompressor, Compress, CreateCompressor, COMPRESSOR_HANDLE, COMPRESS_ALGORITHM_LZMS};

/// So Windows doesn't treat it as an old installer.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3"><security><requestedPrivileges>
    <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
  </requestedPrivileges></security></trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1"><application>
    <supportedOS Id="{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}"/>
  </application></compatibility>
</assembly>"#;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../../assets");
    println!("cargo:rerun-if-env-changed=KYSE_ARCHIVOS");
    let out = std::env::var("OUT_DIR").unwrap();
    let out = Path::new(&out);
    let packed = match std::env::var_os("KYSE_ARCHIVOS") {
        Some(folder) => {
            println!("cargo:rerun-if-changed={}", Path::new(&folder).display());
            compress(&bundle(Path::new(&folder)))
        }
        None => Vec::new(),
    };
    std::fs::write(out.join("archivos.lzms"), packed).expect("guardar los archivos");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        let res = out.join("setup.res");
        std::fs::write(&res, recursos::resources("Kyse Setup", "Kyse-Setup.exe", Some(MANIFEST))).expect("escribir los recursos");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:NO");
        println!("cargo:rustc-link-arg-bins={}", res.display());
    }
}

/// One after another: length of the name, name, size and content.
fn bundle(folder: &Path) -> Vec<u8> {
    let mut files: Vec<_> = std::fs::read_dir(folder).expect("KYSE_ARCHIVOS").flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    assert!(files.iter().any(|f| f.ends_with("kyse.exe")), "en KYSE_ARCHIVOS falta kyse.exe");
    let mut all = Vec::new();
    for file in files {
        let name = file.file_name().unwrap().to_str().expect("nombre").to_string();
        let data = std::fs::read(&file).expect("leer");
        all.extend((name.len() as u32).to_le_bytes());
        all.extend(name.as_bytes());
        all.extend((data.len() as u32).to_le_bytes());
        all.extend(data);
    }
    all
}

fn compress(data: &[u8]) -> Vec<u8> {
    // What can't be compressed takes a little more than loose.
    let mut out = vec![0u8; data.len() + 1024 * 1024];
    let mut size = 0;
    unsafe {
        let mut handle = COMPRESSOR_HANDLE::default();
        CreateCompressor(COMPRESS_ALGORITHM_LZMS, None, &mut handle).expect("CreateCompressor");
        Compress(handle, Some(data.as_ptr().cast()), data.len(), Some(out.as_mut_ptr().cast()), out.len(), &mut size).expect("Compress");
        let _ = CloseCompressor(handle);
    }
    out.truncate(size);
    out
}
