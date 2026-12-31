//! The words and signs in the bar: the clock, the weather, what the hints say. From ui/menubar.js and ui/weather-icons.js.
use vt_system::{Battery, Media, Wifi};
use windows::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn now() -> SYSTEMTIME { unsafe { GetLocalTime() } }
/// "Sat Dec 26  9:41 AM"
pub fn clock(t: &SYSTEMTIME, h24: bool, seconds: bool) -> String {
    let (h, m) = (t.wHour, t.wMinute);
    let sec = if seconds { format!(":{:02}", t.wSecond) } else { String::new() };
    let time = if h24 { format!("{h:02}:{m:02}{sec}") } else { format!("{}:{m:02}{sec}\u{202f}{}", if h % 12 == 0 { 12 } else { h % 12 }, if h < 12 { "AM" } else { "PM" }) };
    let (day, month) = (DAYS[t.wDayOfWeek as usize % 7], MONTHS[(t.wMonth.max(1) as usize - 1) % 12]);
    format!("{day} {month} {}  {time}", t.wDay)
}
/// Milliseconds until the clock shows something else. Aimed at the next boundary every time, so it cannot drift.
pub fn step(t: &SYSTEMTIME, seconds: bool) -> u32 {
    let ms = t.wMilliseconds as u32;
    if seconds { 1000 - ms.min(999) } else { 60_000 - (t.wSecond as u32 * 1000 + ms).min(59_999) }
}

// ---------- weather ----------
const SUN: &str = "M12 7.75a4.25 4.25 0 1 0 0 8.5 4.25 4.25 0 0 0 0-8.5ZM12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.28 5.28 6.7 6.7M17.3 17.3l1.42 1.42M5.28 18.72 6.7 17.3M17.3 6.7l1.42-1.42";
const MOON: &str = "M20 14.2A8.2 8.2 0 1 1 9.8 4 7.6 7.6 0 0 0 20 14.2Z";
const SUN_CLOUD: &str = "M9.5 20a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 18.5 20ZM5.6 11.1a3.6 3.6 0 1 1 5.6-4.1M8 1.6v1.2M1.6 8h1.2M3.5 3.5l.85.85M12.5 3.5l-.85.85";
const MOON_CLOUD: &str = "M9.5 20a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 18.5 20ZM4.9 11.6A5.3 5.3 0 0 1 7.2 2.4 5 5 0 0 0 9.6 7.6";
const CLOUD: &str = "M7 18.5a4 4 0 0 1-.5-7.97 5.5 5.5 0 0 1 10.6-1.5A4.75 4.75 0 0 1 17 18.5Z";
const FOG: &str = "M7.5 15a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 16.5 15ZM4 18.25h12M8 21.5h12";
const RAIN: &str = "M7.5 15a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 16.5 15ZM8.5 18l-1 3M12.5 18l-1 3M16.5 18l-1 3";
const SNOW: &str = "M7.5 15a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 16.5 15ZM8 18.5h.01M12 18.5h.01M16 18.5h.01M10 21.5h.01M14 21.5h.01";
const STORM: &str = "M7.5 15a3.5 3.5 0 0 1-.4-6.98 5 5 0 0 1 9.6-1.2A4.1 4.1 0 0 1 16.5 15ZM12.75 12.5 10 17.25h4L11.25 22";

