//! What a drawn window says to a screen reader: the names of what is on it, and that one can press them. For UI Automation, the way of Windows for that.
//!
//! Nothing of this exists until somebody asks the window (WM_GETOBJECT): no library is loaded, no name is made. The questions come on threads of Windows,
//! the face lives on its own; so the window makes a list of all names, and a new one only when something has happened since.
#![allow(non_upper_case_globals)] // the names of Windows, in patterns
use crate::window::fault;
use crate::R;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use windows::core::{implement, s, w, Error, IUnknown, Interface, Result, BOOL, BSTR, GUID, HRESULT, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::SAFEARRAY;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32};
use windows::Win32::System::Ole::{SafeArrayCreateVector, SafeArrayPutElement};
use windows::Win32::System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::Win32::System::Variant::{VARIANT, VT_I4, VT_UNKNOWN};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SendMessageTimeoutW, SystemParametersInfoW, SMTO_ABORTIFHUNG, SPI_GETSCREENREADER, WM_APP};

// ---------- what a face says ----------
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// A piece of the window without a kind of its own.
    #[default] Pane,
    Group, Text, Image,
    /// Can be pressed; with `on` it is a switch.
    Button,
    /// A box with a check mark.
    Check,
    /// A list, and what stands in it; with `chosen` one can choose there.
    List, Item,
    Slider, Menu, Line, Bar,
    /// Between two groups.
    Rule,
    Field,
}
/// What can be asked of an element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// As a click. For an `Item` that can be chosen: it is opened, as with a double click.
    Press,
    /// Its menu, as with the right button.
    Menu,
    /// Chosen, as with a click.
    Choose,
    /// A slider goes there, 0 to 1.
    Set(f32),
}
/// One thing on a window. Make it with `Name::new`: more may be added here.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Name {
    /// The same thing has the same number as long as it is there (`number_of`). 0 is the window itself: with it a face says what the window is.
    pub id: u64,
    /// Css px of the window.
    pub r: R,
    pub text: String,
    pub role: Role,
    /// The number of the element it belongs to; 0: to the window.
    pub inside: u64,
    pub on: Option<bool>,
    pub chosen: Option<bool>,
    /// It has a menu or a sheet of its own, and that is open or not.
    pub open: Option<bool>,
    pub off: bool,
    /// Of a slider, 0 to 1.
    pub at: Option<f32>,
    /// What it says for itself: "40%".
    pub value: String,
    pub help: String,
    /// The keys that do the same, "Ctrl+C".
    pub keys: String,
    /// The one that the keys are on.
    pub here: bool,
    /// Some(false): a button that cannot be pressed; Some(true): something else that can.
    pub press: Option<bool>,
}
impl Name {
    pub fn new(id: u64, role: Role, r: R, text: impl Into<String>) -> Name { Name { id, role, r, text: text.into(), ..Default::default() } }
    /// What the window itself is.
    pub fn window(role: Role, text: impl Into<String>) -> Name { Name::new(0, role, R::default(), text) }
    pub fn inside(self, id: u64) -> Name { Name { inside: id, ..self } }
    pub fn on(self, on: bool) -> Name { Name { on: Some(on), ..self } }
    pub fn chosen(self, on: bool) -> Name { Name { chosen: Some(on), ..self } }
    pub fn open(self, on: bool) -> Name { Name { open: Some(on), ..self } }
    pub fn off(self, off: bool) -> Name { Name { off, ..self } }
    pub fn at(self, k: f32, value: impl Into<String>) -> Name { Name { at: Some(k), value: value.into(), ..self } }
    pub fn value(self, value: impl Into<String>) -> Name { Name { value: value.into(), ..self } }
    /// Only when it says more than the name.
    pub fn help(self, t: impl Into<String>) -> Name { let t = t.into(); if t == self.text { self } else { Name { help: t, ..self } } }
    pub fn keys(self, keys: impl Into<String>) -> Name { Name { keys: keys.into(), ..self } }
    pub fn here(self, here: bool) -> Name { Name { here, ..self } }
    pub fn press(self, can: bool) -> Name { Name { press: Some(can), ..self } }
    fn pressed(&self) -> bool { self.press.unwrap_or(matches!(self.role, Role::Button | Role::Line | Role::Item)) && self.on.is_none() && self.open.is_none() }
}
/// A number for a thing out of what makes it itself: its path, its name.
pub fn number_of(what: impl Hash) -> u64 { let mut h = DefaultHasher::new(); what.hash(&mut h); h.finish() | 1 << 63 }

