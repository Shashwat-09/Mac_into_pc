//! The real windows of the dock, on a desktop of their own (CreateDesktopW) that nobody sees: the test starts itself there once more, as in cards/stage.rs.
//! The desktop of the user is never touched, no key is sent and the mouse is not moved: where it is said to be is told to the dock itself.
use super::*;
use crate::native::pics::tests::Here;
use std::sync::{atomic::{AtomicU32, Ordering::Relaxed}, mpsc};
use std::time::{Duration, Instant};
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, RECT, WAIT_OBJECT_0};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows::Win32::System::Threading::*;

/// How many pictures the row has drawn.
pub static PICTURES: AtomicU32 = AtomicU32::new(0);
const STAGE: &str = "MacIntoPcDockTest";

fn desktop_name() -> String {
    let mut name = [0u16; 128];
    let read = unsafe { GetThreadDesktop(GetCurrentThreadId()).and_then(|d| GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 256, None)) };
    let n = name.iter().position(|c| *c == 0).unwrap_or(0);
    read.map(|()| String::from_utf16_lossy(&name[..n])).unwrap_or_default()
}
fn log_of(desktop: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("{desktop}.txt")) }
fn note(text: &str) { use std::io::Write; let _ = std::fs::OpenOptions::new().create(true).append(true).open(log_of(&desktop_name())).and_then(|mut f| writeln!(f, "{text}")); }

#[test]
fn the_windows_of_the_dock_on_a_desktop_that_nobody_sees() {
    let desktop = format!("{STAGE}-{}", std::process::id());
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (name, exe) = (wide(&desktop), std::env::current_exe().unwrap());
    let mut line = wide(&format!("\"{}\" native::dock::stage::part_windows --exact --ignored --nocapture", exe.display()));
    let (ended, code) = unsafe {
        let d = CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), 0x01FF, None).unwrap();
        let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_ptr().cast_mut()), ..Default::default() };
        let mut p = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &start, &mut p).unwrap();
        let ended = WaitForSingleObject(p.hProcess, 90_000) == WAIT_OBJECT_0;
        let mut code = 1;
        let _ = GetExitCodeProcess(p.hProcess, &mut code);
        if !ended { let _ = TerminateProcess(p.hProcess, 1); }
        let _ = (CloseHandle(p.hThread), CloseHandle(p.hProcess), CloseDesktop(d));
        (ended, code)
    };
    let said = std::fs::read_to_string(log_of(&desktop)).unwrap_or_default();
    let _ = std::fs::remove_file(log_of(&desktop));
    println!("{said}");
    assert!(ended && code == 0 && said.contains("to the end"), "ended {ended}, code {code}\n{said}");
}

