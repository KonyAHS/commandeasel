use super::item::{Icon, Item};
use crate::platform::layout;

/// The normalised text the user typed.
#[derive(Clone, Debug, Default)]
pub struct Query {
    /// Trimmed, full-width and Arabic digits folded to ASCII, original case.
    pub text: String,
    pub lower: String,
    /// True when the user narrowed the palette to this provider.
    pub scoped: bool,
}

impl Query {
    pub fn new(raw: &str, scoped: bool) -> Self {
        let text: String = raw
            .trim()
            .chars()
            .map(|c| match c {
                '\u{3000}' => ' ',
                '\u{ff01}'..='\u{ff5e}' => char::from_u32(c as u32 - 0xfee0).unwrap_or(c),
                '\u{0660}'..='\u{0669}' => char::from_u32(c as u32 - 0x0660 + 0x30).unwrap_or(c),
                _ => c,
            })
            .collect();
        let text = text.trim().to_string();
        Self { lower: text.to_lowercase(), text, scoped }
    }
    /// The query as typed, then what it says if the wrong keyboard language was on.
    pub fn readings(raw: &str, scoped: bool) -> Vec<Self> {
        let typed = Self::new(raw, scoped);
        let meant: Vec<Self> = layout::readings(&typed.text).iter().map(|r| Self::new(r, scoped)).collect();
        [typed].into_iter().chain(meant).collect()
    }
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// A provider that can be entered, so its content can be browsed on its own.
#[derive(Clone)]
pub struct Scope {
    pub title: &'static str,
    pub subtitle: &'static str,
    pub placeholder: &'static str,
    pub keywords: &'static str,
    pub icon: Icon,
}

#[derive(PartialEq, Eq, Clone, Copy)]
pub enum Speed {
    /// Answers from memory in well under a millisecond. Called on every
    /// keystroke, on the UI thread.
    Instant,
    /// May block. Gets its own thread; only the newest query is ever run.
    Background,
}

/// One source of results. This is the extension point of CommandEasel:
/// implement it in `src/providers/<name>.rs` and add it to `providers::all()`.
pub trait Provider: Send + Sync {
    fn id(&self) -> &'static str;

    fn query(&self, q: &Query, out: &mut Vec<Item>);

    fn speed(&self) -> Speed {
        Speed::Instant
    }

    /// Makes the provider browsable. An entry for it appears in search
    /// automatically, and `query` is then called with `q.scoped`.
    fn scope(&self) -> Option<Scope> {
        None
    }

    /// A row that stays below all results. Called on the UI thread, even for a
    /// `Background` provider, with every reading of the query.
    fn last_row(&self, _readings: &[Query]) -> Option<Item> {
        None
    }

    /// The palette is about to be shown. Kick off refreshes here, but return at once.
    fn on_summon(&self) {}

    /// A few words for the corner of the footer, such as a running countdown.
    fn status(&self) -> Option<String> {
        None
    }

    /// Rebuild an item from its id, for the home list.
    fn resolve(&self, _id: &str) -> Option<Item> {
        None
    }
}
