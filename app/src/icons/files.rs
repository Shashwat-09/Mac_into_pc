//! Files, folders and drives as on a Mac: a white sheet for every type of file, our folder, three drives.
//!
//! The type decides, not the file: a sheet is drawn once for each ending and app. What is on the network or only in the cloud is never opened.
use super::*;
use std::fs;

// ---------- lines ----------
type Line = Vec<[f32; 2]>;

/// The commands of a path with their numbers: "M6 30c0-6.6" gives M [6, 30] and c [0, -6.6].
fn steps(d: &str) -> Vec<(char, Vec<f32>)> {
    let mut all: Vec<(char, Vec<f32>)> = Vec::new();
    let mut word = String::new();
    for c in d.chars().chain([' ']) {
        let ends = c.is_ascii_alphabetic() || matches!(c, ' ' | ',' | '-') || c == '.' && word.contains('.');
        if ends && !word.is_empty() {
            if let (Some(s), Ok(v)) = (all.last_mut(), word.parse()) { s.1.push(v); }
            word.clear();
        }
        if c.is_ascii_alphabetic() { all.push((c, Vec::new())); } else if !matches!(c, ' ' | ',') { word.push(c); }
    }
    all
}

/// Points on an arc of a circle, as SVG describes it.
fn arc(from: [f32; 2], to: [f32; 2], r: f32, large: bool, sweep: bool) -> Line {
    use std::f32::consts::TAU;
    let e = [(from[0] - to[0]) / 2.0, (from[1] - to[1]) / 2.0];
    let half = (e[0] * e[0] + e[1] * e[1]).max(1e-6);
    let k = ((r * r - half).max(0.0) / half).sqrt() * if large != sweep { 1.0 } else { -1.0 };
    let mid = [(from[0] + to[0]) / 2.0 + k * e[1], (from[1] + to[1]) / 2.0 - k * e[0]];
    let angle = |p: [f32; 2]| (p[1] - mid[1]).atan2(p[0] - mid[0]);
    let (start, mut turn) = (angle(from), angle(to) - angle(from));
    if sweep && turn < 0.0 { turn += TAU; } else if !sweep && turn > 0.0 { turn -= TAU; }
    let r = r.max(half.sqrt());
    (1..=16).map(|i| { let a = start + turn * i as f32 / 16.0; [mid[0] + r * a.cos(), mid[1] + r * a.sin()] }).collect()
}

fn path(d: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut at = [0.0f32; 2];
    // The point a curve came from last: a smooth one goes on in the same direction.
    let mut bend: Option<[f32; 2]> = None;
    for (c, v) in steps(d) {
        let what = c.to_ascii_lowercase();
        let size = match what { 'm' | 'l' => 2, 'h' | 'v' => 1, 'c' => 6, 's' => 4, 'a' => 7, _ => 0 };
        if size == 0 {
            if let Some(l) = out.last_mut() { at = l[0]; l.push(at); }
            bend = None;
            continue;
        }
        for (i, a) in v.chunks_exact(size).enumerate() {
            let from = if c.is_ascii_lowercase() { at } else { [0.0; 2] };
            let p = |i: usize| [from[0] + a[i], from[1] + a[i + 1]];
            if what == 'm' && i == 0 { at = p(0); out.push(vec![at]); continue; }
            let new: Line = match what {
                'h' => vec![[from[0] + a[0], at[1]]],
                'v' => vec![[at[0], from[1] + a[0]]],
                'c' | 's' => (1..=16).map(|i| {
                    let first = bend.map_or(at, |b| [2.0 * at[0] - b[0], 2.0 * at[1] - b[1]]);
                    let (t, q) = (i as f32 / 16.0, if what == 'c' { [at, p(0), p(2), p(4)] } else { [at, first, p(0), p(2)] });
                    let w = [(1.0 - t).powi(3), 3.0 * t * (1.0 - t).powi(2), 3.0 * t * t * (1.0 - t), t.powi(3)];
                    [0, 1].map(|k| (0..4).map(|j| q[j][k] * w[j]).sum())
                }).collect(),
                'a' => arc(at, p(5), a[0], a[3] != 0.0, a[4] != 0.0),
                _ => vec![p(0)],
            };
            bend = match what { 'c' => Some(p(2)), 's' => Some(p(0)), _ => None };
            at = new[new.len() - 1];
            if let Some(l) = out.last_mut() { l.extend(new); }
        }
    }
    out
}

/// The lines of a drawing in the small part of SVG that we use: path (M L H V C S A Z), rect, circle, ellipse.
fn lines(svg: &str) -> Vec<Line> {
    let attr = |tag: &str, name: &str| -> Option<String> { Some(tag.split_once(&format!(" {name}=\""))?.1.split('"').next()?.to_string()) };
    let mut out = Vec::new();
    for tag in svg.split('<').skip(1) {
        let n = |name: &str| attr(tag, name).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        match tag.split(' ').next().unwrap_or("") {
            "path" => out.extend(path(&attr(tag, "d").unwrap_or_default())),
            "rect" => {
                let (x, y, w, h, r) = (n("x"), n("y"), n("width"), n("height"), n("rx"));
                out.extend(path(&format!("M{} {y}H{}a{r} {r} 0 0 1 {r} {r}V{}a{r} {r} 0 0 1 {} {r}H{}a{r} {r} 0 0 1 {} {}V{}a{r} {r} 0 0 1 {r} {}z", x + r, x + w - r, y + h - r, -r, x + r, -r, -r, y + r, -r)));
            }
            "circle" | "ellipse" => {
                let (rx, ry) = if tag.starts_with('c') { (n("r"), n("r")) } else { (n("rx"), n("ry")) };
                out.push((0..=40).map(|i| { let a = i as f32 * std::f32::consts::TAU / 40.0; [n("cx") + rx * a.cos(), n("cy") + ry * a.sin()] }).collect());
            }
            _ => {}
        }
    }
    out
}

/// How far each pixel is from the lines, below zero inside of them; far away only that it is far. `k`, `x`, `y`: size and place on the canvas.
fn distance(lines: &[Line], (k, x, y): (f32, f32, f32), reach: f32) -> Vec<f32> {
    let lines: Vec<Line> = lines.iter().map(|l| l.iter().map(|p| [p[0] * k + x, p[1] * k + y]).collect()).collect();
    let mut out = vec![1000.0f32; N * N];
    let span = |a: f32, b: f32| (a.min(b) - reach - 1.0).clamp(0.0, N as f32) as usize..(a.max(b) + reach + 1.0).clamp(0.0, N as f32) as usize;
    for s in lines.iter().flat_map(|l| l.windows(2)) {
        let (a, b) = (s[0], s[1]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let len = (d[0] * d[0] + d[1] * d[1]).max(1e-9);
        for py in span(a[1], b[1]) {
            for px in span(a[0], b[0]) {
                let q = [px as f32 + 0.5 - a[0], py as f32 + 0.5 - a[1]];
                let t = ((q[0] * d[0] + q[1] * d[1]) / len).clamp(0.0, 1.0);
                let o = &mut out[py * N + px];
                *o = o.min((q[0] - t * d[0]).hypot(q[1] - t * d[1]));
            }
        }
    }
    for row in 0..N {
        let mid = row as f32 + 0.5;
        let mut cuts: Vec<(f32, i32)> = lines.iter().flat_map(|l| l.windows(2)).filter(|s| (s[0][1] <= mid) != (s[1][1] <= mid))
            .map(|s| (s[0][0] + (mid - s[0][1]) / (s[1][1] - s[0][1]) * (s[1][0] - s[0][0]), if s[1][1] > s[0][1] { 1 } else { -1 })).collect();
        cuts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut turns, mut next) = (0, 0);
        for px in 0..N {
            while next < cuts.len() && cuts[next].0 <= px as f32 + 0.5 { turns += cuts[next].1; next += 1; }
            if turns != 0 { out[row * N + px] *= -1.0; }
        }
    }
    out
}
fn filled(svg: &str, at: (f32, f32, f32)) -> Vec<f32> { distance(&lines(svg), at, 1.0).into_iter().map(|d| (0.5 - d).clamp(0.0, 1.0)).collect() }
fn drawn(svg: &str, at: (f32, f32, f32), width: f32) -> Vec<f32> { distance(&lines(svg), at, width / 2.0 + 1.0).into_iter().map(|d| (width / 2.0 + 0.5 - d.abs()).clamp(0.0, 1.0)).collect() }

fn lay(c: &mut Canvas, cover: &[f32], paint: impl Fn(usize) -> Px) {
    for (i, (p, a)) in c.iter_mut().zip(cover).enumerate() { if *a > 0.0 { *p = over(times(paint(i), *a), *p); } }
}
/// The shadow of a shape, `by` lower.
fn soft(cover: &[f32], by: usize, r: usize) -> Vec<f32> {
    let mut out: Vec<f32> = (0..N * N).map(|i| if i >= by * N { cover[i - by * N] } else { 0.0 }).collect();
    for _ in 0..2 {
        for stride in [1, N] {
            let old = out.clone();
            for (i, s) in out.iter_mut().enumerate() {
                let place = if stride == 1 { i % N } else { i / N };
                *s = (place.saturating_sub(r)..=(place + r).min(N - 1)).map(|p| old[i + p * stride - place * stride]).sum::<f32>() / (2 * r + 1) as f32;
            }
        }
    }
    out
}
fn colour(v: u32) -> [f32; 3] { [16, 8, 0].map(|s| (v >> s & 255) as f32 / 255.0) }
/// A colour between stops, by place.
fn blend(stops: &[(f32, u32)], t: f32) -> [f32; 3] {
    let i = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1).max(1);
    let (a, b) = (stops[i - 1], stops[i]);
    mix(colour(a.1), colour(b.1), ((t - a.0) / (b.0 - a.0)).clamp(0.0, 1.0))
}
/// A picture over the canvas, its upper left corner at `x`, `y`.
fn put(c: &mut Canvas, img: &RgbaImage, x: i64, y: i64) {
    for (px, py, p) in premultiplied(img.clone()).enumerate_pixels() {
        let (x, y) = (x + px as i64, y + py as i64);
        if (0..N as i64).contains(&x) && (0..N as i64).contains(&y) { let q = &mut c[y as usize * N + x as usize]; *q = over(p.0.map(|v| v as f32 / 255.0), *q); }
    }
}
/// The part `b` of an icon, its longer side `side`, around a point.
fn put_icon(c: &mut Canvas, img: &RgbaImage, b: Area, side: f32, (x, y): (f32, f32)) {
    let k = side / b.2.max(b.3) as f32;
    let (w, h) = ((b.2 as f32 * k).round().max(1.0), (b.3 as f32 * k).round().max(1.0));
    let mut small = imageops::resize(&premultiplied(imageops::crop_imm(img, b.0, b.1, b.2, b.3).to_image()), w as u32, h as u32, FilterType::Lanczos3);
    for p in small.pixels_mut() {
        let a = p.0[3] as u32;
        for v in &mut p.0[..3] { *v = ((*v as u32).min(a) * 255).checked_div(a).unwrap_or(0) as u8; }
    }
    put(c, &small, (x - w / 2.0).round() as i64, (y - h / 2.0).round() as i64);
}

