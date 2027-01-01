//! Small helpers around the Windows API.
use super::gfx::Pixels;
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn now_ms() -> f64 {
    static T: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    T.get_or_init(Instant::now).elapsed().as_secs_f64() * 1000.0 + 1.0
}

/// Sleeps until the display starts its next frame.
pub fn wait_frame() {
    use windows::core::{s, w};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    type Clock = unsafe extern "system" fn(u32, *const HANDLE, u32) -> u32;
    static CLOCK: std::sync::OnceLock<Option<Clock>> = std::sync::OnceLock::new();
    unsafe {
        // Windows 11's own frame clock. DwmFlush waits for the picture to be shown,
        // which can cost every second frame.
        let clock = CLOCK.get_or_init(|| {
            let f = GetProcAddress(LoadLibraryW(w!("dcomp.dll")).ok()?, s!("DCompositionWaitForCompositorClock"))?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Clock>(f))
        });
        let ok = clock.is_some_and(|f| f(0, std::ptr::null(), 100) == 0);
        if !ok && windows::Win32::Graphics::Dwm::DwmFlush().is_err() {
            windows::Win32::System::Threading::Sleep(16);
        }
    }
}

/// When the frame being prepared reaches the screen. Animations use this instead of
/// the clock, so their steps are even no matter when the thread woke up.
pub fn frame_time() -> f64 {
    use windows::Win32::Graphics::Dwm::*;
    use windows::Win32::System::Performance::*;
    let now = now_ms();
    let mut t = DWM_TIMING_INFO { cbSize: size_of::<DWM_TIMING_INFO>() as u32, ..Default::default() };
    let (mut q, mut f) = (0i64, 0i64);
    unsafe {
        if DwmGetCompositionTimingInfo(HWND::default(), &mut t).is_err() || QueryPerformanceCounter(&mut q).is_err() || QueryPerformanceFrequency(&mut f).is_err() {
            return now;
        }
    }
    let (blank, period) = (t.qpcVBlank as i64, t.qpcRefreshPeriod as i64);
    // A display that sleeps reports nonsense.
    if period <= 0 || period > f / 10 || (q - blank).abs() > f {
        return now;
    }
    let ahead = (blank - q).rem_euclid(period);
    now + ahead as f64 * 1000.0 / f as f64
}

pub fn hw(h: isize) -> HWND {
    HWND(h as *mut _)
}

pub fn log(s: impl AsRef<str>) {
    use std::io::Write;
    let p = crate::core::config::Config::path().with_file_name("isle.log");
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::remove_file(&p);
    }
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let _ = writeln!(f, "{:02}:{:02}:{:02}.{:03} [{}] {}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds, std::process::id(), s.as_ref());
    }
}

pub fn title_of(h: HWND) -> String {
    let mut b = [0u16; 400];
    let n = unsafe { GetWindowTextW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
pub fn class_of(h: HWND) -> String {
    let mut b = [0u16; 200];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n.max(0) as usize])
}
pub fn pid_of(h: HWND) -> u32 {
    let mut p = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut p)) };
    p
}
pub fn exe_path(pid: u32) -> String {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(p);
        if ok {
            String::from_utf16_lossy(&b[..n as usize])
        } else {
            String::new()
        }
    }
}

/// Opens a program, document, address or shell item.
pub fn open(target: &str, args: &str) -> bool {
    let (t, a) = (HSTRING::from(target), HSTRING::from(args));
    let home = HSTRING::from(std::env::var("USERPROFILE").unwrap_or_default());
    let code = unsafe { ShellExecuteW(None, w!("open"), &t, &a, &home, SW_SHOWNORMAL) }.0 as isize;
    if code <= 32 {
        log(format!("could not open {target} {args}: {code}"));
    }
    code > 32
}

/// Starts a program the way a double click on the desktop does. Explorer is then its
/// parent: it is an app of its own in Task Manager and does not count as part of Isle.
pub fn launch(target: &str, args: &str) {
    let (target, args) = (target.to_string(), args.to_string());
    unsafe {
        let _ = AllowSetForegroundWindow(ASFW_ANY);
    }
    // Explorer may take a while to answer.
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Err(e) = by_explorer(&target, &args) {
            log(format!("explorer did not start {target}: {}", e.message()));
            open(&target, &args);
        }
    });
}
unsafe fn by_explorer(target: &str, args: &str) -> windows::core::Result<()> {
    use windows::core::{Interface, BSTR};
    use windows::Win32::System::Variant::VARIANT;
    let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
    let mut h = 0;
    let desktop = all.FindWindowSW(&VARIANT::from(0i32), &VARIANT::default(), SWC_DESKTOP, &mut h, SWFO_NEEDDISPATCH)?;
    let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
    let view: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
    let shell: IShellDispatch2 = view.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let v = |s: &str| VARIANT::from(BSTR::from(s));
    shell.ShellExecute(&BSTR::from(target), &v(args), &v(&home), &v("open"), &VARIANT::from(1i32))
}
/// One of Isle's own apps, as a program of its own.
pub fn launch_self(args: &[&str]) {
    let a: Vec<String> = args.iter().map(|a| if a.contains(' ') { format!("\"{a}\"") } else { a.to_string() }).collect();
    launch(&self_exe(), &a.join(" "));
}

