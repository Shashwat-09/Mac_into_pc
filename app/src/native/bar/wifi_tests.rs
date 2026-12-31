//! All networks here are invented, and the adapter too: `first`, `follow` and `flip` stand in the place of the real ones in every test of this program.
use super::*;
use crate::{native::{hud::spoken::reading::{click, note, on_stage, play, reader::Reader, rest, soon, window}, menubar::{Bar, Status, Told, PAGES}, pics::tests::Here, Word}, settings::Skin};
use std::sync::{atomic::{AtomicU32, Ordering::SeqCst}, Mutex};
use std::time::Duration;
use vt_system::{network::{merged, watch_with, Air as Adapter, Pace}, Battery, Wifi};

static OPENED: AtomicU32 = AtomicU32::new(0);
static CLOSED: AtomicU32 = AtomicU32::new(0);
static JOINED: Mutex<Vec<String>> = Mutex::new(vec![]);
static FLIPPED: Mutex<Vec<bool>> = Mutex::new(vec![]);
struct Fake;
impl Drop for Fake { fn drop(&mut self) { CLOSED.fetch_add(1, SeqCst); } }
impl Adapter for Fake {
    fn around(&mut self) -> Around { first() }
    fn scan(&mut self) {}
    fn join(&mut self, profile: &str) -> bool { JOINED.lock().unwrap().push(profile.into()); true }
}
pub fn first() -> Around { on(1, 14) }
pub fn follow(told: impl Fn(News) + Send + 'static) -> Option<Watch> {
    let ms = Duration::from_millis;
    watch_with(|| { OPENED.fetch_add(1, SeqCst); Some(Fake) }, Pace { search: [ms(50), ms(100), ms(150)], later: ms(400), joining: ms(50), patience: ms(1500) }, told)
}
pub fn flip(_: &AppHandle, on: bool) -> Result<(), String> { FLIPPED.lock().unwrap().push(on); Ok(()) }

const NAMES: [&str; 14] = ["Blue Door", "Cardinal Books", "Corner Bakery Guests", "Elm Street 12", "Fern & Fig", "Harbour Office", "Juniper", "Kite Studio", "Lantern", "Maple Dental Reception and Waiting Room 2.4 GHz", "Northside", "Orchard 5G", "Pine Loft", "Quarry House"];
fn net(name: &str, bars: u8, known: bool) -> Net { Net { name: name.into(), bars, secure: name != "Corner Bakery Guests", known, connected: false, profile: if known { format!("{name} profile") } else { String::new() } } }
/// `known` of them known, the first one called Attic; `others` others.
fn on(known: usize, others: usize) -> Around {
    let mine = ["Attic", "Studio Upstairs", "Summer House"].iter().take(known).enumerate().map(|(i, n)| net(n, 4 - i as u8, true));
    Around { state: Reach::On, busy: false, ethernet: None, nets: merged(mine.chain(NAMES.iter().take(others).enumerate().map(|(i, n)| net(n, 4 - (i / 4) as u8, false))).collect()) }
}
fn with(mut a: Around, name: &str) -> Around { for n in &mut a.nets { n.connected = n.name == name; } a.nets = merged(a.nets); a }
fn of(state: Reach) -> Around { Around { state, ..Around::default() } }
const WISH: Wish = Wish { dark: Some(true), skin: Skin::Solid, usual: true, amount: 0.5 };
fn laid(a: Around, looking: bool, wish: Wish, ground: Option<Ground>, k: f32) -> Laid {
    let h = plan(&a, is_on(&a), looking, 1000.).h;
    let at = R::new(ROOM.0, ROOM.1, WIDE, h);
    let pane = glass::pane(ground.as_ref(), at.w, at.h, ROUND, k, &sort(), &wish);
    let window = Rect { x: 0, y: 0, w: ((at.w + 60.) * k) as i32, h: ((at.h + 50.) * k) as i32 };
    Laid { turn: 1, news: News { around: a, looking, joining: None }, ground, pane, wish, at, window, lit: Colour::hex(0x306ee2), tint: Colour::hex(0x3478f6), scale: k, most: 1000. }
}
fn air(a: Around) -> Air { Air::new(laid(a, false, WISH, None, 1.5), None, Box::new(|_| {})) }
fn words(a: &Air) -> Vec<String> { a.names().into_iter().map(|n| n.text).collect() }

