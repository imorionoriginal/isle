//! The window manager: workspaces, tiling, focus, dragging, animations.
use super::events::{claim_input, Btn};
use super::guard::{self, Saved};
use super::util::*;
use crate::core::anim::{Glide, CALM};
use crate::core::config::{Config, Rule};
use crate::core::keys::Action;
use crate::core::layout::*;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const SCRATCH: usize = 10;
pub const BAR: i32 = 46;
const MOVE_MS: f32 = 450.0;
const SLIDE_MS: f32 = 550.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Full {
    Max,
    Screen,
}

pub struct Win {
    pub h: isize,
    pub pid: u32,
    pub ws: usize,
    pub floating: bool,
    pub pinned: bool,
    pub minimized: bool,
    /// The app made itself fullscreen (video, game); we keep our hands off.
    pub native_full: bool,
    pub exe: String,
    pub path: String,
    pub class: String,
    pub title: String,
    frect: Rect,
    margins: [i32; 4],
    cur: Rect,
    x: Glide,
    y: Glide,
    gw: Glide,
    gh: Glide,
    /// When the last new size was sent.
    asked: f64,
    park_after: bool,
    pub parked: bool,
    orig: Rect,
    fights: (u32, f64),
    border: u32,
}

#[derive(Default)]
pub struct Space {
    tree: Tree,
    pub mon: usize,
    pub full: Option<(isize, Full)>,
    /// Most recently focused last.
    mru: Vec<isize>,
}

#[derive(Clone, Debug)]
pub struct Monitor {
    pub rect: Rect,
    pub scale: f32,
    pub active: usize,
    pub scratch: bool,
    pub handle: isize,
}

enum Drag {
    Move { h: isize, dx: i32, dy: i32, tiled: bool },
    Size { h: isize, right: bool, bottom: bool, last: (i32, i32) },
}

pub struct Wm {
    pub cfg: Config,
    pub wins: HashMap<isize, Win>,
    pub spaces: Vec<Space>,
    pub mons: Vec<Monitor>,
    pub mon: usize,
    pub focused: isize,
    hover: isize,
    drag: Option<Drag>,
    sizing: Option<(isize, Rect)>,
    pub bar_visible: bool,
    pub dock_space: bool,
    /// Something the bar or dock shows has changed.
    pub changed: bool,
    save_at: Option<f64>,
    saved: Vec<Saved>,
    mute_hover: f64,
    own: u32,
}

fn rect(r: RECT) -> Rect {
    Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}
pub fn window_rect(h: HWND) -> Rect {
    let mut r = RECT::default();
    unsafe {
        let _ = GetWindowRect(h, &mut r);
    }
    rect(r)
}
fn cloaked(h: HWND) -> bool {
    let mut c = 0u32;
    unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut c as *mut _ as _, 4).is_ok() && c != 0 }
}
fn cursor() -> (i32, i32) {
    let mut p = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut p);
    }
    (p.x, p.y)
}
fn border(h: HWND, rgb: u32) {
    let c = (rgb & 0xff) << 16 | (rgb & 0xff00) | rgb >> 16;
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_BORDER_COLOR, &c as *const _ as _, 4);
    }
}
fn round_corners(h: HWND, on: bool) {
    let c = if on { DWMWCP_ROUND } else { DWMWCP_DONOTROUND };
    unsafe {
        let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, &c as *const _ as _, 4);
    }
}

const IGNORED: &[&str] = &[
    "Progman", "WorkerW", "Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Windows.UI.Core.CoreWindow", "XamlExplorerHostIslandWindow",
    "ForegroundStaging", "MultitaskingViewFrame", "TaskListThumbnailWnd", "NotifyIconOverflowWindow", "TopLevelWindowForOverflowXamlIsland",
    "Shell_InputSwitchTopLevelWindow", "SysShadow", "tooltips_class32", "#32768", "Ghost", "IsleShell", "IsleMain", "IsleAssistant", "OSKMainClass", "MagUIClass",
];

impl Wm {
    pub fn new(cfg: Config) -> Wm {
        let mut w = Wm {
            wins: HashMap::new(),
            spaces: (0..=SCRATCH).map(|_| Space::default()).collect(),
            mons: vec![],
            mon: 0,
            focused: 0,
            hover: 0,
            drag: None,
            sizing: None,
            bar_visible: cfg.bar.show,
            dock_space: cfg.dock.show && cfg.dock.keep_open,
            changed: true,
            save_at: None,
            saved: vec![],
            mute_hover: 0.0,
            own: std::process::id(),
            cfg,
        };
        w.read_monitors();
        w
    }

    // ---- monitors ----

    pub fn read_monitors(&mut self) {
        unsafe extern "system" fn each(m: HMONITOR, _: HDC, _: *mut RECT, l: LPARAM) -> BOOL {
            (*(l.0 as *mut Vec<HMONITOR>)).push(m);
            BOOL(1)
        }
        let mut list: Vec<HMONITOR> = vec![];
        unsafe {
            let _ = EnumDisplayMonitors(None, None, Some(each), LPARAM(&mut list as *mut _ as isize));
        }
        let mut mons = vec![];
        for m in list {
            let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let (mut dx, mut dy) = (96, 96);
            unsafe {
                if !GetMonitorInfoW(m, &mut i).as_bool() {
                    continue;
                }
                let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            }
            mons.push((i.dwFlags & 1 == 0, Monitor { rect: rect(i.rcMonitor), scale: dx as f32 / 96.0, active: 0, scratch: false, handle: m.0 as isize }));
        }
        if mons.is_empty() {
            return; // screens are off for a moment
        }
        mons.sort_by_key(|m| (m.0, m.1.rect.x, m.1.rect.y));
        let old = std::mem::take(&mut self.mons);
        let mut used = vec![];
        for (i, (_, mut m)) in mons.into_iter().enumerate() {
            let keep = old.get(i).map(|o| o.active).filter(|a| !used.contains(a));
            m.active = keep.or_else(|| (0..SCRATCH).find(|s| !used.contains(s))).unwrap_or(0);
            m.scratch = old.get(i).is_some_and(|o| o.scratch);
            used.push(m.active);
            self.spaces[m.active].mon = i;
            self.mons.push(m);
        }
        let n = self.mons.len();
        for s in &mut self.spaces {
            if s.mon >= n {
                s.mon = 0;
            }
        }
        self.mon = self.mon.min(n - 1);
        self.changed = true;
    }

