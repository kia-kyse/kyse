//! What is drawn on a capture: arrows, frames, text and covered areas. It works
//! on the pixels, so what is seen while editing is what is saved, and what is
//! covered is no longer in the image.

pub type Point = (f32, f32);
/// Left, top, right and bottom.
pub type Area = [f32; 4];

/// The one between two corners, in any order.
pub fn area(a: Point, b: Point) -> Area {
    [a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1)]
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    Arrow { from: Point, to: Point },
    Frame(Area),
    /// Something private.
    Hide(Area),
    /// Its top left corner. It can have several lines.
    Text { at: Point, text: String },
}

/// Something drawn, in pixels of the original capture.
#[derive(Debug, Clone, PartialEq)]
pub struct Mark {
    pub shape: Shape,
    /// 0xRRGGBB.
    pub color: u32,
    /// Thickness of the lines.
    pub width: f32,
}

impl Mark {
    /// How tall the letters are.
    pub fn letter(&self) -> f32 {
        8.0 + self.width * 4.0
    }

    /// Too small to have been meant: a click with a tremor.
    pub fn is_nothing(&self) -> bool {
        let short = |w: f32, h: f32| w.abs() < 4.0 && h.abs() < 4.0;
        match &self.shape {
            Shape::Arrow { from, to } => short(to.0 - from.0, to.1 - from.1),
            Shape::Frame(a) | Shape::Hide(a) => short(a[2] - a[0], a[3] - a[1]),
            Shape::Text { text, .. } => text.trim().is_empty(),
        }
    }
}

/// The part of the capture that stays and what is drawn on it.
#[derive(Debug, Clone, PartialEq)]
pub struct Drawing {
    pub crop: Area,
    pub marks: Vec<Mark>,
}

/// Written letters: how much of each pixel they cover.
pub struct Letters {
    pub w: usize,
    pub h: usize,
    pub cover: Vec<u8>,
}

/// Where the capture is seen: `scale` and the point of it that goes in the corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    pub scale: f32,
    pub corner: Point,
}

impl View {
    pub fn to_canvas(self, p: Point) -> Point {
        ((p.0 - self.corner.0) * self.scale, (p.1 - self.corner.1) * self.scale)
    }

    pub fn to_capture(self, p: Point) -> Point {
        (p.0 / self.scale + self.corner.0, p.1 / self.scale + self.corner.1)
    }

    fn area(self, a: Area) -> Area {
        let (p, q) = (self.to_canvas((a[0], a[1])), self.to_canvas((a[2], a[3])));
        [p.0, p.1, q.0, q.1]
    }
}

/// An image: opaque BGRA, top-down.
#[derive(Debug, Clone, PartialEq)]
pub struct Canvas {
    pub pixels: Vec<u8>,
    pub w: usize,
    pub h: usize,
}

impl Canvas {
    pub fn new(w: usize, h: usize, color: u32) -> Self {
        let [_, r, g, b] = color.to_be_bytes();
        Self { pixels: [b, g, r, 255].repeat(w * h), w, h }
    }

    /// `None` if the pixels don't match the size.
    pub fn from_pixels(pixels: Vec<u8>, w: usize, h: usize) -> Option<Self> {
        (w > 0 && h > 0 && pixels.len() == w * h * 4).then_some(Self { pixels, w, h })
    }

    /// Paints with `cover` (0 to 1) inside `bounds`.
    fn paint(&mut self, bounds: Area, color: u32, cover: impl Fn(f32, f32) -> f32) {
        let (x0, x1) = (bounds[0].floor().max(0.0) as usize, (bounds[2].ceil().max(0.0) as usize).min(self.w));
        let (y0, y1) = (bounds[1].floor().max(0.0) as usize, (bounds[3].ceil().max(0.0) as usize).min(self.h));
        for y in y0..y1 {
            for x in x0..x1 {
                let a = cover(x as f32 + 0.5, y as f32 + 0.5);
                if a > 0.0 {
                    self.blend(x, y, color, a.min(1.0));
                }
            }
        }
    }

    fn blend(&mut self, x: usize, y: usize, color: u32, a: f32) {
        let i = (y * self.w + x) * 4;
        let [_, r, g, b] = color.to_be_bytes();
        for (px, c) in self.pixels[i..i + 3].iter_mut().zip([b, g, r]) {
            *px = (*px as f32 + (c as f32 - *px as f32) * a).round() as u8;
        }
    }

