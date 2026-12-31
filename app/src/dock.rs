//! What stands on the dock: pins and running windows merged into one list.
use crate::settings::{Pin, PinKind};
use serde::Serialize;
use std::path::{Path, PathBuf};
use vt_win::WindowInfo;
use windows::core::{w, GUID, PWSTR};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::UI::Shell::*;

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct DockItem { pub id: String, pub name: String, pub target: String, pub kind: PinKind, pub pinned: bool, pub windows: Vec<WindowInfo> }

pub(crate) const APPS: &str = "shell:appsfolder\\";
/// Explorer is the Finder of this dock: first in the row, and there even when nobody pinned it.
const EXPLORER: &str = "C:\\Windows\\explorer.exe";
const FINDER: &str = "Finder";

/// "chrome.exe" for "C:\\...\\Chrome.exe", None for anything that is not an exe path.
pub(crate) fn exe_name(path: &str) -> Option<String> {
    let name = path.rsplit(['\\', '/']).next()?.to_lowercase();
    name.ends_with(".exe").then_some(name)
}

pub(crate) fn aumid(target: &str) -> Option<String> { target.to_lowercase().strip_prefix(APPS).map(str::to_string) }

pub(crate) fn is_explorer(target: &str) -> bool { exe_name(target).as_deref() == Some("explorer.exe") || aumid(target).as_deref() == Some("microsoft.windows.explorer") }

/// The pin a window belongs to: same target first, then same app id, then same exe file name.
/// Our Finder and Explorer both stand under the Finder, whatever else is pinned.
fn pin_of(pins: &[Pin], w: &WindowInfo) -> Option<usize> {
    if w.aumid == vt_win::FINDER_ID || is_explorer(&w.target) { return pins.iter().position(finder_pin); }
    let ours = w.aumid == vt_win::SETTINGS_ID; // the program file says nothing about which of our windows it is
    let apps = || pins.iter().enumerate().filter(|(_, p)| p.kind == PinKind::App);
    let target = w.target.to_lowercase();
    let find = |hit: &dyn Fn(&Pin) -> bool| apps().find(|(_, p)| hit(p)).map(|(i, _)| i);
    find(&|p| !target.is_empty() && p.target.to_lowercase() == target)
        .or_else(|| { let id = w.aumid.to_lowercase(); find(&|p| !id.is_empty() && aumid(&p.target).as_deref() == Some(&id)) })
        .or_else(|| { let exe = exe_name(&w.exe).filter(|_| !ours)?; find(&|p| exe_name(&p.target).as_deref() == Some(&exe)) })
}

fn finder_pin(p: &Pin) -> bool { p.kind == PinKind::App && is_explorer(&p.target) }

/// Finder, pinned apps, then running apps without a pin, then folders; the page puts the bin after them. The pins themselves stay
/// as the user has them, but all pins of Explorer together are the one Finder. `seen` remembers the order in which unpinned apps turned up,
/// because the window list is sorted front to back and icons must not jump when another window comes to the front.
pub fn merge(pins: &[Pin], windows: &[WindowInfo], seen: &mut Vec<String>) -> Vec<DockItem> {
    let mut pins = pins.to_vec();
    let mut finder = match pins.iter().position(finder_pin) {
        Some(i) => pins.remove(i),
        None => Pin { id: "finder".into(), name: String::new(), target: EXPLORER.into(), kind: PinKind::App },
    };
    finder.name = FINDER.into();
    pins.retain(|p| !finder_pin(p));
    pins.insert(0, finder);
    let pins = &pins[..];
    let mut pinned: Vec<DockItem> = pins.iter()
        .map(|p| DockItem { id: p.id.clone(), name: p.name.clone(), target: p.target.clone(), kind: p.kind, pinned: true, windows: vec![] }).collect();
    let mut running: Vec<DockItem> = Vec::new();
    for w in windows {
        if let Some(i) = pin_of(pins, w) { pinned[i].windows.push(w.clone()); continue; }
        // Never the title: with no target and no exe the item opens nothing new and the page shows a letter.
        let target = if w.target.is_empty() { w.exe.clone() } else { w.target.clone() };
        let id = if target.is_empty() { format!("run:#{}", w.hwnd) } else { format!("run:{target}") };
        match running.iter_mut().find(|d| d.id.eq_ignore_ascii_case(&id)) {
            Some(d) => d.windows.push(w.clone()),
            None => {
                let name = if w.app_name.is_empty() { w.title.clone() } else { w.app_name.clone() };
                running.push(DockItem { id, name, target, kind: PinKind::App, pinned: false, windows: vec![w.clone()] });
            }
        }
    }
    seen.retain(|id| running.iter().any(|d| d.id.eq_ignore_ascii_case(id)));
    for d in &running { if !seen.iter().any(|id| id.eq_ignore_ascii_case(&d.id)) { seen.push(d.id.clone()); } }
    running.sort_by_key(|d| seen.iter().position(|id| id.eq_ignore_ascii_case(&d.id)));
    let (mut list, folders): (Vec<_>, Vec<_>) = pinned.into_iter().partition(|d| d.kind == PinKind::App);
    list.extend(running);
    list.extend(folders);
    list
}

