//! What a screen reader finds on a window of the kit, asked by a real client of UI Automation. In a program of its own: the first test is about what
//! happens before anybody asks.
mod reader;
use reader::{loaded, Found, Reader};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Duration;
use vt_draw::{number_of, open_unseen, Act, Canvas, Colour, Face, Input, Look2, Name, Role, Sheet, R};

#[derive(Debug, PartialEq, Clone)]
enum Did { Names, In(Input), Act(u64, Act) }
struct Desk { tell: Sender<Did>, on: bool, level: f32, more: bool, bad: bool }
impl Face for Desk {
    type Msg = u32;
    fn paint(&mut self, c: &mut Canvas, _: f64) -> bool { c.fill(c.part(), 0., Colour::WHITE); false }
    fn input(&mut self, i: Input, s: &Sheet<u32>) {
        let _ = self.tell.send(Did::In(i));
        if let Input::Up { x, y, button: 0 } = i { if R::new(10., 40., 80., 20.).has(x, y) { self.on = !self.on; s.redraw(); } }
    }
    fn told(&mut self, m: u32, _: &Sheet<u32>) { match m { 1 => self.more = true, 2 => self.bad = true, _ => self.bad = false } }
    fn names(&self) -> Vec<Name> {
        let _ = self.tell.send(Did::Names);
        assert!(!self.bad, "wanted by the test");
        let list = number_of("files");
        let mut all = vec![
            Name::window(Role::Bar, "Dock"),
            Name::new(1, Role::Button, R::new(10., 10., 80., 20.), "Finder, running").help("Finder"),
            Name::new(2, Role::Button, R::new(10., 40., 80., 20.), "Keep Awake").on(self.on),
            Name::new(3, Role::Slider, R::new(100., 10., 100., 20.), "Volume").at(self.level, format!("{}%", (self.level * 100.).round())),
            Name::new(4, Role::Button, R::new(100., 40., 80., 20.), "Eject").off(true),
            Name::new(5, Role::Button, R::new(200., 40., 80., 20.), "File").open(false),
            Name::new(list, Role::List, R::new(0., 70., 300., 100.), "Files"),
            Name::new(7, Role::Item, R::new(0., 70., 300., 20.), "Plan.pdf, PDF").chosen(true).inside(list),
            Name::new(8, Role::Item, R::new(0., 90., 300., 20.), "Notes.txt, Text").chosen(false).inside(list),
            Name::new(9, Role::Image, R::new(200., 10., 60., 20.), "Laptop, 64 percent, charging"),
            Name::new(9, Role::Image, R::default(), "twice the same number"),
        ];
        if self.more { all.push(Name::new(10, Role::Text, R::new(0., 180., 300., 16.), "Something new")); }
        all
    }
    fn act(&mut self, id: u64, a: Act, _: &Sheet<u32>) -> bool {
        let Act::Set(k) = a else { return false };
        self.level = k;
        let _ = self.tell.send(Did::Act(id, a));
        true
    }
}
const LOOK: Look2 = Look2 { title: "Test", topmost: false, through: false, focusable: false, class: "VtDrawNames" };
fn desk() -> (Sheet<u32>, Receiver<Did>) {
    let (tell, told) = channel();
    let s = open_unseen(LOOK, move |_| Desk { tell, on: false, level: 0.4, more: false, bad: false }).unwrap();
    s.place(300, 200, 450, 300);
    s.show(true);
    std::thread::sleep(Duration::from_millis(150));
    (s, told)
}
fn wait() { std::thread::sleep(Duration::from_millis(150)); }

#[test]
fn one_after_the_other() { // the order counts: nothing may be loaded before the first question
    // One that waits for ever would stop all tests.
    std::thread::spawn(|| { std::thread::sleep(Duration::from_secs(85)); eprintln!("a reader and a window wait for each other"); std::process::exit(3) });
    nothing_before_somebody_asks();
    everything_is_found();
    what_is_asked_is_done();
    a_fault_and_the_end();
    for _ in 0..5 { many_ask_at_once(); }
}