    /// A filled box with round corners.
    pub fn fill(&mut self, area: Area, radius: f32, color: u32) {
        self.paint(area, color, |x, y| 0.5 - box_distance(area, radius, x, y));
    }

    /// The outline of a box, centered on its edge.
    pub fn frame(&mut self, a: Area, radius: f32, width: f32, color: u32) {
        let half = width / 2.0;
        let edge = half + radius + 1.0;
        let out = [a[0] - half - 1.0, a[1] - half - 1.0, a[2] + half + 1.0, a[3] + half + 1.0];
        let cover = |x: f32, y: f32| 0.5 + half - box_distance(a, radius, x, y).abs();
        // Only the four sides: the middle can be almost the whole screen.
        let (top, bottom) = ((a[1] + edge).ceil(), (a[3] - edge).floor());
        let (left, right) = ((a[0] + edge).ceil(), (a[2] - edge).floor());
        if top >= bottom || left >= right {
            return self.paint(out, color, cover);
        }
        self.paint([out[0], out[1], out[2], top], color, cover);
        self.paint([out[0], bottom, out[2], out[3]], color, cover);
        self.paint([out[0], top, left, bottom], color, cover);
        self.paint([right, top, out[2], bottom], color, cover);
    }

    pub fn arrow(&mut self, from: Point, to: Point, width: f32, color: u32) {
        let (dx, dy) = (to.0 - from.0, to.1 - from.1);
        let length = dx.hypot(dy);
        if length < 0.5 {
            return;
        }
        let (ux, uy) = (dx / length, dy / length);
        let head = (width * 4.6).min(length);
        let half = head * 0.48;
        // The line ends inside the head, so its tip stays sharp.
        let end = (length - head * 0.7).max(0.0);
        let line = width / 2.0;
        let cover = |x: f32, y: f32| {
            // Along the arrow and across it.
            let (px, py) = (x - from.0, y - from.1);
            let (along, across) = (px * ux + py * uy, (py * ux - px * uy).abs());
            let shaft = (along - along.clamp(0.0, end)).hypot(across) - line;
            // The triangle: its base and its two sides.
            let slope = head.hypot(half);
            let tip = ((length - head) - along).max((across * head - (length - along) * half) / slope);
            0.5 - shaft.min(tip)
        };
        // Row by row, only next to the line: a diagonal has a huge box around it.
        let reach = half.max(line) + 1.5;
        let (y0, y1) = (from.1.min(to.1) - reach, from.1.max(to.1) + reach);
        for y in y0.floor().max(0.0) as usize..(y1.ceil().max(0.0) as usize).min(self.h) {
            let row = y as f32 + 0.5;
            let at = |line: f32| if dy.abs() < 0.001 { from.0 } else { from.0 + dx * ((line - from.1) / dy).clamp(0.0, 1.0) };
            let (mut a, mut b) = (at(row - reach), at(row + reach));
            if dy.abs() < 0.001 {
                (a, b) = (from.0, to.0);
            }
            self.paint([a.min(b) - reach, y as f32, a.max(b) + reach, y as f32 + 1.0], color, cover);
        }
    }

    /// Covers an area with squares. They only keep its average color: nothing of
    /// what was there can be worked out from them.
    pub fn hide(&mut self, a: Area, scale: f32) {
        let (x0, y0) = (a[0].floor(), a[1].floor());
        let left = x0.max(0.0) as usize;
        let top = y0.max(0.0) as usize;
        let (right, bottom) = ((a[2].ceil().max(0.0) as usize).min(self.w), (a[3].ceil().max(0.0) as usize).min(self.h));
        if left >= right || top >= bottom {
            return;
        }
        let mut sum = [0u64; 3];
        for y in top..bottom {
            for px in self.pixels[(y * self.w + left) * 4..(y * self.w + right) * 4].chunks_exact(4) {
                for (s, c) in sum.iter_mut().zip(px) {
                    *s += *c as u64;
                }
            }
        }
        let count = ((right - left) * (bottom - top)) as u64;
        const CONTRAST: i32 = 26;
        let mean = sum.map(|s| ((s / count) as i32).clamp(CONTRAST, 245 - CONTRAST));
        let side = ((a[2] - a[0]).min(a[3] - a[1]) / 3.0).clamp(6.0 * scale, 24.0 * scale).max(1.0);
        for y in top..bottom {
            for x in left..right {
                let (column, row) = (((x as f32 - x0) / side) as u32, ((y as f32 - y0) / side) as u32);
                // Always the same for each square, whatever is under it.
                let mut n = column.wrapping_mul(0x9E37_79B1) ^ row.wrapping_mul(0x85EB_CA77);
                n = (n ^ n >> 15).wrapping_mul(0x2C1B_3C6D);
                n ^= n >> 13;
                let shade = (n % (2 * CONTRAST as u32 + 1)) as i32 - CONTRAST;
                let i = (y * self.w + x) * 4;
                for (px, m) in self.pixels[i..i + 3].iter_mut().zip(mean) {
                    *px = (m + shade) as u8;
                }
            }
        }
    }

