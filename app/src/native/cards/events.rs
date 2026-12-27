//! Up Next: what is still to come today and on the next days, from one or two calendars whose private address the person gives. After
//! ui/widgets/faces/events.js and .css. The calendars themselves are read in `ics.rs`, on a worker.
use super::{ics::Appointment, kit::*, time::after, when::{self, DAY, MIN}};
use crate::native::desk::Why;
use serde::Serialize;
use vt_draw::{Align, Canvas, Colour, Font, Name, Role, R};

const OLD: i64 = 3 * 3_600_000;
/// So many days are looked through.
pub const AHEAD: i64 = 14;
const UNREAD: &str = "The calendar cannot be read right now.";
/// Minutes between two questions; after a failure sooner: 2, 4, 8 minutes.
const AGAIN: i64 = 15;

/// One answer for all cards with the same address. `found`: from today on, None: none yet.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Calendar { pub name: String, pub found: Option<Vec<Appointment>>, pub day: i64, pub at: i64, pub why: String, pub last: i64, pub fails: u32, pub asking: bool }
impl Calendar {
    /// Is it time to ask? A new day needs the list anew, too.
    pub fn due(&self, ms: i64, day: i64) -> bool {
        let wait = if self.fails > 0 { AGAIN.min(1 << self.fails.min(6)) } else { AGAIN };
        !self.asking && (self.last == 0 || ms < self.last || ms - self.last >= wait * MIN - 1000 || (self.day != day && self.found.is_some() && self.fails == 0))
    }
    /// When it is due next.
    pub fn next(&self) -> i64 { self.last + if self.fails > 0 { AGAIN.min(1 << self.fails.min(6)) } else { AGAIN } * MIN }
    pub fn took(&mut self, ms: i64, day: i64, answer: Result<(String, Vec<Appointment>, i64), String>) {
        self.asking = false;
        match answer {
            Ok((name, found, at)) => (self.name, self.found, self.day, self.at, self.why, self.fails) = (name, Some(found), day, at, String::new(), 0),
            // The address is a secret: a sentence that names one is not shown.
            Err(e) => { let e = e.trim().to_owned(); let low = e.to_lowercase(); self.why = if e.is_empty() || e.len() > 160 || low.contains("://") || low.contains("webcal:") { UNREAD.into() } else { e }; self.fails += 1; }
        }
        self.last = ms;
    }
}
/// The addresses of a card.
pub fn sources(opt: &serde_json::Value) -> Vec<String> {
    let mut all: Vec<String> = ["source", "source2"].iter().filter_map(|k| opt[*k].as_str()).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()).collect();
    all.dedup();
    all
}

