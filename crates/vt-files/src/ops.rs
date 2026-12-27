//! What the Finder does with files. Everything goes through the Windows shell: it asks before it overwrites, shows progress,
//! puts things into the Recycle Bin and can undo. Our own windows may take over the asking and the showing (`Talk`).
//!
//! A test build has no way to the real bin and the real clipboard: `to_bin` and `clip` are other functions there.
use crate::com::with_com;
use crate::explorer::file_path;
use crate::folder::{clean, dir_name, full, space, text, times, usual, verb, Types};
use crate::places::is_ejectable;
use crate::preview::{header_size, kind_by_name, read_head, Facts, PICTURE_HEAD};
use crate::FileKind;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::hash::{Hash, Hasher};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use windows::core::{Interface, GUID, HRESULT, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{COLORREF, E_FAIL, E_NOINTERFACE, HANDLE, HWND, LPARAM, POINT, S_OK, SIZE};
use windows::Win32::Storage::FileSystem::{
    FileIdInfo, GetCompressedFileSizeW, GetDiskFreeSpaceW, GetFileInformationByHandle, GetFileInformationByHandleEx, GetLongPathNameW, MoveFileExW, BY_HANDLE_FILE_INFORMATION,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_READONLY, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_READ_ATTRIBUTES, MOVE_FILE_FLAGS,
};
use windows::Win32::System::Com::{CoCreateInstance, IDataObject, IPersistFile, CLSCTX_ALL, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};
use windows::Win32::System::Ole::{IDropSource, OleInitialize, OleUninitialize, DROPEFFECT_COPY, DROPEFFECT_LINK, DROPEFFECT_MOVE};
use windows::Win32::System::Threading::CREATE_NEW_CONSOLE;
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::Graphics::Gdi::{CreateDIBSection, DeleteObject, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS};
use windows::Win32::UI::Shell::{
    CLSID_DragDropHelper, IDragSourceHelper, SHDRAGIMAGE,
    AssocQueryStringW, BHID_DataObject, FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Vtbl, IShellItem, IShellLinkW, ILFree,
    SHCreateItemFromParsingName, SHCreateItemFromRelativeName, SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SHEmptyRecycleBinW, SHMultiFileProperties, SHObjectProperties, SHOpenWithDialog,
    SHGetIDListFromObject, SHQueryRecycleBinW, ShellExecuteExW, ShellLink, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_NOTRUNCATE, ASSOCSTR_FRIENDLYAPPNAME,
    COPYENGINE_E_USER_CANCELLED, COPYENGINE_S_USER_IGNORED, FILEOPERATION_FLAGS, FOF_ALLOWUNDO, FOF_NOCONFIRMMKDIR, FOF_SILENT, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, SHOP_FILEPATH,
    SHQUERYRBINFO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EnumWindows, GetWindow, IsWindowVisible, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, GW_OWNER, MSG, PM_REMOVE, QS_ALLINPUT,
    SW_SHOWNORMAL,
};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum What { Open, Copy, Move, Trash, Rename, NewFolder, Duplicate, ClipCopy, ClipCut, ClipPaste, Undo, Properties, Compress, Shortcut, Terminal, PutBack, EmptyTrash, Eject, OpenWith,
    /// Moved on its own drive and copied to another; the name "copy" or "move" decides for all.
    Drop,
    /// The user saw the whole name, so its ending is what he typed: Get Info.
    RenameWhole,
}

pub(crate) const GONE: &str = "This item is not there any more.";
const NO_ANSWER: &str = "Windows did not answer. Try again.";
const FAILED: &str = "Windows could not do this.";
const ODD: &str = "Windows cannot tell this name from another one, so nothing was done.";
const OTHER: &str = "Windows would take another item here, so nothing was done.";
const CHANGED: &str = "It was changed since, so nothing was undone.";
const TAKEN: &str = "There is something else at the old place now, so nothing was undone.";
const ODD_INSIDE: &str = "A name in there ends in a space or a dot. Rename it first.";
const NAMED: &str = "There is an item with this name already.";
const NO_FOLDER: &str = "Choose a folder first.";

static HISTORY: History = History(Mutex::new(Vec::new()));

/// What our own windows say and ask while files are copied and moved. What is not answered here Windows shows and asks itself.
pub trait Talk: Send + Sync {
    /// Our window can show how far a job is, so Windows shows none.
    fn shows(&self) -> bool { false }
    fn begins(&self, _task: Task) {}
    /// So much of the work is done, in the units of Windows.
    fn goes(&self, _done: u32, _of: u32) {}
    /// Windows takes this file now.
    fn at(&self, _file: &Path) {}
    fn ends(&self) {}
    /// The user wants no more: the file under way is finished and none begun after it.
    fn stops(&self) -> bool { false }
    /// A name is taken. None: nobody could be asked, so Windows asks.
    fn taken(&self, _clash: &Clash) -> Option<Choice> { None }
    /// An item has another path now, or none any more. `copy`: it is one more, the old one stays.
    fn went(&self, _was: &Path, _now: Option<&Path>, _copy: bool) {}
}
/// `verb`: "copied", "moved", "copied or moved", "put back".
#[derive(Debug, Clone, PartialEq)]
pub struct Task { pub verb: &'static str, pub paths: Vec<PathBuf>, pub to: Option<PathBuf> }
/// `from` shall go where `there` is already. `newer`: than that one; None when it is as old, or a folder. `more`: other names are taken as well.
#[derive(Debug, Clone, PartialEq)]
pub struct Clash { pub from: PathBuf, pub there: PathBuf, pub is_dir: bool, pub there_is_dir: bool, pub newer: Option<bool>, pub moves: bool, pub more: bool }
/// `all`: also for every other name that is taken in this job.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Choice { pub how: How, pub all: bool }
/// `Both`: the new one gets a free name. `Replace`: the old one goes into the bin. `Merge`: two folders become one. `Stop`: nothing is done at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum How { Both, Replace, Merge, Stop }

/// Who wants it: the window that owns whatever Windows asks, and our own windows.
#[derive(Clone, Copy, Default)]
struct Who<'a> { window: Option<HWND>, talk: Option<&'a Arc<dyn Talk>> }

/// `hwnd`: the Finder window, owner of whatever Windows asks. Returns the paths that are new or changed, for the selection.
/// The error is empty when the user said no to a question, also when a part was done before that.
pub fn act(hwnd: i64, what: What, paths: &[String], to: Option<&str>, name: Option<&str>) -> Result<Vec<String>, String> {
    act_with(&HISTORY, None, hwnd, what, paths, to, name)
}
/// The same with our own windows.
pub fn act_told(talk: &Arc<dyn Talk>, hwnd: i64, what: What, paths: &[String], to: Option<&str>, name: Option<&str>) -> Result<Vec<String>, String> {
    act_with(&HISTORY, Some(talk), hwnd, what, paths, to, name)
}

fn act_with(history: &History, talk: Option<&Arc<dyn Talk>>, hwnd: i64, what: What, paths: &[String], to: Option<&str>, name: Option<&str>) -> Result<Vec<String>, String> {
    let who = Who { window: (hwnd != 0).then_some(HWND(hwnd as *mut c_void)), talk };
    with_com(|| Some(run(history, who, what, paths, to, name))).unwrap_or_else(|| Err(NO_ANSWER.into())).map(|new| new.iter().map(|p| text(p)).collect())
}

/// Whether everything this needs is there and can be told from its neighbours. Touches the disk and changes nothing, so it can
/// be asked with a time limit before `act`. `alive` is called after every step: with many files only a standstill is an end.
pub fn check(what: What, paths: &[String], to: Option<&str>, alive: &dyn Fn()) -> Result<(), String> {
    let known = |p: &str| { let r = exact(p).and_then(|p| there(&p)); alive(); r };
    paths.iter().filter(|p| !is_app(p)).try_for_each(|p| known(p))?;
    if let Some(t) = to { known(t)?; }
    if what == What::ClipPaste { dropped_paths(&clip::take(None)?.0).iter().try_for_each(|p| known(&text(p)))?; }
    // Only whether it answers: what stands in the way of an Undo is said by `act`, which then also forgets the step.
    if what == What::Undo { let last = lock(&HISTORY.0).last().cloned(); if let Some(did) = last { let _ = did.ready(alive); } }
    Ok(())
}

/// Everything the next Undo would touch.
pub fn undo_paths() -> Vec<String> { lock(&HISTORY.0).last().map(|d| d.back_and_forth().iter().flat_map(|(was, s)| [text(was), text(&s.path)]).chain(d.made.iter().map(|s| text(&s.path))).collect()).unwrap_or_default() }

/// A program from the Applications: no path of a disk.
fn is_app(raw: &str) -> bool { raw.get(..17).is_some_and(|s| s.eq_ignore_ascii_case("shell:AppsFolder\\")) }

fn run(history: &History, who: Who, what: What, given: &[String], to: Option<&str>, name: Option<&str>) -> Result<Vec<PathBuf>, String> {
    let (nothing, owner) = (|r: Result<(), String>| r.map(|()| Vec::new()), who.window);
    if what == What::Undo { return history.undo(who); }
    if what == What::EmptyTrash { return nothing(empty(owner)); }
    if what == What::Open {
        if given.is_empty() { return Err("Nothing is chosen.".into()); }
        return nothing(given.iter().try_for_each(|raw| open(owner, raw)));
    }
    let paths: Vec<PathBuf> = given.iter().map(|p| exact(p)).collect::<Result<_, _>>()?;
    let to = to.map(exact).transpose()?;
    paths.iter().chain(&to).try_for_each(|p| there(p))?;
    if paths.is_empty() && !matches!(what, What::NewFolder | What::ClipPaste | What::Terminal | What::Properties) { return Err("Nothing is chosen.".into()); }
    // Where something new goes: the folder that was named, or the one of the first item.
    let place = || to.clone().or_else(|| paths.first().and_then(|p| p.parent()).map(Path::to_path_buf)).ok_or(NO_FOLDER);
    match what {
        What::Copy | What::Move => send(history, who, &paths, Some(&place()?), &|_| what == What::Move),
        What::Drop => {
            let dir = to.as_deref().ok_or(NO_FOLDER)?;
            let force = match name.unwrap_or_default() { "" => None, "copy" => Some(false), "move" => Some(true), _ => return Err("Files can only be copied or moved here.".into()) };
            send(history, who, &paths, Some(dir), &|p| force.unwrap_or_else(|| stays(p, dir)))
        }
        What::Duplicate => send(history, who, &paths, None, &|_| false),
        What::Trash => {
            if paths.iter().any(|p| p.parent().is_none()) { return Err("A drive cannot be put into the Trash.".into()); }
            if paths.iter().any(|p| in_bin(p)) { return Err("This is in the Trash already.".into()); }
            let ran = to_bin(who, &outer(&paths), &[])?;
            let binned: Vec<_> = ran.done.iter().filter_map(|d| Some((d.was.clone()?, d.stamp.clone().filter(|s| in_bin(&s.path))?))).collect();
            let lost = binned.is_empty() && !ran.done.is_empty();
            finish(history, Did { binned, lost, ..Did::default() }, Vec::new(), ran.word)
        }
        What::Rename | What::RenameWhole => rename(history, who, &paths[0], name.unwrap_or_default(), what == What::RenameWhole),
        What::NewFolder => {
            let dir = place()?;
            let wanted = match name { Some(n) => good_name(n)?, None => "New Folder".into() };
            let mut job = Job::new(who, FILEOPERATION_FLAGS(0), "made")?;
            let new = free_name(&dir, &wanted, true, &mut HashSet::new());
            unsafe { job.op.NewItem(&opened(&dir)?, FILE_ATTRIBUTE_DIRECTORY.0, &HSTRING::from(new), PCWSTR::null(), None::<&IFileOperationProgressSink>) }.map_err(|e| sentence(e.code()))?;
            job.count += 1;
            let ran = job.go();
            made(history, ran.done.into_iter().filter_map(|d| Some((d.now?, d.stamp))).collect(), ran.word)
        }
        What::ClipCopy | What::ClipCut => nothing(clip::put(owner, &drop_bytes(&paths), what == What::ClipCut)),
        What::ClipPaste => {
            let dir = to.as_deref().ok_or(NO_FOLDER)?;
            let (bytes, cut, turn) = clip::take(owner)?;
            let paths: Vec<PathBuf> = dropped_paths(&bytes).iter().map(|p| exact(&text(p))).collect::<Result<_, _>>()?;
            if paths.is_empty() { return Err("There are no files to paste.".into()); }
            paths.iter().try_for_each(|p| there(p))?;
            let new = send(history, who, &paths, Some(dir), &|_| cut)?;
            if cut { clip::clear(owner, turn); } // what was cut can be put down once
            Ok(new)
        }
        What::Compress => made(history, vec![compress(&paths, &place()?)?], None),
        What::Shortcut => {
            let (dir, mut taken, mut new, mut word) = (place()?, HashSet::new(), Vec::new(), None);
            for p in &paths { match shortcut(p, &dir, &mut taken) { Ok(l) => { let s = stamp(&l, true, &|| {}); new.push((l, s)); } Err(e) => { word = Some(e); break; } } }
            made(history, new, word)
        }
        What::PutBack => put_back(history, who, &paths),
        What::Terminal => nothing(terminal(paths.first().or(to.as_ref()).ok_or(NO_FOLDER)?)),
        What::Eject => nothing(paths.iter().try_for_each(|p| eject(p))),
        What::Properties => nothing(properties(owner, if paths.is_empty() { vec![place()?] } else { paths })),
        What::OpenWith => {
            let file = HSTRING::from(paths[0].as_path());
            let ask = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC };
            nothing(unsafe { SHOpenWithDialog(owner, &ask) }.map_err(|e| sentence(e.code())))
        }
        What::Open | What::Undo | What::EmptyTrash => Err(NO_ANSWER.into()), // done above
    }
}

/// The history first: what was done can be taken back, also when the rest was stopped.
fn finish(history: &History, did: Did, new: Vec<PathBuf>, word: Option<String>) -> Result<Vec<PathBuf>, String> {
    history.add(did);
    word.map_or(Ok(new), Err)
}
fn made(history: &History, new: Vec<(PathBuf, Option<Stamp>)>, word: Option<String>) -> Result<Vec<PathBuf>, String> {
    let (new, stamps): (Vec<_>, Vec<_>) = new.into_iter().unzip();
    finish(history, Did { made: stamps.into_iter().flatten().collect(), ..Did::default() }, new, word)
}

/// What Windows answers, in words. The numbers from 0x8027 are those of its copying. Nothing when the user said no: he knows.
pub(crate) fn sentence(e: HRESULT) -> String {
    match e.0 as u32 {
        0x8007_04C7 | 0x8027_0000 | 0x8000_4004 => "",
        0x8007_0005 | 0x8007_0013 | 0x8027_0021 | 0x8027_0022 | 0x8027_003F => "You do not have the right to do this here.",
        0x8007_0070 | 0x8007_0027 | 0x8027_0032 | 0x8027_0033 => "There is not enough room on this drive.",
        0x8007_0020 | 0x8007_0021 | 0x8027_0027 | 0x8027_0028 => "Another program is using this item. Close it there and try again.",
        0x8007_0002 | 0x8007_0003 => GONE,
        0x8007_0050 | 0x8007_00B7 | 0x8027_0029..=0x8027_002C => NAMED,
        0x8007_00CE => "This path is too long for Windows.",
        0x8007_0483 => "There is no program for this kind of file.",
        _ => FAILED,
    }
    .into()
}

// ---------- which file it is ----------
/// The number a file keeps while it is renamed, changed and moved on its drive.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Id { volume: u64, file: u128 }

/// `follow`: of the target when this is a link. None when it is gone, or on a drive without such numbers.
fn id(p: &Path, follow: bool) -> Option<Id> {
    let link = if follow { 0 } else { FILE_FLAG_OPEN_REPARSE_POINT.0 };
    let f = OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | link).open(verb(p)).ok()?;
    let h = HANDLE(f.as_raw_handle());
    let (mut new, mut old) = (FILE_ID_INFO::default(), BY_HANDLE_FILE_INFORMATION::default());
    let found = if unsafe { GetFileInformationByHandleEx(h, FileIdInfo, (&raw mut new).cast(), size_of::<FILE_ID_INFO>() as u32) }.is_ok() {
        Id { volume: new.VolumeSerialNumber, file: u128::from_le_bytes(new.FileId.Identifier) }
    } else {
        unsafe { GetFileInformationByHandle(h, &mut old) }.ok()?;
        Id { volume: old.dwVolumeSerialNumber.into(), file: (u128::from(old.nFileIndexHigh) << 32) | u128::from(old.nFileIndexLow) }
    };
    #[cfg(test)]
    let found = tests::as_other_drive(p, found);
    (found.file != 0 && found.file != u128::MAX).then_some(found)
}

/// Written out: a short name (PROGRA~1) becomes the real one. Else the path as it is.
fn long(p: &Path) -> PathBuf {
    let from = HSTRING::from(verb(p).as_path());
    let mut b = vec![0u16; 512];
    for _ in 0..2 {
        let n = unsafe { GetLongPathNameW(&from, Some(&mut b)) } as usize;
        if n == 0 { break; }
        if n < b.len() { return clean(&String::from_utf16_lossy(&b[..n])); }
        b.resize(n + 1, 0);
    }
    p.to_path_buf()
}

/// The path of exactly the item that was listed. Windows leaves dots and spaces at the end of a name away: asked for
/// "report.txt " it takes "report.txt". Names it would read differently are refused.
fn exact(raw: &str) -> Result<PathBuf, String> {
    let p = long(&full(raw)?);
    if usual(&p) { Ok(p) } else { Err(ODD.into()) }
}
fn is_there(p: &Path) -> bool { fs::symlink_metadata(verb(p)).is_ok() }
fn there(p: &Path) -> Result<(), String> { if is_there(p) { Ok(()) } else { Err(GONE.into()) } }
fn is_dir(p: &Path) -> bool { fs::symlink_metadata(verb(p)).is_ok_and(|m| m.is_dir()) }
fn low(p: &Path) -> String { text(p).to_lowercase() }
fn same(a: &Path, b: &Path) -> bool { low(a) == low(b) }
/// Also when one of them leads through a link.
fn same_place(a: &Path, b: &Path) -> bool { same(a, b) || id(a, true).is_some_and(|i| id(b, true) == Some(i)) }

/// Whether an item stays on its drive when it goes into this folder: then it is moved, else copied.
fn stays(p: &Path, dir: &Path) -> bool {
    let root = |p: &Path| p.ancestors().last().map(low);
    match (p.parent().and_then(|own| id(own, true)), id(dir, true)) { (Some(a), Some(b)) => a.volume == b.volume, _ => root(p) == root(dir) }
}

/// Windows copies it and then deletes the old one. Also by a share of this PC, though that is the same drive.
fn crosses(p: &Path, dir: &Path) -> bool {
    let root = |p: &Path| p.ancestors().last().map(|r| low(r).trim_end_matches('\\').to_string());
    !stays(p, dir) || root(p) != root(dir)
}
/// Such names are lost on the way: Windows copies the neighbour instead and then deletes both.
fn no_odd_names(p: &Path, dir: &Path) -> Result<(), String> {
    if !is_dir(p) || !crosses(p, dir) { return Ok(()); }
    let mut open = vec![p.to_path_buf()];
    while let Some(dir) = open.pop() {
        for e in fs::read_dir(verb(&dir)).map_err(|_| "You do not have access to a folder in there.")?.flatten() {
            if e.file_name().to_string_lossy().ends_with(['.', ' ']) { return Err(ODD_INSIDE.into()); }
            if e.file_type().is_ok_and(|t| t.is_dir()) { open.push(dir.join(e.file_name())); }
        }
    }
    Ok(())
}

