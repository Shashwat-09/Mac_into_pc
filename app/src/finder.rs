//! Our Finder: its windows and what its pages can ask for. The work with files is in vt-files (folder, places, ops).
use crate::{commands::run, native::held, small, state::{self, lock, AppState}, tags, windows_ui};
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicBool, AtomicU64, Ordering::SeqCst}, mpsc, Arc, Condvar, LazyLock, Mutex},
    time::{Duration, Instant},
};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, WebviewWindow};
use vt_files::{details::{self, Count}, folder::{self, Entry, Folder, Watch}, ops::{self, Choice, Clash, How, Info, Talk, Task, What}, places::Places};
use windows::core::{w, GUID};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, PROPERTYKEY, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::{DefSubclassProc, PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow}, SHStrDupW, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetTopWindow, GetWindow, GetWindowLongPtrW, IsIconic, IsWindowVisible, PeekMessageW, PostMessageW, RegisterWindowMessageW, GWL_EXSTYLE, GW_HWNDNEXT, MSG,
    PM_REMOVE, SIZE_MINIMIZED, SIZE_RESTORED, WM_DESTROY, WM_SIZE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
};

const SAFE: &str = "This is a safe run: files are only shown, not changed.";

/// What we know about one window of the Finder.
#[derive(Default)]
struct Win {
    /// The folder it shows, at first the one it opened with.
    path: String,
    select: Option<String>,
    /// One for each folder it shows: the columns, too.
    watches: Vec<Seen>,
    /// The last wish for watches and the last search: an older one that ends later does not count.
    watch_turn: u64,
    find_turn: u64,
    /// Files that hang over it. Windows names them only when they arrive.
    over: Vec<String>,
    last_over: Option<(f64, f64, bool, &'static str)>,
}
struct Seen { path: String, _watch: Watch }
/// By label.
static WINS: Mutex<BTreeMap<String, Win>> = Mutex::new(BTreeMap::new());
fn turn() -> u64 { static TURN: AtomicU64 = AtomicU64::new(1); TURN.fetch_add(1, SeqCst) }

// ---------- places that do not answer ----------
/// A dead network drive can hold a thread for minutes. No more than `most` threads wait at once.
struct Slots { busy: Mutex<usize>, freed: Condvar, most: usize }
impl Slots {
    const fn new(most: usize) -> Slots { Slots { busy: Mutex::new(0), freed: Condvar::new(), most } }
    #[cfg(test)]
    fn ask<T: Send + 'static>(&'static self, limit: Duration, work: impl FnOnce() -> T + Send + 'static) -> Option<T> { self.ask_going(limit, |_| work()) }
    /// None when there is no answer in time. The thread then ends by itself, whenever Windows lets it. Work with many steps calls
    /// what it is given after each: the limit is for a standstill, not for all of it.
    fn ask_going<T: Send + 'static>(&'static self, limit: Duration, work: impl FnOnce(&dyn Fn()) -> T + Send + 'static) -> Option<T> {
        let last = Arc::new(Mutex::new(Instant::now()));
        let left = |last: &Mutex<Instant>| limit.saturating_sub(lock(last).elapsed());
        let (mut busy, late) = self.freed.wait_timeout_while(lock(&self.busy), left(&last), |n| *n >= self.most).unwrap_or_else(|e| e.into_inner());
        if late.timed_out() { return None; }
        *busy += 1;
        drop(busy);
        let (tx, rx) = mpsc::channel();
        let step = last.clone();
        let started = std::thread::Builder::new().name("mac_into_pc finder".into()).spawn(move || {
            let answer = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&|| *lock(&step) = Instant::now())));
            *lock(&self.busy) -= 1;
            self.freed.notify_one();
            let _ = tx.send(answer);
        });
        if started.is_err() { *lock(&self.busy) -= 1; return None; }
        loop {
            let wait = left(&last);
            match rx.recv_timeout(wait) {
                Ok(answer) => return answer.ok(),
                Err(mpsc::RecvTimeoutError::Timeout) if !left(&last).is_zero() => {} // it has gone on
                Err(_) => return None,
            }
        }
    }
}
static FAR: Slots = Slots::new(4);
static NEAR: Slots = Slots::new(32);
const PATIENCE: Duration = Duration::from_secs(8);

fn is_far(path: &str) -> bool { !folder::is_special(path) && folder::is_far(&folder::clean(path)) }
pub fn in_time<T: Send + 'static>(path: &str, work: impl FnOnce() -> T + Send + 'static) -> Result<T, String> { in_time_going(path, |_| work()) }
fn in_time_going<T: Send + 'static>(path: &str, work: impl FnOnce(&dyn Fn()) -> T + Send + 'static) -> Result<T, String> {
    if is_far(path) { FAR.ask_going(PATIENCE, work).ok_or_else(|| "This network place does not answer. Try again later.".into()) }
    else { NEAR.ask_going(PATIENCE, work).ok_or_else(|| "This place does not answer. Try again.".into()) }
}
/// The one of these paths that may keep us waiting.
pub fn slowest<'a>(paths: impl Iterator<Item = &'a String> + Clone) -> String { paths.clone().find(|p| is_far(p)).or_else(|| paths.clone().next()).cloned().unwrap_or_default() }

// ---------- watching folders ----------
const WATCH_MOST: usize = 17; // the folder and as many as the page may have open in its list
/// "c:\\", "\\\\server\\share\\", or nothing for our own places.
fn drive_of(path: &str) -> String { if folder::is_special(path) { String::new() } else { folder::clean(path).ancestors().last().map(|r| r.to_string_lossy().to_lowercase()).unwrap_or_default() } }

/// The watches for these folders, and the name of `main`. One thread for each drive or share: a dead one holds up neither the
/// others nor more than that thread. What comes too late ends by itself.
fn watches(app: &AppHandle, label: &str, main: Option<&str>, paths: Vec<String>) -> (Result<String, String>, Vec<Seen>) {
    let mut drives: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for p in paths { drives.entry(drive_of(&p)).or_default().push(p); }
    let asked: Vec<_> = drives.into_values().map(|paths| {
        let (app, label, main) = (app.clone(), label.to_string(), main.map(str::to_string).filter(|m| paths.contains(m)));
        let has_main = main.is_some();
        (has_main, std::thread::spawn(move || in_time(&paths[0].clone(), move || {
            let seen = paths.into_iter().filter_map(|path| {
                let (app, to, said) = (app.clone(), label.clone(), json!({ "path": path }));
                let watch = folder::watch(&path, move || { let _ = app.emit_to(to.as_str(), "folder-changed", &said); })?;
                Some(Seen { path, _watch: watch })
            }).collect::<Vec<_>>();
            (main.map(|m| folder::name_of(&m)), seen)
        })))
    }).collect();
    let (mut name, mut all) = (Ok("Finder".to_string()), Vec::new());
    for (has_main, thread) in asked {
        match thread.join().unwrap_or_else(|_| Err("This place does not answer. Try again.".into())) {
            Ok((n, seen)) => { if let Some(n) = n { name = Ok(n); } all.extend(seen); }
            Err(e) => if has_main { name = Err(e); },
        }
    }
    (name, all)
}

/// Ends watches on a thread of its own: a dead share may hold it for long. What comes back tells when they have ended.
fn end(old: Vec<Seen>) -> mpsc::Receiver<()> {
    let (tx, rx) = mpsc::channel();
    if !old.is_empty() { crate::background::aside(move || { drop(old); let _ = tx.send(()); }); }
    rx
}

