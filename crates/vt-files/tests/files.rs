use std::fs::{self, File};
use std::io::Cursor;
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use vt_files::{kind_of, list_folder, picture_png, preview, FileKind};
use windows::core::HSTRING;
use windows::Win32::Globalization::GetACP;
use windows::Win32::Storage::FileSystem::{
    SetFileAttributesW, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES,
};

/// A folder of our own, removed at the end of the test.
struct Temp(PathBuf);

impl Temp {
    fn new() -> Temp {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let name = format!("vt-files-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Temp(path)
    }
    fn file(&self, name: &str, content: impl AsRef<[u8]>) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, content).unwrap();
        path
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn mark(path: &Path, attributes: FILE_FLAGS_AND_ATTRIBUTES) {
    unsafe { SetFileAttributesW(&HSTRING::from(path), attributes) }.unwrap();
}

fn decode(png: &[u8]) -> image::RgbaImage {
    image::load_from_memory(png).unwrap().to_rgba8()
}

#[test]
fn kinds_by_name() {
    use FileKind::*;
    let table = [
        (Image, "a.jpg a.JPEG a.png a.gif a.webp a.bmp a.svg a.avif a.ico"),
        (Video, "a.mp4 a.webm a.MOV a.m4v a.mkv"),
        (Audio, "a.mp3 a.m4a a.wav a.flac a.ogg a.opus a.aac"),
        (Pdf, "a.pdf a.PDF"),
        (Text, "a.txt a.md a.csv a.json a.jsonc a.yml a.toml a.rs a.tsx a.html a.h a.ps1 a.sql .gitignore a.b.c.txt"),
        (Other, "a.zip a.exe a.docx a.tar.gz a.lnk png .unknown a."),
    ];
    for (kind, names) in table {
        for name in names.split(' ') {
            assert_eq!(kind_of(Path::new(name)), kind, "{name:?}");
        }
    }
    assert_eq!(kind_of(Path::new("")), Other);
}

#[test]
fn kinds_by_content() {
    let t = Temp::new();
    assert_eq!(kind_of(&t.file("LICENSE", "plain words")), FileKind::Text);
    assert_eq!(kind_of(&t.file("empty", "")), FileKind::Text);
    assert_eq!(kind_of(&t.file("blob", b"abc\0def")), FileKind::Other);
    let mut late = vec![b'a'; 4096];
    late.push(0);
    assert_eq!(kind_of(&t.file("late", late)), FileKind::Text);
    assert_eq!(kind_of(&t.file("words.zip", "plain words")), FileKind::Other);
    let folder = t.0.join("folder.txt");
    fs::create_dir(&folder).unwrap();
    assert_eq!(kind_of(&folder), FileKind::Folder);
    let blob = preview(&t.0.join("blob")).unwrap();
    assert_eq!((blob.item.kind, blob.text, blob.item.size), (FileKind::Other, None, 7));
}

#[test]
fn long_text_is_cut_between_characters() {
    const LIMIT: usize = 200 * 1024;
    let t = Temp::new();
    // The three bytes of the euro sign lie across the limit.
    let mut long = "a".repeat(LIMIT - 1);
    long.push('\u{20AC}');
    long.push_str("tail");
    let text = preview(&t.file("long.txt", &long)).unwrap().text.unwrap();
    assert_eq!(text.len(), LIMIT - 1);
    assert!(text.bytes().all(|b| b == b'a'));
    // Exactly at the limit nothing is lost.
    let full = "a".repeat(LIMIT - 3) + "\u{20AC}";
    assert_eq!(preview(&t.file("full.txt", &full)).unwrap().text.unwrap(), full);
}

#[test]
fn utf16_text() {
    let t = Temp::new();
    let words = "Gr\u{FC}\u{DF}e \u{1F600}";
    let le: Vec<u8> = [0xFF, 0xFE].into_iter().chain(words.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    let be: Vec<u8> = [0xFE, 0xFF].into_iter().chain(words.encode_utf16().flat_map(u16::to_be_bytes)).collect();
    assert_eq!(preview(&t.file("le.txt", le)).unwrap().text.as_deref(), Some(words));
    assert_eq!(preview(&t.file("be.txt", be)).unwrap().text.as_deref(), Some(words));
}

#[test]
fn folders_and_missing_files() {
    let t = Temp::new();
    for name in ["a.txt", "b.txt", "c"] {
        t.file(name, "x");
    }
    fs::create_dir(t.0.join("sub")).unwrap();
    let p = preview(&t.0).unwrap();
    assert_eq!((p.item.kind, p.item.is_dir, p.children, p.text), (FileKind::Folder, true, Some(4), None));
    assert_eq!(preview(&t.0.join("sub")).unwrap().children, Some(0));

    let gone = t.0.join("gone.txt");
    for problem in [preview(&gone).unwrap_err(), list_folder(&gone, 5).unwrap_err(), list_folder(&t.0.join("a.txt"), 5).unwrap_err()] {
        assert!(problem.ends_with('.') && !problem.contains("os error"), "{problem}");
    }
    assert_eq!(picture_png(&gone.to_string_lossy(), 64, false), None);
    assert_eq!(picture_png(&gone.to_string_lossy(), 64, true), None);
}

#[test]
fn folder_listing() {
    let t = Temp::new();
    let now = SystemTime::now();
    for (name, age) in [("old.txt", 300), ("new.pdf", 10), ("middle.PNG", 100), ("notes", 200)] {
        let path = t.file(name, "x");
        File::options().write(true).open(path).unwrap().set_modified(now - Duration::from_secs(age)).unwrap();
    }
    for name in ["a.tmp", "b.crdownload", "c.PART", "d.partial", "e.download", "f.opdownload", "~$report.docx", "desktop.ini"] {
        t.file(name, "x");
    }
    mark(&t.file("hidden.txt", "x"), FILE_ATTRIBUTE_HIDDEN);
    mark(&t.file("system.txt", "x"), FILE_ATTRIBUTE_SYSTEM);
    fs::create_dir(t.0.join("sub")).unwrap(); // made now, so the newest

    let all = list_folder(&t.0, 100).unwrap();
    let names: Vec<&str> = all.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["sub", "new.pdf", "middle.PNG", "notes", "old.txt"]);
    let kinds: Vec<FileKind> = all.iter().map(|i| i.kind).collect();
    assert_eq!(kinds, [FileKind::Folder, FileKind::Pdf, FileKind::Image, FileKind::Text, FileKind::Text]);
    assert!(all[0].is_dir && !all[1].is_dir && all[1].size == 1);
    assert_eq!(Path::new(&all[1].path), t.0.join("new.pdf"));
    let seconds = now.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    assert!((seconds - 11..=seconds - 9).contains(&all[1].modified));

    assert_eq!(list_folder(&t.0, 2).unwrap(), all[..2]);
    assert!(list_folder(&t.0, 0).unwrap().is_empty());
}

#[test]
fn picture_sizes() {
    let t = Temp::new();
    for name in ["p.png", "p.bmp", "p.jpg", "p.gif", "p.webp"] {
        let path = t.0.join(name);
        image::RgbImage::from_pixel(37, 21, image::Rgb([200, 30, 30])).save(&path).unwrap();
        let p = preview(&path).unwrap();
        assert_eq!((p.item.kind, p.width, p.height), (FileKind::Image, Some(37), Some(21)), "{name}");
    }
    // Only the first 4 MB are read for the size.
    let near = t.file("near.jpg", padded_jpeg(2 << 20));
    assert_eq!((preview(&near).unwrap().width, preview(&near).unwrap().height), (Some(37), Some(21)));
    let far = t.file("far.jpg", padded_jpeg(5 << 20));
    assert_eq!((preview(&far).unwrap().width, preview(&far).unwrap().height), (None, None));
    let svg = preview(&t.file("p.svg", "<svg xmlns='http://www.w3.org/2000/svg'/>")).unwrap();
    assert_eq!((svg.item.kind, svg.width, svg.height), (FileKind::Image, None, None));
}

#[test]
fn icon_and_thumbnail() {
    let icon = decode(&picture_png("C:\\Windows\\explorer.exe", 64, false).unwrap());
    assert!(icon.width() <= 64 && icon.height() <= 64 && icon.width() >= 32, "{:?}", icon.dimensions());
    assert!(icon.pixels().any(|p| p.0[3] == 0) && icon.pixels().any(|p| p.0[3] == 255));
    assert_eq!(picture_png("C:\\Windows\\explorer.exe", 0, false), None);

    // Red above blue, twice as wide as high: shows a flipped picture, swapped colours or a wrong shape.
    let t = Temp::new();
    let path = t.0.join("flag.png");
    image::RgbImage::from_fn(400, 200, |_, y| image::Rgb(if y < 100 { [220, 20, 20] } else { [20, 20, 220] })).save(&path).unwrap();
    let thumb = decode(&picture_png(&path.to_string_lossy(), 100, true).unwrap());
    let (w, h) = thumb.dimensions();
    assert!(w <= 100 && (w / 2).abs_diff(h) <= 1, "{w} x {h}");
    let (top, bottom) = (thumb.get_pixel(w / 2, h / 4).0, thumb.get_pixel(w / 2, h * 3 / 4).0);
    assert!(top[0] > 200 && top[2] < 60 && top[3] == 255, "{top:?}");
    assert!(bottom[2] > 200 && bottom[0] < 60 && bottom[3] == 255, "{bottom:?}");

    // An unknown file type has no thumbnail.
    assert_eq!(picture_png(&t.file("blob.zzz", "x").to_string_lossy(), 64, true), None);
}

#[test]
fn online_only_files_stay_closed() {
    let t = Temp::new();
    let note = t.file("note.txt", "x");
    let bare = t.file("bare", "x");
    let photo = t.0.join("photo.png");
    image::RgbImage::new(40, 40).save(&photo).unwrap();
    for path in [&note, &bare, &photo] {
        mark(path, FILE_ATTRIBUTE_OFFLINE);
        // Nobody else can open the content while this handle lives: an attempt would give another error text.
        let _lock = File::options().read(true).share_mode(0).open(path).unwrap();
        assert_eq!(preview(path).unwrap_err(), "This file is online only. Open it to download it.");
    }
    assert_eq!(kind_of(&bare), FileKind::Other);
    assert_eq!(kind_of(&note), FileKind::Text);
    let photo_name = photo.to_string_lossy();
    assert_eq!(picture_png(&photo_name, 64, true), None);
    assert!(picture_png(&photo_name, 64, false).is_some());
    assert_eq!(list_folder(&t.0, 10).unwrap().len(), 3);
    mark(&photo, FILE_ATTRIBUTE_NORMAL);
    assert!(picture_png(&photo_name, 64, true).is_some());
}

/// A JPEG whose size comes after `padding` bytes of comments.
fn padded_jpeg(padding: usize) -> Vec<u8> {
    let mut jpeg = Vec::new();
    image::RgbImage::new(37, 21).write_to(&mut Cursor::new(&mut jpeg), image::ImageFormat::Jpeg).unwrap();
    let mut out = jpeg[..2].to_vec();
    let mut left = padding;
    while left > 0 {
        let n = left.min(65_533);
        out.extend([0xFF, 0xFE]);
        out.extend(((n + 2) as u16).to_be_bytes());
        out.extend(std::iter::repeat_n(b'x', n));
        left -= n;
    }
    out.extend(&jpeg[2..]);
    out
}

#[test]
fn text_or_not() {
    let t = Temp::new();
    // Binary under a text name.
    let blob = t.file("blob.txt", b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xFF\xFF\0\0");
    assert_eq!(kind_of(&blob), FileKind::Other);
    assert_eq!(preview(&blob).unwrap().text, None);
    // UTF-16 with a BOM and no name ending, and without a BOM under a text name.
    let words = "Hello, W\u{F6}rld";
    let bom: Vec<u8> = [0xFF, 0xFE].into_iter().chain(words.encode_utf16().flat_map(u16::to_le_bytes)).collect();
    let readme = t.file("README", bom);
    assert_eq!(kind_of(&readme), FileKind::Text);
    assert_eq!(preview(&readme).unwrap().text.as_deref(), Some(words));
    let bare: Vec<u8> = words.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let notes = t.file("notes.txt", bare);
    assert_eq!(kind_of(&notes), FileKind::Text);
    assert_eq!(preview(&notes).unwrap().text.as_deref(), Some(words));
    // Not UTF-8: the code page of the PC.
    let old = preview(&t.file("old.txt", b"caf\xE9 \x80 5")).unwrap().text.unwrap();
    assert!(!old.contains('\u{FFFD}'), "{old:?}");
    if unsafe { GetACP() } == 1252 {
        assert_eq!(old, "caf\u{E9} \u{20AC} 5");
    }
}

#[test]
fn same_second_order() {
    let t = Temp::new();
    let second = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() - 1000;
    for (name, ms) in [("a.txt", 200), ("z.txt", 700)] {
        let at = UNIX_EPOCH + Duration::from_millis(second * 1000 + ms);
        File::options().write(true).open(t.file(name, "x")).unwrap().set_modified(at).unwrap();
    }
    let all = list_folder(&t.0, 10).unwrap();
    let names: Vec<&str> = all.iter().map(|i| i.name.as_str()).collect();
    assert_eq!(names, ["z.txt", "a.txt"]);
    assert!(all.iter().all(|i| i.modified == second));
}

#[test]
fn half_transparent_pictures() {
    let t = Temp::new();
    // Left half opaque red, right half half-transparent green.
    let half = |x: u32, w: u32| image::Rgba(if x < w / 2 { [220, 20, 20, 255] } else { [20, 200, 20, 128] });
    let png = t.0.join("half.png");
    image::RgbaImage::from_fn(64, 32, |x, _| half(x, 64)).save(&png).unwrap();
    let ico = t.0.join("half.ico");
    image::RgbaImage::from_fn(64, 64, |x, _| half(x, 64)).save(&ico).unwrap();
    for (path, thumbnail, size) in [(&png, true, 256), (&png, true, 32), (&ico, false, 64), (&ico, false, 32)] {
        let got = decode(&picture_png(&path.to_string_lossy(), size, thumbnail).unwrap());
        let (w, h) = got.dimensions();
        let near = |p: [u8; 4], q: [u8; 4]| p.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 3);
        let (left, right) = (got.get_pixel(w / 4, h / 2).0, got.get_pixel(w * 3 / 4, h / 2).0);
        let case = format!("{} at {size}: {w}x{h} {left:?} {right:?}", path.display());
        assert!(w <= size && h <= size && near(left, [220, 20, 20, 255]) && near(right, [20, 200, 20, 128]), "{case}");
    }
    // Fully transparent stays transparent, not black.
    let clear = t.0.join("clear.png");
    image::RgbaImage::new(40, 40).save(&clear).unwrap();
    if let Some(png) = picture_png(&clear.to_string_lossy(), 64, true) {
        assert!(decode(&png).pixels().all(|p| p.0[3] == 0));
    }
}

#[test]
fn text_names_allow_a_few_nuls() {
    let t = Temp::new();
    let mut words = b"plain words ".repeat(200);
    words[30] = 0;
    words[700] = 0;
    let some = t.file("some.log", &words);
    assert_eq!(kind_of(&some), FileKind::Text);
    assert!(!preview(&some).unwrap().text.unwrap().contains('\0'));
    let padded: Vec<u8> = b"end of log".iter().copied().chain([0; 3000]).collect();
    let padded = t.file("padded.txt", padded);
    assert_eq!(kind_of(&padded), FileKind::Text);
    assert_eq!(preview(&padded).unwrap().text.as_deref(), Some("end of log"));
    assert_eq!(kind_of(&t.file("many.txt", b"ab\0".repeat(500))), FileKind::Other);
    assert_eq!(kind_of(&t.file("bare", &words)), FileKind::Other, "no text name: no NULs allowed");
}

/// The size comes from the header, however large the rest: a 3 MB colour profile is not unpacked.
#[test]
fn picture_size_from_the_header_only() {
    let t = Temp::new();
    let chunk = |kind: &[u8], data: &[u8]| {
        let mut out = (data.len() as u32).to_be_bytes().to_vec();
        out.extend(kind);
        out.extend(data);
        out.extend([0; 4]); // wrong CRC: a decoder would refuse it, the header reader does not care
        out
    };
    let mut ihdr = [4000u32.to_be_bytes(), 3000u32.to_be_bytes()].concat();
    ihdr.extend([8, 6, 0, 0, 0]);
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.extend(chunk(b"IHDR", &ihdr));
    png.extend(chunk(b"iCCP", &[b"p\0\0".as_slice(), &vec![0x78; 3 << 20]].concat()));
    let path = t.file("profile.png", png);
    let started = std::time::Instant::now();
    let p = preview(&path).unwrap();
    assert_eq!((p.width, p.height), (Some(4000), Some(3000)));
    assert!(started.elapsed() < Duration::from_millis(500), "{:?}", started.elapsed());
}
