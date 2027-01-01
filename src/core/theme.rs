//! Themes: a few colours, how round and how clear things are. Whatever a theme
//! leaves out is worked out from the rest, so one accent is already a theme.
use super::config::parse_color;
use serde::{Deserialize, Serialize, Serializer};
use std::path::Path;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::RwLock;

/// As written in a theme file and under `[theme]` in config.toml.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Theme {
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub author: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub background: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Less important text.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub muted: String,
    /// The one strong colour.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub accent: String,
    /// The accent as light: carets, chosen rows, lit switches.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub light: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub bright: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub alert: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub border_active: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub border_inactive: String,
    /// An installed font. Empty: the one that comes with Isle.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub font: String,
    /// 0 is clear glass, 1 shows nothing behind it.
    #[serde(serialize_with = "short")]
    pub glass: f32,
    /// 0 is square, 1 the usual roundness.
    #[serde(serialize_with = "short")]
    pub corners: f32,
    #[serde(skip_serializing_if = "Ansi::is_empty")]
    pub terminal: Ansi,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ansi {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub text: String,
    /// Black, red, green, yellow, blue, magenta, cyan, white; then the bright ones.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub colors: Vec<String>,
}
impl Ansi {
    fn is_empty(&self) -> bool {
        *self == Ansi::default()
    }
}
fn short<S: Serializer>(v: &f32, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_f64((*v as f64 * 100.0).round() / 100.0)
}
pub const GLASS: f32 = 0.66;
impl Default for Theme {
    fn default() -> Self {
        let none = String::new;
        Theme {
            name: "Isle".into(), author: "Isle".into(), background: none(), text: none(), muted: none(), accent: none(), light: none(), bright: none(), alert: none(),
            border_active: none(), border_inactive: none(), font: none(), glass: GLASS, corners: 1.0, terminal: Ansi::default(),
        }
    }
}

const ACCENT: u32 = 0x9678d8;
const ANSI: [u32; 16] = [
    0x1A1A1A, 0x8383FF, 0x61E1B4, 0x95FAB7, 0x77B5BC, 0x8CA9EE, 0x82D9CA, 0xCFDBCF, 0xB3BCB1, 0xBCB9FF, 0xF8FFF9, 0xFFFFFF, 0xBEE3E1, 0xCED9FF, 0xE7FFF8, 0xDAE4E6,
];

/// A theme with every colour decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub back: u32,
    pub fg: u32,
    pub dim: u32,
    pub accent: u32,
    pub light: u32,
    pub bright: u32,
    pub alert: u32,
    pub border_on: u32,
    pub border_off: u32,
    pub glass: f32,
    pub corners: f32,
    pub term: u32,
    pub ansi: [u32; 16],
}

impl Theme {
    pub fn parse(s: &str) -> Result<Theme, String> {
        // A missing name must not look like the built-in theme.
        #[derive(Deserialize)]
        struct Named {
            name: Option<String>,
            author: Option<String>,
        }
        let mut t: Theme = toml::from_str(s).map_err(|e| e.message().to_string())?;
        let n: Named = toml::from_str(s).map_err(|e| e.message().to_string())?;
        t.name = n.name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| "My theme".into());
        t.author = n.author.unwrap_or_default();
        let all = [&t.background, &t.text, &t.muted, &t.accent, &t.light, &t.bright, &t.alert, &t.border_active, &t.border_inactive, &t.terminal.text];
        if let Some(bad) = all.into_iter().chain(&t.terminal.colors).find(|c| !c.is_empty() && parse_color(c).is_none()) {
            return Err(format!("\"{bad}\" is not a colour like #9678d8"));
        }
        t.sanitize();
        Ok(t)
    }
    pub fn text(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }
    pub fn sanitize(&mut self) {
        self.glass = if self.glass.is_finite() { self.glass.clamp(0.0, 1.0) } else { GLASS };
        self.corners = if self.corners.is_finite() { self.corners.clamp(0.0, 2.0) } else { 1.0 };
        self.terminal.colors.truncate(16);
    }
    /// The file it is saved in.
    pub fn file(&self) -> String {
        let s: String = self.name.to_lowercase().chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
        // Never a device name such as "con".
        format!("{}.theme.toml", if s.is_empty() { "theme" } else { &s })
    }
    pub fn palette(&self) -> Palette {
        let back = parse_color(&self.background).unwrap_or(0x0e0e0e);
        let dark = luma(back) < 0.5;
        let or = |s: &str, d: u32| parse_color(s).unwrap_or(d);
        let fg = or(&self.text, if dark { 0xe2e2e2 } else { 0x232127 });
        let accent = or(&self.accent, ACCENT);
        let ours = accent == ACCENT && dark;
        // On paper light has to be ink.
        let (light, bright) = match dark {
            true if ours => (0xb9a0f4, 0xe9e0ff),
            true => (mix(accent, 0xffffff, 0.35), mix(accent, 0xffffff, 0.8)),
            false => (mix(accent, 0, 0.18), mix(accent, 0, 0.45)),
        };
        let plain = self.text.is_empty() && dark;
        let mut ansi = ANSI;
        for (to, c) in ansi.iter_mut().zip(&self.terminal.colors) {
            *to = or(c, *to);
        }
        Palette {
            back, fg, accent, ansi,
            dim: or(&self.muted, mix(fg, back, 0.132)),
            light: or(&self.light, light),
            bright: or(&self.bright, bright),
            alert: or(&self.alert, if dark { 0xffb4ab } else { 0xb3261e }),
            border_on: or(&self.border_active, mix(back, fg, 0.27)),
            border_off: or(&self.border_inactive, mix(back, fg, 0.08)),
            glass: self.glass,
            corners: self.corners,
            term: or(&self.terminal.text, if plain { 0xcfdbcf } else { fg }),
        }
    }
}

