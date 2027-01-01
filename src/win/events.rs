//! Input hooks and the queue that feeds the main thread. Hooks run on their own
//! thread and only touch atomics and a short lock, so typing never waits for drawing.
use crate::core::keys::*;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU32, Ordering::*};
use std::sync::{Mutex, RwLock};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Left,
    Right,
    Middle,
}

#[derive(Debug)]
pub enum Ev {
    /// A window changed (WinEvent id, window).
    Win(u32, isize),
    Do(Action),
    SuperTap,
    SuperDown(bool),
    MouseMoved,
    DragStart(Btn, i32, i32),
    DragEnd,
    PickedColor(i32, i32),
    /// Input that went to one of our own windows. Physical client pixels.
    Mouse { h: isize, down: Option<Btn>, up: bool, x: i32, y: i32 },
    Leave(isize),
    Wheel { h: isize, delta: i32, x: i32, y: i32 },
    Key { h: isize, vk: u16 },
    Char { h: isize, c: char },
    AltChar { h: isize, c: char },
    Blur(isize),
    Focus(isize),
    Resized(isize),
    CloseAsked(isize),
    /// The program in the terminal printed something.
    Output,
    /// An icon of a background program changed.
    Tray,
    /// A picture for the desktop was read.
    Wall(String, super::gfx::Pixels),
    Title(usize, String),
    Clip(String),
    Exited(usize),
    Display,
    Taskbar,
    Reload,
    Service(super::services::Update),
}

static QUEUE: Mutex<VecDeque<Ev>> = Mutex::new(VecDeque::new());
static WAKE: AtomicIsize = AtomicIsize::new(0);
static BINDS: RwLock<Vec<(Chord, Action)>> = RwLock::new(Vec::new());
static SUPER: AtomicBool = AtomicBool::new(false);
static COMBO: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static POINTER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Where the mouse was moved to last.
pub fn pointer() -> (i32, i32) {
    let p = POINTER.load(Acquire);
    ((p >> 32) as i32, p as i32)
}
static MOVE_PENDING: AtomicBool = AtomicBool::new(false);
static DRAG: AtomicU32 = AtomicU32::new(0);
static PICK: AtomicBool = AtomicBool::new(false);
static SWALLOWED: Mutex<Vec<u32>> = Mutex::new(Vec::new());
static WHEEL: AtomicI32 = AtomicI32::new(0);
/// Marks our own synthetic input.
pub const MARK: usize = 0x15_1E;

pub fn post(e: Ev) {
    QUEUE.lock().unwrap_or_else(|p| p.into_inner()).push_back(e);
    let h = WAKE.load(Acquire);
    if h != 0 {
        unsafe {
            let _ = SetEvent(HANDLE(h as *mut _));
        }
    }
}
pub fn next() -> Option<Ev> {
    let e = QUEUE.lock().unwrap_or_else(|p| p.into_inner()).pop_front();
    if matches!(e, Some(Ev::MouseMoved)) {
        MOVE_PENDING.store(false, Release);
    }
    e
}
/// Returns which of them can be pressed on this keyboard.
pub fn set_binds(b: Vec<(Chord, Action)>) -> Vec<bool> {
    // Where the punctuation sits on a US keyboard.
    const PLACE: [(char, u32); 10] = [(';', 0x27), ('\'', 0x28), ('/', 0x35), ('\\', 0x2B), ('[', 0x1A), (']', 0x1B), ('-', 0x0C), ('=', 0x0D), (',', 0x33), ('.', 0x34)];
    let taken: Vec<Chord> = b.iter().map(|v| v.0).filter(|c| !matches!(c.key, Key::Char(_))).collect();
    let mut usable = vec![];
    let mut list: Vec<(Chord, Action)> = vec![];
    for (mut c, a) in b {
        if let Key::Char(ch) = c.key {
            let v = unsafe { VkKeyScanW(ch as u16) };
            c.key = Key::Vk(v as u16 & 0xff);
            // Typing it needs Shift or AltGr here (on the Turkish layout ' is Shift+2),
            // so the key itself means something else. Use the same place instead, unless
            // that is taken. Super+. stays the emoji panel.
            if v == -1 || v as u16 >> 8 != 0 {
                let vk = PLACE.iter().find(|p| p.0 == ch).map_or(0, |p| unsafe { MapVirtualKeyW(p.1, MAPVK_VSC_TO_VK) } as u16);
                c.key = Key::Vk(vk);
                if vk == 0 || vk == VK_OEM_PERIOD.0 || taken.contains(&c) || list.iter().any(|l| l.0 == c) {
                    usable.push(false);
                    continue;
                }
            }
        }
        usable.push(true);
        list.push((c, a));
    }
    *BINDS.write().unwrap_or_else(|p| p.into_inner()) = list;
    usable
}
pub fn set_paused(p: bool) {
    PAUSED.store(p, Release)
}
pub fn paused() -> bool {
    PAUSED.load(Acquire)
}
pub fn pick_color() {
    PICK.store(true, Release)
}

