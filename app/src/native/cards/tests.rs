//! The cards beside those of the page. CARDS is a folder with web-<name>.json (what the page knew, made with the pictures there); it gets
//! kit-<name>.png with the same cards at the same places. Run with --ignored.
use super::{board, events::Calendar, face, ics, kit::*, live, shade::{self, Shade}, weather::Weather, when::Now};
use crate::{settings::Settings, widgets::{Device, Disk, Item, Reminder}, widgets_more::Money};
use serde_json::Value;
use vt_draw::{Colour, Image, R};
use vt_system::usage::{Day, ScreenTime, Total, Used};

fn picture(v: &Value) -> Option<Image> { let s = v.as_str()?; Image::decode(&super::run::from_base64(s.rsplit(',').next()?)) }
fn s(v: &Value) -> String { v.as_str().unwrap_or_default().into() }
fn n(v: &Value) -> u64 { v.as_f64().unwrap_or(0.) as u64 }
fn list<T>(v: &Value, f: impl Fn(&Value) -> T) -> Vec<T> { v.as_array().map(|l| l.iter().map(f).collect()).unwrap_or_default() }

fn data(w: &Value, now: Now) -> Data {
    let rates = |v: &Value| v.as_object().map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_f64().unwrap_or(0.))).collect()).unwrap_or_default();
    let status: Option<vt_system::Status> = serde_json::from_value(w["status"].clone()).ok();
    let settings = Settings { clock24: w["settings"]["clock24"] == true, fahrenheit: w["settings"]["fahrenheit"] == true, weather_place: serde_json::from_value(w["settings"]["weather_place"].clone()).ok(), ..Default::default() };
    let mut weather: Option<vt_search::weather::Weather> = serde_json::from_value(w["weather"].clone()).ok();
    if let Some(w) = &mut weather { w.at = now.ms / 1000; }
    let sc = &w["screen"];
    let mut d = Data {
        settings, weather, status: status.as_ref().map(Status::of),
        reminders: list(&w["state"]["reminders"], |r| serde_json::from_value::<Reminder>(r.clone()).unwrap()),
        devices: list(&w["devices"], |d| Device { name: s(&d["name"]), kind: s(&d["kind"]), percent: n(&d["percent"]) as u8 }),
        disks: list(&w["disks"], |d| Disk { name: s(&d["name"]), path: s(&d["path"]), free: n(&d["free"]), total: n(&d["total"]) }),
        screen: Some(ScreenTime {
            since: sc["since"].as_str().map(Into::into), week: list(&sc["week"], |t| Total { date: s(&t["date"]), seconds: n(&t["seconds"]) as u32 }),
            today: Day { seconds: n(&sc["today"]["seconds"]) as u32, hours: list(&sc["today"]["hours"], |h| n(h) as u32), apps: list(&sc["today"]["apps"], |a| Used { name: s(&a["name"]), target: s(&a["target"]), seconds: n(&a["seconds"]) as u32 }) },
        }),
        rates: w["rates"].is_object().then(|| Money { date: s(&w["rates"]["date"]), rates: rates(&w["rates"]["rates"]), before: w["rates"]["before"].as_str().map(Into::into), old: rates(&w["rates"]["old"]) }),
        language: "en-US".into(), week: super::when::week("en-US"), ..Default::default()
    };
    if let Some(s) = &d.status { live::remember(&mut d.past, now.ms, s.cpu); }
    let file = |e: &Value| File { path: s(&e["path"]), name: s(&e["name"]), kind: s(&e["kind"]), what: s(&e["type_name"]), is_dir: e["is_dir"] == true, modified: n(&e["modified"]), created: n(&e["created"]), online: false };
    d.files.insert(super::files::RECENTS.into(), Ok((s(&w["files"]["name"]), list(&w["files"]["items"], file))));
    d.photos.insert(String::new(), Some(list(&w["photos"]["paths"], s)));
    for (i, a) in ["https://a.example.com/one", "https://a.example.com/two"].iter().enumerate() {
        let c = ics::parse(w["ics"][i].as_str().unwrap());
        let day = super::when::midnight(&now.t, 0);
        let mut k = Calendar::default();
        k.took(now.ms, now.t.day(), Ok((c.name.clone(), c.between(day, super::when::midnight(&now.t, 14)), now.ms / 1000)));
        d.calendars.insert(a.to_string(), k);
    }
    let mut bad = Calendar::default();
    bad.took(now.ms, now.t.day(), Err("The calendar did not answer. Check your internet connection.".into()));
    d.calendars.insert("https://a.example.com/bad".into(), bad);
    d
}
/// The picture for a wish, out of what the page had.
fn give(w: &Value, want: &Want, d: &Data, x: &Ctx, l: &Look) -> Option<Image> {
    let pic = |k: String| picture(&w["pics"][k]);
    match want {
        Want::Icon { target, .. } => {
            let file = d.files.values().flatten().flat_map(|f| &f.1).find(|f| f.path == *target).map(|f| f.name.clone());
            file.map_or_else(|| picture(&w["icons"][target.as_str()]).or_else(|| pic(format!("shortcut {}", target.trim_start_matches("shell:")))), |n| pic(format!("file {n}")))
        }
        Want::Thumb { path, .. } => pic(format!("file {}", path.rsplit('\\').next()?)),
        Want::Photo { .. } => pic("photo".into()),
        Want::Cover(_) => picture(&w["status"]["media"]["art"]),
        Want::Back(_) => picture(&w["status"]["media"]["art"]).map(|i| live::back(&i)),
        Want::Glow(_) => Weather::glow(x, l),
    }
}

