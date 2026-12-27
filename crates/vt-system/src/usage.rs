//! Screen Time: how long which app was in front, for each hour and day. It only adds up what it is fed: the clock, the windows and
//! the file are the business of the app. Kept are the name of an app and what starts it: no title, address or document comes in here.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `target`: for its icon and to open it; "" when unknown.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Used { pub name: String, pub target: String, pub seconds: u32 }
/// `hours`: seconds in each hour of the day, 24 of them. They and the apps both add up to `seconds`.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Day { pub seconds: u32, pub hours: Vec<u32>, pub apps: Vec<Used> }
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Total { pub date: String, pub seconds: u32 }
/// `since`: the first day that was measured ("2026-12-23"), None before the first minute. `week`: seven days, today last.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct ScreenTime { pub since: Option<String>, pub today: Day, pub week: Vec<Total> }

/// Seconds that one step counts at most: after more the PC slept, or nobody measured.
pub const GAP: u64 = 90;
const DAYS: i64 = 30;
/// Days in the file at most. More than `DAYS` only after the clock of the PC was wrong.
const MOST_DAYS: usize = 60;
/// For each day, the one called `OTHER` included.
const APPS: usize = 200;
/// In an answer, `OTHER` included.
const SHOWN: usize = 12;
/// All that has no name of its own, and what is too much for the list.
pub const OTHER: &str = "Other";
const DAY: i64 = 86_400;
const HOUR: i64 = 3600;

/// `steady`: seconds of a clock that nobody sets and that goes on while the PC sleeps. `local`: what the clock on the wall says, in seconds since 1970.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Now { pub steady: u64, pub local: i64 }

#[derive(Debug, Clone, PartialEq)]
struct Last { at: Now, app: Option<(String, String)>, active: bool }

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Log {
    /// By date, so the oldest comes first.
    days: BTreeMap<String, Day>,
    #[serde(skip)]
    last: Option<Last>,
}

impl Log {
    /// `app`: name and target of the app in front from now on, None for the desktop. `active`: somebody is there.
    /// The time since the last feed goes to the app that was in front then, if somebody was there then and is now. True when something was counted.
    pub fn feed(&mut self, now: Now, app: Option<(&str, &str)>, active: bool) -> bool {
        let new = Last { at: now, app: app.map(|(n, t)| (n.to_string(), t.to_string())), active };
        let Some(last) = self.last.replace(new) else { return false };
        let Some((name, target)) = last.app.filter(|_| last.active && active) else { return false };
        // Whole seconds of one clock: what a step loses the next one has, so many short steps are as exact as a long one.
        let gap = now.steady.saturating_sub(last.at.steady);
        // What is known of a long gap is how it began. Otherwise the clock counts that is right now, also when it was just set.
        let (mut at, end) = if gap > GAP { (last.at.local, last.at.local + GAP as i64) } else { (now.local - gap as i64, now.local) };
        let mut counted = false;
        while at < end {
            let next = (at.div_euclid(HOUR) * HOUR + HOUR).min(end);
            counted |= self.add(at, (next - at) as u32, &name, &target);
            at = next;
        }
        if counted { self.prune(now.local, false); }
        counted
    }

    /// Nobody measures from now on: the time until the next feed is nobody's.
    pub fn pause(&mut self) { self.last = None; }

    fn add(&mut self, at: i64, seconds: u32, name: &str, target: &str) -> bool {
        let hour = (at.rem_euclid(DAY) / HOUR) as usize;
        let key = date(at.div_euclid(DAY));
        // An hour that comes twice, because the clock was set back, still has only 3600 seconds.
        let seconds = seconds.min(3600 - self.days.get(&key).map_or(0, |d| d.hours[hour]));
        if seconds == 0 { return false; }
        let day = self.days.entry(key).or_insert_with(|| Day { hours: vec![0; 24], ..Day::default() });
        let (name, target) = (worded(name), if target.len() <= 1000 { target } else { "" });
        // What Windows calls the same is one app: its file may lie elsewhere after an update.
        let known = |apps: &[Used], name: &str| apps.iter().position(|u| u.name == name);
        let i = known(&day.apps, &name).unwrap_or_else(|| {
            let (name, target) = if day.apps.len() < APPS - 1 && name != OTHER { (name, target) } else { (OTHER.into(), "") };
            known(&day.apps, &name).unwrap_or_else(|| {
                day.apps.push(Used { name, target: target.into(), seconds: 0 });
                day.apps.len() - 1
            })
        });
        let app = &mut day.apps[i];
        if app.name != OTHER && app.target != target { app.target = target.into(); }
        app.seconds += seconds;
        day.hours[hour] += seconds;
        day.seconds += seconds;
        true
    }

