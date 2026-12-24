//! Drawing your own window zones: what each drag of the mouse does to them. The
//! zones are fractions of the screen (left, top, right, bottom, from 0 to 1).

pub type Zone = [f32; 4];

/// The keys 1 to 9 choose a zone.
pub const MAX: usize = 9;
/// Smaller than this it couldn't be grabbed or used.
pub const MIN_SIDE: f32 = 0.08;
/// Two borders this close are the same one.
const SAME: f32 = 0.004;

/// The zones that can be used: inside the screen, not too small, up to [`MAX`].
/// The configuration can be written by hand.
pub fn usable(zones: &[Zone]) -> Vec<Zone> {
    zones
        .iter()
        .filter(|z| z.iter().all(|v| v.is_finite()))
        .map(|z| z.map(|v| v.clamp(0.0, 1.0)))
        .filter(|z| z[2] - z[0] >= MIN_SIDE - SAME && z[3] - z[1] >= MIN_SIDE - SAME)
        .take(MAX)
        .collect()
}

fn area(z: &Zone) -> f32 {
    (z[2] - z[0]) * (z[3] - z[1])
}

/// The zone at a point. If several overlap, the smallest: the other one can
/// still be reached around it.
pub fn at(zones: &[Zone], x: f32, y: f32) -> Option<usize> {
    let inside = |z: &Zone| x >= z[0] && x < z[2] && y >= z[1] && y < z[3];
    (0..zones.len()).filter(|&i| inside(&zones[i])).min_by(|&a, &b| area(&zones[a]).total_cmp(&area(&zones[b])))
}

/// The nearest zone in that direction (`dx`, `dy`: -1, 0 or 1).
pub fn next(zones: &[Zone], from: usize, dx: i32, dy: i32) -> Option<usize> {
    let center = |z: &Zone| ((z[0] + z[2]) / 2.0, (z[1] + z[3]) / 2.0);
    let (x, y) = center(zones.get(from)?);
    let cost = |i: usize| {
        let (cx, cy) = center(&zones[i]);
        let (along, across) = if dx != 0 { ((cx - x) * dx as f32, cy - y) } else { ((cy - y) * dy as f32, cx - x) };
        (along > SAME).then_some(along + 2.0 * across.abs())
    };
    (0..zones.len()).filter(|&i| i != from).filter_map(|i| Some((i, cost(i)?))).min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
}

/// What the mouse grabbed.
#[derive(Debug, Clone, PartialEq)]
pub enum Grab {
    /// An empty spot: a new zone is drawn from there.
    New { x: f32, y: f32 },
    /// The inside of a zone, and where in it.
    Move { zone: usize, dx: f32, dy: f32 },
    /// Borders: zone and side (0 left, 1 top, 2 right, 3 bottom). The ones on the
    /// same line move together.
    Borders(Vec<(usize, usize)>),
}

/// What is grabbed at a point. `reach` is how far a border can be grabbed from,
/// across and down; with `alone`, only the borders of that zone.
pub fn grab(zones: &[Zone], x: f32, y: f32, reach: (f32, f32), alone: bool) -> Grab {
    // The borders of the zone under the mouse go first; then, of any one near.
    let under = at(zones, x, y);
    for zone in under.into_iter().chain((0..zones.len()).filter(|&i| Some(i) != under)) {
        let z = zones[zone];
        let near = |v: f32, line: f32, reach: f32| (v - line).abs() <= reach;
        let (in_x, in_y) = (x >= z[0] - reach.0 && x <= z[2] + reach.0, y >= z[1] - reach.1 && y <= z[3] + reach.1);
        let mut sides = Vec::new();
        if in_y {
            sides.extend([0, 2].into_iter().find(|&s| near(x, z[s], reach.0)));
        }
        if in_x {
            sides.extend([1, 3].into_iter().find(|&s| near(y, z[s], reach.1)));
        }
        if sides.is_empty() {
            continue;
        }
        let mut borders: Vec<(usize, usize)> = Vec::new();
        for side in sides {
            for border in if alone { vec![(zone, side)] } else { line_of(zones, zone, side) } {
                if !borders.contains(&border) {
                    borders.push(border);
                }
            }
        }
        return Grab::Borders(borders);
    }
    match at(zones, x, y) {
        Some(zone) => Grab::Move { zone, dx: x - zones[zone][0], dy: y - zones[zone][1] },
        None => Grab::New { x, y },
    }
}

