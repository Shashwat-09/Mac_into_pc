//! Files dragged onto a page: the desktop and the windows of the Finder.
//!
//! Tauri (wry) looks for the windows of a page once, while the page is being made, and gives those a drop target. WebView2 brings the
//! windows it draws in later, and they belong to its own process. Windows asks the window under the mouse and goes up no further than
//! the end of that process, so nobody was found and every drop was refused. Here each of these windows gets a target when it turns up.
//!
//! The desktop that we draw ourselves takes files with the same target and the same rules (`Ours`).
use crate::{finder, state::{lock, log}};
use std::{
    cell::{Cell, RefCell},
    collections::HashSet,
    ffi::OsString,
    io::ErrorKind,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering::Relaxed},
        mpsc, LazyLock, Mutex, Once,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, DragDropEvent, Manager, PhysicalPosition, WebviewWindow};
use windows::core::{implement, w, Ref, BOOL};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, POINT, POINTL, S_OK};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IDataObject, CLSCTX_INPROC_SERVER, DVASPECT_CONTENT, FORMATETC, TYMED_HGLOBAL};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Ole::{
    IDropTarget, IDropTarget_Impl, OleInitialize, RegisterDragDrop, ReleaseStgMedium, RevokeDragDrop, CF_HDROP, DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, DROPEFFECT_NONE,
};
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_RBUTTON, MK_SHIFT, MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::Shell::{CLSID_DragDropHelper, DragQueryFileW, HDROP, IDropTargetHelper, IShellItemArray, SHCreateShellItemArrayFromDataObject, SIGDN_FILESYSPATH};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetAncestor, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow, EVENT_OBJECT_CREATE, EVENT_OBJECT_PARENTCHANGE, GA_ROOT, GWL_EXSTYLE,
    GW_OWNER, WINEVENT_OUTOFCONTEXT, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

