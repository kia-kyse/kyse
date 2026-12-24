//! Convert and reduce the images selected in File Explorer, with the Windows
//! codecs. Each one comes out as a new file next to the original, which isn't
//! touched.

use std::path::{Path, PathBuf};

use kyse_ui::{glyph, PickerItem};
use windows::core::{w, Result, GUID, HSTRING, VARIANT};
use windows::Win32::Foundation::{E_FAIL, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatJpeg, GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA,
    IWICBitmapFrameDecode, IWICBitmapFrameEncode, IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICBitmapTransformFlipHorizontal, WICBitmapTransformFlipVertical,
    WICBitmapTransformOptions, WICBitmapTransformRotate0, WICBitmapTransformRotate180, WICBitmapTransformRotate270, WICBitmapTransformRotate90,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{IPropertyBag2, PropVariantToUInt32, PROPBAG2};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// What it can open. Not GIFs: they would lose the animation.
pub const KNOWN: &[&str] = &["jpg", "jpeg", "jfif", "png", "bmp", "tif", "tiff", "webp", "heic", "heif", "avif", "jxr", "ico"];
/// Anything bigger than this isn't opened whole in memory (bytes, at 4 per
/// pixel).
const MAX_RAW: u64 = 1 << 30;
const QUALITY: f32 = 0.9;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Job {
    /// JPG (`true`), PNG (`false`) or the closest to the current one.
    jpeg: Option<bool>,
    /// Longest side, in pixels. It never enlarges.
    longest: Option<u32>,
}

pub const JOBS: [Job; 5] = [
    Job { jpeg: Some(true), longest: None },
    Job { jpeg: Some(false), longest: None },
    Job { jpeg: None, longest: Some(2560) },
    Job { jpeg: None, longest: Some(1920) },
    Job { jpeg: None, longest: Some(1080) },
];

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The images in the selection.
pub fn pictures(mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
    paths.retain(|p| p.is_file() && KNOWN.contains(&extension(p).as_str()));
    paths
}

pub fn rows(count: usize) -> Vec<PickerItem> {
    let sub = if count == 1 { t!("1 image: a copy is saved next to it").to_string() } else { tf!("{count} images: copies are saved next to them") };
    JOBS.iter()
        .enumerate()
        .map(|(i, job)| {
            let title = match (job.jpeg, job.longest) {
                (Some(true), _) => t!("Convert to JPG").to_string(),
                (Some(false), _) => t!("Convert to PNG").to_string(),
                (None, side) => tf!("Shrink to {} pixels", side.unwrap_or_default()),
            };
            PickerItem::new(if job.jpeg.is_some() { glyph::PICTURE } else { glyph::CROP }, title, sub.clone(), i as u64)
        })
        .collect()
}

/// A name that doesn't exist: "foto.jpg", "foto (2).jpg"…
pub fn free_name(dir: &Path, stem: &str, extension: &str) -> PathBuf {
    let tail = if extension.is_empty() { String::new() } else { format!(".{extension}") };
    (1..)
        .map(|n| dir.join(if n == 1 { format!("{stem}{tail}") } else { format!("{stem} ({n}){tail}") }))
        .find(|p| !p.exists())
        .expect("some number is free")
}

/// Converts an image and returns the new file. `None`: it already was like
/// that.
pub fn convert(path: &Path, job: Job) -> Result<Option<PathBuf>> {
    let ext = extension(path);
    let jpeg = job.jpeg.unwrap_or(!matches!(ext.as_str(), "png" | "ico" | "bmp"));
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let dir = path.parent().unwrap_or(Path::new("."));
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        if u64::from(width) * u64::from(height) * 4 > MAX_RAW || width == 0 || height == 0 {
            return Err(E_FAIL.into());
        }
        let same = if jpeg { matches!(ext.as_str(), "jpg" | "jpeg" | "jfif") } else { ext == "png" };
        let scale = job.longest.map_or(1.0, |side| (f64::from(side) / f64::from(width.max(height))).min(1.0));
        if scale >= 1.0 && same {
            return Ok(None);
        }
        let mut source: IWICBitmapSource = frame.clone().into();
        if scale < 1.0 {
            let small = |v: u32| ((f64::from(v) * scale).round() as u32).max(1);
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&source, small(width), small(height), WICBitmapInterpolationModeFant)?;
            source = scaler.into();
        }
        let name = match job.longest.filter(|_| scale < 1.0) {
            Some(side) => format!("{stem} {side}px"),
            None => stem.into_owned(),
        };
        let to = free_name(dir, &name, if jpeg { "jpg" } else { "png" });
        let written = write(&factory, &source, turn(&frame), &to, jpeg);
        if written.is_err() {
            // Half a file is no use to anyone (and we just created it).
            let _ = std::fs::remove_file(&to);
        }
        written.map(|()| Some(to))
    }
}

