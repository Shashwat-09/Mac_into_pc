//! Which apps open in full size: those one works in with the whole screen, unless the user says otherwise. All others keep their own size.
use crate::{commands::run, dock::{self, DockItem}, settings::PinKind, state::{lock, AppState}};
use serde::Serialize;
use std::collections::BTreeMap;
use tauri::{AppHandle, Manager};
use vt_win::WindowInfo;

/// Browsers, chats and mail, Claude and its like, editors, Office, drawing. By `key`.
const WIDE: &[&str] = &[
    "chrome", "msedge", "firefox", "brave", "opera", "vivaldi", "arc", "comet", "zen", "librewolf", "chromium",
    "whatsapp", "telegram", "slack", "discord", "teams", "signal", "outlook", "thunderbird",
    "claude", "chatgpt", "openai.chatgpt-desktop", "openai.codex", "codex", "perplexity", "opencode", "antigravity", "antigravity ide",
    "code", "cursor", "windsurf", "zed", "devenv", "idea64", "pycharm64", "webstorm64", "studio64",
    "winword", "excel", "powerpnt", "onenote", "notion", "obsidian",
    "figma", "canva", "photoshop", "illustrator", "adobe premiere pro", "afterfx", "lightroom", "resolve", "blender",
];
/// The same app under another name: that of its program file, of its package or of its windows.
const SAME: &[(&str, &str)] = &[
    ("whatsapp.root", "whatsapp"), ("5319275a.whatsappdesktop", "whatsapp"), ("telegrammessengerllp.telegramdesktop", "telegram"),
    ("ms-teams", "teams"), ("msteams", "teams"), ("olk", "outlook"), ("microsoft.outlookforwindows", "outlook"), ("308046b0af4a39cb", "firefox"),
    ("microsoft.visualstudiocode", "code"), ("com.google.antigravity", "antigravity"), ("google.antigravityide", "antigravity ide"), ("ai.opencode.desktop", "opencode"),
];

/// The short name of an app, from the path of its program or from "shell:AppsFolder\<id>". None for what is neither.
fn key(target: &str) -> Option<String> {
    let name = match (dock::exe_name(target), dock::aumid(target)) {
        (Some(exe), _) => exe.strip_suffix(".exe")?.to_string(),
        // "Family_hash!App"; Office calls itself "Microsoft.Office.WINWORD.EXE.15".
        (_, Some(id)) => match (id.split_once('!'), id.split_once(".exe.")) {
            (Some((family, _)), _) => family.rsplit_once('_').map_or(family, |f| f.0).to_string(),
            (_, Some((program, _))) => program.rsplit('.').next()?.to_string(),
            _ => id,
        },
        _ => return None,
    };
    let name = SAME.iter().find(|s| s.0 == name).map_or(name, |s| s.1.to_string());
    (!name.is_empty()).then_some(name)
}
fn keys_of(w: &WindowInfo) -> Vec<String> { [key(&w.target), key(&w.exe), key(&format!("{}{}", dock::APPS, w.aumid))].into_iter().flatten().collect() }
fn usual(keys: &[String]) -> bool { keys.iter().any(|k| WIDE.contains(&k.as_str())) }
/// `own`: what the user has chosen, by `key`.
fn grows(own: &BTreeMap<String, bool>, keys: &[String]) -> bool { keys.iter().find_map(|k| own.get(k)).copied().unwrap_or_else(|| usual(keys)) }

/// For `vt_win::opened`, which asks once for each new window.
pub fn wants(app: &AppHandle, w: &WindowInfo) -> bool { grows(&lock(&app.state::<AppState>().settings).large_apps, &keys_of(w)) }

/// `usual`: how it is without a choice of the user. `keys`: under these the choice is kept.
#[derive(Debug, PartialEq, Serialize)]
pub struct Choice { name: String, target: String, keys: Vec<String>, usual: bool }

/// The apps of the Dock, then the others on this PC that open in full size. Not the Finder and the settings: those are ours.
fn choices(dock: Vec<DockItem>, others: Vec<vt_search::AppEntry>, own: &BTreeMap<String, bool>) -> Vec<Choice> {
    let mut all: Vec<Choice> = Vec::new();
    let mut add = |name: String, target: String, mut keys: Vec<String>, always: bool| {
        let mut seen = std::collections::HashSet::new();
        keys.retain(|k| seen.insert(k.clone()));
        let ours = dock::is_explorer(&target) || keys.iter().any(|k| k == "windows.immersivecontrolpanel");
        if keys.is_empty() || ours || !(always || grows(own, &keys)) || all.iter().any(|c| c.keys.iter().any(|k| keys.contains(k))) { return; }
        all.push(Choice { name, target, usual: usual(&keys), keys });
    };
    for d in dock.into_iter().filter(|d| d.kind == PinKind::App) {
        let keys = key(&d.target).into_iter().chain(d.windows.iter().flat_map(keys_of)).collect();
        add(d.name, d.target, keys, true);
    }
    for a in others { let keys = key(&a.target).into_iter().collect(); add(a.name, a.target, keys, false); }
    all
}