/// Words in the font of Windows, `cap` pixels from their foot to the top of a capital: width, height and how much of each pixel they cover.
/// Those that are too wide get smaller and a little narrower, never cut.
fn letters(text: &str, cap: f32, widest: f32) -> Option<(usize, usize, Vec<f32>)> {
    use windows::{core::w, Win32::{Foundation::COLORREF, Graphics::Gdi::*}};
    const EM: i32 = 160;
    const WIDE: i32 = 1100;
    const HIGH: i32 = 240;
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut metrics = TEXTMETRICW::default();
    let mut grey = image::GrayImage::new(WIDE as u32, HIGH as u32);
    unsafe {
        let dc = CreateCompatibleDC(None);
        if dc.is_invalid() { return None; }
        let head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: WIDE, biHeight: -HIGH, biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let map = CreateDIBSection(Some(dc), &head, DIB_RGB_COLORS, &mut bits, None, 0);
        let font = CreateFontW(-EM, 0, 0, 0, 600, 0, 0, 0, DEFAULT_CHARSET, OUT_TT_PRECIS, CLIP_DEFAULT_PRECIS, ANTIALIASED_QUALITY, 0, w!("Segoe UI"));
        if let (Ok(map), false) = (&map, bits.is_null()) {
            let old = (SelectObject(dc, (*map).into()), SelectObject(dc, font.into()));
            SetBkMode(dc, TRANSPARENT);
            SetTextColor(dc, COLORREF(0xFF_FFFF));
            let _ = TextOutW(dc, 20, 0, &units);
            let _ = GetTextMetricsW(dc, &mut metrics);
            let _ = GdiFlush();
            let from = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), (WIDE * HIGH) as usize);
            for (to, p) in grey.pixels_mut().zip(from) { to.0[0] = p[1]; }
            SelectObject(dc, old.1);
            SelectObject(dc, old.0);
        }
        let _ = DeleteObject(font.into());
        if let Ok(map) = map { let _ = DeleteObject(map.into()); }
        let _ = DeleteDC(dc);
    }
    let used = |x: &u32| (0..HIGH as u32).any(|y| grey.get_pixel(*x, y).0[0] > 20);
    let (left, right) = ((0..WIDE as u32).find(used)?, (0..WIDE as u32).rev().find(used)?);
    // A capital is 0.7 of the size of the font; a tenth more on both sides for tails.
    let (em, high) = (EM as f32, EM as f32 * 0.9);
    let top = (metrics.tmAscent as f32 - em * 0.8).max(0.0) as u32;
    let k = cap / (em * 0.7);
    let less = (widest / (k * (right - left + 1) as f32)).min(1.0);
    let (k, high_k) = (k * less, k * less.powf(0.6));
    let part = imageops::crop_imm(&grey, left, top, right - left + 1, (high as u32).min(HIGH as u32 - top)).to_image();
    let small = imageops::resize(&part, ((part.width() as f32 * k).round() as u32).max(1), ((high * high_k).round() as u32).max(1), FilterType::Triangle);
    Some((small.width() as usize, small.height() as usize, small.pixels().map(|p| p.0[0] as f32 / 255.0).collect()))
}

