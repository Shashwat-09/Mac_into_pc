//! iCalendar (RFC 5545) for the card Up Next, after ui/widgets/ics.js: the text of a calendar goes in, the appointments between two moments come
//! out. "Wall" is what a clock on the wall shows, kept as the ms it would be in UTC: rules count in it, so that nine o'clock stays nine o'clock
//! when the time changes. Only what lies near the asked days is turned into real moments. Slow for a large calendar: worker threads only.
use super::when::{self, Wall, DAY, MIN};
use std::{cell::{Cell, OnceCell, RefCell}, collections::{HashMap, HashSet}, rc::Rc};

const STEPS: usize = 5000;
/// 1 January 2100, in days.
const FAR: i64 = 47_482;
const LONGEST: usize = 500;
const YEARS: i64 = 100 * 366;
/// So many steps all rules of a file together may take to find their last day.
const COUNTED: i64 = 200_000;
const HOUR: i64 = 60 * MIN;

/// The names Windows and Outlook use, without "Standard Time" behind them.
const WINDOWS: [(&str, &str); 146] = [
    ("dateline", "Etc/GMT+12"), ("utc-11", "Etc/GMT+11"), ("aleutian", "America/Adak"), ("hawaiian", "Pacific/Honolulu"), ("marquesas", "Pacific/Marquesas"),
    ("alaskan", "America/Anchorage"), ("utc-09", "Etc/GMT+9"), ("pacific standard time (mexico)", "America/Tijuana"), ("utc-08", "Etc/GMT+8"),
    ("pacific", "America/Los_Angeles"), ("us mountain", "America/Phoenix"), ("mountain standard time (mexico)", "America/Mazatlan"), ("mountain", "America/Denver"),
    ("yukon", "America/Whitehorse"), ("central america", "America/Guatemala"), ("central", "America/Chicago"), ("easter island", "Pacific/Easter"),
    ("central standard time (mexico)", "America/Mexico_City"), ("canada central", "America/Regina"), ("sa pacific", "America/Bogota"),
    ("eastern standard time (mexico)", "America/Cancun"), ("eastern", "America/New_York"), ("haiti", "America/Port-au-Prince"), ("cuba", "America/Havana"),
    ("us eastern", "America/Indianapolis"), ("turks and caicos", "America/Grand_Turk"), ("atlantic", "America/Halifax"), ("venezuela", "America/Caracas"),
    ("central brazilian", "America/Cuiaba"), ("sa western", "America/La_Paz"), ("pacific sa", "America/Santiago"), ("newfoundland", "America/St_Johns"),
    ("tocantins", "America/Araguaina"), ("paraguay", "America/Asuncion"), ("e. south america", "America/Sao_Paulo"), ("sa eastern", "America/Cayenne"),
    ("argentina", "America/Buenos_Aires"), ("montevideo", "America/Montevideo"), ("magallanes", "America/Punta_Arenas"), ("saint pierre", "America/Miquelon"),
    ("bahia", "America/Bahia"), ("utc-02", "Etc/GMT+2"), ("greenland", "America/Godthab"), ("azores", "Atlantic/Azores"), ("cape verde", "Atlantic/Cape_Verde"),
    ("utc", "Etc/UTC"), ("morocco", "Africa/Casablanca"), ("gmt", "Europe/London"), ("greenwich", "Atlantic/Reykjavik"), ("sao tome", "Africa/Sao_Tome"),
    ("w. europe", "Europe/Berlin"), ("central europe", "Europe/Budapest"), ("romance", "Europe/Paris"), ("central european", "Europe/Warsaw"),
    ("w. central africa", "Africa/Lagos"), ("gtb", "Europe/Bucharest"), ("middle east", "Asia/Beirut"), ("egypt", "Africa/Cairo"), ("e. europe", "Europe/Chisinau"),
    ("west bank", "Asia/Hebron"), ("south africa", "Africa/Johannesburg"), ("fle", "Europe/Kiev"), ("israel", "Asia/Jerusalem"), ("south sudan", "Africa/Juba"),
    ("kaliningrad", "Europe/Kaliningrad"), ("sudan", "Africa/Khartoum"), ("libya", "Africa/Tripoli"), ("namibia", "Africa/Windhoek"), ("jordan", "Asia/Amman"),
    ("arabic", "Asia/Baghdad"), ("syria", "Asia/Damascus"), ("turkey", "Europe/Istanbul"), ("arab", "Asia/Riyadh"), ("belarus", "Europe/Minsk"),
    ("russian", "Europe/Moscow"), ("e. africa", "Africa/Nairobi"), ("volgograd", "Europe/Volgograd"), ("iran", "Asia/Tehran"), ("arabian", "Asia/Dubai"),
    ("astrakhan", "Europe/Astrakhan"), ("azerbaijan", "Asia/Baku"), ("russia time zone 3", "Europe/Samara"), ("mauritius", "Indian/Mauritius"),
    ("saratov", "Europe/Saratov"), ("georgian", "Asia/Tbilisi"), ("caucasus", "Asia/Yerevan"), ("afghanistan", "Asia/Kabul"), ("west asia", "Asia/Tashkent"),
    ("qyzylorda", "Asia/Qyzylorda"), ("ekaterinburg", "Asia/Yekaterinburg"), ("pakistan", "Asia/Karachi"), ("india", "Asia/Calcutta"), ("sri lanka", "Asia/Colombo"),
    ("nepal", "Asia/Katmandu"), ("central asia", "Asia/Bishkek"), ("bangladesh", "Asia/Dhaka"), ("omsk", "Asia/Omsk"), ("myanmar", "Asia/Rangoon"),
    ("se asia", "Asia/Bangkok"), ("altai", "Asia/Barnaul"), ("w. mongolia", "Asia/Hovd"), ("north asia", "Asia/Krasnoyarsk"), ("n. central asia", "Asia/Novosibirsk"),
    ("tomsk", "Asia/Tomsk"), ("china", "Asia/Shanghai"), ("north asia east", "Asia/Irkutsk"), ("singapore", "Asia/Singapore"), ("w. australia", "Australia/Perth"),
    ("taipei", "Asia/Taipei"), ("ulaanbaatar", "Asia/Ulaanbaatar"), ("aus central w.", "Australia/Eucla"), ("transbaikal", "Asia/Chita"), ("tokyo", "Asia/Tokyo"),
    ("north korea", "Asia/Pyongyang"), ("korea", "Asia/Seoul"), ("yakutsk", "Asia/Yakutsk"), ("cen. australia", "Australia/Adelaide"),
    ("aus central", "Australia/Darwin"), ("e. australia", "Australia/Brisbane"), ("aus eastern", "Australia/Sydney"), ("west pacific", "Pacific/Port_Moresby"),
    ("tasmania", "Australia/Hobart"), ("vladivostok", "Asia/Vladivostok"), ("lord howe", "Australia/Lord_Howe"), ("bougainville", "Pacific/Bougainville"),
    ("russia time zone 10", "Asia/Srednekolymsk"), ("magadan", "Asia/Magadan"), ("norfolk", "Pacific/Norfolk"), ("sakhalin", "Asia/Sakhalin"),
    ("central pacific", "Pacific/Guadalcanal"), ("russia time zone 11", "Asia/Kamchatka"), ("new zealand", "Pacific/Auckland"), ("utc+12", "Etc/GMT-12"),
    ("fiji", "Pacific/Fiji"), ("chatham islands", "Pacific/Chatham"), ("utc+13", "Etc/GMT-13"), ("tonga", "Pacific/Tongatapu"), ("samoa", "Pacific/Apia"),
    ("line islands", "Pacific/Kiritimati"), ("kamchatka", "Asia/Kamchatka"), ("mid-atlantic", "Etc/GMT+2"), ("british columbia", "America/Vancouver"),
    ("alberta", "America/Edmonton"), ("manitoba", "America/Winnipeg"), ("coordinated universal time", "UTC"), ("greenwich mean time", "Europe/London"),
];