    /// Throws away what is older than 30 days. True when there was any. Days that lie ahead stay: it may be today's clock that is wrong.
    /// So it may when all days before today, more than one, would go at once: unless `sure`, they stay until today has an hour.
    pub fn prune(&mut self, local: i64, sure: bool) -> bool {
        let before = self.days.len();
        let first = date(local.div_euclid(DAY) - DAYS + 1);
        let today = date(local.div_euclid(DAY));
        let doubt = !sure && self.days.get(&today).is_none_or(|d| d.seconds < HOUR as u32) && self.days.range(..first.clone()).count() > 1 && self.days.range(first.clone()..today).next().is_none();
        if !doubt { self.days.retain(|d, _| *d >= first); }
        while self.days.len() > MOST_DAYS { self.days.pop_last(); }
        self.days.len() != before
    }

    /// After reading: a day that this file cannot have written only takes itself away.
    pub fn clean(mut self) -> Log {
        let sum = |all: &mut dyn Iterator<Item = u32>| all.map(u64::from).sum::<u64>();
        self.days.retain(|key, d| {
            let app = |u: &Used| u.seconds > 0 && u.target.len() <= 1000 && u.name == worded(&u.name);
            day_of(key).is_some() && d.hours.len() == 24 && d.hours.iter().all(|h| *h <= 3600) && d.apps.len() <= APPS && d.apps.iter().all(app)
                && sum(&mut d.hours.iter().copied()) == u64::from(d.seconds) && sum(&mut d.apps.iter().map(|u| u.seconds)) == u64::from(d.seconds)
        });
        self
    }

    pub fn is_empty(&self) -> bool { self.days.is_empty() }

    pub fn answer(&self, local: i64) -> ScreenTime {
        let today = local.div_euclid(DAY);
        let mut day = self.days.get(&date(today)).cloned().unwrap_or_else(|| Day { hours: vec![0; 24], ..Day::default() });
        day.apps = shown(day.apps);
        let week = (today - 6..=today).map(|d| { let date = date(d); Total { seconds: self.days.get(&date).map_or(0, |d| d.seconds), date } }).collect();
        let minute = self.days.values().map(|d| u64::from(d.seconds)).sum::<u64>() >= 60;
        ScreenTime { since: self.days.keys().next().filter(|_| minute).cloned(), today: day, week }
    }
}

/// The longest first, what does not fit together at the end.
fn shown(apps: Vec<Used>) -> Vec<Used> {
    let (rest, mut apps): (Vec<Used>, Vec<Used>) = apps.into_iter().partition(|u| u.name == OTHER);
    apps.sort_by(|a, b| b.seconds.cmp(&a.seconds).then_with(|| a.name.cmp(&b.name)));
    let keep = if apps.len() + rest.len() > SHOWN { SHOWN - 1 } else { apps.len() };
    let seconds = rest.iter().chain(&apps[keep.min(apps.len())..]).map(|u| u.seconds).sum();
    apps.truncate(keep);
    if seconds > 0 { apps.push(Used { name: OTHER.into(), target: String::new(), seconds }); }
    apps
}

/// One short line. Without any letters it is one of the others.
fn worded(name: &str) -> String {
    let line: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let short: String = line.trim().chars().take(100).collect();
    if short.trim_end().is_empty() { OTHER.into() } else { short.trim_end().into() }
}

