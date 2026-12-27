//! Outlines for Direct2D: svg paths and the corner of a Mac. No Direct2D in here: a list of steps, so that it can be tested.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step { Move(P), Line(P), Curve(P, P, P), Arc { rx: f32, ry: f32, turn: f32, large: bool, clockwise: bool, to: P }, Close }
pub type P = (f32, f32);

/// The path language of svg. What cannot be read ends the path there, as in a browser.
pub fn parse(d: &str) -> Vec<Step> {
    let b = d.as_bytes();
    let (mut i, mut out) = (0, vec![]);
    let (mut at, mut start, mut cmd, mut last) = ((0f32, 0f32), (0f32, 0f32), 0u8, None::<(u8, P)>);
    let mut open = false;
    loop {
        while i < b.len() && (b[i].is_ascii_whitespace() || b[i] == b',') { i += 1; }
        if i >= b.len() { return out; }
        if b[i].is_ascii_alphabetic() { cmd = b[i]; i += 1; } else if matches!(cmd, 0 | b'Z' | b'z') { return out; }
        let (low, rel) = (cmd.to_ascii_lowercase(), cmd.is_ascii_lowercase());
        let mut a = [0f32; 7];
        let n = match low { b'm' | b'l' | b't' => 2, b'h' | b'v' => 1, b'c' => 6, b's' | b'q' => 4, b'a' => 7, b'z' => 0, _ => return out };
        for (j, v) in a.iter_mut().enumerate().take(n) {
            match number(b, &mut i, low == b'a' && (j == 3 || j == 4)) { Some(x) => *v = x, None => return out }
        }
        let o = if rel { at } else { (0., 0.) };
        let p = |j: usize| (a[j] + o.0, a[j + 1] + o.1);
        // A path that goes on after Z begins where the last one did.
        if !open && low != b'm' && low != b'z' { if out.is_empty() { return out; } out.push(Step::Move(at)); start = at; open = true; }
        let mirror = |kind: u8| match last { Some((k, c)) if k == kind => (2. * at.0 - c.0, 2. * at.1 - c.1), _ => at };
        let mut hold = None;
        match low {
            b'm' => { at = p(0); start = at; out.push(Step::Move(at)); open = true; cmd = if rel { b'l' } else { b'L' }; }
            b'l' => { at = p(0); out.push(Step::Line(at)); }
            b'h' => { at.0 = a[0] + o.0; out.push(Step::Line(at)); }
            b'v' => { at.1 = a[0] + o.1; out.push(Step::Line(at)); }
            b'c' => { hold = Some((b'c', p(2))); out.push(Step::Curve(p(0), p(2), p(4))); at = p(4); }
            b's' => { let c = mirror(b'c'); hold = Some((b'c', p(0))); out.push(Step::Curve(c, p(0), p(2))); at = p(2); }
            b'q' | b't' => {
                let (c, to) = if low == b'q' { (p(0), p(2)) } else { (mirror(b'q'), p(0)) };
                let third = |e: P| (e.0 + (c.0 - e.0) * 2. / 3., e.1 + (c.1 - e.1) * 2. / 3.);
                hold = Some((b'q', c)); out.push(Step::Curve(third(at), third(to), to)); at = to;
            }
            b'a' => { let to = p(5); if a[0] == 0. || a[1] == 0. { out.push(Step::Line(to)); } else { out.push(Step::Arc { rx: a[0].abs(), ry: a[1].abs(), turn: a[2], large: a[3] != 0., clockwise: a[4] != 0., to }); } at = to; }
            _ => { if open { out.push(Step::Close); } open = false; at = start; }
        }
        last = hold;
    }
}
fn number(b: &[u8], i: &mut usize, flag: bool) -> Option<f32> {
    while *i < b.len() && (b[*i].is_ascii_whitespace() || b[*i] == b',') { *i += 1; }
    let from = *i;
    if flag { *i += 1; return match b.get(from)? { b'0' => Some(0.), b'1' => Some(1.), _ => None }; }
    if matches!(b.get(*i), Some(b'+' | b'-')) { *i += 1; }
    let mut dot = false;
    while let Some(c) = b.get(*i) { match c { b'0'..=b'9' => {} b'.' if !dot => dot = true, _ => break } *i += 1; }
    if matches!(b.get(*i), Some(b'e' | b'E')) && b.get(*i + 1).is_some_and(|c| c.is_ascii_digit() || (matches!(c, b'+' | b'-') && b.get(*i + 2).is_some_and(u8::is_ascii_digit))) {
        *i += 2;
        while b.get(*i).is_some_and(u8::is_ascii_digit) { *i += 1; }
    }
    std::str::from_utf8(&b[from..*i]).ok()?.parse().ok()
}

