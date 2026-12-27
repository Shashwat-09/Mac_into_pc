//! The real window of the desktop, on a desktop of its own (CreateDesktopW) that nobody sees, with files in a temporary folder: the test starts itself there
//! once more, as cards/stage.rs does. The desktop of the user, his files and his mouse are never touched.
use super::{face::{Desk, Msg}, places::spot, *};
use crate::{settings, state};
use std::{path::PathBuf, time::Instant};
use tauri::Manager;
use windows::core::{BOOL, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, POINTL, RECT, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::{Com::IDataObject, Ole::DROPEFFECT, SystemServices::MODIFIERKEYS_FLAGS};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const STAGE: &str = "MacIntoPcDeskTest";
fn desktop_name() -> String {
    let mut name = [0u16; 128];
    let read = unsafe { GetThreadDesktop(GetCurrentThreadId()).and_then(|d| GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 256, None)) };
    let n = name.iter().position(|c| *c == 0).unwrap_or(0);
    read.map(|()| String::from_utf16_lossy(&name[..n])).unwrap_or_default()
}
fn log_of(desktop: &str) -> PathBuf { std::env::temp_dir().join(format!("{desktop}.txt")) }
fn note(text: &str) {
    use std::io::Write;
    let _ = std::fs::OpenOptions::new().create(true).append(true).open(log_of(&desktop_name())).and_then(|mut f| writeln!(f, "{text}"));
}

