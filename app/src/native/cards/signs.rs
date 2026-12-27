//! Line drawings of ui/widgets/signs.js that a card shows, on a field of 24.
use vt_draw::{Canvas, Colour, R};

pub fn draw(c: &mut Canvas, name: &str, r: R, k: Colour) {
    let r = c.snap(r);
    let (lines, dots) = match name {
        "screen" => ("M6.3 3.2h11.4M6.3 20.8h11.4M7.7 3.4v2.9c0 2.7 4.3 3.9 4.3 5.7s-4.3 3-4.3 5.7v2.9M16.3 3.4v2.9c0 2.7-4.3 3.9-4.3 5.7s4.3 3 4.3 5.7v2.9M10.2 17.7h3.6", &[][..]),
        _ => ("M9.4 6.7h10.6M9.4 12h10.6M9.4 17.3h10.6", &[(5., 6.7), (5., 12.), (5., 17.3)][..]),
    };
    c.svg_line(lines, 24., 24., r, 1.7, k);
    let one = r.w / 24.;
    for (x, y) in dots { c.circle(r.x + x * one, r.y + y * one, 1.5 * one, k); }
}