/// The image, upright, as BGRA pixels with its width and height.
pub fn pixels(path: &Path) -> Result<(Vec<u8>, u32, u32)> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let frame = factory.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        if u64::from(width) * u64::from(height) * 4 > MAX_RAW || width == 0 || height == 0 {
            return Err(E_FAIL.into());
        }
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(&frame, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
        // Turning reads by columns: from memory, not from the file.
        let whole = factory.CreateBitmapFromSource(&converter, WICBitmapCacheOnLoad)?;
        let turned = factory.CreateBitmapFlipRotator()?;
        turned.Initialize(&whole, turn(&frame))?;
        turned.GetSize(&mut width, &mut height)?;
        let mut bytes = vec![0u8; width as usize * height as usize * 4];
        turned.CopyPixels(std::ptr::null(), width * 4, &mut bytes)?;
        Ok((bytes, width, height))
    }
}

/// Phones save the photo on its side and note how to turn it: since that note
/// is lost, it has to be really turned.
unsafe fn turn(frame: &IWICBitmapFrameDecode) -> WICBitmapTransformOptions {
    let value = (|| {
        let reader = frame.GetMetadataQueryReader().ok()?;
        [w!("/app1/ifd/{ushort=274}"), w!("/ifd/{ushort=274}")].into_iter().find_map(|path| {
            let mut value = Default::default();
            reader.GetMetadataByName(path, &mut value).ok()?;
            PropVariantToUInt32(&value).ok()
        })
    })();
    orientation(value.unwrap_or(1))
}

