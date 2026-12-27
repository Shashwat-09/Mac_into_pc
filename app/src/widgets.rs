//! Widgets: which there are and where they stand, the reminders, and what their pages cannot ask for themselves. The pages draw them.
//! What happens to the window of the desktop meanwhile is in desktop.rs.
use crate::{commands::run, desktop, state::{lock, log, AppState}};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    io::{ErrorKind, Write},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{mpsc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{AppHandle, Emitter, Manager};
use vt_win::Rect;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_SYSTEM};
use windows::Win32::UI::Shell::FOLDERID_Pictures;
use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetClassNameW, GetWindowLongPtrW, GetWindowRect, IsIconic, IsWindowVisible, GWL_EXSTYLE, WS_EX_TOPMOST};

/// `size`: s | m | l. `place`: desk | side. `x`, `y`: board units (90 css px) from the upper left corner, only for the desktop.
/// `opt`: what the kind keeps for itself, such as the city of a clock or the words of a note.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
pub struct Item { pub id: String, pub kind: String, pub size: String, pub place: String, pub x: i32, pub y: i32, #[serde(default)] pub opt: Value }
/// `done`: 0, or the unix time it was ticked off.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Reminder { pub id: String, pub text: String, #[serde(default)] pub done: i64 }
/// `others`: places of gadgets of other programs on the desktop, css px of the primary monitor. `id`: what the wish was about.
#[derive(Debug, Clone, Default, Serialize)]
pub struct State { pub items: Vec<Item>, pub reminders: Vec<Reminder>, pub others: Vec<[f64; 4]>, #[serde(skip_serializing_if = "Option::is_none")] pub id: Option<String> }
/// put: `item` new (id "") or changed. remove, forget: `id`. order: `ids` of one place. remind: `reminder` new (id "") or changed.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Wish { pub what: String, pub item: Option<Item>, pub id: Option<String>, pub ids: Option<Vec<String>>, pub reminder: Option<Reminder> }
/// `kind`: headphones | mouse | keyboard | phone | pen | gamepad | other.
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Device { pub name: String, pub kind: String, pub percent: u8 }
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Disk { pub name: String, pub path: String, pub free: u64, pub total: u64 }
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Photos { pub folder: String, pub name: String, pub paths: Vec<String> }

// ---------- what is kept: widgets.json in the data folder ----------
const FILE: &str = "widgets.json";
const MOST: usize = 60;
const REMINDERS: usize = 300;
/// Letters of one reminder.
const WORDS: usize = 500;
/// Bytes of `opt`.
const ROOM: usize = 20 * 1024;
const FARTHEST: i32 = 500;
/// Ticked reminders stay this long, in seconds.
const MONTH: i64 = 30 * 24 * 3600;

/// `next`: the number of the next id. It only goes up, so that no id ever means something else.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Kept { items: Vec<Item>, reminders: Vec<Reminder>, next: u64 }

fn heavy(opt: &Value) -> bool { serde_json::to_vec(opt).map_or(true, |b| b.len() > ROOM) }
/// A kind that nobody knows stays: a newer version wrote it.
fn clean(mut i: Item) -> Result<Item, String> {
    let kind = (1..=40).contains(&i.kind.len()) && i.kind.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'));
    if !kind || !["s", "m", "l"].contains(&i.size.as_str()) || !["desk", "side"].contains(&i.place.as_str()) { return Err("This widget cannot be kept.".into()); }
    (i.x, i.y) = (i.x.clamp(0, FARTHEST), i.y.clamp(0, FARTHEST));
    if !i.opt.is_object() { i.opt = json!({}); }
    if heavy(&i.opt) { return Err("This is more than one widget can keep.".into()); }
    Ok(i)
}
/// One line of words. None: there are none.
fn worded(mut r: Reminder) -> Option<Reminder> {
    let text: String = r.text.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    r.text = text.trim().chars().take(WORDS).collect::<String>().trim_end().into();
    r.done = r.done.max(0);
    (!r.text.is_empty()).then_some(r)
}
/// The number in an id of ours. One that no counting could reach is somebody's joke.
fn number(id: &str) -> Option<u64> { id.strip_prefix(['w', 'r'])?.parse().ok().filter(|n| *n < 1 << 53) }

/// The file holds more than `k` could take from it: an entry that was refused, or a field without a name here.
fn beyond(bytes: &[u8], k: &Kept) -> bool {
    let Ok(Value::Object(v)) = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)) else { return false };
    let more = |list: &str, known: &[&str]| v.get(list).and_then(Value::as_array).is_some_and(|l| l.iter().any(|e| e.as_object().is_none_or(|e| e.keys().any(|key| !known.contains(&key.as_str())))));
    v.keys().any(|key| !["items", "reminders", "next"].contains(&key.as_str()))
        || more("items", &["id", "kind", "size", "place", "x", "y", "opt"]) || more("reminders", &["id", "text", "done"])
        || v.get("items").and_then(Value::as_array).is_some_and(|l| l.len() > k.items.len())
        || v.get("items").and_then(Value::as_array).is_some_and(|l| l.iter().zip(&k.items).any(|(old, new)| old.get("opt").is_some_and(|o| *o != new.opt)))
}

