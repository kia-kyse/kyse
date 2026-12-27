//! Drawing with Direct2D + DirectWrite on a 32-bit DIB with premultiplied
//! alpha, which is then handed to `UpdateLayeredWindow`. That way the window
//! has smooth edges and transparent pixels let clicks through to whatever is
//! below.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::c_void;
use std::hash::{Hash, Hasher};

use anyhow::Result;
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{BOOL, COLORREF, HWND, POINT, RECT, SIZE};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED,
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT, D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1BitmapBrush, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, ID2D1DCRenderTarget, ID2D1Factory, ID2D1SolidColorBrush,
    D2D1_BITMAP_PROPERTIES,
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_SOFTWARE, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteFont, IDWriteTextFormat, IDWriteTextLayout, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP, DWRITE_PARAGRAPH_ALIGNMENT_NEAR,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GdiFlush, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION,
    DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, UpdateLayeredWindowIndirect, ULW_ALPHA, UPDATELAYEREDWINDOWINFO};

/// Bitmap in memory where Direct2D draws.
pub struct Surface {
    dc: HDC,
    bitmap: HBITMAP,
    /// The pixels of `bitmap`.
    bits: *mut u32,
    previous: HGDIOBJ,
    pub width: i32,
    pub height: i32,
}

impl Surface {
    pub fn new(width: i32, height: i32) -> Result<Self> {
        unsafe {
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(screen);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: width,
                    biHeight: -height, // top-down
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, None, 0);
            ReleaseDC(None, screen);
            let bitmap = match bitmap {
                Ok(b) => b,
                Err(e) => {
                    let _ = DeleteDC(dc);
                    return Err(e.into());
                }
            };
            let previous = SelectObject(dc, bitmap);
            Ok(Self { dc, bitmap, bits: bits.cast(), previous, width, height })
        }
    }

    /// Like [`Surface::present`], but Windows only copies `dirty` (px of the
    /// surface); the rest of the window stays as it was. The window must already
    /// have been presented whole at this same size.
    pub fn present_dirty(&self, hwnd: HWND, pos: POINT, opacity: f32, dirty: RECT) -> Result<()> {
        let size = SIZE { cx: self.width, cy: self.height };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        let info = UPDATELAYEREDWINDOWINFO {
            cbSize: std::mem::size_of::<UPDATELAYEREDWINDOWINFO>() as u32,
            hdcDst: HDC::default(),
            pptDst: &pos,
            psize: &size,
            hdcSrc: self.dc,
            pptSrc: &src,
            crKey: COLORREF(0),
            pblend: &blend,
            dwFlags: ULW_ALPHA,
            prcDirty: &dirty,
        };
        unsafe { UpdateLayeredWindowIndirect(hwnd, &info).ok().map_err(Into::into) }
    }

    /// Paints `area` (px) with opaque `back` and, on it, upright bars with round ends
    /// (left, top, right, bottom, in px). Direct2D takes ten times longer just to
    /// start and finish a frame.
    pub fn paint_bars(&mut self, area: RECT, back: Color, bars: &[[f32; 4]], color: Color) {
        // Samples per side in each pixel.
        const SIDE: i32 = 4;
        let area = RECT { left: area.left.max(0), top: area.top.max(0), right: area.right.min(self.width), bottom: area.bottom.min(self.height) };
        let inside = |x: f32, y: f32| {
            bars.iter().any(|&[left, top, right, bottom]| {
                // Lower than wide, the ends are flattened, like in Direct2D.
                let (rx, ry) = ((right - left) / 2.0, ((right - left).min(bottom - top) / 2.0).max(0.01));
                let (dx, dy) = ((x - (left + rx)) / rx, (y - y.clamp(top + ry, (bottom - ry).max(top + ry))) / ry);
                dx * dx + dy * dy <= 1.0
            })
        };
        // What GDI had left to do with the bitmap goes first.
        let _ = unsafe { GdiFlush() };
        for y in area.top..area.bottom {
            for x in area.left..area.right {
                let at = |i: i32| (i as f32 + 0.5) / SIDE as f32;
                let hits = (0..SIDE * SIDE).filter(|i| inside(x as f32 + at(i % SIDE), y as f32 + at(i / SIDE))).count();
                let c = mix(back, color, hits as f32 / (SIDE * SIDE) as f32);
                let [r, g, b] = [c.r, c.g, c.b].map(|v| (v * 255.0).round() as u32);
                // Inside the bitmap: `area` was cut to its size.
                unsafe { *self.bits.add((y * self.width + x) as usize) = 0xff00_0000 | r << 16 | g << 8 | b };
            }
        }
    }

    /// Copies the bitmap to the window at `pos` (screen coordinates).
    pub fn present(&self, hwnd: HWND, pos: POINT, opacity: f32) -> Result<()> {
        let size = SIZE { cx: self.width, cy: self.height };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (opacity.clamp(0.0, 1.0) * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        unsafe {
            UpdateLayeredWindow(
                hwnd,
                None,
                Some(&pos as *const POINT),
                Some(&size as *const SIZE),
                self.dc,
                Some(&src as *const POINT),
                COLORREF(0),
                Some(&blend as *const BLENDFUNCTION),
                ULW_ALPHA,
            )?;
        }
        Ok(())
    }
}

