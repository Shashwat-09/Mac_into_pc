//! The desktops of Windows, for the strip of Mission Control.
//!
//! Which ones there are stands in the registry, and IVirtualDesktopManager says on which of them a window lies: both are open to
//! every program. To go to another one or to add one Windows has only its keys, so those are pressed.
use serde::{Deserialize, Serialize};
use std::{sync::mpsc::channel, time::Duration};
use vt_win::{thumbs, Rect};
use windows::core::{BOOL, GUID, HSTRING};
use windows::Win32::Foundation::{ERROR_SUCCESS, HWND, LPARAM};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWM_CLOAKED_SHELL};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_ALL, COINIT_MULTITHREADED};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_BINARY, RRF_RT_REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MapVirtualKeyW, SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP,
    MAPVK_VK_TO_VSC, VIRTUAL_KEY, VK_CONTROL, VK_D, VK_LEFT, VK_LWIN, VK_RIGHT,
};
use windows::Win32::UI::Shell::{IVirtualDesktopManager, VirtualDesktopManager};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowLongPtrW, GetWindowTextLengthW, IsIconic, IsWindowVisible, GWL_EXSTYLE, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
};

const KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";
/// Explorer answers for each window. When it hangs the strip shows the other desktops without their windows.
const PATIENCE: Duration = Duration::from_millis(400);
/// More pictures than this do not fit side by side.
pub const MOST: usize = 24;

/// A window on another desktop, css px of the screen.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Mini { pub hwnd: i64, pub x: f64, pub y: f64, pub w: f64, pub h: f64 }

/// `now`: the one that is on the screen; its windows are those of Mission Control itself, so its list is empty.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Desk { pub id: String, pub name: String, pub now: bool, pub windows: Vec<Mini> }

/// What to do once Mission Control is off the screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Go {
    /// So many desktops to the right, or to the left when negative.
    Steps(i32),
    New,
}

// ---------- what there is ----------
fn ids(bytes: &[u8]) -> Vec<GUID> {
    bytes.as_chunks::<16>().0.iter().map(|b| {
        let mut end = [0u8; 8];
        end.copy_from_slice(&b[8..]);
        GUID { data1: u32::from_le_bytes([b[0], b[1], b[2], b[3]]), data2: u16::from_le_bytes([b[4], b[5]]), data3: u16::from_le_bytes([b[6], b[7]]), data4: end }
    }).collect()
}

/// `given`: the name the user gave it. One desktop is always there, also when Windows has written nothing yet.
fn list(all: &[GUID], now: Option<GUID>, given: impl Fn(&GUID) -> Option<String>) -> Vec<Desk> {
    let at = now.and_then(|n| all.iter().position(|g| *g == n));
    let Some(at) = at else { return vec![Desk { id: String::new(), name: "Desktop 1".into(), now: true, windows: vec![] }] };
    let name = |i: usize, g: &GUID| given(g).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("Desktop {}", i + 1));
    all.iter().take(MOST).enumerate().map(|(i, g)| Desk { id: format!("{g:?}"), name: name(i, g), now: i == at, windows: vec![] }).collect()
}

fn binary(value: &str) -> Vec<u8> {
    let (key, value) = (HSTRING::from(KEY), HSTRING::from(value));
    let mut size = 0;
    let ask = |to: Option<*mut core::ffi::c_void>, size: &mut u32| unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, &value, RRF_RT_REG_BINARY, None, to, Some(size)) };
    if ask(None, &mut size) != ERROR_SUCCESS || size > 16 * 1024 { return Vec::new(); }
    let mut bytes = vec![0u8; size as usize];
    if ask(Some(bytes.as_mut_ptr().cast()), &mut size) != ERROR_SUCCESS { return Vec::new(); }
    bytes.truncate(size as usize);
    bytes
}

fn given_name(g: &GUID) -> Option<String> {
    let mut text = [0u16; 256];
    let mut size = size_of_val(&text) as u32;
    let key = HSTRING::from(format!("{KEY}\\Desktops\\{{{g:?}}}"));
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, &key, windows::core::w!("Name"), RRF_RT_REG_SZ, None, Some(text.as_mut_ptr().cast()), Some(&mut size)) };
    (read == ERROR_SUCCESS).then(|| String::from_utf16_lossy(text.split(|c| *c == 0).next().unwrap_or_default()))
}

