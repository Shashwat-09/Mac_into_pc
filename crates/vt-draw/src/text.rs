//! Text as Chromium draws it: DirectWrite shapes it and makes the grey of every letter, at quarters of a pixel; the grey is then
//! corrected for light and dark ink in the way of Skia (the drawing library of Chromium). A whole line becomes one mask.
use crate::{Colour, Cut, Font};
use std::cell::RefCell;
use std::sync::OnceLock;
use windows::core::{implement, w, Interface, Result, BOOL, PCWSTR};
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::DirectWrite::*;
use windows_core::{IUnknown, Ref};

static FILES: [&[u8]; 5] = [
    include_bytes!("../../../ui/fonts/Inter-Regular.ttf"), include_bytes!("../../../ui/fonts/Inter-Medium.ttf"), include_bytes!("../../../ui/fonts/Inter-SemiBold.ttf"),
    include_bytes!("../../../ui/fonts/Inter-Bold.ttf"), include_bytes!("../../../ui/fonts/Symbols.ttf"),
];

/// The fonts out of the program itself. DirectWrite reads them where they lie: they are not copied.
pub struct Fonts { make: IDWriteFactory5, all: IDWriteFontCollection1, others: IDWriteFontFallback, signs: IDWriteFontFace }
// The shared factory of DirectWrite and what comes from it may be used from any thread.
unsafe impl Send for Fonts {}
unsafe impl Sync for Fonts {}

pub fn fonts() -> Option<&'static Fonts> {
    static F: OnceLock<Option<Fonts>> = OnceLock::new();
    F.get_or_init(|| unsafe { load() }.map_err(|e| crate::window::fault(&format!("the fonts could not be read: {e}"))).ok()).as_ref()
}
unsafe fn load() -> Result<Fonts> {
    let make: IDWriteFactory5 = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
    let from = make.CreateInMemoryFontFileLoader()?;
    make.RegisterFontFileLoader(&from)?;
    let set = make.CreateFontSetBuilder()?;
    let owner: IUnknown = make.cast()?; // with an owner the bytes are used in place
    for b in FILES { set.AddFontFile(&from.CreateInMemoryFontFileReference(&make, b.as_ptr() as _, b.len() as u32, &owner)?)?; }
    let all = make.CreateFontCollectionFromFontSet(&set.CreateFontSet()?)?;
    let more = make.CreateFontFallbackBuilder()?;
    more.AddMappings(&make.GetSystemFontFallback()?)?;
    let (mut at, mut there) = (0, BOOL(0));
    all.FindFamilyName(w!("Symbols"), &mut at, &mut there)?;
    let signs = all.GetFontFamily(if there.as_bool() { at } else { all.GetFontFamilyCount() - 1 })?.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL)?.CreateFontFace()?;
    Ok(Fonts { others: more.CreateFontFallback()?, make, all, signs })
}

/// Letters of one font, x and y from the start of the line, y downwards. An emoji is a pile of letters, each with a colour of its own.
#[derive(Clone)]
struct Run { face: IDWriteFontFace, size: f32, letters: Vec<(u16, f32, f32)>, colour: Option<Colour> }
/// A line that was laid out: sizes in pixels of the screen.
pub struct Line {
    pub wide: f32,
    runs: Vec<Run>,
    /// For every group of characters: how many utf-16 units, and how wide.
    pub groups: Vec<(usize, f32)>,
}

pub fn weight(w: u16) -> u16 { match w { 0..=449 => 400, 450..=549 => 500, 550..=649 => 600, _ => 700 } }