impl Surface {
    /// Copies the (opaque) bitmap to a normal window, in its top left corner.
    pub fn blit(&self, hdc: HDC) {
        unsafe {
            let _ = BitBlt(hdc, 0, 0, self.width, self.height, self.dc, 0, 0, SRCCOPY);
        }
    }
}

impl Surface {
    /// What was drawn, in BGRA and top-down.
    pub fn pixels(&self) -> Vec<u8> {
        use windows::Win32::Graphics::Gdi::{GetDIBits, SelectObject as select};
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: self.width,
                biHeight: -self.height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pixels = vec![0u8; (self.width * self.height * 4) as usize];
        unsafe {
            // The bitmap can't be selected in a DC while it is copied.
            select(self.dc, self.previous);
            GetDIBits(self.dc, self.bitmap, 0, self.height as u32, Some(pixels.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
            select(self.dc, self.bitmap);
        }
        pixels
    }

    #[cfg(test)]
    /// Saves what was drawn in a BMP, to look at it without opening windows.
    pub fn save(&self, path: &std::path::Path) {
        let pixels = self.pixels();
        let mut out = b"BM".to_vec();
        out.extend((54 + pixels.len() as u32).to_le_bytes());
        out.extend([0; 4]);
        out.extend(54u32.to_le_bytes());
        for n in [40, self.width as u32, -self.height as u32, 1 | 32 << 16, 0, pixels.len() as u32, 0, 0, 0, 0] {
            out.extend(n.to_le_bytes());
        }
        out.extend(pixels);
        std::fs::write(path, out).unwrap();
    }
}

impl Surface {
    /// The pixels, to write them by hand: `width * height`, premultiplied BGRA.
    pub fn bits(&self) -> *mut u32 {
        // What GDI had left to do with the bitmap goes first.
        let _ = unsafe { GdiFlush() };
        self.bits
    }
}

impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            let _ = DeleteObject(self.bitmap);
            let _ = DeleteDC(self.dc);
        }
    }
}

/// Available text styles.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Font {
    /// Title in compact mode / alerts.
    Body,
    /// Large title in expanded mode.
    Title,
    /// Gray subtitle (artist, date).
    Caption,
    /// Small text (name of the app).
    Tiny,
    /// Large time.
    Clock,
    /// Segoe Fluent Icons icons.
    Icon,
    IconSmall,
    /// Window buttons (minimize, maximize, close): 10 px, like Windows.
    IconCaption,
    /// Title of a panel section.
    Section,
    /// Normal label of the panel's rows.
    Label,
    /// Large title of a Settings page.
    Display,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align {
    Left,
    Center,
    Right,
}

struct Formats {
    /// To know which icons there are.
    icons: Option<IDWriteFont>,
    body: IDWriteTextFormat,
    title: IDWriteTextFormat,
    caption: IDWriteTextFormat,
    tiny: IDWriteTextFormat,
    clock: IDWriteTextFormat,
    icon: IDWriteTextFormat,
    icon_small: IDWriteTextFormat,
    icon_caption: IDWriteTextFormat,
    section: IDWriteTextFormat,
    label: IDWriteTextFormat,
    display: IDWriteTextFormat,
}

/// The Windows 11 fonts or, if they are missing, the Windows 10 ones. The icons
/// of both have the same codes.
struct Families {
    text: PCWSTR,
    display: PCWSTR,
    small: PCWSTR,
    icons: PCWSTR,
}

unsafe fn find_font(dwrite: &IDWriteFactory, family: PCWSTR) -> Option<IDWriteFont> {
    // Tests and pictures, as on Windows 10: with KYSE_WINDOWS_10=1.
    #[cfg(test)]
    if std::env::var_os("KYSE_WINDOWS_10").is_some() && matches!(family.to_string().ok()?.as_str(), "Segoe UI Variable Text" | "Segoe Fluent Icons") {
        return None;
    }
    let mut fonts = None;
    dwrite.GetSystemFontCollection(&mut fonts, false).ok()?;
    let fonts = fonts?;
    let (mut index, mut exists) = (0, BOOL(0));
    fonts.FindFamilyName(family, &mut index, &mut exists).ok()?;
    if !exists.as_bool() {
        return None;
    }
    fonts.GetFontFamily(index).ok()?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL).ok()
}

