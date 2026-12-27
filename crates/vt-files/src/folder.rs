//! What the Finder shows: one folder with everything the views need, sorted by the page.
//! Nothing here opens a file: a listing must never start a download from the cloud.
use crate::com::with_com;
use crate::explorer::file_path;
use crate::preview::{kind_by_name, Facts};
use crate::{places, FileKind};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{self, Metadata, OpenOptions};
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Component, Path, PathBuf, Prefix};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetDiskFreeSpaceExW, GetDriveTypeW, GetFullPathNameW, ReadDirectoryChangesW, FILE_ADD_FILE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN,
    FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN,
    FILE_ATTRIBUTE_SYSTEM, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED, FILE_LIST_DIRECTORY, FILE_NOTIFY_CHANGE_ATTRIBUTES,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, WaitForSingleObject, INFINITE};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::UI::Shell::{
    BHID_EnumItems, FOLDERID_Public, FOLDERID_RecycleBinFolder, FOLDERID_Recent, IEnumShellItems, IShellItem, IShellLinkW, SHCreateItemFromParsingName, SHGetFileInfoW,
    SHGetKnownFolderItem, ShellLink, KF_FLAG_DEFAULT, SHFILEINFOW, SHGFI_DISPLAYNAME, SHGFI_FLAGS, SHGFI_TYPENAME, SHGFI_USEFILEATTRIBUTES, SIGDN,
    SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Entry {
    pub path: String,
    /// As shown: without the ending when Windows hides it (a shortcut always).
    pub name: String,
    pub kind: FileKind,
    /// In words: "Folder", "PNG image", "Adobe Acrobat Document".
    pub type_name: String,
    pub is_dir: bool,
    /// None for folders.
    pub size: Option<u64>,
    /// Unix seconds.
    pub modified: u64,
    pub created: u64,
    pub hidden: bool,
    /// Only in the cloud: opening it downloads it. No thumbnail is asked for.
    pub online_only: bool,
    /// The colours the user gave it. The app knows them, this crate does not.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Crumb { pub name: String, pub path: String }
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Folder {
    pub path: String,
    pub name: String,
    /// From the drive down to this folder.
    pub crumbs: Vec<Crumb>,
    pub parent: Option<String>,
    pub items: Vec<Entry>,
    /// More than were sent (20,000 at most).
    pub more: bool,
    pub free: Option<u64>,
    pub writable: bool,
}

pub const RECENTS: &str = "mac_into_pc:recents";
pub const COMPUTER: &str = "mac_into_pc:computer";
pub const TRASH: &str = "mac_into_pc:trash";
/// All programs, from the folder of Windows for them. Either name is understood.
pub const APPS: &str = "mac_into_pc:apps";
/// The folder that everybody on this PC may use.
pub const SHARED: &str = "mac_into_pc:shared";
/// `mac_into_pc:tag:<name>`: the files with this colour. The app lists them.
pub const TAG: &str = "mac_into_pc:tag:";
const APPS_SHELL: &str = "shell:AppsFolder";
const MOST: usize = 20_000;
const RECENT_MOST: usize = 200;
const FIND_TIME: Duration = Duration::from_secs(5);
/// Matches kept while searching, before the newest are picked.
const FIND_KEEP: usize = 20_000;
/// Folders with a name of their own (desktop.ini) that are asked for it in one listing.
const NAMED_MOST: usize = 60;

/// Not a folder of a disk.
pub fn is_special(path: &str) -> bool { path.starts_with("mac_into_pc:") || is_apps(path) }
fn is_apps(path: &str) -> bool { path == APPS || path.eq_ignore_ascii_case(APPS_SHELL) }

/// `path`: a folder, or `mac_into_pc:recents`, `mac_into_pc:computer`, `mac_into_pc:trash`.
pub fn list(path: &str, hidden: bool) -> Result<Folder, String> {
    with_com(|| Some((|| match path {
        RECENTS => Ok(special(path, "Recents", recents())),
        COMPUTER => Ok(special(path, "This PC", computer())),
        TRASH => trash().map(|items| special(path, "Trash", items)),
        p if is_apps(p) => apps().map(|items| special(path, "Applications", items)),
        SHARED => real(&public().ok_or("There is no folder for everybody on this PC.")?, hidden).map(|f| Folder { path: SHARED.into(), name: "Shared".into(), crumbs: vec![Crumb { name: "Shared".into(), path: SHARED.into() }], parent: None, ..f }),
        p if p.starts_with("mac_into_pc:") => Err("There is no such folder.".into()),
        _ => full(path).and_then(|dir| real(&dir, hidden)),
    })()))
    .unwrap_or_else(|| Err("Windows did not answer. Try again.".into()))
}

fn public() -> Option<PathBuf> { places::known(&FOLDERID_Public) }
/// `mac_into_pc:shared` as the folder it is, everything else as it came.
pub fn real_path(path: &str) -> String { if path == SHARED { public().map_or_else(|| path.into(), |p| text(&p)) } else { path.into() } }

/// A list of ours: these files, those that are gone left out. A server that does not answer holds up nobody.
pub fn these(path: &str, name: &str, files: Vec<PathBuf>) -> Folder {
    let items = with_com(|| Some(present(files.into_iter(), &mut Types::default()).filter(|e| !e.path.to_lowercase().contains("\\$recycle.bin\\")).take(MOST).collect())).unwrap_or_default();
    special(path, name, items)
}

fn special(path: &str, name: &str, mut items: Vec<Entry>) -> Folder {
    let more = items.len() > MOST;
    items.truncate(MOST);
    Folder { path: path.into(), name: name.into(), crumbs: vec![Crumb { name: name.into(), path: path.into() }], parent: None, items, more, free: None, writable: false }
}

/// The name of a folder for the title of its window.
pub fn name_of(path: &str) -> String {
    match path {
        RECENTS => "Recents".into(),
        COMPUTER => "This PC".into(),
        TRASH => "Trash".into(),
        p if is_apps(p) => "Applications".into(),
        SHARED => "Shared".into(),
        p if p.starts_with(TAG) => p[TAG.len()..].into(),
        _ => with_com(|| Some(dir_name(&clean(path)))).unwrap_or_else(|| path.into()),
    }
}

/// Backslashes, no \\?\ in front, no backslash at the end except for a drive. Spaces stay: they may belong to the name.
pub fn clean(path: &str) -> PathBuf {
    let mut p = path.replace('/', "\\");
    if let Some(rest) = p.strip_prefix(r"\\?\UNC\") { p = format!(r"\\{rest}"); } else if let Some(rest) = p.strip_prefix(r"\\?\") { p = rest.to_string(); }
    while p.len() > 3 && p.ends_with('\\') { p.pop(); }
    if p.len() == 2 && p.ends_with(':') { p.push('\\'); }
    PathBuf::from(p)
}

/// A whole path from a drive or share down, without "." and ".." and without what only looks like a path.
pub fn full(path: &str) -> Result<PathBuf, String> {
    let p = clean(path);
    let t = text(&p);
    let (below, rest) = match t.strip_prefix(r"\\") {
        Some(share) => (share.split('\\').count() >= 2 && !share.starts_with(['.', '?']), share),
        None => (t.as_bytes().get(..3).is_some_and(|b| b[0].is_ascii_alphabetic() && b[1..] == *b":\\"), t.get(3..).unwrap_or_default()),
    };
    let plain = !rest.contains([':', '\0']) && (rest.is_empty() || rest.split('\\').all(|s| !matches!(s, "" | "." | "..")));
    if below && plain { Ok(p) } else { Err("This is not a whole path.".into()) }
}

/// For the functions of Windows that take the name as it is. Without this they leave dots and spaces at the end of a name away
/// and so come to another file.
pub fn verb(p: &Path) -> PathBuf {
    let t = text(p);
    if t.starts_with(r"\\?\") { return p.to_path_buf(); }
    PathBuf::from(match t.strip_prefix(r"\\") { Some(share) => format!(r"\\?\UNC\{share}"), None => format!(r"\\?\{t}") })
}

/// Windows reads this path as it is written. Everything that goes through the shell needs that.
pub(crate) fn usual(p: &Path) -> bool {
    if text(p).split('\\').any(|s| s.ends_with(['.', ' '])) { return false; }
    let (t, mut b) = (HSTRING::from(p), vec![0u16; p.as_os_str().len() + 300]);
    let n = unsafe { GetFullPathNameW(&t, Some(&mut b), None) } as usize;
    n > 0 && n < b.len() && b[..n] == t[..]
}

/// A folder, or a link to one.
pub fn is_dir(path: &str) -> bool { full(path).is_ok_and(|p| fs::metadata(verb(&p)).is_ok_and(|m| m.is_dir())) }

pub(crate) fn text(p: &Path) -> String { p.to_string_lossy().into_owned() }
/// A share is written without the backslash that its root has.
fn shown_path(p: &Path) -> String { let t = text(p); if t.starts_with(r"\\") { t.trim_end_matches('\\').to_string() } else { t } }

fn real(dir: &Path, hidden: bool) -> Result<Folder, String> {
    let mut entries = fs::read_dir(verb(dir)).map_err(|e| plain(&e, dir))?;
    let (mut items, mut more, mut types, mut named, mut failed) = (Vec::new(), false, Types::default(), 0, false);
    loop {
        // One entry may fail; a drive that went away fails for ever.
        let entry = match entries.next() {
            None => break,
            Some(Ok(e)) => { failed = false; e }
            Some(Err(_)) if !failed => { failed = true; continue; }
            Some(Err(e)) if items.is_empty() => return Err(plain(&e, dir)),
            Some(Err(_)) => break,
        };
        let (name, path) = (entry.file_name().to_string_lossy().into_owned(), dir.join(entry.file_name()));
        // Comes with the listing, the file itself is not touched.
        let Ok(own) = entry.metadata() else { continue };
        if left_out(&name, &own, hidden) { continue; }
        if items.len() == MOST { more = true; break; }
        let mut e = make(&path, &name, &own, &mut types);
        if e.is_dir && named < NAMED_MOST && has_own_name(&own) {
            named += 1;
            e.name = dir_name(&path);
        }
        items.push(e);
    }
    let crumbs = crumbs(dir);
    let parent = match dir.parent() {
        Some(p) => Some(shown_path(p)),
        None => (!text(dir).starts_with(r"\\")).then(|| COMPUTER.to_string()),
    };
    Ok(Folder { path: text(dir), name: crumbs.last().map(|c| c.name.clone()).unwrap_or_default(), crumbs, parent, items, more, free: space(dir).map(|s| s.0), writable: writable(dir) })
}

fn left_out(name: &str, m: &Metadata, hidden: bool) -> bool { name.eq_ignore_ascii_case("desktop.ini") || (!hidden && is_hidden(m)) }

/// Folders that carry only the system mark are ordinary ones with a picture of their own.
fn is_hidden(m: &Metadata) -> bool {
    let a = m.file_attributes();
    a & FILE_ATTRIBUTE_HIDDEN.0 != 0 || (a & FILE_ATTRIBUTE_SYSTEM.0 != 0 && a & FILE_ATTRIBUTE_DIRECTORY.0 == 0)
}
fn is_online_only(m: &Metadata) -> bool {
    m.file_attributes() & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0 | FILE_ATTRIBUTE_OFFLINE.0) != 0
}
/// Unix seconds from the 100 ns since 1601 that Windows counts.
fn unix(filetime: u64) -> u64 { (filetime / 10_000_000).saturating_sub(11_644_473_600) }
/// Created, modified, opened.
pub(crate) fn times(m: &Metadata) -> (u64, u64, u64) { (unix(m.creation_time()), unix(m.last_write_time()), unix(m.last_access_time())) }

/// `own` describes the entry itself; for a link the target counts, when it is there.
fn make(path: &Path, name: &str, own: &Metadata, types: &mut Types) -> Entry {
    let target = own.file_type().is_symlink().then(|| fs::metadata(verb(path)).ok()).flatten();
    let m = target.as_ref().unwrap_or(own);
    let is_dir = m.is_dir() || (target.is_none() && own.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0);
    let (type_name, shown) = if is_dir { ("Folder".to_string(), name.to_string()) } else { types.of(name) };
    let (created, modified, _) = times(m);
    Entry {
        path: text(path),
        name: shown,
        kind: if is_dir { FileKind::Folder } else { kind_by_name(Path::new(name)).unwrap_or(FileKind::Other) },
        type_name,
        is_dir,
        size: (!is_dir).then_some(m.len()),
        modified,
        created,
        hidden: is_hidden(own),
        online_only: is_online_only(own) || is_online_only(m),
        tags: Vec::new(),
    }
}

/// An entry for a path that did not come from a listing.
fn entry(path: &Path, types: &mut Types) -> Option<Entry> {
    let own = fs::symlink_metadata(verb(path)).ok()?;
    Some(make(path, &path.file_name()?.to_string_lossy(), &own, types))
}

/// What Windows calls a type of file, and whether it hides the ending. Asked once for every ending of one listing: the user
/// may change either at any time.
#[derive(Default)]
pub(crate) struct Types(HashMap<String, (String, bool)>);
impl Types {
    /// The type in words, and the name as shown. Needs COM.
    pub(crate) fn of(&mut self, name: &str) -> (String, String) {
        let ending = Path::new(name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        let (words, hides) = self.0.entry(ending).or_insert_with_key(|ending| {
            let probe = if ending.is_empty() { "x".to_string() } else { format!("x.{ending}") };
            let (shown, words) = shell_info(Path::new(&probe), Some(FILE_ATTRIBUTE_NORMAL)).unwrap_or_default();
            let words = if !words.is_empty() { words } else if ending.is_empty() { "File".into() } else { format!("{} file", ending.to_uppercase()) };
            (words, !ending.is_empty() && shown == "x")
        });
        let shown = if *hides { Path::new(name).file_stem().map(|s| s.to_string_lossy().into_owned()) } else { None };
        (words.clone(), shown.unwrap_or_else(|| name.to_string()))
    }
}

/// Name as shown and type in words. With `fake` only the name of the path counts and the disk is not asked.
fn shell_info(path: &Path, fake: Option<FILE_FLAGS_AND_ATTRIBUTES>) -> Option<(String, String)> {
    let mut info = SHFILEINFOW::default();
    let flags = SHGFI_DISPLAYNAME | SHGFI_TYPENAME | if fake.is_some() { SHGFI_USEFILEATTRIBUTES } else { SHGFI_FLAGS(0) };
    let done = unsafe { SHGetFileInfoW(&HSTRING::from(path), fake.unwrap_or(FILE_ATTRIBUTE_NORMAL), Some(&mut info), size_of::<SHFILEINFOW>() as u32, flags) };
    let words = |w: &[u16]| String::from_utf16_lossy(&w[..w.iter().position(|c| *c == 0).unwrap_or(w.len())]);
    (done != 0).then(|| (words(&info.szDisplayName), words(&info.szTypeName)))
}

/// Windows marks a folder with a name of its own (a desktop.ini) as read-only or system.
fn has_own_name(m: &Metadata) -> bool { m.file_attributes() & (FILE_ATTRIBUTE_READONLY.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0 && !is_online_only(m) }

/// "Windows (C:)", "Documents" in the language of the user, or just the name.
pub(crate) fn dir_name(dir: &Path) -> String {
    let Some(name) = dir.file_name() else { return root_name(dir) };
    let own = || {
        if !usual(dir) || !has_own_name(&fs::symlink_metadata(verb(dir)).ok()?) { return None; }
        if Facts::of(&dir.join("desktop.ini")).ok()?.online_only { return None; }
        shell_info(dir, None).map(|(shown, _)| shown).filter(|n| !n.is_empty())
    };
    own().unwrap_or_else(|| name.to_string_lossy().into_owned())
}

fn root_name(root: &Path) -> String {
    match root.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::UNC(server, share) => format!("{} on {}", share.to_string_lossy(), server.to_string_lossy()),
            _ => shell_info(root, None).map(|i| i.0).filter(|n| !n.is_empty()).unwrap_or_else(|| text(root).trim_end_matches('\\').to_string()),
        },
        _ => text(root),
    }
}

pub(crate) fn crumbs(dir: &Path) -> Vec<Crumb> {
    let mut all: Vec<Crumb> = dir.ancestors().filter(|p| !p.as_os_str().is_empty()).map(|p| Crumb { name: dir_name(p), path: shown_path(p) }).collect();
    all.reverse();
    all
}

/// Free for this user, and the whole size.
pub(crate) fn space(dir: &Path) -> Option<(u64, u64)> {
    let mut path = text(if dir.as_os_str().len() < 240 { dir } else { dir.ancestors().last()? });
    if !path.ends_with('\\') { path.push('\\'); }
    let (mut free, mut total) = (0, 0);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(path), Some(&mut free), Some(&mut total), None) }.ok()?;
    Some((free, total))
}

/// Asks for the right to add a file without adding one.
fn writable(dir: &Path) -> bool {
    OpenOptions::new().access_mode(FILE_ADD_FILE.0).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0).open(verb(dir)).is_ok()
}

