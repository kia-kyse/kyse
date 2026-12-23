//! The Dock's math, without Windows: magnification, placement and bounces.
//!
//! Everything is in DIPs along the Dock's axis ("main": x if it is at the
//! bottom, y if it is on a side), with 0 in the center of the Dock at rest.
//!
//! Magnification follows the macOS model: each icon grows with a bell curve
//! according to its distance to the mouse (up to about 3 icons per side), its
//! neighbors move away and the point under the mouse doesn't move: what is to
//! its left grows to the left and what is to its right, to the right.

use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot {
    Icon,
    /// The line between what is pinned and what is open.
    Separator,
    /// The gap of an icon being dragged.
    Hole,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// Size of the icons at rest.
    pub base: f32,
    /// Largest size with the mouse on top (equal to `base` without magnification).
    pub max: f32,
    /// Spacing between icons.
    pub gap: f32,
}

impl Params {
    pub fn new(base: f32, magnification_pct: u32) -> Self {
        let max = base * (1.0 + magnification_pct.min(100) as f32 / 100.0);
        Self { base, max: max.min(160.0).max(base), gap: (base * 0.12).round().max(3.0) }
    }

    /// Distance at which magnification is no longer noticeable.
    pub fn reach(&self) -> f32 {
        3.0 * (self.base + self.gap)
    }

    pub fn slot_width(&self, slot: Slot) -> f32 {
        match slot {
            Slot::Icon | Slot::Hole => self.base,
            Slot::Separator => (self.base * 0.3).max(9.0),
        }
    }

    /// Margin of the background around the icons.
    pub fn pad(&self) -> f32 {
        (self.base * 0.16).round().max(4.0)
    }

    /// Thickness of the background (at rest).
    pub fn thickness(&self) -> f32 {
        self.base + 2.0 * self.pad()
    }
}

/// Weight of the magnification at a distance `d` from the mouse: 1 on top, 0
/// far away.
pub fn falloff(d: f32, reach: f32) -> f32 {
    if d >= reach {
        0.0
    } else {
        0.5 + 0.5 * (PI * d / reach).cos()
    }
}

/// Left edge of each slot at rest and the total length (without the background
/// margin), with the whole centered at 0.
pub fn rest(slots: &[Slot], p: &Params) -> (Vec<f32>, f32) {
    let total: f32 = slots.iter().map(|s| p.slot_width(*s)).sum::<f32>() + p.gap * slots.len().saturating_sub(1) as f32;
    let mut x = -total / 2.0;
    let lefts = slots
        .iter()
        .map(|s| {
            let left = x;
            x += p.slot_width(*s) + p.gap;
            left
        })
        .collect();
    (lefts, total)
}

/// Where each slot goes and what size it is, with the mouse at `cursor` (in
/// rest coordinates) and the magnification at `amount` (0–1, to go in and out
/// smoothly).
pub fn layout(slots: &[Slot], p: &Params, cursor: Option<f32>, amount: f32) -> Vec<(f32, f32)> {
    let (lefts, _) = rest(slots, p);
    let widths: Vec<f32> = slots.iter().map(|s| p.slot_width(*s)).collect();
    let extra: Vec<f32> = match cursor {
        Some(c) if amount > 0.0 && p.max > p.base => slots
            .iter()
            .zip(&lefts)
            .map(|(slot, left)| match slot {
                Slot::Icon | Slot::Hole => {
                    let center = left + p.base / 2.0;
                    (p.max - p.base) * amount * falloff((c - center).abs(), p.reach())
                }
                Slot::Separator => 0.0,
            })
            .collect(),
        _ => vec![0.0; slots.len()],
    };
    // What grows to the left of the mouse pushes to the left.
    let left_growth: f32 = match cursor {
        Some(c) => extra
            .iter()
            .zip(lefts.iter().zip(&widths))
            .map(|(e, (left, w))| e * ((c - left) / w).clamp(0.0, 1.0))
            .sum(),
        None => extra.iter().sum::<f32>() / 2.0,
    };
    let mut before = 0.0;
    slots
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let left = lefts[i] - left_growth + before;
            before += extra[i];
            (left, widths[i] + extra[i])
        })
        .collect()
}

/// The most the Dock can grow lengthwise (for the size of the window).
pub fn max_growth(p: &Params) -> f32 {
    let step = p.base + p.gap;
    let mut sum = 0.0;
    let mut k = 0;
    loop {
        let w = falloff(k as f32 * step, p.reach());
        if w <= 0.0 {
            break;
        }
        sum += if k == 0 { w } else { 2.0 * w };
        k += 1;
    }
    (p.max - p.base) * sum
}