impl Families {
    unsafe fn new(dwrite: &IDWriteFactory) -> Self {
        let variable = find_font(dwrite, w!("Segoe UI Variable Text")).is_some();
        let pick = |new, old| if variable { new } else { old };
        Self {
            text: pick(w!("Segoe UI Variable Text"), w!("Segoe UI")),
            display: pick(w!("Segoe UI Variable Display"), w!("Segoe UI")),
            small: pick(w!("Segoe UI Variable Small"), w!("Segoe UI")),
            icons: if find_font(dwrite, w!("Segoe Fluent Icons")).is_some() { w!("Segoe Fluent Icons") } else { w!("Segoe MDL2 Assets") },
        }
    }
}

/// What is drawn if this Windows' icon font doesn't have one: the arrows and
/// the dot come from another font.
fn stand_in(icon: char) -> char {
    use crate::glyph;
    match icon {
        glyph::TOP_LEFT => '↖',
        glyph::TOP_RIGHT => '↗',
        glyph::BOTTOM_LEFT => '↙',
        glyph::BOTTOM_RIGHT => '↘',
        glyph::CONTRAST => '\u{E793}',
        glyph::EFFECTS => '\u{E9F5}',
        _ => '•',
    }
}

impl Formats {
    unsafe fn new(dwrite: &IDWriteFactory) -> Result<Self> {
        let Families { text, display, small, icons } = Families::new(dwrite);
        Ok(Self {
            icons: find_font(dwrite, icons),
            body: text_format(dwrite, text, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0, true)?,
            title: text_format(dwrite, display, DWRITE_FONT_WEIGHT_SEMI_BOLD, 15.0, true)?,
            caption: text_format(dwrite, text, DWRITE_FONT_WEIGHT_NORMAL, 12.0, true)?,
            tiny: text_format(dwrite, small, DWRITE_FONT_WEIGHT_NORMAL, 12.0, true)?,
            clock: text_format(dwrite, display, DWRITE_FONT_WEIGHT_SEMI_BOLD, 20.0, false)?,
            icon: text_format(dwrite, icons, DWRITE_FONT_WEIGHT_NORMAL, 16.0, false)?,
            icon_small: text_format(dwrite, icons, DWRITE_FONT_WEIGHT_NORMAL, 14.0, false)?,
            icon_caption: text_format(dwrite, icons, DWRITE_FONT_WEIGHT_NORMAL, 10.0, false)?,
            section: text_format(dwrite, text, DWRITE_FONT_WEIGHT_SEMI_BOLD, 13.0, true)?,
            label: text_format(dwrite, text, DWRITE_FONT_WEIGHT_NORMAL, 14.0, true)?,
            display: text_format(dwrite, display, DWRITE_FONT_WEIGHT_SEMI_BOLD, 26.0, true)?,
        })
    }

    /// The text as it is drawn: a missing icon is replaced with another.
    fn wide(&self, text: &str, font: Font) -> Vec<u16> {
        let has = |c: char| match &self.icons {
            Some(icons) if ('\u{E000}'..='\u{F8FF}').contains(&c) => unsafe { icons.HasCharacter(c as u32) }.is_ok_and(|b| b.as_bool()),
            _ => true,
        };
        if !matches!(font, Font::Icon | Font::IconSmall | Font::IconCaption) || text.chars().all(has) {
            return text.encode_utf16().collect();
        }
        text.chars().map(|c| if has(c) { c } else { stand_in(c) }).collect::<String>().encode_utf16().collect()
    }

    fn get(&self, font: Font) -> &IDWriteTextFormat {
        match font {
            Font::Body => &self.body,
            Font::Title => &self.title,
            Font::Caption => &self.caption,
            Font::Tiny => &self.tiny,
            Font::Clock => &self.clock,
            Font::Icon => &self.icon,
            Font::IconSmall => &self.icon_small,
            Font::IconCaption => &self.icon_caption,
            Font::Section => &self.section,
            Font::Label => &self.label,
            Font::Display => &self.display,
        }
    }
}

thread_local! {
    /// For measuring without drawing: the layout is also worked out when the mouse
    /// moves.
    static TEXT: RefCell<Option<(IDWriteFactory, Formats)>> = const { RefCell::new(None) };
    static SIZES: RefCell<HashMap<(Font, i32, String), (usize, f32)>> = RefCell::new(Default::default());
}

