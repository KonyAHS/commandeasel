use super::data::{self, quoted};
use super::map::Map;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Default, Clone)]
struct Use {
    count: u32,
    last: u64,
}

/// Remembers what was used, and which query it was picked for.
#[derive(Default)]
pub struct History {
    uses: Map<Use>,
    picks: Map<String>,
    path: PathBuf,
}

const MAX_USES: usize = 400;
const MAX_PICKS: usize = 600;

pub fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let mut h: History = std::fs::read(&path).ok().and_then(|b| Self::parse(&b)).unwrap_or_default();
        h.path = path;
        h
    }

    fn parse(json: &[u8]) -> Option<Self> {
        let v = data::json(json)?;
        let table = |key: &str| v.get(key).and_then(|t| t.table()).unwrap_or_default();
        let mut h = Self::default();
        for (id, u) in table("uses") {
            let n = |key: &str| u.get(key).and_then(|n| n.number());
            h.uses.insert(id, Use { count: n("count")? as u32, last: n("last")? as u64 });
        }
        for (query, id) in table("picks") {
            h.picks.insert(query, id.text()?.into());
        }
        Some(h)
    }

    fn json(&self) -> String {
        let uses: Vec<_> = self
            .uses
            .iter()
            .map(|(id, u)| format!("{}:{{\"count\":{},\"last\":{}}}", quoted(id), u.count, u.last))
            .collect();
        let picks: Vec<_> = self.picks.iter().map(|(q, id)| format!("{}:{}", quoted(q), quoted(id))).collect();
        format!("{{\"uses\":{{{}}},\"picks\":{{{}}}}}", uses.join(","), picks.join(","))
    }

    pub fn record(&mut self, query: &str, id: &str) {
        let count = self.uses.get(id).map_or(0, |u| u.count) + 1;
        self.uses.insert(id, Use { count, last: now() });
        if !query.is_empty() {
            if self.picks.len() >= MAX_PICKS {
                self.picks = Map::default();
            }
            self.picks.insert(query, id.to_string());
        }
        if self.uses.len() > MAX_USES {
            let mut by_age: Vec<_> = self.uses.iter().map(|(k, u)| (u.last, k.to_string())).collect();
            by_age.sort();
            for (_, k) in by_age.into_iter().take(MAX_USES / 4) {
                self.uses.remove(&k);
            }
        }
        let _ = std::fs::write(&self.path, self.json());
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
        v.into_iter().take(n).map(|(_, k)| k.to_string()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn file_format() {
        // Written by version 0.3.0.
        let old = br#"{"uses":{"apps:C:\\x \"y\"":{"count":3,"last":1766650000}},"picks":{"\u65e5":"apps:a"}}"#;
        let h = History::parse(old).unwrap();
        for h in [History::parse(h.json().as_bytes()).unwrap(), h] {
            let u = h.uses.get("apps:C:\\x \"y\"").unwrap();
            assert_eq!((u.count, u.last, h.picks.get("日").unwrap().as_str()), (3, 1_766_650_000, "apps:a"));
        }
        assert!(History::parse(b"{}").is_some());
        assert!(History::parse(b"broken").is_none());
    }
}
