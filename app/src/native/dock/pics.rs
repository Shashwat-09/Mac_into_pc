//! The pictures of the icons: "icons" of ui/dock.js. Each is there twice. The one for the row at rest is asked for in exactly the pixels it has on the
//! screen and stands on whole ones: nothing shrinks it. The other one is as large as it gets under the pointer.
use std::{collections::HashMap, sync::Arc};
use tauri::AppHandle;
use vt_draw::{render, Colour, Image, R};
use vt_files::FileKind;

use super::{core::{Choice, Dock, Kind, APPS, BIN, DATE}, faces::{self, Face, Look}, geo::{round, AIR}};
use crate::native::pics;

/// The size to ask an icon for when it is `css` wide.
pub fn sharp(css: f64, k: f64) -> u32 { round(css * k).clamp(16., 1024.) as u32 }

/// at, w: where the small one lies on the tile, css px. k: how wide the picture is in tiles, dx, dy: how far aside.
#[derive(Clone)]
pub struct Pic { pub rest: Image, pub at: (f64, f64), pub w: f64, pub grown: Option<Image>, pub k: f64, pub dx: f64, pub dy: f64 }

/// How a picture has to lie so that its tile is exactly as large as a tile of the dock. A finished icon has its tile at 103 of 128; a picture without
/// that shape is measured. None when there is nothing to see.
fn fit(i: &Image, tiles: bool) -> Option<(f64, f64, f64)> {
    const N: i32 = 128;
    let small = i.scaled(N as u32, N as u32);
    let (mut l, mut r, mut t, mut b, mut seen) = (N, -1, N, -1, false);
    for (n, p) in small.bits().as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (n as i32 % N, n as i32 / N);
        seen |= p[3] > 24;
        if p[3] > 110 { l = l.min(x); r = r.max(x); t = t.min(y); b = y; }
    }
    if !seen { return None; }
    let n = N as f64;
    let side = (r - l + 1).max(b - t + 1) as f64 / n;
    let (mut k, mut dx, mut dy) = (AIR, 0., 0.);
    // Smaller than a tile: a tile of clear glass, of which only the sign is solid. Unless the settings want no tiles at all.
    if side > 0.8 || (side > 0. && side < 0.76 && !tiles) { k = (1. / side).min(1.6); dx = 0.5 - (l + r + 1) as f64 / 2. / n; dy = 0.5 - (t + b + 1) as f64 / 2. / n; }
    if (k / AIR - 1.).abs() < 0.02 { return Some((AIR, 0., 0.)); } // finished: what is left is the error of measuring
    Some((k, dx, dy))
}