pub fn copy_text(s: &str) {
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let w: Vec<u16> = s.encode_utf16().chain([0]).collect();
        if let Ok(m) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(m) as *mut u16;
            if !p.is_null() {
                p.copy_from_nonoverlapping(w.as_ptr(), w.len());
                let _ = GlobalUnlock(m);
                let _ = SetClipboardData(13, Some(HANDLE(m.0)));
            }
        }
        let _ = CloseClipboard();
    }
}
pub fn paste_text() -> String {
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let mut out = String::new();
        if let Ok(h) = GetClipboardData(13) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(g) / 2;
                let s = std::slice::from_raw_parts(p, max);
                out = String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(max)]);
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

/// Reads any picture Windows can decode, scaled down to fit `max`.
pub fn load_image(path: &str, max: u32) -> Option<Pixels> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        convert(&f, &d.GetFrame(0).ok()?.cast().ok()?, max)
    }
}
pub fn decode_image(bytes: &[u8], max: u32) -> Option<Pixels> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let s = SHCreateMemStream(Some(bytes))?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        convert(&f, &d.GetFrame(0).ok()?.cast().ok()?, max)
    }
}
unsafe fn convert(f: &IWICImagingFactory, src: &IWICBitmapSource, max: u32) -> Option<Pixels> {
    let (mut w, mut h) = (0, 0);
    src.GetSize(&mut w, &mut h).ok()?;
    let k = (max as f32 / w.max(h).max(1) as f32).min(1.0);
    let (tw, th) = (((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1));
    let s = f.CreateBitmapScaler().ok()?;
    s.Initialize(src, tw, th, WICBitmapInterpolationModeFant).ok()?;
    let c = f.CreateFormatConverter().ok()?;
    c.Initialize(&s, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
    let mut px = vec![0u8; (tw * th * 4) as usize];
    c.CopyPixels(std::ptr::null(), tw * 4, &mut px).ok()?;
    Some(Pixels { w: tw, h: th, px })
}

pub fn hbitmap_pixels(b: HBITMAP) -> Option<Pixels> {
    unsafe {
        let mut info = BITMAP::default();
        GetObjectW(b.into(), size_of::<BITMAP>() as i32, Some(&mut info as *mut _ as _));
        let (w, h) = (info.bmWidth, info.bmHeight.abs());
        if w <= 0 || h <= 0 {
            return None;
        }
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let dc = GetDC(None);
        let n = GetDIBits(dc, b, 0, h as u32, Some(px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        if n == 0 {
            return None;
        }
        if px.chunks(4).all(|p| p[3] == 0) {
            px.chunks_mut(4).for_each(|p| p[3] = 255);
        }
        // Some icons come with straight alpha; premultiply those.
        if px.chunks(4).any(|p| p[0].max(p[1]).max(p[2]) > p[3]) {
            px.chunks_mut(4).for_each(|p| {
                let a = p[3] as u32;
                for c in p[..3].iter_mut() {
                    *c = (*c as u32 * a / 255) as u8;
                }
            });
        }
        Some(Pixels { w: w as u32, h: h as u32, px })
    }
}

/// Icon of a file or of a shell item such as `shell:AppsFolder\...`.
pub fn icon_of(parsing_name: &str, size: i32) -> Option<Pixels> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(parsing_name), None).ok()?;
        let b = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let p = hbitmap_pixels(b);
        let _ = DeleteObject(b.into());
        p
    }
}

/// Asks Isle's own windows to read the settings again.
pub fn tell_windows(classes: &[windows::core::PCWSTR]) {
    for class in classes {
        let mut last = None;
        unsafe {
            while let Ok(h) = FindWindowExW(None, last, *class, None) {
                let _ = PostMessageW(Some(h), super::appwin::RELOAD, WPARAM(0), LPARAM(0));
                last = Some(h);
            }
        }
    }
}
pub fn self_exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
/// Starts another part of Isle as its own process.
pub fn spawn_self(args: &[&str]) {
    use std::os::windows::process::CommandExt;
    let home = std::env::var("USERPROFILE").unwrap_or_else(|_| ".".into());
    if let Err(e) = std::process::Command::new(self_exe()).args(args).current_dir(home).creation_flags(0x08000000).spawn() {
        log(format!("could not start {args:?}: {e}"));
    }
}
