//! How the desktop looks: ui/desktop.css drawn with the kit. No window and no state of its own: the tests lay it beside the page.
use super::{model::{Edit, Model, Named}, places::Area};
use std::{collections::HashMap, ops::Range};
use vt_draw::{Align, Canvas, Colour, Font, Image, R};

/// `font: 450 12px/16px; letter-spacing: .02em`
pub const NAME: Font = Font::new(12., 450).em(0.02);
const LINE: f32 = 16.;
/// A name begins so far under the top of its place, below the picture.
const UNDER: f32 = 10.;

/// Colours of the settings; `forced`: of a contrast theme of Windows (canvas, text, highlight).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look { pub lit: Colour, pub tint: Colour, pub dark: bool, pub forced: Option<(Colour, Colour, Colour)> }
impl Look {
    fn ground(&self) -> Colour { Colour::hex(if self.dark { 0x2c2c2c } else { 0xf7f7f7 }) }
    fn ink(&self) -> Colour { if self.dark { Colour::WHITE } else { Colour::hex(0x15141a) } }
}
/// `photo`: what the file looks like, with round corners and a shadow; `page`: of a document. No image at all: a plain sheet.
#[derive(Clone, Default)]
pub struct Pic { pub image: Option<Image>, pub photo: bool, pub page: bool }

/// How one icon is marked.
#[derive(Clone, Copy, Default, Debug)]
pub struct Marks { pub sel: bool, pub ring: bool, pub drop: bool, pub dim: bool, pub writes: bool, pub away: bool }

pub fn tag_colour(name: &str) -> Colour {
    Colour::hex(match name.to_lowercase().as_str() { "red" => 0xf0584b, "orange" => 0xec9a40, "yellow" => 0xf0ca50, "green" => 0x6bc45f, "blue" => 0x4b98f6, "purple" => 0xb96bd8, _ => 0x98989d })
}
pub fn marks(m: &Model, p: &str) -> Marks {
    let sel = m.sel.iter().any(|s| s == p);
    let hidden = m.entry(p).is_some_and(|e| e.hidden);
    Marks { sel, ring: sel && m.keys && m.lead.as_deref() == Some(p), drop: m.over.as_deref() == Some(p), dim: hidden || m.cut.contains(p), writes: m.edit.as_ref().is_some_and(|e| e.path == p), away: m.away }
}

