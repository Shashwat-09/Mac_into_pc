//! Another program asks for a file with Windows' window for Open, Save or a folder: our panel (ui/chooser.html) takes its place while the setting
//! `open_save_mac` is on. How that window is found, read, hidden and answered is in vt_win::dialogs; here is who does what when.
//! Nobody may ever sit before a program that waits for a window that cannot be seen. So the window comes back whenever something is not as it
//! should be: the panel is late or gone, its page fails, Mac_into_pc ends (the helper does it then). Names and paths are never logged.
use crate::lights::Switch;
use crate::state::{helper, lock, log, plain, AppState};
use crate::{background::aside, commands::run, finder, settings, windows_ui::{self, px}};
use serde_json::{json, Value};
use std::{
    sync::{atomic::{AtomicU32, Ordering::SeqCst}, mpsc::{channel, Receiver, RecvTimeoutError, Sender}, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use vt_win::{dialogs::{self, Asked, Dialogs, Kind, News, Not}, Rect};
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Graphics::Dwm::DWMWA_CLOAK;
use windows::Win32::Graphics::Gdi::{MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, GW_HWNDPREV, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNA, WM_DESTROY,
};

/// A program may take this long from the first part of the window until it is on the screen. Nothing is hidden meanwhile.
const COMES: Duration = Duration::from_secs(10);
/// The panel is on the screen by then, or Windows' window comes back.
const LATE: Duration = Duration::from_millis(2500);
/// A window that cannot be read by then stays as it is.
const READS: Duration = Duration::from_millis(2000);
/// Keys that were typed before the panel had them have reached the hidden window by then.
const SETTLES: Duration = Duration::from_millis(80);
/// After an answer the program takes its window away. When it has not by then, the panel can be used again.
const THINKS: Duration = Duration::from_millis(1500);
/// So often within two seconds a program may bring its hidden window to the front.
const FIGHTS: usize = 10;
/// So many at once. More are somebody's intention, or something is wrong.
const MOST: usize = 4;
/// Css px around the sheet, for its shadow: left and right, above, below. The same in chooser.css.
const AIR: (f64, f64, f64) = (36.0, 24.0, 52.0);
/// Until the page says how large it is.
const FIRST: (f64, f64) = (800.0, 500.0);

// ---------- the switch ----------
struct On { heard: Dialogs }
static DIALOGS: Mutex<Switch<On>> = Mutex::new(Switch::new());

/// At the start and after every change of the settings, always after folders.rs: where that one listens, this needs no thread of its own.
/// Never in a safe run.
pub fn later(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let mut switch = lock(&DIALOGS);
    let on = lock(&app.state::<AppState>().settings).open_save_mac;
    // folders.rs has started or stopped to listen meanwhile. Panels that are open go on.
    if switch.on().is_some_and(|o| o.heard.is_stale()) { let _ = switch.set(false, || Err(String::new())); }
    let start = || {
        if !helper(app) { return Err("Open and Save stay as in Windows: the safety helper did not start.".into()); }
        let app = app.clone();
        Ok(On { heard: dialogs::start(move |hwnd| heard(&app, hwnd))? })
    };
    match switch.set(on, start) {
        Ok(()) => settings::runs(app, &["open_save_mac"]),
        Err(e) => { log(&e); settings::refused(app, &["open_save_mac"], e); }
    }
}

/// Mac_into_pc ends: every window comes back as it was.
pub fn stop() {
    lock(&DIALOGS).close();
    for p in lock(&ALL).iter() { let _ = p.to.send(Word::End); }
    vt_win::folders::restore();
}

// ---------- the panels that are open ----------
type Reply<T> = Sender<Result<T, String>>;
enum Word {
    News(News),
    Several(bool),
    /// Css px of the sheet, from its page, and of clear room under it for a menu. The answer comes when the window has this size.
    Shape(f64, f64, f64, Reply<()>),
    /// The first picture stands.
    Drawn,
    /// The panel has the keys now, however it got them.
    Focused,
    /// Without a name it is the one that Windows' window has.
    Type(usize, Option<String>, Reply<String>),
    /// `true`: exactly this file, Windows adds no ending.
    Answer(Vec<String>, Option<usize>, bool, Reply<()>),
    /// The name of Windows' window as it is, into this folder, and what it showed.
    Keep(String, String, Reply<()>),
    Cancel(Reply<()>),
    /// The person wants Windows' own window, with what was chosen so far.
    Windows(Option<String>, Option<String>, Option<usize>),
    /// The window of the panel is gone, or never came.
    Gone,
    End,
}
/// `start`: what the page asks for first, as soon as it is known. `window`: ours, 0 until it is made.
struct Panel { label: String, hwnd: i64, window: i64, to: Sender<Word>, start: Option<Value> }
static ALL: Mutex<Vec<Panel>> = Mutex::new(Vec::new());

/// "chooser-1": never the same twice.
pub fn is_panel(label: &str) -> bool { label.starts_with("chooser-") }
/// For `windows_ui::create`: its name for Windows, never one that the Dock knows, and its size.
pub const SHAPE: (&str, f64, f64) = ("Mac_into_pc open and save", FIRST.0 + 2.0 * AIR.0, FIRST.1 + AIR.1 + AIR.2);
fn send(label: &str, word: Word) -> bool { lock(&ALL).iter().find(|p| p.label == label).is_some_and(|p| p.to.send(word).is_ok()) }
pub fn focused(label: &str) { send(label, Word::Focused); }
/// Its window is gone, however that came.
pub fn closed(label: &str) { send(label, Word::Gone); }
/// The browser behind it has ended, or its page, or that does not react any more: nobody can use it.
fn page_ended(kind: i32, window: i64) { if (0..=2).contains(&kind) { if let Some(p) = lock(&ALL).iter().find(|p| p.window == window) { let _ = p.to.send(Word::Gone); } } }
/// Alt+F4 on the panel.
pub fn close_asked(label: &str) { send(label, Word::Cancel(channel().0)); }

/// On the thread of the hooks: it must not wait.
fn heard(app: &AppHandle, hwnd: i64) {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    if crate::state::is_closing() { return; }
    let (to, words) = channel();
    let label = {
        let mut all = lock(&ALL);
        if all.len() >= MOST || all.iter().any(|p| p.hwnd == hwnd) { return; } // told twice while the switch changes
        let label = format!("chooser-{}", NEXT.fetch_add(1, SeqCst));
        all.push(Panel { label: label.clone(), hwnd, window: 0, to: to.clone(), start: None });
        label
    };
    let (app, mine) = (app.clone(), label.clone());
    if !aside(move || { let _gone = Gone(app.clone(), mine.clone()); take_place(&app, hwnd, &mine, &to, &words); }) { lock(&ALL).retain(|p| p.label != label); }
}
/// However it ends: the page goes, and the number is free again.
struct Gone(AppHandle, String);
impl Drop for Gone {
    fn drop(&mut self) {
        lock(&ALL).retain(|p| p.label != self.1);
        if let Some(w) = self.0.get_webview_window(&self.1) { let _ = w.destroy(); }
        finder::closed(&self.1);
    }
}

fn take_place(app: &AppHandle, hwnd: i64, label: &str, to: &Sender<Word>, words: &Receiver<Word>) {
    let Some(held) = dialogs::hold(hwnd) else { return }; // a program with more rights than ours, or one that hangs
    // The browser may have to start first: now, while the window is still being made.
    finder::lend(label);
    let (own, mine, tell) = (app.clone(), label.to_string(), to.clone());
    if !aside(move || if let Err(e) = make(&own, &mine) { log(&format!("the panel for Open and Save: {e}")); let _ = tell.send(Word::Gone); }) { return; }
    // Right before it is on the screen it goes out of sight, or everybody would see it for a moment. That ends by itself after 0.7 s.
    if !held.hide_early(COMES) { return; }
    let since = Instant::now();
    let what = match dialogs::read_soon(hwnd, READS) {
        Ok(a) => a,
        Err(e) => return if e != Not::Ours { log(&format!("a window for Open or Save stays as in Windows: {e:?}")) },
    };
    // From here on it has no end of its own: it was read completely, and the panel is on its way.
    if matches!(words.try_recv(), Ok(Word::Gone | Word::End)) || !held.hide() { return; }
    let theirs = Real { hwnd, kind: what.kind, held: &held };
    let ours = Page { app: app.clone(), label: label.into(), owner: dialogs::owner(hwnd), hwnd, over: Mutex::new(None), below: Mutex::new(0.0) };
    let tell = to.clone();
    let Ok(_follow) = dialogs::follow(hwnd, move |n| { let _ = tell.send(Word::News(n)); }) else { return };
    // Before it is on the screen some programs still change the name.
    while !theirs.is_up() && theirs.is_there() && since.elapsed() < LATE { std::thread::sleep(Duration::from_millis(3)); }
    let Ok(what) = dialogs::read(hwnd) else { return };
    let tell = to.clone();
    if what.kind == Kind::Open { aside(move || { let _ = tell.send(Word::Several(dialogs::several(hwnd).unwrap_or(false))); }); } // several folders cannot be named from outside
    if let Some(p) = lock(&ALL).iter_mut().find(|p| p.label == label) { p.start = Some(start(&what, &dialogs::program(hwnd))); }
    let end = serve(&theirs, &ours, words, LATE.saturating_sub(since.elapsed()), what.folder.clone(), &what.name);
    if let End::Back(why) = end { if !why.is_empty() { log(&format!("a window for Open or Save came back: {why}")); } }
    // In front was the panel, or nobody yet: the keyboard goes on to the program, or to Windows' window when that is seen again.
    let front = ours.in_front();
    drop(held);
    let goal = if dialogs::is_there(hwnd) { hwnd } else { ours.owner };
    dialogs::wait_free(hwnd);
    if goal != 0 && (front || end == End::Asked) { vt_win::focus_window(goal); }
    if goal == hwnd { dialogs::to_field(hwnd); }
}
/// What the page wants to know first. `program`: only to remember its last folder by.
fn start(a: &Asked, exe: &str) -> Value {
    let mut v = serde_json::to_value(a).unwrap_or_default();
    v["several"] = json!(false);
    v["program"] = json!(exe.rsplit('\\').next().unwrap_or_default().to_lowercase());
    v
}

#[derive(Debug, PartialEq)]
enum End {
    /// The program took its window away: it has its answer, or it has ended.
    Done,
    /// The person wants Windows' window.
    Asked,
    /// Ours does not work, so Windows' window is seen again. Why, for the log.
    Back(&'static str),
}

/// Windows' window, as far as this needs it.
trait Theirs {
    fn is_there(&self) -> bool;
    fn is_up(&self) -> bool;
    fn is_asking(&self) -> bool;
    /// Where it stands now.
    fn folder(&self) -> Option<String>;
    /// The name as it shows it.
    fn name(&self) -> Option<String>;
    fn choose_type(&self, at: usize, name: Option<&str>) -> Result<String, String>;
    fn answer(&self, paths: &[String], at: Option<usize>, exact: bool) -> Result<(), String>;
    /// False: it does not show this name any more, and nothing was done.
    fn keep(&self, folder: &str, name: &str) -> Result<bool, String>;
    fn cancel(&self) -> Result<(), String>;
    fn bring(&self, folder: Option<&str>, name: Option<&str>, at: Option<usize>);
    /// The question that lies over it, 0 when there is none. `hint`: the last one that was heard of.
    fn question(&self, hint: i64) -> i64;
    /// This question to the front, with the keys.
    fn front(&self, question: i64);
    /// It was switched off, so that nobody writes into it unseen. Now it works again.
    fn free(&self);
    /// On again, but nothing in it keeps the keys: another program is in front.
    fn loosen(&self);
    /// It came up like that: the keys go nowhere at once.
    fn hush(&self);
}
/// Our panel.
trait Ours {
    fn tell(&self, news: Value);
    fn shape(&self, w: f64, h: f64, below: f64);
    /// The first time: from out of sight to the front, or behind other programs when the asking one is there. Not over a question that is open.
    fn appear(&self, question: i64);
    /// Right under a question: whoever has the keys, that is what has to be seen.
    fn under(&self, question: i64);
    fn show(&self, on: bool);
    /// Windows' window lies over other programs now, and the panel under them: up to it, without the keys.
    fn beside(&self);
    /// The program moved.
    fn follow(&self);
    fn focus(&self);
    fn in_front(&self) -> bool;
}

/// From the moment Windows' window is hidden until it is gone or seen again. `limit`: so long the panel may take to come. `name`: what the page
/// was told.
fn serve(theirs: &impl Theirs, ours: &impl Ours, words: &Receiver<Word>, limit: Duration, folder: Option<String>, name: &str) -> End {
    let late = Instant::now() + limit;
    let (mut drawn, mut up, mut asks, mut several, mut folder) = (false, true, false, false, folder);
    let mut fronts: Vec<Instant> = Vec::new();
    let mut answered: Option<Instant> = None;
    let mut since = Instant::now(); // a question is open
    let (mut question, mut barred, mut loose, mut look) = (0, true, false, None::<Instant>);
    loop {
        let wait = if !drawn { late.saturating_duration_since(Instant::now()) } else if let Some(t) = look { t.saturating_duration_since(Instant::now()) } else if asks && question == 0 && since.elapsed() < Duration::from_secs(3) { Duration::from_millis(30) } else if answered.is_some() { Duration::from_millis(100) } else { Duration::from_secs(1) };
        let word = match words.recv_timeout(wait.min(Duration::from_secs(1))) { Ok(w) => Some(w), Err(RecvTimeoutError::Timeout) => None, Err(_) => return End::Back("nobody speaks for the panel") };
        // Before anything else, whatever the word is: Windows gives the number of a window away again.
        if !theirs.is_there() { return End::Done; }
        if !drawn && Instant::now() >= late { return End::Back("the panel was not there in time"); }
        let (mut front, mut shown) = (false, false);
        // Whoever chooses something in the panel has it before them.
        let used = matches!(word, Some(Word::Windows(..) | Word::Type(..) | Word::Answer(..) | Word::Keep(..) | Word::Cancel(_)));
        if barred && used { barred = false; theirs.free(); }
        match word {
            Some(Word::Gone) => return End::Back("the panel is gone"),
            Some(Word::End) => return End::Back(""),
            Some(Word::Windows(f, name, at)) => { theirs.bring(f.as_deref(), name.as_deref(), at); return End::Asked; }
            Some(Word::Shape(w, h, below, done)) => { ours.shape(w, h, below); let _ = done.send(Ok(())); }
            // What came before that its page has not heard.
            Some(Word::Drawn) => if !drawn { drawn = true; asks = theirs.is_asking(); question = if asks { theirs.question(question) } else { 0 }; ours.tell(json!({ "several": several, "waits": asks })); ours.appear(question); front = asks; look = Some(Instant::now() + SETTLES); if !up { ours.show(false); } },
            Some(Word::Several(yes)) => { several = yes; if drawn { ours.tell(json!({ "several": yes })); } }
            Some(Word::Type(at, name, done)) => { let _ = done.send(theirs.choose_type(at, name.as_deref())); }
            Some(Word::Keep(folder, name, done)) => match theirs.keep(&folder, &name) {
                Ok(true) => { answered = Some(Instant::now()); let _ = done.send(Ok(())); }
                // It would be another file than the one that is shown: the person has to see what is there.
                Ok(false) => { let _ = done.send(Ok(())); return End::Back("the name was not the same any more"); }
                Err(e) => { let _ = done.send(Err(e)); }
            },
            Some(Word::Answer(paths, at, exact, done)) => {
                let said = theirs.answer(&paths, at, exact);
                if said.is_ok() { answered = Some(Instant::now()); }
                let _ = done.send(said);
            }
            Some(Word::Cancel(done)) => {
                let said = theirs.cancel();
                if said.is_ok() { answered = Some(Instant::now()); }
                let _ = done.send(said);
            }
            Some(Word::News(News::Front)) => {
                front = true;
                if barred { theirs.hush(); }
                // A program that takes the front back again and again: then it shall have it, or this would never end.
                fronts.retain(|t| t.elapsed() < Duration::from_secs(2));
                fronts.push(Instant::now());
                if fronts.len() > FIGHTS { return End::Back("the program wants its own window in front"); }
            }
            Some(Word::News(News::Raised)) => if drawn && up && !asks { if barred { theirs.hush(); } ours.beside(); },
            Some(Word::News(News::Moved)) => ours.follow(),
            // Windows switches its window off first and shows the question later: only now there is something to bring to the front.
            Some(Word::News(News::Question(q))) => { question = q; shown = true; }
            Some(Word::Focused) => front = asks,
            Some(Word::News(News::Changed)) | None => {} // below everything is looked at
        }
        let now = theirs.is_up();
        if now != up { up = now; if drawn { ours.show(up); front |= up; } }
        let now = theirs.is_asking();
        if now != asks {
            asks = now;
            since = Instant::now();
            if !shown { question = 0; }
            if asks { ours.tell(json!({ "waits": true })); front = true; } else if theirs.is_there() { answered = None; ours.tell(back_to(theirs, &mut folder)); front = true; }
        }
        front |= asks && (shown || question == 0);
        if !asks && answered.is_some_and(|t| t.elapsed() >= THINKS) { answered = None; ours.tell(back_to(theirs, &mut folder)); }
        if front && up && theirs.is_there() {
            if asks {
                question = theirs.question(question);
                if question != 0 { if drawn { ours.under(question); } theirs.front(question); }
            } else if drawn && !ours.in_front() { ours.focus(); }
        }
        if look.is_some_and(|t| Instant::now() >= t) {
            look = None;
            // Somebody was quicker than the panel: what they typed is in the hidden window.
            if let Some(typed) = theirs.name().filter(|n| n != name) { ours.tell(json!({ "typed": typed })); }
        }
        if barred && drawn && !asks && look.is_none() {
            // Another program is in front: a click on this one has to bring something up, and then `News::Front` brings the panel.
            if ours.in_front() { barred = false; theirs.free(); } else if !std::mem::replace(&mut loose, true) { theirs.loosen(); }
        }
    }
}
/// The panel can be used again. The window may have gone to another folder, as with a shortcut to one: then the panel does too.
fn back_to(theirs: &impl Theirs, folder: &mut Option<String>) -> Value {
    let now = theirs.folder();
    let moved = now.is_some() && now != *folder;
    if moved { *folder = now; }
    if moved { json!({ "waits": false, "folder": folder }) } else { json!({ "waits": false }) }
}

struct Real<'a> { hwnd: i64, kind: Kind, held: &'a dialogs::Held }
impl Theirs for Real<'_> {
    fn is_there(&self) -> bool { dialogs::is_there(self.hwnd) }
    fn is_up(&self) -> bool { dialogs::is_up(self.hwnd) }
    fn is_asking(&self) -> bool { dialogs::is_asking(self.hwnd) }
    fn folder(&self) -> Option<String> { dialogs::read(self.hwnd).ok()?.folder }
    fn name(&self) -> Option<String> { dialogs::name(self.hwnd) }
    fn choose_type(&self, at: usize, name: Option<&str>) -> Result<String, String> { dialogs::retype(self.hwnd, at, name) }
    fn answer(&self, paths: &[String], at: Option<usize>, exact: bool) -> Result<(), String> { self.may_come(); dialogs::answer(self.hwnd, paths, at, exact) }
    fn keep(&self, folder: &str, name: &str) -> Result<bool, String> { self.may_come(); dialogs::keep(self.hwnd, folder, name) }
    fn cancel(&self) -> Result<(), String> { dialogs::cancel(self.hwnd) }
    fn bring(&self, folder: Option<&str>, name: Option<&str>, at: Option<usize>) { dialogs::bring(self.hwnd, folder, name, if self.kind == Kind::Folder { None } else { at }); }
    fn question(&self, hint: i64) -> i64 { dialogs::question(self.hwnd, hint).unwrap_or(0) }
    fn front(&self, question: i64) { vt_win::focus_window(question); }
    fn free(&self) { self.held.free(); }
    fn loosen(&self) { self.held.loosen(); }
    fn hush(&self) { self.held.hush(); }
}
impl Real<'_> {
    /// The program may come to the front with a question, or with its own window afterwards.
    fn may_come(&self) {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(HWND(self.hwnd as _), Some(&mut pid)) };
        let _ = unsafe { AllowSetForegroundWindow(pid) };
    }
}

