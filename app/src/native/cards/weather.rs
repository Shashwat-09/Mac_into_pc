//! The weather of the chosen place: now, in the next hours, in five days. After ui/widgets/faces/weather.js, sky.js and time.css.
use super::{kit::*, time::after, when::{self, Wall, DAY, MIN}};
use vt_draw::{Align, Canvas, Colour, Font, Name, Role, R};
use vt_search::weather::{Day, Hour, Weather as Told};

const HOURS: usize = 6;
const FEW: usize = 5;
/// An older reading does not know what the sky does now.
const OLD: i64 = 3 * 3_600_000;

// ---------- the sky: small filled signs in their own colours, on a field of 24 ----------
const SUN: Colour = Colour::hex(0xffd429);
const RAIN: Colour = Colour::hex(0xa5dcff);
const CLOUD: &str = "M7.1 19.5a4.6 4.6 0 0 1-.7-9.14 6.1 6.1 0 0 1 11.7-1.3 5.25 5.25 0 0 1-.6 10.44z";
const HIGH: &str = "M7.1 15.5a4.3 4.3 0 0 1-.6-8.55 5.9 5.9 0 0 1 11.3-1.2 4.9 4.9 0 0 1-.5 9.75z";
const LOW: &str = "M7.3 20.5a4.1 4.1 0 0 1-.6-8.15 5.5 5.5 0 0 1 10.55-1.15 4.7 4.7 0 0 1-.5 9.3z";
const MOON: &str = "M18.8 15.3A8 8 0 1 1 9.9 4.3a6.9 6.9 0 0 0 8.9 11z";
const STARS: &str = "M17.2 3.8l.85 2.15 2.15.85-2.15.85-.85 2.15-.85-2.15-2.15-.85 2.15-.85zM21 9.8l.5 1.2 1.2.5-1.2.5-.5 1.2-.5-1.2-1.2-.5 1.2-.5z";
const HALF_MOON: &str = "M21.8 11.3a5.4 5.4 0 1 1-6-7.5 4.7 4.7 0 0 0 6 7.5z";
const FLASH: &str = "M13.3 12.8l-4.2 5.5h2.9l-1.1 4.7 4.4-5.9h-2.9z";
/// "sun", "moon", "sunCloud", "moonCloud", "cloud", "fog", "rain", "snow", "storm"
fn shape(code: u8, day: bool) -> &'static str {
    match code { 0 | 1 => if day { "sun" } else { "moon" }, 2 => if day { "sunCloud" } else { "moonCloud" }, 45 | 48 => "fog", 95.. => "storm", 71..=77 | 85 | 86 => "snow", 51.. => "rain", _ => "cloud" }
}
fn sun(c: &mut Canvas, l: &Look, b: R, x: f32, y: f32, r: f32) {
    let k = b.w / 24.;
    c.circle(b.x + x * k, b.y + y * k, r * k, l.g(SUN));
    let mut d = String::new();
    for i in 0..8 {
        let (s, z) = (i as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
        d += &format!("M{:.2} {:.2}L{:.2} {:.2}", x + r * 1.62 * s, y - r * 1.62 * z, x + r * 2.14 * s, y - r * 2.14 * z);
    }
    c.svg_line(&d, 24., 24., b, r * 0.4, l.g(SUN));
}
pub fn sky(c: &mut Canvas, l: &Look, code: u8, day: bool, x: f32, y: f32, size: f32) {
    let b = c.snap(R::new(x, y, size, size));
    let fill = |c: &mut Canvas, d: &str, k: Colour| c.svg(d, 24., 24., b, l.g(k));
    let line = |c: &mut Canvas, d: &str, k: Colour| c.svg_line(d, 24., 24., b, 1.9, l.g(k));
    match shape(code, day) {
        "sun" => sun(c, l, b, 12., 12., 4.7),
        "moon" => { fill(c, MOON, WHITE); fill(c, STARS, WHITE); }
        "sunCloud" => { sun(c, l, b, 16.2, 8., 3.4); fill(c, LOW, WHITE); }
        "moonCloud" => { fill(c, HALF_MOON, Colour::hex(0xdfe4ff)); fill(c, LOW, WHITE); }
        "cloud" => fill(c, CLOUD, WHITE),
        "fog" => { fill(c, HIGH, WHITE); line(c, "M5 18.7h11M8.5 22h10.5", WHITE.a(0.85)); }
        "rain" => { fill(c, HIGH, WHITE); line(c, "M8.3 18.4l-1 3M12.7 18.4l-1 3M17.1 18.4l-1 3", RAIN); }
        "snow" => { fill(c, HIGH, WHITE); line(c, "M7.5 18.6h.01M12 18.6h.01M16.5 18.6h.01M9.75 21.9h.01M14.25 21.9h.01", WHITE); }
        _ => { fill(c, HIGH, WHITE); fill(c, FLASH, SUN); c.svg_line(FLASH, 24., 24., b, 0.7, l.g(Colour::hex(0x5b6b80))); }
    }
}
/// The line drawing of ui/weather-icons.js that stands for the weather itself.
const LINES: &str = "M9.5 20a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 18.5 20ZM5.6 11.1a3.6 3.6 0 1 1 5.6-4.1M8 1.6v1.2M1.6 8h1.2M3.5 3.5l.85.85M12.5 3.5l-.85.85";

fn name(code: u8, day: bool) -> &'static str {
    match code {
        0 => if day { "Sunny" } else { "Clear" }, 1 => if day { "Mostly Sunny" } else { "Mostly Clear" }, 2 => "Partly Cloudy", 3 => "Cloudy", 45 => "Fog", 48 => "Freezing Fog", 51 => "Light Drizzle", 53 => "Drizzle", 55 => "Heavy Drizzle",
        56 | 57 => "Freezing Drizzle", 61 => "Light Rain", 63 => "Rain", 65 => "Heavy Rain", 66 | 67 => "Freezing Rain", 71 => "Light Snow", 73 => "Snow", 75 => "Heavy Snow", 77 => "Snow Grains", 80 => "Light Showers", 81 => "Showers",
        82 => "Heavy Showers", 85 => "Snow Showers", 86 => "Heavy Snow Showers", 95 => "Thunderstorm", 96 | 99 => "Thunderstorm With Hail", _ => "Unknown",
    }
}

