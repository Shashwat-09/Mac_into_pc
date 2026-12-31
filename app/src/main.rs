#![windows_subsystem = "windows"]
//! Mac_into_pc: arguments, one instance, start-up.
#![recursion_limit = "256"]
mod account;
mod backdrop;
mod background;
mod commands;
mod cursor;
mod desktop;
mod dialogs;
mod dnd;
mod dock;
mod drops;
mod finder;
mod folders;
mod frames;
mod genie;
mod glassy;
mod grid;
mod hud;
mod icons;
mod island;
mod large;
mod lens;
mod light;
mod lights;
mod lockscreen;
mod look;
mod menus;
mod mission;
mod mouse;
mod moved;
#[allow(dead_code, unused_imports)] // until every part is there and uses what stands ready for it
mod native;
mod notes;
mod peek;
mod protocol;
mod revive;
mod saver;
mod settings;
mod shots;
mod small;
mod sound;
mod state;
mod switcher;
mod tags;
mod tile;
mod tray;
mod wallpaper;
mod weather;
mod widgets;
mod widgets_more;
mod windows_ui;

use std::{path::{Path, PathBuf}, sync::atomic::{AtomicBool, Ordering::SeqCst}};
use tauri::{AppHandle, Manager, RunEvent};
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{CreateEventW, CreateMutexW, OpenMutexW, ReleaseMutex, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::UI::WindowsAndMessaging::{AllowSetForegroundWindow, MessageBoxW, ASFW_ANY, MB_ICONERROR, MB_OK};

#[derive(Debug, PartialEq)]
enum Mode { Watchdog(u32), RestoreTaskbar, Quit, Run { safe: bool } }

fn mode(args: &[String]) -> Result<Mode, String> {
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--watchdog", pid] => pid.parse().map(Mode::Watchdog).map_err(|_| "--watchdog needs a process id.".into()),
        ["--restore-taskbar"] => Ok(Mode::RestoreTaskbar),
        ["--quit"] => Ok(Mode::Quit),
        [] => Ok(Mode::Run { safe: false }),
        ["--safe"] => Ok(Mode::Run { safe: true }),
        _ => Err("Usage: mac_into_pc [--safe | --quit | --restore-taskbar | --watchdog <pid>]".into()),
    }
}

fn data_dir() -> PathBuf {
    match std::env::var_os("MAC_INTO_PC_DATA_DIR").filter(|d| !d.is_empty()) {
        Some(d) => PathBuf::from(d),
        None => PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_else(|| std::env::temp_dir().into_os_string())).join("Mac_into_pc"),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dir = data_dir();
    let _ = std::fs::create_dir_all(&dir);
    match mode(&args) {
        Ok(Mode::Watchdog(pid)) => {
            lockscreen::ends_last(true);
            // First of all, and waiting for nobody: when Mac_into_pc died on its lock screen, the desktop is open.
            let (dog, live) = (lockscreen::Dog::new(pid, &dir), names(&dir).live);
            let locks = std::thread::spawn(move || {
                vt_win::taskbar::wait_for_exit(pid);
                use vt_system::idle;
                let heard = lockscreen::Locks::default();
                let ask = || heard.ask(idle::other_desktop(), || vt_system::power::action("lock"));
                dog.after(&ask, &|| heard.has(idle::now(), idle::locked(), idle::other_desktop()), &|| exists(&live), &|| std::thread::sleep(std::time::Duration::from_millis(500)));
            });
            // Both at once: a taskbar that does not come back must not keep the banners outside the screen.
            let (names, dir2) = (names(&dir), dir.clone());
            let others = std::thread::spawn(move || {
                vt_win::taskbar::wait_for_exit(pid);
                let genie = || genie::rescue(&dir2);
                let steps: [&dyn Fn(); 7] = [&vt_win::folders::restore, &vt_win::cursor::restore, &vt_win::frames::restore_all, &vt_win::caps::restore, &vt_win::glassy::restore_all, &vt_win::deskicons::restore, &genie];
                put_all_back(&|| exists(&names.live), &names.back, &steps, &notes::rescue, &vt_win::small_places::mend, &|| std::thread::sleep(std::time::Duration::from_millis(500)));
            });
            vt_win::taskbar::watchdog(pid, &state::state_file(&dir));
            let _ = others.join();
            let _ = locks.join();
        }
        Ok(Mode::RestoreTaskbar) => {
            if let Err(e) = vt_win::taskbar::restore(&state::state_file(&dir)) {
                state::log(&e);
                std::process::exit(1);
            }
        }
        Ok(Mode::Quit) => quit_running(&dir),
        Ok(Mode::Run { safe }) => run(dir, safe),
        Err(e) => {
            state::log(&e);
            std::process::exit(2);
        }
    }
}

