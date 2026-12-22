use crate::core::item::{Icon, Item, Outcome, Task, Tone};
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query, Scope, Speed};
use crate::platform::clipboard::{self, Clip, ClipHistory};
use crate::platform::shell;

/// The Win+V history, searchable.
pub struct Clips;

const GLYPH: char = '\u{f0e3}';

fn item(n: usize, c: Clip) -> Option<Item> {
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
        None if c.image => ("Image".into(), "Copied picture".into(), '\u{e8b9}'),
        None => return None,
    };
    let (a, b) = (c.id.clone(), c.id.clone());
    let put = |id: &str| clipboard::restore(id);
    Some(
        Item::new(format!("clips:{}", c.id), title, "Clip", Icon::Glyph(glyph, Tone::Violet))
            .subtitle(subtitle)
            .score(1000 - n as i32)
            .ephemeral()
            .task(Task::inline("Paste", "paste", '\u{e77f}', move || if put(&a) { Outcome::Paste } else { Outcome::Hide }))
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
                let needle = Needle::new(&q.text);
                out.extend(clips.into_iter().enumerate().filter_map(|(n, c)| {
                    let fits = q.is_empty() || c.text.as_deref().is_some_and(|t| needle.score(&Hay::new(t)).is_some());
                    fits.then(|| item(n, c)).flatten()
                }));
            }
        }
    }
}
