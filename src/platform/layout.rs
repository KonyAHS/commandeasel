//! Undoes typing with the wrong keyboard language: "يهسؤخقي" is what the keys of
//! "discord" produce on an Arabic layout. Works for every layout Windows has installed.

use std::sync::RwLock;
use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Enough for two ambiguous spots.
const MAX_READINGS: usize = 4;

/// What each key types on a non-Latin layout, and on the Latin one.
#[derive(Default)]
struct Layout {
    keys: Vec<(String, char)>,
}

static LAYOUTS: RwLock<Vec<Layout>> = RwLock::new(Vec::new());

/// Picks up added or removed keyboard languages.
pub fn refresh() {
    let mut handles = [HKL::default(); 32];
    let n = unsafe { GetKeyboardLayoutList(Some(&mut handles)) }.max(0) as usize;
    let installed: Vec<(HKL, Vec<String>)> = handles[..n].iter().map(|h| (*h, outputs(*h))).collect();
    let (latin, other): (Vec<_>, Vec<_>) = installed.into_iter().partition(|(_, keys)| is_latin(keys));
    // English first: the Latin side of a Japanese or Korean layout moves some symbols.
    let target = latin.iter().find(|(h, _)| h.0 as usize & 0x3ff == 0x09).or(latin.first());
    let layouts = target.map_or(Vec::new(), |(_, target)| {
        other.iter().map(|(_, typed)| Layout::new(typed, target)).collect()
    });
    *LAYOUTS.write().unwrap() = layouts;
}

/// What `text` would have been on the Latin layout, likeliest first. Empty for Latin
/// text. More than one when a character sits on several keys: Arabic "لا" is B, or G and H.
pub fn readings(text: &str) -> Vec<String> {
    if text.is_ascii() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for l in LAYOUTS.read().unwrap().iter() {
        l.read(text, String::new(), &mut out);
    }
    out
}

/// The text of every character key, first plain and then with Shift.
fn outputs(layout: HKL) -> Vec<String> {
    let scans = || (0x02..=0x0d).chain(0x10..=0x1b).chain(0x1e..=0x29).chain(0x2b..=0x35).chain(Some(0x56));
    let mut out = Vec::new();
    for shift in [false, true] {
        let mut state = [0u8; 256];
        state[VK_SHIFT.0 as usize] = if shift { 0x80 } else { 0 };
        for scan in scans() {
            let mut buf = [0u16; 8];
            let n = unsafe {
                let vk = MapVirtualKeyExW(scan, MAPVK_VSC_TO_VK_EX, Some(layout));
                // 4: leave the dead key state of the keyboard alone.
                ToUnicodeEx(vk, scan, &state, &mut buf, 4, Some(layout))
            };
            // Negative for dead keys, which type nothing by themselves.
            out.push(String::from_utf16_lossy(&buf[..n.clamp(0, 8) as usize]));
        }
    }
    out
}

fn is_latin(keys: &[String]) -> bool {
    keys.iter().filter(|k| k.len() == 1 && k.as_bytes()[0].is_ascii_lowercase()).count() >= 20
}

impl Layout {
    fn new(typed: &[String], target: &[String]) -> Self {
        let mut keys: Vec<(String, char)> = typed
            .iter()
            .zip(target)
            .filter_map(|(a, b)| Some((a.clone(), b.chars().next()?)))
            .filter(|(a, _)| !a.is_empty())
            .collect();
        // One key that types two letters is likelier than two keys.
        keys.sort_by_key(|(a, _)| std::cmp::Reverse(a.chars().count()));
        Self { keys }
    }

    fn read(&self, rest: &str, done: String, out: &mut Vec<String>) {
        if out.len() >= MAX_READINGS {
            return;
        }
        let Some(c) = rest.chars().next() else {
            if !out.contains(&done) {
                out.push(done);
            }
            return;
        };
        if c.is_ascii() {
            self.read(&rest[1..], format!("{done}{c}"), out);
        }
        for (typed, meant) in &self.keys {
            // Symbols and digits usually mean themselves, but Shift+D is "]" in Arabic.
            if let Some(rest) = rest.strip_prefix(typed.as_str())
                && (!c.is_ascii() || c.is_ascii_punctuation() && meant.is_alphabetic())
            {
                self.read(rest, format!("{done}{meant}"), out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arabic(text: &str) -> Vec<String> {
        let pairs = [
            "ضq", "صw", "ثe", "قr", "فt", "غy", "عu", "هi", "خo", "حp", "شa", "سs", "يd", "بf", "لg", "اh", "تj",
            "نk", "مl", "ئz", "ءx", "ؤc", "رv", "لاb", "ىn", "ةm", "ز.", "]D", "؟?", ".>",
        ];
        let (typed, target): (Vec<String>, Vec<String>) = pairs
            .iter()
            .map(|p| {
                let at = p.char_indices().last().unwrap().0;
                (p[..at].to_string(), p[at..].to_string())
            })
            .unzip();
        let mut out = Vec::new();
        Layout::new(&typed, &target).read(text, String::new(), &mut out);
        out
    }

    #[test]
    fn undoes_arabic() {
        assert_eq!(arabic("يهسؤخقي"), ["discord"]);
        assert_eq!(arabic("5 ةهى"), ["5 min"]);
        assert_eq!(arabic("حهىل 8.8.8.8"), ["ping 8.8.8.8"]);
        assert_eq!(arabic("]هسؤخقي"), ["]iscord", "Discord"]);
    }
    #[test]
    fn keys_that_look_alike() {
        assert_eq!(arabic("لهفاعلا"), ["github", "githugh"]);
        assert!(arabic("لاقهلافىثسس").contains(&"brightness".to_string()));
    }
    #[test]
    fn leaves_the_rest_alone() {
        assert!(arabic("日本").is_empty());
        assert!(readings("discord").is_empty());
    }
    #[test]
    fn latin_layouts() {
        let keys = |s: &str| s.chars().map(String::from).collect::<Vec<_>>();
        assert!(is_latin(&keys("azertyuiopqsdfghjklmwxcvbn")));
        assert!(!is_latin(&keys("йцукенгшщзхъфывапролджэ")));
    }
}