    /// Where windows may go on a monitor.
    pub fn area(&self, m: usize) -> Rect {
        let mon = &self.mons[m];
        let mut r = mon.rect;
        if self.bar_visible {
            let b = (BAR as f32 * mon.scale) as i32;
            r.y += b;
            r.h -= b;
        }
        if self.dock_space && m == 0 {
            r.h -= (66.0 * mon.scale) as i32;
        }
        r
    }
    fn mon_at(&self, x: i32, y: i32) -> usize {
        self.mons.iter().position(|m| m.rect.contains(x, y)).unwrap_or(self.mon)
    }
    pub fn active(&self) -> usize {
        let m = &self.mons[self.mon];
        if m.scratch {
            SCRATCH
        } else {
            m.active
        }
    }
    fn visible(&self, ws: usize) -> bool {
        if ws == SCRATCH {
            self.mons.iter().any(|m| m.scratch)
        } else {
            self.mons.iter().any(|m| m.active == ws)
        }
    }

    // ---- which windows count ----

    fn rule<'a>(&'a self, exe: &str, class: &str, title: &str) -> impl Iterator<Item = &'a Rule> {
        let (e, c, t) = (exe.to_lowercase(), class.to_lowercase(), title.to_lowercase());
        self.cfg.rules.iter().filter(move |r| {
            let hit = |want: &str, have: &str| want.is_empty() || have.contains(&want.to_lowercase());
            !(r.exe.is_empty() && r.class.is_empty() && r.title.is_empty()) && hit(&r.exe, &e) && hit(&r.class, &c) && hit(&r.title, &t)
        })
    }

    fn try_manage(&mut self, h: isize, startup: bool) -> bool {
        if self.wins.contains_key(&h) {
            return false;
        }
        let w = hw(h);
        unsafe {
            if !IsWindow(Some(w)).as_bool() || !IsWindowVisible(w).as_bool() || GetAncestor(w, GA_ROOT) != w || cloaked(w) || IsIconic(w).as_bool() && !startup {
                return false;
            }
            let style = GetWindowLongPtrW(w, GWL_STYLE) as u32;
            let ex = GetWindowLongPtrW(w, GWL_EXSTYLE) as u32;
            let caption = style & WS_CAPTION.0 == WS_CAPTION.0;
            if ex & WS_EX_TOOLWINDOW.0 != 0 || ex & WS_EX_NOACTIVATE.0 != 0 || style & WS_CHILD.0 != 0 || style & WS_DISABLED.0 != 0 && !startup {
                return false;
            }
            let class = class_of(w);
            let pid = pid_of(w);
            if IGNORED.contains(&class.as_str()) {
                return false;
            }
            let title = title_of(w);
            let owner = GetWindow(w, GW_OWNER).unwrap_or_default();
            if title.is_empty() && !caption {
                return false;
            }
            // Without a frame it can be a menu or an overlay, or a program that draws its own
            // window (many music players). Those have no owner and a button on the taskbar.
            if !caption && style & WS_THICKFRAME.0 == 0 && ex & WS_EX_APPWINDOW.0 == 0 {
                let through = ex & WS_EX_TRANSPARENT.0 != 0;
                let r = window_rect(w);
                let covers = ex & WS_EX_TOPMOST.0 != 0 && self.mons.iter().any(|m| r.w >= m.rect.w && r.h >= m.rect.h);
                if !owner.is_invalid() || through || covers || r.w < 120 || r.h < 60 {
                    return false;
                }
            }
            let path = exe_path(pid);
            let exe = path.rsplit('\\').next().unwrap_or("").to_lowercase();
            let r = window_rect(w);
            if r.w < 40 || r.h < 20 {
                return false;
            }
            let mut floating = !owner.is_invalid() || style & WS_THICKFRAME.0 == 0 || ex & (WS_EX_DLGMODALFRAME.0 | WS_EX_TOPMOST.0) != 0 || class == "#32770";
            let mut ws = self.wins.get(&(owner.0 as isize)).map(|o| o.ws);
            for r in self.rule(&exe, &class, &title) {
                if r.ignore {
                    return false;
                }
                floating = r.float.unwrap_or(floating);
                ws = r.workspace.filter(|n| (1..=10).contains(n)).map(|n| n - 1).or(ws);
            }
            if IsZoomed(w).as_bool() {
                let _ = ShowWindow(w, SW_SHOWNOACTIVATE);
                let _ = ShowWindow(w, SW_RESTORE);
            }
            let cur = window_rect(w);
            let m = self.mon_at(cur.center().0, cur.center().1);
            // Windows that open while the scratchpad is up belong to the workspace below it,
            // unless they were opened from it.
            let ws = ws.unwrap_or(if startup { self.mons[m].active } else { self.active() });
            let mut win = Win {
                h, pid, ws, floating, pinned: false, minimized: IsIconic(w).as_bool(), native_full: false,
                exe, path, class, title, frect: cur, margins: [0; 4], cur, x: Glide::new(cur.x as f32), y: Glide::new(cur.y as f32), gw: Glide::new(cur.w as f32), gh: Glide::new(cur.h as f32), asked: 0.0,
                park_after: false, parked: false, orig: cur, fights: (0, 0.0), border: u32::MAX,
            };
            win.measure();
            win.cur = win.visual(cur);
            win.gw.set(win.cur.w as f32);
            win.gh.set(win.cur.h as f32);
            win.frect = win.cur;
            win.x.set(win.cur.x as f32);
            win.y.set(win.cur.y as f32);
            if floating && !startup {
                self.keep_inside(&mut win);
            }
            round_corners(w, true);
            log(format!("+ {:x} {} [{}] '{}' ws{} {}", h, win.exe, win.class, win.title, ws + 1, if floating { "float" } else { "tile" }));
            let minimized = win.minimized;
            self.wins.insert(h, win);
            if !floating && !minimized {
                self.tile(h, None);
            }
            self.changed = true;
            self.save_soon();
            true
        }
    }

    fn keep_inside(&self, w: &mut Win) {
        let m = self.spaces[w.ws].mon.min(self.mons.len() - 1);
        let a = self.area(m);
        let (cx, cy) = w.frect.center();
        if !a.contains(cx, cy) || w.frect.y < a.y {
            w.frect.w = w.frect.w.min(a.w - 40);
            w.frect.h = w.frect.h.min(a.h - 40);
            w.frect.x = a.x + (a.w - w.frect.w) / 2;
            w.frect.y = a.y + (a.h - w.frect.h) / 2;
        }
    }

    fn tile(&mut self, h: isize, at: Option<(i32, i32)>) {
        let ws = self.wins[&h].ws;
        let area = self.space_area(ws);
        let sp = &mut self.spaces[ws];
        let target = if at.is_some() { None } else { sp.mru.iter().rev().copied().find(|x| *x != h && sp.tree.contains(*x)) };
        sp.tree.insert(h, target, at.or(Some(cursor())), area);
        if sp.full.is_some_and(|f| f.1 == Full::Max) {
            sp.full = None; // a new window ends the maximized state
        }
    }

    fn forget(&mut self, h: isize, now: f64) {
        let Some(w) = self.wins.remove(&h) else { return };
        log(format!("- {:x} {}", h, w.exe));
        let sp = &mut self.spaces[w.ws];
        sp.tree.remove(h);
        sp.mru.retain(|x| *x != h);
        if sp.full.is_some_and(|f| f.0 == h) {
            sp.full = None;
        }
        if self.hover == h {
            self.hover = 0;
        }
        self.changed = true;
        self.save_soon();
        self.arrange(now);
        if self.focused == h {
            self.focused = 0;
            self.focus_space(now);
        }
    }

    /// Takes over the windows that are already open.
    pub fn adopt(&mut self, now: f64) {
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            (*(l.0 as *mut Vec<isize>)).push(h.0 as isize);
            BOOL(1)
        }
        let mut list: Vec<isize> = vec![];
        unsafe {
            let _ = EnumWindows(Some(each), LPARAM(&mut list as *mut _ as isize));
        }
        for h in list.into_iter().rev() {
            self.try_manage(h, true);
        }
        self.arrange(now);
        let f = unsafe { GetForegroundWindow() }.0 as isize;
        if self.wins.contains_key(&f) {
            self.set_focused(f);
        } else {
            self.focus_space(now);
        }
    }

    // ---- placing ----

    fn space_area(&self, ws: usize) -> Rect {
        let m = if ws == SCRATCH { self.mons.iter().position(|m| m.scratch).unwrap_or(self.mon) } else { self.spaces[ws].mon };
        self.area(m.min(self.mons.len() - 1))
    }

    fn targets(&self, ws: usize) -> Vec<(isize, Rect)> {
        let sp = &self.spaces[ws];
        let area = self.space_area(ws);
        let m = if ws == SCRATCH { self.mon } else { sp.mon };
        let k = self.mons[m].scale;
        let (gi, go) = ((self.cfg.tiling.gap_in as f32 * k) as i32, (self.cfg.tiling.gap_out as f32 * k) as i32);
        let extra = if ws == SCRATCH { (self.cfg.tiling.scratch_gap as f32 * k) as i32 } else { 0 };
        let mut v = sp.tree.rects(area, gi, go + extra);
        for w in self.wins.values().filter(|w| w.ws == ws && w.floating && !w.minimized) {
            v.push((w.h, w.frect));
        }
        if let Some((h, f)) = sp.full {
            let r = match f {
                Full::Max => area.inset(go),
                Full::Screen => self.mons[m].rect,
            };
            if let Some(e) = v.iter_mut().find(|e| e.0 == h) {
                e.1 = r;
            }
        }
        v
    }

    fn tempo(&self, ms: f32) -> f32 {
        if self.cfg.look.animations {
            ms / self.cfg.look.speed
        } else {
            0.0
        }
    }

    /// Sends every visible window to its place.
    pub fn arrange(&mut self, now: f64) {
        let ms = self.tempo(MOVE_MS);
        let smooth = self.cfg.look.smooth_resize;
        let held = match &self.drag {
            Some(Drag::Move { h, .. }) => *h,
            _ => self.sizing.map(|s| s.0).unwrap_or(0),
        };
        for ws in 0..=SCRATCH {
            if !self.visible(ws) {
                continue;
            }
            for (h, r) in self.targets(ws) {
                if h != held {
                    if let Some(w) = self.wins.get_mut(&h) {
                        w.go(r, ms, now, smooth);
                    }
                }
            }
        }
        self.borders();
    }

    fn arrange_now(&mut self, now: f64) {
        let (a, s) = (self.cfg.look.animations, ());
        self.cfg.look.animations = false;
        self.arrange(now);
        self.cfg.look.animations = a;
        s
    }

    /// Below every screen. Off to the side would show up on a second monitor.
    fn park_y(&self) -> i32 {
        self.mons.iter().map(|m| m.rect.y + m.rect.h).max().unwrap_or(1080) + 200
    }

    /// Advances animations. True while something still moves.
    pub fn tick(&mut self, now: f64) -> bool {
        let mut busy = false;
        let park = self.park_y();
        for w in self.wins.values_mut() {
            if w.minimized || w.native_full {
                continue;
            }
            let done = w.settled(now);
            let r = w.at(now);
            // A new size is sent when the app has taken the last one: fast apps follow
            // every frame, slow ones take fewer steps instead of falling behind.
            let resize = (r.w, r.h) != (w.cur.w, w.cur.h);
            if r != w.cur && (!resize || done || w.caught_up(now)) {
                if resize {
                    w.asked = now;
                }
                w.put(r);
            }
            if done && w.park_after {
                w.park_after = false;
                w.parked = true;
                w.y.set(park as f32);
                let r = Rect::new(w.cur.x, park, w.cur.w, w.cur.h);
                w.place(r);
            }
            busy |= !done;
        }
        if let Some(t) = self.save_at {
            if now >= t {
                self.save_at = None;
                self.save();
            }
        }
        busy
    }
    pub fn deadline(&self) -> Option<f64> {
        self.save_at
    }
    fn save_soon(&mut self) {
        self.save_at.get_or_insert(now_ms() + 300.0);
    }
    fn originals(&self) -> Vec<Saved> {
        self.wins.values().map(|w| Saved { h: w.h, pid: w.pid, x: w.orig.x, y: w.orig.y, w: w.orig.w, hh: w.orig.h }).collect()
    }
    fn save(&mut self) {
        let s = self.originals();
        if s != self.saved {
            guard::save(&s);
            self.saved = s;
        }
    }
    pub fn release_all(&mut self) {
        for w in self.wins.values().filter(|w| w.pinned) {
            unsafe {
                let _ = SetWindowPos(hw(w.h), Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        guard::restore(&self.originals());
        let _ = std::fs::remove_file(guard::state_file());
    }

    fn borders(&mut self) {
        let t = crate::core::theme::now();
        let (on, off) = (t.border_on, t.border_off);
        let f = self.focused;
        for w in self.wins.values_mut() {
            let c = if w.h == f { on } else { off };
            if w.border != c {
                w.border = c;
                border(hw(w.h), c);
            }
        }
    }

    // ---- focus ----

    fn set_focused(&mut self, h: isize) {
        self.focused = h;
        if let Some(ws) = self.wins.get(&h).map(|w| w.ws) {
            let m = &mut self.spaces[ws].mru;
            m.retain(|x| *x != h);
            m.push(h);
            if ws != SCRATCH {
                self.mon = self.spaces[ws].mon;
            }
        }
        self.borders();
        self.changed = true;
    }

    pub fn focus(&mut self, h: isize) {
        if h == 0 {
            // The desktop itself, so that keys do not reach a hidden window.
            claim_input();
            unsafe {
                let _ = SetForegroundWindow(GetShellWindow());
            }
            self.set_focused(0);
            return;
        }
        claim_input();
        unsafe {
            let _ = SetForegroundWindow(hw(h));
        }
        self.set_focused(h);
    }

    /// Focuses the window that had the focus last on the current workspace.
    pub fn focus_space(&mut self, _now: f64) {
        let ws = self.active();
        let sp = &self.spaces[ws];
        let ok = |h: &isize| self.wins.get(h).is_some_and(|w| w.ws == ws && !w.minimized);
        let h = sp.full.map(|f| f.0).filter(|h| ok(h))
            .or_else(|| sp.mru.iter().rev().copied().find(|h| ok(h)))
            .or_else(|| sp.tree.ids().into_iter().find(|h| ok(h)))
            .or_else(|| self.wins.values().find(|w| w.ws == ws && !w.minimized).map(|w| w.h))
            .unwrap_or(0);
        self.mute_hover = now_ms() + 250.0;
        self.focus(h);
    }

    /// Brings a window to the user, wherever it is.
    pub fn reveal(&mut self, h: isize, now: f64) {
        let Some(w) = self.wins.get(&h) else { return };
        let ws = w.ws;
        if w.minimized {
            unsafe {
                let _ = ShowWindowAsync(hw(h), SW_RESTORE);
            }
        }
        if !self.visible(ws) {
            if ws == SCRATCH {
                self.toggle_scratch(now);
            } else {
                self.switch(ws, now);
            }
        }
        self.focus(h);
    }

    // ---- workspaces ----

    pub fn switch(&mut self, ws: usize, now: f64) {
        let ws = ws.min(SCRATCH - 1);
        if let Some(m) = self.mons.iter().position(|m| m.active == ws) {
            self.mon = m;
            if self.mons[m].scratch {
                self.toggle_scratch(now);
            }
            self.focus_space(now);
            return;
        }
        let m = self.mon;
        if self.mons[m].scratch {
            self.hide_space(SCRATCH, 0, now);
            self.mons[m].scratch = false;
        }
        let old = self.mons[m].active;
        let dir = if ws > old { 1 } else { -1 };
        self.mons[m].active = ws;
        self.spaces[ws].mon = m;
        for w in self.wins.values_mut().filter(|w| w.pinned && w.ws == old) {
            w.ws = ws;
        }
        self.hide_space(old, -dir, now);
        self.show_space(ws, dir, now);
        self.focus_space(now);
        self.changed = true;
    }

    fn slides(&self) -> bool {
        self.mons.len() == 1 && self.cfg.look.animations
    }

    fn hide_space(&mut self, ws: usize, dir: i32, now: f64) {
        let width = self.mons[self.mon].rect.w;
        let slide = self.slides() && dir != 0;
        let ms = self.tempo(SLIDE_MS);
        let park = self.park_y();
        for w in self.wins.values_mut().filter(|w| w.ws == ws && !w.minimized) {
            if slide && !w.native_full {
                w.x.go((w.x.target() as i32 + dir * width) as f32, ms, now);
                w.park_after = true;
            } else {
                w.native_full = false;
                w.park_after = false;
                w.parked = true;
                w.y.set(park as f32);
                let r = Rect::new(w.cur.x, park, w.cur.w, w.cur.h);
                w.place(r);
            }
        }
    }

    fn show_space(&mut self, ws: usize, dir: i32, now: f64) {
        let width = self.mons[self.mon].rect.w;
        let slide = self.slides() && dir != 0;
        let ms = self.tempo(SLIDE_MS);
        for (h, r) in self.targets(ws) {
            let Some(w) = self.wins.get_mut(&h) else { continue };
            w.park_after = false;
            let was = w.parked;
            w.parked = false;
            if slide {
                // Caught in the middle of leaving: turn around from where it is.
                let from = if was { r.x + dir * width } else { w.cur.x };
                w.place(Rect::new(from, r.y, r.w, r.h));
                w.x.set(from as f32);
                w.x.go(r.x as f32, ms, now);
                w.y.set(r.y as f32);
            } else {
                w.x.set(r.x as f32);
                w.y.set(r.y as f32);
                w.place(r);
            }
        }
        if let Some((h, _)) = self.spaces[ws].full {
            raise(h);
        }
    }

    pub fn toggle_scratch(&mut self, now: f64) {
        let m = self.mon;
        if self.mons[m].scratch {
            self.mons[m].scratch = false;
            self.hide_space(SCRATCH, 0, now);
        } else {
            for i in 0..self.mons.len() {
                self.mons[i].scratch = i == m;
            }
            self.spaces[SCRATCH].mon = m;
            let ms = self.tempo(400.0);
            let top = self.mons[m].rect.y;
            for (h, r) in self.targets(SCRATCH) {
                if let Some(w) = self.wins.get_mut(&h) {
                    w.parked = false;
                    w.park_after = false;
                    w.x.set(r.x as f32);
                    w.y.set((top - r.h) as f32);
                    w.place(Rect::new(r.x, if ms > 0.0 { top - r.h } else { r.y }, r.w, r.h));
                    w.y.go(r.y as f32, ms, now);
                }
                raise(h);
            }
        }
        self.focus_space(now);
        self.changed = true;
    }

    pub fn send(&mut self, h: isize, ws: usize, follow: bool, now: f64) {
        let Some(old) = self.wins.get(&h).map(|w| w.ws) else { return };
        if old == ws {
            return;
        }
        let sp = &mut self.spaces[old];
        sp.tree.remove(h);
        sp.mru.retain(|x| *x != h);
        if sp.full.is_some_and(|f| f.0 == h) {
            sp.full = None;
        }
        let Some(w) = self.wins.get_mut(&h) else { return };
        w.ws = ws;
        w.pinned = false;
        let tiled = !w.floating && !w.minimized;
        if tiled {
            self.tile(h, None);
        }
        self.spaces[ws].mru.push(h);
        let seen = self.visible(ws);
        let park = self.park_y();
        let slide = self.slides();
        let width = self.mons[self.mon].rect.w;
        let ms = self.tempo(SLIDE_MS);
        if !seen && follow && slide {
            // Comes in from the side with its new workspace, as in Hyprland. Standing still
            // would look as if nothing happened when it is alone there.
            if let Some(w) = self.wins.get_mut(&h) {
                w.parked = true;
            }
        } else if !seen && !follow && slide && ws != SCRATCH {
            if let Some(w) = self.wins.get_mut(&h) {
                w.x.go((w.cur.x + if ws > old { width } else { -width }) as f32, ms, now);
                w.park_after = true;
            }
        } else if !seen && !follow {
            if let Some(w) = self.wins.get_mut(&h) {
                w.parked = true;
                w.y.set(park as f32);
                let r = Rect::new(w.cur.x, park, w.cur.w, w.cur.h);
                w.place(r);
            }
        }
        if follow && ws != SCRATCH {
            if !seen {
                // It travels along instead of leaving and coming back.
                self.switch(ws, now);
            }
            self.arrange(now);
            self.focus(h);
        } else {
            self.arrange(now);
            self.focus_space(now);
        }
        self.changed = true;
    }

    // ---- actions ----

    /// Returns false for actions the shell has to handle.
    pub fn act(&mut self, a: &Action, now: f64) -> bool {
        let f = if self.wins.contains_key(&self.focused) { self.focused } else { 0 };
        let ws = self.active();
        match a {
            Action::Workspace(n) => self.switch(n - 1, now),
            Action::WorkspaceBy(d) => {
                let to = (self.mons[self.mon].active as i32 + d).clamp(0, SCRATCH as i32 - 1);
                self.switch(to as usize, now)
            }
            Action::Send(n) => self.send(f, n - 1, false, now),
            Action::SendFollow(n) => self.send(f, n - 1, true, now),
            Action::SendBy(d) => {
                let to = (self.mons[self.mon].active as i32 + d).clamp(0, SCRATCH as i32 - 1);
                self.send(f, to as usize, true, now)
            }
            Action::SendScratch => self.send(f, SCRATCH, false, now),
            Action::Scratch => self.toggle_scratch(now),
            Action::Focus(d) => self.focus_dir(f, *d, now),
            Action::Move(d) => self.move_dir(f, *d, now),
            Action::Close if f != 0 => unsafe {
                let _ = PostMessageW(Some(hw(f)), WM_CLOSE, WPARAM(0), LPARAM(0));
            },
            Action::Kill if f != 0 => unsafe {
                if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, self.wins[&f].pid) {
                    let _ = TerminateProcess(p, 1);
                    let _ = CloseHandle(p);
                }
            },
            Action::Float if f != 0 => self.toggle_float(f, now),
            Action::Maximize if f != 0 => self.full(f, Full::Max, now),
            Action::Fullscreen if f != 0 => self.full(f, Full::Screen, now),
            Action::Pin if f != 0 => {
                if let Some(w) = self.wins.get_mut(&f).filter(|w| w.floating) {
                    w.pinned = !w.pinned;
                    let z = if w.pinned { HWND_TOPMOST } else { HWND_NOTOPMOST };
                    unsafe {
                        let _ = SetWindowPos(hw(f), Some(z), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
                    }
                }
            }
            Action::Ratio(d) => {
                if self.spaces[ws].tree.ratio(f, *d) {
                    self.arrange(now);
                }
            }
            Action::Close | Action::Kill | Action::Float | Action::Maximize | Action::Fullscreen | Action::Pin => {}
            _ => return false,
        }
        true
    }

    fn focus_dir(&mut self, f: isize, d: Dir, now: f64) {
        let ws = self.active();
        self.mute_hover = now + 250.0;
        let list = self.targets(ws);
        let me = list.iter().find(|v| v.0 == f).map(|v| v.1);
        let Some(me) = me else { return self.focus_space(now) };
        if self.spaces[ws].full.is_some() && self.mons.len() == 1 {
            return;
        }
        let n = self.spaces[ws].tree.neighbor(f, d, self.space_area(ws)).or_else(|| pick(me, d, list.into_iter().filter(|v| v.0 != f)));
        if let Some(n) = n {
            return self.focus(n);
        }
        let other = self.mons.iter().enumerate().filter(|(i, _)| *i != self.mon).map(|(i, m)| (i as isize, m.rect));
        if let Some(m) = pick(self.mons[self.mon].rect, d, other) {
            self.mon = m as usize;
            self.focus_space(now);
        }
    }

    fn move_dir(&mut self, f: isize, d: Dir, now: f64) {
        let ws = self.active();
        let Some(w) = self.wins.get_mut(&f) else { return };
        if w.floating {
            let s = 60;
            match d {
                Dir::Left => w.frect.x -= s,
                Dir::Right => w.frect.x += s,
                Dir::Up => w.frect.y -= s,
                Dir::Down => w.frect.y += s,
            }
            return self.arrange(now);
        }
        self.mute_hover = now + 600.0;
        if let Some(n) = self.spaces[ws].tree.neighbor(f, d, self.space_area(ws)) {
            self.spaces[ws].tree.swap(f, n);
            return self.arrange(now);
        }
        let other = self.mons.iter().enumerate().filter(|(i, _)| *i != self.mon).map(|(i, m)| (i as isize, m.rect));
        if let Some(m) = pick(self.mons[self.mon].rect, d, other) {
            let to = self.mons[m as usize].active;
            self.send(f, to, true, now);
        }
    }

    fn toggle_float(&mut self, h: isize, now: f64) {
        let Some(w) = self.wins.get(&h) else { return };
        let (ws, floating) = (w.ws, w.floating);
        let a = self.space_area(ws);
        let Some(w) = self.wins.get_mut(&h) else { return };
        w.floating = !floating;
        if floating {
            self.tile(h, None);
        } else {
            let (cw, ch) = ((a.w as f32 * 0.6) as i32, (a.h as f32 * 0.7) as i32);
            w.frect = Rect::new(a.x + (a.w - cw) / 2, a.y + (a.h - ch) / 2, cw, ch);
            self.spaces[ws].tree.remove(h);
            raise(h);
        }
        self.spaces[ws].full = None;
        self.arrange(now);
        self.changed = true;
    }

    fn full(&mut self, h: isize, f: Full, now: f64) {
        let ws = self.wins[&h].ws;
        let on = self.spaces[ws].full != Some((h, f));
        self.spaces[ws].full = on.then_some((h, f));
        round_corners(hw(h), !(on && f == Full::Screen));
        self.arrange(now);
        if on {
            raise(h);
        }
        self.changed = true;
    }

    /// True when a window covers the whole monitor and the bar must step aside.
    pub fn covered(&self, m: usize) -> bool {
        let mon = &self.mons[m];
        let sp = &self.spaces[mon.active];
        sp.full.is_some_and(|f| f.1 == Full::Screen) || self.wins.values().any(|w| w.native_full && w.ws == mon.active && !w.minimized)
    }

    // ---- events ----

    pub fn on_event(&mut self, ev: u32, h: isize, now: f64) {
        let known = self.wins.contains_key(&h);
        match ev {
            EVENT_OBJECT_DESTROY => {
                if known {
                    self.forget(h, now);
                }
            }
            EVENT_OBJECT_HIDE | EVENT_OBJECT_CLOAKED => {
                if known && (!unsafe { IsWindowVisible(hw(h)) }.as_bool() || cloaked(hw(h))) {
                    self.forget(h, now);
                }
            }
            EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED => self.opened(h, now),
            EVENT_OBJECT_NAMECHANGE => {
                if let Some(w) = self.wins.get_mut(&h) {
                    let t = title_of(hw(h));
                    if w.title != t {
                        w.title = t;
                        self.changed |= self.focused == h;
                    }
                } else {
                    self.opened(h, now);
                }
            }
            EVENT_SYSTEM_FOREGROUND => self.foreground(h, now),
            EVENT_SYSTEM_MINIMIZESTART => {
                if let Some(w) = self.wins.get_mut(&h) {
                    w.minimized = true;
                    let ws = w.ws;
                    self.spaces[ws].tree.remove(h);
                    self.arrange(now);
                    if self.focused == h {
                        self.focus_space(now);
                    }
                    self.changed = true;
                }
            }
            EVENT_SYSTEM_MINIMIZEEND => {
                if self.wins.get(&h).is_some_and(|w| w.minimized) {
                    let act = self.active();
                    let park = self.park_y();
                    if let Some(w) = self.wins.get_mut(&h) {
                        w.minimized = false;
                        w.parked = false;
                        let old = w.ws;
                        w.ws = act; // it comes back where the user is
                        w.cur = w.visual(window_rect(hw(h)));
                        w.gw.set(w.cur.w as f32);
                        w.gh.set(w.cur.h as f32);
                        if w.cur.y >= park - 10 {
                            w.cur.y = 0;
                        }
                        w.x.set(w.cur.x as f32);
                        w.y.set(w.cur.y as f32);
                        self.spaces[old].mru.retain(|x| *x != h);
                    }
                    if !self.wins[&h].floating {
                        self.tile(h, None);
                    }
                    self.arrange(now);
                    self.focus(h);
                }
            }
            EVENT_SYSTEM_MOVESIZESTART if known => {
                let r = window_rect(hw(h));
                self.sizing = Some((h, self.wins[&h].visual(r)));
            }
            EVENT_SYSTEM_MOVESIZEEND if known => self.dropped(h, now),
            EVENT_OBJECT_LOCATIONCHANGE if known => self.moved(h, now),
            _ => {}
        }
    }

    fn opened(&mut self, h: isize, now: f64) {
        if !self.try_manage(h, false) {
            return;
        }
        let ws = self.wins[&h].ws;
        if self.visible(ws) {
            // It appears in its place instead of flying in from the corner.
            if let Some(r) = self.targets(ws).into_iter().find(|t| t.0 == h).map(|t| t.1) {
                if let Some(w) = self.wins.get_mut(&h) {
                    w.x.set(r.x as f32);
                    w.y.set(r.y as f32);
                    w.place(r);
                }
            }
        } else {
            let park = self.park_y();
            if let Some(w) = self.wins.get_mut(&h) {
                w.parked = true;
                w.y.set(park as f32);
                w.place(Rect::new(w.cur.x, park, w.cur.w, w.cur.h));
            }
        }
        self.arrange(now);
        self.mute_hover = now + 400.0;
        if unsafe { GetForegroundWindow() }.0 as isize == h {
            self.set_focused(h);
        } else if self.visible(ws) && !self.wins[&h].floating {
            self.focus(h);
        }
    }

    fn foreground(&mut self, h: isize, now: f64) {
        if unsafe { GetForegroundWindow() }.0 as isize != h {
            return; // old news
        }
        if !self.wins.contains_key(&h) {
            self.opened(h, now);
        }
        let Some(w) = self.wins.get(&h) else {
            // Something we do not manage (our launcher, a menu, the desktop).
            return;
        };
        let ws = w.ws;
        if self.visible(ws) {
            self.set_focused(h);
            return;
        }
        // Windows picks a new window by itself when one closes. That is not a wish to
        // change the workspace; a click in Alt+Tab is.
        let old = hw(self.focused);
        let closed = self.focused == 0 || unsafe { !IsWindow(Some(old)).as_bool() || !IsWindowVisible(old).as_bool() || IsIconic(old).as_bool() };
        if closed {
            self.focus_space(now);
        } else {
            self.reveal(h, now);
        }
    }

    fn moved(&mut self, h: isize, now: f64) {
        let mouse_down = unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) as u16 & 0x8000 != 0 };
        let Some(w) = self.wins.get_mut(&h) else { return };
        if w.minimized || w.parked || w.park_after || self.sizing.is_some_and(|s| s.0 == h) || !w.settled(now) {
            return;
        }
        let raw = window_rect(hw(h));
        let style = unsafe { GetWindowLongPtrW(hw(h), GWL_STYLE) } as u32;
        let ws = w.ws;
        let caption = style & WS_CAPTION.0 == WS_CAPTION.0;
        let covers = self.mons.iter().any(|m| m.rect == raw);
        let ours = self.spaces[ws].full.is_some_and(|f| f.0 == h && f.1 == Full::Screen);
        if covers && !caption && !ours {
            if !w.native_full {
                w.native_full = true;
                self.changed = true;
                log(format!("{:x} went fullscreen by itself", h));
            }
            return;
        }
        if w.native_full {
            w.native_full = false;
            w.cur = w.visual(raw);
            w.gw.set(w.cur.w as f32);
            w.gh.set(w.cur.h as f32);
            self.changed = true;
            return self.arrange_now(now);
        }
        if unsafe { IsZoomed(hw(h)) }.as_bool() {
            // The maximize button means our maximize.
            unsafe {
                let _ = ShowWindowAsync(hw(h), SW_RESTORE);
            }
            if self.spaces[ws].full.is_none() {
                self.full(h, Full::Max, now);
            }
            return;
        }
        let v = w.visual(raw);
        if w.floating {
            if self.spaces[ws].full.is_none_or(|f| f.0 != h) {
                w.frect = v;
                w.cur = v;
                w.gw.set(w.cur.w as f32);
                w.gh.set(w.cur.h as f32);
                w.x.set(v.x as f32);
                w.y.set(v.y as f32);
            }
            return;
        }
        // A tiled window moved itself: put it back, but do not fight forever.
        if (v.x - w.cur.x).abs() > 2 || (v.y - w.cur.y).abs() > 2 {
            if now - w.fights.1 > 3000.0 {
                w.fights = (0, now);
            }
            if w.fights.0 < 4 && !mouse_down {
                w.fights.0 += 1;
                w.measure();
                let r = w.cur;
                w.cur = Rect::default();
                w.place(r);
            }
        }
    }

    /// The user dragged a title bar or an edge the normal way.
    fn dropped(&mut self, h: isize, now: f64) {
        let Some((sh, before)) = self.sizing.take() else { return };
        let Some(w) = self.wins.get_mut(&h).filter(|_| sh == h) else { return };
        let after = w.visual(window_rect(hw(h)));
        w.cur = after;
        w.gw.set(w.cur.w as f32);
        w.gh.set(w.cur.h as f32);
        w.x.set(after.x as f32);
        w.y.set(after.y as f32);
        let ws = w.ws;
        if w.floating {
            w.frect = after;
            let (cx, cy) = after.center();
            let m = self.mon_at(cx, cy);
            let to = self.mons[m].active;
            if ws != SCRATCH && !self.visible(ws) || self.spaces[ws].mon != m && ws != SCRATCH {
                self.wins.get_mut(&h).into_iter().for_each(|w| w.ws = to);
            }
            return;
        }
        if (after.w, after.h) != (before.w, before.h) {
            let (l, r) = (after.x - before.x, after.x + after.w - before.x - before.w);
            let (t, b) = (after.y - before.y, after.y + after.h - before.y - before.h);
            let area = self.space_area(ws);
            self.spaces[ws].tree.drag_edge(h, if r != 0 { r } else { l }, if b != 0 { b } else { t }, r != 0, b != 0, area);
        } else {
            self.drop_tile(h);
        }
        self.arrange(now);
    }

    /// Puts a tile where the cursor is.
    fn drop_tile(&mut self, h: isize) {
        let (x, y) = cursor();
        let m = self.mon_at(x, y);
        let old = self.wins[&h].ws;
        let to = if old == SCRATCH { old } else { self.mons[m].active };
        let own = self.targets(old).into_iter().find(|t| t.0 == h).map(|t| t.1);
        if to == old && own.is_some_and(|r| r.contains(x, y)) && self.spaces[old].tree.contains(h) {
            return;
        }
        self.spaces[old].tree.remove(h);
        if let Some(w) = self.wins.get_mut(&h) {
            w.ws = to;
        }
        let area = self.space_area(to);
        // Outside the tiled area counts as its nearest point.
        let at = (x.clamp(area.x, area.x + area.w - 1), y.clamp(area.y, area.y + area.h - 1));
        self.tile(h, Some(at));
        self.mon = m;
        self.changed = true;
    }

    // ---- mouse ----

    fn under(&self, x: i32, y: i32) -> isize {
        let h = unsafe { GetAncestor(WindowFromPoint(POINT { x, y }), GA_ROOT) }.0 as isize;
        if self.wins.contains_key(&h) {
            h
        } else {
            0
        }
    }

    pub fn mouse_moved(&mut self, now: f64) {
        let (x, y) = super::events::pointer();
        let gap = self.space_area(self.active());
        match &mut self.drag {
            Some(Drag::Move { h, dx, dy, .. }) => {
                if let Some(w) = self.wins.get_mut(h) {
                    let r = Rect::new(x - *dx, y - *dy, w.cur.w, w.cur.h);
                    w.x.set(r.x as f32);
                    w.y.set(r.y as f32);
                    w.frect = r;
                    w.place(r);
                }
            }
            Some(Drag::Size { h, right, bottom, last }) => {
                let (h, right, bottom) = (*h, *right, *bottom);
                let (dx, dy) = (x - last.0, y - last.1);
                *last = (x, y);
                let Some(w) = self.wins.get_mut(&h) else { return };
                if w.floating {
                    let f = &mut w.frect;
                    let (nw, nh) = ((f.w + if right { dx } else { -dx }).max(160), (f.h + if bottom { dy } else { -dy }).max(100));
                    if !right {
                        f.x += f.w - nw;
                    }
                    if !bottom {
                        f.y += f.h - nh;
                    }
                    (f.w, f.h) = (nw, nh);
                } else {
                    let ws = w.ws;
                    self.spaces[ws].tree.drag_edge(h, dx, dy, right, bottom, gap);
                }
                self.arrange_now(now);
            }
            None => {
                if !self.cfg.tiling.focus_follows_mouse || now < self.mute_hover {
                    return;
                }
                let held = unsafe { (GetAsyncKeyState(VK_LBUTTON.0 as i32) | GetAsyncKeyState(VK_RBUTTON.0 as i32)) as u16 & 0x8000 != 0 };
                if held {
                    return;
                }
                let h = self.under(x, y);
                if h == self.hover {
                    return;
                }
                self.hover = h;
                // Do not steal the focus from a menu or dialog of the focused app.
                let front = unsafe { GetForegroundWindow() }.0 as isize;
                let menu = front != 0 && !self.wins.contains_key(&front) && pid_of(hw(front)) == self.wins.get(&self.focused).map_or(0, |w| w.pid);
                let ours = pid_of(hw(front)) == self.own;
                if h != 0 && h != self.focused && !menu && !ours && self.visible(self.wins[&h].ws) {
                    self.focus(h);
                }
            }
        }
    }

    pub fn drag_start(&mut self, b: Btn, x: i32, y: i32, now: f64) {
        let h = self.under(x, y);
        if h == 0 || self.wins[&h].native_full {
            return;
        }
        self.focus(h);
        let w = &self.wins[&h];
        let (ws, r, tiled) = (w.ws, w.cur, !w.floating);
        if self.spaces[ws].full.is_some() {
            self.spaces[ws].full = None;
        }
        if b == Btn::Left {
            raise(h);
            if tiled {
                self.spaces[ws].tree.remove(h);
                // The lifted tile shrinks a little so the layout below stays visible.
                if let Some(w) = self.wins.get_mut(&h) {
                    let k = 0.7;
                    let (nw, nh) = ((r.w as f32 * k) as i32, (r.h as f32 * k) as i32);
                    let n = Rect::new(x - ((x - r.x) as f32 * k) as i32, y - ((y - r.y) as f32 * k) as i32, nw, nh);
                    w.x.set(n.x as f32);
                    w.y.set(n.y as f32);
                    w.place(n);
                }
            }
            let c = self.wins[&h].cur;
            self.drag = Some(Drag::Move { h, dx: x - c.x, dy: y - c.y, tiled });
            self.arrange(now);
        } else {
            let (cx, cy) = r.center();
            self.drag = Some(Drag::Size { h, right: x >= cx, bottom: y >= cy, last: (x, y) });
        }
    }

    pub fn drag_end(&mut self, now: f64) {
        match self.drag.take() {
            Some(Drag::Move { h, tiled: true, .. }) if self.wins.contains_key(&h) => {
                self.drop_tile(h);
                self.arrange(now);
            }
            Some(Drag::Move { h, .. }) if self.wins.contains_key(&h) => {
                let (x, y) = cursor();
                let m = self.mon_at(x, y);
                let ws = self.wins[&h].ws;
                if ws != SCRATCH && self.spaces[ws].mon != m {
                    let to = self.mons[m].active;
                    self.wins.get_mut(&h).into_iter().for_each(|w| w.ws = to);
                    self.changed = true;
                }
            }
            _ => {}
        }
    }

    /// The biggest window of a workspace; its icon stands for the workspace.
    pub fn face(&self, ws: usize) -> Option<&Win> {
        self.wins.values().filter(|w| w.ws == ws).max_by_key(|w| (!w.minimized, w.cur.w as i64 * w.cur.h as i64, w.h))
    }

    pub fn reload(&mut self, cfg: Config, now: f64) {
        self.dock_space = cfg.dock.show && cfg.dock.keep_open;
        self.bar_visible = cfg.bar.show;
        self.cfg = cfg;
        self.wins.values_mut().for_each(|w| w.border = u32::MAX);
        self.arrange(now);
        self.changed = true;
    }
}

