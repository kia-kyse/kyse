//! Captura rápida: la zona elegida se guarda como PNG en Imágenes › Capturas
//! de Kyse (y la app la deja en el estante de la isla para arrastrarla).

use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use windows::core::HSTRING;
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA, IWICBitmapFrameEncode,
    IWICImagingFactory, WICBitmapEncoderNoCache,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::Shell::{FOLDERID_Pictures, SHGetKnownFolderPath, KF_FLAG_DEFAULT};

fn folder() -> Result<PathBuf> {
    let pictures = unsafe {
        let path = SHGetKnownFolderPath(&FOLDERID_Pictures, KF_FLAG_DEFAULT, None).context("carpeta Imágenes")?;
        let dir = path.to_string().map(PathBuf::from);
        CoTaskMemFree(Some(path.0 as *const _));
        dir?
    };
    let dir = pictures.join(t!("Capturas de Kyse"));
    std::fs::create_dir_all(&dir).with_context(|| tf!("crear {}", dir.display()))?;
    Ok(dir)
}

/// Guarda los píxeles (BGRA, de arriba abajo) y devuelve la ruta del PNG.
pub fn save(pixels: &[u8], width: u32, height: u32) -> Result<PathBuf> {
    if width == 0 || height == 0 || pixels.len() < (width * height * 4) as usize {
        return Err(anyhow!(t!("captura vacía")));
    }
    let t = unsafe { GetLocalTime() };
    let name = tf!("Captura {:04}-{:02}-{:02} {:02}.{:02}.{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let dir = folder()?;
    let mut path = dir.join(format!("{name}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{name} ({n}).png"));
        n += 1;
    }
    unsafe { write_png(&path, pixels, width, height) }.with_context(|| tf!("guardar {}", path.display()))?;
    Ok(path)
}

unsafe fn write_png(path: &std::path::Path, pixels: &[u8], width: u32, height: u32) -> windows::core::Result<()> {
    let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
    let stream = factory.CreateStream()?;
    stream.InitializeFromFilename(&HSTRING::from(path.as_os_str()), GENERIC_WRITE.0)?;
    let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
    encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
    let mut frame: Option<IWICBitmapFrameEncode> = None;
    encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
    let frame = frame.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))?;
    frame.Initialize(None)?;
    frame.SetSize(width, height)?;
    let mut format = GUID_WICPixelFormat32bppBGRA;
    frame.SetPixelFormat(&mut format)?;
    frame.WritePixels(height, width * 4, &pixels[..(width * height * 4) as usize])?;
    frame.Commit()?;
    encoder.Commit()?;
    Ok(())
}
