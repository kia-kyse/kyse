//! Tokens de diseño. Todos los colores, radios, tiempos y medidas que se
//! repiten en la UI salen de aquí; los módulos de dibujo no declaran colores.
//!
//! - El panel sigue el modo claro/oscuro de Windows (el de la barra de
//!   tareas, como los menús flotantes del sistema) y usa el color de énfasis
//!   del usuario como único acento: estados activos y selección, nada más.
//! - La isla y el botón de ajustes son siempre negros: es su identidad.

use std::sync::atomic::{AtomicBool, Ordering};

use windows::core::w;
use windows::UI::ViewManagement::{UIColorType, UISettings};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::Graphics::Gdi::{
    GetSysColor, COLOR_BTNFACE, COLOR_GRAYTEXT, COLOR_HIGHLIGHT, COLOR_HIGHLIGHTTEXT, COLOR_WINDOW, COLOR_WINDOWTEXT,
    SYS_COLOR_INDEX,
};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::{
    SystemParametersInfoW, SPI_GETCLIENTAREAANIMATION, SPI_GETHIGHCONTRAST, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS,
};

use crate::gfx::{color, rgba, Color};

// ---------------------------------------------------------------------------
// Medidas (DIPs). Ritmo de 4 px.

pub mod size {
    /// Radio del panel. Los controles de dentro usan `RADIUS_CONTROL`.
    pub const RADIUS_PANEL: f32 = 12.0;
    pub const RADIUS_CONTROL: f32 = 6.0;
    pub const ROW: f32 = 48.0;
    pub const FOCUS_WIDTH: f32 = 2.0;
}

// ---------------------------------------------------------------------------
// Movimiento: "Efectos de animación" de Windows (Accesibilidad → Efectos visuales).

static REDUCED_MOTION: AtomicBool = AtomicBool::new(false);
static NO_ANIMATIONS: AtomicBool = AtomicBool::new(false);

/// `true` si el usuario desactivó las animaciones de Windows (o las de Kyse,
/// en Ajustes): los resortes y fundidos llegan a su destino en el acto y nada
/// se mueve en bucle.
pub fn reduced_motion() -> bool {
    REDUCED_MOTION.load(Ordering::Relaxed) || NO_ANIMATIONS.load(Ordering::Relaxed)
}

/// Animaciones de Kyse (Ajustes › Apariencia).
pub fn set_animations(on: bool) {
    NO_ANIMATIONS.store(!on, Ordering::Relaxed);
}

/// Vuelve a leer la preferencia. Devuelve `true` si cambió.
pub fn refresh_motion() -> bool {
    let mut enabled = windows::Win32::Foundation::BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(&mut enabled as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    let reduced = read.is_ok() && !enabled.as_bool();
    REDUCED_MOTION.swap(reduced, Ordering::Relaxed) != reduced
}

// ---------------------------------------------------------------------------
// Isla y botón de ajustes (siempre oscuros)

pub mod island {
    use super::*;

    pub const FILL: Color = color(0.03, 0.03, 0.035);
    pub const FILL_HOVER: Color = color(0.15, 0.15, 0.16);
    pub const BORDER: Color = rgba_const(1.0, 1.0, 1.0, 0.08);
    pub const BORDER_HOVER: Color = rgba_const(1.0, 1.0, 1.0, 0.22);
    pub const TEXT: Color = color(1.0, 1.0, 1.0);
    /// Artista, fecha, nombre de la app: ≥ 7:1 sobre `FILL`.
    pub const TEXT_SECONDARY: Color = rgba_const(1.0, 1.0, 1.0, 0.66);
    pub const ON_LIGHT: Color = color(0.0, 0.0, 0.0);
    pub const CONTROL: Color = rgba_const(1.0, 1.0, 1.0, 0.10);
    /// Ecualizador mientras suena algo.
    pub const PLAYING: Color = color(0.36, 0.87, 0.52);
    /// Estado "mantener despierto" en el botón de ajustes.
    pub const AWAKE: Color = color(1.0, 0.74, 0.25);
    /// Indicadores de privacidad, como en iOS: micrófono naranja, cámara verde.
    pub const MICROPHONE: Color = color(1.0, 0.62, 0.04);
    pub const CAMERA: Color = color(0.19, 0.82, 0.35);

    /// Tinte del icono de un aviso según lo que comunica.
    pub fn toast_tint(icon: char) -> Color {
        match icon {
            crate::glyph::WARNING => color(1.0, 0.74, 0.25),
            crate::glyph::CLOSE => color(1.0, 0.55, 0.52),
            crate::glyph::CHECK | crate::glyph::SUN | crate::glyph::COFFEE => color(0.36, 0.87, 0.52),
            crate::glyph::MICROPHONE => MICROPHONE,
            crate::glyph::CAMERA => CAMERA,
            crate::glyph::HEADPHONES => color(0.45, 0.72, 1.0),
            _ => color(0.85, 0.85, 0.88),
        }
    }
}

const fn rgba_const(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}

// ---------------------------------------------------------------------------
// Panel (sigue el tema del sistema)

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
    pub surface: Color,
    /// Segundo neutro: pie del panel.
    pub layer: Color,
    pub stroke: Color,
    pub shadow: Color,
    pub divider: Color,
    pub text: Color,
    pub text_secondary: Color,
    pub text_tertiary: Color,
    pub text_disabled: Color,
    pub hover: Color,
    pub pressed: Color,
    /// Fondo de controles (miniaturas de pantalla).
    pub control: Color,
    pub control_strong: Color,
    /// Interruptor apagado: contorno y bolita.
    pub toggle_off: Color,
    pub accent: Color,
    pub on_accent: Color,
    pub danger: Color,
    pub focus: Color,
}

