//! What a Get Info window tells about one thing: its marks, what is written in it, who may use it, which programs open it,
//! and how much is in a folder. A file that is only in the cloud is never opened for it.
use crate::com::with_com;
use crate::folder::{self, clean, crumbs, dir_name, full, space, text, times, verb, Types};
use crate::ops::{cluster, in_bin, load, program, sentence, used, GONE};
use crate::places::format_of;
use crate::preview::{header_size, kind_by_name, read_head, Facts, PICTURE_HEAD};
use crate::FileKind;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::c_void;
use std::fs::{self, OpenOptions};
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, PROPERTYKEY};
use windows::Win32::Security::{
    EqualSid, GetAce, GetFileSecurityW, GetSecurityDescriptorDacl, GetTokenInformation, IsWellKnownSid, LookupAccountSidW, TokenUser, WinWorldSid, ACCESS_ALLOWED_ACE, ACL,
    DACL_SECURITY_INFORMATION, INHERIT_ONLY_ACE, PSECURITY_DESCRIPTOR, PSID, SID_NAME_USE, SidTypeUser, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::Storage::FileSystem::{
    SetFileAttributesW, FILE_APPEND_DATA, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_DATA, FILE_WRITE_ATTRIBUTES, FILE_WRITE_DATA,
};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, PSFormatForDisplayAlloc, PSGetPropertyKeyFromName, SHGetPropertyStoreFromParsingName, GPS_BESTEFFORT, PDFF_DEFAULT};
use windows::Win32::UI::Shell::{
    IAssocHandler, IObjectWithAppUserModelID, SHAssocEnumHandlers, SHOpenWithDialog, ASSOC_FILTER, ASSOC_FILTER_NONE, ASSOC_FILTER_RECOMMENDED, OAIF_ALLOW_REGISTRATION,
    OAIF_FORCE_REGISTRATION, OAIF_REGISTER_EXT, OPENASINFO,
};

/// What can be told at once. Times in unix seconds.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Details {
    pub path: String,
    /// With its ending.
    pub name: String,
    pub type_name: String,
    pub kind: FileKind,
    pub is_dir: bool,
    pub is_drive: bool,
    /// None for a folder: `count` finds that out.
    pub size: Option<u64>,
    pub on_disk: Option<u64>,
    /// The names of the folders it lies in, from the drive down. For what lies in the bin only ["Trash"]: the folders there are those of Windows.
    pub place: Vec<String>,
    pub created: u64,
    pub modified: u64,
    pub opened: u64,
    pub read_only: bool,
    pub hidden: bool,
    /// Windows lets us change these two.
    pub may_mark: bool,
    pub online_only: bool,
    pub opens_with: Option<String>,
    /// Of a drive.
    pub capacity: Option<u64>,
    pub free: Option<u64>,
    pub format: Option<String>,
}

pub fn details(path: &str) -> Result<Details, String> {
    if folder::is_special(path) || path.starts_with("shell:") { return Err("There is nothing more to say about this.".into()); }
    let p = full(path)?;
    let v = verb(&p);
    let own = fs::symlink_metadata(&v).map_err(|e| if e.raw_os_error() == Some(5) { "You do not have access to this item." } else { GONE })?;
    let m = fs::metadata(&v).unwrap_or_else(|_| own.clone());
    let (is_dir, is_drive, a) = (m.is_dir(), p.parent().is_none(), own.file_attributes());
    let (name, type_name) = with_com(|| Some(if is_dir { (dir_name(&p), if is_drive { "Drive" } else { "Folder" }.to_string()) } else {
        let name = p.file_name()?.to_string_lossy().into_owned();
        (name.clone(), Types::default().of(&name).0)
    })).ok_or("Windows did not answer. Try again.")?;
    // A folder keeps its real name: what is shown may be a translation, and renaming starts from here.
    let name = if is_drive { name } else { p.file_name().map_or(name, |n| n.to_string_lossy().into_owned()) };
    let place = if p.parent().is_some_and(in_bin) { vec!["Trash".into()] } else { p.parent().map(|dir| with_com(|| Some(crumbs(dir).into_iter().map(|c| c.name).collect::<Vec<_>>())).unwrap_or_default()).unwrap_or_default() };
    let (created, modified, opened) = times(&m);
    let room = space(&p).filter(|_| is_drive);
    let taken = room.map(|(free, total)| total.saturating_sub(free));
    let online_only = !is_dir && Facts::of(&v).is_ok_and(|f| f.online_only);
    Ok(Details {
        path: text(&p), name, type_name, is_dir, is_drive, place, created, modified, opened, online_only,
        kind: if is_dir { FileKind::Folder } else { kind_by_name(&p).unwrap_or(FileKind::Other) },
        size: if is_dir { taken } else { Some(m.len()) },
        on_disk: if is_dir { taken } else { Some(used(&v, m.len(), cluster(&p))) },
        read_only: !is_dir && a & FILE_ATTRIBUTE_READONLY.0 != 0, // on folders it means something else
        hidden: a & FILE_ATTRIBUTE_HIDDEN.0 != 0,
        may_mark: !is_drive && allows(&v, FILE_WRITE_ATTRIBUTES.0),
        opens_with: if is_dir { None } else { program(&p) },
        capacity: room.map(|r| r.1), free: room.map(|r| r.0), format: if is_drive { format_of(&p) } else { None },
    })
}

