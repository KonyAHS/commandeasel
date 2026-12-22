use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Default, Clone)]
struct Use {
    count: u32,
    last: u64,
}

/// Remembers what was used, and which query it was picked for.
#[derive(Serialize, Deserialize, Default)]
pub struct History {
    #[serde(default)]
    uses: HashMap<String, Use>,
    #[serde(default)]
    picks: HashMap<String, String>,
    #[serde(skip)]
    path: PathBuf,
}

const MAX_USES: usize = 400;
const MAX_PICKS: usize = 600;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let mut h: History =
            std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        h.path = path;
        h
    }

    pub fn record(&mut self, query: &str, id: &str) {
        let e = self.uses.entry(id.to_string()).or_default();
        e.count += 1;
        e.last = now();
        if !query.is_empty() {
            if self.picks.len() >= MAX_PICKS {
                self.picks.clear();
            }
            self.picks.insert(query.to_string(), id.to_string());
        }
        if self.uses.len() > MAX_USES {
            let mut by_age: Vec<_> = self.uses.iter().map(|(k, u)| (u.last, k.clone())).collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(MAX_USES / 4) {
                self.uses.remove(&k);
            }
        }
        if let Ok(json) = serde_json::to_vec(self) {
            let _ = std::fs::write(&self.path, json);
        }
    }

    fn weight(u: &Use, now: u64) -> f32 {
        let days = now.saturating_sub(u.last) as f32 / 86_400.0;
        (1.0 + u.count as f32).log2() * 0.5f32.powf(days / 14.0)
    }

    /// Ranking bonus for `id` when `query` was typed.
    pub fn boost(&self, query: &str, id: &str, now: u64) -> i32 {
        let habit = self.uses.get(id).map_or(0.0, |u| (Self::weight(u, now) * 45.0).min(200.0)) as i32;
        let picked = self.picks.get(query).is_some_and(|p| p == id);
        habit + if picked { 160 } else { 0 }
    }

    pub fn top(&self, n: usize) -> Vec<String> {
        let now = now();
        let mut v: Vec<_> = self.uses.iter().map(|(k, u)| (Self::weight(u, now), k)).collect();
        v.sort_by(|a, b| b.0.total_cmp(&a.0));
        v.into_iter().take(n).map(|(_, k)| k.clone()).collect()
    }
}
