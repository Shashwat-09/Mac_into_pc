//! BAR: a folder with cases.json, the walls and the page's pictures and places in web/ (made by shots.mjs there); ours go into ours/.
use super::*;
use serde_json::Value;

const JSON: &str = r##"{"theme":"auto","skin":"glass","clock24":false,"clock_seconds":false,"tray":true,"bar_numbers":true,"bar_weather":true,"bar_percent":true,"weather_place":{"name":"Rajkot"},"fahrenheit":false,
    "control_style":"mac","app_menus":true,"welcomed":true,"glass_amount":50,"icon_style":"default","icon_pack":"auto","icon_tiles":true,"icon_custom":{},"accent":"#3478f6"}"##;
pub fn set() -> Set { serde_json::from_str(JSON).unwrap() }
fn window(app_name: &str) -> WindowInfo { WindowInfo { hwnd: 5, title: "x".into(), exe: "C:\\Apps\\a.exe".into(), aumid: String::new(), app_name: app_name.into(), target: "a".into(), minimized: false, maximized: false, focused: true } }
fn icon(i: usize) -> TrayIcon { TrayIcon { id: format!("t{i}"), tip: "One\nTwo".into(), exe: "C:\\a.exe".into(), v: 1 } }
pub fn full() -> Drawn {
    let mut d = Drawn::new(set(), Look { bar_color: None, dark: true, wallpaper: 1 });
    d.status = Some(Status {
        wifi: Wifi { available: true, on: true, ssid: Some("Home 5G".into()), signal: Some(82) }, ethernet: None, battery: Some(Battery { percent: 64, charging: false, minutes_left: None }),
        hardware: Some(Hardware { cpu: 17, mem_percent: 61, ..Hardware::default() }), awake: false, media: Some("Playing: Night Drive".into()),
    });
    d.sky = Some(Sky { temp: 21.4, code: 2, day: true, place: "Rajkot".into() });
    (d.front, d.tray, d.whole, d.high, d.scale, d.still) = (Some(window("Revit")), (0..5).map(icon).collect(), 1707., 1067., 1.5, true);
    d.clock = "Sat Dec 26  9:41 PM".replace(" PM", "\u{202f}PM");
    d
}

#[test]
fn the_settings_say_what_the_bar_needs() {
    let s = serde_json::to_string(&crate::settings::Settings::default()).unwrap();
    let s: Set = serde_json::from_str(&s).unwrap();
    assert!(s.tray && s.app_menus && s.weather_place.is_none() && s.theme == "auto" && s.skin == "glass");
    let l = serde_json::to_string(&crate::look::Look { bar_color: Some([1, 2, 3]), ..Default::default() }).unwrap();
    assert_eq!(serde_json::from_str::<Look>(&l).unwrap().bar_color, Some([1, 2, 3]));
}

#[test]
fn it_shows_what_the_settings_and_the_window_in_front_ask_for() {
    let mut d = full();
    d.fit();
    let has = |d: &Drawn, p: Part| d.plan.of(p).is_some();
    assert!([Part::Media, Part::Numbers, Part::Weather, Part::Tray(3), Part::More, Part::Battery, Part::Wifi, Part::Menu(View::View)].iter().all(|p| has(&d, *p)) && !has(&d, Part::Menu(View::Go)));
    d.front = None;
    d.set = Set { tray: false, bar_numbers: false, weather_place: None, ..set() };
    d.fit();
    assert!(has(&d, Part::Menu(View::Go)) && ![Part::Numbers, Part::Weather, Part::Tray(0), Part::More].iter().any(|p| has(&d, *p)));
    d.front = Some(WindowInfo { aumid: "MacIntoPc.Settings".into(), ..window("System Settings") });
    d.set.app_menus = false;
    d.fit();
    assert!(!d.plan.parts.iter().any(|p| matches!(p.0, Part::Menu(_))));
    d.set.app_menus = true;
    d.fit();
    assert!(has(&d, Part::Menu(View::File)) && !has(&d, Part::Menu(View::View)));
}

/// CABLE: a folder; it gets the bar with a network cable, with Wi-Fi, and with Wi-Fi that is not connected, dark and light.
#[test]
#[ignore = "writes pictures"]
fn the_cable() {
    let dir = std::env::var("CABLE").expect("CABLE");
    for (name, dark) in [("dark", true), ("light", false)] {
        for (of, ethernet, ssid, signal) in [("cable", Some(true), None, None), ("wifi", Some(false), Some("Attic"), Some(90)), ("idle", None, None, None)] {
            let mut d = full();
            (d.set.skin, d.set.theme) = ("solid".into(), if dark { "dark" } else { "light" }.into());
            let s = d.status.as_mut().unwrap();
            (s.ethernet, s.wifi.available, s.wifi.on, s.wifi.ssid, s.wifi.signal) = (ethernet, true, true, ssid.map(Into::into), signal);
            d.scale = 3.;
            d.fit();
            render(1707., BAR, 3., |c| { d.paint(c, 1e9); }).save_png(format!("{dir}/{name}-{of}.png")).unwrap();
        }
    }
}

