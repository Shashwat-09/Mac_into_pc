//! Shared state, and the only code that touches the user's Windows: taskbar, keyboard, reserved screen space, autostart.
//!
//! Everything that changes the desktop needs a `Live`, and `--safe` never gets one. Hiding the taskbar also needs a running
//! `Watchdog`, and the only way to get one is to start it. All of it runs on one thread (`system_thread`), one job at a time.
use crate::{background::aside, look::{Look, Wallpaper}, mouse::Mouse, native, protocol::Pictures, settings::{DockHide, Settings}, windows_ui::{self, Popups}};
use std::{
    cell::Cell,
    collections::HashMap,
    io::Write,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst},
    sync::mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender},
    sync::{Arc, Mutex, MutexGuard, OnceLock},
    time::{Duration, Instant},
};
use tauri::{AppHandle, Manager};
use vt_win::{appbar, hook, taskbar, Rect, WindowInfo};
use windows::core::w;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS, HWND, LPARAM, WPARAM};
use windows::Win32::System::Registry::{RegDeleteKeyValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
use windows::Win32::System::Threading::{GetCurrentThreadId, CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS};
use windows::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_ALT, MOD_NOREPEAT, VK_SPACE};
use windows::Win32::UI::WindowsAndMessaging::{
    GetMessageW, GetSystemMetrics, PostThreadMessageW, SendMessageTimeoutW, MSG, SMTO_ABORTIFHUNG, SM_SHUTTINGDOWN, WM_HOTKEY, WM_NULL, WM_QUIT,
};

pub struct AppState {
    pub safe: bool,
    pub dir: PathBuf,
    pub settings: Mutex<Settings>,
    /// Taken for a whole change, file included, so that changes are saved in the order they were made.
    /// `settings` itself is only held for a moment: nobody waits for the disk to read the settings.
    pub settings_writer: Mutex<()>,
    pub engine: Arc<vt_search::Engine>,
    pub status: Mutex<Option<vt_system::Status>>,
    /// Goes up with every switch the user makes, so that a status read before it is not shown after it.
    pub status_turn: AtomicU64,
    /// One control change at a time; `control_turn` lets a slider skip the values it has already passed.
    pub control: Mutex<()>,
    pub control_turn: Mutex<HashMap<String, u64>>,
    pub look: Mutex<Look>,
    pub wallpaper: Mutex<Option<Arc<Wallpaper>>>,
    pub front: Mutex<Option<WindowInfo>>,
    /// The window in front is maximized on the primary monitor.
    pub maximized: AtomicBool,
    pub dock_seen: Mutex<Vec<String>>,
    /// The item in quick look: the only file the pages can read.
    pub current: Mutex<Option<vt_files::Preview>>,
    pub popups: Mutex<Popups>,
    /// What was behind the popups when they opened.
    pub shots: Mutex<Vec<(String, crate::backdrop::Shot)>>,
    pub creating: Mutex<Vec<String>>,
    pub mouse: Mutex<Mouse>,
    pub monitor: Mutex<(Rect, f64)>,
    pub pictures: Pictures,
    jobs: Mutex<Option<Sender<Job>>>,
}

impl AppState {
    pub fn new(safe: bool, dir: PathBuf, settings: Settings, engine: vt_search::Engine, monitor: (Rect, f64)) -> AppState {
        AppState {
            safe,
            dir,
            settings: Mutex::new(settings),
            settings_writer: Mutex::default(),
            engine: Arc::new(engine),
            status: Mutex::default(),
            status_turn: AtomicU64::new(0),
            control: Mutex::default(),
            control_turn: Mutex::default(),
            look: Mutex::new(Look { scale: monitor.1, ..Look::default() }),
            wallpaper: Mutex::default(),
            front: Mutex::default(),
            maximized: AtomicBool::new(false),
            dock_seen: Mutex::default(),
            current: Mutex::default(),
            popups: Mutex::default(),
            shots: Mutex::default(),
            creating: Mutex::default(),
            mouse: Mutex::default(),
            monitor: Mutex::new(monitor),
            pictures: Pictures::default(),
            jobs: Mutex::default(),
        }
    }
}

/// A panic elsewhere must not take the whole app down with it, so a poisoned lock is used as it is.
pub fn lock<T: ?Sized>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// For whoever started us with a console or a pipe. Never fails.
pub fn log(text: &str) { let _ = writeln!(std::io::stderr(), "mac_into_pc: {text}"); }

/// What a page may show the user: a short plain sentence. Anything else goes to the log and `fallback` is shown instead.
pub fn plain(error: String, fallback: &str) -> String {
    let sentence = error.chars().count() <= 90 && error.starts_with(|c: char| c.is_uppercase()) && error.ends_with('.');
    if sentence { return error; }
    log(&error);
    fallback.to_string()
}

// ---------- the way back: always allowed ----------
static STATE_FILE: OnceLock<PathBuf> = OnceLock::new();
static SAFE: AtomicBool = AtomicBool::new(false);
/// We hid the taskbar and have not put it back yet. Stays true when putting it back failed.
static HIDDEN: AtomicBool = AtomicBool::new(false);
/// The taskbar should be back but Windows did not follow yet: the system thread tries again every 5 s.
static OWED: AtomicBool = AtomicBool::new(false);
static PANICKED: AtomicBool = AtomicBool::new(false);
static GATE: Gate = Gate::new();

pub fn state_file(dir: &Path) -> PathBuf { dir.join("taskbar-state.json") }

/// Bring the Windows taskbar back. `taskbar::restore` changes nothing when there is no state file, so this may be called
/// any time, from any thread. A `--safe` run never hid anything: it only acts when a state file is there.
pub fn restore_taskbar() {
    let Some(file) = STATE_FILE.get() else { return };
    if SAFE.load(SeqCst) && !file.exists() { return; }
    put_back(&HIDDEN, &OWED, || taskbar::restore(file));
}

fn put_back(hidden: &AtomicBool, owed: &AtomicBool, restore: impl FnOnce() -> Result<(), String>) {
    match restore() {
        Ok(()) => { hidden.store(false, SeqCst); owed.store(false, SeqCst); }
        Err(e) => {
            if !owed.swap(true, SeqCst) { log(&format!("the taskbar could not be restored, trying again: {e}")); }
        }
    }
}

