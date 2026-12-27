//! Units and currencies: "10 km to miles", "72f in c", "5'11 to cm", "$34 to inr".
use crate::calc::{float_text, group, number, plain, times};
use crate::{Hit, Kind, ANSWER};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RATES_URL: &str = "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml";
const RATES_AGE: Duration = Duration::from_secs(12 * 3600);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Dim { Length, Area, Weight, Volume, Data, Time, Speed, Celsius, Fahrenheit, Kelvin }
use Dim::*;

impl Dim {
    fn is_temperature(self) -> bool {
        matches!(self, Celsius | Fahrenheit | Kelvin)
    }
}

/// (kind, size in the base unit, label, spellings). A plural "s" is accepted for all of them.
type Row = (Dim, f64, &'static str, &'static [&'static str]);

const FOOT: f64 = 0.3048;
const UNITS: &[Row] = &[
    (Length, 0.001, "mm", &["mm", "millimetre", "millimeter"]),
    (Length, 0.01, "cm", &["cm", "centimetre", "centimeter"]),
    (Length, 1.0, "m", &["m", "metre", "meter", "mtr"]),
    (Length, 1000.0, "km", &["km", "kilometre", "kilometer"]),
    (Length, INCH, "in", &["in", "inch", "inches", "\"", "\u{201d}", "\u{2033}"]),
    (Length, FOOT, "ft", &["ft", "foot", "feet", "'", "\u{2019}", "\u{2032}"]),
    (Length, 0.9144, "yd", &["yd", "yard"]),
    (Length, 1609.344, "mi", &["mi", "mile"]),
    // Square metres. "sq <length>" is worked out in unit().
    (Area, 43_560.0 * FOOT * FOOT, "acres", &["acre", "ac"]),
    (Area, 10_000.0, "ha", &["hectare", "ha"]),
    (Area, 1089.0 * FOOT * FOOT, "guntha", &["guntha", "gunta"]),
    // Differs from state to state, so the answer says which one is meant: see spelled_out().
    (Area, 2378.0, "vigha", &["vigha", "gujarat vigha"]),
    (Area, FOOT * FOOT, "sq ft", &["sft"]),
    (Weight, 0.001, "mg", &["mg", "milligram", "milligramme"]),
    (Weight, 1.0, "g", &["g", "gm", "gram", "gramme"]),
    (Weight, 1000.0, "kg", &["kg", "kilo", "kilogram", "kilogramme"]),
    // A ton here is the metric one.
    (Weight, 1_000_000.0, "tonnes", &["tonne", "t", "ton", "metric ton"]),
    (Weight, 6350.29318, "st", &["stone", "st"]),
    (Weight, 28.349523125, "oz", &["oz", "ounce"]),
    (Weight, 453.59237, "lb", &["lb", "pound"]),
    // Millilitres; gallon and cup are the US ones.
    (Volume, 1.0, "ml", &["ml", "millilitre", "milliliter"]),
    (Volume, 1000.0, "l", &["l", "litre", "liter", "ltr"]),
    (Volume, 3785.411784, "US gal", &["gal", "gallon", "us gal", "us gallon"]),
    (Volume, 4546.09, "UK gal", &["uk gal", "uk gallon", "imperial gallon"]),
    (Volume, 236.5882365, "US cups", &["cup", "us cup"]),
    (Volume, 473.176473, "US pt", &["pint", "pt", "us pint", "us pt"]),
    (Volume, 568.26125, "UK pt", &["uk pint", "uk pt", "imperial pint"]),
    (Data, 1.0, "bytes", &["b", "byte"]),
    (Data, 1024.0, "KB", &["kb", "kilobyte"]),
    (Data, 1_048_576.0, "MB", &["mb", "megabyte"]),
    (Data, 1_073_741_824.0, "GB", &["gb", "gigabyte"]),
    (Data, 1_099_511_627_776.0, "TB", &["tb", "terabyte"]),
    (Time, 1.0, "s", &["s", "sec", "second"]),
    (Time, 60.0, "min", &["min", "minute"]),
    (Time, 3600.0, "h", &["h", "hr", "hour"]),
    (Time, 86_400.0, "days", &["day", "d"]),
    (Time, 604_800.0, "weeks", &["week", "wk"]),
    // Metres per second.
    (Speed, 1.0 / 3.6, "km/h", &["km/h", "kmh", "kph", "kmph", "km/hr", "kilometres per hour", "kilometers per hour"]),
    (Speed, 0.44704, "mph", &["mph", "mi/h", "miles per hour"]),
    (Speed, 1.0, "m/s", &["m/s", "mps", "metres per second", "meters per second"]),
    (Speed, 1852.0 / 3600.0, "knots", &["knot", "kn", "kt"]),
    (Celsius, 1.0, "\u{b0}C", &["c", "celsius", "centigrade"]),
    (Fahrenheit, 1.0, "\u{b0}F", &["f", "fahrenheit"]),
    (Kelvin, 1.0, "K", &["k", "kelvin"]),
];

struct Unit {
    dim: Dim,
    size: f64,
    label: String,
}

/// The label as it stands in the second line.
fn spelled_out(label: &str) -> &str {
    if label == "vigha" { "Gujarat vigha (2,378 sq m)" } else { label }
}

fn row(name: &str) -> Option<&'static Row> {
    let find = |n: &str| UNITS.iter().find(|u| u.3.contains(&n));
    // "ms" is not "m", so a plural needs at least two letters before the s.
    find(name).or_else(|| name.strip_suffix('s').filter(|n| n.len() > 1).and_then(find))
}

/// `name` is lowercase.
fn unit(name: &str) -> Option<Unit> {
    let name = name.replace('.', "").replace('\u{b2}', "2").replace("square", "sq");
    let name = ["degrees", "degree", "deg", "\u{b0}"].iter().find_map(|d| name.strip_prefix(d)).unwrap_or(&name).trim();
    if let Some(&(dim, size, label, _)) = row(name) {
        return Some(Unit { dim, size, label: label.into() });
    }
    // sq ft, sqft, square feet, ft2, ft^2
    let side = name.strip_prefix("sq").or_else(|| name.strip_suffix("^2")).or_else(|| name.strip_suffix('2'))?;
    match row(side.trim())? {
        (Length, size, label, _) => Some(Unit { dim: Area, size: size * size, label: format!("sq {label}") }),
        _ => None,
    }
}

fn convert_units(amount: f64, from: &Unit, to: &Unit) -> Option<f64> {
    if from.dim.is_temperature() && to.dim.is_temperature() {
        let celsius = match from.dim {
            Fahrenheit => (amount - 32.0) * 5.0 / 9.0,
            Kelvin => amount - 273.15,
            _ => amount,
        };
        // Nothing is colder than absolute zero.
        if celsius < -273.15 - 1e-9 {
            return None;
        }
        return Some(match to.dim {
            Fahrenheit => celsius * 9.0 / 5.0 + 32.0,
            Kelvin => celsius + 273.15,
            _ => celsius,
        });
    }
    (from.dim == to.dim).then(|| amount * from.size / to.size)
}

/// `rates` None (never downloaded) means units only.
pub fn hit(text: &str, rates: Option<&Rates>) -> Option<Hit> {
    let q = parse(text)?;
    // "in" is both a word between the units and the inch, so try every place to split.
    for (i, word) in q.words.iter().enumerate() {
        if !is_connector(word) {
            continue;
        }
        let typed = q.words[..i].join(" ");
        let to = q.words[i + 1..].join(" ");
        // "$50 to inr" and "$50 usd to inr".
        let from = match &q.symbol {
            Some(symbol) if typed.is_empty() => symbol.clone(),
            _ => typed,
        };
        if let (None, Some(from), Some(to)) = (&q.symbol, unit(&from), unit(&to)) {
            if let Some(value) = convert_units(q.amount, &from, &to).filter(|v| v.is_finite()) {
                let amount = q.feet.clone().unwrap_or_else(|| format!("{} {}", group(&float_text(q.amount)), spelled_out(&from.label)));
                return Some(Hit {
                    kind: Kind::Convert,
                    title: format!("{} {}", group(&readable(value)), to.label),
                    subtitle: format!("{amount} to {}", spelled_out(&to.label)),
                    target: float_text(value),
                    score: ANSWER,
                    modified: None, size: None,
                });
            }
        }
        if let Some(hit) = rates.and_then(|r| r.hit(q.amount, &from, &to)) {
            return Some(hit);
        }
    }
    None
}

struct Query {
    amount: f64,
    /// "$", "rs" or another sign before the number.
    symbol: Option<String>,
    /// `5' 11"` when the amount was typed in feet and inches.
    feet: Option<String>,
    /// Everything after the number, lowercase.
    words: Vec<String>,
}

const SIGNS: [&str; 7] = ["rs.", "rs", "$", "\u{20ac}", "\u{a3}", "\u{a5}", "\u{20b9}"];

fn parse(text: &str) -> Option<Query> {
    if text.len() > 200 {
        return None;
    }
    let lower = text.trim().to_lowercase().replace('=', " = ");
    let mut rest = lower.as_str();
    let negative = rest.starts_with(['-', '\u{2212}']);
    if let Some(c) = rest.chars().next().filter(|_| negative) {
        rest = &rest[c.len_utf8()..];
    }
    let mut symbol = None;
    for sign in SIGNS {
        if let Some(after) = rest.strip_prefix(sign).map(str::trim_start) {
            if after.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
                symbol = Some(sign.trim_end_matches('.').to_string());
                rest = after;
                break;
            }
        }
    }
    let chars: Vec<char> = rest.chars().collect();
    let skip_spaces = |at: &mut usize| *at += chars[*at..].iter().take_while(|c| c.is_whitespace()).count();
    let mut at = 0;
    let mut amount = number(&chars, &mut at)?;

    // 5'11", 5' 11
    let mut feet = None;
    if matches!(chars.get(at), Some('\'' | '\u{2019}' | '\u{2032}')) {
        let mut end = at + 1;
        skip_spaces(&mut end);
        if let Some(inches) = number(&chars, &mut end) {
            feet = Some((amount, inches));
            end += chars[end..].iter().take_while(|c| matches!(c, '"' | '\'' | '\u{201d}' | '\u{2033}' | '\u{2019}')).count();
            at = end;
        }
    }
    let mut words: Vec<String> = split_number_unit(&chars[at..]).split_whitespace().map(String::from).collect();
    // 2 lakh, 3 crore, 5k: "300 k to f" stays kelvin, because no unit follows the k.
    // "2 lakh inr to usd", "\u{20b9}2 lakh to usd"; "2 lakh to crore" is not a conversion.
    let has_unit = symbol.is_some() || words.get(1).is_some_and(|w| !is_connector(w));
    if let Some(factor) = words.first().and_then(|w| times(w)).filter(|_| has_unit) {
        amount *= factor;
        words.remove(0);
    }
    // 5 ft 11 in
    if feet.is_none() && words.len() > 2 && is_length(&words[0], FOOT) && is_length(&words[2], INCH) {
        let word: Vec<char> = words[1].chars().collect();
        let mut end = 0;
        if let Some(inches) = number(&word, &mut end).filter(|_| end == word.len()) {
            feet = Some((amount, inches));
            words.drain(1..3);
        }
    } else if feet.is_some() {
        words.insert(0, "ft".into());
    }
    let feet = feet.map(|(ft, inches)| {
        amount = ft + inches / 12.0;
        format!("{}' {}\"", plain(ft, 10), plain(inches, 10))
    });
    Some(Query { amount: if negative && amount != 0.0 { -amount } else { amount }, symbol, feet, words })
}

