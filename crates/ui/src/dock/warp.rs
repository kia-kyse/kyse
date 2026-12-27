//! The Mac effects for minimizing, without Windows: what shape the window takes
//! at each moment and how its picture is bent into that shape.
//!
//! It is worked out along the way to the Dock: `along` grows toward it (down,
//! or sideways if the Dock is on a side) and `across` goes from side to side.

/// The part of the genie in which the window stretches to its icon, and when it
/// starts to slide down the funnel.
const STRETCH: f32 = 0.5;
const SLIDE: f32 = 0.32;
/// Near the end it fades into the icon.
const FADE: f32 = 0.88;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Genie,
    Scale,
}

/// From a side to the opposite one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    pub from: f32,
    pub to: f32,
}

impl Span {
    pub fn new(from: f32, to: f32) -> Self {
        Self { from, to }
    }

    fn len(self) -> f32 {
        self.to - self.from
    }

    fn mix(self, other: Span, t: f32) -> Span {
        Span { from: lerp(self.from, other.from, t), to: lerp(self.to, other.to, t) }
    }
}

/// The window and its icon in the Dock.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Path {
    pub effect: Effect,
    pub along: Span,
    pub across: Span,
    /// Where the icon is: how far, and from side to side.
    pub icon: f32,
    pub icon_across: Span,
}

/// The window at one moment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shape {
    path: Path,
    t: f32,
    pub along: Span,
    pub opacity: f32,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Starts and ends slowly.
fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Path {
    /// `t`: 0 is the window in its place and 1, inside the icon.
    pub fn at(&self, t: f32) -> Shape {
        let t = t.clamp(0.0, 1.0);
        let along = match self.effect {
            Effect::Genie => Span {
                from: lerp(self.along.from, self.icon, smooth((t - SLIDE) / (1.0 - SLIDE))),
                to: lerp(self.along.to, self.icon, smooth(t / STRETCH)),
            },
            Effect::Scale => {
                let half = self.icon_across.len() / 2.0;
                self.along.mix(Span::new(self.icon - half, self.icon + half), smooth(t))
            }
        };
        let opacity = 1.0 - ((t - FADE) / (1.0 - FADE)).clamp(0.0, 1.0);
        Shape { path: *self, t, along, opacity }
    }
}

impl Shape {
    /// The sides of the window at that distance.
    pub fn across(&self, along: f32) -> Span {
        let p = &self.path;
        match p.effect {
            Effect::Genie => {
                // The funnel goes from the far edge of the window to the icon.
                let length = (p.icon - p.along.from).max(1.0);
                let down = smooth((along - p.along.from) / length);
                p.across.mix(p.icon_across, down * smooth(self.t / STRETCH))
            }
            Effect::Scale => p.across.mix(p.icon_across, smooth(self.t)),
        }
    }
}

/// An opaque picture (BGRA), with smaller versions of itself for when it is
/// drawn small.
#[derive(Clone)]
pub struct Picture {
    levels: Vec<Level>,
}

#[derive(Clone)]
struct Level {
    w: usize,
    h: usize,
    pixels: Vec<u32>,
}

impl Level {
    fn half(&self) -> Level {
        let (w, h) = ((self.w / 2).max(1), (self.h / 2).max(1));
        let mut pixels = Vec::with_capacity(w * h);
        for y in 0..h {
            let (a, b) = (y * 2, (y * 2 + 1).min(self.h - 1));
            for x in 0..w {
                let (l, r) = (x * 2, (x * 2 + 1).min(self.w - 1));
                pixels.push(average([
                    self.pixels[a * self.w + l],
                    self.pixels[a * self.w + r],
                    self.pixels[b * self.w + l],
                    self.pixels[b * self.w + r],
                ]));
            }
        }
        Level { w, h, pixels }
    }
}

fn average(p: [u32; 4]) -> u32 {
    // Two channels at a time: each sum fits in its 16 bits.
    let pair = |shift: u32| p.iter().map(|c| (c >> shift) & 0x00ff_00ff).sum::<u32>();
    ((pair(0) + 0x0002_0002) >> 2 & 0x00ff_00ff) | (((pair(8) + 0x0002_0002) >> 2 & 0x00ff_00ff) << 8)
}

/// Between two colors, `t` from 0 to 256.
fn blend(a: u32, b: u32, t: u32) -> u32 {
    let mix = |shift: u32| (((a >> shift) & 0x00ff_00ff) * (256 - t) + ((b >> shift) & 0x00ff_00ff) * t) >> 8 & 0x00ff_00ff;
    mix(0) | mix(8) << 8
}

/// A premultiplied color made more transparent, `t` from 0 to 256.
pub fn fade(c: u32, t: u32) -> u32 {
    blend(0, c, t)
}

impl Picture {
    pub fn new(w: usize, h: usize, pixels: Vec<u32>) -> Option<Self> {
        if w == 0 || h == 0 || pixels.len() != w * h {
            return None;
        }
        let mut levels = vec![Level { w, h, pixels }];
        while levels.len() < 5 && levels.last().is_some_and(|l| l.w > 64 && l.h > 64) {
            let next = levels[levels.len() - 1].half();
            levels.push(next);
        }
        Some(Self { levels })
    }

