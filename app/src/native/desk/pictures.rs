//! The pictures of the icons: which one an icon needs, and how it comes. As ui/desktop/pictures.js and ui/finder/folders.js: the old one stays until the new
//! one is there, and one that only stands in is asked for again.
use super::{look::Pic, model::TRASH, places::Item};
use crate::native::pics;
use std::collections::HashMap;
use tauri::AppHandle;
use vt_draw::{render, Colour, Image, R};
use vt_files::{places::Places, FileKind};

/// Where a picture comes from. `Icon`: of a program, file or folder; `dir`: it is a folder, "1" or the name of its sign.
#[derive(Clone, Debug, PartialEq)]
pub enum Source { Icon { target: String, dir: Option<String> }, Thumb { path: String, modified: u64 }, Bin(bool) }
/// The first that can be had counts.
#[derive(Clone, Debug, PartialEq)]
pub struct Want { pub first: Source, pub second: Option<Source>, pub size: u32, pub page: bool, /** another icon style */ pub turn: u32 }

/// The signs of places by their path in small letters, so that folders keep theirs when Windows speaks another language.
pub type Signs = HashMap<String, String>;
pub fn learn(p: &Places) -> Signs {
    p.favourites.iter().chain(&p.cloud).chain(&p.drives).map(|p| (p.path.to_lowercase(), p.sign.clone())).collect()
}
const MARKS: [&str; 10] = ["desktop", "documents", "downloads", "pictures", "music", "videos", "apps", "home", "cloud", "people"];
fn by_name(name: &str) -> Option<&'static str> {
    Some(match name.to_lowercase().as_str() {
        "desktop" => "desktop", "documents" => "documents", "downloads" => "downloads", "pictures" | "photos" => "pictures", "music" => "music", "videos" | "movies" => "videos",
        "onedrive" | "google drive" | "dropbox" => "cloud", "applications" | "program files" | "program files (x86)" => "apps", "public" => "people", _ => return None,
    })
}
fn folder(path: &str, name: &str, signs: &Signs) -> Source {
    let low = path.to_lowercase();
    let plain = |target: &str| Source::Icon { target: target.into(), dir: None };
    if low == "mac_into_pc:computer" { return plain(path); }
    let known = if low == "mac_into_pc:network" { Some("network") } else { signs.get(&low).map(String::as_str) };
    if let Some(b) = known.filter(|k| ["drive", "usb", "network"].contains(k)) { return plain(&format!("mac_into_pc:drive:{b}")); }
    let letter = |b: &[u8]| b.len() > 1 && b[0].is_ascii_alphabetic() && b[1] == b':';
    let b = low.as_bytes();
    if letter(b) && matches!(&b[2..], [] | [b'\\']) { return plain(path); }
    let real = (letter(b) && b.get(2) == Some(&b'\\')) || low.starts_with("\\\\");
    let sign = known.filter(|k| MARKS.contains(k)).or_else(|| by_name(name)).unwrap_or("1");
    Source::Icon { target: if real { path.into() } else { "mac_into_pc:folder".into() }, dir: Some(sign.into()) }
}
/// The true pixels of the icon on this screen: any other size is made smaller once more and gets soft.
fn sharp(icon: i32, k: f32) -> u32 { (icon as f32 * k + 0.5).floor().clamp(16., 1024.) as u32 }
/// A picture, a film or a document shows itself; one that is only in the cloud would be loaded for it.
fn shows_itself(e: &Item) -> bool { e.system.is_empty() && matches!(e.kind, FileKind::Image | FileKind::Video | FileKind::Pdf) && !e.online_only }
pub fn want(e: &Item, icon: i32, k: f32, signs: &Signs, full: bool, turn: u32) -> Want {
    let own = || if e.is_dir { folder(&e.path, &e.name, signs) } else { Source::Icon { target: e.path.clone(), dir: None } };
    let (first, second) = if e.path == TRASH { (Source::Bin(full), None) } else if shows_itself(e) { (Source::Thumb { path: e.path.clone(), modified: e.modified }, Some(own())) } else { (own(), None) };
    Want { first, second, size: sharp(icon, k), page: e.kind == FileKind::Pdf, turn }
}

