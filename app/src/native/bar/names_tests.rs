use super::*;
#[test]
fn a_day_is_read_as_on_the_page() {
    let t = SYSTEMTIME { wYear: 2026, wMonth: 12, wDayOfWeek: 6, wDay: 26, wHour: 9, wMinute: 41, wSecond: 7, wMilliseconds: 0 };
    assert_eq!((day_and_time(&t, false), day_and_time(&t, true)), ("Saturday 26 December 2026, 9:41\u{202f}AM".into(), "Saturday 26 December 2026, 09:41".into()));
}

use crate::native::{hud::spoken::reading::{click, found_at_their_places, note, on_stage, play, reader::{loaded, Reader}, rest, soon, window}, menubar::{Bar, Status, Told, TASKS}, pics::tests::Here, Word};
use std::sync::atomic::Ordering::SeqCst;
use vt_draw::Look2;
use vt_system::{Battery, Hardware, Wifi};
use vt_win::{tray::TrayIcon, Rect, WindowInfo};

#[test]
fn the_bar_is_read_and_used_on_a_desktop_that_nobody_sees() { play("native::menubar::names::tests::part_bar"); }

fn front(title: &str, name: &str, exe: &str) -> Option<WindowInfo> { serde_json::from_value(serde_json::json!({ "hwnd": 77, "title": title, "exe": exe, "aumid": "", "app_name": name, "target": exe, "minimized": false, "maximized": false, "focused": true })).unwrap() }
#[test]
#[ignore = "a part of another test"]
fn part_bar() {
    if !on_stage() { return; }
    let here = Here::new("barnames", |s, _| { (s.bar_numbers, s.bar_weather, s.bar_percent, s.icon_pack) = (true, true, true, String::new()); s.weather_place = Some(vt_search::weather::Place { name: "Rajkot".into(), ..Default::default() }); });
    let app = here.app.handle().clone();
    let set = serde_json::from_value(serde_json::to_value(&*crate::state::lock(&tauri::Manager::state::<crate::state::AppState>(&app).settings)).unwrap()).unwrap();
    let ours = app.clone();
    let s = vt_draw::open(Look2 { title: "Mac_into_pc menu bar", topmost: true, through: false, focusable: false, class: "MacIntoPcMenuBar" }, move |s| Bar::new(ours, s.clone(), set, Default::default())).unwrap();
    let (k, h) = (f64::from(s.scale()), s.hwnd());
    s.send(Told::Word(Word::Place { area: Rect { x: 0, y: 0, w: (1500. * k) as i32, h: (34. * k) as i32 }, scale: k }));
    s.send(Told::Status(Box::new(Status {
        wifi: Wifi { available: true, on: true, ssid: Some("Home".into()), signal: Some(80) }, ethernet: Some(false), battery: Some(Battery { percent: 64, charging: true, minutes_left: None }),
        hardware: Some(Hardware { cpu: 17, mem_percent: 61, ..Default::default() }), awake: true, media: Some("Playing: Night Drive, The Long Weekend".into()),
    })));
    s.send(Told::Sky(Some(Sky { temp: 21.4, code: 2, day: true, place: "Rajkot".into() })));
    s.send(Told::Tray(["Sync\nUp to date", "Chat"].iter().enumerate().map(|(i, t)| TrayIcon { id: i.to_string(), tip: t.to_string(), exe: "C:\\a.exe".into(), v: 1 }).collect()));
    s.send(Told::Front(front("Plan - Notes", "Notes", "C:\\Apps\\Notes.exe")));
    s.send(Told::Quiet(true));
    s.send(Told::Word(Word::Show(true)));
    soon("the bar shows", || window("MacIntoPcMenuBar") != 0);
    rest(600);
    note(&format!("the library for screen readers before anybody asked: {}", if loaded() { "there" } else { "not there" }));
    let a = Reader::new();
    let f = a.read(h);
    note(&f.tree());
    let said = f.tree();
    for line in [
        "  button: Main menu (collapsed)", "  button: Notes (collapsed) // Plan - Notes", "  group: Menus of the app", "    button: File (collapsed)", "    button: Help (collapsed)",
        "  button: Playing: Night Drive, The Long Weekend (collapsed)", "  button: Processor 17%, memory 61%. Opens Task Manager", "  button: Partly cloudy in Rajkot, 21 degrees (collapsed) // Partly cloudy in Rajkot",
        "  group: Tray", "    button: Sync // Sync\nUp to date", "    button: Chat", "  button: Do Not Disturb is on (collapsed)", "  button: Battery 64%, charging (collapsed)", "  button: Wi-Fi, Home (collapsed)", "  button: Search (collapsed)", "  button: Control Center, keep awake is on (collapsed)",
    ] { assert!(said.contains(&format!("{line}\n")), "no {line:?} in\n{said}"); }
    note(&format!("found from their places on the screen: {}", found_at_their_places(&a, &f, &[])));

    // The numbers lead to the Task Manager, a click beside them does not. Nothing is started here: it is only counted.
    let n = f.find("Processor 17%, memory 61%. Opens Task Manager").unwrap().at;
    let clock = f.kids.last().unwrap().at;
    assert_eq!(TASKS.load(SeqCst), 0);
    click(h, n[0] + n[2] / 2, 10, false);
    assert_eq!(TASKS.load(SeqCst), 1, "a click on the numbers");
    for x in [n[0] - (60. * k) as i32, clock[0] + clock[2] + 4, 2] { click(h, x, 10, false); } // the free middle, beyond the clock, before the logo
    assert_eq!(TASKS.load(SeqCst), 1, "a click beside them");
    click(h, n[0] + n[2] / 2, 10, true);
    assert_eq!((TASKS.load(SeqCst), std::mem::take(&mut *super::super::PAGES.lock().unwrap())), (1, vec!["control"]), "the right button shows what the left one did before");
    a.press(h, "Processor 17%, memory 61%. Opens Task Manager");
    rest(250);
    assert_eq!(TASKS.load(SeqCst), 2, "and by a screen reader");
    note("the numbers ask for the Task Manager: by a click, by a reader, not beside them");

    // The moon leads to the Control Center, and goes when it is not quiet any more. Nothing is switched here.
    let moon = f.find("Do Not Disturb is on").unwrap().at;
    click(h, moon[0] + moon[2] / 2, 10, false);
    a.press(h, "Do Not Disturb is on");
    rest(250);
    assert_eq!(std::mem::take(&mut *super::super::PAGES.lock().unwrap()), ["control"; 2]);
    s.send(Told::Quiet(false));
    rest(250);
    assert!(!a.read(h).tree().contains("Do Not Disturb"));

    // A menu, opened by the reader; its title says that it is open.
    a.press(h, "File");
    soon("the menu File", || window("VtMenu") != 0);
    rest(300);
    assert_eq!(a.read(h).find("File").unwrap().open, Some(true));
    let m = a.read(window("VtMenu"));
    note(&m.tree());
    assert!(m.name == "File" && m.kind == "menu" && m.kids.iter().filter(|l| l.kind == "menu item").count() > 3 && m.kids.iter().any(|l| !l.keys.is_empty()));
    a.press(h, "File");
    soon("it is gone", || window("VtMenu") == 0);
    // The app menu leads to About, a sheet of ours.
    a.press(h, "Notes");
    soon("the menu of the app", || window("VtMenu") != 0);
    rest(300);
    note(&a.read(window("VtMenu")).tree());
    a.press(window("VtMenu"), "About Finder"); // nobody is in front here, so the lines are those of the Finder
    soon("About", || window("MacIntoPcSlip") != 0);
    rest(400);
    let about = a.read(window("MacIntoPcSlip"));
    note(&about.tree());
    assert!(about.name == "About Notes" && about.find("Notes").is_some() && about.find("C:\\Apps\\Notes.exe").is_some());
    s.send(Told::Word(Word::Dismiss));
    soon("it is gone", || window("MacIntoPcSlip") == 0);
    // Nobody in front: the Finder, with its menu Go and a field for a path.
    s.send(Told::Front(None));
    rest(300);
    a.press(h, "Go");
    soon("the menu Go", || window("VtMenu") != 0);
    rest(300);
    note(&a.read(window("VtMenu")).tree());
    a.press(window("VtMenu"), "Go to Folder\u{2026}");
    soon("the field", || window("MacIntoPcSlip") != 0);
    rest(400);
    let slip = a.read(window("MacIntoPcSlip"));
    note(&slip.tree());
    assert!(slip.kids[0].kind == "edit" && slip.kids[0].name == "Go to Folder" && slip.find("Cancel").is_some_and(|c| c.press) && slip.find("Go").is_some_and(|c| c.press));
    s.send(Told::Word(Word::Dismiss));
    soon("it is gone", || window("MacIntoPcSlip") == 0);

    // The volume and the switcher: only read, for a pull there would change the sound of this PC.
    let (m, k) = vt_win::primary_monitor();
    let at = Rect { x: m.x + 100, y: m.y + 200, w: (350. * k) as i32, h: (130. * k) as i32 };
    crate::native::hud::show(&app, at, at, k).unwrap();
    crate::native::hud::tell(Some(&crate::hud::Hud { v: 1, kind: "volume", level: 40, muted: false, device: "Speakers".into(), glass: None }));
    rest(500);
    let v = a.read(window("MacIntoPcVolume"));
    note(&v.tree());
    assert!(v.find("Volume, Speakers").is_some_and(|b| b.kind == "slider" && b.value == "40%" && b.level == Some(40.)));
    crate::native::hud::hide();
    let one = |n: &str| crate::native::switcher::One { name: n.into(), target: String::new() };
    let row = crate::native::switcher::Row { open: true, at: 1, apps: vec![one("Finder"), one("Notes"), one("Revit")], icon: 96., gap: 12., side: 24., over: 24. };
    let at = Rect { x: m.x + 100, y: m.y + 200, w: (600. * k) as i32, h: (220. * k) as i32 };
    crate::native::switcher::lay(&app, at, at, k, &crate::native::switcher::Row { open: false, ..row.clone() }).unwrap();
    crate::native::switcher::tell(row);
    crate::native::switcher::show();
    rest(500);
    let sw = window("MacIntoPcSwitcher");
    let v = a.read(sw);
    note(&v.tree());
    assert_eq!(v.tree(), "list: Open apps\n  list item: Finder (not selected)\n  list item: Notes [selected]\n  list item: Revit (not selected)\n");
    a.press(sw, "Revit");
    rest(200);
    assert_eq!(a.read(sw).kids.iter().map(|c| c.chosen == Some(true)).collect::<Vec<_>>(), [false, false, true]);

    // The bar goes while a reader holds something of it.
    let held = a.element(h, "Search").unwrap();
    s.close();
    soon("the bar is gone", || window("MacIntoPcMenuBar") == 0);
    rest(200);
    assert!(unsafe { held.CurrentName() }.map_or(true, |n| n.is_empty()));
    note("to the end");
    drop(here);
    std::process::exit(0);
}
