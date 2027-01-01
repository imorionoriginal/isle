//! The quick panel: a small sky with the time, then sound, switches and music
//! on one sheet of glass. Lines and light separate things, not boxes.
use super::gfx::*;
use super::overlay::*;
use super::ui::*;
use crate::core::pixel;
use crate::core::sun;
use crate::core::weather::{describe, Sky};

const WIDTH: f32 = 348.0;
const PAD: f32 = 26.0;
const SKY: f32 = 186.0;
const SOUND: f32 = 66.0;
const SWITCHES: f32 = 84.0;
const SONG: f32 = 106.0;
const FOOT: f32 = 46.0;
const BARS: usize = 38;

fn clock(s: f64) -> String {
    let s = s.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}

impl Overlay {
    pub(super) fn paint_panel(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, p: f32, now: f64) {
        let (w, _) = self.l.size();
        let song = self.ani.to("song", st.media.is_some() as u8 as f32, 360.0);
        let q = r(w - 12.0 - WIDTH, 56.0 - 18.0 * (1.0 - p), WIDTH, SKY + SOUND + SWITCHES + SONG * song + FOOT);
        cv.island(q, 28.0, 0.8);
        self.hits.push((q, Hit::Nothing));
        let mut y = q.y;
        self.sky(cv, st, q, p);
        y += SKY;
        self.sound(cv, st, q, y, p);
        y += SOUND;
        self.switches(cv, st, q, y);
        y += SWITCHES;
        if song > 0.01 {
            cv.clip(r(q.x, y, q.w, SONG * song), |cv| cv.fade(song, |cv| self.song(cv, pics, st, q, y, now)));
            y += SONG * song;
        }
        self.foot(cv, st, q, y);
    }

    fn line(cv: &Cv, q: R, y: f32) {
        cv.ray(r(q.x + PAD, y, q.w - 2.0 * PAD, 1.0), fg(), [0.0, 0.16, 0.0]);
    }

    /// The sun or the moon on its way, and the time below the arc.
    fn sky(&mut self, cv: &mut Cv, st: &St, q: R, p: f32) {
        let clock = sun::minutes(&st.time).unwrap_or(st.hour * 60);
        let w = st.weather.as_ref();
        let known = w.and_then(|w| Some((sun::minutes(&w.sunrise)?, sun::minutes(&w.sunset)?)));
        let (rise, set) = known.unwrap_or((360, 1080));
        let (at, day) = sun::place(clock, rise, set);
        let (x0, x1, ground) = (q.x + 42.0, q.x + q.w - 42.0, q.y + 142.0);
        let spot = |t: f32| (lerp(x0, x1, t), ground - 4.0 * 106.0 * t * (1.0 - t));
        // It travels to its place when the panel opens.
        let here = at * p;
        let (sx, sy) = spot(here);
        cv.clip(r(q.x, q.y, q.w, ground - q.y), |cv| cv.glow(q, 28.0, (sx, sy), (150.0, 110.0), accent(), 0.55));
        const DOTS: usize = 45;
        for i in 0..=DOTS {
            let t = i as f32 / DOTS as f32;
            let (x, y) = spot(t);
            if (x - sx).hypot(y - sy) < 17.0 {
                continue;
            }
            let (c, a) = if t < here { (light(), 0.9) } else { (fg(), 0.2) };
            cv.fill(r(x - 1.0, y - 1.0, 2.0, 2.0), 1.0, c, a);
        }
        cv.ray(r(q.x, ground, q.w, 1.0), fg(), [0.0, 0.22, 0.0]);
        let art = pixel::sky_art(if day { Sky::Sun } else { Sky::Moon }, 0);
        let (aw, ah) = (art.iter().map(|r| r.len()).max().unwrap_or(0) as f32 * 2.0, art.len() as f32 * 2.0);
        cv.pixels(&art, (sx - aw / 2.0).round(), (sy - ah / 2.0).round(), 2.0, sky_ink);

        let cx = q.x + q.w / 2.0;
        cv.text(&st.time, cx, q.y + 97.0, 39.0, 300, fg(), 1.0, Align::Center, 220.0);
        cv.text(&st.date_long, cx, q.y + 124.0, 12.0, 450, dim(), 0.85, Align::Center, 200.0);
        // Left is where it came up, right where it goes down.
        if let Some(w) = w {
            let (a, b) = if day { (&w.sunrise, &w.sunset) } else { (&w.sunset, &w.sunrise) };
            cv.text(a, q.x + PAD, ground + 20.0, 11.0, 450, dim(), 0.6, Align::Left, 60.0);
            cv.text(b, q.x + q.w - PAD, ground + 20.0, 11.0, 450, dim(), 0.6, Align::Right, 60.0);
            cv.text(&format!("{}°  {}", w.temp, describe(w.code)), cx, ground + 20.0, 12.0, 500, fg(), 0.9, Align::Center, 180.0);
        }
    }

