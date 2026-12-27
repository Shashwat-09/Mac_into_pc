use super::*;
use image::Rgba;
use std::sync::atomic::AtomicBool;
use IconStyle::{Clear, Dark, Default as Normal, Tinted};

struct Temp(PathBuf);
impl Drop for Temp { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
fn temp(name: &str) -> Temp {
    let d = std::env::temp_dir().join(format!("mac_into_pc-files-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&d);
    fs::create_dir_all(&d).unwrap();
    Temp(d)
}
/// A PC with known apps. Its network is every path that begins with `far`.
#[derive(Default)]
struct Fake { far: Vec<PathBuf>, asked: Mutex<Vec<String>>, openers: AtomicU32, real: bool, full: bool, me: Option<PathBuf>, /** Programs called "slow" do not answer. */ hang: AtomicBool }
impl Pc for Fake {
    /// By letters: for `Path` the share "\\\\sleepy\\docs" does not begin with "\\\\sleepy\\".
    fn far(&self, p: &Path) -> bool { self.far.iter().any(|f| text(p).starts_with(&text(f))) }
    fn drive(&self, p: &Path) -> Drive { if self.far(p) { Drive::Network } else if p.starts_with("E:\\") { Drive::Removable } else { Drive::Inside } }
    fn opener(&self, e: &str) -> Option<String> {
        self.openers.fetch_add(1, Relaxed);
        if self.real { return vt_files::picture::opener(e); }
        Some(match e { "docx" => "C:\\x\\word.exe", "txt" => "C:\\x\\edit.exe", "zip" => "C:\\Windows\\explorer.exe", "gone" => "C:\\x\\broken.exe", _ => return None }.into())
    }
    fn shut(&self, t: &str) -> bool { if self.real { vt_files::picture::shut(t) } else { fs::metadata(t).is_ok_and(|m| in_cloud(&m)) } }
    fn app(&self, _: &str) -> App { App { name: None, listed: true } }
    fn chosen(&self, _: &str) -> Option<PathBuf> { None }
    fn none(&self, folder: bool) -> Option<Bytes> { if self.real { vt_files::picture_png(if folder { "\\\\mac_into_pc\\none\\folder" } else { "\\\\mac_into_pc\\none\\file.mac_into_pc-none" }, 256, false).map(Arc::new) } else { empty(folder) } } // round 2
    fn bin_full(&self) -> bool { self.full } // round 1
    fn home(&self) -> Option<PathBuf> { self.me.clone() } // round 1
    fn windows(&self, t: &str, size: u32) -> Option<Bytes> {
        lock(&self.asked).push(t.into());
        while t.contains("slow") && self.hang.load(Relaxed) { std::thread::sleep(Duration::from_millis(5)); }
        if self.real { return vt_files::picture_png(t, size, false).map(Arc::new); }
        if t.contains("no icon") { return empty(Path::new(t).is_dir()); }
        let red = if t.contains("word") { 20 } else { 200 };
        if t.contains("broken") { None } else { png(&RgbaImage::from_fn(256, 256, |x, y| if x.abs_diff(128).max(y.abs_diff(128)) < 100 { Rgba([red, 90, 200, 255]) } else { Rgba([0; 4]) })).map(Arc::new) }
    }
}
/// What Windows shows for a folder and for a file without an icon.
fn empty(folder: bool) -> Option<Bytes> {
    png(&RgbaImage::from_fn(256, 256, |x, y| if (if folder { 20..236 } else { 60..196 }).contains(&x) && (30..226).contains(&y) { Rgba(if folder { [250, 200, 70, 255] } else { [250, 250, 250, 255] }) } else { Rgba([0; 4]) })).map(Arc::new)
}
fn store(t: &Temp) -> &'static Store { Box::leak(Box::new(Store::new(&t.0))) }
fn want(style: IconStyle) -> Arc<Want> { Arc::new(Want::new(style, "#3478f6".into(), true, None)) }
fn image_of(a: &Answer) -> RgbaImage { image::load_from_memory(&a.data).unwrap().into_rgba8() }
/// On a busy PC a picture may be late, and another stands in for it: that one is not to be kept. As the page does, it is asked for again.
fn kept<P: Pc>(want: &Arc<Want>, s: &'static Store, pc: &Arc<P>, target: &str, size: u32) -> Answer { tried(want, s, pc, target, size).0 }
/// And how many stood in for it before.
fn tried<P: Pc>(want: &Arc<Want>, s: &'static Store, pc: &Arc<P>, target: &str, size: u32) -> (Answer, u32) {
    (0..200).map(|i| { if i > 0 { std::thread::sleep(Duration::from_millis(50)); } (show(want, s, pc, target, size, None).unwrap(), i) }).find(|a| a.0.keep).expect("the picture itself comes")
}
fn text(p: &Path) -> String { p.to_string_lossy().into_owned() }
fn offline(p: &Path) {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_OFFLINE}};
    unsafe { SetFileAttributesW(&HSTRING::from(p), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
}
/// A real shortcut, and only the shortcut: what it leads to need not be there.
fn shortcut(at: &Path, to: &Path) {
    use windows::{core::{Interface, HSTRING}, Win32::{System::Com::*, UI::Shell::{IShellLinkW, ShellLink}}};
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        l.SetPath(&HSTRING::from(to)).unwrap();
        l.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(at), true).unwrap();
    }
}

#[test]
fn a_type_is_drawn_once_however_many_files_there_are() {
    let t = temp("many");
    let (s, pc) = (store(&t), Arc::new(Fake::default()));
    let dir = t.0.join("files");
    fs::create_dir_all(&dir).unwrap();
    let names: Vec<String> = (0..5000).map(|i| text(&dir.join(format!("file {i}.{}", ["docx", "txt", "zip", "mp3", "TTF", "strange"][i % 6])))).collect();
    for n in &names { fs::write(n, "").unwrap(); }
    let late = std::sync::atomic::AtomicU32::new(0); // each that stood in may have been one drawing more: a sheet without the icon of its app
    for (round, (style, size)) in [(Normal, 16), (Normal, 128), (Dark, 128), (Tinted, 32)].into_iter().enumerate() {
        let w = want(style);
        // As the page asks: several at once.
        std::thread::scope(|scope| for part in names.chunks(1000) { let (w, pc, late) = (&w, &pc, &late); scope.spawn(move || for n in part { late.fetch_add(tried(w, s, pc, n, size).1, Relaxed); }); });
        let (drawn, once) = (s.drawn.load(Relaxed), 6 * (round as u32 + 1));
        assert!((once..=once + late.load(Relaxed).min(once)).contains(&drawn), "{style:?} {size}: {drawn}, {late:?} late");
    }
    // 64 and larger come from one drawing.
    let drawn = s.drawn.load(Relaxed);
    for n in &names[..6] { kept(&want(Normal), s, &pc, n, 64); kept(&want(Normal), s, &pc, n, 256); }
    assert_eq!(s.drawn.load(Relaxed), drawn);
    assert!(pc.openers.load(Relaxed) < 200, "{}", pc.openers.load(Relaxed));
    assert!(lock(&pc.asked).iter().all(|a| a.starts_with("C:\\x\\")), "no file was asked for its icon");
}

#[test]
fn nothing_far_or_in_the_cloud_is_opened() {
    let t = temp("shut");
    let share = t.0.join("share");
    fs::create_dir_all(share.join("Reports")).unwrap();
    let (s, w) = (store(&t), want(Normal));
    let pc = Arc::new(Fake { far: vec![share.clone(), "\\\\sleepy\\".into(), "Z:\\".into()], ..Fake::default() });
    let (near, cloud) = (t.0.join("near.exe"), t.0.join("cloud.exe"));
    for f in [&near, &cloud, &share.join("far.exe"), &share.join("a.docx"), &t.0.join("cloud.docx")] { fs::write(f, "x").unwrap(); }
    let (to_far, to_cloud, to_near) = (t.0.join("far.lnk"), t.0.join("to cloud.lnk"), t.0.join("near.lnk"));
    shortcut(&to_far, &share.join("far.exe"));
    shortcut(&to_cloud, &cloud);
    shortcut(&to_near, &near);
    offline(&cloud);
    offline(&t.0.join("cloud.docx"));
    let get = |p: &str, hint| show(&w, s, &pc, p, 64, hint).unwrap();
    // Whoever opens one of these now gets an error, so an answer proves that nobody did.
    use std::os::windows::fs::OpenOptionsExt;
    let _held: Vec<fs::File> = [&cloud, &share.join("far.exe"), &share.join("a.docx"), &t.0.join("cloud.docx")].iter().map(|f| fs::OpenOptions::new().read(true).share_mode(0).open(f).unwrap()).collect();
    let started = Instant::now();
    let plain = get("\\\\sleepy\\tools\\setup.exe", None);
    for p in [text(&cloud), text(&share.join("far.exe")), text(&to_far), text(&to_cloud)] {
        let a = get(&p, None);
        assert!(!a.keep && a.data == plain.data, "{p}");
    }
    // A slow test build may need longer for the icon of the app than one waits for it: then it comes a moment later.
    let settled = |p: &str| (0..20).map(|_| get(p, None)).find(|a| a.keep || { std::thread::sleep(Duration::from_millis(500)); false }).expect("the app of the type");
    assert!(pc.far(Path::new("\\\\sleepy\\docs\\never there.docx")) && !pc.far(&near));
    let sheet = settled("\\\\sleepy\\docs\\never there.docx");
    for p in [text(&share.join("a.docx")), text(&t.0.join("cloud.docx")), "Z:\\b.docx".into()] { assert!(get(&p, None).data == sheet.data, "{p}"); }
    let folder = get("\\\\sleepy\\docs\\Plans", Some("1"));
    assert!(get(&text(&share.join("Reports")), None).data == folder.data && get("Z:\\v1.2", Some("1")).data == folder.data);
    assert!(get("Z:\\", None).data == get("\\\\sleepy\\docs", None).data && get("Z:\\", None).data != get("C:\\", None).data);
    assert!(started.elapsed() < Duration::from_secs(20), "{:?}", started.elapsed());
    assert_eq!(*lock(&pc.asked), ["C:\\x\\word.exe"], "Windows was asked for the app of the ending and for nothing else");
    get(&text(&to_near), None);
    assert!(lock(&pc.asked).iter().any(|a| a.ends_with("near.lnk")), "a program that is here shows its own icon");
}

#[test]
fn everything_is_sorted_by_what_it_is() {
    let t = temp("sort");
    let pc = Fake::default();
    let at = |n: &str| text(&t.0.join(n));
    for d in ["v1.2", "Downloads", "own"] { fs::create_dir_all(t.0.join(d)).unwrap(); }
    for f in ["a.DOCX", "README", ".gitignore", "log.7", "run.bat", "a.exe", "b.txt"] { fs::write(t.0.join(f), "x").unwrap(); }
    fs::write(t.0.join("own/desktop.ini"), "[.ShellClassInfo]\r\nIconResource=C:\\Windows\\System32\\shell32.dll,4\r\n").unwrap();
    use windows::{core::HSTRING, Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY}};
    unsafe { SetFileAttributesW(&HSTRING::from(at("own")), FILE_ATTRIBUTE_READONLY) }.unwrap();
    shortcut(&t.0.join("to text.lnk"), &t.0.join("b.txt"));
    shortcut(&t.0.join("to folder.lnk"), &t.0.join("Downloads"));
    let paper = |e: &str| Sort::Paper(e.into());
    for (target, is) in [
        (at("a.DOCX"), paper("docx")), (at("README"), paper("")), (at(".gitignore"), paper("")), (at("log.7"), paper("")), (at("run.bat"), paper("bat")), (at("gone.pdf"), paper("pdf")),
        (at("a.exe"), Sort::App), ("shell:AppsFolder\\Some.App!App".into(), Sort::App), ("no path".into(), Sort::App),
        (at("v1.2"), Sort::Folder("", "v1.2".into())), (at("Downloads"), Sort::Folder("downloads", "Downloads".into())), ("shell:Downloads".into(), Sort::Folder("downloads", "downloads".into())),
        (at("own"), Sort::Own("", "own".into(), at("own"))),
        (at("to text.lnk"), paper("txt")), (at("to folder.lnk"), Sort::Folder("downloads", "Downloads".into())),
        ("C:\\".into(), Sort::Drive(Drive::Inside)), ("E:/".into(), Sort::Drive(Drive::Removable)), ("mac_into_pc:drive:network".into(), Sort::Drive(Drive::Network)),
        ("shell:RecycleBinFolder".into(), Sort::Bin(None)), ("mac_into_pc:bin:full".into(), Sort::Bin(Some(true))), // round 1
        ("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}".into(), Sort::Drive(Drive::Computer)), ("shell:PrintersFolder".into(), Sort::Place), // round 1
    ] {
        assert_eq!(sort(&target, None, &pc), is, "{target}");
    }
    assert_eq!(sort(&at("v1.2"), Some("music"), &pc), Sort::Folder("music", "v1.2".into()), "the page knows its mark");
    unsafe { SetFileAttributesW(&HSTRING::from(at("own")), FILE_ATTRIBUTE_NORMAL) }.unwrap();
    // A shortcut to the network says so; damaged ones are no reason to stop.
    let mut b = vec![0u8; 0x4C + 0x20];
    (b[0], b[0x14], b[0x4C + 8]) = (0x4C, 2, 2);
    assert!(leads_far(&b) && !leads_far(&b[..0x4C]) && !leads_far(b""));
    b[0x4C + 8] = 1;
    assert!(!leads_far(&b));
}

#[test]
fn a_sheet_is_sharp_and_follows_the_style() {
    let t = temp("sheet");
    let (s, pc) = (store(&t), Arc::new(Fake::default()));
    let at = |n: &str| text(&t.0.join(n));
    let get = |style, name: &str, size| kept(&want(style), s, &pc, &at(name), size);
    // Every edge between two pixels: full inside (making it smaller costs up to a tenth), only shadow outside.
    for (size, l, top) in [(16, 3, 1), (20, 4, 1), (24, 5, 2), (32, 6, 2), (48, 9, 3), (64, 12, 4)] {
        let i = image_of(&get(Normal, "a.strange", size));
        let a = |x: u32, y: u32| i.get_pixel(x, y).0[3];
        assert_eq!(i.width(), size);
        assert!(a(l, size / 2) > 225 && a(l - 1, size / 2) < 90 && a(size - 1 - l, size / 2) > 225 && a(size - l, size / 2) < 90, "{size}: {} {}", a(l, size / 2), a(l - 1, size / 2));
        assert!(a(size / 2 - 2, top) > 225 && a(size / 2 - 2, top - 1) < 90 && a(size - 1 - l, top) < 90, "{size}: the corner is folded: {} {} {}", a(size / 2 - 2, top), a(size / 2 - 2, top - 1), a(size - 1 - l, top));
    }
    let all: Vec<Bytes> = [Normal, Dark, Clear, Tinted].iter().map(|s| get(*s, "a.docx", 128).data).collect();
    for i in 0..4 { for j in 0..i { assert!(all[i] != all[j]); } }
    let middle = |style| image_of(&get(style, "a.strange", 128)).get_pixel(64, 64).0;
    assert!(middle(Normal)[0] > 225 && middle(Dark)[0] < 90 && middle(Clear)[3] < 200 && middle(Tinted)[2] > middle(Tinted)[0] + 20);
    // The app in the middle, our sign for a part of Windows, no words below 48.
    let word = image_of(&get(Normal, "a.docx", 128)).get_pixel(64, 63).0;
    assert!(word[0].abs_diff(20) < 12 && word[2].abs_diff(200) < 12, "{word:?}");
    assert!(get(Normal, "a.docx", 128).data != get(Normal, "a.txt", 128).data && get(Normal, "a.zip", 128).data != get(Normal, "a.strange", 128).data);
    let words = |size: u32| { let i = image_of(&get(Normal, "a.docx", size)); (0..size).any(|x| { let p = i.get_pixel(x, size * 204 / 256).0; p[3] > 250 && p[0] < 190 && x > size / 4 && x < size * 3 / 4 }) };
    assert!(words(128) && words(48) && !words(40));
    assert!(!show(&want(Normal), s, &pc, &at("a.gone"), 64, None).unwrap().keep, "its app did not answer: asked again soon");
    for (n, e) in [("a.tar.gz", "gz"), ("a.b c", ""), ("a.0123456789abcdef", ""), ("a.2024", ""), ("a.mp3", "mp3")] { assert_eq!(ending(Path::new(n)), e, "{n}"); }
}

#[test]
fn two_hundred_kept_icons_come_fast() {
    let t = temp("fast");
    let (s, pc, w) = (store(&t), Arc::new(Fake::default()), want(Normal));
    let names: Vec<String> = (0..200).map(|i| text(&t.0.join(format!("{i}.{}", ["docx", "txt", "zip", "mp3", "exe"][i % 5])))).collect();
    for n in &names { fs::write(n, "x").unwrap(); }
    let all = || { let start = Instant::now(); for n in &names { show(&w, s, &pc, n, 64, None).unwrap(); } start.elapsed() };
    let (first, again) = (all(), all());
    println!("200 icons: first {first:?}, kept {again:?}");
    if !cfg!(debug_assertions) { assert!(again < Duration::from_millis(100), "{again:?}"); }
}

/// A pack whose pictures are all of one colour, as the middle of a real bin or folder is.
fn flat_pack(t: &Temp) -> PathBuf {
    let dir = t.0.join("Flat/icons");
    fs::create_dir_all(&dir).unwrap();
    for (n, c) in [("explorer", [9, 9, 9]), ("Trash_Empty", [200, 210, 220]), ("Trash_Full", [90, 100, 110]), ("folder", [100, 180, 240]), ("folder-download", [20, 200, 90]), ("folder-user", [200, 90, 200])] {
        RgbaImage::from_fn(256, 256, |x, y| if (10..246).contains(&x) && (33..223).contains(&y) { Rgba([c[0], c[1], c[2], 255]) } else { Rgba([0; 4]) }).save(dir.join(format!("{n}.png"))).unwrap();
    }
    t.0.join("Flat")
}
fn with(style: IconStyle, pack: Option<&Path>) -> Arc<Want> { Arc::new(Want::new(style, "#3478f6".into(), true, pack.map(Path::to_path_buf))) }
fn near(a: [u8; 4], b: [u8; 3]) -> bool { (0..3).all(|i| a[i].abs_diff(b[i]) <= 4) }

#[test]
fn the_bin_is_that_of_the_pack_or_ours() {
    let t = temp("bin");
    let (s, pack) = (store(&t), flat_pack(&t));
    const BIN: &str = "shell:RecycleBinFolder";
    for (full, colour) in [(false, [200, 210, 220]), (true, [90, 100, 110])] {
        let pc = Arc::new(Fake { full, ..Fake::default() });
        let a = kept(&with(Normal, Some(&pack)), s, &pc, BIN, 128);
        assert!(near(image_of(&a).get_pixel(64, 64).0, colour), "full {full}: {:?}", image_of(&a).get_pixel(64, 64));
        assert!(kept(&with(Normal, Some(&pack)), s, &pc, "::{645FF040-5081-101B-9F08-00AA002F954E}", 128).data == a.data);
        for style in [Normal, Dark, Clear, Tinted] { for pack in [None, Some(pack.as_path())] { kept(&with(style, pack), s, &pc, BIN, 64); } }
        assert!(lock(&pc.asked).is_empty(), "Windows is not asked for its own");
    }
    let pc = Arc::new(Fake::default());
    let own = |target: &str| kept(&with(Normal, None), s, &pc, target, 128);
    assert!(own("mac_into_pc:bin:full").data != own("mac_into_pc:bin:empty").data && own(BIN).data == own("mac_into_pc:bin:empty").data);
    // A pail: glass from side to side, the same at the left and at the right.
    let i = image_of(&own("mac_into_pc:bin:empty"));
    for (x, y) in [(30, 50), (40, 60), (45, 90), (64, 70)] { let (a, b) = (i.get_pixel(x, y).0[3], i.get_pixel(127 - x, y).0[3]); assert!(a > 120 && a.abs_diff(b) < 24, "{x} {y}: {a} {b}"); }
    assert!(i.get_pixel(8, 90).0[3] < 20 && i.get_pixel(119, 90).0[3] < 20);
    assert!(own(BIN).passing && !own("mac_into_pc:bin:empty").passing, "whoever does not say whether it is full gets the answer of this moment"); // round 1
}

#[test]
fn every_command_of_our_drawings_is_known() {
    let end = |d: &str| *path(d)[0].last().unwrap();
    for (d, x, y) in [("M1 2l3 4", 4.0, 6.0), ("M1 2H9V8", 9.0, 8.0), ("M0 0c0 5 19 9 42 9s42-4 42-9", 84.0, 0.0), ("M54 89h22a8.500 8.500 0 0 0 1-17", 77.0, 72.0), ("M5 5h3v3z", 5.0, 5.0)] {
        let e = end(d);
        assert!((e[0] - x).abs() < 0.1 && (e[1] - y).abs() < 0.1, "{d}: {e:?}");
    }
    // The lowest point of a smooth pair is in its middle.
    assert!(path("M0 0c0 5 19 9 42 9s42-4 42-9")[0].iter().all(|p| p[1] <= 9.01 && p[1] >= -0.01));
    let used = include_str!("../files.rs").split(" d=\"").skip(1).filter_map(|s| s.split('"').next()).filter(|d| !d.contains('{')).flat_map(str::chars).filter(char::is_ascii_alphabetic);
    for c in used { assert!("mlhvcsaz".contains(c.to_ascii_lowercase()), "{c}"); }
}

/// A shortcut to a share as Windows writes it, without asking for the share.
fn net_link(share: &str, rest: &str, attributes: u32) -> Vec<u8> {
    let mut b = vec![0u8; 0x4C];
    b[0] = 0x4C;
    b[0x14] = 2;
    b[0x18..0x1C].copy_from_slice(&attributes.to_le_bytes());
    let net = [&[0u32, 2, 0x14, 0, 0].map(u32::to_le_bytes).concat()[..], share.as_bytes(), b"\0"].concat();
    let end = 0x1C + net.len() as u32;
    b.extend([end + rest.len() as u32 + 1, 0x1C, 2, 0, 0, 0x1C, end].map(u32::to_le_bytes).concat());
    b.extend(net);
    b.extend(rest.as_bytes());
    b.push(0);
    b
}

#[test]
fn a_shortcut_to_the_network_says_itself_what_it_leads_to() {
    let t = temp("netlink");
    let pc = Arc::new(Fake { far: vec!["\\\\".into()], ..Fake::default() });
    let (s, w) = (store(&t), want(Normal));
    let put = |name: &str, bytes: Vec<u8>| { let p = t.0.join(name); fs::write(&p, bytes).unwrap(); text(&p) };
    const PC: &str = "\\\\mac_into_pc-no-such-pc\\docs";
    let started = Instant::now();
    for (link, is) in [
        (put("a.lnk", net_link(PC, "Plans\\v1.2", 0x10)), Sort::Folder("", "v1.2".into())),
        (put("b.lnk", net_link(PC, "Music", 0)), Sort::Folder("music", "Music".into())),
        (put("c.lnk", net_link(PC, "Plans\\Letter.docx", 0x20)), Sort::Paper("docx".into())),
        (put("d.lnk", net_link(PC, "", 0x10)), Sort::Drive(Drive::Network)),
    ] { assert_eq!(sort(&link, None, &*pc), is, "{link}"); }
    assert!(matches!(sort(&put("e.lnk", net_link(PC, "tools\\setup.exe", 0x20)), None, &*pc), Sort::Shut(_)));
    // One that Windows wrote for a share that is not there.
    let made = Instant::now();
    shortcut(&t.0.join("f.lnk"), Path::new("\\\\mac_into_pc-no-such-pc\\docs\\Budget.xlsx"));
    let made = made.elapsed(); // Windows looks for the share while it writes the shortcut: that is not ours
    let read = Instant::now();
    assert_eq!(sort(&text(&t.0.join("f.lnk")), None, &*pc), Sort::Paper("xlsx".into()));
    println!("written by Windows in {made:?}, read in {:?}", read.elapsed());
    assert!(started.elapsed() - made < Duration::from_secs(2), "nobody waited for the network: {:?} without {made:?}", started.elapsed());
    let folder = show(&w, s, &pc, "\\\\x\\y\\z", 64, Some("1")).unwrap();
    assert!(show(&w, s, &pc, &text(&t.0.join("a.lnk")), 64, None).unwrap().data == folder.data);
    let whole = net_link(PC, "Plans", 0x10);
    for cut in 0..whole.len() { fs::write(t.0.join("cut.lnk"), &whole[..cut]).unwrap(); let _ = sort(&text(&t.0.join("cut.lnk")), None, &*pc); }
}

#[test]
fn a_shortcut_to_a_folder_that_is_gone_is_a_folder() {
    let t = temp("gone");
    let pc = Fake::default();
    for d in ["Work", "v1.2"] { fs::create_dir_all(t.0.join(d)).unwrap(); shortcut(&t.0.join(format!("{d}.lnk")), &t.0.join(d)); fs::remove_dir(t.0.join(d)).unwrap(); }
    fs::write(t.0.join("a.docx"), "x").unwrap();
    shortcut(&t.0.join("a.lnk"), &t.0.join("a.docx"));
    fs::remove_file(t.0.join("a.docx")).unwrap();
    // This one never was there.
    shortcut(&t.0.join("never.lnk"), &t.0.join("Nowhere"));
    shortcut(&t.0.join("never doc.lnk"), &t.0.join("Nothing.docx"));
    let is = |n: &str| sort(&text(&t.0.join(n)), None, &pc);
    assert_eq!((is("Work.lnk"), is("v1.2.lnk"), is("never.lnk")), (Sort::Folder("", "Work".into()), Sort::Folder("", "v1.2".into()), Sort::Folder("", "Nowhere".into())));
    assert_eq!((is("a.lnk"), is("never doc.lnk")), (Sort::Paper("docx".into()), Sort::Paper("docx".into())));
}

#[test]
fn long_endings_shrink_and_are_never_cut() {
    let t = temp("letters");
    let (s, pc, w) = (store(&t), Arc::new(Fake::default()), want(Normal));
    let of = |e: &str, size: u32| image_of(&kept(&w, s, &pc, &text(&t.0.join(format!("a.{e}"))), size));
    // Left, top, width and height of the letters.
    let ink = |i: &RgbaImage| {
        let n = i.width();
        let marks = RgbaImage::from_fn(n, n, |x, y| { let p = i.get_pixel(x, y).0; if y > n * 72 / 100 && y < n * 90 / 100 && x > n / 5 && x < n * 4 / 5 && p[3] > 200 && p[0] < 200 { Rgba([0, 0, 0, 255]) } else { Rgba([0; 4]) } });
        solid_box(&marks, 128)
    };
    for size in [64, 128, 256] {
        let (long, short) = (ink(&of("qwertzui", size)).unwrap(), ink(&of("qwert", size)).unwrap());
        assert!(long.2 > short.2 + size / 20, "{size}: all eight letters: {long:?} {short:?}");
        assert!(long.0 > size * 40 / 256 + size / 64 && long.0 + long.2 < size * 216 / 256 - size / 64, "{size}: inside the sheet: {long:?}");
        assert!(long.3 * 256 >= size * 17, "{size}: high enough to read: {long:?}");
        assert_eq!(ink(&of("qwertzuio", size)), None, "{size}: nine letters: none");
    }
}

#[test]
fn hung_programs_hold_up_no_sheet_and_no_folder() {
    let t = temp("hung");
    let (s, w) = (store(&t), want(Normal));
    let pc = Arc::new(Fake { hang: AtomicBool::new(true), ..Fake::default() });
    fs::create_dir_all(t.0.join("Work")).unwrap();
    let at = |n: String| { let p = t.0.join(n); if !p.exists() { fs::write(&p, "x").unwrap(); } text(&p) };
    let settled = |p: &str| (0..20).any(|_| show(&w, s, &pc, p, 64, None).is_some_and(|a| a.keep) || { std::thread::sleep(Duration::from_millis(300)); false });
    assert!(settled(&at("first.docx".into())));
    let quick: Vec<String> = (0..60).map(|i| if i % 3 == 0 { text(&t.0.join("Work")) } else { at(format!("{i}.docx")) }).collect();
    let slow: Vec<String> = (0..40).map(|i| at(format!("slow {i}.exe"))).collect();
    let (mut longest, mut kept) = (Duration::ZERO, 0);
    std::thread::scope(|scope| {
        for p in &slow { let (w, pc) = (&w, &pc); scope.spawn(move || assert!(!show(w, s, pc, p, 64, None).unwrap().keep)); }
        std::thread::sleep(Duration::from_millis(300));
        for round in 0..2 {
            for p in &quick { let start = Instant::now(); kept += u32::from(show(&w, s, &pc, p, 64, None).unwrap().keep); longest = longest.max(start.elapsed()); }
            if round == 0 { std::thread::sleep(PATIENCE); }
        }
    });
    let new_type = settled(&at("new.txt".into()));
    pc.hang.store(false, Relaxed);
    assert_eq!((kept, new_type), (120, true), "every sheet and folder is the real one, also when the list of the programs is full");
    assert!(longest < Duration::from_secs(1), "{longest:?}");
}

#[test]
fn our_marks_are_pressed_into_the_plain_folder_of_a_pack() {
    let t = temp("marks");
    let (s, pack) = (store(&t), flat_pack(&t));
    let me = t.0.join("Sam");
    let pc = Arc::new(Fake { me: Some(me.clone()), ..Fake::default() });
    for d in ["Desktop", "Documents", "Pictures", "Music", "Downloads", "Public", "Applications", "Work", "Sam"] { fs::create_dir_all(t.0.join(d)).unwrap(); }
    let of = |name: &str| image_of(&kept(&with(Normal, Some(&pack)), s, &pc, &text(&t.0.join(name)), 128));
    let pressed = [100, 180, 240].map(|v| (v as f32 * 0.856) as u8);
    let marks = |i: &RgbaImage| { let m = RgbaImage::from_fn(128, 128, |x, y| if near(i.get_pixel(x, y).0, pressed) { Rgba([0, 0, 0, 255]) } else { Rgba([0; 4]) }); solid_box(&m, 128) };
    for n in ["Desktop", "Documents", "Pictures", "Music", "Public", "Applications"] {
        let b = marks(&of(n)).unwrap_or_else(|| panic!("{n} has no mark"));
        assert!((30..=48).contains(&b.2.max(b.3)) && (b.0 + b.2 / 2).abs_diff(64) <= 3 && (b.1 + b.3 / 2).abs_diff(72) <= 4, "{n}: as large and where the pack has its own: {b:?}");
    }
    assert_eq!(marks(&of("Work")), None);
    assert!(near(of("Downloads").get_pixel(64, 64).0, [20, 200, 90]) && near(of("Sam").get_pixel(64, 64).0, [200, 90, 200]), "where the pack has a picture it is that");
}

#[test]
fn this_pc_is_a_screen_of_our_own() {
    let t = temp("screen");
    let (s, pc, w) = (store(&t), Arc::new(Fake::default()), want(Normal));
    let of = |target: &str| kept(&w, s, &pc, target, 128).data;
    let a = of("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}");
    assert!(a == of("shell:MyComputerFolder") && a == of("mac_into_pc:computer") && a != of("C:\\"));
    let i = image::load_from_memory(&a).unwrap().into_rgba8();
    let (glass, corner) = (i.get_pixel(64, 40).0, i.get_pixel(20, 104).0);
    assert!(glass[2] > 200 && glass[0] < 120 && corner[3] < 60, "blue glass on a foot, no tile: {glass:?} {corner:?}");
    assert!(lock(&pc.asked).is_empty());
}

/// A pack whose folders share their ground, with thin marks a seventh darker, as real packs have them.
fn marked_pack(t: &Temp) -> PathBuf {
    let dir = t.0.join("Marked/icons");
    fs::create_dir_all(&dir).unwrap();
    for (n, mark) in [("explorer", 0), ("folder", 0), ("folder-download", 1), ("folder-vidio", 2), ("folder-user", 3)] {
        RgbaImage::from_fn(256, 256, |x, y| {
            if !((10..246).contains(&x) && (33..223).contains(&y)) { return Rgba([0; 4]); }
            let (dx, dy) = (x as f32 - 128.0, y as f32 - 146.0);
            let on = match mark { 1 => (dx.hypot(dy) - 44.0).abs() < 3.5 || dx.abs() < 3.5 && dy.abs() < 24.0, 2 => (dx.abs().max(dy.abs() * 1.3) - 44.0).abs() < 3.5, 3 => (dx.hypot(dy) - 44.0).abs() < 3.5 || dx.hypot(dy + 8.0) < 12.0, _ => false };
            let down = y as f32 / 255.0;
            let c = [120.0 - 40.0 * down, 190.0 - 40.0 * down, 250.0 - 30.0 * down].map(|v| (v * if on { 0.856 } else { 1.0 }) as u8);
            Rgba([c[0], c[1], c[2], 255])
        }).save(dir.join(format!("{n}.png"))).unwrap();
    }
    t.0.join("Marked")
}

#[test]
fn marks_on_the_folders_of_a_pack_are_clear_when_small() {
    let t = temp("smallmarks");
    let pack = marked_pack(&t);
    let pc = Arc::new(Fake { me: Some(t.0.join("Sam")), ..Fake::default() });
    let names = ["Desktop", "Documents", "Pictures", "Music", "Downloads", "Videos", "Applications", "Public", "Sam"];
    for d in names.iter().chain(&["Work"]) { fs::create_dir_all(t.0.join(d)).unwrap(); }
    let apart = |a: &RgbaImage, b: &RgbaImage| -> Vec<u8> { premultiplied(a.clone()).pixels().zip(premultiplied(b.clone()).pixels()).map(|(a, b)| (0..3).map(|i| a.0[i].abs_diff(b.0[i])).max().unwrap()).collect() };
    let check = |style: IconStyle| {
        let (mut wrong, s) = (Vec::new(), &*Box::leak(Box::new(Store::new(&t.0.join(format!("{style:?}"))))));
        let of = |name: &str, size: u32| image_of(&kept(&with(style, Some(&pack)), s, &pc, &text(&t.0.join(name)), size));
        for name in names {
            let far = |size: u32| *apart(&of(name, size), &of("Work", size)).iter().max().unwrap();
            let all = [16, 20, 24, 32, 48, 64].map(far);
            println!("{style:?} {name:10} {all:?}");
            if !(45..=60).contains(&all[0]) || all[1] < 43 || all[2] < 40 || all[3] < 36 || all[4] < 28 || all[4] > all[0] || matches!(style, Normal | Dark) && all[5] > 40 { wrong.push(format!("{style:?} {name} {all:?}")); }
        }
        let three = ["Desktop", "Documents", "Pictures"].map(|n| of(n, 16));
        for (a, b) in [(0, 1), (0, 2), (1, 2)] {
            let n = apart(&three[a], &three[b]).iter().filter(|d| **d > 25).count();
            if n < 12 { wrong.push(format!("{style:?} {a} and {b} look alike at 16: {n} pixels")); }
        }
        wrong
    };
    let wrong: Vec<String> = std::thread::scope(|scope| [Normal, Dark, Clear, Tinted].map(|style| { let check = &check; scope.spawn(move || check(style)) }).into_iter().flat_map(|h| h.join().unwrap()).collect());
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn a_broken_icon_is_no_icon() {
    let t = temp("bare");
    let (s, w, pc) = (store(&t), want(Normal), Arc::new(Fake::default()));
    let dir = |n: &str| own_folder(&t, n, "C:\\nowhere\\x.dll,0");
    let of = |p: &str| kept(&w, s, &pc, p, 128);
    let (broken, good) = (of(&dir("no icon")), of(&dir("good")));
    fs::create_dir_all(t.0.join("Work")).unwrap();
    let plain = of(&text(&t.0.join("Work")));
    assert!(broken.data == plain.data && broken.keep, "our folder with nothing on it");
    assert!(good.data != plain.data, "a good one is still there");
    if let Some(out) = std::env::var_os("MAC_INTO_PC_TEST_OUT") {
        let mut img = RgbaImage::from_pixel(6 * 136, 136, Rgba([200, 204, 212, 255]));
        let letter = |style, n: &str| { let p = text(&t.0.join(format!("no icon/{n}.lnk"))); fs::write(&p, "").unwrap(); image_of(&kept(&with(style, None), s, &pc, &p, 128)) };
        for (i, tile) in [letter(Normal, "Word"), letter(Normal, "Maps"), letter(Dark, "Word"), letter(Clear, "Word"), letter(Tinted, "Word"), image_of(&broken)].iter().enumerate() { imageops::overlay(&mut img, tile, i as i64 * 136 + 4, 4); }
        img.save(Path::new(&out).join("letters.png")).unwrap();
    }
    for n in ["no icon.lnk", "no icon.url", "no icon.exe"] {
        let p = text(&t.0.join(n));
        fs::write(&p, "").unwrap();
        for (style, bright) in [(Normal, true), (Dark, false), (Clear, false), (Tinted, false)] {
            let i = image_of(&kept(&with(style, None), s, &pc, &p, 128));
            // The tile at its left, and the white letter "N" somewhere in the middle.
            let (ground, white) = (i.get_pixel(20, 64).0, (40..88).flat_map(|x| (40..88).map(move |y| (x, y))).filter(|(x, y)| i.get_pixel(*x, *y).0[..3].iter().all(|v| *v > 215)).count());
            if bright { assert!(vivid([0, 1, 2].map(|k| ground[k] as f32 / 255.0)) > 0.1 && white > 100 && white < 1500, "{n} {style:?}: {ground:?} {white}"); }
        }
    }
}
/// A folder with an icon of its own.
fn own_folder(t: &Temp, name: &str, icon: &str) -> String {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_READONLY}};
    let p = t.0.join(name);
    fs::create_dir_all(&p).unwrap();
    fs::write(p.join("desktop.ini"), format!("[.ShellClassInfo]\r\nIconResource={icon}\r\n")).unwrap();
    unsafe { SetFileAttributesW(&HSTRING::from(p.as_path()), FILE_ATTRIBUTE_READONLY) }.unwrap();
    text(&p)
}

