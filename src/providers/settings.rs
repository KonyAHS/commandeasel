use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query, Scope};
use crate::platform::{clipboard, shell};
use std::sync::OnceLock;

/// Under headings with the area, lines of target, title, glyph and keywords, with tabs
/// between them. Targets are `ms-settings:` pages or classic tools started by command
/// line. A test checks the pages against Windows.
const TABLE: &str = include_str!("settings.txt");

struct Page {
    target: &'static str,
    title: &'static str,
    area: &'static str,
    glyph: char,
    keywords: &'static str,
}

fn pages() -> &'static [Page] {
    static PAGES: OnceLock<Vec<Page>> = OnceLock::new();
    PAGES.get_or_init(|| {
        let mut area = "";
        let mut out = Vec::new();
        for line in TABLE.lines() {
            if let Some(a) = line.strip_prefix("# ") {
                area = a;
                continue;
            }
            let mut parts = line.split('\t');
            let mut next = || parts.next().unwrap_or_default();
            let (target, title, glyph, keywords) = (next(), next(), next(), next());
            if let Some(glyph) = u32::from_str_radix(glyph, 16).ok().and_then(char::from_u32) {
                out.push(Page { target, title, area, glyph, keywords });
            }
        }
        out
    })
}

/// Windows Settings pages and the classic control panels behind them.
#[derive(Default)]
pub struct Settings {
    keys: OnceLock<Vec<(Hay, Vec<Hay>)>>,
}

fn is_page(target: &str) -> bool {
    target.starts_with("ms-settings:")
}

fn launch(target: &str) {
    if is_page(target) {
        shell::open(target);
    } else {
        let (file, args) = target.split_once(' ').unwrap_or((target, ""));
        shell::execute(None, file, args);
    }
}

fn item(p: &'static Page) -> Item {
    let &Page { target, title, area, glyph, .. } = p;
    let page = is_page(target);
    let tone = if page { Tone::Blue } else { Tone::Slate };
    Item::new(format!("settings:{target}"), title, if page { "Setting" } else { "Tool" }, Icon::Glyph(glyph, tone))
        .subtitle(format!("{}  ›  {area}", if page { "Settings" } else { "Windows" }))
        .task(Task::detached("Open", "open", '\u{e8a7}', move || launch(target)))
        .task(Task::inline(if page { "Copy link" } else { "Copy command" }, "copy", '\u{e8c8}', move || {
            clipboard::copy(target);
            Outcome::Hide
        }))
}

impl Provider for Settings {
    fn id(&self) -> &'static str {
        "settings"
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope {
            title: "All Windows settings",
            subtitle: "Browse every settings page and classic tool",
            placeholder: "Search settings",
            keywords: "settings|control panel|preferences|options",
            icon: Icon::Glyph('\u{e713}', Tone::Blue),
        })
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.is_empty() {
            if q.scoped {
                out.extend(pages().iter().map(item));
            }
            return;
        }
        let keys = self.keys.get_or_init(|| {
            pages().iter().map(|p| (Hay::new(p.title), p.keywords.split('|').map(Hay::new).collect())).collect()
        });
        // "bluetooth settings" and "settings display" mean the same as the bare word.
        let words: Vec<&str> =
            q.lower.split_whitespace().filter(|w| !["settings", "setting"].contains(w)).collect();
        let bare = if words.is_empty() { q.lower.clone() } else { words.join(" ") };
        let needle = Needle::new(&bare);
        let named = bare != q.lower;
        out.extend(pages().iter().zip(keys).filter_map(|(p, (title, keywords))| {
            let s = needle.score_keyed(title, keywords)?;
            let tool = if is_page(p.target) { 0 } else { 25 };
            Some(item(p).score(s + rank::SETTING - tool + if named { 150 } else { 0 }))
        }));
    }

    fn resolve(&self, id: &str) -> Option<Item> {
        let target = id.strip_prefix("settings:")?;
        pages().iter().find(|p| p.target == target).map(item)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn every_line_counts() {
        let lines = TABLE.lines().filter(|l| !l.is_empty() && !l.starts_with("# ")).count();
        assert_eq!(pages().len(), lines);
        assert!(pages().iter().all(|p| ![p.target, p.title, p.area, p.keywords].contains(&"")));
    }
    #[test]
    fn targets_are_unique() {
        let t: HashSet<_> = pages().iter().map(|p| p.target).collect();
        assert_eq!(t.len(), pages().len());
    }

    /// Settings silently falls back to its start page for unknown links, so
    /// compare with the ones compiled into this Windows build.
    #[test]
    fn pages_exist_in_this_windows() {
        let Ok(dll) = std::fs::read(r"C:\Windows\ImmersiveControlPanel\SystemSettings.dll") else {
            return;
        };
        let scheme: Vec<u8> = "ms-settings:".encode_utf16().flat_map(u16::to_le_bytes).collect();
        let known: HashSet<String> = (0..dll.len() - 256)
            .filter(|i| dll[*i] == b'm' && dll[*i..].starts_with(&scheme))
            .map(|i| dll[i..].chunks_exact(2).take_while(|c| c[0] != 0).map(|c| c[0] as char).collect())
            .collect();
        let missing: Vec<_> = pages().iter().map(|p| p.target).filter(|p| is_page(p) && !known.contains(*p)).collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn everyday_words() {
        let top = |q: &str| {
            let mut v = Vec::new();
            Settings::default().query(&Query::new(q, false), &mut v);
            v.sort_by_key(|i| -i.score);
            v.first().map(|i| i.id.trim_start_matches("settings:ms-settings:").to_string()).unwrap_or_default()
        };
        for (q, want) in [
            ("display", "display"),
            ("displays", "display"),
            ("monitor", "display"),
            ("resolution", "display"),
            ("bluetooth", "bluetooth"),
            ("bluetoth", "bluetooth"),
            ("bluetooth settings", "bluetooth"),
            ("wifi", "network-wifi"),
            ("wi-fi", "network-wifi"),
            ("sound", "sound"),
            ("volume", "sound"),
            ("speakers", "sound"),
            ("mouse", "mousetouchpad"),
            ("dark mode", "colors"),
            ("night light", "nightlight"),
            ("refresh rate", "display-advanced"),
            ("hdr", "display-hdr"),
            ("vpn", "network-vpn"),
            ("windows update", "windowsupdate"),
            ("update", "windowsupdate"),
            ("uninstall", "installed-apps"),
            ("default browser", "defaultapps"),
            ("taskbar", "taskbar"),
            ("wallpaper", "personalization-background"),
            ("microphone", "privacy-microphone"),
            ("language", "regionlanguage"),
            ("printer", "printers"),
            ("startup", "startupapps"),
            ("storage", "storagesense"),
            ("device manager", "settings:devmgmt.msc"),
        ] {
            assert_eq!(top(q), want, "{q}");
        }
    }
}
