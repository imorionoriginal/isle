//! Everything that opens over the desktop: power menu, shortcut list and wallpaper
//! picker here, search in `launcher`, the quick panel in `panel`. One window, one
//! mode at a time.
use super::gfx::*;
use super::launcher::{find, Row};
use super::ui::*;
use super::util::*;
use crate::core::anim::{CALM, EXIT};
use crate::core::config::{Bind, Config};
use crate::core::pixel;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Search,
    Panel,
    Power,
    Keys,
    Wall,
}

pub const POWER: [(&str, &str, &str); 6] = [("lock", "Lock", "lock"), ("bedtime", "Sleep", "sleep"), ("logout", "Log out", "logout"), ("restart_alt", "Restart", "restart"), ("power_settings_new", "Shut down", "shutdown"), ("close", "Quit Isle", "quit")];

pub struct Overlay {
    pub l: Layer,
    pub ani: Ani,
    pub hits: Hits,
    pub mode: Option<Mode>,
    last_mode: Mode,
    pub query: String,
    pub rows: Vec<Row>,
    pub sel: usize,
    pub walls: Vec<String>,
    pub thumbs: std::collections::HashMap<String, Pixels>,
    pub binds: Vec<Bind>,
    pub scroll: f32,
    pub(super) opened: f64,
    closed: f64,
    pub wake: f64,
    pub shown: bool,
    /// Where the pointer was in the last picture.
    pub(super) pointer: (f32, f32),
}

impl Overlay {
    pub fn new(l: Layer) -> Overlay {
        Overlay { l, ani: Ani::default(), hits: vec![], mode: None, last_mode: Mode::Search, query: String::new(), rows: vec![], sel: 0, walls: vec![], thumbs: Default::default(), binds: vec![], scroll: 0.0, opened: 0.0, closed: 0.0, wake: f64::MAX, shown: false, pointer: (-1e4, -1e4) }
    }
    /// Chooses what is drawn, without showing the window.
    pub fn set(&mut self, m: Mode, now: f64) {
        self.mode = Some(m);
        self.last_mode = m;
        self.opened = now;
    }
    pub fn open(&mut self, m: Mode, now: f64) {
        self.set(m, now);
        self.sel = if m == Mode::Wall { self.sel } else { 0 };
        self.query.clear();
        self.scroll = 0.0;
        self.ani = Ani::default();
        self.pointer = (-1e4, -1e4);
        self.shown = true;
        self.l.dirty = true;
        self.l.through(false);
        self.l.show(true);
        super::events::claim_input();
        unsafe {
            let _ = SetForegroundWindow(self.l.hwnd);
        }
    }
    pub fn close(&mut self, now: f64) {
        if self.mode.take().is_some() {
            self.closed = now;
            self.l.dirty = true;
            self.l.through(true);
        }
    }

    pub fn search(&mut self, st: &St, windows: &[(isize, String, String)]) {
        self.rows = find(&self.query, st, windows);
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
        self.l.dirty = true;
    }

    pub fn draw(&mut self, g: &Gfx, st: &St, cfg: &Config, now: f64) {
        self.hits.clear();
        self.ani.begin(now);
        self.ani.on = cfg.look.animations;
        self.ani.speed = cfg.look.speed;
        self.wake = f64::MAX;
        let (w, h) = (self.l.w, self.l.h);
        let mut pics = std::mem::take(&mut self.l.pics);
        let Some(mut s) = self.l.s.take() else { return };
        let open = self.mode.is_some();
        let p = if !cfg.look.animations {
            open as u8 as f32
        } else if open {
            CALM.at(self.ani.since(self.opened, 420.0 / cfg.look.speed))
        } else {
            1.0 - EXIT.at(self.ani.since(self.closed, 200.0 / cfg.look.speed))
        };
        if let Err(e) = s.draw(g, w, h, |cv| {
            if p > 0.0 {
                self.paint(cv, &mut pics, st, cfg, p, now);
            }
        }) {
            log(format!("overlay: {}", e.message()));
        }
        self.l.s = Some(s);
        self.l.pics = pics;
        self.l.dirty = self.ani.busy;
        if !open && !self.ani.busy {
            self.shown = false;
            self.l.show(false);
        }
    }

    /// One picture of the open mode; `p` runs from 0 (closed) to 1.
    pub fn paint(&mut self, cv: &mut Cv, pics: &mut Pics, st: &St, cfg: &Config, p: f32, now: f64) {
        cv.alpha = p.min(1.0);
        match self.last_mode {
            Mode::Search => self.paint_search(cv, pics, st, p, now),
            Mode::Panel => self.paint_panel(cv, pics, st, p, now),
            Mode::Power => self.paint_power(cv, p, now),
            Mode::Keys => self.paint_keys(cv, p),
            Mode::Wall => self.paint_walls(cv, pics, cfg, p),
        }
    }