impl Kept {
    fn defaults() -> Kept {
        let mut n = 0;
        let mut item = |kind: &str, size: &str, place: &str, x, y| { n += 1; Item { id: format!("w{n}"), kind: kind.into(), size: size.into(), place: place.into(), x, y, opt: json!({}) } };
        let items = vec![
            item("calendar", "s", "desk", 0, 0), item("weather", "s", "desk", 2, 0), item("batteries", "m", "desk", 0, 2),
            item("calendar", "s", "side", 0, 0), item("clock", "s", "side", 0, 0), item("weather", "m", "side", 0, 0),
        ];
        Kept { items, reminders: Vec::new(), next: n + 1 }
    }

    /// None: this is no list of widgets. One entry that makes no sense only takes itself away.
    fn parse(bytes: &[u8], now: i64) -> Option<Kept> {
        let v: Value = serde_json::from_slice(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)).ok()?;
        let item = |v: &Value| {
            let mut i = Item::deserialize(v).ok()?;
            if heavy(&i.opt) { i.opt = Value::Null; }
            clean(i).ok()
        };
        let mut items: Vec<Item> = v.get("items")?.as_array()?.iter().filter_map(item).take(MOST).collect();
        let old = |r: &Reminder| r.done > 0 && now.saturating_sub(r.done) > MONTH;
        let list = v.get("reminders").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
        let mut reminders: Vec<Reminder> = list.iter().filter_map(|v| worded(Reminder::deserialize(v).ok()?)).filter(|r| !old(r)).take(REMINDERS).collect();
        let used = items.iter().map(|i| &i.id).chain(reminders.iter().map(|r| &r.id)).filter_map(|id| number(id)).max().map_or(1, |n| n + 1);
        let mut next = v.get("next").and_then(Value::as_u64).filter(|n| *n < 1 << 53).unwrap_or(1).max(used);
        let mut seen = HashSet::new();
        for (sign, id) in items.iter_mut().map(|i| ('w', &mut i.id)).chain(reminders.iter_mut().map(|r| ('r', &mut r.id))) {
            if id.is_empty() || id.len() > 40 || !seen.insert(id.clone()) { *id = fresh(&mut next, sign); }
        }
        Some(Kept { items, reminders, next })
    }

    /// An error: there is a file, and it cannot be read just now. Then nothing may be written over it.
    fn read(dir: &Path, now: i64) -> Result<Kept, String> {
        let file = dir.join(FILE);
        let bytes = match again(|| std::fs::read(&file)) {
            Ok(b) => b,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Kept::defaults()),
            Err(e) => { log(&format!("{FILE}: {e}")); return Err("The widgets could not be read. Try again.".into()); }
        };
        if let Some(k) = Kept::parse(&bytes, now) {
            // The next wish writes only what we know. What a newer version kept beyond that stays in a copy.
            if beyond(&bytes, &k) && again(|| std::fs::write(dir.join(format!("{FILE}.newer")), &bytes)).is_ok() { log(&format!("{FILE} holds things this version does not know; a copy is beside it as .newer")); }
            return Ok(k);
        }
        let bad = dir.join(format!("{FILE}.bad"));
        let kept = again(|| std::fs::rename(&file, &bad)).or_else(|_| std::fs::write(&bad, &bytes));
        log(&format!("{FILE} was broken, so the widgets start anew; {}", if kept.is_ok() { "the old file is beside it as .bad" } else { "the old file could not be kept" }));
        Ok(Kept::defaults())
    }

    fn write(&self, dir: &Path) -> Result<(), String> {
        let go = || -> std::io::Result<()> {
            let temp = dir.join(format!("{FILE}.tmp"));
            let mut f = std::fs::File::create(&temp)?;
            f.write_all(&serde_json::to_vec_pretty(self)?)?;
            f.sync_all()?;
            drop(f);
            std::fs::rename(&temp, dir.join(FILE))
        };
        again(go).map_err(|e| { log(&format!("{FILE}: {e}")); "The widgets could not be saved.".into() })
    }

    /// One wish. Gives the id it was about. After an error this list is to be thrown away.
    fn apply(&mut self, w: Wish) -> Result<Option<String>, String> {
        const NO: &str = "Widgets cannot do that.";
        match w.what.as_str() {
            "put" => {
                let mut item = clean(w.item.ok_or(NO)?)?;
                if item.id.is_empty() {
                    if self.items.len() >= MOST { return Err(format!("There is only room for {MOST} widgets.")); }
                    item.id = fresh(&mut self.next, 'w');
                    self.items.push(item.clone());
                } else {
                    // One that was removed meanwhile does not come back because its page still saves something.
                    *self.items.iter_mut().find(|i| i.id == item.id).ok_or("This widget is not there any more.")? = item.clone();
                }
                Ok(Some(item.id))
            }
            "remind" => {
                let mut r = worded(w.reminder.ok_or(NO)?).ok_or("A reminder needs some words.")?;
                if r.id.is_empty() {
                    if self.reminders.len() >= REMINDERS { return Err(format!("There is only room for {REMINDERS} reminders.")); }
                    r.id = fresh(&mut self.next, 'r');
                    self.reminders.push(r.clone());
                } else {
                    *self.reminders.iter_mut().find(|x| x.id == r.id).ok_or("This reminder is not there any more.")? = r.clone();
                }
                Ok(Some(r.id))
            }
            "remove" => { let id = w.id.ok_or(NO)?; self.items.retain(|i| i.id != id); Ok(Some(id)) }
            "forget" => { let id = w.id.ok_or(NO)?; self.reminders.retain(|r| r.id != id); Ok(Some(id)) }
            "order" => {
                // The places in the list that these have now, filled anew. Whatever was not named, such as one that just came, stays where it is.
                let mut seen = HashSet::new();
                let named: Vec<Item> = w.ids.ok_or(NO)?.iter().filter(|id| seen.insert(id.to_string())).filter_map(|id| self.items.iter().find(|i| i.id == *id).cloned()).collect();
                let ids: HashSet<String> = named.iter().map(|i| i.id.clone()).collect();
                for (slot, new) in self.items.iter_mut().filter(|i| ids.contains(&i.id)).zip(named) { *slot = new; }
                Ok(None)
            }
            _ => Err(NO.into()),
        }
    }
}
fn fresh(next: &mut u64, sign: char) -> String { *next += 1; format!("{sign}{}", *next - 1) }
/// Whoever looks through new files, a virus scanner for one, holds them for a moment.
fn again<T>(mut f: impl FnMut() -> std::io::Result<T>) -> std::io::Result<T> {
    let mut tries = 0;
    loop {
        match f() {
            Err(e) if tries < 6 && e.kind() != ErrorKind::NotFound => { tries += 1; std::thread::sleep(Duration::from_millis(10 << tries.min(4))); }
            done => return done,
        }
    }
}
fn now() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64) }