    /// Letters with a thin edge around them, to be read over anything.
    pub fn write(&mut self, at: Point, letters: &Letters, color: u32, edge: f32) {
        let (x0, y0) = (at.0.round() as i32, at.1.round() as i32);
        let reach = edge.ceil() as i32;
        let cover = |x: i32, y: i32| {
            let inside = x >= 0 && y >= 0 && x < letters.w as i32 && y < letters.h as i32;
            if inside { letters.cover[y as usize * letters.w + x as usize] } else { 0 }
        };
        let near: Vec<(i32, i32)> = (-reach..=reach).flat_map(|y| (-reach..=reach).map(move |x| (x, y))).filter(|&(x, y)| ((x * x + y * y) as f32) <= edge * edge + 0.5).collect();
        let back = if bright(color) { 0x00_0000 } else { 0xFF_FFFF };
        for y in -reach..letters.h as i32 + reach {
            for x in -reach..letters.w as i32 + reach {
                let (cx, cy) = (x0 + x, y0 + y);
                if cx < 0 || cy < 0 || cx >= self.w as i32 || cy >= self.h as i32 {
                    continue;
                }
                let around = near.iter().map(|(dx, dy)| cover(x + dx, y + dy)).max().unwrap_or(0);
                if around > 0 {
                    self.blend(cx as usize, cy as usize, back, around as f32 / 255.0 * 0.7);
                    self.blend(cx as usize, cy as usize, color, cover(x, y) as f32 / 255.0);
                }
            }
        }
    }

    /// Darkens everything outside an area.
    pub fn dim_outside(&mut self, a: Area) {
        let inside = |v: usize, low: f32, high: f32| v as f32 >= low.floor() && (v as f32) < high.ceil();
        for y in 0..self.h {
            let row = inside(y, a[1], a[3]);
            for x in 0..self.w {
                if !(row && inside(x, a[0], a[2])) {
                    let i = (y * self.w + x) * 4;
                    for px in &mut self.pixels[i..i + 3] {
                        *px = (*px as u16 * 45 / 100) as u8;
                    }
                }
            }
        }
    }

    /// Draws a mark as seen from `view`. `letters` writes a text of that height.
    pub fn draw(&mut self, mark: &Mark, view: View, letters: &dyn Fn(&str, f32) -> Letters) {
        let width = (mark.width * view.scale).max(1.0);
        match &mark.shape {
            Shape::Arrow { from, to } => self.arrow(view.to_canvas(*from), view.to_canvas(*to), width, mark.color),
            Shape::Frame(a) => self.frame(view.area(*a), width, width, mark.color),
            Shape::Hide(a) => self.hide(view.area(*a), view.scale),
            Shape::Text { at, text } => {
                let letters = letters(text, mark.letter() * view.scale);
                self.write(view.to_canvas(*at), &letters, mark.color, (width / 3.0).max(1.0));
            }
        }
    }

    /// The finished image.
    pub fn finish(&self, drawing: &Drawing, letters: &dyn Fn(&str, f32) -> Letters) -> Canvas {
        let a = drawing.crop;
        let clamp = |v: f32, all: usize| (v.round().max(0.0) as usize).min(all);
        let (left, top) = (clamp(a[0], self.w - 1), clamp(a[1], self.h - 1));
        let (right, bottom) = (clamp(a[2], self.w).max(left + 1), clamp(a[3], self.h).max(top + 1));
        let mut pixels = Vec::with_capacity((right - left) * (bottom - top) * 4);
        for y in top..bottom {
            pixels.extend_from_slice(&self.pixels[(y * self.w + left) * 4..(y * self.w + right) * 4]);
        }
        let mut out = Canvas { pixels, w: right - left, h: bottom - top };
        for mark in &drawing.marks {
            out.draw(mark, View { scale: 1.0, corner: (left as f32, top as f32) }, letters);
        }
        out
    }
}

