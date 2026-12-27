//! Windows' own windows for Open, Save and choosing a folder, when another program shows one: hears of them, reads them, hides them, and gives
//! them the answer that somebody chose elsewhere. The program gets it as if its window had been used. Nothing here writes, moves or deletes
//! a file, and no question of Windows ("Do you want to replace it?") is ever answered here.
//! A hidden one wears the veil of folders.rs: `folders::restore` lifts it in another process as well.
use crate::{folders, frames, pump, sys};
use serde::Serialize;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use windows::core::{w, BOOL, GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegCloseKey, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_CURRENT_USER, KEY_READ, RRF_RT_REG_DWORD};
use windows::Win32::UI::Accessibility::*;
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, IsWindowEnabled, SetFocus};
use windows::Win32::UI::Shell::{
    FOLDERID_ComputerFolder, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos, IShellItem, SHCreateItemFromParsingName,
    SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN, SIGDN_DESKTOPABSOLUTEEDITING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY,
};
use windows::Win32::UI::WindowsAndMessaging::*;

/// Every window of this kind has a child of this class, and no other window of the class "#32770" has. The old ones ("Browse For Folder", those
/// with a part of the program inside) do not, and stay as they are.
const INSIDE: &str = "DUIViewWndClassName";
const DIALOG: &str = "#32770";
/// A program that does not answer in this time hangs.
const ANSWER: u32 = 700;
/// The numbers of the controls that Windows puts there. Name and types; in Save they stand in windows without a number.
const NAME_OPEN: i32 = 1148;
const NAME_SAVE: i32 = 1001;
const NAME_FOLDER: i32 = 1152;
const TYPES_OPEN: i32 = 1136;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind { Open, Save, Folder }

/// What the program asks for.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Asked {
    pub kind: Kind,
    pub title: String,
    /// The program's own word on the button, without "&".
    pub button: String,
    /// As the program names them, often with their endings: "Pictures (*.png;*.jpg)".
    pub types: Vec<String>,
    /// The chosen one.
    pub at: usize,
    /// As the window shows it. Windows may hide its ending, see `hides`.
    pub name: String,
    /// This PC does not show the endings of names: "report" may be report.csv, and nobody but the window itself knows it. So a name that the
    /// person leaves as it is must never be written back, see `keep`.
    pub hides: bool,
    /// A path, `mac_into_pc:computer`, or nothing when Windows says only a name that we do not know.
    pub folder: Option<String>,
    /// There are controls that we do not know: an Encoding list, a check box.
    pub more: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Not {
    /// Its program still builds it.
    Yet,
    /// It is of a kind we do not know, or it is gone.
    Ours,
    /// Its program runs as administrator.
    Allowed,
    /// Its program hangs.
    Answering,
}

// ---------------------------------------------------------------- questions to a window of another program

fn ask(h: HWND, msg: u32, wp: usize, lp: isize) -> Option<usize> {
    let mut answer = 0usize;
    let sent = unsafe { SendMessageTimeoutW(h, msg, WPARAM(wp), LPARAM(lp), SMTO_ABORTIFHUNG | SMTO_BLOCK, ANSWER, Some(&mut answer)) };
    (sent.0 != 0).then_some(answer)
}
fn text(h: HWND) -> Option<String> {
    let mut long = vec![0u16; ask(h, WM_GETTEXTLENGTH, 0, 0)?.min(32_000) + 2];
    let n = ask(h, WM_GETTEXT, long.len(), long.as_mut_ptr() as isize)?;
    Some(sys::from_wide(&long[..n.min(long.len())]))
}
/// The rows of a list and the chosen one.
fn rows(list: HWND) -> Option<(Vec<String>, usize)> {
    let n = ask(list, CB_GETCOUNT, 0, 0)? as i32;
    let row = |i: usize| {
        let long = ask(list, CB_GETLBTEXTLEN, i, 0)? as i32;
        if !(0..32_000).contains(&long) { return None; }
        let mut buf = vec![0u16; long as usize + 2];
        ask(list, CB_GETLBTEXT, i, buf.as_mut_ptr() as isize)?;
        Some(sys::from_wide(&buf))
    };
    let all = (0..n.clamp(0, 400) as usize).map(row).collect::<Option<Vec<_>>>()?;
    let at = ask(list, CB_GETCURSEL, 0, 0)? as i32;
    Some((all, at.max(0) as usize))
}

struct Part { h: HWND, class: String, id: i32, parent: HWND, up: String, shown: bool }
fn parts(dialog: HWND) -> Vec<Part> {
    unsafe extern "system" fn each(h: HWND, all: LPARAM) -> BOOL {
        let all = &mut *(all.0 as *mut Vec<Part>);
        let parent = GetAncestor(h, GA_PARENT);
        let shown = GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_VISIBLE.0 != 0;
        all.push(Part { h, class: sys::class_name(h), id: GetDlgCtrlID(h), parent, up: sys::class_name(parent), shown });
        BOOL(1)
    }
    let mut all = Vec::new();
    let _ = unsafe { EnumChildWindows(Some(dialog), Some(each), LPARAM((&raw mut all) as isize)) };
    all
}

