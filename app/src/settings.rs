//! The settings file: defaults, checked changes, safe saving.
use crate::{dock, state, windows_ui};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeMap, io::Write, path::Path, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme { Auto, Light, Dark }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Skin { Glass, Smoke, Solid }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DockHide { Never, Maximized, Always }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PinKind { App, Folder }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlStyle { Mac, Horizon, Aurora, Deck }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Banners { Mac, TopRight, Windows }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum IconStyle { Default, Dark, Clear, Tinted }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppsStyle { Window, Full }
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FinderView { Icons, List, Columns, Gallery }
/// Auto: in colour while the desktop is in front, else calm glass.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WidgetStyle { Auto, Color, Mono }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Pin { pub id: String, pub name: String, pub target: String, pub kind: PinKind }

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Settings {
    pub theme: Theme,
    pub skin: Skin,
    /// "wallpaper" or "#rrggbb".
    pub accent: String,
    pub hide_taskbar: bool,
    pub win_key: bool,
    pub space_preview: bool,
    pub autostart: bool,
    pub magnify: bool,
    pub icon_size: u32,
    pub dock_hide: DockHide,
    pub clock24: bool,
    pub clock_seconds: bool,
    pub welcomed: bool,
    /// Show the icons of the Windows tray in our menu bar.
    pub tray: bool,
    /// Processor and memory in the menu bar.
    pub bar_numbers: bool,
    /// The weather of `weather_place` in the menu bar, and the charge of the battery in figures. The Mac shows neither at first.
    pub bar_weather: bool,
    pub bar_percent: bool,
    /// Alt+Shift+3, 4 and 5.
    pub screenshots: bool,
    /// Date and recycle bin on the dock.
    pub dock_date: bool,
    pub dock_bin: bool,
    /// None: no weather, and nothing is asked of the internet.
    pub weather_place: Option<vt_search::weather::Place>,
    pub fahrenheit: bool,
    /// Always true in a file of the Mac look. A file without it is older: its accent was chosen for another look.
    pub mac: bool,
    pub control_style: ControlStyle,
    pub banners: Banners,
    pub note_stacks: bool,
    pub icon_style: IconStyle,
    /// "auto": a folder of Mac icons found on this PC, "": none, else the folder.
    pub icon_pack: String,
    /// Every app icon stands on a Mac tile.
    pub icon_tiles: bool,
    /// Launch target -> picture chosen by the user.
    pub icon_custom: BTreeMap<String, String>,
    /// The first key for this was `apps_view`. It is no longer read: a click in the window had switched many to the full screen, which no Mac has now.
    pub apps_style: AppsStyle,
    /// File, Edit, View ... in the menu bar.
    pub app_menus: bool,
    pub genie: bool,
    /// Red, yellow and green buttons on the window in front.
    pub lights: bool,
    /// Keep the middle of the menu bar free for Atlas while it runs.
    pub island: bool,
    /// Folders open in our own Finder.
    pub finder: bool,
    pub finder_view: FinderView,
    /// Hidden files are shown.
    pub finder_hidden: bool,
    /// Corners, edge and title bar of all app windows.
    pub frames: bool,
    /// Mac-like mouse pointers.
    pub cursor: bool,
    /// "": the picture of Windows. "scene:<name>": one of ours. Else a film or picture of the user.
    pub wallpaper: String,
    /// The wallpaper also moves on battery.
    pub wallpaper_battery: bool,
    /// Minutes without input until the screen with the clock comes. 0: never.
    pub saver_minutes: u32,
    /// Windows locks the PC when that screen ends.
    pub saver_lock: bool,
    /// "wallpaper" or "scene:<name>".
    pub saver_scene: String,
    /// "Lock Screen" shows our moving lock screen first; the PC is locked with the first key. Off: Windows locks at once.
    pub lock_live: bool,
    /// Signing in with Windows Hello or the PIN right on our lock screen. Off: the sign-in of Windows, which is the safer one.
    pub lock_here: bool,
    /// What plays, with its buttons, on the lock screen.
    pub lock_music: bool,
    /// How many messages of which app are waiting, never what they say.
    pub lock_notes: bool,
    /// A moving wallpaper moves on the lock screen and comes to rest on the desktop.
    pub wallpaper_rest: bool,
    /// Win+Tab opens Mission Control.
    pub mission: bool,
    /// Alt+Tab shows the row of apps.
    pub switcher: bool,
    /// Apps that draw their own title bar (Chrome, Spotify) get a Mac title strip with the buttons at the left.
    pub caps: bool,
    /// Win+E and folders opened by other programs come in our Finder.
    pub folders: bool,
    /// Our own Mac icons on the desktop in place of those of Windows.
    pub desktop: bool,
    /// Widgets on the desktop. They lie on the page of our icons, so they need `desktop`.
    pub widgets: bool,
    pub widget_style: WidgetStyle,
    /// The volume keys and our own sheet for volume and brightness.
    pub hud: bool,
    /// Glass behind the windows of Windows itself (Explorer for special places, Settings, Terminal).
    pub glassy: bool,
    /// Liquid Glass, as the slider of the Mac: 0 clear, 100 tinted.
    pub glass_amount: u32,
    /// The whole window of the Finder and of the settings is glass, not only its side as on the Mac.
    pub window_glass: bool,
    /// The pieces of the Control Center in the order of the user. Empty: ours.
    pub controls: Vec<String>,
    /// The lower right corner of the screen shows the desktop, as the end of the taskbar of Windows does.
    pub desktop_corner: bool,
    /// Our panels in place of the windows for Open, Save and choosing a folder in other programs.
    pub open_save_mac: bool,
    /// The first window of an app is large when it opens: of the apps in `large.rs`, and `large_apps` is what the user says otherwise.
    pub open_large: bool,
    pub large_apps: BTreeMap<String, bool>,
    pub pins: Vec<Pin>,
}

