//! The shells the terminal offers, and how each one is started.
use super::util::*;
use crate::core::config::Config;
use alacritty_terminal::tty;
use std::path::{Path, PathBuf};
use windows::core::*;
use windows::Win32::System::Registry::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Power,
    Cmd,
    Other,
}
#[derive(Clone, PartialEq)]
pub struct Shell {
    pub name: String,
    pub program: String,
    pub args: Vec<String>,
    pub kind: Kind,
}
fn shell(name: &str, program: String, args: &[&str], kind: Kind) -> Shell {
    Shell { name: name.into(), program, args: args.iter().map(|a| a.to_string()).collect(), kind }
}

/// Marks in the text that the terminal draws something for.
pub const GREET: char = '\u{E7F0}';
/// Starts a line whose home folder is shown as ~.
pub const HOME: char = '\u{E7F1}';
pub const LOGO: char = '\u{E7F2}';
/// The black hole alone; as many marks as it is lines high.
pub const HOLE: char = '\u{E7F3}';

/// What is installed; the shell from the settings comes first.
pub fn all(cfg: &Config) -> Vec<Shell> {
    let pf = std::env::var("ProgramFiles").unwrap_or_default();
    let seven = format!("{pf}\\PowerShell\\7\\pwsh.exe");
    let has = |p: &str| Path::new(p).exists();
    let mut v = vec![if has(&seven) { shell("PowerShell", seven, &[], Kind::Power) } else { shell("PowerShell", "powershell.exe".into(), &[], Kind::Power) }, shell("Command Prompt", "cmd.exe".into(), &[], Kind::Cmd)];
    let bash = format!("{pf}\\Git\\bin\\bash.exe");
    if has(&bash) {
        v.push(shell("Git Bash", bash, &["-l", "-i"], Kind::Other));
    }
    if reg(HKEY_CURRENT_USER, "Software\\Microsoft\\Windows\\CurrentVersion\\Lxss", "DefaultDistribution").is_some() {
        v.push(shell("Linux", "wsl.exe".into(), &["~"], Kind::Other));
    }
    let own = cfg.terminal.shell.trim();
    if !own.is_empty() {
        let stem = |p: &str| Path::new(p).file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        // A path may contain spaces, so the whole is tried first.
        let (program, args) = if has(own) { (own, "") } else { own.split_once(' ').unwrap_or((own, "")) };
        let s = stem(program);
        let same = v.iter().position(|x| args.is_empty() && !program.contains('\\') && stem(&x.program) == s);
        let first = match same {
            Some(i) => v.remove(i),
            None => {
                let kind = match s.as_str() {
                    "powershell" | "pwsh" => Kind::Power,
                    "cmd" => Kind::Cmd,
                    _ => Kind::Other,
                };
                Shell { name: s, program: program.into(), args: args.split_whitespace().map(String::from).collect(), kind }
            }
        };
        v.insert(0, first);
    }
    v
}

pub fn reg(root: HKEY, key: &str, value: &str) -> Option<String> {
    let (key, value) = (HSTRING::from(key), HSTRING::from(value));
    unsafe {
        let mut n = 0u32;
        RegGetValueW(root, &key, &value, RRF_RT_REG_SZ, None, None, Some(&mut n)).ok().ok()?;
        let mut b = vec![0u16; n as usize / 2 + 1];
        n = b.len() as u32 * 2;
        RegGetValueW(root, &key, &value, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as _), Some(&mut n)).ok().ok()?;
        b.truncate(b.iter().position(|c| *c == 0).unwrap_or(b.len()));
        Some(String::from_utf16_lossy(&b))
    }
}