/// The same with the icons that this Windows really gives.
#[test]
fn broken_icons_of_windows_are_known() {
    let t = temp("realbroken");
    let (s, w, pc) = (store(&t), want(Normal), Arc::new(Fake { real: true, ..Fake::default() }));
    fs::write(t.0.join("garbage.ico"), b"\0\0\x01\0\x01\0garbage").unwrap();
    fs::create_dir_all(t.0.join("Work")).unwrap();
    let of = |p: &str| show(&w, s, &pc, p, 128, None).unwrap().data;
    let plain = of(&text(&t.0.join("Work")));
    for (n, icon) in [("gone", "C:\\nowhere\\x.dll,0".to_string()), ("garbage", format!("{},0", text(&t.0.join("garbage.ico"))))] { assert!(of(&own_folder(&t, n, &icon)) == plain, "folder {n}"); }
    assert!(of(&own_folder(&t, "good", "C:\\Windows\\System32\\imageres.dll,-5323")) != plain);
    let dark = |d: &Bytes| { let i = image::load_from_memory(d).unwrap().into_rgba8(); i.get_pixel(20, 64).0[..3].iter().all(|v| *v < 90) };
    for (n, body) in [("gone.url", "[InternetShortcut]\r\nURL=https://example.com/\r\nIconFile=C:\\nowhere\\x.ico\r\nIconIndex=0\r\n"), ("empty.lnk", "")] {
        fs::write(t.0.join(n), body).unwrap();
        assert!(!dark(&of(&text(&t.0.join(n)))), "{n}: a black tile with a white page");
    }
}