/// One icon with its name; x and y: the corner of its place, on a whole pixel. `halo`: how much shadow the words need, 0 to 1. `None`: its picture is on the way.
#[allow(clippy::too_many_arguments)]
pub fn cell(c: &mut Canvas, x: f32, y: f32, cell: f32, icon: f32, n: &Named, pic: Option<&Pic>, k: Marks, halo: f32, l: &Look) {
    c.save();
    c.translate(x, y);
    c.crisp(true);
    let box_ = R::new((cell - icon - 6.) / 2., 0., icon + 6., icon + 6.);
    let inner = box_.inset(3.);
    if k.dim { c.save(); c.fade(R::new(0., -4., cell, icon + 14.), 0.5); }
    let ground = |c: &mut Canvas, plain: Colour| c.fill(box_, 6., l.forced.map_or(plain, |f| f.0.a(plain.a)));
    if k.drop { ground(c, l.tint.a(0.34)); } else if k.sel { ground(c, Colour::BLACK.a(0.3)); }
    if let Some((_, _, high)) = l.forced { if k.sel { c.stroke_out(box_, 6., 2., high); } }
    else if k.ring { c.stroke_out(box_, 6., 3.5, Colour::BLACK.a(0.5)); c.stroke_out(box_, 6., 2., Colour::WHITE); }
    else if k.drop { c.stroke_out(box_, 6., 2.5, l.tint); }
    else if k.sel { c.stroke(box_, 6., 1., Colour::WHITE.a(0.1)); }
    match pic {
        None => {}
        Some(Pic { image: Some(i), photo: true, page }) => {
            // Its own size, but no more than 90 % of the room. Sizes count in 64ths of a pixel, as in the browser.
            let s = c.scale();
            let most = (icon * s * 0.9 * 64.).floor() / 64. / s;
            let f = (most / i.w().max(1) as f32).min(most / i.h().max(1) as f32).min(1.);
            let (w, h) = (i.w() as f32 * f, i.h() as f32 * f);
            let r = R::new(inner.x + (icon - w) / 2., inner.y + (icon - h) / 2., w, h);
            let round = if *page { 1.5 } else { 4. };
            c.shadow(r, round, 3., 1., Colour::BLACK.a(0.3));
            c.image_round(i, r, round, 1.);
        }
        Some(Pic { image: Some(i), .. }) => {
            let f = (icon / i.w().max(1) as f32).min(icon / i.h().max(1) as f32);
            let (w, h) = (i.w() as f32 * f, i.h() as f32 * f);
            c.image(i, R::new(inner.x + (icon - w) / 2., inner.y + (icon - h) / 2., w, h), 1.);
        }
        Some(Pic { image: None, .. }) => {
            let r = R::new(inner.x + icon * 0.2, inner.y + icon * 0.11, icon * 0.6, icon * 0.78);
            c.shadow(r, icon * 0.055, 3., 1., Colour::BLACK.a(0.3));
            c.gradient(r, icon * 0.055, 180., &[(0., Colour::WHITE), (1., Colour::hex(0xececf0))]);
        }
    }
    if k.dim { c.restore(); }
    if !k.writes { name(c, cell, icon + UNDER, n, k, halo, l); }
    c.restore();
}
fn dots_wide(n: usize) -> f32 { if n == 0 { 0. } else { 9. + 6. * n as f32 } }
fn name(c: &mut Canvas, cell: f32, top: f32, n: &Named, k: Marks, halo: f32, l: &Look) {
    let s = c.scale();
    let (ground, ink) = match (l.forced, k.sel || k.drop) {
        (Some((canvas, text, _)), false) => (Some(canvas), text),
        (Some((canvas, _, high)), true) => (Some(high), canvas),
        (None, true) if k.sel && k.away && !k.drop => (Some(Colour::hex(0xdcdcdf)), Colour::hex(0x1d1d1f)),
        (None, true) => (Some(l.lit), Colour::WHITE),
        (None, false) => (None, Colour::WHITE),
    };
    // The browser softens every letter by itself and lays them over each other: that is a little less than the whole line at once.
    let soft = Colour::BLACK.a((halo * 1.1).min(1.) * 0.92);
    for (i, line) in n.lines.iter().enumerate() {
        let dots = if i == 0 { &n.dots[..] } else { &[] };
        let (before, wide) = (dots_wide(dots.len()), c.measure(line, &NAME));
        let left = (((cell * s * 64.).floor() - ((before + 10. + wide) * s * 64.).ceil()) / 2.).floor().max(-1e6) / 64. / s;
        let y = top + LINE * i as f32;
        if let Some(g) = ground {
            // As high as the letters of the font reach, in whole pixels; without a choice there is 1 px more at the lower edge.
            let (up, down) = ((12. * s * 0.96875).round(), (12. * s * 0.2412109).round());
            let high = (up + down) / s + if k.sel { 0. } else { 1. };
            c.fill(R::new(left, y + ((LINE * s - up - down) / 2.).floor() / s, before + 10. + wide, high), 4., g);
        }
        for (j, d) in dots.iter().enumerate() {
            let r = R::new(left + 5. + 6. * j as f32, y + 2.5, 10., 10.);
            if j > 0 { let q = c.snap(r); c.crisp(false); c.fill(q.moved(-1., 0.), 5., Colour::WHITE.a(0.8)); c.crisp(true); }
            c.fill(r, 5., tag_colour(d));
        }
        let r = R::new(left + 5. + before, y, wide + 40., LINE);
        if ground.is_none() {
            if soft.a > 0. { let b = blur(8., s); for _ in 0..4 { c.text_shadow(line, &NAME, r, b, 1.5, soft, Align::Left); } }
            c.text_shadow(line, &NAME, r, 2.5, 1., Colour::BLACK.a(0.5), Align::Left);
        }
        c.text(line, &NAME, r, ink, Align::Left);
    }
}
/// The blur of the browser under words is made of three boxes in whole pixels, which are a little narrower than what the css asks for. The kit is exact, so it is told the real width.
fn blur(css: f32, s: f32) -> f32 {
    let sigma = css / 2. * s;
    if sigma <= 2. { return css; }
    let w = (sigma * 3. * std::f32::consts::TAU.sqrt() / 4. + 0.5).floor();
    let last = if w % 2. == 0. { w + 1. } else { w };
    ((2. * (w * w - 1.) + last * last - 1.) / 12.).sqrt() * 2. / s
}
/// What of the screen an icon can cover with its marks and shadows, from the corner of its place.
pub fn around(cell: f32, high: f32) -> R { R::new(-14., -6., cell + 28., high + 22.) }