/// MOON: a folder; it gets the bar with the moon and without it, dark and light.
#[test]
#[ignore = "writes pictures"]
fn the_moon() {
    let dir = std::env::var("MOON").expect("MOON");
    for (name, dark) in [("dark", true), ("light", false)] {
        for quiet in [true, false] {
            let mut d = full();
            (d.set.skin, d.set.theme) = ("solid".into(), if dark { "dark" } else { "light" }.into());
            (d.scale, d.quiet) = (2., quiet);
            d.fit();
            render(1707., BAR, 2., |c| { d.paint(c, 1e9); }).save_png(format!("{dir}/{name}-{quiet}.png")).unwrap();
        }
    }
}

#[test]
fn only_another_length_of_the_clock_moves_the_rest() {
    let mut d = full();
    let mut write = |s: &str| d.write(s.into());
    let says = ["Sat Dec 5  9:59 PM", "Sat Dec 5  9:59 PM", "Sat Dec 5  9:58 PM", "Sat Dec 5  10:00 PM", "Sun Dec 5  10:00 PM"].map(&mut write);
    assert_eq!(says, [Step::All, Step::Same, Step::Clock, Step::All, Step::All]);
    d.set.clock_seconds = true;
    let says = ["Sat Dec 5  9:59:58\u{202f}PM", "Sat Dec 5  9:59:59\u{202f}PM", "Sat Dec 5  9:58:59\u{202f}PM", "Sat Dec 5  9:58:59\u{202f}AM"].map(|s| d.write(s.into()));
    assert_eq!(says, [Step::All, Step::Seconds, Step::Clock, Step::Clock]);
    d.set.clock24 = true;
    assert_eq!((d.write("Sat Dec 5  09:58:59".into()), d.write("Sat Dec 5  09:58:07".into())), (Step::All, Step::Seconds));
    // The real clock. Three times, should it change right now.
    d.tick();
    assert!((0..3).any(|_| d.tick() == Step::Same));
}

#[test]
fn tray_icons_are_grey_and_a_plain_logo_is_a_shape() {
    let red = Image::from_rgba(2, 1, &[255, 0, 0, 255, 200, 200, 200, 0]);
    let [dark, light, _] = dyed(red);
    assert_eq!((dark.pixel(0, 0), light.pixel(0, 0), dark.pixel(1, 0)[3]), ([101, 101, 101, 255], [20, 20, 20, 255], 0));
    let sheet = |f: fn(u32) -> [u8; 4]| Image::from_rgba(64, 64, &(0..64 * 64).flat_map(f).collect::<Vec<u8>>());
    assert!(matches!(logo(sheet(|i| if i % 64 < 30 { [10, 12, 9, 255] } else { [0; 4] })), Logo::Shape(_)));
    assert!(matches!(logo(sheet(|i| if i % 64 < 30 { [200, 12, 9, 255] } else { [0; 4] })), Logo::Picture(_)) && matches!(logo(sheet(|_| [0; 4])), Logo::Picture(_)));
    assert!(matches!(logo(sheet(|_| [9, 9, 9, 255])), Logo::Picture(_)), "a full square is no shape");
}

/// The seconds are drawn by themselves. That must not be seen, whatever stands around the letters.
#[test]
fn the_pieces_of_the_clock_look_like_one() {
    let mut d = full();
    (d.set.clock_seconds, d.clock) = (true, "Sat Dec 26  9:41:27\u{202f}PM".into());
    d.fit();
    let r = d.plan.of(Part::Clock).unwrap();
    for (ink, shade) in [(tone::WHITE, Shade::None), (tone::WHITE, Shade::Soft), (tone::WHITE, Shade::Strong), (tone::INK, Shade::Light), (tone::INK, Shade::Glow)] {
        let w = Wear { ink, bright: ink == tone::WHITE, open: Colour::CLEAR, shade };
        d.sides = Some([w, w]);
        d.wears.clear();
        d.inks = [Fade::at(tone::colour(ink)), Fade::at(tone::colour(ink))];
        for ground in [Colour::hex(0x3a5fc0), Colour::hex(0xb0b0b0)] {
            let of = |d: &Drawn| render(r.w + 40., BAR, 1.5, |c| { c.fill(R::new(0., 0., 999., 99.), 0., ground); c.translate(20. - r.x, 0.); d.paint(c, 1e12); });
            let pieces = of(&d);
            let ticks = d.ticks.take();
            let one = of(&d);
            d.ticks = ticks;
            let far = pieces.bits().iter().zip(one.bits()).map(|(a, b)| a.abs_diff(*b)).max().unwrap_or(0);
            println!("{shade:?}: at most {far} of 255 beside the clock in one piece");
            assert!(far <= 12, "{shade:?} {far}");
        }
    }
}

