//! The bar: three islands, the window title, the weather and one owl.
use super::gfx::*;
use super::services::Status;
use super::ui::*;
use crate::core::anim::CALM;
use crate::core::config::Config;
use crate::core::pixel;
use crate::core::weather::{describe, sky};

pub const HEIGHT: f32 = 420.0;

pub struct Bar {
    pub l: Layer,
    pub ani: Ani,
    pub hits: Hits,
    pub zones: Vec<R>,
    pub mon: usize,
    born: f64,
    pub active: usize,
    came_from: usize,
    hop: f64,
    pub faces: Vec<Option<(String, String)>>,
    pub title: String,
    title_old: String,
    title_at: f64,
    clock_since: Option<f64>,
    clock_open: bool,
    clock_left: f64,
    weather_open: bool,
    weather_left: f64,
    time: (String, String, f64),
    osd: f64,
    tray_open: bool,
    tray_left: f64,
    // owl
    look: (i32, f64),
    flap: f64,
    blink: f64,
    /// Next moment something changes by itself.
    pub wake: f64,
}

fn volume_icon(s: &Status) -> &'static str {
    if s.muted {
        "volume_off"
    } else if s.volume < 0.01 {
        "volume_mute"
    } else if s.volume < 0.5 {
        "volume_down"
    } else {
        "volume_up"
    }
}

impl Bar {
    pub fn new(l: Layer, mon: usize, now: f64) -> Bar {
        Bar {
            l, mon, ani: Ani::default(), hits: vec![], zones: vec![], born: now, active: 0, came_from: 0, hop: 0.0, faces: vec![None; 10], title: String::new(), title_old: String::new(),
            title_at: 0.0, clock_since: None, clock_open: false, clock_left: 0.0, weather_open: false, weather_left: 0.0, time: Default::default(), osd: -1e9, tray_open: false, tray_left: 0.0, look: (0, 0.0), flap: -1e9, blink: now + 3000.0, wake: f64::MAX,
        }
    }
    pub fn set_active(&mut self, ws: usize, now: f64) {
        if ws != self.active {
            self.came_from = self.active;
            self.active = ws;
            self.hop = now;
            self.look = (-1, now);
            self.l.dirty = true;
        }
    }
    pub fn set_title(&mut self, t: &str, now: f64) {
        let t = t.trim_start_matches(|c: char| !(c.is_alphanumeric() || "~/([".contains(c)));
        if t != self.title {
            self.title_old = std::mem::replace(&mut self.title, t.to_string());
            self.title_at = now;
            self.l.dirty = true;
        }
    }
    pub fn show_volume(&mut self, now: f64) {
        self.osd = now;
        self.look = (1, now);
        self.l.dirty = true;
    }
    pub fn flap(&mut self, now: f64) {
        self.flap = now;
        self.l.dirty = true;
    }
    /// When the owl closes its eyes next.
    pub fn blink_at(&mut self, at: f64) {
        self.blink = at;
    }
    pub fn toggle_tray(&mut self, now: f64) {
        self.tray_open = !self.tray_open;
        self.tray_left = now + 1500.0;
        self.l.dirty = true;
    }
    pub fn close_tray(&mut self) {
        self.tray_open = false;
        self.l.dirty = true;
    }
    pub fn toggle_weather(&mut self) {
        self.weather_open = !self.weather_open;
        self.l.dirty = true;
    }

    pub fn draw(&mut self, g: &Gfx, st: &St, cfg: &Config, now: f64) {
        let (w, h) = (self.l.w, self.l.h);
        let width = self.l.size().0;
        let mut pics = std::mem::take(&mut self.l.pics);
        let Some(mut s) = self.l.s.take() else { return };
        if let Err(e) = s.draw(g, w, h, |cv| self.paint(cv, &mut pics, st, cfg, width, now)) {
            super::util::log(format!("bar: {}", e.message()));
        }
        self.l.s = Some(s);
        self.l.pics = pics;
        self.l.dirty = self.ani.busy;
    }

    /// Islands come down one after another when the bar starts.
    fn drop_in(&mut self, order: usize) -> f32 {
        let t = self.ani.since(self.born + 150.0 + order as f64 * 110.0, 800.0);
        -64.0 * (1.0 - CALM.at(t))
    }