/// Where the held one will stand; `r` is the place.
pub fn land(c: &mut Canvas, r: Area, l: &Look) {
    let r = R::new(r.x as f32 + 3., r.y as f32 - 2., r.w as f32 - 6., r.h as f32 - 2.);
    // Not on whole pixels, as in the page.
    if let Some((_, _, high)) = l.forced { return c.stroke(r, 12., 2., high); }
    c.stroke_out(r, 12., 1., Colour::BLACK.a(0.3));
    c.fill(r, 12., Colour::WHITE.a(0.14));
    c.stroke(r, 12., 1.5, Colour::WHITE.a(0.8));
}
pub fn lasso(c: &mut Canvas, r: Area, l: &Look) {
    let r = R::new(r.x as f32, r.y as f32, r.w as f32, r.h as f32);
    c.save();
    c.crisp(true);
    // The border is part of the box, so it is never smaller than that.
    let r = R { w: r.w.max(2.), h: r.h.max(2.), ..r };
    if l.forced.is_none() { c.stroke_out(r, 0., 0.5, Colour::BLACK.a(0.35)); }
    c.fill(r, 0., Colour::rgb(200, 200, 206).a(0.26));
    // One css px is one pixel of the screen up to a scale of 2, as the browser rounds the width of a border.
    c.stroke(r, 0., (c.scale().floor()).max(1.) / c.scale(), l.forced.map_or(Colour::WHITE.a(0.75), |f| f.2));
    c.restore();
}
/// "N more": more files than places. `over`: widgets on every place, so it lies on one of them.
#[allow(clippy::too_many_arguments)]
pub fn tile(c: &mut Canvas, x: f32, y: f32, cell: f32, high: f32, icon: f32, more: usize, over: bool, hot: bool, halo: f32, l: &Look) {
    c.save();
    c.translate(x, y);
    c.crisp(true);
    if over { c.fill(R::new(0., 0., cell, high), 12., Colour::rgb(28, 28, 30).a(0.92)); }
    let r = R::new((cell - icon - 6.) / 2., 0., icon + 6., icon + 6.);
    c.fill(r, 6., if hot { Colour::rgb(100, 100, 106).a(0.66) } else { Colour::rgb(122, 122, 128).a(0.5) });
    c.stroke(r, 6., 1., Colour::WHITE.a(0.3));
    for i in -1..=1 {
        let d = R::new(r.x + r.w / 2. - 2.5 + 9. * i as f32, r.h / 2. - 2.5, 5., 5.);
        c.shadow(d, 2.5, 2., 0., Colour::BLACK.a(0.5));
        c.fill(d, 2.5, Colour::WHITE);
    }
    let text = format!("{more} more");
    let wide = c.measure(&text, &NAME);
    name(c, cell, icon + UNDER, &Named { lines: vec![text], wide: vec![wide], ..Named::default() }, Marks::default(), halo, l);
    c.restore();
}

