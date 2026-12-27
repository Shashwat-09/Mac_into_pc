//! Dates and the time here and elsewhere, in the words of the pages: English, with the week of the user's language. Zones, weeks, numbers and
//! the names of money come from the ICU of Windows, the same rules as those of the browser.
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::core::PCSTR;
use windows::Win32::Foundation::SYSTEMTIME;
use windows::Win32::Globalization::*;
use windows::Win32::System::Time::{SystemTimeToTzSpecificLocalTimeEx, TzSpecificLocalTimeToSystemTimeEx};

pub const DAY: i64 = 86_400_000;
pub const MIN: i64 = 60_000;
pub const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// What a clock on a wall shows. `m`: 1 to 12.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Wall { pub y: i32, pub m: u32, pub d: u32, pub h: u32, pub min: u32, pub s: u32 }

/// Days since 1970 of a date, and back.
pub fn number(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let (era, m, d) = (y.div_euclid(400), i64::from(m), i64::from(d));
    let (yoe, doy) = (y - era * 400, (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1);
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}
pub fn date(day: i64) -> (i32, u32, u32) {
    let z = day + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    ((yoe + era * 400 + i64::from(m <= 2)) as i32, m as u32, d as u32)
}
/// 0 is Sunday.
pub fn weekday(day: i64) -> usize { (day + 4).rem_euclid(7) as usize }

impl Wall {
    pub fn day(&self) -> i64 { number(self.y, self.m, self.d) }
    /// The ms it would be in UTC.
    pub fn flat(&self) -> i64 { self.day() * DAY + (i64::from(self.h) * 60 + i64::from(self.min)) * MIN + i64::from(self.s) * 1000 }
    pub fn of(flat: i64) -> Wall {
        let ((y, m, d), t) = (date(flat.div_euclid(DAY)), flat.rem_euclid(DAY) / 1000);
        Wall { y, m, d, h: (t / 3600) as u32, min: (t / 60 % 60) as u32, s: (t % 60) as u32 }
    }
    pub fn iso(&self) -> String { format!("{}-{:02}-{:02}", self.y, self.m, self.d) }
    pub fn name(&self) -> &'static str { DAYS[weekday(self.day())] }
    pub fn month(&self) -> &'static str { MONTHS[(self.m as usize).clamp(1, 12) - 1] }
}
/// "2026-12-24" as a number of days.
pub fn read_day(s: &str) -> Option<i64> {
    let mut p = s.splitn(3, '-');
    let (y, m, d) = (p.next()?.parse().ok()?, p.next()?.parse().ok()?, p.next()?.get(..2)?.parse().ok()?);
    (1..=12).contains(&m).then(|| number(y, m, d)).filter(|_| (1..=31).contains(&d))
}

/// A moment, and what the clock of this PC shows then.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Now { pub ms: i64, pub t: Wall }
impl Now {
    pub fn at(ms: i64) -> Now { Now { ms, t: local(ms) } }
    pub fn here() -> Now { Now::at(SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)) }
}

fn system(w: &Wall) -> SYSTEMTIME { SYSTEMTIME { wYear: w.y as u16, wMonth: w.m as u16, wDay: w.d as u16, wHour: w.h as u16, wMinute: w.min as u16, wSecond: w.s as u16, ..Default::default() } }
fn wall(s: &SYSTEMTIME) -> Wall { Wall { y: s.wYear.into(), m: s.wMonth.into(), d: s.wDay.into(), h: s.wHour.into(), min: s.wMinute.into(), s: s.wSecond.into() } }
/// The clock of this PC at a moment.
pub fn local(ms: i64) -> Wall {
    let (u, mut l) = (Wall::of(ms), SYSTEMTIME::default());
    if unsafe { SystemTimeToTzSpecificLocalTimeEx(None, &system(&u), &mut l) }.is_ok() { wall(&l) } else { u }
}
/// The moment at which the clock of this PC shows that.
pub fn moment(w: &Wall) -> i64 {
    let mut u = SYSTEMTIME::default();
    if unsafe { TzSpecificLocalTimeToSystemTimeEx(None, &system(w), &mut u) }.is_ok() { wall(&u).flat() } else { w.flat() }
}
/// Midnight of the day that is `n` days after the one of `w`.
pub fn midnight(w: &Wall, n: i64) -> i64 { moment(&Wall::of((w.day() + n) * DAY)) }

// ---------- elsewhere ----------
type Cal = *mut *mut core::ffi::c_void;
/// A calendar of ICU for one zone. Only on the thread that made it.
struct Zone(Cal);
impl Drop for Zone { fn drop(&mut self) { unsafe { ucal_close(self.0) } } }
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
const EN: PCSTR = windows::core::s!("en_US");

