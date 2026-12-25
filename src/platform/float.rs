//! Reading and writing fractions with the C runtime that is part of Windows.

use std::ffi::{c_char, c_int, c_void};
use std::sync::OnceLock;

unsafe extern "C" {
    fn _create_locale(category: c_int, name: *const c_char) -> *mut c_void;
    fn _strtod_l(s: *const c_char, end: *mut *mut c_char, locale: *mut c_void) -> f64;
    fn _fcvt_s(to: *mut c_char, size: usize, v: f64, count: c_int, point: *mut c_int, sign: *mut c_int) -> c_int;
    fn _ecvt_s(to: *mut c_char, size: usize, v: f64, count: c_int, point: *mut c_int, sign: *mut c_int) -> c_int;
}

/// "1.5", ".5", "-2e3". `None` unless all of it is a number.
pub fn parse(s: &str) -> Option<f64> {
    if !s.bytes().all(|b| b.is_ascii_digit() || b"+-.eE".contains(&b)) {
        return None;
    }
    // Shell extensions run in this process and may change its locale.
    static PLAIN: OnceLock<usize> = OnceLock::new();
    let plain = *PLAIN.get_or_init(|| unsafe { _create_locale(0, c"C".as_ptr()) } as usize);
    let text: Vec<u8> = s.bytes().chain(Some(0)).collect();
    let mut end = std::ptr::null_mut();
    let v = unsafe { _strtod_l(text.as_ptr() as _, &mut end, plain as _) };
    (!s.is_empty() && end as usize == text.as_ptr() as usize + s.len()).then_some(v)
}

/// The first `count` significant digits of `v` without its sign, rounded, and how many
/// of them come before the decimal point.
pub fn digits(v: f64, count: usize) -> (Vec<u8>, i32) {
    let mut to = [0u8; 40];
    let (mut point, mut sign) = (0, 0);
    let count = count.min(30);
    unsafe { _ecvt_s(to.as_mut_ptr() as _, to.len(), v, count as c_int, &mut point, &mut sign) };
    if v == 0.0 {
        point = 1;
    }
    (to[..count].iter().map(|d| d.saturating_sub(b'0')).collect(), point)
}

/// `v`, which is below a quadrillion, to so many decimals.
pub fn round(v: f64, decimals: usize) -> f64 {
    let mut to = [0u8; 40];
    let (mut point, mut sign) = (0, 0);
    let count = decimals.min(20) as c_int;
    unsafe { _fcvt_s(to.as_mut_ptr() as _, to.len(), v, count, &mut point, &mut sign) };
    let digits = to.split(|d| *d == 0).next().and_then(|d| std::str::from_utf8(d).ok()).unwrap_or_default();
    let sign = if sign != 0 { "-" } else { "" };
    // No digits at all when it rounds to nothing.
    parse(&format!("{sign}0{digits}e{}", point - digits.len() as c_int)).unwrap_or(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many numbers of all sizes.
    fn numbers() -> impl Iterator<Item = f64> {
        let mut x = 1u64;
        (0..200_000).map(move |n| {
            x = x.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            if n % 2 == 0 { f64::from_bits(x) } else { (x >> 40) as f64 / 1000.0 }
        })
    }

    #[test]
    fn reads_like_rust() {
        for v in numbers().filter(|v| v.is_finite()) {
            let s = format!("{v:e}");
            assert_eq!(parse(&s), Some(v), "{s}");
        }
        for s in [
            "1.5", ".5", "5.", "-2e3", "+1", "007", "1e999", "", ".", "-", "e5", "1e", "1-2", "0x10", " 1", "inf",
            "1,5",
        ] {
            assert_eq!(parse(s), s.parse().ok().filter(|_| s != "inf"), "{s}");
        }
    }
    #[test]
    fn rounds_like_rust() {
        for (n, v) in numbers().filter(|v| v.abs() < 1e15).enumerate() {
            let dec = n % 13;
            // Exactly in the middle Rust rounds to even, and this up.
            let exact = format!("{v:.120}");
            let tail = &exact[exact.find('.').unwrap() + 1 + dec..];
            if tail.trim_end_matches('0') != "5" {
                assert_eq!(round(v, dec), format!("{v:.dec$}").parse::<f64>().unwrap(), "{v} {dec}");
            }
        }
        assert_eq!((round(0.0, 3), round(-1.25, 1), round(27e12 + 0.453, 0)), (0.0, -1.3, 27e12));
    }
    #[test]
    fn writes_like_rust() {
        for v in numbers().filter(|v| v.is_finite()).chain([0.0, 9.999_999_999_999_999, 1e15]) {
            // Exactly in the middle Rust rounds to even, and this up.
            if format!("{:.60e}", v.abs())[16..].split('e').next().unwrap().trim_end_matches('0') == "5" {
                continue;
            }
            let (d, point) = digits(v, 15);
            let d: Vec<u8> = d.iter().map(|d| d + b'0').collect();
            let d = std::str::from_utf8(&d).unwrap();
            assert_eq!(format!("{}.{}e{}", &d[..1], &d[1..], point - 1), format!("{:.14e}", v.abs()), "{v}");
        }
    }
}
