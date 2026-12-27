//! Mac-like mouse pointers of our own drawing, for this session only. Nothing is written into the user's settings:
//! signing out, or `restore`, brings the user's own back.
use crate::shot::Pixels;
use crate::sys;
use std::path::{Path, PathBuf};
use windows::core::{w, PCWSTR};
use windows::Win32::Graphics::Gdi::{CreateBitmap, CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPV5HEADER, BI_BITFIELDS, DIB_RGB_COLORS};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ};
use windows::Win32::UI::Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW};
use windows::Win32::UI::WindowsAndMessaging::*;

// ---------------------------------------------------------------- drawing
// One unit is a 32nd of the pointer. Everything is measured by its distance to the edge, so every size has smooth edges.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pointer { Arrow, Text, Hand, Cross, Move, NwSe, NeSw, WestEast, NorthSouth, No, Up, Wait, Starting }

pub const ALL: [Pointer; 13] = [
    Pointer::Arrow, Pointer::Text, Pointer::Hand, Pointer::Cross, Pointer::Move, Pointer::NwSe, Pointer::NeSw,
    Pointer::WestEast, Pointer::NorthSouth, Pointer::No, Pointer::Up, Pointer::Wait, Pointer::Starting,
];
/// Pictures of a pointer that moves.
pub const FRAMES: u32 = 30;
/// How long each is shown, in 60ths of a second.
const BEAT: u32 = 2;

type P = (f32, f32);

#[derive(Clone)]
enum Part {
    /// A closed outline and how round its corners are.
    Area(Vec<P>, f32),
    /// A line with round ends, and half its width.
    Line(P, P, f32),
    /// Centre, radius, half the width.
    Ring(P, f32, f32),
}

fn to_line(p: P, a: P, b: P) -> f32 {
    let (dx, dy, px, py) = (b.0 - a.0, b.1 - a.1, p.0 - a.0, p.1 - a.1);
    let len = dx * dx + dy * dy;
    let t = if len > 0.0 { ((px * dx + py * dy) / len).clamp(0.0, 1.0) } else { 0.0 };
    (px - t * dx).hypot(py - t * dy)
}

impl Part {
    /// Below zero inside.
    fn distance(&self, p: P) -> f32 {
        match self {
            Part::Line(a, b, half) => to_line(p, *a, *b) - half,
            Part::Ring(c, r, half) => ((p.0 - c.0).hypot(p.1 - c.1) - r).abs() - half,
            Part::Area(points, round) => {
                let (mut near, mut inside) = (f32::MAX, false);
                for (i, &a) in points.iter().enumerate() {
                    let b = points[(i + 1) % points.len()];
                    near = near.min(to_line(p, a, b));
                    if (a.1 > p.1) != (b.1 > p.1) && p.0 < (b.0 - a.0) * (p.1 - a.1) / (b.1 - a.1) + a.0 { inside = !inside; }
                }
                (if inside { -near } else { near }) - round
            }
        }
    }
    /// Around the middle of the picture.
    fn turned(&self, degrees: f32) -> Part {
        let (s, c) = degrees.to_radians().sin_cos();
        let t = |p: P| { let (x, y) = (p.0 - 16.0, p.1 - 16.0); (16.0 + x * c - y * s, 16.0 + x * s + y * c) };
        match self {
            Part::Area(points, round) => Part::Area(points.iter().map(|&p| t(p)).collect(), *round),
            Part::Line(a, b, half) => Part::Line(t(*a), t(*b), *half),
            Part::Ring(c, r, half) => Part::Ring(t(*c), *r, *half),
        }
    }
}

/// An outline whose corners would lie at `points` if they were sharp, rounded by `round`.
fn area(points: &[P], round: f32) -> Part {
    let n = points.len();
    let turn: f32 = (0..n).map(|i| { let (a, b) = (points[i], points[(i + 1) % n]); a.0 * b.1 - b.0 * a.1 }).sum::<f32>().signum();
    // Each side moves inwards; the new corner is where two of them meet.
    let side = |i: usize| {
        let (a, b) = (points[i % n], points[(i + 1) % n]);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let (nx, ny) = (-(b.1 - a.1) / len * turn, (b.0 - a.0) / len * turn);
        (nx, ny, nx * a.0 + ny * a.1 + round)
    };
    let corner = |i: usize| {
        let ((a, b, c), (d, e, f)) = (side(i + n - 1), side(i));
        let k = a * e - b * d;
        ((c * e - b * f) / k, (a * f - c * d) / k)
    };
    Part::Area((0..n).map(corner).collect(), round)
}

