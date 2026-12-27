//! What the gallery shows, whatever is on this PC: a song, a picture, a place, and today at 10:09. Our own drawings.
use super::{kit::*, when::{self, Now, Wall}};
use vt_draw::{render, Colour, Image, R};
use vt_search::weather::Place;

pub const COVER: u64 = 1;
pub const PHOTO: &str = "sample:evening";
/// Today at 10:09:30, when the hands of a clock stand well.
pub fn now() -> Now { let t = Now::here().t; Now::at(when::moment(&Wall { h: 10, min: 9, s: 30, ..t })) }
pub fn fill(d: &mut Data) {
    d.status = Some(Status { media: Some(Media { title: "Night Drive".into(), artist: "The Long Weekend".into(), app: "Music".into(), playing: true, at: 82, long: 205, art: Some(COVER) }), ..Default::default() });
    d.settings.weather_place = Some(Place { name: "Lisbon".into(), region: "Portugal".into(), lat: 38.72, lon: -9.14, zone: "Europe/Lisbon".into() });
    d.photos.insert(String::new(), Some(vec![PHOTO.into()]));
}
pub fn pic(w: &Want, scale: f32) -> Option<Image> {
    match w { Want::Cover(_) | Want::Back(_) => Some(cover(scale)), Want::Photo { .. } | Want::Thumb { .. } => Some(evening(scale)), _ => None }
}
/// A record sleeve: a low sun behind three bars.
fn cover(scale: f32) -> Image {
    render(164., 164., scale, |c| {
        let all = R::new(0., 0., 164., 164.);
        c.gradient(all, 0., 180., &[(0., Colour::hex(0x2b1b4d)), (0.55, Colour::hex(0xb3446c)), (1., Colour::hex(0xf2a65a))]);
        c.circle(82., 88., 40., Colour::hex(0xffd9a0));
        for (y, h) in [(92., 3.), (102., 5.), (114., 8.)] { c.fill(R::new(36., y, 92., h), 0., Colour::hex(0xc05a68)); }
        c.fill(R::new(0., 128., 164., 36.), 0., Colour::hex(0x24163f));
    })
}
/// Hills in the evening.
fn evening(scale: f32) -> Image {
    render(344., 344., scale, |c| {
        let all = R::new(0., 0., 344., 344.);
        c.gradient(all, 0., 180., &[(0., Colour::hex(0x7f9cc4)), (0.42, Colour::hex(0xf0c8b0)), (0.6, Colour::hex(0xf6ddb6)), (1., Colour::hex(0xf6ddb6))]);
        c.circle(226., 168., 21., Colour::hex(0xfff3d8));
        for (d, k) in [("M0 214C60 176 104 178 160 208S270 232 344 186V344H0Z", 0x8c86a6), ("M0 250C70 214 130 232 190 250S300 246 344 222V344H0Z", 0x5f6487), ("M0 292C80 256 150 270 220 290S310 288 344 272V344H0Z", 0x343c5c)] { c.svg(d, 344., 344., all, Colour::hex(k)); }
    })
}