/// Who hears of the files, on a thread of its own. The word: "copy", "move", or "" when the drives decide.
pub type Hear = fn(&AppHandle, &str, &DragDropEvent, Option<&'static str>);
/// The folder that the page shows now: files of the same drive are moved there, others are copied.
pub type Here = fn(&AppHandle, &str) -> String;

#[derive(Clone)]
struct Page { app: AppHandle, label: String, root: isize, hear: Hear, here: Here }

thread_local! {
    // All of it on the thread of the windows.
    static PAGES: RefCell<Vec<Page>> = const { RefCell::new(Vec::new()) };
    /// The process of WebView2 that is watched, and the two hooks.
    static WATCHED: RefCell<Option<(u32, [HWINEVENTHOOK; 2])>> = const { RefCell::new(None) };
    /// To register can let other messages in, and with them the next window.
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static LATER: RefCell<Vec<isize>> = const { RefCell::new(Vec::new()) };
}
thread_local! { static LATE: Cell<u64> = const { Cell::new(0) }; }

/// For whoever hears of a drop: how long ago the button went up, in ms. Meanwhile the giver may have unpacked the files.
pub fn late() -> u64 { LATE.get() }

/// Once for each window, after it was made.
pub fn listen(w: &WebviewWindow, root: HWND, hear: Hear, here: Here) {
    clean();
    let page = Page { app: w.app_handle().clone(), label: w.label().into(), root: root.0 as isize, hear, here };
    let asked = w.with_webview(move |v| {
        let mut browser = 0;
        let known = unsafe { v.controller().CoreWebView2().and_then(|c| c.BrowserProcessId(&mut browser)) }.is_ok();
        PAGES.with_borrow_mut(|all| {
            all.retain(|p| p.root != page.root && unsafe { IsWindow(Some(HWND(p.root as _))) }.as_bool());
            all.push(page.clone());
        });
        unsafe { let _ = OleInitialize(None); } // once more does no harm
        // First the watch, then the walk: a window that comes in between is found twice and not missed.
        if known { watch(browser) } else { log("the process of the pages is not known: files dropped on them may be refused"); }
        give_all(HWND(page.root as _));
    });
    if let Err(e) = asked { log(&format!("files cannot be dropped on {}: {e}", w.label())); }
}

/// The window closes: Windows would keep the targets for ever.
pub fn end(top: HWND) {
    PAGES.with_borrow_mut(|all| all.retain(|p| p.root != top.0 as isize));
    for h in inside(top) { if !ours(h) { let _ = unsafe { RevokeDragDrop(h) }; } }
}

/// What earlier runs have left in the temp folder.
fn clean() {
    static FIRST: Once = Once::new();
    FIRST.call_once(|| { let _ = std::thread::Builder::new().name("old second names".into()).spawn(|| tidy(&std::env::temp_dir().join(ASIDE))); });
}

fn watch(browser: u32) {
    WATCHED.with_borrow_mut(|w| {
        if w.as_ref().is_some_and(|(pid, _)| *pid == browser) { return; }
        if let Some((_, old)) = w.take() { for h in old { let _ = unsafe { UnhookWinEvent(h) }; } } // that process has ended
        let hook = |event| unsafe { SetWinEventHook(event, event, None, Some(seen), browser, 0, WINEVENT_OUTOFCONTEXT) };
        let both = [hook(EVENT_OBJECT_CREATE), hook(EVENT_OBJECT_PARENTCHANGE)];
        if both.iter().any(|h| h.is_invalid()) { log("nobody tells when a page gets a new window: files dropped on it may be refused"); }
        *w = Some((browser, both));
    });
}

/// A window of WebView2 was made, or got another parent. Windows calls it from the message loop of the thread that set the hook.
unsafe extern "system" fn seen(_: HWINEVENTHOOK, _: u32, h: HWND, object: i32, child: i32, _: u32, _: u32) {
    if object == 0 && child == 0 && !h.is_invalid() && page_of(h).is_some() { give(h); give_all(h); }
}

fn page_of(h: HWND) -> Option<Page> {
    let root = unsafe { GetAncestor(h, GA_ROOT) }.0 as isize;
    PAGES.with_borrow(|all| all.iter().find(|p| p.root == root).cloned())
}

fn give_all(top: HWND) { for h in inside(top) { give(h); } }
fn inside(top: HWND) -> Vec<HWND> {
    unsafe extern "system" fn each(h: HWND, all: LPARAM) -> BOOL { unsafe { &mut *(all.0 as *mut Vec<HWND>) }.push(h); true.into() }
    let mut all: Vec<HWND> = Vec::new();
    let _ = unsafe { EnumChildWindows(Some(top), Some(each), LPARAM(&raw mut all as isize)) };
    all
}
/// Our own windows have the target of Tauri. True also for one that is gone.
fn ours(h: HWND) -> bool {
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    pid == 0 || pid == std::process::id()
}

/// A target for this window, if it is one of WebView2's.
fn give(h: HWND) {
    if BUSY.replace(true) { return LATER.with_borrow_mut(|l| l.push(h.0 as isize)); }
    let mut next = Some(h);
    while let Some(h) = next {
        give_one(h);
        next = LATER.with_borrow_mut(Vec::pop).map(|h| HWND(h as _));
    }
    BUSY.set(false);
}
fn give_one(h: HWND) {
    if ours(h) { return; }
    let Some(page) = page_of(h) else { return };
    let target = Target::over_window(h, h, page);
    unsafe {
        let _ = RevokeDragDrop(h);
        if let Err(e) = RegisterDragDrop(h, &target) { if IsWindow(Some(h)).as_bool() { log(&format!("a page takes no files: {e}")); } }
    }
}

/// The window of the desktop when we draw it, and those of the widgets on it: they take files as long as this lives. On the thread that made it.
pub struct Ours { page: Page, given: RefCell<Vec<isize>> }
impl Ours {
    pub fn new(app: &AppHandle, label: &str, h: isize, hear: Hear, here: Here) -> Ours {
        clean();
        unsafe { let _ = OleInitialize(None); }
        let o = Ours { page: Page { app: app.clone(), label: label.into(), root: h, hear, here }, given: RefCell::default() };
        o.give(h);
        o
    }
    fn give(&self, h: isize) {
        if h == 0 || self.given.borrow().contains(&h) { return; }
        let target = Target::over_window(HWND(h as _), HWND(self.page.root as _), self.page.clone());
        match unsafe { RegisterDragDrop(HWND(h as _), &target) } { Ok(()) => self.given.borrow_mut().push(h), Err(e) => log(&format!("the desktop takes no files: {e}")) }
    }
    /// The widgets are windows of their own, which come and go: files let go on one of them belong to the desktop.
    pub fn cards(&self) {
        unsafe extern "system" fn each(h: HWND, all: LPARAM) -> BOOL { unsafe { &mut *(all.0 as *mut Vec<HWND>) }.push(h); true.into() }
        let mut all: Vec<HWND> = Vec::new();
        let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut all as isize)) };
        self.given.borrow_mut().retain(|h| unsafe { IsWindow(Some(HWND(*h as _))) }.as_bool());
        for h in all {
            let on_it = unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|o| o.0 as isize == self.page.root);
            // Drawn by us, and the mouse does not go through. Windows also gives every thread windows for typing Chinese and Japanese, which belong to ours.
            let kind = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32 & (WS_EX_TRANSPARENT.0 | WS_EX_LAYERED.0);
            if on_it && ours(h) && kind == WS_EX_LAYERED.0 { self.give(h.0 as isize); }
        }
    }
}
impl Drop for Ours { fn drop(&mut self) { for h in self.given.take() { let _ = unsafe { RevokeDragDrop(HWND(h as _)) }; } } }

/// Draws the picture of the files that Windows carries beside the mouse.
fn picture() -> Option<IDropTargetHelper> { unsafe { CoCreateInstance(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER) }.ok() }

