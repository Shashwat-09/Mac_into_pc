//! A real client of UI Automation, as a screen reader is one: reads what a window says. For the tests of the kit and of the parts (`#[path]`).
//! It asks from the thread of the test; the windows answer on theirs.
#![allow(dead_code)]
use windows::core::Interface;
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};

/// What a reader finds. `kind`: "button", "list item". `at`: left, top, width, height on the screen.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Found {
    pub name: String, pub kind: &'static str, pub at: [i32; 4], pub on: Option<bool>, pub chosen: Option<bool>, pub open: Option<bool>, pub off: bool, pub value: String, pub level: Option<f64>,
    pub help: String, pub keys: String, pub here: bool, pub press: bool, pub place: (i32, i32), pub kids: Vec<Found>,
}
impl Found {
    /// All of them in the order of reading, this one first, each with how deep it lies.
    pub fn all(&self) -> Vec<(usize, &Found)> { fn go<'a>(f: &'a Found, d: usize, out: &mut Vec<(usize, &'a Found)>) { out.push((d, f)); for k in &f.kids { go(k, d + 1, out); } } let mut out = vec![]; go(self, 0, &mut out); out }
    pub fn find(&self, name: &str) -> Option<&Found> { self.all().into_iter().map(|f| f.1).find(|f| f.name == name) }
    /// One line: what a reader would say of it.
    pub fn say(&self) -> String {
        let mut s = format!("{}: {}", self.kind, self.name);
        for (b, yes, no) in [(self.on, "on", "off"), (self.chosen, "selected", "not selected"), (self.open, "expanded", "collapsed")] { if let Some(b) = b { s += if b { " [" } else { " (" }; s += if b { yes } else { no }; s += if b { "]" } else { ")" }; } }
        if self.off { s += " {disabled}"; }
        if !self.value.is_empty() { s += &format!(" = {}", self.value); }
        if !self.keys.is_empty() { s += &format!(" <{}>", self.keys); }
        if !self.help.is_empty() { s += &format!(" // {}", self.help); }
        s
    }
    pub fn tree(&self) -> String { self.all().iter().map(|(d, f)| format!("{}{}\n", "  ".repeat(*d), f.say())).collect() }
}

pub struct Reader { pub a: IUIAutomation }
impl Reader {
    /// In real pixels of the screen: else Windows gives a program that knows nothing of scales smaller numbers.
    pub fn new() -> Reader { unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); let _ = CoInitializeEx(None, COINIT_MULTITHREADED); Reader { a: CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).expect("UI Automation") } } }
    pub fn window(&self, hwnd: isize) -> IUIAutomationElement { unsafe { self.a.ElementFromHandle(HWND(hwnd as _)).expect("the window says nothing") } }
    pub fn read(&self, hwnd: isize) -> Found { self.found(&self.window(hwnd)) }
    pub fn kids(&self, e: &IUIAutomationElement) -> Vec<IUIAutomationElement> { unsafe {
        let Ok(w) = self.a.RawViewWalker() else { return vec![] };
        let (mut out, mut at) = (vec![], w.GetFirstChildElement(e).ok());
        while let Some(k) = at { at = w.GetNextSiblingElement(&k).ok(); out.push(k); }
        out
    } }
    pub fn found(&self, e: &IUIAutomationElement) -> Found { unsafe {
        let r = e.CurrentBoundingRectangle().unwrap_or_default();
        let kind = match e.CurrentControlType().unwrap_or_default().0 {
            50000 => "button", 50002 => "check box", 50004 => "edit", 50006 => "image", 50007 => "list item", 50008 => "list", 50009 => "menu", 50011 => "menu item", 50015 => "slider", 50020 => "text", 50021 => "tool bar", 50026 => "group", 50033 => "pane", 50038 => "separator", _ => "?",
        };
        let num = |p| e.GetCurrentPropertyValue(p).ok().and_then(|v| i32::try_from(&v).ok()).unwrap_or(0);
        Found {
            name: e.CurrentName().unwrap_or_default().to_string(), kind, at: [r.left, r.top, r.right - r.left, r.bottom - r.top],
            on: self.pattern::<IUIAutomationTogglePattern>(e, UIA_TogglePatternId).and_then(|p| p.CurrentToggleState().ok()).map(|s| s == ToggleState_On),
            chosen: self.pattern::<IUIAutomationSelectionItemPattern>(e, UIA_SelectionItemPatternId).and_then(|p| p.CurrentIsSelected().ok()).map(|b| b.as_bool()),
            open: self.pattern::<IUIAutomationExpandCollapsePattern>(e, UIA_ExpandCollapsePatternId).and_then(|p| p.CurrentExpandCollapseState().ok()).map(|s| s == ExpandCollapseState_Expanded),
            off: !e.CurrentIsEnabled().is_ok_and(|b| b.as_bool()),
            value: self.pattern::<IUIAutomationValuePattern>(e, UIA_ValuePatternId).and_then(|p| p.CurrentValue().ok()).map(|v| v.to_string()).unwrap_or_default(),
            level: self.pattern::<IUIAutomationRangeValuePattern>(e, UIA_RangeValuePatternId).and_then(|p| p.CurrentValue().ok()),
            help: e.CurrentHelpText().unwrap_or_default().to_string(), keys: e.CurrentAcceleratorKey().unwrap_or_default().to_string(), here: e.CurrentHasKeyboardFocus().is_ok_and(|b| b.as_bool()),
            press: self.pattern::<IUIAutomationInvokePattern>(e, UIA_InvokePatternId).is_some(), place: (num(UIA_PositionInSetPropertyId), num(UIA_SizeOfSetPropertyId)),
            kids: self.kids(e).iter().map(|k| self.found(k)).collect(),
        }
    } }
    pub fn pattern<T: Interface>(&self, e: &IUIAutomationElement, id: UIA_PATTERN_ID) -> Option<T> { unsafe { e.GetCurrentPattern(id).ok()?.cast().ok() } }
    /// The first one with this name.
    pub fn element(&self, hwnd: isize, name: &str) -> Option<IUIAutomationElement> { self.below(&self.window(hwnd), name) }
    fn below(&self, e: &IUIAutomationElement, name: &str) -> Option<IUIAutomationElement> {
        for k in self.kids(e) {
            if unsafe { k.CurrentName() }.is_ok_and(|n| n == *name) { return Some(k); }
            if let Some(f) = self.below(&k, name) { return Some(f); }
        }
        None
    }
    /// Presses it the way that fits: as a button, a switch, or what opens.
    pub fn press(&self, hwnd: isize, name: &str) { unsafe {
        let e = self.element(hwnd, name).unwrap_or_else(|| panic!("no {name:?} in\n{}", self.read(hwnd).tree()));
        if let Some(p) = self.pattern::<IUIAutomationInvokePattern>(&e, UIA_InvokePatternId) { return p.Invoke().unwrap(); }
        if let Some(p) = self.pattern::<IUIAutomationTogglePattern>(&e, UIA_TogglePatternId) { return p.Toggle().unwrap(); }
        if let Some(p) = self.pattern::<IUIAutomationExpandCollapsePattern>(&e, UIA_ExpandCollapsePatternId) { return if p.CurrentExpandCollapseState() == Ok(ExpandCollapseState_Expanded) { p.Collapse() } else { p.Expand() }.unwrap(); }
        panic!("{name:?} cannot be pressed");
    } }
    /// What is at this place of the screen. Asked of the window itself, since one that is on no screen is not found by its place.
    pub fn at(&self, hwnd: isize, x: i32, y: i32) -> String {
        let f = self.read(hwnd);
        let has = |f: &&Found| f.kind != "separator" && x >= f.at[0] && y >= f.at[1] && x < f.at[0] + f.at[2] && y < f.at[1] + f.at[3];
        f.all().into_iter().map(|f| f.1).filter(has).min_by_key(|f| f.at[2] * f.at[3]).map(|f| f.name.clone()).unwrap_or_default()
    }
    pub fn at_point(&self, x: i32, y: i32) -> Option<IUIAutomationElement> { unsafe { self.a.ElementFromPoint(POINT { x, y }).ok() } }
}
/// UIAutomationCore.dll is in this program.
pub fn loaded() -> bool { unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(windows::core::w!("uiautomationcore.dll")).is_ok() } }
