//! The dock without a window: what it does (logic), and pictures and numbers beside those of the page (`#[ignore]`d, see SP/crew/dock/NOTES.md).
use super::{stage::memory, *};
use self::core::{Choice, Drop as Goal, APPS, BIN, DATE};
use crate::settings::PinKind;
use vt_draw::render;

const APP: &str = "C:\\Apps\\";
pub fn window(hwnd: i64, title: &str, app: &str, focused: bool, minimized: bool) -> WindowInfo {
    let exe = format!("{APP}{app}.exe");
    WindowInfo { hwnd, title: title.into(), exe: exe.clone(), aumid: String::new(), app_name: app.into(), target: exe, minimized, maximized: false, focused }
}
fn pin(id: &str, name: &str, target: &str, kind: PinKind, windows: Vec<WindowInfo>) -> DockItem { DockItem { id: id.into(), name: name.into(), target: target.into(), kind, pinned: !id.starts_with('r'), windows } }
/// The sample data of ui/bridge.js.
pub fn sample() -> Vec<DockItem> {
    let app = |id: &str, name: &str, w: Vec<WindowInfo>| pin(id, name, &format!("{APP}{name}.exe"), PinKind::App, w);
    vec![
        pin("p1", "File Explorer", "C:\\Windows\\explorer.exe", PinKind::App, vec![]),
        app("p2", "Chrome", vec![window(13, "Inbox", "Chrome", false, false), window(14, "Weather for Saturday", "Chrome", false, true)]),
        app("p3", "Word", vec![window(12, "Quarterly notes.docx", "Word", false, false)]),
        app("p4", "Revit", vec![window(11, "Site plan, revision C.rvt", "Revit", true, false)]),
        app("p5", "Spotify", vec![]),
        app("r1", "Terminal", vec![window(15, "Terminal", "Terminal", false, false)]),
        pin("p6", "Downloads", "C:\\Users\\me\\Downloads", PinKind::Folder, vec![]),
    ]
}
/// A dock of 1707 x 760 at 1.5 with this list, at rest, time 1000.
fn dock(list: Vec<DockItem>) -> Dock {
    let mut d = Dock::new();
    d.place(1707., 760., 1.5, 0.);
    d.refresh();
    d.run(0.);
    d.heard(1, Ok(list), 1.);
    d.binned(Some(12), 1.);
    let mut t = 1.;
    while d.frame(t) || t < 900. { t += 8.; }
    d.run(1000.); d.frame(1000.);
    d.out.clear();
    d
}
fn mid(d: &Dock, id: &str) -> f64 { d.item(id).unwrap().tx }
const Y: f64 = 725.;
fn play(d: &mut Dock, from: f64, ms: f64) -> f64 { let mut t = from; while t < from + ms { t += 6.; d.run(t); d.frame(t); } t }
fn ids(d: &Dock) -> Vec<String> { d.line().iter().map(|i| i.e.id.clone()).collect() }
fn does(d: &mut Dock) -> Vec<Do> { d.out.drain(..).filter_map(|o| if let Order::Do(x) = o { Some(x) } else { None }).collect() }

// ---------- beside the page ----------
fn scratch() -> String { std::env::var("DOCK").expect("DOCK: the folder with cases.json") }
/// The pictures that the browser made of its sample icons; what is missing is noted for the next run of web.mjs.
fn sample_icon(from: &Source, name: &str, n: u32) -> Option<Image> {
    let (kind, target) = match from { Source::Icon(t) => ("icon", t.as_str()), Source::Folder { target, .. } => ("folder", target.as_str()), Source::Pack("peek") => ("peek", name), Source::Pack(_) => return None };
    let file = format!("{kind}-{}-{n}.png", target.replace(|c: char| !c.is_ascii_alphanumeric(), "_"));
    let i = std::fs::read(format!("{}/img/{file}", scratch())).ok().and_then(|b| Image::decode(&b));
    if i.is_none() { use std::io::Write; let _ = std::fs::OpenOptions::new().create(true).append(true).open(format!("{}/want.txt", scratch())).map(|mut f| writeln!(f, "{file}|{kind}|{target}|{name}|{n}")); }
    i
}
use pics::Source;
fn wallpaper(case: &serde_json::Value) -> Image { Image::decode(&std::fs::read(format!("{}/{}", scratch(), case["wall"].as_str().unwrap_or("wall-mid.jpg"))).unwrap()).unwrap() }
fn mood_of(case: &serde_json::Value) -> Mood {
    let q = case["q"].as_str().unwrap_or("theme=dark");
    let size = case["set"]["icon_size"].as_f64().unwrap_or(54.);
    Mood {
        set: Set { size, magnify: case["set"]["magnify"] != false, ..Set::default() }, dark: !q.contains("theme=light"), skin: if q.contains("solid") { Skin::Solid } else if q.contains("smoke") { Skin::Smoke } else { Skin::Glass }, amount: 0.5,
        face: faces::Look { style: if q.contains("icons=dark") { IconStyle::Dark } else if q.contains("icons=clear") { IconStyle::Clear } else if q.contains("icons=tinted") { IconStyle::Tinted } else { IconStyle::Default }, accent: Colour::hex(0x3478f6) },
        tiles: true, lit: Colour::hex(0x306ee2), turn: 0, paper: 1, forced: None,
    }
}
/// A whole dock as in the program, only without a window: the orders are not carried out.
struct Stage { d: Dock, icons: Icons, look: row::Look, m: Mood, strip: Strip, paper: Image, t: f64 }
impl Stage {
    fn new(case: &serde_json::Value) -> Stage {
        let (m, paper) = (mood_of(case), wallpaper(case));
        let mut list = sample();
        for i in 0..case["more"].as_u64().unwrap_or(0) { let name = ["Zoom", "Slack", "Figma", "Notes", "Maps", "Photos", "Camera", "Clock", "Excel", "Teams"][i as usize % 10].to_string() + &i.to_string(); list.insert(5 + i as usize, pin(&format!("m{i}"), &name, &format!("{APP}{name}.exe"), PinKind::App, vec![])); }
        let mut d = Dock::new();
        d.set = m.set.clone();
        d.place(case["w"].as_f64().map_or(2561., |w| (w * 1.5).ceil()) / 1.5, 760., 1.5, 0.);
        d.refresh(); d.run(0.); d.heard(1, Ok(list), 1.); d.binned(Some(12), 1.);
        if case["notes"] == true { d.noted(Some(vec!["C:\\Apps\\Chrome.exe".into(), "C:\\Apps\\Chrome.exe".into(), "C:\\Apps\\Chrome.exe".into(), "C:\\Apps\\Revit.exe".into()]), 2.); }
        let strip = Strip::of(&paper, &d.g, (d.g.w, 760.));
        let mut s = Stage { d, icons: Icons::default(), look: row::Look::new(), m, strip, paper, t: 0. };
        s.go(700.);
        s
    }
    fn dress(&mut self) {
        for w in self.icons.look(&self.d, &self.m.face, &faces::today(), true) {
            let name = self.d.item(&w.id).map(|i| i.e.name.clone()).unwrap_or_default();
            let got = pics::dress(&w.size, &mut |n| sample_icon(&w.from, &name, n));
            self.icons.came(&self.d, &w, got, true, &self.m.face, 0.);
        }
        let dots: Vec<f64> = self.d.items.iter().filter(|i| !i.e.windows.is_empty()).map(|i| i.tx).collect();
        let p = plate::plate(&self.strip, &self.d.g, &plate::Ask { dark: self.m.dark, skin: self.m.skin, amount: self.m.amount, frosted: false }, &dots);
        self.look.dye(p, self.t, false);
        self.look.names = row::Names::new(self.m.dark, self.m.skin == Skin::Solid, self.m.lit, None);
        for (id, x) in self.d.items.iter().filter(|i| i.unfolded).map(|i| (i.e.id.clone(), i.tx)).collect::<Vec<_>>() { let ink = p.arrow(plate::arrow_other(&self.strip, &p, x)); self.icons.shutter(&self.d, &id, ink, false, &self.m.face); }
        self.look.prepare(&self.d, self.t);
    }
    fn go(&mut self, ms: f64) { let end = self.t + ms; while self.t < end { self.t += 6.; self.d.run(self.t); self.d.frame(self.t); self.dress(); } }
    fn picture(&mut self, over: impl FnOnce(&mut Canvas)) -> Image {
        self.dress();
        let (w, t) = (self.d.g.w as f32, self.t);
        let (pw, ph) = (self.paper.w() as f32, self.paper.h() as f32);
        let k = (w / pw).max(760. / ph);
        render(w, 760., 1.5, |c| {
            c.image(&self.paper, R::new((w - pw * k) / 2., (760. - ph * k) / 2., pw * k, ph * k), 1.);
            row::paint(c, &self.d, &mut self.icons, &self.look, t);
            over(c);
        })
    }
}
fn cases() -> Vec<serde_json::Value> { let all: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(format!("{}/cases.json", scratch())).unwrap()).unwrap(); let only = std::env::var("ONLY").unwrap_or_default(); all.into_iter().filter(|c| c["name"].as_str().unwrap().contains(&only)).collect() }

