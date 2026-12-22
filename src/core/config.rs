use serde::Deserialize;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::SystemTime;

#[derive(Deserialize, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub hotkey: String,
    pub fallback_hotkey: String,
    pub ignore_in_fullscreen: bool,
    pub theme: ThemeChoice,
    pub animations: bool,
    /// Install new GitHub releases by itself.
    pub auto_update: bool,
    pub search_url: String,
    pub convert: Convert,
    pub files: Files,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ThemeChoice {
    Auto,
    Day,
    Night,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Convert {
    /// Everything converts to this unless told otherwise. "auto" follows the Windows region.
    pub currency: String,
    /// Shown after the home currency, and when converting from it.
    pub other_currencies: Vec<String>,
    /// A city or abbreviation from the zone table, or "auto" for the zone Windows is set to.
    pub time_zone: String,
    pub world_clock: Vec<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct Files {
    pub enabled: bool,
    /// Path fragments that never show up in results.
    pub exclude: Vec<String>,
}

fn list(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hotkey: "alt+space".into(),
            fallback_hotkey: "ctrl+alt+space".into(),
            ignore_in_fullscreen: true,
            theme: ThemeChoice::Auto,
            animations: true,
            auto_update: true,
            search_url: "https://www.google.com/search?q={}".into(),
            convert: Convert::default(),
            files: Files::default(),
        }
    }
}

impl Default for Convert {
    fn default() -> Self {
        Self {
            currency: "auto".into(),
            other_currencies: list(&["USD", "EUR", "GBP"]),
            time_zone: "auto".into(),
            world_clock: list(&[
                "local", "utc", "london", "new york", "los angeles", "berlin", "dubai", "india", "tokyo", "sydney",
            ]),
        }
    }
}

impl Convert {
    pub fn home_currency(&self) -> String {
        match self.currency.trim() {
            c if c.eq_ignore_ascii_case("auto") => crate::platform::region_currency().unwrap_or_else(|| "USD".into()),
            c => c.to_uppercase(),
        }
    }
}

impl Default for Files {
    fn default() -> Self {
        Self {
            enabled: true,
            exclude: list(&[r"\node_modules\", r"\.git\", r"\$Recycle.Bin\", r"\WinSxS\", r"\__pycache__\", r"\AppData\Local\Temp\"]),
        }
    }
}

const TEMPLATE: &str = include_str!("../../assets/default-config.toml");

struct Store {
    config: Arc<Config>,
    stamp: Option<SystemTime>,
    error: Option<String>,
}

static STORE: OnceLock<RwLock<Store>> = OnceLock::new();

fn store() -> &'static RwLock<Store> {
    STORE.get_or_init(|| RwLock::new(Store { config: Arc::default(), stamp: None, error: None }))
}

fn dir(var: &str) -> PathBuf {
    let p = PathBuf::from(std::env::var_os(var).unwrap_or_default()).join("CommandEasel");
    let _ = std::fs::create_dir_all(&p);
    p
}

/// Hand-edited files (roaming).
pub fn path() -> PathBuf {
    dir("APPDATA").join("config.toml")
}

/// Caches and history (local).
pub fn data_dir() -> PathBuf {
    dir("LOCALAPPDATA")
}

pub fn get() -> Arc<Config> {
    store().read().unwrap().config.clone()
}

/// Why the file on disk could not be used, if so. The last good config stays active.
pub fn error() -> Option<String> {
    store().read().unwrap().error.clone()
}

/// Reloads if the file changed. Returns true when a different config is active.
pub fn reload() -> bool {
    let path = path();
    if !path.exists() {
        let _ = std::fs::write(&path, TEMPLATE);
    }
    let stamp = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let mut s = store().write().unwrap();
    if stamp.is_some() && s.stamp == stamp {
        return false;
    }
    s.stamp = stamp;
    match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| {
        toml::from_str::<Config>(&t).map_err(|e| e.message().to_string())
    }) {
        Ok(c) => {
            s.config = Arc::new(c);
            s.error = None;
            true
        }
        Err(e) => {
            s.error = Some(e);
            false
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn template_matches_defaults() {
        let from_file: super::Config = toml::from_str(super::TEMPLATE).unwrap();
        assert_eq!(format!("{from_file:?}"), format!("{:?}", super::Config::default()));
    }
}
