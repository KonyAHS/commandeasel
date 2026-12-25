//! A small painter over Direct2D/DirectWrite. All coordinates are DIPs.

use super::theme::{Color, Stops, rgb};
use crate::core::item::{Icon, Picture};
use crate::platform::shell::{self, Pixels};
use crate::platform;
use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::UI::WindowsAndMessaging::WM_APP;
use windows::core::{Interface, Result, w};
use windows_numerics::{Matrix3x2, Vector2};

/// Posted when a shell icon finished loading.
pub const WM_ICON: u32 = WM_APP + 3;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn inset(&self, dx: f32, dy: f32) -> Self {
        Self::new(self.x + dx, self.y + dy, self.w - 2.0 * dx, self.h - 2.0 * dy)
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn lerp(&self, to: &Rect, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Self::new(m(self.x, to.x), m(self.y, to.y), m(self.w, to.w), m(self.h, to.h))
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.right(), bottom: self.bottom() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Title,
    Body,
    Small,
    /// The big number on the answer card.
    Hero,
    HeroSmall,
    /// Pane headings, in the face XP used for window titles.
    Caption,
    /// Lower-case italic on the green button.
    Go,
    Input,
    Glyph,
    GlyphSmall,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// Device-independent resources, created once.
pub struct Kit {
    pub d2d: ID2D1Factory,
    dwrite: IDWriteFactory,
    formats: HashMap<Font, IDWriteTextFormat>,
    icons: Icons,
}

impl Kit {
    pub fn new() -> Result<Self> {
        unsafe {
            let d2d: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut formats = HashMap::new();
            let (regular, semi, bold) =
                (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_WEIGHT_BOLD);
            let text = w!("Segoe UI Variable Text");
            let display = w!("Segoe UI Variable Display");
            for (font, family, weight, italic, size) in [
                (Font::Title, text, regular, false, 14.5),
                (Font::Body, text, regular, false, 13.0),
                (Font::Small, w!("Segoe UI Variable Small"), regular, false, 11.5),
                (Font::Hero, display, semi, false, 30.0),
                (Font::HeroSmall, display, semi, false, 21.0),
                (Font::Caption, w!("Trebuchet MS"), bold, false, 14.0),
                (Font::Go, w!("Franklin Gothic Medium"), regular, true, 19.0),
                (Font::Input, text, regular, false, 18.0),
                (Font::Glyph, w!("Segoe Fluent Icons"), regular, false, 16.0),
                (Font::GlyphSmall, w!("Segoe Fluent Icons"), regular, false, 13.0),
            ] {
                let f = dwrite.CreateTextFormat(
                    family,
                    None,
                    weight,
                    if italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL },
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    w!("en-us"),
                )?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let dots = dwrite.CreateEllipsisTrimmingSign(&f)?;
                let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() };
                f.SetTrimming(&trim, &dots)?;
                formats.insert(font, f);
            }
            Ok(Self { d2d, dwrite, formats, icons: Icons::start() })
        }
    }

    fn layout(&self, text: &str, font: Font, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe { self.dwrite.CreateTextLayout(&wide, &self.formats[&font], w.max(0.0), h) }
    }

    pub fn measure(&self, text: &str, font: Font) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.layout(text, font, 4000.0, 100.0) {
            Ok(l) if unsafe { l.GetMetrics(&mut m) }.is_ok() => m.widthIncludingTrailingWhitespace,
            _ => 0.0,
        }
    }

    /// Blocks until all requested icons arrived. For screenshots.
    pub fn wait_for_icons(&self) {
        for _ in 0..400 {
            if self.icons.idle() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

pub fn software_target() -> D2D1_RENDER_TARGET_PROPERTIES {
    // The palette is small and mostly still. Drawing it on the CPU takes a few
    // milliseconds and avoids loading a GPU driver (tens of MB, slow first frame).
    D2D1_RENDER_TARGET_PROPERTIES {
        r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
        pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
        ..Default::default()
    }
}

/// How the keys of picture bitmaps start.
const PICTURE: &str = "picture|";

/// Resources bound to one render target.
pub struct Painter {
    pub target: ID2D1RenderTarget,
    solid: ID2D1SolidColorBrush,
    gradients: RefCell<HashMap<usize, ID2D1LinearGradientBrush>>,
    bitmaps: RefCell<HashMap<String, Option<ID2D1Bitmap>>>,
}

pub struct Canvas<'a> {
    pub kit: &'a Kit,
    p: &'a Painter,
    scale: f32,
}

impl Painter {
    pub fn new(target: ID2D1RenderTarget) -> Result<Self> {
        let solid = unsafe { target.CreateSolidColorBrush(&rgb(0), None)? };
        Ok(Self { target, solid, gradients: RefCell::default(), bitmaps: RefCell::default() })
    }

    /// Drops pictures, and icons once there are too many to be worth keeping.
    pub fn trim(&self) {
        let mut bitmaps = self.bitmaps.borrow_mut();
        bitmaps.retain(|key, _| !key.starts_with(PICTURE));
        if bitmaps.len() > 300 {
            bitmaps.clear();
        }
    }

    pub fn frame(&self, kit: &Kit, dpi: f32, paint: impl FnOnce(&Canvas)) -> Result<()> {
        unsafe {
            self.target.SetDpi(dpi, dpi);
            self.target.BeginDraw();
            paint(&Canvas { kit, p: self, scale: dpi / 96.0 });
            self.target.EndDraw(None, None)
        }
    }
}

fn round(r: Rect, radius: f32) -> D2D1_ROUNDED_RECT {
    D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }
}