/// The controls that matter. All of them are asked by their number and place, never by a word: Windows speaks many languages.
struct Controls { kind: Kind, name: HWND, types: Option<HWND>, ok: HWND, address: HWND, more: Vec<HWND> }
fn controls(dialog: HWND) -> Option<Controls> {
    let all = parts(dialog);
    all.iter().find(|p| p.class == INSIDE)?;
    let edit = |id: i32| all.iter().find(|p| p.class == "Edit" && p.id == id);
    let floats = |p: &Part| p.up == "FloatNotifySink";
    let of = |list: &Part| all.iter().any(|p| p.class == "Edit" && p.parent == list.h);
    let (kind, name, types) = if let Some(e) = edit(NAME_OPEN) {
        (Kind::Open, e.h, all.iter().find(|p| p.class == "ComboBox" && p.id == TYPES_OPEN && p.shown).map(|p| p.h))
    } else if let Some(e) = edit(NAME_FOLDER) {
        (Kind::Folder, e.h, None)
    } else {
        let e = edit(NAME_SAVE).filter(|e| all.iter().any(|p| p.h == e.parent && floats(p)))?;
        (Kind::Save, e.h, all.iter().find(|p| p.class == "ComboBox" && floats(p) && p.shown && !of(p)).map(|p| p.h))
    };
    let ok = all.iter().find(|p| p.class == "Button" && p.id == IDOK.0 && p.parent == dialog)?.h;
    all.iter().find(|p| p.class == "Button" && p.id == IDCANCEL.0 && p.parent == dialog)?;
    let address = address(&all)?;
    // What the program has added stands beside our buttons. Windows' own ones there are known; a word without a control says something too.
    let windows_own = |p: &Part| match p.class.as_str() {
        INSIDE | "WorkerW" | "ScrollBar" | "ToolbarWindow32" | "ComboBoxEx32" | "ListBox" => p.class != "ListBox" || p.id == 1120,
        "Button" => p.id == IDOK.0 || p.id == IDCANCEL.0,
        "ComboBox" => p.id == TYPES_OPEN,
        "Edit" => p.id == NAME_FOLDER,
        "Static" => matches!(p.id, 1089..=1095),
        _ => false,
    };
    let more = all.iter().filter(|p| p.shown && if p.parent == dialog { !windows_own(p) } else { floats(p) && Some(p.h) != types && !of(p) }).map(|p| p.h).collect();
    Some(Controls { kind, name, types, ok, address, more })
}

fn address(all: &[Part]) -> Option<HWND> { all.iter().find(|p| p.class == "ToolbarWindow32" && p.id == 1001 && p.up == "Breadcrumb Parent").map(|p| p.h) }
/// What Windows keeps as the title of any window, without a message to its program.
fn quiet_text(h: HWND) -> String { let mut b = [0u16; 600]; let n = unsafe { InternalGetWindowText(h, &mut b) }; sys::from_wide(&b[..n.max(0) as usize]) }
/// "Address: " alone stands there until the window has its folder.
fn goes_somewhere(said: &str) -> bool { said.split_once(':').map_or(said, |(_, p)| p).trim() != "" }

/// "Address: C:\Users\Sam" as a path. The word before it is in the language of Windows.
fn place(said: &str, known: impl Fn(&str) -> Option<String>) -> Option<String> {
    let is_path = |s: &str| matches!(s.as_bytes(), [d, b':', b'\\', ..] if d.is_ascii_alphabetic()) || s.starts_with("\\\\");
    let shown = said.split_once(": ").map_or(said, |(_, p)| p).trim();
    if is_path(shown) { return Some(shown.into()); }
    let last = shown.rsplit('\\').next().unwrap_or_default();
    if last.is_empty() { None } else { known(last) }
}
fn item(path: &str) -> Option<IShellItem> { unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.ok() }
fn words(item: &IShellItem, how: SIGDN) -> Option<String> { unsafe { item.GetDisplayName(how) }.ok().map(sys::take_pwstr) }
/// What the address says when a window shows this folder: its path, but for a few a name, like that of the home folder or of OneDrive. No two
/// folders have the same: one that is only called like those is shown with its path.
fn address_of(folder: &str) -> Option<String> { words(&item(folder)?, SIGDN_DESKTOPABSOLUTEEDITING) }
/// The folder behind such a name. None also when two would fit.
fn known(name: &str) -> Option<String> {
    let same = |n: Option<String>| n.is_some_and(|n| n.eq_ignore_ascii_case(name));
    if let [.., b'(', d, b':', b')'] = name.as_bytes() { if d.is_ascii_alphabetic() { return Some(format!("{}:\\", char::from(*d))); } } // "OS (C:)"
    let of = |id: &GUID| -> Option<IShellItem> { unsafe { SHGetKnownFolderItem(id, KF_FLAG_DEFAULT, None) }.ok() };
    if of(&FOLDERID_ComputerFolder).is_some_and(|i| same(words(&i, SIGDN_NORMALDISPLAY))) { return Some("mac_into_pc:computer".into()); }
    let ours = [FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures, FOLDERID_Music, FOLDERID_Videos, FOLDERID_Profile];
    let clouds = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().filter_map(|v| std::env::var(v).ok()).filter(|p| !p.is_empty()).chain(roots());
    let mut all: Vec<String> = ours.iter().filter_map(of).chain(clouds.filter_map(|p| item(&p)))
        .filter(|i| same(words(i, SIGDN_NORMALDISPLAY)) || same(words(i, SIGDN_DESKTOPABSOLUTEEDITING)))
        .filter_map(|i| words(&i, SIGDN_FILESYSPATH)).collect();
    all.sort_by_key(|p| p.to_lowercase());
    all.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    if all.len() == 1 { all.pop() } else { None }
}
/// Clouds that Windows shows beside "This PC", as names that it can read.
fn roots() -> Vec<String> {
    let mut key = HKEY::default();
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Desktop\\NameSpace"), None, KEY_READ, &mut key) }.is_err() { return Vec::new(); }
    let mut all = Vec::new();
    for n in 0..64 {
        let (mut name, mut long) = ([0u16; 128], 128u32);
        if unsafe { RegEnumKeyExW(key, n, Some(PWSTR(name.as_mut_ptr())), &mut long, None, None, None, None) }.is_err() { break; }
        let name = sys::from_wide(&name);
        if name.starts_with('{') { all.push(format!("::{name}")); }
    }
    let _ = unsafe { RegCloseKey(key) };
    all
}

/// The switch "File name extensions" of Windows.
pub fn endings_hidden() -> bool {
    let (mut v, mut n) = (1u32, 4u32);
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), w!("HideFileExt"), RRF_RT_REG_DWORD, None, Some((&raw mut v).cast()), Some(&mut n)) };
    read.is_err() || v != 0 // without a word of the person Windows hides them
}

