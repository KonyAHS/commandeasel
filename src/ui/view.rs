//! Lays out and draws the palette from a plain description of its state.
//! Used by the window and by `--shot` alike.

use super::gfx::{Align, Canvas, Font, Kit, Rect};
use super::theme::{self, Theme, rgb, rgba};
use crate::core::item::{Icon, Item, Task};
use crate::core::matcher::Needle;
use crate::core::provider::Query;

pub const WIDTH: f32 = 800.0;
pub const HEIGHT: f32 = 512.0;
const HEADER: f32 = 68.0;
const FOOTER: f32 = 42.0;
const PANE: f32 = 232.0;
const ROW: f32 = 48.0;
const HERO: f32 = 96.0;
const PAD: f32 = 8.0;
const BODY: f32 = HEIGHT - HEADER - FOOTER;
const TASK: f32 = 34.0;
pub const INPUT: Rect = Rect::new(64.0, 14.0, WIDTH - 64.0 - 16.0, 40.0);
/// Height of the text line inside the input.
pub const INPUT_LINE: f32 = 25.0;

pub struct State<'a> {
    pub theme: &'static Theme,
    pub query: &'a str,
    /// Drawn only when there is no real edit control (screenshots).
    pub ghost_text: Option<&'a str>,
    pub placeholder: &'a str,
    pub scope: Option<&'a str>,
    pub items: &'a [Item],
    pub selected: usize,
    pub scroll: f32,
    /// Where the highlight is right now, while it glides.
    pub highlight: Option<Rect>,
    /// Focused task, when the pane has the keyboard.
    pub pane: Option<usize>,
    pub hover: Hit,
    /// Waiting for a second Enter.
    pub confirming: bool,
    pub flash: Option<&'a str>,
    pub status: &'a str,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Hit {
    #[default]
    Nothing,
    Row(usize),
    Task(usize),
    Go,
}

fn is_hero(items: &[Item], i: usize) -> bool {
    i == 0 && items.first().is_some_and(|x| x.hero.is_some())
}

fn row_height(items: &[Item], i: usize) -> f32 {
    if is_hero(items, i) { HERO } else { ROW }
}

/// Row position in list space, before scrolling.
pub fn row(items: &[Item], i: usize) -> Rect {
    let extra = if i > 0 && is_hero(items, 0) { HERO - ROW + 6.0 } else { 0.0 };
    Rect::new(PAD, PAD + ROW * i as f32 + extra, WIDTH - PANE - PAD * 2.0, row_height(items, i))
}

fn content_height(items: &[Item]) -> f32 {
    items.len().checked_sub(1).map_or(0.0, |i| row(items, i).bottom() + PAD)
}

pub fn max_scroll(items: &[Item]) -> f32 {
    (content_height(items) - BODY).max(0.0)
}

/// Smallest scroll change that brings a row into view.
pub fn reveal(items: &[Item], i: usize, scroll: f32) -> f32 {
    if i >= items.len() {
        return 0.0;
    }
    let r = row(items, i);
    scroll.min(r.y - PAD).max(r.bottom() + PAD - BODY).clamp(0.0, max_scroll(items))
}

fn task_rect(i: usize) -> Rect {
    Rect::new(WIDTH - PANE + 10.0, HEADER + 122.0 + i as f32 * TASK, PANE - 20.0, TASK - 2.0)
}

fn go_rect(kit: &Kit, verb: &str) -> Rect {
    let w = (kit.measure(verb, Font::Go) + 62.0).max(112.0);
    Rect::new(0.0, HEIGHT - FOOTER, w, FOOTER)
}

pub fn hit(kit: &Kit, s: &State, x: f32, y: f32) -> Hit {
    if y >= HEIGHT - FOOTER {
        return match s.items.get(s.selected).and_then(|i| i.tasks.first()) {
            Some(t) if go_rect(kit, t.verb).contains(x, y) => Hit::Go,
            _ => Hit::Nothing,
        };
    }
    if y < HEADER {
        return Hit::Nothing;
    }
    if x < WIDTH - PANE {
        let ly = y - HEADER + s.scroll;
        return (0..s.items.len()).find(|i| row(s.items, *i).contains(x, ly)).map_or(Hit::Nothing, Hit::Row);
    }
    let tasks = s.items.get(s.selected).map_or(0, |i| i.tasks.len());
    (0..tasks).find(|i| task_rect(*i).contains(x, y)).map_or(Hit::Nothing, Hit::Task)
}