/// Takes the watches of all windows on these drives, does the work, and starts them again when the drives stay.
fn without_watches<T>(app: &AppHandle, drives: &[String], work: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    let drives: Vec<String> = drives.iter().map(|d| drive_of(d)).filter(|d| !d.is_empty()).collect();
    let (mut old, mut wins) = (Vec::new(), Vec::new());
    for (label, win) in lock(&WINS).iter_mut() {
        let (gone, stay): (Vec<Seen>, Vec<Seen>) = std::mem::take(&mut win.watches).into_iter().partition(|s| drives.contains(&drive_of(&s.path)));
        win.watches = stay;
        if !gone.is_empty() { wins.push((label.clone(), win.watch_turn, gone.iter().map(|s| s.path.clone()).collect::<Vec<_>>())); }
        old.extend(gone);
    }
    let _ = end(old).recv_timeout(Duration::from_secs(3)); // an answer or an end
    let done = work();
    for (label, turn, paths) in wins {
        if done.is_err() {
            let new = watches(app, &label, None, paths.clone()).1;
            let mut all = lock(&WINS);
            match all.get_mut(&label).filter(|w| w.watch_turn == turn) { Some(w) => w.watches.extend(new), None => { drop(all); end(new); } }
        }
        // Nobody listened meanwhile, or the drive is gone.
        for p in paths { let _ = app.emit_to(label.as_str(), "folder-changed", json!({ "path": p })); }
    }
    done
}

// ---------- windows ----------
/// Folder to show, the file to choose in it, and the title.
fn start(path: Option<&str>) -> Result<(String, Option<String>, String), String> {
    let path = path.map(str::trim_start).filter(|p| !p.is_empty()).unwrap_or(folder::RECENTS).to_string();
    in_time(&path.clone(), move || {
        if folder::is_special(&path) { let name = folder::name_of(&path); return Ok((path, None, name)); }
        let p = folder::full(&path)?;
        let text = |p: &Path| p.to_string_lossy().into_owned();
        let meta = std::fs::metadata(folder::verb(&p)).map_err(|_| "This item is not there any more.")?;
        let (dir, select) = if meta.is_dir() { (text(&p), None) } else { (p.parent().map(text).unwrap_or_default(), Some(text(&p))) };
        let name = folder::name_of(&dir);
        Ok((dir, select, name))
    })?
}

/// Opens a new window. `path`: a folder, a file (its folder with the file chosen), `mac_into_pc:recents|computer|trash`, or none for the start folder.
pub fn open(app: &AppHandle, path: Option<&str>) -> Result<(), String> {
    let (path, select, name) = start(path)?;
    let window = windows_ui::open_finder(app)?;
    lock(&WINS).insert(window.label().into(), Win { path, select, ..Win::default() }); // its page waits for this in finder_start
    if app.get_webview_window(window.label()).is_none() { closed(window.label()); return Err("That window was closed again.".into()); }
    let _ = window.set_title(&name);
    let w = window.clone();
    let _ = window.run_on_main_thread(move || {
        let Some(h) = windows_ui::hwnd(&w) else { return };
        if !unsafe { SetWindowSubclass(h, Some(finder_proc), 7, 0) }.as_bool() { state::log("a Finder window cannot drag files"); }
        crate::drops::listen(&w, h, dropped, shows);
        app_id(h, true); // a button of its own in the taskbar, apart from the other windows of Mac_into_pc
    });
    Ok(())
}

/// Windows wants the id taken off again before the window goes.
fn app_id(h: HWND, on: bool) {
    const APP_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
    let set = || unsafe {
        let store: IPropertyStore = SHGetPropertyStoreForWindow(h)?;
        let value = if on {
            // The value frees its text itself.
            let text = PROPVARIANT_0_0_0 { pwszVal: SHStrDupW(w!("MacIntoPc.Finder"))? };
            PROPVARIANT { Anonymous: PROPVARIANT_0 { Anonymous: std::mem::ManuallyDrop::new(PROPVARIANT_0_0 { vt: VT_LPWSTR, Anonymous: text, ..Default::default() }) } }
        } else { PROPVARIANT::default() };
        store.SetValue(&APP_ID, &value)?;
        store.Commit()
    };
    if let Err(e) = set() { state::log(&format!("the id of a Finder window: {e}")); }
}

/// A panel for Open or Save (dialogs.rs) shows folders as well: it may ask, search and watch like a window of the Finder.
pub fn lend(label: &str) { lock(&WINS).insert(label.into(), Win::default()); }
/// A place of ours or an app: nothing that another program could open.
pub fn is_list(path: &str) -> bool { folder::is_special(path) || path.starts_with("shell:") }

/// The window is gone: end its watches.
pub fn closed(label: &str) {
    let gone = lock(&WINS).remove(label);
    // Their threads may be telling this one something right now: waiting for them here would never end.
    if let Some(win) = gone { end(win.watches); }
}

/// The Finder window that is in front of all ordinary windows. The menu bar and its menus do not count: the word comes from there.
fn in_front(app: &AppHandle) -> Option<WebviewWindow> {
    let ours: Vec<(HWND, WebviewWindow)> = app.webview_windows().into_values().filter_map(|w| Some((windows_ui::hwnd(&w)?, w))).collect();
    let mut next = unsafe { GetTopWindow(None) }.ok();
    // The order may change while we go through it, so this ends after a while whatever happens.
    for _ in 0..2000 {
        let h = next?;
        if let Some((_, w)) = ours.iter().find(|(o, w)| *o == h && windows_ui::is_finder(w.label())) {
            if unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() } { return Some(w.clone()); }
        } else if ordinary(h) && !ours.iter().any(|(o, _)| *o == h) { return None; }
        next = unsafe { GetWindow(h, GW_HWNDNEXT) }.ok();
    }
    None
}
fn ordinary(h: HWND) -> bool {
    let mut cloaked = 0u32;
    unsafe {
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
        IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && cloaked == 0
            && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0 | WS_EX_TOPMOST.0) == 0
    }
}

/// A word from the menu bar for the Finder window in front; false when none is in front. Sent to its page as `finder-do`.
pub fn tell(app: &AppHandle, word: &str) -> bool { in_front(app).is_some_and(|w| app.emit_to(w.label(), "finder-do", word).is_ok()) }

// ---------- dragging ----------
/// What the keys say: Ctrl copies and Shift moves, as everywhere in Windows. Without them `ops::act` compares the drives.
fn force(ctrl: bool, shift: bool) -> &'static str { if ctrl { "copy" } else if shift { "move" } else { "" } }
/// The old answer by the folder of the window, for the picture beside the mouse.
pub fn copies(ctrl: bool, shift: bool, files: &[String], here: &str) -> bool {
    let root = |p: &str| folder::clean(p).ancestors().last().map(|r| r.to_string_lossy().to_lowercase());
    ctrl || (!shift && !folder::is_special(here) && !here.is_empty() && files.first().is_some_and(|f| root(f) != root(here)))
}

/// The folder that a window shows.
pub fn shows(_: &AppHandle, label: &str) -> String { lock(&WINS).get(label).map(|w| w.path.clone()).unwrap_or_default() }

/// Files dragged over or dropped on a Finder window (from `drops`). Sent to its page as `finder-drop`.
pub fn dropped(app: &AppHandle, label: &str, event: &DragDropEvent, word: Option<&'static str>) {
    let Some(window) = app.get_webview_window(label) else { return };
    let held = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
    let names = |l: &[std::path::PathBuf]| l.iter().map(|p| p.to_string_lossy().into_owned()).collect::<Vec<_>>();
    let k = window.scale_factor().unwrap_or(1.0);
    let said = {
        let mut wins = lock(&WINS);
        let Some(win) = wins.get_mut(label) else { return };
        let (kind, at) = match event {
            DragDropEvent::Enter { paths, position } => { win.over = names(paths); win.last_over = None; ("over", *position) }
            DragDropEvent::Over { position } => ("over", *position),
            DragDropEvent::Drop { paths, position } => { win.over = names(paths); ("drop", *position) }
            DragDropEvent::Leave => ("leave", Default::default()),
            _ => return,
        };
        let (x, y, force) = (at.x / k, at.y / k, if kind == "leave" { "" } else { word.unwrap_or_else(|| force(held(VK_CONTROL.0), held(VK_SHIFT.0))) });
        let copy = kind != "leave" && copies(force == "copy", force == "move", &win.over, &win.path);
        // Windows repeats itself while the mouse rests.
        if kind == "over" && win.last_over.replace((x, y, copy, force)) == Some((x, y, copy, force)) { return; }
        let paths = if kind == "over" { win.over.clone() } else { win.last_over = None; std::mem::take(&mut win.over) };
        json!({ "kind": kind, "x": x, "y": y, "paths": if kind == "leave" { Vec::new() } else { paths }, "copy": copy, "force": force, "late": crate::drops::late() })
    };
    let _ = window.app_handle().emit_to(label, "finder-drop", said);
}