// ---------- the sheet ----------
/// What stands on the sheet of a type that no app is known for: name, colour, width of its lines, lines, filled parts (on a field of 96), endings.
type Sign = (&'static str, u32, f32, &'static str, &'static str, &'static [&'static str]);
const SIGNS: &[Sign] = &[
    ("text", 0x848d9d, 0.0, "", r#"<rect x="8" y="12" width="80" height="9" rx="4.5"/><rect x="8" y="33" width="80" height="9" rx="4.5"/><rect x="8" y="54" width="80" height="9" rx="4.5"/><rect x="8" y="75" width="50" height="9" rx="4.5"/>"#,
        &["txt", "md", "log", "rtf", "ini", "cfg", "conf", "doc", "docx", "docm", "odt", "pages", "tex", "nfo", "srt", "epub"]),
    ("code", 0x5b63d6, 10.0, r#"<path d="M28 24L6 48l22 24M68 24l22 24-22 24M56 16L40 80"/>"#, "",
        &["rs", "js", "mjs", "cjs", "ts", "tsx", "jsx", "py", "c", "h", "cpp", "hpp", "cc", "cs", "java", "kt", "go", "rb", "php", "sh", "ps1", "bat", "cmd", "sql", "html", "htm", "css", "scss", "json", "jsonc", "xml", "yaml", "yml", "toml", "lua", "swift", "vue", "svelte", "reg", "vbs"]),
    ("table", 0x2c9f5e, 7.0, r#"<rect x="8" y="16" width="80" height="64" rx="9"/><path d="M8 38h80M8 59h80M35 38v42M62 38v42"/>"#, r#"<rect x="8" y="16" width="80" height="22" rx="8"/>"#, &["csv", "tsv", "xls", "xlsx", "xlsm", "ods", "numbers", "db", "sqlite"]),
    ("slides", 0xd6722a, 7.0, r#"<rect x="8" y="12" width="80" height="56" rx="9"/><path d="M48 68v16M30 86h36"/>"#, r#"<rect x="26" y="40" width="10" height="16" rx="2"/><rect x="43" y="32" width="10" height="24" rx="2"/><rect x="60" y="24" width="10" height="32" rx="2"/>"#, &["ppt", "pptx", "pptm", "odp"]),
    ("archive", 0x858a95, 7.0, r#"<rect x="35" y="58" width="26" height="32" rx="9"/>"#, r#"<rect x="33" y="2" width="15" height="8" rx="2"/><rect x="48" y="10" width="15" height="8" rx="2"/><rect x="33" y="18" width="15" height="8" rx="2"/><rect x="48" y="26" width="15" height="8" rx="2"/><rect x="33" y="34" width="15" height="8" rx="2"/><rect x="48" y="42" width="15" height="8" rx="2"/><rect x="44" y="50" width="8" height="24" rx="3"/>"#,
        &["zip", "7z", "rar", "tar", "gz", "tgz", "bz2", "xz", "zst", "cab", "jar"]),
    ("sound", 0xf2506f, 9.0, r#"<path d="M36 74V22l42-9v51M36 31l42-9"/>"#, r#"<ellipse cx="26" cy="76" rx="14" ry="11"/><ellipse cx="68" cy="66" rx="14" ry="11"/>"#, &["mp3", "wav", "flac", "m4a", "aac", "ogg", "oga", "opus", "wma", "aif", "aiff", "mid", "midi"]),
    ("font", 0x555a66, 9.0, r#"<path d="M6 78L28 18l22 60M13 60h30M88 44v35"/><circle cx="72" cy="62" r="16"/>"#, "", &["ttf", "otf", "ttc", "woff", "woff2", "fon"]),
    ("picture", 0x2892d6, 7.0, r#"<rect x="8" y="16" width="80" height="64" rx="10"/><path d="M12 71l24-25 17 17 11-11 21 21"/>"#, r#"<circle cx="66" cy="36" r="7"/>"#, &["png", "jpg", "jpeg", "jfif", "gif", "webp", "bmp", "svg", "avif", "ico", "tif", "tiff", "heic", "heif", "psd", "ai", "raw"]),
    ("film", 0x7d5ce6, 7.0, r#"<rect x="8" y="18" width="80" height="60" rx="13"/>"#, r#"<path d="M39 32l28 16-28 16z"/>"#, &["mp4", "webm", "mov", "m4v", "mkv", "avi", "wmv", "mpg", "mpeg", "flv"]),
    ("page", 0xe2463f, 0.0, "", r#"<rect x="8" y="10" width="48" height="18" rx="5"/><rect x="8" y="40" width="80" height="8" rx="4"/><rect x="8" y="57" width="80" height="8" rx="4"/><rect x="8" y="74" width="46" height="8" rx="4"/>"#, &["pdf", "xps", "oxps"]),
    ("box", 0xb3844f, 7.0, r#"<path d="M48 8l37 20v40L48 88 11 68V28zM11 28l37 20 37-20M48 48v40"/>"#, "", &["msi", "msix", "appx", "msixbundle", "appxbundle", "msu", "apk", "deb", "pkg", "dmg"]),
    ("disc", 0x858a95, 7.0, r#"<circle cx="48" cy="48" r="39"/><circle cx="48" cy="48" r="11"/>"#, "", &["iso", "img", "vhd", "vhdx"]),
];
fn sign_for(ending: &str) -> Option<&'static Sign> { SIGNS.iter().find(|s| s.5.contains(&ending)) }

/// Parts of Windows that open files but are no app one would know: such a type gets our own sign.
const NO_APPS: &[&str] = &["explorer", "openwith", "rundll32", "fontview", "cmd", "powershell", "wscript", "cscript", "mshta", "regedit", "msiexec", "dllhost", "isoburn", "launchwinapp", "pickerhost", "wusa"];

enum Face { App(RgbaImage, Area), Sign(&'static Sign), Blank }

/// From this size on the ending is written on a sheet; below the second only its colour is left.
const WITH_WORDS: u32 = 48;
const WITH_SIGN: u32 = 28;
/// A longer ending could not be read any more.
const MOST_LETTERS: usize = 8;
/// Smaller ones are drawn for their own size, so that every edge falls between two pixels. 0 is the one for all others.
fn grid(size: u32) -> u32 { if size < 64 { size } else { 0 } }

/// `edge`: at the top and at the bottom.
struct Looks { top: Px, bottom: Px, edge: [Px; 2], fold: [Px; 2], words: Px, shade: f32 }
fn looks(style: IconStyle, accent: [f32; 3]) -> Looks {
    let white = |v: f32| mix(accent, [1.0; 3], v);
    match style {
        IconStyle::Default => Looks { top: ink([0.955, 0.955, 0.958], 1.0), bottom: ink([0.961, 0.961, 0.964], 1.0), edge: [ink([0.0; 3], 0.06), ink([0.0; 3], 0.12)], fold: [ink([1.0; 3], 1.0), ink([0.945, 0.945, 0.948], 1.0)], words: ink([0.54, 0.54, 0.555], 1.0), shade: 0.15 },
        IconStyle::Dark => Looks { top: ink([0.300, 0.300, 0.315], 1.0), bottom: ink([0.205, 0.205, 0.220], 1.0), edge: [ink([1.0; 3], 0.17); 2], fold: [ink([0.36, 0.36, 0.375], 1.0), ink([0.50, 0.50, 0.52], 1.0)], words: ink([0.74, 0.74, 0.77], 1.0), shade: 0.36 },
        IconStyle::Clear => Looks { top: ink([0.90, 0.91, 0.93], 0.64), bottom: ink([0.82, 0.83, 0.86], 0.56), edge: [ink([1.0; 3], 0.55); 2], fold: [ink([1.0; 3], 0.55), ink([1.0; 3], 0.30)], words: ink([0.10, 0.11, 0.14], 0.72), shade: 0.0 },
        IconStyle::Tinted => Looks { top: ink(white(0.84), 1.0), bottom: ink(white(0.72), 1.0), edge: [ink(mix(accent, [0.0; 3], 0.4), 0.28); 2], fold: [ink(white(0.90), 1.0), ink(white(0.50), 1.0)], words: ink(mix(accent, [0.05; 3], 0.45), 1.0), shade: 0.30 },
    }
}

/// The colour one remembers of an icon: that of its largest coloured part. The middle of all would be brown.
fn hue(img: &RgbaImage) -> [f32; 3] {
    let mut parts = [([0.0f32; 3], 0.0f32); 12];
    for p in img.pixels() {
        let c = [0, 1, 2].map(|i| p.0[i] as f32 / 255.0);
        let (high, v) = (c[0].max(c[1]).max(c[2]), vivid(c));
        if v < 0.15 { continue; }
        let turn = if high == c[0] { (c[1] - c[2]) / v + 6.0 } else if high == c[1] { (c[2] - c[0]) / v + 2.0 } else { (c[0] - c[1]) / v + 4.0 };
        let w = v * v * p.0[3] as f32 / 255.0;
        let part = &mut parts[(turn * 2.0 + 0.5) as usize % 12];
        part.1 += w;
        for i in 0..3 { part.0[i] += c[i] * w; }
    }
    let (sum, all) = parts.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or_default();
    if all < 0.004 * (img.width() * img.height()) as f32 { [0.56, 0.58, 0.62] } else { sum.map(|v| v / all) }
}

/// `size`: from `grid`.
fn sheet(face: &Face, ending: &str, size: u32, style: IconStyle, accent: [f32; 3]) -> Canvas {
    let (look, n) = (looks(style, accent), N as f32);
    let s = if size == 0 { 128.0 } else { size as f32 };
    let on = |v: f32| (v * s / n).round() * n / s;
    let (small, one) = (size != 0 && size < WITH_SIGN, n / s);
    // Measured on a Mac: 41x54 in a picture of 64, 4 from its upper edge. 40 wide its edges are sharp at 64 and at 96.
    let (l, t, b, f) = (on(48.0), on(16.0), on(232.0), on(56.0));
    let (r, q, k) = (n - l, if small { one } else { 13.0 }, if small { 0.0 } else { 9.0 });
    let page = format!(r#"<path d="M{} {t}H{}L{r} {}V{}a{q} {q} 0 0 1 {} {q}H{}a{q} {q} 0 0 1 {} {}V{}a{q} {q} 0 0 1 {q} {}z"/>"#, l + q, r - f, t + f, b - q, -q, l + q, -q, -q, t + q, -q);
    let fold = format!(r#"<path d="M{} {t}V{}c0 {} {} {k} {k} {k}H{r}z"/>"#, r - f, t + f - k, k * 0.6, k * 0.4);
    let at = (1.0, 0.0, 0.0);
    let (cover, flap) = (filled(&page, at), filled(&fold, at));
    let mut c = vec![[0.0; 4]; N * N];
    if look.shade > 0.0 { lay(&mut c, &soft(&cover, if small { 3 } else { 5 }, if small { 4 } else { 6 }), |_| [0.0, 0.0, 0.0, look.shade]); }
    let height = |i: usize| (((i / N) as f32 - t) / (b - t)).clamp(0.0, 1.0);
    let between = |a: Px, b: Px, v: f32| -> Px { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * v.clamp(0.0, 1.0)) };
    // Under the sheet there is no shadow: it would show through glass.
    lay(&mut c, &cover, |i| between(look.top, look.bottom, height(i)));
    if !small {
        let under: Vec<f32> = soft(&flap, 5, 4).iter().zip(&cover).map(|(s, c)| s * c).collect();
        lay(&mut c, &under, |_| [0.0, 0.0, 0.0, 0.20]);
    }
    lay(&mut c, &flap, |i| between(look.fold[0], look.fold[1], ((i % N) as f32 - (r - f) + (t + f) - (i / N) as f32) / f));
    // One pixel wide on the screen, inside the sheet.
    let wide = if size == 0 { 2.0 } else { one };
    let edge: Vec<f32> = distance(&lines(&page), at, wide + 1.0).iter().map(|d| (0.5 - d).clamp(0.0, 1.0) * (wide + 0.5 + d).clamp(0.0, 1.0)).collect();
    lay(&mut c, &edge, |i| between(look.edge[0], look.edge[1], height(i)));

    let words = !ending.is_empty() && ending.chars().count() <= MOST_LETTERS && (size == 0 || size >= WITH_WORDS);
    let (side, y) = if words { (106.0, on(126.0)) } else { (104.0, on(138.0)) };
    if small {
        let tone = match face { Face::App(img, _) => hue(img), Face::Sign(s) => colour(s.1), Face::Blank => return c };
        let tone = match style { IconStyle::Clear => [0.28, 0.29, 0.33], IconStyle::Tinted => accent, _ => tone };
        let half = on(44.0);
        let mark = format!(r#"<rect x="{}" y="{}" width="{}" height="{}" rx="{}"/>"#, 128.0 - half, on(140.0) - half, half * 2.0, half * 2.0, one * 1.2);
        lay(&mut c, &filled(&mark, at), |_| ink(tone, 1.0));
        return c;
    }
    match face {
        Face::App(img, b) => put_icon(&mut c, img, *b, if size == 0 { side } else { 2.0 * on(side / 2.0) }, (128.0, y)),
        Face::Sign((_, tone, width, strokes, fills, _)) => {
            let tone = match style {
                IconStyle::Default => colour(*tone),
                IconStyle::Dark => mix(colour(*tone), [1.0; 3], if light(colour(*tone)) < 0.42 { 0.5 } else { 0.24 }),
                IconStyle::Clear => [0.22, 0.23, 0.27],
                IconStyle::Tinted => mix(accent, [0.0; 3], 0.12),
            };
            let k = if words { 0.92 } else { 1.0 };
            let at = (k, 128.0 - 48.0 * k, y - 48.0 * k);
            let width = (width * k).max(if *width > 0.0 { one * 1.2 } else { 0.0 });
            let mark: Vec<f32> = filled(fills, at).iter().zip(drawn(strokes, at, width)).map(|(a, b)| a.max(b)).collect();
            lay(&mut c, &mark, |_| ink(tone, if style == IconStyle::Clear { 0.8 } else { 1.0 }));
        }
        Face::Blank => {}
    }
    if words {
        if let Some((w, h, cover)) = letters(&ending.to_uppercase(), if size == 0 { 23.0 } else { 27.0 }, r - l - 28.0) {
            let (x, y) = (N / 2 - w / 2, 204 - h / 2);
            for (i, a) in cover.iter().enumerate().filter(|(_, a)| **a > 0.0) {
                let p = &mut c[(y + i / w) * N + x + i % w];
                *p = over(times(look.words, *a), *p);
            }
        }
    }
    c
}

// ---------- the folder and the drives: the same drawings as in ui/finder/folders.js ----------
/// Name, lines with their width, filled parts.
type Mark = (&'static str, &'static [(f32, &'static str)], &'static str);
const MARKS: &[Mark] = &[
    ("desktop", &[(3.0, r#"<rect x="40.3" y="53.8" width="47.6" height="36.4" rx="6.5"/><path d="M41 61h46"/>"#)], r#"<rect x="48.6" y="77" width="31" height="7.4" rx="2.6"/>"#),
    ("documents", &[(3.0, r#"<path d="M52.2 50.3h13.2L80.8 65.7v23.2a4.5 4.5 0 0 1-4.5 4.5H52.2a4.5 4.5 0 0 1-4.5-4.5V54.8a4.5 4.5 0 0 1 4.5-4.5z"/><path d="M64.6 51v11.5a4 4 0 0 0 4 4H80"/>"#)], ""),
    ("downloads", &[(3.0, r#"<circle cx="64" cy="72" r="20.3"/><path d="M64 62.5v18"/><path d="M55.8 72.9L64 80.8l8.2-7.9"/>"#)], ""),
    ("pictures", &[(3.0, r#"<rect x="40.3" y="54" width="47.6" height="36" rx="5.5"/><path d="M42 85.8l13-12.9 10 9.2 7-6.4 14 12"/>"#)], r#"<circle cx="74" cy="64.3" r="4"/><path d="M41 86.5L55 72.9l10 9.2 7-6.4 15 12.8c-1 1-2.6 1.5-4.6 1.5H45.8c-2.3 0-4.2-1.4-4.8-3.5z"/>"#),
    ("music", &[(3.0, r#"<path d="M55.4 89V56.2l23.4-6v33"/>"#)], r#"<path d="M55.4 56.2l23.4-6v8.6l-23.4 6z"/><ellipse cx="49.4" cy="89.2" rx="7.4" ry="6"/><ellipse cx="72.8" cy="83.7" rx="7.4" ry="6"/>"#),
    ("videos", &[(3.0, r#"<rect x="40.3" y="53.8" width="47.6" height="36.4" rx="4.5"/><path d="M48.3 54v36"/><path d="M79.9 54v36"/><path d="M48.3 72h31.6"/>"#), (2.2, r#"<path d="M40.3 61.1h8"/><path d="M40.3 68.4h8"/><path d="M40.3 75.6h8"/><path d="M40.3 82.9h8"/><path d="M79.9 61.1h8"/><path d="M79.9 68.4h8"/><path d="M79.9 75.6h8"/><path d="M79.9 82.9h8"/>"#)], ""),
    ("apps", &[(3.0, r#"<path d="M47.3 91L64 53.3 80.7 91"/><path d="M53.8 78h20.4"/>"#)], ""),
    ("home", &[(3.0, r#"<path d="M42 71.8L64 53l22 18.8"/><path d="M48.7 67.4V91h30.6V67.4"/><path d="M59 91V79h10v12"/>"#)], ""),
    ("cloud", &[(3.0, r#"<path d="M52 87.5h25a9.5 9.5 0 0 0 1.3-18.9 14.7 14.7 0 0 0-28.1-2A10.6 10.6 0 0 0 52 87.5z"/>"#)], ""),
    ("people", &[(3.0, r#"<circle cx="56.9" cy="62.5" r="7.6"/><path d="M41.7 89.1c0-9 6.6-14.7 15.2-14.7s15.2 5.7 15.2 14.7z"/><path d="M71.6 55.4a7.6 7.6 0 1 1 3.3 14.5"/><path d="M77.8 75.3c5.7 1.4 9 6.7 9 13.8h-6.7"/>"#)], ""),
];
/// Drawn around this point on the folder of 128 and as large as they lie on it, measured on a Mac: 48 to 51 wide, a ring 43, lines 3.
const MARK_AT: (f32, f32) = (64.0, 72.0);
/// `k`: how large one unit of the drawing is, `thin`: no line is thinner.
fn mark_on((_, strokes, fills): &Mark, k: f32, (x, y): (f32, f32), thin: f32) -> Vec<f32> {
    let at = (k, x - MARK_AT.0 * k, y - MARK_AT.1 * k);
    strokes.iter().fold(filled(fills, at), |all, (w, d)| all.iter().zip(drawn(d, at, (w * k).max(thin))).map(|(a, b)| a.max(b)).collect())
}
fn mark_named(sign: &str) -> &'static str { MARKS.iter().find(|m| m.0 == sign).map_or("", |m| m.0) }
fn mark_of(name: &str) -> &'static str {
    mark_named(match name.to_lowercase().as_str() {
        "photos" => "pictures",
        "movies" => "videos",
        "onedrive" | "google drive" | "dropbox" => "cloud",
        "applications" | "program files" | "program files (x86)" => "apps",
        "public" => "people",
        n => return mark_named(n),
    })
}
/// The name by which a pack knows the folder with this mark.
fn pack_name(mark: &str) -> &str { match mark { "cloud" => "onedrive", "home" => "users", "people" => "public", m => m } }
/// The picture of a pack for a folder.
fn of_pack_named(art: &Art, name: &str, style: IconStyle) -> Option<Hit> {
    let public = || art.pick(&["folderpublicshare", "folderpublic"].map(String::from), style);
    if name == "public" { public() } else { None }.or_else(|| art.of_folder(name, style))
}

/// On a field of 128.
const DOUBLE: (f32, f32, f32) = (2.0, 0.0, 0.0);
fn part(i: usize, from: f32, to: f32) -> f32 { (((i / N) as f32 / 2.0 - from) / (to - from)).clamp(0.0, 1.0) }

fn folder(mark: &str) -> Canvas {
    let back = filled(r#"<path d="M6 27c0-6 4-10 10-10h23.5c3.4 0 5.8 1 8.2 3.2l2.6 2.3c2 1.8 3.9 2.5 6.7 2.5h55c6 0 10 4 10 10v60H6z"/>"#, DOUBLE);
    let front = filled(r#"<rect x="6" y="34" width="116" height="77" rx="8.5"/>"#, DOUBLE);
    let both: Vec<f32> = back.iter().zip(&front).map(|(a, b)| a.max(*b)).collect();
    let mut c = vec![[0.0; 4]; N * N];
    lay(&mut c, &soft(&both, 2, 3), |_| ink(colour(0x04223c), 0.3));
    lay(&mut c, &back, |i| ink(blend(&[(0.0, 0x79bfe6), (1.0, 0x529fd4)], part(i, 17.0, 42.0)), 1.0));
    // A sheet of paper in it. The desktop folder has none.
    if mark != "desktop" { lay(&mut c, &filled(r#"<rect x="10.5" y="29.5" width="107" height="20" rx="4"/>"#, DOUBLE), |_| ink(colour(0xfdfeff), 1.0)); }
    lay(&mut c, &front, |i| ink(blend(&[(0.0, 0x8fd1f7), (0.5, 0x79c0ea), (1.0, 0x62addd)], part(i, 34.0, 111.0)), 1.0));
    // Light on the upper edge of the front, a little shade on the lower one.
    lay(&mut c, &drawn(r#"<rect x="6.6" y="34.6" width="114.8" height="75.8" rx="7.9"/>"#, DOUBLE, 2.4), |i| match part(i, 34.0, 111.0) {
        t if t < 0.2 => ink([1.0; 3], 0.5 - 2.0 * t),
        t if t < 0.9 => ink([1.0; 3], 0.1 * (0.9 - t) / 0.7),
        t => ink(colour(0x1d5f8e), 0.05 + 2.5 * (t - 0.9)),
    });
    if let Some(m) = MARKS.iter().find(|m| m.0 == mark) {
        let at = |by: f32| mark_on(m, 2.0, (2.0 * MARK_AT.0, 2.0 * MARK_AT.1 + by), 0.0);
        lay(&mut c, &at(2.0), |_| ink([1.0; 3], 0.3));
        // The front, 15% darker.
        lay(&mut c, &at(0.0), |i| ink(blend(&[(0.0, 0x7ab2d2), (0.5, 0x67a3c7), (1.0, 0x5393bc)], part(i, 34.0, 111.0)), 1.0));
    }
    c
}

/// The same marks for the smallest folders, on 8 by 7 pixels of the screen: only what tells them apart.
const SMALL_MARKS: &[(&str, &str)] = &[
    ("desktop", r#"<path d="M0 0h8v1H0zM0 1h1v3H0zM7 1h1v3H7zM0 4h8v1H0zM3 5h2v1H3zM2 6h4v1H2z"/>"#),
    ("documents", r#"<path d="M1 0h4l2 2v1H1zM1 3h1v1H1zM6 3h1v1H6zM1 4h6v1H1zM1 5h1v1H1zM6 5h1v1H6zM1 6h6v1H1z"/>"#),
    ("downloads", r#"<path d="M3 0h2v3H3zM1 3h6L4 6zM0 6h8v1H0z"/>"#),
    ("pictures", r#"<path d="M5 0h2v2H5zM0 7V6l3-4 2.5 3L6.500 4 8 6v1z"/>"#),
    ("music", r#"<path d="M2 0h6v1H2zM2 1h1v4H2zM7 1h1v3H7zM0 5h3v2H0zM5 4h3v2H5z"/>"#),
    ("videos", r#"<path d="M0 1h5v5H0zM8 1v5L5.500 3.500z"/>"#),
    ("apps", r#"<path d="M3 0h2l3 7H6L5.300 5H2.700L2 7H0z"/>"#),
    ("home", r#"<path d="M4 0l4 4H7v3H5V5H3v2H1V4H0z"/>"#),
    ("people", r#"<path d="M2 0h2v1h1v1H4v1H2V2H1V1h1zM1 4h4v1h1v2H0V5h1zM6 1h1v2H6zM7 4h1v3H7z"/>"#),
    ("cloud", r#"<rect x="0" y="3" width="8" height="3.500" rx="1.700"/><circle cx="4.600" cy="3" r="2.500"/>"#),
];
/// Up to this size they are used.
const SMALLEST: u32 = 27;

/// Our mark in the plain folder of a pack, as a pack does it: the front a seventh darker, a third of its width, a little below the middle.
/// `wide`: the whole picture of the pack on the canvas. `size`: as in `grid`.
fn press(c: &mut Canvas, mark: &str, wide: f32, size: u32) {
    let Some(own) = MARKS.iter().find(|m| m.0 == mark) else { return };
    let small = SMALL_MARKS.iter().find(|m| m.0 == mark && (1..=SMALLEST).contains(&size));
    let middle = 128.0 + wide * 0.068;
    let mark: Vec<f32> = if let Some((_, shape)) = small {
        let one = N as f32 / size as f32;
        filled(shape, (one, ((size / 2) as f32 - 4.0) * one, (middle / one - 3.6).round() * one))
    } else {
        // At least a whole pixel wide on the screen.
        mark_on(own, wide * 0.0077, (128.0, middle), if size == 0 { 0.0 } else { 1.15 * N as f32 / size as f32 })
    };
    lay(c, &mark, |_| [0.0, 0.0, 0.0, 0.144]);
}

/// How far the mark on a folder of a pack differs from its ground, of 255: at 64 pixels as the packs have it, and more the smaller it is.
fn strength(size: u32) -> f32 { 54.0 - 25.0 * (size.clamp(16, 64) - 16) as f32 / 48.0 }

/// A folder with its mark as strong as it must be at this size. `plain` and `marked`: the pictures of the pack, `ground`: the plain one in the style of the
/// settings, where the mark goes on. `grey`: that style has other colours. None: the two are not the same folder, or there is no mark.
fn clearer(plain: &Canvas, marked: &Canvas, ground: &Canvas, grey: bool, size: u32) -> Option<Canvas> {
    let middle = |i: usize| (N / 4..N * 3 / 4).contains(&(i % N)) && (N / 3..N * 5 / 6).contains(&(i / N));
    let apart = |i: usize| (0..4).map(|k| (plain[i][k] - marked[i][k]).abs()).fold(0.0, f32::max);
    if (0..N * N).filter(|i| !middle(*i)).map(apart).sum::<f32>() > 0.01 * (N * N) as f32 { return None; }
    let with = |k: f32| -> Canvas {
        ground.iter().zip(plain.iter().zip(marked)).map(|(g, (p, m))| {
            let by = [0, 1, 2].map(|i| m[i] - p[i]);
            let by = if grey { [light(by); 3] } else { by };
            [0, 1, 2, 3].map(|i| if i == 3 { g[3] } else { (g[i] + by[i] * k).clamp(0.0, g[3]) })
        }).collect()
    };
    let small = |c: &Canvas| imageops::resize(&premultiplied(finished(c)), size, size, FilterType::Lanczos3);
    let once = with(1.0);
    let most = small(ground).as_raw().iter().zip(small(&once).as_raw()).map(|(a, b)| a.abs_diff(*b)).max()?;
    if most < 3 { return None; }
    let k = strength(size) / most as f32;
    Some(if k <= 1.0 { once } else { with(k.min(8.0)) })
}

#[derive(Debug, Clone, Copy, PartialEq, Hash)]
pub(super) enum Drive { Inside, Removable, Network, /** No drive but the PC with all of them. */ Computer }

/// The PC: a flat screen in a silver frame on a foot.
fn screen() -> Canvas {
    let body = r#"<rect x="9" y="15" width="110" height="78" rx="7"/><path d="M51 92h26l3.5 15H47.5z"/><rect x="39" y="106" width="50" height="5" rx="2.5"/>"#;
    let cover = filled(body, DOUBLE);
    let mut c = vec![[0.0; 4]; N * N];
    lay(&mut c, &soft(&cover, 4, 5), |_| [0.0, 0.0, 0.0, 0.32]);
    lay(&mut c, &filled(r#"<path d="M51 92h26l3.5 15H47.5z"/>"#, DOUBLE), |i| ink(blend(&[(0.0, 0x8f949e), (0.35, 0xc3c7cf), (1.0, 0xdadde3)], part(i, 92.0, 107.0)), 1.0));
    lay(&mut c, &filled(r#"<rect x="39" y="106" width="50" height="5" rx="2.5"/>"#, DOUBLE), |i| ink(blend(&[(0.0, 0xf1f2f5), (1.0, 0xa4a8b1)], part(i, 106.0, 111.0)), 1.0));
    lay(&mut c, &filled(r#"<rect x="9" y="15" width="110" height="78" rx="7"/>"#, DOUBLE), |i| ink(blend(&[(0.0, 0xf6f7f9), (0.8, 0xdfe1e6), (1.0, 0xbfc3cb)], part(i, 15.0, 93.0)), 1.0));
    let glass = filled(r#"<rect x="13" y="19" width="102" height="60" rx="3.5"/>"#, DOUBLE);
    lay(&mut c, &glass, |i| ink(blend(&[(0.0, 0x1f5fd6), (0.55, 0x4a9bf2), (1.0, 0x9fdcff)], part(i, 19.0, 79.0)), 1.0));
    for (hill, tone) in [(r#"<path d="M0 66c22-22 44-20 66-6s42 8 62-10v40H0z"/>"#, 0x2f7fe6), (r#"<path d="M0 78c26-16 48-10 70-2s40 4 58-8v24H0z"/>"#, 0x1b55bd)] {
        let on: Vec<f32> = filled(hill, DOUBLE).iter().zip(&glass).map(|(a, b)| a * b).collect();
        lay(&mut c, &on, |_| ink(colour(tone), 0.62));
    }
    lay(&mut c, &drawn(r#"<rect x="9.7" y="15.7" width="108.6" height="76.6" rx="6.3"/>"#, DOUBLE, 1.6), |_| ink([1.0; 3], 0.55));
    c
}

/// The bin: a pail of clear glass, with paper in it when something is in there. The same drawing as in ui/desktop/bin.js.
fn bin(full: bool) -> Canvas {
    const AT: (f32, f32, f32) = (1.86, 9.0, 10.0);
    let (wall, mouth) = (r#"<path d="M22 22c0 5 19 9 42 9s42-4 42-9l-9 86c-1 6-15 10-33 10s-32-4-33-10z"/>"#, r#"<ellipse cx="64" cy="22" rx="42" ry="9"/>"#);
    let side = |i: usize| ((i % N) as f32 - AT.1) / AT.0;
    let mut c = vec![[0.0; 4]; N * N];
    lay(&mut c, &soft(&filled(r#"<ellipse cx="64" cy="115" rx="34" ry="4"/>"#, AT), 3, 5), |_| [0.0, 0.0, 0.0, 0.30]);
    lay(&mut c, &filled(mouth, AT), |i| { let t = (((i / N) as f32 - AT.2) / AT.0 - 13.0) / 18.0; ink(blend(&[(0.0, 0x7d8796), (1.0, 0xd5dbe4)], t), 0.72) });
    if full {
        let paper = r#"<path d="M32 24l12-15 17 7 13-9 11 10 12 7-9 9H41z"/>"#;
        lay(&mut c, &filled(paper, AT), |_| ink([0.985; 3], 1.0));
        lay(&mut c, &drawn(paper, AT, 1.6), |_| ink(colour(0xaab2bf), 0.7));
        lay(&mut c, &drawn(r#"<path d="M44 9l7 14M74 7l-5 17M85 17l-9 8"/>"#, AT, 3.0), |_| ink(colour(0xc3cad5), 1.0));
    }
    lay(&mut c, &filled(wall, AT), |i| { let t = ((side(i) - 22.0) / 84.0).clamp(0.0, 1.0); ink(blend(&[(0.0, 0xffffff), (0.5, 0xe8ecf2), (1.0, 0xffffff)], t), 0.62 + 0.20 * (2.0 * t - 1.0).abs()) });
    lay(&mut c, &drawn(r#"<path d="M36 36l6 74M50 38l3 77M64 39v77M78 38l-3 77M92 36l-6 74"/>"#, AT, 3.8), |_| ink(colour(0x8792a3), 0.36));
    lay(&mut c, &drawn(wall, AT, 1.6), |_| ink(colour(0x8a94a4), 0.45));
    lay(&mut c, &drawn(r#"<ellipse cx="64" cy="22" rx="43.5" ry="10.5"/>"#, AT, 1.8), |_| ink(colour(0x8a94a4), 0.55));
    lay(&mut c, &drawn(mouth, AT, 5.4), |_| ink([1.0; 3], 0.96));
    c
}

/// A box seen from the front: silver inside the PC, orange when it can be taken away, blue on the network.
/// `grey`: for a style without colours all are silver, and the mark tells them apart.
fn drive(kind: Drive, grey: bool) -> Canvas {
    if kind == Drive::Computer { return screen(); }
    let (top, face, mark, lamp) = match kind {
        _ if grey => ([0xf6f7f9, 0xcbced5], [0xadb1ba, 0x878c96], 0x747984, 0xf6f7f9),
        Drive::Inside | Drive::Computer => ([0xf6f7f9, 0xcbced5], [0xadb1ba, 0x878c96], 0, 0x36c759),
        Drive::Removable => ([0xffc068, 0xf39327], [0xdf7c16, 0xbd5f0b], 0xffffff, 0xffe9c9),
        Drive::Network => ([0x86c6fb, 0x3f93e6], [0x2b74c9, 0x1d559e], 0xffffff, 0xd3ecff),
    };
    let body = filled(r#"<path d="M29 28h70c5 0 8 2 9.5 7l11 45v17c0 6-4 10-10 10h-91c-6 0-10-4-10-10V80l11-45c1.5-5 4.5-7 9.5-7z"/>"#, DOUBLE);
    let mut c = vec![[0.0; 4]; N * N];
    lay(&mut c, &soft(&body, 4, 5), |_| [0.0, 0.0, 0.0, 0.32]);
    lay(&mut c, &body, |i| ink(blend(&[(0.0, top[0]), (1.0, top[1])], part(i, 28.0, 80.0)), 1.0));
    lay(&mut c, &filled(r#"<path d="M-1.5 80h121v17c0 6-4 10-10 10h-101c-6 0-10-4-10-10z"/>"#, DOUBLE).iter().zip(&body).map(|(a, b)| a * b).collect::<Vec<_>>(), |i| ink(blend(&[(0.0, face[0]), (1.0, face[1])], part(i, 80.0, 107.0)), 1.0));
    lay(&mut c, &drawn(r#"<path d="M8.6 80.6h110.8"/>"#, DOUBLE, 2.0).iter().zip(&body).map(|(a, b)| a * b).collect::<Vec<_>>(), |_| ink([1.0; 3], 0.45));
    lay(&mut c, &drawn(r#"<path d="M20 35c1.5-4.5 4.500-6 9-6h70c4.5 0 7 1.700 8.500 6"/>"#, DOUBLE, 2.6), |_| ink([1.0; 3], 0.75));
    let sign = match kind {
        Drive::Inside | Drive::Computer => "",
        Drive::Removable => r#"<path d="M64 71V40M58 46l6-6 6 6M64 64l-12-6v-6M64 59l12-6v-5"/>"#,
        Drive::Network => r#"<circle cx="64" cy="54" r="16"/><path d="M48 54h32M64 38c-9.500 9.500-9.500 22.500 0 32M64 38c9.500 9.500 9.500 22.500 0 32"/>"#,
    };
    if !sign.is_empty() { lay(&mut c, &drawn(sign, DOUBLE, 8.0), |_| ink(colour(mark), 0.94)); }
    lay(&mut c, &filled(r#"<circle cx="105" cy="94" r="3.6"/>"#, DOUBLE), |_| ink(colour(lamp), 1.0));
    c
}

/// Moves the sides of a drawing (`b`: left, top, right, bottom on a field of 128) between two pixels of a small picture. `size`: from `grid`.
fn set_on(c: Canvas, b: [f32; 4], size: u32) -> Canvas {
    if size == 0 { return c; }
    let to = b.map(|v| (v * size as f32 / 128.0).round() * N as f32 / size as f32);
    let from = b.map(|v| v * 2.0);
    let back = |i: usize, k: usize| ((i as f32 + 0.5 - to[k]) * (from[k + 2] - from[k]) / (to[k + 2] - to[k]) + from[k] - 0.5).clamp(0.0, N as f32 - 1.001);
    (0..N * N).map(|i| {
        let (x, y) = (back(i % N, 0), back(i / N, 1));
        let (px, py, fx, fy) = (x as usize, y as usize, x.fract(), y.fract());
        let at = |x: usize, y: usize| c[y * N + x];
        std::array::from_fn(|k| (at(px, py)[k] * (1.0 - fx) + at(px + 1, py)[k] * fx) * (1.0 - fy) + (at(px, py + 1)[k] * (1.0 - fx) + at(px + 1, py + 1)[k] * fx) * fy)
    }).collect()
}
const FOLDER_BOX: [f32; 4] = [6.0, 17.0, 122.0, 111.0];
const DRIVE_BOX: [f32; 4] = [8.0, 28.0, 120.0, 107.0];
const SCREEN_BOX: [f32; 4] = [9.0, 15.0, 119.0, 111.0];

/// Folders and drives in the style of the icons, as those of a pack.
fn in_style(c: Canvas, style: IconStyle, accent: [f32; 3]) -> Canvas {
    match style {
        IconStyle::Clear => greys(&c, &alphas(&c), ON_CLEAR),
        IconStyle::Tinted => tinted(&c, accent, false),
        _ => c,
    }
}

// ---------- what is what ----------
pub(super) struct App { pub name: Option<String>, /** There is a list of apps yet. */ pub listed: bool }

/// What a picture needs to know about this PC. Tests bring their own.
pub(super) trait Pc: Send + Sync + 'static {
    /// On the network. This does not touch it.
    fn far(&self, path: &Path) -> bool { vt_files::folder::is_far(path) }
    fn drive(&self, root: &Path) -> Drive {
        use windows::{core::HSTRING, Win32::Storage::FileSystem::GetDriveTypeW};
        if self.far(root) { return Drive::Network; }
        // 2: can be taken out, 5: a disc.
        match unsafe { GetDriveTypeW(&HSTRING::from(root)) } { 2 | 5 => Drive::Removable, 4 => Drive::Network, _ => Drive::Inside }
    }
    fn opener(&self, ending: &str) -> Option<String> { vt_files::picture::opener(ending) }
    /// Windows would have to open a file on the network or in the cloud for this icon.
    fn shut(&self, target: &str) -> bool { vt_files::picture::shut(target) }
    fn app(&self, target: &str) -> App;
    fn chosen(&self, target: &str) -> Option<PathBuf>;
    fn windows(&self, target: &str, size: u32) -> Option<Bytes>;
    /// What Windows shows for a folder or a file that has no icon. Only the type of a made-up name is asked for, nothing is looked for there.
    fn none(&self, folder: bool) -> Option<Bytes> { vt_files::picture_png(if folder { r"\\mac_into_pc\none\folder" } else { r"\\mac_into_pc\none\file.mac_into_pc-none" }, N as u32, false).map(Arc::new) }
    fn bin_full(&self) -> bool;
    /// The folder of the person.
    fn home(&self) -> Option<PathBuf> { std::env::var_os("USERPROFILE").map(PathBuf::from) }
}

#[derive(Debug, PartialEq)]
enum Sort {
    App,
    /// A program or shortcut that must not be opened.
    Shut(Option<Link>),
    /// Its ending in small letters, or nothing.
    Paper(String),
    /// Its mark and its name.
    Folder(&'static str, String),
    /// A folder with an icon of its own.
    Own(&'static str, String, String),
    Drive(Drive),
    /// Whether something is in it, when the page said so.
    Bin(Option<bool>),
    /// A place of Windows that is no folder.
    Place,
}

/// The ending of a name when it says something: not a number, not a sentence, not all there is.
fn ending(path: &Path) -> String {
    let e = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let good = e.chars().count() <= 11 && e.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') && !e.chars().all(|c| c.is_ascii_digit());
    if good { e } else { String::new() }
}
/// Scripts are text on a Mac, not apps.
fn is_program(path: &Path) -> bool { runs(path) && !["bat", "cmd", "ps1"].contains(&ending(path).as_str()) }

/// By its name alone: no program and no shortcut, which Windows may have to look for.
pub(super) fn is_quick(target: &str) -> bool {
    let path = target.replace('/', "\\");
    target.to_lowercase().starts_with("mac_into_pc:") || Path::new(&path).is_absolute() && !is_program(Path::new(&path))
}

fn long(b: &[u8], i: usize) -> Option<usize> { b.get(i..i.checked_add(4)?).map(|v| u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as usize) }
/// Where a shortcut tells the place of its file.
fn place_in(b: &[u8]) -> Option<usize> {
    let flags = long(b, 0x14)?;
    let list = if flags & 1 != 0 { 2 + b.get(0x4C..0x4E).map_or(0, |v| u16::from_le_bytes([v[0], v[1]]) as usize) } else { 0 };
    (flags & 2 != 0).then_some(0x4C + list)
}
/// The file of a shortcut is on the network: it says so itself.
fn leads_far(b: &[u8]) -> bool { place_in(b).and_then(|at| long(b, at + 8)).is_some_and(|f| f & 3 == 2) }
/// What a shortcut to the network leads to, in its own words: the share and the way from there.
fn far_goal(b: &[u8]) -> Option<PathBuf> {
    let at = place_in(b).filter(|_| leads_far(b))?;
    let words = |from: usize, wide: bool| -> Option<String> {
        let b = b.get(from..)?;
        let units = || b.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect::<Vec<_>>();
        Some(if wide { String::from_utf16_lossy(&units()) } else { String::from_utf8_lossy(b.split(|c| *c == 0).next()?).into_owned() })
    };
    let net = at.checked_add(long(b, at + 20)?)?;
    let wide = long(b, net + 8)? > 0x14;
    let share = words(net.checked_add(long(b, net + if wide { 20 } else { 8 })?)?, wide)?;
    let wide = long(b, at + 4)? >= 0x24;
    let rest = words(at.checked_add(long(b, at + if wide { 32 } else { 24 })?)?, wide).unwrap_or_default();
    Some(PathBuf::from(if rest.is_empty() { share } else { format!("{}\\{rest}", share.trim_end_matches('\\')) })).filter(|p| p.is_absolute())
}
/// Whether a shortcut leads to a folder, as it was when it was made.
fn to_folder(b: &[u8]) -> Option<bool> { long(b, 0x18).filter(|a| *a != 0).map(|a| a as u32 & FOLDER != 0) }

const FOLDER: u32 = 0x10;
const COMPUTER: &str = "::{20d04fe0-3aea-1069-a2d8-08002b30309d}";
fn text(path: &Path) -> String { path.to_string_lossy().trim_end_matches('\\').to_string() }
fn last_name(path: &Path) -> String { path.file_name().unwrap_or_default().to_string_lossy().into_owned() }

/// `hint`: the page knows that it is a folder, "1" or the mark it has.
fn sort(target: &str, hint: Option<&str>, pc: &impl Pc) -> Sort {
    /// Shares that did not say what something is.
    static ASLEEP: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let late = &ASLEEP;
    let low = target.to_lowercase();
    let folder = |path: &Path| {
        let (name, home) = (last_name(path), || pc.home().is_some_and(|h| text(&h).eq_ignore_ascii_case(&text(path))));
        Sort::Folder(hint.map(mark_named).filter(|m| !m.is_empty()).unwrap_or_else(|| if home() { "home" } else { mark_of(&name) }), name)
    };
    if let Some(own) = low.strip_prefix("mac_into_pc:") {
        return match own { "drive:usb" => Sort::Drive(Drive::Removable), "drive:network" => Sort::Drive(Drive::Network), "drive:drive" => Sort::Drive(Drive::Inside), "computer" => Sort::Drive(Drive::Computer), "bin:full" => Sort::Bin(Some(true)), "bin:empty" => Sort::Bin(Some(false)), _ => folder(Path::new("")) };
    }
    let path = match app_id(target) {
        Some(id) if id.get(1..3) == Some(":\\") => id.to_string(),
        Some(_) => return Sort::App,
        None if low.ends_with(RECYCLE_BIN) || low == "shell:recyclebinfolder" => return Sort::Bin(None),
        None if low.ends_with(COMPUTER) || low == "shell:mycomputerfolder" => return Sort::Drive(Drive::Computer),
        None if low.starts_with("shell:") => {
            let mark = mark_of(low["shell:".len()..].trim_start_matches("my "));
            return if mark.is_empty() { Sort::Place } else { Sort::Folder(mark, mark.into()) };
        }
        None if low.starts_with("::") => return Sort::Place,
        None => target.replace('/', "\\"),
    };
    let path = Path::new(&path);
    if !path.is_absolute() { return Sort::App; }
    if path.parent().is_none() { return Sort::Drive(pc.drive(path)); }
    let by_name = |path: &Path| if is_program(path) { Sort::Shut(None) } else { Sort::Paper(ending(path)) };
    if pc.far(path) {
        if hint.is_some() { return folder(path); }
        if is_program(path) || sign_for(&ending(path)).is_some() || path.extension().is_some() && pc.opener(&ending(path)).is_some() { return by_name(path); }
        // Only what it is, not what is in it, and once at a time for each place: it may be asleep.
        let (place, ask) = (path.ancestors().last().unwrap_or(path).to_string_lossy().into_owned(), path.to_path_buf());
        let is_dir = in_time(late, &place, PATIENCE / 3, move || Some(fs::symlink_metadata(ask).ok()?.file_attributes() & FOLDER != 0)).ok().flatten();
        return if is_dir.unwrap_or(path.extension().is_none()) { folder(path) } else { by_name(path) };
    }
    // A link is not followed: it may lead to the network.
    let Ok(m) = fs::symlink_metadata(path) else { return if hint.is_some() { folder(path) } else if is_program(path) { Sort::App } else { by_name(path) } };
    if m.file_attributes() & FOLDER != 0 {
        let own = !m.file_type().is_symlink() && !in_cloud(&m) && folder_kind(path, &m) == Kind::Other;
        let Sort::Folder(mark, name) = folder(path) else { return Sort::Place };
        return if own { Sort::Own(mark, name, path.to_string_lossy().into_owned()) } else { Sort::Folder(mark, name) };
    }
    if !is_program(path) { return by_name(path); }
    let elsewhere = m.file_type().is_symlink() && fs::read_link(path).is_ok_and(|t| pc.far(&t));
    if in_cloud(&m) || elsewhere { return Sort::Shut(None); }
    if ending(path) != "lnk" || m.len() > 256 * 1024 { return Sort::App; }
    let Ok(bytes) = fs::read(path) else { return Sort::App };
    let Some(l) = link(&bytes) else { return Sort::App };
    let known = l.target.clone().map(PathBuf::from).or_else(|| far_goal(&bytes)).map(|to| (to, to_folder(&bytes)));
    if known.is_none() && leads_far(&bytes) { return Sort::Shut(Some(l)); }
    let Some((to, said)) = known.or_else(|| vt_files::picture::leads_to(path)) else { return Sort::App };
    if to.parent().is_none() { return Sort::Drive(if leads_far(&bytes) { Drive::Network } else { pc.drive(&to) }); }
    let is_dir = said.unwrap_or(to.extension().is_none());
    if leads_far(&bytes) || pc.far(&to) { return if is_dir { folder(&to) } else if is_program(&to) { Sort::Shut(Some(l)) } else { by_name(&to) }; }
    match fs::symlink_metadata(&to) {
        Ok(m) if m.file_attributes() & FOLDER != 0 => folder(&to),
        Ok(m) if is_program(&to) => if in_cloud(&m) { Sort::Shut(Some(l)) } else { Sort::App },
        // It is gone: what it was when the shortcut was made.
        Err(_) if is_dir => folder(&to),
        _ if is_program(&to) => Sort::App,
        _ => by_name(&to),
    }
}

// ---------- making and keeping ----------
/// So long the app of an ending is not asked for again, and so long when its icon did not come.
const AGAIN: Duration = Duration::from_secs(60);
const SOON: Duration = Duration::from_secs(5);

/// What is known about types of files: when it was asked, which sheet they have, and whether that is the final one.
pub(super) type Types = HashMap<u64, (Instant, u64, bool)>;

fn hash(what: impl Hash) -> u64 { let mut h = DefaultHasher::new(); what.hash(&mut h); h.finish() }

pub(super) fn show<P: Pc>(want: &Arc<Want>, store: &'static Store, pc: &Arc<P>, target: &str, size: u32, hint: Option<&str>) -> Option<Answer> {
    quickly(want, store, pc, target, size, hint, false).unwrap_or(None)
}
/// `pass`: Err at once for what Windows has to be asked for. Only a look shows that a folder has an icon of its own, and then it must not hold up the sheets.
pub(super) fn quickly<P: Pc>(want: &Arc<Want>, store: &'static Store, pc: &Arc<P>, target: &str, size: u32, hint: Option<&str>, pass: bool) -> Result<Option<Answer>, Slow> {
    let (w, p, t, h) = (want.clone(), pc.clone(), target.to_string(), hint.map(String::from));
    // First what it is. Only a program or a place of Windows then stands in the line of those that may hang.
    let sorted = in_time(&store.late_files, target, PATIENCE, move || {
        let given = p.chosen(&t).filter(|c| stamp_of(c).is_some());
        let is = if given.is_some() { Sort::App } else { sort(&t, h.as_deref(), &*p) };
        Some(if matches!(is, Sort::App | Sort::Shut(_) | Sort::Own(..) | Sort::Place) { Err((is, given)) } else { Ok(w.picture(store, &p, &t, size, is, None)) })
    });
    let made = match sorted {
        Ok(Some(Ok(made))) => return Ok(made),
        Ok(Some(Err(_))) if pass => return Err(Slow),
        Ok(Some(Err((is, given)))) => {
            let mark = if let Sort::Own(mark, ..) = &is { Some(*mark) } else { None };
            let (w, p, t) = (want.clone(), pc.clone(), target.to_string());
            in_time(&store.late, target, PATIENCE, move || w.picture(store, &p, &t, size, is, given.as_deref())).map_err(|_| mark)
        }
        Ok(None) => return Ok(None),
        Err(_) => Err(None),
    };
    Ok(made.unwrap_or_else(|mark| want.late(store, target, size, mark.or(hint))))
}

fn stem(target: &str) -> String { Path::new(target).file_stem().unwrap_or_default().to_string_lossy().into_owned() }

/// An own icon that is broken: Windows gives its yellow folder or its empty page instead.
fn is_bare<P: Pc>(store: &Store, pc: &Arc<P>, icon: &Bytes, folder: bool) -> bool {
    let key = hash((folder, &**icon));
    if let Some(known) = lock(&store.bare).get(&key) { return *known; }
    let bare = pc.none(folder).is_some_and(|n| n == *icon || alike(&n, icon));
    let mut all = lock(&store.bare);
    if all.len() >= 2000 { all.clear(); }
    all.insert(key, bare);
    bare
}
/// The same drawing, though Windows took it another way.
fn alike(a: &[u8], b: &[u8]) -> bool {
    let read = |d: &[u8]| Some(premultiplied(image::load_from_memory(d).ok()?.into_rgba8()));
    let (Some(a), Some(b)) = (read(a), read(b)) else { return false };
    a.dimensions() == b.dimensions() && a.as_raw().iter().zip(b.as_raw()).map(|(a, b)| a.abs_diff(*b) as u64).sum::<u64>() < a.as_raw().len() as u64
}

/// The colours of the letters in ui/dock.js.
const PAINTS: [[u32; 2]; 5] = [[0x4aa8ff, 0x0a6fe0], [0x7d8696, 0x4b5262], [0xff9d57, 0xe8601c], [0x58cf7e, 0x1f9a4c], [0xb889f5, 0x7a45d1]];

impl Want {
    /// A tile with the first letter, as the dock draws it for a program without an icon.
    fn lettered(&self, store: &Store, name: &str, size: u32) -> Option<Answer> {
        let first: String = name.trim().chars().next().unwrap_or('?').to_uppercase().collect();
        let [top, low] = PAINTS[name.chars().map(|c| c as usize).sum::<usize>() % 5];
        let data = store.get(self.key(("letter", &first, top)), size, true, || {
            let mut c: Canvas = (0..N * N).map(|i| ink(blend(&[(0.0, top), (1.0, low)], (i / N) as f32 / N as f32), 1.0)).collect();
            if let Some((w, h, cover)) = letters(&first, 93.0, 190.0) {
                let mut all = vec![0.0; N * N];
                for (i, a) in cover.iter().enumerate() { all[((N - h) / 2 + i / w) * N + (N - w) / 2 + i % w] = *a; }
                lay(&mut c, &all, |_| ink([1.0; 3], 1.0));
            }
            Some(finished(&own_tile(&finished(&c), self.style, hex(&self.accent))?))
        })?;
        Some(Answer::new(data, true))
    }

    fn picture<P: Pc>(self: &Arc<Want>, store: &'static Store, pc: &Arc<P>, target: &str, size: u32, is: Sort, given: Option<&Path>) -> Option<Answer> {
        if target.is_empty() { return None; }
        let bare = std::cell::Cell::new(false);
        let answer = |chosen: Option<&Path>| {
            let app = pc.app(target);
            self.answer(store, target, size, chosen, (app.name, app.listed), |size| {
                let icon = if pc.shut(target) { None } else { pc.windows(target, size) }?;
                bare.set(size == N as u32 && is_bare(store, pc, &icon, false));
                if bare.get() { None } else { Some(icon) }
            })
        };
        if given.is_some() { return answer(given); }
        match is {
            Sort::App => answer(None).or_else(|| if bare.get() { self.lettered(store, &pc.app(target).name.unwrap_or_else(|| stem(target)), size) } else if pc.shut(target) { self.unopened(store, target, None, size) } else { None }),
            Sort::Shut(link) => self.unopened(store, target, link.as_ref(), size),
            Sort::Paper(ending) => self.paper(store, pc, &ending, size),
            Sort::Folder(mark, name) => self.folder(store, mark, &name, None, size),
            Sort::Own(mark, name, path) => {
                let icon = if pc.shut(&path) { None } else { pc.windows(&path, N as u32) }.filter(|i| !is_bare(store, pc, i, true));
                self.folder(store, mark, &name, icon, size)
            }
            Sort::Bin(told) => {
                let full = told.unwrap_or_else(|| pc.bin_full());
                let name = if full { "Trash Full" } else { "Trash Empty" };
                let hit = self.art.as_deref().and_then(|a| a.once(format!("bin|{full}|{:?}", self.style), || a.by_name(name, self.style)));
                let key = self.key(("bin", full, hit.as_ref().map(|h| (&h.path, h.own, stamp_of(&h.path)))));
                let made = self.draw(store, key, size, || hit.and_then(|h| self.paint(&h, true)).unwrap_or_else(|| in_style(bin(full), self.style, hex(&self.accent))));
                made.map(|a| Answer { passing: told.is_none(), ..a })
            }
            Sort::Drive(kind) => {
                let grey = matches!(self.style, IconStyle::Clear | IconStyle::Tinted);
                self.draw(store, self.key(("drive", kind, grid(size))), size, || set_on(in_style(drive(kind, grey), self.style, hex(&self.accent)), if kind == Drive::Computer { SCREEN_BOX } else { DRIVE_BOX }, grid(size)))
            },
            Sort::Place => {
                let icon = pc.windows(target, N as u32)?;
                let data = store.get(self.key(("place", hash(&*icon))), size, true, || {
                    let img = image::load_from_memory(&icon).ok()?.into_rgba8();
                    let made = if self.tiles { own_tile(&img, self.style, hex(&self.accent)).map(|c| finished(&c)) } else { None };
                    Some(made.unwrap_or(img))
                })?;
                Some(Answer::new(data, true))
            }
        }
    }

    /// One drawing at a time: many workers ask for the same new sheet at once, and only the first makes it.
    fn draw(&self, store: &Store, key: u64, size: u32, make: impl FnOnce() -> Canvas) -> Option<Answer> {
        if let Some(data) = store.get(key, size, true, || None) { return Some(Answer::new(data, true)); }
        let _one = lock(&store.drawing);
        let data = store.get(key, size, true, || { store.drawn.fetch_add(1, Relaxed); Some(finished(&make())) })?;
        Some(Answer::new(data, true))
    }

    fn paper<P: Pc>(self: &Arc<Want>, store: &'static Store, pc: &Arc<P>, ending: &str, size: u32) -> Option<Answer> {
        let which = self.key(("type", ending, self.art.as_ref().map(|a| a.stamp)));
        let known = lock(&store.types).get(&which).filter(|k| k.0.elapsed() < if k.2 { AGAIN } else { SOON }).map(|k| (k.1, k.2));
        if let Some((sheet, keep)) = known {
            if let Some(data) = store.get(self.key((sheet, grid(size))), size, true, || None) { return Some(Answer::new(data, keep)); }
        }
        let (icon, keep) = self.app_for(store, pc, ending);
        let sheet = hash(("sheet 2", ending, icon.as_ref().map(|i| hash(&**i))));
        {
            let mut types = lock(&store.types);
            if types.len() >= 500 { types.clear(); }
            types.insert(which, (Instant::now(), sheet, keep));
        }
        self.sheet(store, sheet, ending, icon, size).map(|a| Answer { keep, ..a })
    }
    fn sheet(&self, store: &Store, sheet_of: u64, ending: &str, icon: Option<Bytes>, size: u32) -> Option<Answer> {
        self.draw(store, self.key((sheet_of, grid(size))), size, || {
            let img = icon.and_then(|i| image::load_from_memory(&i).ok()).map(|i| i.into_rgba8());
            // Our tile with a little of its shadow; an icon without a tile is taken as it is.
            let face = img.and_then(|i| { let b = if self.tiles { (22, 22, 212, 212) } else { any_box(&i)? }; Some(Face::App(i, b)) });
            let face = face.unwrap_or_else(|| sign_for(ending).map_or(Face::Blank, Face::Sign));
            sheet(&face, ending, grid(size), self.style, hex(&self.accent))
        })
    }

    /// The icon of the app that opens such files, and whether that is the last word.
    fn app_for<P: Pc>(self: &Arc<Want>, store: &'static Store, pc: &Arc<P>, ending: &str) -> (Option<Bytes>, bool) {
        let app = if ending.is_empty() { None } else { pc.opener(ending) };
        let Some(app) = app.filter(|a| !exe_of(a).is_some_and(|e| NO_APPS.contains(&e.as_str())) && !pc.far(Path::new(a))) else { return (None, true) };
        let (w, p, t) = (self.clone(), pc.clone(), app.clone());
        let icon = in_time(&store.late_apps, &app, PATIENCE / 2, move || {
            let (a, chosen) = (p.app(&t), p.chosen(&t));
            w.answer(store, &t, N as u32, chosen.as_deref(), (a.name, a.listed), |size| if p.shut(&t) { None } else { p.windows(&t, size) })
        });
        match icon { Ok(Some(a)) => (Some(a.data), a.keep), _ => (None, false) }
    }

    fn folder(&self, store: &Store, mark: &'static str, name: &str, icon: Option<Bytes>, size: u32) -> Option<Answer> {
        let name = if icon.is_some() { "" } else if mark.is_empty() { name } else { pack_name(mark) };
        let hit = self.art.as_deref().and_then(|a| a.once(format!("folder|{name}|{:?}", self.style), || of_pack_named(a, name, self.style)));
        // A pack with a picture for this folder has the mark in it. Else ours goes on its plain one.
        let mark = if icon.is_some() || hit.as_ref().is_some_and(|h| h.name != "folder") { "" } else { mark };
        let key = self.key(("folder 4", grid(size), mark, hit.as_ref().map(|h| (&h.path, h.own, stamp_of(&h.path))), icon.as_ref().map(|i| hash(&**i))));
        self.draw(store, key, size, || {
            let accent = hex(&self.accent);
            let mut c = hit.and_then(|h| self.of_pack(&h, mark, grid(size))).unwrap_or_else(|| set_on(in_style(folder(mark), self.style, accent), FOLDER_BOX, grid(size)));
            if let Some((img, b)) = icon.and_then(|i| { let i = image::load_from_memory(&i).ok()?.into_rgba8(); let b = any_box(&i)?; Some((i, b)) }) {
                let mut own = vec![[0.0; 4]; N * N];
                put_icon(&mut own, &img, b, 92.0, (128.0, 145.0));
                c = in_style(own, self.style, accent).iter().zip(&c).map(|(a, b)| over(*a, *b)).collect();
            }
            c
        })
    }

    /// A folder of the pack. `mark`: ours, which goes on it. `size`: as in `grid`.
    fn of_pack(&self, hit: &Hit, mark: &str, size: u32) -> Option<Canvas> {
        let art = self.art.as_deref()?;
        let whole = |hit: &Hit| {
            let img = read_art(&hit.path)?;
            let (iw, ih, wide) = (img.width() as f32, img.height() as f32, TILE / art.ratio(&hit.path));
            Some((placed(&img, (0.0, 0.0, iw, ih), wide, ih * wide / iw), wide))
        };
        let own = self.style == IconStyle::Clear && hit.own;
        let styled = |c: Canvas| if own { c } else { in_style(c, self.style, hex(&self.accent)) };
        let small = size > 0 && !(mark.is_empty() && hit.name == "folder");
        let (first, wide) = whole(hit)?;
        let (plain, marked) = if mark.is_empty() {
            (if small { art.of_folder("", self.style).and_then(|h| whole(&h)).map(|p| p.0) } else { None }, first)
        } else {
            let mut c = first.clone();
            press(&mut c, mark, wide, size);
            (if small { Some(first) } else { None }, c)
        };
        let grey = !own && matches!(self.style, IconStyle::Clear | IconStyle::Tinted);
        Some(plain.and_then(|p| clearer(&p, &marked, &styled(p.clone()), grey, size)).unwrap_or_else(|| styled(marked)))
    }

    /// A program that must stay shut: the picture of the pack that its name tells, else the plain tile.
    fn unopened(&self, store: &Store, target: &str, link: Option<&Link>, size: u32) -> Option<Answer> {
        let hit = self.art.as_deref().and_then(|a| a.once(format!("shut|{target}|{:?}", self.style), || a.of_app(&Who::new(target, link, None), self.style)));
        let made = hit.and_then(|h| store.get(self.key(("shut", &h.path, h.own, stamp_of(&h.path))), size, true, || Some(finished(&self.paint(&h, false)?))));
        made.map(|data| Answer::new(data, true)).or_else(|| self.stand_in(store, target, size))
    }

    /// Nothing came in time: what the name alone tells.
    fn late(&self, store: &Store, target: &str, size: u32, hint: Option<&str>) -> Option<Answer> {
        let made = if let Some(h) = hint { self.folder(store, mark_named(h), "", None, size) } else {
            self.stand_in(store, target, size).or_else(|| {
                let path = Path::new(target);
                let e = ending(path);
                path.is_absolute().then(|| self.sheet(store, hash(("sheet 2", e.as_str(), None::<u64>)), &e, None, size)).flatten()
            })
        };
        made.map(|a| Answer { keep: false, ..a })
    }
}

#[cfg(test)]
mod tests;