/// The slot a dragged icon would fall into with the mouse at `cursor` (index
/// among the `n` icons that are left).
pub fn insert_index(slots_without: &[Slot], p: &Params, cursor: f32) -> usize {
    let (lefts, _) = rest(slots_without, p);
    lefts
        .iter()
        .zip(slots_without)
        .filter(|(left, slot)| **slot != Slot::Separator && cursor > **left + p.base / 2.0)
        .count()
}

/// Bounce: height (DIPs) after `t` seconds, with bounces of `period` s. Each
/// bounce is a parabola: it goes up fast, stops at the top and falls.
pub fn bounce(t: f32, period: f32, height: f32) -> f32 {
    let x = (t / period).fract();
    height * 4.0 * x * (1.0 - x)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn icons(n: usize) -> Vec<Slot> {
        vec![Slot::Icon; n]
    }

    #[test]
    fn rest_is_centred() {
        let p = Params::new(48.0, 0);
        let (lefts, total) = rest(&icons(3), &p);
        assert!((lefts[0] + total / 2.0).abs() < 0.01);
        assert!((lefts[2] + p.base - total / 2.0).abs() < 0.01);
    }

    #[test]
    fn the_point_under_the_cursor_stays_put() {
        let p = Params::new(48.0, 75);
        let slots = icons(9);
        let (lefts, _) = rest(&slots, &p);
        for c in [lefts[1] + 10.0, lefts[4] + 24.0, lefts[7] + 40.0] {
            let placed = layout(&slots, &p, Some(c), 1.0);
            // The icon under the mouse and the fraction it is at.
            let k = lefts.iter().rposition(|l| *l <= c).unwrap();
            let t = (c - lefts[k]) / p.base;
            let (left, size) = placed[k];
            assert!((left + t * size - c).abs() < 0.01, "c={c}");
        }
    }

    #[test]
    fn magnification_is_a_bell() {
        let p = Params::new(48.0, 100);
        let slots = icons(7);
        let (lefts, _) = rest(&slots, &p);
        let c = lefts[3] + p.base / 2.0;
        let placed = layout(&slots, &p, Some(c), 1.0);
        assert!((placed[3].1 - p.max).abs() < 0.01, "the one under the mouse reaches the maximum");
        assert!(placed[2].1 > placed[1].1 && placed[1].1 > placed[0].1);
        assert!((placed[2].1 - placed[4].1).abs() < 0.01, "symmetrical");
        // Without magnification (or halfway in) it doesn't grow / grows less.
        assert_eq!(layout(&slots, &p, None, 1.0)[3].1, p.base);
        assert!(layout(&slots, &p, Some(c), 0.5)[3].1 < p.max);
        // The icons don't overlap.
        for w in placed.windows(2) {
            assert!(w[0].0 + w[0].1 <= w[1].0 + 0.01);
        }
    }

    #[test]
    fn growth_bound_covers_the_real_growth() {
        let p = Params::new(48.0, 100);
        let slots = icons(15);
        let (lefts, total) = rest(&slots, &p);
        let bound = max_growth(&p);
        let mut c = lefts[0];
        while c < lefts[14] + p.base {
            let placed = layout(&slots, &p, Some(c), 1.0);
            let len = placed.last().map(|(l, s)| l + s).unwrap() - placed[0].0;
            assert!(len - total <= bound + 0.5, "c={c}");
            c += 3.0;
        }
    }

    #[test]
    fn separators_do_not_grow_and_holes_follow_the_cursor() {
        let p = Params::new(48.0, 100);
        let slots = [Slot::Icon, Slot::Separator, Slot::Icon];
        let (lefts, _) = rest(&slots, &p);
        let placed = layout(&slots, &p, Some(lefts[1] + 2.0), 1.0);
        assert_eq!(placed[1].1, p.slot_width(Slot::Separator));
        let three = icons(3);
        let (l3, _) = rest(&three, &p);
        assert_eq!(insert_index(&three, &p, l3[0] - 50.0), 0);
        assert_eq!(insert_index(&three, &p, l3[1] + 30.0), 2);
        assert_eq!(insert_index(&three, &p, l3[2] + 200.0), 3);
    }

    #[test]
    fn bounces_go_up_and_land() {
        assert_eq!(bounce(0.0, 0.5, 20.0), 0.0);
        assert!((bounce(0.25, 0.5, 20.0) - 20.0).abs() < 0.01);
        assert!(bounce(0.49, 0.5, 20.0) < 2.0);
    }
}
