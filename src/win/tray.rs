//! Icons of programs that run in the background. Programs hand their icon to the first
//! window of the class Shell_TrayWnd; ours stands in front of the taskbar's, notes the
//! icon and passes the message on, so the taskbar stays complete too.
use super::events::{claim_input, post, Ev};
use super::gfx::Pixels;
use super::util::*;
use super::wm::window_rect;
use std::sync::Mutex;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone)]
pub struct Item {
    pub hwnd: isize,
    pub uid: u32,
    pub name: String,
    /// The program's file name; what gets pinned.
    pub exe: String,
    pub icon: Option<Pixels>,
    /// Changes with every new picture.
    pub serial: u32,
    guid: Option<[u8; 16]>,
    callback: u32,
    version: u32,
    pid: u32,
    hidden: bool,
}
static ITEMS: Mutex<Vec<Item>> = Mutex::new(Vec::new());

fn items() -> std::sync::MutexGuard<'static, Vec<Item>> {
    ITEMS.lock().unwrap_or_else(|p| p.into_inner())
}

/// What to show, without icons whose program is gone.
pub fn list() -> Vec<Item> {
    let mut l = items();
    l.retain(|i| unsafe { IsWindow(Some(hw(i.hwnd))) }.as_bool());
    l.iter().filter(|i| !i.hidden && i.icon.is_some()).cloned().collect()
}

/// The real taskbar, not our stand-in.
pub fn real_taskbar() -> Option<HWND> {
    let mut last = None;
    unsafe {
        while let Ok(h) = FindWindowExW(None, last, w!("Shell_TrayWnd"), None) {
            if FindWindowExW(Some(h), None, w!("TrayNotifyWnd"), None).is_ok() {
                return Some(h);
            }
            last = Some(h);
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq)]
pub enum Press {
    Left,
    Double,
    Right,
}
pub fn press(hwnd: isize, uid: u32, p: Press) {
    let Some(i) = items().iter().find(|i| i.hwnd == hwnd && i.uid == uid).cloned() else { return };
    let mut at = POINT::default();
    claim_input();
    unsafe {
        let _ = GetCursorPos(&mut at);
        // The program may now bring its window or menu to the front.
        let _ = AllowSetForegroundWindow(i.pid);
    }
    let send = |m: u32| unsafe {
        let (w, l) = if i.version >= 4 {
            ((at.x as u16 as usize) | (at.y as u16 as usize) << 16, (m as isize & 0xffff) | ((uid as isize & 0xffff) << 16))
        } else {
            (uid as usize, m as isize)
        };
        let _ = SendNotifyMessageW(hw(hwnd), i.callback, WPARAM(w), LPARAM(l));
    };
    match p {
        Press::Left => {
            send(WM_LBUTTONDOWN);
            send(WM_LBUTTONUP);
            if i.version >= 3 {
                send(WM_USER); // NIN_SELECT
            }
        }
        Press::Double => {
            send(WM_LBUTTONDBLCLK);
            send(WM_LBUTTONUP);
        }
        Press::Right => {
            send(WM_RBUTTONDOWN);
            send(WM_RBUTTONUP);
            if i.version >= 3 {
                send(WM_CONTEXTMENU);
            }
        }
    }
}

fn picture(icon: HICON) -> Option<Pixels> {
    unsafe {
        let n = 32;
        let dc = CreateCompatibleDC(None);
        let mut bi = BITMAPINFO::default();
        bi.bmiHeader = BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: n, biHeight: -n, biPlanes: 1, biBitCount: 32, ..Default::default() };
        let mut out = None;
        let mut bits = std::ptr::null_mut();
        if let Ok(b) = CreateDIBSection(Some(dc), &bi, DIB_RGB_COLORS, &mut bits, None, 0) {
            let old = SelectObject(dc, b.into());
            let read = |flags| -> Option<Vec<u8>> {
                std::ptr::write_bytes(bits as *mut u8, 0, (n * n * 4) as usize);
                DrawIconEx(dc, 0, 0, icon, n, n, 0, None, flags).ok()?;
                let _ = GdiFlush();
                Some(std::slice::from_raw_parts(bits as *const u8, (n * n * 4) as usize).to_vec())
            };
            if let Some(mut px) = read(DI_NORMAL) {
                // Old icons have no transparency of their own, only a mask.
                if px.chunks(4).all(|p| p[3] == 0) {
                    if let Some(mask) = read(DI_MASK) {
                        for (p, m) in px.chunks_mut(4).zip(mask.chunks(4)) {
                            p[3] = if m[0] == 0 { 255 } else { 0 };
                            if p[3] == 0 {
                                p[..3].fill(0);
                            }
                        }
                    }
                }
                for p in px.chunks_mut(4) {
                    let a = p[3];
                    p[..3].iter_mut().for_each(|c| *c = (*c).min(a));
                }
                out = Some(Pixels { w: n as u32, h: n as u32, px });
            }
            SelectObject(dc, old);
            let _ = DeleteObject(b.into());
        }
        let _ = DeleteDC(dc);
        out
    }
}

