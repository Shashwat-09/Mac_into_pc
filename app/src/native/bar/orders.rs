//! What the menus ask before they open, and what a line of them does. Everything here waits for Windows or a disk: worker threads only.
use super::lists::{self, Act, Line, Now, View};
use crate::{account, commands, finder, menus, mission, peek, saver, small, sound, state::{lock, AppState}, tray};
use std::{sync::{mpsc::channel, Arc, Mutex}, time::Duration};
use tauri::{async_runtime::block_on, AppHandle, Manager};
use vt_draw::{menu::Item, Image};
use vt_win::{tray::TrayIcon, WindowInfo};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsWindow};

// ---------- what is known from the last opening, so that a menu does not wait for it ----------
/// Name and path of the last files, with a small picture of each as far as there is one.
type Recents = Arc<Vec<(String, String, Option<Image>)>>;
#[derive(Default)]
struct Known { recents: Option<Recents>, who: Option<String>, key: Option<bool> }
static KNOWN: Mutex<Known> = Mutex::new(Known { recents: None, who: None, key: None });
/// The very first answer may take so long.
const FIRST: Duration = Duration::from_millis(250);

/// The answer of before at once, and a new one for the next time.
fn lately<T: Clone + Default + Send + 'static>(read: fn(&Known) -> Option<T>, ask: impl FnOnce() -> Option<T> + Send + 'static, write: fn(&mut Known, T)) -> T {
    let (tell, told) = channel();
    crate::background::aside(move || if let Some(v) = crate::background::guard(ask).flatten() { write(&mut lock(&KNOWN), v); let _ = tell.send(()); });
    let had = read(&lock(&KNOWN));
    had.or_else(|| { let _ = told.recv_timeout(FIRST); read(&lock(&KNOWN)) }).unwrap_or_default()
}
fn recents(app: &AppHandle) -> Recents {
    let app = app.clone();
    lately(|k| k.recents.clone(), move || {
        let files = block_on(finder::folder_list(app.clone(), "mac_into_pc:recents".into(), false)).ok()?.items;
        let before = lock(&KNOWN).recents.clone().unwrap_or_default();
        Some(Arc::new(files.into_iter().map(|f| { let i = before.iter().find(|b| b.1 == f.path).and_then(|b| b.2.clone()); (f.name, f.path, i) }).collect()))
    }, |k, v| k.recents = Some(v))
}
/// The small pictures of the recent files, once the main menu is there: one of a file on a drive that is gone may take a minute. True: there are new ones.
pub fn pictures(app: &AppHandle) -> bool {
    let had = lock(&KNOWN).recents.clone().unwrap_or_default();
    let mut new = false;
    for (_, path, _) in had.iter().take(MOST).filter(|f| f.2.is_none()) {
        let Some(i) = crate::native::pics::thumb(app, path, 32).and_then(|b| Image::decode(&b)) else { continue };
        let mut known = lock(&KNOWN);
        // The list may be another one by now.
        if let Some(all) = known.recents.as_mut() { for f in Arc::make_mut(all).iter_mut().filter(|f| f.1 == *path) { f.2 = Some(i.clone()); new = true; } }
    }
    new
}
/// So many of the recent files stand in the menu.
const MOST: usize = 10;
/// Also: Ctrl+Alt+Esc is ours from the first time that this is asked.
fn force_key(app: &AppHandle) -> bool { let app = app.clone(); lately(|k| k.key, move || Some(block_on(menus::force_key(app))), |k, v| k.key = Some(v)) }
fn who() -> String { lately(|k| k.who.clone(), || block_on(account::account()).ok().map(|a| a.name), |k, v| k.who = Some(v)) }
/// What the last asking said.
pub fn key_is_ours() -> bool { lock(&KNOWN).key.unwrap_or(false) }
/// At the start, and after the button Start of the welcome.
pub fn prepare(app: &AppHandle) { recents(app); who(); force_key(app); }

/// The app that the user had in front last, as long as its window is there.
pub fn front(app: &AppHandle) -> Option<WindowInfo> {
    let known = lock(&app.state::<AppState>().front).clone();
    known.filter(|w| unsafe { IsWindow(Some(HWND(w.hwnd as _))) }.as_bool())
}