/// Days since 1970 of a date of the Gregorian calendar.
fn days(y: i64, m: i64, d: i64) -> i64 {
    // Years that begin in March: the day that comes and goes is the last one.
    let y = y - i64::from(m <= 2);
    y * 365 + y.div_euclid(4) - y.div_euclid(100) + y.div_euclid(400) + (153 * ((m + 9) % 12) + 2) / 5 + d - 1 - 719_468
}
/// "2026-12-23"
fn date(day: i64) -> String {
    // The guess is never too late.
    let mut y = 1970 + day.div_euclid(if day < 0 { 365 } else { 366 });
    while days(y + 1, 1, 1) <= day { y += 1; }
    let m = (1..=12).rev().find(|m| days(y, *m, 1) <= day).unwrap_or(1);
    format!("{y:04}-{m:02}-{:02}", day - days(y, m, 1) + 1)
}
fn day_of(text: &str) -> Option<i64> {
    let mut parts = text.split('-').map(|p| p.parse::<i64>().ok().filter(|n| (1..=9999).contains(n)));
    let (y, m, d) = (parts.next()??, parts.next()??, parts.next()??);
    Some(days(y, m, d)).filter(|day| m <= 12 && d <= 31 && date(*day) == text)
}
/// `Now::local` from what a clock shows.
pub fn seconds((y, m, d): (u16, u16, u16), (h, min, s): (u16, u16, u16)) -> i64 {
    days(y.into(), m.into(), d.into()) * DAY + i64::from(h) * HOUR + i64::from(min) * 60 + i64::from(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORD: Option<(&str, &str)> = Some(("Word", "C:\\Apps\\word.exe"));
    const CHROME: Option<(&str, &str)> = Some(("Chrome", "C:\\Apps\\chrome.exe"));
    /// Wednesday, 23 December 2026.
    fn at(h: u16, m: u16, s: u16) -> i64 { seconds((2026, 12, 23), (h, m, s)) }
    /// Both clocks run together.
    fn now(local: i64) -> Now { Now { steady: (local - at(0, 0, 0) + 10_000_000) as u64, local } }
    fn whole(d: &Day) {
        assert_eq!(d.hours.iter().sum::<u32>(), d.seconds, "hours");
        assert_eq!(d.apps.iter().map(|u| u.seconds).sum::<u32>(), d.seconds, "apps");
        assert!(d.hours.len() == 24 && d.hours.iter().all(|h| *h <= 3600));
    }
    fn used(d: &Day, name: &str) -> u32 { d.apps.iter().find(|u| u.name == name).map_or(0, |u| u.seconds) }
    /// Feeds every 60 s from `from` to `to`.
    fn run(log: &mut Log, from: i64, to: i64, app: Option<(&str, &str)>) {
        let mut t = from;
        while t < to { log.feed(now(t), app, true); t += 60; }
        log.feed(now(to), app, true);
    }

    #[test]
    fn dates_go_there_and_back() {
        for (day, text) in [(0, "1970-01-01"), (-1, "1969-12-31"), (11_016, "2000-02-29"), (19_782, "2024-02-29"), (20_810, "2026-12-23"), (20_819, "2027-01-01"), (47_541, "2100-03-01")] {
            assert_eq!((date(day).as_str(), day_of(text)), (text, Some(day)));
        }
        for day in -1000..60_000 { assert_eq!(day_of(&date(day)), Some(day)); }
        for bad in ["", "2026-12", "2026-12-32", "2026-02-29", "2026-13-01", "2026-1-1", "26-12-23", "2026-12-23-1", "2026-12-xx", "+026-12-23"] { assert_eq!(day_of(bad), None, "{bad}"); }
    }

    #[test]
    fn two_apps_and_an_hour_that_ends() {
        let mut log = Log::default();
        log.feed(now(at(9, 58, 30)), WORD, true);
        log.feed(now(at(9, 59, 20)), WORD, true);
        log.feed(now(at(10, 0, 10)), CHROME, true); // 50 s of Word, 10 of them after ten
        log.feed(now(at(10, 0, 40)), None, true); // the desktop: 30 s of Chrome before it
        log.feed(now(at(10, 1, 40)), WORD, true); // a minute of nobody
        let a = log.answer(at(10, 2, 0));
        whole(&a.today);
        assert_eq!((a.today.hours[9], a.today.hours[10], a.today.seconds), (90, 40, 130));
        assert_eq!((used(&a.today, "Word"), used(&a.today, "Chrome"), a.today.apps[0].name.as_str()), (100, 30, "Word"));
        assert_eq!((a.since.as_deref(), a.week.len(), a.week[6].date.as_str(), a.week[6].seconds, a.week[0].date.as_str()), (Some("2026-12-23"), 7, "2026-12-23", 130, "2026-12-17"));
    }

    #[test]
    fn midnight_begins_a_new_day() {
        let mut log = Log::default();
        let midnight = at(0, 0, 0) + DAY;
        run(&mut log, midnight - 150, midnight + 90, WORD);
        let (old, new) = (log.answer(midnight - 1), log.answer(midnight + 90));
        assert_eq!((old.today.seconds, old.today.hours[23], new.today.seconds, new.today.hours[0]), (150, 150, 90, 90));
        assert_eq!((new.week[5].seconds, new.week[6].seconds, new.week[6].date.as_str(), new.since.as_deref()), (150, 90, "2026-12-24", Some("2026-12-23")));
        // One step over midnight as well.
        let mut log = Log::default();
        log.feed(now(midnight - 20), WORD, true);
        log.feed(now(midnight + 30), WORD, true);
        assert_eq!((log.answer(midnight - 1).today.seconds, log.answer(midnight).today.seconds), (20, 30));
    }

    #[test]
    fn sleep_counts_90_seconds_where_it_began() {
        let mut log = Log::default();
        let night = at(23, 59, 0);
        log.feed(now(night), WORD, true);
        assert!(log.feed(now(night + 8 * HOUR), WORD, true));
        assert_eq!((log.answer(night).today.seconds, log.answer(night + 8 * HOUR).today.seconds), (60, 30));
        let mut log = Log::default();
        log.feed(now(at(9, 0, 0)), WORD, true);
        log.feed(now(at(9, 1, 30)), WORD, true);
        log.feed(now(at(9, 3, 1)), WORD, true);
        assert_eq!(log.answer(at(9, 4, 0)).today.seconds, 180, "90 s count whole, 91 s as 90");
        log.pause();
        log.feed(now(at(9, 3, 30)), WORD, true);
        assert_eq!(log.answer(at(9, 4, 0)).today.seconds, 180, "nobody measured in between");
    }

    #[test]
    fn a_clock_that_is_set_changes_no_length() {
        let mut log = Log::default();
        let step = |log: &mut Log, steady, local| { log.feed(Now { steady, local }, WORD, true) };
        step(&mut log, 1000, at(12, 30, 0));
        step(&mut log, 1060, at(12, 31, 0));
        step(&mut log, 1100, at(11, 31, 40)); // an hour back
        step(&mut log, 1160, at(11, 32, 40));
        step(&mut log, 1200, at(15, 33, 20)); // four hours ahead
        let a = log.answer(at(16, 0, 0));
        whole(&a.today);
        assert_eq!((a.today.seconds, a.today.hours[12], a.today.hours[11], a.today.hours[15]), (200, 60, 100, 40));
        step(&mut log, 1260, at(15, 34, 20) - 400 * DAY); // the battery of the clock is empty
        step(&mut log, 1320, at(15, 35, 20));
        let a = log.answer(at(16, 0, 0));
        assert_eq!((a.today.seconds, a.since.as_deref()), (260, Some("2026-12-23")), "nothing is lost, and the wrong day is gone");
        // The last hour of summer time comes twice: it stays an hour.
        let mut log = Log::default();
        run(&mut log, at(2, 0, 0), at(3, 0, 0), WORD);
        log.pause();
        let mut other = Log { days: log.days.clone(), last: None };
        run(&mut other, at(2, 0, 0), at(3, 0, 0), CHROME);
        assert_eq!((other.answer(at(4, 0, 0)).today, other.days), (log.answer(at(4, 0, 0)).today, log.days));
    }

    #[test]
    fn only_while_somebody_is_there() {
        let mut log = Log::default();
        for (s, active) in [(0, true), (10, true), (40, false), (70, false), (100, true), (105, true)] { log.feed(now(at(9, 0, s)), WORD, active); }
        assert_eq!(log.answer(at(9, 5, 0)).today.seconds, 15);
        assert_eq!(log.answer(at(9, 5, 0)).since, None, "not a minute yet");
        assert_eq!(Log::default().answer(at(9, 0, 0)).today.hours.len(), 24);
    }

    #[test]
    fn limits_of_apps_and_days() {
        let mut log = Log::default();
        let mut t = at(8, 0, 0);
        for i in 0..260 {
            log.feed(now(t), Some((&format!("App {i}"), "x")), true);
            t += 1 + i64::from(i < 5) * 9;
        }
        log.feed(now(t), None, true);
        let day = &log.days["2026-12-23"];
        whole(day);
        assert_eq!((day.apps.len(), used(day, OTHER), day.seconds), (200, 61, 305));
        let a = log.answer(t);
        whole(&a.today);
        assert_eq!((a.today.apps.len(), a.today.apps[0].name.as_str(), a.today.apps[11].name.as_str()), (12, "App 0", OTHER));
        let few = |n: u32, other: bool| shown((1..=n).map(|i| Used { name: format!("{i}"), target: String::new(), seconds: i }).chain(other.then(|| Used { name: OTHER.into(), target: String::new(), seconds: 1 })).collect());
        assert_eq!((few(12, false).len(), few(12, true).len(), few(11, true).len(), few(13, false).len(), few(0, false).len()), (12, 12, 12, 12, 0));
        assert_eq!((few(12, true)[11].seconds, few(13, false)[11].seconds, few(13, false)[10].seconds), (2, 3, 3));

        let mut log = Log::default();
        for d in 0..100 { let t = at(12, 0, 0) + d * DAY; log.pause(); log.feed(now(t), WORD, true); log.feed(now(t + 60), WORD, true); }
        assert_eq!(log.days.len(), 30);
        assert!(log.prune(at(0, 0, 0) + 100 * DAY, true) && log.days.len() == 29 && !log.prune(at(0, 0, 0) + 100 * DAY, true));
        assert!(!log.prune(at(0, 0, 0) + 200 * DAY, false) && log.days.len() == 29); // the clock may be wrong
        assert!(log.prune(at(0, 0, 0) + 200 * DAY, true) && log.is_empty());
    }

    #[test]
    fn names_are_short_lines_and_the_newest_target_counts() {
        let mut log = Log::default();
        for (i, (n, t)) in [("  Zed\nEditor\t", "old"), ("Zed Editor", "new"), ("", "x"), (" \r\n", "y"), (&"é".repeat(300), &"z".repeat(5000)), ("end", "")].into_iter().enumerate() {
            log.feed(now(at(9, 0, i as u16)), Some((n, t)), true);
        }
        let apps = &log.days["2026-12-23"].apps;
        assert_eq!(apps[0], Used { name: "Zed Editor".into(), target: "new".into(), seconds: 2 });
        assert_eq!(apps[1], Used { name: OTHER.into(), target: String::new(), seconds: 2 });
        assert_eq!((apps[2].name.chars().count(), apps[2].target.as_str(), apps.len()), (100, "", 3));
        assert_eq!(log.clone().clean().days, log.days);
    }

    #[test]
    fn as_json_and_back_without_what_makes_no_sense() {
        let mut log = Log::default();
        run(&mut log, at(9, 0, 0), at(9, 30, 0), WORD);
        let text = serde_json::to_string(&log).expect("json");
        assert!(!text.contains("last"));
        let back: Log = serde_json::from_str(&text).expect("log");
        assert_eq!((back.clone().clean().days, back.last), (log.days.clone(), None));
        for (from, to) in [("2026-12-23", "2026-12-99"), ("\"seconds\":1800,\"hours\"", "\"seconds\":1801,\"hours\""), ("\"name\":\"Word\"", "\"name\":\" \""), ("[0,", "[4000,")] {
            assert!(text.contains(from), "{from}");
            assert!(serde_json::from_str::<Log>(&text.replacen(from, to, 1)).expect("still a log").clean().is_empty(), "{to}");
        }
    }

    /// 10 000 steps with sleep, clocks that jump, an empty desk and many apps: every day adds up, and all of them to what was fed.
    #[test]
    fn ten_thousand_random_feeds_add_up() {
        let mut seed = 0x2026_1223_u64;
        let mut dice = move |n: u64| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; seed % n };
        let mut log = Log::default();
        let (mut now, mut fed, mut before) = (Now { steady: 5_000, local: at(22, 0, 0) }, 0u64, false);
        for i in 0..10_000 {
            let step = match dice(100) { 0 => dice(30_000), 1..=50 => dice(5), _ => dice(80) };
            now = Now { steady: now.steady + step, local: now.local + step as i64 };
            if dice(200) == 0 { now.local += dice(20_000) as i64 - 10_000; }
            let name = format!("App {}", if dice(3) == 0 { dice(400) } else { dice(8) });
            let (front, active) = (dice(10) > 0, dice(8) > 0);
            log.feed(now, front.then_some((name.as_str(), "x")), active);
            if before && active { fed += step.min(GAP); }
            before = front && active;
            if i % 50 == 0 || i > 9_900 {
                log.days.values().for_each(whole);
                let a = log.answer(now.local);
                whole(&a.today);
                assert!(a.today.apps.len() <= SHOWN && a.week[6].seconds == a.today.seconds && log.days.len() <= MOST_DAYS);
            }
        }
        let all: u64 = log.days.values().map(|d| u64::from(d.seconds)).sum();
        // Less only where the clock went back into an hour that was full already.
        assert!(all > 100_000 && all <= fed && all * 100 >= fed * 98, "{all} of {fed}");
        println!("{all} s counted of {fed} s fed, {} days", log.days.len());
        assert_eq!(log.clone().clean().days, log.days, "what was written is read again");
    }
}