struct Layer { parts: Vec<Part>, grow: f32, colour: [f32; 3] }
/// `light`: centre, radius and half the width of the ring that waits.
struct Drawing { layers: Vec<Layer>, light: Option<(P, f32, f32)>, hot: P }

const BLACK: [f32; 3] = [0.0; 3];
const WHITE: [f32; 3] = [1.0; 3];
const EDGE: f32 = 1.5;
const TIP: P = (4.0, 4.0);

/// Black with a white edge.
fn dark(parts: Vec<Part>, edge: f32) -> Vec<Layer> {
    vec![Layer { parts: parts.clone(), grow: edge, colour: WHITE }, Layer { parts, grow: 0.0, colour: BLACK }]
}

fn arrow() -> Vec<Part> {
    // The same on both sides of a line 22.5 degrees off the vertical; both sides are 16.2 long.
    vec![area(&[TIP, (15.46, 15.46), (10.2, 15.46), (13.0, 22.25), (10.5, 23.27), (7.7, 16.5), (4.0, 20.2)], 0.4)]
}

fn head(tip: f32, base: f32, wide: f32) -> Part { area(&[(tip, 16.0), (base, 16.0 - wide), (base, 16.0 + wide)], 0.35) }

/// Two heads and a shaft, lying.
fn both_ways() -> Vec<Part> { vec![head(4.4, 10.6, 5.0), head(27.6, 21.4, 5.0), Part::Line((10.0, 16.0), (22.0, 16.0), 1.15)] }

/// The middle of a line that is sharp at `u` pixels a unit, and half its width.
fn sharp(width: f32, u: f32) -> (f32, f32) {
    let px = (width * u).round().max(1.0);
    let middle = (16.0 * u).floor() + if px as u32 % 2 == 1 { 0.5 } else { 0.0 };
    (middle / u, px / 2.0 / u)
}

fn bow(from: P, by: P, to: P, half: f32) -> impl Iterator<Item = Part> {
    let at = move |t: f32| {
        let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
        (a * from.0 + b * by.0 + c * to.0, a * from.1 + b * by.1 + c * to.1)
    };
    (0..8).map(move |i| Part::Line(at(i as f32 / 8.0), at((i + 1) as f32 / 8.0), half))
}