// ---------- the field for a new name ----------
/// The lines of the text as pieces of it, broken as a field of the browser with this room does it. The space at the end of a line hangs over the edge.
pub fn field_lines(c: &Canvas, text: &str, room: f32) -> Vec<Range<usize>> {
    let fits = |s: &str| c.measure(s.trim_end_matches(' '), &NAME) <= room;
    let mut out = Vec::new();
    let mut from = 0;
    for part in text.split_inclusive('\n') {
        let line = part.trim_end_matches(['\n', '\r']);
        let end = from + line.len();
        let ends: Vec<usize> = super::words::breaks(line).into_iter().map(|b| from + b).chain([end]).collect();
        let mut at = from;
        while !fits(&text[at..end]) {
            let mut to = ends.iter().copied().take_while(|b| *b < end).filter(|b| *b > at && fits(&text[at..*b])).last().unwrap_or(at);
            if to == at {
                // One word is too long for a line: it is cut where it has to be, but one letter always stands.
                for l in super::words::letters(&text[at..end]) { if to > at && !fits(&text[at..to + l.len()]) { break; } to += l.len(); }
                if to >= end { break; }
            }
            out.push(at..to);
            at = to;
        }
        out.push(at..end);
        from += part.len();
    }
    if out.is_empty() || text.ends_with('\n') { out.push(text.len()..text.len()); }
    out
}
/// Where the field stands: under the picture, as wide as its text needs. `cell`: the place of the icon.
pub fn field_at(c: &Canvas, text: &str, place: Area, icon: f32, screen_w: f32) -> R {
    let wide = (place.w as f32 + 14.).min((c.measure(text, &NAME).ceil() + 14.).max(44.));
    let high = (field_lines(c, text, wide - 10.).len() as f32 * LINE + 2.).clamp(18., 82.);
    R::new((screen_w - wide - 5.).min(place.x as f32 + (place.w as f32 - wide) / 2.).round(), place.y as f32 + icon + 9., wide, high)
}
/// How far the text is scrolled up, so that the caret shows when there are more than five lines.
pub fn field_top(lines: &[Range<usize>], caret: usize, high: f32) -> f32 {
    let line = lines.iter().rposition(|l| l.start <= caret).unwrap_or(0) as f32;
    ((line + 1.) * LINE + 2. - high).max(0.)
}
fn left_of(c: &Canvas, s: &str, r: R) -> f32 { r.x + (r.w - c.measure(s.trim_end_matches(' '), &NAME)).max(10.) / 2. }
/// `caret`: it shows in this half of its blinking.
pub fn field(c: &mut Canvas, e: &Edit, r: R, caret: bool, l: &Look) {
    c.save();
    // Moved by a transform, the field may stand between two pixels, and all in it with it: whole pixels count from its own corner.
    c.translate(r.x, r.y);
    let r = R { x: 0., y: 0., ..r };
    let (ground, ink, high) = match l.forced { Some((canvas, text, high)) => (canvas, text, high), None => (l.ground(), l.ink(), l.lit) };
    c.shadow(r, 4., 10., 3., Colour::BLACK.a(0.3));
    c.stroke_out(r, 4., (3. * c.scale()).floor() / c.scale(), l.forced.map_or(l.tint.a(0.8), |f| f.2)); // in whole pixels, as every line of css
    c.fill(r, 4., ground);
    c.clip(r, 4.);
    let lines = field_lines(c, &e.text, r.w - 10.);
    let up = field_top(&lines, e.to, r.h);
    let (a, z) = (e.from.min(e.to), e.from.max(e.to));
    for (i, line) in lines.iter().enumerate() {
        let (s, y) = (&e.text[line.clone()], r.y + 1. - up + LINE * i as f32);
        let x = left_of(c, s, r);
        let room = R::new(x, y, c.measure(s, &NAME) + 20., LINE);
        c.text(s, &NAME, room, ink, Align::Left);
        let (from, to) = (a.clamp(line.start, line.end), z.clamp(line.start, line.end));
        let at = |c: &Canvas, n: usize| x + c.measure(&e.text[line.start..n], &NAME);
        if a < z && from < to {
            // It goes on in the next line: a little more, as if there was a space.
            let more = if z > line.end { c.measure(" ", &NAME) } else { 0. };
            let (left, right) = (whole(at(c, from).into(), c.scale()), whole((at(c, to) + more).into(), c.scale()));
            let chosen = R::new(left, whole(y.into(), c.scale()), right - left, LINE);
            c.save();
            c.clip(chosen, 0.);
            c.fill(chosen, 0., high);
            c.text(s, &NAME, room, if l.forced.is_some() { ground } else { Colour::WHITE }, Align::Left);
            c.restore();
        }
        let last = i + 1 == lines.len() || e.to < lines[i + 1].start;
        if caret && a == z && e.to >= line.start && last && (i == 0 || e.to >= line.start) && lines[..i].iter().all(|b| b.start <= e.to) {
            let px = 1. / c.scale() * c.scale().floor().max(1.);
            c.fill(R::new(whole(at(c, e.to.min(line.end)).into(), c.scale()), y + 0.7, px, LINE - 1.4), 0., ink);
        }
    }
    c.restore();
}
/// Which letter of the text a point means.
pub fn field_hit(c: &Canvas, e: &Edit, r: R, x: f32, y: f32) -> usize {
    let lines = field_lines(c, &e.text, r.w - 10.);
    let i = ((y - r.y - 1. + field_top(&lines, e.to, r.h)) / LINE).floor().clamp(0., lines.len() as f32 - 1.) as usize;
    let line = lines[i].clone();
    let left = left_of(c, &e.text[line.clone()], r);
    let mut at = line.start;
    let mut best = (f32::INFINITY, at);
    let all = super::words::letters(&e.text[line.clone()]);
    for l in std::iter::once("").chain(all) {
        at += l.len();
        let d = (left + c.measure(&e.text[line.start..at], &NAME) - x).abs();
        if d < best.0 { best = (d, at); }
    }
    best.1
}

