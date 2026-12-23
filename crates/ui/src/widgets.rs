//! Controles dibujados que comparten el panel rápido y la ventana de Ajustes:
//! interruptor, botón desplegable y su menú, anillo de foco, sombra y la
//! pantalla en miniatura del selector de posición. Solo dibujan; la lógica de
//! clic y foco la lleva cada ventana.

use kyse_core::IslandPosition;

use crate::gfx::{inflate, lines, mix, rect, width, Align, Color, Font, Painter, Rect};
use crate::glyph;
use crate::theme::{size, Palette};

/// Anillo de foco de teclado alrededor de `r`.
pub fn focus_ring(p: &Painter, pal: &Palette, r: Rect) {
    let ring = inflate(r, size::FOCUS_WIDTH);
    p.stroke_round_rect(inflate(ring, -size::FOCUS_WIDTH / 2.0), size::RADIUS_CONTROL + 1.0, pal.focus, 1.0, size::FOCUS_WIDTH);
}

/// Ancho de un botón con icono: el de diseño, o más si la palabra lo pide.
pub fn button_width(label: &str, at_least: f32) -> f32 {
    (width(Font::Body, label) + 22.0 + 20.0).ceil().max(at_least)
}

/// Lo que crece una fila cuando su descripción ocupa dos líneas.
pub const SECOND_LINE: f32 = 14.0;

/// Si la descripción necesita la segunda línea en ese ancho.
pub fn sub_wraps(sub: &str, width: f32) -> bool {
    lines(Font::Caption, sub, width) > 1
}

/// Título y descripción de una fila, centrados en `cy`. La descripción pasa a
/// una segunda línea antes que cortarse.
pub fn row_text(p: &Painter, label: &str, sub: &str, (left, right): (f32, f32), cy: f32, fg: Color, fg_sub: Color) {
    if sub_wraps(sub, right - left) {
        p.text(label, Font::Label, rect(left, cy - 29.0, right, cy - 8.0), Align::Left, fg, 1.0);
        p.paragraph(sub, Font::Caption, rect(left, cy - 6.0, right, cy + 28.0), fg_sub, 1.0);
    } else {
        p.text(label, Font::Label, rect(left, cy - 20.0, right, cy + 1.0), Align::Left, fg, 1.0);
        p.text(sub, Font::Caption, rect(left, cy + 2.0, right, cy + 20.0), Align::Left, fg_sub, 1.0);
    }
}

/// Botón desplegable de Fluent: valor y chevron dentro de un control.
pub fn dropdown(p: &Painter, pal: &Palette, field: Rect, value: &str, enabled: bool, open: bool) {
    let fg_value = if enabled { pal.text_secondary } else { pal.text_disabled };
    p.fill_round_rect(field, size::RADIUS_CONTROL, pal.control, 1.0);
    p.stroke_round_rect(inflate(field, -0.5), size::RADIUS_CONTROL - 0.5, if open { pal.accent } else { pal.stroke }, 1.0, 1.0);
    let fg = if enabled { pal.text } else { pal.text_disabled };
    p.text(value, Font::Body, rect(field.left + 10.0, field.top, field.right - 30.0, field.bottom), Align::Left, fg, 1.0);
    let chevron = if open { glyph::CHEVRON_UP } else { glyph::CHEVRON_DOWN };
    p.text(&chevron.to_string(), Font::IconSmall, rect(field.right - 28.0, field.top, field.right - 8.0, field.bottom), Align::Center, fg_value, 1.0);
}

/// Botón secundario de Fluent: icono y texto dentro de un control.
pub fn button(p: &Painter, pal: &Palette, r: Rect, icon: char, label: &str, hovered: bool) {
    p.fill_round_rect(r, size::RADIUS_CONTROL, if hovered { pal.control_strong } else { pal.control }, 1.0);
    p.stroke_round_rect(inflate(r, -0.5), size::RADIUS_CONTROL - 0.5, pal.stroke, 1.0, 1.0);
    let total = 16.0 + 6.0 + p.measure(Font::Body, label);
    let start = (r.left + r.right) / 2.0 - total / 2.0;
    p.text(&icon.to_string(), Font::IconSmall, rect(start, r.top, start + 16.0, r.bottom), Align::Center, pal.text, 1.0);
    p.text(label, Font::Body, rect(start + 22.0, r.top, r.right, r.bottom), Align::Left, pal.text, 1.0);
}

/// Menú desplegable abierto: caja con sombra y una fila por opción, con la
/// marca de Fluent (barrita de énfasis y check) en la elegida.
#[allow(clippy::too_many_arguments)]
pub fn menu(
    p: &Painter,
    pal: &Palette,
    r: Rect,
    rows: &[Rect],
    labels: &[String],
    selected: usize,
    highlight: Option<usize>,
    keyboard: bool,
    alpha: f32,
    // Fondo y color de la muestra que lleva cada opción, si lleva.
    sample: impl Fn(usize) -> Option<(Color, Color)>,
) {
    let radius = size::RADIUS_PANEL - 4.0;
    shadow(p, pal, r, radius, 0.5 * alpha);
    p.fill_round_rect(r, radius, pal.surface, 1.0);
    p.stroke_round_rect(inflate(r, -0.5), radius - 0.5, pal.stroke, 1.0, 1.0);
    for (i, (label, row)) in labels.iter().zip(rows).enumerate() {
        if highlight == Some(i) {
            p.fill_round_rect(*row, size::RADIUS_CONTROL, pal.hover, 1.0);
            if keyboard {
                focus_ring(p, pal, *row);
            }
        }
        if i == selected {
            let cy = (row.top + row.bottom) / 2.0;
            p.fill_round_rect(rect(row.left, cy - 8.0, row.left + 3.0, cy + 8.0), 1.5, pal.accent, 1.0);
            p.text(&glyph::CHECK.to_string(), Font::IconSmall, rect(row.left + 8.0, row.top, row.left + 30.0, row.bottom), Align::Center, pal.accent, 1.0);
        }
        let mut right = row.right - 10.0;
        if let Some((ground, dot)) = sample(i) {
            let (cx, cy) = (row.right - 20.0, (row.top + row.bottom) / 2.0);
            let around = rect(cx - 9.0, cy - 9.0, cx + 9.0, cy + 9.0);
            p.fill_round_rect(around, 9.0, ground, 1.0);
            p.stroke_round_rect(inflate(around, -0.5), 8.5, pal.toggle_off, 1.0, 0.6);
            p.fill_circle(cx, cy, 5.0, dot, 1.0);
            right -= 28.0;
        }
        p.text(label, Font::Body, rect(row.left + 36.0, row.top, right, row.bottom), Align::Left, pal.text, 1.0);
    }
}