#[test]
fn folders_whose_own_icon_hangs_hold_up_no_sheet() {
    let t = temp("hungfolders");
    let (s, w) = (store(&t), want(Normal));
    let pc = Arc::new(Fake { hang: AtomicBool::new(true), ..Fake::default() });
    let slow: Vec<String> = (0..12).map(|i| own_folder(&t, &format!("slow {i}"), "C:\\x\\x.dll,0")).collect();
    let quick: Vec<String> = (0..60).map(|i| { let p = t.0.join(format!("{i}.docx")); fs::write(&p, "x").unwrap(); text(&p) }).collect();
    assert!((0..20).any(|_| show(&w, s, &pc, &quick[0], 64, None).is_some_and(|a| a.keep) || { std::thread::sleep(Duration::from_millis(300)); false }));
    let (tx, rx) = mpsc::channel();
    let start = Instant::now();
    for p in slow.iter().chain(&quick) {
        let (w, pc, p, tx, doc) = (w.clone(), pc.clone(), p.clone(), tx.clone(), p.ends_with("docx"));
        let url = format!("/icon?target={}&size=64", p.replace('%', "%25").replace(' ', "%20").replace('\\', "%5C").replace(':', "%3A"));
        crate::protocol::queue(&url, move |pass| match quickly(&w, s, &pc, &p, 64, None, pass) {
            Err(_) => None,
            Ok(a) => Some(tauri::http::Response::new(vec![u8::from(a.is_some_and(|a| a.keep))])),
        }, move |r| { let _ = tx.send((doc, r.body()[0] == 1, start.elapsed())); });
    }
    let all: Vec<_> = (0..72).map(|_| rx.recv_timeout(Duration::from_secs(40)).unwrap()).collect();
    pc.hang.store(false, Relaxed);
    let last = all.iter().filter(|a| a.0).map(|a| a.2).max().unwrap();
    println!("the last of 60 documents after {last:?}, the last folder after {:?}", all.iter().map(|a| a.2).max());
    assert!(last < Duration::from_secs(1) && all.iter().filter(|a| a.0).all(|a| a.1), "{last:?}");
    assert!(all.iter().filter(|a| !a.0).all(|a| !a.1), "the folders stand in until Windows answers");
}

