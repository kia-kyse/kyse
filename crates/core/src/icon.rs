//! The Kyse logo. The drawings are the SVGs in `assets/`, embedded in the
//! program: here they are read and painted at whatever size is needed (tray,
//! windows, .exe icon). It only understands what those files use: `rect` with
//! corners, `path` with absolute M, L, H, V, C and Z, solid fill and a stroke
//! inside the shape. A hole (the rivet in the handle) goes in the same `path`,
//! and both outlines have to end at their first point.
//!
//! The drawing is an open pocket knife that forms the K: kyse means "knife" in
//! Guarani. When paused, the knife is closed.

/// Each version of the logo and where it goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logo {
    /// In color on cream: the .exe and the windows in light mode.
    Main,
    /// In color on black: the windows in dark mode.
    Dark,
    /// Black without background: tray with a light taskbar.
    Black,
    /// White without background: tray with a dark taskbar, and the taskbar button.
    White,
    /// The closed knife: Kyse paused.
    Paused,
}

impl Logo {
    pub const ALL: [Self; 5] = [Self::Main, Self::Dark, Self::Black, Self::White, Self::Paused];

    fn svg(self) -> &'static str {
        match self {
            Self::Main => include_str!("../../../assets/main.svg"),
            Self::Dark => include_str!("../../../assets/dark.svg"),
            Self::Black => include_str!("../../../assets/black.svg"),
            Self::White => include_str!("../../../assets/white.svg"),
            Self::Paused => include_str!("../../../assets/paused.svg"),
        }
    }

    /// RGBA pixels (alpha not premultiplied) of `n`×`n`. `tint` changes the color
    /// of everything (for the pause on a light taskbar).
    pub fn rgba(self, n: u32, tint: Option<[u8; 3]>) -> Vec<u8> {
        render(self.svg(), n, tint)
    }

    /// The pieces of the drawing, back to front, on a canvas of 128: each with its
    /// outline and its color (the installer opens the knife).
    pub fn pieces(self) -> Vec<(Vec<(f32, f32)>, [u8; 3])> {
        parse(self.svg()).2.into_iter().filter(|s| s.inner.is_none()).map(|s| (s.points, s.color)).collect()
    }

    /// Premultiplied BGRA, the way Direct2D and GDI want it.
    pub fn bgra_premultiplied(self, n: u32, tint: Option<[u8; 3]>) -> Vec<u8> {
        let mut px = self.rgba(n, tint);
        for c in px.as_chunks_mut::<4>().0 {
            let a = c[3] as u32;
            let m = |v: u8| ((v as u32 * a + 127) / 255) as u8;
            (c[0], c[1], c[2]) = (m(c[2]), m(c[1]), m(c[0]));
        }
        px
    }
}

/// Samples per side of each pixel (4×4).
const SAMPLES: usize = 4;

struct Shape {
    points: Vec<(f32, f32)>,
    color: [u8; 3],
    /// Inner stroke of this width; `None` is a fill.
    inner: Option<f32>,
}

impl Shape {
    fn covers(&self, p: (f32, f32)) -> bool {
        inside(&self.points, p) && self.inner.is_none_or(|w| edge_distance(&self.points, p) <= w)
    }

    /// Left, top, right and bottom.
    fn bounds(&self) -> (f32, f32, f32, f32) {
        self.points.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, p| (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1)))
    }
}