/// Pins in the order of `ids`. Ids that are not pins are skipped; pins that are not in `ids` keep their order at the end.
pub fn reorder(pins: &[Pin], ids: &[String]) -> Vec<Pin> {
    let mut new = pins.to_vec();
    new.sort_by_key(|p| ids.iter().position(|id| *id == p.id).unwrap_or(usize::MAX));
    new
}

/// The pins with one more; unchanged when the same thing is pinned already. Explorer has several names and one icon.
pub fn add(pins: &[Pin], target: &str, name: &str, kind: PinKind) -> Vec<Pin> {
    let mut new = pins.to_vec();
    let explorer = kind == PinKind::App && is_explorer(target);
    if new.iter().any(|p| p.target.eq_ignore_ascii_case(target) || (explorer && finder_pin(p))) { return new; }
    let id = (1..).map(|n| format!("p{n}")).find(|id| pins.iter().all(|p| p.id != *id)).unwrap_or_default();
    new.push(Pin { id, name: name.to_string(), target: target.to_string(), kind });
    new
}

/// Desktop, Documents and the like, wherever OneDrive or the user moved them.
pub fn known_folder(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let path = p.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(p.0 as *const _));
        path.filter(|p| p.is_dir())
    }
}

pub fn user_folders() -> Vec<PathBuf> {
    let mut list: Vec<PathBuf> = Vec::new();
    for id in [&FOLDERID_Desktop, &FOLDERID_Documents, &FOLDERID_Downloads, &FOLDERID_Pictures, &FOLDERID_Videos, &FOLDERID_Music] {
        if let Some(p) = known_folder(id) { if !list.contains(&p) { list.push(p); } }
    }
    list
}

fn browser() -> Option<(String, String)> {
    let ask = |what: ASSOCSTR| {
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let r = unsafe { AssocQueryStringW(ASSOCF_NONE, what, w!("https"), w!("open"), Some(PWSTR(buf.as_mut_ptr())), &mut n) };
        let text = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0).unwrap_or(0)]);
        (r.is_ok() && !text.is_empty()).then_some(text)
    };
    let exe = ask(ASSOCSTR_EXECUTABLE)?;
    let file = exe_name(&exe)?;
    if file == "openwith.exe" || file == "launchwinapp.exe" || !Path::new(&exe).is_file() { return None; }
    let name = ask(ASSOCSTR_FRIENDLYAPPNAME).unwrap_or_else(|| "Browser".into());
    Some((name, exe))
}