/// Dark text is read better on it.
pub fn bright(color: u32) -> bool {
    let [_, r, g, b] = color.to_be_bytes();
    r as u32 * 299 + g as u32 * 587 + b as u32 * 114 > 150_000
}

/// How far a point is from the edge of a box with round corners (negative
/// inside).
fn box_distance(a: Area, radius: f32, x: f32, y: f32) -> f32 {
    let (hw, hh) = ((a[2] - a[0]) / 2.0, (a[3] - a[1]) / 2.0);
    let radius = radius.min(hw).min(hh).max(0.0);
    let (qx, qy) = ((x - (a[0] + a[2]) / 2.0).abs() - hw + radius, (y - (a[1] + a[3]) / 2.0).abs() - hh + radius);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - radius
}

#[cfg(test)]
mod tests {
    use super::*;

    const RED: u32 = 0xE0_2020;
    const PLAIN: View = View { scale: 1.0, corner: (0.0, 0.0) };

    fn at(c: &Canvas, x: usize, y: usize) -> u32 {
        let i = (y * c.w + x) * 4;
        u32::from_be_bytes([0, c.pixels[i + 2], c.pixels[i + 1], c.pixels[i]])
    }

    fn no_letters(_: &str, _: f32) -> Letters {
        Letters { w: 0, h: 0, cover: Vec::new() }
    }

    fn mark(shape: Shape) -> Mark {
        Mark { shape, color: RED, width: 4.0 }
    }

    /// Black text on white, as different as two passwords can be.
    fn secret(columns: usize) -> Canvas {
        let mut c = Canvas::new(120, 40, 0xFF_FFFF);
        for i in 0..6 {
            c.fill([10.0 + (i * columns) as f32, 10.0, 14.0 + (i * columns) as f32, 30.0], 0.0, 0);
        }
        c
    }

    #[test]
    fn what_is_hidden_cannot_be_recovered() {
        let hide = Drawing { crop: [0.0, 0.0, 120.0, 40.0], marks: vec![mark(Shape::Hide([5.0, 5.0, 115.0, 35.0]))] };
        let (a, b) = (secret(9), secret(14));
        assert_ne!(a, b);
        // The same amount of ink in different places: they end up identical.
        assert_eq!(a.finish(&hide, &no_letters), b.finish(&hide, &no_letters));
        // Up to the last pixel, even with half of one inside.
        let hide = Drawing { crop: hide.crop, marks: vec![mark(Shape::Hide([9.6, 9.6, 90.2, 30.4]))] };
        let out = Canvas::new(120, 40, 0xFF_FFFF).finish(&hide, &no_letters);
        assert!((9..91).all(|x| at(&out, x, 9) != 0xFF_FFFF && at(&out, x, 30) != 0xFF_FFFF));
        assert_eq!((at(&out, 8, 20), at(&out, 91, 20)), (0xFF_FFFF, 0xFF_FFFF));
    }

    #[test]
    fn an_arrow_points_where_it_was_dragged() {
        for to in [(180.0, 60.0), (20.0, 60.0), (100.0, 110.0), (30.0, 10.0), (170.0, 100.0)] {
            let mut c = Canvas::new(200, 120, 0xFF_FFFF);
            c.draw(&mark(Shape::Arrow { from: (100.0, 60.0), to }), PLAIN, &no_letters);
            let painted: Vec<(f32, f32)> = (0..120).flat_map(|y| (0..200).map(move |x| (x, y))).filter(|&(x, y)| at(&c, x, y) != 0xFF_FFFF).map(|(x, y)| (x as f32 + 0.5, y as f32 + 0.5)).collect();
            let near = |p: Point, d: f32| painted.iter().filter(|q| (q.0 - p.0).hypot(q.1 - p.1) < d).count();
            assert!(near(to, 2.5) > 0, "{to:?}: the tip is there");
            assert!(near((100.0, 60.0), 1.5) > 0, "{to:?}: and the start");
            let length = (to.0 - 100.0f32).hypot(to.1 - 60.0);
            let back = |d: f32| (to.0 - (to.0 - 100.0) / length * d, to.1 - (to.1 - 60.0) / length * d);
            assert!(near(back(15.0), 12.0) > near((100.0, 60.0), 12.0), "{to:?}: the head is wider than the line");
        }
        // Without length there is no direction.
        let mut c = Canvas::new(10, 10, 0);
        c.arrow((5.0, 5.0), (5.0, 5.0), 4.0, RED);
        assert_eq!(c, Canvas::new(10, 10, 0));
    }

