//! A small map: a list sorted by key. Everything here holds a few hundred entries at
//! most, where this is as fast as hashing and takes less room, in memory and in code.

#[derive(Clone)]
pub struct Map<V>(Vec<(Box<str>, V)>);

impl<V> Default for Map<V> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<V> Map<V> {
    fn find(&self, key: &str) -> Result<usize, usize> {
        self.0.binary_search_by(|e| (*e.0).cmp(key))
    }
    pub fn get(&self, key: &str) -> Option<&V> {
        self.find(key).ok().map(|n| &self.0[n].1)
    }
    pub fn get_mut(&mut self, key: &str) -> Option<&mut V> {
        self.find(key).ok().map(|n| &mut self.0[n].1)
    }
    pub fn insert(&mut self, key: &str, v: V) {
        match self.find(key) {
            Ok(n) => self.0[n].1 = v,
            Err(n) => self.0.insert(n, (key.into(), v)),
        }
    }
    pub fn remove(&mut self, key: &str) -> Option<V> {
        self.find(key).ok().map(|n| self.0.remove(n).1)
    }
    pub fn retain(&mut self, mut keep: impl FnMut(&str) -> bool) {
        self.0.retain(|e| keep(&e.0));
    }
    pub fn iter(&self) -> impl Iterator<Item = (&str, &V)> {
        self.0.iter().map(|e| (&*e.0, &e.1))
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
}

/// Tells apart what was seen before.
#[derive(Default)]
pub struct Seen(Vec<u64>);

impl Seen {
    /// False when it was there already.
    pub fn insert(&mut self, s: &str) -> bool {
        // FNV-1a. Two of a few hundred strings sharing 64 bits is not going to happen.
        let hash = s.bytes().fold(0xcbf2_9ce4_8422_2325, |h: u64, b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3));
        let new = !self.0.contains(&hash);
        if new {
            self.0.push(hash);
        }
        new
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn map() {
        let mut m = Map::default();
        for (n, k) in ["b", "c", "a", "b"].into_iter().enumerate() {
            m.insert(k, n);
        }
        assert_eq!(m.iter().collect::<Vec<_>>(), [("a", &2), ("b", &3), ("c", &1)]);
        assert_eq!(m.remove("a"), Some(2));
        assert_eq!((m.get("b"), m.get("x"), m.len()), (Some(&3), None, 2));
        m.retain(|k| k == "c");
        assert_eq!(m.len(), 1);
    }
    #[test]
    fn seen() {
        let mut s = Seen::default();
        assert!(s.insert("a") && s.insert("b") && !s.insert("a"));
    }
}