/// What came, and whether it is the last word. `Pic` without an image: nothing.
pub struct Got { pub pic: Pic, pub last: bool }
/// Brings it from the workers of the pictures. `done` runs there.
pub fn fetch(app: &AppHandle, w: Want, done: impl FnOnce(Got) + Send + 'static) {
    let app = app.clone();
    let icon = |app: &AppHandle, target: &str, dir: Option<&str>, size: u32, done: Box<dyn FnOnce(Got) + Send>| pics::icon_later(app, target, size, dir, move |i| {
        let last = i.as_ref().is_some_and(|i| i.last || i.passing);
        done(Got { pic: Pic { image: i.and_then(|i| Image::decode(&i.data)), ..Pic::default() }, last });
    });
    match w.first {
        Source::Icon { target, dir } => icon(&app, &target, dir.as_deref(), w.size, Box::new(done)),
        Source::Bin(full) => pics::later(move || {
            let image = pics::pack(&app, if full { "Trash Full" } else { "Trash Empty" }, w.size).and_then(|b| Image::decode(&b));
            done(Got { pic: Pic { image: Some(image.unwrap_or_else(|| bin(full, w.size))), ..Pic::default() }, last: true });
        }),
        Source::Thumb { path, .. } => pics::later(move || {
            if let Some(i) = pics::thumb(&app, &path, w.size).and_then(|b| Image::decode(&b)) { return done(Got { pic: Pic { image: Some(i), photo: true, page: w.page }, last: true }); }
            match w.second { Some(Source::Icon { target, dir }) => icon(&app, &target, dir.as_deref(), w.size, Box::new(done)), _ => done(Got { pic: Pic::default(), last: true }) }
        }),
    }
}

/// Asked again after so many ms, then every five minutes; one that never came, three times.
const PAUSES: [f64; 3] = [4000., 15000., 60000.];
const REST: f64 = 300000.;
struct Slot { want: Want, tries: usize, due: Option<f64>, there: bool, came: bool }
/// What every icon has or waits for.
#[derive(Default)]
pub struct Shelf { all: HashMap<String, Slot> }
impl Shelf {
    /// The icons that show now with what they need: gives those that have to be fetched.
    pub fn look(&mut self, now: Vec<(String, Want)>) -> Vec<(String, Want)> {
        let is: std::collections::HashSet<&str> = now.iter().map(|w| w.0.as_str()).collect();
        self.all.retain(|p, _| is.contains(p.as_str()));
        let new: Vec<(String, Want)> = now.into_iter().filter(|(p, w)| self.all.get(p).is_none_or(|s| s.want != *w)).collect();
        for (p, w) in &new { let there = self.all.get(p).is_some_and(|s| s.there); self.all.insert(p.clone(), Slot { want: w.clone(), tries: 0, due: None, there, came: false }); }
        new
    }
    /// The file has a new name: its picture goes on with it.
    pub fn renamed(&mut self, old: &str, new: &str) { if let Some(s) = self.all.remove(old) { self.all.insert(new.into(), s); } }
    /// One has come. False: nobody wants it any more, or something better is there.
    pub fn came(&mut self, p: &str, w: &Want, g: &Got, now: f64) -> bool {
        let Some(s) = self.all.get_mut(p).filter(|s| s.want == *w) else { return false };
        let nothing = g.pic.image.is_none();
        s.came = true;
        s.due = (!g.last && (!nothing || s.tries < PAUSES.len())).then(|| now + PAUSES.get(s.tries).copied().unwrap_or(REST));
        let show = !nothing || !s.there;
        s.there |= !nothing;
        show
    }
    /// None of them is on its way for the first time.
    pub fn all_came(&self) -> bool { self.all.values().all(|s| s.came) }
    pub fn due(&self) -> Option<f64> { self.all.values().filter_map(|s| s.due).min_by(f64::total_cmp) }
    pub fn again(&mut self, now: f64) -> Vec<(String, Want)> {
        self.all.iter_mut().filter(|(_, s)| s.due.is_some_and(|d| d <= now)).map(|(p, s)| { s.due = None; s.tries += 1; (p.clone(), s.want.clone()) }).collect()
    }
}