#[implement(IDropTarget)]
struct Target {
    /// `base`: the window whose corner the places count from.
    h: HWND, base: HWND, page: Page,
    /// There are files over us that we would take; and the page knows of them.
    files: Cell<bool>, told: Cell<bool>,
    may: Cell<DROPEFFECT>, here: RefCell<String>, all: RefCell<Vec<PathBuf>>, first: RefCell<Vec<String>>, picture: Option<IDropTargetHelper>,
}

impl Target {
    fn over_window(h: HWND, base: HWND, page: Page) -> IDropTarget {
        Target { h, base, page, files: Cell::new(false), told: Cell::new(false), may: Cell::new(DROPEFFECT_NONE), here: RefCell::default(), all: RefCell::default(), first: RefCell::default(), picture: picture() }.into()
    }
    fn at(&self, p: &POINTL) -> PhysicalPosition<f64> {
        let mut p = POINT { x: p.x, y: p.y };
        let _ = unsafe { ScreenToClient(self.base, &mut p) };
        PhysicalPosition::new(p.x.into(), p.y.into())
    }
    /// The sign at the mouse; the page and the engine decide by the same word.
    fn sign(&self, keys: MODIFIERKEYS_FLAGS) -> DROPEFFECT {
        let Some(word) = word(self.may.get(), keys).filter(|_| self.files.get()) else { return DROPEFFECT_NONE };
        if finder::copies(word == "copy", word == "move", &self.first.borrow(), &self.here.borrow()) { DROPEFFECT_COPY } else { DROPEFFECT_MOVE }
    }
    fn look(&self) { *self.here.borrow_mut() = if self.files.get() { (self.page.here)(&self.page.app, &self.page.label) } else { String::new() }; }
    fn gone(&self) { self.all.borrow_mut().clear(); self.files.set(false); if self.told.replace(false) { tell(&self.page, DragDropEvent::Leave, None); } }
    /// The page hears where they are. While nothing can happen here (Alt) they have gone for it, so that it marks no place and opens no folder.
    fn over(&self, at: &POINTL, keys: MODIFIERKEYS_FLAGS) {
        if !self.files.get() { return; }
        let (word, position) = (word(self.may.get(), keys), self.at(at));
        match (word, self.told.replace(word.is_some())) {
            (None, false) => {}
            (None, true) => tell(&self.page, DragDropEvent::Leave, None),
            (_, false) => tell(&self.page, DragDropEvent::Enter { paths: self.all.borrow().clone(), position }, word),
            (_, true) => tell(&self.page, DragDropEvent::Over { position }, word),
        }
    }
}
/// What the giver of the files allows comes before the keys: a program that only lets us copy keeps its file. None: nothing happens here, as
/// for a shortcut (Alt, or Ctrl with Shift).
fn word(may: DROPEFFECT, keys: MODIFIERKEYS_FLAGS) -> Option<&'static str> {
    const ALT: u32 = 0x20; // MK_ALT
    let (ctrl, shift) = (keys.contains(MK_CONTROL), keys.contains(MK_SHIFT));
    if keys.0 & ALT != 0 || (ctrl && shift) { return None; }
    match (may.contains(DROPEFFECT_COPY), may.contains(DROPEFFECT_MOVE)) {
        (false, false) => None,
        (true, false) => Some("copy"),
        (false, true) => Some("move"),
        _ => Some(if ctrl { "copy" } else if shift { "move" } else { "" }),
    }
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let paths = files(data.as_ref());
        // With the right button people expect to be asked what to do. We have no such menu, so nothing happens.
        self.files.set(!paths.is_empty() && !keys.contains(MK_RBUTTON));
        self.may.set(unsafe { *effect });
        *self.first.borrow_mut() = paths.first().map(|p| p.to_string_lossy().into_owned()).into_iter().collect();
        *self.all.borrow_mut() = paths;
        self.told.set(false);
        self.look();
        unsafe {
            *effect = self.sign(keys);
            if let (Some(p), Some(data)) = (&self.picture, data.as_ref()) { let _ = p.DragEnter(self.h, data, &POINT { x: at.x, y: at.y }, *effect); }
        }
        self.over(at, keys);
        Ok(())
    }
    fn DragOver(&self, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.look(); // a folder opens under the mouse when one waits on it
        unsafe {
            *effect = self.sign(keys);
            if let Some(p) = &self.picture { let _ = p.DragOver(&POINT { x: at.x, y: at.y }, *effect); }
        }
        self.over(at, keys);
        Ok(())
    }
    fn DragLeave(&self) -> windows::core::Result<()> {
        if let Some(p) = &self.picture { let _ = unsafe { p.DragLeave() }; }
        self.gone();
        Ok(())
    }
    fn Drop(&self, data: Ref<IDataObject>, keys: MODIFIERKEYS_FLAGS, at: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let up = Instant::now();
        let sign = self.sign(keys);
        let paths = if sign == DROPEFFECT_NONE { Vec::new() } else { files(data.as_ref()) };
        unsafe {
            if let (Some(p), Some(data)) = (&self.picture, data.as_ref()) { let _ = p.Drop(data, &POINT { x: at.x, y: at.y }, sign); }
            // Never "moved": whoever gave the files would delete them. We move them ourselves, afterwards.
            *effect = if paths.is_empty() { DROPEFFECT_NONE } else { DROPEFFECT_COPY };
        }
        if !self.files.get() || paths.is_empty() { self.gone(); return Ok(()); }
        self.all.borrow_mut().clear();
        self.files.set(false);
        self.told.set(false);
        let (mut paths, mut word) = (paths, word(self.may.get(), keys));
        // An archiver unpacks into the temp folder and empties it as soon as we return.
        let safe = if data.as_ref().is_some_and(|d| !from_shell(d)) { second_names(&paths, &std::env::temp_dir()) } else { None };
        if let Some((dir, safe)) = safe { keep(dir); (paths, word) = (safe, Some("copy")); }
        tell_of(up, &self.page, DragDropEvent::Drop { paths, position: self.at(at) }, word);
        Ok(())
    }
}

