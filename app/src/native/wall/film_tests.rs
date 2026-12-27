//! Films and pictures that move. The films are made here with Media Foundation, each picture with its number in it. No window is on the screen.
//! All `#[ignore]`, as in tests.rs. WALL_MOVING: a folder with the pictures of pics.py, films of the browser (<name>.webm) and what its page makes of
//! them (<name>-page.png).
use super::{chip::{Chip, Screen}, reel::{self, Reel, Seen}, tests::*, *};
use std::{path::Path, sync::atomic::Ordering::SeqCst};
use windows::{core::{w, HSTRING}, Win32::{Media::MediaFoundation::*, UI::WindowsAndMessaging::*}};

/// Of red, green and blue as they are written into the lower half of each picture.
const PATCHES: [[u8; 3]; 8] = [[255, 0, 0], [0, 255, 0], [0, 0, 255], [230, 180, 150], [40, 90, 160], [128, 128, 128], [245, 245, 245], [16, 16, 16]];
const BITS: usize = 12;

#[derive(Clone, Copy)]
pub struct Made { pub size: (u32, u32), pub fps: u32, pub n: u32, pub old: bool, pub full: bool, pub turn: u32, pub hevc: bool, pub b: u32 }
impl Default for Made { fn default() -> Made { Made { size: (1920, 1080), fps: 30, n: 90, old: false, full: false, turn: 0, hevc: false, b: 0 } } }

/// Light and colour of the television, `old` or new, whole range or not.
fn yuv([r, g, b]: [u8; 3], old: bool, full: bool) -> [u8; 3] {
    let (kr, kb) = if old { (0.299, 0.114) } else { (0.2126, 0.0722) };
    let [r, g, b] = [r, g, b].map(|v| v as f64 / 255.0);
    let y = kr * r + (1.0 - kr - kb) * g + kb * b;
    let (u, v) = ((b - y) / (2.0 * (1.0 - kb)), (r - y) / (2.0 * (1.0 - kr)));
    if full { [y * 255.0, 128.0 + u * 255.0, 128.0 + v * 255.0] } else { [16.0 + y * 219.0, 128.0 + u * 224.0, 128.0 + v * 224.0] }.map(|v| v.round().clamp(0.0, 255.0) as u8)
}