/// Each corner is three curves, given as distances from the two edges in units of the radius: the outline of our icons (app/src/icons.rs, ui/dock.js).
const BENDS: [P; 10] = [(1.528665, 0.), (1.088493, 0.), (0.868407, 0.), (0.631494, 0.074911), (0.372824, 0.169060), (0.169060, 0.372824), (0.074911, 0.631494), (0., 0.868407), (0., 1.088493), (0., 1.528665)];
/// The same corner as a quarter of a circle: what is left when there is no room for more.
const ROUND: [P; 10] = [(1., 0.), (0.824, 0.), (0.6494, 0.0466), (0.5, 0.133975), (0.3474, 0.2221), (0.2221, 0.3474), (0.133975, 0.5), (0.0466, 0.6494), (0., 0.824), (0., 1.)];

/// A box with the continuous corners of a Mac.
pub fn mac(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Vec<Step> {
    let half = w.min(h) / 2.;
    let r = radius.clamp(0., half);
    // The curve begins 1.53 radii before the corner. Where the side is shorter it becomes a circle, step by step.
    let k = if r > 0. { ((half / r - 1.) / 0.528665).clamp(0., 1.) } else { 0. };
    let bend = |i: usize| ((ROUND[i].0 + (BENDS[i].0 - ROUND[i].0) * k) * r, (ROUND[i].1 + (BENDS[i].1 - ROUND[i].1) * k) * r);
    let (right, low) = (x + w, y + h);
    let place = |corner: usize, (a, b): P| match corner { 0 => (right - a, y + b), 1 => (right - a, low - b), 2 => (x + a, low - b), _ => (x + a, y + b) };
    let mut out = Vec::with_capacity(18);
    for corner in 0..4 {
        let p = |i: usize| place(corner, bend(if corner % 2 == 1 { 9 - i } else { i }));
        out.push(if corner == 0 { Step::Move(p(0)) } else { Step::Line(p(0)) });
        for c in 0..3 { out.push(Step::Curve(p(c * 3 + 1), p(c * 3 + 2), p(c * 3 + 3))); }
    }
    out.push(Step::Close);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reads_what_the_pages_write() {
        assert_eq!(parse("M4.5 3.5h8.5a1.25 1.25 0 0 1 1.25 1.25v6.5H3.5Z")[..3], [Step::Move((4.5, 3.5)), Step::Line((13., 3.5)), Step::Arc { rx: 1.25, ry: 1.25, turn: 0., large: false, clockwise: true, to: (14.25, 4.75) }]);
        // Numbers without a gap, flags without a gap, an exponent.
        assert_eq!(parse("M.5.5-1-1"), [Step::Move((0.5, 0.5)), Step::Line((-1., -1.))]);
        assert_eq!(parse("M0 0a1 1 0 01.5.5"), [Step::Move((0., 0.)), Step::Arc { rx: 1., ry: 1., turn: 0., large: false, clockwise: true, to: (0.5, 0.5) }]);
        assert_eq!(parse("M1e1 2E-1"), [Step::Move((10., 0.2))]);
        // After Z it goes on at the start of the last piece.
        assert_eq!(parse("M1 1h2v2zl5 5"), [Step::Move((1., 1.)), Step::Line((3., 1.)), Step::Line((3., 3.)), Step::Close, Step::Move((1., 1.)), Step::Line((6., 6.))]);
        assert_eq!(parse("M0 0C1 0 2 1 2 2S3 4 4 4")[2], Step::Curve((2., 3.), (3., 4.), (4., 4.)));
        assert_eq!(parse("10 10"), []);
        assert_eq!(parse("M1 1 L x"), [Step::Move((1., 1.))]);
    }
    #[test]
    fn the_corner_stays_in_its_box_and_becomes_a_circle() {
        for r in [0., 8., 20., 30., 50., 500.] {
            for s in mac(10., 20., 100., 60., r) {
                let all: Vec<P> = match s { Step::Move(p) | Step::Line(p) => vec![p], Step::Curve(a, b, c) => vec![a, b, c], _ => vec![] };
                for (x, y) in all { assert!((9.99..=110.01).contains(&x) && (19.99..=80.01).contains(&y), "{r} {x} {y}"); }
            }
        }
        // A capsule: the middle of the bend lies on the circle.
        let Step::Curve(.., p) = mac(0., 0., 100., 40., 20.)[1] else { panic!() };
        assert!((((p.0 - 80f32).powi(2) + (p.1 - 20f32).powi(2)).sqrt() - 20.).abs() < 0.05);
    }
}
