//! Live wallpaper: a silent, looping video right above the desktop. A picture with
//! a video of the same name beside it (rain.jpg + rain.mp4) is a live one.
use super::gfx::{picture_brush, Gfx, Pixels};
use super::util::*;
use crate::core::layout::Rect;
use std::path::Path;
use windows::core::*;
use windows::Foundation::{Size, Uri};
use windows::Media::Core::MediaSource;
use windows::Media::Playback::{MediaPlayer, MediaPlayerSurface};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::*;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{CompositionStretch, ContainerVisual};
use windows_numerics::{Vector2, Vector3};

const FADE: f64 = 1100.0;

#[derive(Default)]
pub struct Live {
    file: String,
    failed: String,
    player: Option<(MediaPlayer, MediaPlayerSurface)>,
    screens: Vec<Screen>,
    paused: bool,
    silent: u8,
    /// The previous wallpaper, until the new one covers it.
    old: Vec<Screen>,
    old_player: Option<(MediaPlayer, MediaPlayerSurface)>,
    /// When the new picture becomes the one of Windows, and when ours may go.
    settle: Option<(f64, String)>,
    leave: Option<f64>,
}
struct Screen {
    hwnd: HWND,
    _target: DesktopWindowTarget,
    _v: ContainerVisual,
}
impl Drop for Screen {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_CLOSE => LRESULT(0),
        _ => unsafe { DefWindowProcW(h, m, w, l) },
    }
}

/// Windows tells every program about it, which can take a while.
fn set_system(p: String) {
    std::thread::spawn(move || {
        let w = HSTRING::from(p.as_str());
        if unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w.as_ptr() as _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE) }.is_err() {
            log(format!("wallpaper {p} was refused"));
        }
    });
}

/// The video that belongs to a picture.
pub fn video_of(picture: &str) -> Option<String> {
    let p = Path::new(picture).with_extension("mp4");
    p.is_file().then(|| p.to_string_lossy().into_owned())
}

