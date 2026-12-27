//! Menus that look and act like those of our pages (ui/panel/menu.js, ui/finder/menu.js, the menus in ui/dock.js).
use crate::window::open as open_window;
use crate::{Colour, Image, Look2, Sheet};
use sheet::{Msg, Shown, Tell};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::Arc;

mod board;
mod glass;
mod sheet;
mod watch;

/// What `done` gets for an arrow key to the menu at the right or left of one in the menu bar.
pub const NEXT: u32 = u32::MAX;
pub const PREVIOUS: u32 = u32::MAX - 1;
/// Added to the id of a line with `clicks`.
pub const RIGHT: u32 = 1 << 30;
pub const DOUBLE: u32 = 1 << 29;

/// One line. Make it with `Item::new`, `Item::line`, `Item::head`, `Item::sub`: more may be added here.
#[derive(Clone, Default)]
pub struct Item {
    pub text: String,
    /// A name of `glyph`, or one of the drawn ones of the main menu: laptop, cog, house, people; tag. "" is none.
    /// "screen:0,0,46,100;54,0,46,100": a small screen with windows, each x, y, width and height in percent.
    pub symbol: &'static str,
    /// The keys at the right, "Ctrl+C".
    pub keys: String,
    /// Some: a line that can be chosen or not; then all lines begin behind the place of the check mark.
    pub checked: Option<bool>,
    pub enabled: bool,
    pub danger: bool,
    pub kind: Kind,
    /// What a screen reader says instead of `text`, when a mark adds something that is not a check: "Notes, in front". The mark itself is not told then.
    pub said: String,
    /// Given to `done`.
    pub id: u32,
    /// A diamond in the place of the check mark: this window is in the dock.
    pub low: bool,
    /// A small picture before the words.
    pub picture: Option<Image>,
    /// A coloured dot before the words: a tag.
    pub dot: Option<Colour>,
    /// Right click and double click count too: `RIGHT` and `DOUBLE`. A single click then waits 250 ms.
    pub clicks: bool,
}
#[derive(Clone, Default)]
pub enum Kind {
    #[default]
    Item,
    /// Between two groups.
    Line,
    /// Small grey words over a group.
    Head,
    Sub(Vec<Item>),
    /// Coloured dots beside each other; each has a `dot`, `checked` and an `id`.
    Dots(Vec<Item>),
}
impl Item {
    pub fn new(text: impl Into<String>, id: u32) -> Item { Item { text: text.into(), id, enabled: true, ..Default::default() } }
    pub fn line() -> Item { Item { kind: Kind::Line, ..Default::default() } }
    pub fn head(text: impl Into<String>) -> Item { Item { text: text.into(), kind: Kind::Head, ..Default::default() } }
    pub fn sub(text: impl Into<String>, items: Vec<Item>) -> Item { Item { text: text.into(), kind: Kind::Sub(items), enabled: true, ..Default::default() } }
    pub fn dots(items: Vec<Item>) -> Item { Item { kind: Kind::Dots(items), enabled: true, ..Default::default() } }
    pub fn symbol(self, symbol: &'static str) -> Item { Item { symbol, ..self } }
    pub fn keys(self, keys: impl Into<String>) -> Item { Item { keys: keys.into(), ..self } }
    pub fn checked(self, on: bool) -> Item { Item { checked: Some(on), ..self } }
    pub fn said(self, said: impl Into<String>) -> Item { Item { said: said.into(), ..self } }
    pub fn low(self) -> Item { Item { low: true, ..self } }
    pub fn off(self, off: bool) -> Item { Item { enabled: !off, ..self } }
    pub fn danger(self) -> Item { Item { danger: true, ..self } }
    pub fn picture(self, p: Image) -> Item { Item { picture: Some(p), ..self } }
    pub fn clicks(self) -> Item { Item { clicks: true, ..self } }
    fn has_sign(&self) -> bool { !self.symbol.is_empty() }
    /// Its sign is a drawing and not a letter of our font.
    fn drawn(&self) -> bool { self.symbol.starts_with("screen:") || sheet::lines_of(self.symbol).is_some() }
    pub fn dot(self, c: Colour) -> Item { Item { dot: Some(c), ..self } }
}

/// Where the point `at` (physical px of the screen) is, and whose menu it looks like.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Anchor {
    /// Its upper left corner: the menus of the desktop, at the pointer.
    Point,
    /// Its upper left corner, and it stays there: a menu that hangs under the menu bar.
    Bar,
    /// The middle of its lower edge: the menus of the dock.
    Dock,
}

