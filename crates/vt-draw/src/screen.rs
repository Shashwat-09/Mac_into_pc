//! The colours of the screen. Our numbers are sRGB; a screen with a profile of its own shows them too strong or too weak. The browser gives every colour
//! the numbers that look right on that screen, and so does the kit, once, where a window is painted. What `render` draws and what is in an `Image` stays
//! sRGB, so a picture may be taken apart and put together again as often as one likes.
//!
//! As Chromium: only the three primaries of the profile count, the curve is that of sRGB. Measured on the pages; greys stay exactly as they are.
use crate::Colour;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::POINT;
use windows::Win32::Graphics::Gdi::{CreateDCW, DeleteDC, GetMonitorInfoW, MonitorFromPoint, MONITORINFOEXW, MONITOR_DEFAULTTOPRIMARY};
use windows::Win32::UI::ColorSystem::GetICMProfileW;

type M3 = [[f64; 3]; 3];
/// The primaries of sRGB as a profile writes them (XYZ, D50), one row for X, Y and Z.
const SRGB: M3 = [[0.4360747, 0.3850649, 0.1430804], [0.2225045, 0.7168786, 0.0606169], [0.0139322, 0.0971045, 0.7141733]];

/// From sRGB to the screen.
pub(crate) struct Table { m: [[f32; 3]; 3], light: [f32; 256], number: Vec<f32> }
static NOW: Mutex<Option<Arc<Table>>> = Mutex::new(None);
/// Goes up with every change: what was made for the last one is made anew.
static TURN: AtomicU32 = AtomicU32::new(1);

/// For one picture of a window, with the number of the change it belongs to. None: nothing is converted.
pub(crate) fn now() -> Option<Arc<Table>> { NOW.lock().unwrap_or_else(|e| e.into_inner()).clone() }
pub(crate) fn turn() -> u32 { TURN.load(SeqCst) }

/// The profile in this file from now on, or none. All windows of the kit draw themselves anew. False: nothing has changed. A profile that is not made of
/// three primaries, or is sRGB itself, counts as none.
pub fn set_profile(path: Option<&Path>) -> bool {
    let new = path.and_then(|p| std::fs::read(p).ok()).and_then(|b| Table::new(&primaries(&b)?));
    let mut now = NOW.lock().unwrap_or_else(|e| e.into_inner());
    if now.as_ref().map(|t| t.m) == new.as_ref().map(|t| t.m) { return false; }
    *now = new.map(Arc::new);
    TURN.fetch_add(1, SeqCst);
    drop(now);
    crate::window::all_again();
    true
}
/// Reads which profile the primary screen has, a file of a few KB. Once before the first window: from then on the windows of the kit do it again
/// whenever the display changes.
pub fn refresh() -> bool { FOLLOW.store(true, SeqCst); set_profile(of_primary().as_deref()) }
/// The display has changed. Only for a program that asked for the profile at all.
pub(crate) fn again() { if FOLLOW.load(SeqCst) { refresh(); } }
static FOLLOW: AtomicBool = AtomicBool::new(false);

fn of_primary() -> Option<PathBuf> {
    unsafe {
        let mut m = MONITORINFOEXW::default();
        m.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY), &mut m.monitorInfo).ok().ok()?;
        let dc = CreateDCW(w!("DISPLAY"), PCWSTR(m.szDevice.as_ptr()), None, None);
        if dc.is_invalid() { return None; }
        let (mut name, mut n) = ([0u16; 1024], 1024u32);
        let there = GetICMProfileW(dc, &mut n, Some(PWSTR(name.as_mut_ptr()))).as_bool();
        let _ = DeleteDC(dc);
        let end = name.iter().position(|c| *c == 0)?;
        (there && end > 0).then(|| PathBuf::from(String::from_utf16_lossy(&name[..end])))
    }
}

/// Red, green and blue of a profile (ICC), each a column of X, Y and Z.
fn primaries(b: &[u8]) -> Option<M3> {
    let n = |at: usize| Some(u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?));
    if b.get(36..40)? != b"acsp" || b.get(16..20)? != b"RGB " { return None; }
    let find = |name: &[u8; 4]| -> Option<[f64; 3]> {
        let at = (0..n(128)?.min(200) as usize).map(|i| 132 + 12 * i).find(|at| b.get(*at..at + 4) == Some(name))?;
        let from = n(at + 4)? as usize;
        if b.get(from..from + 4)? != b"XYZ " { return None; }
        let v = |i: usize| Some(n(from + 8 + 4 * i)? as i32 as f64 / 65536.);
        Some([v(0)?, v(1)?, v(2)?])
    };
    let (r, g, b) = (find(b"rXYZ")?, find(b"gXYZ")?, find(b"bXYZ")?);
    Some([0, 1, 2].map(|i| [r[i], g[i], b[i]]))
}
fn turned(m: &M3) -> Option<M3> {
    let c = |r: usize, s: usize| { let (a, b, d, e) = ((r + 1) % 3, (r + 2) % 3, (s + 1) % 3, (s + 2) % 3); m[a][d] * m[b][e] - m[a][e] * m[b][d] };
    let det = (0..3).map(|i| m[0][i] * c(0, i)).sum::<f64>();
    if !det.is_finite() || det.abs() < 1e-6 { return None; }
    Some([0, 1, 2].map(|r| [0, 1, 2].map(|s| c(s, r) / det)))
}
fn light(v: f32) -> f32 { if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }
fn number(l: f32) -> f32 { if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1. / 2.4) - 0.055 } }