/// The time of one step of the clock with seconds, as the window does it: only its own part, on a sheet that is there already.
#[test]
fn one_step_of_the_clock() {
    let mut d = full();
    d.set.clock_seconds = true;
    d.clock = "Sat Dec 26  9:41:59\u{202f}PM".into();
    d.fit();
    let r = d.seconds_at().unwrap();
    let (mut all, mut whole) = (vec![], vec![]);
    for i in 0..60 {
        assert_eq!(d.write(format!("Sat Dec 26  9:41:{i:02}\u{202f}PM")), Step::Seconds);
        let t = std::time::Instant::now();
        let _ = render(r.w, r.h, 1.5, |c| { c.translate(-r.x, 0.); d.paint(c, 0.); });
        all.push(t.elapsed().as_secs_f64() * 1000.);
    }
    for _ in 0..5 { let t = std::time::Instant::now(); let _ = render(1707., BAR, 1.5, |c| { d.paint(c, 0.); }); whole.push(t.elapsed().as_secs_f64() * 1000.); }
    all.sort_by(f64::total_cmp);
    whole.sort_by(f64::total_cmp);
    println!("one step of the clock: {:.3} ms, at most {:.3}; the whole bar {:.2} ms", all[30], all[58], whole[2]);
    assert!(cfg!(debug_assertions) || all[30] < 2., "0.2 % of a core");
}

