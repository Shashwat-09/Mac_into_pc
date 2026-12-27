//! What needs the graphics chip. No window of these is ever on the screen. All `#[ignore]`: `cargo test -p mac_into_pc wall -- --ignored --nocapture --test-threads=1`.
//! WALL_CHIP: a part of the name of another chip. WALL_OUT: a folder for the pictures. WALL_REF: one with the pictures of the page (<scene>-<light|dark>.png), to compare.
//! WALL_AT: another second than 20. WALL_PIC: a photo, compared with <WALL_REF>/picture.png.
use super::{chip::{compile, Chip, Screen, View, LOST}, scenes::SCENES, *};
use std::sync::atomic::Ordering::SeqCst;
use windows::{core::w, Win32::{Foundation::{HWND, RECT}, Graphics::{Dwm::*, Gdi::*}, System::{ProcessStatus::*, Threading::{GetCurrentProcess, GetCurrentThread}, WindowsProgramming::{QueryProcessCycleTime, QueryThreadCycleTime}}, UI::WindowsAndMessaging::*}};

/// The screen of the pictures of the page: 1707 x 1067 at 1.5.
const PAGE: (u32, u32) = (2561, 1601);

fn ready(v: &mut View, c: &mut Chip, t: f64, hour: f64) { while !v.prepare(c, t, hour).unwrap() { std::thread::sleep(Duration::from_micros(300)); } }
/// Rows of `p` stretched to w x h, as BGRA. Between two pixels it is a mean of both, like the screen does it with the pictures of the chip.
fn stretch(p: &RgbImage, (w, h): (u32, u32), rows: std::ops::Range<u32>, out: &mut Vec<u8>) {
    out.clear();
    if p.width() == 0 || p.height() == 0 { return; }
    // The two neighbours and how much of the second, in 256 parts.
    let at = |i: u32, n: u32, of: u32| {
        let x = ((i as f32 + 0.5) * of as f32 / n as f32 - 0.5).clamp(0.0, (of - 1) as f32);
        let a = x as u32;
        (a as usize, (a + 1).min(of - 1) as usize, ((x - a as f32) * 256.0) as u32)
    };
    let (data, line) = (p.as_raw(), p.width() as usize * 3);
    let across: Vec<_> = (0..w).map(|x| at(x, w, p.width())).collect();
    out.reserve(w as usize * rows.len() * 4);
    for y in rows {
        let (a, b, k) = at(y, h, p.height());
        let (a, b) = (&data[a * line..][..line], &data[b * line..][..line]);
        for &(l, r, j) in &across {
            for c in [2, 1, 0] {
                let mix = |row: &[u8]| row[l * 3 + c] as u32 * (256 - j) + row[r * 3 + c] as u32 * j;
                out.push(((mix(a) * (256 - k) + mix(b) * k + 32768) >> 16) as u8);
            }
            out.push(255);
        }
    }
}

/// Mean and largest difference for each colour, bytes of BGRA.
fn differ(a: &[u8], b: &[u8]) -> ([f64; 3], [u8; 3]) {
    assert_eq!(a.len(), b.len());
    let (mut sum, mut most) = ([0u64; 3], [0u8; 3]);
    for (a, b) in a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0) { for c in 0..3 { let d = a[c].abs_diff(b[c]); sum[c] += d as u64; most[c] = most[c].max(d); } }
    (sum.map(|s| s as f64 / (a.len() / 4) as f64), most)
}

#[test]
#[ignore]
fn the_scenes_look_like_the_page() {
    let mut c = Chip::open().unwrap();
    let at = std::env::var("WALL_AT").map_or(20.0, |t| t.parse().unwrap());
    println!("drawn by {}, second {at}", c.name);
    for s in &SCENES {
        let code = compile(s).unwrap();
        for (dark, name, hour) in [(false, "light", 15.0), (true, "dark", 23.0)] {
            let mut v = View::new(&c, s, &code, PAGE, dark).unwrap();
            ready(&mut v, &mut c, at, hour);
            let p = sheet::from_bgra(&v.picture(&c, at, hour).unwrap(), v.full.0, v.full.1).unwrap();
            let mut large = Vec::new();
            stretch(&p, PAGE, 0..PAGE.1, &mut large);
            if let Ok(dir) = std::env::var("WALL_OUT") { sheet::from_bgra(&large, PAGE.0, PAGE.1).unwrap().save(format!("{dir}/{}-{name}.png", s.id)).unwrap(); }
            let Ok(dir) = std::env::var("WALL_REF") else { continue };
            let page = image::open(format!("{dir}/{}-{name}.png", s.id)).unwrap().into_rgb8();
            let mut other = Vec::new();
            stretch(&page, PAGE, 0..PAGE.1, &mut other);
            let (mean, _) = differ(&large, &other);
            println!("{} {name}: mean difference to the page, blue green red: {mean:.2?}", s.id);
            assert!(mean.iter().all(|m| *m < 2.0));
        }
    }
    if let (Ok(photo), Ok(dir)) = (std::env::var("WALL_PIC"), std::env::var("WALL_REF")) {
        let (mut ours, mut page) = (Vec::new(), Vec::new());
        stretch(&sheet::load(photo.as_ref(), PAGE).unwrap(), PAGE, 0..PAGE.1, &mut ours);
        if let Ok(dir) = std::env::var("WALL_OUT") { sheet::from_bgra(&ours, PAGE.0, PAGE.1).unwrap().save(format!("{dir}/picture.png")).unwrap(); }
        stretch(&image::open(format!("{dir}/picture.png")).unwrap().into_rgb8(), PAGE, 0..PAGE.1, &mut page);
        let (mean, _) = differ(&ours, &page);
        println!("a photo: mean difference to the page, blue green red: {mean:.2?}");
        assert!(mean.iter().all(|m| *m < 2.0));
    }
}

