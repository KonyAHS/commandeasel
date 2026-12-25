//! "3pm est", "tomorrow 9am pst to riyadh", "time in tokyo".

use super::{Answer, Kind, Reply, splits, targets};
use crate::core::config::Convert;
use crate::platform::time::{DAY, Minutes, Zone, clock, days_from_civil, short_date, utc_now, weekday};

/// Lines of what is typed, the Windows time zone and the name to show.
const ABBREVIATIONS: &str = include_str!("abbreviations.txt");
/// Lines of a city or country and its Windows time zone.
const PLACES: &str = include_str!("places.txt");

#[derive(Clone)]
struct Place {
    label: String,
    zone: Zone,
}

fn windows_zone(short: &str) -> Option<Zone> {
    // The table leaves out the "Standard Time" every Windows zone name carries.
    match short.split_once(" (") {
        Some((a, b)) => Zone::find(&format!("{a} Standard Time ({b}")),
        None => Zone::find(&format!("{short} Standard Time")),
    }
}

/// "+3", "utc-05:30", "gmt+9"
fn offset(q: &str) -> Option<i64> {
    let t = q.replace(' ', "");
    let t = t.strip_prefix("utc").or_else(|| t.strip_prefix("gmt")).unwrap_or(&t);
    let sign = if t.starts_with('+') { 1 } else if t.starts_with('-') { -1 } else { return None };
    let d = &t[1..];
    let (h, m) = match d.split_once(':') {
        Some(p) => p,
        None if d.len() > 2 && d.is_ascii() => d.split_at(d.len() - 2),
        None => (d, "0"),
    };
    let (h, m): (i64, i64) = (h.parse().ok()?, m.parse().ok()?);
    (h <= 14 && m < 60).then_some(sign * (h * 60 + m))
}

/// Best matches first. `exact` refuses anything but full names.
fn resolve(text: &str, home: &Place, exact: bool) -> Vec<Place> {
    let q = text.to_lowercase().replace(['\'', '.', '_'], " ").split_whitespace().collect::<Vec<_>>().join(" ");
    match q.as_str() {
        "" => return Vec::new(),
        "local" | "here" | "home" | "me" | "my time" => return vec![home.clone()],
        "saudi" | "ksa" => return resolve("riyadh", home, true),
        "gmt" => {
            return vec![Place { label: "GMT".into(), zone: Zone::UTC }];
        }
        "utc" | "z" | "zulu" => {
            return vec![Place { label: "UTC".into(), zone: Zone::UTC }];
        }
        _ => {}
    }
    if let Some(o) = offset(&q) {
        let label = format_offset(o);
        return vec![Place { label, zone: Zone::Fixed(o) }];
    }
    let mut out = Vec::new();
    let known = ABBREVIATIONS.lines().find_map(|l| l.strip_prefix(q.as_str())?.strip_prefix('|')?.split_once('|'));
    if let Some((z, label)) = known
        && let Some(zone) = windows_zone(z)
    {
        out.push(Place { label: label.to_string(), zone });
    }
    let mut hits: Vec<_> = PLACES
        .lines()
        .filter_map(|l| {
            let (name, z) = l.split_once('|')?;
            let n = name.to_lowercase();
            let rank = if n == q {
                0
            } else if !exact && q.len() >= 2 && n.starts_with(&q) {
                1
            } else if !exact && q.len() >= 3 && n.contains(&q) {
                2
            } else {
                return None;
            };
            Some((rank, name.len(), name, z))
        })
        .collect();
    hits.sort();
    out.extend(hits.into_iter().filter_map(|(_, _, name, z)| Some(Place { label: name.to_string(), zone: windows_zone(z)? })));
    out
}

