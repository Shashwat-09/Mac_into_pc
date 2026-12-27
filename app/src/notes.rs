//! Notifications of all apps: read from Windows, listed by app, and shown as banners at the top right.
//! What they say is private: it goes to our own pages and nowhere else, never into the log or a file.
use crate::{background::guard, commands::run, settings::Banners, state::{self, lock, AppState}, windows_ui};
use serde::Serialize;
use std::{
    collections::{HashMap, HashSet},
    sync::{atomic::{AtomicBool, Ordering::SeqCst}, mpsc::{channel, Sender}, Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};
use windows::core::HSTRING;
use windows::ApplicationModel::AppInfo;
use windows::Foundation::Size;
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::UI::Notifications::{
    Management::{UserNotificationListener, UserNotificationListenerAccessStatus as Access}, NotificationKinds, ToastNotificationManager, ToastNotificationMode, UserNotification,
};

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Note { pub id: u32, pub app: String, pub app_id: String, pub title: String, pub body: String, /** ms since 1970 */ pub time: i64 }
/// `access`: "allowed", "denied" or "ask".
#[derive(Debug, Clone, Serialize, PartialEq, Default)]
pub struct Notes { pub access: String, pub items: Vec<Note> }

/// The Changed event of Windows needs a package, so we ask. That is dear: Windows reads every note of the list anew each time.
const EVERY: Duration = Duration::from_secs(1);
/// So we ask when its counter has changed, which we look at this often,
const BEAT: Duration = Duration::from_millis(500);
/// and now and then anyway.
const ANYWAY: Duration = Duration::from_secs(15);
const NO_ACCESS: Duration = Duration::from_secs(30);
/// Windows may still list what was just removed.
const GONE: Duration = Duration::from_secs(10);
/// Older than this it is not news, however late we hear of it.
const NEWS_MS: i64 = 30_000;
/// As long as the banner needs to come in.
const COMES_IN: Duration = Duration::from_millis(250);

// ---------- the list ----------
#[derive(Default)]
struct Book {
    now: Notes,
    /// None until the first look: what was there before is not news.
    seen: Option<HashSet<u32>>,
    gone: HashMap<u32, Instant>,
}

impl Book {
    /// What Windows lists now. Returns whether anything changed, and what is new, newest first.
    fn take(&mut self, mut items: Vec<Note>, clock: i64, now: Instant) -> (bool, Vec<Note>) {
        self.gone.retain(|_, at| now.duration_since(*at) < GONE);
        items.retain(|n| !self.gone.contains_key(&n.id));
        items.sort_by_key(|n| std::cmp::Reverse((n.time, n.id)));
        let fresh = match &self.seen {
            Some(seen) => items.iter().filter(|n| !seen.contains(&n.id) && clock - n.time < NEWS_MS).cloned().collect(),
            None => Vec::new(),
        };
        self.seen.get_or_insert_default().extend(items.iter().map(|n| n.id));
        let next = Notes { access: "allowed".into(), items };
        let changed = next != self.now;
        self.now = next;
        (changed, fresh)
    }
    fn no_access(&mut self, access: &str) -> bool {
        let next = Notes { access: access.into(), items: Vec::new() };
        let changed = next != self.now;
        *self = Book { now: next, ..Book::default() };
        changed
    }
    fn drop_ids(&mut self, ids: &[u32], now: Instant) {
        self.gone.extend(ids.iter().map(|i| (*i, now)));
        self.now.items.retain(|n| !ids.contains(&n.id));
    }
    /// The notes of one app, or all.
    fn ids(&self, app_id: Option<&str>) -> Vec<u32> { self.now.items.iter().filter(|n| app_id.is_none_or(|a| a == n.app_id)).map(|n| n.id).collect() }
}

/// How many one app has. `app_id`: for its icon.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Count { pub app: String, pub app_id: String, pub count: usize }
/// How many each app has, the app with the newest first.
fn count(items: &[Note]) -> Vec<Count> {
    let mut list: Vec<Count> = Vec::new();
    for n in items {
        match list.iter_mut().find(|l| l.app_id == n.app_id) { Some(l) => l.count += 1, None => list.push(Count { app: n.app.clone(), app_id: n.app_id.clone(), count: 1 }) }
    }
    list
}
/// For the lock screen, where nobody has signed in yet: names and numbers, never a word of them. Asks nothing of Windows.
pub fn counts() -> Vec<Count> { book(|b| count(&b.now.items)) }

static BOOK: Mutex<Option<Book>> = Mutex::new(None);
fn book<T>(f: impl FnOnce(&mut Book) -> T) -> T { f(lock(&BOOK).get_or_insert_default()) }

/// First line of text, and the rest.
fn words(lines: Vec<String>) -> (String, String) {
    let mut lines = lines.into_iter().map(|l| l.trim().to_string()).filter(|l| !l.is_empty());
    let title = lines.next().unwrap_or_else(|| "New Notification".into());
    (title, lines.collect::<Vec<_>>().join("\n"))
}
/// Windows counts tenths of a microsecond since 1601.
fn unix_ms(ticks: i64) -> i64 { ticks / 10_000 - 11_644_473_600_000 }
fn clock() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64) }

fn access() -> &'static str {
    match UserNotificationListener::Current().and_then(|l| l.GetAccessStatus()) {
        Ok(Access::Allowed) => "allowed",
        Ok(Access::Denied) => "denied",
        _ => "ask",
    }
}

/// Where the logos come from. Kept for apps whose last note is gone, too: a banner may still show it.
static APPS: Mutex<Option<HashMap<String, AppInfo>>> = Mutex::new(None);
static LOGOS: Mutex<Option<HashMap<String, Arc<Vec<u8>>>>> = Mutex::new(None);

fn note(n: &UserNotification, id: u32, time: i64) -> Note {
    let info = n.AppInfo().ok();
    let app_id = info.as_ref().and_then(|i| i.AppUserModelId().ok()).map(|s| s.to_string()).unwrap_or_default();
    let app = info.as_ref().and_then(|i| i.DisplayInfo().ok()?.DisplayName().ok()).map(|s| s.to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "App".into());
    let lines = || {
        let texts = n.Notification()?.Visual()?.GetBinding(&HSTRING::from("ToastGeneric"))?.GetTextElements()?;
        windows::core::Result::Ok(texts.into_iter().filter_map(|t| t.Text().ok()).map(|t| t.to_string()).collect())
    };
    let (title, body) = words(lines().unwrap_or_default());
    if let Some(i) = info.filter(|_| !app_id.is_empty()) { lock(&APPS).get_or_insert_default().insert(app_id.clone(), i); }
    Note { id, app, app_id, title, body, time }
}

