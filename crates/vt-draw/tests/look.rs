//! Pictures to lay beside those of a browser. KIT is a folder with text.tsv (made by gen.py there); run with --ignored.
use vt_draw::{render, Align, Colour, Font, Image, R};

#[test]
#[ignore = "writes a picture"]
fn text_page() {
    let dir = std::env::var("KIT").expect("KIT");
    let all = std::fs::read_to_string(format!("{dir}/text.tsv")).unwrap();
    let mut rows = all.lines();
    let head: Vec<f32> = rows.next().unwrap().split('\t').map(|v| v.parse().unwrap()).collect();
    let (h, half) = (head[0], head[1]);
    let mut wide = vec![];
    let t = std::time::Instant::now();
    let i = render(900., h, 1.5, |c| {
        c.fill(R::new(0., 0., 900., half), 0., Colour::hex(0x1e1e1e));
        c.fill(R::new(0., half, 900., h - half), 0., Colour::WHITE);
        c.fill(R::new(0., head[2], 900., head[3] - head[2]), 0., Colour::hex(0x1e1e1e));
        for l in rows {
            let v: Vec<&str> = l.split('\t').collect();
            let n = |i: usize| v[i].parse::<f32>().unwrap();
            let f = Font::new(n(0), n(1) as u16);
            wide.push(c.text(v[6], &f, R::new(n(2), n(3), 850., n(4)), Colour::hex(u32::from_str_radix(v[5], 16).unwrap()), Align::Left));
        }
    });
    println!("{:?}", t.elapsed());
    println!("{wide:?}");
    i.save_png(format!("{dir}/text-kit.png")).unwrap();
}

#[test]
#[ignore = "writes a picture"]
fn shapes_page() {
    let dir = std::env::var("KIT").expect("KIT");
    let (w, dark, g) = (Colour::WHITE, Colour::hex(0x15141a), Colour::hex(0x8a93a6));
    let k = |a: f32| Colour::BLACK.a(a);
    let logo = Image::decode(&std::fs::read(format!("{dir}/page/logo.png")).unwrap()).unwrap();
    let i = render(700., 340., 1.5, |c| {
        c.fill(R::new(0., 0., 700., 340.), 0., g);
        let names = ["wifi", "search", "toggles", "bin", "settings", "check", "right", "moon", "volume", "bluetooth", "folder", "person"];
        for (j, z) in [12f32, 16., 24.].into_iter().enumerate() {
            for (i, n) in names.iter().enumerate() { c.symbol(n, z, 10. + i as f32 * 32.3 + z / 2., 10. + j as f32 * 30.4 + z / 2., if j == 1 { dark } else { w }); }
        }
        c.sign(vt_draw::battery(62., false), 16., 410. + 16. * 1.7 / 2., 20., 0., w);
        c.sign(vt_draw::glyph("check"), 11., 455.5, 17.5, 0.5, w);
        c.sign(vt_draw::glyph("right"), 11., 475.5, 17.5, 0.4, dark);
        c.fill_mac(R::new(10., 110., 64., 64.), 64. * 0.255, w);
        c.crisp(true);
        let r = R::new(90., 110., 64., 64.);
        c.shadow(r, 16., 6., 1., k(0.2)); c.shadow_spread(r, 16., 30., 10., -4., k(0.42)); c.fill(r, 16., Colour::hex(0x1e1e1e));
        let r = R::new(180., 110., 200., 64.);
        c.shadow_spread(r, 12., 14., 4., -2., k(0.5)); c.fill(r, 12., Colour::hex(0x1e1e1e).a(0.5));
        let r = R::new(400., 110., 80., 64.);
        c.stroke_out(r, 12., 0.5, k(0.5)); c.fill(r, 12., w.a(0.3)); c.stroke(r, 12., 0.5, k(0.5));
        c.fill(R::new(10.3, 200.4, 60., 24.), 7., Colour::hex(0x306ee2));
        c.gradient(R::new(90., 200., 80., 40.), 8., 180., &[(0., w), (1., k(0.))]);
        c.gradient(R::new(180., 200., 80., 40.), 0., 60., &[(0., Colour::hex(0xff375f)), (0.4, Colour::hex(0xffd600)), (1., Colour::hex(0x30d158))]);
        c.ring(290., 220., 20., 3.3, 0., 0.3, w); c.ring(290., 220., 20., 3.3, 0.3, 1., w.a(0.22));
        c.circle(340., 220., 20., w);
        c.svg_line("M4.6 3.4h8.8a1.2 1.2 0 0 1 1.2 1.2v6.6H3.4V4.6a1.2 1.2 0 0 1 1.2-1.2ZM1.4 13h15.2", 18., 16., R::new(370., 200., 54., 48.), 1.25, w);
        c.image(&logo, R::new(10., 260., 64., 64.), 1.); c.image(&logo, R::new(90., 260., 32., 32.), 1.);
        let r = R::new(130.4, 260.3, 51., 51.);
        c.image_shadow(&logo, r, 5., 4., k(0.35)); c.image(&logo, r, 1.);
        let f = Font::new(13., 400);
        c.text("Quarterly report and more.docx", &f, R::new(200., 260., 150., 16.), w, Align::Left);
        c.text("Centre", &f, R::new(200., 280., 60., 16.), w, Align::Centre);
        c.text("Right 12", &f, R::new(200., 300., 60., 16.), w, Align::Right);
        c.lines("Lease draft, the fourth version of the year.pdf", &Font::new(12., 500).line(15.), R::new(360., 260., 96., 30.), w, Align::Centre, 2);
        c.lines("AVeryLongNameWithoutAnySpace_2026.jpg and", &Font::new(12., 400).line(15.), R::new(360., 300., 96., 60.), w, Align::Left, 9);
        c.text("11:41:17", &f.tabular(), R::new(480., 260., 200., 20.), w, Align::Left);
        c.text("About This PC — नमस्ते फ़ाइल", &f.em(-0.02), R::new(480., 280., 200., 20.), w, Align::Left);
        c.text("Party 🎉 done ગુજરાતી 日本語", &f, R::new(480., 300., 200., 20.), w, Align::Left);
    });
    i.save_png(format!("{dir}/shapes-kit.png")).unwrap();
}