/// `u`: pixels a unit.
fn draw(what: Pointer, u: f32) -> Drawing {
    let still = |layers, hot| Drawing { layers, light: None, hot };
    let centre = (16.0, 16.0);
    match what {
        Pointer::Arrow => still(dark(arrow(), EDGE), TIP),
        Pointer::Text => {
            let (m, half) = sharp(1.25, u);
            let mut parts = vec![Part::Line((m, 9.0), (m, 23.0), half)];
            for (y, way) in [(9.6, -1.0), (22.4, 1.0)] {
                for side in [-1.0, 1.0] { parts.extend(bow((m, y), (m, y + 2.1 * way), (m + 3.2 * side, y + 2.1 * way), half)); }
            }
            still(dark(parts, 1.0), (m, 16.0))
        }
        Pointer::Cross => {
            let (m, half) = sharp(1.25, u);
            still(dark(vec![Part::Line((m, m - 8.5), (m, m + 8.5), half), Part::Line((m - 8.5, m), (m + 8.5, m), half)], 1.0), (m, m))
        }
        Pointer::Hand => {
            let hand = vec![
                Part::Line((12.6, 6.7), (12.6, 18.0), 1.75),
                Part::Line((16.2, 13.0), (16.2, 18.0), 1.8),
                Part::Line((19.7, 13.7), (19.7, 19.0), 1.75),
                Part::Line((22.9, 15.2), (22.9, 19.8), 1.55),
                Part::Line((8.3, 16.9), (12.4, 22.0), 1.7),
                area(&[(10.85, 15.6), (24.45, 16.6), (24.45, 20.6), (22.3, 26.0), (13.4, 26.0), (10.6, 21.6)], 1.2),
            ];
            let between = |x: f32, from: f32| Part::Line((x, from), (x, 17.9), 0.42);
            still(vec![
                Layer { parts: hand.clone(), grow: 1.15, colour: BLACK },
                Layer { parts: hand, grow: 0.0, colour: WHITE },
                Layer { parts: vec![between(14.4, 13.2), between(18.0, 13.6), between(21.4, 14.8)], grow: 0.0, colour: BLACK },
            ], (12.6, 5.6))
        }
        Pointer::Move => {
            let one = [head(3.6, 8.4, 3.9), Part::Line((8.0, 16.0), (16.0, 16.0), 1.05)];
            let parts = [0.0, 90.0, 180.0, 270.0].iter().flat_map(|&d| one.iter().map(move |p| p.turned(d))).collect();
            still(dark(parts, 1.35), centre)
        }
        Pointer::WestEast | Pointer::NorthSouth | Pointer::NwSe | Pointer::NeSw => {
            let turn = match what { Pointer::NorthSouth => 90.0, Pointer::NwSe => 45.0, Pointer::NeSw => -45.0, _ => 0.0 };
            still(dark(both_ways().iter().map(|p| p.turned(turn)).collect(), 1.35), centre)
        }
        Pointer::Up => {
            let parts = vec![area(&[(16.0, 4.0), (21.6, 10.9), (10.4, 10.9)], 0.35), Part::Line((16.0, 10.0), (16.0, 23.5), 1.5)];
            still(dark(parts, EDGE), (16.0, 4.5))
        }
        Pointer::No => {
            let (c, r) = ((21.5, 21.5), 4.5);
            let k = r * std::f32::consts::FRAC_1_SQRT_2;
            let mut layers = dark(arrow(), EDGE);
            layers.push(Layer { parts: vec![Part::Line(c, c, r + 0.8)], grow: 1.3, colour: WHITE });
            layers.push(Layer { parts: vec![Part::Ring(c, r, 0.8), Part::Line((c.0 - k, c.1 - k), (c.0 + k, c.1 + k), 0.75)], grow: 0.0, colour: BLACK });
            still(layers, TIP)
        }
        Pointer::Wait => {
            let ring = (centre, 7.8, 1.9);
            Drawing { layers: vec![Layer { parts: vec![Part::Ring(ring.0, ring.1, ring.2)], grow: 0.9, colour: WHITE }], light: Some(ring), hot: centre }
        }
        Pointer::Starting => {
            let ring = ((22.4, 21.6), 4.2, 1.25);
            let mut layers = dark(arrow(), EDGE);
            layers.push(Layer { parts: vec![Part::Ring(ring.0, ring.1, ring.2)], grow: 0.8, colour: WHITE });
            Drawing { layers, light: Some(ring), hot: TIP }
        }
    }
}

/// How bright the ring is at `angle`, a part of a turn, while the light is at `at`: a tail behind it, a short rise before it.
fn glow(angle: f32, at: f32) -> f32 {
    let behind = (at - angle).rem_euclid(1.0);
    if behind > 0.93 { (behind - 0.93) / 0.07 } else { (1.0 - behind / 0.6).max(0.0).powf(1.8) }
}