pub fn send_key(vk: u16) {
    let k = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { Default::default() }, time: 0, dwExtraInfo: MARK } },
    };
    unsafe { SendInput(&[k(false), k(true)], size_of::<INPUT>() as i32) };
}
fn release_super(vk: u16) -> bool {
    let k = |vk: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(vk), wScan: 0, dwFlags: flags, time: 0, dwExtraInfo: MARK } },
    };
    let list = [k(0xE8, Default::default()), k(0xE8, KEYEVENTF_KEYUP), k(vk, KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY)];
    unsafe { SendInput(&list, size_of::<INPUT>() as i32) == 3 }
}
/// Windows only lets the process that received the last input change the focus.
pub fn claim_input() {
    let i = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dwExtraInfo: MARK, ..Default::default() } } };
    unsafe { SendInput(&[i], size_of::<INPUT>() as i32) };
}

fn held(vk: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(vk.0 as i32) as u16 & 0x8000 != 0 }
}
fn mods() -> u8 {
    let mut m = 0;
    if SUPER.load(Acquire) {
        m |= crate::core::keys::SUPER
    }
    // AltGr types characters on the Turkish layout; it is not Ctrl+Alt.
    let altgr = held(VK_RMENU);
    if held(VK_CONTROL) && !(altgr && !held(VK_RCONTROL)) {
        m |= CTRL
    }
    if held(VK_LMENU) {
        m |= ALT
    }
    if held(VK_SHIFT) {
        m |= SHIFT
    }
    m
}
fn find(key: Key) -> Option<Action> {
    let c = Chord { mods: mods(), key };
    BINDS.read().unwrap_or_else(|p| p.into_inner()).iter().find(|b| b.0 == c).map(|b| b.1.clone())
}