#[test]
#[ignore = "writes a picture"]
fn thin_page() {
    let dir = std::env::var("KIT").expect("KIT");
    let i = render(400., 120., 1.5, |c| {
        c.fill(R::new(0., 0., 400., 60.), 0., Colour::hex(0x1e1e1e)); c.fill(R::new(0., 60., 400., 60.), 0., Colour::WHITE);
        for (y, ink) in [(4., Colour::WHITE), (64., Colour::hex(0x15141a))] {
            let f = Font::new(44., 400).thin();
            println!("{} {}", c.text("21\u{b0}", &f.em(-0.01), R::new(10., y, 100., 42.), ink, Align::Left), c.text("2:09", &f.em(-0.02).tabular(), R::new(120., y, 120., 48.), ink, Align::Left));
            c.text("22", &f.em(-0.02), R::new(260., y, 100., 46.), ink, Align::Left);
        }
    });
    i.save_png(format!("{dir}/thin-kit.png")).unwrap();
}

#[test]
#[ignore = "writes a picture"]
fn soft_page() {
    let dir = std::env::var("KIT").expect("KIT");
    let k = |a: f32| Colour::BLACK.a(a);
    let logo = Image::decode(&std::fs::read(format!("{dir}/page/logo.png")).unwrap()).unwrap();
    let i = render(420., 130., 1.5, |c| {
        c.fill(R::new(0., 0., 420., 130.), 0., Colour::hex(0x9fb0c8));
        let (f, r) = (Font::new(13., 500), R::new(10., 8., 200., 18.));
        for (b, dy, a) in [(2., 0., 0.5), (5., 1., 0.55), (12., 0., 0.35)] { c.text_shadow("Finder  File  Edit", &f, r, b, dy, k(a), Align::Left); }
        c.text("Finder  File  Edit", &f, r, Colour::WHITE, Align::Left);
        let (f, r) = (Font::new(12., 500).line(15.), R::new(10., 40., 90., 30.));
        c.lines_shadow("Quarterly report.docx and more", &f, r, 2.5, 1., k(0.5), Align::Centre, 2);
        c.lines("Quarterly report.docx and more", &f, r, Colour::WHITE, Align::Centre, 2);
        c.sign_shadow(vt_draw::glyph("wifi"), 16., 148., 58., 3., 0., k(0.4)); c.symbol("wifi", 16., 148., 58., Colour::WHITE);
        // a group that fades as one, a clip, a zoom
        c.save(); c.fade(R::new(180., 40., 100., 40.), 0.5); c.fill(R::new(180., 40., 60., 40.), 8., Colour::WHITE); c.fill(R::new(210., 40., 60., 40.), 8., Colour::hex(0xff375f)); c.restore();
        c.save(); c.clip(R::new(300., 40., 50., 40.), 12.); c.image(&logo, R::new(290., 30., 70., 70.), 1.); c.restore();
        c.save(); c.zoom(1.5, 40., 105.); c.text("Zoomed", &Font::new(13., 600), R::new(10., 97., 60., 16.), Colour::WHITE, Align::Centre); c.fill(R::new(75., 97., 16., 16.), 4., Colour::WHITE); c.restore();
        c.image_round(&logo, R::new(200., 90., 32., 32.), 16., 1.); c.image_mask(&logo, R::new(250., 90., 32., 32.), Colour::hex(0x15141a));
    });
    i.save_png(format!("{dir}/soft-kit.png")).unwrap();
}

