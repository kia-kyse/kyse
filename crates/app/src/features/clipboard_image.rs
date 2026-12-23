//! Imágenes del portapapeles: leerlas, guardarlas como PNG en memoria con su
//! miniatura y devolverlas al portapapeles.
//!
//! Se lee el formato "PNG" si lo hay (conserva la transparencia) y, si no, el
//! mapa de bits de siempre (`CF_DIB`). Al pegar se ponen los dos: cada app
//! coge el que entiende.

use std::hash::{Hash, Hasher};
use std::sync::Arc;

use kyse_ui::Thumb;
use windows::core::{w, Error, Result, HRESULT};
use windows::Win32::Foundation::{GlobalFree, E_FAIL, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, IWICBitmapFrameEncode, IWICImagingFactory, WICBitmapDitherTypeNone,
    WICBitmapEncoderNoCache, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
use windows::Win32::UI::Shell::SHCreateMemStream;

const CF_DIB: u32 = 8;
/// Más grande que esto no se guarda (una pantalla 8K sin comprimir son 133 MB).
const MAX_RAW: usize = 200 * 1024 * 1024;
/// Lado de la miniatura, en píxeles.
const THUMB: u32 = 80;

/// Una imagen copiada.
#[derive(Debug)]
pub struct Image {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Resume los píxeles: reconoce la misma imagen copiada otra vez.
    pub hash: u64,
    pub thumb: Thumb,
}

/// Lo que había en el portapapeles, sin descomprimir.
pub enum Raw {
    Png(Vec<u8>),
    Dib(Vec<u8>),
}

/// Los píxeles (BGRA sin premultiplicar, de arriba abajo).
struct Pixels {
    bytes: Vec<u8>,
    width: u32,
    height: u32,
}

/// El portapapeles abierto; se cierra solo.
struct Open;

impl Open {
    fn new(hwnd: HWND) -> Option<Self> {
        // Otra app puede tenerlo abierto un instante.
        for attempt in 0..5 {
            if attempt > 0 {
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            if unsafe { OpenClipboard(hwnd) }.is_ok() {
                return Some(Self);
            }
        }
        None
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

fn png_format() -> u32 {
    unsafe { RegisterClipboardFormatW(w!("PNG")) }
}

/// La imagen que hay copiada, si hay alguna. Rápido: solo copia los bytes.
pub fn read(hwnd: HWND) -> Option<Raw> {
    let has = |format: u32| format != 0 && unsafe { IsClipboardFormatAvailable(format) }.is_ok();
    let png = png_format();
    if !has(png) && !has(CF_DIB) {
        return None;
    }
    let _open = Open::new(hwnd)?;
    if has(png) {
        if let Some(bytes) = copy_out(png) {
            return Some(Raw::Png(bytes));
        }
    }
    copy_out(CF_DIB).map(Raw::Dib)
}

/// El número que guarda un formato (las marcas de privacidad de Windows).
pub fn read_number(hwnd: HWND, format: u32) -> Option<u32> {
    let _open = Open::new(hwnd)?;
    Some(u32::from_le_bytes(copy_out(format)?.get(..4)?.try_into().ok()?))
}

fn copy_out(format: u32) -> Option<Vec<u8>> {
    unsafe {
        let global = HGLOBAL(GetClipboardData(format).ok()?.0);
        let size = GlobalSize(global);
        if size == 0 || size > MAX_RAW {
            return None;
        }
        let from = GlobalLock(global);
        if from.is_null() {
            return None;
        }
        let bytes = std::slice::from_raw_parts(from as *const u8, size).to_vec();
        let _ = GlobalUnlock(global);
        Some(bytes)
    }
}

/// Descomprime, hace la miniatura y la guarda como PNG. Tarda: en un hilo con COM.
pub fn build(raw: Raw) -> Result<Image> {
    let (pixels, png) = match raw {
        Raw::Png(png) => (decode(&png)?, Some(png)),
        Raw::Dib(dib) => (decode(&bmp_file(&dib).ok_or_else(|| Error::from(E_FAIL))?)?, None),
    };
    let png = match png {
        Some(png) => png,
        None => encode(&pixels)?,
    };
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (pixels.width, pixels.height, &pixels.bytes).hash(&mut hasher);
    let hash = hasher.finish();
    let thumb = Thumb { id: hash, side: THUMB, pixels: thumbnail(&pixels, THUMB) };
    Ok(Image { png, width: pixels.width, height: pixels.height, hash, thumb })
}

/// Pone la imagen en el portapapeles. En un hilo con COM.
pub fn write(png: &[u8]) -> Result<()> {
    let dib = dib_of(&decode(png)?);
    let _open = Open::new(HWND::default()).ok_or_else(|| Error::from(HRESULT(0x800401D0u32 as i32)))?;
    unsafe { EmptyClipboard()? };
    put(png_format(), png)?;
    put(CF_DIB, &dib)
}

/// Pone en el portapapeles unos píxeles BGRA, de arriba abajo.
pub fn write_pixels(bytes: Vec<u8>, width: u32, height: u32) -> Result<()> {
    write(&encode(&Pixels { width, height, bytes })?)
}

fn put(format: u32, bytes: &[u8]) -> Result<()> {
    unsafe {
        let global = GlobalAlloc(GMEM_MOVEABLE, bytes.len())?;
        let to = GlobalLock(global);
        if to.is_null() {
            let _ = GlobalFree(global);
            return Err(Error::from_win32());
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), to as *mut u8, bytes.len());
        let _ = GlobalUnlock(global);
        // Si va bien, la memoria pasa a ser del sistema.
        if let Err(err) = SetClipboardData(format, HANDLE(global.0)) {
            let _ = GlobalFree(global);
            return Err(err);
        }
    }
    Ok(())
}

fn factory() -> Result<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
}

fn decode(file: &[u8]) -> Result<Pixels> {
    unsafe {
        let factory = factory()?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(file)?;
        let frame = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let len = width as usize * height as usize * 4;
        if len == 0 || len > MAX_RAW {
            return Err(E_FAIL.into());
        }
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        let mut bytes = vec![0u8; len];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut bytes)?;
        Ok(Pixels { bytes, width, height })
    }
}

fn encode(pixels: &Pixels) -> Result<Vec<u8>> {
    unsafe {
        let factory = factory()?;
        let stream = SHCreateMemStream(None).ok_or_else(|| Error::from(E_FAIL))?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(|| Error::from(E_FAIL))?;
        frame.Initialize(None)?;
        frame.SetSize(pixels.width, pixels.height)?;
        let mut format = GUID_WICPixelFormat32bppBGRA;
        frame.SetPixelFormat(&mut format)?;
        frame.WritePixels(pixels.height, pixels.width * 4, &pixels.bytes)?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut size = 0u64;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut size))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut out = vec![0u8; size as usize];
        let mut read = 0u32;
        stream.Read(out.as_mut_ptr().cast(), out.len() as u32, Some(&mut read)).ok()?;
        out.truncate(read as usize);
        Ok(out)
    }
}