    /// Volume as a row of strings; they swell under the pointer.
    fn sound(&mut self, cv: &mut Cv, st: &St, q: R, y: f32, p: f32) {
        let s = &st.status;
        let m = self.l.mouse;
        let cy = y + SOUND / 2.0;
        let track = r(q.x + PAD + 36.0, y + 8.0, q.w - 2.0 * PAD - 36.0 - 40.0, SOUND - 16.0);
        let v = self.ani.to("vol", if s.muted { 0.0 } else { s.volume }, 140.0) * p;
        let near = self.ani.to("near", track.has(m.0, m.1) as u8 as f32, 200.0);
        let step = track.w / BARS as f32;
        for i in 0..BARS {
            let t = (i as f32 + 0.5) / BARS as f32;
            let x = track.x + i as f32 * step;
            let d = (x - m.0) / 20.0;
            let h = 5.0 + 21.0 * t.powf(1.4) + 9.0 * near * (-d * d).exp();
            // The string at the edge of the volume fills gradually.
            let lit = (v * BARS as f32 - i as f32).clamp(0.0, 1.0);
            cv.fill(r(x, cy - h / 2.0, 2.5, h), 1.25, fg(), 0.16);
            cv.fill(r(x, cy - h / 2.0, 2.5, h), 1.25, light(), lit);
        }
        let mute = r(q.x + PAD - 10.0, cy - 18.0, 40.0, 36.0);
        cv.icon(if s.muted { "volume_off" } else { "volume_up" }, q.x + PAD + 9.0, cy, 20.0, false, fg(), if mute.has(m.0, m.1) { 1.0 } else { 0.75 });
        cv.text(&format!("{}", (s.volume * 100.0).round()), q.x + q.w - PAD, cy, 15.0, 500, fg(), if s.muted { 0.35 } else { 1.0 }, Align::Right, 40.0);
        self.hits.push((track, Hit::Volume(track)));
        self.hits.push((mute, Hit::Media("mute")));
        Self::line(cv, q, y + SOUND);
    }

    fn switches(&mut self, cv: &mut Cv, st: &St, q: R, y: f32) {
        let s = &st.status;
        let m = self.l.mouse;
        let all = [
            (if s.online { "wifi" } else { "wifi_off" }, "Network", s.online, Hit::Open("ms-settings:network-wifi")),
            ("bluetooth", "Bluetooth", false, Hit::Open("ms-settings:bluetooth")),
            (if s.mic_muted { "mic_off" } else { "mic" }, "Mic", !s.mic_muted, Hit::Mic),
            ("dark_mode", "Dark", dark_mode(), Hit::Dark),
            ("notifications", "Alerts", false, Hit::Notifications),
            ("apps", "Tray", false, Hit::Tray),
        ];
        let cell = (q.w - 24.0) / all.len() as f32;
        for (i, (icon, name, lit, hit)) in all.into_iter().enumerate() {
            let c = r(q.x + 12.0 + i as f32 * cell, y + 4.0, cell, SWITCHES - 8.0);
            let on = self.ani.to(format!("on{i}"), lit as u8 as f32, 300.0);
            let over = self.ani.to(format!("over{i}"), c.has(m.0, m.1) as u8 as f32, 180.0);
            let cx = c.x + cell / 2.0;
            let cy = y + 34.0 - 3.0 * over;
            cv.glow(c, 0.0, (cx, cy), (cell * 0.5, cell * 0.5), accent(), 0.6 * on + 0.2 * over);
            cv.icon(icon, cx, cy, 23.0, lit, if on > 0.5 { bright() } else { fg() }, lerp(0.55, 1.0, on.max(over)));
            cv.text(name, cx, y + 61.0, 10.5, 450, fg(), lerp(0.5, 0.95, on.max(over)), Align::Center, cell + 10.0);
            self.hits.push((c, hit));
        }
    }