impl Canvas<'_> {
    fn brush(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.p.solid.SetColor(&c) };
        &self.p.solid
    }

    fn gradient(&self, stops: Stops, from: (f32, f32), to: (f32, f32), alpha: f32) -> Option<ID2D1LinearGradientBrush> {
        let key = stops.as_ptr() as usize;
        let mut cache = self.p.gradients.borrow_mut();
        if !cache.contains_key(&key) {
            let s: Vec<_> =
                stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: rgb(*c) }).collect();
            let brush = unsafe {
                let c = self.p.target.CreateGradientStopCollection(&s, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
                self.p.target.CreateLinearGradientBrush(&Default::default(), None, &c).ok()?
            };
            cache.insert(key, brush);
        }
        let b = cache[&key].clone();
        unsafe {
            b.SetStartPoint(Vector2 { X: from.0, Y: from.1 });
            b.SetEndPoint(Vector2 { X: to.0, Y: to.1 });
            b.SetOpacity(alpha);
        }
        Some(b)
    }

    pub fn clear(&self, c: u32) {
        unsafe { self.p.target.Clear(Some(&rgb(c))) };
    }
    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        unsafe { self.p.target.FillRoundedRectangle(&round(r, radius), self.brush(c)) };
    }
    pub fn stroke(&self, r: Rect, radius: f32, c: Color, width: f32) {
        // Keep the whole line inside `r`.
        let r = r.inset(width / 2.0, width / 2.0);
        unsafe { self.p.target.DrawRoundedRectangle(&round(r, radius), self.brush(c), width, None) };
    }
    pub fn line(&self, a: (f32, f32), b: (f32, f32), c: Color, width: f32) {
        let v = |p: (f32, f32)| Vector2 { X: p.0, Y: p.1 };
        unsafe { self.p.target.DrawLine(v(a), v(b), self.brush(c), width, None) };
    }
    /// Top-to-bottom gradient.
    pub fn fill_down(&self, r: Rect, radius: f32, stops: Stops) {
        self.fill_down_alpha(r, radius, stops, 1.0);
    }
    pub fn fill_down_alpha(&self, r: Rect, radius: f32, stops: Stops, alpha: f32) {
        if let Some(b) = self.gradient(stops, (0.0, r.y), (0.0, r.bottom()), alpha) {
            unsafe { self.p.target.FillRoundedRectangle(&round(r, radius), &b) };
        }
    }
    /// Horizontal line that fades out at both ends, like the one in the XP Start menu.
    pub fn hairline(&self, r: Rect, c: u32) {
        let stop = |position, a| D2D1_GRADIENT_STOP { position, color: super::theme::rgba(c, a) };
        let stops = [stop(0.0, 0.0), stop(0.25, 1.0), stop(0.75, 1.0), stop(1.0, 0.0)];
        let ends = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
            startPoint: Vector2 { X: r.x, Y: 0.0 },
            endPoint: Vector2 { X: r.right(), Y: 0.0 },
        };
        unsafe {
            let t = &self.p.target;
            if let Ok(s) = t.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
                && let Ok(b) = t.CreateLinearGradientBrush(&ends, None, &s)
            {
                t.FillRectangle(&r.d2d(), &b);
            }
        }
    }

    pub fn clip<T>(&self, r: Rect, f: impl FnOnce() -> T) -> T {
        unsafe {
            self.p.target.PushAxisAlignedClip(&r.d2d(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            let v = f();
            self.p.target.PopAxisAlignedClip();
            v
        }
    }

    pub fn text(&self, s: &str, font: Font, r: Rect, c: Color, align: Align) {
        self.text_marked(s, font, r, c, align, &[], c);
    }

    /// Text with some UTF-16 ranges emphasised.
    #[allow(clippy::too_many_arguments)]
    pub fn text_marked(&self, s: &str, font: Font, r: Rect, c: Color, align: Align, marks: &[(u32, u32)], mark: Color) {
        if s.is_empty() || r.w <= 0.0 {
            return;
        }
        let Ok(l) = self.kit.layout(s, font, r.w, r.h) else { return };
        unsafe {
            let _ = l.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            if !marks.is_empty()
                && let Ok(b) = self.p.target.CreateSolidColorBrush(&mark, None)
            {
                for (start, len) in marks {
                    let range = DWRITE_TEXT_RANGE { startPosition: *start, length: *len };
                    let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                    let _ = l.SetDrawingEffect(&b, range);
                }
            }
            self.p.target.DrawTextLayout(
                Vector2 { X: r.x, Y: r.y },
                &l,
                self.brush(c),
                D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT | D2D1_DRAW_TEXT_OPTIONS_CLIP,
            );
        }
    }

    pub fn glyph(&self, g: char, font: Font, r: Rect, c: Color) {
        self.text(g.encode_utf8(&mut [0; 4]), font, r, c, Align::Center);
    }

    pub fn icon(&self, icon: &Icon, r: Rect) {
        match icon {
            Icon::Glyph(g, tone) => {
                let radius = r.w * 0.24;
                self.fill_down(r, radius, super::theme::tile(*tone));
                // The gloss that made every XP icon look freshly polished.
                self.fill(
                    Rect::new(r.x + 1.5, r.y + 1.0, r.w - 3.0, r.h * 0.42),
                    radius * 0.8,
                    super::theme::rgba(0xffffff, 0.22),
                );
                self.glyph(*g, Font::Glyph, r, rgb(0xffffff));
            }
            Icon::Shell(name) => {
                let px = (r.w * self.scale).round() as i32;
                if let Some(b) = self.bitmap(name, px) {
                    unsafe {
                        let s = b.GetSize();
                        // Smaller icons are centred, not blown up.
                        let k = (r.w / s.width).min(r.h / s.height).min(1.0);
                        let (w, h) = (s.width * k, s.height * k);
                        let at = Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
                        self.p.target.DrawBitmap(
                            &b,
                            Some(&at.d2d()),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                } else {
                    self.fill(r.inset(3.0, 3.0), 6.0, super::theme::rgba(0x8899bb, 0.18));
                }
            }
            Icon::Picture(p) => {
                self.picture("tile", p, &p.tile, r, r.w * 0.24);
                // Dark pictures would melt into the night theme.
                self.stroke(r, r.w * 0.24, super::theme::rgba(0x8899bb, 0.45), 1.0);
            }
        }
    }

    fn bitmap(&self, name: &str, px: i32) -> Option<ID2D1Bitmap> {
        let key = format!("{px}|{name}");
        if let Some(b) = self.p.bitmaps.borrow().get(&key) {
            return b.clone();
        }
        let loaded = self.kit.icons.get(&key, name, px)?;
        let bitmap = loaded.and_then(|p| self.upload(&p));
        self.p.bitmaps.borrow_mut().insert(key, bitmap.clone());
        bitmap
    }

    fn upload(&self, p: &Pixels) -> Option<ID2D1Bitmap> {
        let format =
            D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED };
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: format,
            dpiX: 96.0 * self.scale,
            dpiY: 96.0 * self.scale,
        };
        let size = D2D_SIZE_U { width: p.width, height: p.height };
        unsafe { self.p.target.CreateBitmap(size, Some(p.data.as_ptr() as _), p.width * 4, &props) }.ok()
    }

    /// The largest place in the top centre of `r` for a preview, not enlarged.
    pub fn preview_rect(p: &Picture, r: Rect) -> Rect {
        let (w, h) = (p.preview.width as f32, p.preview.height as f32);
        let k = (r.w / w).min(r.h / h).min(1.0);
        Rect::new(r.x + (r.w - w * k) / 2.0, r.y, w * k, h * k)
    }

    pub fn preview(&self, p: &Picture, r: Rect) {
        self.picture("preview", p, &p.preview, r, 6.0);
    }

    fn picture(&self, size: &str, p: &Picture, pixels: &Pixels, r: Rect, radius: f32) {
        let key = format!("{PICTURE}{size}|{}", p.id);
        let known = self.p.bitmaps.borrow().get(&key).cloned();
        let Some(b) = known.unwrap_or_else(|| {
            let b = self.upload(pixels);
            self.p.bitmaps.borrow_mut().insert(key, b.clone());
            b
        }) else {
            return;
        };
        unsafe {
            let s = b.GetSize();
            let look = D2D1_BITMAP_BRUSH_PROPERTIES {
                extendModeX: D2D1_EXTEND_MODE_CLAMP,
                extendModeY: D2D1_EXTEND_MODE_CLAMP,
                interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
            };
            let place = D2D1_BRUSH_PROPERTIES {
                opacity: 1.0,
                transform: Matrix3x2 { M11: r.w / s.width, M22: r.h / s.height, M31: r.x, M32: r.y, ..Default::default() },
            };
            if let Ok(brush) = self.p.target.CreateBitmapBrush(&b, Some(&look), Some(&place)) {
                self.p.target.FillRoundedRectangle(&round(r, radius), &brush);
            }
        }
    }

    /// The easel: a framed picture of rolling hills on three legs.
    pub fn logo(&self, r: Rect) {
        let k = r.w / 32.0;
        let at = |x: f32, y: f32| (r.x + x * k, r.y + y * k);
        let wood = rgb(0xC9762B);
        for (a, b) in [((11.0, 20.0), (6.5, 30.5)), ((21.0, 20.0), (25.5, 30.5)), ((16.0, 20.0), (16.0, 28.5))] {
            self.line(at(a.0, a.1), at(b.0, b.1), wood, 2.4 * k);
        }
        self.line(at(16.0, 0.8), at(16.0, 5.0), wood, 2.4 * k);
        let (x, y) = at(2.5, 3.5);
        let board = Rect::new(x, y, 27.0 * k, 19.5 * k);
        self.fill(board, 3.0 * k, rgb(0xFFFFFF));
        let picture = board.inset(1.9 * k, 1.9 * k);
        const SKY: Stops = &[(0.0, 0x2E7DF0), (0.65, 0x9CCBFF), (1.0, 0xDDEEFF)];
        const HILL: Stops = &[(0.0, 0x8FD14F), (1.0, 0x3E9B2F)];
        self.fill_down(picture, 1.4 * k, SKY);
        self.clip(picture, || {
            self.fill_down(Rect::new(x - 5.0 * k, y + 10.5 * k, 27.0 * k, 22.0 * k), 11.0 * k, HILL);
            self.fill_down(Rect::new(x + 11.0 * k, y + 12.5 * k, 26.0 * k, 20.0 * k), 10.0 * k, HILL);
            self.fill(Rect::new(x + 18.5 * k, y + 4.2 * k, 4.4 * k, 4.4 * k), 2.2 * k, rgb(0xFFD45C));
        });
        self.line(at(3.0, 24.0), at(29.0, 24.0), rgb(0xE08C38), 2.6 * k);
    }
}

type Loaded = Option<Arc<shell::Pixels>>;

#[derive(Default)]
struct IconState {
    /// Newest request last; the loader takes from the end.
    wanted: Vec<(String, String, i32)>,
    ready: HashMap<String, Loaded>,
    busy: bool,
}

/// Loads shell icons on a thread of their own, most recently needed first.
struct Icons(Arc<(Mutex<IconState>, Condvar)>);

impl Icons {
    fn start() -> Self {
        let shared: Arc<(Mutex<IconState>, Condvar)> = Arc::default();
        let s = shared.clone();
        platform::spawn("icons", move || {
            let (state, signal) = &*s;
            let mut guard = state.lock().unwrap();
            loop {
                guard.busy = false;
                let Some((key, name, px)) = guard.wanted.pop() else {
                    guard = signal.wait(guard).unwrap();
                    continue;
                };
                guard.busy = true;
                drop(guard);
                let icon = shell::icon(&name, px).map(Arc::new);
                guard = state.lock().unwrap();
                guard.ready.insert(key, icon);
                platform::post(WM_ICON, 0, 0);
            }
        });
        Self(shared)
    }

    /// Outer `None`: still loading. Inner `None`: there is no icon. A finished icon
    /// is handed over once; the painter keeps the bitmap.
    fn get(&self, key: &str, name: &str, px: i32) -> Option<Loaded> {
        let mut s = self.0.0.lock().unwrap();
        if let Some(r) = s.ready.remove(key) {
            return Some(r);
        }
        if !s.wanted.iter().any(|w| w.0 == key) {
            // Forget what scrolled by long ago.
            if s.wanted.len() > 40 {
                s.wanted.remove(0);
            }
            s.wanted.push((key.into(), name.into(), px));
            self.0.1.notify_one();
        }
        None
    }

    fn idle(&self) -> bool {
        let s = self.0.0.lock().unwrap();
        s.wanted.is_empty() && !s.busy
    }
}

pub fn as_target<T: Interface>(t: &T) -> Result<ID2D1RenderTarget> {
    t.cast()
}
