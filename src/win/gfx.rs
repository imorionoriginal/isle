//! Drawing: Direct2D into Windows.UI.Composition surfaces, with real glass
//! (the blurred desktop) behind rounded shapes. Nothing is drawn while idle.
use super::util::*;
use crate::core::pixel::Art;
use crate::core::theme;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::sync::OnceLock;
use windows::core::*;
use windows::Foundation::Size;
use windows::Graphics::DirectX::{DirectXAlphaMode, DirectXPixelFormat};
use windows::Graphics::SizeInt32;
use windows::System::DispatcherQueueController;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::WinRT::Composition::*;
use windows::Win32::System::WinRT::*;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::*;
use windows_numerics::{Matrix3x2, Vector2, Vector3};

pub const UI: &str = "Google Sans Flex";
pub const MONO: &str = "JetBrainsMono Nerd Font";
const ICONS: &str = "Material Symbols Rounded";
/// Where the baseline of `UI` lies, in parts of the size.
const BASELINE: f32 = 0.966;

// The colours of the theme in use.
pub fn fg() -> u32 {
    theme::now().fg
}
pub fn dim() -> u32 {
    theme::now().dim
}
/// The background, also under the glass.
pub fn back() -> u32 {
    theme::now().back
}
pub fn alert() -> u32 {
    theme::now().alert
}
pub fn accent() -> u32 {
    theme::now().accent
}
/// The accent as light, and nearly white.
pub fn light() -> u32 {
    theme::now().light
}
pub fn bright() -> u32 {
    theme::now().bright
}
/// How dense a glass surface is; `tint` is meant for the usual theme.
pub fn dense(tint: f32) -> f32 {
    let (g, usual) = (theme::now().glass, theme::GLASS);
    if g <= usual {
        tint * g / usual
    } else {
        tint + (1.0 - tint) * (g - usual) / (1.0 - usual)
    }
}
/// How strong a black shade is; a bright theme needs much less.
pub fn shade(a: f32) -> f32 {
    if theme::luma(back()) > 0.5 { a * 0.25 } else { a }
}
/// The corner radius of a shape in this theme. Dots and knobs stay round.
pub fn soft(q: R, radius: f32) -> f32 {
    let k = if q.w.max(q.h) > 24.0 { theme::now().corners } else { 1.0 };
    (radius * k).min(q.w / 2.0).min(q.h / 2.0).max(0.0)
}
/// Pixel art in the colours of the theme: only its violet changes.
fn dyed(c: Option<u32>, violet: bool) -> Option<u32> {
    match theme::Tint::to(accent()) {
        Some(t) if violet => c.map(|c| t.dye(c)),
        _ => c,
    }
}
/// A violet from Isle's own artwork in the colours of the theme.
pub fn violet(c: u32) -> u32 {
    let c = dyed(Some(c), true).unwrap_or(c);
    if theme::luma(back()) > 0.5 { theme::mix(c, 0, 0.4) } else { c }
}
/// The same for a whole premultiplied picture.
pub fn dye(p: &mut Pixels) {
    let (t, paper) = (theme::Tint::to(accent()), theme::luma(back()) > 0.5);
    if t.is_none() && !paper {
        return;
    }
    for c in p.px.chunks_exact_mut(4).filter(|c| c[0] | c[1] | c[2] != 0) {
        let mut v = (c[2] as u32) << 16 | (c[1] as u32) << 8 | c[0] as u32;
        if let Some(t) = t {
            v = t.dye(v);
        }
        if paper {
            v = theme::mix(v, 0, 0.45);
        }
        // Premultiplied colours never exceed their alpha.
        (c[2], c[1], c[0]) = (((v >> 16) as u8).min(c[3]), ((v >> 8) as u8).min(c[3]), (v as u8).min(c[3]));
    }
}
pub fn owl_ink(c: char) -> Option<u32> {
    dyed(crate::core::pixel::owl_color(c), "KDBWSLM".contains(c))
}
pub fn sky_ink(c: char) -> Option<u32> {
    // Clouds and the moon are nearly white, which paper would swallow.
    let p = crate::core::pixel::sky_color(c);
    if theme::luma(back()) > 0.5 { p.map(|p| theme::mix(p, fg(), 0.35)) } else { p }
}

