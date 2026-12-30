//! Mac icons: every app on a rounded tile, pictures from an icon pack of the user, and pictures the user chose.
//!
//! An icon is made once at 256 px, kept as a file, and made smaller from there. Pictures of a pack are only read where they are.
use crate::{commands::run, dock, settings::{self, IconStyle, Settings}, state::{self, lock, AppState}};
use image::{imageops::{self, FilterType}, RgbaImage};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{atomic::{AtomicU32, AtomicU64, Ordering::Relaxed}, mpsc, Arc, Condvar, Mutex, OnceLock},
    time::{Duration, Instant, UNIX_EPOCH},
};
use tauri::{AppHandle, Manager};

mod files;

type Bytes = Arc<Vec<u8>>;
/// Goes up when icons are drawn in another way, so that old files are not used again.
const VERSION: u32 = 7;
/// Every icon is made at this size.
const N: usize = 256;
/// The tile in that field: 103 of 128, as on a Mac.
const TILE: f32 = 206.0;
/// How much of the tile an icon takes that stands on it: a round one, one that fills its square, any other.
const ROUND: f32 = 0.78;
const FULL: f32 = 0.68;
const ON_TILE: f32 = 0.74;
/// The radius of a corner, of the width of the tile. Measured on a Mac; the curve begins well before a circle would.
const CORNER: f32 = 0.255;
/// The darkest grey of a drawing on glass, and on a tinted tile, where it must stand out from the deep ground.
const ON_CLEAR: f32 = 0.56;
const ON_TINT: f32 = 0.74;

// ---------- questions that may hang ----------
/// Windows can need minutes for the icon of one broken shortcut or a file on a network drive that is gone.
const PATIENCE: Duration = Duration::from_secs(3);
const MOST_LATE: usize = 16;
/// Targets that were given up on while their thread still works.
static LATE: Mutex<Vec<String>> = Mutex::new(Vec::new());
#[derive(Debug, PartialEq)]
struct Late;

/// Runs `work` on a thread of its own, and leaves it to itself when it needs too long. What it finds later is still kept.
/// A target whose thread still works is not asked again, and with too many such threads nothing new is started.
fn in_time<T: Send + 'static>(late: &'static Mutex<Vec<String>>, target: &str, limit: Duration, work: impl FnOnce() -> Option<T> + Send + 'static) -> Result<Option<T>, Late> {
    { let l = lock(late); if l.len() >= MOST_LATE || l.iter().any(|t| t == target) { return Err(Late); } }
    let (tx, rx) = mpsc::sync_channel(0);
    let name = target.to_string();
    std::thread::Builder::new().name("mac_into_pc icon".into()).spawn(move || {
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or(None);
        if tx.send(found).is_err() {
            let mut l = lock(late);
            if let Some(i) = l.iter().position(|t| *t == name) { l.swap_remove(i); }
        }
    }).map_err(|_| Late)?;
    match rx.recv_timeout(limit) {
        Ok(found) => Ok(found),
        Err(mpsc::RecvTimeoutError::Disconnected) => Ok(None),
        // On the list before the receiver goes, so the thread always finds itself there.
        Err(mpsc::RecvTimeoutError::Timeout) => { lock(late).push(target.to_string()); Err(Late) }
    }
}

/// The same limit for pictures from elsewhere: nothing after it.
pub fn patiently<T: Send + 'static>(name: &str, work: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    in_time(&LATE, name, PATIENCE, work).unwrap_or(None)
}

// ---------- finding a pack ----------
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Pack { pub name: String, pub path: String }

const DEPTH: usize = 6;
const MOST_FOLDERS: usize = 20_000;
const SEARCH_TIME: Duration = Duration::from_secs(5);
/// Offline, or filled by the cloud when it is opened: reading it could start a download.
const IN_CLOUD: u32 = 0x1000 | 0x4_0000 | 0x40_0000;

fn in_cloud(m: &std::fs::Metadata) -> bool { m.file_attributes() & IN_CLOUD != 0 }

/// Small letters and digits only. A plus stays a word: "Notepad++" is not Notepad.
fn plain(s: &str) -> String {
    s.replace('+', "plus").chars().flat_map(char::to_lowercase).filter(|c| c.is_alphanumeric()).collect()
}

fn pngs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(list) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut all: Vec<_> = list.flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
        .filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), p))).collect();
    all.sort();
    all
}
fn folders(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()
}

/// A folder of icons is one that has a picture for the Finder.
fn is_icons(dir: &Path) -> bool {
    ["", "Light", "Dark", "Clear"].iter().any(|d| ["explorer.png", "Finder.png"].iter().any(|f| dir.join(d).join(f).is_file()))
}

/// The folder with the icons of a pack: `dir` is the pack, or that folder itself.
fn icons_of(dir: &Path) -> Option<PathBuf> { [dir.join("icons"), dir.to_path_buf()].into_iter().find(|d| is_icons(d)) }

/// Packs below `roots`, the one with most pictures first.
fn search(roots: &[PathBuf], depth: usize) -> Vec<Pack> {
    let end = Instant::now() + SEARCH_TIME;
    let mut queue: VecDeque<(PathBuf, usize)> = roots.iter().map(|r| (r.clone(), 0)).collect();
    let (mut seen, mut found) = (0, Vec::new());
    while let Some((dir, level)) = queue.pop_front() {
        seen += 1;
        if seen > MOST_FOLDERS || Instant::now() > end { break; }
        if is_icons(&dir.join("icons")) {
            found.push(dir);
            continue;
        }
        if level >= depth { continue; }
        let Ok(list) = std::fs::read_dir(&dir) else { continue };
        for e in list.flatten() {
            let name = e.file_name().to_string_lossy().to_lowercase();
            // Never through a link: it may lead back to where we are.
            if !e.file_type().is_ok_and(|t| t.is_dir()) || name.starts_with(['.', '$']) || name == "node_modules" { continue; }
            if e.metadata().is_ok_and(|m| in_cloud(&m)) { continue; }
            queue.push_back((e.path(), level + 1));
        }
    }
    let mut packs: Vec<(usize, Pack)> = found.into_iter().map(|d| {
        let count = ["", "Light", "Dark", "Clear"].iter().map(|s| pngs(&d.join("icons").join(s)).len()).sum();
        (count, Pack { name: d.file_name().unwrap_or_default().to_string_lossy().into_owned(), path: d.to_string_lossy().into_owned() })
    }).collect();
    packs.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.path.cmp(&b.1.path)));
    packs.into_iter().map(|p| p.1).collect()
}

fn roots() -> Vec<PathBuf> {
    use windows::Win32::UI::Shell::{FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_Pictures};
    [&FOLDERID_Downloads, &FOLDERID_Documents, &FOLDERID_Pictures].into_iter().filter_map(dock::known_folder).collect()
}

/// What the search found. None: it has not ended yet.
static FOUND: (Mutex<Option<Vec<Pack>>>, Condvar) = (Mutex::new(None), Condvar::new());

/// Goes up with every search: a pack that is open is compared with its files again then.
static SEARCHES: AtomicU64 = AtomicU64::new(0);

fn remember(dir: &Path, packs: Vec<Pack>) {
    if let Ok(text) = serde_json::to_vec(&packs) { let _ = std::fs::write(dir.join("icon-packs.json"), text); }
    *lock(&FOUND.0) = Some(packs);
    SEARCHES.fetch_add(1, Relaxed);
    FOUND.1.notify_all();
}

/// Looks through the folders once per run on a thread of its own. Until that has ended the last run's answer counts.
fn start_search(dir: &Path) {
    static ONCE: OnceLock<()> = OnceLock::new();
    ONCE.get_or_init(|| {
        let last = std::fs::read(dir.join("icon-packs.json")).ok().and_then(|b| serde_json::from_slice::<Vec<Pack>>(&b).ok());
        if let Some(last) = last.filter(|l| l.first().is_some_and(|p| icons_of(Path::new(&p.path)).is_some())) { *lock(&FOUND.0) = Some(last); }
        let dir = dir.to_path_buf();
        crate::background::aside(move || {
            let packs = std::panic::catch_unwind(|| search(&roots(), DEPTH)).unwrap_or_default();
            remember(&dir, packs);
        });
    });
}

/// The best pack on this PC. Waits for the search: only for threads that make pictures.
fn auto(dir: &Path) -> Option<PathBuf> {
    start_search(dir);
    let (found, _) = FOUND.1.wait_timeout_while(lock(&FOUND.0), SEARCH_TIME + Duration::from_secs(2), |f| f.is_none()).unwrap_or_else(|e| e.into_inner());
    found.as_ref().and_then(|f| f.first()).map(|p| PathBuf::from(&p.path))
}

// ---------- what is in a pack ----------
type Shelf = HashMap<String, PathBuf>;
/// A picture at 16 by 16 to compare it with others.
type Print = Vec<u8>;

/// The pictures of a pack by name, letters and digits only.
#[derive(Default)]
struct Art {
    root: Shelf,
    root_dark: Shelf,
    light: Shelf,
    dark: Shelf,
    clear: Shelf,
    /// Clear pictures from a folder in the pack or next to it.
    loose: Shelf,
    logo: Option<PathBuf>,
    /// Path, date and size of every picture.
    stamp: u64,
    /// The pictures of `light` that are small enough to compare others with.
    small: OnceLock<Vec<(String, PathBuf)>>,
    prints: Mutex<HashMap<PathBuf, Option<Print>>>,
    ratios: Mutex<HashMap<PathBuf, f32>>,
    /// What was picked for whom.
    picks: Mutex<HashMap<String, Option<Hit>>>,
}
/// A larger picture of a pack is not used: one of 8192 px takes 256 MB.
const LARGEST_ART: u32 = 2048;
/// This much of a pack is unpacked to find copies, half a second of work.
const MOST_PIXELS: u64 = 48 << 20;
const MOST_PICKS: usize = 4000;

/// Date and size of a file.
fn stamp_of(path: &Path) -> Option<(u64, u64)> { std::fs::metadata(path).ok().filter(|m| m.is_file()).map(|m| (time_of(&m), m.len())) }

/// The smallest pictures first, as many as fit into `budget` pixels. Only their first bytes are read.
fn worth_comparing(shelf: &Shelf, budget: u64) -> Vec<(String, PathBuf)> {
    let size = |p: &Path| image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.into_dimensions().ok();
    let mut all: Vec<(u64, &String, &PathBuf)> = shelf.iter().filter_map(|(n, p)| {
        let (w, h) = size(p)?;
        (w.max(h) <= LARGEST_ART).then_some((w as u64 * h as u64, n, p))
    }).collect();
    all.sort();
    let mut sum = 0;
    all.into_iter().take_while(|a| { sum += a.0; sum <= budget }).map(|a| (a.1.clone(), a.2.clone())).collect()
}

/// `own`: the pack has this picture in the style that was asked for.
#[derive(Debug, PartialEq, Clone)]
struct Hit { path: PathBuf, name: String, own: bool }

impl Art {
    /// `dir` is a pack, its icons folder, or a folder above packs.
    fn open(dir: &Path) -> Option<Art> {
        let icons = icons_of(dir).or_else(|| Some(Path::new(&search(&[dir.to_path_buf()], 3).first()?.path).join("icons")))?;
        let pack = if icons.file_name().is_some_and(|n| n.eq_ignore_ascii_case("icons")) { icons.parent()? } else { &icons }.to_path_buf();
        let shelf = |d: PathBuf| -> Shelf { pngs(&d).into_iter().map(|(n, p)| (plain(&n), p)).collect() };
        let mut art = Art { light: shelf(icons.join("Light")), dark: shelf(icons.join("Dark")), clear: shelf(icons.join("Clear")), ..Art::default() };
        for (name, path) in pngs(&icons) {
            let low = name.to_lowercase();
            match low.strip_suffix("_dark") { Some(n) => art.root_dark.insert(plain(n), path), None => art.root.insert(plain(&low), path) };
        }
        art.logo = Some(pack.join("logo").join("logo.png")).filter(|p| p.is_file());
        // "Clear Icons" in the pack, next to it, or in a folder next to it that is called clear. A few pictures are no set.
        let clear = |d: &Path| -> Vec<PathBuf> { folders(d).into_iter().filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains("clear"))).collect() };
        let next = pack.parent().map(clear).unwrap_or_default();
        art.loose = clear(&pack).into_iter().chain(next.iter().flat_map(|d| clear(d))).chain(next.clone()).map(shelf).find(|s| s.len() >= 5).unwrap_or_default();
        let mut files: Vec<&PathBuf> = [&art.root, &art.root_dark, &art.light, &art.dark, &art.clear, &art.loose].into_iter().flat_map(|s| s.values()).chain(&art.logo).collect();
        files.sort();
        let mut h = DefaultHasher::new();
        for f in files { (f, stamp_of(f)).hash(&mut h); }
        art.stamp = h.finish();
        Some(art)
    }

    /// `find` runs once for each `who`, without a lock: it may have to unpack pictures.
    fn once(&self, who: String, find: impl FnOnce() -> Option<Hit>) -> Option<Hit> {
        if let Some(h) = lock(&self.picks).get(&who) { return h.clone(); }
        let hit = find();
        let mut picks = lock(&self.picks);
        if picks.len() >= MOST_PICKS { picks.clear(); }
        picks.insert(who, hit.clone());
        hit
    }

    fn base(&self, name: &str) -> Option<&PathBuf> { self.root.get(name).or_else(|| self.light.get(name)) }
    fn has(&self, name: &str) -> bool { [&self.root, &self.root_dark, &self.light, &self.dark, &self.clear, &self.loose].iter().any(|s| s.contains_key(name)) }

    /// The first of `names` that the pack has, in the wanted style if it can be.
    fn pick(&self, names: &[String], style: IconStyle) -> Option<Hit> {
        // Packs like to give WhatsApp the picture of the phone. Then its own icon is better.
        let right = |n: &str, p: &Path| n != "whatsapp" || read_art(p).is_none_or(|i| has_ring(&i));
        let first = names.iter().find_map(|n| Some((n, self.base(n).filter(|p| right(n, p))?)));
        let sets: &[&Shelf] = match style {
            IconStyle::Default => &[],
            IconStyle::Dark => &[&self.root_dark, &self.dark],
            // Glass first, so that all icons of this style look alike.
            IconStyle::Clear => &[&self.loose, &self.clear],
            IconStyle::Tinted => &[&self.clear, &self.loose],
        };
        if !sets.is_empty() {
            // The picture of a program is often a copy of a Mac one, which then has the other styles too.
            let twin = first.and_then(|(n, p)| if self.light.contains_key(n) { None } else { self.twin(p) });
            let order = first.map(|f| f.0.clone()).into_iter().flat_map(|n| [twin.clone(), Some(n)]).flatten().chain(names.iter().cloned());
            for n in order {
                if let Some(p) = sets.iter().find_map(|s| s.get(&n)) { return Some(Hit { path: p.clone(), name: n, own: true }); }
            }
        }
        first.map(|(n, p)| Hit { path: p.clone(), name: n.clone(), own: style == IconStyle::Default })
    }

    /// The Mac picture that `path` is a copy of. Threads that ask together may do the same work, but none waits for another.
    fn twin(&self, path: &Path) -> Option<String> {
        let mine = print(&read_art(path)?)?;
        let small = match self.small.get() {
            Some(s) => s,
            None => { let found = worth_comparing(&self.light, MOST_PIXELS); self.small.get_or_init(|| found) }
        };
        let far = |p: &Path| -> Option<u32> {
            let known = lock(&self.prints).get(p).cloned();
            let print = known.unwrap_or_else(|| {
                let made = read_art(p).and_then(|i| print(&i));
                lock(&self.prints).insert(p.to_path_buf(), made.clone());
                made
            })?;
            Some(print.iter().zip(&mine).map(|(a, b)| a.abs_diff(*b) as u32).sum::<u32>() / print.len().max(1) as u32)
        };
        small.iter().filter_map(|(n, p)| Some((far(p)?, n))).min().filter(|m| m.0 <= 6).map(|m| m.1.clone())
    }

    /// The side of a tile in the pictures next to `path`, as a part of the whole picture.
    fn ratio(&self, path: &Path) -> f32 {
        let dir = path.parent().unwrap_or(path).to_path_buf();
        if let Some(r) = lock(&self.ratios).get(&dir) { return *r; }
        let r = ["Finder.png", "explorer.png", "Safari.png", "Calculator.png"].iter().find_map(|f| {
            let img = read_art(&dir.join(f))?;
            let b = solid_box(&img, 128)?;
            square(b).then(|| b.2.max(b.3) as f32 / img.width() as f32)
        }).unwrap_or(0.84);
        lock(&self.ratios).insert(dir, r);
        r
    }
}