#[test]
#[ignore = "writes pictures"]
fn beside_the_page() {
    let dir = std::env::var("CARDS").expect("CARDS");
    let wall = Image::decode(&std::fs::read(format!("{dir}/wall.jpg")).unwrap()).unwrap();
    for name in std::env::var("NAMES").unwrap_or_else(|_| "a-dark,a-light,a-mono,a-monolight,a-solid,b-dark,c-dark,c-mono,a-dark125,a-dark200,a-light100".into()).split(',') {
        let w: Value = serde_json::from_slice(&std::fs::read(format!("{dir}/web-{name}.json")).unwrap()).unwrap();
        let (now, wide, high, scale) = (Now::at(n(&w["now"]) as i64), w["w"].as_f64().unwrap() as f32, w["h"].as_f64().unwrap() as f32, w["dpr"].as_f64().unwrap() as f32);
        let wish = Wish { dark: w["settings"]["theme"] == "dark", mono: w["settings"]["widget_style"] == "mono", solid: w["settings"]["skin"] == "solid", ..Default::default() };
        let mut d = data(&w, now);
        let shade = Shade::new(&wall, wide, high);
        let mut all = vec![];
        for c in w["cards"].as_array().unwrap() {
            let item = Item { id: s(&c["id"]), kind: s(&c["kind"]), size: s(&c["size"]), place: "desk".into(), x: 0, y: 0, opt: c["opt"].clone() };
            let at = |i: usize| c["at"][i].as_f64().unwrap() as f32;
            let r = R::new(at(0), at(1), at(2), at(3));
            assert_eq!(board::css(&item.size), (r.w, r.h));
            // This wallpaper is not soft, as the real one is: so here the shade of the page counts, and ours only has to be near.
            let veil: f32 = s(&c["veil"]).parse().unwrap();
            assert!((shade::veil(shade.as_ref(), r) - veil).abs() < 0.15, "{} {}: {} {veil}", item.kind, item.size, shade::veil(shade.as_ref(), r));
            let l = Look::new(wish, veil, Some(Paper { image: wall.clone(), whole: R::new(-r.x, -r.y, wide, high) }));
            let Some(mut f) = face(&item.kind) else { continue };
            for _ in 0..3 {
                let x = Ctx { item: &item, d: &d, now, mouse: None, press: None, scale };
                f.hear(&x);
                let new: Vec<_> = f.wants(&x).into_iter().filter(|k| !d.pics.contains_key(k)).map(|k| { let i = give(&w, &k, &d, &x, &l); (k, i.map(Pic::new)) }).collect();
                d.pics.extend(new);
            }
            all.push((item, r, f, l));
        }
        let t = std::time::Instant::now();
        let i = vt_draw::render(wide, high, scale, |c| {
            c.fill(R::new(0., 0., wide, high), 0., if wish.dark { Colour::rgb(18, 18, 18) } else { Colour::WHITE });
            for (item, r, f, l) in &all { c.save(); c.translate(r.x, r.y); shadow(c, &item.size, l, false); draw(f.as_ref(), c, &Ctx { item, d: &d, now, mouse: None, press: None, scale }, l); c.restore(); }
        });
        println!("{name}: {} cards in {:?}", all.len(), t.elapsed());
        i.save_png(format!("{dir}/kit-{name}.png")).unwrap();
    }
}

