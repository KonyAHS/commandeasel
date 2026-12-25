//! Pictures: decoding, shrinking, and reading the text in them with the
//! recogniser that comes with Windows.

use super::shell::Pixels;
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::{OcrEngine, OcrLine};
use windows::Storage::Streams::{Buffer, DataReader, IRandomAccessStream};
use windows::core::Result;

pub fn decode(stream: &IRandomAccessStream) -> Result<SoftwareBitmap> {
    BitmapDecoder::CreateAsync(stream)?
        .join()?
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?
        .join()
}

pub fn pixels(bitmap: &SoftwareBitmap) -> Result<Pixels> {
    let (width, height) = (bitmap.PixelWidth()? as u32, bitmap.PixelHeight()? as u32);
    let buffer = Buffer::Create(width * height * 4)?;
    bitmap.CopyToBuffer(&buffer)?;
    let mut data = vec![0; buffer.Length()? as usize];
    DataReader::FromBuffer(&buffer)?.ReadBytes(&mut data)?;
    Ok(Pixels { width, height, data })
}

/// The whole picture, made to fit a square of `side` pixels. Never enlarged.
pub fn fit(p: &Pixels, side: u32) -> Pixels {
    let k = (side as f32 / p.width.max(p.height) as f32).min(1.0);
    let scaled = |n: u32| ((n as f32 * k).round() as u32).max(1);
    average(p, (0, 0, p.width, p.height), (scaled(p.width), scaled(p.height)))
}

/// The middle of the picture as a square of at most `side` pixels.
pub fn tile(p: &Pixels, side: u32) -> Pixels {
    let from = p.width.min(p.height);
    let to = side.min(from);
    average(p, ((p.width - from) / 2, (p.height - from) / 2, from, from), (to, to))
}

/// Every new pixel is the mean of those it covers in the area (x, y, width, height).
fn average(p: &Pixels, area: (u32, u32, u32, u32), to: (u32, u32)) -> Pixels {
    let span = |i: u32, from: u32, to: u32| {
        let at = |i: u32| (i as u64 * from as u64 / to as u64) as usize;
        at(i)..at(i + 1).max(at(i) + 1)
    };
    let mut data = Vec::with_capacity((to.0 * to.1 * 4) as usize);
    for y in 0..to.1 {
        let rows = span(y, area.3, to.1);
        for x in 0..to.0 {
            let columns = span(x, area.2, to.0);
            let mut sum = [0u64; 4];
            for row in rows.clone() {
                let start = (row + area.1 as usize) * p.width as usize + area.0 as usize;
                for px in p.data[(start + columns.start) * 4..(start + columns.end) * 4].chunks_exact(4) {
                    sum.iter_mut().zip(px).for_each(|(s, v)| *s += *v as u64);
                }
            }
            let n = (rows.len() * columns.len()) as u64;
            data.extend(sum.map(|s| (s / n) as u8));
        }
    }
    Pixels { width: to.0, height: to.1, data }
}

/// Reads text in every language Windows has a recogniser for.
pub struct Reader(Vec<OcrEngine>);

impl Reader {
    pub fn new() -> Self {
        let first = OcrEngine::TryCreateFromUserProfileLanguages().ok();
        let tag = |e: &OcrEngine| e.RecognizerLanguage().and_then(|l| l.LanguageTag()).unwrap_or_default();
        let known = first.as_ref().map(tag);
        let others = OcrEngine::AvailableRecognizerLanguages().into_iter().flatten();
        let others = others.filter_map(|l| OcrEngine::TryCreateFromLanguage(&l).ok()).filter(|e| Some(tag(e)) != known);
        let others: Vec<_> = others.collect();
        Self(first.into_iter().chain(others).collect())
    }

    /// The lines of text in the picture.
    pub fn read(&self, bitmap: &SoftwareBitmap) -> Vec<String> {
        let mut out = Vec::new();
        for (n, engine) in self.0.iter().enumerate() {
            let lines = engine.RecognizeAsync(bitmap).and_then(|r| r.join()).and_then(|r| r.Lines());
            let lines = lines.into_iter().flatten().filter_map(|l| text(&l).ok());
            // All of them read Latin letters, the first one best. The others are for their own script.
            out.extend(lines.filter(|l| n == 0 || l.chars().filter(|c| own_script(*c)).count() > 1));
        }
        out
    }
}

fn own_script(c: char) -> bool {
    c >= '\u{370}' && c.is_alphabetic()
}

fn text(line: &OcrLine) -> Result<String> {
    let words: Result<Vec<String>> = line.Words()?.into_iter().map(|w| Ok(w.Text()?.to_string())).collect();
    Ok(join(&words?))
}

/// The recogniser calls every Japanese or Chinese character a word of its own.
fn join(words: &[String]) -> String {
    let dense = |c: Option<char>| c.is_some_and(|c| matches!(c, '\u{3000}'..='\u{9fff}' | '\u{ff00}'..='\u{ffef}'));
    let mut out = String::new();
    for w in words {
        if !out.is_empty() && !(dense(out.chars().next_back()) && dense(w.chars().next())) {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gray(width: u32, height: u32, v: &[u8]) -> Pixels {
        Pixels { width, height, data: v.iter().flat_map(|v| [*v; 4]).collect() }
    }

    #[test]
    fn shrinks() {
        let wide = gray(4, 2, &[0, 10, 20, 30, 0, 10, 20, 30]);
        assert_eq!(fit(&wide, 2), gray(2, 1, &[5, 25]));
        assert_eq!(tile(&wide, 1), gray(1, 1, &[15]));
        assert_eq!(tile(&wide, 64), gray(2, 2, &[10, 20, 10, 20]));
    }
    #[test]
    fn small_and_thin_pictures_survive() {
        let dot = gray(1, 1, &[7]);
        assert_eq!(fit(&dot, 400), dot);
        let line = fit(&gray(1000, 1, &[9; 1000]), 300);
        assert_eq!((line.width, line.height, line.data.len()), (300, 1, 1200));
    }
    #[test]
    fn spaces_only_where_the_script_has_them() {
        let j = |s: &str| join(&s.split(' ').map(String::from).collect::<Vec<_>>());
        assert_eq!(j("ク リ ッ プ ボ ー ド history 設 定"), "クリップボード history 設定");
        assert_eq!(j("two words"), "two words");
    }
}