/// The item for the shell, after a look at what the shell really took.
fn opened(path: &Path) -> Result<IShellItem, String> { looked_at(path, || unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }) }
fn looked_at(path: &Path, open: impl FnOnce() -> windows::core::Result<IShellItem>) -> Result<IShellItem, String> {
    if !usual(path) { return Err(ODD.into()); }
    there(path)?;
    let item = open().map_err(|e| sentence(e.code()))?;
    let took = file_path(&item).map(|p| long(&clean(&text(&p)))).ok_or(OTHER)?;
    if !same(&took, path) || matches!((id(&took, false), id(path, false)), (Some(a), Some(b)) if a != b) { return Err(OTHER.into()); }
    Ok(item)
}

/// Opens many items: each folder once and its items from there. From the desktop down every time would take minutes for thousands.
#[derive(Default)]
struct Opener(HashMap<PathBuf, IShellItem>);
impl Opener {
    fn dir(&mut self, path: &Path) -> Result<IShellItem, String> {
        if let Some(d) = self.0.get(path) { return Ok(d.clone()); }
        let d = opened(path)?;
        self.0.insert(path.to_path_buf(), d.clone());
        Ok(d)
    }
    fn item(&mut self, path: &Path) -> Result<IShellItem, String> {
        let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else { return opened(path) };
        let dir = self.dir(dir)?;
        looked_at(path, || unsafe { SHCreateItemFromRelativeName(&dir, &HSTRING::from(name), None) })
    }
}

/// Without what lies in another one of them: it goes along.
fn outer(paths: &[PathBuf]) -> Vec<PathBuf> {
    let all: HashSet<String> = paths.iter().map(|p| low(p)).collect();
    let mut seen = HashSet::new();
    paths.iter().filter(|p| !p.ancestors().skip(1).any(|a| all.contains(&low(a))) && seen.insert(low(p))).cloned().collect()
}

/// What an item was like when we made or moved it.
#[derive(Debug, Clone, PartialEq)]
struct Stamp { path: PathBuf, id: Option<Id>, size: u64, modified: u64, inside: Inside }
/// `Doubt`: it was not what we made any more when the job ended.
#[derive(Debug, Clone, PartialEq)]
enum Inside { NotAsked, Tree(usize, u64), TooMuch, Doubt }
const TREE_MOST: usize = 20_000;

/// `deep`: with everything in the folder.
fn stamp(path: &Path, deep: bool, alive: &dyn Fn()) -> Option<Stamp> {
    let m = fs::symlink_metadata(verb(path)).ok()?;
    // The time of a folder changes with its content, and that is looked at itself.
    let (size, modified) = if m.is_dir() { (0, 0) } else { (m.len(), m.last_write_time()) };
    let inside = if m.is_dir() && deep { content(path, alive).map_or(Inside::TooMuch, |c| hashed(&c)) } else { Inside::NotAsked };
    alive();
    Some(Stamp { path: path.to_path_buf(), id: id(path, false), size, modified, inside })
}

/// Name, size and time of everything in a folder, or of one file. None when that is too much or not all of it can be seen.
type Content = Vec<(String, u64, u64)>;
fn content(path: &Path, alive: &dyn Fn()) -> Option<Content> {
    let m = fs::symlink_metadata(verb(path)).ok()?;
    if !m.is_dir() { return Some(vec![(String::new(), m.len(), m.last_write_time())]); }
    let (mut all, mut open) = (Vec::new(), vec![(String::new(), path.to_path_buf())]);
    while let Some((at, dir)) = open.pop() {
        for e in fs::read_dir(verb(&dir)).ok()? {
            let e = e.ok()?;
            let (name, path) = (format!("{at}\\{}", e.file_name().to_string_lossy()), dir.join(e.file_name()));
            let m = fs::symlink_metadata(verb(&path)).ok()?; // the listing may lag behind for a file that is open
            all.push(if m.is_dir() { (name.clone(), u64::MAX, 0) } else { (name.clone(), m.len(), m.last_write_time()) });
            alive();
            if all.len() > TREE_MOST { return None; }
            if m.is_dir() { open.push((name, path)); }
        }
    }
    all.sort();
    Some(all)
}
fn hashed(c: &Content) -> Inside {
    let mut hash = std::hash::DefaultHasher::new();
    c.hash(&mut hash);
    Inside::Tree(c.len(), hash.finish())
}
/// A copy keeps the times of what it was made from. Sticks round them: up to 2 seconds.
fn alike(from: &Content, copy: &Content) -> bool {
    let coarse = copy.iter().all(|c| c.2 % 100_000 == 0);
    from.len() == copy.len() && from.iter().zip(copy).all(|(a, b)| a.0 == b.0 && a.1 == b.1 && (a.2 == b.2 || (coarse && a.2.abs_diff(b.2) < 20_000_000)))
}

/// Of the first content what the second has, too.
fn part(all: &Content, some: &Content) -> Content {
    let names: HashSet<&str> = some.iter().map(|c| c.0.as_str()).collect();
    all.iter().filter(|c| names.contains(c.0.as_str())).cloned().collect()
}

impl Stamp {
    /// Still the same file, changed or not.
    fn itself(&self) -> bool {
        match (self.id, id(&self.path, false)) { (Some(a), Some(b)) => a == b, _ => stamp(&self.path, false, &|| {}).is_some_and(|s| (s.size, s.modified) == (self.size, self.modified)) }
    }
    /// The same file as it was then.
    fn untouched(&self, alive: &dyn Fn()) -> Result<(), String> {
        if self.inside == Inside::TooMuch { return Err("This folder is too full to be sure, so nothing was undone.".into()); }
        if self.inside != Inside::Doubt && stamp(&self.path, self.inside != Inside::NotAsked, alive).as_ref() == Some(self) { Ok(()) } else { Err(CHANGED.into()) }
    }
}

// ---------- one job for the shell ----------
/// What became of one item: where it was (nothing for a new folder), where it is now, and how it went. The stamp is made the
/// moment Windows reports it: a long job may still run while the user works with its first files.
#[derive(Debug, Clone)]
struct Done { was: Option<PathBuf>, now: Option<PathBuf>, stamp: Option<Stamp>, how: HRESULT }

/// What was done, and a word when that is not all: what went wrong, or nothing when the user wanted it so.
/// `refused`: changed since its stamp, left alone. `heard`: every item that had its turn.
#[derive(Default)]
/// `short`: it was stopped, or not everything in a folder could be done.
struct Ran { done: Vec<Done>, refused: Vec<PathBuf>, heard: HashSet<PathBuf>, word: Option<String>, short: bool }

/// What an Undo relies on, looked at again right before Windows takes the item. `to`: where it goes back to.
struct Expected { stamp: Stamp, to: Option<PathBuf> }
impl Expected {
    fn holds(&self) -> bool { match &self.to { Some(to) => self.stamp.itself() && !is_taken(to, &self.stamp.path), None => self.stamp.untouched(&|| {}).is_ok() } }
}

/// What the listener hears. Windows also tells about everything inside a folder, and writes long paths with short names: an item
/// is recognised before it goes, while its name can still be looked up.
#[derive(Default)]
struct Log { asked: Vec<PathBuf>, index: HashMap<String, usize>, leaves: HashSet<PathBuf>, seen: HashMap<PathBuf, usize>, heard: HashSet<usize>, done: Vec<Done>, lost_inside: bool,
    /// To be compared at the end, and what they were like at the start.
    deep: HashSet<usize>, source: HashMap<PathBuf, Option<Content>>,
    expected: HashMap<usize, Expected>, refused: HashSet<usize>,
    /// The user stopped the job in one of our windows, and something was still to be done.
    cut: bool }
impl Log {
    fn find(&self, p: &Path) -> Option<usize> { self.index.get(&low(p)).copied() }
}