impl Live {
    /// Shows the video of `picture` on all screens, or nothing when it has none.
    pub fn show(&mut self, g: &Gfx, picture: &str, on: bool, screens: &[Rect]) {
        let file = if on { video_of(picture).unwrap_or_default() } else { String::new() };
        if file == self.failed && !file.is_empty() {
            return;
        }
        self.stop();
        if file.is_empty() {
            return;
        }
        if let Err(e) = self.start(g, &file, screens, None) {
            // The still picture stays.
            log(format!("live wallpaper {file}: {}", e.message()));
            self.stop();
            self.failed = file;
        }
    }
    /// Fades to another wallpaper. The compositor runs the animation, so it stays even
    /// while everything else is busy.
    pub fn change(&mut self, g: &Gfx, picture: &str, px: &Pixels, on: bool, screens: &[Rect], now: f64) {
        if let Some((_, p)) = self.settle.take() {
            set_system(p);
        }
        self.old = std::mem::take(&mut self.screens);
        self.old_player = self.player.take();
        self.leave = None;
        self.file.clear();
        let video = if on { video_of(picture).unwrap_or_default() } else { String::new() };
        let mut r = self.start(g, &video, screens, Some(px));
        if r.is_err() && !video.is_empty() {
            self.screens.clear();
            r = self.start(g, "", screens, Some(px));
        }
        if let Err(e) = r {
            log(format!("wallpaper {picture}: {}", e.message()));
            self.stop();
            self.old.clear();
            return set_system(picture.into());
        }
        self.settle = Some((now + FADE + 80.0, picture.into()));
    }
    /// Returns when it wants to be called again.
    pub fn step(&mut self, now: f64) -> Option<f64> {
        if self.settle.as_ref().is_some_and(|s| now >= s.0) {
            if let Some((_, p)) = self.settle.take() {
                set_system(p);
            }
            self.old.clear();
            if let Some((p, _)) = self.old_player.take() {
                let _ = p.Close();
            }
            // Windows takes a moment to show its own copy.
            self.leave = self.player.is_none().then_some(now + 3000.0);
        }
        if self.leave.is_some_and(|t| now >= t) {
            self.leave = None;
            self.screens.clear();
        }
        self.settle.as_ref().map(|s| s.0).or(self.leave)
    }
    /// `file` is a video or empty; `still` is shown until the video plays.
    fn start(&mut self, g: &Gfx, file: &str, screens: &[Rect], still: Option<&Pixels>) -> Result<()> {
        let media = if file.is_empty() { None } else { Some(Self::media(g, file, screens)?) };
        unsafe {
            let hi = GetModuleHandleW(None)?.into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, hCursor: LoadCursorW(None, IDC_ARROW)?, lpszClassName: w!("IsleWallpaper"), ..Default::default() });
            for r in screens {
                let ex = WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
                let hwnd = CreateWindowExW(ex, w!("IsleWallpaper"), w!(""), WS_POPUP, r.x, r.y, r.w, r.h, None, None, Some(hi), None)?;
                let target = g.compositor.cast::<ICompositorDesktopInterop>()?.CreateDesktopWindowTarget(hwnd, false)?;
                let size = Vector2 { X: r.w as f32, Y: r.h as f32 };
                let root = g.compositor.CreateContainerVisual()?;
                root.SetSize(size)?;
                if let Some(p) = still {
                    let v = g.compositor.CreateSpriteVisual()?;
                    v.SetSize(size)?;
                    v.SetBrush(&picture_brush(g, p)?)?;
                    root.Children()?.InsertAtTop(&v)?;
                }
                if let Some((_, surface)) = &media {
                    let v = g.compositor.CreateSpriteVisual()?;
                    v.SetSize(size)?;
                    let b = g.compositor.CreateSurfaceBrushWithSurface(&surface.CompositionSurface()?)?;
                    b.SetStretch(CompositionStretch::UniformToFill)?;
                    v.SetBrush(&b)?;
                    root.Children()?.InsertAtTop(&v)?;
                }
                if still.is_some() {
                    let c = g.compositor.CreateCubicBezierEasingFunction(Vector2 { X: 0.22, Y: 1.0 }, Vector2 { X: 0.36, Y: 1.0 })?;
                    let time = windows::Foundation::TimeSpan { Duration: FADE as i64 * 10_000 };
                    let a = g.compositor.CreateScalarKeyFrameAnimation()?;
                    a.InsertKeyFrame(0.0, 0.0)?;
                    a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &c)?;
                    a.SetDuration(time)?;
                    root.StartAnimation(h!("Opacity"), &a)?;
                    // It settles from slightly closer.
                    root.SetCenterPoint(Vector3 { X: size.X / 2.0, Y: size.Y / 2.0, Z: 0.0 })?;
                    let z = g.compositor.CreateVector3KeyFrameAnimation()?;
                    z.InsertKeyFrame(0.0, Vector3 { X: 1.08, Y: 1.08, Z: 1.0 })?;
                    z.InsertKeyFrameWithEasingFunction(1.0, Vector3 { X: 1.0, Y: 1.0, Z: 1.0 }, &c)?;
                    z.SetDuration(time)?;
                    root.StartAnimation(h!("Scale"), &z)?;
                }
                target.SetRoot(&root)?;
                self.screens.push(Screen { hwnd, _target: target, _v: root });
            }
        }
        self.sink();
        for s in &self.screens {
            unsafe {
                let _ = ShowWindow(s.hwnd, SW_SHOWNOACTIVATE);
            }
        }
        self.sink();
        if let Some((p, _)) = &media {
            p.Play()?;
        }
        self.player = media;
        self.file = file.into();
        (self.paused, self.silent) = (false, 0);
        Ok(())
    }
    fn media(g: &Gfx, file: &str, screens: &[Rect]) -> Result<(MediaPlayer, MediaPlayerSurface)> {
        let p = MediaPlayer::new()?;
        // Otherwise it would show up as a song on the bar and on the lock screen.
        p.CommandManager()?.SetIsEnabled(false)?;
        p.SetIsMuted(true)?;
        p.SetIsLoopingEnabled(true)?;
        p.SetSource(&MediaSource::CreateFromUri(&Uri::CreateUri(&HSTRING::from(format!("file:///{}", file.replace('\\', "/").replace('%', "%25").replace('#', "%23"))))?)?)?;
        let big = screens.iter().max_by_key(|r| r.w as i64 * r.h as i64).copied().unwrap_or(Rect { x: 0, y: 0, w: 1920, h: 1080 });
        p.SetSurfaceSize(Size { Width: big.w as f32, Height: big.h as f32 })?;
        let surface = p.GetSurface(&g.compositor)?;
        Ok((p, surface))
    }
    pub fn stop(&mut self) {
        self.leave = None;
        self.screens.clear();
        self.file.clear();
        if let Some((p, _)) = self.player.take() {
            let _ = p.Close();
        }
    }
    /// Keeps the windows right above the desktop, below everything else.
    fn sink(&self) {
        unsafe {
            let mut host = FindWindowW(w!("Progman"), None).unwrap_or_default();
            // Sometimes the icons live in another window, above Progman.
            let mut last = None;
            while let Ok(w) = FindWindowExW(None, last, w!("WorkerW"), None) {
                if FindWindowExW(Some(w), None, w!("SHELLDLL_DefView"), None).is_ok() {
                    host = w;
                }
                last = Some(w);
            }
            let mut above = GetWindow(host, GW_HWNDPREV).unwrap_or_default();
            while self.screens.iter().chain(&self.old).any(|s| s.hwnd == above) {
                above = GetWindow(above, GW_HWNDPREV).unwrap_or_default();
            }
            for s in &self.screens {
                let below = GetWindow(s.hwnd, GW_HWNDNEXT).unwrap_or_default();
                if below != host && !self.screens.iter().chain(&self.old).any(|o| o.hwnd == below) {
                    let _ = SetWindowPos(s.hwnd, Some(if above.is_invalid() { HWND_TOP } else { above }), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
        }
    }
    /// About once a second. `covered`: a fullscreen window hides it.
    pub fn tick(&mut self, covered: bool) {
        let Some((p, _)) = &self.player else { return };
        self.sink();
        if let Ok(s) = p.PlaybackSession() {
            let state = s.PlaybackState().map(|s| s.0).unwrap_or(0);
            // 0: nothing is open. For five seconds: it cannot be played.
            self.silent = if state == 0 && !self.paused { self.silent + 1 } else { 0 };
            if self.silent >= 5 {
                log(format!("live wallpaper: Windows cannot play {}", self.file));
                self.failed = self.file.clone();
                return self.stop();
            }
        }
        let mut b = SYSTEM_POWER_STATUS::default();
        let saving = unsafe { GetSystemPowerStatus(&mut b) }.is_ok() && b.SystemStatusFlag == 1;
        let pause = covered || saving;
        if pause != self.paused {
            self.paused = pause;
            let _ = if pause { p.Pause() } else { p.Play() };
        }
    }
}