/// Only what is not known yet is read in full.
fn read(known: &[Note]) -> windows::core::Result<Vec<Note>> {
    let all = UserNotificationListener::Current()?.GetNotificationsAsync(NotificationKinds::Toast)?.join()?;
    Ok(all.into_iter().filter_map(|n| {
        let (id, time) = (n.Id().ok()?, unix_ms(n.CreationTime().ok()?.UniversalTime));
        Some(known.iter().find(|k| k.id == id && k.time == time).cloned().unwrap_or_else(|| note(&n, id, time)))
    }).collect())
}

fn tell(app: &AppHandle) { let _ = app.emit("notes-changed", book(|b| b.now.clone())); }

/// One look at a time, by the thread or by a page. True while we may read them.
fn look(app: &AppHandle) -> bool {
    static ONE: Mutex<()> = Mutex::new(());
    let _one = lock(&ONE);
    let access = access();
    if access != "allowed" {
        if book(|b| b.no_access(access)) { tell(app); }
        return false;
    }
    let known = book(|b| b.now.items.clone());
    let Ok(items) = read(&known) else { return true }; // the list stays as it is, the next look tries again
    let (changed, fresh) = book(|b| b.take(items, clock(), Instant::now()));
    if changed {
        tell(app);
        close_stale_banner(app);
    }
    if let Some(newest) = fresh.first() { banner(app, newest, fresh.len() - 1); }
    true
}

/// Windows keeps the notes in a database. The index beside it begins with counters that every change moves. This says that
/// something changed, and nothing about the notes. None when Windows keeps them in another way.
fn stamp() -> Option<[u8; 48]> {
    use std::io::Read;
    let file = std::path::Path::new(&std::env::var_os("LOCALAPPDATA")?).join(r"Microsoft\Windows\Notifications\wpndatabase.db-shm");
    let mut head = [0; 48];
    std::fs::File::open(file).ok()?.read_exact(&mut head).ok()?;
    Some(head).filter(|h| h.iter().any(|b| *b != 0))
}

/// When to ask for the list.
#[derive(Default)]
struct Due { last: Option<[u8; 48]>, again: bool, asked: Option<Instant> }
impl Due {
    fn now(&mut self, stamp: Option<[u8; 48]>, now: Instant) -> bool {
        let changed = stamp != self.last;
        self.last = stamp;
        let since = self.asked.map(|t| now.duration_since(t));
        // Once more after a change: the list may be a moment behind.
        let due = changed || std::mem::take(&mut self.again) || since.is_none_or(|s| s >= if stamp.is_none() { EVERY } else { ANYWAY });
        self.again |= changed;
        if due { self.asked = Some(now); }
        due
    }
}

static WAKE: Mutex<Option<Sender<()>>> = Mutex::new(None);
fn wake() { if let Some(tx) = lock(&WAKE).as_ref() { let _ = tx.send(()); } }
static STOPPED: AtomicBool = AtomicBool::new(false);

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    *lock(&WAKE) = Some(tx);
    let app2 = app.clone();
    let thread = std::thread::Builder::new().name("mac_into_pc notes".into()).spawn(move || {
        let (mut due, mut woken) = (Due::default(), false);
        while !STOPPED.load(SeqCst) {
            let ask = due.now(stamp(), Instant::now()) || woken;
            let allowed = !ask || guard(|| look(&app2)).unwrap_or(true);
            woken = rx.recv_timeout(if allowed { BEAT } else { NO_ACCESS }).is_ok();
        }
    });
    if let Err(e) = thread { state::log(&format!("no thread for the notifications: {e}")); }
    if !app.state::<AppState>().safe { theirs::start(app); }
}

/// Before Mac_into_pc ends: Windows' own banners are where they belong again.
pub fn stop() {
    STOPPED.store(true, SeqCst);
    theirs::stop();
}

/// Windows' banner window back on the screen if a Mac_into_pc that is gone left it outside. Needs no app: for the watchdog and every start.
pub fn rescue() { theirs::rescue(); }

/// PNG. Only for apps that sent something: the name comes from a page.
pub fn icon(app_id: &str) -> Option<Vec<u8>> {
    if let Some(png) = lock(&LOGOS).as_ref().and_then(|l| l.get(app_id)) { return Some(png.to_vec()); }
    let info = lock(&APPS).as_ref()?.get(app_id)?.clone();
    let png = logo(&info).ok().and_then(as_png).or_else(|| vt_files::picture_png(&format!("shell:AppsFolder\\{app_id}"), 128, false))?;
    lock(&LOGOS).get_or_insert_default().insert(app_id.into(), Arc::new(png.clone()));
    Some(png)
}
fn logo(info: &AppInfo) -> windows::core::Result<Vec<u8>> {
    let stream = info.DisplayInfo()?.GetLogo(Size { Width: 128.0, Height: 128.0 })?.OpenReadAsync()?.join()?;
    let size = stream.Size()?.min(4 << 20) as u32;
    let read = stream.ReadAsync(&Buffer::Create(size)?, size, InputStreamOptions::None)?.join()?;
    let mut bytes = vec![0; read.Length()? as usize];
    let reader = DataReader::FromBuffer(&read)?;
    reader.ReadBytes(&mut bytes)?;
    Ok(bytes)
}
fn as_png(bytes: Vec<u8>) -> Option<Vec<u8>> {
    if bytes.starts_with(b"\x89PNG") { return Some(bytes); }
    let mut out = std::io::Cursor::new(Vec::new());
    image::load_from_memory(&bytes).ok()?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

// ---------- our banner ----------
/// The note in the banner, and how many came with it.
static SHOWN: Mutex<Option<(Note, usize)>> = Mutex::new(None);

/// A game, a film, a talk, Do Not Disturb or our lock screen: nothing of ours comes up. In the list the messages still arrive.
pub fn quiet() -> bool {
    if crate::saver::covers() || crate::dnd::on() == Some(true) { return true; }
    use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME, QUNS_RUNNING_D3D_FULL_SCREEN};
    let busy = unsafe { SHQueryUserNotificationState() }.is_ok_and(|s| [QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME, QUNS_RUNNING_D3D_FULL_SCREEN].contains(&s));
    // A Windows that does not say whether Do Not Disturb is on says at least this.
    let focus = || crate::dnd::on().is_none() && ToastNotificationManager::GetDefault().and_then(|m| m.NotificationMode()).is_ok_and(|m| m != ToastNotificationMode::Unrestricted);
    busy || vt_win::fullscreen_in_front() || focus()
}