// ---------- what is on a day ----------
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Entry { title: String, place: String, when: String, runs: bool, cal: usize, colour: Option<String>, at: (u8, i64) }
impl Entry { fn whole(&self) -> bool { self.at.0 == 0 } }
/// The part of each event that lies on the day `n` days from now, in the order of the card: whole days, then what runs now, then the rest.
fn on_day(lists: &[Vec<Appointment>], now: &when::Now, n: i64, h24: bool) -> Vec<Entry> {
    let (a, b, t) = (when::midnight(&now.t, n), when::midnight(&now.t, n + 1), now.ms);
    let clock = |ms: i64| { let w = when::local(ms); let (t, half) = when::figures(w.h, w.min, h24); (if half.is_empty() { t } else { t.replace(":00", "") }, half) };
    let text = |ms: i64| { let (t, half) = clock(ms); t + half };
    let mut out = vec![];
    for (cal, list) in lists.iter().enumerate() { for e in list {
        let end = e.end.max(e.start + MIN); // one without a length counts as a minute
        if e.start >= b || end <= a { continue; }
        let whole = e.all || (e.start <= a && e.end >= b);
        let runs = n == 0 && !whole && e.start <= t && end > t;
        if n == 0 && !whole && end <= t { continue; }
        let (begins, ends) = (e.start >= a, e.end <= b);
        let when = if whole { "All Day".into() }
            else if runs { if ends && e.end > e.start { format!(" until {}", text(e.end)) } else { String::new() } }
            else if !begins { format!("Until {}", text(e.end)) } else if !ends { format!("From {}", text(e.start)) } else if e.end == e.start { text(e.start) }
            else { let ((from, half), (to, half2)) = (clock(e.start), clock(e.end)); format!("{from}{}\u{2009}–\u{2009}{to}{half2}", if half == half2 { "" } else { half }) };
        out.push(Entry { title: if e.title.is_empty() { "No Title".into() } else { e.title.clone() }, place: e.place.clone(), when, runs, cal, colour: e.colour.clone(), at: (if whole { 0 } else if runs { 1 } else { 2 }, e.start) });
    } }
    out.sort_by_key(|e| e.at);
    out
}
/// Heights: a line of an event and what is around its lines, one of a whole day, the space between, a heading with its space, a foot; the room in a
/// column of the small and medium card (`DAY_ROOM`: under the date), and in the large one.
const LINE: f32 = 12.5;
const PAD: f32 = 3.;
const WHOLE: f32 = 16.;
const GAP: f32 = 5.;
const HEAD: f32 = 19.;
const FOOT: f32 = 18.;
const DAY_ROOM: f32 = 74.;
const COLUMN: f32 = 128.;
const NONE: f32 = 24.;
const BETWEEN: f32 = 8.;
const LARGE: f32 = 310.;
struct Fit { rows: Vec<Entry>, rest: Vec<Entry>, left: f32 }
/// As many as fit into `room`, whole days first, but those do not push out all that has a time. An event leaves out its place before it leaves out
/// itself. `line`: the place stands beside the time.
fn fit(list: &[Entry], room: f32, line: bool) -> Fit {
    let high = |e: &Entry, place: bool| (if e.whole() { WHOLE } else { PAD + LINE * if place { 3. } else { 2. } }) + GAP;
    let (mut left, mut rows, mut rest) = (room + GAP, vec![], vec![]);
    let kept = list.iter().find(|e| !e.whole()).map_or(0., |e| high(e, false));
    left -= kept;
    let mut full = false;
    for whole in [true, false] {
        if !whole { left += kept; full = false; }
        for e in list.iter().filter(|e| e.whole() == whole) {
            let tries: &[bool] = if !e.place.is_empty() && !line { &[true, false] } else { &[false] };
            match tries.iter().find(|p| high(e, **p) <= left).filter(|_| !full) {
                Some(p) => { left -= high(e, *p); rows.push(Entry { place: if line || *p { e.place.clone() } else { String::new() }, ..e.clone() }); }
                None => { full = true; rest.push(e.clone()); }
            }
        }
    }
    rest.sort_by_key(|e| e.at);
    Fit { rows, rest, left: left - GAP }
}

