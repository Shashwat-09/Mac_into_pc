//! What was made once and may be needed again, up to a limit in bytes. What was not used for the longest time goes first.
use std::collections::HashMap;
use std::hash::Hash;

pub struct Kept<K, V> { map: HashMap<K, (V, usize, u64)>, bytes: usize, limit: usize, turn: u64 }
impl<K: Eq + Hash + Clone, V: Clone> Kept<K, V> {
    pub fn new(limit: usize) -> Self { Kept { map: HashMap::new(), bytes: 0, limit, turn: 0 } }
    pub fn get(&mut self, k: &K) -> Option<V> {
        self.turn += 1;
        let e = self.map.get_mut(k)?;
        e.2 = self.turn;
        Some(e.0.clone())
    }
    /// One thing larger than the whole limit is not kept at all.
    pub fn put(&mut self, k: K, v: V, bytes: usize) {
        if let Some(old) = self.map.remove(&k) { self.bytes -= old.1; }
        if bytes > self.limit { return; }
        // A little more than needed at once, so that a full store does not search with every new thing.
        if self.bytes + bytes > self.limit { self.shrink(self.limit.saturating_sub(bytes).min(self.limit / 4 * 3)); }
        self.turn += 1;
        self.bytes += bytes;
        self.map.insert(k, (v, bytes, self.turn));
    }
    fn shrink(&mut self, to: usize) {
        let mut all: Vec<(u64, K)> = self.map.iter().map(|(k, e)| (e.2, k.clone())).collect();
        all.sort_unstable_by_key(|e| e.0);
        for (_, k) in all {
            if self.bytes <= to { break; }
            if let Some(e) = self.map.remove(&k) { self.bytes -= e.1; }
        }
    }
    pub fn clear(&mut self) { self.map = HashMap::new(); self.bytes = 0; }
    #[cfg(test)]
    pub fn size(&self) -> (usize, usize) { (self.map.len(), self.bytes) }
}

#[cfg(test)]
mod tests {
    use super::Kept;
    #[test]
    fn never_more_than_the_limit_and_the_oldest_goes_first() {
        let mut k = Kept::new(1000);
        for i in 0..10 { k.put(i, i, 100); }
        assert_eq!(k.size(), (10, 1000));
        assert_eq!(k.get(&0), Some(0)); // used again: stays
        k.put(10, 10, 100);
        assert!(k.size().1 <= 1000);
        assert_eq!((k.get(&0), k.get(&1), k.get(&10)), (Some(0), None, Some(10)));
        for i in 0..5000 { k.put(i, i, 1 + i as usize % 300); assert!(k.size().1 <= 1000); }
        k.put(1, 1, 5000);
        assert_eq!(k.get(&1), None);
        k.clear();
        assert_eq!(k.size(), (0, 0));
    }
}