    /// One picture; also used by `examples/showcase.rs`.
    pub fn paint(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, cfg: &Config, width: f32, now: f64) {
        self.hits.clear();
        self.zones.clear();
        self.ani.begin(now);
        self.ani.on = cfg.look.animations;
        self.ani.speed = cfg.look.speed;
        self.wake = f64::MAX;
        let m = self.l.mouse;
        // ---- workspaces ----
        let y = 10.0 + self.drop_in(0);
        let (step, pill) = (26.0, 32.0);
        let isle = r(12.0, y, 12.0 + 9.0 * step + pill, 36.0);
        cv.island(isle, 18.0, 0.66);
        self.zones.push(isle);
        self.hits.push((isle, Hit::Nothing));
        let right = self.active >= self.came_from;
        let left_edge = 6.0 + self.active as f32 * step;
        let a = self.ani.to("pillL", left_edge, if right { 560.0 } else { 300.0 });
        let b = self.ani.to("pillR", left_edge + pill, if right { 300.0 } else { 560.0 });
        cv.fill(r(isle.x + a + 1.0, y + 5.0, (b - a - 2.0).max(24.0), 26.0), 13.0, fg(), 0.16);
        let numbers = st.super_down.is_some_and(|t| now - t > 250.0);
        if let Some(t) = st.super_down.filter(|_| !numbers) {
            self.wake = self.wake.min(t + 251.0);
        }
        let n = self.ani.to("numbers", numbers as u8 as f32, 160.0);
        for i in 0..10 {
            let on = i == self.active;
            let x = self.ani.to(format!("ws{i}"), 6.0 + i as f32 * step + if i > self.active { pill - step } else { 0.0 }, 420.0);
            let cell = r(isle.x + x, y, if on { pill } else { step }, 36.0);
            let (cx, cy) = (cell.x + cell.w / 2.0, y + 18.0);
            let hover = cell.has(m.0, m.1);
            self.hits.push((cell, Hit::Workspace(i)));
            let face = self.faces[i].clone();
            let full = self.ani.to(format!("full{i}"), face.is_some() as u8 as f32, 260.0);
            let dot = self.ani.to(format!("dot{i}"), if on { 8.0 } else { 5.0 }, 420.0);
            let glow = self.ani.to(format!("glow{i}"), if on { 1.0 } else if hover { 0.8 } else { 0.28 }, 200.0);
            cv.fill(r(cx - dot / 2.0, cy - dot / 2.0, dot, dot), dot / 2.0, fg(), glow * (1.0 - full) * (1.0 - n));
            if let Some((key, name)) = face {
                let k = self.ani.to(format!("big{i}"), if hover { 1.18 } else { 1.0 }, 260.0) * (0.3 + 0.7 * full);
                let hop = if on { hop(self.ani.since(self.hop, 380.0), 0.42) * 5.0 } else { 0.0 };
                let s = 18.0 * k;
                app_icon(cv, pics, st, &key, &name, r(cx - s / 2.0, cy - s / 2.0 - hop, s, s), full * (1.0 - n) * if on { 1.0 } else { 0.6 });
            }
            cv.text(&(i + 1).to_string(), cx, cy, 12.0, 600, fg(), n, Align::Center, 40.0);
        }

        // ---- window title ----
        let y = 10.0 + self.drop_in(1);
        let has = cfg.bar.title && !self.title.is_empty();
        let text_w = cv.g.measure(&self.title, 13.0, 400).min(250.0);
        let tw = self.ani.from("titleW", 0.0, if has { text_w + 30.0 } else { 0.0 }, 420.0, CALM);
        let ta = self.ani.from("titleA", 0.0, has as u8 as f32, 260.0, CALM);
        if ta > 0.01 && tw > 8.0 {
            let q = r(isle.x + isle.w + 8.0, y, tw, 36.0);
            let t = self.ani.since(self.title_at, 510.0) * 510.0;
            let (old, new, old_a) = (self.title_old.clone(), self.title.clone(), 1.0 - t / 130.0);
            cv.fade(ta, |cv| {
                cv.island(q, 18.0, 0.66);
                cv.clip(q, |cv| {
                    if t < 130.0 {
                        cv.text(&old, q.x + 15.0, q.y + 18.0 - 10.0 * (t / 130.0).powi(2), 13.0, 400, dim(), old_a, Align::Left, 250.0);
                    } else {
                        let k = CALM.at((t - 130.0) / 380.0);
                        cv.text(&new, q.x + 15.0, q.y + 18.0 + 10.0 * (1.0 - k), 13.0, 400, dim(), k, Align::Left, 250.0);
                    }
                });
            });
        }

        let clock = self.clock(cv, pics, st, cfg, width, now, m);
        self.weather(cv, st, clock.x + clock.w + 8.0, now, m);
        let q = self.status(cv, st, width, now, m);
        if cfg.bar.tray {
            self.tray(cv, pics, st, cfg, q.x - 8.0, now, m);
        }
        if cfg.bar.owl {
            self.owl(cv, st, clock.x - 8.0 - 32.0, now);
        }
    }

