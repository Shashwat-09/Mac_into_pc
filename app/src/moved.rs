//! Until the end of 2026 this app was called Vitrine. The first start under the new name takes over what the old one had saved: the
//! settings, the places of the desktop icons, the widgets with their notes. The old folder stays as it is.
use crate::state;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use windows::core::w;
use windows::Win32::System::Registry::{RegDeleteKeyValueW, HKEY_CURRENT_USER};

pub const OLD: &str = "Vitrine";
/// How the Finder and the lists of apps were sorted: the only thing worth keeping in the folder of the browser.
const PAGES: &str = "webview/EBWebView/Default/Local Storage";

/// The folder of the old name beside this one. None when there is none, or when this is a folder of another name, as in tests.
pub fn old_folder(dir: &Path) -> Option<PathBuf> {
    let ours = dir.file_name().is_some_and(|n| n.eq_ignore_ascii_case("Mac_into_pc"));
    Some(dir.with_file_name(OLD)).filter(|old| ours && old.join("settings.json").is_file())
}

/// Copies what the old one had saved, unless this one has settings of its own already.
pub fn take_over(old: &Path, dir: &Path) {
    if dir.join("settings.json").exists() { return; }
    if let Err(e) = copy(old, dir) { state::log(&format!("not everything of the old version could be taken over: {e}")); }
}

/// The settings come last: until they are there, the next start does all of it again.
fn copy(old: &Path, dir: &Path) -> io::Result<()> {
    let mut worst = Ok(());
    let mut keep = |r: io::Result<()>| if r.is_err() && worst.is_ok() { worst = r };
    fs::create_dir_all(dir)?;
    for e in fs::read_dir(old)?.flatten() {
        let name = e.file_name();
        if e.path().is_file() && name != "settings.json" { keep(file(&e.path(), &dir.join(name))); }
    }
    for part in ["icons", PAGES] { if old.join(part).is_dir() { keep(folder(&old.join(part), &dir.join(part))); } }
    file(&old.join("settings.json"), &dir.join("settings.json"))?;
    worst
}
fn folder(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for e in fs::read_dir(from)?.flatten() {
        let to = to.join(e.file_name());
        if e.path().is_dir() { folder(&e.path(), &to)?; } else { fs::copy(e.path(), to)?; }
    }
    Ok(())
}
/// Our own places carry our name, such as that of the Trash on the desktop. A path of the user that has the word in it stays.
fn file(from: &Path, to: &Path) -> io::Result<()> {
    let text = from.extension().is_some_and(|x| x == "json" || x == "txt").then(|| fs::read_to_string(from).ok()).flatten();
    let Some(text) = text else { return fs::copy(from, to).map(drop) };
    let text = text.replace("\"vitrine:", "\"mac_into_pc:");
    fs::write(to, match text.strip_prefix("vitrine-files ") { Some(rest) => format!("mac_into_pc-files {rest}"), None => text })
}

/// The old one does not start with Windows any more: this one does, when the settings say so.
pub fn forget_autostart() {
    let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run"), w!("Vitrine")) };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(p: PathBuf) -> String { fs::read_to_string(p).unwrap_or_default() }

    #[test]
    fn everything_saved_under_the_old_name_is_there_under_the_new_one() {
        let base = std::env::temp_dir().join(format!("mac_into_pc-moved-{}", std::process::id()));
        let (old, new) = (base.join("Vitrine"), base.join("Mac_into_pc"));
        assert_eq!(old_folder(&new), None, "a new user");
        fs::create_dir_all(old.join("icons")).unwrap();
        fs::create_dir_all(old.join(PAGES).join("leveldb")).unwrap();
        fs::create_dir_all(old.join("helper")).unwrap();
        for (name, text) in [
            ("settings.json", r#"{"dock_hide":"maximized"}"#), ("says-locked", ""), ("widgets.json", r#"{"note":"my vitrine: a note"}"#), ("files.txt", "vitrine-files 1\nC:\\a.txt"),
            ("desktop.json", r#"{"icons":[{"path":"vitrine:trash","col":0},{"path":"C:\\Work\\vitrine-plan.txt","col":1}]}"#), ("icons/a.png", "png"), ("helper/Vitrine Helper.exe", "exe"),
        ] { fs::write(old.join(name), text).unwrap(); }
        fs::write(old.join(PAGES).join("leveldb/1.log"), "sorted").unwrap();
        assert_eq!(old_folder(&new), Some(old.clone()));
        assert_eq!(old_folder(&base.join("other")), None, "a folder that somebody chose");

        take_over(&old, &new);
        assert_eq!(read(new.join("settings.json")), r#"{"dock_hide":"maximized"}"#);
        assert_eq!(read(new.join("desktop.json")), r#"{"icons":[{"path":"mac_into_pc:trash","col":0},{"path":"C:\\Work\\vitrine-plan.txt","col":1}]}"#);
        assert_eq!(read(new.join("widgets.json")), r#"{"note":"my vitrine: a note"}"#);
        assert_eq!(read(new.join("files.txt")), "mac_into_pc-files 1\nC:\\a.txt");
        assert_eq!((read(new.join("icons/a.png")), read(new.join(PAGES).join("leveldb/1.log"))), ("png".into(), "sorted".into()));
        assert!(new.join("says-locked").exists() && !new.join("helper").exists());
        assert_eq!(read(old.join("desktop.json")).matches("vitrine:trash").count(), 1, "the old one still has its own");

        // Later changes are not overwritten.
        fs::write(new.join("settings.json"), "mine").unwrap();
        take_over(&old, &new);
        assert_eq!(read(new.join("settings.json")), "mine");
        let _ = fs::remove_dir_all(&base);
    }
}