/// Straight alpha, not premultiplied: Windows takes them so. `frame`: only for the two that move.
pub fn picture(what: Pointer, size: u32, frame: u32) -> Pixels {
    let u = size as f32 / 32.0;
    let d = draw(what, u);
    let nearest = |parts: &[Part], p: P| parts.iter().map(|q| q.distance(p)).fold(f32::MAX, f32::min);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let p = ((x as f32 + 0.5) / u, (y as f32 + 0.5) / u);
            // Colour times alpha, and alpha.
            let mut sum = [0f32; 4];
            let mut put = |colour: [f32; 3], a: f32| {
                for (s, c) in sum.iter_mut().zip(colour.into_iter().chain([1.0])) { *s = c * a + *s * (1.0 - a); }
            };
            // A soft shadow of the whole, a little below it.
            let out = d.layers.iter().map(|l| nearest(&l.parts, (p.0, p.1 - 0.7)) - l.grow).fold(f32::MAX, f32::min);
            let s = ((1.7 - out) / 2.6).clamp(0.0, 1.0);
            put(BLACK, 0.34 * s * s * (3.0 - 2.0 * s));
            let cover = |distance: f32| (0.5 - distance * u).clamp(0.0, 1.0);
            for l in &d.layers { put(l.colour, cover(nearest(&l.parts, p) - l.grow)); }
            if let Some((c, r, half)) = d.light {
                let angle = (p.0 - c.0).atan2(c.1 - p.1) / std::f32::consts::TAU;
                let g = 0.38 + 0.60 * glow(angle.rem_euclid(1.0), (frame % FRAMES) as f32 / FRAMES as f32);
                put([g, g, g + 0.012], cover(Part::Ring(c, r, half).distance(p)));
            }
            let a = sum[3];
            rgba.extend([sum[0], sum[1], sum[2]].map(|c| if a > 0.0 { (c / a * 255.0).round() as u8 } else { 0 }));
            rgba.push((a * 255.0).round() as u8);
        }
    }
    Pixels { w: size, h: size, rgba }
}

/// The pixel that points.
pub fn hot_spot(what: Pointer, size: u32) -> (u32, u32) {
    let u = size as f32 / 32.0;
    let hot = draw(what, u).hot;
    ((hot.0 * u).floor() as u32, (hot.1 * u).floor() as u32)
}

// ---------------------------------------------------------------- as Windows wants it

fn cursor(p: &Pixels, (x, y): (u32, u32)) -> Result<HCURSOR, String> {
    let failed = |e: windows::core::Error| format!("a pointer could not be made: {e}");
    let head = BITMAPV5HEADER {
        bV5Size: size_of::<BITMAPV5HEADER>() as u32,
        bV5Width: p.w as i32,
        bV5Height: -(p.h as i32), // from the top
        bV5Planes: 1,
        bV5BitCount: 32,
        bV5Compression: BI_BITFIELDS,
        bV5RedMask: 0x00FF_0000,
        bV5GreenMask: 0x0000_FF00,
        bV5BlueMask: 0x0000_00FF,
        bV5AlphaMask: 0xFF00_0000,
        ..Default::default()
    };
    unsafe {
        let mut bits = std::ptr::null_mut();
        let colour = CreateDIBSection(None, (&raw const head).cast::<BITMAPINFO>(), DIB_RGB_COLORS, &mut bits, None, 0).map_err(failed)?;
        std::ptr::copy_nonoverlapping(bgra(p).as_ptr(), bits.cast::<u8>(), p.rgba.len());
        let mask = CreateBitmap(p.w as i32, p.h as i32, 1, 1, Some(mask(p, 2).as_ptr().cast()));
        let info = ICONINFO { fIcon: false.into(), xHotspot: x, yHotspot: y, hbmMask: mask, hbmColor: colour };
        let made = CreateIconIndirect(&info).map(|i| HCURSOR(i.0)).map_err(failed);
        let _ = DeleteObject(colour.into());
        let _ = DeleteObject(mask.into());
        made
    }
}

fn bgra(p: &Pixels) -> Vec<u8> { p.rgba.as_chunks::<4>().0.iter().flat_map(|c| [c[2], c[1], c[0], c[3]]).collect() }

/// One bit a pixel, set where nothing is; each line is filled up to a multiple of `line` bytes.
fn mask(p: &Pixels, line: usize) -> Vec<u8> {
    let bytes = (p.w as usize).div_ceil(8).next_multiple_of(line);
    let mut out = vec![0u8; bytes * p.h as usize];
    for (i, c) in p.rgba.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % p.w as usize, i / p.w as usize);
        if c[3] < 128 { out[y * bytes + x / 8] |= 0x80 >> (x % 8); }
    }
    out
}