/// A film with the number of each picture as black and white fields in its upper half, and the colours in the lower one.
pub fn make(path: &Path, m: Made) {
    unsafe {
        MFStartup(MF_VERSION, MFSTARTUP_LITE).unwrap();
        let _ = std::fs::remove_file(path);
        let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None).unwrap();
        let (w, h) = m.size;
        let two = |a: u32, b: u32| (a as u64) << 32 | b as u64;
        let kind = |sub, out: bool| {
            let t = MFCreateMediaType().unwrap();
            t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).unwrap();
            t.SetGUID(&MF_MT_SUBTYPE, &sub).unwrap();
            t.SetUINT64(&MF_MT_FRAME_SIZE, two(w, h)).unwrap();
            t.SetUINT64(&MF_MT_FRAME_RATE, two(m.fps, 1)).unwrap();
            t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, two(1, 1)).unwrap();
            t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).unwrap();
            t.SetUINT32(&MF_MT_YUV_MATRIX, if m.old { MFVideoTransferMatrix_BT601.0 } else { MFVideoTransferMatrix_BT709.0 } as u32).unwrap();
            t.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32).unwrap();
            t.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32).unwrap();
            t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, if m.full { MFNominalRange_0_255.0 } else { MFNominalRange_16_235.0 } as u32).unwrap();
            if out {
                t.SetUINT32(&MF_MT_AVG_BITRATE, w * h * 4).unwrap();
                if m.b > 0 { t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32).unwrap(); }
                if m.turn > 0 { t.SetUINT32(&MF_MT_VIDEO_ROTATION, m.turn).unwrap(); }
            }
            t
        };
        let s = writer.AddStream(&kind(if m.hevc { MFVideoFormat_HEVC } else { MFVideoFormat_H264 }, true)).unwrap();
        // `b`: pictures that are written before those they are built from are shown, as most films have them.
        let mut more = None;
        MFCreateAttributes(&mut more, 2).unwrap();
        let more = more.unwrap();
        if m.b > 0 { more.SetUINT32(&CODECAPI_AVEncMPVDefaultBPictureCount, m.b).unwrap(); more.SetUINT32(&CODECAPI_AVEncMPVGOPSize, m.fps * 2).unwrap(); }
        writer.SetInputMediaType(s, &kind(MFVideoFormat_NV12, false), &more).unwrap();
        writer.BeginWriting().unwrap();
        let long = 10_000_000 / m.fps as i64;
        let (wu, hu) = (w as usize, h as usize);
        let colours = PATCHES.map(|p| yuv(p, m.old, m.full));
        let (dark, light) = if m.full { (0u8, 255u8) } else { (16, 235) };
        for i in 0..m.n {
            let mut px = vec![128u8; wu * hu * 3 / 2];
            for y in 0..hu { for x in 0..wu {
                px[y * wu + x] = if y < hu / 2 { if i >> (x * BITS / wu) & 1 == 1 { light } else { dark } } else { colours[x * 8 / wu][0] };
            } }
            for y in hu / 4..hu / 2 { for x in 0..wu / 2 { let c = colours[x * 16 / wu]; let at = wu * hu + y * wu + x * 2; px[at] = c[1]; px[at + 1] = c[2]; } }
            let b = MFCreateMemoryBuffer(px.len() as u32).unwrap();
            let mut to = std::ptr::null_mut();
            b.Lock(&mut to, None, None).unwrap();
            std::ptr::copy_nonoverlapping(px.as_ptr(), to, px.len());
            b.Unlock().unwrap();
            b.SetCurrentLength(px.len() as u32).unwrap();
            let one = MFCreateSample().unwrap();
            one.AddBuffer(&b).unwrap();
            one.SetSampleTime(i as i64 * long).unwrap();
            one.SetSampleDuration(long).unwrap();
            writer.WriteSample(s, &one).unwrap();
        }
        writer.Finalize().unwrap();
        MFShutdown().unwrap();
    }
}
/// A film for one test, away with it at the end.
pub struct File(pub PathBuf);
impl File {
    pub fn new(name: &str) -> File { File(std::env::temp_dir().join(format!("mac_into_pc-test-{}-{name}", std::process::id()))) }
    pub fn film(name: &str, m: Made) -> File { let f = File::new(name); make(&f.0, m); f }
}
impl Drop for File { fn drop(&mut self) { let _ = std::fs::remove_file(&self.0); } }

fn child(d: &Desktop) -> HWND { unsafe { CreateWindowExW(WS_EX_NOPARENTNOTIFY, w!("STATIC"), None, WS_CHILD, 0, 0, 2560, 1600, Some(HWND(d.0 as _)), None, None, None) }.unwrap() }
/// What the chip draws of a reel now, BGRA.
fn picture(c: &mut Chip, on: &Screen, r: &Reel) -> Vec<u8> {
    c.project(r.plates.now().unwrap(), &r.info, on, 1.0).unwrap();
    c.read(&on.copy(c, 0).unwrap(), 4).unwrap()
}
fn at(p: &[u8], w: u32, x: f64, y: f64, h: u32) -> [u8; 3] { let i = (((y * h as f64) as u32 * w + (x * w as f64) as u32) * 4) as usize; [p[i + 2], p[i + 1], p[i]] }
fn number(p: &[u8], (w, h): (u32, u32)) -> u32 { (0..BITS).map(|b| ((at(p, w, (b as f64 + 0.5) / BITS as f64, 0.25, h)[1] > 128) as u32) << b).sum() }
/// The next picture, waited for.
fn go(r: &mut Reel, c: &Chip, t: f64) -> bool {
    let from = Instant::now();
    loop {
        match r.go(c, t).unwrap() { Seen::New => return true, Seen::Broken(e) => panic!("{e}"), Seen::Same => {} }
        if r.next().is_some_and(|n| n > t) || r.over() { return false; }
        assert!(from.elapsed().as_secs() < 5, "no picture for second {t}");
        std::thread::sleep(Duration::from_micros(200));
    }
}

