//! Slow things, each on its own thread: sound, battery, music, weather, lyrics, icons.
use super::events::{post, Ev};
use super::gfx::Pixels;
use super::util::*;
use crate::core::lyrics::{self, Line};
use crate::core::weather::{self, Weather};
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::Uri;
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;
use windows::Web::Http::HttpClient;
use windows::Win32::Foundation::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::Networking::NetworkListManager::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Power::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Shell::*;

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Status {
    pub volume: f32,
    pub muted: bool,
    pub mic_muted: bool,
    pub battery: Option<u8>,
    pub charging: bool,
    pub online: bool,
    pub cpu: f32,
    pub memory: f32,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    /// Position when `at` (our clock, ms) was read.
    pub pos_ms: f64,
    pub at: f64,
    pub duration_s: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct AppItem {
    pub name: String,
    /// What to open: `shell:AppsFolder\...` or an `isle:` name.
    pub id: String,
}

#[derive(Debug)]
pub enum Update {
    Status(Status),
    Level(f32),
    Media(Option<Media>),
    Art(Option<Pixels>),
    Weather(Weather),
    Lyrics(String, Vec<Line>),
    Apps(Vec<AppItem>),
    Icon(String, Option<Pixels>),
}

pub enum Cmd {
    Volume(f32),
    VolumeBy(f32),
    Mute,
    Mic,
}

pub struct Services {
    sound: Sender<Cmd>,
    media: Sender<&'static str>,
    web: Sender<Web>,
    icons: Sender<String>,
    thumbs: Sender<String>,
}
enum Web {
    Weather(String),
    Lyrics { title: String, artist: String, duration: f64 },
}

static PLAYING: AtomicBool = AtomicBool::new(false);

fn thread<T: Send + 'static>(name: &str, f: impl Fn(Receiver<T>) + Send + 'static) -> Sender<T> {
    let (tx, rx) = channel();
    let r = std::thread::Builder::new().name(name.into()).spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        f(rx)
    });
    if let Err(e) = r {
        log(format!("thread: {e}"));
    }
    tx
}

impl Services {
    pub fn start() -> Services {
        let s = Services { sound: thread("status", status_loop), media: thread("media", media_loop), web: thread("web", web_loop), icons: thread("icons", icon_loop), thumbs: thread("thumbs", thumb_loop) };
        thread::<()>("apps", |_| post(Ev::Service(Update::Apps(list_apps()))));
        s
    }
    pub fn sound(&self, c: Cmd) {
        let _ = self.sound.send(c);
    }
    pub fn media(&self, c: &'static str) {
        match c {
            "mute" => self.sound(Cmd::Mute),
            "mic" => self.sound(Cmd::Mic),
            _ => {
                let _ = self.media.send(c);
            }
        }
    }
    pub fn weather(&self, city: &str) {
        let _ = self.web.send(Web::Weather(city.into()));
    }
    pub fn lyrics(&self, m: &Media) {
        let _ = self.web.send(Web::Lyrics { title: m.title.clone(), artist: m.artist.clone(), duration: m.duration_s });
    }
    /// A small version of a wallpaper; arrives as an icon under its path.
    pub fn thumb(&self, path: String) {
        let _ = self.thumbs.send(path);
    }
    pub fn icon(&self, key: &str) {
        let _ = self.icons.send(key.into());
    }
}