/// A .cur file with one picture.
fn cur_file(p: &Pixels, (x, y): (u32, u32)) -> Vec<u8> {
    let from_below = |rows: &[u8]| rows.chunks(rows.len() / p.h as usize).rev().flatten().copied().collect::<Vec<u8>>();
    let (colour, mask) = (from_below(&bgra(p)), from_below(&mask(p, 4)));
    let mut out = Vec::new();
    for n in [0u16, 2, 1] { out.extend(n.to_le_bytes()); }
    out.extend([p.w as u8, p.h as u8, 0, 0]); // 256 is written as 0
    for n in [x as u16, y as u16] { out.extend(n.to_le_bytes()); }
    // Size and place of the picture, then its BITMAPINFOHEADER: twice as high, for the mask.
    for n in [40 + colour.len() as u32 + mask.len() as u32, 22, 40, p.w, p.h * 2] { out.extend(n.to_le_bytes()); }
    for n in [1u16, 32] { out.extend(n.to_le_bytes()); }
    out.extend([0u8; 24]);
    out.extend(colour);
    out.extend(mask);
    out
}

/// A .ani file: RIFF, with a .cur in each `icon` chunk.
fn ani_file(what: Pointer, size: u32) -> Vec<u8> {
    let chunk = |name: &[u8; 4], data: &[u8]| {
        let mut c = name.to_vec();
        c.extend((data.len() as u32).to_le_bytes());
        c.extend(data);
        if data.len() % 2 == 1 { c.push(0); }
        c
    };
    // Size, pictures, steps, four that count only for raw pictures, beat, 1: the pictures are .cur files.
    let head: Vec<u8> = [36u32, FRAMES, FRAMES, 0, 0, 0, 0, BEAT, 1].iter().flat_map(|n| n.to_le_bytes()).collect();
    let hot = hot_spot(what, size);
    let mut frames = b"fram".to_vec();
    for f in 0..FRAMES { frames.extend(chunk(b"icon", &cur_file(&picture(what, size, f), hot))); }
    let mut body = b"ACON".to_vec();
    body.extend(chunk(b"anih", &head));
    body.extend(chunk(b"LIST", &frames));
    chunk(b"RIFF", &body)
}

/// Windows takes a pointer that moves from a file. LoadImage and not LoadCursorFromFile: that one would shrink it to 32.
fn moving(dir: &Path, what: Pointer, size: u32) -> Result<HCURSOR, String> {
    let file = dir.join(format!("{what:?}-{size}.ani").to_lowercase());
    std::fs::create_dir_all(dir).and_then(|_| std::fs::write(&file, ani_file(what, size))).map_err(|e| format!("{}: {e}", file.display()))?;
    let path = sys::wide(&file.to_string_lossy());
    let made = unsafe { LoadImageW(None, PCWSTR(path.as_ptr()), IMAGE_CURSOR, size as i32, size as i32, LR_LOADFROMFILE) };
    made.map(|h| HCURSOR(h.0)).map_err(|e| format!("{}: {e}", file.display()))
}

fn make(what: Pointer, size: u32, dir: Option<&Path>) -> Result<HCURSOR, String> {
    if let (Pointer::Wait | Pointer::Starting, Some(dir)) = (what, dir) {
        if let Ok(c) = moving(dir, what, size) { return Ok(c); }
    }
    cursor(&picture(what, size, 4), hot_spot(what, size))
}

fn id(what: Pointer) -> SYSTEM_CURSOR_ID {
    match what {
        Pointer::Arrow => OCR_NORMAL,
        Pointer::Text => OCR_IBEAM,
        Pointer::Hand => OCR_HAND,
        Pointer::Cross => OCR_CROSS,
        Pointer::Move => OCR_SIZEALL,
        Pointer::NwSe => OCR_SIZENWSE,
        Pointer::NeSw => OCR_SIZENESW,
        Pointer::WestEast => OCR_SIZEWE,
        Pointer::NorthSouth => OCR_SIZENS,
        Pointer::No => OCR_NO,
        Pointer::Up => OCR_UP,
        Pointer::Wait => OCR_WAIT,
        Pointer::Starting => OCR_APPSTARTING,
    }
}

// ---------------------------------------------------------------- what the user has chosen in Windows

fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut n, mut len) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some((&raw mut n).cast()), Some(&mut len)) }.is_ok().then_some(n)
}

