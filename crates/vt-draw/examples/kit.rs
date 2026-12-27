//! One page with everything the kit can draw, without a window: cargo run -p vt-draw --example kit -- <out.png> [light]
use vt_draw::menu::{self, Anchor, Bar, Item, Style};
use vt_draw::{battery, glyph, render, Align, Colour, Font, Image, R};

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let out = args.next().ok_or("Where to? cargo run -p vt-draw --example kit -- out.png [light]")?;
    let dark = args.next().as_deref() != Some("light");
    let (ink, ground) = if dark { (Colour::WHITE, Colour::hex(0x2b3350)) } else { (Colour::hex(0x15141a), Colour::hex(0xd6def0)) };
    let (blue, k) = (Colour::hex(0x306ee2), Colour::BLACK);
    // A picture of our own: a round sun.
    let px: Vec<u8> = (0..128 * 128u32).flat_map(|i| { let (x, y) = (i % 128, i / 128); let far = x.abs_diff(64).pow(2) + y.abs_diff(64).pow(2); [255, 120 + y as u8, 40 + (x / 2) as u8, if far < 62 * 62 { 255 } else { 0 }] }).collect();
    let sun = Image::from_rgba(128, 128, &px);
    let back = render(960., 620., 0.5, |c| { c.gradient(R::new(0., 0., 960., 620.), 0., 135., &[(0., ground), (1., blue)]); c.circle(700., 420., 160., Colour::hex(0xff9230)); });

    let page = render(960., 620., 1.5, |c| {
        c.image(&back, R::new(0., 0., 960., 620.), 1.);
        for (i, size) in [11., 13., 15., 22., 48.].into_iter().enumerate() {
            for (j, w) in [400, 500, 600, 700].into_iter().enumerate() { c.text("Mac_into_pc 9:41", &Font::new(size, w), R::new(20. + j as f32 * if i == 4 { 300. } else { 120. }, 14. + [0., 18., 38., 60., 92.][i], 290., size * 1.3), ink, Align::Left); }
        }
        c.text("21\u{b0}", &Font::new(44., 400).thin().em(-0.01), R::new(20., 160., 90., 48.), ink, Align::Left);
        c.lines("A name that is much too long for the two lines it may have.docx", &Font::new(12., 500).line(15.), R::new(110., 168., 110., 30.), ink, Align::Centre, 2);
        let r = R::new(230., 168., 150., 18.);
        c.text_shadow("With a soft shadow", &Font::new(13., 600), r, 5., 1., k.a(0.6), Align::Left);
        c.text("With a soft shadow", &Font::new(13., 600), r, Colour::WHITE, Align::Left);
        for (i, n) in ["wifi", "search", "toggles", "bin", "settings", "moon", "volume", "folder"].into_iter().enumerate() { for (j, z) in [12., 16., 24.].into_iter().enumerate() { c.symbol(n, z, 36. + i as f32 * 34., 236. + j as f32 * 28., ink); } }
        c.sign(battery(62., false), 16., 320., 236., 0., ink);
        c.sign(glyph("check"), 16., 320., 264., 0.5, ink);

        c.crisp(true);
        let mac = R::new(20., 330., 64., 64.);
        c.fill_mac(mac, 16.3, Colour::WHITE); c.stroke_mac(mac, 16.3, 1., k.a(0.2));
        let r = R::new(104., 330., 120., 64.);
        c.shadow(r, 12., 6., 1., k.a(0.2)); c.shadow_spread(r, 12., 30., 10., -4., k.a(0.42));
        c.fill(r, 12., Colour::hex(0x1e1e1e)); c.stroke(r, 12., 1., Colour::WHITE.a(0.14));
        c.gradient(R::new(244., 330., 90., 64.), 12., 180., &[(0., blue), (1., blue.a(0.))]);
        c.glow(R::new(20., 414., 90., 64.), 12., 65., 430., 60., 60., &[(0., Colour::hex(0xffd600)), (1., Colour::hex(0xff375f))]);
        c.ring(150., 446., 24., 5., 0., 1., ink.a(0.2)); c.ring_round(150., 446., 24., 5., 0., 0.62, ink);
        c.svg_line("M4.6 3.4h8.8a1.2 1.2 0 0 1 1.2 1.2v6.6H3.4V4.6a1.2 1.2 0 0 1 1.2-1.2ZM1.4 13h15.2", 18., 16., R::new(190., 422., 54., 48.), 1.25, ink);
        c.svg_gradient("M56 24 88 51 56 78V62C36 61 23 66 13 78 13 54 27 40 56 39Z", 100., 100., R::new(258., 414., 64., 64.), (0., 20.), (0., 80.), &[(0., Colour::WHITE), (1., blue)]);
        c.crisp(false);
        for i in 0..5 { let s = 34. + i as f32 * 9.; let r = R::new(20. + i as f32 * 62., 580. - s, s, s); c.image_shadow(&sun, r, 4., 3., k.a(0.4)); c.image(&sun, r, 1.); }
        c.image_mask(&sun, R::new(340., 530., 40., 40.), ink);
        c.save(); c.clip_mac(mac.moved(330., 84.), 16.3); c.image(&sun, mac.moved(330., 84.).inset(-10.), 1.); c.restore();
        c.save(); c.fade(R::new(350., 330., 80., 64.), 0.5); c.fill(R::new(350., 330., 50., 64.), 10., Colour::WHITE); c.fill(R::new(375., 330., 50., 64.), 10., blue); c.restore();

        let style = Style { dark, solid: false, accent: blue, behind: Some(back.scaled(320, 207).blurred(9.)) };
        let items = vec![Item::new("About This PC", 1).symbol("laptop"), Item::line(), Item::new("Copy", 2).keys("Ctrl+C"), Item::new("Paste", 3).keys("Ctrl+V").off(true), Item::sub("Sort By", vec![Item::new("Name", 4).checked(true), Item::new("Size", 5).checked(false)]), Item::line(), Item::new("Delete", 6).danger()];
        menu::draw(c, (960., 620.), (470., 180.), Anchor::Bar, items.clone(), &style, Bar::default(), &[40, 40, 40, 39]);
        menu::draw(c, (960., 620.), (580., 590.), Anchor::Dock, items, &style, Bar::default(), &[40]);
    });
    page.save_png(&out)?;
    println!("{out}: {} x {}", page.w(), page.h());
    Ok(())
}
