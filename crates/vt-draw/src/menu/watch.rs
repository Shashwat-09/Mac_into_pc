//! What a menu must know from outside of its window, without taking the focus: presses elsewhere, keys, and another program in front. For that
//! it listens to mouse and keyboard while it is open, on a thread that does nothing else: Windows waits for it with every move of the mouse.
use super::sheet::Msg;
use crate::window::{fault, now};
use crate::Sheet;
use std::cell::RefCell;
use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::HiDpi::{SetThreadDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, GetKeyboardLayout, MapVirtualKeyExW, MAPVK_VK_TO_CHAR, VK_CONTROL, VK_LBUTTON, VK_LWIN, VK_MENU, VK_RBUTTON, VK_RWIN};
use windows::Win32::UI::WindowsAndMessaging::*;

type Boxes = Arc<Mutex<Vec<(i32, i32, i32, i32)>>>;
pub struct Watch { thread: u32, boxes: Boxes, heard: Arc<AtomicU32> }
struct Ear { to: Sheet<Msg>, boxes: Boxes, heard: Arc<AtomicU32>, sent: u32, when: f64, taken: HashSet<u32>, held: bool }
thread_local! { static EAR: RefCell<Option<Ear>> = const { RefCell::new(None) }; }

impl Watch {
    pub fn start(to: Sheet<Msg>, boxes: Vec<(i32, i32, i32, i32)>) -> Option<Watch> {
        let (boxes, heard, (tell, told)) = (Arc::new(Mutex::new(boxes)), Arc::new(AtomicU32::new(0)), mpsc::sync_channel(1));
        let ear = Ear { to, boxes: boxes.clone(), heard: heard.clone(), sent: 0, when: 0., taken: HashSet::new(), held: false };
        std::thread::Builder::new().name("VtMenuWatch".into()).spawn(move || listen(ear, tell)).ok()?;
        Some(Watch { thread: told.recv().ok()?, boxes, heard })
    }
    /// Where the menu is now, in pixels of the screen: a press there is not elsewhere.
    pub fn boxes(&self, b: Vec<(i32, i32, i32, i32)>) { *self.boxes.lock().unwrap_or_else(|e| e.into_inner()) = b; }
    /// A key has arrived.
    pub fn heard(&self) { self.heard.fetch_add(1, SeqCst); }
}
impl Drop for Watch { fn drop(&mut self) { unsafe { let _ = PostThreadMessageW(self.thread, WM_QUIT, WPARAM(0), LPARAM(0)); } } }

fn listen(mut ear: Ear, tell: mpsc::SyncSender<u32>) {
    unsafe {
        SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let mut m = MSG::default();
        let _ = PeekMessageW(&mut m, None, 0, 0, PM_NOREMOVE); // now messages can come
        ear.held = GetAsyncKeyState(VK_LBUTTON.0 as i32) < 0 || GetAsyncKeyState(VK_RBUTTON.0 as i32) < 0;
        EAR.with(|e| *e.borrow_mut() = Some(ear));
        let hooks = [SetWindowsHookExW(WH_MOUSE_LL, Some(mouse), None, 0), SetWindowsHookExW(WH_KEYBOARD_LL, Some(keys), None, 0)];
        if hooks.iter().any(|h| h.is_err()) { fault("a menu does not hear all keys and presses"); }
        let front = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(other), 0, 0, WINEVENT_OUTOFCONTEXT);
        let _ = tell.send(GetCurrentThreadId());
        while GetMessageW(&mut m, None, 0, 0).0 > 0 { DispatchMessageW(&m); }
        for h in hooks.into_iter().flatten() { let _ = UnhookWindowsHookEx(h); }
        let _ = UnhookWinEvent(front);
        EAR.with(|e| e.borrow_mut().take());
    }
}
fn with<T>(f: impl FnOnce(&mut Ear) -> T) -> Option<T> { EAR.with(|e| e.try_borrow_mut().ok()?.as_mut().map(f)) }

/// Never keeps anything of the mouse from the others: the press that closes a menu also does what it does there.
unsafe extern "system" fn mouse(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let p = (*(l.0 as *const MSLLHOOKSTRUCT)).pt;
        with(|e| match w.0 as u32 {
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN => {
                let inside = e.boxes.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|b| p.x >= b.0 && p.y >= b.1 && p.x < b.2 && p.y < b.3);
                if !inside { e.to.send(Msg::Elsewhere); }
            }
            WM_MOUSEMOVE if e.held => e.to.send(Msg::Over(p.x, p.y)),
            WM_LBUTTONUP | WM_RBUTTONUP if e.held => { e.held = false; e.to.send(Msg::Let(p.x, p.y)); }
            _ => {}
        });
    }
    CallNextHookEx(None, code, w, l)
}
unsafe extern "system" fn keys(code: i32, w: WPARAM, l: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let vk = (*(l.0 as *const KBDLLHOOKSTRUCT)).vkCode;
        if with(|e| e.key(vk, matches!(w.0 as u32, WM_KEYDOWN | WM_SYSKEYDOWN))) == Some(true) { return LRESULT(1); }
    }
    CallNextHookEx(None, code, w, l)
}
impl Ear {
    /// True: the key was for the menu and nobody else gets it.
    fn key(&mut self, vk: u32, down: bool) -> bool {
        if !down { return self.taken.remove(&vk); }
        let held = |k: u16| unsafe { GetAsyncKeyState(k as i32) < 0 };
        // Ctrl+C, Alt+Tab and the like are for the others.
        if [VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].iter().any(|k| held(k.0)) { return false; }
        let word = matches!(vk, 0x30..=0x39 | 0x41..=0x5A | 0x60..=0x69 | 0xBA..=0xC0 | 0xDB..=0xDF);
        if !word && !matches!(vk, 9 | 13 | 27 | 32 | 35..=40) { return false; }
        // A menu that does not answer must not take the keyboard away.
        if self.sent != self.heard.load(SeqCst) && now() - self.when > 1000. { return false; }
        if self.sent == self.heard.load(SeqCst) { self.when = now(); }
        self.sent = self.sent.wrapping_add(1);
        self.taken.insert(vk);
        let letter = if word { unsafe { let front = GetWindowThreadProcessId(GetForegroundWindow(), None); char::from_u32(MapVirtualKeyExW(vk, MAPVK_VK_TO_CHAR, Some(GetKeyboardLayout(front))) & 0xffff).filter(|c| !c.is_control()) } } else { None };
        self.to.send(Msg::Key { vk: vk as u16, letter });
        true
    }
}
/// Another program came to the front.
unsafe extern "system" fn other(_: HWINEVENTHOOK, _: u32, h: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut pid = 0;
    GetWindowThreadProcessId(h, Some(&mut pid));
    if pid != GetCurrentProcessId() { with(|e| e.to.send(Msg::Elsewhere)); }
}
