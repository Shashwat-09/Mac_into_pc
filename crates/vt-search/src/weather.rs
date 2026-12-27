//! Weather and places from Open-Meteo (no key, no account). Only the coordinates or the typed name of a place are sent.
use crate::{Hit, Kind, ANSWER, WORD};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{ErrorKind, Read};
use std::net::IpAddr;
use std::time::Duration;
use ureq::unversioned::{resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver}, transport::{DefaultConnector, NextTimeout}};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Place {
    pub name: String,
    /// "Gujarat, India"
    pub region: String,
    pub lat: f64,
    pub lon: f64,
    /// "Asia/Kolkata"
    pub zone: String,
}
/// Always Celsius and km/h; the page converts. `code` is a WMO weather code.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Weather {
    pub place: Place,
    /// Unix time of the reading.
    pub at: i64,
    pub temp: f32, pub feels: f32, pub code: u8, pub day: bool, pub humidity: u8, pub wind: f32, pub wind_from: u16,
    /// Highest in the next hours.
    pub rain_chance: u8,
    pub uv: f32,
    pub hours: Vec<Hour>,
    pub days: Vec<Day>,
}
/// `time`: local time of the place, "2026-12-22T14:00".
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Hour { pub time: String, pub temp: f32, pub code: u8, pub rain: u8, pub day: bool }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Day { pub date: String, pub code: u8, pub max: f32, pub min: f32, pub rain: u8, pub sunrise: String, pub sunset: String }

const FIND_URL: &str = "https://geocoding-api.open-meteo.com/v1/search";
const FETCH_URL: &str = "https://api.open-meteo.com/v1/forecast";
const CURRENT: &str = "temperature_2m,apparent_temperature,relative_humidity_2m,is_day,weather_code,wind_speed_10m,wind_direction_10m,uv_index";
const HOURLY: &str = "temperature_2m,weather_code,precipitation_probability,is_day";
const DAILY: &str = "weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,sunrise,sunset";
/// A real answer is under 10 KB.
const MAX_ANSWER: u64 = 256 * 1024;
/// An older reading says how old it is: seconds.
const OLD: i64 = 3 * 3600;
/// "The next hours" of `rain_chance`.
const SOON: usize = 6;

const NO_ANSWER: &str = "The weather service did not answer. Check your internet connection.";
const UNREADABLE: &str = "The weather service sent an answer Mac_into_pc cannot read.";

/// Places with that name, best known first. Blocking, up to 8 seconds.
pub fn find(q: &str) -> Result<Vec<Place>, String> {
    let q: String = q.trim().chars().take(100).collect();
    places(&get(FIND_URL, &[("name", &q), ("count", "6"), ("language", "en"), ("format", "json")])?).ok_or_else(|| UNREADABLE.to_string())
}

/// Blocking, up to 8 seconds.
pub fn fetch(place: &Place) -> Result<Weather, String> {
    // Two decimals are about a kilometre: enough for the weather, and not an address.
    let (lat, lon) = (format!("{:.2}", place.lat), format!("{:.2}", place.lon));
    let text = get(FETCH_URL, &[
        ("latitude", &lat), ("longitude", &lon), ("current", CURRENT), ("hourly", HOURLY), ("daily", DAILY),
        ("forecast_hours", "24"), ("forecast_days", "7"), ("timezone", "auto"),
    ])?;
    weather(&text, place).ok_or_else(|| UNREADABLE.to_string())
}

fn get(url: &str, query: &[(&str, &str)]) -> Result<String, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(8)))
        .user_agent("Mac_into_pc")
        .https_only(true)
        .build()
        .into();
    let mut answer = agent.get(url).query_pairs(query.iter().copied()).call().map_err(|_| NO_ANSWER.to_string())?;
    answer.body_mut().with_config().limit(MAX_ANSWER).read_to_string().map_err(|_| NO_ANSWER.to_string())
}

/// What came back from one address.
#[derive(Debug, PartialEq)]
pub enum Page {
    Body(Vec<u8>),
    /// To this address, as it was written there: whoever asked decides whether to follow.
    Moved(String),
    /// Another answer than 200 and its like.
    Status(u16),
    TooBig,
    /// The name leads only to addresses that `may` does not allow.
    Barred,
}

