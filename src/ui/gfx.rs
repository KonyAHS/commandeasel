//! A small painter that draws straight into memory. Coordinates are DIPs.
//!
//! The palette needs a few rounded boxes, lines, pictures and text. DirectWrite lays
//! the text out and provides its glyphs; everything else is done here. Direct2D would
//! work too, but keeps some 75 MB for its software renderer once it drew anything.

use super::theme::{Color, Stops, rgb, rgba};
use crate::core::item::{Icon, Item, Picture};
use crate::core::map::Map;
use crate::platform;
use crate::platform::shell::{self, Pixels};
use std::cell::{Cell, RefCell};
use std::ffi::c_void;
use std::rc::Rc;
use std::sync::{Arc, Condvar, Mutex};
use windows::Win32::Foundation::{E_NOINTERFACE, FreeLibrary, HMODULE, RECT, S_OK};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::WM_APP;
use windows::core::{BOOL, GUID, HRESULT, IUnknown_Vtbl, Interface, Result, s, w};
use windows_numerics::Vector2;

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
    fn scaled(&self, k: f32) -> Self {
        Self::new(self.x * k, self.y * k, self.w * k, self.h * k)
    }
    fn intersect(&self, o: &Rect) -> Self {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        Self::new(x, y, (self.right().min(o.right()) - x).max(0.0), (self.bottom().min(o.bottom()) - y).max(0.0))
    }
}

#[derive(Clone, Copy)]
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

/// How glyph masks turn into opacity, so that text looks as heavy as elsewhere in Windows.
struct Gamma {
    params: IDWriteRenderingParams,
    contrast: f32,
    ratios: [f32; 4],
}

impl Gamma {
    fn new(dwrite: &IDWriteFactory2) -> Result<Self> {
        unsafe {
            let params = dwrite.CreateRenderingParams()?;
            let contrast = params.cast::<IDWriteRenderingParams1>()?.GetGrayscaleEnhancedContrast();
            // The curve DirectWrite's own shaders use, for gamma 1.0 to 2.2.
            const RATIOS: [[f32; 4]; 13] = [
                [0.0, 0.0, 0.0, 0.0],
                [0.0166, -0.0807, 0.2227, -0.0751],
                [0.0350, -0.1760, 0.4325, -0.1370],
                [0.0543, -0.2821, 0.6302, -0.1876],
                [0.0739, -0.3963, 0.8167, -0.2287],
                [0.0933, -0.5161, 0.9926, -0.2616],
                [0.1121, -0.6395, 1.1588, -0.2877],
                [0.1300, -0.7649, 1.3159, -0.3080],
                [0.1469, -0.8911, 1.4644, -0.3234],
                [0.1627, -1.0170, 1.6051, -0.3347],
                [0.1773, -1.1420, 1.7385, -0.3426],
                [0.1908, -1.2652, 1.8650, -0.3476],
                [0.2031, -1.3864, 1.9851, -0.3501],
            ];
            let row = (params.GetGamma() * 10.0 + 0.5) as usize;
            let mut ratios = RATIOS[row.clamp(10, 22) - 10];
            for (i, r) in ratios.iter_mut().enumerate() {
                *r *= if i % 2 == 0 { 65536.0 / 65025.0 } else { 256.0 / 255.0 };
            }
            Ok(Self { params, contrast, ratios })
        }
    }

    /// Opacity for every mask value when writing in this colour.
    fn curve(&self, c: Color) -> [f32; 256] {
        let k = self.contrast * (3.0 - 4.0 * (c.r * 0.30 + c.g * 0.59 + c.b * 0.11)).clamp(0.0, 1.0);
        let f = c.r * 0.25 + c.g * 0.5 + c.b * 0.25;
        let g = &self.ratios;
        std::array::from_fn(|i| {
            let a = i as f32 / 255.0;
            let a = a * (k + 1.0) / (a * k + 1.0);
            a + a * (1.0 - a) * ((g[0] * f + g[1]) * a + (g[2] * f + g[3]))
        })
    }
}

struct Fonts {
    dwrite: IDWriteFactory2,
    /// In the order of `Font`.
    formats: Vec<IDWriteTextFormat>,
    gamma: Gamma,
}

/// Fonts and icons, which do not depend on the window.
#[derive(Default)]
pub struct Kit {
    fonts: RefCell<Option<Rc<Fonts>>>,
    icons: Icons,
}