    /// Only what is needed to keep it for later: no more than `max` pixels.
    pub fn small(mut self, max: usize) -> Self {
        while self.levels.len() > 1 && self.levels[0].w * self.levels[0].h > max {
            self.levels.remove(0);
        }
        self
    }

    #[cfg(test)]
    pub fn size(&self) -> (usize, usize) {
        (self.levels[0].w, self.levels[0].h)
    }
}

/// Which way the window goes on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Down,
    Left,
    Right,
}

/// Where the picture is drawn: `w` × `h` premultiplied pixels.
pub struct Canvas {
    bits: *mut u32,
    w: usize,
    h: usize,
}

// Each thread writes different rows.
unsafe impl Sync for Canvas {}

impl Canvas {
    /// # Safety
    /// `bits` has to be good for `w * h` pixels while this exists.
    pub unsafe fn new(bits: *mut u32, w: usize, h: usize) -> Self {
        Self { bits, w, h }
    }

    /// How many steps there are toward the Dock and from side to side.
    fn size(&self, way: Way) -> (usize, usize) {
        if way == Way::Down { (self.h, self.w) } else { (self.w, self.h) }
    }

    /// The first pixel of a row across the way, and how far the next one is.
    fn row(&self, way: Way, along: usize) -> (usize, usize) {
        match way {
            Way::Down => (along * self.w, 1),
            Way::Right => (along, self.w),
            Way::Left => (self.w - 1 - along, self.w),
        }
    }
}

/// Draws the picture with that shape, on the rows from `rows.0` to `rows.1`
/// (counted toward the Dock); whatever was there is erased.
pub fn draw(canvas: &Canvas, way: Way, picture: &Picture, shape: &Shape, rows: (usize, usize)) {
    let rows = (rows.0, rows.1.min(canvas.size(way).0));
    let count = rows.1.saturating_sub(rows.0);
    let threads = if count * canvas.size(way).1 < 200_000 { 1 } else { std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 4) };
    let part = count.div_ceil(threads).max(1);
    std::thread::scope(|scope| {
        for i in 1..threads {
            let from = rows.0 + part * i;
            scope.spawn(move || draw_rows(canvas, way, picture, shape, from, (from + part).min(rows.1)));
        }
        draw_rows(canvas, way, picture, shape, rows.0, (rows.0 + part).min(rows.1));
    });
}

fn draw_rows(canvas: &Canvas, way: Way, picture: &Picture, shape: &Shape, from: usize, to: usize) {
    let (_, width) = canvas.size(way);
    let long = shape.along.len();
    let opacity = (shape.opacity * 256.0) as u32;
    for along in from..to {
        let (start, step) = canvas.row(way, along);
        // Inside the bitmap: `along` and `i` are below its size.
        let put = |i: usize, c: u32| unsafe { *canvas.bits.add(start + i * step) = c };
        let center = along as f32 + 0.5;
        let v = (center - shape.along.from) / long.max(0.001);
        let sides = shape.across(center);
        let (first, last) = (sides.from.max(0.0), sides.to.min(width as f32));
        if !(0.0..1.0).contains(&v) || last <= first || opacity == 0 {
            (0..width).for_each(|i| put(i, 0));
            continue;
        }
        let begin = first.floor() as usize;
        let end = (last.ceil() as usize).min(width);
        (0..begin).for_each(|i| put(i, 0));
        (end..width).for_each(|i| put(i, 0));
        let source = Source::pick(picture, way, sides.len(), long, v);
        // In 16.16: where each pixel falls in the picture.
        let scale = source.across as f32 / sides.len();
        let mut at = (((begin as f32 + 0.5 - sides.from) * scale - 0.5) * 65536.0) as i64;
        let advance = (scale * 65536.0) as i64;
        for i in begin..end {
            let mut c = source.sample(at);
            // The sides are cut in the middle of a pixel.
            let cover = ((i as f32 + 1.0).min(sides.to) - (i as f32).max(sides.from)).clamp(0.0, 1.0);
            let strength = if cover < 1.0 { (opacity as f32 * cover) as u32 } else { opacity };
            if strength < 256 {
                c = fade(c, strength);
            }
            put(i, c);
            at += advance;
        }
    }
}

/// A row of the picture across the way.
struct Source<'a> {
    pixels: &'a [u32],
    start: usize,
    step: usize,
    across: usize,
}

impl<'a> Source<'a> {
    fn pick(picture: &'a Picture, way: Way, wide: f32, long: f32, v: f32) -> Self {
        let full = &picture.levels[0];
        let shrink = ((full.w * full.h) as f32 / (wide * long).max(1.0)).max(1.0).sqrt();
        let level = &picture.levels[(shrink.log2().round() as usize).min(picture.levels.len() - 1)];
        let steps = if way == Way::Down { level.h } else { level.w };
        let k = ((v * steps as f32) as usize).min(steps - 1);
        match way {
            Way::Down => Self { pixels: &level.pixels, start: k * level.w, step: 1, across: level.w },
            Way::Right => Self { pixels: &level.pixels, start: k, step: level.w, across: level.h },
            Way::Left => Self { pixels: &level.pixels, start: level.w - 1 - k, step: level.w, across: level.h },
        }
    }

