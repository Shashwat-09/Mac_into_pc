//! How well a name matches the typed text.
//! Steps of 100 between match qualities. Apps are lifted one step, because "chrome" should open Google Chrome
//! and not Chrome.png; all other bonuses together stay under 100, so there quality always wins.

pub const EXACT: f32 = 600.0;
/// "budget" for budget.xlsx: above every prefix match with all its bonuses, and still below an app that
/// matches one step lower, so "chrome" stays Google Chrome and not Chrome.png.
pub const EXACT_BUT_EXTENSION: f32 = 520.0;
pub const PREFIX: f32 = 500.0;
pub const WORD_START: f32 = 400.0;
pub const INITIALS: f32 = 300.0;
pub const INSIDE: f32 = 200.0;
pub const ALL_WORDS: f32 = 100.0;

/// Added per kind. One step plus more than the bonuses a file or a settings page can collect.
pub const APP_BONUS: f32 = 140.0;
pub const SETTING_BONUS: f32 = 30.0;

/// Words looked for one by one ("all words in any order"); more add little and cost time.
const MAX_WORDS: usize = 8;
/// Longer text is not searched for in names at all.
pub const MAX_QUERY: usize = 200;

/// The typed text, lowercase, single spaces.
pub struct Needle {
    pub text: String,
    pub words: Vec<String>,
    /// First byte when the text could be initials ("vsc").
    initial: Option<u8>,
}

impl Needle {
    pub fn new(q: &str) -> Needle {
        let typed: Vec<String> = q.to_lowercase().split_whitespace().take(MAX_WORDS * 8).map(String::from).collect();
        let text = typed.join(" ");
        let mut unique: Vec<String> = Vec::new();
        for word in typed {
            if !unique.contains(&word) {
                unique.push(word);
            }
        }
        // A word inside another typed word adds nothing ("a" in "apple"); the rest is capped.
        let words = unique.iter().filter(|w| !unique.iter().any(|o| o != *w && o.contains(w.as_str()))).take(MAX_WORDS).cloned().collect();
        let initial = (text.len() >= 2 && text.bytes().all(|b| b.is_ascii_alphanumeric())).then(|| text.as_bytes()[0]);
        Needle { text, words, initial }
    }

    /// Match quality of an already lowercase name, 0.0 for no match.
    pub fn quality(&self, name: &str) -> f32 {
        let q = self.text.as_str();
        if q.is_empty() {
            return 0.0;
        }
        // A name shorter than the text cannot contain it, and that test is far cheaper than a search.
        if name.len() >= q.len() && name.contains(q) {
            return if let Some(rest) = name.strip_prefix(q) {
                // "budget" is the exact name of budget.xlsx.
                if rest.is_empty() {
                    EXACT
                } else if is_extension(rest) {
                    EXACT_BUT_EXTENSION
                } else {
                    PREFIX
                }
            } else if name.match_indices(q).any(|(at, _)| starts_word(name, at)) {
                WORD_START
            } else {
                INSIDE
            };
        }
        if let Some(first) = self.initial {
            if name.bytes().find(u8::is_ascii_alphanumeric) == Some(first) && has_initials(name, q) {
                return INITIALS;
            }
        }
        if self.text.contains(' ') && self.words.iter().all(|w| name.contains(w.as_str())) {
            return ALL_WORDS;
        }
        0.0
    }

    /// 0..=1: how much of the name was typed.
    pub fn closeness(&self, name: &str) -> f32 {
        (self.text.len() as f32 / name.len().max(1) as f32).min(1.0)
    }
}

fn is_extension(rest: &str) -> bool {
    rest.strip_prefix('.').is_some_and(|e| (1..=10).contains(&e.len()) && e.chars().all(char::is_alphanumeric))
}

fn starts_word(name: &str, at: usize) -> bool {
    !name[..at].chars().next_back().is_some_and(char::is_alphanumeric)
}

/// "vsc" and "vs" both fit "visual studio code".
fn has_initials(name: &str, q: &str) -> bool {
    let mut want = q.chars();
    let mut next = want.next();
    let mut in_word = false;
    for c in name.chars() {
        let word = c.is_alphanumeric();
        if word && !in_word {
            if next != Some(c) {
                return next.is_none();
            }
            next = want.next();
        }
        in_word = word;
    }
    next.is_none()
}

/// Keeps the `max` best (score, item) pairs, best first; earlier items win a draw.
pub struct Best<T> {
    max: usize,
    pub items: Vec<(f32, T)>,
}

impl<T> Best<T> {
    pub fn new(max: usize) -> Self {
        Best { max, items: Vec::with_capacity(max + 1) }
    }
    pub fn add(&mut self, score: f32, item: T) {
        if self.items.len() == self.max && self.items.last().is_none_or(|(s, _)| *s >= score) {
            return;
        }
        let at = self.items.partition_point(|(s, _)| *s >= score);
        self.items.insert(at, (score, item));
        self.items.truncate(self.max);
    }
}