// ---------- the card ----------
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
struct Part { head: String, date: String, more: usize, rows: Vec<Entry> }
/// Everything the card says, as plain data.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
struct View { weekday: String, day: String, more: usize, none: String, later: bool, parts: Vec<Part>, foot: String, empty: bool }
pub struct Events;
impl Events {
    fn calendars<'a>(x: &'a Ctx) -> Vec<&'a Calendar> { sources(&x.item.opt).iter().filter_map(|s| x.d.calendars.get(s)).collect() }
    /// What to tell about answers that failed or are old, and whether any is there.
    fn news(x: &Ctx, all: &[&Calendar]) -> (bool, String) {
        let known = all.iter().any(|c| c.found.is_some());
        let bad: Vec<(usize, &&Calendar)> = all.iter().enumerate().filter(|(_, c)| !c.why.is_empty()).collect();
        if let Some((i, c)) = bad.first() {
            let name = if !c.name.is_empty() { &c.name } else if *i > 0 { "Second Calendar" } else { "First Calendar" };
            let one = if all.len() > 1 && bad.len() == 1 { format!("{name}: {}", c.why) } else { c.why.clone() };
            let room = if known { match x.size() { "s" => 44, "m" => 56, _ => 110 } } else { 90 };
            return (known, [one, c.why.clone()].into_iter().find(|s| s.chars().count() <= room).unwrap_or_else(|| UNREAD.into()));
        }
        let Some(at) = all.iter().filter(|c| c.found.is_some()).map(|c| c.at * 1000).min().filter(|at| x.now.ms - at > OLD) else { return (known, String::new()) };
        let (age, t) = (x.now.ms - at, when::local(at));
        (known, "Updated ".to_owned() + &if age < DAY { when::clock(&t, x.d.settings.clock24) } else if age < 6 * DAY { t.name().into() } else { format!("{} {}", &t.month()[..3], t.d) })
    }
    fn view(x: &Ctx) -> View {
        let h24 = x.d.settings.clock24;
        let mut v = View { weekday: x.now.t.name().to_uppercase(), day: x.now.t.d.to_string(), ..Default::default() };
        if sources(&x.item.opt).is_empty() { v.empty = true; return v; }
        let all = Events::calendars(x);
        let (known, foot) = Events::news(x, &all);
        if !known { v.none = if foot.is_empty() { "Reading the Calendar…".into() } else { foot }; return v; }
        v.foot = foot;
        let every = x.opt("allday").as_bool() != Some(false);
        let lists: Vec<Vec<Appointment>> = all.iter().map(|c| c.found.iter().flatten().filter(|e| every || !e.all).cloned().collect()).collect();
        let today = on_day(&lists, &x.now, 0, h24);
        if today.is_empty() { v.none = "No More Events Today".into(); }
        let under = if v.foot.is_empty() { 0. } else { FOOT };
        if x.size() != "l" {
            let a = fit(&today, DAY_ROOM - under, false);
            v.parts.push(Part { rows: a.rows, ..Default::default() });
            let mut rest = a.rest;
            if x.size() == "m" {
                let b = fit(&rest, COLUMN, false);
                rest = b.rest;
                let some = !b.rows.is_empty();
                if some { v.parts.push(Part { rows: b.rows, ..Default::default() }); }
                // What is free after today belongs to tomorrow.
                if rest.is_empty() && b.left > HEAD + GAP {
                    let next = fit(&on_day(&lists, &x.now, 1, h24), b.left - if some { GAP + BETWEEN } else { 0. } - HEAD, false);
                    if !next.rows.is_empty() { v.parts.push(Part { head: "Tomorrow".into(), rows: next.rows, ..Default::default() }); }
                }
            }
            v.more = rest.len();
            return v;
        }
        let day = |n: i64| {
            let t = when::Wall::of((x.now.t.day() + n) * DAY);
            let date = format!("{} {}", t.month(), t.d);
            match n { 0 => ("Today".into(), format!("{}, {date}", t.name())), 1 => ("Tomorrow".into(), format!("{}, {date}", t.name())), _ => (t.name().to_owned(), date) }
        };
        let mut room = LARGE - under - HEAD;
        let first = fit(&today, room, true);
        let (head, date) = day(0);
        room = if first.rows.is_empty() { room - NONE } else { first.left };
        v.parts.push(Part { head, date, more: first.rest.len(), rows: first.rows });
        for n in 1..AHEAD {
            if room <= 0. { break; }
            let list = on_day(&lists, &x.now, n, h24);
            if list.is_empty() { continue; }
            let f = fit(&list, room - BETWEEN - HEAD, true);
            if f.rows.is_empty() { break; }
            let (head, date) = day(n);
            room = f.left;
            v.parts.push(Part { head, date, more: f.rest.len(), rows: f.rows });
        }
        v.later = today.is_empty() && v.parts.len() < 2;
        v
    }
}