impl Fonts {
    fn new() -> Result<Self> {
        unsafe {
            let dwrite: IDWriteFactory2 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut formats = Vec::new();
            let (regular, semi, bold) =
                (DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_FONT_WEIGHT_BOLD);
            let text = w!("Segoe UI Variable Text");
            let display = w!("Segoe UI Variable Display");
            let glyphs = w!("Segoe Fluent Icons");
            for (family, weight, italic, size) in [
                (text, regular, false, 14.5),
                (text, regular, false, 13.0),
                (w!("Segoe UI Variable Small"), regular, false, 11.5),
                (display, semi, false, 30.0),
                (display, semi, false, 21.0),
                (w!("Trebuchet MS"), bold, false, 14.0),
                (w!("Franklin Gothic Medium"), regular, true, 19.0),
                (text, regular, false, 18.0),
                (glyphs, regular, false, 16.0),
                (glyphs, regular, false, 13.0),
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
                formats.push(f);
            }
            let gamma = Gamma::new(&dwrite)?;
            Ok(Self { dwrite, formats, gamma })
        }
    }
}

impl Kit {
    fn fonts(&self) -> Result<Rc<Fonts>> {
        let mut fonts = self.fonts.borrow_mut();
        if fonts.is_none() {
            *fonts = Some(Rc::new(Fonts::new()?));
        }
        Ok(fonts.clone().unwrap())
    }

    /// Lets go of the fonts until they are needed again.
    pub fn rest(&self) {
        self.fonts.take();
    }

    fn layout(&self, text: &str, font: Font, w: f32, h: f32) -> Result<IDWriteTextLayout> {
        let wide: Vec<u16> = text.encode_utf16().collect();
        let fonts = self.fonts()?;
        unsafe { fonts.dwrite.CreateTextLayout(&wide, &fonts.formats[font as usize], w.max(0.0), h) }
    }

    pub fn measure(&self, text: &str, font: Font) -> f32 {
        let mut m = DWRITE_TEXT_METRICS::default();
        match self.layout(text, font, 4000.0, 100.0) {
            Ok(l) if unsafe { l.GetMetrics(&mut m) }.is_ok() => m.widthIncludingTrailingWhitespace,
            _ => 0.0,
        }
    }