pub(crate) fn plain(e: &io::Error, path: &Path) -> String {
    let root_gone = || path.ancestors().last().is_some_and(|r| !text(r).starts_with(r"\\") && fs::metadata(r).is_err());
    match e.raw_os_error().unwrap_or(0) {
        2 | 3 if root_gone() => "This drive is not connected.",
        2 | 3 => "This folder is not there any more.",
        5 | 1920 => "You do not have access to this folder.",
        15 => "This drive is not connected.",
        21 | 1005 | 1006 => "This drive is not ready.",
        267 => "This is not a folder.",
        123 | 161 => "This is not the name of a folder.",
        206 => "The path to this folder is too long.",
        86 | 1219 | 1326 | 1327 | 1331 => "This network place asks for a name and a password. Open it in Windows once.",
        51 | 53 | 54 | 55 | 59 | 64 | 65 | 67 | 121 | 1203 | 1222 | 1231 | 1232 | 1236 => "This network place does not answer.",
        362 | 389 | 396 | 404 => "The cloud does not answer. Is its app running?",
        _ => "This folder cannot be shown.",
    }
    .into()
}

// ---------- the special ones ----------
/// Asked over the network, by a share or by a drive with a letter. Does not touch the network.
pub fn is_far(path: &Path) -> bool {
    match path.components().next() {
        Some(Component::Prefix(p)) => match p.kind() {
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
            Prefix::Disk(l) | Prefix::VerbatimDisk(l) => unsafe { GetDriveTypeW(&HSTRING::from(format!("{}:\\", l as char))) == places::REMOTE },
            _ => false,
        },
        _ => false,
    }
}