/// The colours of a box: the bar, the ground, the name, the other words.
fn tones(l: &Look, e: &Entry) -> [Colour; 4] {
    if let Some(s) = l.forced { return [s.text, s.canvas, s.text, s.text]; }
    if l.mono { return [WHITE, WHITE.a(0.1), WHITE, WHITE]; }
    let c = e.colour.as_deref().and_then(named).unwrap_or(Colour::hex(if e.cal == 1 { 0xe0660a } else { 0x0a7aff }));
    let (_, chroma, h) = to_oklch(c);
    // Neither lighter nor darker than its words can bear.
    let of = |light: f32, most: f32| oklch(light, chroma.min(most), h);
    if l.dark { [c, c.a(0.24), of(0.9, 0.07), of(0.8, 0.11)] } else { [c, c.a(0.09), of(0.34, 0.1), of(0.46, 0.15)] }
}
/// So much higher becomes a line with small letters in it: each size stands around the base line in its own way, in whole pixels of the screen.
fn more(k: f32) -> f32 {
    let line = LINE * k;
    let around = |size: f32| { let (up, down) = ((size * k * 0.96875).round(), (size * k * 0.241_210_9).round()); let up = up + ((line - up - down) / 2.).floor(); (up, line - up) };
    let (a, b) = (around(11.), around(9.));
    (a.0.max(b.0) + a.1.max(b.1) - line) / k
}
/// Words of several kinds in one line, until there is no room.
fn run(c: &mut Canvas, parts: &[(&str, Font)], x: f32, y: f32, w: f32, k: Colour) {
    let mut left = x;
    for (s, font) in parts {
        let room = x + w - left;
        if room <= 1. || s.is_empty() { continue; }
        // Smaller letters stand on the same line as the others.
        let down = if font.size < 11. { 1. } else { 0. };
        let cut = c.measure(s, font) > room;
        left += t(c, s, *font, left, y + down * 0.5, room, LINE, k);
        if cut { break; }
    }
}
/// How high the box of an event is.
fn tall(e: &Entry, large: bool, k: f32) -> f32 {
    if e.whole() { return WHOLE; }
    let half = ["AM", "PM"].iter().any(|h| e.when.match_indices(h).any(|(i, _)| i > 0 && e.when.as_bytes()[i - 1].is_ascii_digit()));
    PAD + LINE * if !e.place.is_empty() && !large { 3. } else { 2. } + if half { more(k) } else { 0. }
}
fn row(c: &mut Canvas, l: &Look, e: &Entry, large: bool, x: f32, y: f32, w: f32) -> f32 {
    let [bar, ground, dark, middle] = tones(l, e);
    let (name, plain) = (f(11., 600), f(11., 500).tabular());
    if e.whole() {
        let (round, disc) = if e.cal == 1 { (4., 3.) } else { (8., 6.5) };
        c.fill(R::new(x, y, w, WHOLE), round, ground);
        let b = R::new(x + 1.5, y + 1.5, 13., 13.);
        c.fill(b, disc, bar);
        let line = hair(c, 1.5);
        c.stroke(b.inset(3.5), 1.5, line, if l.mono { Colour::hex(0x1c1c1e) } else { WHITE });
        t(c, &e.title, name, x + 18., y, w - 26., WHOLE, dark);
        return WHOLE;
    }
    // Letters behind a figure, "4:30PM", are small and make their line a little higher.
    let mut words: Vec<(&str, Font)> = if e.runs { vec![("Now", f(11., 700))] } else { vec![] };
    let mut rest = e.when.as_str();
    while let Some(i) = ["AM", "PM"].iter().filter_map(|h| rest.find(h)).filter(|i| *i > 0 && rest.as_bytes()[i - 1].is_ascii_digit()).min() {
        words.push((&rest[..i], plain));
        words.push((&rest[i..i + 2], f(9., 500)));
        rest = &rest[i + 2..];
    }
    if !rest.is_empty() { words.push((rest, plain)); }
    let place = !e.place.is_empty();
    let high = tall(e, large, c.scale());
    let b = R::new(x, y, w, high);
    c.fill(b, 3., ground);
    if l.forced.is_some() { c.stroke(b, 3., 1., bar); }
    let side = R::new(x + 2.5, y + 2.5, 2.5, high - 5.);
    if e.cal == 1 {
        // The second calendar is told by its shape too: a bar in two pieces.
        let part = side.h / 2. - 1.5;
        c.fill(R::new(side.x, side.y, 2.5, part), 1., bar);
        c.fill(R::new(side.x, side.bottom() - part, 2.5, part), 1., bar);
    } else { c.fill(side, 1.5, bar); }
    let (left, room) = (x + 8., w - 14.);
    t(c, &e.title, name, left, y + 1.5, room, LINE, dark);
    let mut top = y + 1.5 + LINE;
    if place && !large { t(c, &e.place, plain, left, top, room, LINE, middle); top += LINE; }
    if place && large { words.push((" · ", plain)); words.push((&e.place, plain)); }
    run(c, &words, left, top, room, middle);
    high
}
const EMPTY: [&str; 2] = ["Choose a Calendar", "Click here and paste its address."];
const LATER: &str = "Nothing in the next two weeks.";
impl Card for Events {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), v, large) = (super::board::css(x.size()), Events::view(x), x.size() == "l");
        let all = Events::calendars(x);
        let mut out = vec![say("open", Role::Button, R::new(0., 0., w, h), format!("Up Next. Today is {}. {}", super::time::long_day(&x.now.t), if v.empty { EMPTY[0] } else { "Open Today" }))];
        if v.empty { out.extend(EMPTY.iter().enumerate().map(|(i, t)| words(R::new(18., h / 2. + 4. + 20. * i as f32, w - 36., 17.), *t))); return out; }
        let side = if x.size() == "s" { 128. } else if large { 308. } else { 145. };
        if v.more > 0 { out.push(words(R::new(58., 55.5, side - 40., 14.), format!("{} more", v.more))); }
        let mut y = if large { 18. } else { 72. };
        for (n, p) in v.parts.iter().enumerate() {
            let left = if n > 0 && !large { 181. } else { 18. };
            // The second column begins at the top; under it there may be a heading in the middle.
            if n == 1 && !large { y = 18. } else if n > 0 { y += 13.; }
            if !p.head.is_empty() {
                out.push(say(("head", n), Role::Text, R::new(left, y, side, 14.), if p.date.is_empty() { p.head.clone() } else { format!("{}, {}", p.head, p.date) }));
                if p.more > 0 { out.push(say(("more", n), Role::Text, R::new(226., y, 100., 14.), format!("{} more", p.more))); }
                y += HEAD;
            }
            if p.rows.is_empty() { continue; }
            let (list, top) = (vt_draw::number_of(("part", n)), y);
            let at = out.len();
            for (j, e) in p.rows.iter().enumerate() {
                if j > 0 { y += GAP; }
                let high = tall(e, large, x.scale);
                // Which of two calendars it comes from is only told by its colour.
                let from = all.get(e.cal).filter(|_| all.len() > 1).map(|c| if !c.name.is_empty() { c.name.as_str() } else if e.cal > 0 { "Second Calendar" } else { "First Calendar" });
                let when = format!("{}{}", if e.runs { "Now" } else { "" }, e.when);
                let text = [e.title.as_str(), when.trim(), &e.place, from.unwrap_or("")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
                out.push(say(("event", n, j, &e.title, &e.when), Role::Item, R::new(left, y, side, high), text).press(false).inside(list));
                y += high;
            }
            out.insert(at, Name::new(list, Role::List, R::new(left, top, side, y - top), if p.head.is_empty() { "Today" } else { &p.head }));
        }
        if !v.none.is_empty() { out.push(words(R::new(18., if large { 37. } else { 72. }, side, 14.), &v.none)); }
        if v.later { out.push(words(R::new(18., 53., side, 14.), LATER)); }
        if !v.foot.is_empty() { out.push(words(R::new(18., if large { 312. } else { 132. }, side, 14.), &v.foot)); }
        out
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (w, h) = super::board::css(x.size());
        let all = R::new(0., 0., w, h);
        if x.down(all) { c.fill(all, ROUND, l.fill); }
        let (v, small, plain) = (Events::view(x), f(11., 600), f(11., 500));
        if v.empty {
            let text = EMPTY[1];
            let room = (w - 36.).min(190.);
            let n = c.broken(text, &plain, room, 3).len() as f32;
            let top = 18. + (h - 36. - (30. + 4. + 4. + 17. + 4. + 14. * n)) / 2.;
            c.symbol("calendar", 26., w / 2., top + 15., l.red);
            mid(c, EMPTY[0], f(13., 600), 18., top + 38., w - 36., 17., l.ink);
            even(c, text, plain.line(14.), (w - room) / 2., top + 59., room, l.ink2, Align::Centre);
            return;
        }
        let large = x.size() == "l";
        if large {
            if v.parts.is_empty() { let n = c.broken(&v.none, &plain, 308., 3).len() as f32; c.lines(&v.none, &plain.line(14.), R::new(18., (h - 14. * n) / 2., 308., 60.), l.ink2, Align::Centre, 3); }
            let mut y = 18.;
            for (i, p) in v.parts.iter().enumerate() {
                if i > 0 { y += 13.; }
                let wide = t(c, &p.head, f(11., 700), 18., y, 140., 14., if p.head == "Today" { l.red } else { l.ink });
                t(c, &p.date, plain, 24. + wide, y, 200., 14., l.ink2);
                if p.more > 0 { end(c, &format!("{} more", p.more), plain, 226., y, 100., 14., l.ink2); }
                y += HEAD;
                for (j, e) in p.rows.iter().enumerate() { if j > 0 { y += GAP; } y += row(c, l, e, true, 18., y, 308.); }
                if p.rows.is_empty() { t(c, &v.none, plain, 18., y, 308., 14., l.ink2); y += 14.; if v.later { t(c, LATER, plain, 18., y + 2., 308., 14., l.ink2); y += 16.; } }
            }
            if !v.foot.is_empty() { t(c, &v.foot, plain, 18., 312., 308., 14., l.ink2); }
            return;
        }
        let side = if x.size() == "m" { 145. } else { 128. };
        t(c, &v.weekday, small, 18., 17., side, 14., l.red);
        t(c, &v.day, thin(35.), 17., 28., 80., 36., l.ink);
        if v.more > 0 { end(c, &format!("{} more", v.more), plain, 58., 55.5, side - 40., 14., l.ink2); }
        let mut y = 72.;
        match v.parts.first().filter(|p| !p.rows.is_empty()) {
            Some(p) => for (j, e) in p.rows.iter().enumerate() { if j > 0 { y += GAP; } y += row(c, l, e, false, 18., y, side); },
            None => { c.lines(&v.none, &plain.line(14.), R::new(18., y, side, 74.), l.ink2, Align::Left, 5); }
        }
        if !v.foot.is_empty() { let n = c.broken(&v.foot, &plain, side, 3).len() as f32; c.lines(&v.foot, &plain.line(14.), R::new(18., 146. - 14. * n, side, 60.), l.ink2, Align::Left, 3); }
        let mut y = 18.;
        for (i, p) in v.parts.iter().skip(1).enumerate() {
            if i > 0 { y += 13.; }
            if !p.head.is_empty() { t(c, &p.head.to_uppercase(), f(11., 700), 181., y, side, 14., l.ink2); y += HEAD; }
            for (j, e) in p.rows.iter().enumerate() { if j > 0 { y += GAP; } y += row(c, l, e, false, 181., y, side); }
        }
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&serde_json::to_string(&Events::view(x)).unwrap_or_default()) }
    /// The next minute in which an event begins or ends, a calendar is asked again, or the day ends.
    fn next(&self, x: &Ctx) -> Option<i64> {
        let ms = x.now.ms;
        let all = Events::calendars(x);
        if all.is_empty() { return Some(when::midnight(&x.now.t, 1)); }
        let edges = all.iter().flat_map(|c| c.found.iter().flatten()).flat_map(|e| [e.start, e.end.max(e.start + MIN)]);
        let old = all.iter().filter(|c| c.found.is_some()).map(|c| c.at * 1000 + OLD + MIN);
        let next = edges.chain(old).chain(all.iter().filter(|c| !c.asking).map(|c| c.next())).chain([when::midnight(&x.now.t, 1)]).filter(|t| *t > ms).min()?;
        // Told in full minutes, as the page does it.
        Some(if next % MIN == 0 { next } else { after(next, MIN) })
    }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        let (w, h) = super::board::css(x.size());
        let act = if sources(&x.item.opt).is_empty() { Act::Edit(Why::Options(x.item.id.clone())) } else { Act::Panel("today", "The calendar could not open.") };
        vec![Spot { r: R::new(0., 0., w, h), act }]
    }
}