/// The bar of the page and ours, case by case: the places to 1/20 px, and a picture of each.
#[test]
#[ignore = "writes pictures"]
fn beside_the_page() {
    let dir = std::env::var("BAR").expect("BAR");
    let read = |f: String| std::fs::read(format!("{dir}/{f}")).unwrap_or_else(|e| panic!("{f}: {e}"));
    let cases: Vec<Value> = serde_json::from_slice(&read("cases.json".into())).unwrap();
    let only = std::env::var("ONLY").unwrap_or_default();
    let (mut off, mut edges) = (0, 0);
    for c in cases.iter().filter(|c| c["name"].as_str().unwrap().contains(&only)) {
        let (name, js) = (c["name"].as_str().unwrap(), c["js"].as_str().unwrap());
        let page: Value = serde_json::from_slice(&read(format!("web/{name}.json"))).unwrap();
        let asked: Vec<(&str, &str)> = c["page"].as_str().unwrap().split_once('?').unwrap().1.split('&').map(|p| p.split_once('=').unwrap_or((p, ""))).collect();
        let (has, get) = (|k: &str| asked.iter().any(|a| a.0 == k), |k: &str| asked.iter().find(|a| a.0 == k).map(|a| a.1));
        let mut d = full();
        (d.set.theme, d.set.skin) = (get("theme").unwrap_or("dark").into(), get("skin").unwrap_or("glass").into());
        (d.set.bar_numbers, d.set.bar_weather, d.set.bar_percent, d.set.fahrenheit) = (has("numbers"), has("barweather"), has("barpercent"), has("f"));
        d.scale = c["scale"].as_f64().unwrap_or(1.5) as f32;
        // The window is whole pixels wide.
        let css = c["size"][0].as_f64().unwrap_or(1707.);
        d.whole = (css * d.scale as f64).round() / d.scale as f64;
        d.look.bar_color = get("bar").map(|b| { let n: Vec<u8> = b.split(',').map(|n| n.parse().unwrap()).collect(); [n[0], n[1], n[2]] });
        d.gap = (!has("noisland")).then(|| ((page["ow"].as_f64().unwrap() / 2. - 190.).round(), 380.));
        if let Some(s) = &mut d.sky { (s.code, s.day) = (get("code").map_or(2, |c| c.parse().unwrap()), !has("night")); }
        if has("notray") { d.tray.clear(); }
        let st = d.status.as_mut().unwrap();
        if has("desktop") { st.battery = None; }
        if has("quiet") { st.media = None; }
        if let Some(s) = js.split_once("Object.assign(s,").map(|s| s.1.split_once(");b.emit").unwrap().0) {
            let s: Value = serde_json::from_str(s).unwrap();
            if s["battery"].is_object() { st.battery = serde_json::from_value(s["battery"].clone()).unwrap(); }
            if s["wifi"].is_object() { st.wifi = serde_json::from_value(s["wifi"].clone()).unwrap(); }
            st.awake = s["keep_awake"] == true;
        }
        if has("nofront") { d.front = None; }
        if let Some(n) = js.split_once("app_name:\"").map(|s| s.1.split_once('"').unwrap().0) { d.front = Some(window(n)); }
        if let Some(n) = js.split_once("'menu-failed',\"").map(|s| s.1.split_once('"').unwrap().0) { d.note = Some(n.into()); }
        d.clock = page["clock"].as_str().unwrap().into();
        for (what, p) in [("{view:'file'}", Part::Menu(View::File)), ("{view:'control'}", Part::Control), ("{view:'notes'}", Part::Clock)] { if js.contains(what) { d.open = Some(p); } }
        d.search = js.contains("search-open");
        if c["media"].is_array() { (d.opaque, d.forced) = (true, Some(Forced { canvas: Colour::WHITE, text: Colour::BLACK, border: Colour::BLACK, highlight: Colour::hex(0x37006e) })); }
        let wall = Image::decode(&read(format!("walls/{}", c["wall"].as_str().unwrap_or("wall.png")))).unwrap();
        let high = c["size"][1].as_f64().unwrap_or(60.);
        // The page without the app measures the height of its window.
        d.strip = Strip::of(&wall, d.whole, high, BAR as f64);
        d.logo = Some(Logo::Picture(Image::decode(include_bytes!("../../../../ui/logo.png")).unwrap()));
        d.pictures = d.tray.iter().map(|t| (t.id.clone(), t.v, Some(dyed(Image::decode(&read(format!("tray/{}.png", t.id))).unwrap())))).collect();
        d.fit();
        let mut say = |what: String| { off += 1; println!("{name}: {what}"); };
        let mut there = vec![];
        for i in page["items"].as_array().unwrap() {
            let id = i["id"].as_str().unwrap();
            let part = match id {
                "logo" => Part::Logo, "app" => Part::App, "note" => Part::Note, "media" => Part::Media, "numbers" => Part::Numbers, "weather" => Part::Weather, "more" => Part::More, "battery" => Part::Battery, "wifi" => Part::Wifi,
                "search" => Part::Search, "control" => Part::Control, "clock" => Part::Clock, "tray" | "percent" | "charge" => continue, "" => { let n = there.iter().filter(|p| matches!(p, Part::Tray(_))).count(); Part::Tray(n) }
                v => Part::Menu([View::File, View::Edit, View::View, View::Go, View::Window, View::Help].into_iter().find(|w| w.name() == v).unwrap()),
            };
            there.push(part);
            let (x, w) = (i["x"].as_f64().unwrap() as f32, i["w"].as_f64().unwrap() as f32);
            match d.plan.of(part) { Some(r) if (r.x - x).abs() < 0.05 && (r.w - w).abs() < 0.05 => {} r => say(format!("{part:?} at {x} {w} there, {r:?} here")) }
            let mark = if matches!(part, Part::Tray(_)) { continue } else { Mark::Part(part) };
            let (w, _) = d.wear(mark, part.left(), 1e9);
            let [r, g, b] = w.ink.map(|v| v as u8);
            if c["media"].is_null() && part != Part::Battery && i["ink"] != format!("rgb({r}, {g}, {b})") { say(format!("{part:?} is {} there and {:?} here", i["ink"], w.ink)); }
            if (w.shade == Shade::Glow) != i["edge"].as_bool().unwrap() && part != Part::Battery { edges += 1; println!("{name}: {part:?} edge {} there, {:?} here", i["edge"], w.shade); }
        }
        for p in &d.plan.parts { if !there.contains(&p.0) { say(format!("{:?} is not there", p.0)); } }
        let ours = render(d.whole as f32, high as f32, d.scale, |c| {
            if !has("nowall") { let k = (d.whole as f32 / wall.w() as f32).max(high as f32 / wall.h() as f32); let (w, h) = (wall.w() as f32 * k, wall.h() as f32 * k); c.image(&wall, R::new((d.whole as f32 - w) / 2., (high as f32 - h) / 2., w, h), 1.); }
            d.paint(c, 1e9);
        });
        ours.save_png(format!("{dir}/ours/{name}.png")).unwrap();
    }
    // A tenth of what lies behind decides about the edge, and the browser makes the wallpaper small in another way: hard lines like those of the
    // sample may fall to the other side of that limit. The real one is blurred.
    assert!(off == 0 && edges <= 3, "{off} {edges}");
}
