//! What one of a currency costs in others, after the daily rates of the European Central Bank. After ui/widgets/faces/rates.js and .css.
use super::{kit::*, live::SLIP, when::{self, Digits}};
use crate::widgets_more::Money;
use std::collections::BTreeMap;
use vt_draw::{Align, Canvas, Colour, Name, Role, R};

/// These stand first where one is chosen. The first that has a rate also stands in for a base without one.
const FIRST: [&str; 8] = ["USD", "INR", "EUR", "GBP", "AED", "JPY", "SGD", "AUD"];
const LEAST: f64 = 0.000_001;
const OLD_DAYS: i64 = 7;

/// What one euro buys, 0 when nobody knows.
fn worth(set: &BTreeMap<String, f64>, code: &str) -> f64 { let v = if code == "EUR" { 1. } else { set.get(code).copied().unwrap_or(0.) }; if v > 0. && v.is_finite() { v } else { 0. } }
/// Four decimals say too little about what is worth a hundredth or less: there it is three figures.
fn figure(v: f64, language: &str) -> String {
    if v < LEAST { return format!("<{}", when::figure(LEAST, Digits::UpTo(6), false, language)); }
    when::figure(v, if v < 0.01 { Digits::Counting(3) } else { Digits::Behind(if v >= 10_000. { 0 } else if v >= 1. { 2 } else { 4 }) }, false, language)
}
/// How wide a figure is in its own type size, a little generous. It grows smaller before it is cut.
fn wide(s: &str) -> f32 { s.chars().map(|c| if c.is_ascii_digit() || c == '<' { 0.66 } else { 0.33 }).sum() }
fn day_of(date: &str, year: bool) -> String { when::read_day(date).map_or(String::new(), |n| { let (y, m, d) = when::date(n); format!("{d} {}{}", when::MONTHS[m as usize - 1], if year { format!(" {y}") } else { String::new() }) }) }
fn short(code: &str) -> String { when::money(code, false).replace("United Arab Emirates", "UAE") }

