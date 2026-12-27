//! What lies in the hand while Windows drags files: their own icons, the first in front, and how many files there are.
//! Without this Windows draws a large white sheet, which hides what one aims at.
use std::{sync::mpsc, time::{Duration, Instant}};

use tauri::AppHandle;
use vt_draw::{render_shown, Align, Colour, Font, Image, R};
use vt_files::ops::Held;

use super::pics;

/// Never more icons than these; the number tells the rest.
pub const MOST: usize = 3;
/// css px: how large one is, how far the next one looks out behind it, and the room around them.
const SIZE: f32 = 64.;
const STEP: f32 = 5.;
const ROOM: f32 = 14.;

/// `icons`: the first of the files. `all`: how many files there are. None: nothing to show, then Windows draws its own.
pub fn picture(icons: &[Image], all: usize, scale: f32) -> Option<Held> {
    if icons.is_empty() { return None; }
    let icons = &icons[..icons.len().min(MOST)];
    let side = SIZE + 2. * ROOM + STEP * (icons.len() - 1) as f32;
    let i = render_shown(side, side, scale, |c| {
        for (n, i) in icons.iter().enumerate().rev() {
            let (w, h) = (i.w() as f32, i.h() as f32);
            if w < 1. || h < 1. { continue; }
            let k = SIZE / w.max(h);
            let at = ROOM + STEP * n as f32;
            c.image(i, R::new(at + (SIZE - w * k) / 2., at + (SIZE - h * k) / 2., w * k, h * k), 0.85);
        }
        if all > 1 {
            let (t, f) = (all.to_string(), Font::new(12., 600).tabular());
            let w = (c.measure(&t, &f) + 10.).max(20.);
            let r = R::new(ROOM + SIZE + 6. - w, ROOM - 6., w, 20.);
            c.fill(r, 10., Colour::hex(0xe8222a));
            c.text(&t, &f, r, Colour::WHITE, Align::Centre);
        }
    });
    let middle = ((ROOM + SIZE / 2.) * scale).round() as i32;
    Some(Held { w: i.w(), h: i.h(), bits: i.bits().to_vec(), at: (middle, middle) })
}

/// The icons of files, from the workers. The mouse is on its way already: what is not here at once is left out.
pub fn icons_of(app: &AppHandle, paths: &[String], scale: f32) -> Vec<Image> {
    let (tx, rx) = mpsc::channel();
    let paths = &paths[..paths.len().min(MOST)];
    for (n, p) in paths.iter().enumerate() {
        let tx = tx.clone();
        pics::icon_later(app, p, (SIZE * scale).ceil() as u32, None, move |i| { let _ = tx.send((n, i.and_then(|i| Image::decode(&i.data)))); });
    }
    drop(tx);
    let end = Instant::now() + Duration::from_millis(200);
    let mut got = vec![None; paths.len()];
    while let Ok((n, i)) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) { got[n] = i; }
    got.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plain(w: u32, h: u32) -> Image { Image::from_bgra(w, h, [200, 100, 50, 255].repeat((w * h) as usize)) }

    #[test]
    fn the_icon_is_in_the_hand_and_the_mouse_holds_its_middle() {
        let p = picture(&[plain(96, 96)], 1, 1.5).unwrap();
        assert_eq!((p.w, p.h, p.at, p.bits.len()), (138, 138, (69, 69), 138 * 138 * 4));
        let alpha = |x: u32, y: u32| p.bits[((y * p.w + x) * 4 + 3) as usize];
        assert!((210..225).contains(&alpha(69, 69)), "{}", alpha(69, 69));
        assert_eq!((alpha(2, 2), alpha(135, 135)), (0, 0), "nothing around it");
    }
    #[test]
    fn many_files_show_three_icons_and_their_number() {
        let one = picture(&[plain(96, 96)], 1, 1.).unwrap();
        let p = picture(&vec![plain(96, 96); 9], 120, 1.).unwrap();
        assert_eq!(p.w, one.w + 2 * STEP as u32);
        let red = |p: &Held| p.bits.as_chunks::<4>().0.iter().filter(|b| b[2] > 180 && b[1] < 90 && b[0] < 90 && b[3] == 255).count();
        assert_eq!(red(&one), 0);
        assert!(red(&p) > 150, "{}", red(&p));
    }
    #[test]
    fn a_long_picture_keeps_its_shape_and_none_leaves_it_to_windows() {
        let p = picture(&[plain(200, 100)], 1, 1.).unwrap();
        let alpha = |x: u32, y: u32| p.bits[((y * p.w + x) * 4 + 3) as usize];
        assert!(alpha(46, 46) > 200 && alpha(18, 46) > 200 && alpha(46, 20) == 0);
        assert!(picture(&[], 3, 1.).is_none());
    }
}