/// Room the scope chip takes at the start of the input.
pub fn chip_width(kit: &Kit, scope: Option<&str>) -> f32 {
    scope.map_or(0.0, |s| kit.measure(s, Font::Body) + 30.0)
}

pub fn draw(c: &Canvas, s: &State) {
    let t = s.theme;
    c.clear(t.page);
    list(c, s, t);
    pane(c, s, t);
    header(c, s, t);
    footer(c, s, t);
}

fn header(c: &Canvas, s: &State, t: &Theme) {
    c.fill_down(Rect::new(0.0, 0.0, WIDTH, HEADER), 0.0, t.header);
    c.logo(Rect::new(18.0, 17.0, 34.0, 34.0));
    // Inset field: dark above, light below.
    c.fill(Rect::new(INPUT.x, INPUT.y + 1.0, INPUT.w, INPUT.h), 8.0, rgba(0xffffff, 0.28));
    c.fill(INPUT, 8.0, rgb(t.input));
    c.stroke(INPUT, 8.0, rgb(t.input_edge), 1.0);
    let chip = chip_width(c.kit, s.scope);
    if let Some(name) = s.scope {
        let r = Rect::new(INPUT.x + 7.0, INPUT.y + 7.0, chip - 4.0, INPUT.h - 14.0);
        c.fill_down(r, 6.0, t.selection);
        c.text(name, Font::Body, r, rgb(0xffffff), Align::Center);
    }
    if let Some(text) = s.ghost_text {
        let r = Rect::new(INPUT.x + 14.0 + chip, INPUT.y, INPUT.w - 28.0 - chip, INPUT.h);
        if text.is_empty() {
            c.text(s.placeholder, Font::Input, r, rgb(t.dim), Align::Left);
        } else {
            c.text(text, Font::Input, r, rgb(t.input_text), Align::Left);
        }
        let x = r.x + c.kit.measure(text, Font::Input) + 1.0;
        c.line((x, INPUT.y + 9.0), (x, INPUT.bottom() - 9.0), rgb(t.input_text), 1.0);
    }
    c.fill(Rect::new(0.0, HEADER - 2.0, WIDTH, 2.0), 0.0, rgba(0x000000, 0.18));
    c.hairline(Rect::new(0.0, HEADER - 2.0, WIDTH, 2.0), t.accent);
}

fn list(c: &Canvas, s: &State, t: &Theme) {
    let area = Rect::new(0.0, HEADER, WIDTH - PANE, BODY);
    let place = |r: Rect| Rect::new(r.x, r.y + HEADER - s.scroll, r.w, r.h);
    let needles: Vec<Needle> = Query::readings(s.query, false).iter().map(|q| Needle::new(&q.text)).collect();
    c.clip(area, || {
        if s.items.is_empty() {
            let r = Rect::new(0.0, HEADER + BODY / 2.0 - 40.0, area.w, 24.0);
            let (head, hint) = if s.query.is_empty() {
                ("Nothing here yet", "Press Esc to go back")
            } else {
                ("No matches", "Try fewer letters, or press Esc to clear")
            };
            c.text(head, Font::Caption, r, rgb(t.text), Align::Center);
            c.text(hint, Font::Body, Rect { y: r.y + 24.0, ..r }, rgb(t.dim), Align::Center);
            return;
        }
        // The answer card has its own look and shows selection with a ring.
        let glides = !is_hero(s.items, s.selected);
        if glides && s.selected < s.items.len() {
            let r = place(s.highlight.unwrap_or_else(|| row(s.items, s.selected)));
            let quiet = s.pane.is_some();
            c.fill_down_alpha(r, 7.0, t.selection, if quiet { 0.55 } else { 1.0 });
            c.fill(Rect::new(r.x + 1.0, r.y + 1.0, r.w - 2.0, r.h * 0.46), 6.0, rgba(0xffffff, 0.10));
            c.stroke(r, 7.0, rgb(t.selection_edge), 1.0);
        }
        for (i, item) in s.items.iter().enumerate() {
            let r = place(row(s.items, i));
            if r.bottom() < area.y || r.y > area.bottom() {
                continue;
            }
            if is_hero(s.items, i) {
                hero(c, item, r, i == s.selected && s.pane.is_none(), t);
            } else {
                if s.hover == Hit::Row(i) && i != s.selected {
                    c.fill(r, 7.0, rgb(t.hover));
                }
                line(c, item, r, i == s.selected, &needles, t);
            }
        }
    });
    let max = max_scroll(s.items);
    if max > 0.0 {
        let h = (BODY * BODY / (BODY + max)).max(30.0);
        let y = HEADER + 4.0 + (BODY - 8.0 - h) * s.scroll / max;
        c.fill(Rect::new(WIDTH - PANE - 6.0, y, 3.0, h), 1.5, rgba(t.dim, 0.45));
    }
}

