//! page.json holds the menus as ui/panel built them from its sample data, for five things in front and with other settings: names, order, shortcuts,
//! marks, signs, and what can do nothing. Ours have to be the same, line by line.
use super::*;
use serde_json::{json, Value};

const PAGE: &str = include_str!("page.json");

/// A line as the fixture has it: what is empty, false or nothing is left out.
fn told(l: &Line) -> Value {
    match l {
        Rule => json!("-"),
        Head(t) => json!({ "head": t }),
        Item(e) => {
            let mut o = json!({ "label": e.label });
            let mut put = |k: &str, v: Value| o[k] = v;
            if !e.keys.is_empty() { put("keys", json!(e.keys)); }
            if e.sub.is_some() { put("sub", json!(true)); }
            if e.off { put("off", json!(true)); }
            if let Some(on) = e.on { put("on", json!(on.to_string())); }
            let sign = match e.sign { _ if e.file.is_some() => "picture".into(), "laptop" | "cog" | "house" | "people" => "lines".into(), s if s.starts_with("screen:") => format!("screen:{}", s.split(';').count()), s => s.to_string() };
            if !sign.is_empty() { put("sign", json!(sign)); }
            o
        }
    }
}
fn front_view(name: &str) -> View {
    [View::Logo, View::App, View::File, View::Edit, View::View, View::Go, View::Window, View::Help, View::Tray].into_iter().find(|v| name.ends_with(&format!("-{}", v.name()))).unwrap()
}
fn now(name: &str, page: &Value) -> Now {
    let front: Option<WindowInfo> = serde_json::from_value(page["front"].clone()).unwrap();
    let set = |what: &str| name == what;
    Now {
        windows: serde_json::from_value(page["windows"].clone()).unwrap(),
        finder: !matches!(name, "set-desktop-file" | "set-desktop-view" | "set-finder-app"), mission: !set("set-app-window"), waits: set("set-app-window") || set("set-finder-logo"),
        // The sample of the page knows it only for a front window that was asked for.
        force_key: page["who"] != "", who: page["who"].as_str().unwrap().into(), recents: serde_json::from_value(page["recents"].clone()).unwrap(),
        sound: front.as_ref().is_some_and(|f| page["sounds"].as_array().unwrap().iter().any(|s| s.as_str().unwrap().eq_ignore_ascii_case(&f.exe))),
        top: false, trash: true, front,
    }
}

#[test]
fn every_menu_has_the_lines_of_the_page() {
    let page: serde_json::Map<String, Value> = serde_json::from_str(PAGE).unwrap();
    let (mut lines, mut views) = (0, std::collections::HashSet::new());
    for (name, p) in &page {
        let v = front_view(name);
        if v == View::Tray { continue; } // its lines are the icons: orders.rs
        views.insert((name.split('-').next().unwrap(), v));
        let ours = now(name, p).lines(v);
        // The volume of the app has a sheet of its own: one line in the place of the slider.
        let theirs = |v: &Value| v.as_array().unwrap().iter().map(|l| if l["volume"] == true { json!({ "label": "Volume\u{2026}" }) } else { l.clone() }).collect::<Vec<_>>();
        let same = |a: Vec<Value>, b: Vec<Value>, at: &str| { for (a, b) in a.iter().zip(&b) { assert_eq!(a, b, "{at}"); } assert_eq!(a.len(), b.len(), "{at}"); a.len() };
        lines += same(ours.iter().map(told).collect(), theirs(&p["lines"]), name);
        let mut subs = 0;
        for l in &ours {
            let Item(Entry { label, sub: Some(s), .. }) = l else { continue };
            subs += 1;
            lines += same(s.iter().map(told).collect(), theirs(&p["subs"][label]), &format!("{name}, {label}"));
        }
        assert_eq!(subs, p["subs"].as_object().unwrap().len(), "{name}");
    }
    assert!(views.len() >= 5 * 8 && lines > 500, "{} menus, {lines} lines", views.len());
}

fn all(lines: &[Line]) -> Vec<Entry> { lines.iter().flat_map(|l| match l { Item(e) => { let mut v = vec![e.clone()]; v.extend(all(e.sub.as_deref().unwrap_or(&[]))); v } _ => vec![] }).collect() }
fn sample(name: &str) -> Now { let page: Value = serde_json::from_str(PAGE).unwrap(); now(name, &page[name]) }

#[test]
fn every_line_does_something_that_menus_rs_knows() {
    for name in ["app-app", "finder-app", "settings-app", "desktop-app", "explorer-app", "notes-app"] {
        for v in [View::Logo, View::App, View::File, View::Edit, View::View, View::Go, View::Window, View::Help] {
            let n = sample(name);
            for e in all(&n.lines(v)) {
                match &e.act {
                    Act::Nothing => assert!(e.off || e.sub.is_some(), "{name} {}", e.label),
                    Act::Order(what) => {
                        assert!(crate::menus::knows(what), "{name} {}: {what}", e.label);
                        // Every order is for the window that this menu was built for.
                        let Some(w) = &n.front else { continue };
                        if !what.starts_with("go:") && !what.starts_with("to:") { assert!(what.ends_with(&format!(":{}", w.hwnd)), "{what}"); }
                    }
                    Act::Ask(what) => assert!(crate::menus::asks(what), "{what}"),
                    _ => {}
                }
                assert!(e.sorry.is_empty() || e.sorry.ends_with('.') && e.sorry.len() < 90);
            }
        }
    }
}