/// Windows ends the session: nobody will call `shutdown`, and nothing may hide the taskbar again.
pub fn session_ends() {
    GATE.close();
    restore_taskbar();
}

const SYSTEM_THREAD: &str = "mac_into_pc system";
/// A crash of the main thread ends the app, and without the system thread nobody looks after the taskbar.
/// Any other thread that panics, over a damaged picture for example, takes only its own work with it.
fn fatal(main: bool, name: Option<&str>) -> bool { main || name == Some(SYSTEM_THREAD) }

/// At every start, before anything else: undoes what a run that crashed left behind.
pub fn recover() { restore_taskbar(); }

/// Call once, first thing.
pub fn prepare_restore(dir: &Path, safe: bool) {
    let _ = STATE_FILE.set(state_file(dir));
    SAFE.store(safe, SeqCst);
    let usual = std::panic::take_hook();
    let main = std::thread::current().id();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        if !fatal(thread.id() == main, thread.name()) { return usual(info); }
        GATE.close(); // from now on nothing hides the taskbar any more
        if !PANICKED.swap(true, SeqCst) && HIDDEN.load(SeqCst) {
            // On its own thread: a second panic inside a panic hook would end the process at once.
            if let Ok(t) = std::thread::Builder::new().spawn(restore_taskbar) { let _ = t.join(); }
        }
        usual(info);
    }));
}

/// Hiding is only allowed while the app is not closing. Shutdown closes the gate first and restores last,
/// so a hide that comes in between is refused, and one that was already under way is undone.
struct Gate { closing: AtomicBool, ever_hid: AtomicBool }
impl Gate {
    const fn new() -> Gate { Gate { closing: AtomicBool::new(false), ever_hid: AtomicBool::new(false) } }
    fn close(&self) { self.closing.store(true, SeqCst); }
    fn hide(&self, hide: impl FnOnce() -> Result<(), String>) -> Result<(), String> {
        if self.closing.load(SeqCst) { return Err("Mac_into_pc is closing.".into()); }
        self.ever_hid.store(true, SeqCst);
        hide()
    }
    /// The last step: put it back if this run ever hid it.
    fn finish(&self, restore: impl FnOnce()) { if self.ever_hid.load(SeqCst) { restore(); } }
}

// ---------- permission ----------
/// Proof that this run may change the desktop. Only `Live::new` makes one, and not with `--safe`.
struct Live(());
impl Live {
    fn new(safe: bool) -> Option<Live> { if safe { None } else { Some(Live(())) } }
}

/// Our own exe in a second process that restores the taskbar when this one ends, however it ends.
struct Watchdog(Child);
impl Watchdog {
    fn start(_: &Live) -> Result<Watchdog, String> {
        let exe = std::env::current_exe().map_err(|e| plain(e.to_string(), "Mac_into_pc could not find its own program file."))?;
        let run = |exe: &Path, flags: u32| {
            Command::new(exe).args(["--watchdog", &std::process::id().to_string()])
                .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn()
        };
        // Outside our job when allowed, so that whoever kills the job does not kill the watchdog too.
        let start = |exe: &Path| -> Result<Watchdog, String> {
            let child = run(exe, DETACHED_PROCESS.0 | CREATE_BREAKAWAY_FROM_JOB.0).or_else(|_| run(exe, DETACHED_PROCESS.0))
                .map_err(|e| plain(e.to_string(), "The taskbar stays visible because its safety helper did not start."))?;
            let mut dog = Watchdog(child);
            std::thread::sleep(Duration::from_millis(250));
            if dog.alive() { Ok(dog) } else { Err("The taskbar stays visible because its safety helper stopped at once.".into()) }
        };
        let named = under_another_name(&exe, &crate::data_dir().join("helper"));
        // A rule of this PC may forbid programs in that folder: then under our own name.
        start(&named).or_else(|e| if named == exe { Err(e) } else { start(&exe) })
    }
    fn alive(&mut self) -> bool { matches!(self.0.try_wait(), Ok(None)) }
}

/// The same program under a second name, which takes no room: whoever ends all processes named Mac_into_pc leaves the helpers alone, and they put
/// everything back. Where this drive or folder allows no second name, the program itself.
fn under_another_name(exe: &Path, dir: &Path) -> PathBuf {
    let same = |a: &Path| matches!((a.metadata(), exe.metadata()), (Ok(a), Ok(b)) if a.len() == b.len() && a.modified().ok().is_some_and(|t| b.modified().ok() == Some(t)));
    let _ = std::fs::create_dir_all(dir);
    // The first may still belong to a helper of the Mac_into_pc before an update.
    for name in ["Mac_into_pc Helper.exe", "Mac_into_pc Helper 2.exe", "Mac_into_pc Helper 3.exe"] {
        let link = dir.join(name);
        if same(&link) { return link; }
        let _ = std::fs::remove_file(&link);
        if std::fs::hard_link(exe, &link).is_ok() { return link; }
    }
    exe.to_path_buf()
}

/// Mac_into_pc is ending: nothing new may be begun or hidden any more.
pub fn is_closing() -> bool { GATE.closing.load(SeqCst) }

/// The same helper for Windows' banners, which wait outside the screen while ours are shown: it brings them back when this process
/// ends, however it ends. True while it lives; it is started when needed, and tried again after a minute when that failed.
pub fn helper(app: &AppHandle) -> bool {
    let there = helper_lives(app);
    MISSED.set(!there);
    there
}
thread_local! { static MISSED: Cell<bool> = const { Cell::new(false) }; }
/// What `helper` said last on this thread. What needs it waits for it then, and keeps its switch.
pub fn helper_was_missing() -> bool { MISSED.get() }
fn helper_lives(app: &AppHandle) -> bool {
    static DOG: Mutex<(Option<Watchdog>, Option<Instant>)> = Mutex::new((None, None));
    let mut dog = lock(&DOG);
    if dog.0.as_mut().is_some_and(Watchdog::alive) { return true; }
    if dog.1.is_some_and(|t| t.elapsed() < Duration::from_secs(60)) { return false; }
    let Some(live) = Live::new(app.state::<AppState>().safe) else { return false };
    dog.1 = Some(Instant::now()); // before the tries, which take a while: `look_after_helper` comes after 61 s
    dog.0 = in_three_tries(|| Watchdog::start(&live).ok(), || std::thread::sleep(Duration::from_secs(1)));
    if dog.0.is_none() { log("the safety helper did not start: what needs it waits"); }
    dog.0.is_some()
}
/// A busy PC may refuse a new process for a moment.
fn in_three_tries<T>(mut start: impl FnMut() -> Option<T>, pause: impl Fn()) -> Option<T> {
    for n in 0..3 {
        if n > 0 { pause(); }
        if let Some(t) = start() { return Some(t); }
    }
    None
}