struct Sound {
    out: Option<(IAudioEndpointVolume, IAudioMeterInformation)>,
    mic: Option<IAudioEndpointVolume>,
}
fn sound() -> Sound {
    unsafe {
        let Ok(e) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) else { return Sound { out: None, mic: None } };
        let dev = |flow| e.GetDefaultAudioEndpoint(flow, eConsole).ok();
        Sound {
            out: dev(eRender).and_then(|d| Some((d.Activate(CLSCTX_ALL, None).ok()?, d.Activate(CLSCTX_ALL, None).ok()?))),
            mic: dev(eCapture).and_then(|d| d.Activate(CLSCTX_ALL, None).ok()),
        }
    }
}
fn cpu_times() -> (u64, u64) {
    let (mut i, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    unsafe {
        let _ = GetSystemTimes(Some(&mut i), Some(&mut k), Some(&mut u));
    }
    let f = |t: FILETIME| (t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64;
    (f(i), f(k) + f(u))
}

fn status_loop(rx: Receiver<Cmd>) {
    let mut snd = sound();
    let mut st = Status::default();
    let mut sent = None;
    let mut slow = Instant::now() - Duration::from_secs(60);
    let mut dev = Instant::now();
    let mut cpu = cpu_times();
    let mut quiet = true;
    let net: Option<INetworkListManager> = unsafe { CoCreateInstance(&NetworkListManager, None, CLSCTX_ALL) }.ok();
    loop {
        let playing = PLAYING.load(Acquire);
        // A level meter needs a quick pace; otherwise four looks a second are plenty.
        let cmd = rx.recv_timeout(Duration::from_millis(if playing { 50 } else { 250 }));
        if matches!(cmd, Err(std::sync::mpsc::RecvTimeoutError::Disconnected)) {
            return;
        }
        unsafe {
            if let Some((v, _)) = &snd.out {
                let null = std::ptr::null();
                match &cmd {
                    Ok(Cmd::Volume(x)) => {
                        let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), null);
                    }
                    Ok(Cmd::VolumeBy(d)) => {
                        let now = v.GetMasterVolumeLevelScalar().unwrap_or(0.0);
                        let _ = v.SetMasterVolumeLevelScalar((now + d).clamp(0.0, 1.0), null);
                    }
                    Ok(Cmd::Mute) => {
                        let _ = v.SetMute(!v.GetMute().unwrap_or_default().as_bool(), null);
                    }
                    _ => {}
                }
            }
            if let (Ok(Cmd::Mic), Some(m)) = (&cmd, &snd.mic) {
                let _ = m.SetMute(!m.GetMute().unwrap_or_default().as_bool(), std::ptr::null());
            }
            if let Some((v, meter)) = &snd.out {
                st.volume = (v.GetMasterVolumeLevelScalar().unwrap_or(0.0) * 100.0).round() / 100.0;
                st.muted = v.GetMute().unwrap_or_default().as_bool();
                if playing {
                    post(Ev::Service(Update::Level(meter.GetPeakValue().unwrap_or(0.0))));
                    quiet = false;
                } else if !quiet {
                    post(Ev::Service(Update::Level(0.0)));
                    quiet = true;
                }
            }
            st.mic_muted = snd.mic.as_ref().is_some_and(|m| m.GetMute().unwrap_or_default().as_bool());
            if dev.elapsed() > Duration::from_secs(3) {
                dev = Instant::now(); // headphones may have been plugged in
                snd = sound();
            }
            if slow.elapsed() > Duration::from_secs(2) {
                slow = Instant::now();
                let mut p = SYSTEM_POWER_STATUS::default();
                if GetSystemPowerStatus(&mut p).is_ok() {
                    st.battery = (p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100).then_some(p.BatteryLifePercent);
                    st.charging = p.ACLineStatus == 1;
                }
                let n = cpu_times();
                let (idle, all) = (n.0.wrapping_sub(cpu.0), n.1.wrapping_sub(cpu.1));
                cpu = n;
                if all > 0 {
                    st.cpu = ((1.0 - idle as f32 / all as f32).clamp(0.0, 1.0) * 100.0).round() / 100.0;
                }
                let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
                if GlobalMemoryStatusEx(&mut m).is_ok() {
                    st.memory = m.dwMemoryLoad as f32 / 100.0;
                }
                st.online = net.as_ref().is_none_or(|n| n.IsConnectedToInternet().is_ok_and(|v| v.as_bool()));
            }
        }
        if sent.as_ref() != Some(&st) {
            sent = Some(st.clone());
            post(Ev::Service(Update::Status(st.clone())));
        }
    }
}