/// All desktops from left to right, and what lies on those that are not on the screen. `m`, `k`: the primary monitor and its scale.
pub fn read(m: Rect, k: f64) -> Vec<Desk> {
    let mut desks = list(&ids(&binary("VirtualDesktopIDs")), ids(&binary("CurrentVirtualDesktop")).first().copied(), given_name);
    if desks.len() < 2 { return desks; }
    let (tx, rx) = channel();
    let begun = std::thread::Builder::new().name("mac_into_pc desktops".into()).spawn(move || { let _ = tx.send(elsewhere()); }).is_ok();
    for (hwnd, desk, r) in if begun { rx.recv_timeout(PATIENCE).unwrap_or_default() } else { Vec::new() } {
        let id = format!("{desk:?}");
        let Some(d) = desks.iter_mut().find(|d| !d.now && d.id == id) else { continue };
        let css = |v: i32| v as f64 / k;
        d.windows.push(Mini { hwnd, x: css(r.x - m.x), y: css(r.y - m.y), w: css(r.w), h: css(r.h) });
    }
    desks
}

unsafe extern "system" fn collect(h: HWND, to: LPARAM) -> BOOL {
    // SAFETY: `to` is the list below, which outlives the call.
    (*(to.0 as *mut Vec<HWND>)).push(h);
    true.into()
}

/// Windows that Windows itself keeps hidden because they lie on another desktop, front to back.
fn elsewhere() -> Vec<(i64, GUID, Rect)> {
    let ours = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let found = (|| {
        let manager: IVirtualDesktopManager = unsafe { CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL) }.ok()?;
        let mut all: Vec<HWND> = Vec::with_capacity(512);
        let _ = unsafe { EnumWindows(Some(collect), LPARAM((&raw mut all) as isize)) };
        let there = |h: HWND| {
            let mut cloaked = 0u32;
            let read = unsafe { DwmGetWindowAttribute(h, DWMWA_CLOAKED, (&raw mut cloaked).cast(), size_of::<u32>() as u32) };
            if read.is_err() || cloaked & DWM_CLOAKED_SHELL == 0 { return None; }
            let ex = unsafe { GetWindowLongPtrW(h, GWL_EXSTYLE) } as u32;
            if ex & (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) != 0 { return None; }
            if !unsafe { IsWindowVisible(h) }.as_bool() || unsafe { IsIconic(h) }.as_bool() || unsafe { GetWindowTextLengthW(h) } == 0 { return None; }
            let raw = h.0 as i64;
            if !thumbs::on_primary(raw) { return None; }
            // Sleeping apps from the store are hidden too. They lie on no desktop.
            let desk = unsafe { manager.GetWindowDesktopId(h) }.ok().filter(|g| *g != GUID::zeroed())?;
            Some((raw, desk, thumbs::frame(raw)?))
        };
        Some(all.into_iter().filter_map(there).collect())
    })();
    if ours { unsafe { CoUninitialize() } }
    found.unwrap_or_default()
}

// ---------- going there ----------
/// One combination after the other: all keys down in this order, up in the other.
fn combinations(go: Go) -> Vec<[VIRTUAL_KEY; 3]> {
    match go {
        Go::New => vec![[VK_LWIN, VK_CONTROL, VK_D]],
        Go::Steps(n) => vec![[VK_LWIN, VK_CONTROL, if n < 0 { VK_LEFT } else { VK_RIGHT }]; (n.unsigned_abs() as usize).min(MOST)],
    }
}

fn input(key: VIRTUAL_KEY, down: bool) -> INPUT {
    let mut flags = if down { KEYBD_EVENT_FLAGS(0) } else { KEYEVENTF_KEYUP };
    if matches!(key, VK_LEFT | VK_RIGHT | VK_LWIN) { flags |= KEYEVENTF_EXTENDEDKEY; }
    let scan = unsafe { MapVirtualKeyW(key.0 as u32, MAPVK_VK_TO_VSC) } as u16;
    INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, ..Default::default() } } }
}