#[test]
#[ignore]
fn a_second_is_the_same_picture_however_one_came_there_and_no_step_is_seen() {
    let mut c = Chip::open().unwrap();
    for s in &SCENES {
        let code = compile(s).unwrap();
        let mut fresh = View::new(&c, s, &code, PAGE, true).unwrap();
        ready(&mut fresh, &mut c, 120.0, 21.0);
        let at_once = fresh.picture(&c, 120.0, 21.0).unwrap();
        let mut ran = View::new(&c, s, &code, PAGE, true).unwrap();
        ready(&mut ran, &mut c, 20.0, 21.0);
        for i in 0..3000 { ran.snap(&c, 20.0 + i as f64 / 30.0, 21.0).unwrap(); }
        let later = ran.picture(&c, 120.0, 21.0).unwrap();
        let (mean, most) = differ(&at_once, &later);
        println!("{}: second 120 at once and after 100 s: mean {mean:.4?}, at most {most:?}", s.id);
        assert!(most.iter().all(|m| *m <= 1), "the same picture");

        // Two keys and a half: every strip changes its key more than twice in this time.
        let (mut before, mut steps) = (later, Vec::new());
        for i in 1..=25 {
            let now = ran.picture(&c, 120.0 + i as f64 / 30.0, 21.0).unwrap();
            let (mean, _) = differ(&before, &now);
            steps.push(mean.iter().sum::<f64>() / 3.0);
            before = now;
        }
        let (low, high) = steps.iter().fold((f64::MAX, 0.0f64), |a, s| (a.0.min(*s), a.1.max(*s)));
        println!("{}: from one picture to the next: {:.3?}", s.id, steps);
        assert!(high < 1.0 && high < 2.0 * low + 0.05, "small and even: {low} {high}");
    }
}

/// A hidden window that plays the desktop of Explorer.
pub struct Desktop(pub isize);
impl Desktop {
    pub fn new() -> Desktop {
        let (tx, rx) = channel();
        std::thread::spawn(move || unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); // a window goes only into one that counts pixels like it
            let h = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("STATIC"), None, WS_POPUP, 0, 0, 2560, 1600, None, None, None, None).unwrap();
            tx.send(h.0 as isize).unwrap();
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).0 > 0 { DispatchMessageW(&m); }
        });
        Desktop(rx.recv().unwrap())
    }
    /// As vt_win::desk does it. The desktop is hidden, so nothing comes on the screen.
    pub fn put(&self, wall: &Wall) {
        let h = HWND(wall.hwnd() as _);
        unsafe {
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let _ = ShowWindow(h, SW_HIDE);
            SetWindowLongPtrW(h, GWL_STYLE, (GetWindowLongPtrW(h, GWL_STYLE) as u32 & !WS_POPUP.0 | WS_CHILD.0) as isize);
            SetParent(h, Some(HWND(self.0 as _))).unwrap();
            SetLayeredWindowAttributes(h, windows::Win32::Foundation::COLORREF(0), 255, LWA_ALPHA).unwrap();
            SetWindowPos(h, Some(HWND_TOP), 0, 0, 2560, 1600, SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW).unwrap();
            assert!(!IsWindowVisible(h).as_bool(), "never on the screen");
        }
    }
}
pub fn alpha(wall: &Wall) -> u8 {
    let mut a = 0;
    unsafe { GetLayeredWindowAttributes(HWND(wall.hwnd() as _), None, Some(&mut a), None) }.unwrap();
    a
}
pub fn stands(wall: &Wall) -> bool { let (tx, rx) = channel(); wall.ask(move |s| { let _ = tx.send(s); }); rx.recv_timeout(Duration::from_secs(15)).unwrap() }
pub fn wait(what: &str, seconds: f64, f: impl Fn() -> bool) {
    let from = Instant::now();
    while !f() { assert!(from.elapsed().as_secs_f64() < seconds, "{what} takes too long"); std::thread::sleep(Duration::from_millis(20)); }
}
pub fn has_child(wall: &Wall) -> bool { unsafe { GetWindow(HWND(wall.hwnd() as _), GW_CHILD) }.is_ok() }

