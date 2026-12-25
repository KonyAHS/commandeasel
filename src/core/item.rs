use crate::platform::shell::Pixels;
use std::borrow::Cow;
use std::sync::Arc;

/// Colour family of a glyph tile. The theme decides the actual colours.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Tone {
    Blue,
    Green,
    Orange,
    Red,
    Violet,
    Teal,
    Slate,
}

#[derive(Clone, PartialEq, Debug)]
pub enum Icon {
    /// A Segoe Fluent Icons glyph on a coloured tile.
    Glyph(char, Tone),
    /// Whatever Explorer shows for this parsing name (a path, `shell:AppsFolder\...`).
    Shell(String),
    /// The item is a picture: small in the list, larger in the pane.
    Picture(Arc<Picture>),
}

#[derive(PartialEq, Debug)]
pub struct Picture {
    /// Different for every picture; what was drawn once is found again by it.
    pub id: String,
    pub tile: Pixels,
    pub preview: Pixels,
}

/// What the palette does after a task ran on the UI thread.
pub enum Outcome {
    Hide,
    /// Re-run the query and stay open.
    Refresh,
    /// Show a short confirmation, then hide.
    Flash(String),
    /// Narrow the palette to one provider.
    Enter(&'static str),
    /// Hide, give focus back to the previous window and press Ctrl+V there.
    Paste,
}

#[derive(Clone)]
pub enum Run {
    /// Quick work whose outcome steers the palette. Runs on the UI thread.
    Inline(Arc<dyn Fn() -> Outcome + Send + Sync>),
    /// Fire and forget (launching things). The palette disappears immediately
    /// and the closure runs on the shell thread.
    Detached(Arc<dyn Fn() + Send + Sync>),
}

/// One thing you can do with an item. The first task is what Enter does.
#[derive(Clone)]
pub struct Task {
    pub label: Cow<'static, str>,
    /// Short lower-case verb for the green button. Only used for the first task.
    pub verb: &'static str,
    pub glyph: char,
    /// Ask for a second Enter first.
    pub confirm: bool,
    pub run: Run,
}

impl Task {
    pub fn inline(
        label: impl Into<Cow<'static, str>>,
        verb: &'static str,
        glyph: char,
        f: impl Fn() -> Outcome + Send + Sync + 'static,
    ) -> Self {
        Self { label: label.into(), verb, glyph, confirm: false, run: Run::Inline(Arc::new(f)) }
    }

    pub fn detached(
        label: impl Into<Cow<'static, str>>,
        verb: &'static str,
        glyph: char,
        f: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self { label: label.into(), verb, glyph, confirm: false, run: Run::Detached(Arc::new(f)) }
    }

    pub fn confirmed(mut self) -> Self {
        self.confirm = true;
        self
    }
}

/// Gives an item the large answer treatment when it is the top result.
#[derive(Clone, PartialEq, Debug)]
pub struct Hero {
    pub input: String,
    pub output: String,
}

#[derive(Clone)]
pub struct Item {
    /// Stable identity, `provider:key`. History and selection rely on it.
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub icon: Icon,
    /// Right-aligned label: "App", "Setting", "File"...
    pub kind: &'static str,
    pub score: i32,
    pub hero: Option<Hero>,
    pub tasks: Vec<Task>,
    /// Whether using it should be remembered for ranking and the home list.
    pub remember: bool,
}

impl Item {
    pub fn new(id: impl Into<String>, title: impl Into<String>, kind: &'static str, icon: Icon) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: String::new(),
            icon,
            kind,
            score: 0,
            hero: None,
            tasks: Vec::new(),
            remember: true,
        }
    }
    pub fn subtitle(mut self, s: impl Into<String>) -> Self {
        self.subtitle = s.into();
        self
    }
    pub fn score(mut self, s: i32) -> Self {
        self.score = s;
        self
    }
    pub fn hero(mut self, input: impl Into<String>, output: impl Into<String>) -> Self {
        self.hero = Some(Hero { input: input.into(), output: output.into() });
        self
    }
    pub fn task(mut self, t: Task) -> Self {
        self.tasks.push(t);
        self
    }
    pub fn ephemeral(mut self) -> Self {
        self.remember = false;
        self
    }
}

/// Score anchors. The matcher yields 0..=1000; these place everything else
/// relative to it, so there is a single spot to reason about ranking.
pub mod rank {
    /// The query can only mean this ("100 usd to sar", "timer 10").
    pub const CERTAIN: i32 = 5000;
    /// Probably meant, but an app whose name starts with the query wins.
    pub const LIKELY: i32 = 880;
    /// Always there, always last.
    pub const LAST_RESORT: i32 = 1;

    pub const APP: i32 = 60;
    pub const SETTING: i32 = 45;
    /// Above settings: "clipboard" should offer the clips before their settings page.
    pub const SCOPE: i32 = 50;
    pub const SYSTEM: i32 = 20;
    pub const WINDOW: i32 = 10;
    pub const FILE: i32 = -150;
}