#[derive(Debug, Clone, Copy, PartialEq)]
struct Changed { items: bool, reminders: bool }
/// The list in memory, read once. Its lock is held while a wish is done and written, so none is lost and the file has the last one.
struct Store(Mutex<Option<Kept>>);
static KEPT: Store = Store(Mutex::new(None));
impl Store {
    fn look<T>(&self, dir: &Path, f: impl FnOnce(&Kept) -> T) -> Result<T, String> {
        let mut kept = lock(&self.0);
        if kept.is_none() { *kept = Some(Kept::read(dir, now())?); }
        kept.as_ref().map(f).ok_or_else(|| "The widgets could not be read. Try again.".into())
    }
    /// `tell` hears the new list, still under the lock: whoever listens gets the changes in their order.
    fn act<T>(&self, dir: &Path, w: Wish, tell: impl FnOnce(&Kept, Option<String>, Changed) -> T) -> Result<T, String> {
        let mut kept = lock(&self.0);
        let old = match kept.take() { Some(k) => k, None => Kept::read(dir, now())? };
        let mut new = old.clone();
        let done = new.apply(w).and_then(|id| {
            let changed = Changed { items: new.items != old.items, reminders: new.reminders != old.reminders };
            if changed.items || changed.reminders { new.write(dir)?; }
            Ok((id, changed))
        });
        let list = kept.insert(if done.is_ok() { new } else { old });
        done.map(|(id, changed)| tell(list, id, changed))
    }
}
fn state(k: &Kept, id: Option<String>) -> State { State { items: k.items.clone(), reminders: k.reminders.clone(), others: others(), id } }

/// Is there any on the desktop? For whoever has to look whether they can be seen.
pub fn on_desk(app: &AppHandle) -> bool { KEPT.look(&app.state::<AppState>().dir, |k| k.items.iter().any(|i| i.place == "desk")).unwrap_or(false) }

// ---------- gadgets of other programs ----------
/// Where Rainmeter shows something on the desktop. Only looked at. What it keeps on top of everything is no part of the desktop.
fn others() -> Vec<[f64; 4]> {
    unsafe extern "system" fn each(h: HWND, found: LPARAM) -> BOOL {
        let mut name = [0u16; 32];
        let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
        let mut r = RECT::default();
        let theirs = String::from_utf16_lossy(&name[..n]) == "RainmeterMeterWindow"
            && unsafe { IsWindowVisible(h).as_bool() && !IsIconic(h).as_bool() && GetWindowLongPtrW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 == 0 && GetWindowRect(h, &mut r).is_ok() };
        // SAFETY: the list below, for as long as EnumWindows runs.
        if theirs { unsafe { &mut *(found.0 as *mut Vec<Rect>) }.push(Rect { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top }); }
        true.into()
    }
    let mut found: Vec<Rect> = Vec::new();
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&raw mut found as isize)) };
    let (m, k) = vt_win::primary_monitor();
    found.into_iter().filter_map(|r| css(r, m, k)).take(200).collect()
}
/// Css px of this monitor. None when it is not on it.
fn css(r: Rect, m: Rect, k: f64) -> Option<[f64; 4]> {
    let on = r.w > 0 && r.h > 0 && r.x < m.x + m.w && r.x + r.w > m.x && r.y < m.y + m.h && r.y + r.h > m.y;
    on.then(|| [f64::from(r.x - m.x) / k, f64::from(r.y - m.y) / k, f64::from(r.w) / k, f64::from(r.h) / k])
}

