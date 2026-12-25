//! Fuzzy matching tuned for launching: exact, prefix, word, acronym, substring,
//! one-typo and finally loose subsequence, each in its own score band so a better
//! *kind* of match always beats a longer weak one.

/// Pre-folded text to match against. Build once, match often.
#[derive(Clone, Default, Debug)]
pub struct Hay {
    chars: Vec<char>,
    /// Indices at which a word starts.
    starts: Vec<u16>,
    letters: u64,
}

/// One bit for every character that occurs, to rule out most texts at a glance. Some
/// characters share a bit, so this only ever tells what is missing.
fn letters(chars: &[char]) -> u64 {
    chars.iter().fold(0, |bits, c| bits | 1 << (*c as u32 % 64))
}

fn fold(c: char) -> char {
    match c {
        'A'..='Z' => c.to_ascii_lowercase(),
        _ if c.is_ascii() => c,
        'à'..='å' | 'À'..='Å' => 'a',
        'è'..='ë' | 'È'..='Ë' => 'e',
        'ì'..='ï' | 'Ì'..='Ï' => 'i',
        'ò'..='ö' | 'Ò'..='Ö' | 'ō' | 'Ō' => 'o',
        'ù'..='ü' | 'Ù'..='Ü' | 'ū' | 'Ū' => 'u',
        'ç' | 'Ç' => 'c',
        'ñ' | 'Ñ' => 'n',
        _ => c.to_lowercase().next().unwrap_or(c),
    }
}

impl Hay {
    pub fn new(text: &str) -> Self {
        let mut chars = Vec::with_capacity(text.len());
        let mut starts = Vec::new();
        let mut prev = ' ';
        for c in text.chars() {
            if c.is_alphanumeric()
                && (!prev.is_alphanumeric()
                    || (c.is_uppercase() && prev.is_lowercase())
                    || (c.is_numeric() != prev.is_numeric()))
            {
                starts.push(chars.len() as u16);
            }
            chars.push(fold(c));
            prev = c;
        }
        let letters = letters(&chars);
        Self { chars, starts, letters }
    }

    fn at(&self, i: usize, needle: &[char]) -> bool {
        // Mostly the first character tells already, without a call to compare the rest.
        self.chars.len() >= i + needle.len()
            && needle.first().is_none_or(|c| self.chars[i] == *c)
            && self.chars[i..i + needle.len()] == *needle
    }

    fn find(&self, needle: &[char]) -> Option<usize> {
        if needle.is_empty() || needle.len() > self.chars.len() {
            return None;
        }
        (0..=self.chars.len() - needle.len()).find(|i| self.at(*i, needle))
    }

    fn word(&self, start: usize) -> &[char] {
        let end = self.chars[start..].iter().position(|c| !c.is_alphanumeric()).map_or(self.chars.len(), |n| start + n);
        &self.chars[start..end]
    }
}

pub struct Needle {
    all: Token,
    tokens: Vec<Token>,
}

struct Token {
    chars: Vec<char>,
    letters: u64,
}

impl Token {
    fn new(chars: Vec<char>) -> Self {
        Self { letters: letters(&chars), chars }
    }
}

impl Needle {
    pub fn new(query: &str) -> Self {
        let tokens: Vec<Vec<char>> = query.split_whitespace().map(|t| t.chars().map(fold).collect()).collect();
        Self { all: Token::new(tokens.join(&' ')), tokens: tokens.into_iter().map(Token::new).collect() }
    }

    pub fn is_empty(&self) -> bool {
        self.all.chars.is_empty()
    }

    /// 0..=1000, `None` when it does not match.
    pub fn score(&self, hay: &Hay) -> Option<i32> {
        if self.is_empty() || hay.chars.is_empty() {
            return None;
        }
        if let Some(s) = phrase(&self.all, hay) {
            return Some(s);
        }
        if self.tokens.len() < 2 {
            return None;
        }
        // Every word has to land somewhere, in any order.
        let mut sum = 0;
        for t in &self.tokens {
            sum += phrase(t, hay)?;
        }
        Some((sum / self.tokens.len() as i32 - 60).max(1))
    }

    /// Title first; keywords count a little less, and only on word starts.
    pub fn score_keyed(&self, title: &Hay, keywords: &[Hay]) -> Option<i32> {
        let by_title = self.score(title);
        let by_key = keywords.iter().filter_map(|k| self.score(k)).max().filter(|s| *s >= 440);
        // A complete keyword is as good as a title that starts with the query.
        let by_key = by_key.map(|s| if s == 1000 { 975 } else { s - 90 });
        by_title.max(by_key)
    }

    /// UTF-16 ranges of `text` to emphasise.
    pub fn highlight(&self, text: &str) -> Vec<(u32, u32)> {
        let hay = Hay::new(text);
        let mut wide = Vec::with_capacity(hay.chars.len() + 1);
        let mut n = 0u32;
        for c in text.chars() {
            wide.push(n);
            n += c.len_utf16() as u32;
        }
        wide.push(n);
        let find = |t: &[char]| {
            hay.starts.iter().map(|s| *s as usize).find(|s| hay.at(*s, t)).or_else(|| if t.len() > 1 { hay.find(t) } else { None })
        };
        let mut out = Vec::new();
        let mut add = |t: &[char]| find(t).map(|i| out.push((wide[i], wide[i + t.len()] - wide[i]))).is_some();
        if !add(&self.all.chars) {
            for t in &self.tokens {
                add(&t.chars);
            }
        }
        out
    }
}

