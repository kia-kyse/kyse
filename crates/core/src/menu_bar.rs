//! The Mac-style menu bar: how it looks, which follows the transparent
//! taskbar, and what it says about the window in front.

use crate::config::{BarFace, BarStyle, Config};
use crate::modules::Module;

/// What is around the bar and changes how it looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Around {
    /// Windows' dark mode, the taskbar's.
    pub dark: bool,
    /// The accent color, `0xRRGGBB`.
    pub accent: u32,
    /// How light the wallpaper is behind the bar (0 black, 1 white), if known.
    pub wallpaper: Option<f32>,
    /// There is a maximized window on that display.
    pub maximized: bool,
    /// A rule or a profile asks for the usual taskbar for now.
    pub plain: bool,
}

/// How the bar is painted.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Paint {
    /// Background, `0xRRGGBB`, and how much of it there is (0–1).
    pub color: u32,
    pub opacity: f32,
    /// What is behind is seen blurred.
    pub blur: bool,
    /// White text; if not, black.
    pub light_text: bool,
    /// A line along the bottom.
    pub line: bool,
}

const DARK: u32 = 0x1C1C1C;
const LIGHT: u32 = 0xF0F0F0;
/// Background with the transparent taskbar off: almost all of it.
const USUAL: f32 = 0.88;

impl Config {
    /// The menu bar on or off. The Dock comes with it: it is what windows are
    /// switched with once the taskbar hides.
    pub fn set_menu_bar(&mut self, on: bool) {
        self.menu_bar.enabled = on;
        if on && self.installed(Module::Dock) {
            self.dock.enabled = true;
        }
    }

    /// Whether the Windows taskbar hides. Never without the Dock: there would be
    /// no way to see what is open.
    pub fn hides_taskbar(&self) -> bool {
        self.menu_bar.enabled && self.menu_bar.hide_taskbar && self.dock.enabled
    }
}

/// Whether the transparent taskbar is what decides the look now.
pub fn follows_taskbar(cfg: &Config, around: &Around) -> bool {
    let covered = around.maximized && cfg.bar.normal_when_maximized;
    cfg.bar.enabled && cfg.installed(Module::TaskbarLook) && !around.plain && !covered
}

/// The look of the bar: that of the transparent taskbar if it is on, and the
/// Windows theme's if not.
pub fn paint(cfg: &Config, face: BarFace, around: &Around) -> Paint {
    let bar = &cfg.bar;
    if !follows_taskbar(cfg, around) {
        let color = if around.dark { DARK } else { LIGHT };
        return Paint { color, opacity: USUAL, blur: false, light_text: around.dark, line: true };
    }
    let color = face.color.rgb().unwrap_or(around.accent) & 0xFF_FFFF;
    let strength = face.opacity.min(100) as f32 / 100.0;
    let (opacity, blur) = match face.style {
        BarStyle::Clear => (0.0, false),
        BarStyle::Tint => (strength, false),
        BarStyle::Acrylic => (strength, true),
    };
    // Without knowing the wallpaper, as if it were what suits the theme.
    let behind = around.wallpaper.unwrap_or(if around.dark { 0.0 } else { 1.0 });
    Paint { color, opacity, blur, light_text: white_reads_better(color, opacity, behind), line: !bar.hide_line }
}

/// Whether white text reads better than black on a color laid over something
/// this light.
fn white_reads_better(color: u32, opacity: f32, behind: f32) -> bool {
    let gray = to_srgb(behind.clamp(0.0, 1.0));
    let channel = |shift: u32| to_linear(((color >> shift) & 0xFF) as f32 / 255.0 * opacity + gray * (1.0 - opacity));
    // Both contrasts are the same at 0.179.
    luminance(channel(16), channel(8), channel(0)) <= 0.179
}

fn luminance(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// How light a solid color is (0–1).
pub fn lightness(rgb: u32) -> f32 {
    let channel = |shift: u32| to_linear(((rgb >> shift) & 0xFF) as f32 / 255.0);
    luminance(channel(16), channel(8), channel(0))
}

/// How the wallpaper is placed on the screen, as in Windows' settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fit {
    Fill,
    Contain,
    Stretch,
    Center,
    Tile,
}

/// The part of the image behind a bar this tall at the top of the screen, from 0
/// to 1: left, top, right and bottom. `None`: there is no image there, only the
/// background color.
pub fn behind(image: (u32, u32), screen: (u32, u32), bar: u32, fit: Fit) -> Option<[f32; 4]> {
    let ((iw, ih), (sw, sh), bar) = (
        (image.0.max(1) as f32, image.1.max(1) as f32),
        (screen.0.max(1) as f32, screen.1.max(1) as f32),
        bar as f32,
    );
    // Its size on the screen, and where it starts.
    let ((w, h), centered) = match fit {
        Fit::Stretch => ((sw, sh), true),
        Fit::Fill => {
            let k = (sw / iw).max(sh / ih);
            ((iw * k, ih * k), true)
        }
        Fit::Contain => {
            let k = (sw / iw).min(sh / ih);
            ((iw * k, ih * k), true)
        }
        Fit::Center => ((iw, ih), true),
        Fit::Tile => ((iw, ih), false),
    };
    let (x, y) = if centered { ((sw - w) / 2.0, (sh - h) / 2.0) } else { (0.0, 0.0) };
    if y >= bar {
        return None;
    }
    let part = |from: f32, to: f32, size: f32| ((from / size).clamp(0.0, 1.0), (to / size).clamp(0.0, 1.0));
    let ((left, right), (top, bottom)) = (part(-x, sw - x, w), part(-y, bar - y, h));
    (right > left && bottom > top).then_some([left, top, right, bottom])
}