/// Newest first, every file once. The names are shortcuts that Windows keeps.
fn recents() -> Vec<Entry> {
    let Some(dir) = places::known(&FOLDERID_Recent) else { return Vec::new() };
    let mut links: Vec<(u64, PathBuf)> = fs::read_dir(dir).into_iter().flatten().flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk")))
        .filter_map(|e| Some((e.metadata().ok()?.last_write_time(), e.path())))
        .collect();
    links.sort_by_key(|l| std::cmp::Reverse(l.0));
    newest(links.into_iter().filter_map(|(_, link)| target(&link)), &mut Types::default())
}

fn newest(targets: impl Iterator<Item = PathBuf>, types: &mut Types) -> Vec<Entry> { present(targets, types).filter(|e| !e.is_dir && !e.hidden).take(RECENT_MOST).collect() }

/// Those of these files that are there, each once.
fn present<'a>(targets: impl Iterator<Item = PathBuf> + 'a, types: &'a mut Types) -> impl Iterator<Item = Entry> + 'a {
    let (mut seen, mut far) = (HashSet::new(), HashMap::new());
    targets
        .filter(move |t| seen.insert(text(t).to_lowercase()))
        .filter(move |t| !is_far(t) || t.ancestors().last().is_some_and(|root| *far.entry(root.to_path_buf()).or_insert_with(|| answers(root))))
        .filter_map(|t| entry(&t, types))
}