// ---------- all of it ----------
/// What there is besides the model: pictures by path, shadows by path, and "" for the tile.
#[derive(Default)]
pub struct View { pub pics: HashMap<String, Pic>, pub halo: HashMap<String, f32> }
/// To a whole pixel of the screen, or every icon and name gets soft.
pub fn whole(v: f64, k: f32) -> f32 { ((v * f64::from(k) + 0.5).floor() / f64::from(k)) as f32 }

/// The icons that lie in the part that is drawn now. `at`: where one is on its way to its place. Those in the hand have a window of their own.
pub fn icons(c: &mut Canvas, m: &Model, v: &View, l: &Look, at: &dyn Fn(&str) -> Option<(f32, f32)>) {
    let Some(g) = &m.g else { return };
    if let Some(r) = m.land { land(c, r, l); }
    let (cell_, high, icon, k) = (g.cell as f32, g.high as f32, g.icon as f32, c.scale());
    for (p, s) in m.place.iter() {
        if m.carry.as_ref().is_some_and(|h| h.cells.iter().any(|x| x == p)) { continue; }
        let r = g.rect(s);
        let (x, y) = at(p).unwrap_or((whole(r.x, k), whole(r.y, k)));
        if !c.sees(around(cell_, high).moved(x, y)) { continue; }
        let Some(n) = m.names.get(p) else { continue };
        cell(c, x, y, cell_, icon, n, v.pics.get(p), marks(m, p), v.halo.get(p).copied().unwrap_or(1.), l);
    }
}