// ---------- what is true at this moment ----------
#[derive(Debug, Clone, PartialEq)]
struct Read { old: bool, date: String, hour: String, temp: f32, code: u8, day: bool, hours: Vec<Hour>, days: Vec<Day>, today: Option<Day> }
/// An old reading does not know what the sky does now: then the forecast for this hour speaks.
fn read(w: &Told, ms: i64) -> Read {
    let hour = when::time_in(&w.place.zone, ms).map_or(String::new(), |t| format!("{}T{:02}", t.iso(), t.h));
    let ahead: Vec<&Hour> = w.hours.iter().filter(|h| h.time.get(..13).unwrap_or(&h.time) >= hour.as_str()).collect();
    let date = if !hour.is_empty() { hour[..10].to_owned() } else { w.hours.first().map(|h| &h.time).or(w.days.first().map(|d| &d.date)).and_then(|t| t.get(..10)).unwrap_or_default().to_owned() };
    let days: Vec<Day> = w.days.iter().filter(|d| d.date >= date).cloned().collect();
    let old = ms - w.at * 1000 >= OLD;
    let (temp, code, day) = ahead.first().filter(|_| old).map_or((w.temp, w.code, w.day), |h| (h.temp, h.code, h.day));
    Read { old, temp, code, day, hours: ahead.into_iter().take(HOURS).cloned().collect(), today: days.iter().find(|d| d.date == date).cloned(), days: days.into_iter().take(FEW).collect(), date, hour }
}
/// From cold to hot, as light as the white of the bars' line needs. Only a help: place and length of a bar say the same.
fn heat(c: f32) -> Colour {
    const HEAT: [(f32, [f32; 3]); 7] = [(-10., [120., 170., 255.]), (2., [110., 205., 250.]), (12., [120., 225., 190.]), (20., [215., 225., 105.]), (27., [255., 205., 80.]), (35., [255., 150., 80.]), (43., [255., 110., 100.])];
    let i = HEAT.iter().position(|h| h.0 >= c).unwrap_or(HEAT.len());
    let (b, a) = (HEAT[i.min(HEAT.len() - 1)], HEAT[i.saturating_sub(1)]);
    let k = if b.0 == a.0 { 0. } else { ((c - a.0) / (b.0 - a.0)).min(1.) };
    let n = |j: usize| (a.1[j] + (b.1[j] - a.1[j]) * k).round() / 255.;
    Colour { r: n(0), g: n(1), b: n(2), a: 1. }
}