    fn sample(&self, at: i64) -> u32 {
        let at = at.clamp(0, ((self.across - 1) as i64) << 16);
        let i = (at >> 16) as usize;
        let next = (i + 1).min(self.across - 1);
        let get = |i: usize| self.pixels[self.start + i * self.step];
        blend(get(i), get(next), (at & 0xffff) as u32 >> 8)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(effect: Effect) -> Path {
        Path { effect, along: Span::new(100.0, 500.0), across: Span::new(200.0, 1000.0), icon: 900.0, icon_across: Span::new(700.0, 760.0) }
    }

    #[test]
    fn it_starts_as_the_window_and_ends_in_the_icon() {
        for effect in [Effect::Genie, Effect::Scale] {
            let p = path(effect);
            let start = p.at(0.0);
            assert_eq!((start.along, start.opacity), (p.along, 1.0));
            for along in [100.0, 300.0, 499.0] {
                assert_eq!(start.across(along), p.across, "{effect:?}: it isn't bent yet");
            }
            let end = p.at(1.0);
            assert_eq!(end.opacity, 0.0);
            assert_eq!(end.across(900.0), p.icon_across);
            assert!((end.along.from - 900.0).abs() <= 30.0 && (end.along.to - 900.0).abs() <= 30.0, "{effect:?}");
        }
    }

    #[test]
    fn it_never_goes_back() {
        for effect in [Effect::Genie, Effect::Scale] {
            let p = path(effect);
            let mut last = p.at(0.0);
            for i in 1..=100 {
                let now = p.at(i as f32 / 100.0);
                assert!(now.along.from >= last.along.from && now.along.to >= last.along.to, "{effect:?} at {i}");
                assert!(now.along.to >= now.along.from);
                last = now;
            }
        }
    }

    #[test]
    fn the_genie_narrows_toward_the_dock() {
        let shape = path(Effect::Genie).at(0.6);
        let widths: Vec<f32> = [200.0, 400.0, 600.0, 800.0].map(|a| shape.across(a).len()).to_vec();
        assert!(widths.windows(2).all(|w| w[1] < w[0]), "{widths:?}");
    }

    fn paint(way: Way, w: usize, h: usize, picture: &Picture, shape: &Shape) -> Vec<u32> {
        let mut bits = vec![0xdead_beefu32; w * h];
        let canvas = unsafe { Canvas::new(bits.as_mut_ptr(), w, h) };
        let rows = canvas.size(way).0;
        draw(&canvas, way, picture, shape, (0, rows));
        bits
    }

    /// Four colors, one in each quarter.
    fn quarters(w: usize, h: usize) -> Picture {
        let color = |x: usize, y: usize| match (x < w / 2, y < h / 2) {
            (true, true) => 0xffff_0000,
            (false, true) => 0xff00_ff00,
            (true, false) => 0xff00_00ff,
            (false, false) => 0xffff_ffff,
        };
        Picture::new(w, h, (0..w * h).map(|i| color(i % w, i / w)).collect()).unwrap()
    }

    #[test]
    fn at_the_start_the_picture_is_the_window() {
        let picture = quarters(80, 60);
        // The window in the corner of the canvas farthest from the Dock, on each side.
        for (way, along, across, x0) in [(Way::Down, 60.0, 80.0, 0), (Way::Right, 80.0, 60.0, 0), (Way::Left, 80.0, 60.0, 20)] {
            let p = Path { effect: Effect::Genie, along: Span::new(0.0, along), across: Span::new(0.0, across), icon: 95.0, icon_across: Span::new(20.0, 30.0) };
            let bits = paint(way, 100, 100, &picture, &p.at(0.0));
            let at = |x: usize, y: usize| bits[y * 100 + x + x0];
            assert_eq!([at(10, 10), at(70, 10), at(10, 50), at(70, 50)], [0xffff_0000, 0xff00_ff00, 0xff00_00ff, 0xffff_ffff], "{way:?}");
            assert_eq!(bits[90 * 100 + 50], 0, "{way:?}: the rest is erased");
        }
    }

    #[test]
    fn threads_leave_no_row_undone() {
        let picture = quarters(900, 700);
        let p = Path { effect: Effect::Genie, along: Span::new(0.0, 700.0), across: Span::new(0.0, 900.0), icon: 780.0, icon_across: Span::new(400.0, 450.0) };
        for t in [0.0, 0.3, 0.7, 1.0] {
            let bits = paint(Way::Down, 900, 800, &picture, &p.at(t));
            assert!(bits.iter().all(|c| *c != 0xdead_beef), "at {t}");
        }
    }

    #[test]
    fn what_is_kept_is_small() {
        let picture = quarters(1600, 1200).small(500_000);
        assert_eq!(picture.size(), (800, 600));
        assert!(Picture::new(10, 10, vec![0; 5]).is_none());
    }
}