#[test]
#[ignore = "writes pictures beside those of the page"]
fn beside_the_page() {
    for c in cases().iter().filter(|c| c["ours"] != false) {
        let name = c["name"].as_str().unwrap();
        let mut s = Stage::new(c);
        for m in c["mouse"].as_array().into_iter().flatten() {
            if let Some(p) = m["at"].as_array() { let (x, y) = (p[0].as_f64().unwrap(), p[1].as_f64().unwrap()); s.d.moved(x, y, s.t); s.go(30.); }
        }
        if c["mouse"].is_array() { s.go(320.); }
        let i = s.picture(|_| {});
        i.save_png(format!("{}/ours/{name}.png", scratch())).unwrap();
        // Where every tile is, ours and the page's.
        let page: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{}/web/{name}.json", scratch())).unwrap()).unwrap();
        let (mut theirs, mut ours, mut worst) = (vec![], vec![], 0f64);
        for p in page["items"].as_array().unwrap() {
            let (id, at) = (p["id"].as_str().unwrap(), &p["icon"]);
            let Some(r) = row::tile(&s.d, id) else { println!("  {id} is not here"); continue };
            let n = |i: usize| at[i].as_f64().unwrap();
            for (a, b) in [(n(0), r.x), (n(1), r.y), (n(2), r.w), (n(3), r.h)] { worst = worst.max((a - b as f64).abs()); }
            theirs.push(format!("{:.2}+{:.2}", n(0), n(2))); ours.push(format!("{:.2}+{:.2}", r.x, r.w));
        }
        println!("{name}: at most {worst:.3} css px beside\n  page {}\n  ours {}", theirs.join(" "), ours.join(" "));
        assert!(worst * 1.5 <= 0.5, "{name}: {worst}");
        println!("  veil {} | {:?}", page["veil"], [s.look.plate.veil.r * 255., s.look.plate.veil.g * 255., s.look.plate.veil.b * 255., s.look.plate.veil.a]);
    }
}

// ---------- the row ----------
#[test]
fn finder_first_then_apps_and_date_pins_running_folders_and_the_bin() {
    let d = dock(sample());
    assert_eq!(ids(&d), ["p1", APPS, DATE, "p2", "p3", "p4", "p5", "r1", "p6", BIN]);
    assert_eq!((d.item("p1").unwrap().e.name.as_str(), d.finder.as_deref()), ("Finder", Some("p1")));
    let mut d = dock(sample());
    d.set(Set { date: false, bin: false, ..Set::default() }, 1100.);
    assert_eq!(ids(&d), ["p1", APPS, "p2", "p3", "p4", "p5", "r1", "p6"]);
}
#[test]
fn an_answer_that_is_too_old_counts_no_more_and_a_failed_one_is_asked_again() {
    let mut d = Dock::new();
    d.place(1707., 760., 1.5, 0.);
    d.refresh(); d.refresh(); d.run(0.);
    assert_eq!(d.out.drain(..).filter(|o| matches!(o, Order::Ask(_))).count(), 1);
    d.refresh();
    assert!(d.next().is_some_and(|t| (t - 100.).abs() < 1e-9), "one question per 100 ms");
    d.heard(1, Err("no".into()), 5.);
    // Until it works the Finder and our own tiles stand there.
    assert_eq!(ids(&d), ["finder", APPS, DATE, BIN]);
    d.run(100.);
    d.heard(1, Ok(sample()), 110.);
    assert_eq!(ids(&d).len(), 4, "overtaken by the second question");
    d.heard(2, Ok(sample()), 120.);
    assert_eq!(ids(&d).len(), 10);
    for (turn, wait) in [(3, 1000.), (4, 2000.), (5, 4000.)] {
        let mut t = d.now;
        while !d.out.contains(&Order::Ask(turn)) { if turn == 3 { d.refresh(); } t += 50.; d.run(t); assert!(t < 60000.); }
        d.out.clear();
        d.heard(turn, Err("no".into()), t);
        let next = d.next().unwrap();
        assert!(next - t <= wait + 1., "{turn}: {}", next - t);
    }
    assert_eq!(ids(&d).len(), 10, "what stands there stays");
}
#[test]
fn where_windows_pour_into() {
    let mut d = Dock::new();
    d.place(2561. / 1.5, 760., 1.5, 0.);
    d.refresh(); d.run(0.); d.heard(1, Ok(sample()), 1.); d.run(210.);
    let slots = d.out.iter().find_map(|o| if let Order::Slots(s) = o { Some(s.clone()) } else { None }).unwrap();
    // What the page sent for the same list.
    let page: [(&[i64], f64); 6] = [(&[], 558.), (&[13, 14], 732.), (&[12], 790.), (&[11], 848.), (&[], 906.), (&[15], 964.)];
    assert_eq!(slots.len(), page.len());
    for (s, (hwnds, x)) in slots.iter().zip(page) { assert!(s.hwnds == hwnds && (s.x - x).abs() < 0.01 && (s.y - 696.).abs() < 0.01 && (s.w - 43.333).abs() < 0.01 && s.h == s.w, "{s:?}"); }
    d.out.clear();
    d.layout(); d.run(1000.);
    assert!(!d.out.iter().any(|o| matches!(o, Order::Slots(_))), "only when something is different");
}
/// Where the mouse is taken, as the page sent it: the row at rest, a card and the way between both.
#[test]
fn where_it_takes_the_mouse() {
    let mut d = Dock::new();
    d.place(2561. / 1.5, 760., 1.5, 0.);
    d.refresh(); d.run(0.); d.heard(1, Ok(sample()), 1.);
    d.set(Set { magnify: false, ..Set::default() }, 2.);
    let hot = |d: &mut Dock| d.out.drain(..).filter_map(|o| if let Order::Hot(h, rest) = o { Some((h.iter().map(|r| [r.x, r.y, r.w, r.h].map(|v| v.round() as i32)).collect::<Vec<_>>(), rest)) } else { None }).next_back().unwrap();
    play(&mut d, 2., 100.);
    let (h, rest) = hot(&mut d);
    assert_eq!(h, [[536, 670, 635, 90]]);
    assert!((rest.x - 542.667).abs() < 0.01 && (rest.y - 680.667).abs() < 0.01 && (rest.w - 622.).abs() < 0.01 && rest.h == 74.);
    click(&mut d, "p2", 0, false, 200.);
    d.placed(d.sheet_turn(), mouse::CssRect { x: 534., y: 463., w: 440., h: 197. }, vec![mouse::CssRect { x: 534., y: 463., w: 440., h: 197. }], 210.);
    assert_eq!(hot(&mut d).0, [[536, 670, 635, 90], [534, 463, 440, 197], [534, 660, 440, 21]]);
}
#[test]
fn badges_count_the_notifications_of_an_app() {
    let mut list = sample();
    list[1].windows[0].aumid = "Chrome".into();
    let mut d = dock(list);
    let store = "shell:AppsFolder\\Some.App_1!App";
    d.noted(Some(vec!["Chrome".into(), "chrome".into(), "C:\\Apps\\chrome.exe".into(), "Other".into(), String::new(), store.into()]), 1100.);
    assert_eq!((d.item("p2").unwrap().unread, d.item("p3").unwrap().unread), (3, 0));
    d.noted(Some(vec![]), 1200.);
    assert_eq!(d.item("p2").unwrap().unread, 0);
    assert_eq!([1, 7, 99, 100, 1000].map(core::badge), ["1", "7", "99", "99+", "99+"]);
    assert_eq!([0, 999, 1000, 1234567].map(core::figures), ["0", "999", "1,000", "1,234,567"]);
    assert_eq!(above::rest_words(43, true), "43 More in Finder");
    assert_eq!((above::rest_words(491, false).as_str(), above::rest_words(0, true).as_str()), ("491+ More in Finder", "Open in Finder"));
}
#[test]
fn it_grows_under_the_mouse_and_comes_to_rest() {
    let mut d = dock(sample());
    let x = mid(&d, "p5");
    d.moved(x, Y, 1000.);
    assert!(d.kicked);
    let t = play(&mut d, 1000., 400.);
    assert!((d.wave.scale(&d.g, x) - 1.6).abs() < 1e-6 && d.still(), "it stands while the mouse stands");
    assert_eq!(d.tip.as_ref().unwrap().1, "Spotify");
    d.leave(t);
    play(&mut d, t, 400.);
    assert!(d.wave.k == 0. && d.still() && d.tip.is_none());
    // Above the plate nobody is under the mouse, and with less motion or without the setting nothing grows.
    d.moved(x, 600., 2000.);
    assert!(d.hover.is_none());
    for s in [Set { magnify: false, ..Set::default() }, Set { still: true, ..Set::default() }] {
        d.set(s, 2100.);
        d.moved(x, Y, 2200.); play(&mut d, 2200., 300.);
        assert_eq!(d.wave.k, 0.);
        d.leave(2600.);
    }
}

