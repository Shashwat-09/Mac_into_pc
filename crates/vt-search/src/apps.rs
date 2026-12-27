//! Installed apps, read from the shell's own list (shell:AppsFolder).
use crate::rank::{Best, Needle, APP_BONUS};
use crate::{AppEntry, Hit, Kind};
use std::path::{Path, PathBuf};
use windows::core::PWSTR;
use windows::Win32::System::Com::{CoInitializeEx, CoTaskMemFree, CoUninitialize, IBindCtx, COINIT_APARTMENTTHREADED};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, SHGetKnownFolderItem, KF_FLAG_DEFAULT, SIGDN,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

const PREFIX: &str = "shell:AppsFolder\\";

/// The apps sorted by name, with the lowercase names ready for searching.
#[derive(Default)]
pub struct AppList {
    entries: Vec<AppEntry>,
    lower: Vec<String>,
}

impl AppList {
    pub fn new(mut entries: Vec<AppEntry>) -> AppList {
        entries.sort_by_cached_key(|e| (e.name.to_lowercase(), e.target.clone()));
        entries.dedup();
        let lower = entries.iter().map(|e| e.name.to_lowercase()).collect();
        AppList { entries, lower }
    }

    pub fn entries(&self) -> &[AppEntry] {
        &self.entries
    }

    pub(crate) fn search(&self, needle: &Needle, max: usize) -> Vec<Hit> {
        let mut best = Best::new(max);
        for (entry, name) in self.entries.iter().zip(&self.lower) {
            let quality = needle.quality(name);
            if quality > 0.0 {
                best.add(quality + APP_BONUS + 10.0 * needle.closeness(name), entry);
            }
        }
        let hit = |(score, e): (f32, &AppEntry)| Hit {
            kind: Kind::App, title: e.name.clone(), subtitle: "App".into(), target: e.target.clone(), score, modified: None, size: None,
        };
        best.items.into_iter().map(hit).collect()
    }
}

fn cache(data_dir: &Path) -> PathBuf {
    data_dir.join("apps.json")
}

/// None when the cache is missing or damaged.
pub fn load(data_dir: &Path) -> Option<AppList> {
    let bytes = std::fs::read(cache(data_dir)).ok()?;
    serde_json::from_slice(&bytes).ok().map(AppList::new)
}

pub fn save(data_dir: &Path, list: &[AppEntry]) {
    if let Ok(json) = serde_json::to_vec(list) {
        crate::write_cache(&cache(data_dir), &json);
    }
}

/// Uninstallers, web links and help files that programs put next to their real entry.
fn is_clutter(name: &str, id: &str) -> bool {
    let (name, id) = (name.to_lowercase(), id.to_lowercase());
    name.starts_with("uninstall")
        || id.contains("://")
        || [".url", ".html", ".txt", ".chm"].iter().any(|end| id.ends_with(end))
}

/// Balances CoInitializeEx on the calling thread.
struct Com(bool);
impl Com {
    fn enter() -> Com {
        // SAFETY: plain call; a failure (thread already in the other mode) means COM is usable but not ours to close.
        Com(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}
impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: pairs with the successful CoInitializeEx above, on the same thread.
            unsafe { CoUninitialize() }
        }
    }
}

/// Ask the shell for every app. None when the shell cannot answer.
pub fn enumerate() -> Option<Vec<AppEntry>> {
    // Declared first, so dropped after every COM object below.
    let _com = Com::enter();
    let mut out = Vec::new();
    // SAFETY: COM is initialised, all pointers are to locals, the crate releases the objects.
    unsafe {
        let folder: IShellItem = SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None).ok()?;
        let items: IEnumShellItems = folder.BindToHandler(None::<&IBindCtx>, &BHID_EnumItems).ok()?;
        loop {
            let mut next = [None::<IShellItem>];
            let mut fetched = 0u32;
            if items.Next(&mut next, Some(&mut fetched)).is_err() || fetched == 0 {
                break;
            }
            let Some(item) = next[0].take() else { break };
            let (Some(name), Some(id)) = (display_name(&item, SIGDN_NORMALDISPLAY), display_name(&item, SIGDN_PARENTRELATIVEPARSING))
            else { continue };
            if !name.trim().is_empty() && !id.is_empty() && !is_clutter(&name, &id) {
                out.push(AppEntry { name, target: format!("{PREFIX}{id}") });
            }
        }
    }
    Some(out)
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    // SAFETY: the shell returns a string we own; it is copied, then freed once.
    unsafe {
        let text: PWSTR = item.GetDisplayName(kind).ok()?;
        let copy = if text.is_null() { None } else { text.to_string().ok() };
        CoTaskMemFree(Some(text.0 as *const _));
        copy
    }
}

#[cfg(test)]
mod tests {
    use super::is_clutter;

    #[test]
    fn clutter_is_dropped() {
        assert!(is_clutter("Uninstall Foo", "Foo.Id"));
        assert!(is_clutter("uninstall foo", "Foo.Id"));
        assert!(is_clutter("Foo website", "https://foo.example/"));
        assert!(is_clutter("Foo website", "{6D809377}\\Foo\\Website.URL"));
        assert!(is_clutter("Read me", "{6D809377}\\Foo\\readme.txt"));
        assert!(is_clutter("Help", "{6D809377}\\Foo\\help.chm"));
        assert!(is_clutter("Manual", "{6D809377}\\Foo\\index.html"));
        assert!(!is_clutter("Notepad", "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"));
        assert!(!is_clutter("Foo Uninstaller Pro", "{6D809377}\\Foo\\foo.exe"));
    }
}