/// `base`: the size in the settings of Windows, 32 at first and 256 at most.
fn size_for(scale: f64, base: u32) -> u32 {
    let want = scale.clamp(1.0, 5.0) * base.clamp(32, 256) as f64;
    if want >= 104.0 { return (want.round() as u32).min(256); }
    // The nearest, and of two as near the larger one.
    [32u32, 48, 64].into_iter().zip([48u32, 64, 96]).find(|(a, b)| want < (a + b) as f64 / 2.0).map_or(96, |p| p.0)
}

/// Pixels of a pointer at this scale and the size the user has set.
pub fn size(scale: f64) -> u32 { size_for(scale, number(w!("Control Panel\\Cursors"), w!("CursorBaseSize")).unwrap_or(32)) }

/// The user has pointers from somewhere else, for example a Mac set: those are wanted, ours are only for the plain ones of Windows.
fn own_set() -> bool {
    let (mut text, mut len) = ([0u16; 1024], 2048u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Control Panel\\Cursors"), w!("Arrow"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut len)) };
    let arrow = String::from_utf16_lossy(&text).trim_end_matches('\0').to_string();
    read.is_ok() && not_of_windows(&arrow, &std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into())) && Path::new(&arrow).is_file()
}
/// Plain is only the white arrow of Windows, in any of its sizes. Its black and inverted ones and the sets in folders of their own
/// were chosen by somebody.
fn not_of_windows(arrow: &str, windows: &str) -> bool {
    let tidy = |s: &str| s.trim().to_lowercase().replace('/', "\\");
    let (arrow, windows) = (tidy(arrow), tidy(windows));
    if arrow.is_empty() { return false; }
    let windows = windows.trim_end_matches('\\');
    let inside = ["%systemroot%", "%windir%", windows].iter().find_map(|w| arrow.strip_prefix(w)).and_then(|a| a.strip_prefix("\\cursors\\"));
    !inside.is_some_and(|name| !name.contains('\\') && name.starts_with("aero_arrow") && name.ends_with(".cur"))
}

/// Not in high contrast, not over a set the user chose, and not when the user has a black, inverted or coloured pointer from the accessibility settings.
pub fn allowed() -> bool {
    let mut hc = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    let read = unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, Some((&raw mut hc).cast()), Default::default()) }.is_ok();
    let contrast = read && hc.dwFlags.0 & HCF_HIGHCONTRASTON.0 != 0;
    may(contrast, number(w!("Software\\Microsoft\\Accessibility"), w!("CursorType"))) && !own_set()
}
/// `kind`: 0 is the usual white one, and most PCs have no value at all.
fn may(contrast: bool, kind: Option<u32>) -> bool { !contrast && kind.unwrap_or(0) == 0 }

// ---------------------------------------------------------------- on and off

/// While it lives, the pointers are ours. Dropping it puts the user's own back.
pub struct Pointers { dir: Option<PathBuf> }
impl Pointers {
    /// Once more: Windows puts its own back when the screen or the theme changes.
    pub fn again(&self, scale: f64) -> Result<(), String> { set_all(self.dir.as_deref(), size(scale)) }
}
impl Drop for Pointers {
    fn drop(&mut self) { restore(); }
}

/// Without moving pictures: those need a folder.
pub fn start(scale: f64) -> Result<Pointers, String> { start_in(None, scale) }

/// `dir`: a folder of ours for the two pointers that move.
pub fn start_in(dir: Option<&Path>, scale: f64) -> Result<Pointers, String> {
    if !allowed() { return Err("Your own pointers stay as they are.".into()); }
    let on = Pointers { dir: dir.map(Path::to_path_buf) }; // first: an error halfway puts everything back
    on.again(scale)?;
    Ok(on)
}

fn set_all(dir: Option<&Path>, size: u32) -> Result<(), String> {
    // All are made before the first is set, so that nobody sees half of them.
    let mut made = Vec::new();
    for what in ALL {
        match make(what, size, dir) {
            Ok(c) => made.push((what, c)),
            Err(e) => {
                for (_, c) in made { let _ = unsafe { DestroyCursor(c) }; }
                return Err(e);
            }
        }
    }
    let mut failed = None;
    for (what, c) in made {
        // Windows owns the pointer from here on; when it refuses, it is still ours.
        if let Err(e) = unsafe { SetSystemCursor(c, id(what)) } {
            let _ = unsafe { DestroyCursor(c) };
            failed = Some(format!("Windows did not take the pointer {what:?}: {e}"));
        }
    }
    failed.map_or(Ok(()), Err)
}

