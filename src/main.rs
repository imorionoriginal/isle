#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    use isle::win::*;
    use windows::Win32::UI::HiDpi::*;
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }
    std::panic::set_hook(Box::new(|i| util::log(format!("panic: {i}"))));
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(|s| s.as_str()) {
        Some("guard") => {
            guard::run(args.get(1).and_then(|p| p.parse().ok()).unwrap_or(0));
            Ok(())
        }
        Some("terminal") => terminal::run(&args[1..]),
        Some("fetch") => {
            shells::fetch();
            Ok(())
        }
        Some("settings") => settings::run(),
        // isle do "workspace 3"
        Some("do") => {
            let ok = app::send(&args[1..].join(" "));
            std::process::exit(!ok as i32)
        }
        _ => app::run(),
    };
    if let Err(e) = r {
        util::log(format!("fatal: {e}"));
        std::process::exit(1);
    }
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Isle runs on Windows 11. Build it with: cargo xwin build --release --target x86_64-pc-windows-msvc");
}