/// behind: what the whole screen (monitor) shows where the menu opens, already blurred, in any size: a sixth of the pixels is enough.
/// The menu cuts its own piece out of it and lays its tint over it. Without it, or `solid`, the menu is opaque.
#[derive(Clone)]
pub struct Style { pub dark: bool, pub solid: bool, pub accent: Colour, pub behind: Option<Image> }

/// How much tint the glass of menus has: the slider "Liquid Glass", 0 to 1. Once at the start and when the setting changes; 0.5 without it.
pub fn set_amount(k: f32) { glass::set_amount(k); }

/// wide: css px, its width on the Mac: taken when the lines have room in it. slim: its drawn signs are all narrow ones.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bar { pub wide: f32, pub slim: bool }

/// An open menu. Dropping this does not close it.
#[derive(Clone)]
pub struct Menu { sheet: Option<Sheet<Msg>>, open: Arc<AtomicBool> }
impl Menu {
    /// At once, without a fade: another one may stand there already. `done` gets None.
    pub fn close(&self) { if let Some(s) = &self.sheet { s.send(Msg::Close); } }
    /// What a screen reader calls it: "Main menu". Without it a menu is just a menu.
    pub fn named(self, name: impl Into<String>) -> Menu { if let Some(s) = &self.sheet { s.send(Msg::Named(name.into())); } self }
    /// False as soon as something was chosen or it began to go.
    pub fn is_open(&self) -> bool { self.open.load(SeqCst) }
    /// Other lines, at the same place. The marked line and an open second menu stay when they are still there (same id and words).
    pub fn set(&self, items: Vec<Item>) { if let Some(s) = &self.sheet { s.send(Msg::Set(items)); } }
}

