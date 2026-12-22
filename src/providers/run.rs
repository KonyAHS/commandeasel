use super::files;
use crate::core::item::{Icon, Item, Task, Tone, rank};
use crate::core::provider::{Provider, Query};
use crate::platform::{self, shell};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock, RwLock};

/// Paths and command lines, like the Run dialog.
#[derive(Default)]
pub struct Run {
    /// Lower-case name without extension -> full path, for everything on PATH.
    programs: Arc<RwLock<HashMap<String, String>>>,
    scan: OnceLock<()>,
}

fn scan_path() -> HashMap<String, String> {
    let mut map = HashMap::new();
    for dir in std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()) {
        for e in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            let p = e.path();
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ["exe", "cmd", "bat", "msc", "cpl"].contains(&ext.as_str())
                && let Some(stem) = p.file_stem()
            {
                map.entry(stem.to_string_lossy().to_lowercase()).or_insert_with(|| p.to_string_lossy().into_owned());
            }
        }
    }
    map
}

fn as_path(text: &str) -> Option<String> {
    let t = text.trim_matches('"');
    let t = match t.strip_prefix('~') {
        Some(r) if r.is_empty() || r.starts_with(['\\', '/']) => format!("%USERPROFILE%{r}"),
        _ => t.to_string(),
    };
    let b = t.as_bytes();
    let drive = b.len() >= 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && matches!(b[2], b'\\' | b'/');
    // Network paths are left to the shell; probing them here could hang for seconds.
    (drive || t.starts_with('%')).then(|| shell::expand(&t).replace('/', "\\")).filter(|p| !p.starts_with(r"\\"))
}

impl Provider for Run {
    fn id(&self) -> &'static str {
        "run"
    }

    fn on_summon(&self) {
        self.scan.get_or_init(|| {
            let programs = self.programs.clone();
            platform::spawn("path", move || *programs.write().unwrap() = scan_path());
        });
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.is_empty() {
            return;
        }
        if q.text.starts_with(r"\\") && q.text.len() > 3 {
            out.push(files::item(&q.text, true, "Network location".into()).score(rank::CERTAIN));
            return;
        }
        if let Some(path) = as_path(&q.text) {
            if let Ok(meta) = std::fs::metadata(&path) {
                let mut item = files::item(&path, meta.is_dir(), path.clone()).score(rank::CERTAIN);
                if item.title.is_empty() {
                    item.title = path;
                }
                out.push(item);
            }
            return;
        }
        let (head, args) = q.text.split_once(' ').map_or((q.text.as_str(), ""), |(a, b)| (a, b.trim()));
        let key = head.to_lowercase();
        let key = key.strip_suffix(".exe").unwrap_or(&key);
        let programs = self.programs.read().unwrap();
        let Some(path) = programs.get(key) else { return };
        let line = q.text.clone();
        let go = |verb: Option<&'static str>| {
            let (path, args) = (path.clone(), args.to_string());
            move || {
                if path.to_lowercase().ends_with(".exe") && !shell::is_console_program(&path) {
                    shell::execute(verb, &path, &args);
                } else {
                    // Keep the terminal open so the output can be read.
                    shell::execute(verb, "cmd.exe", &format!("/k \"\"{path}\" {args}\""));
                }
            }
        };
        out.push(
            Item::new(format!("run:{line}"), format!("Run {line}"), "Command", Icon::Glyph('\u{e756}', Tone::Slate))
                .subtitle(path.clone())
                // Plain words may just as well name a window or an app ("paste target"),
                // so only arguments that look like arguments make it a sure thing.
                .score(match args {
                    "" => 500,
                    a if a.contains(|c: char| c.is_ascii_digit() || "-/\\.:=\"%".contains(c)) => 860,
                    _ => 600,
                })
                .ephemeral()
                .task(Task::detached("Run", "run", '\u{e768}', go(None)))
                .task(Task::detached("Run as admin", "run", '\u{e7ef}', go(Some("runas")))),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paths() {
        assert_eq!(as_path("c:/Windows").as_deref(), Some("c:\\Windows"));
        assert!(as_path("~\\Documents").unwrap().contains("\\Users\\"));
        assert_eq!(as_path("notepad"), None);
    }
}
