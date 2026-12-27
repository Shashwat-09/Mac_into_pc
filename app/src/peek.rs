//! Pictures of windows for the dock, "Keep on top", and the recycle bin.
use crate::{commands::run, state::{self, lock}};
use serde::Serialize;
use std::{
    sync::{mpsc::channel, Condvar, Mutex},
    time::{Duration, Instant},
};
use vt_win::shot::{self, Pixels};
use windows::core::PCWSTR;
use windows::Win32::UI::Shell::{SHQueryRecycleBinW, SHQUERYRBINFO};

const WIDEST: u32 = 520;
const QUALITY: u8 = 80;
/// The program that owns a window has to paint it. One that does not answer in this time gives no picture.
const PATIENCE: Duration = Duration::from_millis(400);

/// Two places to paint at, so that never more than two threads are stuck in programs that do not answer.
struct Desk { busy: Mutex<Vec<i64>>, freed: Condvar }
static DESK: Desk = Desk::new();
const PLACES: usize = 2;

/// Gives the place back however the painting ends.
struct Place(&'static Desk, i64);
impl Drop for Place {
    fn drop(&mut self) {
        lock(&self.0.busy).retain(|h| *h != self.1);
        self.0.freed.notify_all();
    }
}

impl Desk {
    const fn new() -> Desk { Desk { busy: Mutex::new(Vec::new()), freed: Condvar::new() } }

    /// A place for this window. Waits for one; the same window is never painted twice at a time.
    fn place(&'static self, hwnd: i64, patience: Duration) -> Option<Place> {
        let until = Instant::now() + patience;
        let mut busy = lock(&self.busy);
        while busy.len() >= PLACES || busy.contains(&hwnd) {
            let left = until.checked_duration_since(Instant::now())?;
            busy = self.freed.wait_timeout(busy, left).unwrap_or_else(|e| e.into_inner()).0;
        }
        busy.push(hwnd);
        Some(Place(self, hwnd))
    }

    fn paint<T: Send + 'static>(&'static self, hwnd: i64, patience: Duration, paint: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
        let place = self.place(hwnd, patience)?;
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .spawn(move || {
                let _place = place;
                let _ = tx.send(paint());
            })
            .ok()?;
        rx.recv_timeout(patience).ok().flatten()
    }
}

/// JPEG of a window as it looks now, at most 520 px wide. None: minimized, not responding, gone or protected.
pub fn picture(hwnd: i64) -> Option<Vec<u8>> {
    if !lock(&LISTED).has(hwnd, Instant::now(), handles) { return None; }
    jpeg(&DESK.paint(hwnd, PATIENCE, move || shot::window(hwnd, WIDEST))?)
}

/// The windows of the dock, remembered for a moment: the dock asks for pictures several times a second.
struct Listed { read: Option<Instant>, windows: Vec<i64> }
static LISTED: Mutex<Listed> = Mutex::new(Listed { read: None, windows: Vec::new() });
impl Listed {
    const FRESH: Duration = Duration::from_secs(2);
    /// A window that is not in the list may be new, so then the list is read again sooner.
    const MISSED: Duration = Duration::from_millis(250);
    fn has(&mut self, hwnd: i64, now: Instant, read: impl FnOnce() -> Vec<i64>) -> bool {
        let good = if self.windows.contains(&hwnd) { Self::FRESH } else { Self::MISSED };
        if self.read.is_none_or(|t| now.duration_since(t) >= good) { (self.read, self.windows) = (Some(now), read()); }
        self.windows.contains(&hwnd)
    }
}
fn handles() -> Vec<i64> { vt_win::list_windows().iter().map(|w| w.hwnd).collect() }

fn jpeg(p: &Pixels) -> Option<Vec<u8>> {
    let rgb: Vec<u8> = p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[0], c[1], c[2]]).collect();
    let mut file = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, QUALITY).encode(&rgb, p.w, p.h, image::ExtendedColorType::Rgb8).ok()?;
    Some(file)
}

/// Only windows of the dock: not the taskbar, not our bars and popups, nothing that is part of Windows.
fn known(hwnd: i64) -> Result<(), String> {
    if handles().contains(&hwnd) { Ok(()) } else { Err("That window is no longer there.".into()) }
}