/// What a helper does for ten seconds after the end of its Mac_into_pc. As soon as a new one is there (`live`) it leaves everything
/// to that one, which puts these things back itself when it starts, and changes them again.
fn put_all_back(live: &dyn Fn() -> bool, turn: &HSTRING, steps: &[&dyn Fn()], rescue: &dyn Fn(), mend: &dyn Fn(bool), wait: &dyn Fn()) {
    let (mut done, mut newer, mut calm) = (false, false, 0);
    for n in 0..20 {
        // There are two helpers. A window that is told twice to become maximised ends with the wrong size. And while one waits
        // for its turn, a new Mac_into_pc may have come.
        if !done { in_turn(turn, || done = steps.iter().all(|step| { let free = !live(); if free { step(); } free })); }
        if live() {
            (newer, calm) = (true, 0);
        } else if done {
            rescue(); // a last move of the banners may still land after the end of its program
            // Windows moves some of the small places itself first. The notes about them belong to the newest run.
            if calm >= 3 { mend(n == 19 && !newer); }
            calm += 1;
        }
        wait();
    }
}

/// Names of the kernel objects of the Mac_into_pc that uses this data folder. `live` is only there while one runs that may change
/// the desktop: not with `--safe`, and not while `--quit` waits.
struct Names { running: HSTRING, settings: HSTRING, quit: HSTRING, back: HSTRING, live: HSTRING }
fn names(dir: &Path) -> Names { names_of("Mac_into_pc", dir) }
fn names_of(app: &str, dir: &Path) -> Names {
    let id = dir.to_string_lossy().to_lowercase().bytes().fold(0xcbf29ce484222325u64, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3));
    let name = |what: &str| HSTRING::from(format!("Local\\{app}-{id:016x}{what}"));
    Names { running: name(""), settings: name("-settings"), quit: name("-quit"), back: name("-back"), live: name("-live") }
}

/// One Mac_into_pc per data folder. The first one owns the `running` mutex for its whole life, so that `--quit` can wait for
/// its end. A second start asks the first to show its settings, then leaves. Returns the settings and quit events.
fn first_instance(dir: &Path, safe: bool) -> Option<(isize, isize)> {
    let n = names(dir);
    unsafe {
        let settings = CreateEventW(None, false, false, &n.settings).ok();
        let quit = CreateEventW(None, false, false, &n.quit).ok();
        let _mutex = CreateMutexW(None, true, &n.running).ok()?; // never closed: it goes with the process
        if GetLastError() == ERROR_ALREADY_EXISTS {
            let _ = AllowSetForegroundWindow(ASFW_ANY); // so that the first one may bring its window to the front
            if let Some(e) = settings { let _ = SetEvent(e); }
            return None;
        }
        if !safe { let _live = CreateMutexW(None, true, &n.live); } // never closed either
        Some((settings.map_or(0, |e| e.0 as isize), quit.map_or(0, |e| e.0 as isize)))
    }
}

/// One process after the other. One that hangs is waited for five seconds.
fn in_turn(name: &HSTRING, work: impl FnOnce()) {
    unsafe {
        let turn = CreateMutexW(None, false, name).ok();
        let mine = turn.is_some_and(|t| matches!(WaitForSingleObject(t, 5000), WAIT_OBJECT_0 | WAIT_ABANDONED));
        work();
        if let Some(t) = turn {
            if mine { let _ = ReleaseMutex(t); }
            let _ = CloseHandle(t);
        }
    }
}

fn exists(name: &HSTRING) -> bool {
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, name).map(|h| { let _ = CloseHandle(h); }).is_ok() }
}