/// Lines and width of a text that has `room` available (cached).
fn text_size(font: Font, text: &str, room: f32) -> (usize, f32) {
    if text.is_empty() || room < 1.0 {
        return (1, 0.0);
    }
    let key = (font, room.round() as i32, text.to_string());
    if let Some(hit) = SIZES.with_borrow(|c| c.get(&key).copied()) {
        return hit;
    }
    let found = TEXT.with_borrow_mut(|cell| unsafe {
        if cell.is_none() {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let formats = Formats::new(&dwrite).ok()?;
            *cell = Some((dwrite, formats));
        }
        let (dwrite, formats) = cell.as_ref()?;
        let wide: Vec<u16> = text.encode_utf16().collect();
        let layout = dwrite.CreateTextLayout(&wide, formats.get(font), room, 1000.0).ok()?;
        layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).ok()?;
        let mut m = DWRITE_TEXT_METRICS::default();
        layout.GetMetrics(&mut m).ok()?;
        Some((m.lineCount.max(1) as usize, m.widthIncludingTrailingWhitespace))
    });
    let size = found.unwrap_or((1, 0.0));
    SIZES.with_borrow_mut(|c| {
        if c.len() > 600 {
            c.clear();
        }
        c.insert(key, size);
    });
    size
}

/// How many lines a text takes at that width.
pub fn lines(font: Font, text: &str, width: f32) -> usize {
    text_size(font, text, width).0
}

/// What a text measures on a single line.
pub fn width(font: Font, text: &str) -> f32 {
    text_size(font, text, 4096.0).1
}

/// A picture uploaded to Direct2D. It is only good for the [`Gfx`] that made it.
pub struct Image {
    brush: ID2D1BitmapBrush,
    width: f32,
    height: f32,
}

pub struct Gfx {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    formats: Formats,
    /// Texts already laid out: laying out costs more than drawing, and almost
    /// everything is the same in the next frame.
    layouts: RefCell<HashMap<u64, (String, IDWriteTextLayout)>>,
    /// Cache of measured text widths: (font, text) → width in DIPs.
    measure_cache: RefCell<Vec<(Font, String, f32)>>,
    dpi: f32,
    /// Cover art uploaded to Direct2D: (id, brush, width, height).
    art: Option<(u64, ID2D1BitmapBrush, f32, f32)>,
    /// Goes up each time the render target is recreated: what was uploaded before
    /// is no longer valid.
    pub generation: u32,
}

pub fn rgba(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}

pub fn rect(left: f32, top: f32, right: f32, bottom: f32) -> D2D_RECT_F {
    D2D_RECT_F { left, top, right, bottom }
}

pub fn inflate(r: D2D_RECT_F, by: f32) -> D2D_RECT_F {
    rect(r.left - by, r.top - by, r.right + by, r.bottom + by)
}

pub fn contains(r: &D2D_RECT_F, x: f32, y: f32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

/// Linear mix of two colors.
pub fn mix(a: D2D1_COLOR_F, b: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    D2D1_COLOR_F {
        r: a.r + (b.r - a.r) * t,
        g: a.g + (b.g - a.g) * t,
        b: a.b + (b.b - a.b) * t,
        a: a.a + (b.a - a.a) * t,
    }
}

pub const fn color(r: f32, g: f32, b: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a: 1.0 }
}

pub type Rect = D2D_RECT_F;
pub type Color = D2D1_COLOR_F;

