//! The dock. Icons grow near the pointer, running apps have dots.
use super::bar::hop;
use super::gfx::*;
use super::ui::*;
use crate::core::anim::CALM;
use crate::core::config::Config;

pub const HEIGHT: f32 = 140.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub key: String,
    pub name: String,
    pub windows: Vec<isize>,
    pub active: bool,
    pub pinned: bool,
}

pub struct Dock {
    pub l: Layer,
    pub ani: Ani,
    pub hits: Hits,
    pub zones: Vec<R>,
    pub items: Vec<Item>,
    pub empty_desk: bool,
    born: f64,
    held: f64,
    launching: Option<(String, f64)>,
    note: Option<(String, f64)>,
    label: String,
    pub wake: f64,
}

impl Dock {
    pub fn new(l: Layer, now: f64) -> Dock {
        Dock { l, ani: Ani::default(), hits: vec![], zones: vec![], items: vec![], empty_desk: true, born: now, held: -1e9, launching: None, note: None, label: String::new(), wake: f64::MAX }
    }
    pub fn launched(&mut self, key: &str, now: f64) {
        self.launching = Some((key.into(), now));
        self.l.dirty = true;
    }
    pub fn note(&mut self, s: &str, now: f64) {
        self.note = Some((s.into(), now));
        self.l.dirty = true;
    }
    pub fn draw(&mut self, g: &Gfx, st: &St, cfg: &Config, now: f64) {
        let (w, h) = (self.l.w, self.l.h);
        let mut pics = std::mem::take(&mut self.l.pics);
        let Some(mut s) = self.l.s.take() else { return };
        if let Err(e) = s.draw(g, w, h, |cv| self.paint(cv, &mut pics, st, cfg, now)) {
            super::util::log(format!("dock: {}", e.message()));
        }
        self.l.s = Some(s);
        self.l.pics = pics;
        self.l.dirty = self.ani.busy;
    }