/// `--quit`: ask the Mac_into_pc of this data folder to close properly, wait for it up to 6 s, then make sure the taskbar is back.
fn quit_running(dir: &Path) {
    ask_to_quit(&names(dir), 6000);
    let file = state::state_file(dir);
    if file.exists() {
        if let Err(e) = vt_win::taskbar::restore(&file) { state::log(&e); }
    }
}
/// False: it still runs after `wait` milliseconds.
fn ask_to_quit(n: &Names, wait: u32) -> bool {
    let mut gone = true;
    unsafe {
        if let Ok(running) = CreateMutexW(None, false, &n.running) {
            if GetLastError() == ERROR_ALREADY_EXISTS {
                if let Ok(quit) = CreateEventW(None, false, false, &n.quit) {
                    let _ = SetEvent(quit);
                    let _ = CloseHandle(quit);
                }
                // Abandoned, that is: its owner ended. A timeout leaves the rest to the restore below and to the watchdog.
                gone = matches!(WaitForSingleObject(running, wait), WAIT_OBJECT_0 | WAIT_ABANDONED);
            }
            let _ = CloseHandle(running);
        }
    }
    gone
}

/// What the app had saved under its old name comes along. Two of them at once would fight over the desktop, so the old one is asked to quit.
fn from_the_old_name(dir: &Path, safe: bool) {
    let Some(old) = moved::old_folder(dir) else { return };
    if !safe {
        let n = names_of(moved::OLD, &old);
        // Never closed: its helpers leave everything alone while they see this one, as after an update.
        let _live = unsafe { CreateMutexW(None, false, &n.live) };
        // Longer than for `--quit`: while Explorer restarts, it waits for the taskbar before it leaves.
        if !ask_to_quit(&n, 20_000) { fail("The older version, Vitrine, is still running. Quit it, then start Mac_into_pc again."); }
        in_turn(&n.back, || {});
        moved::forget_autostart();
    }
    moved::take_over(&old, dir);
}

/// Tell the user and leave. Nothing has been changed on the desktop at this point.
fn fail(text: &str) -> ! {
    state::log(text);
    unsafe { MessageBoxW(None, &HSTRING::from(text), &HSTRING::from("Mac_into_pc"), MB_OK | MB_ICONERROR) };
    std::process::exit(1);
}