// ---------- zones ----------
/// `Local`: dates, times without a zone, and zones nobody knows. `Own`: a zone that only the file itself describes.
#[derive(Clone)]
enum Zone { Utc, Local, Named(Rc<str>), Own(Rc<Own>) }
/// Each part of it begins at a moment on the wall, once or by a rule, and says how far the wall is from UTC from then on.
#[derive(Default)]
struct Own { parts: RefCell<Option<Rc<Vec<Bit>>>>, years: RefCell<HashMap<i32, Rc<Vec<Turn>>>> }
struct Bit { start: i64, rule: Option<Rule>, plus: Vec<i64>, from: i64, to: i64 }
#[derive(Clone, Copy)]
struct Turn { w: i64, from: i64, to: i64 }
impl Zone {
    fn ms(&self, w: i64) -> i64 {
        match self {
            Zone::Utc => w,
            Zone::Local => when::moment(&Wall::of(w)),
            Zone::Named(id) => {
                let off = |t| when::away(id, t).unwrap_or(0);
                let (a, b) = (off(w - DAY), off(w + DAY));
                if a == b || off(w - a) == a { return w - a; } // an hour that comes twice: the first one
                if off(w - b) == b { w - b } else { w - a } // an hour that is left out counts as before the change
            }
            Zone::Own(o) => { let parts = o.parts.borrow().clone(); match parts.filter(|p| !p.is_empty()) { Some(p) => o.ms(&p, w), None => Zone::Local.ms(w) } }
        }
    }
    fn local(&self) -> bool { matches!(self, Zone::Local) }
}
impl Own {
    /// All changes that matter for one year, in their order.
    fn turns(&self, parts: &[Bit], y: i32) -> Rc<Vec<Turn>> {
        if let Some(l) = self.years.borrow().get(&y) { return l.clone(); }
        let (a, b) = (when::number(y - 1, 1, 1) * DAY, when::number(y + 1, 1, 1) * DAY);
        let mut l = vec![];
        for p in parts {
            let mut add = |w: i64| if w < b { l.push(Turn { w, from: p.from, to: p.to }) };
            add(p.start);
            p.plus.iter().for_each(|w| add(*w));
            if let Some(r) = &p.rule {
                let end = r.until.as_ref().map_or(b, |u| b.min(u.w + DAY));
                walk(p.start, &Periods::new(p.start, r), a, end, None, |w| { add(w); false });
            }
        }
        l.sort_by_key(|t| t.w);
        let l = Rc::new(l);
        self.years.borrow_mut().insert(y, l.clone());
        l
    }
    fn ms(&self, parts: &[Bit], w: i64) -> i64 {
        let mut off = parts.iter().min_by_key(|p| p.start).map_or(0, |p| p.from);
        for t in self.turns(parts, when::date(w.div_euclid(DAY)).0).iter() {
            if t.w > w { break; }
            let d = t.to - t.from;
            off = if d > 0 && w < t.w + d { t.from } else { t.to };
        }
        w - off
    }
}
fn bare(name: &str) -> &str { name.trim_start_matches(|c: char| c == '"' || c == '/' || c.is_whitespace()).trim_end_matches(|c: char| c == '"' || c.is_whitespace()) }
/// None: nobody knows it. Then the file itself may say what it means.
fn known(name: &str) -> Option<Zone> {
    let bare = bare(name);
    let parts: Vec<&str> = bare.split('/').collect();
    let last = |n: usize| parts[parts.len().saturating_sub(n)..].join("/");
    let low = last(1).to_lowercase();
    let windows = WINDOWS.iter().find(|w| w.0 == low.strip_suffix(" standard time").unwrap_or(&low)).map(|w| w.1.to_owned());
    // Some programs put their own name in front: /example.org/20260101_1/Europe/Berlin
    windows.into_iter().chain([bare.to_owned(), last(3), last(2), last(1)]).find(|id| !id.is_empty() && when::away(id, 0).is_some()).map(|id| Zone::Named(id.into()))
}
/// "+0530" -> ms
fn away(v: &str) -> Option<i64> {
    let v = v.trim();
    let (sign, d) = (match v.as_bytes().first()? { b'-' => -1000, b'+' => 1000, _ => return None }, &v[1..]);
    if !matches!(d.len(), 4 | 6) || !d.bytes().all(|b| b.is_ascii_digit()) { return None; }
    let n = |i: usize| d.get(i..i + 2).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    Some(sign * (n(0) * 3600 + n(2) * 60 + n(4)))
}