/// A server that is switched off must not hold up the whole list, and one thread that waits for it is enough.
fn answers(root: &Path) -> bool {
    static ASKED: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
    fn asked() -> MutexGuard<'static, Vec<PathBuf>> { ASKED.lock().unwrap_or_else(|e| e.into_inner()) }
    {
        let mut all = asked();
        if all.iter().any(|r| r == root) { return false; }
        all.push(root.to_path_buf());
    }
    let (tx, rx) = mpsc::channel();
    let share = root.to_path_buf();
    let started = std::thread::Builder::new().name("mac_into_pc share".into()).spawn(move || {
        let there = fs::metadata(&share).is_ok();
        asked().retain(|r| *r != share);
        let _ = tx.send(there);
    });
    if started.is_err() { asked().retain(|r| r != root); return false; }
    rx.recv_timeout(Duration::from_millis(700)).unwrap_or(false)
}

/// Where a shortcut leads. It is not repaired when its target moved.
pub fn target(link: &Path) -> Option<PathBuf> {
    with_com(|| unsafe {
        if !usual(link) || Facts::of(link).ok()?.online_only { return None; }
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shell.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut path = [0u16; 1024];
        shell.GetPath(&mut path, std::ptr::null_mut(), 0).ok()?;
        let path = String::from_utf16_lossy(&path[..path.iter().position(|c| *c == 0)?]);
        (!path.is_empty()).then(|| PathBuf::from(path))
    })
}

