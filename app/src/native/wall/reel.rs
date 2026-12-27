//! Something with pictures that have their times: a film (film.rs), or a GIF, WebP or PNG that moves. A thread of its own decodes, always a
//! few pictures ahead and never more, so the one that draws never waits for a disk or a decoder. It ends when nobody wants the pictures.
use super::{chip::{Chip, Plates}, film::{self, Lab, Room}};
use image::{codecs::{gif::GifDecoder, png::PngDecoder, webp::WebPDecoder}, metadata::LoopCount, AnimationDecoder, Frames, ImageDecoder, ImageFormat};
use crate::state::lock;
use std::{fs::File, io::{BufReader, Read}, num::NonZeroU32, path::Path, collections::VecDeque, sync::{mpsc::{channel, Receiver}, Arc, Condvar, Mutex}, time::{Duration, Instant}};

/// What a picture lies in until the chip takes it.
pub enum Cells {
    /// In the memory of the chip.
    Chip(Arc<Room>),
    /// Light, then colour at half the size, without gaps. `deep`: 10 bits in 16.
    Plain { w: u32, h: u32, deep: bool, bytes: Vec<u8> },
    /// Red, green, blue, alpha; the first three times the alpha.
    Rgba { w: u32, h: u32, bytes: Vec<u8> },
}
/// `at`: seconds from the beginning.
pub struct Shot { pub at: f64, pub cells: Cells }

pub enum Step { Is(Info), Shot(Shot), /** The last picture was the last. */ Over, Broken(String) }

/// How the pictures of a film have to be shown.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Info {
    /// As it is seen: turned, and with square pixels.
    pub size: (f64, f64),
    /// Left, upper, right and lower edge of the picture in its texture, in pixels.
    pub part: [f64; 4],
    /// Quarter turns to the right.
    pub turns: u32,
    /// From light and colour to red, green and blue. None: it is that already.
    pub colour: Option<[[f32; 4]; 3]>,
    /// As `N` in film.hlsl.
    pub gamut: [[f32; 4]; 3],
    /// Seconds. None: not known, or it does not matter.
    pub length: Option<f64>,
    /// The end goes softly over into the beginning. Otherwise the pictures go on and on by themselves, with times that grow.
    pub soft: bool,
}

