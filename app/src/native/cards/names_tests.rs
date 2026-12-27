//! Every kind of widget in every size, read by a real client of UI Automation from a window that nobody sees.
use super::{board::{self, tests::item}, events::Calendar, face, files, ics::Appointment, kit::*, live, when::{self, Now, Wall, DAY, MIN}};
use crate::{native::hud::spoken::reading::reader::{Found, Reader}, widgets::{Device, Disk, Item, Reminder}, widgets_more::Money};
use serde_json::{json, Value};
use vt_draw::{Canvas, Face, Image, Input, Look2, Name, Role, Sheet};
use vt_search::weather::{Day, Hour, Place, Weather};
use vt_system::usage::{Day as Used, ScreenTime, Total, Used as App};

/// Saturday, 26 December 2026, 9:41.
fn now() -> Now { Now::at(when::moment(&Wall { y: 2026, m: 12, d: 26, h: 9, min: 41, s: 0 })) }
fn data() -> Data {
    let now = now();
    let place = Place { name: "Rajkot".into(), ..Default::default() };
    let hour = |h: u32| Hour { time: format!("2026-12-26T{h:02}:00"), temp: 18. + h as f32, code: 2, rain: 0, day: true };
    let day = |d: u32| Day { date: format!("2026-12-{d}"), code: 0, max: 30., min: -2., ..Default::default() };
    let rates = |usd: f64, inr: f64| [("USD".to_string(), usd), ("INR".to_string(), inr)].into_iter().collect();
    let mut d = Data {
        weather: Some(Weather { place: place.clone(), at: now.ms / 1000, temp: 21.4, code: 2, day: true, hours: (9..20).map(hour).collect(), days: (26..31).map(day).collect(), ..Default::default() }),
        status: Some(Status { battery: Some((64, true)), muted: Some(false), cpu: 17, mem: 61, used_gb: 9.7, whole_gb: 15.8, media: Some(Media { title: "Night Drive".into(), artist: "The Long Weekend".into(), playing: true, at: 82, long: 205, ..Default::default() }), ..Default::default() }),
        reminders: ["Call the printer", "Buy paper"].iter().enumerate().map(|(i, t)| Reminder { id: format!("r{i}"), text: t.to_string(), done: 0 }).collect(),
        devices: vec![Device { name: "Mouse".into(), kind: "mouse".into(), percent: 15 }], disks: vec![Disk { name: "Windows".into(), path: "C:\\".into(), free: 200_000_000_000, total: 500_000_000_000 }],
        screen: Some(ScreenTime {
            since: Some("2026-12-24".into()), week: (20..27).map(|n| Total { date: format!("2026-12-{n}"), seconds: if n > 23 { 3600 * (n - 23) } else { 0 } }).collect(),
            today: Used { seconds: 7500, hours: (0..24).map(|h| match h { 8 => 3600, 9 => 3900, _ => 0 }).collect(), apps: vec![App { name: "Revit".into(), target: String::new(), seconds: 6000 }] },
        }),
        rates: Some(Money { date: "2026-12-24".into(), rates: rates(1.2, 108.), before: Some("2026-12-23".into()), old: rates(1.2, 107.) }),
        language: "en-US".into(), week: when::week("en-US"), ..Default::default()
    };
    d.settings.weather_place = Some(place);
    live::remember(&mut d.past, now.ms, 17);
    let file = |n: &str, what: &str| File { path: format!("C:\\Docs\\{n}"), name: n.into(), what: what.into(), modified: 1, ..Default::default() };
    d.files.insert(files::RECENTS.into(), Ok(("Recents".into(), vec![file("Plan.pdf", "PDF Document"), file("Notes.txt", "Text Document")])));
    d.photos.insert(String::new(), Some(vec!["C:\\Pictures\\Beach.jpg".into()]));
    d.photos.insert("empty".into(), Some(vec![]));
    let at = |min: i64, long: i64, title: &str, place: &str| Appointment { title: title.into(), place: place.into(), start: now.ms + min * MIN, end: now.ms + (min + long) * MIN, all: false, colour: None };
    let mut c = Calendar::default();
    c.took(now.ms, now.t.day(), Ok(("Work".into(), vec![at(-41, 60, "Stand-up", ""), at(79, 60, "Site visit", "Rajkot"), Appointment { start: now.ms + DAY, end: now.ms + DAY + 60 * MIN, ..at(0, 0, "Review", "") }], now.ms / 1000)));
    d.calendars.insert("https://a.example.com/one".into(), c);
    d
}
/// One card in a window of its own.
struct One { i: Item, d: Data, f: Box<dyn Card> }
impl One { fn x(&self) -> Ctx<'_> { Ctx { item: &self.i, d: &self.d, now: now(), mouse: None, press: None, scale: 1.5 } } }
impl Face for One {
    type Msg = ();
    fn paint(&mut self, _: &mut Canvas, _: f64) -> bool { false }
    fn input(&mut self, _: Input, _: &Sheet<()>) {}
    fn told(&mut self, _: (), _: &Sheet<()>) {}
    fn names(&self) -> Vec<Name> { std::iter::once(Name::window(Role::Group, &self.i.kind)).chain(self.f.names(&self.x())).collect() }
}
fn read(a: &Reader, kind: &str, size: &str, opt: Value) -> Found {
    let mut i = item("w", kind, size, 0, 0);
    if !opt.is_null() { i.opt = opt; }
    let look = Look2 { title: "a widget", topmost: false, through: false, focusable: false, class: "MacIntoPcCardNames" };
    let s = vt_draw::open_unseen(look, move |_| {
        let (mut d, mut f) = (data(), face(&i.kind).unwrap());
        // Twice: a photo has to come before it shows.
        for _ in 0..2 {
            let x = Ctx { item: &i, d: &d, now: now(), mouse: None, press: None, scale: 1.5 };
            f.hear(&x);
            for w in f.wants(&x) { if matches!(w, Want::Photo { .. }) { d.pics.insert(w, Some(Pic::new(Image::from_rgba(1, 1, &[9, 9, 9, 255])))); } }
        }
        One { i, d, f }
    }).unwrap();
    let (w, h) = board::css(size);
    let k = s.scale();
    s.place(0, 0, (w * k) as i32, (h * k) as i32);
    std::thread::sleep(std::time::Duration::from_millis(30));
    let f = a.read(s.hwnd());
    s.close();
    println!("--- {kind} {size}\n{}", f.tree());
    // Everything lies on the card, and what is pressed is found at its own middle.
    for (_, e) in f.all().into_iter().skip(1) {
        assert!(e.at[0] >= 0 && e.at[1] >= 0 && e.at[0] + e.at[2] <= (w * k) as i32 + 1 && e.at[1] + e.at[3] <= (h * k) as i32 + 1 && e.at[2] > 0 && e.at[3] > 0, "{kind} {size}: {} at {:?}", e.name, e.at);
        assert!(!e.name.is_empty(), "{kind} {size}: something without a name, {}", e.kind);
    }
    f
}

#[test]
fn every_kind_says_what_the_page_said() {
    let a = Reader::new();
    let has = |f: &Found, all: &[&str]| for t in all { assert!(f.tree().lines().any(|l| l.trim() == *t), "no {t:?} in\n{}", f.tree()); };
    has(&read(&a, "batteries", "m", Value::Null), &["image: Laptop, 64 percent, charging // Laptop, 64%", "image: Mouse, 15 percent // Mouse, 15%"]);
    has(&read(&a, "system", "s", Value::Null), &["button: Processor, 17 percent. Opens Task Manager", "button: Memory, 61 percent. Opens Task Manager"]);
    has(&read(&a, "system", "m", Value::Null), &["button: Processor, 17 percent. Opens Task Manager", "image: The processor over the last two minutes, now 17 percent", "button: Memory, 61 percent, 9.7 of 15.8 GB. Opens Task Manager", "text: Storage, 60 percent, 200 GB free"]);
    has(&read(&a, "music", "s", Value::Null), &["button: Pause", "text: Night Drive", "text: The Long Weekend"]);
    has(&read(&a, "music", "m", Value::Null), &["text: Night Drive", "image: 1:22 of 3:25", "button: Previous Track", "button: Pause", "button: Next Track"]);
    has(&read(&a, "clock", "s", Value::Null), &["image: 9:41 AM, Saturday, December 26"]);
    has(&read(&a, "clock", "s", json!({ "style": "digital", "city": { "name": "Nowhere", "zone": "No/Where" } })), &["image: Nowhere: the time is not known"]);
    let w = read(&a, "world", "m", Value::Null);
    assert!(w.kids.len() == 4 && w.kids[0].name.ends_with(": 9:41 AM, today, day, same time as here") && w.kids[1].name.starts_with("London: ") && w.kids[1..].iter().all(|c| c.name.ends_with("behind") || c.name.ends_with("ahead")));
    has(&read(&a, "calendar", "s", Value::Null), &["button: Today is Saturday, December 26, 2026. Open Today"]);
    has(&read(&a, "calendar", "l", Value::Null), &["button: Today is Saturday, December 26, 2026. Open Today", "text: December 2026", "button: Previous Month", "button: Next Month", "image: December 2026 begins on a Tuesday"]);
    has(&read(&a, "events", "s", Value::Null), &["button: Up Next. Today is Saturday, December 26. Choose a Calendar", "text: Choose a Calendar", "text: Click here and paste its address."]);
    let one = json!({ "source": "https://a.example.com/one" });
    has(&read(&a, "events", "m", one.clone()), &["button: Up Next. Today is Saturday, December 26. Open Today", "list: Today", "list item: Stand-up, Now until 10AM", "text: Tomorrow", "list: Tomorrow"]);
    let l = read(&a, "events", "l", one);
    has(&l, &["text: Today, Saturday, December 26", "list: Today", "text: Tomorrow, Sunday, December 27"]);
    assert!(l.all().iter().any(|e| e.1.name.starts_with("Site visit, 11") && e.1.name.ends_with(", Rajkot")));
    has(&read(&a, "files", "m", Value::Null), &["text: Recents", "group: Files", "button: Plan.pdf, PDF Document // Plan.pdf"]);
    has(&read(&a, "files", "l", Value::Null), &["button: Notes.txt, Text Document, Docs // Notes.txt"]);
    has(&read(&a, "photos", "s", Value::Null), &["button: Open Beach.jpg in Quick Look // Beach.jpg"]);
    has(&read(&a, "photos", "m", json!({ "folder": "empty" })), &["text: No Pictures", "button: Choose a Folder\u{2026}"]);
    has(&read(&a, "shortcuts", "m", json!({ "items": [{ "name": "x", "kind": "action", "target": "mute" }, { "name": "Revit", "kind": "app", "target": "C:\\Revit.exe" }] })), &["group: Shortcuts", "button: Mute (off)", "button: Revit", "button: Add a Shortcut"]);
    for s in ["s", "m", "l"] {
        has(&read(&a, "reminders", s, Value::Null), &["text: Reminders", "text: 2 open", "button: New Reminder", "list: Reminders", "check box: Call the printer (off)", "check box: Buy paper (off)"]);
        has(&read(&a, "notes", s, json!({ "text": "Milk\nBread" })), &["edit: Note = Milk", "Bread"]);
        has(&read(&a, "weather", s, Value::Null), &["button: Weather in Rajkot: 21 degrees, Partly Cloudy, high 30, low minus 2. Open Weather"]);
        assert!(read(&a, "screen", s, Value::Null).kids[0].name.starts_with("Screen Time today: 2 hours 5 minutes. Most of it in the hour from 9 AM, 1 hour 5 minutes. "));
    }
    // The drawn ones: at 9:41 on 26 December, without a place on the map.
    for s in ["s", "m"] {
        has(&read(&a, "record", s, Value::Null), &["button: Pause"]);
        has(&read(&a, "date", s, Value::Null), &["button: Saturday, 26 December 2026"]);
        for k in ["moon", "daylight", "flip"] { assert!(!read(&a, k, s, Value::Null).kids.is_empty(), "{k} says nothing"); }
    }
    for s in ["s", "m", "l"] { for k in ["year", "words"] { assert!(!read(&a, k, s, Value::Null).kids.is_empty(), "{k} says nothing"); } }
    has(&read(&a, "instant", "l", json!({ "folder": "empty" })), &["button: Choose a Folder\u{2026}"]);
    has(&read(&a, "water", "s", json!({ "day": now().t.day(), "count": 3 })), &["button: Add a glass", "button: Take one back", "text: 3 of 8 glasses today"]);
    has(&read(&a, "notes", "s", Value::Null), &["edit: Note // Type a note\u{2026}"]);
    has(&read(&a, "weather", "m", Value::Null), &["list: Next Hours", "list item: Now: 21 degrees, Partly Cloudy", "list item: 10:00 AM: 28 degrees, Partly Cloudy"]);
    has(&read(&a, "weather", "l", Value::Null), &["list: Next Days", "list item: Today: Sunny, low minus 2, high 30", "list item: Sunday: Sunny, low minus 2, high 30"]);
    has(&read(&a, "rates", "l", json!({ "base": "USD", "list": [{ "code": "INR" }, { "code": "XQZ", "name": "Shells" }] })), &["list: 1 US dollar in other currencies", "list item: 1 US dollar is 90.00 Indian rupees, up 0.93 percent since 23 December.", "list item: There is no rate for the Shells.", "text: European Central Bank, 24 December"]);
    has(&read(&a, "screen", "l", Value::Null), &["image: Screen Time today: 2 hours 5 minutes. Most of it in the hour from 9 AM, 1 hour 5 minutes. Days before: Thursday, 1 hour; Friday, 2 hours. Most used: Revit, 1 hour 40 minutes. Average 2 hours a day."]);
}