    fn clock(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, cfg: &Config, width: f32, now: f64, m: (f32, f32)) -> R {
        let y = 10.0 + self.drop_in(2);
        let song = st.media.as_ref();
        let playing = song.is_some_and(|s| s.playing);
        let has_lyrics = cfg.bar.lyrics && song.is_some() && !st.lyrics.is_empty();
        let line = if has_lyrics && playing { crate::core::lyrics::index_at(&st.lyrics, st.position()) } else { None };
        if has_lyrics && playing {
            // Wake exactly when the next line starts.
            let pos = st.position();
            if let Some(n) = st.lyrics.iter().find(|l| l.at_ms > pos) {
                self.wake = self.wake.min(now + (n.at_ms - pos) as f64 + 5.0);
            }
        }
        let words = line.map(|i| st.lyrics[i].text.clone()).filter(|t| !t.is_empty());

        let clock_w = cv.g.measure(&st.time, 15.0, 550);
        let temp = st.weather.as_ref().map(|w| format!("{}°", w.temp)).unwrap_or_default();
        let side = cv.g.measure(&temp, 12.0, 500).max(cv.g.measure(&st.date, 12.0, 500));
        let narrow = match &words {
            Some(t) => 40.0 + clock_w + 14.0 + cv.g.measure(t, 13.0, 500).clamp(60.0, 380.0) + 48.0,
            None => clock_w + 2.0 * if playing { 50.0 } else { side + 28.0 },
        };
        let narrow = self.ani.to("clockW", narrow, 420.0);
        let card_w = self.ani.to("cardW", if has_lyrics { 440.0 } else { 340.0 }, 420.0);
        let card_h = self.ani.to("cardH", 184.0 + if song.is_some() { 72.0 } else { 0.0 } + if has_lyrics { 104.0 } else { 0.0 }, 420.0);

        // Opens when the pointer rests on it, closes a moment after it leaves.
        let p0 = self.ani.to("clock", self.clock_open as u8 as f32, 460.0);
        let (cw, ch) = (lerp(narrow, card_w, p0), lerp(36.0, card_h, p0));
        let q = r((width - cw) / 2.0, y, cw, ch);
        let over = q.has(m.0, m.1);
        if over {
            self.clock_left = now;
            let since = *self.clock_since.get_or_insert(now);
            if !self.clock_open {
                if now - since >= 160.0 {
                    self.clock_open = true;
                    self.ani.busy = true;
                } else {
                    self.wake = self.wake.min(since + 161.0);
                }
            }
        } else {
            self.clock_since = None;
            if self.clock_open {
                if now - self.clock_left >= 260.0 {
                    self.clock_open = false;
                    self.ani.busy = true;
                } else {
                    self.wake = self.wake.min(self.clock_left + 261.0);
                }
            }
        }
        let p = p0;
        cv.island(q, lerp(18.0, 26.0, p), lerp(0.66, 0.8, p));
        self.zones.push(q);
        self.hits.push((q, Hit::Nothing));
        let cx = q.x + q.w / 2.0;

        // Closed state
        let small = (1.0 - p * 2.5).max(0.0);
        let quiet = self.ani.to("quiet", !playing as u8 as f32, 260.0);
        let clock_x = if words.is_some() { q.x + 40.0 + clock_w / 2.0 } else { cx };
        cv.fade(small, |cv| {
            let gap = (q.w - clock_w) / 2.0;
            cv.text(&temp, q.x + gap / 2.0 + 3.0, q.y + 18.0, 12.0, 500, dim(), quiet, Align::Center, 100.0);
            cv.text(&st.date, q.x + q.w - gap / 2.0 - 3.0, q.y + 18.0, 12.0, 500, dim(), quiet, Align::Center, 100.0);
        });
        if small > 0.0 {
            let art = pics.get(cv, &format!("art{}", st.art_serial), st.art.as_ref());
            cv.fade(small * (1.0 - quiet), |cv| {
                cover(cv, art.as_ref(), r(q.x + 8.0, q.y + 7.0, 22.0, 22.0), 6.0);
                for (i, l) in st.level.iter().enumerate() {
                    let h = 2.0 + 14.0 * l.clamp(0.0, 1.0);
                    cv.fill(r(q.x + q.w - 13.0 - 26.0 + i as f32 * 4.0, q.y + 18.0 - h / 2.0, 2.0, h), 1.0, fg(), 0.8);
                }
            });
            if let Some(t) = &words {
                let i = line.unwrap_or(0);
                let k = self.ani.from(format!("lyr{i}"), 0.0, 1.0, 420.0, CALM);
                cv.fade(small, |cv| {
                    cv.text(t, q.x + 40.0 + clock_w + 14.0, q.y + 18.0 + 8.0 * (1.0 - k), 13.0, 500, fg(), k, Align::Left, 380.0);
                });
            }
        }
        // The clock grows into the card
        if self.time.0 != st.time {
            self.time = (st.time.clone(), std::mem::take(&mut self.time.0), now);
        }
        if p < 0.001 {
            let t = CALM.at(self.ani.since(self.time.2, 700.0));
            let mut x = clock_x - clock_w / 2.0;
            let old: Vec<char> = self.time.1.chars().collect();
            for (i, c) in st.time.chars().enumerate() {
                let w = cv.g.measure(&c.to_string(), 15.0, 550);
                let before = old.get(i).copied();
                if before.is_some_and(|b| b != c) && t < 1.0 {
                    cv.text(&before.unwrap_or(' ').to_string(), x, q.y + 18.0 - 14.0 * t, 15.0, 550, fg(), 1.0 - t, Align::Left, 40.0);
                    cv.text(&c.to_string(), x, q.y + 18.0 + 14.0 * (1.0 - t), 15.0, 550, fg(), t, Align::Left, 40.0);
                } else {
                    cv.text(&c.to_string(), x, q.y + 18.0, 15.0, 550, fg(), 1.0, Align::Left, 40.0);
                }
                x += w;
            }
        } else {
            let k = lerp(15.0 / 46.0, 1.0, p);
            let (x, yy) = (lerp(clock_x, cx, p), q.y + lerp(18.0, 42.0, p));
            cv.zoom(x, yy, k, k, |cv| {
                cv.text(&st.time, x, yy, 46.0, if p > 0.5 { 350 } else { 450 }, fg(), 1.0, Align::Center, 400.0);
            });
        }
        // Card
        let ca = ((p - 0.45) / 0.55).max(0.0);
        if ca <= 0.0 {
            return q;
        }
        let x0 = cx - card_w / 2.0;
        let art = pics.get(cv, &format!("art{}", st.art_serial), st.art.as_ref());
        let mut hits: Hits = vec![];
        cv.fade(ca, |cv| {
            cv.text(&st.date_long, cx, q.y + 82.0 + 10.0 * (1.0 - p), 14.0, 400, dim(), 1.0, Align::Center, 300.0);
            let col = (card_w - 44.0 - 32.0) / 3.0;
            let yy = q.y + 112.0 + 18.0 * (1.0 - p);
            let items = [
                ("Weather", if temp.is_empty() { "–".to_string() } else { temp.clone() }, -1.0),
                ("CPU", format!("{}%", (st.status.cpu * 100.0).round()), st.status.cpu),
                ("Memory", format!("{}%", (st.status.memory * 100.0).round()), st.status.memory),
            ];
            for (i, (name, val, k)) in items.iter().enumerate() {
                let x = x0 + 22.0 + i as f32 * (col + 16.0);
                cv.text(val, x, yy + 10.0, 17.0, 500, fg(), 1.0, Align::Left, col);
                cv.text(name, x, yy + 30.0, 12.0, 400, dim(), 1.0, Align::Left, col);
                if *k >= 0.0 {
                    cv.fill(r(x, yy + 42.0, col, 2.0), 1.0, fg(), 0.12);
                    cv.fill(r(x, yy + 42.0, col * k * p, 2.0), 1.0, fg(), 1.0);
                }
            }
            if let Some(s) = song {
                let yy = q.y + 184.0 + 26.0 * (1.0 - p);
                cover(cv, art.as_ref(), r(x0 + 22.0, yy, 48.0, 48.0), 10.0);
                let room = card_w - 44.0 - 60.0 - 124.0;
                cv.text(&crate::core::lyrics::clean_title(&s.title), x0 + 82.0, yy + 15.0, 14.0, 550, fg(), 1.0, Align::Left, room);
                cv.text(&s.artist, x0 + 82.0, yy + 34.0, 12.0, 400, dim(), 1.0, Align::Left, room);
                let buttons = [("lyrics", Hit::Lyrics), ("skip_previous", Hit::Media("previous")), (if s.playing { "pause" } else { "play_arrow" }, Hit::Media("toggle")), ("skip_next", Hit::Media("next"))];
                for (i, (icon, h)) in buttons.into_iter().enumerate() {
                    let b = r(x0 + card_w - 22.0 - 120.0 + i as f32 * 30.0, yy + 8.0, 30.0, 32.0);
                    let dim = h == Hit::Lyrics && !cfg.bar.lyrics;
                    cv.icon(icon, b.x + 15.0, b.y + 16.0, 22.0, true, fg(), if dim { 0.3 } else if b.has(m.0, m.1) { 1.0 } else { 0.7 });
                    hits.push((b, h));
                }
            }
            if has_lyrics {
                let i = crate::core::lyrics::index_at(&st.lyrics, st.position());
                let yy = q.y + 262.0 + 30.0 * (1.0 - p);
                let at = i.map_or(-1, |i| i as i32);
                for (row, d) in [(0, -1), (1, 0), (2, 1)] {
                    let j = at + d;
                    if j >= 0 && (j as usize) < st.lyrics.len() {
                        cv.text(&st.lyrics[j as usize].text, cx, yy + row as f32 * 30.0, if d == 0 { 16.0 } else { 13.0 }, if d == 0 { 600 } else { 400 }, fg(), if d == 0 { 1.0 } else { 0.4 }, Align::Center, card_w - 40.0);
                    }
                }
            }
        });
        self.hits.extend(hits);
        q
    }

