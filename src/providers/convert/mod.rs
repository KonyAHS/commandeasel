//! Calculator, units, currency and time zones behind a single parser pipeline.
//! Grown out of the "Quick Convert" extension: no keyword, forgiving input, and
//! everything lands in the configured home units unless a target is given.

mod calc;
pub mod currency;
mod lengths;
mod number;
pub mod units;
mod zones;

use crate::core::config::{self, Config};
use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::provider::{Provider, Query};
use crate::platform::{self, clipboard, time};
use std::sync::Once;

#[derive(Debug, Clone, PartialEq)]
pub struct Answer {
    /// The result, big: "652.13 SAR".
    pub out: String,
    pub detail: String,
    pub copy: String,
}

impl Answer {
    fn new(out: impl Into<String>, detail: impl Into<String>) -> Self {
        let out = out.into();
        Self { copy: out.clone(), out, detail: detail.into() }
    }
    fn copying(mut self, s: impl Into<String>) -> Self {
        self.copy = s.into();
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Math,
    Length,
    Unit,
    Money,
    Time,
}

#[derive(Debug, Clone)]
pub struct Reply {
    pub kind: Kind,
    /// How the query was understood: "27,500 JPY".
    pub input: String,
    pub answers: Vec<Answer>,
    /// False when the query might just as well be the start of a name ("3d").
    pub certain: bool,
}

/// The first engine that understands the query wins.
pub fn convert(q: &str, cfg: &Config) -> Option<Reply> {
    if q.is_empty() || q.len() > 200 {
        return None;
    }
    calc::convert(q)
        .or_else(|| lengths::convert(q))
        .or_else(|| units::convert(q))
        .or_else(|| currency::convert(q, &cfg.convert))
        .or_else(|| zones::convert(q, &cfg.convert))
        .filter(|r| !r.answers.is_empty())
}

/// Every way to split "<something> to <target>". Several are possible because
/// "in" is both a connector and a unit ("5 in in cm").
fn splits(s: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    // ASCII lowering keeps byte offsets valid.
    let low = s.to_ascii_lowercase();
    for word in [" to ", " in ", " into ", " as "] {
        // Matches may share a space, as in "5 in in cm".
        for (i, _) in low.char_indices().filter(|(i, c)| *c == ' ' && low[*i..].starts_with(word)) {
            out.push((i, i + word.len()));
        }
    }
    for sign in ["->", "=>"] {
        for (i, _) in low.match_indices(sign) {
            out.push((i, i + 2));
        }
    }
    for (i, _) in low.match_indices('=') {
        if !low[i + 1..].starts_with('>') {
            out.push((i, i + 1));
        }
    }
    out.sort();
    out.into_iter()
        .map(|(a, b)| (s[..a].trim(), s[b..].trim()))
        .filter(|(a, b)| !a.is_empty() && !b.is_empty())
        .collect()
}

/// "usd, eur and gbp"
fn targets(s: &str) -> Vec<&str> {
    let mut parts = vec![s];
    for sep in [",", ";", "&", " and "] {
        parts = parts.into_iter().flat_map(|p| p.split(sep)).collect();
    }
    parts.into_iter().map(str::trim).filter(|p| !p.is_empty()).collect()
}

pub struct Converter;

impl Provider for Converter {
    fn id(&self) -> &'static str {
        "convert"
    }

    fn on_summon(&self) {
        static PRELOAD: Once = Once::new();
        PRELOAD.call_once(|| platform::spawn("zones", time::preload));
        currency::refresh_if_stale();
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        let Some(reply) = convert(&q.text, &config::get()) else { return };
        let base = if reply.certain { rank::CERTAIN } else { rank::LIKELY };
        let (glyph, tone, kind) = match reply.kind {
            Kind::Math => ('\u{e8ef}', Tone::Slate, "Calculator"),
            Kind::Length => ('\u{ecc6}', Tone::Teal, "Length"),
            Kind::Unit => ('\u{e8ef}', Tone::Teal, "Unit"),
            Kind::Money => ('\u{e8c7}', Tone::Green, "Currency"),
            Kind::Time => ('\u{e775}', Tone::Violet, "Time"),
        };
        for (n, a) in reply.answers.into_iter().enumerate() {
            let copy = move |s: String| move || {
                clipboard::copy(&s);
                Outcome::Hide
            };
            let both = format!("{} = {}", reply.input, a.out);
            let mut item = Item::new(format!("convert:{n}"), a.out.clone(), kind, Icon::Glyph(glyph, tone))
                .subtitle(a.detail)
                .score(base - n as i32)
                .hero(reply.input.clone(), a.out.clone())
                .task(Task::inline("Copy result", "copy", '\u{e8c8}', copy(a.copy.clone())))
                .ephemeral();
            if a.copy != a.out {
                item = item.task(Task::inline("Copy with unit", "copy", '\u{e8c8}', copy(a.out)));
            }
            out.push(item.task(Task::inline("Copy as equation", "copy", '\u{e8ef}', copy(both))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(q: &str) -> String {
        convert(q, &Config::default()).map(|r| r.answers[0].out.clone()).unwrap_or_default()
    }
    fn certain(q: &str) -> bool {
        convert(q, &Config::default()).is_some_and(|r| r.certain)
    }

    #[test]
    fn math() {
        assert_eq!(first("2+2"), "4");
        assert_eq!(first("(3+4)*1,500"), "10,500");
        assert_eq!(first("150 + 15%"), "172.5");
        assert_eq!(first("20% of 150"), "30");
        assert_eq!(first("sqrt(2)^2"), "2");
        assert_eq!(first("3 x 4"), "12");
        assert_eq!(first("2pi"), "6.283185307");
        for not_math in ["7-zip", "2026-12-22", "42", "-5", "notepad++", "a+b", "10%"] {
            assert_eq!(first(not_math), "", "{not_math}");
        }
    }
    #[test]
    fn lengths_flip_home() {
        assert_eq!(first("180cm"), "5 ft 10.9 in");
        assert_eq!(first("5'11"), "180.3 cm");
        assert_eq!(first("5 ft 11 in"), "180.3 cm");
        assert_eq!(first("5ft11 to m"), "1.803 m");
        assert_eq!(first("10 in to cm"), "25.4 cm");
        assert_eq!(first("5 in in cm"), "12.7 cm");
    }
    #[test]
    fn units() {
        assert_eq!(first("70kg"), "154.324 lb");
        assert_eq!(first("100f"), "37.7778 °C");
        assert_eq!(first("5 miles to km"), "8.04672 km");
        assert_eq!(first("1,500 kg to lb"), "3,306.93 lb");
        assert_eq!(first("5,5 kg to lb"), "12.1254 lb");
        assert_eq!(first("(2+3) kg to g"), "5,000 g");
        assert_eq!(first("-40 c to f"), "-40 °F");
        assert_eq!(first("5 kg to km"), "");
    }
    #[test]
    fn bare_units_stay_modest() {
        assert!(!certain("3d"));
        assert!(!certain("100f"));
        assert!(certain("100f to c"));
    }
    #[test]
    fn zones_need_intent() {
        assert!(certain("3pm est"));
        assert!(certain("time in tokyo"));
        for no in ["now", "cat", "west", "sun", "steam", "may", "london", "run time", "12"] {
            assert_eq!(first(no), "", "{no}");
        }
        assert!(first("15:00 utc to riyadh").contains("Riyadh"));
    }
}
