//! Tells for 15 seconds what Mac_into_pc WOULD do with every Explorer window that appears: the folder it reads, when, and whether it
//! would take it over. Opens nothing, closes nothing, changes nothing.
//! `cargo run -p vt-win --example folders`, then open folders by hand: a folder, a file from the downloads of a browser, This PC,
//! the Recycle Bin, the Control Panel, a second tab.
//! `-- veil <window handle>`: puts the veil on this one window and measures it for 3 seconds. It goes by itself after 2 seconds.
//! `-- restore`: only lifts veils that are left.
use std::time::{Duration, Instant};
use vt_win::folders::{self, Desk, Look, View};
use windows::core::BOOL;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::UI::WindowsAndMessaging::{GetLayeredWindowAttributes, GetWindowLongPtrW, GWL_EXSTYLE, WS_EX_LAYERED};

// The very code that reads the windows in Mac_into_pc: vt-win does not know vt-files.
#[path = "../../vt-files/src/com.rs"]
mod com;
#[path = "../../vt-files/src/explorer.rs"]
#[allow(dead_code)]
mod explorer;

fn handle(hwnd: i64) -> HWND { HWND(hwnd as isize as *mut core::ffi::c_void) }

struct Trial { hwnd: i64, came: Instant, looks: u32, last: Option<View> }
impl Trial {
    fn say(&self, what: &str) { println!("{:#x} +{:4} ms: {what}", self.hwnd, self.came.elapsed().as_millis()); }
}
impl Desk for Trial {
    fn look(&mut self) -> Option<Look> {
        self.looks += 1;
        let asked = Instant::now();
        let view = explorer::look(handle(self.hwnd)).map(|v| View {
            shows: v.shows, is_dir: v.is_dir, chosen: v.chosen, chosen_file: v.chosen_file, picked: v.picked, editing: v.editing, filled: v.filled, tabs: v.tabs,
        });
        let dialog = folders::has_dialog(self.hwnd);
        if view != self.last || dialog {
            self.say(&format!("{view:?}, dialog {dialog}, read in {} ms", asked.elapsed().as_millis()));
            self.last.clone_from(&view);
        }
        folders::is_explorer(self.hwnd).then_some(Look { view, dialog })
    }
    fn open(&mut self, path: &str) -> Result<(), String> {
        self.say(&format!("WOULD open {path} in the Finder, then close this window"));
        Err("only a trial".into()) // and so nothing is ever closed
    }
    fn close(&mut self) -> bool {
        self.say("this must never be printed");
        false
    }
    fn lift(&mut self) {} // no veil here
    fn now(&self) -> Duration { self.came.elapsed() }
    fn rest(&mut self) { std::thread::sleep(Duration::from_millis(30)); }
}

unsafe extern "system" fn on_ctrl_c(_: u32) -> BOOL {
    folders::restore();
    false.into() // and then the end, as always
}

fn veil(hwnd: i64) -> Result<(), String> {
    let h = handle(hwnd);
    let state = || {
        let (ex, mut alpha) = (unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32, 255u8);
        if ex & WS_EX_LAYERED.0 != 0 { let _ = unsafe { GetLayeredWindowAttributes(h, None, Some(&mut alpha), None) }; }
        (ex, alpha, folders::is_veiled(hwnd))
    };
    unsafe { SetConsoleCtrlHandler(Some(on_ctrl_c), true) }.map_err(|e| e.to_string())?;
    let (before, began) = (state(), Instant::now());
    let say = |s: (u32, u8, bool)| println!("+{:4} ms: style {:#x}, alpha {}, marked {}", began.elapsed().as_millis(), s.0, s.1, s.2);
    say(before);
    if !folders::veil(hwnd) { return Err("This window is gone, or see-through already. It was left alone.".into()); }
    println!("the call took {} us", began.elapsed().as_micros());
    let mut last = before;
    while began.elapsed() < Duration::from_secs(3) {
        let now = state();
        if now != last { say(now); last = now; }
        std::thread::sleep(Duration::from_millis(2));
    }
    folders::restore();
    println!("{}", if state() == before { "All as before." } else { "NOT as before!" });
    Ok(())
}

fn main() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["veil", h] => return veil(h.strip_prefix("0x").map_or_else(|| h.parse(), |x| i64::from_str_radix(x, 16)).map_err(|_| "This is no window handle.")?),
        ["restore"] => { folders::restore(); return Ok(()); }
        [] => {}
        _ => return Err("folders [veil <window handle> | restore]".into()),
    }
    let folders = folders::only_watch(|hwnd| {
        std::thread::spawn(move || {
            let mut trial = Trial { hwnd, came: Instant::now(), looks: 0, last: None };
            trial.say("a new Explorer window");
            let end = folders::take_over(&mut trial);
            trial.say(&format!("{end:?} after {} looks", trial.looks));
        });
    })?;
    println!("Open some folders now. Nothing is changed. 15 seconds.");
    std::thread::sleep(Duration::from_secs(15));
    drop(folders);
    println!("The end.");
    Ok(())
}