// ---------- what runs there ----------
/// Our windows that show, the upper ones first: class and place.
fn windows() -> Vec<(String, RECT)> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let (mut c, mut r) = ([0u16; 64], RECT::default());
        unsafe {
            if IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() { let n = GetClassNameW(h, &mut c) as usize; (*(l.0 as *mut Vec<(String, RECT)>)).push((String::from_utf16_lossy(&c[..n]), r)); }
        }
        true.into()
    }
    let mut all: Vec<(String, RECT)> = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    all.retain(|w| w.0.starts_with("MacIntoPc") || w.0 == "VtMenu");
    all
}
fn high(class: &str) -> i32 { windows().iter().find(|w| w.0 == class).map_or(0, |w| w.1.bottom - w.1.top) }
fn soon(what: &str, f: impl Fn() -> bool) { let until = Instant::now() + Duration::from_secs(15); while !f() { assert!(Instant::now() < until, "{what}: {:?}", windows()); std::thread::sleep(Duration::from_millis(5)); } }
fn rest(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
/// Private memory in use, MB.
pub fn memory() -> f64 {
    #[repr(C)]
    #[derive(Default)]
    struct Counters { cb: u32, faults: u32, sizes: [usize; 8], private: usize, now: usize, shared: u64 }
    #[link(name = "kernel32")]
    unsafe extern "system" { fn K32GetProcessMemoryInfo(process: isize, out: *mut Counters, cb: u32) -> i32; }
    let mut c = Counters { cb: size_of::<Counters>() as u32, ..Default::default() };
    assert!(unsafe { K32GetProcessMemoryInfo(-1, &mut c, c.cb) } != 0);
    c.now as f64 / 1048576.
}
/// Work of this process, ms of one core, counted in cycles.
fn worked() -> f64 {
    use windows::Win32::System::WindowsProgramming::QueryProcessCycleTime;
    static MS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let cycles = || { let mut n = 0u64; unsafe { let _ = QueryProcessCycleTime(GetCurrentProcess(), &mut n); } n as f64 };
    // The best of several short looks: on a busy PC others take the processor in between, and then a millisecond seems to have fewer cycles.
    let look = || { let (from, t) = (cycles(), Instant::now()); while t.elapsed() < Duration::from_millis(12) { std::hint::spin_loop(); } (cycles() - from) / (t.elapsed().as_secs_f64() * 1000.) };
    let one = MS.get_or_init(|| (0..12).map(|_| look()).fold(1., f64::max));
    cycles() / one
}
/// Asks the dock on its own thread; what it is told there it does as after an event.
fn on<T: Send + 'static>(s: &Sheet<Msg>, f: impl FnOnce(&mut Bar) -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    s.send(Msg::Try(Box::new(move |b| { let _ = tx.send(f(b)); })));
    rx.recv_timeout(Duration::from_secs(10)).expect("the dock did not answer")
}