/// Private working set, MB.
pub fn memory() -> f64 {
    let mut c = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) }.unwrap();
    c.PrivateWorkingSetSize as f64 / 1048576.0
}
/// Seconds of work of this process so far, without what the test itself does. Counted by the processor: the times that Windows keeps are guessed
/// from who runs when its clock ticks, and somebody who wakes for a moment thirty times a second is met by that much too often or never.
pub fn work() -> f64 {
    static RATE: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    let (mut all, mut mine) = (0u64, 0u64);
    let own = || { let mut n = 0; unsafe { QueryThreadCycleTime(GetCurrentThread(), &mut n) }.unwrap(); n };
    let rate = *RATE.get_or_init(|| { let (n, from) = (own(), Instant::now()); while from.elapsed().as_millis() < 300 {} (own() - n) as f64 / from.elapsed().as_secs_f64() });
    unsafe { QueryProcessCycleTime(GetCurrentProcess(), &mut all) }.unwrap();
    mine += own();
    (all - mine) as f64 / rate
}

pub const MOVES: Says = Says { moving: true, why: "", rest: false, flow: 0, at: Some(20.0), hour: None, calm: false };
pub const RESTS: Says = Says { moving: false, why: "covered", ..MOVES };
pub fn order(art: Art, v: u64, dark: bool, says: Says) -> Order { Order { art, v, dark, says } }
fn scene(id: &str) -> Art { Art::Scene(id.into()) }

#[test]
#[ignore]
fn what_it_takes_in_memory_and_work() {
    let desktop = Desktop::new();
    std::thread::sleep(Duration::from_millis(300));
    let before = memory();
    println!("without a wallpaper {before:.1} MB");
    let mut good = true;
    for id in ["dunes", "bay", "silk", "aurora"] {
        let (tx, heard) = channel();
        let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(scene(id), 1, true, MOVES), move |h| { let _ = tx.send(h); }).unwrap();
        wait("the first picture", 30.0, || stands(&wall));
        desktop.put(&wall);
        wait("coming up", 5.0, || alpha(&wall) == 255);
        assert!(has_child(&wall) && matches!(heard.recv_timeout(Duration::from_secs(1)), Ok(Heard::Still(1, j)) if j.len() > 5000));
        for round in 0..3 {
            std::thread::sleep(Duration::from_secs(3));
            let (w, from, t) = (work(), Instant::now(), wall.second()().unwrap().0);
            std::thread::sleep(Duration::from_secs(6));
            let (load, far) = ((work() - w) / from.elapsed().as_secs_f64() * 100.0, wall.second()().unwrap().0 - t);
            let moving = memory();
            let n = GIVEN.load(SeqCst);
            wall.tell(order(scene(id), 1, true, RESTS));
            std::thread::sleep(Duration::from_secs(4));
            let (resting, here) = (memory(), wall.second()().unwrap());
            wait("giving back", 12.0, || GIVEN.load(SeqCst) > n);
            std::thread::sleep(Duration::from_secs(5)); // the driver takes a moment
            let given = memory();
            assert!(has_child(&wall) && wall.second()().unwrap() == here, "it stands where it stood");
            wall.tell(order(scene(id), 1, true, MOVES));
            let back = Instant::now();
            wait("coming back", 10.0, || wall.second()().unwrap() != here);
            let back = back.elapsed();
            println!("{id} round {round}, MB more than before: moving {:.1}, resting {:.1}, given back {:.1}; processor {load:.2} % of one core, {far:.2} s of the scene in 6 s, back after {back:.0?}", moving - before, resting - before, given - before);
            good &= load < 3.0 && (far - 6.0).abs() < 0.7;
        }
        let t = Instant::now();
        wall.close();
        println!("{id} closed in {:.0?}", t.elapsed());
    }
    let photo = std::env::temp_dir().join(format!("mac_into_pc-test-{}-wall-c.png", std::process::id()));
    RgbImage::from_fn(2560, 1600, |x, y| image::Rgb([(x / 11) as u8, (y / 7) as u8, 90])).save(&photo).unwrap();
    let n = GIVEN.load(SeqCst);
    let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(Art::Picture(photo.clone()), 1, true, MOVES), |_| {}).unwrap();
    wait("the photo", 30.0, || stands(&wall));
    desktop.put(&wall);
    wait("giving back", 15.0, || GIVEN.load(SeqCst) > n);
    std::thread::sleep(Duration::from_secs(5));
    let (w, from) = (work(), Instant::now());
    std::thread::sleep(Duration::from_secs(4));
    println!("a photo, MB more than before: {:.1}; processor {:.2} % of one core", memory() - before, (work() - w) / from.elapsed().as_secs_f64() * 100.0);
    wall.close();
    let _ = std::fs::remove_file(photo);
    std::thread::sleep(Duration::from_secs(1));
    println!("all closed: {:.1} MB more than before", memory() - before);
    assert!(good);
}