/// Shows a menu. `done` is called once, on the thread of the menu: with the id of the chosen line, or None when it was closed. The menu never takes
/// the focus and never holds the mouse: other windows get their moves, and the press that closes it.
pub fn open(at: (i32, i32), anchor: Anchor, items: Vec<Item>, style: Style, done: impl FnOnce(Option<u32>) + Send + 'static) -> Menu { make(at, anchor, items, style, Bar::default(), Box::new(done), None) }
/// A menu of the menu bar with its measures. The arrows to the left and right end it with `PREVIOUS` and `NEXT`.
pub fn open_bar(at: (i32, i32), items: Vec<Item>, style: Style, bar: Bar, done: impl FnOnce(Option<u32>) + Send + 'static) -> Menu { make(at, Anchor::Bar, items, style, bar, Box::new(done), None) }
/// On the thread of `near`, which saves the memory of another one. Only out of its `input` or `told`; `done` then comes on that thread too, so let it only `send`.
pub fn open_beside<M: Send + 'static>(near: &Sheet<M>, at: (i32, i32), anchor: Anchor, items: Vec<Item>, style: Style, bar: Bar, done: impl FnOnce(Option<u32>) + Send + 'static) -> Menu {
    make(at, anchor, items, style, bar, Box::new(done), Some(&|l, f| near.beside(l, f)))
}

/// Draws a menu without a window, for pictures in tests: on a screen of `screen` css px, whose picture lies under it already. `at` in css px. `keys`: virtual
/// keys pressed after opening (40 down, 39 right).
#[allow(clippy::too_many_arguments)]
pub fn draw(c: &mut crate::Canvas, screen: (f32, f32), at: (f32, f32), anchor: Anchor, items: Vec<Item>, style: &Style, bar: Bar, keys: &[u16]) { sheet::paint_all(c, screen, at, anchor, items, style, bar, keys); }

type Maker = Box<dyn FnOnce(&Sheet<Msg>) -> Shown + Send>;
type Way<'a> = &'a dyn Fn(Look2, Maker) -> Result<Sheet<Msg>, String>;
const LOOK: Look2 = Look2 { title: "Menu", topmost: true, through: false, focusable: false, class: "VtMenu" };
fn make(at: (i32, i32), anchor: Anchor, items: Vec<Item>, style: Style, bar: Bar, done: sheet::Done, way: Option<Way>) -> Menu {
    let open = Arc::new(AtomicBool::new(true));
    let (tell, on) = (Tell::new(done), open.clone());
    let maker: Maker = Box::new(move |s| { let f = Shown::new(s, at, anchor, items, style, bar, tell, on, false); s.show(true); s.once_shown(Msg::There); f });
    // When it fails, `tell` is dropped with the rest and says None.
    let made = match way { Some(w) => w(LOOK, maker), None => open_window(LOOK, maker) };
    if let Err(e) = &made { crate::window::fault(e); open.store(false, SeqCst); }
    Menu { sheet: made.ok(), open }
}

#[cfg(test)]
mod tests {
    //! The whole menu in a message-only window, which never comes to the screen and listens to nothing: what the listener would tell it is sent by hand.
    use super::*;
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    fn shown(items: Vec<Item>) -> (Menu, mpsc::Receiver<Option<u32>>) {
        let (tell, told) = mpsc::channel();
        let (open, style) = (Arc::new(AtomicBool::new(true)), Style { dark: true, solid: true, accent: Colour::hex(0x306ee2), behind: None });
        let (t, on) = (Tell::new(Box::new(move |v| { let _ = tell.send(v); })), open.clone());
        let sheet = crate::window::start(LOOK, true, move |s: &Sheet<Msg>| { let f = Shown::new(s, (100, 100), Anchor::Bar, items, style, Bar::default(), t, on, true); s.show(true); f }).unwrap();
        (Menu { sheet: Some(sheet), open }, told)
    }
    fn key(m: &Menu, vk: u16) { if let Some(s) = &m.sheet { s.send(Msg::Key { vk, letter: None }); } }
    fn end(r: &mpsc::Receiver<Option<u32>>) -> Option<Option<u32>> { r.recv_timeout(Duration::from_millis(800)).ok() }
    fn gone(m: &Menu) -> bool { let t = Instant::now(); while m.sheet.as_ref().is_some_and(|s| s.hwnd() != 0) { if t.elapsed().as_secs() > 2 { return false; } std::thread::sleep(Duration::from_millis(5)); } true }
    fn items() -> Vec<Item> { vec![Item::new("Open", 1), Item::sub("More", vec![Item::new("One", 21)]), Item::new("Tray", 3).clicks()] }

    #[path = "../../../tests/reader/mod.rs"]
    mod reader;
    /// A menu with one of everything, read and used by a real client of UI Automation.
    #[test]
    fn a_screen_reader_reads_and_uses_it() {
        use crate::names::{tests::{PLAYED, TOLD}, Event};
        use windows::core::Interface;
        let dot = |t: &str, id, on| Item::new(t, id).dot(Colour::WHITE).checked(on);
        let all = || vec![
            Item::head("Windows"), Item::new("\u{2060}Plan", 1).checked(true).said("Plan, in front"), Item::line(), Item::new("Open", 2).keys("Ctrl+O"), Item::new("Paste", 3).off(true),
            Item::new("Keep on Top", 4).checked(false), Item::sub("Sort By", vec![Item::new("Name", 51).checked(true), Item::new("Kind", 52).checked(false)]), Item::dots(vec![dot("Red", 61, true), dot("Blue", 62, false)]), Item::new("Tray", 7).clicks(),
        ];
        PLAYED.store(true, SeqCst);
        let (m, r) = shown(all());
        let m = m.named("Main menu");
        std::thread::sleep(Duration::from_millis(300));
        let h = m.sheet.as_ref().unwrap().hwnd();
        let a = reader::Reader::new();
        let f = a.read(h);
        println!("{}", f.tree());
        assert_eq!(f.tree(), "menu: Main menu
  text: Windows
  menu item: Plan, in front
  separator: \n  menu item: Open <Ctrl+O>
  menu item: Paste {disabled}
  menu item: Keep on Top (off)
  menu item: Sort By (collapsed)
  group: Tags
    check box: Red [on]
    check box: Blue (off)
  menu item: Tray
");
        // Each line has its place, one below the other, and is found there.
        let lines: Vec<&reader::Found> = f.all().into_iter().map(|l| l.1).filter(|l| l.kind == "menu item").collect();
        assert!(lines.windows(2).all(|w| w[0].at[1] + w[0].at[3] <= w[1].at[1] && w[0].at[2] > 60), "{lines:?}");
        for l in &lines { assert_eq!(a.at(h, l.at[0] + l.at[2] / 2, l.at[1] + l.at[3] / 2), l.name); }
        // The second menu opens, belongs to its line, and closes again.
        a.press(h, "Sort By");
        std::thread::sleep(Duration::from_millis(200));
        let sub = a.read(h).find("Sort By").unwrap().clone();
        assert_eq!(sub.tree(), "menu item: Sort By [expanded]\n  menu: Sort By\n    menu item: Name [on]\n    menu item: Kind (off)\n");
        assert!(sub.find("Kind").unwrap().at[0] > lines[0].at[0] + 60, "beside it: {sub:?}");
        a.press(h, "Sort By");
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(a.read(h).find("Sort By").unwrap().open, Some(false));
        // The keys: the reader is told which line has them.
        TOLD.lock().unwrap().retain(|t| t.0 != h);
        for _ in 0..2 { key(&m, 40); std::thread::sleep(Duration::from_millis(100)); }
        let here = a.read(h).all().into_iter().find(|l| l.1.here).map(|l| l.1.name.clone());
        assert!(here.is_some());
        let told: Vec<Event> = TOLD.lock().unwrap().iter().filter(|t| t.0 == h).map(|t| t.1).collect();
        assert!(told.len() == 2 && told.iter().all(|e| matches!(e, Event::Here(_))), "{told:?}");
        // The right button of a line that knows it; then the menu is over, and says so.
        let e = a.element(h, "Tray").unwrap();
        unsafe { e.cast::<windows::Win32::UI::Accessibility::IUIAutomationElement3>().unwrap().ShowContextMenu().unwrap(); }
        assert_eq!(end(&r), Some(Some(7 | RIGHT)));
        assert!(gone(&m) && TOLD.lock().unwrap().contains(&(h, Event::Closed)));
        PLAYED.store(false, SeqCst);
        assert!(unsafe { e.CurrentName() }.is_err() || unsafe { e.CurrentName() }.unwrap().is_empty(), "it is gone");
        // A line of a second menu, chosen without opening it by hand.
        let (m, r) = shown(all());
        std::thread::sleep(Duration::from_millis(300));
        let h = m.sheet.as_ref().unwrap().hwnd();
        a.press(h, "Sort By");
        std::thread::sleep(Duration::from_millis(200));
        a.press(h, "Kind");
        assert_eq!(end(&r), Some(Some(52)));
    }

    #[test]
    fn it_tells_its_end_once_and_goes() {
        let (m, r) = shown(items());
        for k in [40, 40, 39, 13] { key(&m, k); }
        assert_eq!(end(&r), Some(Some(21)));
        assert!(!m.is_open());
        key(&m, 13);
        assert!(gone(&m), "after the fade the window is gone");
        assert_eq!(end(&r), None);

        let (m, r) = shown(items());
        assert!(m.is_open());
        m.close();
        assert_eq!((end(&r), end(&r)), (Some(None), None));
        assert!(gone(&m));

        let (m, r) = shown(items());
        key(&m, 39);
        assert_eq!(end(&r), Some(Some(NEXT)));
        let (n, q) = shown(items());
        key(&n, 37);
        assert_eq!(end(&q), Some(Some(PREVIOUS)));
        assert!(gone(&m) && gone(&n));

        let (m, r) = shown(items());
        if let Some(s) = &m.sheet { s.send(Msg::Elsewhere); }
        assert_eq!(end(&r), Some(None));
    }

    /// Not one picture can be made, not even of one pixel: the menu tells its end and goes all the same.
    #[test]
    fn it_goes_also_when_it_cannot_be_drawn() {
        for all in [true, false] {
            let (tell, told) = mpsc::channel();
            let (open, style) = (Arc::new(AtomicBool::new(true)), Style { dark: true, solid: true, accent: Colour::hex(0x306ee2), behind: None });
            let (t, on) = (Tell::new(Box::new(move |v| { let _ = tell.send(v); })), open.clone());
            let sheet = crate::window::start(LOOK, true, move |s: &Sheet<Msg>| { crate::canvas::SHORT.set((u32::MAX, all)); let f = Shown::new(s, (100, 100), Anchor::Dock, items(), style, Bar::default(), t, on, true); s.show(true); f }).unwrap();
            let m = Menu { sheet: Some(sheet), open };
            std::thread::sleep(Duration::from_millis(400));
            assert!(m.is_open());
            let from = Instant::now();
            for k in [40, 13] { key(&m, k); }
            assert_eq!(end(&told), Some(Some(1)));
            assert!(gone(&m) && from.elapsed().as_millis() < 500, "{:?}", from.elapsed());
        }
    }

    #[test]
    fn other_lines_come_into_an_open_menu() {
        let (m, r) = shown(items());
        key(&m, 40);
        m.set(vec![Item::new("New", 7), Item::new("Open", 1)]);
        key(&m, 38);
        key(&m, 13);
        assert_eq!(end(&r), Some(Some(7)), "the marked line stayed marked, and the one above it is new");
        assert!(gone(&m));
    }

    #[test]
    fn a_button_that_is_held_chooses_by_letting_go() {
        let (m, r) = shown(items());
        let s = m.sheet.clone().unwrap();
        // A short click only opened it.
        s.send(Msg::Let(110, 110));
        assert_eq!(end(&r), None);
        let k = s.scale();
        s.send(Msg::Over(100, 90));
        s.send(Msg::Over(100 + (40. * k) as i32, 100 + (17. * k) as i32));
        s.send(Msg::Let(100 + (40. * k) as i32, 100 + (17. * k) as i32));
        assert_eq!(end(&r), Some(Some(1)));
        assert!(gone(&m));
    }
}
