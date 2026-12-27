//! What drawing keeps in memory. Alone in this file and so in a program of its own: what other tests leave behind would count too.
use vt_draw::{render, Align, Colour, Font, Image, R};
use windows::Win32::System::{ProcessStatus::*, Threading::GetCurrentProcess};

fn mb() -> f64 {
    let mut c = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
    unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut _, c.cb).unwrap(); }
    c.PrivateWorkingSetSize as f64 / 1048576.
}
/// Twenty different round icons of 128 px.
fn icons() -> Vec<Image> {
    (0..20u32).map(|n| {
        let px: Vec<u8> = (0..128 * 128u32).flat_map(|i| { let (x, y) = (i % 128, i / 128); let far = x.abs_diff(64).pow(2) + y.abs_diff(64).pow(2); [(x * 2) as u8, (y * 2) as u8, (n * 12) as u8, if far < 62 * 62 { 255 } else { 0 }] }).collect();
        Image::from_rgba(128, 128, &px)
    }).collect()
}
/// 1500 x 160 pixels, 20 pictures with 20 shadows, all of them growing and shrinking.
fn dock(all: &[Image], t: f32) -> Image {
    render(1000., 106.67, 1.5, |c| {
        c.shadow_spread(R::new(10., 40., 980., 60.), 20., 30., 10., -4., Colour::BLACK.a(0.4));
        c.fill(R::new(10., 40., 980., 60.), 20., Colour::WHITE.a(0.3));
        for (i, p) in all.iter().enumerate() {
            let s = 44. + 24. * (1. + (t + i as f32 * 0.4).sin()) / 2.;
            let r = R::new(20. + i as f32 * 48., 96. - s, s, s);
            c.image_shadow(p, r, 6., 2., Colour::BLACK.a(0.35));
            c.image(p, r, 1.);
        }
    })
}

#[test]
fn a_thousand_pictures_leave_nothing_behind() {
    let all = icons();
    let start = mb();
    for i in 0..1000 {
        dock(&all, i as f32 * 0.05);
        if i % 5 == 0 { render(300., 60., 1.5, |c| { c.text(&format!("Line {i} of many, 9:41 AM"), &Font::new(13., 500), R::new(0., 0., 300., 20.), Colour::WHITE, Align::Left); }); }
        if i == 9 || i == 499 { println!("after {} pictures {:.1} MB", i + 1, mb()); }
    }
    let end = mb();
    println!("private working set: {start:.1} MB before, {end:.1} MB after");
    if !cfg!(debug_assertions) { assert!(end < 12., "{end}"); }
}