/// The marks on small folders, three times enlarged beside the true size. MAC_INTO_PC_TEST_OUT: where the picture goes.
#[test]
#[ignore = "reads the icon pack of this PC"]
fn small_marks_sheet() {
    let Some(out) = std::env::var_os("MAC_INTO_PC_TEST_OUT").map(PathBuf::from) else { return };
    let t = temp("marksheet");
    let pc = Arc::new(Fake { me: Some(t.0.join("Sam")), ..Fake::default() });
    let s = store(&t);
    let places = ["Work", "Desktop", "Documents", "Pictures", "Music", "Downloads", "Videos", "Applications", "Public", "Sam", "OneDrive"];
    for d in places { fs::create_dir_all(t.0.join(d)).unwrap(); }
    let pack = search(&roots(), DEPTH).into_iter().next().map(|p| PathBuf::from(p.path));
    let sizes = [16u32, 24, 32, 48];
    let (cell, high) = (208, sizes.iter().map(|s| s * 3 + 8).sum::<u32>());
    let mut img = RgbaImage::from_fn(cell * places.len() as u32, high * 4, |_, y| Rgba(if y / high % 2 == 0 { [240, 241, 245, 255] } else { [38, 40, 47, 255] }));
    for (row, (pack, style)) in [(pack.as_deref(), Normal), (pack.as_deref(), Dark), (None, Normal), (None, Dark)].into_iter().enumerate() {
        let w = with(style, pack);
        for (col, p) in places.iter().enumerate() {
            let mut y = row as u32 * high + 4;
            for size in sizes {
                let i = image_of(&show(&w, s, &pc, &text(&t.0.join(p)), size, None).unwrap());
                let big = imageops::resize(&i, size * 3, size * 3, FilterType::Nearest);
                imageops::overlay(&mut img, &big, (col as u32 * cell + 4) as i64, y as i64);
                imageops::overlay(&mut img, &i, (col as u32 * cell + 152) as i64, (y + size) as i64);
                y += size * 3 + 8;
            }
        }
    }
    img.save(out.join("marks.png")).unwrap();
}