/// Asks for one https address, for whoever has checked it; redirects are not followed. `may`: which machines the name may lead to.
/// None: no answer. The address is in no error, because it may be a secret. Blocking, up to `limit`.
pub fn page(url: &str, most: u64, limit: Duration, may: fn(IpAddr) -> bool) -> Option<Page> {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(limit))
        .user_agent("Mac_into_pc")
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .proxy(None) // it would look up the name itself, past `may`
        .build();
    let agent = ureq::Agent::with_parts(config, DefaultConnector::default(), Allowed(may, DefaultResolver::default()));
    let mut answer = match agent.get(url).call() {
        Ok(a) => a,
        Err(ureq::Error::Io(e)) if e.kind() == ErrorKind::PermissionDenied && e.get_ref().is_some_and(|e| e.to_string() == BARRED) => return Some(Page::Barred),
        Err(_) => return None,
    };
    match (answer.status().as_u16(), answer.headers().get("location")) {
        (200..=299, _) => up_to(answer.body_mut().as_reader(), most),
        (301 | 302 | 303 | 307 | 308, Some(to)) => Some(Page::Moved(String::from_utf8_lossy(to.as_bytes()).into_owned())),
        (status, _) => Some(Page::Status(status)),
    }
}

/// What is packed counts as it is unpacked.
fn up_to(body: impl Read, most: u64) -> Option<Page> {
    let mut bytes = Vec::new();
    body.take(most + 1).read_to_end(&mut bytes).ok()?;
    Some(if bytes.len() as u64 > most { Page::TooBig } else { Page::Body(bytes) })
}

const BARRED: &str = "not outside";
/// Looks names up and leaves out what is not allowed, so that the connection goes to an address that was checked.
#[derive(Debug)]
struct Allowed(fn(IpAddr) -> bool, DefaultResolver);
impl Resolver for Allowed {
    fn resolve(&self, uri: &ureq::http::Uri, config: &ureq::config::Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let mut allowed = self.empty();
        self.1.resolve(uri, config, timeout)?.iter().filter(|a| (self.0)(a.ip())).for_each(|a| allowed.push(*a));
        if allowed.is_empty() { return Err(ureq::Error::Io(std::io::Error::new(ErrorKind::PermissionDenied, BARRED))); }
        Ok(allowed)
    }
}

fn text(v: &Value) -> String { v.as_str().unwrap_or_default().chars().take(100).collect() }
fn number(v: &Value) -> Option<f32> { v.as_f64().map(|n| n as f32).filter(|n| n.is_finite()) }
fn percent(v: &Value) -> u8 { v.as_f64().unwrap_or(0.0).round().clamp(0.0, 100.0) as u8 }
fn code(v: &Value) -> u8 { v.as_f64().unwrap_or(0.0).clamp(0.0, 99.0) as u8 }
/// 1 by day, 0 by night. Without a word on it: day.
fn is_day(v: &Value) -> bool { v.as_f64() != Some(0.0) }

/// None when it is not an answer to our question at all; a place without a name or coordinates is left out.
fn places(json: &str) -> Option<Vec<Place>> {
    let v: Value = serde_json::from_str(json).ok()?;
    // No "results" at all means that nothing was found.
    let list = v.as_object()?.get("results").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let place = |p: &Value| {
        let name = text(&p["name"]);
        let (lat, lon) = (p["latitude"].as_f64()?, p["longitude"].as_f64()?);
        let on_the_map = (-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon);
        let mut region: Vec<String> = [&p["admin1"], &p["country"]].into_iter().map(text).filter(|r| !r.is_empty() && *r != name).collect();
        region.dedup();
        (on_the_map && !name.is_empty()).then(|| Place { name, region: region.join(", "), lat, lon, zone: text(&p["timezone"]) })
    };
    Some(list.iter().filter_map(place).take(6).collect())
}