#[test]
#[ignore]
fn each_picture_of_a_film_comes_at_its_time() {
    let desktop = Desktop::new();
    for (mut c, name, m) in [("30.mp4", Made::default()), ("60.mp4", Made { fps: 60, n: 180, ..Made::default() }), ("b.mp4", Made { b: 2, ..Made::default() }), ("small.mp4", Made { size: (640, 360), n: 40, ..Made::default() }), ("hevc.mp4", Made { hevc: true, ..Made::default() })].map(|(n, m)| (Chip::open().unwrap(), n, m)).into_iter().chain([(Chip::weak().unwrap(), "weak-b.mp4", Made { b: 2, ..Made::default() })]) {
        let f = File::film(name, m);
        let lent = c.adapter().map(|a| Lab::open(&a).unwrap());
        let from = Instant::now();
        let mut r = Reel::open(&f.0, 0.0, true, lent.clone()).unwrap();
        println!("{name}: open after {:.0?}, {:?}", from.elapsed(), r.info);
        let size = chip::size_of_film(&r.info, (1920, 1080), &c);
        let on = Screen::new(&c, child(&desktop), size).unwrap();
        // Two rounds: over the seam it goes on as if nothing had been.
        let (mut wrong, first) = (Vec::new(), r.next().unwrap()); // some films begin a picture late
        for i in 0..m.n * 2 {
            let t = first + (i as f64 + 0.5) / m.fps as f64;
            assert!(go(&mut r, &c, t), "a new one for each time: {i}");
            let n = number(&picture(&mut c, &on, &r), size);
            if n != i % m.n { wrong.push((i, n)); }
        }
        assert!(wrong.is_empty(), "{name}: wanted and seen {wrong:?}");
        r.end();
        // In the middle, also of a later round.
        for t in [m.n as f64 * 0.37, m.n as f64 * 1.8].map(|n| (n.floor() + 0.5) / m.fps as f64 + first) {
            let from = Instant::now();
            let mut r = Reel::open(&f.0, t, true, lent.clone()).unwrap();
            r.go(&c, t).unwrap();
            let (n, want) = (number(&picture(&mut c, &on, &r), size), ((t - first) * m.fps as f64) as u32 % m.n);
            println!("{name}: second {t:.2} is picture {n}, after {:.0?}", from.elapsed());
            assert_eq!(n, want);
            r.end();
        }
    }
}

#[test]
#[ignore]
fn a_film_has_the_colours_that_were_written_into_it() {
    let desktop = Desktop::new();
    for mut c in [Chip::open().unwrap(), Chip::weak().unwrap()] {
        for (name, m) in [
            ("new, television", Made { n: 5, ..Made::default() }), ("new, whole range", Made { n: 5, full: true, ..Made::default() }),
            ("old, television", Made { n: 5, old: true, size: (720, 480), ..Made::default() }), ("ten bits or not, HEVC", Made { n: 5, hevc: true, ..Made::default() }),
        ] {
            let f = File::film("colours.mp4", m);
            let lent = c.adapter().map(|a| Lab::open(&a).unwrap());
            let mut r = Reel::open(&f.0, 0.0, true, lent).unwrap();
            r.go(&c, 0.0).unwrap();
            let on = Screen::new(&c, child(&desktop), m.size).unwrap();
            let p = picture(&mut c, &on, &r);
            let seen: Vec<[u8; 3]> = (0..8).map(|i| at(&p, m.size.0, (i as f64 + 0.5) / 8.0, 0.75, m.size.1)).collect();
            let most = seen.iter().zip(PATCHES).flat_map(|(s, p)| [0, 1, 2].map(|k| s[k].abs_diff(p[k]))).max().unwrap();
            println!("{} {name}: at most {most} away, {seen:?}", c.name);
            assert!(most <= 3);
            r.end();
        }
    }
}