/// Windows writes "&Open" and "Save &As", and "&&" for a real one.
fn plain(button: &str) -> String { button.replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&").trim().to_string() }

/// All that the window asks for. Quick: a few messages to its program, each with a limit.
pub fn read(hwnd: i64) -> Result<Asked, Not> {
    let h = sys::hwnd(hwnd);
    if !sys::is_window(h) || sys::class_name(h) != DIALOG { return Err(Not::Ours); }
    let (pid, _) = sys::window_ids(h);
    if pid == 0 || sys::is_ours(pid) { return Err(Not::Ours); }
    if frames::above_us(pid) { return Err(Not::Allowed); }
    let answers = |x: Option<String>| x.ok_or(Not::Answering);
    let Some(c) = controls(h) else { return Err(Not::Yet) };
    let said = answers(text(c.address))?;
    if said.trim().is_empty() { return Err(Not::Yet); } // it has not gone to its folder yet
    let (types, at) = match c.types { Some(t) => rows(t).ok_or(Not::Answering)?, None => (Vec::new(), 0) };
    let more = c.more.iter().any(|&m| sys::class_name(m) != "Static" || text(m).is_some_and(|t| !t.trim().is_empty()));
    let _com = sys::Com::enter(COINIT_MULTITHREADED);
    let button = plain(&answers(text(c.ok))?);
    // In Save the name and the types are made only when the window comes up. Before that nobody knows whether it has types.
    if button.is_empty() || (c.kind == Kind::Save && !is_up(hwnd)) { return Err(Not::Yet); }
    Ok(Asked { kind: c.kind, title: answers(text(h))?, button, at: at.min(types.len().saturating_sub(1)), types, name: answers(text(c.name))?, hides: endings_hidden(), folder: place(&said, known), more })
}

/// Reads it as soon as that is possible: often before it is on the screen. Not for longer than `limit`.
pub fn read_soon(hwnd: i64, limit: Duration) -> Result<Asked, Not> {
    let until = Instant::now() + limit;
    loop {
        match read(hwnd) {
            Err(Not::Yet) if Instant::now() < until => std::thread::sleep(Duration::from_millis(3)), // its program answers when it has time: that is most of the wait
            other => return other,
        }
    }
}

/// Whether several may be chosen: only the list in the window says so, to those who read a screen aloud. None: it did not. Slow, and the
/// program may hang meanwhile: only where somebody can wait.
pub fn several(hwnd: i64) -> Option<bool> {
    let h = sys::hwnd(hwnd);
    let list = parts(h).into_iter().find(|p| p.class == "DirectUIHWND" && p.up == "SHELLDLL_DefView")?.h;
    let _com = sys::Com::enter(COINIT_MULTITHREADED);
    unsafe {
        let ui: IUIAutomation2 = CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = (ui.SetConnectionTimeout(1000), ui.SetTransactionTimeout(1000));
        let top = ui.ElementFromHandle(list).ok()?;
        let lists = ui.CreatePropertyCondition(UIA_IsSelectionPatternAvailablePropertyId, &windows::Win32::System::Variant::VARIANT::from(true)).ok()?;
        let found = top.FindFirst(TreeScope_Subtree, &lists).ok()?;
        let choice: IUIAutomationSelectionPattern = found.GetCurrentPatternAs(UIA_SelectionPatternId).ok()?;
        Some(choice.CurrentCanSelectMultiple().ok()?.as_bool())
    }
}

/// It is on the screen, whether somebody can see it or not. One without a window over it can be minimised by itself, as "Show Desktop" does.
pub fn is_up(hwnd: i64) -> bool { let h = sys::hwnd(hwnd); sys::is_window(h) && unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() } }
pub fn is_there(hwnd: i64) -> bool { let h = sys::hwnd(hwnd); sys::is_window(h) && sys::class_name(h) == DIALOG }
/// A question of Windows or of the program lies over it and waits: that switches it off. When we have done that ourselves, the question is looked for.
pub fn is_asking(hwnd: i64) -> bool { is_there(hwnd) && if barred(sys::hwnd(hwnd)) { question(hwnd, 0).is_some() } else { !unsafe { IsWindowEnabled(sys::hwnd(hwnd)) }.as_bool() } }
/// That question: `hint` when it is still there, or else whatever lies over the window and can be used. Windows does not tell it when it is asked
/// for the last popup of a window that has an owner itself: that is remembered with the owner.
pub fn question(hwnd: i64, hint: i64) -> Option<i64> {
    let over = |h: HWND| {
        let mut up = h;
        (0..10).any(|_| match unsafe { GetWindow(up, GW_OWNER) } { Ok(o) if !o.is_invalid() => { up = o; sys::raw(o) == hwnd } _ => false })
    };
    let usable = |h: HWND| sys::is_window(h) && unsafe { IsWindowVisible(h).as_bool() && IsWindowEnabled(h).as_bool() } && over(h);
    if hint != 0 && usable(sys::hwnd(hint)) { return Some(hint); }
    let all: Vec<HWND> = crate::windows_list::top_level().into_iter().filter(|h| usable(*h)).collect();
    all.iter().find(|h| sys::class_name(**h) == DIALOG).or_else(|| all.iter().find(|h| unsafe { GetWindowLongPtrW(**h, GWL_STYLE) } as u32 & WS_CAPTION.0 == WS_CAPTION.0)).map(|h| sys::raw(*h))
}
/// The window of the program that it belongs to; 0 when there is none.
pub fn owner(hwnd: i64) -> i64 {
    let mut h = sys::hwnd(hwnd);
    for _ in 0..20 { match unsafe { GetWindow(h, GW_OWNER) } { Ok(o) if !o.is_invalid() => h = o, _ => break } }
    if sys::raw(h) == hwnd || !unsafe { IsWindowVisible(h) }.as_bool() { 0 } else { sys::raw(unsafe { GetAncestor(h, GA_ROOT) }) }
}
/// The file of the program that asks, "" when Windows does not say.
pub fn program(hwnd: i64) -> String { let own = owner(hwnd); crate::windows_list::exe_of(sys::window_ids(sys::hwnd(if own == 0 { hwnd } else { own })).0) }
/// Where a window stands, in physical pixels. None while it is minimized.
pub fn stands(hwnd: i64) -> Option<crate::Rect> {
    let _px = sys::PhysicalPixels::enter();
    let (h, mut r) = (sys::hwnd(hwnd), RECT::default());
    if unsafe { IsIconic(h) }.as_bool() { return None; }
    unsafe { GetWindowRect(h, &mut r) }.ok()?;
    Some(crate::Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top })
}