/// What one step of a clock costs, and one picture of each card of the owner. Its own processor time, not the time that passes.
#[test]
#[ignore = "measures"]
fn how_long_a_step_takes() {
    use windows::Win32::{Foundation::FILETIME, System::Threading::{GetCurrentThread, GetThreadTimes}};
    let used = || { let mut t = [FILETIME::default(); 4]; let [a, b, k, u] = &mut t; unsafe { GetThreadTimes(GetCurrentThread(), a, b, k, u).unwrap(); } let n = |f: &FILETIME| u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime); (n(&t[2]) + n(&t[3])) as f64 / 10_000. };
    let start = 1_797_928_770_000i64;
    let mut d = Data { week: (0, [true, false, false, false, false, false, true]), ..Default::default() };
    d.status = Some(Status { battery: Some((64, false)), media: Some(Media { title: "Night Drive".into(), artist: "The Long Weekend".into(), playing: true, at: 82, long: 205, ..Default::default() }), ..Default::default() });
    let l = Look::new(Wish { dark: true, ..Default::default() }, 0., None);
    for (kind, size) in [("clock", "s"), ("music", "m"), ("calendar", "s"), ("batteries", "m")] {
        let item = board::tests::item("w", kind, size, 0, 0);
        let mut f = face(kind).unwrap();
        let (w, h) = board::css(size);
        let mut once = |i: i64| { let x = Ctx { item: &item, d: &d, now: Now::at(start + i * 1000), mouse: None, press: None, scale: 1.5 }; f.hear(&x); f.key(&x); f.next(&x); vt_draw::render(w, h, 1.5, |c| draw(f.as_ref(), c, &x, &l)); };
        once(0);
        let (from, n) = (used(), 400);
        for i in 1..=n { once(i); }
        println!("{kind} {size}: {:.3} ms of the processor for one picture", (used() - from) / n as f64);
    }
}

/// What no picture of the page shows: under the mouse, pressed, ticked, done, other months, lifted, a contrast theme. To be looked at.
#[test]
#[ignore = "writes a picture"]
fn states() {
    let dir = std::env::var("CARDS").expect("CARDS");
    let w: Value = serde_json::from_slice(&std::fs::read(format!("{dir}/web-a-dark.json")).unwrap()).unwrap();
    let now = Now::at(n(&w["now"]) as i64);
    let d = data(&w, now);
    let forced = Sys { canvas: Colour::BLACK, text: Colour::WHITE, light: Colour::hex(0x1aebff), on_light: Colour::BLACK, grey: Colour::hex(0x3ff23f), button: Colour::BLACK, on_button: Colour::WHITE };
    let plain = Wish { dark: true, ..Default::default() };
    let theme = Wish { forced: Some(forced), more: true, ..plain };
    // kind, size, x, y, how, the mouse, pressed there, clicks before
    type One = (&'static str, &'static str, f32, f32, Wish, Option<(f32, f32)>, bool, Vec<Act>);
    let all: Vec<One> = vec![
        ("calendar", "l", 16., 16., plain, Some((282., 30.)), false, vec![Act::Month(3)]), ("calendar", "s", 376., 16., plain, Some((80., 80.)), true, vec![]), ("reminders", "s", 376., 196., plain, Some((27., 53.)), false, vec![Act::Tick("r1".into())]),
        ("reminders", "m", 556., 16., plain, Some((99., 34.)), false, vec![Act::Tick("r0".into())]), ("shortcuts", "m", 556., 196., plain, Some((250., 40.)), true, vec![]), ("music", "m", 916., 16., plain, Some((246., 131.)), true, vec![Act::Media("playpause")]),
        ("files", "m", 916., 196., plain, Some((55., 90.)), false, vec![]), ("calendar", "m", 16., 376., theme, None, false, vec![]), ("weather", "s", 376., 376., theme, None, false, vec![]), ("batteries", "m", 556., 376., theme, None, false, vec![]),
        ("screen", "m", 916., 376., theme, None, false, vec![]), ("clock", "s", 16., 556., theme, None, false, vec![]), ("reminders", "s", 196., 556., theme, None, false, vec![Act::Tick("r1".into())]), ("music", "s", 376., 556., theme, None, false, vec![]),
        ("rates", "m", 556., 556., theme, None, false, vec![]), ("events", "m", 916., 556., theme, None, false, vec![]),
    ];
    let mut ready = vec![];
    for (kind, size, x, y, wish, mouse, press, acts) in all {
        let mut item = board::tests::item("w", kind, size, 0, 0);
        if kind == "events" { item.opt = serde_json::json!({ "source": "https://a.example.com/one", "source2": "https://a.example.com/two" }); }
        let mut f = face(kind).unwrap();
        let c = |mouse, press| Ctx { item: &item, d: &d, now, mouse, press, scale: 1.5 };
        f.hear(&c(None, None));
        for a in &acts { f.took(a, &c(None, None)); }
        ready.push((item.clone(), f, x, y, Look::new(wish, 0., None), mouse, mouse.filter(|_| press)));
    }
    vt_draw::render(1276., 736., 1.5, |c| {
        c.fill(R::new(0., 0., 1276., 736.), 0., Colour::hex(0x6f86a6));
        for (i, (item, f, x, y, l, mouse, press)) in ready.iter().enumerate() {
            let lifted = i == 1;
            c.save();
            c.translate(*x, *y);
            shadow(c, &item.size, l, lifted);
            draw(f.as_ref(), c, &Ctx { item, d: &d, now, mouse: *mouse, press: *press, scale: 1.5 }, l);
            c.restore();
        }
    }).save_png(format!("{dir}/states.png")).unwrap();
}