fn hide_taskbar(_: &Live, dog: &mut Watchdog, file: &Path) -> Result<(), String> {
    if !dog.alive() { return Err("The taskbar stays visible because its safety helper is gone.".into()); }
    GATE.hide(|| {
        HIDDEN.store(true, SeqCst); // before hiding, so that a crash halfway is undone too
        OWED.store(false, SeqCst);
        taskbar::hide(file).map_err(|e| {
            restore_taskbar();
            plain(e, "Windows did not let Mac_into_pc hide the taskbar.")
        })
    })
}

fn install_hook(_: &Live, app: &AppHandle, cfg: hook::Config) -> Result<hook::Hook, String> {
    let app = app.clone();
    let installed = hook::install(cfg, hook::explorer_ready_for_space, move |key| {
        let app = app.clone();
        // In the order they were pressed: Mute and then Up is not Up and then Mute. It only takes the key and comes back.
        if let hook::Key::Volume(v) = key { return crate::hud::volume(&app, v); }
        aside(move || match key {
            hook::Key::WinTap => windows_ui::toggle_search(&app),
            hook::Key::WinE => crate::folders::win_e(&app),
            hook::Key::WinD => vt_win::show_desktop(),
            hook::Key::Volume(_) => {}
            hook::Key::Space => {
                if let Some(path) = vt_files::explorer_selection() {
                    if let Err(e) = windows_ui::open_quicklook(&app, &path) { log(&e); }
                }
            }
        });
    });
    installed.map_err(|e| plain(e, "Windows did not let Mac_into_pc watch the keyboard."))
}

fn reserve(_: &Live, app: &AppHandle, label: &str, edge: appbar::Edge, thickness: i32) -> Result<appbar::Reserved, String> {
    let hwnd = crate::windows_ui::part(app, label).ok_or("The bar is not there yet.")?;
    appbar::reserve(hwnd.0 as i64, edge, thickness)
}

fn set_autostart(_: &Live, on: bool) -> Result<(), String> {
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    let r = if on {
        let exe = std::env::current_exe().map_err(|e| plain(e.to_string(), "Mac_into_pc could not find its own program file."))?;
        let value: Vec<u16> = format!("\"{}\"\0", exe.display()).encode_utf16().collect();
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key, w!("Mac_into_pc"), REG_SZ.0, Some(value.as_ptr().cast()), (value.len() * 2) as u32) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, w!("Mac_into_pc")) }
    };
    if r == ERROR_SUCCESS || (!on && r == ERROR_FILE_NOT_FOUND) { Ok(()) } else { Err("Windows did not let Mac_into_pc change what starts with it.".into()) }
}

/// Alt+Space opens search while the Windows key option is off. Another program may own it already: then there is none.
struct AltSpace(u32);
#[derive(PartialEq)]
enum NoKey { Taken, NoAnswer }
impl AltSpace {
    fn start(_: &Live, app: &AppHandle) -> Result<AltSpace, NoKey> {
        let (app, (tx, rx)) = (app.clone(), sync_channel(0)); // 0: "sent" means that somebody has it
        aside(move || unsafe {
            let ok = RegisterHotKey(None, 1, MOD_ALT | MOD_NOREPEAT, VK_SPACE.0 as u32).is_ok();
            // Nobody waits for the answer any more: nobody would give the key back either.
            let heard = tx.send(ok.then(|| GetCurrentThreadId())).is_ok();
            if ok && !heard { let _ = UnregisterHotKey(None, 1); }
            if !ok || !heard { return; }
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 {
                if m.message == WM_HOTKEY {
                    let app = app.clone();
                    aside(move || windows_ui::toggle_search(&app));
                }
            }
            let _ = UnregisterHotKey(None, 1);
        });
        match rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Some(id)) => Ok(AltSpace(id)),
            Ok(None) => { log("Alt+Space is taken by another program, so it does not open search."); Err(NoKey::Taken) }
            Err(_) => Err(NoKey::NoAnswer), // the PC is busy
        }
    }
}
impl Drop for AltSpace {
    fn drop(&mut self) { let _ = unsafe { PostThreadMessageW(self.0, WM_QUIT, WPARAM(0), LPARAM(0)) }; }
}

