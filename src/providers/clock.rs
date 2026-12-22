use crate::core::history::now;
use crate::core::item::{Icon, Item, Outcome, Task, Tone};
use crate::core::matcher::{Hay, Needle};
use crate::core::provider::{Provider, Query};
use crate::platform::clipboard;
use crate::platform::time::*;

/// Today's date and time in the shapes people paste around.
pub struct Clock;

fn iso_week(days: i64) -> (i64, i64) {
    // The week belongs to the year its Thursday is in.
    let thursday = days - (weekday(days) as i64 + 6) % 7 + 3;
    let (y, ..) = civil_from_days(thursday);
    (y, (thursday - days_from_civil(y, 1, 1)) / 7 + 1)
}

impl Provider for Clock {
    fn id(&self) -> &'static str {
        "clock"
    }
    fn query(&self, q: &Query, out: &mut Vec<Item>) {
        if q.text.len() < 3 {
            return;
        }
        let unix = now() as i64;
        let t = Zone::local().from_utc(unix.div_euclid(60));
        let days = t.div_euclid(DAY);
        let (y, m, d) = civil_from_days(days);
        let (wy, w) = iso_week(days);
        let rows = [
            ("time", "Current time", "time|time now|current time|clock", clock(t)),
            ("date", "Today", "date|today|day", format!("{} {y}", short_date(t))),
            ("iso", "Date, ISO 8601", "iso date|date iso", format!("{y}-{m:02}-{d:02}")),
            ("week", "Week of the year", "week|week number", format!("Week {w}, {wy}")),
            ("unix", "Unix timestamp", "unix|epoch|timestamp", unix.to_string()),
        ];
        let needle = Needle::new(&q.text);
        for (n, (id, title, keys, value)) in rows.into_iter().enumerate() {
            let hit = keys.split('|').filter_map(|k| needle.score(&Hay::new(k))).max();
            let Some(s) = hit.filter(|s| *s >= 890) else { continue };
            let copy = value.clone();
            out.push(
                Item::new(format!("clock:{id}"), &value, "Time", Icon::Glyph('\u{e823}', Tone::Violet))
                    .subtitle(title)
                    // Exact words win, half-typed ones leave room for apps.
                    .score(if s == 1000 { 1200 } else { s - 80 } - n as i32)
                    .hero(title, value)
                    .ephemeral()
                    .task(Task::inline("Copy", "copy", '\u{e8c8}', move || {
                        clipboard::copy(&copy);
                        Outcome::Hide
                    })),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn weeks() {
        assert_eq!(iso_week(days_from_civil(2026, 12, 22)), (2026, 52));
        assert_eq!(iso_week(days_from_civil(2027, 1, 1)), (2026, 53));
        assert_eq!(iso_week(days_from_civil(2024, 12, 30)), (2025, 1));
    }
}