impl Palette {
    /// Valores de Fluent (Windows 11) para cada modo.
    pub(crate) fn new(dark: bool, accent: Color) -> Self {
        if dark {
            Self {
                dark,
                surface: color(0.172, 0.172, 0.172),
                layer: color(0.125, 0.125, 0.125),
                stroke: rgba(1.0, 1.0, 1.0, 0.09),
                shadow: rgba(0.0, 0.0, 0.0, 0.26),
                divider: rgba(1.0, 1.0, 1.0, 0.084),
                text: color(1.0, 1.0, 1.0),
                text_secondary: rgba(1.0, 1.0, 1.0, 0.786),
                text_tertiary: rgba(1.0, 1.0, 1.0, 0.62),
                text_disabled: rgba(1.0, 1.0, 1.0, 0.363),
                hover: rgba(1.0, 1.0, 1.0, 0.061),
                pressed: rgba(1.0, 1.0, 1.0, 0.04),
                control: rgba(1.0, 1.0, 1.0, 0.07),
                control_strong: rgba(0.0, 0.0, 0.0, 0.32),
                toggle_off: rgba(1.0, 1.0, 1.0, 0.62),
                accent,
                on_accent: color(0.0, 0.0, 0.0),
                danger: color(1.0, 0.6, 0.643),
                focus: color(1.0, 1.0, 1.0),
            }
        } else {
            Self {
                dark,
                surface: color(0.988, 0.988, 0.988),
                layer: color(0.953, 0.953, 0.953),
                stroke: rgba(0.0, 0.0, 0.0, 0.09),
                shadow: rgba(0.0, 0.0, 0.0, 0.14),
                divider: rgba(0.0, 0.0, 0.0, 0.08),
                text: rgba(0.0, 0.0, 0.0, 0.896),
                text_secondary: rgba(0.0, 0.0, 0.0, 0.62),
                text_tertiary: rgba(0.0, 0.0, 0.0, 0.56),
                text_disabled: rgba(0.0, 0.0, 0.0, 0.361),
                hover: rgba(0.0, 0.0, 0.0, 0.037),
                pressed: rgba(0.0, 0.0, 0.0, 0.024),
                control: rgba(0.0, 0.0, 0.0, 0.055),
                control_strong: rgba(0.0, 0.0, 0.0, 0.16),
                toggle_off: rgba(0.0, 0.0, 0.0, 0.56),
                accent,
                on_accent: color(1.0, 1.0, 1.0),
                danger: color(0.769, 0.169, 0.11),
                focus: rgba(0.0, 0.0, 0.0, 0.896),
            }
        }
    }

    /// Un tema de colores: los neutros salen de su texto, y lo que no se
    /// leería bien sobre su fondo se acerca a él.
    fn themed(c: &kyse_core::ThemeColors, accent: Option<Color>) -> Self {
        let (surface, layer, text) = (hex(c.surface), hex(c.layer), hex(c.text));
        let soft = |a: f32| Color { a, ..text };
        let readable = |fg: Color| legible(legible(fg, surface, text, 4.5), layer, text, 4.5);
        let accent = readable(accent.unwrap_or(hex(c.accent)));
        let black = color(0.0, 0.0, 0.0);
        let white = color(1.0, 1.0, 1.0);
        Self {
            surface,
            layer,
            stroke: soft(0.12),
            divider: soft(0.1),
            text,
            text_secondary: legible(soft(0.8), surface, text, 5.2),
            text_tertiary: legible(soft(0.66), surface, text, 4.8),
            text_disabled: soft(0.4),
            hover: soft(0.07),
            pressed: soft(0.045),
            control: soft(0.08),
            toggle_off: soft(0.66),
            on_accent: if contrast(black, accent) >= contrast(white, accent) { black } else { white },
            danger: readable(hex(c.danger)),
            focus: text,
            ..Self::new(c.dark, accent)
        }
    }