/// PATH as it is now. Isle may have been running since before a program was installed,
/// and some installers do not add their folder at all.
fn path(bin: &Path) -> String {
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let all = [
        bin.display().to_string(),
        std::env::var("PATH").unwrap_or_default(),
        reg(HKEY_LOCAL_MACHINE, "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment", "Path").unwrap_or_default(),
        reg(HKEY_CURRENT_USER, "Environment", "Path").unwrap_or_default(),
        format!("{home}\\.local\\bin;{}\\npm", std::env::var("APPDATA").unwrap_or_default()),
    ]
    .join(";");
    let mut seen = std::collections::HashSet::new();
    let kept: Vec<&str> = all.split(';').map(str::trim).filter(|p| !p.is_empty() && seen.insert(p.trim_end_matches('\\').to_lowercase())).collect();
    kept.join(";")
}

fn put(p: PathBuf, b: &[u8]) {
    // Another terminal may have it open; the same content needs no writing.
    if std::fs::read(&p).is_ok_and(|o| o == b) {
        return;
    }
    let r = p.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|_| std::fs::write(&p, b));
    if let Err(e) = r {
        log(format!("terminal: {}: {e}", p.display()));
    }
}

/// Writes the files the shells load and returns their folder.
fn files() -> PathBuf {
    let dir = Config::path().with_file_name("shell");
    macro_rules! module {
        ($($f:literal),*) => { $(put(dir.join("modules\\PSReadLine").join($f), include_bytes!(concat!("../../assets/psreadline/", $f)));)* };
    }
    module!("License.txt", "Microsoft.PowerShell.Pager.dll", "Microsoft.PowerShell.PSReadLine2.dll", "PSReadLine.format.ps1xml", "PSReadLine.psd1", "PSReadLine.psm1", "System.Runtime.InteropServices.RuntimeInformation.dll", "net462/Microsoft.PowerShell.PSReadLine.Polyfiller.dll", "net6plus/Microsoft.PowerShell.PSReadLine.Polyfiller.dll");
    // Windows PowerShell only recognizes UTF-8 by its mark.
    put(dir.join("shell.ps1"), format!("\u{feff}{}", include_str!("shell.ps1")).as_bytes());
    put(dir.join("shell.cmd"), include_str!("shell.cmd").replace('\n', "\r\n").as_bytes());
    put(dir.join("greeting.txt"), format!("{GREET}{}", "\r\n".repeat(15)).as_bytes());
    put(dir.join("bin\\fastfetch.cmd"), b"@\"%ISLE_EXE%\" fetch\r\n");
    put(dir.join("bin\\ai.cmd"), b"@\"%ISLE_AI%\\python\\python.exe\" -X utf8 \"%ISLE_AI%\\ai.py\" %*\r\n");
    dir
}

pub fn options(sh: &Shell, cfg: &Config, greet: bool, command: Option<&str>) -> tty::Options {
    let dir = files();
    let mut o = tty::Options { working_directory: std::env::var_os("USERPROFILE").map(Into::into), escape_args: true, ..Default::default() };
    let exe = self_exe();
    let mut set = |k: &str, v: String| drop(o.env.insert(k.into(), v));
    set("TERM_PROGRAM", "isle".into());
    set("COLORTERM", "truecolor".into());
    set("PATH", path(&dir.join("bin")));
    set("ISLE_ROWS", if greet { "15" } else { "0" }.into());
    set("ISLE_SHELL", dir.display().to_string());
    set("ISLE_AI", Path::new(&exe).with_file_name("ai").display().to_string());
    set("ISLE_EXE", exe);
    set("ISLE_NAME", cfg.terminal.who());
    let args = match sh.kind {
        Kind::Power => {
            // Ours is found before the old one that comes with Windows.
            let old = std::env::var("PSModulePath").unwrap_or_default();
            set("PSModulePath", format!("{};{old}", dir.join("modules").display()));
            let file = dir.join("shell.ps1").display().to_string().replace('\'', "''");
            let mut s = if cfg.terminal.prompt { format!(". '{file}'") } else { "$null".into() };
            if let Some(c) = command {
                s += &format!("; {c}");
            }
            let mut a = sh.args.clone();
            a.extend(["-NoLogo", "-ExecutionPolicy", "RemoteSigned", "-NoExit", "-Command"].map(String::from));
            a.push(s);
            a
        }
        Kind::Cmd => {
            if cfg.terminal.prompt {
                set("PROMPT", format!("$E[1;97m{HOME}$P$E[0m$_$E[1;97m\u{276F}$E[0m "));
            }
            set("ISLE_RUN", command.unwrap_or("").into());
            let mut a = sh.args.clone();
            a.push("/K".into());
            a.push(dir.join("shell.cmd").display().to_string());
            a
        }
        Kind::Other => sh.args.iter().cloned().chain(command.map(String::from)).collect(),
    };
    o.shell = Some(tty::Shell::new(sh.program.clone(), args));
    o
}