/// The themes that come with Isle, then those in `dir`. A file there with the
/// name of a built-in theme takes its place.
pub fn all(dir: &Path) -> Vec<Theme> {
    let mut v: Vec<Theme> = [
        include_str!("../../themes/isle.toml"), include_str!("../../themes/kintsugi.toml"), include_str!("../../themes/ember.toml"), include_str!("../../themes/tide.toml"),
        include_str!("../../themes/moss.toml"), include_str!("../../themes/rose.toml"), include_str!("../../themes/mono.toml"), include_str!("../../themes/paper.toml"),
    ]
    .iter()
    .filter_map(|s| Theme::parse(s).ok())
    .collect();
    let mut files: Vec<_> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "toml")).collect();
    files.sort();
    for t in files.iter().filter_map(|p| Theme::parse(&std::fs::read_to_string(p).ok()?).ok()) {
        match v.iter_mut().find(|o| o.name.eq_ignore_ascii_case(&t.name)) {
            Some(o) => *o = t,
            None => v.push(t),
        }
    }
    v
}

// ---- the theme in use ----

static NOW: RwLock<Option<(Palette, String)>> = RwLock::new(None);
static SERIAL: AtomicU32 = AtomicU32::new(0);

/// Everything drawn from now on uses this theme.
pub fn apply(t: &Theme) {
    let new = Some((t.palette(), t.font.trim().to_string()));
    let mut n = NOW.write().unwrap_or_else(|p| p.into_inner());
    if *n != new {
        *n = new;
        SERIAL.fetch_add(1, Release);
    }
}
pub fn now() -> Palette {
    match &*NOW.read().unwrap_or_else(|p| p.into_inner()) {
        Some(p) => p.0,
        None => Theme::default().palette(),
    }
}
pub fn font() -> String {
    NOW.read().unwrap_or_else(|p| p.into_inner()).as_ref().map(|p| p.1.clone()).unwrap_or_default()
}
/// Changes with the theme.
pub fn serial() -> u32 {
    SERIAL.load(Acquire)
}

// ---- colours ----

fn parts(c: u32) -> [f32; 3] {
    [16, 8, 0].map(|s| (c >> s & 255) as f32 / 255.0)
}
fn whole(p: [f32; 3]) -> u32 {
    p.iter().fold(0, |c, v| c << 8 | (v.clamp(0.0, 1.0) * 255.0).round() as u32)
}
pub fn mix(a: u32, b: u32, t: f32) -> u32 {
    let (a, b) = (parts(a), parts(b));
    whole(std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t))
}
pub fn luma(c: u32) -> f32 {
    let [r, g, b] = parts(c);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}
