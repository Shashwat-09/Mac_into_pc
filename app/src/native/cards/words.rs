//! A few good words, another line every day, or those of the user. They are the picture: as large as they fit, in lines that are about equally long.
use super::{kit::*, soft, when};
use vt_draw::{Align, Canvas, Cut, Font, Name, R};

/// The lines of the days, written for this card. None is longer than `LONG` letters, so that each fits on the small card too.
const LINES: [&str; 84] = [
    "Leave some of the day unplanned.", "The kettle knows when it is time.", "Small lamps count too.", "The chair by the window is free.", "A slow morning is still a morning.", "Cake does not need a birthday.",
    "The clouds are busy, you need not be.", "One good song is enough for now.", "The tree outside is in no hurry.", "Your coat still has sand in it.", "It is fine to begin badly.", "The cat has the right idea.",
    "There is still some honey left.", "The long way home has more trees.", "Let the pan soak.", "Somewhere a bakery is just opening.", "The book will keep your place.", "An old friend would like a letter.",
    "Rain is good for reading.", "The stars are out, even at noon.", "Not every drawer needs sorting.", "Toast is a meal.", "The sea is still there.", "Wear the nice shirt at home.",
    "Some things grow while you sleep.", "The neighbors have lit their lamp.", "A short walk is a whole walk.", "You may change your mind.", "Soup is better the next day.", "The evening comes by itself.",
    "Use the good cups on a Tuesday.", "The birds start without an alarm.", "Everyone was new here once.", "An apple makes a fine lunch.", "The phone is happy in the other room.", "Fresh sheets tonight.",
    "The light is different every day.", "Say it simply.", "Two blankets are better than one.", "The bus will come.", "A little butter helps.", "Someone saved you a seat.",
    "It was a good idea to sit down.", "The moon does not mind being half.", "Leave the last page for tomorrow.", "Your favorite mug is clean.", "The river goes on all night.", "Hum if you feel like it.",
    "Buy the flowers on the way back.", "The dog next door says hello.", "Your hands know how to do this.", "There is room for one more cup.", "It can wait until after tea.", "Some days are for small things.",
    "The shade moves, and so can you.", "A clean table is a small holiday.", "Let someone else choose the film.", "Pears are worth waiting for.", "Open the window for a minute.", "The garden forgives a missed day.",
    "One window, one chair, one hour.", "Ask the little question.", "The crumbs are for the sparrows.", "You need not finish every book.", "Lemon makes most things brighter.", "Nobody is counting.",
    "The old road is the pretty one.", "Even the sea takes a step back.", "Make a little more, and share it.", "It all looks softer after a bath.", "The plants have noticed you.", "Put the map away for a while.",
    "Good bread, and nowhere to be.", "This could be the good part.", "The stairs creak to say hello.", "Write it down, then let it go.", "A nap is a perfectly good answer.", "The first sip is the best one.",
    "Somebody still laughs at your joke.", "The hills will be there on Monday.", "Warm socks, and the rest can follow.", "There is time to look again.", "The night train has its lights on.", "Today can be an ordinary day.",
];
/// Letters in the longest line.
#[cfg(test)]
const LONG: usize = 40;

/// Each day another one: none comes twice before all were there.
fn of_day(day: i64) -> &'static str { LINES[day.rem_euclid(LINES.len() as i64) as usize] }
/// The words of the user, without empty lines and spaces that nobody sees. None: there are none.
fn own(x: &Ctx) -> Option<String> {
    let s = x.word("text").split(['\n', '\r']).map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    (!s.is_empty()).then_some(s)
}
fn said(x: &Ctx) -> String { own(x).unwrap_or_else(|| of_day(x.now.t.day()).into()) }
fn cut(x: &Ctx) -> Cut { match x.word("style") { "italic" => Cut::Italic, "hand" => Cut::Hand, _ => Cut::Serif } }

