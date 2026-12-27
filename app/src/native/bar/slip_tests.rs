//! BAR: the folder of drawn_tests.rs; slips/ has the page's pictures of these sheets.
use super::*;
use crate::settings::Skin;

fn laid(card: Card, facts: Facts, wish: Wish, ground: Option<Ground>, k: f32) -> Laid {
    let ask = Ask::of(card, 1, facts, k);
    let at = R::new(ROOM.0, ROOM.1, ask.w, ask.h);
    let pane = glass::pane(ground.as_ref(), at.w, at.h, card.radius(), k, &card.sort(), &wish);
    let window = Rect { x: 0, y: 0, w: ((at.w + 60.) * k) as i32, h: ((at.h + 50.) * k) as i32 };
    Laid { turn: 1, ask, ground, pane, wish, at, window, lit: Colour::hex(0x306ee2), tint: Colour::hex(0x3478f6), icon: None, level: Some(("a".into(), 80, false)) }
}
const WISH: Wish = Wish { dark: Some(true), skin: Skin::Solid, usual: true, amount: 0.5 };
fn slip(card: Card) -> Slip { Slip::new(laid(card, Facts::default(), WISH, None, 1.5), None, Box::new(|_| {})) }

#[test]
fn every_part_can_be_reached_and_none_lies_on_another() {
    for card in [Card::Folder, Card::Server, Card::Keys, Card::About, Card::Volume] {
        let s = slip(card);
        let all: Vec<R> = s.spots().iter().map(|p| s.place(*p)).collect();
        for (i, a) in all.iter().enumerate() {
            assert!(a.x >= 5. && a.right() <= s.l.ask.w - 5. && a.bottom() <= s.l.ask.h - 5., "{card:?} {a:?}");
            assert!(!all[i + 1..].iter().any(|b| a.meets(b)), "{card:?}");
            let (x, y) = a.mid();
            assert_eq!(s.at(x + ROOM.0, y + ROOM.1), Some(s.spots()[i]));
        }
    }
}

#[test]
fn a_sentence_makes_room_for_itself() {
    let mut s = slip(Card::Folder);
    let (low, h) = (s.place(Spot::Main).y, s.l.window.h);
    s.say("There is no folder with that name.".into());
    assert_eq!((s.l.ask.h, s.place(Spot::Main).y), (175., low + 40.));
    assert!((s.l.window.h - h - 60).abs() <= 1);
    s.say("This is a much longer sentence that needs two lines to be read as a whole.".into());
    assert_eq!(s.l.ask.h, 191.);
    assert!(s.l.ask.h - 135. <= MORE, "the picture behind reaches so far");
}

#[test]
fn a_long_path_makes_about_higher() {
    let of = |path: &str| Ask::of(Card::About, 1, Facts { path: path.into(), ..Facts::default() }, 1.5);
    assert_eq!((of("").h, of("C:\\Apps\\Revit.exe").h), (160., 178.));
    let long = of("C:\\Program Files\\WindowsApps\\A.Very.Long.Name_1.2.3.0_x64__8wekyb3d8bbwe\\Program.exe");
    assert!(long.long.len() >= 2 && long.h == 164. + 14. * long.long.len() as f32 && long.long.concat().len() > 70, "{:?}", long.long);
    let keys = |n: usize, waits| Ask::of(Card::Keys, 1, Facts { keys: vec![("a", "b"); n], waits, ..Facts::default() }, 1.5).h;
    assert_eq!((keys(10, false), keys(10, true)), (285., 345.));
}

#[test]
#[ignore = "writes pictures"]
fn beside_the_page() {
    let dir = std::env::var("BAR").expect("BAR");
    let wall = Image::decode(&std::fs::read(format!("{dir}/walls/wall.png")).unwrap()).unwrap();
    let keys = lists::shortcuts(lists::Keys { win_key: false, space: true, shots: true, force: true, switcher: true, mission: true });
    let app = || Facts { name: "Revit".into(), path: "C:\\Apps\\Revit.exe".into(), count: 1, ..Facts::default() };
    for (name, card, facts, dark, skin) in [
        ("folder", Card::Folder, Facts::default(), true, Skin::Glass), ("server", Card::Server, Facts::default(), false, Skin::Glass), ("typed", Card::Folder, Facts::default(), true, Skin::Glass),
        ("keys", Card::Keys, Facts { keys: keys.clone(), ..Facts::default() }, true, Skin::Glass), ("keyswait", Card::Keys, Facts { keys, waits: true, ..Facts::default() }, true, Skin::Solid),
        ("about", Card::About, app(), true, Skin::Glass), ("aboutfinder", Card::About, Facts { name: "Finder".into(), count: 0, ..Facts::default() }, true, Skin::Glass), ("aboutlight", Card::About, app(), false, Skin::Solid),
        ("volume", Card::Volume, Facts::default(), true, Skin::Glass),
    ] {
        // The wallpaper as the page of 640 x 560 lays it down, with 48 more on every side as in `mockGlass`.
        let (w, h, k) = (640f32, 560f32, 1.5);
        let s = (w / wall.w() as f32).max(h / wall.h() as f32);
        let lie = R::new((w - wall.w() as f32 * s) / 2., (h - wall.h() as f32 * s) / 2., wall.w() as f32 * s, wall.h() as f32 * s);
        let around = render(w + 96., h + 96., 1., |c| c.image(&wall, lie.moved(48., 48.), 1.));
        let ground = (skin == Skin::Glass).then(|| Ground::from_image(&around, R::new(-48. - ROOM.0, -48. - ROOM.1, w + 96., h + 96.)).unwrap());
        let wish = Wish { dark: Some(dark), skin, usual: true, amount: 0.5 };
        let mut s = Slip::new(laid(card, facts, wish, ground, k), None, Box::new(|_| {}));
        s.caret = false;
        if name == "typed" { s.field.put("C:\\Nowhere"); s.say("There is no folder with that name.".into()); }
        let icon = std::fs::read(format!("{dir}/slips/icon.png")).ok().and_then(|b| Image::decode(&b));
        s.l.icon = icon;
        render(w, h, k, |c| { c.image(&wall, lie, 1.); s.draw(c); }).save_png(format!("{dir}/slips/ours-{name}.png")).unwrap();
    }
}