#[derive(Default)]
pub struct Weather;
/// The words of the card, drawn twice: once in their colours, and once before that as the soft shadow under them.
struct Pen<'a> { c: &'a mut Canvas, only: Option<Colour>, wide: f32 }
impl Pen<'_> {
    fn t(&mut self, s: &str, font: Font, r: R, k: Colour, a: Align) { self.wide = self.c.text(s, &font, r, self.only.unwrap_or(k), a); }
    fn lines(&mut self, s: &str, font: Font, r: R, k: Colour, a: Align) { self.c.lines(s, &font, r, self.only.unwrap_or(k), a, 3); }
}
impl Weather {
    fn now(x: &Ctx) -> Option<Read> {
        let (w, p) = (x.d.weather.as_ref()?, x.d.settings.weather_place.as_ref()?);
        (w.place.name == p.name && w.place.lat == p.lat && w.place.lon == p.lon).then(|| read(w, x.now.ms))
    }
    fn deg(x: &Ctx, c: f32) -> String { let v = if x.d.settings.fahrenheit { c * 1.8 + 32. } else { c }; format!("{}°", (v + 0.5).floor() as i32).replace('-', "−") }
    /// "Updated 9:41 AM", when the reading is old.
    fn age(x: &Ctx, r: &Read) -> Option<String> {
        let at = x.d.weather.as_ref()?.at * 1000;
        r.old.then(|| {
            let (age, t) = (x.now.ms - at, when::local(at));
            "Updated ".to_owned() + &if age < DAY { when::clock(&t, x.d.settings.clock24) } else if age < 6 * DAY { t.name().into() } else { format!("{} {}", &t.month()[..3], t.d) }
        })
    }
    fn hour(x: &Ctx, h: &Hour) -> String {
        let n: u32 = h.time.get(11..13).and_then(|v| v.parse().ok()).unwrap_or(0);
        if x.d.settings.clock24 { format!("{n:02}") } else { format!("{}\u{2009}{}", when::twelve(n), if n < 12 { "AM" } else { "PM" }) }
    }
    /// How high the head of the wide cards is: two lines of words need more than the figures beside them.
    fn head(c: &Canvas, words: &str) -> f32 { (39. + 16. * c.broken(words, &f(13., 600), 160., 3).len() as f32).max(60.) }
    /// `sky`: called with every sign to draw: code, day, x, y, size.
    fn words(p: &mut Pen, x: &Ctx, l: &Look, r: &Read, mut sky: impl FnMut(&mut Canvas, u8, bool, f32, f32, f32)) {
        let place = x.d.settings.weather_place.as_ref().map_or("", |p| p.name.as_str());
        let words = Weather::age(x, r).unwrap_or_else(|| name(r.code, r.day).into());
        let (bold, range) = (f(13., 600), r.today.as_ref().map(|d| (format!("H:{}", Weather::deg(x, d.max)), format!("L:{}", Weather::deg(x, d.min)))));
        // A space of the words, and two more.
        let space = p.c.measure("n n", &bold) - p.c.measure("nn", &bold) + 2.;
        let temp = thin(44.).em(-0.01);
        if x.size() == "s" {
            p.t(place, f(15., 600), R::new(18., 15., 128., 18.), l.ink, Align::Left);
            p.t(&Weather::deg(x, r.temp), temp, R::new(16., 33., 130., 42.), l.ink, Align::Left);
            let low = if range.is_some() { 134. } else { 150. };
            let n = p.c.broken(&words, &bold, 128., 3).len() as f32;
            p.lines(&words, bold.line(16.), R::new(18., low - 16. * n, 128., 48.), l.ink, Align::Left);
            sky(p.c, r.code, r.day, 17., low - 16. * n - 21., 18.);
            if let Some((h, lo)) = range { p.t(&h, bold, R::new(18., 134., 90., 16.), l.ink, Align::Left); let w = p.wide; p.t(&lo, bold, R::new(18. + w + space, 134., 90., 16.), l.ink, Align::Left); }
            return;
        }
        let high = Weather::head(p.c, &words);
        let what = p.c.broken(&words, &bold, 160., 3).iter().map(|w| w.1).fold(range.as_ref().map_or(0., |r| p.c.measure(&r.0, &bold) + space + p.c.measure(&r.1, &bold)), f32::max);
        p.t(place, f(15., 600), R::new(18., 15., 308. - 12. - what, 18.), l.ink, Align::Left);
        p.t(&Weather::deg(x, r.temp), temp, R::new(16., 33., 130., 42.), l.ink, Align::Left);
        sky(p.c, r.code, r.day, 306., 18., 20.);
        let mut low = 15. + high;
        if let Some((h, lo)) = range { low -= 16.; p.t(&lo, bold, R::new(226., low, 100., 16.), l.ink, Align::Right); let w = p.wide; p.t(&h, bold, R::new(226., low, 100. - w - space, 16.), l.ink, Align::Right); }
        let n = p.c.broken(&words, &bold, 160., 3).len() as f32;
        p.lines(&words, bold.line(16.), R::new(166., low - 16. * n, 160., 48.), l.ink, Align::Right);

        let large = x.size() == "l";
        let top = if large { 15. + high + 11. } else { 86. };
        let (tiny, tab) = (f(10.5, 600), bold.tabular());
        if r.hours.is_empty() { p.t("The next hours are not known yet.", f(13., 500), R::new(18., if large { top } else { 133. }, 308., 16.), l.ink2, Align::Left); }
        else {
            let all: Vec<(String, String, u8, bool)> = r.hours.iter().enumerate().map(|(i, h)| { let (code, day, t) = if i > 0 { (h.code, h.day, h.temp) } else { (r.code, r.day, r.temp) }; (Weather::hour(x, h), Weather::deg(x, t), code, day) }).collect();
            let wide: Vec<f32> = all.iter().map(|a| p.c.measure(&a.0, &tiny).max(19.).max(p.c.measure(&a.1, &tab))).collect();
            let gap = if all.len() > 1 { (308. - wide.iter().sum::<f32>()) / (all.len() - 1) as f32 } else { 0. };
            let mut left = 18.;
            for ((hour, temp, code, day), w) in all.iter().zip(&wide) {
                p.t(hour, tiny, R::new(left - 1., top, w + 2., 14.), l.ink2, Align::Centre);
                sky(p.c, *code, *day, left + (w - 19.) / 2., top + 21., 19.);
                p.t(temp, tab, R::new(left - 1., top + 47., w + 2., 16.), l.ink, Align::Centre);
                left += w + gap;
            }
        }
        if !large { return; }
        let (from, row) = Weather::rows(top, r);
        for (i, d) in r.days.iter().enumerate() {
            let one = hair(p.c, 1.);
            let y = from + i as f32 * row + one + (row - one - 16.) / 2.;
            let its = d.date == r.date;
            let day = when::read_day(&d.date).map_or("", |n| &when::DAYS[when::weekday(n)][..3]);
            p.t(if its { "Today" } else { day }, tab, R::new(18., y, 48., 16.), l.ink, Align::Left);
            sky(p.c, d.code, true, 66., y - 1.5, 19.);
            let plain = f(13., 500).tabular();
            p.t(&Weather::deg(x, d.min), plain, R::new(86., y, 36., 16.), l.ink2, Align::Right);
            p.t(&Weather::deg(x, d.max), plain, R::new(288., y, 38., 16.), l.ink, Align::Right);
        }
    }
    /// Where the days of the large card begin, and how high each is.
    fn rows(top: f32, r: &Read) -> (f32, f32) { let from = top + if r.hours.is_empty() { 16. } else { 63. } + 12.; (from, (329. - from) / FEW as f32) }
    fn shaded(x: &Ctx, l: &Look) -> bool { !l.mono && l.forced.is_none() && Weather::now(x).is_some() }
    /// The shadow under all words, for `Want::Glow`: only its alpha counts. Not while a card is drawn.
    pub fn glow(x: &Ctx, l: &Look) -> Option<vt_draw::Image> {
        let (r, (w, h)) = (Weather::now(x)?, super::board::css(x.size()));
        let words = vt_draw::render(w, h, x.scale, |c| { c.crisp(true); Weather::words(&mut Pen { c, only: Some(WHITE), wide: 0. }, x, l, &r, |_, _, _, _, _, _| {}) });
        // Two shadows of one colour: `0 0 2.5px / .5` and `0 1px 2px / .3`. Laid together they need one picture.
        let (a, b) = (words.blurred(1.25 * x.scale), words.blurred(x.scale));
        let down = x.scale.round() as usize * w_of(&words) * 4;
        let bits = a.bits().as_chunks::<4>().0.iter().enumerate().flat_map(|(i, p)| {
            let q = (i * 4).checked_sub(down).map_or(0, |j| b.bits()[j + 3]);
            let v = 1. - (1. - f32::from(p[3]) / 255. * 0.5) * (1. - f32::from(q) / 255. * 0.3);
            let v = (v * 255.).round() as u8;
            [v; 4]
        }).collect();
        Some(vt_draw::Image::from_bgra(words.w(), words.h(), bits))
    }
}
fn w_of(i: &vt_draw::Image) -> usize { i.w() as usize }