// ---------------------------------------------------------------- out of sight, and back

/// So long a window may be out of sight before it was read.
const EARLY: Duration = Duration::from_millis(640); // whoever lifts it looks every 20 ms, and a busy PC adds some more

/// A window that is ours to hide, or hidden, for as long as this lives. Whatever happens to its owner, the window is seen again; and when the
/// whole process ends, the helper sees to that (`folders::restore`).
#[must_use]
pub struct Held(i64, Arc<Bar>);
impl Drop for Held { fn drop(&mut self) { self.1.off(); folders::lift(self.0); } }
impl Held {
    /// The window can be used again: somebody else has the keys now.
    pub fn free(&self) { self.1.off(); }
    /// The panel is there, but another program is in front. The window is on again, so that a click on its program brings it up, which is told as
    /// `News::Front`; and nothing in it keeps the focus until `free`, so that no Enter presses there unseen.
    pub fn loosen(&self) { self.1.loose(); }
    /// It has just come up: the keys go nowhere at once, and not only when somebody looks next.
    pub fn hush(&self) { let h = sys::hwnd(self.0); if matches!(*lock(&self.1.state), BarState::Loose) && has_focus(h) { take_focus(h); } }
    /// Out of sight in the last moment before it comes up, or as soon as it is up: for `EARLY` at most, then it is seen again whatever we do. When
    /// that is, its address tells, some 30 ms before; Windows itself is asked for it and not the program, which is busy. False: it did not come up.
    pub fn hide_early(&self, limit: Duration) -> bool {
        let (h, until, mut bar) = (sys::hwnd(self.0), Instant::now() + limit, None);
        while is_there(self.0) && Instant::now() < until {
            bar = bar.or_else(|| address(&parts(h)));
            if is_up(self.0) || bar.is_some_and(|b| goes_somewhere(&quiet_text(b))) { return folders::dim_for(self.0, EARLY); }
            std::thread::sleep(Duration::from_millis(2));
        }
        false
    }
    /// Out of sight until this is dropped, for a window that was read. The mouse goes through it, and its program does not notice. False: it is
    /// seen as before, and stays so.
    pub fn hide(&self) -> bool { folders::keep(self.0) && folders::dim(self.0) || folders::prepare(self.0) && folders::dim(self.0) }
}
/// Makes ready what needs the program of the window, so that `hide` is quick; that may be while it is still being made. Nothing changes for the
/// eye. None for the windows of a program that runs as administrator or hangs, and for our own.
pub fn hold(hwnd: i64) -> Option<Held> {
    let h = sys::hwnd(hwnd);
    let (pid, _) = sys::window_ids(h);
    if pid == 0 || sys::is_ours(pid) || frames::above_us(pid) || unsafe { IsHungAppWindow(h) }.as_bool() { return None; }
    if !folders::prepare(hwnd) { return None; }
    let bar = Arc::new(Bar { dialog: hwnd, state: Mutex::new(BarState::Wanted) });
    bar.on();
    Some(Held(hwnd, bar))
}

/// While nobody sees a window yet, Enter would press "Save" in it, with whatever was typed there. So the window is switched off until our panel has the
/// keys, and what has the focus in it loses it: then keys go nowhere. Not only its default button: Windows switches that on again with the first
/// letter, and the field for the name takes Enter by itself. The window remembers it: what we leave behind `folders::restore` finds.
struct Bar { dialog: i64, state: Mutex<BarState> }
enum BarState { Wanted, On, Loose, Off }
const BARRED: PCWSTR = w!("MacIntoPcBarred");
fn barred(h: HWND) -> bool { !unsafe { GetPropW(h, BARRED) }.is_invalid() }
impl Bar {
    /// Waits for the program, so on a thread of its own. Whoever comes second, this or `off`, switches the window on again.
    fn on(self: &Arc<Self>) {
        let me = self.clone();
        let _ = std::thread::Builder::new().name("mac_into_pc bar".into()).spawn(move || {
            let h = sys::hwnd(me.dialog);
            // One that the program itself has switched off is its own.
            if !unsafe { IsWindowEnabled(h) }.as_bool() || !matches!(*lock(&me.state), BarState::Wanted) || unsafe { SetPropW(h, BARRED, Some(HANDLE(std::ptr::without_provenance_mut(1)))) }.is_err() { return; }
            let _ = unsafe { EnableWindow(h, false) };
            {
                let mut state = lock(&me.state);
                if matches!(*state, BarState::Off) { drop(state); return unbar(h); }
                *state = BarState::On;
            }
            // Its program puts the focus into a field when it comes up, although it is off.
            let began = Instant::now();
            while matches!(*lock(&me.state), BarState::On | BarState::Loose) && is_there(me.dialog) {
                if has_focus(h) { take_focus(h); }
                std::thread::sleep(Duration::from_millis(if began.elapsed() < Duration::from_secs(2) { 4 } else { 50 }));
            }
        });
    }
    /// It can be used, but nothing in it keeps the focus: a click on the program brings up a window only when that is on.
    fn loose(&self) {
        let mut state = lock(&self.state);
        if !matches!(*state, BarState::On) { return; }
        *state = BarState::Loose;
        drop(state);
        self.release();
    }
    fn off(&self) {
        let was = std::mem::replace(&mut *lock(&self.state), BarState::Off);
        if matches!(was, BarState::On) { self.release(); }
    }
    fn release(&self) {
        let raw = self.dialog;
        let _ = std::thread::Builder::new().name("mac_into_pc bar".into()).spawn(move || {
            // Under an open question it has to stay off, and that does not switch on again what was off before it.
            while is_there(raw) && question(raw, 0).is_some() { std::thread::sleep(Duration::from_millis(50)); }
            unbar(sys::hwnd(raw));
        });
    }
}
/// Something in it has the keys, or the window itself: Enter would press its default button then as well.
fn has_focus(dialog: HWND) -> bool {
    let mut g = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe { GetGUIThreadInfo(sys::window_ids(dialog).1, &mut g) }.is_ok() && !g.hwndFocus.is_invalid() && (g.hwndFocus == dialog || unsafe { IsChild(dialog, g.hwndFocus) }.as_bool())
}
/// Only one of its own threads can take the focus away from a window: for that moment this thread counts as one. Never with a program that hangs.
fn take_focus(dialog: HWND) {
    if unsafe { IsHungAppWindow(dialog) }.as_bool() { return; }
    let (me, them) = (unsafe { GetCurrentThreadId() }, sys::window_ids(dialog).1);
    unsafe {
        if !AttachThreadInput(me, them, true).as_bool() { return; }
        let _ = SetFocus(None);
        let _ = AttachThreadInput(me, them, false);
    }
}
fn unbar(dialog: HWND) {
    if !barred(dialog) { return; }
    let _ = unsafe { RemovePropW(dialog, BARRED) };
    let _ = unsafe { EnableWindow(dialog, true) };
}
/// From `folders::uncover`, also in another process: a window that was left behind is seen again, and can be used.
pub(crate) fn unbar_left(dialog: HWND) { if barred(dialog) { unbar(dialog); to_field(sys::raw(dialog)); } }
/// Waits until a window that we give back is switched on again, half a second at most: before that it cannot come to the front.
pub fn wait_free(hwnd: i64) {
    let until = Instant::now() + Duration::from_millis(500);
    while barred(sys::hwnd(hwnd)) && question(hwnd, 0).is_none() && Instant::now() < until { std::thread::sleep(Duration::from_millis(3)); }
}
/// Gives the keys to the field for the name, for somebody who goes on in the window: it may never have had them. The name stays as it is.
pub fn to_field(hwnd: i64) {
    if let Some(c) = controls(sys::hwnd(hwnd)) { let _ = unsafe { PostMessageW(Some(sys::hwnd(hwnd)), WM_NEXTDLGCTL, WPARAM(c.name.0 as usize), LPARAM(1)) }; }
}