    /// Blocks until all requested icons arrived. For screenshots.
    #[cfg(feature = "tools")]
    pub fn wait_for_icons(&self) {
        for _ in 0..400 {
            if self.icons.idle() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}

/// The picture being drawn, and the icons in it.
#[derive(Default)]
pub struct Painter {
    /// Premultiplied BGRA, top row first.
    pixels: RefCell<Vec<u32>>,
    icons: RefCell<Map<Loaded>>,
    emoji: RefCell<Emoji>,
}

/// More icons than this are not worth keeping while the palette is closed.
const MANY_ICONS: usize = 48;

impl Painter {
    /// Gives memory back while there is nothing to show. Icons of `keep`, which
    /// will be on screen first the next time, stay.
    pub fn rest(&self, keep: &[Item]) {
        self.pixels.take();
        self.emoji.take();
        let mut icons = self.icons.borrow_mut();
        if icons.len() > MANY_ICONS {
            icons.retain(|key| {
                let name = key.split_once('|').map_or("", |k| k.1);
                keep.iter().any(|i| matches!(&i.icon, Icon::Shell(n) if n == name))
            });
        }
    }

    /// Draws a picture of `size` pixels and hands it to `done`.
    pub fn frame<T>(
        &self,
        kit: &Kit,
        size: (usize, usize),
        scale: f32,
        paint: impl FnOnce(&Canvas),
        done: impl FnOnce(&[u32]) -> T,
    ) -> T {
        let mut pixels = self.pixels.borrow_mut();
        if pixels.len() != size.0 * size.1 {
            *pixels = vec![0; size.0 * size.1];
        }
        let clip = Cell::new(Rect::new(0.0, 0.0, size.0 as f32, size.1 as f32));
        let (icons, emoji) = (&self.icons, &self.emoji);
        paint(&Canvas { kit, icons, emoji, pixels: RefCell::new(&mut pixels), width: size.0, clip, scale });
        done(&pixels)
    }
}

pub struct Canvas<'a> {
    pub kit: &'a Kit,
    icons: &'a RefCell<Map<Loaded>>,
    emoji: &'a RefCell<Emoji>,
    pixels: RefCell<&'a mut [u32]>,
    width: usize,
    /// In pixels, unlike everything callers pass in.
    clip: Cell<Rect>,
    scale: f32,
}

/// Premultiplied blue, green, red and alpha, 0 to 255.
type Bgra = [f32; 4];

fn premultiplied(c: Color, alpha: f32) -> Bgra {
    let a = c.a * alpha * 255.0;
    [c.b * a, c.g * a, c.r * a, a]
}

fn blend(to: &mut u32, c: &Bgra, cover: f32) {
    let rest = 1.0 - c[3] * cover / 255.0;
    let mut b = to.to_le_bytes();
    for (b, c) in b.iter_mut().zip(c) {
        *b = (c * cover + *b as f32 * rest + 0.5) as u8;
    }
    *to = u32::from_le_bytes(b);
}

/// How much of the pixel around (x, y) lies in a rounded box.
fn cover(r: &Rect, radius: f32, x: f32, y: f32) -> f32 {
    if radius > 0.0 {
        let dx = (r.x + radius - x).max(x - r.right() + radius);
        let dy = (r.y + radius - y).max(y - r.bottom() + radius);
        if dx > 0.0 && dy > 0.0 {
            return (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
        }
    }
    let part = |p: f32, from: f32, to: f32| (to.min(p + 0.5) - from.max(p - 0.5)).clamp(0.0, 1.0);
    part(x, r.x, r.right()) * part(y, r.y, r.bottom())
}

enum Paint<'a> {
    Solid(Color),
    /// Top-to-bottom gradient.
    Down(Stops, f32),
    /// Fades out at both ends.
    Hairline(u32),
    Image(&'a Pixels),
}

impl Paint<'_> {
    /// The colour at a place in `r`, both in pixels.
    fn at(&self, r: &Rect, x: f32, y: f32) -> Bgra {
        match self {
            Paint::Solid(c) => premultiplied(*c, 1.0),
            Paint::Down(stops, alpha) => {
                let t = ((y - r.y) / r.h).clamp(0.0, 1.0);
                let n = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1).max(1);
                let ((p, from), (q, to)) = (stops[n - 1], stops[n]);
                let (a, b) = (premultiplied(rgb(from), *alpha), premultiplied(rgb(to), *alpha));
                let k = ((t - p) / (q - p)).clamp(0.0, 1.0);
                std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
            }
            Paint::Hairline(c) => {
                let t = (x - r.x) / r.w;
                premultiplied(rgba(*c, (t.min(1.0 - t) * 4.0).clamp(0.0, 1.0)), 1.0)
            }
            Paint::Image(p) => {
                // Between the centres of the four nearest pixels.
                let side = |at: f32, n: u32| {
                    let at = (at * n as f32 - 0.5).clamp(0.0, n as f32 - 1.0);
                    (at as usize, (at as usize + 1).min(n as usize - 1), at.fract())
                };
                let (x0, x1, kx) = side((x - r.x) / r.w, p.width);
                let (y0, y1, ky) = side((y - r.y) / r.h, p.height);
                let px = |x: usize, y: usize, i: usize| p.data[(y * p.width as usize + x) * 4 + i] as f32;
                std::array::from_fn(|i| {
                    let top = px(x0, y0, i) * (1.0 - kx) + px(x1, y0, i) * kx;
                    let low = px(x0, y1, i) * (1.0 - kx) + px(x1, y1, i) * kx;
                    top * (1.0 - ky) + low * ky
                })
            }
        }
    }
}