// ---------- values ----------
/// `date`: only a day.
#[derive(Clone)]
struct Stamp { w: i64, z: Zone, date: bool }
/// "20261224", "20261224T093000", "20261224T093000Z"
fn stamp(v: &str, z: &Zone) -> Option<Stamp> {
    let v = v.trim();
    let (d, t) = v.split_once(['T', 't']).map_or((v, None), |(d, t)| (d, Some(t)));
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    if d.len() != 8 || !digits(d) { return None; }
    let n = |s: &str| s.parse::<i64>().ok();
    let (y, m, day) = (n(&d[..4])?, n(&d[4..6])?, n(&d[6..])?);
    if y < 1000 { return None; }
    let w = when::number(y as i32, m.clamp(1, 12) as u32, day.max(1) as u32);
    if when::date(w) != (y as i32, m as u32, day as u32) { return None; }
    let Some(t) = t else { return Some(Stamp { w: w * DAY, z: Zone::Local, date: true }) };
    let (t, utc) = t.strip_suffix(['Z', 'z']).map_or((t, false), |t| (t, true));
    if !matches!(t.len(), 4 | 6) || !digits(t) { return None; }
    let (h, min, s) = (n(&t[..2])?, n(&t[2..4])?, t.get(4..).filter(|s| !s.is_empty()).and_then(n).unwrap_or(0));
    if h > 23 || min > 59 || s > 60 { return None; }
    Some(Stamp { w: w * DAY + h * HOUR + min * MIN + s.min(59) * 1000, z: if utc { Zone::Utc } else { z.clone() }, date: false })
}
/// Days are days of the wall, hours are real ones.
#[derive(Clone, Copy)]
struct Length { days: i64, ms: i64 }
/// "P1DT2H"
fn length(v: &str) -> Option<Length> {
    let v = v.trim().to_uppercase();
    let v = v.strip_prefix('+').unwrap_or(&v).strip_prefix('P')?;
    let (d, t) = v.split_once('T').unwrap_or((v, ""));
    // Numbers with these letters behind them, in this order.
    let read = |mut s: &str, units: &str| -> Option<Vec<i64>> {
        let mut out = vec![];
        for u in units.chars() {
            let n = s.bytes().take_while(u8::is_ascii_digit).count();
            if n > 0 && s[n..].starts_with(u) { out.push(s[..n].parse().unwrap_or(i64::from(i32::MAX))); s = &s[n + 1..]; } else { out.push(0); }
        }
        s.is_empty().then_some(out)
    };
    let (d, t) = (read(d, "WD")?, read(t, "HMS")?);
    Some(Length { days: (d[0].saturating_mul(7).saturating_add(d[1])).min(YEARS), ms: t[0].saturating_mul(HOUR).saturating_add(t[1].saturating_mul(MIN)).saturating_add(t[2].saturating_mul(1000)).min(YEARS * DAY) })
}
/// Clean, on one line.
fn words(v: &str, line: &str) -> String {
    let mut out = String::with_capacity(v.len().min(LONGEST));
    let mut it = v.chars().peekable();
    while let Some(c) = it.next() {
        match (c, it.peek()) { ('\\', Some('n' | 'N')) => { it.next(); out.push('\n'); } ('\\', Some(&n @ ('\\' | ';' | ','))) => { it.next(); out.push(n); } _ => out.push(c) }
    }
    let one = out.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join(line);
    one.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(LONGEST).collect()
}
#[derive(Clone, Copy, PartialEq, PartialOrd)]
enum Freq { Daily, Weekly, Monthly, Yearly }
struct Rule {
    f: Freq, n: i64, count: Option<i64>, until: Option<Stamp>, first: i64,
    /// Which one of the period (0: all) and the day of the week.
    days: Option<Vec<(i64, i64)>>,
    dates: Option<Vec<i64>>, months: Option<Vec<i64>>, weeks: Option<Vec<i64>>, of_year: Option<Vec<i64>>, pos: Option<Vec<i64>>,
}
fn rule(v: &str) -> Option<Rule> {
    const NAMES: [&str; 7] = ["SU", "MO", "TU", "WE", "TH", "FR", "SA"];
    let v = v.to_uppercase();
    let p: HashMap<&str, &str> = v.split(';').filter_map(|s| s.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    let f = match *p.get("FREQ")? { "DAILY" => Freq::Daily, "WEEKLY" => Freq::Weekly, "MONTHLY" => Freq::Monthly, "YEARLY" => Freq::Yearly, _ => return None };
    let day = |s: &str| NAMES.iter().position(|n| *n == s).map(|d| d as i64);
    let whole = |k| p.get(k).filter(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit())).map(|v| v.parse::<i64>().unwrap_or(i64::from(i32::MAX)).clamp(1, i64::from(i32::MAX)));
    let list = |k, most: i64| p.get(k).map(|l| l.split(',').filter_map(|n| n.trim().parse::<i64>().ok()).filter(|n| *n != 0 && n.abs() <= most).collect::<Vec<_>>()).filter(|l| !l.is_empty());
    let days: Vec<(i64, i64)> = p.get("BYDAY").map(|l| l.split(',').filter_map(|s| {
        let s = s.trim();
        let (n, d) = s.split_at_checked(s.len().checked_sub(2)?)?;
        let n = if n.is_empty() { 0 } else { n.parse::<i64>().ok().filter(|n| *n != 0 && n.abs() < 100)? };
        Some((n, day(d)?))
    }).collect()).unwrap_or_default();
    Some(Rule {
        f, n: whole("INTERVAL").unwrap_or(1), count: whole("COUNT"), until: p.get("UNTIL").and_then(|u| stamp(u, &Zone::Local)), first: p.get("WKST").map_or(Some(1), |d| day(d)).unwrap_or(0),
        days: Some(days).filter(|d| !d.is_empty()), dates: list("BYMONTHDAY", 31), months: list("BYMONTH", 12), weeks: list("BYWEEKNO", 53), of_year: list("BYYEARDAY", 366), pos: list("BYSETPOS", 366),
    })
}