/// s, big: a tile at rest and at its largest; k: the scale; wide: a folder is a little wider than a tile; grows: the large one is needed too.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size { pub s: f64, pub big: f64, pub k: f64, pub wide: f64, pub grows: bool, pub tiles: bool }
/// Gets both pictures. `get`: a picture so many pixels wide.
pub fn dress(z: &Size, get: &mut dyn FnMut(u32) -> Option<Image>) -> Option<Pic> {
    let first = sharp(z.s * AIR * z.wide, z.k);
    let mut rest = get(first)?;
    let (k, dx, dy) = fit(&rest, z.tiles)?;
    let k = k * z.wide;
    let n = sharp(z.s * k, z.k);
    // It fills more or less of its field than a finished icon: once more, in the size that it really gets.
    if n != first { rest = get(n).unwrap_or(rest); }
    let grown = if z.grows { get(sharp(z.big * k, z.k)) } else { None };
    Some(Pic { at: lies(z, n, dx, dy), w: n as f64 / z.k, rest, grown, k, dx: dx * k, dy: dy * k })
}
fn lies(z: &Size, n: u32, dx: f64, dy: f64) -> (f64, f64) {
    let at = |d: f64| round((round(z.s * z.k) - n as f64) / 2. + d * n as f64 - 0.25) / z.k;
    (at(dx), at(dy))
}
/// One of our own drawings, in both sizes.
fn own(z: &Size, f: &Face, l: &Look) -> Pic {
    let side = |css: f64| round(css * z.k * z.wide).max(1.) as u32;
    made(z, &|css| faces::picture(f, l, side(css), z.k as f32))
}
/// `make`: the picture for a tile so wide, with `faces::margin` around it.
fn made(z: &Size, make: &dyn Fn(f64) -> Image) -> Pic {
    let rest = make(z.s);
    let n = rest.w();
    let side = round(z.s * z.k * z.wide).max(1.) as u32;
    Pic { at: (round((round(z.s * z.k) - n as f64) / 2. - 0.25) / z.k, round((round(z.s * z.k) - n as f64) / 2. - 0.25) / z.k), w: n as f64 / z.k, k: n as f64 / side as f64 * z.wide, dx: 0., dy: 0., grown: z.grows.then(|| make(z.big)), rest }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Source { Icon(String), Folder { target: String, sign: String }, Pack(&'static str) }
impl Source {
    fn get(&self, app: &AppHandle, n: u32, last: &mut bool) -> Option<Image> {
        let i = match self {
            Source::Icon(t) => pics::icon_of(app, t, n, None),
            Source::Folder { target, sign } => pics::icon_of(app, target, n, Some(sign)),
            Source::Pack(name) => return Image::decode(&pics::pack(app, name, n)?),
        }?;
        *last &= i.last;
        Image::decode(&i.data)
    }
}
/// Signs of the folders everybody has, by their names: ui/finder/folders.js.
fn sign(name: &str) -> &'static str {
    match name.to_lowercase().as_str() {
        "desktop" => "desktop", "documents" => "documents", "downloads" => "downloads", "pictures" | "photos" => "pictures", "music" => "music", "videos" | "movies" => "videos",
        "onedrive" | "google drive" | "dropbox" => "cloud", "applications" | "program files" | "program files (x86)" => "apps", "public" => "people", _ => "1",
    }
}
fn folder(path: &str, name: &str) -> Source {
    let b = path.as_bytes();
    let drive = b.first().is_some_and(u8::is_ascii_alphabetic) && matches!(&b[1..], [b':'] | [b':', b'\\']);
    if drive { return Source::Icon(path.into()); }
    let real = path.starts_with("\\\\") || (b.len() > 2 && b[1] == b':' && b[2] == b'\\');
    Source::Folder { target: if real { path.into() } else { "mac_into_pc:folder".into() }, sign: sign(name).into() }
}

/// One of the newest files, as a small sheet: its picture in both sizes. photo: it fills the sheet, else it is an icon on it.
#[derive(Clone)]
pub struct Photo { photo: bool, rest: Option<Image>, grown: Option<Image>, dir: bool }
const PLAIN: f64 = 0.06;
const FULL: f64 = 0.02;
/// From a worker: the pictures of up to three files, the newest first.
pub fn photos(app: &AppHandle, z: &Size, files: &[vt_files::Item]) -> Vec<Photo> {
    let snap = |v: f64| round(v * z.k) / z.k;
    files.iter().take(3).map(|f| {
        let photo = matches!(f.kind, FileKind::Image | FileKind::Video | FileKind::Pdf);
        let inner = |s: f64, photo: bool| snap(s * 0.76) - 2. * snap(s * if photo { FULL } else { PLAIN });
        // A picture fills the sheet, so its longer side is larger than the sheet.
        let thumb = |s: f64| if photo { pics::thumb(app, &f.path, sharp(inner(s, true) * 1.4, z.k)).and_then(|b| Image::decode(&b)) } else { None };
        let icon = |s: f64| pics::icon(app, &f.path, sharp(inner(s, photo), z.k)).and_then(|b| Image::decode(&b));
        let large = |f: &dyn Fn(f64) -> Option<Image>| if z.grows { f(z.big) } else { None };
        match thumb(z.s) {
            Some(rest) => Photo { photo, rest: Some(rest), grown: large(&thumb), dir: f.is_dir },
            None => Photo { photo, rest: icon(z.s), grown: large(&icon), dir: f.is_dir },
        }
    }).collect()
}
/// The newest files, one behind the other: `.photo` of dock.css.
fn pile(z: &Size, all: &[Photo], large: bool) -> Image {
    let em = if large { z.big } else { z.s };
    let k = z.k as f32;
    let side = round(em * z.k) as u32;
    let m = faces::margin(side) as f32 / k;
    let n = (side + 2 * faces::margin(side)) as f32 / k;
    let snap = |v: f64| (round(v * em * z.k) / z.k) as f32;
    render(n, n, k, |c| {
        let em = em as f32;
        let r = R::new(m + snap(0.12), m + snap(0.16), snap(0.76), snap(0.8));
        for (i, p) in all.iter().enumerate().rev() {
            let (up, size) = [(0., 1.), (0.075, 0.9), (0.145, 0.8)][i.min(2)];
            c.save();
            c.translate(0., -up * em);
            c.zoom(size, r.mid().0, r.mid().1);
            c.shadow(r, 0.07 * em, 0.05 * em, 0.02 * em, Colour::BLACK.a(0.32));
            c.stroke_out(r, 0.07 * em, 0.5, Colour::BLACK.a(0.16));
            c.fill(r, 0.07 * em, Colour::WHITE);
            let inner = r.inset(snap(if p.photo { FULL } else { PLAIN }));
            match if large { p.grown.as_ref().or(p.rest.as_ref()) } else { p.rest.as_ref() } {
                Some(i) if i.w() > 0 && i.h() > 0 => {
                    let (kw, kh) = (inner.w / i.w() as f32, inner.h / i.h() as f32);
                    let z = if p.photo { kw.max(kh) } else { kw.min(kh) };
                    let (w, h) = (i.w() as f32 * z, i.h() as f32 * z);
                    let whole = R::new(inner.x + (inner.w - w) / 2., if p.photo { inner.y + (inner.h - h) / 2. } else { inner.y }, w, h);
                    if p.photo { c.image_window(i, whole, inner, 0.055 * em, 1.); } else { c.image(i, whole, 1.); }
                }
                _ => c.symbol(if p.dir { "folder" } else { "file" }, 0.4 * em, inner.mid().0, inner.mid().1, Colour::hex(0x6b6b70)),
            }
            c.restore();
        }
    })
}

/// After so many ms an icon that only stands in is asked for again, then every five minutes; one that never came, three times.
const PAUSES: [f64; 3] = [4000., 15000., 60000.];
const REST: f64 = 300_000.;

struct Slot { key: String, pic: Option<Arc<Pic>>, tries: usize, due: Option<f64> }
/// An icon that is wanted from a worker.
#[derive(Clone, Debug)]
pub struct Want { pub id: String, pub key: String, pub from: Source, pub size: Size }
/// All icons of the row. `turn`: changes with every setting that changes icons.
#[derive(Default)]
pub struct Icons { all: HashMap<String, Slot>, piles: HashMap<String, (String, Vec<Photo>)>, pub turn: u64, pub shutters: HashMap<String, (String, Arc<Pic>)>, dim: Option<(Arc<Pic>, Arc<Pic>)> }

impl Icons {
    pub fn size(d: &Dock, folder: bool, tiles: bool) -> Size { Size { s: d.g.s, big: d.g.big, k: d.g.k, wide: if folder { 1.1 } else { 1. }, grows: d.grows(), tiles } }
    /// Looks through the row: what is not there, or has another size or style than before, is drawn now or wanted from a worker.
    pub fn look(&mut self, d: &Dock, l: &Look, today: &Face, tiles: bool) -> Vec<Want> {
        let mut out = vec![];
        if d.g.w <= 0. { return out; }
        self.all.retain(|id, _| d.item(id).is_some());
        self.piles.retain(|id, _| d.item(id).is_some());
        for i in &d.items {
            let (id, e) = (&i.e.id, &i.e);
            let z = Icons::size(d, e.kind == Kind::Folder, tiles);
            let plain = Size { wide: 1., ..z };
            let sizes = format!("{} {} {} {} {}", sharp(z.s * AIR * z.wide, z.k), z.s, z.k, z.grows, self.turn);
            let stack = e.kind == Kind::Folder && d.choice(Choice::Shows, &e.target) == "stack";
            let drawn = if id == DATE { Some(today.clone()) } else if id == APPS { Some(Face::Apps) } else if id == BIN { Some(Face::Bin { full: d.bin.unwrap_or(0) > 0 }) } else if e.kind == Kind::Folder { Some(Face::Folder) } else { None };
            let (key, from) = match self.piles.get(id).filter(|p| stack && !p.1.is_empty()) {
                Some((k, _)) => (format!("pile {k} {sizes}"), None),
                None if id == DATE => (format!("{today:?} {l:?} {sizes}"), None),
                None => {
                    let from = if id == APPS { Source::Pack("Launch Pad") } else if id == BIN { Source::Pack(if d.bin.unwrap_or(0) > 0 { "Trash Full" } else { "Trash Empty" }) } else if e.kind == Kind::Folder { folder(&e.target, &e.name) } else { Source::Icon(e.target.clone()) };
                    (format!("{from:?} {l:?} {sizes}"), Some(from))
                }
            };
            if self.all.get(id).is_some_and(|s| s.key == key) { continue; }
            let was = self.all.remove(id).and_then(|s| s.pic);
            let pic = match (&from, drawn) {
                (None, None) | (None, Some(Face::Folder)) => { let p = &self.piles[id].1; let large = made(&plain, &|css| pile(&plain, p, css != plain.s)); Some(Arc::new(large)) }
                // Until it is there, and where there is none, our own drawing stands in its place; what was there before stays meanwhile.
                (Some(Source::Pack(_)), Some(f)) => Some(Arc::new(own(&z, &f, l))),
                (Some(_), Some(f)) if was.is_none() => Some(Arc::new(own(&z, &f, l))),
                (None, Some(f)) => Some(Arc::new(own(&z, &f, l))),
                _ => was,
            };
            self.all.insert(id.clone(), Slot { key: key.clone(), pic, tries: 0, due: None });
            if let Some(from) = from { out.push(Want { id: id.clone(), key, from, size: z }); }
        }
        out
    }
    /// A worker has answered. `last`: false while it only stands in.
    pub fn came(&mut self, d: &Dock, w: &Want, got: Option<Pic>, last: bool, l: &Look, now: f64) -> bool {
        let Some(s) = self.all.get_mut(&w.id).filter(|s| s.key == w.key) else { return false };
        let failed = got.is_none();
        match got {
            Some(p) => s.pic = Some(Arc::new(p)),
            None if s.pic.is_none() || matches!(w.from, Source::Folder { .. }) => {
                let Some(e) = d.item(&w.id).map(|i| &i.e) else { return false };
                s.pic = Some(Arc::new(own(&w.size, &if e.kind == Kind::Folder { Face::Folder } else { Face::Letter(e.name.clone()) }, l)));
            }
            None => {}
        }
        // The pack answers at once and for good.
        let again = !last || (failed && !matches!(w.from, Source::Pack(_)));
        s.due = (again && (!failed || s.tries < PAUSES.len())).then(|| now + PAUSES.get(s.tries).copied().unwrap_or(REST));
        s.tries += 1;
        true
    }
    /// Those whose time has come to be asked for again.
    pub fn again(&mut self, d: &Dock, now: f64, tiles: bool) -> Vec<Want> {
        let mut out = vec![];
        for (id, s) in self.all.iter_mut().filter(|(_, s)| s.due.is_some_and(|t| t <= now)) {
            s.due = None;
            let Some(e) = d.item(id).map(|i| &i.e) else { continue };
            let from = if e.kind == Kind::Folder { folder(&e.target, &e.name) } else { Source::Icon(e.target.clone()) };
            out.push(Want { id: id.clone(), key: s.key.clone(), from, size: Icons::size(d, e.kind == Kind::Folder, tiles) });
        }
        out
    }
    pub fn next(&self) -> Option<f64> { self.all.values().filter_map(|s| s.due).reduce(f64::min) }
    /// The newest files of a folder. False: the same as before.
    pub fn piled(&mut self, id: &str, key: String, all: Vec<Photo>) { self.piles.insert(id.into(), (key, all)); }
    pub fn pile_key(&self, id: &str) -> Option<&str> { self.piles.get(id).map(|p| p.0.as_str()) }
    pub fn pic(&self, id: &str) -> Option<Arc<Pic>> { self.all.get(id)?.pic.clone() }
    /// The same darker, while it is pressed.
    pub fn dark(&mut self, id: &str) -> Option<Arc<Pic>> {
        let p = self.pic(id)?;
        if let Some((of, dim)) = &self.dim { if Arc::ptr_eq(of, &p) { return Some(dim.clone()); } }
        let less = |i: &Image| Image::from_bgra(i.w(), i.h(), i.bits().as_chunks::<4>().0.iter().flat_map(|p| { let m = |v: u8| (v as f32 * 0.58 + 0.5) as u8; [m(p[0]), m(p[1]), m(p[2]), p[3]] }).collect());
        let dim = Arc::new(Pic { rest: less(&p.rest), grown: p.grown.as_ref().map(less), ..(*p).clone() });
        self.dim = Some((p, dim.clone()));
        Some(dim)
    }
    pub fn light(&mut self) { self.dim = None; }
    /// The tile with an arrow of an open folder.
    pub fn shutter(&mut self, d: &Dock, id: &str, ink: Colour, thin: bool, l: &Look) {
        let z = Icons::size(d, false, true);
        let key = format!("{ink:?} {thin} {z:?}");
        if self.shutters.get(id).is_some_and(|s| s.0 == key) { return; }
        self.shutters.insert(id.into(), (key, Arc::new(own(&z, &Face::Shutter { ink, thin }, l))));
    }
    /// Bytes of all pictures, for the tests.
    #[cfg(test)]
    pub fn bytes(&self) -> usize { self.all.values().filter_map(|s| s.pic.as_ref()).map(|p| p.rest.bits().len() + p.grown.as_ref().map_or(0, |g| g.bits().len())).sum() }
}

/// On a worker: both pictures of an icon.
pub fn fetch(app: &AppHandle, w: &Want) -> (Option<Pic>, bool) {
    let mut last = true;
    let got = dress(&w.size, &mut |n| w.from.get(app, n, &mut last));
    (got, last)
}

#[cfg(test)]
mod tests {
    use super::*;
    const Z: Size = Size { s: 65. / 1.5, big: 104. / 1.5, k: 1.5, wide: 1., grows: true, tiles: true };
    /// A square of `side` in 128, `at` from the left and the top.
    fn square(n: u32, side: u32, at: u32) -> Image {
        let rgba: Vec<u8> = (0..n * n).flat_map(|i| { let (x, y) = (i % n * 128 / n, i / n * 128 / n); if (at..at + side).contains(&x) && (at..at + side).contains(&y) { [200, 90, 40, 255] } else { [0; 4] } }).collect();
        Image::from_rgba(n, n, &rgba)
    }

    #[test]
    fn a_finished_icon_gets_its_own_pixels() {
        let mut asked = vec![];
        let p = dress(&Z, &mut |n| { asked.push(n); Some(square(n, 103, 12)) }).unwrap();
        assert_eq!(asked, [81, 129]); // at rest once, and once as large as it gets
        // The page: 54 css px wide, 5.33 to the left of the tile and above it.
        assert!((p.w - 54.).abs() < 1e-9 && (p.at.0 + 5.3333).abs() < 0.001 && p.at.0 == p.at.1 && (p.k - AIR).abs() < 1e-9 && p.dx == 0.);
    }
    #[test]
    fn a_picture_of_another_shape_is_measured_and_asked_for_again() {
        let mut asked = vec![];
        let p = dress(&Z, &mut |n| { asked.push(n); Some(square(n, 120, 4)) }).unwrap();
        assert!(asked.len() == 3 && asked[1] < asked[0], "{asked:?}");
        assert!((p.k - 128. / 120.).abs() < 0.02 && p.w < 54.);
        assert!(dress(&Z, &mut |n| Some(Image::from_rgba(n, n, &[]))).is_none(), "nothing to see");
        // A small sign without a tile: larger only when the settings want no tiles.
        let k = |tiles| dress(&Size { tiles, ..Z }, &mut |n| Some(square(n, 90, 19))).unwrap().k;
        assert!((k(true) - AIR).abs() < 1e-9 && k(false) > 1.35);
    }
    #[test]
    fn folders_and_their_signs() {
        assert_eq!(folder("C:\\Users\\me\\Downloads", "Downloads"), Source::Folder { target: "C:\\Users\\me\\Downloads".into(), sign: "downloads".into() });
        assert_eq!(folder("D:\\", "Data"), Source::Icon("D:\\".into()));
        assert_eq!(folder("shell:x", "Some"), Source::Folder { target: "mac_into_pc:folder".into(), sign: "1".into() });
    }
    #[test]
    fn a_pile_is_as_large_as_a_tile() {
        let photo = |photo| Photo { photo, rest: Some(square(60, 128, 0)), grown: None, dir: false };
        let p = made(&Z, &|css| pile(&Z, &[photo(true), photo(false), Photo { rest: None, ..photo(false) }], css != Z.s));
        assert_eq!((p.rest.w(), p.grown.as_ref().unwrap().w()), (65 + 18, 104 + 28));
        assert!(p.rest.pixel(41, 50)[3] == 255 && p.rest.pixel(41, 2)[3] < 40);
        assert!((p.at.0 * 1.5 + 9.).abs() < 0.01);
    }
}