/// Explorer, and whoever drags as it does, names things in the way of the shell too. Archivers only give a list of files.
fn from_shell(data: &IDataObject) -> bool { S_OK == unsafe { data.QueryGetData(&format(RegisterClipboardFormatW(w!("Shell IDList Array")) as u16)) } } // S_FALSE is a no
fn format(what: u16) -> FORMATETC { FORMATETC { cfFormat: what, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 } }

const ASIDE: &str = "mac_into_pc-drop";
/// What lies in the temp folder gets a second name there, in a folder of this drop: nothing is written twice. Each has a place of its own in it,
/// because two may have the same name. None: not all of it lies there, or it did not work, and then the files are taken as they are.
fn second_names(paths: &[PathBuf], temp: &Path) -> Option<(PathBuf, Vec<PathBuf>)> {
    static TURN: AtomicU32 = AtomicU32::new(0);
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let base = temp.join(ASIDE);
    // Not the temp folder itself: it would go into itself for ever.
    if paths.is_empty() || !paths.iter().all(|p| low(p).starts_with(low(temp)) && !low(&base).starts_with(low(p))) { return None; }
    std::fs::create_dir_all(&base).ok()?;
    let dir = loop {
        let dir = base.join(format!("{}-{}", std::process::id(), TURN.fetch_add(1, Relaxed)));
        match std::fs::create_dir(&dir) {
            Ok(()) => break dir,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {} // of an old process with our number
            Err(_) => return None,
        }
    };
    let (mut seen, mut names) = (HashSet::new(), Vec::new());
    let made = paths.iter().filter(|p| seen.insert(low(p))).enumerate().try_for_each(|(i, p)| {
        if std::fs::symlink_metadata(p)?.is_symlink() { log("a link among dropped files was left out"); return Ok(()); }
        let own = dir.join(i.to_string());
        std::fs::create_dir(&own)?;
        let name = own.join(p.file_name().ok_or(ErrorKind::InvalidInput)?);
        link(p, &name)?;
        names.push(name);
        std::io::Result::Ok(())
    });
    if made.is_err() || names.is_empty() { let _ = std::fs::remove_dir_all(&dir); return None; }
    Some((dir, names))
}
fn link(from: &Path, to: &Path) -> std::io::Result<()> {
    let is = std::fs::symlink_metadata(from)?;
    if is.is_symlink() { return Ok(()); } // it may lead anywhere
    if !is.is_dir() {
        return match std::fs::hard_link(from, to) {
            // Never over something: that is a second name too, and the first file would be written over.
            Err(e) if e.kind() != ErrorKind::AlreadyExists => std::fs::copy(from, to).map(|_| ()),
            done => done,
        };
    }
    std::fs::create_dir(to)?;
    for e in std::fs::read_dir(from)? { let e = e?; link(&e.path(), &to.join(e.file_name()))?; }
    Ok(())
}

