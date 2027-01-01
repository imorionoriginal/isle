//! The moving pictures of the README, drawn by Isle's own code without a window:
//! cargo run --release --example showcase -- <wallpapers> <media folder> <what>
//! The bar, dock, search, panel, settings, wallpaper picker, tiling and timing are the
//! real ones; the text in the terminals and the key hints are drawn here. Needs ffmpeg.
#[cfg(windows)]
mod show {
    use isle::core::anim::{Glide, CALM};
    use isle::core::layout::{Rect, Tree};
    use isle::core::{config::Config, pixel, theme, weather::Weather};
    use isle::win::{bar::Bar, dock::*, gfx::*, overlay::*, services::*, ui::*, util::*};
    use std::io::Write;
    use windows::core::*;
    use windows::Win32::Graphics::Direct2D::Common::*;
    use windows::Win32::Graphics::Direct2D::*;
    use windows::Win32::Graphics::Dxgi::Common::*;
    use windows::Win32::System::Com::*;
    use windows_numerics::Matrix3x2;

    /// Everything drawn so far, so that the glass of the next layer can blur it.
    struct Stage {
        ctx: ID2D1DeviceContext,
        fac: ID2D1Factory1,
        under: ID2D1Bitmap1,
        next: ID2D1Bitmap1,
        ui: ID2D1Bitmap1,
        read: ID2D1Bitmap1,
        w: u32,
        h: u32,
        scale: f32,
    }
    impl Stage {
        fn new(g: &Gfx, w: u32, h: u32, scale: f32) -> Result<Stage> {
            unsafe {
                let ctx = g.d2d.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
                let fmt = D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
                let make = |o| ctx.CreateBitmap(D2D_SIZE_U { width: w, height: h }, None, 0, &D2D1_BITMAP_PROPERTIES1 { pixelFormat: fmt, dpiX: 96.0, dpiY: 96.0, bitmapOptions: o, ..Default::default() });
                let (under, next, ui) = (make(D2D1_BITMAP_OPTIONS_TARGET)?, make(D2D1_BITMAP_OPTIONS_TARGET)?, make(D2D1_BITMAP_OPTIONS_TARGET)?);
                let read = make(D2D1_BITMAP_OPTIONS_CPU_READ | D2D1_BITMAP_OPTIONS_CANNOT_DRAW)?;
                let fac = ctx.GetFactory()?.cast()?;
                Ok(Stage { ctx, fac, under, next, ui, read, w, h, scale })
            }
        }
        fn begin(&self) -> Result<()> {
            unsafe {
                self.ctx.SetTarget(&self.under);
                self.ctx.BeginDraw();
                self.ctx.Clear(Some(&color(0, 0.0)));
                self.ctx.EndDraw(None, None)
            }
        }
        fn layer(&mut self, g: &Gfx, f: impl FnOnce(&mut Cv)) -> Result<()> {
            let (w, h, one) = (self.w as f32, self.h as f32, Matrix3x2::identity());
            let c = &self.ctx;
            unsafe {
                let base = Matrix3x2 { M11: self.scale, M22: self.scale, ..one };
                let brush = c.CreateSolidColorBrush(&color(0xffffff, 1.0), None)?;
                let mut cv = Cv { g, ctx: c.clone(), brush, base, alpha: 1.0, panes: vec![], scale: self.scale };
                c.SetTarget(&self.ui);
                c.BeginDraw();
                c.SetTransform(&base);
                c.Clear(Some(&color(0, 0.0)));
                c.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
                f(&mut cv);
                c.SetTransform(&one);
                c.EndDraw(None, None)?;
                c.SetTarget(&self.next);
                c.BeginDraw();
                c.Clear(Some(&color(0, 0.0)));
                let all = r(0.0, 0.0, w, h).d2d();
                c.DrawBitmap(&self.under, Some(&all), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                if !cv.panes.is_empty() {
                    let blur = c.CreateEffect(&CLSID_D2D1GaussianBlur)?;
                    blur.SetInput(0, &self.under, true);
                    blur.SetValue(D2D1_GAUSSIANBLUR_PROP_STANDARD_DEVIATION.0 as u32, D2D1_PROPERTY_TYPE_FLOAT, &(26.0 * self.scale).to_le_bytes())?;
                    blur.SetValue(D2D1_GAUSSIANBLUR_PROP_BORDER_MODE.0 as u32, D2D1_PROPERTY_TYPE_ENUM, &D2D1_BORDER_MODE_HARD.0.to_le_bytes())?;
                    for p in &cv.panes {
                        let s = self.scale;
                        let q = r(p.r.x * s, p.r.y * s, p.r.w * s, p.r.h * s);
                        self.inside(q, p.radius * s, p.opacity, || Ok(c.DrawImage(&blur.GetOutput()?, None, None, D2D1_INTERPOLATION_MODE_LINEAR, D2D1_COMPOSITE_MODE_SOURCE_OVER)))?;
                    }
                }
                c.DrawBitmap(&self.ui, Some(&all), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                c.EndDraw(None, None)?;
            }
            std::mem::swap(&mut self.under, &mut self.next);
            Ok(())
        }
        unsafe fn inside(&self, q: R, radius: f32, a: f32, f: impl FnOnce() -> Result<()>) -> Result<()> {
            let shape = self.fac.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: radius, radiusY: radius })?;
            self.ctx.PushLayer(&D2D1_LAYER_PARAMETERS1 { contentBounds: q.d2d(), geometricMask: std::mem::ManuallyDrop::new(Some(shape.cast()?)), maskTransform: Matrix3x2::identity(), opacity: a, ..Default::default() }, None);
            let r = f();
            self.ctx.PopLayer();
            r
        }
        /// The finished picture, with round corners and straight alpha.
        fn pixels(&mut self, radius: f32) -> Result<Vec<u8>> {
            unsafe {
                let all = r(0.0, 0.0, self.w as f32, self.h as f32);
                self.ctx.SetTarget(&self.next);
                self.ctx.BeginDraw();
                self.ctx.SetTransform(&Matrix3x2::identity());
                self.ctx.Clear(Some(&color(0, 0.0)));
                self.inside(all, radius, 1.0, || {
                    self.ctx.DrawBitmap(&self.under, Some(&all.d2d()), 1.0, D2D1_INTERPOLATION_MODE_LINEAR, None, None);
                    Ok(())
                })?;
                self.ctx.EndDraw(None, None)?;
                self.read.CopyFromBitmap(None, &self.next, None)?;
                let m = self.read.Map(D2D1_MAP_OPTIONS_READ)?;
                let mut out = Vec::with_capacity((self.w * self.h * 4) as usize);
                for y in 0..self.h {
                    out.extend_from_slice(std::slice::from_raw_parts(m.bits.add((y * m.pitch) as usize), (self.w * 4) as usize));
                }
                self.read.Unmap()?;
                for p in out.chunks_exact_mut(4).filter(|p| p[3] > 0 && p[3] < 255) {
                    for i in 0..3 {
                        p[i] = (p[i] as u32 * 255 / p[3] as u32).min(255) as u8;
                    }
                }
                Ok(out)
            }
        }
    }

