//! The pictures that the pages load from http://vt.localhost, for the parts that are drawn here. protocol.rs takes them from this file too, so
//! both show the same. Nothing is kept here: icons, thumbnails and the wallpaper each have one store, and what comes back is shared with it.
//!
//! None of these belongs on the thread of a window. "Slow" means that Windows or a disk is asked, which may take seconds; the others answer
//! from memory after the first time. `icon_later` and `later` bring the answer from the workers that also serve the pages.
use std::sync::Arc;
use tauri::{AppHandle, Manager};

use crate::{icons, look, notes, peek, protocol::{self, Pool}, state::AppState, tray};

pub type Bytes = Arc<Vec<u8>>;

/// `last`: false for an icon that only stands in for a better one: ask again after 1, 2, 4 seconds and so on, as ui/finder/folders.js does.
/// `passing`: right, but only now, like the bin.
pub struct Icon { pub data: Bytes, pub last: bool, pub passing: bool }

pub fn icon_size(size: u32) -> u32 { size.clamp(16, 1024) }
pub fn thumb_size(size: u32) -> u32 { size.clamp(16, 2048) }

/// The icon of an app, file, folder or drive in the style of the settings, PNG, `size` px wide. Slow: three seconds at most for each. All
/// of them are out of date when the settings change (`settings-changed`: icon_style, icon_pack, icon_tiles, icon_custom, accent).
pub fn icon(app: &AppHandle, target: &str, size: u32) -> Option<Bytes> { icon_of(app, target, size, None).map(|i| i.data) }
/// `dir`: it is a folder, "1" or the name of its mark ("downloads").
pub fn icon_of(app: &AppHandle, target: &str, size: u32, dir: Option<&str>) -> Option<Icon> { icons::styled(app, target, icon_size(size), dir).map(|a| told(app, a)) }
fn told(app: &AppHandle, a: icons::Answer) -> Icon { Icon { last: a.keep && icons::settled(app), passing: a.passing, data: a.data } }

