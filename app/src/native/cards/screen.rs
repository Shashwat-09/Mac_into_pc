//! How long this PC was used: today with its hours, the last seven days, the apps that were in front. After ui/widgets/faces/screen.js and .css.
use super::{kit::*, live::cover, signs, time::after, when::{self, DAY, MIN}};
use vt_draw::{Canvas, Colour, Name, Role, R};
use vt_system::usage::ScreenTime;

const FULL: f32 = 3600.;

/// Full minutes only: 59 seconds are none yet.
fn time(s: f32) -> String { let m = (s / 60.).floor() as u32; if m >= 60 { format!("{}h {}m", m / 60, m % 60) } else { format!("{m}m") } }
/// The first and the last hour to show: those that were used, with free ones after them (late in the evening before them) up to eight.
fn span(hours: &[f32], now: Option<usize>) -> (usize, usize) {
    let used = |h: &&usize| hours[**h] > 0.;
    let all: Vec<usize> = (0..24).collect();
    let none = now.unwrap_or(8);
    let (a, b) = (all.iter().find(used).copied().unwrap_or(none), all.iter().rev().find(used).copied().unwrap_or(none));
    let b = b.max(a + 7).min(23);
    (a.min(b - 7), b)
}
/// The hours that get a line and a label: three, or else two, in the roundest steps that leave each label its room.
fn marks(a: usize, b: usize, wide: f32, room: f32) -> Vec<usize> {
    let slot = wide / (b - a + 1) as f32;
    let all: Vec<usize> = (a..=b).filter(|h| (b + 1 - h) as f32 * slot >= room).collect();
    for most in [3, 2] { for step in [6, 4, 3, 8, 12, 2] {
        let at: Vec<usize> = all.iter().copied().filter(|h| h % step == 0).collect();
        if at.len() == most && step as f32 * slot >= room { return at; }
    } }
    all.into_iter().take(1).collect()
}
#[derive(Debug, PartialEq)]
struct Seen { today: f32, date: String, fresh: bool, week: Vec<(String, bool, f32)>, average: f32, hours: Vec<f32>, apps: Vec<(String, String, f32)> }
/// The answer with every gap filled. None while nothing was measured.
fn read(d: &ScreenTime) -> Option<Seen> {
    let today = d.today.seconds as f32;
    let last = d.week.last().map(|w| w.date.clone()).unwrap_or_default();
    let since = d.since.clone().filter(|s| !s.is_empty()).unwrap_or_else(|| last.clone());
    let week: Vec<(String, bool, f32)> = (0..7).map(|i| {
        let w = (d.week.len() + i).checked_sub(7).and_then(|j| d.week.get(j));
        let measured = w.is_some_and(|w| w.date >= since || i == 6);
        (w.map(|w| w.date.clone()).unwrap_or_default(), measured, if measured { w.map_or(0., |w| w.seconds as f32) } else { 0. })
    }).collect();
    let known: Vec<f32> = week.iter().filter(|w| w.1).map(|w| w.2).collect();
    if today == 0. && known.iter().all(|s| *s == 0.) { return None; }
    let mut apps: Vec<(String, String, f32)> = d.today.apps.iter().filter(|a| a.seconds > 0).map(|a| (if a.name.trim().is_empty() { "Unknown App".into() } else { a.name.trim().to_owned() }, a.target.clone(), a.seconds as f32)).collect();
    apps.sort_by(|a, b| b.2.total_cmp(&a.2));
    let hours = (0..24).map(|h| d.today.hours.get(h).map_or(0., |s| *s as f32)).collect();
    Some(Seen { today, fresh: since == last, date: last, average: if known.is_empty() { today } else { known.iter().sum::<f32>() / known.len() as f32 }, week, hours, apps })
}

