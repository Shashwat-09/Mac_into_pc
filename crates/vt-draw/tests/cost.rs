//! How long drawing takes. Run with `--release -- --test-threads 1 --nocapture` for the numbers that count.
use vt_draw::{render, Align, Colour, Font, Image, R};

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
fn a_moving_dock_is_drawn_in_time() {
    let all = icons();
    for i in 0..20 { dock(&all, i as f32 * 0.05); }
    let t = std::time::Instant::now();
    for i in 0..200 { dock(&all, i as f32 * 0.05); }
    let ms = t.elapsed().as_secs_f64() * 1000. / 200.;
    println!("one picture of the dock: {ms:.2} ms");
    if !cfg!(debug_assertions) { assert!(ms < 4., "{ms}"); }
}

/// The first picture of a sheet of 290 x 64 on a new thread, with its shadows and a line of text: Direct2D for the thread and all masks are made for
/// it. Another thread has drawn before, as the bars have in the program: the first of all also waits 15 to 20 ms for Windows to load Direct2D.
#[test]
fn a_first_picture_is_there_at_once() {
    std::thread::spawn(|| render(8., 8., 1., |c| { c.text("a", &Font::new(8., 400), R::new(0., 0., 8., 8.), Colour::WHITE, Align::Left); })).join().unwrap();
    let ms = std::thread::spawn(|| {
        let t = std::time::Instant::now();
        render(380., 160., 1.5, |c| {
            let r = R::new(44., 34., 290., 64.);
            c.shadow(r, 28., 6., 1., Colour::BLACK.a(0.2)); c.shadow_spread(r, 28., 30., 10., -4., Colour::BLACK.a(0.42));
            c.fill(r, 28., Colour::hex(0x1e1e1e)); c.text("Volume", &Font::new(13., 500), r, Colour::WHITE, Align::Centre);
        });
        t.elapsed().as_secs_f64() * 1000.
    }).join().unwrap();
    println!("the first picture of a sheet: {ms:.1} ms");
    if !cfg!(debug_assertions) { assert!(ms < 30., "{ms}"); }
}

/// A menu of the menu bar over a busy picture: laid out, its glass made and drawn, on a new thread.
#[test]
fn a_menu_is_there_at_once() {
    use vt_draw::menu::{draw, Anchor, Bar, Item, Style};
    std::thread::spawn(|| render(8., 8., 1., |c| { c.text("a", &Font::new(8., 400), R::new(0., 0., 8., 8.), Colour::WHITE, Align::Left); })).join().unwrap();
    let px: Vec<u8> = (0..569 * 356u32).flat_map(|i| [(i % 251) as u8, (i / 569) as u8, (i % 83) as u8 * 3, 255]).collect();
    let behind = Image::from_rgba(569, 356, &px).blurred(9.);
    let ms = std::thread::spawn(move || {
        let t = std::time::Instant::now();
        let items = (0..14).flat_map(|i| [Item::new(format!("Line {i} of the menu"), i).keys("Ctrl+K"), Item::line()]).collect();
        render(460., 540., 1.5, |c| draw(c, (1707., 1067.), (40., 6.), Anchor::Bar, items, &Style { dark: true, solid: false, accent: Colour::hex(0x306ee2), behind: Some(behind) }, Bar::default(), &[40]));
        t.elapsed().as_secs_f64() * 1000.
    }).join().unwrap();
    println!("a menu of 14 lines with its glass: {ms:.1} ms");
    if !cfg!(debug_assertions) { assert!(ms < 40., "{ms}"); }
}
