//! When the wallpaper moves, and how fast. No window and no chip in here; times are seconds of one clock.

// Numbers in a shader get coarse when the time grows for days. So the time of a scene runs for four hours, comes slowly to rest,
// and runs the same way back: always fine, and never a jump.
const LONG: f64 = 14400.0;
const TURN: f64 = 30.0;
pub fn tide(t: f64) -> f64 {
    let bend = |x: f64| if x < TURN { x * x / (2.0 * TURN) + TURN / 2.0 } else { x };
    let x = (t + 2.0 * TURN).rem_euclid(2.0 * LONG);
    let y = x.min(2.0 * LONG - x);
    (if y > LONG / 2.0 { LONG - bend(LONG - y) } else { bend(y) }) - 2.0 * TURN
}

/// From still to moving, and back unless `pause` is told otherwise.
pub const SLOW: f64 = 0.9;

/// Where a scene is: its second and its hour, and how it gets going and comes to rest.
#[derive(Debug, Clone, Copy)]
pub struct Pace { pub t: f64, pub hour: f64, rate: f64, goes: bool, slow: f64 }
impl Pace {
    pub fn new(t: f64, hour: f64) -> Pace { Pace { t, hour: hour.rem_euclid(24.0), rate: 0.0, goes: false, slow: SLOW } }
    pub fn moves(&self) -> bool { self.goes || self.rate > 0.0 }
    /// Of full speed, 0 to 1.
    pub fn speed(&self) -> f64 { self.rate * self.rate * (3.0 - 2.0 * self.rate) }
    pub fn pause(&mut self, seconds: f64) { (self.goes, self.slow) = (false, seconds.max(0.05)); }
    /// `now`: at full speed at once.
    pub fn resume(&mut self, now: bool) {
        self.goes = true;
        if now { self.rate = 1.0; }
    }
    pub fn seek(&mut self, t: f64, hour: Option<f64>) {
        self.t = t;
        if let Some(h) = hour { self.hour = h.rem_euclid(24.0); }
    }
    /// `dt` later. The hour of the picture follows the clock, but after a long rest it walks there: an hour in four seconds, no jump of the light.
    pub fn step(&mut self, dt: f64, clock: f64) {
        let dt = dt.max(0.0); // a turn may have begun before the last one was written down
        self.rate = if self.goes { (self.rate + dt / SLOW).min(1.0) } else { (self.rate - dt / self.slow).max(0.0) };
        let step = dt * self.speed();
        let far = (clock - self.hour + 36.0).rem_euclid(24.0) - 12.0;
        self.t += step;
        self.hour = (self.hour + far.clamp(-step / 4.0, step / 4.0)).rem_euclid(24.0);
    }
}

/// What wallpaper.rs says: `Now` there. `calm`: the user wants no animations in Windows.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Says { pub moving: bool, pub why: &'static str, pub rest: bool, pub flow: u64, pub at: Option<f64>, pub hour: Option<f64>, pub calm: bool }

/// A new still that often while a scene moves: the light goes with the hour, and the accent with the still. After a rest the light first
/// walks to the new hour, so never at once.
const AGAIN: f64 = 20.0 * 60.0;
const FIRST: f64 = 30.0;
/// So long it runs on after the lock screen before it stands still.
const REST: f64 = 3.0;
/// So long somebody may take until the end of the lock screen can be seen.
const OLD: f64 = 10.0;

#[derive(Debug, Default)]
pub struct Flow { says: Says, heard: bool, owed: Option<f64>, until: Option<f64>, still: Option<f64>, sent: f64 }
impl Flow {
    /// Where to begin or to jump to, when it was told to run on from somewhere.
    pub fn told(&mut self, s: Says, now: f64) -> Option<(f64, Option<f64>)> {
        let fresh = self.heard && s.flow != self.says.flow;
        (self.says, self.heard) = (s, true);
        if !fresh { return None; }
        self.owed = Some(now);
        s.at.map(|t| (t, s.hour))
    }
    /// While the lock screen goes away over it, it runs already.
    fn moves(&self) -> bool { (self.says.moving || (self.until.is_some() && self.says.why == "saver")) && !self.says.calm }
    /// Soon needed again: what it draws with is kept.
    pub fn warm(&self) -> bool { self.says.why == "saver" }

    /// After every change: moves or rests, as things are now.
    pub fn go(&mut self, now: f64, p: &mut Pace) {
        self.still = None;
        if let Some(since) = self.owed { // the lock screen went: a few seconds of movement from its moment on, as soon as somebody can see it
            let (old, free) = (now - since > OLD, self.says.moving || self.says.why == "saver");
            if old || free { self.owed = None; }
            if free && !old && !self.says.calm {
                self.until = Some(now + REST);
                p.resume(true);
                if self.says.rest { p.pause(REST - 0.2); }
            }
        }
        if self.says.rest {
            if self.until.is_none() || !self.moves() {
                self.until = None;
                p.pause(SLOW);
            }
            return;
        }
        if self.moves() { p.resume(false) } else { p.pause(SLOW) }
        if self.until.is_none() && self.moves() { self.still = Some((now + FIRST).max(self.sent + AGAIN)); }
    }