fn computer() -> Vec<Entry> {
    places::drives().into_iter().map(|d| Entry {
        type_name: match d.sign.as_str() { "usb" => "Removable drive", "network" => "Network drive", _ => "Drive" }.into(),
        path: d.path, name: d.name, kind: FileKind::Folder, is_dir: true, size: None, modified: 0, created: 0, hidden: false, online_only: false, tags: Vec::new(),
    }).collect()
}

fn words(item: &IShellItem, which: SIGDN) -> Option<String> {
    unsafe {
        let name = item.GetDisplayName(which).ok()?;
        let s = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as *const _));
        s.filter(|s| !s.is_empty())
    }
}

fn inside<T>(folder: &IShellItem, mut each: impl FnMut(&IShellItem) -> Option<T>) -> Result<Vec<T>, String> {
    let all: IEnumShellItems = unsafe { folder.BindToHandler(None, &BHID_EnumItems) }.map_err(|_| "This folder cannot be shown.".to_string())?;
    let mut found = Vec::new();
    loop {
        let (mut some, mut n) = ([const { None }; 16], 0);
        let _ = unsafe { all.Next(&mut some, Some(&mut n)) };
        if n == 0 || found.len() > MOST { return Ok(found); }
        found.extend(some.iter().flatten().filter_map(&mut each));
    }
}

/// The real files under $Recycle.Bin with the names they had.
fn trash() -> Result<Vec<Entry>, String> {
    let bin: IShellItem = unsafe { SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None) }.map_err(|_| "The Trash cannot be shown.".to_string())?;
    let mut types = Types::default();
    inside(&bin, |item| {
        let mut e = entry(&file_path(item)?, &mut types)?;
        if let Some(name) = words(item, SIGDN_NORMALDISPLAY) { e.name = name; }
        e.hidden = false;
        Some(e)
    })
}

fn apps() -> Result<Vec<Entry>, String> {
    let all: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(APPS_SHELL), None) }.map_err(|_| "The applications cannot be shown.".to_string())?;
    inside(&all, |item| Some(Entry {
        path: format!("{APPS_SHELL}\\{}", words(item, SIGDN_PARENTRELATIVEPARSING)?), name: words(item, SIGDN_NORMALDISPLAY)?,
        kind: FileKind::Other, type_name: "Application".into(), is_dir: false, size: None, modified: 0, created: 0, hidden: false, online_only: false, tags: Vec::new(),
    }))
}

// ---------- search ----------
/// Names under `path` that hold `q`, folders included, newest first, `most` at most. `stop` ends it early.
pub fn find(path: &str, q: &str, most: usize, stop: &dyn Fn() -> bool) -> Vec<Entry> {
    let (q, path) = (q.trim().to_lowercase(), &*real_path(path));
    if q.is_empty() || stop() { return Vec::new(); }
    let mut found = if is_special(path) {
        list(path, false).map(|f| f.items).unwrap_or_default().into_iter().filter(|e| e.name.to_lowercase().contains(&q)).collect()
    } else {
        full(path).ok().and_then(|dir| with_com(|| Some(walk(&dir, &q, stop)))).unwrap_or_default()
    };
    found.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    found.truncate(most);
    found
}

/// The folders nearest to the start come first. Links are not followed, and folders that are only in the cloud not opened.
fn walk(start: &Path, q: &str, stop: &dyn Fn() -> bool) -> Vec<Entry> {
    let (until, mut types, mut found) = (Instant::now() + FIND_TIME, Types::default(), Vec::new());
    let mut open = VecDeque::from([start.to_path_buf()]);
    while let Some(dir) = open.pop_front() {
        if stop() || Instant::now() > until { break; }
        for (n, e) in fs::read_dir(verb(&dir)).into_iter().flatten().map_while(Result::ok).enumerate() {
            if (n % 64 == 63 && (stop() || Instant::now() > until)) || found.len() >= FIND_KEEP { return found; }
            let Ok(m) = e.metadata() else { continue };
            let (name, path) = (e.file_name().to_string_lossy().into_owned(), dir.join(e.file_name()));
            if left_out(&name, &m, false) || m.file_type().is_symlink() { continue; }
            if name.to_lowercase().contains(q) { found.push(make(&path, &name, &m, &mut types)); }
            if m.is_dir() && !is_online_only(&m) { open.push_back(path); }
        }
    }
    found
}

// ---------- watching ----------
struct Handle(HANDLE);
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}
impl Drop for Handle {
    fn drop(&mut self) { let _ = unsafe { CloseHandle(self.0) }; }
}

