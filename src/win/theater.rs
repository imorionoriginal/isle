//! Motion without the programs. While something moves, this window lies over the
//! desktop and the compositor draws live pictures of all windows in it. The real
//! windows go to their new place once, underneath, each in its own time. So a heavy
//! program moves as smoothly as a light one, at the full rate of the display.
use super::util::*;
use super::wm::window_rect;
use crate::core::layout::Rect;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

struct Actor {
    h: isize,
    /// The compositor's handle for its live picture.
    picture: isize,
    last: Option<(Rect, u8)>,
    /// Not one of ours; it is shown where it is.
    still: bool,
}
#[derive(Default)]
pub struct Theater {
    hwnd: isize,
    actors: Vec<Actor>,
    on: bool,
    corner: (i32, i32),
    /// Not before this time after it did not work.
    retry: f64,
}

/// When the last frame was drawn. If Isle ever hangs, the stage must not stay.
static BEAT: AtomicU64 = AtomicU64::new(0);
fn watch(stage: isize) {
    std::thread::spawn(move || unsafe {
        while IsWindow(Some(hw(stage))).as_bool() {
            std::thread::sleep(std::time::Duration::from_millis(700));
            if IsWindowVisible(hw(stage)).as_bool() && now_ms() as u64 > BEAT.load(Relaxed) + 1500 {
                let _ = ShowWindowAsync(hw(stage), SW_HIDE);
            }
        }
    });
}

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_ERASEBKGND => LRESULT(1),
        WM_CLOSE => LRESULT(0),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

/// All top-level windows that can be seen, the highest first.
fn seen() -> Vec<isize> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let mut cloaked = 0u32;
        if IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && (DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut _ as _, 4).is_err() || cloaked == 0) {
            (*(l.0 as *mut Vec<isize>)).push(h.0 as isize);
        }
        BOOL(1)
    }
    let mut v: Vec<isize> = vec![];
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut v as *mut _ as isize));
    }
    v
}
/// A window without the invisible borders around it; its live picture has this size.
fn frame(h: isize) -> Rect {
    let mut r = RECT::default();
    let ok = unsafe { DwmGetWindowAttribute(hw(h), DWMWA_EXTENDED_FRAME_BOUNDS, &mut r as *mut _ as _, size_of::<RECT>() as u32) }.is_ok();
    if ok && r.right > r.left {
        Rect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
    } else {
        window_rect(hw(h))
    }
}