fn print(img: &RgbaImage) -> Option<Print> {
    let b = solid_box(img, 128)?;
    let part = imageops::crop_imm(img, b.0, b.1, b.2, b.3).to_image();
    Some(imageops::resize(&premultiplied(part), 16, 16, FilterType::Triangle).into_raw())
}

// ---------- which picture belongs to an app ----------
/// What is known about an app: its program file, the parts of its app id, its name.
#[derive(Debug, Default, PartialEq)]
struct Who {
    exe: Option<String>,
    ids: Vec<String>,
    /// What the app calls itself. A program file without such a name only has `stem`, which proves nothing.
    name: Option<String>,
    stem: Option<String>,
    /// The program is a part of Windows.
    system: bool,
}

/// Pictures of a pack that are not for an app.
const NOT_APPS: &[&str] = &["pad", "startmenu", "systemtray", "network", "custom", "logo", "trashempty", "trashfull"];
/// Common words: a program file or an app id called like this says nothing, and "Home Assistant" is not Home.
const COMMON: &[&str] = &[
    "app", "airdrop", "appstore", "appletv", "books", "calculator", "calendar", "camera", "clock", "contacts", "facetime", "files", "findmy", "finder", "fitness",
    "freeform", "games", "health", "home", "keynote", "launchpad", "mail", "maps", "measure", "messages", "mirroring", "music", "news", "notes", "numbers", "pages",
    "passwords", "phone", "photobooth", "photos", "podcasts", "podcast", "preview", "reminders", "safari", "shortcuts", "siri", "stocks", "systemsettings", "settings",
    "terminal", "textedit", "translate", "voicememos", "wallet", "watch", "weather", "code", "todo", "time", "word", "access", "drive", "edge", "teams", "apps",
    "designer", "zen", "comet", "explorer", "notepad", "itunes", "mediaplayer", "framer", "messenger", "zoom", "outlook", "calc", "resolve",
];
/// Not even an app with exactly this name is surely the one in the pack.
const VAGUE: &[&str] = &["code", "explorer", "time", "calc", "resolve", "access", "edge"];
/// Words after a name that do not make it another app.
const HARMLESS: &[&str] = &[
    "desktop", "app", "for", "windows", "beta", "nightly", "classic", "web", "new", "legacy", "portable", "x64", "x86", "bit", "client", "private", "browsing",
];
const MAKERS: &[&str] = &["microsoft", "google", "adobe", "apple", "mozilla"];

/// Ids of an app (program file, part of the app id, or full name), and the names its picture may have, best first.
const KNOWN: &[(&[&str], &[&str])] = &[
    (&["explorer", "fileexplorer", "windowsexplorer", "microsoftwindowsexplorer"], &["explorer", "Finder"]),
    (&["msedge", "microsoftedge"], &["msedge", "Edge"]),
    (&["windowsstore", "winstoreapp", "microsoftstore"], &["winstore.app", "App Store"]),
    (&["immersivecontrolpanel", "systemsettings"], &["systemsettings", "System Settings", "Settings"]),
    (&["controlpanel"], &["ControlPanel", "ControlPlanel", "System Settings"]),
    (&["olk", "outlookforwindows", "windowslivemail", "windowsmail", "hxoutlook"], &["olk", "Mail", "Outlook"]),
    (&["outlook"], &["Outlook", "olk", "Mail"]),
    (&["windowslivecalendar", "hxcalendarappimm"], &["Calendar"]),
    (&["windowsphotos", "photosapp"], &["Photos"]),
    (&["windowscamera"], &["Camera"]),
    (&["windowsalarms", "alarmsclock"], &["time", "Clock"]),
    (&["windowsmaps"], &["Maps"]),
    (&["bingweather"], &["microsoft.msn.weather", "Weather"]),
    (&["bingnews"], &["News"]),
    (&["bingfinance"], &["Stocks"]),
    (&["bingtranslator"], &["Translate"]),
    (&["windowsterminal", "wt", "cmd", "powershell", "pwsh", "openconsole", "commandprompt", "windowspowershell"], &["windowsterminal", "Terminal"]),
    (&["windowsnotepad", "notepad"], &["notepad", "TextEdit", "Notes"]),
    (&["microsoftstickynotes", "stickynotes", "stickynotesnew"], &["Stickies", "Notes"]),
    (&["windowscalculator", "calc", "calculatorapp"], &["calculatorapp", "Calculator"]),
    (&["zunemusic", "microsoftmediaplayer"], &["microsoft.media.player", "Music", "Quicktime Player", "Media Player"]),
    (&["wmplayer", "mediaplayer32", "windowsmediaplayerlegacy"], &["wmplayer", "Quicktime Player", "Media Player"]),
    (&["zunevideo"], &["Quicktime Player"]),
    (&["windowssoundrecorder", "voicerecorder", "soundrecorder"], &["Voice Memos"]),
    (&["whatsapp", "whatsappdesktop", "whatsapproot"], &["whatsapp"]),
    (&["msteams", "microsoftteams"], &["ms-teams", "Teams", "FaceTime"]),
    (&["yourphone", "phoneexperiencehost", "phonelink"], &["phoneexperiencehost", "Phone Link", "Phone", "Mirroring"]),
    (&["taskmgr", "taskmanager"], &["taskmgr", "Activity Monitor"]),
    (&["todos", "microsofttodo"], &["todo", "Reminders", "To Do"]),
    (&["gamingapp", "xboxpcapp", "xbox"], &["xboxpcapp", "Games"]),
    (&["visualstudiocode", "vscode", "code"], &["code", "VS Code"]),
    (&["obs64", "obs32", "obsstudio"], &["obs", "OBS Studio"]),
    (&["telegramdesktop"], &["Telegram"]),
    (&["spotifymusic"], &["Spotify"]),
    (&["applemusic", "applemusicwin"], &["applemusic", "Music"]),
    (&["appletvwin"], &["Apple TV"]),
    (&["icloudpasswords"], &["Passwords"]),
    (&["sechealthui", "windowssecurity"], &["Windows Defender"]),
    (&["skydrive", "onedrive"], &["OneDrive"]),
    (&["winword"], &["winword", "Word"]),
    (&["excel"], &["Excel"]),
    (&["powerpnt"], &["powerpnt", "Powerpoint"]),
    (&["msaccess"], &["Access"]),
    (&["googledrivefs", "googledrive"], &["Google Drive", "Drive"]),
    (&["obsidian"], &["Obsidian", "Obsedian"]),
    (&["qbittorrent"], &["qBittorrent", "qBitorrent"]),
    (&["resolve", "davinciresolve"], &["DaVinci Resolve", "DaVinci"]),
    (&["afterfx"], &["After Effects"]),
];

/// The program file name of a path: "C:\x\Code.exe" gives "code".
fn exe_of(path: &str) -> Option<String> {
    let (stem, ext) = path.rsplit(['\\', '/']).next()?.rsplit_once('.')?;
    ext.eq_ignore_ascii_case("exe").then(|| plain(stem)).filter(|s| !s.is_empty())
}

/// Programs that come with Windows. Their names are translated, so where they are has to tell.
fn of_windows(path: &str) -> bool {
    let low = path.to_lowercase().replace('/', "\\");
    if ["{1ac14e77-02e7-4e5d-b744-2eb1ae5198b7}\\", "{d65231b0-b2f1-4857-a4ce-a8e7c6ea7d27}\\"].iter().any(|system32| low.starts_with(system32)) { return true; }
    if low.contains("\\program files\\windowsapps\\microsoft") { return true; }
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase() + "\\";
    low.strip_prefix(&root).or_else(|| low.strip_prefix("{f38bf404-1d43-42f2-9305-67de0b28fc23}\\"))
        .is_some_and(|rest| !rest.contains('\\') || ["system32\\", "syswow64\\", "systemapps\\", "immersivecontrolpanel\\"].iter().any(|d| rest.starts_with(d)))
}

/// The name in the version details of a program: "Visual Studio Code".
fn described(path: &str) -> Option<String> {
    use windows::{core::HSTRING, Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW}};
    if std::fs::metadata(path).map_or(true, |m| in_cloud(&m)) { return None; }
    let path = HSTRING::from(path);
    let size = unsafe { GetFileVersionInfoSizeW(&path, None) };
    if size == 0 { return None; }
    let mut block = vec![0u8; size as usize];
    unsafe { GetFileVersionInfoW(&path, None, size, block.as_mut_ptr().cast()) }.ok()?;
    // `unit`: how many bytes Windows counts as one.
    let value = |query: &str, unit: usize| -> Option<Vec<u16>> {
        let (mut at, mut len) = (std::ptr::null_mut(), 0u32);
        if !unsafe { VerQueryValueW(block.as_ptr().cast(), &HSTRING::from(query), &mut at, &mut len) }.as_bool() || at.is_null() { return None; }
        let from = (at as usize).checked_sub(block.as_ptr() as usize)?;
        Some(block.get(from..from.checked_add(len as usize * unit)?)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect())
    };
    let tongue = value("\\VarFileInfo\\Translation", 1)?;
    let text = value(&format!("\\StringFileInfo\\{:04x}{:04x}\\FileDescription", tongue.first()?, tongue.get(1)?), 2)?;
    let text = String::from_utf16_lossy(text.split(|c| *c == 0).next()?).trim().to_string();
    Some(text).filter(|t| !t.is_empty())
}

fn words(name: &str) -> Vec<String> { name.split(|c: char| c.is_whitespace() || "()-_".contains(c)).map(plain).filter(|w| !w.is_empty()).collect() }
fn harmless(word: &str) -> bool { HARMLESS.contains(&word) || word.bytes().all(|b| b.is_ascii_digit()) }

/// Whether an app that calls itself `name` is the one that a program file with the common name `exe` stands for.
fn agrees(exe: &str, name: &str) -> bool {
    let mut w = words(name);
    if w.len() > 1 && w[0] != "google" && MAKERS.contains(&w[0].as_str()) { w.remove(0); }
    while w.len() > 1 && w.last().is_some_and(|w| harmless(w)) { w.pop(); }
    let n = w.concat();
    !VAGUE.contains(&n.as_str()) && (n == exe || KNOWN.iter().any(|r| r.0.contains(&exe) && r.0.contains(&n.as_str())))
}

impl Who {
    fn new(target: &str, link: Option<&Link>, name: Option<String>) -> Who {
        let mut who = Who { name, ..Who::default() };
        let Some(id) = app_id(target) else {
            // A shortcut with arguments starts something that is not the program itself.
            let program = match link { Some(l) => l.target.as_deref().filter(|_| !l.arguments), None => Some(target) };
            who.exe = program.and_then(exe_of);
            who.system = program.is_some_and(of_windows);
            let stem = Path::new(target).file_stem().map(|s| s.to_string_lossy().into_owned());
            // Somebody wrote the name of a shortcut for people to read.
            if exe_of(target).is_some() { who.stem = stem; } else { who.name = who.name.or(stem); }
            return who;
        };
        if id.contains('\\') || id.contains("://") {
            who.exe = exe_of(id);
            who.system = of_windows(id);
            return who;
        }
        // A web app of a browser: only its name tells what it is.
        if id.contains("_crx_") { return who; }
        let low = id.to_lowercase();
        let ours = ["microsoft", "windows.", "msteams"].iter().any(|m| low.starts_with(m));
        let (package, inner) = id.split_once('!').map_or((id, None), |(p, i)| (p, Some(i)));
        for part in [Some(package.rsplit_once('_').map_or(package, |p| p.0)), inner].into_iter().flatten() {
            let mut pieces: Vec<&str> = part.split('.').filter(|p| !p.is_empty()).collect();
            while pieces.len() > 1 && pieces.last().is_some_and(|p| p.eq_ignore_ascii_case("exe") || p.bytes().all(|b| b.is_ascii_digit())) { pieces.pop(); }
            for id in [plain(part), pieces.last().map(|p| plain(p)).unwrap_or_default()] {
                let says = !id.is_empty() && id != "app" && (ours || !COMMON.contains(&id.as_str()));
                if says && !who.ids.contains(&id) { who.ids.push(id); }
            }
        }
        who
    }
}

impl Art {
    /// The picture of an app: by its program file or id, by our own table, by its name. Rather none than a wrong one.
    fn of_app(&self, who: &Who, style: IconStyle) -> Option<Hit> {
        let known = |k: &str| -> Vec<String> { KNOWN.iter().filter(|r| r.0.contains(&k)).flat_map(|r| r.1.iter().map(|n| plain(n))).collect() };
        let free = |k: &str| !NOT_APPS.contains(&k) && !k.starts_with("folder");
        let name = who.name.as_deref().or(who.stem.as_deref()).unwrap_or("");
        let common = |k: &str| COMMON.contains(&k);
        // Any maker can call a program Notes.exe: then the app itself must say that it is Notes.
        let exe = who.exe.iter().filter(|e| !common(e) || who.system || who.name.as_deref().is_some_and(|n| agrees(e, n)));
        let keys: Vec<&str> = exe.chain(&who.ids).map(String::as_str).collect();
        for k in keys.iter().filter(|k| free(k) && self.has(k)) {
            let names: Vec<String> = std::iter::once(k.to_string()).chain(known(k)).collect();
            if let Some(h) = self.pick(&names, style) { return Some(h); }
        }
        let full = plain(name);
        for k in keys.iter().copied().chain([full.as_str()].into_iter().filter(|f| !common(f))) {
            if let Some(h) = self.pick(&known(k), style) { return Some(h); }
        }
        let words = words(name);
        let maker = words.first().map(String::as_str).filter(|w| words.len() > 1 && MAKERS.contains(w));
        for from in 0..=usize::from(maker.is_some()) {
            let words = &words[from..];
            for to in (1..=words.len()).rev() {
                let n = words[..to].concat();
                if VAGUE.contains(&n.as_str()) || who.name.is_none() && common(&n) { continue; }
                // "Microsoft News" is News, but "Google Photos" is not Photos.
                let whole = to == words.len() && !(from == 1 && maker == Some("google") && common(&n));
                let rest = words[to..].iter().all(|w| harmless(w));
                if !free(&n) || !(whole || rest && !common(&n)) { continue; }
                if let Some(h) = self.pick(&[n], style) { return Some(h); }
            }
        }
        None
    }

    fn of_folder(&self, name: &str, style: IconStyle) -> Option<Hit> {
        let own: &[&str] = match plain(name).as_str() {
            "downloads" => &["folder download", "folder downloads"],
            "documents" => &["folder documents", "folder document"],
            "pictures" | "photos" => &["folder pictures", "folder picture"],
            "music" => &["folder music"],
            "videos" | "movies" => &["folder video", "folder videos", "folder movies", "folder vidio"],
            "desktop" => &["folder desktop"],
            "programfiles" | "programfilesx86" | "applications" | "apps" => &["folder app", "folder apps", "folder applications"],
            "games" => &["folder game", "folder games"],
            "books" => &["folder book", "folder books"],
            "tools" | "utilities" => &["folder tool", "folder tools", "folder utilities"],
            "onedrive" | "iclouddrive" | "googledrive" | "dropbox" => &["folder cloud"],
            "users" => &["folder user", "folder users"],
            _ => &[],
        };
        self.pick(&own.iter().chain(&["folder"]).map(|n| plain(n)).collect::<Vec<_>>(), style)
    }

    fn by_name(&self, name: &str, style: IconStyle) -> Option<Hit> {
        let n = plain(name);
        let same: &[&str] = match n.as_str() {
            "finder" => &["explorer"],
            "launchpad" | "apps" => &["launchpad", "apps", "startmenu", "pad"],
            "systemsettings" | "settings" => &["systemsettings", "settings"],
            "trash" => &["trashempty"],
            "appstore" => &["winstoreapp"],
            _ => &[],
        };
        if n == "logo" { return self.logo.clone().map(|path| Hit { path, name: n, own: true }); }
        self.pick(&std::iter::once(n.clone()).chain(same.iter().map(|s| s.to_string())).collect::<Vec<_>>(), style)
    }
}

// ---------- targets ----------
fn app_id(target: &str) -> Option<&str> {
    const APPS: &str = "shell:AppsFolder\\";
    target.get(..APPS.len()).filter(|s| s.eq_ignore_ascii_case(APPS)).map(|_| &target[APPS.len()..])
}

/// Where a shortcut leads.
#[derive(Debug, Default, PartialEq)]
struct Link { target: Option<String>, arguments: bool }

