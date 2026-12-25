//! Exchange rates from open.er-api.com (free, no key), cached on disk.

use super::number::{decimals, leading, short, two};
use super::{Answer, Kind, Reply, splits, targets};
use crate::core::config::{Convert, data_dir};
use crate::core::data;
use crate::core::map::Map;
use crate::platform::{self, http, time};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};
use std::time::{Duration, SystemTime};

const MAX_AGE: Duration = Duration::from_secs(6 * 3600);

/// Code, then everything people type for it.
#[rustfmt::skip]
const NAMES: &[(&str, &str)] = &[
    ("USD", "$|dollar|dollars|us dollar|us dollars|bucks|usd$"),
    ("EUR", "€|euro|euros"),
    ("GBP", "£|pound|pounds|quid|sterling|british pound|british pounds"),
    ("JPY", "¥|yen|japanese yen|円"),
    ("CNY", "yuan|rmb|renminbi|chinese yuan"),
    ("INR", "₹|rupee|rupees|indian rupee|indian rupees"),
    ("SAR", "riyal|riyals|saudi riyal|saudi riyals|sr|ريال"),
    ("QAR", "qatari riyal|qatari riyals|qr"),
    ("OMR", "omani rial|omani rials|rial"),
    ("AED", "dirham|dirhams|uae dirham|dhs|درهم"),
    ("KWD", "kuwaiti dinar|kd"),
    ("BHD", "bahraini dinar|bd"),
    ("JOD", "jordanian dinar|jd"),
    ("EGP", "egyptian pound|egyptian pounds|le"),
    ("KRW", "₩|won|korean won"),
    ("TRY", "₺|lira|turkish lira"),
    ("RUB", "₽|ruble|rubles|rouble|roubles"),
    ("PHP", "₱|philippine peso|philippine pesos"),
    ("MXN", "peso|pesos|mexican peso|mexican pesos"),
    ("ILS", "₪|shekel|shekels"),
    ("THB", "฿|baht"),
    ("CHF", "franc|francs|swiss franc|swiss francs"),
    ("CAD", "canadian dollar|canadian dollars|c$|ca$"),
    ("AUD", "australian dollar|australian dollars|aussie dollar|a$|au$"),
    ("NZD", "nz dollar|new zealand dollar|nz$"),
    ("HKD", "hong kong dollar|hk$"),
    ("SGD", "singapore dollar|s$"),
    ("BRL", "real|reais|brazilian real|r$"),
    ("ZAR", "rand"),
    ("SEK", "krona|kronor"),
    ("NOK", "krone|kroner"),
    ("DKK", "danish krone"),
    ("PLN", "zloty"),
    ("HUF", "forint"),
    ("CZK", "koruna"),
    ("MYR", "ringgit"),
    ("IDR", "rupiah"),
    ("VND", "dong"),
    ("BDT", "taka"),
    ("NGN", "naira"),
    ("KES", "shilling"),
    ("PKR", "pakistani rupee|pakistani rupees"),
    ("LKR", "sri lankan rupee"),
    ("NPR", "nepalese rupee"),
];

struct Rates {
    /// Seconds since 1970.
    published: i64,
    /// Units per US dollar.
    rates: Map<f64>,
}

struct Cache {
    rates: Option<Arc<Rates>>,
    fetched: SystemTime,
}

fn cache() -> &'static RwLock<Cache> {
    static CACHE: OnceLock<RwLock<Cache>> = OnceLock::new();
    CACHE.get_or_init(|| {
        let path = data_dir().join("rates.json");
        let fetched = std::fs::metadata(&path).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
        let rates = std::fs::read(&path).ok().and_then(|b| parse(&b));
        RwLock::new(Cache { rates, fetched })
    })
}

fn parse(b: &[u8]) -> Option<Arc<Rates>> {
    let v = data::json(b)?;
    if v.get("result")?.text()? != "success" {
        return None;
    }
    let published = v.get("time_last_update_unix").and_then(|t| t.number()).unwrap_or(0.0) as i64;
    let mut rates = Map::default();
    for (code, r) in v.get("rates")?.table()? {
        rates.insert(code, r.number()?);
    }
    Some(Arc::new(Rates { published, rates }))
}

/// Fetches in the background when the cache is older than six hours.
pub fn refresh_if_stale() {
    static BUSY: AtomicBool = AtomicBool::new(false);
    let stale = {
        let c = cache().read().unwrap();
        c.rates.is_none() || c.fetched.elapsed().is_ok_and(|e| e > MAX_AGE)
    };
    if !stale || BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    platform::spawn("rates", || {
        if let Some(body) = http::get("open.er-api.com", "/v6/latest/USD")
            && let Some(rates) = parse(&body)
        {
            let _ = std::fs::write(data_dir().join("rates.json"), &body);
            *cache().write().unwrap() = Cache { rates: Some(rates), fetched: SystemTime::now() };
            platform::invalidate();
        }
        BUSY.store(false, Ordering::Release);
    });
}

fn code(text: &str, rates: &Rates) -> Option<String> {
    let t = text.trim_matches(['.', '?', ' ']).split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some((c, _)) = NAMES.iter().find(|(_, names)| names.split('|').any(|n| n == t)) {
        return Some(c.to_string());
    }
    let known = |t: &str| t.len() == 3 && rates.rates.get(&t.to_uppercase()).is_some();
    let singular = t.trim_end_matches('s');
    [t.as_str(), singular].into_iter().find(|t| known(t)).map(str::to_uppercase)
}