// ---------- what the window and the providers share ----------
/// Only for the kit: the window makes the list of its names.
pub(crate) const WM_NAMES: u32 = WM_APP + 79;
/// Something was asked of an element.
pub(crate) const WM_ACT: u32 = WM_APP + 80;

/// Where an element is on the screen, and to what it belongs.
struct Seen { n: Name, at: UiaRect, over: usize, under: Vec<usize>, place: (i32, i32) }
/// The first one is the window.
pub(crate) struct Tree { all: Vec<Seen>, shown: bool }
impl Tree {
    /// `to`: from css px of the window to the screen.
    pub fn new(names: Vec<Name>, title: &str, window: UiaRect, shown: bool, to: impl Fn(R) -> UiaRect) -> Tree {
        let mut names = names;
        let me = names.iter().position(|n| n.id == 0).map(|i| names.remove(i)).unwrap_or_default();
        let me = Name { text: if me.text.is_empty() { title.into() } else { me.text }, ..me };
        let mut all = vec![Seen { n: me, at: window, over: 0, under: vec![], place: (0, 0) }];
        for n in names {
            // Twice the same number, or one that is not there: it is not lost, it belongs to the window.
            if all.iter().any(|a| a.n.id == n.id) { continue; }
            let over = all.iter().position(|a| a.n.id == n.inside).unwrap_or(0);
            let at = to(n.r);
            let i = all.len();
            all[over].under.push(i);
            all.push(Seen { n, at, over, under: vec![], place: (0, 0) });
        }
        // The how-manieth of how many.
        for i in 0..all.len() {
            let set: Vec<usize> = all[i].under.iter().copied().filter(|c| matches!(all[*c].n.role, Role::Item | Role::Line)).collect();
            for (k, c) in set.iter().enumerate() { all[*c].place = (k as i32 + 1, set.len() as i32); }
        }
        Tree { all, shown }
    }
    fn find(&self, id: u64) -> Option<usize> { self.all.iter().position(|a| a.n.id == id) }
    /// The smallest one there; of two that are alike the later one.
    fn hit(&self, x: f64, y: f64) -> u64 {
        let size = |a: &UiaRect| a.width * a.height;
        self.all.iter().skip(1).filter(|a| a.n.role != Role::Rule && x >= a.at.left && y >= a.at.top && x < a.at.left + a.at.width && y < a.at.top + a.at.height)
            .fold(None, |b: Option<&Seen>, a| if b.is_none_or(|b| size(&a.at) <= size(&b.at)) { Some(a) } else { b }).map_or(0, |a| a.n.id)
    }
}

pub(crate) struct Ear {
    hwnd: isize, gone: AtomicBool,
    /// One higher whenever the face was busy: what was made before counts no more.
    turn: AtomicU32,
    tree: Mutex<Option<(u32, Arc<Tree>)>>, todo: Mutex<Vec<(u64, Act)>>, root: Mutex<Option<IRawElementProviderSimple>>,
}
// The provider in it is one of ours and may be used from any thread.
unsafe impl Send for Ear {}
unsafe impl Sync for Ear {}
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }
fn no(code: u32) -> Error { Error::from_hresult(HRESULT(code as i32)) }

