//! The desktop: our icons on it, drawn here instead of by ui/desktop.html. app/src/desktop.rs keeps the switch of the settings, the icons of Windows and
//! the place of the window; it calls `make`, `show` and `unmake`. What the desktop does is in desk/model.rs, how it looks in desk/look.rs.
use serde_json::{json, Value};
use std::{path::Path, sync::{mpsc, Mutex, Once}, time::Duration};
use tauri::AppHandle;
use vt_draw::{Look2, Sheet};
use vt_win::Rect;

use crate::{desktop, state::lock};

mod clip;
mod face;
mod field;
mod ground;
mod look;
#[cfg(test)]
mod look_tests;
mod model;
mod pictures;
mod places;
#[cfg(test)]
mod play;
#[cfg(test)]
mod same;
#[cfg(test)]
mod scenes;
mod sheets;
mod slips;
#[cfg(test)]
mod stage;
mod words;

use face::{Desk, Msg};
use places::Area;

/// Why the old page of the desktop comes over ours for a while.
#[derive(Debug, Clone, PartialEq)]
pub enum Why {
    /// "Edit Widgets…": the gallery, adding, moving, removing.
    Widgets,
    /// Somebody wants to write into this widget (its id): a note, a reminder.
    Write(String),
    /// The choices of this widget: Edit "Weather"….
    Options(String),
}

/// app/src/desktop.rs starts this part: it has the switch of the settings.
pub fn start(_app: &AppHandle) {}

/// The old page is made over ours and goes when the person is done. Any thread; comes back at once. What did not work is said on the desktop.
pub fn edit(app: &AppHandle, why: Why) {
    // At once, before the person can type: the page takes a second or more, and until then the keys would go to the icons.
    tell(Msg::Coming(Some(why.clone())));
    let app = app.clone();
    if !face::away(move || if let Err(e) = desktop::edit(&app, why) { stays(); say(&e); }) { stays(); say(face::NO_THREAD); }
}
/// A sentence on the desktop, for six seconds. Any thread.
pub fn say(text: &str) { tell(Msg::Say(text.into())); }

static SHEET: Mutex<Option<Sheet<Msg>>> = Mutex::new(None);
fn tell(m: Msg) { let s = lock(&SHEET).clone(); if let Some(s) = s { s.send(m); } }

/// The widgets as `widgets_get` and `widgets-changed` give them.
fn list(v: &Value) -> Msg {
    let n = |v: &Value| v.as_i64().unwrap_or(0) as i32;
    let items = v["items"].as_array().into_iter().flatten().filter(|i| i["place"] == "desk").map(|i| (i["size"].as_str().unwrap_or("s").to_string(), n(&i["x"]), n(&i["y"]))).collect();
    let others = v["others"].as_array().into_iter().flatten().map(|o| { let f = |i: usize| o[i].as_f64().unwrap_or(0.); Area { x: f(0), y: f(1), w: f(2), h: f(3) } }).collect();
    Msg::Widgets(items, others)
}
/// The same events as the page heard. Only passed on: whoever tells them may hold a lock.
fn listen(app: &AppHandle) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let hear = |name: &str, f: fn(&str) -> Option<Msg>| crate::native::hear(app, name, move |said| if let Some(m) = f(said) { tell(m); });
        hear("folder-changed", |_| Some(Msg::Folder));
        hear("desktop-changed", |p| serde_json::from_str(p).ok().map(|g| Msg::Given(Box::new(g))));
        hear("tags-changed", |p| serde_json::from_str(p).ok().map(Msg::Tags));
        hear("settings-changed", |_| Some(Msg::Dress));
        hear("look-changed", |_| Some(Msg::Dress));
        hear("wallpaper-changed", |_| Some(Msg::Wall(true)));
        hear("widgets-changed", |p| serde_json::from_str(p).ok().map(|v| list(&v)));
        hear("bin-changed", |p| Some(Msg::Bin(serde_json::from_str::<Value>(p).ok()?["items"].as_u64()? > 0)));
    });
}