fn render(svg: &str, n: u32, tint: Option<[u8; 3]>) -> Vec<u8> {
    let (w, h, shapes) = parse(svg);
    // It fits whole and centered.
    let scale = n as f32 / w.max(h);
    let (dx, dy) = ((n as f32 - w * scale) / 2.0, (n as f32 - h * scale) / 2.0);
    let shapes: Vec<Shape> = shapes
        .into_iter()
        .map(|s| Shape {
            points: s.points.iter().map(|&(x, y)| (x * scale + dx, y * scale + dy)).collect(),
            color: tint.unwrap_or(s.color),
            // At small sizes, the outline doesn't go below one pixel.
            inner: s.inner.map(|w| (w * scale).max(1.0)),
        })
        .collect();
    let shapes: Vec<(Shape, (f32, f32, f32, f32))> = shapes
        .into_iter()
        .map(|s| {
            let b = s.bounds();
            (s, b)
        })
        .collect();
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n as usize {
        for x in 0..n as usize {
            let mut sum = [0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let p = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32, y as f32 + (sy as f32 + 0.5) / SAMPLES as f32);
                    // The last shape that covers it is the one on top.
                    let hit = shapes.iter().rev().find(|(s, b)| p.0 >= b.0 && p.0 <= b.2 && p.1 >= b.1 && p.1 <= b.3 && s.covers(p));
                    if let Some((s, _)) = hit {
                        for (total, c) in sum.iter_mut().zip(s.color) {
                            *total += c as f32;
                        }
                        sum[3] += 1.0;
                    }
                }
            }
            let count = sum[3].max(1.0);
            let alpha = sum[3] / (SAMPLES * SAMPLES) as f32;
            out.extend([sum[0] / count, sum[1] / count, sum[2] / count, alpha * 255.0].map(|v| v.round() as u8));
        }
    }
    out
}

fn inside(points: &[(f32, f32)], (x, y): (f32, f32)) -> bool {
    let mut odd = false;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let ((xi, yi), (xj, yj)) = (points[i], points[j]);
        if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
            odd = !odd;
        }
        j = i;
    }
    odd
}

fn edge_distance(points: &[(f32, f32)], (x, y): (f32, f32)) -> f32 {
    let mut best = f32::MAX;
    let mut j = points.len() - 1;
    for i in 0..points.len() {
        let ((ax, ay), (bx, by)) = (points[j], points[i]);
        let (vx, vy) = (bx - ax, by - ay);
        let len = vx * vx + vy * vy;
        let t = if len > 0.0 { (((x - ax) * vx + (y - ay) * vy) / len).clamp(0.0, 1.0) } else { 0.0 };
        best = best.min((x - ax - t * vx).hypot(y - ay - t * vy));
        j = i;
    }
    best
}

fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let start = tag.find(&format!(" {name}=\""))? + name.len() + 3;
    tag[start..].split('"').next()
}

fn color(text: &str) -> Option<[u8; 3]> {
    match text {
        "black" => Some([0, 0, 0]),
        "white" => Some([255, 255, 255]),
        hex => {
            let v = u32::from_str_radix(hex.strip_prefix('#')?, 16).ok()?;
            Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
        }
    }
}

fn parse(svg: &str) -> (f32, f32, Vec<Shape>) {
    let num = |tag: &str, name: &str| attr(tag, name).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    let (mut w, mut h) = (1.0, 1.0);
    let mut shapes = Vec::new();
    let mut in_mask = false;
    for tag in svg.split('<').skip(1) {
        if tag.starts_with("svg") {
            (w, h) = (num(tag, "width"), num(tag, "height"));
        } else if tag.starts_with("mask") {
            in_mask = true;
        } else if tag.starts_with("/mask") {
            in_mask = false;
        } else if tag.starts_with("rect") {
            if let Some(c) = attr(tag, "fill").and_then(color) {
                shapes.push(Shape { points: round_rect(num(tag, "width"), num(tag, "height"), num(tag, "rx")), color: c, inner: None });
            }
        } else if tag.starts_with("path") && !in_mask {
            let Some(points) = attr(tag, "d").map(flatten).filter(|p| p.len() > 2) else { continue };
            if let Some(c) = attr(tag, "stroke").and_then(color) {
                // The mask leaves only the inner half of the stroke.
                shapes.push(Shape { points, color: c, inner: Some(num(tag, "stroke-width") / 2.0) });
            } else if let Some(c) = attr(tag, "fill").and_then(color) {
                shapes.push(Shape { points, color: c, inner: None });
            }
        }
    }
    (w, h, shapes)
}

fn round_rect(w: f32, h: f32, r: f32) -> Vec<(f32, f32)> {
    let mut out = Vec::new();
    for (cx, cy, from) in [(w - r, r, -90.0f32), (w - r, h - r, 0.0), (r, h - r, 90.0), (r, r, 180.0)] {
        for i in 0..=8 {
            let a = (from + i as f32 * 90.0 / 8.0).to_radians();
            out.push((cx + r * a.cos(), cy + r * a.sin()));
        }
    }
    out
}