pub fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    let f = |s: u32| ((rgb >> s) & 255) as f32 / 255.0;
    D2D1_COLOR_F { r: f(16), g: f(8), b: f(0), a }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn r(x: f32, y: f32, w: f32, h: f32) -> R {
    R { x, y, w, h }
}
impl R {
    pub fn has(&self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
    pub fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct FontKey(u8, u32, u32); // family, size*4, weight

/// Shared by all windows of one thread.
pub struct Gfx {
    pub compositor: Compositor,
    graphics: CompositionGraphicsDevice,
    pub d2d: ID2D1Device,
    pub dw: IDWriteFactory6,
    fonts: IDWriteFontCollection2,
    formats: RefCell<HashMap<FontKey, IDWriteTextFormat>>,
    layouts: RefCell<HashMap<(FontKey, String, u32), (IDWriteTextLayout, f32, f32)>>,
    /// The theme the cached text belongs to, and its font.
    serial: Cell<u32>,
    font: RefCell<String>,
    _queue: Option<DispatcherQueueController>,
}

struct Fonts(IDWriteFontCollection2);
unsafe impl Send for Fonts {}
unsafe impl Sync for Fonts {}

fn load_fonts(dw: &IDWriteFactory6) -> Result<IDWriteFontCollection2> {
    static ONCE: OnceLock<Fonts> = OnceLock::new();
    if let Some(f) = ONCE.get() {
        return Ok(f.0.clone());
    }
    let data: [&'static [u8]; 4] = [
        include_bytes!("../../assets/GoogleSansFlex.ttf"),
        include_bytes!("../../assets/MaterialSymbolsRounded.ttf"),
        include_bytes!("../../assets/JetBrainsMonoNerdFont-Regular.ttf"),
        include_bytes!("../../assets/JetBrainsMonoNerdFont-Bold.ttf"),
    ];
    unsafe {
        let mem = dw.CreateInMemoryFontFileLoader()?;
        dw.RegisterFontFileLoader(&mem)?;
        let set: IDWriteFontSetBuilder1 = dw.CreateFontSetBuilder()?.cast()?;
        for d in data {
            let file = mem.CreateInMemoryFontFileReference(dw, d.as_ptr() as _, d.len() as u32, None)?;
            set.AddFontFile(&file)?;
        }
        let set = set.CreateFontSet()?;
        let c: IDWriteFontCollection2 = dw.CreateFontCollectionFromFontSet(&set, DWRITE_FONT_FAMILY_MODEL_TYPOGRAPHIC)?;
        Ok(ONCE.get_or_init(|| Fonts(c)).0.clone())
    }
}

impl Gfx {
    pub fn new() -> Result<Gfx> {
        unsafe {
            let queue = CreateDispatcherQueueController(DispatcherQueueOptions {
                dwSize: size_of::<DispatcherQueueOptions>() as u32,
                threadType: DQTYPE_THREAD_CURRENT,
                apartmentType: DQTAT_COM_STA,
            })
            .ok();
            let mut d3d = None;
            for driver in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                if D3D11CreateDevice(None, driver, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut d3d), None, None).is_ok() {
                    break;
                }
            }
            let dxgi: IDXGIDevice = d3d.ok_or_else(|| Error::from(E_FAIL))?.cast()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_MULTI_THREADED, None)?;
            let d2d = factory.CreateDevice(&dxgi)?;
            let compositor = Compositor::new()?;
            let interop: ICompositorInterop = compositor.cast()?;
            let graphics = interop.CreateGraphicsDevice(&d2d)?;
            let dw: IDWriteFactory6 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let fonts = load_fonts(&dw)?;
            Ok(Gfx { compositor, graphics, d2d, dw, fonts, formats: Default::default(), layouts: Default::default(), serial: Cell::new(u32::MAX), font: Default::default(), _queue: queue })
        }
    }

    fn format(&self, k: &FontKey) -> Result<IDWriteTextFormat> {
        if let Some(f) = self.formats.borrow().get(k) {
            return Ok(f.clone());
        }
        let size = k.1 as f32 / 4.0;
        let axis = |a: &[u8; 4], v: f32| DWRITE_FONT_AXIS_VALUE { axisTag: DWRITE_FONT_AXIS_TAG(u32::from_le_bytes(*a)), value: v };
        let (family, axes) = match k.0 {
            0 => (UI, vec![axis(b"wght", k.2 as f32), axis(b"opsz", size.clamp(6.0, 144.0))]),
            1 => (ICONS, vec![axis(b"wght", 400.0), axis(b"FILL", if k.2 > 0 { 1.0 } else { 0.0 }), axis(b"opsz", size.clamp(20.0, 48.0))]),
            _ => (MONO, vec![axis(b"wght", k.2 as f32)]),
        };
        let own = self.font.borrow();
        unsafe {
            let f = if k.0 == 0 && !own.is_empty() {
                let f = self.dw.CreateTextFormat(&HSTRING::from(own.as_str()), None, &axes, size, w!("en-gb"))?;
                // Every font sits on the same line as ours.
                f.cast::<IDWriteTextFormat>()?.SetLineSpacing(DWRITE_LINE_SPACING_METHOD_UNIFORM, size * 1.25, size * BASELINE)?;
                f
            } else {
                self.dw.CreateTextFormat(&HSTRING::from(family), &self.fonts, &axes, size, w!("en-gb"))?
            };
            f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            let sign = self.dw.CreateEllipsisTrimmingSign(&f)?;
            f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &sign)?;
            let f: IDWriteTextFormat = f.cast()?;
            self.formats.borrow_mut().insert(k.clone(), f.clone());
            Ok(f)
        }
    }

    fn layout(&self, k: FontKey, s: &str, max: f32) -> Result<(IDWriteTextLayout, f32, f32)> {
        if self.serial.replace(theme::serial()) != theme::serial() {
            let font = theme::font();
            if self.font.replace(font.clone()) != font {
                self.formats.borrow_mut().clear();
                self.layouts.borrow_mut().clear();
            }
        }
        let key = (k, s.to_string(), max.min(1e6) as u32);
        if let Some(l) = self.layouts.borrow().get(&key) {
            return Ok(l.clone());
        }
        let f = self.format(&key.0)?;
        unsafe {
            let l = self.dw.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &f, max, 4000.0)?;
            if key.0 .0 == 0 {
                let t = self.dw.CreateTypography()?;
                for tag in [DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, DWRITE_FONT_FEATURE_TAG_KERNING] {
                    t.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: tag, parameter: 1 })?;
                }
                l.SetTypography(&t, DWRITE_TEXT_RANGE { startPosition: 0, length: u32::MAX })?;
            }
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            let mut cache = self.layouts.borrow_mut();
            if cache.len() > 600 {
                cache.clear();
            }
            let v = (l, m.widthIncludingTrailingWhitespace, m.height);
            cache.insert(key, v.clone());
            Ok(v)
        }
    }

    pub fn measure(&self, s: &str, size: f32, weight: u32) -> f32 {
        self.layout(FontKey(0, (size * 4.0) as u32, weight), s, 1e6).map(|v| v.1.ceil()).unwrap_or(0.0)
    }

    pub fn mono_face(&self, bold: bool) -> Result<IDWriteFontFace> {
        unsafe {
            let mut i = 0;
            let mut ok = BOOL(0);
            self.fonts.FindFamilyName(&HSTRING::from(MONO), &mut i, &mut ok)?;
            let fam: IDWriteFontFamily = self.fonts.cast::<IDWriteFontCollection>()?.GetFontFamily(i)?;
            fam.GetFirstMatchingFont(if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_REGULAR }, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?
                .CreateFontFace()
        }
    }
}