/// Reads the shortcut itself. Windows is not asked: it might go looking for a target that has moved.
fn link(b: &[u8]) -> Option<Link> {
    let long = |i: usize| Some(u32::from_le_bytes(b.get(i..i.checked_add(4)?)?.try_into().ok()?) as usize);
    if long(0)? != 0x4C { return None; }
    let flags = long(0x14)?;
    let mut at = 0x4C;
    if flags & 1 != 0 { at += 2 + u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?) as usize; }
    let target = || -> Option<String> {
        // Without the first bit it is on a network drive.
        if flags & 2 == 0 || long(at + 8)? & 1 == 0 { return None; }
        let wide = |from: usize| -> Option<String> {
            let units: Vec<u16> = b.get(from..)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
            Some(String::from_utf16_lossy(&units))
        };
        let unicode = if long(at + 4)? >= 0x24 { long(at + 0x1C).filter(|o| *o > 0).and_then(|o| wide(at + o)) } else { None };
        let text = || Some(String::from_utf8_lossy(b.get(at + long(at + 16)?..)?.split(|c| *c == 0).next()?).into_owned());
        unicode.or_else(text).filter(|t| !t.is_empty())
    };
    Some(Link { target: target(), arguments: flags & 0x20 != 0 })
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    App,
    Folder,
    Bin,
    /// A document, a drive, a folder with an icon of its own: files.rs draws them.
    Other,
}
struct Thing { kind: Kind, link: Option<Link>, time: u64 }

const PROGRAMS: &[&str] = &["exe", "lnk", "url", "msc", "cpl", "com", "scr", "bat", "cmd", "ps1", "appref-ms", "website"];
const RECYCLE_BIN: &str = "::{645ff040-5081-101b-9f08-00aa002f954e}";

fn time_of(m: &std::fs::Metadata) -> u64 { m.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_millis() as u64) }

fn runs(p: &Path) -> bool { p.extension().is_some_and(|e| PROGRAMS.contains(&e.to_string_lossy().to_lowercase().as_str())) }

fn look_at(target: &str) -> Thing {
    let of = |kind| Thing { kind, link: None, time: 0 };
    let (id, low) = (app_id(target), target.to_lowercase());
    if low.ends_with(RECYCLE_BIN) || low == "shell:recyclebinfolder" { return of(Kind::Bin); }
    let path = match id {
        Some(id) if id.get(1..3) == Some(":\\") => id,
        Some(_) => return of(Kind::App),
        None if low.starts_with("shell:") || low.starts_with("::") => return of(Kind::Other),
        None => target,
    };
    let path = Path::new(path);
    let file = if id.is_some() || runs(path) { Kind::App } else { Kind::Other };
    let Ok(m) = std::fs::metadata(path) else { return of(file) };
    let time = time_of(&m);
    // The date of a folder changes with every file in it, but not its icon.
    if m.is_dir() { return Thing { kind: folder_kind(path, &m), link: None, time: 0 }; }
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) { return Thing { kind: file, link: None, time }; }
    let link = if in_cloud(&m) || m.len() > 256 * 1024 { None } else { std::fs::read(path).ok().and_then(|b| link(&b)) };
    let kind = match link.as_ref().and_then(|l| l.target.as_deref()).map(Path::new) {
        Some(t) if t.is_dir() => Kind::Folder,
        Some(t) if t.extension().is_some() && !runs(t) => Kind::Other,
        _ => Kind::App,
    };
    Thing { kind, link, time }
}

/// A drive is no folder, and somebody who gave a folder an icon wants to see it.
fn folder_kind(path: &Path, m: &std::fs::Metadata) -> Kind {
    if path.parent().is_none() { return Kind::Other; }
    let name = plain(&path.file_name().unwrap_or_default().to_string_lossy());
    // Windows gives these an icon by itself. Others are only custom when they are read-only or system folders.
    let known = ["downloads", "documents", "pictures", "music", "videos", "desktop", "onedrive"].contains(&name.as_str());
    let ini = path.join("desktop.ini");
    if known || m.file_attributes() & 5 == 0 || !std::fs::metadata(&ini).is_ok_and(|m| !in_cloud(&m) && m.len() < 64 * 1024) { return Kind::Folder; }
    // In UTF-16 or in the code page of the PC: without the zeros the names in it read the same.
    let text: Vec<u8> = std::fs::read(&ini).unwrap_or_default().into_iter().filter(|b| *b != 0).collect();
    let text = String::from_utf8_lossy(&text).to_lowercase();
    if text.contains("iconresource") || text.contains("iconfile") { Kind::Other } else { Kind::Folder }
}

// ---------- drawing ----------
/// Colours times alpha, 0 to 1.
type Px = [f32; 4];
type Canvas = Vec<Px>;
/// Left, top, width, height.
type Area = (u32, u32, u32, u32);

fn premultiplied(mut img: RgbaImage) -> RgbaImage {
    for p in img.pixels_mut() {
        let a = p.0[3] as u32;
        for c in &mut p.0[..3] { *c = ((*c as u32 * a + 127) / 255) as u8; }
    }
    img
}
fn finished(c: &Canvas) -> RgbaImage {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    RgbaImage::from_fn(N as u32, N as u32, |x, y| {
        let p = c[y as usize * N + x as usize];
        let v = rgb(p);
        image::Rgba(if p[3] <= 0.002 { [0; 4] } else { [byte(v[0]), byte(v[1]), byte(v[2]), byte(p[3])] })
    })
}
fn over(top: Px, under: Px) -> Px { std::array::from_fn(|i| top[i] + under[i] * (1.0 - top[3])) }
fn times(p: Px, k: f32) -> Px { p.map(|v| v * k) }
fn ink(rgb: [f32; 3], a: f32) -> Px { [rgb[0] * a, rgb[1] * a, rgb[2] * a, a] }
fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] { std::array::from_fn(|i| a[i] + (b[i] - a[i]) * t) }
fn rgb(p: Px) -> [f32; 3] { if p[3] <= 0.0 { [0.0; 3] } else { [p[0] / p[3], p[1] / p[3], p[2] / p[3]] } }
fn light(c: [f32; 3]) -> f32 { 0.299 * c[0] + 0.587 * c[1] + 0.114 * c[2] }
fn least(c: [f32; 3]) -> f32 { c[0].min(c[1]).min(c[2]) }
/// How far a colour is from grey.
fn vivid(c: [f32; 3]) -> f32 { c[0].max(c[1]).max(c[2]) - least(c) }
fn step(from: f32, to: f32, v: f32) -> f32 { let t = ((v - from) / (to - from)).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) }
/// Where a pixel is between the top of the tile (0) and its bottom (1).
fn down(i: usize) -> f32 { (((i / N) as f32 - (N as f32 - TILE) / 2.0) / TILE).clamp(0.0, 1.0) }

/// The tile: how much of each pixel it covers, the shadow under it, and its edge.
struct Shape { cover: Vec<f32>, shade: Vec<f32>, rim: Vec<f32> }

/// The outline of a corner, from the lower edge to the side, as distances from the two edges. Its curve is tightest in the middle
/// and runs out slowly, so that no eye finds where the straight part begins.
fn corner() -> Vec<(f32, f32)> {
    const PARTS: [[(f32, f32); 4]; 3] = [
        [(1.528665, 0.0), (1.088493, 0.0), (0.868407, 0.0), (0.631494, 0.074911)],
        [(0.631494, 0.074911), (0.372824, 0.169060), (0.169060, 0.372824), (0.074911, 0.631494)],
        [(0.074911, 0.631494), (0.0, 0.868407), (0.0, 1.088493), (0.0, 1.528665)],
    ];
    const STEPS: usize = 24;
    let r = TILE * CORNER;
    PARTS.iter().flat_map(|q| (0..=STEPS).map(move |i| {
        let (t, u) = (i as f32 / STEPS as f32, 1.0 - i as f32 / STEPS as f32);
        let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        (0..4).fold((0.0, 0.0), |p, j| (p.0 + r * k[j] * q[j].0, p.1 + r * k[j] * q[j].1))
    })).collect()
}
/// How far a point is from the outline, below zero inside. `x`, `y`: from the two edges, inwards.
fn outside(line: &[(f32, f32)], x: f32, y: f32) -> f32 {
    let end = line[0].0;
    if x >= end || y >= end { return -x.min(y); }
    let near = line.windows(2).map(|w| {
        let ((ax, ay), (bx, by)) = (w[0], w[1]);
        let (dx, dy) = (bx - ax, by - ay);
        let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        (x - ax - t * dx).hypot(y - ay - t * dy)
    }).fold(f32::MAX, f32::min);
    // Where the outline is at this height.
    let side = line.windows(2).find(|w| w[0].1 <= y && y <= w[1].1).map_or(f32::MAX, |w| {
        let t = (y - w[0].1) / (w[1].1 - w[0].1).max(1e-9);
        w[0].0 + (w[1].0 - w[0].0) * t
    });
    if x > side { -near } else { near }
}

/// Moved down by `by` rows and blurred: three passes of a box come close to a soft one.
fn soft(from: &[f32], by: usize, r: usize) -> Vec<f32> {
    let mut out: Vec<f32> = (0..N * N).map(|i| if i >= by * N { from[i - by * N] } else { 0.0 }).collect();
    let all = (2 * r + 1) as f32;
    for _ in 0..3 {
        for stride in [1, N] {
            let old = out.clone();
            for line in 0..N {
                let start = if stride == 1 { line * N } else { line };
                let at = |p: usize| old[start + p * stride];
                let mut sum: f32 = at(0) * r as f32 + (0..=r).map(at).sum::<f32>();
                for p in 0..N {
                    out[start + p * stride] = (sum / all).max(0.0);
                    sum += at((p + r + 1).min(N - 1)) - at(p.saturating_sub(r));
                }
            }
        }
    }
    out
}

fn shape() -> &'static Shape {
    static SHAPE: OnceLock<Shape> = OnceLock::new();
    SHAPE.get_or_init(|| {
        let line = corner();
        let from_edge = |v: usize| TILE / 2.0 - (v as f32 + 0.5 - N as f32 / 2.0).abs();
        let far: Vec<f32> = (0..N * N).map(|i| outside(&line, from_edge(i % N), from_edge(i / N))).collect();
        let cover: Vec<f32> = far.iter().map(|d| (0.5 - d).clamp(0.0, 1.0)).collect();
        let rim = far.iter().zip(&cover).map(|(d, c)| c * (1.0 - step(0.6, 2.4, -d))).collect();
        let shade = soft(&cover, 2, 5);
        Shape { cover, shade, rim }
    })
}
/// How strong the light on the edge is there: it falls from above and is thrown back below, the sides have little of it.
fn lit(i: usize) -> f32 { 0.3 + 0.7 * step(0.55, 1.0, (down(i) * 2.0 - 1.0).abs()) }

fn solid_box(img: &RgbaImage, alpha: u8) -> Option<Area> {
    let (mut l, mut t, mut r, mut b) = (u32::MAX, u32::MAX, 0, 0);
    for (x, y, p) in img.enumerate_pixels() {
        if p.0[3] >= alpha { l = l.min(x); r = r.max(x); t = t.min(y); b = b.max(y); }
    }
    (l != u32::MAX).then(|| (l, t, r - l + 1, b - t + 1))
}
fn any_box(img: &RgbaImage) -> Option<Area> { solid_box(img, 128).or_else(|| solid_box(img, 24)) }
fn floats(b: Area) -> (f32, f32, f32, f32) { (b.0 as f32, b.1 as f32, b.2 as f32, b.3 as f32) }
fn square(b: Area) -> bool { b.2.abs_diff(b.3) as f32 <= 0.045 * b.2.max(b.3) as f32 }

/// A square or a rounded square, not a circle and not a shape with holes at its edge.
fn is_tile(img: &RgbaImage, b: Area) -> bool {
    if b.2.abs_diff(b.3) as f32 > 0.07 * b.2.max(b.3) as f32 || b.2 < 12 { return false; }
    let solid = |x: u32, y: u32| img.get_pixel(b.0 + x.min(b.2 - 1), b.1 + y.min(b.3 - 1)).0[3] >= 128;
    let all = (0..b.3).flat_map(|y| (0..b.2).map(move |x| (x, y))).filter(|(x, y)| solid(*x, *y)).count() as f32 / (b.2 * b.3) as f32;
    // Points along the middle of each side: a circle leaves the first and the last of them empty.
    let (near, end) = (b.2 * 3 / 100, b.2 - 1 - b.2 * 3 / 100);
    let side = |i: u32| { let t = b.2 * (22 + i * 7) / 100; [(t, near), (t, end), (near, t), (end, t)] };
    let edge = (0..9).flat_map(side).filter(|(x, y)| solid(*x, *y)).count();
    all >= 0.88 && edge >= 32
}

/// The tile inside an icon where a little of the drawing reaches over the edge, a hammer for example.
fn plate(img: &RgbaImage, b: Area) -> Option<Area> {
    let solid = |x: u32, y: u32| img.get_pixel(x, y).0[3] >= 128;
    let mut cols = (b.0..b.0 + b.2).filter(|x| (b.1..b.1 + b.3).filter(|y| solid(*x, *y)).count() as u32 * 100 >= b.3 * 55);
    let mut rows = (b.1..b.1 + b.3).filter(|y| (b.0..b.0 + b.2).filter(|x| solid(*x, *y)).count() as u32 * 100 >= b.2 * 55);
    let (l, t) = (cols.next()?, rows.next()?);
    let p = (l, t, cols.next_back()? - l + 1, rows.next_back()? - t + 1);
    // Over one side only it is a shield or a sign, and that is its shape.
    if (b.2 - p.2) * 100 < b.2 * 2 || (b.3 - p.3) * 100 < b.3 * 2 { return None; }
    let count = |a: Area| (a.1..a.1 + a.3).flat_map(|y| (a.0..a.0 + a.2).map(move |x| (x, y))).filter(|(x, y)| solid(*x, *y)).count();
    (p.2.max(p.3) * 100 >= b.2.max(b.3) * 72 && count(p) * 100 >= count(b) * 92 && is_tile(img, p)).then_some(p)
}

/// Part `b` of a picture, `w` by `h` around the middle of the canvas. What is around that part comes with it.
fn placed(img: &RgbaImage, b: (f32, f32, f32, f32), w: f32, h: f32) -> Canvas {
    let mut out = vec![[0.0; 4]; N * N];
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let (kx, ky) = (b.2 / w, b.3 / h);
    // Where the canvas begins in the picture, and which part of the canvas the picture covers.
    let (left, top) = (b.0 - (N as f32 - w) / 2.0 * kx, b.1 - (N as f32 - h) / 2.0 * ky);
    let (x0, y0) = ((-left / kx).max(0.0).round(), (-top / ky).max(0.0).round());
    let (x1, y1) = (((iw - left) / kx).min(N as f32).round(), ((ih - top) / ky).min(N as f32).round());
    if x1 <= x0 || y1 <= y0 { return out; }
    let (cx, cy) = ((left + x0 * kx).clamp(0.0, iw - 1.0).round(), (top + y0 * ky).clamp(0.0, ih - 1.0).round());
    let (cw, ch) = (((x1 - x0) * kx).round().clamp(1.0, iw - cx), ((y1 - y0) * ky).round().clamp(1.0, ih - cy));
    let part = premultiplied(imageops::crop_imm(img, cx as u32, cy as u32, cw as u32, ch as u32).to_image());
    let filter = if kx > 1.0 { FilterType::Lanczos3 } else { FilterType::CatmullRom };
    for (x, y, p) in imageops::resize(&part, (x1 - x0) as u32, (y1 - y0) as u32, filter).enumerate_pixels() {
        let (x, y) = (x as usize + x0 as usize, y as usize + y0 as usize);
        let a = p.0[3] as f32 / 255.0;
        if x < N && y < N { out[y * N + x] = std::array::from_fn(|i| (p.0[i] as f32 / 255.0).min(a)); }
    }
    out
}

/// See-through places of a tile get the colour that is next to them on the way to the middle.
fn fill_edges(c: &mut Canvas) {
    let from = c.clone();
    let mid = N as f32 / 2.0;
    for (i, p) in c.iter_mut().enumerate() {
        if p[3] >= 0.98 || shape().cover[i] <= 0.0 { continue; }
        let (x, y) = ((i % N) as f32 + 0.5 - mid, (i / N) as f32 + 0.5 - mid);
        let len = x.hypot(y).max(1.0);
        let on_the_way = |s: usize| { let k = 1.0 - s as f32 / len; from[(mid + y * k) as usize * N + (mid + x * k) as usize] };
        if let Some(q) = (1..len as usize).map(on_the_way).find(|q| q[3] >= 0.98) { *p = over(*p, q); }
    }
}