type Drag = (isize, ops::Cargo, mpsc::Sender<Result<String, String>>);
/// The one drag that waits for the thread of the windows.
static DRAG: Mutex<Option<Drag>> = Mutex::new(None);
static BEGIN_DRAG: LazyLock<u32> = LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("MacIntoPcFinderDrag")) });

/// Dragging holds the thread of the windows until the user lets go, and handles its messages meanwhile. It begins here, in a
/// message of its own, and not in `run_on_main_thread`: inside of that, tao keeps every event back until the end, and our own
/// pages would hear of the files over them only after they were dropped.
unsafe extern "system" fn finder_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    match msg {
        m if m != 0 && m == *BEGIN_DRAG => {
            let mine = lock(&DRAG).take_if(|d| d.0 == h.0 as isize);
            if let Some((_, cargo, tell)) = mine {
                let ended = std::panic::catch_unwind(|| ops::drag(h.0 as i64, &cargo)).unwrap_or_else(|_| Err("Dragging does not work right now.".into()));
                let _ = tell.send(ended);
            }
            return LRESULT(0);
        }
        WM_DESTROY => { crate::drops::end(h); app_id(h, false); }
        _ => {}
    }
    DefSubclassProc(h, msg, wp, lp)
}

fn start_drag(h: HWND, cargo: ops::Cargo) -> Result<String, String> {
    let (tx, rx) = mpsc::channel();
    let id = h.0 as isize;
    *lock(&DRAG) = Some((id, cargo, tx)); // one that never began is forgotten, and its command ends
    unsafe { PostMessageW(Some(HWND(id as *mut c_void)), *BEGIN_DRAG, WPARAM(0), LPARAM(0)) }.map_err(|_| "This window cannot drag files.")?;
    match rx.recv_timeout(Duration::from_secs(2)) {
        Err(mpsc::RecvTimeoutError::Timeout) => {}
        answer => return answer.unwrap_or_else(|_| Ok("none".into())),
    }
    // Two seconds without a beginning: the mouse is somewhere else by now. Once begun, the user has all the time there is.
    if lock(&DRAG).take_if(|d| d.0 == id).is_some() { return Ok("none".into()); }
    rx.recv().unwrap_or_else(|_| Ok("none".into()))
}

// ---------- our windows for copying and for names that are taken ----------
/// What takes less shows nothing.
const QUICK: Duration = Duration::from_millis(700);
const STEP: Duration = Duration::from_millis(200);
/// A window of ours that has not asked for its content by then does not come: Windows takes over.
const LATE: Duration = Duration::from_secs(8);

/// What the work needs of the app. Tests bring their own.
trait Stage: Send + Sync {
    fn open(&self, what: &str, arg: Value) -> Result<(), String>;
    fn is_open(&self, label: &str) -> bool;
    fn close(&self, label: &str);
    fn tell(&self, label: &str, state: Value);
    /// Shows the bar of Windows until `next` has nothing more: how much is done, of how much, and the file.
    fn bar(&self, title: &str, next: &mut dyn FnMut() -> Option<(u64, u64, String)>, stop: &dyn Fn());
}
struct Desk { app: AppHandle, owner: i64 }
impl Stage for Desk {
    fn open(&self, what: &str, arg: Value) -> Result<(), String> { small::open(&self.app, what, arg) }
    fn is_open(&self, label: &str) -> bool { self.app.get_webview_window(label).is_some() }
    fn close(&self, label: &str) { if let Some(w) = self.app.get_webview_window(label) { let _ = w.close(); } }
    fn tell(&self, label: &str, state: Value) { let _ = self.app.emit_to(label, "copy-at", state); }
    fn bar(&self, title: &str, next: &mut dyn FnMut() -> Option<(u64, u64, String)>, stop: &dyn Fn()) { details::windows_bar(self.owner, title, next, stop); }
}

/// One wish of the user, as our windows see it.
struct Work { id: u64, stage: Box<dyn Stage>, now: Mutex<Now>, news: Condvar, stop: AtomicBool, late: Duration, steps: Mutex<Vec<tags::Step>> }
/// `run`: an Undo may have several parts, each with a window of its own.
#[derive(Default)]
struct Now { run: u64, task: Option<Task>, done: u32, of: u32, bytes: Option<u64>, left: Option<u64>, label: Option<String>, ask: Option<Ask> }
struct Ask { id: u64, clash: Clash, label: Option<String>, answer: Option<Choice> }
static WORKS: Mutex<BTreeMap<u64, Arc<Work>>> = Mutex::new(BTreeMap::new());
fn work_of(id: u64) -> Option<Arc<Work>> { lock(&WORKS).get(&id).cloned() }

fn last_name(p: &Path) -> String { p.file_name().map_or_else(|| p.to_string_lossy().into_owned(), |n| n.to_string_lossy().into_owned()) }

impl Now {
    fn state(&self, stops: bool) -> Option<Value> {
        let t = self.task.as_ref()?;
        let first = t.paths.first()?;
        let part = (self.of > 0).then(|| (f64::from(self.done) / f64::from(self.of)).min(1.0));
        Some(json!({ "run": self.run, "verb": t.verb, "path": first, "name": last_name(first), "count": t.paths.len(), "to": t.to.as_deref().map(last_name), "part": part, "bytes": self.bytes, "left": self.left, "stops": stops }))
    }
}
impl Ask {
    fn state(&self) -> Value {
        let c = &self.clash;
        json!({ "path": c.from, "name": last_name(&c.there), "folders": c.is_dir && c.there_is_dir, "newer": c.newer, "moves": c.moves, "more": c.more })
    }
}