const INCH: f64 = 0.0254;

fn is_connector(word: &str) -> bool {
    matches!(word, "to" | "in" | "into" | "=")
}

fn is_length(word: &str, size: f64) -> bool {
    unit(word).is_some_and(|u| u.dim == Length && u.size == size)
}

/// "11in" becomes "11 in"; "ft2" stays.
fn split_number_unit(chars: &[char]) -> String {
    let mut out = String::new();
    for (i, c) in chars.iter().enumerate() {
        if i > 0 && c.is_alphabetic() && chars[i - 1].is_ascii_digit() {
            out.push(' ');
        }
        out.push(*c);
    }
    out
}

/// For reading: 4 decimals, or 6 significant digits below 1. The copied text has 15 significant digits.
fn readable(value: f64) -> String {
    if value.fract() == 0.0 || value.abs() >= 1e10 {
        return float_text(value);
    }
    if value.abs() < 1.0 {
        return plain(value, 6);
    }
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn currency_symbol(c: char) -> Option<&'static str> {
    Some(match c {
        '$' => "USD",
        '\u{20ac}' => "EUR",
        '\u{a3}' => "GBP",
        '\u{a5}' => "JPY",
        '\u{20b9}' => "INR",
        _ => return None,
    })
}

fn currency_code(name: &str) -> Option<String> {
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return currency_symbol(c).map(String::from);
    }
    Some(match name {
        "dollar" | "dollars" => "USD".into(),
        "euro" | "euros" => "EUR".into(),
        "pound" | "pounds" => "GBP".into(),
        "rupee" | "rupees" | "rs" | "rs." => "INR".into(),
        "yen" => "JPY".into(),
        _ => name.to_uppercase(),
    })
}