/// Whether Windows would let us do this with it. Nothing is read or changed.
fn allows(v: &Path, what: u32) -> bool {
    OpenOptions::new().access_mode(what).share_mode(7).custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0).open(v).is_ok()
}

/// Read only and hidden. What is None stays.
pub fn mark(path: &str, read_only: Option<bool>, hidden: Option<bool>) -> Result<(), String> {
    let v = verb(&full(path)?);
    let own = fs::symlink_metadata(&v).map_err(|_| GONE)?;
    if own.is_dir() && read_only.is_some() { return Err("Only files can be locked.".into()); }
    let mut a = own.file_attributes();
    for (bit, on) in [(FILE_ATTRIBUTE_READONLY.0, read_only), (FILE_ATTRIBUTE_HIDDEN.0, hidden)] { match on { Some(true) => a |= bit, Some(false) => a &= !bit, None => {} } }
    unsafe { SetFileAttributesW(&HSTRING::from(v.as_path()), if a == 0 { FILE_ATTRIBUTE_NORMAL } else { FILE_FLAGS_AND_ATTRIBUTES(a) }) }.map_err(|e| sentence(e.code()))
}

// ---------- how much is in there ----------
#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq)]
pub struct Count { pub size: u64, pub on_disk: u64, pub files: u32, pub folders: u32 }

/// Everything in these files and folders. Links are not followed. `disk`: also the room it takes, which needs a second look at every file.
/// `go` hears how far it is five times a second, and false from it ends the work.
pub fn count(paths: &[PathBuf], disk: bool, go: &mut dyn FnMut(&Count) -> bool) -> Count {
    let (mut c, mut open, mut last) = (Count::default(), Vec::new(), Instant::now());
    let step = paths.first().map_or(1, |p| cluster(p));
    let file = |c: &mut Count, p: &Path, len: u64| { c.size += len; c.files += 1; if disk { c.on_disk += used(p, len, step); } };
    for p in paths {
        let v = verb(p);
        match fs::metadata(&v) { Ok(m) if m.is_dir() => open.push(v), Ok(m) => file(&mut c, &v, m.len()), Err(_) => {} }
    }
    while let Some(dir) = open.pop() {
        for e in fs::read_dir(dir).into_iter().flatten().map_while(Result::ok) {
            if last.elapsed() > Duration::from_millis(200) { last = Instant::now(); if !go(&c) { return c; } }
            let Ok(m) = e.metadata() else { continue };
            if m.is_dir() { c.folders += 1; open.push(e.path()); } else if !m.file_type().is_symlink() { file(&mut c, &e.path(), m.len()); }
        }
    }
    c
}

// ---------- what is written in it ----------
/// `facts`: name and value. `mine`: what this person may do, in a sentence.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct More { pub facts: Vec<(String, String)>, pub mine: String, pub rights: Vec<Right>, pub programs: Vec<Program> }

/// What needs a look into the file, or an answer from others. May take a second.
pub fn more(path: &str) -> Result<More, String> {
    let p = full(path)?;
    let v = verb(&p);
    let f = Facts::of(&v).map_err(|_| GONE)?;
    let (may_read, may_write) = (allows(&v, FILE_READ_DATA.0), allows(&v, FILE_WRITE_DATA.0 | FILE_APPEND_DATA.0));
    let mine = match (may_read, may_write) { (true, true) => "You can read and write", (true, false) => "You can only read", (false, true) => "You can only write", _ => "You have no access" };
    let facts = if f.is_dir || f.online_only { Vec::new() } else { written(&p) };
    Ok(More { facts, mine: mine.into(), rights: rights(&v), programs: if f.is_dir { Vec::new() } else { programs(&p) } })
}

