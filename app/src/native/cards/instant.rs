//! One of the user's own pictures as an instant photo: a white frame with a broad lower edge, a little turned, lying on the coloured plate.
//! Frame, picture and words are drawn once into a picture of their own, which is then only laid down.
use super::{kit::*, soft, when};
use std::{cell::OnceCell, collections::HashSet};
use vt_draw::{render, Align, Canvas, Colour, Cut, Image, Name, Role, R};

const PAPER: Colour = Colour::hex(0xfcfbf8);
const PEN: Colour = Colour::hex(0x3b3833);
const MOST: u32 = 8;
const REST: i64 = 5 * 60_000;

#[derive(Default)]
pub struct Instant {
    /// What the order was made for, and the pictures from this turn on.
    from: u64, order: Vec<String>, bad: HashSet<String>,
    /// How many could not be read one after the other, and until when nothing is asked for any more: a drive that is away would be asked for all of them.
    fails: u32, rest: Option<i64>,
    /// The picture in the frame, and the one that is waited for.
    now: Option<String>, next: Option<String>,
    /// The photo as it lies there, and what it was made of. `grey`: for clear glass.
    made: Option<(u64, Image)>, grey: OnceCell<Image>,
    /// The size and the scale it was made for.
    shape: u64,
}
/// All of them in a new order each round, turned to the one of this hour or day: none comes twice before all were there.
fn order(list: &[String], id: &str, turn: i64) -> Vec<String> {
    let n = list.len() as i64;
    if n == 0 { return vec![]; }
    let mixed = |round: i64| { let mut m: Vec<(u32, &String)> = list.iter().map(|p| (number_of(&format!("{round}|{id}|{p}")), p)).collect(); m.sort(); m };
    // Two always take turns. With more the last one of a round is not the first one of the next.
    let round = if n > 2 { turn.div_euclid(n) } else { 0 };
    let mut m = mixed(round);
    if n > 2 && mixed(round - 1).last().map(|p| p.1) == m.first().map(|p| p.1) { m.swap(0, 1); }
    m.rotate_left(turn.rem_euclid(n) as usize);
    m.into_iter().map(|p| p.1.clone()).collect()
}
/// How far a photo is turned, degrees: 2 to 4 to one side or the other, always the same for a card.
fn turned(id: &str) -> f32 { let n = number_of(id); let by = 2. + (n % 201) as f32 / 100.; if n >> 16 & 1 == 0 { -by } else { by } }