    #[test]
    fn a_frame_leaves_the_middle_as_it_was() {
        for a in [[20.0, 20.0, 180.0, 100.0], [50.0, 50.0, 58.0, 57.0]] {
            let mut c = Canvas::new(200, 120, 0xFF_FFFF);
            c.draw(&mark(Shape::Frame(a)), PLAIN, &no_letters);
            assert_eq!(at(&c, (a[0] + a[2]) as usize / 2, a[1] as usize), RED);
            assert_eq!(at(&c, a[0] as usize, (a[1] + a[3]) as usize / 2), RED);
            assert_eq!(at(&c, 100, 60), 0xFF_FFFF);
            assert_eq!(at(&c, 5, 5), 0xFF_FFFF);
        }
    }

    #[test]
    fn crops_and_draws_in_its_place() {
        let mut c = Canvas::new(100, 50, 0xFF_FFFF);
        c.fill([40.0, 20.0, 60.0, 30.0], 0.0, 0x00_00FF);
        let drawing = Drawing { crop: [40.0, 20.0, 100.0, 50.0], marks: vec![mark(Shape::Frame([50.0, 30.0, 90.0, 45.0]))] };
        let out = c.finish(&drawing, &no_letters);
        assert_eq!((out.w, out.h, out.pixels.len()), (60, 30, 60 * 30 * 4));
        assert_eq!(at(&out, 1, 1), 0x00_00FF);
        assert_eq!(at(&out, 30, 10), RED);
        // Outside the image there is nothing to keep.
        let out = c.finish(&Drawing { crop: [-50.0, -50.0, 900.0, 900.0], marks: Vec::new() }, &no_letters);
        assert_eq!(out, c);
        let out = c.finish(&Drawing { crop: [900.0, 900.0, 900.0, 900.0], marks: Vec::new() }, &no_letters);
        assert_eq!((out.w, out.h), (1, 1));
    }

    #[test]
    fn drawing_outside_the_image_is_harmless() {
        let mut c = Canvas::new(20, 20, 0xFF_FFFF);
        let far = [-5000.0, -300.0, 4000.0, 7.0];
        for shape in [Shape::Frame(far), Shape::Hide(far), Shape::Hide([50.0, 50.0, 90.0, 90.0]), Shape::Arrow { from: (-400.0, 3.0), to: (900.0, 9000.0) }, Shape::Text { at: (-3.0, 18.0), text: "a".into() }] {
            c.draw(&mark(shape), PLAIN, &|_, _| Letters { w: 8, h: 8, cover: vec![255; 64] });
        }
        assert_eq!(c.pixels.len(), 20 * 20 * 4);
    }

    #[test]
    fn letters_have_an_edge_that_contrasts() {
        let block = |_: &str, _: f32| Letters { w: 6, h: 6, cover: vec![255; 36] };
        let mut c = Canvas::new(20, 20, 0x80_8080);
        c.draw(&Mark { color: 0xFF_FFFF, ..mark(Shape::Text { at: (7.0, 7.0), text: "x".into() }) }, PLAIN, &block);
        assert_eq!(at(&c, 9, 9), 0xFF_FFFF);
        assert!(at(&c, 6, 9) < 0x40_4040, "dark around white");
        assert_eq!(at(&c, 2, 2), 0x80_8080);
    }

    #[test]
    fn a_click_draws_nothing() {
        assert!(mark(Shape::Arrow { from: (5.0, 5.0), to: (6.0, 7.0) }).is_nothing());
        assert!(!mark(Shape::Hide([5.0, 5.0, 60.0, 7.0])).is_nothing());
        assert!(mark(Shape::Text { at: (0.0, 0.0), text: " \n".into() }).is_nothing());
    }
}