    /// Negro de verdad, para pantallas OLED.
    fn black(accent: Color) -> Self {
        Self { layer: color(0.0, 0.0, 0.0), surface: color(0.066, 0.066, 0.066), ..Self::new(true, accent) }
    }

    /// Lo que se enseña junto a cada tema o color en su lista: el fondo y el color.
    pub(crate) fn preview(theme: kyse_core::UiTheme, accent: kyse_core::AccentColor) -> (Color, Color) {
        let p = Self::with(&kyse_core::AppearanceConfig { theme, accent, ..Default::default() });
        (p.layer, p.accent)
    }

    /// Modo y color de énfasis de Windows, o lo elegido en Ajustes › Apariencia
    /// (los colores de contraste alto, si hay un tema así activo).
    pub fn with(appearance: &kyse_core::AppearanceConfig) -> Self {
        use kyse_core::UiTheme;
        if high_contrast() {
            return Self::high_contrast();
        }
        let dark = match appearance.theme {
            UiTheme::System => !system_uses_light_theme(),
            UiTheme::Light => false,
            theme => match theme.colors() {
                Some(c) => return Self::themed(&c, appearance.accent.rgb(c.dark).map(hex)),
                None => true,
            },
        };
        let accent = appearance.accent.rgb(dark).map_or_else(|| windows_accent(dark), hex);
        if appearance.theme == UiTheme::Black {
            return Self::black(accent);
        }
        Self::new(dark, accent)
    }
}

/// De 0xRRGGBB.
fn hex(rgb: u32) -> Color {
    let ch = |shift: u32| ((rgb >> shift) & 0xFF) as f32 / 255.0;
    color(ch(16), ch(8), ch(0))
}

/// Contraste WCAG de un color (con alfa) sobre un fondo opaco.
fn contrast(fg: Color, bg: Color) -> f32 {
    let blend = |f: f32, b: f32| f * fg.a + b * (1.0 - fg.a);
    let lin = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let lum = |r: f32, g: f32, b: f32| 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    let l1 = lum(blend(fg.r, bg.r), blend(fg.g, bg.g), blend(fg.b, bg.b));
    let l2 = lum(bg.r, bg.g, bg.b);
    (l1.max(l2) + 0.05) / (l1.min(l2) + 0.05)
}

/// `fg`, acercado al color del texto lo justo para leerse sobre `bg`.
fn legible(fg: Color, bg: Color, text: Color, wanted: f32) -> Color {
    (0..=20).map(|i| crate::gfx::mix(fg, text, i as f32 / 20.0)).find(|c| contrast(*c, bg) >= wanted).unwrap_or(text)
}

/// El color de énfasis de Windows, en la variante que contrasta con el modo.
fn windows_accent(dark: bool) -> Color {
    {
        // Como los controles de Windows: énfasis claro sobre oscuro, oscuro sobre claro.
        let (kind, fallback) = if dark {
            (UIColorType::AccentLight2, color(0.376, 0.804, 1.0))
        } else {
            (UIColorType::AccentDark1, color(0.0, 0.373, 0.722))
        };
        UISettings::new()
            .and_then(|s| s.GetColorValue(kind))
            .map(|c| color(c.R as f32 / 255.0, c.G as f32 / 255.0, c.B as f32 / 255.0))
            .unwrap_or(fallback)
    }
}

/// Color de énfasis de Windows en su variante clara (para fondos oscuros).
pub fn accent_on_dark() -> Color {
    UISettings::new()
        .and_then(|s| s.GetColorValue(UIColorType::AccentLight2))
        .map(|c| color(c.R as f32 / 255.0, c.G as f32 / 255.0, c.B as f32 / 255.0))
        .unwrap_or(color(0.376, 0.804, 1.0))
}