// ---------- the window of the panel ----------
/// `over`: where the program stood when the panel was last placed; None before the first time.
struct Page { app: AppHandle, label: String, owner: i64, hwnd: i64, over: Mutex<Option<Rect>>, below: Mutex<f64> }
/// Made out of sight and shown at once, so that its page draws. It stays out of sight until that says `chooser_drawn`.
fn make(app: &AppHandle, label: &str) -> Result<(), String> {
    let w = windows_ui::create(app, label).map_err(|e| e.to_string())?;
    let h = windows_ui::hwnd(&w).ok_or("it has no window")?;
    match lock(&ALL).iter_mut().find(|p| p.label == label) {
        Some(p) => p.window = h.0 as i64,
        None => { let _ = w.destroy(); return Ok(()); } // it is not wanted any more
    }
    let raw = h.0 as i64;
    w.with_webview(move |v| if crate::desktop::follow_page(&v, raw, page_ended).is_err() { log("nobody hears when the page of a panel ends") }).map_err(|e| e.to_string())?;
    let own = w.clone();
    w.run_on_main_thread(move || {
        let Some(h) = windows_ui::hwnd(&own) else { return };
        if !unsafe { SetWindowSubclass(h, Some(panel_proc), 1, 0) }.as_bool() { log("files cannot be dropped on the panel for Open and Save"); }
        crate::drops::listen(&own, h, finder::dropped, finder::shows);
    }).map_err(|e| e.to_string())?;
    windows_ui::attribute(h, DWMWA_CLOAK, BOOL::from(true));
    let _ = unsafe { ShowWindow(h, SW_SHOWNA) };
    Ok(())
}
unsafe extern "system" fn panel_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    if msg == WM_DESTROY { crate::drops::end(h); }
    DefSubclassProc(h, msg, wp, lp)
}