/// Our words for what Windows calls its properties. Two names in one line are shown as one value: "1024×748".
const WRITTEN: &[(&str, &str)] = &[
    ("Title", "System.Title"), ("Authors", "System.Author"), ("Subject", "System.Subject"), ("Keywords", "System.Keywords"), ("Comment", "System.Comment"),
    ("Version", "System.FileVersion"), ("Product", "System.Software.ProductName"), ("Pages", "System.Document.PageCount"), ("Slides", "System.Document.SlideCount"), ("Words", "System.Document.WordCount"),
    ("Last saved by", "System.Document.LastAuthor"), ("Content created", "System.Document.DateCreated"), ("Company", "System.Company"), ("Copyright", "System.Copyright"),
    ("Dimensions", "System.Image.HorizontalSize|System.Image.VerticalSize"), ("Dimensions", "System.Video.FrameWidth|System.Video.FrameHeight"), ("Resolution", "System.Image.HorizontalResolution"),
    ("Bit depth", "System.Image.BitDepth"), ("Taken", "System.Photo.DateTaken"), ("Device make", "System.Photo.CameraManufacturer"), ("Device model", "System.Photo.CameraModel"), ("Lens model", "System.Photo.LensModel"),
    ("Aperture", "System.Photo.FNumber"), ("Exposure time", "System.Photo.ExposureTime"), ("Focal length", "System.Photo.FocalLength"), ("ISO speed", "System.Photo.ISOSpeed"),
    ("Duration", "System.Media.Duration"), ("Artist", "System.Music.Artist"), ("Album", "System.Music.AlbumTitle"), ("Genre", "System.Music.Genre"), ("Year", "System.Media.Year"),
    ("Frame rate", "System.Video.FrameRate"), ("Video bit rate", "System.Video.TotalBitrate"), ("Audio bit rate", "System.Audio.EncodingBitrate"), ("Sample rate", "System.Audio.SampleRate"), ("Audio channels", "System.Audio.ChannelCount"),
    ("Content Creator", "System.ApplicationName"),
];

fn written(p: &Path) -> Vec<(String, String)> {
    let mut all: Vec<(String, String)> = Vec::new();
    let mut add = |name: &str, value: String| {
        // Windows puts marks for the direction of writing into numbers and dates.
        let value: String = value.chars().filter(|c| !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}') && (!c.is_control() || *c == '\n')).take(400).collect();
        if !value.trim().is_empty() && !all.iter().any(|a| a.0 == name) { all.push((name.into(), value.trim().into())); }
    };
    if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) { if let Some(t) = folder::target(p) { add("Original", text(&t)); } }
    if kind_by_name(p) == Some(FileKind::Pdf) { for (name, value) in pdf(p) { add(name, value); } }
    let found = with_com(|| unsafe {
        let store: IPropertyStore = SHGetPropertyStoreFromParsingName(&HSTRING::from(p), None, GPS_BESTEFFORT).ok()?;
        let one = |name: &str| -> Option<String> {
            let mut key = PROPERTYKEY::default();
            PSGetPropertyKeyFromName(&HSTRING::from(name), &mut key).ok()?;
            let value = store.GetValue(&key).ok()?;
            taken(PSFormatForDisplayAlloc(&key, &value, PDFF_DEFAULT).ok()?)
        };
        Some(WRITTEN.iter().filter_map(|(name, keys)| {
            let parts: Vec<String> = keys.split('|').filter_map(one).filter(|v| v != "0").map(|v| v.trim_end_matches(" pixels").to_string()).collect();
            (parts.len() == keys.split('|').count()).then(|| (*name, parts.join("\u{d7}")))
        }).collect::<Vec<_>>())
    }).unwrap_or_default();
    for (name, value) in found { add(name, value); }
    if kind_by_name(p) == Some(FileKind::Image) { if let Some((w, h)) = read_head(&verb(p), PICTURE_HEAD).ok().and_then(|b| header_size(&b)) { add("Dimensions", format!("{w}\u{d7}{h}")); } }
    if let Some(from) = came_from(p) { add("Where from", from); }
    all
}
unsafe fn taken(s: PWSTR) -> Option<String> {
    let t = s.to_string().ok();
    CoTaskMemFree(Some(s.0 as *const c_void));
    t.filter(|t| !t.is_empty())
}

/// The page a download came from. Browsers write it beside the file, in the mark that makes Windows careful.
fn came_from(p: &Path) -> Option<String> {
    let mut name = verb(p).into_os_string();
    name.push(":Zone.Identifier");
    let mut b = Vec::new();
    fs::File::open(name).ok()?.take(16 * 1024).read_to_end(&mut b).ok()?;
    let words = String::from_utf8_lossy(&b);
    let get = |key: &str| words.lines().find_map(|l| l.strip_prefix(key)).map(str::trim).filter(|u| u.starts_with("http"));
    let (file, page) = (get("HostUrl="), get("ReferrerUrl="));
    let all: Vec<&str> = [file, page.filter(|p| Some(*p) != file)].into_iter().flatten().collect();
    (!all.is_empty()).then(|| all.join("\n"))
}