/// `verb`: "copied", for the word about those that could not be.
/// `deep`: also what leaves is compared, not only copies.
/// `shown`: our window shows it, and the folder it goes to when there is only one.
struct Job { op: IFileOperation, items: Opener, log: Arc<Mutex<Log>>, count: usize, verb: &'static str, deep: bool, flags: FILEOPERATION_FLAGS, talk: Option<Arc<dyn Talk>>, shown: Option<Option<PathBuf>> }
impl Job {
    fn new(who: Who, more: FILEOPERATION_FLAGS, verb: &'static str) -> Result<Job, String> {
        let say = |e: windows::core::Error| sentence(e.code());
        let op: IFileOperation = unsafe { CoCreateInstance(&FileOperation, None, CLSCTX_ALL) }.map_err(say)?;
        let log = Arc::new(Mutex::new(Log::default()));
        // Tests open no window: they get an error instead.
        let quiet = if cfg!(test) { windows::Win32::UI::Shell::FOF_NO_UI } else { FILEOPERATION_FLAGS(0) };
        let (flags, talk) = (FOF_ALLOWUNDO | FOF_NOCONFIRMMKDIR | quiet | more, who.talk.cloned());
        unsafe {
            op.SetOperationFlags(flags).map_err(say)?;
            if let Some(h) = who.window { op.SetOwnerWindow(h).map_err(say)?; }
            op.Advise(&sink(log.clone(), talk.clone())).map_err(say)?;
        }
        Ok(Job { op, items: Opener::default(), log, count: 0, verb, deep: false, flags, talk, shown: None })
    }
    fn asked(&mut self, from: &Path, leaves: bool) {
        self.count += 1;
        let mut log = lock(&self.log);
        let at = log.asked.len();
        log.index.insert(low(from), at);
        log.asked.push(from.to_path_buf());
        if leaves { log.leaves.insert(from.to_path_buf()); }
        if !leaves || self.deep { log.deep.insert(at); }
    }
    /// About the item that was asked for last.
    fn expect(&self, stamp: &Stamp, to: Option<&Path>) {
        let mut log = lock(&self.log);
        if let Some(at) = log.asked.len().checked_sub(1) { log.expected.insert(at, Expected { stamp: stamp.clone(), to: to.map(Path::to_path_buf) }); }
    }
    /// The name is always given: left to itself, Windows takes spaces at its start away.
    fn send(&mut self, from: &Path, dir: &Path, name: &str, moves: bool) -> Result<(), String> {
        let (what, to, name, none) = (self.items.item(from)?, self.items.dir(dir)?, HSTRING::from(name), None::<&IFileOperationProgressSink>);
        unsafe { if moves { self.op.MoveItem(&what, &to, &name, none) } else { self.op.CopyItem(&what, &to, &name, none) } }.map_err(|e| sentence(e.code()))?;
        self.asked(from, moves);
        Ok(())
    }
    /// To exactly this path. Windows moves nothing inside one folder, it renames there.
    fn put(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        let (Some(dir), Some(name)) = (to.parent(), to.file_name().map(|n| n.to_string_lossy())) else { return Err(GONE.into()) };
        if !from.parent().is_some_and(|p| same(p, dir)) { return self.send(from, dir, &name, true); }
        unsafe { self.op.RenameItem(&self.items.item(from)?, &HSTRING::from(&*name), None::<&IFileOperationProgressSink>) }.map_err(|e| sentence(e.code()))?;
        self.asked(from, true);
        Ok(())
    }
    fn go(self) -> Ran {
        if self.count == 0 { return Ran::default(); }
        let shown = self.talk.as_ref().filter(|_| self.shown.is_some());
        if let (Some(t), Some(to)) = (shown, &self.shown) {
            // Only the window with the bar goes: what Windows has to ask it still asks.
            if t.shows() { let _ = unsafe { self.op.SetOperationFlags(self.flags | FOF_SILENT) }; }
            t.begins(Task { verb: self.verb, paths: lock(&self.log).asked.clone(), to: to.clone() });
        }
        let ran = unsafe { self.op.PerformOperations() }.err().map(|e| sentence(e.code()));
        if let Some(t) = shown { t.ends(); }
        let log = std::mem::take(&mut *lock(&self.log));
        // In a test there is nobody who could say no: there it only means that something failed.
        let stopped = log.cut || (unsafe { self.op.GetAnyOperationsAborted() }.is_ok_and(|b| b.as_bool()) && !cfg!(test));
        let refused: Vec<PathBuf> = log.refused.iter().map(|i| log.asked[*i].clone()).collect();
        // One that is refused ends the job for all behind it. They get another one.
        let silent = if refused.is_empty() { log.asked.len() - log.heard.len() } else { 0 };
        // A file that was to leave and is still there has not left, whatever Windows calls that.
        let still = |d: &Done| d.how.is_ok() && d.was.as_ref().is_some_and(|w| log.leaves.contains(w) && !is_dir(w) && is_there(w) && !d.now.as_ref().is_some_and(|n| same(n, w)));
        let (skipped, rest): (Vec<Done>, Vec<Done>) = log.done.iter().cloned().partition(|d| d.how == COPYENGINE_S_USER_IGNORED || still(d));
        let (mut done, bad): (Vec<Done>, Vec<Done>) = rest.into_iter().partition(|d| d.how.is_ok());
        for d in &mut done { sure(d, &log); }
        if let Some(t) = &self.talk { for d in &done { if let Some(was) = &d.was { t.went(was, d.now.as_deref(), !log.leaves.contains(was)); } } }
        let says: Vec<String> = bad.iter().map(|d| sentence(d.how)).collect();
        let failed = bad.len() + silent;
        let word = if stopped || says.iter().chain(ran.iter().filter(|_| refused.is_empty())).any(String::is_empty) {
            Some(String::new())
        } else if failed > 0 && self.count > 1 {
            Some(format!("{failed} of {} items could not be {}.", self.count, self.verb))
        } else if failed > 0 || (done.is_empty() && skipped.is_empty() && refused.is_empty()) {
            Some(says.into_iter().next().or(ran).unwrap_or_else(|| FAILED.into()))
        } else if log.lost_inside {
            Some(format!("Not everything in there could be {}.", self.verb))
        } else {
            (done.is_empty() && refused.is_empty()).then(String::new)
        };
        Ran { done, refused, heard: log.heard.iter().map(|i| log.asked[*i].clone()).collect(), word, short: stopped || log.lost_inside }
    }
}

/// Windows reports a folder before it fills it. So what is in there now has to be what was in the first one at the start: else
/// somebody has worked there meanwhile, and Undo must leave it.
fn sure(d: &mut Done, log: &Log) {
    let Some(s) = &mut d.stamp else { return };
    let from = match &d.was {
        None => Some(Vec::new()), // a new folder is empty
        Some(w) if log.find(w).is_some_and(|i| log.deep.contains(&i)) => log.source.get(w).cloned().flatten(),
        Some(_) => return,
    };
    let folder = is_dir(&s.path);
    let now = if folder { content(&s.path, &|| {}) } else { Some(vec![(String::new(), s.size, s.modified)]) };
    match (from, now) {
        // Stopped half way: then only a part of it came.
        (Some(a), Some(b)) if alike(&a, &b) || (log.cut && a.len() > b.len() && alike(&part(&a, &b), &b)) => if folder { s.inside = hashed(&b); },
        (Some(_), Some(_)) => s.inside = Inside::Doubt,
        _ => s.inside = Inside::TooMuch,
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> { m.lock().unwrap_or_else(|e| e.into_inner()) }

/// The listener for `IFileOperation`, written out by hand: the macro for it would need one more crate.
#[repr(C)]
struct Sink { table: *const IFileOperationProgressSink_Vtbl, users: AtomicU32, log: Arc<Mutex<Log>>, talk: Option<Arc<dyn Talk>> }

fn sink(log: Arc<Mutex<Log>>, talk: Option<Arc<dyn Talk>>) -> IFileOperationProgressSink {
    let raw = Box::into_raw(Box::new(Sink { table: &SINK, users: AtomicU32::new(1), log, talk }));
    unsafe { IFileOperationProgressSink::from_raw(raw.cast()) }
}

type This = *mut c_void;
static SINK: IFileOperationProgressSink_Vtbl = IFileOperationProgressSink_Vtbl {
    base__: windows::core::IUnknown_Vtbl { QueryInterface: sink_query, AddRef: sink_add, Release: sink_release },
    StartOperations: sink_nothing,
    FinishOperations: sink_finish,
    PreRenameItem: sink_pre_rename,
    PostRenameItem: sink_renamed,
    PreMoveItem: sink_pre_send,
    PostMoveItem: sink_sent,
    PreCopyItem: sink_pre_send,
    PostCopyItem: sink_sent,
    PreDeleteItem: sink_pre_delete,
    PostDeleteItem: sink_deleted,
    PreNewItem: sink_pre_new,
    PostNewItem: sink_new,
    UpdateProgress: sink_progress,
    ResetTimer: sink_nothing,
    PauseTimer: sink_nothing,
    ResumeTimer: sink_nothing,
};

unsafe extern "system" fn sink_query(this: This, id: *const GUID, out: *mut *mut c_void) -> HRESULT {
    if *id == IFileOperationProgressSink::IID || *id == windows::core::IUnknown::IID {
        sink_add(this);
        *out = this;
        return S_OK;
    }
    *out = std::ptr::null_mut();
    E_NOINTERFACE
}
unsafe extern "system" fn sink_add(this: This) -> u32 { (*this.cast::<Sink>()).users.fetch_add(1, SeqCst) + 1 }
unsafe extern "system" fn sink_release(this: This) -> u32 {
    let left = (*this.cast::<Sink>()).users.fetch_sub(1, SeqCst) - 1;
    if left == 0 { drop(Box::from_raw(this.cast::<Sink>())); }
    left
}
unsafe extern "system" fn sink_nothing(_: This) -> HRESULT { S_OK }
unsafe extern "system" fn sink_finish(_: This, _: HRESULT) -> HRESULT { S_OK }
unsafe extern "system" fn sink_progress(this: This, of: u32, done: u32) -> HRESULT {
    if let Some(t) = &(*this.cast::<Sink>()).talk { t.goes(done, of); }
    S_OK
}
unsafe extern "system" fn sink_pre_new(_: This, _: u32, _: This, _: PCWSTR) -> HRESULT { S_OK }
unsafe extern "system" fn sink_pre_rename(this: This, _: u32, item: This, _: PCWSTR) -> HRESULT { meet(this, item) }
unsafe extern "system" fn sink_pre_send(this: This, _: u32, item: This, _: This, _: PCWSTR) -> HRESULT { meet(this, item) }
unsafe extern "system" fn sink_pre_delete(this: This, _: u32, item: This) -> HRESULT { meet(this, item) }
unsafe extern "system" fn sink_renamed(this: This, _: u32, was: This, _: PCWSTR, how: HRESULT, now: This) -> HRESULT { note(this, was, how, now) }
unsafe extern "system" fn sink_sent(this: This, _: u32, was: This, _: This, _: PCWSTR, how: HRESULT, now: This) -> HRESULT { note(this, was, how, now) }
unsafe extern "system" fn sink_deleted(this: This, _: u32, was: This, how: HRESULT, now: This) -> HRESULT { note(this, was, how, now) }
unsafe extern "system" fn sink_new(this: This, _: u32, _: This, _: PCWSTR, _: PCWSTR, _: u32, how: HRESULT, now: This) -> HRESULT {
    let now = raw_path(now).map(|p| long(&clean(&text(&p))));
    let stamp = now.as_ref().and_then(|n| stamp(n, false, &|| {}));
    lock(&(*this.cast::<Sink>()).log).done.push(Done { was: None, now, stamp, how });
    S_OK
}

unsafe fn raw_path(item: This) -> Option<PathBuf> { IShellItem::from_raw_borrowed(&item).and_then(file_path) }
/// An error from here keeps Windows from this item and ends the job.
unsafe fn meet(this: This, item: This) -> HRESULT {
    let sink = &*this.cast::<Sink>();
    if sink.talk.as_ref().is_some_and(|t| t.stops()) { lock(&sink.log).cut = true; return COPYENGINE_E_USER_CANCELLED; }
    let Some(raw) = raw_path(item) else { return S_OK };
    #[cfg(test)]
    tests::HOOK.with_borrow_mut(|h| if let Some(h) = h { h(&raw) });
    let real = long(&clean(&text(&raw)));
    if let Some(t) = &sink.talk { t.at(&real); }
    let mut log = lock(&sink.log);
    let Some(i) = log.find(&real) else { return S_OK };
    log.seen.insert(raw, i);
    if log.expected.get(&i).is_some_and(|e| !e.holds()) { log.refused.insert(i); return E_FAIL; }
    if log.deep.contains(&i) { let (path, first) = (log.asked[i].clone(), content(&real, &|| {})); log.source.insert(path, first); }
    S_OK
}
unsafe fn note(this: This, was: This, how: HRESULT, now: This) -> HRESULT {
    let now = raw_path(now).map(|p| long(&clean(&text(&p))));
    #[cfg(test)]
    let how = tests::SKIP.get().unwrap_or(how);
    let mut log = lock(&(*this.cast::<Sink>()).log);
    let index = raw_path(was).and_then(|raw| log.seen.get(&raw).copied().or_else(|| log.find(&clean(&text(&raw)))));
    match index {
        Some(i) => {
            log.heard.insert(i);
            if log.refused.contains(&i) { return S_OK; }
            let (was, stamp) = (Some(log.asked[i].clone()), now.as_ref().filter(|_| how.is_ok()).and_then(|n| stamp(n, false, &|| {})));
            log.done.push(Done { was, now, stamp, how });
        }
        None if how.is_err() => log.lost_inside = true,
        None => {}
    }
    S_OK
}

// ---------- names ----------
fn good_name(name: &str) -> Result<String, String> {
    let n = name.trim().trim_end_matches(['.', ' ']);
    if n.is_empty() { return Err("Type a name.".into()); }
    if n.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|']) || n.chars().any(|c| (c as u32) < 32) { return Err("A name cannot hold any of these signs: \\ / : * ? \" < > |.".into()); }
    if n.encode_utf16().count() > 255 { return Err("This name is too long.".into()); }
    let stem = n.split('.').next().unwrap_or(n).trim_end().to_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || (stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit());
    if device { return Err("Windows keeps this name for itself. Choose another.".into()); }
    Ok(n.to_string())
}

/// Stem and ending with its dot. Folders have no ending, and neither has ".gitignore".
fn parts(name: &str, is_dir: bool) -> (&str, &str) {
    let at = if is_dir { None } else { name.rfind('.').filter(|at| *at > 0) };
    let at = at.map(|at| if name[..at].to_lowercase().ends_with(".tar") && at > 4 { at - 4 } else { at });
    name.split_at(at.unwrap_or(name.len()))
}
fn taken_in(dir: &Path, name: &str, taken: &HashSet<String>) -> bool { taken.contains(&name.to_lowercase()) || is_there(&dir.join(name)) }
/// The first of these names that nobody has. `taken`: names given out in this job already.
fn first_free(dir: &Path, taken: &mut HashSet<String>, mut names: impl Iterator<Item = String>) -> String {
    let name = names.find(|n| !taken_in(dir, n, taken)).unwrap_or_default();
    taken.insert(name.to_lowercase());
    name
}
/// "Plan.pdf", "Plan 2.pdf", "Plan 3.pdf"
fn free_name(dir: &Path, name: &str, is_dir: bool, taken: &mut HashSet<String>) -> String {
    let (stem, end) = parts(name, is_dir);
    first_free(dir, taken, std::iter::once(name.to_string()).chain((2..).map(|n| format!("{stem} {n}{end}"))))
}
/// "Plan copy.pdf", "Plan copy 2.pdf". A copy of a copy counts on.
fn copy_name(dir: &Path, name: &str, is_dir: bool, taken: &mut HashSet<String>) -> String {
    let (stem, end) = parts(name, is_dir);
    let base = match stem.rsplit_once(" copy") {
        Some((base, n)) if !base.is_empty() && (n.is_empty() || n.strip_prefix(' ').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))) => base,
        _ => stem,
    };
    first_free(dir, taken, std::iter::once(format!("{base} copy{end}")).chain((2..).map(|n| format!("{base} copy {n}{end}"))))
}

/// Windows hides the ending of `old`: the user saw none, and so did not mean to take it away.
fn with_ending(old: &str, typed: String) -> String {
    // Only the last part is hidden: "a.tar.gz" is shown as "a.tar".
    let Some(ending) = old.rfind('.').map(|at| &old[at..]) else { return typed };
    if typed.to_lowercase().ends_with(&ending.to_lowercase()) { typed } else { typed + ending }
}

/// Something else than `own` has this path.
fn is_taken(path: &Path, own: &Path) -> bool {
    is_there(path) && match (id(path, false), id(own, false)) { (Some(a), Some(b)) => a != b, _ => !same(path, own) }
}

/// `whole`: the name was shown with its ending.
fn rename(history: &History, who: Who, path: &Path, name: &str, whole: bool) -> Result<Vec<PathBuf>, String> {
    let (Some(dir), Some(old)) = (path.parent(), path.file_name().map(|n| n.to_string_lossy().into_owned())) else { return Err("A drive is renamed in its Properties.".into()) };
    if in_bin(path) { return Err("Put this item back first.".into()); }
    let mut new = good_name(name)?;
    if !whole && !is_dir(path) && Types::default().of(&old).1 != old { new = with_ending(&old, new); }
    if new == old { return Ok(vec![path.to_path_buf()]); }
    let to = dir.join(&new);
    if is_taken(&to, path) { return Err(NAMED.into()); }
    let mut job = Job::new(who, FILEOPERATION_FLAGS(0), "renamed")?;
    job.put(path, &to)?;
    let ran = job.go();
    let Some((now, stamp)) = ran.done.into_iter().find_map(|d| Some((d.now?, d.stamp))) else { return Err(ran.word.unwrap_or_else(|| FAILED.into())) };
    let moved = stamp.map(|s| (path.to_path_buf(), s)).into_iter().collect();
    finish(history, Did { moved, ..Did::default() }, vec![now], ran.word)
}

// ---------- copy, move, trash ----------
/// Each item into `dir`, or beside itself without one. `moves` decides for each. What is there already keeps its place when
/// moved, and gets a new name when copied.
/// Every question is asked before anything is done. What replaces something first arrives beside it under a free name: until then
/// the old one is not touched, and whatever goes wrong, nothing is lost.
fn send(history: &History, who: Who, paths: &[PathBuf], dir: Option<&Path>, moves: &dyn Fn(&Path) -> bool) -> Result<Vec<PathBuf>, String> {
    if let Some(d) = dir {
        if !fs::metadata(verb(d)).is_ok_and(|m| m.is_dir()) { return Err("This is not a folder.".into()); }
        if in_bin(d) { return Err("Use Move to Trash for this.".into()); }
    }
    let mut job = Job::new(who, FILEOPERATION_FLAGS(0), "copied")?;
    job.shown = Some(dir.map(Path::to_path_buf));
    let (mut new, mut old, mut moved, mut taken) = (Vec::new(), HashSet::new(), HashSet::new(), HashSet::new());
    let (mut asks, mut swaps) = (Asks { talk: who.talk, all: None, left: 0 }, HashMap::new());
    let paths = outer(paths);
    if who.talk.is_some() { asks.left = paths.iter().filter(|p| dir.is_some_and(|d| p.file_name().is_some_and(|n| is_there(&d.join(n))) && !p.parent().is_some_and(|own| same_place(own, d)))).count(); }
    for p in paths {
        let (Some(own), Some(name)) = (p.parent(), p.file_name().map(|n| n.to_string_lossy().into_owned())) else { return Err("A whole drive cannot be copied or moved.".into()) };
        // In the bin files have names of Windows.
        let name = if in_bin(&p) { origin(&p).and_then(|o| Some(o.file_name()?.to_string_lossy().into_owned())).ok_or("Windows does not know the name of this item.")? } else { name };
        let (to, is_dir, goes) = (dir.unwrap_or(own), is_dir(&p), moves(&p));
        if is_dir && to.ancestors().any(|a| same_place(a, &p)) { return Err("A folder cannot be put into itself.".into()); }
        if goes && !same_place(own, to) { no_odd_names(&p, to)?; }
        if !same_place(own, to) {
            // What is replaced or filled up cannot be taken back: that would take away what was there before.
            let aim = to.join(&name);
            let (there, first) = (is_there(&aim), taken.insert(name.to_lowercase()));
            let mut name = name;
            if there || !first {
                match asks.about(&p, &aim, is_dir, goes, first) {
                    Some(How::Stop) => return Err(String::new()),
                    Some(How::Both) => name = free_name(to, &name, is_dir, &mut taken),
                    Some(How::Replace) => {
                        if p.ancestors().skip(1).any(|a| same_place(a, &aim)) { return Err("This item lies inside the folder that it would replace.".into()); }
                        name = free_name(to, &name, is_dir, &mut taken);
                        swaps.insert(p.clone(), stamp(&aim, false, &|| {}).ok_or(GONE)?);
                    }
                    Some(How::Merge) | None => { old.insert(low(&aim)); }
                }
            }
            job.send(&p, to, &name, goes)?;
        } else if goes {
            new.push(p.clone());
            continue;
        } else {
            job.send(&p, own, &copy_name(own, &name, is_dir, &mut taken), false)?;
        }
        if goes { moved.insert(p); }
    }
    if !moved.is_empty() { job.verb = if moved.len() == job.count { "moved" } else { "copied or moved" }; }
    let mut ran = job.go();
    let (mut did, mut some) = (Did::default(), false);
    // Half a folder does not take the place of a whole one.
    let half = |d: &Done| ran.short && d.was.as_ref().zip(d.now.as_ref()).is_some_and(|(was, now)| swaps.contains_key(was) && is_dir(now) && !came_whole(was, now, moved.contains(was)));
    let halves: Vec<PathBuf> = ran.done.iter().filter(|d| half(d)).filter_map(|d| d.was.clone()).collect();
    for was in &halves { swaps.remove(was); }
    if !halves.is_empty() { ran.word = Some("The new folder is not complete, so the old one is still there, too.".into()); }
    let arrived: Vec<Arrived> = ran.done.iter().filter_map(|d| Some(Arrived { now: d.now.clone()?, old: swaps.remove(d.was.as_ref()?)? })).collect();
    let swapped = if arrived.is_empty() { Swapped::default() } else { swap(who, arrived) };
    // A word about the job itself says more.
    ran.word = ran.word.or(swapped.word);
    did.replaced = swapped.binned;
    for d in ran.done {
        let (Some(was), Some(mut now), mut d_stamp) = (d.was, d.now, d.stamp) else { continue };
        some = true;
        if let Some(aim) = swapped.put.get(&now) { now = aim.clone(); d_stamp = d_stamp.map(|s| Stamp { path: now.clone(), ..s }); }
        new.push(now.clone());
        if in_bin(&was) { forget_note(&was, &now); if moved.contains(&was) { continue; } }
        if old.contains(&low(&now)) || swapped.lost.contains(&now) { continue; }
        if moved.contains(&was) { did.moved.extend(d_stamp.map(|s| (was, s))); } else { did.made.extend(d_stamp); }
    }
    did.lost = some && did.is_empty();
    finish(history, did, new, ran.word)
}

/// The questions of one job. `left`: names that are taken and were not asked about yet.
struct Asks<'a> { talk: Option<&'a Arc<dyn Talk>>, all: Option<How>, left: usize }
impl Asks<'_> {
    /// None: Windows asks. `first`: no other item of this job has the name. Two of one name from two folders both get a place without a question.
    fn about(&mut self, from: &Path, aim: &Path, is_dir: bool, moves: bool, first: bool) -> Option<How> {
        let talk = self.talk?;
        self.left = self.left.saturating_sub(1);
        if !first { return Some(How::Both); }
        let there_is_dir = is_dir_or_link(aim);
        let fits = |h: &How| *h != How::Merge || (is_dir && there_is_dir);
        if let Some(h) = self.all.filter(fits) { return Some(h); }
        let time = |p: &Path| fs::symlink_metadata(verb(p)).ok().filter(|m| !m.is_dir()).map(|m| m.last_write_time() / 20_000_000); // a stick counts in steps of 2 s
        let newer = match (time(from), time(aim)) { (Some(a), Some(b)) if a != b => Some(a > b), _ => None };
        let c = talk.taken(&Clash { from: from.to_path_buf(), there: aim.to_path_buf(), is_dir, there_is_dir, newer, moves, more: self.left > 0 });
        // Nobody can be asked: not for the others either.
        let Some(c) = c else { self.talk = None; return None };
        if c.all { self.all = Some(c.how); }
        Some(c.how).filter(fits).or(Some(How::Both))
    }
}
fn is_dir_or_link(p: &Path) -> bool { fs::metadata(verb(p)).is_ok_and(|m| m.is_dir()) || is_dir(p) }

/// Everything of the folder `was` is in `now`.
fn came_whole(was: &Path, now: &Path, moves: bool) -> bool {
    if moves { return !is_there(was); }
    matches!((content(was, &|| {}), content(now, &|| {})), (Some(a), Some(b)) if alike(&a, &b))
}

/// Whoever says stop while files are replaced means the ones to come. Those that have arrived still take their places: else they would stay
/// beside the old ones under names that nobody chose.
struct Deaf(Arc<dyn Talk>);
impl Talk for Deaf {
    fn shows(&self) -> bool { self.0.shows() }
    fn begins(&self, task: Task) { self.0.begins(task); }
    fn goes(&self, done: u32, of: u32) { self.0.goes(done, of); }
    fn at(&self, file: &Path) { self.0.at(file); }
    fn ends(&self) { self.0.ends(); }
    fn taken(&self, clash: &Clash) -> Option<Choice> { self.0.taken(clash) }
    fn went(&self, was: &Path, now: Option<&Path>, copy: bool) { self.0.went(was, now, copy); }
}

/// Something that shall stand in the place of `old` and is beside it now.
#[derive(Debug, Clone)]
struct Arrived { now: PathBuf, old: Stamp }
/// `put`: from the name it came with to its own. `binned`: what was there before. `lost`: these places had something that is gone for good.
#[derive(Default)]
struct Swapped { put: HashMap<PathBuf, PathBuf>, binned: Vec<(PathBuf, Stamp)>, lost: HashSet<PathBuf>, word: Option<String> }

/// The old ones into the bin, then the new ones to their names. An old one that is in use or was changed meanwhile stays, and so does the new one.
fn swap(who: Who, all: Vec<Arrived>) -> Swapped {
    let deaf = who.talk.map(|t| Arc::new(Deaf(t.clone())) as Arc<dyn Talk>);
    let who = Who { talk: deaf.as_ref(), ..who };
    let (mut out, mut ran, count) = (Swapped::default(), Ran::default(), all.len());
    rounds(all.clone(), |a| &a.old.path, |l| to_bin(who, &l.iter().map(|a| a.old.path.clone()).collect::<Vec<_>>(), &l.iter().map(|a| a.old.clone()).collect::<Vec<_>>()), &mut ran);
    let no = ran.word.as_deref() == Some("");
    let gone: HashMap<PathBuf, Option<Stamp>> = ran.done.into_iter().filter_map(|d| Some((d.was?, d.stamp.filter(|s| in_bin(&s.path))))).collect();
    let free: Vec<&Arrived> = all.iter().filter(|a| gone.contains_key(&a.old.path) && !is_there(&a.old.path)).collect();
    let named = Job::new(who, FILEOPERATION_FLAGS(0), "replaced").map(|mut job| { for a in &free { let _ = job.put(&a.now, &a.old.path); } job.go().done }).unwrap_or_default();
    for (was, now) in named.into_iter().filter_map(|d| Some((d.was?, d.now?))) { out.put.insert(was, now); }
    let mut back = Vec::new();
    for a in free {
        let aim = &a.old.path;
        match (out.put.contains_key(&a.now), gone.get(aim).cloned().flatten()) {
            (true, Some(s)) => out.binned.push((aim.clone(), s)),
            (true, None) => { out.lost.insert(aim.clone()); }
            // Its name could not be given: the old one comes back.
            (false, Some(s)) => back.push((aim.clone(), s.path.clone(), Some(s))),
            (false, None) => {}
        }
    }
    if !back.is_empty() { let _ = restore(who, &back, false); }
    let left = count - out.put.len();
    if left > 0 { out.word = Some(if no { String::new() } else if left == 1 { "One item could not be replaced, so both are there now.".into() } else { format!("{left} items could not be replaced, so both are there now.") }); }
    out
}

/// Without a bin for this drive Windows asks before it deletes for good. `expected`: for each path how it has to be, or nothing.
#[cfg(not(test))]
fn to_bin(who: Who, paths: &[PathBuf], expected: &[Stamp]) -> Result<Ran, String> {
    use windows::Win32::UI::Shell::{FOFX_RECYCLEONDELETE, FOF_WANTNUKEWARNING};
    let mut job = Job::new(who, FOFX_RECYCLEONDELETE | FOF_WANTNUKEWARNING, "put into the Trash")?;
    for (i, p) in paths.iter().enumerate() {
        let item = job.items.item(p)?;
        unsafe { job.op.DeleteItem(&item, None::<&IFileOperationProgressSink>) }.map_err(|e| sentence(e.code()))?;
        job.asked(p, true);
        if let Some(s) = expected.get(i) { job.expect(s, None); }
    }
    Ok(job.go())
}
#[cfg(test)]
use tests::to_bin;

pub(crate) fn in_bin(p: &Path) -> bool { p.components().any(|c| c.as_os_str().eq_ignore_ascii_case("$Recycle.Bin")) }

/// The note Windows keeps beside every item in the bin.
fn note_of(binned: &Path) -> Option<PathBuf> { Some(binned.with_file_name(format!("$I{}", binned.file_name()?.to_str()?.strip_prefix("$R")?))) }

/// The note describes nothing once the item has really left. One that was skipped, or left behind in part, still needs it.
fn forget_note(binned: &Path, now: &Path) {
    let left = fs::symlink_metadata(verb(binned)).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound);
    if left && is_there(now) { if let Some(n) = note_of(binned) { let _ = fs::remove_file(verb(&n)); } }
}

/// Where an item in the bin was. The note: version, size, time (8 bytes each), then the path, before Windows 10 always 520 bytes long.
fn origin(binned: &Path) -> Option<PathBuf> {
    let b = read_head(&note_of(binned)?, 70_000).ok()?;
    let start = match u64::from_le_bytes(b.get(..8)?.try_into().ok()?) { 1 => 24, 2 => 28, _ => return None };
    let wide: Vec<u16> = b.get(start..)?.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|c| *c != 0).collect();
    full(&String::from_utf16_lossy(&wide)).ok().filter(|p| p.file_name().is_some() && usual(p))
}

/// Each item from where it is to where it was. With a stamp only as long as that still holds.
fn restore(who: Who, items: &[(PathBuf, PathBuf, Option<Stamp>)], deep: bool) -> Result<Ran, String> {
    let mut job = Job::new(who, FILEOPERATION_FLAGS(0), "put back")?;
    (job.deep, job.shown) = (deep, Some(None));
    for (was, now, stamp) in items {
        if let Some(dir) = was.parent() {
            // The folder may have been deleted as well.
            if !is_there(dir) { fs::create_dir_all(verb(dir)).map_err(|_| "The folder it came from cannot be made again.")?; }
            no_odd_names(now, dir)?;
        }
        job.put(now, was)?;
        if let Some(s) = stamp { job.expect(s, Some(was)); }
    }
    let ran = job.go();
    for d in &ran.done { if let (Some(was), Some(now)) = (d.was.as_ref().filter(|w| in_bin(w)), &d.now) { forget_note(was, now); } }
    Ok(ran)
}

