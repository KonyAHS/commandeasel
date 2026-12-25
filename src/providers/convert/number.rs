//! Reading and writing numbers.

use super::calc;
use crate::platform::float;

/// Rounds on the shortest decimal representation (so 2.675 becomes 2.68) and
/// returns plain digits with exactly `dec` decimals.
fn fixed(v: f64, dec: usize) -> String {
    let (mut digits, mut point) = float::digits(v, 15);
    if point < 0 {
        let pad = (-point) as usize;
        digits.splice(0..0, std::iter::repeat_n(0, pad));
        point = 0;
    }
    let keep = point as usize + dec;
    if digits.len() > keep {
        let up = digits[keep] >= 5;
        digits.truncate(keep);
        if up {
            let mut i = keep;
            loop {
                if i == 0 {
                    digits.insert(0, 1);
                    point += 1;
                    break;
                }
                i -= 1;
                if digits[i] == 9 {
                    digits[i] = 0;
                } else {
                    digits[i] += 1;
                    break;
                }
            }
        }
    }
    digits.resize(point as usize + dec, 0);
    let text = |d: &[u8]| d.iter().map(|x| (x + b'0') as char).collect::<String>();
    let whole = text(&digits[..point as usize]);
    let whole = if whole.is_empty() { "0".to_string() } else { whole };
    let zero = digits.iter().all(|d| *d == 0);
    let sign = if v < 0.0 && !zero { "-" } else { "" };
    if dec == 0 { format!("{sign}{whole}") } else { format!("{sign}{whole}.{}", text(&digits[point as usize..])) }
}

fn group(s: &str) -> String {
    let (sign, s) = s.strip_prefix('-').map_or(("", s), |r| ("-", r));
    let (whole, frac) = s.split_once('.').map_or((s, None), |(a, b)| (a, Some(b)));
    let mut out = String::from(sign);
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if let Some(f) = frac {
        out.push('.');
        out.push_str(f);
    }
    out
}

fn trim(s: String) -> String {
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

/// At most `dec` decimals, no trailing zeros.
pub fn short(v: f64, dec: usize) -> String {
    trim(fixed(v, dec))
}
/// Like `short`, with thousands separators.
pub fn grouped(v: f64, dec: usize) -> String {
    group(&trim(fixed(v, dec)))
}
/// Always two decimals, with thousands separators.
pub fn two(v: f64) -> String {
    group(&fixed(v, 2))
}
pub fn scientific(v: f64, dec: usize) -> String {
    let (digits, point) = float::digits(v, dec + 1);
    let mut m = String::from(if v < 0.0 { "-" } else { "" });
    for (n, d) in digits.iter().enumerate() {
        if n == 1 {
            m.push('.');
        }
        m.push((d + b'0') as char);
    }
    format!("{}E{:+}", trim(m), point - 1)
}
/// Decimals needed to show `sig` significant digits.
pub fn decimals(v: f64, sig: i32) -> usize {
    let a = v.abs();
    let mag = if a == 0.0 { 0 } else { a.log10().floor() as i32 };
    (sig - 1 - mag).clamp(0, 15) as usize
}

/// "1,500.25", "5,5", ".5". A comma followed by exactly three digits groups
/// thousands; otherwise it is a decimal comma.
pub fn parse(s: &str) -> Option<f64> {
    let s = s.trim();
    if !s.bytes().any(|b| b.is_ascii_digit())
        || !s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'.' | b',' | b'e' | b'E' | b'-' | b'+'))
    {
        return None;
    }
    let commas = s.matches(',').count();
    let clean = if commas == 0 {
        s.to_string()
    } else {
        let mut parts = s.split('.').next()?.split(',');
        let head = parts.next()?.trim_start_matches('-');
        let grouping = (1..=3).contains(&head.len()) && head != "0" && parts.all(|p| p.len() == 3);
        if grouping {
            s.replace(',', "")
        } else if commas == 1 && !s.contains('.') {
            s.replace(',', ".")
        } else {
            return None;
        }
    };
    float::parse(&clean).filter(|v| v.is_finite())
}

/// Splits a leading amount off `s`: a plain number or a bit of arithmetic
/// ("3*45 usd"). The rest is returned trimmed.
pub fn leading(s: &str) -> Option<(f64, &str)> {
    let s = s.trim_start();
    let b = s.as_bytes();
    let mut end = 0;
    for (i, c) in s.char_indices() {
        let exponent = matches!(c, 'e' | 'E')
            && i > 0
            && b[i - 1].is_ascii_digit()
            && match b.get(i + 1) {
                Some(b'-') => b.get(i + 2).is_some_and(u8::is_ascii_digit),
                Some(d) => d.is_ascii_digit(),
                None => false,
            };
        if exponent || c.is_ascii_digit() || " .,+-*/^()×÷".contains(c) {
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    let (num, rest) = (s[..end].trim(), s[end..].trim());
    if let Some(v) = parse(num) {
        return Some((v, rest));
    }
    // Ranges ("5-7") and dates ("10/12") are not sums, so insist on a clear operator.
    let clear = num.contains(['*', '+', '(', '×', '÷', '^']);
    let v = clear.then(|| calc::evaluate(num)).flatten()?;
    (v >= 0.0).then_some((v, rest))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn writing() {
        assert_eq!(short(2.675, 2), "2.68");
        assert_eq!(short(0.0004, 6), "0.0004");
        assert_eq!(short(9.999, 2), "10");
        assert_eq!(short(-0.001, 2), "0");
        assert_eq!(two(1234567.891), "1,234,567.89");
        assert_eq!(two(0.05), "0.05");
        assert_eq!(grouped(1e6, 2), "1,000,000");
        assert_eq!(scientific(1.5e-7, 4), "1.5E-7");
        assert_eq!(scientific(-2e20, 4), "-2E+20");
        assert_eq!(scientific(0.0, 4), "0E+0");
    }
    #[test]
    fn reading() {
        assert_eq!(parse("1,500"), Some(1500.0));
        assert_eq!(parse("5,5"), Some(5.5));
        assert_eq!(parse("0,125"), Some(0.125));
        assert_eq!(parse("1,234,567.5"), Some(1234567.5));
        assert_eq!(parse("1,2,3"), None);
        assert_eq!(leading("3*45 usd"), Some((135.0, "usd")));
        assert_eq!(leading("5-7 usd"), None);
        assert_eq!(leading("1e3 m"), Some((1000.0, "m")));
        assert_eq!(leading("5 eur"), Some((5.0, "eur")));
        assert_eq!(leading("5eur"), Some((5.0, "eur")));
    }
}