// ---------- PDF ----------
/// Windows opens PDF files itself but keeps no list of what they say, so a little is read here.
fn pdf(p: &Path) -> Vec<(&'static str, String)> {
    let (start, end) = ends(p).unwrap_or_default();
    let mut all = Vec::new();
    let locked = [&start, &end].iter().any(|b| last(b, b"/Encrypt").is_some());
    let said = |keys: &[&[u8]]| if locked { None } else { keys.iter().find_map(|k| [&end, &start].into_iter().find_map(|b| value(b, k))) };
    if let Some(v) = said(&[b"/Author", b"<dc:creator>"]) { all.push(("Authors", v)); }
    if let Some(v) = start.strip_prefix(b"%PDF-").and_then(|v| v.get(..3)).filter(|v| v[0].is_ascii_digit()) { all.push(("Version", String::from_utf8_lossy(v).into_owned())); }
    if let Some((pages, w, h)) = opened_pdf(p) {
        if pages > 0 { all.push(("Pages", pages.to_string())); }
        if w > 0 { all.push(("Resolution", format!("{w}\u{d7}{h}"))); }
    }
    if !start.is_empty() { all.push(("Security", if locked { "Encrypted" } else { "None" }.into())); }
    if let Some(v) = said(&[b"/Creator", b"<xmp:CreatorTool>"]) { all.push(("Content Creator", v)); }
    if let Some(v) = said(&[b"/Producer", b"<pdf:Producer>"]) { all.push(("Encoding software", v)); }
    all
}
/// The two places where a PDF keeps what is said about all of it.
fn ends(p: &Path) -> Option<(Vec<u8>, Vec<u8>)> {
    const PART: u64 = 256 * 1024;
    let mut f = fs::File::open(verb(p)).ok()?;
    let len = f.metadata().ok()?.len();
    let (mut start, mut end) = (Vec::new(), Vec::new());
    f.by_ref().take(PART).read_to_end(&mut start).ok()?;
    if len > PART { f.seek(SeekFrom::Start(PART.max(len.saturating_sub(PART)))).ok()?; f.take(PART).read_to_end(&mut end).ok()?; }
    Some((start, end))
}
fn last(b: &[u8], what: &[u8]) -> Option<usize> { b.windows(what.len()).rposition(|w| w == what) }
/// What stands behind a key: "(text)", "<hex>", or words between two tags.
fn value(b: &[u8], key: &[u8]) -> Option<String> {
    let rest = b.get(last(b, key)? + key.len()..)?;
    let rest = &rest[..rest.len().min(4096)];
    if key[0] == b'<' {
        let words = String::from_utf8_lossy(rest).into_owned();
        // The author stands in a list of one or more.
        let words = if key == b"<dc:creator>" { words.split_once("<rdf:li>").map(|w| w.1.to_string())? } else { words };
        return Some(words.split('<').next()?.replace("&amp;", "&").replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").trim().to_string()).filter(|w| !w.is_empty());
    }
    let at = rest.iter().position(|c| !c.is_ascii_whitespace())?;
    let bytes = match rest[at] {
        b'(' => plain(&rest[at + 1..])?,
        b'<' if rest.get(at + 1) != Some(&b'<') => {
            let hex: Vec<u8> = rest[at + 1..].iter().take_while(|c| **c != b'>').filter_map(|c| (*c as char).to_digit(16)).map(|d| d as u8).collect();
            hex.chunks(2).map(|c| c[0] << 4 | c.get(1).unwrap_or(&0)).collect()
        }
        _ => return None,
    };
    let words = match bytes.strip_prefix(&[0xFE, 0xFF]) {
        Some(wide) => String::from_utf16_lossy(&wide.as_chunks::<2>().0.iter().map(|c| u16::from_be_bytes(*c)).collect::<Vec<_>>()),
        None => match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) { Some(b) => String::from_utf8_lossy(b).into_owned(), None => bytes.iter().map(|b| *b as char).collect() },
    };
    Some(words.trim().to_string()).filter(|w| !w.is_empty())
}
/// A text in round brackets: brackets in it come in pairs or behind a backslash.
fn plain(b: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut depth, mut i) = (Vec::new(), 0, 0);
    loop {
        match *b.get(i)? {
            b')' if depth == 0 => return Some(out),
            b'\\' => {
                i += 1;
                match *b.get(i)? {
                    c @ b'0'..=b'7' => {
                        let (mut n, mut k) = (u32::from(c - b'0'), 1);
                        while k < 3 { match b.get(i + 1) { Some(d @ b'0'..=b'7') => { n = n * 8 + u32::from(d - b'0'); i += 1; k += 1; } _ => break } }
                        out.push(n as u8);
                    }
                    b'n' | b'r' | b't' => out.push(b' '),
                    b'\n' | b'\r' => {}
                    c => out.push(c),
                }
            }
            c => { if c == b'(' { depth += 1; } else if c == b')' { depth -= 1; } out.push(c); }
        }
        i += 1;
    }
}
/// How many pages, and how large the first one is, in points. On a thread of its own: a broken file may hold it for long.
fn opened_pdf(p: &Path) -> Option<(u32, u32, u32)> {
    use windows::{Data::Pdf::PdfDocument, Storage::StorageFile};
    if fs::metadata(verb(p)).ok()?.len() > 1 << 30 { return None; }
    let (path, (tx, rx)) = (HSTRING::from(p), std::sync::mpsc::channel());
    std::thread::Builder::new().name("mac_into_pc pdf".into()).spawn(move || {
        let read = || -> windows::core::Result<(u32, u32, u32)> {
            let doc = PdfDocument::LoadFromFileAsync(&StorageFile::GetFileFromPathAsync(&path)?.join()?)?.join()?;
            let size = doc.GetPage(0)?.Size()?;
            // Windows counts in 1/96 inch, a PDF in 1/72.
            Ok((doc.PageCount()?, (size.Width * 0.75).round() as u32, (size.Height * 0.75).round() as u32))
        };
        let _ = tx.send(read().ok());
    }).ok()?;
    rx.recv_timeout(Duration::from_secs(4)).ok().flatten()
}