// ---------------------------------------------------------------- the answer

const REFUSED: &str = "The program does not answer. Use the Windows window.";

const EM_SETSEL: u32 = 0x00B1;
const EM_REPLACESEL: u32 = 0x00C2;
const EM_SETLIMITTEXT: u32 = 0x00C5;
/// Writes into a field as a person would: with WM_SETTEXT the Save window goes on with the name it had.
fn write(field: HWND, what: &str) -> Result<(), String> {
    let text_w = sys::wide(what);
    ask(field, EM_SETLIMITTEXT, 32_000, 0).ok_or(REFUSED)?; // it takes 260 letters by itself: too few for a long path, or for several
    ask(field, EM_SETSEL, 0, -1).ok_or(REFUSED)?;
    ask(field, EM_REPLACESEL, 1, text_w.as_ptr() as isize).ok_or(REFUSED)?;
    match text(field) { Some(t) if t == what => Ok(()), Some(_) => Err("The program does not take this name.".into()), None => Err(REFUSED.into()) }
}

/// Paths as one of these windows wants them. `exact`: this file and no other. Without that Windows may add an ending, as when somebody types there.
fn line(paths: &[String], exact: bool) -> Result<String, String> {
    if paths.is_empty() { return Err("Nothing is chosen.".into()); }
    if paths.iter().any(|p| p.contains('"') || p.chars().any(char::is_control)) { return Err("A name cannot contain a quotation mark.".into()); }
    Ok(match paths { [one] if !exact => one.clone(), all => all.iter().map(|p| format!("\"{p}\"")).collect::<Vec<_>>().join(" ") })
}

/// Another type. In Save Windows may give the name another ending; what the window shows then comes back. `name`: what the person wrote; None: it is
/// still the one of the window.
pub fn retype(hwnd: i64, at: usize, name: Option<&str>) -> Result<String, String> {
    if let Some(name) = name { write(controls(sys::hwnd(hwnd)).ok_or(REFUSED)?.name, name)?; }
    choose_type(hwnd, at)?;
    self::name(hwnd).ok_or_else(|| REFUSED.into())
}
fn choose_type(hwnd: i64, at: usize) -> Result<(), String> {
    let c = controls(sys::hwnd(hwnd)).ok_or(REFUSED)?;
    let Some(list) = c.types else { return Ok(()) };
    if ask(list, CB_GETCURSEL, 0, 0).ok_or(REFUSED)? == at { return Ok(()); }
    if ask(list, CB_SETCURSEL, at, 0).ok_or(REFUSED)? as i32 != at as i32 { return Err("The program does not have this type.".into()); }
    let (up, id) = unsafe { (GetAncestor(list, GA_PARENT), GetDlgCtrlID(list) as usize & 0xffff) };
    for told in [CBN_SELENDOK, CBN_SELCHANGE] { ask(up, WM_COMMAND, (told as usize) << 16 | id, sys::raw(list) as isize).ok_or(REFUSED)?; }
    Ok(())
}

pub fn name(hwnd: i64) -> Option<String> { text(controls(sys::hwnd(hwnd))?.name) }

/// Presses a button of the window. Waits for nothing: a question may come.
fn press(h: HWND, id: i32, button: HWND) -> Result<(), String> {
    unsafe { PostMessageW(Some(h), WM_COMMAND, WPARAM(id as usize), LPARAM(sys::raw(button) as isize)) }.map_err(|_| REFUSED.into())
}