/// Private memory in one piece, from so many MB on: MB that are really in use of the whole, largest first. And all that Windows has promised us.
pub fn blocks(from: usize) -> (Vec<(f64, f64)>, f64) {
    use windows::Win32::System::Memory::{VirtualQuery, MEMORY_BASIC_INFORMATION, MEM_COMMIT, MEM_PRIVATE};
    let (mut all, mut at, mut m) = (std::collections::BTreeMap::<usize, (usize, usize)>::new(), 0usize, MEMORY_BASIC_INFORMATION::default());
    while unsafe { VirtualQuery(Some(at as _), &mut m, size_of_val(&m)) } != 0 {
        if m.State == MEM_COMMIT && m.Type == MEM_PRIVATE {
            let e = all.entry(m.AllocationBase as usize).or_default();
            e.0 += m.RegionSize;
            for page in (0..m.RegionSize).step_by(4096) {
                let mut p = PSAPI_WORKING_SET_EX_INFORMATION { VirtualAddress: (m.BaseAddress as usize + page) as _, ..Default::default() };
                if m.RegionSize >= 1 << 16 && unsafe { QueryWorkingSetEx(GetCurrentProcess(), (&raw mut p).cast(), size_of_val(&p) as u32) }.is_ok() && unsafe { p.VirtualAttributes.Flags } & 1 == 1 { e.1 += 4096; }
            }
        }
        at = m.BaseAddress as usize + m.RegionSize;
    }
    let mb = |n: usize| (n as f64 / 104857.6).round() / 10.0;
    let mut large: Vec<_> = all.values().filter(|b| b.0 >= from << 20).map(|b| (mb(b.1), mb(b.0))).collect();
    large.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut c = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), (&raw mut c).cast(), c.cb) }.unwrap();
    (large, c.PrivateUsage as f64 / 1048576.0)
}

#[test]
#[ignore]
fn no_picture_is_kept_that_nobody_needs() {
    let say = |what: &str| { std::thread::sleep(Duration::from_secs(2)); let (b, all) = blocks(4); println!("{what}: private {:.1} MB, promised {all:.1} MB; in one piece {b:?}", memory()); };
    let desktop = Desktop::new();
    say("nothing");
    { let _c = Chip::open().unwrap(); say("only a chip"); }
    say("no chip");
    for (what, art) in [("a scene", scene("dunes")), ("a photo", Art::Picture(PathBuf::from(std::env::var("WALL_PIC").unwrap_or_default())))] {
        if art == Art::Picture(PathBuf::new()) { continue; }
        let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(art.clone(), 1, true, MOVES), |_| {}).unwrap();
        wait("the first picture", 30.0, || stands(&wall));
        desktop.put(&wall);
        wait("coming up", 5.0, || alpha(&wall) == 255);
        say(&format!("{what}, just there"));
        // A photo gives back at once what it was read with.
        if let Art::Scene(_) = art {
            let n = GIVEN.load(SeqCst);
            wall.tell(order(art, 1, true, RESTS));
            wait("giving back", 14.0, || GIVEN.load(SeqCst) > n);
            say(&format!("{what}, given back"));
        }
        wall.close();
    }
}

