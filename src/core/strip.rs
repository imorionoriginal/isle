//! Workspaces sliding past: they lie side by side on one strip and a single camera
//! moves over it. However fast somebody switches, two of them never overlap, and
//! the layout inside a workspace can go on moving by itself meanwhile.
use super::anim::{Glide, CALM};

#[derive(Clone, Debug)]
pub struct Strip {
    camera: Glide,
    /// Where each workspace lies; None when it is not on the strip.
    places: Vec<Option<f32>>,
}

impl Strip {
    pub fn new(spaces: usize) -> Strip {
        Strip { camera: Glide::new(0.0), places: vec![None; spaces] }
    }
    /// How far a workspace is from its resting place, in pixels.
    pub fn offset(&self, space: usize, now: f64) -> f32 {
        self.places[space].map_or(0.0, |p| p - self.camera.get(now))
    }
    pub fn moving(&self, now: f64) -> bool {
        self.places.iter().any(|p| p.is_some()) && !self.camera.done(now)
    }
    pub fn on(&self, space: usize) -> bool {
        self.places[space].is_some()
    }
    /// Slides from the workspace in view to another. Returns those that had to leave
    /// the strip at once because the new one takes their place.
    pub fn go(&mut self, from: usize, to: usize, width: f32, ms: f32, now: f64) -> Vec<usize> {
        let mut gone = vec![];
        if !self.moving(now) {
            gone = self.clear(from);
        }
        let base = *self.places[from].get_or_insert(0.0);
        if self.places[to].is_none() {
            let p = base + if to > from { width } else { -width };
            for (i, o) in self.places.iter_mut().enumerate() {
                if o.is_some_and(|o| (o - p).abs() < width * 0.5) {
                    *o = None;
                    gone.push(i);
                }
            }
            self.places[to] = Some(p);
        }
        self.camera.go_with(self.places[to].unwrap_or(base), ms, now, CALM);
        gone
    }
    /// Ends the slide with `stays` in view and returns the others that were on the strip.
    pub fn clear(&mut self, stays: usize) -> Vec<usize> {
        self.camera.set(0.0);
        self.places.iter_mut().enumerate().filter_map(|(i, p)| p.take().filter(|_| i != stays).map(|_| i)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const W: f32 = 1920.0;

    fn apart(s: &Strip, now: f64) {
        let v: Vec<f32> = (0..10).filter(|i| s.on(*i)).map(|i| s.offset(i, now)).collect();
        for (i, a) in v.iter().enumerate() {
            for b in &v[i + 1..] {
                assert!((a - b).abs() > W - 0.5, "{a} and {b} overlap at {now}");
            }
        }
    }
    #[test]
    fn one_switch() {
        let mut s = Strip::new(10);
        assert!(s.go(0, 1, W, 550.0, 0.0).is_empty());
        assert_eq!((s.offset(0, 0.0), s.offset(1, 0.0)), (0.0, W));
        assert!(s.moving(300.0));
        assert_eq!((s.offset(0, 600.0), s.offset(1, 600.0)), (-W, 0.0));
        assert_eq!(s.clear(1), [0]);
        assert_eq!(s.offset(1, 600.0), 0.0);
    }
    #[test]
    fn turning_around_has_no_jump() {
        let mut s = Strip::new(10);
        s.go(0, 1, W, 550.0, 0.0);
        let (a, b) = (s.offset(0, 120.0), s.offset(1, 120.0));
        s.go(1, 0, W, 550.0, 120.0);
        assert!((s.offset(0, 120.0) - a).abs() < 0.1 && (s.offset(1, 120.0) - b).abs() < 0.1);
        assert_eq!(s.offset(0, 700.0), 0.0);
    }
    #[test]
    fn hurried_switching_never_overlaps_or_jumps() {
        let (mut s, mut at, mut now, mut seed) = (Strip::new(10), 0usize, 0.0, 7u32);
        for _ in 0..3000 {
            seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
            let to = (seed >> 16) as usize % 10;
            if to != at {
                let before = s.offset(at, now);
                let gone = s.go(at, to, W, 550.0, now);
                assert!(!gone.contains(&at) && !gone.contains(&to));
                assert!((s.offset(at, now) - before).abs() < 0.5);
                at = to;
            }
            for _ in 0..(seed >> 8) % 12 {
                now += 16.0;
                apart(&s, now);
            }
        }
        assert_eq!(s.offset(at, now + 600.0), 0.0);
    }
}