pub fn first_pins() -> Vec<Pin> {
    let mut pins = add(&[], "C:\\Windows\\explorer.exe", "File Explorer", PinKind::App);
    if let Some((name, exe)) = browser() { pins = add(&pins, &exe, &name, PinKind::App); }
    pins = add(&pins, "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel", "Settings", PinKind::App);
    let classic = "C:\\Windows\\System32\\notepad.exe";
    let notepad = if Path::new(classic).is_file() { classic } else { "shell:AppsFolder\\Microsoft.WindowsNotepad_8wekyb3d8bbwe!App" };
    pins = add(&pins, notepad, "Notepad", PinKind::App);
    if let Some(p) = known_folder(&FOLDERID_Downloads) { pins = add(&pins, &p.to_string_lossy(), "Downloads", PinKind::Folder); }
    pins
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(id: &str, target: &str, kind: PinKind) -> Pin { Pin { id: id.into(), name: id.into(), target: target.into(), kind } }
    fn win(hwnd: i64, exe: &str, aumid: &str, target: &str) -> WindowInfo {
        WindowInfo { hwnd, title: format!("w{hwnd}"), exe: exe.into(), aumid: aumid.into(), app_name: "App".into(), target: target.into(), minimized: false, maximized: false, focused: false }
    }
    fn shape(list: &[DockItem]) -> Vec<(String, bool, Vec<i64>)> { list.iter().map(|d| (d.id.clone(), d.pinned, d.windows.iter().map(|w| w.hwnd).collect())).collect() }

    #[test]
    fn a_pin_takes_all_its_windows_and_unpinned_apps_stand_between_apps_and_folders() {
        let pins = [pin("p1", "C:\\Apps\\Chrome.exe", PinKind::App), pin("p2", "C:\\Users\\me\\Downloads", PinKind::Folder), pin("p3", "C:\\Apps\\Word.exe", PinKind::App)];
        let wins = [win(1, "C:\\Apps\\Chrome.exe", "", "c:\\apps\\chrome.EXE"), win(2, "C:\\Apps\\Term.exe", "", "C:\\Apps\\Term.exe"), win(3, "C:\\Apps\\Chrome.exe", "", "C:\\Apps\\Chrome.exe")];
        let list = merge(&pins, &wins, &mut vec![]);
        assert_eq!(shape(&list), [("finder".into(), true, vec![]), ("p1".into(), true, vec![1, 3]), ("p3".into(), true, vec![]), ("run:C:\\Apps\\Term.exe".into(), false, vec![2]), ("p2".into(), true, vec![])]);
        assert_eq!((list[3].name.as_str(), list[4].kind), ("App", PinKind::Folder));
    }

    #[test]
    fn windows_match_by_app_id_and_by_exe_name_but_the_same_target_wins() {
        let pins = [pin("p1", "D:\\Old\\chrome.exe", PinKind::App), pin("p2", "shell:AppsFolder\\Mail_1!App", PinKind::App), pin("p3", "C:\\New\\Chrome.exe", PinKind::App)];
        let wins = [win(1, "C:\\New\\Chrome.exe", "", "C:\\New\\Chrome.exe"), win(2, "C:\\Host.exe", "mail_1!app", "C:\\Host.exe"), win(3, "E:\\Else\\CHROME.exe", "", "E:\\Else\\CHROME.exe")];
        assert_eq!(shape(&merge(&pins, &wins, &mut vec![]))[1..], [("p1".into(), true, vec![3]), ("p2".into(), true, vec![2]), ("p3".into(), true, vec![1])]);
    }

    #[test]
    fn unpinned_apps_keep_their_place_when_the_front_window_changes() {
        let (a, b) = (win(1, "a.exe", "", "a.exe"), win(2, "b.exe", "", "b.exe"));
        let mut seen = vec![];
        let ids = |l: Vec<DockItem>| l.into_iter().skip(1).map(|d| d.id).collect::<Vec<_>>();
        assert_eq!(ids(merge(&[], &[a.clone(), b.clone()], &mut seen)), ["run:a.exe", "run:b.exe"]);
        assert_eq!(ids(merge(&[], &[b.clone(), a.clone()], &mut seen)), ["run:a.exe", "run:b.exe"]);
        merge(&[], std::slice::from_ref(&b), &mut seen);
        assert_eq!(ids(merge(&[], &[a, b], &mut seen)), ["run:b.exe", "run:a.exe"], "an app that was closed comes back at the end");
    }

    #[test]
    fn a_window_without_target_or_exe_is_never_opened_by_its_title() {
        let list = merge(&[], &[win(5, "", "", ""), win(6, "", "", ""), win(7, "C:\\b.exe", "", "")], &mut vec![]);
        assert_eq!(list.iter().skip(1).map(|d| (d.id.as_str(), d.target.as_str())).collect::<Vec<_>>(), [("run:#5", ""), ("run:#6", ""), ("run:C:\\b.exe", "C:\\b.exe")]);
        assert_eq!(list[1].name, "App");
    }

    #[test]
    fn finder_comes_first_wherever_explorer_is_pinned_and_without_a_pin_too() {
        let explorer = win(1, "C:\\Windows\\explorer.exe", "Microsoft.Windows.Explorer", "shell:AppsFolder\\Microsoft.Windows.Explorer");
        let (word, folder) = (pin("p1", "C:\\Apps\\Word.exe", PinKind::App), pin("p3", "D:\\explorer.exe", PinKind::Folder));
        for target in ["C:\\WINDOWS\\Explorer.EXE", "shell:AppsFolder\\Microsoft.Windows.Explorer"] {
            let list = merge(&[word.clone(), pin("p2", target, PinKind::App), folder.clone()], std::slice::from_ref(&explorer), &mut vec![]);
            assert_eq!(shape(&list), [("p2".into(), true, vec![1]), ("p1".into(), true, vec![]), ("p3".into(), true, vec![])]);
            assert_eq!((list[0].name.as_str(), list[0].target.as_str()), ("Finder", target));
        }
        let list = merge(&[word, folder], &[explorer], &mut vec![]);
        assert_eq!(shape(&list), [("finder".into(), true, vec![1]), ("p1".into(), true, vec![]), ("p3".into(), true, vec![])]);
        assert_eq!((list[0].name.as_str(), list[0].target.as_str()), ("Finder", "C:\\Windows\\explorer.exe"));
    }

    #[test]
    fn our_finder_and_explorer_share_one_icon() {
        let ours = |hwnd| win(hwnd, "C:\\Apps\\Mac_into_pc.exe", vt_win::FINDER_ID, "C:\\Windows\\explorer.exe");
        let explorer = win(3, "C:\\Windows\\explorer.exe", "Microsoft.Windows.Explorer", "C:\\Windows\\explorer.exe");
        let mac_into_pc = pin("p1", "C:\\Apps\\Mac_into_pc.exe", PinKind::App);
        let wins = [ours(5), explorer, ours(2)];
        for pins in [vec![], vec![mac_into_pc.clone()], vec![mac_into_pc.clone(), pin("p2", "shell:AppsFolder\\Microsoft.Windows.Explorer", PinKind::App)], vec![pin("p3", "C:\\WINDOWS\\Explorer.EXE", PinKind::App)]] {
            let list = merge(&pins, &wins, &mut vec![]);
            assert_eq!((list[0].name.as_str(), list[0].windows.iter().map(|w| w.hwnd).collect::<Vec<_>>()), ("Finder", vec![5, 3, 2]));
            assert!(list[1..].iter().all(|d| d.windows.is_empty()), "nowhere else");
        }
    }

    #[test]
    fn our_settings_stand_under_the_settings_of_windows() {
        let target = "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel";
        let w = win(4, "C:\\Apps\\Mac_into_pc.exe", vt_win::SETTINGS_ID, target);
        let mac_into_pc = pin("p1", "C:\\Apps\\Mac_into_pc.exe", PinKind::App);
        let list = merge(&[mac_into_pc.clone(), pin("p2", target, PinKind::App)], std::slice::from_ref(&w), &mut vec![]);
        assert_eq!(shape(&list)[1..], [("p1".into(), true, vec![]), ("p2".into(), true, vec![4])]);
        let list = merge(&[mac_into_pc], &[w], &mut vec![]);
        assert_eq!((list[2].pinned, list[2].windows[0].hwnd), (false, 4), "without that pin it runs by itself");
    }

    #[test]
    fn reorder_with_a_missing_and_an_unknown_id() {
        let pins = [pin("p1", "a", PinKind::App), pin("p2", "b", PinKind::App), pin("p3", "c", PinKind::App), pin("p4", "d", PinKind::Folder)];
        let ids: Vec<String> = ["p3", "run:x", "p1"].map(String::from).to_vec();
        assert_eq!(reorder(&pins, &ids).iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["p3", "p1", "p2", "p4"]);
    }

    #[test]
    fn pinning_twice_changes_nothing_and_ids_stay_unique() {
        let pins = add(&[pin("p2", "b.exe", PinKind::App)], "A.exe", "A", PinKind::App);
        assert_eq!(pins[1].id, "p1");
        assert_eq!(add(&pins, "a.EXE", "Again", PinKind::App), pins);
        assert_eq!(add(&pins, "c.exe", "C", PinKind::App)[2].id, "p3");
    }

    /// A settings file as an older Mac_into_pc left it, read by the real reader. Only in the temp folder.
    fn pins_of(name: &str, file: &str) -> Vec<Pin> {
        let dir = std::env::temp_dir().join(format!("mac_into_pc-dock-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("a folder in temp");
        std::fs::write(dir.join("settings.json"), file).expect("a file in temp");
        let pins = crate::settings::load(&dir, || panic!("the file is there and good")).pins;
        let _ = std::fs::remove_dir_all(&dir);
        pins
    }

    #[test]
    fn old_settings_files_give_one_finder_first_and_the_folders_last() {
        let (explorer, packaged) = (r"C:\\Windows\\explorer.exe", r"shell:AppsFolder\\Microsoft.Windows.Explorer");
        let pin = |id: &str, name: &str, target: &str, kind: &str| format!(r#"{{"id":"{id}","name":"{name}","target":"{target}","kind":"{kind}"}}"#);
        let (word, folder) = (pin("p2", "Word", r"C:\\Apps\\Word.exe", "app"), pin("p3", "Downloads", r"D:\\Downloads", "folder"));
        let files = [
            ("first", vec![pin("p1", "File Explorer", explorer, "app"), word.clone(), folder.clone()], "p1"),
            ("late", vec![folder.clone(), word.clone(), pin("p1", "File Explorer", explorer, "app")], "p1"),
            ("twice", vec![word.clone(), pin("p1", "File Explorer", explorer, "app"), folder.clone(), pin("p4", "Explorer", packaged, "app"), pin("p5", "Files", "EXPLORER.EXE", "app")], "p1"),
            ("without", vec![folder.clone(), word.clone()], "finder"),
        ];
        let wins = [win(1, "C:\\Windows\\explorer.exe", "Microsoft.Windows.Explorer", "shell:AppsFolder\\Microsoft.Windows.Explorer"), win(2, "C:\\Apps\\Mac_into_pc.exe", vt_win::FINDER_ID, "C:\\Windows\\explorer.exe"), win(3, "C:\\Apps\\Term.exe", "", "C:\\Apps\\Term.exe")];
        for (name, pins, id) in files {
            for head in ["", r#""mac":true,"finder":true,"#] {
                let pins = pins_of(name, &format!(r#"{{{head}"theme":"dark","pins":[{}]}}"#, pins.join(",")));
                let list = merge(&pins, &wins, &mut vec![]);
                assert_eq!(shape(&list), [(id.into(), true, vec![1, 2]), ("p2".into(), true, vec![]), ("run:C:\\Apps\\Term.exe".into(), false, vec![3]), ("p3".into(), true, vec![])], "{name}");
                assert_eq!((list[0].name.as_str(), list.iter().filter(|d| is_explorer(&d.target)).count()), ("Finder", 1), "{name}");
            }
        }
        assert_eq!(merge(&pins_of("empty", r#"{"pins":[]}"#), &[], &mut vec![]).iter().map(|d| d.id.as_str()).collect::<Vec<_>>(), ["finder"], "never without it");
    }

    #[test]
    fn explorer_is_pinned_once_under_all_its_names() {
        let pins = add(&[], "C:\\Windows\\explorer.exe", "File Explorer", PinKind::App);
        assert_eq!(add(&pins, "shell:AppsFolder\\Microsoft.Windows.Explorer", "Explorer", PinKind::App), pins);
        assert_eq!(add(&pins, "D:\\explorer.exe", "A folder with that name", PinKind::Folder).len(), 2);
    }

    #[test]
    fn the_page_puts_the_bin_after_everything() {
        const PAGE: &str = include_str!("../../ui/dock.js");
        assert!(PAGE.contains("[finder, APPS, DATE, ...v.pinned, ...v.running, ...v.folders, BIN]") && PAGE.contains("place([...v.folders, BIN]);"));
    }
}