fn raise(h: isize) {
    unsafe {
        let _ = SetWindowPos(hw(h), Some(HWND_TOP), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
    }
}

impl Win {
    /// Windows adds invisible resize borders around most windows.
    fn measure(&mut self) {
        let r = window_rect(hw(self.h));
        let mut v = RECT::default();
        let ok = unsafe { DwmGetWindowAttribute(hw(self.h), DWMWA_EXTENDED_FRAME_BOUNDS, &mut v as *mut _ as _, size_of::<RECT>() as u32) }.is_ok();
        let v = rect(v);
        let m = [v.x - r.x, v.y - r.y, r.x + r.w - v.x - v.w, r.y + r.h - v.y - v.h];
        if ok && m.iter().all(|m| (0..40).contains(m)) {
            self.margins = m;
        }
    }
    fn visual(&self, r: Rect) -> Rect {
        let m = self.margins;
        Rect::new(r.x + m[0], r.y + m[1], r.w - m[0] - m[2], r.h - m[1] - m[3])
    }
    fn settled(&self, now: f64) -> bool {
        self.x.done(now) && self.y.done(now) && self.gw.done(now) && self.gh.done(now)
    }
    /// Where it should be in this frame. Both edges are rounded, so neighbours that
    /// move together keep the gap between them.
    fn at(&self, now: f64) -> Rect {
        let (x, y) = (self.x.get(now), self.y.get(now));
        let (l, t) = (x.round() as i32, y.round() as i32);
        Rect::new(l, t, (x + self.gw.get(now)).round() as i32 - l, (y + self.gh.get(now)).round() as i32 - t)
    }
    fn caught_up(&self, now: f64) -> bool {
        let r = window_rect(hw(self.h));
        let m = self.margins;
        now - self.asked > 60.0 || (r.w, r.h) == (self.cur.w + m[0] + m[2], self.cur.h + m[1] + m[3])
    }
    /// At once, ending any animation of its size.
    fn place(&mut self, r: Rect) {
        self.gw.set(r.w as f32);
        self.gh.set(r.h as f32);
        self.put(r);
    }
    fn put(&mut self, r: Rect) {
        let m = self.margins;
        let mut f = SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_ASYNCWINDOWPOS;
        if (r.w, r.h) == (self.cur.w, self.cur.h) {
            f |= SWP_NOSIZE | SWP_NOSENDCHANGING;
        }
        self.cur = r;
        unsafe {
            let _ = SetWindowPos(hw(self.h), None, r.x - m[0], r.y - m[1], r.w + m[0] + m[2], r.h + m[1] + m[3], f);
        }
    }
    fn go(&mut self, r: Rect, ms: f32, now: f64, smooth: bool) {
        if self.native_full || self.minimized {
            return;
        }
        // Consoles wrap their lines anew at every step, so they change size once.
        let smooth = smooth && ms > 0.0 && !self.parked && !["ConsoleWindowClass", "CASCADIA_HOSTING_WINDOW_CLASS"].contains(&self.class.as_str());
        self.parked = false;
        self.park_after = false;
        if smooth {
            if self.gw.done(now) && self.gh.done(now) {
                self.gw.set(self.cur.w as f32);
                self.gh.set(self.cur.h as f32);
            }
            self.gw.go_with(r.w as f32, ms, now, CALM);
            self.gh.go_with(r.h as f32, ms, now, CALM);
        } else if (r.w, r.h) != (self.cur.w, self.cur.h) || !self.gw.done(now) || !self.gh.done(now) {
            let at = Rect::new(self.cur.x, self.cur.y, r.w, r.h);
            self.place(at);
        }
        self.x.go_with(r.x as f32, ms, now, CALM);
        self.y.go_with(r.y as f32, ms, now, CALM);
    }
}