unsafe extern "system" fn keyboard(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(l.0 as *const KBDLLHOOKSTRUCT);
        if k.dwExtraInfo != MARK {
            let down = w.0 as u32 == WM_KEYDOWN || w.0 as u32 == WM_SYSKEYDOWN;
            let vk = k.vkCode as u16;
            if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
                if down {
                    if !SUPER.swap(true, AcqRel) {
                        COMBO.store(false, Release);
                        post(Ev::SuperDown(true));
                    }
                } else {
                    SUPER.store(false, Release);
                    post(Ev::SuperDown(false));
                    if !paused() {
                        if !COMBO.load(Acquire) {
                            post(Ev::SuperTap);
                        }
                        // Windows opens Start when nothing seems to have been pressed with
                        // Super. An unused key right before the release, in one batch so
                        // that nothing gets in between, prevents it.
                        if release_super(vk) {
                            return LRESULT(1);
                        }
                    }
                }
            } else if down {
                COMBO.store(true, Release);
                let pad = (0x60..=0x69).contains(&vk) && SUPER.load(Acquire);
                let key = Key::Vk(if pad { vk - 0x30 } else { vk });
                if let Some(a) = find(key) {
                    if !paused() || a == Action::Pause {
                        let mut s = SWALLOWED.lock().unwrap_or_else(|p| p.into_inner());
                        let repeat = s.contains(&k.vkCode);
                        if !repeat {
                            s.push(k.vkCode);
                        }
                        // Holding a key repeats only what makes sense to repeat.
                        if !repeat || matches!(a, Action::Ratio(_) | Action::Focus(_) | Action::WorkspaceBy(_)) {
                            post(Ev::Do(a));
                        }
                        return LRESULT(1);
                    }
                }
            } else {
                let mut s = SWALLOWED.lock().unwrap_or_else(|p| p.into_inner());
                if let Some(i) = s.iter().position(|v| *v == k.vkCode) {
                    s.swap_remove(i);
                    return LRESULT(1);
                }
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let m = &*(l.0 as *const MSLLHOOKSTRUCT);
        if m.dwExtraInfo != MARK {
            let msg = w.0 as u32;
            let sup = SUPER.load(Acquire) && !paused();
            if msg == WM_MOUSEMOVE {
                // The cursor itself only gets there after the hook.
                POINTER.store((m.pt.x as u32 as u64) << 32 | m.pt.y as u32 as u64, Release);
                if !MOVE_PENDING.swap(true, AcqRel) {
                    post(Ev::MouseMoved);
                }
                return CallNextHookEx(None, code, w, l);
            }
            COMBO.store(true, Release);
            if msg == WM_LBUTTONDOWN && PICK.swap(false, AcqRel) {
                DRAG.store(WM_LBUTTONUP, Release);
                post(Ev::PickedColor(m.pt.x, m.pt.y));
                return LRESULT(1);
            }
            let d = DRAG.load(Acquire);
            if d != 0 && msg == d {
                DRAG.store(0, Release);
                post(Ev::DragEnd);
                return LRESULT(1);
            }
            if sup {
                let b = match msg {
                    WM_LBUTTONDOWN => Some((Btn::Left, WM_LBUTTONUP)),
                    WM_RBUTTONDOWN => Some((Btn::Right, WM_RBUTTONUP)),
                    WM_MBUTTONDOWN => Some((Btn::Left, WM_MBUTTONUP)),
                    _ => None,
                };
                if let Some((b, up)) = b {
                    if d == 0 {
                        DRAG.store(up, Release);
                        post(Ev::DragStart(b, m.pt.x, m.pt.y));
                    }
                    return LRESULT(1);
                }
                if msg == WM_MOUSEWHEEL {
                    let delta = (m.mouseData >> 16) as i16 as i32;
                    // Touchpads send many small steps; act once per notch.
                    let sum = WHEEL.load(Acquire);
                    let sum = if sum.signum() == delta.signum() { sum + delta } else { delta };
                    WHEEL.store(sum % 120, Release);
                    if let Some(a) = find(if delta > 0 { Key::WheelUp } else { Key::WheelDown }) {
                        if sum.abs() >= 120 {
                            post(Ev::Do(a));
                        }
                        return LRESULT(1);
                    }
                }
            }
        }
    }
    CallNextHookEx(None, code, w, l)
}

unsafe extern "system" fn win_event(_: HWINEVENTHOOK, ev: u32, h: HWND, obj: i32, child: i32, _: u32, _: u32) {
    if obj == OBJID_WINDOW.0 && child == 0 && !h.is_invalid() {
        if ev == EVENT_OBJECT_LOCATIONCHANGE || ev == EVENT_OBJECT_NAMECHANGE {
            // Child controls make most of the noise.
            if GetAncestor(h, GA_ROOT) != h {
                return;
            }
        }
        post(Ev::Win(ev, h.0 as isize));
    }
}

/// The event a main loop waits on besides window messages.
pub fn wake_handle() -> windows::core::Result<HANDLE> {
    let e = unsafe { CreateEventW(None, false, false, None)? };
    WAKE.store(e.0 as isize, Release);
    Ok(e)
}

/// Installs the hooks. Call once, on the main thread of the desktop.
pub fn start() -> windows::core::Result<HANDLE> {
    let e = wake_handle()?;
    unsafe {
        let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
        for (a, b) in [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_NAMECHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ] {
            SetWinEventHook(a, b, None, Some(win_event), 0, 0, flags);
        }
        std::thread::Builder::new()
            .name("input".into())
            .spawn(|| {
                let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                let k = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), None, 0);
                let m = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0);
                if k.is_err() || m.is_err() {
                    super::util::log("input hooks could not be installed");
                }
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                    DispatchMessageW(&msg);
                }
            })
            .map_err(|_| windows::core::Error::from(E_FAIL))?;
        Ok(e)
    }
}
