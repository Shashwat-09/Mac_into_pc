//! The icons of the Windows tray in our menu bar. The work is in vt_win::tray.
use crate::commands::run;
use crate::state::{self, lock, AppState};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use vt_win::shot::Pixels;
use vt_win::tray::{self, Button, Tray, TrayIcon};

/// There while the setting is on. Never dropped at exit: Windows takes the window away with the process.
static HOST: Mutex<Option<Arc<Tray>>> = Mutex::new(None);
fn host() -> Option<Arc<Tray>> { lock(&HOST).clone() }
fn list() -> Vec<TrayIcon> { host().map_or_else(Vec::new, |h| h.list()) }

enum Poke { Settings, Icons }
const GAP: Duration = Duration::from_millis(100);

/// It puts a window of ours before Explorer's tray, so not in a `--safe` run.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let (tx, rx) = channel();
    let (settings, app2) = (tx.clone(), app.clone());
    crate::native::hear(app, "settings-changed", move |_| { let _ = settings.send(Poke::Settings); });
    let _ = tx.send(Poke::Settings);
    let thread = std::thread::Builder::new().name("mac_into_pc tray list".into()).spawn(move || manage(&app2, rx, tx));
    if let Err(e) = thread { state::log(&format!("no thread for the tray icons: {e}")); }
}

fn manage(app: &AppHandle, pokes: Receiver<Poke>, tx: Sender<Poke>) {
    let mut told = Vec::new();
    while let Ok(first) = pokes.recv() {
        let settings = std::iter::once(first).chain(pokes.try_iter()).filter(|p| matches!(p, Poke::Settings)).count() > 0;
        if settings { let wanted = lock(&app.state::<AppState>().settings).tray; follow(app, wanted, &tx); }
        let now = list();
        if now != told {
            let _ = app.emit("tray-changed", &now);
            told = now;
        }
        std::thread::sleep(GAP); // what comes in meanwhile is told at once
    }
}

fn follow(app: &AppHandle, wanted: bool, tx: &Sender<Poke>) {
    if !wanted {
        let old = lock(&HOST).take();
        drop(old); // may take a moment, so not under the lock
    } else if host().is_none() {
        let tx = tx.clone();
        match tray::start(move || { let _ = tx.send(Poke::Icons); }) {
            Ok(tray) => { *lock(&HOST) = Some(Arc::new(tray)); crate::settings::runs(app, &["tray"]); }
            Err(e) => { state::log(&format!("no tray icons: {e}")); crate::settings::refused(app, &["tray"], e); }
        }
    }
}

/// PNG.
pub fn picture(id: &str) -> Option<Vec<u8>> { png(host()?.picture(id)?) }

fn png(p: Pixels) -> Option<Vec<u8>> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_raw(p.w, p.h, p.rgba)?.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[tauri::command]
pub async fn tray_items(_app: AppHandle) -> Result<Vec<TrayIcon>, String> { run(|| Ok(list())).await }

fn button(name: &str) -> Result<Button, String> {
    match name {
        "left" => Ok(Button::Left),
        "right" => Ok(Button::Right),
        "double" => Ok(Button::Double),
        _ => Err("There is no such mouse button.".into()),
    }
}

/// `button`: left, right or double. The menu of the icon opens at the mouse.
#[tauri::command]
pub async fn tray_click(_app: AppHandle, id: String, button: String) -> Result<(), String> {
    run(move || {
        let button = self::button(&button)?;
        let (x, y) = vt_win::cursor();
        host().ok_or("The tray icons are turned off.")?.click(&id, button, x, y)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_becomes_a_png() {
        let rgba = vec![255, 0, 0, 255, 0, 0, 0, 0];
        let file = png(Pixels { w: 2, h: 1, rgba: rgba.clone() }).expect("a file");
        assert_eq!(image::load_from_memory(&file).expect("a picture").to_rgba8().into_raw(), rgba);
        assert!(png(Pixels { w: 9, h: 9, rgba }).is_none());
    }

    #[test]
    fn buttons() {
        assert_eq!((button("left"), button("right"), button("double")), (Ok(Button::Left), Ok(Button::Right), Ok(Button::Double)));
        assert!(button("middle").is_err());
    }
}
