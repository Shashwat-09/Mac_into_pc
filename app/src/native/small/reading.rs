//! For tests: a part is read by a real client of UI Automation, as a screen reader is one, on a desktop of its own that nobody sees (CreateDesktopW):
//! the test starts itself there once more. The screen of the user is never touched, no key is sent and the mouse is not moved.
#[path = "../../../../crates/vt-draw/tests/reader/mod.rs"]
pub mod reader;
use std::time::{Duration, Instant};
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM, WAIT_OBJECT_0, WPARAM};
use windows::Win32::System::StationsAndDesktops::{CloseDesktop, CreateDesktopW, GetThreadDesktop, GetUserObjectInformationW, UOI_NAME};
use windows::Win32::System::Threading::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const STAGE: &str = "MacIntoPcReadTest";
fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }
fn desktop_name() -> String {
    let mut name = [0u16; 128];
    let read = unsafe { GetThreadDesktop(GetCurrentThreadId()).and_then(|d| GetUserObjectInformationW(HANDLE(d.0), UOI_NAME, Some(name.as_mut_ptr().cast()), 256, None)) };
    let n = name.iter().position(|c| *c == 0).unwrap_or(0);
    read.map(|()| String::from_utf16_lossy(&name[..n])).unwrap_or_default()
}
fn log_of(desktop: &str) -> std::path::PathBuf { std::env::temp_dir().join(format!("{desktop}.txt")) }
/// What the test there has to say.
pub fn note(text: &str) { use std::io::Write; let _ = std::fs::OpenOptions::new().create(true).append(true).open(log_of(&desktop_name())).and_then(|mut f| writeln!(f, "{text}")); }
/// False: this is the desktop of the user. Nothing may be opened here.
pub fn on_stage() -> bool {
    let there = desktop_name().starts_with(STAGE);
    if there { std::panic::set_hook(Box::new(|p| note(&format!("FAILED {p}")))); vt_draw::on_fault(|f| note(&format!("FAILED {f}"))); }
    there
}
/// Plays the ignored test with this name there, and prints what it noted. It ends with `note("to the end")`.
pub fn play(part: &str) {
    let desktop = format!("{STAGE}-{}-{}", std::process::id(), part.len());
    let (name, exe) = (wide(&desktop), std::env::current_exe().unwrap());
    let mut line = wide(&format!("\"{}\" {part} --exact --ignored --nocapture", exe.display()));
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
    assert!(ended && code == 0 && said.contains("to the end") && !said.contains("FAILED"), "ended {ended}, code {code}\n{said}");
}
/// The first window of this class that shows here; 0: there is none.
pub fn window(class: &str) -> isize { let c = wide(class); unsafe { FindWindowW(PCWSTR(c.as_ptr()), None) }.ok().filter(|h| unsafe { IsWindowVisible(*h) }.as_bool()).map_or(0, |h| h.0 as isize) }
pub fn soon(what: &str, f: impl Fn() -> bool) { let until = Instant::now() + Duration::from_secs(15); while !f() { assert!(Instant::now() < until, "{what}"); rest(20); } }
pub fn rest(ms: u64) { std::thread::sleep(Duration::from_millis(ms)); }
/// A button of the mouse, down and up, told to the window alone. x, y: its pixels.
pub fn click(h: isize, x: i32, y: i32, right: bool) {
    let (at, all) = (LPARAM(((y as isize) << 16) | x as isize), if right { [WM_RBUTTONDOWN, WM_RBUTTONUP] } else { [WM_LBUTTONDOWN, WM_LBUTTONUP] });
    for m in all { unsafe { PostMessageW(Some(HWND(h as _)), m, WPARAM(1), at).unwrap(); } }
    rest(250);
}
/// Every element that can be pressed is found at its middle, by the way of Windows from a point of the screen. Gives how many.
pub fn found_at_their_places(a: &reader::Reader, f: &reader::Found, but: &[&str]) -> usize {
    let mut n = 0;
    for (_, e) in f.all() {
        if !(e.press || e.open.is_some() || e.on.is_some()) || e.at[2] < 2 || but.contains(&e.name.as_str()) { continue; }
        let (x, y) = (e.at[0] + e.at[2] / 2, e.at[1] + e.at[3] / 2);
        let there = a.at_point(x, y).map(|e| unsafe { e.CurrentName() }.unwrap_or_default().to_string());
        assert_eq!(there.as_deref(), Some(e.name.as_str()), "at {x}, {y}");
        n += 1;
    }
    n
}