/// Everything that a menu depends on, and the pictures of its files.
pub fn now(app: &AppHandle, v: View) -> (Now, Recents) {
    let front = front(app);
    let (finder, mission, waits) = { let st = app.state::<AppState>(); let s = lock(&st.settings); (s.finder, s.mission, !s.welcomed) };
    let files = if matches!(v, View::Logo | View::Go) { recents(app) } else { Recents::default() };
    let (of_app, main) = (v == View::App, v == View::Logo);
    let hwnd = front.as_ref().map(|w| w.hwnd);
    let now = Now {
        windows: if matches!(v, View::App | View::Window) { vt_win::list_windows() } else { vec![] },
        finder, mission, waits, force_key: main && force_key(app), who: if main { who() } else { String::new() },
        recents: files.iter().map(|f| (f.0.clone(), f.1.clone())).collect(),
        sound: of_app && level(front.as_ref()).is_some(), top: of_app && hwnd.is_some_and(|h| block_on(peek::window_top(h)) == Ok(true)),
        trash: of_app && lists::is_finder(front.as_ref()) && block_on(peek::bin_state()).is_ok_and(|b| b.items > 0), front,
    };
    (now, files)
}

/// The sound of the program in front: its id, how loud it is, and whether it is muted.
pub fn level(front: Option<&WindowInfo>) -> Option<(String, u8, bool)> {
    let exe = front.map(|w| w.exe.to_lowercase()).filter(|e| !e.is_empty())?;
    block_on(sound::sound_apps()).ok()?.into_iter().find(|a| a.exe.to_lowercase() == exe).map(|a| (a.id, a.level, a.muted))
}

