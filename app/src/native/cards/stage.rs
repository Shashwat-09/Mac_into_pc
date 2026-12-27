//! The real windows of the cards, on a desktop of their own (CreateDesktopW) that nobody sees: the test starts itself there once more. The
//! desktop of the user is never touched, as in crates/vt-win/src/deskicons.rs.
use super::{board::Board, run::{self, Engine, Msg}};
use crate::{native::{self, pics::tests::Here}, state::lock, widgets};
use serde_json::json;
use std::{sync::{mpsc, Mutex}, time::{Duration, Instant}};
use tauri::{async_runtime::block_on, Emitter};
use vt_draw::Sheet;
use windows::core::{w, BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub static ROOT: Mutex<Option<Sheet<Msg>>> = Mutex::new(None);
/// Where the mouse is said to be.
pub static MOUSE: Mutex<Option<POINT>> = Mutex::new(None);
const STAGE: &str = "MacIntoPcCardsTest";

fn desktop_name() -> String {
    let mut name = [0u16; 128];
    let read = unsafe { GetThreadDesktop(GetCurrentThreadId()).and_then(|d| GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 256, None)) };
    let n = name.iter().position(|c| *c == 0).unwrap_or(0);
    read.map(|()| String::from_utf16_lossy(&name[..n])).unwrap_or_default()
}
fn log_of(desktop: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("{desktop}.txt")) }
fn note(text: &str) {
    use std::io::Write;
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(log_of(&desktop_name())).and_then(|mut f| writeln!(f, "{text}"));
}

#[test]
fn the_windows_of_the_cards_on_a_desktop_that_nobody_sees() {
    let desktop = format!("{STAGE}-{}", std::process::id());
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (name, exe) = (wide(&desktop), std::env::current_exe().unwrap());
    let mut line = wide(&format!("\"{}\" native::cards::stage::part_windows --exact --ignored --nocapture", exe.display()));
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
unsafe extern "system" fn plain(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT { unsafe { DefWindowProcW(h, m, w, l) } }
fn window(title: PCWSTR, x: i32, y: i32, w: i32, h: i32) -> HWND {
    unsafe {
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("MacIntoPcStandIn"), ..Default::default() });
        CreateWindowExW(Default::default(), w!("MacIntoPcStandIn"), title, WS_POPUP | WS_VISIBLE, x, y, w, h, None, None, None, None).unwrap()
    }
}
fn pump() { let mut m = MSG::default(); while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() { unsafe { DispatchMessageW(&m); } } std::thread::sleep(Duration::from_millis(4)); }
fn soon(what: &str, f: impl Fn() -> bool) { let until = Instant::now() + Duration::from_secs(12); while !f() { assert!(Instant::now() < until, "{what}: {:?}", cards()); pump(); } }
fn rest(ms: u64) { let until = Instant::now() + Duration::from_millis(ms); while Instant::now() < until { pump(); } }
/// All windows that show, the upper ones first.
fn windows() -> Vec<(HWND, String, RECT)> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let (mut c, mut r) = ([0u16; 64], RECT::default());
        unsafe {
            if IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() { let n = GetClassNameW(h, &mut c) as usize; (*(l.0 as *mut Vec<(HWND, String, RECT)>)).push((h, String::from_utf16_lossy(&c[..n]), r)); }
        }
        true.into()
    }
    let mut all = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    all
}
fn cards() -> Vec<(HWND, RECT)> { windows().into_iter().filter(|w| w.1 == "MacIntoPcCard").map(|w| (w.0, w.2)).collect() }
/// Asks the engine on its own thread.
fn ask<T: Send + 'static>(f: impl FnOnce(&mut Engine) -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    lock(&ROOT).as_ref().unwrap().send(Msg::Try(Box::new(move |e| { let _ = tx.send(f(e)); })));
    loop { match rx.recv_timeout(Duration::from_millis(5)) { Ok(v) => return v, Err(mpsc::RecvTimeoutError::Timeout) => pump(), Err(e) => panic!("the engine did not answer: {e}") } }
}
fn memory() -> f64 {
    use windows::Win32::System::{ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS}, Threading::GetCurrentProcess};
    let mut m = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    unsafe { let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb); }
    m.PagefileUsage as f64 / 1048576.
}
/// Work of this process, ms of one core: counted in cycles, the times of Windows are too coarse for so little.
fn worked() -> f64 {
    use windows::Win32::System::WindowsProgramming::QueryProcessCycleTime;
    static MS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let cycles = || { let mut n = 0u64; unsafe { let _ = QueryProcessCycleTime(GetCurrentProcess(), &mut n); } n as f64 };
    // The best of several short looks: on a busy PC others take the processor in between, and then a millisecond seems to have fewer cycles.
    let look = || { let (from, t) = (cycles(), Instant::now()); while t.elapsed() < Duration::from_millis(12) { std::hint::spin_loop(); } (cycles() - from) / (t.elapsed().as_secs_f64() * 1000.) };
    let one = MS.get_or_init(|| (0..12).map(|_| look()).fold(1., f64::max));
    cycles() / one
}