impl Theater {
    pub fn on(&self) -> bool {
        self.on
    }
    pub fn ready(&self) -> bool {
        !self.on && now_ms() >= self.retry
    }
    pub fn fail(&mut self, e: &Error) {
        log(format!("motion: {}", e.message()));
        self.close();
        self.retry = now_ms() + 10_000.0;
    }
    fn stage(&mut self) -> Result<HWND> {
        if self.hwnd == 0 {
            unsafe {
                let hi: HINSTANCE = GetModuleHandleW(None)?.into();
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: w!("IsleTheater"), ..Default::default() });
                // Clicks go through to the real windows. Browsers also see that it does not
                // hide them, and go on drawing.
                let ex = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOREDIRECTIONBITMAP;
                let h = CreateWindowExW(ex, w!("IsleTheater"), w!(""), WS_POPUP, 0, 0, 1, 1, None, None, Some(hi), None)?;
                SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
                self.hwnd = h.0 as isize;
                watch(self.hwnd);
            }
        }
        Ok(hw(self.hwnd))
    }

    /// Gets everything that is on the screen ready. Windows for which `ours` is true
    /// stay out of sight until `show`; the others stand still where they are.
    pub fn open(&mut self, ours: impl Fn(isize) -> bool) -> Result<()> {
        if self.on {
            return Ok(());
        }
        let stage = self.stage()?;
        unsafe {
            let all = Rect::new(GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN), GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            self.corner = (all.x, all.y);
            let list = seen();
            // Right below the bar, the dock and the panels.
            let shell = list.iter().rev().copied().find(|h| class_of(hw(*h)) == "IsleShell");
            SetWindowPos(stage, Some(shell.map_or(HWND_TOPMOST, hw)), all.x, all.y, all.w, all.h, SWP_NOACTIVATE)?;
            for h in list.into_iter().rev().filter(|h| *h != stage.0 as isize) {
                if ours(h) {
                    self.add(h);
                } else if class_of(hw(h)) != "IsleShell" {
                    let r = frame(h);
                    if r.w > 1 && r.h > 1 && r.x < all.x + all.w && r.y < all.y + all.h && r.x + r.w > all.x && r.y + r.h > all.y {
                        self.add(h);
                        if !self.drawn(h, r) {
                            self.drop(h);
                            continue;
                        }
                        self.actors.last_mut().into_iter().for_each(|a| a.still = true);
                        self.show(h, r, 1.0);
                    }
                }
            }
        }
        if self.actors.is_empty() {
            return Err(E_FAIL.into());
        }
        self.on = true;
        Ok(())
    }
    /// The first picture is complete: from now on it is what one sees.
    pub fn reveal(&self) {
        BEAT.store(now_ms() as u64, Relaxed);
        unsafe {
            let _ = ShowWindow(hw(self.hwnd), SW_SHOWNOACTIVATE);
            // Not before it is on the screen may the real windows leave.
            let _ = DwmFlush();
        }
    }
    /// Once per frame: a sign of life, and the windows that are not ours.
    pub fn beat(&mut self) {
        BEAT.store(now_ms() as u64, Relaxed);
        let still: Vec<isize> = self.actors.iter().filter(|a| a.still).map(|a| a.h).collect();
        for h in still {
            self.show(h, frame(h), 1.0);
        }
    }
    fn add(&mut self, h: isize) {
        if let Ok(picture) = unsafe { DwmRegisterThumbnail(hw(self.hwnd), hw(h)) } {
            self.actors.push(Actor { h, picture, last: None, still: false });
        }
    }
    /// Helper windows that never draw anything count as visible too. The compositor has
    /// no picture of them and hands out a grey card with an icon, of another size.
    fn drawn(&self, h: isize, r: Rect) -> bool {
        let size = self.actors.iter().find(|a| a.h == h).and_then(|a| unsafe { DwmQueryThumbnailSourceSize(a.picture) }.ok());
        size.is_some_and(|s| (s.cx - r.w).abs() <= 16 && (s.cy - r.h).abs() <= 16)
    }
    pub fn knows(&self, h: isize) -> bool {
        self.actors.iter().any(|a| a.h == h)
    }
    /// In front of all others, like a window that was just opened or raised.
    pub fn top(&mut self, h: isize) {
        if self.on {
            self.drop(h);
            self.add(h);
        }
    }
    pub fn drop(&mut self, h: isize) {
        if let Some(i) = self.actors.iter().position(|a| a.h == h) {
            let a = self.actors.remove(i);
            unsafe {
                let _ = DwmUnregisterThumbnail(a.picture);
            }
        }
    }
    /// Puts the picture of a window somewhere. An alpha of 0 hides it.
    pub fn show(&mut self, h: isize, r: Rect, alpha: f32) {
        let Some(a) = self.actors.iter_mut().find(|a| a.h == h) else { return };
        let now = (r, (alpha.clamp(0.0, 1.0) * 255.0) as u8);
        let (x, y) = (r.x - self.corner.0, r.y - self.corner.1);
        // While it is smaller than the program draws it, it shows a part; it is never squeezed.
        let size = unsafe { DwmQueryThumbnailSourceSize(a.picture) }.unwrap_or_default();
        let part = RECT { left: 0, top: 0, right: size.cx.min(r.w).max(1), bottom: size.cy.min(r.h).max(1) };
        if a.last == Some(now) && part.right == size.cx && part.bottom == size.cy {
            return;
        }
        a.last = Some(now);
        let p = DWM_THUMBNAIL_PROPERTIES {
            dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY | DWM_TNP_SOURCECLIENTAREAONLY,
            rcDestination: RECT { left: x, top: y, right: x + r.w, bottom: y + r.h },
            rcSource: part,
            opacity: now.1,
            fVisible: (now.1 > 0).into(),
            fSourceClientAreaOnly: false.into(),
        };
        unsafe {
            let _ = DwmUpdateThumbnailProperties(a.picture, &p);
        }
    }
    /// Gives the view back to the real windows.
    pub fn close(&mut self) {
        unsafe {
            if self.on {
                let _ = ShowWindow(hw(self.hwnd), SW_HIDE);
            }
            for a in self.actors.drain(..) {
                let _ = DwmUnregisterThumbnail(a.picture);
            }
        }
        self.on = false;
    }
}
impl Drop for Theater {
    fn drop(&mut self) {
        self.close();
        if self.hwnd != 0 {
            unsafe {
                let _ = DestroyWindow(hw(self.hwnd));
            }
        }
    }
}
