//! Hurried workspace switching with real windows, on a desktop of its own that
//! nobody sees. Half of them are as slow as heavy programs, one brings itself back.
//! Whatever is interrupted: nobody is flooded with moves, everybody ends in place,
//! and nothing of another workspace is left on the screen.
#![cfg(windows)]
use isle::core::config::Config;
use isle::core::keys::Action;
use isle::win::{util::now_ms, wm::*};
use std::sync::atomic::{AtomicU32, Ordering::*};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::StationsAndDesktops::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const N: usize = 6;
static MOVES: [AtomicU32; N] = [const { AtomicU32::new(0) }; N];

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        let i = GetWindowLongPtrW(h, GWLP_USERDATA) as usize;
        if m == WM_WINDOWPOSCHANGED && i > 0 {
            let p = &*(l.0 as *const WINDOWPOS);
            if (p.flags & SWP_NOMOVE).0 == 0 || (p.flags & SWP_NOSIZE).0 == 0 {
                MOVES[i - 1].fetch_add(1, Relaxed);
            }
            if i % 2 == 0 {
                // Studio, Discord or a browser laying itself out
                std::thread::sleep(std::time::Duration::from_millis(70));
            }
            if i == 5 && p.y > 1000 && MOVES[4].load(Relaxed) % 3 == 0 {
                let _ = SetWindowPos(h, None, 200, 200, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
        }
        DefWindowProcW(h, m, w, l)
    }
}
/// Each window has a thread of its own, like windows of different programs.
fn windows(desk: isize) -> Vec<isize> {
    (0..N)
        .map(|i| {
            let (tx, rx) = std::sync::mpsc::channel();
            std::thread::spawn(move || unsafe {
                SetThreadDesktop(HDESK(desk as _)).expect("desktop of the windows");
                let hi: HINSTANCE = GetModuleHandleW(None).unwrap().into();
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: hi, lpszClassName: w!("IsleTestWindow"), ..Default::default() });
                let h = CreateWindowExW(WS_EX_APPWINDOW, w!("IsleTestWindow"), &HSTRING::from(format!("Window {i}")), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 100 + 30 * i as i32, 100, 500, 400, None, None, Some(hi), None).unwrap();
                SetWindowLongPtrW(h, GWLP_USERDATA, i as isize + 1);
                tx.send(h.0 as isize).unwrap();
                let mut m = MSG::default();
                while GetMessageW(&mut m, None, 0, 0).as_bool() {
                    DispatchMessageW(&m);
                }
            });
            rx.recv().unwrap()
        })
        .collect()
}

struct Test {
    wm: Wm,
    all: Vec<isize>,
}
impl Test {
    fn run(&mut self, ms: f64) {
        let end = now_ms() + ms;
        while now_ms() < end {
            self.wm.tick(now_ms());
            std::thread::sleep(std::time::Duration::from_millis(6));
        }
    }
    /// What is wrong on the screen, once it had time to come to rest.
    fn wrong(&self, when: &str) -> Vec<String> {
        let m = self.wm.mons[0].rect;
        let ws = self.wm.mons[0].active;
        let mut bad = vec![];
        let mut here = vec![];
        for (i, h) in self.all.iter().enumerate() {
            let r = window_rect(HWND(*h as _));
            let on = r.x < m.x + m.w && r.x + r.w > m.x && r.y < m.y + m.h && r.y + r.h > m.y;
            let w = &self.wm.wins[h];
            if on != (w.ws == ws) {
                bad.push(format!("{when}: window {i} of workspace {} is {} while {} is shown: {r:?}", w.ws + 1, if on { "visible" } else { "missing" }, ws + 1));
            }
            if w.ws == ws {
                here.push((i, r));
            }
        }
        // The two share the width and both have the full height.
        if let [(i, a), (j, b)] = here[..] {
            let over = (a.x + a.w).min(b.x + b.w) - a.x.max(b.x);
            if over > 16 || (a.y - b.y).abs() > 1 || (a.h - b.h).abs() > 1 || a.h < m.h - 100 || a.w + b.w < m.w - 60 {
                bad.push(format!("{when}: windows {i} and {j} are not side by side: {a:?} {b:?}"));
            }
        }
        bad
    }
}

#[test]
fn hurried_switching_with_heavy_programs() {
    // Nothing here may touch the settings of a real Isle.
    std::env::set_var("APPDATA", std::env::temp_dir().join("isle-switching-test"));
    let desk = unsafe { CreateDesktopW(w!("IsleTest"), None, None, DESKTOP_CONTROL_FLAGS(0), 0x10000000, None).expect("desktop") };
    unsafe { SetThreadDesktop(desk).expect("desktop of the test") };
    let all = windows(desk.0 as isize);
    let mut wm = Wm::new(Config::default());
    wm.adopt(now_ms());
    assert!(all.iter().all(|h| wm.wins.contains_key(h)), "all windows are managed");
    let mut t = Test { wm, all };
    t.run(900.0);
    // Two windows each on workspaces 1, 2 and 3
    for i in 0..N {
        t.wm.send(t.all[i], i / 2, false, now_ms());
    }
    t.run(1500.0);
    let mut bad = t.wrong("after sending");

    MOVES.iter().for_each(|m| m.store(0, Relaxed));
    // Every switch comes in the middle of the one before it.
    let hurry = [1, 0, 1, 2, 0, 2, 1, 0, 1, 2, 1, 2, 0, 1];
    for (i, ws) in hurry.into_iter().enumerate() {
        t.wm.switch(ws, now_ms());
        t.run([60.0, 130.0, 220.0, 90.0][i % 4]);
    }
    let moves: Vec<u32> = MOVES.iter().map(|m| m.load(Relaxed)).collect();
    t.run(1800.0);
    bad.extend(t.wrong("after hurried switching"));

    // And in the middle of tiles that change their size.
    for i in 0..6 {
        t.wm.act(&Action::Ratio(if i % 2 == 0 { 0.2 } else { -0.2 }), now_ms());
        t.run(90.0);
        t.wm.switch([2, 1, 0, 1, 2, 0][i], now_ms());
        t.run(140.0);
    }
    for ws in [0, 1, 2, 0] {
        t.wm.switch(ws, now_ms());
        t.run(1800.0);
        bad.extend(t.wrong("after resizing and switching"));
    }
    println!("moves per window during {} switches: {moves:?}", hurry.len());
    assert!(bad.is_empty(), "\n{}", bad.join("\n"));
    assert!(moves.iter().all(|m| *m <= 60), "programs are flooded with moves: {moves:?}");
}
