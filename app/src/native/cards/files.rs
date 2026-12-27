//! Files, Photos and Shortcuts, after ui/widgets/faces/files.js, photos.js, shortcuts.js and their css.
use super::{kit::*, live::cover, time::after, when::{self, Wall, MIN}};
use crate::native::desk::Why;
use std::{cell::RefCell, collections::{HashMap, HashSet}};
use vt_draw::{Align, Canvas, Colour, Font, Name, Role, R};

// ---------- names ----------
/// A name as one line, without the signs that would turn its letters around: they can hide what a file really is.
pub fn plain(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}' => {}
            '\t' | '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => if !out.ends_with('\u{1}') { out.push('\u{1}'); },
            c => out.push(c),
        }
    }
    out.replace('\u{1}', " ")
}
/// The largest n for which fits(n) holds; fits(0) is taken for granted.
fn most(hi: usize, fits: impl Fn(usize) -> bool) -> usize { let (mut lo, mut hi) = (0, hi); while lo < hi { let m = (lo + hi).div_ceil(2); if fits(m) { lo = m } else { hi = m - 1 } } lo }
/// Where the ending begins (".pdf"), or the end of a name without one.
fn ending(a: &[char]) -> usize {
    let Some(dot) = a.iter().rposition(|c| *c == '.') else { return a.len() };
    let e = &a[dot..];
    if dot < 1 || e.len() < 2 || e.len() > 10 || !e.iter().all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-')) { a.len() } else { dot }
}
pub fn cut_middle(name: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> String {
    if measure(name) <= width { return name.into(); }
    let a: Vec<char> = name.chars().collect();
    let end = a.len() - ending(&a);
    let make = |n: usize| {
        let tail = (n / 2).max(end.min(n.saturating_sub(1)));
        let (x, y): (String, String) = (a[..n - tail].iter().collect(), a[a.len() - tail..].iter().collect());
        format!("{}…{}", x.trim_end(), y.trim_start())
    };
    make(most(a.len().saturating_sub(1), |n| measure(&make(n)) <= width))
}
/// Two lines at most; the second is cut in its middle.
pub fn name_lines(name: &str, width: f32, measure: &dyn Fn(&str) -> f32) -> Vec<String> {
    if measure(name) <= width { return vec![name.into()]; }
    let a: Vec<char> = name.chars().collect();
    let text = |s: &[char]| s.iter().collect::<String>();
    let n = most(a.len(), |k| measure(text(&a[..k]).trim_end()) <= width).max(1);
    let mut at = n;
    if a.get(n) != Some(&' ') { if let Some(i) = (1..=n).rev().find(|i| matches!(a[i - 1], ' ' | '-')) { at = i; } }
    at = at.min(ending(&a));
    vec![text(&a[..at]).trim_end().into(), cut_middle(text(&a[at..]).trim_start(), width, measure)]
}
fn tail(path: &str) -> String { let p = path.trim_end_matches('\\'); p.rsplit('\\').next().filter(|n| !n.is_empty()).unwrap_or(path).to_owned() }
fn parent(path: &str) -> &str { let p = path.trim_end_matches('\\'); match p.rfind('\\') { None => "", Some(2) => &p[..3], Some(i) => &p[..i] } }
/// "10:42 AM", "Yesterday", "12 December", "12 December 2025"
fn when_words(seconds: u64, now: &Wall, h24: bool) -> String {
    if seconds == 0 { return String::new(); }
    let t = when::local(seconds as i64 * 1000);
    match now.day() - t.day() { 0 => when::clock(&t, h24), 1 => "Yesterday".into(), _ => format!("{} {}{}", t.d, t.month(), if t.y == now.y { String::new() } else { format!(" {}", t.y) }) }
}

// ---------- Files ----------
pub const RECENTS: &str = "mac_into_pc:recents";
/// Asked again after so long.
pub const EVERY: i64 = 5 * MIN - 5000;
pub struct Files;
/// Whichever is later: what was copied into a folder just now may have been changed years ago.
fn stamp(e: &File) -> u64 { e.modified.max(e.created) }
fn seen(e: &File) -> bool { matches!(e.kind.as_str(), "image" | "video") && !e.online }
/// A sheet with a folded corner and the ending on it, for a file without a picture.
fn sheet(c: &mut Canvas, l: &Look, path: &str, r: R) {
    let grey = |v: u32| l.g(Colour::hex(v));
    c.svg_gradient("M17 3h20l13 13v41a4 4 0 0 1-4 4H17a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4z", 64., 64., r, (0., 3.), (0., 61.), &[(0., WHITE), (1., grey(0xe9eaee))]);
    c.svg_line("M17 3h20l13 13v41a4 4 0 0 1-4 4H17a4 4 0 0 1-4-4V7a4 4 0 0 1 4-4z", 64., 64., r, 1., BLACK.a(0.16));
    c.svg("M37 3l13 13h-9a4 4 0 0 1-4-4z", 64., 64., r, grey(0xc9ccd4));
    c.svg_line("M20 24h23M20 30.5h23M20 37h14", 64., 64., r, 2.4, grey(0xb9bdc7));
    let end = path.rsplit_once('.').map(|p| p.1).filter(|e| (1..=5).contains(&e.len()) && e.bytes().all(|b| b.is_ascii_alphanumeric())).unwrap_or_default();
    let k = r.w / 64.;
    mid(c, &end.to_uppercase(), f(if end.len() > 4 { 9. } else { 11. } * k, 700), r.x + 4. * k, r.y + 44. * k, 55. * k, 14. * k, grey(match end.to_lowercase().as_str() { "pdf" => 0xc2272d, "docx" => 0x2b5fb4, "xlsx" => 0x1b7a43, "pptx" => 0xc04a20, "dwg" => 0x9c2f6b, "mp3" => 0xb8336a, "zip" => 0x6b6f7a, _ => 0x5a5e69 }));
}
impl Files {
    fn path(x: &Ctx) -> String { let p = x.word("folder"); if p.is_empty() { RECENTS.into() } else { p.into() } }
    fn list<'a>(x: &'a Ctx) -> &'a [File] { let n = if x.size() == "l" { 7 } else { 4 }; x.d.files.get(&Files::path(x)).and_then(|r| r.as_ref().ok()).map_or(&[], |(_, l)| &l[..l.len().min(n)]) }
    fn cell(x: &Ctx, i: usize) -> R { if x.size() == "l" { R::new(8., 42. + i as f32 * 41., 328., 41.) } else { R::new(16. + i as f32 * 78., 44., 78., 106.) } }
    /// What it shows itself, and its icon.
    fn pictures(x: &Ctx, e: &File) -> [Option<Want>; 2] {
        let px = sharp(if x.size() == "l" { 28. } else { 52. }, x.scale);
        [seen(e).then(|| Want::Thumb { path: e.path.clone(), px, of: e.modified }), Some(Want::Icon { target: e.path.clone(), px, dir: e.is_dir.then(|| "1".into()) })]
    }
}
impl Files {
    fn recent(x: &Ctx) -> bool { Files::path(x) == RECENTS }
    /// What stands over the files.
    fn title(x: &Ctx) -> String {
        let path = Files::path(x);
        x.d.files.get(&path).and_then(|a| a.as_ref().ok()).map(|a| plain(&a.0)).filter(|n| !n.is_empty()).unwrap_or_else(|| if path == RECENTS { "Recents".into() } else { plain(&tail(&path)) })
    }
    /// The second line of a row.
    fn more(x: &Ctx, e: &File) -> String { if Files::recent(x) { tail(parent(&e.path)) } else { when_words(stamp(e), &x.now.t, x.d.settings.clock24) } }
}
impl Card for Files {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), group) = (super::board::css(x.size()), vt_draw::number_of("files"));
        let mut out = vec![say("title", Role::Text, R::new(36., 16., w - 52., 18.), Files::title(x))];
        let none = |t: &str| words(R::new(32., h / 2., w - 64., 48.), t);
        match x.d.files.get(&Files::path(x)) { None => return out, Some(Err(why)) => { out.push(none(why)); return out; } _ => {} }
        let list = Files::list(x);
        if list.is_empty() { out.push(none("No Files Yet")); return out; }
        out.push(Name::new(group, Role::Group, R::new(8., 42., w - 16., h - 50.), "Files"));
        out.extend(list.iter().enumerate().map(|(i, e)| {
            let (name, more) = (plain(&e.name), if x.size() == "l" { Files::more(x, e) } else { String::new() });
            let text = [name.as_str(), &e.what, &more].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            say(("file", &e.path), Role::Button, Files::cell(x, i), text).help(name).inside(group)
        }));
        out
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (large, path, (w, h)) = (x.size() == "l", Files::path(x), super::board::css(x.size()));
        let recent = path == RECENTS;
        let (answer, sign) = (x.d.files.get(&path), if recent { "clock" } else { "folder" });
        let name = Files::title(x);
        let blue = if l.mono || l.forced.is_some() { l.ink } else { l.of(Colour::hex(0x4aa8ff), Colour::hex(0x0062cc)) };
        c.symbol(sign, 14., 23., 25., blue);
        t(c, &name, f(13., 600), 36., 16., w - 52., 18., l.ink);
        let empty = |c: &mut Canvas, say: &str| {
            let n = c.broken(say, &f(13., 600), w - 64., 3).len() as f32;
            let low = if large { h - 8. } else { h - 16. };
            let top = 34. + (low - 34. - 8. - 30. - 16. * n) / 2.;
            c.symbol(sign, 24., w / 2., top + 12., l.ink2);
            c.lines(say, &f(13., 600).line(16.), R::new(32., top + 30., w - 64., 60.), l.ink2, Align::Centre, 3);
        };
        match answer { None => return, Some(Err(why)) => return empty(c, why), _ => {} }
        let list = Files::list(x);
        if list.is_empty() { return empty(c, "No Files Yet"); }
        for (i, e) in list.iter().enumerate() {
            let b = Files::cell(x, i);
            if x.hot(b) { c.fill(b, 10., if l.mono { WHITE.a(0.06) } else { l.fill }); }
            c.save();
            if x.down(b) { c.opacity(0.7); }
            let side = if large { 28. } else { 52. };
            let p = if large { R::new(b.x + 8., b.y + 6.5, side, side) } else { R::new(b.x + 13., b.y + 6., side, side) };
            let [own, icon] = Files::pictures(x, e);
            if let Some(i) = own.and_then(|w| x.d.pic(&w, l)) {
                let k = (side / i.w() as f32).min(side / i.h() as f32).min(1. / x.scale);
                let (iw, ih) = (i.w() as f32 * k, i.h() as f32 * k);
                let r = c.snap(R::new(p.x + (side - iw) / 2., p.y + (side - ih) / 2., iw, ih));
                let round = if large { 3. } else { 5. };
                c.shadow(r, round, 3., 1., BLACK.a(0.3));
                c.stroke_out(r, round, 0.5, l.line);
                c.image_round(i, r, round, 1.);
            } else if let Some(i) = icon.and_then(|w| x.d.pic(&w, l)) {
                let k = (side / i.w().max(1) as f32).min(side / i.h().max(1) as f32);
                let (iw, ih) = (i.w() as f32 * k, i.h() as f32 * k);
                c.image(i, R::new(p.x + (side - iw) / 2., p.y + (side - ih) / 2., iw, ih), 1.);
            } else if !e.is_dir { sheet(c, l, &e.path, p); }
            let name = plain(&e.name);
            if large {
                if i > 0 { c.fill(R::new(54., b.y, 274., 0.67), 0., l.line); }
                let font = button(13., 500);
                let s = cut_middle(&name, 258., &|s| c.measure(s, &font));
                t(c, &s, font, 54., b.y + 5.5, 274., 16., l.ink);
                let more = Files::more(x, e);
                t(c, &more, button(11., 500), 54., b.y + 21.5, 274., 14., if l.mono && x.hot(b) { l.ink } else { l.ink2 });
            } else {
                let font = button(11., 500);
                let lines = name_lines(&name, 70., &|s| c.measure(s, &font));
                for (j, s) in lines.iter().enumerate() { mid(c, s, font, b.x + 4., b.y + 64. + 14. * j as f32, 70., 14., l.ink); }
            }
            c.restore();
        }
    }
    fn key(&self, x: &Ctx) -> u64 {
        let (path, day) = (Files::path(x), x.now.t.day());
        hash(&(match x.d.files.get(&path) { None => 0, Some(Err(e)) => hash(e), Some(Ok((n, _))) => hash(n) }, Files::list(x), day, x.d.settings.clock24))
    }
    /// "Yesterday" begins at midnight.
    fn next(&self, x: &Ctx) -> Option<i64> { (x.size() == "l" && Files::path(x) != RECENTS).then(|| when::midnight(&x.now.t, 1)) }
    fn wants(&self, x: &Ctx) -> Vec<Want> { Files::list(x).iter().flat_map(|e| Files::pictures(x, e)).flatten().collect() }
    fn spots(&self, x: &Ctx) -> Vec<Spot> { Files::list(x).iter().enumerate().map(|(i, e)| Spot { r: Files::cell(x, i), act: Act::Launch(e.path.clone(), format!("\u{201c}{}\u{201d} could not be opened.", short(&e.name))) }).collect() }
}
/// For a sentence.
fn short(name: &str) -> String { let n: Vec<char> = plain(name).chars().collect(); if n.len() <= 34 { n.into_iter().collect() } else { format!("{}…{}", n[..16].iter().collect::<String>(), n[n.len() - 16..].iter().collect::<String>()) } }