impl Ear {
    pub fn new(hwnd: isize) -> Arc<Ear> { Arc::new(Ear { hwnd, gone: AtomicBool::new(false), turn: AtomicU32::new(1), tree: Mutex::new(None), todo: Mutex::default(), root: Mutex::new(None) }) }
    /// Something happened: the names may be others.
    pub fn stir(&self) { self.turn.fetch_add(1, SeqCst); }
    pub fn turn(&self) -> u32 { self.turn.load(SeqCst) }
    /// Nothing has happened after all.
    pub fn calm(&self, turn: u32) { self.turn.store(turn, SeqCst); }
    pub fn keep(&self, turn: u32, t: Tree) { *lock(&self.tree) = Some((turn, Arc::new(t))); }
    /// Somebody has asked before.
    pub fn asked(&self) -> bool { lock(&self.root).is_some() }
    /// The element that the keys are on, as the last list has it.
    pub fn here(&self) -> Option<u64> { lock(&self.tree).as_ref()?.1.all.iter().find(|a| a.n.here).map(|a| a.n.id) }
    pub fn todo(&self) -> Vec<(u64, Act)> { std::mem::take(&mut *lock(&self.todo)) }
    /// The names as they are now. Asks the window, but not longer than a second and a half: one that hangs must not hang the reader.
    fn tree(&self) -> Result<Arc<Tree>> {
        if self.gone.load(SeqCst) { return Err(no(UIA_E_ELEMENTNOTAVAILABLE)); }
        let now = self.turn();
        if let Some((turn, t)) = &*lock(&self.tree) { if *turn == now { return Ok(t.clone()); } }
        unsafe { SendMessageTimeoutW(HWND(self.hwnd as _), WM_NAMES, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, 1500, None); }
        if self.gone.load(SeqCst) { return Err(no(UIA_E_ELEMENTNOTAVAILABLE)); }
        lock(&self.tree).as_ref().map(|t| t.1.clone()).ok_or_else(|| no(UIA_E_ELEMENTNOTAVAILABLE))
    }
    fn act(&self, id: u64, a: Act) -> Result<()> {
        let t = self.tree()?;
        let n = &t.all[t.find(id).ok_or_else(|| no(UIA_E_ELEMENTNOTAVAILABLE))?].n;
        if n.off { return Err(no(UIA_E_ELEMENTNOTENABLED)); }
        lock(&self.todo).push((id, a));
        unsafe { PostMessageW(Some(HWND(self.hwnd as _)), WM_ACT, WPARAM(0), LPARAM(0)) }
    }
    /// The answer to WM_GETOBJECT when it is ours to give.
    pub fn answer(self: &Arc<Self>, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        if l.0 as i32 != UiaRootObjectId { return None; }
        let me = self.root();
        Some(unsafe { (library()?.answer)(HWND(self.hwnd as _), w, l, me.as_raw()) })
    }
    fn root(self: &Arc<Self>) -> IRawElementProviderSimple { lock(&self.root).get_or_insert_with(|| IRawElementProviderSimple2::from(Root(One { ear: self.clone(), id: 0 })).into()).clone() }
    /// The window goes: whoever still holds something of it gets an error from now on.
    pub fn end(&self) {
        if self.gone.swap(true, SeqCst) { return; }
        let me = lock(&self.root).take();
        *lock(&self.tree) = None;
        let Some(me) = me else { return }; // nobody ever asked
        let Some(l) = library() else { return };
        // Not `UiaDisconnectProvider`: it waits for questions that are on their way, and those wait for this thread.
        unsafe { (l.answer)(HWND(self.hwnd as _), WPARAM(0), LPARAM(0), std::ptr::null_mut()); }
        drop(me);
    }
    /// Tells those who listen. Only when a reader is there; the names have to be fresh.
    pub fn tell(self: &Arc<Self>, e: Event) {
        if !reader() { return; }
        #[cfg(test)]
        lock(&tests::TOLD).push((self.hwnd, e));
        let Some(l) = library() else { return };
        let (who, what) = match e { Event::Opened => (self.root(), UIA_MenuOpenedEventId), Event::Closed => (self.root(), UIA_MenuClosedEventId), Event::Here(id) => (node(self, id), UIA_AutomationFocusChangedEventId) };
        let _ = unsafe { (l.raise)(who.as_raw(), what.0) };
    }
}
/// A menu has no focus of Windows: so it says itself that it came, on which line the keys are, and that it goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Event { Opened, Closed, Here(u64) }