/// Le pone delante la cabecera de archivo `.bmp` para que lo lea Windows.
fn bmp_file(dib: &[u8]) -> Option<Vec<u8>> {
    let u32_at = |i: usize| Some(u32::from_le_bytes(dib.get(i..i + 4)?.try_into().ok()?));
    let header = u32_at(0)?;
    let bits = u16::from_le_bytes(dib.get(14..16)?.try_into().ok()?);
    let (compression, used) = (u32_at(16)?, u32_at(32)?);
    let colors = if used > 0 { used } else if bits <= 8 { 1 << bits } else { 0 };
    // Con la cabecera corta, las máscaras de color van detrás.
    let masks = match (header, compression) {
        (40, 3) => 12,
        (40, 6) => 16,
        _ => 0,
    };
    let offset = 14u32.checked_add(header)?.checked_add(masks)?.checked_add(colors.checked_mul(4)?)?;
    if offset as usize >= dib.len() + 14 {
        return None;
    }
    let mut file = Vec::with_capacity(dib.len() + 14);
    file.extend_from_slice(b"BM");
    file.extend_from_slice(&(dib.len() as u32 + 14).to_le_bytes());
    file.extend_from_slice(&[0; 4]);
    file.extend_from_slice(&offset.to_le_bytes());
    file.extend_from_slice(dib);
    Some(file)
}