fn payload(mut opening: serde_json::Value, shown: Option<&(Note, usize)>) -> Option<serde_json::Value> {
    let (note, more) = shown?;
    if opening["view"].is_null() { return None; }
    opening["note"] = serde_json::json!(note);
    opening["more"] = serde_json::json!(more);
    Some(opening)
}

fn banner(app: &AppHandle, newest: &Note, more: usize) {
    let st = app.state::<AppState>();
    if st.safe || STOPPED.load(SeqCst) || lock(&st.settings).banners != Banners::Mac || quiet() { return; }
    theirs::news(true);
    if windows_ui::panel_view(app)["view"] == "notes" { return; } // it is in the open list already
    *lock(&SHOWN) = Some((newest.clone(), more)); // before the page exists: it asks as soon as it does
    for _ in 0..2 {
        match windows_ui::open_banner(app) {
            Ok(opening) => {
                // The lock screen came in this very moment. One that comes later sends the banner away itself.
                if crate::saver::covers() { return windows_ui::hide(app, "banner"); }
                let event = payload(opening, lock(&SHOWN).as_ref());
                if let Some(event) = event { let _ = app.emit("note-banner", event); }
            }
            Err(e) => {
                theirs::news(false); // theirs comes back
                return state::log(&e);
            }
        }
        // The page may just have asked to close the one before. Nobody closes a banner that is still coming in.
        std::thread::sleep(COMES_IN);
        let ours = lock(&SHOWN).as_ref().is_some_and(|(n, _)| n.id == newest.id);
        if !ours || STOPPED.load(SeqCst) || !windows_ui::opening(app, "banner")["view"].is_null() { return; }
    }
}

/// Read on the phone or cleared in the list: its banner goes too.
fn close_stale_banner(app: &AppHandle) {
    let shown = lock(&SHOWN).as_ref().map(|(n, _)| n.id);
    let Some(id) = shown.filter(|id| book(|b| b.now.items.iter().all(|i| i.id != *id))) else { return };
    {
        let mut shown = lock(&SHOWN);
        if shown.as_ref().is_none_or(|(n, _)| n.id != id) { return; } // the next one is there already
        *shown = None;
    }
    if !windows_ui::opening(app, "banner")["view"].is_null() { windows_ui::hide(app, "banner"); }
}

// ---------- commands ----------
#[tauri::command]
pub async fn notes(app: AppHandle) -> Result<Notes, String> {
    run(move || {
        // The user may just have allowed it in the settings of Windows.
        if book(|b| b.now.access != "allowed") && look(&app) { wake(); }
        Ok(book(|b| b.now.clone()))
    }).await
}

/// Windows wants to be asked on the thread of the windows; the answer can take as long as the user thinks.
#[tauri::command]
pub async fn notes_ask(app: AppHandle) -> Result<String, String> {
    run(move || {
        let (tx, rx) = channel();
        let _ = app.run_on_main_thread(move || { let _ = tx.send(UserNotificationListener::Current().and_then(|l| l.RequestAccessAsync())); });
        let asked = rx.recv_timeout(Duration::from_secs(10)).ok().and_then(Result::ok).ok_or("Windows did not answer. Try again.")?;
        let _ = asked.join();
        if look(&app) { wake(); }
        Ok(book(|b| b.now.access.clone()))
    }).await
}

fn clear(app: &AppHandle, ids: &[u32]) -> Result<(), String> {
    let listener = UserNotificationListener::Current().map_err(|_| "Windows did not let Mac_into_pc clear this.")?;
    // One that is gone already is no failure.
    for id in ids { let _ = listener.RemoveNotification(*id); }
    book(|b| b.drop_ids(ids, Instant::now()));
    tell(app);
    close_stale_banner(app);
    Ok(())
}

#[tauri::command]
pub async fn note_open(app: AppHandle, id: u32) -> Result<(), String> {
    run(move || {
        let app_id = book(|b| b.now.items.iter().find(|n| n.id == id).map(|n| n.app_id.clone())).ok_or("This notification is no longer there.")?;
        if app_id.is_empty() { return Err("Windows does not say which app sent this.".into()); }
        let target = format!("shell:AppsFolder\\{app_id}");
        // Started again, many apps would open a second window.
        let open = vt_win::list_windows().into_iter().find(|w| w.aumid.eq_ignore_ascii_case(&app_id) || w.target.eq_ignore_ascii_case(&target));
        if !open.is_some_and(|w| vt_win::focus_window(w.hwnd)) { vt_win::launch(&target, None).map_err(|_| "That app could not be opened.")?; }
        clear(&app, &[id])
    }).await
}
#[tauri::command]
pub async fn note_clear(app: AppHandle, id: u32) -> Result<(), String> { run(move || clear(&app, &[id])).await }
/// null: all of them.
#[tauri::command]
pub async fn notes_clear(app: AppHandle, app_id: Option<String>) -> Result<(), String> {
    run(move || {
        let ids = book(|b| b.ids(app_id.as_deref()));
        clear(&app, &ids)
    }).await
}
/// What the banner window shows right now, for a page that starts later.
#[tauri::command]
pub async fn banner_current(app: AppHandle) -> Result<Option<serde_json::Value>, String> {
    let opening = windows_ui::opening(&app, "banner");
    Ok(payload(opening, lock(&SHOWN).as_ref()))
}

// ---------- the banners of Windows ----------
/// Windows shows every banner in one window. It is only ever moved, never hidden or closed, and `stop` puts it back.
mod theirs {
    use super::{access, guard, quiet};
    use crate::{settings::Banners, state::{lock, AppState}, windows_ui};
    use std::{
        cell::Cell,
        sync::{Mutex, OnceLock},
        time::{Duration, Instant},
    };
    use tauri::{AppHandle, Manager};
    use vt_win::Rect;
    use windows::core::{w, PCWSTR, PWSTR};
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
    use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
    use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
    use windows::Win32::UI::WindowsAndMessaging::*;

    const CLASS: &str = "Windows.UI.Core.CoreWindow";
    const HOST: &str = "ShellExperienceHost.exe";
    /// Its note is not in our list by now: nobody but Windows can show it.
    const UNKNOWN: Duration = Duration::from_millis(2500);
    /// It outlasts our banner, so it waits for an answer: a call, an alarm. Never away for longer in one go, whatever else comes in.
    const WAITS: Duration = Duration::from_secs(8);
    const TICK: u32 = 700;
    /// So far to the right of all screens is our place outside.
    const BEYOND: i32 = 100;
    /// It grows step by step and goes home with each, so this is a lot; but when Windows insists on its place, let it be.
    const TRIES: u32 = 200;
    /// So long a move may take to land, and so long we try to bring the window back.
    const LANDS: Duration = Duration::from_secs(1);
    /// A window that has just had the focus is one the user works with.
    const FOCUS: Duration = Duration::from_secs(5);
    /// A tall one may be a panel that is about to take the focus: look twice.
    const LOOK: Duration = Duration::from_millis(400);