#[tauri::command]
pub async fn large_apps(app: AppHandle) -> Result<Vec<Choice>, String> {
    run(move || {
        let st = app.state::<AppState>();
        let windows = vt_win::list_windows();
        let (pins, own) = { let s = lock(&st.settings); (s.pins.clone(), s.large_apps.clone()) };
        let dock = dock::merge(&pins, &windows, &mut lock(&st.dock_seen));
        Ok(choices(dock, st.engine.apps(), &own))
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn win(exe: &str, aumid: &str, target: &str) -> WindowInfo {
        WindowInfo { hwnd: 1, title: "T".into(), exe: exe.into(), aumid: aumid.into(), app_name: "N".into(), target: target.into(), minimized: false, maximized: false, focused: false }
    }
    fn own(all: &[(&str, bool)]) -> BTreeMap<String, bool> { all.iter().map(|(k, v)| (k.to_string(), *v)).collect() }

    #[test]
    fn an_app_has_one_name_wherever_it_is_met() {
        for (target, name) in [("C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe", "chrome"), ("shell:AppsFolder\\Chrome", "chrome"), ("shell:AppsFolder\\MSEdge", "msedge"),
            ("shell:AppsFolder\\5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", "whatsapp"), ("C:\\Program Files\\WindowsApps\\5319275A.WhatsAppDesktop_2_x64__c\\WhatsApp.Root.exe", "whatsapp"),
            ("shell:AppsFolder\\Claude_pzs8sxrjxfjjc!Claude", "claude"), ("shell:AppsFolder\\Microsoft.Office.WINWORD.EXE.15", "winword"), ("shell:AppsFolder\\308046B0AF4A39CB", "firefox"),
            ("shell:AppsFolder\\{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\\Steam\\Steam.exe", "steam"), ("shell:AppsFolder\\Microsoft.VisualStudioCode", "code")] {
            assert_eq!(key(target).as_deref(), Some(name), "{target}");
        }
        for nothing in ["", "C:\\Users\\me\\Downloads", "ms-settings:display", "shell:AppsFolder\\", ".exe"] { assert_eq!(key(nothing), None, "{nothing}"); }
    }

    #[test]
    fn only_apps_for_the_whole_screen_grow_and_the_user_has_the_last_word() {
        let chrome = win("C:\\P\\chrome.exe", "Chrome", "C:\\P\\chrome.exe");
        let whatsapp = win("C:\\Program Files\\WindowsApps\\5319275A.WhatsAppDesktop_2\\WhatsApp.Root.exe", "5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", "shell:AppsFolder\\5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App");
        let claude = win("C:\\Program Files\\WindowsApps\\Claude_20\\app\\claude.exe", "", "shell:AppsFolder\\Claude_pzs8sxrjxfjjc!Claude");
        // Of a Store app sometimes only the frame is known.
        let teams = win("", "MSTeams_8wekyb3d8bbwe!MSTeams", "shell:AppsFolder\\MSTeams_8wekyb3d8bbwe!MSTeams");
        for w in [&chrome, &whatsapp, &claude, &teams] { assert!(grows(&own(&[]), &keys_of(w)), "{w:?}"); }
        let explorer = win("C:\\Windows\\explorer.exe", "Microsoft.Windows.Explorer", "C:\\Windows\\explorer.exe");
        let calculator = win("", "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App", "shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        for w in [&explorer, &calculator, &win("C:\\Windows\\notepad.exe", "", "C:\\Windows\\notepad.exe"), &win("", "", "")] { assert!(!grows(&own(&[]), &keys_of(w)), "{w:?}"); }
        assert!(!grows(&own(&[("chrome", false)]), &keys_of(&chrome)) && grows(&own(&[("notepad", true)]), &keys_of(&win("C:\\Windows\\notepad.exe", "", ""))));
    }

    #[test]
    fn the_list_has_the_dock_first_then_what_else_is_large_and_nothing_twice() {
        let item = |name: &str, target: &str, kind, windows| DockItem { id: name.into(), name: name.into(), target: target.into(), kind, pinned: true, windows };
        let entry = |name: &str, target: &str| vt_search::AppEntry { name: name.into(), target: target.into() };
        let dock = vec![item("Finder", "C:\\Windows\\explorer.exe", PinKind::App, vec![]), item("Chrome", "C:\\P\\chrome.exe", PinKind::App, vec![]), item("Notes", "C:\\P\\notes.exe", PinKind::App, vec![win("C:\\P\\notes.exe", "Notes.Main", "C:\\P\\notes.exe")]),
            item("Downloads", "C:\\Users\\me\\Downloads", PinKind::Folder, vec![])];
        let others = || vec![entry("Google Chrome", "shell:AppsFolder\\Chrome"), entry("Word", "shell:AppsFolder\\Microsoft.Office.WINWORD.EXE.15"), entry("Paint", "shell:AppsFolder\\Microsoft.Paint_8wekyb3d8bbwe!App"),
            entry("Settings", "shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel")];
        let seen = |own: &BTreeMap<String, bool>| choices(dock.clone(), others(), own).into_iter().map(|c| (c.name, c.keys.join(" "), c.usual)).collect::<Vec<_>>();
        let row = |a: &str, b: &str, c| (a.to_string(), b.to_string(), c);
        assert_eq!(seen(&own(&[])), [row("Chrome", "chrome", true), row("Notes", "notes notes.main", false), row("Word", "winword", true)]);
        assert_eq!(seen(&own(&[("microsoft.paint", true), ("winword", false)])), [row("Chrome", "chrome", true), row("Notes", "notes notes.main", false), row("Paint", "microsoft.paint", false)]);
    }
}