/// How light that part of an image is (0–1). `pixels` is BGRA, `width` across.
pub fn lightness_of(pixels: &[u8], width: usize, part: [f32; 4]) -> Option<f32> {
    if width == 0 || pixels.len() < width * 4 {
        return None;
    }
    let height = pixels.len() / (width * 4);
    // At least one row and one column.
    let span = |from: f32, to: f32, size: usize| {
        let start = ((from * size as f32) as usize).min(size - 1);
        start..((to * size as f32).ceil() as usize).clamp(start + 1, size)
    };
    let (mut sum, mut count) = (0.0f64, 0u32);
    for y in span(part[1], part[3], height) {
        for x in span(part[0], part[2], width) {
            let p = &pixels[(y * width + x) * 4..][..3];
            sum += f64::from(lightness(u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0])));
            count += 1;
        }
    }
    Some((sum / f64::from(count)) as f32)
}

/// The window's title without the name of the app, which goes right before it:
/// "Notes.txt - Notepad" is "Notes.txt" next to "Notepad". Empty if there is
/// nothing left.
pub fn title_beside(title: &str, app: &str) -> String {
    // Edge hides a character inside its own name.
    let title: String = title.chars().filter(|c| !matches!(c, '\u{200B}'..='\u{200F}' | '\u{FEFF}')).collect();
    let title = title.trim();
    let app = crate::fold(app.trim());
    // "Chrome" and "Google Chrome" are the same.
    let short = |part: &str| part.chars().count() > 2 && (part == app || app.ends_with(&format!(" {part}")));
    let is_app = |part: &str| {
        let part = crate::fold(part.trim());
        short(&part) || part.ends_with(&format!(" {app}"))
    };
    if app.is_empty() {
        return title.to_string();
    }
    if short(&crate::fold(title)) {
        return String::new();
    }
    for dash in [" - ", " — ", " – ", " | "] {
        if let Some((rest, _)) = title.rsplit_once(dash).filter(|(_, last)| is_app(last)) {
            return rest.trim().to_string();
        }
        if let Some((_, rest)) = title.split_once(dash).filter(|(first, _)| is_app(first)) {
            return rest.trim().to_string();
        }
    }
    title.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::LauncherColor;

    const NIGHT: Around = Around { dark: true, accent: 0x0078D4, wallpaper: Some(0.02), maximized: false, plain: false };

    fn with_bar(style: BarStyle, color: LauncherColor, opacity: u32) -> Config {
        let mut c = Config::default();
        c.bar.enabled = true;
        (c.bar.style, c.bar.color, c.bar.opacity) = (style, color, opacity);
        c
    }

    fn look(c: &Config, around: Around) -> Paint {
        paint(c, c.bar.face(None), &around)
    }

    #[test]
    fn it_starts_off_and_brings_the_dock() {
        let mut c = Config::default();
        assert!(!c.menu_bar.enabled && !c.hides_taskbar());
        c.set_menu_bar(true);
        assert!(c.dock.enabled && c.hides_taskbar());
        // Without the Dock, the taskbar stays.
        c.dock.enabled = false;
        assert!(!c.hides_taskbar());
        c.dock.enabled = true;
        c.menu_bar.hide_taskbar = false;
        assert!(!c.hides_taskbar());
        // Turning it off leaves the Dock as it was.
        c.set_menu_bar(false);
        assert!(c.dock.enabled && !c.hides_taskbar());
        // Whoever removed the Dock doesn't get it back.
        let mut c = Config::default();
        c.set_installed(Module::Dock, false);
        c.set_menu_bar(true);
        assert!(c.menu_bar.enabled && !c.dock.enabled && !c.hides_taskbar());
    }

    #[test]
    fn without_the_transparent_taskbar_it_follows_the_theme() {
        let c = Config::default();
        let dark = look(&c, NIGHT);
        assert!(dark.light_text && dark.opacity > 0.8 && !dark.blur);
        let light = look(&c, Around { dark: false, ..NIGHT });
        assert!(!light.light_text && light.color == LIGHT);
    }

    #[test]
    fn it_follows_the_transparent_taskbar() {
        let c = with_bar(BarStyle::Clear, LauncherColor::Black, 40);
        assert_eq!(look(&c, NIGHT).opacity, 0.0);
        let c = with_bar(BarStyle::Tint, LauncherColor::Accent, 50);
        let p = look(&c, NIGHT);
        assert_eq!((p.color, p.opacity, p.blur, p.line), (0x0078D4, 0.5, false, false));
        let c = with_bar(BarStyle::Acrylic, LauncherColor::White, 30);
        let p = look(&c, NIGHT);
        assert_eq!((p.color, p.blur), (0xFFFFFF, true));
    }

    #[test]
    fn the_text_is_the_one_that_reads() {
        let c = with_bar(BarStyle::Clear, LauncherColor::Black, 40);
        assert!(look(&c, NIGHT).light_text);
        assert!(!look(&c, Around { wallpaper: Some(0.8), ..NIGHT }).light_text);
        // The color counts too, more the stronger it is.
        let snow = Around { wallpaper: Some(0.9), ..NIGHT };
        assert!(look(&with_bar(BarStyle::Tint, LauncherColor::Black, 90), snow).light_text);
        assert!(!look(&with_bar(BarStyle::Tint, LauncherColor::Black, 10), snow).light_text);
        assert!(!look(&with_bar(BarStyle::Tint, LauncherColor::White, 90), NIGHT).light_text);
        // Without knowing the wallpaper, the theme's.
        assert!(look(&c, Around { wallpaper: None, ..NIGHT }).light_text);
        assert!(!look(&c, Around { wallpaper: None, dark: false, ..NIGHT }).light_text);
    }

    #[test]
    fn the_usual_look_comes_back_when_the_taskbars_does() {
        let mut c = with_bar(BarStyle::Clear, LauncherColor::Black, 40);
        let maximized = Around { maximized: true, ..NIGHT };
        assert_eq!(look(&c, maximized).opacity, 0.0);
        c.bar.normal_when_maximized = true;
        assert!(look(&c, maximized).opacity > 0.8 && look(&c, NIGHT).opacity == 0.0);
        assert!(look(&c, Around { plain: true, ..NIGHT }).opacity > 0.8);
    }

    #[test]
    fn the_strip_behind_the_bar() {
        let screen = (1920, 1080);
        // The same shape: the top 32 of 1080.
        let [l, t, r, b] = behind((3840, 2160), screen, 32, Fit::Fill).unwrap();
        assert!((l, t, r) == (0.0, 0.0, 1.0) && (b - 32.0 / 1080.0).abs() < 1e-4);
        // Taller: the top is cut off.
        let [_, t, _, b] = behind((1000, 1000), screen, 32, Fit::Fill).unwrap();
        assert!(t > 0.2 && b > t && b < 0.25);
        // Wider: the sides are.
        let [l, _, r, _] = behind((4000, 1000), screen, 32, Fit::Fill).unwrap();
        assert!(l > 0.2 && r < 0.8);
        // Bands above and below, or a small image in the middle: no image there.
        assert_eq!(behind((4000, 1000), screen, 32, Fit::Contain), None);
        assert_eq!(behind((800, 600), screen, 32, Fit::Center), None);
        assert!(behind((800, 600), screen, 32, Fit::Tile).is_some());
        assert!(behind((0, 0), (0, 0), 0, Fit::Fill).is_none());
    }

    #[test]
    fn only_the_strip_counts() {
        // Four rows: one white and three black.
        let mut pixels = vec![255u8; 4 * 4];
        pixels.extend([0, 0, 0, 255].repeat(12));
        assert!(lightness_of(&pixels, 4, [0.0, 0.0, 1.0, 0.25]).unwrap() > 0.99);
        assert!(lightness_of(&pixels, 4, [0.0, 0.5, 1.0, 1.0]).unwrap() < 0.01);
        // Thinner than a row: it still looks at one.
        assert!(lightness_of(&pixels, 4, [0.0, 0.0, 1.0, 0.01]).unwrap() > 0.99);
        assert_eq!(lightness_of(&[], 4, [0.0, 0.0, 1.0, 1.0]), None);
        assert_eq!(lightness_of(&pixels, 0, [0.0, 0.0, 1.0, 1.0]), None);
    }

    #[test]
    fn the_title_doesnt_repeat_the_app() {
        assert_eq!(title_beside("notes.txt - Notepad", "Notepad"), "notes.txt");
        assert_eq!(title_beside("Kyse - Google Chrome", "Google Chrome"), "Kyse");
        assert_eq!(title_beside("Report - Word", "Microsoft Word"), "Report");
        assert_eq!(title_beside("A tab — Personal — Microsoft\u{200B} Edge", "Microsoft Edge"), "A tab — Personal");
        assert_eq!(title_beside("Discord | #general", "Discord"), "#general");
        assert_eq!(title_beside("Spotify", "Spotify"), "");
        // Hyphens that have nothing to do with it stay.
        assert_eq!(title_beside("Before - After", "Photos"), "Before - After");
        assert_eq!(title_beside("Downloads", ""), "Downloads");
    }
}