/// A font of Windows: its name, and how far it reaches up and down for one pixel of size.
struct Lent { from: IDWriteFontCollection, name: PCWSTR, slant: DWRITE_FONT_STYLE, up: f32, down: f32 }
unsafe impl Send for Lent {}
unsafe impl Sync for Lent {}
/// None: our own letters.
fn lent(cut: Cut) -> Option<&'static Lent> {
    static L: [OnceLock<Option<Lent>>; 5] = [const { OnceLock::new() }; 5];
    let (n, names): (usize, &[PCWSTR]) = match cut {
        Cut::Plain => return None,
        Cut::Thin => (0, &[w!("Segoe UI Variable Display"), w!("Segoe UI Light")]),
        Cut::Serif => (1, &[w!("Palatino Linotype"), w!("Cambria"), w!("Georgia"), w!("Times New Roman")]),
        Cut::Italic => (2, &[w!("Palatino Linotype"), w!("Cambria"), w!("Georgia"), w!("Times New Roman")]),
        Cut::Hand => (3, &[w!("Segoe Print"), w!("Ink Free"), w!("Segoe Script")]),
        Cut::Board => (4, &[w!("Bahnschrift"), w!("Segoe UI")]),
    };
    let slant = if cut == Cut::Italic { DWRITE_FONT_STYLE_ITALIC } else { DWRITE_FONT_STYLE_NORMAL };
    L[n].get_or_init(|| unsafe {
        let mut from = None;
        fonts()?.make.cast::<IDWriteFactory>().ok()?.GetSystemFontCollection(&mut from, false).ok()?;
        let from = from?;
        for &name in names {
            let (mut at, mut there) = (0, BOOL(0));
            if from.FindFamilyName(name, &mut at, &mut there).is_err() || !there.as_bool() { continue; }
            let Ok(font) = from.GetFontFamily(at).and_then(|f| f.GetFirstMatchingFont(DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_STRETCH_NORMAL, slant)) else { continue };
            let mut m = DWRITE_FONT_METRICS::default();
            font.GetMetrics(&mut m);
            let k = m.designUnitsPerEm.max(1) as f32;
            return Some(Lent { from, name, slant, up: m.ascent as f32 / k, down: m.descent as f32 / k });
        }
        None
    }).as_ref()
}

/// Where the letters stand in a line that is `h` high: from its top, before rounding to a whole pixel. The upper and lower part of the font count in
/// whole pixels, as in Chromium.
pub fn baseline(font: &Font, px: f32, h: f32) -> f32 {
    let (up, down) = lent(font.cut).map_or((0.96875, 0.2412109), |t| (t.up, t.down));
    let (up, down) = ((px * up).round(), (px * down).round());
    up + ((h - up - down) / 2.).floor()
}

unsafe fn layout(f: &Fonts, s: &[u16], font: &Font, px: f32, k: f32, wide: Option<f32>) -> Result<IDWriteTextLayout> {
    let (name, heavy) = match weight(font.weight) { 400 => (w!("Inter"), 400), 500 => (w!("Inter Medium"), 500), 600 => (w!("Inter SemiBold"), 600), _ => (w!("Inter"), 700) };
    let (name, from, heavy, slant) = match lent(font.cut) {
        Some(t) => (t.name, t.from.clone(), if font.cut == Cut::Thin { 400 } else { i32::from(font.weight) }, t.slant),
        None => (name, f.all.cast()?, heavy, DWRITE_FONT_STYLE_NORMAL),
    };
    let form = f.make.CreateTextFormat(name, &from, DWRITE_FONT_WEIGHT(heavy), slant, DWRITE_FONT_STRETCH_NORMAL, px, w!("en-us"))?;
    form.SetWordWrapping(if wide.is_some() { DWRITE_WORD_WRAPPING_EMERGENCY_BREAK } else { DWRITE_WORD_WRAPPING_NO_WRAP })?;
    let l: IDWriteTextLayout2 = f.make.CreateTextLayout(s, &form, wide.unwrap_or(100000.), 100000.)?.cast()?;
    l.SetFontFallback(&f.others)?;
    let whole = DWRITE_TEXT_RANGE { startPosition: 0, length: s.len() as u32 };
    if font.spacing != 0. { l.SetCharacterSpacing(0., font.spacing * k, 0., whole)?; }
    if font.spacing != 0. || font.tabular {
        let t = f.make.CreateTypography()?;
        let set = |tag, on| t.AddFontFeature(DWRITE_FONT_FEATURE { nameTag: tag, parameter: on });
        set(DWRITE_FONT_FEATURE_TAG_KERNING, 1)?;
        if font.tabular { set(DWRITE_FONT_FEATURE_TAG_TABULAR_FIGURES, 1)?; }
        // Letters that are set apart do not grow together.
        if font.spacing != 0. { set(DWRITE_FONT_FEATURE_TAG_STANDARD_LIGATURES, 0)?; set(DWRITE_FONT_FEATURE_TAG_CONTEXTUAL_LIGATURES, 0)?; }
        l.SetTypography(&t, whole)?;
    }
    l.cast()
}