    /// ffmpeg, taking raw pictures.
    struct Film(std::process::Child);
    impl Film {
        fn new(w: u32, h: u32, fps: u32, args: &[&str], to: &str) -> Film {
            let size = format!("{w}x{h}");
            let c = std::process::Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", &size, "-r", &fps.to_string(), "-i", "-"]).args(args).arg(to).stdin(std::process::Stdio::piped()).spawn().expect("ffmpeg");
            Film(c)
        }
        fn add(&mut self, px: &[u8]) {
            self.0.stdin.as_mut().unwrap().write_all(px).expect("ffmpeg takes the picture");
        }
        fn end(mut self) {
            drop(self.0.stdin.take());
            assert!(self.0.wait().expect("ffmpeg").success());
        }
    }
    fn webp(w: u32, h: u32, fps: u32, q: &str, to: &str) -> Film {
        Film::new(w, h, fps, &["-c:v", "libwebp_anim", "-loop", "0", "-q:v", q, "-compression_level", "5", "-pix_fmt", "yuva420p"], to)
    }
    fn png(px: &[u8], w: u32, h: u32, to: &str) {
        let mut f = Film::new(w, h, 1, &["-frames:v", "1"], to);
        f.add(px);
        f.end();
    }

    fn holes() -> Vec<Pixels> {
        let b: &[u8] = include_bytes!("../assets/blackhole.bin");
        let u = |i: usize| u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
        let (n, mut at) = (u(0), 4 + u(0) * 4);
        (0..n)
            .map(|i| {
                let len = u(4 + i * 4);
                let mut p = decode_image(&b[at..at + len], 600).expect("frame");
                p.px.chunks_mut(4).for_each(|c| c[3] = c[0].max(c[1]).max(c[2]));
                at += len;
                p
            })
            .collect()
    }

    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Hello,
        Fetch,
        Settings,
    }
    struct Win {
        id: isize,
        kind: Kind,
        q: [Glide; 4],
        born: f64,
    }
    impl Win {
        fn rect(&self, now: f64) -> R {
            r(self.q[0].get(now), self.q[1].get(now), self.q[2].get(now), self.q[3].get(now))
        }
    }

    const LW: f32 = 1152.0;
    const LH: f32 = 648.0;

    struct Desk {
        g: Gfx,
        cfg: Config,
        st: St,
        bar: Bar,
        dock: Dock,
        over: Overlay,
        pics: [Pics; 4],
        wins: Vec<Win>,
        tree: Tree,
        focus: isize,
        holes: Vec<Pixels>,
        logo: Pixels,
        wall: Pixels,
        old: Option<(Pixels, f64)>,
        side: Glide,
        open: f64,
        shut: f64,
        hint: Option<(Vec<&'static str>, &'static str, f64)>,
        mouse: Option<[Glide; 2]>,
        press: f64,
    }
    impl Desk {
        fn new(dir: &str, wall: &str) -> Result<Desk> {
            let g = Gfx::new()?;
            let cfg = Config::default();
            theme::apply(&cfg.theme);
            let mut st = St { time: "19:42".into(), date: "1 Jan".into(), date_long: "Friday, 1 January".into(), hour: 19, ..Default::default() };
            st.status = Status { volume: 0.62, online: true, cpu: 0.12, memory: 0.48, ..Default::default() };
            st.weather = Some(Weather { temp: 9, code: 116, sunrise: "08:28".into(), sunset: "17:46".into(), ..Default::default() });
            for (name, path) in [("Calculator", "System32\\calc.exe"), ("Files", "explorer.exe"), ("Notepad", "System32\\notepad.exe"), ("Character Map", "System32\\charmap.exe"), ("Task Manager", "System32\\taskmgr.exe")] {
                let id = format!("C:\\Windows\\{path}");
                st.icons.insert(id.clone(), icon_of(&id, 96));
                st.apps.push(AppItem { name: name.into(), id });
            }
            st.apps.insert(0, AppItem { name: "Isle Terminal".into(), id: "isle:terminal".into() });
            st.apps.insert(1, AppItem { name: "Isle Settings".into(), id: "isle:settings".into() });
            st.media = Some(Media { title: "Clair de Lune".into(), artist: "Claude Debussy".into(), playing: true, duration_s: 305.0, ..Default::default() });
            st.art = load_image(&format!("{dir}\\arch-22-lav.jpg"), 300);
            let layer = |g: &Gfx, h: f32| -> Result<Layer> {
                let mut l = Layer::new(g, false, false)?;
                (l.w, l.h) = (LW as i32, h as i32);
                Ok(l)
            };
            let mut bar = Bar::new(layer(&g, 420.0)?, 0, -5000.0);
            bar.blink_at(13_300.0);
            let mut dock = Dock::new(layer(&g, HEIGHT)?, -5000.0);
            dock.items = ["isle:terminal", "isle:settings"].iter().map(|k| (k.to_string(), "Isle".to_string())).chain(st.apps[3..6].iter().map(|a| (a.id.clone(), a.name.clone())))
                .map(|(key, name)| Item { key, name, windows: vec![], active: false, pinned: true }).collect();
            let mut over = Overlay::new(layer(&g, LH)?);
            over.walls = ["11-berrak", "13-kintsugi", "15-silikon", "14-murekkep", "16-karadelik", "18-ebru", "20-gunbatimi", "23-zen", "9-bulut"].iter().map(|n| format!("{dir}\\arch-{n}.jpg")).collect();
            for p in &over.walls {
                if let Some(px) = load_image(p, 900) {
                    over.thumbs.insert(p.clone(), px);
                }
            }
            let over_cfg = format!("{dir}\\arch-{wall}.jpg");
            let wall = load_image(&over_cfg, 1920).expect("wallpaper");
            let mut d = Desk {
                g, cfg, st, bar, dock, over, pics: Default::default(), wins: vec![], tree: Tree::default(), focus: 0, holes: holes(), logo: decode_image(include_bytes!("../assets/orion.png"), 480).expect("logo"), wall, old: None,
                side: Glide::new(0.0), open: -1e9, shut: -1e9, hint: None, mouse: None, press: -1e9,
            };
            d.cfg.wallpaper.current = over_cfg;
            Ok(d)
        }
        fn targets(&self) -> Vec<(isize, Rect)> {
            self.tree.rects(Rect::new(0, 46, LW as i32, LH as i32 - 46), self.cfg.tiling.gap_in, self.cfg.tiling.gap_out)
        }
        fn arrange(&mut self, now: f64) {
            for (id, t) in self.targets() {
                if let Some(w) = self.wins.iter_mut().find(|w| w.id == id) {
                    for (g, v) in w.q.iter_mut().zip([t.x, t.y, t.w, t.h]) {
                        g.go(v as f32, 450.0, now);
                    }
                }
            }
            let title = match self.wins.iter().find(|w| w.id == self.focus).map(|w| w.kind) {
                Some(Kind::Settings) => "Settings",
                Some(Kind::Hello) => "~",
                Some(Kind::Fetch) => "fastfetch",
                None => "",
            };
            self.bar.set_title(title, now);
            self.bar.faces[0] = self.wins.first().map(|_| ("isle:terminal".to_string(), "Terminal".to_string()));
            for (i, k) in [Kind::Hello, Kind::Settings].into_iter().enumerate() {
                let own = |w: &&Win| (w.kind == Kind::Settings) == (k == Kind::Settings);
                self.dock.items[i].windows = self.wins.iter().filter(own).map(|w| w.id).collect();
            }
        }
        fn spawn(&mut self, id: isize, kind: Kind, now: f64) {
            self.tree.insert(id, (self.focus != 0).then_some(self.focus), None, Rect::new(0, 46, LW as i32, LH as i32 - 46));
            self.focus = id;
            let t = self.targets().into_iter().find(|t| t.0 == id).expect("placed").1;
            self.wins.push(Win { id, kind, q: [t.x, t.y, t.w, t.h].map(|v| Glide::new(v as f32)), born: now });
            self.arrange(now);
        }
        fn close(&mut self, id: isize, now: f64) {
            self.tree.remove(id);
            self.wins.retain(|w| w.id != id);
            self.focus = self.wins.last().map_or(0, |w| w.id);
            self.arrange(now);
        }
        fn show(&mut self, m: Option<Mode>, now: f64) {
            match m {
                Some(m) => {
                    self.over.set(m, now);
                    self.over.ani = Ani::default();
                    self.over.query.clear();
                    self.open = now;
                    self.over.sel = if m == Mode::Wall { self.over.walls.iter().position(|w| *w == self.cfg.wallpaper.current).unwrap_or(0) } else { 0 };
                    self.find();
                }
                None => {
                    self.over.mode = None;
                    self.shut = now;
                }
            }
        }
        fn find(&mut self) {
            let open: Vec<(isize, String, String)> = self.wins.iter().map(|w| if w.kind == Kind::Settings { (w.id, "Settings".into(), "isle:settings".into()) } else { (w.id, "Terminal".into(), "isle:terminal".into()) }).collect();
            self.over.search(&self.st, &open);
        }
        fn dress(&mut self, name: &str) {
            self.cfg.theme = theme::all(std::path::Path::new("")).into_iter().find(|t| t.name == name).expect("theme");
            theme::apply(&self.cfg.theme);
        }

        fn paint(&mut self, s: &mut Stage, now: f64) -> Result<()> {
            let at = now_ms();
            if let Some(m) = &mut self.st.media {
                (m.at, m.pos_ms) = (at, 102_000.0 + now);
            }
            for (i, l) in self.st.level.iter_mut().enumerate() {
                let beat = 0.55 + 0.35 * (now / 210.0).sin() * (now / 390.0).cos();
                *l = ((beat * (0.55 + 0.45 * (now / (90.0 + i as f64 * 23.0) + i as f64 * 1.7).sin())) as f32).clamp(0.05, 1.0);
            }
            s.begin()?;
            let all = r(0.0, 0.0, LW, LH);
            let Desk { g, cfg, st, bar, dock, over, pics, wins, holes, logo, wall, old, side, hint, mouse, .. } = self;
            s.layer(g, |cv| {
                if let Some((p, t)) = old {
                    let k = CALM.at((now - *t) as f32 / 900.0);
                    if let Ok(b) = cv.upload(&p.px, p.w, p.h) {
                        cv.cover(&b, all, 0.0, 1.0);
                    }
                    if let Ok(b) = cv.upload(&wall.px, wall.w, wall.h) {
                        let z = 1.08 - 0.08 * k;
                        cv.zoom(LW / 2.0, LH / 2.0, z, z, |cv| cv.cover(&b, all, 0.0, k));
                    }
                } else if let Some(b) = pics[0].get(cv, "wall", Some(wall)) {
                    cv.cover(&b, all, 0.0, 1.0);
                }
            })?;
            let dx = side.get(now);
            let fac = s.fac.clone();
            let focus = self.focus;
            s.layer(g, |cv| {
                for w in wins.iter() {
                    let q = w.rect(now);
                    let k = CALM.at((now - w.born) as f32 / 320.0);
                    let hole = &holes[((now / 50.0) as usize) % holes.len()];
                    cv.shift(q.x + dx, q.y, |cv| {
                        cv.fade(k, |cv| {
                            let z = 0.95 + 0.05 * k;
                            cv.zoom(q.w / 2.0, q.h / 2.0, z, z, |cv| window(cv, &fac, cfg, w, q.w, q.h, now, hole, logo, focus == w.id));
                        })
                    });
                }
            })?;
            s.layer(g, |cv| {
                dock.empty_desk = wins.is_empty() || dx < -LW / 2.0;
                cv.shift(0.0, LH - HEIGHT, |cv| dock.paint(cv, &mut pics[1], st, cfg, now));
                bar.paint(cv, &mut pics[2], st, cfg, LW, now);
            })?;
            let p = if over.mode.is_some() { CALM.at((now - self.open) as f32 / 420.0) } else { 1.0 - isle::core::anim::EXIT.at((now - self.shut) as f32 / 200.0) };
            if p > 0.0 {
                over.ani.begin(now);
                s.layer(g, |cv| over.paint(cv, &mut pics[3], st, cfg, p, now))?;
            }
            let (press, wall_open) = (self.press, self.over.mode == Some(Mode::Wall));
            s.layer(g, |cv| {
                if let Some((keys, what, t)) = hint {
                    let a = CALM.at((now - *t) as f32 / 260.0) * (1.0 - ((now - *t - 1250.0) / 220.0).clamp(0.0, 1.0) as f32);
                    cv.fade(a, |cv| caps(cv, keys, what, LH - if wall_open { 62.0 } else { 104.0 } + 10.0 * (1.0 - a)));
                }
                if let Some([x, y]) = mouse {
                    let (x, y) = (x.get(now), y.get(now));
                    let k = ((now - press) / 380.0).clamp(0.0, 1.0) as f32;
                    if k < 1.0 {
                        let d = 12.0 + 34.0 * k;
                        cv.stroke(r(x - d / 2.0, y - d / 2.0, d, d), d / 2.0, fg(), 0.8 * (1.0 - k));
                    }
                    for (d, c) in [(1.0, 0x000000), (0.0, 0xffffff)] {
                        cv.icon("arrow_selector_tool", x + 6.0 + d, y + 9.0 + d, 22.0, true, c, 1.0);
                    }
                }
            })
        }
    }

    fn caps(cv: &mut Cv, keys: &[&str], what: &str, y: f32) {
        let size = |cv: &Cv, k: &str| (cv.g.measure(k, 14.0, 600) + 20.0).max(32.0);
        let all: f32 = keys.iter().map(|k| size(cv, k) + 6.0).sum();
        let w = all + cv.g.measure(what, 14.0, 450) + 34.0;
        let mut x = (LW - w) / 2.0;
        cv.island(r(x, y, w, 48.0), 16.0, 0.82);
        x += 9.0;
        for k in keys {
            let s = size(cv, k);
            cv.fill(r(x, y + 9.0, s, 30.0), 8.0, light(), 0.22);
            cv.text(k, x + s / 2.0, y + 24.0, 14.0, 600, bright(), 1.0, Align::Center, 200.0);
            x += s + 6.0;
        }
        cv.text(what, x + 6.0, y + 24.0, 14.0, 450, fg(), 0.95, Align::Left, 400.0);
    }

    #[allow(clippy::too_many_arguments)]
    fn window(cv: &mut Cv, fac: &ID2D1Factory1, cfg: &Config, win: &Win, w: f32, h: f32, now: f64, hole: &Pixels, logo: &Pixels, on: bool) {
        let q = r(0.0, 0.0, w, h);
        let t = theme::now();
        unsafe {
            let Ok(shape) = fac.CreateRoundedRectangleGeometry(&D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: 8.0, radiusY: 8.0 }) else { return };
            cv.ctx.PushLayer(&D2D1_LAYER_PARAMETERS1 { contentBounds: q.d2d(), geometricMask: std::mem::ManuallyDrop::new(shape.cast().ok()), maskTransform: Matrix3x2::identity(), opacity: 1.0, ..Default::default() }, None);
        }
        if win.kind == Kind::Settings {
            let a = cv.alpha;
            let n = cv.panes.len();
            isle::win::settings::picture(cv, cfg.clone(), 1, 0.0, w, h);
            cv.panes[n..].iter_mut().for_each(|p| p.opacity = a);
        } else {
            cv.panes.push(Pane { r: q, radius: 8.0, opacity: cv.alpha });
            cv.fill(q, 0.0, back(), cfg.terminal.opacity);
            // The tab
            cv.fill(r(8.0, 6.0, 186.0, 30.0), 10.0, fg(), 0.1);
            cv.icon("terminal", 26.0, 21.0, 16.0, false, fg(), 0.8);
            cv.text("PowerShell", 40.0, 21.0, 12.5, 500, fg(), 1.0, Align::Left, 120.0);
            cv.icon("close", 178.0, 21.0, 14.0, false, fg(), 0.5);
            cv.icon("add", 212.0, 21.0, 18.0, false, fg(), 0.6);
            cv.icon("keyboard_arrow_down", 242.0, 21.0, 18.0, false, fg(), 0.6);
            let (px, cw, ch, pad, top) = (15.0, 9.0, 20.0, 21.0, 46.0);
            let prompt = |cv: &Cv, y: f32, said: &str, caret: bool| {
                cv.mono("~", pad, y, px, t.ansi[15], 1.0, Align::Left);
                cv.mono("\u{276F}", pad, y + ch, px, t.ansi[15], 1.0, Align::Left);
                cv.mono(said, pad + 2.0 * cw, y + ch, px, t.ansi[15], 1.0, Align::Left);
                if caret && on && ((now - win.born) / 530.0) as u32 % 2 == 0 {
                    cv.fill(r(pad + (2.0 + said.chars().count() as f32) * cw, y + ch - 10.0, 1.6, 20.0), 0.0, t.term, 1.0);
                }
            };
            let dyed = |p: &Pixels| {
                let mut p = p.clone();
                dye(&mut p);
                p
            };
            if win.kind == Kind::Hello {
                let hello = "Good evening, Orion";
                let n = hello.chars().count() as f32;
                for (i, c) in hello.chars().enumerate() {
                    let k = i as f32 / (n - 1.0);
                    let col = violet(((139.0 + 91.0 * k) as u32) << 16 | ((77.0 + 118.0 * k) as u32) << 8 | 255);
                    cv.mono(&c.to_string(), pad + i as f32 * 2.0 * cw, top + ch, px * 2.0, col, 1.0, Align::Left);
                }
                cv.mono("Friday, 1 January  ·  19:42", pad, top + ch * 2.6, px, violet(0x9684BE), 1.0, Align::Left);
                let hh = ch * 11.3;
                let p = dyed(hole);
                if let Ok(b) = cv.upload(&p.px, p.w, p.h) {
                    cv.bitmap(&b, r(pad - 6.0, top + ch * 3.3, hh * 600.0 / 270.0, hh), CALM.at((now - win.born) as f32 / 900.0));
                }
                prompt(cv, top + ch * 15.8, "", true);
            } else {
                // Typed, then answered
                let gone = now - win.born;
                let said: String = "fastfetch".chars().take(((gone - 250.0) / 45.0).max(0.0) as usize).collect();
                prompt(cv, top + ch * 0.8, &said, gone < 760.0);
                if gone > 760.0 {
                    let y0 = top + ch * 3.2;
                    let p = dyed(logo);
                    if let Ok(b) = cv.upload(&p.px, p.w, p.h) {
                        cv.bitmap(&b, r(pad + cw, y0, 22.0 * cw, 12.0 * ch), 1.0);
                    }
                    let x = pad + 27.0 * cw;
                    cv.mono("Orion", x, y0 + ch * 2.5, px, t.ansi[15], 1.0, Align::Left);
                    for (i, (k, v)) in [("system", "Windows 11 Pro"), ("kernel", "10.0.26100"), ("desktop", "Isle 0.1.0"), ("memory", "7.62 / 15.90 GiB"), ("uptime", "2h 14m")].into_iter().enumerate() {
                        let y = y0 + ch * (4.5 + i as f32);
                        cv.mono(k, x, y, px, 0x949494, 1.0, Align::Left);
                        cv.mono(v, x + 10.0 * cw, y, px, t.term, 1.0, Align::Left);
                    }
                    prompt(cv, y0 + ch * 13.4, "", true);
                }
            }
        }
        unsafe { cv.ctx.PopLayer() };
        cv.stroke(q, 8.5, if on { t.border_on } else { t.border_off }, 1.0);
    }

    type Step = Box<dyn FnMut(&mut Desk, f64)>;
    fn script() -> Vec<(f64, Step)> {
        let mut v: Vec<(f64, Step)> = vec![];
        let mut at = |t: f64, f: Step| v.push((t, f));
        fn hint(d: &mut Desk, k: &[&'static str], w: &'static str, now: f64) {
            d.hint = Some((k.to_vec(), w, now));
        }
        at(500.0, Box::new(|d, n| { hint(d, &["Super", "Enter"], "Terminal", n); d.spawn(1, Kind::Hello, n + 120.0) }));
        at(2300.0, Box::new(|d, n| { hint(d, &["Super", "Enter"], "Another one; they share the space", n); d.spawn(2, Kind::Fetch, n + 120.0) }));
        at(4400.0, Box::new(|d, n| { hint(d, &["Super", "Shift", "←"], "Move it", n); d.tree.swap(1, 2); d.arrange(n) }));
        at(5900.0, Box::new(|d, n| { hint(d, &["Super", "Q"], "Close", n); d.close(2, n) }));
        at(6900.0, Box::new(|d, n| { hint(d, &["Super", "Tab"], "Search", n); d.show(Some(Mode::Search), n) }));
        for (i, c) in "set".chars().enumerate() {
            at(7900.0 + i as f64 * 150.0, Box::new(move |d, _| { d.over.query.push(c); d.find() }));
        }
        at(9300.0, Box::new(|d, n| { d.show(None, n); d.spawn(3, Kind::Settings, n + 150.0) }));
        at(10300.0, Box::new(|d, n| { hint(d, &["Super", "N"], "Quick panel", n); d.show(Some(Mode::Panel), n) }));
        at(11300.0, Box::new(|d, n| { d.st.status.volume = 0.34; d.bar.show_volume(n) }));
        at(12300.0, Box::new(|d, n| d.show(None, n)));
        at(12400.0, Box::new(|d, n| {
            let q = d.wins.iter().find(|w| w.kind == Kind::Settings).expect("open").rect(n);
            let mut m = [Glide::new(q.x + 60.0), Glide::new(LH + 30.0)];
            // The second card of the first row: Kintsugi
            m[0].go(q.x + 228.0 + (q.w - 252.0) * 0.75, 800.0, n);
            m[1].go(q.y + 112.0, 800.0, n);
            d.mouse = Some(m);
        }));
        at(13300.0, Box::new(|d, n| { d.press = n; d.dress("Kintsugi") }));
        at(14500.0, Box::new(|d, n| { d.mouse = None; hint(d, &["Ctrl", "Super", "T"], "Wallpaper", n); d.show(Some(Mode::Wall), n) }));
        for t in [15300.0, 15800.0] {
            at(t, Box::new(|d, _| d.over.sel -= 1));
        }
        at(16700.0, Box::new(|d, n| {
            let p = d.over.walls[d.over.sel].clone();
            let new = load_image(&p, 1920).expect("wallpaper");
            d.old = Some((std::mem::replace(&mut d.wall, new), n));
            d.cfg.wallpaper.current = p;
            d.show(None, n)
        }));
        at(18500.0, Box::new(|d, n| { hint(d, &["Super", "2"], "Next workspace", n); d.side.go(-LW, 550.0, n); d.bar.set_active(1, n); d.bar.set_title("", n) }));
        v
    }

    pub fn run() -> Result<()> {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let [dir, to, what, rest @ ..] = &args[..] else { panic!("showcase <wallpapers> <media folder> tour|stills|themes|hero|small") };
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()? };
        register()?;
        match what.as_str() {
            "tour" => tour(dir, to, rest.first().map_or("62", |s| s)),
            "stills" => stills(dir, to),
            "themes" => themes(dir, to),
            "hero" => hero(to, rest.first().expect("raw frames of the black hole")),
            _ => small(to),
        }
    }

    fn tour(dir: &str, to: &str, quality: &str) -> Result<()> {
        const FPS: u32 = 20;
        const END: f64 = 21_000.0;
        let (w, h) = (1280, 720);
        let mut d = Desk::new(dir, "14-murekkep")?;
        let mut s = Stage::new(&d.g, w, h, w as f32 / LW)?;
        let mut film = webp(w, h, FPS, quality, &format!("{to}\\tour.webp"));
        let mut steps = script().into_iter().peekable();
        let mut first: Option<Vec<u8>> = None;
        // The dock has come up before the film begins.
        for i in -24..0 {
            d.paint(&mut s, i as f64 * 50.0)?;
        }
        for i in 0..(END / 1000.0 * FPS as f64) as u32 {
            let now = i as f64 * 1000.0 / FPS as f64;
            while let Some((t, mut f)) = steps.next_if(|s| s.0 <= now) {
                let _ = t;
                f(&mut d, now);
            }
            d.paint(&mut s, now)?;
            let mut px = s.pixels(14.0)?;
            // The end melts into the beginning.
            let k = ((now - (END - 700.0)) / 700.0).clamp(0.0, 1.0) as f32;
            match &first {
                None => first = Some(px.clone()),
                Some(f) if k > 0.0 => px.iter_mut().zip(f).for_each(|(a, b)| *a = (*a as f32 + (*b as f32 - *a as f32) * k) as u8),
                _ => {}
            }
            film.add(&px);
        }
        film.end();
        Ok(())
    }

    /// Single moments of the same desktop, twice as sharp.
    fn stills(dir: &str, to: &str) -> Result<()> {
        let (w, h) = (1152, 648);
        for (name, until, mode) in [("search", 8700.0, None), ("panel", 12200.0, None), ("wallpapers", 16400.0, None), ("terminal", 4200.0, None), ("power", 12350.0, Some(Mode::Power)), ("settings", 14300.0, None)] {
            let mut d = Desk::new(dir, "14-murekkep")?;
            let mut s = Stage::new(&d.g, w, h, w as f32 / LW)?;
            let mut steps = script().into_iter().peekable();
            let mut now = 0.0;
            while now <= until + if mode.is_some() { 900.0 } else { 0.0 } {
                while let Some((_, mut f)) = steps.next_if(|s| s.0 <= now && s.0 <= until) {
                    f(&mut d, now);
                }
                if let Some(m) = mode.filter(|_| now >= until && d.over.mode.is_none()) {
                    d.show(Some(m), now);
                    d.over.sel = 1;
                }
                d.hint = None;
                if name == "settings" {
                    d.mouse = None;
                }
                d.paint(&mut s, now)?;
                now += 50.0;
            }
            png(&s.pixels(14.0)?, w, h, &format!("{to}\\{name}.png"));
        }
        Ok(())
    }

    /// The same desktop in every theme.
    fn themes(dir: &str, to: &str) -> Result<()> {
        let (w, h) = (576, 324);
        let walls = ["14-murekkep", "13-kintsugi", "16-karadelik", "11-berrak", "15-silikon", "22-lav", "1-obsidyen", "9-bulut"];
        let mut all = vec![];
        for (t, wall) in theme::all(std::path::Path::new("")).iter().zip(walls) {
            let mut d = Desk::new(dir, wall)?;
            d.dress(&t.name);
            let mut s = Stage::new(&d.g, w, h, w as f32 / LW)?;
            d.spawn(1, Kind::Hello, 0.0);
            let mut now = 0.0;
            while now < 2600.0 {
                if now == 1000.0 {
                    d.show(Some(Mode::Panel), now);
                }
                d.paint(&mut s, now)?;
                now += 50.0;
            }
            all.push(s.pixels(12.0)?);
        }
        let (gap, cols) = (16, 2);
        let (fw, fh) = (w * cols + gap, (h + gap) * 4 - gap);
        let mut out = vec![0u8; (fw * fh * 4) as usize];
        for (i, p) in all.iter().enumerate() {
            let (x, y) = (i as u32 % cols * (w + gap), i as u32 / cols * (h + gap));
            for row in 0..h {
                let a = (((y + row) * fw + x) * 4) as usize;
                out[a..a + (w * 4) as usize].copy_from_slice(&p[(row * w * 4) as usize..((row + 1) * w * 4) as usize]);
            }
        }
        png(&out, fw, fh, &format!("{to}\\themes.png"));
        Ok(())
    }

    /// The name beside the black hole. `raw` holds 96 RGBA pictures of 1440 x 648.
    fn hero(to: &str, raw: &str) -> Result<()> {
        use std::io::Read;
        let (w, h) = (1440, 480);
        let g = Gfx::new()?;
        theme::apply(&Default::default());
        let mut s = Stage::new(&g, w, h, 1.0)?;
        let mut film = webp(w, h, 20, "72", &format!("{to}\\banner.webp"));
        let mut file = std::fs::File::open(raw).expect("frames");
        let mut px = vec![0u8; 1440 * 648 * 4];
        for i in 0..96 {
            file.read_exact(&mut px).expect("frame");
            px.chunks_exact_mut(4).for_each(|p| {
                // Light on black: the glow's strength is in its alpha.
                for i in 0..3 {
                    p[i] = (p[i] as u32 * p[3] as u32 / 255) as u8;
                }
                p.swap(0, 2);
                p[3] = 255;
            });
            let now = i as f64 * 50.0;
            s.begin()?;
            s.layer(&g, |cv| {
                cv.fill(r(0.0, 0.0, 1440.0, 480.0), 0.0, 0, 1.0);
                if let Ok(b) = cv.upload(&px, 1440, 648) {
                    cv.bitmap(&b, r(330.0, -84.0, 1440.0, 648.0), 1.0);
                }
                // The picture's left edge disappears in the dark.
                cv.ray(r(330.0, 0.0, 260.0, 480.0), 0, [1.0, 0.4, 0.0]);
                let (x, cy) = (104.0, 232.0);
                let tw = cv.text("isle", x - 8.0, cy, 190.0, 300, fg(), 1.0, Align::Left, 800.0);
                cv.text("a calm tiling desktop for Windows 11", x, cy + 112.0, 27.0, 400, 0xb9a0f4, 1.0, Align::Left, 800.0);
                // The owl sits on the last letter, blinks, and once it hops.
                let t = (((now - 2600.0) / 430.0).clamp(0.0, 1.0)) as f32;
                let up = isle::win::bar::hop(t, 0.44) * 22.0;
                let dot = 5.0;
                let (ox, oy) = ((x + tw - 86.0).round(), cy - 52.0 - 14.0 * dot + 1.0 - up.round());
                if t > 0.0 && t < 1.0 {
                    cv.pixels(&pixel::owl_wing_left(), ox - 3.0 * dot, oy + 6.0 * dot, dot, owl_ink);
                    cv.pixels(&pixel::owl_wing_right(), ox + 13.0 * dot, oy + 6.0 * dot, dot, owl_ink);
                }
                let look = if (600.0..1700.0).contains(&now) { pixel::Look::Right } else { pixel::Look::Center };
                cv.pixels(&pixel::owl(look, (1900.0..2070.0).contains(&now) || (3900.0..4070.0).contains(&now)), ox, oy, dot, owl_ink);
            })?;
            film.add(&s.pixels(18.0)?);
        }
        film.end();
        Ok(())
    }

    /// The button, the numbers and the waving owl.
    fn small(to: &str) -> Result<()> {
        let g = Gfx::new()?;
        theme::apply(&Default::default());
        let mut s = Stage::new(&g, 760, 152, 2.0)?;
        s.begin()?;
        s.layer(&g, |cv| {
            let q = r(0.0, 0.0, 380.0, 76.0);
            cv.fill(q, 20.0, 0x0e0b16, 1.0);
            cv.glow(q, 20.0, (190.0, 76.0), (210.0, 66.0), accent(), 1.0);
            cv.stroke(q, 20.0, light(), 0.55);
            cv.icon("download", 86.0, 30.0, 24.0, false, bright(), 1.0);
            cv.text("Download for Windows", 106.0, 30.0, 19.0, 550, 0xffffff, 1.0, Align::Left, 300.0);
            cv.text("unpack, start, done", 190.0, 54.0, 13.5, 400, bright(), 0.85, Align::Center, 300.0);
        })?;
        png(&s.pixels(40.0)?, 760, 152, &format!("{to}\\button.png"));

        let mut s = Stage::new(&g, 1680, 340, 1.0)?;
        s.begin()?;
        s.layer(&g, |cv| {
            let q = r(0.0, 0.0, 1680.0, 340.0);
            cv.fill(q, 0.0, 0x07060b, 1.0);
            cv.glow(q, 0.0, (840.0, 250.0), (900.0, 230.0), accent(), 0.5);
            cv.ray(r(0.0, 249.0, 1680.0, 2.0), light(), [0.0, 0.9, 0.0]);
            cv.fill(r(0.0, 251.0, 1680.0, 89.0), 0.0, 0x07060b, 0.72);
            for (i, (n, what)) in [("10", "workspaces"), ("27", "wallpapers, 20 of them live"), ("8", "themes, and yours"), ("0", "telemetry")].into_iter().enumerate() {
                let x = 210.0 + i as f32 * 420.0;
                cv.text(n, x, 156.0, 130.0, 300, 0xffffff, 1.0, Align::Center, 400.0);
                cv.text(what, x, 290.0, 28.0, 450, bright(), 0.95, Align::Center, 410.0);
            }
        })?;
        png(&s.pixels(22.0)?, 1680, 340, &format!("{to}\\numbers.png"));

        let (w, h) = (640, 260);
        let mut s = Stage::new(&g, w, h, 1.0)?;
        let mut film = webp(w, h, 10, "90", &format!("{to}\\owl.webp"));
        for i in 0..32u32 {
            let step = i / 4;
            s.begin()?;
            s.layer(&g, |cv| {
                let q = r(0.0, 0.0, 640.0, 260.0);
                cv.fill(q, 0.0, 0x07060b, 1.0);
                cv.glow(q, 0.0, (320.0, 236.0), (330.0, 150.0), accent(), 0.55);
                cv.ray(r(0.0, 212.0, 640.0, 2.0), light(), [0.0, 0.9, 0.0]);
                let (x, y) = (320.0 - 84.0, 212.0 - 14.0 * 12.0);
                cv.pixels(&pixel::owl_big_wing(step), x + 13.0 * 12.0, y + if step % 2 == 1 { 36.0 } else { 60.0 }, 12.0, owl_ink);
                cv.pixels(&pixel::owl_big(step), x, y, 12.0, owl_ink);
            })?;
            film.add(&s.pixels(18.0)?);
        }
        film.end();
        Ok(())
    }
}
#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    show::run()
}
#[cfg(not(windows))]
fn main() {}