pub fn hex(c: u32) -> String {
    format!("#{c:06x}")
}
/// Hue in degrees, saturation and lightness from 0 to 1.
pub fn hsl(c: u32) -> (f32, f32, f32) {
    let [r, g, b] = parts(c);
    let (hi, lo) = (r.max(g).max(b), r.min(g).min(b));
    let (l, d) = ((hi + lo) / 2.0, hi - lo);
    if d < 1e-5 {
        return (0.0, 0.0, l);
    }
    let h = if hi == r { (g - b) / d } else if hi == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
    ((h * 60.0).rem_euclid(360.0), d / (1.0 - (2.0 * l - 1.0).abs()).max(1e-5), l)
}
pub fn from_hsl(h: f32, s: f32, l: f32) -> u32 {
    let (h, a) = (h.rem_euclid(360.0) / 30.0, s.clamp(0.0, 1.0) * l.min(1.0 - l));
    whole([0.0, 8.0, 4.0].map(|n: f32| {
        let k = (n + h) % 12.0;
        l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    }))
}
/// Carries the violet of Isle's own pictures over to an accent.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tint {
    turn: f32,
    strength: f32,
}
impl Tint {
    /// None when the pictures already fit.
    pub fn to(accent: u32) -> Option<Tint> {
        let (own, new) = (hsl(ACCENT), hsl(accent));
        (accent != ACCENT).then_some(Tint { turn: new.0 - own.0, strength: if new.1 < 0.03 { 0.0 } else { (new.1 / own.1).clamp(0.0, 1.3) } })
    }
    pub fn dye(&self, c: u32) -> u32 {
        let (h, s, l) = hsl(c);
        from_hsl(h + self.turn, s * self.strength, l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn built_in_look_did_not_change() {
        let p = Theme::default().palette();
        assert_eq!((p.back, p.fg, p.dim, p.accent), (0x0e0e0e, 0xe2e2e2, 0xc6c6c6, 0x9678d8));
        assert_eq!((p.light, p.bright, p.alert), (0xb9a0f4, 0xe9e0ff, 0xffb4ab));
        assert_eq!((p.border_on, p.border_off, p.term, p.ansi), (0x474747, 0x1f1f1f, 0xcfdbcf, ANSI));
        assert_eq!(all(Path::new("nowhere"))[0], Theme::default());
    }
    #[test]
    fn every_built_in_theme_is_readable() {
        let v = all(Path::new("nowhere"));
        assert_eq!(v.len(), 8);
        for t in v {
            let p = t.palette();
            let far = |a: u32, b: u32, d: f32| assert!((luma(a) - luma(b)).abs() > d, "{} {a:06x} {b:06x}", t.name);
            far(p.fg, p.back, 0.6);
            far(p.dim, p.back, 0.5);
            far(p.light, p.back, 0.35);
            far(p.bright, p.back, 0.5);
            far(p.term, p.back, 0.5);
            far(p.ansi[15], p.back, 0.5);
        }
    }
    #[test]
    fn one_colour_is_a_theme() {
        let t = Theme::parse("accent = '#3a8fb7'").unwrap();
        assert_eq!((t.name.as_str(), t.palette().accent, t.palette().back), ("My theme", 0x3a8fb7, 0x0e0e0e));
        assert!(luma(t.palette().light) > luma(t.palette().accent));
        // Light goes the other way on a bright background.
        let t = Theme::parse("background = '#ffffff'\naccent = '#3a8fb7'").unwrap();
        assert!(luma(t.palette().light) < luma(t.palette().accent));
        assert!(luma(t.palette().fg) < 0.3);
    }
    #[test]
    fn bad_themes_say_why() {
        assert!(Theme::parse("accent = 'violet'").unwrap_err().contains("violet"));
        assert!(Theme::parse("accent = ").is_err());
        assert!(Theme::parse("glass = 'x'").is_err());
        assert!(Theme::parse("[terminal]\ncolors = ['#123', '#12']").unwrap_err().contains("\"#12\""));
        assert_eq!(parse_color("#1af"), Some(0x11aaff));
        assert_eq!(parse_color("+12345"), None);
        let t = Theme::parse("glass = 9.0\ncorners = -1.0").unwrap();
        assert_eq!((t.glass, t.corners), (1.0, 0.0));
    }
    #[test]
    fn shared_text_comes_back_the_same() {
        for t in all(Path::new("nowhere")) {
            assert_eq!(Theme::parse(&t.text()).unwrap(), t);
        }
        assert!(!Theme::default().text().contains("accent"));
    }
    #[test]
    fn file_names_are_safe() {
        let f = |n: &str| Theme { name: n.into(), ..Default::default() }.file();
        assert_eq!(f("My Theme!"), "my-theme.theme.toml");
        assert_eq!(f("..\\..\\x"), "x.theme.toml");
        assert_eq!(f("///"), "theme.theme.toml");
    }
    #[test]
    fn hsl_there_and_back() {
        for c in [0x9678d8, 0x000000, 0xffffff, 0x808080, 0xff0000, 0x12ab9f, 0xc9963c] {
            let (h, s, l) = hsl(c);
            let b = from_hsl(h, s, l);
            for i in [0, 8, 16] {
                assert!(((c >> i & 255) as i32 - (b >> i & 255) as i32).abs() <= 1, "{c:06x} {b:06x}");
            }
        }
    }
    #[test]
    fn pictures_follow_the_accent() {
        assert_eq!(Tint::to(ACCENT), None);
        let gold = Tint::to(0xc9963c).unwrap().dye(0x9678d8);
        assert!((hsl(gold).0 - hsl(0xc9963c).0).abs() < 2.0);
        let grey = Tint::to(0x8c8c8c).unwrap().dye(0x9678d8);
        assert!(hsl(grey).1 < 0.01);
    }
}