/// The path as a polygon; curves, in 24 segments.
fn flatten(d: &str) -> Vec<(f32, f32)> {
    let mut out: Vec<(f32, f32)> = Vec::new();
    let mut rest = d.trim();
    while let Some(cmd) = rest.chars().next() {
        rest = &rest[cmd.len_utf8()..];
        let end = rest.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(rest.len());
        let n: Vec<f32> = rest[..end].split([' ', ',']).filter_map(|v| v.parse().ok()).collect();
        rest = &rest[end..];
        let (x, y) = out.last().copied().unwrap_or_default();
        match (cmd, n.as_slice()) {
            ('M' | 'L', points) => out.extend(points.as_chunks::<2>().0.iter().map(|p| (p[0], p[1]))),
            ('H', [x, ..]) => out.push((*x, y)),
            ('V', [y, ..]) => out.push((x, *y)),
            ('C', points) => {
                for c in points.as_chunks::<6>().0 {
                    let (x0, y0) = out.last().copied().unwrap_or_default();
                    for i in 1..=24 {
                        let t = i as f32 / 24.0;
                        let u = 1.0 - t;
                        let mix = |a: f32, b: f32, c: f32, d: f32| u * u * u * a + 3.0 * u * u * t * b + 3.0 * u * t * t * c + t * t * t * d;
                        out.push((mix(x0, c[0], c[2], c[4]), mix(y0, c[1], c[3], c[5])));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(px: &[u8], n: usize, x: f32, y: f32) -> [u8; 4] {
        let i = ((y * n as f32) as usize * n + (x * n as f32) as usize) * 4;
        px[i..i + 4].try_into().unwrap()
    }

    #[test]
    fn every_logo_draws_its_colors() {
        for logo in Logo::ALL {
            assert_eq!(logo.rgba(32, None).len(), 32 * 32 * 4);
        }
        let main = Logo::Main.rgba(128, None);
        assert_eq!(at(&main, 128, 0.28, 0.5), [0xE4, 0x48, 0x49, 255], "red handle");
        assert_eq!(at(&main, 128, 0.6, 0.4), [0x15, 0x14, 0x0F, 255], "black blade");
        assert_eq!(at(&main, 128, 0.6, 0.7), [0xFD, 0xAD, 0x10, 255], "yellow blade");
        assert_eq!(at(&main, 128, 0.05, 0.5), [0xFE, 0xF7, 0xE5, 255], "cream background");
        assert_eq!(at(&main, 128, 0.2765, 0.7235), [0xFE, 0xF7, 0xE5, 255], "the background shows through the rivet");
        assert_eq!(main[3], 0, "rounded corner");
        let dark = Logo::Dark.rgba(128, None);
        assert_eq!(at(&dark, 128, 0.05, 0.5), [0x15, 0x14, 0x0F, 255]);
        assert_eq!(at(&dark, 128, 0.6, 0.4), [0xFE, 0xF7, 0xE5, 255], "cream blade");
    }

    #[test]
    fn tray_logos_have_no_background_and_take_a_tint() {
        for (logo, c) in [(Logo::White, 255), (Logo::Black, 0)] {
            let px = logo.rgba(160, None);
            assert_eq!(px[3], 0);
            assert_eq!(at(&px, 160, 0.22, 0.4), [c, c, c, 255], "handle");
            assert_eq!(at(&px, 160, 0.22, 0.72)[3], 0, "the rivet is a hole");
        }
        let paused = Logo::Paused.rgba(160, Some([10, 20, 30]));
        assert_eq!(at(&paused, 160, 0.3, 0.4), [10, 20, 30, 255], "tinted handle");
        assert_eq!(at(&paused, 160, 0.95, 0.1)[3], 0, "the blade is folded away");
    }

    #[test]
    fn masked_strokes_are_hollow() {
        let px = render(r#"<svg width="10" height="10"><path d="M0 0H10V10H0Z" stroke="white" stroke-width="4"/></svg>"#, 10, None);
        assert_eq!(at(&px, 10, 0.05, 0.5), [255, 255, 255, 255], "edge");
        assert_eq!(at(&px, 10, 0.5, 0.5)[3], 0, "hollow inside");
    }
}