/// What this round changed, to look at. MAC_INTO_PC_TEST_OUT: where the pictures go.
#[test]
#[ignore = "reads the icon pack of this PC"]
fn places_sheet() {
    let Some(out) = std::env::var_os("MAC_INTO_PC_TEST_OUT").map(PathBuf::from) else { return };
    let t = temp("places");
    let pc = Arc::new(Fake { real: true, me: Some(t.0.join("Sam")), far: vec!["\\\\".into()], ..Fake::default() });
    let s = store(&t);
    let at = |n: &str| text(&t.0.join(n));
    let places = ["Work", "Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive", "Applications", "Public", "Sam"];
    for d in places.iter().chain(&["Gone"]) { fs::create_dir_all(t.0.join(d)).unwrap(); }
    shortcut(&t.0.join("gone.lnk"), &t.0.join("Gone"));
    fs::remove_dir(t.0.join("Gone")).unwrap();
    fs::write(t.0.join("net folder.lnk"), net_link("\\\\nas\\docs", "Plans", 0x10)).unwrap();
    fs::write(t.0.join("net doc.lnk"), net_link("\\\\nas\\docs", "Letter.docx", 0x20)).unwrap();
    for f in ["a.download", "a.torrent", "a.sqlite", "a.markdown", "a.workspace"] { fs::write(t.0.join(f), "x").unwrap(); }
    let pack = search(&roots(), DEPTH).into_iter().next().map(|p| PathBuf::from(p.path));
    let draw = |img: &mut RgbaImage, w: &Arc<Want>, target: &str, size: u32, x: u32, y: u32| { if let Some(a) = show(w, s, &pc, target, size, None) { imageops::overlay(img, &image_of(&a), x as i64, y as i64); } else { println!("nothing for {target}"); } };
    let ground = |w: u32, h: u32| RgbaImage::from_fn(w, h, |x, _| Rgba(if x < w / 2 { [232, 234, 239, 255] } else { [44, 46, 54, 255] }));
    // Places: without the pack at the left, with it at the right.
    let mut all: Vec<String> = places.iter().map(|n| at(n)).collect();
    all.push("shell:MyComputerFolder".into());
    let mut img = ground(1100, all.len() as u32 / 2 * 136 + 136);
    for (side, pack) in [None, pack.clone()].into_iter().enumerate() {
        let w = with(Normal, pack.as_deref());
        for (i, p) in all.iter().enumerate() {
            let (mut x, y) = (side as u32 * 550 + i as u32 % 2 * 270 + 8, i as u32 / 2 * 136 + 4);
            for size in [128, 64, 32] { draw(&mut img, &w, p, size, x, y + (128 - size) / 2); x += size + 12; }
        }
    }
    img.save(out.join("places.png")).unwrap();
    // The bin in four styles, empty and full; shortcuts and long endings.
    let mut img = ground(1100, 3 * 136);
    for (side, pack) in [None, pack].into_iter().enumerate() {
        for (i, style) in [Normal, Dark, Clear, Tinted].into_iter().enumerate() {
            for (j, target) in ["mac_into_pc:bin:empty", "mac_into_pc:bin:full"].into_iter().enumerate() { draw(&mut img, &with(style, pack.as_deref()), target, 128, (side * 550 + i * 134 + 6) as u32, j as u32 * 134 + 2); }
        }
    }
    for (i, n) in ["net folder.lnk", "net doc.lnk", "gone.lnk", "a.download", "a.torrent", "a.sqlite", "a.markdown", "a.workspace"].iter().enumerate() { draw(&mut img, &want(Normal), &at(n), 128, i as u32 * 136 + 6, 276); }
    img.save(out.join("round1.png")).unwrap();
}