/// Cut to the tile, with its shadow. Under glass there is none: it would show through.
fn cut(face: &Canvas, glass: bool) -> Canvas {
    let s = shape();
    face.iter().enumerate().map(|(i, p)| {
        let p = times(*p, s.cover[i]);
        let (hidden, dark) = if glass { (s.cover[i], 0.16) } else { (p[3], 0.27) };
        over(p, [0.0, 0.0, 0.0, s.shade[i] * dark * (1.0 - hidden)])
    }).collect()
}
/// A thin light line at the edge, as all tiles have it.
fn edged(face: &Canvas) -> Canvas { face.iter().enumerate().map(|(i, p)| over(ink([1.0; 3], 0.22 * shape().rim[i] * lit(i)), *p)).collect() }

fn hex(accent: &str) -> [f32; 3] {
    let v = accent.strip_prefix('#').and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0x3478f6);
    [16, 8, 0].map(|s| (v >> s & 255) as f32 / 255.0)
}

/// The share of an icon that is nearly white or nearly black, whether it has no colours, and how light it is.
struct Tone { white: f32, black: f32, grey: bool, middle: f32 }
fn tone(c: &Canvas) -> Tone {
    let all: Vec<[f32; 3]> = c.iter().filter(|p| p[3] > 0.5).map(|p| rgb(*p)).collect();
    let n = all.len().max(1) as f32;
    let share = |f: fn(&[f32; 3]) -> bool| all.iter().filter(|c| f(c)).count() as f32 / n;
    Tone {
        white: share(|c| light(*c) > 0.86 && vivid(*c) < 0.12),
        black: share(|c| light(*c) < 0.24 && vivid(*c) < 0.2),
        grey: share(|c| vivid(*c) > 0.16) < 0.08,
        middle: all.iter().map(|c| light(*c)).sum::<f32>() / n,
    }
}
/// Dark becomes light and the other way round; the colour stays.
fn turned(c: &Canvas) -> Canvas {
    c.iter().map(|p| { let v = rgb(*p); let l = light(v); ink(v.map(|x| (x + 1.0 - 2.0 * l).clamp(0.0, 1.0)), p[3]) }).collect()
}

/// The darkest, the middle and the lightest of what is drawn.
fn spread(c: &Canvas, on: &[f32]) -> (f32, f32, f32) {
    let mut all: Vec<f32> = c.iter().zip(on).filter(|(p, o)| p[3] > 0.5 && **o > 0.5).map(|(p, _)| light(rgb(*p))).collect();
    if all.is_empty() { return (0.0, 0.5, 1.0); }
    all.sort_by(f32::total_cmp);
    (all[all.len() / 50], all.iter().sum::<f32>() / all.len() as f32, all[all.len() - 1 - all.len() / 50])
}
fn alphas(c: &Canvas) -> Vec<f32> { c.iter().map(|p| p[3]).collect() }

/// The drawing on a tile without its ground, in light greys. `from`: how far a colour must be from the ground to belong to it. The ground is the colour at the upper and lower edge.
fn drawing(face: &Canvas, low: f32, from: f32) -> Canvas {
    let inset = ((N as f32 - TILE) / 2.0 + TILE * 0.045) as usize;
    let edge = |y: usize| -> [f32; 3] {
        let mut v: Vec<[f32; 3]> = (0..9).map(|k| rgb(face[y * N + N / 2 - 48 + k * 12])).collect();
        v.sort_by(|a, b| light(*a).total_cmp(&light(*b)));
        v[4]
    };
    let (top, bottom) = (edge(inset), edge(N - 1 - inset));
    let on: Vec<f32> = face.iter().enumerate().map(|(i, p)| {
        let (g, c) = (mix(top, bottom, down(i)), rgb(*p));
        step(from, from * 3.2, (0..3).map(|k| (g[k] - c[k]).abs()).fold(0.0, f32::max)) * p[3] * shape().cover[i]
    }).collect();
    // Nothing stands out: a picture without a ground. Its own lights and shadows are the drawing then.
    let share = on.iter().filter(|v| **v > 0.5).count() as f32 / (TILE * TILE);
    greys(face, &if share < 0.03 { alphas(face) } else { on }, low)
}
/// `low`: how light its darkest part becomes.
fn greys(c: &Canvas, on: &[f32], low: f32) -> Canvas {
    let (lo, middle, hi) = spread(c, on);
    // A dark drawing on glass would not be seen.
    let dark = (middle - lo) / (hi - lo).max(0.05) < 0.4;
    c.iter().zip(on).map(|(p, o)| {
        let t = if hi - lo < 0.05 { 1.0 } else { ((light(rgb(*p)) - lo) / (hi - lo)).clamp(0.0, 1.0) };
        ink([low + (0.98 - low) * if dark && hi - lo >= 0.05 { 1.0 - t } else { t }; 3], o * 0.94)
    }).collect()
}

fn on_glass(art: &Canvas) -> Canvas {
    let face: Canvas = art.iter().enumerate().map(|(i, p)| {
        let rim = shape().rim[i] * (0.25 + 0.40 * (down(i) * 2.0 - 1.0).abs());
        over(over(*p, ink([1.0; 3], rim)), ink([0.80, 0.81, 0.84], 0.34 - 0.10 * down(i)))
    }).collect();
    cut(&face, true)
}

/// Greys to tones of the accent: the ground deep, the drawing pale. `tile`: a clear picture on its tile.
fn tinted(c: &Canvas, accent: [f32; 3], tile: bool) -> Canvas {
    let s = shape();
    let pale = mix(accent, [1.0; 3], 0.58);
    if !tile {
        let (lo, _, hi) = spread(c, &alphas(c));
        let deep = mix(accent, [0.1; 3], 0.5);
        return c.iter().map(|p| ink(mix(deep, pale, ((light(rgb(*p)) - lo) / (hi - lo).max(0.05)).clamp(0.0, 1.0)), p[3])).collect();
    }
    let deep = mix(accent, [0.07; 3], 0.70);
    let flat: Vec<f32> = c.iter().map(|p| light(rgb(over(*p, ink([0.42; 3], 1.0))))).collect();
    let mut all: Vec<f32> = flat.iter().enumerate().filter(|(i, _)| s.cover[*i] > 0.99 && s.rim[*i] < 0.01).map(|(_, l)| *l).collect();
    all.sort_by(f32::total_cmp);
    let (lo, hi) = (all[all.len() / 10], all[all.len() - 1 - all.len() / 100]);
    let face: Canvas = flat.iter().enumerate().map(|(i, l)| {
        let t = ((l - lo) / (hi - lo).max(0.12)).clamp(0.0, 1.0);
        over(ink([1.0; 3], s.rim[i] * 0.14), ink(mix(mix(deep, [0.0; 3], 0.25 * down(i)), pale, t), 1.0))
    }).collect();
    cut(&face, false)
}

/// A white tile becomes a dark one. Only the white that reaches the edge is ground: white inside the drawing stays.
fn darkened(face: &Canvas) -> Option<Canvas> {
    let s = shape();
    let white = |i: usize| { let c = rgb(face[i]); light(c) > 0.85 && vivid(c) < 0.2 };
    let edge: Vec<usize> = (0..N * N).filter(|i| s.cover[*i] > 0.9 && s.rim[*i] > 0.02).collect();
    let mut queue: VecDeque<usize> = edge.iter().copied().filter(|i| white(*i)).collect();
    if queue.len() * 10 < edge.len() * 9 { return None; }
    let free = queue.len() * 200 >= edge.len() * 199;
    let mut near = vec![0u8; N * N];
    for i in &queue { near[*i] = 3; }
    while let Some(i) = queue.pop_front() {
        for j in [i - 1, i + 1, i - N, i + N] {
            if near[j] == 0 && s.cover[j] > 0.0 && white(j) { near[j] = 3; queue.push_back(j); }
        }
    }
    // The soft edge of the drawing is part drawing and part white.
    for level in [2u8, 1] {
        let old = near.clone();
        for i in N..N * (N - 1) { if old[i] == 0 && [i - 1, i + 1, i - N, i + N].iter().any(|j| old[*j] == level + 1) { near[i] = level; } }
    }
    let art: Canvas = face.iter().enumerate().map(|(i, p)| {
        if s.cover[i] <= 0.0 || near[i] == 3 { return [0.0; 4]; }
        let c = rgb(*p);
        if near[i] == 0 { return ink(c, 1.0); }
        let a = (1.0 - least(c)).clamp(0.02, 1.0);
        ink(c.map(|v| ((v - 1.0 + a) / a).clamp(0.0, 1.0)), a)
    }).collect();
    let t = tone(&art);
    let sign = t.black > 0.6 && t.grey;
    // A sign stands free. Black and white that runs into the edge is a photo or a drawing, and nobody wants its negative.
    if sign && t.white > 0.08 && !free { return None; }
    Some(on_tile(&if sign { turned(&art) } else { art }, Ground::Black))
}

#[derive(Clone, Copy, PartialEq)]
enum Ground { White, Grey, Black }

/// White, grey or nearly black, with light on its edge. What stands on it throws a faint shadow.
fn on_tile(art: &Canvas, ground: Ground) -> Canvas {
    let (top, bottom, shadow, light) = match ground {
        Ground::White => ([1.0; 3], [0.973, 0.973, 0.977], 0.13, 0.0),
        Ground::Grey => ([0.80, 0.81, 0.83], [0.66, 0.67, 0.70], 0.26, 0.30),
        Ground::Black => ([0.152, 0.152, 0.158], [0.092, 0.092, 0.098], 0.30, 0.24),
    };
    let under = soft(&alphas(art), 3, 3);
    let face: Canvas = art.iter().enumerate().map(|(i, p)| {
        let ground = over([0.0, 0.0, 0.0, under[i] * shadow], ink(mix(top, bottom, down(i)), 1.0));
        let edge = if light > 0.0 { ink([1.0; 3], light * shape().rim[i] * lit(i)) } else { [0.0, 0.0, 0.0, 0.035 * shape().rim[i]] };
        over(over(*p, edge), ground)
    }).collect();
    cut(&face, false)
}

/// How large an icon stands on a tile. A round one has room at the corners, a full square has none.
fn share(img: &RgbaImage, b: Area) -> f32 {
    let solid = (b.1..b.1 + b.3).flat_map(|y| (b.0..b.0 + b.2).map(move |x| (x, y))).filter(|(x, y)| img.get_pixel(*x, *y).0[3] >= 128).count() as f32;
    let (all, even) = (solid / (b.2 * b.3).max(1) as f32, b.2.abs_diff(b.3) as f32 <= 0.12 * b.2.max(b.3) as f32);
    if even && all > 0.86 { FULL } else if even && all > 0.70 { ROUND } else { ON_TILE }
}

/// Whether a sign stands in a white ring, as that of WhatsApp does.
fn has_ring(img: &RgbaImage) -> bool {
    let Some((x, y, w, h)) = any_box(img) else { return false };
    let white = |from: u32, to: u32| (from..to).any(|k| img.get_pixel(x + w * k / 100, y + h / 2).0.iter().all(|v| *v > 200));
    white(8, 30) && white(70, 92)
}

/// A tile of one flat colour gets the light from above that a Mac gives such icons. What stands on it stays as it is.
fn lit_from_above(face: &mut Canvas) {
    let at = |x: f32, y: f32| { let to = |v: f32| ((N as f32 - TILE) / 2.0 + v * TILE) as usize; rgb(face[to(y) * N + to(x)]) };
    let ground = at(0.5, 0.05);
    let far = |c: [f32; 3]| (0..3).map(|i| (c[i] - ground[i]).abs()).fold(0.0, f32::max);
    let flat = [(0.05, 0.5), (0.95, 0.5), (0.5, 0.95), (0.15, 0.15), (0.85, 0.15), (0.85, 0.85)].iter().all(|(x, y)| far(at(*x, *y)) < 0.025);
    if !flat || vivid(ground) < 0.3 { return; }
    let (top, foot) = (mix(ground.map(|v| (v * 1.08).min(1.0)), [1.0; 3], 0.12), ground.map(|v| v * 0.86));
    for (i, p) in face.iter_mut().enumerate() {
        let (c, y) = (rgb(*p), down(i));
        let new = if y < 0.5 { mix(top, ground, y * 2.0) } else { mix(ground, foot, y * 2.0 - 1.0) };
        let share = (1.0 - far(c) / 0.6).max(0.0);
        *p = ink(std::array::from_fn(|n| (c[n] + (new[n] - ground[n]) * share).clamp(0.0, 1.0)), p[3]);
    }
}

/// The tile we make from an icon. None: there is nothing on it.
fn own_tile(img: &RgbaImage, style: IconStyle, accent: [f32; 3]) -> Option<Canvas> {
    let mut b = any_box(img)?;
    if !square(b) && b == (0, 0, img.width(), img.height()) && img.pixels().all(|p| p.0[3] > 250) {
        let side = b.2.min(b.3); // a photo: its middle
        b = ((b.2 - side) / 2, (b.3 - side) / 2, side, side);
    }
    let whole = if is_tile(img, b) { Some(b) } else { plate(img, b) };
    if let Some((x, y, w, h)) = whole.map(floats) {
        // A little larger than the tile, so that an old soft edge falls outside.
        let mut face = placed(img, (x + w * 0.012, y + h * 0.012, w * 0.976, h * 0.976), TILE, TILE);
        fill_edges(&mut face);
        if style == IconStyle::Default { lit_from_above(&mut face); }
        return Some(match style {
            IconStyle::Default => cut(&edged(&face), false),
            IconStyle::Dark => darkened(&face).unwrap_or_else(|| cut(&edged(&face), false)),
            IconStyle::Clear => on_glass(&drawing(&face, ON_CLEAR, 0.10)),
            IconStyle::Tinted => tinted(&on_glass(&drawing(&face, ON_TINT, 0.10)), accent, true),
        });
    }
    let (w, h) = (b.2 as f32, b.3 as f32);
    let k = TILE * share(img, b) / w.max(h);
    let part = imageops::crop_imm(img, b.0, b.1, b.2, b.3).to_image();
    let art = placed(&part, (0.0, 0.0, w, h), (w * k).round().max(1.0), (h * k).round().max(1.0));
    let t = tone(&art);
    // A black window is not a sign: it stays black.
    let window = art.iter().filter(|p| p[3] > 0.5).count() as f32 > 0.9 * (w * k) * (h * k);
    Some(match style {
        // White on white would not be seen: a sheet of paper lies on grey, a sign stands on black.
        IconStyle::Default => on_tile(&art, if t.white <= 0.7 { Ground::White } else if window { Ground::Grey } else { Ground::Black }),
        IconStyle::Dark => on_tile(&if t.black > 0.55 && t.grey && t.middle < 0.4 && !window { turned(&art) } else { art }, Ground::Black),
        IconStyle::Clear => on_glass(&greys(&art, &alphas(&art), ON_CLEAR)),
        IconStyle::Tinted => tinted(&on_glass(&greys(&art, &alphas(&art), ON_TINT)), accent, true),
    })
}

/// A tile with nothing on it, made for a clock or a calendar that writes on it.
fn is_blank(img: &RgbaImage) -> bool {
    let (w, h) = img.dimensions();
    (h * 3 / 10..h * 7 / 10).step_by(3).all(|y| {
        let first = img.get_pixel(w * 3 / 10, y).0;
        (w * 3 / 10..w * 7 / 10).step_by(3).all(|x| img.get_pixel(x, y).0.iter().zip(&first).all(|(a, b)| a.abs_diff(*b) < 8))
    })
}