/// How wide a line is, css px.
pub fn wide(s: &str, font: &Font, k: f32) -> f32 { if s.is_empty() { 0. } else { shape(s, font, k).map_or(0., |l| l.wide / k) } }
/// Lays out one line. `k`: pixels for one css px.
pub fn shape(s: &str, font: &Font, k: f32) -> Option<Line> {
    let f = fonts()?;
    let s: Vec<u16> = s.encode_utf16().collect();
    unsafe { shape_in(f, &s, font, k) }.ok()
}
unsafe fn shape_in(f: &Fonts, s: &[u16], font: &Font, k: f32) -> Result<Line> {
    let l = layout(f, s, font, font.size * k, k, None)?;
    let mut n = 0;
    let _ = l.GetClusterMetrics(None, &mut n);
    let mut groups = vec![DWRITE_CLUSTER_METRICS::default(); n as usize];
    if n > 0 { l.GetClusterMetrics(Some(&mut groups), &mut n)?; }
    let mut m = DWRITE_TEXT_METRICS::default();
    l.GetMetrics(&mut m)?;
    let take: IDWriteTextRenderer = Taker { make: f.make.cast()?, runs: RefCell::default() }.into();
    l.Draw(None, &take, 0., 0.)?;
    let t: &Taker_Impl = take.cast_object_ref::<Taker>()?;
    let mut line = DWRITE_LINE_METRICS::default();
    l.GetLineMetrics(Some(std::slice::from_mut(&mut line)), &mut n)?;
    let mut runs = t.runs.take();
    for r in &mut runs { for g in &mut r.letters { g.2 -= line.baseline; } }
    Ok(Line { wide: m.widthIncludingTrailingWhitespace, runs, groups: groups.iter().map(|g| (g.length as usize, g.width)).collect() })
}

/// Where the lines of a longer text begin and end (utf-16 units, without the space at the end), broken at `wide` pixels.
pub fn wrap(s: &[u16], font: &Font, k: f32, wide: f32) -> Vec<(usize, usize)> {
    let Some(f) = fonts() else { return vec![] };
    let read = || -> Result<Vec<DWRITE_LINE_METRICS>> { unsafe {
        let l = layout(f, s, font, font.size * k, k, Some(wide.max(1.)))?;
        let mut n = 0;
        let _ = l.GetLineMetrics(None, &mut n);
        let mut all = vec![DWRITE_LINE_METRICS::default(); n as usize];
        l.GetLineMetrics(Some(&mut all), &mut n)?;
        Ok(all)
    } };
    let mut at = 0;
    read().unwrap_or_default().iter().map(|m| { let from = at; at += m.length as usize; (from, at.saturating_sub(m.trailingWhitespaceLength as usize).max(from)) }).collect()
}