/// The message has the 32-bit layout of NOTIFYICONDATAW behind a mark and the command.
fn note(b: &[u8]) -> bool {
    let u = |i: usize| b.get(i..i + 4).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]));
    let (Some(0x3475_3423), Some(cmd), Some(hwnd), Some(uid), Some(flags)) = (u(0), u(4), u(12), u(16), u(20)) else { return false };
    let hwnd = hwnd as i32 as isize;
    let guid: Option<[u8; 16]> = if flags & 0x20 != 0 { b.get(944..960).and_then(|g| g.try_into().ok()) } else { None };
    let mut l = items();
    let at = l.iter().position(|i| if guid.is_some() { i.guid == guid } else { i.hwnd == hwnd && i.uid == uid });
    if cmd == 2 {
        if let Some(a) = at {
            l.remove(a);
        }
        return true;
    }
    if cmd > 4 {
        return false;
    }
    let a = match at {
        Some(a) => a,
        None if cmd == 0 || cmd == 1 => {
            let pid = pid_of(hw(hwnd));
            let exe = exe_path(pid).rsplit('\\').next().unwrap_or("").to_lowercase();
            // Volume, network and the like: the bar shows those itself.
            if exe == "explorer.exe" {
                return true;
            }
            l.push(Item { hwnd, uid, name: String::new(), exe, icon: None, serial: 0, guid, callback: 0, version: 0, pid, hidden: false });
            l.len() - 1
        }
        None => return true,
    };
    let i = &mut l[a];
    (i.hwnd, i.uid) = (hwnd, uid);
    if cmd == 4 {
        i.version = u(808).unwrap_or(0);
        return true;
    }
    if flags & 1 != 0 {
        i.callback = u(24).unwrap_or(0);
    }
    if flags & 2 != 0 {
        if let Some(p) = picture(HICON(u(28).unwrap_or(0) as i32 as isize as _)) {
            static SERIAL: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);
            i.icon = Some(p);
            i.serial = SERIAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    if flags & 4 != 0 {
        let t: Vec<u16> = b.get(32..288).unwrap_or(&[]).chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).take_while(|c| *c != 0).collect();
        i.name = String::from_utf16_lossy(&t).lines().next().unwrap_or("").trim().to_string();
    }
    if i.name.is_empty() {
        let n = i.exe.trim_end_matches(".exe");
        i.name = n[..n.len().min(1)].to_uppercase() + n.get(1..).unwrap_or("");
    }
    if flags & 8 != 0 && u(292).unwrap_or(0) & 1 != 0 {
        i.hidden = u(288).unwrap_or(0) & 1 != 0;
    }
    true
}

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let pass = || {
            let mut r = 0usize;
            if let Some(t) = real_taskbar() {
                SendMessageTimeoutW(t, m, w, l, SMTO_ABORTIFHUNG, 1000, Some(&mut r));
            }
            LRESULT(r as isize)
        };
        match m {
            WM_COPYDATA if l.0 != 0 => {
                let c = &*(l.0 as *const COPYDATASTRUCT);
                let ours = c.dwData == 1 && !c.lpData.is_null() && note(std::slice::from_raw_parts(c.lpData as *const u8, c.cbData as usize));
                let r = pass();
                if ours {
                    post(Ev::Tray);
                    return LRESULT(1);
                }
                r
            }
            WM_TIMER => {
                // New windows of the class would get in front.
                if FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default() != h {
                    let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
                LRESULT(0)
            }
            WM_CLOSE => LRESULT(0),
            m if m >= WM_USER => pass(),
            _ => DefWindowProcW(h, m, w, l),
        }
    }
}

pub fn start() {
    std::thread::spawn(|| unsafe {
        let r = (|| -> Result<()> {
            let hi = GetModuleHandleW(None)?.into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: w!("Shell_TrayWnd"), ..Default::default() });
            let b = real_taskbar().map(window_rect).unwrap_or_default();
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE, w!("Shell_TrayWnd"), None, WS_POPUP, b.x, b.y, b.w, b.h, None, None, Some(hi), None)?;
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            SetTimer(Some(h), 1, 500, None);
            // Asks every program to hand in its icon again.
            let _ = SendNotifyMessageW(HWND_BROADCAST, RegisterWindowMessageW(w!("TaskbarCreated")), WPARAM(0), LPARAM(0));
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() {
                DispatchMessageW(&m);
            }
            Ok(())
        })();
        if let Err(e) = r {
            log(format!("tray: {}", e.message()));
        }
    });
}