#[test]
fn the_sheet_says_what_there_is() {
    let of_state = |a: Around, looking| { let l = laid(a, looking, WISH, None, 1.5); words(&Air::new(l, None, Box::new(|_| {}))) };
    let end = "Wi-Fi Settings\u{2026}";
    assert_eq!(of_state(of(Reach::Off), false), ["Wi-Fi", "Wi-Fi", end]);
    assert_eq!(of_state(of(Reach::On), true), ["Wi-Fi", "Wi-Fi", LOOKING, end]);
    assert_eq!(of_state(of(Reach::On), false), ["Wi-Fi", "Wi-Fi", NOTHING, end]);
    assert_eq!(of_state(of(Reach::None), false), ["Wi-Fi", NO_HARDWARE, end], "no switch without hardware");
    assert_eq!(of_state(of(Reach::Stopped), false), ["Wi-Fi", STOPPED, end], "and none without the service");
    assert_eq!(of_state(of(Reach::Refused), false), ["Wi-Fi", "Wi-Fi", REFUSED, "Location Settings\u{2026}", end]);
    assert_eq!(of_state(with(on(1, 1), "Attic"), false), ["Wi-Fi", "Wi-Fi", "Known Network", "Attic, connected, secured, 4 of 4 bars", "Other Networks", "Blue Door, secured, 4 of 4 bars", end]);
    let all = of_state(on(2, 3), false);
    assert_eq!((all[2].as_str(), all[4].as_str(), all[8].as_str()), ("Known Networks", "Studio Upstairs, secured, 3 of 4 bars", "Corner Bakery Guests, 4 of 4 bars"));
    assert_eq!(of_state(on(0, 1), false)[2], "Other Networks");
    // The cable comes first and does not need Wi-Fi.
    let cable = |state, c| Around { ethernet: Some(c), ..of(state) };
    assert_eq!(of_state(cable(Reach::Off, true), false), ["Wi-Fi", "Wi-Fi", "Ethernet, connected", end]);
    assert_eq!(of_state(cable(Reach::None, true), false), ["Wi-Fi", "Ethernet, connected", NO_HARDWARE, end]);
    assert_eq!(of_state(cable(Reach::On, false), false), ["Wi-Fi", "Wi-Fi", "Ethernet, not connected", NOTHING, end]);
    let both = of_state(Around { ethernet: Some(true), ..with(on(1, 1), "Attic") }, false);
    assert_eq!(both[2..5], ["Ethernet, connected", "Known Network", "Attic, connected, secured, 4 of 4 bars"]);
}

