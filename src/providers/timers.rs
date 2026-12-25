use crate::core::history::now;
use crate::core::item::{Icon, Item, Outcome, Task, Tone, rank};
use crate::core::provider::{Provider, Query, Scope};
use crate::platform::time::{Zone, clock};
use crate::platform::toast::{self, Alarm};
use crate::platform::{self, float};
use std::sync::{Arc, RwLock};

const GLYPH: char = '\u{e916}';
const MAX: f64 = 7.0 * 86_400.0;

#[derive(Default)]
pub struct Timers {
    /// Mirror of what Windows has scheduled.
    running: Arc<RwLock<Vec<Alarm>>>,
}

#[derive(Debug, PartialEq)]
struct Request {
    seconds: i64,
    label: String,
    /// The word "timer" was typed.
    asked: bool,
    /// Every part had an unmistakable time unit.
    clear: bool,
}

/// "5 min", "1h 30m", "90s", "2:30", "timer 10", "set a timer for 5 min pasta"
fn parse(q: &str) -> Option<Request> {
    let low = q.to_lowercase();
    let mut rest = low.as_str();
    let mut asked = false;
    for p in ["set a timer", "set timer", "timer"] {
        if let Some(r) = rest.strip_prefix(p)
            && r.starts_with(' ')
        {
            rest = r.trim_start();
            rest = rest.strip_prefix("for ").unwrap_or(rest).trim_start();
            asked = true;
            break;
        }
    }
    let mut total = 0.0;
    let mut found = false;
    let mut clear = true;
    let head = rest.split_whitespace().next()?;
    if head.contains(':') {
        let parts: Option<Vec<u32>> = head.split(':').map(|p| p.parse().ok()).collect();
        let parts = parts.filter(|p| (2..=3).contains(&p.len()) && p[1..].iter().all(|x| *x < 60))?;
        total = parts.iter().fold(0.0, |t, p| t * 60.0 + *p as f64);
        rest = &rest[head.len()..];
        (found, clear) = (true, false);
    } else {
        loop {
            let r = rest.trim_start();
            let r = r.strip_prefix("and ").unwrap_or(r).trim_start();
            let n = r.bytes().take_while(|b| b.is_ascii_digit() || matches!(b, b'.' | b',')).count();
            let Some(v) = float::parse(&r[..n].replace(',', ".")) else {
                break;
            };
            let after = r[n..].trim_start();
            let end = after.find(|c: char| !c.is_alphabetic()).unwrap_or(after.len());
            let unit = match &after[..end] {
                "h" | "hr" | "hrs" | "hour" | "hours" => 3600.0,
                "m" => {
                    // "5 m" alone is five meters; "1h 30m" is not.
                    clear &= found;
                    60.0
                }
                "min" | "mins" | "minute" | "minutes" => 60.0,
                "s" | "sec" | "secs" | "second" | "seconds" => 1.0,
                _ if asked && !found => {
                    // "timer 10" means minutes.
                    total = v * 60.0;
                    found = true;
                    rest = &r[n..];
                    break;
                }
                _ => break,
            };
            total += v * unit;
            found = true;
            rest = after[end..].strip_prefix('.').unwrap_or(&after[end..]);
        }
    }
    total = total.round();
    if !found || !(1.0..=MAX).contains(&total) {
        return None;
    }
    // Labels keep the user's capitals when lowering did not shift anything.
    let label = if low.len() == q.len() { &q[q.len() - rest.len()..] } else { rest }.trim();
    let label = label.strip_prefix("for ").unwrap_or(label).trim();
    if !asked && (label.starts_with("to ") || label.starts_with(['=', '-', '+', '*', '/'])) {
        return None;
    }
    Some(Request { seconds: total as i64, label: label.chars().take(60).collect(), asked, clear })
}

/// "1 h 30 min"
fn long(s: i64) -> String {
    let parts = [(s / 3600, "h"), (s % 3600 / 60, "min"), (s % 60, "sec")];
    parts.iter().filter(|p| p.0 > 0).map(|p| format!("{} {}", p.0, p.1)).collect::<Vec<_>>().join(" ")
}

