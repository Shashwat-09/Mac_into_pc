//! What fits into the bar, and where: `layout` in ui/menubar.js with the sizes of ui/menubar.css. All in css px.
use super::lists::View;
use vt_draw::R;

pub const BAR: f32 = 34.;
/// Free at the two ends of the bar.
const ENDS: (f64, f64) = (9., 10.);
const AIR: f64 = 8.;
/// So many tray icons stand in the bar; all of them are in the menu behind the arrow.
pub const TRAY_MAX: usize = 4;
const LOGO: f64 = 35.;
const SIGN: f64 = 40.;
const TRAY: f64 = 30.;
const MORE: f64 = 22.;
/// The widest the name of the app may be, with its air; and while a sentence stands beside it.
const APP: (f64, f64) = (240., 120.);
/// The air at both ends of a title.
pub const PAD: f64 = 10.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Part { Logo, App, Note, Menu(View), Media, Numbers, Weather, Tray(usize), More, Moon, Battery, Wifi, Search, Control, Clock }
impl Part {
    pub fn left(self) -> bool { matches!(self, Part::Logo | Part::App | Part::Note | Part::Menu(_)) }
}

/// What there is to show, and how wide it is with the air around it. `app`, `note`, `numbers`, `weather`, `percent`, `clock`: measured.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Want {
    pub whole: f64,
    pub app: f64,
    pub note: Option<f64>,
    pub menus: Vec<(View, f64)>,
    pub media: bool,
    pub numbers: Option<f64>,
    pub weather: Option<f64>,
    /// All that there are, 0 while they are switched off.
    pub tray: usize,
    /// Do Not Disturb is on.
    pub moon: bool,
    /// None: this PC has none. `percent`: only the figures.
    pub battery: bool,
    pub percent: Option<f64>,
    pub wifi: bool,
    pub clock: f64,
    /// The middle belongs to Atlas: from where on, and how wide.
    pub gap: Option<(f64, f64)>,
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    pub parts: Vec<(Part, R)>,
    /// From where to where the two sides reach: x and width.
    pub left: (f64, f64), pub right: (f64, f64),
    /// The figures of the battery had room.
    pub percent: bool,
}
impl Plan {
    pub fn of(&self, p: Part) -> Option<R> { self.parts.iter().find(|q| q.0 == p).map(|q| q.1) }
    pub fn at(&self, x: f32, y: f32) -> Option<Part> { self.parts.iter().find(|q| q.1.has(x, y)).map(|q| q.0) }
}

/// The width of a box as a page tells it: from one whole px to another.
fn whole(x: f64, w: f64) -> f64 { (x + w).round() - x.round() }
/// `offsetWidth` of the right side, which ends at a whole px.
fn right_wide(w: f64) -> f64 { -whole(0., -w) }
fn battery(percent: Option<f64>) -> f64 { (14. + 26. + percent.map_or(0., |p| p + 5.)).max(SIGN) }