/// Does the window show this folder now? `called`: what the address says for it.
fn shows(c: &Controls, folder: &str, called: Option<&str>) -> bool {
    let flat = |p: &str| p.trim_end_matches('\\').to_lowercase();
    let Some(said) = text(c.address) else { return false };
    let shown = said.split_once(": ").map_or(said.as_str(), |(_, p)| p).trim();
    called.is_some_and(|n| flat(n) == flat(shown)) || flat(shown) == flat(folder)
}
#[derive(PartialEq)]
enum Walk { There, Gone, Not }
/// Takes the window itself to a folder, as if its path had been typed there. The name in the field may be another one then. One that chooses folders
/// may take the press for the answer, when nothing in it has the focus: then it is gone, and the program has this folder.
fn walk(h: HWND, folder: &str) -> Result<Walk, String> {
    let _com = sys::Com::enter(COINIT_MULTITHREADED);
    let (c, called) = (controls(h).ok_or(REFUSED)?, address_of(folder));
    if shows(&c, folder, called.as_deref()) { return Ok(Walk::There); }
    // In Save the path of a folder that is gone would be the name of a file.
    if !std::path::Path::new(folder).is_dir() { return Err("This folder is not there any more.".into()); }
    write(c.name, folder)?;
    press(h, IDOK.0, c.ok)?;
    let until = Instant::now() + Duration::from_secs(3);
    while Instant::now() < until {
        if !is_there(sys::raw(h)) { return Ok(Walk::Gone); }
        if shows(&c, folder, called.as_deref()) { return Ok(Walk::There); }
        if is_asking(sys::raw(h)) { break; } // Windows has something to say about this folder
        std::thread::sleep(Duration::from_millis(5));
    }
    Ok(Walk::Not)
}

/// The name that the window has goes into this folder, as it is: with an ending that Windows hides. The window knows that only as long as nobody
/// writes a name into the field; over a walk to another folder it keeps it. `name`: what it showed when it was read. False: it shows something
/// else now, so nothing was pressed, and somebody has to look.
pub fn keep(hwnd: i64, folder: &str, name: &str) -> Result<bool, String> {
    let (h, still) = (sys::hwnd(hwnd), || self::name(hwnd).as_deref() == Some(name));
    if !still() || walk(h, folder)? != Walk::There { return Ok(false); }
    let until = Instant::now() + Duration::from_secs(1);
    while !still() { if Instant::now() > until { return Ok(false); } std::thread::sleep(Duration::from_millis(5)); }
    press(h, IDOK.0, controls(h).ok_or(REFUSED)?.ok)?;
    Ok(true)
}

/// The program gets these paths, and the type with this number. For files full paths work whatever folder the window shows. A folder is chosen by
/// going into it first; more than one cannot be chosen from outside. May take some seconds. `exact`: see `line`.
pub fn answer(hwnd: i64, paths: &[String], at: Option<usize>, exact: bool) -> Result<(), String> {
    let (h, line) = (sys::hwnd(hwnd), line(paths, exact)?);
    if let Some(at) = at { choose_type(hwnd, at)?; }
    let c = controls(h).ok_or(REFUSED)?; // read after that: a new type may have made new controls
    if c.kind != Kind::Folder {
        write(c.name, &line)?;
        return press(h, IDOK.0, c.ok);
    }
    let [folder] = paths else { return Err("Choose one folder here, or use the Windows window.".into()) };
    match walk(h, folder)? {
        Walk::There => {}
        Walk::Gone => return Ok(()),
        Walk::Not => return if is_asking(hwnd) { Ok(()) } else { Err("The program does not go to this folder.".into()) },
    }
    // With nothing in the field the button means the folder that is shown. It may go in this very moment, with the folder from before.
    let done = write(c.name, "").and_then(|()| press(h, IDOK.0, c.ok));
    if is_there(hwnd) { done } else { Ok(()) }
}
pub fn cancel(hwnd: i64) -> Result<(), String> { press(sys::hwnd(hwnd), IDCANCEL.0, HWND::default()) }

/// Brings the window itself to this folder and name, for somebody who goes on in it. What does not work is left out. Without a name it keeps its
/// own, with an ending that it may hide. One that chooses folders stays where it is, with the path in its field: a press there might be the answer.
pub fn bring(hwnd: i64, folder: Option<&str>, name: Option<&str>, at: Option<usize>) {
    let h = sys::hwnd(hwnd);
    if let Some(at) = at { let _ = choose_type(hwnd, at); }
    let Some(c) = controls(h) else { return };
    if c.kind == Kind::Folder { if let Some(f) = folder { let _ = write(c.name, f); } return; }
    if let Some(f) = folder { let _ = walk(h, f); }
    if let Some((c, name)) = controls(h).zip(name) { let _ = write(c.name, name); }
}

// ---------------------------------------------------------------- hearing of new ones

type Ear = Arc<dyn Fn(i64) + Send + Sync>;
static EAR: Mutex<Option<Ear>> = Mutex::new(None);
static HEARS: AtomicBool = AtomicBool::new(false);
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> { m.lock().unwrap_or_else(PoisonError::into_inner) }

/// From the hooks of folders.rs, for every window that is made. The part inside comes some 200 ms before the window is on the screen.
pub(crate) fn heard(h: HWND) {
    if !HEARS.load(SeqCst) || sys::class_name(h) != INSIDE { return; }
    let root = unsafe { GetAncestor(h, GA_ROOT) };
    if sys::class_name(root) != DIALOG { return; }
    let ear = lock(&EAR).clone();
    if let Some(ear) = ear { let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| ear(sys::raw(root)))); }
}

/// Drop to stop listening.
pub struct Dialogs { _own: Option<Own> }
impl Dialogs {
    /// It listens on a thread of its own although folders.rs has one by now, or on none at all: then it has to start once more.
    pub fn is_stale(&self) -> bool { folders::listeners() != 1 }
}
struct Own(pump::Stop);
impl Drop for Own { fn drop(&mut self) { (self.0)(); } }
impl Drop for Dialogs {
    fn drop(&mut self) { HEARS.store(false, SeqCst); *lock(&EAR) = None; }
}

