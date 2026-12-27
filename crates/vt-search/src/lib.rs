//! Search: apps, files, calculator, units, currencies, times, switches, the weather, Windows settings pages.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

pub mod apps;
pub mod calc;
pub mod convert;
pub mod files;
mod rank;
pub mod settings_pages;
mod time;
mod toggle;
pub mod weather;
#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AppEntry {
    pub name: String,
    /// Pass to vt_win::launch. "shell:AppsFolder\\<id>".
    pub target: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum Kind { App, File, Folder, Calc, Convert, Setting, Web, Weather, Time, Toggle }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Hit {
    pub kind: Kind,
    pub title: String,
    pub subtitle: String,
    /// App/File/Folder/Setting/Web: what to launch. Calc/Convert/Time: the plain text to copy.
    /// Toggle: "dark=true" for set_control. Weather: empty, or "settings" while no place is chosen.
    pub target: String,
    pub score: f32,
    /// File/Folder: when it was last changed, Unix seconds. None: not known, or nothing on a disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modified: Option<u32>,
    /// File: bytes, right to about seven digits. None: a folder, empty, or not known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<u64>,
}

const MAX_APPS: usize = 4;
const MAX_FILES: usize = 5;
const MAX_SETTINGS: usize = 2;
/// Score of a calculation or conversion: above every name match.
const ANSWER: f32 = 1000.0;

/// Score of a word that may just as well be the name of something ("bluetooth"): below an app of that name (over 740),
/// above every file (under 700).
const WORD: f32 = 710.0;

/// How the switches stand. None: not known, or this PC has no such thing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct State {
    pub dark: Option<bool>,
    pub awake: Option<bool>,
    pub muted: Option<bool>,
    pub wifi: Option<bool>,
    pub bluetooth: Option<bool>,
}

/// Every list sits behind `RwLock<Arc<..>>`: a query clones the Arc and searches without a lock,
/// a refresh builds the new list first and then swaps it in.
pub struct Engine {
    data_dir: PathBuf,
    roots: Vec<PathBuf>,
    apps: RwLock<Arc<apps::AppList>>,
    files: RwLock<Arc<files::FileIndex>>,
    rates: RwLock<Option<Arc<convert::Rates>>>,
    state: RwLock<State>,
    /// The kept weather, and whether to show Fahrenheit.
    weather: RwLock<(Option<Arc<weather::Weather>>, bool)>,
    /// One refresh at a time. Never taken by query().
    refreshing: Mutex<()>,
}

impl Engine {
    /// Cheap: loads the cached lists from `data_dir` and returns at once. `roots` are the folders to index.
    pub fn open(data_dir: &Path, roots: Vec<PathBuf>) -> Engine {
        Engine {
            data_dir: data_dir.to_path_buf(),
            roots,
            apps: RwLock::new(Arc::new(apps::load(data_dir).unwrap_or_default())),
            files: RwLock::new(Arc::new(files::load(data_dir).unwrap_or_default())),
            rates: RwLock::new(convert::load(data_dir).map(Arc::new)),
            state: RwLock::default(),
            weather: RwLock::default(),
            refreshing: Mutex::new(()),
        }
    }

    /// Rebuild the app and file lists and, when `online`, refresh currency rates (at most every 12 h). Blocking: call on a worker thread.
    pub fn refresh(&self, online: bool) {
        time::warm_up();
        self.refresh_with(&apps::enumerate, &|old| files::walk(&self.roots, old), &|| if online { convert::download() } else { None })
    }

    /// The refresh itself, with its three slow sources passed in so tests can stand in for them.
    fn refresh_with(
        &self,
        list_apps: &dyn Fn() -> Option<Vec<AppEntry>>,
        walk: &dyn Fn(&files::FileIndex) -> files::FileIndex,
        download: &dyn Fn() -> Option<String>,
    ) {
        let _one_at_a_time = self.refreshing.lock().unwrap_or_else(|e| e.into_inner());
        // An empty answer means the shell was not ready: keep what we have.
        if let Some(list) = list_apps().filter(|l| !l.is_empty()) {
            apps::save(&self.data_dir, &list);
            swap(&self.apps, Arc::new(apps::AppList::new(list)));
        }
        // The walk is given the old list: a root that is missing or empty this time keeps its old entries.
        let old = read(&self.files);
        let index = walk(&old);
        drop(old);
        files::save(&self.data_dir, &index);
        swap(&self.files, Arc::new(index));
        self.renew_rates(download);
    }