#[test]
fn what_ends_the_session_is_only_ever_a_question() {
    let l = all(&sample("app-logo").lines(View::Logo));
    let act = |label: &str| l.iter().find(|e| e.label.starts_with(label)).unwrap_or_else(|| panic!("{label}")).act.clone();
    assert_eq!(["Restart", "Shut Down", "Log Out", "Quit Mac_into_pc"].map(act), [Act::Ask("restart"), Act::Ask("shutdown"), Act::Ask("signout"), Act::Ask("quit")]);
    assert_eq!([act("Sleep"), act("Lock Screen")], [Act::Sleep, Act::Lock]);
    // Nowhere else.
    for v in [View::App, View::File, View::Edit, View::View, View::Go, View::Window, View::Help] {
        assert!(all(&sample("app-logo").lines(v)).iter().all(|e| !matches!(e.act, Act::Sleep | Act::Lock | Act::Ask("restart" | "shutdown" | "signout" | "quit"))));
    }
}

#[test]
fn hiding_and_quitting_mean_the_right_windows() {
    let w = |hwnd, target: &str, minimized| WindowInfo { hwnd, title: format!("w{hwnd}"), exe: target.into(), aumid: String::new(), app_name: target.into(), target: target.into(), minimized, maximized: false, focused: false };
    let mut n = sample("app-app");
    n.windows = vec![w(3, "C:\\a.exe", false), w(1, "C:\\a.exe", true), w(7, "C:\\b.exe", false), w(8, "C:\\b.exe", true)];
    n.front = Some(w(3, "C:\\a.exe", false));
    let of = |n: &Now, label: &str| match all(&n.app()).into_iter().find(|e| e.label.starts_with(label)).unwrap().act { Act::Windows(ids, what, ..) => (ids, what), a => panic!("{a:?}") };
    assert_eq!((of(&n, "Hide C"), of(&n, "Hide Others"), of(&n, "Show All"), of(&n, "Quit")), ((vec![3], "minimize"), (vec![7], "minimize"), (vec![1, 8, 3], "focus"), (vec![3, 1], "close")));
    assert_eq!(n.count(), 2);
    // Its window is so new that it is not in the list yet.
    n.front = Some(w(9, "C:\\c.exe", false));
    assert_eq!((of(&n, "Quit"), n.count()), ((vec![9], "close"), 1));
}

#[test]
fn small_things() {
    let mut n = sample("app-app");
    n.who = " Sam  Ann Miller ".into();
    n.recents.clear();
    let l = all(&n.logo());
    assert!(l.iter().any(|e| e.label == "Log Out Sam Ann\u{2026}") && l.iter().any(|e| e.label == "No Recent Items" && e.off));
    assert!(all(&n.go()).iter().any(|e| e.label == "No Recent Folders" && e.off));
    n.who.clear();
    assert!(all(&n.logo()).iter().any(|e| e.label == "Log Out\u{2026}"));
    let Act::Launch(url, None) = &all(&n.help())[0].act else { panic!() };
    assert_eq!(url, "https://www.google.com/search?q=Revit%20Windows%20help");
    let (none, every) = (Keys { win_key: true, space: false, shots: false, force: false, switcher: false, mission: false }, Keys { win_key: false, space: true, shots: true, force: true, switcher: true, mission: true });
    assert_eq!(shortcuts(none), [("Search", "Windows key"), ("Next Menu", "Right"), ("Close a Menu", "Esc")]);
    assert_eq!(shortcuts(every).len(), 10);
}

/// BAR: the folder of drawn_tests.rs. Our menus on the wallpaper, solid as those of the page in menus/solid-*.png.
#[test]
#[ignore = "writes pictures"]
fn menus_beside_the_page() {
    use vt_draw::{menu, render, Colour, Image, R as Place};
    let dir = std::env::var("BAR").expect("BAR");
    let wall = Image::decode(&std::fs::read(format!("{dir}/walls/wall.png")).unwrap()).unwrap();
    let icon = |id: &str| Image::decode(&std::fs::read(format!("{dir}/tray/{id}.png")).ok()?);
    for (name, v) in [("app-logo", View::Logo), ("app-window", View::Window), ("app-tray", View::Tray), ("finder-file", View::File), ("app-go", View::Go), ("finder-app", View::App)] {
        let mut t = crate::native::menubar::orders::Table::default();
        let items = if v == View::Tray {
            let all: Vec<_> = ["OneDrive - Up to date", "Slack", "Realtek HD Audio Manager", "Steam", "Docker Desktop is running"].iter().enumerate().map(|(i, tip)| vt_win::tray::TrayIcon { id: format!("t{i}"), tip: tip.to_string(), exe: String::new(), v: 1 }).collect();
            t.tray(&all, |i| icon(&i.id))
        } else { t.items(&sample(name).lines(v), &Default::default()) };
        let (wide, slim) = v.wide();
        let style = menu::Style { dark: true, solid: true, accent: Colour::hex(0x306ee2), behind: None };
        let i = render(640., 560., 1.5, |c| {
            let k = (640. / wall.w() as f32).max(560. / wall.h() as f32);
            let (w, h) = (wall.w() as f32 * k, wall.h() as f32 * k);
            c.image(&wall, Place::new((640. - w) / 2., (560. - h) / 2., w, h), 1.);
            menu::draw(c, (640., 560.), (30., 6.), menu::Anchor::Bar, items, &style, menu::Bar { wide, slim }, &[]);
        });
        i.save_png(format!("{dir}/menus/ours-{name}.png")).unwrap();
    }
}