    fn weather(&mut self, cv: &mut Cv, st: &St, x: f32, now: f64, m: (f32, f32)) {
        let Some(w) = &st.weather else { return };
        let y = 10.0 + self.drop_in(3);
        let p = self.ani.to("weather", self.weather_open as u8 as f32, 520.0);
        let q = r(x, y, lerp(36.0, 320.0, p), lerp(36.0, 262.0, p));
        let over = q.has(m.0, m.1);
        if over || !self.weather_open {
            self.weather_left = now;
        } else if now - self.weather_left > 700.0 {
            self.weather_open = false;
            self.ani.busy = true;
        } else {
            self.wake = self.wake.min(self.weather_left + 701.0);
        }
        let seen = self.ani.to("weatherBg", (over || p > 0.0) as u8 as f32, 200.0);
        if seen > 0.01 {
            cv.fade(seen, |cv| cv.island(q, lerp(18.0, 26.0, p), lerp(0.5, 0.8, p)));
        }
        self.zones.push(q);
        self.hits.push((q, Hit::Weather));
        let night = st.hour < 7 || st.hour >= 18;
        let kind = sky(w.code, night);
        let beat = if matches!(kind, crate::core::weather::Sky::Rain) { 280.0 } else { 800.0 };
        if !matches!(kind, crate::core::weather::Sky::Cloud) {
            self.wake = self.wake.min(((now / beat).floor() + 1.0) * beat);
        }
        let art = pixel::sky_art(kind, (now / beat) as u32 % 4);
        let k = lerp(self.ani.to("weatherZoom", if over { 1.12 } else { 1.0 }, 220.0), 2.2, p) * 2.0;
        let (cx, cy) = (q.x + lerp(18.0, 47.0, p), q.y + lerp(18.0, 45.0, p));
        let cols = art.first().map_or(0, |r| r.len()) as f32;
        cv.pixels(&art, cx - cols * k / 2.0, cy - art.len() as f32 * k / 2.0, k, sky_ink);
        let a = ((p - 0.4) / 0.6).max(0.0);
        cv.fade(a, |cv| {
            cv.text(&format!("{}°", w.temp), q.x + 92.0, q.y + 40.0 + 10.0 * (1.0 - p), 38.0, 350, fg(), 1.0, Align::Left, 80.0);
            cv.text(describe(w.code), q.x + 172.0, q.y + 32.0, 14.0, 550, fg(), 1.0, Align::Left, 130.0);
            cv.text(&w.city, q.x + 172.0, q.y + 51.0, 12.0, 400, dim(), 1.0, Align::Left, 130.0);
            let cells = [
                ("Feels like", format!("{}°", w.feels)), ("Humidity", format!("{}%", w.humidity)), ("Wind", format!("{} km/h", w.wind_kmph)),
                ("Rain", format!("{} mm", w.precip_mm)), ("Sunrise", w.sunrise.clone()), ("Sunset", w.sunset.clone()),
            ];
            for (i, (name, v)) in cells.iter().enumerate() {
                let (cx, cy) = (q.x + 22.0 + (i % 3) as f32 * 92.0, q.y + 96.0 + (i / 3) as f32 * 40.0 + 16.0 * (1.0 - p));
                cv.text(v, cx, cy, 14.0, 550, fg(), 1.0, Align::Left, 90.0);
                cv.text(name, cx, cy + 17.0, 11.0, 400, dim(), 1.0, Align::Left, 90.0);
            }
            cv.fill(r(q.x + 22.0, q.y + 174.0, 276.0 * p, 1.0), 0.0, fg(), 0.12);
            for (i, d) in w.days.iter().enumerate() {
                let (dx, dy) = (q.x + 22.0 + i as f32 * 92.0, q.y + 192.0 + 22.0 * (1.0 - p));
                cv.text(&d.name, dx, dy, 12.0, 400, dim(), 1.0, Align::Left, 90.0);
                let art = pixel::sky_art(sky(d.code, false), 0);
                cv.pixels(&art, dx, dy + 14.0, 2.0, sky_ink);
                cv.text(&format!("{}° {}°", d.max, d.min), dx + 32.0, dy + 22.0, 13.0, 550, fg(), 1.0, Align::Left, 60.0);
                cv.text(&format!("{}% rain", d.rain), dx + 32.0, dy + 38.0, 10.0, 400, dim(), 1.0, Align::Left, 60.0);
            }
        });
    }