impl Work {
    fn start(stage: Box<dyn Stage>, late: Duration) -> Arc<Work> {
        let work = Arc::new(Work { id: turn(), stage, now: Mutex::default(), news: Condvar::new(), stop: AtomicBool::new(false), late, steps: Mutex::default() });
        lock(&WORKS).insert(work.id, work.clone());
        work
    }
    /// Waits so long, or until this part has ended. False: it has.
    fn goes_on(&self, run: u64, wait: Duration) -> bool {
        let on = |n: &mut Now| n.run == run && n.task.is_some();
        let (mut now, _) = self.news.wait_timeout_while(lock(&self.now), wait, |n| on(n)).unwrap_or_else(|e| e.into_inner());
        on(&mut now)
    }
    fn show(self: &Arc<Work>, run: u64) {
        if !self.goes_on(run, QUICK) { return; }
        let opened = self.stage.open("copy", json!({ "work": self.id, "run": run }));
        if let Err(e) = &opened { state::log(&format!("the window for copying: {e}")); }
        // How much it is, for "1.2 GB of 4 GB".
        let (me, paths) = (self.clone(), lock(&self.now).task.as_ref().map(|t| t.paths.clone()).unwrap_or_default());
        crate::background::aside(move || {
            let all = details::count(&paths, false, &mut |_| me.goes_on(run, Duration::ZERO));
            let mut now = lock(&me.now);
            if now.run == run { now.bytes = Some(all.size); }
        });
        let (since, mut pace) = (Instant::now(), Vec::new());
        let mut look = || {
            let mut now = lock(&self.now);
            if now.of > 0 { pace.push((since.elapsed().as_secs_f64(), f64::from(now.done) / f64::from(now.of))); }
            if pace.len() > 60 { pace.remove(0); }
            now.left = seconds_left(&pace);
        };
        let mut ours = opened.is_ok();
        while ours && self.goes_on(run, STEP) {
            look();
            let (label, state) = { let now = lock(&self.now); (now.label.clone(), now.state(self.stop.load(SeqCst))) };
            match label {
                Some(l) if self.stage.is_open(&l) => if let Some(s) = state { self.stage.tell(&l, s); },
                Some(_) => return, // the user has closed it, and the work goes on
                None => ours = since.elapsed() < self.late,
            }
        }
        if ours { return; }
        let title = lock(&self.now).task.as_ref().map_or("Copying", |t| match t.verb { "moved" => "Moving", "put back" => "Putting Back", _ => "Copying" });
        self.stage.bar(title, &mut || {
            if !self.goes_on(run, STEP) { return None; }
            let now = lock(&self.now);
            Some((now.done.into(), now.of.max(1).into(), now.task.as_ref().and_then(|t| t.paths.first()).map(|p| last_name(p)).unwrap_or_default()))
        }, &|| self.stop.store(true, SeqCst));
    }
    /// For the window `label`, which shows it from now on. None: this part has ended.
    fn seen_by(&self, label: &str, run: u64) -> Option<Value> {
        let mut now = lock(&self.now);
        if now.run != run || now.task.is_none() { return None; }
        now.label = Some(label.into());
        now.state(self.stop.load(SeqCst))
    }
    /// The same for a name that is taken. None: nobody waits for an answer any more.
    fn asked_by(&self, label: &str, ask: u64) -> Option<Value> {
        let mut now = lock(&self.now);
        let a = now.ask.as_mut().filter(|a| a.id == ask)?;
        a.label = Some(label.into());
        Some(a.state())
    }
    fn answer(&self, ask: u64, choice: Choice) {
        if let Some(a) = lock(&self.now).ask.as_mut().filter(|a| a.id == ask) { a.answer = Some(choice); }
        self.news.notify_all();
    }
    /// None: our window did not come, so Windows asks.
    fn ask(&self, clash: &Clash) -> Option<Choice> {
        let id = turn();
        lock(&self.now).ask = Some(Ask { id, clash: clash.clone(), label: None, answer: None });
        let since = Instant::now();
        let answer = match self.stage.open("replace", json!({ "work": self.id, "ask": id })) {
            Err(e) => { state::log(&format!("the window for names that are taken: {e}")); None }
            Ok(()) => loop {
                {
                    let (now, _) = self.news.wait_timeout_while(lock(&self.now), STEP, |n| n.ask.as_ref().is_some_and(|a| a.answer.is_none())).unwrap_or_else(|e| e.into_inner());
                    let Some(ask) = &now.ask else { break None };
                    if ask.answer.is_some() { break ask.answer; }
                    if ask.label.is_none() && since.elapsed() > self.late { break None; }
                    // Closed without a word: nothing is done.
                    if ask.label.as_ref().is_some_and(|l| !self.stage.is_open(l)) { break Some(Choice { how: How::Stop, all: false }); }
                }
                breathe();
            },
        };
        lock(&self.now).ask = None;
        answer
    }
}
/// This thread belongs to the shell while it waits: whatever Windows sends it is handled.
fn breathe() {
    let mut m = MSG::default();
    let mut next = || unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() && { DispatchMessageW(&m); true } };
    let _ = (0..100).all(|_| next());
}
/// From the pace of the last seconds. `pace`: when, and which part of the work was done. None: too early to tell.
fn seconds_left(pace: &[(f64, f64)]) -> Option<u64> {
    let (first, last) = (pace.first()?, pace.last()?);
    let (time, part) = (last.0 - first.0, last.1 - first.1);
    (time >= 1.5 && part > 0.0).then(|| ((1.0 - last.1) * time / part).round().clamp(0.0, 1e7) as u64)
}

struct Teller(Arc<Work>);
impl Talk for Teller {
    fn shows(&self) -> bool { true }
    fn begins(&self, task: Task) {
        let run = turn();
        *lock(&self.0.now) = Now { run, task: Some(task), ..Now::default() };
        let work = self.0.clone();
        crate::background::aside(move || work.show(run));
    }
    fn goes(&self, done: u32, of: u32) { let mut now = lock(&self.0.now); (now.done, now.of) = (done, of); }
    fn ends(&self) {
        let label = { let mut now = lock(&self.0.now); now.task = None; now.label.take() };
        self.0.news.notify_all();
        if let Some(l) = label { self.0.stage.close(&l); }
    }
    fn stops(&self) -> bool { self.0.stop.load(SeqCst) }
    fn taken(&self, clash: &Clash) -> Option<Choice> { self.0.ask(clash) }
    fn went(&self, was: &Path, now: Option<&Path>, copy: bool) { lock(&self.0.steps).push(tags::Step { was: was.into(), now: now.map(PathBuf::from), copy }); }
}
/// What `ops::act` does, with our windows for copying and for names that are taken, and the tags go along. For everything of ours that works with files.
/// It ends when all is done, and that may be long after the user was asked. The error is empty when he said stop.
pub fn act(app: &AppHandle, owner: i64, what: What, files: &[String], to: Option<&str>, name: Option<&str>) -> Result<Vec<String>, String> {
    let stay = crate::drops::using(files); // until the end
    if stay.lent() && what == What::Trash { return Err("These files belong to another program. Copy them to a folder first.".into()); }
    // The windows of Get Info first: with the new path they find their tags in the list that comes after it.
    let went = |steps: &[tags::Step]| {
        let all = paths_gone(steps);
        if !all.is_empty() { for (label, _) in app.webview_windows().into_iter().filter(|(l, _)| l.starts_with("small-info-")) { let _ = app.emit_to(label.as_str(), "files-went", &all); } }
        tags::went(app, steps);
    };
    let done = act_on(Box::new(Desk { app: app.clone(), owner }), &went, owner, what, files, to, name);
    if what == What::EmptyTrash && done.is_ok() { tags::forget_trash(app); }
    done
}
/// From which path to which, null for one that is gone for good. A copy leaves the old one where it is.
fn paths_gone(steps: &[tags::Step]) -> Vec<Value> {
    steps.iter().filter(|s| !s.copy).map(|s| json!([s.was.to_string_lossy(), s.now.as_ref().map(|n| n.to_string_lossy())])).collect()
}
fn act_on(stage: Box<dyn Stage>, went: &dyn Fn(&[tags::Step]), owner: i64, what: What, files: &[String], to: Option<&str>, name: Option<&str>) -> Result<Vec<String>, String> {
    let work = Work::start(stage, LATE);
    let teller: Arc<dyn Talk> = Arc::new(Teller(work.clone()));
    let done = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ops::act_told(&teller, owner, what, files, to, name)));
    if done.is_err() { teller.ends(); }
    lock(&WORKS).remove(&work.id);
    went(&std::mem::take(&mut *lock(&work.steps)));
    done.unwrap_or_else(|_| Err("Something went wrong inside Mac_into_pc. Try again.".into()))
}

