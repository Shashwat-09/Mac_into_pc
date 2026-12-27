//! What the widgets Screen Time, Currencies and Up Next ask for, and the measuring behind the first. Which widgets there are: widgets.rs.
//! Without a widget of the kind `screen` nothing is measured: `front` tells nobody which app it is, and `Keeper::rest` sets no clock.
use crate::{commands::run, settings::started, state::{lock, log, AppState}, widgets::{widgets_get, Item}};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    io::{ErrorKind, Write},
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, Ordering::SeqCst}, mpsc::{channel, RecvTimeoutError, Sender}, Arc, Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager, RunEvent, Url, Wry};
use vt_search::{convert, weather::{page, Page}};
use vt_system::{idle::{self, Plays}, usage::{self, Log, Now, ScreenTime}};
use vt_win::WindowInfo;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// What one euro buys. `old`: the same on the day `before`, when it is known.
#[derive(Debug, Clone, Default, Serialize, PartialEq)]
pub struct Money { pub date: String, pub rates: BTreeMap<String, f64>, pub before: Option<String>, pub old: BTreeMap<String, f64> }
/// `text`: the calendar as it came (iCalendar). `at`: unix time of the answer, older when the net is away.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Ics { pub text: String, pub at: i64 }

// ---------- files ----------
/// Whoever looks through new files, a virus scanner for one, holds them for a moment.
fn again<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut tries = 0;
    loop {
        match f() {
            Err(e) if tries < 5 && e.kind() != ErrorKind::NotFound => { tries += 1; std::thread::sleep(Duration::from_millis(10 << tries)); }
            done => return done,
        }
    }
}
/// All of it or nothing: a temp file, then its name.
fn write(file: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let temp = file.with_extension("json.tmp");
    again(|| {
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, file)
    })
}
fn unix(t: SystemTime) -> i64 { t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

// ---------- Screen Time: what was measured, usage.json in the data folder ----------
const FILE: &str = "usage.json";
const UNREAD: &str = "The screen time could not be read. Try again.";

/// Read when it is first needed.
struct Book { log: Option<Log>, unsaved: bool }
static BOOK: Mutex<Book> = Mutex::new(Book { log: None, unsaved: false });
impl Book {
    /// An error: there is a file, and it cannot be read just now. Then nothing may be written over it.
    fn open(&mut self, dir: &Path) -> Result<&mut Log, String> {
        if self.log.is_none() {
            let file = dir.join(FILE);
            let bytes = match again(|| std::fs::read(&file)) {
                Ok(b) => Some(b),
                Err(e) if e.kind() == ErrorKind::NotFound => None,
                Err(e) => { log(&format!("{FILE}: {e}")); return Err(UNREAD.into()); }
            };
            let read = bytes.as_ref().map(|b| serde_json::from_slice::<Log>(b));
            if let (Some(b), Some(Err(_))) = (&bytes, &read) {
                let bad = dir.join(format!("{FILE}.bad"));
                let kept = again(|| std::fs::rename(&file, &bad)).or_else(|_| std::fs::write(&bad, b));
                log(&format!("{FILE} was broken, so the screen time starts anew; {}", if kept.is_ok() { "the old file is beside it as .bad" } else { "the old file could not be kept" }));
            }
            self.log = Some(read.and_then(Result::ok).unwrap_or_default().clean());
        }
        self.log.as_mut().ok_or_else(|| UNREAD.into())
    }
    fn save(&mut self, dir: &Path) {
        let Some(l) = self.log.as_ref().filter(|_| self.unsaved) else { return };
        let file = dir.join(FILE);
        let done = if l.is_empty() { again(|| std::fs::remove_file(&file)).or_else(|e| if e.kind() == ErrorKind::NotFound { Ok(()) } else { Err(e) }) }
            else { serde_json::to_vec(l).map_err(Into::into).and_then(|b| write(&file, &b)) };
        match done { Ok(()) => self.unsaved = false, Err(e) => log(&format!("{FILE}: {e}")) }
    }
    /// Out of memory, unless the file does not have it yet.
    fn close(&mut self) { if !self.unsaved { self.log = None; } }
}

// ---------- Screen Time: measuring ----------
/// The app in front: its name and what starts it. None for the desktop.
type App = Option<(String, String)>;
enum News { Front(App), Widgets(String) }

/// There is a widget of the kind `screen`.
static ON: AtomicBool = AtomicBool::new(false);
static NEWS: OnceLock<Sender<News>> = OnceLock::new();

/// Without input for so long nobody is there, unless something plays.
const QUIET: u64 = 120;
/// Between two looks, and between two times the file is written.
const LOOK: Duration = Duration::from_secs(60);
/// Between two times old days and old calendars are thrown away. Only while there are any.
const TIDY: Duration = Duration::from_secs(6 * 3600);

/// From `background::front`, about every second. `changed`: something about the window in front did. Never in a safe run, and not before Start.
pub fn front(app: &AppHandle, now: Option<&WindowInfo>, changed: bool) {
    if app.state::<AppState>().safe { return; }
    let Some(news) = NEWS.get() else { if started(app) { start(app); } return };
    if changed && ON.load(SeqCst) { let _ = news.send(News::Front(now.map(|w| app_of(w, |target| listed(app, target))))); }
}

/// All that is ever kept of a window. Its title ends here.
fn app_of(w: &WindowInfo, listed: impl FnOnce(&str) -> Option<String>) -> (String, String) {
    // Of some programs Windows does not tell the file. vt_win then calls them by their title, and that may name a document.
    let untold = w.exe.is_empty() && w.app_name == w.title;
    (if untold { listed(&w.target).unwrap_or_default() } else { w.app_name.clone() }, w.target.clone())
}
/// The name in the list of apps.
fn listed(app: &AppHandle, target: &str) -> Option<String> {
    if target.is_empty() { return None; }
    app.state::<AppState>().engine.apps().into_iter().find(|a| a.target == target).map(|a| a.name)
}

fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    if NEWS.set(tx.clone()).is_err() { return; }
    let app = app.clone();
    let spawned = std::thread::Builder::new().name("screen time".into()).spawn(move || {
        // First listen, then ask: what changes in between comes twice, and not never.
        crate::native::hear(&app, "widgets-changed", move |list| { let _ = tx.send(News::Widgets(list.into())); });
        let dir = app.state::<AppState>().dir.clone();
        let at_the_end = dir.clone();
        let end = tauri::plugin::Builder::<Wry>::new("screen-time").on_event(move |_, e| if matches!(e, RunEvent::Exit) { lock(&BOOK).save(&at_the_end); }).build();
        if app.plugin(end).is_err() { log("The last minute of the screen time will not be saved at the end"); }
        let mut keeper = Keeper::new(Pc(app), dir, &ON, &BOOK);
        let mut news = None;
        loop {
            crate::background::guard(|| keeper.turn(news.take()));
            news = match keeper.rest() {
                Some(time) => match rx.recv_timeout(time) { Ok(n) => Some(n), Err(RecvTimeoutError::Timeout) => None, Err(_) => return },
                None => match rx.recv() { Ok(n) => Some(n), Err(_) => return },
            };
        }
    });
    if spawned.is_err() { log("The screen time is not measured: its thread did not start"); }
}