#[derive(Debug, Clone, PartialEq, Hash)]
struct Row { code: String, name: String, sign: String, value: String, way: &'static str, by: String }
#[derive(Debug, Clone, PartialEq, Hash)]
struct Seen { base: String, rows: Vec<Row>, date: String, old: bool }
fn read(got: &Money, base: &str, list: &[(String, String)], most: usize, small: bool, language: &str, today: i64) -> Result<Seen, bool> {
    let known = got.rates.keys().any(|c| worth(&got.rates, c) > 0.);
    let has = |c: &str| worth(&got.rates, c) > 0.;
    let base = if has(base) { base.to_owned() } else { FIRST.iter().find(|c| has(c)).copied().unwrap_or("EUR").to_owned() };
    // 1 USD in USD says nothing: in the place of the base stands the first usual one that is not there yet.
    let next = FIRST.iter().find(|c| **c != base && !list.iter().any(|v| v.0 == **c));
    let others: Vec<(String, String)> = list.iter().take(most).filter_map(|v| if v.0 != base { Some(v.clone()) } else { next.map(|c| (c.to_string(), when::money(c, false))) }).collect();
    if !known || others.is_empty() { return Err(known); }
    let before = got.before.as_deref().filter(|b| when::read_day(b).is_some());
    let price = |set: &BTreeMap<String, f64>, code: &str| if worth(set, &base) > 0. { worth(set, code) / worth(set, &base) } else { 0. };
    let rows = others.into_iter().map(|(code, given)| {
        let own = short(&code);
        let name = if own == code { given } else { own };
        let (now, was) = (price(&got.rates, &code), before.map_or(0., |_| price(&got.old, &code)));
        let k = (now > 0. && was > 0.).then(|| now / was - 1.);
        // What would read 0.00% is no change.
        let way = k.map_or("", |k| if k.abs() < 0.00005 { "same" } else if k > 0. { "up" } else { "down" });
        let part = k.map_or(String::new(), |k| when::figure(k.abs(), Digits::Behind(2), true, language));
        let by = match way { "" => String::new(), "same" => "Unchanged".into(), "up" if small => format!("Up {part}"), "down" if small => format!("Down {part}"), _ => part };
        Row { sign: when::money(&code, true).chars().take(2).collect(), value: if now > 0. { figure(now, language) } else { "–".into() }, name: if name == code { String::new() } else { name }, code, way, by }
    }).collect();
    let day = when::read_day(&got.date);
    let old = day.is_some_and(|d| today - d > OLD_DAYS);
    let year = old && day.is_some_and(|d| when::date(d).0 != when::date(today).0);
    Ok(Seen { base, rows, date: day_of(&got.date, year), old })
}

const NOTHING: [&str; 2] = ["No currency chosen", "Choose some in the options of this widget."];
const NOT_YET: [&str; 2] = ["No rates yet", "The European Central Bank gives them once a day."];
pub struct Rates;
impl Rates {
    fn seen(x: &Ctx) -> Result<Seen, bool> {
        let mut list: Vec<(String, String)> = vec![];
        match x.opt("list").as_array() {
            Some(l) => for v in l { if let Some(c) = v["code"].as_str().filter(|c| !c.is_empty() && !list.iter().any(|o| o.0 == *c)) { list.push((c.into(), v["name"].as_str().unwrap_or_default().into())); } },
            None => list = FIRST[1..].iter().map(|c| (c.to_string(), when::money(c, false))).collect(),
        }
        let base = x.item.opt["base"].as_str().unwrap_or("USD");
        let most = match x.size() { "s" => 1, "m" => 3, _ => 7 };
        read(x.d.rates.as_ref().ok_or(false)?, base, &list, most, x.size() == "s", &x.d.language, x.now.t.day())
    }
}
fn moves(c: &mut Canvas, l: &Look, r: &Row, x: f32, y: f32, right: bool) -> f32 {
    let own = !l.mono && l.forced.is_none();
    let k = match r.way { "up" if own => l.of(Colour::hex(0x30d158), Colour::hex(0x1a7a35)), "down" if own => l.red, "same" => l.ink2, _ => l.ink };
    let (arrow, a, b) = (match r.way { "up" => "▲", "down" => "▼", "same" => "–", _ => return 0. }, f(10., 600).tabular(), f(11., 600).tabular());
    let (wa, wb) = (c.measure(arrow, &a), c.measure(&r.by, &b));
    let left = if right { x - wa - 3. - wb } else { x };
    t(c, arrow, a, left, y, wa + 1., 14., k);
    t(c, &r.by, b, left + wa + 3., y, wb + 1., 14., k);
    wa + 3. + wb
}
impl Rates {
    /// What the page said of a row: "1 US dollar is 90.01 Indian rupees, up 0.40 percent since 21 December."
    fn aloud(x: &Ctx, base: &str, r: &Row) -> String {
        if r.value == "–" { return format!("There is no rate for {}.", if r.name.is_empty() { r.code.clone() } else { format!("the {}", r.name) }); }
        let before = x.d.rates.as_ref().and_then(|m| m.before.as_deref()).map_or(String::new(), |b| day_of(b, false));
        let part = r.by.trim_start_matches(|c: char| !c.is_ascii_digit()).trim_end_matches(|c: char| !c.is_ascii_digit());
        let since = match r.way { "" => String::new(), "same" => format!(", unchanged since {before}"), way => format!(", {way} {part} percent since {before}") };
        let value = r.value.strip_prefix('<').map_or(r.value.clone(), |v| format!("less than {v}"));
        format!("1 {} is {value} {}{since}.", when::coins(base, true), when::coins(&r.code, false))
    }
}
impl Card for Rates {
    fn names(&self, x: &Ctx) -> Vec<Name> {
        let ((w, h), list) = (super::board::css(x.size()), vt_draw::number_of("rates"));
        let s = match Rates::seen(x) {
            Ok(s) => s,
            Err(known) => return (if known { NOTHING } else { NOT_YET }).into_iter().enumerate().map(|(i, t)| words(R::new(16., h / 2. - 20. + 20. * i as f32, w - 32., 16. + 14. * i as f32), t)).collect(),
        };
        let foot = say("foot", Role::Text, R::new(16., h - 42., w - 32., 26.), if s.date.is_empty() { "European Central Bank".into() } else { format!("European Central Bank, {}", s.date) });
        if x.size() == "s" { return s.rows.first().map(|r| say(("rate", &r.code), Role::Text, R::new(15., 16., 134., 96.), Rates::aloud(x, &s.base, r))).into_iter().chain([foot]).collect(); }
        let (left, first, high) = if x.size() == "l" { (16., 40., 38.) } else { (119., 16., 44.) };
        let row = |i: usize| R::new(left, first + i as f32 * high, w - 16. - left, high);
        let mut out = vec![Name::new(list, Role::List, R { h: high * s.rows.len() as f32, ..row(0) }, format!("1 {} in other currencies", when::coins(&s.base, true)))];
        out.extend(s.rows.iter().enumerate().map(|(i, r)| say(("rate", &r.code), Role::Item, row(i), Rates::aloud(x, &s.base, r)).press(false).inside(list)));
        out.push(foot);
        out
    }
    fn dress(&self, _: &Ctx, l: &mut Look) { if l.mono { l.ink2 = l.ink; l.fill = WHITE.a(0.1); } }
    fn paint(&self, c: &mut Canvas, x: &Ctx, l: &Look) {
        let ((w, h), plain, bold) = (super::board::css(x.size()), f(11., 500), f(13., 600));
        let s = match Rates::seen(x) {
            Ok(s) => s,
            Err(known) => {
                let [a, b] = if known { NOTHING } else { NOT_YET };
                let n = c.broken(b, &plain, w - 32., 5).len() as f32;
                let top = 16. + (h - 32. - 20. - n * 14.) / 2.;
                t(c, a, bold, 16., top, w - 32., 16., l.ink);
                c.lines(b, &plain.line(14.), R::new(16., top + 20., w - 32., 80.), l.ink2, Align::Left, 5);
                return;
            }
        };
        // `word-spacing: .12em`
        let one = |c: &mut Canvas, font: vt_draw::Font, y: f32, h: f32| { let a = t(c, "1 ", font, 16., y, 30., h, l.ink) + 0.12 * font.size; a + t(c, &s.base, font, 16. + a, y, 90., h, l.ink) };
        let bank = if s.date.is_empty() { "European Central Bank" } else { "European Central Bank, " };
        let tiny = f(10., 500);
        // The date does not break; it stands behind the name of the bank or below it.
        let foot = |c: &mut Canvas, left: f32, low: f32, room: f32| {
            let date = if s.old { f(10., 700) } else { tiny };
            let wide_date = c.measure(&s.date, &date);
            let mut lines: Vec<(String, f32)> = c.broken(bank.trim_end(), &tiny, room, 4);
            let space = c.measure("a a", &tiny) - c.measure("aa", &tiny);
            let last = lines.last().map_or(0., |v| v.1);
            let beside = last + space + wide_date <= room + 0.5;
            if !beside && !s.date.is_empty() { lines.push((String::new(), 0.)); }
            let top = low - 13. * lines.len() as f32;
            let n = lines.len();
            for (i, (v, _)) in lines.iter().enumerate() { t(c, v, tiny, left, top + 13. * i as f32, room + 1., 13., l.ink2); }
            t(c, &s.date, date, if beside { left + last + space } else { left }, top + 13. * (n - 1) as f32, wide_date + 1., 13., if s.old { l.ink } else { l.ink2 });
        };
        if x.size() == "s" {
            let Some(r) = s.rows.first() else { return };
            one(c, bold, 16., 24.);
            let slip = if l.mono { SLIP } else { 0. };
            let b = R::new(124. - slip, 16. + slip, 24., 24.);
            c.fill(b, 12., l.fill);
            mid(c, &r.sign, f(12., 600), b.x, b.y + 6., 24., 12., l.ink);
            let size = (132. / wide(&r.value)).clamp(10., 38.);
            t(c, &r.value, f(size, 600).em(-0.02).tabular(), 15., 40., 134., 42., l.ink);
            let code = t(c, &r.code, f(11., 600), 16., 82., 60., 14., l.ink);
            t(c, &r.name, plain, 21. + code, 82., 127. - code, 14., l.ink2);
            moves(c, l, r, 16., 98., false);
            foot(c, 16., 148., 132.);
            return;
        }
        let large = x.size() == "l";
        let (left, first, high, gap) = if large { (16., 40., 38., 10.) } else { (119., 16., 44., 7.) };
        if large {
            let a = one(c, f(17., 700).em(-0.015), 16., 22.);
            t(c, &short(&s.base), f(13., 500), 24. + a, 20.67, 200., 16., l.ink2);
        } else {
            one(c, f(22., 700).em(-0.015), 16., 28.);
            c.lines(&short(&s.base), &plain.line(14.), R::new(16., 44., 97., 60.), l.ink2, Align::Left, 4);
        }
        for (i, r) in s.rows.iter().enumerate() {
            let y = first + i as f32 * high;
            let (words, right) = (left + 28. + gap, w - 16.);
            if i > 0 { c.fill(R::new(words, y, right - words, 1.), 0., l.line); }
            let top = y + (high - 30.) / 2.;
            let b = R::new(left, y + (high - 28.) / 2., 28., 28.);
            c.fill(b, 14., l.fill);
            mid(c, &r.sign, f(12., 600), b.x, b.y + 8., 28., 12., l.ink);
            let size = (if large { 220. } else { 120. } / wide(&r.value)).clamp(10., 13.);
            t(c, &r.code, bold, words, top, 60., 16., l.ink);
            end(c, &r.value, f(size, 600).tabular(), words + 40., top, right - words - 40., 16., l.ink);
            let m = moves(c, l, r, right, top + 16., true);
            t(c, &r.name, plain, words, top + 16., right - words - m - 4., 14., l.ink2);
        }
        foot(c, 16., h - 16., if large { 312. } else { 97. });
    }
    fn key(&self, x: &Ctx) -> u64 { hash(&Rates::seen(x)) }
    /// Another day: the rates may have become old.
    fn next(&self, x: &Ctx) -> Option<i64> { Some(when::midnight(&x.now.t, 1)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn money() -> Money {
        let set = |l: &[(&str, f64)]| l.iter().map(|(c, v)| (c.to_string(), *v)).collect();
        Money { date: "2026-12-22".into(), rates: set(&[("USD", 1.1712), ("INR", 105.42), ("GBP", 0.8741), ("JPY", 183.9), ("CHF", 0.931)]), before: Some("2026-12-21".into()), old: set(&[("USD", 1.1712), ("INR", 105.0), ("GBP", 0.88), ("CHF", 0.931)]) }
    }
    fn list(l: &[&str]) -> Vec<(String, String)> { l.iter().map(|c| (c.to_string(), String::new())).collect() }
    #[test]
    fn what_one_costs_in_others() {
        let today = when::number(2026, 12, 22);
        let s = read(&money(), "USD", &list(&["INR", "USD", "GBP", "CHF", "JPY", "XQZ"]), 7, false, "en-US", today).unwrap();
        let rows: Vec<_> = s.rows.iter().map(|r| (r.code.as_str(), r.value.as_str(), r.way, r.by.as_str())).collect();
        assert_eq!(rows, [("INR", "90.01", "up", "0.40%"), ("EUR", "0.8538", "same", "Unchanged"), ("GBP", "0.7463", "down", "0.67%"), ("CHF", "0.7949", "same", "Unchanged"), ("JPY", "157.02", "", ""), ("XQZ", "–", "", "")], "the euro stands in for the base");
        assert_eq!((s.date.as_str(), s.old), ("22 December", false));
        let s = read(&money(), "AED", &list(&["INR"]), 1, true, "en-US", today + 20).unwrap();
        assert_eq!((s.base.as_str(), s.rows[0].by.as_str(), s.date.as_str(), s.old), ("USD", "Up 0.40%", "22 December 2026", true), "no rate for the base, and in another year");
        assert_eq!((read(&Money::default(), "USD", &list(&["INR"]), 1, true, "en-US", today), read(&money(), "USD", &[], 1, true, "en-US", today)), (Err(false), Err(true)));
        assert_eq!((figure(0.000_000_4, "en-US"), figure(0.004_567_8, "en-US"), figure(12_345.6, "en-US")), ("<0.000001".into(), "0.00457".into(), "12,346".into()));
    }
}