impl Canvas<'_> {
    /// Rows and columns of whole pixels that `r` touches, inside the clip.
    fn touched(&self, r: &Rect) -> (std::ops::Range<usize>, std::ops::Range<usize>) {
        let c = r.intersect(&self.clip.get());
        if c.w <= 0.0 || c.h <= 0.0 {
            return (0..0, 0..0);
        }
        (c.x as usize..c.right().ceil() as usize, c.y as usize..c.bottom().ceil() as usize)
    }

    /// Fills a rounded box, or with a `line` width only its border on the inside.
    fn area(&self, r: Rect, radius: f32, line: f32, paint: Paint) {
        let (r, line) = (r.scaled(self.scale), line * self.scale);
        let radius = (radius * self.scale).min(r.w / 2.0).min(r.h / 2.0);
        let clip = self.clip.get();
        let hole = r.inset(line, line);
        let part = |x: f32, y: f32| {
            let c = cover(&r, radius, x, y) * cover(&clip, 0.0, x, y);
            if line > 0.0 { c - cover(&hole, (radius - line).max(0.0), x, y).min(c) } else { c }
        };
        let (columns, rows) = self.touched(&r);
        // Between the corners a row looks the same everywhere.
        let edge = radius.max(line);
        let from = ((r.x + edge).max(clip.x).ceil() as usize).clamp(columns.start, columns.end);
        let to = ((r.right() - edge).min(clip.right()).floor().max(0.0) as usize).clamp(from, columns.end);
        let mut pixels = self.pixels.borrow_mut();
        let even = matches!(paint, Paint::Solid(_) | Paint::Down(..));
        for y in rows {
            let row = &mut pixels[y * self.width..][..self.width];
            let y = y as f32 + 0.5;
            let flat = paint.at(&r, r.x, y);
            let color = |x: f32| if even { flat } else { paint.at(&r, x, y) };
            for x in (columns.start..from).chain(to..columns.end) {
                let at = x as f32 + 0.5;
                let c = part(at, y);
                if c > 0.0 {
                    blend(&mut row[x], &color(at), c);
                }
            }
            let c = if from < to { part(from as f32 + 0.5, y) } else { 0.0 };
            if c <= 0.0 {
                continue;
            }
            let run = &mut row[from..to];
            if even && flat[3] * c > 254.9 {
                let mut solid = 0;
                blend(&mut solid, &flat, 1.0);
                run.fill(solid);
            } else {
                run.iter_mut().enumerate().for_each(|(n, p)| blend(p, &color((from + n) as f32 + 0.5), c));
            }
        }
    }

    pub fn clear(&self, c: u32) {
        self.pixels.borrow_mut().fill(c | 0xff00_0000);
    }
    pub fn fill(&self, r: Rect, radius: f32, c: Color) {
        self.area(r, radius, 0.0, Paint::Solid(c));
    }
    /// The whole line stays inside `r`.
    pub fn stroke(&self, r: Rect, radius: f32, c: Color, width: f32) {
        self.area(r, radius + width / 2.0, width, Paint::Solid(c));
    }
    pub fn line(&self, a: (f32, f32), b: (f32, f32), c: Color, width: f32) {
        let k = self.scale;
        let (ax, ay, half) = (a.0 * k, a.1 * k, width * k / 2.0);
        let (dx, dy) = (b.0 * k - ax, b.1 * k - ay);
        let length = (dx * dx + dy * dy).sqrt();
        let (dx, dy) = (dx / length, dy / length);
        let bounds = Rect::new(a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs());
        let (columns, rows) = self.touched(&bounds.scaled(k).inset(-half - 1.0, -half - 1.0));
        let color = premultiplied(c, 1.0);
        let mut pixels = self.pixels.borrow_mut();
        // The line as a box lying on the x axis.
        let lying = Rect::new(0.0, -half, length, half * 2.0);
        for y in rows {
            for x in columns.clone() {
                let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                let c = cover(&lying, 0.0, px * dx + py * dy, py * dx - px * dy);
                if c > 0.0 {
                    blend(&mut pixels[y * self.width + x], &color, c);
                }
            }
        }
    }
    /// Top-to-bottom gradient.
    pub fn fill_down(&self, r: Rect, radius: f32, stops: Stops) {
        self.fill_down_alpha(r, radius, stops, 1.0);
    }
    pub fn fill_down_alpha(&self, r: Rect, radius: f32, stops: Stops, alpha: f32) {
        self.area(r, radius, 0.0, Paint::Down(stops, alpha));
    }
    /// Horizontal line that fades out at both ends, like the one in the XP Start menu.
    pub fn hairline(&self, r: Rect, c: u32) {
        self.area(r, 0.0, 0.0, Paint::Hairline(c));
    }

    pub fn clip<T>(&self, r: Rect, f: impl FnOnce() -> T) -> T {
        let before = self.clip.get();
        self.clip.set(before.intersect(&r.scaled(self.scale)));
        let v = f();
        self.clip.set(before);
        v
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
        let (Ok(l), Ok(fonts)) = (self.kit.layout(s, font, r.w, r.h), self.kit.fonts()) else {
            return;
        };
        unsafe {
            let _ = l.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            });
            for (start, len) in marks {
                let range = DWRITE_TEXT_RANGE { startPosition: *start, length: *len };
                let _ = l.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, range);
                // Any object will do; `Ink` only looks whether there is one.
                let _ = l.SetDrawingEffect(&fonts.dwrite, range);
            }
            let ink = Ink { calls: &INK, canvas: self, fonts: &fonts, color: c, mark };
            let this = ink.this();
            if let Some(renderer) = IDWriteTextRenderer::from_raw_borrowed(&this) {
                self.clip(r, || {
                    let _ = l.Draw(None, renderer, r.x, r.y);
                });
            }
        }
    }

    pub fn glyph(&self, g: char, font: Font, r: Rect, c: Color) {
        self.text(g.encode_utf8(&mut [0; 4]), font, r, c, Align::Center);
    }

    /// Draws glyphs with their baseline starting at (x, y), in DIPs.
    unsafe fn glyphs(
        &self,
        fonts: &Fonts,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: &DWRITE_GLYPH_RUN,
        c: Color,
    ) -> Result<()> {
        unsafe {
            let Some(face) = run.fontFace.as_ref() else {
                return Ok(());
            };
            if run.glyphCount == 0 {
                return Ok(());
            }
            let face: IDWriteFontFace2 = face.cast()?;
            if face.IsColorFont().as_bool() {
                if self.in_color(x, y, mode, run, &face, c).is_ok() {
                    return Ok(());
                }
                // Older versions of Windows 11 only have flat layers.
                if let Ok(layers) = fonts.dwrite.TranslateColorGlyphRun(x, y, run, None, mode, None, 0) {
                    while layers.MoveNext()?.as_bool() {
                        let l = &*layers.GetCurrentRun()?;
                        let own = Color { r: l.runColor.r, g: l.runColor.g, b: l.runColor.b, a: l.runColor.a * c.a };
                        let c = if l.paletteIndex == 0xffff { c } else { own };
                        self.masked(fonts, l.baselineOriginX, l.baselineOriginY, mode, &l.glyphRun, &face, c)?;
                    }
                    return Ok(());
                }
            }
            self.masked(fonts, x, y, mode, run, &face, c)
        }
    }

    /// Emoji with all their gradients, which only Direct2D can draw.
    unsafe fn in_color(
        &self,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: &DWRITE_GLYPH_RUN,
        face: &IDWriteFontFace2,
        c: Color,
    ) -> Result<()> {
        unsafe {
            let run = Scaled::new(run, self.scale);
            let (x, y, em) = (x * self.scale, y * self.scale, run.0.fontEmSize);
            // Whole pixels, so that a picture drawn once fits every place.
            let (left, base) = (x.round() - em.ceil(), y.round() - (em * 1.5).ceil());
            let glyphs = std::slice::from_raw_parts(run.0.glyphIndices, run.0.glyphCount as usize);
            let mut key: Vec<u32> = glyphs.iter().map(|g| *g as u32).collect();
            key.extend([em, c.r, c.g, c.b].map(f32::to_bits));
            // Tells fonts apart well enough; there is hardly ever more than one with emoji.
            key.push(face.GetGlyphCount() as u32);
            let mut emoji = self.emoji.borrow_mut();
            let emoji = &mut *emoji;
            let picture = match emoji.drawn.iter().find(|d| d.0 == key) {
                Some(d) => d.1.clone(),
                None => {
                    if emoji.direct2d.is_none() {
                        emoji.direct2d = Some(Direct2d::new()?);
                    }
                    let size = ((run.1.iter().sum::<f32>() + em * 2.0) as i32, (em * 2.5) as i32);
                    let at = (em.ceil(), (em * 1.5).ceil());
                    let p = Arc::new(emoji.direct2d.as_ref().unwrap().glyphs(size, at, mode, &run.0, c)?);
                    emoji.drawn.push((key, p.clone()));
                    p
                }
            };
            let at = Rect::new(left, base, picture.width as f32, picture.height as f32);
            let (columns, rows) = self.touched(&at);
            let mut pixels = self.pixels.borrow_mut();
            for y in rows {
                for x in columns.clone() {
                    let color = Paint::Image(&picture).at(&at, x as f32 + 0.5, y as f32 + 0.5);
                    blend(&mut pixels[y * self.width + x], &color, c.a);
                }
            }
            Ok(())
        }
    }

    #[allow(clippy::too_many_arguments)]
    unsafe fn masked(
        &self,
        fonts: &Fonts,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: &DWRITE_GLYPH_RUN,
        face: &IDWriteFontFace2,
        c: Color,
    ) -> Result<()> {
        unsafe {
            let k = self.scale;
            let run = Scaled::new(run, k);
            let (mut how, mut fit) = Default::default();
            face.GetRecommendedRenderingMode(
                run.0.fontEmSize,
                96.0,
                96.0,
                None,
                run.0.isSideways.as_bool(),
                DWRITE_OUTLINE_THRESHOLD_ANTIALIASED,
                mode,
                &fonts.gamma.params,
                &mut how,
                &mut fit,
            )?;
            if how == DWRITE_RENDERING_MODE_OUTLINE {
                how = DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC;
            }
            let shapes = fonts.dwrite.CreateGlyphRunAnalysis(
                &run.0,
                None,
                how,
                mode,
                fit,
                DWRITE_TEXT_ANTIALIAS_MODE_GRAYSCALE,
                x * k,
                y * k,
            )?;
            let b = shapes.GetAlphaTextureBounds(DWRITE_TEXTURE_ALIASED_1x1)?;
            let (w, h) = ((b.right - b.left).max(0) as usize, (b.bottom - b.top).max(0) as usize);
            let (columns, rows) = self.touched(&Rect::new(b.left as f32, b.top as f32, w as f32, h as f32));
            if columns.is_empty() || rows.is_empty() {
                return Ok(());
            }
            let mut mask = vec![0u8; w * h];
            shapes.CreateAlphaTexture(DWRITE_TEXTURE_ALIASED_1x1, &b, &mut mask)?;
            let (curve, color) = (fonts.gamma.curve(c), premultiplied(c, 1.0));
            let mut pixels = self.pixels.borrow_mut();
            for y in rows {
                let from = &mask[(y as i32 - b.top) as usize * w..][..w];
                for x in columns.clone() {
                    let m = from[(x as i32 - b.left) as usize];
                    if m > 0 {
                        blend(&mut pixels[y * self.width + x], &color, curve[m as usize]);
                    }
                }
            }
            Ok(())
        }
    }

    pub fn icon(&self, icon: &Icon, r: Rect) {
        match icon {
            Icon::Glyph(g, tone) => {
                let radius = r.w * 0.24;
                self.fill_down(r, radius, super::theme::tile(*tone));
                // The gloss that made every XP icon look freshly polished.
                self.fill(Rect::new(r.x + 1.5, r.y + 1.0, r.w - 3.0, r.h * 0.42), radius * 0.8, rgba(0xffffff, 0.22));
                self.glyph(*g, Font::Glyph, r, rgb(0xffffff));
            }
            Icon::Shell(name) => {
                let px = (r.w * self.scale).round() as i32;
                if let Some(p) = self.shell_icon(name, px) {
                    let (w, h) = (p.width as f32 / self.scale, p.height as f32 / self.scale);
                    // Smaller icons are centred, not blown up.
                    let k = (r.w / w).min(r.h / h).min(1.0);
                    let (w, h) = (w * k, h * k);
                    let at = Rect::new(r.x + (r.w - w) / 2.0, r.y + (r.h - h) / 2.0, w, h);
                    self.area(at, 0.0, 0.0, Paint::Image(&p));
                } else {
                    self.fill(r.inset(3.0, 3.0), 6.0, rgba(0x8899bb, 0.18));
                }
            }
            Icon::Picture(p) => {
                self.area(r, r.w * 0.24, 0.0, Paint::Image(&p.tile));
                // Dark pictures would melt into the night theme.
                self.stroke(r, r.w * 0.24, rgba(0x8899bb, 0.45), 1.0);
            }
        }
    }

    fn shell_icon(&self, name: &str, px: i32) -> Loaded {
        let key = format!("{px}|{name}");
        if let Some(p) = self.icons.borrow().get(&key) {
            return p.clone();
        }
        let loaded = self.kit.icons.get(&key, name, px)?;
        self.icons.borrow_mut().insert(&key, loaded.clone());
        loaded
    }

    /// The largest place in the top centre of `r` for a preview, not enlarged.
    pub fn preview_rect(p: &Picture, r: Rect) -> Rect {
        let (w, h) = (p.preview.width as f32, p.preview.height as f32);
        let k = (r.w / w).min(r.h / h).min(1.0);
        Rect::new(r.x + (r.w - w * k) / 2.0, r.y, w * k, h * k)
    }

    pub fn preview(&self, p: &Picture, r: Rect) {
        self.area(r, 6.0, 0.0, Paint::Image(&p.preview));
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

/// Emoji on screen, and what draws them.
#[derive(Default)]
struct Emoji {
    direct2d: Option<Direct2d>,
    drawn: Vec<(Vec<u32>, Arc<Pixels>)>,
}

/// Loaded only when there are emoji to draw, because it takes a lot of memory.
struct Direct2d {
    context: ID2D1DeviceContext7,
    target: ID2D1DCRenderTarget,
    /// Dropped last. Only unloading gives all of the memory back.
    _library: Library,
}

struct Library(HMODULE);

impl Drop for Library {
    fn drop(&mut self) {
        let _ = unsafe { FreeLibrary(self.0) };
    }
}

impl Direct2d {
    fn new() -> Result<Self> {
        type Create =
            unsafe extern "system" fn(D2D1_FACTORY_TYPE, *const GUID, *const c_void, *mut *mut c_void) -> HRESULT;
        unsafe {
            let library = Library(LoadLibraryW(w!("d2d1.dll"))?);
            let create = GetProcAddress(library.0, s!("D2D1CreateFactory")).ok_or(E_NOINTERFACE)?;
            let create: Create = std::mem::transmute(create);
            let mut factory = std::ptr::null_mut();
            create(D2D1_FACTORY_TYPE_SINGLE_THREADED, &ID2D1Factory::IID, std::ptr::null(), &mut factory).ok()?;
            let target = ID2D1Factory::from_raw(factory).CreateDCRenderTarget(&D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                ..Default::default()
            })?;
            Ok(Self { context: target.cast()?, target, _library: library })
        }
    }

    /// Glyphs on a transparent picture, with their baseline starting `at` a place in it.
    unsafe fn glyphs(
        &self,
        size: (i32, i32),
        at: (f32, f32),
        mode: DWRITE_MEASURING_MODE,
        run: &DWRITE_GLYPH_RUN,
        c: Color,
    ) -> Result<Pixels> {
        unsafe {
            let info = shell::bitmap_info(size.0, size.1);
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let before = SelectObject(dc, bitmap.into());
            let draw = || -> Result<Vec<u8>> {
                let t = &self.target;
                t.BindDC(dc, &RECT { right: size.0, bottom: size.1, ..Default::default() })?;
                t.SetDpi(96.0, 96.0);
                let brush = t.CreateSolidColorBrush(&D2D1_COLOR_F { r: c.r, g: c.g, b: c.b, a: 1.0 }, None)?;
                t.BeginDraw();
                t.Clear(None);
                let at = Vector2 { X: at.0, Y: at.1 };
                let snap = D2D1_COLOR_BITMAP_GLYPH_SNAP_OPTION_DEFAULT;
                self.context.DrawGlyphRunWithColorSupport(at, run, None, &brush, None, 0, mode, snap);
                t.EndDraw(None, None)?;
                let _ = GdiFlush();
                Ok(std::slice::from_raw_parts(bits as *const u8, (size.0 * size.1 * 4) as usize).to_vec())
            };
            let data = draw();
            SelectObject(dc, before);
            let _ = DeleteDC(dc);
            let _ = DeleteObject(bitmap.into());
            Ok(Pixels { width: size.0 as u32, height: size.1 as u32, data: data? })
        }
    }
}

