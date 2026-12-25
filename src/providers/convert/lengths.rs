//! Heights and other feet-and-inches business, which plain unit factors do badly.

use super::number::{leading, short};
use super::{Answer, Kind, Reply, splits};

const CM_PER_INCH: f64 = 2.54;

#[derive(Clone, Copy, PartialEq)]
enum Target {
    FeetInches,
    Inches,
    Cm,
    M,
}

fn metric(u: &str) -> Option<f64> {
    Some(match u {
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => 0.1,
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => 1.0,
        "m" | "meter" | "meters" | "metre" | "metres" => 100.0,
        _ => return None,
    })
}

fn is_inch(u: &str) -> bool {
    matches!(u, "\"" | "”" | "″" | "''" | "in" | "in." | "inch" | "inches")
}

fn target(t: &str) -> Option<Target> {
    let t = t.trim().to_lowercase();
    Some(match t.as_str() {
        "in" | "inch" | "inches" => Target::Inches,
        "metric" | "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => Target::Cm,
        "m" | "meter" | "meters" | "metre" | "metres" => Target::M,
        "imperial" | "foot" => Target::FeetInches,
        _ => {
            let rest = t.strip_prefix("feet").or_else(|| t.strip_prefix("ft"))?.trim_start();
            let rest = rest.strip_prefix("and").unwrap_or(rest).trim_start();
            if !matches!(rest, "" | "in" | "inch" | "inches") {
                return None;
            }
            Target::FeetInches
        }
    })
}

enum Length {
    Metric { cm: f64, text: String },
    Feet { ft: f64, inch: f64 },
    Inches(f64),
}

fn read(s: &str) -> Option<Length> {
    let (n, rest) = leading(s)?;
    let rest = rest.to_lowercase();
    if n < 0.0 {
        return None;
    }
    if let Some(f) = metric(&rest) {
        return Some(Length::Metric { cm: n * f, text: format!("{} {rest}", short(n, 2)) });
    }
    if is_inch(&rest) {
        return Some(Length::Inches(n));
    }
    let after = ["feet", "foot", "ft.", "ft", "'", "’", "′"].iter().find_map(|m| rest.strip_prefix(m))?.trim();
    if after.is_empty() {
        return Some(Length::Feet { ft: n, inch: 0.0 });
    }
    let (inch, mark) = leading(after)?;
    (inch >= 0.0 && (mark.is_empty() || is_inch(mark))).then_some(Length::Feet { ft: n, inch })
}

pub fn convert(q: &str) -> Option<Reply> {
    if !q.starts_with(|c: char| c.is_ascii_digit() || c == '(' || c == '.') {
        return None;
    }
    let (length, want) = match read(q) {
        Some(l) => (l, None),
        None => splits(q).into_iter().find_map(|(l, r)| Some((read(l)?, Some(target(r)?))))?,
    };
    let mut answers = Vec::new();
    let input = match length {
        Length::Metric { cm, text } => {
            // Metric to metric is ordinary unit work.
            if matches!(want, Some(Target::Cm | Target::M)) {
                return None;
            }
            if want == Some(Target::Inches) {
                inches(&mut answers, cm, &text);
                feet_inches(&mut answers, cm, &text);
            } else {
                feet_inches(&mut answers, cm, &text);
                inches(&mut answers, cm, &text);
                answers.push(Answer::new(
                    format!("{} ft", short(cm / CM_PER_INCH / 12.0, 2)),
                    format!("{text} in decimal feet"),
                ));
            }
            text
        }
        Length::Feet { ft, inch } => {
            let cm = (ft * 12.0 + inch) * CM_PER_INCH;
            let src =
                if inch > 0.0 { format!("{} ft {} in", short(ft, 2), short(inch, 2)) } else { format!("{} ft", short(ft, 2)) };
            if want == Some(Target::Inches) {
                inches(&mut answers, cm, &src);
            }
            to_metric(&mut answers, cm, &src, want);
            if inch >= 12.0 || ft.fract() != 0.0 {
                feet_inches(&mut answers, cm, &src);
            }
            if want != Some(Target::Inches) {
                inches(&mut answers, cm, &src);
            }
            src
        }
        Length::Inches(n) => {
            let cm = n * CM_PER_INCH;
            let src = format!("{} in", short(n, 2));
            // Home units first, unless feet were asked for.
            if want == Some(Target::FeetInches) {
                feet_inches(&mut answers, cm, &src);
                to_metric(&mut answers, cm, &src, want);
            } else {
                to_metric(&mut answers, cm, &src, want);
                feet_inches(&mut answers, cm, &src);
            }
            src
        }
    };
    Some(Reply { kind: Kind::Length, input, answers, certain: want.is_some() })
}

fn feet_inches(out: &mut Vec<Answer>, cm: f64, src: &str) {
    let total = cm / CM_PER_INCH;
    let tenth = (total * 10.0).round() / 10.0;
    let feet = (tenth / 12.0).floor();
    let text = format!("{} ft {} in", short(feet, 0), short(tenth - feet * 12.0, 1));
    let whole = total.round() as i64;
    let marks = format!("{}′ {}″", whole / 12, whole % 12);
    out.push(Answer::new(text, format!("{src} = {marks}  ·  ≈ {}", eighths(total))));
}

fn eighths(total: f64) -> String {
    let n = (total * 8.0).round() as i64;
    let (feet, inch, mut num, mut den) = (n / 96, n % 96 / 8, n % 8, 8);
    if num == 0 {
        return format!("{feet} ft {inch} in");
    }
    while num % 2 == 0 {
        num /= 2;
        den /= 2;
    }
    format!("{feet} ft {inch} {num}/{den} in")
}

fn inches(out: &mut Vec<Answer>, cm: f64, src: &str) {
    out.push(Answer::new(format!("{} in", short(cm / CM_PER_INCH, 2)), format!("{src} in inches")));
}

fn to_metric(out: &mut Vec<Answer>, cm: f64, src: &str, want: Option<Target>) {
    let c = format!("{} cm", short(cm, 1));
    let m = format!("{} m", short(cm / 100.0, 3));
    if want == Some(Target::M) {
        out.push(Answer::new(m, format!("{src} = {c}")));
        out.push(Answer::new(c, format!("{src} in centimeters")));
    } else {
        out.push(Answer::new(c, format!("{src} = {m}")));
        out.push(Answer::new(m, format!("{src} in meters")));
    }
}