#[test]
#[ignore = "a part of another test"]
fn part_windows() {
    if !desktop_name().starts_with(STAGE) { return; }
    std::panic::set_hook(Box::new(|p| note(&format!("FAILED {p}"))));
    vt_draw::on_fault(|f| note(&format!("FAILED {f}")));
    let mut folder = String::new();
    let here = Here::new("dockstage", |s, dir| {
        let some = dir.join("Work");
        std::fs::create_dir_all(&some).unwrap();
        for i in 0..14 { std::fs::write(some.join(format!("A file {i}.txt")), "x").unwrap(); }
        folder = some.to_string_lossy().into_owned();
        s.icon_pack = String::new();
        let pin = |id: String, name: &str, target: String, kind| crate::settings::Pin { id, name: name.into(), target, kind };
        // Icons of kinds of files: they are drawn by Mac_into_pc, so that the shell of Windows does not count here.
        s.pins = (0..16).map(|i| { let e = ["pdf", "docx", "txt", "zip", "xlsx", "mp3", "png", "csv"][i % 8]; pin(format!("p{i}"), &format!("App {i}"), format!("C:\\Some\\App {i}.{e}"), crate::settings::PinKind::App) }).collect();
        s.pins.push(pin("work".into(), "Work", folder.clone(), crate::settings::PinKind::Folder));
    });
    let app = here.app.handle().clone();
    vt_draw::render(50., 50., 1.5, |c| { c.text("Abc", &row::NAME, R::new(0., 0., 50., 30.), Colour::BLACK, vt_draw::Align::Left); });
    worked();
    // What the whole of Mac_into_pc has anyway, with a page for a dock too: the small wallpaper, its stores of icons and what drawing them leaves in the heap,
    // the runtime for commands.
    let _ = pictures::wallpaper(&app, false).and_then(|b| Image::decode(&b));
    let (tx, rx) = mpsc::channel();
    let all: Vec<String> = lock(&app.state::<AppState>().settings).pins.iter().map(|p| p.target.clone()).collect();
    for (target, n) in all.iter().flat_map(|t| [81, 129].map(|n| (t.clone(), n))) { let (tx, a) = (tx.clone(), app.clone()); pictures::later(move || { let _ = tx.send(pictures::icon(&a, &target, n).is_some()); }); }
    for _ in 0..all.len() * 2 { let _ = rx.recv_timeout(Duration::from_secs(20)); }
    let _ = tauri::async_runtime::block_on(async { (commands::dock_items(app.clone()).await, peek::bin_state().await, crate::notes::notes(app.clone()).await) });
    rest(500);
    let before = memory();
    let theirs = app.clone();
    let s = vt_draw::open(LOOK, move |s| Bar::new(Some(theirs), s.clone())).unwrap();
    s.lean(true);
    s.send(Msg::Mood(Box::new(mood(&app))));
    let k = s.scale() as f64;
    let area = Rect { x: 0, y: 300, w: (1600. * k) as i32, h: (760. * k) as i32 };
    s.send(Msg::Word(Word::Place { area, scale: k }));
    let t = Instant::now();
    s.send(Msg::Word(Word::Show(true)));
    soon("the dock shows", || high("MacIntoPcDock") > 100);
    note(&format!("shows after {} ms", t.elapsed().as_millis()));
    soon("all icons have come", || on(&s, |b| b.core.items.len() == 21 && b.core.items.iter().all(|i| b.icons.pic(&i.e.id).is_some_and(|p| p.grown.is_some()))));
    let low = high("MacIntoPcDock");
    assert_eq!(windows()[0].1.bottom, area.y + area.h, "at the lower edge of its room");
    rest(3000);
    note(&format!("AT REST with 21 icons at {k}: {:.1} MB, a window of {} x {low} px", memory() - before, area.w));

    // The mouse goes to and fro over the row for three seconds.
    let (n, w, t) = (PICTURES.load(Relaxed), worked(), Instant::now());
    while t.elapsed() < Duration::from_secs(3) {
        let x = 800. + 380. * (t.elapsed().as_secs_f64() * 2.).sin();
        on(&s, move |b| { let t = now(); b.core.moved(x, 725., t); });
        rest(5);
    }
    let (n, w) = (PICTURES.load(Relaxed) - n, worked() - w);
    note(&format!("magnified: {n} pictures in 3 s, {:.2} ms of one core for each, the giving to Windows included; {:.1} MB meanwhile", w / n as f64, memory() - before));
    assert!(n > 150 && on(&s, |b| b.core.wave.k == 1.));
    if !cfg!(debug_assertions) { assert!(w / (n as f64) < 5., "too slow"); } // about 2.5 when the PC has nothing else to do
    on(&s, |b| { let t = now(); b.core.leave(t); });
    rest(1500);
    let (n, w) = (PICTURES.load(Relaxed), worked());
    rest(3000);
    note(&format!("at rest: {} pictures and {:.2} ms of work in 3 s", PICTURES.load(Relaxed) - n, worked() - w));
    assert_eq!(PICTURES.load(Relaxed), n, "nothing is drawn while nothing moves");
    assert!(worked() - w < 15.);

    // The folder as a fan.
    let click = |s: &Sheet<Msg>, id: &'static str, button: u8| on(s, move |b| { let (t, x) = (now(), b.core.item(id).unwrap().tx); b.core.moved(x, 725., t); b.core.down(x, 725., button, t); b.core.up(x, 725., button, false, t + 1.); });
    let t = Instant::now();
    click(&s, "work", 0);
    soon("the fan opens", || high("MacIntoPcDockSheet") > 300);
    note(&format!("the fan shows after {} ms", t.elapsed().as_millis()));
    rest(500);
    note(&format!("WITH AN OPEN FAN: {:.1} MB, a window of {} px high", memory() - before, high("MacIntoPcDockSheet")));
    rest(2500);
    note(&format!("  after a moment: {:.1} MB", memory() - before));
    assert!(on(&s, |b| b.core.item("work").unwrap().unfolded));
    s.send(Msg::Word(Word::Dismiss));
    soon("the fan is gone", || high("MacIntoPcDockSheet") == 0);
    rest(3000);
    note(&format!("AFTER THE FAN: {:.1} MB", memory() - before));

    // As a grid, with glass; then a menu; then a note.
    on(&s, |b| { let t = now(); b.core.pick("work", Pick::Show(core::Choice::Views, "grid"), t); });
    click(&s, "work", 0);
    soon("the grid opens", || high("MacIntoPcDockSheet") > 300);
    let first = |s: &Sheet<Msg>| on(s, |b| b.kept.as_ref().map(|p| p.2.glass.is_some()));
    note(&format!("the grid has glass: {:?}", first(&s)));
    click(&s, "p3", 2);
    soon("the menu opens", || windows().iter().any(|w| w.0.contains("Menu")) && high("MacIntoPcDockSheet") == 0);
    on(&s, |b| b.core.close(false));
    soon("the menu closes", || !windows().iter().any(|w| w.0.contains("Menu")));
    on(&s, |b| { let t = now(); b.core.now = t; b.core.say("Something was done.", 500., None); });
    soon("a note", || (60..250).contains(&high("MacIntoPcDockSheet")));
    on(&s, |b| b.core.close(false));
    soon("the note goes", || high("MacIntoPcDockSheet") == 0);

    // An icon is pulled out of the row: the window grows, and shrinks when it is back.
    on(&s, |b| { let (t, x) = (now(), b.core.item("p2").unwrap().tx); b.core.moved(x, 725., t); b.core.down(x, 725., 0, t); for i in 1..20 { b.core.moved(x, 725. - 20. * i as f64, t + i as f64); } });
    soon("the window grows", || high("MacIntoPcDock") == area.h);
    assert_eq!(on(&s, |b| b.core.tip.as_ref().map(|t| t.1.clone())), Some("Remove".into()));
    rest(100);
    s.send(Msg::Word(Word::Dismiss));
    soon("the window shrinks", || high("MacIntoPcDock") == low);
    assert_eq!(on(&s, |b| b.core.items.len()), 21);

    // Glass while a window lies behind: its own window right under ours.
    s.send(Msg::Word(Word::Behind(true)));
    let glass = on(&s, |b| (b.pane.as_ref().is_some_and(|p| p.h != 0), b.pane.as_ref().is_some_and(|p| p.on)));
    rest(200);
    let order: Vec<String> = windows().into_iter().map(|w| w.0).collect();
    note(&format!("glass: {glass:?}, Windows makes it here: {}, order {order:?}", on(&s, |b| b.frosted)));
    assert_eq!(order[..2], ["MacIntoPcDock", "MacIntoPcDockGlass"]);
    s.send(Msg::Word(Word::Behind(false)));
    soon("the glass goes", || high("MacIntoPcDockGlass") == 0);

    // Away, and back.
    s.send(Msg::Word(Word::Slide(false)));
    rest(500);
    let (n, w) = (PICTURES.load(Relaxed), worked());
    rest(1000);
    assert!(PICTURES.load(Relaxed) == n && worked() - w < 10., "nothing is done while it is away");
    s.send(Msg::Word(Word::Slide(true)));
    rest(500);
    assert!(PICTURES.load(Relaxed) > n + 5);
    // Read and used by a screen reader.
    {
        use crate::native::hud::spoken::reading::{found_at_their_places, reader::{loaded, Reader}, window};
        use windows::core::Interface;
        note(&format!("the library for screen readers before anybody asked: {}", loaded()));
        // On the screen as a whole: a place is only found there.
        let (m, k) = vt_win::primary_monitor();
        s.send(Msg::Word(Word::Place { area: m, scale: k }));
        on(&s, |b| {
            let win = |hwnd: i64, title: &str, front: bool| serde_json::from_value(serde_json::json!({ "hwnd": hwnd, "title": title, "exe": "", "aumid": "", "app_name": "App 3", "target": "", "minimized": !front, "maximized": false, "focused": front })).unwrap();
            let i = b.core.items.iter_mut().find(|i| i.e.id == "p3").unwrap();
            (i.e.windows, i.unread) = (vec![win(11, "Plan", true), win(12, "Letter", false)], 2);
        });
        rest(500);
        let (a, h) = (Reader::new(), s.hwnd());
        let f = a.read(h);
        note(&f.tree());
        assert!(f.name == "Dock" && f.kind == "tool bar" && f.kids.len() == 21);
        for line in ["button: App 0", "button: App 3, in front, 2 windows, 2 notifications", "button: Work (collapsed)"] { assert!(f.tree().contains(&format!("  {line}\n")), "no {line}"); }
        for start in ["Calendar, ", "Trash"] { assert!(f.kids.iter().any(|c| c.name.starts_with(start)), "no {start}"); }
        note(&format!("found from their places on the screen: {}", found_at_their_places(&a, &f, &[])));
        // Two windows: their pictures. Then their list, their menu.
        a.press(h, "App 3, in front, 2 windows, 2 notifications");
        soon("the windows of an app", || window("MacIntoPcDockSheet") != 0);
        rest(500);
        let c = a.read(window("MacIntoPcDockSheet"));
        note(&c.tree());
        assert!(c.name == "App 3 windows" && c.find("Plan").is_some_and(|p| p.press) && c.find("Letter, minimized").is_some() && c.find("Close Letter").is_some_and(|x| x.help == "Close"));
        found_at_their_places(&a, &c, &[]);
        on(&s, |b| { let t = now(); b.core.pick("p3", Pick::List, t); });
        soon("their list", || window("MacIntoPcDockSheet") != 0 && a.read(window("MacIntoPcDockSheet")).find("Plan, in front").is_some());
        note(&a.read(window("MacIntoPcDockSheet")).tree());
        on(&s, |b| b.core.close(false));
        soon("it goes", || window("MacIntoPcDockSheet") == 0);
        let e = a.element(h, "App 3, in front, 2 windows, 2 notifications").unwrap();
        unsafe { e.cast::<windows::Win32::UI::Accessibility::IUIAutomationElement3>().unwrap().ShowContextMenu().unwrap(); }
        soon("the menu", || window("VtMenu") != 0);
        rest(300);
        let c = a.read(window("VtMenu"));
        note(&c.tree());
        assert!(c.name == "App 3" && c.kids[0].name == "Plan, in front" && c.kids[1].name == "Letter, minimized" && c.find("Quit").is_some());
        on(&s, |b| b.core.close(false));
        soon("it goes", || window("VtMenu") == 0);
        // The folder, as a grid and as a fan.
        for (view, words) in [("grid", "Open in Finder"), ("fan", "")] {
            on(&s, move |b| { let t = now(); b.core.pick("work", Pick::Show(core::Choice::Views, view), t); });
            a.press(h, "Work");
            soon("the folder", || window("MacIntoPcDockSheet") != 0);
            rest(700);
            let c = a.read(window("MacIntoPcDockSheet"));
            note(&c.tree());
            assert!(c.name == "Work" && c.find("Preview A file 10.txt").is_some_and(|p| p.help == "Quick Look") && c.find("A file 10.txt").is_some_and(|p| p.press) && (words.is_empty() || c.find(words).is_some()));
            assert_eq!(a.read(h).find("Work").unwrap().open, Some(true));
            note(&format!("found from their places on the screen: {}", found_at_their_places(&a, &c, &[])));
            a.press(h, "Work");
            soon("it goes", || window("MacIntoPcDockSheet") == 0);
        }
        on(&s, |b| { let t = now(); let e = b.core.item("p2").unwrap().e.clone(); b.core.now = t; b.core.say("Removed from the Dock.", 500., Some((e, vec![]))); });
        soon("a note", || window("MacIntoPcDockSheet") != 0);
        rest(300);
        let c = a.read(window("MacIntoPcDockSheet"));
        note(&c.tree());
        assert!(c.kids.len() == 2 && c.find("Undo").is_some_and(|u| u.press));
        on(&s, |b| b.core.close(false));
        soon("the note goes", || window("MacIntoPcDockSheet") == 0);
        s.close();
        soon("all is gone", || windows().is_empty());
        rest(200);
        assert!(unsafe { e.CurrentName() }.map_or(true, |n| n.is_empty()), "whoever holds something of it gets an error");
    }
    note("to the end");
}
