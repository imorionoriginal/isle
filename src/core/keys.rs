//! Shortcut and action parsing ("Super+Shift+Left" -> "move left").
use super::layout::Dir;

pub const SUPER: u8 = 1;
pub const CTRL: u8 = 2;
pub const ALT: u8 = 4;
pub const SHIFT: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    /// Windows virtual key code.
    Vk(u16),
    /// Punctuation: the key depends on the keyboard layout.
    Char(char),
    WheelUp,
    WheelDown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Chord {
    pub mods: u8,
    pub key: Key,
}

const NAMED: &[(&str, u16)] = &[
    ("return", 0x0D), ("enter", 0x0D), ("tab", 0x09), ("space", 0x20), ("escape", 0x1B), ("esc", 0x1B),
    ("backspace", 0x08), ("delete", 0x2E), ("insert", 0x2D), ("home", 0x24), ("end", 0x23),
    ("pageup", 0x21), ("pagedown", 0x22), ("left", 0x25), ("up", 0x26), ("right", 0x27), ("down", 0x28),
    ("print", 0x2C),
];
const CHARS: &[(&str, char)] = &[
    ("period", '.'), ("comma", ','), ("slash", '/'), ("backslash", '\\'), ("minus", '-'), ("equal", '='),
    ("semicolon", ';'), ("apostrophe", '\''), ("bracketleft", '['), ("bracketright", ']'),
];

pub fn parse_chord(s: &str) -> Option<Chord> {
    let mut mods = 0;
    let mut key = None;
    for part in s.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        let m = match part.as_str() {
            "super" | "win" => SUPER,
            "ctrl" | "control" => CTRL,
            "alt" => ALT,
            "shift" => SHIFT,
            _ => 0,
        };
        if m != 0 {
            mods |= m;
            continue;
        }
        if key.is_some() {
            return None;
        }
        key = Some(parse_key(&part)?);
    }
    Some(Chord { mods, key: key? })
}

/// The opposite of `parse_chord`.
pub fn chord_text(c: Chord) -> String {
    let mut s = String::new();
    for (bit, name) in [(CTRL, "Ctrl+"), (SUPER, "Super+"), (SHIFT, "Shift+"), (ALT, "Alt+")] {
        if c.mods & bit != 0 {
            s += name;
        }
    }
    let cap = |n: &str| match n {
        "pageup" => "PageUp".into(),
        "pagedown" => "PageDown".into(),
        "bracketleft" => "BracketLeft".into(),
        "bracketright" => "BracketRight".into(),
        _ => n[..1].to_uppercase() + &n[1..],
    };
    s + &match c.key {
        Key::WheelUp => "WheelUp".to_string(),
        Key::WheelDown => "WheelDown".to_string(),
        Key::Char(ch) => CHARS.iter().find(|v| v.1 == ch).map_or(ch.to_string(), |v| cap(v.0)),
        Key::Vk(vk) => match NAMED.iter().find(|v| v.1 == vk) {
            Some(v) => cap(v.0),
            None if (0x70..=0x87).contains(&vk) => format!("F{}", vk - 0x6F),
            None => char::from_u32(vk as u32).filter(|c| c.is_ascii_alphanumeric()).map_or(String::new(), |c| c.to_string()),
        },
    }
}