#[test]
#[ignore]
fn one_wallpaper_goes_over_into_the_next() {
    let desktop = Desktop::new();
    let (tx, heard) = channel();
    let file = std::env::temp_dir().join(format!("mac_into_pc-test-{}-wall-a.png", std::process::id()));
    RgbImage::from_fn(300, 200, |x, _| image::Rgb([x as u8, 40, 90])).save(&file).unwrap();
    let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(scene("silk"), 1, false, MOVES), move |h| { let _ = tx.send(h); }).unwrap();
    wait("the first picture", 30.0, || stands(&wall));
    desktop.put(&wall);
    wait("coming up", 5.0, || alpha(&wall) == 255);
    let still = |v: u64| {
        let Ok(Heard::Still(n, jpeg)) = heard.recv_timeout(Duration::from_secs(20)) else { panic!("no still of {v}") };
        let p = image::load_from_memory(&jpeg).unwrap().into_rgb8();
        assert_eq!((n, p.dimensions()), (v, (960, 600)));
        assert!(p.pixels().map(|p| p.0[2] as u32).sum::<u32>() / (960 * 600) > 30, "not black");
    };
    still(1);
    // At night: the same second, another light.
    let t = wall.second()().unwrap().0;
    wall.tell(order(scene("silk"), 1, true, MOVES));
    still(1);
    let now = wall.second()().unwrap().0;
    assert!((t..t + 3.0).contains(&now), "{t} {now}");
    wall.tell(order(scene("aurora"), 2, true, Says { flow: 1, at: Some(700.0), hour: Some(3.0), ..MOVES }));
    still(2);
    assert!((700.0..702.0).contains(&wall.second()().unwrap().0), "from the moment it was told");
    // The clock screen goes: a jump at once.
    wall.tell(order(scene("aurora"), 2, true, Says { flow: 2, at: Some(900.0), hour: Some(3.0), ..MOVES }));
    std::thread::sleep(Duration::from_millis(500));
    assert!((900.0..902.0).contains(&wall.second()().unwrap().0));
    wall.tell(order(Art::Picture(file.clone()), 3, true, MOVES));
    wait("the picture", 20.0, || wall.second()().is_none());
    assert!(stands(&wall) && has_child(&wall));
    wall.tell(order(Art::Picture(file.with_extension("gone.png")), 4, true, MOVES));
    assert!(matches!(heard.recv_timeout(Duration::from_secs(10)), Ok(Heard::Failed(4))));
    wall.tell(order(scene("bay"), 5, false, RESTS));
    still(5);
    assert!(has_child(&wall) && stands(&wall));
    wall.close();
    let _ = std::fs::remove_file(file);
}

#[test]
#[ignore]
fn without_a_chip_its_colours_stand_there_until_it_comes_back() {
    let desktop = Desktop::new();
    let (tx, heard) = channel();
    LOST.store(true, SeqCst);
    let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(scene("silk"), 1, true, MOVES), move |h| { let _ = tx.send(h); }).unwrap();
    wait("the colours", 10.0, || stands(&wall));
    let still = || matches!(heard.recv_timeout(Duration::from_secs(15)), Ok(Heard::Still(1, _)));
    assert!(still() && wall.second()().is_none());
    desktop.put(&wall);
    wait("coming up", 5.0, || alpha(&wall) == 255);
    assert!(has_child(&wall), "Windows draws them without a chip");
    LOST.store(false, SeqCst);
    wall.again();
    wait("the scene", 5.0, || wall.second()().is_some());
    assert!(still(), "others take their colours from the scene now");
    std::thread::sleep(Duration::from_secs(2));

    let t = wall.second()().unwrap().0;
    LOST.store(true, SeqCst);
    wait("noticing", 2.0, || wall.second()().is_none());
    assert!(stands(&wall) && has_child(&wall) && still());
    std::thread::sleep(Duration::from_secs(4));
    assert!(stands(&wall) && has_child(&wall) && wall.second()().is_none(), "tried again, and not all the time");
    LOST.store(false, SeqCst);
    wait("coming back by itself", 20.0, || wall.second()().is_some());
    let now = wall.second()().unwrap().0;
    assert!(still() && (t..t + 3.0).contains(&now), "it goes on where it was: {t} {now}");
    wall.close();
}

#[test]
#[ignore]
fn under_the_lock_screen_it_is_ready_before_it_is_seen() {
    let desktop = Desktop::new();
    let rests = Says { moving: true, rest: true, ..MOVES };
    let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(scene("dunes"), 1, false, rests), |_| {}).unwrap();
    wait("the first picture", 30.0, || stands(&wall));
    desktop.put(&wall);
    wait("coming up", 5.0, || alpha(&wall) == 255);
    let n = GIVEN.load(SeqCst);
    wait("giving back", 13.0, || GIVEN.load(SeqCst) > n);
    let saver = Says { moving: false, why: "saver", ..rests };
    wall.tell(order(scene("dunes"), 1, false, saver));
    let n = GIVEN.load(SeqCst);
    std::thread::sleep(Duration::from_secs(12));
    assert_eq!(GIVEN.load(SeqCst), n, "kept as long as the lock screen is there");
    wall.tell(order(scene("dunes"), 1, false, Says { flow: 1, at: Some(500.0), hour: Some(9.0), ..saver }));
    std::thread::sleep(Duration::from_millis(100));
    let (t, hour) = wall.second()().unwrap();
    assert!((500.0..500.5).contains(&t) && (hour - 9.0).abs() < 0.1, "at once: {t} {hour}");
    std::thread::sleep(Duration::from_secs(4));
    let end = wall.second()().unwrap().0;
    std::thread::sleep(Duration::from_secs(1));
    assert!((501.0..503.0).contains(&end) && wall.second()().unwrap().0 == end, "three seconds, slower and slower: {end}");
    wall.close();
}