/// The menus of today beside ours: KIT/wall-<w>x<h>.png is the wallpaper alone, m-<name>.png the page with the menu.
#[test]
#[ignore = "writes pictures"]
fn menus() {
    use vt_draw::menu::{draw, Anchor, Bar, Item, Style};
    let dir = std::env::var("KIT").expect("KIT");
    let load = |n: &str| Image::decode(&std::fs::read(format!("{dir}/{n}.png")).unwrap()).unwrap();
    for (theme, dark, solid) in [("dark", true, false), ("light", false, false), ("solid-dark", true, true), ("solid-light", false, true)] {
        let one = |name: &str, w: f32, h: f32, at: (f32, f32), anchor: Anchor, items: Vec<Item>, bar: Bar, keys: &[u16]| {
            let wall = load(&format!("wall-{w}x{h}"));
            // The sample page of the desktop lays the whole picture into its window, however wide that is.
            let behind = if anchor == Anchor::Point { Image::decode(&std::fs::read(format!("{dir}/wall.jpg")).unwrap()).unwrap() } else { wall.scaled((w / 3.) as u32, (h / 3.) as u32).blurred(9.) };
            let style = Style { dark, solid, accent: Colour::hex(0x306ee2), behind: Some(behind) };
            let i = render(w, h, 1.5, |c| { c.image(&wall, R::new(0., 0., w, h), 1.); draw(c, (w, h), at, anchor, items, &style, bar, keys); });
            i.save_png(format!("{dir}/k-{name}-{theme}.png")).unwrap();
        };
        let sort = || Item::sub("Sort By", vec![Item::new("None", 1).checked(true), Item::line(), Item::new("Name", 2).checked(false), Item::new("Kind", 3).checked(false), Item::new("Date Modified", 4).checked(false), Item::new("Date Created", 5).checked(false), Item::new("Size", 7).checked(false)]);
        let ground = || vec![Item::new("New Folder", 1), Item::line(), Item::new("Get Info", 2), Item::new("Change Wallpaper\u{2026}", 3), Item::line(), sort(), Item::new("Clean Up", 4), Item::new("Show View Options", 5)];
        one("desk", 700., 520., (60., 60.), Anchor::Point, ground(), Bar::default(), &[]);
        one("desksub", 700., 520., (60., 60.), Anchor::Point, ground(), Bar::default(), &[40, 40, 40, 40, 39]);
        let app = || vec![Item::new("Inbox", 1), Item::new("Weather for Saturday", 2).low(), Item::line(), Item::new("New Window", 3), Item::line(), Item::sub("Options", vec![Item::new("Remove from Dock", 4), Item::new("Show in Finder", 5), Item::new("Change Icon\u{2026}", 6)]), Item::line(), Item::new("Show All Windows", 7), Item::new("Hide", 8), Item::new("Quit", 9)];
        one("dock", 900., 420., (350., 332.6667), Anchor::Dock, app(), Bar::default(), &[]);
        one("docksub", 900., 420., (350., 332.6667), Anchor::Dock, app(), Bar::default(), &[40, 40, 40, 40, 39]);
        let docs = ["Lease draft v4.pdf", "Quarterly notes.docx", "prices.csv", "IMG_2041.jpg", "Site plan, revision C.pdf"].iter().enumerate().map(|(i, n)| Item::new(*n, 20 + i as u32).symbol("file"));
        let main = vec![Item::new("About This PC", 1).symbol("laptop"), Item::line(), Item::new("System Settings\u{2026}", 2).symbol("cog"), Item::new("App Store", 3).symbol("store"), Item::line(), Item::sub("Recent Items", std::iter::once(Item::head("Documents")).chain(docs).collect()), Item::line(),
            Item::new("Force Quit\u{2026}", 4).keys("Ctrl+Alt+Esc"), Item::line(), Item::new("Sleep", 5), Item::new("Restart\u{2026}", 6), Item::new("Shut Down\u{2026}", 7), Item::line(), Item::new("Lock Screen", 8).keys("Win+L"), Item::new("Log Out Sam\u{2026}", 9), Item::line(),
            Item::sub("Mac_into_pc", vec![Item::new("Windows Settings\u{2026}", 10), Item::new("Start Screen Saver", 11), Item::line(), Item::new("Quit Mac_into_pc\u{2026}", 12)])];
        one("bar", 620., 460., (30., 6.), Anchor::Bar, main.clone(), Bar { wide: 283., slim: false }, &[]);
        one("barsub", 620., 460., (30., 6.), Anchor::Bar, main, Bar { wide: 283., slim: false }, &[40, 40, 40, 40, 39]);
    }
}