    /// When `look` wants to be asked again.
    pub fn next(&self) -> Option<f64> { self.until.or(self.still) }
    /// True: a new still is due.
    pub fn look(&mut self, now: f64, p: &mut Pace) -> bool {
        if self.until.is_some_and(|u| now >= u) {
            self.until = None;
            self.go(now, p);
            return self.says.rest && now - self.sent > AGAIN;
        }
        if self.still.is_some_and(|s| now >= s) {
            self.still = Some(now + AGAIN);
            return true;
        }
        false
    }
    pub fn sent(&mut self, now: f64) { self.sent = now; }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: Says = Says { moving: true, why: "", rest: false, flow: 0, at: None, hour: None, calm: false };
    /// Runs for so long at 30 pictures a second, and says how far the scene came.
    fn run(f: &mut Flow, p: &mut Pace, now: &mut f64, seconds: f64) -> f64 {
        let (from, end) = (p.t, *now + seconds);
        while *now < end {
            *now += 1.0 / 30.0;
            f.look(*now, p);
            if p.moves() { p.step(1.0 / 30.0, 12.0); }
        }
        p.t - from
    }

    #[test]
    fn the_time_goes_for_hours_and_comes_back_without_a_jump() {
        assert!((tide(20.0) - 20.0).abs() < 1e-9 && (tide(20.0 + 2.0 * LONG) - 20.0).abs() < 1e-9);
        let mut last = tide(0.0);
        for i in 1..(2 * LONG as usize) {
            let t = tide(i as f64);
            assert!((t - last).abs() <= 1.0 + 1e-9 && (-2.0 * TURN..=LONG).contains(&t), "at {i}: {last} {t}");
            last = t;
        }
    }

    #[test]
    fn it_starts_and_stops_softly() {
        let (mut f, mut p, mut now) = (Flow::default(), Pace::new(20.0, 12.0), 100.0);
        assert_eq!(f.told(S, now), None);
        f.go(now, &mut p);
        assert!((0.2..0.7).contains(&run(&mut f, &mut p, &mut now, 1.0)), "half as far in the first second");
        assert!((run(&mut f, &mut p, &mut now, 10.0) - 10.0).abs() < 0.1);
        f.told(Says { moving: false, why: "covered", ..S }, now);
        f.go(now, &mut p);
        assert!((0.2..0.7).contains(&run(&mut f, &mut p, &mut now, 2.0)) && !p.moves());
        assert_eq!(run(&mut f, &mut p, &mut now, 5.0), 0.0);
        f.told(Says { calm: true, ..S }, now);
        f.go(now, &mut p);
        assert!(!p.moves(), "no animations are wanted");
    }

    #[test]
    fn after_a_rest_the_light_walks_to_the_hour() {
        let mut p = Pace::new(0.0, 23.0);
        p.resume(true);
        let mut last = p.hour;
        for _ in 0..30 * 7 { p.step(1.0 / 30.0, 1.0); assert!((p.hour - last).rem_euclid(24.0) < 0.01); last = p.hour; }
        assert!((p.hour - 0.75).abs() < 0.01, "over midnight, an hour in four seconds: {}", p.hour);
        for _ in 0..30 * 7 { p.step(1.0 / 30.0, 1.0); }
        assert!((p.hour - 1.0).abs() < 1e-6);
    }

    #[test]
    fn after_the_lock_screen_it_runs_on_for_three_seconds() {
        let rests = Says { rest: true, ..S };
        let (mut f, mut p, mut now) = (Flow::default(), Pace::new(20.0, 12.0), 100.0);
        f.told(rests, now);
        f.go(now, &mut p);
        assert_eq!(run(&mut f, &mut p, &mut now, 3.0), 0.0, "it only moves after the lock screen");
        assert!(f.told(Says { moving: false, why: "saver", ..rests }, now).is_none() && f.warm());
        let begin = f.told(Says { moving: false, why: "saver", flow: 1, at: Some(500.0), hour: Some(9.0), ..rests }, now);
        assert_eq!(begin, Some((500.0, Some(9.0))));
        p.seek(500.0, Some(9.0));
        f.go(now, &mut p);
        let far = run(&mut f, &mut p, &mut now, 5.0);
        assert!((1.0..2.5).contains(&far) && !p.moves(), "from full speed to rest: {far}");
        // Windows' own lock: it waits until somebody can see it, but not for ever.
        for (later, runs) in [(5.0, true), (11.0, false)] {
            let flow = 2 + runs as u64;
            f.told(Says { moving: false, why: "locked", flow, ..rests }, now);
            f.go(now, &mut p);
            assert_eq!(run(&mut f, &mut p, &mut now, later), 0.0);
            f.told(Says { flow, ..rests }, now);
            f.go(now, &mut p);
            assert_eq!(run(&mut f, &mut p, &mut now, 5.0) > 1.0, runs, "after {later} s");
        }
    }

    #[test]
    fn a_still_every_twenty_minutes_and_never_at_once() {
        let (mut f, mut p) = (Flow::default(), Pace::new(0.0, 12.0));
        f.sent(0.0);
        f.told(S, 0.0);
        f.go(0.0, &mut p);
        assert_eq!(f.next(), Some(AGAIN));
        assert!(!f.look(AGAIN - 1.0, &mut p) && f.look(AGAIN, &mut p) && !f.look(AGAIN + 1.0, &mut p));
        f.go(5000.0, &mut p); // after a long rest
        assert_eq!(f.next(), Some(5000.0 + FIRST));
        f.told(Says { moving: false, why: "covered", ..S }, 5001.0);
        f.go(5001.0, &mut p);
        assert_eq!(f.next(), None, "idle means idle");
    }
}