    #[derive(Debug, Clone, PartialEq)]
    pub struct Win { pub hwnd: i64, pub pid: u32, pub class: String, pub exe: String, pub rect: Rect, pub visible: bool }

    fn is_host(w: &Win) -> bool { w.class == CLASS && w.exe.rsplit('\\').next().is_some_and(|n| n.eq_ignore_ascii_case(HOST)) }
    /// The banner among the windows of the shell: always 396 wide, in the bottom right corner, and never high. Its title is in the
    /// language of Windows and its styles are those of the panels, so they are no help. The panels are 360 wide or higher.
    fn pick(list: &[Win], m: Rect, work: Rect, k: f64) -> Option<&Win> {
        let css = |v: f64| (v * k).round() as i32;
        let (right, bottom) = (m.x + m.w, m.y + m.h);
        list.iter().filter(|w| is_host(w)).filter(|Win { rect: r, .. }| {
            let (x, y) = (r.x + r.w, r.y + r.h);
            (css(380.0)..=css(412.0)).contains(&r.w) && r.h * 10 <= work.h.min(m.h) * 6
                && x > right - css(40.0) && x <= right + css(40.0) && y > bottom - css(140.0) && y <= bottom + css(20.0)
        }).max_by_key(|w| w.visible)
    }
    /// A window of the shell to the right of all screens that nobody remembers: to the corner of the work area. Windows never puts one
    /// there; the screens may have changed since we did, so any place beyond them counts.
    fn stray(list: &[Win], away: i32, work: Rect) -> Option<Move> {
        let w = list.iter().find(|w| is_host(w) && w.rect.x >= away - BEYOND)?;
        Some(Move { hwnd: w.hwnd, x: work.x + work.w - w.rect.w, y: work.y + work.h - w.rect.h })
    }

