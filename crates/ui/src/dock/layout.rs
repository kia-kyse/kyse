//! Matemáticas del Dock, sin Windows: ampliación, colocación y rebotes.
//!
//! Todo va en DIPs a lo largo del eje del Dock ("principal": x si está
//! abajo, y si está a un lado), con 0 en el centro del Dock en reposo.
//!
//! La ampliación sigue el modelo de macOS: cada icono crece con una curva de
//! campana según su distancia al ratón (hasta unos 3 iconos por lado), los
//! vecinos se apartan y el punto que está bajo el ratón no se mueve: lo que
//! queda a su izquierda crece hacia la izquierda y lo de la derecha, hacia la
//! derecha.

use std::f32::consts::PI;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Slot {
    Icon,
    /// La raya entre lo fijado y lo abierto.
    Separator,
    /// El hueco de un icono que se está arrastrando.
    Hole,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Params {
    /// Tamaño de los iconos en reposo.
    pub base: f32,
    /// Tamaño máximo con el ratón encima (igual a `base` sin ampliación).
    pub max: f32,
    /// Separación entre iconos.
    pub gap: f32,
}

impl Params {
    pub fn new(base: f32, magnification_pct: u32) -> Self {
        let max = base * (1.0 + magnification_pct.min(100) as f32 / 100.0);
        Self { base, max: max.min(160.0).max(base), gap: (base * 0.12).round().max(3.0) }
    }

    /// Distancia a la que la ampliación deja de notarse.
    pub fn reach(&self) -> f32 {
        3.0 * (self.base + self.gap)
    }

    pub fn slot_width(&self, slot: Slot) -> f32 {
        match slot {
            Slot::Icon | Slot::Hole => self.base,
            Slot::Separator => (self.base * 0.3).max(9.0),
        }
    }

    /// Margen del fondo alrededor de los iconos.
    pub fn pad(&self) -> f32 {
        (self.base * 0.16).round().max(4.0)
    }

    /// Grosor del fondo (en reposo).
    pub fn thickness(&self) -> f32 {
        self.base + 2.0 * self.pad()
    }
}

/// Peso de la ampliación a una distancia `d` del ratón: 1 encima, 0 lejos.
pub fn falloff(d: f32, reach: f32) -> f32 {
    if d >= reach {
        0.0
    } else {
        0.5 + 0.5 * (PI * d / reach).cos()
    }
}

/// Borde izquierdo de cada hueco en reposo y el largo total (sin el margen
/// del fondo), con el conjunto centrado en 0.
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

/// Dónde va cada hueco y de qué tamaño, con el ratón en `cursor` (en
/// coordenadas de reposo) y la ampliación a `amount` (0–1, para entrar y
/// salir suave).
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
    // Lo que crece a la izquierda del ratón empuja hacia la izquierda.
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

/// Lo máximo que puede crecer el Dock a lo largo (para el tamaño de la ventana).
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

/// El hueco en el que caería un icono arrastrado con el ratón en `cursor`
/// (índice entre los `n` iconos que quedan).
pub fn insert_index(slots_without: &[Slot], p: &Params, cursor: f32) -> usize {
    let (lefts, _) = rest(slots_without, p);
    lefts
        .iter()
        .zip(slots_without)
        .filter(|(left, slot)| **slot != Slot::Separator && cursor > **left + p.base / 2.0)
        .count()
}

/// Rebote: altura (DIPs) a los `t` segundos, con rebotes de `period` s.
/// Cada rebote es una parábola: sube rápido, se para arriba y cae.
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
            // El icono bajo el ratón y la fracción en la que está.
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
        assert!((placed[3].1 - p.max).abs() < 0.01, "el de debajo llega al máximo");
        assert!(placed[2].1 > placed[1].1 && placed[1].1 > placed[0].1);
        assert!((placed[2].1 - placed[4].1).abs() < 0.01, "simétrico");
        // Sin ampliación (o a medio entrar) no crece / crece menos.
        assert_eq!(layout(&slots, &p, None, 1.0)[3].1, p.base);
        assert!(layout(&slots, &p, Some(c), 0.5)[3].1 < p.max);
        // Los iconos no se pisan.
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
