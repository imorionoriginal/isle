//! Isle Terminal: a real terminal (ConPTY) with the look of the kitty setup.
use super::appwin::*;
use super::events::{self, post, Btn, Ev};
use super::gfx::*;
use super::shells::{self, Shell, GREET, HOLE, HOME, LOGO};
use super::ui::Ani;
use super::util::*;
use crate::core::anim::{Glide, CALM};
use crate::core::config::Config;
use crate::core::theme;
use crate::core::vt::{self, Mods, MouseKind};
use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::index::{Column, Line, Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{self, Term, TermMode};
use alacritty_terminal::tty;
use alacritty_terminal::vte::ansi::{Color, CursorShape, NamedColor, Rgb};
use std::sync::Arc;
use windows::core::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_numerics::Vector2;

const PAD: f32 = 21.0;
/// The tabs above the text.
const STRIP: f32 = 40.0;
/// How often the black hole turns before it rests (about a minute).
const TURNS: f64 = 12.0;
const TURN_MS: f64 = 4800.0;

#[derive(Clone)]
struct Proxy(Arc<std::sync::OnceLock<EventLoopSender>>, usize);
impl EventListener for Proxy {
    fn send_event(&self, e: Event) {
        let back = |s: String| {
            if let Some(tx) = self.0.get() {
                let _ = tx.send(Msg::Input(s.into_bytes().into()));
            }
        };
        match e {
            Event::Wakeup | Event::CursorBlinkingChange => post(Ev::Output),
            Event::Title(t) => post(Ev::Title(self.1, t)),
            Event::ResetTitle => post(Ev::Title(self.1, String::new())),
            Event::PtyWrite(s) => back(s),
            Event::ClipboardStore(_, s) => post(Ev::Clip(s)),
            Event::ColorRequest(i, f) => back(f(rgb(index_color(i)))),
            Event::Exit | Event::ChildExit(_) => post(Ev::Exited(self.1)),
            _ => {}
        }
    }
}
fn rgb(c: u32) -> Rgb {
    Rgb { r: (c >> 16) as u8, g: (c >> 8) as u8, b: c as u8 }
}
fn index_color(i: usize) -> u32 {
    match i {
        0..=15 => theme::now().ansi[i],
        16..=231 => {
            let n = i - 16;
            let f = |v: usize| if v == 0 { 0 } else { 55 + 40 * v as u32 };
            f(n / 36) << 16 | f(n / 6 % 6) << 8 | f(n % 6)
        }
        232..=255 => {
            let g = 8 + 10 * (i as u32 - 232);
            g << 16 | g << 8 | g
        }
        257 => back(),
        _ => theme::now().term,
    }
}

struct Size {
    cols: usize,
    rows: usize,
}
impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.rows
    }
    fn screen_lines(&self) -> usize {
        self.rows
    }
    fn columns(&self) -> usize {
        self.cols
    }
}

struct Tab {
    id: usize,
    shell: Shell,
    title: String,
    term: Arc<FairMutex<Term<Proxy>>>,
    tx: EventLoopSender,
}
#[derive(Clone, Copy, PartialEq)]
enum Spot {
    Tab(usize),
    Close(usize),
    New,
    Menu,
    /// A shell in the menu.
    Pick(usize),
}

struct Tui {
    win: AppWin,
    cfg: Config,
    tabs: Vec<Tab>,
    active: usize,
    last_id: usize,
    shells: Vec<Shell>,
    /// No tabs in the assistant's panel.
    strip: bool,
    spots: Vec<(R, Spot)>,
    menu: bool,
    pointer: (f32, f32),
    over_strip: bool,
    ani: Ani,
    /// Set while the black hole shows without the greeting.
    lone: bool,
    // Those of the active tab:
    term: Arc<FairMutex<Term<Proxy>>>,
    tx: EventLoopSender,
    font: f32,
    cell: (f32, f32),
    base: f32,
    faces: [IDWriteFontFace; 2],
    cols: usize,
    rows: usize,
    focused: bool,
    dirty: bool,
    /// The cursor glides to its new place.
    cx: Glide,
    cy: Glide,
    dragging: bool,
    mouse_at: (usize, usize),
    pressed: Option<u8>,
    clicks: (f64, u8, (usize, usize)),
    wheel: i32,
    greet: Option<(f64, String, String)>,
    frames: Option<std::sync::mpsc::Receiver<Pixels>>,
    /// The black hole. Its frames stay in memory only while it turns.
    holes: Vec<Pixels>,
    hole: Option<Sprite>,
    hole_at: Option<R>,
    shown: usize,
    resting: bool,
    /// When the pictures take on a new theme.
    recolor: f64,
    fit_at: f64,
    hot: Option<(usize, usize, usize)>,
}

fn greeting(user: &str) -> (String, String) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let hello = match t.wHour {
        5..=11 => format!("Good morning, {user}"),
        12..=17 => format!("Good afternoon, {user}"),
        0..=4 => format!("Still up, {user}?"),
        _ => format!("Good evening, {user}"),
    };
    const D: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    (hello, format!("{}, {} {}  ·  {:02}:{:02}", D[t.wDayOfWeek as usize % 7], t.wDay, M[(t.wMonth as usize).clamp(1, 12) - 1], t.wHour, t.wMinute))
}

/// Decodes the frames on another thread; the prompt never waits for them.
fn frames() -> std::sync::mpsc::Receiver<Pixels> {
    let (tx, rx) = std::sync::mpsc::sync_channel(8);
    std::thread::spawn(move || {
        unsafe {
            let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED);
        }
        let b: &[u8] = include_bytes!("../../assets/blackhole.bin");
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let n = u(0);
        let mut at = 4 + n * 4;
        for i in 0..n {
            let len = u(4 + i * 4);
            if let Some(mut p) = decode_image(&b[at..at + len], 600) {
                // Black becomes clear, so the glow lies on the glass.
                for c in p.px.chunks_mut(4) {
                    c[3] = c[0].max(c[1]).max(c[2]);
                }
                dye(&mut p);
                if tx.send(p).is_err() {
                    return;
                }
            }
            at += len;
        }
    });
    rx
}