/// European Central Bank reference rates: how much one euro buys.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rates {
    /// "2026-12-21", the day the rates are for.
    pub date: String,
    pub rates: BTreeMap<String, f64>,
}

impl Rates {
    fn rate(&self, code: &str) -> Option<f64> {
        if code == "EUR" { Some(1.0) } else { self.rates.get(code).copied() }
    }

    fn is_sound(&self) -> bool {
        date_text(&self.date).is_some() && !self.rates.is_empty() && self.rates.values().all(|r| r.is_finite() && *r > 0.0)
    }

    fn hit(&self, amount: f64, from: &str, to: &str) -> Option<Hit> {
        let (from, to) = (currency_code(from)?, currency_code(to)?);
        let value = amount / self.rate(&from)? * self.rate(&to)?;
        if !value.is_finite() {
            return None;
        }
        // Money has two decimals, except when that would show nothing.
        let target = if value == 0.0 || value.abs() >= 0.01 { format!("{value:.2}") } else { plain(value, 4) };
        Some(Hit {
            kind: Kind::Convert,
            title: format!("{} {to}", group(&target)),
            subtitle: format!("{} {from}, European Central Bank rate of {}", group(&float_text(amount)), date_text(&self.date)?),
            target,
            score: ANSWER,
            modified: None, size: None,
        })
    }
}