/// How words fit into a place: the letters, how wide the lines may be, how many there are.
#[derive(Clone, Copy, Debug)]
struct Fit { font: Font, wide: f32, lines: usize, all: bool }
/// The sizes to try, the largest first.
fn sizes(size: &str) -> &'static [f32] {
    match size {
        "l" => &[46., 42., 38., 35., 32., 29., 26., 24., 22., 20., 18., 16., 15., 14., 13., 12., 11.],
        "m" => &[32., 30., 28., 26., 24., 22., 20., 18., 16., 15., 14., 13., 12., 11.],
        _ => &[23., 21., 19., 18., 17., 16., 15., 14., 13., 12., 11.],
    }
}
/// The place for the words, and the room over the small line under them.
fn room(size: &str) -> (f32, f32) { match size { "l" => (272., 236.), "m" => (280., 104.), _ => (132., 110.) } }
/// Signs that reach further up and down than ours (Hindi, Gujarati, Arabic, …) need higher lines.
fn tall(s: &str) -> bool { s.chars().any(|c| matches!(c, '\u{590}'..='\u{1cff}' | '\u{a800}'..='\u{abff}')) }
fn fit(c: &Canvas, s: &str, cut: Cut, size: &str) -> Fit {
    let ((w, h), steps) = (room(size), sizes(size));
    let high = if tall(s) { 1.55 } else if cut == Cut::Hand { 1.5 } else { 1.24 };
    let made = |px: f32| f(px, 400).em(0.).cut(cut).line((px * high).round());
    let most = |q: &Font| ((h / q.line) as usize).max(1);
    // No word may be broken; only one that is endless, and then the letters stay small.
    for whole in [true, false] { for font in steps.iter().filter(|px| whole || **px <= 18.).map(|px| made(*px)) {
        let longest = if whole { s.split_whitespace().map(|p| c.measure(p, &font)).fold(0., f32::max) } else { 0. };
        let n = c.broken(s, &font, w, 99).len();
        if longest > w || n > most(&font) { continue; }
        let (mut lo, mut hi) = (longest.max(w / n as f32 / 2.).min(w), w);
        while hi - lo > 0.5 { let m = (lo + hi) / 2.; if c.broken(s, &font, m, 99).len() <= n { hi = m; } else { lo = m; } }
        return Fit { font, wide: hi, lines: n, all: true };
    } }
    // Too long for this card: as much as there is room for.
    let font = made(11.);
    Fit { font, wide: w, lines: most(&font), all: false }
}

#[derive(Default)]
pub struct Words;
impl Card for Words {
    fn dress(&self, x: &Ctx, l: &mut Look) { soft::dress(x, l, "lilac"); }
    fn names(&self, x: &Ctx) -> Vec<Name> { let (w, h) = super::board::css(x.size()); vec![words(R::new(16., 16., w - 32., h - 32.), said(x).replace('\n', " "))] }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let ((w, h), s) = (super::board::css(x.size()), said(x));
        let fit = fit(c, &s, cut(x), x.size());
        let (gap, rule) = match x.size() { "l" => (27., 28.), "m" => (17., 22.), _ => (15., 18.) };
        let high = fit.font.line * fit.lines as f32;
        // Words and line together stand in the middle.
        let top = (h - high - gap) / 2.;
        c.lines(&s, &fit.font, R::new((w - fit.wide) / 2., top, fit.wide, high), l.ink, Align::Centre, fit.lines);
        // Whole pixels, or it would be thicker on one card than on the next.
        let (thin, y) = (hair(c, 1.5), c.snap(R::new(0., top + high + gap - 1.5, 1., 1.)).y);
        c.fill(R::new((w - rule) / 2., y, rule, thin), thin / 2., l.red);
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(said(x), x.word("style"))) }
    fn next(&self, x: &Ctx) -> Option<i64> { own(x).is_none().then(|| when::midnight(&x.now.t, 1)) }
}