/// Tells when something in the folder changed, at most four times a second. Dropping it ends it.
pub struct Watch { stop: Arc<Handle>, thread: Option<JoinHandle<()>> }
impl Drop for Watch {
    fn drop(&mut self) {
        let _ = unsafe { SetEvent(self.stop.0) };
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}
const PAUSE: Duration = Duration::from_millis(250);

/// None for a place that sends no word of its changes. `changed` must not drop the watch it belongs to.
pub fn watch(path: &str, changed: impl Fn() + Send + 'static) -> Option<Watch> {
    let (dir, deep) = match path {
        RECENTS => (places::known(&FOLDERID_Recent)?, false),
        TRASH => (PathBuf::from(format!("{}\\$Recycle.Bin", std::env::var("SystemDrive").ok()?)), true),
        SHARED => (public()?, false),
        p if is_special(p) => return None,
        p => (full(p).ok()?, false),
    };
    // Others may still rename and delete the folder.
    let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
    let folder = Handle(unsafe { CreateFileW(&HSTRING::from(verb(&dir).as_path()), FILE_LIST_DIRECTORY.0, share, None, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED, None) }.ok()?);
    let told = Handle(unsafe { CreateEventW(None, true, false, None) }.ok()?);
    let stop = Arc::new(Handle(unsafe { CreateEventW(None, true, false, None) }.ok()?));
    let ends = stop.clone();
    let (ready, waits) = mpsc::channel();
    let thread = std::thread::Builder::new().name("mac_into_pc folder".into()).spawn(move || watching(folder, told, &ends, deep, ready, changed)).ok()?;
    let watch = Watch { stop, thread: Some(thread) };
    // Windows keeps changes from the first question on: whoever lists the folder after this misses none.
    waits.recv().ok().map(|()| watch)
}

fn watching(folder: Handle, told: Handle, stop: &Handle, deep: bool, ready: mpsc::Sender<()>, changed: impl Fn()) {
    let what = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_DIR_NAME | FILE_NOTIFY_CHANGE_ATTRIBUTES | FILE_NOTIFY_CHANGE_SIZE | FILE_NOTIFY_CHANGE_LAST_WRITE;
    let mut buffer = vec![0u32; 4096]; // Windows wants it aligned
    let mut last: Option<Instant> = None;
    loop {
        let (mut io, mut n) = (OVERLAPPED { hEvent: told.0, ..Default::default() }, 0);
        if unsafe { ReadDirectoryChangesW(folder.0, buffer.as_mut_ptr().cast(), (buffer.len() * 4) as u32, deep, what, None, Some(&mut io), None) }.is_err() { return; }
        let _ = ready.send(());
        let first = unsafe { WaitForMultipleObjects(&[stop.0, told.0], false, INFINITE) };
        if first.0 != WAIT_OBJECT_0.0 + 1 {
            // `io` and `buffer` belong to Windows until this is over.
            unsafe { let _ = CancelIoEx(folder.0, Some(&io)); let _ = GetOverlappedResult(folder.0, &io, &mut n, true); }
            return;
        }
        // Fails when the folder is gone. Zero bytes mean more changes than fit: that is a change, too.
        if unsafe { GetOverlappedResult(folder.0, &io, &mut n, false) }.is_err() { return; }
        // What happens meanwhile is kept by Windows for the next round.
        let rest = last.map_or(Duration::ZERO, |t| PAUSE.saturating_sub(t.elapsed()));
        if unsafe { WaitForSingleObject(stop.0, rest.as_millis() as u32) } == WAIT_OBJECT_0 { return; }
        last = Some(Instant::now());
        changed();
    }
}

/// A folder of our own for one test, removed at its end.
#[cfg(test)]
pub(crate) struct Temp(pub PathBuf);
#[cfg(test)]
impl Temp {
    pub(crate) fn new() -> Temp {
        use std::sync::atomic::{AtomicU32, Ordering};
        static NEXT: AtomicU32 = AtomicU32::new(0);
        // The long name: %TEMP% may be spelled with short ones, which the shell writes out.
        let temp = clean(&text(&fs::canonicalize(std::env::temp_dir()).unwrap()));
        let path = temp.join(format!("vt-finder-test-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&path).unwrap();
        Temp(path)
    }
    pub(crate) fn file(&self, name: &str, content: &str) -> PathBuf { let p = self.0.join(name); fs::write(&p, content).unwrap(); p }
    pub(crate) fn dir(&self, name: &str) -> PathBuf { let p = self.0.join(name); fs::create_dir(&p).unwrap(); p }
}
#[cfg(test)]
impl Drop for Temp {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
    use windows::Win32::Storage::FileSystem::{GetLogicalDrives, SetFileAttributesW};

    fn mark(p: &Path, a: FILE_FLAGS_AND_ATTRIBUTES) { unsafe { SetFileAttributesW(&HSTRING::from(p), a) }.unwrap(); }
    fn get<'a>(f: &'a Folder, file: &str) -> &'a Entry { f.items.iter().find(|e| e.path.ends_with(&format!("\\{file}"))).unwrap_or_else(|| panic!("{file}")) }

    #[test]
    fn facts_of_a_folder() {
        let t = Temp::new();
        let sub = t.dir("Plans");
        t.file("a.png", "12345");
        t.file("no ending", "");
        t.file("link.lnk", "x");
        t.file("Zahnr\u{E4}der gr\u{F6}\u{DF}er als \u{65E5}\u{672C}\u{8A9E}.txt", "x");
        mark(&t.file("secret.txt", "x"), FILE_ATTRIBUTE_HIDDEN);
        mark(&t.file("system.bin", "x"), FILE_ATTRIBUTE_SYSTEM);
        mark(&t.file("Desktop.ini", "x"), FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM);
        mark(&t.file("cloud.pdf", "x"), FILE_ATTRIBUTE_OFFLINE);
        mark(&sub, FILE_ATTRIBUTE_SYSTEM);
        let f = list(&format!("{}/", text(&t.0)), false).unwrap();
        assert_eq!((f.path.as_str(), f.items.len(), f.more, f.writable), (text(&t.0).as_str(), 6, false, true));
        assert_eq!(f.name, t.0.file_name().unwrap().to_string_lossy());
        assert_eq!(f.parent.as_deref(), Some(text(t.0.parent().unwrap()).as_str()));
        assert!(f.free > Some(0));
        assert_eq!((f.crumbs[0].path.len(), f.crumbs.last().unwrap().path.as_str()), (3, f.path.as_str()));
        assert!(f.crumbs[0].name.contains(&f.crumbs[0].path[..2]), "{}", f.crumbs[0].name);
        let png = get(&f, "a.png");
        assert_eq!((png.kind, png.size, png.is_dir, png.hidden, png.online_only), (FileKind::Image, Some(5), false, false, false));
        assert!(png.name == "a.png" || png.name == "a");
        assert!(!png.type_name.is_empty() && png.modified > 1_700_000_000 && png.created > 1_700_000_000);
        let dir = get(&f, "Plans");
        assert_eq!((dir.kind, dir.type_name.as_str(), dir.size, dir.is_dir), (FileKind::Folder, "Folder", None, true));
        assert_eq!(get(&f, "link.lnk").name, "link");
        assert_eq!(get(&f, "no ending").name, "no ending");
        assert!(get(&f, "cloud.pdf").online_only);
        let all = list(&text(&t.0), true).unwrap();
        assert_eq!(all.items.len(), 8, "desktop.ini never");
        assert!(get(&all, "secret.txt").hidden && get(&all, "system.bin").hidden);
    }

    #[test]
    fn what_cannot_be_shown_is_said_in_a_sentence() {
        let t = Temp::new();
        let file = text(&t.file("a.txt", "x"));
        assert_eq!(list(&file, false).unwrap_err(), "This is not a folder.");
        assert_eq!(list(&text(&t.0.join("gone")), false).unwrap_err(), "This folder is not there any more.");
        assert_eq!(list("mac_into_pc:nothing", false).unwrap_err(), "There is no such folder.");
        for bad in ["", "relative", "C:\\a|b"] { assert!(list(bad, false).unwrap_err().ends_with('.'), "{bad}"); }
        let used = unsafe { GetLogicalDrives() };
        if let Some(free) = (3..26u8).rev().find(|n| used & (1 << n) == 0) {
            let root = format!("{}:\\", (b'A' + free) as char);
            assert_eq!(list(&root, false).unwrap_err(), "This drive is not connected.");
            assert_eq!(list(&format!("{root}a\\b"), false).unwrap_err(), "This drive is not connected.");
        }
        for (code, says) in [(5, "access"), (21, "ready"), (53, "network"), (1326, "password"), (9999, "cannot")] {
            let s = plain(&io::Error::from_raw_os_error(code), Path::new(r"\\server\share"));
            assert!(s.contains(says) && s.len() <= 90 && s.ends_with('.'), "{code}: {s}");
        }
    }

    #[test]
    fn five_thousand_files_are_quick() {
        let t = Temp::new();
        for i in 0..5000 { t.file(&format!("file {i}.{}", ["txt", "png", "pdf", "docx", "zip"][i % 5]), ""); }
        let path = text(&t.0);
        // Other tests and builds run beside this one: the best of three counts.
        let quickest = (0..3).map(|_| {
            let start = Instant::now();
            assert_eq!(list(&path, false).unwrap().items.len(), 5000);
            start.elapsed()
        }).inspect(|d| println!("5,000 files in {d:?}")).min().unwrap();
        assert!(quickest < Duration::from_millis(300), "{quickest:?}");
    }

    #[test]
    fn long_paths_and_shares() {
        let t = Temp::new();
        let mut deep = t.0.clone();
        for _ in 0..8 { deep.push("a folder with quite a long name indeed, more of it"); }
        fs::create_dir_all(&deep).unwrap();
        fs::write(deep.join("deep.txt"), "x").unwrap();
        assert_eq!(list(&text(&deep), false).unwrap().items.len(), 1);
        assert_eq!(clean(r"\\?\C:\a\"), PathBuf::from(r"C:\a"));
        assert_eq!(clean(r"\\?\UNC\server\share\"), PathBuf::from(r"\\server\share"));
        assert_eq!((clean("c:"), clean("C:/Users/")), (PathBuf::from("c:\\"), PathBuf::from("C:\\Users")));
        let c = crumbs(Path::new(r"\\server\share\a"));
        assert_eq!(c[0], Crumb { name: "share on server".into(), path: r"\\server\share".into() });
        assert_eq!(c.len(), 2);
        assert_eq!((verb(Path::new(r"C:\a ")), verb(Path::new(r"\\server\share\a."))), (PathBuf::from(r"\\?\C:\a "), PathBuf::from(r"\\?\UNC\server\share\a.")));
        for good in ["C:\\", "C:\\a b\\.git", "C:\\a. ", r"\\server\share", r"\\server\share\a"] { assert!(full(good).is_ok(), "{good}"); }
        for good in ["C:\\", r"\\server\share\a.b", "C:\\ a\\.git"] { assert!(usual(Path::new(good)), "{good}"); }
        for odd in ["C:\\a.", "C:\\a ", "C:\\a.\\b", "C:\\a \\b", "C:\\a/b"] { assert!(!usual(Path::new(odd)), "{odd}"); }
        assert!(is_far(Path::new(r"\\server\share")) && !is_far(&t.0));
    }

    #[test]
    fn recent_files_once_and_only_those_that_are_there() {
        let t = Temp::new();
        let (a, b, dir) = (t.file("a.txt", "x"), t.file("b.txt", "x"), t.dir("d"));
        let list = with_com(|| Some(newest([a.clone(), t.0.join("gone.txt"), b.clone(), PathBuf::from(text(&a).to_uppercase()), dir].into_iter(), &mut Types::default()))).unwrap();
        assert_eq!(list.iter().map(|e| e.path.clone()).collect::<Vec<_>>(), [text(&a), text(&b)]);
    }

    #[test]
    fn applications_have_names_and_targets() {
        let f = list(APPS, false).unwrap();
        assert!(!f.items.is_empty() && f.name == "Applications" && f.items.iter().all(|e| e.path.starts_with("shell:AppsFolder\\") && !e.name.is_empty()));
        assert_eq!(list(APPS_SHELL, false).unwrap().items.len(), f.items.len());
    }

    #[test]
    fn finding() {
        let t = Temp::new();
        let deep = t.dir("One").join("two plans");
        fs::create_dir(&deep).unwrap();
        fs::write(deep.join("PLAN b.txt"), "x").unwrap();
        t.file("other.txt", "x");
        mark(&t.file("plan hidden.txt", "x"), FILE_ATTRIBUTE_HIDDEN);
        let path = text(&t.0);
        let names = |l: Vec<Entry>| { let mut n: Vec<String> = l.into_iter().map(|e| e.path.rsplit('\\').next().unwrap().into()).collect(); n.sort(); n };
        assert_eq!(names(find(&path, " Plan ", 500, &|| false)), ["PLAN b.txt", "two plans"]);
        assert_eq!(find(&path, "plan", 1, &|| false).len(), 1);
        assert_eq!(find(&path, "plan b", 9, &|| false)[0].path, text(&deep.join("PLAN b.txt")), "the whole path");
        assert!(find(&path, "", 9, &|| false).is_empty() && find(&path, "plan", 9, &|| true).is_empty());
        // Every folder asks whether to go on.
        for i in 0..50 { fs::write(t.dir(&format!("room {i}")).join("plan.txt"), "x").unwrap(); }
        let asked = Cell::new(0);
        let some = find(&path, "plan", 500, &|| { asked.set(asked.get() + 1); asked.get() > 5 });
        assert!(some.len() < 6 && asked.get() == 6, "{} {}", some.len(), asked.get());
    }

    #[test]
    fn a_watch_tells_pauses_and_ends() {
        let t = Temp::new();
        let dir = t.dir("watched");
        let n = Arc::new(AtomicU32::new(0));
        let count = n.clone();
        let w = watch(&text(&dir), move || { count.fetch_add(1, SeqCst); }).unwrap();
        let begun = Instant::now();
        fs::write(dir.join("a"), "x").unwrap();
        while n.load(SeqCst) == 0 && begun.elapsed() < Duration::from_secs(5) { std::thread::sleep(Duration::from_millis(5)); }
        assert!(n.load(SeqCst) >= 1);
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(900) { fs::write(dir.join("b"), format!("{:?}", start.elapsed())).unwrap(); std::thread::sleep(Duration::from_millis(5)); }
        // On a busy PC one of these files may take long, so the time that really went by counts.
        let told = n.load(SeqCst);
        let most = (begun.elapsed().as_millis() / PAUSE.as_millis()) as u32 + 2;
        assert!((2..=most).contains(&told), "{told}, at most {most}");
        let start = Instant::now();
        drop(w);
        assert!(start.elapsed() < Duration::from_millis(200), "{:?}", start.elapsed());
        let told = n.load(SeqCst);
        fs::write(dir.join("c"), "x").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(n.load(SeqCst), told);
        // The folder may go while it is watched.
        let w = watch(&text(&dir), || {}).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        let until = Instant::now() + Duration::from_secs(5);
        while !w.thread.as_ref().unwrap().is_finished() && Instant::now() < until { std::thread::sleep(Duration::from_millis(5)); }
        assert!(w.thread.as_ref().unwrap().is_finished() && !dir.exists());
        assert!(watch(&text(&dir), || {}).is_none() && watch(COMPUTER, || {}).is_none());
    }
}