fn put_back(history: &History, who: Who, paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let items = paths.iter().map(|p| Some((origin(p).filter(|_| in_bin(p))?, p.clone(), None))).collect::<Option<Vec<_>>>().ok_or("Windows does not know where this came from.")?;
    // Replaced or filled up: undoing that would bin what was there before.
    let (mut old, mut aims) = (HashSet::new(), HashSet::new());
    for (was, ..) in &items { if is_there(was) || !aims.insert(low(was)) { old.insert(low(was)); } }
    let ran = restore(who, &items, true)?;
    let new: Vec<PathBuf> = ran.done.iter().filter_map(|d| d.now.clone()).collect();
    let made: Vec<Stamp> = ran.done.into_iter().filter_map(|d| d.stamp).filter(|s| !old.contains(&low(&s.path))).collect();
    let lost = made.is_empty() && !new.is_empty();
    finish(history, Did { made, lost, ..Did::default() }, new, ran.word)
}

fn empty(owner: Option<HWND>) -> Result<(), String> {
    let count = || { let mut b = SHQUERYRBINFO { cbSize: size_of::<SHQUERYRBINFO>() as u32, ..Default::default() }; unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut b) }.ok().map(|()| b.i64NumItems) };
    if cfg!(test) { return Err("Not in a test.".into()); }
    if count() == Some(0) { return Err("The Trash is empty already.".into()); }
    // No flag may be added here: 0 is what makes Windows ask first, and nobody else asks.
    unsafe { SHEmptyRecycleBinW(owner, PCWSTR::null(), 0) }.map_err(|e| sentence(e.code()))?;
    // Windows calls a No of the user a success.
    if count().is_some_and(|n| n > 0) { Err(String::new()) } else { Ok(()) }
}

// ---------- undo ----------
/// One action. `moved` and `binned`: where it was, and the item where it is now. `made`: new things, put back ones as well.
/// `replaced`: what was at the place of a new one, and the item in the bin.
/// `lost`: something was replaced or deleted for good. It stays in the list, or Undo would take back the action before it.
/// `tried`: it failed once. After the second time it goes, or nobody would ever come to the actions before it.
#[derive(Debug, Clone, PartialEq, Default)]
struct Did { moved: Vec<(PathBuf, Stamp)>, binned: Vec<(PathBuf, Stamp)>, made: Vec<Stamp>, replaced: Vec<(PathBuf, Stamp)>, lost: bool, tried: bool }
impl Did {
    fn is_empty(&self) -> bool { self.moved.is_empty() && self.binned.is_empty() && self.made.is_empty() && self.replaced.is_empty() && !self.lost }
    fn back_and_forth(&self) -> Vec<&(PathBuf, Stamp)> { self.moved.iter().chain(&self.binned).chain(&self.replaced).collect() }
    fn keep(&mut self, wanted: impl Fn(&Path) -> bool) {
        self.moved.retain(|(_, s)| wanted(&s.path));
        self.binned.retain(|(_, s)| wanted(&s.path));
        self.replaced.retain(|(_, s)| wanted(&s.path));
        self.made.retain(|s| wanted(&s.path));
    }
    /// Looks at everything first: one item in doubt, and nothing is touched.
    fn ready(&self, alive: &dyn Fn()) -> Result<(), String> {
        // The place of a replaced one is taken by what replaced it, and that leaves first.
        let own: HashSet<String> = self.moved.iter().map(|m| low(&m.1.path)).chain(self.made.iter().map(|s| low(&s.path))).collect();
        for (was, s) in self.back_and_forth() {
            if !s.itself() { return Err(CHANGED.into()); }
            if is_taken(was, &s.path) && !own.contains(&low(was)) { return Err(TAKEN.into()); }
            alive();
        }
        if self.binned.iter().chain(&self.replaced).any(|(was, s)| { alive(); !origin(&s.path).is_some_and(|o| same(&o, was)) }) { return Err(CHANGED.into()); }
        self.made.iter().try_for_each(|s| s.untouched(alive))
    }
    fn back(&self, who: Who) -> Ran {
        let mut all = Ran::default();
        for l in [&self.moved, &self.binned] {
            rounds(l.iter().map(|(was, s)| (was.clone(), s.path.clone(), Some(s.clone()))).collect(), |i| &i.1, |l| restore(who, l, false), &mut all);
        }
        let n = all.done.len();
        rounds(self.made.clone(), |s| &s.path, |l| to_bin(who, &l.iter().map(|s| s.path.clone()).collect::<Vec<_>>(), l), &mut all);
        for d in &mut all.done[n..] { d.now = None; } // nothing to be shown
        rounds(self.replaced.iter().map(|(was, s)| (was.clone(), s.path.clone(), Some(s.clone()))).collect(), |i| &i.1, |l| restore(who, l, false), &mut all);
        let (left, count) = (all.refused.len(), self.moved.len() + self.binned.len() + self.made.len() + self.replaced.len());
        if left > 0 && all.word.is_none() { all.word = Some(if count == 1 { CHANGED.into() } else { format!("{left} of {count} items changed meanwhile and were left alone.") }); }
        all
    }
}

/// One job, and another for the rest whenever an item was refused. After a No of the user nothing more.
fn rounds<T>(mut left: Vec<T>, path: impl Fn(&T) -> &PathBuf, run: impl Fn(&[T]) -> Result<Ran, String>, all: &mut Ran) {
    while !left.is_empty() && all.word.as_deref() != Some("") {
        let ran = run(&left).unwrap_or_else(|e| Ran { word: Some(e), ..Ran::default() });
        let again = !ran.refused.is_empty();
        left.retain(|t| !ran.heard.contains(path(t)) && !ran.refused.contains(path(t)));
        all.done.extend(ran.done);
        all.refused.extend(ran.refused);
        if all.word.is_none() || ran.word.as_deref() == Some("") { all.word = ran.word; }
        if !again { return; }
    }
}

/// The last 20 things that can be taken back. Windows has its own list but no way to ask for it.
struct History(Mutex<Vec<Did>>);
impl History {
    fn add(&self, did: Did) {
        if did.is_empty() { return; }
        let mut all = lock(&self.0);
        all.push(did);
        if all.len() > 20 { all.remove(0); }
    }
    fn undo(&self, who: Who) -> Result<Vec<PathBuf>, String> {
        let mut did = lock(&self.0).pop().ok_or("There is nothing to undo.")?;
        if did.lost { return Err("This cannot be undone: something was replaced or deleted for good.".into()); }
        // What the user took away since needs no undoing.
        did.keep(is_there);
        if did.is_empty() { return Err("This can no longer be undone.".into()); }
        did.ready(&|| {})?; // it stays in doubt, so it is forgotten
        let ran = did.back(who);
        let over: HashSet<&PathBuf> = ran.done.iter().filter_map(|d| d.was.as_ref()).chain(&ran.refused).collect();
        did.keep(|p| !over.contains(&p.to_path_buf()));
        // The rest can be tried again.
        let no = ran.word.as_deref() == Some("") && ran.done.is_empty();
        if no || !did.tried { did.tried |= !no; self.add(did); }
        ran.word.map_or(Ok(()), Err)?;
        Ok(ran.done.into_iter().filter_map(|d| d.now).collect())
    }
}

// ---------- clipboard ----------
/// CF_HDROP: a head of 20 bytes, then the paths, each with a zero at its end, and one more zero.
fn drop_bytes(paths: &[PathBuf]) -> Vec<u8> {
    let mut b = vec![0u8; 20];
    b[0] = 20; // where the paths start
    b[16] = 1; // wide letters
    for unit in paths.iter().flat_map(|p| text(p).encode_utf16().chain([0]).collect::<Vec<_>>()).chain([0]) { b.extend(unit.to_le_bytes()); }
    b
}
fn dropped_paths(b: &[u8]) -> Vec<PathBuf> {
    let start = b.get(..4).map_or(usize::MAX, |s| u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize);
    let Some(rest) = b.get(start..) else { return Vec::new() };
    let wide: Vec<u16> = if b.get(16) == Some(&1) { rest.as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).collect() } else { rest.iter().map(|c| u16::from(*c)).collect() };
    wide.split(|c| *c == 0).take_while(|p| !p.is_empty()).map(|p| PathBuf::from(String::from_utf16_lossy(p))).collect()
}

#[cfg(test)]
use tests::clip;
#[cfg(not(test))]
mod clip {
    use super::*;
    use windows::core::w;
    use windows::Win32::Foundation::HGLOBAL;
    use windows::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    use windows::Win32::System::Ole::CF_HDROP;

    const BUSY: &str = "Another program is using the clipboard. Try again.";
    struct Open;
    impl Open {
        /// Another program may have it for a moment.
        fn new(owner: Option<HWND>) -> Result<Open, String> {
            for _ in 0..20 {
                if unsafe { OpenClipboard(owner) }.is_ok() { return Ok(Open); }
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(BUSY.into())
        }
    }
    impl Drop for Open {
        fn drop(&mut self) { let _ = unsafe { CloseClipboard() }; }
    }
    /// Explorer reads here whether the files were copied or cut.
    fn effect() -> u32 { unsafe { RegisterClipboardFormatW(w!("Preferred DropEffect")) } }

    unsafe fn set(format: u32, bytes: &[u8]) -> Option<()> {
        let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len()).ok()?;
        let at = GlobalLock(memory);
        if at.is_null() { return None; }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at.cast(), bytes.len());
        let _ = GlobalUnlock(memory);
        SetClipboardData(format, Some(HANDLE(memory.0))).ok().map(|_| ()) // Windows owns the memory from here on
    }
    unsafe fn get(format: u32) -> Option<Vec<u8>> {
        let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
        let (at, size) = (GlobalLock(memory), GlobalSize(memory));
        if at.is_null() { return None; }
        let bytes = std::slice::from_raw_parts(at.cast::<u8>(), size).to_vec();
        let _ = GlobalUnlock(memory);
        Some(bytes)
    }

    pub(super) fn put(owner: Option<HWND>, files: &[u8], cut: bool) -> Result<(), String> {
        let _open = Open::new(owner)?;
        let effect_is = if cut { DROPEFFECT_MOVE.0 } else { DROPEFFECT_COPY.0 | DROPEFFECT_LINK.0 };
        unsafe { EmptyClipboard().ok().and_then(|()| set(CF_HDROP.0.into(), files)).and_then(|()| set(effect(), &effect_is.to_le_bytes())) }.ok_or_else(|| BUSY.into())
    }
    /// The files, whether they were cut, and the number of this content.
    pub(super) fn take(owner: Option<HWND>) -> Result<(Vec<u8>, bool, u32), String> {
        let _open = Open::new(owner)?;
        unsafe {
            let files = get(CF_HDROP.0.into()).ok_or("There are no files to paste.")?;
            let cut = get(effect()).is_some_and(|b| b.first().is_some_and(|b| u32::from(*b) & (DROPEFFECT_MOVE.0 | DROPEFFECT_COPY.0) == DROPEFFECT_MOVE.0));
            Ok((files, cut, GetClipboardSequenceNumber()))
        }
    }
    /// Only when nobody has put something else there meanwhile.
    pub(super) fn clear(owner: Option<HWND>, turn: u32) {
        if unsafe { GetClipboardSequenceNumber() } != turn { return; }
        if let Ok(_open) = Open::new(owner) { let _ = unsafe { EmptyClipboard() }; }
    }
}

// ---------- open and make ----------
fn open(owner: Option<HWND>, raw: &str) -> Result<(), String> {
    let (file, dir) = if is_app(raw) { (HSTRING::from(raw), None) } else {
        let p = exact(raw)?;
        there(&p)?;
        (HSTRING::from(p.as_path()), p.parent().map(HSTRING::from))
    };
    let mut ask = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOASYNC, hwnd: owner.unwrap_or_default(), lpFile: PCWSTR(file.as_ptr()),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())), nShow: SW_SHOWNORMAL.0, ..Default::default()
    };
    unsafe { ShellExecuteExW(&mut ask) }.map_err(|e| sentence(e.code()))
}

fn shortcut(path: &Path, dir: &Path, taken: &mut HashSet<String>) -> Result<PathBuf, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| dir_name(path).replace(':', ""));
    let link = dir.join(free_name(dir, &format!("{name} - Shortcut.lnk"), false, taken));
    let make = || unsafe {
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.SetPath(&HSTRING::from(path))?;
        if let Some(d) = path.parent() { shell.SetWorkingDirectory(&HSTRING::from(d))?; }
        shell.cast::<IPersistFile>()?.Save(&HSTRING::from(link.as_path()), true)
    };
    make().map_err(|e| sentence(e.code())).map(|()| link.clone())
}

fn system(file: &str) -> PathBuf { PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("System32").join(file) }

/// Every file and folder in there: its name in the ZIP and its path. Links are left out, they could lead in circles.
fn contents(paths: &[PathBuf]) -> Result<Vec<(String, PathBuf, bool)>, String> {
    let (mut all, mut open) = (Vec::new(), Vec::new());
    // Two from different folders may have one name. Unpacked, the second would take the place of the first.
    let mut taken = HashSet::new();
    for p in paths {
        let name = p.file_name().ok_or("A whole drive cannot be compressed.")?.to_string_lossy().into_owned();
        let (stem, end) = parts(&name, p.is_dir());
        let free = std::iter::once(name.clone()).chain((2..).map(|n| format!("{stem} {n}{end}"))).find(|n| taken.insert(n.to_lowercase()));
        open.push((free.unwrap_or(name.clone()), p.clone()));
    }
    while let Some((name, path)) = open.pop() {
        // Whoever unpacks it could not tell such a name from its neighbour.
        if name.ends_with(['.', ' ']) { return Err(ODD_INSIDE.into()); }
        let m = fs::symlink_metadata(verb(&path)).map_err(|_| GONE)?;
        if m.file_type().is_symlink() { continue; }
        if m.is_dir() {
            for e in fs::read_dir(verb(&path)).map_err(|_| "You do not have access to a folder in there.")?.flatten() { open.push((format!("{name}/{}", e.file_name().to_string_lossy()), path.join(e.file_name()))); }
        }
        all.push((name, path, m.is_dir()));
    }
    Ok(all)
}

/// It grows under a name of our own: nobody else has that, and no half ZIP carries the name of a whole one.
fn compress(paths: &[PathBuf], dir: &Path) -> Result<(PathBuf, Option<Stamp>), String> {
    let all = contents(paths)?;
    let wanted = match paths { [one] => format!("{}.zip", one.file_name().unwrap_or_default().to_string_lossy()), _ => "Archive.zip".into() };
    let zip = (1..).map(|n| dir.join(format!("~mac_into_pc {} {n}.zip", std::process::id()))).find(|p| !is_there(p)).ok_or(FAILED)?;
    if crate::zip::write(&zip, &all).is_ok() {
        let made = stamp(&zip, false, &|| {});
        #[cfg(test)]
        tests::HOOK.with_borrow_mut(|h| if let Some(h) = h { h(&zip) });
        // The name may be taken by now. Then the next one, never in its place.
        for _ in 0..50 {
            let to = dir.join(free_name(dir, &wanted, false, &mut HashSet::new()));
            match unsafe { MoveFileExW(&HSTRING::from(verb(&zip).as_path()), &HSTRING::from(verb(&to).as_path()), MOVE_FILE_FLAGS(0)) } {
                Ok(()) => return Ok((to.clone(), made.map(|s| Stamp { path: to, ..s }))),
                Err(e) if sentence(e.code()) == NAMED => {}
                Err(_) => break,
            }
        }
    }
    let _ = fs::remove_file(&zip); // a part of a ZIP is of no use
    Err("This could not be compressed. A file may be in use, or there is no room.".into())
}