/// Off the thread of Mission Control: Windows needs a moment between two desktops.
pub fn go(go: Go) -> Result<(), String> {
    for keys in combinations(go) {
        let all: Vec<INPUT> = keys.iter().map(|k| input(*k, true)).chain(keys.iter().rev().map(|k| input(*k, false))).collect();
        let sent = unsafe { SendInput(&all, size_of::<INPUT>() as i32) } as usize;
        if sent != all.len() {
            if sent > 0 { unsafe { SendInput(&all[keys.len()..], size_of::<INPUT>() as i32) }; } // no key may stay down
            return Err("Windows did not let Mac_into_pc change the desktop.".into());
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Ok(())
}

/// Lays a window on another desktop. Windows lets a program do that with its own windows only.
pub fn carry(hwnd: i64, id: &str) -> Result<(), String> {
    let desk = ids(&binary("VirtualDesktopIDs")).into_iter().find(|g| format!("{g:?}") == id).ok_or("That desktop is no longer there.")?;
    let ours = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let done = (|| unsafe {
        let manager: IVirtualDesktopManager = CoCreateInstance(&VirtualDesktopManager, None, CLSCTX_ALL)?;
        manager.MoveWindowToDesktop(HWND(hwnd as _), &desk)
    })();
    if ours { unsafe { CoUninitialize() } }
    done.map_err(|_| "Windows keeps that window on its desktop.".into())
}

/// How far it is from the desktop on the screen to this one. None: there is no such desktop.
pub fn steps(desks: &[Desk], id: &str) -> Option<i32> {
    let (now, to) = (desks.iter().position(|d| d.now)?, desks.iter().position(|d| d.id == id)?);
    Some(to as i32 - now as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> Vec<GUID> { ids(&(0..48).collect::<Vec<u8>>()) }

    #[test]
    fn the_numbers_of_the_registry_are_read_as_windows_writes_them() {
        let all = three();
        assert_eq!(all.len(), 3);
        assert_eq!(format!("{:?}", all[0]), "03020100-0504-0706-0809-0A0B0C0D0E0F");
        assert!(ids(&[1, 2, 3]).is_empty() && ids(&[0; 17]).len() == 1, "half a number is none");
    }

    #[test]
    fn names_places_and_the_one_on_the_screen() {
        let all = three();
        let desks = list(&all, Some(all[1]), |g| match *g { g if g == all[2] => Some("Drawings".into()), g if g == all[0] => Some("  ".into()), _ => None });
        assert_eq!(desks.iter().map(|d| (d.name.as_str(), d.now)).collect::<Vec<_>>(), [("Desktop 1", false), ("Desktop 2", true), ("Drawings", false)]);
        assert_eq!((steps(&desks, &desks[0].id), steps(&desks, &desks[1].id), steps(&desks, &desks[2].id), steps(&desks, "x")), (Some(-1), Some(0), Some(1), None));
    }

    #[test]
    fn there_is_always_one_desktop() {
        for (all, now) in [(vec![], None), (three(), None), (three(), Some(GUID::zeroed()))] {
            let desks = list(&all, now, |_| None);
            assert_eq!((desks.len(), desks[0].now, desks[0].name.as_str()), (1, true, "Desktop 1"));
        }
        assert_eq!(list(&[three(), vec![GUID::from_u128(9); 40]].concat(), Some(three()[0]), |_| None).len(), MOST);
    }

    #[test]
    fn the_keys_of_windows() {
        assert_eq!(combinations(Go::New), [[VK_LWIN, VK_CONTROL, VK_D]]);
        assert_eq!(combinations(Go::Steps(-2)), [[VK_LWIN, VK_CONTROL, VK_LEFT]; 2]);
        assert_eq!(combinations(Go::Steps(1)), [[VK_LWIN, VK_CONTROL, VK_RIGHT]]);
        assert!(combinations(Go::Steps(0)).is_empty() && combinations(Go::Steps(i32::MIN)).len() == MOST);
    }

    #[test]
    fn a_window_goes_only_to_a_desktop_that_is_there() {
        assert_eq!(carry(0, "x"), Err("That desktop is no longer there.".into()));
    }

    /// Only reads. What comes out depends on the PC.
    #[test]
    fn this_pc_has_a_desktop() {
        let desks = read(Rect { x: 0, y: 0, w: 1920, h: 1080 }, 1.5);
        assert_eq!(desks.iter().filter(|d| d.now).count(), 1);
    }
}