fn run(dir: PathBuf, safe: bool) {
    let Some(events) = first_instance(&dir, safe) else { return };
    from_the_old_name(&dir, safe);
    // Else it takes a worker for every core, 32 here, and ours only hand the work on.
    if let Ok(r) = tokio::runtime::Builder::new_multi_thread().worker_threads(4).thread_name("mac_into_pc works").enable_all().build() {
        tauri::async_runtime::set(Box::leak(Box::new(r)).handle().clone());
    }
    state::prepare_restore(&dir, safe);
    state::recover(); // first: a run that crashed may have left the taskbar hidden
    if !safe {
        in_turn(&names(&dir).back, || {}); // a helper of the last run stops now that we are here, after the step it is at
        vt_win::small_places::note(); // before the menu bar takes its room
    }
    let mut settings = settings::load(&dir, settings::first_pins);
    if safe { settings::without_welcome(&mut settings); }
    let engine = vt_search::Engine::open(&dir, dock::user_folders());
    let welcomed = settings.welcomed;
    let app_state = state::AppState::new(safe, dir, settings, engine, vt_win::primary_monitor());

    let built = tauri::Builder::default()
        .manage(app_state)
        .register_asynchronous_uri_scheme_protocol("vt", protocol::handle)
        .invoke_handler(tauri::generate_handler![
            commands::get_settings,
            commands::set_settings,
            commands::status,
            commands::set_control,
            commands::wifi_networks,
            commands::wifi_join,
            commands::windows,
            commands::front,
            commands::window_action,
            commands::show_desktop,
            commands::launch,
            commands::reveal,
            commands::dock_items,
            large::large_apps,
            commands::dock_pin,
            commands::dock_unpin,
            commands::dock_reorder,
            commands::folder_items,
            commands::search,
            commands::apps,
            commands::quicklook,
            commands::quicklook_current,
            commands::open_panel,
            commands::panel_current,
            commands::search_current,
            commands::apps_current,
            commands::open_window,
            commands::settings_page,
            settings::parts_idle,
            commands::close_me,
            commands::resize_me,
            commands::hot_rects,
            commands::look,
            commands::quit,
            grid::grid_get,
            grid::grid_set,
            peek::window_top,
            peek::set_window_top,
            peek::bin_state,
            shots::shot_begin,
            shots::shot_current,
            shots::shot_shown,
            shots::shot_take,
            shots::shot_card,
            shots::shot_action,
            sound::sound_apps,
            sound::sound_set_app,
            sound::sound_outputs,
            sound::sound_set_output,
            tray::tray_items,
            tray::tray_click,
            weather::weather_now,
            weather::weather_find,
            icons::icon_packs,
            icons::icon_set,
            notes::notes,
            notes::notes_ask,
            notes::note_open,
            notes::note_clear,
            notes::notes_clear,
            notes::banner_current,
            menus::menu_do,
            menus::menu_word,
            menus::menu_ask,
            menus::alert_state,
            menus::alert_answer,
            menus::alert_size,
            menus::pc_facts,
            menus::force_list,
            menus::force_end,
            menus::force_key,
            tile::tile_state,
            tile::tile_sub,
            tile::tile_do,
            tile::tile_at,
            island::island,
            genie::dock_slots,
            lens::dock_glass,
            windows_ui::window_drawn,
            finder::finder_open,
            finder::finder_start,
            finder::finder_window,
            finder::folder_list,
            finder::folder_find,
            finder::folder_places,
            finder::folder_watch,
            finder::file_info,
            finder::file_do,
            finder::file_drag,
            finder::copy_state,
            finder::copy_stop,
            finder::copy_hide,
            finder::replace_state,
            finder::replace_answer,
            finder::info,
            finder::info_more,
            finder::info_count,
            finder::info_mark,
            finder::info_note,
            finder::info_app,
            finder::info_choose,
            wallpaper::wallpaper_state,
            wallpaper::pick_file,
            wallpaper::wallpaper_still,
            wallpaper::wallpaper_failed,
            saver::saver_begin,
            saver::saver_end,
            saver::saver_state,
            saver::lock_picture,
            saver::lock_begin,
            saver::lock_do,
            mission::mission_open,
            mission::mission_state,
            mission::mission_place,
            mission::mission_drag,
            mission::mission_move,
            mission::mission_close,
            mission::mission_desk,
            mission::mission_shot,
            switcher::switcher_state,
            switcher::switcher_pick,
            desktop::desktop_state,
            desktop::desktop_save,
            desktop::desktop_menu,
            hud::hud_state,
            widgets::widgets_get,
            widgets::widgets_do,
            widgets::widgets_edit,
            widgets::widget_devices,
            widgets::widget_disks,
            widgets::widget_photos,
            native::cards::show::widget_card,
            native::cards::show::widget_tap,
            widgets_more::widget_screen_time,
            widgets_more::widget_rates,
            widgets_more::widget_calendar,
            small::small_open,
            small::small_start,
            small::small_size,
            small::small_close,
            account::account,
            account::settings_zoom,
            tags::tags_get,
            tags::tags_set,
            dialogs::chooser_start,
            dialogs::chooser_shape,
            dialogs::chooser_drawn,
            dialogs::chooser_type,
            dialogs::chooser_answer,
            dialogs::chooser_keep,
            dialogs::chooser_cancel,
            dialogs::chooser_windows,
            dnd::dnd_get,
            dnd::dnd_set,
        ])
        .on_window_event(windows_ui::on_event)
        .setup(move |app| {
            let app = app.handle().clone();
            // Our bars never go down with the windows of the programs.
            vt_win::upright::stay_up();
            let _ = vt_draw::ON_THREAD.set(vt_win::upright::stay_up);
            // Tauri turns an error from here into a panic, so a failure is shown and ends the run here,
            // before the system thread has touched the taskbar, the keyboard or the screen space.
            if let Err(e) = windows_ui::create_first(&app) { fail(&format!("Mac_into_pc could not open its windows: {e}")); }
            // These only read, and look after our own bars.
            background::start(&app);
            mouse::start(&app);
            island::start(&app);
            native::start(&app);
            begin(&app);
            if !safe { vt_win::upright::helpers_up(std::time::Duration::ZERO); } // small bars left from before
            wait_for_requests(&app, events);
            if !welcomed { later(&app, |app| commands::open_settings(app, None)); }
            Ok(())
        })
        .build(context());

    match built {
        Ok(app) => app.run(|app, event| {
            match event {
                // The last page went, and with it the browser. The bars and everything behind them go on.
                RunEvent::ExitRequested { code, api, .. } if lives_on(code, state::is_closing()) => api.prevent_exit(),
                RunEvent::Exit => state::shutdown(app),
                _ => {}
            }
        }),
        Err(e) => fail(&format!("Mac_into_pc could not start: {e}")),
    }
}