/// The path of the sign for a WMO weather code, on a field of 24. `day`: the sun is up.
pub fn sky(code: u8, day: bool) -> &'static str {
    match code {
        0 | 1 => if day { SUN } else { MOON },
        2 => if day { SUN_CLOUD } else { MOON_CLOUD },
        45 | 48 => FOG,
        95.. => STORM,
        71..=77 | 85 | 86 => SNOW,
        51.. => RAIN,
        _ => CLOUD,
    }
}
fn weather(code: u8, day: bool) -> &'static str {
    match code {
        0 => if day { "Sunny" } else { "Clear" }, 1 => if day { "Mostly sunny" } else { "Mostly clear" },
        2 => "Partly cloudy", 3 => "Cloudy", 45 => "Fog", 48 => "Freezing fog", 51 => "Light drizzle", 53 => "Drizzle", 55 => "Heavy drizzle", 56 | 57 => "Freezing drizzle",
        61 => "Light rain", 63 => "Rain", 65 => "Heavy rain", 66 | 67 => "Freezing rain", 71 => "Light snow", 73 => "Snow", 75 => "Heavy snow", 77 => "Snow grains",
        80 => "Light showers", 81 => "Showers", 82 => "Heavy showers", 85 => "Snow showers", 86 => "Heavy snow showers", 95 => "Thunderstorm", 96 | 99 => "Thunderstorm with hail",
        _ => "Unknown",
    }
}
/// What the bar shows of it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sky { pub temp: f32, pub code: u8, pub day: bool, pub place: String }
impl Sky {
    pub fn degrees(&self, fahrenheit: bool) -> String {
        let t = self.temp as f64;
        // Math.round: a half goes up, also below zero.
        let deg = (if fahrenheit { t * 9. / 5. + 32. } else { t } + 0.5).floor() as i64;
        format!("{deg}{}", if fahrenheit { "\u{b0}F" } else { "\u{b0}" })
    }
    pub fn hint(&self) -> String { format!("{} in {}", weather(self.code, self.day), self.place) }
}

// ---------- signs and hints ----------
/// The sign of the network, and whether it is faint. A cable comes first, as in Windows: what goes through the air is not used then.
/// Faint waves: Wi-Fi is on and not connected to anything.
pub fn link(w: &Wifi, cable: Option<bool>) -> (&'static str, bool) { if cable == Some(true) { ("ethernet", false) } else { (waves(w), idle(w)) } }
pub fn linked(w: &Wifi, cable: Option<bool>) -> String { if cable == Some(true) { "Ethernet, connected".into() } else { wifi(w) } }
/// Windows may keep the name to itself, but then it still tells how strong the signal is.
fn idle(w: &Wifi) -> bool { w.on && w.ssid.is_none() && w.signal.is_none() }
fn waves(w: &Wifi) -> &'static str {
    match w.signal.unwrap_or(100) { _ if !w.on => "wifioff", ..=24 => "wifi1", 25..=49 => "wifi2", 50..=74 => "wifi3", _ => "wifi" }
}
fn wifi(w: &Wifi) -> String { if idle(w) { "Wi-Fi, not connected".into() } else if w.on { format!("Wi-Fi, {}", w.ssid.as_deref().unwrap_or("on")) } else { "Wi-Fi off".into() } }
pub fn battery(b: &Battery) -> String { format!("Battery {}%{}", b.percent, if b.charging { ", charging" } else { "" }) }
pub fn media(m: &Media) -> String {
    let what: Vec<&str> = [m.title.as_str(), &m.artist].into_iter().filter(|s| !s.is_empty()).collect();
    format!("{}: {}", if m.playing { "Playing" } else { "Paused" }, if what.is_empty() { m.app.clone() } else { what.join(", ") })
}
/// A sentence for the user, or `other` when it is none that can be shown.
pub fn why(e: &str, other: &str) -> String { if !e.trim().is_empty() && e.encode_utf16().count() <= 90 { e.into() } else { other.into() } }

#[cfg(test)]
mod tests {
    use super::*;
    const JS: &str = include_str!("../../../../ui/weather-icons.js");

    fn at(h: u16, m: u16, s: u16, ms: u16) -> SYSTEMTIME { SYSTEMTIME { wYear: 2026, wMonth: 12, wDayOfWeek: 6, wDay: 5, wHour: h, wMinute: m, wSecond: s, wMilliseconds: ms } }

    #[test]
    fn the_clock_reads_as_in_the_page() {
        for (t, h24, sec, says) in [
            (at(0, 5, 9, 0), false, false, "Sat Dec 5  12:05\u{202f}AM"), (at(12, 0, 0, 0), false, false, "Sat Dec 5  12:00\u{202f}PM"), (at(21, 41, 7, 0), false, true, "Sat Dec 5  9:41:07\u{202f}PM"),
            (at(9, 41, 7, 0), true, false, "Sat Dec 5  09:41"), (at(0, 1, 2, 0), true, true, "Sat Dec 5  00:01:02"),
        ] { assert_eq!(clock(&t, h24, sec), says); }
    }