#[test]
fn eight_others_are_seen_and_every_part_can_be_reached() {
    let high = |known, others| plan(&on(known, others), true, false, 1000.);
    assert_eq!((plan(&of(Reach::Off), false, false, 1000.).h, high(1, 8).h, high(1, 14).h), (75., 75. + 11. + 44. + 9. * 32., 75. + 11. + 44. + 9. * 32.));
    assert!(high(1, 14).tall - high(1, 14).list.h == 6. * ROW && plan(&on(3, 14), true, false, 300.).h == 300., "never beyond the screen");
    assert_eq!(plan(&Around { ethernet: Some(true), ..of(Reach::Off) }, false, false, 1000.).h, 75. + 11. + 32.);
    let mut s = air(Around { ethernet: Some(false), ..on(1, 14) });
    for (p, r) in s.spots() {
        let (x, y) = r.mid();
        let seen = !matches!(p, Spot::Net(_)) || s.plan.list.has(x, y);
        assert_eq!(s.at(x + ROOM.0, y + ROOM.1), if seen { Some(p) } else if s.plan.more.has(x, y) { Some(Spot::More) } else { None }, "{p:?}");
    }
    // The keys go through all of them and bring each into sight.
    let n = s.spots().len();
    assert_eq!(n, 18);
    let mut been = vec![];
    for _ in 0..n {
        s.step(1);
        let (p, r) = s.spots().into_iter().find(|p| Some(p.0) == s.hot).unwrap();
        assert!(!matches!(p, Spot::Net(_)) || (r.y >= s.plan.list.y - 0.01 && r.bottom() <= s.plan.list.bottom() + 0.01), "{p:?} {r:?}");
        been.push(p);
    }
    assert!(been[0] == Spot::Switch && been[n - 1] == Spot::More && been.iter().enumerate().all(|(i, p)| !been[..i].contains(p)));
    s.step(1);
    assert_eq!(s.hot, Some(Spot::Switch));
    s.step(i32::MAX);
    s.step(-1);
    assert!(s.scroll > 100. && s.names().iter().filter(|n| n.here).count() == 1 && s.names().iter().any(|n| n.here && n.text.starts_with("Quarry House")));
    s.step(i32::MIN);
    s.step(1);
    assert_eq!((s.hot, s.scroll), (Some(Spot::Cable), 0.));
    s.step(1);
    assert_eq!(s.scroll, 0., "the head comes along");
}

#[test]
fn a_click_joins_a_known_one_and_sends_the_others_to_windows() {
    let mut s = air(with(on(2, 2), "Attic"));
    let of = |s: &Air, name: &str| s.choose(Spot::Net(number_of(("net", name))));
    let open = |to, sorry| Do::End(End::Launch(to, sorry));
    assert_eq!((of(&s, "Attic"), of(&s, "Studio Upstairs"), of(&s, "Nowhere")), (Do::Nothing, Do::Join("Studio Upstairs".into()), Do::Nothing));
    assert_eq!(of(&s, "Blue Door"), open("ms-availablenetworks:", "The list of networks could not open."));
    assert_eq!(s.choose(Spot::More), open("ms-settings:network-wifi", "Wi-Fi Settings could not open."));
    assert_eq!(s.choose(Spot::Cable), open("ms-settings:network-ethernet", "Ethernet Settings could not open."));
    assert_eq!((s.choose(Spot::Place), s.choose(Spot::Switch)), (open("ms-settings:privacy-location", "Location Settings could not open."), Do::Flip(false)));
    s.l.news.joining = Some(("Studio Upstairs".into(), false));
    assert_eq!(of(&s, "Studio Upstairs"), Do::Nothing, "it is on its way");
    assert!(words(&s).contains(&"Studio Upstairs, Connecting\u{2026}, secured, 3 of 4 bars".into()));
    s.l.news.joining = Some(("Studio Upstairs".into(), true));
    assert_eq!(of(&s, "Studio Upstairs"), Do::Join("Studio Upstairs".into()), "once more");
    assert!(words(&s).contains(&"Studio Upstairs, Couldn\u{2019}t Connect, secured, 3 of 4 bars".into()));
    // Switched off, but the adapter still says on: the sheet shows what was asked for.
    s.wish = Some((false, f64::MAX));
    assert!(s.fitted() && !s.on() && s.spots().len() == 2 && s.choose(Spot::Switch) == Do::Flip(true));
}

#[test]
fn the_sign_opens_the_sheet_and_the_others_open_what_they_did() {
    use crate::native::menubar::{fit::Part, lists::View};
    assert_eq!((Bar::view_of(Part::Wifi), Bar::part_of(View::Wifi)), (Some(View::Wifi), Part::Wifi));
    assert!(View::Wifi.is_menu() && !View::Control.is_menu(), "it opens with the press, as our menus do");
    for p in [Part::Battery, Part::Control, Part::Moon, Part::Media, Part::Numbers] { assert_eq!(Bar::view_of(p), Some(View::Control), "{p:?}"); }
    assert_eq!((Bar::view_of(Part::More), Bar::view_of(Part::Clock)), (Some(View::Tray), Some(View::Notes)));
}

