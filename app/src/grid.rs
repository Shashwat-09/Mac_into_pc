//! The app grid: the user's own order and folders. Kept in grid.json next to the settings.
use crate::{commands::run, state::{self, lock, AppState}};
use serde::{Deserialize, Serialize};
use std::{collections::{BTreeMap, HashMap, HashSet}, io::{ErrorKind, Write}, path::Path, sync::Mutex};
use tauri::{AppHandle, Manager};

const MOST: usize = 2000;
const NAME: usize = 60;
const NEW_NAME: &str = "New folder";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Grid {
    /// Targets of apps and ids of folders, in the order the user made. Empty: by name.
    pub order: Vec<String>,
    pub folders: Vec<Folder>,
    /// Target -> how often it was started from the Apps window: its row of suggestions.
    pub uses: BTreeMap<String, u32>,
}
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Folder { pub id: String, pub name: String, pub items: Vec<String> }

/// What the file says. Read at the first question, and held while the file is written, so changes are saved one after the other.
static KEPT: Mutex<Option<Grid>> = Mutex::new(None);

fn size(g: &Grid) -> usize { g.order.len() + g.folders.iter().map(|f| f.items.len() + 1).sum::<usize>() }

/// Every id once, an app in at most one folder, no folder with less than two apps. Apps that are not installed now are kept.
fn clean(g: Grid) -> Grid {
    let (mut ids, mut inside) = (HashSet::new(), HashSet::new());
    let mut loose: HashMap<String, Vec<String>> = HashMap::new();
    let mut folders = Vec::new();
    for mut f in g.folders {
        if f.id.is_empty() || !ids.insert(f.id.clone()) { continue; }
        f.items.retain(|i| !i.is_empty() && inside.insert(i.clone()));
        if f.items.len() < 2 {
            for i in &f.items { inside.remove(i); }
            loose.insert(f.id, f.items);
            continue;
        }
        f.name = f.name.trim().chars().take(NAME).collect::<String>().trim_end().to_string();
        if f.name.is_empty() { f.name = NEW_NAME.into(); }
        folders.push(f);
    }
    let mut seen = HashSet::new();
    let order = g.order.into_iter()
        .flat_map(|id| loose.remove(&id).unwrap_or_else(|| vec![id])) // the last app of a folder takes its place
        .filter(|id| !id.is_empty() && !inside.contains(id) && seen.insert(id.clone()))
        .collect();
    let mut uses = g.uses;
    uses.retain(|t, n| !t.is_empty() && *n > 0);
    if uses.len() > MOST {
        let mut most: Vec<_> = uses.into_iter().collect();
        most.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        most.truncate(MOST);
        uses = most.into_iter().collect();
    }
    Grid { order, folders, uses }
}

/// Counts only go up, and only for apps that are installed: a page that still has an older grid takes none away.
fn count(old: &BTreeMap<String, u32>, new: BTreeMap<String, u32>, known: impl Fn() -> HashSet<String>) -> BTreeMap<String, u32> {
    let mut all = old.clone();
    let more: Vec<_> = new.into_iter().filter(|(t, n)| *n > old.get(t).copied().unwrap_or(0)).collect();
    if more.is_empty() { return all; }
    let known = known();
    all.extend(more.into_iter().filter(|(t, _)| known.contains(t)));
    all
}

fn load(dir: &Path) -> Result<Grid, String> {
    let file = dir.join("grid.json");
    let bytes = match std::fs::read(&file) {
        Ok(b) => b,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Grid::default()),
        // It is there but locked: not a reason to forget the order.
        Err(e) => return Err(state::plain(e.to_string(), "The order of your apps could not be read.")),
    };
    let read = serde_json::from_slice::<Grid>(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes));
    if let Some(g) = read.ok().filter(|g| size(g) <= MOST) { return Ok(clean(g)); }
    if let Err(e) = std::fs::rename(&file, dir.join("grid.bad.json")) { state::log(&format!("a damaged grid could not be set aside: {e}")); }
    Ok(Grid::default())
}

fn save(dir: &Path, g: &Grid) -> Result<(), String> {
    let go = || -> std::io::Result<()> {
        let temp = dir.join("grid.json.tmp");
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(&serde_json::to_vec_pretty(g)?)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, dir.join("grid.json"))
    };
    go().map_err(|e| state::plain(e.to_string(), "The order of your apps could not be saved."))
}

fn get(kept: &Mutex<Option<Grid>>, dir: &Path) -> Result<Grid, String> {
    let mut kept = lock(kept);
    if let Some(g) = &*kept { return Ok(g.clone()); }
    let g = load(dir)?;
    *kept = Some(g.clone());
    Ok(g)
}

fn set(kept: &Mutex<Option<Grid>>, dir: &Path, mut new: Grid, known: impl Fn() -> HashSet<String>) -> Result<Grid, String> {
    if size(&new) > MOST { return Err("The app grid holds up to 2,000 apps and folders.".into()); }
    let mut kept = lock(kept);
    if kept.is_none() { *kept = load(dir).ok(); }
    new.uses = count(&kept.as_ref().map(|g| g.uses.clone()).unwrap_or_default(), new.uses, known);
    let new = clean(new);
    if kept.as_ref() != Some(&new) {
        save(dir, &new)?; // only a saved order is remembered
        *kept = Some(new.clone());
    }
    Ok(new)
}

#[tauri::command]
pub async fn grid_get(app: AppHandle) -> Result<Grid, String> { run(move || get(&KEPT, &app.state::<AppState>().dir)).await }