/// Takes the letters out of a layout.
#[implement(IDWriteTextRenderer)]
struct Taker { make: IDWriteFactory2, runs: RefCell<Vec<Run>> }
#[allow(non_snake_case)]
impl IDWritePixelSnapping_Impl for Taker_Impl {
    fn IsPixelSnappingDisabled(&self, _: *const core::ffi::c_void) -> Result<BOOL> { Ok(true.into()) }
    fn GetCurrentTransform(&self, _: *const core::ffi::c_void, m: *mut DWRITE_MATRIX) -> Result<()> { unsafe { *m = DWRITE_MATRIX { m11: 1., m22: 1., ..Default::default() }; } Ok(()) }
    fn GetPixelsPerDip(&self, _: *const core::ffi::c_void) -> Result<f32> { Ok(1.) }
}
#[allow(non_snake_case)]
impl IDWriteTextRenderer_Impl for Taker_Impl {
    #[allow(clippy::too_many_arguments)]
    fn DrawGlyphRun(&self, _: *const core::ffi::c_void, x: f32, y: f32, mode: DWRITE_MEASURING_MODE, run: *const DWRITE_GLYPH_RUN, about: *const DWRITE_GLYPH_RUN_DESCRIPTION, _: Ref<IUnknown>) -> Result<()> { unsafe {
        let mut runs = self.runs.borrow_mut();
        let Ok(pile) = self.make.TranslateColorGlyphRun(x, y, run, Some(about), mode, None, 0) else { runs.extend(letters(&*run, x, y, None)); return Ok(()) };
        while pile.MoveNext()?.as_bool() {
            let r = &*pile.GetCurrentRun()?;
            let c = (r.paletteIndex != 0xffff).then_some(Colour { r: r.runColor.r, g: r.runColor.g, b: r.runColor.b, a: r.runColor.a });
            runs.extend(letters(&r.glyphRun, r.baselineOriginX, r.baselineOriginY, c));
        }
        Ok(())
    } }
    fn DrawUnderline(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_UNDERLINE, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
    fn DrawStrikethrough(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: *const DWRITE_STRIKETHROUGH, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
    fn DrawInlineObject(&self, _: *const core::ffi::c_void, _: f32, _: f32, _: Ref<IDWriteInlineObject>, _: BOOL, _: BOOL, _: Ref<IUnknown>) -> Result<()> { Ok(()) }
}

unsafe fn letters(r: &DWRITE_GLYPH_RUN, x: f32, y: f32, colour: Option<Colour>) -> Option<Run> {
    let (n, face) = (r.glyphCount as usize, r.fontFace.as_ref()?);
    if n == 0 || r.glyphIndices.is_null() { return None; }
    let (ids, back) = (std::slice::from_raw_parts(r.glyphIndices, n), r.bidiLevel % 2 == 1);
    let steps = (!r.glyphAdvances.is_null()).then(|| std::slice::from_raw_parts(r.glyphAdvances, n));
    let moved = (!r.glyphOffsets.is_null()).then(|| std::slice::from_raw_parts(r.glyphOffsets, n));
    let (mut at, mut letters) = (x, Vec::with_capacity(n));
    for i in 0..n {
        let (step, o) = (steps.map_or(0., |s| s[i]), moved.map_or(DWRITE_GLYPH_OFFSET::default(), |m| m[i]));
        if back { at -= step; }
        letters.push((ids[i], if back { at - o.advanceOffset } else { at + o.advanceOffset }, y - o.ascenderOffset));
        if !back { at += step; }
    }
    Some(Run { face: face.clone(), size: r.fontEmSize, letters, colour })
}

/// A line as a picture (premultiplied BGRA). x and y: from the whole pixel in which the line begins, and from the pixel row on which the letters stand.
pub struct Drawn { pub x: i32, pub y: i32, pub w: u32, pub h: u32, pub bits: Vec<u8> }

/// `part`: how far behind that whole pixel the line begins (0 to 1). The alpha of the ink is left out. `shown`: how a colour is given to the screen.
pub fn draw(l: &Line, part: f32, ink: Colour, shown: &dyn Fn(Colour) -> Colour) -> Option<Drawn> { unsafe { print(&l.runs, part, ink, shown) } }

unsafe fn print(runs: &[Run], part: f32, ink: Colour, shown: &dyn Fn(Colour) -> Colour) -> Option<Drawn> {
    let f = fonts()?;
    let mut all: Vec<(RECT, Vec<u8>, Colour)> = vec![];
    for r in runs {
        let c = r.colour.unwrap_or(ink.a(1.));
        // Chromium moves the edges of letters to whole rows of pixels, but not those of a font that can change its weight (Segoe UI Variable).
        let fit = if r.face.cast::<IDWriteFontFace5>().is_ok_and(|f| f.HasVariations().as_bool()) { DWRITE_GRID_FIT_MODE_DISABLED } else { DWRITE_GRID_FIT_MODE_ENABLED };
        for &(id, x, y) in &r.letters {
            // Chromium knows four places for a letter in a pixel, and whole rows only.
            let at = ((part + x + 0.125) * 4.).floor() / 4.;
            let (left, top) = (at.floor(), (y + 0.5).floor());
            let run = DWRITE_GLYPH_RUN { fontFace: std::mem::ManuallyDrop::new(Some(r.face.clone())), fontEmSize: r.size, glyphCount: 1, glyphIndices: &id, ..Default::default() };
            let made = f.make.CreateGlyphRunAnalysis(&run, None, DWRITE_RENDERING_MODE1(DWRITE_RENDERING_MODE_NATURAL_SYMMETRIC.0), DWRITE_MEASURING_MODE_NATURAL, fit, DWRITE_TEXT_ANTIALIAS_MODE_CLEARTYPE, at - left, 0.);
            drop(std::mem::ManuallyDrop::into_inner(run.fontFace));
            let Ok(a) = made else { continue };
            let Ok(b) = a.GetAlphaTextureBounds(DWRITE_TEXTURE_CLEARTYPE_3x1) else { continue };
            let (w, h) = (b.right - b.left, b.bottom - b.top);
            if w <= 0 || h <= 0 || w > 4096 || h > 4096 { continue; }
            let mut three = vec![0u8; (w * h * 3) as usize];
            if a.CreateAlphaTexture(DWRITE_TEXTURE_CLEARTYPE_3x1, &b, &mut three).is_err() { continue; }
            let (dx, dy) = (left as i32, top as i32);
            all.push((RECT { left: b.left + dx, right: b.right + dx, top: b.top + dy, bottom: b.bottom + dy }, three, c));
        }
    }
    let (x, y) = (all.iter().map(|a| a.0.left).min()?, all.iter().map(|a| a.0.top).min()?);
    let (w, h) = ((all.iter().map(|a| a.0.right).max()? - x) as u32, (all.iter().map(|a| a.0.bottom).max()? - y) as u32);
    if w > 16384 || h > 4096 { return None; }
    let mut out = vec![0u8; (w * h * 4) as usize];
    for (b, three, c) in &all {
        let (wide, lut) = ((b.right - b.left) as usize, &luts()[which(*c)]);
        let c = shown(*c);
        let c = [c.b, c.g, c.r, 1.].map(|v| (v.clamp(0., 1.) * c.a * 255.).round() as u32);
        for (i, row) in three.chunks_exact(wide * 3).enumerate() {
            let from = (((b.top - y) as usize + i) * w as usize + (b.left - x) as usize) * 4;
            for (o, p) in out[from..from + wide * 4].as_chunks_mut::<4>().0.iter_mut().zip(row.as_chunks::<3>().0) {
                // Chromium asks for the three parts of a pixel and takes their mean: a little softer than the plain grey.
                let a = lut[(p[0] as usize + p[1] as usize + p[2] as usize) / 3] as u32;
                if a == 0 { continue; }
                let left = 255 - (c[3] * a + 127) / 255;
                for (o, c) in o.iter_mut().zip(c) { *o = ((c * a + 127) / 255 + (*o as u32 * left + 127) / 255).min(255) as u8; }
            }
        }
    }
    Some(Drawn { x, y, w, h, bits: out })
}

/// Which of the eight corrections belongs to this ink: by its light.
pub fn which(c: Colour) -> usize {
    let l = 0.2126 * light(c.r) + 0.7152 * light(c.g) + 0.0722 * light(c.b);
    ((number(l) * 255.).round().clamp(0., 255.) as usize) >> 5
}
/// The light of a number of the screen (0 to 1), and back: the curve of sRGB.
fn light(v: f32) -> f32 { let v = v.clamp(0., 1.); if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }
fn number(l: f32) -> f32 { if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1. / 2.4) - 0.055 } }
/// The grey says how much of a pixel is covered. Mixed as numbers of the screen, dark letters would become too thin and light ones too fat; this
/// takes that back, for the ink and a ground of the opposite light. Dark ink also gets more contrast. Measured: tests/look.rs.
fn luts() -> &'static [[u8; 256]; 8] {
    static L: OnceLock<[[u8; 256]; 8]> = OnceLock::new();
    L.get_or_init(|| std::array::from_fn(|i| {
        let src = (i << 5 | i << 2 | i >> 1) as f32 / 255.;
        let dst = 1. - src;
        let (a, b) = (light(src), light(dst));
        std::array::from_fn(|v| {
            let v = v as f32 / 255.;
            let v = v + (1. - v) * v * b;
            let out = if (dst - src).abs() < 1. / 256. { v } else { (number(a * v + b * (1. - v)) - dst) / (src - dst) };
            (out * 255.).round().clamp(0., 255.) as u8
        })
    }))
}