/// At every size, scale and place the name above an icon is whole: the end of a word is as dense as its beginning.
#[test]
fn no_name_loses_a_letter() {
    for (k, size) in [(1., 54.), (1.25, 48.), (1.5, 43.), (1.5, 54.), (1.75, 43.), (2., 61.)] {
        for name in ["Calendar", "Trash", "Spotify", "Visual Studio Code"] {
            let mut list = sample();
            list[4].name = name.into();
            let mut d = Dock::new();
            d.set.size = size;
            d.place(2560. / k, 760., k, 0.);
            d.refresh(); d.run(0.); d.heard(1, Ok(list), 1.);
            let mut l = row::Look::new();
            for step in 0..12 {
                let t = 100. + step as f64 * 400.;
                d.moved(mid(&d, "p5") - 14. + step as f64 * 2.3, Y, t);
                play(&mut d, t, 160.);
                assert_eq!(d.tip.as_ref().unwrap().1, name);
                l.prepare(&d, t + 170.);
                let (wide, x) = (l.tip.2, d.tip_at("p5", geo::round(l.tip.2)).unwrap().0);
                // The capsule as it is drawn, on whole pixels.
                let left = d.g.snap(x - geo::round(wide) / 2.);
                let seen = (((left + wide) * k + 0.5).floor() - (left * k + 0.5).floor()) / k;
                let mut need = 0.;
                let mut said = String::new();
                render(1., 1., k as f32, |c| { need = c.measure(name, &row::NAME); said = c.cut(name, &row::NAME, row::inner(seen as f32, wide, 320., 22.)); });
                assert!(said == name, "{said} at {k}, {size}, step {step}: {need} in {seen}");
            }
        }
    }
    assert_eq!(row::inner(320., 320., 320., 22.), 298., "one that is too long still gets its dots");
}

// ---------- clicks ----------
fn click(d: &mut Dock, id: &str, button: u8, ctrl: bool, t: f64) { let x = mid(d, id); d.moved(x, Y, t); d.down(x, Y, button, t); d.up(x, Y, button, ctrl, t + 50.); }
#[test]
fn what_a_click_does() {
    let mut d = dock(sample());
    let mut t = 1000.;
    let mut one = |id: &str, button, ctrl| { t += 1000.; d.close(false); click(&mut d, id, button, ctrl, t); let all = does(&mut d); (all.into_iter().next(), d.pop.as_ref().map(|p| (p.what, p.held))) };
    assert_eq!(one("p3", 0, false).0, Some(Do::Window { hwnd: 12, action: "toggle" }));
    assert_eq!(one("p3", 0, true).0, Some(Do::Launch { id: "p3".into(), target: "C:\\Apps\\Word.exe".into(), name: "Word".into() }), "Ctrl opens another one");
    assert!(matches!(one("p3", 1, false).0, Some(Do::Launch { .. })), "so does the middle button");
    assert_eq!(one("p2", 0, false), (None, Some((What::Card, true))), "which of its windows?");
    assert_eq!(one("p1", 0, false).0, Some(Do::Finder { id: "p1".into() }));
    assert_eq!(one(APPS, 0, false).0, Some(Do::Launchpad));
    assert!(matches!(one(DATE, 0, false).0, Some(Do::Today(x)) if x > 8.));
    assert!(matches!(one(BIN, 0, false).0, Some(Do::Launch { target, .. }) if target == "shell:RecycleBinFolder"));
}
#[test]
fn the_finder_brings_its_own_window_back() {
    let mut list = sample();
    let w = |hwnd, minimized, aumid: &str| WindowInfo { aumid: aumid.into(), ..window(hwnd, "Some", "Mac_into_pc", false, minimized) };
    list[0].windows = vec![w(1, false, ""), w(2, true, vt_win::FINDER_ID), w(3, false, vt_win::FINDER_ID)];
    let mut d = dock(list);
    click(&mut d, "p1", 0, false, 1100.);
    assert_eq!(does(&mut d), [Do::Window { hwnd: 3, action: "focus" }]);
    // Without our Finder it is an app like any other.
    d.set(Set { finder: false, ..Set::default() }, 1200.);
    click(&mut d, "p1", 0, false, 2100.);
    assert_eq!(d.pop.as_ref().map(|p| p.what), Some(What::Card));
}
#[test]
fn it_hops_until_the_window_is_there() {
    let mut d = dock(sample());
    click(&mut d, "p5", 0, false, 1000.);
    let up = |d: &Dock, t: f64| d.item("p5").unwrap().hop.map_or(0., |h| h.at(t));
    assert!(up(&d, 1050. + 320.) > 21.9 && up(&d, 1050. + 640.) < 0.01 && up(&d, 1050. + 100.) > 3.);
    does(&mut d);
    click(&mut d, "p5", 0, false, 1400.);
    assert!(up(&d, 1050. + 960.) > 21.9, "a second click does not begin anew");
    // Its window comes in the middle of the third hop: it comes down with that one.
    let mut list = sample();
    list[4].windows = vec![window(20, "Spotify", "Spotify", true, false)];
    d.refresh(); d.run(2500.);
    let turn = d.out.iter().rev().find_map(|o| if let Order::Ask(n) = o { Some(*n) } else { None }).unwrap();
    d.heard(turn, Ok(list), 2600.);
    assert!(!d.item("p5").unwrap().opening && up(&d, 2650.) > 10. && up(&d, 1050. + 3. * 640.) == 0.);
    play(&mut d, 2600., 600.);
    assert!(d.item("p5").unwrap().hop.is_none() && d.still());
    // It did not start: down at once, and a line says so.
    let mut d = dock(sample());
    click(&mut d, "p5", 0, false, 1000.);
    let order = does(&mut d).remove(0);
    d.done(order, Err(String::new()), 1370.);
    assert!(up(&d, 1370.) > 21. && up(&d, 1470.) == 0. && d.note == "Spotify did not open.");
    // Nothing came at all: 8 s.
    let mut d = dock(sample());
    click(&mut d, "p5", 0, false, 1000.);
    let t = play(&mut d, 1050., 7600.);
    assert!(d.item("p5").unwrap().opening);
    play(&mut d, t, 1200.);
    assert!(!d.item("p5").unwrap().opening && d.still());
    // Less motion: only the mark under it pulses.
    let mut d = dock(sample());
    d.set(Set { still: true, ..Set::default() }, 1000.);
    click(&mut d, "p5", 0, false, 1100.);
    assert!(d.item("p5").unwrap().hop.is_none() && d.item("p5").unwrap().pulse.is_some());
}