/// Mapa de bits de 32 bits para las apps que no leen PNG. Lo transparente va
/// sobre blanco: ellas no miran la transparencia y saldría negro.
fn dib_of(pixels: &Pixels) -> Vec<u8> {
    let stride = pixels.width as usize * 4;
    let mut out = Vec::with_capacity(40 + pixels.bytes.len());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(pixels.width as i32).to_le_bytes());
    out.extend_from_slice(&(pixels.height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&32u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&(pixels.bytes.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    for row in pixels.bytes.chunks_exact(stride).rev() {
        for px in row.chunks_exact(4) {
            let a = px[3] as u32;
            let over = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
            out.extend_from_slice(&[over(px[0]), over(px[1]), over(px[2]), 255]);
        }
    }
    out
}

/// El centro de la imagen, cuadrado y reducido (BGRA premultiplicado).
fn thumbnail(pixels: &Pixels, side: u32) -> Arc<[u8]> {
    let (w, h) = (pixels.width as usize, pixels.height as usize);
    let crop = w.min(h);
    let (x0, y0) = ((w - crop) / 2, (h - crop) / 2);
    let side = side as usize;
    let mut out = Vec::with_capacity(side * side * 4);
    /// Muestras por lado en cada píxel de la miniatura.
    const TAPS: usize = 4;
    for ty in 0..side {
        for tx in 0..side {
            let mut sum = [0u32; 4];
            for i in 0..TAPS * TAPS {
                let at = |t: usize, tap: usize| (t * TAPS + tap) * crop / (side * TAPS);
                let (x, y) = (x0 + at(tx, i % TAPS), y0 + at(ty, i / TAPS));
                let px = &pixels.bytes[(y * w + x) * 4..][..4];
                let a = px[3] as u32;
                for (s, c) in sum.iter_mut().zip([px[0] as u32 * a / 255, px[1] as u32 * a / 255, px[2] as u32 * a / 255, a]) {
                    *s += c;
                }
            }
            out.extend(sum.map(|s| (s / (TAPS * TAPS) as u32) as u8));
        }
    }
    out.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    fn sample(width: u32, height: u32, alpha: u8) -> Pixels {
        let bytes = (0..width * height).flat_map(|i| [i as u8, (i / width) as u8, 7, alpha]).collect();
        Pixels { bytes, width, height }
    }

    #[test]
    fn images_survive_the_round_trip() {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let original = sample(37, 21, 255);
        // De mapa de bits a PNG y vuelta: mismos píxeles, misma huella.
        let from_dib = build(Raw::Dib(dib_of(&original))).unwrap();
        assert_eq!((from_dib.width, from_dib.height), (37, 21));
        assert_eq!(decode(&from_dib.png).unwrap().bytes, original.bytes);
        let from_png = build(Raw::Png(from_dib.png.clone())).unwrap();
        assert_eq!(from_png.hash, from_dib.hash);
        assert_eq!(from_png.thumb.pixels.len(), (THUMB * THUMB * 4) as usize);
        // Una captura 4K, para que el límite no la deje fuera.
        const { assert!(3840 * 2160 * 4 < MAX_RAW) };
    }

    #[test]
    fn transparent_pixels_become_white_for_old_apps() {
        let dib = dib_of(&sample(2, 1, 0));
        assert_eq!(&dib[40..], [255; 8]);
        assert!(bmp_file(&dib).is_some());
        assert!(bmp_file(&dib[..30]).is_none() && bmp_file(&[0xFF; 60]).is_none());
    }
}
