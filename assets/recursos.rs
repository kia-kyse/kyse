//! Los recursos de los programas de Kyse: el icono y los datos que enseñan el
//! Administrador de tareas y las Propiedades. Lo usan los `build.rs` de la app y
//! del instalador.

use kyse_core::icon::Logo;

/// Un archivo .res: el icono en varios tamaños, la información de versión y, si
/// lo lleva, el manifiesto.
pub fn resources(description: &str, file: &str, manifest: Option<&str>) -> Vec<u8> {
    const RT_ICON: u16 = 3;
    const RT_GROUP_ICON: u16 = 14;
    const RT_VERSION: u16 = 16;
    const RT_MANIFEST: u16 = 24;
    let mut res = Vec::new();
    entry(&mut res, 0, 0, &[]); // marca de archivo de 32 bits
    let sizes = [16u32, 20, 24, 32, 40, 48, 64, 128, 256];
    let mut group: Vec<u8> = Vec::new();
    push16(&mut group, &[0, 1, sizes.len() as u16]);
    for (i, &n) in sizes.iter().enumerate() {
        let id = i as u16 + 1;
        let image = dib(n);
        entry(&mut res, RT_ICON, id, &image);
        let side = if n >= 256 { 0 } else { n as u8 };
        group.extend([side, side, 0, 0]);
        push16(&mut group, &[1, 32]);
        group.extend((image.len() as u32).to_le_bytes());
        push16(&mut group, &[id]);
    }
    entry(&mut res, RT_GROUP_ICON, 1, &group);
    entry(&mut res, RT_VERSION, 1, &version(description, file));
    if let Some(manifest) = manifest {
        entry(&mut res, RT_MANIFEST, 1, manifest.as_bytes());
    }
    res
}

fn push16(out: &mut Vec<u8>, values: &[u16]) {
    out.extend(values.iter().flat_map(|v| v.to_le_bytes()));
}

fn align4(out: &mut Vec<u8>) {
    while !out.len().is_multiple_of(4) {
        out.push(0);
    }
}

fn entry(res: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
    res.extend((data.len() as u32).to_le_bytes());
    res.extend(32u32.to_le_bytes());
    push16(res, &[0xFFFF, kind, 0xFFFF, id]);
    res.extend(0u32.to_le_bytes()); // versión de los datos
    // Marcas (movible, compartido) e idioma: español.
    push16(res, if kind == 0 { &[0, 0] } else { &[0x1030, 0x0C0A] });
    res.extend([0u8; 8]);
    res.extend(data);
    align4(res);
}

/// La imagen como la guarda un icono: BGRA de abajo arriba y máscara vacía.
fn dib(n: u32) -> Vec<u8> {
    let rgba = Logo::Main.rgba(n, None);
    let mask_row = n.div_ceil(32) * 4;
    let mut out = Vec::new();
    for v in [40, n, n * 2] {
        out.extend(v.to_le_bytes());
    }
    push16(&mut out, &[1, 32]);
    for v in [0, n * n * 4 + mask_row * n, 0, 0, 0, 0] {
        out.extend(v.to_le_bytes());
    }
    for row in rgba.chunks_exact(n as usize * 4).rev() {
        out.extend(row.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0], c[3]]));
    }
    out.resize(out.len() + (mask_row * n) as usize, 0);
    out
}

/// VS_VERSIONINFO: nombre, descripción y versión.
fn version(description: &str, file: &str) -> Vec<u8> {
    let text = env!("CARGO_PKG_VERSION");
    let mut n = text.split('.').map(|v| v.parse::<u32>().unwrap_or(0));
    let (major, minor, patch) = (n.next().unwrap_or(0), n.next().unwrap_or(0), n.next().unwrap_or(0));
    let (high, low) = (major << 16 | minor, patch << 16);
    let mut fixed = Vec::new();
    for v in [0xFEEF_04BDu32, 0x0001_0000, high, low, high, low, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0] {
        fixed.extend(v.to_le_bytes());
    }
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", description),
        ("ProductName", "Kyse"),
        ("InternalName", "kyse"),
        ("OriginalFilename", file),
        ("FileVersion", text),
        ("ProductVersion", text),
    ]
    .iter()
    .map(|(k, v)| {
        let value: Vec<u16> = v.encode_utf16().chain([0]).collect();
        let bytes: Vec<u8> = value.iter().flat_map(|c| c.to_le_bytes()).collect();
        block(k, true, value.len() as u16, &bytes, &[])
    })
    .collect();
    let table = block("0C0A04B0", true, 0, &[], &strings);
    let string_info = block("StringFileInfo", true, 0, &[], &[table]);
    let translation = block("Translation", false, 4, &[0x0A, 0x0C, 0xB0, 0x04], &[]);
    let var_info = block("VarFileInfo", true, 0, &[], &[translation]);
    block("VS_VERSION_INFO", false, fixed.len() as u16, &fixed, &[string_info, var_info])
}

fn block(key: &str, text: bool, value_len: u16, value: &[u8], children: &[Vec<u8>]) -> Vec<u8> {
    let mut out = Vec::new();
    push16(&mut out, &[0, value_len, text as u16]);
    out.extend(key.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()));
    align4(&mut out);
    out.extend(value);
    for child in children {
        align4(&mut out);
        out.extend(child);
    }
    let len = out.len() as u16;
    out[..2].copy_from_slice(&len.to_le_bytes());
    out
}
