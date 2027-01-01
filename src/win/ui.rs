//! Shared by all shell windows: the state they show, animated values, windows.
use super::events::{post, Btn, Ev};
use super::gfx::*;
use super::services::*;
use super::util::*;
use crate::core::anim::*;
use crate::core::lyrics::Line;
use crate::core::weather::Weather;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Animated values by name. Ask for a value and its target every frame.
pub struct Ani {
    map: HashMap<String, Glide>,
    pub now: f64,
    pub busy: bool,
    pub speed: f32,
    pub on: bool,
}
impl Default for Ani {
    fn default() -> Self {
        Ani { map: HashMap::new(), now: 0.0, busy: false, speed: 1.0, on: true }
    }
}
impl Ani {
    pub fn begin(&mut self, now: f64) {
        self.now = now;
        self.busy = false;
        if self.map.len() > 800 {
            self.map.retain(|_, g| !g.done(now));
        }
    }
    pub fn to(&mut self, key: impl Into<String>, target: f32, ms: f32) -> f32 {
        self.from(key, target, target, ms, CALM)
    }
    /// `first` is the value on the very first frame.
    pub fn from(&mut self, key: impl Into<String>, first: f32, target: f32, ms: f32, c: Curve) -> f32 {
        let g = self.map.entry(key.into()).or_insert_with(|| Glide::new(first));
        g.go_with(target, if self.on { ms / self.speed } else { 0.0 }, self.now, c);
        self.busy |= !g.done(self.now);
        g.get(self.now)
    }
    /// A short event: 0 to 1 since `start`, and 1 when over.
    pub fn since(&mut self, start: f64, ms: f32) -> f32 {
        let t = ((self.now - start) as f32 / ms).clamp(0.0, 1.0);
        self.busy |= t < 1.0;
        t
    }
    /// The current value without changing its target.
    pub fn to_last(&mut self, key: &str) -> f32 {
        self.map.get(key).map_or(0.0, |g| {
            self.busy |= !g.done(self.now);
            g.get(self.now)
        })
    }
    pub fn forget(&mut self, prefix: &str) {
        self.map.retain(|k, _| !k.starts_with(prefix));
    }
}

/// Everything the shell shows.
#[derive(Default)]
pub struct St {
    pub status: Status,
    pub ready: bool,
    pub level: [f32; 7],
    pub media: Option<Media>,
    pub weather: Option<Weather>,
    pub lyrics: Vec<Line>,
    pub apps: Vec<AppItem>,
    pub time: String,
    pub date: String,
    pub date_long: String,
    pub hour: u32,
    pub super_down: Option<f64>,
    pub assistant: bool,
    pub icons: HashMap<String, Option<Pixels>>,
    pub art: Option<Pixels>,
    pub art_serial: u32,
    pub tray: Vec<super::tray::Item>,
}
impl St {
    pub fn position(&self) -> u64 {
        self.media.as_ref().map_or(0, |m| (m.pos_ms + if m.playing { now_ms() - m.at } else { 0.0 }).max(0.0) as u64)
    }
    /// Icon pixels, asking for them the first time.
    pub fn want_icon(&mut self, s: &Services, key: &str) {
        if !key.is_empty() && !key.starts_with("isle:") && !self.icons.contains_key(key) {
            self.icons.insert(key.into(), None);
            s.icon(key);
        }
    }
}

/// Bitmaps belong to one drawing device, so each window keeps its own.
#[derive(Default)]
pub struct Pics(HashMap<String, ID2D1Bitmap1>);
impl Pics {
    pub fn get(&mut self, cv: &Cv, key: &str, px: Option<&Pixels>) -> Option<ID2D1Bitmap1> {
        if let Some(b) = self.0.get(key) {
            return Some(b.clone());
        }
        let p = px?;
        let b = cv.upload(&p.px, p.w, p.h).ok()?;
        if self.0.len() > 300 {
            self.0.clear();
        }
        self.0.insert(key.into(), b.clone());
        Some(b)
    }
    pub fn drop_key(&mut self, prefix: &str) {
        self.0.retain(|k, _| !k.starts_with(prefix));
    }
}

/// Draws the icon of an app: Isle's own, a real one, or a letter while loading.
pub fn app_icon(cv: &Cv, pics: &mut Pics, st: &St, key: &str, name: &str, q: R, a: f32) {
    if let Some(own) = key.strip_prefix("isle:") {
        cv.fill(q, q.w * 0.26, crate::core::theme::mix(back(), accent(), 0.12), a);
        cv.stroke(q, q.w * 0.26, accent(), 0.55 * a);
        let i = if own == "terminal" { "terminal" } else { "tune" };
        return cv.icon(i, q.x + q.w / 2.0, q.y + q.h / 2.0, q.w * 0.6, false, light(), a);
    }
    match pics.get(cv, key, st.icons.get(key).and_then(|p| p.as_ref())) {
        Some(b) => cv.bitmap(&b, q, a),
        None => {
            cv.fill(q, q.w * 0.26, fg(), 0.12 * a);
            let c: String = name.chars().next().unwrap_or('?').to_uppercase().collect();
            cv.text(&c, q.x + q.w / 2.0, q.y + q.h / 2.0, q.w * 0.5, 600, fg(), 0.8 * a, Align::Center, 100.0);
        }
    }
}