    fn status(&mut self, cv: &mut Cv, st: &St, width: f32, now: f64, m: (f32, f32)) -> R {
        let y = 10.0 + self.drop_in(3);
        let s = &st.status;
        let osd = now - self.osd < 1500.0;
        if osd {
            self.wake = self.wake.min(self.osd + 1501.0);
        }
        let mut icons = vec![if s.mic_muted { "mic_off" } else { "mic" }, if s.online { "wifi" } else { "wifi_off" }, volume_icon(s)];
        if st.super_down.is_some() && super::events::paused() || super::events::paused() {
            icons.insert(0, "keyboard_off");
        }
        let battery = s.battery;
        let inner = icons.len() as f32 * 30.0 - 12.0 + battery.map_or(0.0, |_| 12.0 + 24.0 + 6.0 + 22.0 + if s.charging { 16.0 } else { 0.0 });
        let w = self.ani.to("statusW", if osd { 210.0 } else { inner + 28.0 }, 420.0);
        let q = r(width - 12.0 - w, y, w, 36.0);
        cv.island(q, 18.0, 0.66);
        self.zones.push(q);
        self.hits.push((q, Hit::Status));
        let _ = m;
        let o = self.ani.to("osd", osd as u8 as f32, 200.0);
        let cy = q.y + 18.0;
        cv.clip(q, |cv| {
            cv.fade(1.0 - o, |cv| {
                let mut x = q.x + q.w - 14.0 - inner;
                for i in &icons {
                    cv.icon(i, x + 9.0, cy, 18.0, true, fg(), 1.0);
                    x += 30.0;
                }
                if let Some(b) = battery {
                    let c = if b <= 20 && !s.charging { alert() } else { fg() };
                    cv.fill(r(x, cy - 6.0, 24.0, 12.0), 4.0, c, 0.22);
                    cv.fill(r(x + 2.0, cy - 4.0, (20.0 * b as f32 / 100.0).max(3.0), 8.0), 2.5, c, 1.0);
                    cv.text(&b.to_string(), x + 30.0, cy, 13.0, 550, c, 1.0, Align::Left, 40.0);
                    if s.charging {
                        cv.icon("bolt", x + 60.0, cy, 14.0, true, c, 1.0);
                    }
                }
            });
            cv.fade(o, |cv| {
                cv.icon(volume_icon(s), q.x + 23.0, cy, 18.0, true, fg(), 1.0);
                let room = q.w - 44.0 - 50.0;
                cv.fill(r(q.x + 44.0, cy - 2.0, room, 4.0), 2.0, fg(), 0.15);
                cv.fill(r(q.x + 44.0, cy - 2.0, room * if s.muted { 0.0 } else { s.volume }, 4.0), 2.0, fg(), 1.0);
                cv.text(&format!("{}", (s.volume * 100.0).round()), q.x + q.w - 14.0, cy, 13.0, 550, fg(), 1.0, Align::Right, 40.0);
            });
        });
        q
    }