// ---------- pictures of a folder ----------
const KINDS: [&str; 7] = ["jpg", "jpeg", "png", "webp", "bmp", "gif", "heic"];
/// Levels below the folder itself.
const DEEP: u32 = 3;
const PICTURES: usize = 500;
/// A walk through so many takes a third of a second; the time below stops it on a slow disk.
const LOOKED_AT: usize = 200_000;
/// The walk stops by itself after the first, and nobody waits for it longer than the second: a dead share answers after a minute.
const WALK: (Duration, Duration) = (Duration::from_millis(2500), Duration::from_millis(2900));
const UNREAD: &str = "This folder cannot be read.";

/// The newest pictures in and below it. What lies only in the cloud is left out: looking at it would fetch it.
fn walk(folder: &Path, until: Instant, most: usize) -> std::io::Result<Vec<PathBuf>> {
    let (mut found, mut looked): (Vec<(SystemTime, PathBuf)>, usize) = (Vec::new(), 0);
    std::fs::read_dir(folder)?; // the folder itself has to answer; what is below it need not
    let mut dirs = VecDeque::from([(folder.to_path_buf(), 0)]);
    'all: while let Some((dir, level)) = dirs.pop_front() {
        let Ok(entries) = std::fs::read_dir(dir) else { continue };
        for e in entries.flatten() {
            looked += 1;
            if looked > most || Instant::now() > until { break 'all; }
            // Both come with the list itself, nothing is opened for them. A link is neither file nor folder here.
            let (Ok(kind), Ok(m)) = (e.file_type(), e.metadata()) else { continue };
            let has = |bits: u32| m.file_attributes() & bits != 0;
            if kind.is_symlink() || has((FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | FILE_ATTRIBUTE_RECALL_ON_OPEN).0) { continue; }
            if kind.is_dir() {
                if level < DEEP { dirs.push_back((e.path(), level + 1)); }
            } else if !has((FILE_ATTRIBUTE_OFFLINE | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS).0) && e.path().extension().is_some_and(|x| KINDS.iter().any(|k| x.eq_ignore_ascii_case(k))) {
                found.push((m.modified().unwrap_or(UNIX_EPOCH), e.path()));
            }
        }
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.truncate(PICTURES);
    Ok(found.into_iter().map(|f| f.1).collect())
}

fn photos(folder: Option<String>) -> Result<Photos, String> {
    let folder = folder.filter(|f| !f.is_empty()).map(PathBuf::from).or_else(|| crate::dock::known_folder(&FOLDERID_Pictures)).filter(|f| f.is_absolute()).ok_or(UNREAD)?;
    let (tx, rx) = mpsc::channel();
    let at = folder.clone();
    std::thread::Builder::new().name("widget photos".into()).spawn(move || { let _ = tx.send(walk(&at, Instant::now() + WALK.0, LOOKED_AT)); }).map_err(|_| UNREAD)?;
    let paths = rx.recv_timeout(WALK.1).map_err(|_| UNREAD)?.map_err(|_| UNREAD)?;
    let text = |p: &Path| p.to_string_lossy().into_owned();
    Ok(Photos { name: folder.file_name().map_or_else(|| text(&folder), |n| n.to_string_lossy().into_owned()), folder: text(&folder), paths: paths.iter().map(|p| text(p)).collect() })
}

// ---------- commands ----------
#[tauri::command]
pub async fn widgets_get(app: AppHandle) -> Result<State, String> { run(move || KEPT.look(&app.state::<AppState>().dir, |k| state(k, None))).await }

/// Also sent to all pages: `widgets-changed` State, or `reminders-changed` Reminder[].
#[tauri::command]
pub async fn widgets_do(app: AppHandle, what: String, item: Option<Item>, id: Option<String>, ids: Option<Vec<String>>, reminder: Option<Reminder>) -> Result<State, String> {
    run(move || {
        let (new, changed) = KEPT.act(&app.state::<AppState>().dir, Wish { what, item, id, ids, reminder }, |k, id, changed| {
            let new = state(k, None);
            if changed.items { let _ = app.emit("widgets-changed", &new); }
            if changed.reminders { let _ = app.emit("reminders-changed", &new.reminders); }
            (State { id, ..new }, changed)
        })?;
        if changed.items { desktop::look_around(); } // the first one on the desktop came, or the last one went
        Ok(new)
    })
    .await
}

/// `place`: desk | side, which widgets are edited. Both on the page of the desktop, which hears `widgets-edit` {on, place}.
#[tauri::command]
pub async fn widgets_edit(_app: AppHandle, on: bool, place: Option<String>) -> Result<(), String> {
    run(move || {
        if !on { desktop::put_down(); return Ok(()); }
        desktop::lift(if place.as_deref() == Some("side") { "side" } else { "desk" })
    })
    .await
}

#[tauri::command]
pub async fn widget_devices() -> Result<Vec<Device>, String> {
    run(|| Ok(vt_system::devices::connected().into_iter().map(|d| Device { name: d.name, kind: d.kind.into(), percent: d.percent }).collect())).await
}
#[tauri::command]
pub async fn widget_disks() -> Result<Vec<Disk>, String> {
    run(|| Ok(vt_system::devices::disks().into_iter().map(|d| Disk { name: d.name, path: d.path, free: d.free, total: d.total }).collect())).await
}
/// Newest first. Without `folder`: the Pictures folder of the person.
#[tauri::command]
pub async fn widget_photos(folder: Option<String>) -> Result<Photos, String> { run(move || photos(folder)).await }

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::SeqCst};

    struct Dir(PathBuf);
    impl Dir {
        fn new(what: &str) -> Dir { let d = std::env::temp_dir().join(format!("vt-widgets-{what}-{}", std::process::id())); let _ = std::fs::remove_dir_all(&d); std::fs::create_dir_all(&d).unwrap(); Dir(d) }
        fn text(&self) -> String { std::fs::read_to_string(self.0.join(FILE)).unwrap() }
        fn put(&self, text: &str) { std::fs::write(self.0.join(FILE), text).unwrap(); }
    }
    impl Drop for Dir { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn item(id: &str, kind: &str, place: &str) -> Item { Item { id: id.into(), kind: kind.into(), size: "s".into(), place: place.into(), x: 0, y: 0, opt: json!({}) } }
    fn put(i: Item) -> Wish { Wish { what: "put".into(), item: Some(i), ..Wish::default() } }
    fn remind(id: &str, text: &str, done: i64) -> Wish { Wish { what: "remind".into(), reminder: Some(Reminder { id: id.into(), text: text.into(), done }), ..Wish::default() } }
    fn about(what: &str, id: &str) -> Wish { Wish { what: what.into(), id: Some(id.into()), ..Wish::default() } }
    fn ids(k: &Kept) -> Vec<&str> { k.items.iter().map(|i| i.id.as_str()).collect() }

    #[test]
    fn the_first_time_there_are_six() {
        let dir = Dir::new("first");
        let k = Kept::read(&dir.0, 0).unwrap();
        let at = |place| k.items.iter().filter(|i| i.place == place).map(|i| (i.kind.as_str(), i.size.as_str(), i.x, i.y)).collect::<Vec<_>>();
        assert_eq!(at("desk"), [("calendar", "s", 0, 0), ("weather", "s", 2, 0), ("batteries", "m", 0, 2)]);
        assert_eq!(at("side").iter().map(|i| (i.0, i.1)).collect::<Vec<_>>(), [("calendar", "s"), ("clock", "s"), ("weather", "m")]);
        assert_eq!((ids(&k), k.next), (vec!["w1", "w2", "w3", "w4", "w5", "w6"], 7));
        assert!(!dir.0.join(FILE).exists(), "looking writes nothing");
        k.write(&dir.0).unwrap();
        assert_eq!(Kept::read(&dir.0, 0).unwrap(), k);
        assert!(!dir.0.join("widgets.json.tmp").exists());
    }

    #[test]
    fn nonsense_goes_and_unknown_kinds_stay() {
        let long = "x".repeat(ROOM);
        let bad = [
            Item { size: "xl".into(), ..item("", "clock", "desk") }, Item { place: "wall".into(), ..item("", "clock", "desk") }, item("", "", "desk"), item("", &"k".repeat(41), "desk"),
            item("", "<b>", "desk"), Item { opt: json!({ "text": long }), ..item("", "notes", "desk") },
        ];
        for i in bad { let why = clean(i.clone()).unwrap_err(); assert!(why.ends_with('.') && why.len() < 91, "{i:?}"); }
        let far = clean(Item { x: -4, y: 9000, opt: json!([1]), ..item("w1", "hologram-2", "desk") }).unwrap();
        assert_eq!((far.x, far.y, far.opt, far.kind.as_str()), (0, 500, json!({}), "hologram-2"));
        let r = |text: &str, done| worded(Reminder { id: "r1".into(), text: text.into(), done });
        assert_eq!(r(&format!("  a\nb{}", "é".repeat(600)), -5).map(|r| (r.text.chars().count(), r.text.starts_with("a bé"), r.done)), Some((500, true, 0)));
        assert_eq!(r(" \n\t ", 0), None);

        let k = Kept::parse(json!({ "later": 1, "next": 3, "items": [
            { "id": "w9", "kind": "hologram", "size": "l", "place": "side", "x": 1, "y": 1, "opt": { "a": 1 } },
            { "id": "w9", "kind": "clock", "size": "s", "place": "desk", "x": 1, "y": 700 },
            { "id": "", "kind": "notes", "size": "s", "place": "desk", "x": 0, "y": 0, "opt": { "text": long } },
            { "id": "w4", "kind": "clock", "size": "s", "place": "desk", "x": "left", "y": 0 }, 7, null,
            { "id": "w5", "kind": "clock", "size": "huge", "place": "desk", "x": 0, "y": 0 },
        ], "reminders": [{ "id": "r20", "text": "Call Sam" }, { "text": "without an id" }, { "id": "r21", "text": " " }] }).to_string().as_bytes(), 0).unwrap();
        assert_eq!(k.items, [Item { size: "l".into(), x: 1, y: 1, opt: json!({ "a": 1 }), ..item("w9", "hologram", "side") }, Item { x: 1, y: 500, ..item("w21", "clock", "desk") }, item("w22", "notes", "desk")]);
        assert_eq!((k.reminders.len(), k.reminders[0].id.as_str(), k.next), (1, "r20", 23));
        let many = json!({ "items": (0..90).map(|n| item(&format!("w{n}"), "clock", "desk")).collect::<Vec<_>>(), "reminders": (0..400).map(|n| json!({ "id": format!("r{n}"), "text": "x" })).collect::<Vec<_>>() });
        let k = Kept::parse(many.to_string().as_bytes(), 0).unwrap();
        assert_eq!((k.items.len(), k.reminders.len()), (60, 300));
    }

    #[test]
    fn a_broken_file_is_kept_beside() {
        for (n, text) in ["{ \"items\": [", "", "[]", "{}", "{ \"items\": 5 }"].iter().enumerate() {
            let dir = Dir::new(&format!("bad{n}"));
            dir.put(text);
            assert_eq!(Kept::read(&dir.0, 0).unwrap(), Kept::defaults());
            assert_eq!(std::fs::read_to_string(dir.0.join("widgets.json.bad")).unwrap(), *text);
            assert!(!dir.0.join(FILE).exists());
        }
        // Written by the editor of Windows, with a mark in front: not broken.
        let dir = Dir::new("bom");
        dir.put("\u{feff}{ \"items\": [] }");
        assert_eq!(Kept::read(&dir.0, 0).unwrap(), Kept { items: vec![], reminders: vec![], next: 1 }, "none is a choice, too");
        // There, and not to be read: nothing is put in its place.
        let dir = Dir::new("shut");
        std::fs::create_dir(dir.0.join(FILE)).unwrap();
        let s = Store(Mutex::new(None));
        assert_eq!(s.look(&dir.0, |_| ()).unwrap_err(), "The widgets could not be read. Try again.");
        assert!(s.act(&dir.0, put(item("", "clock", "desk")), |_, _, _| ()).is_err() && dir.0.join(FILE).is_dir());
    }

    #[test]
    fn ticked_reminders_go_after_a_month() {
        let now = 1_800_000_000;
        let text = json!({ "items": [], "reminders": [{ "id": "r1", "text": "old", "done": now - MONTH - 1 }, { "id": "r2", "text": "a month", "done": now - MONTH }, { "id": "r3", "text": "open" }, { "id": "r4", "text": "ahead", "done": now + 99 }] });
        let k = Kept::parse(text.to_string().as_bytes(), now).unwrap();
        assert_eq!(k.reminders.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["r2", "r3", "r4"]);
    }

    #[test]
    fn wishes() {
        let dir = Dir::new("wishes");
        let s = Store(Mutex::new(None));
        let act = |w: Wish| s.act(&dir.0, w, |k, id, c| (k.clone(), id, (c.items, c.reminders)));
        let (k, id, changed) = act(put(item("", "clock", "side"))).unwrap();
        assert_eq!((id.as_deref(), changed, k.items.len()), (Some("w7"), (true, false), 7));
        let (k, id, _) = act(put(Item { x: 6, opt: json!({ "city": "Paris" }), ..item("w7", "clock", "desk") })).unwrap();
        assert_eq!((id.as_deref(), k.items[6].x, &k.items[6].opt["city"]), (Some("w7"), 6, &json!("Paris")));
        assert_eq!(act(put(k.items[6].clone())).unwrap().2, (false, false), "the same again is no change");
        assert_eq!(act(about("remove", "w7")).unwrap().2, (true, false));
        assert_eq!(act(about("remove", "w7")).unwrap().2, (false, false), "twice is fine");
        assert_eq!(act(put(item("w7", "clock", "desk"))).unwrap_err(), "This widget is not there any more.");
        assert_eq!(act(put(item("", "clock", "desk"))).unwrap().1.as_deref(), Some("w8"), "w7 never comes again");

        // The order in Notification Center. The desktop keeps its places in the list.
        let order = |ids: &[&str]| Wish { what: "order".into(), ids: Some(ids.iter().map(|s| s.to_string()).collect()), ..Wish::default() };
        assert_eq!(ids(&act(order(&["w6", "w4", "w5"])).unwrap().0), ["w1", "w2", "w3", "w6", "w4", "w5", "w8"]);
        assert_eq!(ids(&act(order(&["w5", "gone", "w5", "w6"])).unwrap().0), ["w1", "w2", "w3", "w5", "w4", "w6", "w8"], "the one not named stays");

        let (k, id, changed) = act(remind("", " Call Sam ", 0)).unwrap();
        assert_eq!((id.as_deref(), changed, k.reminders[0].text.as_str()), (Some("r9"), (false, true), "Call Sam"));
        assert_eq!(act(remind("r9", "Call Sam", 77)).unwrap().0.reminders[0].done, 77);
        assert_eq!(act(remind("", "  ", 0)).unwrap_err(), "A reminder needs some words.");
        assert!(act(about("forget", "r9")).unwrap().0.reminders.is_empty());
        assert_eq!(act(remind("r9", "back", 0)).unwrap_err(), "This reminder is not there any more.");
        for w in [Wish::default(), about("put", "w1"), about("remind", "w1"), Wish { what: "order".into(), ..Wish::default() }, Wish { what: "remove".into(), ..Wish::default() }] { assert_eq!(act(w).unwrap_err(), "Widgets cannot do that."); }

        for _ in 0..53 { act(put(item("", "clock", "desk"))).unwrap(); }
        assert_eq!(act(put(item("", "clock", "desk"))).unwrap_err(), "There is only room for 60 widgets.");
        // A new start reads what is there and goes on counting, also past what was removed last.
        let last = s.look(&dir.0, |k| k.clone()).unwrap();
        act(about("remove", &last.items[59].id)).unwrap();
        let k = Kept::read(&dir.0, 0).unwrap();
        assert_eq!((k.items.len(), k.next), (59, last.next));
    }

    #[test]
    fn what_cannot_be_written_did_not_happen() {
        let dir = Dir::new("full");
        let s = Store(Mutex::new(None));
        s.act(&dir.0, put(item("", "clock", "desk")), |_, _, _| ()).unwrap();
        let before = (s.look(&dir.0, Clone::clone).unwrap(), dir.text());
        std::fs::create_dir(dir.0.join("widgets.json.tmp")).unwrap(); // in the way
        assert_eq!(s.act(&dir.0, put(item("", "clock", "desk")), |_, _, _| panic!("nobody hears of it")).unwrap_err(), "The widgets could not be saved.");
        assert_eq!((s.look(&dir.0, Clone::clone).unwrap(), dir.text()), before);
        std::fs::remove_dir(dir.0.join("widgets.json.tmp")).unwrap();
        assert_eq!(s.act(&dir.0, put(item("", "clock", "desk")), |k, _, _| k.items.len()).unwrap(), 8);
    }

    /// The desktop and Notification Center at the same time, and somebody who reads the file all the while.
    #[test]
    fn two_threads_lose_nothing() {
        let dir = Dir::new("two");
        let (s, told, over, reads) = (Store(Mutex::new(None)), Mutex::new(Vec::new()), AtomicBool::new(false), AtomicU32::new(0));
        s.act(&dir.0, put(item("", "clock", "desk")), |_, _, _| ()).unwrap();
        std::thread::scope(|t| {
            t.spawn(|| while !over.load(SeqCst) {
                // Between two files there may be none for a moment.
                if let Ok(b) = std::fs::read(dir.0.join(FILE)) { assert!(Kept::parse(&b, 0).is_some() && serde_json::from_slice::<Value>(&b).is_ok(), "{} bytes", b.len()); reads.fetch_add(1, SeqCst); }
                std::thread::sleep(Duration::from_millis(1));
            });
            let work: Vec<_> = ["a", "b"].into_iter().map(|who| { let (s, dir, told) = (&s, &dir, &told); t.spawn(move || {
                let act = |w| s.act(&dir.0, w, |k, id, _| { told.lock().unwrap().push(k.next); id.unwrap() }).unwrap();
                let mine = act(put(item("", "notes", "desk")));
                for n in 1..200 {
                    match n % 4 {
                        0 => { act(put(Item { opt: json!({ "text": format!("{who}{n}") }), ..item(&mine, "notes", "desk") })); }
                        1 => { let id = act(put(item("", "clock", "side"))); act(about("remove", &id)); }
                        _ => { act(remind("", &format!("{who}{n}"), 0)); }
                    }
                }
            }) }).collect();
            for w in work { w.join().unwrap(); }
            over.store(true, SeqCst);
        });
        let k = Kept::read(&dir.0, 0).unwrap();
        assert_eq!(k, s.look(&dir.0, Clone::clone).unwrap(), "the file has the last word");
        for who in ["a", "b"] {
            let mut said: Vec<u32> = k.reminders.iter().filter_map(|r| r.text.strip_prefix(who)?.parse().ok()).collect();
            said.sort();
            assert_eq!(said, (1..200).filter(|n| n % 4 > 1).collect::<Vec<_>>());
            assert!(k.items.iter().any(|i| i.opt["text"] == format!("{who}196")), "the last words of the note of {who}");
        }
        let all: Vec<&String> = k.items.iter().map(|i| &i.id).chain(k.reminders.iter().map(|r| &r.id)).collect();
        assert_eq!((all.iter().collect::<HashSet<_>>().len(), k.items.len(), k.reminders.len()), (all.len(), 9, 200));
        let told = told.into_inner().unwrap();
        assert!(told.windows(2).all(|w| w[0] <= w[1]), "heard in their order");
        println!("{} wishes, the file was read {} times meanwhile", told.len(), reads.load(SeqCst));
        assert!(told.len() >= 400 && reads.load(SeqCst) > 20);
    }

    #[test]
    fn gadgets_in_css_px_of_the_first_screen() {
        let m = Rect { x: 0, y: 0, w: 2560, h: 1600 };
        let r = |x, y, w, h| Rect { x, y, w, h };
        assert_eq!(css(r(30, 60, 300, 150), m, 1.5), Some([20.0, 40.0, 200.0, 100.0]));
        assert_eq!(css(r(-30, 0, 60, 60), m, 1.0), Some([-30.0, 0.0, 60.0, 60.0]), "partly on it");
        assert_eq!((css(r(2560, 0, 90, 90), m, 1.0), css(r(-90, 0, 90, 90), m, 1.0), css(r(5, 5, 0, 9), m, 1.0)), (None, None, None));
    }

    #[test]
    fn what_a_newer_version_kept_stays_in_a_copy() {
        let known = r#"{"items":[{"id":"w1","kind":"notes","size":"s","place":"desk","x":0,"y":0,"opt":{"text":"a"}}],"reminders":[{"id":"r2","text":"b","done":0}],"next":3}"#;
        let differs = |text: &str| beyond(text.as_bytes(), &Kept::parse(text.as_bytes(), 0).unwrap());
        assert!(!differs(known) && !differs(&known.replace(r#","opt":{"text":"a"}"#, "")));
        for (old, new) in [(r#""s""#, r#""xl""#), (r#""desk""#, r#""lock""#), (r#""x":0"#, r#""x":0,"tint":1"#), (r#""next":3"#, r#""next":3,"stacks":[]"#), (r#""done":0"#, r#""done":0,"due":5"#), (r#"{"text":"a"}"#, "7")] {
            assert!(differs(&known.replace(old, new)), "{new}");
        }
    }

    #[test]
    fn pictures_newest_first_and_nothing_hidden_or_linked() {
        let dir = Dir::new("photos");
        let old = SystemTime::now() - Duration::from_secs(100_000);
        let file = |name: &str, age: u64, bits: u32| {
            let p = dir.0.join(name);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::File::create(&p).unwrap().set_modified(old - Duration::from_secs(age)).unwrap();
            if bits != 0 { mark(&p, bits); }
        };
        fn mark(p: &Path, bits: u32) { unsafe { windows::Win32::Storage::FileSystem::SetFileAttributesW(&windows::core::HSTRING::from(p), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(bits)) }.unwrap(); }
        for (name, age, bits) in [("b.JPG", 20, 0), ("a.png", 10, 0), ("x/y/z/deep.heic", 5, 0), ("x/y/z/deeper/no.jpg", 1, 0), ("words.txt", 1, 0), ("page.svg", 1, 0), ("hidden.jpg", 1, 2), ("system.jpg", 1, 4), ("away.jpg", 1, 0x1000), ("secret/c.jpg", 1, 0)] { file(name, age, bits); }
        mark(&dir.0.join("secret"), 2);
        std::fs::create_dir(dir.0.join("folder.jpg")).unwrap();
        // A junction needs no rights. It leads back to the top: whoever follows it finds everything again.
        let linked = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(dir.0.join("loop")).arg(&dir.0).output().unwrap().status.success();
        assert!(linked);
        let names = |p: &Photos| p.paths.iter().map(|p| Path::new(p).strip_prefix(&dir.0).unwrap().to_string_lossy().replace('\\', "/")).collect::<Vec<_>>();
        let told = photos(Some(dir.0.to_string_lossy().into_owned())).unwrap();
        assert_eq!(names(&told), ["x/y/z/deep.heic", "a.png", "b.JPG"]);
        assert_eq!((told.folder.as_str(), told.name.as_str()), (dir.0.to_str().unwrap(), dir.0.file_name().unwrap().to_str().unwrap()));
        let far = Instant::now() + Duration::from_secs(9);
        assert!(walk(&dir.0, far, 2).unwrap().len() <= 2 && walk(&dir.0, Instant::now() - Duration::from_millis(1), 99).unwrap().is_empty(), "it ends when it should");
        for n in 0..520 { file(&format!("many/{n}.gif"), 1000 + n, 0); }
        let all = walk(&dir.0, far, LOOKED_AT).unwrap();
        assert_eq!((all.len(), all[3].ends_with("many\\0.gif")), (500, true));
        for bad in ["C:\\gone\\for\\ever", "pictures", dir.0.join("a.png").to_str().unwrap()] { assert_eq!(photos(Some(bad.into())).unwrap_err(), "This folder cannot be read.", "{bad}"); }
        std::fs::remove_dir(dir.0.join("loop")).unwrap(); // only the link
    }

    /// Prints no names and no paths: they are the person's own.
    #[test]
    #[ignore = "about this PC"]
    fn this_pc() {
        let t = Instant::now();
        println!("{} gadgets of others in {:?}: {:?}", others().len(), t.elapsed(), others());
        let t = Instant::now();
        let p = photos(None);
        println!("Pictures: {:?} found in {:?}", p.map(|p| p.paths.len()), t.elapsed());
    }
}