pub struct Screen;
struct Tones { today: Colour, now: Colour, other: Colour, last: Colour, disc: Colour }
impl Screen {
    fn tones(l: &Look) -> Tones {
        if let Some(s) = l.forced { return Tones { today: s.text, now: s.light, other: s.grey, last: s.light, disc: s.canvas }; }
        if l.mono { return Tones { today: WHITE.a(0.62), now: WHITE, other: WHITE.a(0.66), last: WHITE, disc: Colour::hex(0x1c1c1e) }; }
        let today = Colour::hex(0x0a84ff);
        Tones { today, now: l.of(Colour::hex(0x9bd0ff), Colour::hex(0x0050a8)), other: l.of(Colour::hex(0x7c7c82), Colour::hex(0x85858b)), last: today, disc: l.plate }
    }
    fn hours(c: &mut Canvas, x: &Ctx, l: &Look, s: &Seen, r: R) {
        let tones = Screen::tones(l);
        // Right after midnight the last answer still speaks of the day before: then none of its hours is the present one.
        let now = (s.date.is_empty() || s.date == x.now.t.iso()).then_some(x.now.t.h as usize);
        let ((a, b), h24) = (span(&s.hours, now), x.d.settings.clock24);
        let (slot, one) = (r.w / (b - a + 1) as f32, hair(c, 1.));
        for h in marks(a, b, r.w, if h24 { 18. } else { 34. }) {
            let left = r.x + (h - a) as f32 * slot;
            c.fill(R::new(left, r.y, one, r.h), 0., l.line);
            let words = if h24 { format!("{h:02}") } else { format!("{} {}", when::twelve(h as u32), if h < 12 { "AM" } else { "PM" }) };
            t(c, &words, f(10., 500), left + 3. + one, r.bottom() - 11., 60., 11., l.ink2);
        }
        let foot = r.bottom() - 18.;
        c.fill(R::new(r.x, foot - one, r.w, one), 0., l.line);
        c.save();
        let room = R::new(r.x, r.y, r.w, r.h - 18. - one);
        c.clip(room, 0.);
        for (h, seconds) in s.hours.iter().enumerate().take(b + 1).skip(a) {
            let up = (seconds / FULL).clamp(0., 1.) * room.h;
            if up <= 0. { continue; }
            c.fill(R::new(r.x + (h - a) as f32 * slot + r.w * 0.16 / (b - a + 1) as f32, room.bottom() - up, slot - r.w * 0.32 / (b - a + 1) as f32, room.h + 4.), 2., if Some(h) == now { tones.now } else { tones.today });
        }
        c.restore();
        if let Some(h) = now.filter(|h| (a..=b).contains(h)) { disc(c, R::new(r.x + ((h - a) as f32 + 0.5) * slot - 2., r.bottom() - 17., 4., 4.), l.ink); }
    }
    fn week(c: &mut Canvas, l: &Look, s: &Seen) {
        let tones = Screen::tones(l);
        // The upper edge is a full hour, so that the other days stand still while today grows.
        let top = s.week.iter().map(|w| (w.2 / FULL).ceil()).fold(1., f32::max) * FULL;
        for (i, (date, measured, seconds)) in s.week.iter().enumerate() {
            let mid_ = 16. + (i as f32 + 0.5) * 312. / 7.;
            let b = R::new(mid_ - 13., 73., 26., 56.);
            if *measured { c.fill(b, 4., l.fill); }
            let up = (seconds / top).clamp(0., 1.) * 56.;
            if up > 0. { c.save(); c.clip(b, 4.); c.fill(R::new(b.x, b.bottom() - up, 26., 60.), 4., if i == 6 { tones.last } else { tones.other }); c.restore(); }
            let name = when::read_day(date).map_or("", |d| &when::DAYS[when::weekday(d)][..1]);
            if i == 6 { c.fill(R::new(mid_ - 8., 131., 16., 16.), 8., l.ink); }
            mid(c, name, f(11., if i == 6 { 700 } else { 500 }), mid_ - 8., 131., 16., 16., if i == 6 { tones.disc } else { l.ink2 });
        }
        let y = 73. + 56. * (1. - (s.average / top).clamp(0., 1.));
        dashes(c, 16., y, 312., l.ink);
    }
}
/// `border-top: 1px dashed`, one pixel of the screen high and three by two long.
fn dashes(c: &mut Canvas, x: f32, y: f32, wide: f32, k: Colour) {
    let one = 1. / c.scale();
    let n = ((wide / one - 3.) / 5.).round().max(1.);
    let step = (wide - 3. * one) / n;
    let y = c.snap(R::new(x, y, wide, one)).y;
    for i in 0..=n as usize { c.fill(R::new(x + i as f32 * step, y, 3. * one, one), 0., k); }
}
/// White letters stay readable on each of them.
const TILES: [u32; 7] = [0x0062c4, 0xa8371c, 0x6d45c9, 0x1f7540, 0x96500a, 0xa62a66, 0x4f5a6b];
/// The icon of an app, or its first letter on a colour.
fn app(c: &mut Canvas, x: &Ctx, l: &Look, name: &str, target: &str, r: R) {
    if let Some(i) = Screen::icon(x, target, r.w).and_then(|w| x.d.pic(&w, l)) {
        let wide = tiled(r.w, x.scale).0;
        return cover(c, i, R::new(r.x + (r.w - wide) / 2., r.y + (r.h - wide) / 2., wide, wide), 0., 0.5);
    }
    let n = name.chars().fold(5u32, |n, ch| n.wrapping_mul(31).wrapping_add(ch as u32));
    c.fill(r, 5., l.g(Colour::hex(TILES[n as usize % TILES.len()])));
    let first: String = name.chars().take(1).flat_map(char::to_uppercase).collect();
    mid(c, &first, f(11., 600), r.x, r.y + (r.h - 11.) / 2., r.w, 11., WHITE);
}
impl Screen {
    fn icon(x: &Ctx, target: &str, side: f32) -> Option<Want> { (!target.is_empty()).then(|| Want::Icon { target: target.into(), px: tiled(side, x.scale).1, dir: None }) }
    fn rows(x: &Ctx) -> (usize, f32) { match x.size() { "m" => (3, 20.), "l" => (5, 18.), _ => (0, 20.) } }
}
/// "2 hours 5 minutes"
fn aloud(s: f32) -> String {
    let (m, n) = ((s / 60.).floor() as u32, |v: u32, word: &str| format!("{v} {word}{}", if v == 1 { "" } else { "s" }));
    let (h, m) = (m / 60, m % 60);
    match (h, m) { (0, m) => n(m, "minute"), (h, 0) => n(h, "hour"), (h, m) => format!("{} {}", n(h, "hour"), n(m, "minute")) }
}
impl Screen {
    /// All that the card shows, in one sentence after the other, as the page said it.
    fn whole(x: &Ctx) -> String {
        let Some(answer) = x.d.screen.as_ref() else { return "Screen Time: No answer yet".into() };
        let Some(s) = read(answer) else { return "Screen Time: No Time Yet. It appears here after a minute of use.".into() };
        let mut out = format!("Screen Time today: {}. ", aloud(s.today));
        let busy = s.hours.iter().enumerate().fold((0, 0f32), |b, (h, v)| if *v > b.1 { (h, *v) } else { b });
        if busy.1 > 0. { out += &format!("Most of it in the hour from {}, {}. ", if x.d.settings.clock24 { format!("{:02}", busy.0) } else { format!("{} {}", when::twelve(busy.0 as u32), if busy.0 < 12 { "AM" } else { "PM" }) }, aloud(busy.1)); }
        if x.size() == "l" {
            let before: Vec<String> = s.week.iter().take(6).filter(|w| w.1).filter_map(|w| Some(format!("{}, {}", when::DAYS[when::weekday(when::read_day(&w.0)?)], aloud(w.2)))).collect();
            if !before.is_empty() { out += &format!("Days before: {}. ", before.join("; ")); }
        }
        let most: Vec<String> = s.apps.iter().take(Screen::rows(x).0.max(3)).map(|a| format!("{}, {}", a.0, aloud(a.2))).collect();
        if !most.is_empty() { out += &format!("Most used: {}. ", most.join("; ")); }
        out + &format!("Average {} a day.{}", aloud(s.average), if s.fresh { " Measuring since today." } else { "" })
    }
}
impl Card for Screen {
    fn names(&self, x: &Ctx) -> Vec<Name> { let (w, h) = super::board::css(x.size()); vec![say("screen", Role::Image, R::new(12., 12., w - 24., h - 24.), Screen::whole(x))] }
    fn dress(&self, _: &Ctx, l: &mut Look) { if l.mono { l.ink2 = l.ink; } }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (w, h) = super::board::css(x.size());
        let (size, tones, plain) = (x.size(), Screen::tones(l), f(11., 500));
        let answer = x.d.screen.as_ref();
        let Some(s) = answer.and_then(read) else {
            if answer.is_none() { t(c, "Screen Time", plain, 16., 16., 132., 14., l.ink2); t(c, "–", f(28., 600).em(-0.02), 16., 30., 132., 32., l.ink); return; }
            let say = "It appears here after a minute of use.";
            let n = c.broken(say, &plain, w - 32., 4).len() as f32;
            let top = 16. + (h - 32. - (28. + 8. + 18. + 14. * n)) / 2.;
            signs::draw(c, "screen", R::new(10., top, 28., 28.), l.ink);
            t(c, "No Time Yet", f(13., 600), 16., top + 36., w - 32., 16., l.ink);
            c.lines(say, &plain.line(14.), R::new(16., top + 54., w - 32., 60.), l.ink2, vt_draw::Align::Left, 4);
            return;
        };
        t(c, "Screen Time", plain, 16., 16., 132., 14., l.ink2);
        t(c, &time(s.today), f(28., 600).em(-0.02), 16., 30., 200., 32., l.ink);
        if size == "l" {
            if s.fresh { end(c, "Measuring since today", plain, 128., 16., 200., 14., l.ink2); }
            let words = format!("Average {}", time(s.average));
            let wide = end(c, &words, plain, 160., 43., 168., 14., l.ink2);
            dashes(c, 328. - wide - 20., 49.5, 15., l.ink);
            Screen::week(c, l, &s);
            Screen::hours(c, x, l, &s, R::new(16., 158., 312., 58.));
        } else {
            let more = if s.fresh { t(c, "Measuring since today", plain, 16., 62., 132., 14., l.ink2); 14. } else { 0. };
            Screen::hours(c, x, l, &s, R::new(16., 70. + more, 132., 78. - more));
        }
        let (n, side) = Screen::rows(x);
        if n > 0 && s.apps.is_empty() { let y = if size == "m" { 74. } else { 227. }; t(c, "No Apps Yet", f(13., 500), if size == "m" { 168. } else { 16. }, y, 160., 16., l.ink2); }
        for (i, (name, target, seconds)) in s.apps.iter().take(n).enumerate() {
            let (part, used) = (if s.today > 0. { (seconds / s.today).min(1.) } else { 0. }, time(*seconds));
            let share = |c: &mut Canvas, b: R| { c.fill(b, 2., l.fill); if part > 0. { c.save(); c.clip(b, 2.); c.fill(R::new(b.x + b.w * (part - 1.), b.y, b.w, b.h), 2., tones.today); c.restore(); } };
            if size == "m" {
                let y = 16. + i as f32 * 44.;
                app(c, x, l, name, target, R::new(168., y + 12., side, side));
                let wide = end(c, &used, plain, 228., y + 10.5, 100., 16., l.ink2);
                t(c, name, f(12., 600), 196., y + 10.5, 124. - wide, 16., l.ink);
                share(c, R::new(196., y + 30.5, 132., 3.));
            } else {
                let y = 227. + i as f32 * 20.2;
                app(c, x, l, name, target, R::new(16., y + 1.1, side, side));
                t(c, name, f(12., 600), 42., y + 2.1, 138., 16., l.ink);
                share(c, R::new(188., y + 8.6, 84., 3.));
                end(c, &used, plain, 280., y + 2.1, 48., 16., l.ink2);
            }
        }
    }
    fn key(&self, x: &Ctx) -> u64 {
        let s = x.d.screen.as_ref().map(|s| (s.since.clone(), s.today.seconds / 60, s.today.hours.iter().map(|h| h / 30).collect::<Vec<_>>(), s.today.apps.iter().take(5).map(|a| (a.name.clone(), a.target.clone(), a.seconds / 60)).collect::<Vec<_>>(), s.week.iter().map(|w| (w.date.clone(), w.seconds / 60)).collect::<Vec<_>>()));
        hash(&(s, x.now.t.h, x.now.t.day(), x.d.settings.clock24))
    }
    /// The bar of the present hour. What was measured comes by itself, once a minute.
    fn next(&self, x: &Ctx) -> Option<i64> { let left = 60 * MIN - (i64::from(x.now.t.min) * 60 + i64::from(x.now.t.s)) * 1000; Some((after(x.now.ms, 1000) - 1000 + left).min(x.now.ms + DAY)) }
    fn wants(&self, x: &Ctx) -> Vec<Want> { let (n, side) = Screen::rows(x); x.d.screen.as_ref().and_then(read).map_or(vec![], |s| s.apps.iter().take(n).filter_map(|a| Screen::icon(x, &a.1, side)).collect()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vt_system::usage::Total;
    #[test]
    fn hours_and_their_labels() {
        let used = |l: &[usize]| (0..24).map(|h| if l.contains(&h) { 60. } else { 0. }).collect::<Vec<f32>>();
        assert_eq!((span(&used(&[8, 9, 14]), Some(14)), span(&used(&[23]), Some(23)), span(&used(&[]), Some(3)), span(&used(&[]), None), span(&used(&[6, 20]), Some(20))), ((8, 15), (16, 23), (3, 10), (8, 15), (6, 20)));
        assert_eq!((marks(8, 15, 132., 34.), marks(8, 15, 312., 34.), marks(6, 20, 132., 34.)), (vec![8, 12], vec![9, 12, 15], vec![8, 12, 16]));
        assert_eq!((time(59.), time(3540.), time(17_580.)), ("0m".into(), "59m".into(), "4h 53m".into()));
    }
    #[test]
    fn days_before_the_first_one_do_not_count() {
        let week = |s: [u32; 7]| s.iter().enumerate().map(|(i, s)| Total { date: format!("2026-12-{}", 16 + i), seconds: *s }).collect();
        let mut d = ScreenTime { since: Some("2026-12-21".into()), week: week([0, 0, 0, 0, 0, 3600, 7200]), ..Default::default() };
        d.today.seconds = 7200;
        let s = read(&d).unwrap();
        assert_eq!((s.average, s.week.iter().filter(|w| w.1).count(), s.fresh), (5400., 2, false));
        d.since = Some("2026-12-22".into());
        assert!(read(&d).unwrap().fresh);
        assert_eq!(read(&ScreenTime::default()), None);
    }
}