    /// Background programs: the pinned ones on the bar, all of them behind the arrow.
    #[allow(clippy::too_many_arguments)]
    fn tray(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, cfg: &Config, right: f32, now: f64, m: (f32, f32)) {
        let y = 10.0 + self.drop_in(3);
        let pinned = |t: &super::tray::Item| cfg.bar.tray_pinned.contains(&t.exe);
        let on_bar: Vec<_> = st.tray.iter().filter(|t| pinned(t)).collect();
        let shown = self.ani.from("trayA", 0.0, !st.tray.is_empty() as u8 as f32, 260.0, CALM);
        if shown < 0.01 {
            self.tray_open = false;
            return;
        }
        let w = self.ani.to("trayW", 36.0 + on_bar.len() as f32 * 28.0, 420.0);
        let q = r(right - w, y, w, 36.0);
        let p = self.ani.to("trayP", self.tray_open as u8 as f32, if self.tray_open { 420.0 } else { 220.0 });
        let mut hits: Hits = vec![];
        let mut icon = |cv: &mut Cv, t: &super::tray::Item, q: R, a: f32| {
            if let Some(b) = pics.get(cv, &format!("tray{}", t.serial), t.icon.as_ref()) {
                cv.bitmap(&b, q, a);
            }
        };
        cv.fade(shown, |cv| {
            cv.island(q, 18.0, 0.66);
            let b = r(q.x, q.y, 34.0, 36.0);
            hits.push((q, Hit::Nothing));
            hits.push((b, Hit::Tray));
            cv.rotate(b.x + 18.0, b.y + 18.0, 180.0 * p, |cv| cv.icon("keyboard_arrow_down", b.x + 18.0, b.y + 18.0, 20.0, true, fg(), if b.has(m.0, m.1) { 1.0 } else { 0.75 }));
            cv.clip(q, |cv| {
                for (i, t) in on_bar.iter().enumerate() {
                    let c = r(q.x + 32.0 + i as f32 * 28.0, q.y, 28.0, 36.0);
                    let s = if c.has(m.0, m.1) { 20.0 } else { 18.0 };
                    icon(cv, t, r(c.x + 14.0 - s / 2.0, c.y + 18.0 - s / 2.0, s, s), 1.0);
                    hits.push((c, Hit::TrayIcon(t.hwnd, t.uid)));
                }
            });
        });
        self.zones.push(q);
        // The list
        if p > 0.005 {
            let rows = st.tray.len().min(8);
            let (cw, ch) = (280.0, rows as f32 * 40.0 + 16.0);
            let c = r(right - cw, y + 44.0 - 10.0 * (1.0 - p), cw, ch);
            cv.fade(p, |cv| {
                cv.island(c, 22.0, 0.8);
                for (i, t) in st.tray.iter().take(rows).enumerate() {
                    let l = r(c.x + 8.0, c.y + 8.0 + i as f32 * 40.0, cw - 16.0, 40.0);
                    let over = l.has(m.0, m.1);
                    let h = self.ani.to(format!("tr{}", i), over as u8 as f32, 120.0);
                    cv.fill(l, 14.0, fg(), 0.09 * h);
                    icon(cv, t, r(l.x + 12.0, l.y + 10.0, 20.0, 20.0), 1.0);
                    cv.text(&t.name, l.x + 44.0, l.y + 20.0, 13.0, 450, fg(), 0.95, Align::Left, l.w - 88.0);
                    let k = r(l.x + l.w - 38.0, l.y + 2.0, 36.0, 36.0);
                    let on = pinned(t);
                    cv.icon("keep", k.x + 18.0, k.y + 18.0, 17.0, on, if on { light() } else { fg() }, if on || k.has(m.0, m.1) { 1.0 } else { 0.25 + 0.3 * h });
                    if self.tray_open {
                        hits.push((l, Hit::TrayIcon(t.hwnd, t.uid)));
                        hits.push((k, Hit::TrayPin(t.exe.clone())));
                    }
                }
            });
            if self.tray_open {
                self.zones.push(r(c.x, q.y, cw, ch + 44.0));
            }
            if q.has(m.0, m.1) || r(c.x, q.y + 36.0, cw, ch + 8.0).has(m.0, m.1) {
                self.tray_left = now;
            } else if self.tray_open {
                if now - self.tray_left > 700.0 {
                    self.tray_open = false;
                    self.ani.busy = true;
                } else {
                    self.wake = self.wake.min(self.tray_left + 701.0);
                }
            }
        }
        self.hits.extend(hits);
    }