fn format_offset(o: i64) -> String {
    format!("UTC{}{:02}:{:02}", if o < 0 { '-' } else { '+' }, o.abs() / 60, o.abs() % 60)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Time {
    Now,
    /// Minutes since midnight, and whether it was written like a time ("15:00", "3pm").
    At(i64, bool),
}

/// Reads a time off the front: "3pmest" -> (15:00, "est").
fn read_time(s: &str) -> Option<(Time, &str)> {
    let s = s.trim();
    let low = s.to_ascii_lowercase();
    for (w, t) in [
        ("now", Time::Now),
        ("noon", Time::At(720, true)),
        ("midday", Time::At(720, true)),
        ("midnight", Time::At(0, true)),
    ] {
        if low.starts_with(w) && !low[w.len()..].starts_with(|c: char| c.is_alphanumeric()) {
            return Some((t, s[w.len()..].trim()));
        }
    }
    let digits = low.bytes().take_while(u8::is_ascii_digit).count();
    if !(1..=2).contains(&digits) {
        return None;
    }
    let mut h: i64 = low[..digits].parse().ok()?;
    let mut at = digits;
    let mut m = 0;
    let mut explicit = false;
    let b = low.as_bytes();
    if b.get(at) == Some(&b':') {
        let mm = low.get(at + 1..at + 3)?;
        m = mm.parse().ok()?;
        if m > 59 || b.get(at + 3).is_some_and(u8::is_ascii_digit) {
            return None;
        }
        at += 3;
        explicit = true;
    }
    let gap = low[at..].len() - low[at..].trim_start().len();
    let tail = &low[at + gap..];
    let half = ["a.m.", "p.m.", "am", "pm", "a", "p"].into_iter().find(|x| {
        tail.strip_prefix(x).is_some_and(|r| x.ends_with('m') || !r.starts_with(|c: char| c.is_alphanumeric()))
    });
    if let Some(x) = half {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + if x.starts_with('p') { 12 } else { 0 };
        at += gap + x.len();
        explicit = true;
    } else if h > 23 || low[at..].starts_with(|c: char| c.is_alphanumeric()) && !explicit {
        return None;
    }
    Some((Time::At(h * 60 + m, explicit), s[at..].trim()))
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Date {
    Relative(i64),
    Weekday { day: u32, next: bool },
    Civil { y: Option<i64>, m: u32, d: u32 },
}

impl Date {
    /// Days since 1970 given today's.
    fn resolve(self, today: i64) -> i64 {
        match self {
            Date::Relative(n) => today + n,
            Date::Weekday { day, next } => {
                let ahead = (day as i64 - weekday(today) as i64).rem_euclid(7);
                today + if next && ahead == 0 { 7 } else { ahead }
            }
            Date::Civil { y, m, d } => {
                let y = y.unwrap_or(crate::platform::time::civil_from_days(today).0);
                let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
                let last = (days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1)) as u32;
                days_from_civil(y, m, d.min(last))
            }
        }
    }
}

fn month(w: &str) -> Option<u32> {
    const FULL: [&str; 12] = [
        "january", "february", "march", "april", "may", "june", "july", "august", "september", "october", "november",
        "december",
    ];
    let w = w.trim_end_matches('.');
    FULL.iter().position(|f| *f == w || w == &f[..3] || (w == "sept" && *f == "september")).map(|i| i as u32 + 1)
}

fn day_name(w: &str) -> Option<u32> {
    const FULL: [&str; 7] = ["sunday", "monday", "tuesday", "wednesday", "thursday", "friday", "saturday"];
    FULL.iter().position(|f| *f == w || w == &f[..3]).or(match w {
        "tues" => Some(2),
        "thur" | "thurs" => Some(4),
        _ => None,
    }).map(|i| i as u32)
}

fn civil(y: Option<i64>, m: u32, d: u32) -> Option<Date> {
    let y = y.map(|y| if y < 100 { 2000 + y } else { y });
    ((1..=12).contains(&m) && (1..=31).contains(&d) && y.is_none_or(|y| (1900..=2200).contains(&y)))
        .then_some(Date::Civil { y, m, d })
}

/// Takes a date out of the words and returns what is left.
fn extract_date(s: &str) -> (Option<Date>, String) {
    let words: Vec<&str> = s.split_whitespace().collect();
    let low: Vec<String> = words.iter().map(|w| w.to_lowercase().trim_matches(',').to_string()).collect();
    let word = |i: usize| low.get(i).map_or("", |s| s.as_str());
    let ordinal = |w: &str| w.trim_end_matches(|c: char| "stndrh".contains(c)).parse::<u32>().ok();
    let year = |i: usize| word(i).parse::<i64>().ok().filter(|_| word(i).len() == 4);
    let is_time = |i: usize| {
        ["am", "pm", "a.m.", "p.m."].contains(&word(i + 1)) || word(i).contains(':') || word(i).ends_with('m')
    };
    for i in 0..words.len() {
        let w = word(i);
        let dashed: Vec<&str> = w.split('-').collect();
        let slashed: Vec<&str> = w.split('/').collect();
        let hit: Option<(Date, usize)> = match w {
            "today" | "tonight" => Some((Date::Relative(0), 1)),
            "tomorrow" | "tmrw" | "tmr" => Some((Date::Relative(1), 1)),
            "yesterday" => Some((Date::Relative(-1), 1)),
            "next" | "this" | "coming" => {
                day_name(word(i + 1)).map(|day| (Date::Weekday { day, next: w == "next" }, 2))
            }
            _ if dashed.len() == 3 && dashed[0].len() == 4 => dashed[0]
                .parse()
                .ok()
                .and_then(|y| civil(Some(y), dashed[1].parse().ok()?, dashed[2].parse().ok()?))
                .map(|d| (d, 1)),
            _ if slashed.len() == 2 || slashed.len() == 3 => (|| {
                let y = slashed.get(2).map(|y| y.parse().ok());
                if y == Some(None) {
                    return None;
                }
                civil(y.flatten(), slashed[1].parse().ok()?, slashed[0].parse().ok()?)
            })()
            .map(|d| (d, 1)),
            _ => day_name(w)
                .map(|day| (Date::Weekday { day, next: false }, 1))
                .or_else(|| {
                    // "5 jan 2027", "5th of january"
                    let d = ordinal(w)?;
                    let of = usize::from(word(i + 1) == "of");
                    let m = month(word(i + 1 + of))?;
                    let y = year(i + 2 + of);
                    Some((civil(y, m, d)?, 2 + of + usize::from(y.is_some())))
                })
                .or_else(|| {
                    // "jan 5 2027"
                    let m = month(w)?;
                    let d = ordinal(word(i + 1)).filter(|_| !is_time(i + 1))?;
                    let y = year(i + 2);
                    Some((civil(y, m, d)?, 2 + usize::from(y.is_some())))
                }),
        };
        if let Some((date, n)) = hit {
            let keep = |(k, w): (usize, &&str)| {
                let gone = (i..i + n).contains(&k) || (k + 1 == i && ["on", "the"].contains(&low[k].as_str()));
                (!gone && !["at", "@"].contains(&low[k].as_str())).then(|| w.to_string())
            };
            let rest: Vec<String> = words.iter().enumerate().filter_map(keep).collect();
            return (Some(date), rest.join(" "));
        }
    }
    (None, s.to_string())
}

/// "time in tokyo", "what time is it in tokyo", "tokyo time"
fn asks_time_in(q: &str) -> Option<(&str, bool)> {
    let low = q.trim_end_matches(['?', ' ']).to_ascii_lowercase();
    let q = &q[..low.len()];
    let mut at = 0;
    for w in ["what's ", "what is ", "what ", "the ", "current "] {
        if low[at..].starts_with(w) {
            at += w.len();
        }
    }
    if let Some(r) = low[at..].strip_prefix("time ") {
        let r = r.strip_prefix("is it ").unwrap_or(r);
        if let Some(z) = r.strip_prefix("in ").or_else(|| r.strip_prefix("at ")) {
            return Some((&q[q.len() - z.len()..], true));
        }
    }
    low.strip_suffix(" time").map(|z| (&q[..z.len()], false))
}

pub fn convert(q: &str, cfg: &Convert) -> Option<Reply> {
    let utc_home = Place { label: "UTC".into(), zone: Zone::UTC };
    let home = resolve(&cfg.time_zone, &utc_home, true)
        .into_iter()
        .next()
        .unwrap_or_else(|| Place { label: "Local time".into(), zone: Zone::local() });
    let now = utc_now();

    if let Some((z, spelled_out)) = asks_time_in(q) {
        let mut places = resolve(z, &home, !spelled_out);
        if !places.is_empty() {
            places.truncate(5);
            let reference = home.zone.from_utc(now);
            let answers = places.iter().map(|p| answer(p, now, reference)).collect();
            let input = if places.len() == 1 { format!("Now in {}", places[0].label) } else { "Now".into() };
            return Some(Reply { kind: Kind::Time, input, answers, certain: true });
        }
    }

    // Try without a target first, then every way to split one off.
    let whole = std::iter::once((q, ""));
    whole.chain(splits(q)).find_map(|(l, r)| meeting(l, r, &home, cfg, now))
}

fn meeting(source: &str, target: &str, home: &Place, cfg: &Convert, now: Minutes) -> Option<Reply> {
    let (date, rest) = extract_date(source);
    if rest.is_empty() {
        return None;
    }
    let (time, zone_text) = match read_time(&rest) {
        Some((t, z)) => (t, z),
        None if date.is_some() => (Time::At(0, false), rest.as_str()),
        None => return None,
    };
    let has_zone = !zone_text.is_empty() || !target.is_empty();
    let written_out = matches!(time, Time::At(_, true));
    if !written_out && !((time == Time::Now || date.is_some()) && has_zone) {
        return None;
    }
    let from =
        if zone_text.is_empty() { home.clone() } else { resolve(zone_text, home, true).into_iter().next()? };

    let here = from.zone.from_utc(now);
    let local = match time {
        Time::Now => here,
        Time::At(min, _) => date.map_or(here.div_euclid(DAY), |d| d.resolve(here.div_euclid(DAY))) * DAY + min,
    };
    let utc = from.zone.to_utc(local);

    let to: Vec<Place> = if target.is_empty() {
        cfg.world_clock
            .iter()
            .filter_map(|n| resolve(n, home, true).into_iter().next())
            .filter(|p| !p.zone.same_as(&from.zone))
            .collect()
    } else {
        let t: Vec<Place> =
            targets(target).into_iter().map(|t| resolve(t, home, true).into_iter().next()).collect::<Option<_>>()?;
        t
    };
    if to.is_empty() {
        return None;
    }
    let mut input = format!("{} {}", clock(local), from.label);
    if date.is_some() {
        input = format!("{} {input}", short_date(local));
    }
    let answers = to.iter().map(|p| answer(p, utc, local)).collect();
    // "friday london" is a guess; a written-out time or target is not.
    let certain = written_out || time == Time::Now || !target.is_empty();
    Some(Reply { kind: Kind::Time, input, answers, certain })
}

fn answer(p: &Place, utc: Minutes, reference: Minutes) -> Answer {
    let t = p.zone.from_utc(utc);
    let shift = match t.div_euclid(DAY) - reference.div_euclid(DAY) {
        0 => String::new(),
        1 => ", next day".into(),
        -1 => ", previous day".into(),
        n => format!(", {n:+} days"),
    };
    let offset = format_offset(t - utc);
    let (time, date) = (clock(t), short_date(t));
    Answer::new(format!("{time}  {}", p.label), format!("{date}{shift}  ·  {offset}  ·  {}", p.zone.name_at(utc)))
        .copying(format!("{time} {date} {} ({offset})", p.label))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_place_exists() {
        assert_eq!((ABBREVIATIONS.lines().count(), PLACES.lines().count()), (65, 188));
        for z in ABBREVIATIONS.lines().chain(PLACES.lines()).map(|l| l.split('|').nth(1).unwrap()) {
            assert!(windows_zone(z).is_some(), "{z}");
        }
    }
    #[test]
    fn times() {
        assert_eq!(read_time("3pmest"), Some((Time::At(900, true), "est")));
        assert_eq!(read_time("12 am"), Some((Time::At(0, true), "")));
        assert_eq!(read_time("15:30 utc"), Some((Time::At(930, true), "utc")));
        assert_eq!(read_time("13pm"), None);
        assert_eq!(read_time("3ds"), None);
    }
    #[test]
    fn dates() {
        let d = |s: &str| extract_date(s);
        assert_eq!(d("tomorrow 3pm est"), (Some(Date::Relative(1)), "3pm est".into()));
        assert_eq!(d("5 jan 2027 at 9am pst").0, Some(Date::Civil { y: Some(2027), m: 1, d: 5 }));
        assert_eq!(d("jan 5 9am pst"), (Some(Date::Civil { y: None, m: 1, d: 5 }), "9am pst".into()));
        assert_eq!(d("on 24/12 9am"), (Some(Date::Civil { y: None, m: 12, d: 24 }), "9am".into()));
        assert_eq!(d("next friday 9am").0, Some(Date::Weekday { day: 5, next: true }));
        assert_eq!(d("3pm est").0, None);
    }
    #[test]
    fn known_conversion() {
        let r = convert("2027-01-05 9am pst to riyadh, tokyo", &Convert::default()).unwrap();
        let clean = |s: &str| s.replace('\u{202f}', " ");
        assert!(clean(&r.answers[0].copy).ends_with("Tue 5 Jan Riyadh (UTC+03:00)"), "{}", r.answers[0].copy);
        assert_eq!(r.answers[1].detail, "Wed 6 Jan, next day  ·  UTC+09:00  ·  Tokyo Standard Time");
    }
}