/// `isle fetch`: the system at a glance, laid out like fastfetch on Linux.
pub fn fetch() {
    use windows::Win32::System::Console::*;
    use windows::Win32::System::SystemInformation::*;
    let (cfg, _) = Config::load(&Config::path());
    const NT: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let get = |v| reg(HKEY_LOCAL_MACHINE, NT, v).unwrap_or_default();
    let build = get("CurrentBuildNumber");
    let mut system = get("ProductName");
    // Windows 11 still calls itself 10 there.
    if build.parse::<u32>().unwrap_or(0) >= 22000 {
        system = system.replace("Windows 10", "Windows 11");
    }
    let mut ubr = 0u32;
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let min = unsafe {
        let mut n = 4u32;
        let _ = RegGetValueW(HKEY_LOCAL_MACHINE, &HSTRING::from(NT), w!("UBR"), RRF_RT_REG_DWORD, None, Some(&mut ubr as *mut _ as _), Some(&mut n));
        let _ = GlobalMemoryStatusEx(&mut m);
        GetTickCount64() / 60_000
    };
    let gib = |b: u64| format!("{:.2} GiB", b as f64 / (1u64 << 30) as f64);
    let days = if min >= 1440 { format!("{}d ", min / 1440) } else { String::new() };
    let row = |k: &str, v: String| format!("\x1b[38;5;246m{k:<11}\x1b[0m  {v}");
    let lines = [
        String::new(),
        String::new(),
        format!("\x1b[1;97m{}\x1b[0m", cfg.terminal.who()),
        String::new(),
        row("system", system),
        row("kernel", format!("10.0.{build}.{ubr}")),
        row("desktop", format!("Isle {}", env!("CARGO_PKG_VERSION"))),
        row("memory", format!("{} / {}", gib(m.ullTotalPhys - m.ullAvailPhys), gib(m.ullTotalPhys))),
        row("uptime", format!("{days}{}h {}m", min / 60 % 24, min % 60)),
        String::new(),
        String::new(),
        String::new(),
    ];
    // Without the constellation (another terminal) the text stands on the left.
    let ours = std::env::var("TERM_PROGRAM").is_ok_and(|t| t == "isle");
    let mut out = String::new();
    for (i, l) in lines.iter().enumerate() {
        let first = if ours && i == 0 { LOGO } else { ' ' };
        let pad = if l.is_empty() { 0 } else if ours { 26 } else { 1 };
        out += &format!("{first}{}{l}\r\n", " ".repeat(pad));
    }
    use std::io::Write;
    unsafe {
        let h = GetStdHandle(STD_OUTPUT_HANDLE).unwrap_or_default();
        if !h.is_invalid() && !h.0.is_null() {
            let _ = std::io::stdout().write_all(out.as_bytes());
            return;
        }
        // Started from a batch file: a windowed program has no output of its own.
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        if let Ok(f) = std::fs::OpenOptions::new().read(true).write(true).open("CONOUT$") {
            let u: Vec<u16> = out.encode_utf16().collect();
            let _ = WriteConsoleW(windows::Win32::Foundation::HANDLE(std::os::windows::io::AsRawHandle::as_raw_handle(&f)), &u, None, None);
        }
    }
}