/// A glyph run measured in pixels, with the advances and offsets it points to.
struct Scaled(DWRITE_GLYPH_RUN, Vec<f32>, #[allow(dead_code)] Vec<f32>);

impl Scaled {
    /// `run` must be one that DirectWrite passed in, and outlive this.
    unsafe fn new(run: &DWRITE_GLYPH_RUN, scale: f32) -> Self {
        let list = |p: *const f32, n: usize| -> Vec<f32> {
            if p.is_null() {
                return Vec::new();
            }
            unsafe { std::slice::from_raw_parts(p, n) }.iter().map(|v| v * scale).collect()
        };
        let n = run.glyphCount as usize;
        // An offset is a pair of floats.
        let (advances, offsets) = (list(run.glyphAdvances, n), list(run.glyphOffsets as _, n * 2));
        let or_null = |v: &Vec<f32>| {
            if v.is_empty() { std::ptr::null() } else { v.as_ptr() }
        };
        let run = DWRITE_GLYPH_RUN {
            // Borrowed: a `ManuallyDrop` is not released here.
            fontFace: unsafe { std::ptr::read(&run.fontFace) },
            fontEmSize: run.fontEmSize * scale,
            glyphAdvances: or_null(&advances),
            glyphOffsets: or_null(&offsets) as _,
            ..*run
        };
        Self(run, advances, offsets)
    }
}

/// Receives the glyphs of a text layout. A COM object by layout only: it lives on
/// the stack for one `Draw`, which keeps no reference to it.
#[repr(C)]
struct Ink<'a, 'b> {
    calls: *const IDWriteTextRenderer_Vtbl,
    canvas: &'a Canvas<'b>,
    fonts: &'a Fonts,
    color: Color,
    mark: Color,
}

impl Ink<'_, '_> {
    fn this(&self) -> *mut c_void {
        self as *const _ as _
    }
    unsafe fn from<'a>(this: *mut c_void) -> &'a Ink<'a, 'a> {
        unsafe { &*(this as *const Ink) }
    }
}

static INK: IDWriteTextRenderer_Vtbl = {
    unsafe extern "system" fn query(_: *mut c_void, _: *const GUID, out: *mut *mut c_void) -> HRESULT {
        unsafe { *out = std::ptr::null_mut() };
        E_NOINTERFACE
    }
    unsafe extern "system" fn count(_: *mut c_void) -> u32 {
        1
    }
    unsafe extern "system" fn snapping(_: *mut c_void, _: *const c_void, disabled: *mut BOOL) -> HRESULT {
        unsafe { *disabled = false.into() };
        S_OK
    }
    unsafe extern "system" fn transform(_: *mut c_void, _: *const c_void, m: *mut DWRITE_MATRIX) -> HRESULT {
        unsafe { *m = DWRITE_MATRIX { m11: 1.0, m22: 1.0, ..Default::default() } };
        S_OK
    }
    unsafe extern "system" fn density(this: *mut c_void, _: *const c_void, scale: *mut f32) -> HRESULT {
        unsafe { *scale = Ink::from(this).canvas.scale };
        S_OK
    }
    unsafe extern "system" fn run(
        this: *mut c_void,
        _: *const c_void,
        x: f32,
        y: f32,
        mode: DWRITE_MEASURING_MODE,
        run: *const DWRITE_GLYPH_RUN,
        _: *const DWRITE_GLYPH_RUN_DESCRIPTION,
        effect: *mut c_void,
    ) -> HRESULT {
        unsafe {
            let ink = Ink::from(this);
            let color = if effect.is_null() { ink.color } else { ink.mark };
            let _ = ink.canvas.glyphs(ink.fonts, x, y, mode, &*run, color);
        }
        S_OK
    }
    unsafe extern "system" fn underline(
        _: *mut c_void,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_UNDERLINE,
        _: *mut c_void,
    ) -> HRESULT {
        S_OK
    }
    unsafe extern "system" fn strike(
        _: *mut c_void,
        _: *const c_void,
        _: f32,
        _: f32,
        _: *const DWRITE_STRIKETHROUGH,
        _: *mut c_void,
    ) -> HRESULT {
        S_OK
    }
    /// The dots at the end of text that was cut off.
    unsafe extern "system" fn inline(
        this: *mut c_void,
        _: *const c_void,
        x: f32,
        y: f32,
        object: *mut c_void,
        sideways: BOOL,
        rtl: BOOL,
        effect: *mut c_void,
    ) -> HRESULT {
        unsafe {
            if let (Some(o), Some(r)) =
                (IDWriteInlineObject::from_raw_borrowed(&object), IDWriteTextRenderer::from_raw_borrowed(&this))
            {
                let effect = windows::core::IUnknown::from_raw_borrowed(&effect);
                let _ = o.Draw(None, r, x, y, sideways.as_bool(), rtl.as_bool(), effect);
            }
        }
        S_OK
    }
    IDWriteTextRenderer_Vtbl {
        base__: IDWritePixelSnapping_Vtbl {
            base__: IUnknown_Vtbl { QueryInterface: query, AddRef: count, Release: count },
            IsPixelSnappingDisabled: snapping,
            GetCurrentTransform: transform,
            GetPixelsPerDip: density,
        },
        DrawGlyphRun: run,
        DrawUnderline: underline,
        DrawStrikethrough: strike,
        DrawInlineObject: inline,
    }
};

type Loaded = Option<Arc<Pixels>>;

#[derive(Default)]
struct IconState {
    /// Newest request last; the loader takes from the end.
    wanted: Vec<(String, String, i32)>,
    ready: Map<Loaded>,
    /// A thread is at work. It ends when there is nothing left to load.
    busy: bool,
    loading: bool,
}

/// Loads shell icons on a thread of their own, most recently needed first.
#[derive(Default)]
struct Icons(Arc<(Mutex<IconState>, Condvar)>);

impl Icons {
    fn start(&self) {
        let shared = self.0.clone();
        platform::spawn("icons", move || {
            let (state, signal) = &*shared;
            let mut guard = state.lock().unwrap();
            loop {
                let Some((key, name, px)) = guard.wanted.pop() else {
                    // More are likely while someone is typing.
                    let (g, wait) = signal.wait_timeout(guard, platform::IDLE).unwrap();
                    guard = g;
                    if wait.timed_out() && guard.wanted.is_empty() {
                        guard.busy = false;
                        return;
                    }
                    continue;
                };
                guard.loading = true;
                drop(guard);
                let icon = shell::icon(&name, px).map(Arc::new);
                guard = state.lock().unwrap();
                guard.loading = false;
                guard.ready.insert(&key, icon);
                platform::post(WM_ICON, 0, 0);
            }
        });
    }

    /// Outer `None`: still loading. Inner `None`: there is no icon. A finished icon
    /// is handed over once; the painter keeps it.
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
            if s.busy {
                self.0.1.notify_one();
            } else {
                s.busy = true;
                self.start();
            }
        }
        None
    }

    #[cfg(feature = "tools")]
    fn idle(&self) -> bool {
        let s = self.0.0.lock().unwrap();
        s.wanted.is_empty() && !s.loading
    }
}
