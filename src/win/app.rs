//! The main thread: takes events, drives the window manager and the shell.
use super::bar::{self, Bar};
use super::dock::{self, Dock, Item};
use super::events::{self, post, Btn, Ev};
use super::gfx::*;
use super::guard;
use super::launcher::Pick;
use super::overlay::{self, Mode, Overlay};
use super::services::*;
use super::ui::*;
use super::util::*;
use super::wm::Wm;
use crate::core::config::Config;
use crate::core::keys::{parse_action, Action};
use crate::core::theme;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const MAIN: PCWSTR = w!("IsleMain");
pub const ASSISTANT: PCWSTR = w!("IsleAssistant");

struct App {
    g: Gfx,
    cfg: Config,
    wm: Wm,
    svc: Services,
    st: St,
    bars: Vec<Bar>,
    dock: Dock,
    over: Overlay,
    /// A held click on the volume slider.
    slide: Option<R>,
    minute: u16,
    next_second: f64,
    /// The last click on a tray icon, to tell double clicks.
    tray_click: (f64, isize, u32),
    weather_at: f64,
    assistant: Slide,
    live: super::live::Live,
    quit: bool,
}

/// The Claude panel slides in from the left.
#[derive(Default)]
struct Slide {
    h: isize,
    open: bool,
    at: f64,
    waiting: bool,
}