// ---------- Photos: a picture of a folder that changes softly now and then ----------
const FADE: i64 = 260;
#[derive(Default)]
pub struct Photos { order: Vec<String>, from: u64, day: i64, turn: Option<(i64, i64)>, now: Option<String>, next: Option<String>, old: Option<String>, faded: i64, bad: HashSet<String> }
thread_local! {
    /// Which picture each card has, so that two of them differ.
    static TAKEN: RefCell<HashMap<String, String>> = RefCell::default();
}
impl Photos {
    fn turn_of(x: &Ctx) -> i64 { let t = &x.now.t; match x.word("every") { "5m" => i64::from(t.h * 60 + t.min) / 5, "day" => 0, _ => i64::from(t.h) } }
    fn want(x: &Ctx, path: &str) -> Want { let (w, h) = super::board::css(x.size()); Want::Photo { path: path.into(), px: if x.size() == "s" { 512 } else { 1024 }, w: (w * x.scale).ceil() as u32, h: (h * x.scale).ceil() as u32 } }
    /// The first one from this turn on that is not bad, not the present one and not in another card.
    fn choose(&self, x: &Ctx) -> Option<String> {
        let (n, from) = (self.order.len(), Photos::turn_of(x) as usize);
        let others: HashSet<String> = TAKEN.with_borrow(|t| t.iter().filter(|(id, _)| **id != x.item.id).map(|(_, p)| p.clone()).collect());
        let round: Vec<&String> = (0..n).map(|i| &self.order[(from + i) % n]).filter(|p| !self.bad.contains(*p)).collect();
        let fresh = round.iter().find(|p| Some(**p) != self.now.as_ref() && !others.contains(**p));
        match fresh { Some(p) => Some((*p).clone()), None if self.now.as_ref().is_some_and(|n| self.order.contains(n)) => None, None => round.first().map(|p| (*p).clone()) }
    }
    const CHOOSE: R = R::new(0., 0., 136., 28.);
    fn choose_at(size: &str) -> R { let (w, h) = super::board::css(size); Photos::CHOOSE.moved((w - 136.) / 2., h / 2. + 18.) }
    fn why(&self, x: &Ctx) -> Option<&'static str> {
        if self.now.is_some() { return None; }
        match x.d.photos.get(x.word("folder"))? { None => Some("The folder cannot be read."), Some(l) if l.is_empty() => Some("No Pictures"), Some(_) if self.next.is_none() => Some("These pictures cannot be shown."), _ => None }
    }
}
impl Card for Photos {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let (w, h) = super::board::css(x.size());
        if let Some(p) = &self.now { let name = plain(&tail(p)); return vec![say("photo", Role::Button, R::new(0., 0., w, h), format!("Open {name} in Quick Look")).help(name)]; }
        let Some(why) = self.why(x) else { return vec![] };
        vec![words(R::new(8., h / 2. - 8., w - 16., 16.), why), say("choose", Role::Button, Photos::choose_at(x.size()), "Choose a Folder…")]
    }
    fn hear(&mut self, x: &Ctx) {
        let Some(Some(list)) = x.d.photos.get(x.word("folder")) else { return };
        let (day, from) = (x.now.t.day(), hash(&(list, x.word("folder"), x.word("every"))));
        if day != self.day || from != self.from {
            // Mixed by the day and the card: the same after a restart, another one tomorrow and in the next card.
            let t = &x.now.t;
            let mut mixed: Vec<(u32, &String)> = list.iter().map(|p| (number_of(&format!("{}-{}-{}|{}|{p}", t.y, t.m, t.d, x.item.id)), p)).collect();
            mixed.sort();
            (self.order, self.day, self.from, self.turn) = (mixed.into_iter().map(|m| m.1.clone()).collect(), day, from, None);
            self.bad.clear();
            if self.order.is_empty() { (self.now, self.next) = (None, None); }
        }
        let turn = (day, Photos::turn_of(x));
        if self.turn != Some(turn) { self.turn = Some(turn); self.next = self.choose(x); }
        while let Some(p) = self.next.clone() {
            match x.d.pics.get(&Photos::want(x, &p)) {
                None => { TAKEN.with_borrow_mut(|t| t.insert(x.item.id.clone(), p)); break; }
                Some(Some(_)) => { TAKEN.with_borrow_mut(|t| t.insert(x.item.id.clone(), p.clone())); self.old = self.now.replace(p); (self.next, self.faded) = (None, x.now.ms); }
                Some(None) => { self.bad.insert(p); self.next = self.choose(x); }
            }
        }
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (w, h) = super::board::css(x.size());
        let r = R::new(0., 0., w, h);
        if let Some(now) = &self.now {
            c.fill(r, ROUND, l.fill);
            let k = if l.calm || self.old.is_none() { 1. } else { ((x.now.ms - self.faded) as f32 / FADE as f32).clamp(0., 1.) };
            let show = |c: &mut Canvas, p: &str| if let Some(i) = x.d.pic(&Photos::want(x, p), l) { cover(c, i, r, ROUND, 0.36) };
            if k < 1. { if let Some(o) = &self.old { show(c, o); } c.save(); c.fade(r, 1. - (1. - k) * (1. - k)); show(c, now); c.restore(); } else { show(c, now); }
            c.stroke(r, ROUND, 0.5, l.line);
            if x.down(r) { c.fill(r, ROUND, BLACK.a(0.1)); }
            return;
        }
        let Some(why) = self.why(x) else { c.symbol("image", 30., w / 2., h / 2. - 2., l.ink2); return };
        let top = h / 2. - 46.;
        c.symbol("image", 30., w / 2., top + 15., l.ink2);
        mid(c, why, f(13., 600), 8., top + 38., w - 16., 16., l.ink);
        let b = Photos::choose_at(x.size());
        c.save();
        if x.down(b) { c.opacity(0.7); }
        c.fill(b, 14., if l.mono { BLACK.a(0.3) } else { l.fill });
        mid(c, "Choose a Folder…", button(13., 500), b.x, b.y, b.w, b.h, l.ink);
        c.restore();
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&(&self.now, self.why(x), (x.now.ms - self.faded < FADE).then_some(x.now.ms))) }
    fn next(&self, x: &Ctx) -> Option<i64> {
        if self.old.is_some() && x.now.ms - self.faded < FADE { return Some(x.now.ms + 1); }
        Some(match x.word("every") { "5m" => after(x.now.ms, 5 * MIN), "day" => when::midnight(&x.now.t, 1), _ => after(x.now.ms, 1000) - 1000 + 60 * MIN - (i64::from(x.now.t.min) * 60 + i64::from(x.now.t.s)) * 1000 })
    }
    fn wants(&self, x: &Ctx) -> Vec<Want> { [&self.now, &self.next].into_iter().chain((x.now.ms - self.faded < FADE).then_some(&self.old)).flatten().map(|p| Photos::want(x, p)).collect() }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        let (w, h) = super::board::css(x.size());
        match &self.now { Some(p) => vec![Spot { r: R::new(0., 0., w, h), act: Act::Look(p.clone(), "This picture could not be opened.".into()) }], None if self.why(x).is_some() => vec![Spot { r: Photos::choose_at(x.size()), act: Act::Folder }], None => vec![] }
    }
}

