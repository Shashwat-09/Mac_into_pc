//! The light of the desktop: accent colour and blurred copy of the wallpaper, dark mode, colour behind the menu bar.
use crate::{state::{self, AppState}, wallpaper::{self, Seen}};
use image::{imageops, DynamicImage, RgbImage};
use serde::Serialize;
use std::{path::Path, sync::{Arc, Mutex}, time::{Duration, Instant, SystemTime}};
use tauri::{AppHandle, Emitter, Manager};

pub const GREY: [u8; 3] = [150, 150, 165];

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Look {
    pub accent: [u8; 3],
    /// Set while a maximized window is in front.
    pub bar_color: Option<[u8; 3]>,
    pub dark: bool,
    pub scale: f64,
    /// One higher for every new picture: two grey ones share their accent.
    pub wallpaper: u32,
}
impl Default for Look {
    fn default() -> Self { Look { accent: GREY, bar_color: None, dark: false, scale: 1.0, wallpaper: 0 } }
}

pub struct Wallpaper {
    /// The path of the file, or the number of the picture that our moving wallpaper handed over.
    name: String,
    modified: Option<SystemTime>,
    accent: [u8; 3],
    /// JPEG, empty when there is no picture.
    blurred: Arc<Vec<u8>>,
}

/// Change the look and tell the pages, but only when something is different.
pub fn change(app: &AppHandle, f: impl FnOnce(&mut Look)) {
    let new = {
        let st = app.state::<AppState>();
        let mut look = state::lock(&st.look);
        let old = look.clone();
        f(&mut look);
        (*look != old).then(|| look.clone())
    };
    if let Some(l) = new { let _ = app.emit("look-changed", &l); }
}

/// What lies on the desktop: our own wallpaper while it is shown, else the picture of Windows. With what tells it from another.
fn on_desktop(app: &AppHandle) -> (Seen, String, Option<SystemTime>) {
    let seen = wallpaper::seen(app).unwrap_or_else(|| Seen::File(vt_win::wallpaper_path().unwrap_or_default()));
    let (name, modified) = match &seen {
        Seen::File(path) => (path.clone(), std::fs::metadata(path).and_then(|m| m.modified()).ok()),
        Seen::Still(v, _) => (format!("still:{v}"), None),
        Seen::Ours(v, _) => (format!("ours:{v}"), None), // the disk is not asked every time: it may be far away
    };
    (seen, name, modified)
}

/// Read the wallpaper again when it is another picture than last time. Slow then: worker threads only.
pub fn refresh_wallpaper(app: &AppHandle) -> Arc<Wallpaper> {
    // One at a time: a slow old picture must not come in after the new one.
    static TURN: Mutex<()> = Mutex::new(());
    forget(Instant::now()); // asked for every few seconds anyway
    let _turn = state::lock(&TURN);
    let st = app.state::<AppState>();
    let (seen, name, modified) = on_desktop(app);
    if let Some(w) = state::lock(&st.wallpaper).as_ref() {
        if w.name == name && w.modified == modified { return w.clone(); }
    }
    let picture = open(&seen, 960).map(|i| if i.width() > 960 { i.thumbnail(960, 4000) } else { i }.to_rgb8());
    let new = Arc::new(Wallpaper {
        accent: picture.as_ref().map_or(GREY, accent),
        blurred: Arc::new(picture.as_ref().and_then(blur).unwrap_or_default()),
        name,
        modified,
    });
    *state::lock(&st.wallpaper) = Some(new.clone());
    change(app, |l| { l.accent = new.accent; l.wallpaper = l.wallpaper.wrapping_add(1); });
    new
}

/// The blurred wallpaper as JPEG.
pub fn blurred(app: &AppHandle) -> Option<Arc<Vec<u8>>> {
    let known = state::lock(&app.state::<AppState>().wallpaper).clone();
    let w = known.unwrap_or_else(|| refresh_wallpaper(app));
    (!w.blurred.is_empty()).then(|| w.blurred.clone())
}

