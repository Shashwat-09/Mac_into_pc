//! The side of the Finder: favourites, cloud folders, drives.
use crate::com::with_com;
use crate::folder::{dir_name, space, text, APPS, COMPUTER, RECENTS};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{GUID, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Registry::{
    RegCloseKey, RegEnumKeyExW, RegEnumValueW, RegGetValueW, RegOpenKeyExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RRF_RT_REG_SZ,
};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos, SHGetKnownFolderPath,
    SHLoadIndirectString, KF_FLAG_DONT_VERIFY,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Place {
    pub name: String,
    pub path: String,
    /// Sign: "recents" | "apps" | "desktop" | "documents" | "downloads" | "pictures" | "music" | "videos" | "home" | "cloud" | "drive" | "usb" | "network" | "computer" | "trash" | "folder"
    pub sign: String,
    pub eject: bool,
    pub free: Option<u64>,
    pub total: Option<u64>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Places { pub favourites: Vec<Place>, pub cloud: Vec<Place>, pub drives: Vec<Place> }

pub fn places() -> Places {
    let mut drives = drives();
    drives.push(place("This PC", COMPUTER, "computer"));
    Places { favourites: favourites(), cloud: cloud(), drives }
}

fn place(name: &str, path: &str, sign: &str) -> Place { Place { name: name.into(), path: path.into(), sign: sign.into(), eject: false, free: None, total: None } }

/// Where Windows has a folder of the user now: OneDrive and the user may have moved it.
pub(crate) fn known(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None).ok()?;
        let path = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        path.filter(|p| !p.is_empty()).map(PathBuf::from)
    }
}

fn favourites() -> Vec<Place> {
    let mut all = vec![place("Recents", RECENTS, "recents"), place("Applications", APPS, "apps")];
    let folders = [
        ("Desktop", FOLDERID_Desktop, "desktop"), ("Documents", FOLDERID_Documents, "documents"), ("Downloads", FOLDERID_Downloads, "downloads"),
        ("Pictures", FOLDERID_Pictures, "pictures"), ("Music", FOLDERID_Music, "music"), ("Movies", FOLDERID_Videos, "videos"),
    ];
    all.extend(folders.iter().filter_map(|(name, id, sign)| known(id).filter(|p| p.is_dir()).map(|p| place(name, &text(&p), sign))));
    if let Some(home) = known(&FOLDERID_Profile) {
        all.push(place(&home.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "Home".into()), &text(&home), "home"));
    }
    all
}

// ---------- cloud ----------
/// OneDrive, iCloud, Dropbox and others tell Windows about their folders.
fn cloud() -> Vec<Place> {
    let named = ["OneDrive", "OneDriveCommercial", "OneDriveConsumer"].iter().filter_map(std::env::var_os).map(|p| (None, PathBuf::from(p)));
    once(sync_roots().into_iter().chain(named)).into_iter().filter(|(_, p)| p.is_dir())
        .map(|(name, p)| place(&name.unwrap_or_else(|| with_com(|| Some(dir_name(&p))).unwrap_or_else(|| text(&p))), &text(&p), "cloud")).collect()
}

/// Every folder once, whatever the case of its letters.
fn once(all: impl Iterator<Item = (Option<String>, PathBuf)>) -> Vec<(Option<String>, PathBuf)> {
    let mut seen = HashSet::new();
    all.filter(|(_, p)| !p.as_os_str().is_empty() && seen.insert(text(p).trim_end_matches('\\').to_lowercase())).collect()
}

struct Key(HKEY);
impl Key {
    fn open(under: HKEY, path: &str) -> Option<Key> {
        let mut key = HKEY::default();
        (unsafe { RegOpenKeyExW(under, &HSTRING::from(path), None, KEY_READ, &mut key) } == ERROR_SUCCESS).then(|| Key(key))
    }
    fn keys(&self) -> Vec<String> {
        (0..256).map_while(|i| {
            let (mut name, mut n) = ([0u16; 256], 256);
            (unsafe { RegEnumKeyExW(self.0, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) } == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&name[..n as usize]))
        }).collect()
    }
    fn values(&self) -> Vec<String> {
        (0..256).map_while(|i| {
            let (mut name, mut n) = (vec![0u16; 16384], 16384);
            (unsafe { RegEnumValueW(self.0, i, Some(PWSTR(name.as_mut_ptr())), &mut n, None, None, None, None) } == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&name[..n as usize]))
        }).collect()
    }
    fn text(&self, value: &str) -> Option<String> {
        let (mut b, mut n) = ([0u16; 2048], 4096);
        (unsafe { RegGetValueW(self.0, PCWSTR::null(), &HSTRING::from(value), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) } == ERROR_SUCCESS)
            .then(|| String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])).filter(|s| !s.is_empty())
    }
}
impl Drop for Key {
    fn drop(&mut self) { let _ = unsafe { RegCloseKey(self.0) }; }
}

fn sync_roots() -> Vec<(Option<String>, PathBuf)> {
    let Some(all) = Key::open(HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\SyncRootManager") else { return Vec::new() };
    all.keys().iter().filter_map(|id| {
        let one = Key::open(all.0, id)?;
        let name = one.text("DisplayNameResource").and_then(|n| if n.starts_with('@') { resource(&n) } else { Some(n) });
        let users = Key::open(one.0, "UserSyncRoots")?;
        Some(users.values().iter().filter_map(|sid| users.text(sid)).map(|p| (name.clone(), PathBuf::from(p))).collect::<Vec<_>>())
    }).flatten().collect()
}

/// "@{package?ms-resource://...}" and "@some.dll,-101".
fn resource(name: &str) -> Option<String> {
    let mut b = [0u16; 256];
    unsafe { SHLoadIndirectString(&HSTRING::from(name), &mut b, None) }.ok()?;
    Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?])).filter(|s| !s.is_empty() && !s.starts_with('@'))
}