impl Palette {
    /// Contraste alto: solo los colores del tema del sistema, opacos, para que
    /// el usuario vea exactamente los que eligió.
    fn high_contrast() -> Self {
        let sys = |index: SYS_COLOR_INDEX| {
            let c = unsafe { GetSysColor(index) };
            color((c & 0xFF) as f32 / 255.0, ((c >> 8) & 0xFF) as f32 / 255.0, ((c >> 16) & 0xFF) as f32 / 255.0)
        };
        let (window, text, gray) = (sys(COLOR_WINDOW), sys(COLOR_WINDOWTEXT), sys(COLOR_GRAYTEXT));
        let (highlight, on_highlight) = (sys(COLOR_HIGHLIGHT), sys(COLOR_HIGHLIGHTTEXT));
        let dark = 0.2126 * window.r + 0.7152 * window.g + 0.0722 * window.b < 0.5;
        Self {
            dark,
            surface: window,
            layer: window,
            stroke: text,
            shadow: rgba(0.0, 0.0, 0.0, 0.0),
            divider: text,
            text,
            text_secondary: text,
            text_tertiary: text,
            text_disabled: gray,
            hover: Color { a: 0.35, ..highlight },
            pressed: Color { a: 0.5, ..highlight },
            control: sys(COLOR_BTNFACE),
            control_strong: window,
            toggle_off: text,
            accent: highlight,
            on_accent: on_highlight,
            danger: text,
            focus: text,
        }
    }
}

/// ¿Hay un tema de contraste alto activo?
pub fn high_contrast() -> bool {
    let mut hc = HIGHCONTRASTW { cbSize: std::mem::size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            hc.cbSize,
            Some(&mut hc as *mut _ as *mut _),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    ok.is_ok() && hc.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// Tamaño del texto de Windows (Accesibilidad › Tamaño del texto), de 1 a 2,25.
/// El panel y la ventana de Ajustes lo aplican como zoom: crece todo a la vez
/// y nada se corta.
pub fn text_scale() -> f32 {
    UISettings::new()
        .and_then(|s| s.TextScaleFactor())
        .map(|f| f as f32)
        .unwrap_or(1.0)
        .clamp(1.0, 2.25)
}

/// El idioma de Windows, si Kyse lo habla.
pub fn system_language() -> Option<kyse_core::Language> {
    use windows::Win32::Globalization::GetUserDefaultLocaleName;
    static FOUND: std::sync::OnceLock<Option<kyse_core::Language>> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        let mut name = [0u16; 85];
        let len = unsafe { GetUserDefaultLocaleName(&mut name) }.max(1) as usize;
        kyse_core::Language::from_locale(&String::from_utf16_lossy(&name[..len - 1]))
    })
}

/// `SystemUsesLightTheme`: el tema de la barra de tareas y sus menús.
pub fn system_uses_light_theme() -> bool {
    let mut value = 0u32;
    let mut size = std::mem::size_of::<u32>() as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("SystemUsesLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut value as *mut u32 as *mut _),
            Some(&mut size),
        )
    };
    status.is_ok() && value != 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_meets_wcag_aa_in_both_modes() {
        let plain = [true, false].map(|dark| (format!("dark={dark}"), Palette::new(dark, color(0.4, 0.6, 1.0))));
        let themed = kyse_core::UiTheme::ALL.into_iter().filter_map(|t| Some((format!("{t:?}"), Palette::themed(&t.colors()?, None))));
        let black = ("Black".to_string(), Palette::black(color(0.4, 0.6, 1.0)));
        for (dark, p) in plain.into_iter().chain(themed).chain([black]) {
            for (name, fg) in [("text", p.text), ("secondary", p.text_secondary), ("tertiary", p.text_tertiary)] {
                for bg in [p.surface, p.layer] {
                    let c = contrast(fg, bg);
                    assert!(c >= 4.5, "{name} {dark}: {c:.2}");
                }
            }
            // Contorno del interruptor apagado: contraste no textual ≥ 3:1.
            assert!(contrast(p.toggle_off, p.surface) >= 3.0, "toggle_off {dark}");
        }
    }

    #[test]
    fn colours_of_every_theme_can_be_read() {
        use kyse_core::{AccentColor, UiTheme};
        for theme in UiTheme::ALL {
            let Some(c) = theme.colors() else { continue };
            for accent in AccentColor::ALL {
                let p = Palette::themed(&c, accent.rgb(c.dark).map(hex));
                for (name, fg, bg) in [("énfasis", p.accent, p.surface), ("énfasis", p.accent, p.layer), ("peligro", p.danger, p.surface), ("sobre el énfasis", p.on_accent, p.accent)] {
                    let found = contrast(fg, bg);
                    assert!(found >= 4.5, "{theme:?} {accent:?}: {name} {found:.2}");
                }
            }
            // Un tema claro es claro.
            assert_eq!(contrast(color(1.0, 1.0, 1.0), hex(c.surface)) > contrast(color(0.0, 0.0, 0.0), hex(c.surface)), c.dark, "{theme:?}");
        }
    }

    #[test]
    fn island_text_meets_wcag_aa() {
        assert!(contrast(island::TEXT_SECONDARY, island::FILL) >= 4.5);
    }
}