// ---------- the thread that makes Windows follow the settings ----------
/// The setting it belongs to, and a sentence for the user.
pub type Failure = (&'static str, String);

enum Job {
    Apply { again: bool, reply: Option<Sender<Vec<Failure>>> },
    Quit(Sender<()>),
}

/// Screen space is reserved only when the wanted size has been the same for a while: a slider for the icon size must not
/// make every window on the screen jump at each step.
#[derive(Default)]
struct Settle { wanted: Option<(i32, i32)>, due: Option<Instant>, again: bool }
impl Settle {
    const QUIET: Duration = Duration::from_millis(400);
    fn ask(&mut self, want: (i32, i32), again: bool, now: Instant) {
        if again || self.wanted != Some(want) {
            self.again |= again;
            self.wanted = Some(want);
            self.due = Some(now + Self::QUIET);
        }
    }
    /// What to reserve now, and whether the old reservations must be made anew even when the sizes are the same.
    fn take(&mut self, now: Instant) -> Option<((i32, i32), bool)> {
        if self.due.is_none_or(|d| d > now) { return None; }
        self.due = None;
        Some((self.wanted?, std::mem::take(&mut self.again)))
    }
    /// The same wish once more, at once.
    fn now(&mut self) { if self.wanted.is_some() { self.due = Some(Instant::now()); } }
    /// The same wish, and the old reservations are worth nothing any more.
    fn anew(&mut self, now: Instant) { if let Some(want) = self.wanted { self.ask(want, true, now); } }
}

/// (hidden, owed) before and after. While it is owed nobody knows where it is: whoever ends that places the strips anew.
fn taskbar_moved(before: (bool, bool), after: (bool, bool)) -> bool { !after.1 && (before.1 || before.0 != after.0) }

/// What the settings say at the switch while the taskbar is still there.
fn keeps_trying(why: String) -> String {
    if why.contains("another program") { why } else { format!("{why} Mac_into_pc keeps trying.") }
}

/// Something that Windows did not do yet. After a sign-in Explorer may be busy for minutes, and nothing tells when it is
/// ready: so it is tried again, at first after a second and then more and more rarely, for as long as it is wanted.
#[derive(Default)]
struct Again { tries: u32, due: Option<Instant> }
impl Again {
    const RAREST: Duration = Duration::from_secs(30);
    fn failed(&mut self, now: Instant) {
        self.due = Some(now + Duration::from_secs(1 << self.tries.min(5)).min(Self::RAREST));
        self.tries += 1;
    }
    /// True once for each time that has come.
    fn take(&mut self, now: Instant) -> bool { self.due.take_if(|d| *d <= now).is_some() }
    fn done(&mut self) { *self = Again::default(); }
    /// What it waited for has come.
    fn now(&mut self, now: Instant) { *self = Again { tries: 0, due: Some(now) }; }
}

/// The menu bar and the dock.
const BARS: [&str; 2] = ["menubar", "dock"];
/// Are the bars that are drawn here still there? One that is gone, or hangs, is all the user has while the taskbar is hidden. (A page is
/// looked after in revive.rs.) Knows nothing of Windows.
#[derive(Default)]
struct Bars { looked: Option<Instant>, silent: [u32; 2], begun: [Option<Instant>; 2], lost: bool }
/// `back`: the taskbar has to show. `anew`: this bar starts again. `well`: both answer again, and the taskbar may go.
#[derive(Debug, Default, PartialEq)]
struct Need { back: bool, anew: [bool; 2], well: bool }
impl Bars {
    const EVERY: Duration = Duration::from_secs(5);
    /// So many looks in a row without an answer: any program may be busy for a moment.
    const LOST: u32 = 2;
    /// Between two starts of the same bar.
    const PAUSE: Duration = Duration::from_secs(60);

    fn rest(&self, now: Instant) -> Duration { self.looked.map_or(Duration::ZERO, |t| (t + Self::EVERY).saturating_duration_since(now)) }

    /// `answers`: None while nobody can see the bars, or while Windows stops programs: then silence says nothing.
    fn look(&mut self, now: Instant, answers: Option<[bool; 2]>) -> Need {
        // After a long gap the PC has slept, and its programs wake up one after the other.
        let slept = self.looked.replace(now).is_none_or(|t| now.duration_since(t) > Self::EVERY * 3);
        let Some(answers) = answers.filter(|_| !slept) else {
            self.silent = [0; 2];
            return Need::default();
        };
        let mut need = Need::default();
        for (i, answers) in answers.into_iter().enumerate() {
            self.silent[i] = if answers { 0 } else { self.silent[i] + 1 };
            if self.silent[i] < Self::LOST { continue; }
            need.back |= !std::mem::replace(&mut self.lost, true);
            if self.begun[i].is_none_or(|t| now.duration_since(t) >= Self::PAUSE) { (self.begun[i], need.anew[i]) = (Some(now), true); }
        }
        need.well = answers == [true; 2] && std::mem::take(&mut self.lost);
        need
    }
}

/// The thread of this window takes messages. Waits a second at most, and not at all for one that Windows already knows as hanging.
fn answers(h: HWND) -> bool { unsafe { SendMessageTimeoutW(h, WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1000, None) }.0 != 0 }
/// Nobody can see the bars now, or everything ends.
fn away() -> bool {
    use vt_system::idle;
    is_closing() || unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) } != 0 || crate::saver::covers() || idle::locked() || idle::other_desktop()
}

/// What we changed on this desktop. Dropping it gives everything but the taskbar back.
struct System {
    live: Live,
    dog: Option<Watchdog>,
    keys: Option<(hook::Config, hook::Hook)>,
    alt_space: Option<AltSpace>,
    /// When it was asked for last. Another program may give the key back.
    alt_space_tried: Option<Instant>,
    alt_space_again: Again,
    alt_space_said: bool,
    top: Option<(i32, appbar::Reserved)>,
    bottom: Option<(i32, appbar::Reserved)>,
    settle: Settle,
    /// (hidden, owed) at the end of the last turn.
    seen: (bool, bool),
    /// The taskbar should be hidden and is not.
    hide_again: Again,
    /// The place for a bar could not be reserved.
    reserve_again: Again,
    bars: Bars,
}

impl System {
    fn new(safe: bool) -> Option<System> {
        Some(System { live: Live::new(safe)?, dog: None, keys: None, alt_space: None, alt_space_tried: None, alt_space_again: Again::default(), alt_space_said: false, top: None, bottom: None, settle: Settle::default(), seen: (false, false), hide_again: Again::default(), reserve_again: Again::default(), bars: Bars::default() })
    }