// ---------- who may use it ----------
/// `who`: "me" | "person" | "group" | "all". `can`: in words.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Right { pub name: String, pub who: String, pub can: String }

fn rights(v: &Path) -> Vec<Right> {
    let path = HSTRING::from(v);
    let mut need = 0;
    let _ = unsafe { GetFileSecurityW(&path, DACL_SECURITY_INFORMATION.0, None, 0, &mut need) };
    if need == 0 { return Vec::new(); }
    let mut space = vec![0u64; (need as usize).div_ceil(8)]; // Windows wants it aligned
    let sd = PSECURITY_DESCRIPTOR(space.as_mut_ptr().cast());
    let me = me();
    let mut all: BTreeMap<(u8, String), (String, u32, u32)> = BTreeMap::new();
    unsafe {
        if !GetFileSecurityW(&path, DACL_SECURITY_INFORMATION.0, Some(sd), need, &mut need).as_bool() { return Vec::new(); }
        let (mut there, mut list, mut usual) = (windows::core::BOOL(0), std::ptr::null_mut::<ACL>(), windows::core::BOOL(0));
        if GetSecurityDescriptorDacl(sd, &mut there, &mut list, &mut usual).is_err() { return Vec::new(); }
        // No list at all: everybody may do everything.
        if !there.as_bool() || list.is_null() { return vec![Right { name: "Everyone".into(), who: "all".into(), can: can(u32::MAX, 0) }]; }
        for i in 0..u32::from((*list).AceCount) {
            let mut raw = std::ptr::null_mut();
            if GetAce(list, i, &mut raw).is_err() { continue; }
            let ace = &*raw.cast::<ACCESS_ALLOWED_ACE>();
            // 0 gives and 1 denies, both look the same. An entry only for what will be made in a folder says nothing about it.
            if ace.Header.AceType > 1 || u32::from(ace.Header.AceFlags) & INHERIT_ONLY_ACE.0 != 0 { continue; }
            let sid = PSID((&raw const ace.SidStart).cast_mut().cast());
            let mine = me.as_ref().is_some_and(|m| EqualSid(PSID(m.as_ptr().cast_mut().cast()), sid).is_ok());
            let (name, person) = account(sid).unwrap_or_else(|| ("(unknown)".into(), true));
            let (order, who) = if mine { (0, "me") } else if IsWellKnownSid(sid, WinWorldSid).as_bool() { (3, "all") } else if person { (1, "person") } else { (2, "group") };
            let one = all.entry((order, if mine { format!("{name} (Me)") } else { name })).or_insert((who.into(), 0, 0));
            if ace.Header.AceType == 0 { one.1 |= ace.Mask; } else { one.2 |= ace.Mask; }
        }
    }
    all.into_iter().map(|((_, name), (who, gives, denies))| Right { name, who, can: can(gives, denies) }).collect()
}
fn can(gives: u32, denies: u32) -> String {
    const ALL: u32 = 0x1000_0000;
    let gives = if gives & ALL != 0 { u32::MAX } else { gives | if gives & 0x8000_0000 != 0 { FILE_READ_DATA.0 } else { 0 } | if gives & 0x4000_0000 != 0 { FILE_WRITE_DATA.0 } else { 0 } } & !denies;
    match (gives & FILE_READ_DATA.0 != 0, gives & FILE_WRITE_DATA.0 != 0) { (true, true) => "Read & Write", (true, false) => "Read only", (false, true) => "Write only", _ => if gives & !denies != 0 { "Custom" } else { "No Access" } }.into()
}
/// Its name, and whether it is a person.
fn account(sid: PSID) -> Option<(String, bool)> {
    let (mut name, mut home, mut n, mut h, mut what) = ([0u16; 256], [0u16; 256], 256u32, 256u32, SID_NAME_USE::default());
    unsafe { LookupAccountSidW(None, sid, Some(PWSTR(name.as_mut_ptr())), &mut n, Some(PWSTR(home.as_mut_ptr())), &mut h, &mut what) }.ok()?;
    Some((String::from_utf16_lossy(&name[..n as usize]), what == SidTypeUser)).filter(|a| !a.0.is_empty())
}
/// The number of this person, as Windows keeps it.
fn me() -> Option<Vec<u64>> {
    let (mut token, mut n, mut b) = (HANDLE::default(), 0, vec![0u64; 64]);
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let got = GetTokenInformation(token, TokenUser, Some(b.as_mut_ptr().cast()), 512, &mut n).is_ok();
        let _ = CloseHandle(token);
        if !got { return None; }
        let sid = (*b.as_ptr().cast::<TOKEN_USER>()).User.Sid.0 as usize - b.as_ptr() as usize;
        let bytes: Vec<u8> = b.iter().flat_map(|v| v.to_ne_bytes()).skip(sid).collect();
        Some(bytes.chunks(8).map(|c| { let mut v = [0u8; 8]; v[..c.len()].copy_from_slice(c); u64::from_ne_bytes(v) }).collect())
    }
}

