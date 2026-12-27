//! Everything the palette can find. To add a feature: write a `Provider` in a new
//! file here and list it in `all()`. Ranking, history, scoping, threading and
//! drawing come for free.

mod apps;
mod clips;
mod clock;
pub mod convert;
mod files;
mod run;
mod settings;
pub mod system;
mod timers;
mod web;
mod windows;
mod words;

use crate::core::provider::Provider;
use std::sync::Arc;

pub fn all() -> Vec<Arc<dyn Provider>> {
    vec![
        Arc::new(timers::Timers::default()),
        Arc::new(convert::Converter),
        Arc::new(apps::Apps::default()),
        Arc::new(settings::Settings::default()),
        Arc::new(windows::Windows::default()),
        Arc::new(system::System::default()),
        Arc::new(clock::Clock),
        Arc::new(run::Run::default()),
        Arc::new(clips::Clips::default()),
        Arc::new(words::Words::default()),
        Arc::new(files::Files),
        Arc::new(web::Web),
    ]
}

/// Fills the home list until there is enough history.
pub const STARTERS: &[&str] = &[
    "settings:ms-settings:display",
    "settings:ms-settings:bluetooth",
    "settings:ms-settings:sound",
    "settings:ms-settings:network-wifi",
    "settings:ms-settings:installed-apps",
    "scope:clips",
    "scope:windows",
    "scope:timers",
];

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    #[test]
    fn ids_are_unique() {
        let all = super::all();
        let ids: HashSet<_> = all.iter().map(|p| p.id()).collect();
        assert_eq!(ids.len(), all.len());
        assert!(ids.iter().all(|i| !i.contains(':') && *i != "scope"));
    }
}