#[cfg(test)]
mod tests {
    use super::{*, when::{number, Now, Wall}};
    use crate::widgets::Item;
    use serde_json::{json, Value};
    use std::collections::HashSet;
    fn with<T>(size: &str, opt: Value, t: Wall, f: impl FnOnce(&Ctx) -> T) -> T {
        let (item, d) = (Item { id: "w".into(), kind: "words".into(), size: size.into(), opt, ..Default::default() }, Data::default());
        f(&Ctx { item: &item, d: &d, now: Now { ms: when::moment(&t), t }, mouse: None, press: None, scale: 1.5 })
    }
    #[test]
    fn enough_lines_and_no_two_the_same() {
        assert!(LINES.len() >= 60);
        assert_eq!(LINES.iter().map(|l| l.to_lowercase()).collect::<HashSet<_>>().len(), LINES.len());
        for l in LINES { assert!(l.chars().count() <= LONG && l.trim() == l && l.ends_with('.') && l.is_ascii(), "{l}: {}", l.len()); }
    }
    #[test]
    fn every_day_of_2027_has_its_line() {
        let from = number(2027, 1, 1);
        for s in ["s", "m", "l"] {
            let mut last = String::new();
            for day in from..from + 365 {
                let (y, m, d) = when::date(day);
                let now = with(s, Value::Null, Wall { y, m, d, h: 7, ..Default::default() }, |x| { assert!(x.item.size == s && Words.next(x) == Some(when::midnight(&x.now.t, 1))); said(x) });
                assert!(!now.is_empty() && now != last, "{y}-{m}-{d}");
                last = now;
            }
        }
        assert_eq!((from..from + LINES.len() as i64).map(of_day).collect::<HashSet<_>>().len(), LINES.len());
        assert!(!of_day(-1).is_empty());
    }
    #[test]
    fn every_line_fits_on_every_card_and_can_be_read() {
        let mut least = vec![];
        vt_draw::render(16., 16., 1.5, |c| for size in ["s", "m", "l"] { for cut in [Cut::Serif, Cut::Italic, Cut::Hand] {
            let (mut low, w) = (99f32, room(size));
            for s in LINES {
                let q = fit(c, s, cut, size);
                assert!(q.all && q.font.line * q.lines as f32 <= w.1, "{size} {cut:?}: {s}");
                for (l, wide) in c.broken(s, &q.font, q.wide, 99) { assert!(wide <= w.0 && !l.ends_with('…'), "{l}"); }
                low = low.min(q.font.size);
            }
            least.push((size, low));
        } });
        assert_eq!(least.len(), 9);
        for (size, px) in least { assert!(px >= if size == "s" { 15. } else { 20. }, "{size}: {px}"); }
    }
    #[test]
    fn the_words_of_the_user_come_first_and_stay() {
        let t = Wall { y: 2026, m: 12, d: 28, h: 10, ..Default::default() };
        with("m", json!({ "text": "  Be   here.\n\n Now. " }), t, |x| { assert_eq!(said(x), "Be here.\nNow."); assert_eq!(Words.next(x), None); assert!(Words.spots(x).is_empty()); assert_eq!(Words.names(x)[0].text, "Be here. Now."); });
        with("m", json!({ "text": " \n " }), t, |x| assert_eq!(said(x), of_day(t.day())));
        with("m", json!({ "text": 5, "style": 7 }), t, |x| assert_eq!((said(x).as_str(), cut(x)), (of_day(t.day()), Cut::Serif)));
        // 200 letters fit, more end with dots, and so does one endless word.
        vt_draw::render(16., 16., 1.5, |c| for size in ["s", "m", "l"] { for cut in [Cut::Serif, Cut::Hand] {
            let q = fit(c, &"many words ".repeat(18), cut, size);
            assert!(q.all || size == "s", "{size} {cut:?} {q:?}");
            for s in ["many words ".repeat(120), "endless".repeat(12), "endless".repeat(300)] {
                let q = fit(c, &s, cut, size);
                assert!(q.all == (s.len() < 100) && q.font.line * q.lines as f32 <= room(size).1, "{size} {q:?}");
                assert_eq!(c.broken(&s, &q.font, q.wide, q.lines).last().is_some_and(|l| l.0.ends_with('…')), !q.all);
            }
        } });
    }
}
