use super::files;
use crate::core::item::{Icon, Item, Task, Tone, rank};
use crate::core::provider::{Provider, Query};
use crate::platform::{self, shell};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};

/// Paths and command lines, like the Run dialog.
#[derive(Default)]
pub struct Run {
    programs: Arc<RwLock<Programs>>,
    scan: OnceLock<()>,
}

/// Everything on PATH that can be run.
#[derive(Default)]
struct Programs {
    folders: Vec<PathBuf>,
    /// File name and the folder it is in, sorted by `stem`.
    files: Vec<(Box<str>, u16)>,
}

/// Lower-case name without extension.
fn stem(name: &str) -> String {
    name.rsplit_once('.').map_or(name, |n| n.0).to_lowercase()
}

impl Programs {
    fn find(&self, key: &str) -> Option<String> {
        let n = self.files.binary_search_by(|f| stem(&f.0).as_str().cmp(key)).ok()?;
        let (name, folder) = &self.files[n];
        Some(self.folders[*folder as usize].join(&**name).to_string_lossy().into_owned())
    }
}

fn scan_path() -> Programs {
    let folders: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).collect();
    let mut files = Vec::new();
    for (n, dir) in folders.iter().enumerate() {
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            let ext = p.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
            if ["exe", "cmd", "bat", "msc", "cpl"].contains(&ext.as_str()) {
                files.push((e.file_name().to_string_lossy().into(), n as u16));
            }
        }
    }
    // Of the same name, the first folder on PATH wins.
    files.sort_by_cached_key(|f: &(Box<str>, u16)| stem(&f.0));
    files.dedup_by(|b, a| stem(&a.0) == stem(&b.0));
    files.shrink_to_fit();
    Programs { folders, files }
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
        let Some(path) = &programs.find(key) else {
            return;
        };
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
    fn programs() {
        let p = scan_path();
        let cmd = p.find("cmd").unwrap().to_lowercase();
        assert!(cmd.ends_with(r"\cmd.exe"), "{cmd}");
        assert_eq!(p.find("no such program"), None);
    }
    #[test]
    fn paths() {
        assert_eq!(as_path("c:/Windows").as_deref(), Some("c:\\Windows"));
        assert!(as_path("~\\Documents").unwrap().contains("\\Users\\"));
        assert_eq!(as_path("notepad"), None);
    }
}