    #[test]
    fn it_wakes_at_the_next_boundary_and_not_before() {
        assert_eq!([step(&at(1, 1, 1, 0), true), step(&at(1, 1, 1, 999), true), step(&at(1, 1, 0, 0), false), step(&at(1, 1, 59, 990), false)], [1000, 1, 60_000, 10]);
    }

    #[test]
    fn the_signs_are_those_of_the_pages() {
        let part = |name: &str| JS.split(&format!("  {name}: ")).nth(1).unwrap().split('\n').next().unwrap().trim_end_matches(',').to_string();
        let constant = |name: &str| JS.split(&format!("{name} = \"")).nth(1).unwrap().split('"').next().unwrap().to_string();
        let whole = |name: &str| part(name).split(" + ").map(|p| if p.starts_with('"') { p.trim_matches('"').to_string() } else { constant(p) }).collect::<String>();
        for (name, code, day) in [("sun", 1, true), ("moon", 0, false), ("sunCloud", 2, true), ("moonCloud", 2, false), ("cloud", 3, true), ("fog", 48, true), ("rain", 61, true), ("rain", 82, true), ("snow", 73, true), ("snow", 86, false), ("storm", 99, true)] {
            assert_eq!(sky(code, day), whole(name), "{name}");
        }
        for (code, name) in JS.split("const NAMES = {").nth(1).unwrap().split("};").next().unwrap().split(", ").flat_map(|p| p.split(",\n")).filter_map(|p| p.trim().split_once(": ")) {
            assert_eq!(weather(code.parse().unwrap(), true), name.trim_matches(['"', ',']), "{code}");
        }
        assert_eq!((weather(0, true), weather(0, false), weather(1, false), weather(9, true)), ("Sunny", "Clear", "Mostly clear", "Unknown"));
    }

    #[test]
    fn hints_and_figures() {
        let s = |temp| Sky { temp, code: 2, day: true, place: "Rajkot".into() };
        assert_eq!((s(21.5).degrees(false), s(-0.5).degrees(false), s(-1.5).degrees(false), s(21.4).degrees(true)), ("22\u{b0}".into(), "0\u{b0}".into(), "-1\u{b0}".into(), "71\u{b0}F".into()));
        assert_eq!(s(1.).hint(), "Partly cloudy in Rajkot");
        let w = |on, signal| Wifi { available: true, on, ssid: Some("Home".into()), signal };
        assert_eq!([w(false, Some(90)), w(true, Some(24)), w(true, Some(25)), w(true, Some(74)), w(true, Some(75)), w(true, None)].map(|w| waves(&w)), ["wifioff", "wifi1", "wifi2", "wifi3", "wifi", "wifi"]);
        assert_eq!((wifi(&w(true, None)), wifi(&w(false, None))), ("Wi-Fi, Home".into(), "Wi-Fi off".into()));
        let nowhere = Wifi { ssid: None, ..w(true, None) };
        assert_eq!([(&nowhere, None), (&nowhere, Some(false)), (&nowhere, Some(true)), (&w(true, Some(30)), Some(true)), (&w(false, None), Some(false))].map(|(w, c)| (link(w, c), linked(w, c))), [
            (("wifi", true), "Wi-Fi, not connected".to_string()), (("wifi", true), "Wi-Fi, not connected".into()), (("ethernet", false), "Ethernet, connected".into()),
            (("ethernet", false), "Ethernet, connected".into()), (("wifioff", false), "Wi-Fi off".into())]);
        assert_eq!(wifi(&Wifi { ssid: None, ..w(true, Some(60)) }), "Wi-Fi, on", "connected, and the name is kept private");
        let m = Media { title: "Night Drive".into(), artist: "The Long Weekend".into(), app: "Spotify".into(), playing: true, ..Media::default() };
        assert_eq!((media(&m), media(&Media { title: String::new(), artist: String::new(), playing: false, ..m })), ("Playing: Night Drive, The Long Weekend".into(), "Paused: Spotify".into()));
        assert_eq!((why("No.", "x"), why(" ", "x"), why(&"a".repeat(91), "x")), ("No.".into(), "x".into(), "x".into()));
    }
}