/// The folders of second names, each with the number of commands that work with it. They go when the last of these has ended.
static KEPT: Mutex<Vec<(PathBuf, u32)>> = Mutex::new(Vec::new());
fn keep(dir: PathBuf) {
    lock(&KEPT).push((dir.clone(), 0));
    // The page may have no use for them.
    let _ = std::thread::Builder::new().name("second names".into()).spawn(move || {
        std::thread::sleep(Duration::from_secs(600));
        let unused = { let mut all = lock(&KEPT); let n = all.len(); all.retain(|(d, used)| *d != dir || *used > 0); all.len() < n };
        if unused { let _ = std::fs::remove_dir_all(&dir); }
    });
}
/// As long as this lives the second names among these files stay.
pub struct Using(Vec<PathBuf>);
impl Using {
    /// Some of them are second names: to put these into the Trash would not touch the files themselves.
    pub fn lent(&self) -> bool { !self.0.is_empty() }
}
pub fn using(files: &[String]) -> Using {
    let mut all = lock(&KEPT);
    let mine = all.iter_mut().filter(|(dir, _)| files.iter().any(|f| Path::new(f).starts_with(dir)));
    Using(mine.map(|(dir, used)| { *used += 1; dir.clone() }).collect())
}
impl Drop for Using {
    fn drop(&mut self) {
        for dir in std::mem::take(&mut self.0) {
            let last = { let mut all = lock(&KEPT); let n = all.len(); all.retain_mut(|(d, used)| { if *d == dir { *used -= 1; } *d != dir || *used > 0 }); all.len() < n };
            if last { let _ = std::fs::remove_dir_all(&dir); }
        }
    }
}
/// What earlier runs left behind. The list comes first: a folder that is made meanwhile is not in it. One of a program that still runs stays.
fn tidy(base: &Path) {
    let old: Vec<PathBuf> = std::fs::read_dir(base).into_iter().flatten().flatten().map(|e| e.path()).collect();
    let runs = |pid| unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.map(|p| { let _ = unsafe { CloseHandle(p) }; }).is_ok();
    for dir in old {
        let pid = dir.file_name().and_then(|n| n.to_str()?.split('-').next()?.parse().ok());
        if pid.is_some_and(|pid: u32| pid != 0 && !runs(pid)) { let _ = std::fs::remove_dir_all(&dir); }
    }
}

/// The plain list of files that nearly every program gives. No disk and no network is asked for it.
fn listed(data: &IDataObject) -> Vec<PathBuf> {
    let Ok(mut m) = (unsafe { data.GetData(&format(CF_HDROP.0)) }) else { return Vec::new() };
    let mut out = Vec::new();
    if m.tymed == TYMED_HGLOBAL.0 as u32 {
        unsafe {
            let all = HDROP(m.u.hGlobal.0);
            for i in 0..DragQueryFileW(all, u32::MAX, None) {
                let mut name = vec![0u16; DragQueryFileW(all, i, None) as usize + 1];
                let n = DragQueryFileW(all, i, Some(&mut name)) as usize;
                if n > 0 { out.push(PathBuf::from(OsString::from_wide(&name[..n]))); }
            }
        }
    }
    unsafe { ReleaseStgMedium(&mut m) };
    out
}
/// The files and folders in what is dragged. Nothing for a text, a picture out of a page, or what lies in an archive.
fn files(data: Option<&IDataObject>) -> Vec<PathBuf> {
    let Some(data) = data else { return Vec::new() };
    let plain = listed(data);
    if !plain.is_empty() { return plain; }
    let Ok(all) = (unsafe { SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) }) else { return Vec::new() };
    let one = |i| unsafe {
        let name = all.GetItemAt(i)?.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_hstring().to_os_string();
        CoTaskMemFree(Some(name.0 as _));
        windows::core::Result::Ok(PathBuf::from(path))
    };
    (0..unsafe { all.GetCount() }.unwrap_or(0)).filter_map(|i| one(i).ok()).collect()
}