impl Weather {
    /// "minus 3"
    fn aloud(x: &Ctx, c: f32) -> String { Weather::deg(x, c).trim_end_matches('°').replace('−', "minus ") }
}
impl Card for Weather {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), place) = (super::board::css(x.size()), x.d.settings.weather_place.as_ref().map(|p| p.name.as_str()));
        let open = |text: String| say("open", Role::Button, R::new(0., 0., w, h), text);
        let (Some(r), Some(place)) = (Weather::now(x), place) else { return vec![open(place.map_or("Weather: Choose a Place".into(), |p| format!("Weather in {p}: no answer yet. Open Weather")))] };
        let deg = |c: f32| Weather::aloud(x, c);
        let (range, age) = (r.today.as_ref().map_or(String::new(), |d| format!(", high {}, low {}", deg(d.max), deg(d.min))), Weather::age(x, &r));
        let mut out = vec![open(format!("Weather in {place}: {} degrees, {}{range}{}. Open Weather", deg(r.temp), name(r.code, r.day), age.as_ref().map_or(String::new(), |a| format!(". {a}"))))];
        if x.size() == "s" { return out; }
        let (large, mut high) = (x.size() == "l", 0.);
        vt_draw::render(1., 1., x.scale, |c| high = Weather::head(c, &age.unwrap_or_else(|| name(r.code, r.day).into())));
        let top = if large { 26. + high } else { 86. };
        if r.hours.is_empty() { out.push(words(R::new(18., if large { top } else { 133. }, 308., 16.), "The next hours are not known yet.")); }
        else {
            let (list, one) = (vt_draw::number_of("hours"), 308. / r.hours.len() as f32);
            out.push(Name::new(list, Role::List, R::new(18., top, 308., 63.), "Next Hours"));
            out.extend(r.hours.iter().enumerate().map(|(i, h)| {
                let (code, day, temp) = if i > 0 { (h.code, h.day, h.temp) } else { (r.code, r.day, r.temp) };
                let n: u32 = h.time.get(11..13).and_then(|v| v.parse().ok()).unwrap_or(0);
                let (t, half) = when::figures(n, 0, x.d.settings.clock24);
                let at = if i > 0 { format!("{t} {half}").trim_end().to_owned() } else { "Now".into() };
                say(("hour", &h.time), Role::Item, R::new(18. + one * i as f32, top, one, 63.), format!("{at}: {} degrees, {}", deg(temp), name(code, day))).press(false).inside(list)
            }));
        }
        if !large || r.days.is_empty() { return out; }
        let ((from, row), list) = (Weather::rows(top, &r), vt_draw::number_of("days"));
        out.push(Name::new(list, Role::List, R::new(18., from, 308., row * r.days.len() as f32), "Next Days"));
        out.extend(r.days.iter().enumerate().map(|(i, d)| {
            let day = if d.date == r.date { "Today" } else { when::read_day(&d.date).map_or("", |n| when::DAYS[when::weekday(n)]) };
            say(("day", &d.date), Role::Item, R::new(18., from + row * i as f32, 308., row), format!("{day}: {}, low {}, high {}", name(d.code, true), deg(d.min), deg(d.max))).press(false).inside(list)
        }));
        out
    }
    fn dress(&self, x: &Ctx, l: &mut Look) {
        if l.mono { l.ink2 = l.ink; } else if Weather::now(x).is_some() { (l.ink, l.ink2, l.line, l.fill) = (WHITE, WHITE.a(0.94), WHITE.a(0.2), WHITE.a(0.1)); }
    }
    /// The skies of the Mac, a little deeper at the foot: white words stand there.
    fn ground(&self, x: &Ctx, l: &Look) -> Ground {
        match Weather::now(x) {
            None => Ground::Plate(l.plate),
            Some(r) if !r.day => Ground::Down(Colour::hex(0x26273e), Colour::hex(0x434a64)),
            Some(r) if r.code > 2 => Ground::Down(Colour::hex(0x475768), Colour::hex(0x65788b)),
            Some(_) => Ground::Down(Colour::hex(0x355d98), Colour::hex(0x5880b8)),
        }
    }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let (w, h) = super::board::css(x.size());
        let all = R::new(0., 0., w, h);
        if x.down(all) { c.fill(all, ROUND, l.fill); }
        let Some(r) = Weather::now(x) else {
            let (first, second) = x.d.settings.weather_place.as_ref().map_or(("Weather", "Choose a Place"), |p| (p.name.as_str(), "No answer yet"));
            let top = 15. + (h - 30. - 74.) / 2.;
            let b = c.snap(R::new(18., top, 32., 32.));
            c.svg_line(LINES, 24., 24., b, 1.5, l.ink);
            t(c, first, f(13., 600), 18., top + 42., w - 36., 16., l.ink);
            t(c, second, f(13., 500), 18., top + 58., w - 36., 16., l.ink2);
            return;
        };
        if Weather::shaded(x, l) { if let Some(i) = x.d.pic(&self.glow_of(x), l) { c.image_mask(i, all, Colour::rgb(18, 34, 66)); } }
        if x.size() == "l" && !r.days.is_empty() {
            let words = Weather::age(x, &r).unwrap_or_else(|| name(r.code, r.day).into());
            let (from, row) = Weather::rows(26. + Weather::head(c, &words), &r);
            let low = r.days.iter().map(|d| d.min).fold(f32::INFINITY, f32::min);
            let wide = (r.days.iter().map(|d| d.max).fold(f32::NEG_INFINITY, f32::max) - low).max(1.);
            let part = |v: f32| ((v - low) / wide).clamp(0., 1.) * 156.;
            for (i, d) in r.days.iter().enumerate() {
                let y = from + i as f32 * row;
                let one = hair(c, 1.);
                c.fill(R::new(18., y, 308., one), 0., l.line);
                let y = y + one + (row - one - 5.) / 2.;
                c.fill(R::new(132., y, 156., 5.), 3., BLACK.a(0.26));
                let (a, z) = (part(d.min), part(d.max));
                let b = R::new(132. + a, y, (z - a).max(5.), 5.);
                match l.forced {
                    Some(s) => c.fill(b, 3., s.light),
                    None if l.mono => c.fill(b, 3., l.ink),
                    None => c.gradient(b, 3., 90., &[(0., heat(d.min)), (0.5, heat((d.min + d.max) / 2.)), (1., heat(d.max))]),
                }
                if d.date == r.date {
                    let rim = if l.mono { 0x2c2c2e } else if !r.day { 0x161f42 } else if r.code > 2 { 0x2f3d4b } else { 0x35527c };
                    rimmed(c, R::new(132. + part(r.temp.clamp(d.min, d.max)) - 4.5, y - 2., 9., 9.), 2., l.g(Colour::hex(rim)), WHITE);
                }
            }
        }
        Weather::words(&mut Pen { c, only: None, wide: 0. }, x, l, &r, |c, code, day, x, y, size| sky(c, l, code, day, x, y, size));
    }
    /// Asked each minute: another one only for another hour, day, reading or setting.
    fn key(&self, x: &Ctx) -> u64 {
        let (s, w) = (&x.d.settings, x.d.weather.as_ref());
        let r = Weather::now(x).map(|r| (r.hour, r.old, r.old.then(|| w.map_or(0, |w| (x.now.ms - w.at * 1000) / DAY))));
        hash(&(s.weather_place.as_ref().map(|p| p.name.clone()), r, w.map(|w| (w.at, w.temp.to_bits(), w.code)), s.fahrenheit, s.clock24))
    }
    fn next(&self, x: &Ctx) -> Option<i64> {
        let w = x.d.weather.as_ref().filter(|_| Weather::now(x).is_some())?;
        // The hour there: zones differ from UTC by full quarters of an hour. The reading may become old before.
        let there = when::time_in(&w.place.zone, x.now.ms).map_or(x.now.ms.rem_euclid(60 * MIN), |t: Wall| (i64::from(t.min) * 60 + i64::from(t.s)) * 1000);
        let hour = after(x.now.ms, 1000) - 1000 + 60 * MIN - there;
        let old = w.at * 1000 + OLD;
        Some(if old > x.now.ms { hour.min(old) } else { hour })
    }
    fn wants(&self, x: &Ctx) -> Vec<Want> { if Weather::now(x).is_some() { vec![self.glow_of(x)] } else { vec![] } }
    fn spots(&self, x: &Ctx) -> Vec<Spot> { let (w, h) = super::board::css(x.size()); vec![Spot { r: R::new(0., 0., w, h), act: Act::Panel("weather", "The weather could not open.") }] }
}
impl Weather { fn glow_of(&self, x: &Ctx) -> Want { Want::Glow(format!("{} {:x} {}", x.size(), self.key(x), x.scale)) } }