/// "2026-12-21" to "21 December"; the year is added once the rate is over half a year old.
fn date_text(date: &str) -> Option<String> {
    let mut parts = date.split('-').map(|p| p.parse::<u32>().ok());
    let (Some(Some(year)), Some(Some(month)), Some(Some(day)), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else { return None };
    let name = crate::time::MONTHS.get((month as usize).checked_sub(1)?)?;
    if !(1..=31).contains(&day) || !(1999..=9999).contains(&year) {
        return None;
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    // Months are close enough here.
    let age_months = now / (365.2425 * 86_400.0 / 12.0) - ((f64::from(year) - 1970.0) * 12.0 + f64::from(month - 1));
    Some(if age_months > 7.0 { format!("{day} {name} {year}") } else { format!("{day} {name}") })
}

/// "2026-12-22" as a number of days.
fn day(date: &str) -> Option<i64> {
    let mut parts = date.split('-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    let (y, m) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) }; // the year begins in March
    Some(y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (m * 153 + 2) / 5 + d)
}

fn cache(data_dir: &Path) -> PathBuf {
    data_dir.join("rates.json")
}

/// The day before the one in `cache`.
fn cache_before(data_dir: &Path) -> PathBuf {
    data_dir.join("rates-before.json")
}

fn read(file: &Path) -> Option<Rates> {
    serde_json::from_slice::<Rates>(&std::fs::read(file).ok()?).ok().filter(Rates::is_sound)
}

/// None when the cache is missing or damaged.
pub fn load(data_dir: &Path) -> Option<Rates> {
    read(&cache(data_dir))
}

/// The rates of the last day before those of `load`. None as long as only one day is known, or when that is long ago: the bank
/// pauses for five days at most, at Easter and at Christmas.
pub fn load_before(data_dir: &Path) -> Option<Rates> {
    let now = load(data_dir)?;
    read(&cache_before(data_dir)).filter(|r| r.date < now.date && day(&now.date).zip(day(&r.date)).is_some_and(|(a, b)| a - b <= 5))
}

pub fn save(data_dir: &Path, rates: &Rates) {
    let write = |file: PathBuf, rates: &Rates| {
        if let Ok(json) = serde_json::to_vec(rates) {
            crate::write_cache(&file, &json);
        }
    };
    // The same day comes twice, on a weekend more often: only a new one makes the last one the day before.
    if let Some(last) = load(data_dir).filter(|last| last.date < rates.date) {
        write(cache_before(data_dir), &last);
    }
    write(cache(data_dir), rates);
}

/// A readable cached copy younger than 12 hours (a file time in the future does not count).
pub(crate) fn is_fresh(data_dir: &Path) -> bool {
    let age = std::fs::metadata(cache(data_dir)).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    age.is_some_and(|a| a < RATES_AGE) && load(data_dir).is_some()
}

/// The bank's daily file. Sends nothing about the user.
pub(crate) fn download() -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(10)))
        .user_agent("Mac_into_pc/0.1")
        .https_only(true)
        .build()
        .into();
    agent.get(RATES_URL).call().ok()?.body_mut().with_config().limit(1 << 20).read_to_string().ok()
}