const STEPS: usize = 4096;
impl Table {
    fn new(p: &M3) -> Option<Table> {
        let back = turned(p)?;
        let m = [0, 1, 2].map(|r| {
            let row = [0, 1, 2].map(|c| (0..3).map(|k| back[r][k] * SRGB[k][c]).sum::<f64>());
            // White is white, whatever the last digits of the profile say.
            let sum = row.iter().sum::<f64>();
            row.map(|v| (v / sum) as f32)
        });
        if m.iter().flatten().any(|v| !v.is_finite()) { return None; }
        let same = m.iter().enumerate().all(|(r, row)| row.iter().enumerate().all(|(c, v)| (v - f32::from(r == c)).abs() < 0.004));
        if same { return None; }
        Some(Table { m, light: std::array::from_fn(|i| light(i as f32 / 255.)), number: (0..=STEPS + 1).map(|i| number((i.min(STEPS)) as f32 / STEPS as f32) * 255.).collect() })
    }
    fn mixed(&self, l: [f32; 3]) -> [f32; 3] { self.m.map(|r| (r[0] * l[0] + r[1] * l[1] + r[2] * l[2]).clamp(0., 1.)) }
    pub fn colour(&self, c: Colour) -> Colour {
        if c.r == c.g && c.g == c.b { return c; }
        let [r, g, b] = self.mixed([c.r, c.g, c.b].map(|v| light(v.clamp(0., 1.)))).map(number);
        Colour { r, g, b, a: c.a }
    }
    /// Red, green, blue of 0 to 255.
    fn one(&self, r: u8, g: u8, b: u8) -> [u8; 3] {
        if r == g && g == b { return [r, g, b]; }
        self.mixed([r, g, b].map(|v| self.light[v as usize])).map(|l| {
            let at = l * STEPS as f32;
            let i = at as usize;
            (self.number[i] + (self.number[i + 1] - self.number[i]) * (at - i as f32) + 0.5) as u8
        })
    }
    /// Premultiplied blue, green, red, alpha.
    pub fn pixels(&self, bits: &mut [u8]) {
        // Beside each other pixels are often the same.
        let mut last = ([0u8; 4], [0u8; 4]);
        for p in bits.as_chunks_mut::<4>().0 {
            if *p != last.0 {
                let a = p[3] as u32;
                let plain = |v: u8| if a == 255 { v } else { ((v as u32 * 255 + a / 2) / a.max(1)).min(255) as u8 };
                let new = if a == 0 || (p[0] == p[1] && p[1] == p[2]) { *p } else {
                    let c = self.one(plain(p[2]), plain(p[1]), plain(p[0]));
                    let by = |v: u8| ((v as u32 * a + 127) / 255) as u8;
                    [by(c[2]), by(c[1]), by(c[0]), p[3]]
                };
                last = (*p, new);
            }
            *p = last.1;
        }
    }
}

/// A colour of sRGB as the screen wants it. The canvas does this by itself: only for what is not drawn with the kit.
pub fn convert(c: Colour) -> Colour { now().map_or(c, |t| t.colour(c)) }
/// The same for premultiplied blue, green, red, alpha.
pub fn convert_pixels(bits: &mut [u8]) { if let Some(t) = now() { t.pixels(bits); } }
/// For a 3D texture: n x n x n colours, red, green, blue, alpha; red goes on with every one, green with every row, blue with every layer. The first
/// is black, the last white. None: nothing has to be converted.
pub fn cube(n: usize) -> Option<Vec<u8>> {
    let (t, n) = (now()?, n.clamp(2, 128));
    let at = |i: usize| i as f32 / (n - 1) as f32;
    Some((0..n * n * n).flat_map(|i| {
        let c = t.colour(Colour { r: at(i % n), g: at(i / n % n), b: at(i / n / n), a: 1. });
        let e = |v: f32| (v * 255.).round() as u8;
        [e(c.r), e(c.g), e(c.b), 255]
    }).collect())
}
