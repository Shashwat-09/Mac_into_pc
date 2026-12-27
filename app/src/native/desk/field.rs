//! Writing in the name field: what a text field of the browser does with the keys. Places are bytes of the text.
use super::{model::Edit, words::letters};
use std::ops::Range;

#[derive(Clone, Copy, PartialEq)]
enum Sort { Space, Word, Sign }
fn sort(s: &str) -> Sort { match s.chars().next() { Some(c) if c.is_whitespace() => Sort::Space, Some(c) if c.is_alphanumeric() || c == '_' => Sort::Word, _ => Sort::Sign } }

impl Edit {
    pub fn chosen(&self) -> Range<usize> { self.from.min(self.to)..self.from.max(self.to) }
    fn keep(&mut self, typing: bool) {
        // Letters typed one after the other are one step for Undo.
        if !(typing && self.typing) { self.was.push((self.text.clone(), self.from, self.to)); if self.was.len() > 60 { self.was.remove(0); } }
        self.typing = typing;
        self.undone.clear();
    }
    /// In place of what is chosen.
    pub fn put(&mut self, s: &str) {
        let c = self.chosen();
        if s.is_empty() && c.is_empty() { return; }
        self.keep(s.chars().count() == 1 && c.is_empty());
        self.text.replace_range(c.clone(), s);
        (self.from, self.to) = (c.start + s.len(), c.start + s.len());
    }
    fn next(&self, at: usize, word: bool) -> usize {
        let l = letters(&self.text[at..]);
        if !word { return at + l.first().map_or(0, |s| s.len()); }
        // As on Windows: over this word, and to the beginning of the next.
        let mut i = 0;
        if let Some(first) = l.first().map(|s| sort(s)).filter(|s| *s != Sort::Space) { while i < l.len() && sort(l[i]) == first { i += 1; } }
        while i < l.len() && sort(l[i]) == Sort::Space { i += 1; }
        at + l[..i].iter().map(|s| s.len()).sum::<usize>()
    }
    fn before(&self, at: usize, word: bool) -> usize {
        let l = letters(&self.text[..at]);
        let mut i = l.len();
        if !word { i = i.saturating_sub(1); } else {
            while i > 0 && sort(l[i - 1]) == Sort::Space { i -= 1; }
            if i > 0 { let last = sort(l[i - 1]); while i > 0 && sort(l[i - 1]) == last { i -= 1; } }
        }
        l[..i].iter().map(|s| s.len()).sum()
    }
    pub fn back(&mut self, word: bool) { if self.chosen().is_empty() { self.from = self.before(self.to, word); } self.put_nothing(); }
    pub fn delete(&mut self, word: bool) { if self.chosen().is_empty() { self.from = self.next(self.to, word); } self.put_nothing(); }
    fn put_nothing(&mut self) { if !self.chosen().is_empty() { self.put(""); } }
    /// The caret goes there; `hold`: what lies between is chosen.
    pub fn go(&mut self, to: usize, hold: bool) { self.to = to; if !hold { self.from = to; } self.typing = false; }
    /// One letter or word aside. Something chosen is left at its edge.
    pub fn aside(&mut self, right: bool, word: bool, hold: bool) {
        let c = self.chosen();
        let to = if !hold && !word && !c.is_empty() { if right { c.end } else { c.start } } else if right { self.next(self.to, word) } else { self.before(self.to, word) };
        self.go(to, hold);
    }
    /// To the end of the line, or of all; `lines` as they are drawn.
    pub fn edge(&mut self, end: bool, whole: bool, hold: bool, lines: &[Range<usize>]) {
        let line = lines.iter().rev().find(|l| l.start <= self.to).cloned().unwrap_or(0..self.text.len());
        let visible = line.start + self.text[line.clone()].trim_end_matches(' ').len();
        let to = match (whole, end) { (true, true) => self.text.len(), (true, false) => 0, (false, true) => if line.end == self.text.len() { line.end } else { visible }, (false, false) => line.start };
        self.go(to, hold);
    }
    pub fn all(&mut self) { (self.from, self.to) = (0, self.text.len()); self.typing = false; }
    /// The word at a place, for a double click.
    pub fn word(&mut self, at: usize) {
        let (l, mut from, mut i) = (letters(&self.text), 0, 0);
        while i + 1 < l.len() && from + l[i].len() <= at { from += l[i].len(); i += 1; }
        let Some(this) = l.get(i).map(|s| sort(s)) else { return };
        let (mut a, mut z) = (i, i + 1);
        while a > 0 && sort(l[a - 1]) == this { a -= 1; }
        while z < l.len() && sort(l[z]) == this { z += 1; }
        let bytes = |n: usize| l[..n].iter().map(|s| s.len()).sum::<usize>();
        (self.from, self.to) = (bytes(a), bytes(z));
        self.typing = false;
    }
    pub fn undo(&mut self) { if let Some(t) = self.was.pop() { let now = (std::mem::replace(&mut self.text, t.0), self.from, self.to); (self.from, self.to) = (t.1, t.2); self.undone.push(now); self.typing = false; } }
    pub fn redo(&mut self) { if let Some(t) = self.undone.pop() { let now = (std::mem::replace(&mut self.text, t.0), self.from, self.to); (self.from, self.to) = (t.1, t.2); self.was.push(now); self.typing = false; } }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn e(s: &str, from: usize, to: usize) -> Edit { Edit { text: s.into(), before: s.into(), from, to, ..Edit::default() } }
    #[test]
    fn typing_replaces_what_is_chosen_and_undo_brings_it_back() {
        let mut f = e("To do.txt", 0, 5);
        for c in ["D", "o", "n", "e"] { f.put(c); }
        assert_eq!((f.text.as_str(), f.to), ("Done.txt", 4));
        f.undo(); assert_eq!((f.text.as_str(), f.chosen()), ("D.txt", 1..1), "what was typed after the first letter");
        f.undo(); assert_eq!((f.text.as_str(), f.chosen()), ("To do.txt", 0..5));
        f.redo(); f.redo(); assert_eq!(f.text, "Done.txt"); f.redo(); assert_eq!(f.text, "Done.txt");
        f.all(); f.put("x"); f.back(false); f.back(false); assert_eq!((f.text.as_str(), f.to), ("", 0));
    }
    #[test]
    fn the_caret_goes_by_letters_and_words() {
        let mut f = e("e\u{301}a b-c", 0, 0);
        f.aside(true, false, false); assert_eq!(f.to, 3, "a letter and its accent are one");
        f.aside(false, false, false); assert_eq!(f.to, 0); f.aside(false, false, false); assert_eq!(f.to, 0);
        let mut f = e("Site plan, v2.dwg", 0, 0);
        let mut at = vec![]; for _ in 0..7 { f.aside(true, true, false); at.push(f.to); }
        assert_eq!(at, [5, 9, 11, 13, 14, 17, 17]);
        f.aside(false, true, true); assert_eq!((f.chosen(), &f.text[f.chosen()]), (14..17, "dwg"));
        f.aside(false, false, false); assert_eq!(f.chosen(), 14..14, "to the edge of what was chosen");
        f.back(true); assert_eq!(f.text, "Site plan, v2dwg"); f.delete(true); assert_eq!(f.text, "Site plan, v2");
        f.word(6); assert_eq!(&f.text[f.chosen()], "plan");
    }
    #[test]
    fn home_and_end_are_those_of_the_line() {
        let (mut f, lines) = (e("one two three", 6, 6), [0..8, 8..13]);
        f.edge(true, false, false, &lines); assert_eq!(f.to, 7, "before the space at the end");
        f.edge(false, false, true, &lines); assert_eq!(f.chosen(), 0..7);
        f.edge(true, true, false, &lines); assert_eq!(f.to, 13); f.edge(false, false, false, &lines); assert_eq!(f.to, 8); f.edge(false, true, false, &lines); assert_eq!(f.to, 0);
    }
}