/// Where the sheet stands: in the middle over the program and a little above the middle, whole on the screen. `last`: where it stood; its upper edge
/// and its middle stay then.
fn spot(over: Rect, free: Rect, (w, h): (i32, i32), last: Option<Rect>) -> Rect {
    let (w, h) = (w.min(free.w), h.min(free.h));
    let (x, y) = last.map_or((over.x + (over.w - w) / 2, over.y + (over.h - h) * 2 / 5), |l| (l.x + (l.w - w) / 2, l.y));
    Rect { x: x.min(free.x + free.w - w).max(free.x), y: y.min(free.y + free.h - h).max(free.y), w, h }
}
fn with_air(s: Rect, k: f64) -> Rect { Rect { x: s.x - px(AIR.0, k), y: s.y - px(AIR.1, k), w: s.w + 2 * px(AIR.0, k), h: s.h + px(AIR.1 + AIR.2, k) } }
fn without_air(s: Rect, k: f64) -> Rect { Rect { x: s.x + px(AIR.0, k), y: s.y + px(AIR.1, k), w: s.w - 2 * px(AIR.0, k), h: s.h - px(AIR.1 + AIR.2, k) } }
/// The free part of the screen under a window of another program, and the scale of that screen: such a window may have one of its own.
fn screen(h: HWND) -> Option<(Rect, f64)> {
    let (_, free, _) = windows_ui::screen_of(h)?;
    let (mut x, mut y) = (0, 0);
    unsafe { GetDpiForMonitor(MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST), MDT_EFFECTIVE_DPI, &mut x, &mut y) }.ok()?;
    (x > 0).then(|| (free, f64::from(x) / 96.0))
}