#[test]
#[ignore]
fn the_picture_before_goes_away_softly() {
    let desktop = Desktop::new();
    let child = unsafe { CreateWindowExW(WS_EX_NOPARENTNOTIFY, w!("STATIC"), None, WS_CHILD, 0, 0, 2560, 1600, Some(HWND(desktop.0 as _)), None, None, None) }.unwrap();
    let mut c = Chip::open().unwrap();
    let code = compile(&SCENES[2]).unwrap();
    let mut v = View::new(&c, &SCENES[2], &code, PAGE, true).unwrap();
    ready(&mut v, &mut c, 20.0, 21.0);
    let on = Screen::new(&c, child, v.full).unwrap();
    let (red, after) = (c.hand_over(&[0, 0, 200, 255].repeat(100), 10, 10).unwrap(), v.picture(&c, 20.0, 21.0).unwrap());
    for left in [1.0, 0.5, 0.0] {
        v.draw(&c, &on, 20.0, 21.0).unwrap();
        c.lay_over(&red, &on, left).unwrap();
        let want: Vec<u8> = after.as_chunks::<4>().0.iter().flat_map(|p| [(0, 0.0), (1, 0.0), (2, 200.0), (3, 255.0)].map(|(i, r)| if i == 3 { 255 } else { (r * left + p[i] as f64 * (1.0 - left)).round() as u8 })).collect();
        let drawn = c.read(&on.copy(&c, 0).unwrap(), 4).unwrap();
        let (mean, most) = differ(&drawn, &want);
        assert!(most.iter().all(|m| *m <= 1), "{left}: {mean:?} {most:?}");
        on.show(&c).unwrap();
        assert_eq!(c.read(&on.last(&c).unwrap(), 4).unwrap(), drawn, "the one that is seen now can be read");
    }
}

#[test]
#[ignore]
fn a_photo_is_drawn_pixel_for_pixel_also_without_a_chip() {
    let desktop = Desktop::new();
    let p = RgbImage::from_fn(640, 400, |x, y| image::Rgb([(x % 256) as u8, (y % 256) as u8, (x * y % 251) as u8]));
    for c in [Chip::open().unwrap(), Chip::weak().unwrap()] {
        let child = unsafe { CreateWindowExW(WS_EX_NOPARENTNOTIFY, w!("STATIC"), None, WS_CHILD, 0, 0, 2560, 1600, Some(HWND(desktop.0 as _)), None, None, None) }.unwrap();
        let on = Screen::new(&c, child, (640, 400)).unwrap();
        c.lay(&c.hand_over(&sheet::to_bgra(&p), 640, 400).unwrap(), &on).unwrap();
        assert_eq!(sheet::from_bgra(&c.read(&on.copy(&c, 0).unwrap(), 4).unwrap(), 640, 400).unwrap(), p, "{}", c.name);
        on.show(&c).unwrap();
    }
}

/// With the profile of this PC, if it has one.
#[test]
#[ignore]
fn the_screen_gets_its_own_colours_and_the_others_do_not() {
    if !vt_draw::screen::refresh() { return println!("this screen has no profile"); }
    let desktop = Desktop::new();
    let child = unsafe { CreateWindowExW(WS_EX_NOPARENTNOTIFY, w!("STATIC"), None, WS_CHILD, 0, 0, 2560, 1600, Some(HWND(desktop.0 as _)), None, None, None) }.unwrap();
    let mut c = Chip::open().unwrap();
    // All colours in steps of 5, and all greys.
    let p = RgbImage::from_fn(52 * 52, 53, |x, y| image::Rgb(if y == 52 { [(x % 256) as u8; 3] } else { [x % 52 * 5, x / 52 * 5, y * 5].map(|v| v as u8) }));
    let mut on = Screen::new(&c, child, p.dimensions()).unwrap();
    c.lay(&c.hand_over(&sheet::to_bgra(&p), p.width(), p.height()).unwrap(), &on).unwrap();
    let drawn = c.read(&on.copy(&c, 0).unwrap(), 4).unwrap();
    let mut want = sheet::to_bgra(&p);
    vt_draw::screen::convert_pixels(&mut want);
    let (mean, most) = differ(&drawn, &want);
    println!("to the kit's own colours: mean {mean:.2?}, at most {most:?}");
    let at = |r: u32, g: u32, b: u32| { let i = ((b / 5 * p.width() + r / 5 + g / 5 * 52) * 4) as usize; [drawn[i + 2], drawn[i + 1], drawn[i]] };
    println!("blue (0, 135, 255) becomes {:?}", at(0, 135, 255));
    assert!(mean.iter().all(|m| *m < 0.6) && most.iter().all(|m| *m <= 4));
    for x in 0..256 { let i = ((52 * p.width() + x) * 4) as usize; for k in 0..3 { assert!(drawn[i + k].abs_diff(x as u8) <= 1, "grey {x} stays grey: {:?}", &drawn[i..i + 3]); } }
    // A scene: converted on the screen, and not in the picture for the others.
    let mut v = View::new(&c, &SCENES[2], &compile(&SCENES[2]).unwrap(), PAGE, false).unwrap();
    ready(&mut v, &mut c, 20.0, 15.0);
    on.resize(&c, v.full).unwrap();
    v.draw(&c, &on, 20.0, 15.0).unwrap();
    let (seen, mut plain) = (c.read(&on.copy(&c, 0).unwrap(), 4).unwrap(), v.picture(&c, 20.0, 15.0).unwrap());
    println!("the scene on the screen and in the still: {:.2?} apart", differ(&seen, &plain).0);
    vt_draw::screen::convert_pixels(&mut plain);
    let (mean, most) = differ(&seen, &plain);
    println!("the still converted by the kit: mean {mean:.2?}, at most {most:?}");
    assert!(mean.iter().all(|m| *m < 0.6) && most.iter().all(|m| *m <= 3));
}