/// How much of the text the query covers, scaled to 0..=60.
fn coverage(q: &[char], hay: &Hay) -> i32 {
    (q.len() * 60 / hay.chars.len().max(1)).min(60) as i32
}

fn phrase(q: &Token, hay: &Hay) -> Option<i32> {
    // Every letter the text lacks is a typo, and more than two are never forgiven.
    let missing = (q.letters & !hay.letters).count_ones();
    let q = &q.chars[..];
    if missing > if q.len() >= 5 { 2 } else { 0 } {
        return None;
    }
    if hay.chars == q {
        return Some(1000);
    }
    let cover = coverage(q, hay);
    if hay.at(0, q) {
        let whole_word = !hay.chars[q.len()].is_alphanumeric();
        return Some(900 + cover + if whole_word { 30 } else { 0 });
    }
    for (n, s) in hay.starts.iter().enumerate() {
        let s = *s as usize;
        if hay.at(s, q) {
            let end = s + q.len();
            let whole_word = end == hay.chars.len() || !hay.chars[end].is_alphanumeric();
            return Some(760 + cover + if whole_word { 40 } else { 0 } - (n as i32 * 6).min(40));
        }
    }
    if q.len() >= 2 && q.len() <= hay.starts.len() {
        let hit = hay.starts.iter().zip(q).all(|(s, c)| hay.chars[*s as usize] == *c);
        if hit {
            return Some(if q.len() == hay.starts.len() { 760 } else { 700 });
        }
    }
    if q.len() >= 3 && hay.find(q).is_some() {
        return Some(540 + cover);
    }
    if q.len() >= 5 && q.iter().all(|c| c.is_alphabetic()) {
        for s in &hay.starts {
            let word = hay.word(*s as usize);
            if typo(q, word) {
                return Some(470 + cover);
            }
        }
    }
    subsequence(q, hay)
}

/// One edit apart (two for long words), or one edit away from a prefix of `word`.
fn typo(q: &[char], word: &[char]) -> bool {
    if word.len() + 1 < q.len() || word.len() < 3 {
        return false;
    }
    let budget = if q.len() >= 9 { 2 } else { 1 };
    // Osa distance of q against every prefix of word that could be in budget.
    let w = &word[..word.len().min(q.len() + budget)];
    let mut prev2: Vec<usize> = Vec::new();
    let mut prev: Vec<usize> = (0..=w.len()).collect();
    for i in 1..=q.len() {
        let mut row = vec![i; w.len() + 1];
        for j in 1..=w.len() {
            let cost = usize::from(q[i - 1] != w[j - 1]);
            row[j] = (prev[j] + 1).min(row[j - 1] + 1).min(prev[j - 1] + cost);
            if i > 1 && j > 1 && q[i - 1] == w[j - 2] && q[i - 2] == w[j - 1] {
                row[j] = row[j].min(prev2[j - 2] + 1);
            }
        }
        prev2 = std::mem::replace(&mut prev, row);
    }
    // The first letter is almost never the typo; insisting on it kills noise.
    q[0] == w[0] && prev[1..].iter().min().is_some_and(|d| *d <= budget)
}

fn subsequence(q: &[char], hay: &Hay) -> Option<i32> {
    if q.len() < 3 || q.contains(&' ') {
        return None;
    }
    let mut best = None;
    for s in &hay.starts {
        let s = *s as usize;
        if hay.chars[s] != q[0] {
            continue;
        }
        let (mut i, mut k, mut jumps) = (s + 1, 1, 0);
        let mut last = s;
        while i < hay.chars.len() && k < q.len() {
            if hay.chars[i] == q[k] {
                if i != last + 1 && !hay.starts.contains(&(i as u16)) {
                    jumps += 1;
                }
                last = i;
                k += 1;
            }
            i += 1;
        }
        // At most one jump that does not land on a word start, and stay compact.
        if k == q.len() && jumps <= 1 && last - s <= q.len() * 3 {
            let v = 380 - jumps * 60 - (last - s) as i32;
            best = best.max(Some(v));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    fn s(q: &str, t: &str) -> i32 {
        Needle::new(q).score(&Hay::new(t)).unwrap_or(0)
    }

    #[test]
    fn better_kinds_win() {
        assert!(s("word", "Word") > s("word", "WordPad"));
        assert!(s("word", "WordPad") > s("word", "Microsoft Word"));
        assert!(s("word", "Microsoft Word") > s("word", "Password"));
        assert!(s("vsc", "Visual Studio Code") > s("vsc", "Vistascape"));
    }
    #[test]
    fn typos_and_plurals() {
        assert!(s("bluetoth", "Bluetooth & devices") > 0);
        assert!(s("blutooth", "Bluetooth & devices") > 0);
        assert!(s("displays", "Display") > 0);
        assert!(s("discrod", "Discord") > 0);
        assert!(s("steam", "Stream Deck") < 500);
        assert_eq!(s("qqqq", "Quick quiet"), 0);
    }
    #[test]
    fn words_in_any_order() {
        assert!(s("code studio", "Visual Studio Code") > 0);
        assert_eq!(s("code banana", "Visual Studio Code"), 0);
    }
    #[test]
    fn highlights_utf16() {
        assert_eq!(Needle::new("code").highlight("😀 Code"), vec![(3, 4)]);
    }
}