// ---------- for app/src/desktop.rs ----------
const SHOWS: &str = "desktop-shows.json";
/// Where the icons showed when Mac_into_pc was closed. The page kept it in `localStorage`; `desktop.rs` brings it over once.
pub fn last_shows(dir: &Path) -> Option<String> { std::fs::read_to_string(dir.join(SHOWS)).ok() }
fn keep_shows(dir: &Path, text: &str) {
    let temp = dir.join(format!("{SHOWS}.tmp"));
    if std::fs::write(&temp, text).is_ok() { let _ = std::fs::rename(&temp, dir.join(SHOWS)); }
}
/// What another one has kept, for the next start.
pub fn take_over(dir: &Path, text: &str) { keep_shows(dir, text); }

/// The window, tamed and still out of sight; it reads the folders at once. Not on the thread of a window. `given`: the state as the page got it.
pub fn make(app: &AppHandle, given: &impl serde::Serialize, before: Option<String>, at: Rect, k: f64) -> Result<isize, String> {
    listen(app);
    let given = serde_json::to_value(given).and_then(serde_json::from_value).map_err(|e| e.to_string())?;
    let a = app.clone();
    let look = Look2 { title: "Mac_into_pc desktop", topmost: false, through: false, focusable: true, class: "MacIntoPcDesktop" };
    let s = vt_draw::open(look, move |s| {
        if !vt_win::deskicons::tame(s.hwnd() as i64) { crate::state::log("the window of the desktop could not be set up"); }
        let mut d = Desk::new(a, s.clone(), given, before.as_deref(), at, k);
        d.begin();
        d
    })?;
    s.place(at.x, at.y, at.w, at.h);
    s.send(Msg::Tick);
    *lock(&SHEET) = Some(s.clone());
    Ok(s.hwnd())
}
/// Ours come. True when a picture with the icons has really reached the screen; after `limit` they go out of sight again, and the icons of Windows have to stay.
pub fn show(limit: Duration) -> bool {
    let (tx, rx) = mpsc::channel();
    tell(Msg::Show(tx));
    let there = rx.recv_timeout(limit).is_ok();
    if !there { tell(Msg::Away); }
    there
}
/// The screen has another size or place.
pub fn fit(at: Rect, k: f64) { tell(Msg::Fit(at, k)); }
pub fn ping() { tell(Msg::Ping); }
/// All places are on the disk: comes back then, or after 0.7 s.
pub fn settle() {
    let Some(s) = lock(&SHEET).clone() else { return };
    let (tx, rx) = mpsc::channel();
    s.send(Msg::Settle(tx));
    let _ = rx.recv_timeout(Duration::from_millis(700));
}
pub fn unmake() { let s = lock(&SHEET).take(); if let Some(s) = s { s.show(false); s.close(); } }
/// Files held over the desktop or let go there, from `drops`.
pub fn held(files: Option<Vec<String>>, x: f64, y: f64, force: &'static str) { tell(Msg::Over(files, x, y, force)); }
pub fn left() { tell(Msg::Left); }
pub fn fell(files: Vec<String>, x: f64, y: f64, force: &'static str) { tell(Msg::Fell(files, x, y, force)); }
/// The old page is being made: until `hide` or `stays` no icon hears a key or a click.
pub fn coming() { tell(Msg::Coming(None)); }
pub fn stays() { tell(Msg::Stays); }
/// The old page is there and shows the same: ours goes out of sight, and "cards" hear `desktop-edit`. Gives what was typed for it meanwhile.
pub fn hide() -> String { let (tx, rx) = mpsc::channel(); tell(Msg::Hide(tx)); rx.recv_timeout(Duration::from_secs(1)).unwrap_or_default() }
/// For the old page: before everything else in it, and what it does for one widget.
pub const GUEST: &str = include_str!("desk/guest.js");
pub fn within(why: &Why, typed: &str) -> String {
    let (id, write) = match why { Why::Write(id) => (id, true), Why::Options(id) => (id, false), Why::Widgets => return String::new() };
    format!("{}({})", include_str!("desk/within.js").trim_end(), json!({ "id": id, "write": write, "typed": typed }))
}
/// Ours again, with the places that the page has saved and the picture it had.
pub fn anew(given: &impl serde::Serialize, before: Option<String>) { if let Ok(g) = serde_json::to_value(given).and_then(serde_json::from_value) { tell(Msg::Anew(Box::new(g), before)); } }
/// What `desktop-edit` says.
pub fn editing(on: bool) -> Value { json!({ "on": on }) }