/// What the keeper asks of the PC.
trait World {
    /// None: the list cannot be read just now.
    fn widgets(&self) -> Option<Vec<Item>>;
    fn front(&self) -> App;
    fn there(&self) -> bool;
    fn now(&self) -> Now;
}
struct Pc(AppHandle);
impl World for Pc {
    fn widgets(&self) -> Option<Vec<Item>> { tauri::async_runtime::block_on(widgets_get(self.0.clone())).ok().map(|s| s.items) }
    fn front(&self) -> App {
        let now = lock(&self.0.state::<AppState>().front).clone();
        now.map(|w| app_of(&w, |target| listed(&self.0, target)))
    }
    fn there(&self) -> bool {
        // Keep Awake and a film as our own wallpaper keep the display on as well, with nobody there.
        let ours = || vt_system::power::keep_awake() || is_film(&lock(&self.0.state::<AppState>().settings).wallpaper);
        there(idle::locked(), idle::seconds(), || idle::playing(vt_win::fullscreen_in_front), ours)
    }
    fn now(&self) -> Now { Now { steady: idle::now() / 1000, local: local() } }
}
fn local() -> i64 {
    let t = unsafe { GetLocalTime() };
    usage::seconds((t.wYear, t.wMonth, t.wDay), (t.wHour, t.wMinute, t.wSecond))
}
/// The same signals as in saver.rs. When Windows does not say when the last input was, somebody is there.
fn there(locked: bool, quiet: Option<u64>, plays: impl FnOnce() -> Option<Plays>, ours: impl FnOnce() -> bool) -> bool {
    if locked { return false; }
    quiet.is_none_or(|s| s < QUIET) || match plays() { Some(Plays::Display) => !ours(), p => p.is_some() }
}
/// The setting `wallpaper` names a film, see `is_film` in saver.rs.
fn is_film(setting: &str) -> bool {
    let kind = Path::new(setting).extension().and_then(|e| e.to_str()).unwrap_or_default().to_ascii_lowercase();
    !setting.is_empty() && !setting.starts_with("scene:") && !["jpg", "jpeg", "jfif", "png", "bmp", "gif", "tif", "tiff", "webp", "heic", "avif"].contains(&kind.as_str())
}

#[derive(Deserialize)]
struct List { items: Vec<Item> }

/// Follows the list of widgets, and measures while it has to.
struct Keeper<W> {
    pc: W, dir: PathBuf, on: &'static AtomicBool, book: &'static Mutex<Book>,
    front: App,
    /// The next look, only while measuring.
    look: Instant,
    saved: Instant,
    /// Names of the copies of calendars that widgets show. None: the list of widgets is not known yet.
    used: Option<HashSet<String>>,
    /// The next tidying up. None: there is nothing that grows old.
    tidy: Option<Instant>,
}
impl<W: World> Keeper<W> {
    fn new(pc: W, dir: PathBuf, on: &'static AtomicBool, book: &'static Mutex<Book>) -> Self {
        Keeper { pc, dir, on, book, front: None, look: Instant::now(), saved: Instant::now(), used: None, tidy: None }
    }

    fn turn(&mut self, news: Option<News>) {
        match news {
            Some(News::Widgets(state)) => if let Ok(l) = serde_json::from_str::<List>(&state) { self.widgets(&l.items); },
            // Titles change all the time, that is no other app.
            Some(News::Front(app)) if self.on.load(SeqCst) && app != self.front => { self.front = app; self.measure(); }
            _ => {}
        }
        if self.used.is_none() {
            match self.pc.widgets() { Some(items) => self.widgets(&items), None => self.look = Instant::now() + LOOK }
        }
        if self.on.load(SeqCst) && Instant::now() >= self.look { self.measure(); }
        if self.tidy.is_some_and(|t| Instant::now() >= t) { self.tidy_up(); }
    }

    /// How long nothing can happen but news. None: for ever, nothing is measured and nothing grows old.
    fn rest(&self) -> Option<Duration> {
        let look = (self.on.load(SeqCst) || self.used.is_none()).then_some(self.look);
        look.into_iter().chain(self.tidy).min().map(|t| t.saturating_duration_since(Instant::now()))
    }

    fn widgets(&mut self, items: &[Item]) {
        let on = items.iter().any(|i| i.kind == "screen");
        if on != self.on.swap(on, SeqCst) {
            if on {
                self.saved = Instant::now();
                self.front = self.pc.front();
                self.measure();
            } else {
                self.measure();
                let mut book = lock(self.book);
                if let Some(l) = &mut book.log { l.pause(); }
                book.save(&self.dir);
                book.close();
                self.front = None;
            }
        }
        let mut used = HashSet::new();
        items.iter().filter(|i| i.kind == "events").for_each(|i| addresses(&i.opt, &mut used));
        if self.used.as_ref() != Some(&used) || self.tidy.is_none() {
            self.used = Some(used);
            self.tidy_up();
        }
    }