// ---------- on a wall ----------
fn open(d: &Desktop, art: Art, says: Says) -> (Wall, Receiver<Heard>) {
    let (tx, heard) = channel();
    let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(art, 1, false, says), move |h| { let _ = tx.send(h); }).unwrap();
    wait("the first picture", 30.0, || stands(&wall));
    d.put(&wall);
    wait("coming up", 5.0, || alpha(&wall) == 255);
    (wall, heard)
}
fn film(f: &File) -> Art { Art::Film(f.0.clone()) }
const PLAYS: Says = Says { at: None, ..MOVES };
const STANDS: Says = Says { at: None, ..RESTS };
/// Which pictures were shown in so many seconds from now on, and when.
fn shown(seconds: f64) -> Vec<(f64, f64)> {
    lock(&SHOWN).clear();
    let from = Instant::now();
    std::thread::sleep(Duration::from_secs_f64(seconds));
    lock(&SHOWN).iter().map(|(at, when)| (*at, (*when - from).as_secs_f64())).collect()
}

#[test]
#[ignore]
fn a_film_goes_on_and_on_without_a_gap() {
    let desktop = Desktop::new();
    for (name, m, seconds) in [("a short one, 30", Made::default(), 7.0), ("a short one, 60", Made { fps: 60, n: 150, ..Made::default() }, 6.0), ("a long one, over its seam", Made { n: 210, ..Made::default() }, 13.0)] {
        let f = File::film("goes-on.mp4", m);
        let (wall, _heard) = open(&desktop, film(&f), PLAYS);
        std::thread::sleep(Duration::from_millis(1200)); // until it runs at full speed
        let all = shown(seconds);
        let (one, length) = (1.0 / m.fps as f64, m.n as f64 / m.fps as f64);
        let gap = all.windows(2).map(|w| w[1].1 - w[0].1).fold(0.0, f64::max);
        // Over a fade there are pictures of both ends, sixty a second. Elsewhere each comes once, one after the other, when it is due.
        let (mut late, mut left_out, mut rounds) = (0.0f64, 0, 0);
        for w in all.windows(2) {
            let step = w[1].0 - w[0].0;
            if step < -one { rounds += 1; continue; }
            if step > one * 1.5 { left_out += 1; }
            if step > one * 0.5 && w[0].0 % length < length - FADE - 0.1 { late = late.max((w[1].1 - w[0].1 - step).abs()); }
        }
        let five = all.iter().filter(|s| s.1 < 5.0).count();
        println!("{name}: {five} pictures in 5 s, largest gap {:.0} ms, {rounds} times begun anew, {left_out} left out, at most {:.1} ms from their time", gap * 1000.0, late * 1000.0);
        assert!(gap < 0.1 && left_out <= 1 && late < 0.02);
        wall.close();
    }
}

const MEASURED: [(&str, &str, Made); 4] = [
    ("1920 x 1080", "hd.mp4", Made { size: (1920, 1080), fps: 30, n: 240, old: false, full: false, turn: 0, hevc: false, b: 2 }),
    ("3840 x 2160", "uhd.mp4", Made { size: (3840, 2160), fps: 30, n: 240, old: false, full: false, turn: 0, hevc: true, b: 0 }),
    ("1920 x 1080, 40 s", "long.mp4", Made { size: (1920, 1080), fps: 30, n: 1200, old: false, full: false, turn: 0, hevc: false, b: 2 }),
    ("1920 x 1080 at 60", "60.mp4", Made { size: (1920, 1080), fps: 60, n: 480, old: false, full: false, turn: 0, hevc: false, b: 2 }),
];
#[test]
#[ignore]
fn films_for_what_it_takes() {
    let Ok(dir) = std::env::var("WALL_MOVING").map(PathBuf::from) else { return };
    for (_, file, m) in MEASURED { make(&dir.join(file), m); }
}