/// Sombra difusa y desplazada hacia abajo, como los menús de Windows 11.
pub fn shadow(p: &Painter, pal: &Palette, r: Rect, radius: f32, strength: f32) {
    for i in 1..=10 {
        let t = i as f32 / 10.0;
        let grow = t * 22.0 * strength;
        let s = rect(r.left - grow, r.top - grow + 6.0 * t, r.right + grow, r.bottom + grow + 8.0 * t);
        p.fill_round_rect(s, radius + grow, pal.shadow, 0.16 * (1.0 - t).powi(2));
    }
}

/// Interruptor de Fluent: contorno apagado, relleno de énfasis encendido.
pub fn toggle_switch(p: &Painter, pal: &Palette, t: Rect, k: f32, enabled: bool) {
    let r = (t.bottom - t.top) / 2.0;
    let cy = t.top + r;
    let (on_fill, off, knob_on) = if enabled {
        (pal.accent, pal.toggle_off, pal.on_accent)
    } else {
        (pal.text_disabled, pal.text_disabled, pal.surface)
    };
    p.stroke_round_rect(inflate(t, -0.5), r - 0.5, off, 1.0 - k, 1.0);
    p.fill_round_rect(t, r, on_fill, k);
    let knob: Color = mix(off, knob_on, k);
    let travel = (t.right - t.left) - 2.0 * r;
    p.fill_circle(t.left + r + k * travel, cy, 5.0 + k, knob, 1.0);
}

/// Slider de Windows 11: barra con la parte hecha en énfasis y un pomo
/// blanco con el centro de color, que crece al señalarlo o arrastrarlo.
pub fn slider(p: &Painter, pal: &Palette, track: Rect, t: f32, enabled: bool, active: bool) {
    let t = t.clamp(0.0, 1.0);
    let r = (track.bottom - track.top) / 2.0;
    let cy = track.top + r;
    let x = track.left + (track.right - track.left) * t;
    let fill = if enabled { pal.accent } else { pal.text_disabled };
    p.fill_round_rect(track, r, pal.control_strong, 1.0);
    if x - track.left > 0.5 {
        p.fill_round_rect(rect(track.left, track.top, x.max(track.left + 2.0 * r), track.bottom), r, fill, 1.0);
    }
    p.fill_circle(x, cy, 10.0, pal.surface, 1.0);
    p.stroke_round_rect(rect(x - 9.5, cy - 9.5, x + 9.5, cy + 9.5), 9.5, pal.stroke, 1.0, 1.0);
    p.fill_circle(x, cy, if active && enabled { 6.0 } else { 5.0 }, fill, 1.0);
}

/// Pantalla en miniatura con la isla donde quedaría.
pub fn position_preview(p: &Painter, pal: &Palette, s: Rect, pos: IslandPosition, selected: bool, hovered: bool, enabled: bool) {
    let r = size::RADIUS_CONTROL;
    p.fill_round_rect(s, r, pal.control, 1.0);
    if hovered {
        p.fill_round_rect(s, r, pal.hover, 1.0);
    }
    // Barra de tareas.
    let bar = rect(s.left, s.bottom - 9.0, s.right, s.bottom);
    p.push_clip(bar);
    p.fill_round_rect(s, r, pal.control_strong, 1.0);
    p.pop_clip();

    let pill = match pos {
        IslandPosition::TopLeft => rect(s.left + 6.0, s.top + 6.0, s.left + 26.0, s.top + 12.0),
        IslandPosition::TopCenter => {
            let cx = (s.left + s.right) / 2.0;
            rect(cx - 10.0, s.top + 6.0, cx + 10.0, s.top + 12.0)
        }
        IslandPosition::TopRight => rect(s.right - 26.0, s.top + 6.0, s.right - 6.0, s.top + 12.0),
        IslandPosition::TaskbarLeft => rect(s.left + 5.0, bar.top + 2.0, s.left + 21.0, bar.bottom - 2.0),
    };
    let fill = match (enabled, selected) {
        (false, _) => pal.text_disabled,
        (true, true) => pal.accent,
        (true, false) => pal.text_secondary,
    };
    p.fill_round_rect(pill, (pill.bottom - pill.top) / 2.0, fill, 1.0);

    if selected {
        p.stroke_round_rect(inflate(s, -1.0), r - 1.0, pal.accent, 1.0, 2.0);
    } else {
        p.stroke_round_rect(inflate(s, -0.5), r - 0.5, pal.stroke, 1.0, 1.0);
    }
}