/// The same from a worker; `done` runs there. What needs only a drawing of ours does not wait behind a program whose icon hangs.
pub fn icon_later(app: &AppHandle, target: &str, size: u32, dir: Option<&str>, done: impl FnOnce(Option<Icon>) + Send + 'static) {
    let (app, target, dir) = (app.clone(), target.to_string(), dir.map(String::from));
    if !icons::is_quick(&target) { return later(move || done(icon_of(&app, &target, size, dir.as_deref()))); }
    protocol::start(Pool::Sheets, Box::new(move || match icons::quickly(&app, &target, icon_size(size), dir.as_deref()) {
        Ok(a) => done(a.map(|a| told(&app, a))),
        Err(icons::Slow) => later(move || done(icon_of(&app, &target, size, dir.as_deref()))),
    }));
}
/// Any slow work, on the workers for pictures. There are five of them: nothing that waits for a person.
pub fn later(work: impl FnOnce() + Send + 'static) { protocol::start(Pool::Pictures, Box::new(move || { crate::background::guard(work); })); }

/// A picture of the icon pack by its Mac name: "Finder", "Trash Full", "Launch Pad", "logo". PNG. None without a pack: then we draw our own.
pub fn pack(app: &AppHandle, name: &str, size: u32) -> Option<Bytes> { icons::from_pack(app, name, icon_size(size)) }

/// The icon of the program behind a notification, by its `app_id`. PNG. Slow: three seconds at most.
pub fn note(app_id: &str) -> Option<Bytes> {
    let id = app_id.to_string();
    icons::patiently(&format!("note:{id}"), move || notes::icon(&id)).map(Arc::new)
}

/// What a file looks like, PNG, its longer side `size` px. Slow: a file on a drive that is gone may take a minute.
pub fn thumb(app: &AppHandle, path: &str, size: u32) -> Option<Bytes> { app.state::<AppState>().pictures.get(path, thumb_size(size), true) }

/// A window as it looks now, small, JPEG. Not kept. Slow: its program has to paint it.
pub fn peek(hwnd: i64) -> Option<Bytes> { peek::picture(hwnd).map(Arc::new) }

/// An icon beside the clock, by the id of `tray_items`. PNG, not kept.
pub fn tray(id: &str) -> Option<Bytes> { tray::picture(id).map(Arc::new) }

/// What lies on the desktop, JPEG. Blurred: 960 px wide. `sharp`: as large as the screen. Slow after every change, which `look-changed` tells
/// (its number `wallpaper`).
pub fn wallpaper(app: &AppHandle, sharp: bool) -> Option<Bytes> { if sharp { look::sharp(app) } else { look::blurred(app) } }

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::{settings, state};
    use std::path::{Path, PathBuf};

    /// Mac_into_pc without a window and without a browser, in a folder of its own.
    pub(crate) struct Here { pub app: tauri::App, dir: PathBuf }
    impl Here {
        pub(crate) fn new(name: &str, change: impl FnOnce(&mut settings::Settings, &Path)) -> Here {
            let dir = std::env::temp_dir().join(format!("mac_into_pc-pics-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            let mut s = settings::Settings::default();
            change(&mut s, &dir);
            let engine = vt_search::Engine::open(&dir, Vec::new());
            let state = state::AppState::new(true, dir.clone(), s, engine, vt_win::primary_monitor());
            let app = tauri::Builder::default().any_thread().manage(state).build(crate::context()).unwrap();
            Here { app, dir }
        }
        /// What a page gets for this address.
        fn web(&self, url: &str) -> (u16, Vec<u8>) {
            let request = tauri::http::Request::builder().uri(format!("http://vt.localhost{url}")).body(Vec::new()).unwrap();
            let reply = protocol::serve(self.app.handle(), &request, false).unwrap();
            (reply.status().as_u16(), reply.into_body())
        }
    }
    impl Drop for Here { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
    fn png(path: &Path, side: u32, colour: [u8; 4]) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        image::RgbaImage::from_fn(side, side, |x, y| image::Rgba(if (x + y) % 9 == 0 { [20, 30, 40, 255] } else { colour })).save(path).unwrap();
    }
    fn coded(s: &str) -> String { percent_encoding::utf8_percent_encode(s, percent_encoding::NON_ALPHANUMERIC).to_string() }

    #[test]
    fn the_same_bytes_as_at_the_web_address() {
        let here = Here::new("same", |s, dir| {
            png(&dir.join("pack/icons/Finder.png"), 256, [40, 120, 240, 255]);
            s.icon_pack = dir.join("pack").to_string_lossy().into_owned();
        });
        let app = here.app.handle();
        let photo = here.dir.join("a photo.png");
        png(&photo, 400, [200, 90, 60, 255]);
        let photo = photo.to_string_lossy().into_owned();
        let same = |ours: Option<Bytes>, url: String| {
            let (code, web) = here.web(&url);
            let ours = ours.unwrap_or_else(|| panic!("no picture for {url}"));
            assert!(code == 200 && *ours == web && !web.is_empty(), "{url}: {code}, {} and {} bytes", ours.len(), web.len());
        };
        // An icon: a program, a sheet and a folder with a mark.
        let cmd = "C:\\Windows\\System32\\cmd.exe";
        for size in [48, 96] { same(icon(app, cmd, size), format!("/icon?target={}&size={size}&v=3", coded(cmd))); }
        same(icon(app, "C:\\a\\b.docx", 64), format!("/icon?target={}&size=64", coded("C:\\a\\b.docx")));
        let dir = here.dir.to_string_lossy().into_owned();
        same(icon_of(app, &dir, 64, Some("downloads")).map(|i| i.data), format!("/icon?target={}&size=64&dir=downloads", coded(&dir)));
        // A picture of the pack, and a thumbnail; both also with a size that is too large.
        for size in [128, 9999] {
            same(pack(app, "Finder", size), format!("/pack?name=Finder&size={size}"));
            same(thumb(app, &photo, size), format!("/thumb?path={}&size={size}", coded(&photo)));
        }
        // What is not there is there for nobody.
        assert!(pack(app, "No such picture", 64).is_none() && here.web("/pack?name=No+such+picture&size=64").0 == 404);
        assert!(tray("no such icon").is_none() && here.web("/tray?id=no+such+icon").0 == 404);
    }

    #[test]
    fn a_picture_that_is_kept_is_not_kept_twice() {
        let here = Here::new("once", |_, _| {});
        let photo = here.dir.join("photo.png");
        png(&photo, 300, [10, 200, 60, 255]);
        let get = || thumb(here.app.handle(), &photo.to_string_lossy(), 200).unwrap();
        assert!(Arc::ptr_eq(&get(), &get()), "both are the one in the store");
    }

    #[test]
    fn a_worker_brings_the_icon() {
        let here = Here::new("later", |s, _| s.icon_pack = String::new());
        let (tx, rx) = std::sync::mpsc::channel();
        for target in ["C:\\a\\b.pdf", "C:\\Windows\\System32\\cmd.exe"] {
            let tx = tx.clone();
            icon_later(here.app.handle(), target, 64, None, move |i| { let _ = tx.send(i.map(|i| (i.last, i.data.len()))); });
        }
        for _ in 0..2 {
            let (last, bytes) = rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap().unwrap();
            assert!(last && bytes > 0);
        }
        later(|| panic!("a test")); // costs no worker
        later(move || tx.send(None).unwrap());
        assert!(rx.recv_timeout(std::time::Duration::from_secs(20)).unwrap().is_none());
    }
}