/// The files of a PC on dark, light and a photo, to look at. MAC_INTO_PC_TEST_OUT: where the pictures go. MAC_INTO_PC_TEST_PACK=1: with the pack of this PC.
#[test]
#[ignore = "reads the apps of this PC"]
fn picture_sheet() {
    let Some(out) = std::env::var_os("MAC_INTO_PC_TEST_OUT").map(PathBuf::from) else { return };
    let t = temp("look");
    let (s, pc) = (store(&t), Arc::new(Fake { real: true, far: vec!["Z:\\".into()], ..Fake::default() }));
    let at = |n: &str| text(&t.0.join(n));
    for f in ["Letter.docx", "Budget.xlsx", "Talk.pptx", "Paper.pdf", "notes.txt", "main.rs", "Photos.zip", "Song.mp3", "Film.mp4", "Type.ttf", "Setup.msi", "what.strange", "LICENSE"] { fs::write(t.0.join(f), "x").unwrap(); }
    fs::copy("C:\\Windows\\System32\\charmap.exe", at("Characters.exe")).unwrap();
    shortcut(&t.0.join("Notepad.lnk"), Path::new("C:\\Windows\\System32\\notepad.exe"));
    for d in ["Work", "Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive", "own"] { fs::create_dir_all(t.0.join(d)).unwrap(); }
    fs::write(t.0.join("own/desktop.ini"), "[.ShellClassInfo]\r\nIconResource=C:\\Windows\\System32\\charmap.exe,0\r\n").unwrap();
    use windows::{core::HSTRING, Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY}};
    unsafe { SetFileAttributesW(&HSTRING::from(at("own")), FILE_ATTRIBUTE_READONLY) }.unwrap();
    let mut all: Vec<String> = ["Letter.docx", "Budget.xlsx", "Talk.pptx", "Paper.pdf", "notes.txt", "main.rs", "Photos.zip", "Song.mp3", "Film.mp4", "Type.ttf", "Setup.msi", "what.strange", "LICENSE", "Characters.exe", "Notepad.lnk",
        "Work", "Desktop", "Documents", "Downloads", "Pictures", "Music", "Videos", "OneDrive", "own"].iter().map(|n| at(n)).collect();
    all.extend(["C:\\", "mac_into_pc:drive:usb", "Z:\\"].map(String::from));
    let pack = std::env::var_os("MAC_INTO_PC_TEST_PACK").and_then(|_| search(&roots(), DEPTH).into_iter().next()).map(|p| PathBuf::from(p.path));
    const CELL: u32 = 140;
    for (style, name) in [(Normal, "default"), (Dark, "dark"), (Clear, "clear"), (Tinted, "tinted")] {
        let w = Arc::new(Want::new(style, "#3478f6".into(), true, pack.clone()));
        let rows = (all.len() as u32).div_ceil(9);
        for (ground, size) in [("dark", 128), ("light", 128), ("photo", 128), ("dark", 64), ("light", 64), ("photo", 64), ("dark", 32), ("light", 32), ("photo", 32), ("dark", 16), ("light", 16), ("photo", 16)] {
            if style != Normal && size != 128 { continue; }
            // Small ones are shown larger, every pixel as a square.
            let zoom = match size { 16 => 6, 32 => 4, 64 => 2, _ => 1 };
            let mut img = RgbaImage::from_fn(9 * CELL, rows * CELL, |x, y| Rgba(match ground {
                "dark" => [30, 30, 32, 255],
                "light" => [255, 255, 255, 255],
                _ => { let v = ((x as f32 / 170.0).sin() * 40.0 + (y as f32 / 90.0 + x as f32 / 400.0).cos() * 45.0) as i32; [(120 + v) as u8, (135 + v / 2) as u8, (150 - v) as u8, 255] }
            }));
            for (i, target) in all.iter().enumerate() {
                let Some(a) = show(&w, s, &pc, target, size, None) else { println!("nothing for {target}"); continue };
                let big = image_of(&a);
                let big = if zoom > 1 { imageops::resize(&big, size * zoom, size * zoom, FilterType::Nearest) } else { big };
                let edge = (CELL - size * zoom) / 2;
                imageops::overlay(&mut img, &big, (i as u32 % 9 * CELL + edge) as i64, (i as u32 / 9 * CELL + edge) as i64);
            }
            img.save(out.join(format!("{name}-{ground}-{size}{}.png", if pack.is_some() { "-pack" } else { "" }))).unwrap();
        }
    }
    unsafe { SetFileAttributesW(&HSTRING::from(at("own")), FILE_ATTRIBUTE_NORMAL) }.unwrap();
}