/// One glass shape: the blurred desktop inside a rounded rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pane {
    pub r: R,
    pub radius: f32,
    pub opacity: f32,
}

struct Glass {
    v: SpriteVisual,
    clip: RectangleClip,
    last: Option<Pane>,
}

/// The composition tree of one window.
pub struct Surface {
    pub hwnd: HWND,
    _target: DesktopWindowTarget,
    root: ContainerVisual,
    glass_layer: ContainerVisual,
    panes: Vec<Glass>,
    content: SpriteVisual,
    surface: CompositionDrawingSurface,
    size: (i32, i32),
    pub scale: f32,
    brush: Option<CompositionBackdropBrush>,
}

impl Surface {
    pub fn new(g: &Gfx, hwnd: HWND, topmost: bool, glass: bool) -> Result<Surface> {
        unsafe {
            let on = BOOL(1);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_HOSTBACKDROPBRUSH, &on as *const _ as _, 4);
            let interop: ICompositorDesktopInterop = g.compositor.cast()?;
            let target = interop.CreateDesktopWindowTarget(hwnd, topmost)?;
            let root = g.compositor.CreateContainerVisual()?;
            let glass_layer = g.compositor.CreateContainerVisual()?;
            let content = g.compositor.CreateSpriteVisual()?;
            root.Children()?.InsertAtTop(&glass_layer)?;
            root.Children()?.InsertAtTop(&content)?;
            target.SetRoot(&root)?;
            let surface = g.graphics.CreateDrawingSurface(Size { Width: 1.0, Height: 1.0 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
            let brush = g.compositor.CreateSurfaceBrushWithSurface(&surface)?;
            brush.SetStretch(CompositionStretch::None)?;
            brush.SetHorizontalAlignmentRatio(0.0)?;
            brush.SetVerticalAlignmentRatio(0.0)?;
            content.SetBrush(&brush)?;
            let brush = if glass { g.compositor.CreateHostBackdropBrush().ok() } else { None };
            Ok(Surface { hwnd, _target: target, root, glass_layer, panes: vec![], content, surface, size: (0, 0), scale: 1.0, brush })
        }
    }

    /// Moves and fades the finished picture without redrawing it.
    pub fn place(&self, x: f32, y: f32, opacity: f32) {
        let _ = self.root.SetOffset(Vector3 { X: x * self.scale, Y: y * self.scale, Z: 0.0 });
        let _ = self.root.SetOpacity(opacity);
    }

    pub fn set_panes(&mut self, g: &Gfx, list: &[Pane]) -> Result<()> {
        let Some(brush) = &self.brush else { return Ok(()) };
        while self.panes.len() < list.len() {
            let v = g.compositor.CreateSpriteVisual()?;
            v.SetBrush(brush)?;
            let clip = g.compositor.CreateRectangleClip()?;
            v.SetClip(&clip)?;
            self.glass_layer.Children()?.InsertAtTop(&v)?;
            self.panes.push(Glass { v, clip, last: None });
        }
        let s = self.scale;
        for (i, p) in self.panes.iter_mut().enumerate() {
            let want = list.get(i).copied();
            if p.last == want {
                continue;
            }
            p.last = want;
            match want {
                None => p.v.SetIsVisible(false)?,
                Some(q) => {
                    p.v.SetIsVisible(q.opacity > 0.003 && q.r.w > 1.0)?;
                    p.v.SetOffset(Vector3 { X: q.r.x * s, Y: q.r.y * s, Z: 0.0 })?;
                    p.v.SetSize(Vector2 { X: q.r.w * s, Y: q.r.h * s })?;
                    p.v.SetOpacity(q.opacity)?;
                    p.clip.SetRight(q.r.w * s)?;
                    p.clip.SetBottom(q.r.h * s)?;
                    let c = Vector2 { X: q.radius * s, Y: q.radius * s };
                    p.clip.SetTopLeftRadius(c)?;
                    p.clip.SetTopRightRadius(c)?;
                    p.clip.SetBottomLeftRadius(c)?;
                    p.clip.SetBottomRightRadius(c)?;
                }
            }
        }
        Ok(())
    }

    /// Redraws the whole content. `w` and `h` are in physical pixels.
    pub fn draw(&mut self, g: &Gfx, w: i32, h: i32, f: impl FnOnce(&mut Cv)) -> Result<()> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let interop: ICompositionDrawingSurfaceInterop = self.surface.cast()?;
            if self.size != (w, h) {
                interop.Resize(SIZE { cx: w, cy: h })?;
                self.size = (w, h);
                let v = Vector2 { X: w as f32, Y: h as f32 };
                self.content.SetSize(v)?;
                self.root.SetSize(v)?;
            }
            let mut off = POINT::default();
            let ctx: ID2D1DeviceContext = interop.BeginDraw(None, &mut off)?;
            ctx.SetDpi(96.0, 96.0);
            let base = Matrix3x2 { M11: self.scale, M12: 0.0, M21: 0.0, M22: self.scale, M31: off.x as f32, M32: off.y as f32 };
            ctx.SetTransform(&base);
            ctx.Clear(Some(&color(0, 0.0)));
            ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = ctx.CreateSolidColorBrush(&color(0xffffff, 1.0), None)?;
            let mut cv = Cv { g, ctx: ctx.clone(), brush, base, alpha: 1.0, panes: vec![], scale: self.scale };
            f(&mut cv);
            let panes = std::mem::take(&mut cv.panes);
            drop(cv);
            interop.EndDraw()?;
            self.set_panes(g, &panes)
        }
    }
    /// A small picture above the content that can change alone.
    pub fn sprite(&self, g: &Gfx) -> Result<Sprite> {
        let v = g.compositor.CreateSpriteVisual()?;
        let surface = g.graphics.CreateDrawingSurface(Size { Width: 1.0, Height: 1.0 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
        v.SetBrush(&g.compositor.CreateSurfaceBrushWithSurface(&surface)?)?;
        self.root.Children()?.InsertAtTop(&v)?;
        Ok(Sprite { v, surface, size: (0, 0) })
    }
    pub fn size(&self) -> SizeInt32 {
        SizeInt32 { Width: self.size.0, Height: self.size.1 }
    }
}

/// A picture as a brush that fills whatever it is put on.
pub fn picture_brush(g: &Gfx, p: &Pixels) -> Result<CompositionSurfaceBrush> {
    let surface = g.graphics.CreateDrawingSurface(Size { Width: 1.0, Height: 1.0 }, DirectXPixelFormat::B8G8R8A8UIntNormalized, DirectXAlphaMode::Premultiplied)?;
    let b = g.compositor.CreateSurfaceBrushWithSurface(&surface)?;
    b.SetStretch(CompositionStretch::UniformToFill)?;
    let mut s = Sprite { v: g.compositor.CreateSpriteVisual()?, surface, size: (0, 0) };
    s.set(p)?;
    Ok(b)
}

pub struct Sprite {
    v: SpriteVisual,
    surface: CompositionDrawingSurface,
    size: (i32, i32),
}
impl Sprite {
    /// Where it is, in physical pixels; None hides it. Nothing shows above `top`.
    pub fn place(&self, q: Option<R>, opacity: f32, top: f32) {
        let _ = self.v.SetIsVisible(q.is_some());
        if let Some(q) = q {
            let _ = self.v.SetOffset(Vector3 { X: q.x.round(), Y: q.y.round(), Z: 0.0 });
            let _ = self.v.SetSize(Vector2 { X: q.w, Y: q.h });
            let _ = self.v.SetOpacity(opacity);
            if let Ok(c) = self.v.Compositor().and_then(|c| c.CreateInsetClipWithInsets(0.0, (top - q.y).max(0.0), 0.0, 0.0)) {
                let _ = self.v.SetClip(&c);
            }
        }
    }
    /// Uploads a picture. The compositor scales it.
    pub fn set(&mut self, p: &Pixels) -> Result<()> {
        let (w, h) = (p.w as i32, p.h as i32);
        if p.px.len() < (p.w * p.h * 4) as usize {
            return Err(E_INVALIDARG.into());
        }
        unsafe {
            let interop: ICompositionDrawingSurfaceInterop = self.surface.cast()?;
            if self.size != (w, h) {
                interop.Resize(SIZE { cx: w, cy: h })?;
                self.size = (w, h);
            }
            let mut off = POINT::default();
            let tex: windows::Win32::Graphics::Direct3D11::ID3D11Texture2D = interop.BeginDraw(None, &mut off)?;
            let r = (|| -> Result<()> {
                let ctx = tex.GetDevice()?.GetImmediateContext()?;
                let to = windows::Win32::Graphics::Direct3D11::D3D11_BOX { left: off.x as u32, top: off.y as u32, front: 0, right: (off.x + w) as u32, bottom: (off.y + h) as u32, back: 1 };
                ctx.UpdateSubresource(&tex, 0, Some(&to), p.px.as_ptr() as _, p.w * 4, 0);
                Ok(())
            })();
            interop.EndDraw()?;
            r
        }
    }
}

/// Immediate mode canvas in logical pixels.
pub struct Cv<'a> {
    pub g: &'a Gfx,
    pub ctx: ID2D1DeviceContext,
    pub brush: ID2D1SolidColorBrush,
    pub base: Matrix3x2,
    pub alpha: f32,
    pub panes: Vec<Pane>,
    pub scale: f32,
}