// ---------- drives ----------
const REMOVABLE: u32 = 2;
const FIXED: u32 = 3;
pub(crate) const REMOTE: u32 = 4;
const DISC: u32 = 5;
const RAM: u32 = 6;
/// A sleeping disk may need longer, but the side of the window does not wait for it.
const DRIVE_TIME: Duration = Duration::from_millis(1500);
/// Drives that somebody still waits for: asking them again would only cost another thread.
static STUCK: Mutex<Vec<u8>> = Mutex::new(Vec::new());
fn stuck() -> MutexGuard<'static, Vec<u8>> { STUCK.lock().unwrap_or_else(|e| e.into_inner()) }

/// Every drive that has something in it. One that does not answer is listed without its size.
pub(crate) fn drives() -> Vec<Place> {
    let mask = unsafe { GetLogicalDrives() };
    let all: Vec<(u8, u32)> = (0..26u8).filter(|n| mask & (1 << n) != 0)
        .map(|n| (b'A' + n, unsafe { GetDriveTypeW(&HSTRING::from(root(b'A' + n))) }))
        .filter(|(_, kind)| (REMOVABLE..=RAM).contains(kind)).collect();
    let (tx, rx) = mpsc::channel();
    let mut waiting = 0;
    for &(letter, kind) in &all {
        {
            let mut stuck = stuck();
            if stuck.contains(&letter) { continue; }
            stuck.push(letter);
        }
        let tx = tx.clone();
        let started = std::thread::Builder::new().name("mac_into_pc drive".into()).spawn(move || {
            let answer = std::panic::catch_unwind(|| drive(letter, kind)).ok().flatten();
            stuck().retain(|l| *l != letter);
            let _ = tx.send((letter, answer));
        });
        if started.is_ok() { waiting += 1; } else { stuck().retain(|l| *l != letter); }
    }
    let until = Instant::now() + DRIVE_TIME;
    let mut answers = Vec::new();
    while answers.len() < waiting {
        match rx.recv_timeout(until.saturating_duration_since(Instant::now())) { Ok(a) => answers.push(a), Err(_) => break }
    }
    all.iter().filter_map(|&(letter, kind)| match answers.iter().find(|a| a.0 == letter) {
        Some((_, answer)) => answer.clone(),
        None => Some(Place { eject: can_eject(kind), ..place(&format!("{} ({}:)", if kind == REMOTE { "Network drive" } else { "Drive" }, letter as char), &root(letter), sign(kind)) }),
    }).collect()
}

fn root(letter: u8) -> String { format!("{}:\\", letter as char) }
fn sign(kind: u32) -> &'static str { match kind { REMOVABLE | DISC => "usb", REMOTE => "network", _ => "drive" } }
fn can_eject(kind: u32) -> bool { kind == REMOVABLE || kind == DISC }

/// None for a card reader or disc drive with nothing in it.
fn drive(letter: u8, kind: u32) -> Option<Place> {
    let path = root(letter);
    let room = space(Path::new(&path));
    if room.is_none() && kind != REMOTE && kind != FIXED { return None; }
    let name = with_com(|| Some(dir_name(Path::new(&path))))?;
    Some(Place { eject: can_eject(kind), free: room.map(|r| r.0), total: room.map(|r| r.1), ..place(&name, &path, sign(kind)) })
}
/// How a drive is written: "NTFS", "exFAT".
pub(crate) fn format_of(root: &Path) -> Option<String> {
    let mut b = [0u16; 64];
    unsafe { GetVolumeInformationW(&HSTRING::from(root), None, None, None, None, Some(&mut b)) }.ok()?;
    Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]))
}
/// Whether this is the root of a drive that can be ejected.
pub(crate) fn is_ejectable(path: &Path) -> bool { path.parent().is_none() && can_eject(unsafe { GetDriveTypeW(&HSTRING::from(path)) }) }

#[cfg(test)]
mod tests {
    use super::*;

    /// Reads names and places only, and prints numbers only.
    #[test]
    fn places_of_this_pc() {
        let start = Instant::now();
        let p = places();
        println!("{} favourites, {} cloud, {} drives in {:?}", p.favourites.len(), p.cloud.len(), p.drives.len(), start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(4));
        assert_eq!((p.favourites[0].sign.as_str(), p.favourites[1].sign.as_str()), ("recents", "apps"));
        assert!(p.favourites.iter().any(|f| f.sign == "home") && p.favourites[2..].iter().all(|f| Path::new(&f.path).is_dir()));
        let letter = std::env::var("SystemDrive").unwrap();
        let system = p.drives.iter().find(|d| d.path.eq_ignore_ascii_case(&format!("{letter}\\"))).unwrap();
        assert!(system.name.contains(&letter), "{}", system.name);
        assert!(system.sign == "drive" && !system.eject && system.free > Some(0) && system.total > system.free);
        assert_eq!(p.drives.last().map(|d| d.sign.as_str()), Some("computer"));
        assert!(!is_ejectable(Path::new(&system.path)));
    }

    #[test]
    fn a_cloud_folder_is_listed_once() {
        let named = |n: Option<&str>, p: &str| (n.map(str::to_string), PathBuf::from(p));
        let all = [named(Some("OneDrive"), "C:\\Users\\Sam\\OneDrive"), named(None, "c:\\users\\sam\\onedrive\\"), named(None, ""), named(None, "D:\\Box")];
        assert_eq!(once(all.into_iter()), [named(Some("OneDrive"), "C:\\Users\\Sam\\OneDrive"), named(None, "D:\\Box")]);
    }
}
