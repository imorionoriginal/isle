//! Settings. Every field has a default, so a partial or missing file is fine.
use super::keys::{parse_action, parse_chord, Action, Chord};
use super::theme::Theme;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub tiling: Tiling,
    pub look: Look,
    pub theme: Theme,
    pub bar: Bar,
    pub dock: Dock,
    pub terminal: Terminal,
    pub apps: Apps,
    pub wallpaper: Wallpaper,
    /// Only the shortcuts that differ from the defaults. An empty action removes one.
    pub keys: BTreeMap<String, String>,
    pub rules: Vec<Rule>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tiling {
    pub gap_in: i32,
    pub gap_out: i32,
    pub focus_follows_mouse: bool,
    pub scratch_gap: i32,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Look {
    pub animations: bool,
    /// 1.0 is the original tempo; 2.0 is twice as fast.
    pub speed: f32,
    pub glass: bool,
    /// Window sizes glide too, not only their positions.
    pub smooth_resize: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Bar {
    pub show: bool,
    pub owl: bool,
    pub title: bool,
    /// Programs that run in the background.
    pub tray: bool,
    pub tray_pinned: Vec<String>,
    pub city: String,
    pub lyrics: bool,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Dock {
    pub show: bool,
    pub keep_open: bool,
    pub pinned: Vec<String>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Terminal {
    /// Empty: PowerShell 7 if installed, else Windows PowerShell.
    pub shell: String,
    pub font_size: f32,
    pub opacity: f32,
    /// Who the greeting is for. Empty: the name of the Windows account.
    pub name: String,
    pub greeting: bool,
    pub prompt: bool,
    pub scrollback: usize,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Apps {
    pub browser: String,
    pub files: String,
    pub editor: String,
    pub code: String,
    pub assistant: String,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Wallpaper {
    pub folder: String,
    pub current: String,
    /// Play the video that lies beside a picture.
    pub live: bool,
}
/// Matches when every given part is contained in the window's exe, class or title.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Rule {
    pub exe: String,
    pub class: String,
    pub title: String,
    pub float: Option<bool>,
    pub ignore: bool,
    pub workspace: Option<usize>,
}

impl Default for Tiling {
    fn default() -> Self {
        Tiling { gap_in: 6, gap_out: 12, focus_follows_mouse: true, scratch_gap: 30 }
    }
}
impl Default for Look {
    fn default() -> Self {
        Look { animations: true, speed: 1.0, glass: true, smooth_resize: true }
    }
}
impl Default for Bar {
    fn default() -> Self {
        Bar { show: true, owl: true, title: true, tray: true, tray_pinned: vec![], city: String::new(), lyrics: true }
    }
}
impl Default for Dock {
    fn default() -> Self {
        Dock { show: true, keep_open: false, pinned: vec!["isle:terminal".into(), "explorer.exe".into(), "isle:settings".into()] }
    }
}
impl Default for Terminal {
    fn default() -> Self {
        Terminal { shell: String::new(), font_size: 11.0, opacity: 0.66, name: String::new(), greeting: true, prompt: true, scrollback: 10000 }
    }
}
impl Terminal {
    /// The name to show.
    pub fn who(&self) -> String {
        match self.name.trim() {
            "" => account(),
            n => n.to_string(),
        }
    }
}
/// The user name of the account Isle runs under.
pub fn account() -> String {
    ["USERNAME", "USER"].iter().filter_map(|k| std::env::var(k).ok()).map(|n| n.trim().to_string()).find(|n| !n.is_empty()).unwrap_or_else(|| "friend".into())
}
impl Default for Apps {
    fn default() -> Self {
        Apps { browser: "https:".into(), files: "explorer.exe".into(), editor: "notepad.exe".into(), code: "code".into(), assistant: "claude".into() }
    }
}
impl Default for Wallpaper {
    fn default() -> Self {
        Wallpaper { folder: String::new(), current: String::new(), live: true }
    }
}
impl Default for Config {
    fn default() -> Self {
        Config {
            tiling: Default::default(),
            look: Default::default(),
            theme: Default::default(),
            bar: Default::default(),
            dock: Default::default(),
            terminal: Default::default(),
            apps: Default::default(),
            wallpaper: Default::default(),
            keys: BTreeMap::new(),
            rules: vec![
                Rule { title: "Picture in picture".into(), float: Some(true), ..Default::default() },
                Rule { title: "Picture-in-Picture".into(), float: Some(true), ..Default::default() },
                Rule { exe: "taskmgr.exe".into(), float: Some(true), ..Default::default() },
                Rule { exe: "calculatorapp.exe".into(), float: Some(true), ..Default::default() },
            ],
        }
    }
}

/// (shortcut, action, description). The same set as the Hyprland config; what
/// Windows already does with the same keys (Super+V, Super+., Super+L,
/// Super+Shift+S, Super+plus/minus) is left to Windows.
pub const DEFAULT_KEYS: &[(&str, &str, &str)] = &[
    ("Super+Return", "exec isle:terminal", "Terminal"),
    ("Super+T", "exec isle:terminal", ""),
    ("Ctrl+Alt+T", "exec isle:terminal", ""),
    ("Super+E", "exec app:files", "Files"),
    ("Super+W", "exec app:browser", "Browser"),
    ("Super+C", "exec app:code", "Code editor"),
    ("Super+X", "exec app:editor", "Text editor"),
    ("Super+I", "exec isle:settings", "Settings"),
    ("Super+A", "assistant", "Claude panel"),
    ("Super+Q", "close", "Close window"),
    ("Super+Shift+Alt+Q", "kill", "Force close"),
    ("Super+Left", "focus left", "Focus left / right / up / down"),
    ("Super+Right", "focus right", ""),
    ("Super+Up", "focus up", ""),
    ("Super+Down", "focus down", ""),
    ("Super+Shift+Left", "move left", "Move window in a direction"),
    ("Super+Shift+Right", "move right", ""),
    ("Super+Shift+Up", "move up", ""),
    ("Super+Shift+Down", "move down", ""),
    // Not every keyboard has ; and ' as keys of their own.
    ("Super+Alt+Left", "ratio -0.1", "Shrink split"),
    ("Super+Alt+Right", "ratio +0.1", "Grow split"),
    ("Super+Semicolon", "ratio -0.1", ""),
    ("Super+Apostrophe", "ratio +0.1", ""),
    ("Super+Alt+Space", "float", "Float / tile"),
    ("Super+D", "maximize", "Maximize"),
    ("Super+F", "fullscreen", "Fullscreen"),
    ("Super+P", "pin", "Pin floating window"),
    ("Super+S", "scratch", "Scratchpad"),
    ("Ctrl+Super+S", "scratch", ""),
    ("Super+Alt+S", "send scratch", "Send to scratchpad"),
    ("Ctrl+Super+Left", "workspace -1", "Previous / next workspace"),
    ("Ctrl+Super+Right", "workspace +1", ""),
    ("Super+PageUp", "workspace -1", ""),
    ("Super+PageDown", "workspace +1", ""),
    ("Ctrl+Super+Up", "workspace -5", ""),
    ("Ctrl+Super+Down", "workspace +5", ""),
    ("Super+WheelUp", "workspace -1", ""),
    ("Super+WheelDown", "workspace +1", ""),
    ("Super+Shift+PageUp", "send -1", "Send to previous / next workspace"),
    ("Super+Shift+PageDown", "send +1", ""),
    ("Super+Alt+PageUp", "send -1", ""),
    ("Super+Alt+PageDown", "send +1", ""),
    ("Ctrl+Super+Shift+Left", "send -1", ""),
    ("Ctrl+Super+Shift+Right", "send +1", ""),
    ("Super+Shift+WheelUp", "send -1", ""),
    ("Super+Shift+WheelDown", "send +1", ""),
    ("Super+Tab", "launcher", "Search"),
    ("Super+N", "panel", "Quick panel"),
    ("Super+F1", "cheatsheet", "This list"),
    ("Super+Slash", "cheatsheet", ""),
    ("Super+J", "bar", "Hide / show bar"),
    ("Super+Escape", "session", "Power menu"),
    ("Super+K", "exec osk.exe", "On-screen keyboard"),
    ("Super+Shift+C", "pick-color", "Pick a colour"),
    ("Ctrl+Super+T", "wallpaper", "Wallpaper"),
    ("Ctrl+Super+Alt+T", "wallpaper random", "Random wallpaper"),
    ("Super+Shift+N", "media next", "Next track"),
    ("Super+Shift+B", "media previous", "Previous track"),
    ("Super+Shift+P", "media toggle", "Play / pause"),
    ("Super+Shift+M", "media mute", "Mute"),
    ("Super+Alt+M", "media mic", "Mute microphone"),
    ("Super+Shift+L", "sleep", "Sleep"),
    ("Ctrl+Super+R", "reload", "Reload Isle"),
    ("Super+Alt+F1", "pause", "Pause shortcuts (virtual machines, games)"),
    ("Ctrl+Super+Shift+Q", "quit", "Quit Isle"),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Bind {
    pub text: String,
    pub chord: Chord,
    pub action: Action,
    pub action_text: String,
    pub about: String,
}

impl Config {
    pub fn path() -> PathBuf {
        let base = std::env::var_os("APPDATA").or_else(|| std::env::var_os("XDG_CONFIG_HOME")).map(PathBuf::from).unwrap_or_else(|| ".".into());
        base.join("Isle").join("config.toml")
    }
    /// A broken file never stops the desktop: the defaults are used and the error is returned.
    pub fn parse(s: &str) -> (Config, Option<String>) {
        match toml::from_str::<Config>(s) {
            Ok(mut c) => {
                c.sanitize();
                (c, None)
            }
            Err(e) => (Config::default(), Some(e.message().to_string())),
        }
    }
    /// Themes by others, and your own.
    pub fn themes() -> PathBuf {
        Self::path().with_file_name("themes")
    }
    pub fn load(p: &Path) -> (Config, Option<String>) {
        match std::fs::read_to_string(p) {
            Ok(s) => Self::parse(&s),
            Err(_) => (Config::default(), None),
        }
    }
    /// Written next to the file first, so a crash cannot leave half a config.
    pub fn save(&self, p: &Path) -> std::io::Result<()> {
        if let Some(d) = p.parent() {
            std::fs::create_dir_all(d)?;
        }
        let tmp = p.with_extension("tmp");
        std::fs::write(&tmp, toml::to_string_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, p)
    }
    fn sanitize(&mut self) {
        let t = &mut self.tiling;
        t.gap_in = t.gap_in.clamp(0, 60);
        t.gap_out = t.gap_out.clamp(0, 100);
        t.scratch_gap = t.scratch_gap.clamp(0, 300);
        self.look.speed = if self.look.speed.is_finite() { self.look.speed.clamp(0.25, 4.0) } else { 1.0 };
        self.theme.sanitize();
        self.terminal.font_size = self.terminal.font_size.clamp(6.0, 40.0);
        self.terminal.opacity = self.terminal.opacity.clamp(0.0, 1.0);
        self.terminal.scrollback = self.terminal.scrollback.min(200_000);
    }
    fn default_list() -> Vec<(String, String, String)> {
        let mut list: Vec<(String, String, String)> = DEFAULT_KEYS.iter().map(|v| (v.0.into(), v.1.into(), v.2.into())).collect();
        for i in 1..=10usize {
            let about = |s: &str| if i == 1 { s.to_string() } else { String::new() };
            let d = i % 10;
            list.push((format!("Super+{d}"), format!("workspace {i}"), about("Workspace 1 to 10")));
            list.push((format!("Super+Shift+{d}"), format!("send-follow {i}"), about("Move window there and follow")));
            list.push((format!("Super+Alt+{d}"), format!("send {i}"), about("Send window there, stay here")));
        }
        list
    }
    pub fn binds(&self) -> Vec<Bind> {
        let base = Self::default_list();
        let mut list = base.clone();
        for (k, a) in &self.keys {
            let Some(c) = parse_chord(k) else { continue };
            list.retain(|v| parse_chord(&v.0) != Some(c));
            if !a.is_empty() {
                let about = base.iter().find(|v| v.1 == *a && !v.2.is_empty()).map_or(a.clone(), |v| v.2.clone());
                list.push((k.clone(), a.clone(), about));
            }
        }
        list.into_iter()
            .filter_map(|(text, a, about)| Some(Bind { chord: parse_chord(&text)?, action: parse_action(&a)?, action_text: a, text, about }))
            .collect()
    }
    /// Gives `chord` an action; an empty action removes the shortcut. Stores only
    /// what differs from the defaults.
    pub fn set_key(&mut self, chord: &str, action: &str) {
        let Some(c) = parse_chord(chord) else { return };
        self.keys.retain(|k, _| parse_chord(k) != Some(c));
        let base = Self::default_list().into_iter().find(|v| parse_chord(&v.0) == Some(c)).map(|v| v.1).unwrap_or_default();
        if base != action {
            self.keys.insert(chord.into(), action.into());
        }
    }
}

pub fn parse_color(s: &str) -> Option<u32> {
    let h = s.trim().trim_start_matches('#');
    if !h.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let v = u32::from_str_radix(h, 16).ok()?;
    match h.len() {
        6 => Some(v),
        // #rgb
        3 => Some((v >> 8 & 15) * 0x110000 | (v >> 4 & 15) * 0x1100 | (v & 15) * 0x11),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn defaults_all_parse_and_are_unique() {
        let b = Config::default().binds();
        assert_eq!(b.len(), DEFAULT_KEYS.len() + 30);
        for (i, x) in b.iter().enumerate() {
            assert!(b[i + 1..].iter().all(|y| y.chord != x.chord), "{} twice", x.text);
        }
    }
    #[test]
    fn rebinding() {
        let mut c = Config::default();
        c.set_key("Super+Q", "");
        c.set_key("Super+Z", "close");
        let b = c.binds();
        assert!(!b.iter().any(|x| x.text == "Super+Q"));
        assert!(b.iter().any(|x| x.text == "Super+Z" && x.about == "Close window"));
        c.set_key("super+z", "");
        c.set_key("Super+Q", "close");
        assert!(c.keys.is_empty());
    }
    #[test]
    fn partial_and_broken_files() {
        let (c, e) = Config::parse("[tiling]\ngap_in = 900\n");
        assert!(e.is_none());
        assert_eq!((c.tiling.gap_in, c.tiling.gap_out), (60, 12));
        assert!(Config::parse("gap = [").1.is_some());
    }
    #[test]
    fn overrides_and_round_trip() {
        let mut c = Config::default();
        c.keys.insert("Super+Q".into(), "".into());
        c.keys.insert("Super+B".into(), "close".into());
        let b = c.binds();
        assert!(!b.iter().any(|x| x.text == "Super+Q"));
        assert!(b.iter().any(|x| x.text == "Super+B" && x.about == "Close window"));
        assert_eq!(Config::parse(&toml::to_string_pretty(&c).unwrap()).0, c);
    }
}