    fn paint_power(&mut self, cv: &mut Cv, p: f32, now: f64) {
        let (w, h) = self.l.size();
        let m = self.l.mouse;
        let full = r(0.0, 0.0, w, h);
        cv.panes.push(Pane { r: full, radius: 0.0, opacity: cv.alpha });
        cv.fill(full, 0.0, back(), 0.55);
        self.hits.push((full, Hit::Close));
        let step = (now / 380.0) as u32;
        self.wake = self.wake.min((step + 1) as f64 * 380.0);
        let (ox, oy) = (w / 2.0 - 56.0, h / 2.0 - 190.0 + 16.0 * (1.0 - p));
        cv.pixels(&pixel::owl_big_wing(step), ox + 13.0 * 8.0, oy + if step % 2 == 1 { 24.0 } else { 40.0 }, 8.0, owl_ink);
        cv.pixels(&pixel::owl_big(step), ox, oy, 8.0, owl_ink);
        cv.text("Good night?", w / 2.0, h / 2.0 - 34.0, 22.0, 400, fg(), 1.0, Align::Center, 500.0);
        for (i, (icon, name, _)) in POWER.iter().enumerate() {
            let c = r(w / 2.0 - (POWER.len() as f32 * 110.0 - 10.0) / 2.0 + i as f32 * 110.0, h / 2.0 + 10.0 + 24.0 * (1.0 - p), 100.0, 100.0);
            if c.has(m.0, m.1) {
                self.sel = i;
            }
            let on = self.ani.to(format!("p{i}"), (self.sel == i) as u8 as f32, 260.0);
            cv.fill(c, lerp(30.0, 50.0, on), fg(), lerp(0.07, 0.95, on));
            cv.icon(icon, c.x + 50.0, c.y + 50.0, 32.0, false, if on > 0.5 { back() } else { fg() }, 1.0);
            cv.text(name, c.x + 50.0, c.y + 122.0, 13.0, 500, fg(), 0.5 + 0.5 * on, Align::Center, 110.0);
            self.hits.push((c, Hit::Power(i)));
        }
    }

    fn paint_keys(&mut self, cv: &mut Cv, p: f32) {
        let (w, h) = self.l.size();
        let list: Vec<(String, String)> = self.binds.iter().filter(|b| !b.about.is_empty()).map(|b| (b.text.clone(), b.about.clone())).collect();
        let cols = if w > 1300.0 { 3 } else { 2 };
        let per = list.len().div_ceil(cols);
        let cw = 370.0;
        let bw = cols as f32 * cw + 50.0;
        let bh = (per as f32 * 32.0 + 96.0).min(h - 80.0);
        let q = r((w - bw) / 2.0, (h - bh) / 2.0 + 14.0 * (1.0 - p), bw, bh);
        cv.island(q, 26.0, 0.82);
        self.hits.push((q, Hit::Nothing));
        cv.text("Shortcuts", q.x + 32.0, q.y + 38.0, 22.0, 450, fg(), 1.0, Align::Left, 300.0);
        cv.text("Change them in Settings", q.x + bw - 32.0, q.y + 38.0, 12.0, 400, dim(), 0.7, Align::Right, 300.0);
        for (i, (k, about)) in list.iter().enumerate() {
            let (cx, cy) = (q.x + 32.0 + (i / per) as f32 * cw, q.y + 86.0 + (i % per) as f32 * 32.0);
            let mut x = cx;
            for part in k.split('+') {
                let tw = cv.g.measure(part, 11.0, 600) + 14.0;
                cv.fill(r(x, cy - 11.0, tw, 22.0), 7.0, fg(), 0.12);
                cv.text(part, x + tw / 2.0, cy, 11.0, 600, fg(), 1.0, Align::Center, 100.0);
                x += tw + 4.0;
            }
            cv.text(about, x + 8.0, cy, 13.0, 400, dim(), 1.0, Align::Left, (cx + cw - x - 16.0).max(40.0));
        }
    }

    fn paint_walls(&mut self, cv: &mut Cv, pics: &mut Pics, cfg: &Config, p: f32) {
        let (w, h) = self.l.size();
        let full = r(0.0, 0.0, w, h);
        cv.panes.push(Pane { r: full, radius: 0.0, opacity: cv.alpha });
        cv.fill(full, 0.0, back(), 0.5);
        self.hits.push((full, Hit::Close));
        if self.walls.is_empty() {
            cv.text("No pictures found. Choose a folder in Settings.", w / 2.0, h / 2.0, 16.0, 400, fg(), 1.0, Align::Center, 700.0);
            return;
        }
        // Slanted cards; the chosen one opens wide.
        let (slim, wide, ch) = (120.0, 560.0, 340.0);
        let pos = self.ani.to("wallpos", self.sel as f32, 520.0);
        let cy = h / 2.0;
        cv.with_skew(w / 2.0, cy, -0.18, |cv| {
            for i in 0..self.walls.len() {
                let d = i as f32 - pos;
                if d.abs() > 9.0 {
                    continue;
                }
                let k = self.ani.to(format!("wall{i}"), (i == self.sel) as u8 as f32, 520.0);
                let cw = lerp(slim, wide, k);
                let push = d.clamp(-1.0, 1.0) * (wide - slim) / 2.0;
                let x = w / 2.0 + d * (slim + 12.0) + push - cw / 2.0;
                let hh = lerp(ch - 40.0, ch, k) * (0.85 + 0.15 * p);
                let c = r(x, cy - hh / 2.0, cw, hh);
                cv.fill(c, 18.0, fg(), 0.08);
                let path = &self.walls[i];
                if let Some(b) = pics.get(cv, path, self.thumbs.get(path)) {
                    cv.cover(&b, c, 18.0, lerp(0.6, 1.0, k));
                }
                if *path == cfg.wallpaper.current {
                    cv.fill(r(c.x + c.w / 2.0 - 3.0, c.y + c.h + 12.0, 6.0, 6.0), 3.0, fg(), 1.0);
                }
                self.hits.push((c, Hit::Wall(i)));
            }
        });
        let name = self.walls.get(self.sel).and_then(|p| p.rsplit('\\').next()).unwrap_or("").rsplit_once('.').map(|v| v.0.to_string()).unwrap_or_default();
        cv.text(&name, w / 2.0, cy + ch / 2.0 + 50.0, 18.0, 500, fg(), 1.0, Align::Center, 800.0);
    }
}

pub fn dark_mode() -> bool {
    use windows::core::w;
    use windows::Win32::System::Registry::*;
    let mut v = 0u32;
    let mut n = 4u32;
    unsafe {
        let _ = RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme"), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as _), Some(&mut n));
    }
    v == 0
}