/// Our folders with their marks at 32, 64, 128 and 256, to look at. MAC_INTO_PC_TEST_OUT: where the pictures go. MAC_INTO_PC_TEST_PACK=1: on the folder of the pack of this PC.
#[test]
#[ignore = "only draws pictures to look at"]
fn signs_sheet() {
    let Some(out) = std::env::var_os("MAC_INTO_PC_TEST_OUT").map(PathBuf::from) else { return };
    let t = temp("signs");
    let (s, pc) = (store(&t), Arc::new(Fake { me: Some(t.0.join("Sam")), ..Fake::default() }));
    let names = ["Work", "Desktop", "Documents", "Downloads", "Music", "Pictures", "Movies", "Applications", "Sam", "Public"];
    for d in names { fs::create_dir_all(t.0.join(d)).unwrap(); }
    let pack = std::env::var_os("MAC_INTO_PC_TEST_PACK").and_then(|_| search(&roots(), DEPTH).into_iter().next()).map(|p| PathBuf::from(p.path));
    let mut img = RgbaImage::from_fn(10 * 260, 4 * 260, |_, y| Rgba(if y < 520 { [255, 255, 255, 255] } else { [30, 30, 30, 255] }));
    for (row, style) in [Normal, Dark].into_iter().enumerate() {
        let w = with(style, pack.as_deref());
        for (i, n) in names.iter().enumerate() {
            let (mut x, y) = (i as i64 * 260 + 2, row as i64 * 520);
            for size in [256, 128, 64, 32] {
                let Some(a) = (0..100).map(|_| { std::thread::sleep(Duration::from_millis(20)); image_of(&show(&w, s, &pc, &text(&t.0.join(n)), size, None).unwrap()) }).find(|i| i.width() == i.height()) else { println!("{n} {size} did not come"); continue };
                imageops::overlay(&mut img, &a, x, if size == 256 { y } else { y + 300 });
                if size != 256 { x += size as i64 + 6; }
            }
        }
    }
    img.save(out.join(if pack.is_some() { "signs-pack.png" } else { "signs.png" })).unwrap();
}

#[test]
fn a_sheet_of_paper_looks_out_of_every_folder_but_the_desktop() {
    let edge = |mark: &str| folder(mark)[32 * 2 * N + N / 2][0]; // just above the front plate, in the middle
    for mark in ["", "documents", "downloads"] { assert!(edge(mark) > 0.9, "{mark}"); }
    assert!(edge("desktop") < 0.6);
}