/// What the window for copying shows, also sent to it as `copy-at` five times a second. Nothing: it has ended.
#[tauri::command]
pub fn copy_state(window: WebviewWindow, work: u64, run: u64) -> Result<Option<Value>, String> {
    only_small(&window)?;
    Ok(work_of(work).and_then(|w| w.seen_by(window.label(), run)))
}
/// The file under way is finished, then it stops.
#[tauri::command]
pub fn copy_stop(window: WebviewWindow, work: u64) -> Result<(), String> { only_small(&window)?; if let Some(w) = work_of(work) { w.stop.store(true, SeqCst); } Ok(()) }
/// The window for copying goes out of the way and into the list of the Finder in the dock, from where it comes back.
/// Closed it could not: the work would go on unseen, and nobody could stop it.
#[tauri::command]
pub async fn copy_hide(window: WebviewWindow, title: String) -> Result<(), String> {
    only_small(&window)?;
    run(move || {
        let (own, (tx, rx)) = (window.clone(), mpsc::channel());
        let set = window.run_on_main_thread(move || {
            let kept = windows_ui::hwnd(&own).is_some_and(|h| {
                let (set, down) = unsafe { (SetWindowSubclass(h, Some(named_proc), 7, 0).as_bool(), IsIconic(h).as_bool()) };
                if set { lock(&AWAY).insert(h.0 as isize, Away { window: own.clone(), down }); app_id(h, true); }
                set
            });
            let _ = tx.send(kept);
        });
        // Without its name it would be in no list.
        if set.is_err() || !rx.recv_timeout(Duration::from_secs(2)).unwrap_or(false) { return Err("This window cannot be hidden.".into()); }
        let title: String = title.chars().filter(|c| !c.is_control()).take(200).collect();
        if !title.is_empty() { let _ = window.set_title(&title); }
        let _ = window.set_skip_taskbar(false);
        window.minimize().map_err(|e| state::plain(e.to_string(), "This window cannot be hidden."))
    })
    .await
}
/// The windows for copying that stand in the list of the Finder. `down`: Windows has minimised it by now.
struct Away { window: WebviewWindow, down: bool }
static AWAY: Mutex<BTreeMap<isize, Away>> = Mutex::new(BTreeMap::new());
/// Whether this WM_SIZE brings it back. It also comes for every other change of size, before it was minimised, too.
fn comes_back(down: &mut bool, size: u32) -> bool {
    match size { SIZE_MINIMIZED => { *down = true; false } SIZE_RESTORED => std::mem::take(down), _ => false }
}
/// While it is away it counts as a window of the Finder. Back on the screen it does not: a click on the Finder in the dock is for its real windows.
unsafe extern "system" fn named_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, _id: usize, _data: usize) -> LRESULT {
    let id = h.0 as isize;
    if msg == WM_DESTROY && lock(&AWAY).remove(&id).is_some() { app_id(h, false); }
    let back = if msg == WM_SIZE {
        let mut all = lock(&AWAY);
        if all.get_mut(&id).is_some_and(|a| comes_back(&mut a.down, wp.0 as u32)) { all.remove(&id) } else { None }
    } else { None };
    // Not in here: Windows may be in the middle of a message that lets nobody call other programs.
    if let Some(Away { window, .. }) = back {
        crate::background::aside(move || {
            let own = window.clone();
            let _ = window.run_on_main_thread(move || {
                let Some(h) = windows_ui::hwnd(&own) else { return };
                if lock(&AWAY).contains_key(&(h.0 as isize)) { return; } // hidden again
                app_id(h, false);
                let _ = own.set_skip_taskbar(true);
            });
        });
    }
    DefSubclassProc(h, msg, wp, lp)
}
/// What the window for a taken name asks. Nothing: nobody waits for an answer any more.
#[tauri::command]
pub fn replace_state(window: WebviewWindow, work: u64, ask: u64) -> Result<Option<Value>, String> {
    only_small(&window)?;
    Ok(work_of(work).and_then(|w| w.asked_by(window.label(), ask)))
}
/// `how`: both | replace | merge | stop.
#[tauri::command]
pub fn replace_answer(window: WebviewWindow, work: u64, ask: u64, how: How, all: bool) -> Result<(), String> {
    only_small(&window)?;
    if let Some(w) = work_of(work) { w.answer(ask, Choice { how, all }); }
    Ok(())
}

// ---------- Get Info ----------
/// `details` of vt-files, and what we remember ourselves: tags, note, app.
#[tauri::command]
pub async fn info(app: AppHandle, path: String) -> Result<Value, String> {
    run(move || {
        let p = path.clone();
        let mut all = serde_json::to_value(in_time(&path, move || details::details(&p))??).map_err(|e| state::plain(e.to_string(), "This item could not be read."))?;
        let mark = tags::of(&app, &path);
        (all["tags"], all["note"], all["app"]) = (json!(mark.tags), json!(mark.note), json!(mark.app));
        Ok(all)
    })
    .await
}
/// What is written in the file, who may use it, and which programs open it.
#[tauri::command]
pub async fn info_more(path: String) -> Result<details::More, String> { run(move || in_time(&path.clone(), move || details::more(&path))?).await }

/// How much is in all of these. Tells its window with `info-count` how far it is, and ends with it or with the next call.
#[tauri::command]
pub async fn info_count(window: WebviewWindow, paths: Vec<String>) -> Result<Count, String> {
    static TURNS: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());
    only_small(&window)?;
    let (label, mine) = (window.label().to_string(), turn());
    lock(&TURNS).insert(label.clone(), mine);
    run(move || {
        let app = window.app_handle();
        let files = paths.iter().map(|p| folder::full(p)).collect::<Result<Vec<_>, _>>()?;
        let all = details::count(&files, true, &mut |c| {
            let on = lock(&TURNS).get(&label) == Some(&mine) && app.get_webview_window(&label).is_some();
            if on { let _ = app.emit_to(label.as_str(), "info-count", c); }
            on
        });
        lock(&TURNS).retain(|l, t| *l != label || *t != mine);
        Ok(all)
    })
    .await
}

fn not_safe(app: &AppHandle) -> Result<(), String> { if app.state::<AppState>().safe { Err(SAFE.into()) } else { Ok(()) } }
/// Locked (read only) and hidden; what is left out stays.
#[tauri::command]
pub async fn info_mark(app: AppHandle, window: WebviewWindow, path: String, locked: Option<bool>, hidden: Option<bool>) -> Result<(), String> {
    only_small(&window)?;
    not_safe(&app)?;
    run(move || in_time(&path.clone(), move || details::mark(&path, locked, hidden))?).await
}
#[tauri::command]
pub async fn info_note(app: AppHandle, window: WebviewWindow, path: String, note: String) -> Result<(), String> { only_small(&window)?; run(move || tags::set_note(&app, &path, &note)).await }
/// From now on our Finder opens this one file with that program (`id` of `info_more`). Empty: with the usual one.
#[tauri::command]
pub async fn info_app(app: AppHandle, window: WebviewWindow, path: String, id: String) -> Result<(), String> { only_small(&window)?; run(move || tags::set_app(&app, &path, &id)).await }
/// The choice of Windows for all files of this kind.
#[tauri::command]
pub async fn info_choose(app: AppHandle, window: WebviewWindow, path: String) -> Result<(), String> {
    only_small(&window)?;
    not_safe(&app)?;
    run(move || details::choose_program(windows_ui::hwnd(&window).map_or(0, |h| h.0 as i64), &path)).await
}

// ---------- commands ----------
fn only_finder(window: &WebviewWindow) -> Result<(), String> { if windows_ui::is_finder(window.label()) { Ok(()) } else { Err("This works only in a window of the Finder.".into()) } }

#[tauri::command]
pub async fn finder_open(app: AppHandle, path: Option<String>) -> Result<(), String> { run(move || open(&app, path.as_deref())).await }

/// What this window should show first: { path, select: path | null }.
#[tauri::command]
pub async fn finder_start(window: WebviewWindow) -> Result<Value, String> {
    run(move || {
        // The page may be quicker than the one who opened it.
        let until = Instant::now() + Duration::from_secs(5);
        loop {
            if let Some(win) = lock(&WINS).get(window.label()) { return Ok(json!({ "path": win.path, "select": win.select })); }
            if Instant::now() > until { return Ok(json!({ "path": folder::RECENTS, "select": null })); }
            std::thread::sleep(Duration::from_millis(15));
        }
    })
    .await
}

/// `what`: minimize | zoom | full | close.
#[tauri::command]
pub async fn finder_window(window: WebviewWindow, what: String) -> Result<(), String> {
    only_finder(&window)?;
    run(move || {
        let full = || window.is_fullscreen().unwrap_or(false);
        match what.as_str() {
            "minimize" => window.minimize(),
            "zoom" if full() => window.set_fullscreen(false),
            "zoom" => if window.is_maximized().unwrap_or(false) { window.unmaximize() } else { window.maximize() },
            "full" => window.set_fullscreen(!full()),
            "close" => window.close(),
            _ => return Err("A window cannot do that.".into()),
        }
        .map_err(|e| state::plain(e.to_string(), "The window did not answer."))
    })
    .await
}

#[tauri::command]
pub async fn folder_list(app: AppHandle, path: String, hidden: bool) -> Result<Folder, String> {
    run(move || {
        let tagged = path.strip_prefix(folder::TAG).map(|tag| Ok::<_, String>((tag.to_string(), tags::with(&app, tag)?))).transpose()?;
        let mut all = in_time(&path.clone(), move || match tagged { Some((name, files)) => Ok(folder::these(&path, &name, files)), None => folder::list(&path, hidden) })??;
        tags::dress(&app, &mut all.items);
        Ok(all)
    })
    .await
}