fn orientation(exif: u32) -> WICBitmapTransformOptions {
    let both = |a: WICBitmapTransformOptions, b: WICBitmapTransformOptions| WICBitmapTransformOptions(a.0 | b.0);
    match exif {
        2 => WICBitmapTransformFlipHorizontal,
        3 => WICBitmapTransformRotate180,
        4 => WICBitmapTransformFlipVertical,
        5 => both(WICBitmapTransformRotate270, WICBitmapTransformFlipHorizontal),
        6 => WICBitmapTransformRotate90,
        7 => both(WICBitmapTransformRotate90, WICBitmapTransformFlipHorizontal),
        8 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

unsafe fn write(factory: &IWICImagingFactory, source: &IWICBitmapSource, turn: WICBitmapTransformOptions, to: &Path, jpeg: bool) -> Result<()> {
    let converter = factory.CreateFormatConverter()?;
    converter.Initialize(source, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    // Rotating reads out of order: with everything in memory it doesn't take
    // forever.
    let bitmap = factory.CreateBitmapFromSource(&converter, windows::Win32::Graphics::Imaging::WICBitmapCacheOnLoad)?;
    let rotator = factory.CreateBitmapFlipRotator()?;
    rotator.Initialize(&bitmap, turn)?;
    let (mut width, mut height) = (0, 0);
    rotator.GetSize(&mut width, &mut height)?;
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    rotator.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;

    let stream = factory.CreateStream()?;
    stream.InitializeFromFilename(&HSTRING::from(to.as_os_str()), GENERIC_WRITE.0)?;
    let container: &GUID = if jpeg { &GUID_ContainerFormatJpeg } else { &GUID_ContainerFormatPng };
    let encoder = factory.CreateEncoder(container, std::ptr::null())?;
    encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
    let mut frame: Option<IWICBitmapFrameEncode> = None;
    let mut options: Option<IPropertyBag2> = None;
    encoder.CreateNewFrame(&mut frame, &mut options)?;
    let frame = frame.ok_or_else(|| windows::core::Error::from(E_FAIL))?;
    if let (true, Some(options)) = (jpeg, &options) {
        let mut name = HSTRING::from("ImageQuality").as_wide().to_vec();
        name.push(0);
        let option = PROPBAG2 { pstrName: windows::core::PWSTR(name.as_mut_ptr()), ..Default::default() };
        options.Write(1, &option, &VARIANT::from(QUALITY))?;
    }
    frame.Initialize(options.as_ref())?;
    frame.SetSize(width, height)?;
    let (mut format, stride) = if jpeg { (GUID_WICPixelFormat24bppBGR, width * 3) } else { (GUID_WICPixelFormat32bppBGRA, width * 4) };
    frame.SetPixelFormat(&mut format)?;
    if jpeg {
        pixels = on_white(&pixels);
    }
    frame.WritePixels(height, stride, &pixels)?;
    frame.Commit()?;
    encoder.Commit()
}

/// JPG has no transparency: transparent parts become white, not black.
fn on_white(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len() / 4 * 3);
    for p in bgra.chunks_exact(4) {
        let a = u32::from(p[3]);
        out.extend(p[..3].iter().map(|&c| ((u32::from(c) * a + 255 * (255 - a) + 127) / 255) as u8));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};

    fn size(path: &Path) -> (u32, u32) {
        unsafe {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let decoder = factory.CreateDecoderFromFilename(&HSTRING::from(path.as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).unwrap();
            let (mut w, mut h) = (0, 0);
            decoder.GetFrame(0).unwrap().GetSize(&mut w, &mut h).unwrap();
            (w, h)
        }
    }

    #[test]
    fn converts_shrinks_and_never_touches_the_original() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let dir = std::env::temp_dir().join(format!("kyse-images-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("photo.png");
        unsafe {
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            // Half transparent, for the white background.
            let raw: Vec<u8> = (0..400 * 200).flat_map(|i| [10, 20, 200, if i % 400 < 200 { 0 } else { 255 }]).collect();
            let bitmap = factory.CreateBitmapFromMemory(400, 200, &GUID_WICPixelFormat32bppBGRA, 1600, &raw).unwrap();
            write(&factory, &bitmap.into(), WICBitmapTransformRotate0, &png, false).unwrap();
        }
        let before = std::fs::read(&png).unwrap();
        let jpg = convert(&png, JOBS[0]).unwrap().unwrap();
        assert_eq!((jpg.file_name().unwrap().to_str().unwrap(), size(&jpg)), ("photo.jpg", (400, 200)));
        assert_eq!(convert(&png, JOBS[0]).unwrap().unwrap().file_name().unwrap(), "photo (2).jpg", "it doesn't overwrite what is there");
        assert_eq!(convert(&png, JOBS[1]).unwrap(), None, "it is PNG already");
        assert_eq!(convert(&png, JOBS[3]).unwrap(), None, "it doesn't enlarge");
        let small = convert(&png, Job { jpeg: None, longest: Some(100) }).unwrap().unwrap();
        assert_eq!((small.file_name().unwrap().to_str().unwrap(), size(&small)), ("photo 100px.png", (100, 50)));
        assert_eq!(std::fs::read(&png).unwrap(), before);
        // A file that isn't an image leaves nothing half done.
        let bad = dir.join("broken.png");
        std::fs::write(&bad, b"hello").unwrap();
        assert!(convert(&bad, JOBS[0]).is_err() && !dir.join("broken.jpg").exists());
        assert_eq!(pictures(vec![png, dir.join("nothing.png"), dir.clone()]).len(), 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn turned_photos_come_out_straight() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).unwrap();
            let raw = vec![255u8; 40 * 20 * 4];
            let bitmap = factory.CreateBitmapFromMemory(40, 20, &GUID_WICPixelFormat32bppBGRA, 160, &raw).unwrap();
            let path = std::env::temp_dir().join(format!("kyse-rotation-{}.jpg", std::process::id()));
            write(&factory, &bitmap.into(), orientation(6), &path, true).unwrap();
            assert_eq!(size(&path), (20, 40));
            std::fs::remove_file(&path).unwrap();
        }
        assert_eq!(on_white(&[0, 0, 0, 0, 1, 2, 3, 255]), [255, 255, 255, 1, 2, 3]);
    }
}