/// `opened` hears of every window for Open, Save or a folder of another program while that is still being made. It runs on the thread of the
/// hooks and must not wait; it may hear of one window twice. When folders.rs listens already this needs no thread and no hook.
pub fn start(opened: impl Fn(i64) + Send + Sync + 'static) -> Result<Dialogs, String> {
    *lock(&EAR) = Some(Arc::new(opened));
    HEARS.store(true, SeqCst);
    let mut on = Dialogs { _own: None };
    if folders::listeners() == 0 { on._own = Some(Own(folders::ears()?)); }
    Ok(on)
}

// ---------------------------------------------------------------- what happens to one

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum News {
    /// Somebody clicked the program: Windows brought the hidden window or its owner to the front.
    Front,
    /// The program has changed the order of the windows: its own may lie over another program now, with or without the keys.
    Raised,
    /// The window of the program moved or has another size.
    Moved,
    /// It went out of sight with the window of the program, came back, a question came or went, or it is gone: look (`is_up`, `is_asking`, `is_there`).
    Changed,
    /// This window came over it: a question of Windows or of the program.
    Question(i64),
}

struct Watched { dialog: i64, owner: i64, told: Box<dyn Fn(News)> }
thread_local! { static WATCHED: RefCell<Option<Watched>> = const { RefCell::new(None) }; }

unsafe extern "system" fn on_news(_hook: HWINEVENTHOOK, event: u32, h: HWND, object: i32, child: i32, _thread: u32, _time: u32) {
    let raised = event == EVENT_OBJECT_REORDER && object == OBJID_CLIENT.0 && h == GetDesktopWindow();
    if !raised && (object != OBJID_WINDOW.0 || child != CHILDID_SELF as i32 || h.is_invalid()) { return; }
    let _ = WATCHED.try_with(|w| {
        let Ok(w) = w.try_borrow() else { return };
        let Some(w) = w.as_ref() else { return };
        let raw = sys::raw(h);
        let one = raw == w.dialog || raw == w.owner;
        let over = || GetWindow(h, GW_OWNER).is_ok_and(|o| sys::raw(o) == w.dialog) && IsWindowVisible(h).as_bool() && GetWindowLongPtrW(h, GWL_STYLE) as u32 & WS_CHILD.0 == 0;
        let news = match event {
            _ if raised => News::Raised,
            EVENT_SYSTEM_FOREGROUND if one => News::Front,
            EVENT_OBJECT_LOCATIONCHANGE if raw == w.owner => News::Moved,
            EVENT_SYSTEM_MINIMIZESTART | EVENT_SYSTEM_MINIMIZEEND | EVENT_OBJECT_HIDE | EVENT_OBJECT_DESTROY if one => News::Changed,
            EVENT_OBJECT_SHOW if one => News::Changed,
            EVENT_OBJECT_SHOW if sys::class_name(h) == DIALOG && over() => News::Question(raw),
            // A question that went has no owner any more, so nobody can say whose it was.
            EVENT_OBJECT_DESTROY | EVENT_OBJECT_HIDE if sys::class_name(h) == DIALOG => News::Changed,
            _ => return,
        };
        (w.told)(news);
    });
}