/// "4:59", "1:04:59"
fn countdown(s: i64) -> String {
    let s = s.max(0);
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

fn clock_at(unix: i64) -> String {
    clock(Zone::local().from_utc(unix.div_euclid(60)))
}

impl Timers {
    fn sync(running: &RwLock<Vec<Alarm>>) {
        let fresh = toast::scheduled();
        *running.write().unwrap() = fresh;
    }

    fn start(&self, r: &Request) -> Item {
        let name = if r.label.is_empty() { format!("{} timer", long(r.seconds)) } else { r.label.clone() };
        let ends = now() as i64 + r.seconds;
        let title = if r.label.is_empty() {
            format!("Start {} timer", long(r.seconds))
        } else {
            format!("Start {} timer: {}", long(r.seconds), r.label)
        };
        let seconds = r.seconds;
        let running = self.running.clone();
        Item::new("timers:start", title, "Timer", Icon::Glyph(GLYPH, Tone::Orange))
            .subtitle(format!("Rings at {}, even if CommandEasel is closed", clock_at(ends)))
            .hero(if r.label.is_empty() { "Timer".to_string() } else { r.label.clone() }, long(r.seconds))
            .ephemeral()
            .task(Task::inline("Start timer", "start", '\u{e768}', move || {
                let started = now() as i64;
                let alarm = Alarm {
                    tag: format!("ce{started:x}{:x}", seconds),
                    name: name.clone(),
                    seconds,
                    ends: started + seconds,
                };
                let detail = format!("{} · started {}", long(seconds), clock_at(started));
                match toast::schedule(&alarm, &detail) {
                    Ok(()) => {
                        Self::sync(&running);
                        Outcome::Flash(format!("{} rings at {}", alarm.name, clock_at(alarm.ends)))
                    }
                    Err(e) => Outcome::Flash(format!("Could not start the timer: {}", e.message())),
                }
            }))
    }

    fn live(&self, a: &Alarm) -> Item {
        let (tag, running) = (a.tag.clone(), self.running.clone());
        Item::new(
            format!("timers:{}", a.tag),
            format!("{}  {}", countdown(a.ends - now() as i64), a.name),
            "Timer",
            Icon::Glyph(GLYPH, Tone::Orange),
        )
        .subtitle(format!("Rings at {}  ·  {} timer", clock_at(a.ends), long(a.seconds)))
        .ephemeral()
        .task(Task::inline("Cancel timer", "cancel", '\u{e711}', move || {
            let _ = toast::cancel(&tag);
            Self::sync(&running);
            Outcome::Refresh
        }))
    }
}

impl Provider for Timers {
    fn id(&self) -> &'static str {
        "timers"
    }

    fn scope(&self) -> Option<Scope> {
        Some(Scope {
            title: "Timers",
            subtitle: "See and cancel running timers",
            placeholder: "5 min, 1h 30m, 10 min pasta",
            keywords: "timer|countdown|alarm|stopwatch",
            icon: Icon::Glyph(GLYPH, Tone::Orange),
        })
    }

    fn on_summon(&self) {
        let running = self.running.clone();
        platform::spawn("timers", move || {
            let before = running.read().unwrap().len();
            Self::sync(&running);
            if before != running.read().unwrap().len() {
                platform::invalidate();
            }
        });
    }

    fn status(&self) -> Option<String> {
        let t = now() as i64;
        let running = self.running.read().unwrap();
        running.iter().find(|a| a.ends > t).map(|a| format!("{}  {}", countdown(a.ends - t), a.name))
    }

    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        let running = self.running.read().unwrap();
        let t = now() as i64;
        let active = || running.iter().filter(move |a| a.ends > t);
        if let Some(r) = parse(&q.text)
            && !super::convert::units::is_explicit(&q.text)
        {
            let score = match (r.asked || q.scoped, r.clear) {
                (true, _) => rank::CERTAIN + 1000,
                (_, true) => rank::CERTAIN + 200,
                // Below the unit or time zone reading of the same text.
                _ => rank::LIKELY - 20,
            };
            out.push(self.start(&r).score(score));
        }
        if q.is_empty() || q.scoped {
            let n = out.len();
            out.extend(active().map(|a| self.live(a)));
            if q.scoped && n == 0 && out.is_empty() {
                out.push(
                    Item::new("timers:none", "No timers running", "Timer", Icon::Glyph(GLYPH, Tone::Slate))
                        .subtitle("Type a duration such as \"5 min\", \"1h 30m\" or \"10 min pasta\" to start one")
                        .ephemeral(),
                );
            }
        } else if "timers".starts_with(&q.lower) && q.lower.len() >= 3 {
            out.extend(active().map(|a| self.live(a).score(1500)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(q: &str) -> (i64, String) {
        parse(q).map(|r| (r.seconds, r.label)).unwrap_or_default()
    }
    #[test]
    fn durations() {
        assert_eq!(p("5 min"), (300, "".into()));
        assert_eq!(p("1h 30m"), (5400, "".into()));
        assert_eq!(p("1h30m"), (5400, "".into()));
        assert_eq!(p("90s"), (90, "".into()));
        assert_eq!(p("2:30"), (150, "".into()));
        assert_eq!(p("timer 10"), (600, "".into()));
        assert_eq!(p("timer 10 eggs"), (600, "eggs".into()));
        assert_eq!(p("set a timer for 5 min Pasta"), (300, "Pasta".into()));
        assert_eq!(p("10 min for tea"), (600, "tea".into()));
        assert_eq!(p("1.5 hours"), (5400, "".into()));
    }
    #[test]
    fn not_durations() {
        for q in ["5", "5 miles", "min", "timer", "5 min to hours", "100000 hours", "7zip", "s", "2:99"] {
            assert_eq!(p(q).0, 0, "{q}");
        }
    }
    #[test]
    fn ambiguity() {
        assert!(!parse("5m").unwrap().clear);
        assert!(!parse("2:30").unwrap().clear);
        assert!(parse("1h 30m").unwrap().clear);
    }
}