// ---- windows ----

pub const CLASS: PCWSTR = w!("IsleShell");

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let id = h.0 as isize;
    let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    match m {
        WM_MOUSEMOVE => {
            unsafe {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
            }
            post(Ev::Mouse { h: id, down: None, up: false, x, y })
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            unsafe { SetCapture(h) };
            post(Ev::Mouse { h: id, down: Some(Btn::Left), up: false, x, y })
        }
        WM_RBUTTONDOWN => post(Ev::Mouse { h: id, down: Some(Btn::Right), up: false, x, y }),
        WM_MBUTTONDOWN => post(Ev::Mouse { h: id, down: Some(Btn::Middle), up: false, x, y }),
        WM_LBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            post(Ev::Mouse { h: id, down: None, up: true, x, y })
        }
        WM_MOUSELEAVE => post(Ev::Leave(id)),
        WM_MOUSEWHEEL => {
            let mut p = POINT { x, y };
            unsafe {
                let _ = windows::Win32::Graphics::Gdi::ScreenToClient(h, &mut p);
            }
            post(Ev::Wheel { h: id, delta: (w.0 >> 16) as i16 as i32, x: p.x, y: p.y })
        }
        WM_KEYDOWN => post(Ev::Key { h: id, vk: w.0 as u16 }),
        WM_CHAR => {
            if let Some(c) = char::from_u32(w.0 as u32) {
                post(Ev::Char { h: id, c })
            }
        }
        WM_KILLFOCUS => post(Ev::Blur(id)),
        WM_DISPLAYCHANGE | WM_DPICHANGED => post(Ev::Display),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEACTIVATE => {
            let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
            if ex & WS_EX_NOACTIVATE.0 != 0 {
                return LRESULT(MA_NOACTIVATE as isize);
            }
        }
        WM_CLOSE => return LRESULT(0),
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub fn register() -> Result<()> {
    unsafe {
        let c = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(proc),
            hInstance: GetModuleHandleW(None)?.into(),
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassExW(&c);
    }
    Ok(())
}

/// A window of the shell plus its picture.
pub struct Layer {
    pub hwnd: HWND,
    /// Taken out while drawing.
    pub s: Option<Surface>,
    pub scale: f32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    through: bool,
    pub mouse: (f32, f32),
    pub pics: Pics,
    pub dirty: bool,
}

impl Layer {
    pub fn new(g: &Gfx, focusable: bool, glass: bool) -> Result<Layer> {
        unsafe {
            let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_LAYERED | if focusable { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE | WS_EX_TRANSPARENT };
            let hwnd = CreateWindowExW(ex, CLASS, w!("Isle"), WS_POPUP, 0, 0, 1, 1, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
            SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
            let s = Surface::new(g, hwnd, true, glass)?;
            Ok(Layer { hwnd, s: Some(s), scale: 1.0, x: 0, y: 0, w: 1, h: 1, through: !focusable, mouse: (-1e4, -1e4), pics: Default::default(), dirty: true })
        }
    }
    pub fn place(&mut self, x: i32, y: i32, w: i32, h: i32, scale: f32) {
        self.scale = scale;
        if let Some(s) = &mut self.s {
            s.scale = scale;
        }
        (self.x, self.y, self.w, self.h) = (x, y, w, h);
        unsafe {
            let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE);
        }
        self.dirty = true;
    }
    pub fn show(&self, on: bool) {
        unsafe {
            if IsWindowVisible(self.hwnd).as_bool() != on {
                let _ = ShowWindow(self.hwnd, if on { SW_SHOWNOACTIVATE } else { SW_HIDE });
            }
        }
    }
    /// Lets clicks fall through where nothing is drawn.
    pub fn through(&mut self, on: bool) {
        if self.through != on {
            self.through = on;
            unsafe {
                let e = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
                let t = WS_EX_TRANSPARENT.0 as isize;
                SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { e | t } else { e & !t });
            }
            if on {
                self.mouse = (-1e4, -1e4);
                self.dirty = true;
            }
        }
    }
    pub fn local(&self, x: i32, y: i32) -> (f32, f32) {
        ((x - self.x) as f32 / self.scale, (y - self.y) as f32 / self.scale)
    }
    pub fn size(&self) -> (f32, f32) {
        (self.w as f32 / self.scale, self.h as f32 / self.scale)
    }
}
impl Drop for Layer {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

/// What a click does. Filled in while drawing, so it always matches the picture.
#[derive(Clone, Debug, PartialEq)]
pub enum Hit {
    Nothing,
    Workspace(usize),
    Media(&'static str),
    Lyrics,
    Weather,
    Owl,
    Status,
    Volume(R),
    Mic,
    App(usize),
    KeepDock,
    Launcher,
    Row(usize),
    Open(&'static str),
    Dark,
    Tray,
    /// Window and number of the icon.
    TrayIcon(isize, u32),
    TrayPin(String),
    Notifications,
    Power(usize),
    Wall(usize),
    Close,
}
pub type Hits = Vec<(R, Hit)>;
pub fn hit(h: &Hits, m: (f32, f32)) -> Option<Hit> {
    h.iter().rev().find(|v| v.0.has(m.0, m.1)).map(|v| v.1.clone())
}
