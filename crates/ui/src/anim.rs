//! Animaciones: un resorte amortiguado da el "rebote" característico de la isla.

#[derive(Debug, Clone, Copy)]
pub struct Spring {
    pub value: f32,
    velocity: f32,
    stiffness: f32,
    damping: f32,
}

impl Spring {
    pub fn new(value: f32) -> Self {
        // ζ ≈ 0.72: un pequeño rebote sin oscilar de más.
        Self { value, velocity: 0.0, stiffness: 320.0, damping: 26.0 }
    }

    /// Avanza `dt` segundos hacia `target`. Devuelve `true` si sigue en movimiento.
    pub fn step(&mut self, target: f32, dt: f32) -> bool {
        if crate::theme::reduced_motion() {
            self.value = target;
            self.velocity = 0.0;
            return false;
        }
        // Subpasos para que sea estable aunque un frame llegue tarde.
        let steps = (dt / 0.004).ceil().max(1.0) as u32;
        let h = dt / steps as f32;
        for _ in 0..steps {
            let force = (target - self.value) * self.stiffness - self.velocity * self.damping;
            self.velocity += force * h;
            self.value += self.velocity * h;
        }
        if (target - self.value).abs() < 0.25 && self.velocity.abs() < 2.0 {
            self.value = target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

/// Aproximación exponencial sin rebote (para opacidades).
pub fn approach(value: &mut f32, target: f32, dt: f32, speed: f32) -> bool {
    if crate::theme::reduced_motion() {
        *value = target;
        return false;
    }
    *value += (target - *value) * (1.0 - (-dt * speed).exp());
    if (target - *value).abs() < 0.004 {
        *value = target;
        false
    } else {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spring_settles_on_target() {
        let mut s = Spring::new(0.0);
        let mut moving = true;
        for _ in 0..300 {
            moving = s.step(100.0, 1.0 / 60.0);
        }
        assert!(!moving);
        assert_eq!(s.value, 100.0);
    }

    #[test]
    fn approach_settles() {
        let mut v = 0.0;
        for _ in 0..200 {
            approach(&mut v, 1.0, 1.0 / 60.0, 12.0);
        }
        assert_eq!(v, 1.0);
    }
}