fn line(c: &Canvas, item: &Item, r: Rect, selected: bool, needles: &[Needle], t: &Theme) {
    let white = rgb(0xffffff);
    let (text, dim, mark) =
        if selected { (white, rgba(0xffffff, 0.82), white) } else { (rgb(t.text), rgb(t.dim), rgb(t.mark)) };
    c.icon(&item.icon, Rect::new(r.x + 10.0, r.y + 8.0, 32.0, 32.0));
    let x = r.x + 54.0;
    let kind = c.kit.measure(item.kind, Font::Small);
    let w = r.right() - x - kind - 26.0;
    // Answers are not matches; marking digits in them would only be noise.
    let marks = needles
        .iter()
        .filter(|n| item.hero.is_none() && !n.is_empty())
        .map(|n| n.highlight(&item.title))
        .find(|m| !m.is_empty())
        .unwrap_or_default();
    if item.subtitle.is_empty() {
        c.text_marked(&item.title, Font::Title, Rect::new(x, r.y, w, r.h), text, Align::Left, &marks, mark);
    } else {
        c.text_marked(&item.title, Font::Title, Rect::new(x, r.y + 5.0, w, 21.0), text, Align::Left, &marks, mark);
        c.text(&item.subtitle, Font::Small, Rect::new(x, r.y + 25.0, w, 17.0), dim, Align::Left);
    }
    c.text(item.kind, Font::Small, Rect::new(r.x, r.y, r.w - 12.0, r.h), dim, Align::Right);
}

fn hero(c: &Canvas, item: &Item, r: Rect, selected: bool, t: &Theme) {
    let Some(h) = &item.hero else { return };
    c.fill_down(r, 9.0, t.balloon);
    if selected {
        c.stroke(r, 9.0, rgb(t.accent), 2.0);
    } else {
        c.stroke(r, 9.0, rgb(t.balloon_edge), 1.0);
    }
    c.icon(&item.icon, Rect::new(r.x + 14.0, r.y + 14.0, 32.0, 32.0));
    let x = r.x + 58.0;
    let w = r.right() - x - 14.0;
    c.text(&h.input, Font::Body, Rect::new(x, r.y + 9.0, w - 70.0, 20.0), rgb(t.balloon_dim), Align::Left);
    c.text(item.kind, Font::Small, Rect::new(x, r.y + 9.0, w, 20.0), rgb(t.balloon_dim), Align::Right);
    let font = if c.kit.measure(&h.output, Font::Hero) <= w { Font::Hero } else { Font::HeroSmall };
    c.text(&h.output, font, Rect::new(x, r.y + 27.0, w, 40.0), rgb(t.balloon_text), Align::Left);
    c.text(&item.subtitle, Font::Small, Rect::new(x, r.y + 69.0, w, 17.0), rgb(t.balloon_dim), Align::Left);
}

fn shortcut(i: usize) -> &'static str {
    match i {
        0 => "Enter",
        1 => "Ctrl+Enter",
        2 => "Shift+Enter",
        _ => "",
    }
}

fn pane(c: &Canvas, s: &State, t: &Theme) {
    let r = Rect::new(WIDTH - PANE, HEADER, PANE, BODY);
    c.fill_down(r, 0.0, t.pane);
    c.fill(Rect::new(r.x, r.y, 1.0, r.h), 0.0, rgb(t.pane_edge));
    let Some(item) = s.items.get(s.selected) else { return };
    c.icon(&item.icon, Rect::new(r.x + 18.0, r.y + 16.0, 32.0, 32.0));
    let w = PANE - 36.0;
    let title = item.hero.as_ref().map_or(item.title.as_str(), |h| h.output.as_str());
    c.text(title, Font::Caption, Rect::new(r.x + 18.0, r.y + 54.0, w, 20.0), rgb(t.pane_title), Align::Left);
    let sub = if item.tasks.is_empty() { "Nothing to do here" } else { item.kind };
    c.text(sub, Font::Small, Rect::new(r.x + 18.0, r.y + 74.0, w, 18.0), rgba(t.pane_text, 0.8), Align::Left);
    c.hairline(Rect::new(r.x + 14.0, r.y + 104.0, PANE - 28.0, 1.0), t.accent);
    for (i, task) in item.tasks.iter().enumerate() {
        task_row(c, s, t, i, task);
    }
    if let Icon::Picture(p) = &item.icon {
        let top = task_rect(item.tasks.len()).y + 12.0;
        let room = Rect::new(r.x + 12.0, top, PANE - 24.0, r.bottom() - 12.0 - top);
        let at = Canvas::preview_rect(p, room);
        // Something behind it, for pictures with transparent parts.
        c.fill(at, 6.0, rgba(0xffffff, if t.night { 0.10 } else { 0.55 }));
        c.preview(p, at);
        c.stroke(at, 6.0, rgba(t.pane_text, 0.25), 1.0);
    }
}