/// The borders on the same line as this one, joined to it. If nobody is on the
/// other side of the line, only this one.
fn line_of(zones: &[Zone], zone: usize, side: usize) -> Vec<(usize, usize)> {
    let line = zones[zone][side];
    let (vertical, opposite) = (side.is_multiple_of(2), (side + 2) % 4);
    let span = |i: usize| if vertical { (zones[i][1], zones[i][3]) } else { (zones[i][0], zones[i][2]) };
    let mut list = vec![(zone, side)];
    let mut next = 0;
    while next < list.len() {
        let (a0, a1) = span(list[next].0);
        for (i, other) in zones.iter().enumerate() {
            for s in [side, opposite] {
                let (b0, b1) = span(i);
                let touches = b0 < a1 - SAME && b1 > a0 + SAME;
                if !list.contains(&(i, s)) && (other[s] - line).abs() <= SAME && touches {
                    list.push((i, s));
                }
            }
        }
        next += 1;
    }
    if list.iter().any(|&(_, s)| s == opposite) { list } else { vec![(zone, side)] }
}

/// The nearest line to `v`: an edge of the screen, its halves, thirds, quarters
/// or the border of another zone.
fn stick(v: f32, lines: &[f32], reach: f32) -> f32 {
    const MARKS: [f32; 7] = [0.0, 0.25, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.75, 1.0];
    let near = lines.iter().chain(&MARKS).copied().filter(|l| (l - v).abs() <= reach);
    near.min_by(|a, b| (a - v).abs().total_cmp(&(b - v).abs())).unwrap_or(v).clamp(0.0, 1.0)
}

/// The zones with what was grabbed taken to (x, y). `zones` are the ones there
/// were when it was grabbed. A new zone that is still too small isn't there.
pub fn drag(zones: &[Zone], grab: &Grab, x: f32, y: f32, reach: (f32, f32)) -> Vec<Zone> {
    let mut out = zones.to_vec();
    let lines = |axis: usize, skip: &dyn Fn(usize, usize) -> bool| -> Vec<f32> {
        (0..zones.len()).flat_map(|i| [(i, axis), (i, axis + 2)]).filter(|&(i, s)| !skip(i, s)).map(|(i, s)| zones[i][s]).collect()
    };
    match grab {
        Grab::New { x: x0, y: y0 } => {
            let (xs, ys) = (lines(0, &|_, _| false), lines(1, &|_, _| false));
            let (ax, bx) = (stick(*x0, &xs, reach.0), stick(x, &xs, reach.0));
            let (ay, by) = (stick(*y0, &ys, reach.1), stick(y, &ys, reach.1));
            let new = [ax.min(bx), ay.min(by), ax.max(bx), ay.max(by)];
            if zones.len() < MAX && new[2] - new[0] >= MIN_SIDE && new[3] - new[1] >= MIN_SIDE {
                out.push(new);
            }
        }
        Grab::Move { zone, dx, dy } => {
            let old = zones[*zone];
            for (axis, to, reach) in [(0, x - dx, reach.0), (1, y - dy, reach.1)] {
                let size = old[axis + 2] - old[axis];
                let lines = lines(axis, &|i, _| i == *zone);
                // Either of its two borders can stick.
                let (a, b) = (stick(to, &lines, reach), stick(to + size, &lines, reach) - size);
                let to = if a != to && ((a - to).abs() <= (b - to).abs() || b == to) { a } else { b };
                let to = to.clamp(0.0, 1.0 - size);
                (out[*zone][axis], out[*zone][axis + 2]) = (to, to + size);
            }
        }
        Grab::Borders(borders) => {
            for axis in [0, 1] {
                let mine: Vec<_> = borders.iter().copied().filter(|(_, s)| s % 2 == axis).collect();
                if mine.is_empty() {
                    continue;
                }
                let lines = lines(axis, &|i, s| mine.contains(&(i, s)));
                let to = if axis == 0 { stick(x, &lines, reach.0) } else { stick(y, &lines, reach.1) };
                // As far as every zone it touches allows.
                let (mut low, mut high) = (0.0f32, 1.0f32);
                for &(i, s) in &mine {
                    if s < 2 {
                        high = high.min(zones[i][s + 2] - MIN_SIDE);
                    } else {
                        low = low.max(zones[i][s - 2] + MIN_SIDE);
                    }
                }
                for (i, s) in mine {
                    out[i][s] = if low <= high { to.clamp(low, high) } else { zones[i][s] };
                }
            }
        }
    }
    out
}