// ---------- Shortcuts ----------
struct Action { target: &'static str, name: &'static str, sign: &'static str, colour: u32, act: Act }
fn action(target: &str, s: Option<&Status>) -> Option<Action> {
    let act = |target, name, sign, colour, act| Some(Action { target, name, sign, colour, act });
    let not = |v: bool| !v;
    match target {
        "launchpad" => act("launchpad", "Launchpad", "apps", 0x5b54e0, Act::Do("launchpad", "Launchpad could not open.")),
        "spotlight" => act("spotlight", "Spotlight", "search", 0x0a74e6, Act::Do("search", "Spotlight could not open.")),
        "mission" => act("mission", "Mission Control", "windows", 0x8a45cf, Act::Do("mission", "Mission Control could not open.")),
        "desktop" => act("desktop", "Show Desktop", "desktop", 0x0b7f92, Act::Do("desktop", "The windows did not step aside.")),
        "screenshot" => act("screenshot", "Screenshot", "crop", 0xd13372, Act::Do("shot", "The screenshot did not start.")),
        "dark" => act("dark", "Dark Mode", "darkmode", 0x4a5a86, Act::Switch("dark", not(s.is_some_and(|s| s.dark)), "Dark Mode could not be changed.")),
        "mute" => act("mute", "Mute", "mute", 0xcf3434, Act::Switch("muted", not(s.and_then(|s| s.muted).unwrap_or(false)), "The sound could not be changed.")),
        "awake" => act("awake", "Keep Awake", "cup", 0xa65a0a, Act::Switch("awake", not(s.is_some_and(|s| s.awake)), "Keep Awake could not be changed.")),
        "play" => act("play", "Play or Pause", "play", 0x26803f, Act::Do("playpause", "There is nothing to play.")),
        "saver" => act("saver", "Screen Saver", "sparkle", 0x3a6ea8, Act::Do("saver", "The screen saver did not start.")),
        "settings" => act("settings", "Mac_into_pc Settings", "settings", 0x696b75, Act::Do("settings", "Settings could not open.")),
        _ => None,
    }
}
/// Whether it is on now; None: it is no switch, or that is not known.
fn is_on(target: &str, s: Option<&Status>) -> Option<bool> { let s = s?; match target { "dark" => Some(s.dark), "mute" => s.muted, "awake" => Some(s.awake), _ => None } }
#[derive(Clone, Debug, PartialEq)]
struct Tile { name: String, kind: String, target: String }
const DONE: i64 = 1000;
/// `done`: the tile that has just worked, and until when it says so. `held`: the one that is at work.
#[derive(Default)]
pub struct Shortcuts { done: Option<(usize, i64)>, held: Option<Act> }

/// The colour that most of a picture has: hue and strength (0 to 1). White, grey and black say nothing.
fn tone(bits: impl Iterator<Item = [u8; 4]>) -> (f32, f32) {
    const PARTS: usize = 24;
    let (mut heap, mut n, mut sum) = ([[0f32; 3]; PARTS], 0u32, 0f32);
    for [r, g, b, a] in bits {
        if a < 128 { continue; }
        let (r, g, b) = (f32::from(r), f32::from(g), f32::from(b));
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let c = max - min;
        n += 1;
        if c < 16. { continue; }
        let h = ((if max == r { (g - b) / c } else if max == g { (b - r) / c + 2. } else { (r - g) / c + 4. }) * 60. + 360.) % 360.;
        let (p, a, w) = (&mut heap[(h / 360. * PARTS as f32) as usize % PARTS], h.to_radians(), c / 255.);
        sum += w;
        p[0] += w; p[1] += w * a.cos(); p[2] += w * a.sin();
    }
    if n == 0 || sum / (n as f32) < 0.04 { return (0., 0.); }
    let near = |i: usize| [heap[(i + PARTS - 1) % PARTS], heap[i], heap[(i + 1) % PARTS]];
    let best = (0..PARTS).max_by(|a, b| { let m = |i: &usize| near(*i).iter().map(|p| p[0]).sum::<f32>(); m(a).total_cmp(&m(b)).then(b.cmp(a)) }).unwrap_or(0);
    let (x, y) = near(best).iter().fold((0., 0.), |s, p| (s.0 + p[1], s.1 + p[2]));
    (y.atan2(x).to_degrees().rem_euclid(360.).round() % 360., ((sum / n as f32 * 2.5).min(1.) * 100.).round() / 100.)
}
impl Shortcuts {
    fn count(size: &str) -> usize { match size { "s" => 1, "l" => 8, _ => 4 } }
    fn items(x: &Ctx) -> Vec<Tile> {
        let own = |target: &str| { let a = action(target, None); Tile { name: a.map_or(String::new(), |a| a.name.into()), kind: "action".into(), target: target.into() } };
        let Some(l) = x.opt("items").as_array() else {
            return [own("launchpad"), own("spotlight"), own("screenshot"), Tile { name: "Downloads".into(), kind: "folder".into(), target: "shell:Downloads".into() }].into_iter().take(Shortcuts::count(x.size())).collect();
        };
        l.iter().filter_map(|v| {
            let w = |k: &str| v[k].as_str().unwrap_or_default().to_owned();
            let t = Tile { name: w("name"), kind: w("kind"), target: w("target") };
            let good = !t.name.trim().is_empty() && !t.target.is_empty() && match t.kind.as_str() { "action" => action(&t.target, None).is_some(), k => k == "app" || k == "folder" };
            good.then_some(t)
        }).take(Shortcuts::count(x.size())).collect()
    }
    fn cell(size: &str, i: usize) -> R { let (w, h) = (158., if size == "l" { 75. } else { 68. }); if size == "s" { R::new(0., 0., 164., 164.) } else { R::new(10. + (i % 2) as f32 * 166., 10. + (i / 2) as f32 * (h + 8.), w, h) } }
    fn side(size: &str) -> f32 { match size { "s" => 44., "m" => 36., _ => 40. } }
    fn want(x: &Ctx, t: &Tile) -> Option<Want> {
        let side = Shortcuts::side(x.size());
        match t.kind.as_str() {
            "action" => None,
            "folder" => Some(Want::Icon { target: t.target.clone(), px: sharp(side, x.scale), dir: Some(mark(&t.target, &t.name)) }),
            _ => Some(Want::Icon { target: t.target.clone(), px: tiled(side * 0.9, x.scale).1, dir: None }),
        }
    }
}
/// The mark on the picture of a folder, by its place or its name.
fn mark(target: &str, name: &str) -> String {
    match target.to_lowercase().as_str() { "shell:profile" => "home", "shell:desktop" => "desktop", "shell:personal" => "documents", "shell:downloads" => "downloads", "shell:my pictures" => "pictures", "shell:appsfolder" => "apps",
        _ => match name.to_lowercase().as_str() { "desktop" => "desktop", "documents" => "documents", "downloads" => "downloads", "pictures" | "photos" => "pictures", "music" => "music", "videos" | "movies" => "videos", "onedrive" | "google drive" | "dropbox" => "cloud", "applications" | "program files" | "program files (x86)" => "apps", "public" => "people", _ => "1" } }.into()
}
impl Card for Shortcuts {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), group, all, s) = (super::board::css(x.size()), vt_draw::number_of("shortcuts"), Shortcuts::items(x), x.d.status.as_ref());
        let tiles = (0..Shortcuts::count(x.size())).map(|i| {
            let r = Shortcuts::cell(x.size(), i);
            let Some(t) = all.get(i) else { return say(("tile", i), Role::Button, r, "Add a Shortcut").inside(group) };
            let a = action(&t.target, s).filter(|_| t.kind == "action");
            let n = say(("tile", i, &t.target), Role::Button, r, plain(a.as_ref().map_or(&t.name, |a| a.name))).inside(group);
            match a.and_then(|_| is_on(&t.target, s)) { Some(on) => n.on(on), None => n }
        });
        std::iter::once(Name::new(group, Role::Group, R::new(0., 0., w, h), "Shortcuts")).chain(tiles).collect()
    }
    fn dress(&self, _: &Ctx, l: &mut Look) { if l.mono { l.fill = WHITE.a(0.08); l.ink2 = l.ink; } }
    fn hear(&mut self, x: &Ctx) { if self.done.is_some_and(|d| d.1 <= x.now.ms) { self.done = None; } }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (size, side, all) = (x.size(), Shortcuts::side(x.size()), Shortcuts::items(x));
        let small = size == "s";
        for i in 0..Shortcuts::count(size) {
            let (b, item) = (Shortcuts::cell(size, i), all.get(i));
            let spot = self.spots(x).into_iter().nth(i).map(|s| s.act);
            let down = x.down(b) || (self.held.is_some() && self.held == spot);
            c.save();
            if down && !l.calm { c.zoom(0.96, b.x + b.w / 2., b.y + b.h / 2.); }
            let round = if small { ROUND } else { 14. };
            let a = item.filter(|t| t.kind == "action").and_then(|t| action(&t.target, x.d.status.as_ref()));
            let pic = item.and_then(|t| Shortcuts::want(x, t)).and_then(|w| x.d.pics.get(&w)).and_then(Option::as_ref);
            let hue = a.as_ref().map(|a| { let k = Colour::hex(a.colour); tone([[(k.r * 255.) as u8, (k.g * 255.) as u8, (k.b * 255.) as u8, 255]].into_iter()) }).or_else(|| pic.map(Pic::tone));
            match hue {
                Some((h, s)) => {
                    if !l.mono { c.fill(b, round, if l.dark { hsl(h, s * 0.48, 0.25) } else { hsl(h, s * 0.78, 0.91) }); } else if !small { c.fill(b, round, l.fill); }
                    c.stroke(b, round, 0.5, l.line);
                }
                None => if !(l.mono && small) { c.fill(b, round, l.fill) },
            }
            let p = if small { R::new(16., 16., side, side) } else { R::new(b.x + 11., b.y + (b.h - side) / 2., side, side) };
            let chip = p.inset(side * 0.05);
            c.save();
            if down { c.opacity(0.7); }
            match (item, &a) {
                (_, Some(a)) => {
                    let k = Colour::hex(a.colour);
                    c.shadow(chip, chip.w / 4., 3., 1., BLACK.a(0.25));
                    c.fill(chip, chip.w / 4., l.g(k));
                    c.gradient(chip, chip.w / 4., 180., &[(0., WHITE.a(0.1)), (1., WHITE.a(0.))]);
                    c.stroke(chip, chip.w / 4., 0.5, WHITE.a(0.22));
                    c.symbol(a.sign, side / 2., p.x + side / 2., p.y + side / 2., WHITE);
                }
                (Some(t), None) => match Shortcuts::want(x, t).and_then(|w| x.d.pic(&w, l)) {
                    Some(i) if t.kind == "app" => { let wide = tiled(side * 0.9, x.scale).0; c.image(i, R::new(p.x + (side - wide) / 2., p.y + (side - wide) / 2., wide, wide), 1.); }
                    Some(i) => c.image(i, p, 1.),
                    None => {
                        c.fill(p.inset(side / 16.), side * 13. / 64., l.g(hsl((number_of(&plain(&t.name)) % 360) as f32, 0.42, 0.38)));
                        let first: String = t.name.chars().find(|c| c.is_alphanumeric()).unwrap_or('?').to_uppercase().collect();
                        mid(c, &first, f(side * 30. / 64., 600), p.x, p.y, side, side, WHITE);
                    }
                },
                (None, _) => { c.fill(chip, chip.w / 4., l.fill); c.symbol("plus", 14.4, p.x + side / 2., p.y + side / 2., l.ink2); }
            }
            c.restore();
            if self.done.is_some_and(|d| d.0 == i) {
                let (cx, cy) = (p.right() + 5. - 9., p.bottom() + 4. - 9.);
                c.circle(cx, cy, 10.5, WHITE);
                c.circle(cx, cy, 9., l.g(Colour::hex(0x1d7f3a)));
                c.symbol("check", 11., cx, cy, WHITE);
            }
            let name = item.map_or("Add a Shortcut".into(), |t| plain(a.as_ref().map_or(&t.name, |a| a.name)));
            let state = item.filter(|_| a.is_some()).and_then(|t| is_on(&t.target, x.d.status.as_ref())).map(|on| if on { "On" } else { "Off" });
            let (font, k): (Font, Colour) = if item.is_some() { (button(13., 600), l.ink) } else { (button(13., 500), l.ink2) };
            let (left, room) = if small { (16., 132.) } else { (p.right() + 9., b.right() - 9. - p.right() - 9.) };
            let n = c.broken(&name, &font, room, 2).len() as f32;
            let high = n * 16. + if state.is_some() { 14. } else { 0. };
            let top = if small { 148. - high } else { b.y + (b.h - high) / 2. };
            c.lines(&name, &font.line(16.), R::new(left, top, room, 32.), k, Align::Left, 2);
            if let Some(s) = state { t(c, s, button(11., 500), left, top + n * 16., room, 14., l.ink2); }
            if x.hot(b) && !down { c.fill(b, round, if l.mono { WHITE.a(if small { 0.06 } else { 0.03 }) } else { l.of(WHITE.a(0.07), BLACK.a(0.05)) }); }
            c.restore();
        }
    }
    fn key(&self, x: &Ctx) -> u64 { let s = x.d.status.as_ref(); hash(&(x.item.opt.to_string(), Shortcuts::items(x).iter().map(|t| is_on(&t.target, s)).collect::<Vec<_>>(), self.done.map(|d| d.0), self.held.is_some())) }
    fn next(&self, _: &Ctx) -> Option<i64> { self.done.map(|d| d.1) }
    fn wants(&self, x: &Ctx) -> Vec<Want> { Shortcuts::items(x).iter().filter_map(|t| Shortcuts::want(x, t)).collect() }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        let all = Shortcuts::items(x);
        (0..Shortcuts::count(x.size())).map(|i| {
            let act = match all.get(i) {
                None => Act::Edit(Why::Options(x.item.id.clone())),
                Some(t) if t.kind == "action" => action(&t.target, x.d.status.as_ref()).map_or(Act::Hint, |a| a.act),
                Some(t) => Act::Launch(t.target.clone(), format!("\u{201c}{}\u{201d} could not be opened.", short(&t.name))),
            };
            Spot { r: Shortcuts::cell(x.size(), i), act }
        }).collect()
    }
    fn took(&mut self, a: &Act, _: &Ctx) { if !matches!(a, Act::Edit(_)) { (self.done, self.held) = (None, Some(a.clone())); } }
    fn done(&mut self, a: &Act, ok: bool, x: &Ctx) {
        // A switch is the other way round by now.
        let same = |b: &Act| match (a, b) { (Act::Switch(n, ..), Act::Switch(m, ..)) => n == m, _ => a == b };
        let i = self.spots(x).iter().position(|s| same(&s.act));
        self.held = None;
        if ok { self.done = i.map(|i| (i, x.now.ms + DONE)); }
    }
}
impl Pic {
    /// The colour that most of it has.
    pub fn tone(&self) -> (f32, f32) { *self.tone.get_or_init(|| { let s = self.own().scaled(24, 24); tone((0..24 * 24).map(|i| s.pixel(i % 24, i / 24))) }) }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_are_cut_in_their_middle_and_keep_their_ending() {
        let m = |s: &str| s.chars().count() as f32;
        assert_eq!(cut_middle("short.txt", 10., &m), "short.txt");
        let s = cut_middle("Meeting with the surveyor.docx", 16., &m);
        assert!(s.ends_with(".docx") && s.contains('…') && m(&s) <= 16., "{s}");
        assert_eq!(name_lines("Lease draft v4.pdf", 12., &m), ["Lease draft", "v4.pdf"]);
        assert_eq!(name_lines("IMG_2041.jpg", 9., &m), ["IMG_2041", ".jpg"]);
        assert_eq!((plain("a\u{202e}gpj.exe\r\nb"), tail("C:\\a\\b\\"), parent("C:\\a\\b"), parent("C:\\a")), ("agpj.exe b".into(), "b".into(), "C:\\a", "C:\\"));
    }
    #[test]
    fn a_tile_takes_the_colour_of_its_picture() {
        let one = |k: u32, a| tone(std::iter::repeat_n([(k >> 16) as u8, (k >> 8) as u8, k as u8, a], 10));
        assert_eq!((one(0xff0000, 255), one(0x808080, 255), one(0xff0000, 10)), ((0., 1.), (0., 0.), (0., 0.)));
        assert_eq!(one(0x0a74e6, 255).0, 211.);
    }
}
