use super::data::{self, Value};
use std::path::PathBuf;
use std::sync::{Arc, OnceLock, RwLock};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub struct Config {
    pub hotkey: String,
    pub fallback_hotkey: String,
    pub ignore_in_fullscreen: bool,
    pub theme: ThemeChoice,
    pub animations: bool,
    /// Install new GitHub releases by itself.
    pub auto_update: bool,
    pub search_url: String,
    /// Look up Japanese words on jisho.org.
    pub dictionary: bool,
    pub convert: Convert,
    pub files: Files,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeChoice {
    Auto,
    Day,
    Night,
}

#[derive(Clone, Debug)]
pub struct Convert {
    /// Everything converts to this unless told otherwise. "auto" follows the Windows region.
    pub currency: String,
    /// Shown after the home currency, and when converting from it.
    pub other_currencies: Vec<String>,
    /// A city or abbreviation from the zone table, or "auto" for the zone Windows is set to.
    pub time_zone: String,
    pub world_clock: Vec<String>,
}

#[derive(Clone, Debug)]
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
            dictionary: true,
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

/// A setting that can be read from the file.
trait Setting {
    /// What is wrong with the value, if anything.
    fn set(&mut self, v: &Value) -> Result<(), String>;
}

impl Setting for bool {
    fn set(&mut self, v: &Value) -> Result<(), String> {
        let Value::Bool(b) = v else {
            return Err("must be true or false".into());
        };
        *self = *b;
        Ok(())
    }
}

impl Setting for String {
    fn set(&mut self, v: &Value) -> Result<(), String> {
        *self = v.text().ok_or("must be a text in quotes")?.into();
        Ok(())
    }
}

impl Setting for Vec<String> {
    fn set(&mut self, v: &Value) -> Result<(), String> {
        let texts = v.list().and_then(|l| l.iter().map(|t| t.text().map(String::from)).collect());
        *self = texts.ok_or("must be a list of texts, like [\"a\", \"b\"]")?;
        Ok(())
    }
}

impl Setting for ThemeChoice {
    fn set(&mut self, v: &Value) -> Result<(), String> {
        *self = match v.text() {
            Some("auto") => Self::Auto,
            Some("day") => Self::Day,
            Some("night") => Self::Night,
            _ => return Err("must be \"auto\", \"day\" or \"night\"".into()),
        };
        Ok(())
    }
}

/// Reads a table into the fields of a struct. Anything else in it is an error.
fn fill(table: &Value, fields: &mut [(&str, &mut dyn Setting)]) -> Result<(), String> {
    for (key, v) in table.table().ok_or("must be a group of settings")? {
        match fields.iter_mut().find(|f| f.0 == key) {
            Some((_, field)) => field.set(v).map_err(|e| format!("{key} {e}"))?,
            None => {
                let known: Vec<_> = fields.iter().map(|f| f.0).collect();
                return Err(format!("there is no setting \"{key}\", only {}", known.join(", ")));
            }
        }
    }
    Ok(())
}

impl Setting for Convert {
    fn set(&mut self, v: &Value) -> Result<(), String> {
        fill(
            v,
            &mut [
                ("currency", &mut self.currency),
                ("other_currencies", &mut self.other_currencies),
                ("time_zone", &mut self.time_zone),
                ("world_clock", &mut self.world_clock),
            ],
        )
    }
}

impl Setting for Files {
    fn set(&mut self, v: &Value) -> Result<(), String> {
        fill(v, &mut [("enabled", &mut self.enabled), ("exclude", &mut self.exclude)])
    }
}

impl Config {
    fn parse(text: &str) -> Result<Self, String> {
        let mut c = Self::default();
        fill(
            &data::toml(text)?,
            &mut [
                ("hotkey", &mut c.hotkey),
                ("fallback_hotkey", &mut c.fallback_hotkey),
                ("ignore_in_fullscreen", &mut c.ignore_in_fullscreen),
                ("theme", &mut c.theme),
                ("animations", &mut c.animations),
                ("auto_update", &mut c.auto_update),
                ("search_url", &mut c.search_url),
                ("dictionary", &mut c.dictionary),
                ("convert", &mut c.convert),
                ("files", &mut c.files),
            ],
        )?;
        Ok(c)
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
    match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|t| Config::parse(&t)) {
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
    use super::*;
    #[test]
    fn template_matches_defaults() {
        let from_file = Config::parse(TEMPLATE).unwrap();
        assert_eq!(format!("{from_file:?}"), format!("{:?}", Config::default()));
    }
    #[test]
    fn some_settings() {
        let c = Config::parse("theme = 'night'\nconvert.currency = 'SAR'\n[files]\nexclude = []").unwrap();
        assert_eq!((c.theme, c.convert.currency.as_str(), c.files.exclude.len()), (ThemeChoice::Night, "SAR", 0));
        assert_eq!((c.hotkey.as_str(), c.files.enabled), ("alt+space", true));
    }
    #[test]
    fn mistakes() {
        for (text, says) in [
            ("hotky = 'x'", "no setting \"hotky\""),
            ("[files]\nenabled = 'yes'", "files enabled must be true or false"),
            ("theme = 'dark'", "theme must be"),
            ("files = true", "files must be a group"),
            ("convert.other_currencies = ['USD', 1]", "must be a list"),
        ] {
            let e = Config::parse(text).unwrap_err();
            assert!(e.contains(says), "{e}");
        }
    }
}