fn nothing_before_somebody_asks() {
    assert!(!loaded(), "before anything");
    let (s, r) = desk();
    assert!(!loaded(), "with the window");
    for _ in 0..20 { s.redraw(); std::thread::sleep(Duration::from_millis(5)); }
    s.send(1);
    wait();
    assert!(!loaded(), "the library is there although nobody asked");
    assert_eq!(r.try_iter().filter(|d| *d == Did::Names).count(), 0);
    s.close();
    wait();
    assert!(!loaded());
}

fn everything_is_found() {
    let (s, r) = desk();
    let (a, k) = (Reader::new(), s.scale());
    let f = a.read(s.hwnd());
    assert_eq!(f.tree(), "tool bar: Dock
  button: Finder, running // Finder
  button: Keep Awake (off)
  slider: Volume = 40%
  button: Eject {disabled}
  button: File (collapsed)
  list: Files
    list item: Plan.pdf, PDF [selected]
    list item: Notes.txt, Text (not selected)
  image: Laptop, 64 percent, charging
", "{}", f.tree());
    let of = |n: &str| f.find(n).unwrap();
    assert_eq!((of("Volume").level, of("Notes.txt, Text").place), (Some(40.), (2, 2)));
    assert_eq!((of("Finder, running").press, of("Keep Awake").press, of("Eject").press, of("Laptop, 64 percent, charging").press), (true, false, true, false));
    // Pixels of the screen.
    let px = |v: f32| (v * k).round() as i32;
    let near = |a: [i32; 4], b: [i32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1);
    assert!(near(of("Volume").at, [300 + px(100.), 200 + px(10.), px(100.), px(20.)]), "{:?}", of("Volume").at);
    assert_eq!(f.at, [300, 200, 450, 300]);
    assert_eq!(a.at(s.hwnd(), 300 + px(20.), 200 + px(95.)), "Notes.txt, Text");
    assert_eq!(a.at(s.hwnd(), 300 + px(20.), 200 + px(150.)), "Files");
    // One list for all questions, as long as nothing happens; then a new one.
    let asked = |r: &Receiver<Did>| r.try_iter().filter(|d| *d == Did::Names).count();
    assert!(asked(&r) <= 2);
    let _: Found = a.read(s.hwnd());
    assert_eq!(asked(&r), 0);
    s.send(1);
    wait();
    assert!(a.read(s.hwnd()).find("Something new").is_some());
    assert_eq!(asked(&r), 1);
    // The way back: from an item to its list, and to the window.
    let e = a.element(s.hwnd(), "Notes.txt, Text").unwrap();
    let w = unsafe { a.a.RawViewWalker().unwrap() };
    let up = unsafe { w.GetParentElement(&e).unwrap() };
    let before = unsafe { w.GetPreviousSiblingElement(&e).unwrap() };
    let top = unsafe { w.GetParentElement(&up).unwrap() };
    assert_eq!([&up, &before, &top].map(|e| unsafe { e.CurrentName().unwrap().to_string() }), ["Files", "Plan.pdf, PDF", "Dock"]);
    assert!(unsafe { a.a.CompareElements(&top, &a.window(s.hwnd())).unwrap().as_bool() });
    s.close();
}

fn what_is_asked_is_done() {
    use windows::Win32::UI::Accessibility::*;
    let (s, r) = desk();
    let a = Reader::new();
    let clicks = |r: &Receiver<Did>| { wait(); r.try_iter().filter(|d| !matches!(d, Did::Names)).collect::<Vec<_>>() };
    // A press is a click in the middle, and the mouse leaves again, for it never was there.
    a.press(s.hwnd(), "Finder, running");
    let (x, y) = (50., 20.);
    assert_eq!(clicks(&r), [Did::In(Input::Move { x, y }), Did::In(Input::Down { x, y, button: 0, double: false, ctrl: false, shift: false }), Did::In(Input::Up { x, y, button: 0 }), Did::In(Input::Leave)]);
    a.press(s.hwnd(), "Keep Awake");
    clicks(&r);
    assert_eq!(a.read(s.hwnd()).find("Keep Awake").unwrap().on, Some(true));
    unsafe {
        // Choosing is one click, opening two.
        let e = a.element(s.hwnd(), "Notes.txt, Text").unwrap();
        a.pattern::<IUIAutomationSelectionItemPattern>(&e, UIA_SelectionItemPatternId).unwrap().Select().unwrap();
        assert_eq!(clicks(&r).iter().filter(|d| matches!(d, Did::In(Input::Down { double: false, .. }))).count(), 1);
        a.press(s.hwnd(), "Notes.txt, Text");
        assert_eq!(clicks(&r).iter().filter(|d| matches!(d, Did::In(Input::Down { .. }))).count(), 2);
        // The menu of it.
        windows::core::Interface::cast::<IUIAutomationElement3>(&e).unwrap().ShowContextMenu().unwrap();
        assert!(clicks(&r).iter().any(|d| matches!(d, Did::In(Input::Up { button: 2, .. }))));
        // A slider goes where it is told, the way the face wants it.
        let e = a.element(s.hwnd(), "Volume").unwrap();
        a.pattern::<IUIAutomationRangeValuePattern>(&e, UIA_RangeValuePatternId).unwrap().SetValue(75.).unwrap();
        assert_eq!(clicks(&r), [Did::Act(3, Act::Set(0.75))]);
        assert_eq!(a.read(s.hwnd()).find("Volume").unwrap().value, "75%");
        // What is grey refuses.
        let e = a.element(s.hwnd(), "Eject").unwrap();
        assert!(a.pattern::<IUIAutomationInvokePattern>(&e, UIA_InvokePatternId).unwrap().Invoke().is_err());
        assert_eq!(clicks(&r), []);
    }
    s.close();
}

fn a_fault_and_the_end() {
    use windows::Win32::UI::Accessibility::*;
    let (s, r) = desk();
    let a = Reader::new();
    s.send(2);
    wait();
    let f = a.read(s.hwnd());
    assert_eq!((f.name.as_str(), f.kids.len()), ("Test", 0), "a fault in `names`: the window has its title and nothing else");
    s.send(3);
    wait();
    let (e, w) = (a.element(s.hwnd(), "Finder, running").unwrap(), a.window(s.hwnd()));
    let p = a.pattern::<IUIAutomationInvokePattern>(&e, UIA_InvokePatternId).unwrap();
    drop(r);
    s.close();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(s.hwnd(), 0);
    // Whoever kept something of it gets an error, and nobody falls over.
    unsafe {
        assert!(e.CurrentName().is_err() || e.CurrentName().unwrap().is_empty());
        assert!(p.Invoke().is_err());
        assert!(a.a.RawViewWalker().unwrap().GetFirstChildElement(&w).is_err());
        let _ = (w.CurrentName(), e.CurrentBoundingRectangle(), w.CurrentBoundingRectangle());
    }
}

/// Several readers while the window draws, moves and at last goes. As long as each of them has read all of it twice, however busy the PC is.
fn many_ask_at_once() {
    use std::sync::{atomic::{AtomicUsize, Ordering::SeqCst}, Arc};
    let (s, _r) = desk();
    let h = s.hwnd();
    let read: Vec<Arc<AtomicUsize>> = (0..4).map(|_| Arc::default()).collect();
    let all: Vec<_> = read.iter().cloned().map(|n| std::thread::spawn(move || {
        let a = Reader::new();
        // Until the window is gone; the last ones find it going.
        while let Ok(w) = unsafe { a.a.ElementFromHandle(windows::Win32::Foundation::HWND(h as _)) } { if a.found(&w).kids.is_empty() { break; } n.fetch_add(1, SeqCst); }
    })).collect();
    let mut i = 0;
    while read.iter().any(|n| n.load(SeqCst) < 2) { i += 1; s.send(1); s.redraw(); s.place(300 + i % 60, 200, 450 + i % 3, 300); std::thread::sleep(Duration::from_millis(8)); }
    s.close();
    for t in all { t.join().unwrap(); }
    assert!(i > 1);
}