    fn owl(&mut self, cv: &mut Cv, st: &St, x: f32, now: f64) {
        let y0 = 19.0 + self.drop_in(4);
        self.hits.push((r(x, y0, 32.0, 28.0), Hit::Owl));
        self.zones.push(r(x, y0, 32.0, 28.0));
        let music = st.media.as_ref().is_some_and(|m| m.playing);
        let sleepy = st.status.battery.is_some_and(|b| b <= 20) && !st.status.charging && !st.assistant && !music;
        if now > self.blink + 170.0 {
            self.blink = now + 2800.0 + (now * 7.3) % 4000.0;
        }
        let blinking = now >= self.blink;
        self.wake = self.wake.min(if blinking { self.blink + 171.0 } else { self.blink });
        let look = if now - self.look.1 < 1100.0 {
            self.wake = self.wake.min(self.look.1 + 1101.0);
            if self.look.0 < 0 { pixel::Look::Left } else { pixel::Look::Right }
        } else {
            pixel::Look::Center
        };
        let t = self.ani.since(self.flap, 430.0);
        let y = y0 - hop(t, 0.44) * 10.0;
        let beat = (now / 420.0) as u32;
        if music {
            self.wake = self.wake.min((beat + 1) as f64 * 420.0);
        }
        let tilt = self.ani.to("tilt", if music && !sleepy { if beat % 2 == 0 { 6.0 } else { -6.0 } } else { 0.0 }, 380.0);
        cv.rotate(x + 16.0, y + 28.0, tilt, |cv| {
            if t < 1.0 {
                cv.pixels(&pixel::owl_wing_left(), x - 4.0, y + 12.0, 2.0, owl_ink);
                cv.pixels(&pixel::owl_wing_right(), x + 28.0, y + 12.0, 2.0, owl_ink);
            }
            cv.pixels(&pixel::owl(look, blinking || sleepy), x + 2.0, y, 2.0, owl_ink);
        });
        let c = self.ani.from("coffee", 0.0, st.assistant as u8 as f32, 420.0, CALM);
        cv.fade(c, |cv| cv.pixels(&pixel::coffee(), x - 14.0, y0 + 18.0 + 8.0 * (1.0 - c), 2.0, owl_ink));
        // Notes while music plays, z while asleep
        if music || sleepy {
            let every = if sleepy { 3800.0 } else { 2100.0 };
            let k = (now % every) as f32 / 1500.0;
            if k < 1.0 {
                let a = (k * 7.0).min(1.0) * ((1.0 - k) * 2.0).min(1.0);
                cv.text(if sleepy { "z" } else { "♪" }, x + 6.0 + ((now / every) as u32 % 3) as f32 * 7.0, y0 + 8.0 - 20.0 * k, 12.0, 700, dim(), a, Align::Left, 20.0);
                self.wake = self.wake.min(now + 33.0);
            } else {
                self.wake = self.wake.min(now + every - now % every);
            }
        }
    }
}

/// Up and down once; `peak` is where the top is.
pub fn hop(t: f32, peak: f32) -> f32 {
    if t >= 1.0 || t <= 0.0 {
        0.0
    } else if t < peak {
        1.0 - (1.0 - t / peak).powi(2)
    } else {
        1.0 - ((t - peak) / (1.0 - peak)).powi(2)
    }
}

pub fn cover(cv: &Cv, art: Option<&windows::Win32::Graphics::Direct2D::ID2D1Bitmap1>, q: R, radius: f32) {
    cv.fill(q, radius, fg(), 0.12);
    match art {
        Some(b) => cv.cover(b, q, radius, 1.0),
        None => cv.icon("music_note", q.x + q.w / 2.0, q.y + q.h / 2.0, q.h * 0.6, true, dim(), 1.0),
    }
}