/// A newer search of the same window ends this one; so does an empty one.
#[tauri::command]
pub async fn folder_find(window: WebviewWindow, path: String, q: String) -> Result<Vec<Entry>, String> {
    let (label, mine) = (window.label().to_string(), turn());
    if let Some(win) = lock(&WINS).get_mut(&label) { win.find_turn = mine; }
    run(move || {
        let mut found = in_time(&path.clone(), move || folder::find(&path, &q, 500, &|| lock(&WINS).get(&label).is_none_or(|w| w.find_turn != mine)))?;
        tags::dress(window.app_handle(), &mut found);
        Ok(found)
    })
    .await
}

#[tauri::command]
pub async fn folder_places() -> Result<Places, String> { run(|| in_time(folder::COMPUTER, vt_files::places::places)).await }

/// Tells this window with `folder-changed` { path } when something in one of the folders changes: `path`, the one it shows, and
/// `also`, the other columns, or folders opened in the list. 17 at most. Every call replaces all of them, and None without others ends them.
#[tauri::command]
pub async fn folder_watch(window: WebviewWindow, path: Option<String>, also: Option<Vec<String>>) -> Result<(), String> {
    let panel = crate::dialogs::is_panel(window.label());
    if !panel { only_finder(&window)?; }
    let (label, mine) = (window.label().to_string(), turn());
    if let Some(w) = lock(&WINS).get_mut(&label) { w.watch_turn = mine; }
    run(move || {
        let (name, new) = watches(window.app_handle(), &label, path.as_deref(), wanted(path.as_ref(), also.unwrap_or_default()));
        let old = {
            let mut wins = lock(&WINS);
            match wins.get_mut(&label) {
                // The old ones end now: until here they missed nothing. Without a path it shows a list of ours like Recents, only the page knows which.
                Some(w) if w.watch_turn == mine => { w.path = path.unwrap_or_default(); std::mem::replace(&mut w.watches, new) }
                _ => { drop(wins); end(new); return Ok(()); }
            }
        };
        end(old);
        let name = name?;
        if !panel { let _ = window.set_title(&name); } // the folder it shows now
        Ok(())
    })
    .await
}
fn wanted(path: Option<&String>, also: Vec<String>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for p in path.cloned().into_iter().chain(also) { if all.len() < WATCH_MOST && !all.contains(&p) { all.push(p); } }
    all
}

#[tauri::command]
pub async fn file_info(path: String) -> Result<Info, String> { run(move || in_time(&path.clone(), move || ops::info(&path))?).await }

/// A folder, or a shortcut to one: it opens in our own Finder and not in Explorer.
fn as_folder(path: &str) -> Option<String> {
    if folder::is_special(path) { return Some(path.into()); }
    if path.starts_with("shell:") { return None; }
    let p = folder::full(path).ok()?;
    if folder::is_dir(path) { return Some(path.into()); }
    if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) { return None; }
    folder::target(&p).filter(|t| t.is_dir()).map(|t| t.to_string_lossy().into_owned())
}

fn may_act(label: &str) -> bool { windows_ui::is_finder(label) || is_small(label) || matches!(label, "panel" | "dock") }
fn is_small(label: &str) -> bool { label.starts_with("small-") }
fn only_small(window: &WebviewWindow) -> Result<(), String> { if is_small(window.label()) { Ok(()) } else { Err("This works only in a small window of the Finder.".into()) } }

/// For the windows of the Finder, Get Info, the menus and the dock. The error is empty when the user said no to a question of Windows.
#[tauri::command]
pub async fn file_do(app: AppHandle, window: WebviewWindow, what: What, paths: Vec<String>, to: Option<String>, name: Option<String>) -> Result<Vec<String>, String> {
    let may = may_act(window.label()) || (what == What::NewFolder && crate::dialogs::is_panel(window.label()));
    if !may { return Err("Files cannot be changed from here.".into()); }
    if app.state::<AppState>().safe && what != What::Open { return Err(SAFE.into()); }
    run(move || {
        // A dead drive shows here, with a limit. The work itself may take hours.
        let to = to.map(|t| folder::real_path(&t));
        let aim = to.clone();
        let undone = if what == What::Undo { ops::undo_paths() } else { Vec::new() };
        let (folders, files) = in_time_going(&slowest(paths.iter().chain(&to).chain(&undone)), move |alive| {
            let (mut folders, mut files) = (Vec::new(), Vec::new());
            for p in paths { match if what == What::Open { as_folder(&p) } else { None } { Some(dir) => folders.push(dir), None => files.push(p) } alive(); }
            ops::check(what, &files, aim.as_deref(), alive).map(|()| (folders, files))
        })??;
        for dir in &folders { open(&app, Some(dir))?; }
        let files = if what == What::Open { open_own(&app, files) } else { files };
        if what == What::Open && files.is_empty() { return Ok(Vec::new()); }
        let owner = windows_ui::hwnd(&window).map_or(0, |h| h.0 as i64);
        let act = || act(&app, owner, what, &files, to.as_deref(), name.as_deref());
        if what == What::Eject { without_watches(&app, &files, act) } else { act() }
    })
    .await
}

/// Opens those for which Get Info has a program of their own, and gives back the others. When that program is gone, the usual one opens it.
pub fn open_own(app: &AppHandle, files: Vec<String>) -> Vec<String> { left_over(files, &|f| tags::of(app, f).app, &|f, own| details::open_with(f, own).is_ok()) }
fn left_over(mut files: Vec<String>, own: &dyn Fn(&str) -> String, opens: &dyn Fn(&str, &str) -> bool) -> Vec<String> {
    files.retain(|f| { let own = own(f); own.is_empty() || !opens(f, &own) });
    files
}