    fn measure(&mut self) {
        let (there, now) = (self.pc.there(), self.pc.now()); // Windows may take its time: not under the lock
        let mut book = lock(self.book);
        let counted = book.open(&self.dir).is_ok_and(|l| l.feed(now, self.front.as_ref().map(|(n, t)| (n.as_str(), t.as_str())), there));
        book.unsaved |= counted;
        if self.saved.elapsed() >= LOOK { self.saved = Instant::now(); book.save(&self.dir); }
        self.look = self.saved + LOOK; // so a forced end takes a minute at most
    }

    /// Days older than 30 days also go when nobody measures any more, and calendars that no widget has shown for a week.
    fn tidy_up(&mut self) {
        let Some(used) = &self.used else { return };
        let mut left = SHELF.tidy(&self.dir, used, SystemTime::now());
        if !self.on.load(SeqCst) && self.dir.join(FILE).exists() {
            let mut book = lock(self.book);
            let pruned = book.open(&self.dir).map(|l| l.prune(self.pc.now().local, true));
            book.unsaved |= pruned == Ok(true);
            book.save(&self.dir);
            left |= book.log.as_ref().is_none_or(|l| !l.is_empty());
            book.close();
        }
        self.tidy = left.then(|| Instant::now() + TIDY);
    }
}

// ---------- Currencies ----------
fn money(dir: &Path) -> Option<Money> {
    let (now, before) = (convert::load(dir)?, convert::load_before(dir));
    let (before, old) = before.map_or_else(Default::default, |r| (Some(r.date), r.rates));
    Some(Money { date: now.date, rates: now.rates, before, old })
}

// ---------- Up Next: calendars from the internet. Their addresses are secrets: in no log, no error and no name of a file ----------
const NO_ADDRESS: &str = "That is not an address of a calendar.";
const NO_CALENDAR: &str = "This address does not lead to a calendar.";
const TOO_BIG: &str = "This calendar is too big.";
const AWAY: &str = "The calendar did not answer. Check your internet connection.";
const CALENDARS: &str = "calendars";
const MOST: usize = 5 << 20;
/// For everything together, with all the places an address leads to.
const LIMIT: Duration = Duration::from_secs(15);
const MOVES: usize = 5;
/// Seconds an answer is good for.
const FRESH: i64 = 15 * 60;
/// Copies that no widget uses stay this long, those in use are marked anew after the second.
const UNUSED: Duration = Duration::from_secs(7 * 24 * 3600);
const MARK: Duration = Duration::from_secs(24 * 3600);

/// The https address meant by an https or webcal address, if it leads out of this house. Also asked for every place it leads on to.
fn address(text: &str) -> Option<Url> {
    let text = text.trim();
    if text.len() > 2048 || text.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') { return None; }
    let (scheme, rest) = text.split_once("://")?;
    if !["https", "webcal"].iter().any(|s| scheme.eq_ignore_ascii_case(s)) || rest.starts_with('/') { return None; }
    if rest.split(['/', '?', '#']).next()?.contains('@') { return None; }
    let mut url = Url::parse(&format!("https://{rest}")).ok()?;
    // Numbers in any spelling ("0x7f.1", "2130706433") are an IP address by now, and no domain.
    if !url.username().is_empty() || url.password().is_some() || !outside(url.domain()?) { return None; }
    url.set_fragment(None);
    Some(url)
}
/// Where an answer leads. A whole address has to be as good as a typed one, a path stays on its server.
fn onward(from: &Url, to: &str) -> Option<Url> {
    let to = to.trim();
    if to.chars().any(|c| c.is_control() || c.is_whitespace() || c == '\\') { return None; }
    if to.split(['/', '?', '#']).next()?.contains(':') { address(to) } else { from.join(to).ok().and_then(|u| address(u.as_str())) }
}
/// A name for the whole world and not only for this network.
fn outside(host: &str) -> bool {
    const HERE: [&str; 14] = ["localhost", "localdomain", "local", "lan", "home", "internal", "intranet", "private", "corp", "arpa", "test", "invalid", "example", "onion"];
    let host = host.strip_suffix('.').unwrap_or(host);
    host.split('.').count() > 1 && host.split('.').all(|p| !p.is_empty()) && host.rsplit('.').next().is_some_and(|last| !HERE.contains(&last) && last.parse::<u32>().is_err())
}
/// What a name may lead to: no machine in this PC or network.
fn public(ip: IpAddr) -> bool {
    fn four(ip: Ipv4Addr) -> bool {
        let [a, b, c, _] = ip.octets();
        !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_documentation() || matches!((a, b, c), (0 | 224.., _, _) | (100, 64..=127, _) | (192, 0, 0) | (198, 18 | 19, _)))
    }
    fn six(ip: Ipv6Addr) -> bool {
        let s = ip.segments();
        let inner = |hi: u16, lo: u16| four(Ipv4Addr::from((u32::from(hi) << 16) | u32::from(lo)));
        match s {
            [0, 0, 0, 0, 0, 0xffff, hi, lo] | [0x64, 0xff9b, 0, 0, 0, 0, hi, lo] | [0x2002, hi, lo, ..] => inner(hi, lo),
            [0x2001, 0..=0x1ff | 0xdb8, ..] => false,
            _ => s[0] & 0xe000 == 0x2000,
        }
    }
    match ip { IpAddr::V4(ip) => four(ip), IpAddr::V6(ip) => six(ip) }
}
/// The name of the copy. The address cannot be read from it.
fn key(url: &Url) -> String {
    let mut h = DefaultHasher::new();
    url.as_str().hash(&mut h);
    format!("{:016x}", h.finish())
}
/// The copies of all addresses in the options of a widget, under whatever name it keeps them.
fn addresses(opt: &Value, found: &mut HashSet<String>) {
    match opt {
        Value::String(s) => found.extend(address(s).map(|u| key(&u))),
        Value::Array(all) => all.iter().for_each(|v| addresses(v, found)),
        Value::Object(all) => all.values().for_each(|v| addresses(v, found)),
        _ => {}
    }
}