extern "system" fn main_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    static CREATED: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    let created = *CREATED.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) });
    match m {
        WM_COPYDATA => {
            let c = unsafe { &*(l.0 as *const COPYDATASTRUCT) };
            if c.dwData == events::MARK && !c.lpData.is_null() && c.cbData < 4096 {
                let b = unsafe { std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize) };
                if let Some(a) = std::str::from_utf8(b).ok().and_then(parse_action) {
                    post(Ev::Do(a));
                    return LRESULT(1);
                }
            }
            return LRESULT(0);
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE if m == WM_DISPLAYCHANGE => post(Ev::Display),
        WM_ENDSESSION if w.0 != 0 => guard::show_taskbar(true),
        _ if m == created => post(Ev::Taskbar),
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

/// Sends an action to the running Isle. False when it is not running.
pub fn send(action: &str) -> bool {
    unsafe {
        let Ok(h) = FindWindowW(MAIN, None) else { return false };
        let c = COPYDATASTRUCT { dwData: events::MARK, cbData: action.len() as u32, lpData: action.as_ptr() as _ };
        SendMessageW(h, WM_COPYDATA, None, Some(LPARAM(&c as *const _ as isize))).0 == 1
    }
}

pub fn run() -> Result<()> {
    unsafe {
        CreateMutexW(None, false, w!("Local\\IsleDesktop"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if let Some(d) = Config::path().parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // Left over from a crash: put the windows back before measuring them.
    if let Ok(s) = std::fs::read_to_string(guard::state_file()) {
        guard::restore(&serde_json::from_str::<Vec<guard::Saved>>(&s).unwrap_or_default());
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    let (cfg, err) = Config::load(&Config::path());
    if let Some(e) = err {
        log(format!("config.toml is broken, using defaults: {e}"));
        // Saving later must not lose what was written by hand.
        let _ = std::fs::copy(Config::path(), Config::path().with_file_name("config.broken.toml"));
    }
    theme::apply(&cfg.theme);
    log("Isle starts");
    guard::save(&[]);
    spawn_self(&["guard", &std::process::id().to_string()]);
    unsafe {
        let hi = GetModuleHandleW(None)?.into();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: hi, lpszClassName: MAIN, ..Default::default() });
        // A real (hidden) window: broadcasts do not reach message-only windows.
        CreateWindowExW(WS_EX_TOOLWINDOW, MAIN, w!("Isle"), WS_POPUP, 0, 0, 0, 0, None, None, Some(hi), None)?;
    }
    register()?;
    let g = Gfx::new()?;
    let now = now_ms();
    let glass = cfg.look.glass;
    let dock = Dock::new(Layer::new(&g, false, glass)?, now);
    let over = Overlay::new(Layer::new(&g, true, glass)?);
    let wake = events::start()?;
    let svc = Services::start();
    svc.weather(&cfg.bar.city);
    let mut a = App {
        wm: Wm::new(cfg.clone()), g, svc, st: St::default(), bars: vec![], dock, over, slide: None, minute: 99, next_second: 0.0,
        tray_click: (0.0, 0, 0), weather_at: now, assistant: Slide::default(), live: Default::default(), quit: false, cfg,
    };
    a.bind();
    guard::show_taskbar(false);
    a.layout(now)?;
    a.wm.adopt(now);
    a.live_wall();
    if a.cfg.bar.tray {
        super::tray::start();
    }
    a.main_loop(wake);
    log("Isle ends");
    a.wm.release_all();
    if a.assistant.h != 0 {
        unsafe {
            let _ = PostMessageW(Some(hw(a.assistant.h)), WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
    Ok(())
}

impl App {
    fn bind(&mut self) {
        let b = self.cfg.binds();
        let usable = events::set_binds(b.iter().map(|b| (b.chord, b.action.clone())).collect());
        self.over.binds = b.into_iter().zip(usable).filter(|v| v.1).map(|v| v.0).collect();
    }

    /// Creates or moves the shell windows to fit the monitors.
    fn layout(&mut self, now: f64) -> Result<()> {
        self.bars.truncate(self.wm.mons.len());
        for i in 0..self.wm.mons.len() {
            if self.bars.len() <= i {
                self.bars.push(Bar::new(Layer::new(&self.g, false, self.cfg.look.glass)?, i, now));
            }
            let m = &self.wm.mons[i];
            self.bars[i].l.place(m.rect.x, m.rect.y, m.rect.w, (bar::HEIGHT * m.scale) as i32, m.scale);
        }
        let m = &self.wm.mons[0];
        let h = (dock::HEIGHT * m.scale) as i32;
        self.dock.l.place(m.rect.x, m.rect.y + m.rect.h - h, m.rect.w, h, m.scale);
        let m = &self.wm.mons[self.wm.mon];
        self.over.l.place(m.rect.x, m.rect.y, m.rect.w, m.rect.h, m.scale);
        self.wm.changed = true;
        Ok(())
    }

    fn main_loop(&mut self, wake: HANDLE) {
        let mut msg = MSG::default();
        // ISLE_STATS=1 writes how even the frames of each animation were.
        let stats = std::env::var_os("ISLE_STATS").is_some();
        let mut seen: Vec<(f64, f64)> = vec![];
        unsafe {
            let _ = SetPriorityClass(GetCurrentProcess(), ABOVE_NORMAL_PRIORITY_CLASS);
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        }
        while !self.quit {
            unsafe {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            while let Some(e) = events::next() {
                self.handle(e);
            }
            let now = frame_time();
            let begun = now_ms();
            let next = self.frame(now);
            if stats {
                if next <= now {
                    seen.push((now, now_ms() - begun));
                } else if !seen.is_empty() {
                    frame_stats(&seen);
                    seen.clear();
                }
            }
            unsafe {
                if next <= now {
                    wait_frame();
                } else {
                    let ms = (next - now).clamp(1.0, 60_000.0) as u32;
                    MsgWaitForMultipleObjectsEx(Some(&[wake]), ms, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
                }
            }
        }
    }

    /// One step of everything that moves. Returns when it wants to run again.
    fn frame(&mut self, now: f64) -> f64 {
        let mut next = self.clock(now);
        if let Some(t) = self.live.step(now) {
            next = next.min(t);
        }
        let mut busy = self.wm.tick(now);
        busy |= self.assistant_tick(now);
        if let Some(t) = self.wm.deadline() {
            next = next.min(t);
        }
        if std::mem::take(&mut self.wm.changed) {
            self.sync(now);
        }
        for b in &mut self.bars {
            let show = self.wm.bar_visible && !self.wm.covered(b.mon);
            b.l.show(show);
            if show && (b.l.dirty || now >= b.wake) {
                b.draw(&self.g, &self.st, &self.cfg, now);
                // Zones follow the picture, so a card that closed lets clicks through again.
                let inside = b.zones.iter().any(|z| z.has(b.l.mouse.0, b.l.mouse.1));
                if !inside && b.l.mouse.0 > -1e3 {
                    b.l.through(true);
                }
            }
            busy |= show && b.l.dirty;
            if show {
                next = next.min(b.wake);
            }
        }
        let show = self.cfg.dock.show && !self.wm.covered(0);
        self.dock.l.show(show);
        if show {
            if self.dock.l.dirty || now >= self.dock.wake {
                self.dock.draw(&self.g, &self.st, &self.cfg, now);
            }
            busy |= self.dock.l.dirty;
            next = next.min(self.dock.wake);
            if now < self.dock.start_deadline() {
                self.dock.l.dirty = true;
                next = next.min(self.dock.start_deadline());
                return if busy && self.bars.iter().any(|b| b.l.dirty) { now } else { next };
            }
        }
        if self.over.shown {
            if self.over.l.dirty || now >= self.over.wake {
                self.over.draw(&self.g, &self.st, &self.cfg, now);
            }
            busy |= self.over.l.dirty;
            next = next.min(self.over.wake);
        }
        if busy {
            now
        } else {
            next
        }
    }

    fn redraw(&mut self) {
        self.bars.iter_mut().for_each(|b| b.l.dirty = true);
        self.dock.l.dirty = true;
        self.over.l.dirty |= self.over.shown;
    }

    fn clock(&mut self, now: f64) -> f64 {
        if now < self.next_second {
            return self.next_second;
        }
        self.next_second = now + 1000.0;
        let covered = self.wm.mons.iter().all(|m| matches!(self.wm.spaces[m.active].full, Some((_, super::wm::Full::Screen))));
        self.live.tick(covered);
        let t = unsafe { GetLocalTime() };
        if t.wMinute != self.minute {
            self.minute = t.wMinute;
            const D: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
            const M: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
            let month = M[(t.wMonth as usize).clamp(1, 12) - 1];
            self.st.time = format!("{:02}:{:02}", t.wHour, t.wMinute);
            self.st.date = format!("{} {}", t.wDay, &month[..3]);
            self.st.date_long = format!("{}, {} {}", D[t.wDayOfWeek as usize % 7], t.wDay, month);
            self.st.hour = t.wHour as u32;
            self.redraw();
        }
        // Explorer brings its taskbar back now and then.
        guard::show_taskbar(false);
        let gone = self.st.tray.iter().any(|t| !unsafe { IsWindow(Some(hw(t.hwnd))) }.as_bool());
        if gone {
            post(Ev::Tray);
        }
        if now - self.weather_at > if self.st.weather.is_some() { 1_800_000.0 } else { 60_000.0 } {
            self.weather_at = now;
            self.svc.weather(&self.cfg.bar.city);
        }
        self.next_second
    }

    /// Copies what changed in the window manager into the bar and the dock.
    fn sync(&mut self, now: f64) {
        let key = |w: &super::wm::Win| own_app(&w.class).map(String::from).unwrap_or_else(|| w.path.clone());
        let faces: Vec<Option<(String, String)>> = (0..10).map(|i| self.wm.face(i).map(|w| (key(w), w.title.clone()))).collect();
        for (k, _) in faces.iter().flatten() {
            self.st.want_icon(&self.svc, k);
        }
        let focused = self.wm.wins.get(&self.wm.focused);
        let title = focused.map(|w| w.title.clone()).unwrap_or_default();
        for b in &mut self.bars {
            b.set_active(self.wm.mons.get(b.mon).map_or(0, |m| m.active), now);
            b.set_title(if b.mon == self.wm.mon { &title } else { "" }, now);
            if b.faces != faces {
                b.faces = faces.clone();
            }
            b.l.dirty = true;
        }
        let mut items: Vec<Item> = self.cfg.dock.pinned.iter().map(|p| Item { name: app_name(&self.st, p), key: resolve(p), windows: vec![], active: false, pinned: true }).collect();
        let mut wins: Vec<_> = self.wm.wins.values().collect();
        wins.sort_by_key(|w| w.h);
        // Known items keep their place, new ones are added at the end.
        for old in &self.dock.items {
            if !items.iter().any(|i| i.key == old.key) && wins.iter().any(|w| key(w).eq_ignore_ascii_case(&old.key)) {
                items.push(Item { windows: vec![], active: false, ..old.clone() });
            }
        }
        for w in wins {
            let k = key(w);
            let i = match items.iter().position(|i| i.key.eq_ignore_ascii_case(&k)) {
                Some(i) => i,
                None => {
                    let name = own_app(&w.class).map(|a| app_name(&self.st, a)).unwrap_or_else(|| file_name(&w.path));
                    items.push(Item { key: k, name, windows: vec![], active: false, pinned: false });
                    items.len() - 1
                }
            };
            items[i].windows.push(w.h);
            items[i].active |= w.h == self.wm.focused;
        }
        for i in &items {
            self.st.want_icon(&self.svc, &i.key);
        }
        let ws = self.wm.mons[0].active;
        let empty = !self.wm.wins.values().any(|w| w.ws == ws && !w.minimized);
        if self.dock.items != items || self.dock.empty_desk != empty {
            self.dock.items = items;
            self.dock.empty_desk = empty;
            self.dock.l.dirty = true;
        }
    }

    // ---- events ----

    fn handle(&mut self, e: Ev) {
        let now = now_ms();
        match e {
            Ev::Win(ev, h) => {
                if h == self.assistant.h && ev == EVENT_OBJECT_DESTROY {
                    self.assistant = Slide::default();
                    self.st.assistant = false;
                    self.redraw();
                    self.wm.focus_space(now);
                }
                if ev == EVENT_OBJECT_SHOW && self.assistant.waiting && class_of(hw(h)) == "IsleAssistant" {
                    self.assistant.waiting = false;
                    self.assistant.h = h;
                    self.assistant_show(true, now);
                }
                self.wm.on_event(ev, h, now)
            }
            Ev::Do(a) => self.act(a, now),
            Ev::SuperTap => self.toggle(Mode::Search, now),
            Ev::SuperDown(d) => {
                self.st.super_down = d.then_some(now);
                self.bars.iter_mut().for_each(|b| b.l.dirty = true);
            }
            Ev::MouseMoved => self.pointer(now),
            Ev::DragStart(b, x, y) => self.wm.drag_start(b, x, y, now),
            Ev::DragEnd => self.wm.drag_end(now),
            Ev::PickedColor(x, y) => {
                let c = unsafe {
                    use windows::Win32::Graphics::Gdi::*;
                    let dc = GetDC(None);
                    let c = GetPixel(dc, x, y).0;
                    ReleaseDC(None, dc);
                    c
                };
                let s = format!("#{:02X}{:02X}{:02X}", c & 255, c >> 8 & 255, c >> 16 & 255);
                copy_text(&s);
                self.bars.iter_mut().for_each(|b| {
                    b.set_title(&format!("{s} copied"), now);
                    b.flap(now);
                });
            }
            Ev::Mouse { h, down, up, x, y } => self.click(h, down, up, x, y, now),
            Ev::Leave(h) => {
                for l in self.bars.iter_mut().map(|b| &mut b.l).chain([&mut self.dock.l, &mut self.over.l]) {
                    if l.hwnd.0 as isize == h {
                        l.mouse = (-1e4, -1e4);
                        l.dirty = true;
                    }
                }
            }
            Ev::Wheel { h, delta, .. } => {
                let up = delta > 0;
                if self.over.l.hwnd.0 as isize == h {
                    self.key(if up { 0x26 } else { 0x28 }, now);
                } else if let Some(b) = self.bars.iter().find(|b| b.l.hwnd.0 as isize == h) {
                    match hit(&b.hits, b.l.mouse) {
                        Some(Hit::Status) => self.svc.sound(Cmd::VolumeBy(if up { 0.02 } else { -0.02 })),
                        Some(Hit::Workspace(_)) => self.act(Action::WorkspaceBy(if up { -1 } else { 1 }), now),
                        _ => {}
                    }
                }
            }
            Ev::Key { vk, .. } => self.key(vk, now),
            Ev::Char { c, .. } => {
                if self.over.mode == Some(Mode::Search) && !c.is_control() {
                    self.over.query.push(c);
                    self.over.sel = 0;
                    self.search();
                }
            }
            Ev::Blur(h) => {
                if h == self.over.l.hwnd.0 as isize {
                    self.over.close(now);
                }
            }
            Ev::Display => {
                self.wm.read_monitors();
                if let Err(e) = self.layout(now) {
                    log(format!("layout: {}", e.message()));
                }
                self.wm.arrange(now);
                self.live_wall();
            }
            Ev::Taskbar => {
                guard::show_taskbar(false);
                self.wm.arrange(now);
            }
            Ev::Reload => self.reload(now),
            Ev::Tray => {
                self.st.tray = super::tray::list();
                self.redraw();
            }
            Ev::Wall(path, px) => {
                // Only the newest choice counts.
                if path == self.cfg.wallpaper.current {
                    let screens: Vec<_> = self.wm.mons.iter().map(|m| m.rect).collect();
                    self.live.change(&self.g, &path, &px, self.cfg.wallpaper.live, &screens, now);
                }
            }
            // Only for the windows of the terminal and the settings.
            Ev::AltChar { .. } | Ev::Focus(_) | Ev::Resized(_) | Ev::CloseAsked(_) | Ev::Output | Ev::Title(..) | Ev::Clip(_) | Ev::Exited(_) => {}
            Ev::Service(u) => self.update(u, now),
        }
    }

    fn update(&mut self, u: Update, now: f64) {
        match u {
            Update::Status(s) => {
                let old = std::mem::replace(&mut self.st.status, s);
                let n = &self.st.status;
                if self.st.ready && (old.volume != n.volume || old.muted != n.muted) {
                    self.bars.iter_mut().for_each(|b| b.show_volume(now));
                }
                self.st.ready = true;
                self.redraw();
            }
            Update::Level(v) => {
                // One loudness value becomes seven bars that lag behind each other.
                for i in 0..7 {
                    let shape = 0.55 + 0.45 * ((now / (90.0 + i as f64 * 23.0) + i as f64 * 1.7).sin() as f32);
                    let want = if v < 0.005 { 0.0 } else { (v * 1.5).min(1.0) * shape };
                    self.st.level[i] += (want - self.st.level[i]) * 0.5;
                }
                self.bars.iter_mut().for_each(|b| b.l.dirty = true);
            }
            Update::Media(m) => {
                let new = m.as_ref().map(|m| (&m.title, &m.artist)) != self.st.media.as_ref().map(|m| (&m.title, &m.artist));
                self.st.media = m;
                if new {
                    self.st.lyrics.clear();
                    if let Some(m) = self.st.media.as_ref().filter(|m| self.cfg.bar.lyrics && !m.artist.is_empty()) {
                        self.svc.lyrics(m);
                    }
                }
                self.redraw();
            }
            Update::Art(a) => {
                self.st.art = a;
                self.st.art_serial += 1;
                for l in self.bars.iter_mut().map(|b| &mut b.l).chain([&mut self.over.l]) {
                    l.pics.drop_key("art");
                }
                self.redraw();
            }
            Update::Weather(w) => {
                self.st.weather = Some(w);
                self.redraw();
            }
            Update::Lyrics(t, l) => {
                if self.st.media.as_ref().is_some_and(|m| m.title == t) {
                    self.st.lyrics = l;
                    self.redraw();
                }
            }
            Update::Apps(a) => {
                self.st.apps = a;
                self.wm.changed = true;
            }
            Update::Icon(k, p) => {
                if self.over.walls.contains(&k) {
                    if let Some(p) = p {
                        self.over.thumbs.insert(k, p);
                    }
                } else {
                    self.st.icons.insert(k, p);
                }
                self.redraw();
            }
        }
    }

    /// The pointer moved anywhere on the screen.
    fn pointer(&mut self, now: f64) {
        let p = super::events::pointer();
        let p = POINT { x: p.0, y: p.1 };
        for b in &mut self.bars {
            let m = b.l.local(p.x, p.y);
            let inside = b.zones.iter().any(|z| z.has(m.0, m.1));
            b.l.through(!inside);
            if inside && b.l.mouse != m {
                b.l.mouse = m;
                b.l.dirty = true;
            }
        }
        let m = self.dock.l.local(p.x, p.y);
        let inside = self.dock.zones.iter().any(|z| z.has(m.0, m.1));
        self.dock.l.through(!inside);
        if inside && self.dock.l.mouse != m {
            self.dock.l.mouse = m;
            self.dock.l.dirty = true;
        }
        if self.over.mode.is_none() {
            self.wm.mouse_moved(now);
        }
    }

    fn click(&mut self, h: isize, down: Option<Btn>, up: bool, x: i32, y: i32, now: f64) {
        let layer = self.bars.iter_mut().map(|b| &mut b.l).chain([&mut self.dock.l, &mut self.over.l]).find(|l| l.hwnd.0 as isize == h);
        let Some(l) = layer else { return };
        l.mouse = (x as f32 / l.scale, y as f32 / l.scale);
        l.dirty = true;
        let m = l.mouse;
        if up {
            self.slide = None;
        }
        if let Some(t) = self.slide {
            self.svc.sound(Cmd::Volume(((m.0 - t.x) / t.w).clamp(0.0, 1.0)));
        }
        let Some(b) = down else { return };
        let over = h == self.over.l.hwnd.0 as isize;
        let hits = if over {
            &self.over.hits
        } else if h == self.dock.l.hwnd.0 as isize {
            &self.dock.hits
        } else {
            match self.bars.iter().find(|b| b.l.hwnd.0 as isize == h) {
                Some(b) => &b.hits,
                None => return,
            }
        };
        match hit(hits, m) {
            Some(t) => self.hit(t, b, h, now),
            None if over => self.over.close(now),
            None => {}
        }
    }

    fn hit(&mut self, t: Hit, b: Btn, h: isize, now: f64) {
        match t {
            Hit::Nothing => {}
            Hit::Workspace(i) if b == Btn::Left => {
                if let Some(bar) = self.bars.iter().find(|b| b.l.hwnd.0 as isize == h) {
                    self.wm.mon = bar.mon;
                }
                self.wm.switch(i, now)
            }
            Hit::Workspace(_) | Hit::Launcher => self.toggle(Mode::Search, now),
            Hit::Media(c) => self.svc.media(c),
            Hit::Lyrics => {
                self.cfg.bar.lyrics = !self.cfg.bar.lyrics;
                if let Some(m) = self.st.media.as_ref().filter(|_| self.cfg.bar.lyrics && self.st.lyrics.is_empty()) {
                    self.svc.lyrics(m);
                }
                self.store();
            }
            Hit::Weather => self.bars.iter_mut().filter(|b| b.l.hwnd.0 as isize == h).for_each(|b| b.toggle_weather()),
            Hit::Owl => {
                self.bars.iter_mut().for_each(|b| b.flap(now));
                self.act(Action::Assistant, now)
            }
            Hit::Status => self.toggle(Mode::Panel, now),
            Hit::Volume(r) => {
                self.slide = Some(r);
                let x = self.over.l.mouse.0;
                self.svc.sound(Cmd::Volume(((x - r.x) / r.w).clamp(0.0, 1.0)))
            }
            Hit::Mic => self.svc.sound(Cmd::Mic),
            Hit::App(i) => self.dock_click(i, b, now),
            Hit::KeepDock => {
                self.cfg.dock.keep_open = !self.cfg.dock.keep_open;
                self.store();
                self.wm.reload(self.cfg.clone(), now);
            }
            Hit::Row(i) => {
                self.over.sel = i;
                self.key(0x0D, now)
            }
            Hit::Open("session") => {
                self.over.open(Mode::Power, now);
            }
            Hit::Open(t) => {
                self.over.close(now);
                self.exec(t);
            }
            Hit::Dark => {
                let to = overlay::dark_mode() as u32;
                for k in ["AppsUseLightTheme", "SystemUsesLightTheme"] {
                    use windows::Win32::System::Registry::*;
                    unsafe {
                        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), &HSTRING::from(k), REG_DWORD.0, Some(&to as *const _ as _), 4);
                    }
                }
                unsafe {
                    SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").0 as isize)).ok();
                }
                self.over.l.dirty = true;
            }
            Hit::Tray => {
                self.over.close(now);
                let mon = self.wm.mon;
                self.bars.iter_mut().filter(|b| b.mon == mon || b.l.hwnd.0 as isize == h).for_each(|b| b.toggle_tray(now));
            }
            Hit::TrayIcon(w, id) => {
                self.bars.iter_mut().for_each(|b| b.close_tray());
                let last = std::mem::replace(&mut self.tray_click, (now, w, id));
                let twice = b == Btn::Left && last.1 == w && last.2 == id && now - last.0 < unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime() } as f64;
                match b {
                    Btn::Middle => {
                        if let Some(t) = self.st.tray.iter().find(|t| t.hwnd == w && t.uid == id) {
                            self.hit(Hit::TrayPin(t.exe.clone()), Btn::Left, h, now)
                        }
                    }
                    Btn::Right => super::tray::press(w, id, super::tray::Press::Right),
                    _ => super::tray::press(w, id, if twice { super::tray::Press::Double } else { super::tray::Press::Left }),
                }
            }
            Hit::TrayPin(exe) => {
                let p = &mut self.cfg.bar.tray_pinned;
                match p.iter().position(|x| *x == exe) {
                    Some(i) => drop(p.remove(i)),
                    None => p.push(exe),
                }
                self.store();
                self.redraw();
            }
            Hit::Notifications => {
                self.over.close(now);
                open("ms-actioncenter:", "");
            }
            Hit::Power(i) => self.power(overlay::POWER[i].2, now),
            Hit::Wall(i) => {
                if self.over.sel == i {
                    self.key(0x0D, now)
                } else {
                    self.over.sel = i;
                }
            }
            Hit::Close => self.over.close(now),
        }
    }

    fn dock_click(&mut self, i: usize, b: Btn, now: f64) {
        let Some(it) = self.dock.items.get(i).cloned() else { return };
        match b {
            Btn::Right => {
                let p = &mut self.cfg.dock.pinned;
                let was = p.iter().position(|p| resolve(p).eq_ignore_ascii_case(&it.key));
                match was {
                    Some(j) => {
                        p.remove(j);
                    }
                    None => p.push(it.key.clone()),
                }
                self.dock.note(if was.is_some() { "Unpinned" } else { "Pinned" }, now);
                self.store();
                self.wm.changed = true;
            }
            Btn::Left if !it.windows.is_empty() => {
                // Each click goes on to the next window of the app.
                let at = it.windows.iter().position(|h| *h == self.wm.focused);
                let h = it.windows[at.map_or(0, |a| (a + 1) % it.windows.len())];
                self.wm.reveal(h, now);
            }
            _ => {
                self.dock.launched(&it.key, now);
                self.exec(&it.key);
            }
        }
    }

    fn act(&mut self, a: Action, now: f64) {
        if self.over.mode.is_some() && !matches!(a, Action::Launcher | Action::Panel | Action::Session | Action::Cheatsheet | Action::Wallpaper | Action::Media(_)) {
            self.over.close(now);
        }
        if self.wm.act(&a, now) {
            return;
        }
        match a {
            Action::Launcher => self.toggle(Mode::Search, now),
            Action::Panel => self.toggle(Mode::Panel, now),
            Action::Session => self.toggle(Mode::Power, now),
            Action::Cheatsheet => self.toggle(Mode::Keys, now),
            Action::Wallpaper => self.toggle(Mode::Wall, now),
            Action::RandomWallpaper => {
                self.list_walls();
                let n = self.over.walls.len();
                if n > 1 {
                    let old = self.over.walls.iter().position(|w| *w == self.cfg.wallpaper.current).unwrap_or(0);
                    let i = (old + 1 + (now as usize * 7919) % (n - 1)) % n;
                    self.set_wall(i);
                }
            }
            Action::BarToggle => {
                self.wm.bar_visible = !self.wm.bar_visible;
                self.redraw();
                self.wm.arrange(now);
            }
            Action::PickColor => events::pick_color(),
            Action::Assistant => self.assistant_toggle(now),
            Action::Media(c) => self.svc.media(c),
            Action::Lock => self.power("lock", now),
            Action::Sleep => self.power("sleep", now),
            Action::Reload => self.reload(now),
            Action::Quit => self.quit = true,
            Action::Pause => {
                events::set_paused(!events::paused());
                self.redraw();
            }
            Action::Exec(c) => self.exec(&c),
            Action::Theme(n) => self.theme(&n, now),
            _ => {}
        }
    }

    fn theme(&mut self, name: &str, now: f64) {
        let Some(t) = theme::all(&Config::themes()).into_iter().find(|t| t.name.to_lowercase() == name.trim().to_lowercase()) else {
            return self.bars.iter_mut().for_each(|b| b.set_title(&format!("There is no theme \"{name}\""), now));
        };
        self.cfg.theme = t;
        self.store();
        self.reload(now);
        tell_windows(&[w!("IsleTerminal"), ASSISTANT, w!("IsleSettings")]);
    }

    fn exec(&mut self, c: &str) {
        let apps = &self.cfg.apps;
        let target = match c {
            "app:files" => apps.files.clone(),
            "app:browser" => apps.browser.clone(),
            "app:code" => apps.code.clone(),
            "app:editor" => apps.editor.clone(),
            c => c.to_string(),
        };
        match target.as_str() {
            "isle:terminal" => return launch_self(&["terminal"]),
            "isle:settings" => return launch_self(&["settings"]),
            "https:" => {
                // The default browser, whatever it is.
                launch("https://www.google.com", "");
                return;
            }
            _ => {}
        }
        // Paths with spaces come whole; anything else is "program arguments".
        if target.starts_with("shell:") || target.starts_with("ms-") || std::path::Path::new(&target).exists() || !target.contains(' ') {
            launch(&target, "");
        } else {
            let (p, a) = match target.strip_prefix('"').and_then(|t| t.split_once('"')) {
                Some((p, a)) => (p, a.trim()),
                None => target.split_once(' ').unwrap_or((&target, "")),
            };
            launch(p, a);
        }
    }

    fn power(&mut self, what: &str, now: f64) {
        self.over.close(now);
        unsafe {
            match what {
                "lock" => {
                    let _ = windows::Win32::System::Shutdown::LockWorkStation();
                }
                "sleep" => {
                    std::thread::spawn(|| windows::Win32::System::Power::SetSuspendState(false, false, false));
                }
                "quit" => self.quit = true,
                "logout" => drop(open("shutdown.exe", "/l")),
                "restart" => drop(open("shutdown.exe", "/r /t 0")),
                _ => drop(open("shutdown.exe", "/s /t 0")),
            }
        }
    }

    // ---- overlays ----

    fn toggle(&mut self, m: Mode, now: f64) {
        if self.over.mode == Some(m) {
            self.over.close(now);
            return self.wm.focus_space(now);
        }
        let mon = &self.wm.mons[self.wm.mon];
        self.over.l.place(mon.rect.x, mon.rect.y, mon.rect.w, mon.rect.h, mon.scale);
        if m == Mode::Wall {
            self.list_walls();
            self.over.sel = self.over.walls.iter().position(|w| *w == self.cfg.wallpaper.current).unwrap_or(0);
        }
        self.over.open(m, now);
        if m == Mode::Search {
            self.search();
        }
    }

    fn search(&mut self) {
        let mut open: Vec<_> = self.wm.wins.values().collect();
        open.sort_by_key(|w| (w.ws, w.h));
        let wins: Vec<(isize, String, String)> = open.into_iter().map(|w| (w.h, w.title.clone(), own_app(&w.class).map(String::from).unwrap_or_else(|| w.path.clone()))).collect();
        self.over.search(&self.st, &wins);
        for i in 0..self.over.rows.len() {
            let k = self.over.rows[i].icon.clone();
            if !k.starts_with("isle-icon:") {
                self.st.want_icon(&self.svc, &k);
            }
        }
    }

    fn key(&mut self, vk: u16, now: f64) {
        let Some(mode) = self.over.mode else { return };
        let o = &mut self.over;
        o.l.dirty = true;
        let n = match mode {
            Mode::Search => o.rows.len(),
            Mode::Power => overlay::POWER.len(),
            Mode::Wall => o.walls.len(),
            _ => 0,
        };
        match vk {
            0x1B => {
                o.close(now);
                self.wm.focus_space(now);
            }
            0x26 | 0x25 if n > 0 => o.sel = (o.sel + n - 1) % n,
            0x28 | 0x27 | 0x09 if n > 0 => o.sel = (o.sel + 1) % n,
            0x08 if mode == Mode::Search => {
                let word = unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x11) } < 0;
                if word {
                    let t = o.query.trim_end();
                    let cut = t.rfind(' ').map_or(0, |i| i + 1);
                    o.query.truncate(cut);
                } else {
                    o.query.pop();
                }
                o.sel = 0;
                self.search();
            }
            0x0D => match mode {
                Mode::Search => {
                    let Some(p) = o.rows.get(o.sel).map(|r| r.pick.clone()) else { return };
                    o.close(now);
                    match p {
                        Pick::App(id) => {
                            self.dock.launched(&id, now);
                            self.exec(&id)
                        }
                        Pick::Window(h) => self.wm.reveal(h, now),
                        Pick::Copy(s) => {
                            copy_text(&s);
                            self.wm.focus_space(now);
                        }
                        Pick::Web(q) => launch(&format!("https://www.google.com/search?q={}", crate::core::lyrics::urlencode(&q)), ""),
                        Pick::Run(c) => self.exec(&c),
                    }
                }
                Mode::Power => {
                    let what = overlay::POWER[o.sel].2;
                    self.power(what, now)
                }
                Mode::Wall => {
                    let i = o.sel;
                    self.set_wall(i);
                    self.over.close(now);
                    self.wm.focus_space(now);
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn list_walls(&mut self) {
        let dirs = if self.cfg.wallpaper.folder.is_empty() {
            let near = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("wallpapers")));
            let pics = std::path::PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Pictures");
            let mut v: Vec<_> = near.into_iter().collect();
            v.push(pics.join("Wallpapers"));
            v.push("C:\\Windows\\Web\\Wallpaper".into());
            v
        } else {
            vec![self.cfg.wallpaper.folder.clone().into()]
        };
        let mut found = vec![];
        for d in dirs {
            let mut stack = vec![(d, 0)];
            while let Some((d, depth)) = stack.pop() {
                for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
                    let p = e.path();
                    if p.is_dir() && depth < 2 {
                        stack.push((p, depth + 1));
                    } else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["jpg", "jpeg", "png", "bmp", "webp"].contains(&e.to_lowercase().as_str())) {
                        found.push(p.to_string_lossy().into_owned());
                    }
                }
            }
            if !found.is_empty() {
                break;
            }
        }
        found.sort();
        found.truncate(200);
        for p in &found {
            if !self.over.thumbs.contains_key(p) {
                let p = p.clone();
                self.svc.thumb(p);
            }
        }
        self.over.walls = found;
    }
    fn set_wall(&mut self, i: usize) {
        let Some(p) = self.over.walls.get(i).cloned() else { return };
        self.cfg.wallpaper.current = p.clone();
        self.store();
        std::thread::spawn(move || {
            unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            }
            match load_image(&p, 3840) {
                Some(px) => post(Ev::Wall(p, px)),
                None => log(format!("wallpaper {p} cannot be read")),
            }
        });
    }
    fn live_wall(&mut self) {
        let screens: Vec<_> = self.wm.mons.iter().map(|m| m.rect).collect();
        self.live.show(&self.g, &self.cfg.wallpaper.current, self.cfg.wallpaper.live, &screens);
    }

    // ---- Claude panel ----

    fn assistant_toggle(&mut self, now: f64) {
        if self.assistant.h != 0 && !unsafe { IsWindow(Some(hw(self.assistant.h))) }.as_bool() {
            self.assistant = Slide::default();
        }
        if self.assistant.h == 0 {
            if !self.assistant.waiting {
                self.assistant.waiting = true;
                let c = self.cfg.apps.assistant.clone();
                launch_self(&["terminal", "--panel", "-e", &c]);
            }
            return;
        }
        self.assistant_show(!self.assistant.open, now);
    }
    fn assistant_show(&mut self, open: bool, now: f64) {
        self.assistant.open = open;
        self.assistant.at = now;
        self.st.assistant = open;
        self.redraw();
        if open {
            // The window manager would otherwise look for the pointer below the panel.
            self.assistant_tick(now);
            events::claim_input();
            unsafe {
                let _ = ShowWindow(hw(self.assistant.h), SW_SHOWNA);
                let _ = SetForegroundWindow(hw(self.assistant.h));
            }
        } else {
            self.wm.focus_space(now);
        }
    }
    fn assistant_tick(&mut self, now: f64) -> bool {
        let s = &self.assistant;
        if s.h == 0 || s.at == 0.0 {
            return false;
        }
        let ms = if !self.cfg.look.animations { 1.0 } else if s.open { 400.0 } else { 250.0 } / self.cfg.look.speed as f64;
        let t = ((now - s.at) / ms).clamp(0.0, 1.0) as f32;
        let p = if s.open { crate::core::anim::CALM.at(t) } else { 1.0 - crate::core::anim::EXIT.at(t) };
        let m = &self.wm.mons[self.wm.mon];
        let k = m.scale;
        let (w, h) = ((m.rect.w as f32 * 0.4) as i32, m.rect.h - (60.0 * k) as i32);
        let x = m.rect.x + (10.0 * k) as i32;
        let hidden = m.rect.x - w - 20;
        unsafe {
            let _ = SetWindowPos(hw(s.h), Some(HWND_TOPMOST), lerp(hidden as f32, x as f32, p) as i32, m.rect.y + (50.0 * k) as i32, w, h, SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            if t >= 1.0 && !s.open {
                let _ = ShowWindowAsync(hw(s.h), SW_HIDE);
            }
        }
        if t >= 1.0 {
            self.assistant.at = 0.0;
        }
        t < 1.0
    }

    // ---- settings ----

    fn store(&mut self) {
        if let Err(e) = self.cfg.save(&Config::path()) {
            log(format!("could not save settings: {e}"));
        }
        self.redraw();
    }
    fn reload(&mut self, now: f64) {
        let (c, err) = Config::load(&Config::path());
        if let Some(e) = err {
            // Keep what works.
            log(format!("config.toml: {e}"));
            self.bars.iter_mut().for_each(|b| b.set_title(&format!("config.toml: {e}"), now));
            return;
        }
        if c.bar.city != self.cfg.bar.city {
            self.svc.weather(&c.bar.city);
        }
        let wall = c.wallpaper != self.cfg.wallpaper;
        self.cfg = c.clone();
        theme::apply(&c.theme);
        if wall {
            self.live_wall();
        }
        self.bind();
        self.wm.reload(c, now);
        self.redraw();
    }
}

fn frame_stats(v: &[(f64, f64)]) {
    if v.len() < 6 {
        return;
    }
    let mut gaps: Vec<f64> = v.windows(2).map(|w| w[1].0 - w[0].0).collect();
    gaps.sort_by(f64::total_cmp);
    let mut work: Vec<f64> = v.iter().map(|w| w.1).collect();
    work.sort_by(f64::total_cmp);
    let mid = gaps[gaps.len() / 2];
    let late = gaps.iter().filter(|g| **g > mid * 1.6).count();
    log(format!("animation: {} frames, {:.1} ms apart, longest {:.1}, {} late; work {:.1} ms, longest {:.1}", v.len(), mid, gaps[gaps.len() - 1], late, work[work.len() / 2], work[work.len() - 1]));
}

fn own_app(class: &str) -> Option<&'static str> {
    match class {
        "IsleTerminal" => Some("isle:terminal"),
        "IsleSettings" => Some("isle:settings"),
        _ => None,
    }
}
fn file_name(p: &str) -> String {
    let n = p.rsplit('\\').next().unwrap_or(p);
    let n = n.strip_suffix(".exe").or_else(|| n.strip_suffix(".EXE")).unwrap_or(n);
    let mut c = n.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
fn app_name(st: &St, id: &str) -> String {
    match id {
        "isle:terminal" => "Terminal".into(),
        "isle:settings" => "Settings".into(),
        _ => st.apps.iter().find(|a| a.id == id).map(|a| a.name.clone()).unwrap_or_else(|| file_name(id)),
    }
}
/// Full path of a program that was pinned by its bare name.
fn resolve(p: &str) -> String {
    if p.eq_ignore_ascii_case("explorer.exe") {
        return format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()));
    }
    p.into()
}