#[tauri::command]
pub async fn file_drag(window: WebviewWindow, paths: Vec<String>) -> Result<String, String> {
    only_finder(&window)?;
    if window.app_handle().state::<AppState>().safe { return Err(SAFE.into()); }
    run(move || {
        // The disk is asked here: the thread of the windows must not wait for it.
        let app = window.app_handle().clone();
        let k = window.scale_factor().unwrap_or(1.) as f32;
        let (all, first) = (paths.len(), paths.iter().take(held::MOST).cloned().collect::<Vec<_>>());
        let cargo = in_time_going(&slowest(paths.iter()), move |alive| ops::load(&paths, alive))??;
        let cargo = cargo.with(held::picture(&held::icons_of(&app, &first, k), all, k));
        start_drag(windows_ui::hwnd(&window).ok_or("This window is closed.")?, cargo)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    /// `windows_ui::trim` puts the blur behind a window or takes it away, as `window_glass` says. This file once put it there always.
    #[test]
    fn the_blur_behind_a_finder_window_is_left_to_windows_ui() {
        let ours = include_str!("finder.rs").split("mod tests {").next().unwrap();
        for word in ["BACKDROP", "DWMSBT", "DARK_MODE"] { assert!(!ours.contains(word), "{word} in finder.rs"); }
    }

    #[test]
    fn a_dead_place_gets_a_sentence_and_no_more_threads() {
        static SLOTS: Slots = Slots::new(2);
        static STARTED: AtomicUsize = AtomicUsize::new(0);
        let (go, wait) = mpsc::channel::<()>();
        let wait = std::sync::Arc::new(Mutex::new(wait));
        let ms = Duration::from_millis;
        for _ in 0..4 {
            let wait = wait.clone();
            assert_eq!(SLOTS.ask(ms(40), move || { STARTED.fetch_add(1, SeqCst); let _ = lock(&wait).recv(); }), None);
        }
        assert_eq!(STARTED.load(SeqCst), 2);
        drop(go); // the place answers again
        assert_eq!(SLOTS.ask(Duration::from_secs(5), || 7), Some(7));
        assert_eq!(SLOTS.ask(Duration::from_secs(5), || -> i32 { panic!("inside") }), None);
        assert_eq!(SLOTS.ask(Duration::from_secs(5), || 8), Some(8));
        // Slow, but it goes on: longer than the limit as a whole.
        let slow = |steps: u32| move |alive: &dyn Fn()| for _ in 0..steps { std::thread::sleep(Duration::from_millis(60)); alive(); };
        assert_eq!(SLOTS.ask_going(ms(400), slow(12)), Some(()));
        assert_eq!(SLOTS.ask_going(ms(200), |alive| { alive(); std::thread::sleep(Duration::from_millis(600)); }), None);
        for s in [SAFE, &in_time("C:\\", || -> () { panic!("inside") }).unwrap_err()] { assert_eq!(state::plain(s.into(), ""), s); }
    }

    #[test]
    fn a_window_for_copying_is_one_of_the_finder_only_while_it_is_away() {
        let mut down = false;
        assert!(!comes_back(&mut down, SIZE_RESTORED), "a new size before Windows has minimised it");
        assert!(!comes_back(&mut down, SIZE_MINIMIZED) && down);
        assert!(comes_back(&mut down, SIZE_RESTORED) && !down);
        assert!(!comes_back(&mut down, SIZE_RESTORED), "once is enough");
        // SIZE_MAXSHOW and SIZE_MAXHIDE are about other windows.
        for other in [3, 4] { down = true; assert!(!comes_back(&mut down, other) && down); }
    }

    #[test]
    fn a_file_with_a_program_of_its_own_opens_with_that() {
        let files = || ["a.txt", "b.txt", "c.txt"].map(String::from).to_vec();
        let own = |f: &str| match f { "a.txt" => "pad", "b.txt" => "gone", _ => "" }.to_string();
        let asked = Mutex::new(Vec::new());
        let left = left_over(files(), &own, &|f, id| { lock(&asked).push(format!("{f} {id}")); id != "gone" });
        assert_eq!(left, ["b.txt", "c.txt"], "for the usual one: its program is gone, and it never had one");
        assert_eq!(*lock(&asked), ["a.txt pad", "b.txt gone"]);
        assert_eq!(left_over(files(), &|_| String::new(), &|_, _| panic!("nothing to ask")), files());
    }

    #[test]
    fn copy_or_move() {
        let f = |p: &str| vec![p.to_string()];
        assert!(!copies(false, false, &f("C:\\a"), "c:\\b") && copies(false, false, &f("D:\\a"), "C:\\b"));
        assert!(copies(true, false, &f("C:\\a"), "C:\\b") && !copies(false, true, &f("D:\\a"), "C:\\b"));
        assert!(!copies(false, false, &f("D:\\a"), folder::TRASH) && !copies(false, false, &[], "C:\\b"));
        assert_eq!((force(true, true), force(true, false), force(false, true), force(false, false)), ("copy", "copy", "move", ""));
        assert!(copies(false, false, &f(r"\\server\one\a"), r"\\server\two") && !copies(false, false, &f(r"\\server\one\a"), r"\\server\one\b"));
    }

    // ---------- our windows ----------
    /// What was opened, told and closed, and which windows there are.
    #[derive(Default)]
    struct Seen { opened: Vec<(String, Value)>, there: Vec<String>, told: Vec<Value>, closed: Vec<String>, bar: Vec<(u64, u64, String)>, title: String }
    #[derive(Clone, Default)]
    struct Fake { seen: Arc<Mutex<Seen>>, broken: bool }
    impl Stage for Fake {
        fn open(&self, what: &str, arg: Value) -> Result<(), String> { if self.broken { return Err("No.".into()); } lock(&self.seen).opened.push((what.into(), arg)); Ok(()) }
        fn is_open(&self, label: &str) -> bool { lock(&self.seen).there.iter().any(|l| l == label) }
        fn close(&self, label: &str) { let mut s = lock(&self.seen); s.there.retain(|l| l != label); s.closed.push(label.into()); }
        fn tell(&self, _: &str, state: Value) { lock(&self.seen).told.push(state); }
        fn bar(&self, title: &str, next: &mut dyn FnMut() -> Option<(u64, u64, String)>, stop: &dyn Fn()) {
            lock(&self.seen).title = title.into();
            while let Some(n) = next() { lock(&self.seen).bar.push(n); stop(); }
        }
    }
    fn until(what: impl Fn() -> bool) -> bool { for _ in 0..300 { if what() { return true; } std::thread::sleep(Duration::from_millis(10)); } false }
    fn task(verb: &'static str) -> Task { Task { verb, paths: vec![r"C:\mac_into_pc none\Plan.pdf".into(), r"C:\mac_into_pc none\b.txt".into()], to: Some(r"C:\Projects".into()) } }

    #[test]
    fn the_window_for_copying_comes_for_long_work_only() {
        let fake = Fake::default();
        let work = Work::start(Box::new(fake.clone()), Duration::from_secs(20));
        let t = Teller(work.clone());
        t.begins(task("copied"));
        t.goes(1, 2);
        t.ends();
        std::thread::sleep(QUICK + STEP);
        assert!(lock(&fake.seen).opened.is_empty() && !t.stops());
        // Longer: it opens once, hears how far the work is, and goes when that ends.
        t.begins(task("copied"));
        assert!(until(|| !lock(&fake.seen).opened.is_empty()));
        let (what, arg) = lock(&fake.seen).opened[0].clone();
        assert_eq!((what.as_str(), arg["work"].as_u64()), ("copy", Some(work.id)));
        let run = arg["run"].as_u64().unwrap();
        lock(&fake.seen).there.push("small-1".into());
        assert_eq!(work.seen_by("small-1", run + 1), None);
        let first = work.seen_by("small-1", run).unwrap();
        assert_eq!((&first["name"], &first["count"], &first["to"], &first["part"], &first["left"]), (&json!("Plan.pdf"), &json!(2), &json!("Projects"), &Value::Null, &Value::Null));
        t.goes(30, 120);
        assert!(until(|| lock(&fake.seen).told.iter().any(|s| s["part"] == 0.25)));
        work.stop.store(true, SeqCst);
        assert!(t.stops() && until(|| lock(&fake.seen).told.iter().any(|s| s["stops"] == true)));
        t.ends();
        assert_eq!((lock(&fake.seen).closed.clone(), work.seen_by("small-1", run)), (vec!["small-1".to_string()], None));
        assert!(lock(&fake.seen).bar.is_empty());
        lock(&WORKS).remove(&work.id);
    }

    #[test]
    fn windows_shows_its_bar_when_ours_does_not_come() {
        // It cannot be opened, or it opens and stays empty.
        for (broken, late) in [(true, 20_000), (false, 300)] {
            let fake = Fake { broken, ..Fake::default() };
            let work = Work::start(Box::new(fake.clone()), Duration::from_millis(late));
            let t = Teller(work.clone());
            t.begins(task("moved"));
            t.goes(3, 9);
            assert!(until(|| !lock(&fake.seen).bar.is_empty()), "{broken}");
            let (bar, title) = { let s = lock(&fake.seen); (s.bar[0].clone(), s.title.clone()) };
            assert_eq!((bar, title.as_str()), ((3, 9, "Plan.pdf".to_string()), "Moving"));
            assert!(until(|| t.stops())); // its button stops ours, too
            t.ends();
            lock(&WORKS).remove(&work.id);
        }
    }

    #[test]
    fn an_answer_for_a_taken_name() {
        let clash = Clash { from: r"D:\a\Plan.pdf".into(), there: r"C:\b\Plan.pdf".into(), is_dir: false, there_is_dir: false, newer: Some(true), moves: true, more: true };
        let ask = |fake: &Fake, late: u64, page: &(dyn Fn(&Work, u64) + Sync)| {
            let work = Work::start(Box::new(fake.clone()), Duration::from_millis(late));
            let answer = std::thread::scope(|s| {
                s.spawn(|| if until(|| lock(&work.now).ask.is_some()) { let id = lock(&work.now).ask.as_ref().unwrap().id; page(&work, id); });
                Teller(work.clone()).taken(&clash)
            });
            assert!(lock(&work.now).ask.is_none() && lock(&WORKS).remove(&work.id).is_some());
            answer
        };
        let fake = Fake::default();
        lock(&fake.seen).there.push("small-1".into());
        let said = ask(&fake, 20_000, &|w, id| {
            let s = w.asked_by("small-1", id).unwrap();
            assert_eq!((&s["name"], &s["newer"], &s["moves"], &s["more"], &s["folders"]), (&json!("Plan.pdf"), &json!(true), &json!(true), &json!(true), &json!(false)));
            w.answer(id + 1, Choice { how: How::Replace, all: false }); // an old question
            std::thread::sleep(STEP * 2); // the user thinks
            w.answer(id, Choice { how: How::Both, all: true });
        });
        assert_eq!(said, Some(Choice { how: How::Both, all: true }));
        // Closed without an answer: nothing is done.
        let said = ask(&fake, 20_000, &|w, id| { w.asked_by("small-1", id); lock(&fake.seen).there.clear(); });
        assert_eq!(said, Some(Choice { how: How::Stop, all: false }));
        // It does not come, or not at all: Windows asks.
        assert_eq!(ask(&Fake::default(), 300, &|_, _| {}), None);
        assert_eq!(ask(&Fake { broken: true, ..Fake::default() }, 20_000, &|_, _| {}), None);
        for how in ["both", "replace", "merge", "stop"] { assert!(serde_json::from_value::<How>(json!(how)).is_ok()); }
    }

    /// The whole way, as the Finder and the desktop go it: a taken name is asked about, and every step is told, for the tags.
    #[test]
    fn a_taken_name_is_asked_about_and_the_steps_are_told() {
        let dir = std::env::temp_dir().join(format!("vt-finder-act-{}", std::process::id()));
        let (from, to) = (dir.join("from"), dir.join("to"));
        for d in [&from, &to] { std::fs::create_dir_all(d).unwrap(); }
        for (p, t) in [(from.join("Plan.txt"), "new"), (to.join("Plan.txt"), "old")] { std::fs::write(p, t).unwrap(); }
        let (text, read) = (|p: &Path| p.to_string_lossy().into_owned(), |p: PathBuf| std::fs::read_to_string(p).unwrap_or_default());
        let act = |what: What, file: PathBuf, to: Option<&Path>, name: Option<&str>, how: Option<How>| {
            let (fake, steps, ended) = (Fake::default(), Mutex::new(Vec::new()), AtomicBool::new(false));
            lock(&fake.seen).there.push("small-1".into());
            let done = std::thread::scope(|s| {
                s.spawn(|| {
                    let Some(how) = how else { return };
                    if !until(|| ended.load(SeqCst) || lock(&fake.seen).opened.iter().any(|o| o.0 == "replace")) { return; }
                    let Some(arg) = lock(&fake.seen).opened.first().map(|o| o.1.clone()) else { return };
                    let (work, ask) = (work_of(arg["work"].as_u64().unwrap()).unwrap(), arg["ask"].as_u64().unwrap());
                    assert_eq!(work.asked_by("small-1", ask).unwrap()["name"], "Plan.txt");
                    std::thread::sleep(STEP * 3); // the user thinks
                    work.answer(ask, Choice { how, all: false });
                });
                let done = act_on(Box::new(fake.clone()), &|s| lock(&steps).extend(s.iter().map(|s| (s.was.clone(), s.now.clone(), s.copy))), 0, what, &[text(&file)], to.map(text).as_deref(), name);
                ended.store(true, SeqCst);
                done
            });
            let asked = lock(&fake.seen).opened.iter().filter(|o| o.0 == "replace").count();
            (done, steps.into_inner().unwrap(), asked)
        };
        let plan = from.join("Plan.txt");
        // Stop: the empty error, nothing is done, and the next one may ask again.
        assert_eq!(act(What::Drop, plan.clone(), Some(&to), Some("move"), Some(How::Stop)), (Err(String::new()), Vec::new(), 1));
        assert_eq!((read(plan.clone()), read(to.join("Plan.txt"))), ("new".to_string(), "old".to_string()));
        let (done, steps, asked) = act(What::Drop, plan.clone(), Some(&to), Some("move"), Some(How::Both));
        let new = PathBuf::from(&done.unwrap()[0]);
        assert_eq!((steps, asked, read(new.clone()), read(to.join("Plan.txt")), plan.exists()), (vec![(plan, Some(new.clone()), false)], 1, "new".to_string(), "old".to_string(), false));
        // Nothing to ask.
        let (done, steps, asked) = act(What::Rename, new.clone(), None, Some("Site"), None);
        let site = to.join("Site.txt");
        assert_eq!((done.unwrap(), steps, asked), (vec![text(&site)], vec![(new, Some(site), false)], 0));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn get_info_hears_where_its_file_went() {
        let step = |was: &str, now: Option<&str>, copy| tags::Step { was: was.into(), now: now.map(PathBuf::from), copy };
        let all = [step(r"C:\a.txt", Some(r"C:\b.txt"), false), step(r"C:\c.txt", Some(r"D:\c.txt"), true), step(r"C:\d.txt", None, false)];
        assert_eq!(json!(paths_gone(&all)), json!([[r"C:\a.txt", r"C:\b.txt"], [r"C:\d.txt", null]]), "a copy is no news for it");
    }

    #[test]
    fn how_long_it_still_takes() {
        assert_eq!((seconds_left(&[]), seconds_left(&[(0.0, 0.1), (1.0, 0.2)]), seconds_left(&[(0.0, 0.5), (3.0, 0.5)])), (None, None, None));
        assert_eq!(seconds_left(&[(0.0, 0.0), (5.0, 0.25)]), Some(15));
        assert_eq!((seconds_left(&[(0.0, 0.5), (10.0, 1.0)]), seconds_left(&[(0.0, 0.0), (5.0, 1e-12)])), (Some(0), Some(10_000_000)));
    }

    #[test]
    fn who_may_act_and_what_is_watched() {
        assert!(may_act("panel") && may_act("dock") && may_act("small-3") && !may_act("menubar") && !may_act("search") && !may_act("wallpaper"));
        let s = |n: usize| (0..n).map(|i| format!("C:\\{i}")).collect::<Vec<_>>();
        assert_eq!(wanted(Some(&"C:\\1".into()), s(3)), ["C:\\1", "C:\\0", "C:\\2"]);
        assert_eq!((wanted(None, s(20)).len(), wanted(None, Vec::new()).len()), (17, 0));
        assert_eq!((drive_of("C:\\a\\b"), drive_of(r"\\Server\share\a"), drive_of(folder::TRASH)), ("c:\\".into(), r"\\server\share\".into(), String::new()));
        assert_eq!(slowest(["C:\\a".to_string(), r"\\server\share\b".to_string()].iter()), r"\\server\share\b");
        assert!(end(Vec::new()).recv_timeout(Duration::from_secs(1)).is_err()); // at once
    }

    #[test]
    fn what_a_new_window_shows() {
        assert_eq!(start(None).unwrap(), (folder::RECENTS.into(), None, "Recents".into()));
        assert_eq!(start(Some(folder::TRASH)).unwrap().2, "Trash");
        let dir = std::env::temp_dir().join(format!("vt-finder-app-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (file, text) = (dir.join("a.png"), |p: &Path| p.to_string_lossy().into_owned());
        std::fs::write(&file, b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\x02\x80\0\0\x01\xE0").unwrap();
        std::fs::create_dir_all(dir.join("Plans")).unwrap();
        let name = dir.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(start(Some(&format!("{}\\", text(&dir)))).unwrap(), (text(&dir), None, name.clone()));
        assert_eq!(start(Some(&text(&file))).unwrap(), (text(&dir), Some(text(&file)), name));
        assert_eq!(start(Some(&text(&dir.join("gone")))).unwrap_err(), "This item is not there any more.");
        assert_eq!((as_folder(&text(&file)), as_folder(&text(&dir)), as_folder("shell:AppsFolder\\x")), (None, Some(text(&dir)), None));
        // `FINDER_SAMPLES=file`: real answers for the people who write the page, without the name of the user.
        if let Some(to) = std::env::var_os("FINDER_SAMPLES") {
            let user = std::env::var("USERNAME").unwrap_or_default();
            let all = json!({ "folder": folder::list(&text(&dir), false).unwrap(), "places": vt_files::places::places(), "info": ops::info(&text(&file)).unwrap() });
            std::fs::write(to, serde_json::to_string_pretty(&all).unwrap().replace(&user, "Sam")).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_words_of_the_contract() {
        for w in "open copy move trash rename rename-whole new-folder duplicate clip-copy clip-cut clip-paste undo properties compress shortcut terminal put-back empty-trash eject open-with drop".split(' ') {
            assert!(serde_json::from_value::<What>(json!(w)).is_ok(), "{w}");
        }
    }
}