/// A screen reader is running. Narrator does not set the sign that the others set, but holds this mutex.
pub fn reader() -> bool {
    #[cfg(test)]
    if tests::PLAYED.load(SeqCst) { return true; }
    let mut on = BOOL(0);
    let _ = unsafe { SystemParametersInfoW(SPI_GETSCREENREADER, 0, Some((&raw mut on).cast()), Default::default()) };
    on.as_bool() || unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, w!("NarratorRunning")).map(|h| { let _ = CloseHandle(h); }) }.is_ok()
}

/// UIAutomationCore.dll, with the first question.
struct Library {
    answer: unsafe extern "system" fn(HWND, WPARAM, LPARAM, *mut core::ffi::c_void) -> LRESULT,
    host: unsafe extern "system" fn(HWND, *mut *mut core::ffi::c_void) -> HRESULT,
    raise: unsafe extern "system" fn(*mut core::ffi::c_void, i32) -> HRESULT,
}
fn library() -> Option<&'static Library> {
    static L: OnceLock<Option<Library>> = OnceLock::new();
    L.get_or_init(|| unsafe {
        let dll = LoadLibraryExW(w!("uiautomationcore.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).map_err(|e| fault(&format!("nobody can read our windows aloud: {e}"))).ok()?;
        let find = |name: PCSTR| GetProcAddress(dll, name);
        type F = unsafe extern "system" fn() -> isize;
        Some(Library {
            answer: std::mem::transmute::<F, unsafe extern "system" fn(HWND, WPARAM, LPARAM, *mut core::ffi::c_void) -> LRESULT>(find(s!("UiaReturnRawElementProvider"))?),
            host: std::mem::transmute::<F, unsafe extern "system" fn(HWND, *mut *mut core::ffi::c_void) -> HRESULT>(find(s!("UiaHostProviderFromHwnd"))?),
            raise: std::mem::transmute::<F, unsafe extern "system" fn(*mut core::ffi::c_void, i32) -> HRESULT>(find(s!("UiaRaiseAutomationEvent"))?),
        })
    }).as_ref()
}

// ---------- the providers ----------
/// One element, told by its number. It keeps nothing of it: every question looks at the list as it is then.
#[derive(Clone)]
struct One { ear: Arc<Ear>, id: u64 }
#[implement(IRawElementProviderSimple2, IRawElementProviderFragment, IRawElementProviderFragmentRoot, ISelectionProvider)]
struct Root(One);
#[implement(IRawElementProviderSimple2, IRawElementProviderFragment, IInvokeProvider, IToggleProvider, IExpandCollapseProvider, IRangeValueProvider, IValueProvider, ISelectionItemProvider, ISelectionProvider)]
struct Node(One);
fn node(ear: &Arc<Ear>, id: u64) -> IRawElementProviderSimple { if id == 0 { ear.root() } else { IRawElementProviderSimple2::from(Node(One { ear: ear.clone(), id })).into() } }

fn numbers(v: &[i32]) -> Result<*mut SAFEARRAY> { unsafe {
    let a = SafeArrayCreateVector(VT_I4, 0, v.len() as u32);
    for (i, n) in v.iter().enumerate() { SafeArrayPutElement(a, &(i as i32), (n as *const i32).cast())?; }
    Ok(a)
} }
fn kind(r: Role) -> UIA_CONTROLTYPE_ID {
    match r {
        Role::Pane => UIA_PaneControlTypeId, Role::Group => UIA_GroupControlTypeId, Role::Text => UIA_TextControlTypeId, Role::Image => UIA_ImageControlTypeId, Role::Button => UIA_ButtonControlTypeId,
        Role::Check => UIA_CheckBoxControlTypeId, Role::List => UIA_ListControlTypeId, Role::Item => UIA_ListItemControlTypeId, Role::Slider => UIA_SliderControlTypeId, Role::Menu => UIA_MenuControlTypeId,
        Role::Line => UIA_MenuItemControlTypeId, Role::Bar => UIA_ToolBarControlTypeId, Role::Rule => UIA_SeparatorControlTypeId, Role::Field => UIA_EditControlTypeId,
    }
}
impl One {
    fn look<T>(&self, f: impl FnOnce(&Tree, usize, &Seen) -> T) -> Result<T> {
        let t = self.ear.tree()?;
        let i = t.find(self.id).ok_or_else(|| no(UIA_E_ELEMENTNOTAVAILABLE))?;
        Ok(f(&t, i, &t.all[i]))
    }
    fn act(&self, a: Act) -> Result<()> { self.ear.act(self.id, a) }
    fn other(&self, id: Option<u64>) -> Result<IRawElementProviderFragment> { node(&self.ear, id.ok_or_else(Error::empty)?).cast() }
    fn go(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> {
        let to = self.look(|t, i, s| {
            let id = |i: Option<&usize>| i.map(|i| t.all[*i].n.id);
            let all = &t.all[s.over].under;
            let at = all.iter().position(|a| *a == i);
            match d {
                NavigateDirection_FirstChild => id(s.under.first()),
                NavigateDirection_LastChild => id(s.under.last()),
                _ if i == 0 => None,
                NavigateDirection_Parent => id(Some(&s.over)),
                NavigateDirection_NextSibling => id(at.and_then(|a| all.get(a + 1))),
                NavigateDirection_PreviousSibling => id(at.and_then(|a| a.checked_sub(1)).and_then(|a| all.get(a))),
                _ => None,
            }
        })?;
        self.other(to)
    }
    fn says(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> {
        self.look(|t, i, s| {
            let (n, text) = (&s.n, |s: &str| if s.is_empty() { VARIANT::default() } else { VARIANT::from(BSTR::from(s)) });
            match p {
                UIA_NamePropertyId => VARIANT::from(BSTR::from(n.text.as_str())),
                UIA_ControlTypePropertyId => VARIANT::from(kind(n.role).0),
                UIA_HelpTextPropertyId => text(&n.help),
                UIA_AcceleratorKeyPropertyId => text(&n.keys),
                UIA_IsEnabledPropertyId => VARIANT::from(!n.off),
                UIA_IsControlElementPropertyId => VARIANT::from(true),
                UIA_IsContentElementPropertyId => VARIANT::from(n.role != Role::Rule),
                UIA_IsKeyboardFocusablePropertyId | UIA_HasKeyboardFocusPropertyId => VARIANT::from(n.here),
                UIA_IsOffscreenPropertyId => VARIANT::from(!t.shown || (i > 0 && (s.at.width <= 0. || s.at.height <= 0.))),
                UIA_PositionInSetPropertyId if s.place.0 > 0 => VARIANT::from(s.place.0),
                UIA_SizeOfSetPropertyId if s.place.0 > 0 => VARIANT::from(s.place.1),
                UIA_FrameworkIdPropertyId => text("vt-draw"),
                _ => VARIANT::default(),
            }
        })
    }
    /// Whether this kind of asking fits to it.
    fn can(&self, p: UIA_PATTERN_ID) -> Result<bool> {
        self.look(|t, _, s| {
            let n = &s.n;
            match p {
                UIA_InvokePatternId => n.pressed(),
                UIA_TogglePatternId => n.on.is_some(),
                UIA_ExpandCollapsePatternId => n.open.is_some(),
                UIA_RangeValuePatternId => n.at.is_some(),
                UIA_ValuePatternId => !n.value.is_empty() || n.role == Role::Field,
                UIA_SelectionItemPatternId => n.chosen.is_some(),
                UIA_SelectionPatternId => s.under.iter().any(|c| t.all[*c].n.chosen.is_some()),
                _ => false,
            }
        })
    }
    fn picked(&self) -> Result<*mut SAFEARRAY> {
        let ids = self.look(|t, _, s| s.under.iter().map(|c| &t.all[*c].n).filter(|n| n.chosen == Some(true)).map(|n| n.id).collect::<Vec<_>>())?;
        unsafe {
            let a = SafeArrayCreateVector(VT_UNKNOWN, 0, ids.len() as u32);
            for (i, id) in ids.into_iter().enumerate() { let p: IUnknown = node(&self.ear, id).cast()?; SafeArrayPutElement(a, &(i as i32), p.as_raw())?; }
            Ok(a)
        }
    }
}

macro_rules! element { ($t:ident) => {
    #[allow(non_snake_case)]
    impl IRawElementProviderSimple_Impl for $t {
        fn ProviderOptions(&self) -> Result<ProviderOptions> { Ok(ProviderOptions_ServerSideProvider) }
        fn GetPatternProvider(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> { if self.0.can(p)? { self.0.pattern(p) } else { Err(Error::empty()) } }
        fn GetPropertyValue(&self, p: UIA_PROPERTY_ID) -> Result<VARIANT> { self.0.says(p) }
        fn HostRawElementProvider(&self) -> Result<IRawElementProviderSimple> {
            if self.0.id != 0 { return Err(Error::empty()); }
            let mut out = std::ptr::null_mut();
            unsafe { (library().ok_or_else(Error::empty)?.host)(HWND(self.0.ear.hwnd as _), &mut out).ok()?; Ok(IRawElementProviderSimple::from_raw(out)) }
        }
    }
    #[allow(non_snake_case)]
    impl IRawElementProviderSimple2_Impl for $t { fn ShowContextMenu(&self) -> Result<()> { self.0.act(Act::Menu) } }
    #[allow(non_snake_case)]
    impl IRawElementProviderFragment_Impl for $t {
        fn Navigate(&self, d: NavigateDirection) -> Result<IRawElementProviderFragment> { self.0.go(d) }
        fn GetRuntimeId(&self) -> Result<*mut SAFEARRAY> { if self.0.id == 0 { Err(Error::empty()) } else { numbers(&[UiaAppendRuntimeId as i32, (self.0.id >> 32) as i32, self.0.id as i32]) } }
        fn BoundingRectangle(&self) -> Result<UiaRect> { self.0.look(|_, _, s| s.at) }
        fn GetEmbeddedFragmentRoots(&self) -> Result<*mut SAFEARRAY> { Err(Error::empty()) }
        /// Our windows do not take the keys for this.
        fn SetFocus(&self) -> Result<()> { self.0.look(|_, _, _| ()) }
        fn FragmentRoot(&self) -> Result<IRawElementProviderFragmentRoot> { self.0.look(|_, _, _| ())?; self.0.ear.root().cast() }
    }
    #[allow(non_snake_case)]
    impl ISelectionProvider_Impl for $t {
        fn GetSelection(&self) -> Result<*mut SAFEARRAY> { self.0.picked() }
        fn CanSelectMultiple(&self) -> Result<BOOL> { self.0.look(|_, _, s| (s.n.role == Role::List).into()) }
        fn IsSelectionRequired(&self) -> Result<BOOL> { Ok(false.into()) }
    }
} }
element!(Root_Impl);
element!(Node_Impl);
impl One {
    /// A provider for this kind of asking. All of them are the element itself.
    fn pattern(&self, p: UIA_PATTERN_ID) -> Result<IUnknown> {
        let me = node(&self.ear, self.id);
        let as_ = |i: &GUID| -> Result<IUnknown> { let mut out = std::ptr::null_mut(); unsafe { me.query(i, &mut out).ok()?; Ok(IUnknown::from_raw(out)) } };
        as_(match p {
            UIA_InvokePatternId => &IInvokeProvider::IID, UIA_TogglePatternId => &IToggleProvider::IID, UIA_ExpandCollapsePatternId => &IExpandCollapseProvider::IID, UIA_RangeValuePatternId => &IRangeValueProvider::IID,
            UIA_ValuePatternId => &IValueProvider::IID, UIA_SelectionItemPatternId => &ISelectionItemProvider::IID, UIA_SelectionPatternId => &ISelectionProvider::IID, _ => return Err(Error::empty()),
        })
    }
}
#[allow(non_snake_case)]
impl IRawElementProviderFragmentRoot_Impl for Root_Impl {
    fn ElementProviderFromPoint(&self, x: f64, y: f64) -> Result<IRawElementProviderFragment> { let id = self.0.look(|t, _, _| t.hit(x, y))?; self.0.other(Some(id)) }
    fn GetFocus(&self) -> Result<IRawElementProviderFragment> { let id = self.0.look(|t, _, _| t.all.iter().find(|a| a.n.here).map(|a| a.n.id))?; self.0.other(id) }
}
#[allow(non_snake_case)]
impl IInvokeProvider_Impl for Node_Impl { fn Invoke(&self) -> Result<()> { self.0.act(Act::Press) } }
#[allow(non_snake_case)]
impl IToggleProvider_Impl for Node_Impl {
    fn Toggle(&self) -> Result<()> { self.0.act(Act::Press) }
    fn ToggleState(&self) -> Result<ToggleState> { self.0.look(|_, _, s| if s.n.on == Some(true) { ToggleState_On } else { ToggleState_Off }) }
}
#[allow(non_snake_case)]
impl IExpandCollapseProvider_Impl for Node_Impl {
    fn Expand(&self) -> Result<()> { if self.0.look(|_, _, s| s.n.open)? == Some(true) { Ok(()) } else { self.0.act(Act::Press) } }
    fn Collapse(&self) -> Result<()> { if self.0.look(|_, _, s| s.n.open)? == Some(true) { self.0.act(Act::Press) } else { Ok(()) } }
    fn ExpandCollapseState(&self) -> Result<ExpandCollapseState> { self.0.look(|_, _, s| if s.n.open == Some(true) { ExpandCollapseState_Expanded } else { ExpandCollapseState_Collapsed }) }
}
/// Of a slider: percent.
#[allow(non_snake_case)]
impl IRangeValueProvider_Impl for Node_Impl {
    fn SetValue(&self, v: f64) -> Result<()> { self.0.act(Act::Set((v / 100.).clamp(0., 1.) as f32)) }
    fn Value(&self) -> Result<f64> { self.0.look(|_, _, s| (f64::from(s.n.at.unwrap_or(0.)) * 1000.).round() / 10.) }
    fn IsReadOnly(&self) -> Result<BOOL> { self.0.look(|_, _, s| (s.n.off || s.n.press == Some(false)).into()) }
    fn Maximum(&self) -> Result<f64> { Ok(100.) }
    fn Minimum(&self) -> Result<f64> { Ok(0.) }
    fn LargeChange(&self) -> Result<f64> { Ok(10.) }
    fn SmallChange(&self) -> Result<f64> { Ok(2.) }
}
#[allow(non_snake_case)]
impl IValueProvider_Impl for Node_Impl {
    fn SetValue(&self, _: &PCWSTR) -> Result<()> { Err(no(UIA_E_INVALIDOPERATION)) }
    fn Value(&self) -> Result<BSTR> { self.0.look(|_, _, s| BSTR::from(s.n.value.as_str())) }
    fn IsReadOnly(&self) -> Result<BOOL> { Ok(true.into()) }
}
#[allow(non_snake_case)]
impl ISelectionItemProvider_Impl for Node_Impl {
    fn Select(&self) -> Result<()> { self.0.act(Act::Choose) }
    fn AddToSelection(&self) -> Result<()> { Err(no(UIA_E_INVALIDOPERATION)) }
    fn RemoveFromSelection(&self) -> Result<()> { Err(no(UIA_E_INVALIDOPERATION)) }
    fn IsSelected(&self) -> Result<BOOL> { self.0.look(|_, _, s| (s.n.chosen == Some(true)).into()) }
    fn SelectionContainer(&self) -> Result<IRawElementProviderSimple> { let id = self.0.look(|t, _, s| t.all[s.over].n.id)?; Ok(node(&self.0.ear, id)) }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    /// As if a screen reader were running: for the events of menus.
    pub static PLAYED: AtomicBool = AtomicBool::new(false);
    /// What was told, and by which window.
    pub static TOLD: Mutex<Vec<(isize, Event)>> = Mutex::new(vec![]);
}
