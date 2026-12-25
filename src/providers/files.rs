use crate::core::config;
use crate::core::history::now;
use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::map::Seen;
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query, Scope, Speed};
use crate::platform::everything::{self, Hit};
use crate::platform::{clipboard, shell, time};
use std::path::Path;

const LIMIT: usize = 24;
/// Leaves room for the documents below the programs.
const MAX_PROGRAMS: usize = LIMIT / 2;

/// File search through Everything.
pub struct Files;

pub fn item(path: &str, folder: bool, subtitle: String) -> Item {
    let p = Path::new(path);
    let name = p.file_name().map_or(path.to_string(), |n| n.to_string_lossy().into_owned());
    let own = || path.to_string();
    let (a, b, c, d) = (own(), own(), own(), own());
    let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut item = Item::new(
        format!("files:{path}"),
        name,
        if folder { "Folder" } else { "File" },
        Icon::Shell(own()),
    )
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
    if u == 0 || v >= 100.0 {
        return format!("{} {}", v.round() as i64, UNITS[u]);
    }
    let tenths = (v * 10.0).round() as i64;
    format!("{}.{} {}", tenths / 10, tenths % 10, UNITS[u])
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

/// Puts programs above all other files, without lifting them over apps and settings
/// that fit better: the other files move down instead.
fn arrange(mut programs: Vec<Item>, mut rest: Vec<Item>, limit: usize) -> Vec<Item> {
    programs.sort_by_key(|i| -i.score);
    programs.truncate(MAX_PROGRAMS);
    rest.sort_by_key(|i| -i.score);
    if let Some(last) = programs.last() {
        let cap = last.score - 1;
        rest.iter_mut().for_each(|i| i.score = i.score.min(cap));
    }
    programs.append(&mut rest);
    programs.truncate(limit);
    programs
}

/// The item, and whether it is a program whose name fits the query.
fn build(h: Hit, needle: &Needle, now: i64) -> (Item, bool) {
    let p = Path::new(&h.path);
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let stem = p.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    // No match on the name means it matched the path or an Everything operator.
    let named = needle.score(&Hay::new(&name)).max(needle.score(&Hay::new(&stem)).map(|s| s - 5));
    let fit = named.unwrap_or(300);
    let program = !h.folder && named.is_some_and(|s| s >= 440) && name.to_lowercase().ends_with(".exe");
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
    let score = fit + rank::FILE
        + if program {
            // Programs live in "noisy" folders, so the place says less about them.
            120 + recent / 2 + place_score(&h.path) / 4
        } else {
            recent + place_score(&h.path) + if h.folder { 25 } else { 0 }
        };
    (item(&h.path, h.folder, subtitle).score(score.max(rank::LAST_RESORT + 2)), program)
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
        // The newest 80 matches may miss programs, and an older file that starts with the query.
        if hits.len() >= 80 {
            hits.extend(everything::search(&format!("<{}> ext:exe{exclude}", q.text), 200));
        }
        if hits.len() >= 80 && !q.text.contains([' ', ':', '*', '|', '"', '<']) {
            hits.extend(everything::search(&format!("startwith:{}{exclude}", q.text), 60));
        }
        let needle = Needle::new(&q.text);
        let t = now() as i64;
        let mut seen = Seen::default();
        hits.retain(|h| seen.insert(&h.path));
        let (programs, rest): (Vec<_>, Vec<_>) =
            hits.into_iter().map(|h| build(h, &needle, t)).partition(|(_, program)| *program);
        let items = |v: Vec<(Item, bool)>| v.into_iter().map(|(i, _)| i).collect();
        out.append(&mut arrange(items(programs), items(rest), if q.scoped { LIMIT * 2 } else { LIMIT }));
    }

    fn last_row(&self, readings: &[Query]) -> Option<Item> {
        if !config::get().files.enabled {
            return None;
        }
        let exe = everything::program()?;
        let typed = &readings[0].text;
        let search = match readings {
            [one] => one.text.clone(),
            // It cannot be known here which reading was meant, so look for all of them.
            many => many.iter().map(|q| format!("<{}>", q.text)).collect::<Vec<_>>().join("|"),
        };
        Some(
            Item::new("files:more", "Show more in Everything", "Search", Icon::Shell(exe.clone()))
                .subtitle(format!("All files and folders for \u{201c}{typed}\u{201d}"))
                .ephemeral()
                .task(Task::detached("Show more", "show", '\u{e721}', move || {
                    shell::execute(None, &exe, &everything::arguments(&search));
                })),
        )
    }

    fn resolve(&self, id: &str) -> Option<Item> {
        let path = id.strip_prefix("files:")?;
        let meta = std::fs::metadata(path).ok()?;
        let dir = Path::new(path).parent().map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
        Some(item(path, meta.is_dir(), dir))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(path: &str) -> Hit {
        Hit { path: path.into(), folder: false, size: 1, modified: 0 }
    }

    #[test]
    fn programs_come_first() {
        let needle = Needle::new("report");
        let score = |p: &str| build(hit(p), &needle, 0).0;
        let (exe, doc) = (r"C:\Program Files\Some App\bin\CrashReporter.exe", r"C:\Users\me\report.docx");
        assert!(build(hit(exe), &needle, 0).1);
        assert!(score(doc).score > score(exe).score);
        let order = arrange(vec![score(exe)], vec![score(doc)], LIMIT);
        assert_eq!(order[0].title, "CrashReporter.exe");
        assert!(order[0].score > order[1].score);
    }
    #[test]
    fn sizes() {
        let all = [0, 1023, 1024, 1536, 102_300, 1 << 20, 5_000_000_000, 3 << 40].map(size);
        assert_eq!(all, ["0 B", "1023 B", "1.0 KB", "1.5 KB", "99.9 KB", "1.0 MB", "4.7 GB", "3.0 TB"]);
    }
    #[test]
    fn programs_leave_room() {
        let exe = |n: usize| item(&format!(r"C:\{n}.exe"), false, String::new()).score(500);
        let rest = vec![item(r"C:\a.txt", false, String::new()).score(900)];
        let all = arrange((0..50).map(exe).collect(), rest, LIMIT);
        assert_eq!((all.len(), all[MAX_PROGRAMS].title.as_str()), (MAX_PROGRAMS + 1, "a.txt"));
    }
    #[test]
    fn everything_command_line() {
        assert_eq!(everything::arguments("a \"b\""), "-s \"a \"\"\"b\"\"\"\"");
    }
}
