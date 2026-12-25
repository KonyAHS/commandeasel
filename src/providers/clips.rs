use crate::core::item::{Icon, Item, Outcome, Picture, Task, Tone};
use crate::core::map::Map;
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query, Scope, Speed};
use crate::platform::clipboard::{self, Clip, ClipHistory, Image};
use crate::platform::{self, picture, shell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The Win+V history, searchable, including the text in copied pictures.
#[derive(Default)]
pub struct Clips(Arc<Gallery>);

/// What is known about the copied pictures, by clip id. Stays in memory only,
/// and only as long as Windows keeps the clip.
#[derive(Default)]
struct Gallery {
    seen: Mutex<Map<Seen>>,
    busy: AtomicBool,
}

#[derive(Clone)]
struct Seen {
    picture: Arc<Picture>,
    size: (u32, u32),
    /// `None` until someone looked for text.
    lines: Option<Arc<Vec<String>>>,
}

/// Sharp enough for the pane at 200% scaling.
const PREVIEW: u32 = 416;
const TILE: u32 = 64;

const GLYPH: char = '\u{f0e3}';

impl Gallery {
    /// Forgets old pictures and looks at new ones on a thread of its own.
    fn update(self: &Arc<Self>, clips: &[Clip]) {
        let images: Vec<(String, Image)> =
            clips.iter().filter(|c| c.text.is_none()).filter_map(|c| Some((c.id.clone(), c.image.clone()?))).collect();
        let mut seen = self.seen.lock().unwrap();
        seen.retain(|id| images.iter().any(|i| i.0 == id));
        let done = images.iter().all(|i| seen.get(&i.0).is_some_and(|s| s.lines.is_some()));
        if !done && !self.busy.swap(true, Ordering::AcqRel) {
            let gallery = self.clone();
            platform::spawn("pictures", move || {
                let progress = gallery.look(&images);
                gallery.busy.store(false, Ordering::Release);
                // Picks up what failed or was copied meanwhile.
                if progress {
                    platform::ask_again();
                }
            });
        }
    }

    /// All previews first, since they are quick, then the text. What fails, for
    /// example because the palette was closed, is tried again with the next query.
    /// True if there is anything new.
    fn look(&self, images: &[(String, Image)]) -> bool {
        let mut progress = false;
        for (id, image) in images {
            if self.seen.lock().unwrap().get(id).is_some() {
                continue;
            }
            let Ok(full) = image.open().and_then(|s| picture::pixels(&picture::decode(&s)?)) else {
                continue;
            };
            let (tile, preview) = (picture::tile(&full, TILE), picture::fit(&full, PREVIEW));
            let picture = Arc::new(Picture { id: id.clone(), tile, preview });
            let seen = Seen { picture, size: (full.width, full.height), lines: None };
            self.seen.lock().unwrap().insert(id, seen);
            progress = true;
            platform::ask_again();
        }
        let reader = picture::Reader::new();
        for (id, image) in images {
            if self.seen.lock().unwrap().get(id).is_none_or(|s| s.lines.is_some()) {
                continue;
            }
            let Ok(bitmap) = image.open().and_then(|s| picture::decode(&s)) else {
                continue;
            };
            let lines = Arc::new(reader.read(&bitmap));
            if let Some(s) = self.seen.lock().unwrap().get_mut(id) {
                s.lines = Some(lines);
            }
            progress = true;
            platform::ask_again();
        }
        progress
    }
}

/// The line of a picture that answers the query best, if the picture does at all.
fn find(needle: &Needle, lines: &[String]) -> Option<String> {
    // Among this much text, loosely scattered letters mean nothing.
    needle.score(&Hay::new(&lines.join("\n"))).filter(|s| *s > 400)?;
    let marked = |l: &str| needle.highlight(l).iter().map(|m| m.1).sum::<u32>();
    let best = lines.iter().rev().max_by_key(|l| (needle.score(&Hay::new(l)), marked(l)))?;
    // Long lines start shortly before the match, or it would be cut off.
    let units: Vec<u16> = best.encode_utf16().collect();
    let at = needle.highlight(best).first().map_or(0, |m| m.0 as usize);
    let Some(before) = at.checked_sub(20).filter(|_| at > 40) else {
        return Some(best.clone());
    };
    let from = units[..before].iter().rposition(|c| *c == 32).map_or(before, |i| i + 1);
    Some(format!("\u{2026}{}", String::from_utf16_lossy(&units[from..])))
}

fn item(n: usize, c: Clip, seen: Option<Seen>, found: Option<String>) -> Option<Item> {
    let (title, subtitle, glyph) = match &c.text {
        Some(t) => {
            let line: String = t.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(160).collect();
            if line.is_empty() {
                return None;
            }
            let count = t.chars().count();
            let lines = t.trim_end().lines().count();
            let about =
                if lines > 1 { format!("{lines} lines  ·  {count} characters") } else { format!("{count} characters") };
            (line, about, '\u{e8d2}')
        }
        None if c.image.is_some() => {
            let size = seen.as_ref().map(|s| format!("{} \u{d7} {}", s.size.0, s.size.1));
            match (found, size) {
                (Some(line), Some(size)) => (line, format!("Image  \u{b7}  {size}"), '\u{e8b9}'),
                (_, size) => ("Image".into(), size.unwrap_or("Copied picture".into()), '\u{e8b9}'),
            }
        }
        None => return None,
    };
    let icon = seen.map_or(Icon::Glyph(glyph, Tone::Violet), |s| Icon::Picture(s.picture));
    let (a, b) = (c.id.clone(), c.id.clone());
    let put = |id: &str| clipboard::restore(id);
    Some(
        Item::new(format!("clips:{}", c.id), title, "Clip", icon)
            .subtitle(subtitle)
            .score(1000 - n as i32)
            .ephemeral()
            .task(Task::inline(
                "Paste",
                "paste",
                '\u{e77f}',
                move || {
                    if put(&a) { Outcome::Paste } else { Outcome::Hide }
                },
            ))
            .task(Task::inline("Copy", "copy", '\u{e8c8}', move || {
                put(&b);
                Outcome::Hide
            })),
    )
}

impl Provider for Clips {
    fn id(&self) -> &'static str {
        "clips"
    }
    fn speed(&self) -> Speed {
        Speed::Background
    }
    fn scope(&self) -> Option<Scope> {
        Some(Scope {
            title: "Clipboard history",
            subtitle: "Paste something you copied earlier",
            placeholder: "Search what you copied",
            keywords: "clipboard|paste|copied|clips",
            icon: Icon::Glyph(GLYPH, Tone::Violet),
        })
    }
    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        // Only when browsing: private clips should not surface in a normal search.
        if !q.scoped {
            return;
        }
        match clipboard::history() {
            ClipHistory::Off => out.push(
                Item::new("clips:off", "Clipboard history is turned off", "Clip", Icon::Glyph(GLYPH, Tone::Slate))
                    .subtitle("Windows only keeps it once enabled in Settings")
                    .ephemeral()
                    .task(Task::detached("Open clipboard settings", "open", '\u{e713}', || {
                        shell::open("ms-settings:clipboard");
                    })),
            ),
            ClipHistory::Items(clips) => {
                self.0.update(&clips);
                let gallery = self.0.seen.lock().unwrap().clone();
                let needle = Needle::new(&q.text);
                out.extend(clips.into_iter().enumerate().filter_map(|(n, c)| {
                    let seen = gallery.get(&c.id).cloned();
                    let found = seen.as_ref().and_then(|s| find(&needle, s.lines.as_ref()?));
                    let fits = q.is_empty()
                        || found.is_some()
                        || c.text.as_deref().is_some_and(|t| needle.score(&Hay::new(t)).is_some());
                    fits.then(|| item(n, c, seen, found)).flatten()
                }));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_the_line_in_a_picture() {
        let lines: Vec<String> = [
            "File Edit View",
            "Order number 4711 has been shipped",
            "Yesterday the quick brown fox jumps over the lazy dog and then rests",
        ]
        .map(String::from)
        .into();
        let f = |q: &str| find(&Needle::new(q), &lines);
        assert_eq!(f("shipped").as_deref(), Some(lines[1].as_str()));
        assert_eq!(f("shiped 4711").as_deref(), Some(lines[1].as_str()));
        assert_eq!(f("lazy").as_deref(), Some("\u{2026}brown fox jumps over the lazy dog and then rests"));
        assert!(f("edit fox").is_some());
        assert_eq!(f("edit banana"), None);
        assert_eq!(f("fvo"), None);
        assert_eq!(f(""), None);
    }
}