/// Starts a shell with a screen of its own.
fn open_tab(sh: &Shell, cfg: &Config, greet: bool, command: Option<&str>, id: usize, size: (usize, usize)) -> Result<Tab> {
    let fail = || Error::from(windows::Win32::Foundation::E_FAIL);
    let link = Arc::new(std::sync::OnceLock::new());
    let proxy = Proxy(link.clone(), id);
    let tc = term::Config { scrolling_history: cfg.terminal.scrollback, ..Default::default() };
    let (cols, rows) = size;
    let term = Arc::new(FairMutex::new(Term::new(tc, &Size { cols, rows }, proxy.clone())));
    let ws = WindowSize { num_lines: rows as u16, num_cols: cols as u16, cell_width: 9, cell_height: 20 };
    let pty = tty::new(&shells::options(sh, cfg, greet, command), ws, 0).map_err(|e| {
        log(format!("terminal: could not start {}: {e}", sh.program));
        fail()
    })?;
    let el = EventLoop::new(term.clone(), proxy, pty, false, false).map_err(|_| fail())?;
    let tx = el.channel();
    let _ = link.set(tx.clone());
    el.spawn();
    Ok(Tab { id, shell: sh.clone(), title: String::new(), term, tx })
}

pub fn run(args: &[String]) -> Result<()> {
    let (cfg, _) = Config::load(&Config::path());
    theme::apply(&cfg.theme);
    let panel = args.iter().any(|a| a == "--panel");
    let command = args.iter().position(|a| a == "-e").map(|i| args[i + 1..].join(" ")).filter(|c| !c.is_empty());
    let win = AppWin::new(if panel { super::app::ASSISTANT } else { w!("IsleTerminal") }, "Terminal", 960, 600, if panel { 0 } else { STRIP as i32 }, cfg.look.glass)?;
    if panel {
        unsafe {
            let ex = GetWindowLongPtrW(win.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(win.hwnd, GWL_EXSTYLE, ex | WS_EX_TOOLWINDOW.0 as isize);
        }
    }
    unsafe {
        SetClassLongPtrW(win.hwnd, GCLP_HCURSOR, LoadCursorW(None, IDC_IBEAM)?.0 as isize);
    }
    let faces = [win.g.mono_face(false)?, win.g.mono_face(true)?];
    let greet = cfg.terminal.greeting && command.is_none() && !panel;

    let shells = shells::all(&cfg);
    let first = open_tab(&shells[0], &cfg, greet, command.as_deref(), 1, (80, 24))?;
    let mut t = Tui {
        font: cfg.terminal.font_size, cfg, term: first.term.clone(), tx: first.tx.clone(), cell: (9.0, 20.0), base: 15.0, faces, cols: 0, rows: 0, focused: true, dirty: true, cx: Glide::new(0.0), cy: Glide::new(0.0),
        tabs: vec![first], active: 0, last_id: 1, shells, strip: !panel, spots: vec![], menu: false, pointer: (-1.0, -1.0), over_strip: false, ani: Default::default(), lone: false,
        dragging: false, mouse_at: (0, 0), pressed: None, clicks: (0.0, 0, (0, 0)), wheel: 0, greet: None, frames: greet.then(frames), holes: vec![], hole: None, hole_at: None, shown: usize::MAX, resting: false, recolor: f64::MAX, fit_at: 0.0, hot: None, win,
    };
    t.fit();
    if !panel {
        t.win.show();
    } else {
        // The desktop slides it in.
        unsafe {
            let _ = SetWindowPos(t.win.hwnd, None, -5000, 0, 800, 900, SWP_NOZORDER | SWP_NOACTIVATE);
            let _ = ShowWindow(t.win.hwnd, SW_SHOWNA);
        }
    }
    let mut next = 0.0;
    loop {
        t.win.pump(next);
        while let Some(e) = events::next() {
            if !t.handle(e) {
                t.tabs.iter().for_each(|t| drop(t.tx.send(Msg::Shutdown)));
                return Ok(());
            }
        }
        next = t.frame(now_ms());
    }
}

impl Tui {
    /// Where the text starts from above.
    fn top(&self) -> f32 {
        ((if self.strip { STRIP + 6.0 } else { PAD }) * self.win.scale).round()
    }
    fn go(&mut self, i: usize) {
        let i = i.min(self.tabs.len() - 1);
        self.active = i;
        (self.term, self.tx) = (self.tabs[i].term.clone(), self.tabs[i].tx.clone());
        (self.greet, self.hot, self.dragging, self.pressed, self.lone, self.resting) = (None, None, false, None, false, false);
        self.menu = false;
        self.dirty = true;
        self.name();
    }
    /// The window is called like the tab in front.
    fn name(&self) {
        let t = &self.tabs[self.active];
        self.win.title(if t.title.is_empty() { "Terminal" } else { &t.title });
    }
    fn add(&mut self, i: usize) {
        let Some(sh) = self.shells.get(i).cloned() else { return };
        self.last_id += 1;
        match open_tab(&sh, &self.cfg, self.cfg.terminal.greeting, None, self.last_id, (self.cols, self.rows)) {
            Ok(t) => {
                self.tabs.insert(self.active + 1, t);
                self.go(self.active + 1);
            }
            Err(_) => self.menu = false,
        }
    }
    /// Returns false when that was the last one.
    fn shut(&mut self, i: usize) -> bool {
        if i >= self.tabs.len() {
            return true;
        }
        let t = self.tabs.remove(i);
        let _ = t.tx.send(Msg::Shutdown);
        if self.tabs.is_empty() {
            return false;
        }
        self.go(if i < self.active { self.active - 1 } else { self.active });
        true
    }
    /// Cell size from the font, then rows and columns from the window.
    fn fit(&mut self) {
        self.win.measure();
        let px = (self.font * 96.0 / 72.0 * self.win.scale).round().max(6.0);
        unsafe {
            let mut m = DWRITE_FONT_METRICS::default();
            self.faces[0].GetMetrics(&mut m);
            let mut g = [0u16];
            let _ = self.faces[0].GetGlyphIndices(&('M' as u32), 1, g.as_mut_ptr());
            let mut gm = DWRITE_GLYPH_METRICS::default();
            let _ = self.faces[0].GetDesignGlyphMetrics(g.as_ptr(), 1, &mut gm, false);
            let k = px / m.designUnitsPerEm as f32;
            let h = ((m.ascent as f32 + m.descent as f32 + m.lineGap as f32) * k).round().max(1.0);
            self.cell = ((gm.advanceWidth as f32 * k).round().max(1.0), h);
            self.base = (m.ascent as f32 * k + (h - (m.ascent as f32 + m.descent as f32) * k) / 2.0).round();
        }
        let pad = PAD * self.win.scale;
        let cols = (((self.win.w as f32 - 2.0 * pad) / self.cell.0) as usize).max(2);
        let rows = (((self.win.h as f32 - self.top() - pad.min(self.top())) / self.cell.1) as usize).max(1);
        self.dirty = true;
        if (cols, rows) != (self.cols, self.rows) {
            (self.cols, self.rows) = (cols, rows);
            for t in &self.tabs {
                t.term.lock().resize(Size { cols, rows });
                let _ = t.tx.send(Msg::Resize(WindowSize { num_lines: rows as u16, num_cols: cols as u16, cell_width: self.cell.0 as u16, cell_height: self.cell.1 as u16 }));
            }
        }
    }
    fn send(&mut self, b: Vec<u8>) {
        self.term.lock().scroll_display(Scroll::Bottom);
        let _ = self.tx.send(Msg::Input(b.into()));
    }
    fn mods() -> Mods {
        Mods { shift: held(VK_SHIFT), alt: held(VK_LMENU), ctrl: held(VK_CONTROL) && !held(VK_RMENU) }
    }
    fn paste(&mut self) {
        let s = paste_text();
        if !s.is_empty() {
            let b = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
            self.send(vt::paste(&s, b));
        } else {
            // A picture, perhaps. Programs that can use it look for themselves.
            self.send(vec![0x16]);
        }
    }
    fn copy(&mut self) -> bool {
        let mut t = self.term.lock();
        let s = t.selection_to_string().filter(|s| !s.is_empty());
        t.selection = None;
        drop(t);
        self.dirty = true;
        if let Some(s) = &s {
            copy_text(&s.replace('\n', "\r\n"));
        }
        s.is_some()
    }
    fn zoom(&mut self, to: f32) {
        self.font = to.clamp(6.0, 40.0);
        self.fit();
    }

    fn handle(&mut self, e: Ev) -> bool {
        self.dirty |= !matches!(e, Ev::Mouse { down: None, up: false, .. });
        match e {
            Ev::CloseAsked(_) => return false,
            Ev::Exited(id) => {
                if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                    return self.shut(i);
                }
            }
            Ev::Resized(_) => {
                // Lines wrap once, when the window has stopped changing.
                self.win.measure();
                self.fit_at = now_ms() + 70.0;
            }
            Ev::Reload => {
                if let (c, None) = Config::load(&Config::path()) {
                    if c.terminal.font_size != self.cfg.terminal.font_size {
                        self.font = c.terminal.font_size;
                    }
                    self.cfg = c;
                    let old = theme::now();
                    theme::apply(&self.cfg.theme);
                    let new = theme::now();
                    if (old.accent, old.back) != (new.accent, new.back) {
                        // Not for every step of a slider in the settings.
                        self.recolor = now_ms() + 600.0;
                    }
                    self.fit();
                }
            }
            Ev::Focus(_) => self.focused = true,
            Ev::Blur(_) => self.focused = false,
            Ev::Title(id, t) => {
                // cmd writes "C:\\...\\cmd.exe - program"; the shells alone report just their path.
                let low = t.to_ascii_lowercase();
                let t = low.find(".exe - ").map_or(t.as_str(), |i| &t[i + 7..]).trim();
                // cmd puts the whole command there; its name is enough.
                let quoted = t.strip_prefix('"').and_then(|q| q.split('"').next()).and_then(|q| std::path::Path::new(q).file_stem()).map(|q| q.to_string_lossy().into_owned());
                let t = quoted.as_deref().unwrap_or(t);
                let plain = t.to_ascii_lowercase().ends_with(".exe") || t.contains("Windows PowerShell");
                let t = if plain { "" } else { t };
                if let Some(x) = self.tabs.iter_mut().find(|x| x.id == id) {
                    x.title = t.into();
                }
                self.name();
            }
            Ev::Leave(_) => self.pointer = (-1.0, -1.0),
            Ev::Clip(s) => copy_text(&s),
            Ev::Char { c, .. } => {
                let m = Self::mods();
                match c {
                    '\u{3}' if self.copy() => {}
                    '\u{16}' => self.paste(),
                    '\u{1b}' if self.menu => self.menu = false,
                    '\t' if m.shift || m.ctrl => {}
                    // Ctrl+Shift+T and W are for the tabs.
                    '\u{14}' | '\u{17}' if self.strip && m.ctrl && m.shift => {}
                    _ => self.send(vt::ch(c, Mods { alt: false, ..m })),
                }
            }
            Ev::AltChar { c, .. } => self.send(vt::ch(c, Mods { alt: true, ..Self::mods() })),
            Ev::Key { vk, .. } => {
                let m = Self::mods();
                if self.strip && m.ctrl {
                    let n = self.tabs.len();
                    match VIRTUAL_KEY(vk) {
                        VK_T if m.shift => {
                            self.add(0);
                            return true;
                        }
                        VK_W if m.shift => return self.shut(self.active),
                        VK_TAB => {
                            self.go((self.active + if m.shift { n - 1 } else { 1 }) % n);
                            return true;
                        }
                        _ => {}
                    }
                }
                self.key(vk)
            }
            Ev::Wheel { delta, x, y, .. } => self.scroll(delta, x, y),
            Ev::Mouse { down, up, x, y, .. } => {
                if let Some(go_on) = self.tabs_mouse(down, x as f32, y as f32) {
                    return go_on;
                }
                self.mouse(down, up, x, y)
            }
            _ => {}
        }
        true
    }

    /// The strip and its menu. None: the mouse is over the text.
    fn tabs_mouse(&mut self, down: Option<Btn>, x: f32, y: f32) -> Option<bool> {
        if !self.strip || self.dragging || self.pressed.is_some() {
            return None;
        }
        let inside = self.menu || y < STRIP * self.win.scale;
        if inside != self.over_strip {
            self.over_strip = inside;
            self.dirty = true;
            unsafe {
                let c = LoadCursorW(None, if inside { IDC_ARROW } else { IDC_IBEAM }).unwrap_or_default();
                SetClassLongPtrW(self.win.hwnd, GCLP_HCURSOR, c.0 as isize);
            }
        }
        self.pointer = if inside { (x, y) } else { (-1.0, -1.0) };
        if !inside {
            return None;
        }
        self.dirty = true;
        let b = down?;
        // What was drawn last lies on top.
        let hit = self.spots.iter().rev().find(|s| s.0.has(x, y)).map(|s| s.1);
        let was = std::mem::take(&mut self.menu);
        match hit {
            Some(Spot::Tab(i)) if b == Btn::Middle => return Some(self.shut(i)),
            Some(Spot::Tab(i)) => self.go(i),
            Some(Spot::Close(i)) => return Some(self.shut(i)),
            Some(Spot::New) => self.add(0),
            Some(Spot::Menu) => self.menu = !was,
            Some(Spot::Pick(i)) => self.add(i),
            None => {}
        }
        Some(true)
    }

    fn draw_tabs(&mut self, cv: &mut Cv, w: f32) {
        let k = self.win.scale;
        let m = self.pointer;
        self.spots.clear();
        let n = self.tabs.len() as f32;
        let tw = ((w - 100.0 * k) / n).min(190.0 * k);
        let icon = |sh: &Shell| if sh.kind == shells::Kind::Cmd { "chevron_right" } else { "terminal" };
        let y = 6.0 * k;
        let h = 30.0 * k;
        let at = self.ani.to("tab", self.active as f32, 260.0);
        cv.fill(r(8.0 * k + at * tw, y, tw - 4.0 * k, h), 10.0 * k, fg(), 0.1);
        for (i, t) in self.tabs.iter().enumerate() {
            let q = r(8.0 * k + i as f32 * tw, y, tw - 4.0 * k, h);
            let over = q.has(m.0, m.1);
            let a = if i == self.active { 1.0 } else if over { 0.85 } else { 0.55 };
            cv.icon(icon(&t.shell), q.x + 18.0 * k, y + h / 2.0, 16.0 * k, false, fg(), a * 0.8);
            let name = if t.title.is_empty() { &t.shell.name } else { &t.title };
            cv.text(name, q.x + 32.0 * k, y + h / 2.0, 12.5 * k, 500, fg(), a, Align::Left, (q.w - 60.0 * k).max(1.0));
            self.spots.push((q, Spot::Tab(i)));
            if over || i == self.active {
                let c = r(q.x + q.w - 26.0 * k, y + 5.0 * k, 20.0 * k, 20.0 * k);
                let on = c.has(m.0, m.1);
                cv.fill(c, 6.0 * k, fg(), if on { 0.14 } else { 0.0 });
                cv.icon("close", c.x + 10.0 * k, c.y + 10.0 * k, 14.0 * k, false, fg(), if on { 1.0 } else { 0.5 });
                self.spots.push((c, Spot::Close(i)));
            }
        }
        let mut x = 8.0 * k + n * tw + 2.0 * k;
        for (name, spot) in [("add", Spot::New), ("keyboard_arrow_down", Spot::Menu)] {
            let q = r(x, y, 28.0 * k, h);
            let on = q.has(m.0, m.1);
            cv.fill(q, 10.0 * k, fg(), if on { 0.1 } else { 0.0 });
            cv.icon(name, q.x + 14.0 * k, y + h / 2.0, 18.0 * k, false, fg(), if on { 1.0 } else { 0.6 });
            self.spots.push((q, spot));
            x += 30.0 * k;
        }
        GRIP_FROM.store(x as i32, std::sync::atomic::Ordering::Relaxed);
        let p = self.ani.to("menu", self.menu as u8 as f32, 200.0);
        if p > 0.01 {
            let (mw, row) = (210.0 * k, 36.0 * k);
            let q = r((x - 30.0 * k).min(w - mw - 8.0 * k).max(8.0 * k), y + h + 6.0 * k - 8.0 * k * (1.0 - p), mw, row * self.shells.len() as f32 + 12.0 * k);
            let mut spots = vec![];
            cv.fade(p, |cv| {
                cv.fill(q, 14.0 * k, theme::mix(back(), accent(), 0.08), 0.98);
                cv.stroke(q, 14.0 * k, fg(), 0.1);
                for (i, sh) in self.shells.iter().enumerate() {
                    let l = r(q.x + 6.0 * k, q.y + 6.0 * k + i as f32 * row, mw - 12.0 * k, row);
                    cv.fill(l, 10.0 * k, fg(), if l.has(m.0, m.1) { 0.1 } else { 0.0 });
                    cv.icon(icon(sh), l.x + 18.0 * k, l.y + row / 2.0, 18.0 * k, false, fg(), 0.8);
                    cv.text(&sh.name, l.x + 36.0 * k, l.y + row / 2.0, 13.0 * k, 500, fg(), 0.95, Align::Left, l.w - 44.0 * k);
                    spots.push((l, Spot::Pick(i)));
                }
            });
            if self.menu {
                self.spots.extend(spots);
            }
        }
    }

    fn key(&mut self, vk: u16) {
        let m = Self::mods();
        let page = self.rows as i32 - 1;
        let alt_screen = self.term.lock().mode().contains(TermMode::ALT_SCREEN);
        match VIRTUAL_KEY(vk) {
            VK_OEM_PLUS | VK_ADD if m.ctrl => return self.zoom(self.font + 1.0),
            VK_OEM_MINUS | VK_SUBTRACT if m.ctrl => return self.zoom(self.font - 1.0),
            VK_0 | VK_NUMPAD0 if m.ctrl && !m.shift => return self.zoom(self.cfg.terminal.font_size),
            VK_PRIOR if !alt_screen && !m.ctrl => return self.term.lock().scroll_display(Scroll::Delta(page)),
            VK_NEXT if !alt_screen && !m.ctrl => return self.term.lock().scroll_display(Scroll::Delta(-page)),
            VK_INSERT if m.shift => return self.paste(),
            _ => {}
        }
        let app = self.term.lock().mode().contains(TermMode::APP_CURSOR);
        if let Some(b) = vt::key(vk, m, app) {
            self.term.lock().selection = None;
            self.send(b);
        }
    }

    fn at(&self, x: i32, y: i32) -> (usize, usize, Side) {
        let pad = PAD * self.win.scale;
        let fx = (x as f32 - pad) / self.cell.0;
        let col = (fx.max(0.0) as usize).min(self.cols - 1);
        let row = (((y as f32 - self.top()) / self.cell.1).max(0.0) as usize).min(self.rows - 1);
        (col, row, if fx - col as f32 > 0.5 { Side::Right } else { Side::Left })
    }

    fn scroll(&mut self, delta: i32, x: i32, y: i32) {
        self.wheel += delta;
        let n = self.wheel / 40; // three lines per notch
        self.wheel -= n * 40;
        if n == 0 {
            return;
        }
        let mode = *self.term.lock().mode();
        let (col, row, _) = self.at(x, y);
        if mode.intersects(TermMode::MOUSE_MODE) && !held(VK_SHIFT) {
            if let Some(b) = vt::mouse(if n > 0 { 64 } else { 65 }, MouseKind::Press, col, row, Self::mods(), mode.contains(TermMode::SGR_MOUSE)) {
                for _ in 0..(n.abs() + 2) / 3 {
                    self.send(b.clone());
                }
            }
        } else if mode.contains(TermMode::ALT_SCREEN) {
            if let Some(b) = vt::key(if n > 0 { 0x26 } else { 0x28 }, Mods::default(), mode.contains(TermMode::APP_CURSOR)) {
                self.send(b.repeat(n.unsigned_abs() as usize));
            }
        } else {
            self.term.lock().scroll_display(Scroll::Delta(n));
        }
    }

    fn mouse(&mut self, down: Option<Btn>, up: bool, x: i32, y: i32) {
        let (col, row, side) = self.at(x, y);
        let mode = *self.term.lock().mode();
        let m = Self::mods();
        let moved = self.mouse_at != (col, row);
        self.mouse_at = (col, row);
        if mode.intersects(TermMode::MOUSE_MODE) && !m.shift && !self.dragging {
            let sgr = mode.contains(TermMode::SGR_MOUSE);
            let out = if let Some(b) = down {
                let b = match b {
                    Btn::Left => 0,
                    Btn::Middle => 1,
                    Btn::Right => 2,
                };
                self.pressed = Some(b);
                vt::mouse(b, MouseKind::Press, col, row, m, sgr)
            } else if up {
                self.pressed.take().and_then(|b| vt::mouse(b, MouseKind::Release, col, row, m, sgr))
            } else if moved && (mode.contains(TermMode::MOUSE_MOTION) || mode.contains(TermMode::MOUSE_DRAG) && self.pressed.is_some()) {
                vt::mouse(self.pressed.unwrap_or(3), MouseKind::Move, col, row, m, sgr)
            } else {
                None
            };
            if let Some(b) = out {
                let _ = self.tx.send(Msg::Input(b.into()));
            }
            return;
        }
        let now = now_ms();
        let mut t = self.term.lock();
        let p = Point::new(Line(row as i32 - t.grid().display_offset() as i32), Column(col));
        // Ctrl shows links, Ctrl+click opens them.
        let link = if m.ctrl {
            let line: Vec<char> = (0..self.cols).map(|c| t.grid()[p.line][Column(c)].c).collect();
            vt::url_at(&line, col).map(|(a, b)| (row, a, b, line[a..b].iter().collect::<String>()))
        } else {
            None
        };
        let hot = link.as_ref().map(|l| (l.0, l.1, l.2));
        if self.hot != hot {
            self.hot = hot;
            self.dirty = true;
        }
        match down {
            Some(Btn::Left) => {
                if let Some(l) = link {
                    drop(t);
                    open(&l.3, "");
                    return;
                }
                let same = now - self.clicks.0 < 400.0 && self.clicks.2 == (col, row);
                self.clicks = (now, if same { self.clicks.1 % 3 + 1 } else { 1 }, (col, row));
                let kind = match self.clicks.1 {
                    1 if m.ctrl => SelectionType::Block,
                    1 => SelectionType::Simple,
                    2 => SelectionType::Semantic,
                    _ => SelectionType::Lines,
                };
                t.selection = Some(Selection::new(kind, p, side));
                self.dragging = true;
            }
            Some(_) => {
                drop(t);
                if !self.copy() {
                    self.paste();
                }
            }
            None if up => {
                self.dragging = false;
                if t.selection.as_ref().is_some_and(|s| s.is_empty()) {
                    t.selection = None;
                }
            }
            None if self.dragging => {
                if let Some(s) = &mut t.selection {
                    s.update(p, side);
                }
                self.dirty = true;
            }
            _ => {}
        }
    }

    // ---- drawing ----

    fn frame(&mut self, now: f64) -> f64 {
        let mut next = now + 60_000.0;
        if self.fit_at > 0.0 {
            if now >= self.fit_at {
                self.fit_at = 0.0;
                self.fit();
            } else {
                next = next.min(self.fit_at);
            }
        }
        next = next.min(self.turn(now));
        if !self.dirty {
            return next;
        }
        self.dirty = false;
        let (w, h) = (self.win.w, self.win.h);
        self.win.s.scale = 1.0;
        let mut greet = None;
        {
            let term = self.term.clone();
            let term = term.lock();
            let win = &mut self.win as *mut AppWin;
            // SAFETY: `paint` reads `self.win.scale` only; the surface is not touched by it.
            let r = unsafe { (*win).s.draw(&(*win).g, w, h, |cv| greet = self.paint(cv, &term, now, w, h)) };
            if let Err(e) = r {
                log(format!("terminal: {}", e.message()));
            }
        }
        if greet.is_none() {
            self.hole_at = None;
        }
        if let Some(s) = &self.hole {
            let a = self.greet.as_ref().map_or(1.0, |g| ((now - g.0) / 500.0).clamp(0.0, 1.0) as f32);
            // It lies above everything that is drawn, so it makes room for the menu.
            s.place(self.hole_at, a * (1.0 - self.ani.to_last("menu")), self.top());
        }
        match (greet, &self.greet) {
            (Some(new), None) if new => {
                let g = greeting(&self.cfg.terminal.who());
                self.greet = Some((now, g.0, g.1));
                (self.resting, self.shown) = (false, usize::MAX);
                if self.frames.is_none() && self.holes.len() < 96 {
                    self.holes.clear();
                    self.frames = Some(frames());
                }
                self.dirty = true;
            }
            (Some(false) | None, Some(_)) => self.greet = None,
            _ => {}
        }
        if !self.cx.done(now) || !self.cy.done(now) {
            self.dirty = true;
        }
        if self.dirty {
            now
        } else {
            next
        }
    }

    /// Shows the next frame of the black hole; returns when it wants to again.
    fn turn(&mut self, now: f64) -> f64 {
        if now >= self.recolor {
            self.recolor = f64::MAX;
            self.win.pics.drop_key("orion");
            self.holes.clear();
            (self.frames, self.greet, self.dirty) = (None, None, true);
        }
        let never = (now + 60_000.0).min(self.recolor);
        if let Some(rx) = &self.frames {
            loop {
                match rx.try_recv() {
                    Ok(p) => self.holes.push(p),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(_) => {
                        self.frames = None;
                        break;
                    }
                }
            }
        }
        let Some(t0) = self.greet.as_ref().map(|g| g.0) else {
            return if self.frames.is_some() { now + 30.0 } else { never };
        };
        if self.resting || self.holes.is_empty() {
            return if self.resting { never } else { now + 15.0 };
        }
        let t = now - t0;
        let over = t >= TURNS * TURN_MS && !self.lone;
        let i = if over { 0 } else { (t / TURN_MS * 96.0) as usize % 96 };
        let i = i.min(self.holes.len() - 1);
        if self.hole.is_none() {
            self.hole = self.win.s.sprite(&self.win.g).ok();
        }
        if let Some(s) = &mut self.hole {
            if i != self.shown {
                self.shown = i;
                if let Err(e) = s.set(&self.holes[i]) {
                    log(format!("terminal: black hole: {}", e.message()));
                    self.resting = true;
                }
            }
            s.place(self.hole_at, (t / 500.0).clamp(0.0, 1.0) as f32 * (1.0 - self.ani.to_last("menu")), ((if self.strip { STRIP + 6.0 } else { PAD }) * self.win.scale).round());
        }
        if over {
            self.resting = true;
            self.holes = vec![];
            return never;
        }
        // Out of sight it does not need to turn.
        if self.hole_at.is_none() || !unsafe { IsWindowVisible(self.win.hwnd) }.as_bool() { now + 500.0 } else { now + TURN_MS / 96.0 }
    }

    fn color(&self, c: Color, bold: bool, term: &Term<Proxy>) -> u32 {
        let i = match c {
            Color::Spec(c) => return (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32,
            Color::Indexed(i) => i as usize,
            Color::Named(n) => n as usize,
        };
        if let Some(c) = term.colors()[i] {
            return (c.r as u32) << 16 | (c.g as u32) << 8 | c.b as u32;
        }
        match c {
            Color::Named(n) if (n as usize) < 16 => index_color(if bold && (n as usize) < 8 { n as usize + 8 } else { n as usize }),
            Color::Named(NamedColor::Background) => back(),
            Color::Named(NamedColor::BrightForeground) => theme::now().ansi[15],
            Color::Named(NamedColor::DimForeground) => theme::mix(theme::now().term, back(), 0.35),
            Color::Named(n) if (n as usize) >= NamedColor::DimBlack as usize && (n as usize) <= NamedColor::DimWhite as usize => index_color(n as usize - NamedColor::DimBlack as usize),
            _ => index_color(i),
        }
    }

    /// Returns whether the greeting's marker is on the screen.
    fn paint(&mut self, cv: &mut Cv, term: &Term<Proxy>, now: f64, w: i32, h: i32) -> Option<bool> {
        let r = self.text(cv, term, now, w, h);
        if self.strip {
            self.draw_tabs(cv, w as f32);
            self.dirty |= self.ani.busy;
        }
        r
    }

    fn text(&mut self, cv: &mut Cv, term: &Term<Proxy>, now: f64, w: i32, h: i32) -> Option<bool> {
        let full = r(0.0, 0.0, w as f32, h as f32);
        let radius = 8.0 * self.win.scale;
        cv.panes.push(Pane { r: full, radius, opacity: 1.0 });
        cv.fill(full, 0.0, back(), self.cfg.terminal.opacity);
        let pad = (PAD * self.win.scale).round();
        let top = self.top();
        let (cw, ch) = self.cell;
        self.ani.begin(now);
        let px = (self.font * 96.0 / 72.0 * self.win.scale).round();
        let c = term.renderable_content();
        let off = c.display_offset as i32;
        let sel = c.selection;
        let mut mark = None;
        let mut logos = vec![];
        let mut lone = None;
        // Glyphs of one colour and weight on one line are drawn together.
        let mut run: Vec<u16> = vec![];
        let mut adv: Vec<f32> = vec![];
        let mut style = (0u32, false, 0.0f32);
        let mut start = (0usize, 0i32);
        let faces = self.faces.clone();
        let base = self.base;
        let flush = |cv: &Cv, run: &mut Vec<u16>, adv: &mut Vec<f32>, style: (u32, bool, f32), start: (usize, i32)| {
            if run.is_empty() {
                return;
            }
            let g = DWRITE_GLYPH_RUN {
                fontFace: std::mem::ManuallyDrop::new(Some(faces[style.1 as usize].clone())),
                fontEmSize: px,
                glyphCount: run.len() as u32,
                glyphIndices: run.as_ptr(),
                glyphAdvances: adv.as_ptr(),
                ..Default::default()
            };
            let o = Vector2 { X: pad + start.0 as f32 * cw, Y: top + start.1 as f32 * ch + base };
            unsafe {
                cv.ctx.DrawGlyphRun(o, &g, None, cv.ink(style.0, style.2), DWRITE_MEASURING_MODE_NATURAL);
                drop(std::mem::ManuallyDrop::into_inner(g.fontFace));
            }
            run.clear();
            adv.clear();
        };
        let mut cells: Vec<_> = c.display_iter.collect();
        // Lines that show a folder: the home folder in them becomes ~.
        let home: Vec<char> = std::env::var("USERPROFILE").unwrap_or_default().to_lowercase().chars().collect();
        let mut tilde = alacritty_terminal::term::cell::Cell { c: '~', ..Default::default() };
        let marks: Vec<usize> = (0..cells.len()).filter(|i| cells[*i].cell.c == HOME && cells[*i].point.column.0 == 0).collect();
        if let Some(i) = marks.first() {
            (tilde.fg, tilde.flags) = (cells[*i].cell.fg, cells[*i].cell.flags);
        }
        for a in marks.into_iter().rev() {
            let end = (a + self.cols).min(cells.len());
            let l = home.len();
            let same = l > 0 && a + l < end && home.iter().enumerate().all(|(k, c)| cells[a + 1 + k].cell.c.to_lowercase().eq(c.to_lowercase()));
            let same = same && matches!(cells.get(a + 1 + l).map(|c| c.cell.c), None | Some(' ' | '\\'));
            let gone = if same { l } else { 1 };
            for c in &mut cells[a + gone..end] {
                c.point.column.0 = c.point.column.0.saturating_sub(gone);
            }
            if same {
                cells[a + gone].cell = &tilde;
            }
            cells.drain(a..a + gone);
        }
        // Backgrounds first, so that wide glyphs are not cut.
        let look = |cell: &alacritty_terminal::term::cell::Cell, p: Point| {
            let bold = cell.flags.contains(Flags::BOLD);
            let (mut fg, mut bg) = (self.color(cell.fg, bold, term), self.color(cell.bg, false, term));
            let mut solid = cell.bg != Color::Named(NamedColor::Background);
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut bg);
                solid = true;
            }
            if sel.is_some_and(|s| s.contains(p)) {
                (fg, bg, solid) = (theme::now().border_on, theme::now().fg, true);
            }
            (fg, bg, solid, bold)
        };
        unsafe { cv.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED) };
        let mut band: Option<(R, u32)> = None;
        for i in &cells {
            let row = i.point.line.0 + off;
            let (_, bg, solid, _) = look(i.cell, i.point);
            let q = r(pad + i.point.column.0 as f32 * cw, top + row as f32 * ch, cw, ch);
            match &mut band {
                Some((b, col)) if solid && *col == bg && b.y == q.y && (b.x + b.w - q.x).abs() < 0.5 => b.w += cw,
                _ => {
                    if let Some((b, col)) = band.take() {
                        cv.fill(b, 0.0, col, 1.0);
                    }
                    if solid {
                        band = Some((q, bg));
                    }
                }
            }
        }
        if let Some((b, col)) = band {
            cv.fill(b, 0.0, col, 1.0);
        }
        unsafe { cv.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        for i in &cells {
            let (col, row) = (i.point.column.0, i.point.line.0 + off);
            let cell = i.cell;
            let (fg, _, _, bold) = look(cell, i.point);
            let a = if cell.flags.contains(Flags::DIM) { 0.6 } else { 1.0 };
            let s = (fg, bold, a);
            let next = run.len() + start.0;
            if s != style || row != start.1 || col != next {
                flush(cv, &mut run, &mut adv, style, start);
                style = s;
                start = (col, row);
            }
            match cell.c {
                GREET => mark = Some(row),
                LOGO => logos.push(row),
                HOLE => lone = Some(lone.map_or((col, row, 1), |l: (usize, i32, usize)| (l.0, l.1, l.2 + 1))),
                _ => {}
            }
            let hide = cell.c == ' ' || cell.c == '\t' || ('\u{E7F0}'..='\u{E7F3}').contains(&cell.c) || cell.flags.intersects(Flags::HIDDEN | Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER);
            let (x, y) = (pad + col as f32 * cw, top + row as f32 * ch);
            if cell.flags.intersects(Flags::ALL_UNDERLINES) || self.hot.is_some_and(|l| l.0 as i32 == row && col >= l.1 && col < l.2) {
                cv.fill(r(x, y + base + 2.0, cw, 1.0), 0.0, fg, a);
            }
            if cell.flags.contains(Flags::STRIKEOUT) {
                cv.fill(r(x, y + ch / 2.0, cw, 1.0), 0.0, fg, a);
            }
            let mut g = [0u16];
            if !hide {
                unsafe {
                    let _ = faces[bold as usize].GetGlyphIndices(&(cell.c as u32), 1, g.as_mut_ptr());
                }
            }
            if g[0] == 0 {
                flush(cv, &mut run, &mut adv, style, start);
                start = (col + 1, row);
                if !hide {
                    // Not in the font (emoji, CJK): Windows finds one that has it.
                    let wide = cell.flags.contains(Flags::WIDE_CHAR);
                    let mut s = cell.c.to_string();
                    s.extend(cell.zerowidth().into_iter().flatten());
                    let mid = x + if wide { cw } else { cw / 2.0 };
                    cv.mono(&s, mid, y + ch / 2.0, if wide { px * 0.92 } else { px }, fg, a, Align::Center);
                }
            } else {
                run.push(g[0]);
                adv.push(cw);
            }
        }
        flush(cv, &mut run, &mut adv, style, start);

        // Cursor
        let row = c.cursor.point.line.0 + off;
        if c.cursor.shape != CursorShape::Hidden && row >= 0 && row < self.rows as i32 {
            let (tx, ty) = (c.cursor.point.column.0 as f32 * cw, row as f32 * ch);
            self.cx.go_with(tx, 90.0, now, CALM);
            self.cy.go_with(ty, 90.0, now, CALM);
            let (x, y) = (pad + self.cx.get(now), top + self.cy.get(now));
            match c.cursor.shape {
                _ if !self.focused => cv.stroke(r(x, y, cw, ch), 2.0, theme::now().term, 0.5),
                CursorShape::Underline => cv.fill(r(x, y + ch - 2.0, cw, 2.0), 0.0, theme::now().term, 1.0),
                // Programs ask for a block; the plain prompt gets a beam.
                CursorShape::Block if c.mode.contains(TermMode::ALT_SCREEN) => cv.fill(r(x, y, cw, ch), 2.0, theme::now().term, 0.55),
                _ => cv.fill(r(x, y, (1.6 * self.win.scale).round().max(1.0), ch), 0.0, theme::now().term, 1.0),
            }
        }
        if off > 0 {
            // Where we are in the history
            let hist = term.grid().history_size().max(1) as f32;
            let total = hist + self.rows as f32;
            let track = h as f32 - top - pad;
            let bh = (track * self.rows as f32 / total).max(24.0);
            let y = top + (track - bh) * (1.0 - off as f32 / hist);
            cv.fill(r(w as f32 - 9.0, y, 4.0, bh), 2.0, theme::now().term, 0.35);
        }

        // Greeting. Its marker may have scrolled out above while the rest still shows.
        if mark.is_none() {
            let oldest = -(term.grid().history_size() as i32);
            let above = |ch: char, n: i32| (1..=n).map(|n| -off - n).take_while(|l| *l >= oldest).find(|l| (0..2.min(self.cols)).any(|c| term.grid()[Line(*l)][Column(c)].c == ch)).map(|l| l + off);
            mark = above(GREET, 15);
            logos.extend(above(LOGO, 11));
        }
        if !logos.is_empty() {
            let known = self.win.pics.get(cv, "orion", None);
            let b = known.or_else(|| decode_image(include_bytes!("../../assets/orion.png"), 480).and_then(|mut p| {
                dye(&mut p);
                self.win.pics.get(cv, "orion", Some(&p))
            }));
            let area = r(0.0, top, w as f32, h as f32 - top);
            if let Some(b) = b {
                cv.clip(area, |cv| logos.iter().for_each(|row| cv.bitmap(&b, r(pad + cw, top + *row as f32 * ch, 22.0 * cw, 12.0 * ch), 1.0)));
            }
        }
        if lone.is_some() != self.lone {
            self.lone = lone.is_some();
            self.greet = None;
        }
        if let Some((col, row, n)) = lone {
            let height = n as f32 * ch;
            let width = height * 600.0 / 270.0;
            self.hole_at = Some(r(pad + col as f32 * cw, top + row as f32 * ch, width, height));
            return Some(true);
        }
        let row = mark?;
        if let Some((_, hello, date)) = &self.greet {
            let k = self.win.scale * self.font / 11.0;
            let y = top + row as f32 * ch;
            let n = hello.chars().count().max(2) as f32;
            let mut x = pad;
            cv.clip(r(0.0, top, w as f32, h as f32 - top), |cv| {
            for (i, c) in hello.chars().enumerate() {
                let t = i as f32 / (n - 1.0);
                let col = violet(((139.0 + 91.0 * t) as u32) << 16 | ((77.0 + 118.0 * t) as u32) << 8 | 255);
                cv.mono(&c.to_string(), x, y + ch * 1.0, px * 2.0, col, 1.0, Align::Left);
                x += cw * 2.0;
            }
            cv.mono(date, pad, y + ch * 2.6, px, violet(0x9684BE), 1.0, Align::Left);
            });
            let height = (ch * 11.3).min(270.0 * k * 1.2);
            let width = height * 600.0 / 270.0;
            self.hole_at = (h as f32 - top > ch * 16.0).then(|| r(pad - 6.0, y + ch * 3.3, width, height));
            Some(true)
        } else {
            Some(true)
        }
    }
}