// ---------- the text ----------
struct Plus { at: Stamp, dur: Option<Length>, end: Option<Stamp> }
struct Event {
    uid: String, title: String, place: String, colour: Option<String>, start: Option<Stamp>, end: Option<Stamp>, dur: Option<Length>, rule: Option<Rule>, plus: Vec<Plus>, ex: Vec<Stamp>, id: Option<Stamp>, turn: i64, off: bool,
    // worked out in `settle`: full days, and the bounds in wall time
    days: i64, wide: i64, lo: i64, hi: i64,
    span: OnceCell<i64>, gone: OnceCell<(HashSet<i64>, HashSet<i64>)>,
}
impl Event {
    fn new() -> Event { Event { uid: String::new(), title: String::new(), place: String::new(), colour: None, start: None, end: None, dur: None, rule: None, plus: vec![], ex: vec![], id: None, turn: 0, off: false, days: 0, wide: 0, lo: 0, hi: 0, span: OnceCell::new(), gone: OnceCell::new() } }
}
/// What was read of a calendar: its name, and one entry for each of the file.
pub struct Calendar { pub name: String, events: Vec<Event> }
/// What cannot be read is left out.
pub fn parse(text: &str) -> Calendar {
    let text = if text.contains('\n') { text.to_owned() } else { text.replace('\r', "\n") };
    // A line that begins with a space goes on with the one before it.
    let text = text.replace("\r\n", "\n").replace("\n ", "").replace("\n\t", "");
    let (mut all, mut own, mut name): (Vec<Event>, HashMap<String, Rc<Own>>, String) = (vec![], HashMap::new(), String::new());
    let mut zones: HashMap<String, Option<Zone>> = HashMap::new();
    // How deep in a part that is not ours (an alarm); the zone being told, and a part of it.
    let (mut e, mut inside): (Option<Event>, u32) = (None, 0);
    let mut zone: Option<(String, Vec<Bit>)> = None;
    struct Half { start: Option<i64>, rule: Option<Rule>, plus: Vec<i64>, from: Option<i64>, to: Option<i64> }
    let mut bit: Option<Half> = None;
    fn done(all: &mut Vec<Event>, e: Option<Event>) { all.extend(e.filter(|e| e.start.is_some())); }
    for l in text.split('\n') {
        let Some(k) = l.find([':', ';']) else { continue };
        let key = l[..k].trim().to_uppercase();
        if key == "BEGIN" || key == "END" {
            let (part, begin) = (l[k + 1..].trim().to_uppercase(), key == "BEGIN");
            match part.as_str() {
                "VTIMEZONE" => {
                    done(&mut all, e.take());
                    inside = 0;
                    if let (false, Some((id, parts))) = (begin, zone.take()) {
                        // A zone that only the file knows may stand behind the events: it is looked up when a time is asked for.
                        if !id.is_empty() && zones.entry(id.clone()).or_insert_with(|| known(&id)).is_none() { own.entry(bare(&id).to_owned()).or_default().parts.borrow_mut().get_or_insert(Rc::new(parts)); }
                    }
                    zone = begin.then(|| (String::new(), vec![]));
                    bit = None;
                }
                "STANDARD" | "DAYLIGHT" if zone.is_some() => {
                    if begin { bit = Some(Half { start: None, rule: None, plus: vec![], from: None, to: None }); }
                    else if let (Some(Half { start: Some(start), rule, plus, from, to: Some(to) }), Some(z)) = (bit.take(), zone.as_mut()) { z.1.push(Bit { start, rule, plus, from: from.unwrap_or(to), to }); }
                }
                "VEVENT" => { (zone, bit) = (None, None); done(&mut all, e.take()); inside = 0; if begin { e = Some(Event::new()); } }
                "VCALENDAR" => if begin { e = None; inside = 0; },
                _ => inside = if begin { inside + 1 } else { inside.saturating_sub(1) },
            }
            continue;
        }
        if inside > 0 { continue; }
        // The words between the name and the colon; in quotes there may be a colon too.
        let (more, v) = if l.as_bytes()[k] == b':' { ("", &l[k + 1..]) } else {
            let mut quoted = false;
            let Some(j) = l[k..].char_indices().find(|(_, c)| { if *c == '"' { quoted = !quoted; } *c == ':' && !quoted }).map(|x| k + x.0) else { continue };
            (&l[k..j], &l[j + 1..])
        };
        if let Some((id, _)) = zone.as_mut() {
            if key == "TZID" { *id = v.trim().to_owned(); continue; }
            let Some(b) = bit.as_mut() else { continue };
            match key.as_str() {
                "DTSTART" => b.start = stamp(v, &Zone::Utc).map(|s| s.w), "RRULE" => b.rule = rule(v), "TZOFFSETFROM" => b.from = away(v), "TZOFFSETTO" => b.to = away(v),
                "RDATE" => b.plus.extend(v.split(',').take(LONGEST).filter_map(|s| stamp(s, &Zone::Utc)).map(|s| s.w)), _ => {}
            }
            continue;
        }
        let Some(e) = e.as_mut() else { if name.is_empty() && (key == "X-WR-CALNAME" || key == "NAME") { name = words(v, " "); } continue };
        let mut z = || {
            let Some(i) = more.to_uppercase().find(";TZID=") else { return Zone::Local };
            let id = more[i + 6..].strip_prefix('"').map_or_else(|| more[i + 6..].split(';').next().unwrap_or_default(), |q| q.split('"').next().unwrap_or_default());
            zones.entry(id.to_owned()).or_insert_with(|| known(id)).clone().unwrap_or_else(|| Zone::Own(own.entry(bare(id).to_owned()).or_default().clone()))
        };
        match key.as_str() {
            "UID" => e.uid = words(v, ""), "SUMMARY" => e.title = words(v, " "), "LOCATION" => e.place = words(v, ", "),
            "COLOR" => { let s = v.trim().to_lowercase(); let hex = s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit()); if hex || ((3..=20).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_lowercase())) { e.colour = Some(s); } }
            "DTSTART" => e.start = stamp(v, &z()).or(e.start.take()), "DTEND" => e.end = stamp(v, &z()).or(e.end.take()), "DURATION" => e.dur = length(v).or(e.dur), "RRULE" => e.rule = rule(v).or(e.rule.take()),
            "RECURRENCE-ID" => e.id = stamp(v, &z()).or(e.id.take()), "SEQUENCE" => e.turn = v.trim().parse().unwrap_or(0), "STATUS" => e.off = v.trim().eq_ignore_ascii_case("CANCELLED"),
            "EXDATE" => { let z = z(); e.ex.extend(v.split(',').filter_map(|s| stamp(s, &z))); }
            "RDATE" => { let z = z(); for s in v.split(',') { let (a, b) = s.split_once('/').map_or((s, None), |(a, b)| (a, Some(b))); let Some(at) = stamp(a, &z) else { continue }; let dur = b.and_then(length); e.plus.push(Plus { at, dur, end: b.filter(|_| dur.is_none()).and_then(|b| stamp(b, &z)) }); } }
            _ => {}
        }
    }
    done(&mut all, e);
    Calendar { name, events: settle(all) }
}