/// Only the temperature now is a must; whatever else is missing stays empty, and an hour or day without numbers is left out.
fn weather(json: &str, place: &Place) -> Option<Weather> {
    let v: Value = serde_json::from_str(json).ok()?;
    let now = &v["current"];
    let temp = number(&now["temperature_2m"])?;
    let list = |part: &'static str| v[part]["time"].as_array().map(Vec::as_slice).unwrap_or_default().iter().enumerate();
    let hours: Vec<Hour> = list("hourly")
        .filter_map(|(i, time)| {
            let at = |name: &str| &v["hourly"][name][i];
            Some(Hour {
                time: time.as_str()?.to_string(), temp: number(at("temperature_2m"))?, code: code(at("weather_code")),
                rain: percent(at("precipitation_probability")), day: is_day(at("is_day")),
            })
        })
        .take(24)
        .collect();
    let days: Vec<Day> = list("daily")
        .filter_map(|(i, date)| {
            let at = |name: &str| &v["daily"][name][i];
            Some(Day {
                date: date.as_str()?.to_string(), code: code(at("weather_code")),
                max: number(at("temperature_2m_max"))?, min: number(at("temperature_2m_min"))?,
                rain: percent(at("precipitation_probability_max")), sunrise: text(at("sunrise")), sunset: text(at("sunset")),
            })
        })
        .take(7)
        .collect();
    // The time is local to the place.
    let local = now["time"].as_str().and_then(crate::time::unix_from_iso);
    Some(Weather {
        place: place.clone(),
        at: local.map_or_else(unix_now, |t| t - v["utc_offset_seconds"].as_i64().unwrap_or(0).clamp(-86_400, 86_400)),
        temp,
        feels: number(&now["apparent_temperature"]).unwrap_or(temp),
        code: code(&now["weather_code"]),
        day: is_day(&now["is_day"]),
        humidity: percent(&now["relative_humidity_2m"]),
        wind: number(&now["wind_speed_10m"]).unwrap_or(0.0),
        wind_from: now["wind_direction_10m"].as_f64().unwrap_or(0.0).rem_euclid(360.0) as u16,
        rain_chance: hours.iter().take(SOON).map(|h| h.rain).max().unwrap_or(0),
        uv: number(&now["uv_index"]).unwrap_or(0.0),
        hours,
        days,
    })
}

/// A WMO weather code in words.
pub fn words(code: u8) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51 | 53 | 55 => "Drizzle",
        56 | 57 | 66 | 67 => "Freezing rain",
        61 => "Light rain",
        63 => "Rain",
        65 => "Heavy rain",
        71 => "Light snow",
        73 | 77 => "Snow",
        75 => "Heavy snow",
        80..=82 => "Showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        96 | 99 => "Thunderstorm with hail",
        _ => "Mixed weather",
    }
}

fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn degrees(celsius: f32, fahrenheit: bool) -> String {
    let t = if fahrenheit { celsius * 1.8 + 32.0 } else { celsius };
    // As a whole number there is no "-0".
    format!("{}\u{b0}", t.round() as i32)
}

/// "weather", "weather rajkot", "weather in rajkot", "rajkot weather": only the kept place is known.
pub(crate) fn hit(q: &str, kept: Option<&Weather>, fahrenheit: bool) -> Option<Hit> {
    hit_at(q, kept, fahrenheit, unix_now())
}