// ---------- on the real desktop ----------
/// A small window of ours that shows a piece of the desktop live, also while other windows cover that. What it shows is only compared in
/// here, never kept.
pub struct Eye { h: HWND, thumb: isize }
impl Eye {
    const AT: (i32, i32, i32, i32) = (40, 40, 320, 200);
    pub fn new() -> Eye {
        unsafe {
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE;
            let h = CreateWindowExW(ex, w!("STATIC"), None, WS_POPUP, Eye::AT.0, Eye::AT.1, Eye::AT.2, Eye::AT.3, None, None, None, None).unwrap();
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let thumb = DwmRegisterThumbnail(h, FindWindowW(w!("Progman"), None).unwrap()).unwrap();
            let (all, part) = (RECT { left: 0, top: 0, right: Eye::AT.2, bottom: Eye::AT.3 }, RECT { left: 800, top: 300, right: 1760, bottom: 900 });
            DwmUpdateThumbnailProperties(thumb, &DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_VISIBLE | DWM_TNP_OPACITY, rcDestination: all, rcSource: part, opacity: 255, fVisible: true.into(), fSourceClientAreaOnly: false.into() }).unwrap();
            Eye { h, thumb }
        }
    }
    /// The next picture of the screen.
    pub fn look(&self) -> Vec<u8> {
        let (x, y, w, h) = Eye::AT;
        let mut out = vec![0u8; (w * h * 4) as usize];
        unsafe {
            let mut m = MSG::default();
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { DispatchMessageW(&m); }
            let _ = DwmFlush();
            let screen = GetDC(None);
            let (dc, bits) = (CreateCompatibleDC(Some(screen)), CreateCompatibleBitmap(screen, w, h));
            let before = SelectObject(dc, bits.into());
            BitBlt(dc, 0, 0, w, h, Some(screen), x, y, SRCCOPY).unwrap();
            SelectObject(dc, before);
            let mut head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            GetDIBits(dc, bits, 0, h as u32, Some(out.as_mut_ptr().cast()), &mut head, DIB_RGB_COLORS);
            let _ = DeleteObject(bits.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
        }
        out
    }
    pub fn watch(&self, seconds: f64) -> Vec<Vec<u8>> { let from = Instant::now(); std::iter::from_fn(|| (from.elapsed().as_secs_f64() < seconds).then(|| self.look())).collect() }
}
impl Drop for Eye { fn drop(&mut self) { unsafe { let _ = DwmUnregisterThumbnail(self.thumb); let _ = DestroyWindow(self.h); } } }

/// Off the desktop in every case.
pub struct Laid(pub Option<Wall>);
impl Drop for Laid { fn drop(&mut self) { if let Some(w) = self.0.take() { vt_win::desk::take_out(w.hwnd()); w.close(); } } }

pub fn mean(a: &[u8], b: &[u8]) -> f64 { differ(a, b).0.iter().sum::<f64>() / 3.0 }
/// How far each picture is from the nearest mixture of the two ends: the largest of all, and the mixtures.
pub fn between(all: &[Vec<u8>], a: &[u8], b: &[u8]) -> (f64, Vec<f64>) {
    let mut worst = 0.0f64;
    let ways = all.iter().map(|p| {
        let (mut up, mut down) = (0.0, 0.0);
        for ((p, a), b) in p.iter().zip(a).zip(b) { let (d, q) = (*b as f64 - *a as f64, *p as f64 - *a as f64); up += d * q; down += d * d; }
        let k = if down > 0.0 { (up / down).clamp(0.0, 1.0) } else { 0.0 };
        let mix: Vec<u8> = a.iter().zip(b).map(|(a, b)| (*a as f64 * (1.0 - k) + *b as f64 * k).round() as u8).collect();
        worst = worst.max(mean(p, &mix));
        k
    }).collect();
    (worst, ways)
}