// ---------- dragging ----------
/// Takes an icon with the mouse and moves it there in small steps.
fn pull(d: &mut Dock, id: &str, to: (f64, f64), t: f64) -> f64 {
    let x = mid(d, id);
    d.moved(x, Y, t); d.down(x, Y, 0, t);
    for i in 1..=20 { let k = i as f64 / 20.; d.moved(x + (to.0 - x) * k, Y + (to.1 - Y) * k, t + i as f64 * 6.); d.frame(t + i as f64 * 6.); }
    t + 200.
}
#[test]
fn pins_change_places() {
    let mut d = dock(sample());
    let to = mid(&d, "p5");
    let t = pull(&mut d, "p2", (to, Y), 1000.);
    assert_eq!(ids(&d), ["p1", APPS, DATE, "p3", "p4", "p5", "p2", "r1", "p6", BIN], "the others make room");
    assert!(d.tip.is_none() && d.drag.is_some());
    d.up(to, Y, 0, false, t);
    assert_eq!(does(&mut d), [Do::Reorder(["p1", "p3", "p4", "p5", "p2", "p6"].map(String::from).into())]);
    // Back at its own place nothing is written.
    let mut d = dock(sample());
    let x = mid(&d, "p3");
    let t = pull(&mut d, "p3", (x + 9., Y), 1000.);
    d.up(x + 9., Y, 0, false, t);
    assert!(does(&mut d).is_empty());
    // Less than 6 px is a click.
    let mut d = dock(sample());
    let x = mid(&d, "p3");
    d.moved(x, Y, 1000.); d.down(x, Y, 0, 1000.); d.moved(x + 4., Y + 4., 1010.);
    assert!(d.drag.is_none() && d.press.is_some());
}
#[test]
fn an_app_that_runs_is_pinned_by_dragging_it_to_the_left() {
    let mut d = dock(sample());
    let to = mid(&d, "p3");
    let t = pull(&mut d, "r1", (to, Y), 1000.);
    d.up(to, Y, 0, false, t);
    let all = does(&mut d);
    let [Do::PinAt { e, ids: goes }] = &all[..] else { panic!("{all:?}") };
    assert_eq!((e.name.as_str(), goes.as_slice()), ("Terminal", &["p1", "p2", "r1", "p3", "p4", "p5", "p6"].map(String::from)[..]));
    assert_eq!(core::with_new_id(goes, "r1", "p3"), ["p1", "p2", "p3", "p4", "p5", "p6"], "an id that was free again");
    // Not far enough: it stays an app that runs, and it cannot be thrown away.
    let mut d = dock(sample());
    let x = mid(&d, "r1");
    let t = pull(&mut d, "r1", (x + 100., 300.), 1000.);
    assert!(!d.drag.as_ref().unwrap().out);
    d.up(x + 100., 300., 0, false, t);
    assert!(does(&mut d).is_empty() && ids(&d).len() == 10);
}
#[test]
fn pulled_away_it_goes_and_can_come_back() {
    let mut d = dock(sample());
    let x = mid(&d, "p4");
    let t = pull(&mut d, "p4", (x - 200., 400.), 1000.);
    assert!(d.drag.as_ref().unwrap().out && d.tip.as_ref().unwrap().1 == "Remove" && !ids(&d).contains(&"p4".to_string()));
    d.up(x - 200., 400., 0, false, t);
    assert!(d.puff.is_some() && d.item("p4").is_none());
    let order = does(&mut d).remove(0);
    let Do::Unpin { e, ids: was, .. } = &order else { panic!() };
    assert_eq!((e.id.as_str(), was.len()), ("p4", 6));
    d.done(order.clone(), Ok(()), t + 100.);
    assert_eq!((d.note.as_str(), d.can_undo()), ("Removed from the Dock.", true));
    let turn = d.pop.as_ref().unwrap().turn;
    d.pick("", Pick::Undo, t + 500.);
    let all = does(&mut d);
    assert!(matches!(&all[..], [Do::PinAt { e, ids }] if e.id == "p4" && ids.len() == 6) && d.pop.is_none() && turn > 0);
    // Refused: it says so.
    d.done(order, Err("That could not be written.".into()), t + 900.);
    assert_eq!((d.note.as_str(), d.can_undo()), ("That could not be written.", false));
}
#[test]
fn a_drag_that_is_broken_off_changes_nothing() {
    for how in 0..3 {
        let mut d = dock(sample());
        let t = pull(&mut d, "p2", (1000., 300.), 1000.);
        // What comes meanwhile waits.
        d.refresh(); d.run(t); d.heard(2, Ok(sample()[..3].to_vec()), t);
        match how { 0 => d.dismiss(t), 1 => d.lost(t), _ => d.slide(false, t) }
        assert!(d.drag.is_none() && ids(&d).len() == 10 && does(&mut d).is_empty(), "{how}");
        if how < 2 { d.run(t + 200.); assert!(d.out.iter().any(|o| matches!(o, Order::Ask(3))), "{how}: then it is asked again"); }
        play(&mut d, t, 1500.);
        let i = d.item("p2").unwrap();
        assert!(i.x == Some(i.tx) && i.y == 0.);
    }
}
#[test]
fn finder_apps_date_and_bin_cannot_be_pulled() {
    let mut d = dock(sample());
    for id in ["p1", APPS, DATE, BIN] { pull(&mut d, id, (900., 300.), 1000.); assert!(d.drag.is_none(), "{id}"); d.lost(1300.); }
    // Folders stay among folders.
    let mut list = sample();
    list.push(pin("p7", "Work", "D:\\Work", PinKind::Folder, vec![]));
    let mut d = dock(list);
    let to = mid(&d, "p2");
    let t = pull(&mut d, "p7", (to, Y), 1000.);
    d.up(to, Y, 0, false, t);
    assert_eq!(does(&mut d), [Do::Reorder(["p1", "p2", "p3", "p4", "p5", "p7", "p6"].map(String::from).into())]);
}

// ---------- files from outside ----------
#[test]
fn where_dropped_files_go() {
    let mut d = dock(sample());
    let files = ["C:\\Users\\me\\Desktop\\a.pdf".to_string(), "C:\\b.txt".to_string()];
    assert_eq!((d.goal(BIN, &files, false), d.goal(BIN, &files, true)), (Some(Goal::Trash), None));
    assert_eq!(d.goal("p3", &files, false), Some(Goal::With { target: "C:\\Apps\\Word.exe".into(), name: "Word".into() }));
    assert_eq!(d.goal("p6", &files, true), Some(Goal::Into { path: "C:\\Users\\me\\Downloads".into(), copy: true }));
    for id in ["p1", APPS, DATE, "nobody"] { assert_eq!(d.goal(id, &files, false), None, "{id}"); }
    assert_eq!(d.goal("p6", &["C:\\Users\\me\\Downloads\\x.txt".into()], false), None, "it lies there already");
    assert_eq!(d.goal("p6", &["c:\\users\\me\\downloads".into()], false), None, "not into itself");
    assert_eq!(d.goal("p6", &["C:\\Users".into()], false), None);
    assert_eq!(d.goal(BIN, &[], false), None);
    // Held over it: the icon shows that it takes them, beside it nothing does.
    let x = mid(&d, BIN);
    assert!(d.over(x, Y, &files, 1100.) && d.dropping == Some(Some(BIN.into())) && d.tip.as_ref().unwrap().1 == "Trash");
    assert!(!d.over(mid(&d, APPS), Y, &files, 1110.) && d.tip.is_none());
    assert!(!d.over(x, 500., &files, 1120.));
    d.dropped(x, Y, files.to_vec(), false, 1200.);
    assert!(d.dropping.is_none());
    let all = does(&mut d);
    assert_eq!(all, [Do::Files { files: files.to_vec(), to: Goal::Trash }]);
    d.done(all[0].clone(), Err(String::new()), 1300.);
    assert!(d.pop.is_none(), "the user said no: nothing to tell");
    d.done(all[0].clone(), Err("x".repeat(200)), 1400.);
    assert_eq!(d.note, "That did not go to the Trash.");
    d.dropped(x, 300., files.to_vec(), false, 1500.);
    assert!(does(&mut d).is_empty(), "beside the dock");
    let mut list = sample();
    list[2].target = "shell:AppsFolder\\Some!App".into();
    assert_eq!(dock(list).goal("p3", &files, false), None, "a program from the store is not given files this way");
}