    /// Only the currency rates, if there are none under 12 hours old. Blocking: up to 10 seconds, and longer while `refresh` runs.
    pub fn refresh_rates(&self) {
        let _one_at_a_time = self.refreshing.lock().unwrap_or_else(|e| e.into_inner());
        self.renew_rates(&convert::download);
    }

    fn renew_rates(&self, download: &dyn Fn() -> Option<String>) {
        if !convert::is_fresh(&self.data_dir) {
            if let Some(rates) = download().and_then(|xml| convert::parse_xml(&xml)) {
                convert::save(&self.data_dir, &rates);
                swap(&self.rates, Some(Arc::new(rates)));
            }
        }
    }

    pub fn set_state(&self, state: State) {
        swap(&self.state, state);
    }

    /// None: no place is chosen. A place without a reading yet is a `Weather` with only `place` filled in (`at` is 0).
    pub fn set_weather(&self, weather: Option<weather::Weather>, fahrenheit: bool) {
        swap(&self.weather, (weather.map(Arc::new), fahrenheit));
    }

    /// Best first. Under 30 ms for 200k files. Empty query gives an empty list.
    pub fn query(&self, q: &str, limit: usize) -> Vec<Hit> { self.query_of(q, limit, &[]) }

    /// The same for some kinds only: up to `limit` of them, and no line for the web unless it is asked for. No kinds means all.
    pub fn query_of(&self, q: &str, limit: usize, kinds: &[Kind]) -> Vec<Hit> {
        let q = q.trim();
        let most = |usual: usize| if kinds.is_empty() { usual } else { limit };
        if q.is_empty() || limit == 0 {
            return Vec::new();
        }
        let rates = read(&self.rates);
        let answer = calc::hit(q).or_else(|| convert::hit(q, rates.as_deref())).or_else(|| time::hit(q));
        let mut hits: Vec<Hit> = answer.into_iter().collect();
        let (weather, fahrenheit) = read(&self.weather);
        hits.extend(weather::hit(q, weather.as_deref(), fahrenheit));
        let toggles = toggle::hits(q, read(&self.state));
        if q.len() <= rank::MAX_QUERY {
            let needle = rank::Needle::new(q);
            hits.extend(read(&self.apps).search(&needle, most(MAX_APPS)));
            hits.extend(read(&self.files).search(&needle, most(MAX_FILES)));
            let mut pages = settings_pages::search(&needle, most(MAX_SETTINGS));
            // "bluetooth" and Enter opens the page and does not cut off the mouse: the switch comes right after its page.
            if let (Some(page), Some(toggle)) = (pages.first_mut(), toggles.first()) {
                if toggle.score == WORD {
                    page.score = page.score.max(WORD + 1.0);
                }
            }
            hits.extend(pages);
        }
        hits.extend(toggles);
        hits.sort_by(|a, b| b.score.total_cmp(&a.score));
        if !kinds.is_empty() {
            hits.retain(|h| kinds.contains(&h.kind));
            hits.truncate(limit);
            if kinds.contains(&Kind::Web) && hits.len() < limit {
                hits.push(web_hit(q));
            }
            return hits;
        }

        // The web line always keeps its place at the end; with room for one line only, a real match goes first.
        let web = limit > 1 || hits.is_empty();
        hits.truncate(limit - usize::from(web));
        if web {
            hits.push(web_hit(q));
        }
        hits
    }

    pub fn apps(&self) -> Vec<AppEntry> {
        read(&self.apps).entries().to_vec()
    }
}

fn read<T: Clone>(lock: &RwLock<T>) -> T {
    lock.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn swap<T>(lock: &RwLock<T>, new: T) {
    let old = std::mem::replace(&mut *lock.write().unwrap_or_else(|e| e.into_inner()), new);
    // Freeing a big list takes a while: do it after the lock is released.
    drop(old);
}

fn web_hit(q: &str) -> Hit {
    let mut url = String::from("https://www.google.com/search?q=");
    for b in q.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            url.push(b as char);
        } else {
            url.push_str(&format!("%{b:02X}"));
        }
    }
    Hit { kind: Kind::Web, title: format!("Search the web for \u{201c}{q}\u{201d}"), subtitle: "Google".into(), target: url, score: 0.0, modified: None, size: None }
}

/// Write to a temp file next to `path`, then rename, so a crash never leaves half a file.
/// A cache that cannot be written is only a slower next start, so errors end here.
fn write_cache(path: &Path, bytes: &[u8]) {
    let temp = path.with_extension(format!("tmp{}", std::process::id()));
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if std::fs::write(&temp, bytes).and_then(|_| std::fs::rename(&temp, path)).is_err() {
        let _ = std::fs::remove_file(&temp);
    }
}