/// Frame, the opening in it, and the clear rim that the shadow needs.
fn frame(size: &str) -> (R, R, f32) { if size == "l" { (R::new(52., 27., 240., 290.), R::new(14., 14., 212., 218.), 47.) } else { (R::new(30., 19., 104., 126.), R::new(7., 7., 90., 91.), 26.) } }
/// The photo with its rim: a whole number of pixels, so that it is laid down as it was made.
fn sheet(size: &str, scale: f32) -> R {
    let (r, _, rim) = frame(size);
    let whole = |v: f32| ((v + 2. * rim) * scale).round() / scale;
    let (w, h) = (whole(r.w), whole(r.h));
    R::new(r.x + (r.w - w) / 2., r.y + (r.h - h) / 2., w, h)
}
fn photo(size: &str, scale: f32, i: Option<&Image>, text: &str) -> Image {
    let ((r, o, rim), s, big) = (frame(size), sheet(size, scale), size == "l");
    let (r, k) = (R::new(0., 0., r.w, r.h), if big { 1. } else { 0.55 });
    render(s.w, s.h, scale, |c| {
        c.translate(rim, rim);
        c.crisp(true);
        let (round, thin, dusk) = (3. * k, hair(c, 1.), Colour::hex(0x2a2118));
        c.shadow(r, round, 34. * k, 11. * k, dusk.a(0.2));
        c.shadow(r, round, 5. * k, 1.5 * k, dusk.a(0.22));
        c.fill(r, round, PAPER);
        c.stroke(r, round, thin, dusk.a(0.07));
        match i {
            Some(i) if i.w() > 0 && i.h() > 0 => {
                let (iw, ih) = (i.w() as f32, i.h() as f32);
                let z = (o.w / iw).max(o.h / ih);
                c.fill(o, 1., Colour::hex(0xe4e0d8));
                c.image_window(i, R::new(o.x + (o.w - iw * z) / 2., o.y + (o.h - ih * z) * 0.42, iw * z, ih * z), o, 1., 1.);
            }
            // Not developed yet.
            _ => c.gradient(o, 1., 165., &[(0., Colour::hex(0xe3e0d9)), (1., Colour::hex(0xd3cfc7))]),
        }
        // The picture lies a hair deeper than its frame.
        c.gradient(R::new(o.x, o.y, o.w, 5. * k), 0., 180., &[(0., dusk.a(0.16)), (1., dusk.a(0.))]);
        c.stroke(o, 1., thin, dusk.a(0.2));
        if text.is_empty() { return; }
        let (low, wide) = (o.bottom(), r.w - if big { 36. } else { 16. });
        let steps: &[f32] = if big { &[23., 21., 19., 17., 16.] } else { &[13., 12., 11.] };
        let font = |px: f32| f(px, 400).em(0.).cut(Cut::Hand);
        let px = steps.iter().copied().find(|px| c.measure(text, &font(*px)) <= wide).unwrap_or(steps[steps.len() - 1]);
        c.text(text, &font(px), R::new((r.w - wide) / 2., low, wide, r.h - low - k), PEN, Align::Centre);
    })
}
fn without_colour(i: &Image) -> Image {
    let bits = i.bits().as_chunks::<4>().0.iter().flat_map(|p| { let v = (0.0722 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.2126 * f32::from(p[2])).round() as u8; [v, v, v, p[3]] }).collect();
    i.with_bits(i.w(), i.h(), bits)
}
/// The name of a file as one line, without the signs that would turn its letters around.
fn name(path: &str) -> String {
    let p = path.trim_end_matches('\\');
    let n: String = p.rsplit('\\').next().filter(|n| !n.is_empty()).unwrap_or(path).chars().filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{200e}' | '\u{200f}')).collect();
    n.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn text(x: &Ctx) -> String { x.word("text").split_whitespace().collect::<Vec<_>>().join(" ") }

impl Instant {
    /// The hour or the day, counted from long ago.
    fn turn(x: &Ctx) -> i64 { let t = &x.now.t; if x.word("every") == "day" { t.day() } else { t.day() * 24 + i64::from(t.h) } }
    fn want(x: &Ctx, path: &str) -> Want { let (o, k) = (frame(x.size()).1, x.scale); Want::Photo { path: path.into(), px: if x.size() == "s" { 512 } else { 1024 }, w: (o.w * k).ceil() as u32, h: (o.h * k).ceil() as u32 } }
    fn make(&mut self, x: &Ctx, path: Option<String>) {
        let key = hash(&(&path, x.size(), x.scale.to_bits(), text(x)));
        if self.made.as_ref().is_none_or(|m| m.0 != key) {
            let i = path.as_ref().and_then(|p| x.d.pics.get(&Instant::want(x, p))?.as_ref());
            self.made = Some((key, photo(x.size(), x.scale, i.map(Pic::own), &text(x))));
            self.grey = OnceCell::new();
        }
        (self.now, self.shape) = (path, Instant::shape(x));
    }
    fn shape(x: &Ctx) -> u64 { hash(&(x.size(), x.scale.to_bits())) }
    /// Until there is a picture: the empty frame. The old photo stays as long, but not when the card has another size now.
    fn wait(&mut self, x: &Ctx) { if self.now.is_none() || self.shape != Instant::shape(x) { self.make(x, None); } }
    fn fits(&self, x: &Ctx, path: &str) -> bool { self.made.as_ref().is_some_and(|m| m.0 == hash(&(Some(path), x.size(), x.scale.to_bits(), text(x)))) }
    /// Why there is no photo. The words are those of the card Photos.
    fn why(&self, x: &Ctx) -> Option<&'static str> {
        if self.now.is_some() || self.next.is_some() { return None; }
        Some(match x.d.photos.get(x.word("folder"))? { None => "The folder cannot be read.", Some(l) if l.is_empty() => "No Pictures", _ => "These pictures cannot be shown." })
    }
    /// The picture that a click opens: the one that shows, or the one that will.
    fn opens(&self) -> Option<&String> { self.now.as_ref().or(self.next.as_ref()) }
    fn choose_at(size: &str) -> R { let (w, h) = super::board::css(size); R::new((w - 136.) / 2., h / 2. + 18., 136., 28.) }
    fn drop_all(&mut self) { *self = Instant { from: self.from, order: std::mem::take(&mut self.order), bad: std::mem::take(&mut self.bad), fails: self.fails, rest: self.rest, ..Default::default() }; }
}
impl Card for Instant {
    fn dress(&self, x: &Ctx, l: &mut Look) { soft::dress(x, l, "paper"); }
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), s) = (super::board::css(x.size()), text(x));
        if let Some(why) = self.why(x) { return vec![words(R::new(8., h / 2. - 8., w - 16., 16.), why), say("choose", Role::Button, Instant::choose_at(x.size()), "Choose a Folder\u{2026}")]; }
        let mut out = vec![];
        if let Some(n) = self.opens().map(|p| name(p)) { out.push(say("photo", Role::Button, R::new(0., 0., w, h), format!("Open {n} in Quick Look")).help(n)); }
        let (r, o, _) = frame(x.size());
        if !s.is_empty() { out.push(words(R::new(r.x, r.y + o.bottom(), r.w, r.h - o.bottom()), s)); }
        out
    }
    fn hear(&mut self, x: &Ctx) {
        let list = match x.d.photos.get(x.word("folder")) { None => return self.wait(x), Some(None) => return self.drop_all(), Some(Some(l)) => l };
        let from = hash(&(list, x.word("folder"), Instant::turn(x)));
        if self.from != from { (self.from, self.order, self.fails, self.rest) = (from, order(list, &x.item.id, Instant::turn(x)), 0, None); self.bad.clear(); }
        self.next = None;
        let ms = x.now.ms;
        if self.rest.is_some_and(|t| ms >= t || ms < t - REST) { (self.rest, self.fails) = (None, 0); if self.bad.len() >= self.order.len() { self.bad.clear(); } }
        while self.rest.is_none() {
            let Some(p) = self.order.iter().find(|p| !self.bad.contains(*p)).cloned() else { self.rest = Some(ms + REST); break };
            if self.fits(x, &p) { self.now = Some(p); return; }
            match x.d.pics.get(&Instant::want(x, &p)) {
                None => { self.next = Some(p); return self.wait(x); }
                Some(Some(_)) => return self.make(x, Some(p)),
                Some(None) => { self.bad.insert(p); self.fails += 1; if self.fails >= MOST { self.rest = Some(ms + REST); } }
            }
        }
        // Nothing new for now. The photo that lies there stays when it is one of this folder.
        if self.shape != Instant::shape(x) || self.now.as_ref().is_none_or(|p| !self.order.contains(p)) { self.drop_all(); }
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (w, h) = super::board::css(x.size());
        if let Some(why) = self.why(x) {
            let top = h / 2. - 46.;
            c.symbol("image", 30., w / 2., top + 15., l.ink2);
            let font = [13., 12., 11.].map(|px| f(px, 600)).into_iter().find(|q| c.measure(why, q) <= w - 16.).unwrap_or(f(11., 600));
            mid(c, why, font, 8., top + 38., w - 16., 16., l.ink);
            let b = Instant::choose_at(x.size());
            c.save();
            if x.down(b) { c.opacity(0.7); }
            c.fill(b, 14., if l.mono { BLACK.a(0.3) } else if x.hot(b) { l.line } else { l.fill });
            mid(c, "Choose a Folder\u{2026}", button(13., 500), b.x, b.y, b.w, b.h, l.ink);
            c.restore();
            return;
        }
        let Some((_, own)) = &self.made else { return };
        let i = if l.mono { self.grey.get_or_init(|| without_colour(own)) } else { own };
        c.save();
        // Held down it gives way a little.
        if self.opens().is_some() && x.down(R::new(0., 0., w, h)) { c.zoom(0.985, w / 2., h / 2.); }
        c.image_turned(i, sheet(x.size(), x.scale), turned(&x.item.id), 1.);
        c.restore();
    }
    fn key(&self, x: &Ctx) -> u64 { let (w, h) = super::board::css(x.size()); hash(&(self.made.as_ref().map(|m| m.0), self.why(x), x.down(R::new(0., 0., w, h)), self.why(x).is_some() && x.hot(Instant::choose_at(x.size())))) }
    fn next(&self, x: &Ctx) -> Option<i64> {
        // Zones are not all apart by whole hours: the minutes of this clock count.
        let t = &x.now.t;
        let turn = if x.word("every") == "day" { when::midnight(t, 1) } else { x.now.ms - x.now.ms.rem_euclid(1000) + (3600 - i64::from(t.min * 60 + t.s)) * 1000 };
        Some(self.rest.map_or(turn, |r| r.max(x.now.ms + 1000).min(turn)))
    }
    /// The source is needed only until the photo is made of it.
    fn wants(&self, x: &Ctx) -> Vec<Want> { self.next.iter().map(|p| Instant::want(x, p)).collect() }
    fn spots(&self, x: &Ctx) -> Vec<Spot> {
        let (w, h) = super::board::css(x.size());
        if self.why(x).is_some() { return vec![Spot { r: Instant::choose_at(x.size()), act: Act::Folder }]; }
        self.opens().into_iter().map(|p| Spot { r: R::new(0., 0., w, h), act: Act::Look(p.clone(), "This picture could not be opened.".into()) }).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{*, when::{Now, Wall, DAY}};
    use crate::widgets::Item;
    use serde_json::{json, Value};
    fn card(id: &str, size: &str, opt: Value) -> Item { Item { id: id.into(), kind: "instant".into(), size: size.into(), opt, ..Default::default() } }
    fn three() -> Vec<String> { ["C:\\p\\a.jpg", "C:\\p\\b.jpg", "C:\\p\\c.jpg"].map(String::from).to_vec() }
    fn data(l: Option<Vec<String>>) -> Data { let mut d = Data::default(); d.photos.insert(String::new(), l); d }
    fn at<'a>(item: &'a Item, d: &'a Data, day: i64, h: u32) -> Ctx<'a> { let t = Wall { h, min: 9, s: 30, ..Wall::of((when::number(2026, 12, 28) + day) * DAY) }; Ctx { item, d, now: Now { ms: when::moment(&t), t }, mouse: None, press: None, scale: 1. } }
    fn some() -> Image { render(30., 20., 1., |c| c.fill(R::new(0., 0., 30., 20.), 0., Colour::hex(0x4477aa))) }
    /// As the desktop does it: what is wanted comes, what is not wanted goes.
    fn settle(f: &mut Instant, item: &Item, d: &mut Data, (day, h): (i64, u32), good: impl Fn(&str) -> bool) {
        for _ in 0..8 {
            f.hear(&at(item, d, day, h));
            let w = f.wants(&at(item, d, day, h));
            d.pics.retain(|k, _| w.contains(k));
            for w in w { let Want::Photo { path, .. } = &w else { panic!() }; let i = good(path).then(|| Pic::new(some())); d.pics.entry(w).or_insert(i); }
        }
    }
    #[test]
    fn the_same_hour_has_the_same_picture_and_all_of_them_come() {
        let item = card("w1", "s", Value::Null);
        let shown = |h: u32| { let (mut f, mut d) = (Instant::default(), data(Some(three()))); settle(&mut f, &item, &mut d, (0, h), |_| true); f.now.unwrap() };
        let day: Vec<String> = (0..24).map(shown).collect();
        assert_eq!(day, (0..24).map(shown).collect::<Vec<_>>());
        for p in three() { assert!(day.contains(&p), "{p}"); }
        assert!(day.windows(2).all(|w| w[0] != w[1]), "never the same one twice in a row");
        for n in [1usize, 2, 5, 40] {
            let l: Vec<String> = (0..n).map(|i| format!("C:\\{i}.jpg")).collect();
            let seen: Vec<String> = (0..200).map(|t| order(&l, "w1", t)[0].clone()).collect();
            assert!(n == 1 || seen.windows(2).all(|w| w[0] != w[1]), "{n}");
            assert_eq!(seen[..n].iter().collect::<HashSet<_>>().len(), n);
        }
        assert!(order(&[], "w1", 5).is_empty() && !order(&three(), "w1", -7).is_empty());
        // Every day: all hours of a day show one, the next day another.
        let item = card("w1", "s", json!({ "every": "day" }));
        let turn = |day, h| { let d = Data::default(); let x = at(&item, &d, day, h); order(&three(), "w1", Instant::turn(&x))[0].clone() };
        assert!((0..24).all(|h| turn(0, h) == turn(0, 0)) && turn(1, 5) != turn(0, 5));
    }
    #[test]
    fn it_changes_at_the_full_hour_or_at_midnight() {
        let d = Data::default();
        for (every, h, min) in [("hour", 11, 0), ("", 11, 0), ("day", 0, 0)] {
            let i = card("w", "l", json!({ "every": every }));
            let n = Now::at(Instant::default().next(&at(&i, &d, 0, 10)).unwrap()).t;
            assert_eq!((n.h, n.min, n.s), (h, min, 0), "{every}");
        }
    }
    #[test]
    fn no_folder_no_pictures_no_answer() {
        let item = card("w1", "l", Value::Null);
        for (l, why) in [(Some(vec![]), "No Pictures"), (None, "The folder cannot be read.")] {
            let (mut f, mut d) = (Instant::default(), data(l));
            settle(&mut f, &item, &mut d, (0, 9), |_| true);
            let x = at(&item, &d, 0, 9);
            assert_eq!(f.spots(&x), [Spot { r: Instant::choose_at("l"), act: Act::Folder }]);
            assert_eq!(f.names(&x).into_iter().map(|n| n.text).collect::<Vec<_>>(), [why, "Choose a Folder\u{2026}"]);
        }
        let (mut f, mut d) = (Instant::default(), Data::default());
        settle(&mut f, &item, &mut d, (0, 9), |_| true);
        let x = at(&item, &d, 0, 9);
        assert!(f.made.is_some() && f.spots(&x).is_empty() && f.names(&x).is_empty(), "an empty frame waits");
        // None of them is a picture.
        let (mut f, mut d) = (Instant::default(), data(Some(three())));
        settle(&mut f, &item, &mut d, (0, 9), |_| false);
        assert_eq!((f.why(&at(&item, &d, 0, 9)), f.wants(&at(&item, &d, 0, 9)).len()), (Some("These pictures cannot be shown."), 0));
    }
    #[test]
    fn one_that_cannot_be_shown_is_passed_over() {
        let item = card("w1", "s", Value::Null);
        for h in 0..6 {
            let (mut f, mut d) = (Instant::default(), data(Some(three())));
            settle(&mut f, &item, &mut d, (0, h), |p| !p.ends_with("b.jpg"));
            let x = at(&item, &d, 0, h);
            assert!(f.now.as_deref().is_some_and(|p| !p.ends_with("b.jpg")));
            assert!(d.pics.is_empty() && f.wants(&x).is_empty(), "the source is given back");
            assert_eq!(f.spots(&x), [Spot { r: R::new(0., 0., 164., 164.), act: Act::Look(f.now.clone().unwrap(), "This picture could not be opened.".into()) }]);
        }
    }
    /// One hour on the desktop, minute by minute. Gives how many pictures were asked for.
    fn hour(f: &mut Instant, item: &Item, d: &mut Data, h: u32, good: impl Fn(u32, &str) -> bool) -> usize {
        let mut asked = 0;
        for min in 0..60 {
            loop {
                let x = at(item, d, 0, h);
                let t = Wall { min, s: 0, ..x.now.t };
                let x = Ctx { now: Now { ms: when::moment(&t), t }, ..x };
                f.hear(&x);
                assert!(f.next(&x).unwrap() > x.now.ms, "never at once again");
                let w = f.wants(&x);
                if w.is_empty() { break; }
                for w in w { asked += 1; let Want::Photo { path, .. } = &w else { panic!() }; let i = good(min, path).then(|| Pic::new(some())); d.pics.insert(w, i); }
            }
            d.pics.clear();
        }
        asked
    }
    #[test]
    fn a_drive_that_is_away_is_not_asked_for_everything() {
        let (item, l) = (card("w1", "s", Value::Null), (0..500).map(|i| format!("E:\\{i}.jpg")).collect::<Vec<_>>());
        let (mut f, mut d) = (Instant::default(), data(Some(l)));
        assert_eq!(hour(&mut f, &item, &mut d, 9, |_, _| true), 1);
        let old = f.now.clone().unwrap();
        // Away for a whole hour: eight at a time, every five minutes, and the old photo stays.
        assert_eq!((hour(&mut f, &item, &mut d, 10, |_, _| false), f.now.as_ref()), (12 * 8, Some(&old)));
        // Away for three minutes: five minutes later there is a new one.
        assert_eq!(hour(&mut f, &item, &mut d, 11, |min, _| min > 2), 9);
        assert!(f.now.is_some_and(|p| p != old) && f.rest.is_none());
    }
    #[test]
    fn a_few_pictures_come_back_with_their_drive() {
        let item = card("w1", "s", Value::Null);
        let (mut f, mut d) = (Instant::default(), data(Some(three())));
        assert_eq!(hour(&mut f, &item, &mut d, 9, |min, _| min > 11), 3 * 3 + 1);
        assert!(f.now.is_some());
        // Another folder in which nothing can be read: the photo of the old one goes.
        d.photos.insert(String::new(), Some(vec!["C:\\x\\none.jpg".into()]));
        hour(&mut f, &item, &mut d, 10, |_, _| false);
        assert_eq!(f.why(&at(&item, &d, 0, 10)), Some("These pictures cannot be shown."));
        // The folder itself is gone for a while, within the same hour.
        let l = d.photos.insert(String::new(), None).unwrap();
        f.hear(&at(&item, &d, 0, 10));
        assert_eq!(f.why(&at(&item, &d, 0, 10)), Some("The folder cannot be read."));
        d.photos.insert(String::new(), l);
        hour(&mut f, &item, &mut d, 10, |_, _| true);
        assert!(f.now.is_some());
    }
    #[test]
    fn made_once_and_again_only_when_it_looks_different() {
        let (mut f, mut d) = (Instant::default(), data(Some(three())));
        let mut item = card("w1", "s", Value::Null);
        settle(&mut f, &item, &mut d, (0, 9), |_| true);
        let (was, key) = (f.made.as_ref().unwrap().0, f.key(&at(&item, &d, 0, 9)));
        settle(&mut f, &item, &mut d, (0, 9), |_| panic!("asked again"));
        assert_eq!((f.made.as_ref().unwrap().0, f.key(&at(&item, &d, 0, 9))), (was, key));
        item.opt = json!({ "text": "Lisbon" });
        settle(&mut f, &item, &mut d, (0, 9), |_| true);
        assert!(f.made.as_ref().unwrap().0 != was && f.now.is_some());
        assert_eq!(f.names(&at(&item, &d, 0, 9)).last().map(|n| n.text.clone()), Some("Lisbon".into()));
        // Another size: an empty frame until the picture is here in that size.
        item.size = "l".into();
        f.hear(&at(&item, &d, 0, 9));
        assert!(f.now.is_none() && f.wants(&at(&item, &d, 0, 9)).len() == 1 && f.spots(&at(&item, &d, 0, 9)).len() == 1);
        settle(&mut f, &item, &mut d, (0, 9), |_| true);
        assert!(f.now.is_some());
        // The folder is gone: no old picture stays.
        d.photos.insert(String::new(), None);
        f.hear(&at(&item, &d, 0, 9));
        assert!(f.made.is_none() && f.why(&at(&item, &d, 0, 9)).is_some());
    }
    #[test]
    fn a_little_turned_and_never_straight() {
        let all: Vec<f32> = (0..400).map(|i| turned(&format!("w{i}"))).collect();
        assert!(all.iter().all(|a| (2. ..=4.01).contains(&a.abs())) && all.iter().any(|a| *a > 0.) && all.iter().any(|a| *a < 0.));
        assert_eq!(turned("w7"), turned("w7"));
        assert_eq!((name("C:\\p\\a.jpg"), name("sample:evening")), ("a.jpg".into(), "sample:evening".into()));
    }
    #[test]
    fn laid_down_in_less_than_a_millisecond() {
        let (mut f, mut d) = (Instant::default(), data(Some(three())));
        let item = card("w1", "l", json!({ "text": "Lisbon" }));
        settle(&mut f, &item, &mut d, (0, 9), |_| true);
        let l = Look::new(Wish::default(), 0., None);
        // Direct2D draws when a picture is finished, not when it is told to: so whole pictures are compared, with one photo in them and with 21.
        let whole = |n: usize| (0..7).map(|_| { let t = std::time::Instant::now(); render(344., 344., 1., |c| for _ in 0..n { f.paint(c, &at(&item, &d, 0, 9), &l); }); t.elapsed().as_secs_f64() * 1000. }).fold(f64::MAX, f64::min);
        let (one, many) = (whole(1), whole(21));
        let each = (many - one) / 20.;
        println!("photo laid down in {each:.3} ms");
        assert!(each < 1., "{each} ms");
    }
}