#[test]
#[ignore]
fn what_a_film_takes_in_memory_and_work() {
    let desktop = Desktop::new();
    // Made in another run (`films_for_what_it_takes`): the encoder leaves hundreds of MB behind.
    let Ok(dir) = std::env::var("WALL_MOVING").map(PathBuf::from) else { return };
    let secs = std::env::var("WALL_SECONDS").map_or(9.0, |s| s.parse().unwrap());
    let films = MEASURED.map(|(name, file, _)| (name, dir.join(file)));
    let before = memory();
    println!("without a wallpaper {before:.1} MB");
    let only = std::env::var("WALL_FILM").unwrap_or_default();
    for (name, f) in films.iter().filter(|f| only.is_empty() || f.1.ends_with(&only)) {
        let (wall, _heard) = open(&desktop, Art::Film(f.clone()), PLAYS);
        for round in 0..3 {
            std::thread::sleep(Duration::from_secs(2));
            let (w, from, mut most) = (work(), Instant::now(), 0.0f64);
            while from.elapsed().as_secs_f64() < secs { most = most.max(memory()); std::thread::sleep(Duration::from_millis(250)); }
            let load = (work() - w) / from.elapsed().as_secs_f64() * 100.0;
            let (n, moving) = (GIVEN.load(SeqCst), memory());
            wall.tell(order(Art::Film(f.clone()), 1, false, STANDS));
            std::thread::sleep(Duration::from_secs(3));
            let (resting, here) = (memory(), wall.second()().unwrap().0);
            wait("giving back", 12.0, || GIVEN.load(SeqCst) > n);
            std::thread::sleep(Duration::from_secs(5));
            let given = memory();
            assert_eq!(wall.second()().unwrap().0, here, "it stands where it stood");
            lock(&SHOWN).clear();
            wall.tell(order(Art::Film(f.clone()), 1, false, PLAYS));
            let back = Instant::now();
            wait("coming back", 10.0, || !lock(&SHOWN).is_empty());
            let (back, first) = (back.elapsed(), lock(&SHOWN)[0].0);
            println!("{name} round {round}, MB more: moving {:.1} (at most {:.1}), resting {:.1}, given back {:.1}; processor {load:.2} % of one core; back after {back:.0?}, from {here:.2} at {first:.2}", moving - before, most - before, resting - before, given - before);
            assert!(first >= here - 0.05 && first < here + 0.2, "it goes on where it was");
        }
        wall.close();
    }
    std::thread::sleep(Duration::from_secs(2));
    println!("all closed: {:.1} MB more", memory() - before);
}