/// Newer copies replace older ones, single changed days replace those of their series, cancelled ones go.
fn settle(all: Vec<Event>) -> Vec<Event> {
    let (mut kept, mut at): (Vec<Event>, HashMap<String, usize>) = (vec![], HashMap::new());
    let w = |s: &Option<Stamp>| s.as_ref().map_or(0, |s| s.w);
    for e in all {
        if e.uid.is_empty() { kept.push(e); continue; }
        let key = e.id.as_ref().map_or_else(|| e.uid.clone(), |i| format!("{}\n{}", e.uid, i.w));
        // Some programs give all their events the same name: only what is plainly the same event is replaced.
        match at.get(&key).copied() {
            Some(i) => { let was = &kept[i]; if was.turn > e.turn { continue; }
                if was.turn == e.turn && e.id.is_none() && (w(&was.start) != w(&e.start) || was.title != e.title) { kept.push(e); } else { kept[i] = e; } }
            None => { at.insert(key, kept.len()); kept.push(e); }
        }
    }
    let mut moved: HashMap<String, Vec<Stamp>> = HashMap::new();
    for e in &kept { if let (Some(id), false) = (&e.id, e.uid.is_empty()) { moved.entry(e.uid.clone()).or_default().push(id.clone()); } }
    kept.into_iter().filter(|e| !e.off).filter_map(|mut e| {
        if e.id.is_some() { (e.rule, e.plus, e.ex) = (None, vec![], vec![]); } else if let Some(m) = moved.get(&e.uid) { e.ex.extend(m.iter().cloned()); }
        let s = e.start.as_ref()?;
        let wide = e.end.as_ref().map_or_else(|| e.dur.map_or(0, |d| d.days * DAY + d.ms), |x| x.w - s.w);
        e.days = if s.date { (wide.max(0) + DAY - 1).div_euclid(DAY).max(1) } else { 0 };
        // A day to each side is more than any zone is away.
        e.wide = if s.date { e.days * DAY } else { wide.max(0) + DAY };
        e.lo = if e.plus.is_empty() { s.w - DAY } else { i64::MIN };
        e.hi = if e.rule.is_some() || !e.plus.is_empty() { i64::MAX } else { s.w + e.wide + DAY };
        Some(e)
    }).collect()
}