impl Page {
    fn window(&self) -> Option<(WebviewWindow, HWND)> { let w = self.app.get_webview_window(&self.label)?; let h = windows_ui::hwnd(&w)?; Some((w, h)) }
    /// The program that asks is in front, or nobody is, or one of us from where it was started.
    fn wanted(&self) -> bool {
        let of = |h: HWND| { let mut pid = 0; unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) }; pid };
        let front = of(unsafe { GetForegroundWindow() });
        front == 0 || front == std::process::id() || [self.hwnd, self.owner].iter().any(|h| of(HWND(*h as _)) == front)
    }
}
impl Ours for Page {
    fn tell(&self, news: Value) { let _ = self.app.emit_to(self.label.as_str(), "chooser", news); }
    fn shape(&self, w: f64, h: f64, below: f64) {
        let Some((window, own)) = self.window() else { return };
        let base = if self.owner != 0 { self.owner } else { self.hwnd };
        let Some((free, k)) = screen(HWND(base as _)) else { return };
        let now = dialogs::stands(base).unwrap_or(free);
        // The first time over the program; later it grows where it is, also when the person has moved it.
        let was = std::mem::replace(&mut *lock(&self.below), below);
        let last = lock(&self.over).replace(now).and_then(|_| windows_ui::client(own)).map(|c| without_air(Rect { h: c.h - px(was, k), ..c }, k));
        let to = with_air(spot(now, free, (px(w, k), px(h, k)), last), k);
        let to = Rect { h: to.h + px(below, k), ..to };
        // On a screen with another scale Windows changes the size once more.
        for _ in 0..2 { if windows_ui::client(own) != Some(to) { windows_ui::place(&window, to); } }
    }
    fn appear(&self, question: i64) {
        let Some((_, h)) = self.window() else { return };
        let wanted = question == 0 && self.wanted();
        // Right under the hidden window: over the program and not over others.
        if !wanted { self.under(if question != 0 { question } else { self.hwnd }); }
        windows_ui::attribute(h, DWMWA_CLOAK, BOOL::from(false));
        if wanted { self.focus(); }
    }
    fn under(&self, over: i64) { if let Some((_, h)) = self.window() { let _ = unsafe { SetWindowPos(h, Some(HWND(over as _)), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) }; } }
    fn beside(&self) {
        let Some((_, h)) = self.window() else { return };
        let (mut at, mut steps) = (h, 0);
        // The order may change while we go through it, so this ends after a while whatever happens.
        while let Some(over) = unsafe { GetWindow(at, GW_HWNDPREV) }.ok().filter(|_| steps < 2000) {
            (at, steps) = (over, steps + 1);
            if at.0 as i64 == self.hwnd { if steps > 1 { self.under(self.hwnd); } return; }
        }
    }
    fn show(&self, on: bool) { if let Some((_, h)) = self.window() { let _ = unsafe { ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE }) }; } }
    fn follow(&self) {
        let (Some((window, h)), Some(now)) = (self.window(), dialogs::stands(self.owner)) else { return };
        let mut over = lock(&self.over);
        let Some(was) = over.as_mut().map(|o| std::mem::replace(o, now)) else { return };
        // As far as the program moved, or its middle when it has another size. The person may have moved the panel itself: that stays.
        let (dx, dy) = (now.x + now.w / 2 - was.x - was.w / 2, now.y - was.y);
        if let Some(c) = windows_ui::client(h).filter(|_| (dx, dy) != (0, 0)) { windows_ui::place(&window, Rect { x: c.x + dx, y: c.y + dy, ..c }); }
    }
    fn focus(&self) { if let Some((_, h)) = self.window() { vt_win::focus_window(h.0 as i64); } }
    fn in_front(&self) -> bool { self.window().is_some_and(|(_, h)| h == unsafe { GetForegroundWindow() }) }
}