#[test]
fn the_sheet_is_read_and_used_on_a_desktop_that_nobody_sees() { play("native::menubar::wifi::tests::part_wifi_sheet"); }
#[test]
#[ignore = "a part of another test"]
fn part_wifi_sheet() {
    if !on_stage() { return; }
    use windows::Win32::{Foundation::{HWND, LPARAM, WPARAM}, UI::WindowsAndMessaging::{PostMessageW, WM_KEYDOWN}};
    let here = Here::new("barwifi", |_, _| {});
    let app = here.app.handle().clone();
    let set = serde_json::from_value(serde_json::to_value(&*lock(&app.state::<AppState>().settings)).unwrap()).unwrap();
    let ours = app.clone();
    let s = vt_draw::open(Look2 { title: "Mac_into_pc menu bar", topmost: true, through: false, focusable: false, class: "MacIntoPcMenuBar" }, move |s| Bar::new(ours, s.clone(), set, Default::default())).unwrap();
    let (k, h) = (f64::from(s.scale()), s.hwnd());
    s.send(Told::Word(Word::Place { area: Rect { x: 0, y: 0, w: (1500. * k) as i32, h: (34. * k) as i32 }, scale: k }));
    s.send(Told::Status(Box::new(Status { wifi: Wifi { available: true, on: true, ssid: None, signal: Some(80) }, ethernet: None, battery: Some(Battery { percent: 64, charging: false, minutes_left: None }), hardware: None, awake: false, media: None })));
    s.send(Told::Word(Word::Show(true)));
    soon("the bar shows", || window("MacIntoPcMenuBar") != 0);
    rest(400);
    let a = Reader::new();
    let place = |name: &str| a.read(h).find(name).unwrap().at;
    let press = |name: &str| { let at = place(name); click(h, at[0] + at[2] / 2, 10, false); };
    let sheet = || window("MacIntoPcSlip");
    let same = || soon("its thread and its connection are gone", || OPENED.load(SeqCst) == CLOSED.load(SeqCst));

    press("Wi-Fi, on");
    soon("the sheet", || sheet() != 0);
    rest(400);
    let f = a.read(sheet());
    note(&f.tree());
    assert!(f.name == "Wi-Fi" && f.find("Attic, secured, 4 of 4 bars").is_some_and(|n| n.press) && f.find("Quarry House, secured, 1 of 4 bars").is_some());
    assert_eq!((a.read(h).find("Wi-Fi, on").unwrap().open, PAGES.lock().unwrap().len(), OPENED.load(SeqCst), CLOSED.load(SeqCst)), (Some(true), 0, 1, 0));
    // Its right edge is that of the sign.
    let (sign, foot) = (place("Wi-Fi, on"), f.find("Wi-Fi Settings\u{2026}").unwrap().at);
    note(&format!("the sign ends at {}, the sheet at {}", sign[0] + sign[2], foot[0] + foot[2] + (PAD * k as f32) as i32));
    // The keys: to the switch, to the first network, and Enter joins it. It never comes to an end here.
    for vk in [40, 40, 13] { unsafe { PostMessageW(Some(HWND(sheet() as _)), WM_KEYDOWN, WPARAM(vk), LPARAM(0)).unwrap(); } }
    soon("it is joined", || *JOINED.lock().unwrap() == ["Attic profile"]);
    rest(200);
    assert!(a.read(sheet()).tree().contains("Attic, Connecting\u{2026}, secured"), "{}", a.read(sheet()).tree());
    soon("it gave up", || a.read(sheet()).tree().contains("Attic, Couldn\u{2019}t Connect, secured"));
    // The switch: only counted here.
    a.press(sheet(), "Wi-Fi");
    soon("switched", || *FLIPPED.lock().unwrap() == [false]);
    rest(200);
    assert!(sheet() != 0);
    // The sign closes it again.
    press("Wi-Fi, on");
    soon("it is gone", || sheet() == 0);
    same();
    // Another network, one that is scrolled away: the list of Windows, and nothing is joined.
    press("Wi-Fi, on");
    soon("the sheet", || sheet() != 0);
    rest(300);
    a.press(sheet(), "Quarry House, secured, 1 of 4 bars");
    soon("it is gone", || sheet() == 0);
    assert_eq!((std::mem::take(&mut *PAGES.lock().unwrap()), JOINED.lock().unwrap().len()), (vec!["ms-availablenetworks:"], 1));
    same();
    // Esc, and closed at once while the search has only begun.
    a.press(h, "Wi-Fi, on");
    soon("the sheet", || sheet() != 0);
    unsafe { PostMessageW(Some(HWND(sheet() as _)), WM_KEYDOWN, WPARAM(27), LPARAM(0)).unwrap(); }
    soon("it is gone", || sheet() == 0);
    rest(300); // a press that comes sooner is taken for the one that closed it
    a.press(h, "Wi-Fi, on");
    soon("the sheet", || sheet() != 0);
    s.send(Told::Word(Word::Dismiss));
    soon("it is gone", || sheet() == 0);
    same();
    assert_eq!(OPENED.load(SeqCst), 4);
    press("Battery 64%");
    assert_eq!(*PAGES.lock().unwrap(), ["control"]);
    s.close();
    note("to the end");
    drop(here);
    std::process::exit(0);
}