#[test]
#[ignore]
fn what_cannot_be_played_is_left_to_others_and_is_never_black() {
    let desktop = Desktop::new();
    let (tx, heard) = channel();
    let good = File::film("good.mp4", Made { n: 60, ..Made::default() });
    let wall = Wall::open(Rect { x: 0, y: 0, w: 2560, h: 1600 }, order(Art::Scene("silk".into()), 1, false, PLAYS), move |h| { let _ = tx.send(h); }).unwrap();
    wait("the scene", 30.0, || stands(&wall));
    desktop.put(&wall);
    wait("coming up", 5.0, || alpha(&wall) == 255);
    let failed = |v: u64| loop { match heard.recv_timeout(Duration::from_secs(25)) { Ok(Heard::Failed(n)) => { assert_eq!(n, v); break } Ok(_) => {} Err(e) => panic!("{v}: {e}") } };
    // No film at all, one that breaks off in the middle, and one that is not there.
    let (junk, half, gone) = (File::new("junk.mp4"), File::new("half.mp4"), File::new("gone.mp4"));
    std::fs::write(&junk.0, vec![7u8; 100_000]).unwrap();
    let all = std::fs::read(&good.0).unwrap();
    std::fs::write(&half.0, &all[..all.len() / 2]).unwrap();
    for (v, f) in [(2, &junk), (3, &half), (4, &gone)] {
        wall.tell(order(film(f), v, false, PLAYS));
        failed(v);
        assert!(has_child(&wall) && stands(&wall), "what was there before stays");
    }
    // Deleted while it plays: we do not hold it, and it runs on.
    wall.tell(order(film(&good), 5, false, PLAYS));
    wait("the film", 10.0, || wall.second()().is_some_and(|m| m.0 > 0.3 && m.1 == 0.0));
    std::fs::remove_file(&good.0).expect("the user may delete it");
    std::thread::sleep(Duration::from_secs(3));
    assert!(shown(1.0).len() > 20, "it runs on");
    // Another film in its place, and then rubbish: opened anew it plays the new one, and gives up on the other.
    make(&good.0, Made { n: 60, fps: 30, size: (640, 360), ..Made::default() });
    wall.tell(order(film(&good), 6, false, PLAYS));
    wait("the new one", 10.0, || { lock(&SHOWN).clear(); std::thread::sleep(Duration::from_millis(500)); lock(&SHOWN).len() > 10 });
    { use std::io::Write; let mut w = std::fs::OpenOptions::new().write(true).open(&good.0).expect("another program may write it"); w.write_all(&vec![0u8; std::fs::metadata(&good.0).unwrap().len() as usize]).unwrap(); }
    failed(6);
    assert!(has_child(&wall) && stands(&wall));
    // And from there back to something good.
    wall.tell(order(Art::Scene("silk".into()), 7, false, PLAYS));
    wait("the scene again", 10.0, || wall.second()().is_some_and(|m| m.1 != 0.0));
    wall.close();
}

// ---------- pictures that move ----------
/// Files of pics.py (Pillow) in WALL_MOVING: <name>-<i>.png is what Pillow makes of picture i, over black.
#[test]
#[ignore]
fn pictures_that_move_look_as_pillow_draws_them() {
    let Ok(dir) = std::env::var("WALL_MOVING").map(PathBuf::from) else { return };
    let desktop = Desktop::new();
    let mut c = Chip::open().unwrap();
    let on = Screen::new(&c, child(&desktop), (320, 200)).unwrap();
    // 10 ms is taken for 100, as the browsers do it.
    let times = [0.04, 0.08, 0.12, 0.2, 0.04, 0.1, 0.1, 0.06];
    let one: f64 = times.iter().sum();
    for name in ["gif0.gif", "gif1.gif", "gif2.gif", "gif3.gif", "w.webp", "a.png"] {
        let path = dir.join(name);
        assert!(reel::moves(&path), "{name}");
        let (mut r, mut at, mut most) = (Reel::open(&path, 0.0, false, None).unwrap(), 0.0, 0);
        for i in 0..20 {
            assert!(go(&mut r, &c, at + 0.001) && (r.at - at).abs() < 1e-6, "{name}: picture {i} at {at}, not {}", r.at);
            let want = sheet::to_bgra(&image::open(dir.join(format!("{}-{}.png", name.split('.').next().unwrap(), i % 8))).unwrap().into_rgb8());
            most = most.max(picture(&mut c, &on, &r).iter().zip(&want).map(|(a, b)| a.abs_diff(*b)).max().unwrap());
            at += times[i % 8];
        }
        r.end();
        // Somewhere in the fifth round.
        let mut r = Reel::open(&path, one * 4.0 + 0.3, false, None).unwrap();
        r.go(&c, one * 4.0 + 0.3).unwrap();
        println!("{name}: 20 pictures at their time, at most {most} from Pillow's; second {:.2} begins with that of {:.2}", one * 4.0 + 0.3, r.at);
        assert!(most <= 2 && (r.at - one * 4.0 - 0.24).abs() < 1e-6);
    }
    let mut r = Reel::open(&dir.join("once.gif"), 0.0, false, None).unwrap();
    for i in 0..8 { assert!(go(&mut r, &c, i as f64 * 0.1 + 0.05)); }
    assert!(!go(&mut r, &c, 5.0) && r.over(), "it says nothing of a second time");
    for name in ["still.gif", "still.webp", "facts.json", "gone.gif"] { assert!(!reel::moves(&dir.join(name)), "{name}"); }
}

