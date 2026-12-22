use crate::core::item::{Icon, Item, Outcome, Task, rank};
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query};
use crate::platform::{self, clipboard, shell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

const RESCAN: Duration = Duration::from_secs(300);
const LIMIT: usize = 12;

struct Entry {
    app: shell::App,
    name: Hay,
    /// Executable name, so "winword" finds Word.
    exe: Vec<Hay>,
    /// Uninstallers, manuals and web links rank last.
    clutter: bool,
}

#[derive(Default)]
pub struct Apps {
    index: Arc<RwLock<Vec<Entry>>>,
    scanned: Mutex<Option<Instant>>,
    busy: Arc<AtomicBool>,
}

fn is_clutter(a: &shell::App) -> bool {
    let n = a.name.to_lowercase();
    let t = a.target.as_deref().unwrap_or(&a.id).to_lowercase();
    ["uninstall", "readme", "release notes", "documentation", "license", "website", " manual", " help"]
        .iter()
        .any(|w| n.contains(w))
        || t.starts_with("http")
        || [".url", ".html", ".htm", ".txt", ".chm", ".pdf"].iter().any(|e| t.ends_with(e))
}

impl Entry {
    fn new(app: shell::App) -> Self {
        let exe = app
            .target
            .as_deref()
            .filter(|t| t.to_lowercase().ends_with(".exe"))
            .and_then(|t| std::path::Path::new(t).file_stem())
            .map(|s| Hay::new(&s.to_string_lossy()));
        Self { name: Hay::new(&app.name), exe: exe.into_iter().collect(), clutter: is_clutter(&app), app }
    }

    fn item(&self) -> Item {
        let launch = format!(r"shell:AppsFolder\{}", self.app.id);
        let store = self.app.id.contains('!');
        let subtitle = match &self.app.target {
            Some(t) => t.clone(),
            None if store => "Store app".into(),
            None => String::new(),
        };
        let run = |verb: Option<&'static str>| {
            let l = launch.clone();
            move || {
                shell::execute(verb, &l, "");
            }
        };
        let mut item = Item::new(format!("apps:{}", self.app.id), &self.app.name, "App", Icon::Shell(launch.clone()))
            .subtitle(subtitle)
            .task(Task::detached("Open", "open", '\u{e8a7}', run(None)));
        if let Some(t) = &self.app.target {
            let (dir, path) = (t.clone(), t.clone());
            item = item
                .task(Task::detached("Run as admin", "run", '\u{e7ef}', run(Some("runas"))))
                .task(Task::detached("Show in folder", "show", '\u{e838}', move || shell::reveal(&dir)))
                .task(Task::inline("Copy path", "copy", '\u{e8c8}', move || {
                    clipboard::copy(&path);
                    Outcome::Hide
                }));
        }
        item
    }
}

impl Provider for Apps {
    fn id(&self) -> &'static str {
        "apps"
    }

    fn on_summon(&self) {
        let mut last = self.scanned.lock().unwrap();
        if last.is_some_and(|t| t.elapsed() < RESCAN) || self.busy.swap(true, Ordering::AcqRel) {
            return;
        }
        *last = Some(Instant::now());
        let (index, busy) = (self.index.clone(), self.busy.clone());
        platform::spawn("apps", move || {
            if let Ok(apps) = shell::installed_apps() {
                *index.write().unwrap() = apps.into_iter().map(Entry::new).collect();
                platform::invalidate();
            }
            busy.store(false, Ordering::Release);
        });
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.is_empty() {
            return;
        }
        let needle = Needle::new(&q.text);
        let index = self.index.read().unwrap();
        let mut hits: Vec<(i32, &Entry)> = index
            .iter()
            .filter_map(|e| {
                let s = needle.score_keyed(&e.name, &e.exe)?;
                Some((s + rank::APP - if e.clutter { 300 } else { 0 }, e))
            })
            .collect();
        hits.sort_by_key(|h| -h.0);
        out.extend(hits.into_iter().take(LIMIT).map(|(s, e)| e.item().score(s)));
    }

    fn resolve(&self, id: &str) -> Option<Item> {
        let key = id.strip_prefix("apps:")?;
        self.index.read().unwrap().iter().find(|e| e.app.id == key).map(Entry::item)
    }
}