fn context() -> tauri::Context { tauri::generate_context!() }

/// Only somebody who asks for the end gives a code: Quit, and `--quit`. Without one it is just that no window is left.
fn lives_on(code: Option<i32>, closing: bool) -> bool { code.is_none() && !closing }

/// Parts that start one after the other, all of them once.
struct Parts<A: 'static> { begun: AtomicBool, list: &'static [fn(&A)] }
impl<A> Parts<A> {
    fn begin(&self, a: &A, may: bool) {
        if !may || self.begun.swap(true, SeqCst) { return; }
        for start in self.list { start(a); }
    }
}

/// Everything that changes the PC, listens to its keys or touches the windows of other programs.
static PARTS: Parts<AppHandle> = Parts {
    begun: AtomicBool::new(false),
    list: &[
        state::start_system, tray::start, shots::start, weather::start, notes::start, genie::start, lights::start, frames::start, cursor::start,
        wallpaper::start, saver::start, mission::start, switcher::start,
        folders::start, desktop::start, hud::start, glassy::start, revive::start, native::start_rest,
    ],
};

/// Called at the start and after every change of the settings: until the button Start of the welcome was pressed nothing happens.
/// A safe run changes nothing anyway and does not wait.
pub fn begin(app: &AppHandle) {
    let st = app.state::<state::AppState>();
    let may = st.safe || state::lock(&st.settings).welcomed;
    PARTS.begin(app, may);
}

fn later(app: &AppHandle, f: fn(&AppHandle) -> Result<(), String>) {
    let app = app.clone();
    crate::background::aside(move || {
        if let Err(e) = f(&app) { state::log(&e); }
    });
}

