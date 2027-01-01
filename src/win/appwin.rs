//! Normal windows for Isle's own apps: no title bar, dark glass, same drawing.
use super::events::{self, post, Btn, Ev};
use super::gfx::*;
use super::ui::Pics;
use super::util::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub struct AppWin {
    pub hwnd: HWND,
    pub g: Gfx,
    pub s: Surface,
    pub pics: Pics,
    pub scale: f32,
    pub w: i32,
    pub h: i32,
    wake: HANDLE,
}

pub const RELOAD: u32 = WM_APP + 1;

/// Height of the strip that moves the window; set by the app.
/// Left of this the strip belongs to the app (tabs).
pub static GRIP_FROM: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
static GRIP: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let id = h.0 as isize;
    let (x, y) = (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32);
    let btn = |b| {
        unsafe { SetCapture(h) };
        post(Ev::Mouse { h: id, down: Some(b), up: false, x, y })
    };
    match m {
        // The whole window is ours to draw.
        WM_NCCALCSIZE if w.0 != 0 => return LRESULT(0),
        WM_NCACTIVATE => return LRESULT(1),
        WM_NCPAINT | WM_ERASEBKGND => return LRESULT(1),
        WM_NCHITTEST => {
            let mut r = RECT::default();
            unsafe {
                let _ = GetWindowRect(h, &mut r);
            }
            let e = 6;
            let (l, r_, t, b) = (x < r.left + e, x >= r.right - e, y < r.top + e, y >= r.bottom - e);
            let code = match (l, r_, t, b) {
                (true, _, true, _) => HTTOPLEFT,
                (_, true, true, _) => HTTOPRIGHT,
                (true, _, _, true) => HTBOTTOMLEFT,
                (_, true, _, true) => HTBOTTOMRIGHT,
                (true, ..) => HTLEFT,
                (_, true, ..) => HTRIGHT,
                (_, _, true, _) => HTTOP,
                (_, _, _, true) => HTBOTTOM,
                _ if y < r.top + GRIP.load(std::sync::atomic::Ordering::Relaxed) && x >= r.left + GRIP_FROM.load(std::sync::atomic::Ordering::Relaxed) => HTCAPTION,
                _ => HTCLIENT,
            };
            return LRESULT(code as isize);
        }
        WM_MOUSEMOVE => {
            unsafe {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                let _ = TrackMouseEvent(&mut t);
            }
            post(Ev::Mouse { h: id, down: None, up: false, x, y })
        }
        WM_LBUTTONDOWN => btn(Btn::Left),
        WM_RBUTTONDOWN => btn(Btn::Right),
        WM_MBUTTONDOWN => btn(Btn::Middle),
        WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP => {
            unsafe {
                let _ = ReleaseCapture();
            }
            post(Ev::Mouse { h: id, down: None, up: true, x, y })
        }
        WM_MOUSELEAVE => post(Ev::Leave(id)),
        WM_MOUSEWHEEL => {
            let mut p = POINT { x, y };
            unsafe {
                let _ = ScreenToClient(h, &mut p);
            }
            post(Ev::Wheel { h: id, delta: (w.0 >> 16) as i16 as i32, x: p.x, y: p.y })
        }
        WM_KEYDOWN => post(Ev::Key { h: id, vk: w.0 as u16 }),
        WM_SYSKEYDOWN if w.0 as u16 != VK_F4.0 => {
            post(Ev::Key { h: id, vk: w.0 as u16 });
            return LRESULT(0);
        }
        WM_CHAR | WM_SYSCHAR => {
            // Characters outside the basic plane (emoji) come in two halves.
            thread_local!(static HIGH: std::cell::Cell<u16> = const { std::cell::Cell::new(0) });
            let u = w.0 as u16;
            if (0xD800..0xDC00).contains(&u) {
                HIGH.with(|h| h.set(u));
            } else {
                let hi = HIGH.with(|h| h.replace(0));
                let units: &[u16] = if (0xDC00..0xE000).contains(&u) { &[hi, u] } else { &[u] };
                if let Some(Ok(c)) = char::decode_utf16(units.iter().copied()).next() {
                    post(if m == WM_SYSCHAR { Ev::AltChar { h: id, c } } else { Ev::Char { h: id, c } });
                }
            }
            return LRESULT(0);
        }
        WM_SIZE => post(Ev::Resized(id)),
        WM_DPICHANGED => post(Ev::Resized(id)),
        WM_SETFOCUS => post(Ev::Focus(id)),
        WM_KILLFOCUS => post(Ev::Blur(id)),
        // Settings changed the config.
        RELOAD => post(Ev::Reload),
        WM_CLOSE => {
            post(Ev::CloseAsked(id));
            return LRESULT(0);
        }
        _ => {}
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

impl AppWin {
    pub fn new(class: PCWSTR, title: &str, w: i32, h: i32, grip: i32, glass: bool) -> Result<AppWin> {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let wake = events::wake_handle()?;
            let hi = GetModuleHandleW(None)?.into();
            RegisterClassExW(&WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: hi,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: class,
                ..Default::default()
            });
            let hwnd = CreateWindowExW(WS_EX_NOREDIRECTIONBITMAP, class, &HSTRING::from(title), WS_OVERLAPPEDWINDOW, CW_USEDEFAULT, CW_USEDEFAULT, w, h, None, None, Some(hi), None)?;
            let on = BOOL(1);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &on as *const _ as _, 4);
            let c = DWMWCP_ROUND;
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &c as *const _ as _, 4);
            let scale = GetDpiForWindow(hwnd) as f32 / 96.0;
            GRIP.store((grip as f32 * scale) as i32, std::sync::atomic::Ordering::Relaxed);
            let g = Gfx::new()?;
            let s = Surface::new(&g, hwnd, false, glass)?;
            // Applies the new frame before the window shows.
            let _ = SetWindowPos(hwnd, None, 0, 0, (w as f32 * scale) as i32, (h as f32 * scale) as i32, SWP_NOMOVE | SWP_NOZORDER | SWP_FRAMECHANGED | SWP_NOACTIVATE);
            let mut a = AppWin { hwnd, g, s, pics: Default::default(), scale, w, h, wake };
            a.measure();
            Ok(a)
        }
    }
    pub fn measure(&mut self) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
            self.scale = GetDpiForWindow(self.hwnd).max(48) as f32 / 96.0;
        }
        (self.w, self.h) = ((r.right - r.left).max(1), (r.bottom - r.top).max(1));
    }
    pub fn show(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }
    pub fn title(&self, t: &str) {
        unsafe {
            let _ = SetWindowTextW(self.hwnd, &HSTRING::from(t));
        }
    }
    /// Handles window messages, then sleeps until `next` unless there is work.
    pub fn pump(&self, next: f64) {
        unsafe {
            let now = now_ms();
            if next <= now {
                wait_frame();
            } else {
                MsgWaitForMultipleObjectsEx(Some(&[self.wake]), (next - now).clamp(1.0, 60_000.0) as u32, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            }
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
        }
    }
}

pub fn held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetKeyState(vk.0 as i32) < 0 }
}