#[test]
#[ignore]
fn a_long_gif_takes_little_memory() {
    let Ok(dir) = std::env::var("WALL_MOVING").map(PathBuf::from) else { return };
    let desktop = Desktop::new();
    let first = open(&desktop, Art::Picture(dir.join("gif0.gif")), PLAYS).0; // what the driver takes once
    first.close();
    std::thread::sleep(Duration::from_secs(2));
    let before = memory();
    let (wall, _heard) = open(&desktop, Art::Picture(dir.join("long.gif")), PLAYS);
    std::thread::sleep(Duration::from_secs(2));
    let (w, all) = (work(), shown(6.0));
    let load = (work() - w) / 6.0 * 100.0;
    let (moving, n) = (memory(), GIVEN.load(SeqCst));
    let gap = all.windows(2).map(|w| w[1].1 - w[0].1).fold(0.0, f64::max);
    wall.tell(order(Art::Picture(dir.join("long.gif")), 1, false, STANDS));
    wait("giving back", 14.0, || GIVEN.load(SeqCst) > n);
    std::thread::sleep(Duration::from_secs(3));
    println!("500 pictures of 800 x 600, 25 a second: {} in 6 s, largest gap {:.0} ms, {:.1} MB more, given back {:.1}, {load:.1} % of one core{}", all.len(), gap * 1000.0, moving - before, memory() - before, if cfg!(debug_assertions) { " (a debug build)" } else { "" });
    assert!(wall.second()().is_none(), "a picture has no second");
    assert!(moving - before < 25.0);
    assert!(cfg!(debug_assertions) || all.len() >= 145); // a debug build has just enough time for one picture, when nobody else works
    wall.close();
}

/// Films that the browser has made of coloured fields, beside its own page: also where it takes a film for another kind than it is.
#[test]
#[ignore]
fn a_film_has_the_colours_of_the_page() {
    let Ok(dir) = std::env::var("WALL_MOVING").map(PathBuf::from) else { return };
    let desktop = Desktop::new();
    let mut c = Chip::open().unwrap();
    for name in ["vp9-720", "vp8-720", "vp9-360", "vp8-360"] {
        let lent = c.adapter().map(|a| Lab::open(&a).unwrap());
        let mut r = match Reel::open(&dir.join(format!("{name}.webm")), 0.0, true, lent) { Ok(r) => r, Err(e) => { println!("{name}: {e}"); continue } };
        r.go(&c, 0.0).unwrap();
        let on = Screen::new(&c, child(&desktop), (640, 360)).unwrap();
        let p = picture(&mut c, &on, &r);
        let page = image::open(dir.join(format!("{name}-page.png"))).unwrap().into_rgb8();
        let mut most = 0;
        let seen: Vec<_> = (0..8).map(|i| {
            let x = (i as f64 + 0.5) / 8.0;
            let (ours, theirs) = (at(&p, 640, x, 0.5, 360), page.get_pixel((x * page.width() as f64) as u32, page.height() / 2).0);
            for k in 0..3 { most = most.max(ours[k].abs_diff(theirs[k])); }
            (ours, theirs)
        }).collect();
        println!("{name}: at most {most} from the page: {seen:?}");
        assert!(most <= 4, "the headless browser counts with whole numbers, and is up to 4 off in blue by itself");
        r.end();
    }
}