/// A picture of the pack, with its tile as large as ours.
fn from_art(art: &Art, hit: &Hit, img: &RgbaImage, style: IconStyle, accent: [f32; 3]) -> Option<Canvas> {
    let b = any_box(img)?;
    let (iw, ih) = (img.width() as f32, img.height() as f32);
    let whole = || { let k = TILE / art.ratio(&hit.path) / iw; placed(img, (0.0, 0.0, iw, ih), iw * k, ih * k) };
    if hit.name == "logo" {
        let k = N as f32 / b.2.max(b.3) as f32;
        return Some(placed(&imageops::crop_imm(img, b.0, b.1, b.2, b.3).to_image(), (0.0, 0.0, b.2 as f32, b.3 as f32), b.2 as f32 * k, b.3 as f32 * k));
    }
    if hit.name.starts_with("trash") || hit.name.starts_with("folder") {
        // The bin is as wide in every style and stands on the same line, empty or full.
        let c = if hit.name.starts_with("trash") {
            let (x, y, w, h) = floats(b);
            placed(img, (x, y + h - w * 1.1, w, w * 1.1), TILE * 0.88, TILE * 0.88 * 1.1)
        } else { whole() };
        return Some(match style {
            IconStyle::Clear if !hit.own => greys(&c, &alphas(&c), ON_CLEAR),
            IconStyle::Tinted => tinted(&c, accent, false),
            _ => c,
        });
    }
    let grey = matches!(style, IconStyle::Clear | IconStyle::Tinted);
    if !(grey && hit.own) && !is_tile(img, b) { return own_tile(img, style, accent); }
    let mut c = if square(b) { placed(img, floats(b), TILE, TILE) } else { whole() };
    if hit.own {
        return Some(match style {
            IconStyle::Tinted => tinted(&cut(&c, true), accent, true),
            // Clear in the pack, but on a solid grey: next to glass it would stand out.
            IconStyle::Clear if c[N * N / 2 + N / 2][3] > 0.97 && c[N * 40 + N / 2][3] > 0.97 => on_glass(&drawing(&c, ON_CLEAR, 0.035)),
            _ => cut(&c, grey),
        });
    }
    fill_edges(&mut c);
    Some(match style {
        IconStyle::Default => cut(&c, false),
        IconStyle::Dark => darkened(&c).unwrap_or_else(|| cut(&c, false)),
        IconStyle::Clear => on_glass(&drawing(&c, ON_CLEAR, 0.10)),
        IconStyle::Tinted => tinted(&on_glass(&drawing(&c, ON_TINT, 0.10)), accent, true),
    })
}

/// A picture file, whatever it says it is. Large ones are refused: a small file can unpack to gigabytes.
fn read(path: &Path) -> Option<RgbaImage> { read_up_to(path, 8192) }
fn read_art(path: &Path) -> Option<RgbaImage> { read_up_to(path, LARGEST_ART) }
fn read_up_to(path: &Path, side: u32) -> Option<RgbaImage> {
    let mut r = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(side);
    limits.max_image_height = Some(side);
    limits.max_alloc = Some(300 << 20);
    r.limits(limits);
    Some(r.decode().ok()?.into_rgba8()).filter(|i| i.width() > 0 && i.height() > 0)
}
/// A picture the user chose. What we cannot read ourselves Windows may.
fn read_chosen(path: &Path) -> Option<RgbaImage> {
    let img = read(path).or_else(|| {
        let icon = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico"));
        Some(image::load_from_memory(&vt_files::picture_png(&path.to_string_lossy(), N as u32, !icon)?).ok()?.into_rgba8())
    })?;
    let most = img.width().max(img.height());
    let to = |v: u32| (v as u64 * 1024 / most as u64).max(1) as u32;
    Some(if most <= 1024 { img } else { imageops::thumbnail(&img, to(img.width()), to(img.height())) })
}
/// The solid part of a picture, as large as it goes.
fn fitted(img: &RgbaImage) -> Option<RgbaImage> {
    let b = solid_box(img, 8)?;
    let k = N as f32 / b.2.max(b.3) as f32;
    Some(finished(&placed(img, floats(b), b.2 as f32 * k, b.3 as f32 * k)))
}

fn png(img: &RgbaImage) -> Option<Vec<u8>> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}
fn sized(img: &RgbaImage, size: u32) -> Option<Vec<u8>> {
    let (w, h) = img.dimensions();
    if size >= w.max(h) { return png(img); }
    let to = |v: u32| (v * size / w.max(h)).max(1);
    let whole = premultiplied(img.clone());
    let mut small = imageops::resize(&whole, to(w), to(h), FilterType::Lanczos3);
    // The sharp filter swings over at an edge: a light line around every tile, where its shadow should begin. So no pixel leaves the
    // range of those it stands for.
    let (sw, sh) = small.dimensions();
    let span = |v: u32, new: u32, old: u32| {
        let (k, more) = (old as f32 / new as f32, if old < new { 1.0 } else { 0.0 });
        ((v as f32 * k - more).max(0.0) as u32)..(((v + 1) as f32 * k + more).ceil() as u32).min(old)
    };
    for (x, y, p) in small.enumerate_pixels_mut() {
        let (mut low, mut high) = ([255u8; 4], [0u8; 4]);
        for v in span(y, sh, h) {
            for u in span(x, sw, w) {
                for (k, c) in whole.get_pixel(u, v).0.into_iter().enumerate() { (low[k], high[k]) = (low[k].min(c), high[k].max(c)); }
            }
        }
        for k in 0..4 { p.0[k] = p.0[k].clamp(low[k], high[k]); }
    }
    for p in small.pixels_mut() {
        let a = p.0[3] as u32;
        for c in &mut p.0[..3] { *c = ((*c as u32).min(a) * 255).checked_div(a).unwrap_or(0) as u8; }
    }
    png(&small)
}

// ---------- keeping ----------
const KEEP_BYTES: usize = 16 << 20;
const REST_BYTES: usize = 1 << 20;
const KEEP_FILES: usize = 1200;
/// An app from the store tells no file time, so every icon is made anew after a while.
const KEEP_DAYS: u32 = 14;

/// Icons that were asked for, by key and size, oldest first.
#[derive(Default)]
struct Kept { list: VecDeque<(u64, u32, Bytes)>, bytes: usize }
impl Kept {
    fn get(&mut self, key: u64, size: u32) -> Option<Bytes> {
        let e = self.list.remove(self.list.iter().rposition(|e| (e.0, e.1) == (key, size))?)?;
        self.list.push_back(e.clone());
        Some(e.2)
    }
    fn put(&mut self, key: u64, size: u32, data: Bytes) {
        self.list.retain(|e| (e.0, e.1) != (key, size));
        self.list.push_back((key, size, data));
        self.bytes = self.list.iter().map(|e| e.2.len()).sum();
        self.shrink(KEEP_BYTES);
    }
    fn shrink(&mut self, to: usize) {
        while self.bytes > to {
            let Some(e) = self.list.pop_front() else { break };
            self.bytes -= e.2.len();
        }
    }
}

/// At rest nobody asks for them, and each lies in a file as well.
pub fn rest(app: &AppHandle) {
    let mut kept = lock(&store(app).kept);
    kept.shrink(REST_BYTES);
    kept.list.shrink_to_fit();
}

/// So many new files, or a day, until the folder is looked through again.
const NEW_FILES: u32 = 200;
const DAY: Duration = Duration::from_secs(86_400);

struct Store {
    dir: PathBuf,
    kept: Mutex<Kept>,
    new: AtomicU32,
    tidied: Mutex<Instant>,
    /// Which picture a target had last, for when Windows does not answer.
    last: Mutex<HashMap<u64, u64>>,
    types: Mutex<files::Types>,
    /// Who was given up on: programs, the apps of types of files, and all else. Each has its own list, so that programs that hang hold up no sheet.
    late: Mutex<Vec<String>>,
    late_apps: Mutex<Vec<String>>,
    late_files: Mutex<Vec<String>>,
    /// Whether a picture is only the one that Windows shows when it has none.
    bare: Mutex<HashMap<u64, bool>>,
    /// Held while a sheet, folder or drive is drawn, and how many were.
    drawing: Mutex<()>,
    drawn: AtomicU32,
}
impl Store {
    fn new(data: &Path) -> Store {
        let dir = data.join("icons");
        let _ = std::fs::create_dir_all(&dir);
        let all = dir.clone();
        crate::background::aside(move || { forget_old(&all); tidy(&all, KEEP_FILES) });
        Store { dir, kept: Mutex::default(), new: AtomicU32::new(0), tidied: Mutex::new(Instant::now()), last: Mutex::default(), types: Mutex::default(), late: Mutex::default(), late_apps: Mutex::default(), late_files: Mutex::default(), bare: Mutex::default(), drawing: Mutex::new(()), drawn: AtomicU32::new(0) }
    }
    /// From memory, from the file, or made now. `keep`: false for one that would be better a moment later.
    fn get(&self, key: u64, size: u32, keep: bool, make: impl FnOnce() -> Option<RgbaImage>) -> Option<Bytes> {
        let size = size.min(N as u32);
        if let Some(b) = lock(&self.kept).get(key, size) { return Some(b); }
        let file = self.dir.join(name_of(key));
        let fresh = std::fs::metadata(&file).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().map_or(true, |d| d < DAY * KEEP_DAYS));
        let img = match if fresh { read(&file) } else { None } {
            Some(i) => i,
            None => {
                let img = make()?;
                if keep { self.save(&file, &img); }
                img
            }
        };
        let b = Arc::new(sized(&img, size)?);
        if keep { lock(&self.kept).put(key, size, b.clone()); }
        Some(b)
    }
    /// Written aside first: another worker may be reading. An icon that could not be kept is made again next time.
    fn save(&self, file: &Path, img: &RgbaImage) {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let temp = file.with_extension(format!("{}-{}.tmp", std::process::id(), NEXT.fetch_add(1, Relaxed)));
        let Some(b) = png(img) else { return };
        if std::fs::write(&temp, b).and_then(|_| std::fs::rename(&temp, file)).is_err() { let _ = std::fs::remove_file(&temp); }
        let many = self.new.fetch_add(1, Relaxed) + 1 >= NEW_FILES;
        {
            let mut last = lock(&self.tidied);
            if !many && last.elapsed() < DAY { return; }
            *last = Instant::now();
        }
        self.new.store(0, Relaxed);
        tidy(&self.dir, KEEP_FILES);
    }
}
fn name_of(key: u64) -> String { format!("{VERSION}-{key:016x}.png") }
/// The version in a name that only we give, "5-0123456789abcdef.png" or, while it is written, "5-0123456789abcdef.812-3.tmp". Up to version 4 there was only
/// the second part. None: not our file, whatever it is.
fn version_of(name: &str) -> Option<u32> {
    let number = |s: &str| if s.bytes().all(|b| b.is_ascii_digit()) && !s.starts_with('0') { s.parse::<u32>().ok() } else { None };
    let (stem, end) = name.split_once('.')?;
    let (version, key) = match stem.split_once('-') { Some((v, k)) => (number(v)?, k), None if end == "png" => (0, stem), None => return None };
    let written = || end.strip_suffix(".tmp").and_then(|e| e.split_once('-')).is_some_and(|(a, b)| number(a).is_some() && (b == "0" || number(b).is_some()));
    (key.len() == 16 && key.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) && (end == "png" || written())).then_some(version)
}
/// Our own files in the folder, with their version.
fn ours(dir: &Path) -> impl Iterator<Item = (u32, std::fs::DirEntry)> {
    std::fs::read_dir(dir).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_file())).filter_map(|e| Some((version_of(e.file_name().to_str()?)?, e)))
}
/// What earlier versions drew is never used again. Behind a link the folder may be anybody's.
fn forget_old(dir: &Path) {
    const LINK: u32 = 0x400;
    if std::fs::symlink_metadata(dir).map_or(true, |m| m.file_attributes() & LINK != 0) { return; }
    for (_, e) in ours(dir).filter(|e| e.0 < VERSION) { let _ = std::fs::remove_file(e.path()); }
}
/// The oldest files go when there are too many.
fn tidy(dir: &Path, most: usize) {
    let mut all: Vec<_> = ours(dir).filter_map(|(_, e)| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if all.len() <= most { return; }
    all.sort();
    for e in &all[..all.len() - most * 2 / 3] { let _ = std::fs::remove_file(&e.1); }
}

/// How icons should look now.
struct Want {
    style: IconStyle,
    accent: String,
    tiles: bool,
    art: Option<Arc<Art>>,
}

/// `keep`: false for an icon that stands in for a better one. The page must ask again then.
/// `passing`: right, but only now: the bin may be full a moment later.
pub struct Answer { pub data: Bytes, pub keep: bool, pub passing: bool }
impl Answer { fn new(data: Bytes, keep: bool) -> Answer { Answer { data, keep, passing: false } } }

/// A page cannot see how its picture was sent, only the picture. So one that stands in is a row higher than wide, and that row is empty:
/// ui/finder/folders.js sees it and asks again. A real icon of that shape it knows by the answer: only one that stands in may not be kept.
pub fn marked(data: &[u8]) -> Option<Vec<u8>> {
    let img = image::load_from_memory(data).ok()?.into_rgba8();
    let side = img.width().max(img.height());
    let mut out = RgbaImage::new(side, side + 1);
    imageops::replace(&mut out, &img, ((side - img.width()) / 2) as i64, ((side - img.height()) / 2) as i64);
    png(&out)
}

impl Want {
    fn new(style: IconStyle, accent: String, tiles: bool, pack: Option<PathBuf>) -> Want {
        Want { style, accent, tiles, art: pack.and_then(|p| opened(&p)) }
    }

    fn key(&self, what: impl Hash) -> u64 {
        let mut h = DefaultHasher::new();
        let accent = if self.style == IconStyle::Tinted { self.accent.as_str() } else { "" };
        (VERSION, what, self.style as u8, accent, self.tiles).hash(&mut h);
        h.finish()
    }

    /// The picture of the pack for a target.
    fn hit(&self, target: &str, thing: &Thing, name: Option<&str>) -> Option<Hit> {
        let art = self.art.as_deref()?;
        art.once(format!("{target}|{name:?}|{}|{:?}", thing.time, self.style), || match thing.kind {
            Kind::App => {
                let program = app_id(target).unwrap_or(target);
                let own = || if program.get(1..3) == Some(":\\") && exe_of(program).is_some() { described(program) } else { None };
                art.of_app(&Who::new(target, thing.link.as_ref(), name.map(String::from).or_else(own)), self.style)
            }
            Kind::Bin => art.by_name("Trash Empty", self.style),
            Kind::Folder => art.of_folder(&Path::new(app_id(target).unwrap_or(target)).file_stem().unwrap_or_default().to_string_lossy(), self.style),
            Kind::Other => None,
        })
    }

    /// `name`: what the list of apps calls it. `listed`: there is such a list yet. `windows` gives the icon that Windows has.
    fn answer(&self, store: &Store, target: &str, size: u32, chosen: Option<&Path>, (name, listed): (Option<String>, bool), windows: impl FnOnce(u32) -> Option<Bytes>) -> Option<Answer> {
        let chosen = chosen.and_then(|p| Some((p, stamp_of(p)?)));
        let thing = look_at(target);
        if thing.kind == Kind::Other && chosen.is_none() { return windows(size).map(|data| Answer::new(data, true)); }
        let keep = listed || name.is_some() || app_id(target).is_none();
        let hit = if chosen.is_some() { None } else { self.hit(target, &thing, name.as_deref()) };
        // The picture itself is in the key: one that was replaced is drawn again, and all others stay.
        let from = hit.as_ref().map(|h| (&h.path, h.own, stamp_of(&h.path)));
        let key = self.key((target.to_lowercase(), &name, thing.kind as u8, thing.time, chosen, from));
        let data = store.get(key, size, keep, || self.make(thing.kind, chosen.map(|c| c.0), hit.as_ref(), || windows(N as u32)))?;
        if keep { lock(&store.last).insert(self.last_of(target), key); }
        Some(Answer::new(data, keep))
    }

    fn last_of(&self, target: &str) -> u64 { self.key(("last", target.to_lowercase())) }

    /// For an app whose icon does not come: the one it had before, else a tile with four plain squares.
    fn stand_in(&self, store: &Store, target: &str, size: u32) -> Option<Answer> {
        let last = lock(&store.last).get(&self.last_of(target)).copied();
        if let Some(data) = last.and_then(|key| store.get(key, size, true, || None)) { return Some(Answer::new(data, false)); }
        if app_id(target).is_none() && !runs(Path::new(target)) { return None; }
        let data = store.get(self.key("stand-in"), size, true, || {
            let mark = RgbaImage::from_fn(96, 96, |x, y| {
                let far = |v: u32| ((v % 54) as f32 - 20.5).abs() - 11.0;
                let inside = x % 54 < 42 && y % 54 < 42 && far(x).max(0.0).hypot(far(y).max(0.0)) <= 10.0;
                image::Rgba(if inside { [152, 152, 160, 255] } else { [0; 4] })
            });
            own_tile(&mark, self.style, hex(&self.accent)).map(|c| finished(&c))
        })?;
        Some(Answer::new(data, false))
    }

    fn paint(&self, hit: &Hit, blank: bool) -> Option<Canvas> {
        let img = read_art(&hit.path)?;
        // An app gets no empty tile, and no calendar with somebody else's date on it.
        let dated = hit.name == "calendar" && matches!(self.style, IconStyle::Clear | IconStyle::Tinted);
        if !blank && (dated || is_blank(&img)) { return None; }
        from_art(self.art.as_deref()?, hit, &img, self.style, hex(&self.accent))
    }

    fn make(&self, kind: Kind, chosen: Option<&Path>, hit: Option<&Hit>, windows: impl FnOnce() -> Option<Bytes>) -> Option<RgbaImage> {
        let tile = |img: &RgbaImage| own_tile(img, self.style, hex(&self.accent)).map(|c| finished(&c));
        if let Some(img) = chosen.and_then(read_chosen) { return if self.tiles { tile(&img) } else { fitted(&img) }; }
        // A bin or a folder has an even middle too, and is no empty tile.
        if let Some(c) = hit.and_then(|h| self.paint(h, kind != Kind::App)) { return Some(finished(&c)); }
        let img = image::load_from_memory(&windows()?).ok()?.into_rgba8();
        let made = if kind == Kind::App && self.tiles { tile(&img) } else { None };
        Some(made.unwrap_or(img))
    }
}

/// The pack for a setting. Opened once, and after a search again when any of its pictures changed. Nobody waits while it is read.
fn opened(path: &Path) -> Option<Arc<Art>> {
    struct Open { path: PathBuf, search: u64, art: Option<Arc<Art>> }
    static OPEN: Mutex<Option<Open>> = Mutex::new(None);
    let search = SEARCHES.load(Relaxed);
    let before = match &*lock(&OPEN) {
        Some(o) if o.path == path && o.search == search => return o.art.clone(),
        Some(o) if o.path == path => o.art.clone(),
        _ => None,
    };
    let now = Art::open(path).map(Arc::new);
    let same = matches!((&before, &now), (Some(a), Some(b)) if a.stamp == b.stamp);
    let art = if same { before } else { now };
    *lock(&OPEN) = Some(Open { path: path.to_path_buf(), search, art: art.clone() });
    art
}

fn want(app: &AppHandle, s: &Settings) -> Want {
    let st = app.state::<AppState>();
    let pack = match s.icon_pack.as_str() { "" => None, "auto" => auto(&st.dir), p => Some(PathBuf::from(p)) };
    let accent = if s.accent == "wallpaper" { let [r, g, b] = lock(&st.look).accent; format!("#{r:02x}{g:02x}{b:02x}") } else { s.accent.clone() };
    Want::new(s.icon_style, accent, s.icon_tiles, pack)
}
fn store(app: &AppHandle) -> &'static Store {
    static STORE: OnceLock<Store> = OnceLock::new();
    STORE.get_or_init(|| Store::new(&app.state::<AppState>().dir))
}