/// The user's own pointers again, whatever happened before.
pub fn restore() {
    let _ = unsafe { SystemParametersInfoW(SPI_SETCURSORS, 0, None, Default::default()) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Graphics::Gdi::{CreateCompatibleDC, DeleteDC, SelectObject, BITMAPINFOHEADER};

    const SIZES: [u32; 4] = [32, 48, 64, 96];
    fn at(p: &Pixels, x: u32, y: u32) -> [u8; 4] { p.rgba.as_chunks::<4>().0[(y * p.w + x) as usize] }

    #[test]
    fn a_set_the_user_chose_stays() {
        let of_the_user = |a: &str| not_of_windows(a, "C:\\Windows");
        for a in ["", " ", "C:\\WINDOWS\\cursors\\aero_arrow.cur", "%SystemRoot%\\cursors\\aero_arrow.cur", "%windir%\\Cursors\\aero_arrow_xl.cur", "c:/windows/cursors/aero_arrow_l.cur"] {
            assert!(!of_the_user(a), "{a}");
        }
        for a in [
            "C:\\Users\\me\\Themes\\mac\\arrow.cur",
            "C:\\Windows\\Cursors\\Mac\\aero_arrow.cur",
            "C:\\Windows\\Cursors\\Mac\\arrow.cur",
            "C:\\Windows\\Cursors\\arrow_r.cur",
            "%SystemRoot%\\cursors\\arrow_i.cur",
            "C:\\Windows\\aero_arrow.cur",
            "C:\\WindowsX\\Cursors\\aero_arrow.cur",
            "C:\\Windows\\CursorsX\\aero_arrow.cur",
            "D:\\aero_arrow.cur",
        ] {
            assert!(of_the_user(a), "{a}");
        }
        assert!(!not_of_windows("D:\\Win\\Cursors\\aero_arrow.cur", "D:\\Win\\"));
    }

    #[test]
    fn the_size_follows_the_scale_and_the_user() {
        let s = |k| size_for(k, 32);
        assert_eq!([s(1.0), s(1.25), s(1.5), s(1.75), s(2.0), s(2.5), s(3.0)], [32, 48, 48, 64, 64, 96, 96]);
        assert_eq!((size_for(1.0, 48), size_for(1.5, 64), size_for(2.0, 256), size_for(0.0, 0)), (48, 96, 256, 32));
        assert_eq!(size_for(1.5, 96), 144, "larger than our four sizes");
    }

    #[test]
    fn off_for_an_accessibility_pointer_and_in_high_contrast() {
        assert!(may(false, None) && may(false, Some(0)));
        assert!(!may(true, None) && !may(false, Some(1)) && !may(false, Some(6)));
    }

    #[test]
    fn every_pointer_points_at_itself_and_stays_inside() {
        for what in ALL {
            for size in SIZES {
                let p = picture(what, size, 0);
                let (x, y) = hot_spot(what, size);
                assert!(x < size && y < size, "{what:?} {size}");
                if what != Pointer::Wait { assert!(at(&p, x, y)[3] > 150, "{what:?} {size}: nothing at its hot spot"); }
                for i in 0..size {
                    for (a, b) in [(i, 0), (i, size - 1), (0, i), (size - 1, i)] { assert!(at(&p, a, b)[3] < 40, "{what:?} {size} is cut off at {a},{b}"); }
                }
            }
        }
    }

    #[test]
    fn the_hot_spots_are_where_one_points() {
        assert_eq!((hot_spot(Pointer::Arrow, 32), hot_spot(Pointer::Arrow, 48), hot_spot(Pointer::Arrow, 96)), ((4, 4), (6, 6), (12, 12)));
        assert_eq!((hot_spot(Pointer::WestEast, 64), hot_spot(Pointer::Wait, 48)), ((32, 32), (24, 24)));
        let (x, y) = hot_spot(Pointer::Hand, 64);
        assert!(y < 14 && x > 20 && x < 30, "at the tip of the finger");
    }

    #[test]
    fn no_hard_edges() {
        for what in ALL {
            for size in SIZES {
                let p = picture(what, size, 0);
                let soft = p.rgba.as_chunks::<4>().0.iter().filter(|c| c[3] > 0 && c[3] < 255).count();
                assert!(soft > size as usize, "{what:?} {size}: {soft}");
                // Even a straight edge has the shadow beside it: nothing steps from solid to nothing.
                for y in 0..size {
                    for x in 1..size {
                        let (a, b) = (at(&p, x - 1, y)[3], at(&p, x, y)[3]);
                        assert!(a.abs_diff(b) < 250, "{what:?} {size} at {x},{y}: {a} {b}");
                    }
                }
            }
        }
    }

    #[test]
    fn the_light_goes_round_and_nothing_else_moves() {
        assert!(picture(Pointer::Wait, 48, 0).rgba != picture(Pointer::Wait, 48, 15).rgba);
        assert!(picture(Pointer::Wait, 48, 0).rgba == picture(Pointer::Wait, 48, FRAMES).rgba);
        assert!(picture(Pointer::Arrow, 48, 0).rgba == picture(Pointer::Arrow, 48, 15).rgba);
    }

    fn info(c: HCURSOR) -> ICONINFO {
        let mut i = ICONINFO::default();
        unsafe {
            GetIconInfo(HICON(c.0), &mut i).unwrap();
            let _ = DeleteObject(i.hbmColor.into());
            let _ = DeleteObject(i.hbmMask.into());
        }
        i
    }

    /// Only made and thrown away: none of these is ever set.
    #[test]
    fn windows_takes_them_with_their_hot_spots() {
        let dir = std::env::temp_dir().join(format!("mac_into_pc-test-cursor-{}", std::process::id()));
        for size in SIZES {
            for what in ALL {
                let c = cursor(&picture(what, size, 0), hot_spot(what, size)).unwrap();
                let i = info(c);
                assert!(!i.fIcon.as_bool() && (i.xHotspot, i.yHotspot) == hot_spot(what, size), "{what:?} {size}");
                unsafe { DestroyCursor(c).unwrap() };
            }
            for what in [Pointer::Wait, Pointer::Starting] {
                let c = moving(&dir, what, size).unwrap();
                let i = info(c);
                assert_eq!((i.xHotspot, i.yHotspot), hot_spot(what, size), "{what:?} {size} from a file");
                // Drawing a step that is not there fails: this one really has all its pictures.
                unsafe {
                    let dc = CreateCompatibleDC(None);
                    assert!(DrawIconEx(dc, 0, 0, HICON(c.0), 0, 0, FRAMES - 1, None, DI_NORMAL).is_ok());
                    assert!(DrawIconEx(dc, 0, 0, HICON(c.0), 0, 0, FRAMES, None, DI_NORMAL).is_err());
                    let _ = DeleteDC(dc);
                    DestroyCursor(c).unwrap();
                }
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn windows_reads_the_alpha_as_straight() {
        let half = Pixels { w: 32, h: 32, rgba: [255, 255, 255, 128].repeat(32 * 32) };
        let c = cursor(&half, (0, 0)).unwrap();
        unsafe {
            let head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: 32, biHeight: -32, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
            let mut bits = std::ptr::null_mut();
            let dc = CreateCompatibleDC(None);
            let map = CreateDIBSection(Some(dc), &head, DIB_RGB_COLORS, &mut bits, None, 0).unwrap();
            let old = SelectObject(dc, map.into());
            DrawIconEx(dc, 0, 0, HICON(c.0), 32, 32, 0, None, DI_NORMAL).unwrap();
            let grey = *bits.cast::<u8>().add(4 * (16 * 32 + 16));
            SelectObject(dc, old);
            let _ = DeleteObject(map.into());
            let _ = DeleteDC(dc);
            DestroyCursor(c).unwrap();
            assert!((126..=130).contains(&grey), "half white over black gave {grey}");
        }
    }
}
