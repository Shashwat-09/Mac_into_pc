//! Prints what vt-win sees on this PC. Only reads: it moves, hides and opens nothing, and installs no keyboard hook.
//! Titles are private, so only their first 12 characters are shown.
//! `probe 30` watches for 30 seconds instead of 2.
use std::time::{Duration, Instant};
use vt_win::{watch, WindowInfo};

fn show(w: &WindowInfo) {
    let title: String = w.title.chars().take(12).collect();
    let flags: String = [(w.focused, 'F'), (w.minimized, 'm'), (w.maximized, 'M')]
        .iter()
        .map(|&(on, c)| if on { c } else { '-' })
        .collect();
    println!("  {:>9x} {flags} [{title}] {}", w.hwnd, w.app_name);
    println!("            exe    {}", w.exe);
    println!("            aumid  {}", w.aumid);
    println!("            target {}", w.target);
}

fn main() {
    let begin = Instant::now();
    let list = vt_win::list_windows();
    let first = begin.elapsed();
    let begin = Instant::now();
    let _ = vt_win::list_windows();
    println!("list_windows(): {} windows, {first:.1?}, again {:.1?}", list.len(), begin.elapsed());
    list.iter().for_each(show);
    println!("foreground():");
    match vt_win::foreground() {
        Some(w) => show(&w),
        None => println!("  none"),
    }
    println!("primary_monitor():     {:?}", vt_win::primary_monitor());
    println!("cursor():              {:?}", vt_win::cursor());
    println!("wallpaper_path():      {:?}", vt_win::wallpaper_path());
    println!("maximized_color():     {:?}", vt_win::maximized_color());
    println!("fullscreen_in_front(): {}", vt_win::fullscreen_in_front());
    println!("taskbar::is_hidden():  {}", vt_win::taskbar::is_hidden());

    let seconds = std::env::args().nth(1).and_then(|a| a.parse().ok()).unwrap_or(2);
    println!("watch::start for {seconds} seconds:");
    let begin = Instant::now();
    match watch::start(move |e| println!("  {:>7.1?} {e:?}", begin.elapsed())) {
        Ok(watcher) => {
            std::thread::sleep(Duration::from_secs(seconds));
            let stop = Instant::now();
            drop(watcher);
            println!("stopped in {:.1?}", stop.elapsed());
        }
        Err(e) => println!("  failed: {e}"),
    }
}