/// Drop to end it.
pub struct Follow(pump::Stop);
impl Drop for Follow { fn drop(&mut self) { (self.0)(); } }
/// Tells what happens to this window and its program, on a thread that lives as long as the window is looked after; `told` must not wait. Only
/// that program is listened to, and the one of the owner: a browser shows this window from a process of its own.
pub fn follow(hwnd: i64, told: impl Fn(News) + Send + 'static) -> Result<Follow, String> {
    let own = owner(hwnd);
    let mut pids = vec![sys::window_ids(sys::hwnd(hwnd)).0, sys::window_ids(sys::hwnd(own)).0];
    pids.retain(|p| *p != 0);
    pids.dedup();
    pump::spawn("mac_into_pc dialog news", move || {
        struct Hooks(Vec<HWINEVENTHOOK>);
        impl Drop for Hooks { fn drop(&mut self) { for &h in &self.0 { let _ = unsafe { UnhookWinEvent(h) }; } let _ = WATCHED.try_with(|w| w.try_borrow_mut().map(|mut w| w.take())); } }
        let mut hooks = Hooks(Vec::new());
        WATCHED.with(|w| *w.borrow_mut() = Some(Watched { dialog: hwnd, owner: own, told: Box::new(told) }));
        for pid in pids {
            for (first, last) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER), (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE)] {
                let h = unsafe { SetWinEventHook(first, last, None, Some(on_news), pid, 0, WINEVENT_OUTOFCONTEXT) };
                if h.is_invalid() { return Err("Windows does not tell what happens to this window.".into()); }
                hooks.0.push(h);
            }
        }
        Ok(hooks)
    }).map(Follow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_stands_behind_the_first_colon() {
        let known = |n: &str| (n == "Documents").then(|| "C:\\Users\\Sam\\Documents".to_string());
        for (said, is) in [
            ("Address: C:\\Users\\Sam", Some("C:\\Users\\Sam")), ("Adresse: D:\\Pläne: alt", Some("D:\\Pläne: alt")), ("Address: \\\\server\\share", Some("\\\\server\\share")),
            ("C:\\", Some("C:\\")), ("Address: Documents", Some("C:\\Users\\Sam\\Documents")), ("Address: Libraries\\Documents", Some("C:\\Users\\Sam\\Documents")),
            ("Address: Quick access", None), ("Address: ", None), ("", None),
        ] {
            assert_eq!(place(said, known).as_deref(), is, "{said}");
            assert_eq!(goes_somewhere(said), !matches!(said, "Address: " | ""), "{said}");
        }
    }

    #[test]
    fn words_of_a_button() {
        for (raw, is) in [("&Open", "Open"), ("Save &As", "Save As"), ("Cut && Paste", "Cut & Paste"), ("Select Folder", "Select Folder"), ("&", "")] { assert_eq!(plain(raw), is); }
    }

    #[test]
    fn paths_as_the_window_wants_them() {
        let l = |p: &[&str]| line(&p.iter().map(|s| s.to_string()).collect::<Vec<_>>(), false);
        assert_eq!(line(&["C:\\x.zzz".to_string()], true), Ok("\"C:\\x.zzz\"".into()), "no other ending comes to it");
        assert_eq!(l(&["C:\\a b & c.txt"]), Ok("C:\\a b & c.txt".into()));
        assert_eq!(l(&["C:\\a b.txt", "D:\\ü 😀.txt"]), Ok("\"C:\\a b.txt\" \"D:\\ü 😀.txt\"".into()));
        for bad in [&[][..], &["C:\\a\".txt"], &["C:\\a.txt", "C:\\b\n.txt"]] {
            let e = l(bad).unwrap_err();
            assert!(e.len() < 90 && e.ends_with('.'));
        }
    }

    #[test]
    fn known_folders_by_the_name_that_windows_shows() {
        let _com = sys::Com::enter(COINIT_MULTITHREADED);
        let item: IShellItem = unsafe { SHGetKnownFolderItem(&FOLDERID_Documents, KF_FLAG_DEFAULT, None) }.unwrap();
        let name = unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }.map(sys::take_pwstr).unwrap();
        assert!(known(&name).is_some_and(|p| p.contains(":\\")));
        assert_eq!(known("no such folder of Windows"), None);
        assert_eq!(known("Data (D:)").as_deref(), Some("D:\\"));
        // The address of the home folder is its name, and that leads back. A folder with the name of a known one says its path.
        let home = std::env::var("USERPROFILE").unwrap();
        let said = address_of(&home).unwrap();
        assert!(known(&said).is_some_and(|p| p.eq_ignore_ascii_case(&home)), "{said}");
        let twin = std::env::temp_dir().join("mac_into_pc twin").join("Downloads");
        std::fs::create_dir_all(&twin).unwrap();
        assert!(address_of(&twin.to_string_lossy()).unwrap().ends_with("mac_into_pc twin\\Downloads"));
    }

    #[test]
    fn at_rest_it_adds_nothing_where_folders_are_heard_already() {
        let _one = lock(&folders::ONE);
        let theirs = folders::start(|_| {}).expect("it listens");
        let on = start(|_| {}).expect("it listens");
        assert!(on._own.is_none() && folders::listeners() == 1 && !on.is_stale(), "no thread and no hook of its own");
        drop(theirs);
        assert!(on.is_stale(), "nobody hears for it any more");
        drop(on);
        let alone = start(|_| {}).expect("it listens");
        assert!(alone._own.is_some() && folders::listeners() == 1 && !alone.is_stale());
        let theirs = folders::start(|_| {}).expect("it listens");
        assert!(alone.is_stale(), "one of the two is too many");
        drop((alone, theirs));
        assert_eq!((folders::listeners(), HEARS.load(SeqCst)), (0, false));
    }

    /// A window like that of a program, off every screen. This thread has it, so it has to listen while others ask it.
    #[test]
    fn a_window_is_off_for_a_while_and_never_on_by_mistake() {
        unsafe extern "system" fn plain(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> windows::Win32::Foundation::LRESULT { unsafe { DefWindowProcW(h, m, wp, lp) } }
        let class = w!("MacIntoPcBarTest");
        unsafe { RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: class, ..Default::default() }) };
        let make = || unsafe { CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, class, None, WS_POPUP, -31000, -31000, 9, 9, None, None, None, None) }.unwrap();
        let works = |h: HWND| unsafe { IsWindowEnabled(h) }.as_bool();
        let within = |done: &dyn Fn() -> bool| {
            let until = Instant::now() + Duration::from_secs(3);
            while !done() { if Instant::now() > until { return false; } let mut m = MSG::default(); while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() { unsafe { DispatchMessageW(&m) }; } std::thread::sleep(Duration::from_millis(2)); }
            true
        };
        let bar = |h: HWND| Arc::new(Bar { dialog: sys::raw(h), state: Mutex::new(BarState::Wanted) });
        let h = make();
        let one = bar(h);
        one.on();
        assert!(within(&|| !works(h) && barred(h) && matches!(*lock(&one.state), BarState::On)));
        // The panel is there, but not in front: on again, and somebody still looks after it.
        one.loose();
        assert!(within(&|| works(h) && !barred(h)) && matches!(*lock(&one.state), BarState::Loose));
        one.off();
        assert!(within(&|| Arc::strong_count(&one) == 1) && works(h));
        let one = bar(h);
        one.on();
        assert!(within(&|| !works(h) && barred(h) && matches!(*lock(&one.state), BarState::On)));
        one.off();
        // `off` waits for the end of a question only while the window is one of Windows' own kind: this one is not.
        assert!(within(&|| works(h) && !barred(h)));
        // Not wanted any more before it was off.
        for _ in 0..30 { let one = bar(h); one.on(); one.off(); assert!(within(&|| Arc::strong_count(&one) == 1 && works(h) && !barred(h))); }
        // The program has switched it off itself: that stays.
        let _ = unsafe { EnableWindow(h, false) };
        let one = bar(h);
        one.on();
        assert!(within(&|| Arc::strong_count(&one) == 1) && !barred(h));
        one.off();
        unbar_left(h);
        assert!(!works(h), "it is not ours");
        // We are gone: the window remembers it.
        let h = make();
        let one = bar(h);
        one.on();
        assert!(within(&|| !works(h) && barred(h)));
        let raw = sys::raw(h);
        std::thread::spawn(move || unbar_left(sys::hwnd(raw)));
        assert!(within(&|| works(h) && !barred(h)));
    }

    #[test]
    fn what_is_not_there_or_ours_is_left_alone() {
        assert_eq!((read(0), read(1).err()), (Err(Not::Ours), Some(Not::Ours)));
        assert!(hold(0).is_none() && !is_up(0) && !is_there(0) && !is_asking(0) && owner(0) == 0 && several(0).is_none() && name(0).is_none());
        assert!(answer(0, &["C:\\a.txt".into()], None, false).is_err() && keep(0, "C:\\", "a") == Ok(false) && question(0, 0).is_none());
    }
}