    #[derive(Debug, PartialEq)]
    struct Move { hwnd: i64, x: i32, y: i32 }
    /// `mode`: what holds at this moment. `front`: the window with the focus. `away`: a place outside the screen. `top`: under our bar, right edge and top.
    struct Now<'a> { mode: Banners, list: &'a [Win], front: i64, m: Rect, work: Rect, k: f64, away: i32, top: (i32, i32), at: Instant }

    struct Keeper {
        closed: bool,
        /// The window, and where Windows had put it. Kept until it is seen there again.
        home: Option<(i64, Rect)>,
        /// Where we put it, and when we last moved it.
        put: Option<(i32, i32)>,
        moved: Option<Instant>,
        since: Option<Instant>,
        news: Option<Instant>,
        focus: Option<(i64, Instant)>,
        tries: u32,
        /// Given back to Windows until this banner is over.
        back: bool,
        /// The last move was the one home.
        returned: bool,
        /// Our lock screen is up. It promises names and numbers, so nothing that says more shows over it, whatever the setting says,
        /// however long it waits and whoever works with it.
        covered: bool,
    }

    impl Keeper {
        const fn new() -> Keeper { Keeper { closed: false, home: None, put: None, moved: None, since: None, news: None, focus: None, tries: 0, back: false, returned: false, covered: false } }

        /// Nothing to do: Windows shows its own, and none of them is elsewhere.
        fn rests(&mut self, covered: bool, wanted: Banners) -> bool {
            self.covered = covered;
            wanted == Banners::Windows && !covered && self.home.is_none()
        }

        fn step(&mut self, now: Now) -> Option<Move> {
            if self.closed { return None; }
            let mode = if self.covered { Banners::Mac } else { now.mode };
            if now.list.iter().any(|w| w.hwnd == now.front) { self.focus = Some((now.front, now.at)); }
            let picked = pick(now.list, now.m, now.work, now.k);
            if self.home.is_some_and(|h| now.list.iter().all(|w| w.hwnd != h.0)) { self.forget(); }
            let known = now.list.iter().find(|w| self.home.is_some_and(|h| h.0 == w.hwnd));
            let Some(w) = picked.or(known).filter(|w| w.visible) else {
                (self.since, self.back, self.tries) = (None, false, 0);
                return if mode == Banners::Windows { self.give_back(now.list, now.at) } else { None };
            };
            let since = *self.since.get_or_insert(now.at);
            let used = self.focus.is_some_and(|(h, at)| h == w.hwnd && now.at.saturating_duration_since(at) < FOCUS);
            self.back = !self.covered && (self.back || used || (mode == Banners::Mac && self.overdue(since, now.at)));
            if self.back || mode == Banners::Windows { return self.give_back(now.list, now.at); }
            if !self.covered && w.rect.h > (300.0 * now.k) as i32 && self.put.is_none() && now.at.saturating_duration_since(since) < LOOK { return None; }
            let to = if mode == Banners::Mac { (now.away, w.rect.y) } else { (now.top.0 - w.rect.w, now.top.1) };
            let at = (w.rect.x, w.rect.y);
            // Neither in its corner nor where we left it: Windows has other plans with it.
            // Grown upwards while it is outside: it is still ours to bring back.
            if at == to && self.home.is_some_and(|h| h.0 == w.hwnd) { self.put = Some(at); }
            if at == to || self.tries >= TRIES || (picked.is_none() && self.put != Some(at)) { return None; }
            if picked.is_some() { self.home = Some((w.hwnd, w.rect)); }
            (self.put, self.moved) = (Some(to), Some(now.at));
            self.returned = false;
            self.tries += 1;
            Some(Move { hwnd: w.hwnd, x: to.0, y: to.1 })
        }

        fn overdue(&self, since: Instant, at: Instant) -> bool {
            // Our list hears of a note at about the time its banner comes up, a little earlier or later.
            let known = self.news.is_some_and(|n| n + Duration::from_secs(2) >= since);
            at.saturating_duration_since(since) > if known { WAITS } else { UNKNOWN }
        }

        /// Nothing of ours is left to put back: the window is seen in the corner where Windows had it.
        fn at_home(&self, list: &[Win]) -> bool {
            let Some((hwnd, home)) = self.home else { return true };
            // Moved away just now and not gone yet looks the same: then the flight has to end first.
            list.iter().find(|w| w.hwnd == hwnd).is_none_or(|w| self.returned && (w.rect.x + w.rect.w, w.rect.y + w.rect.h) == (home.x + home.w, home.y + home.h))
        }
        fn forget(&mut self) { (self.home, self.put, self.moved) = (None, None, None); }
        /// A move may still be on its way to a window that is busy.
        fn flying(&self, at: Instant) -> bool { self.moved.is_some_and(|m| at.saturating_duration_since(m) < LANDS) }

        /// From where we put it to where it was. Elsewhere it is left alone, but only forgotten when no move can land any more.
        /// Its lower right corner stays: it may have grown meanwhile.
        fn give_back(&mut self, list: &[Win], at: Instant) -> Option<Move> {
            let (hwnd, home) = self.home?;
            let there = list.iter().find(|w| w.hwnd == hwnd).filter(|w| Some((w.rect.x, w.rect.y)) == self.put);
            let Some(w) = there else {
                if !self.flying(at) { self.forget(); }
                return None;
            };
            (self.moved, self.returned) = (Some(at), true);
            Some(Move { hwnd, x: home.x + home.w - w.rect.w, y: home.y + home.h - w.rect.h })
        }
    }

    static KEEPER: Mutex<Keeper> = Mutex::new(Keeper::new());
    /// Held from the decision to the end of the move, so that nothing is moved out behind the back of `stop`.
    static MOVING: Mutex<()> = Mutex::new(());
    static APP: OnceLock<AppHandle> = OnceLock::new();
    // Windows may call `heard` while a move of ours is waiting for its answer.
    thread_local! { static BUSY: Cell<bool> = const { Cell::new(false) }; }
    thread_local! { static AGAIN: Cell<bool> = const { Cell::new(false) }; }
    thread_local! { static HOOK: Cell<(u32, HWINEVENTHOOK)> = const { Cell::new((0, HWINEVENTHOOK(std::ptr::null_mut()))) }; }

    /// A new note is about to be shown by us, or could not be.
    pub fn news(shown: bool) { lock(&KEEPER).news = shown.then(Instant::now); }

    fn exe(pid: u32) -> Option<String> {
        unsafe {
            let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let (mut buf, mut n) = ([0u16; 1024], 1024u32);
            let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
            let _ = CloseHandle(p);
            ok.then(|| String::from_utf16_lossy(&buf[..n as usize]))
        }
    }

    /// All windows of that class, one by one: EnumWindows leaves this kind out.
    pub fn windows() -> Vec<Win> {
        let (mut all, mut last) = (Vec::new(), None);
        while let Ok(h) = unsafe { FindWindowExW(None, last, w!("Windows.UI.Core.CoreWindow"), PCWSTR::null()) } {
            if h.is_invalid() || all.len() > 200 { break; }
            last = Some(h);
            let (mut pid, mut r, mut cloaked) = (0, RECT::default(), 0u32);
            unsafe {
                GetWindowThreadProcessId(h, Some(&mut pid));
                if GetWindowRect(h, &mut r).is_err() { continue; }
                let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            }
            let rect = Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top };
            let visible = cloaked == 0 && rect.h > 0 && unsafe { IsWindowVisible(h) }.as_bool();
            all.push(Win { hwnd: h.0 as i64, pid, class: CLASS.into(), exe: exe(pid).unwrap_or_default(), rect, visible });
        }
        all
    }

    /// At once when the window answers, else as soon as it does.
    fn go(m: Move) {
        let h = HWND(m.hwnd as *mut _);
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
        unsafe {
            let answers = SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 150, None).0 != 0;
            let _ = SetWindowPos(h, None, m.x, m.y, 0, 0, if answers { flags } else { flags | SWP_ASYNCWINDOWPOS });
        }
    }

    fn away() -> i32 { unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) + GetSystemMetrics(SM_CXVIRTUALSCREEN) + BEYOND } }
    fn work_area() -> Option<Rect> {
        let mut r = RECT::default();
        unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()) }.ok()?;
        Some(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }).filter(|r| r.w > 0 && r.h > 0)
    }

    pub fn rescue() {
        // The watchdog has no window library that would set this.
        let old = unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        let until = Instant::now() + LANDS;
        while let Some(m) = work_area().and_then(|work| stray(&windows(), away(), work)) {
            go(m);
            if Instant::now() > until { break; }
            std::thread::sleep(Duration::from_millis(40));
        }
        if !old.0.is_null() { unsafe { SetThreadDpiAwarenessContext(old) }; }
    }

    /// Never in a `--safe` run.
    pub fn start(app: &AppHandle) {
        let _ = APP.set(app.clone());
        crate::background::aside(|| unsafe {
            guard(super::rescue);
            SetTimer(None, 0, TICK, None);
            guard(tick);
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                if m.message == WM_TIMER { guard(tick); }
            }
        });
    }

    /// Up to a second or two when the shell does not answer, usually at once.
    pub fn stop() {
        if APP.get().is_none() { return; }
        lock(&KEEPER).closed = true; // no new move from here on
        let until = Instant::now() + LANDS;
        let mut one = MOVING.try_lock();
        while matches!(one, Err(std::sync::TryLockError::WouldBlock)) && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
            one = MOVING.try_lock();
        }
        loop {
            let (list, now) = (windows(), Instant::now());
            let back = lock(&KEEPER).give_back(&list, now);
            match back {
                Some(m) => go(m),
                None if lock(&KEEPER).at_home(&list) => break,
                None => {}
            }
            if now > until { break; }
            std::thread::sleep(Duration::from_millis(40));
        }
        rescue();
    }

    unsafe extern "system" fn heard(_: HWINEVENTHOOK, event: u32, _: HWND, object: i32, child: i32, _: u32, _: u32) {
        if object == OBJID_WINDOW.0 && child == 0 && matches!(event, EVENT_OBJECT_SHOW | EVENT_OBJECT_LOCATIONCHANGE | EVENT_OBJECT_UNCLOAKED) { guard(tick); }
    }

    fn tick() {
        if BUSY.replace(true) { return AGAIN.set(true); }
        for _ in 0..10 {
            AGAIN.set(false);
            guard(once);
            if !AGAIN.get() { break; }
        }
        BUSY.set(false);
    }

    fn once() {
        let Some(app) = APP.get() else { return };
        let st = app.state::<AppState>();
        let wanted = lock(&st.settings).banners;
        let covered = crate::saver::covers() && crate::state::helper(app);
        if lock(&KEEPER).rests(covered, wanted) { return; }
        let list = windows();
        if let Some(host) = list.iter().find(|w| is_host(w)) { listen(host.pid); }
        // Without access, or when ours does not come up, the user would see nothing at all.
        let ours = wanted == Banners::Mac && access() == "allowed" && !quiet();
        let helped = ours && crate::state::helper(app);
        if helped { crate::settings::runs(app, &["banners"]); }
        else if ours { crate::settings::refused(app, &["banners"], "The safety helper did not start, so Windows shows its own banners.".into()); }
        let mode = if wanted == Banners::Mac && !helped { Banners::Windows } else { wanted };
        let (m, k) = *lock(&st.monitor);
        let gap = windows_ui::px(12.0, k);
        let work = work_area().unwrap_or(m);
        let top = (m.x + m.w - gap, (m.y + windows_ui::px(windows_ui::BAR, k)).max(work.y) + gap);
        let front = unsafe { GetForegroundWindow() }.0 as i64;
        let _one = lock(&MOVING);
        let to = lock(&KEEPER).step(Now { mode, list: &list, front, m, work, k, away: away(), top, at: Instant::now() });
        if let Some(m) = to { go(m); }
    }

    /// Hear at once when the shell shows or moves a window. It may have been started anew since.
    fn listen(pid: u32) {
        HOOK.with(|hook| {
            let (old, h) = hook.get();
            if old == pid { return; }
            unsafe {
                if !h.is_invalid() { let _ = UnhookWinEvent(h); }
                hook.set((pid, SetWinEventHook(EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, None, Some(heard), pid, 0, WINEVENT_OUTOFCONTEXT)));
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        const M: Rect = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        const WORK: Rect = Rect { x: 0, y: 34, w: 1920, h: 998 };
        const CORNER: Rect = Rect { x: 1524, y: 880, w: 396, h: 152 };

        fn win(hwnd: i64, exe: &str, rect: Rect) -> Win { Win { hwnd, pid: 1, class: CLASS.into(), exe: format!("C:\\Windows\\SystemApps\\Shell\\{exe}"), rect, visible: true } }
        fn banner() -> Win { win(1, HOST, CORNER) }
        fn step(k: &mut Keeper, mode: Banners, w: &Win, at: Instant) -> Option<Move> { focused(k, mode, w, at, 0) }
        fn focused(k: &mut Keeper, mode: Banners, w: &Win, at: Instant, front: i64) -> Option<Move> {
            k.step(Now { mode, list: std::slice::from_ref(w), front, m: M, work: WORK, k: 1.0, away: 2020, top: (1908, 46), at })
        }
        fn moved(k: &mut Keeper, mode: Banners, w: &mut Win, at: Instant) {
            let m = step(k, mode, w, at).expect("a move");
            (w.rect.x, w.rect.y) = (m.x, m.y);
        }

        #[test]
        fn the_banner_is_picked_by_its_program_and_its_corner() {
            let list = [
                win(1, "SearchHost.exe", CORNER),
                Win { class: "Shell_TrayWnd".into(), ..win(2, HOST, CORNER) },
                win(3, HOST, Rect { x: 1524, y: 0, w: 396, h: 1032 }), // the calendar
                win(4, HOST, Rect { x: 12, y: 880, w: 396, h: 152 }),
                win(6, HOST, M),
                win(7, HOST, Rect { x: 1560, y: 632, w: 360, h: 400 }), // quick settings
                win(8, HOST, Rect { x: 1524, y: 392, w: 396, h: 640 }),
                win(5, "shellexperiencehost.EXE", CORNER),
            ];
            assert_eq!(pick(&list, M, WORK, 1.0).map(|w| w.hwnd), Some(5));
            assert_eq!(pick(&list[..7], M, WORK, 1.0), None);
            let big = win(7, HOST, Rect { x: 1920 - 594, y: 1080 - 72 - 300, w: 594, h: 300 });
            assert_eq!(pick(std::slice::from_ref(&big), M, WORK, 1.5), Some(&big), "at 150%");
            let hidden = Win { visible: false, ..banner() };
            let flat = win(8, HOST, Rect { y: 1032, h: 0, ..CORNER });
            assert_eq!(pick(std::slice::from_ref(&flat), M, WORK, 1.0), Some(&flat), "how it waits, and how it begins to grow");
            assert_eq!(pick(&[win(9, HOST, CORNER), hidden], M, WORK, 1.0).map(|w| w.hwnd), Some(9), "the one that shows");
        }

        #[test]
        fn nothing_of_windows_shows_over_the_lock_screen() {
            let sec = |s| Duration::from_secs(s);
            for (mode, after) in [(Banners::Windows, (1524, 880)), (Banners::TopRight, (1512, 46)), (Banners::Mac, (1524, 880))] {
                let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
                k.covered = true;
                moved(&mut k, mode, &mut w, t);
                assert_eq!((w.rect.x, w.rect.y), (2020, 880), "{mode:?}");
                // A call waits for minutes, and may even have the focus.
                for s in 1..200 { assert_eq!(focused(&mut k, mode, &w, t + sec(s), 1), None, "{mode:?} {s}"); }
                k.covered = false;
                moved(&mut k, mode, &mut w, t + sec(230));
                assert_eq!((w.rect.x, w.rect.y), after, "{mode:?}: signed in, and it is there");
                // It was there before the cover came.
                k.covered = true;
                moved(&mut k, mode, &mut w, t + sec(240));
                assert_eq!(w.rect.x, 2020, "{mode:?}");
            }
            // With the banners of Windows as the setting it only works while the cover is there, and until all is back.
            let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
            assert!(k.rests(false, Banners::Windows) && !k.rests(false, Banners::Mac));
            assert!(!k.rests(true, Banners::Windows) && k.covered);
            moved(&mut k, Banners::Windows, &mut w, t);
            assert!(!k.rests(false, Banners::Windows) && !k.covered, "the way back");
            let (mut k, tall) = (Keeper::new(), win(1, HOST, Rect { y: 632, h: 400, ..CORNER }));
            k.covered = true;
            assert!(step(&mut k, Banners::Windows, &tall, Instant::now()).is_some(), "a tall one is not looked at twice first");
        }

        #[test]
        fn it_goes_off_the_screen_and_comes_back() {
            let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
            k.news = Some(t);
            moved(&mut k, Banners::Mac, &mut w, t);
            assert_eq!((w.rect.x, w.rect.y), (2020, 880));
            assert_eq!(step(&mut k, Banners::Mac, &w, t), None, "once is enough");
            w.visible = false;
            assert_eq!(step(&mut k, Banners::Mac, &w, t), None, "it stays there for the next one");
            moved(&mut k, Banners::Windows, &mut w, t);
            assert_eq!(w.rect, CORNER);
            assert_eq!(step(&mut k, Banners::Windows, &w, t), None);
        }

        #[test]
        fn a_banner_nobody_else_shows_comes_back() {
            let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
            moved(&mut k, Banners::Mac, &mut w, t);
            assert_eq!(step(&mut k, Banners::Mac, &w, t + Duration::from_secs(2)), None);
            moved(&mut k, Banners::Mac, &mut w, t + Duration::from_secs(3));
            assert_eq!(w.rect, CORNER);
            assert_eq!(step(&mut k, Banners::Mac, &w, t + Duration::from_secs(4)), None, "and stays until it is over");
        }

        #[test]
        fn a_call_comes_back_after_ours() {
            let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
            moved(&mut k, Banners::Mac, &mut w, t);
            k.news = Some(t + Duration::from_secs(1));
            assert_eq!(step(&mut k, Banners::Mac, &w, t + Duration::from_secs(7)), None);
            k.news = Some(t + Duration::from_secs(8)); // a chat goes on meanwhile
            moved(&mut k, Banners::Mac, &mut w, t + Duration::from_secs(9));
            assert_eq!(w.rect, CORNER);
            k.news = Some(t + Duration::from_secs(13));
            assert_eq!(step(&mut k, Banners::Mac, &w, t + Duration::from_secs(14)), None, "it stays until it is answered");
        }

        #[test]
        fn a_move_that_lands_late_is_undone_too() {
            let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
            let ms = |n| t + Duration::from_millis(n);
            let late = step(&mut k, Banners::Mac, &w, t).expect("a move");
            assert_eq!(k.give_back(std::slice::from_ref(&w), ms(100)), None, "still in its corner");
            assert!(!k.at_home(std::slice::from_ref(&w)), "but something is on its way");
            (w.rect.x, w.rect.y) = (late.x, late.y);
            let home = k.give_back(std::slice::from_ref(&w), ms(300)).expect("landed: back");
            assert!(k.home.is_some() && !k.at_home(std::slice::from_ref(&w)), "not forgotten before it is seen there");
            assert!(k.give_back(std::slice::from_ref(&w), ms(400)).is_some(), "again, when it did not move");
            (w.rect.x, w.rect.y) = (home.x, home.y);
            assert!(k.at_home(std::slice::from_ref(&w)));
            assert_eq!(k.give_back(std::slice::from_ref(&w), ms(1500)), None);
            assert!(k.home.is_none());
        }

        #[test]
        fn a_window_with_the_focus_is_never_moved() {
            let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
            for mode in [Banners::Mac, Banners::TopRight] { assert_eq!(focused(&mut k, mode, &w, t, 1), None); }
            assert_eq!(step(&mut k, Banners::Mac, &w, t + Duration::from_secs(4)), None, "it just had it");
            w.rect = Rect { y: 1032 - 400, h: 400, ..CORNER };
            let mut k = Keeper::new();
            k.news = Some(t);
            assert_eq!(step(&mut k, Banners::Mac, &w, t), None, "a tall one: does it take the focus?");
            assert!(step(&mut k, Banners::Mac, &w, t + Duration::from_millis(700)).is_some(), "no, a banner with a picture");
            (w.rect.x, w.rect.y) = (2020, 632);
            assert!(focused(&mut k, Banners::Mac, &w, t + Duration::from_secs(1), 1).is_some(), "asked for with the keyboard: back");
        }

        #[test]
        fn what_a_crash_left_outside_is_found() {
            let lost = win(1, HOST, Rect { x: 2020, ..CORNER });
            assert_eq!(stray(&[win(2, "SearchHost.exe", lost.rect), lost.clone()], 2020, WORK), Some(Move { hwnd: 1, x: 1524, y: 880 }));
            assert!(stray(std::slice::from_ref(&lost), 1980, WORK).is_some(), "a screen went since");
            assert_eq!(stray(&[lost], 2121, WORK), None, "only outside the screens");
            assert_eq!(stray(&[banner()], 2020, WORK), None);
        }

        #[test]
        fn top_right_hangs_under_the_bar() {
            let (t, mut k, mut w) = (Instant::now(), Keeper::new(), banner());
            moved(&mut k, Banners::TopRight, &mut w, t);
            assert_eq!((w.rect.x, w.rect.y), (1908 - 396, 46));
            moved(&mut k, Banners::Mac, &mut w, t);
            assert_eq!(w.rect.x, 2020, "the setting changed");
        }

        #[test]
        fn when_windows_insists_we_stop() {
            let (t, mut k, w) = (Instant::now(), Keeper::new(), banner());
            k.news = Some(t);
            assert_eq!((0..1000).filter(|_| step(&mut k, Banners::Mac, &w, t).is_some()).count(), TRIES as usize);
        }

        #[test]
        fn after_the_end_nothing_moves() {
            let mut k = Keeper { closed: true, ..Keeper::new() };
            assert_eq!(step(&mut k, Banners::Mac, &banner(), Instant::now()), None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLOCK: i64 = 1_797_900_000_000;
    fn note(id: u32, app: &str, ago: i64) -> Note { Note { id, app: app.into(), app_id: app.into(), title: format!("t{id}"), body: String::new(), time: CLOCK - ago * 1000 } }
    fn ids(n: &[Note]) -> Vec<u32> { n.iter().map(|n| n.id).collect() }

    #[test]
    fn the_lock_screen_hears_names_and_numbers_only() {
        let n = |id: u32, app: &str| Note { id, app: app.into(), app_id: app.to_lowercase(), title: "secret".into(), body: "secret".into(), time: 0 };
        let list = count(&[n(5, "Chat"), n(4, "Mail"), n(3, "Chat"), n(2, "Chat")]);
        let of = |app: &str, count| Count { app: app.into(), app_id: app.to_lowercase(), count };
        assert_eq!(list, [of("Chat", 3), of("Mail", 1)]);
        assert!(!serde_json::to_string(&list).unwrap().contains("secret"));
        assert!(count(&[]).is_empty());
    }

    #[test]
    fn windows_is_asked_for_the_list_only_when_its_counter_moved() {
        let start = Instant::now();
        let asked = |stamp: &dyn Fn(u64) -> Option<[u8; 48]>, seconds: u64| -> Vec<u64> {
            let mut due = Due::default();
            (0..seconds * 2).map(|n| n * 500).filter(|ms| due.now(stamp(*ms), start + Duration::from_millis(*ms))).collect()
        };
        // Nothing happens: at the start, once more, and then every 15 seconds.
        assert_eq!(asked(&|_| Some([1; 48]), 40), [0, 500, 15_500, 30_500]);
        // A note comes at 3 s: at once, and once more.
        assert_eq!(asked(&|ms| Some([if ms < 3000 { 1 } else { 2 }; 48]), 10), [0, 500, 3000, 3500]);
        // There is no such file: every second, as before.
        assert_eq!(asked(&|_| None, 4), [0, 1000, 2000, 3000]);
        // It goes away for a moment.
        assert_eq!(asked(&|ms| (ms != 2000).then_some([1; 48]), 5), [0, 500, 2000, 2500, 3000]);
    }

    #[test]
    fn newest_first_and_old_ones_are_no_news() {
        let (mut b, t) = (Book::default(), Instant::now());
        let (changed, fresh) = b.take(vec![note(1, "Mail", 5), note(3, "Chat", 1), note(2, "Mail", 90)], CLOCK, t);
        assert!(changed && fresh.is_empty(), "there at the start: no banner, however young");
        assert_eq!(ids(&b.now.items), [3, 1, 2]);
        assert_eq!(b.take(vec![note(2, "Mail", 90), note(1, "Mail", 5), note(3, "Chat", 1)], CLOCK, t), (false, Vec::new()), "another order is no change");
    }

    #[test]
    fn with_do_not_disturb_on_the_note_is_listed_and_no_banner_comes_up() {
        use crate::dnd::tests::AS_IF;
        let dir = std::env::temp_dir().join(format!("mac_into_pc-dnd-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let state = AppState::new(false, dir.clone(), Default::default(), vt_search::Engine::open(&dir, Vec::new()), vt_win::primary_monitor());
        let app = tauri::Builder::default().any_thread().manage(state).build(crate::context()).unwrap();
        AS_IF.set(Some(Some(true)));
        assert!(quiet() && lock(&app.state::<AppState>().settings).banners == Banners::Mac && !STOPPED.load(SeqCst));
        let mut b = Book::default();
        b.take(Vec::new(), CLOCK, Instant::now());
        let (_, fresh) = b.take(vec![note(1, "Chat", 0)], CLOCK, Instant::now());
        assert_eq!((ids(&fresh), ids(&b.now.items)), (vec![1], vec![1]), "it is news, and it is in the list");
        banner(app.handle(), &fresh[0], 1);
        assert!(lock(&SHOWN).is_none() && app.get_webview_window("banner").is_none(), "nothing was even begun");
        // Only that kept it back: without it the other reasons decide, as before.
        let others = crate::saver::covers() || vt_win::fullscreen_in_front();
        AS_IF.set(Some(Some(false)));
        println!("off: quiet {}, a program fills the screen {others}", quiet());
        AS_IF.set(None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn news_come_once_and_newest_first() {
        let (mut b, t) = (Book::default(), Instant::now());
        b.take(vec![note(1, "Mail", 50)], CLOCK, t);
        let all = vec![note(1, "Mail", 50), note(4, "Mail", 1), note(5, "Chat", 0), note(6, "Chat", 600)];
        let (changed, fresh) = b.take(all.clone(), CLOCK, t);
        assert!(changed);
        assert_eq!(ids(&fresh), [5, 4], "6 is ten minutes old");
        assert_eq!(b.take(all.clone(), CLOCK, t), (false, Vec::new()));
        // Windows lists nothing for a moment: what comes back is not new.
        b.take(Vec::new(), CLOCK, t);
        assert!(b.take(all, CLOCK, t).1.is_empty());
    }

    #[test]
    fn what_was_cleared_does_not_flicker_back() {
        let (mut b, t) = (Book::default(), Instant::now());
        let all = vec![note(1, "Mail", 5), note(2, "Chat", 4), note(3, "Mail", 3)];
        b.take(all.clone(), CLOCK, t);
        assert_eq!((b.ids(Some("Mail")), b.ids(None).len()), (vec![3, 1], 3));
        b.drop_ids(&[3, 1], t);
        assert_eq!(ids(&b.now.items), [2]);
        assert!(!b.take(all.clone(), CLOCK, t + Duration::from_secs(1)).0, "Windows is still busy removing it");
        let (changed, fresh) = b.take(all, CLOCK, t + Duration::from_secs(11));
        assert!(changed && fresh.is_empty(), "Windows did not remove it: listed again, without a banner");
    }

    #[test]
    fn without_access_there_is_no_list() {
        let (mut b, t) = (Book::default(), Instant::now());
        b.take(vec![note(1, "Mail", 5)], CLOCK, t);
        assert!(b.no_access("denied") && !b.no_access("denied"));
        assert_eq!(b.now, Notes { access: "denied".into(), items: Vec::new() });
        assert!(b.take(vec![note(9, "Mail", 1)], CLOCK, t).1.is_empty(), "allowed again: a new start");
    }

    #[test]
    fn title_and_body() {
        let w = |l: &[&str]| words(l.iter().map(|s| s.to_string()).collect());
        assert_eq!(w(&["Sam", "Lunch at one?", "Chat"]), ("Sam".into(), "Lunch at one?\nChat".into()));
        assert_eq!(w(&["", " Sam "]), ("Sam".into(), String::new()));
        assert_eq!(w(&[]).0, "New Notification");
        assert_eq!(unix_ms(116_444_736_000_000_000), 0);
    }

    #[test]
    fn a_closed_banner_has_nothing_to_say() {
        let shown = (note(1, "Mail", 1), 2);
        assert_eq!(payload(serde_json::json!({ "view": null }), Some(&shown)), None);
        assert_eq!(payload(serde_json::json!({ "view": "banner", "room": 220 }), None), None);
        let p = payload(serde_json::json!({ "view": "banner", "room": 220 }), Some(&shown)).unwrap();
        assert_eq!((p["note"]["id"].as_u64(), p["more"].as_u64(), p["room"].as_u64()), (Some(1), Some(2), Some(220)));
    }

    /// Looks and changes nothing. GetAccessStatus never asks the user.
    #[test]
    #[ignore = "reads this PC"]
    fn this_pc() {
        let access = access();
        println!("access: {access}");
        if access == "allowed" { println!("notifications: {}", read(&[]).map_or(-1, |n| n.len() as i64)); }
    }
    /// Which windows of the shell there are and where, for `pick`. No titles.
    #[test]
    #[ignore = "reads this PC"]
    fn windows_of_the_shell() {
        for w in theirs::windows() { println!("{} {:?} visible {}", w.exe.rsplit('\\').next().unwrap_or(""), w.rect, w.visible); }
    }
}