impl Gfx {
    pub fn new(dpi: f32) -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let (target, brush) = create_target(&factory, dpi)?;
            let formats = Formats::new(&dwrite)?;
            Ok(Self { factory, dwrite, target, brush, formats, layouts: RefCell::default(), measure_cache: RefCell::new(Vec::new()), dpi, art: None, generation: 0 })
        }
    }

    /// Recreates the render target (e.g. after a DPI change or a lost device).
    pub fn reset(&mut self, dpi: f32) -> Result<()> {
        let (target, brush) = unsafe { create_target(&self.factory, dpi)? };
        self.target = target;
        self.brush = brush;
        self.dpi = dpi;
        self.art = None; // the old target's resources are no longer valid
        self.generation = self.generation.wrapping_add(1);
        Ok(())
    }

    /// Rebuilds the fonts for the chosen language.
    pub fn refresh_language(&mut self) {
        if let Ok(formats) = unsafe { Formats::new(&self.dwrite) } {
            self.formats = formats;
        }
        self.layouts.borrow_mut().clear();
        self.measure_cache.borrow_mut().clear();
        TEXT.set(None);
        SIZES.with_borrow_mut(|c| c.clear());
    }

    /// Lets go of the texts already laid out: they are laid out again when needed.
    pub fn forget_texts(&mut self) {
        self.layouts.take();
        self.measure_cache.take();
        TEXT.set(None);
        SIZES.with_borrow_mut(|c| *c = Default::default());
    }

    /// Uploads a square premultiplied BGRA image (Dock icons).
    pub fn create_bitmap(&self, pixels: &[u8], side: u32) -> Option<ID2D1Bitmap> {
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        unsafe { self.target.CreateBitmap(D2D_SIZE_U { width: side, height: side }, Some(pixels.as_ptr().cast()), side * 4, &props).ok() }
    }

    /// Uploads a premultiplied BGRA image of any size, to draw with
    /// [`Painter::image`].
    pub fn image(&self, pixels: &[u8], width: u32, height: u32) -> Option<Image> {
        if pixels.len() < width as usize * height as usize * 4 {
            return None;
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let brush = unsafe {
            let bitmap = self.target.CreateBitmap(D2D_SIZE_U { width, height }, Some(pixels.as_ptr().cast()), width * 4, &props).ok()?;
            self.target.CreateBitmapBrush(&bitmap, None, None).ok()?
        };
        Some(Image { brush, width: width as f32, height: height as f32 })
    }

    /// There is cover art ready to draw.
    pub fn has_art(&self) -> bool {
        self.art.is_some()
    }

    /// Uploads the cover art to Direct2D if it changed (identified by `id`).
    pub fn set_art(&mut self, art: Option<&crate::media::Art>) {
        let Some(art) = art else {
            self.art = None;
            return;
        };
        if self.art.as_ref().is_some_and(|(id, ..)| *id == art.id) {
            return;
        }
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        let created = unsafe {
            self.target
                .CreateBitmap(
                    D2D_SIZE_U { width: art.width, height: art.height },
                    Some(art.pixels.as_ptr().cast()),
                    art.width * 4,
                    &props,
                )
                .and_then(|bitmap| self.target.CreateBitmapBrush(&bitmap, None, None))
        };
        self.art = match created {
            Ok(brush) => Some((art.id, brush, art.width as f32, art.height as f32)),
            Err(err) => {
                tracing::debug!("couldn't upload the cover art: {err}");
                None
            }
        };
    }

    fn format(&self, font: Font) -> &IDWriteTextFormat {
        self.formats.get(font)
    }

    /// Draws a whole frame. `draw` receives a `Painter` in DIPs.
    pub fn frame(&mut self, surface: &Surface, draw: impl FnOnce(&Painter)) -> Result<()> {
        let bounds = RECT { left: 0, top: 0, right: surface.width, bottom: surface.height };
        let result = unsafe {
            self.target.BindDC(surface.dc, &bounds)?;
            self.target.BeginDraw();
            let clear = rgba(0.0, 0.0, 0.0, 0.0);
            self.target.Clear(Some(&clear as *const _));
            draw(&Painter { gfx: self, alpha: Cell::new(1.0) });
            self.target.EndDraw(None, None)
        };
        if let Err(err) = result {
            // D2DERR_RECREATE_TARGET or another failure: recreate and go on in the next
            // frame.
            tracing::debug!("EndDraw failed ({err}); recreating the render target");
            self.reset(self.dpi)?;
        }
        Ok(())
    }

    /// Like [`Gfx::frame`], but only inside `dirty` (px of the surface): that area
    /// is erased and drawn and the rest of the bitmap isn't touched. The `Painter`
    /// stays in the coordinates of the whole surface.
    pub fn frame_region(&mut self, surface: &Surface, mut dirty: RECT, draw: impl FnOnce(&Painter)) -> Result<()> {
        let scale = self.dpi / 96.0;
        // The origin, at a whole number of DIPs: otherwise (at 125 %, for example),
        // Windows snaps the letters to another pixel and the text wobbles.
        let step = whole_dips(self.dpi.round() as i32);
        dirty.left -= dirty.left.rem_euclid(step);
        dirty.top -= dirty.top.rem_euclid(step);
        let result = unsafe {
            self.target.BindDC(surface.dc, &dirty)?;
            self.target.BeginDraw();
            // The target's origin is the corner of the area: it is compensated.
            let shift = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: -dirty.left as f32 / scale, M32: -dirty.top as f32 / scale };
            self.target.SetTransform(&shift as *const Matrix3x2 as *const _);
            let clear = rgba(0.0, 0.0, 0.0, 0.0);
            self.target.Clear(Some(&clear as *const _));
            draw(&Painter { gfx: self, alpha: Cell::new(1.0) });
            let identity = Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: 0.0 };
            self.target.SetTransform(&identity as *const Matrix3x2 as *const _);
            self.target.EndDraw(None, None)
        };
        if let Err(err) = result {
            tracing::debug!("EndDraw failed ({err}); recreating the render target");
            self.reset(self.dpi)?;
        }
        Ok(())
    }

    /// Like [`Gfx::frame`], but enlarged `zoom` times (Windows text size): the
    /// `Painter` stays in DIPs and everything grows alike.
    pub fn frame_zoomed(&mut self, surface: &Surface, zoom: f32, draw: impl FnOnce(&Painter)) -> Result<()> {
        if (zoom - 1.0).abs() < 0.001 {
            return self.frame(surface, draw);
        }
        let dpi = self.dpi;
        unsafe { self.target.SetDpi(dpi * zoom, dpi * zoom) };
        let result = self.frame(surface, draw);
        unsafe { self.target.SetDpi(self.dpi, self.dpi) };
        result
    }

    /// The text laid out in a space of `w` × `h` DIPs (cached).
    fn layout(&self, text: &str, font: Font, align: Align, wrap: bool, w: f32, h: f32) -> Option<IDWriteTextLayout> {
        const MAX: usize = 400;
        let mut hasher = std::hash::DefaultHasher::new();
        (text, font, align, wrap, w.to_bits(), h.to_bits()).hash(&mut hasher);
        let key = hasher.finish();
        if let Some((known, layout)) = self.layouts.borrow().get(&key) {
            if known == text {
                return Some(layout.clone());
            }
        }
        let wide = self.formats.wide(text, font);
        let layout = unsafe {
            let layout = self.dwrite.CreateTextLayout(&wide, self.format(font), w, h.max(0.0)).ok()?;
            let alignment = match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            layout.SetTextAlignment(alignment).ok()?;
            if wrap {
                layout.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP).ok()?;
                layout.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_NEAR).ok()?;
            }
            layout
        };
        let mut cache = self.layouts.borrow_mut();
        if cache.len() >= MAX {
            cache.clear();
        }
        cache.insert(key, (text.to_string(), layout.clone()));
        Some(layout)
    }

    /// Width of the text in DIPs (cached).
    pub fn measure(&self, font: Font, text: &str) -> f32 {
        if let Some(hit) = self.measure_cache.borrow().iter().find(|(f, t, _)| *f == font && t == text) {
            return hit.2;
        }
        let wide: Vec<u16> = text.encode_utf16().collect();
        let width = unsafe {
            self.dwrite
                .CreateTextLayout(&wide, self.format(font), 4096.0, 200.0)
                .and_then(|layout| {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    layout.GetMetrics(&mut m).map(|_| m.widthIncludingTrailingWhitespace)
                })
                .unwrap_or(text.chars().count() as f32 * 7.0)
        };
        let mut cache = self.measure_cache.borrow_mut();
        if cache.len() > 64 {
            cache.clear();
        }
        cache.push((font, text.to_string(), width));
        width
    }
}