#[test]
#[ignore = "a part of another test"]
fn part_windows() {
    if !desktop_name().starts_with(STAGE) { return; }
    std::panic::set_hook(Box::new(|p| note(&format!("FAILED {p}"))));
    let list = json!({ "items": [
        { "id": "w1", "kind": "calendar", "size": "s", "place": "desk", "x": 0, "y": 0, "opt": {} }, { "id": "w2", "kind": "weather", "size": "s", "place": "desk", "x": 2, "y": 0, "opt": {} },
        { "id": "w3", "kind": "batteries", "size": "m", "place": "desk", "x": 0, "y": 2, "opt": {} }, { "id": "w4", "kind": "clock", "size": "s", "place": "desk", "x": 4, "y": 0, "opt": {} },
        { "id": "w5", "kind": "calendar", "size": "l", "place": "desk", "x": 6, "y": 0, "opt": {} }, { "id": "w6", "kind": "screen", "size": "s", "place": "desk", "x": 4, "y": 2, "opt": {} },
        { "id": "w7", "kind": "music", "size": "m", "place": "desk", "x": 0, "y": 4, "opt": {} }, { "id": "w8", "kind": "clock", "size": "s", "place": "side", "x": 0, "y": 0, "opt": {} } ], "reminders": [], "next": 9 });
    let here = Here::new("cards-stage", |s, dir| { s.widget_style = crate::settings::WidgetStyle::Color; std::fs::write(dir.join("widgets.json"), list.to_string()).unwrap(); });
    let app = here.app.handle().clone();
    let (m, k) = vt_win::primary_monitor();
    let desk = window(w!("the desktop"), m.x, m.y, m.w, m.h);
    let program = window(w!("a program"), m.x + 40, m.y + 40, 300, 300);
    native::register("desktop", desk.0 as isize);
    rest(300);
    // What Windows loads for the questions behind the data: with the pages that is there as well.
    let bare = memory();
    let _ = (block_on(crate::commands::status(app.clone())), block_on(widgets::widget_devices()), block_on(crate::widgets_more::widget_screen_time(app.clone())));
    rest(1500);
    note(&format!("asking Windows for the data: {:.1} MB", memory() - bare));
    // Direct2D, DirectWrite and the fonts: the bars need them as well.
    let bare = memory();
    std::thread::spawn(|| vt_draw::render(50., 20., 1.5, |c| { c.text("1", &vt_draw::Font::new(13., 500), vt_draw::R::new(0., 0., 50., 20.), vt_draw::Colour::WHITE, vt_draw::Align::Left); })).join().unwrap();
    let before = memory();
    note(&format!("the first letter that anybody draws: {:.1} MB", before - bare));
    run::begin(&app);
    soon("seven cards", || cards().len() == 7);
    rest(1500);
    note(&format!("memory with seven cards, just drawn: {:.1} MB more", memory() - before));
    rest(2500);
    note(&format!("and at rest: {:.1} MB more", memory() - before));

    // Places, order, owner.
    let room = ask(|e| e.shown());
    let b = Board::new(m.w as f32 / k as f32, m.h as f32 / k as f32, room.0, room.1);
    let r = b.rect("s", (4, 0));
    let near = |a: i32, v: f32| (a as f32 - v).abs() <= 1.;
    let at = |x: f32, y: f32| cards().into_iter().find(|c| near(c.1.left, m.x as f32 + x) && near(c.1.top, m.y as f32 + y));
    let k = k as f32;
    let clock = at(r.x * k, r.y * k).expect("the clock where widgets.json has it");
    assert!(near(clock.1.right - clock.1.left, r.w * k) && near(clock.1.bottom - clock.1.top, r.h * k), "{:?}", clock.1);
    let order: Vec<HWND> = windows().into_iter().map(|w| w.0).collect();
    let place = |h: HWND| order.iter().position(|o| *o == h).unwrap();
    for (h, _) in cards() {
        assert!(place(program) < place(h) && place(h) < place(desk), "between the programs and the desktop");
        assert_eq!(unsafe { GetWindow(h, GW_OWNER) }.unwrap(), desk);
        let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
        assert!(ex & WS_EX_NOACTIVATE.0 != 0 && ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_TOPMOST.0 == 0);
    }
    let under: Vec<HWND> = windows().into_iter().filter(|w| w.1 == "MacIntoPcCardUnder").map(|w| w.0).collect();
    assert!(under.len() == 7 && under.iter().all(|h| unsafe { GetWindowLongPtrW(*h, GWL_EXSTYLE) } as u32 & WS_EX_TRANSPARENT.0 != 0 && place(*h) < place(desk)), "the shadows, and the mouse goes through them");
    note("places and order are right");

    // At rest only the clock works, once a second.
    let second = || { let from = worked(); rest(8000); (worked() - from) / 8. };
    let with_clock = second();
    let now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let rings = ask(|e| e.rings()).unwrap() - now();
    assert!((-100..=1100).contains(&rings), "the next second: {rings}");
    // Covered: no clock, no question.
    app.emit("widgets-seen", json!({ "seen": false })).unwrap();
    soon("nobody looks", || ask(|e| e.rings()).is_none());
    let without = second(); // this test itself, and Tauri
    note(&format!("processor: {:.2} ms of one core for each second with a clock ({with_clock:.2} with, {without:.2} without)", with_clock - without));
    app.emit("widgets-seen", json!({ "seen": true })).unwrap();
    soon("somebody looks", || ask(|e| e.rings()).is_some());

    // A click: the large calendar turns its months. Nothing becomes active by it.
    let large = b.rect("l", (6, 0));
    let big = at(large.x * k, large.y * k).expect("the large calendar").0;
    let send = |h: HWND, m: u32, x: f32, y: f32| unsafe { PostMessageW(Some(h), m, WPARAM(1), LPARAM((((y * k) as isize) << 16) | (x * k) as isize)).unwrap() };
    let front = unsafe { GetForegroundWindow() };
    let was = ask(|e| e.key_of("w5"));
    send(big, WM_LBUTTONDOWN, 314., 30.);
    send(big, WM_LBUTTONUP, 314., 30.);
    soon("the next month", || ask(|e| e.key_of("w5")) != was);
    assert_eq!(unsafe { GetForegroundWindow() }, front);
    note("a click works and nothing became active");

    // Dragged by its middle to another place: kept in the list, and it stands there.
    let (from, to) = (b.rect("s", (4, 0)), b.rect("s", (4, 4)));
    let mouse = |x: f32, y: f32| *lock(&MOUSE) = Some(POINT { x: m.x + (x * k) as i32, y: m.y + (y * k) as i32 });
    mouse(from.x + 80., from.y + 80.);
    send(clock.0, WM_LBUTTONDOWN, 80., 80.);
    rest(60);
    for i in 1..=8 { mouse(to.x + 90., from.y + 80. + (to.y - from.y) * i as f32 / 8.); send(clock.0, WM_MOUSEMOVE, 80. + i as f32, 80.); rest(20); }
    assert_eq!(windows().iter().filter(|w| w.1 == "MacIntoPcCardSpot").count(), 1, "the outline shows");
    send(clock.0, WM_LBUTTONUP, 80., 80.);
    soon("kept", || block_on(widgets::widgets_get(app.clone())).unwrap().items.iter().any(|i| i.id == "w4" && (i.x, i.y) == (4, 4)));
    soon("it stands there", || at(to.x * k, to.y * k).is_some_and(|c| c.0 == clock.0));
    soon("no outline any more", || !windows().iter().any(|w| w.1 == "MacIntoPcCardSpot"));
    note("dragged");

    // Removed by somebody else, while it is edited, and the desktop made anew.
    block_on(widgets::widgets_do(app.clone(), "remove".into(), None, Some("w5".into()), None, None)).unwrap();
    soon("six are left", || cards().len() == 6);
    app.emit("desktop-edit", json!({ "on": true })).unwrap();
    soon("the old page is there", || cards().is_empty() && ask(|e| e.rings()).is_none());
    app.emit("desktop-edit", json!({ "on": false })).unwrap();
    soon("they are back", || cards().len() == 6);
    // Under the program that was in front all the time, right above the desktop; and so do the shadows.
    rest(400);
    let order: Vec<(HWND, String)> = windows().into_iter().map(|w| (w.0, w.1)).collect();
    let place = |h: HWND| order.iter().position(|o| o.0 == h).unwrap();
    let ours: Vec<HWND> = order.iter().filter(|w| w.1 == "MacIntoPcCard" || w.1 == "MacIntoPcCardUnder").map(|w| w.0).collect();
    assert!(ours.len() == 12 && ours.iter().all(|h| place(program) < place(*h) && place(*h) < place(desk)), "{:?}", order.iter().map(|w| &w.1).collect::<Vec<_>>());
    unsafe { DestroyWindow(desk).unwrap(); }
    native::register("desktop", 0);
    soon("they go with the desktop", || cards().is_empty());
    rest(1500);
    let desk = window(w!("another desktop"), m.x, m.y, m.w, m.h);
    unsafe { let _ = SetWindowPos(desk, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
    native::register("desktop", desk.0 as isize);
    soon("and come with a new one", || cards().len() == 6 && cards().iter().all(|c| unsafe { GetWindow(c.0, GW_OWNER) }.is_ok_and(|o| o == desk)));

    // Read and used by a screen reader, and by clicks: the numbers of the widget Activity lead to the Task Manager. Here it is only counted.
    {
        use crate::native::{hud::spoken::reading::reader::{loaded, Reader}, menubar::TASKS};
        let system: widgets::Item = serde_json::from_value(json!({ "id": "", "kind": "system", "size": "m", "place": "desk", "x": 6, "y": 4, "opt": {} })).unwrap();
        let id = block_on(widgets::widgets_do(app.clone(), "put".into(), Some(system), None, None, None)).unwrap().id.unwrap();
        soon("the widget Activity", || cards().len() == 7);
        rest(600);
        note(&format!("the library for screen readers before anybody asked: {}", loaded()));
        let a = Reader::new();
        let (all, mut act) = (cards(), None);
        for (h, r) in &all {
            let f = a.read(h.0 as isize);
            note(&f.tree());
            assert_eq!(f.at, [r.left, r.top, r.right - r.left, r.bottom - r.top]);
            assert!(f.kind == "group" && !f.kids.is_empty());
            if f.name == "Activity, Medium" { act = Some((*h, f)); }
        }
        let (h, f) = act.expect("Activity");
        let mid = |n: &str| { let e = f.all().into_iter().map(|e| e.1).find(|e| e.name.starts_with(n)).unwrap().clone(); (e.name, ((e.at[0] - f.at[0] + e.at[2] / 2) as f32 / k, (e.at[1] - f.at[1] + e.at[3] / 2) as f32 / k)) };
        let asked = || TASKS.load(std::sync::atomic::Ordering::SeqCst);
        let click = |p: (f32, f32)| { send(h, WM_LBUTTONDOWN, p.0, p.1); send(h, WM_LBUTTONUP, p.0, p.1); rest(300); };
        let ((cpu, at_cpu), (_, at_mem), (_, at_disk)) = (mid("Processor"), mid("Memory"), mid("Storage"));
        click(at_disk);
        assert_eq!(asked(), 0, "the storage only tells");
        click(at_cpu);
        assert_eq!(asked(), 1);
        // Two clicks on the same are one within a moment, as with the other tiles that start something.
        rest(700);
        click(at_mem);
        assert_eq!(asked(), 2);
        rest(700);
        a.press(h.0 as isize, &cpu);
        rest(300);
        assert_eq!(asked(), 3, "and by a screen reader");
        // Dragged by the numbers: at the end nothing opens.
        let r = f.at;
        *lock(&MOUSE) = Some(POINT { x: r[0] + 60, y: r[1] + 60 });
        send(h, WM_LBUTTONDOWN, 40., 40.);
        rest(60);
        for i in 1..=6 { *lock(&MOUSE) = Some(POINT { x: r[0] + 60 + i * 6, y: r[1] + 60 }); send(h, WM_MOUSEMOVE, 40. + i as f32, 40.); rest(20); }
        soon("it is dragged", || windows().iter().any(|w| w.1 == "MacIntoPcCardSpot"));
        send(h, WM_LBUTTONUP, 40., 40.);
        rest(800);
        assert_eq!(asked(), 3, "not at the end of a drag");
        // While they are edited the page has them.
        app.emit("desktop-edit", json!({ "on": true })).unwrap();
        soon("the old page is there", || cards().is_empty());
        let there = id.clone();
        ask(move |e| e.try_click(&there, super::kit::Act::Tasks));
        rest(300);
        assert_eq!(asked(), 3, "not while they are edited");
        app.emit("desktop-edit", json!({ "on": false })).unwrap();
        soon("they are back", || cards().len() == 7);
        let there = id.clone();
        ask(move |e| e.try_click(&there, super::kit::Act::Tasks));
        rest(300);
        assert_eq!(asked(), 4);
        // The window goes while a reader holds something of it.
        let held = a.element(cards()[0].0.0 as isize, &a.read(cards()[0].0.0 as isize).kids[0].name).unwrap();
        for i in block_on(widgets::widgets_get(app.clone())).unwrap().items { block_on(widgets::widgets_do(app.clone(), "remove".into(), None, Some(i.id), None, None)).unwrap(); }
        soon("all are gone", || cards().is_empty());
        rest(300);
        assert!(unsafe { held.CurrentName() }.map_or(true, |n| n.is_empty()));
        note("the Task Manager was asked for by the processor, the memory and a reader; not by the storage, a drag or while editing");
    }
    note("to the end");
    // The rest of Tauri need not be taken down in order.
    drop(here);
    std::process::exit(0);
}
