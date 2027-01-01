//! A tiny second process. If Isle dies in any way, it brings the taskbar and
//! every hidden window back.
use super::util::*;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Saved {
    pub h: isize,
    pub pid: u32,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub hh: i32,
}

pub fn state_file() -> PathBuf {
    crate::core::config::Config::path().with_file_name("windows.json")
}
pub fn save(list: &[Saved]) {
    if let Ok(s) = serde_json::to_string(list) {
        let _ = std::fs::write(state_file(), s);
    }
}

pub fn taskbars() -> Vec<HWND> {
    let mut v = vec![];
    unsafe {
        if let Some(h) = super::tray::real_taskbar() {
            v.push(h);
        }
        let mut last = None;
        while let Ok(h) = FindWindowExW(None, last, w!("Shell_SecondaryTrayWnd"), None) {
            if h.is_invalid() {
                break;
            }
            v.push(h);
            last = Some(h);
        }
    }
    v
}
pub fn show_taskbar(show: bool) {
    for h in taskbars() {
        unsafe {
            if IsWindowVisible(h).as_bool() != show {
                let _ = ShowWindowAsync(h, if show { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
}

/// Puts every window back where it was before Isle touched it.
pub fn restore(list: &[Saved]) {
    unsafe {
        let mut wa = RECT::default();
        let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut wa as *mut _ as _), Default::default());
        for (i, s) in list.iter().enumerate() {
            let h = hw(s.h);
            // The handle may already belong to somebody else.
            if !IsWindow(Some(h)).as_bool() || pid_of(h) != s.pid {
                continue;
            }
            let vx = GetSystemMetrics(SM_XVIRTUALSCREEN);
            let vy = GetSystemMetrics(SM_YVIRTUALSCREEN);
            let inside = s.x > vx - 100 && s.y > vy - 100 && s.x < vx + GetSystemMetrics(SM_CXVIRTUALSCREEN) - 80 && s.y < vy + GetSystemMetrics(SM_CYVIRTUALSCREEN) - 80;
            let (x, y) = if inside { (s.x, s.y) } else { (wa.left + 60 + 30 * (i as i32 % 10), wa.top + 60 + 30 * (i as i32 % 10)) };
            let _ = SetWindowPos(h, None, x, y, s.w.max(200), s.hh.max(120), SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            let c = 0xFFFFFFFFu32; // default border
            let _ = windows::Win32::Graphics::Dwm::DwmSetWindowAttribute(h, windows::Win32::Graphics::Dwm::DWMWA_BORDER_COLOR, &c as *const _ as _, 4);
        }
        show_taskbar(true);
        let _ = SystemParametersInfoW(SPI_SETWORKAREA, 0, None, SPIF_SENDCHANGE);
    }
}

pub fn run(pid: u32) {
    unsafe {
        let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return };
        WaitForSingleObject(p, INFINITE);
        let _ = CloseHandle(p);
    }
    // A clean exit removes the file.
    if let Ok(s) = std::fs::read_to_string(state_file()) {
        log("Isle ended unexpectedly, restoring windows");
        restore(&serde_json::from_str::<Vec<Saved>>(&s).unwrap_or_default());
        let _ = std::fs::remove_file(state_file());
    }
}