    fn song(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, q: R, y: f32, now: f64) {
        let Some(song) = &st.media else { return };
        let m = self.l.mouse;
        Self::line(cv, q, y);
        let x = q.x + PAD;
        let art = pics.get(cv, &format!("art{}", st.art_serial), st.art.as_ref());
        super::bar::cover(cv, art.as_ref(), r(x, y + 16.0, 52.0, 52.0), 12.0);
        cv.text(&crate::core::lyrics::clean_title(&song.title), x + 66.0, y + 33.0, 14.0, 550, fg(), 1.0, Align::Left, 124.0);
        cv.text(&song.artist, x + 66.0, y + 52.0, 12.0, 400, dim(), 0.8, Align::Left, 124.0);
        let keys = [("skip_previous", "previous"), (if song.playing { "pause" } else { "play_arrow" }, "toggle"), ("skip_next", "next")];
        for (i, (icon, what)) in keys.into_iter().enumerate() {
            let b = r(q.x + q.w - PAD - 102.0 + i as f32 * 35.0, y + 24.0, 35.0, 36.0);
            let over = b.has(m.0, m.1);
            cv.icon(icon, b.x + 17.5, b.y + 18.0, if i == 1 { 30.0 } else { 22.0 }, true, if i == 1 { bright() } else { fg() }, if over || i == 1 { 1.0 } else { 0.65 });
            self.hits.push((b, Hit::Media(what)));
        }
        // How far the song is
        if song.duration_s > 1.0 {
            let pos = (st.position() as f64 / 1000.0).min(song.duration_s);
            let (a, b) = (clock(pos), clock(song.duration_s));
            let ty = y + 88.0;
            cv.text(&a, x, ty, 11.0, 450, dim(), 0.7, Align::Left, 50.0);
            cv.text(&b, q.x + q.w - PAD, ty, 11.0, 450, dim(), 0.7, Align::Right, 50.0);
            let t = r(x + 40.0, ty - 1.0, q.w - 2.0 * PAD - 80.0, 2.0);
            let k = (pos / song.duration_s) as f32;
            cv.fill(t, 1.0, fg(), 0.15);
            cv.fill(r(t.x, t.y, t.w * k, 2.0), 1.0, light(), 1.0);
            cv.glow(r(q.x, y + 74.0, q.w, 28.0), 0.0, (t.x + t.w * k, ty), (16.0, 12.0), accent(), 0.9);
            cv.fill(r(t.x + t.w * k - 3.0, ty - 3.0, 6.0, 6.0), 3.0, bright(), 1.0);
            if song.playing {
                self.wake = self.wake.min(now + 500.0);
            }
        }
    }

    fn foot(&mut self, cv: &mut Cv, st: &St, q: R, y: f32) {
        let s = &st.status;
        let m = self.l.mouse;
        Self::line(cv, q, y);
        let cy = y + FOOT / 2.0;
        let mut x = q.x + PAD;
        let mut facts = vec![("CPU", format!("{:.0}%", s.cpu * 100.0)), ("Memory", format!("{:.0}%", s.memory * 100.0))];
        if let Some(b) = s.battery {
            facts.push((if s.charging { "Charging" } else { "Battery" }, format!("{b}%")));
        }
        for (name, v) in facts {
            x += cv.text(name, x, cy, 11.0, 400, dim(), 0.6, Align::Left, 70.0) + 5.0;
            x += cv.text(&v, x, cy, 11.0, 550, fg(), 0.9, Align::Left, 50.0) + 13.0;
        }
        for (i, (icon, hit)) in [("tune", Hit::Open("isle:settings")), ("power_settings_new", Hit::Open("session"))].into_iter().enumerate() {
            let b = r(q.x + q.w - PAD - 58.0 + i as f32 * 34.0, cy - 16.0, 34.0, 32.0);
            let over = self.ani.to(format!("foot{i}"), b.has(m.0, m.1) as u8 as f32, 180.0);
            cv.glow(b, 0.0, (b.x + 17.0, cy), (17.0, 16.0), accent(), 0.7 * over);
            cv.icon(icon, b.x + 17.0, cy, 19.0, false, fg(), lerp(0.7, 1.0, over));
            self.hits.push((b, hit));
        }
    }
}