/// BAR: a folder with walls/wall.png; the pictures go to its folder wifi.
#[test]
#[ignore = "writes pictures"]
fn pictures() {
    let dir = std::env::var("BAR").expect("BAR");
    let wall = vt_draw::Image::decode(&std::fs::read(format!("{dir}/walls/wall.png")).unwrap()).unwrap();
    std::fs::create_dir_all(format!("{dir}/wifi")).unwrap();
    let all: [(&str, Around, bool); 12] = [
        ("cable", Around { ethernet: Some(true), ..on(1, 3) }, false), ("no-cable", Around { ethernet: Some(false), ..with(on(2, 4), "Attic") }, false), ("only-cable", Around { ethernet: Some(true), ..of(Reach::None) }, false),
        ("connected", with(on(2, 4), "Attic"), false), ("known", on(1, 3), false), ("off", of(Reach::Off), false), ("looking", of(Reach::On), true), ("none", of(Reach::On), false),
        ("refused", of(Reach::Refused), false), ("many", with(on(1, 14), "Attic"), false), ("scrolled", with(on(1, 14), "Attic"), false), ("joining", on(3, 2), false),
    ];
    for (name, a, looking) in all {
        for (tone, dark, skin) in [("dark", true, Skin::Glass), ("light", false, Skin::Glass), ("solid", false, Skin::Solid)] {
            if tone == "solid" && name != "connected" { continue; }
            let (w, h, k) = (380f32, 520f32, 1.5);
            let s = (w / wall.w() as f32).max(h / wall.h() as f32);
            let lie = R::new((w - wall.w() as f32 * s) / 2., (h - wall.h() as f32 * s) / 2., wall.w() as f32 * s, wall.h() as f32 * s);
            let around = vt_draw::render(w + 96., h + 96., 1., |c| c.image(&wall, lie.moved(48., 48.), 1.));
            let ground = (skin == Skin::Glass).then(|| Ground::from_image(&around, R::new(-48. - ROOM.0, -48. - ROOM.1, w + 96., h + 96.)).unwrap());
            let mut x = Air::new(laid(a.clone(), looking, Wish { dark: Some(dark), skin, usual: true, amount: 0.55 }, ground, k), None, Box::new(|_| {}));
            match name {
                "scrolled" => { x.roll(500.); x.hot = x.at(ROOM.0 + 100., ROOM.1 + 200.); }
                "connected" if tone == "light" => x.step(1),
                "known" => { x.step(1); x.step(1); }
                "joining" => x.l.news.joining = Some(("Studio Upstairs".into(), tone == "light")),
                _ => {}
            }
            vt_draw::render(w, h, k, |c| { c.image(&wall, lie, 1.); x.draw(c); }).save_png(format!("{dir}/wifi/{name}-{tone}.png")).unwrap();
        }
    }
}