#[test]
#[ignore]
fn where_the_memory_of_a_film_goes() {
    let Ok(dir) = std::env::var("WALL_MOVING").map(PathBuf::from) else { return };
    let say = |what: &str| { std::thread::sleep(Duration::from_millis(1500)); let first = memory(); sheet::trim(); std::thread::sleep(Duration::from_millis(500)); print!("{first:.1}, "); let (b, all) = blocks(1); println!("{what}: private {:.1} MB, promised {all:.1}; {} pieces with {:.1} in use: {:?}", memory(), b.len(), b.iter().map(|b| b.0).sum::<f64>(), b.iter().filter(|b| b.0 >= 0.5).map(|b| b.0).collect::<Vec<_>>()); };
    say("nothing");
    let mut c = Chip::open().unwrap();
    say("a chip");
    let lent = c.adapter().map(|a| Lab::open(&a).unwrap());
    say("lent");
    let run = |r: &mut Reel, c: &Chip, from: f64| for i in 0..60 { go(r, c, from + i as f64 / 30.0); std::thread::sleep(Duration::from_millis(16)); };
    let mut a = Reel::open(&dir.join(std::env::var("WALL_FILM").unwrap_or("hd.mp4".into())), 0.0, true, lent.clone()).unwrap();
    run(&mut a, &c, 0.0);
    say("one film");
    let mut b = Reel::open(&dir.join(std::env::var("WALL_FILM").unwrap_or("hd.mp4".into())), 0.0, true, lent.clone()).unwrap();
    run(&mut b, &c, 0.0);
    say("two");
    lent.as_ref().unwrap().tidy();
    say("two, tidied");
    run(&mut b, &c, 2.0);
    say("two, and on");
    a.end();
    say("one again");
    b.end();
    say("none");
    drop(lent);
    c.no_film();
    say("taken back");
    c.settle();
    sheet::trim();
    say("settled");
    c.settle();
    say("settled twice");
    let desktop = Desktop::new();
    let mut on = Screen::new(&c, child(&desktop), (1920, 1080)).unwrap();
    let l = c.hand_over(&vec![9; 1920 * 1080 * 4], 1920, 1080).unwrap();
    for _ in 0..5 { c.lay(&l, &on).unwrap(); on.show(&c).unwrap(); std::thread::sleep(Duration::from_millis(20)); }
    drop(l);
    c.settle();
    say("a screen, and settled");
    on.resize(&c, (1900, 1000)).unwrap();
    drop(on);
    drop(c);
    sheet::trim();
    say("no chip");
}

/// Films of a phone say how they have to be turned. Windows' own small picture of the film is turned right.
#[test]
#[ignore]
fn a_film_of_a_phone_stands_upright() {
    let desktop = Desktop::new();
    let mut c = Chip::open().unwrap();
    for turn in [90, 180, 270] {
        let f = File::film(&format!("turned-{turn}.mp4"), Made { size: (640, 360), n: 60, turn, ..Made::default() });
        let mut r = Reel::open(&f.0, 0.0, true, c.adapter().map(|a| Lab::open(&a).unwrap())).unwrap();
        r.go(&c, 0.0).unwrap();
        let small = image::load_from_memory(&vt_files::picture_png(f.0.to_str().unwrap(), 640, true).unwrap()).unwrap().into_rgb8();
        assert_eq!(r.info.size, if turn == 180 { (640.0, 360.0) } else { (360.0, 640.0) });
        let (w, h) = (r.info.size.0 as u32, r.info.size.1 as u32);
        let on = Screen::new(&c, child(&desktop), (w, h)).unwrap();
        let p = picture(&mut c, &on, &r);
        // Only the fields of colour: the number above them changes, and the small picture is from somewhere in the film.
        let mut far = 0u32;
        for i in 0..8 {
            let (u, v) = ((i as f64 + 0.5) / 8.0, 0.75);
            let (x, y) = match turn { 90 => (1.0 - v, u), 180 => (1.0 - u, 1.0 - v), _ => (v, 1.0 - u) };
            let (ours, theirs) = (at(&p, w, x, y, h), small.get_pixel((x * small.width() as f64) as u32, (y * small.height() as f64) as u32).0);
            far = far.max((0..3).map(|k| ours[k].abs_diff(theirs[k]) as u32).max().unwrap());
        }
        println!("{turn}: {:?}, small picture {:?}, at most {far} apart", r.info.size, small.dimensions());
        assert!(far < 30);
        r.end();
    }
}