/// Longer ones are long enough to hide the seam in a fade.
pub const SOFT: f64 = 6.0;
/// From the decoder to whoever draws: so many pictures at most, and filled up again in one go when no more than so many are left. A chip and a
/// processor that work for a moment and then sleep take less than those that are woken for each picture. What is left has to last while a film
/// begins anew.
struct Belt { steps: Mutex<(VecDeque<Step>, bool, bool)>, moved: Condvar, room: Mutex<(usize, usize)> }
pub struct Feed(Arc<Belt>);
struct Take(Arc<Belt>);
fn belt() -> (Feed, Take) { let b = Arc::new(Belt { steps: Mutex::default(), moved: Condvar::new(), room: Mutex::new((1, 0)) }); (Feed(b.clone()), Take(b)) }
impl Feed {
    pub fn room(&self, most: usize, left: usize) { *lock(&self.0.room) = (most, left); }
    /// Waits for room. False: nobody wants it any more.
    pub fn send(&self, s: Step) -> bool {
        let (most, left) = *lock(&self.0.room);
        let mut b = lock(&self.0.steps);
        if b.0.len() >= most { while b.0.len() > left && !b.2 { b = self.0.moved.wait(b).unwrap_or_else(|e| e.into_inner()); } }
        if b.2 { return false; }
        b.0.push_back(s);
        self.0.moved.notify_all();
        true
    }
}
impl Drop for Feed { fn drop(&mut self) { lock(&self.0.steps).1 = true; self.0.moved.notify_all(); } }
impl Take {
    /// None: there is nothing yet. An error: there will never be anything again.
    fn next(&self, wait: Duration) -> Result<Option<Step>, ()> {
        let until = Instant::now() + wait;
        let mut b = lock(&self.0.steps);
        loop {
            if let Some(s) = b.0.pop_front() {
                if b.0.len() <= lock(&self.0.room).1 { self.0.moved.notify_all(); }
                return Ok(Some(s));
            }
            if b.1 { return Err(()); }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() { return Ok(None); }
            b = self.0.moved.wait_timeout(b, left).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}
impl Drop for Take { fn drop(&mut self) { let mut b = lock(&self.0.steps); b.2 = true; b.0.clear(); self.0.moved.notify_all(); } }
/// Without a next picture for so long nothing will come any more: a drive that is gone.
const DRY: Duration = Duration::from_secs(20);

pub struct Reel {
    pub info: Info,
    from: Take,
    ahead: Option<Shot>,
    pub plates: Plates,
    /// For another one of the same film.
    pub lab: Option<Lab>,
    /// The time of the picture that is on the plate.
    pub at: f64,
    over: bool,
    dry: Option<Instant>,
    gone: Receiver<()>,
}

pub enum Seen { Same, New, Broken(String) }

impl Reel {
    /// The pictures from second `from` on. Waits for the first: never on a thread that somebody waits for. `lab`: for a film; without
    /// one the processor decodes it.
    pub fn open(path: &Path, from: f64, film: bool, lab: Option<Lab>) -> Result<Reel, String> {
        let theirs = lab.clone();
        let ((to, rx), (alive, gone), path) = (belt(), channel::<()>(), path.to_path_buf());
        std::thread::Builder::new().name("wallpaper-decodes".into()).spawn(move || {
            let _alive = alive;
            let done = crate::background::guard(|| if film { film::play(&path, from, theirs.as_ref(), &to) } else { pictures(&path, from, &to) });
            if let Err(e) = done.unwrap_or_else(|| Err("the decoder stopped".into())) { to.send(Step::Broken(e)); }
        }).map_err(|e| e.to_string())?;
        let mut r = Reel { info: Info { size: (1.0, 1.0), part: [0.0; 4], turns: 0, colour: None, gamut: [[0.0; 4]; 3], length: None, soft: false }, from: rx, ahead: None, plates: Plates::default(), lab, at: 0.0, over: false, dry: None, gone };
        while r.ahead.is_none() {
            match r.from.next(DRY) {
                Ok(Some(Step::Is(i))) => r.info = i,
                Ok(Some(Step::Shot(s))) => r.ahead = Some(s),
                Ok(Some(Step::Broken(e))) => return Err(e),
                Ok(Some(Step::Over)) | Err(()) => return Err("there is no picture in it".into()),
                Ok(None) => return Err("it does not begin".into()),
            }
        }
        Ok(r)
    }

    /// Goes on to the picture of second `t`. The first one is always taken.
    pub fn go(&mut self, chip: &Chip, t: f64) -> windows::core::Result<Seen> {
        let mut take = None;
        loop {
            if self.ahead.is_none() && !self.over {
                match self.from.next(Duration::ZERO) {
                    Ok(Some(Step::Shot(s))) => (self.ahead, self.dry) = (Some(s), None),
                    Ok(Some(Step::Is(i))) => { self.info = i; continue; }
                    Ok(Some(Step::Over)) => self.over = true,
                    Ok(Some(Step::Broken(e))) => return Ok(Seen::Broken(e)),
                    Err(()) => return Ok(Seen::Broken("the decoder is gone".into())),
                    Ok(None) => if self.dry.get_or_insert_with(Instant::now).elapsed() > DRY { return Ok(Seen::Broken("it does not go on".into())); },
                }
            }
            match &self.ahead {
                Some(s) if s.at <= t || (self.plates.now().is_none() && take.is_none()) => take = self.ahead.take(),
                _ => break,
            }
        }
        let Some(s) = take else { return Ok(Seen::Same) };
        chip.take_in(&mut self.plates, s.cells)?;
        self.at = s.at;
        Ok(Seen::New)
    }
    /// The time of the next picture. None: it is not there yet, or there is none.
    pub fn next(&self) -> Option<f64> { self.ahead.as_ref().map(|s| s.at) }
    /// The last picture stands, and stays.
    pub fn over(&self) -> bool { self.over && self.ahead.is_none() }

    /// Waits a moment until the decoder has given everything back.
    pub fn end(self) {
        let gone = self.gone;
        drop((self.from, self.ahead, self.plates));
        let _ = gone.recv_timeout(Duration::from_millis(800));
        // The laboratory goes last.
    }
}


// ---------- pictures that move ----------
/// The largest that moves, in pixels: 33 MB for each picture, and four of them are in memory at a time. Larger ones stand still.
const MOST: u64 = 3840 * 2160;
/// The browsers show what wants to be faster than this ten times a second.
const FAST: f64 = 0.0105;

fn frames(path: &Path) -> Result<(Frames<'static>, LoopCount, (u32, u32)), String> {
    let bad = |e: image::ImageError| e.to_string();
    let kind = image::ImageReader::open(path).and_then(|r| r.with_guessed_format()).map_err(|e| e.to_string())?.format();
    let file = BufReader::new(File::open(path).map_err(|e| e.to_string())?);
    let fits = |(w, h): (u32, u32)| if w as u64 * h as u64 <= MOST { Ok((w, h)) } else { Err("its pictures are too large".to_string()) };
    match kind {
        Some(ImageFormat::Gif) => {
            let d = GifDecoder::new(file).map_err(bad)?;
            let s = fits(d.dimensions())?;
            Ok((d.into_frames(), rounds_of_gif(path), s))
        }
        Some(ImageFormat::WebP) => {
            let d = WebPDecoder::new(file).map_err(bad)?;
            if !d.has_animation() { return Err("it does not move".into()); }
            let (n, s) = (d.loop_count(), fits(d.dimensions())?);
            Ok((d.into_frames(), n, s))
        }
        Some(ImageFormat::Png) => {
            let d = PngDecoder::new(file).map_err(bad)?;
            if !d.is_apng().map_err(bad)? { return Err("it does not move".into()); }
            let s = fits(d.dimensions())?;
            let d = d.apng().map_err(bad)?;
            let n = d.loop_count();
            Ok((d.into_frames(), n, s))
        }
        _ => Err("it does not move".into()),
    }
}

/// How often a GIF is shown, as the browsers take it: once when it says nothing, for ever with 0, and with n so often again.
fn rounds_of_gif(path: &Path) -> LoopCount {
    let mut head = Vec::new();
    let _ = File::open(path).map(|f| f.take(4096).read_to_end(&mut head));
    let n = [&b"NETSCAPE2.0\x03\x01"[..], b"ANIMEXTS1.0\x03\x01"].iter().find_map(|name| {
        let at = head.windows(name.len()).position(|w| w == *name)? + name.len();
        Some(u16::from_le_bytes([*head.get(at)?, *head.get(at + 1)?]))
    });
    match n { Some(0) => LoopCount::Infinite, n => LoopCount::Finite(NonZeroU32::MIN.saturating_add(n.unwrap_or(0) as u32)) }
}

/// Has it more than one picture? Reads no more than two of them.
pub fn moves(path: &Path) -> bool {
    frames(path).is_ok_and(|(f, ..)| f.take(2).filter(|f| f.is_ok()).count() == 2)
}

fn pictures(path: &Path, from: f64, to: &Feed) -> Result<(), String> {
    let (mut all, count, (w, h)) = frames(path)?;
    let info = Info { size: (w as f64, h as f64), part: [0.0, 0.0, w as f64, h as f64], turns: 0, colour: None, gamut: [[0.0; 4]; 3], length: None, soft: false };
    let mut rounds = match count { LoopCount::Infinite => u32::MAX, LoopCount::Finite(n) => n.get() };
    if !to.send(Step::Is(info)) { return Ok(()); }
    let (mut at, mut round, mut last) = (0.0, 0.0, None);
    loop {
        let mut any = false;
        for f in all {
            // One bad picture at the end is no reason to show nothing.
            let Ok(f) = f else { if any { break } else { return Err("a picture in it cannot be read".into()) } };
            any = true;
            let (n, d) = f.delay().numer_denom_ms();
            let long = n as f64 / d.max(1) as f64 / 1000.0;
            let long = if long < FAST { 0.1 } else { long };
            let mut bytes = f.into_buffer().into_raw();
            for p in bytes.as_chunks_mut::<4>().0 { if p[3] < 255 { for c in 0..3 { p[c] = (p[c] as u32 * p[3] as u32 / 255) as u8; } } }
            let shot = Shot { at, cells: Cells::Rgba { w, h, bytes } };
            at += long;
            // What is over before `from` is only decoded: the later ones are drawn over it.
            if at > from { last = None; if !to.send(Step::Shot(shot)) { return Ok(()); } } else { last = Some(shot); }
        }
        if !any { return Err("there is no picture in it".into()); }
        rounds = rounds.saturating_sub(1);
        if rounds == 0 {
            if let Some(s) = last { to.send(Step::Shot(s)); }
            to.send(Step::Over);
            return Ok(());
        }
        if matches!(count, LoopCount::Infinite) {
            rounds = u32::MAX;
            // Whole rounds before `from` are not decoded, now that the length of one is known.
            let one = at - round;
            if from > at + one { at += ((from - at) / one).floor() * one; }
        }
        round = at;
        all = frames(path)?.0;
    }
}