// ---------- rules: everything in days since 1970 ----------
fn weekday(day: i64) -> i64 { (day + 4).rem_euclid(7) }
/// The first day of a month; `m` counts from 0 and may lie outside of the year.
fn first(y: i64, m: i64) -> i64 { when::number((y + m.div_euclid(12)) as i32, m.rem_euclid(12) as u32 + 1, 1) }
fn size(y: i64, m: i64) -> i64 { first(y, m + 1) - first(y, m) }
fn ymd(day: i64) -> (i64, i64, i64) { let (y, m, d) = when::date(day); (y.into(), i64::from(m) - 1, d.into()) }
/// The weekdays asked for in the `len` days from `a`: all of them, or the second, or the last.
fn weekdays(a: i64, len: i64, days: &[(i64, i64)]) -> Vec<i64> {
    let (mut out, z) = (vec![], a + len - 1);
    for &(n, d) in days {
        let (one, last) = (a + (d - weekday(a)).rem_euclid(7), z - (weekday(z) - d).rem_euclid(7));
        if n == 0 { out.extend((one..=z).step_by(7)); } else { let x = if n > 0 { one + 7 * (n - 1) } else { last + 7 * (n + 1) }; if (a..=z).contains(&x) { out.push(x); } }
    }
    out
}
/// The rule of one event with its first day. begin(k): the first day of period k; find(k): the days in it; near(day): a period before `day`.
struct Periods<'a> { r: &'a Rule, day: i64, y: i64, m: i64, date: i64, monday: i64 }
impl<'a> Periods<'a> {
    fn new(start: i64, r: &'a Rule) -> Self { let day = start.div_euclid(DAY); let (y, m, date) = ymd(day); Periods { r, day, y, m, date, monday: day - (weekday(day) - r.first).rem_euclid(7) } }
    fn month(&self, y: i64, m: i64) -> Vec<i64> {
        let (a, len, r) = (first(y, m), size(y, m), self.r);
        if let Some(dates) = &r.dates {
            let l = dates.iter().map(|x| if *x > 0 { *x } else { len + 1 + x }).filter(|x| *x > 0 && *x <= len).map(|x| a + x - 1);
            return match &r.days { Some(d) => { let w = weekdays(a, len, d); l.filter(|x| w.contains(x)).collect() } None => l.collect() };
        }
        match &r.days { Some(d) => weekdays(a, len, d), None if self.date <= len => vec![a + self.date - 1], None => vec![] }
    }
    fn fits(&self, x: i64) -> bool {
        let r = self.r;
        if r.days.as_ref().is_some_and(|d| !d.iter().any(|q| q.1 == weekday(x))) { return false; }
        if r.months.is_none() && r.dates.is_none() { return true; }
        let (y, m, d) = ymd(x);
        r.months.as_ref().is_none_or(|l| l.contains(&(m + 1))) && r.dates.as_ref().is_none_or(|l| l.iter().any(|q| *q == d || *q == d - size(y, m) - 1))
    }
    /// The first week of a year has four days or more in it.
    fn week(&self, y: i64) -> i64 { let a = first(y, 0); let late = (weekday(a) - self.r.first).rem_euclid(7); a - late + if late > 3 { 7 } else { 0 } }
    fn year(&self, y: i64) -> Vec<i64> {
        let (r, a) = (self.r, first(y, 0));
        let len = first(y + 1, 0) - a;
        if let Some(l) = &r.of_year { return l.iter().map(|x| if *x > 0 { a + x - 1 } else { a + len + x }).filter(|x| *x >= a && *x < a + len && self.fits(*x)).collect(); }
        if let Some(l) = &r.weeks {
            let a = self.week(y);
            let n = (self.week(y + 1) - a) / 7;
            let want: Vec<i64> = r.days.as_ref().map_or_else(|| vec![weekday(self.day)], |d| d.iter().map(|q| q.1).collect());
            return l.iter().map(|x| if *x > 0 { *x } else { n + 1 + x }).filter(|x| *x > 0 && *x <= n).flat_map(|x| (0..7).map(move |i| a + (x - 1) * 7 + i)).filter(|x| want.contains(&weekday(*x)) && r.months.as_ref().is_none_or(|m| m.contains(&(ymd(*x).1 + 1)))).collect();
        }
        if let (Some(d), None, None) = (&r.days, &r.dates, &r.months) { return weekdays(a, len, d); }
        let months = r.months.clone().unwrap_or_else(|| if r.dates.is_some() { (1..=12).collect() } else { vec![self.m + 1] });
        months.into_iter().filter(|x| *x > 0).flat_map(|x| self.month(y, x - 1)).collect()
    }
    fn begin(&self, k: i64) -> i64 { let n = self.r.n; match self.r.f { Freq::Daily => self.day + k * n, Freq::Weekly => self.monday + k * 7 * n, Freq::Monthly => first(self.y, self.m + k * n), Freq::Yearly => first(self.y + k * n, 0) } }
    fn near(&self, x: i64) -> i64 {
        let (a, b, _) = ymd(x);
        let d = match self.r.f { Freq::Daily => x - self.day, Freq::Weekly => (x - self.monday).div_euclid(7), Freq::Monthly => (a - self.y) * 12 + b - self.m, Freq::Yearly => a - self.y };
        (d.div_euclid(self.r.n) - 1).max(0)
    }
    fn find(&self, k: i64) -> Vec<i64> {
        let r = self.r;
        let mut l = match r.f {
            Freq::Daily => vec![self.begin(k)].into_iter().filter(|x| self.fits(*x)).collect(),
            Freq::Weekly => (0..7).map(|i| self.begin(k) + i).filter(|x| r.days.as_ref().map_or(weekday(*x) == weekday(self.day), |d| d.iter().any(|q| q.1 == weekday(*x))) && r.months.as_ref().is_none_or(|m| m.contains(&(ymd(*x).1 + 1)))).collect(),
            Freq::Monthly => { let (a, b, _) = ymd(self.begin(k)); if r.months.as_ref().is_some_and(|m| !m.contains(&(b + 1))) { vec![] } else { self.month(a, b) } }
            Freq::Yearly => self.year(self.y + k * r.n),
        };
        l.sort_unstable();
        l.dedup();
        if let Some(p) = &r.pos {
            let mut some: Vec<i64> = p.iter().filter_map(|p| usize::try_from(if *p > 0 { p - 1 } else { l.len() as i64 + p }).ok().and_then(|i| l.get(i).copied())).collect();
            some.sort_unstable();
            some.dedup();
            return some;
        }
        l
    }
}
/// f(wall) for each time after the first one that the rule gives from wall `a` to wall `b`. f says true to end.
fn walk(from: i64, p: &Periods, a: i64, b: i64, budget: Option<&Cell<i64>>, mut f: impl FnMut(i64) -> bool) {
    let (time, most) = (from.rem_euclid(DAY), (b / DAY).min(FAR));
    for k in (if a > from { p.near(a.div_euclid(DAY)) } else { 0 }..).take(STEPS) {
        // A week may begin in the year before its own.
        if p.begin(k) - 7 > most { return; }
        if let Some(b) = budget { b.set(b.get() - 1); if b.get() < 0 { return; } }
        for day in p.find(k) { let w = day * DAY + time; if w > from && w <= b && f(w) { return; } }
    }
}
/// The last time of a rule that says how many there are. The first day of the event is always one of them.
fn last_of(start: i64, p: &Periods, count: i64, budget: &Cell<i64>) -> i64 {
    let r = p.r;
    let (mut left, mut last) = (count - 1, start);
    if left <= 0 { return last; }
    if r.f <= Freq::Weekly && r.dates.is_none() && r.months.is_none() && r.pos.is_none() {
        // These can be counted without going through them.
        let Some(days) = &r.days else { return last.saturating_add(left.saturating_mul(r.n * if r.f == Freq::Weekly { 7 } else { 1 }).saturating_mul(DAY)) };
        if r.f == Freq::Weekly || r.n == 1 {
            let at = (weekday(p.day) - r.first).rem_euclid(7);
            let mut in7: Vec<i64> = days.iter().map(|q| (q.1 - r.first).rem_euclid(7)).collect();
            in7.sort_unstable();
            in7.dedup();
            let now: Vec<i64> = in7.iter().copied().filter(|x| *x > at).collect();
            if left <= now.len() as i64 { return last + (now[left as usize - 1] - at) * DAY; }
            left -= now.len() as i64 + 1;
            let n = in7.len() as i64;
            return last.saturating_add((7 * r.n).saturating_mul(1 + left / n).saturating_add(in7[(left % n) as usize] - at).saturating_mul(DAY));
        }
    }
    walk(start, p, start, i64::MAX, Some(budget), |w| { last = w; left -= 1; left == 0 });
    last
}

/// `start`, `end`: ms. Those of whole days begin and end at midnight of this PC.
#[derive(Clone, Debug, PartialEq)]
pub struct Appointment { pub title: String, pub place: String, pub start: i64, pub end: i64, pub all: bool, pub colour: Option<String> }
impl Calendar {
    /// The appointments that touch the time from `from` to `to`, in their order.
    pub fn between(&self, from: i64, to: i64) -> Vec<Appointment> {
        let (mut out, budget) = (vec![], Cell::new(COUNTED));
        for e in self.events.iter().filter(|e| e.lo < to && e.hi > from) {
            let Some(s) = e.start.as_ref() else { continue };
            let (mut seen, many) = (HashSet::new(), e.rule.is_some() || !e.plus.is_empty());
            let mut put = |w: i64, z: &Zone, own: Option<&Plus>| {
                let (a, b, w) = if s.date { let w = w.div_euclid(DAY) * DAY; (Zone::Local.ms(w), Zone::Local.ms(w + e.days * DAY), w) } else {
                    let a = z.ms(w);
                    let b = match own.and_then(|o| o.dur.map(Ok).or(o.end.as_ref().map(Err))) {
                        Some(Ok(d)) => z.ms(w + d.days * DAY) + d.ms,
                        Some(Err(end)) => a.max(end.z.ms(end.w)),
                        None => match (&e.dur, &e.end) { (Some(d), None) => z.ms(w + d.days * DAY) + d.ms, _ => a + e.span.get_or_init(|| e.end.as_ref().map_or(0, |x| (x.z.ms(x.w) - s.z.ms(s.w)).max(0))) },
                    };
                    (a, b, w)
                };
                if a >= to || (if b > a { b <= from } else { a < from }) || seen.contains(&a) || gone(e, w, a) { return; }
                seen.insert(a);
                out.push(Appointment { title: e.title.clone(), place: e.place.clone(), start: a, end: b, all: s.date, colour: e.colour.clone() });
            };
            put(s.w, &s.z, None);
            if !many { continue; }
            if let Some(r) = &e.rule {
                let p = Periods::new(s.w, r);
                let ends = r.count.map_or(i64::MAX, |c| last_of(s.w, &p, c, &budget)).min(r.until.as_ref().map_or(i64::MAX, |u| u.w + DAY));
                let (a, b) = (from - e.wide - DAY, (to + DAY).min(ends));
                let till = |w: i64| r.until.as_ref().is_none_or(|u| if u.date || s.date || u.z.local() { w < u.w + if u.date { DAY } else { 1 } } else { s.z.ms(w) <= u.w });
                if a <= ends { walk(s.w, &p, a, b, None, |w| { if till(w) { put(w, &s.z, None); } false }); }
            }
            for x in &e.plus {
                let w = x.at.w;
                let wide = x.end.as_ref().map_or_else(|| x.dur.map_or(e.wide, |d| d.days * DAY + d.ms), |end| end.w - w);
                if w - DAY < to && w + wide + DAY > from { if x.at.date && !s.date { put(w + s.w.rem_euclid(DAY), &s.z, None); } else { put(w, &x.at.z, Some(x)); } }
            }
        }
        out.sort_by(|a, b| a.start.cmp(&b.start).then(b.all.cmp(&a.all)).then(a.end.cmp(&b.end)).then(a.title.cmp(&b.title)));
        out
    }
}
/// Left out by an EXDATE, or told by an entry of its own. A bare date takes away that day.
fn gone(e: &Event, w: i64, at: i64) -> bool {
    if e.ex.is_empty() { return false; }
    let whole = e.start.as_ref().is_some_and(|s| s.date);
    let (days, times) = e.gone.get_or_init(|| (e.ex.iter().filter(|x| x.date || whole).map(|x| x.w.div_euclid(DAY)).collect(), if whole { HashSet::new() } else { e.ex.iter().filter(|x| !x.date).map(|x| x.z.ms(x.w)).collect() }));
    times.contains(&at) || days.contains(&w.div_euclid(DAY))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cal(events: &str) -> String { format!("BEGIN:VCALENDAR\r\nX-WR-CALNAME:Work\r\n{}END:VCALENDAR\r\n", events.split('|').map(|e| format!("BEGIN:VEVENT\r\n{}\r\nEND:VEVENT\r\n", e.trim().replace(' ', "\r\n"))).collect::<String>()) }
    /// UTC, so that the zone of this PC does not matter.
    fn day(d: i64) -> i64 { (when::number(2026, 12, 1) + d - 1) * DAY }
    fn found(events: &str, from: i64, to: i64) -> Vec<String> { parse(&cal(events)).between(day(from), day(to)).iter().map(|a| { let w = Wall::of(a.start); format!("{} {}-{} {:02}:{:02} {}", a.title, w.m, w.d, w.h, w.min, (a.end - a.start) / MIN) }).collect() }

    #[test]
    fn rules_give_their_days() {
        assert_eq!(found("UID:1 SUMMARY:A DTSTART:20261201T090000Z DTEND:20261201T100000Z RRULE:FREQ=WEEKLY;BYDAY=TU,TH;COUNT=4", 1, 31), ["A 12-1 09:00 60", "A 12-3 09:00 60", "A 12-8 09:00 60", "A 12-10 09:00 60"]);
        assert_eq!(found("UID:1 SUMMARY:A DTSTART:20200131T090000Z DURATION:PT30M RRULE:FREQ=MONTHLY;BYDAY=-1FR", 1, 61), ["A 12-25 09:00 30", "A 1-29 09:00 30"]);
        assert_eq!(found("UID:1 SUMMARY:A DTSTART:20200131T090000Z RRULE:FREQ=MONTHLY", 1, 100), ["A 12-31 09:00 0", "A 1-31 09:00 0"], "a month without a 31st is left out");
        assert_eq!(found("UID:1 SUMMARY:A DTSTART:20201224T090000Z RRULE:FREQ=YEARLY;UNTIL=20261224T090000Z", 1, 400), ["A 12-24 09:00 0"]);
        assert_eq!(found("UID:1 SUMMARY:A DTSTART:20261202T090000Z RRULE:FREQ=DAILY;INTERVAL=3 EXDATE:20261205T090000Z RDATE:20261206T120000Z", 1, 12), ["A 12-2 09:00 0", "A 12-6 12:00 0", "A 12-8 09:00 0", "A 12-11 09:00 0"]);
        assert_eq!(found("UID:1 SUMMARY:A DTSTART:20260101T090000Z RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", 1, 31), Vec::<String>::new());
        assert_eq!(found("UID:1 SUMMARY:A DTSTART:20260101T090000Z RRULE:FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1", 1, 32), ["A 12-31 09:00 0"], "the last working day");
    }
    #[test]
    fn nine_o_clock_stays_nine_o_clock() {
        // Berlin: UTC+2 in summer, +1 in winter.
        let text = "UID:1 SUMMARY:A DTSTART;TZID=Europe/Berlin:20260701T090000 DTEND;TZID=Europe/Berlin:20260701T100000 RRULE:FREQ=DAILY";
        let all = parse(&cal(text)).between(day(1), day(2));
        assert_eq!((all.len(), Wall::of(all[0].start).h), (1, 8));
        let all = parse(&cal(&text.replace("Europe/Berlin", "\"W._Europe_Standard_Time\"").replace('_', " ").replace("W. Europe Standard Time", "W.\u{a0}Europe"))).between(day(1), day(2));
        assert_eq!(all.len(), 1);
        assert!(matches!(known("W. Europe Standard Time"), Some(Zone::Named(z)) if &*z == "Europe/Berlin"));
        assert!(matches!(known("/example.org/20260101_1/Europe/Berlin"), Some(Zone::Named(z)) if &*z == "Europe/Berlin"));
        assert!(known("My Office").is_none());
    }
    #[test]
    fn a_zone_that_only_the_file_knows() {
        let zone = "BEGIN:VTIMEZONE\nTZID:My Office\nBEGIN:STANDARD\nDTSTART:19701025T030000\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10\nTZOFFSETFROM:+0200\nTZOFFSETTO:+0100\nEND:STANDARD\nBEGIN:DAYLIGHT\nDTSTART:19700329T020000\nRRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=3\nTZOFFSETFROM:+0100\nTZOFFSETTO:+0200\nEND:DAYLIGHT\nEND:VTIMEZONE\n";
        let event = |d: &str| format!("BEGIN:VCALENDAR\nBEGIN:VEVENT\nUID:1\nDTSTART;TZID=My Office:{d}\nEND:VEVENT\n{zone}END:VCALENDAR\n");
        let hour = |d: &str, y, m, n| { let a = when::number(y, m, n) * DAY; Wall::of(parse(&event(d)).between(a, a + DAY)[0].start).h };
        assert_eq!((hour("20261210T090000", 2026, 12, 10), hour("20260710T090000", 2026, 7, 10)), (8, 7), "also when it stands behind the event");
    }
    #[test]
    fn changed_and_cancelled_ones() {
        let series = "UID:1 SUMMARY:A DTSTART:20261201T090000Z RRULE:FREQ=DAILY;COUNT=3";
        assert_eq!(found(&format!("{series} | UID:1 SUMMARY:B RECURRENCE-ID:20261202T090000Z DTSTART:20261202T140000Z"), 1, 9), ["A 12-1 09:00 0", "B 12-2 14:00 0", "A 12-3 09:00 0"]);
        assert_eq!(found(&format!("{series} | UID:1 SUMMARY:A RECURRENCE-ID:20261202T090000Z DTSTART:20261202T090000Z STATUS:CANCELLED"), 1, 9), ["A 12-1 09:00 0", "A 12-3 09:00 0"]);
        assert_eq!(found("UID:1 SUMMARY:A SEQUENCE:1 DTSTART:20261201T090000Z | UID:1 SUMMARY:A SEQUENCE:2 DTSTART:20261203T090000Z", 1, 9), ["A 12-3 09:00 0"]);
    }
    #[test]
    fn words_and_what_makes_no_sense() {
        let c = parse("BEGIN:VCALENDAR\r\nNAME:My\r\n  Calendar\r\nBEGIN:VEVENT\r\nSUMMARY:Lunch\\, then\\n talk\r\nLOCATION:Room 1\\nFloor 2\r\nCOLOR:Purple\r\nDTSTART;VALUE=DATE:20261205\r\nBEGIN:VALARM\r\nSUMMARY:no\r\nEND:VALARM\r\nEND:VEVENT\r\nBEGIN:VEVENT\r\nSUMMARY:nothing\r\nDTSTART:20261345\r\nEND:VEVENT\r\n");
        let all = c.between(day(1), day(20));
        assert_eq!((c.name.as_str(), all.len()), ("My Calendar", 1));
        assert_eq!((all[0].title.as_str(), all[0].place.as_str(), all[0].all, all[0].colour.as_deref()), ("Lunch, then talk", "Room 1, Floor 2", true, Some("purple")));
        assert_eq!(length("P1DT2H").map(|l| (l.days, l.ms)), Some((1, 2 * HOUR)));
        assert!(length("P1H").is_none() && stamp("20260230", &Zone::Utc).is_none() && stamp("20261201T250000", &Zone::Utc).is_none() && rule("FREQ=HOURLY").is_none());
        // A rule that would never end does not hold anybody up.
        let t = std::time::Instant::now();
        found("UID:1 SUMMARY:A DTSTART:10010101T090000Z RRULE:FREQ=DAILY;BYMONTHDAY=31;BYMONTH=2;COUNT=9999999", 1, 9);
        assert!(t.elapsed().as_secs() < 5);
    }
}