// ---------- folders ----------
fn item(name: &str, ago: u64) -> vt_files::Item { vt_files::Item { path: format!("C:\\Users\\me\\Downloads\\{name}"), name: name.into(), kind: vt_files::FileKind::Other, is_dir: false, size: 1, modified: 2_000_000 - ago } }
#[test]
fn a_folder_opens_as_a_fan_or_as_a_grid() {
    let mut d = dock(sample());
    click(&mut d, "p6", 0, false, 1100.);
    assert!(d.out.contains(&Order::Files { turn: 1, path: "C:\\Users\\me\\Downloads".into() }) && d.pop.is_none(), "first its files");
    let files: Vec<_> = (0..40).map(|i| item(&format!("{i}.txt"), i * 60)).collect();
    d.filled(1, Ok(files.clone()), 1200.);
    assert_eq!((d.pop.as_ref().unwrap().what, d.item("p6").unwrap().unfolded), (What::Fan, true));
    let plan = d.fan_plan().unwrap();
    assert_eq!((plan.shown, d.files[0].name.as_str(), d.files[8].name.as_str()), (9, "0.txt", "8.txt"), "the newest is the lowest");
    // The second click only closes it.
    d.out.clear();
    click(&mut d, "p6", 0, false, 1300.);
    assert!(d.pop.is_none() && !d.item("p6").unwrap().unfolded && !d.out.iter().any(|o| matches!(o, Order::Files { .. })));
    // Chosen in its menu, and kept.
    d.pick("p6", Pick::Show(Choice::Views, "grid"), 1400.);
    assert!(d.out.contains(&Order::Save) && d.choices["stack-views"]["c:\\users\\me\\downloads"] == "grid");
    click(&mut d, "p6", 0, false, 1500.);
    d.filled(1, Ok(vec![]), 1510.);
    assert!(d.pop.is_none(), "an old answer");
    d.filled(2, Ok(files), 1520.);
    assert_eq!(d.pop.as_ref().unwrap().what, What::Stack);
    // One that cannot be read is a sheet that says so, also where a fan was wanted.
    let mut d = dock(sample());
    click(&mut d, "p6", 0, false, 1100.);
    d.filled(1, Err("gone".into()), 1200.);
    assert_eq!((d.pop.as_ref().unwrap().what, d.files_ok), (What::Stack, false));
}
#[test]
fn what_the_page_had_kept_comes_over_once() {
    let page = serde_json::to_string(&serde_json::json!({ "stack-views": { "c:\\users\\me\\downloads": "grid", "d:\\work": "fan" }, "stack-shows": {} }).to_string()).unwrap();
    assert!(answered("null").is_none() && answered("\"no\"").is_none() && answered("").is_none());
    let mut d = dock(sample());
    d.choices.entry("stack-views".into()).or_default().insert("d:\\work".into(), "grid".into());
    d.take_over(answered(&page).unwrap(), 1000.);
    assert_eq!((d.choice(Choice::Views, "C:\\Users\\me\\Downloads"), d.choice(Choice::Views, "D:\\Work"), d.choice(Choice::Shows, "D:\\Work")), ("grid", "grid", "folder"), "a choice made here counts more");
    assert!(d.out.contains(&Order::Save));
    // And it is read again as it was written.
    let dir = std::env::temp_dir().join(format!("mac_into_pc-dock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    save(&dir, &d.choices);
    assert_eq!(choices(&dir), d.choices);
    std::fs::remove_dir_all(&dir).unwrap();
}
#[test]
fn a_stack_looks_for_its_newest_files_every_ten_seconds() {
    let mut d = dock(sample());
    let asks = |d: &mut Dock| d.out.drain(..).filter(|o| matches!(o, Order::Newest { .. })).count();
    d.moved(mid(&d, "p2"), Y, 1100.);
    assert_eq!(asks(&mut d), 0, "it stands there as a folder");
    d.pick("p6", Pick::Show(Choice::Shows, "stack"), 1200.);
    assert_eq!(asks(&mut d), 1);
    d.leave(1300.); d.moved(mid(&d, "p2"), Y, 1400.);
    assert_eq!(asks(&mut d), 0);
    d.leave(11000.); d.moved(mid(&d, "p2"), Y, 11300.);
    assert_eq!(asks(&mut d), 1);
}

// ---------- window pictures ----------
#[test]
fn resting_on_an_icon_opens_the_pictures_of_its_windows() {
    let mut d = dock(sample());
    let x = mid(&d, "p2");
    d.moved(x, Y, 1000.);
    d.run(1240.);
    assert!(!d.out.iter().any(|o| matches!(o, Order::Peek(_))));
    d.run(1260.);
    assert!(d.out.contains(&Order::Peek(vec![13])), "the minimized one has none");
    d.run(1360.);
    assert!(d.pop.is_none(), "it waits for the pictures");
    d.peeked(13, Some(Image::from_rgba(300, 200, &[])), 1400.);
    let p = d.pop.as_ref().unwrap();
    assert_eq!((p.what, p.held, p.id.as_str(), d.wins.len(), d.level()), (What::Card, false, "p2", 2, 133.));
    // The mouse leaves the dock: on the way up to the card nothing closes.
    d.placed(d.sheet_turn(), mouse::CssRect { x: 600., y: 450., w: 440., h: 170. }, vec![], 1410.);
    d.moved(x, 655., 1500.); d.run(1700.);
    assert!(d.pop.is_some());
    d.leave(1800.); d.on_sheet(true, 1850.); d.run(2500.);
    assert!(d.pop.is_some(), "on the card");
    d.on_sheet(false, 2600.); d.run(2700.);
    assert!(d.pop.is_some());
    d.run(2730.);
    assert!(d.pop.is_none(), "gone after 120 ms");
}
#[test]
fn pictures_that_do_not_come_do_not_hold_it_up_and_the_next_app_takes_over() {
    let mut d = dock(sample());
    d.moved(mid(&d, "p2"), Y, 1000.);
    for t in [1250., 1350., 1590.] { d.run(t); assert!(d.pop.is_none(), "{t}"); }
    d.run(1601.);
    assert_eq!(d.pop.as_ref().unwrap().id, "p2");
    d.moved(mid(&d, "p3"), Y, 1700.);
    assert_eq!(d.pop.as_ref().unwrap().id, "p3", "sideways at once");
    // Upwards the next one waits.
    d.moved(mid(&d, "p4") - 20., Y - 20., 1710.);
    assert_eq!(d.pop.as_ref().unwrap().id, "p3");
    d.run(1880.);
    assert_eq!(d.pop.as_ref().unwrap().id, "p4");
    // An app without a window: the card goes, its name comes.
    d.moved(mid(&d, "p5"), Y, 1900.); d.run(2100.);
    assert!(d.pop.is_none() && d.tip.as_ref().unwrap().1 == "Spotify");
    // Every second they are asked for again, and never two at a time for one window.
    let mut d = dock(sample());
    click(&mut d, "p2", 0, false, 1000.);
    d.out.clear();
    d.run(2051.);
    assert!(!d.out.iter().any(|o| matches!(o, Order::Peek(_))), "the first is still on its way");
    d.peeked(13, None, 2100.);
    assert_eq!(d.wins[0].why, "No picture right now");
    d.run(3052.);
    assert!(d.out.contains(&Order::Peek(vec![13])));
}
#[test]
fn a_window_that_closes_leaves_its_card() {
    let mut d = dock(sample());
    click(&mut d, "p2", 0, false, 1000.);
    d.pick("p2", Pick::Shut(13), 1100.);
    let order = does(&mut d).remove(0);
    assert_eq!(order, Do::Window { hwnd: 13, action: "close" });
    d.done(order.clone(), Err("no".into()), 1150.);
    assert!(d.wins[0].failed && d.pop.is_some());
    let mut list = sample();
    list[1].windows.remove(0);
    d.done(order, Ok(()), 1200.); d.run(1400.);
    let turn = d.out.iter().rev().find_map(|o| if let Order::Ask(n) = o { Some(*n) } else { None }).unwrap();
    d.heard(turn, Ok(list.clone()), 1410.);
    assert_eq!(d.wins.iter().map(|w| w.w.hwnd).collect::<Vec<_>>(), [14]);
    list[1].windows.clear();
    d.refresh(); d.run(1600.); d.heard(turn + 1, Ok(list), 1610.);
    assert!(d.pop.is_none());
}

/// What a click on the sheets means, by its place.
#[test]
fn what_a_click_on_a_sheet_does() {
    let open = |d: &Dock, still: bool| {
        let content = above::content(d, None).unwrap();
        let (_, _, w, h) = above::stand(d, &content).unwrap();
        let names = if let Content::Fan { plan, files, words, .. } = &content { above::names(plan, files, words, 1.5) } else { vec![] };
        let mut a = Above::new(None);
        let tones = row::Names::new(true, false, Colour::hex(0x306ee2), None);
        a.say(Say::Show(Box::new(Show { turn: 1, id: String::new(), name: "Work".into(), content, names, at: R::new(40., 40., w as f32, h as f32), k: 1.5, pane: None, tones, dark: true, still })), 1000.);
        a
    };
    let hit = |a: &mut Above, x: f32, y: f32, button: u8| { a.feel(Input::Down { x: x + 40., y: y + 40., button, double: false, ctrl: false, shift: false }, 1100.); a.feel(Input::Up { x: x + 40., y: y + 40., button }, 1150.) };
    let window = |hwnd| Some(Pick::Do(Do::Window { hwnd, action: "focus" }));
    let mut list = sample();
    list[1].windows = (0..6).map(|i| window_of(20 + i)).collect();
    let mut d = dock(list);
    click(&mut d, "p2", 0, false, 1000.);
    let mut a = open(&d, true);
    assert_eq!((hit(&mut a, 100., 60., 0), hit(&mut a, 330., 60., 0)), (window(20), window(21)));
    assert_eq!((hit(&mut a, 18., 18., 0), hit(&mut a, 330., 60., 1), hit(&mut a, 330., 60., 2)), (Some(Pick::Shut(20)), Some(Pick::Shut(21)), None));
    assert_eq!((hit(&mut a, 7. + 4. * 214. + 24., 80., 0), hit(&mut a, -5., 60., 0)), (Some(Pick::List), None));
    // Let go somewhere else: nothing.
    a.feel(Input::Down { x: 140., y: 100., button: 0, double: false, ctrl: false, shift: false }, 1200.);
    assert_eq!(a.feel(Input::Up { x: 400., y: 100., button: 0 }, 1250.), None);
    d.pick("p2", Pick::List, 1300.);
    let mut a = open(&d, true);
    assert_eq!((hit(&mut a, 60., 32. + 28. * 2. + 5., 0), hit(&mut a, 338., 32. + 5., 0), hit(&mut a, 60., 10., 0)), (window(22), Some(Pick::Shut(20)), None));
    // Folders.
    for grid in [true, false] {
        let mut d = dock(sample());
        if grid { d.pick("p6", Pick::Show(Choice::Views, "grid"), 1000.); }
        click(&mut d, "p6", 0, false, 1100.);
        d.filled(1, Ok((0..20).map(|i| item(&format!("{i}.txt"), i)).collect()), 1200.);
        let mut a = open(&d, true);
        let file = |i: usize| format!("C:\\Users\\me\\Downloads\\{i}.txt");
        if grid {
            assert_eq!((hit(&mut a, 60., 60., 0), hit(&mut a, 170., 180., 0)), (Some(Pick::Do(Do::OpenFile(file(0)))), Some(Pick::Do(Do::OpenFile(file(5))))));
            assert_eq!((hit(&mut a, 95., 25., 0), hit(&mut a, 216., 14. + 3. * 112. + 10., 0)), (Some(Pick::Do(Do::Look(file(0)))), Some(Pick::Whole)));
        } else {
            let p = d.fan_plan().unwrap();
            let b = p.around();
            let at = |i: usize| ((b.x + p.places[i].x) as f32, (b.h + p.places[i].y) as f32);
            assert_eq!((hit(&mut a, at(0).0, at(0).1, 0), hit(&mut a, at(9).0, at(9).1, 0)), (Some(Pick::Do(Do::OpenFile(file(0)))), Some(Pick::Whole)));
            assert_eq!((hit(&mut a, at(3).0 - 24., at(3).1 - 24., 0), hit(&mut a, at(3).0 + 60., at(3).1, 0)), (Some(Pick::Do(Do::Look(file(3)))), None));
        }
    }
    d.say("Removed from the Dock.", 800., Some((d.item("p3").unwrap().e.clone(), vec![])));
    let mut a = open(&d, true);
    assert_eq!((hit(&mut a, 220., 22., 0), hit(&mut a, 60., 22., 0)), (Some(Pick::Undo), None));
    a.say(Say::Go, 2000.);
    assert_eq!(hit(&mut a, 220., 22., 0), None, "it goes already");
}
fn window_of(hwnd: i64) -> WindowInfo { window(hwnd, "Some", "Chrome", false, false) }

// ---------- menus ----------
fn words(l: &[Line]) -> Vec<String> { l.iter().flat_map(|l| match l { Line::Rule => vec!["-".into()], Line::Head(t) => vec![format!("[{t}]")], Line::Row { text, mark, .. } => vec![format!("{}{text}", match mark { Mark::Check => "v ", Mark::Low => "* ", _ => "" })], Line::Sub(t, l) => { let mut v = vec![format!("{t} >")]; v.extend(words(l).iter().map(|w| format!("  {w}"))); v } }).collect() }
#[test]
fn the_menus_have_the_lines_of_the_page() {
    let mut d = dock(sample());
    let mut menu = |id: &str, t: f64| { let x = mid(&d, id); d.moved(x, Y, t); d.down(x, Y, 2, t); d.up(x, Y, 2, false, t); let l = d.out.drain(..).find_map(|o| if let Order::Menu(l) = o { Some(l) } else { None }).unwrap(); d.close(false); words(&l) };
    assert_eq!(menu("p2", 1000.), ["Inbox", "* Weather for Saturday", "-", "New Window", "-", "Options >", "  Remove from Dock", "  Show in Finder", "  Change Icon\u{2026}", "-", "Show All Windows", "Hide", "Quit"]);
    assert_eq!(menu("p4", 2000.)[0], "v Site plan, revision C.rvt");
    assert_eq!(menu("p5", 3000.), ["Options >", "  Remove from Dock", "  Show in Finder", "  Change Icon\u{2026}", "-", "Open"]);
    assert_eq!(menu("r1", 4000.)[5], "  Keep in Dock");
    assert_eq!(menu("p1", 5000.), ["New Finder Window", "-", "Change Icon\u{2026}"]);
    assert_eq!(menu("p6", 6000.), ["[Display as]", "v Folder", "Stack", "-", "[View content as]", "v Fan", "Grid", "-", "Remove from Dock", "Show in Finder", "-", "Open \u{201c}Downloads\u{201d}"]);
    assert_eq!(menu(BIN, 7000.), ["Open"]);
    assert_eq!(menu(APPS, 8000.), ["Dock Settings\u{2026}"]);
    let mut list = sample();
    list.pop();
    list[1].windows.remove(0);
    let mut d = dock(list);
    assert!(words(&d.menu_lines("p2").unwrap().1).contains(&"Show".to_string()), "all are minimized");
    let x = mid(&d, DATE);
    d.moved(x, Y, 1000.); d.down(x, Y, 2, 1000.); d.up(x, Y, 2, false, 1000.);
    assert!(d.out.iter().any(|o| matches!(o, Order::Menu(l) if words(l) == ["Add Downloads", "-", "Dock Settings\u{2026}"])));
}
/// Somebody types on in another program while a menu of the dock is open: no letter may lead to a line.
#[test]
fn no_letter_marks_a_line() {
    fn all(l: &[Item]) -> Vec<String> { l.iter().flat_map(|i| match &i.kind { menu::Kind::Sub(l) => { let mut v = vec![i.text.clone()]; v.extend(all(l)); v } menu::Kind::Item => vec![i.text.clone()], _ => vec![] }).collect() }
    let d = dock(sample());
    for id in ["p1", "p2", "p5", "r1", "p6", BIN] {
        let mut picks = vec![];
        let texts = all(&items(d.menu_lines(id).unwrap().1, &mut picks));
        assert!(!texts.is_empty() && texts.iter().all(|t| t.starts_with('\u{2060}')), "{id}: {texts:?}");
        assert!(picks.len() >= texts.len() - 1);
    }
    // It takes no room.
    render(1., 1., 1.5, |c| assert!((c.measure("Quit", &row::NAME) - c.measure("\u{2060}Quit", &row::NAME)).abs() < 0.1));
}
#[test]
fn what_is_chosen_is_done() {
    let mut d = dock(sample());
    d.pick("p2", Pick::Unpin, 1000.); d.pick("r1", Pick::Keep, 1000.); d.pick("p6", Pick::Whole, 1000.); d.pick("", Pick::Downloads, 1000.);
    let all = does(&mut d);
    assert!(matches!(&all[0], Do::Unpin { e, ids, .. } if e.id == "p2" && ids.len() == 6));
    assert!(matches!(&all[1], Do::Pin { target, kind: Kind::App, .. } if target == "C:\\Apps\\Terminal.exe"));
    assert!(matches!(&all[2], Do::Launch { target, .. } if target.ends_with("Downloads")));
    assert!(matches!(&all[3], Do::Pin { target, kind: Kind::Folder, .. } if target == "shell:Downloads"));
    // The menu closed itself for the very press that comes now: the click on the same icon opens nothing.
    let x = mid(&d, "p3");
    d.moved(x, Y, 2000.); d.down(x, Y, 2, 2000.); d.up(x, Y, 2, false, 2000.);
    d.out.clear();
    let turn = d.sheet_turn();
    d.menu_closed(turn, 3000.);
    d.down(x, Y, 0, 3010.); d.up(x, Y, 0, false, 3050.);
    assert!(does(&mut d).is_empty());
    d.down(x, Y, 0, 4000.); d.up(x, Y, 0, false, 4050.);
    assert_eq!(does(&mut d).len(), 1);
}

// ---------- while something is open ----------
#[test]
fn sliding_away_closes_what_is_open_and_an_open_sheet_keeps_the_dock() {
    let mut d = dock(sample());
    let hot = |d: &mut Dock| d.out.drain(..).filter_map(|o| if let Order::Hot(h, _) = o { Some(h.len()) } else { None }).next_back();
    click(&mut d, "p6", 0, false, 1100.);
    d.filled(1, Ok(vec![item("a", 1)]), 1200.);
    d.placed(d.sheet_turn(), mouse::CssRect { x: 0., y: 0., w: 10., h: 10. }, vec![mouse::CssRect { x: 0., y: 0., w: 10., h: 10. }; 4], 1210.);
    assert_eq!(hot(&mut d), Some(5), "more than one rect: the mouse thread keeps the dock and tells of a click elsewhere");
    assert!(d.blocks());
    d.slide(false, 1300.);
    assert!(d.pop.is_none() && d.away && hot(&mut d) == Some(0) && !d.on_shelf(mid(&d, "p2"), Y));
    // Files that come only now open nothing.
    d.filled(1, Ok(vec![]), 1400.);
    assert!(d.pop.is_none());
    d.slide(true, 1500.);
    assert!(hot(&mut d) == Some(1) && d.on_shelf(mid(&d, "p2"), Y));
    // A menu counts too, and a note leaves the dock usable.
    let x = mid(&d, "p3");
    d.moved(x, Y, 2000.); d.down(x, Y, 2, 2000.); d.up(x, Y, 2, false, 2000.); play(&mut d, 2000., 200.);
    assert!(hot(&mut d) == Some(2) && d.blocks());
    d.close(false);
    d.say("Something.", 500., None);
    assert!(!d.blocks());
    d.dismiss(3000.);
    assert!(d.pop.is_some(), "it keeps its six seconds");
    d.run(8300.);
    assert!(d.pop.is_none());
}
#[test]
fn another_window_in_front_closes_what_is_open_but_not_what_this_press_opened() {
    let mut d = dock(sample());
    let front = |hwnd| Some(window(hwnd, "Some", "Other", true, false));
    d.fronted(front(99), 1000.);
    click(&mut d, "p2", 0, false, 2000.);
    d.fronted(None, 2100.);
    assert!(d.pop.is_some(), "the press itself took the front away");
    d.fronted(front(98), 2200.);
    assert!(d.pop.is_none());
    d.fronted(Some(window(98, "Another title", "Other", true, false)), 2300.);
    // A new title of a window that is known here.
    d.fronted(front(13), 2400.);
    d.fronted(Some(window(13, "3 new", "Chrome", true, false)), 2500.);
    assert_eq!(d.item("p2").unwrap().e.windows[0].title, "3 new");
}
#[test]
fn names_that_are_too_long_for_the_user_are_not_told() {
    assert_eq!(core::why("  Short.  ", "Else."), "Short.");
    assert_eq!((core::why("", "Else."), core::why(&"x".repeat(91), "Else.")), ("Else.".into(), "Else.".into()));
}

/// The sheets above the dock beside those of the page.
#[test]
#[ignore = "writes pictures beside those of the page"]
fn sheets_beside_the_page() {
    let all: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(format!("{}/sheets.json", scratch())).unwrap()).unwrap();
    let only = std::env::var("ONLY").unwrap_or_default();
    for c in all.iter().filter(|c| c["name"].as_str().unwrap().contains(&only)) {
        let name = c["name"].as_str().unwrap();
        let mut s = Stage::new(c);
        let t = s.t;
        let files: Vec<vt_files::Item> = c["files"].as_array().into_iter().flatten().map(|f| vt_files::Item { path: format!("C:\\Users\\me\\Downloads\\{}", f[0].as_str().unwrap()), name: f[0].as_str().unwrap().into(), kind: serde_json::from_value(f[1].clone()).unwrap(), is_dir: f[1] == "folder", size: 0, modified: 0 }).collect();
        match c["what"].as_str().unwrap() {
            "folder" => { if c["view"] == "grid" { s.d.pick("p6", Pick::Show(Choice::Views, "grid"), t); } s.d.moved(mid(&s.d, "p6"), Y, t); s.d.down(mid(&s.d, "p6"), Y, 0, t); s.d.up(mid(&s.d, "p6"), Y, 0, false, t); s.d.filled(1, Ok(files), t); }
            "card" => { let id = c["app"].as_str().unwrap(); if let Some(n) = c["windows"].as_u64() { let i = s.d.items.iter_mut().find(|i| i.e.id == id).unwrap(); i.e.windows = (0..n).map(|n| window(13 + n as i64, ["Inbox", "Weather for Saturday", "A page with a very long name that does not fit under its picture", "News", "Maps", "Music"][n as usize], "Chrome", n == 0, n == 1)).collect(); } s.d.down(mid(&s.d, id), Y, 0, t); s.d.up(mid(&s.d, id), Y, 0, false, t); }
            "note" => s.d.say(c["text"].as_str().unwrap(), mid(&s.d, "p5"), c["undo"].as_bool().unwrap_or(false).then(|| (s.d.item("p2").unwrap().e.clone(), vec![]))),
            _ => unreachable!(),
        }
        if c["what"] == "card" { for hwnd in s.d.wins.iter().map(|w| w.w.hwnd).collect::<Vec<_>>() { let p = sample_icon(&Source::Pack("peek"), &hwnd.to_string(), 64); s.d.peeked(hwnd, p, t); } }
        if c["list"] == true { s.d.pick("p2", Pick::List, t); }
        s.go(600.);
        let icon = s.d.pop.as_ref().and_then(|p| s.d.item(&p.id)).and_then(|i| sample_icon(&Source::Icon(i.e.target.clone()), "", 90));
        let mut content = above::content(&s.d, icon).unwrap();
        let css = s.d.fan_plan().map_or(above::grid_high(&s.d), |p| p.size);
        if let Content::Stack { files, .. } | Content::Fan { files, .. } = &mut content { for f in files { f.picture = sample_icon(&Source::Icon(f.path.clone()), "", pics::sharp(css, 1.5)); } }
        let (left, top, w, h) = above::stand(&s.d, &content).unwrap();
        let names = if let Content::Fan { plan, files, words, .. } = &content { above::names(plan, files, words, 1.5) } else { vec![] };
        let snap = |v: f64| s.d.g.snap(v);
        let at = R::new(snap(left) as f32, snap(top) as f32, (snap(left + w) - snap(left)) as f32, (snap(top + h) - snap(top)) as f32);
        let (pw, ph) = (s.paper.w() as f64, s.paper.h() as f64);
        let k = (s.d.g.w / pw).max(760. / ph);
        let ground = Ground::from_image(&s.paper, R::new(((s.d.g.w - pw * k) / 2.) as f32 - at.x, ((760. - ph * k) / 2.) as f32 - at.y, (pw * k) as f32, (ph * k) as f32)).unwrap();
        let wish = Wish { dark: Some(s.m.dark), skin: s.m.skin, usual: s.m.dark, amount: 0.5 };
        let pane = (!matches!(content, Content::Fan { .. })).then(|| glass::pane((s.m.skin != Skin::Solid).then_some(&ground), at.w, at.h, 22., 1.5, &Sort::default(), &wish));
        let mut a = Above::new(None);
        a.say(Say::Show(Box::new(Show { turn: 1, id: String::new(), name: "Work".into(), content, names: names.clone(), at, k: 1.5, pane, tones: s.look.names, dark: s.m.dark, still: false })), s.t);
        for m in c["over"].as_array().into_iter().flatten() { a.feel(Input::Move { x: m[0].as_f64().unwrap() as f32, y: m[1].as_f64().unwrap() as f32 }, s.t + 500.); }
        let t = s.t + 5000.;
        let i = s.picture(|p| { a.draw(p, t); });
        i.save_png(format!("{}/ours/{name}.png", scratch())).unwrap();
        let page: serde_json::Value = serde_json::from_slice(&std::fs::read(format!("{}/web/{name}.json", scratch())).unwrap()).unwrap();
        println!("{name}: ours {left:.1} {top:.1} {w:.1} {h:.1} page {}", page["pop"]["at"]);
        for (n, w) in &names { println!("   {n} {w}"); }
    }
}

// ---------- time and memory ----------
/// Twenty icons, two folders of them stacks' size, badges and dots, the mouse moving over them.
fn twenty() -> Stage {
    let c = serde_json::json!({ "name": "twenty", "q": "theme=dark", "more": 10, "notes": true, "w": 1707. });
    let (m, paper) = (mood_of(&c), Image::from_rgba(96, 54, &[120, 90, 160, 255].repeat(96 * 54)));
    let mut list = sample();
    for i in 0..10 { list.insert(5, pin(&format!("m{i}"), &format!("App {i}"), &format!("{APP}m{i}.exe"), PinKind::App, vec![])); }
    let mut d = Dock::new();
    d.place(2560. / 1.5, 760., 1.5, 0.);
    d.refresh(); d.run(0.); d.heard(1, Ok(list), 1.); d.binned(Some(12), 1.);
    d.noted(Some(vec!["C:\\Apps\\Chrome.exe".into(); 12]), 2.);
    let strip = Strip::of(&paper, &d.g, (d.g.w, 1067.));
    assert_eq!(d.items.len(), 20);
    Stage { d, icons: Icons::default(), look: row::Look::new(), m, strip, paper, t: 0. }
}
impl Stage {
    /// Icons as an app gives them: another picture for each, no file is read.
    fn fake_icons(&mut self) {
        for w in self.icons.look(&self.d, &self.m.face, &faces::today(), true) {
            let tint = w.id.bytes().fold(7u32, |a, b| a.wrapping_mul(31) + b as u32);
            let got = pics::dress(&w.size, &mut |n| Some(Image::from_rgba(n, n, &(0..n * n).flat_map(|i| { let (x, y) = (i % n * 128 / n, i / n * 128 / n); if (12..115).contains(&x) && (12..115).contains(&y) { [tint as u8, (x * 2) as u8, (y * 2) as u8, 255] } else { [0; 4] } }).collect::<Vec<u8>>())));
            self.icons.came(&self.d, &w, got, true, &self.m.face, 0.);
        }
        self.dress();
    }
    /// One picture of the moving row as the window draws it: only the row, on a sheet as large as that.
    fn moving(&mut self, x: f64) -> f64 {
        self.t += 6.;
        self.d.moved(x, Y, self.t);
        self.look.prepare(&self.d, self.t);
        let high = self.d.g.high();
        let part = row::parts(&self.d, &self.look, high)[0];
        let up = (self.d.g.h - high) as f32;
        // Direct2D draws only when the picture ends, so all of it is measured, also the new sheet and its copy, which a window does not need.
        let t = std::time::Instant::now();
        render(part.w, part.h, 1.5, |c| {
            self.d.frame(self.t);
            c.translate(-part.x, -up);
            row::paint(c, &self.d, &mut self.icons, &self.look, self.t);
        });
        t.elapsed().as_secs_f64() * 1000.
    }
}
/// Under 3 ms for each picture with 20 icons at 1.5, and nothing moves any more a moment after the mouse has come to rest.
#[test]
fn how_long_a_picture_takes() {
    let mut s = twenty();
    s.fake_icons();
    for i in 0..30 { s.moving(400. + i as f64 * 9.); }
    let n = if cfg!(debug_assertions) { 40 } else { 600 };
    let (mut all, mut empty) = (vec![], vec![]);
    let part = row::parts(&s.d, &s.look, s.d.g.high())[0];
    for i in 0..n {
        all.push(s.moving(960. + 400. * (i as f64 / 60.).sin()));
        let t = std::time::Instant::now();
        render(part.w, part.h, 1.5, |_| {});
        empty.push(t.elapsed().as_secs_f64() * 1000.);
    }
    all.sort_by(f64::total_cmp); empty.sort_by(f64::total_cmp);
    println!("20 icons, magnified, {:.0} x {:.0} px: middle {:.2} ms, 95 of 100 under {:.2}, longest {:.2}; of it {:.2} for the empty sheet of the test", part.w * 1.5, part.h * 1.5, all[n / 2], all[n * 95 / 100], all[n - 1], empty[n / 2]);
    if !cfg!(debug_assertions) { assert!(all[n / 2] < 3.); }
    // It stops by itself: the wave, then the way back.
    let mut left = 0;
    while s.d.frame(s.t) { s.t += 6.; left += 1; assert!(left < 100); }
    s.d.leave(s.t);
    let mut back = 0;
    while s.d.frame(s.t) || back == 0 { s.t += 6.; back += 1; assert!(back < 100); }
    s.d.run(s.t + 300.); s.d.frame(s.t + 306.);
    println!("still {left} pictures after the last move, {back} after the mouse has left; next work in {:.0} s", (s.d.next().unwrap() - s.t) / 1000.);
    assert!(s.d.still() && !s.look.runs(s.t + 400.) && s.icons.next().is_none());
}
/// At rest, while it moves, with a fan open, and after that. Alone in its process: `--ignored --test-threads=1`.
#[test]
#[ignore = "counts the memory of the whole process"]
fn how_much_memory_it_needs() {
    // What every part drawn here shares: Direct2D, the fonts.
    let warm = || { render(400., 100., 1.5, |c| { c.fill(R::new(0., 0., 90., 90.), 9., Colour::WHITE); c.text("Abc", &row::NAME, R::new(0., 0., 90., 30.), Colour::BLACK, vt_draw::Align::Left); }); };
    std::thread::spawn(warm).join().unwrap();
    let before = memory();
    let mut s = twenty();
    println!("the rules alone: {:.1} MB", memory() - before);
    // It draws on a thread that ends: with it goes what the window gives back 2 s after its last picture, and Direct2D itself, about 1 MB.
    let s = std::thread::spawn(move || { s.fake_icons(); println!("with the pictures: {:.1} MB", memory() - before); for i in 0..60 { s.moving(700. + i as f64 * 9.); } println!("while it moves: {:.1} MB", memory() - before); s }).join().unwrap();
    println!("at rest: {:.1} MB, {:.1} of them the pictures of 20 icons", memory() - before, s.icons.bytes() as f64 / 1048576.);
    let at_rest = memory() - before;
    let mut s = s;
    let (t, k) = (s.t + 1000., 1.5);
    s.d.pick("p6", Pick::Show(Choice::Views, "fan"), t);
    click(&mut s.d, "p6", 0, false, t);
    s.d.filled(1, Ok((0..40).map(|i| item(&format!("A file with a name {i}.pdf"), i)).collect()), t);
    let (names, mode) = (s.look.names, s.d.fan_plan().unwrap());
    let open = std::thread::spawn(move || {
        let mut content = above::content(&s.d, None).unwrap();
        if let Content::Fan { files, .. } = &mut content { for f in files { f.picture = Some(Image::from_rgba(84, 84, &[90, 120, 200, 255].repeat(84 * 84))); } }
        let Content::Fan { plan, files, words, around } = &content else { panic!() };
        let words = above::names(plan, files, words, k);
        let parts = above::parts(&content, &words, 0., 0., around.w, around.h);
        let (x, y, x1, y1) = above::room_for(&content, &parts, 0., 0., around.w, around.h);
        let (at, w, h) = (R::new(-x as f32, -y as f32, around.w as f32, around.h as f32), (x1 - x) as f32, (y1 - y) as f32);
        let started = std::time::Instant::now();
        let mut a = Above::new(None);
        a.say(Say::Show(Box::new(Show { turn: 1, id: String::new(), name: "Work".into(), content, names: words, at, k, pane: None, tones: names, dark: true, still: false })), t);
        println!("the fan is drawn in {:.0} ms", started.elapsed().as_secs_f64() * 1000.);
        let paper = render(w, h, 1.5, |c| { a.draw(c, t + 5000.); });
        // The sheet of the window counts, the copy that `render` gives back does not. After 2 s the sheet goes too, and what Direct2D made of the pictures.
        let most = memory() - before - paper.bits().len() as f64 / 1048576.;
        println!("with an open fan: {most:.1} MB, a window of {:.0} x {:.0} px", w * 1.5, h * 1.5);
        drop((a, paper));
        (s, most)
    }).join().unwrap();
    println!("after it: {:.1} MB, it had {} places", memory() - before, mode.places.len());
    assert!(at_rest < 6. && open.1 < 10. && memory() - before < at_rest + 1.5);
}
/// The real window, never shown, in a Mac_into_pc without a browser: the list, the icons, the wallpaper and the settings find their way.
#[test]
fn the_window_and_its_threads() {
    let here = crate::native::pics::tests::Here::new("dock", |s, _| { s.icon_pack = String::new(); s.pins = vec![]; });
    let app = here.app.handle().clone();
    let theirs = app.clone();
    let s = vt_draw::open(LOOK, move |s| Bar::new(Some(theirs), s.clone())).unwrap();
    s.send(Msg::Mood(Box::new(mood(&app))));
    s.send(Msg::Word(Word::Place { area: Rect { x: 0, y: 460, w: 2560, h: 1140 }, scale: 1.5 }));
    let state = || { let (tx, rx) = std::sync::mpsc::channel(); s.send(Msg::Try(Box::new(move |b| { let _ = tx.send(b.state()); }))); rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() };
    let mut said = String::new();
    for _ in 0..200 {
        said = state();
        let n = |at: usize| said.split(' ').nth(at).and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
        if n(0) >= 4 && n(2) == n(0) { break; }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    println!("{said}");
    assert!(said.contains("mood true") && !said.starts_with("0 "), "{said}");
    // The menu bar and the dock may be told everything before they show.
    for w in [Word::Behind(true), Word::Slide(false), Word::Out, Word::Dismiss, Word::Slide(true), Word::Behind(false)] { s.send(Msg::Word(w)); }
    s.send(Msg::Over(850., 725., vec!["C:\\x.txt".into()])); s.send(Msg::Gone);
    assert!(state().contains("mood true"), "it lives on");
    s.close();
    for _ in 0..40 { if s.hwnd() == 0 { break; } std::thread::sleep(std::time::Duration::from_millis(50)); }
    assert_eq!(s.hwnd(), 0);
}