// ---------- programs ----------
/// `id`: how `open_with` finds it again. `icon`: a target for its picture. `main`: a double click starts this one.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Program { pub id: String, pub name: String, pub icon: String, pub main: bool }

fn dotted(p: &Path) -> Option<HSTRING> { Some(HSTRING::from(format!(".{}", p.extension()?.to_string_lossy().to_lowercase()))) }
fn handlers(p: &Path, which: ASSOC_FILTER) -> Vec<IAssocHandler> {
    let Some(ending) = dotted(p) else { return Vec::new() };
    let Ok(all) = (unsafe { SHAssocEnumHandlers(&ending, which) }) else { return Vec::new() };
    let mut out = Vec::new();
    while out.len() < 60 {
        let mut one = [None];
        if unsafe { all.Next(&mut one, None) }.is_err() { break; }
        match one { [Some(h)] => out.push(h), _ => break }
    }
    out
}
/// The programs that say they can open such a file, the usual one first. Programs open themselves.
fn programs(p: &Path) -> Vec<Program> {
    let Some(usual) = program(p) else { return Vec::new() };
    with_com(|| unsafe {
        let mut all: Vec<Program> = Vec::new();
        for h in handlers(p, ASSOC_FILTER_RECOMMENDED) {
            let (Some(id), Some(name)) = (h.GetName().ok().and_then(|s| taken(s)), h.GetUIName().ok().and_then(|s| taken(s))) else { continue };
            let store = h.cast::<IObjectWithAppUserModelID>().ok().and_then(|a| taken(a.GetAppID().ok()?)).filter(|a| a.contains('!')).map(|a| format!("shell:AppsFolder\\{a}"));
            if all.iter().any(|o| o.name == name) { continue; }
            all.push(Program { icon: store.unwrap_or_else(|| id.clone()), main: name.eq_ignore_ascii_case(&usual), id, name });
        }
        if !all.iter().any(|o| o.main) { all.insert(0, Program { id: String::new(), name: usual.clone(), icon: p.extension().and_then(|e| crate::picture::opener(&e.to_string_lossy().to_lowercase())).unwrap_or_default(), main: true }); }
        all.sort_by_key(|o| (!o.main, o.name.to_lowercase()));
        Some(all)
    }).unwrap_or_default()
}

/// Opens a file with one of `programs`. An error when that program is gone.
pub fn open_with(path: &str, id: &str) -> Result<(), String> {
    let p = full(path)?;
    let cargo = load(&[path.to_string()], &|| {})?;
    with_com(|| Some(unsafe {
        let one = handlers(&p, ASSOC_FILTER_NONE).into_iter().find(|h| h.GetName().ok().and_then(|s| taken(s)).is_some_and(|n| n.eq_ignore_ascii_case(id)));
        one.ok_or_else(|| "That program is not there any more.".to_string()).and_then(|h| h.Invoke(&cargo.data()?).map_err(|e| sentence(e.code())))
    })).unwrap_or_else(|| Err("Windows did not answer. Try again.".into()))
}

/// The choice of Windows for all files of this kind. Only the user can make it.
pub fn choose_program(hwnd: i64, path: &str) -> Result<(), String> {
    let file = HSTRING::from(full(path)?.as_path());
    let ask = OPENASINFO { pcszFile: PCWSTR(file.as_ptr()), pcszClass: PCWSTR::null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_FORCE_REGISTRATION };
    with_com(|| Some(unsafe { SHOpenWithDialog((hwnd != 0).then_some(HWND(hwnd as *mut c_void)), &ask) }.map_err(|e| sentence(e.code())))).unwrap_or_else(|| Err("Windows did not answer. Try again.".into()))
}