    fn apply(&mut self, app: &AppHandle, again: bool) -> Vec<Failure> {
        let st = app.state::<AppState>();
        let s = lock(&st.settings).clone();
        let scale = lock(&st.monitor).1;
        let mut failed: Vec<Failure> = Vec::new();

        if !s.hide_taskbar {
            self.hide_again.done();
            restore_taskbar();
        } else if PANICKED.load(SeqCst) {
            if !HIDDEN.load(SeqCst) { failed.push(("hide_taskbar", "Restart Mac_into_pc to hide the taskbar again.".into())); }
        } else if again || OWED.load(SeqCst) || !HIDDEN.load(SeqCst) {
            // `again`: Explorer restarted and brought its taskbar back.
            match self.hide(app) {
                Ok(()) => self.hide_again.done(),
                Err(e) => { self.hide_again.failed(Instant::now()); failed.push(("hide_taskbar", keeps_trying(e))); }
            }
        }

        let want = hook::Config { win_key: s.win_key, space: s.space_preview, win_e: s.folders, sound: s.hud };
        if self.keys.as_ref().map(|k| k.0) != Some(want) {
            self.keys = None;
            if want != hook::Config::default() {
                match install_hook(&self.live, app, want) {
                    Ok(h) => self.keys = Some((want, h)),
                    Err(e) => failed.extend([(want.win_key, "win_key"), (want.space, "space_preview"), (want.win_e, "folders"), (want.sound, "hud")].into_iter().filter(|(on, _)| *on).map(|(_, key)| (key, e.clone()))),
                }
            }
        }
        if s.win_key {
            (self.alt_space, self.alt_space_tried, self.alt_space_said) = (None, None, false);
            self.alt_space_again.done();
        } else if self.alt_space.is_none() && self.alt_space_tried.is_none_or(|t| t.elapsed() > Duration::from_secs(60)) {
            self.hold_alt_space(app);
        }

        let bar = windows_ui::px(windows_ui::BAR, scale);
        let shelf = if s.dock_hide == DockHide::Never { windows_ui::px(windows_ui::shelf(s.icon_size), scale) } else { 0 };
        self.settle.ask((bar, shelf), again, Instant::now());

        if let Err(e) = set_autostart(&self.live, s.autostart) { failed.push(("autostart", e)); }
        for (what, e) in &failed { log(&format!("{what}: {e}")); }
        failed
    }

    fn hold_alt_space(&mut self, app: &AppHandle) {
        self.alt_space_tried = Some(Instant::now());
        match AltSpace::start(&self.live, app) {
            Ok(key) => { self.alt_space = Some(key); self.alt_space_again.done(); }
            Err(NoKey::NoAnswer) => self.alt_space_again.failed(Instant::now()),
            Err(NoKey::Taken) => {
                // After a try without an answer it may be that late try of ours that holds it, for a moment.
                let late = self.alt_space_again.tries > 0;
                self.alt_space_again.done();
                if late { self.alt_space_again.due = Some(Instant::now() + Duration::from_secs(1)); return; }
                if !std::mem::replace(&mut self.alt_space_said, true) { crate::menus::bar_says(app, "Another program uses Alt + Space. Spotlight still opens from the menu bar."); }
            }
        }
    }

    fn reserve_when_settled(&mut self, app: &AppHandle) {
        if self.reserve_again.take(Instant::now()) { self.settle.now(); }
        let Some(((top, bottom), again)) = self.settle.take(Instant::now()) else { return };
        let mut all = true;
        for (slot, label, edge, size) in [(&mut self.top, "menubar", appbar::Edge::Top, top), (&mut self.bottom, "dock", appbar::Edge::Bottom, bottom)] {
            if !again && slot.as_ref().map_or(0, |r| r.0) == size { continue; }
            *slot = None; // give the old space back first
            if size == 0 { continue; }
            match reserve(&self.live, app, label, edge, size) {
                Ok(r) => *slot = Some((size, r)),
                Err(e) => {
                    all = false;
                    if self.reserve_again.tries == 0 { log(&format!("screen space for the {label}, tried again until it works: {e}")); }
                }
            }
        }
        if all { self.reserve_again.done(); } else { self.reserve_again.failed(Instant::now()); }
    }

    /// The taskbar is wanted hidden, and at the last try Windows did not do it.
    fn hide_when_it_can(&mut self, app: &AppHandle) {
        if !self.hide_again.take(Instant::now()) || GATE.closing.load(SeqCst) || PANICKED.load(SeqCst) { return; }
        let st = app.state::<AppState>();
        if !lock(&st.settings).hide_taskbar { return self.hide_again.done(); }
        match self.hide(app) {
            Ok(()) => {
                self.hide_again.done();
                crate::settings::runs(app, &["hide_taskbar"]);
            }
            Err(e) => {
                self.hide_again.failed(Instant::now());
                crate::settings::idles(app, &["hide_taskbar"], &keeps_trying(e));
            }
        }
    }

    /// Looked at in every turn of the thread, whoever did it: with the taskbar comes or goes its strip of the screen, and ours
    /// lies above it or at the edge. True: the dock has to be placed too.
    fn the_taskbar_moved(&mut self) -> bool {
        let now = (HIDDEN.load(SeqCst), OWED.load(SeqCst));
        let moved = taskbar_moved(std::mem::replace(&mut self.seen, now), now);
        if moved { self.settle.anew(Instant::now()); }
        moved
    }

    fn hide(&mut self, app: &AppHandle) -> Result<(), String> {
        // Without our own bars it is the only one there is, see revive.rs.
        if self.bars.lost || BARS.iter().any(|l| crate::windows_ui::part(app, l).is_none()) { return Err("The taskbar stays while the menu bar or the Dock is missing.".into()); }
        if !self.dog.as_mut().is_some_and(Watchdog::alive) { self.dog = None; }
        let dog = match &mut self.dog {
            Some(d) => d,
            none => none.insert(Watchdog::start(&self.live)?),
        };
        hide_taskbar(&self.live, dog, &state_file(&app.state::<AppState>().dir))
    }

    /// Explorer shows a hidden taskbar again when it likes. Never while closing, after a crash, or when it should be back.
    fn keep_hidden(&self, app: &AppHandle) {
        if !HIDDEN.load(SeqCst) || OWED.load(SeqCst) || PANICKED.load(SeqCst) || GATE.closing.load(SeqCst) { return; }
        if self.dog.is_some() { taskbar::keep_hidden(&state_file(&app.state::<AppState>().dir)); }
    }