/// In order, and never on the thread of the windows: Windows waits for the answer of a target while the mouse moves.
fn tell(page: &Page, event: DragDropEvent, word: Option<&'static str>) { tell_of(Instant::now(), page, event, word) }
fn tell_of(when: Instant, page: &Page, event: DragDropEvent, word: Option<&'static str>) {
    type News = (AppHandle, String, Hear, DragDropEvent, Option<&'static str>, Instant);
    static OUT: LazyLock<Mutex<mpsc::Sender<News>>> = LazyLock::new(|| {
        let (tx, rx) = mpsc::channel::<News>();
        let _ = std::thread::Builder::new().name("files over a page".into()).spawn(move || {
            for (app, label, hear, event, word, when) in rx { LATE.set(when.elapsed().as_millis() as u64); hear(&app, &label, &event, word); }
        });
        Mutex::new(tx)
    });
    let _ = lock(&OUT).send((page.app.clone(), page.label.clone(), page.hear, event, word, when));
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::native::pics::tests::Here as App;
    use windows::Win32::Foundation::{DV_E_FORMATETC, E_NOTIMPL, S_FALSE};
    use windows::Win32::System::Com::{IAdviseSink, IDataObject_Impl, IEnumFORMATETC, IEnumSTATDATA, STGMEDIUM, STGMEDIUM_0};
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};

    /// What another program holds over us: a list of files, and whether it names them in the way of the shell too, as Explorer does.
    #[implement(IDataObject)]
    pub struct Fake { pub files: Vec<PathBuf>, pub shell: bool }
    impl IDataObject_Impl for Fake_Impl {
        fn GetData(&self, f: *const FORMATETC) -> windows::core::Result<STGMEDIUM> {
            if unsafe { (*f).cfFormat } != CF_HDROP.0 || self.files.is_empty() { return Err(DV_E_FORMATETC.into()); }
            use std::os::windows::ffi::OsStrExt;
            let names: Vec<u16> = self.files.iter().flat_map(|p| p.as_os_str().encode_wide().chain([0])).chain([0]).collect();
            unsafe {
                // DROPFILES: where the names begin, a point, whether that is outside of the client area, and that they are wide.
                let m = GlobalAlloc(GMEM_MOVEABLE, 20 + names.len() * 2)?;
                let p = GlobalLock(m) as *mut u8;
                for (i, v) in [20u32, 0, 0, 0, 1].into_iter().enumerate() { (p as *mut u32).add(i).write_unaligned(v); }
                std::ptr::copy_nonoverlapping(names.as_ptr() as *const u8, p.add(20), names.len() * 2);
                let _ = GlobalUnlock(m);
                Ok(STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: m }, pUnkForRelease: std::mem::ManuallyDrop::new(None) })
            }
        }
        fn GetDataHere(&self, _: *const FORMATETC, _: *mut STGMEDIUM) -> windows::core::Result<()> { Err(E_NOTIMPL.into()) }
        fn QueryGetData(&self, f: *const FORMATETC) -> windows::core::HRESULT {
            let what = unsafe { (*f).cfFormat };
            if what == CF_HDROP.0 && !self.files.is_empty() || self.shell && what == unsafe { RegisterClipboardFormatW(w!("Shell IDList Array")) } as u16 { S_OK } else { S_FALSE }
        }
        fn GetCanonicalFormatEtc(&self, _: *const FORMATETC, _: *mut FORMATETC) -> windows::core::HRESULT { E_NOTIMPL }
        fn SetData(&self, _: *const FORMATETC, _: *const STGMEDIUM, _: BOOL) -> windows::core::Result<()> { Err(E_NOTIMPL.into()) }
        fn EnumFormatEtc(&self, _: u32) -> windows::core::Result<IEnumFORMATETC> { Err(E_NOTIMPL.into()) }
        fn DAdvise(&self, _: *const FORMATETC, _: u32, _: Ref<IAdviseSink>) -> windows::core::Result<u32> { Err(E_NOTIMPL.into()) }
        fn DUnadvise(&self, _: u32) -> windows::core::Result<()> { Err(E_NOTIMPL.into()) }
        fn EnumDAdvise(&self) -> windows::core::Result<IEnumSTATDATA> { Err(E_NOTIMPL.into()) }
    }
    impl Ours {
        pub fn windows(&self) -> usize { self.given.borrow().len() }
        pub fn target(&self) -> IDropTarget { Target::over_window(HWND(self.page.root as _), HWND(self.page.root as _), self.page.clone()) }
    }

    /// What the desktop hears, in words: "enter 2 at 10,20 copy".
    type News = (String, Vec<PathBuf>);
    type Ends = Mutex<(mpsc::Sender<News>, Option<mpsc::Receiver<News>>)>;
    fn news() -> &'static Ends {
        static NEWS: LazyLock<Ends> = LazyLock::new(|| { let (tx, rx) = mpsc::channel(); Mutex::new((tx, Some(rx))) });
        &NEWS
    }
    fn hears(_: &AppHandle, _: &str, e: &DragDropEvent, word: Option<&'static str>) {
        let (what, l) = match e {
            DragDropEvent::Enter { paths, position } => (format!("enter {} at {},{}", paths.len(), position.x, position.y), paths.clone()), DragDropEvent::Over { position } => (format!("over at {},{}", position.x, position.y), vec![]),
            DragDropEvent::Drop { paths, position } => (format!("drop {} at {},{}", paths.len(), position.x, position.y), paths.clone()), _ => ("leave".into(), vec![]),
        };
        let _ = lock(news()).0.send((match word { Some(w) if what != "leave" => format!("{what} [{w}]"), _ => what }, l));
    }

    #[test]
    fn files_over_our_own_desktop_and_let_go_there() {
        let app = App::new("drops", |_, _| {});
        let rx = lock(news()).1.take().unwrap();
        // On this drive: files of it are moved, others copied, when nobody says a word.
        static HERE: LazyLock<String> = LazyLock::new(|| std::env::temp_dir().to_string_lossy().into_owned());
        let page = Page { app: app.app.handle().clone(), label: "desktop".into(), root: 0, hear: hears, here: |_, _| HERE.clone() };
        let temp = std::env::temp_dir().join(format!("mac_into_pc-over-test-{}", std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        let (a, b) = (temp.join("a.txt"), temp.join("b.txt"));
        for f in [&a, &b] { std::fs::write(f, "text").unwrap(); }
        let all = DROPEFFECT(7);
        let (left, at) = (MODIFIERKEYS_FLAGS(1), POINTL { x: 30, y: 40 });
        // One whole drag: comes, moves on, is let go. Gives the signs beside the mouse and the news.
        let run = |files: &[&PathBuf], shell: bool, may: DROPEFFECT, keys: MODIFIERKEYS_FLAGS| {
            let t = Target::over_window(HWND::default(), HWND::default(), page.clone());
            let d: IDataObject = Fake { files: files.iter().map(|p| (*p).clone()).collect(), shell }.into();
            let mut e = [may; 3];
            unsafe {
                t.DragEnter(&d, keys, at, &mut e[0]).unwrap();
                t.DragOver(keys, POINTL { x: 31, y: 40 }, &mut e[1]).unwrap();
                t.Drop(&d, keys, at, &mut e[2]).unwrap();
            }
            tell(&page, DragDropEvent::Drop { paths: vec![], position: PhysicalPosition::new(-1., -1.) }, None); // the end of it
            let mut l = vec![];
            loop { let (what, files) = rx.recv_timeout(Duration::from_secs(10)).unwrap(); if what.starts_with("drop 0") { break; } l.push((what, files)); }
            (e.map(|e| e.0), l.iter().map(|n| n.0.clone()).collect::<Vec<_>>().join("; "), l.into_iter().rev().find(|n| n.0.starts_with("drop")).map(|n| n.1))
        };
        const COPY: u32 = 1; const MOVE: u32 = 2;
        // Files of Explorer, on the same drive: the sign says "move", and nobody is told "moved" at the end, or the giver would delete them.
        let (sign, said, files) = run(&[&a, &b], true, all, left);
        assert_eq!((sign, said.as_str()), ([MOVE, MOVE, COPY], "enter 2 at 30,40 []; over at 31,40 []; drop 2 at 30,40 []"));
        assert_eq!(files.unwrap(), [a.clone(), b.clone()], "as they are");
        assert_eq!(run(&[&PathBuf::from("Q:\\x.txt")], true, all, left).0, [COPY; 3], "from another drive");
        // The keys, and a program that only lets us copy.
        for (keys, may, sign, word) in [(left | MK_CONTROL, all, COPY, "copy"), (left | MK_SHIFT, all, MOVE, "move"), (left, DROPEFFECT_COPY, COPY, "copy"), (left | MK_SHIFT, DROPEFFECT_COPY, COPY, "copy"), (left, DROPEFFECT_MOVE, MOVE, "move")] {
            let (signs, said, _) = run(&[&a], true, may, keys);
            assert_eq!((signs, said), ([sign, sign, COPY], format!("enter 1 at 30,40 [{word}]; over at 31,40 [{word}]; drop 1 at 30,40 [{word}]")));
        }
        // Nothing happens: Alt or both keys, the right button, no files at all, only a link allowed.
        let none = ([0; 3], String::new(), None);
        assert_eq!(run(&[&a], true, all, MODIFIERKEYS_FLAGS(0x21)), none);
        assert_eq!(run(&[&a], true, all, left | MK_CONTROL | MK_SHIFT), none);
        assert_eq!((run(&[&a], true, all, MK_RBUTTON), run(&[], false, all, left), run(&[&a], true, DROPEFFECT(4), left)), (none.clone(), none.clone(), none));
        // An archiver gives only a list and cleans up as soon as we have answered: the files have second names by then, and are copied from there.
        let (sign, said, files) = run(&[&a, &b], false, all, left);
        assert_eq!((sign[2], said.rsplit("; ").next().unwrap()), (COPY, "drop 2 at 30,40 [copy]"));
        std::fs::remove_dir_all(&temp).unwrap();
        let files = files.unwrap();
        assert!(files.iter().all(|f| f.starts_with(std::env::temp_dir().join(ASIDE)) && std::fs::read_to_string(f).unwrap() == "text"));
        drop(using(&files.iter().map(|f| f.to_string_lossy().into_owned()).collect::<Vec<_>>()));
        assert!(!files[0].exists(), "and they go when the work with them is done");
        // Pressed in the middle, Alt takes the files away for the desktop, and gives them back.
        std::fs::create_dir_all(&temp).unwrap();
        std::fs::write(&a, "text").unwrap();
        let t = Target::over_window(HWND::default(), HWND::default(), page.clone());
        let d: IDataObject = Fake { files: vec![a], shell: true }.into();
        let mut e = all;
        unsafe {
            t.DragEnter(&d, left, at, &mut e).unwrap();
            for keys in [MODIFIERKEYS_FLAGS(0x21), left] { e = all; t.DragOver(keys, at, &mut e).unwrap(); }
            t.DragLeave().unwrap();
        }
        let l: Vec<String> = std::iter::from_fn(|| rx.recv_timeout(Duration::from_millis(600)).ok()).map(|n| n.0).collect();
        assert_eq!(l, ["enter 1 at 30,40 []", "leave", "enter 1 at 30,40 []", "leave"]);
        std::fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn who_gives_the_files_says_what_may_happen_to_them() {
        let (all, none) = (DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0 | 4), MODIFIERKEYS_FLAGS(1));
        assert_eq!((word(all, none), word(all, none | MK_CONTROL), word(all, none | MK_SHIFT)), (Some(""), Some("copy"), Some("move")));
        assert_eq!((word(all, none | MK_CONTROL | MK_SHIFT), word(all, MODIFIERKEYS_FLAGS(0x21))), (None, None), "a shortcut");
        let only = DROPEFFECT(DROPEFFECT_COPY.0 | 4);
        assert_eq!((word(only, none), word(only, none | MK_SHIFT)), (Some("copy"), Some("copy")), "the file stays where it is");
        assert_eq!((word(DROPEFFECT_MOVE, none | MK_CONTROL), word(DROPEFFECT(4), none), word(DROPEFFECT_NONE, none)), (Some("move"), None, None));
    }

    #[test]
    fn what_an_archiver_unpacks_is_still_there_when_it_has_cleaned_up() {
        let temp = std::env::temp_dir().join(format!("mac_into_pc-drops-test-{}", std::process::id()));
        let theirs = temp.join("7zE1");
        std::fs::create_dir_all(theirs.join("Box").join("deep")).unwrap();
        std::fs::write(theirs.join("a.txt"), "one").unwrap();
        std::fs::write(theirs.join("Box").join("deep").join("b.txt"), "two").unwrap();
        let (dir, mine) = second_names(&[theirs.join("a.txt"), theirs.join("Box")], &PathBuf::from(temp.to_string_lossy().to_uppercase())).unwrap();
        let (_, again) = second_names(&[theirs.join("a.txt")], &temp).unwrap();
        std::fs::remove_dir_all(&theirs).unwrap();
        assert_eq!(mine.iter().map(|p| p.file_name().unwrap().to_str().unwrap()).collect::<Vec<_>>(), ["a.txt", "Box"]);
        assert_eq!((std::fs::read_to_string(&mine[0]).unwrap(), std::fs::read_to_string(mine[1].join("deep").join("b.txt")).unwrap()), ("one".into(), "two".into()));
        assert_ne!(again[0], mine[0], "each drop has a folder of its own");
        assert!(second_names(&[PathBuf::from(r"C:\Windows\win.ini")], &temp).is_none(), "from elsewhere: as it is");
        assert!(second_names(std::slice::from_ref(&temp), &temp).is_none(), "the temp folder does not go into itself");
        assert!(second_names(&[theirs.join("a.txt")], &temp).is_none(), "gone already");
        // They stay while somebody works with them, and no longer.
        lock(&KEPT).push((dir.clone(), 0));
        let texts: Vec<String> = mine.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let (one, two) = (using(&texts[..1]), using(&texts));
        drop(one);
        assert!(mine[0].exists());
        drop(two);
        assert!(!dir.exists() && again[0].exists());
        drop(using(&[again[0].to_string_lossy().into_owned()]));
        assert!(again[0].exists(), "nobody said that these are to go");
        std::fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn two_dropped_files_with_one_name_both_arrive() {
        let temp = std::env::temp_dir().join(format!("mac_into_pc-names-test-{}", std::process::id()));
        for (dir, text) in [("a", "first"), ("b", "second")] {
            std::fs::create_dir_all(temp.join(dir)).unwrap();
            std::fs::write(temp.join(dir).join("x.txt"), text).unwrap();
        }
        let (a, b) = (temp.join("a").join("x.txt"), temp.join("b").join("x.txt"));
        let (_, mine) = second_names(&[a.clone(), b.clone(), PathBuf::from(a.to_string_lossy().to_uppercase())], &temp).unwrap();
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        assert_eq!(mine.iter().map(|p| read(p)).collect::<Vec<_>>(), ["first", "second"], "and the one that is named twice comes once");
        assert_eq!((read(&a), read(&b)), ("first".into(), "second".into()), "nothing was written over");
        std::fs::write(temp.join("c.txt"), "third").unwrap();
        assert!(link(&temp.join("c.txt"), &mine[0]).is_err());
        assert_eq!(read(&a), "first");
        std::fs::remove_dir_all(&temp).unwrap();
    }

    #[test]
    fn what_an_old_run_left_goes_and_what_a_running_one_needs_stays() {
        let base = std::env::temp_dir().join(format!("mac_into_pc-tidy-test-{}", std::process::id()));
        let (old, mine, other) = (base.join("4294967292-0"), base.join(format!("{}-7", std::process::id())), base.join("something"));
        for d in [&old, &mine, &other] { std::fs::create_dir_all(d.join("0")).unwrap(); }
        tidy(&base);
        assert_eq!((old.exists(), mine.exists(), other.exists()), (false, true, true));
        std::fs::remove_dir_all(&base).unwrap();
    }
}