#[cfg(test)]
mod tests {
    use super::*;
    use vt_search::weather::Place;
    fn told(at: i64) -> Told {
        let hour = |h: u32, temp| Hour { time: format!("2026-12-22T{h:02}:00"), temp, code: 3, rain: 0, day: h < 18 };
        Told { place: Place { name: "Rajkot".into(), zone: "Asia/Kolkata".into(), ..Default::default() }, at, temp: 21.4, code: 0, day: true, hours: (0..24).map(|h| hour(h, h as f32)).collect(), days: (21..29).map(|d| Day { date: format!("2026-12-{d}"), max: d as f32, min: 10., ..Default::default() }).collect(), ..Default::default() }
    }
    /// 22 December 2026, so late in India.
    fn at(h: i64, min: i64) -> i64 { (when::number(2026, 12, 22) * 24 * 60 + h * 60 + min - 330) * MIN }
    #[test]
    fn an_old_reading_lets_the_forecast_speak() {
        let w = told(at(9, 0) / 1000);
        let r = read(&w, at(9, 30));
        assert_eq!((r.old, r.temp, r.code, r.hour.as_str(), r.hours[0].time.as_str(), r.hours.len()), (false, 21.4, 0, "2026-12-22T09", "2026-12-22T09:00", 6));
        assert_eq!((r.days.len(), r.today.unwrap().max), (5, 22.), "yesterday is over");
        let r = read(&w, at(14, 0));
        assert_eq!((r.old, r.temp, r.code), (true, 14., 3));
        assert!(read(&w, at(23, 59)).hours.len() == 1);
    }
    #[test]
    fn it_sleeps_until_the_hour_ends_there_or_the_reading_is_old() {
        let i = super::super::board::tests::item("w", "weather", "s", 0, 0);
        let mut d = Data { weather: Some(told(at(9, 0) / 1000)), ..Default::default() };
        d.settings.weather_place = Some(told(0).place);
        let next = |d: &Data, ms| Weather.next(&Ctx { item: &i, d, now: when::Now::at(ms), mouse: None, press: None, scale: 1.5 });
        assert_eq!(next(&d, at(9, 20)), Some(at(10, 0)), "half past in Greenwich is the full hour in India");
        d.weather.as_mut().unwrap().at += 1200;
        assert_eq!((next(&d, at(12, 5)), next(&d, at(12, 25))), (Some(at(12, 20)), Some(at(13, 0))));
        d.settings.weather_place = None;
        assert_eq!(next(&d, at(9, 20)), None, "no place chosen");
    }
    #[test]
    fn every_code_has_a_sign_and_words() {
        for c in [0, 1, 2, 3, 45, 48, 51, 61, 71, 77, 80, 85, 95, 99] { assert!(!shape(c, true).is_empty() && name(c, false) != "Unknown"); }
        assert_eq!((shape(2, false), shape(80, true), shape(86, true), shape(96, true), shape(3, true)), ("moonCloud", "rain", "snow", "storm", "cloud"));
        assert_eq!(heat(13.), Colour::rgb(132, 225, 179));
    }
}