fn media_loop(rx: Receiver<&'static str>) {
    let mut last: Option<Media> = None;
    let mut manager: Option<GlobalSystemMediaTransportControlsSessionManager> = None;
    loop {
        let cmd = match rx.recv_timeout(Duration::from_millis(800)) {
            Ok(c) => Some(c),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => None,
            Err(_) => return,
        };
        if manager.is_none() {
            manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|a| a.join()).ok();
        }
        let session = manager.as_ref().and_then(|m| m.GetCurrentSession().ok());
        if let (Some(c), Some(s)) = (cmd, &session) {
            let _ = match c {
                "next" => s.TrySkipNextAsync().and_then(|a| a.join()),
                "previous" => s.TrySkipPreviousAsync().and_then(|a| a.join()),
                _ => s.TryTogglePlayPauseAsync().and_then(|a| a.join()),
            };
            std::thread::sleep(Duration::from_millis(120));
        }
        let read = || -> Result<(Media, GlobalSystemMediaTransportControlsSessionMediaProperties)> {
            let s = session.as_ref().ok_or_else(|| Error::from(E_FAIL))?;
            let p = s.TryGetMediaPropertiesAsync()?.join()?;
            let t = s.GetTimelineProperties()?;
            let playing = s.GetPlaybackInfo()?.PlaybackStatus()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
            let mut pos = t.Position()?.Duration as f64 / 1e4;
            if playing {
                // The app reports its position only now and then.
                let ft = unsafe { GetSystemTimeAsFileTime() };
                let now = ((ft.dwHighDateTime as i64) << 32) | ft.dwLowDateTime as i64;
                let age = (now - t.LastUpdatedTime()?.UniversalTime) as f64 / 1e4;
                if (0.0..3.6e6).contains(&age) {
                    pos += age;
                }
            }
            Ok((Media { title: p.Title()?.to_string(), artist: p.Artist()?.to_string(), playing, pos_ms: pos, at: now_ms(), duration_s: (t.EndTime()?.Duration - t.StartTime()?.Duration) as f64 / 1e7 }, p))
        };
        match read() {
            Ok((m, p)) if !m.title.is_empty() => {
                PLAYING.store(m.playing, Release);
                let new_song = last.as_ref().is_none_or(|l| l.title != m.title || l.artist != m.artist);
                let drift = last.as_ref().is_none_or(|l| {
                    let expect = l.pos_ms + if l.playing { m.at - l.at } else { 0.0 };
                    l.playing != m.playing || (expect - m.pos_ms).abs() > 400.0 || (l.duration_s - m.duration_s).abs() > 0.5
                });
                if new_song || drift {
                    last = Some(m.clone());
                    post(Ev::Service(Update::Media(Some(m))));
                }
                if new_song {
                    post(Ev::Service(Update::Art(cover(&p).ok().flatten())));
                }
            }
            _ => {
                PLAYING.store(false, Release);
                if last.take().is_some() {
                    post(Ev::Service(Update::Media(None)));
                }
            }
        }
    }
}
fn cover(p: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Result<Option<Pixels>> {
    let s = p.Thumbnail()?.OpenReadAsync()?.join()?;
    let n = s.Size()? as u32;
    let r = DataReader::CreateDataReader(&s)?;
    r.LoadAsync(n)?.join()?;
    let mut b = vec![0u8; n as usize];
    r.ReadBytes(&mut b)?;
    Ok(decode_image(&b, 128))
}

fn get(url: &str) -> Result<String> {
    let c = HttpClient::new()?;
    c.DefaultRequestHeaders()?.UserAgent()?.TryParseAdd(&HSTRING::from("isle-desktop/0.1"))?;
    Ok(c.GetStringAsync(&Uri::CreateUri(&HSTRING::from(url))?)?.join()?.to_string())
}
fn web_loop(rx: Receiver<Web>) {
    while let Ok(w) = rx.recv() {
        match w {
            // An empty city lets the service guess from the connection.
            Web::Weather(city) => match get(&format!("https://wttr.in/{}?format=j1", lyrics::urlencode(&city))) {
                Ok(s) => {
                    if let Some(w) = weather::parse(&s) {
                        post(Ev::Service(Update::Weather(w)));
                    }
                }
                Err(e) => log(format!("weather: {}", e.message())),
            },
            Web::Lyrics { title, artist, duration } => {
                let u = format!("https://lrclib.net/api/search?track_name={}&artist_name={}", lyrics::urlencode(&lyrics::clean_title(&title)), lyrics::urlencode(&artist));
                let l = get(&u).map(|s| lyrics::from_search_json(&s, duration)).unwrap_or_default();
                post(Ev::Service(Update::Lyrics(title, l)));
            }
        }
    }
}

fn icon_loop(rx: Receiver<String>) {
    while let Ok(k) = rx.recv() {
        let p = icon_of(&k, 96);
        post(Ev::Service(Update::Icon(k, p)));
    }
}

fn thumb_loop(rx: Receiver<String>) {
    let mut done = std::collections::HashSet::new();
    while let Ok(k) = rx.recv() {
        if done.insert(k.clone()) {
            let p = load_image(&k, 640);
            post(Ev::Service(Update::Icon(k, p)));
        }
    }
}

fn list_apps() -> Vec<AppItem> {
    let mut v = vec![
        AppItem { name: "Terminal".into(), id: "isle:terminal".into() },
        AppItem { name: "Settings".into(), id: "isle:settings".into() },
    ];
    unsafe {
        let run = || -> Result<Vec<AppItem>> {
            let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
            let e: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
            let mut out = vec![];
            loop {
                let mut one = [None];
                let mut n = 0;
                if e.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                    return Ok(out);
                }
                let Some(i) = &one[0] else { continue };
                let text = |k| -> Option<String> {
                    let p: PWSTR = i.GetDisplayName(k).ok()?;
                    let s = p.to_string().ok();
                    CoTaskMemFree(Some(p.0 as _));
                    s
                };
                if let (Some(name), Some(id)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING)) {
                    out.push(AppItem { name, id: format!("shell:AppsFolder\\{id}") });
                }
            }
        };
        match run() {
            Ok(mut o) => {
                o.sort_by_key(|a| a.name.to_lowercase());
                v.append(&mut o);
            }
            Err(e) => log(format!("app list: {}", e.message())),
        }
    }
    v
}