/// Puts a wallpaper behind the icons of this PC for half a minute, so only with WALL_SCREEN=1, and only when nobody uses the PC.
#[test]
#[ignore]
fn nothing_but_our_last_picture_is_seen_on_the_real_desktop() {
    if std::env::var("WALL_SCREEN").is_err() { return; }
    unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(38)); println!("too long"); std::process::exit(9); }); // its windows go with it
    vt_draw::screen::refresh();
    let eye = Eye::new();
    std::thread::sleep(Duration::from_millis(400));
    let windows = eye.look();
    let stands_still = Says { moving: false, why: "battery", ..MOVES };
    let (m, _) = vt_win::primary_monitor();
    let mut laid = Laid(Some(Wall::open(m, order(scene("dunes"), 1, false, stands_still), |_| {}).unwrap()));
    let wall = laid.0.as_ref().unwrap();
    wait("the first picture", 10.0, || stands(wall));
    let h = wall.hwnd();
    let puts = std::thread::spawn(move || vt_win::desk::put_behind_icons(h));
    let up = eye.watch(1.5);
    assert!(puts.join().unwrap(), "behind the icons");
    let ours = eye.look();
    let (far, ways) = between(&up, &windows, &ours);
    println!("coming up: {} pictures, at most {far:.2} from a mixture of Windows' picture and ours; ours from {:.0?}", ways.len(), ways.iter().step_by(12).map(|k| (k * 100.0).round()).collect::<Vec<_>>());
    println!("Windows' picture is {:.1} away from ours", mean(&windows, &ours));
    let mut good = far < 3.0;

    wall.tell(order(scene("dunes"), 1, false, MOVES));
    std::thread::sleep(Duration::from_millis(1500));
    wall.tell(order(scene("dunes"), 1, false, RESTS));
    std::thread::sleep(Duration::from_millis(1500));
    let (last, n, mut most, from) = (eye.look(), GIVEN.load(SeqCst), 0.0f64, Instant::now());
    let mut looks = 0;
    while GIVEN.load(SeqCst) == n && from.elapsed().as_secs_f64() < 13.0 { most = most.max(mean(&eye.look(), &last)); looks += 1; }
    assert!(GIVEN.load(SeqCst) > n);
    for p in eye.watch(1.0) { most = most.max(mean(&p, &last)); looks += 1; }
    println!("resting, and giving back: {looks} pictures, at most {most:.2} from our last one");
    good &= most < 3.0;
    wall.tell(order(scene("dunes"), 1, false, MOVES));
    let back = eye.watch(2.5);
    let most = back.iter().map(|p| mean(p, &last)).fold(0.0, f64::max);
    println!("coming back: {} pictures, at most {most:.2} from it, the last one {:.2}", back.len(), mean(&back[back.len() - 1], &last));
    good &= most < 3.0;

    let photo = std::env::temp_dir().join(format!("mac_into_pc-test-{}-wall-b.png", std::process::id()));
    RgbImage::from_fn(640, 400, |x, y| image::Rgb([(x / 3) as u8, (y / 2) as u8, 90])).save(&photo).unwrap();
    for (what, art, dark, v) in [("another scene", scene("silk"), false, 2), ("the same at night", scene("silk"), true, 2), ("a photo", Art::Picture(photo.clone()), true, 3), ("a scene again", scene("dunes"), true, 4)] {
        wall.tell(order(art, v, dark, stands_still));
        let all = eye.watch(2.4);
        let (far, ways) = between(&all, &all[0], &all[all.len() - 1]);
        for (i, p) in all.iter().enumerate() { if between(std::slice::from_ref(p), &all[0], &all[all.len() - 1]).0 > 3.0 { println!("   picture {i}: {:.1} from the old one, {:.1} from the new one, {:.1} from Windows' picture, mean {:.0?}", mean(p, &all[0]), mean(p, &all[all.len() - 1]), mean(p, &windows), differ(p, &vec![0; p.len()]).0); } }
        println!("{what}: {} pictures, at most {far:.2} from a mixture of the two, {:.1} apart; {:.0?}", all.len(), mean(&all[0], &all[all.len() - 1]), ways.iter().step_by(20).map(|k| (k * 100.0).round()).collect::<Vec<_>>());
        good &= far < 3.0;
    }
    let _ = std::fs::remove_file(photo);
    drop(laid.0.take().map(|w| Laid(Some(w))));
    std::thread::sleep(Duration::from_millis(500));
    println!("and gone: {:.2} from Windows' picture", mean(&eye.look(), &windows));
    assert!(good);
}
