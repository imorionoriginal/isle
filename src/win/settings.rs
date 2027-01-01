//! Isle Settings. Every change is written to config.toml and applied at once.
use super::app;
use super::appwin::*;
use super::events::{self, Btn, Ev};
use super::gfx::*;
use super::ui::Ani;
use super::util::*;
use crate::core::config::{Bind, Config};
use crate::core::theme::{self, Theme};
use crate::core::keys::{self, chord_text, Chord, Key};
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const PAGES: [(&str, &str); 8] = [
    ("tune", "Appearance"),
    ("palette", "Theme"),
    ("grid_view", "Tiling"),
    ("dock_to_bottom", "Bar and dock"),
    ("terminal", "Terminal"),
    ("apps", "Apps"),
    ("keyboard", "Shortcuts"),
    ("settings", "System"),
];
const SIDE: f32 = 204.0;
const TOP: f32 = 68.0;
const ROW: f32 = 58.0;

type Text = fn(&mut Config) -> &mut String;
#[derive(Clone)]
enum Act {
    Page(usize),
    Toggle(fn(&mut Config) -> &mut bool),
    Slide(R, f32, f32, f32, fn(&mut Config, f32)),
    Edit(&'static str, Text),
    Filter,
    Theme(usize),
    CopyTheme,
    PasteTheme,
    SaveTheme,
    ThemeFolder,
    Folder,
    Rebind(String, String),
    Unbind(String),
    ResetKeys,
    Autostart,
    Send(&'static str),
    Start,
    OpenFile(&'static str),
}

struct Ui {
    cfg: Config,
    page: usize,
    since: f64,
    scroll: f32,
    height: f32,
    view: f32,
    hits: Vec<(R, Act)>,
    mouse: (f32, f32),
    ani: Ani,
    slide: Option<(R, f32, f32, f32, fn(&mut Config, f32))>,
    saved: f64,
    edit: Option<(&'static str, Text, String)>,
    filter: String,
    filtering: bool,
    /// The shortcut being replaced and its action.
    capture: Option<(String, String)>,
    note: String,
    themes: Vec<Theme>,
    autostart: bool,
    running: bool,
    y: f32,
    w: f32,
}

pub fn run() -> Result<()> {
    // One window is enough.
    unsafe {
        if let Ok(h) = FindWindowW(w!("IsleSettings"), None) {
            let _ = SetForegroundWindow(h);
            return Ok(());
        }
    }
    let (cfg, err) = Config::load(&Config::path());
    theme::apply(&cfg.theme);
    let mut win = AppWin::new(w!("IsleSettings"), "Settings", 920, 660, 44, cfg.look.glass)?;
    let mut ui = Ui::new(cfg);
    ui.note = err.map(|e| format!("config.toml has an error: {e}")).unwrap_or_default();
    win.show();
    let mut next = 0.0;
    loop {
        win.pump(next);
        let mut dirty = next <= now_ms();
        while let Some(e) = events::next() {
            dirty = true;
            match e {
                Ev::CloseAsked(_) => {
                    ui.commit();
                    ui.stop_capture();
                    return Ok(());
                }
                Ev::Resized(_) => win.measure(),
                e => ui.handle(e, win.scale, win.hwnd),
            }
        }
        if let Some(c) = take_captured() {
            ui.captured(c);
            dirty = true;
        }
        next = now_ms() + 60_000.0;
        if dirty {
            win.s.scale = win.scale;
            let (w, h) = (win.w, win.h);
            ui.ani.begin(frame_time());
            ui.ani.on = ui.cfg.look.animations;
            ui.ani.speed = ui.cfg.look.speed;
            let (lw, lh) = (w as f32 / win.scale, h as f32 / win.scale);
            if let Err(e) = win.s.draw(&win.g, w, h, |cv| ui.paint(cv, lw, lh)) {
                log(format!("settings: {}", e.message()));
            }
            if ui.ani.busy {
                next = 0.0;
            }
        }
    }
}

/// One page as a picture, for `examples/preview.rs`.
pub fn picture(cv: &mut Cv, cfg: Config, page: usize, scroll: f32, w: f32, h: f32) {
    let mut ui = Ui::new(cfg);
    (ui.page, ui.height, ui.scroll, ui.since) = (page, 1e5, scroll, -1e4);
    ui.ani.begin(0.0);
    ui.paint(cv, w, h);
}

impl Ui {
    fn new(cfg: Config) -> Ui {
        Ui {
            cfg, page: 0, since: now_ms(), scroll: 0.0, height: 0.0, view: 0.0, hits: vec![], mouse: (-1.0, -1.0), ani: Ani::default(), slide: None, saved: 0.0, edit: None, filter: String::new(),
            filtering: false, capture: None, note: String::new(), themes: theme::all(&Config::themes()), autostart: autostart(), running: running(), y: 0.0, w: 0.0,
        }
    }
    /// Reads the file again first: the desktop may have changed it meanwhile.
    fn change(&mut self, f: impl FnOnce(&mut Config)) {
        let p = Config::path();
        let (mut c, err) = Config::load(&p);
        if let Some(e) = err {
            // Never overwrite a file someone is editing by hand.
            self.note = format!("Not saved. config.toml has an error: {e}");
            return;
        }
        f(&mut c);
        self.note = match c.save(&p) {
            Ok(()) => String::new(),
            Err(e) => format!("Not saved: {e}"),
        };
        self.cfg = c;
        self.running = app::send("reload");
        theme::apply(&self.cfg.theme);
        tell_windows(&[w!("IsleTerminal"), app::ASSISTANT]);
    }
    fn commit(&mut self) {
        if let Some((_, f, s)) = self.edit.take() {
            if *f(&mut self.cfg.clone()) != s {
                self.change(|c| *f(c) = s.trim().to_string());
            }
        }
        self.filtering = false;
    }
    fn handle(&mut self, e: Ev, scale: f32, hwnd: HWND) {
        match e {
            Ev::Mouse { down, up, x, y, .. } => {
                self.mouse = (x as f32 / scale, y as f32 / scale);
                if down == Some(Btn::Left) {
                    self.commit();
                    self.stop_capture();
                    let a = self.hits.iter().rev().find(|h| h.0.has(self.mouse.0, self.mouse.1)).map(|h| h.1.clone());
                    if let Some(a) = a {
                        self.click(a, hwnd);
                    }
                }
                if let Some((q, lo, hi, step, set)) = self.slide {
                    let t = ((self.mouse.0 - q.x) / q.w).clamp(0.0, 1.0);
                    let v = ((lo + (hi - lo) * t) / step).round() * step;
                    set(&mut self.cfg, v);
                    theme::apply(&self.cfg.theme);
                    if up || now_ms() - self.saved > 150.0 {
                        self.saved = now_ms();
                        self.change(|c| set(c, v));
                    }
                    if up {
                        self.slide = None;
                    }
                }
            }
            Ev::Leave(_) => self.mouse = (-1.0, -1.0),
            Ev::Wheel { delta, .. } => self.scroll = (self.scroll - delta as f32 * 0.7).clamp(0.0, (self.height - self.view).max(0.0)),
            Ev::Focus(_) | Ev::Reload => {
                if let (c, None) = Config::load(&Config::path()) {
                    self.cfg = c;
                    theme::apply(&self.cfg.theme);
                }
                self.themes = theme::all(&Config::themes());
                self.running = running();
            }
            Ev::Blur(_) => {
                self.commit();
                self.stop_capture();
            }
            Ev::Key { vk, .. } if self.edit.is_none() && !self.filtering => {
                let n = PAGES.len();
                match VIRTUAL_KEY(vk) {
                    VK_UP => self.go((self.page + n - 1) % n),
                    VK_DOWN => self.go((self.page + 1) % n),
                    _ => {}
                }
            }
            Ev::Char { c, .. } => {
                if c == '\r' {
                    return self.commit();
                }
                if c == '\u{1b}' {
                    self.edit = None;
                    self.filtering = false;
                    self.filter.clear();
                    return;
                }
                let s = match &mut self.edit {
                    Some(e) => &mut e.2,
                    None if self.filtering => &mut self.filter,
                    None => return,
                };
                match c {
                    '\u{8}' => {
                        s.pop();
                    }
                    '\u{7f}' => s.clear(),
                    '\u{16}' => s.extend(paste_text().chars().filter(|c| !c.is_control())),
                    c if !c.is_control() => s.push(c),
                    _ => {}
                }
                if self.filtering {
                    self.scroll = 0.0;
                }
            }
            _ => {}
        }
    }
    fn go(&mut self, p: usize) {
        if p != self.page {
            self.page = p;
            self.since = now_ms();
            self.scroll = 0.0;
            self.ani.forget("scroll");
        }
    }
    fn click(&mut self, a: Act, hwnd: HWND) {
        match a {
            Act::Page(p) => self.go(p),
            Act::Toggle(f) => self.change(|c| *f(c) = !*f(c)),
            Act::Slide(q, lo, hi, step, f) => self.slide = Some((q, lo, hi, step, f)),
            Act::Edit(id, f) => self.edit = Some((id, f, f(&mut self.cfg.clone()).clone())),
            Act::Filter => self.filtering = true,
            Act::Folder => {
                if let Some(p) = pick_folder(hwnd) {
                    self.change(|c| c.wallpaper.folder = p);
                }
            }
            Act::Theme(i) => {
                if let Some(t) = self.themes.get(i).cloned() {
                    self.change(|c| c.theme = t);
                }
            }
            Act::CopyTheme => copy_text(&self.cfg.theme.text().replace('\n', "\r\n")),
            Act::PasteTheme => match Theme::parse(&paste_text()) {
                Ok(t) if t != Theme::parse("").unwrap_or_default() => self.change(|c| c.theme = t),
                Ok(_) => self.note = "Copy the text of a theme first.".into(),
                Err(e) => self.note = format!("That is not a theme: {}", e.lines().next().unwrap_or("")),
            },
            Act::SaveTheme => self.save_theme(),
            Act::ThemeFolder => {
                let d = Config::themes();
                let _ = std::fs::create_dir_all(&d);
                open(&d.display().to_string(), "");
            }
            Act::Rebind(old, action) => {
                self.capture = Some((old, action));
                if !start_capture() {
                    self.capture = None;
                    self.note = "Windows did not allow listening for the new shortcut.".into();
                }
            }
            Act::Unbind(t) => self.change(|c| c.set_key(&t, "")),
            Act::ResetKeys => self.change(|c| c.keys.clear()),
            Act::Autostart => {
                set_autostart(!self.autostart);
                self.autostart = autostart();
            }
            Act::Send(s) => self.running = app::send(s) && s != "quit",
            Act::Start => {
                spawn_self(&[]);
                self.running = true;
            }
            Act::OpenFile(n) => {
                let p = Config::path().with_file_name(n);
                if n == "config.toml" && !p.exists() {
                    let _ = self.cfg.save(&p);
                }
                open("notepad.exe", &format!("\"{}\"", p.display()));
            }
        }
    }
    /// Writes the theme in use into the themes folder, under its name.
    fn save_theme(&mut self) {
        let mut t = self.cfg.theme.clone();
        // The built-in ones stay as they are.
        if theme::all(std::path::Path::new("")).iter().any(|b| b.name.eq_ignore_ascii_case(&t.name) && *b != t) {
            t.name = format!("My {}", t.name);
            t.author.clear();
        }
        let d = Config::themes();
        let r = std::fs::create_dir_all(&d).and_then(|_| std::fs::write(d.join(t.file()), t.text()));
        match r {
            Ok(()) => self.change(|c| c.theme = t),
            Err(e) => self.note = format!("Not saved: {e}"),
        }
        self.themes = theme::all(&d);
    }
    fn stop_capture(&mut self) {
        if self.capture.take().is_some() {
            end_capture();
        }
    }
    fn captured(&mut self, c: Option<Chord>) {
        let Some((old, action)) = self.capture.take() else { return };
        end_capture();
        // Escape alone keeps the old one.
        let Some(c) = c else { return };
        let f_key = matches!(c.key, Key::Vk(v) if (0x70..=0x87).contains(&v));
        if c.mods & !keys::SHIFT == 0 && !f_key {
            self.note = "Use Super, Ctrl or Alt in the shortcut; otherwise the key could not be typed any more.".into();
            return;
        }
        let new = chord_text(c);
        let taken = self.cfg.binds().into_iter().find(|b| b.chord == c && b.action_text != action);
        self.change(|cfg| {
            cfg.set_key(&old, "");
            cfg.set_key(&new, &action);
        });
        if let (Some(t), true) = (taken, self.note.is_empty()) {
            self.note = format!("{new} was \"{}\" before; it is replaced.", label(&t));
        }
    }

    // ---- drawing ----

    fn hot(&self, q: R) -> bool {
        q.has(self.mouse.0, self.mouse.1)
    }
    /// Keeps the clickable part inside the scrolled area.
    fn push(&mut self, q: R, a: Act) {
        let top = q.y.max(TOP);
        let bottom = (q.y + q.h).min(TOP + self.view);
        if bottom > top {
            self.hits.push((r(q.x, top, q.w, bottom - top), a));
        }
    }
    fn paint(&mut self, cv: &mut Cv, w: f32, h: f32) {
        self.hits.clear();
        cv.panes.push(Pane { r: r(0.0, 0.0, w, h), radius: 8.0, opacity: 1.0 });
        cv.fill(r(0.0, 0.0, w, h), 0.0, back(), 0.72);
        cv.fill(r(0.0, 0.0, SIDE, h), 0.0, 0, shade(0.18));
        cv.text("Settings", 24.0, 38.0, 19.0, 650, fg(), 1.0, Align::Left, SIDE - 30.0);
        let y = self.ani.to("page", TOP + self.page as f32 * 42.0, 220.0);
        cv.fill(r(10.0, y, SIDE - 20.0, 38.0), 12.0, fg(), 0.1);
        for (i, (icon, name)) in PAGES.iter().enumerate() {
            let q = r(10.0, TOP + i as f32 * 42.0, SIDE - 20.0, 38.0);
            let on = i == self.page;
            let a = self.ani.to(format!("side{i}"), if on { 1.0 } else if self.hot(q) { 0.85 } else { 0.6 }, 120.0);
            cv.icon(icon, q.x + 22.0, q.y + 19.0, 20.0, on, if on { light() } else { fg() }, a);
            cv.text(name, q.x + 42.0, q.y + 19.0, 14.0, 500, fg(), a, Align::Left, q.w - 46.0);
            self.hits.push((q, Act::Page(i)));
        }
        self.view = h - TOP - if self.note.is_empty() { 0.0 } else { 44.0 };
        self.w = (w - SIDE - 48.0).clamp(120.0, 760.0);
        let x = SIDE + 24.0;
        cv.text(PAGES[self.page].1, x, 38.0, 19.0, 650, fg(), 1.0, Align::Left, self.w);
        self.scroll = self.scroll.clamp(0.0, (self.height - self.view).max(0.0));
        let s = self.ani.to("scroll", self.scroll, 140.0);
        let fade = self.ani.since(self.since, 180.0);
        self.y = TOP - s;
        let view = self.view;
        cv.clip(r(SIDE, TOP, w - SIDE, view), |cv| cv.fade(fade, |cv| self.page(cv, x)));
        self.height = self.y + s - TOP + 20.0;
        if self.height > view {
            let bh = (view * view / self.height).max(30.0);
            cv.fill(r(w - 9.0, TOP + (view - bh) * s / (self.height - view), 4.0, bh), 2.0, fg(), 0.25);
        }
        if !self.note.is_empty() {
            cv.text(&self.note, x, h - 22.0, 13.0, 450, alert(), 1.0, Align::Left, self.w);
        }
    }

    /// A card with a title and an explanation; returns its frame.
    fn row(&mut self, cv: &mut Cv, x: f32, title: &str, about: &str) -> R {
        let q = r(x, self.y, self.w, ROW);
        self.y += ROW + 6.0;
        cv.fill(q, 14.0, fg(), 0.055);
        let max = q.w - 230.0;
        if about.is_empty() {
            cv.text(title, q.x + 18.0, q.y + ROW / 2.0, 14.5, 500, fg(), 1.0, Align::Left, max);
        } else {
            cv.text(title, q.x + 18.0, q.y + 21.0, 14.5, 500, fg(), 1.0, Align::Left, max);
            cv.text(about, q.x + 18.0, q.y + 40.0, 12.0, 400, dim(), 0.7, Align::Left, max);
        }
        q
    }
    fn switch(&mut self, cv: &mut Cv, q: R, id: &str, on: bool, a: Act) {
        let t = self.ani.to(format!("sw{id}"), on as u8 as f32, 160.0);
        let s = r(q.x + q.w - 60.0, q.y + ROW / 2.0 - 12.0, 42.0, 24.0);
        cv.fill(s, 12.0, fg(), 0.14 * (1.0 - t));
        cv.fill(s, 12.0, accent(), t);
        cv.fill(r(s.x + 4.0 + 18.0 * t, s.y + 4.0, 16.0, 16.0), 8.0, 0xffffff, 0.75 + 0.25 * t);
        self.push(q, a);
    }
    fn toggle(&mut self, cv: &mut Cv, x: f32, title: &str, about: &str, f: fn(&mut Config) -> &mut bool) {
        let q = self.row(cv, x, title, about);
        let on = *f(&mut self.cfg);
        self.switch(cv, q, title, on, Act::Toggle(f));
    }
    #[allow(clippy::too_many_arguments)]
    fn slider(&mut self, cv: &mut Cv, x: f32, title: &str, about: &str, v: f32, (lo, hi, step): (f32, f32, f32), shown: String, f: fn(&mut Config, f32)) {
        let q = self.row(cv, x, title, about);
        let s = r(q.x + q.w - 206.0, q.y + ROW / 2.0 - 3.0, 136.0, 6.0);
        let t = self.ani.to(format!("sl{title}"), ((v - lo) / (hi - lo)).clamp(0.0, 1.0), 80.0);
        cv.fill(s, 3.0, fg(), 0.16);
        cv.fill(r(s.x, s.y, (s.w * t).max(6.0), 6.0), 3.0, accent(), 1.0);
        cv.fill(r(s.x + s.w * t - 7.0, s.y - 4.0, 14.0, 14.0), 7.0, 0xffffff, 1.0);
        cv.text(&shown, q.x + q.w - 18.0, q.y + ROW / 2.0, 13.0, 500, fg(), 0.9, Align::Right, 50.0);
        self.push(r(s.x - 10.0, q.y, s.w + 20.0, ROW), Act::Slide(s, lo, hi, step, f));
    }
    fn field(&mut self, cv: &mut Cv, x: f32, title: &'static str, about: &str, empty: &str, f: Text) -> R {
        let q = self.row(cv, x, title, about);
        let s = r(q.x + q.w - 218.0, q.y + 12.0, 200.0, ROW - 24.0);
        let editing = self.edit.as_ref().filter(|e| e.0 == title).map(|e| e.2.clone());
        let v = editing.clone().unwrap_or_else(|| f(&mut self.cfg).clone());
        self.input(cv, s, &v, empty, editing.is_some());
        self.push(s, Act::Edit(title, f));
        s
    }
    fn input(&mut self, cv: &mut Cv, s: R, v: &str, empty: &str, on: bool) {
        cv.fill(s, 10.0, 0, shade(0.3));
        cv.stroke(s, 10.0, if on { accent() } else { fg() }, if on { 0.9 } else { 0.1 });
        let (cy, max) = (s.y + s.h / 2.0, s.w - 24.0);
        if v.is_empty() && !on {
            cv.text(empty, s.x + 12.0, cy, 13.0, 400, dim(), 0.5, Align::Left, max);
            return;
        }
        // While typing, the end of a long text stays visible.
        let mut from = 0;
        if on {
            while cv.g.measure(&v[from..], 13.0, 450) > max {
                from += v[from..].chars().next().map_or(1, |c| c.len_utf8());
            }
        }
        cv.text(&v[from..], s.x + 12.0, cy, 13.0, 450, fg(), 1.0, Align::Left, max);
        if on {
            let w = cv.g.measure(&v[from..], 13.0, 450);
            cv.fill(r(s.x + 13.0 + w, cy - 8.0, 1.5, 16.0), 0.0, fg(), 1.0);
        }
    }
    fn button(&mut self, cv: &mut Cv, right: f32, cy: f32, text: &str, a: Act) -> f32 {
        let w = cv.g.measure(text, 13.0, 550) + 28.0;
        let q = r(right - w, cy - 16.0, w, 32.0);
        let t = self.ani.to(format!("bt{text}{cy}"), self.hot(q) as u8 as f32, 100.0);
        cv.fill(q, 16.0, fg(), 0.1 + 0.08 * t);
        cv.text(text, q.x + w / 2.0, cy, 13.0, 550, fg(), 1.0, Align::Center, w);
        self.push(q, a);
        q.x - 8.0
    }
    fn actions(&mut self, cv: &mut Cv, x: f32, title: &str, about: &str, list: &[(&str, Act)]) {
        let q = self.row(cv, x, title, about);
        let mut right = q.x + q.w - 14.0;
        for (t, a) in list.iter().rev() {
            right = self.button(cv, right, q.y + ROW / 2.0, t, a.clone());
        }
    }
    fn page(&mut self, cv: &mut Cv, x: f32) {
        let c = self.cfg.clone();
        match self.page {
            0 => {
                self.toggle(cv, x, "Glass", "Blur what is behind the bar, dock and panels", |c| &mut c.look.glass);
                self.toggle(cv, x, "Animations", "Windows and panels glide to their place", |c| &mut c.look.animations);
                self.toggle(cv, x, "Smooth resizing", "Sizes glide as well; turn it off if a program flickers", |c| &mut c.look.smooth_resize);
                self.slider(cv, x, "Animation speed", "1.0 is the original tempo", c.look.speed, (0.5, 3.0, 0.1), format!("{:.1}×", c.look.speed), |c, v| c.look.speed = v);
                let folder = if c.wallpaper.folder.is_empty() { "The wallpapers folder beside Isle".to_string() } else { c.wallpaper.folder.clone() };
                self.actions(cv, x, "Wallpaper folder", &folder, &[("Choose folder", Act::Folder)]);
                self.toggle(cv, x, "Live wallpapers", "Plays the video beside a picture; rests in fullscreen and battery saver", |c| &mut c.wallpaper.live);
                self.actions(cv, x, "Wallpaper", "", &[("Random", Act::Send("wallpaper random")), ("Browse", Act::Send("wallpaper"))]);
            }
            1 => self.theme(cv, x, &c),
            2 => {
                self.slider(cv, x, "Gap between windows", "", c.tiling.gap_in as f32, (0.0, 30.0, 1.0), format!("{}", c.tiling.gap_in), |c, v| c.tiling.gap_in = v as i32);
                self.slider(cv, x, "Gap at the screen edge", "", c.tiling.gap_out as f32, (0.0, 60.0, 1.0), format!("{}", c.tiling.gap_out), |c, v| c.tiling.gap_out = v as i32);
                self.slider(cv, x, "Gap around the scratchpad", "", c.tiling.scratch_gap as f32, (0.0, 150.0, 5.0), format!("{}", c.tiling.scratch_gap), |c, v| c.tiling.scratch_gap = v as i32);
                self.toggle(cv, x, "Focus follows the mouse", "The window under the pointer gets the keyboard", |c| &mut c.tiling.focus_follows_mouse);
            }
            3 => {
                self.toggle(cv, x, "Bar", "", |c| &mut c.bar.show);
                self.toggle(cv, x, "Window title", "Name of the focused window on the bar", |c| &mut c.bar.title);
                self.toggle(cv, x, "Background apps", "The arrow on the right; pin an app there to keep it on the bar", |c| &mut c.bar.tray);
                self.toggle(cv, x, "Owl", "Sits beside the clock", |c| &mut c.bar.owl);
                self.toggle(cv, x, "Lyrics", "Shows the line being sung", |c| &mut c.bar.lyrics);
                self.field(cv, x, "City", "For the weather", "Found automatically", |c| &mut c.bar.city);
                self.toggle(cv, x, "Dock", "", |c| &mut c.dock.show);
                self.toggle(cv, x, "Keep the dock open", "Otherwise it hides until the pointer reaches the edge", |c| &mut c.dock.keep_open);
            }
            4 => {
                self.slider(cv, x, "Text size", "Ctrl + and Ctrl - change one window only", c.terminal.font_size, (7.0, 24.0, 0.5), format!("{:.1}", c.terminal.font_size), |c, v| c.terminal.font_size = v);
                self.slider(cv, x, "Opacity", "", c.terminal.opacity, (0.0, 1.0, 0.02), format!("{:.0}%", c.terminal.opacity * 100.0), |c, v| c.terminal.opacity = v);
                self.field(cv, x, "Name", "For the greeting, fastfetch and ai; empty is your Windows user name", &crate::core::config::account(), |c| &mut c.terminal.name);
                self.toggle(cv, x, "Greeting", "Hello and the black hole in new windows", |c| &mut c.terminal.greeting);
                self.toggle(cv, x, "Isle prompt", "Folder, git branch and duration; PowerShell only", |c| &mut c.terminal.prompt);
                self.field(cv, x, "Shell", "For example wsl.exe or cmd.exe", "PowerShell", |c| &mut c.terminal.shell);
            }
            5 => {
                self.field(cv, x, "Browser", "Super+W", "Default browser", |c| &mut c.apps.browser);
                self.field(cv, x, "Files", "Super+E", "explorer.exe", |c| &mut c.apps.files);
                self.field(cv, x, "Text editor", "Super+X", "notepad.exe", |c| &mut c.apps.editor);
                self.field(cv, x, "Code editor", "Super+C", "code", |c| &mut c.apps.code);
                self.field(cv, x, "Assistant", "Command that runs in the Super+A panel", "claude", |c| &mut c.apps.assistant);
            }
            6 => self.shortcuts(cv, x, &c),
            _ => {
                let on = self.autostart;
                let q = self.row(cv, x, "Start with Windows", "Isle opens when you sign in");
                self.switch(cv, q, "auto", on, Act::Autostart);
                if self.running {
                    self.actions(cv, x, "Isle is running", "Quitting brings the Windows taskbar back", &[("Reload", Act::Send("reload")), ("Quit", Act::Send("quit"))]);
                } else {
                    self.actions(cv, x, "Isle is not running", "", &[("Start", Act::Start)]);
                }
                self.actions(cv, x, "Files", "Settings can also be edited by hand", &[("config.toml", Act::OpenFile("config.toml")), ("Log", Act::OpenFile("isle.log"))]);
                cv.text(&format!("Isle {}", env!("CARGO_PKG_VERSION")), x + 18.0, self.y + 18.0, 12.5, 400, dim(), 0.6, Align::Left, 300.0);
                self.y += 36.0;
            }
        }
    }

    fn theme(&mut self, cv: &mut Cv, x: f32, c: &Config) {
        let (t, p) = (&c.theme, c.theme.palette());
        self.gallery(cv, x, t);
        // The accent by hand; its lighter tones follow.
        fn turn(c: &mut Config, f: impl FnOnce(&mut (f32, f32, f32))) {
            let t = &mut c.theme;
            let mut v = theme::hsl(t.palette().accent);
            // Steps keep rounding from wandering off while the slider moves.
            (v.1, v.2) = ((v.1 * 50.0).round() / 50.0, (v.2 * 50.0).round() / 50.0);
            f(&mut v);
            t.accent = theme::hex(theme::from_hsl(v.0, v.1, v.2));
            (t.light, t.bright) = Default::default();
        }
        let (hue, strength, light) = theme::hsl(p.accent);
        self.slider(cv, x, "Colour", "Lights, switches, the owl and the black hole follow it", hue, (0.0, 359.0, 1.0), format!("{hue:.0}°"), |c, v| {
            turn(c, |a| {
                a.0 = v;
                if a.1 < 0.03 {
                    a.1 = 0.5;
                }
            })
        });
        self.slider(cv, x, "Strength", "From grey to vivid", strength, (0.0, 1.0, 0.02), format!("{:.0}%", strength * 100.0), |c, v| turn(c, |a| a.1 = v));
        self.slider(cv, x, "Brightness", "", light, (0.2, 0.9, 0.02), format!("{:.0}%", light * 100.0), |c, v| turn(c, |a| a.2 = v));
        self.slider(cv, x, "Corners", "0 is square", t.corners, (0.0, 2.0, 0.05), format!("{:.0}%", t.corners * 100.0), |c, v| c.theme.corners = v);
        self.slider(cv, x, "Glass", "How much covers what is behind it", t.glass, (0.0, 1.0, 0.02), format!("{:.0}%", t.glass * 100.0), |c, v| c.theme.glass = v);
        let list: [(&'static str, &str, u32, Text); 9] = [
            ("Background", "Under the glass; a bright one makes a light theme", p.back, |c| &mut c.theme.background),
            ("Text", "", p.fg, |c| &mut c.theme.text),
            ("Muted text", "Dates, hints", p.dim, |c| &mut c.theme.muted),
            ("Accent", "The colour above as a code", p.accent, |c| &mut c.theme.accent),
            ("Light", "Carets, chosen rows, lit switches", p.light, |c| &mut c.theme.light),
            ("Brightest", "The middle of the light", p.bright, |c| &mut c.theme.bright),
            ("Warning", "", p.alert, |c| &mut c.theme.alert),
            ("Active border", "Around the focused window", p.border_on, |c| &mut c.theme.border_active),
            ("Inactive border", "Around the others", p.border_off, |c| &mut c.theme.border_inactive),
        ];
        for (title, about, now, f) in list {
            let s = self.field(cv, x, title, about, &format!("{} (automatic)", theme::hex(now)), f);
            cv.fill(r(s.x - 34.0, s.y + s.h / 2.0 - 10.0, 20.0, 20.0), 10.0, now, 1.0);
            cv.stroke(r(s.x - 34.0, s.y + s.h / 2.0 - 10.0, 20.0, 20.0), 10.0, fg(), 0.25);
        }
        self.field(cv, x, "Font", "Any installed font", UI, |c| &mut c.theme.font);
        self.field(cv, x, "Name", "For saving and sharing", "My theme", |c| &mut c.theme.name);
        self.actions(cv, x, "Share", "As text or file", &[("Copy", Act::CopyTheme), ("Paste", Act::PasteTheme), ("Save", Act::SaveTheme), ("Folder", Act::ThemeFolder)]);
    }

    /// Every theme as a small picture of itself.
    fn gallery(&mut self, cv: &mut Cv, x: f32, used: &Theme) {
        let n = ((self.w + 10.0) / 150.0).floor().clamp(1.0, 4.0) as usize;
        let (w, h) = ((self.w + 10.0) / n as f32 - 10.0, 92.0);
        let top = self.y;
        for i in 0..self.themes.len() {
            let t = self.themes[i].clone();
            let p = t.palette();
            let q = r(x + (i % n) as f32 * (w + 10.0), top + (i / n) as f32 * (h + 10.0), w, h);
            let on = self.ani.to(format!("th{i}"), (t == *used) as u8 as f32, 200.0);
            let over = self.ani.to(format!("to{i}"), self.hot(q) as u8 as f32, 120.0);
            let round = 16.0 * t.corners.min(1.5);
            cv.fill(q, round, p.back, 1.0);
            cv.glow(q, round, (q.x + w * 0.3, q.y + h * 0.62), (w * 0.75, h * 0.62), p.accent, 0.6 + 0.25 * over);
            // A bar, a horizon and the accent's three tones
            cv.fill(r(q.x + 12.0, q.y + 11.0, w * 0.3, 9.0), 4.5 * t.corners, p.fg, 0.16);
            cv.fill(r(q.x + w - 12.0 - w * 0.22, q.y + 11.0, w * 0.22, 9.0), 4.5 * t.corners, p.fg, 0.16);
            cv.ray(r(q.x + 1.0, q.y + h * 0.62, w - 2.0, 1.0), p.light, [0.5, 0.9, 0.0]);
            for (j, c) in [p.accent, p.light, p.bright].into_iter().enumerate() {
                cv.fill(r(q.x + 12.0 + j as f32 * 15.0, q.y + 34.0, 10.0, 10.0), 5.0, c, 1.0);
            }
            cv.text(&t.name, q.x + 12.0, q.y + h - 17.0, 13.0, 550, p.fg, 1.0, Align::Left, w - 24.0);
            cv.stroke(q, round, fg(), 0.1 + 0.15 * over);
            cv.stroke(q, round, light(), on);
            self.push(q, Act::Theme(i));
        }
        self.y = top + self.themes.len().div_ceil(n) as f32 * (h + 10.0) + 8.0;
    }

    fn shortcuts(&mut self, cv: &mut Cv, x: f32, c: &Config) {
        let s = r(x, self.y, self.w - 130.0, 36.0);
        let (f, on) = (self.filter.clone(), self.filtering);
        self.input(cv, s, &f, "Search shortcuts", on);
        self.push(s, Act::Filter);
        self.button(cv, x + self.w, self.y + 18.0, "Reset all", Act::ResetKeys);
        self.y += 48.0;
        let f = f.to_lowercase();
        for b in c.binds() {
            let name = label(&b);
            if !f.is_empty() && !name.to_lowercase().contains(&f) && !b.text.to_lowercase().contains(&f) {
                continue;
            }
            let q = r(x, self.y, self.w, 42.0);
            self.y += 46.0;
            // Rows out of sight cost nothing.
            if q.y > TOP + self.view || q.y + q.h < TOP {
                continue;
            }
            let hot = self.hot(q);
            cv.fill(q, 12.0, fg(), if hot { 0.085 } else { 0.05 });
            cv.text(&name, q.x + 16.0, q.y + 21.0, 14.0, 450, fg(), 1.0, Align::Left, q.w - 290.0);
            let waiting = self.capture.as_ref().is_some_and(|v| v.0 == b.text);
            let text = if waiting { "Press the new keys" } else { &b.text };
            let w = cv.g.measure(text, 13.0, 550) + 24.0;
            let k = r(q.x + q.w - 46.0 - w, q.y + 7.0, w, 28.0);
            cv.fill(k, 9.0, if waiting { accent() } else { 0 }, if waiting { 0.9 } else { shade(0.32) });
            cv.text(text, k.x + w / 2.0, k.y + 14.0, 13.0, 550, fg(), 1.0, Align::Center, w);
            let del = r(q.x + q.w - 40.0, q.y + 5.0, 32.0, 32.0);
            cv.icon("close", del.x + 16.0, del.y + 16.0, 17.0, false, fg(), if self.hot(del) { 1.0 } else { 0.35 });
            self.push(k, Act::Rebind(b.text.clone(), b.action_text.clone()));
            self.push(del, Act::Unbind(b.text));
        }
    }
}

/// Later shortcuts of one action have no description of their own.
fn label(b: &Bind) -> String {
    if !b.about.is_empty() && !b.about.contains(" / ") && !b.about.contains("1 to 10") && b.action_text != "send-follow 1" && b.action_text != "send 1" {
        return b.about.clone();
    }
    let (head, rest) = b.action_text.split_once(' ').unwrap_or((&b.action_text, ""));
    let by = |n: &str| match n.parse::<i32>() {
        Ok(-1) => "previous workspace".to_string(),
        Ok(1) => "next workspace".to_string(),
        Ok(n) if n < 0 => format!("{} workspaces back", -n),
        Ok(n) => format!("{n} workspaces forward"),
        _ => n.into(),
    };
    let signed = rest.starts_with(['+', '-']);
    let s = match head {
        "focus" => format!("Focus {rest}"),
        "move" => format!("Move window {rest}"),
        "workspace" if signed => format!("Go to {}", by(rest)),
        "workspace" => format!("Workspace {rest}"),
        "send" if signed => format!("Send window: {}", by(rest)),
        "send" if rest == "scratch" => "Send to scratchpad".into(),
        "send" => format!("Send window to workspace {rest}"),
        "send-follow" => format!("Move to workspace {rest} with the window"),
        "exec" if rest == "isle:terminal" => "Terminal".into(),
        "exec" => format!("Open {rest}"),
        "scratch" => "Scratchpad".into(),
        _ if !b.about.is_empty() => return b.about.clone(),
        _ => Config::default().binds().into_iter().find(|d| d.action_text == b.action_text && !d.about.is_empty()).map_or(b.action_text.clone(), |d| d.about),
    };
    s
}

fn running() -> bool {
    unsafe { FindWindowW(w!("IsleMain"), None).is_ok() }
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Isle"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}
fn set_autostart(on: bool) {
    let e = unsafe {
        if on {
            let v: Vec<u16> = format!("\"{}\"", self_exe()).encode_utf16().chain([0]).collect();
            RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Isle"), REG_SZ.0, Some(v.as_ptr() as _), v.len() as u32 * 2)
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Isle"))
        }
    };
    if e.is_err() {
        log(format!("start with Windows: {e:?}"));
    }
}

fn pick_folder(owner: HWND) -> Option<String> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        d.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
        d.Show(Some(owner)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

// ---- listening for a new shortcut ----
// Our hook is newer than the desktop's, so it sees the keys first and nothing
// happens while they are pressed.

struct Capture {
    hook: isize,
    mods: u8,
    done: Option<Option<Chord>>,
}
static CAPTURE: Mutex<Capture> = Mutex::new(Capture { hook: 0, mods: 0, done: None });

fn start_capture() -> bool {
    let mut c = CAPTURE.lock().unwrap_or_else(|p| p.into_inner());
    if c.hook == 0 {
        c.hook = unsafe { SetWindowsHookExW(WH_KEYBOARD_LL, Some(listen), None, 0) }.map_or(0, |h| h.0 as isize);
    }
    (c.mods, c.done) = (0, None);
    c.hook != 0
}
fn end_capture() {
    let mut c = CAPTURE.lock().unwrap_or_else(|p| p.into_inner());
    if c.hook != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(c.hook as _));
        }
        c.hook = 0;
    }
    c.done = None;
}
/// The result, once every modifier is up again.
fn take_captured() -> Option<Option<Chord>> {
    let mut c = CAPTURE.lock().unwrap_or_else(|p| p.into_inner());
    if c.mods == 0 {
        c.done.take()
    } else {
        None
    }
}
unsafe extern "system" fn listen(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code != HC_ACTION as i32 {
        return CallNextHookEx(None, code, w, l);
    }
    let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
    let down = matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
    let bit = match VIRTUAL_KEY(k.vkCode as u16) {
        VK_LWIN | VK_RWIN => keys::SUPER,
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => keys::CTRL,
        VK_MENU | VK_LMENU | VK_RMENU => keys::ALT,
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => keys::SHIFT,
        _ => 0,
    };
    let mut c = CAPTURE.lock().unwrap_or_else(|p| p.into_inner());
    if bit != 0 {
        if down {
            c.mods |= bit;
        } else {
            c.mods &= !bit;
        }
    } else if down && c.done.is_none() {
        let vk = k.vkCode as u16;
        let key = match vk {
            0x60..=0x69 => Key::Vk(vk - 0x30),
            _ if !chord_text(Chord { mods: 0, key: Key::Vk(vk) }).is_empty() => Key::Vk(vk),
            _ => match char::from_u32(MapVirtualKeyW(vk as u32, MAPVK_VK_TO_CHAR) & 0xffff) {
                Some(ch) if !ch.is_control() && ch != '+' => Key::Char(ch),
                _ => return LRESULT(1),
            },
        };
        let esc = key == Key::Vk(VK_ESCAPE.0) && c.mods == 0;
        c.done = Some((!esc).then_some(Chord { mods: c.mods, key }));
    }
    drop(c);
    events::post(Ev::Output);
    LRESULT(1)
}