/// The blue of the Mac.
pub const BLUE: &str = "#3478f6";
/// The blue of the versions before macOS 27: nobody chose it, it was the first one.
const OLD_BLUE: &str = "#0088ff";
/// The picture of an icon in the Dock; its tile is 103 of 128 of that: 43.5, as on a Mac of today. `OLD_ICONS`: what it was at first.
const ICONS: u32 = 54;
const OLD_ICONS: u32 = 48;

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: Theme::Auto, skin: Skin::Glass, accent: BLUE.into(), hide_taskbar: true, win_key: false, space_preview: true,
            autostart: false, magnify: true, icon_size: ICONS, dock_hide: DockHide::Maximized, clock24: false, clock_seconds: false,
            welcomed: false, tray: true, bar_numbers: false, bar_weather: false, bar_percent: false, screenshots: true, dock_date: true, dock_bin: true, weather_place: None, fahrenheit: false,
            mac: true, control_style: ControlStyle::Mac, banners: Banners::Mac, note_stacks: true, icon_style: IconStyle::Default, icon_pack: "auto".into(),
            icon_tiles: true, icon_custom: BTreeMap::new(), apps_style: AppsStyle::Window, app_menus: true, genie: true, lights: true, island: true,
            finder: true, finder_view: FinderView::Icons, finder_hidden: false, frames: true, cursor: true, wallpaper: String::new(), wallpaper_battery: false,
            saver_minutes: 10, saver_lock: false, saver_scene: "wallpaper".into(),
            lock_live: true, lock_here: false, lock_music: true, lock_notes: true, wallpaper_rest: false, mission: true, switcher: true,
            caps: true, folders: true, desktop: true, widgets: true, widget_style: WidgetStyle::Auto, hud: true, glassy: true, glass_amount: 50, window_glass: false, controls: Vec::new(), desktop_corner: true, open_save_mac: true, open_large: true, large_apps: BTreeMap::new(),
            pins: Vec::new(),
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(key: &str, v: &Value) -> Result<T, String> {
    serde_json::from_value(v.clone()).map_err(|_| format!("The value for \"{key}\" is not one Mac_into_pc knows."))
}

impl Settings {
    fn set(&mut self, key: &str, v: &Value) -> Result<(), String> {
        match key {
            "theme" => self.theme = read(key, v)?,
            "skin" => self.skin = read(key, v)?,
            "accent" => {
                let s: String = read(key, v)?;
                let hex = s.len() == 7 && s.starts_with('#') && s.chars().skip(1).all(|c| c.is_ascii_hexdigit());
                if s != "wallpaper" && !hex { return Err("The colour must look like #3a6ea5.".into()); }
                let s = s.to_ascii_lowercase();
                self.accent = if s == OLD_BLUE { BLUE.into() } else { s };
            }
            "hide_taskbar" => self.hide_taskbar = read(key, v)?,
            "win_key" => self.win_key = read(key, v)?,
            "space_preview" => self.space_preview = read(key, v)?,
            "autostart" => self.autostart = read(key, v)?,
            "magnify" => self.magnify = read(key, v)?,
            "icon_size" => self.icon_size = read::<f64>(key, v)?.round().clamp(36.0, 72.0) as u32,
            "dock_hide" => self.dock_hide = read(key, v)?,
            "clock24" => self.clock24 = read(key, v)?,
            "clock_seconds" => self.clock_seconds = read(key, v)?,
            "welcomed" => self.welcomed = read(key, v)?,
            "tray" => self.tray = read(key, v)?,
            "bar_numbers" => self.bar_numbers = read(key, v)?,
            "bar_weather" => self.bar_weather = read(key, v)?,
            "bar_percent" => self.bar_percent = read(key, v)?,
            "screenshots" => self.screenshots = read(key, v)?,
            "dock_date" => self.dock_date = read(key, v)?,
            "dock_bin" => self.dock_bin = read(key, v)?,
            "weather_place" => {
                let place: Option<vt_search::weather::Place> = read(key, v)?;
                if place.as_ref().is_some_and(|p| p.name.is_empty() || !(-90.0..=90.0).contains(&p.lat) || !(-180.0..=180.0).contains(&p.lon)) { return Err("That place is not on the map.".into()); }
                self.weather_place = place;
            }
            "fahrenheit" => self.fahrenheit = read(key, v)?,
            "mac" => {}
            "control_style" => self.control_style = read(key, v)?,
            "banners" => self.banners = read(key, v)?,
            "note_stacks" => self.note_stacks = read(key, v)?,
            "icon_style" => self.icon_style = read(key, v)?,
            "icon_pack" => self.icon_pack = read(key, v)?,
            "icon_tiles" => self.icon_tiles = read(key, v)?,
            "icon_custom" => self.icon_custom = read(key, v)?,
            "apps_style" => self.apps_style = read(key, v)?,
            "app_menus" => self.app_menus = read(key, v)?,
            "genie" => self.genie = read(key, v)?,
            "lights" => self.lights = read(key, v)?,
            "island" => self.island = read(key, v)?,
            "finder" => self.finder = read(key, v)?,
            "finder_view" => self.finder_view = read(key, v)?,
            "finder_hidden" => self.finder_hidden = read(key, v)?,
            "frames" => self.frames = read(key, v)?,
            "cursor" => self.cursor = read(key, v)?,
            "wallpaper" => self.wallpaper = read(key, v)?,
            "wallpaper_battery" => self.wallpaper_battery = read(key, v)?,
            "saver_minutes" => self.saver_minutes = read::<f64>(key, v)?.round().clamp(0.0, 240.0) as u32,
            "saver_lock" => self.saver_lock = read(key, v)?,
            "saver_scene" => self.saver_scene = read(key, v)?,
            "lock_live" => self.lock_live = read(key, v)?,
            "lock_here" => self.lock_here = read(key, v)?,
            "lock_music" => self.lock_music = read(key, v)?,
            "lock_notes" => self.lock_notes = read(key, v)?,
            "wallpaper_rest" => self.wallpaper_rest = read(key, v)?,
            "mission" => self.mission = read(key, v)?,
            "switcher" => self.switcher = read(key, v)?,
            "caps" => self.caps = read(key, v)?,
            "folders" => self.folders = read(key, v)?,
            "desktop" => self.desktop = read(key, v)?,
            "widgets" => self.widgets = read(key, v)?,
            "widget_style" => self.widget_style = read(key, v)?,
            "hud" => self.hud = read(key, v)?,
            "glassy" => self.glassy = read(key, v)?,
            "glass_amount" => self.glass_amount = read::<f64>(key, v)?.round().clamp(0.0, 100.0) as u32,
            "window_glass" => self.window_glass = read(key, v)?,
            "controls" => {
                let mut list: Vec<String> = read(key, v)?;
                let mut seen = std::collections::HashSet::new();
                list.retain(|c| !c.is_empty() && c.len() <= 24 && c.chars().all(|c| c.is_ascii_lowercase() || c == '_') && seen.insert(c.clone()));
                list.truncate(40);
                self.controls = list;
            }
            "desktop_corner" => self.desktop_corner = read(key, v)?,
            "open_save_mac" => self.open_save_mac = read(key, v)?,
            "open_large" => self.open_large = read(key, v)?,
            "large_apps" => {
                let mut all: BTreeMap<String, bool> = read(key, v)?;
                all.retain(|k, _| !k.is_empty() && k.len() <= 200);
                self.large_apps = all;
            }
            "pins" => {
                let pins: Vec<Pin> = read(key, v)?;
                let mut seen = std::collections::HashSet::new();
                if pins.iter().any(|p| p.id.is_empty() || p.target.is_empty() || !seen.insert(p.id.clone())) {
                    return Err("Every dock item needs its own id and something to open.".into());
                }
                self.pins = pins;
            }
            _ => {} // written by a newer version, or a typing error: not ours to refuse
        }
        Ok(())
    }