#[tauri::command]
pub async fn window_top(hwnd: i64) -> Result<bool, String> { run(move || known(hwnd).map(|_| shot::is_top(hwnd))).await }

#[tauri::command]
pub async fn set_window_top(hwnd: i64, on: bool) -> Result<(), String> {
    run(move || {
        known(hwnd)?;
        if shot::set_top(hwnd, on) { Ok(()) } else { Err("Windows did not let Mac_into_pc change that window.".into()) }
    })
    .await
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize)]
pub struct Bin { pub items: u64, pub bytes: u64 }

fn read_bin() -> Result<Bin, String> {
    let mut b = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut b) }.map_err(|e| state::plain(e.to_string(), "The recycle bin could not be read."))?;
    Ok(Bin { items: b.i64NumItems.max(0) as u64, bytes: b.i64Size.max(0) as u64 })
}

/// What lies in the recycle bin, all drives together. Empty when Windows cannot say. May touch the disk: not on the UI thread.
pub fn bin() -> Bin { read_bin().unwrap_or_default() }

#[tauri::command]
pub async fn bin_state() -> Result<Bin, String> { run(read_bin).await }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

    const SOON: Duration = Duration::from_millis(60);

    #[test]
    fn a_picture_that_a_decoder_reads() {
        let p = Pixels { w: 40, h: 20, rgba: [200, 40, 90, 255].repeat(800) };
        let img = image::load_from_memory(&jpeg(&p).expect("a file")).expect("a picture").to_rgb8();
        assert_eq!(img.dimensions(), (40, 20));
        let c = img.get_pixel(20, 10).0;
        assert!(c.iter().zip([200u8, 40, 90]).all(|(a, b)| a.abs_diff(b) < 6), "{c:?}");
    }

    #[test]
    fn no_picture_of_a_window_that_is_not_there() {
        assert_eq!(picture(0), None);
        assert!(known(0).is_err());
    }

    #[test]
    fn only_windows_of_the_dock_are_painted_and_the_list_is_read_seldom() {
        let (mut l, t, reads) = (Listed { read: None, windows: Vec::new() }, Instant::now(), std::cell::Cell::new(0));
        let mut has = |hwnd, ms, list: &[i64]| l.has(hwnd, t + Duration::from_millis(ms), || { reads.set(reads.get() + 1); list.to_vec() });
        for ms in [0, 250, 500, 1000, 1999] { assert!(has(5, ms, &[5, 6])); }
        assert_eq!(reads.get(), 1);
        assert!(!has(5, 2000, &[6]), "closed meanwhile");
        assert!(!has(9, 2100, &[9]) && reads.get() == 2, "asking for a stranger over and over reads nothing");
        assert!(has(9, 2250, &[6, 9]), "a new window");
        assert_eq!(reads.get(), 3);
    }

    #[test]
    fn slow_programs_never_hold_more_than_two_threads() {
        static D: Desk = Desk::new();
        static RUNNING: AtomicUsize = AtomicUsize::new(0);
        let stuck = || {
            RUNNING.fetch_add(1, SeqCst);
            std::thread::sleep(SOON * 8);
            RUNNING.fetch_sub(1, SeqCst);
            Some(1)
        };
        let t = Instant::now();
        assert_eq!(D.paint(1, SOON, stuck), None, "given up");
        assert!(t.elapsed() < SOON * 6);
        assert_eq!(D.paint(1, SOON, || Some(2)), None, "still being painted: not a second time");
        assert_eq!(D.paint(2, SOON, stuck), None);
        assert_eq!(D.paint(3, SOON, || Some(3)), None, "both places are taken");
        assert_eq!(RUNNING.load(SeqCst), 2);
        assert_eq!(D.paint(3, SOON * 40, || Some(3)), Some(3), "a place came free");
    }

    #[test]
    fn a_crash_while_painting_gives_the_place_back() {
        static D: Desk = Desk::new();
        for _ in 0..3 { assert_eq!(D.paint(1, SOON * 10, || -> Option<u8> { std::panic::resume_unwind(Box::new("a crash")) }), None); }
        assert_eq!(D.paint(1, SOON * 10, || Some(1)), Some(1));
    }
}