#[tauri::command]
pub async fn grid_set(app: AppHandle, grid: Grid) -> Result<Grid, String> { 
    run(move || {
        let st = app.state::<AppState>();
        set(&KEPT, &st.dir, grid, || st.engine.apps().into_iter().map(|a| a.target).collect())
    })
    .await
 }

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("mac_into_pc-grid-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }
    fn list(s: &str) -> Vec<String> { s.split_whitespace().map(String::from).collect() }
    fn uses(all: &[(&str, u32)]) -> BTreeMap<String, u32> { all.iter().map(|(t, n)| (t.to_string(), *n)).collect() }
    fn installed() -> HashSet<String> { ["a", "b"].map(String::from).into() }
    fn folder(id: &str, name: &str, items: &str) -> Folder { Folder { id: id.into(), name: name.into(), items: list(items) } }

    #[test]
    fn ids_are_unique_and_an_app_is_in_one_folder() {
        let g = clean(Grid { order: list("a f a b c f gone"), folders: vec![folder("f", "One", "b c b"), folder("g", "Two", "c d e"), folder("f", "Again", "x y"), folder("", "No id", "p q")], ..Grid::default() });
        assert_eq!(g, Grid { order: list("a f gone"), folders: vec![folder("f", "One", "b c"), folder("g", "Two", "d e")], ..Grid::default() });
        assert_eq!(clean(g.clone()), g, "cleaning twice changes nothing");
    }

    #[test]
    fn a_folder_with_one_app_dissolves_in_its_place() {
        let g = clean(Grid { order: list("a f b e"), folders: vec![folder("f", "One", "x"), folder("e", "None", "")], ..Grid::default() });
        assert_eq!(g, Grid { order: list("a x b"), folders: vec![], ..Grid::default() });
    }

    #[test]
    fn names_are_cut_at_60_characters_and_never_empty() {
        let name = |n: &str| clean(Grid { order: vec![], folders: vec![folder("f", n, "a b")], ..Grid::default() }).folders[0].name.clone();
        assert_eq!(name(&"é".repeat(80)), "é".repeat(60));
        assert_eq!((name("  Work "), name("   ")), ("Work".into(), NEW_NAME.into()));
    }

    #[test]
    fn a_saved_grid_comes_back_and_the_file_is_read_once() {
        let (d, kept) = (temp("saved"), Mutex::new(None));
        assert_eq!(get(&kept, &d), Ok(Grid::default()));
        let g = Grid { order: list("b f a"), folders: vec![folder("f", "Work", "c d")], ..Grid::default() };
        for _ in 0..2 { assert_eq!(set(&kept, &d, g.clone(), installed), Ok(g.clone())); }
        assert_eq!(get(&Mutex::new(None), &d), Ok(g.clone()), "after a restart");
        std::fs::write(d.join("grid.json"), "changed behind our back").unwrap();
        assert_eq!(get(&kept, &d), Ok(g));
        assert!(!d.join("grid.json.tmp").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let d = temp("damaged");
        std::fs::write(d.join("grid.json"), b"{ \"order\": [").unwrap();
        assert_eq!(load(&d), Ok(Grid::default()));
        assert_eq!(std::fs::read(d.join("grid.bad.json")).unwrap(), b"{ \"order\": [");
        assert!(!d.join("grid.json").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn too_much_or_unsaved_changes_nothing() {
        let (d, kept) = (temp("limits"), Mutex::new(None));
        let many = |n: usize| Grid { order: (0..n).map(|i| i.to_string()).collect(), folders: vec![], ..Grid::default() };
        assert!(set(&kept, &d, many(MOST), installed).is_ok());
        let e = set(&kept, &d, many(MOST + 1), installed).unwrap_err();
        assert!(e.len() < 90 && e.ends_with('.'), "{e}");
        assert!(set(&kept, &d.join("no such folder"), many(3), installed).is_err());
        assert_eq!(get(&kept, &d), Ok(many(MOST)));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn a_file_without_counts_is_readable() {
        let d = temp("older");
        std::fs::write(d.join("grid.json"), r#"{ "order": ["b", "a"], "folders": [] }"#).unwrap();
        assert_eq!(load(&d), Ok(Grid { order: list("b a"), ..Grid::default() }));
        assert!(!d.join("grid.bad.json").exists());
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn only_a_known_app_is_counted_and_no_count_goes_down() {
        let (d, kept) = (temp("counts"), Mutex::new(None));
        let with = |u: &[(&str, u32)]| Grid { order: list("b a"), uses: uses(u), ..Grid::default() };
        assert_eq!(set(&kept, &d, with(&[("a", 1), ("stranger", 5), ("", 2), ("b", 0)]), installed), Ok(with(&[("a", 1)])));
        assert_eq!(set(&kept, &d, with(&[("a", 2), ("b", 1)]), installed), Ok(with(&[("a", 2), ("b", 1)])));
        // The full screen saves an order with counts it read long ago, or with none.
        assert_eq!(set(&kept, &d, with(&[("a", 1)]), installed), Ok(with(&[("a", 2), ("b", 1)])));
        assert_eq!(set(&Mutex::new(None), &d, with(&[]), installed), Ok(with(&[("a", 2), ("b", 1)])), "after a restart");
        // An app that is gone keeps its count, but gets no more.
        assert_eq!(set(&kept, &d, with(&[("a", 3), ("b", 2)]), || ["a".to_string()].into()), Ok(with(&[("a", 3), ("b", 1)])));
        let _ = std::fs::remove_dir_all(d);
    }
}