/// The Trash, for when the icon pack has none: ui/desktop/bin.js.
pub fn bin(full: bool, size: u32) -> Image {
    let ring = |rx: f32, ry: f32, y: f32| format!("M{} {y}a{rx} {ry} 0 1 0 {w} 0a{rx} {ry} 0 1 0 -{w} 0z", 64. - rx, w = 2. * rx);
    let (n, h) = (size as f32, |v, a| Colour::hex(v).a(a));
    render(n, n, 1., |c| {
        let r = R::new(0., 0., n, n);
        c.svg(&ring(34., 4., 117.), 128., 128., r, h(0, 0.2));
        c.svg_gradient(&ring(42., 9., 22.), 128., 128., r, (0., 13.), (0., 31.), &[(0., h(0x7d8796, 0.7)), (1., h(0xd5dbe4, 0.7))]);
        if full {
            c.svg("M32 24l12-15 17 7 13-9 11 10 12 7-9 9H41z", 128., 128., r, Colour::WHITE);
            c.svg_line("M44 9l7 14M74 7l-5 17M85 17l-9 8", 128., 128., r, 1.5, Colour::hex(0xc3cad5));
        }
        c.svg_gradient("M22 22c0 5 19 9 42 9s42-4 42-9l-9 86c-1 6-15 10-33 10s-32-4-33-10z", 128., 128., r, (22., 0.), (106., 0.), &[(0., h(0xffffff, 0.78)), (0.5, h(0xe8ecf2, 0.6)), (1., h(0xffffff, 0.84))]);
        c.svg_line("M36 36l6 74M50 38l3 77M64 39v77M78 38l-3 77M92 36l-6 74", 128., 128., r, 2., h(0x8792a3, 0.34));
        c.svg_line(&ring(42., 9., 22.), 128., 128., r, 3., Colour::WHITE);
        c.svg_line(&ring(43.5, 10.5, 22.), 128., 128., r, 1., h(0x8a94a4, 0.5));
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use vt_files::folder::Entry;
    fn item(path: &str, kind: FileKind) -> Item { Item { e: Entry { path: path.into(), name: path.rsplit('\\').next().unwrap().into(), kind, type_name: String::new(), is_dir: kind == FileKind::Folder, size: None, modified: 7, created: 0, hidden: false, online_only: false, tags: vec![] }, system: "" } }
    fn icon(target: &str, dir: Option<&str>) -> Source { Source::Icon { target: target.into(), dir: dir.map(String::from) } }

    #[test]
    fn which_picture_an_icon_has() {
        let signs: Signs = [("d:\\bilder".to_string(), "pictures".to_string()), ("e:\\".into(), "usb".into())].into();
        let w = |i: &Item| want(i, 64, 1.5, &signs, true, 0);
        assert_eq!(w(&item("C:\\d\\a.txt", FileKind::Text)).first, icon("C:\\d\\a.txt", None));
        assert_eq!(w(&item("D:\\Bilder", FileKind::Folder)).first, icon("D:\\Bilder", Some("pictures")), "in another language of Windows");
        assert_eq!(w(&item("C:\\d\\Music", FileKind::Folder)).first, icon("C:\\d\\Music", Some("music")));
        assert_eq!((w(&item("C:\\d\\Box", FileKind::Folder)).first, w(&item("E:\\", FileKind::Folder)).first), (icon("C:\\d\\Box", Some("1")), icon("mac_into_pc:drive:usb", None)));
        assert_eq!((w(&item("mac_into_pc:network", FileKind::Folder)).first, w(&item("mac_into_pc:computer", FileKind::Folder)).first), (icon("mac_into_pc:drive:network", None), icon("mac_into_pc:computer", None)));
        assert_eq!((w(&item(TRASH, FileKind::Folder)).first, w(&item("C:\\d\\a.txt", FileKind::Text)).size), (Source::Bin(true), 96));
        let photo = w(&item("C:\\d\\a.pdf", FileKind::Pdf));
        assert_eq!((photo.first, photo.second, photo.page), (Source::Thumb { path: "C:\\d\\a.pdf".into(), modified: 7 }, Some(icon("C:\\d\\a.pdf", None)), true));
        let mut cloud = item("C:\\d\\a.jpg", FileKind::Image);
        cloud.e.online_only = true;
        assert_eq!(w(&cloud).first, icon("C:\\d\\a.jpg", None), "looking at it would load it");
    }
    #[test]
    fn one_that_stands_in_is_asked_for_again() {
        let mut s = Shelf::default();
        let w = want(&item("C:\\d\\a.exe", FileKind::Other), 64, 1., &Signs::new(), false, 0);
        let is = || vec![("a".to_string(), w.clone())];
        let got = |some: bool, last: bool| Got { pic: Pic { image: some.then(|| Image::from_rgba(1, 1, &[9; 4])), ..Pic::default() }, last };
        assert_eq!((s.look(is()).len(), s.look(is()).len()), (1, 0));
        assert!(s.came("a", &w, &got(true, false), 0.) && s.again(3999.).is_empty() && s.again(4000.).len() == 1);
        assert!(s.came("a", &w, &got(true, false), 4000.) && s.due() == Some(19000.));
        assert_eq!(s.again(19000.).len(), 1);
        assert!(!s.came("a", &w, &got(false, false), 19000.), "the old one stays");
        assert_eq!(s.again(79000.).len(), 1);
        assert!(s.came("a", &w, &got(true, true), 79000.) && s.due().is_none(), "the real one");
        let other = Want { size: 128, ..w.clone() };
        assert_eq!(s.look(vec![("a".into(), other.clone())]).len(), 1);
        assert!(!s.came("a", &w, &got(true, true), 0.), "of the old size");
        assert!(s.look(vec![]).is_empty() && !s.came("a", &other, &got(true, true), 0.));
        // Where nothing comes at all: three times.
        s.look(is());
        for t in [0., 4000., 19000.] { assert!(s.came("a", &w, &got(false, false), t)); s.again(t + 60000.); }
        s.came("a", &w, &got(false, false), 79000.);
        assert_eq!(s.due(), None);
    }
    #[test]
    #[ignore = "writes a picture: DESK_LOOK"]
    fn the_bin() { for full in [true, false] { bin(full, 192).save_png(format!("{}/bin-{full}-ours.png", std::env::var("DESK_LOOK").unwrap())).unwrap(); } }
}