impl Cv<'_> {
    pub fn ink(&self, rgb: u32, a: f32) -> &ID2D1SolidColorBrush {
        unsafe { self.brush.SetColor(&color(rgb, (a * self.alpha).clamp(0.0, 1.0))) };
        &self.brush
    }
    fn rounded(q: R, radius: f32) -> D2D1_ROUNDED_RECT {
        let k = soft(q, radius);
        D2D1_ROUNDED_RECT { rect: q.d2d(), radiusX: k, radiusY: k }
    }
    pub fn fill(&self, q: R, radius: f32, rgb: u32, a: f32) {
        if a * self.alpha <= 0.002 || q.w <= 0.0 || q.h <= 0.0 {
            return;
        }
        unsafe { self.ctx.FillRoundedRectangle(&Self::rounded(q, radius), self.ink(rgb, a)) }
    }
    pub fn stroke(&self, q: R, radius: f32, rgb: u32, a: f32) {
        let q = r(q.x + 0.5, q.y + 0.5, q.w - 1.0, q.h - 1.0);
        unsafe { self.ctx.DrawRoundedRectangle(&Self::rounded(q, radius - 0.5), self.ink(rgb, a), 1.0, None) }
    }
    /// Soft light inside a rounded box: an oval that is brightest in its middle.
    #[allow(clippy::too_many_arguments)]
    pub fn glow(&self, q: R, radius: f32, at: (f32, f32), size: (f32, f32), rgb: u32, a: f32) {
        let a = a * self.alpha;
        if a <= 0.002 || q.w <= 0.0 || q.h <= 0.0 {
            return;
        }
        // Falls off like a bell, so no edge shows.
        let stops: [D2D1_GRADIENT_STOP; 9] = std::array::from_fn(|i| {
            let t = i as f32 / 8.0;
            D2D1_GRADIENT_STOP { position: t, color: color(rgb, a * (1.0 - t * t).powi(3)) }
        });
        unsafe {
            let p = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: Vector2 { X: at.0, Y: at.1 }, gradientOriginOffset: Vector2::default(), radiusX: size.0, radiusY: size.1 };
            let Some(b) = self.stops(&stops).and_then(|s| self.ctx.CreateRadialGradientBrush(&p, None, &s).ok()) else { return };
            self.ctx.FillRoundedRectangle(&Self::rounded(q, radius), &b)
        }
    }
    /// A box whose strength changes from left over the middle to the right.
    pub fn ray(&self, q: R, rgb: u32, a: [f32; 3]) {
        if a.iter().all(|a| a * self.alpha <= 0.002) || q.w <= 0.0 || q.h <= 0.0 {
            return;
        }
        let stops: [D2D1_GRADIENT_STOP; 3] = std::array::from_fn(|i| D2D1_GRADIENT_STOP { position: i as f32 / 2.0, color: color(rgb, a[i] * self.alpha) });
        unsafe {
            let p = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: Vector2 { X: q.x, Y: 0.0 }, endPoint: Vector2 { X: q.x + q.w, Y: 0.0 } };
            let Some(b) = self.stops(&stops).and_then(|s| self.ctx.CreateLinearGradientBrush(&p, None, &s).ok()) else { return };
            self.ctx.FillRectangle(&q.d2d(), &b)
        }
    }
    fn stops(&self, s: &[D2D1_GRADIENT_STOP]) -> Option<ID2D1GradientStopCollection> {
        let t: &ID2D1RenderTarget = &self.ctx;
        unsafe { t.CreateGradientStopCollection(s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok() }
    }
    /// An island: glass, dark tint, hairline border. `tint` is 0.66 on the bar.
    pub fn island(&mut self, q: R, radius: f32, tint: f32) {
        let a = self.alpha;
        self.panes.push(Pane { r: q, radius: soft(q, radius), opacity: a });
        self.fill(q, radius, back(), dense(tint));
        self.stroke(q, radius, fg(), 0.09);
    }
    #[allow(clippy::too_many_arguments)]
    fn put(&self, family: u8, s: &str, x: f32, y: f32, size: f32, weight: u32, rgb: u32, a: f32, align: Align, max: f32) -> f32 {
        if s.is_empty() || max <= 1.0 {
            return 0.0;
        }
        let Ok((l, w, _)) = self.g.layout(FontKey(family, (size * 4.0) as u32, weight), s, max) else { return 0.0 };
        let w = w.min(max);
        let x = match align {
            Align::Left => x,
            Align::Center => x - w / 2.0,
            Align::Right => x - w,
        };
        if a * self.alpha > 0.002 {
            unsafe { self.ctx.DrawTextLayout(Vector2 { X: x, Y: y }, &l, self.ink(rgb, a), D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT) }
        }
        w
    }
    /// Text whose vertical middle is `cy`. Returns the width.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, s: &str, x: f32, cy: f32, size: f32, weight: u32, rgb: u32, a: f32, align: Align, max: f32) -> f32 {
        self.put(0, s, x, cy - size * 0.62, size, weight, rgb, a, align, max)
    }
    pub fn mono(&self, s: &str, x: f32, cy: f32, size: f32, rgb: u32, a: f32, align: Align) -> f32 {
        self.put(2, s, x, cy - size * 0.66, size, 400, rgb, a, align, 1e5)
    }
    /// Material symbol centred on a point.
    #[allow(clippy::too_many_arguments)]
    pub fn icon(&self, name: &str, cx: f32, cy: f32, size: f32, filled: bool, rgb: u32, a: f32) {
        self.put(1, name, cx, cy - size / 2.0, size, filled as u32, rgb, a, Align::Center, 1e5);
    }
    pub fn pixels(&self, art: &Art, x: f32, y: f32, dot: f32, palette: fn(char) -> Option<u32>) {
        unsafe {
            self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_ALIASED);
            for (j, row) in art.iter().enumerate() {
                // Neighbouring dots of one colour become one rectangle.
                let mut run: Option<(usize, u32)> = None;
                let end = row.chars().count();
                for (i, c) in row.chars().chain(std::iter::once('.')).enumerate() {
                    let p = if i < end { palette(c) } else { None };
                    if run.map(|v| v.1) != p {
                        if let Some((from, rgb)) = run {
                            let q = r(x + from as f32 * dot, y + j as f32 * dot, (i - from) as f32 * dot, dot);
                            self.ctx.FillRectangle(&q.d2d(), self.ink(rgb, 1.0));
                        }
                        run = p.map(|rgb| (i, rgb));
                    }
                }
            }
            self.ctx.SetAntialiasMode(D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
    }
    pub fn bitmap(&self, b: &ID2D1Bitmap1, q: R, a: f32) {
        unsafe { self.ctx.DrawBitmap(b, Some(&q.d2d()), a * self.alpha, D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None) }
    }
    /// Picture that fills a rounded box, cropped to its middle.
    pub fn cover(&self, b: &ID2D1Bitmap1, q: R, radius: f32, a: f32) {
        unsafe {
            let s = b.GetSize();
            let k = (q.w / s.width.max(1.0)).max(q.h / s.height.max(1.0));
            let Ok(br) = self.ctx.CreateBitmapBrush(b, None, None) else { return };
            br.SetInterpolationMode1(D2D1_INTERPOLATION_MODE_LINEAR);
            br.SetOpacity(a * self.alpha);
            br.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: q.x + (q.w - s.width * k) / 2.0, M32: q.y + (q.h - s.height * k) / 2.0 });
            self.ctx.FillRoundedRectangle(&Self::rounded(q, radius), &br);
        }
    }
    pub fn clip(&mut self, q: R, f: impl FnOnce(&mut Self)) {
        unsafe { self.ctx.PushAxisAlignedClip(&q.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE) };
        f(self);
        unsafe { self.ctx.PopAxisAlignedClip() };
    }
    /// Scales around a point; glass is not affected.
    pub fn zoom(&mut self, cx: f32, cy: f32, kx: f32, ky: f32, f: impl FnOnce(&mut Self)) {
        let m = Matrix3x2 { M11: kx, M12: 0.0, M21: 0.0, M22: ky, M31: cx - cx * kx, M32: cy - cy * ky };
        self.with(m, f)
    }
    /// Moves everything drawn inside, the glass too.
    pub fn shift(&mut self, x: f32, y: f32, f: impl FnOnce(&mut Self)) {
        let from = self.panes.len();
        self.with(Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: x, M32: y }, f);
        for p in &mut self.panes[from..] {
            (p.r.x, p.r.y) = (p.r.x + x, p.r.y + y);
        }
    }
    pub fn rotate(&mut self, cx: f32, cy: f32, deg: f32, f: impl FnOnce(&mut Self)) {
        let (s, c) = deg.to_radians().sin_cos();
        let m = Matrix3x2 { M11: c, M12: s, M21: -s, M22: c, M31: cx - cx * c + cy * s, M32: cy - cx * s - cy * c };
        self.with(m, f)
    }
    /// Leans everything sideways around a point.
    pub fn with_skew(&mut self, cx: f32, cy: f32, k: f32, f: impl FnOnce(&mut Self)) {
        let _ = cx;
        self.with(Matrix3x2 { M11: 1.0, M12: 0.0, M21: k, M22: 1.0, M31: -cy * k, M32: 0.0 }, f)
    }
    fn with(&mut self, m: Matrix3x2, f: impl FnOnce(&mut Self)) {
        let old = self.base;
        self.base = mul(m, old);
        unsafe { self.ctx.SetTransform(&self.base) };
        f(self);
        self.base = old;
        unsafe { self.ctx.SetTransform(&old) };
    }
    pub fn fade(&mut self, a: f32, f: impl FnOnce(&mut Self)) {
        if a <= 0.003 {
            return;
        }
        let old = self.alpha;
        self.alpha *= a;
        f(self);
        self.alpha = old;
    }
    /// Premultiplied BGRA pixels to a bitmap.
    pub fn upload(&self, px: &[u8], w: u32, h: u32) -> Result<ID2D1Bitmap1> {
        let props = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
            bitmapOptions: D2D1_BITMAP_OPTIONS_NONE,
            ..Default::default()
        };
        if px.len() < (w * h * 4) as usize {
            return Err(E_INVALIDARG.into());
        }
        unsafe { self.ctx.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as _), w * 4, &props) }
    }
}

fn mul(a: Matrix3x2, b: Matrix3x2) -> Matrix3x2 {
    Matrix3x2 {
        M11: a.M11 * b.M11 + a.M12 * b.M21,
        M12: a.M11 * b.M12 + a.M12 * b.M22,
        M21: a.M21 * b.M11 + a.M22 * b.M21,
        M22: a.M21 * b.M12 + a.M22 * b.M22,
        M31: a.M31 * b.M11 + a.M32 * b.M21 + b.M31,
        M32: a.M31 * b.M12 + a.M32 * b.M22 + b.M32,
    }
}

/// Raw picture, safe to pass between threads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pixels {
    pub w: u32,
    pub h: u32,
    pub px: Vec<u8>,
}

#[allow(dead_code)]
pub fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}
pub fn now() -> f64 {
    now_ms()
}
