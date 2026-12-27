//! The colours of the screen. In a program of its own, since a profile counts for the whole program; so all of it is one test after the other.
use vt_draw::{render, render_shown, screen, Align, Colour, Font, Image, R};

/// A profile with these primaries (XYZ, D50) and a plain gamma of 2.2, as the screens of laptops bring them.
fn profile(rgb: [[f64; 3]; 3]) -> Vec<u8> {
    let mut b = vec![0u8; 128];
    b[12..24].copy_from_slice(b"mntrRGB XYZ ");
    b[36..40].copy_from_slice(b"acsp");
    b.extend_from_slice(&3u32.to_be_bytes());
    for (i, n) in [b"rXYZ", b"gXYZ", b"bXYZ"].iter().enumerate() { b.extend_from_slice(*n); b.extend_from_slice(&(168 + 20 * i as u32).to_be_bytes()); b.extend_from_slice(&20u32.to_be_bytes()); }
    for c in rgb { b.extend_from_slice(b"XYZ \0\0\0\0"); for v in c { b.extend_from_slice(&((v * 65536.).round() as i32).to_be_bytes()); } }
    b
}
const P3: [[f64; 3]; 3] = [[0.51512, 0.2412, -0.00105], [0.29198, 0.69225, 0.04189], [0.1571, 0.06657, 0.78407]];
const SRGB: [[f64; 3]; 3] = [[0.43607, 0.22249, 0.01392], [0.38515, 0.71687, 0.09708], [0.14307, 0.06061, 0.7141]];

fn near(a: [u8; 4], b: [u8; 3], by: u8) -> bool { a[..3].iter().zip(b).all(|(a, b)| a.abs_diff(b) <= by) }
fn rgb(c: [u8; 3]) -> Colour { Colour::rgb(c[0], c[1], c[2]) }
/// From, and what the pages show on such a screen. The first two were measured there.
const SEEN: [([u8; 3], [u8; 3]); 5] = [([0, 139, 255], [60, 137, 247]), ([253, 190, 14], [243, 192, 68]), ([0, 136, 255], [61, 133, 246]), ([255, 59, 48], [234, 79, 64]), ([255, 204, 0], [247, 205, 71])];