/// Reads only `time='..'` and `currency='..' rate='..'`, with either kind of quotes.
pub(crate) fn parse_xml(xml: &str) -> Option<Rates> {
    let (date, _) = attribute(xml, "time")?;
    let mut rates = BTreeMap::new();
    let mut rest = xml;
    while let Some((code, after)) = attribute(rest, "currency") {
        rest = after;
        // The rate belongs to the same tag.
        let tag = &after[..after.find('>').unwrap_or(after.len())];
        if let Some(rate) = attribute(tag, "rate").and_then(|(r, _)| r.parse::<f64>().ok()) {
            if code.len() == 3 && code.bytes().all(|b| b.is_ascii_uppercase()) {
                rates.insert(code.to_string(), rate);
            }
        }
    }
    Some(Rates { date: date.to_string(), rates }).filter(Rates::is_sound)
}

/// The value of the first ` name="value"` and the text after it.
fn attribute<'a>(text: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    for (at, _) in text.match_indices(name) {
        let after = text[at + name.len()..].trim_start();
        let starts = text[..at].ends_with(char::is_whitespace);
        if let Some(value) = after.strip_prefix('=').map(str::trim_start).filter(|_| starts) {
            let quote = value.chars().next().filter(|c| matches!(c, '\'' | '"'))?;
            return value[1..].split_once(quote);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<gesmes:Envelope><Cube><Cube time='2026-12-21'>
        <Cube currency='USD' rate='1.0707'/> <Cube rate='7' /> <Cube currency="JPY" rate="173.05"/>
        <Cube currency='GBP' rate='0.83743'/><Cube currency='INR' rate='98.9060'/><Cube currency = 'IDR' rate = "19679.73"/>
        <Cube currency='bad' rate='1'/><Cube currency='XXX' rate='n/a'/></Cube></Cube></gesmes:Envelope>"#;

    /// (typed, title, copied text). Values computed with node.
    const GOOD: &[(&str, &str, &str)] = &[
        ("10 km to miles", "6.2137 mi", "6.2137"),
        ("10km in mi", "6.2137 mi", "6.2137"),
        ("72 f in c", "22.2222 \u{b0}C", "22.2222"),
        ("100 c to f", "212 \u{b0}F", "212"),
        ("-40 celsius to fahrenheit", "-40 \u{b0}F", "-40"),
        ("0\u{b0}c to kelvin", "273.15 K", "273.15"),
        ("300 k to deg f", "80.33 \u{b0}F", "80.33"),
        ("1.5 acre to sq ft", "65,340 sq ft", "65340"),
        ("1 hectare = acres", "2.4711 acres", "2.4711"),
        ("2 guntha to square feet", "2,178 sq ft", "2178"),
        ("1 guntha to sqm", "101.1714 sq m", "101.1714"),
        ("100 m\u{b2} to ft2", "1,076.391 sq ft", "1076.391"),
        ("250 g to oz", "8.8185 oz", "8.8185"),
        ("5 lbs to kg", "2.268 kg", "2.268"),
        ("1 tonne in kgs", "1,000 kg", "1000"),
        ("2 gb to mb", "2,048 MB", "2048"),
        ("1 tb to bytes", "1,099,511,627,776 bytes", "1099511627776"),
        ("500 MB=GB", "0.488281 GB", "0.488281"),
        ("5'11 to cm", "180.34 cm", "180.34"),
        ("5' 11\" in cm", "180.34 cm", "180.34"),
        ("6' to in", "72 in", "72"),
        ("10 in in cm", "25.4 cm", "25.4"),
        ("10 in to cm", "25.4 cm", "25.4"),
        ("6 ft in in", "72 in", "72"),
        ("3 yards to metres", "2.7432 m", "2.7432"),
        ("1 mm to inches", "0.0393701 in", "0.0393701"),
        ("1 gallon to litres", "3.7854 l", "3.7854"),
        ("2 cups to ml", "473.1765 ml", "473.1765"),
        ("100 km/h to mph", "62.1371 mph", "62.1371"),
        ("10 m/s to kmph", "36 km/h", "36"),
        ("20 knots to km/h", "37.04 km/h", "37.04"),
        ("90 min to hours", "1.5 h", "1.5"),
        ("2 weeks to days", "14 days", "14"),
        ("1,500 m to km", "1.5 km", "1.5"),
        ("34 usd to inr", "3,140.75 INR", "3140.75"),
        ("$34 to inr", "3,140.75 INR", "3140.75"),
        ("34 USD = INR", "3,140.75 INR", "3140.75"),
        ("100 eur in usd", "107.07 USD", "107.07"),
        ("\u{20b9}50 to euro", "0.51 EUR", "0.51"),
        ("1000 jpy to pounds", "4.84 GBP", "4.84"),
        ("1 idr to usd", "0.00005441 USD", "0.00005441"),
        ("2000 tb to bytes", "2,199,023,255,552,000 bytes", "2199023255552000"),
        ("0 k to c", "-273.15 \u{b0}C", "-273.15"),
        ("-459.67 f to k", "0 K", "0"),
        ("500 rs to usd", "5.41 USD", "5.41"),
        ("rs 500 to usd", "5.41 USD", "5.41"),
        ("Rs.500 in usd", "5.41 USD", "5.41"),
        ("500\u{20b9} to usd", "5.41 USD", "5.41"),
        ("50 $ to inr", "4,618.75 INR", "4618.75"),
        ("50$ to inr", "4,618.75 INR", "4618.75"),
        ("$50 usd to inr", "4,618.75 INR", "4618.75"),
        ("\u{20ac}100 to usd", "107.07 USD", "107.07"),
        ("100\u{20ac} in usd", "107.07 USD", "107.07"),
        ("\u{a3}20 in inr", "2,362.13 INR", "2362.13"),
        ("2 lakh inr to usd", "2,165.09 USD", "2165.09"),
        ("2 lakh rs to usd", "2,165.09 USD", "2165.09"),
        ("1 crore rupees in usd", "108,254.30 USD", "108254.30"),
        ("5 ft 11 in to cm", "180.34 cm", "180.34"),
        ("5ft 11in to cm", "180.34 cm", "180.34"),
        ("5 feet 11 inches in cm", "180.34 cm", "180.34"),
        ("1 ton to kg", "1,000 kg", "1000"),
        ("2 stone to kg", "12.7006 kg", "12.7006"),
        ("1 pint to ml", "473.1765 ml", "473.1765"),
        ("2 uk pints to l", "1.1365 l", "1.1365"),
        ("1 uk gallon to l", "4.5461 l", "4.5461"),
        ("\u{20b9}2 lakh to usd", "2,165.09 USD", "2165.09"),
        ("rs 5 lakh in eur", "5,055.31 EUR", "5055.31"),
        ("12345678.123456 m to km", "12,345.6781 km", "12345.6781"),
        ("5k usd to inr", "461,875.41 INR", "461875.41"),
        ("$5k to inr", "461,875.41 INR", "461875.41"),
        ("5 thousand usd to inr", "461,875.41 INR", "461875.41"),
        ("1 cr inr to usd", "108,254.30 USD", "108254.30"),
        ("1 million usd to inr", "92,375,081.72 INR", "92375081.72"),
        ("2 billion jpy to eur", "11,557,353.37 EUR", "11557353.37"),
        ("5k km to miles", "3,106.856 mi", "3106.856"),
        ("5ft in cm", "152.4 cm", "152.4"),
        ("5ft=cm", "152.4 cm", "152.4"),
        ("1200 sqft in sqm", "111.4836 sq m", "111.4836"),
        ("1200 sft to sq m", "111.4836 sq m", "111.4836"),
        ("1 acre in guntha", "40 guntha", "40"),
        ("100 sq yd = sqft", "900 sq ft", "900"),
        ("10 vigha to acre", "5.8762 acres", "5.8762"),
        ("1 vigha in sq m", "2,378 sq m", "2378"),
        ("1 acre = vigha", "1.7018 vigha", "1.7018"),
        ("70kg in lbs", "154.3236 lb", "154.3236"),
        ("98.6f=c", "37 \u{b0}C", "37"),
        ("60mph in kmph", "96.5606 km/h", "96.5606"),
        ("5gb=mb", "5,120 MB", "5120"),
        ("36h in days", "1.5 days", "1.5"),
    ];

    /// The copied text is the full number (with commas and unit here). Values computed with node (toPrecision(15)).
    const COPIED: &[(&str, &str)] = &[
        ("10 km to miles", "6.21371192237334 mi"), ("72 f in c", "22.2222222222222 \u{b0}C"), ("250 g to oz", "8.8184904873951 oz"),
        ("1 hectare = acres", "2.47105381467165 acres"), ("100 m\u{b2} to ft2", "1,076.39104167097 sq ft"),
        ("100 km/h to mph", "62.1371192237334 mph"), ("1 mm to inches", "0.0393700787401575 in"), ("2 stone to kg", "12.70058636 kg"),
        ("300 k to deg f", "80.33 \u{b0}F"), ("12,345,678,901.5 g to kg", "12,345,678.9015 kg"),
    ];

    const NO_HIT: &[&str] = &[
        "", "10", "10 km", "10 km to", "to miles", "km to miles", "10 km to kg", "10 kg to miles", "10 c to km", "10 zorkmid to usd",
        "10 usd to zzz", "5 ms to km", "10 usd to km", "2 lakh to km", "2 lakh to crore", "notes in c", "10 sq kg to sq ft", "$34", "-", "$", "5'", "10 km miles",
        "-500 c to f", "-1 k to c", "-460 f to c", "1 bigha to acre", "1 cent to sq ft", "$10 km to mi", "2 lakh to usd",
    ];

    #[test]
    fn conversions() {
        let rates = parse_xml(XML).expect("fixture");
        for (text, title, _) in GOOD {
            let hit = hit(text, Some(&rates)).unwrap_or_else(|| panic!("{text}: no hit"));
            assert_eq!(hit.title, *title, "{text}");
            let (want, _) = title.split_once(' ').expect("number and unit");
            let (want, got): (f64, f64) = (want.replace(',', "").parse().expect("number"), hit.target.parse().expect("number"));
            assert!((want - got).abs() <= 5e-5_f64.max(want.abs() * 5e-6), "{text}: {got} is not {want}");
        }
        for (text, copied) in COPIED {
            let number = copied.split(' ').next().unwrap_or("").replace(',', "");
            assert_eq!(hit(text, Some(&rates)).map(|h| h.target), Some(number), "{text}");
        }
        assert_eq!(hit("-0 usd to inr", Some(&rates)).map(|h| h.title), Some("0.00 INR".into()));
        assert_eq!(hit("9999.99999 km to km", None).map(|h| h.title), Some("10,000 km".into()));
        for text in NO_HIT {
            assert_eq!(hit(text, Some(&rates)), None, "{text}");
        }
        assert_eq!(hit("34 usd to inr", None), None, "no rates, no hit");
        assert_eq!(hit("10 km to m", None).map(|h| h.subtitle), Some("10 km to m".into()));
        assert_eq!(hit("5'11 to cm", None).map(|h| h.subtitle), Some("5' 11\" to cm".into()));
        assert_eq!(hit("5 ft 11 in to cm", None).map(|h| h.subtitle), Some("5' 11\" to cm".into()));
        assert_eq!(hit("1 pint to ml", None).map(|h| h.subtitle), Some("1 US pt to ml".into()));
        assert_eq!(hit("10 vigha to acre", None).map(|h| h.subtitle), Some("10 Gujarat vigha (2,378 sq m) to acres".into()));
        assert_eq!(hit("1 acre in vigha", None).map(|h| h.subtitle), Some("1 acres to Gujarat vigha (2,378 sq m)".into()));
        assert_eq!(hit("1 uk pint to ml", None).map(|h| h.subtitle), Some("1 UK pt to ml".into()));
        assert_eq!(hit("2 lakh inr to usd", Some(&rates)).map(|h| h.subtitle.starts_with("200,000 INR")), Some(true));
    }

    #[test]
    fn bank_file() {
        let rates = parse_xml(XML).expect("fixture");
        assert_eq!(rates.date, "2026-12-21");
        let codes: Vec<&str> = rates.rates.keys().map(String::as_str).collect();
        assert_eq!(codes, ["GBP", "IDR", "INR", "JPY", "USD"]);
        for bad in ["", "<html>", "time='2026-12-21'", " time='x' currency='USD' rate='1'", " time='2026-12-21", " currency='USD' rate='1'"] {
            assert_eq!(parse_xml(bad), None, "{bad}");
        }
        assert_eq!(parse_xml(" time=\"2026-12-21\" <a currency='USD' rate='-1'/>"), None);
    }

    #[test]
    fn dates() {
        assert_eq!(date_text("2001-02-03").as_deref(), Some("3 February 2001"));
        for bad in ["", "2026", "2026-13-01", "2026-00-01", "2026-12-32", "2026-12-21-1", "a-b-c"] {
            assert_eq!(date_text(bad), None, "{bad}");
        }
    }

    #[test]
    fn a_new_day_keeps_the_last_one_beside_it() {
        let dir = std::env::temp_dir().join(format!("vt-search-{}-before", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let day = |date: &str, usd: f64| Rates { date: date.into(), rates: BTreeMap::from([("USD".to_string(), usd)]) };
        let both = || (load(&dir).map(|r| r.date), load_before(&dir).map(|r| (r.date, r.rates["USD"])));
        assert_eq!(both(), (None, None));
        save(&dir, &day("2026-12-18", 1.0));
        assert_eq!(both(), (Some("2026-12-18".into()), None));
        save(&dir, &day("2026-12-18", 1.0)); // Saturday
        assert_eq!(both().1, None);
        save(&dir, &day("2026-12-21", 1.1));
        save(&dir, &day("2026-12-21", 1.1));
        assert_eq!(both(), (Some("2026-12-21".into()), Some(("2026-12-18".into(), 1.0))));
        save(&dir, &day("2026-12-22", 1.2));
        assert_eq!(both(), (Some("2026-12-22".into()), Some(("2026-12-21".into(), 1.1))));
        save(&dir, &day("2026-12-27", 1.3)); // five days, as at Christmas
        assert_eq!(both().1, Some(("2026-12-22".into(), 1.2)));
        save(&dir, &day("2027-01-02", 1.4)); // the PC was off: that is no change from one day to the next
        assert_eq!(both(), (Some("2027-01-02".into()), None));
        save(&dir, &day("2027-01-04", 1.2));
        std::fs::write(cache_before(&dir), "{").expect("damage");
        assert_eq!(both(), (Some("2027-01-04".into()), None));
        std::fs::write(cache(&dir), "{").expect("damage");
        assert_eq!(both(), (None, None));
        save(&dir, &day("2026-12-23", 1.3));
        assert_eq!(both(), (Some("2026-12-23".into()), None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