/// "5k", "2 million", "3万" in front of the currency.
fn multiplier(s: &str) -> (f64, &str) {
    let s = s.trim_start();
    for (word, f) in [("万", 1e4), ("億", 1e8), ("千", 1e3)] {
        if let Some(r) = s.strip_prefix(word) {
            return (f, r);
        }
    }
    let end = s.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(s.len());
    let f = match s[..end].to_ascii_lowercase().as_str() {
        "k" | "thousand" => 1e3,
        "m" | "mil" | "million" => 1e6,
        "b" | "bn" | "billion" => 1e9,
        _ => return (1.0, s),
    };
    (f, &s[end..])
}

/// "$100", "100 usd", "usd 100", "5k yen", or just "usd" (meaning one).
fn amount(s: &str, rates: &Rates) -> Option<(f64, String, bool)> {
    let s = s.trim();
    if let Some((v, rest)) = leading(s) {
        let (f, rest) = multiplier(rest);
        return code(rest, rates).map(|c| (v * f, c, true));
    }
    if let Some(i) = s.find(|c: char| c.is_ascii_digit() || c == '.') {
        let (v, rest) = leading(&s[i..])?;
        let (f, rest) = multiplier(rest);
        // "a$ 5" and also "$5 usd".
        let c = if rest.trim().is_empty() {
            code(&s[..i], rates)
        } else {
            code(&format!("{}{}", s[..i].trim(), rest.trim()), rates).or_else(|| {
                code(&s[..i], rates)?;
                code(rest, rates)
            })
        };
        return c.map(|c| (v * f, c, true));
    }
    code(s, rates).map(|c| (1.0, c, false))
}

fn money(v: f64) -> String {
    let a = v.abs();
    if a >= 1.0 || a == 0.0 { two(v) } else { short(v, decimals(v, 4).min(8)) }
}

pub fn convert(q: &str, cfg: &Convert) -> Option<Reply> {
    let rates = cache().read().unwrap().rates.clone()?;
    convert_with(q, cfg, &rates)
}

fn convert_with(q: &str, cfg: &Convert, rates: &Rates) -> Option<Reply> {
    let q = q.trim_end_matches(['?', ' ']);
    let explicit = splits(q).into_iter().find_map(|(l, r)| {
        let (v, from, _) = amount(l, rates)?;
        let to: Option<Vec<String>> = targets(r).into_iter().map(|t| code(t, rates)).collect();
        Some((v, from, to.filter(|t| !t.is_empty())?))
    });
    let (v, from, to, certain) = match explicit {
        Some((v, f, t)) => (v, f, t, true),
        None => match amount(q, rates) {
            // A lone "try" or "all" is a word, not money.
            Some((_, _, false)) => return None,
            Some((v, from, true)) => {
                let home = cfg.home_currency();
                let others = std::iter::once(&home).chain(&cfg.other_currencies);
                let mut to: Vec<String> = Vec::new();
                for c in others.map(|c| c.to_uppercase()) {
                    if c != from && !to.contains(&c) {
                        to.push(c);
                    }
                }
                (v, from, to, false)
            }
            None => {
                // "27500 yen sar": the target without a connector.
                let (l, r) = q.rsplit_once(' ')?;
                let (v, from, true) = amount(l, rates)? else {
                    return None;
                };
                (v, from, vec![code(r, rates)?], true)
            }
        },
    };
    let base = *rates.rates.get(&from).filter(|r| **r > 0.0)?;
    let published = time::short_date(time::Zone::local().from_utc(rates.published / 60));
    let input = format!("{} {from}", money(v));
    let answers = to
        .iter()
        .filter_map(|c| {
            let rate = rates.rates.get(c)? / base;
            let n = money(v * rate);
            let detail = format!("1 {from} = {} {c}  ·  rates from {published}", money(rate));
            Some(Answer::new(format!("{n} {c}"), detail).copying(n))
        })
        .collect();
    Some(Reply { kind: Kind::Money, input, answers, certain })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(q: &str) -> String {
        let r = [("USD", 1.0), ("SAR", 3.75), ("EUR", 0.8), ("GBP", 0.75), ("JPY", 150.0), ("AUD", 1.5), ("TRY", 40.0)];
        let mut rates = Rates { published: 0, rates: Map::default() };
        r.iter().for_each(|(k, v)| rates.rates.insert(k, *v));
        convert_with(q, &Convert { currency: "sar".into(), ..Default::default() }, &rates)
            .map(|r| r.answers[0].out.clone())
            .unwrap_or_default()
    }

    #[test]
    fn forgiving_input() {
        for q in ["27500 jpy to sar", "27500yen", "27,500 yen sar", "¥27500", "jpy 27500", "27.5k yen", "2.75万円"] {
            assert_eq!(first(q), "687.50 SAR", "{q}");
        }
        assert_eq!(first("100 sar"), "26.67 USD");
        assert_eq!(first("$100 in yen"), "15,000.00 JPY");
        assert_eq!(first("a$15"), "37.50 SAR");
        assert_eq!(first("3*50 usd to eur"), "120.00 EUR");
        assert_eq!(first("usd to sar"), "3.75 SAR");
        assert_eq!(first("100 riyals to dollars"), "26.67 USD");
    }
    #[test]
    fn answer_of_the_server() {
        let r = parse(
            br#"{"result":"success","provider":"x","time_last_update_unix":1766620951,"rates":{"USD":1,"SAR":3.75}}"#,
        )
        .unwrap();
        assert_eq!((r.published, r.rates.get("SAR"), r.rates.get("USD")), (1_766_620_951, Some(&3.75), Some(&1.0)));
        assert!(parse(br#"{"result":"error","rates":{}}"#).is_none());
    }
    #[test]
    fn words_are_not_money() {
        for q in ["try", "usd", "retry", "yen press", "100", "100 cats", "steam to usd"] {
            assert_eq!(first(q), "", "{q}");
        }
    }
}