/// The last answer of `sharp`: what it is of, the size of the screen, the picture, and when somebody asked for it.
type Kept = (String, Option<SystemTime>, (u32, u32), Arc<Vec<u8>>, Instant);
static LAST: Mutex<Option<Kept>> = Mutex::new(None);
/// Pages ask for it when they open, some of them twice. After that nobody needs it: a third of a MB, and some MB for a photo full of detail.
const KEEP: Duration = Duration::from_secs(60);
fn forget(now: Instant) {
    // Whoever holds it makes a picture just now.
    if let Ok(mut last) = LAST.try_lock() { if last.as_ref().is_some_and(|k| now.saturating_duration_since(k.4) > KEEP) { *last = None; } }
}

/// The wallpaper as it is, as JPEG, no larger than it takes to fill the screen. Slow for a new picture; the last one is kept for a minute.
pub fn sharp(app: &AppHandle) -> Option<Arc<Vec<u8>>> {
    let m = state::lock(&app.state::<AppState>().monitor).0;
    let screen = (m.w.max(1) as u32, m.h.max(1) as u32);
    let mut last = state::lock(&LAST); // held: two pages that ask at once wait for one picture
    let (seen, name, modified) = on_desktop(app);
    if let Some(k) = last.as_mut().filter(|k| k.0 == name && k.1 == modified && k.2 == screen) {
        k.4 = Instant::now();
        return Some(k.3.clone());
    }
    let jpg = Arc::new(jpeg(&fill(open(&seen, screen.0.max(screen.1))?, screen).to_rgb8(), 92)?);
    *last = Some((name, modified, screen, jpg.clone(), Instant::now()));
    Some(jpg)
}

/// Smaller, as long as it still covers `screen`. Never larger.
fn fill(img: DynamicImage, screen: (u32, u32)) -> DynamicImage {
    let k = (screen.0 as f64 / img.width().max(1) as f64).max(screen.1 as f64 / img.height().max(1) as f64);
    if k >= 1.0 { return img; }
    let size = |n: u32| ((n as f64 * k).round() as u32).max(1);
    img.resize_exact(size(img.width()), size(img.height()), imageops::FilterType::CatmullRom)
}

/// Formats we cannot read ourselves (webp, heic, films) come from the thumbnails of Windows, `size` px at most.
fn open(seen: &Seen, size: u32) -> Option<DynamicImage> {
    let path = match seen {
        Seen::Still(_, png) => return image::load_from_memory(png).ok(),
        Seen::File(path) if path.is_empty() => return None,
        Seen::File(path) | Seen::Ours(_, path) => path,
    };
    let own = || image::ImageReader::open(Path::new(path)).ok()?.with_guessed_format().ok()?.decode().ok();
    let shell = || image::load_from_memory(&vt_files::picture_png(path, size, true)?).ok();
    own().or_else(shell)
}

/// Blurred small, then enlarged: smooth and quick.
fn blur(img: &RgbImage) -> Option<Vec<u8>> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 { return None; }
    let tall = |width: u32| (width as u64 * h as u64 / w as u64).clamp(1, 4000) as u32;
    let small = imageops::fast_blur(&imageops::thumbnail(img, 240, tall(240)), 6.0);
    let big = imageops::resize(&small, 960, tall(960), imageops::FilterType::Triangle);
    jpeg(&big, 82)
}

fn jpeg(img: &RgbImage, quality: u8) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(img).ok()?;
    Some(out)
}