// ---------- for the page ----------
/// So long a page waits for the program behind it.
const PATIENCE: Duration = Duration::from_secs(8);
/// Gives a word to the one who looks after this panel, and waits for what comes back.
async fn say<T: Send + 'static>(window: WebviewWindow, word: impl FnOnce(Reply<T>) -> Word + Send + 'static) -> Result<T, String> {
    run(move || {
        let (tx, rx) = channel();
        if !send(window.label(), word(tx)) { return Err("This panel is closed.".into()); }
        rx.recv_timeout(PATIENCE).unwrap_or_else(|_| Err("The program does not answer.".into()))
    }).await
}

/// { kind: open | save | folder, title, button, types, at, name, folder, several, more, program }, as soon as Windows' window was read.
#[tauri::command]
pub async fn chooser_start(window: WebviewWindow) -> Result<Value, String> {
    run(move || {
        let until = Instant::now() + COMES + READS + LATE;
        while Instant::now() < until {
            match lock(&ALL).iter().find(|p| p.label == window.label()) {
                Some(p) => if let Some(s) = &p.start { return Ok(s.clone()); },
                None => break,
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err("This panel is closed.".into())
    }).await
}
/// Css px of the sheet, whenever the page changes it. `below`: clear room under it, while a menu is longer than the sheet.
#[tauri::command]
pub async fn chooser_shape(window: WebviewWindow, w: f64, h: f64, below: f64) -> Result<(), String> {
    if !(w.is_finite() && h.is_finite() && w >= 100.0 && h >= 60.0 && (0.0..=1000.0).contains(&below)) { return Err("That is not a size.".into()); }
    say(window, move |done| Word::Shape(w.min(4000.0), h.min(4000.0), below, done)).await
}
#[tauri::command]
pub fn chooser_drawn(window: WebviewWindow) { send(window.label(), Word::Drawn); }
/// Another type in Save, for this name, or without one for that of Windows' window. Comes back with the name as that shows it now.
#[tauri::command]
pub async fn chooser_type(window: WebviewWindow, at: usize, name: Option<String>) -> Result<String, String> { say(window, move |done| Word::Type(at, name, done)).await }
/// Full paths for the program, and the number of the type. `exact`: this file and no other, else Windows may add an ending as when it is typed there. The window closes when the program has taken them; a question of Windows may come first.
#[tauri::command]
pub async fn chooser_answer(window: WebviewWindow, paths: Vec<String>, at: Option<usize>, exact: bool) -> Result<(), String> {
    if paths.iter().any(|p| finder::is_list(p)) { return Err("The program cannot take this one.".into()); }
    say(window, move |done| Word::Answer(paths, at, exact, done)).await
}
/// Save, with the name that Windows' window has, into this folder. `name`: how that shows it; Windows may hide the ending, which only its window knows.
#[tauri::command]
pub async fn chooser_keep(window: WebviewWindow, folder: String, name: String) -> Result<(), String> {
    if finder::is_list(&folder) { return Err("Files cannot be put here.".into()); }
    say(window, move |done| Word::Keep(folder, name, done)).await
}
#[tauri::command]
pub async fn chooser_cancel(window: WebviewWindow) -> Result<(), String> { say(window, Word::Cancel).await }
/// Windows' own window again, there and with this name, or without one with its own.
#[tauri::command]
pub fn chooser_windows(window: WebviewWindow, folder: Option<String>, name: Option<String>, at: Option<usize>) -> Result<(), String> {
    if send(window.label(), Word::Windows(folder, name, at)) { Ok(()) } else { Err(plain(String::new(), "This panel is closed.")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use windows::Win32::Foundation::HANDLE;

    #[path = "../../../../crates/vt-win/examples/common/endings.rs"]
    mod endings;

    const MS: fn(u64) -> Duration = Duration::from_millis;
    /// A window of another program and our panel, both without Windows. `did`: what was asked of them, in order.
    #[derive(Default)]
    struct Fake { gone: bool, name: Option<String>, lost: bool, unseen: bool, up: Option<bool>, asks: bool, front: bool, folder: Option<String>, no: bool, did: Vec<String> }
    #[derive(Clone, Default)]
    struct Stage(Arc<Mutex<Fake>>);
    impl Stage {
        fn with<T>(&self, f: impl FnOnce(&mut Fake) -> T) -> T { f(&mut lock(&self.0)) }
        fn did(&self, what: impl Into<String>) { self.with(|f| f.did.push(what.into())); }
        fn took(&self) -> Vec<String> { self.with(|f| std::mem::take(&mut f.did)) }
    }
    impl Theirs for Stage {
        fn is_there(&self) -> bool { self.with(|f| !f.gone) }
        fn is_up(&self) -> bool { self.with(|f| f.up.unwrap_or(true)) }
        fn is_asking(&self) -> bool { self.with(|f| f.asks) }
        fn folder(&self) -> Option<String> { self.with(|f| f.folder.clone()) }
        fn name(&self) -> Option<String> { self.with(|f| f.name.clone().or(Some("a".into()))) }
        fn choose_type(&self, at: usize, name: Option<&str>) -> Result<String, String> { self.did(format!("type {at}")); Ok(name.unwrap_or("own.png").replace("png", "jpg")) }
        fn keep(&self, folder: &str, name: &str) -> Result<bool, String> { self.did(format!("keep {folder} {name}")); Ok(!self.with(|f| f.lost)) }
        fn answer(&self, paths: &[String], at: Option<usize>, exact: bool) -> Result<(), String> { self.did(format!("answer {}{} {at:?}", if exact { "exactly " } else { "" }, paths.join("|"))); if self.with(|f| f.no) { Err("No.".into()) } else { Ok(()) } }
        fn cancel(&self) -> Result<(), String> { self.did("cancel"); Ok(()) }
        fn bring(&self, folder: Option<&str>, name: Option<&str>, at: Option<usize>) { self.did(format!("bring {folder:?} {name:?} {at:?}")); }
        fn question(&self, hint: i64) -> i64 { if self.with(|f| f.unseen) { 0 } else if hint != 0 { hint } else { 9 } }
        fn front(&self, question: i64) { self.did(format!("question {question} in front")); }
        fn free(&self) { self.did("free"); }
        fn loosen(&self) { self.did("loosen"); }
        fn hush(&self) { self.did("hush"); }
    }
    impl Ours for Stage {
        fn tell(&self, news: Value) { self.did(news.to_string()); }
        fn shape(&self, w: f64, h: f64, _: f64) { self.did(format!("shape {w}x{h}")); }
        fn appear(&self, question: i64) { self.did(if question == 0 { "appear".into() } else { format!("appear under {question}") }); if question == 0 { self.with(|f| f.front = true); } }
        fn under(&self, question: i64) { self.did(format!("under {question}")); }
        fn show(&self, on: bool) { self.did(if on { "show" } else { "hide" }); }
        fn follow(&self) { self.did("follow"); }
        fn beside(&self) { self.did("beside"); }
        fn focus(&self) { self.did("focus"); self.with(|f| f.front = true); }
        fn in_front(&self) -> bool { self.with(|f| f.front) }
    }
    struct Run { stage: Stage, to: Sender<Word>, end: std::thread::JoinHandle<End> }
    fn run(limit: u64, set: impl FnOnce(&mut Fake)) -> Run {
        let (stage, (to, words)) = (Stage::default(), channel());
        stage.with(set);
        let (theirs, ours) = (stage.clone(), stage.clone());
        Run { stage, to, end: std::thread::spawn(move || serve(&theirs, &ours, &words, MS(limit), Some("C:\\A".into()), "a")) }
    }
    impl Run {
        fn say(&self, w: Word) -> &Run { self.to.send(w).unwrap(); self }
        /// All that was done until nothing more comes.
        fn did(&self) -> Vec<String> { std::thread::sleep(MS(150)); self.stage.took() }
        fn drawn(&self) { self.say(Word::Drawn); assert_eq!(self.did(), ["{\"several\":false,\"waits\":false}", "appear", "free"]); }
    }
    fn none<T>() -> Reply<T> { channel().0 }

    #[test]
    fn a_panel_that_does_not_come_in_time_gives_the_window_back() {
        let began = Instant::now();
        let r = run(400, |_| {});
        r.say(Word::Shape(800.0, 500.0, 0.0, none())).say(Word::News(News::Moved)); // busy, but not drawn
        assert!(matches!(r.end.join().unwrap(), End::Back(w) if w.contains("in time")));
        assert!((MS(400)..MS(900)).contains(&began.elapsed()), "{:?}", began.elapsed());
        // Its window was not made, or its page has ended, before and after it was seen.
        for drawn in [false, true] {
            let r = run(5000, |_| {});
            if drawn { r.drawn(); }
            let began = Instant::now();
            r.say(Word::Gone);
            assert_eq!(r.end.join().unwrap(), End::Back("the panel is gone"));
            assert!(began.elapsed() < MS(500));
        }
        // Mac_into_pc ends. And whoever speaks for the panel is gone without a word.
        let r = run(5000, |_| {});
        r.say(Word::End);
        assert_eq!(r.end.join().unwrap(), End::Back(""));
        let Run { to, end, .. } = run(5000, |_| {});
        drop(to);
        assert!(matches!(end.join().unwrap(), End::Back(_)));
    }

    #[test]
    fn an_answer_goes_to_the_program_and_its_end_closes_ours() {
        let r = run(5000, |_| {});
        r.drawn();
        let (tx, rx) = channel();
        r.say(Word::Answer(vec!["C:\\a.txt".into(), "C:\\b.txt".into()], Some(1), false, tx));
        assert_eq!(rx.recv_timeout(MS(2000)).unwrap(), Ok(()));
        assert_eq!(r.did(), ["answer C:\\a.txt|C:\\b.txt Some(1)"]);
        r.stage.with(|f| f.gone = true);
        r.say(Word::News(News::Changed));
        assert_eq!(r.end.join().unwrap(), End::Done);
        // The program ended and Windows said nothing: seen within a second or so.
        let r = run(5000, |_| {});
        r.drawn();
        r.stage.with(|f| f.gone = true);
        let began = Instant::now();
        assert_eq!(r.end.join().unwrap(), End::Done);
        assert!(began.elapsed() < MS(1500));
        let r = run(5000, |_| {});
        r.drawn();
        r.say(Word::Cancel(none()));
        assert_eq!(r.did(), ["cancel"]);
        r.stage.with(|f| f.gone = true);
        assert_eq!(r.end.join().unwrap(), End::Done);
    }

    #[test]
    fn a_question_of_windows_is_never_answered_and_ours_waits_for_it() {
        let r = run(5000, |_| {});
        r.drawn();
        r.say(Word::Answer(vec!["C:\\old.txt".into()], None, true, none()));
        r.did();
        r.stage.with(|f| f.asks = true);
        r.say(Word::News(News::Question(7)));
        assert_eq!(r.did(), ["{\"waits\":true}", "under 7", "question 7 in front"]);
        std::thread::sleep(THINKS + MS(300));
        assert_eq!(r.did(), [""; 0], "it waits as long as it takes");
        // A click on the program brings the question, not our panel.
        r.say(Word::News(News::Front));
        assert_eq!(r.did(), ["under 7", "question 7 in front"]);
        // Nor does the panel keep the keys when somebody clicks it.
        r.say(Word::Focused);
        assert_eq!(r.did(), ["under 7", "question 7 in front"]);
        r.stage.with(|f| (f.asks, f.front) = (false, false));
        r.say(Word::News(News::Changed));
        assert_eq!(r.did(), ["{\"waits\":false}", "focus"], "\"No\": the panel goes on");
        r.say(Word::End);
        let _ = r.end.join();
    }

    /// Windows switches its window off, and the question comes up a good while later.
    #[test]
    fn a_question_that_is_late_comes_to_the_front_all_the_same() {
        let r = run(5000, |f| f.unseen = true);
        r.drawn();
        r.stage.with(|f| f.asks = true);
        r.say(Word::News(News::Changed));
        assert_eq!(r.did(), ["{\"waits\":true}"], "there is nothing to be seen yet");
        r.stage.with(|f| f.unseen = false);
        r.say(Word::News(News::Question(7)));
        assert_eq!(r.did(), ["under 7", "question 7 in front"]);
        // Nobody told us: it is looked for.
        r.stage.with(|f| (f.asks, f.front) = (false, false));
        r.say(Word::News(News::Changed));
        r.did();
        r.stage.with(|f| (f.asks, f.unseen) = (true, true));
        r.say(Word::News(News::Changed));
        r.did();
        r.stage.with(|f| f.unseen = false);
        assert_eq!(r.did(), ["under 9", "question 9 in front"]);
        r.say(Word::End);
        let _ = r.end.join();
    }

    #[test]
    fn a_program_that_thinks_gives_the_panel_back_after_a_while() {
        let r = run(5000, |f| f.folder = Some("C:\\A".into()));
        r.drawn();
        r.say(Word::Answer(vec!["C:\\A\\link.lnk".into()], None, false, none()));
        assert_eq!(r.did(), ["answer C:\\A\\link.lnk None"]);
        r.stage.with(|f| f.folder = Some("D:\\Other".into()));
        std::thread::sleep(THINKS);
        assert_eq!(r.did(), ["{\"folder\":\"D:\\\\Other\",\"waits\":false}"], "a shortcut to a folder led there");
        // One that refuses says why at once, and nothing waits.
        r.stage.with(|f| f.no = true);
        let (tx, rx) = channel();
        r.say(Word::Answer(vec!["C:\\a.txt".into()], None, false, tx));
        assert_eq!(rx.recv_timeout(MS(2000)).unwrap(), Err("No.".into()));
        r.did();
        std::thread::sleep(THINKS);
        assert_eq!(r.did(), [""; 0]);
        r.say(Word::End);
        let _ = r.end.join();
    }

    #[test]
    fn it_goes_and_comes_with_the_program() {
        let r = run(5000, |_| {});
        r.drawn();
        r.say(Word::News(News::Moved));
        assert_eq!(r.did(), ["follow"]);
        r.stage.with(|f| (f.up, f.front) = (Some(false), false));
        r.say(Word::News(News::Changed)).say(Word::News(News::Front));
        assert_eq!(r.did(), ["hide"], "minimised: out of sight, and it takes no keys");
        r.stage.with(|f| f.up = Some(true));
        r.say(Word::News(News::Changed));
        assert_eq!(r.did(), ["show", "focus"]);
        r.say(Word::News(News::Front));
        assert_eq!(r.did(), [""; 0], "it is in front already");
        r.stage.with(|f| f.front = false);
        r.say(Word::News(News::Front));
        assert_eq!(r.did(), ["focus"], "somebody clicked the program");
        r.say(Word::Several(true));
        assert_eq!(r.did(), ["{\"several\":true}"]);
        let (tx, rx) = channel();
        r.say(Word::Type(2, Some("a.png".into()), tx));
        assert_eq!(rx.recv_timeout(MS(2000)).unwrap(), Ok("a.jpg".into()));
        r.did();
        r.say(Word::Windows(Some("C:\\A".into()), Some("so far.txt".into()), Some(1)));
        assert_eq!((r.did(), r.end.join().unwrap()), (vec!["bring Some(\"C:\\\\A\") Some(\"so far.txt\") Some(1)".to_string()], End::Asked));
    }

    #[test]
    fn what_comes_before_the_page_hears_is_told_later_and_no_fight_goes_on_for_ever() {
        let r = run(5000, |f| f.asks = true);
        r.say(Word::Several(true));
        r.did();
        r.say(Word::Drawn);
        assert_eq!(r.did(), ["{\"several\":true,\"waits\":true}", "appear under 9", "under 9", "question 9 in front"], "it comes under the question, without the keys");
        r.say(Word::End);
        let r = run(5000, |_| {});
        r.drawn();
        for _ in 0..FIGHTS { r.say(Word::News(News::Front)); }
        r.did();
        assert!(!r.end.is_finished());
        r.say(Word::News(News::Front));
        assert!(matches!(r.end.join().unwrap(), End::Back(_)));
    }

    #[test]
    fn the_name_of_the_window_goes_as_it_is_or_the_person_sees_it() {
        let r = run(5000, |_| {});
        r.drawn();
        let (tx, rx) = channel();
        r.say(Word::Keep("D:\\B".into(), "report".into(), tx));
        assert_eq!(rx.recv_timeout(MS(2000)).unwrap(), Ok(()));
        assert_eq!(r.did(), ["keep D:\\B report"]);
        r.stage.with(|f| f.lost = true);
        r.say(Word::Keep("D:\\B".into(), "report".into(), none()));
        assert!(matches!(r.end.join().unwrap(), End::Back(w) if w.contains("name")), "another file might be written");
    }

    #[test]
    fn who_types_before_the_panel_is_there_loses_nothing_and_saves_nothing() {
        let r = run(5000, |f| f.name = Some("Pl".into()));
        r.say(Word::Drawn);
        assert_eq!(r.did(), ["{\"several\":false,\"waits\":false}", "appear", "{\"typed\":\"Pl\"}", "free"], "the button works only when the panel has the keys");
        r.say(Word::End);
        let _ = r.end.join();
        // Another program is in front: the keys are not ours yet.
        let r = run(5000, |_| {});
        r.say(Word::Drawn);
        std::thread::sleep(MS(20));
        r.stage.with(|f| f.front = false);
        assert_eq!(r.did(), ["{\"several\":false,\"waits\":false}", "appear", "loosen"], "a click on the program has to bring something up");
        r.say(Word::News(News::Raised));
        assert_eq!(r.did(), ["hush", "beside"]);
        r.say(Word::News(News::Front));
        assert_eq!(r.did(), ["hush", "focus", "free"], "and that is the panel, before anybody can press there");
        // Once more, and something is chosen in it before it is in front.
        r.say(Word::End);
        let _ = r.end.join();
        let r = run(5000, |_| {});
        r.say(Word::Drawn);
        std::thread::sleep(MS(20));
        r.stage.with(|f| f.front = false);
        r.did();
        r.say(Word::Cancel(none()));
        assert_eq!(r.did(), ["free", "cancel"]);
        r.say(Word::End);
        let _ = r.end.join();
    }

    #[test]
    fn where_the_panel_stands() {
        let free = Rect { x: 0, y: 34, w: 1707, h: 960 };
        let over = Rect { x: 300, y: 100, w: 1000, h: 800 };
        let first = spot(over, free, (800, 500), None);
        assert_eq!(first, Rect { x: 400, y: 220, w: 800, h: 500 });
        assert!(first.y + 250 < over.y + 400, "a little above the middle");
        let small = spot(over, free, (440, 200), Some(first));
        assert_eq!((small.x + 220, small.y), (first.x + 400, first.y), "it folds around its middle, and its upper edge stays");
        assert_eq!(spot(Rect { x: 1500, y: 900, w: 300, h: 200 }, free, (800, 500), None), Rect { x: 907, y: 494, w: 800, h: 500 }, "whole on the screen");
        assert_eq!(spot(over, Rect { x: -900, y: 0, w: 600, h: 400 }, (800, 500), None), Rect { x: -900, y: 0, w: 600, h: 400 });
        for k in [1.0, 1.25, 1.5, 2.0] { assert_eq!(without_air(with_air(first, k), k), first); }
        // The page leaves the same room for the shadow.
        let css = include_str!("../../ui/chooser.css");
        assert!(css.contains(&format!("padding: {}px {}px {}px;", AIR.1, AIR.0, AIR.2)));
        assert!(css.contains(&format!("calc(var(--wx, 0px) - {}px) calc(var(--wy, 0px) - {}px)", AIR.0, AIR.1)));
    }

    #[test]
    fn a_panel_is_known_by_its_name_and_the_words_are_short() {
        assert!(is_panel("chooser-1") && !is_panel("finder-1") && !is_panel("chooser"));
        assert!(!send("chooser-0", Word::Drawn));
        let text = include_str!("dialogs.rs").split("mod tests {").next().unwrap();
        for said in text.match_indices("Err(\"").filter_map(|(i, _)| text[i + 5..].split('"').next()).filter(|s| !s.is_empty()) {
            assert_eq!(plain(said.into(), ""), said);
        }
        // Names and paths are nobody's business.
        for line in text.lines().filter(|l| l.contains("log(")) { for word in ["path", "folder", "name", "title"] { assert!(!line.contains(&format!("{{{word}")), "{line}"); } }
    }

    /// The whole way with a real browser and a real window of another program: SP/crew/panels/live.py starts it, on a desktop that nobody sees.
    /// LIVE_DIR: an empty folder. LIVE_JS: what to do in the panel once it stands. Ends by itself.
    #[test]
    #[ignore = "opens windows: only on a desktop that nobody sees"]
    fn the_whole_way() {
        use windows::Win32::System::{StationsAndDesktops::{GetThreadDesktop, GetUserObjectInformationW, UOI_NAME}, Threading::GetCurrentThreadId};
        let mut name = [0u16; 100];
        unsafe { GetUserObjectInformationW(HANDLE(GetThreadDesktop(GetCurrentThreadId()).unwrap().0), UOI_NAME, Some(name.as_mut_ptr().cast()), 200, None) }.unwrap();
        assert!(String::from_utf16_lossy(&name).starts_with("vtdlg"), "never on the visible desktop");
        if std::env::var("LIVE_ENDINGS").is_ok() { endings::show(); } // as on a PC that shows them
        let dir = std::path::PathBuf::from(std::env::var("LIVE_DIR").unwrap());
        let js = std::env::var("LIVE_JS").unwrap_or_default();
        let engine = vt_search::Engine::open(&dir, Vec::new());
        let state = AppState::new(true, dir.clone(), settings::Settings { welcomed: true, ..Default::default() }, engine, vt_win::primary_monitor());
        let note = move |what: String| { use std::io::Write; let _ = writeln!(std::fs::OpenOptions::new().create(true).append(true).open(dir.join("live.log")).unwrap(), "{what}"); };
        let app = tauri::Builder::default().any_thread().manage(state)
            .register_asynchronous_uri_scheme_protocol("vt", crate::protocol::handle)
            .invoke_handler(tauri::generate_handler![super::chooser_start, super::chooser_shape, super::chooser_drawn, super::chooser_type, super::chooser_answer, super::chooser_keep, super::chooser_cancel, super::chooser_windows,
                crate::commands::get_settings, crate::commands::look, finder::folder_list, finder::folder_find, finder::folder_places, finder::folder_watch, finder::file_info, crate::tags::tags_get])
            .on_window_event(windows_ui::on_event)
            .setup(move |app| {
                let app = app.handle().clone();
                let heard = app.clone();
                std::mem::forget(dialogs::start(move |h| super::heard(&heard, h))?);
                note("listens".into());
                aside(move || {
                    let mut done = Vec::new();
                    let until = Instant::now() + Duration::from_secs(25);
                    while Instant::now() < until {
                        for (label, w) in app.webview_windows() {
                            if done.contains(&label) || !lock(&ALL).iter().any(|p| p.label == label && p.start.is_some()) { continue; }
                            let ask = |js: &str| { let (tx, rx) = channel(); let _ = w.eval_with_callback(js, move |a| { let _ = tx.send(a); }); rx.recv_timeout(MS(3000)).unwrap_or_default() };
                            if ask("!!document.getElementById('ok')?.textContent && !document.documentElement.dataset.live") != "true" { continue; }
                            std::thread::sleep(MS(700));
                            done.push(label);
                            note(format!("page says {}", ask(&js)));
                        }
                        std::thread::sleep(MS(20));
                    }
                    app.exit(0);
                });
                Ok(())
            })
            .build(crate::context()).unwrap();
        app.run(|_, e| if let tauri::RunEvent::ExitRequested { code: None, api, .. } = e { api.prevent_exit(); });
    }
}