/// This PC, for the pictures of files.rs.
struct Here { app: AppHandle, settings: Settings }
impl files::Pc for Here {
    fn app(&self, target: &str) -> files::App {
        let apps = self.app.state::<AppState>().engine.apps();
        files::App { listed: !apps.is_empty(), name: apps.into_iter().find(|a| a.target.eq_ignore_ascii_case(target)).map(|a| a.name) }
    }
    fn chosen(&self, target: &str) -> Option<PathBuf> { self.settings.icon_custom.iter().find(|c| c.0.eq_ignore_ascii_case(target)).map(|c| PathBuf::from(c.1)) }
    fn windows(&self, target: &str, size: u32) -> Option<Bytes> { self.app.state::<AppState>().pictures.get(target, size, false) }
    fn bin_full(&self) -> bool { crate::peek::bin().items > 0 }
}

/// A sheet, a folder or a drive by its name: these have workers of their own in protocol.rs.
pub fn is_quick(target: &str) -> bool { files::is_quick(target) }

/// The icon of an app, file, folder or drive as the settings want it. None: there is no picture at all.
/// `folder`: the page knows that it is a folder, "1" or the name of its mark ("downloads").
pub fn styled(app: &AppHandle, target: &str, size: u32, folder: Option<&str>) -> Option<Answer> {
    let settings = lock(&app.state::<AppState>().settings).clone();
    let want = Arc::new(want(app, &settings));
    files::show(&want, store(app), &Arc::new(Here { app: app.clone(), settings }), target, size, folder)
}

/// The same from the workers for sheets: Err for what Windows has to be asked for, such as the own icon of a folder. That belongs to the programs.
pub fn quickly(app: &AppHandle, target: &str, size: u32, folder: Option<&str>) -> Result<Option<Answer>, Slow> {
    let settings = lock(&app.state::<AppState>().settings).clone();
    let want = Arc::new(want(app, &settings));
    files::quickly(&want, store(app), &Arc::new(Here { app: app.clone(), settings }), target, size, folder, true)
}
#[derive(Debug, PartialEq)]
pub struct Slow;

/// The icon as Windows has it. None also when Windows needs too long.
pub fn from_windows(app: &AppHandle, target: &str, size: u32) -> Option<Bytes> {
    let (a, t) = (app.clone(), target.to_string());
    in_time(&LATE, target, PATIENCE, move || a.state::<AppState>().pictures.get(&t, size, false)).unwrap_or(None)
}

/// False while the first search for a pack still runs: a page must not keep such an icon.
pub fn settled(app: &AppHandle) -> bool { lock(&app.state::<AppState>().settings).icon_pack != "auto" || lock(&FOUND.0).is_some() }

/// A picture of the icon pack by its Mac name: "Finder", "Trash Full", "Launch Pad", "logo". None without a pack: the page draws its own.
pub fn from_pack(app: &AppHandle, name: &str, size: u32) -> Option<Bytes> {
    let s = lock(&app.state::<AppState>().settings).clone();
    pack_picture(&want(app, &s), store(app), name, size)
}
fn pack_picture(want: &Want, store: &Store, name: &str, size: u32) -> Option<Bytes> {
    let art = want.art.as_deref()?;
    let hit = art.once(format!("pack|{name}|{:?}", want.style), || art.by_name(name, want.style))?;
    store.get(want.key(("pack", &hit.name, &hit.path, stamp_of(&hit.path))), size, true, || Some(finished(&want.paint(&hit, true)?)))
}

/// The icon packs on this PC. Looks again, so that one that was just unpacked is there.
#[tauri::command]
pub async fn icon_packs(app: AppHandle) -> Result<Vec<Pack>, String> {
    run(move || {
        let packs = search(&roots(), DEPTH);
        remember(&app.state::<AppState>().dir, packs.clone());
        Ok(packs)
    }).await
}

const LARGEST: u64 = 20 << 20;
fn check(path: &Path) -> Result<(), String> {
    let ext = path.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    if !["png", "jpg", "jpeg", "ico", "bmp", "webp"].contains(&ext.as_str()) { return Err("Choose a PNG, JPG, ICO, BMP or WebP picture.".into()); }
    let m = std::fs::metadata(path).ok().filter(|m| m.is_file() && path.is_absolute()).ok_or("That picture is not there any more.")?;
    if m.len() > LARGEST { return Err("That picture is too large. Choose one under 20 MB.".into()); }
    read_chosen(path).and_then(|i| solid_box(&i, 24)).map(|_| ()).ok_or_else(|| "That picture could not be read. Choose another one.".into())
}