fn parse_key(p: &str) -> Option<Key> {
    if let Some(v) = NAMED.iter().find(|v| v.0 == p) {
        return Some(Key::Vk(v.1));
    }
    if let Some(v) = CHARS.iter().find(|v| v.0 == p) {
        return Some(Key::Char(v.1));
    }
    match p {
        "wheelup" => return Some(Key::WheelUp),
        "wheeldown" => return Some(Key::WheelDown),
        _ => {}
    }
    let mut c = p.chars();
    let first = c.next()?;
    if c.next().is_none() {
        return Some(if first.is_ascii_alphanumeric() { Key::Vk(first.to_ascii_uppercase() as u16) } else { Key::Char(first) });
    }
    let n: u16 = p.strip_prefix('f')?.parse().ok()?;
    (1..=24).contains(&n).then_some(Key::Vk(0x6F + n))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    Focus(Dir),
    Move(Dir),
    Workspace(usize),
    WorkspaceBy(i32),
    Send(usize),
    SendFollow(usize),
    SendBy(i32),
    Scratch,
    SendScratch,
    Close,
    Kill,
    Float,
    Maximize,
    Fullscreen,
    Pin,
    Ratio(f32),
    Launcher,
    Panel,
    Session,
    Cheatsheet,
    Wallpaper,
    RandomWallpaper,
    BarToggle,
    PickColor,
    Assistant,
    Media(&'static str),
    Lock,
    Sleep,
    Reload,
    Quit,
    Pause,
    Exec(String),
    Theme(String),
}

pub fn parse_action(s: &str) -> Option<Action> {
    let s = s.trim();
    let (head, rest) = s.split_once(' ').unwrap_or((s, ""));
    let rest = rest.trim();
    let dir = |d: &str| {
        Some(match d {
            "left" => Dir::Left,
            "right" => Dir::Right,
            "up" => Dir::Up,
            "down" => Dir::Down,
            _ => return None,
        })
    };
    let ws = |t: &str| t.parse::<usize>().ok().filter(|n| (1..=10).contains(n));
    let signed = |t: &str| (t.starts_with('+') || t.starts_with('-')).then(|| t.parse::<i32>().ok()).flatten();
    Some(match head {
        "focus" => Action::Focus(dir(rest)?),
        "move" => Action::Move(dir(rest)?),
        "workspace" => match signed(rest) {
            Some(n) => Action::WorkspaceBy(n),
            None => Action::Workspace(ws(rest)?),
        },
        "send" => match signed(rest) {
            Some(n) => Action::SendBy(n),
            None if rest == "scratch" => Action::SendScratch,
            None => Action::Send(ws(rest)?),
        },
        "send-follow" => Action::SendFollow(ws(rest)?),
        "scratch" => Action::Scratch,
        "close" => Action::Close,
        "kill" => Action::Kill,
        "float" => Action::Float,
        "maximize" => Action::Maximize,
        "fullscreen" => Action::Fullscreen,
        "pin" => Action::Pin,
        "ratio" => Action::Ratio(rest.parse().ok()?),
        "launcher" => Action::Launcher,
        "panel" => Action::Panel,
        "session" => Action::Session,
        "cheatsheet" => Action::Cheatsheet,
        "wallpaper" if rest == "random" => Action::RandomWallpaper,
        "wallpaper" => Action::Wallpaper,
        "bar" => Action::BarToggle,
        "pick-color" => Action::PickColor,
        "assistant" => Action::Assistant,
        "media" => Action::Media(match rest {
            "next" => "next",
            "previous" => "previous",
            "toggle" => "toggle",
            "mute" => "mute",
            "mic" => "mic",
            _ => return None,
        }),
        "lock" => Action::Lock,
        "sleep" => Action::Sleep,
        "reload" => Action::Reload,
        "quit" => Action::Quit,
        "pause" => Action::Pause,
        "exec" if !rest.is_empty() => Action::Exec(rest.to_string()),
        "theme" if !rest.is_empty() => Action::Theme(rest.to_string()),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chord_text_round_trip() {
        for (k, ..) in crate::core::config::DEFAULT_KEYS {
            let c = parse_chord(k).unwrap();
            assert_eq!(parse_chord(&chord_text(c)), Some(c), "{k}");
        }
        assert_eq!(chord_text(parse_chord("super+shift+pageup").unwrap()), "Super+Shift+PageUp");
    }
    #[test]
    fn chords() {
        assert_eq!(parse_chord("Super+Shift+1"), Some(Chord { mods: SUPER | SHIFT, key: Key::Vk(0x31) }));
        assert_eq!(parse_chord("super + q").unwrap().key, Key::Vk(0x51));
        assert_eq!(parse_chord("Alt+F4").unwrap().key, Key::Vk(0x73));
        assert_eq!(parse_chord("Super+Slash").unwrap().key, Key::Char('/'));
        assert_eq!(parse_chord("Super+Q+W"), None);
        assert_eq!(parse_chord("Super"), None);
        assert_eq!(parse_chord("Super+Nope"), None);
    }
    #[test]
    fn actions() {
        assert_eq!(parse_action("workspace 10"), Some(Action::Workspace(10)));
        assert_eq!(parse_action("workspace -5"), Some(Action::WorkspaceBy(-5)));
        assert_eq!(parse_action("workspace 11"), None);
        assert_eq!(parse_action("send scratch"), Some(Action::SendScratch));
        assert_eq!(parse_action("exec wt.exe -d ."), Some(Action::Exec("wt.exe -d .".into())));
        assert_eq!(parse_action("exec"), None);
        assert_eq!(parse_action("theme Kintsugi"), Some(Action::Theme("Kintsugi".into())));
        assert_eq!(parse_action("theme"), None);
    }
}