/// The strongest hue: every pixel votes with saturation x brightness in one of 24 hue bins; the average of the winning bin.
fn accent(img: &RgbImage) -> [u8; 3] {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 { return GREY; }
    let k = 96.0 / w.max(h) as f32;
    let small = if k < 1.0 { imageops::thumbnail(img, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1)) } else { img.clone() };
    let mut bins = [[0f32; 4]; 24]; // weight, then weighted r g b
    for p in small.pixels() {
        let [r, g, b] = p.0.map(f32::from);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let (value, sat) = (max / 255.0, if max > 0.0 { (max - min) / max } else { 0.0 });
        if value < 0.1 || sat < 0.12 { continue; } // black, white, grey and the noise of JPEG
        let d = max - min;
        let hue = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        let (bin, weight) = (&mut bins[(hue * 4.0) as usize % 24], sat * value);
        for (slot, add) in bin.iter_mut().zip([1.0, r, g, b]) { *slot += add * weight; }
    }
    let total: f32 = bins.iter().map(|b| b[0]).sum();
    if total < 0.01 * (small.width() * small.height()) as f32 { return GREY; }
    let best = bins.iter().fold([0f32; 4], |a, b| if b[0] > a[0] { *b } else { a });
    [best[1], best[2], best[3]].map(|c| (c / best[0]).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn a_blue_picture_gives_its_blue() {
        let img = RgbImage::from_fn(400, 250, |x, y| if y > 200 { Rgb([90, 90, 90]) } else if x < 60 { Rgb([200, 120, 40]) } else { Rgb([30, 80, 200]) });
        let [r, g, b] = accent(&img);
        assert!(b > 180 && r < 60 && g < 110, "{r} {g} {b}");
    }

    #[test]
    fn the_sharp_copy_is_forgotten_after_a_minute() {
        let there = || LAST.lock().unwrap().is_some();
        let now = Instant::now();
        *LAST.lock().unwrap() = Some((String::new(), None, (1, 1), Arc::new(vec![0]), now));
        forget(now + KEEP);
        assert!(there());
        forget(now + KEEP + Duration::from_secs(1));
        assert!(!there());
    }

    #[test]
    fn grey_black_and_empty_pictures_give_the_neutral_colour() {
        assert_eq!(accent(&RgbImage::from_fn(300, 200, |x, _| Rgb([(x % 256) as u8; 3]))), GREY);
        assert_eq!(accent(&RgbImage::from_pixel(50, 50, Rgb([0, 0, 0]))), GREY);
        assert_eq!(accent(&RgbImage::new(0, 0)), GREY);
    }

    #[test]
    fn red_on_both_sides_of_zero_stays_red() {
        assert_eq!(accent(&RgbImage::from_pixel(10, 10, Rgb([220, 21, 20]))), [220, 21, 20]);
        assert_eq!(accent(&RgbImage::from_pixel(10, 10, Rgb([220, 20, 21]))), [220, 20, 21]);
    }

    #[test]
    fn the_sharp_copy_just_covers_the_screen() {
        let size = |w, h| { let i = fill(DynamicImage::new_rgb8(w, h), (1920, 1080)); (i.width(), i.height()) };
        assert_eq!(size(3840, 2160), (1920, 1080));
        assert_eq!(size(4000, 4000), (1920, 1920), "a tall one is cut by the page");
        assert_eq!(size(6000, 1200), (5400, 1080));
        assert_eq!(size(800, 600), (800, 600), "never blown up");
    }

    #[test]
    fn a_picture_handed_over_is_read_like_a_file() {
        let mut png = std::io::Cursor::new(Vec::new());
        RgbImage::from_pixel(40, 20, Rgb([30, 80, 200])).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let img = open(&Seen::Still(1, Arc::new(png.into_inner())), 960).unwrap().to_rgb8();
        assert_eq!((img.dimensions(), accent(&img)), ((40, 20), [30, 80, 200]));
        assert!(open(&Seen::Still(2, Arc::new(vec![1, 2, 3])), 960).is_none() && open(&Seen::File(String::new()), 960).is_none());
    }

    #[test]
    fn the_blurred_copy_is_a_jpeg_960_wide_with_the_same_shape() {
        let jpg = blur(&RgbImage::from_pixel(480, 270, Rgb([30, 80, 200]))).unwrap();
        let back = image::load_from_memory(&jpg).unwrap();
        assert_eq!((back.width(), back.height()), (960, 540));
    }
}
