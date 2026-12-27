//! A value on its way to another, as a transition of css. Times in ms, as `Face::paint` gets them.

/// `cubic-bezier(x1, y1, x2, y2)` at `t` (0 to 1).
pub fn curve([x1, y1, x2, y2]: [f32; 4], t: f32) -> f32 {
    if t <= 0. || t >= 1. { return t.clamp(0., 1.); }
    let at = |a: f32, b: f32, s: f32| { let r = 1. - s; 3. * r * r * s * a + 3. * r * s * s * b + s * s * s };
    let (mut low, mut high) = (0., 1.);
    for _ in 0..20 { let mid = (low + high) / 2.; if at(x1, x2, mid) < t { low = mid } else { high = mid } }
    at(y1, y2, (low + high) / 2.)
}
/// `--ease` of ui/tokens.css.
pub const EASE: [f32; 4] = [0.2, 0.8, 0.2, 1.];
/// `ease`, when css says nothing.
pub const USUAL: [f32; 4] = [0.25, 0.1, 0.25, 1.];
pub const EVEN: [f32; 4] = [0., 0., 1., 1.];

#[derive(Clone, Copy, Debug)]
pub struct Move { from: f32, to: f32, since: f64, ms: f64, how: [f32; 4] }
impl Move {
    pub const fn at(v: f32) -> Move { Move { from: v, to: v, since: 0., ms: 0., how: EVEN } }
    pub fn now(&self, now: f64) -> f32 {
        if self.ms <= 0. || now >= self.since + self.ms { return self.to; }
        self.from + (self.to - self.from) * curve(self.how, ((now - self.since) / self.ms) as f32)
    }
    pub fn runs(&self, now: f64) -> bool { self.ms > 0. && now < self.since + self.ms }
    pub fn goal(&self) -> f32 { self.to }
    /// From where it is now. On its way back it needs only the part of the time that it has come, as in the browser. `ms` 0: at once.
    pub fn go(&mut self, to: f32, now: f64, ms: f64, how: [f32; 4]) {
        if to == self.to { return; }
        let (from, whole) = (self.now(now), (self.to - self.from).abs());
        let part = if self.runs(now) && to == self.from && whole > 0. { ((from - to).abs() / whole) as f64 } else { 1. };
        *self = Move { from, to, since: now, ms: ms * part, how };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_curves_of_css() {
        for how in [EASE, USUAL, EVEN] { assert_eq!((curve(how, 0.), curve(how, 1.)), (0., 1.)); for i in 0..20 { assert!(curve(how, i as f32 / 20.) <= curve(how, (i + 1) as f32 / 20.)); } }
        assert!((curve(EVEN, 0.3) - 0.3).abs() < 1e-3 && (curve(USUAL, 0.5) - 0.8024).abs() < 1e-3);
    }
    #[test]
    fn there_and_back() {
        let mut m = Move::at(0.);
        assert!(!m.runs(5.));
        m.go(1., 100., 160., EVEN);
        assert!((m.now(180.) - 0.5).abs() < 1e-3 && m.runs(180.) && m.now(260.) == 1. && !m.runs(260.));
        m.go(1., 180., 160., EVEN);
        assert!((m.now(220.) - 0.75).abs() < 1e-3, "the same goal does not begin anew");
        m.go(0., 220., 260., EVEN);
        assert!((m.now(220.) - 0.75).abs() < 1e-3 && m.runs(414.) && !m.runs(416.), "a part of the way, a part of the time");
        m.go(1., 500., 0., EVEN);
        assert_eq!(m.now(500.), 1.);
    }
}