/// A second start wants the settings; `--quit` wants us gone, properly.
fn wait_for_requests(app: &AppHandle, (settings, quit): (isize, isize)) {
    if settings == 0 || quit == 0 { return; }
    let app = app.clone();
    crate::background::aside(move || loop {
        let handles = [HANDLE(settings as _), HANDLE(quit as _)];
        let which = unsafe { WaitForMultipleObjects(&handles, false, INFINITE) };
        if which == WAIT_OBJECT_0 {
            later(&app, |app| commands::open_settings(app, None));
        } else if which.0 == WAIT_OBJECT_0.0 + 1 {
            state::shutdown(&app);
            app.exit(0);
            return;
        } else {
            return;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_helpers_work_one_after_the_other() {
        let name = names(Path::new("a test of two helpers")).back;
        let (inside, most) = (std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|s| for _ in 0..4 {
            s.spawn(|| in_turn(&name, || {
                most.fetch_max(inside.fetch_add(1, SeqCst) + 1, SeqCst);
                std::thread::sleep(std::time::Duration::from_millis(30));
                inside.fetch_sub(1, SeqCst);
            }));
        });
        assert_eq!((inside.into_inner(), most.into_inner()), (0, 1));
    }

    /// The looks of a helper, one letter each: `s` a step, `r` the banners, `m` and `M` the small places (`M`: the last time), `.` the
    /// wait. A new Mac_into_pc is there at these letters of the log.
    fn log_of(there: impl Fn(usize) -> bool) -> String {
        let log = std::cell::RefCell::new(String::new());
        let say = |c: char| log.borrow_mut().push(c);
        let step = || say('s');
        put_all_back(&|| there(log.borrow().len()), &names(Path::new("a test of the looks")).back, &[&step, &step, &step], &|| say('r'), &|last| say(if last { 'M' } else { 'm' }), &|| say('.'));
        log.into_inner()
    }

    #[test]
    fn a_helper_leaves_everything_to_a_new_mac_into_pc() {
        assert_eq!(log_of(|_| false), format!("sssr.r.r.{}rM.", "rm.".repeat(16)));
        assert_eq!(log_of(|_| true), ".".repeat(20), "a new one was there first");
        // It comes between two steps: not one more.
        assert_eq!(log_of(|at| at >= 2), format!("ss{}", ".".repeat(20)));
        // It comes after five looks, stays for three and ends: the small places wait once more, and their notes are left to its helpers.
        assert_eq!(log_of(|at| (15..=17).contains(&at)), format!("sssr.r.r.rm.rm....r.r.r.{}", "rm.".repeat(9)));
    }

    #[test]
    fn arguments() {
        let m = |a: &[&str]| mode(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(m(&[]), Ok(Mode::Run { safe: false }));
        assert_eq!(m(&["--safe"]), Ok(Mode::Run { safe: true }));
        assert_eq!(m(&["--quit"]), Ok(Mode::Quit));
        assert_eq!(m(&["--watchdog", "4242"]), Ok(Mode::Watchdog(4242)));
        assert_eq!(m(&["--restore-taskbar"]), Ok(Mode::RestoreTaskbar));
        for bad in [&["--watchdog"][..], &["--watchdog", "x"], &["--save"], &["--safe", "--watchdog", "1"], &["--quit", "--safe"]] {
            assert!(m(bad).is_err(), "{bad:?}");
        }
    }

    /// A pretend PC: the setting `welcomed`, and what was started on it.
    #[derive(Default)]
    struct Pc { welcomed: AtomicBool, log: std::sync::Mutex<Vec<&'static str>> }
    impl Pc {
        fn note(&self, what: &'static str) { self.log.lock().unwrap().push(what); }
        fn log(&self) -> Vec<&'static str> { self.log.lock().unwrap().clone() }
    }
    const PRETEND: &[fn(&Pc)] = &[|pc| pc.note("taskbar"), |pc| pc.note("keys"), |pc| pc.note("windows")];

    #[test]
    fn nothing_starts_before_the_button_and_everything_once_after_it() {
        let parts = Parts { begun: AtomicBool::new(false), list: PRETEND };
        let pc = Pc::default();
        let settings_changed = || parts.begin(&pc, pc.welcomed.load(SeqCst));
        for _ in 0..5 { settings_changed(); } // the start of the program, and switches on the sheet
        assert_eq!(pc.log(), [""; 0]);
        pc.welcomed.store(true, SeqCst);
        for _ in 0..3 { settings_changed(); } // the button, pressed twice, and a change after it
        assert_eq!(pc.log(), ["taskbar", "keys", "windows"]);
    }

    #[test]
    fn two_presses_at_the_same_moment_start_it_once() {
        for _ in 0..200 {
            let parts = Parts { begun: AtomicBool::new(false), list: PRETEND };
            let pc = Pc::default();
            std::thread::scope(|s| for _ in 0..4 { s.spawn(|| parts.begin(&pc, true)); });
            assert_eq!(pc.log(), ["taskbar", "keys", "windows"]);
        }
    }

    #[test]
    fn it_lives_on_without_windows_and_ends_when_somebody_says_so() {
        assert!(lives_on(None, false), "the last page is gone");
        assert!(!lives_on(Some(0), false) && !lives_on(Some(0), true), "Quit and --quit, with windows or without");
        assert!(!lives_on(None, true), "on the way out it may go as it likes");
        // Both call exit with a code, after everything was put back.
        let code = include_str!("main.rs");
        assert!(code.contains("state::shutdown(&app);\n            app.exit(0);") || code.contains("state::shutdown(&app);\r\n            app.exit(0);"));
    }

    #[test]
    fn whoever_was_welcomed_or_runs_safe_does_not_wait() {
        let (parts, pc) = (Parts { begun: AtomicBool::new(false), list: PRETEND }, Pc::default());
        parts.begin(&pc, true);
        assert_eq!(pc.log().len(), 3);
    }

    /// The setup itself may only start what reads or belongs to our own bars.
    #[test]
    fn no_part_goes_past_the_button() {
        let code = include_str!("main.rs");
        let setup = code.split(".setup(move |app| {").nth(1).and_then(|s| s.split("begin(&app);").next()).unwrap();
        let started: Vec<_> = setup.lines().filter_map(|l| l.trim().strip_suffix("::start(&app);")).collect();
        assert_eq!(started, ["background", "mouse", "island", "native"]);
        assert!(!setup.contains("start_system"));
        assert_eq!(PARTS.list.len(), 19);
    }

    #[test]
    fn one_mac_into_pc_per_data_folder_whatever_the_case() {
        let (a, b, c) = (names(Path::new("C:\\Users\\Me\\Mac_into_pc")), names(Path::new("c:\\users\\me\\mac_into_pc")), names(Path::new("D:\\test")));
        assert_eq!((a.running.clone(), a.quit.clone()), (b.running, b.quit));
        assert_ne!(a.running, c.running);
        assert!(a.settings.to_string().ends_with("-settings") && a.quit.to_string().ends_with("-quit"));
    }
}