/// `overfull`: the sentence needs more than two lines, or is cut, when it is so wide.
pub fn plan(w: &Want, overfull: impl Fn(f64) -> bool) -> Plan {
    // ---------- what goes, in the order of DESIGN.md: at the right from the left, at the left from the right ----------
    let (mut media, mut numbers, mut weather, mut percent) = (w.media, w.numbers, w.weather, w.percent.filter(|_| w.battery));
    let (mut tray, mut more) = (w.tray.min(TRAY_MAX), w.tray > TRAY_MAX);
    let (mut moon, mut bat, mut wifi, mut search, mut control) = (w.moon, w.battery, w.wifi, true, true);
    macro_rules! wide { () => {
        right_wide(if media { SIGN } else { 0. } + numbers.unwrap_or(0.) + weather.unwrap_or(0.) + tray as f64 * TRAY + if more { MORE } else { 0. } + if bat { battery(percent) } else { 0. }
            + [moon, wifi, search, control].iter().filter(|b| **b).count() as f64 * SIGN + w.clock)
    } }
    let app_most = if w.note.is_some() { APP.1 } else { APP.0 };
    let (mut app, mut menus) = (Some(w.app.min(app_most)), if w.note.is_some() { vec![] } else { w.menus.clone() });
    let left_wide = |app: Option<f64>, menus: &[(View, f64)]| whole(0., LOGO + app.unwrap_or(0.) + w.note.unwrap_or(0.) + menus.iter().map(|m| m.1).sum::<f64>());
    // Without Atlas the menus go before the signs, as on the Mac.
    let free = |used: f64| w.whole - used - 2. * AIR;
    let least = LOGO + 60.;
    let room_r = match w.gap { Some((x, wide)) => w.whole - (x + wide + AIR), None => free(least.max(left_wide(app, &menus))) };
    for step in 0..5 {
        if wide!() <= room_r { break; }
        match step {
            0 => media = false,
            1 => if w.tray > 0 { (tray, more) = (0, true) },
            2 => weather = None,
            3 => numbers = None,
            _ => percent = None,
        }
    }
    // The numbers are wide: without them there may be room for the weather again.
    if weather.is_none() && w.weather.is_some() { weather = w.weather; if wide!() > room_r { weather = None; } }
    let room_l = match w.gap { Some((x, _)) => x - AIR, None => free(wide!()) }.max(0.);
    while !menus.is_empty() && left_wide(app, &menus) > room_l { menus.pop(); }
    // Only one of the two gives way: the name of the app, or the sentence beside it.
    let note_wide = |app: Option<f64>| w.note.map(|n| n.min(room_l - LOGO - app.unwrap_or(0.)).max(2. * PAD));
    // A sentence is read whole: when two lines are not enough, the app name makes room as well.
    if note_wide(app).is_some_and(|n| overfull(n - 2. * PAD)) { app = None; }
    let note = note_wide(app);
    if w.note.is_none() { app = app.map(|a| a.min(room_l - LOGO - menus.iter().map(|m| m.1).sum::<f64>()).max(2. * PAD)); }
    // Hardly any room at all: what one can also reach another way.
    let room = if w.gap.is_some() { room_r } else { free(least) };
    for step in 0..6 {
        if wide!() <= room { break; }
        match step { 0 => more = false, 1 => moon = false, 2 => bat = false, 3 => wifi = false, 4 => search = false, _ => control = false }
    }

    // ---------- where the rest stands ----------
    let mut p = Plan { percent: bat && percent.is_some(), ..Plan::default() };
    let mut x = ENDS.0;
    let put = |parts: &mut Vec<(Part, R)>, x: &mut f64, part: Part, w: f64| { parts.push((part, R::new(*x as f32, 0., w as f32, BAR))); *x += w; };
    put(&mut p.parts, &mut x, Part::Logo, LOGO);
    if let Some(a) = app { put(&mut p.parts, &mut x, Part::App, a); }
    if let Some(n) = note { put(&mut p.parts, &mut x, Part::Note, n); }
    for (v, w) in menus { put(&mut p.parts, &mut x, Part::Menu(v), w); }
    p.left = (ENDS.0, (x - ENDS.0).min(room_l.max(LOGO)));
    let mut all = vec![];
    if media { all.push((Part::Media, SIGN)); }
    all.extend(numbers.map(|n| (Part::Numbers, n)));
    all.extend(weather.map(|n| (Part::Weather, n)));
    all.extend((0..tray).map(|i| (Part::Tray(i), TRAY)));
    if more { all.push((Part::More, MORE)); }
    if moon { all.push((Part::Moon, SIGN)); }
    if bat { all.push((Part::Battery, battery(percent))); }
    for (there, part) in [(wifi, Part::Wifi), (search, Part::Search), (control, Part::Control)] { if there { all.push((part, SIGN)); } }
    all.push((Part::Clock, w.clock));
    let wide: f64 = all.iter().map(|a| a.1).sum();
    x = (w.whole - ENDS.1 - wide).max(p.left.0 + p.left.1);
    p.right = (x, wide);
    for (part, w) in all { put(&mut p.parts, &mut x, part, w); }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    fn want() -> Want {
        Want {
            whole: 1707., app: 60., menus: [View::File, View::Edit, View::View, View::Window, View::Help].map(|v| (v, 50.)).to_vec(), media: true, numbers: Some(120.), weather: Some(60.), tray: 5,
            battery: true, percent: Some(27.), wifi: true, clock: 140., ..Want::default()
        }
    }
    fn names(w: &Want) -> Vec<Part> { plan(w, |_| false).parts.iter().map(|p| p.0).collect() }

    #[test]
    fn all_of_it_when_there_is_room() {
        let p = plan(&want(), |_| false);
        assert_eq!(p.parts.len(), 1 + 1 + 5 + 3 + 4 + 1 + 5);
        assert_eq!((p.left, p.parts[0].1, p.percent), ((9., 345.), R::new(9., 0., 35., 34.), true));
        assert_eq!(p.right.0 + p.right.1, 1697.);
        for w in p.parts.windows(2) { if w[0].0.left() == w[1].0.left() { assert!((w[0].1.right() - w[1].1.x).abs() < 1e-3); } }
        assert_eq!((p.at(20., 5.), p.at(700., 5.)), (Some(Part::Logo), None));
    }

    #[test]
    fn what_goes_and_in_which_order() {
        use Part::*;
        // The right side needs 747: 40 + 120 + 60 + 120 + 22 + 72 + 120 + 140 = 694 with all of it.
        let right = |room: f64| { let w = Want { gap: Some((900., 1707. - 900. - AIR - room)), ..want() }; names(&w).into_iter().filter(|p| !p.left()).collect::<Vec<_>>() };
        let has = |room: f64| { let r = right(room); [Media, Numbers, Weather, Tray(0), More, Battery, Wifi, Search, Control].map(|p| r.contains(&p)) };
        assert_eq!(has(694.), [true; 9]);
        assert_eq!(has(693.), [false, true, true, true, true, true, true, true, true], "first what plays");
        assert_eq!(has(653.), [false, true, true, false, true, true, true, true, true], "then the icons, into their menu");
        assert_eq!(has(533.), [false, true, false, false, true, true, true, true, true], "then the weather");
        assert_eq!(has(473.), [false, false, true, false, true, true, true, true, true], "without the numbers there is room for it again");
        assert_eq!(has(321.), [false, false, false, false, false, true, true, true, true]);
        assert_eq!(has(150.), [false; 9]);
        // At the left the menus go from the right. The name of the app is only cut.
        let left = |x: f64| plan(&Want { gap: Some((x, 300.)), ..want() }, |_| false);
        assert_eq!(left(353.).parts.iter().filter(|p| matches!(p.0, Menu(_))).count(), 5);
        assert_eq!(left(352.).parts.iter().filter(|p| matches!(p.0, Menu(_))).count(), 4);
        let small = left(83.);
        assert_eq!((small.of(App).map(|r| r.w), small.of(Menu(View::File))), (Some(40.), None));
        assert_eq!(plan(&Want { app: 500., ..want() }, |_| false).of(App).map(|r| r.w), Some(240.));
    }

    #[test]
    fn the_moon_stands_left_of_the_battery_only_while_it_is_quiet() {
        let (without, with) = (want(), Want { moon: true, ..want() });
        let (a, b) = (names(&without), names(&with));
        assert!(!a.contains(&Part::Moon) && b.iter().filter(|p| **p != Part::Moon).eq(&a), "nothing else is another one");
        assert_eq!(b.iter().position(|p| *p == Part::Moon).map(|i| b[i + 1]), Some(Part::Battery));
        let (p, q) = (plan(&without, |_| false), plan(&with, |_| false));
        assert_eq!((q.right.1 - p.right.1, q.of(Part::Moon).map(|r| r.w), q.of(Part::Clock)), (40., Some(40.), p.of(Part::Clock)), "it takes its room at the left");
        assert!(names(&Want { battery: false, percent: None, ..with.clone() }).contains(&Part::Moon), "also without a battery");
        // It folds away before the battery does, and after the arrow of the icons. Without all that goes first 22 + 40 + 40 + 120 + 140 = 362 are needed.
        let has = |room: f64| { let r = names(&Want { gap: Some((900., 1707. - 900. - AIR - room)), percent: None, ..with.clone() }); [Part::More, Part::Moon, Part::Battery].map(|p| r.contains(&p)) };
        assert_eq!([has(362.), has(361.), has(340.), has(339.)], [[true, true, true], [false, true, true], [false, true, true], [false, false, true]]);
    }

    #[test]
    fn a_sentence_takes_the_place_of_the_menus() {
        let w = Want { note: Some(300.), app: 200., ..want() };
        let p = plan(&w, |_| false);
        assert_eq!((p.of(Part::App).map(|r| r.w), p.of(Part::Note).map(|r| r.w), p.of(Part::Menu(View::File))), (Some(120.), Some(300.), None));
        let tight = plan(&Want { gap: Some((308., 300.)), ..w.clone() }, |wide| wide < 200.);
        assert_eq!((tight.of(Part::App), tight.of(Part::Note).map(|r| r.w)), (None, Some(265.)), "the name goes when two lines are not enough");
    }
}