    /// All of the patch or nothing.
    pub fn patched(&self, patch: &Value) -> Result<Settings, String> {
        let map = patch.as_object().ok_or("The change to the settings was not understood.")?;
        let mut new = self.clone();
        for (k, v) in map { new.set(k, v)?; }
        Ok(new)
    }
}

/// `None` means damaged. One bad value only costs that value, not the whole file.
fn parse(bytes: &[u8]) -> Option<Settings> {
    let v: Value = serde_json::from_slice(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes)).ok()?;
    let mut s = Settings::default();
    let map = v.as_object()?;
    for (k, v) in map { let _ = s.set(k, v); }
    if !map.contains_key("mac") { s.accent = BLUE.into(); }
    // Older than the full Mac look: the welcome comes once more and says what is new. Who had seen the old one and kept the
    // taskbar keeps it. Else two docks on one screen were never the wish.
    if !map.contains_key("finder") {
        s.hide_taskbar |= !(s.welcomed && map.contains_key("hide_taskbar"));
        s.welcomed = false;
    }
    // Older than our own desktop icons and title strips: nothing of that comes before the sheet has named it.
    if !map.contains_key("caps") { s.welcomed = false; }
    // The first size of the Dock was smaller than that of a Mac. Who had chosen another one keeps it.
    if !map.contains_key("lock_live") && s.icon_size == OLD_ICONS { s.icon_size = ICONS; }
    // Older than the two switches: the weather was in the menu bar with a place, the percent with the numbers. Both stay there.
    if !map.contains_key("bar_weather") { s.bar_weather = s.weather_place.is_some(); }
    if !map.contains_key("bar_percent") { s.bar_percent = s.bar_numbers; }
    Some(s)
}

pub fn load(dir: &Path, first_pins: impl FnOnce() -> Vec<Pin>) -> Settings {
    let file = dir.join("settings.json");
    if let Ok(bytes) = std::fs::read(&file) {
        if let Some(s) = parse(&bytes) { return s; }
    }
    if file.exists() {
        if let Err(e) = std::fs::rename(&file, dir.join("settings.bad.json")) { state::log(&format!("damaged settings could not be set aside: {e}")); }
    }
    let s = Settings { pins: first_pins(), ..Settings::default() };
    if let Err(e) = save(dir, &s) { state::log(&e); }
    s
}

pub fn save(dir: &Path, s: &Settings) -> Result<(), String> {
    let go = || -> std::io::Result<()> {
        let temp = dir.join("settings.json.tmp");
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(&serde_json::to_vec_pretty(s)?)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, dir.join("settings.json"))
    };
    go().map_err(|e| state::plain(e.to_string(), "Your settings could not be saved."))
}

/// Check, save, remember, tell the pages. Returns the settings before and after.
fn store(app: &AppHandle, f: impl FnOnce(&Settings) -> Result<Settings, String>) -> Result<(Settings, Settings), String> {
    let st = app.state::<state::AppState>();
    let (old, new) = {
        // Changes and their files one after the other; the settings themselves are only locked for a moment.
        let _writer = state::lock(&st.settings_writer);
        let old = state::lock(&st.settings).clone();
        let new = f(&old)?;
        if new != old {
            save(&st.dir, &for_file(&new, UNSEEN.load(SeqCst)))?; // all or nothing: only a saved change is kept
            *state::lock(&st.settings) = new.clone();
        }
        (old, new)
    };
    if old != new {
        let other = state::lock(&NEWS).saved(&old, &new, Instant::now()); // before the parts hear of it
        tell(app);
        if other { tell_idle(app); }
        if old.pins != new.pins { let _ = app.emit("windows-changed", ()); }
    }
    Ok((old, new))
}

