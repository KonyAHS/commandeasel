use crate::core::config;
use crate::core::history::now;
use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query, Scope, Speed};
use crate::platform::everything::{self, Hit};
use crate::platform::{clipboard, shell, time};
use std::path::Path;

const LIMIT: usize = 24;

/// File search through Everything.
pub struct Files;

pub fn item(path: &str, folder: bool, subtitle: String) -> Item {
    let p = Path::new(path);
    let name = p.file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned());
    let own = || path.to_string();
    let (a, b, c, d) = (own(), own(), own(), own());
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    // Asking for a share's icon signs in to that server, and this runs on every keystroke
    // of a half-typed name. Only opening it may do that.
    let icon = match path.starts_with(r"\\") {
        true => Icon::Glyph(if folder { '\u{e8b7}' } else { '\u{e7c3}' }, Tone::Orange),
        false => Icon::Shell(own()),
    };
    let mut item = Item::new(format!("files:{path}"), name, if folder { "Folder" } else { "File" }, icon)
        .subtitle(subtitle)
        .task(Task::detached("Open", "open", '\u{e8a7}', move || {
            shell::open(&a);
        }))
        .task(Task::detached("Show in folder", "show", '\u{e838}', move || shell::reveal(&b)));
    if folder {
        item = item.task(Task::detached("Open in Terminal", "open", '\u{e756}', move || {
            shell::execute(None, "wt.exe", &format!("-d \"{}\"", d.trim_end_matches('\\')));
        }));
    } else if ["exe", "msi", "bat", "cmd", "ps1"].contains(&ext.as_str()) {
        item = item.task(Task::detached("Run as admin", "run", '\u{e7ef}', move || {
            shell::execute(Some("runas"), &d, "");
        }));
    }
    item.task(Task::inline("Copy path", "copy", '\u{e8c8}', move || {
        clipboard::copy(&c);
        Outcome::Hide
    }))
}

fn size(n: i64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = n as f64;
    let mut u = 0;
    while v >= 1024.0 && u < 4 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 || v >= 100.0 { format!("{v:.0} {}", UNITS[u]) } else { format!("{v:.1} {}", UNITS[u]) }
}

fn place_score(path: &str) -> i32 {
    let p = path.to_lowercase();
    let noisy = [r"\windows\", r"\appdata\", r"\programdata\", r"\program files", r"\.cache\", r"\target\", r"\obj\"];
    let depth = p.matches('\\').count() as i32;
    let base = if noisy.iter().any(|n| p.contains(n)) {
        -140
    } else if p.contains(r"\users\") {
        30
    } else {
        0
    };
    let hidden = if p.contains(r"\.") { -60 } else { 0 };
    // Shortcuts are nearly always listed as apps already.
    let shortcut = if p.ends_with(".lnk") || p.ends_with(".url") { -200 } else { 0 };
    base + hidden + shortcut - depth * 3
}

fn build(h: Hit, needle: &Needle, now: i64) -> Item {
    let p = Path::new(&h.path);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // No match on the name means it matched the path or an Everything operator.
    let fit = needle.score(&Hay::new(&name)).max(needle.score(&Hay::new(&stem)).map(|s| s - 5)).unwrap_or(300);
    let days = (now - h.modified).max(0) / 86_400;
    let recent = match days {
        0..=1 => 60,
        2..=7 => 45,
        8..=30 => 25,
        31..=180 => 10,
        _ => 0,
    };
    let dir = p.parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    let date = time::short_date(time::Zone::local().from_utc(h.modified.div_euclid(60)));
    let subtitle = if h.folder { dir } else { format!("{dir}  ·  {}  ·  {date}", size(h.size)) };
    let score = fit + rank::FILE + recent + place_score(&h.path) + if h.folder { 25 } else { 0 };
    item(&h.path, h.folder, subtitle).score(score.max(rank::LAST_RESORT + 1))
}

impl Provider for Files {
    fn id(&self) -> &'static str {
        "files"
    }

    fn speed(&self) -> Speed {
        Speed::Background
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope {
            title: "Files",
            subtitle: "Search files and folders only. Everything syntax such as ext:pdf works too",
            placeholder: "Search files and folders",
            keywords: "file|folder|document|everything|search files|find",
            icon: Icon::Glyph('\u{e8b7}', Tone::Orange),
        })
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        let cfg = config::get();
        if !cfg.files.enabled {
            return;
        }
        if q.scoped && !everything::running() {
            out.push(
                Item::new("files:off", "Everything is not running", "File", Icon::Glyph('\u{e7ba}', Tone::Slate))
                    .subtitle("File search needs voidtools Everything in the background")
                    .ephemeral(),
            );
            return;
        }
        // One Latin letter matches half the disk; one kanji is a real search.
        if q.is_empty() || (q.text.len() < 2) {
            return;
        }
        let exclude: String = cfg.files.exclude.iter().map(|e| format!(" !\"{e}\"")).collect();
        let mut hits = everything::search(&format!("<{}>{exclude}", q.text), 80);
        // The newest 80 matches may miss an older file that starts with the query.
        if hits.len() >= 80 && !q.text.contains([' ', ':', '*', '|', '"', '<']) {
            hits.extend(everything::search(&format!("startwith:{}{exclude}", q.text), 60));
        }
        let needle = Needle::new(&q.text);
        let t = now() as i64;
        let mut items: Vec<Item> = hits.into_iter().map(|h| build(h, &needle, t)).collect();
        items.sort_by_key(|i| -i.score);
        items.dedup_by(|a, b| a.id == b.id);
        items.truncate(if q.scoped { LIMIT * 2 } else { LIMIT });
        out.append(&mut items);
    }

    fn resolve(&self, id: &str) -> Option<Item> {
        let path = id.strip_prefix("files:")?;
        // This runs while the palette opens. A server that is off would hold that up for seconds.
        if shell::is_remote(path) {
            return Some(item(path, Path::new(path).extension().is_none(), "Network location".into()));
        }
        let meta = std::fs::metadata(path).ok()?;
        let dir = Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        Some(item(path, meta.is_dir(), dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn shares_are_not_contacted_before_they_are_opened() {
        assert!(matches!(item(r"\\server\share", true, String::new()).icon, Icon::Glyph(..)));
        assert!(matches!(item(r"C:\Windows", true, String::new()).icon, Icon::Shell(_)));
        // The server does not exist, so a probe would find nothing and drop the item.
        let shown = Files.resolve(r"files:\\no-such-server.invalid\share").unwrap();
        assert_eq!((shown.kind, shown.subtitle.as_str()), ("Folder", "Network location"));
        assert_eq!(Files.resolve(r"files:\\no-such-server.invalid\share\a.pdf").unwrap().kind, "File");
        assert!(Files.resolve(r"files:C:\no such folder").is_none());
    }
}