#[test]
fn the_window_of_the_desktop_on_a_desktop_that_nobody_sees() {
    let desktop = format!("{STAGE}-{}", std::process::id());
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (name, exe) = (wide(&desktop), std::env::current_exe().unwrap());
    let mut line = wide(&format!("\"{}\" native::desk::stage::part_window --exact --ignored --nocapture", exe.display()));
    let (ended, code) = unsafe {
        let d = CreateDesktopW(PCWSTR(name.as_ptr()), None, None, Default::default(), 0x01FF, None).unwrap();
        let start = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, lpDesktop: PWSTR(name.as_ptr().cast_mut()), ..Default::default() };
        let mut p = PROCESS_INFORMATION::default();
        CreateProcessW(None, Some(PWSTR(line.as_mut_ptr())), None, None, false, CREATE_NO_WINDOW, None, None, &start, &mut p).unwrap();
        let ended = WaitForSingleObject(p.hProcess, 120_000) == WAIT_OBJECT_0;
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
fn rest(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
fn soon(what: &str, f: impl Fn() -> bool) { let until = Instant::now() + Duration::from_secs(15); while !f() { assert!(Instant::now() < until, "{what}: {}", all()); rest(20); } }
/// Asks the desktop on its own thread.
fn ask<T: Send + 'static>(f: impl FnOnce(&mut Desk) -> T + Send + 'static) -> T {
    let (tx, rx) = mpsc::channel();
    tell(Msg::Try(Box::new(move |d| { let _ = tx.send(f(d)); })));
    rx.recv_timeout(Duration::from_secs(20)).expect("the desktop did not answer")
}
fn hwnd() -> HWND { HWND(lock(&SHEET).as_ref().unwrap().hwnd() as _) }
fn post(m: u32, w: usize, l: isize) { unsafe { PostMessageW(Some(hwnd()), m, WPARAM(w), LPARAM(l)).unwrap(); } }
/// The middle of the picture of an icon, in pixels.
fn middle(n: &str) -> (i32, i32) { let n = n.to_string(); ask(move |d| { let g = d.m.g.clone().unwrap(); let (p, s) = d.m.place.iter().find(|(p, _)| p.rsplit('\\').next() == Some(&n)).map(|(p, s)| (p.to_string(), s)).unwrap(); let _ = p; at_(d, &g, s) }) }
fn place(col: i32, row: i32) -> (i32, i32) { ask(move |d| { let g = d.m.g.clone().unwrap(); at_(d, &g, spot(col, row)) }) }
fn at_(d: &Desk, g: &places::Grid, s: places::Spot) -> (i32, i32) { let r = g.rect(s); let k = d.scale(); (((r.x + r.w / 2.) * k) as i32, ((r.y + 30.) * k) as i32) }
fn stands(n: &str) -> String { let n = n.to_string(); ask(move |d| d.m.place.iter().find(|(p, _)| p.rsplit('\\').next() == Some(&n)).map_or("nowhere".into(), |(_, s)| format!("{},{}", s.col, s.row))) }
fn all() -> String { ask(|d| d.m.place.iter().map(|(p, s)| format!("{} {},{}", p.rsplit('\\').next().unwrap(), s.col, s.row)).collect::<Vec<_>>().join("; ")) }
fn at(p: (i32, i32)) -> isize { ((p.1 & 0xffff) << 16 | (p.0 & 0xffff)) as isize }
fn click(p: (i32, i32)) { post(WM_MOUSEMOVE, 0, at(p)); post(WM_LBUTTONDOWN, 1, at(p)); post(WM_LBUTTONUP, 0, at(p)); }
/// How many pixels around this point have something on them, read from the window itself.
fn pixels((x, y): (i32, i32)) -> usize {
    use windows::Win32::Graphics::Gdi::*;
    const N: i32 = 60;
    unsafe {
        let from = GetWindowDC(Some(hwnd()));
        let (dc, bm) = (CreateCompatibleDC(Some(from)), CreateCompatibleBitmap(from, N, N));
        let old = SelectObject(dc, bm.into());
        let _ = BitBlt(dc, 0, 0, N, N, Some(from), x - N / 2, y - N / 2, SRCCOPY);
        let n = (0..N * N).filter(|i| GetPixel(dc, i % N, i / N).0 & 0xffffff != 0).count();
        SelectObject(dc, old);
        let _ = (DeleteObject(bm.into()), DeleteDC(dc), ReleaseDC(Some(hwnd()), from));
        n
    }
}
fn key(vk: usize) { post(WM_KEYDOWN, vk, 0); post(WM_KEYUP, vk, 0); }
fn slips() -> Vec<RECT> {
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let (mut c, mut r) = ([0u16; 64], RECT::default());
        unsafe { if IsWindowVisible(h).as_bool() && GetWindowRect(h, &mut r).is_ok() { let n = GetClassNameW(h, &mut c) as usize; if String::from_utf16_lossy(&c[..n]) == "MacIntoPcDeskSlip" { (*(l.0 as *mut Vec<RECT>)).push(r); } } }
        true.into()
    }
    let mut all = vec![];
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
    all
}
fn memory() -> f64 {
    use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    let mut m = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    unsafe { let _ = GetProcessMemoryInfo(GetCurrentProcess(), &mut m, m.cb); }
    m.PagefileUsage as f64 / 1048576.
}
/// Work of this process, ms of one core.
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
fn part_window() {
    if !desktop_name().starts_with(STAGE) { return; }
    std::panic::set_hook(Box::new(|p| note(&format!("FAILED {p}"))));
    let dir = std::env::temp_dir().join(format!("mac_into_pc-desk-stage-{}", std::process::id()));
    let (data, files, other) = (dir.join("data"), dir.join("Desktop"), dir.join("elsewhere"));
    for d in [&data, &files, &other] { std::fs::create_dir_all(d).unwrap(); }
    for i in 0..20 { std::fs::write(files.join(format!("Paper {i:02}.txt")), "text").unwrap(); }
    for i in 0..6 { image::RgbaImage::from_fn(300, 200, |x, y| image::Rgba([(x + i * 30) as u8, y as u8, 90, 255])).save(files.join(format!("Photo {i}.png"))).unwrap(); }
    for i in 0..4 { std::fs::create_dir(files.join(format!("Box {i}"))).unwrap(); }
    std::fs::write(files.join("desktop.ini"), "x").unwrap();
    std::fs::write(other.join("New.txt"), "new").unwrap();
    // Not a safe run: files are really moved and renamed, all in this folder.
    let s = settings::Settings { widgets: true, icon_pack: String::new(), ..settings::Settings::default() };
    let app = tauri::Builder::default().any_thread().manage(state::AppState::new(false, data.clone(), s, vt_search::Engine::open(&data, Vec::new()), vt_win::primary_monitor())).build(crate::context()).unwrap();
    let app = app.handle().clone();
    let given = json!({ "folders": [files.to_string_lossy()], "system": [{ "kind": "computer", "path": "mac_into_pc:computer", "name": "This PC" }], "hidden": false, "spots": [], "sort": "none", "icon": 64, "top": 34.0, "bottom": 82.0, "icons": true });
    let (m, k) = vt_win::primary_monitor();
    // Direct2D and the fonts, which every part of ours needs, and the pictures of files: with the page they are there as well.
    std::thread::spawn(|| vt_draw::render(50., 20., 1.5, |c| { c.text("1", &look::NAME, vt_draw::R::new(0., 0., 50., 20.), vt_draw::Colour::WHITE, vt_draw::Align::Left); })).join().unwrap();
    for i in 0..2 { let _ = crate::native::pics::thumb(&app, &files.join(format!("Photo {i}.png")).to_string_lossy(), 96); let _ = crate::native::pics::icon(&app, &files.join("Paper 00.txt").to_string_lossy(), 96); }
    rest(300);
    let (from, idle) = (worked(), Instant::now());
    rest(3000);
    note(&format!("work in {:.1} s without a desktop: {:.1} ms", idle.elapsed().as_secs_f64(), worked() - from));
    // What the program behind the page loads as well: the shell of Windows, folders, tags, the pictures of all files.
    let zero = memory();
    let block = tauri::async_runtime::block_on::<std::pin::Pin<Box<dyn std::future::Future<Output = ()>>>>;
    let a = app.clone();
    let l = tauri::async_runtime::block_on(crate::finder::folder_list(app.clone(), files.to_string_lossy().into_owned(), false)).unwrap().items;
    note(&format!("  reading the folder: {:.1} MB", memory() - zero));
    block(Box::pin(async move { let _ = (crate::widgets::widgets_get(a.clone()).await, crate::tags::tags_get(a).await, crate::finder::folder_places().await, crate::peek::bin_state().await); }));
    note(&format!("  and widgets, tags, places, Trash: {:.1} MB", memory() - zero));
    for e in &l { let _ = crate::native::pics::icon(&app, &e.path, 96); if e.kind == vt_files::FileKind::Image { let _ = crate::native::pics::thumb(&app, &e.path, 96); } }
    let _ = crate::native::pics::wallpaper(&app, false);
    rest(3000);
    note(&format!("  and the pictures of the files: {:.1} MB", memory() - zero));
    let before = memory();
    let t = Instant::now();
    make(&app, &given, None, m, k).unwrap();
    assert!(show(Duration::from_secs(5)));
    note(&format!("first picture after {} ms", t.elapsed().as_millis()));
    soon("31 icons with their pictures", || ask(|d| d.m.place.len() == 31 && d.pictures_there() == 31));
    note(&format!("all pictures after {} ms; {:.1} MB more, just drawn", t.elapsed().as_millis(), memory() - before));
    let mut r = RECT::default();
    unsafe { GetWindowRect(hwnd(), &mut r).unwrap(); }
    assert!(unsafe { IsWindowVisible(hwnd()) }.as_bool() && (r.left, r.top, r.right - r.left, r.bottom - r.top) == (m.x, m.y, m.w, m.h));
    rest(3500);
    note(&format!("AT REST with {} icons: {:.1} MB more", ask(|d| d.m.place.len()), memory() - before));
    for _ in 0..4 {
        let (from, seen) = (worked(), ask(|d| d.told_so_far()));
        rest(3000);
        note(&format!("work in 3 s of rest: {:.1} ms, {} messages", worked() - from, ask(|d| d.told_so_far()) - seen - 1));
    }

    // Dragging with the mouse: a small window follows it, and the place is kept on the disk.
    let (a, b) = (middle("Paper 03.txt"), place(9, 3));
    post(WM_MOUSEMOVE, 0, at(a)); post(WM_LBUTTONDOWN, 1, at(a));
    for i in 1..=8 { post(WM_MOUSEMOVE, 1, at((a.0 + (b.0 - a.0) * i / 8, a.1 + (b.1 - a.1) * i / 8))); rest(12); }
    soon("a window for what is in the hand", || slips().len() == 1);
    let hand = slips()[0];
    assert!(hand.right - hand.left < 400 && (hand.left..hand.right).contains(&(m.x + b.0)) && (hand.top..hand.bottom).contains(&(m.y + b.1)), "{hand:?} {b:?}");
    post(WM_LBUTTONUP, 0, at(b));
    soon("it lies where it was let go", || stands("Paper 03.txt") == "9,3");
    soon("nothing in the hand", || slips().is_empty());
    soon("the place is saved", || std::fs::read_to_string(data.join("desktop.json")).is_ok_and(|t| serde_json::from_str::<Value>(&t).unwrap()["spots"].as_array().unwrap().iter().any(|s| s["path"].as_str().unwrap().ends_with("Paper 03.txt") && s["col"] == 9 && s["row"] == 3)));
    soon("and the picture for the next start", || last_shows(&data).is_some_and(|t| t.contains("Paper 03.txt")));
    // How long one step of the mouse takes with something in the hand.
    let c = middle("Photo 1.png");
    post(WM_MOUSEMOVE, 0, at(c)); post(WM_LBUTTONDOWN, 1, at(c)); post(WM_MOUSEMOVE, 1, at((c.0 - 30, c.1))); rest(300);
    let from = worked();
    for i in 0..100 { post(WM_MOUSEMOVE, 1, at((c.0 - 30 - i * 5, c.1 + i))); rest(6); }
    let _ = ask(|d| d.m.place.len());
    note(&format!("one step with an icon in the hand: {:.2} ms", (worked() - from) / 100.));
    key(0x1b); post(WM_LBUTTONUP, 0, at(c)); rest(100);
    // A lasso over everything.
    let (from, e) = (worked(), place(12, 7));
    post(WM_MOUSEMOVE, 0, at(e)); post(WM_LBUTTONDOWN, 1, at(e));
    for i in 0..60 { post(WM_MOUSEMOVE, 1, at((e.0 + i * 36, e.1 - i * 16))); rest(8); }
    let n = ask(|d| d.m.sel.len());
    note(&format!("one step of a large lasso: {:.2} ms, {n} chosen", (worked() - from) / 60.));
    post(WM_LBUTTONUP, 0, at(e)); key(0x1b); rest(100);
    assert!(n > 10);

    // A new name with the keys: it is the name on the disk, and the icon stays.
    let was = stands("Paper 05.txt");
    click(middle("Paper 05.txt")); key(0x71); // F2
    for c in "Plan \u{e4}".encode_utf16() { post(WM_CHAR, c as usize, 0); }
    soon("the text in the field", || ask(|d| d.m.edit.as_ref().map(|e| e.text.clone())).as_deref() == Some("Plan \u{e4}.txt"));
    key(0x0d);
    soon("the new name", || files.join("Plan \u{e4}.txt").exists() && stands("Plan \u{e4}.txt") == was);
    // Undo brings the old name back, at the same place.
    ask(|d| { let t = vt_draw::now(); d.m.key(u16::from(b'Z'), model::Mods { ctrl: true, ..Default::default() }, false, t); });
    soon("Undo", || files.join("Paper 05.txt").exists() && stands("Paper 05.txt") == was);

    // Files from elsewhere, with the drop target of the window: moved, because it is the same drive, and it lies where it was let go.
    let new = other.join("New.txt");
    let give = |f: PathBuf, keys: u32, at: (i32, i32), shell: bool| ask(move |d| unsafe {
        let t = d.drop_target();
        let data: IDataObject = crate::drops::tests::Fake { files: vec![f], shell }.into();
        let p = POINTL { x: at.0, y: at.1 };
        let mut e = DROPEFFECT(7);
        t.DragEnter(&data, MODIFIERKEYS_FLAGS(keys), p, &mut e).unwrap();
        e = DROPEFFECT(7);
        t.DragOver(MODIFIERKEYS_FLAGS(keys), p, &mut e).unwrap();
        e = DROPEFFECT(7);
        t.Drop(&data, MODIFIERKEYS_FLAGS(keys), p, &mut e).unwrap();
    });
    let p = place(7, 4);
    give(new.clone(), 1, (m.x + p.0, m.y + p.1), true);
    soon("the file came", || files.join("New.txt").exists() && !new.exists() && stands("New.txt") == "7,4");
    // An own file from a Finder window only changes its place, on a folder it goes in, with Ctrl a copy is made.
    let p = place(6, 2);
    give(files.join("New.txt"), 1, (m.x + p.0, m.y + p.1), true);
    soon("another place", || stands("New.txt") == "6,2");
    let p = place(5, 5);
    give(files.join("New.txt"), 1 | 8, (m.x + p.0, m.y + p.1), true);
    soon("a copy", || ask(|d| d.m.place.iter().any(|(_, s)| s == spot(5, 5))) && std::fs::read_dir(&files).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().starts_with("New")).count() == 2);
    let p = middle("Box 1");
    give(files.join("New.txt"), 1, (m.x + p.0, m.y + p.1), true);
    soon("into the folder", || files.join("Box 1").join("New.txt").exists() && stands("New.txt") == "nowhere");
    // Of an archiver, which cleans up at once.
    let temp = dir.join("7z");
    std::fs::create_dir(&temp).unwrap();
    std::fs::write(temp.join("Packed.txt"), "packed").unwrap();
    let p = place(10, 6);
    give(temp.join("Packed.txt"), 1, (m.x + p.0, m.y + p.1), false);
    std::fs::remove_dir_all(&temp).unwrap();
    soon("the packed one", || std::fs::read_to_string(files.join("Packed.txt")).is_ok_and(|t| t == "packed") && stands("Packed.txt") == "10,6");

    // A program of somebody stands before the desktop. What we show comes under it.
    let program = unsafe { CreateWindowExW(Default::default(), windows::core::w!("STATIC"), windows::core::w!("a program"), WS_POPUP | WS_VISIBLE, m.x + 60, m.y + 60, 300, 300, None, None, None, None).unwrap() };
    unsafe { SetWindowPos(hwnd(), Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE).unwrap(); }
    let order = || {
        unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
            let mut c = [0u16; 64];
            unsafe { if IsWindowVisible(h).as_bool() { let n = GetClassNameW(h, &mut c) as usize; (*(l.0 as *mut Vec<String>)).push(String::from_utf16_lossy(&c[..n]).to_lowercase()); } }
            true.into()
        }
        let mut all: Vec<String> = vec![];
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
        all.retain(|c| ["static", "macintopcdeskslip", "macintopcdesktop"].contains(&c.as_str()));
        all
    };
    assert_eq!(order(), ["static", "macintopcdesktop"]);
    say("Under the program.");
    soon("the sentence", || slips().len() == 1);
    assert_eq!(order(), ["static", "macintopcdeskslip", "macintopcdesktop"]);
    ask(|d| d.m.words = None);
    soon("gone", || slips().is_empty());

    // The right button in the name field: the menu of the field, and not that of the icon as well.
    click(middle("Paper 08.txt")); key(0x71);
    soon("the name field", || ask(|d| d.field_middle()).is_some());
    let f = ask(|d| d.field_middle()).unwrap();
    let menus = face::menus();
    post(WM_RBUTTONDOWN, 2, at(f)); post(WM_RBUTTONUP, 0, at(f));
    let _ = ask(|d| d.m.place.len());
    // One for the press itself, which ends a menu that is on its way, and one for the menu.
    assert_eq!(face::menus() - menus, 2);
    soon("the menu of the field", || ask(|d| d.close_menu()));
    key(0x1b);

    // The button comes up on the lock screen: the icon goes back, and the next click only chooses.
    let was = stands("Paper 09.txt");
    let (a, b) = (middle("Paper 09.txt"), middle("Box 2"));
    post(WM_MOUSEMOVE, 0, at(a)); post(WM_LBUTTONDOWN, 1, at(a)); post(WM_MOUSEMOVE, 1, at((a.0 - 200, a.1)));
    soon("in the hand", || slips().len() == 1);
    post(WM_MOUSEMOVE, 0, at(b));
    soon("not in the hand any more", || slips().is_empty());
    post(WM_LBUTTONDOWN, 1, at(b)); post(WM_LBUTTONUP, 0, at(b));
    // A question can be answered before a click that was posted earlier.
    soon("only the box is chosen", || ask(|d| d.m.sel.iter().map(|p| p.rsplit('\\').next().unwrap().to_string()).collect::<Vec<_>>()) == ["Box 2"]);
    rest(700);
    assert!(stands("Paper 09.txt") == was && files.join("Paper 09.txt").exists() && std::fs::read_dir(files.join("Box 2")).unwrap().next().is_none());

    // A click on a note while an icon is chosen, and the person types at once: no file hears it. The letters wait for the page.
    let names = || { let mut l: Vec<String> = std::fs::read_dir(&files).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect(); l.sort(); l };
    let (then, stood) = (names(), all());
    // The loop of the kit makes the letters out of the keys: here they are sent as such.
    let letters = |s: &str| for c in s.encode_utf16() { post(WM_CHAR, c as usize, 0); };
    click(middle("Paper 10.txt"));
    let _ = ask(|d| d.m.place.len());
    tell(Msg::Coming(Some(Why::Write("w1".into()))));
    letters("Milk\rEggs\rBreadx\u{8}");
    key(0x2e); key(0x71); key(0x24); // Delete, F2, Home
    coming(); // the engine says the same, and perhaps once more for a second attempt
    letters("!");
    // Clicks on icons do nothing now, and neither does a drag.
    let (a, b) = (middle("Paper 11.txt"), place(8, 6));
    post(WM_LBUTTONDOWN, 1, at(a)); post(WM_MOUSEMOVE, 1, at((a.0 + 30, a.1))); post(WM_MOUSEMOVE, 1, at(b)); post(WM_LBUTTONUP, 0, at(b));
    rest(900);
    assert_eq!((ask(|d| (d.typed_so_far(), d.is_deaf(), d.m.edit.is_none())), names(), all()), (("Milk\nEggs\nBread!".to_string(), true, true), then.clone(), stood.clone()));
    // For another widget it begins anew; and when the page does not come the icons hear again.
    tell(Msg::Coming(Some(Why::Write("w2".into()))));
    soon("it begins anew", || ask(|d| d.typed_so_far()).is_empty());
    letters("a");
    soon("the letter for the other one", || ask(|d| d.typed_so_far()) == "a");
    stays();
    click(middle("Paper 12.txt")); key(0x71);
    soon("the name field again", || ask(|d| d.m.edit.is_some()));
    key(0x1b);
    // It comes: what was typed goes over to it, a name that nobody finished is none, ours is out of sight, deaf, and saves nothing.
    tell(Msg::Coming(Some(Why::Write("w1".into()))));
    soon("deaf again", || ask(|d| d.is_deaf()));
    letters("Tea");
    soon("three letters", || ask(|d| d.typed_so_far()) == "Tea");
    assert_eq!(hide(), "Tea");
    soon("out of sight", || !unsafe { IsWindowVisible(hwnd()) }.as_bool());
    letters("x\r");
    settle();
    let saved = std::fs::read_to_string(data.join("desktop.json")).unwrap();
    std::fs::write(files.join("Meanwhile.txt"), "x").unwrap();
    tell(Msg::Folder);
    soon("the new file", || stands("Meanwhile.txt") != "nowhere");
    rest(500);
    settle();
    assert_eq!(std::fs::read_to_string(data.join("desktop.json")).unwrap(), saved, "the places are those of the page now");
    // And back: the page has moved an icon.
    let mut now = given.clone();
    now["spots"] = serde_json::from_str::<Value>(&saved).unwrap()["spots"].clone();
    for s in now["spots"].as_array_mut().unwrap() { if s["path"].as_str().unwrap().ends_with("Paper 10.txt") { (s["col"], s["row"]) = (json!(8), json!(5)); } }
    anew(&now, None);
    assert!(show(Duration::from_secs(5)) && unsafe { IsWindowVisible(hwnd()) }.as_bool());
    // On the sheet, and not only in the model: all icons, at once and also when nothing happens any more. And under the program, as before.
    let names_there = || ask(|d| (d.on_sheet(), { let mut l: Vec<String> = d.m.place.iter().map(|(p, _)| p.rsplit('\\').next().unwrap().to_string()).collect(); l.sort(); l }));
    let (sheet, model) = names_there();
    assert!(sheet == model && sheet.len() == then.len() + 1, "{sheet:?}\n{model:?}");
    note(&format!("pixels of an icon after the way back: {} in its own window", pixels(middle("Paper 11.txt"))));
    rest(1500);
    let (sheet, model) = names_there();
    assert_eq!(sheet, model);
    assert_eq!(order(), ["static", "macintopcdesktop"]);
    assert_eq!((stands("Paper 10.txt").as_str(), ask(|d| d.is_deaf()), ask(|d| d.m.place.len())), ("8,5", false, then.len() + 1), "with all icons, and they hear again: {}", all());
    std::fs::remove_file(files.join("Meanwhile.txt")).unwrap();
    tell(Msg::Folder);
    soon("gone", || stands("Meanwhile.txt") == "nowhere");

    // A widget is a window of another thread that belongs to the desktop: it takes files as well.
    struct Card;
    impl vt_draw::Face for Card { type Msg = (); fn paint(&mut self, _: &mut vt_draw::Canvas, _: f64) -> bool { false } fn input(&mut self, _: vt_draw::Input, _: &Sheet<()>) {} fn told(&mut self, _: (), _: &Sheet<()>) {} }
    let card = vt_draw::open(Look2 { title: "a card", topmost: false, through: false, focusable: false, class: "MacIntoPcCardTest" }, |_| Card).unwrap();
    unsafe { SetWindowLongPtrW(HWND(card.hwnd() as _), GWLP_HWNDPARENT, hwnd().0 as isize); }
    assert_eq!(ask(|d| d.takers()), 1);
    tell(Msg::Lend);
    soon("the card takes files", || ask(|d| d.takers()) == 2);
    card.close();
    rest(200);
    tell(Msg::Lend);
    soon("and is forgotten", || ask(|d| d.takers()) == 1);

    // A sentence and the view options are windows of their own.
    say("There is no room for this size.");
    soon("the sentence", || slips().len() == 1);
    ask(|d| d.m.out.push(model::Do::Options(true)));
    soon("the view options", || slips().len() == 2);
    rest(6500);
    assert_eq!(slips().len(), 1, "the sentence goes after six seconds");
    ask(|d| d.m.out.push(model::Do::Options(false)));
    soon("closed", || slips().is_empty());

    // Moved, and Mac_into_pc closes at the same moment: the place is on the disk.
    let kept = |n: &str| serde_json::from_str::<Value>(&std::fs::read_to_string(data.join("desktop.json")).unwrap()).unwrap()["spots"].as_array().unwrap().iter().find(|s| s["path"].as_str().unwrap().ends_with(n)).map(|s| (s["col"].as_i64().unwrap() as i32, s["row"].as_i64().unwrap() as i32));
    // The widgets of a new data folder stand at the upper left: an icon let go under one of them goes beside it, as in the page.
    assert!(ask(|d| d.m.g.as_ref().unwrap().is_blocked(spot(11, 1)) && !d.m.g.as_ref().unwrap().is_blocked(spot(7, 5))));
    for (end, to) in [(true, (7, 5)), (false, (7, 6))] {
        let (a, b) = (middle("Paper 07.txt"), place(to.0, to.1));
        post(WM_MOUSEMOVE, 0, at(a)); post(WM_LBUTTONDOWN, 1, at(a)); post(WM_MOUSEMOVE, 1, at((a.0 + 20, a.1))); post(WM_MOUSEMOVE, 1, at(b)); post(WM_LBUTTONUP, 0, at(b));
        let _ = ask(|d| d.m.place.len()); // the messages before this one have come
        assert_ne!(kept("Paper 07.txt"), Some(to), "not yet");
        if end { settle(); assert_eq!(kept("Paper 07.txt"), Some(to)); }
    }

    // The next start: all where they were.
    let then = all();
    unmake();
    rest(400);
    assert_eq!(kept("Paper 07.txt"), Some((7, 6)), "closed without a word");
    let kept: Value = serde_json::from_str(&std::fs::read_to_string(data.join("desktop.json")).unwrap()).unwrap();
    let mut given = given;
    given["spots"] = kept["spots"].clone();
    make(&app, &given, last_shows(&data), m, k).unwrap();
    show(Duration::from_secs(5));
    soon("the same icons", || ask(|d| !d.m.place.is_empty()));
    let sorted = |s: &str| { let mut l: Vec<String> = s.split("; ").map(String::from).collect(); l.sort(); l };
    assert_eq!(sorted(&all()), sorted(&then), "after a new start");
    // Made and closed five times: nothing stays behind.
    // Icons that only stand in are asked for again after 4 s, and for that the sheet of pixels is there once more: the least of a while is what stays.
    let least = || { rest(3000); (0..12).map(|_| { rest(500); memory() }).fold(f64::INFINITY, f64::min) };
    let one = least();
    for _ in 0..5 { unmake(); rest(200); make(&app, &given, None, m, k).unwrap(); show(Duration::from_secs(5)); rest(500); }
    let five = least();
    note(&format!("five windows later: {:+.1} MB", five - one));
    assert!(five - one < 5.);
    // Read and used by a screen reader.
    {
        use crate::native::hud::spoken::reading::{reader::{loaded, Reader}, window};
        use windows::{core::Interface, Win32::UI::Accessibility::*};
        note(&format!("the library for screen readers before anybody asked: {}", loaded()));
        soon("all icons", || ask(|d| d.m.place.len()) > 30);
        rest(1000);
        let (a, h) = (Reader::new(), hwnd().0 as isize);
        let f = a.read(h);
        note(&f.tree());
        assert!(f.name == "Desktop" && f.kind == "list" && f.kids.len() == ask(|d| d.m.place.len()) && f.kids.iter().all(|i| i.kind == "list item" && i.chosen == Some(false) && i.place.1 as usize == f.kids.len()));
        let found = f.kids.iter().filter(|i| a.at_point(i.at[0] + i.at[2] / 2, i.at[1] + (30. * k) as i32).is_some_and(|e| unsafe { e.CurrentName() }.is_ok_and(|n| n == i.name.as_str()))).count();
        note(&format!("found from their places on the screen: {found} of {}, a program lies over the others", f.kids.len()));
        assert!(found > 10);
        // One is chosen, and has its menu.
        let one = f.kids.iter().find(|i| i.name.starts_with("Paper 11")).unwrap().name.clone();
        let e = a.element(h, &one).unwrap();
        unsafe { a.pattern::<IUIAutomationSelectionItemPattern>(&e, UIA_SelectionItemPatternId).unwrap().Select().unwrap(); }
        soon("it is chosen", || ask(|d| d.m.sel.len() == 1 && d.m.sel[0].ends_with("Paper 11.txt")));
        assert_eq!(a.read(h).find(&one).unwrap().chosen, Some(true));
        unsafe { e.cast::<IUIAutomationElement3>().unwrap().ShowContextMenu().unwrap(); }
        soon("its menu", || window("VtMenu") != 0);
        rest(300);
        let m = a.read(window("VtMenu"));
        note(&m.tree());
        assert!(m.name.starts_with("Paper 11") && m.kids.len() > 6);
        ask(|d| d.close_menu());
        soon("it goes", || window("VtMenu") == 0);
        // The view options: a button, a slider and a menu, used only by the reader.
        ask(|d| d.m.out.push(model::Do::Options(true)));
        soon("the view options", || window("MacIntoPcDeskSlip") != 0);
        rest(400);
        let o = window("MacIntoPcDeskSlip");
        note(&a.read(o).tree());
        let size = |v: f64| { let e = a.element(o, "Icon size:").unwrap(); unsafe { a.pattern::<IUIAutomationRangeValuePattern>(&e, UIA_RangeValuePatternId).unwrap().SetValue(v).unwrap(); } };
        size(50.);
        soon("larger icons", || ask(|d| d.m.st.icon) == 80);
        size(100. / 3.);
        soon("as before", || ask(|d| d.m.st.icon) == 64);
        a.press(o, "Sort by: None");
        soon("the menu Sort by", || window("VtMenu") != 0);
        rest(300);
        note(&a.read(window("VtMenu")).tree());
        ask(|d| d.close_menu());
        rest(300);
        a.press(o, "Close view options");
        soon("they are closed", || slips().is_empty());
    }
    let open = memory();
    unsafe { let _ = DestroyWindow(program); }
    unmake();
    rest(500);
    assert!(!show(Duration::from_millis(200)), "no window, no picture");
    note(&format!("what goes with the window: {:.1} MB", open - memory()));
    let _ = std::fs::remove_dir_all(&dir);
    note("to the end");
}