/// Everybody hears the settings as they are. Changed by somebody else meanwhile, the old ones may come after the new ones: then
/// the new ones are said again.
fn tell(app: &AppHandle) {
    let now = || state::lock(&app.state::<state::AppState>().settings).clone();
    let mut said = None;
    while said.as_ref() != Some(&now()) { let _ = app.emit("settings-changed", &*said.insert(now())); }
}

/// The button Start of the welcome.
fn first_start(old: &Settings, new: &Settings) -> bool { new.welcomed && !old.welcomed }

/// These start on threads of their own: whether Windows let them is known only later, by `refused`.
fn parts(s: &Settings) -> [(&'static str, bool); 15] {
    [("frames", s.frames), ("lights", s.lights), ("cursor", s.cursor), ("switcher", s.switcher), ("mission", s.mission), ("genie", s.genie),
        ("screenshots", s.screenshots), ("tray", s.tray), ("banners", s.banners == Banners::Mac),
        ("caps", s.caps), ("folders", s.folders), ("desktop", s.desktop), ("hud", s.hud), ("glassy", s.glassy), ("open_save_mac", s.open_save_mac)]
}
/// These follow in `state::apply`, which says at once what did not work.
fn system_parts(s: &Settings) -> [(&'static str, bool); 4] {
    [("hide_taskbar", s.hide_taskbar), ("win_key", s.win_key), ("space_preview", s.space_preview), ("autostart", s.autostart)]
}
fn is_on(s: &Settings, key: &str) -> bool { parts(s).into_iter().chain(system_parts(s)).any(|(k, on)| k == key && on) }
/// What a part is set to when it goes back.
fn off_value(key: &str) -> Value { if key == "banners" { json!(Banners::Windows) } else { json!(false) } }

fn turned_on(old: &Settings, new: &Settings) -> Vec<&'static str> {
    let first = first_start(old, new);
    parts(new).into_iter().zip(parts(old)).filter(|(now, was)| now.1 && (first || !was.1)).map(|(now, _)| now.0).collect()
}

const JUST_NOW: Duration = Duration::from_secs(30);
/// `asked`: what the user has switched on, and when. `going`: refused, and about to be taken back.
/// `idle`: switched on, but it does not run, and why. The settings window shows it at the switch.
struct News { asked: Vec<(&'static str, Instant)>, going: Vec<&'static str>, idle: BTreeMap<&'static str, String> }
static NEWS: Mutex<News> = Mutex::new(News::new());
impl News {
    const fn new() -> News { News { asked: Vec::new(), going: Vec::new(), idle: BTreeMap::new() } }

    // Each of these says whether `idle` is another one now.
    fn saved(&mut self, old: &Settings, new: &Settings, now: Instant) -> bool {
        let on = turned_on(old, new);
        self.asked.retain(|(k, _)| !on.contains(k) && is_on(new, k));
        self.asked.extend(on.into_iter().map(|k| (k, now)));
        self.going.retain(|k| is_on(new, k));
        let before = self.idle.len();
        self.idle.retain(|k, _| is_on(new, k));
        before != self.idle.len()
    }
    fn idles(&mut self, keys: &[&'static str], s: &Settings, why: &str) -> bool {
        let mut other = false;
        for k in keys {
            if is_on(s, k) && !self.going.contains(k) && self.idle.get(k).is_none_or(|w| w != why) {
                self.idle.insert(k, why.into());
                other = true;
            }
        }
        other
    }
    fn runs(&mut self, keys: &[&'static str]) -> bool {
        let before = self.idle.len();
        for k in keys { self.idle.remove(k); }
        before != self.idle.len()
    }

    /// What goes back because the user switched it on just now. The others keep their switch.
    fn back(&mut self, keys: &[&'static str], now: Instant) -> Vec<&'static str> {
        let fresh: Vec<_> = self.asked.iter().filter(|(k, t)| keys.contains(k) && now.duration_since(*t) < JUST_NOW).map(|(k, _)| *k).collect();
        self.asked.retain(|(k, _)| !keys.contains(k));
        self.going.extend(&fresh);
        fresh
    }
}

fn tell_idle(app: &AppHandle) {
    let idle = state::lock(&NEWS).idle.clone();
    let _ = app.emit("parts-idle", idle);
}
/// { key: why } for every switch that is on while its part does not run. Also sent as `parts-idle`.
#[tauri::command]
pub fn parts_idle() -> BTreeMap<&'static str, String> { state::lock(&NEWS).idle.clone() }

/// A part could not start. A switch the user has just turned on goes back, and the settings window says why. At an ordinary
/// start the wish stays as it is and the window says that it does not run.
pub fn refused(app: &AppHandle, keys: &[&'static str], error: String) {
    let why = state::plain(error, match keys.first().copied().unwrap_or_default() {
        "cursor" => "Windows did not take the Mac pointers.",
        "lights" => "The red, yellow and green buttons did not start.",
        "frames" => "Windows did not let Mac_into_pc change the look of windows.",
        "genie" => "Windows did not let windows pour into the Dock.",
        "tray" => "Windows did not hand over the tray icons.",
        "caps" => "The title strips did not start.",
        "folders" => "Folders of other programs still open in File Explorer.",
        "desktop" => "The desktop keeps the icons of Windows.",
        "hud" => "The volume keys still show the sheet of Windows.",
        "glassy" => "Windows keep their solid ground.",
        "open_save_mac" => "Open and Save stay as in Windows.",
        _ => "Windows did not let Mac_into_pc use Alt + Tab and Win + Tab.",
    });
    // Only the helper is missing, which the part itself cannot help: it starts when the helper is there, see `helper_is_back`.
    if keys.iter().any(|k| HELPED.contains(k)) && state::helper_was_missing() {
        WAITING.store(true, SeqCst);
        return idles(app, keys, &why);
    }
    let back = state::lock(&NEWS).back(keys, Instant::now());
    idles(app, keys, &why);
    if back.is_empty() { return; }
    let app = app.clone();
    crate::background::aside(move || {
        std::thread::sleep(Duration::from_millis(300)); // the page first gets the answer to its change
        take_back(&app, back.into_iter().map(|k| (k.to_string(), off_value(k))).collect(), &why);
    });
}
/// What outlives a crash of ours, so the helper that takes it back has to be there first.
const HELPED: [&str; 8] = ["frames", "glassy", "cursor", "folders", "genie", "caps", "banners", "open_save_mac"];
static WAITING: AtomicBool = AtomicBool::new(false);
/// The parts that waited for it look at their switches again.
pub fn helper_is_back(app: &AppHandle) {
    if WAITING.swap(false, SeqCst) { tell(app); }
}
/// It does not run, or only a part of it does. The switch stays as it is.
pub fn idles(app: &AppHandle, keys: &[&'static str], why: &str) {
    let other = {
        let mut news = state::lock(&NEWS); // first: a switch turned off in this moment must be seen here or in `saved`
        let s = state::lock(&app.state::<state::AppState>().settings).clone();
        news.idles(keys, &s, why)
    };
    if other { tell_idle(app); }
}
/// It runs, or is switched off.
pub fn runs(app: &AppHandle, keys: &[&'static str]) {
    let other = state::lock(&NEWS).runs(keys);
    if other { tell_idle(app); }
}
/// How the parts that follow in `state::apply` stand after it.
pub fn stands(app: &AppHandle, failed: &[state::Failure]) {
    for (key, _) in system_parts(&Settings::default()) {
        match failed.iter().find(|(k, _)| *k == key) { Some((_, why)) => idles(app, &[key], why), None => runs(app, &[key]) }
    }
    // These also have a part of their own that says how it stands. Here it is only about their keys: taken back when we had said it.
    static DEAF: Mutex<Option<String>> = Mutex::new(None);
    let why = failed.iter().find(|(k, _)| matches!(*k, "folders" | "hud")).map(|(_, why)| why.clone());
    let before = std::mem::replace(&mut *state::lock(&DEAF), why.clone());
    match (why, before) {
        (Some(why), _) => idles(app, &["folders", "hud"], &why),
        (None, Some(ours)) => {
            let still: Vec<_> = { let news = state::lock(&NEWS); ["folders", "hud"].into_iter().filter(|k| news.idle.get(k) == Some(&ours)).collect() };
            runs(app, &still); // another reason came from the part itself, and stays
        }
        _ => {}
    }
}

fn take_back(app: &AppHandle, undo: serde_json::Map<String, Value>, why: &str) {
    let keys: Vec<String> = undo.keys().cloned().collect();
    if let Err(e) = store(app, |s| s.patched(&Value::Object(undo))) { state::log(&e); }
    state::lock(&NEWS).going.retain(|k| !keys.iter().any(|x| x == k));
    let _ = app.emit("setting-refused", json!({ "keys": keys, "message": why }));
}

/// Of what Windows refused, only what this change asked for: the setting, what it was before, and why.
fn undone(old: &Settings, new: &Settings, failed: Vec<state::Failure>) -> Vec<(&'static str, bool, String)> {
    let first = first_start(old, new);
    failed.into_iter().filter_map(|(key, why)| {
        let (now, was) = match key {
            // Not "hide_taskbar": Explorer is often busy for a moment, above all after a sign-in. The wish stays, `state` keeps
            // trying, and the switch says why it is not done yet. Taken back, it would stay off for good.
            "win_key" => (new.win_key, old.win_key),
            "space_preview" => (new.space_preview, old.space_preview),
            "autostart" => (new.autostart, old.autostart),
            _ => return None,
        };
        let was = was && !first; // before the button nothing was on
        let asked = if key == "autostart" { now != was } else { now && !was };
        asked.then_some((key, was, why))
    }).collect()
}

/// Let Windows follow, and take back what it refused. Then once more: the attempt to get a new key has cost the old ones.
/// Returns what went back, and what does not work in the end.
fn follow(old: &Settings, new: &Settings, mut apply: impl FnMut() -> Vec<state::Failure>, back: impl FnOnce(&[(&'static str, bool, String)]) -> Result<(), String>) -> Result<(Option<String>, Vec<state::Failure>), String> {
    let failed = apply();
    let undo = undone(old, new, failed.clone());
    let Some(why) = undo.first().map(|u| u.2.clone()) else { return Ok((None, failed)) };
    back(&undo)?;
    Ok((Some(why), apply()))
}

/// The one way to change settings while the app runs: also makes Windows follow, and takes a switch back when Windows refuses.
pub fn change(app: &AppHandle, f: impl FnOnce(&Settings) -> Result<Settings, String>) -> Result<Settings, String> {
    let (old, new) = store(app, f)?;
    if (old.skin, old.theme) != (new.skin, new.theme) { windows_ui::dress(app); }
    let system = |s: &Settings| (s.hide_taskbar, s.win_key, s.space_preview, s.autostart, s.icon_size, s.dock_hide, s.folders, s.hud);
    crate::begin(app); // the change that says `welcomed` is saved by now
    let first = first_start(&old, &new);
    if !first && system(&old) == system(&new) { return Ok(new); }
    let undo = |list: &[(&'static str, bool, String)]| list.iter().map(|(key, was, _)| (key.to_string(), json!(was))).collect::<serde_json::Map<_, _>>();
    let (why, _) = follow(&old, &new, || state::apply(app), |list| {
        if !first { return store(app, |s| s.patched(&Value::Object(undo(list)))).map(|_| ()); }
        // Everything else has started: what did not says so at its own switch.
        for one in list { take_back(app, undo(std::slice::from_ref(one)), &one.2); }
        Ok(())
    })?;
    match why {
        Some(why) if !first => Err(why),
        _ => Ok(state::lock(&app.state::<state::AppState>().settings).clone()),
    }
}

/// A safe run of somebody who has not pressed Start yet: no welcome, and the file still says that it has to come.
static UNSEEN: AtomicBool = AtomicBool::new(false);
pub fn without_welcome(s: &mut Settings) {
    UNSEEN.store(!s.welcomed, SeqCst);
    s.welcomed = true;
}
fn for_file(s: &Settings, unseen: bool) -> Settings { Settings { welcomed: s.welcomed && !unseen, ..s.clone() } }
/// The button Start was pressed, in this run or before. Nothing is loaded from the internet by itself until then.
pub fn started(app: &AppHandle) -> bool { state::lock(&app.state::<state::AppState>().settings).welcomed && !UNSEEN.load(SeqCst) }

pub fn first_pins() -> Vec<Pin> { dock::first_pins() }

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("mac_into_pc-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn patch_changes_only_what_it_names_and_ignores_unknown_keys() {
        let s = Settings::default().patched(&json!({ "skin": "smoke", "clock24": true, "no_such_key": 5 })).unwrap();
        assert_eq!(s, Settings { skin: Skin::Smoke, clock24: true, ..Settings::default() });
    }

    #[test]
    fn bad_values_are_refused_and_nothing_of_the_patch_is_kept() {
        let s = Settings::default();
        for bad in [json!({ "theme": "pink" }), json!({ "hide_taskbar": "yes" }), json!({ "accent": "red" }), json!({ "accent": "#12345g" }),
            json!({ "icon_size": "big" }), json!({ "dock_hide": 1 }), json!({ "pins": [{ "id": "a" }] }), json!([1]), json!(null),
            json!({ "pins": [{ "id": "a", "name": "A", "target": "x", "kind": "app" }, { "id": "a", "name": "B", "target": "y", "kind": "app" }] })] {
            assert!(s.patched(&bad).is_err(), "{bad}");
        }
        assert!(s.patched(&json!({ "clock24": true, "theme": "pink" })).is_err());
        assert_eq!(s.patched(&json!({ "accent": "#3A6EA5" })).unwrap().accent, "#3a6ea5");
    }

    #[test]
    fn icon_size_is_kept_between_36_and_72() {
        for (given, kept) in [(json!(10), 36), (json!(36), 36), (json!(50.6), 51), (json!(72), 72), (json!(900), 72), (json!(-3), 36)] {
            assert_eq!(Settings::default().patched(&json!({ "icon_size": given })).unwrap().icon_size, kept);
        }
    }

    #[test]
    fn json_names_and_defaults_match_the_contract() {
        assert_eq!(serde_json::to_value(Settings::default()).unwrap(), json!({
            "theme": "auto", "skin": "glass", "accent": "#3478f6", "hide_taskbar": true, "win_key": false, "space_preview": true, "autostart": false,
            "magnify": true, "icon_size": 54, "dock_hide": "maximized", "clock24": false, "clock_seconds": false, "welcomed": false, "pins": [],
            "tray": true, "bar_numbers": false, "bar_weather": false, "bar_percent": false, "screenshots": true, "dock_date": true, "dock_bin": true, "weather_place": null, "fahrenheit": false,
            "mac": true, "control_style": "mac", "banners": "mac", "note_stacks": true, "icon_style": "default", "icon_pack": "auto", "icon_tiles": true,
            "icon_custom": {}, "apps_style": "window", "app_menus": true, "genie": true, "lights": true, "island": true,
            "finder": true, "finder_view": "icons", "finder_hidden": false, "frames": true, "cursor": true, "wallpaper": "", "wallpaper_battery": false,
            "saver_minutes": 10, "saver_lock": false, "saver_scene": "wallpaper", "lock_live": true, "lock_here": false, "lock_music": true, "lock_notes": true,
            "wallpaper_rest": false, "mission": true, "switcher": true,
            "caps": true, "folders": true, "desktop": true, "widgets": true, "widget_style": "auto", "hud": true, "glassy": true, "glass_amount": 50, "window_glass": false, "controls": [], "desktop_corner": true, "open_save_mac": true, "open_large": true, "large_apps": {} }));
    }

    #[test]
    fn everybody_gets_the_apps_window_once_and_the_full_screen_only_when_chosen_again() {
        let d = folder("apps");
        std::fs::write(d.join("settings.json"), br#"{"mac":true,"apps_view":"full","clock24":true,"finder":true,"caps":true}"#).unwrap();
        let s = load(&d, || panic!("not a first run"));
        assert_eq!((s.apps_style, s.clock24), (AppsStyle::Window, true));
        let full = s.patched(&json!({ "apps_style": "full" })).unwrap();
        save(&d, &full).unwrap();
        assert!(!std::fs::read_to_string(d.join("settings.json")).unwrap().contains("apps_view"), "the old key is gone");
        assert_eq!(load(&d, Vec::new).apps_style, AppsStyle::Full);
        assert!(s.patched(&json!({ "apps_style": "tiny" })).is_err());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn the_first_size_of_the_dock_becomes_that_of_a_mac_once() {
        let size = |file: &str| parse(file.as_bytes()).unwrap().icon_size;
        assert_eq!((size(r#"{"mac":true,"icon_size":48}"#), size(r#"{"mac":true,"icon_size":60}"#), size("{}")), (54, 60, 54));
        assert_eq!(size(r#"{"mac":true,"icon_size":48,"lock_live":true}"#), 48, "chosen since");
    }

    #[test]
    fn what_was_in_the_menu_bar_before_its_switches_came_stays_there() {
        let bar = |file: &str| { let s = parse(file.as_bytes()).unwrap(); (s.bar_weather, s.bar_percent) };
        const PLACE: &str = r#""weather_place":{"name":"Springfield","region":"","lat":10.0,"lon":20.0,"zone":""}"#;
        assert_eq!(bar("{}"), (false, false));
        assert_eq!(bar(&format!("{{{PLACE}}}")), (true, false), "a place was chosen: its weather was in the bar");
        assert_eq!(bar(r#"{"weather_place":null,"bar_numbers":true}"#), (false, true), "the percent went with the numbers");
        assert_eq!(bar(&format!(r#"{{{PLACE},"bar_numbers":true,"bar_weather":false,"bar_percent":false}}"#)), (false, false), "switched off since");
        assert_eq!(bar(r#"{"bar_weather":true,"bar_percent":true}"#), (true, true));
        // And only once: what is saved has both switches.
        let place = parse(format!("{{{PLACE}}}").as_bytes()).unwrap().patched(&json!({ "bar_weather": false })).unwrap();
        assert!(place.weather_place.is_some() && !parse(&serde_json::to_vec(&place).unwrap()).unwrap().bar_weather);
    }

    #[test]
    fn the_first_blue_of_older_versions_becomes_the_blue_of_today() {
        let accent = |file: &str| parse(file.as_bytes()).unwrap().accent;
        assert_eq!(accent(r##"{"mac":true,"accent":"#0088ff"}"##), BLUE);
        assert_eq!(accent(r##"{"mac":true,"accent":"#0088FF"}"##), BLUE);
        assert_eq!(accent(r##"{"mac":true,"accent":"#a550a7"}"##), "#a550a7", "chosen");
        assert_eq!(accent(r#"{"mac":true,"accent":"wallpaper"}"#), "wallpaper");
        let amount = |v: serde_json::Value| Settings::default().patched(&json!({ "glass_amount": v })).unwrap().glass_amount;
        assert_eq!((amount(json!(33.4)), amount(json!(-5)), amount(json!(400))), (33, 0, 100));
        assert_eq!(Settings::default().patched(&json!({ "controls": ["wifi", "wifi", "", "No Such", "now_playing"] })).unwrap().controls, ["wifi", "now_playing"]);
    }

    #[test]
    fn an_older_file_keeps_the_taskbar_its_owner_kept_and_gets_the_welcome_again() {
        let read = |file: &str| { let s = parse(file.as_bytes()).unwrap(); (s.hide_taskbar, s.welcomed) };
        assert_eq!(read(r#"{"mac":true,"hide_taskbar":false,"welcomed":true}"#), (false, false), "chosen");
        assert_eq!(read(r#"{"mac":true,"hide_taskbar":true,"welcomed":true}"#), (true, false));
        assert_eq!(read(r#"{"mac":true,"hide_taskbar":false,"welcomed":false}"#), (true, false), "only what stood there by itself");
        assert_eq!(read(r#"{"mac":true,"welcomed":true}"#), (true, false));
        assert_eq!(read(r#"{"finder":true,"hide_taskbar":false,"welcomed":true}"#), (false, false), "before the title strips: the taskbar stays as chosen, the sheet comes");
        assert_eq!(read(r#"{"finder":true,"caps":false,"hide_taskbar":false,"welcomed":true}"#), (false, true), "a file of today stays as it is");
        assert_eq!(read(r#"{"finder":true,"caps":true,"hide_taskbar":true,"welcomed":true}"#), (true, true));
        assert_eq!(read(r#"{"finder":true,"hide_taskbar":false,"welcomed":false}"#), (false, false), "chosen on the sheet, not started yet");
        let d = folder("none");
        let s = load(&d, Vec::new);
        assert_eq!((s.hide_taskbar, s.welcomed), (true, false), "no file");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn only_what_was_just_asked_for_goes_back() {
        let on = Settings { welcomed: true, ..Settings::default() };
        let off = Settings { lights: false, hide_taskbar: false, ..on.clone() };
        assert_eq!(turned_on(&off, &on), ["lights"]);
        assert_eq!(turned_on(&on, &off), [""; 0]);
        let sheet = Settings { welcomed: false, cursor: false, ..on.clone() };
        assert_eq!(turned_on(&sheet, &Settings { welcomed: true, ..sheet.clone() }), ["frames", "lights", "switcher", "mission", "genie", "screenshots", "tray", "banners", "caps", "folders", "desktop", "hud", "glassy", "open_save_mac"], "the button asks for all that is on");
        let theirs = Settings { banners: Banners::TopRight, ..on.clone() };
        assert_eq!((turned_on(&theirs, &on), turned_on(&on, &theirs)), (vec!["banners"], vec![]));
        assert!(on.patched(&json!({ "banners": off_value("banners"), "genie": off_value("genie") })).is_ok_and(|s| s.banners == Banners::Windows && !s.genie));

        let no = |key| (key, "No.".to_string());
        let all = || vec![no("hide_taskbar"), no("space_preview"), no("autostart")];
        assert_eq!(undone(&off, &on, all()), [], "only the user switches the taskbar back on");
        let space = Settings { space_preview: false, ..on.clone() };
        assert_eq!(undone(&space, &on, all()), [("space_preview", false, "No.".into())]);
        assert_eq!(undone(&on, &off, all()), []);
        let auto = Settings { autostart: true, ..on.clone() };
        assert_eq!(undone(&auto, &on, all()), [("autostart", true, "No.".into())], "it could not be switched off");
        let first = undone(&Settings { welcomed: false, ..auto.clone() }, &auto, all());
        assert_eq!(first.iter().map(|u| (u.0, u.1)).collect::<Vec<_>>(), [("space_preview", false), ("autostart", false)]);
    }

    #[test]
    fn a_part_that_fails_later_takes_back_a_fresh_switch_only() {
        let (t, soon) = (Instant::now(), Duration::from_secs(2));
        let mut n = News { asked: vec![("frames", t), ("mission", t)], ..News::new() };
        assert_eq!(n.back(&["switcher", "mission"], t + soon), ["mission"]);
        assert_eq!(n.back(&["switcher", "mission"], t + soon), [""; 0], "once");
        assert_eq!(n.back(&["frames"], t + JUST_NOW), [""; 0], "it had been running");
        assert!(n.asked.is_empty());
    }

    #[test]
    fn a_wish_that_does_not_run_is_kept_and_said_until_it_runs() {
        let (on, t) = (Settings { welcomed: true, ..Settings::default() }, Instant::now());
        let off = Settings { genie: false, ..on.clone() };
        let mut n = News::new();
        // An ordinary start: nobody has just switched it on.
        assert_eq!(n.back(&["genie"], t), [""; 0]);
        assert!(n.idles(&["genie"], &on, "No."));
        assert!(!n.idles(&["genie"], &on, "No."), "the same again is no news");
        assert_eq!(n.idle.get("genie").map(String::as_str), Some("No."));
        assert!(n.runs(&["genie"]) && !n.runs(&["genie"]) && n.idle.is_empty());
        // Switched off, it owes nothing.
        assert!(!n.idles(&["genie"], &off, "No."));
        n.idles(&["genie"], &on, "No.");
        assert!(n.saved(&on, &off, t) && n.idle.is_empty());
        // Switched on just now: it goes back, and until then nothing else is said.
        n.saved(&off, &on, t);
        assert_eq!(n.back(&["genie"], t), ["genie"]);
        assert!(!n.idles(&["genie"], &on, "No."));
        n.saved(&on, &off, t);
        assert!(n.going.is_empty());
    }

    /// The key hook as in state.rs: the old one goes before the new one comes, and only a change of the wish tries again.
    #[derive(Default)]
    struct Keys { held: Option<(bool, bool)> }
    impl Keys {
        fn apply(&mut self, s: &Settings, works: impl Fn((bool, bool)) -> bool) -> Vec<state::Failure> {
            let want = (s.win_key, s.space_preview);
            if self.held == Some(want) { return Vec::new(); }
            self.held = Some(want).filter(|w| *w != (false, false) && works(*w));
            if self.held.is_some() || want == (false, false) { return Vec::new(); }
            [(want.0, "win_key"), (want.1, "space_preview")].into_iter().filter(|(on, _)| *on).map(|(_, k)| (k, "No.".to_string())).collect()
        }
    }

    #[test]
    fn a_new_key_that_is_refused_does_not_cost_the_old_one() {
        let old = Settings { welcomed: true, space_preview: true, win_key: false, ..Settings::default() };
        let new = Settings { win_key: true, ..old.clone() };
        let now = std::cell::RefCell::new(new.clone());
        let mut keys = Keys { held: Some((false, true)) };
        let (why, failed) = follow(&old, &new, || keys.apply(&now.borrow(), |w| !w.0), |list| {
            assert_eq!(list, [("win_key", false, "No.".to_string())], "Space was on before and stays on");
            now.borrow_mut().win_key = false;
            Ok(())
        }).unwrap();
        assert_eq!((why.as_deref(), failed, keys.held), (Some("No."), vec![], Some((false, true))), "Space works again");

        let mut tries = 0;
        let (why, _) = follow(&old, &new, || { tries += 1; Vec::new() }, |_| panic!("nothing was refused")).unwrap();
        assert_eq!((why, tries), (None, 1));
    }

    #[test]
    fn a_safe_run_never_says_that_somebody_was_welcomed() {
        let s = Settings { welcomed: true, clock24: true, ..Settings::default() };
        assert_eq!(for_file(&s, true), Settings { welcomed: false, clock24: true, ..Settings::default() });
        assert_eq!(for_file(&s, false), s);
        assert!(!for_file(&Settings { welcomed: false, ..s.clone() }, false).welcomed);
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let d = folder("damaged");
        std::fs::write(d.join("settings.json"), b"{ \"theme\": \"dark\", ").unwrap();
        let pin = Pin { id: "p1".into(), name: "A".into(), target: "a.exe".into(), kind: PinKind::App };
        let s = load(&d, || vec![pin.clone()]);
        assert_eq!(s, Settings { pins: vec![pin], ..Settings::default() });
        assert_eq!(std::fs::read(d.join("settings.bad.json")).unwrap(), b"{ \"theme\": \"dark\", ");
        assert_eq!(load(&d, Vec::new), s, "the new file is good");
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn saved_settings_come_back_and_one_bad_value_costs_only_itself() {
        let d = folder("saved");
        let s = Settings { theme: Theme::Dark, icon_size: 60, welcomed: true, ..Settings::default() };
        save(&d, &s).unwrap();
        save(&d, &s).unwrap(); // over an existing file
        assert_eq!(load(&d, || panic!("not a first run")), s);
        std::fs::write(d.join("settings.json"), br#"{"theme":"pink","clock24":true,"finder":true}"#).unwrap();
        assert_eq!(load(&d, Vec::new), Settings { clock24: true, ..Settings::default() });
        assert!(!d.join("settings.bad.json").exists());
        let _ = std::fs::remove_dir_all(d);
    }
}
