//! Cubic bezier easing, the same curves the Hyprland setup uses.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve(pub f32, pub f32, pub f32, pub f32);

/// Calm start, no bounce. Used nearly everywhere.
pub const CALM: Curve = Curve(0.22, 1.0, 0.36, 1.0);
/// Leaving the screen.
pub const EXIT: Curve = Curve(0.4, 0.0, 0.7, 0.2);

impl Curve {
    pub fn at(self, x: f32) -> f32 {
        if x <= 0.0 {
            return 0.0;
        }
        if x >= 1.0 {
            return 1.0;
        }
        let b = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        let (mut lo, mut hi) = (0.0f32, 1.0f32);
        for _ in 0..22 {
            let m = (lo + hi) / 2.0;
            if b(self.0, self.2, m) < x {
                lo = m
            } else {
                hi = m
            }
        }
        b(self.1, self.3, (lo + hi) / 2.0)
    }
}

/// A value that glides to its target. Time is passed in, so it is easy to test.
#[derive(Clone, Copy, Debug)]
pub struct Glide {
    from: f32,
    to: f32,
    start: f64,
    ms: f32,
    curve: Curve,
}

impl Glide {
    pub fn new(v: f32) -> Self {
        Glide { from: v, to: v, start: 0.0, ms: 0.0, curve: CALM }
    }
    pub fn get(&self, now: f64) -> f32 {
        if self.done(now) {
            return self.to;
        }
        let t = ((now - self.start) as f32 / self.ms).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * self.curve.at(t)
    }
    pub fn target(&self) -> f32 {
        self.to
    }
    pub fn done(&self, now: f64) -> bool {
        self.ms <= 0.0 || now - self.start >= self.ms as f64
    }
    pub fn go(&mut self, to: f32, ms: f32, now: f64) {
        self.go_with(to, ms, now, CALM)
    }
    pub fn go_with(&mut self, to: f32, ms: f32, now: f64, curve: Curve) {
        if (to - self.to).abs() < 0.001 {
            return;
        }
        *self = Glide { from: self.get(now), to, start: now, ms, curve };
    }
    pub fn set(&mut self, v: f32) {
        *self = Glide::new(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn curve_ends_and_grows() {
        assert_eq!(CALM.at(0.0), 0.0);
        assert_eq!(CALM.at(1.0), 1.0);
        let mut last = 0.0;
        for i in 1..=50 {
            let v = CALM.at(i as f32 / 50.0);
            assert!(v >= last - 1e-4);
            last = v;
        }
    }
    #[test]
    fn glide_can_be_redirected_without_a_jump() {
        let mut g = Glide::new(0.0);
        g.go(100.0, 400.0, 1000.0);
        let mid = g.get(1100.0);
        g.go(0.0, 400.0, 1100.0);
        assert!((g.get(1100.0) - mid).abs() < 0.01);
        assert_eq!(g.get(1600.0), 0.0);
    }
}