// ---------- the bar of Windows ----------
/// Shows the window of Windows for a job whose own window did not come. `next`: how much is done, of how much, and a line of words, or None at the end.
/// `stop` is called when the user has had enough.
pub fn windows_bar(hwnd: i64, title: &str, next: &mut dyn FnMut() -> Option<(u64, u64, String)>, stop: &dyn Fn()) {
    use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
    use windows::Win32::UI::Shell::{IProgressDialog, PROGDLG_AUTOTIME, PROGDLG_NORMAL};
    const BAR: windows::core::GUID = windows::core::GUID::from_u128(0xf8383852_fcd3_11d1_a6b9_006097df5bd4);
    let shown = with_com(|| unsafe {
        let bar: IProgressDialog = CoCreateInstance(&BAR, None, CLSCTX_INPROC_SERVER).ok()?;
        bar.SetTitle(&HSTRING::from(title)).ok()?;
        bar.StartProgressDialog((hwnd != 0).then_some(HWND(hwnd as *mut c_void)), None::<&windows::core::IUnknown>, PROGDLG_NORMAL | PROGDLG_AUTOTIME, None).ok()?;
        let _ = bar.SetCancelMsg(w!("It stops after this file."), None);
        while let Some((done, of, line)) = next() {
            let _ = (bar.SetProgress64(done, of), bar.SetLine(1, &HSTRING::from(line), true, None));
            if bar.HasUserCancelled().as_bool() { stop(); }
        }
        let _ = bar.StopProgressDialog();
        Some(())
    });
    if shown.is_none() { while next().is_some() {} }
}

/// A path is the same whatever the case of its letters, and with or without the backslash at its end.
pub fn key(path: &str) -> String { text(&clean(path)).to_lowercase() }

#[cfg(test)]
mod tests {
    use super::*;
    use crate::folder::Temp;

    #[test]
    fn details_and_marks() {
        let t = Temp::new();
        let (a, sub) = (t.file("Plan v2.txt", "12345"), t.dir("Sub"));
        fs::write(sub.join("b.txt"), vec![1u8; 9000]).unwrap();
        let d = details(&text(&a)).unwrap();
        assert_eq!((d.name.as_str(), d.size, d.is_dir, d.read_only, d.hidden, d.may_mark), ("Plan v2.txt", Some(5), false, false, false, true));
        assert_eq!(d.place.last().map(String::as_str), t.0.file_name().unwrap().to_str());
        assert!(d.place.len() >= 3 && d.modified > 1_700_000_000 && d.on_disk >= Some(5) && d.capacity.is_none());
        mark(&text(&a), Some(true), Some(true)).unwrap();
        let d = details(&text(&a)).unwrap();
        assert!(d.read_only && d.hidden && d.may_mark);
        assert_eq!(more(&text(&a)).unwrap().mine, "You can only read");
        mark(&text(&a), Some(false), None).unwrap();
        let d = details(&text(&a)).unwrap();
        assert!(!d.read_only && d.hidden);
        mark(&text(&a), None, Some(false)).unwrap();
        assert_eq!(more(&text(&a)).unwrap().mine, "You can read and write");
        assert_eq!(fs::read_to_string(&a).unwrap(), "12345");
        let d = details(&text(&sub)).unwrap();
        assert_eq!((d.name.as_str(), d.size, d.type_name.as_str(), d.kind), ("Sub", None, "Folder", FileKind::Folder));
        assert_eq!(mark(&text(&sub), Some(true), None).unwrap_err(), "Only files can be locked.");
        assert_eq!(details(&text(&t.0.join("gone"))).unwrap_err(), GONE);
        assert!(details("mac_into_pc:trash").is_err() && mark("a", None, None).is_err() && more("a").is_err());
        let root = details(&text(t.0.ancestors().last().unwrap())).unwrap();
        assert!(root.is_drive && root.capacity > root.free && root.size == root.on_disk && root.place.is_empty() && root.format.is_some_and(|f| !f.is_empty()));
    }

    #[test]
    fn what_lies_in_the_bin_is_in_the_trash() {
        let t = Temp::new();
        let mine = t.dir("$Recycle.Bin").join("S-1-5-21-1001");
        fs::create_dir_all(mine.join("$R2 b").join("in")).unwrap();
        for f in ["$R1.txt", "$R2 b\\in\\c.txt"] { fs::write(mine.join(f), "abc").unwrap(); }
        for (f, name) in [("$R1.txt", "$R1.txt"), ("$R2 b", "$R2 b"), ("$R2 b\\in\\c.txt", "c.txt")] {
            let d = details(&text(&mine.join(f))).unwrap();
            assert_eq!((d.name.as_str(), d.place), (name, vec!["Trash".to_string()]), "{f}");
        }
        let low = text(&mine.join("$R1.txt")).replace("$Recycle.Bin", "$RECYCLE.BIN");
        assert_eq!(details(&low).unwrap().place, ["Trash"], "Windows writes it both ways");
        let beside = t.file("$Recycle.Bin.txt", "a");
        assert_eq!(details(&text(&beside)).unwrap().place.last().map(String::as_str), t.0.file_name().unwrap().to_str());
    }

