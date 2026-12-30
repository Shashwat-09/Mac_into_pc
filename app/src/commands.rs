//! Everything the pages can ask for. Names and arguments are those of CONTRACT.md.
//! Whatever touches Windows runs on a blocking worker, so the UI thread never waits.
use crate::{
    dock::{self, DockItem},
    finder,
    look::{self, Look},
    mouse::CssRect,
    settings::{self, PinKind, Settings},
    state::{self, lock, AppState},
    windows_ui,
};
use serde_json::Value;
use std::{path::Path, sync::{atomic::Ordering::SeqCst, Mutex, OnceLock}};
use tauri::{AppHandle, Emitter, Manager, State, WebviewWindow};
use vt_system::Status;
use vt_win::WindowInfo;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::{FOLDERID_CommonPrograms, FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Profile};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsWindow};

pub async fn run<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|_| "Something went wrong inside Mac_into_pc. Try again.".to_string())?
}

// ---------- settings and look ----------
#[tauri::command]
pub fn get_settings(st: State<'_, AppState>) -> Settings { lock(&st.settings).clone() }

#[tauri::command]
pub async fn set_settings(app: AppHandle, patch: Value) -> Result<Settings, String> {
    run(move || settings::change(&app, |s| s.patched(&patch))).await
}

#[tauri::command]
pub fn look(st: State<'_, AppState>) -> Look { lock(&st.look).clone() }

// ---------- control panel ----------
#[tauri::command]
pub async fn status(app: AppHandle) -> Result<Status, String> {
    run(move || {
        let st = app.state::<AppState>();
        let known = lock(&st.status).clone();
        Ok(known.unwrap_or_else(|| {
            let now = vt_system::status();
            *lock(&st.status) = Some(now.clone());
            now
        }))
    })
    .await
}

enum Control { Volume(u8), Muted(bool), Brightness(u8), Wifi(bool), Bluetooth(bool), Dark(bool), Awake(bool), Media(String), Power(String) }

fn control(name: &str, value: &Value) -> Result<Control, String> {
    let bad = || {
        let mut letters = name.chars();
        let first: String = letters.next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
        format!("{first}{} cannot be set to that.", letters.as_str())
    };
    let flag = || value.as_bool().ok_or_else(bad);
    let level = || value.as_f64().filter(|v| (0.0..=100.0).contains(v)).map(|v| v.round() as u8).ok_or_else(bad);
    let word = || value.as_str().map(str::to_string).ok_or_else(bad);
    Ok(match name {
        "volume" => Control::Volume(level()?),
        "muted" => Control::Muted(flag()?),
        "brightness" => Control::Brightness(level()?),
        "wifi" => Control::Wifi(flag()?),
        "bluetooth" => Control::Bluetooth(flag()?),
        "dark" => Control::Dark(flag()?),
        "awake" => Control::Awake(flag()?),
        "media" => Control::Media(word()?),
        "power" => Control::Power(word()?),
        _ => return Err("There is no such control.".into()),
    })
}

fn set(app: &AppHandle, from: &str, name: &str, what: Control) -> Result<(), String> {
    if let Control::Power(p) = &what {
        if from != "panel" { return Err("Only the control panel can do that.".into()); }
        // The page asks first and waits a second. This holds even if a key reaches it while it is closing or not yet painted.
        if !windows_ui::may_power(app, p) { return Err("Open the menu again to do that.".into()); }
        if p == "lock" { return crate::saver::lock_pc(app); }
    }
    let st = app.state::<AppState>();
    let ticket = {
        let mut turns = lock(&st.control_turn);
        let n = turns.entry(name.to_string()).or_default();
        *n += 1;
        *n
    };
    {
        let _one_at_a_time = lock(&st.control);
        // A slider sends many values: once a newer one is waiting, this one is not worth the time. Three times Next are three songs.
        if name != "media" && lock(&st.control_turn).get(name) != Some(&ticket) { return Ok(()); }
        st.status_turn.fetch_add(1, SeqCst);
        match &what {
            Control::Volume(v) => vt_system::audio::set_level(*v),
            Control::Muted(b) => vt_system::audio::set_muted(*b),
            Control::Brightness(v) => vt_system::display::set_brightness(*v),
            Control::Wifi(b) => vt_system::network::set_wifi(*b),
            Control::Bluetooth(b) => vt_system::network::set_bluetooth(*b),
            Control::Dark(b) => vt_system::display::set_dark_mode(*b),
            Control::Awake(b) => vt_system::power::set_keep_awake(*b),
            Control::Media(c) => vt_system::media::command(c),
            Control::Power(p) => vt_system::power::action(p),
        }
        .map_err(|e| state::plain(e, "Windows did not accept that change."))?;
        st.status_turn.fetch_add(1, SeqCst);
    }
    // Show the new value at once instead of after the next reading.
    let shown = {
        let mut known = lock(&st.status);
        known.as_mut().map(|s| {
            match what {
                Control::Volume(v) => if let Some(x) = s.volume.as_mut() { x.level = v },
                Control::Muted(b) => if let Some(x) = s.volume.as_mut() { x.muted = b },
                Control::Brightness(v) => if s.brightness.is_some() { s.brightness = Some(v) },
                Control::Wifi(b) => s.wifi.on = b,
                Control::Bluetooth(b) => s.bluetooth.on = b,
                Control::Dark(b) => s.dark_mode = b,
                Control::Awake(b) => s.keep_awake = b,
                Control::Media(c) if c == "playpause" => if let Some(m) = s.media.as_mut() { m.playing = !m.playing },
                Control::Media(_) | Control::Power(_) => {}
            }
            s.clone()
        })
    };
    if let Some(s) = shown {
        let _ = app.emit("status-changed", &s);
        look::change(app, |l| l.dark = s.dark_mode);
    }
    Ok(())
}

#[tauri::command]
pub async fn set_control(app: AppHandle, window: WebviewWindow, name: String, value: Value) -> Result<(), String> {
    let what = control(&name, &value)?;
    let from = window.label().to_string();
    run(move || set(&app, &from, &name, what)).await
}

/// The networks in reach, for Control Center. scan: Windows looks anew, and what it finds is in the answers some seconds later.
#[tauri::command]
pub async fn wifi_networks(scan: bool) -> Result<vt_system::network::Around, String> { run(move || Ok(vt_system::network::around(scan))).await }
/// Only a network that Windows has a profile of. Whether it worked is seen in the list.
#[tauri::command]
pub async fn wifi_join(name: String) -> Result<(), String> { run(move || vt_system::network::join(&name)).await }

/// For what is drawn without a page. Power stays with the control panel, which asks first. From a worker thread.
#[allow(dead_code)] // until the native parts use it
pub fn set_from(app: &AppHandle, from: &str, name: &str, value: &Value) -> Result<(), String> {
    match control(name, value)? {
        Control::Power(_) => Err("Only the control panel can do that.".into()),
        what => set(app, from, name, what),
    }
}

// ---------- windows of other apps ----------
#[tauri::command]
pub async fn windows() -> Result<Vec<WindowInfo>, String> { run(|| Ok(vt_win::list_windows())).await }

/// The last app the user had in front, also while one of our own windows has the focus.
#[tauri::command]
pub async fn front(app: AppHandle) -> Result<Option<WindowInfo>, String> {
    run(move || {
        let known = lock(&app.state::<AppState>().front).clone();
        Ok(known.filter(|w| unsafe { IsWindow(Some(HWND(w.hwnd as _))) }.as_bool()))
    })
    .await
}

#[tauri::command]
pub async fn window_action(app: AppHandle, hwnd: i64, action: String) -> Result<(), String> {
    run(move || {
        let in_front = || {
            unsafe { GetForegroundWindow() }.0 as i64 == hwnd
                || lock(&app.state::<AppState>().front).as_ref().is_some_and(|w| w.hwnd == hwnd && w.focused)
        };
        let done = match action.as_str() {
            "focus" => { crate::genie::pour_out(hwnd); vt_win::focus_window(hwnd) }
            "minimize" => vt_win::minimize_window(hwnd),
            "close" => vt_win::close_window(hwnd),
            "toggle" if in_front() => vt_win::minimize_window(hwnd),
            "toggle" => { crate::genie::pour_out(hwnd); vt_win::focus_window(hwnd) }
            _ => return Err("Windows cannot do that with a window.".into()),
        };
        if done { Ok(()) } else { Err("That window did not respond.".into()) }
    })
    .await
}

#[tauri::command]
pub async fn show_desktop() -> Result<(), String> {
    run(|| {
        vt_win::show_desktop();
        Ok(())
    })
    .await
}

// ---------- folders: in our Finder, or with Explorer as before ----------
/// What our Finder shows for something that Explorer would open; "" is its start folder. None: no folder, or one that only
/// Explorer can show, like the network. The entry "File Explorer" in the list of apps stays Explorer as well.
fn folder_of(target: &str, args: Option<&str>) -> Option<String> {
    if args.is_some_and(|a| !a.trim().is_empty()) { return None; }
    let target = target.trim();
    let known = |id| dock::known_folder(id).map(|p| p.to_string_lossy().into_owned());
    match target.to_lowercase().as_str() {
        "explorer.exe" | "c:\\windows\\explorer.exe" => Some(String::new()),
        "shell:recent" => Some("mac_into_pc:recents".into()),
        "shell:mycomputerfolder" => Some("mac_into_pc:computer".into()),
        "shell:recyclebinfolder" => Some("mac_into_pc:trash".into()),
        "shell:personal" => known(&FOLDERID_Documents),
        "shell:desktop" => known(&FOLDERID_Desktop),
        "shell:downloads" => known(&FOLDERID_Downloads),
        "shell:profile" => known(&FOLDERID_Profile),
        // The folder that stands as Applications at the side of the Finder, else the one of the Start menu.
        "shell:appsfolder" => vt_files::places::places().favourites.into_iter().find(|p| p.sign == "apps").map(|p| p.path).or_else(|| known(&FOLDERID_CommonPrograms)),
        _ => (Path::new(target).is_absolute() && Path::new(target).is_dir()).then(|| target.to_string()),
    }
}

/// None as well while the setting `finder` is off: then everything stays with Explorer.
pub fn our_folder(app: &AppHandle, target: &str, args: Option<&str>) -> Option<String> {
    if lock(&app.state::<AppState>().settings).finder { folder_of(target, args) } else { None }
}

pub fn open_folder(app: &AppHandle, path: &str) -> Result<(), String> { finder::open(app, Some(path).filter(|p| !p.is_empty())) }

pub fn open_target(app: &AppHandle, target: &str, args: Option<&str>) -> Result<(), String> {
    if let Some(path) = our_folder(app, target, args) { return open_folder(app, &path); }
    // Somebody chose File Explorer itself in the list of apps: that window stays theirs.
    if target.to_lowercase().ends_with("microsoft.windows.explorer") { crate::folders::by_name(); }
    vt_win::launch(target, args).map_err(|e| state::plain(e, "That could not be opened."))
}

/// The folder of a file, with the file chosen.
pub fn show_file(app: &AppHandle, path: &str) -> Result<(), String> {
    let p = Path::new(path);
    if path.contains('"') || !p.is_absolute() || !p.exists() { return Err("That file is no longer there.".into()); }
    if lock(&app.state::<AppState>().settings).finder { return finder::open(app, Some(path)); }
    let explorer = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into()) + "\\explorer.exe";
    let mut cmd = std::process::Command::new(explorer);
    std::os::windows::process::CommandExt::raw_arg(&mut cmd, format!("/select,\"{path}\""));
    cmd.spawn().map(|_| ()).map_err(|e| state::plain(e.to_string(), "Explorer did not open."))
}

#[tauri::command]
pub async fn launch(app: AppHandle, target: String, args: Option<String>) -> Result<(), String> { run(move || open_target(&app, &target, args.as_deref())).await }

/// Set once at the start. The card of a screenshot calls `reveal` as well, and has only the path.
pub static APP: OnceLock<AppHandle> = OnceLock::new();

#[tauri::command]
pub async fn reveal(path: String) -> Result<(), String> { run(move || show_file(APP.get().ok_or("Mac_into_pc is still starting. Try again.")?, &path)).await }

// ---------- dock ----------
#[tauri::command]
pub async fn dock_items(app: AppHandle) -> Result<Vec<DockItem>, String> {
    run(move || {
        let st = app.state::<AppState>();
        let windows = vt_win::list_windows();
        let pins = lock(&st.settings).pins.clone();
        let items = dock::merge(&pins, &windows, &mut lock(&st.dock_seen));
        Ok(items)
    })
    .await
}

#[tauri::command]
pub async fn dock_pin(app: AppHandle, target: String, name: String, kind: String) -> Result<(), String> {
    let kind = match kind.as_str() {
        "app" => PinKind::App,
        "folder" => PinKind::Folder,
        _ => return Err("Only apps and folders can stand on the dock.".into()),
    };
    if target.trim().is_empty() { return Err("There is nothing to pin.".into()); }
    run(move || {
        // The dock page does not know where this folder is on this PC.
        let target = if kind == PinKind::Folder && target == "shell:Downloads" {
            dock::known_folder(&FOLDERID_Downloads).ok_or("Windows did not say where Downloads is.")?.to_string_lossy().into_owned()
        } else { target };
        if kind == PinKind::Folder && !Path::new(&target).is_dir() { return Err("That folder is no longer there.".into()); }
        let before = lock(&app.state::<AppState>().settings).pins.clone();
        let after = settings::change(&app, |s| Ok(Settings { pins: dock::add(&s.pins, &target, &name, kind), ..s.clone() }))?;
        if after.pins == before { let _ = app.emit("windows-changed", ()); } // already pinned: the dock still hears back
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn dock_unpin(app: AppHandle, id: String) -> Result<(), String> {
    run(move || {
        settings::change(&app, |s| Ok(Settings { pins: s.pins.iter().filter(|p| p.id != id).cloned().collect(), ..s.clone() })).map(|_| ())
    })
    .await
}

#[tauri::command]
pub async fn dock_reorder(app: AppHandle, ids: Vec<String>) -> Result<(), String> {
    run(move || settings::change(&app, |s| Ok(Settings { pins: dock::reorder(&s.pins, &ids), ..s.clone() })).map(|_| ())).await
}

/// Newest first.
#[tauri::command]
pub async fn folder_items(path: String, limit: usize) -> Result<Vec<vt_files::Item>, String> {
    run(move || vt_files::list_folder(Path::new(&path), limit.min(500)).map_err(|e| state::plain(e, "That folder could not be read."))).await
}

// ---------- search ----------
#[tauri::command]
pub async fn search(app: AppHandle, q: String, kinds: Option<Vec<vt_search::Kind>>) -> Result<Vec<vt_search::Hit>, String> {
    run(move || Ok(app.state::<AppState>().engine.query_of(&q, 9, &kinds.unwrap_or_default()))).await
}

#[tauri::command]
pub async fn apps(app: AppHandle) -> Result<Vec<vt_search::AppEntry>, String> {
    run(move || Ok(app.state::<AppState>().engine.apps())).await
}

// ---------- quick look ----------
#[tauri::command]
pub async fn quicklook(app: AppHandle, path: String) -> Result<(), String> {
    run(move || windows_ui::open_quicklook(&app, Path::new(&path))).await
}

#[tauri::command]
pub fn quicklook_current(st: State<'_, AppState>) -> Option<vt_files::Preview> { lock(&st.current).clone() }

// ---------- our own windows ----------
#[tauri::command]
pub async fn panel_current(app: AppHandle) -> Result<Value, String> { run(move || Ok(windows_ui::panel_view(&app))).await }

#[tauri::command]
pub async fn search_current(app: AppHandle) -> Result<Value, String> { run(move || Ok(windows_ui::opening(&app, "search"))).await }

#[tauri::command]
pub async fn apps_current(app: AppHandle) -> Result<Value, String> { run(move || Ok(windows_ui::opening(&app, "apps"))).await }

#[tauri::command]
pub async fn open_panel(app: AppHandle, view: String, x: f64) -> Result<(), String> {
    run(move || windows_ui::open_panel(&app, &view, if x.is_finite() { x } else { 0.0 })).await
}

#[tauri::command]
pub async fn open_window(app: AppHandle, name: String, page: Option<String>) -> Result<(), String> {
    run(move || match name.as_str() {
        "search" => windows_ui::open_search(&app),
        "launchpad" => windows_ui::open_launchpad(&app),
        "settings" => open_settings(&app, page),
        _ => Err("There is no such window.".into()),
    })
    .await
}

static PAGE: Mutex<Option<String>> = Mutex::new(None);

/// `page`: the name of a page as it stands at the side of the window. None: the one that is open.
pub fn open_settings(app: &AppHandle, page: Option<String>) -> Result<(), String> {
    let named = page.is_some();
    if named { *lock(&PAGE) = page; } // before the window exists: its page asks as soon as it does
    windows_ui::open_settings(app)?;
    if named { let _ = app.emit("settings-page", ()); }
    // "Hide" in the menu of the app has minimized it, and showing it does not change that.
    if let Some(w) = app.get_webview_window("settings").filter(|w| w.is_minimized().unwrap_or(false)) {
        if let Some(h) = windows_ui::hwnd(&w) { vt_win::focus_window(h.0 as i64); }
    }
    Ok(())
}

/// The page the settings window should open, once. Asked at its start and at `settings-page`.
#[tauri::command]
pub fn settings_page() -> Option<String> { lock(&PAGE).take() }

#[tauri::command]
pub async fn close_me(app: AppHandle, window: WebviewWindow) -> Result<(), String> {
    let label = window.label().to_string();
    if matches!(label.as_str(), "menubar" | "dock") { return Err("The bars stay open.".into()); }
    run(move || {
        if windows_ui::is_finder(&label) { return window.close().map_err(|e| state::plain(e.to_string(), "The window did not close.")); }
        windows_ui::hide(&app, &label);
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn resize_me(app: AppHandle, window: WebviewWindow, w: f64, h: f64) -> Result<(), String> {
    let label = window.label().to_string();
    run(move || windows_ui::resize(&app, &label, w, h)).await
}

/// Where the calling bar takes the mouse, and of the dock its plate at rest. Only stored here: the mouse thread does the rest.
#[tauri::command]
pub fn hot_rects(app: AppHandle, window: WebviewWindow, rects: Vec<CssRect>, plate: Option<CssRect>) -> Result<(), String> {
    if !matches!(window.label(), "menubar" | "dock") { return Err("Only the bars take the mouse in parts.".into()); }
    crate::mouse::hot(&app, window.label(), rects, plate);
    Ok(())
}

#[tauri::command]
pub async fn quit(app: AppHandle) -> Result<(), String> {
    run(move || {
        state::shutdown(&app);
        app.exit(0);
        Ok(())
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn folders_go_to_the_finder_and_everything_else_as_before() {
        let dir = std::env::temp_dir().join(format!("mac_into_pc-folders-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("Plans.exe")).unwrap();
        std::fs::write(dir.join("a.txt"), "a").unwrap();
        let at = |name: &str| dir.join(name).to_string_lossy().into_owned();
        assert_eq!(folder_of(&at("Plans.exe"), None), Some(at("Plans.exe")), "a folder, whatever its name");
        assert_eq!((folder_of(&at("a.txt"), None), folder_of(&at("gone"), None)), (None, None), "files open with their programs");
        for (target, path) in [("C:\\Windows\\explorer.exe", ""), ("explorer.exe", ""), ("shell:Recent", "mac_into_pc:recents"), ("shell:MyComputerFolder", "mac_into_pc:computer"), ("shell:RecycleBinFolder", "mac_into_pc:trash")] {
            assert_eq!(folder_of(target, None).as_deref(), Some(path), "{target}");
        }
        for target in ["shell:NetworkPlacesFolder", "shell:AppsFolder\\Microsoft.Windows.Explorer", "ms-settings:about", "taskmgr.exe", "https://example.com/", "C:", "", "Windows"] {
            assert_eq!(folder_of(target, None), None, "{target}");
        }
        assert_eq!(folder_of("explorer.exe", Some("/select,x")), None);
        assert!(folder_of("shell:Profile", None).is_some_and(|p| Path::new(&p).is_dir()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn control_values_are_checked_before_anything_happens() {
        assert!(matches!(control("volume", &json!(40.4)), Ok(Control::Volume(40))));
        assert!(matches!(control("awake", &json!(true)), Ok(Control::Awake(true))));
        assert_eq!(control("volume", &json!(101)).err().as_deref(), Some("Volume cannot be set to that."));
        for (name, bad) in [("volume", json!(101)), ("volume", json!("40")), ("muted", json!(1)), ("media", json!(3)), ("brightness", json!(-1)), ("volumes", json!(1))] {
            assert!(control(name, &bad).is_err(), "{name} {bad}");
        }
    }
}