// ---------- the lines for the kit ----------
/// What each line does, by its number. When a menu is told anew while it is open, a line that is still there keeps its number, so that it stays marked;
/// a number never goes over to another line.
#[derive(Clone, Default)]
pub struct Table { acts: Vec<Row> }
#[derive(Clone)]
struct Row { key: String, used: bool, does: (Does, &'static str) }
#[derive(Clone, Debug, PartialEq)]
pub enum Does { Act(Act), Tray(String) }
/// The menus of the kit take the keyboard without the focus and mark a line by its first letter. Whoever goes on typing while one is open would
/// so come to "Lock Screen" with an L and a space. The page knows no letters, and with this sign, which nobody sees, no line begins with one.
const NO_LETTER: char = '\u{2060}';
fn unlettered(label: &str) -> String { format!("{NO_LETTER}{label}") }

impl Table {
    /// Before the lines are made once more. What does not come again does nothing any more.
    pub fn again(&mut self) { for r in &mut self.acts { (r.used, r.does.0) = (false, Does::Act(Act::Nothing)); } }
    fn add(&mut self, key: String, d: Does, sorry: &'static str) -> u32 {
        let new = Row { key, used: true, does: (d, sorry) };
        let i = match self.acts.iter().position(|r| !r.used && r.key == new.key) { Some(i) => { self.acts[i] = new; i } None => { self.acts.push(new); self.acts.len() - 1 } };
        i as u32 + 1
    }
    pub fn of(&self, id: u32) -> Option<&(Does, &'static str)> { Some(&self.acts.get(id.checked_sub(1)? as usize)?.does) }

    pub fn items(&mut self, lines: &[Line], files: &Recents) -> Vec<Item> {
        lines.iter().map(|l| match l {
            Line::Rule => Item::line(),
            Line::Head(t) => Item::head(*t),
            Line::Item(e) => {
                // Two windows may have the same title.
                let key = match &e.act { Act::Windows(ids, "focus", ..) if ids.len() == 1 => format!("w{}", ids[0]), _ => e.label.clone() };
                let mut i = match &e.sub { Some(s) => Item::sub(unlettered(&e.label), self.items(s, files)), None => Item::new(unlettered(&e.label), self.add(key, Does::Act(e.act.clone()), e.sorry)) };
                i = i.symbol(e.sign).keys(&e.keys).off(e.off);
                if let Some(on) = e.on { i = i.checked(on); }
                if let Some(path) = &e.file { i = match files.iter().find(|f| f.1 == *path).and_then(|f| f.2.clone()) { Some(p) => i.picture(p), None => i.symbol("file") }; }
                i
            }
        }).collect()
    }
    /// Every icon that programs have put there, by name.
    pub fn tray(&mut self, icons: &[TrayIcon], picture: impl Fn(&TrayIcon) -> Option<Image>) -> Vec<Item> {
        if icons.is_empty() { return vec![Item::new("No tray icons.", 0).off(true)]; }
        icons.iter().map(|t| {
            let i = Item::new(unlettered(&tray_name(t)), self.add(t.id.clone(), Does::Tray(t.id.clone()), "The program did not respond.")).clicks();
            match picture(t) { Some(p) => i.picture(sixteen(&p)), None => i.symbol("apps") }
        }).collect()
    }
}
/// The kit shows a picture 18 large. Those of the tray are 16: with so much air around it.
fn sixteen(i: &Image) -> Image {
    let n = i.w().max(i.h()).max(1);
    let side = (n * 9).div_ceil(8);
    let (left, top) = ((side - i.w()) / 2, (side - i.h()) / 2);
    let mut bits = vec![0u8; (side * side * 4) as usize];
    for y in 0..i.h() {
        let (to, from, wide) = ((((top + y) * side + left) * 4) as usize, (y * i.w() * 4) as usize, (i.w() * 4) as usize);
        bits[to..to + wide].copy_from_slice(&i.bits()[from..from + wide]);
    }
    Image::from_bgra(side, side, bits)
}
fn file_of(t: &TrayIcon) -> &str { t.exe.rsplit('\\').next().unwrap_or("") }
fn tray_name(t: &TrayIcon) -> String {
    let file = file_of(t);
    let bare = if file.to_lowercase().ends_with(".exe") { &file[..file.len() - 4] } else { file };
    let tip = if t.tip.is_empty() { bare } else { &t.tip };
    tip.split('\n').next().unwrap_or("").into()
}
/// What the hint of its icon in the bar says.
pub fn tray_hint(t: &TrayIcon) -> &str { if t.tip.is_empty() { file_of(t) } else { &t.tip } }

// ---------- doing it ----------
const SAFE: &str = "This does nothing in a safe run.";
/// The menu is closed by now. Err: a sentence for the bar.
pub fn run(app: &AppHandle, act: &Act, sorry: &str) -> Result<(), String> {
    let safe = app.state::<AppState>().safe;
    let done = match act {
        Act::Nothing | Act::Card(_) => Ok(()),
        Act::Order(what) => menus::order(app, what),
        Act::Launch(target, args) => commands::open_target(app, target, *args),
        Act::Small(what) => small::open(app, what, serde_json::Value::Null),
        Act::Settings(page) => commands::open_settings(app, page.map(String::from)),
        Act::Ask(what) => menus::ask_for(app, what),
        Act::Sleep | Act::Lock if safe => Err(SAFE.into()),
        Act::Sleep => vt_system::power::action("sleep"),
        Act::Lock => saver::lock_pc(app),
        Act::Saver => block_on(saver::saver_begin(app.clone())),
        Act::Mission => mission::open(app),
        Act::Reveal(path) => commands::show_file(app, path),
        Act::Top(hwnd, on) => block_on(peek::set_window_top(*hwnd, *on)),
        Act::Windows(ids, action, none, some) => return many(ids, none, some, |h| block_on(commands::window_action(app.clone(), h, (*action).into())), *action == "focus"),
    };
    done.map_err(|e| super::words::why(&e, sorry))
}
/// The same for many windows: at once, or one after the other when the last one is to end in front.
fn many(ids: &[i64], none: &str, some: &str, one: impl Fn(i64) -> Result<(), String> + Sync, in_turn: bool) -> Result<(), String> {
    let done: Vec<Result<(), String>> = if in_turn { ids.iter().map(|h| one(*h)).collect() } else {
        std::thread::scope(|s| { let all: Vec<_> = ids.iter().map(|h| s.spawn(|| one(*h))).collect(); all.into_iter().map(|t| t.join().unwrap_or_else(|_| Err(String::new()))).collect() })
    };
    let bad: Vec<&String> = done.iter().filter_map(|d| d.as_ref().err()).collect();
    match bad.first() { None => Ok(()), Some(e) => Err(super::words::why(e, if bad.len() == ids.len() { none } else { some })) }
}
/// `button`: left, right or double. The program opens its own menu at the mouse.
pub fn tray_click(app: &AppHandle, id: &str, button: &str) -> Result<(), String> {
    block_on(tray::tray_click(app.clone(), id.into(), button.into())).map_err(|e| super::words::why(&e, "The program did not respond."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native::pics::tests::Here;
    use vt_draw::menu::Kind;

    fn icon(id: &str, tip: &str, exe: &str) -> TrayIcon { TrayIcon { id: id.into(), tip: tip.into(), exe: exe.into(), v: 1 } }

    #[test]
    fn a_number_means_one_line_for_ever() {
        let (mut t, none) = (Table::default(), Recents::default());
        let line = |label: &str, act: Act| Line::Item(lists::Entry { label: label.into(), act, ..Default::default() });
        let first = t.items(&[line("a", Act::Sleep), Line::Rule, line("b", Act::Lock)], &none);
        t.again();
        let w = |h: i64| line("Notes", Act::Windows(vec![h], "focus", "", ""));
        let second = t.items(&[line("b", Act::Lock), line("c", Act::Saver), w(7), w(8)], &none);
        assert_eq!((first[0].id, first[2].id, second.iter().map(|i| i.id).collect::<Vec<_>>()), (1, 2, vec![2, 3, 4, 5]));
        assert_eq!([1, 2, 3].map(|i| t.of(i).unwrap().0.clone()), [Act::Nothing, Act::Lock, Act::Saver].map(Does::Act), "a line that is gone does nothing");
        assert!(t.of(0).is_none() && t.of(6).is_none() && t.of(u32::MAX).is_none());
        t.again();
        assert_eq!(t.items(&[w(8), w(7)], &none).iter().map(|i| i.id).collect::<Vec<_>>(), [5, 4], "the same title, but another window");
    }

    #[test]
    fn a_line_gives_the_kit_all_it_has() {
        let files: Recents = Arc::new(vec![("a.png".into(), "C:\\a.png".into(), Some(Image::from_rgba(1, 1, &[1, 2, 3, 255]))), ("b".into(), "C:\\b".into(), None)]);
        let e = |label: &str, path: &str| Line::Item(lists::Entry { label: label.into(), file: Some(path.into()), ..Default::default() });
        let sub = Line::Item(lists::Entry { label: "Recent Items".into(), off: true, sub: Some(vec![Line::Head("Documents"), e("a.png", "C:\\a.png"), e("b", "C:\\b")]), ..Default::default() });
        let on = Line::Item(lists::Entry { label: "Keep on Top".into(), keys: "Ctrl+K".into(), sign: "cog", on: Some(true), ..Default::default() });
        let all = Table::default().items(&[sub, on], &files);
        let Kind::Sub(s) = &all[0].kind else { panic!() };
        assert!(!all[0].enabled && matches!(s[0].kind, Kind::Head) && s[1].picture.is_some() && s[1].symbol.is_empty() && s[2].picture.is_none() && s[2].symbol == "file");
        assert_eq!((all[1].keys.as_str(), all[1].symbol, all[1].checked, all[1].enabled), ("Ctrl+K", "cog", Some(true), true));
    }

    #[test]
    fn the_tray_by_name() {
        let mut t = Table::default();
        let all = t.tray(&[icon("1", "Sync\nUp to date", "C:\\s.exe"), icon("2", "", "C:\\Apps\\Chat.EXE")], |i| (i.id == "1").then(|| Image::from_rgba(1, 1, &[0; 4])));
        assert_eq!(all.iter().map(|i| (i.text.trim_start_matches(NO_LETTER), i.symbol, i.picture.is_some())).collect::<Vec<_>>(), [("Sync", "", true), ("Chat", "apps", false)]);
        assert_eq!(t.of(2).unwrap().0, Does::Tray("2".into()));
        assert_eq!((tray_hint(&icon("2", "", "C:\\Apps\\Chat.EXE")), tray_hint(&icon("1", "a\nb", ""))), ("Chat.EXE", "a\nb"));
        let i = sixteen(&Image::from_rgba(16, 8, &[9, 8, 7, 255].repeat(128)));
        assert_eq!((i.w(), i.h(), i.pixel(1, 5), i.pixel(16, 12), i.pixel(0, 5)[3], i.pixel(1, 4)[3], i.pixel(1, 13)[3]), (18, 18, [9, 8, 7, 255], [9, 8, 7, 255], 0, 0, 0));
        let none = Table::default().tray(&[], |_| None);
        assert!(none.len() == 1 && !none[0].enabled && none[0].text == "No tray icons.");
    }

    #[test]
    fn no_letter_leads_to_a_line_and_nobody_sees_why() {
        use vt_draw::{render, Align, Colour, Font, R};
        let now = Now { front: None, windows: vec![], finder: true, mission: true, waits: false, force_key: true, who: "Sam".into(), recents: vec![("a".into(), "C:\\b\\a".into())], sound: false, top: false, trash: true };
        fn all(items: &[Item]) -> Vec<String> { items.iter().flat_map(|i| match &i.kind { Kind::Sub(s) => { let mut v = all(s); v.push(i.text.clone()); v } Kind::Item => vec![i.text.clone()], _ => vec![] }).collect() }
        for v in [View::Logo, View::App, View::File, View::Edit, View::View, View::Go, View::Window, View::Help] {
            let words = all(&Table::default().items(&now.lines(v), &Recents::default()));
            assert!(!words.is_empty() && words.iter().all(|w| !w.to_lowercase().starts_with(|c: char| c.is_alphanumeric())), "{v:?} {words:?}");
        }
        for f in [400, 500].map(|w| Font::new(13., w).em(-0.02)) {
            let of = |s: &str| { let mut w = 0.; let i = render(120., 24., 1.5, |c| { w = c.measure(s, &f); c.text(s, &f, R::new(11., 4., 100., 16.), Colour::WHITE, Align::Left); }); (w, i.bits().to_vec()) };
            assert!(of("Lock Screen") == of(&unlettered("Lock Screen")));
        }
    }

    #[test]
    fn one_action_for_many_windows() {
        let one = |h: i64| if h < 0 { Err(if h == -1 { "It is stuck.".into() } else { String::new() }) } else { Ok(()) };
        for turn in [true, false] {
            let run = |ids: &[i64]| many(ids, "None.", "Some.", one, turn);
            assert_eq!((run(&[1, 2]), run(&[1, -2]), run(&[-2, -2]), run(&[1, -1]), run(&[])), (Ok(()), Err("Some.".into()), Err("None.".into()), Err("It is stuck.".into()), Ok(())));
        }
    }

    /// The program of the tests runs as `--safe`: nothing on this PC changes.
    #[test]
    fn a_safe_run_touches_nothing() {
        let here = Here::new("orders", |_, _| {});
        let app = here.app.handle();
        for act in [Act::Sleep, Act::Lock, Act::Ask("restart"), Act::Ask("shutdown"), Act::Ask("signout"), Act::Ask("empty-trash"), Act::Order("show-desktop".into()), Act::Order("save:5".into())] {
            assert_eq!(run(app, &act, "Sorry."), Err(SAFE.into()), "{act:?}");
        }
        assert_eq!(run(app, &Act::Order("nonsense".into()), "Sorry."), Err("There is no such command.".into()));
        assert_eq!(run(app, &Act::Reveal("C:\\no such file 1".into()), "Sorry."), Err("That file is no longer there.".into()));
        assert_eq!(run(app, &Act::Nothing, ""), Ok(()));
    }
}