impl Zone {
    fn open(id: &str) -> Option<Zone> {
        let id = wide(id);
        let (mut e, mut system, mut name) = (UErrorCode(0), 0i8, [0u16; 80]);
        // Without this an unknown name would quietly be Greenwich.
        let n = unsafe { ucal_getCanonicalTimeZoneID(id.as_ptr(), -1, name.as_mut_ptr(), 80, &mut system, &mut e) };
        if e.0 > 0 || n <= 0 { return None; }
        let c = unsafe { ucal_open(id.as_ptr(), -1, EN, UCAL_GREGORIAN, &mut e) };
        (e.0 <= 0 && !c.is_null()).then_some(Zone(c))
    }
    fn away(&self, ms: i64) -> i64 {
        let mut e = UErrorCode(0);
        unsafe {
            ucal_setMillis(self.0, ms as f64, &mut e);
            i64::from(ucal_get(self.0 as _, UCAL_ZONE_OFFSET, &mut e)) + i64::from(ucal_get(self.0 as _, UCAL_DST_OFFSET, &mut e))
        }
    }
}
thread_local! { static ZONES: RefCell<HashMap<String, Option<Zone>>> = RefCell::default(); }
/// How far the clocks of a zone are from UTC at a moment, ms. None: nobody knows the zone.
pub fn away(zone: &str, ms: i64) -> Option<i64> {
    if zone.is_empty() { return None; }
    ZONES.with_borrow_mut(|z| z.entry(zone.to_owned()).or_insert_with(|| Zone::open(zone)).as_ref().map(|c| c.away(ms)))
}
pub fn time_in(zone: &str, ms: i64) -> Option<Wall> { away(zone, ms).map(|o| Wall::of(ms + o)) }
/// The name of the zone of this PC, "Asia/Kolkata".
pub fn home() -> String {
    let (mut e, mut name) = (UErrorCode(0), [0u16; 80]);
    let n = unsafe { ucal_getDefaultTimeZone(name.as_mut_ptr(), 80, &mut e) };
    String::from_utf16_lossy(&name[..n.clamp(0, 80) as usize])
}

// ---------- words ----------
/// 0 and 12 are 12, 13 is 1.
pub fn twelve(h: u32) -> u32 { (h + 11) % 12 + 1 }
/// ["9:41", "AM"], or ["09:41", ""] with 24 hours.
pub fn figures(h: u32, min: u32, h24: bool) -> (String, &'static str) {
    if h24 { (format!("{h:02}:{min:02}"), "") } else { (format!("{}:{min:02}", twelve(h)), if h < 12 { "AM" } else { "PM" }) }
}
pub fn clock(w: &Wall, h24: bool) -> String { let (t, half) = figures(w.h, w.min, h24); format!("{t} {half}").trim_end().to_owned() }

/// The language of the user, as the browser tells it to the pages: "en-US".
pub fn language() -> String {
    let (mut n, mut len, mut b) = (0, 200, [0u16; 200]);
    let ok = unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut n, Some(windows::core::PWSTR(b.as_mut_ptr())), &mut len) }.is_ok();
    let end = b.iter().position(|c| *c == 0).unwrap_or(0);
    if ok && end > 0 { String::from_utf16_lossy(&b[..end]) } else { "en-US".into() }
}
/// The first day of the week in that language, and which days are its end. 0 is Sunday.
pub fn week(language: &str) -> (usize, [bool; 7]) {
    let (mut e, name) = (UErrorCode(0), std::ffi::CString::new(language.replace('-', "_")).unwrap_or_default());
    let c = unsafe { ucal_open(std::ptr::null(), 0, PCSTR(name.as_ptr() as _), UCAL_GREGORIAN, &mut e) };
    if e.0 > 0 || c.is_null() { return (1, [true, false, false, false, false, false, true]); }
    let c = Zone(c);
    let first = unsafe { ucal_getAttribute(c.0 as _, UCAL_FIRST_DAY_OF_WEEK) };
    let free = std::array::from_fn(|d| unsafe { ucal_getDayOfWeekType(c.0 as _, UCalendarDaysOfWeek(d as i32 + 1), &mut e) } != UCAL_WEEKDAY);
    ((first - 1).rem_euclid(7) as usize, free)
}