/// `path`: a picture for this app, or null for its own icon again.
#[tauri::command]
pub async fn icon_set(app: AppHandle, target: String, path: Option<String>) -> Result<(), String> {
    run(move || {
        if target.trim().is_empty() { return Err("Choose an app first.".into()); }
        if let Some(p) = &path { check(Path::new(p))?; }
        settings::change(&app, |s| {
            let mut new = s.clone();
            new.icon_custom.retain(|t, _| !t.eq_ignore_ascii_case(&target));
            if let Some(p) = path { new.icon_custom.insert(target, p); }
            Ok(new)
        }).map(|_| ())
    }).await.map_err(|e| state::plain(e, "The icon could not be changed."))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use IconStyle::{Clear, Dark, Default as Normal, Tinted};

    /// A folder that is gone after the test.
    struct Temp(PathBuf);
    impl Drop for Temp { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }
    fn temp(name: &str) -> Temp {
        let d = std::env::temp_dir().join(format!("mac_into_pc-icons-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        Temp(d)
    }
    /// A tile of `side` in a field of 64, with a mark that depends on `seed`.
    fn tile(seed: u32, side: u32) -> RgbaImage {
        let (from, to) = ((64 - side) / 2, (64 + side) / 2);
        RgbaImage::from_fn(64, 64, |x, y| {
            if x < from || y < from || x >= to || y >= to { return Rgba([0; 4]); }
            let bit = seed >> ((x / 16 + y / 16 * 4) % 16) & 1;
            Rgba([(seed * 37 % 256) as u8, (seed * 91 % 256) as u8, if bit == 1 { 230 } else { 40 }, 255])
        })
    }
    fn circle(colour: [u8; 4], r: f32) -> RgbaImage {
        RgbaImage::from_fn(256, 256, |x, y| if (x as f32 - 127.5).hypot(y as f32 - 127.5) <= r { Rgba(colour) } else { Rgba([0; 4]) })
    }
    fn put(dir: &Path, names: &str, seed: u32) {
        std::fs::create_dir_all(dir).unwrap();
        for (i, n) in names.split(',').enumerate() { tile(seed + i as u32 * 7 + 1, 54).save(dir.join(format!("{}.png", n.trim()))).unwrap(); }
    }
    const MAC: &str = "Finder,Safari,Mail,Notes,TextEdit,Photos,Calculator,System Settings,Terminal,App Store,Home,Weather,Voice Memos,Trash Empty,Trash Full,Launch Pad";
    fn pack(t: &Temp) -> PathBuf {
        let p = t.0.join("a/Mac look");
        put(&p.join("icons/Light"), MAC, 100);
        put(&p.join("icons/Dark"), MAC, 500);
        put(&p.join("icons"), "explorer,explorer_dark,code,Telegram,folder,folder-download,Steam++,obs,windowsterminal,winstore.app,ms-teams,pad", 900);
        put(&p.join("logo"), "logo", 3);
        put(&t.0.join("a/Other Clear/Clear Icons"), "Chrome,Steam,Word,Finder,Drive,VS Code", 1300);
        p
    }

    #[test]
    fn a_pack_is_found_and_the_largest_comes_first() {
        let t = temp("find");
        assert_eq!(search(std::slice::from_ref(&t.0), DEPTH), []);
        let p = pack(&t);
        put(&t.0.join("b/Small/icons"), "Finder", 1);
        put(&t.0.join("b/No pack/icons"), "arrow", 1);
        put(&t.0.join("1/2/3/4/5/6/7/Deep/icons"), "Finder", 1);
        let names: Vec<String> = search(std::slice::from_ref(&t.0), DEPTH).into_iter().map(|p| p.name).collect();
        assert_eq!(names, ["Mac look", "Small"]);
        // The pack, its icons, or a folder above it.
        for dir in [p.clone(), p.join("icons"), t.0.join("a")] {
            let a = Art::open(&dir).unwrap();
            assert!(a.light.len() == 16 && a.logo.is_some() && a.loose.contains_key("chrome"), "{}", dir.display());
        }
        assert!(Art::open(&t.0.join("1/2/3/4/5/6/7/Deep/icons")).is_some() && Art::open(&t.0.join("b/No pack")).is_none());
    }

    #[test]
    fn apps_get_their_picture_and_never_a_wrong_one() {
        let t = temp("match");
        let a = Art::open(&pack(&t)).unwrap();
        let find = |target: &str, name: &str, style| {
            let name = Some(name.to_string()).filter(|n| !n.is_empty());
            a.of_app(&Who::new(target, None, name), style).map(|h| h.path.file_stem().unwrap().to_string_lossy().into_owned())
        };
        let id = |s: &str| format!("shell:AppsFolder\\{s}");
        for (target, name, want) in [
            ("C:\\Windows\\explorer.exe".to_string(), "", "explorer"),
            ("C:\\x\\CODE.EXE".into(), "Visual Studio Code", "code"),
            ("C:\\x\\code.exe".into(), "VS Code", "code"),
            ("C:\\x\\notes.exe".into(), "Notes", "Notes"),
            ("C:\\Windows\\notepad.exe".into(), "Editor", "TextEdit"),
            (id("Maker.Telegram"), "Telegram Beta", "Telegram"),
            ("C:\\x\\obs64.exe".into(), "", "obs"),
            ("C:\\Windows\\System32\\cmd.exe".into(), "", "windowsterminal"),
            (id("{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\\WindowsPowerShell\\v1.0\\powershell.exe"), "Windows PowerShell", "windowsterminal"),
            (id("Microsoft.Windows.Explorer"), "File Explorer", "explorer"),
            (id("Microsoft.WindowsStore_8wekyb3d8bbwe!App"), "Microsoft Store", "winstore.app"),
            (id("windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"), "Settings", "System Settings"),
            (id("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"), "Notepad", "TextEdit"),
            (id("Microsoft.WindowsCalculator_8wekyb3d8bbwe!App"), "Calculator", "Calculator"),
            (id("Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows"), "Outlook", "Mail"),
            (id("Microsoft.WindowsSoundRecorder_8wekyb3d8bbwe!App"), "Sound Recorder", "Voice Memos"),
            (id("Microsoft.BingWeather_8wekyb3d8bbwe!App"), "Weather", "Weather"),
            (id("Microsoft.Windows.Photos_8wekyb3d8bbwe!App"), "Photos", "Photos"),
            (id("MSTeams_8wekyb3d8bbwe!MSTeams"), "Microsoft Teams", "ms-teams"),
            (id("Maker.TelegramDesktop_abc!Telegram.TelegramDesktop.Store"), "Telegram Desktop", "Telegram"),
            (id("Microsoft.VisualStudioCode"), "Visual Studio Code", "code"),
            ("C:\\x\\start.lnk".into(), "Telegram 5.2", "Telegram"),
        ] {
            assert_eq!(find(&target, name, Normal).as_deref(), Some(want), "{target} {name}");
        }
        for (target, name, style) in [
            ("C:\\x\\notepad++.exe".to_string(), "Notepad++", Normal),
            ("C:\\x\\steam.exe".into(), "Steam", Normal), // only the pack's Steam++, another app
            (id("com.acme.code"), "Acme", Normal),
            (id("Maker.Maker.Settings"), "Maker Settings", Normal),
            (id("Maker.Weather_abc!App"), "Rain", Normal),
            (id("Browser._crx_abcdef"), "Shop", Normal),
            (id("Browser._crx_abcdef"), "Google Photos", Normal),
            (id("Maker.Home_abc!App"), "Home Assistant", Normal),
            ("C:\\x\\codeblocks.exe".into(), "Code Blocks", Normal),
            ("C:\\x\\code.exe".into(), "", Normal),
            ("C:\\x\\code.exe".into(), "Acme Editor", Normal),
            ("C:\\x\\code.exe".into(), "Code", Normal),
            ("C:\\x\\Notes.exe".into(), "Acme Notes", Normal),
            ("C:\\x\\Notes.exe".into(), "", Normal),
            ("C:\\x\\explorer.exe".into(), "Deep Sea Explorer", Normal),
            ("C:\\Windows\\Temp\\notes.exe".into(), "", Normal),
            ("C:\\x\\Acme Notes.lnk".into(), "", Normal),
            (id("Maker.TelegramStudio"), "Telegram Studio", Normal), // as Roblox Studio is not Roblox
            ("C:\\x\\t.exe".into(), "Telegram Launcher", Normal),
            ("C:\\x\\mailer.exe".into(), "Mail Merge", Normal),
            ("C:\\x\\msedge.exe".into(), "Microsoft Edge", Normal), // this pack does not say that Edge is Safari
            ("C:\\x\\pad.exe".into(), "Pad", Normal),
            ("C:\\x\\folder.exe".into(), "Folder", Normal),
            ("C:\\x\\wc.exe".into(), "Word Counter", Clear),
            ("C:\\x\\crd.exe".into(), "Chrome Remote Desktop", Clear),
        ] {
            assert_eq!(find(&target, name, style), None, "{target} {name}");
        }
        assert_eq!(find("C:\\x\\chrome.exe", "", Clear).as_deref(), Some("Chrome"));
        assert_eq!(find("C:\\x\\chrome.exe", "", Normal), None, "a clear picture is only for clear");
        assert_eq!(find("C:\\x\\code.exe", "Visual Studio Code", Clear).as_deref(), Some("VS Code"));
        assert_eq!(find("C:\\Windows\\explorer.exe", "", Dark).as_deref(), Some("explorer_dark"));
        assert_eq!(a.of_folder("Downloads", Normal).unwrap().name, "folderdownload");
        assert_eq!(a.of_folder("Projects", Normal).unwrap().name, "folder");
    }

    #[test]
    fn a_copy_of_a_mac_picture_has_its_other_styles() {
        let t = temp("twin");
        let p = pack(&t);
        std::fs::copy(p.join("icons/Light/Safari.png"), p.join("icons/msedge.png")).unwrap();
        let hit = Art::open(&p).unwrap().of_app(&Who::new("C:\\x\\msedge.exe", None, None), Dark).unwrap();
        assert_eq!((hit.path, hit.own), (p.join("icons/Dark/Safari.png"), true));
        let hit = Art::open(&p).unwrap().of_app(&Who::new("C:\\x\\obs.exe", None, None), Dark).unwrap();
        assert_eq!((hit.path, hit.own), (p.join("icons/obs.png"), false));
    }

    #[test]
    fn shortcuts_are_read_without_windows() {
        let path = b"C:\\Apps\\Code.exe\0";
        let mut b = vec![0u8; 0x4C];
        b[0] = 0x4C;
        b[0x14] = 2;
        let mut info = vec![0u8; 0x1C];
        info[0] = 0x1C + path.len() as u8;
        info[4] = 0x1C;
        info[8] = 1;
        info[16] = 0x1C;
        b.extend(info);
        b.extend(path);
        assert_eq!(link(&b), Some(Link { target: Some("C:\\Apps\\Code.exe".into()), arguments: false }));
        assert_eq!(Who::new("C:\\d\\Editor.lnk", link(&b).as_ref(), None), Who { exe: Some("code".into()), name: Some("Editor".into()), ..Who::default() });
        b[0x14] = 0x22;
        assert_eq!(Who::new("C:\\d\\Shop.lnk", link(&b).as_ref(), None).exe, None, "a web app of a browser is not the browser");
        for cut in 0..b.len() { let _ = link(&b[..cut]); }
        b[0x4C + 16..0x4C + 20].fill(0xff);
        assert_eq!(link(&b).unwrap().target, None);
    }

    #[test]
    fn what_is_no_app_stays_as_it_is() {
        let t = temp("kinds");
        std::fs::create_dir_all(t.0.join("Work")).unwrap();
        std::fs::write(t.0.join("a.docx"), "x").unwrap();
        std::fs::write(t.0.join("a.exe"), "x").unwrap();
        let kind = |s: &str| look_at(s).kind;
        let at = |n: &str| t.0.join(n).to_string_lossy().into_owned();
        assert_eq!((kind(&at("Work")), kind(&at("a.docx")), kind(&at("a.exe")), kind("C:\\")), (Kind::Folder, Kind::Other, Kind::App, Kind::Other));
        assert_eq!((kind(&format!("shell:AppsFolder\\{}", at("Work"))), kind("shell:appsfolder\\Some.App!App"), kind("C:\\gone\\x.exe")), (Kind::Folder, Kind::App, Kind::App));
        assert_eq!((kind("shell:RecycleBinFolder"), kind("shell:Downloads"), kind("")), (Kind::Bin, Kind::Other, Kind::Other));
    }

    fn alpha(i: &RgbaImage, x: u32, y: u32) -> u8 { i.get_pixel(x, y).0[3] }

    #[test]
    fn every_tile_has_the_same_size_and_shape() {
        let t = temp("shape");
        let art = Art::open(&pack(&t)).unwrap();
        let small = RgbaImage::from_fn(256, 256, |x, y| if (100..148).contains(&x) && (110..142).contains(&y) { Rgba([200, 30, 30, 255]) } else { Rgba([0; 4]) });
        let full = RgbaImage::from_pixel(256, 256, Rgba([20, 90, 200, 255]));
        for style in [Normal, Dark, Clear, Tinted] {
            let mut made: Vec<RgbaImage> = [&circle([200, 60, 20, 255], 120.0), &small, &full, &tile(9, 60)].iter().map(|i| finished(&own_tile(i, style, [0.0, 0.5, 1.0]).unwrap())).collect();
            let hit = art.pick(&["finder".into()], style).unwrap();
            made.push(finished(&from_art(&art, &hit, &read(&hit.path).unwrap(), style, [0.0, 0.5, 1.0]).unwrap()));
            for (i, m) in made.iter().enumerate() {
                assert_eq!((alpha(m, 0, 0), alpha(m, 255, 0)), (0, 0), "{style:?} {i}");
                assert!(alpha(m, 32, 32) < 60, "{style:?} {i}: the corner is cut");
                assert!(alpha(m, 128, 128) > if style == Clear { 60 } else { 250 }, "{style:?} {i}");
                if style != Clear {
                    let b = solid_box(m, 128).unwrap();
                    assert!((205..=207).contains(&b.2) && (205..=207).contains(&b.3) && b.0.abs_diff(25) <= 1 && b.1.abs_diff(25) <= 1, "{style:?} {i} {b:?}");
                }
            }
        }
    }

    /// How far the side is away at a distance from the lower edge, measured on a Mac at a tile of 208 pixels.
    #[test]
    fn the_corner_is_that_of_a_mac() {
        let line = corner();
        for (y, x) in [(5.8, 28.9), (8.8, 23.7), (11.8, 19.6), (14.8, 16.1), (20.8, 10.9), (26.8, 7.0), (32.8, 4.2), (38.8, 2.6), (44.8, 1.3), (53.8, 0.5)] {
            let k = TILE / 207.8;
            let side = (0..800).map(|i| i as f32 / 10.0).find(|v| outside(&line, *v, y * k) <= 0.0).unwrap();
            assert!((side - x * k).abs() < 0.8, "{y}: {side} for {}", x * k);
        }
        assert!(outside(&line, 100.0, 3.0) == -3.0 && outside(&line, 3.0, 100.0) == -3.0 && outside(&line, 0.0, 0.0) > 10.0);
    }

    /// Dark on the ground around a tile, in steps of two pixels of 208 outwards, as measured on a Mac: below 14, 10, 6, 3, at the side 11, 7, 4, 2 percent.
    #[test]
    fn the_shadow_is_that_of_a_mac_and_has_no_light_line() {
        let full = finished(&own_tile(&RgbaImage::from_pixel(256, 256, Rgba([150, 150, 155, 255])), Normal, [0.0; 3]).unwrap());
        let small = image::load_from_memory(&sized(&full, 128).unwrap()).unwrap().into_rgba8();
        let row = |f: &dyn Fn(u32) -> (u32, u32)| -> Vec<f32> { (0..4).map(|i| { let (x, y) = f(i); small.get_pixel(x, y).0[3] as f32 / 2.55 }).collect() };
        for (name, got, mac) in [("below", row(&|i| (64, 116 + i)), [13.5, 9.6, 6.1, 3.1]), ("left", row(&|i| (11 - i, 64)), [11.4, 7.4, 3.9, 2.2])] {
            for (g, m) in got.iter().zip(mac) { assert!((g - m).abs() < 3.0, "{name}: {got:?} for {mac:?}"); }
            assert!(got.windows(2).all(|w| w[0] >= w[1]), "{name}: {got:?}");
        }
    }

    #[test]
    fn paper_lies_on_grey_and_a_white_sign_stands_on_black() {
        let paper = RgbaImage::from_fn(256, 256, |x, y| if (50..206).contains(&x) && (20..236).contains(&y) { Rgba([250, 250, 250, 255]) } else { Rgba([0; 4]) });
        let ground = |i: &RgbaImage| finished(&own_tile(i, Normal, [0.0; 3]).unwrap()).get_pixel(36, 128).0[1];
        assert!((150..215).contains(&ground(&paper)), "{}", ground(&paper));
        assert!(ground(&circle([250, 250, 250, 255], 100.0)) < 50);
        assert!(ground(&circle([200, 60, 20, 255], 100.0)) > 240);
    }

    #[test]
    fn whatsapp_gets_no_picture_of_a_phone() {
        let sign = |ring: bool| RgbaImage::from_fn(256, 256, |x, y| {
            let far = (x as f32 - 127.5).hypot(y as f32 - 127.5);
            Rgba(if ring && (70.0..86.0).contains(&far) || far < 30.0 { [255; 4] } else { [37, 211, 102, 255] })
        });
        for (ring, want) in [(true, Some("whatsapp")), (false, None)] {
            let t = temp(if ring { "ring" } else { "phone" });
            let p = pack(&t);
            sign(ring).save(p.join("icons/WhatsApp.png")).unwrap();
            let a = Art::open(&p).unwrap();
            for style in [Normal, Dark] {
                let hit = a.of_app(&Who::new("shell:AppsFolder\\5319275A.WhatsAppDesktop_cv1g1gvanyjgm!App", None, Some("WhatsApp".into())), style);
                assert_eq!(hit.map(|h| h.name).as_deref(), want, "{ring} {style:?}");
            }
        }
    }

    #[test]
    fn a_flat_colour_gets_light_from_above_and_its_sign_stays_white() {
        let img = RgbaImage::from_fn(256, 256, |x, y| Rgba(if (x as f32 - 127.5).hypot(y as f32 - 127.5) < 60.0 { [255; 4] } else { [37, 211, 102, 255] }));
        let face = finished(&own_tile(&img, Normal, [0.0; 3]).unwrap());
        let green = |y: u32| face.get_pixel(128, y).0[1];
        assert!(green(40) > green(66) && green(66) > 205 && green(200) < 200 && green(222) < green(200), "{} {} {} {}", green(40), green(66), green(200), green(222));
        assert_eq!(face.get_pixel(128, 128).0, [255; 4]);
        // Grey, white and pictures stay as they are.
        for plain in [[90, 90, 96, 255], [250, 250, 250, 255]] {
            let mut c = placed(&RgbaImage::from_pixel(256, 256, Rgba(plain)), (0.0, 0.0, 256.0, 256.0), TILE, TILE);
            let before = c.clone();
            lit_from_above(&mut c);
            assert!(c == before);
        }
    }

    #[test]
    fn a_tile_never_gets_a_second_tile() {
        let round = RgbaImage::from_fn(256, 256, |x, y| {
            let far = |v: u32| (v as f32 - 127.5).abs() - 68.0;
            let (dx, dy) = (far(x).max(0.0), far(y).max(0.0));
            if dx.hypot(dy) <= 42.0 { Rgba([220, 40, 90, 255]) } else { Rgba([0; 4]) }
        });
        assert!(is_tile(&round, solid_box(&round, 128).unwrap()));
        let made = finished(&own_tile(&round, Normal, [0.0; 3]).unwrap());
        // Its own colour everywhere, only lighter above and darker below; no white of a tile of ours.
        assert_eq!(made.get_pixel(34, 128).0[..2], [220, 40]);
        for (x, y) in [(128, 34), (128, 220), (46, 46)] { let p = made.get_pixel(x, y).0; assert!(p[0] > 180 && p[1] < 75, "{x} {y} {p:?}"); }
        let ball = circle([220, 40, 90, 255], 120.0);
        assert!(!is_tile(&ball, solid_box(&ball, 128).unwrap()));
        let made = finished(&own_tile(&ball, Normal, [0.0; 3]).unwrap());
        assert!(made.get_pixel(128, 40).0[1] > 240 && made.get_pixel(128, 128).0[1] == 40 && made.get_pixel(128, 70).0[1] == 40);
    }

    #[test]
    fn a_shield_is_not_cut_but_a_plate_with_a_hammer_is_a_tile() {
        let part = |inside: fn(u32, u32) -> bool| RgbaImage::from_fn(256, 256, |x, y| if inside(x, y) { Rgba([20, 90, 200, 255]) } else { Rgba([0; 4]) });
        let shield = part(|x, y| (20..236).contains(&x) && (y < 216 || y < 240 && x.abs_diff(128) < (240 - y) * 4));
        assert_eq!(plate(&shield, solid_box(&shield, 128).unwrap()), None);
        let hammer = part(|x, y| (20..220).contains(&x) && (30..230).contains(&y) || (190..240).contains(&x) && (10..40).contains(&y));
        assert_eq!(plate(&hammer, solid_box(&hammer, 128).unwrap()), Some((20, 30, 200, 200)));
    }

    #[test]
    fn windows_and_photos_have_no_negative() {
        let window = RgbaImage::from_fn(256, 256, |_, y| if (40..210).contains(&y) { Rgba([12, 12, 12, 255]) } else { Rgba([0; 4]) });
        assert!(finished(&own_tile(&window, Dark, [0.0; 3]).unwrap()).get_pixel(128, 128).0[1] < 40);
        let photo = RgbaImage::from_fn(256, 256, |x, y| {
            let (a, b) = (x.abs_diff(128).max(y.abs_diff(128)), 80);
            Rgba(if a < 40 || a > b && !(y > 128 && (110..146).contains(&x)) { [255; 4] } else { [0, 0, 0, 255] })
        });
        assert_eq!(finished(&own_tile(&photo, Dark, [0.0; 3]).unwrap()).get_pixel(128, 128).0, [255; 4]);
    }

    #[test]
    fn what_is_drawn_can_always_be_seen() {
        let middle = |i: &RgbaImage, style| { let m = finished(&own_tile(i, style, [0.0, 0.5, 1.0]).unwrap()); (m.get_pixel(128, 128).0[1], m.get_pixel(128, 40).0[1]) };
        let (mark, ground) = middle(&circle([255, 255, 255, 255], 100.0), Normal);
        assert!(mark > 240 && ground < 60);
        let (mark, ground) = middle(&circle([10, 10, 10, 255], 100.0), Dark);
        assert!(mark > 200 && ground < 60);
        // Black on a white tile turns round in dark, a coloured tile stays.
        let sign = RgbaImage::from_fn(256, 256, |x, y| if (90..166).contains(&x) && (90..166).contains(&y) { Rgba([0, 0, 0, 255]) } else { Rgba([255; 4]) });
        assert_eq!(middle(&sign, Normal), (0, 255));
        let (mark, ground) = middle(&sign, Dark);
        assert!(mark > 240 && ground < 60);
        let (mark, ground) = middle(&sign, Tinted);
        assert!(mark > ground + 60);
        assert_eq!(middle(&RgbaImage::from_pixel(64, 64, Rgba([200, 40, 40, 255])), Dark), (40, 40));
    }

    #[test]
    fn damaged_pictures_are_no_reason_to_stop() {
        let t = temp("bad");
        let p = pack(&t);
        std::fs::write(p.join("icons/Light/Mail.png"), b"\x89PNG\r\n\x1a\nnothing").unwrap();
        std::fs::write(p.join("icons/Light/Safari.png"), b"").unwrap();
        let want = Want::new(Normal, "#3478f6".into(), true, Some(p));
        let app = Thing { kind: Kind::App, link: None, time: 0 };
        let mail = want.hit("shell:AppsFolder\\Microsoft.OutlookForWindows_x!App", &app, None);
        assert_eq!(mail.as_ref().map(|h| h.name.as_str()), Some("mail"));
        let good = Arc::new(png(&circle([9, 90, 200, 255], 90.0)).unwrap());
        let made = want.make(Kind::App, None, mail.as_ref(), || Some(good)).unwrap();
        assert_eq!(made.get_pixel(128, 128).0, [9, 90, 200, 255], "its own icon on our tile");
        assert!(want.make(Kind::App, None, mail.as_ref(), || None).is_none());
        assert!(want.make(Kind::App, None, mail.as_ref(), || Some(Arc::new(vec![1, 2, 3]))).is_none());
        for i in [RgbaImage::new(1, 1), RgbaImage::new(256, 256)] { assert!(own_tile(&i, Normal, [0.0; 3]).is_none()); }
        for (w, h) in [(1, 1), (1, 256), (256, 1), (3, 200), (1000, 2)] {
            for style in [Normal, Dark, Clear, Tinted] { assert!(own_tile(&RgbaImage::from_pixel(w, h, Rgba([9, 9, 9, 255])), style, [0.0; 3]).is_some(), "{w} {h}"); }
        }
    }

    #[test]
    fn icons_are_kept_in_memory_and_as_files() {
        let t = temp("cache");
        let made = std::cell::Cell::new(0);
        let make = || { made.set(made.get() + 1); Some(circle([9, 9, 200, 255], 90.0)) };
        let s = Store::new(&t.0);
        assert_eq!(image::load_from_memory(&s.get(1, 48, true, make).unwrap()).unwrap().width(), 48);
        s.get(1, 48, true, make).unwrap();
        s.get(1, 64, true, make).unwrap();
        let again = Store::new(&t.0);
        again.get(1, 999, true, make).unwrap();
        assert_eq!(made.get(), 1);
        std::fs::write(t.0.join("icons").join(name_of(1)), "damaged").unwrap();
        assert!(Store::new(&t.0).get(1, 48, true, make).is_some() && made.get() == 2);
        assert!(s.get(2, 48, true, || None).is_none());
        for i in 100..140 { std::fs::write(t.0.join("icons").join(name_of(i)), "x").unwrap(); }
        tidy(&t.0.join("icons"), 30);
        assert_eq!(pngs(&t.0.join("icons")).len(), 20);
        let mut k = Kept::default();
        for i in 0..20 { k.put(i, 1, Arc::new(vec![0; 1 << 20])); }
        assert!(k.bytes <= KEEP_BYTES && k.get(0, 1).is_none() && k.get(19, 1).is_some());
        let key = |style, accent: &str, tiles| Want { style, accent: accent.into(), tiles, art: None }.key("a");
        assert_eq!(key(Normal, "#111111", true), key(Normal, "#222222", true));
        assert!(key(Tinted, "#111111", true) != key(Tinted, "#222222", true) && key(Normal, "", true) != key(Dark, "", true) && key(Normal, "", true) != key(Normal, "", false));
    }

    #[test]
    fn a_program_tells_its_own_name() {
        assert!(described("C:\\Windows\\explorer.exe").is_some_and(|n| !n.is_empty()));
        assert_eq!((described("C:\\gone.exe"), described("C:\\Windows\\win.ini")), (None, None));
    }

    #[test]
    fn large_pictures_of_a_pack_are_never_unpacked() {
        let t = temp("large");
        let p = pack(&t);
        std::fs::copy(p.join("icons/Light/Safari.png"), p.join("icons/msedge.png")).unwrap();
        for n in ["Aa", "Zz"] { RgbaImage::new(LARGEST_ART + 1, 4).save(p.join(format!("icons/Light/{n}.png"))).unwrap(); }
        let a = Art::open(&p).unwrap();
        assert!(a.light.contains_key("aa") && read_art(&p.join("icons/Light/Aa.png")).is_none());
        assert_eq!(worth_comparing(&a.light, MOST_PIXELS).len(), 16);
        assert_eq!(worth_comparing(&a.light, 5 * 64 * 64 + 1).len(), 5);
        // Threads that ask at once get the same answer, and what was compared once is not read again.
        std::thread::scope(|s| for _ in 0..5 { s.spawn(|| assert_eq!(a.twin(&p.join("icons/msedge.png")).as_deref(), Some("safari"))); });
        std::fs::remove_file(p.join("icons/Light/Safari.png")).unwrap();
        assert_eq!((a.twin(&p.join("icons/msedge.png")).as_deref(), lock(&a.prints).len()), (Some("safari"), 16));
    }

    #[test]
    fn a_picture_that_was_replaced_or_added_shows() {
        let t = temp("replaced");
        let p = pack(&t);
        circle([200, 1, 3, 255], 40.0).save(p.join("icons/Light/Mail.png")).unwrap(); // an even middle would count as an empty tile
        let s = Store::new(&t.0);
        let get = |target: &str| Want::new(Normal, String::new(), true, Some(p.clone())).answer(&s, target, 64, None, (None, true), |_| None).map(|a| a.data);
        let (mail, home) = ("shell:AppsFolder\\Microsoft.OutlookForWindows_x!App", t.0.join("Home").to_string_lossy().into_owned());
        std::fs::create_dir_all(&home).unwrap();
        let (first, folder) = (get(mail).unwrap(), get(&home).unwrap());
        assert_eq!(get(mail).unwrap(), first);
        circle([1, 200, 3, 255], 40.0).save(p.join("icons/Light/Mail.png")).unwrap();
        SEARCHES.fetch_add(1, Relaxed);
        assert_ne!(get(mail).unwrap(), first);
        let files = pngs(&t.0.join("icons")).len();
        assert_eq!((get(&home).unwrap(), pngs(&t.0.join("icons")).len()), (folder, files), "the others are not made again");
        let maps = "shell:AppsFolder\\Microsoft.WindowsMaps_x!App";
        assert!(get(maps).is_none());
        circle([1, 2, 200, 255], 40.0).save(p.join("icons/Light/Maps.png")).unwrap();
        SEARCHES.fetch_add(1, Relaxed);
        assert!(get(maps).is_some(), "a new file in a folder below icons");
        let before = Art::open(&p).unwrap().stamp;
        put(&p.join("icons/Dark"), "Maps", 78);
        assert_ne!(Art::open(&p).unwrap().stamp, before);
    }

    #[test]
    fn an_icon_without_its_name_is_not_kept() {
        let t = temp("nameless");
        let want = Want::new(Normal, String::new(), true, Some(pack(&t)));
        let s = Store::new(&t.0);
        let own = Arc::new(png(&circle([200, 9, 9, 255], 90.0)).unwrap());
        let get = |name: Option<&str>, listed| want.answer(&s, "shell:AppsFolder\\Browser._crx_abc", 64, None, (name.map(String::from), listed), |_| Some(own.clone())).unwrap();
        let early = get(None, false);
        assert!(!early.keep && pngs(&t.0.join("icons")).is_empty() && lock(&s.kept).list.is_empty());
        let named = get(Some("Telegram"), true);
        assert!(named.keep && named.data != early.data && pngs(&t.0.join("icons")).len() == 1);
        assert!(get(None, true).keep, "the list is there and does not know it");
    }

    #[test]
    fn an_icon_that_hangs_is_given_up() {
        static LATE: Mutex<Vec<String>> = Mutex::new(Vec::new());
        let short = Duration::from_millis(20);
        let long = Duration::from_secs(20);
        assert_eq!((in_time(&LATE, "a", long, || Some(1)), in_time(&LATE, "a", long, || None::<u8>)), (Ok(Some(1)), Ok(None)));
        assert_eq!(in_time(&LATE, "a", long, || -> Option<u8> { panic!("a damaged icon") }), Ok(None));
        let (go, wait) = mpsc::channel::<()>();
        let wait = Arc::new(Mutex::new(wait));
        for i in 0..MOST_LATE {
            let wait = wait.clone();
            assert_eq!(in_time(&LATE, &i.to_string(), short, move || { let _ = lock(&wait).recv(); Some(1) }), Err(Late));
            if i == 0 {
                let start = Instant::now();
                assert_eq!((in_time(&LATE, "0", long, || Some(1)), in_time(&LATE, "b", long, || Some(1))), (Err(Late), Ok(Some(1))), "only this one is not asked again");
                assert!(start.elapsed() < Duration::from_secs(5));
            }
        }
        assert_eq!(in_time(&LATE, "b", long, || Some(1)), Err(Late), "no more threads");
        drop(go);
        let start = Instant::now();
        while !lock(&LATE).is_empty() && start.elapsed() < long { std::thread::sleep(short); }
        assert_eq!(in_time(&LATE, "0", long, || Some(1)), Ok(Some(1)));
        let t = temp("late");
        let (s, want) = (Store::new(&t.0), Want::new(Normal, String::new(), true, None));
        assert!(!want.stand_in(&s, "C:\\x\\a.exe", 64).unwrap().keep && want.stand_in(&s, "C:\\x\\a.docx", 64).is_none());
        // One that was there before is shown again, however many hang.
        let picture = Arc::new(png(&RgbaImage::from_pixel(256, 256, image::Rgba([20, 90, 200, 255]))).unwrap());
        let (plain, good) = (want.stand_in(&s, "C:\\x\\a.exe", 64).unwrap(), want.answer(&s, "C:\\x\\a.exe", 64, None, (None, true), |_| Some(picture)).unwrap());
        let again = want.stand_in(&s, "c:\\X\\a.exe", 64).unwrap();
        assert!(again.data == good.data && again.data != plain.data && !again.keep);
    }

    #[test]
    fn files_of_earlier_versions_go_and_nothing_else() {
        let t = temp("old");
        let dir = t.0.join("icons");
        std::fs::create_dir_all(dir.join("00000000000000aa.png")).unwrap();
        let old = ["0123456789abcdef.png".to_string(), "4-0123456789abcdef.png".into(), "4-0123456789abcdef.812-3.tmp".into()];
        let others = [format!("{VERSION}-0123456789abcdef.png"), format!("{}-0123456789abcdef.png", VERSION + 1), "my photo.png".into(), "12-3.tmp".into(), "0123456789ABCDE0.png".into(), "0123456789abcde.png".into(), "0123456789abcdef0.png".into(),
            "04-0123456789abcdef.png".into(), "+4-0123456789abcdef.png".into(), "4-0123456789abcdef.png.bak".into(), "4-0123456789abcdef.x-3.tmp".into(), "0123456789abcdef.jpg".into(), "notes.txt".into(), "0123456789abcdeg.png".into(), "00000000000000aa.png".into()];
        let fill = |d: &Path| for n in old.iter().chain(&others) { if !d.join(n).is_dir() { std::fs::write(d.join(n), "x").unwrap(); } };
        let left = |d: &Path, names: &[String]| names.iter().filter(|n| d.join(n).exists()).count();
        fill(&dir);
        Store::new(&t.0);
        let start = Instant::now();
        while left(&dir, &old) > 0 && start.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(20)); }
        assert_eq!((left(&dir, &old), left(&dir, &others)), (0, others.len()));
        // Above the limit too only our own files go.
        for i in 0..40 { std::fs::write(dir.join(format!("{VERSION}-{i:016x}.png")), "x").unwrap(); }
        tidy(&dir, 30);
        assert_eq!(left(&dir, &others[2..]), others.len() - 2);
        // Behind a link nothing goes.
        let (elsewhere, data) = (t.0.join("elsewhere"), t.0.join("data"));
        for d in [&elsewhere, &data] { std::fs::create_dir_all(d).unwrap(); }
        std::fs::create_dir_all(elsewhere.join("00000000000000aa.png")).unwrap();
        fill(&elsewhere);
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(data.join("icons")).arg(&elsewhere).output().unwrap();
        assert!(made.status.success() && data.join("icons").join("notes.txt").exists());
        Store::new(&data);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!((left(&elsewhere, &old), left(&elsewhere, &others)), (old.len(), others.len()));
        std::fs::remove_dir(data.join("icons")).unwrap(); // the link, not what is behind it
    }

    #[test]
    fn old_files_go_while_mac_into_pc_runs() {
        let t = temp("tidy");
        let s = Store::new(&t.0);
        std::thread::sleep(Duration::from_millis(100)); // the first look through the folder
        let at = |i: usize| t.0.join("icons").join(name_of(i as u64));
        let old = |n: usize| for i in 0..n { std::fs::write(at(i), "x").unwrap(); };
        old(KEEP_FILES);
        for i in 1..NEW_FILES { s.save(&at(90_000 + i as usize), &RgbaImage::new(1, 1)); }
        let count = || pngs(&t.0.join("icons")).len();
        assert_eq!(count(), KEEP_FILES + NEW_FILES as usize - 1);
        s.save(&at(99_000), &RgbaImage::new(1, 1));
        assert_eq!(count(), KEEP_FILES * 2 / 3);
        old(KEEP_FILES);
        let Some(yesterday) = Instant::now().checked_sub(DAY) else { return };
        *lock(&s.tidied) = yesterday;
        s.save(&at(99_001), &RgbaImage::new(1, 1));
        assert_eq!(count(), KEEP_FILES * 2 / 3);
    }

    #[test]
    fn a_pack_gives_pictures_by_mac_name() {
        let t = temp("names");
        let p = pack(&t);
        let s = Store::new(&t.0);
        let get = |style, dir: Option<&Path>, name: &str| pack_picture(&Want::new(style, "#3478f6".into(), true, dir.map(Path::to_path_buf)), &s, name, 64);
        for n in ["Finder", "FINDER", "trash full", "Trash Empty", "Launch Pad", "System Settings", "logo"] { assert!(get(Normal, Some(&p), n).is_some(), "{n}"); }
        assert_ne!(get(Normal, Some(&p), "Finder"), get(Dark, Some(&p), "Finder"));
        assert!(get(Normal, Some(&p), "Nothing").is_none() && get(Normal, None, "Finder").is_none() && get(Normal, Some(&t.0.join("gone")), "Finder").is_none());
    }

    #[test]
    fn only_real_pictures_can_be_chosen() {
        let t = temp("chosen");
        tile(3, 64).save(t.0.join("a.png")).unwrap();
        std::fs::write(t.0.join("b.png"), "no picture").unwrap();
        std::fs::write(t.0.join("c.svg"), "<svg/>").unwrap();
        std::fs::File::create(t.0.join("d.png")).unwrap().set_len(LARGEST + 1).unwrap();
        RgbaImage::new(8, 8).save(t.0.join("e.png")).unwrap();
        assert_eq!(check(&t.0.join("a.png")), Ok(()));
        for n in ["b.png", "c.svg", "d.png", "e.png", "gone.png", ""] {
            let e = check(&t.0.join(n)).unwrap_err();
            assert!(e.len() < 90 && e.ends_with('.'), "{e}");
        }
    }

    /// Real icons of this PC in all styles, to look at. MAC_INTO_PC_TEST_OUT: where it goes; targets.txt there: more targets, "target|name" per line.
    #[test]
    #[ignore = "reads the programs and the icon pack of this PC"]
    fn contact_sheet() {
        let Some(out) = std::env::var_os("MAC_INTO_PC_TEST_OUT").map(PathBuf::from) else { return };
        let mut all: Vec<(String, Option<String>)> = std::fs::read_to_string(out.join("targets.txt")).unwrap_or_default().lines()
            .filter_map(|l| l.split_once('|')).map(|(t, n)| (t.to_string(), Some(n.trim().to_string()))).collect();
        // With a list of its own only what is on it.
        if all.is_empty() {
            for root in ["C:\\Windows", "C:\\Windows\\System32"] { for e in ["explorer", "regedit", "notepad", "cmd", "mspaint", "taskmgr", "charmap", "osk"] { all.push((format!("{root}\\{e}.exe"), None)); } }
            for root in ["C:\\Program Files", "C:\\Program Files (x86)"] {
                for d in folders(Path::new(root)) {
                    let first = std::fs::read_dir(&d).into_iter().flatten().flatten().map(|e| e.path()).find(|p| p.extension().is_some_and(|e| e == "exe"));
                    all.extend(first.map(|p| (p.to_string_lossy().into_owned(), None)));
                }
            }
        }
        all.retain(|t| app_id(&t.0).is_some() || Path::new(&t.0).exists());
        all.truncate(240);
        let start = Instant::now();
        let packs = search(&roots(), DEPTH);
        println!("search {:?}: {:?}", start.elapsed(), packs.iter().map(|p| &p.name).collect::<Vec<_>>());
        let pack = packs.first().map(|p| PathBuf::from(&p.path));
        let data = temp("sheet");
        let windows: Vec<Option<Bytes>> = all.iter().map(|t| vt_files::picture_png(&t.0, 256, false).map(Arc::new)).collect();
        const SIDE: u32 = 128;
        for (style, name) in [(Normal, "default"), (Dark, "dark"), (Clear, "clear"), (Tinted, "tinted")] {
            if std::env::var("MAC_INTO_PC_TEST_STYLE").is_ok_and(|s| s != name) { continue; }
            let want = Want::new(style, "#3478f6".into(), true, pack.clone());
            let mut sheet = RgbaImage::from_fn(12 * SIDE, (all.len() as u32).div_ceil(12) * SIDE, |x, y| Rgba([(60 + x / 12) as u8, (110 + y / 8) as u8, 175, 255]));
            for (round, store) in [("cold", Store::new(&data.0)), ("files", Store::new(&data.0))] {
                for warm in [false, true] {
                    let mut most = Duration::ZERO;
                    let start = Instant::now();
                    for (i, (t, n)) in all.iter().enumerate() {
                        let one = Instant::now();
                        let icon = want.answer(&store, t, SIDE, None, (n.clone(), true), |_| windows[i].clone()).map(|a| a.data);
                        most = most.max(one.elapsed());
                        if warm || round == "files" { continue; }
                        let Some(icon) = icon else { println!("no icon: {t}"); continue };
                        imageops::overlay(&mut sheet, &image::load_from_memory(&icon).unwrap().into_rgba8(), (i as u32 % 12 * SIDE) as i64, (i as u32 / 12 * SIDE) as i64);
                    }
                    println!("{name} {}: {:?} for {}, longest {most:?}", if warm { "memory" } else { round }, start.elapsed(), all.len());
                }
            }
            sheet.save(out.join(format!("sheet-{name}.png"))).unwrap();
            if pack.is_some() {
                let store = Store::new(&data.0);
                let names = ["Finder", "Trash Empty", "Trash Full", "Launch Pad", "System Settings", "folder", "Calendar", "logo"];
                let mut row = RgbaImage::from_pixel(8 * SIDE, SIDE, Rgba([90, 130, 175, 255]));
                for (i, n) in names.iter().enumerate() {
                    let b = pack_picture(&want, &store, n, SIDE).unwrap_or_else(|| panic!("{n}"));
                    imageops::overlay(&mut row, &image::load_from_memory(&b).unwrap().into_rgba8(), (i as u32 * SIDE) as i64, 0);
                }
                row.save(out.join(format!("pack-{name}.png"))).unwrap();
            }
        }
    }
}