/// One of our signs: its line and how high its font reaches (up, down), in pixels.
pub fn sign(code: char, px: f32) -> Option<(Line, f32, f32)> {
    let f = fonts()?;
    unsafe {
        let (mut id, mut m) = (0u16, DWRITE_FONT_METRICS::default());
        f.signs.GetGlyphIndices(&(code as u32), 1, &mut id).ok()?;
        f.signs.GetMetrics(&mut m);
        let mut g = DWRITE_GLYPH_METRICS::default();
        f.signs.GetDesignGlyphMetrics(&id, 1, &mut g, false).ok()?;
        let k = px / m.designUnitsPerEm as f32;
        let line = Line { wide: g.advanceWidth as f32 * k, runs: vec![Run { face: f.signs.clone(), size: px, letters: vec![(id, 0., 0.)], colour: None }], groups: vec![] };
        Some((line, (m.ascent as f32 * k).round(), (m.descent as f32 * k).round()))
    }
}
/// The outline of a line, for signs that are drawn thicker.
pub fn outline(l: &Line, sink: &windows::Win32::Graphics::Direct2D::Common::ID2D1SimplifiedGeometrySink) -> Result<()> {
    for r in &l.runs { for &(id, ..) in &r.letters { unsafe { r.face.GetGlyphRunOutline(r.size, &id, None, None, 1, false, false, sink)?; } } }
    Ok(())
}