    #[test]
    fn a_folder_is_counted_and_the_counting_can_be_stopped() {
        let t = Temp::new();
        for d in ["a", "b"] { let d = t.dir(d); for i in 0..40 { fs::write(d.join(format!("{i}.txt")), vec![0u8; 100]).unwrap(); } fs::create_dir(d.join("in")).unwrap(); }
        let c = count(std::slice::from_ref(&t.0), true, &mut |_| true);
        assert_eq!((c.size, c.files, c.folders), (8000, 80, 4));
        assert!(c.on_disk >= c.size);
        assert_eq!(count(&[t.0.join("a").join("1.txt"), t.0.join("b"), t.0.join("gone")], false, &mut |_| true), Count { size: 4100, on_disk: 0, files: 41, folders: 1 });
        // It asks whether to go on only now and then, so this one is slow on purpose.
        let mut asked = 0;
        for _ in 0..50 { count(std::slice::from_ref(&t.0), true, &mut |_| { asked += 1; false }); }
        println!("asked {asked} times");
    }

    #[test]
    fn what_a_pdf_says() {
        assert_eq!(plain(b"a (b) \\(c\\) \\101\\\\x)").as_deref(), Some(&b"a (b) (c) A\\x"[..]));
        assert_eq!(plain(b"no end"), None);
        assert_eq!(value(b"/Author (Sam) /Author(Second)", b"/Author").as_deref(), Some("Second"));
        assert_eq!(value(b"/Creator<FEFF00530061006D>", b"/Creator").as_deref(), Some("Sam"));
        assert_eq!(value(b"/Producer 12 0 R", b"/Producer"), None);
        assert_eq!(value(b"<dc:creator><rdf:Seq><rdf:li>Sam &amp; Co</rdf:li></rdf:Seq>", b"<dc:creator>").as_deref(), Some("Sam & Co"));
        for bad in [&b"/Author"[..], b"/Author (", b"/Author <", b"/Author <<", b"/Author ()"] { assert_eq!(value(bad, b"/Author"), None); }
        // A whole one, with its table.
        let t = Temp::new();
        let parts = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 400 300]>>", "<</Author(Sam)/Creator(Mac_into_pc)/Producer(Mac_into_pc test)>>"];
        let (mut b, mut places) = (String::from("%PDF-1.4\n"), Vec::new());
        for (i, p) in parts.iter().enumerate() { places.push(b.len()); b += &format!("{} 0 obj\n{p}\nendobj\n", i + 1); }
        let table = b.len();
        b += "xref\n0 5\n0000000000 65535 f \n";
        for p in places { b += &format!("{p:010} 00000 n \n"); }
        b += &format!("trailer\n<</Size 5/Root 1 0 R/Info 4 0 R>>\nstartxref\n{table}\n%%EOF\n");
        let all = more(&text(&t.file("a.pdf", &b))).unwrap().facts;
        println!("{all:?}");
        let get = |n: &str| all.iter().find(|a| a.0 == n).map(|a| a.1.as_str());
        assert_eq!((get("Authors"), get("Version"), get("Security"), get("Content Creator"), get("Encoding software")), (Some("Sam"), Some("1.4"), Some("None"), Some("Mac_into_pc"), Some("Mac_into_pc test")));
        assert_eq!((get("Pages"), get("Resolution")), (Some("1"), Some("400\u{d7}300")));
        assert!(more(&text(&t.file("bad.pdf", "nothing"))).is_ok());
    }

    #[test]
    fn rights_programs_and_where_it_came_from() {
        let t = Temp::new();
        let a = t.file("a.txt", "x");
        let m = more(&text(&a)).unwrap();
        println!("{} rights, {} programs", m.rights.len(), m.programs.len());
        assert!(m.rights.iter().all(|r| !r.name.is_empty() && !r.can.is_empty()) && m.rights.iter().filter(|r| r.who == "me").count() <= 1);
        assert!(m.programs.iter().filter(|p| p.main).count() <= 1 && m.programs.iter().all(|p| !p.name.is_empty()));
        assert_eq!([can(u32::MAX, 0), can(1, 0), can(3, 2), can(0, 0), can(0x1000_0000, 0), can(0x8000_0000, 0), can(0x20, 0)], ["Read & Write", "Read only", "Read only", "No Access", "Read & Write", "Read only", "Custom"]);
        if fs::write(format!("{}:Zone.Identifier", text(&a)), "[ZoneTransfer]\r\nZoneId=3\r\nReferrerUrl=https://example.com/\r\nHostUrl=https://example.com/a.txt\r\n").is_ok() {
            assert_eq!(came_from(&a).as_deref(), Some("https://example.com/a.txt\nhttps://example.com/"));
        }
        assert_eq!(came_from(&t.file("b.txt", "x")), None);
        assert_eq!(open_with(&text(&a), "no such program").unwrap_err(), "That program is not there any more.");
        assert_eq!((key("C:\\A\\b.TXT"), key("c:/a/b.txt\\")), ("c:\\a\\b.txt".into(), "c:\\a\\b.txt".into()));
    }
}