    /// While the taskbar is hidden its watchdog must live. If it is gone and no new one starts, the taskbar comes back.
    fn watch_the_watchdog(&mut self, app: &AppHandle) {
        if OWED.load(SeqCst) { return restore_taskbar(); }
        if !HIDDEN.load(SeqCst) || self.dog.as_mut().is_some_and(Watchdog::alive) { return; }
        match Watchdog::start(&self.live) {
            Ok(d) => self.dog = Some(d),
            Err(e) => {
                log(&format!("the watchdog stopped and could not be started again, so the taskbar is back: {e}"));
                restore_taskbar();
                self.hide_again.failed(Instant::now());
                crate::settings::idles(app, &["hide_taskbar"], &keeps_trying(e));
            }
        }
    }

    /// The taskbar was hidden because ours are there: when one of them is not, it comes back until ours are well again.
    fn watch_the_bars(&mut self, app: &AppHandle) {
        let now = Instant::now();
        if !BARS.iter().any(|l| native::has(l)) || !self.bars.rest(now).is_zero() { return; }
        let there = || BARS.map(|l| !native::has(l) || native::window(l).is_some_and(answers));
        let need = self.bars.look(now, (!away()).then(there));
        if need.back {
            log("the menu bar or the dock is gone or hangs, so the taskbar of Windows is back");
            restore_taskbar();
            self.hide_again.failed(Instant::now());
        }
        for (label, _) in BARS.into_iter().zip(need.anew).filter(|(_, anew)| *anew) {
            log(&format!("the {label} starts again"));
            native::anew(app, label);
        }
        if need.well {
            self.hide_again.now(Instant::now());
            self.settle.anew(Instant::now()); // the old strips belong to a window that is gone
        }
    }

    const KEEP: Duration = Duration::from_millis(150);

    /// How long the thread may sleep before it has something to do.
    fn idle(&self) -> Option<Duration> {
        let settle = self.settle.due.map(|d| d.saturating_duration_since(Instant::now()));
        let taskbar = if OWED.load(SeqCst) { Some(Duration::from_secs(5)) } else { HIDDEN.load(SeqCst).then_some(Self::KEEP) };
        let again = [self.hide_again.due, self.reserve_again.due, self.alt_space_again.due].into_iter().flatten().map(|d| d.saturating_duration_since(Instant::now()));
        let bars = BARS.iter().any(|l| native::has(l)).then(|| self.bars.rest(Instant::now()));
        settle.into_iter().chain(taskbar).chain(again).chain(bars).min()
    }
}