/// A number as the language writes it: exactly so many digits behind the point, or so many that count.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Digits { Behind(i32), UpTo(i32), Counting(i32) }
pub fn figure(v: f64, d: Digits, percent: bool, language: &str) -> String {
    let name = std::ffi::CString::new(format!("{}@numbers=latn", language.replace('-', "_"))).unwrap_or_default();
    let (mut e, mut out) = (UErrorCode(0), [0u16; 64]);
    unsafe {
        let f = unum_open(if percent { UNUM_PERCENT } else { UNUM_DECIMAL }, std::ptr::null(), 0, PCSTR(name.as_ptr() as _), std::ptr::null_mut(), &mut e);
        if e.0 > 0 || f.is_null() { return format!("{v}"); }
        match d {
            Digits::Behind(n) => { unum_setAttribute(f, UNUM_MIN_FRACTION_DIGITS, n); unum_setAttribute(f, UNUM_MAX_FRACTION_DIGITS, n); }
            Digits::UpTo(n) => { unum_setAttribute(f, UNUM_MIN_FRACTION_DIGITS, 0); unum_setAttribute(f, UNUM_MAX_FRACTION_DIGITS, n); }
            Digits::Counting(n) => { unum_setAttribute(f, UNUM_SIGNIFICANT_DIGITS_USED, 1); unum_setAttribute(f, UNUM_MIN_SIGNIFICANT_DIGITS, n); unum_setAttribute(f, UNUM_MAX_SIGNIFICANT_DIGITS, n); }
        }
        unum_setAttribute(f, UNUM_ROUNDING_MODE, UNUM_ROUND_HALFUP.0);
        let n = unum_formatDouble(f as _, v, out.as_mut_ptr(), 64, std::ptr::null_mut(), &mut e);
        unum_close(f);
        String::from_utf16_lossy(&out[..n.clamp(0, 64) as usize])
    }
}
/// "Indian Rupee" for INR; the sign: "₹". The code itself when nobody knows it.
pub fn money(code: &str, sign: bool) -> String {
    let (c, mut choice, mut len, mut e) = (wide(code), 0i8, 0, UErrorCode(0));
    let p = unsafe { ucurr_getName(c.as_ptr(), windows::core::s!("en"), if sign { UCURR_NARROW_SYMBOL_NAME } else { UCURR_LONG_NAME }, &mut choice, &mut len, &mut e) };
    if e.0 > 0 || p.is_null() || code.len() != 3 { return code.to_owned(); }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len.max(0) as usize) })
}

/// "US dollar", or "US dollars" for any number but one.
pub fn coins(code: &str, one: bool) -> String {
    let (c, mut choice, mut len, mut e) = (wide(code), 0i8, 0, UErrorCode(0));
    let p = unsafe { ucurr_getPluralName(c.as_ptr(), windows::core::s!("en"), &mut choice, if one { windows::core::s!("one") } else { windows::core::s!("other") }, &mut len, &mut e) };
    if e.0 > 0 || p.is_null() || code.len() != 3 { return code.to_owned(); }
    String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(p, len.max(0) as usize) })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn days_and_dates_go_both_ways() {
        assert_eq!((number(1970, 1, 1), number(2000, 3, 1), number(1969, 12, 31)), (0, 11017, -1));
        for d in (-800_000..800_000).step_by(997) { let (y, m, n) = date(d); assert_eq!(number(y, m, n), d); }
        assert_eq!((weekday(number(2026, 12, 22)), weekday(number(1970, 1, 1))), (2, 4));
        assert_eq!(read_day("2026-12-22T14:00"), Some(number(2026, 12, 22)));
        assert_eq!((read_day("2026-13-22"), read_day("soon"), read_day("")), (None, None, None));
        let w = Wall { y: 2026, m: 2, d: 28, h: 23, min: 59, s: 58 };
        assert_eq!(Wall::of(w.flat()), w);
    }
    #[test]
    fn the_time_elsewhere() {
        let t = Wall { y: 2026, m: 7, d: 1, h: 12, ..Default::default() }.flat();
        assert_eq!(time_in("Asia/Tokyo", t).map(|w| (w.h, w.min)), Some((21, 0)));
        assert_eq!(time_in("Asia/Kolkata", t).map(|w| (w.h, w.min)), Some((17, 30)));
        assert_eq!(time_in("Europe/London", t).map(|w| w.h), Some(13), "summer");
        assert_eq!(time_in("America/New_York", t - 180 * DAY).map(|w| w.h), Some(7), "winter");
        assert_eq!((time_in("No/Where", t), time_in("", t)), (None, None));
        assert!(!home().is_empty());
        assert_eq!(moment(&local(t)), t);
    }
    #[test]
    fn figures_as_on_the_pages() {
        assert_eq!((figures(0, 5, false), figures(14, 9, false), figures(9, 0, true)), (("12:05".into(), "AM"), ("2:09".into(), "PM"), ("09:00".into(), "")));
        assert_eq!(week("en-US"), (0, [true, false, false, false, false, false, true]));
        assert_eq!(week("de-DE").0, 1);
        assert_eq!(figure(1234.5, Digits::Behind(2), false, "en-US"), "1,234.50");
        assert_eq!(figure(0.0012345, Digits::Counting(3), false, "en-US"), "0.00123");
        assert_eq!(figure(0.0018, Digits::Behind(2), true, "en-US"), "0.18%");
        assert_eq!((money("INR", false), money("INR", true), money("USD", false), money("XQZ", true)), ("Indian Rupee".into(), "₹".into(), "US Dollar".into(), "XQZ".into()));
    }
}