/// Drawing primitives; all the coordinates are in DIPs (pixels at 96 dpi).
pub struct Painter<'a> {
    gfx: &'a Gfx,
    /// Opacity of everything that is drawn ([`Painter::enter`]).
    alpha: Cell<f32>,
}

/// How it was drawn before [`Painter::enter`].
pub struct Placement(Matrix3x2, f32);

impl Painter<'_> {
    pub fn measure(&self, font: Font, text: &str) -> f32 {
        self.gfx.measure(font, text)
    }

    fn set(&self, color: D2D1_COLOR_F, opacity: f32) {
        unsafe {
            self.gfx.brush.SetColor(&color);
            self.gfx.brush.SetOpacity(opacity * self.alpha.get());
        }
    }

    pub fn fill_round_rect(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F, opacity: f32) {
        self.set(color, opacity);
        if radius <= 0.0 {
            // Without corners it is much cheaper (backgrounds, lines).
            unsafe { self.gfx.target.FillRectangle(&r, &self.gfx.brush) };
            return;
        }
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe { self.gfx.target.FillRoundedRectangle(&rr, &self.gfx.brush) };
    }

    pub fn stroke_round_rect(&self, r: D2D_RECT_F, radius: f32, color: D2D1_COLOR_F, opacity: f32, width: f32) {
        self.set(color, opacity);
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe { self.gfx.target.DrawRoundedRectangle(&rr, &self.gfx.brush, width, None) };
    }

    pub fn fill_circle(&self, cx: f32, cy: f32, radius: f32, color: D2D1_COLOR_F, opacity: f32) {
        self.set(color, opacity);
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: radius, radiusY: radius };
        unsafe { self.gfx.target.FillEllipse(&e, &self.gfx.brush) };
    }

    /// A filled polygon; where it overlaps itself a hole is left.
    pub fn polygon(&self, points: &[(f32, f32)], color: D2D1_COLOR_F, opacity: f32) {
        let [first, rest @ ..] = points else { return };
        let point = |p: &(f32, f32)| D2D_POINT_2F { x: p.0, y: p.1 };
        let rest: Vec<D2D_POINT_2F> = rest.iter().map(point).collect();
        self.set(color, opacity);
        unsafe {
            let Ok(path) = self.gfx.factory.CreatePathGeometry() else { return };
            let Ok(sink) = path.Open() else { return };
            sink.BeginFigure(point(first), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLines(&rest);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            if sink.Close().is_ok() {
                self.gfx.target.FillGeometry(&path, &self.gfx.brush, None);
            }
        }
    }

    pub fn text(&self, text: &str, font: Font, r: D2D_RECT_F, align: Align, color: D2D1_COLOR_F, opacity: f32) {
        self.lay_out(text, font, r, align, false, color, opacity);
    }

    /// Text on several lines from the top; what doesn't fit in `r` ends in "…".
    pub fn paragraph(&self, text: &str, font: Font, r: D2D_RECT_F, color: D2D1_COLOR_F, opacity: f32) {
        self.lay_out(text, font, r, Align::Left, true, color, opacity);
    }

    #[allow(clippy::too_many_arguments)]
    fn lay_out(&self, text: &str, font: Font, r: D2D_RECT_F, align: Align, wrap: bool, color: D2D1_COLOR_F, opacity: f32) {
        if text.is_empty() || r.right <= r.left {
            return;
        }
        let Some(layout) = self.gfx.layout(text, font, align, wrap, r.right - r.left, r.bottom - r.top) else { return };
        self.set(color, opacity);
        let origin = D2D_POINT_2F { x: r.left, y: r.top };
        unsafe { self.gfx.target.DrawTextLayout(origin, &layout, &self.gfx.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP) };
    }

    /// Paints an image covering `r` (cropped to the center) with rounded corners.
    pub fn image(&self, image: &Image, r: D2D_RECT_F, radius: f32, opacity: f32) {
        self.cover(&image.brush, (image.width, image.height), r, radius, opacity);
    }

    /// Paints the cover art covering `r` (cropped to the center) with rounded
    /// corners. Returns `false` if there is no cover art.
    pub fn art(&self, r: D2D_RECT_F, radius: f32, opacity: f32) -> bool {
        let Some((_, brush, w, h)) = &self.gfx.art else { return false };
        self.cover(brush, (*w, *h), r, radius, opacity);
        true
    }

    fn cover(&self, brush: &ID2D1BitmapBrush, (w, h): (f32, f32), r: D2D_RECT_F, radius: f32, opacity: f32) {
        let (rw, rh) = (r.right - r.left, r.bottom - r.top);
        let s = (rw / w).max(rh / h);
        let transform = Matrix3x2 {
            M11: s,
            M12: 0.0,
            M21: 0.0,
            M22: s,
            M31: r.left + (rw - w * s) / 2.0,
            M32: r.top + (rh - h * s) / 2.0,
        };
        let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: radius, radiusY: radius };
        unsafe {
            brush.SetTransform(&transform);
            brush.SetOpacity(opacity * self.alpha.get());
            self.gfx.target.FillRoundedRectangle(&rr, brush);
        }
    }

    /// How many screen pixels these units are.
    pub fn pixels(&self, dips: f32) -> u32 {
        let (mut dpi, mut dpi_y) = (96.0, 96.0);
        unsafe { self.gfx.target.GetDpi(&mut dpi, &mut dpi_y) };
        (dips * dpi / 96.0).round().max(0.0) as u32
    }

    /// The Kyse logo inside `r` (square), sharp at any scale. The pixels are kept:
    /// they are only worked out the first time.
    pub fn logo(&self, logo: kyse_core::icon::Logo, r: D2D_RECT_F, tint: Option<[u8; 3]>, opacity: f32) {
        type Cached = (kyse_core::icon::Logo, u32, Option<[u8; 3]>, std::rc::Rc<Vec<u8>>);
        thread_local! {
            static CACHE: RefCell<Vec<Cached>> = const { RefCell::new(Vec::new()) };
        }
        let side = self.pixels(r.right - r.left).clamp(8, 512);
        let pixels = CACHE.with_borrow_mut(|cache| {
            if let Some(hit) = cache.iter().find(|(l, s, t, _)| (*l, *s, *t) == (logo, side, tint)) {
                return hit.3.clone();
            }
            let pixels = std::rc::Rc::new(logo.bgra_premultiplied(side, tint));
            if cache.len() >= 6 {
                cache.remove(0);
            }
            cache.push((logo, side, tint, pixels.clone()));
            pixels
        });
        let Some(bitmap) = self.gfx.create_bitmap(&pixels, side) else { return };
        if matches!(logo, kyse_core::icon::Logo::White | kyse_core::icon::Logo::Black | kyse_core::icon::Logo::Paused) {
            self.bitmap(&bitmap, r, opacity);
            return;
        }
        // The ones with a background, with the corners of a Windows 11 icon.
        let brush = unsafe { self.gfx.target.CreateBitmapBrush(&bitmap, None, None) };
        if let Ok(brush) = brush {
            let (w, k) = (r.right - r.left, (r.right - r.left) / side as f32);
            let transform = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: r.left, M32: r.top };
            let rr = D2D1_ROUNDED_RECT { rect: r, radiusX: w * 0.2, radiusY: w * 0.2 };
            unsafe {
                brush.SetTransform(&transform);
                brush.SetOpacity(opacity * self.alpha.get());
                self.gfx.target.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    pub fn create_bitmap(&self, pixels: &[u8], side: u32) -> Option<ID2D1Bitmap> {
        self.gfx.create_bitmap(pixels, side)
    }

    /// Draws an image uploaded with `create_bitmap`, scaled to `r`.
    pub fn bitmap(&self, bitmap: &ID2D1Bitmap, r: D2D_RECT_F, opacity: f32) {
        unsafe { self.gfx.target.DrawBitmap(bitmap, Some(&r), opacity * self.alpha.get(), D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
    }

    /// From here on it draws with the origin at (x, y), enlarged `scale` times and
    /// with that opacity, until [`Painter::leave`].
    pub fn enter(&self, x: f32, y: f32, scale: f32, alpha: f32) -> Placement {
        let mut old = Matrix3x2::default();
        unsafe { self.gfx.target.GetTransform(&mut old) };
        // `old` never rotates: it only scales and moves.
        let new = Matrix3x2 {
            M11: scale * old.M11,
            M12: 0.0,
            M21: 0.0,
            M22: scale * old.M22,
            M31: x * old.M11 + old.M31,
            M32: y * old.M22 + old.M32,
        };
        unsafe { self.gfx.target.SetTransform(&new as *const Matrix3x2 as *const _) };
        Placement(old, self.alpha.replace(self.alpha.get() * alpha))
    }

    pub fn leave(&self, Placement(old, alpha): Placement) {
        unsafe { self.gfx.target.SetTransform(&old as *const Matrix3x2 as *const _) };
        self.alpha.set(alpha);
    }

    /// Draws `draw` with its origin at (x, y) and enlarged `scale` times.
    pub fn placed(&self, x: f32, y: f32, scale: f32, draw: impl FnOnce(&Painter)) {
        let old = self.enter(x, y, scale, 1.0);
        draw(self);
        self.leave(old);
    }

    pub fn push_clip(&self, r: D2D_RECT_F) {
        unsafe { self.gfx.target.PushAxisAlignedClip(&r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
    }

    pub fn pop_clip(&self) {
        unsafe { self.gfx.target.PopAxisAlignedClip() };
    }
}

/// How many pixels between whole numbers of DIPs: 5 at 125 % (4 DIPs).
fn whole_dips(dpi: i32) -> i32 {
    let (mut a, mut b) = (dpi.max(1), 96);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    dpi.max(1) / a
}

unsafe fn create_target(factory: &ID2D1Factory, dpi: f32) -> Result<(ID2D1DCRenderTarget, ID2D1SolidColorBrush)> {
    let props = D2D1_RENDER_TARGET_PROPERTIES {
        // In software: the windows are small and end up in a bitmap in memory
        // (UpdateLayeredWindow). On the GPU a Direct3D device would have to be created
        // and each frame copied back, which costs more RAM and CPU.
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT {
            format: DXGI_FORMAT_B8G8R8A8_UNORM,
            alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
        },
        dpiX: dpi,
        dpiY: dpi,
        usage: D2D1_RENDER_TARGET_USAGE_NONE,
        minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
    };
    let target = factory.CreateDCRenderTarget(&props)?;
    target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
    let brush = target.CreateSolidColorBrush(&rgba(1.0, 1.0, 1.0, 1.0), None)?;
    Ok((target, brush))
}

unsafe fn text_format(
    dwrite: &IDWriteFactory,
    family: PCWSTR,
    weight: DWRITE_FONT_WEIGHT,
    size: f32,
    ellipsis: bool,
) -> Result<IDWriteTextFormat> {
    let format = dwrite.CreateTextFormat(
        family,
        None,
        weight,
        DWRITE_FONT_STYLE_NORMAL,
        DWRITE_FONT_STRETCH_NORMAL,
        size,
        // Decides the font and the shape of Chinese and Japanese characters.
        &windows::core::HSTRING::from(kyse_core::i18n::language().locale()),
    )?;
    format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
    format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
    if ellipsis {
        let sign = dwrite.CreateEllipsisTrimmingSign(&format)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        format.SetTrimming(&trimming, &sign)?;
    }
    Ok(format)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The icons missing from the Windows 10 font, which Windows 11 brings too,
    /// have something to be drawn with.
    #[test]
    fn windows_10_has_every_icon() {
        let source = include_str!("lib.rs");
        let icons: Vec<char> = source
            .split("char = '\\u{")
            .skip(1)
            .filter_map(|s| char::from_u32(u32::from_str_radix(s.split('}').next()?, 16).ok()?))
            .collect();
        assert!(icons.len() > 100, "{}", icons.len());
        let has = unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).unwrap();
            let Some(old) = find_font(&dwrite, w!("Segoe MDL2 Assets")) else { return };
            move |c: char| old.HasCharacter(c as u32).unwrap().as_bool()
        };
        let lost: Vec<char> = icons.into_iter().filter(|&c| !has(c) && (stand_in(c) == '•' || stand_in(c) > '\u{E000}' && !has(stand_in(c)))).collect();
        assert!(lost.is_empty(), "{lost:x?}");
    }
}