fn system_thread(app: AppHandle, mut system: Option<System>, jobs: Receiver<Job>) {
    loop {
        let first = match system.as_ref().and_then(System::idle) {
            Some(wait) => match jobs.recv_timeout(wait) {
                Ok(job) => Some(job),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
            None => match jobs.recv() {
                Ok(job) => Some(job),
                Err(_) => return,
            },
        };
        // Everything that is waiting at once: only the newest settings count, but every caller gets an answer.
        let (mut apply, mut again, mut replies, mut quit) = (false, false, Vec::new(), None);
        for job in first.into_iter().chain(jobs.try_iter()) {
            match job {
                Job::Apply { again: a, reply } => {
                    (apply, again) = (true, again || a);
                    replies.extend(reply);
                }
                Job::Quit(done) => quit = Some(done),
            }
        }
        if let Some(done) = quit {
            drop(system.take()); // unhooks the keyboard and gives the screen space back
            restore_taskbar();
            for r in replies { let _ = r.send(Vec::new()); }
            let _ = done.send(());
            return;
        }
        let failed = match (&mut system, apply) {
            (Some(s), true) => s.apply(&app, again),
            _ => Vec::new(),
        };
        // Said at the switches here and nowhere else, before anybody goes on: so an old answer never comes after a new one.
        if apply && system.is_some() { crate::settings::stands(&app, &failed); }
        for r in replies.drain(..) { let _ = r.send(failed.clone()); }
        let mut moved = false;
        if let Some(s) = system.as_mut() {
            s.reserve_when_settled(&app);
            s.watch_the_watchdog(&app);
            s.watch_the_bars(&app);
            s.hide_when_it_can(&app);
            if s.alt_space_again.take(Instant::now()) { s.hold_alt_space(&app); }
            s.keep_hidden(&app);
            moved = s.the_taskbar_moved();
        }
        if apply || moved { windows_ui::place_bars(&app); } // the dock stands on the taskbar
    }
}

pub fn start_system(app: &AppHandle) {
    let (tx, rx) = channel();
    let (st, app2) = (app.state::<AppState>(), app.clone());
    let safe = st.safe;
    let thread = std::thread::Builder::new().name(SYSTEM_THREAD.into()).spawn(move || system_thread(app2, System::new(safe), rx));
    if let Err(e) = thread { log(&format!("no thread for the system: {e}")); }
    let _ = tx.send(Job::Apply { again: false, reply: None });
    *lock(&st.jobs) = Some(tx);
}

fn send(app: &AppHandle, job: Job) -> bool { lock(&app.state::<AppState>().jobs).as_ref().is_some_and(|tx| tx.send(job).is_ok()) }

/// Make Windows match the settings and say what did not work. Not on the UI thread. Nothing when Windows is too busy to answer:
/// the thread says at the switches how it went, whenever that is.
pub fn apply(app: &AppHandle) -> Vec<Failure> {
    let (tx, rx) = channel();
    if !send(app, Job::Apply { again: false, reply: Some(tx) }) { return Vec::new(); }
    rx.recv_timeout(Duration::from_secs(8)).unwrap_or_default()
}

/// The monitor changed or Explorer restarted: reserve the space anew, and hide the new taskbar when it should be hidden.
pub fn apply_again(app: &AppHandle) { send(app, Job::Apply { again: true, reply: None }); }

/// Leave the desktop as we found it. Called by quit(), `--quit` and the exit event; the second call waits for the first and only looks after the taskbar.
pub fn shutdown(app: &AppHandle) {
    static DONE: Mutex<bool> = Mutex::new(false);
    GATE.close(); // first: no hide may start after this
    restore_taskbar();
    let mut done_before = lock(&DONE);
    if std::mem::replace(&mut *done_before, true) { return; }
    // All at once, and none of them may keep us from leaving: they wait for Windows and for other programs.
    let (done, ended) = channel();
    for stop in [crate::notes::stop as fn(), crate::genie::stop, crate::lights::stop, crate::frames::stop, crate::cursor::stop, crate::wallpaper::stop, crate::saver::stop, crate::mission::stop, crate::switcher::stop,
        crate::folders::stop, crate::desktop::stop, crate::hud::stop, crate::glassy::stop, crate::dialogs::stop] {
        let done = done.clone();
        let theirs = done.clone();
        if !aside(move || { crate::background::guard(stop); let _ = theirs.send(()); }) { crate::background::guard(stop); let _ = done.send(()); }
    }
    let until = Instant::now() + Duration::from_millis(2500); // for everything below. The clock screen needs 2 s when Windows is slow to lock
    for _ in 0..14 { let _ = ended.recv_timeout(until.saturating_duration_since(Instant::now())); }
    let (tx, rx) = channel();
    // If the system thread does not answer in time (stuck in Windows), the watchdog puts the taskbar back once we are gone.
    if send(app, Job::Quit(tx)) { let _ = rx.recv_timeout(until.saturating_duration_since(Instant::now()).max(Duration::from_millis(300))); }
    *lock(&app.state::<AppState>().jobs) = None;
    GATE.finish(restore_taskbar); // last: also undoes a hide that was under way when we closed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicU32;

    #[test]
    fn the_helper_has_a_name_of_its_own() {
        let dir = std::env::temp_dir().join(format!("mac_into_pc-helper-{}", std::process::id()));
        let (exe, to) = (dir.join("Mac_into_pc.exe"), dir.join("helper"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&exe, b"one").unwrap();
        let first = under_another_name(&exe, &to);
        assert_eq!((first.file_name().unwrap(), std::fs::read(&first).unwrap()), ("Mac_into_pc Helper.exe".as_ref(), b"one".to_vec()));
        assert_eq!(under_another_name(&exe, &to), first, "again the same");
        // An update puts a new file in place of the old one: the old name must not live on.
        std::fs::remove_file(&exe).unwrap();
        std::fs::write(&exe, b"number two").unwrap();
        let second = under_another_name(&exe, &to);
        assert_eq!(std::fs::read(&second).unwrap(), b"number two");
        assert_eq!(under_another_name(&dir.join("gone.exe"), &to), dir.join("gone.exe"), "no second name: the program itself");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_safe_run_never_gets_permission() {
        assert!(Live::new(true).is_none());
        assert!(System::new(true).is_none());
        assert!(System::new(false).is_some());
    }

    #[test]
    fn only_short_plain_sentences_reach_the_user() {
        assert_eq!(plain("That folder is gone.".into(), "x"), "That folder is gone.");
        assert_eq!(plain("cannot open C:\\x: access denied".into(), "That could not be opened."), "That could not be opened.");
        assert_eq!(plain(format!("{}.", "A".repeat(90)), "Too long."), "Too long.");
    }

    #[test]
    fn shutdown_restores_then_the_hide_of_another_thread_arrives() {
        let gate = Arc::new(Gate::new());
        let (hides, restores) = (Arc::new(AtomicU32::new(0)), AtomicU32::new(0));
        // Shutdown, in its order: close, restore, ..., finish.
        gate.close();
        restores.fetch_add(1, SeqCst);
        let late = {
            let (gate, hides) = (gate.clone(), hides.clone());
            std::thread::spawn(move || gate.hide(|| { hides.fetch_add(1, SeqCst); Ok(()) }))
        };
        assert!(late.join().unwrap().is_err(), "too late: refused");
        gate.finish(|| { restores.fetch_add(1, SeqCst); });
        assert_eq!((hides.load(SeqCst), restores.load(SeqCst)), (0, 1), "never hidden, so nothing more to undo");
    }

    #[test]
    fn a_hide_under_way_when_shutdown_begins_is_undone_at_the_end() {
        let gate = Gate::new();
        let restores = AtomicU32::new(0);
        assert!(gate.hide(|| { gate.close(); Ok(()) }).is_ok(), "shutdown begins while the taskbar is being hidden");
        gate.finish(|| { restores.fetch_add(1, SeqCst); });
        assert_eq!(restores.load(SeqCst), 1);
    }

    #[test]
    fn a_restore_that_failed_is_owed_until_it_works() {
        let (hidden, owed) = (AtomicBool::new(true), AtomicBool::new(false));
        for _ in 0..3 {
            put_back(&hidden, &owed, || Err("Explorer is busy".into()));
            assert!(hidden.load(SeqCst) && owed.load(SeqCst));
        }
        put_back(&hidden, &owed, || Ok(()));
        assert!(!hidden.load(SeqCst) && !owed.load(SeqCst));
    }

    #[test]
    fn only_the_two_threads_that_matter_bring_the_taskbar_back() {
        assert!(fatal(true, Some("main")) && fatal(true, None) && fatal(false, Some(SYSTEM_THREAD)));
        assert!(!fatal(false, None) && !fatal(false, Some("vt-system")));
    }

    #[test]
    fn what_windows_did_not_do_is_tried_again_until_it_does() {
        let t = Instant::now();
        let (mut a, mut now, mut gaps) = (Again::default(), t, Vec::new());
        assert!(!a.take(t), "nothing failed yet");
        for _ in 0..8 {
            a.failed(now);
            let due = a.due.unwrap();
            gaps.push((due - now).as_secs());
            assert!(!a.take(due - Duration::from_millis(1)));
            assert!(a.take(due) && !a.take(due), "once");
            now = due;
        }
        assert_eq!(gaps, [1, 2, 4, 8, 16, 30, 30, 30], "it never gives up");
        a.failed(now);
        a.done();
        assert!(!a.take(now + Duration::from_secs(99)));
        a.failed(now);
        assert_eq!(a.due, Some(now + Duration::from_secs(1)), "the next time it starts from the beginning");
    }

    #[test]
    fn a_bar_that_is_silent_twice_brings_the_taskbar_back_and_starts_again() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let (both, no_bar, no_dock) = (Some([true; 2]), Some([false, true]), Some([true, false]));
        let calm = Need::default();
        let mut b = Bars::default();
        assert!(b.rest(t).is_zero());
        assert_eq!(b.look(t, no_bar), calm, "they are just starting");
        assert_eq!(b.rest(at(2)), Duration::from_secs(3));
        assert_eq!((b.look(at(5), no_bar), b.look(at(10), both), b.look(at(15), no_bar)), (Need::default(), Need::default(), Need::default()), "busy for a moment");
        assert_eq!(b.look(at(20), no_bar), Need { back: true, anew: [true, false], well: false });
        assert!(b.lost, "and as long as that is so nobody hides the taskbar");
        // The new one hangs too: once a minute it is tried again.
        for s in (25..80).step_by(5) { assert_eq!(b.look(at(s), no_bar), calm, "{s}"); }
        assert_eq!(b.look(at(80), no_bar), Need { anew: [true, false], ..Need::default() });
        assert_eq!(b.look(at(85), both), Need { well: true, ..Need::default() });
        assert_eq!((b.look(at(90), both), b.lost), (Need::default(), false), "once");
        // Another time it is the other one, and its minute is its own.
        b.look(at(95), no_dock);
        assert_eq!(b.look(at(100), no_dock), Need { back: true, anew: [false, true], well: false });
    }

    #[test]
    fn silence_says_nothing_while_the_pc_sleeps_or_is_locked() {
        let t = Instant::now();
        let at = |s| t + Duration::from_secs(s);
        let none = Some([false; 2]);
        let mut b = Bars::default();
        b.look(t, none);
        assert_eq!((b.look(at(5), none), b.look(at(10), None), b.look(at(15), none)), (Need::default(), Need::default(), Need::default()), "locked in between: it counts anew");
        assert_eq!(b.look(at(3600), none), Need::default(), "an hour without a look: it slept");
        assert_eq!(b.look(at(3605), none), Need::default());
        assert!(b.look(at(3610), none).back);
        // Unlocked with a bar that is still dead: the taskbar stays.
        assert_eq!((b.look(at(3615), None), b.look(at(3620), Some([true, false])), b.lost), (Need::default(), Need::default(), true));
    }

    /// Windows that nobody sees: one whose thread takes messages, one whose thread hangs, one that is gone.
    #[test]
    fn a_window_whose_thread_hangs_does_not_answer() {
        use windows::Win32::UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, DispatchMessageW, PeekMessageW, HWND_MESSAGE, PM_REMOVE};
        let stop = Arc::new(AtomicBool::new(false));
        let make = |hangs: bool| {
            let ((tx, rx), stop) = (channel(), stop.clone());
            let t = std::thread::spawn(move || unsafe {
                let h = CreateWindowExW(Default::default(), w!("STATIC"), w!("a test"), Default::default(), 0, 0, 0, 0, Some(HWND_MESSAGE), None, None, None).unwrap();
                tx.send(h.0 as isize).unwrap();
                let mut m = MSG::default();
                while !stop.load(SeqCst) {
                    if !hangs { while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); } }
                    std::thread::sleep(Duration::from_millis(5));
                }
                DestroyWindow(h).unwrap();
            });
            (t, rx.recv().unwrap())
        };
        let ((well, a), (hung, b)) = (make(false), make(true));
        assert!(answers(HWND(a as _)));
        let asked = Instant::now();
        assert!(!answers(HWND(b as _)) && asked.elapsed() < Duration::from_secs(3));
        stop.store(true, SeqCst);
        for t in [well, hung] { t.join().unwrap(); }
        assert!(!answers(HWND(a as _)) && !answers(HWND(b as _)));
    }

    #[test]
    fn the_strips_follow_the_taskbar_and_not_a_try() {
        let (there, away, owed) = ((false, false), (true, false), (true, true));
        assert!(taskbar_moved(there, away) && taskbar_moved(away, there));
        assert!(!taskbar_moved(there, there) && !taskbar_moved(away, away));
        assert!(!taskbar_moved(there, owed), "nothing is known yet: good strips stay");
        assert!(!taskbar_moved(owed, owed));
        assert!(taskbar_moved(owed, away) && taskbar_moved(owed, there));
    }

    #[test]
    fn a_helper_that_starts_late_is_no_failure() {
        let (tries, pauses) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
        let start = |works_at: u32| { tries.set(0); pauses.set(0); in_three_tries(|| { tries.set(tries.get() + 1); (tries.get() == works_at).then_some(works_at) }, || pauses.set(pauses.get() + 1)) };
        assert_eq!((start(1), tries.get(), pauses.get()), (Some(1), 1, 0));
        assert_eq!((start(3), tries.get(), pauses.get()), (Some(3), 3, 2));
        assert_eq!((start(9), tries.get(), pauses.get()), (None, 3, 2));
    }

    #[test]
    fn the_reason_at_the_switch_is_short_enough() {
        for why in ["The Windows taskbar was not found. Explorer may be restarting.", "The taskbar stays while the menu bar or the Dock is missing.", "Mac_into_pc could not reach the Windows taskbar."] {
            let said = keeps_trying(why.into());
            assert_eq!(plain(said.clone(), "x"), said);
        }
        assert!(!keeps_trying("The Windows taskbar is already hidden by another program, so Mac_into_pc leaves it alone.".into()).contains("trying"));
    }

    #[test]
    fn screen_space_is_reserved_400_ms_after_the_last_change() {
        let t = Instant::now();
        let at = |ms| t + Duration::from_millis(ms);
        let mut s = Settle::default();
        s.ask((45, 110), false, at(0));
        assert_eq!(s.take(at(399)), None);
        s.ask((45, 113), false, at(300)); // the slider moves on
        assert_eq!(s.take(at(600)), None);
        assert_eq!(s.take(at(700)), Some(((45, 113), false)));
        assert_eq!(s.take(at(2000)), None, "once");
        s.ask((45, 113), false, at(2000));
        assert_eq!(s.take(at(3000)), None, "same size: nothing to do");
        s.ask((45, 113), true, at(3000));
        assert_eq!(s.take(at(3400)), Some(((45, 113), true)), "Explorer restarted: reserve again");
        s.anew(at(4000));
        assert_eq!(s.take(at(4400)), Some(((45, 113), true)), "the taskbar went late");
        s.now();
        assert_eq!(s.take(Instant::now()), Some(((45, 113), false)), "it could not be reserved: once more");
    }
}