/// "#1f6feb" or a name of css.
fn named(s: &str) -> Option<Colour> {
    if let Some(h) = s.strip_prefix('#') { return u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6).map(Colour::hex); }
    NAMES.split(' ').find_map(|n| n.split_once(':').filter(|n| n.0 == s)).and_then(|n| u32::from_str_radix(n.1, 16).ok()).map(Colour::hex)
}
const NAMES: &str = "aliceblue:f0f8ff antiquewhite:faebd7 aqua:00ffff aquamarine:7fffd4 azure:f0ffff beige:f5f5dc bisque:ffe4c4 black:000000 blanchedalmond:ffebcd blue:0000ff blueviolet:8a2be2 brown:a52a2a \
burlywood:deb887 cadetblue:5f9ea0 chartreuse:7fff00 chocolate:d2691e coral:ff7f50 cornflowerblue:6495ed cornsilk:fff8dc crimson:dc143c cyan:00ffff darkblue:00008b darkcyan:008b8b darkgoldenrod:b8860b darkgray:a9a9a9 \
darkgreen:006400 darkgrey:a9a9a9 darkkhaki:bdb76b darkmagenta:8b008b darkolivegreen:556b2f darkorange:ff8c00 darkorchid:9932cc darkred:8b0000 darksalmon:e9967a darkseagreen:8fbc8f darkslateblue:483d8b darkslategray:2f4f4f \
darkslategrey:2f4f4f darkturquoise:00ced1 darkviolet:9400d3 deeppink:ff1493 deepskyblue:00bfff dimgray:696969 dimgrey:696969 dodgerblue:1e90ff firebrick:b22222 floralwhite:fffaf0 forestgreen:228b22 fuchsia:ff00ff \
gainsboro:dcdcdc ghostwhite:f8f8ff gold:ffd700 goldenrod:daa520 gray:808080 green:008000 greenyellow:adff2f grey:808080 honeydew:f0fff0 hotpink:ff69b4 indianred:cd5c5c indigo:4b0082 ivory:fffff0 khaki:f0e68c lavender:e6e6fa \
lavenderblush:fff0f5 lawngreen:7cfc00 lemonchiffon:fffacd lightblue:add8e6 lightcoral:f08080 lightcyan:e0ffff lightgoldenrodyellow:fafad2 lightgray:d3d3d3 lightgreen:90ee90 lightgrey:d3d3d3 lightpink:ffb6c1 lightsalmon:ffa07a \
lightseagreen:20b2aa lightskyblue:87cefa lightslategray:778899 lightslategrey:778899 lightsteelblue:b0c4de lightyellow:ffffe0 lime:00ff00 limegreen:32cd32 linen:faf0e6 magenta:ff00ff maroon:800000 mediumaquamarine:66cdaa \
mediumblue:0000cd mediumorchid:ba55d3 mediumpurple:9370db mediumseagreen:3cb371 mediumslateblue:7b68ee mediumspringgreen:00fa9a mediumturquoise:48d1cc mediumvioletred:c71585 midnightblue:191970 mintcream:f5fffa mistyrose:ffe4e1 \
moccasin:ffe4b5 navajowhite:ffdead navy:000080 oldlace:fdf5e6 olive:808000 olivedrab:6b8e23 orange:ffa500 orangered:ff4500 orchid:da70d6 palegoldenrod:eee8aa palegreen:98fb98 paleturquoise:afeeee palevioletred:db7093 \
papayawhip:ffefd5 peachpuff:ffdab9 peru:cd853f pink:ffc0cb plum:dda0dd powderblue:b0e0e6 purple:800080 rebeccapurple:663399 red:ff0000 rosybrown:bc8f8f royalblue:4169e1 saddlebrown:8b4513 salmon:fa8072 sandybrown:f4a460 \
seagreen:2e8b57 seashell:fff5ee sienna:a0522d silver:c0c0c0 skyblue:87ceeb slateblue:6a5acd slategray:708090 slategrey:708090 snow:fffafa springgreen:00ff7f steelblue:4682b4 tan:d2b48c teal:008080 thistle:d8bfd8 tomato:ff6347 \
turquoise:40e0d0 violet:ee82ee wheat:f5deb3 white:ffffff whitesmoke:f5f5f5 yellow:ffff00 yellowgreen:9acd32";

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::when::{Now, Wall};
    fn now(h: u32) -> Now { let t = Wall { y: 2026, m: 12, d: 22, h, ..Default::default() }; Now { ms: when::moment(&t), t } }
    fn at(d: i64, h: f64) -> i64 { when::midnight(&now(0).t, d) + (h * 3_600_000.) as i64 }
    fn event(title: &str, start: i64, end: i64, all: bool) -> Appointment { Appointment { title: title.into(), place: if all { "" } else { "Here" }.into(), start, end, all, colour: None } }
    #[test]
    fn today_in_its_order_and_its_words() {
        let l = vec![vec![event("Late", at(0, 16.), at(0, 16.5), false), event("Runs", at(0, 13.), at(0, 15.), false), event("Over", at(0, 8.), at(0, 9.), false), event("Whole", at(0, 0.), at(1, 0.), true), event("Night", at(0, 22.), at(1, 3.), false), event("Noon", at(0, 11.5), at(0, 13.), false)]];
        let words = |n, h24| on_day(&l, &now(14), n, h24).into_iter().map(|e| (e.title, e.when)).collect::<Vec<_>>();
        let pair = |a: &str, b: &str| (a.to_owned(), b.to_owned());
        assert_eq!(words(0, false), [pair("Whole", "All Day"), pair("Runs", " until 3PM"), pair("Late", "4\u{2009}–\u{2009}4:30PM"), pair("Night", "From 10PM")]);
        assert_eq!(words(1, true), [pair("Night", "Until 03:00")]);
        assert_eq!(on_day(&l, &now(10), 0, false).iter().find(|e| e.title == "Noon").unwrap().when, "11:30AM\u{2009}–\u{2009}1PM");
    }
    #[test]
    fn whole_days_leave_room_for_one_with_a_time() {
        let e = |t: &str, whole| Entry { title: t.into(), place: "There".into(), when: String::new(), runs: false, cal: 0, colour: None, at: (if whole { 0 } else { 2 }, 0) };
        let all = [e("a", true), e("b", true), e("c", true), e("d", true), e("t", false)];
        let f = fit(&all, DAY_ROOM, false);
        assert_eq!((f.rows.iter().map(|e| e.title.as_str()).collect::<Vec<_>>(), f.rest.len()), (vec!["a", "b", "t"], 2));
        assert_eq!(f.rows[2].place, "", "its place goes before it goes itself");
    }
    #[test]
    fn a_calendar_is_asked_every_quarter_of_an_hour_and_sooner_after_a_failure() {
        let mut c = Calendar::default();
        assert!(c.due(5, 1));
        c.took(1000 * MIN, 1, Ok(("Work".into(), vec![], 0)));
        assert_eq!((c.due(1010 * MIN, 1), c.due(1015 * MIN, 1), c.due(1001 * MIN, 2)), (false, true, true));
        c.took(1015 * MIN, 1, Err("No answer from https://secret.example.com/x".into()));
        assert_eq!((c.why.as_str(), c.due(1016 * MIN, 1), c.due(1017 * MIN, 1)), (UNREAD, false, true));
        c.took(1017 * MIN, 1, Err("The calendar did not answer.".into()));
        assert_eq!((c.why.as_str(), c.due(1020 * MIN, 1), c.due(1021 * MIN, 1), c.found.is_some()), ("The calendar did not answer.", false, true, true), "what was known stays");
    }
    #[test]
    fn a_line_with_small_letters_is_a_little_higher() { assert_eq!([1., 1.25, 1.5, 2.].map(|k| (more(k) * k * 100.).round()), [100.; 4], "one pixel of the screen"); }
    #[test]
    fn colours_by_name() { assert_eq!((named("purple"), named("#1f6feb"), named("nothing")), (Some(Colour::hex(0x800080)), Some(Colour::hex(0x1f6feb)), None)); }
}