/// Splits a zone in two at that point: side by side or one above the other.
/// `None` if they would be too small or there are too many.
pub fn split(zones: &[Zone], zone: usize, x: f32, y: f32, side_by_side: bool, reach: (f32, f32)) -> Option<Vec<Zone>> {
    let axis = usize::from(!side_by_side);
    let z = *zones.get(zone)?;
    let (low, high) = (z[axis] + MIN_SIDE, z[axis + 2] - MIN_SIDE);
    if zones.len() >= MAX || low > high {
        return None;
    }
    let lines: Vec<f32> = zones.iter().flat_map(|o| [o[axis], o[axis + 2]]).chain([(z[axis] + z[axis + 2]) / 2.0]).collect();
    let line = if side_by_side { stick(x, &lines, reach.0) } else { stick(y, &lines, reach.1) }.clamp(low, high);
    let mut out = zones.to_vec();
    let mut second = z;
    out[zone][axis + 2] = line;
    second[axis] = line;
    // Next to the one it comes from: the numbers follow the drawing.
    out.insert(zone + 1, second);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    const REACH: (f32, f32) = (0.02, 0.02);
    const COLUMNS: [Zone; 2] = [[0.0, 0.0, 0.5, 1.0], [0.5, 0.0, 1.0, 1.0]];
    const STACK: [Zone; 3] = [[0.0, 0.0, 0.6, 1.0], [0.6, 0.0, 1.0, 0.5], [0.6, 0.5, 1.0, 1.0]];

    #[test]
    fn written_by_hand_only_what_can_be_used_stays() {
        let zones = [[-1.0, 0.0, 0.5, 2.0], [0.5, 0.0, 0.5, 1.0], [f32::NAN, 0.0, 1.0, 1.0], [0.9, 0.0, 0.2, 1.0]];
        assert_eq!(usable(&zones), [[0.0, 0.0, 0.5, 1.0]]);
        assert_eq!(usable(&[[0.0, 0.0, 1.0, 1.0]; 20]).len(), MAX);
    }

    #[test]
    fn a_shared_border_moves_both_sides() {
        let grabbed = grab(&COLUMNS, 0.505, 0.4, REACH, false);
        assert_eq!(drag(&COLUMNS, &grabbed, 0.7, 0.9, REACH), [[0.0, 0.0, 0.7, 1.0], [0.7, 0.0, 1.0, 1.0]]);
        // The three of them, from any of them.
        for y in [0.2, 0.8] {
            let moved = drag(&STACK, &grab(&STACK, 0.605, y, REACH, false), 0.4, y, REACH);
            assert_eq!(moved, [[0.0, 0.0, 0.4, 1.0], [0.4, 0.0, 1.0, 0.5], [0.4, 0.5, 1.0, 1.0]]);
        }
        // Alone, or on the edge of the screen, only one.
        let alone = drag(&COLUMNS, &grab(&COLUMNS, 0.505, 0.4, REACH, true), 0.7, 0.4, REACH);
        assert_eq!(alone, [COLUMNS[0], [0.7, 0.0, 1.0, 1.0]]);
        assert_eq!(grab(&STACK, 0.99, 0.2, REACH, false), Grab::Borders(vec![(1, 2)]));
    }

    #[test]
    fn a_zone_never_becomes_too_small_or_leaves_the_screen() {
        let border = grab(&STACK, 0.605, 0.2, REACH, false);
        for x in [-3.0, 0.0, 1.0, 5.0] {
            let zones = drag(&STACK, &border, x, 0.2, REACH);
            assert_eq!(usable(&zones), zones, "{x}");
        }
        let inside = grab(&STACK, 0.8, 0.25, REACH, false);
        for (x, y) in [(-3.0, -3.0), (5.0, 5.0), (0.3, 0.6)] {
            let zones = drag(&STACK, &inside, x, y, REACH);
            assert_eq!(usable(&zones), zones);
            let size = |z: Zone| (z[2] - z[0], z[3] - z[1]);
            let ((w, h), (w0, h0)) = (size(zones[1]), size(STACK[1]));
            assert!((w - w0).abs() < 0.001 && (h - h0).abs() < 0.001, "it keeps its size");
        }
    }

    #[test]
    fn draws_on_the_empty_part_and_sticks_to_the_lines() {
        let one = [COLUMNS[0]];
        let new = grab(&one, 0.6, 0.1, REACH, false);
        assert_eq!(new, Grab::New { x: 0.6, y: 0.1 });
        assert_eq!(drag(&one, &new, 0.61, 0.12, REACH).len(), 1, "a click draws nothing");
        assert_eq!(drag(&one, &new, 0.99, 0.51, REACH)[1], [0.6, 0.1, 1.0, 0.5]);
        // Upward and to the left too.
        assert_eq!(drag(&[], &Grab::New { x: 0.9, y: 0.9 }, 0.51, 0.49, REACH), [[0.5, 0.5, 0.9, 0.9]]);
        let full = [[0.0, 0.0, 0.1, 0.1]; MAX];
        assert_eq!(drag(&full, &Grab::New { x: 0.5, y: 0.5 }, 1.0, 1.0, REACH).len(), MAX);
    }

    #[test]
    fn splits_where_it_is_pointed_at() {
        assert_eq!(split(&COLUMNS, 0, 0.26, 0.7, true, REACH).unwrap(), [[0.0, 0.0, 0.25, 1.0], [0.25, 0.0, 0.5, 1.0], COLUMNS[1]]);
        assert_eq!(split(&COLUMNS, 1, 0.7, 0.4, false, REACH).unwrap()[1..], [[0.5, 0.0, 1.0, 0.4], [0.5, 0.4, 1.0, 1.0]]);
        assert_eq!(split(&[[0.0, 0.0, 0.1, 1.0]], 0, 0.05, 0.5, true, REACH), None);
        assert_eq!(split(&[[0.0, 0.0, 1.0, 1.0]; MAX], 0, 0.5, 0.5, true, REACH), None);
    }

    #[test]
    fn the_smallest_of_two_goes_first() {
        let zones = [[0.0, 0.0, 1.0, 1.0], [0.3, 0.3, 0.7, 0.7]];
        assert_eq!((at(&zones, 0.5, 0.5), at(&zones, 0.1, 0.1), at(&zones[1..], 0.1, 0.1)), (Some(1), Some(0), None));
    }

    #[test]
    fn the_arrows_go_to_the_zone_next_to_it() {
        assert_eq!(next(&STACK, 0, 1, 0), Some(1));
        assert_eq!(next(&STACK, 1, 0, 1), Some(2));
        assert_eq!(next(&STACK, 2, -1, 0), Some(0));
        assert_eq!(next(&STACK, 2, 1, 0), None);
        assert_eq!(next(&[], 0, 1, 0), None);
    }
}