#[test]
fn everything_gets_the_colours_of_the_screen_once() {
    let whole = R::new(0., 0., 24., 24.);
    let fill = |k: Colour| render_shown(24., 24., 1., |c| c.fill(whole, 0., k)).pixel(9, 9);
    let blue = [0u8, 136, 255];
    // Without a profile, with one that cannot be read and with sRGB nothing is converted.
    let dir = std::env::temp_dir().join(format!("vt-draw-colours-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = |n: &str, b: &[u8]| { let p = dir.join(n); std::fs::write(&p, b).unwrap(); p };
    let (p3, srgb, bad, cut) = (file("p3.icm", &profile(P3)), file("srgb.icm", &profile(SRGB)), file("bad.icm", b"no profile"), file("cut.icm", &profile(P3)[..170]));
    for p in [None, Some(&srgb), Some(&bad), Some(&cut), Some(&dir.join("not there"))] {
        assert!(!screen::set_profile(p.map(|p| p.as_path())));
        assert!(screen::cube(9).is_none());
        assert_eq!(fill(rgb(blue))[..3], blue);
    }

    assert!(screen::set_profile(Some(&p3)));
    assert!(!screen::set_profile(Some(&p3)), "the same again is no change");
    for (from, to) in SEEN {
        let c = screen::convert(rgb(from));
        assert!(near([(c.r * 255.).round() as u8, (c.g * 255.).round() as u8, (c.b * 255.).round() as u8, 255], to, 3), "{from:?} {c:?}");
        assert!(near(fill(rgb(from)), to, 3), "{from:?} {:?}", fill(rgb(from)));
        // Every way to bring a colour onto the canvas.
        let k = rgb(from);
        let square = Image::from_rgba(24, 24, &[from[0], from[1], from[2], 255].repeat(576));
        let ways: [(&str, Image); 9] = [
            ("gradient", render_shown(24., 24., 1., |c| c.gradient(whole, 0., 180., &[(0., k), (1., k)]))),
            ("glow", render_shown(24., 24., 1., |c| c.glow(whole, 0., 12., 12., 20., 20., &[(0., k), (1., k)]))),
            ("mac", render_shown(24., 24., 1., |c| c.fill_mac(whole, 4., k))),
            ("svg", render_shown(24., 24., 1., |c| c.svg("M0 0H24V24H0Z", 24., 24., whole, k))),
            ("picture", render_shown(24., 24., 1., |c| c.image(&square, whole, 1.))),
            ("round picture", render_shown(24., 24., 1., |c| c.image_round(&square, whole, 4., 1.))),
            ("smaller picture", render_shown(24., 24., 1., |c| c.image(&square.scaled(96, 96), whole, 1.))),
            ("only its shape", render_shown(24., 24., 1., |c| c.image_mask(&square, whole, k))),
            // Drawn aside first, taken apart and put together again: still once.
            ("by way of render", { let i = render(24., 24., 1., |c| c.image(&square, whole, 1.)); assert_eq!(i.pixel(9, 9)[..3], from); let i = Image::from_bgra(24, 24, i.bits().to_vec()); render_shown(24., 24., 1., |c| c.image(&i, whole, 1.)) }),
        ];
        for (n, i) in ways { assert!(near(i.pixel(9, 9), to, 3), "{n}: {from:?} {:?}", i.pixel(9, 9)); }
        // The middle of a thick letter.
        let i = render_shown(60., 60., 1., |c| { c.text("\u{2014}", &Font::new(60., 700), R::new(0., 0., 60., 60.), k, Align::Centre); });
        let most = (0..3600).map(|n| i.pixel(n % 60, n / 60)).max_by_key(|p| p[3]).unwrap();
        assert!(most[3] == 255 && near(most, to, 3), "text: {from:?} {most:?}");
    }

    // White and every grey stay exactly as they are.
    for v in 0..=255u8 {
        assert_eq!(fill(Colour::rgb(v, v, v))[..3], [v; 3]);
        let mut p = [v, v, v, 255, v / 2, v / 2, v / 2, 128];
        let was = p;
        screen::convert_pixels(&mut p);
        assert_eq!(p, was);
    }

    // The edge of a picture fades out: every pixel keeps its alpha and has the colour of the middle, neither darker nor lighter.
    let mut soft = vec![];
    for a in 0..=255u32 { for c in [255u32, 136, 0, 255] { soft.push(((c * a + 127) / 255) as u8); } }
    let was = soft.clone();
    screen::convert_pixels(&mut soft);
    let to = screen::convert(rgb(blue));
    for (a, (p, w)) in soft.as_chunks::<4>().0.iter().zip(was.as_chunks::<4>().0).enumerate() {
        assert_eq!((p[3], w[3]), (a as u8, a as u8));
        for (v, k) in [(p[2], to.r), (p[1], to.g), (p[0], to.b)] { assert!(v <= p[3] && (v as f32 - k * a as f32).abs() <= 2.5, "alpha {a}: {p:?}"); }
    }

    // What comes from the screen is drawn as it is, also when it was reworked.
    let copy = Image::from_rgba(24, 24, &[0, 136, 255, 255].repeat(576)).of_screen();
    for i in [copy.clone(), copy.scaled(48, 48), copy.blurred(2.), copy.cut(0, 0, 24, 24), copy.with_bits(24, 24, copy.bits().to_vec())] {
        assert!(i.is_of_screen());
        assert_eq!(render_shown(24., 24., 1., |c| c.image(&i, whole, 1.)).pixel(9, 9)[..3], blue);
    }
    let i = render_shown(24., 24., 1., |c| { c.save(); c.of_screen(true); c.fill(R::new(0., 0., 12., 24.), 0., rgb(blue)); c.restore(); c.fill(R::new(12., 0., 12., 24.), 0., rgb(blue)); });
    assert!(i.pixel(5, 5)[..3] == blue && near(i.pixel(18, 5), [61, 133, 246], 3));

    // Drawn aside a picture stays sRGB, also while there is a profile.
    assert_eq!(render(24., 24., 1., |c| c.fill(whole, 0., rgb(blue))).pixel(9, 9)[..3], blue);

    let cube = screen::cube(17).unwrap();
    assert_eq!((cube.len(), &cube[..4], &cube[cube.len() - 4..]), (17 * 17 * 17 * 4, &[0, 0, 0, 255][..], &[255; 4][..]));
    let at = |r: usize, g: usize, b: usize| { let i = (r + 17 * g + 289 * b) * 4; [cube[i], cube[i + 1], cube[i + 2], 255] };
    let c = screen::convert(Colour { r: 1., g: 0.25, b: 0., a: 1. });
    assert!(near(at(16, 4, 0), [c.r, c.g, c.b].map(|v| (v * 255.).round() as u8), 0));

    cost();
    // The profile goes: what was kept for it goes too.
    let square = Image::from_rgba(24, 24, &[0, 136, 255, 255].repeat(576));
    let draw = || render_shown(24., 24., 1., |c| c.image(&square, whole, 1.)).pixel(9, 9);
    assert!(near(draw(), [61, 133, 246], 3));
    assert!(screen::set_profile(None));
    assert_eq!(draw()[..3], blue);
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An icon is converted once; the frames of a moving dock cost what they cost without a profile.
fn cost() {
    let px: Vec<u8> = (0..128 * 128u32).flat_map(|i| { let (x, y) = (i % 128, i / 128); let far = x.abs_diff(64).pow(2) + y.abs_diff(64).pow(2); [(x * 2) as u8, (y * 2) as u8, (x ^ y) as u8, (4096u32.saturating_sub(far) / 2).min(255) as u8] }).collect();
    let icons: Vec<Image> = (0..20).map(|_| Image::from_rgba(128, 128, &px)).collect();
    let t = std::time::Instant::now();
    for _ in 0..100 { let mut b = icons[0].bits().to_vec(); screen::convert_pixels(&mut b); std::hint::black_box(b); }
    let one = t.elapsed().as_secs_f64() * 10.;
    let dock = |shown: bool, t: f32| {
        let draw = |c: &mut vt_draw::Canvas| {
            c.fill(R::new(10., 40., 980., 60.), 20., Colour::hex(0x306ee2).a(0.3));
            for (i, p) in icons.iter().enumerate() { let s = 44. + 24. * (1. + (t + i as f32 * 0.4).sin()) / 2.; let r = R::new(20. + i as f32 * 48., 96. - s, s, s); c.image_shadow(p, r, 6., 2., Colour::BLACK.a(0.35)); c.image(p, r, 1.); }
        };
        if shown { render_shown(1000., 106.67, 1.5, draw) } else { render(1000., 106.67, 1.5, draw) }
    };
    let frames = |shown: bool| { for i in 0..20 { dock(shown, i as f32 * 0.05); } let t = std::time::Instant::now(); for i in 0..200 { dock(shown, i as f32 * 0.05); } t.elapsed().as_secs_f64() * 5. };
    let (with, without) = (frames(true), frames(false));
    println!("a picture of 128 x 128, once: {one:.2} ms; one frame of the dock: {with:.2} ms with a profile, {without:.2} ms without");
    if !cfg!(debug_assertions) { assert!(one < 1. && with < without * 1.25 + 0.2, "{one} {with} {without}"); }
}

/// What this PC says of itself: only looks.
#[test]
#[ignore = "depends on the screen"]
fn this_screen() {
    println!("a profile that counts: {}", screen::refresh());
    for (from, to) in SEEN { let c = screen::convert(rgb(from)); println!("{from:?} -> {:?}, wanted {to:?}", [c.r, c.g, c.b].map(|v| (v * 255.).round())); }
}