    /// One picture; also used by `examples/showcase.rs`.
    pub fn paint(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, cfg: &Config, now: f64) {
        self.hits.clear();
        self.zones.clear();
        self.ani.begin(now);
        self.ani.on = cfg.look.animations;
        self.ani.speed = cfg.look.speed;
        self.wake = f64::MAX;
        let (width, height) = self.l.size();
        let m = self.l.mouse;
        let body_w = self.ani.to("width", self.items.len() as f32 * 48.0 + 13.0 + 40.0 + 28.0 + 16.0, 420.0);
        let x0 = (width - body_w) / 2.0;
        let up = self.ani.from("up", 0.0, self.wanted(cfg, now) as u8 as f32, 560.0, CALM);
        let y = height - 10.0 - 56.0 + 80.0 * (1.0 - up);
        // The strip at the very edge, or the whole dock while it is up.
        let zone = if up > 0.5 { r(x0, height - 72.0, body_w, 72.0) } else { r(x0, height - 2.0, body_w, 2.0) };
        self.zones.push(zone);
        let inside = zone.has(m.0, m.1);
        if inside {
            self.held = now;
        } else if now - self.held < 450.0 {
            self.wake = self.wake.min(self.held + 451.0);
        }
        // The first look at a new pointer position decides the target of the next frame.
        if self.wanted(cfg, now) != (up > 0.0) && !self.ani.busy {
            self.ani.busy = true;
        }
        if up <= 0.001 {
            return;
        }
        let body = r(x0, y, body_w, 56.0);
        cv.island(body, 20.0, 0.66);
        let near = self.ani.to("near", inside as u8 as f32, 320.0);
        let mut hovered: Option<(String, f32)> = None;
        for (i, it) in self.items.clone().iter().enumerate() {
            let cell = r(x0 + 8.0 + i as f32 * 48.0, y, 48.0, 56.0);
            let c = cell.x + 24.0;
            let hover = cell.has(m.0, m.1);
            let k = (-((m.0 - c) / 44.0).powi(2)).exp() * near;
            let size = 35.0 * (1.0 + 0.38 * k);
            let mut jump = 0.0;
            if let Some((key, t)) = self.launching.clone() {
                if key == it.key {
                    if it.windows.is_empty() && now - t < 3900.0 {
                        jump = hop((((now - t) % 560.0) / 560.0) as f32, 0.46) * 14.0;
                        self.ani.busy = true;
                    } else {
                        self.launching = None;
                    }
                }
            }
            let run = !it.windows.is_empty();
            let a = self.ani.to(format!("a{}", it.key), if run || hover { 1.0 } else { 0.6 }, 200.0);
            let bottom = y + 47.0 - 5.0 * k - jump;
            app_icon(cv, pics, st, &it.key, &it.name, r(c - size / 2.0, bottom - size, size, size), a);
            let n = it.windows.len().min(3);
            let first = self.ani.to(format!("d{}", it.key), if it.active { 14.0 } else { 4.0 }, 420.0);
            let total = if n == 0 { 0.0 } else { first + (n - 1) as f32 * 7.0 };
            let mut dx = c - total / 2.0;
            for j in 0..n {
                let w = if j == 0 { first } else { 4.0 };
                cv.fill(r(dx, y + 48.0, w, 4.0), 2.0, fg(), if it.active { 0.95 } else { 0.4 });
                dx += w + 3.0;
            }
            if hover {
                hovered = Some((it.name.clone(), c));
            }
            self.hits.push((cell, Hit::App(i)));
        }
        let x = x0 + 8.0 + self.items.len() as f32 * 48.0;
        cv.fill(r(x + 6.0, y + 16.0, 1.0, 24.0), 0.0, fg(), 0.15);
        for (cell, icon, size, h, name) in [
            (r(x + 13.0, y, 40.0, 56.0), "apps", 24.0, Hit::Launcher, "Apps"),
            (r(x + 53.0, y, 28.0, 56.0), "keep", 17.0, Hit::KeepDock, if cfg.dock.keep_open { "Auto-hide" } else { "Keep open" }),
        ] {
            let hover = cell.has(m.0, m.1);
            let k = self.ani.to(format!("b{icon}"), if hover { 1.12 } else { 1.0 }, 220.0);
            let (cx, cy) = (cell.x + cell.w / 2.0, cell.y + 28.0);
            let turn = if h == Hit::KeepDock { self.ani.to("pin", if cfg.dock.keep_open { 0.0 } else { 40.0 }, 420.0) } else { 0.0 };
            cv.rotate(cx, cy, turn, |cv| cv.icon(icon, cx, cy, size * k, h == Hit::KeepDock && cfg.dock.keep_open, fg(), if hover { 1.0 } else if h == Hit::KeepDock { 0.4 } else { 0.8 }));
            if hover {
                hovered = Some((name.into(), cx));
            }
            self.hits.push((cell, h));
        }
        // Name bubble
        if let Some((n, t)) = &self.note {
            if now - t < 1400.0 {
                if let Some(h) = &mut hovered {
                    h.0 = n.clone();
                }
                self.wake = self.wake.min(t + 1401.0);
            } else {
                self.note = None;
            }
        }
        let b = self.ani.from("bubble", 0.0, hovered.is_some() as u8 as f32, 200.0, CALM);
        if let Some((n, c)) = hovered {
            let first = b < 0.05;
            self.label = n;
            if first {
                self.ani.forget("bubbleX");
            }
            self.ani.to("bubbleX", c, 260.0);
        }
        if b > 0.01 && !self.label.is_empty() {
            let c = self.ani.to_last("bubbleX");
            let w = cv.g.measure(&self.label, 13.0, 400) + 24.0;
            let q = r(c - w / 2.0, y - 42.0 + 8.0 * (1.0 - b), w, 28.0);
            let label = self.label.clone();
            cv.fade(b, |cv| {
                cv.island(q, 14.0, 0.8);
                cv.text(&label, c, q.y + 14.0, 13.0, 400, fg(), 1.0, Align::Center, 400.0);
            });
        }
    }

    fn wanted(&self, cfg: &Config, now: f64) -> bool {
        now - self.born > 700.0 && (cfg.dock.keep_open || self.empty_desk || now - self.held < 450.0)
    }
    pub fn start_deadline(&self) -> f64 {
        self.born + 701.0
    }
}