/// The folder is handed over as the place to start in: nothing in its name can be taken for an order.
fn terminal(path: &Path) -> Result<(), String> {
    let dir = if path.is_dir() { path } else { path.parent().ok_or(GONE)? };
    let start = |c: &mut Command| c.current_dir(dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().is_ok();
    let shell = system("WindowsPowerShell\\v1.0\\powershell.exe");
    let started = start(Command::new("wt.exe").args(["-d", "."])) || Command::new(shell).arg("-NoLogo").current_dir(dir).creation_flags(CREATE_NEW_CONSOLE.0).spawn().is_ok();
    if started { Ok(()) } else { Err("The terminal did not open here.".into()) }
}

/// Lock, dismount, eject: what is still written is finished first, and a drive in use stays.
fn eject(path: &Path) -> Result<(), String> {
    if !is_ejectable(path) { return Err("This drive cannot be ejected.".into()); }
    let volume = OpenOptions::new().read(true).write(true).share_mode(3).open(format!(r"\\.\{}", text(path).trim_end_matches('\\')))
        .or_else(|_| OpenOptions::new().read(true).share_mode(3).open(format!(r"\\.\{}", text(path).trim_end_matches('\\')))).map_err(|_| "This drive did not answer.")?;
    let tell = |what: u32| unsafe { let mut n = 0; DeviceIoControl(HANDLE(volume.as_raw_handle()), what, None, 0, None, 0, Some(&mut n), None) }.is_ok();
    let locked = (0..15).any(|i| { if i > 0 { std::thread::sleep(Duration::from_millis(100)); } tell(FSCTL_LOCK_VOLUME) });
    if !locked { return Err("This drive is in use. Close what is open on it and try again.".into()); }
    if tell(FSCTL_DISMOUNT_VOLUME) && tell(IOCTL_STORAGE_EJECT_MEDIA) { Ok(()) } else { Err("This drive did not come out. Try again.".into()) }
}

/// The dialog of Windows lives on a thread of its own, but asks the thread that opened it for the files: that one stays as
/// long as a dialog is open.
fn properties(owner: Option<HWND>, paths: Vec<PathBuf>) -> Result<(), String> {
    let (tx, rx) = std::sync::mpsc::channel();
    let raw = owner.map(|h| h.0 as isize);
    std::thread::Builder::new().name("mac_into_pc properties".into()).spawn(move || with_com(|| {
        let owner = raw.map(|h| HWND(h as *mut c_void));
        let shown = match paths.as_slice() {
            [one] => unsafe { SHObjectProperties(owner, SHOP_FILEPATH, &HSTRING::from(one.as_path()), PCWSTR::null()) }.as_bool(),
            _ => load_paths(&paths, &|| {}).and_then(|c| c.data()).is_ok_and(|d| unsafe { SHMultiFileProperties(&d, 0) }.is_ok()),
        };
        let _ = tx.send(shown);
        let start = Instant::now();
        while shown && (start.elapsed() < Duration::from_secs(5) || owner.is_some_and(has_dialog)) {
            unsafe {
                MsgWaitForMultipleObjects(None, false, 500, QS_ALLINPUT);
                let mut m = MSG::default();
                while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() { let _ = TranslateMessage(&m); DispatchMessageW(&m); }
            }
        }
        Some(())
    })).map_err(|_| NO_ANSWER)?;
    match rx.recv_timeout(Duration::from_secs(20)) { Ok(false) => Err("Windows shows nothing about this item.".into()), _ => Ok(()) }
}

fn has_dialog(owner: HWND) -> bool {
    unsafe extern "system" fn look(h: HWND, found: LPARAM) -> windows::core::BOOL {
        let wanted = &mut *(found.0 as *mut (HWND, bool));
        if IsWindowVisible(h).as_bool() && GetWindow(h, GW_OWNER).is_ok_and(|o| o == wanted.0) { wanted.1 = true; }
        (!wanted.1).into()
    }
    let mut wanted = (owner, false);
    let _ = unsafe { EnumWindows(Some(look), LPARAM(&raw mut wanted as isize)) };
    wanted.1
}

// ---------- drag ----------
/// Files ready to be dragged: looked up and checked, so that the thread of the windows need not touch the disk.
pub struct Cargo(Vec<*const ITEMIDLIST>, Option<Held>);
/// What the person sees in the hand while Windows drags: BGRA, the colours times alpha, and where the mouse holds it, all in px of the screen.
pub struct Held { pub w: u32, pub h: u32, pub bits: Vec<u8>, pub at: (i32, i32) }
impl Cargo { pub fn with(mut self, held: Option<Held>) -> Cargo { self.1 = held; self } }
// Lists of plain bytes, owned by this alone.
unsafe impl Send for Cargo {}
impl Drop for Cargo {
    fn drop(&mut self) { for id in &self.0 { unsafe { ILFree(Some(*id)) } } }
}
impl Cargo {
    /// The same object Explorer gives away when files are dragged or copied there. The items may lie in different folders.
    pub(crate) fn data(&self) -> Result<IDataObject, String> {
        unsafe { SHCreateShellItemArrayFromIDLists(&self.0).and_then(|all| all.BindToHandler(None, &BHID_DataObject)) }.map_err(|e| sentence(e.code()))
    }
}
/// May wait for a disk: on a worker.
pub fn load(paths: &[String], alive: &dyn Fn()) -> Result<Cargo, String> {
    let paths = paths.iter().map(|p| { let r = exact(p); alive(); r }).collect::<Result<Vec<_>, _>>()?;
    with_com(|| Some(load_paths(&paths, alive))).unwrap_or_else(|| Err(NO_ANSWER.into()))
}
fn load_paths(paths: &[PathBuf], alive: &dyn Fn()) -> Result<Cargo, String> {
    if paths.is_empty() { return Err("Nothing is chosen.".into()); }
    let (mut cargo, mut items) = (Cargo(Vec::new(), None), Opener::default());
    for p in paths { cargo.0.push(unsafe { SHGetIDListFromObject(&items.item(p)?) }.map_err(|e| sentence(e.code()))?); alive(); }
    Ok(cargo)
}

/// Gives the files our picture for the way.
fn dress(data: &IDataObject, p: &Held) -> windows::core::Result<()> {
    if p.w == 0 || p.h == 0 || p.w > 2000 || p.h > 2000 || p.bits.len() != (p.w * p.h * 4) as usize { return Err(windows::Win32::Foundation::E_INVALIDARG.into()); }
    let head = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: p.w as i32, biHeight: -(p.h as i32), biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    unsafe {
        let mut to = std::ptr::null_mut();
        let picture = CreateDIBSection(None, &head, DIB_RGB_COLORS, &mut to, None, 0)?;
        // Windows wants the colours as they are, without their alpha.
        let to = std::slice::from_raw_parts_mut(to.cast::<u8>(), p.bits.len());
        for (a, b) in to.as_chunks_mut::<4>().0.iter_mut().zip(p.bits.as_chunks::<4>().0) {
            let k = u32::from(b[3]);
            for i in 0..3 { a[i] = (u32::from(b[i]) * 255 + k / 2).checked_div(k).unwrap_or(0).min(255) as u8; }
            a[3] = b[3];
        }
        let how = SHDRAGIMAGE { sizeDragImage: SIZE { cx: p.w as i32, cy: p.h as i32 }, ptOffset: POINT { x: p.at.0, y: p.at.1 }, hbmpDragImage: picture, crColorKey: COLORREF(u32::MAX) };
        let done = CoCreateInstance::<_, IDragSourceHelper>(&CLSID_DragDropHelper, None, CLSCTX_INPROC_SERVER).and_then(|h| h.InitializeFromBitmap(&how, data));
        if done.is_err() { let _ = DeleteObject(picture.into()); } // else it belongs to Windows now
        done
    }
}

/// Starts a real drag of these files, for this and for other programs. On the thread of the window, while the left button is down.
/// Returns when the user let go: "copy", "move", "link" or "none".
/// Messages of the thread are handled meanwhile. Whoever takes the files moves or copies them, nothing is deleted here.
pub fn drag(hwnd: i64, cargo: &Cargo) -> Result<String, String> {
    let held = |key: u16| unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
    // The buttons may be swapped. Windows would wait for a release that has been.
    if !held(VK_LBUTTON.0) && !held(VK_RBUTTON.0) { return Ok("none".into()); }
    let owner = (hwnd != 0).then_some(HWND(hwnd as *mut c_void));
    unsafe { OleInitialize(None) }.map_err(|_| "Dragging does not work right now.")?;
    let ended = cargo.data().and_then(|data| {
        // With a picture of ours Windows shows that. Without one it draws its own: a large sheet that hides what one aims at.
        if let Some(p) = &cargo.1 { if let Err(e) = dress(&data, p) { eprintln!("mac_into_pc: the picture for dragging was refused: {e}"); } }
        // Without a drag source of our own Windows takes its own.
        unsafe { SHDoDragDrop(owner, &data, None::<&IDropSource>, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK) }.map_err(|e| sentence(e.code()))
    });
    unsafe { OleUninitialize() };
    let effect = ended?;
    Ok(if effect.contains(DROPEFFECT_MOVE) { "move" } else if effect.contains(DROPEFFECT_COPY) { "copy" } else if effect.contains(DROPEFFECT_LINK) { "link" } else { "none" }.into())
}

// ---------- Get Info ----------
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Info {
    pub path: String, pub name: String, pub type_name: String, pub is_dir: bool,
    pub size: u64, pub size_on_disk: u64, pub files: u32, pub folders: u32,
    /// The counting was stopped after 5 seconds.
    pub partly: bool,
    pub created: u64, pub modified: u64, pub opened: u64,
    pub read_only: bool, pub hidden: bool, pub opens_with: Option<String>, pub width: Option<u32>, pub height: Option<u32>,
}

pub fn info(path: &str) -> Result<Info, String> {
    if crate::folder::is_special(path) || path.starts_with("shell:") { return Err("There is nothing more to say about this.".into()); }
    let p = full(path)?;
    let v = verb(&p); // exactly this name, also when it ends in a dot
    let m = fs::metadata(&v).or_else(|_| fs::symlink_metadata(&v)).map_err(|e| if e.raw_os_error() == Some(5) { "You do not have access to this item." } else { GONE })?;
    let (is_dir, a) = (m.is_dir(), m.file_attributes());
    let (name, type_name) = with_com(|| Some(if is_dir {
        (dir_name(&p), if p.parent().is_none() { "Drive" } else { "Folder" }.to_string())
    } else {
        let (words, shown) = Types::default().of(&p.file_name()?.to_string_lossy());
        (shown, words)
    })).ok_or(NO_ANSWER)?;
    let (created, modified, opened) = times(&m);
    let mut sum = Sum { until: Instant::now() + Duration::from_secs(5), cluster: cluster(&p), size: 0, on_disk: 0, files: 0, folders: 0, partly: false };
    if is_dir { sum.folder(&v) } else { sum.file(&v, m.len()); sum.files = 0; }
    // Much of a drive is closed to us, but Windows knows what is used.
    if let Some((free, total)) = space(&p).filter(|_| p.parent().is_none()) { (sum.size, sum.on_disk) = (total.saturating_sub(free), total.saturating_sub(free)); }
    // The size of a picture stands in the file, and opening it would download it.
    let readable = !is_dir && Facts::of(&v).is_ok_and(|f| !f.online_only);
    let picture = if readable && kind_by_name(&p) == Some(FileKind::Image) { read_head(&v, PICTURE_HEAD).ok().and_then(|b| header_size(&b)) } else { None };
    Ok(Info {
        path: text(&p), name, type_name, is_dir, size: sum.size, size_on_disk: sum.on_disk, files: sum.files, folders: sum.folders, partly: sum.partly, created, modified, opened,
        read_only: !is_dir && a & FILE_ATTRIBUTE_READONLY.0 != 0, // on folders it means something else
        hidden: a & FILE_ATTRIBUTE_HIDDEN.0 != 0, opens_with: if is_dir { None } else { program(&p) }, width: picture.map(|s| s.0), height: picture.map(|s| s.1),
    })
}

struct Sum { until: Instant, cluster: u64, size: u64, on_disk: u64, files: u32, folders: u32, partly: bool }
impl Sum {
    fn file(&mut self, p: &Path, size: u64) {
        self.size += size;
        self.on_disk += used(p, size, self.cluster);
        self.files += 1;
    }
    fn folder(&mut self, start: &Path) {
        let mut open = vec![start.to_path_buf()];
        while let Some(dir) = open.pop() {
            for e in fs::read_dir(dir).into_iter().flatten().map_while(Result::ok) {
                if Instant::now() > self.until { self.partly = true; return; }
                let Ok(m) = e.metadata() else { continue };
                if m.is_dir() { self.folders += 1; open.push(e.path()); } else if !m.file_type().is_symlink() { self.file(&e.path(), m.len()); }
            }
        }
    }
}

/// The room it takes: less than its size when it is compressed, nothing when it is only in the cloud.
pub(crate) fn used(p: &Path, size: u64, cluster: u64) -> u64 {
    let mut high = 0;
    let low = unsafe { GetCompressedFileSizeW(&HSTRING::from(p), Some(&mut high)) };
    let used = if low == u32::MAX { size } else { (u64::from(high) << 32) | u64::from(low) };
    used.div_ceil(cluster) * cluster
}

pub(crate) fn cluster(p: &Path) -> u64 {
    let (mut sectors, mut bytes) = (0, 0);
    let root = p.ancestors().last().map(|r| HSTRING::from(format!("{}\\", text(r).trim_end_matches('\\')))).unwrap_or_default();
    match unsafe { GetDiskFreeSpaceW(&root, Some(&mut sectors), Some(&mut bytes), None, None) } { Ok(()) => u64::from(sectors) * u64::from(bytes), Err(_) => 0 }.max(1)
}

/// The program a double click starts, by its own name. Asks for the ending only. Programs open themselves.
pub(crate) fn program(p: &Path) -> Option<String> {
    let ending = p.extension()?.to_string_lossy().to_lowercase();
    if ["exe", "com", "bat", "cmd", "msi", "lnk", "url"].contains(&ending.as_str()) { return None; }
    let (mut name, mut n) = ([0u16; 128], 128u32);
    unsafe { AssocQueryStringW(ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_NOTRUNCATE, ASSOCSTR_FRIENDLYAPPNAME, &HSTRING::from(format!(".{ending}")), None, Some(PWSTR(name.as_mut_ptr())), &mut n) }.ok().ok()?;
    Some(String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0)?]).trim().to_string()).filter(|n| !n.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::Temp;
    use std::cell::{Cell, RefCell};
    use std::io::Write;

    thread_local! { static BIN: RefCell<Option<PathBuf>> = const { RefCell::new(None) }; }

    /// Stands in for the bin of Windows: a folder of the test with the same names and notes. Without one a test fails.
    pub(super) fn to_bin(who: Who, paths: &[PathBuf], expected: &[Stamp]) -> Result<Ran, String> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let bin = BIN.with_borrow(|b| b.clone()).expect("this test has no bin");
        let mut job = Job::new(who, FILEOPERATION_FLAGS(0), "put into the Trash")?;
        for (i, p) in paths.iter().enumerate() {
            let binned = bin.join(format!("$R{:06}{}", NEXT.fetch_add(1, SeqCst), parts(&p.file_name().unwrap().to_string_lossy(), p.is_dir()).1));
            let path: Vec<u8> = text(p).encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
            let mut note = [2u64, 0, 0].iter().flat_map(|n| n.to_le_bytes()).collect::<Vec<u8>>();
            note.extend((path.len() as u32 / 2).to_le_bytes());
            note.extend(path);
            fs::write(note_of(&binned).unwrap(), note).unwrap();
            job.put(p, &binned)?;
            if let Some(s) = expected.get(i) { job.expect(s, None); }
        }
        Ok(job.go())
    }

    type Hook = Box<dyn FnMut(&Path)>;
    thread_local! {
        /// Runs right before Windows takes an item, and before a ZIP gets its name: the user is quicker.
        pub(super) static HOOK: RefCell<Option<Hook>> = const { RefCell::new(None) };
        /// What Windows says about an item that did not go because the user skipped it.
        pub(super) static SKIP: Cell<Option<HRESULT>> = const { Cell::new(None) };
        /// Everything in this folder counts as another drive.
        static OTHER_DRIVE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
    }
    pub(super) fn as_other_drive(p: &Path, id: Id) -> Id {
        if OTHER_DRIVE.with_borrow(|d| d.as_ref().is_some_and(|d| p.starts_with(d))) { Id { volume: !id.volume, ..id } } else { id }
    }

    /// Stands in for the clipboard.
    pub(super) mod clip {
        use super::*;
        thread_local! { static CLIP: RefCell<Option<(Vec<u8>, bool)>> = const { RefCell::new(None) }; }
        pub(crate) fn put(_: Option<HWND>, files: &[u8], cut: bool) -> Result<(), String> { CLIP.set(Some((files.to_vec(), cut))); Ok(()) }
        pub(crate) fn take(_: Option<HWND>) -> Result<(Vec<u8>, bool, u32), String> { CLIP.with_borrow(|c| c.clone()).map(|(f, cut)| (f, cut, 0)).ok_or_else(|| "There are no files to paste.".into()) }
        pub(crate) fn clear(_: Option<HWND>, _: u32) { CLIP.set(None); }
    }

    struct Desk { t: Temp, h: History }
    impl Desk {
        fn new() -> Desk {
            let t = Temp::new();
            BIN.set(Some(t.dir("$Recycle.Bin")));
            Desk { t, h: History(Mutex::new(Vec::new())) }
        }
        fn act(&self, what: What, paths: &[&Path], to: Option<&Path>, name: Option<&str>) -> Result<Vec<String>, String> {
            act_with(&self.h, None, 0, what, &paths.iter().map(|p| text(p)).collect::<Vec<_>>(), to.map(text).as_deref(), name)
        }
        fn undo(&self) -> Result<Vec<String>, String> { self.act(What::Undo, &[], None, None) }
    }
    fn names(dir: &Path) -> Vec<String> {
        let mut n: Vec<String> = fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).filter(|n| n != "$Recycle.Bin").collect();
        n.sort();
        n
    }

    #[test]
    fn two_of_one_name_keep_apart_in_a_zip() {
        let t = Temp::new();
        let mut all = Vec::new();
        for (dir, name) in [("a", "Plan.txt"), ("b", "plan.txt"), ("c", "plan.tar.gz"), ("d", "plan.tar.gz"), ("e", "Room.x"), ("f", "Room.x")] {
            let p = t.0.join(dir).join(name);
            if dir < "e" { fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(&p, dir).unwrap(); } else { fs::create_dir_all(&p).unwrap(); fs::write(p.join("in"), dir).unwrap(); }
            all.push(p);
        }
        let mut names: Vec<String> = contents(&all).unwrap().into_iter().map(|(n, ..)| n).collect();
        names.sort();
        assert_eq!(names, ["Plan.txt", "Room.x", "Room.x 2", "Room.x 2/in", "Room.x/in", "plan 2.tar.gz", "plan 2.txt", "plan.tar.gz"]);
    }

    #[test]
    fn copy_move_new_folder_and_back() {
        let d = Desk::new();
        let (a, b, one, two) = (d.t.file("a.txt", "first"), d.t.file("b.txt", "second"), d.t.dir("One"), d.t.dir("Two"));
        fs::create_dir(one.join("inner")).unwrap();
        fs::write(one.join("inner").join("c.txt"), "x").unwrap();
        assert_eq!(d.act(What::Copy, &[&a, &one], Some(&two), None).unwrap(), [text(&two.join("a.txt")), text(&two.join("One"))]);
        assert!(a.exists() && two.join("One/inner/c.txt").exists());
        assert_eq!(d.undo().unwrap(), Vec::<String>::new());
        assert!(names(&two).is_empty());
        assert_eq!(d.act(What::Move, &[&a, &b], Some(&two), None).unwrap().len(), 2);
        assert_eq!((names(&two), names(&d.t.0)), (vec!["a.txt".into(), "b.txt".into()], vec!["One".into(), "Two".into()]));
        assert_eq!(d.undo().unwrap(), [text(&a), text(&b)]);
        assert_eq!(fs::read_to_string(&a).unwrap(), "first");
        let made = d.act(What::NewFolder, &[], Some(&two), None).unwrap();
        assert_eq!(made, [text(&two.join("New Folder"))]);
        assert_eq!(d.act(What::NewFolder, &[], Some(&two), None).unwrap(), [text(&two.join("New Folder 2"))]);
        assert_eq!(d.act(What::NewFolder, &[], Some(&two), Some("Plans ")).unwrap(), [text(&two.join("Plans"))]);
        for _ in 0..3 { d.undo().unwrap(); }
        assert!(names(&two).is_empty());
        assert_eq!(d.undo().unwrap_err(), "There is nothing to undo.");
        // Moving into the same folder leaves everything as it is.
        assert_eq!(d.act(What::Move, &[&a], Some(&d.t.0), None).unwrap(), [text(&a)]);
        assert_eq!(d.act(What::Move, &[&one], Some(&one.join("inner")), None).unwrap_err(), "A folder cannot be put into itself.");
        assert_eq!(d.act(What::Copy, &[&d.t.0.join("gone")], Some(&two), None).unwrap_err(), GONE);
        assert!(d.undo().is_err());
    }

    #[test]
    fn what_was_there_before_is_not_taken_back() {
        let d = Desk::new();
        let (from, to) = (d.t.dir("from"), d.t.dir("to"));
        for dir in [&from, &to] { fs::create_dir(dir.join("Plans")).unwrap(); }
        fs::write(from.join("Plans/new.txt"), "x").unwrap();
        fs::write(to.join("Plans/old.txt"), "x").unwrap();
        d.act(What::Copy, &[&from.join("Plans")], Some(&to), None).unwrap();
        assert_eq!(names(&to.join("Plans")), ["new.txt", "old.txt"]);
        assert!(d.undo().unwrap_err().starts_with("This cannot be undone"));
        assert_eq!(names(&to.join("Plans")), ["new.txt", "old.txt"]);
    }

    // ---------- our own windows ----------
    /// Answers in turn, writes down what it hears, and has enough after so many files.
    #[derive(Default)]
    struct Told { answers: Mutex<Vec<Option<Choice>>>, asked: Mutex<Vec<Clash>>, went: Mutex<Vec<(PathBuf, Option<PathBuf>, bool)>>, tasks: Mutex<Vec<Task>>, files: AtomicU32, enough: Option<u32>, ends: AtomicU32, far: AtomicU32 }
    impl Talk for Told {
        fn begins(&self, t: Task) { lock(&self.tasks).push(t); }
        fn goes(&self, done: u32, of: u32) { self.far.fetch_max((done * 100).checked_div(of).unwrap_or(0), SeqCst); }
        fn at(&self, _: &Path) { self.files.fetch_add(1, SeqCst); }
        fn ends(&self) { self.ends.fetch_add(1, SeqCst); }
        fn stops(&self) -> bool { self.enough.is_some_and(|n| self.files.load(SeqCst) >= n) }
        fn taken(&self, c: &Clash) -> Option<Choice> { lock(&self.asked).push(c.clone()); let mut a = lock(&self.answers); if a.is_empty() { None } else { a.remove(0) } }
        fn went(&self, was: &Path, now: Option<&Path>, copy: bool) { lock(&self.went).push((was.into(), now.map(Path::to_path_buf), copy)); }
    }
    fn told(answers: &[(How, bool)]) -> Arc<Told> { Arc::new(Told { answers: Mutex::new(answers.iter().map(|(how, all)| Some(Choice { how: *how, all: *all })).collect()), ..Told::default() }) }
    impl Desk {
        fn tell(&self, t: &Arc<Told>, what: What, paths: &[&Path], to: Option<&Path>) -> Result<Vec<String>, String> {
            let talk: Arc<dyn Talk> = t.clone();
            act_with(&self.h, Some(&talk), 0, what, &paths.iter().map(|p| text(p)).collect::<Vec<_>>(), to.map(text).as_deref(), None)
        }
        /// Two folders with "a.txt" and "b.txt" in both, "new …" in the first and "old …" in the second.
        fn two(&self) -> (PathBuf, PathBuf) {
            let (from, to) = (self.t.dir("from"), self.t.dir("to"));
            for n in ["a.txt", "b.txt"] { fs::write(from.join(n), format!("new {n}")).unwrap(); fs::write(to.join(n), format!("old {n}")).unwrap(); }
            (from, to)
        }
        fn binned(&self) -> Vec<String> {
            let bin = self.t.0.join("$Recycle.Bin");
            let mut all: Vec<String> = names(&bin).iter().filter(|n| n.starts_with("$R")).filter_map(|n| fs::read_to_string(bin.join(n)).ok()).collect();
            all.sort();
            all
        }
    }
    fn said(p: PathBuf) -> String { fs::read_to_string(p).unwrap_or_else(|_| "(gone)".into()) }

    #[test]
    fn a_taken_name_keep_both() {
        for what in [What::Copy, What::Move] {
            let d = Desk::new();
            let (from, to) = d.two();
            let t = told(&[(How::Both, false), (How::Both, false)]);
            assert_eq!(d.tell(&t, what, &[&from.join("a.txt"), &from.join("b.txt")], Some(&to)).unwrap(), [text(&to.join("a 2.txt")), text(&to.join("b 2.txt"))]);
            assert_eq!((names(&to), said(to.join("a.txt")), said(to.join("a 2.txt"))), (["a 2.txt", "a.txt", "b 2.txt", "b.txt"].map(String::from).to_vec(), "old a.txt".into(), "new a.txt".into()));
            let asked = lock(&t.asked).clone();
            assert_eq!(asked.iter().map(|c| (c.moves, c.more, c.is_dir, c.there.clone())).collect::<Vec<_>>(), [(what == What::Move, true, false, to.join("a.txt")), (what == What::Move, false, false, to.join("b.txt"))]);
            d.undo().unwrap();
            assert_eq!((names(&to), said(to.join("a.txt")), said(from.join("a.txt"))), (["a.txt", "b.txt"].map(String::from).to_vec(), "old a.txt".into(), "new a.txt".into()));
        }
    }

    #[test]
    fn a_taken_name_replace() {
        for what in [What::Copy, What::Move] {
            let d = Desk::new();
            let (from, to) = d.two();
            let t = told(&[(How::Replace, false)]);
            assert_eq!(d.tell(&t, what, &[&from.join("a.txt")], Some(&to)).unwrap(), [text(&to.join("a.txt"))]);
            assert_eq!((names(&to), said(to.join("a.txt")), said(to.join("b.txt"))), (["a.txt", "b.txt"].map(String::from).to_vec(), "new a.txt".into(), "old b.txt".into()));
            // What was replaced is in the bin, and Undo puts everything back.
            assert_eq!((d.binned(), from.join("a.txt").exists()), (vec!["old a.txt".to_string()], what == What::Copy));
            d.undo().unwrap();
            assert_eq!((names(&to), said(to.join("a.txt")), said(from.join("a.txt"))), (["a.txt", "b.txt"].map(String::from).to_vec(), "old a.txt".into(), "new a.txt".into()));
            assert!(!d.binned().contains(&"old a.txt".to_string()));
        }
    }

    #[test]
    fn a_taken_name_stop_and_for_all() {
        let d = Desk::new();
        let (from, to) = d.two();
        let c = from.join("c.txt");
        fs::write(&c, "new c.txt").unwrap();
        let (a, b) = (from.join("a.txt"), from.join("b.txt"));
        // Stop: nothing at all is done, also not what was answered before.
        for answers in [&[(How::Stop, false)][..], &[(How::Replace, false), (How::Stop, false)]] {
            assert_eq!(d.tell(&told(answers), What::Move, &[&c, &a, &b], Some(&to)).unwrap_err(), "");
            assert_eq!((names(&from), names(&to), d.binned().len()), (["a.txt", "b.txt", "c.txt"].map(String::from).to_vec(), ["a.txt", "b.txt"].map(String::from).to_vec(), 0));
        }
        // One answer for all of them.
        let t = told(&[(How::Replace, true)]);
        d.tell(&t, What::Copy, &[&a, &b, &c], Some(&to)).unwrap();
        assert_eq!((lock(&t.asked).len(), said(to.join("a.txt")), said(to.join("b.txt")), said(to.join("c.txt"))), (1, "new a.txt".into(), "new b.txt".into(), "new c.txt".into()));
        assert_eq!(d.binned(), ["old a.txt", "old b.txt"]);
        d.undo().unwrap();
        assert_eq!((names(&to), said(to.join("a.txt")), said(to.join("b.txt"))), (["a.txt", "b.txt"].map(String::from).to_vec(), "old a.txt".into(), "old b.txt".into()));
        let t = told(&[(How::Both, true)]);
        d.tell(&t, What::Copy, &[&a, &b, &c], Some(&to)).unwrap();
        assert_eq!((lock(&t.asked).len(), names(&to)), (1, ["a 2.txt", "a.txt", "b 2.txt", "b.txt", "c.txt"].map(String::from).to_vec()));
    }

    #[test]
    fn a_taken_name_nobody_answers() {
        // Windows asks then. In a test it says yes to itself, so this only shows that our side does not stand in its way.
        let d = Desk::new();
        let (from, to) = d.two();
        let t = told(&[]);
        let _ = d.tell(&t, What::Copy, &[&from.join("a.txt"), &from.join("b.txt")], Some(&to));
        assert_eq!((lock(&t.asked).len(), names(&to).len(), said(from.join("a.txt"))), (1, 2, "new a.txt".into()));
        // Two of one name from two folders: both arrive, and nobody has to be asked.
        let (one, other) = (d.t.dir("one"), d.t.dir("other"));
        for (dir, words) in [(&one, "first"), (&other, "second")] { fs::write(dir.join("same.txt"), words).unwrap(); }
        let t = told(&[]);
        d.tell(&t, What::Move, &[&one.join("same.txt"), &other.join("same.txt")], Some(&to)).unwrap();
        assert_eq!((lock(&t.asked).len(), said(to.join("same.txt")), said(to.join("same 2.txt"))), (0, "first".into(), "second".into()));
    }

    #[test]
    fn replacing_a_locked_file_and_one_in_use() {
        let d = Desk::new();
        let (from, to) = d.two();
        let lock_it = |p: &Path, on| { let mut r = fs::metadata(p).unwrap().permissions(); r.set_readonly(on); fs::set_permissions(p, r).unwrap(); };
        // Read only on both sides: replaced all the same, and the old one is in the bin with its mark.
        lock_it(&to.join("a.txt"), true);
        lock_it(&from.join("a.txt"), true);
        d.tell(&told(&[(How::Replace, false)]), What::Copy, &[&from.join("a.txt")], Some(&to)).unwrap();
        assert_eq!((said(to.join("a.txt")), d.binned(), said(from.join("a.txt"))), ("new a.txt".into(), vec!["old a.txt".to_string()], "new a.txt".into()));
        d.undo().unwrap();
        assert_eq!(said(to.join("a.txt")), "old a.txt");
        // In use: the old one is untouched, the new one lies beside it, and there is a word about it.
        let held = OpenOptions::new().read(true).share_mode(1).open(to.join("b.txt")).unwrap();
        let e = d.tell(&told(&[(How::Replace, false)]), What::Copy, &[&from.join("b.txt")], Some(&to)).unwrap_err();
        assert_eq!(e, "One item could not be replaced, so both are there now.");
        assert_eq!((said(to.join("b.txt")), said(to.join("b 2.txt")), said(from.join("b.txt"))), ("old b.txt".into(), "new b.txt".into(), "new b.txt".into()));
        drop(held);
        for p in [to.join("a.txt"), from.join("a.txt")] { lock_it(&p, false); }
        for n in names(&d.t.0.join("$Recycle.Bin")) { lock_it(&d.t.0.join("$Recycle.Bin").join(n), false); }
    }

    #[test]
    fn a_file_that_changes_before_it_is_replaced_stays() {
        let d = Desk::new();
        let (from, to) = d.two();
        let old = to.join("a.txt");
        // The user saves the old one right before it would go into the bin.
        let (aim, mut once) = (old.clone(), true);
        HOOK.set(Some(Box::new(move |p| if once && same(p, &aim) { once = false; fs::write(&aim, "saved just now, and longer").unwrap(); })));
        let r = d.tell(&told(&[(How::Replace, false)]), What::Copy, &[&from.join("a.txt")], Some(&to));
        HOOK.set(None);
        println!("{r:?} {:?} {:?}", names(&to), d.binned());
        let everything: Vec<String> = names(&to).iter().map(|n| said(to.join(n))).chain(d.binned()).collect();
        for words in ["saved just now, and longer", "new a.txt"] { assert!(everything.iter().any(|e| e == words), "{everything:?}"); }
    }

    #[test]
    fn folders_of_the_same_name() {
        let d = Desk::new();
        let (from, to) = (d.t.dir("from"), d.t.dir("to"));
        for (dir, own) in [(&from, "new"), (&to, "old")] {
            fs::create_dir(dir.join("Plans")).unwrap();
            for n in [own, "both"] { fs::write(dir.join("Plans").join(format!("{n}.txt")), own).unwrap(); }
        }
        let plans = from.join("Plans");
        // Replace: what only the old one had is in the bin, not mixed in and not lost.
        d.tell(&told(&[(How::Replace, false)]), What::Copy, &[&plans], Some(&to)).unwrap();
        assert_eq!((names(&to), names(&to.join("Plans"))), (vec!["Plans".into()], ["both.txt", "new.txt"].map(String::from).to_vec()));
        d.undo().unwrap();
        assert_eq!((names(&to), names(&to.join("Plans")), said(to.join("Plans/both.txt"))), (vec!["Plans".into()], ["both.txt", "old.txt"].map(String::from).to_vec(), "old".into()));
        d.tell(&told(&[(How::Both, false)]), What::Copy, &[&plans], Some(&to)).unwrap();
        assert_eq!(names(&to), ["Plans", "Plans 2"]);
        d.undo().unwrap();
        // Merge works for two folders only: for a file it keeps both.
        d.tell(&told(&[(How::Merge, false)]), What::Copy, &[&plans], Some(&to)).unwrap();
        assert_eq!(names(&to.join("Plans")), ["both.txt", "new.txt", "old.txt"]);
        fs::write(from.join("x.txt"), "new").unwrap();
        fs::write(to.join("x.txt"), "old").unwrap();
        d.tell(&told(&[(How::Merge, false)]), What::Copy, &[&from.join("x.txt")], Some(&to)).unwrap();
        assert_eq!((said(to.join("x.txt")), said(to.join("x 2.txt"))), ("old".into(), "new".into()));
    }

    #[test]
    fn a_folder_into_itself_and_over_its_own_parent() {
        let d = Desk::new();
        let outer = d.t.dir("Box");
        fs::create_dir_all(outer.join("in/Box")).unwrap();
        fs::write(outer.join("in/Box/deep.txt"), "deep").unwrap();
        fs::write(outer.join("top.txt"), "top").unwrap();
        for what in [What::Copy, What::Move] {
            let t = told(&[(How::Replace, true)]);
            assert_eq!(d.tell(&t, what, &[&outer], Some(&outer.join("in"))).unwrap_err(), "A folder cannot be put into itself.");
            // "Box" from deep inside would replace the "Box" it lies in: with that it would go into the bin itself.
            let e = d.tell(&t, what, &[&outer.join("in/Box")], Some(&d.t.0)).unwrap_err();
            assert!(e == "This item lies inside the folder that it would replace." && e.len() < 90);
            assert_eq!((said(outer.join("top.txt")), said(outer.join("in/Box/deep.txt")), d.binned().len()), ("top".into(), "deep".into(), 0));
        }
    }

    #[test]
    fn stopped_after_the_file_under_way() {
        for what in [What::Copy, What::Move] {
            let d = Desk::new();
            let (from, to) = (d.t.dir("from"), d.t.dir("to"));
            for i in 0..6 { fs::write(from.join(format!("{i}.txt")), format!("words {i}")).unwrap(); }
            let all: Vec<PathBuf> = names(&from).iter().map(|n| from.join(n)).collect();
            let t = Arc::new(Told { enough: Some(3), ..Told::default() });
            let r = d.tell(&t, what, &all.iter().map(PathBuf::as_path).collect::<Vec<_>>(), Some(&to));
            assert_eq!(r.unwrap_err(), "");
            let came = names(&to);
            println!("{what:?}: {came:?} came");
            assert!((1..6).contains(&came.len()));
            // Each file is whole, and each is somewhere.
            for i in 0..6 {
                let (n, words) = (format!("{i}.txt"), format!("words {i}"));
                let (a, b) = (said(from.join(&n)), said(to.join(&n)));
                assert!(if what == What::Copy { a == words && (b == words || b == "(gone)") } else { (a == words) != (b == words) }, "{n}: {a} {b}");
            }
            assert_eq!((t.ends.load(SeqCst), lock(&t.tasks).len()), (1, 1));
            d.undo().unwrap();
            assert_eq!((names(&from).len(), names(&to).len()), (6, 0));
        }
        // In the middle of a folder.
        let d = Desk::new();
        let (from, to) = (d.t.dir("Big"), d.t.dir("to"));
        for i in 0..8 { fs::write(from.join(format!("{i}.txt")), format!("words {i}")).unwrap(); }
        let t = Arc::new(Told { enough: Some(4), ..Told::default() });
        assert_eq!(d.tell(&t, What::Copy, &[&from], Some(&to)).unwrap_err(), "");
        let came = names(&to.join("Big")).len();
        println!("{came} of 8 in the folder");
        assert!(came < 8 && names(&from).len() == 8);
        println!("undo: {:?}", d.undo());
        assert_eq!(names(&from).len(), 8);
    }

    #[test]
    fn stopped_while_files_are_replaced() {
        for what in [What::Copy, What::Move] {
            let d = Desk::new();
            let (from, to) = (d.t.dir("from"), d.t.dir("to"));
            for i in 0..6 { for (dir, age) in [(&from, "new"), (&to, "old")] { fs::write(dir.join(format!("{i}.txt")), format!("{age} {i}")).unwrap(); } }
            let all: Vec<PathBuf> = names(&from).iter().map(|n| from.join(n)).collect();
            let t = Arc::new(Told { enough: Some(3), answers: Mutex::new(vec![Some(Choice { how: How::Replace, all: true })]), ..Told::default() });
            assert_eq!(d.tell(&t, what, &all.iter().map(PathBuf::as_path).collect::<Vec<_>>(), Some(&to)).unwrap_err(), "");
            // No "0 2.txt": what came has the place of the old one, and that is in the bin. The others were not touched.
            assert_eq!(names(&to), (0..6).map(|i| format!("{i}.txt")).collect::<Vec<_>>());
            let came = (0..6).filter(|i| said(to.join(format!("{i}.txt"))) == format!("new {i}")).count();
            println!("{what:?}: {came} came");
            assert!((1..6).contains(&came));
            assert_eq!(d.binned(), (0..came).map(|i| format!("old {i}")).collect::<Vec<_>>());
            for i in 0..6 {
                let (a, b) = (said(from.join(format!("{i}.txt"))), said(to.join(format!("{i}.txt"))));
                assert_eq!((a, b), (if what == What::Move && i < came { "(gone)".into() } else { format!("new {i}") }, format!("{} {i}", if i < came { "new" } else { "old" })));
            }
            d.undo().unwrap();
            for i in 0..6 { assert_eq!((said(from.join(format!("{i}.txt"))), said(to.join(format!("{i}.txt")))), (format!("new {i}"), format!("old {i}"))); }
        }
        // One file, stopped while it is copied: it still takes its place.
        let d = Desk::new();
        let (from, to) = d.two();
        let t = Arc::new(Told { enough: Some(1), answers: Mutex::new(vec![Some(Choice { how: How::Replace, all: false })]), ..Told::default() });
        d.tell(&t, What::Copy, &[&from.join("a.txt")], Some(&to)).unwrap();
        assert_eq!((names(&to), said(to.join("a.txt")), d.binned()), (vec!["a.txt".into(), "b.txt".into()], "new a.txt".into(), vec!["old a.txt".to_string()]));
    }

    #[test]
    fn half_a_folder_replaces_none() {
        let sets = |d: &Desk| {
            let (from, to) = (d.t.dir("from").join("Set"), d.t.dir("to"));
            for (dir, age) in [(&from, "new"), (&to.join("Set"), "old")] { fs::create_dir_all(dir).unwrap(); for i in 0..8 { fs::write(dir.join(format!("{i}.txt")), format!("{age} {i}")).unwrap(); } }
            (from, to)
        };
        let told = |n: u32| Arc::new(Told { enough: Some(n), answers: Mutex::new(vec![Some(Choice { how: How::Replace, all: false })]), ..Told::default() });
        let all = |dir: &Path, age: &str| (0..8).all(|i| said(dir.join(format!("{i}.txt"))) == format!("{age} {i}"));
        let d = Desk::new();
        let (from, to) = sets(&d);
        let word = d.tell(&told(4), What::Copy, &[&from], Some(&to)).unwrap_err();
        assert!(word.ends_with('.') && word.len() < 90, "{word}");
        assert_eq!(names(&to), ["Set", "Set 2"]);
        assert!(all(&to.join("Set"), "old") && all(&from, "new") && !all(&to.join("Set 2"), "new") && d.binned().is_empty());
        d.undo().unwrap();
        assert!(names(&to) == ["Set"] && all(&to.join("Set"), "old") && all(&from, "new"));
        // Moved on its drive a folder goes in one piece: whoever says stop then is too late, and it takes its place.
        let d = Desk::new();
        let (from, to) = sets(&d);
        d.tell(&told(1), What::Move, &[&from], Some(&to)).unwrap();
        assert!(names(&to) == ["Set"] && all(&to.join("Set"), "new") && !from.exists());
        d.undo().unwrap();
        assert!(names(&to) == ["Set"] && all(&to.join("Set"), "old") && all(&from, "new"));
    }

    #[test]
    fn our_windows_hear_how_far_it_is_and_where_things_went() {
        let d = Desk::new();
        let (a, to) = (d.t.file("a.txt", "x"), d.t.dir("to"));
        let big = d.t.0.join("big.bin");
        fs::write(&big, vec![7u8; 6_000_000]).unwrap();
        let t = told(&[]);
        d.tell(&t, What::Copy, &[&a, &big], Some(&to)).unwrap();
        let task = lock(&t.tasks)[0].clone();
        assert_eq!((task.verb, task.to, task.paths.len()), ("copied", Some(to.clone()), 2));
        println!("{} % heard", t.far.load(SeqCst));
        assert!(t.far.load(SeqCst) > 0);
        assert_eq!(*lock(&t.went), [(a.clone(), Some(to.join("a.txt")), true), (big.clone(), Some(to.join("big.bin")), true)]);
        // Moved, renamed, into the bin and back: each step is told.
        let t = told(&[(How::Replace, false)]);
        d.tell(&t, What::Move, &[&a], Some(&to)).unwrap();
        let steps = lock(&t.went).clone();
        println!("{steps:#?}");
        assert_eq!(steps.iter().fold(a.clone(), |at, s| if s.0 == at && !s.2 { s.1.clone().unwrap_or_default() } else { at }), to.join("a.txt"));
        let t = told(&[]);
        d.tell(&t, What::Undo, &[], None).unwrap();
        let steps = lock(&t.went).clone();
        assert_eq!(steps.iter().fold(to.join("a.txt"), |at, s| if s.0 == at && !s.2 { s.1.clone().unwrap_or_default() } else { at }), a);
    }

    #[test]
    fn duplicates_get_names_like_on_the_mac() {
        let d = Desk::new();
        let (a, dir) = (d.t.file("Plan.v2.pdf", "x"), d.t.dir("Rooms.old"));
        let made = |p: &Path| d.act(What::Duplicate, &[p], None, None).unwrap()[0].rsplit('\\').next().unwrap().to_string();
        assert_eq!((made(&a), made(&a), made(&d.t.0.join("Plan.v2 copy.pdf"))), ("Plan.v2 copy.pdf".into(), "Plan.v2 copy 2.pdf".into(), "Plan.v2 copy 3.pdf".into()));
        assert_eq!((made(&dir), made(&dir)), ("Rooms.old copy".into(), "Rooms.old copy 2".into()));
        // Copied into its own folder is the same.
        assert_eq!(d.act(What::Copy, &[&a, &dir], Some(&d.t.0), None).unwrap(), [text(&d.t.0.join("Plan.v2 copy 4.pdf")), text(&d.t.0.join("Rooms.old copy 3"))]);
        let mut taken = HashSet::new();
        let mut next = |n: &str, is_dir| copy_name(&d.t.0, n, is_dir, &mut taken);
        assert_eq!((next("a.tar.gz", false), next(".gitignore", false), next("photo copy", true), next("x copyright", true)), ("a copy.tar.gz".into(), ".gitignore copy".into(), "photo copy".into(), "x copyright copy".into()));
        assert_eq!(next("A.TAR.GZ", false), "A copy 2.TAR.GZ");
    }

    #[test]
    fn renaming() {
        let d = Desk::new();
        let (a, link) = (d.t.file("a.txt", "x"), d.t.file("Tool.lnk", "x"));
        d.t.file("b.txt", "x");
        for bad in ["a\\b", "a/b", "a:b", "a*", "a?", "\"a\"", "<a", "a>", "a|b"] { assert!(d.act(What::Rename, &[&a], None, Some(bad)).unwrap_err().contains("signs"), "{bad}"); }
        for bad in ["", "  ", "...", "nul", "COM1.txt", &"x".repeat(300)] { let e = d.act(What::Rename, &[&a], None, Some(bad)).unwrap_err(); assert!(e.ends_with('.') && e.len() <= 90, "{bad}: {e}"); }
        assert_eq!(d.act(What::Rename, &[&link], None, Some("Other")).unwrap(), [text(&d.t.0.join("Other.lnk"))]);
        assert_eq!(d.act(What::Rename, &[&d.t.0.join("Other.lnk")], None, Some("Third.LNK")).unwrap(), [text(&d.t.0.join("Third.LNK"))]);
        let hides = with_com(|| Some(Types::default().of("a.txt").1 == "a")).unwrap();
        let (typed, taken) = if hides { ("A", "b") } else { ("A.txt", "B.TXT") };
        assert_eq!(d.act(What::Rename, &[&a], None, Some(taken)).unwrap_err(), "There is an item with this name already.");
        assert_eq!(d.act(What::Rename, &[&a], None, Some(typed)).unwrap(), [text(&d.t.0.join("A.txt"))]);
        assert_eq!(names(&d.t.0), ["A.txt", "Third.LNK", "b.txt"]);
        for _ in 0..3 { d.undo().unwrap(); }
        assert_eq!(names(&d.t.0), ["Tool.lnk", "a.txt", "b.txt"]);
    }

    #[test]
    fn a_hidden_ending_stays() {
        let new = |old: &str, typed: &str| with_ending(old, typed.into());
        assert_eq!((new("Plan.pdf", "Plan 2"), new("Plan.pdf", "Plan 2.PDF"), new("Plan.pdf", "Plan v1.2")), ("Plan 2.pdf".into(), "Plan 2.PDF".into(), "Plan v1.2.pdf".into()));
        assert_eq!((new("a.tar.gz", "b.tar"), new("no ending", "x")), ("b.tar.gz".into(), "x".into()));
        // And on the disk, as Windows is set right now.
        let d = Desk::new();
        let plan = d.t.file("Plan.pdf", "x");
        let hides = with_com(|| Some(Types::default().of("Plan.pdf").1 == "Plan")).unwrap();
        assert_eq!(d.act(What::Rename, &[&plan], None, Some("Plan 2")).unwrap(), [text(&d.t.0.join(if hides { "Plan 2.pdf" } else { "Plan 2" }))]);
        // Get Info shows the whole name: what is typed there is meant, and the bytes stay.
        let note = d.t.file("note.txt", "x");
        assert_eq!(d.act(What::RenameWhole, &[&note], None, Some("note.md")).unwrap(), [text(&d.t.0.join("note.md"))]);
        assert_eq!(said(d.t.0.join("note.md")), "x");
        d.undo().unwrap();
        assert!(note.exists());
    }

    #[test]
    fn trash_put_back_and_undo() {
        let d = Desk::new();
        let (a, sub) = (d.t.file("a.txt", "x"), d.t.dir("Sub"));
        let inner = sub.join("i.txt");
        fs::write(&inner, "inside").unwrap();
        d.act(What::Trash, &[&a, &sub], None, None).unwrap();
        assert!(names(&d.t.0).is_empty());
        d.undo().unwrap();
        assert_eq!((names(&d.t.0), fs::read_to_string(&inner).unwrap()), (vec!["Sub".into(), "a.txt".into()], "inside".into()));
        d.act(What::Trash, &[&inner], None, None).unwrap();
        fs::remove_dir(&sub).unwrap(); // its folder is gone when it comes back
        let bin = d.t.0.join("$Recycle.Bin");
        let binned: Vec<PathBuf> = names(&bin).iter().filter(|n| n.starts_with("$R")).map(|n| bin.join(n)).collect();
        assert_eq!((binned.len(), origin(&binned[0])), (1, Some(inner.clone())));
        assert_eq!(d.act(What::Trash, &[&binned[0]], None, None).unwrap_err(), "This is in the Trash already.");
        assert_eq!(d.act(What::PutBack, &[&binned[0]], None, None).unwrap(), [text(&inner)]);
        assert!(inner.exists() && names(&bin).is_empty(), "{:?}", names(&bin));
        d.undo().unwrap();
        assert!(!inner.exists());
        assert!(d.act(What::PutBack, &[&a], None, None).is_err() && a.exists());
        assert_eq!(d.act(What::EmptyTrash, &[], None, None).unwrap_err(), "Not in a test.");
    }

    #[test]
    fn cut_copy_and_paste() {
        let d = Desk::new();
        let (a, b, to) = (d.t.file("a \u{E4}.txt", "x"), d.t.file("b.txt", "x"), d.t.dir("to"));
        assert_eq!(d.act(What::ClipPaste, &[], Some(&to), None).unwrap_err(), "There are no files to paste.");
        d.act(What::ClipCopy, &[&a, &b], None, None).unwrap();
        for _ in 0..2 { assert_eq!(d.act(What::ClipPaste, &[], Some(&d.t.0), None).unwrap().len(), 2); }
        assert_eq!(names(&d.t.0).len(), 7);
        d.act(What::ClipCut, &[&a], None, None).unwrap();
        assert_eq!(d.act(What::ClipPaste, &[], Some(&to), None).unwrap(), [text(&to.join("a \u{E4}.txt"))]);
        assert!(!a.exists() && d.act(What::ClipPaste, &[], Some(&to), None).is_err());
        let bytes = drop_bytes(&[a.clone(), b.clone()]);
        assert_eq!((dropped_paths(&bytes), &bytes[bytes.len() - 4..]), (vec![a, b], &[0u8; 4][..]));
        assert_eq!(dropped_paths(b"\x14\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0C:\\a\0C:\\b\0\0"), [PathBuf::from("C:\\a"), PathBuf::from("C:\\b")]);
        for bad in [&b""[..], &[255; 30], &[20, 0, 0, 0]] { assert!(dropped_paths(bad).is_empty()); }
    }

    #[test]
    fn a_zip_with_every_name() {
        let d = Desk::new();
        let odd = ["-rf.txt", "@list.txt", "Zahnr\u{E4}der \u{65E5}\u{672C}.txt", "a;b & c%PATH%.txt"].map(|n| d.t.file(n, "content"));
        let other = d.t.dir("Other room");
        fs::write(other.join("deep.txt"), "x").unwrap();
        let mut all: Vec<&Path> = odd.iter().map(PathBuf::as_path).collect();
        let deep = other.join("deep.txt");
        all.push(&deep);
        let zip = d.act(What::Compress, &all, Some(&d.t.0), None).unwrap();
        assert_eq!(zip, [text(&d.t.0.join("Archive.zip"))]);
        assert_eq!(d.act(What::Compress, &[&other], None, None).unwrap(), [text(&d.t.0.join("Other room.zip"))]);
        assert_eq!(d.act(What::Compress, &[&other], None, None).unwrap(), [text(&d.t.0.join("Other room 2.zip"))]);
        // Every name stands in the file as it is, in UTF-8.
        let b = fs::read(&zip[0]).unwrap();
        for name in ["-rf.txt", "@list.txt", "Zahnr\u{E4}der \u{65E5}\u{672C}.txt", "a;b & c%PATH%.txt", "deep.txt"] {
            assert!(b.windows(name.len()).any(|w| w == name.as_bytes()), "{name}");
        }
    }

    #[test]
    fn a_shortcut_leads_to_its_file() {
        let d = Desk::new();
        let a = d.t.file("a.txt", "x");
        let made = d.act(What::Shortcut, &[&a], None, None).unwrap();
        assert_eq!(made, [text(&d.t.0.join("a.txt - Shortcut.lnk"))]);
        assert!(crate::folder::target(Path::new(&made[0])).is_some_and(|t| same(&t, &a)));
        d.undo().unwrap();
        assert_eq!(names(&d.t.0), ["a.txt"]);
    }

    #[test]
    fn twenty_steps_back() {
        let h = History(Mutex::new(Vec::new()));
        let step = |i: usize| Did { made: vec![Stamp { path: PathBuf::from(i.to_string()), id: None, size: 0, modified: 0, inside: Inside::NotAsked }], ..Did::default() };
        h.add(Did::default());
        for i in 0..25 { h.add(step(i)); }
        let l = lock(&h.0);
        assert_eq!((l.len(), l[0].clone()), (20, step(5)));
    }

    #[test]
    fn facts_for_get_info() {
        let t = Temp::new();
        let sub = t.dir("Sub");
        fs::write(sub.join("a.bin"), vec![7u8; 5000]).unwrap();
        t.file("b.txt", "123");
        let i = info(&text(&t.0)).unwrap();
        assert_eq!((i.is_dir, i.size, i.files, i.folders, i.partly, i.type_name.as_str()), (true, 5003, 2, 1, false, "Folder"));
        assert!(i.size_on_disk >= 5003 && i.modified > 1_700_000_000 && i.opens_with.is_none());
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend([0, 0, 2, 128, 0, 0, 1, 224]);
        fs::write(t.0.join("p.png"), png).unwrap();
        let i = info(&text(&t.0.join("p.png"))).unwrap();
        assert_eq!((i.width, i.height, i.files, i.size), (Some(640), Some(480), 0, 24));
        assert_eq!(info(&text(&t.0.join("gone"))).unwrap_err(), GONE);
        assert!(info("mac_into_pc:trash").is_err());
    }

    #[test]
    fn drives_and_data_objects() {
        let d = Desk::new();
        let (a, b) = (d.t.file("a.txt", "x"), d.t.dir("B"));
        let root = d.t.0.ancestors().last().unwrap().to_path_buf();
        assert_eq!(d.act(What::Eject, &[&root], None, None).unwrap_err(), "This drive cannot be ejected.");
        assert!(d.act(What::Trash, &[&root], None, None).is_err() && d.act(What::Rename, &[&root], None, Some("x")).is_err());
        let ok = Cell::new(false);
        with_com(|| { ok.set(load(&[text(&a), text(&b)], &|| {}).is_ok_and(|c| c.data().is_ok()) && load(&[], &|| {}).is_err() && load(&[text(&d.t.0.join("gone"))], &|| {}).is_err()); Some(()) });
        assert!(ok.get());
        assert!(!has_dialog(HWND(std::ptr::dangling_mut())));
    }

    // ---------- the wrong file, and undo in doubt ----------
    /// The Windows rules for names are off with `verb`.
    fn put(p: &Path, content: &str) { fs::write(verb(p), content).unwrap(); }
    fn read(p: &Path) -> String { fs::read_to_string(verb(p)).unwrap() }
    fn binned(d: &Desk) -> Vec<PathBuf> { let b = d.t.0.join("$Recycle.Bin"); names(&b).iter().filter(|n| n.starts_with("$R")).map(|n| b.join(n)).collect() }

    #[test]
    fn never_the_neighbour_with_almost_the_same_name() {
        for tail in [".", " ", " .", ". "] {
            let d = Desk::new();
            let (src, dst) = (d.t.dir("src"), d.t.dir("dst"));
            let odd = [src.join(format!("report.txt{tail}")), src.join(format!("Plans{tail}"))];
            put(&src.join("report.txt"), "PRECIOUS");
            put(&odd[0], "odd one");
            for (p, inner) in [(src.join("Plans"), "PRECIOUS"), (odd[1].clone(), "odd one")] { fs::create_dir(verb(&p)).unwrap(); put(&p.join("inner.txt"), inner); }
            // They are listed as they are, and so is what lies in them.
            let list = |p: &Path| crate::folder::list(&text(p), true).unwrap().items.into_iter().map(|e| e.path).collect::<Vec<_>>();
            for p in &odd { assert!(list(&src).contains(&text(p)), "{p:?}"); }
            assert_eq!(list(&odd[1]), [text(&odd[1].join("inner.txt"))]);
            assert_eq!(info(&text(&odd[0])).unwrap().size, 7);
            for p in odd.iter().chain([&odd[1].join("inner.txt")]) {
                for what in [What::Copy, What::Move, What::Drop, What::Trash, What::Rename, What::Duplicate, What::ClipCut, What::Compress, What::Shortcut, What::Open, What::PutBack] {
                    let to = matches!(what, What::Copy | What::Move | What::Drop).then_some(&*dst);
                    let e = d.act(what, &[p], to, if what == What::Rename { Some("new.txt") } else { None }).unwrap_err();
                    assert_eq!(e, ODD, "{what:?} {p:?}");
                }
                assert!(load(&[text(p)], &|| {}).is_err() && check(What::Trash, &[text(p)], None, &|| {}).is_err());
                assert!(with_com(|| Some(opened(p).is_err() && Opener::default().item(p).is_err())).unwrap());
            }
            assert!(d.act(What::Copy, &[&src.join("report.txt")], Some(&odd[1]), None).is_err());
            // Hidden deep in a folder that is compressed: no ZIP with the wrong content.
            assert!(d.act(What::Compress, &[&src], Some(&dst), None).is_err());
            assert_eq!([read(&src.join("report.txt")), read(&odd[0]), read(&src.join("Plans/inner.txt").components().collect::<PathBuf>()), read(&odd[1].join("inner.txt"))], ["PRECIOUS", "odd one", "PRECIOUS", "odd one"]);
            assert!(names(&dst).is_empty() && binned(&d).is_empty() && names(&src).len() == 4);
            let _ = (fs::remove_file(verb(&odd[0])), fs::remove_dir_all(verb(&odd[1])));
        }
    }

    #[test]
    fn only_whole_paths() {
        let d = Desk::new();
        let a = d.t.file("a.txt", "x");
        for bad in ["", "a.txt", ".", "\\Windows", "C:a.txt", "C:\\Users\\..", "C:\\.\\a", "C:\\a\\\\b", "C:\\a.txt:stream", "\\\\.\\C:", "\\\\server", "mac_into_pc:trash", "shell:Downloads"] {
            let e = d.act(What::Trash, &[Path::new(bad)], None, None).unwrap_err();
            assert!(e.ends_with('.') && e.len() <= 90, "{bad}: {e}");
            assert!(d.act(What::Copy, &[&a], Some(Path::new(bad)), None).is_err() && d.act(What::Open, &[Path::new(bad)], None, None).is_err(), "{bad}");
        }
        assert!(a.exists());
    }

    #[test]
    fn undo_after_put_back_leaves_what_was_there() {
        let d = Desk::new();
        let sub = d.t.dir("Sub");
        fs::write(sub.join("old.txt"), "binned").unwrap();
        d.act(What::Trash, &[&sub], None, None).unwrap();
        fs::create_dir(&sub).unwrap();
        fs::write(sub.join("MINE.txt"), "was here before").unwrap();
        d.act(What::PutBack, &[&binned(&d)[0]], None, None).unwrap();
        assert_eq!(names(&sub), ["MINE.txt", "old.txt"]);
        assert!(d.undo().unwrap_err().starts_with("This cannot be undone"));
        assert_eq!(names(&sub), ["MINE.txt", "old.txt"]);
    }

    #[test]
    fn undo_touches_nothing_that_was_changed() {
        let d = Desk::new();
        let (a, src, dst) = (d.t.file("a.txt", "orig"), d.t.dir("src"), d.t.dir("dst"));
        fs::create_dir(src.join("deep")).unwrap();
        fs::write(src.join("deep").join("one.txt"), "1").unwrap();
        let refused = || { assert_eq!(d.undo().unwrap_err(), CHANGED); assert!(binned(&d).is_empty()); };
        // The same size and time, but another file.
        d.act(What::Copy, &[&a], Some(&dst), None).unwrap();
        let copy = dst.join("a.txt");
        let time = fs::metadata(&copy).unwrap().modified().unwrap();
        fs::rename(&copy, dst.join("kept.txt")).unwrap();
        fs::write(&copy, "mine").unwrap();
        fs::File::options().write(true).open(&copy).unwrap().set_modified(time).unwrap();
        refused();
        fs::remove_file(&copy).unwrap();
        d.act(What::Copy, &[&a], Some(&dst), None).unwrap();
        fs::write(&copy, "HOURS OF WORK").unwrap();
        refused();
        assert_eq!(fs::read_to_string(&copy).unwrap(), "HOURS OF WORK");
        let new = PathBuf::from(&d.act(What::NewFolder, &[], Some(&dst), None).unwrap()[0]);
        fs::write(new.join("thesis.docx"), "work").unwrap();
        refused();
        for (name, content) in [("new.txt", "x"), ("one.txt", "22")] {
            let to = PathBuf::from(&d.act(What::Duplicate, &[&src], None, None).unwrap()[0]);
            fs::write(to.join("deep").join(name), content).unwrap();
            refused();
            assert_eq!(fs::read_to_string(to.join("deep").join(name)).unwrap(), content);
        }
        for what in [What::Shortcut, What::Compress] {
            let made = d.act(what, &[&a], Some(&dst), None).unwrap();
            fs::OpenOptions::new().append(true).open(&made[0]).unwrap().write_all(b"!").unwrap();
            refused();
        }
        // One of two was changed: both stay.
        let b = d.t.file("b.txt", "b");
        let two = d.act(What::Duplicate, &[&a, &b], None, None).unwrap();
        fs::write(&two[1], "changed").unwrap();
        refused();
        assert!(two.iter().all(|p| Path::new(p).exists()));
        // What nobody touched does go.
        let to = d.act(What::Duplicate, &[&src], None, None).unwrap();
        d.undo().unwrap();
        assert!(!Path::new(&to[0]).exists() && src.join("deep").join("one.txt").exists());
    }

    #[test]
    fn undo_of_a_move_replaces_nothing() {
        let d = Desk::new();
        let (a, dst) = (d.t.file("a.txt", "orig"), d.t.dir("dst"));
        d.act(What::Move, &[&a], Some(&dst), None).unwrap();
        fs::write(&a, "NEW FILE").unwrap();
        assert_eq!(d.undo().unwrap_err(), TAKEN);
        assert_eq!([fs::read_to_string(&a).unwrap(), fs::read_to_string(dst.join("a.txt")).unwrap()], ["NEW FILE", "orig"]);
        // Another file stands where the moved one was put.
        let b = d.t.file("b.txt", "orig");
        d.act(What::Move, &[&b], Some(&dst), None).unwrap();
        fs::rename(dst.join("b.txt"), dst.join("c.txt")).unwrap();
        fs::write(dst.join("b.txt"), "other").unwrap();
        assert_eq!(d.undo().unwrap_err(), CHANGED);
        // Work in the moved file goes back with it.
        let e = d.t.file("e.txt", "orig");
        d.act(What::Move, &[&e], Some(&dst), None).unwrap();
        fs::write(dst.join("e.txt"), "more work").unwrap();
        d.undo().unwrap();
        assert_eq!(fs::read_to_string(&e).unwrap(), "more work");
        // And from the bin.
        d.act(What::Trash, &[&e], None, None).unwrap();
        fs::write(&e, "newer").unwrap();
        assert_eq!(d.undo().unwrap_err(), TAKEN);
        assert_eq!(fs::read_to_string(&e).unwrap(), "newer");
    }

    #[test]
    fn a_skipped_item_keeps_its_note() {
        let d = Desk::new();
        let a = d.t.file("a.txt", "the binned one");
        d.act(What::Trash, &[&a], None, None).unwrap();
        let r = binned(&d).remove(0);
        fs::write(&a, "newer").unwrap();
        // The user knows that he skipped it: no word.
        for says in [COPYENGINE_S_USER_IGNORED, S_OK] {
            let held = OpenOptions::new().read(true).share_mode(1).open(&r).unwrap(); // so it cannot go
            SKIP.set(Some(says));
            let skipped = d.act(What::PutBack, &[&r], None, None);
            SKIP.set(None);
            drop(held);
            assert_eq!(skipped.unwrap_err(), "");
            assert!(r.exists() && note_of(&r).unwrap().exists());
            assert_eq!(fs::read_to_string(&a).unwrap(), "newer");
        }
        fs::remove_file(&a).unwrap();
        d.act(What::PutBack, &[&r], None, None).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "the binned one");
        assert!(!r.exists() && !note_of(&r).unwrap().exists());
        // Half of a folder comes back: the other half still has its note.
        let sub = d.t.dir("Sub");
        for n in ["one.txt", "two.txt"] { fs::write(sub.join(n), n).unwrap(); }
        d.act(What::Trash, &[&sub], None, None).unwrap();
        let r = binned(&d).remove(0);
        fs::create_dir(&sub).unwrap();
        let held = OpenOptions::new().read(true).share_mode(1).open(r.join("two.txt")).unwrap();
        let half = d.act(What::PutBack, &[&r], None, None);
        assert!(r.join("two.txt").exists() && note_of(&r).unwrap().exists());
        assert!(!half.unwrap_err().is_empty());
        drop(held);
    }

    #[test]
    fn what_failed_is_counted() {
        let d = Desk::new();
        let (dst, all) = (d.t.dir("dst"), ["a.txt", "b.txt", "c.txt"].map(|n| d.t.file(n, "x")));
        let held = OpenOptions::new().read(true).share_mode(0).open(&all[1]).unwrap();
        let refs: Vec<&Path> = all.iter().map(PathBuf::as_path).collect();
        assert_eq!(d.act(What::Move, &refs, Some(&dst), None).unwrap_err(), "1 of 3 items could not be moved.");
        assert_eq!((names(&dst), all[1].exists()), (vec!["a.txt".into(), "c.txt".into()], true));
        assert_eq!(d.act(What::Move, &[&all[1]], Some(&dst), None).unwrap_err(), "Another program is using this item. Close it there and try again.");
        drop(held);
        d.undo().unwrap(); // those that went come back
        assert!(names(&dst).is_empty() && all.iter().all(|p| p.exists()));
    }

    #[test]
    fn a_drop_moves_on_its_drive_and_copies_to_another() {
        let d = Desk::new();
        let (near, far, inbox) = (d.t.file("near.txt", "x"), d.t.dir("stick"), d.t.dir("inbox"));
        OTHER_DRIVE.set(Some(far.clone()));
        fs::write(far.join("far.txt"), "x").unwrap();
        let both = [near.as_path(), &far.join("far.txt")];
        assert_eq!(d.act(What::Drop, &both, Some(&inbox), Some("")).unwrap().len(), 2);
        assert!(!near.exists() && far.join("far.txt").exists() && names(&inbox) == ["far.txt", "near.txt"]);
        d.undo().unwrap(); // one step for both
        assert!(near.exists() && names(&inbox).is_empty());
        d.act(What::Drop, &[&near], Some(&far), None).unwrap();
        assert!(near.exists() && far.join("near.txt").exists());
        d.undo().unwrap();
        d.act(What::Drop, &[&near], Some(&inbox), Some("copy")).unwrap();
        assert!(near.exists() && inbox.join("near.txt").exists());
        d.undo().unwrap();
        d.act(What::Drop, &[&near], Some(&far), Some("move")).unwrap();
        assert!(!near.exists());
        d.undo().unwrap();
        // Onto its own folder: nothing, or a copy with Ctrl.
        assert_eq!(d.act(What::Drop, &[&near], Some(&d.t.0), None).unwrap(), [text(&near)]);
        assert_eq!(d.act(What::Drop, &[&near], Some(&d.t.0), Some("copy")).unwrap(), [text(&d.t.0.join("near copy.txt"))]);
        assert!(d.act(What::Drop, &[&near], Some(&inbox), Some("link")).is_err() && d.act(What::Drop, &[&near], None, None).is_err());
        OTHER_DRIVE.set(None);
    }

    #[test]
    fn long_paths_and_short_names_are_done_told_and_undone() {
        let d = Desk::new();
        let (mut deep, dst) = (d.t.dir("deep"), d.t.dir("dst"));
        while text(&deep).len() < 330 { deep.push("folder with a long name 0123456789"); }
        fs::create_dir_all(verb(&deep)).unwrap();
        let f = deep.join("a.txt");
        put(&f, "long");
        assert_eq!(d.act(What::Copy, &[&f], Some(&dst), None).unwrap(), [text(&dst.join("a.txt"))]);
        d.undo().unwrap();
        assert!(names(&dst).is_empty() && read(&f) == "long");
        assert_eq!(d.act(What::Rename, &[&f], None, Some("b.txt")).unwrap(), [text(&deep.join("b.txt"))]);
        d.undo().unwrap();
        assert_eq!((read(&f), is_there(&deep.join("b.txt"))), ("long".into(), false));
        assert_eq!(d.act(What::Move, &[&f], Some(&dst), None).unwrap(), [text(&dst.join("a.txt"))]);
        d.undo().unwrap();
        assert!(names(&dst).is_empty() && read(&f) == "long");
        let s = d.t.dir("Some long folder name");
        let x = s.join("Another long file name.text");
        fs::write(&x, "x").unwrap();
        let mut b = [0u16; 600];
        let n = unsafe { windows::Win32::Storage::FileSystem::GetShortPathNameW(&HSTRING::from(x.as_path()), Some(&mut b)) } as usize;
        let short = PathBuf::from(String::from_utf16_lossy(&b[..n]));
        println!("short names on this drive: {}", !same(&short, &x));
        assert_eq!(d.act(What::Move, &[&short], Some(&dst), None).unwrap(), [text(&dst.join("Another long file name.text"))]);
        assert_eq!(d.undo().unwrap(), [text(&x)]);
        let _ = fs::remove_dir_all(verb(&d.t.0.join("deep")));
    }

    #[test]
    fn spaces_at_the_start_stay() {
        let d = Desk::new();
        let (src, dst) = (d.t.dir("src"), d.t.dir("dst"));
        let (spaced, plain) = (src.join("  same.txt"), src.join("same.txt"));
        fs::write(&spaced, "SPACED").unwrap();
        fs::write(&plain, "PLAIN").unwrap();
        for what in [What::Copy, What::Move] {
            assert_eq!(d.act(what, &[&spaced, &plain], Some(&dst), None).unwrap().len(), 2, "{what:?}");
            assert_eq!([fs::read_to_string(dst.join("  same.txt")).unwrap(), fs::read_to_string(dst.join("same.txt")).unwrap()], ["SPACED", "PLAIN"]);
            d.undo().unwrap();
            assert!(names(&dst).is_empty() && names(&src) == ["  same.txt", "same.txt"]);
        }
    }

    #[test]
    fn two_hundred_files_with_hard_names() {
        let d = Desk::new();
        let (src, dst) = (d.t.dir("src"), d.t.dir("dst"));
        for i in 0..200usize {
            let n = match i % 8 { 0 => format!("\u{A97}\u{AC1}\u{A9C}\u{AB0}\u{ABE}\u{AA4}\u{AC0} {i}.txt"), 1 => format!("\u{1F389} party {i}.jpg"), 2 => format!("it's a 'test' {i}.md"), 3 => format!("100% %PATH% {i}.txt"),
                4 => format!("many   spaces  {i} .txt"), 5 => format!("$(whoami) `x` {i};&.txt"), 6 => format!("-rf {i}.tar.gz"), _ => format!("@list {i} [a]{{b}}^!.txt") };
            fs::write(src.join(n), format!("content {i}")).unwrap();
        }
        let all = |dir: &Path| names(dir).into_iter().map(|n| { let c = fs::read_to_string(dir.join(&n)).unwrap(); (n, c) }).collect::<Vec<_>>();
        let before = all(&src);
        let paths: Vec<PathBuf> = before.iter().map(|(n, _)| src.join(n)).collect();
        let refs: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        assert_eq!(d.act(What::Copy, &refs, Some(&dst), None).unwrap().len(), 200);
        assert!(all(&dst) == before && all(&src) == before);
        d.undo().unwrap();
        d.act(What::Move, &refs, Some(&dst), None).unwrap();
        assert!(all(&dst) == before && names(&src).is_empty());
        d.undo().unwrap();
        assert!(all(&src) == before && names(&dst).is_empty());
        d.act(What::Trash, &refs, None, None).unwrap();
        assert!(names(&src).is_empty());
        d.undo().unwrap();
        assert!(all(&src) == before);
    }

    #[test]
    fn a_file_goes_with_its_folder() {
        let p = |s: &str| PathBuf::from(s);
        assert_eq!(outer(&[p("C:\\a\\b.txt"), p("C:\\A"), p("C:\\ab"), p("C:\\ab")]), [p("C:\\A"), p("C:\\ab")]);
    }

    // ---------- somebody works while a job runs ----------
    /// Runs once, when Windows takes the item number `n` of what follows.
    fn when(n: usize, mut then: impl FnMut() + 'static) {
        let mut at = 0;
        HOOK.set(Some(Box::new(move |_| { at += 1; if at == n { then(); } })));
    }
    fn over() { HOOK.set(None); }

    #[test]
    fn work_during_a_copy_is_not_undone() {
        let d = Desk::new();
        let (all, dst) = (["a.txt", "b.txt", "c.txt"].map(|n| d.t.file(n, n)), d.t.dir("dst"));
        let refs: Vec<&Path> = all.iter().map(PathBuf::as_path).collect();
        let first = dst.join("a.txt");
        let f = first.clone();
        when(3, move || fs::write(&f, "WORK during the copy").unwrap());
        d.act(What::Copy, &refs, Some(&dst), None).unwrap();
        over();
        assert_eq!(d.undo().unwrap_err(), CHANGED);
        assert_eq!((fs::read_to_string(&first).unwrap(), binned(&d).len()), ("WORK during the copy".into(), 0));
        // In a folder: Windows reports it before it is filled. 1 is the folder, 2 and 3 its files, 4 the last file.
        let src = d.t.dir("src");
        for n in ["one.txt", "two.txt"] { fs::write(src.join(n), n).unwrap(); }
        for (round, name) in ["one.txt", "new.txt"].into_iter().enumerate() {
            let to = d.t.dir(&format!("to{round}"));
            let f = to.join("src").join(name);
            when(4, move || fs::write(&f, "WORK").unwrap());
            d.act(What::Copy, &[&src, &all[0]], Some(&to), None).unwrap();
            over();
            assert_eq!(d.undo().unwrap_err(), CHANGED);
            assert_eq!((fs::read_to_string(to.join("src").join(name)).unwrap(), binned(&d).len()), ("WORK".into(), 0));
        }
        // Put back, and changed while the next one comes.
        d.act(What::Trash, &refs, None, None).unwrap();
        let l = binned(&d);
        let f = all[0].clone();
        when(3, move || fs::write(&f, "WORK").unwrap());
        d.act(What::PutBack, &l.iter().map(PathBuf::as_path).collect::<Vec<_>>(), None, None).unwrap();
        over();
        assert_eq!((d.undo().unwrap_err(), fs::read_to_string(&all[0]).unwrap()), (CHANGED.into(), "WORK".into()));
    }

    #[test]
    fn work_during_an_undo_is_left_alone() {
        let d = Desk::new();
        let all = ["a.txt", "b.txt", "c.txt"].map(|n| d.t.file(n, n));
        let refs: Vec<&Path> = all.iter().map(PathBuf::as_path).collect();
        for middle in [1, 2] {
            let made: Vec<PathBuf> = d.act(What::Duplicate, &refs, None, None).unwrap().iter().map(PathBuf::from).collect();
            let (f, before) = (made[middle].clone(), binned(&d).len());
            when(1, move || fs::write(&f, "WORK while undo runs").unwrap());
            assert_eq!(d.undo().unwrap_err(), "1 of 3 items changed meanwhile and were left alone.");
            over();
            assert_eq!(made.iter().map(|p| p.exists()).collect::<Vec<_>>(), (0..3).map(|i| i == middle).collect::<Vec<_>>());
            assert_eq!((fs::read_to_string(&made[middle]).unwrap(), binned(&d).len()), ("WORK while undo runs".into(), before + 2));
            assert_eq!(d.undo().unwrap_err(), "There is nothing to undo.");
            fs::remove_file(&made[middle]).unwrap();
        }
        // The old place is taken while the others go back, from a folder and from the bin.
        let dst = d.t.dir("dst");
        for (what, to) in [(What::Move, Some(&*dst)), (What::Trash, None)] {
            d.act(what, &refs, to, None).unwrap();
            let f = all[2].clone();
            when(1, move || fs::write(&f, "NEW").unwrap());
            assert_eq!(d.undo().unwrap_err(), "1 of 3 items changed meanwhile and were left alone.");
            over();
            assert_eq!(all.each_ref().map(|p| fs::read_to_string(p).unwrap()), ["a.txt", "b.txt", "NEW"]);
            fs::write(&all[2], "c.txt").unwrap();
        }
        // One alone.
        let new = d.act(What::NewFolder, &[], None, None).err().map(|_| d.act(What::NewFolder, &[], Some(&dst), None).unwrap()).unwrap();
        let f = Path::new(&new[0]).join("in.txt");
        when(1, move || fs::write(&f, "WORK").unwrap());
        assert_eq!(d.undo().unwrap_err(), CHANGED);
        over();
        assert!(Path::new(&new[0]).join("in.txt").exists());
    }

    #[test]
    fn an_undo_that_cannot_work_does_not_block_the_others() {
        let d = Desk::new();
        let (room, dst, b) = (d.t.dir("Room"), d.t.dir("dst"), d.t.file("b.txt", "b"));
        let a = room.join("a.txt");
        fs::write(&a, "a").unwrap();
        d.act(What::Move, &[&a], Some(&dst), None).unwrap();
        fs::remove_dir(&room).unwrap();
        assert_eq!(d.undo().unwrap(), [text(&a)]); // its folder is made again
        // A file has the name of the folder now.
        d.act(What::Rename, &[&b], None, Some("first.txt")).unwrap();
        d.act(What::Move, &[&a], Some(&dst), None).unwrap();
        fs::remove_dir(&room).unwrap();
        fs::write(&room, "a file").unwrap();
        for _ in 0..2 { assert!(d.undo().unwrap_err().ends_with('.')); }
        assert!(dst.join("a.txt").exists());
        assert!(d.undo().is_ok() && b.exists());
        // In use: it can be tried again.
        d.act(What::Move, &[&b], Some(&dst), None).unwrap();
        let held = OpenOptions::new().read(true).share_mode(1).open(dst.join("b.txt")).unwrap();
        assert!(d.undo().is_err());
        drop(held);
        assert_eq!(d.undo().unwrap(), [text(&b)]);
    }

    #[test]
    fn names_that_get_lost_on_the_way_to_another_drive() {
        let d = Desk::new();
        let (src, stick, near) = (d.t.dir("src"), d.t.dir("stick"), d.t.dir("near"));
        OTHER_DRIVE.set(Some(stick.clone()));
        let deep = src.join("deep");
        fs::create_dir(&deep).unwrap();
        for tail in ["", ".", " "] { put(&deep.join(format!("report.txt{tail}")), tail); }
        assert_eq!(d.act(What::Move, &[&src], Some(&stick), None).unwrap_err(), ODD_INSIDE);
        assert_eq!(d.act(What::Drop, &[&src], Some(&stick), Some("move")).unwrap_err(), ODD_INSIDE);
        assert!(names(&stick).is_empty() && ["", ".", " "].iter().all(|t| read(&deep.join(format!("report.txt{t}"))) == **t));
        // On its own drive the folder goes as a whole.
        d.act(What::Move, &[&src], Some(&near), None).unwrap();
        d.undo().unwrap();
        for tail in [".", " "] { assert_eq!(read(&deep.join(format!("report.txt{tail}"))), tail); fs::remove_file(verb(&deep.join(format!("report.txt{tail}")))).unwrap(); }
        d.act(What::Move, &[&src], Some(&stick), None).unwrap();
        // Back again: such a name has come meanwhile.
        let late = stick.join("src").join("late.");
        put(&late, "late");
        assert_eq!(d.undo().unwrap_err(), ODD_INSIDE);
        assert_eq!(read(&late), "late");
        fs::remove_file(verb(&late)).unwrap();
        d.undo().unwrap();
        assert_eq!(read(&deep.join("report.txt")), "");
        assert!(crosses(Path::new(r"\\pc\c$\a"), Path::new("C:\\b")) && !crosses(&src, &near));
        OTHER_DRIVE.set(None);
    }

    #[test]
    fn a_zip_replaces_nothing() {
        let d = Desk::new();
        let a = d.t.file("a.txt", "x");
        let f = d.t.0.join("a.txt.zip");
        let mine = f.clone();
        when(1, move || fs::write(&mine, "MINE").unwrap());
        assert_eq!(d.act(What::Compress, &[&a], None, None).unwrap(), [text(&d.t.0.join("a.txt 2.zip"))]);
        over();
        assert_eq!((fs::read_to_string(&f).unwrap(), names(&d.t.0)), ("MINE".into(), vec!["a.txt".into(), "a.txt 2.zip".into(), "a.txt.zip".into()]));
        d.undo().unwrap();
        assert_eq!(names(&d.t.0), ["a.txt", "a.txt.zip"]);
        let held = OpenOptions::new().read(true).share_mode(0).open(&a).unwrap();
        assert!(d.act(What::Compress, &[&a], None, None).is_err());
        drop(held);
        assert_eq!(names(&d.t.0), ["a.txt", "a.txt.zip"]); // no half one stays
    }

    #[test]
    fn a_look_says_that_it_goes_on() {
        let d = Desk::new();
        let l: Vec<String> = (0..30).map(|i| text(&d.t.file(&format!("{i}.txt"), "x"))).collect();
        let n = Cell::new(0);
        check(What::Trash, &l, None, &|| n.set(n.get() + 1)).unwrap();
        assert_eq!(n.get(), 30);
        let to = d.act(What::Copy, &l.iter().map(Path::new).collect::<Vec<_>>(), Some(&d.t.dir("dst")), None).unwrap();
        n.set(0);
        lock(&d.h.0)[0].ready(&|| n.set(n.get() + 1)).unwrap();
        assert!(n.get() >= 30 && to.len() == 30);
        assert!(alike(&vec![("a".into(), 1, 123_456_789)], &vec![("a".into(), 1, 130_000_000)]) && !alike(&vec![("a".into(), 1, 123_456_789)], &vec![("a".into(), 1, 123_456_790)]));
    }
}
