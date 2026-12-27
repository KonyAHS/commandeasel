use crate::core::config;
use crate::core::item::{Icon, Item, Task, Tone, rank};
use crate::core::provider::{Provider, Query};
use crate::platform::shell;

/// Opens addresses, and offers a web search as the last result.
pub struct Web;

const TLDS: &str = "|com|org|net|io|dev|app|ai|gg|tv|me|co|sa|jp|uk|de|fr|us|eu|info|edu|gov|xyz|sh|rs|ly|cc|to|";

fn address(q: &str) -> Option<String> {
    if q.contains(char::is_whitespace) || q.contains('\\') {
        return None;
    }
    let low = q.to_lowercase();
    if low.starts_with("http://") || low.starts_with("https://") {
        return (q.len() > 8).then(|| q.to_string());
    }
    let host = low.split(['/', '?', '#']).next()?;
    let (name, port) = host.split_once(':').map_or((host, None), |(a, b)| (a, Some(b)));
    if port.is_some_and(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return None;
    }
    let labels: Vec<&str> = name.split('.').collect();
    let clean = labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_alphanumeric() || c == '-'));
    let ip = labels.len() == 4 && labels.iter().all(|l| l.parse::<u8>().is_ok());
    if clean && (name == "localhost" && port.is_some() || ip) {
        return Some(format!("http://{q}"));
    }
    let known = labels.len() > 1 && TLDS.contains(&format!("|{}|", labels.last()?));
    (clean && known).then(|| format!("https://{q}"))
}

pub fn encode(q: &str) -> String {
    q.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => (b as char).to_string(),
            b' ' => "+".into(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

impl Provider for Web {
    fn id(&self) -> &'static str {
        "web"
    }
    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.is_empty() {
            return;
        }
        let glyph = Icon::Glyph('\u{e774}', Tone::Blue);
        if let Some(url) = address(&q.text) {
            out.push(
                Item::new("web:open", format!("Open {}", q.text), "Web", glyph)
                    .subtitle(url.clone())
                    // A file called "notes.me" may still win; a real URL should not lose.
                    .score(if q.lower.starts_with("http") { rank::CERTAIN } else { rank::LIKELY + 60 })
                    .ephemeral()
                    .task(Task::detached("Open in browser", "open", '\u{e8a7}', move || {
                        shell::open(&url);
                    })),
            );
        }
        let url = config::get().search_url.replace("{}", &encode(&q.text));
        out.push(
            Item::new("web:search", format!("Search the web for \u{201c}{}\u{201d}", q.text), "Web", Icon::Glyph('\u{e721}', Tone::Blue))
                .subtitle("Opens in your default browser")
                .score(rank::LAST_RESORT)
                .ephemeral()
                .task(Task::detached("Search", "search", '\u{e721}', move || {
                    shell::open(&url);
                })),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        assert_eq!(address("github.com/rust-lang").as_deref(), Some("https://github.com/rust-lang"));
        assert_eq!(address("192.168.1.1").as_deref(), Some("http://192.168.1.1"));
        assert_eq!(address("localhost:3000").as_deref(), Some("http://localhost:3000"));
        for no in ["notes.txt", "3.5", "hello", "a b.com", "localhost", "c:\\x.com", "1.2.3"] {
            assert_eq!(address(no), None, "{no}");
        }
        assert_eq!(encode("a&b ü"), "a%26b+%C3%BC");
    }
}