fn task_row(c: &Canvas, s: &State, t: &Theme, i: usize, task: &Task) {
    let r = task_rect(i);
    let focused = s.pane == Some(i);
    if focused {
        c.fill_down(r, 6.0, t.selection);
    } else if s.hover == Hit::Task(i) {
        c.fill(r, 6.0, rgba(0xffffff, if t.night { 0.08 } else { 0.55 }));
    }
    let col = if focused { rgb(0xffffff) } else { rgb(t.pane_text) };
    c.glyph(task.glyph, Font::GlyphSmall, Rect::new(r.x + 6.0, r.y, 22.0, r.h), col);
    let keys = shortcut(i);
    let kw = c.kit.measure(keys, Font::Small);
    c.text(&task.label, Font::Body, Rect::new(r.x + 34.0, r.y, r.w - 46.0 - kw, r.h), col, Align::Left);
    let faint = if focused { rgba(0xffffff, 0.85) } else { rgba(t.pane_text, 0.62) };
    c.text(keys, Font::Small, Rect::new(r.x, r.y, r.w - 8.0, r.h), faint, Align::Right);
}

fn footer(c: &Canvas, s: &State, t: &Theme) {
    let y = HEIGHT - FOOTER;
    c.fill_down(Rect::new(0.0, y, WIDTH, FOOTER), 0.0, t.footer);
    let mut x = 16.0;
    if let Some(task) = s.items.get(s.selected).and_then(|i| i.tasks.first()) {
        let r = go_rect(c.kit, task.verb);
        // Flush with the corner, rounded towards the bar.
        c.clip(Rect::new(0.0, y, r.w + 2.0, FOOTER), || {
            let r = Rect::new(-14.0, y, r.w + 14.0, FOOTER);
            c.fill_down(r, 13.0, if s.hover == Hit::Go { theme::GO_HOVER } else { theme::GO });
            c.stroke(r, 13.0, rgb(theme::GO_EDGE), 1.0);
        });
        c.glyph('\u{e751}', Font::Glyph, Rect::new(12.0, y, 24.0, FOOTER), rgb(0xffffff));
        let label = Rect::new(42.0, y - 1.0, r.w - 48.0, FOOTER);
        c.text(task.verb, Font::Go, Rect { x: label.x + 1.0, y: label.y + 1.5, ..label }, rgba(0x0c3a10, 0.7), Align::Left);
        c.text(task.verb, Font::Go, label, rgb(0xffffff), Align::Left);
        x = r.w + 16.0;
    }
    let status = Rect::new(WIDTH - PANE, y, PANE, FOOTER);
    c.fill_down(status, 0.0, t.tray);
    c.fill(Rect::new(status.x, y, 1.0, FOOTER), 0.0, rgba(0x0A3A7A, 0.55));
    c.fill(Rect::new(status.x + 1.0, y, 1.0, FOOTER), 0.0, rgba(0xffffff, 0.30));
    c.text(s.status, Font::Body, status.inset(14.0, 0.0), rgb(0xffffff), Align::Left);

    let confirm;
    let message = if let Some(f) = s.flash {
        f
    } else if s.confirming {
        let what = s.items.get(s.selected).map_or("", |i| &i.tasks[s.pane.unwrap_or(0)].label);
        confirm = format!("{what}? Press Enter again to confirm, Esc to keep things as they are");
        &confirm
    } else if s.pane.is_none() && s.items.get(s.selected).is_some_and(|i| i.tasks.len() > 1) {
        "Tab for more"
    } else {
        ""
    };
    let r = Rect::new(x, y, WIDTH - PANE - x - 10.0, FOOTER);
    c.text(message, Font::Body, r, rgb(0xffffff), Align::Left);
}
