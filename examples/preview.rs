//! Draws search, the quick panel and the settings into PNG files, without opening
//! a window: cargo run --release --example preview -- <wallpaper> <folder> [theme]
#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    use isle::core::{config::Config, theme, weather::Weather};
    use isle::win::{gfx::*, overlay::*, services::*, ui::*, util::*};
    use windows::core::*;
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::Graphics::Imaging::*;
    use windows::Win32::System::Com::*;
    use windows_numerics::Matrix3x2;
    const W: u32 = 1536;
    const H: u32 = 864;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [wall, to, rest @ ..] = &args[..] else { panic!("preview <wallpaper> <folder> [theme]") };
    unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
    register()?;
    let g = Gfx::new()?;
    let mut cfg = Config::default();
    if let Some(n) = rest.first() {
        // A name, or a theme file to try out.
        cfg.theme = match std::fs::read_to_string(n) {
            Ok(s) => theme::Theme::parse(&s).expect("theme"),
            Err(_) => theme::all(&Config::themes()).into_iter().find(|t| t.name.eq_ignore_ascii_case(n)).expect("no such theme"),
        };
    }
    theme::apply(&cfg.theme);
    let mut st = St { time: "19:42".into(), date_long: "Friday, 1 January".into(), hour: 19, ..Default::default() };
    st.status = Status { volume: 0.62, online: true, cpu: 0.12, memory: 0.48, battery: None, ..Default::default() };
    st.weather = Some(Weather { city: "Istanbul".into(), temp: 9, code: 116, sunrise: "08:28".into(), sunset: "17:46".into(), ..Default::default() });
    for (name, path) in [("Notepad", "notepad.exe"), ("Paint", "mspaint.exe"), ("Calculator", "calc.exe"), ("Task Manager", "taskmgr.exe"), ("Files", "..\\explorer.exe"), ("Character Map", "charmap.exe")] {
        let id = format!("C:\\Windows\\System32\\{path}");
        st.icons.insert(id.clone(), icon_of(&id, 96));
        st.apps.push(AppItem { name: name.into(), id });
    }
    st.apps.insert(0, AppItem { name: "Isle Terminal".into(), id: "isle:terminal".into() });
    let song = Media { title: "Clair de Lune".into(), artist: "Claude Debussy".into(), playing: true, pos_ms: 102_000.0, at: now_ms(), duration_s: 305.0 };
    let picture = load_image(wall, 1920).expect("wallpaper");
    st.art = load_image(wall, 300);

    let shots: [(&str, Mode, &str, usize, f32, bool); 11] = [
        ("search-empty", Mode::Search, "", 1, 1.0, false), ("search-query", Mode::Search, "ca", 0, 1.0, false), ("search-second", Mode::Search, "t", 2, 1.0, false),
        ("search-sum", Mode::Search, "12.5*(3+4)", 0, 1.0, false), ("search-opening", Mode::Search, "", 0, 0.45, false),
        ("panel-night", Mode::Panel, "", 0, 1.0, true), ("panel-day", Mode::Panel, "", 0, 1.0, false), ("panel-opening", Mode::Panel, "", 0, 0.4, false),
        ("power", Mode::Power, "", 1, 1.0, false), ("settings-theme", Mode::Keys, "", 0, 1.0, false), ("settings-theme-2", Mode::Keys, "", 0, 1.0, false),
    ];
    for (name, mode, query, sel, p, music) in shots {
        st.media = music.then(|| song.clone());
        if name == "panel-day" {
            (st.time, st.hour) = ("11:05".into(), 11);
        }
        let mut o = Overlay::new(Layer::new(&g, true, false)?);
        o.l.w = W as i32;
        o.l.h = H as i32;
        o.set(mode, 0.0);
        o.query = query.into();
        o.search(&st, &[(1, "Notes - Notepad".into(), "C:\\Windows\\System32\\notepad.exe".into())]);
        o.sel = sel;
        unsafe {
            let ctx = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let fmt = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
            let make = |o| ctx.CreateBitmap(D2D_SIZE_U { width: W, height: H }, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: fmt, dpiX: 96.0, dpiY: 96.0, bitmapOptions: o, ..Default::default() });
            let (ui, out, read) = (make(D2D1_BITMAP_OPTIONS_TARGET)?, make(D2D1_BITMAP_OPTIONS_TARGET)?, make(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?);
            let base = Matrix3x2::identity();
            let brush = ctx.CreateSolidColorBrush(&color(0xffffff, 1.0), None)?;
            let mut cv = Cv { g: &g, ctx: ctx.clone(), brush, base, alpha: 1.0, panes: vec![], scale: 1.0 };
            let mut pics = Pics::default();
            ctx.SetTarget(&ui);
            ctx.BeginDraw();
            ctx.Clear(Some(&color(0, 0.0)));
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            o.ani.begin(0.0);
            if name.starts_with("settings") {
                // As large as the picture, so that much of the page fits.
                isle::win::settings::picture(&mut cv, cfg.clone(), 1, if name.ends_with('2') { 620.0 } else { 0.0 }, W as f32, H as f32);
            } else {
                o.paint(&mut cv, &mut pics, &st, &cfg, p, 0.0);
            }
            ctx.EndDraw(None, None)?;
            // The glass is the compositor's work; a blurred wallpaper stands in for it.
            let back = cv.upload(&picture.px, picture.w, picture.h)?;
            ctx.SetTarget(&out);
            ctx.BeginDraw();
            cv.alpha = 1.0;
            cv.cover(&back, r(0.0, 0.0, W as f32, H as f32), 0.0, 1.0);
            let blur = ctx.CreateEffect(&CLSID_D2D1GaussianBlur)?;
            blur.SetInput(0, &back, true);
            blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &30f32.to_le_bytes())?;
            let k = (W as f32 / picture.w as f32).max(H as f32 / picture.h as f32);
            let f: ID2D1Factory1 = ctx.GetFactory()?.cast()?;
            for q in &cv.panes {
                let shape = f.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: q.r.d2d(), radiusX: q.radius, radiusY: q.radius })?;
                ctx.PushLayer(&D2D1_LAYER_PARAMETERS1 { contentBounds: q.r.d2d(), geometricMask: std::mem::ManuallyDrop::new(Some(shape.cast()?)), maskTransform: base, opacity: q.opacity, ..Default::default() }, None);
                ctx.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: 0.0, M32: 0.0 });
                ctx.DrawImage(&blur.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER);
                ctx.SetTransform(&base);
                ctx.PopLayer();
            }
            cv.bitmap(&ui, r(0.0, 0.0, W as f32, H as f32), 1.0);
            ctx.EndDraw(None, None)?;
            read.CopyFromBitmap(None, &out, None)?;
            let m = read.Map(D2D1_MAP_OPTIONS_READ)?;
            let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let s = wic.CreateStream()?;
            s.InitializeFromFilename(&HSTRING::from(format!("{to}\\{name}.png")), 0x40000000)?;
            let e = wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
            e.Initialize(&s, WICBitmapEncoderNoCache)?;
            let mut frame = None;
            e.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
            let frame = frame.unwrap();
            frame.Initialize(None)?;
            frame.SetSize(W, H)?;
            let mut px = GUID_WICPixelFormat32bppBGRA;
            frame.SetPixelFormat(&mut px)?;
            frame.WritePixels(H, m.pitch, std::slice::from_raw_parts(m.bits, (m.pitch * H) as usize))?;
            frame.Commit()?;
            e.Commit()?;
            read.Unmap()?;
        }
        println!("{name}");
    }
    Ok(())
}
#[cfg(not(windows))]
fn main() {}