fn hit_at(q: &str, kept: Option<&Weather>, fahrenheit: bool, now: i64) -> Option<Hit> {
    if q.len() > 200 {
        return None;
    }
    let q = q.to_lowercase();
    let typed = q.strip_prefix("weather").filter(|r| r.is_empty() || r.starts_with(' ')).or_else(|| q.strip_suffix(" weather"))?.trim();
    let typed = typed.strip_prefix("in ").unwrap_or(typed).trim();
    let hit = |title, subtitle, target: &str, score| Some(Hit { kind: Kind::Weather, title, subtitle, target: target.into(), score, modified: None, size: None });
    let Some(w) = kept else {
        let text = "Choose a place for the weather";
        // The word alone may just as well mean an app.
        return typed.is_empty().then(|| hit(text.into(), "Mac_into_pc settings".into(), "settings", WORD)).flatten();
    };
    let name = &w.place.name;
    if !name.to_lowercase().starts_with(typed) {
        return None;
    }
    if w.at == 0 {
        return hit(format!("No weather for {name} yet"), "It comes as soon as the weather service answers".into(), "", WORD);
    }
    let range = w.days.first().map(|d| format!(", {} / {}", degrees(d.max, fahrenheit), degrees(d.min, fahrenheit))).unwrap_or_default();
    let age = now.saturating_sub(w.at);
    let age = if age > OLD { format!(", {} h ago", age / 3600) } else { String::new() };
    hit(format!("{} in {name}", degrees(w.temp, fahrenheit)), format!("{}{range}{age}", words(w.code)), "", ANSWER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_is_read_up_to_its_limit() {
        assert_eq!(up_to(&b"12345"[..], 5), Some(Page::Body(b"12345".to_vec())));
        assert_eq!(up_to(&b"123456"[..], 5), Some(Page::TooBig));
        assert_eq!(up_to(std::io::repeat(7), 1 << 20), Some(Page::TooBig), "one that never ends");
    }

    /// Only this PC: a listener that must hear nothing.
    #[test]
    fn a_name_that_leads_to_a_barred_machine_is_not_called() {
        let door = std::net::TcpListener::bind("127.0.0.1:0").expect("listener");
        door.set_nonblocking(true).expect("listener");
        let url = format!("https://localhost:{}/secret", door.local_addr().expect("port").port());
        assert_eq!(page(&url, 100, Duration::from_secs(5), |ip| !ip.is_loopback()), Some(Page::Barred));
        assert_eq!(door.accept().map(|_| ()).map_err(|e| e.kind()), Err(ErrorKind::WouldBlock), "nobody knocked");
        assert_eq!(page(&url.replace("https", "http"), 100, Duration::from_secs(5), |_| true), None, "only https");
        assert!(door.accept().is_err());
    }

    /// Written by hand after the documented format.
    const FORECAST: &str = r#"{"latitude":22.3125,"longitude":70.8125,"generationtime_ms":0.2,"utc_offset_seconds":19800,"timezone":"Asia/Kolkata",
        "timezone_abbreviation":"GMT+5:30","elevation":128.0,"current_units":{"time":"iso8601","temperature_2m":"\u00b0C"},
        "current":{"time":"2026-12-22T19:30","interval":900,"temperature_2m":21.4,"apparent_temperature":20.1,"relative_humidity_2m":48,"is_day":0,
            "weather_code":2,"wind_speed_10m":11.2,"wind_direction_10m":360,"uv_index":0.05},
        "hourly":{"time":["2026-12-22T19:00","2026-12-22T20:00","2026-12-22T21:00"],"temperature_2m":[21.6,null,19.8],"weather_code":[2,2,61],
            "precipitation_probability":[5,90,40],"is_day":[0,0,0]},
        "daily":{"time":["2026-12-22","2026-12-23"],"weather_code":[2,95],"temperature_2m_max":[28.4,27.0],"temperature_2m_min":[12.6,13.1],
            "precipitation_probability_max":[40,null],"sunrise":["2026-12-22T07:21","2026-12-23T07:21"],"sunset":["2026-12-22T18:09","2026-12-23T18:10"]}}"#;
    const PLACES: &str = r#"{"results":[
        {"id":1258847,"name":"Rajkot","latitude":22.29161,"longitude":70.79322,"elevation":134.0,"feature_code":"PPL","country_code":"IN",
            "timezone":"Asia/Kolkata","population":1177362,"country":"India","admin1":"Gujarat"},
        {"name":"Singapore","latitude":1.28967,"longitude":103.85007,"timezone":"Asia/Singapore","country":"Singapore"},
        {"name":"Nowhere"},{"name":"Off the map","latitude":95,"longitude":0},{"latitude":1,"longitude":1}],"generationtime_ms":0.7}"#;

    fn rajkot() -> Place {
        Place { name: "Rajkot".into(), region: "Gujarat, India".into(), lat: 22.29161, lon: 70.79322, zone: "Asia/Kolkata".into() }
    }

    #[test]
    fn a_full_answer() {
        let w = weather(FORECAST, &rajkot()).expect("weather");
        assert_eq!(w.place, rajkot());
        assert_eq!(w.at, 1_797_948_000, "14:00 UTC");
        assert_eq!((w.temp, w.feels, w.code, w.day, w.humidity, w.wind, w.wind_from, w.uv), (21.4, 20.1, 2, false, 48, 11.2, 0, 0.05));
        assert_eq!(w.hours.len(), 2, "the hour without a temperature is left out");
        assert_eq!(w.hours[1], Hour { time: "2026-12-22T21:00".into(), temp: 19.8, code: 61, rain: 40, day: false });
        assert_eq!(w.rain_chance, 40);
        assert_eq!(w.days.len(), 2);
        assert_eq!(w.days[1], Day { date: "2026-12-23".into(), code: 95, max: 27.0, min: 13.1, rain: 0, sunrise: "2026-12-23T07:21".into(), sunset: "2026-12-23T18:10".into() });
    }

    #[test]
    fn a_poor_answer() {
        let w = weather(r#"{"current":{"temperature_2m":-3},"hourly":{"time":[1,"x"]},"daily":[]}"#, &rajkot()).expect("weather");
        assert_eq!((w.temp, w.feels, w.day, w.hours.len(), w.days.len()), (-3.0, -3.0, true, 0, 0));
        assert!(w.at > 1_700_000_000);
        let odd = r#"{"utc_offset_seconds":"x","current":{"time":"never","temperature_2m":5,"weather_code":-4,"relative_humidity_2m":900,"wind_direction_10m":-90}}"#;
        let w = weather(odd, &rajkot()).expect("weather");
        assert_eq!((w.code, w.humidity, w.wind_from), (0, 100, 270));
        for bad in ["", "[]", "null", "<html>", r#"{"error":true,"reason":"no"}"#, r#"{"current":{"temperature_2m":null}}"#, &FORECAST[..FORECAST.len() / 2]] {
            assert_eq!(weather(bad, &rajkot()), None, "{bad}");
        }
    }

    #[test]
    fn found_places() {
        let list = places(PLACES).expect("places");
        assert_eq!(list.len(), 2);
        assert_eq!(list[0], rajkot());
        assert_eq!((list[1].name.as_str(), list[1].region.as_str()), ("Singapore", ""));
        assert_eq!(places(r#"{"generationtime_ms":0.5}"#), Some(Vec::new()), "nothing found");
        for bad in ["", "[]", "<html>"] {
            assert_eq!(places(bad), None, "{bad}");
        }
    }

    #[test]
    fn errors_are_sentences_for_the_user() {
        for e in [NO_ANSWER, UNREADABLE] {
            assert!(e.len() < 90 && e.starts_with(char::is_uppercase) && e.ends_with('.'), "{e}");
        }
    }

    #[test]
    fn the_hit() {
        let w = weather(FORECAST, &rajkot()).expect("weather");
        let shown = |q: &str, w: Option<&Weather>, f| hit_at(q, w, f, 1_797_948_000).map(|h| (h.title, h.subtitle, h.target));
        let some = |a: &str, b: &str, c: &str| Some((a.to_string(), b.to_string(), c.to_string()));
        for q in ["weather", "Weather Rajkot", "weather in rajkot", "rajkot weather", "weather raj"] {
            assert_eq!(shown(q, Some(&w), false), some("21\u{b0} in Rajkot", "Partly cloudy, 28\u{b0} / 13\u{b0}", ""), "{q}");
        }
        assert_eq!(shown("weather", Some(&w), true), some("71\u{b0} in Rajkot", "Partly cloudy, 83\u{b0} / 55\u{b0}", ""));
        let aged = |seconds| hit_at("weather", Some(&w), false, w.at + seconds).map(|h| h.subtitle).unwrap_or_default();
        assert_eq!(aged(5 * 3600 + 1800), "Partly cloudy, 28\u{b0} / 13\u{b0}, 5 h ago");
        assert_eq!(aged(OLD + 1), "Partly cloudy, 28\u{b0} / 13\u{b0}, 3 h ago");
        for fresh in [OLD, 0, -7200] {
            assert_eq!(aged(fresh), "Partly cloudy, 28\u{b0} / 13\u{b0}", "{fresh}");
        }
        for q in ["weather london", "weathering", "the weather today", "rajkot", "weather rajkot tomorrow"] {
            assert_eq!(shown(q, Some(&w), false), None, "{q}");
        }
        assert_eq!(shown("weather", None, false), some("Choose a place for the weather", "Mac_into_pc settings", "settings"));
        assert_eq!(shown("weather rajkot", None, false), None);
        let waiting = Weather { place: rajkot(), ..Weather::default() };
        assert_eq!(shown("weather", Some(&waiting), false).map(|h| h.0).as_deref(), Some("No weather for Rajkot yet"));
        assert_eq!(degrees(-0.3, false), "0\u{b0}");
    }

    /// Asks the real service: cargo test -p vt-search -- --ignored --nocapture paris
    #[test]
    #[ignore = "uses the internet"]
    fn paris() {
        let place = find("Paris").expect("places").into_iter().next().expect("Paris");
        let w = fetch(&place).expect("weather");
        println!("{} in {} ({}), {}, reading of {}, {} hours, {} days", degrees(w.temp, false), place.name, place.region, words(w.code), w.at, w.hours.len(), w.days.len());
        assert_eq!((place.region.ends_with("France"), w.hours.len(), w.days.len()), (true, 24, 7));
        assert!(w.days.iter().all(|d| d.sunrise.starts_with(&d.date)));
    }
}