#[derive(Debug, PartialEq)]
enum Fail { Away, Not(&'static str) }
/// `ask`: one address, without going where it leads.
fn fetch(mut url: Url, ask: &dyn Fn(&str, Duration) -> Option<Page>) -> Result<String, Fail> {
    let until = Instant::now() + LIMIT;
    for _ in 0..=MOVES {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() { return Err(Fail::Away); }
        match ask(url.as_str(), left).ok_or(Fail::Away)? {
            Page::Body(b) => return calendar(&b),
            Page::Moved(to) => url = onward(&url, &to).ok_or(Fail::Not(NO_CALENDAR))?,
            Page::Status(408 | 425 | 429 | 500..) => return Err(Fail::Away),
            Page::Status(_) => return Err(Fail::Not(NO_CALENDAR)),
            Page::TooBig => return Err(Fail::Not(TOO_BIG)),
            Page::Barred => return Err(Fail::Not(NO_ADDRESS)),
        }
    }
    Err(Fail::Not(NO_CALENDAR))
}
fn calendar(bytes: &[u8]) -> Result<String, Fail> {
    if bytes.len() > MOST { return Err(Fail::Not(TOO_BIG)); }
    let text = String::from_utf8_lossy(bytes);
    let text = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let begins = text.get(..15).is_some_and(|t| t.eq_ignore_ascii_case("BEGIN:VCALENDAR"));
    if begins { Ok(text.into()) } else { Err(Fail::Not(NO_CALENDAR)) }
}

type Slot = Arc<Mutex<Option<Ics>>>;
/// The calendars in memory, by `key`.
struct Shelf(Mutex<BTreeMap<String, Slot>>);
static SHELF: Shelf = Shelf(Mutex::new(BTreeMap::new()));
impl Shelf {
    fn get(&self, dir: &Path, source: &str, now: impl Fn() -> i64, ask: &dyn Fn(&str, Duration) -> Option<Page>) -> Result<Ics, String> {
        let url = address(source).ok_or(NO_ADDRESS)?;
        let key = key(&url);
        let slot = lock(&self.0).entry(key.clone()).or_default().clone();
        // Held while it loads: a second widget with the same address waits, and gets the same.
        let mut kept = lock(&slot);
        let (dir, start) = (dir.join(CALENDARS), now());
        let file = dir.join(format!("{key}.json"));
        if kept.is_none() { *kept = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice::<Ics>(&b).ok()).filter(|i| calendar(i.text.as_bytes()).is_ok()); }
        if let Some(good) = kept.as_ref().filter(|k| (0..FRESH).contains(&start.saturating_sub(k.at))) { return Ok(good.clone()); }
        match fetch(url, ask) {
            Ok(text) => {
                let new = Ics { text, at: now() };
                let written = std::fs::create_dir_all(&dir).and_then(|()| write(&file, &serde_json::to_vec(&new)?));
                if let Err(e) = written { log(&format!("a calendar was not kept: {e}")); }
                *kept = Some(new.clone());
                Ok(new)
            }
            Err(Fail::Away) => kept.clone().ok_or_else(|| AWAY.into()),
            Err(Fail::Not(why)) => Err(why.into()),
        }
    }

    /// The time of a file says when a widget last used it. True when any are left.
    fn tidy(&self, dir: &Path, used: &HashSet<String>, now: SystemTime) -> bool {
        lock(&self.0).retain(|k, _| used.contains(k));
        let mut left = false;
        for file in std::fs::read_dir(dir.join(CALENDARS)).into_iter().flatten().flatten().map(|e| e.path()) {
            let mine = file.extension().is_some_and(|x| x == "json") && file.file_stem().and_then(|s| s.to_str()).is_some_and(|s| used.contains(s));
            let time = std::fs::metadata(&file).and_then(|m| m.modified());
            // From the future: the clock was wrong.
            let age = time.ok().and_then(|t| now.duration_since(t).ok());
            if !mine && age.is_some_and(|a| a > UNUSED) && std::fs::remove_file(&file).is_ok() { continue; }
            if age.is_none_or(|a| mine && a > MARK) { let _ = std::fs::File::options().write(true).open(&file).and_then(|f| f.set_modified(now)); }
            left = true;
        }
        left
    }
}

// ---------- commands ----------
/// As of the last look, a minute ago at most. In a safe run too: there it only reads.
#[tauri::command]
pub async fn widget_screen_time(app: AppHandle) -> Result<ScreenTime, String> {
    run(move || {
        let st = app.state::<AppState>();
        if st.safe {
            let read = std::fs::read(st.dir.join(FILE)).ok().and_then(|b| serde_json::from_slice::<Log>(&b).ok());
            return Ok(read.unwrap_or_default().clean().answer(local()));
        }
        Ok(lock(&BOOK).open(&st.dir)?.answer(local()))
    })
    .await
}
#[tauri::command]
pub async fn widget_rates(app: AppHandle) -> Result<Option<Money>, String> {
    run(move || {
        let st = app.state::<AppState>();
        let known = money(&st.dir);
        // Otherwise background.rs renews them, twice a day.
        if known.is_some() || !started(&app) { return Ok(known); }
        st.engine.refresh_rates();
        Ok(money(&st.dir))
    })
    .await
}
#[tauri::command]
pub async fn widget_calendar(app: AppHandle, source: String) -> Result<Ics, String> {
    run(move || SHELF.get(&app.state::<AppState>().dir, &source, || unix(SystemTime::now()), &|url, left| page(url, MOST as u64, left, public))).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{cell::{Cell, RefCell}, rc::Rc};

    struct Temp(PathBuf);
    impl Temp {
        fn new(name: &str) -> Temp {
            let dir = std::env::temp_dir().join(format!("mac_into_pc-more-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
        fn files(&self, sub: &str) -> Vec<String> {
            let mut all: Vec<String> = std::fs::read_dir(self.0.join(sub)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
            all.sort();
            all
        }
    }
    impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn window(name: &str, title: &str, exe: &str, target: &str) -> WindowInfo {
        WindowInfo { hwnd: 1, title: title.into(), exe: exe.into(), aumid: String::new(), app_name: name.into(), target: target.into(), minimized: false, maximized: false, focused: true }
    }
    fn item(kind: &str, opt: Value) -> Item { Item { id: "w1".into(), kind: kind.into(), size: "m".into(), place: "desk".into(), x: 0, y: 0, opt } }

    /// 23 December 2026, 10:00.
    const TEN: i64 = 1_798_020_000;
    struct Fake { items: RefCell<Option<Vec<Item>>>, front: RefCell<App>, there: Cell<bool>, now: Cell<Now>, asked: Cell<u32> }
    impl World for Rc<Fake> {
        fn widgets(&self) -> Option<Vec<Item>> { self.items.borrow().clone() }
        fn front(&self) -> App { self.asked.set(self.asked.get() + 1); self.front.borrow().clone() }
        fn there(&self) -> bool { self.asked.set(self.asked.get() + 1); self.there.get() }
        fn now(&self) -> Now { self.now.get() }
    }
    impl Fake {
        fn new(items: Option<Vec<Item>>) -> Rc<Fake> {
            Rc::new(Fake { items: RefCell::new(items), front: RefCell::default(), there: Cell::new(true), now: Cell::new(Now { steady: 5000, local: TEN }), asked: Cell::new(0) })
        }
        fn pass(&self, seconds: u64) { let n = self.now.get(); self.now.set(Now { steady: n.steady + seconds, local: n.local + seconds as i64 }); }
    }
    fn keeper(pc: &Rc<Fake>, dir: &Path) -> Keeper<Rc<Fake>> {
        Keeper::new(pc.clone(), dir.into(), Box::leak(Box::new(AtomicBool::new(false))), Box::leak(Box::new(Mutex::new(Book { log: None, unsaved: false }))))
    }
    fn app(name: &str) -> App { Some((name.into(), format!("C:\\Apps\\{name}.exe"))) }
    fn changed(items: &[Item]) -> Option<News> { Some(News::Widgets(json!({ "items": items, "reminders": [], "others": [] }).to_string())) }
    fn stored(dir: &Path) -> ScreenTime { Book { log: None, unsaved: false }.open(dir).unwrap().answer(TEN + 3600) }

    #[test]
    fn the_test_clock() { assert_eq!(usage::seconds((2026, 12, 23), (10, 0, 0)), TEN); assert!((local() - unix(SystemTime::now())).abs() <= 15 * 3600); }

    /// No widget: no question to the PC, no clock, no file. With one: at most a minute between two looks. Without it again: silence.
    #[test]
    fn measured_only_while_a_widget_shows_it() {
        let dir = Temp::new("only");
        let pc = Fake::new(Some(vec![item("clock", json!({}))]));
        let mut k = keeper(&pc, &dir.0);
        k.turn(None);
        for _ in 0..5 { pc.pass(30); k.turn(Some(News::Front(app("Word")))); }
        assert_eq!((k.rest(), pc.asked.get(), k.on.load(SeqCst), dir.files("").len()), (None, 0, false, 0));

        *pc.front.borrow_mut() = app("Word");
        k.turn(changed(&[item("screen", json!({}))]));
        assert!(k.on.load(SeqCst) && k.rest().is_some_and(|r| r <= LOOK && r > LOOK / 2));
        pc.pass(40);
        k.turn(Some(News::Front(app("Chrome")))); // 40 s of Word
        let asked = pc.asked.get();
        k.turn(Some(News::Front(app("Chrome")))); // only its title changed
        assert_eq!((pc.asked.get(), dir.files("").len()), (asked, 0), "not a minute yet, so nothing is written");
        pc.pass(50);
        (k.look, k.saved) = (Instant::now(), Instant::now() - LOOK);
        k.turn(None); // 50 s of Chrome
        assert_eq!((stored(&dir.0).today.seconds, dir.files("")), (90, vec!["usage.json".to_string()]));
        pc.pass(20);
        k.look = Instant::now();
        k.turn(None);
        assert_eq!(stored(&dir.0).today.seconds, 90, "written once a minute at most");
        k.saved = Instant::now() - LOOK + Duration::from_secs(5);
        k.turn(Some(News::Front(app("Word"))));
        assert!(k.rest().is_some_and(|r| r <= Duration::from_secs(5)), "the next writing is not put off by a change");
        k.turn(Some(News::Front(app("Chrome"))));
        pc.there.set(false);
        pc.pass(60);
        k.look = Instant::now();
        k.turn(None);
        pc.there.set(true);

        k.turn(changed(&[])); // the last one goes: written at once, and out of memory
        let (asked, seen) = (pc.asked.get(), stored(&dir.0));
        assert_eq!((seen.today.seconds, seen.today.apps[0].name.as_str(), seen.today.apps[1].name.as_str()), (110, "Chrome", "Word"));
        for _ in 0..5 { pc.pass(30); k.turn(Some(News::Front(app("Word")))); k.turn(None); }
        assert!(pc.asked.get() == asked && stored(&dir.0) == seen && lock(k.book).log.is_none());
        assert!(k.rest().is_some_and(|r| r > TIDY / 2), "only the days that grow old");

        pc.pass(3600);
        k.turn(changed(&[item("screen", json!({}))])); // it comes back: the hour between is nobody's
        pc.pass(10);
        k.turn(changed(&[]));
        assert_eq!(stored(&dir.0).week[6].seconds, 120);
        pc.pass(31 * 86_400);
        k.tidy = Some(Instant::now());
        k.turn(None);
        assert_eq!((dir.files("").len(), k.rest()), (0, None), "after 30 days nothing is left, and nothing waits");
    }

    #[test]
    fn a_list_that_cannot_be_read_is_asked_for_again() {
        let dir = Temp::new("again");
        let pc = Fake::new(None);
        let mut k = keeper(&pc, &dir.0);
        k.turn(None);
        assert!(!k.on.load(SeqCst) && k.rest().is_some_and(|r| r <= LOOK));
        *pc.items.borrow_mut() = Some(vec![item("screen", json!({}))]);
        k.turn(None);
        assert!(k.on.load(SeqCst));
        k.turn(Some(News::Widgets("no json".into())));
        assert!(k.on.load(SeqCst));
    }

    #[test]
    fn a_title_never_gets_into_the_file() {
        const SECRET: &str = "Letter to the bank.docx";
        let list = |target: &str| (target == "shell:AppsFolder\\Mail!App").then(|| "Mail".to_string());
        let title = |w: &WindowInfo| app_of(w, list);
        assert_eq!(title(&window("Word", SECRET, "C:\\w.exe", "C:\\w.exe")), ("Word".into(), "C:\\w.exe".into()));
        assert_eq!(title(&window(SECRET, SECRET, "", "")), (String::new(), String::new()), "Windows does not tell the file: vt_win gives the title as the name");
        assert_eq!(title(&window(SECRET, SECRET, "", "shell:AppsFolder\\Mail!App")).0, "Mail");
        assert_eq!(title(&window(SECRET, SECRET, "", "shell:AppsFolder\\Gone!App")).0, "");
        assert_eq!(title(&window("Calculator", "Calculator", "C:\\c.exe", "shell:AppsFolder\\Calc!App")).0, "Calculator");
        assert_eq!(title(&window("Finder", "Taxes", "C:\\mac_into_pc.exe", "C:\\Windows\\explorer.exe")).0, "Finder");

        let dir = Temp::new("title");
        let pc = Fake::new(Some(vec![item("screen", json!({ "words": SECRET }))]));
        let mut k = keeper(&pc, &dir.0);
        k.turn(None);
        for w in [window(SECRET, SECRET, "", ""), window("Word", SECRET, "C:\\w.exe", "C:\\w.exe"), window(SECRET, SECRET, "", "shell:AppsFolder\\Gone!App"), window("Finder", SECRET, "C:\\v.exe", "e")] {
            k.turn(Some(News::Front(Some(app_of(&w, list)))));
            pc.pass(30);
        }
        k.turn(changed(&[]));
        let text = std::fs::read_to_string(dir.0.join(FILE)).unwrap();
        assert!(!text.contains("Letter") && !text.contains("bank") && text.contains("Word") && text.contains("Finder"), "{text}");
        let names: Vec<(String, u32)> = stored(&dir.0).today.apps.into_iter().map(|u| (u.name, u.seconds)).collect();
        assert_eq!(names, [("Finder".into(), 30), ("Word".into(), 30), ("Other".into(), 60)]);
    }

    #[test]
    fn a_damaged_file_is_kept_beside() {
        for bad in [&b"{ \"days\": {"[..], b"", b"[1,2]", b"\xff\xfe\x00"] {
            let dir = Temp::new("bad");
            std::fs::write(dir.0.join(FILE), bad).unwrap();
            let mut book = Book { log: None, unsaved: false };
            assert_eq!(book.open(&dir.0).unwrap().answer(TEN).since, None);
            assert_eq!((dir.files(""), std::fs::read(dir.0.join("usage.json.bad")).unwrap()), (vec!["usage.json.bad".to_string()], bad.to_vec()));
            let l = book.open(&dir.0).unwrap();
            for t in [0, 60, 120] { l.feed(Now { steady: 100 + t, local: TEN + t as i64 }, Some(("Word", "w")), true); }
            book.unsaved = true;
            book.save(&dir.0);
            assert_eq!((stored(&dir.0).today.seconds, dir.files("").len()), (120, 2), "no temp file stays");
        }
        // One that cannot be read just now is not written over.
        let dir = Temp::new("locked");
        std::fs::create_dir(dir.0.join(FILE)).unwrap();
        let mut book = Book { log: None, unsaved: true };
        assert_eq!(book.open(&dir.0).map(|_| ()), Err(UNREAD.to_string()));
        book.save(&dir.0);
        assert_eq!(dir.files(""), ["usage.json"]);
    }

    #[test]
    fn somebody_is_there() {
        let none = || None;
        let never = || -> Option<Plays> { panic!("not asked while somebody types") };
        assert!(there(false, Some(119), never, || true) && there(false, None, never, || true));
        assert!(!there(true, Some(0), never, || false), "locked");
        assert!(!there(false, Some(120), none, || false));
        for p in [Plays::Display, Plays::Covered, Plays::Presentation] { assert!(there(false, Some(9000), || Some(p), || false), "{p:?}"); }
        assert!(!there(false, Some(9000), || Some(Plays::Display), || true), "only our own Keep Awake");
        assert!(there(false, Some(9000), || Some(Plays::Covered), || true));
        assert!(is_film("C:\\sea.mp4") && !is_film("") && !is_film("scene:waves") && !is_film("C:\\sea.JPG"));
    }

    // ---------- calendars ----------
    const GOOD: [(&str, &str); 14] = [
        ("https://calendar.google.com/calendar/ical/sam%40example.com/private-0a1b/basic.ics", "https://calendar.google.com/calendar/ical/sam%40example.com/private-0a1b/basic.ics"),
        ("webcal://p01-calendars.icloud.com/published/2/abc", "https://p01-calendars.icloud.com/published/2/abc"),
        ("WebCal://Calendars.Office.com/x/reachcalendar.ics", "https://calendars.office.com/x/reachcalendar.ics"),
        ("HTTPS://a.co/c.ics", "https://a.co/c.ics"),
        ("  https://a.co/c.ics\n", "https://a.co/c.ics"),
        ("https://a.co", "https://a.co/"),
        ("https://a.co:8443/c?key=1&b=2#today", "https://a.co:8443/c?key=1&b=2"),
        ("https://a.co/user@home/c.ics", "https://a.co/user@home/c.ics"),
        ("https://a.co/?u=sam@example.com", "https://a.co/?u=sam@example.com"),
        ("https://b\u{fc}cher.de/c.ics", "https://xn--bcher-kva.de/c.ics"),
        ("https://a.co./c.ics", "https://a.co./c.ics"),
        ("https://local.events/c.ics", "https://local.events/c.ics"),
        ("https://10.example.org/c.ics", "https://10.example.org/c.ics"),
        ("https://a.co/http://localhost/", "https://a.co/http://localhost/"),
    ];
    const BAD: [&str; 52] = [
        "", " ", "a.co/c.ics", "http://a.co/c.ics", "file:///C:/c.ics", "file://server/c.ics", "ftp://a.co/c", "webcals://a.co/c", "javascript:alert(1)", "data:text/calendar,BEGIN:VCALENDAR",
        "https:a.co", "https:/a.co", "https:///a.co/c", "https:\\\\a.co\\c", "https://", "https://a b.co/", "https://a.co/a b", "https://a.co/\na", "https://a.co\\@localhost/", "view-source:https://a.co",
        "https://sam:secret@a.co/c.ics", "https://sam@a.co/c.ics", "webcal://:@a.co/c", "https://@a.co/c", "https://a.co@localhost/", "https:///sam:secret@a.co/",
        "https://localhost/c", "https://LOCALHOST./c", "https://printer/c", "https://x.localhost/c", "https://nas.local/c", "https://nas.lan:5001/c", "https://pc.home/c", "https://pc.home.arpa/c", "https://wiki.corp/c", "https://db.internal/c", "https://%6cocalhost/c",
        "https://127.0.0.1/c", "https://192.168.1.1/c", "https://10.0.0.8:8443/c", "https://169.254.169.254/latest", "https://8.8.8.8/c", "https://127.1/c", "https://2130706433/c", "https://0x7f.0.0.1/c", "https://0177.0.0.1/c", "https://\u{ff11}27.0.0.1/c",
        "https://[::1]/c", "https://[fe80::1]/c", "https://[::ffff:192.168.0.1]/c", "https://[2606:4700::1111]/c", "webcal://https://a.co/c",
    ];

    #[test]
    fn addresses_that_may_be_asked() {
        for (typed, asked) in GOOD { assert_eq!(address(typed).map(String::from).as_deref(), Some(asked), "{typed}"); }
        for typed in BAD { assert_eq!(address(typed), None, "{typed}"); }
        assert_eq!(address(&format!("https://a.co/{}", "a".repeat(2048))), None);
    }

    /// Each bad one as an entry, and as the place a good one leads to: nobody is asked for it.
    #[test]
    fn a_redirect_cannot_get_to_a_bad_address() {
        let dir = Temp::new("moved");
        let shelf = Shelf(Mutex::default());
        // Without a scheme these are paths of the same server.
        let paths = ["", " ", "a.co/c.ics"];
        let mut led = 0;
        for to in BAD.iter().copied().chain(["//localhost/c", "//192.168.1.1/c", "//sam:secret@a.co/c", "\\\\nas.local\\c", "http://a.co:443/"]) {
            let asked = RefCell::new(Vec::new());
            let ask = |url: &str, _: Duration| { asked.borrow_mut().push(url.to_string()); Some(if url == "https://start.co/c" { Page::Moved(to.into()) } else { Page::Body(b"BEGIN:VCALENDAR".to_vec()) }) };
            if BAD.contains(&to) { assert_eq!(shelf.get(&dir.0, to, || TEN, &ask), Err(NO_ADDRESS.into()), "{to}"); assert!(asked.borrow().is_empty()); }
            let end = shelf.get(&dir.0, "https://start.co/c", || TEN, &ask);
            let asked = asked.into_inner();
            if paths.contains(&to) {
                assert!(asked.iter().all(|u| u.starts_with("https://start.co/")), "{asked:?}");
                *lock(&shelf.0) = BTreeMap::new();
                let _ = std::fs::remove_dir_all(dir.0.join(CALENDARS));
            } else {
                assert_eq!((end, asked.len()), (Err(NO_CALENDAR.into()), 1), "{to}: {asked:?}");
                led += 1;
            }
        }
        assert_eq!(led, BAD.len() - paths.len() + 5);
        // A good one is followed, but not in circles.
        let hops = Cell::new(0);
        let ask = |url: &str, _: Duration| { hops.set(hops.get() + 1); Some(if url.ends_with("/end") { Page::Body(b"BEGIN:VCALENDAR".to_vec()) } else { Page::Moved(if url.contains("ring") { "/ring".into() } else { "webcal://b.co/end".into() }) }) };
        assert!(fetch(address("https://a.co/c").unwrap(), &ask).is_ok() && hops.get() == 2);
        assert_eq!(fetch(address("https://a.co/ring").unwrap(), &ask), Err(Fail::Not(NO_CALENDAR)));
        assert_eq!(hops.get(), 2 + 6);
    }

    #[test]
    fn names_that_lead_into_the_house() {
        for ip in ["0.0.0.0", "10.1.2.3", "100.64.0.1", "127.0.0.1", "169.254.169.254", "172.16.0.1", "172.31.9.9", "192.0.0.1", "192.0.2.1", "192.168.0.1", "198.18.0.1", "203.0.113.5", "224.0.0.1", "240.0.0.1", "255.255.255.255",
            "::", "::1", "::ffff:10.0.0.1", "::7f00:1", "fc00::1", "fd12::1", "fe80::1", "fec0::1", "ff02::1", "2001:db8::1", "2001::1", "64:ff9b::c0a8:1", "2002:7f00:1::"] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["8.8.8.8", "100.63.0.1", "100.128.0.1", "172.15.0.1", "172.32.0.1", "192.167.1.1", "198.20.0.1", "223.255.255.254", "2606:4700::1111", "2a00:1450::1", "2001:4860::8888", "::ffff:8.8.8.8", "64:ff9b::808:808"] {
            assert!(public(ip.parse().unwrap()), "{ip}");
        }
    }

    const ICS: &str = "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n";
    const SECRET: &str = "https://a.co/private-0a1b2c/basic.ics";

    #[test]
    fn a_calendar_is_good_for_15_minutes_and_longer_without_a_net() {
        let dir = Temp::new("fresh");
        let (shelf, asked) = (Shelf(Mutex::default()), Cell::new(0));
        let get = |shelf: &Shelf, source: &str, at: i64, page: Option<Page>| {
            let page = RefCell::new(page);
            shelf.get(&dir.0, source, || at, &|_, _| { asked.set(asked.get() + 1); page.borrow_mut().take() })
        };
        let body = |t: &str| Some(Page::Body(t.as_bytes().to_vec()));
        assert_eq!(get(&shelf, SECRET, TEN, None), Err(AWAY.into()));
        assert_eq!(get(&shelf, SECRET, TEN, body(ICS)), Ok(Ics { text: ICS.into(), at: TEN }));
        assert_eq!((get(&shelf, SECRET, TEN + FRESH - 1, None).unwrap().at, asked.get()), (TEN, 2), "not asked again");
        assert_eq!((get(&shelf, "webcal://A.co/private-0a1b2c/basic.ics#x", TEN + 9, None).unwrap().at, asked.get()), (TEN, 2), "the same address");
        let anew = Shelf(Mutex::default()); // the next start
        assert_eq!((get(&anew, SECRET, TEN + 60, None).unwrap().at, asked.get()), (TEN, 2), "from the disk");
        for page in [None, Some(Page::Status(503)), Some(Page::Status(429))] { assert_eq!(get(&anew, SECRET, TEN + FRESH, page), Ok(Ics { text: ICS.into(), at: TEN }), "the last good one"); }
        assert_eq!(get(&anew, SECRET, TEN - 60, None).unwrap().at, TEN, "the clock was set back");
        for page in [Some(Page::Status(404)), body("<html>Sign in</html>")] { assert_eq!(get(&anew, SECRET, TEN + FRESH, page), Err(NO_CALENDAR.into())); }
        assert_eq!(get(&anew, SECRET, TEN + FRESH, body("BEGIN:VCALENDAR\r\nX")).unwrap(), Ics { text: "BEGIN:VCALENDAR\r\nX".into(), at: TEN + FRESH });
        let files = dir.files(CALENDARS);
        assert!(files.len() == 1 && files[0].len() == 21 && !files[0].contains("0a1b2c"), "{files:?}");
        let text = std::fs::read_to_string(dir.0.join(CALENDARS).join(&files[0])).unwrap();
        assert!(!text.contains("a.co") && !text.contains("0a1b2c"));
        std::fs::write(dir.0.join(CALENDARS).join(&files[0]), "{").unwrap();
        assert_eq!(get(&Shelf(Mutex::default()), SECRET, TEN, None), Err(AWAY.into()), "a damaged copy is none");
    }

    #[test]
    fn what_counts_as_a_calendar() {
        for good in ["BEGIN:VCALENDAR", "\u{feff}BEGIN:VCALENDAR\r\n", " \r\n\t\u{feff} begin:vcalendar\n"] { assert!(calendar(good.as_bytes()).is_ok(), "{good:?}"); }
        for bad in ["", "BEGIN", "BEGIN:VCARD\nBEGIN:VCALENDAR", "<html>BEGIN:VCALENDAR", "\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}\u{e9}"] { assert_eq!(calendar(bad.as_bytes()), Err(Fail::Not(NO_CALENDAR)), "{bad:?}"); }
        let big = |n: usize| { let mut b = ICS.as_bytes().to_vec(); b.resize(n, b' '); b };
        assert!(calendar(&big(MOST)).is_ok());
        assert_eq!(calendar(&big(MOST + 1)), Err(Fail::Not(TOO_BIG)));
        let url = || address(SECRET).unwrap();
        assert_eq!(fetch(url(), &|_, left| { assert!(left <= LIMIT && left > LIMIT / 2); Some(Page::TooBig) }), Err(Fail::Not(TOO_BIG)));
        assert_eq!(fetch(url(), &|_, _| Some(Page::Barred)), Err(Fail::Not(NO_ADDRESS)));
        for text in [NO_ADDRESS, NO_CALENDAR, TOO_BIG, AWAY] { assert!(!text.contains("a.co")); }
    }

    #[test]
    fn two_widgets_with_one_address_load_it_once() {
        let dir = Temp::new("once");
        let (shelf, asked) = (Shelf(Mutex::default()), std::sync::atomic::AtomicU32::new(0));
        let ask = |_: &str, _: Duration| { asked.fetch_add(1, SeqCst); std::thread::sleep(Duration::from_millis(50)); Some(Page::Body(ICS.into())) };
        std::thread::scope(|s| for _ in 0..4 { s.spawn(|| assert!(shelf.get(&dir.0, SECRET, || TEN, &ask).is_ok())); });
        assert_eq!(asked.load(SeqCst), 1);
    }

    #[test]
    fn copies_nobody_uses_go_after_a_week() {
        let dir = Temp::new("week");
        let shelf = Shelf(Mutex::default());
        let urls = ["https://a.co/1", "https://a.co/2"];
        for u in urls { shelf.get(&dir.0, u, || TEN, &|_, _| Some(Page::Body(ICS.into()))).unwrap(); }
        let mut used = HashSet::new();
        addresses(&json!({ "source": "webcal://a.co/1", "name": "Work", "more": [{ "x": 1 }] }), &mut used);
        assert_eq!(used, HashSet::from([key(&address(urls[0]).unwrap())]));
        let start = SystemTime::now();
        let day = |n: u64| start + Duration::from_secs(n * 24 * 3600);
        assert!(shelf.tidy(&dir.0, &used, day(6)) && dir.files(CALENDARS).len() == 2);
        assert_eq!(lock(&shelf.0).len(), 1, "out of memory at once");
        assert!(shelf.tidy(&dir.0, &used, day(8)) && dir.files(CALENDARS) == [format!("{}.json", used.iter().next().unwrap())]);
        used.clear();
        assert!(shelf.tidy(&dir.0, &used, day(14)), "in use until the eighth day");
        assert!(!shelf.tidy(&dir.0, &used, day(16)) && dir.files(CALENDARS).is_empty());
        // The keeper does it with the list of widgets.
        shelf.get(&dir.0, urls[0], || TEN, &|_, _| Some(Page::Body(ICS.into()))).unwrap();
        let mut k = keeper(&Fake::new(Some(vec![item("events", json!({ "source": urls[0] }))])), &dir.0);
        k.turn(None);
        assert!(k.rest().is_some_and(|r| r > TIDY / 2) && k.used.as_ref().is_some_and(|u| u.len() == 1));
    }

    #[test]
    fn rates_with_and_without_the_day_before() {
        let dir = Temp::new("rates");
        assert_eq!(money(&dir.0), None);
        let day = |date: &str, usd: f64| convert::Rates { date: date.into(), rates: BTreeMap::from([("USD".to_string(), usd)]) };
        convert::save(&dir.0, &day("2026-12-22", 1.25));
        assert_eq!(serde_json::to_value(money(&dir.0)).unwrap(), json!({ "date": "2026-12-22", "rates": { "USD": 1.25 }, "before": null, "old": {} }));
        convert::save(&dir.0, &day("2026-12-23", 1.5));
        assert_eq!(serde_json::to_value(money(&dir.0)).unwrap(), json!({ "date": "2026-12-23", "rates": { "USD": 1.5 }, "before": "2026-12-22", "old": { "USD": 1.25 } }));
        assert_eq!(dir.files(""), ["rates-before.json", "rates.json"]);
    }
}
