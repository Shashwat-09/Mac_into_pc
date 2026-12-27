//! Icons and thumbnails from the Windows shell, as PNG.
//! Windows reads a file to draw its thumbnail, and for some types (.exe, .ico, shortcuts, .url, custom folders) to draw its
//! icon too. For a file that is only in the cloud that would start a download, so such files get no thumbnail and the
//! icon of their file type. The same holds for the icon of a file on the network, which may be asleep.
use crate::com::with_com;
use crate::explorer::file_path;
use crate::folder::is_far;
use crate::preview::{decode_ansi, decode_text, header_size, kind_by_name, read_head, Facts, PICTURE_HEAD};
use crate::FileKind;
use image::imageops::FilterType;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbaImage};
use std::ffi::{c_void, OsString};
use std::io::Cursor;
use std::os::windows::ffi::OsStringExt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc, Mutex};
use std::time::Duration;
use windows::core::{Interface, Owned, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, DeleteDC, GetDIBits, GetObjectW, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP, HDC,
};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_SYSTEM, WIN32_FIND_DATAW};
use windows::Win32::Storage::Packaging::Appx::{GetPackagePathByFullName, GetPackagesByPackageFamily};
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Environment::ExpandEnvironmentStringsW;
use windows::Win32::System::SystemServices::{SFGAO_FOLDER, SFGAO_STREAM};
use windows::Win32::UI::Controls::{IImageList, ILD_TRANSPARENT};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, IShellItem, IShellItemImageFactory, IShellLinkW, PathCreateFromUrlW, SHCreateItemFromParsingName, SHGetFileInfoW, SHGetImageList, ShellLink, SHFILEINFOW,
    ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_NOTRUNCATE, ASSOCSTR, ASSOCSTR_APPID, ASSOCSTR_EXECUTABLE, SHGFI_SYSICONINDEX, SHGFI_USEFILEATTRIBUTES, SHIL_EXTRALARGE, SHIL_JUMBO, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY, SIIGBF_THUMBNAILONLY,
};
use windows::Win32::UI::WindowsAndMessaging::{GetIconInfo, HICON, ICONINFO};

/// Windows makes no larger thumbnails.
const MAX_SIZE: u32 = 2560;
/// Shortcuts to shortcuts are followed this far.
const LINK_DEPTH: u32 = 4;
/// Shortcuts, .url and desktop.ini files are small; more is not read.
const SMALL_FILE: usize = 256 * 1024;

pub fn png(target: &str, size: u32, thumbnail: bool) -> Option<Vec<u8>> {
    if target.is_empty() || size == 0 {
        return None;
    }
    let size = size.min(MAX_SIZE);
    let picture = if thumbnail {
        let asked = target.to_owned();
        in_time(&LATE, THUMBNAIL_TIME, move || with_com(|| picture_of(&asked, size, true))).or_else(|| own(Path::new(target)))?
    } else {
        // Right after a program starts, Windows may refuse an icon that it gives a moment later.
        with_com(|| {
            picture_of(target, size, false).or_else(|| {
                (0..3).find_map(|_| {
                    std::thread::sleep(ICON_PAUSE);
                    picture_of(target, size, false)
                })
            })
        })?
    };
    let mut out = Cursor::new(Vec::new());
    fit(picture, size).write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

/// Whether Windows would have to open a file on the network or only in the cloud to draw this icon.
pub fn shut(target: &str) -> bool {
    !is_shell_name(target) && with_com(|| closed(Path::new(&target.replace('/', "\\")), LINK_DEPTH, &is_far)).is_some()
}

/// Where a shortcut leads and whether that is a folder, as far as the shortcut itself knows. Nothing is resolved or opened.
pub fn leads_to(link: &Path) -> Option<(PathBuf, Option<bool>)> {
    with_com(|| unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shortcut.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let (mut text, mut found) = (vec![0u16; 32_768], WIN32_FIND_DATAW::default());
        shortcut.GetPath(&mut text, &mut found, 0).ok()?;
        let folder = (found.dwFileAttributes != 0).then_some(found.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0);
        Some((expanded(&text)?, folder))
    })
}

/// The app that opens files with this ending, as a target for its icon: "shell:AppsFolder\\<id>" for an app from the store,
/// else its program file. Only the registry is read.
pub fn opener(ending: &str) -> Option<String> {
    let ask = |what: ASSOCSTR| -> Option<String> {
        let (mut text, mut len) = ([0u16; 1024], 1024u32);
        let flags = ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_NOTRUNCATE;
        unsafe { AssocQueryStringW(flags, what, &HSTRING::from(format!(".{ending}")), None, Some(PWSTR(text.as_mut_ptr())), &mut len) }.ok().ok()?;
        let text = String::from_utf16_lossy(&text[..text.iter().position(|c| *c == 0)?]);
        Some(text).filter(|t| !t.is_empty())
    };
    with_com(|| {
        // Programs may have such an id too, but only an app from the store is found by it for sure.
        let store = ask(ASSOCSTR_APPID).filter(|id| id.contains('!')).map(|id| format!("shell:AppsFolder\\{id}"));
        store.or_else(|| ask(ASSOCSTR_EXECUTABLE).filter(|p| Path::new(p).is_absolute()))
    })
}

/// Before an icon is asked for again.
const ICON_PAUSE: Duration = Duration::from_millis(40);

/// Windows may need many seconds for one hostile or broken picture, also for one inside a folder.
const THUMBNAIL_TIME: Duration = Duration::from_secs(3);
/// Threads that were given up on and still work.
static LATE: AtomicUsize = AtomicUsize::new(0);
const MAX_LATE: usize = 4;

/// Runs `work` on a thread of its own; None when it takes longer than `limit`. The thread then ends by itself. While
/// too many such threads are still busy nothing new is started.
fn in_time<T: Send + 'static>(late: &'static AtomicUsize, limit: Duration, work: impl FnOnce() -> Option<T> + Send + 'static) -> Option<T> {
    if late.load(Ordering::SeqCst) >= MAX_LATE {
        return None;
    }
    let (tx, rx) = mpsc::sync_channel(0);
    std::thread::Builder::new()
        .name("mac_into_pc thumbnail".into())
        .spawn(move || {
            let result = catch_unwind(AssertUnwindSafe(work)).unwrap_or(None);
            // Nobody waits any more: this thread was counted as late.
            if tx.send(result).is_err() {
                late.fetch_sub(1, Ordering::SeqCst);
            }
        })
        .ok()?;
    match rx.recv_timeout(limit) {
        Ok(result) => result,
        Err(mpsc::RecvTimeoutError::Timeout) => {
            // Counted before the receiver goes, so the thread always finds its count.
            late.fetch_add(1, Ordering::SeqCst);
            None
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => None,
    }
}

/// The content of a picture file, read by ourselves. Windows draws thumbnails in a program of its own, and on a busy PC that one
/// needs more than our 3 seconds to start: the photos on the desktop would stay without a picture then.
fn own(path: &Path) -> Option<Picture> {
    // This one has no limit of time: a share that does not answer must not hold up the pictures of all others.
    if crate::folder::is_far(path) { return None; }
    // One at a time and none too large: 25 million pixels fill about 200 MB for a moment.
    static ONE: Mutex<()> = Mutex::new(());
    let may_be_read = || Some(stand_in(path, LINK_DEPTH).is_none() && too_big(path, true, LINK_DEPTH).is_none());
    if kind_by_name(path) != Some(FileKind::Image) || with_com(may_be_read) != Some(true) {
        return None;
    }
    let (width, height) = header_size(&read_head(path, PICTURE_HEAD).ok()?)?;
    if u64::from(width) * u64::from(height) > 25_000_000 {
        return None;
    }
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut file = ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let turned = file.orientation().ok()?;
    let mut all = DynamicImage::from_decoder(file).ok()?;
    all.apply_orientation(turned);
    Some(Picture { pixels: all.into_rgba8(), premultiplied: false })
}

fn is_shell_name(target: &str) -> bool {
    target.starts_with("::") || target.get(..6).is_some_and(|start| start.eq_ignore_ascii_case("shell:"))
}

/// Pixels, and whether their colours are premultiplied by alpha.
struct Picture {
    pixels: RgbaImage,
    premultiplied: bool,
}

/// How Windows stored the alpha of a bitmap.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Alpha {
    /// Icons and file thumbnails.
    Plain,
    /// Folder thumbnails come both ways: premultiplied unless a colour is above its alpha.
    Guess,
}

fn picture_of(target: &str, size: u32, thumbnail: bool) -> Option<Picture> {
    let shut = |path: &Path| if thumbnail { stand_in(path, LINK_DEPTH) } else { closed(path, LINK_DEPTH, &is_far) };
    let refused = |path: &Path| shut(path).or_else(|| too_big(path, thumbnail, LINK_DEPTH));
    let refusal = |type_of: TypeOf| if thumbnail { None } else { type_icon(&type_of, size) };
    // A path is checked before Windows parses it: parsing a custom folder already reads its desktop.ini.
    let given = (!is_shell_name(target)).then(|| PathBuf::from(target.replace('/', "\\")));
    if let Some(type_of) = given.as_deref().and_then(refused) {
        return refusal(type_of);
    }
    let moved = given.as_deref().filter(|_| !thumbnail).and_then(moved_icon);
    let given = moved.or(given);
    let name = given.as_deref().map_or_else(|| HSTRING::from(target), HSTRING::from);
    let item: IShellItem = unsafe { SHCreateItemFromParsingName(&name, None) }.ok()?;
    // "shell:" names that end at a file are checked by that file. Packaged apps have no file path and nothing to download.
    let path = given.or_else(|| file_path(&item));
    if is_shell_name(target) {
        if let Some(type_of) = path.as_deref().and_then(refused) {
            return refusal(type_of);
        }
    }
    let folder = match &path {
        Some(path) => Facts::of(path).is_ok_and(|f| f.is_dir),
        None => unsafe { item.GetAttributes(SFGAO_FOLDER | SFGAO_STREAM) }.is_ok_and(|a| a == SFGAO_FOLDER),
    };
    let factory: IShellItemImageFactory = item.cast().ok()?;
    let side = i32::try_from(size).ok()?;
    let what = if thumbnail { SIIGBF_THUMBNAILONLY } else { SIIGBF_ICONONLY };
    let bitmap = unsafe { Owned::new(factory.GetImage(SIZE { cx: side, cy: side }, what | SIIGBF_BIGGERSIZEOK).ok()?) };
    let (width, height, pixels) = read_bitmap(*bitmap)?;
    picture(width, height, pixels, if thumbnail && folder { Alpha::Guess } else { Alpha::Plain })
}

/// A name whose file type gives the icon, in place of a file Windows must not read.
struct TypeOf {
    name: PathBuf,
    is_dir: bool,
}

/// Some when drawing the picture of `path` could read a file that is only in the cloud: the file itself, a shortcut's
/// target (through shortcuts to shortcuts), the icon file named in a shortcut, a .url file or the desktop.ini of a
/// custom folder, and that desktop.ini itself. Thumbnails too: Windows opens a shortcut's icon file for its thumbnail.
/// Only local shortcut and .ini files are read; a shortcut is never resolved.
fn stand_in(path: &Path, depth: u32) -> Option<TypeOf> {
    closed(path, depth, &|_| false)
}

/// The same, and also Some when a file could be read that is `far`. Such a file is not even asked for its attributes.
fn closed(path: &Path, depth: u32, far: &dyn Fn(&Path) -> bool) -> Option<TypeOf> {
    if far(path) {
        return Some(TypeOf { name: path.to_path_buf(), is_dir: path.extension().is_none() });
    }
    let shut = |p: &Path| far(p) || in_cloud(p);
    let facts = Facts::of(path).ok()?;
    let itself = || TypeOf { name: path.to_path_buf(), is_dir: facts.is_dir };
    if facts.online_only {
        return Some(itself());
    }
    if depth == 0 {
        return None;
    }
    if facts.is_dir {
        let custom = facts.attributes & (FILE_ATTRIBUTE_READONLY.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0;
        return (custom && folder_icon_shut(path, &shut)).then(itself);
    }
    let ending = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    match ending.as_str() {
        "lnk" => {
            let target = link_target(path);
            if let Some(found) = target.as_deref().and_then(|t| closed(t, depth - 1, far)) {
                return Some(found);
            }
            if lnk_icon_files(&read_head(path, SMALL_FILE).ok()?).iter().any(|f| shut(f)) {
                let is_dir = target.as_deref().is_some_and(|t| Facts::of(t).is_ok_and(|f| f.is_dir));
                return Some(TypeOf { name: target.unwrap_or_else(|| path.to_path_buf()), is_dir });
            }
            None
        }
        "url" => {
            let text = decode_text(&read_head(path, SMALL_FILE).ok()?);
            let base = path.parent().unwrap_or(path);
            ini_values(&text, "InternetShortcut", &["IconFile"]).iter().any(|f| shut(&ini_path(base, f))).then(itself)
        }
        _ => None,
    }
}

fn in_cloud(p: &Path) -> bool {
    Facts::of(p).is_ok_and(|f| f.online_only)
}

/// The icon file of a custom folder lives in its desktop.ini (IconResource or IconFile).
fn folder_icon_shut(dir: &Path, shut: &dyn Fn(&Path) -> bool) -> bool {
    let ini = dir.join("desktop.ini");
    let Ok(facts) = Facts::of(&ini) else { return false };
    if facts.online_only {
        return true;
    }
    let Ok(bytes) = read_head(&ini, SMALL_FILE) else { return false };
    ini_values(&decode_text(&bytes), ".ShellClassInfo", &["IconResource", "IconFile"]).iter().any(|value| shut(&ini_path(dir, value)))
}

/// An icon file named in an .ini file: "path" or "path,index", environment variables filled in, relative to `base`.
fn ini_path(base: &Path, value: &str) -> PathBuf {
    let file = match value.rsplit_once(',') {
        Some((file, index)) if index.trim().trim_start_matches('-').bytes().all(|b| b.is_ascii_digit()) => file,
        _ => value,
    };
    let wide: Vec<u16> = file.trim().trim_matches('"').encode_utf16().collect();
    let file = expanded(&wide).unwrap_or_default();
    // Windows also takes file:///C:/...
    let file = if file.as_os_str().to_string_lossy().get(..5).is_some_and(|s| s.eq_ignore_ascii_case("file:")) {
        path_of_url(&file).unwrap_or(file)
    } else {
        file
    };
    if file.is_relative() {
        base.join(file)
    } else {
        file
    }
}

fn path_of_url(url: &Path) -> Option<PathBuf> {
    let mut path = vec![0u16; 2084]; // the longest URL this function takes
    let mut len = path.len() as u32;
    unsafe { PathCreateFromUrlW(&HSTRING::from(url), windows::core::PWSTR(path.as_mut_ptr()), &mut len, 0) }.ok()?;
    expanded(&path)
}

/// Values of `keys` in the `[section]` of an .ini text.
fn ini_values(text: &str, section: &str, keys: &[&str]) -> Vec<String> {
    let mut inside = false;
    let mut found = Vec::new();
    for line in text.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name.trim().eq_ignore_ascii_case(section);
        } else if let Some((key, value)) = line.split_once('=').filter(|_| inside) {
            if keys.iter().any(|k| key.trim().eq_ignore_ascii_case(k)) && !value.trim().is_empty() {
                found.push(value.trim().to_owned());
            }
        }
    }
    found
}

/// Target written in a shortcut. Loading and reading the path does not resolve the shortcut.
fn link_target(link: &Path) -> Option<PathBuf> {
    unsafe {
        let shortcut: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        shortcut.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(link), STGM_READ).ok()?;
        let mut text = vec![0u16; 32_768];
        shortcut.GetPath(&mut text, std::ptr::null_mut(), 0).ok()?;
        expanded(&text)
    }
}

/// Icon files written in the bytes of a .lnk file (MS-SHLLINK): the ICON_LOCATION string and the
/// IconEnvironmentDataBlock. Read straight from the bytes, because IShellLinkW::GetIconLocation opens the icon file.
/// Damaged files give what could be read before the damage.
fn lnk_icon_files(data: &[u8]) -> Vec<PathBuf> {
    const HAS_ID_LIST: u32 = 0x1;
    const HAS_LINK_INFO: u32 = 0x2;
    const IS_UNICODE: u32 = 0x80;
    const ICON_ENVIRONMENT: u32 = 0xA000_0007;
    let u16_at = |at: usize| data.get(at..at.checked_add(2)?).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize);
    let u32_at = |at: usize| data.get(at..at.checked_add(4)?).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    let mut found = Vec::new();
    let (Some(0x4C), Some(flags)) = (u32_at(0), u32_at(20)) else { return found };
    let mut at = 0x4C_usize;
    if flags & HAS_ID_LIST != 0 {
        let Some(size) = u16_at(at) else { return found };
        at = at.saturating_add(2 + size);
    }
    if flags & HAS_LINK_INFO != 0 {
        let Some(size) = u32_at(at) else { return found };
        at = at.saturating_add(size as usize);
    }
    let unicode = flags & IS_UNICODE != 0;
    // NAME, RELATIVE_PATH, WORKING_DIR, COMMAND_LINE_ARGUMENTS, ICON_LOCATION, in this order when present.
    for bit in [0x4, 0x8, 0x10, 0x20, 0x40] {
        if flags & bit == 0 {
            continue;
        }
        let Some(count) = u16_at(at) else { return found };
        let len = if unicode { count * 2 } else { count };
        let Some(text) = data.get(at.saturating_add(2)..at.saturating_add(2 + len)) else { return found };
        if bit == 0x40 {
            found.extend(path_from(text, unicode));
        }
        at = at.saturating_add(2 + len);
    }
    // ExtraData: blocks of size, signature, data; a size below 4 ends the list.
    while let Some(size) = u32_at(at).map(|s| s as usize).filter(|s| *s >= 8) {
        if u32_at(at + 4) == Some(ICON_ENVIRONMENT) {
            let wide = data.get(at.saturating_add(268)..at.saturating_add(788)).and_then(|t| path_from(t, true));
            let ansi = || data.get(at.saturating_add(8)..at.saturating_add(268)).and_then(|t| path_from(t, false));
            found.extend(wide.or_else(ansi));
        }
        at = at.saturating_add(size);
    }
    found
}

/// An app from the store lies in a folder with its version in the name. A shortcut that takes its icon from there finds
/// nothing after the next update, and Windows shows a blank sheet. This is the same file in the version that is installed now.
fn moved_icon(link: &Path) -> Option<PathBuf> {
    if !link.extension()?.eq_ignore_ascii_case("lnk") {
        return None;
    }
    let files = lnk_icon_files(&read_head(link, SMALL_FILE).ok()?);
    let is_file = |p: &Path| Facts::of(p).is_ok_and(|f| !f.is_dir && !f.online_only);
    if files.iter().any(|f| in_package(f).is_none() || is_file(f)) {
        return None;
    }
    files.iter().filter_map(|f| in_package(f)).find_map(|(family, rest)| installed(&family).into_iter().map(|dir| dir.join(&rest)).find(|p| is_file(p)))
}

/// The family of the app whose folder in WindowsApps this file is in, and the file inside that folder. The folder is called
/// Name_Version_Architecture_Resource_Publisher, the family Name_Publisher.
fn in_package(file: &Path) -> Option<(String, PathBuf)> {
    let mut parts = file.components();
    parts.find(|c| c.as_os_str().eq_ignore_ascii_case("WindowsApps"))?;
    let full = parts.next()?.as_os_str().to_str()?.to_owned();
    let rest = parts.as_path();
    let [name, _, _, _, publisher] = full.split('_').collect::<Vec<_>>()[..] else { return None };
    let ends = rest.extension().is_some_and(|e| ["exe", "ico", "dll"].iter().any(|k| e.eq_ignore_ascii_case(k)));
    let plain = rest.components().all(|c| matches!(c, Component::Normal(_)));
    (ends && plain && !name.is_empty() && !publisher.is_empty()).then(|| (format!("{name}_{publisher}"), rest.to_path_buf()))
}

/// The folders of an app from the store, as Windows knows them for this user.
fn installed(family: &str) -> Vec<PathBuf> {
    let family = HSTRING::from(family);
    let (mut count, mut len) = (0u32, 0u32);
    let _ = unsafe { GetPackagesByPackageFamily(&family, &mut count, None, &mut len, None) }; // says how much there is
    if count == 0 || count > 64 || len > 1 << 20 {
        return Vec::new();
    }
    let (mut names, mut text) = (vec![PWSTR::null(); count as usize], vec![0u16; len as usize]);
    let done = unsafe { GetPackagesByPackageFamily(&family, &mut count, Some(names.as_mut_ptr()), &mut len, Some(PWSTR(text.as_mut_ptr()))) };
    if done != ERROR_SUCCESS {
        return Vec::new();
    }
    let folder = |name: &PWSTR| {
        let (mut path, mut len) = ([0u16; 1024], 1024u32);
        let done = unsafe { GetPackagePathByFullName(PCWSTR(name.0), &mut len, Some(PWSTR(path.as_mut_ptr()))) };
        (done == ERROR_SUCCESS).then(|| expanded(&path)).flatten()
    };
    names.iter().take(count as usize).filter_map(folder).collect()
}

/// A path stored as UTF-16 or in the code page, ending at the first NUL, environment variables filled in.
fn path_from(bytes: &[u8], unicode: bool) -> Option<PathBuf> {
    let wide: Vec<u16> = if unicode {
        bytes.as_chunks::<2>().0.iter().map(|b| u16::from_le_bytes(*b)).take_while(|u| *u != 0).collect()
    } else {
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        decode_ansi(&bytes[..end])?.encode_utf16().collect()
    };
    expanded(&wide)
}

/// Text up to its NUL with environment variables filled in, None when empty.
fn expanded(text: &[u16]) -> Option<PathBuf> {
    let len = text.iter().position(|&c| c == 0).unwrap_or(text.len());
    if len == 0 {
        return None;
    }
    let raw: Vec<u16> = text[..len].iter().copied().chain([0]).collect();
    let mut out = vec![0u16; 32_768];
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(raw.as_ptr()), Some(&mut out)) } as usize;
    let full = if (1..=out.len()).contains(&written) { &out[..written - 1] } else { &text[..len] };
    Some(PathBuf::from(OsString::from_wide(full)))
}

/// Pictures Windows would take seconds and much memory for: more than 200 million pixels, or more than 40 million in
/// a file with less than one byte per 2,000 pixels; and icon files with more than 256 pictures. Only the header is
/// read. For a thumbnail Windows goes by the content, whatever the name says, and through shortcuts.
fn too_big(path: &Path, thumbnail: bool, depth: u32) -> Option<TypeOf> {
    let facts = Facts::of(path).ok().filter(|f| !f.is_dir && !f.online_only)?;
    if depth > 0 && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk")) {
        return too_big(&link_target(path)?, thumbnail, depth - 1);
    }
    if !thumbnail && kind_by_name(path) != Some(FileKind::Image) {
        return None;
    }
    let head = read_head(path, PICTURE_HEAD).ok()?;
    let icons = if head.starts_with(&[0, 0, 1, 0]) { head.get(4..6).map_or(0, |n| u16::from_le_bytes([n[0], n[1]])) } else { 0 };
    let (width, height) = header_size(&head)?;
    let pixels = u64::from(width) * u64::from(height);
    let refused = icons > 256 || pixels > 200_000_000 || (pixels > 40_000_000 && facts.size.saturating_mul(2000) < pixels);
    refused.then(|| TypeOf { name: path.to_path_buf(), is_dir: false })
}

/// The icon Windows shows for this kind of file. Even with SHGFI_USEFILEATTRIBUTES Windows reads an existing .exe or .ico
/// to draw its own icon, so it only gets a made-up name with the same ending, in a folder that does not exist.
fn type_icon(of: &TypeOf, size: u32) -> Option<Picture> {
    let (attributes, name) = match of.name.extension() {
        _ if of.is_dir => (FILE_ATTRIBUTE_DIRECTORY, "folder".to_owned()),
        Some(ending) => (FILE_ATTRIBUTE_NORMAL, format!("file.{}", ending.to_string_lossy())),
        None => (FILE_ATTRIBUTE_NORMAL, "file".to_owned()),
    };
    let made_up = HSTRING::from(format!("C:\\mac_into_pc-type-only\\{name}"));
    let mut info = SHFILEINFOW::default();
    let flags = SHGFI_SYSICONINDEX | SHGFI_USEFILEATTRIBUTES;
    let found = unsafe { SHGetFileInfoW(&made_up, attributes, Some(&mut info), size_of::<SHFILEINFOW>() as u32, flags) };
    if found == 0 {
        return None;
    }
    let list_size = if size > 48 { SHIL_JUMBO } else { SHIL_EXTRALARGE };
    let list: IImageList = unsafe { SHGetImageList(list_size as i32) }.ok()?;
    let icon = unsafe { Owned::new(list.GetIcon(info.iIcon, ILD_TRANSPARENT.0).ok()?) };
    icon_pixels(*icon)
}

fn icon_pixels(icon: HICON) -> Option<Picture> {
    let mut parts = ICONINFO::default();
    unsafe { GetIconInfo(icon, &mut parts) }.ok()?;
    let (colour, mask) = unsafe { (Owned::new(parts.hbmColor), Owned::new(parts.hbmMask)) };
    let (width, height, mut pixels) = read_bitmap(*colour)?;
    if pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
        // An icon without alpha: its mask says what is see-through (white in the mask).
        let (mask_width, mask_height, mask) = read_bitmap(*mask)?;
        if (mask_width, mask_height) != (width, height) {
            return None;
        }
        for (p, m) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(mask.as_chunks::<4>().0) {
            *p = if m[0] != 0 { [0; 4] } else { [p[0], p[1], p[2], 255] };
        }
    }
    picture(width, height, pixels, Alpha::Plain)
}

struct MemoryDc(HDC);

impl Drop for MemoryDc {
    fn drop(&mut self) {
        let _ = unsafe { DeleteDC(self.0) };
    }
}

/// Width, height and RGBA bytes, top row first, alpha as Windows left it.
fn read_bitmap(bitmap: HBITMAP) -> Option<(u32, u32, Vec<u8>)> {
    let mut about = BITMAP::default();
    let got = unsafe { GetObjectW(bitmap.into(), size_of::<BITMAP>() as i32, Some(&mut about as *mut BITMAP as *mut c_void)) };
    let (width, height) = (about.bmWidth, about.bmHeight.checked_abs()?);
    if got == 0 || !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
        return None;
    }
    let dc = MemoryDc(unsafe { CreateCompatibleDC(None) });
    if dc.0.is_invalid() {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height, // top row first
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let (width, height) = (width as u32, height as u32);
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    let rows = unsafe { GetDIBits(dc.0, bitmap, 0, height, Some(pixels.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS) };
    if rows != height as i32 {
        return None;
    }
    for p in pixels.as_chunks_mut::<4>().0 {
        p.swap(0, 2); // BGRA to RGBA
    }
    Some((width, height, pixels))
}

/// No alpha at all (every alpha 0, some colour) means an opaque picture; all zero stays fully transparent. Otherwise
/// `alpha` says how to read it; a guess is premultiplied unless some colour is above its alpha.
fn picture(width: u32, height: u32, mut pixels: Vec<u8>, alpha: Alpha) -> Option<Picture> {
    let all = pixels.as_chunks_mut::<4>().0;
    let premultiplied = if all.iter().all(|p| p[3] == 0) {
        if all.iter().any(|p| p[..3] != [0, 0, 0]) {
            all.iter_mut().for_each(|p| p[3] = 255);
        }
        false // opaque or empty: both readings agree
    } else {
        alpha == Alpha::Guess && !all.iter().any(|p| p[..3].iter().any(|c| *c > p[3]))
    };
    Some(Picture { pixels: RgbaImage::from_raw(width, height, pixels)?, premultiplied })
}

/// At most `size` on the longer side, with plain alpha. Shrinking works on premultiplied colours, so the colour of
/// transparent pixels never bleeds into the edges; a picture that is not shrunk keeps its exact values.
fn fit(picture: Picture, size: u32) -> RgbaImage {
    let Picture { mut pixels, mut premultiplied } = picture;
    let (w, h) = pixels.dimensions();
    let longest = w.max(h);
    if longest > size {
        if !premultiplied {
            for p in pixels.pixels_mut() {
                let alpha = p.0[3] as u32;
                for c in &mut p.0[..3] {
                    *c = ((*c as u32 * alpha + 127) / 255) as u8;
                }
            }
            premultiplied = true;
        }
        let scaled = |side: u32| ((side as f64 * size as f64 / longest as f64).round() as u32).clamp(1, size);
        pixels = image::imageops::resize(&pixels, scaled(w), scaled(h), FilterType::Lanczos3);
    }
    if premultiplied {
        for p in pixels.pixels_mut() {
            let alpha = p.0[3] as u32;
            for c in &mut p.0[..3] {
                *c = (*c as u32 * 255 + alpha / 2).checked_div(alpha).map_or(0, |plain| plain.min(255) as u8);
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;
    use std::fs;
    use windows::core::w;
    use windows::Win32::Storage::FileSystem::{SetFileAttributesW, FILE_ATTRIBUTE_OFFLINE};

    fn raw(pixels: &[[u8; 4]]) -> Vec<u8> {
        pixels.concat()
    }

    fn near(p: &Rgba<u8>, q: [u8; 4]) -> bool {
        p.0.iter().zip(q).all(|(a, b)| a.abs_diff(b) <= 1)
    }

    #[test]
    fn both_kinds_of_alpha() {
        // Plain alpha, also when no colour is above its alpha: exact when not shrunk, close when shrunk.
        for pixel in [[20, 200, 20, 128], [40, 40, 40, 50]] {
            let plain = picture(2, 1, raw(&[pixel, [255, 0, 0, 255]]), Alpha::Plain).unwrap();
            assert_eq!(fit(plain, 2).as_raw(), &raw(&[pixel, [255, 0, 0, 255]]));
            let shrunk = fit(picture(4, 2, raw(&[pixel; 8]), Alpha::Plain).unwrap(), 2);
            assert!(shrunk.pixels().all(|p| near(p, pixel)), "{shrunk:?}");
        }
        // Folder thumbnails: guessed.
        assert!(picture(1, 1, raw(&[[10, 100, 10, 128]]), Alpha::Guess).unwrap().premultiplied);
        assert!(!picture(1, 1, raw(&[[20, 200, 20, 128]]), Alpha::Guess).unwrap().premultiplied);
        let shrunk = fit(picture(4, 2, raw(&[[10, 100, 10, 128]; 8]), Alpha::Guess).unwrap(), 2);
        assert!(shrunk.pixels().all(|p| near(p, [20, 200, 20, 128])), "{shrunk:?}");
        // No alpha channel: opaque. Nothing at all: transparent, not black.
        for alpha in [Alpha::Plain, Alpha::Guess] {
            assert_eq!(fit(picture(1, 1, raw(&[[9, 8, 7, 0]]), alpha).unwrap(), 1).as_raw(), &raw(&[[9, 8, 7, 255]]));
            assert_eq!(fit(picture(2, 1, vec![0; 8], alpha).unwrap(), 2).as_raw(), &vec![0; 8]);
            assert_eq!(fit(picture(4, 4, vec![0; 64], alpha).unwrap(), 2).as_raw(), &vec![0; 16]);
        }
    }

    #[test]
    fn colours_come_back_from_premultiplied_alpha() {
        let made = |pixel| Picture { pixels: RgbaImage::from_pixel(4, 2, Rgba(pixel)), premultiplied: true };
        let out = fit(made([128, 0, 0, 128]), 4);
        assert_eq!(out.dimensions(), (4, 2));
        assert_eq!(out.get_pixel(0, 0), &Rgba([255, 0, 0, 128]));
        assert_eq!(fit(made([9, 9, 9, 0]), 4).get_pixel(0, 0), &Rgba([0, 0, 0, 0]));
    }

    #[test]
    fn shrinking_keeps_the_shape() {
        let empty = |w, h| Picture { pixels: RgbaImage::new(w, h), premultiplied: true };
        assert_eq!(fit(empty(256, 128), 64).dimensions(), (64, 32));
        assert_eq!(fit(empty(2000, 1), 64).dimensions(), (64, 1));
        assert_eq!(fit(empty(48, 48), 64).dimensions(), (48, 48));
    }

    #[test]
    fn shell_names() {
        assert!(is_shell_name("shell:AppsFolder\\x!App") && is_shell_name("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
        assert!(!is_shell_name("C:\\a.txt") && !is_shell_name("\u{20AC}\u{20AC}\u{20AC}"));
    }

    fn from_windows(target: &str, size: i32, thumbnail: bool) -> Option<(u32, u32, Vec<u8>)> {
        with_com(|| unsafe {
            let factory: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(target), None).ok()?;
            let what = if thumbnail { SIIGBF_THUMBNAILONLY } else { SIIGBF_ICONONLY };
            let bitmap = Owned::new(factory.GetImage(SIZE { cx: size, cy: size }, what | SIIGBF_BIGGERSIZEOK).ok()?);
            read_bitmap(*bitmap)
        })
    }

    /// Real exe icons at their own size come out exactly as Windows sent them: plain alpha.
    #[test]
    fn exe_icons_are_plain_alpha() {
        let mut exes: Vec<PathBuf> = fs::read_dir("C:\\Windows\\System32").unwrap().flatten().map(|e| e.path()).collect();
        exes.retain(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("exe")));
        exes.sort();
        let mut soft = 0;
        for exe in exes.iter().take(60) {
            let name = exe.to_string_lossy();
            let Some((w, h, mut sent)) = from_windows(&name, 256, false) else { continue };
            if sent.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                sent.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[..3] != [0, 0, 0]).for_each(|p| p[3] = 255);
            }
            soft += sent.as_chunks::<4>().0.iter().filter(|p| (1..255).contains(&p[3])).count();
            let ours = image::load_from_memory(&png(&name, 256, false).unwrap()).unwrap().to_rgba8();
            assert_eq!(ours.dimensions(), (w, h), "{name}");
            assert!(ours.as_raw() == &sent, "{name} differs from what Windows sent");
        }
        assert!(soft > 1000, "too few soft edges to prove anything: {soft}");
    }

    /// Run by hand with VT_MEDIA="a.mp4;b.pdf": asked at the size Windows sends, the thumbnail equals what Windows sent.
    #[test]
    #[ignore]
    fn media_thumbnails() {
        for name in std::env::var("VT_MEDIA").unwrap_or_default().split(';').filter(|n| !n.is_empty()) {
            let Some((w, h, mut sent)) = from_windows(name, 256, true) else {
                println!("{name}: Windows makes no thumbnail");
                continue;
            };
            if sent.as_chunks::<4>().0.iter().all(|p| p[3] == 0) {
                sent.as_chunks_mut::<4>().0.iter_mut().filter(|p| p[..3] != [0, 0, 0]).for_each(|p| p[3] = 255);
            }
            let ours = image::load_from_memory(&png(name, w.max(h), true).unwrap()).unwrap().to_rgba8();
            assert_eq!(ours.dimensions(), (w, h), "{name}");
            let opaque = sent.as_chunks::<4>().0.iter().filter(|p| p[3] == 255).count() * 100 / (w * h) as usize;
            // Two calls may come from different cached sizes, so colours may differ a little; alpha may not.
            let alphas = |b: &[u8]| b.as_chunks::<4>().0.iter().map(|p| p[3]).collect::<Vec<_>>();
            let drift = ours.as_raw().iter().zip(&sent).map(|(a, b)| a.abs_diff(*b) as usize).sum::<usize>() / sent.len();
            println!("{name}: {w}x{h}, {opaque}% opaque, average colour drift {drift}");
            assert_eq!(alphas(ours.as_raw()), alphas(&sent), "{name}");
            assert!(drift <= 2, "{name}");
            let small = image::load_from_memory(&png(name, 64, true).unwrap()).unwrap().to_rgba8();
            assert!(small.width().max(small.height()) <= 64);
        }
    }

    /// A folder thumbnail (premultiplied on this PC) keeps the alpha of what Windows sent.
    #[test]
    fn folder_thumbnail_is_guessed() {
        let dir = std::env::temp_dir().join(format!("vt-files-folder-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        image::RgbaImage::from_fn(90, 60, |x, _| Rgba([200, 40, (x * 2) as u8, 160])).save(dir.join("a.png")).unwrap();
        let name = dir.to_string_lossy().into_owned();
        let sent = from_windows(&name, 256, true);
        let ours = png(&name, 256, true).map(|p| image::load_from_memory(&p).unwrap().to_rgba8());
        fs::remove_dir_all(&dir).unwrap();
        let (Some((w, h, sent)), Some(ours)) = (sent, ours) else { return }; // no folder thumbnails on this PC
        let kind = picture(w, h, sent.clone(), Alpha::Guess).unwrap().premultiplied;
        println!("folder thumbnail premultiplied: {kind}");
        let alphas = |b: &[u8]| b.as_chunks::<4>().0.iter().map(|p| p[3]).collect::<Vec<_>>();
        assert_eq!(alphas(ours.as_raw()), alphas(&sent));
    }

    /// A shortcut with this icon file, and no target.
    fn lnk_with(icon: &str) -> Vec<u8> {
        let mut lnk = vec![0u8; 0x4C];
        lnk[0] = 0x4C;
        // The class of shortcuts: {00021401-0000-0000-C000-000000000046}.
        lnk[4..20].copy_from_slice(&[1, 0x14, 2, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46]);
        lnk[20] = 0x40 | 0x80;
        lnk[60] = 1; // shown as usual
        let icon: Vec<u16> = icon.encode_utf16().collect();
        lnk.extend((icon.len() as u16).to_le_bytes());
        lnk.extend(icon.iter().flat_map(|u| u.to_le_bytes()));
        lnk.extend([0, 0, 0, 0]);
        lnk
    }

    #[test]
    fn the_folder_of_an_app_from_the_store_is_taken_apart() {
        let of = |p: &str| in_package(Path::new(p));
        assert_eq!(of("C:\\Program Files\\WindowsApps\\Sam_1.2.3.0_x64__abc\\app\\Sam.exe"), Some(("Sam_abc".into(), "app\\Sam.exe".into())));
        assert_eq!(of("D:\\windowsapps\\A.B_1_neutral_en-us_x1\\b.ICO"), Some(("A.B_x1".into(), "b.ICO".into())));
        for bad in ["C:\\Apps\\Sam_1.2.3.0_x64__abc\\Sam.exe", "C:\\WindowsApps\\Sam.exe", "C:\\WindowsApps\\Sam_1_x64__abc", "C:\\WindowsApps\\Sam_1_x64__abc\\..\\Sam.exe",
            "C:\\WindowsApps\\Sam_1_x64__abc\\Sam.lnk", "C:\\WindowsApps\\_1_x64__abc\\Sam.exe", "C:\\WindowsApps\\Sam_1_x64__\\Sam.exe", ""] {
            assert_eq!(of(bad), None, "{bad}");
        }
        assert!(installed("Mac_into_pc.Nobody_abcdefghijklm").is_empty());
    }

    /// The shortcut names an old version of the calculator of this PC. Without one there is nothing to look at.
    #[test]
    fn a_shortcut_to_an_older_version_shows_the_icon_of_the_installed_one() {
        let family = "Microsoft.WindowsCalculator_8wekyb3d8bbwe";
        let Some(now) = installed(family).into_iter().map(|d| d.join("CalculatorApp.exe")).find(|p| p.is_file()) else { return };
        let dir = std::env::temp_dir().join(format!("vt-files-moved-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, icon: &str| { let p = dir.join(name); fs::write(&p, lnk_with(icon)).unwrap(); p };
        let old = write("old.lnk", "C:\\Program Files\\WindowsApps\\Microsoft.WindowsCalculator_1.0.0.0_x64__8wekyb3d8bbwe\\CalculatorApp.exe");
        let gone = write("gone.lnk", "C:\\Program Files\\WindowsApps\\Mac_into_pc.Nobody_1.0.0.0_x64__abcdefghijklm\\Nobody.exe");
        let fine = write("fine.lnk", &now.to_string_lossy());
        let show = |p: &Path| png(&p.to_string_lossy(), 64, false).map(|b| image::load_from_memory(&b).unwrap().to_rgba8());
        let found = (moved_icon(&old), moved_icon(&gone), moved_icon(&fine));
        let (a, b, blank) = (show(&old), show(&now), show(&gone));
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(found, (Some(now), None, None));
        assert!(a.is_some() && a == b && a != blank);
    }

    #[test]
    fn lnk_bytes() {
        // Header with HasIconLocation | IsUnicode, the ICON_LOCATION string, then an IconEnvironmentDataBlock.
        let mut lnk = vec![0u8; 0x4C];
        lnk[0] = 0x4C;
        lnk[20] = 0x40 | 0x80;
        let icon: Vec<u16> = "C:\\icons\\a.ico".encode_utf16().collect();
        lnk.extend((icon.len() as u16).to_le_bytes());
        lnk.extend(icon.iter().flat_map(|u| u.to_le_bytes()));
        let mut block = vec![0u8; 0x314];
        block[..4].copy_from_slice(&0x314u32.to_le_bytes());
        block[4..8].copy_from_slice(&0xA000_0007u32.to_le_bytes());
        for (i, u) in "%SystemRoot%\\b.ico".encode_utf16().enumerate() {
            block[268 + 2 * i..270 + 2 * i].copy_from_slice(&u.to_le_bytes());
        }
        lnk.extend(block);
        lnk.extend([0, 0, 0, 0]);
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(lnk_icon_files(&lnk), [PathBuf::from("C:\\icons\\a.ico"), PathBuf::from(format!("{root}\\b.ico"))]);
        // Damaged: every cut and many flipped bytes, no panic.
        for end in 0..lnk.len() {
            let _ = lnk_icon_files(&lnk[..end]);
        }
        for at in 0..lnk.len() {
            let mut bad = lnk.clone();
            bad[at] ^= 0xFF;
            let _ = lnk_icon_files(&bad);
        }
        assert!(lnk_icon_files(b"not a shortcut").is_empty());
    }

    #[test]
    fn ini_files() {
        let text = "[.ShellClassInfo]\r\nIconResource=%SystemRoot%\\x.dll,-12\r\n[Other]\r\nIconFile=no.ico\r\n[.shellclassinfo]\r\niconfile = \"rel.ico\"\r\n";
        let found = ini_values(text, ".ShellClassInfo", &["IconResource", "IconFile"]);
        assert_eq!(found, ["%SystemRoot%\\x.dll,-12", "\"rel.ico\""]);
        let root = std::env::var("SystemRoot").unwrap();
        assert_eq!(ini_path(Path::new("D:\\f"), &found[0]), PathBuf::from(format!("{root}\\x.dll")));
        assert_eq!(ini_path(Path::new("D:\\f"), &found[1]), PathBuf::from("D:\\f\\rel.ico"));
        assert_eq!(ini_path(Path::new("D:\\f"), "C:\\a,b.ico"), PathBuf::from("C:\\a,b.ico"));
        assert_eq!(ini_path(Path::new("D:\\f"), "file:///C:/my%20icons/a.ico"), PathBuf::from("C:\\my icons\\a.ico"));
        assert_eq!(ini_path(Path::new("D:\\f"), "FILE://server/share/a.ico,3"), PathBuf::from("\\\\server\\share\\a.ico"));
    }

    #[test]
    fn slow_work_is_given_up_and_never_piles_up() {
        static BUSY: AtomicUsize = AtomicUsize::new(0);
        let slow = |ms: u64| {
            in_time(&BUSY, Duration::from_millis(100), move || {
                std::thread::sleep(Duration::from_millis(ms));
                Some(ms)
            })
        };
        assert_eq!(slow(0), Some(0));
        for _ in 0..MAX_LATE {
            assert_eq!(slow(1000), None);
        }
        assert_eq!(slow(0), None, "too many are still busy");
        std::thread::sleep(Duration::from_millis(1500));
        assert_eq!((slow(0), BUSY.load(Ordering::SeqCst)), (Some(0), 0));
    }

    #[test]
    fn a_picture_that_windows_does_not_draw_in_time() {
        let t = Temp(std::env::temp_dir().join(format!("vt-files-own-{}", std::process::id())));
        fs::create_dir_all(&t.0).unwrap();
        // Red above blue; the camera lay on its side, so it is shown red at the right.
        let flag = image::RgbImage::from_fn(80, 40, |_, y| image::Rgb(if y < 20 { [220, 20, 20] } else { [20, 20, 220] }));
        let mut jpeg = Vec::new();
        flag.write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg).unwrap();
        let turned = b"\xFF\xE1\0\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
        let (photo, note, broken, cloud) = (t.0.join("a.jpg"), t.0.join("a.txt"), t.0.join("b.png"), t.0.join("c.jpg"));
        fs::write(&photo, [&jpeg[..2], turned, &jpeg[2..]].concat()).unwrap();
        fs::copy(&photo, &note).unwrap();
        fs::copy(&photo, &cloud).unwrap();
        fs::write(&broken, b"\x89PNG\r\n\x1a\n and no more").unwrap();
        offline(&cloud);
        let got = own(&photo).unwrap();
        assert_eq!((got.pixels.dimensions(), got.premultiplied), ((40, 80), false));
        let (left, right) = (got.pixels.get_pixel(5, 40).0, got.pixels.get_pixel(34, 40).0);
        assert!(left[2] > 180 && left[0] < 60 && right[0] > 180 && right[2] < 60, "{left:?} {right:?}");
        assert!([&note, &broken, &cloud, &t.0, &t.0.join("gone.png")].iter().all(|p| own(p).is_none()));
    }

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn offline(path: &Path) {
        unsafe { SetFileAttributesW(&HSTRING::from(path), FILE_ATTRIBUTE_OFFLINE) }.unwrap();
    }

    fn shortcut(link: &Path, target: &Path, icon: Option<&Path>) {
        with_com(|| unsafe {
            let made: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
            made.SetPath(&HSTRING::from(target)).unwrap();
            if let Some(icon) = icon {
                made.SetIconLocation(&HSTRING::from(icon), 0).unwrap();
            }
            made.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(link), true).unwrap();
            Some(())
        })
        .unwrap();
    }

    #[test]
    fn online_only_files_and_shortcuts_get_the_type_icon() {
        let t = Temp(std::env::temp_dir().join(format!("vt-files-cloud-{}", std::process::id())));
        fs::create_dir_all(&t.0).unwrap();
        let local = t.0.join("local.exe");
        let cloud = t.0.join("cloud.exe");
        let cloud_icon = t.0.join("cloud.ico");
        for file in [&local, &cloud, &cloud_icon] {
            fs::copy("C:\\Windows\\System32\\notepad.exe", file).unwrap();
        }
        let (to_local, to_cloud, cloud_drawn, twice) = (t.0.join("a.lnk"), t.0.join("b.lnk"), t.0.join("c.lnk"), t.0.join("d.lnk"));
        shortcut(&to_local, &local, None);
        shortcut(&to_cloud, &cloud, None);
        shortcut(&cloud_drawn, &local, Some(&cloud_icon));
        shortcut(&twice, &to_cloud, None);
        offline(&cloud);
        offline(&cloud_icon);

        let stand = |p: &Path| with_com(|| stand_in(p, LINK_DEPTH).map(|s| (s.name, s.is_dir)));
        assert_eq!(stand(&local), None);
        assert_eq!(stand(&to_local), None);
        assert_eq!(stand(&cloud), Some((cloud.clone(), false)));
        assert_eq!(stand(&to_cloud), Some((cloud.clone(), false)));
        assert_eq!(stand(&twice), Some((cloud.clone(), false)));
        assert_eq!(stand(&cloud_drawn), Some((local.clone(), false)));
        assert_eq!(stand(&t.0), None);

        // "shell:" names that end at a file or folder are checked by that path; a packaged app has none.
        let path_of = |name: PCWSTR| with_com(|| file_path(&unsafe { SHCreateItemFromParsingName::<_, _, IShellItem>(name, None) }.ok()?));
        assert_eq!(path_of(w!("shell:Windows")), Some(PathBuf::from("C:\\Windows")));
        assert_eq!(path_of(w!("shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App")), None);

        let generic = fit(with_com(|| type_icon(&TypeOf { name: "x.exe".into(), is_dir: false }, 64)).unwrap(), 64);
        let ours = |p: &Path| image::load_from_memory(&png(&p.to_string_lossy(), 64, false).unwrap()).unwrap().to_rgba8();
        assert_eq!(ours(&cloud).as_raw(), generic.as_raw());
        assert_ne!(ours(&local).as_raw(), generic.as_raw(), "notepad has its own icon");
        assert_eq!(png(&cloud.to_string_lossy(), 64, true), None);
        assert_eq!(png(&to_cloud.to_string_lossy(), 64, true), None);
    }

    #[test]
    fn what_is_on_the_network_stays_shut() {
        let t = Temp(std::env::temp_dir().join(format!("vt-files-far-{}", std::process::id())));
        let share = t.0.join("share");
        fs::create_dir_all(&share).unwrap();
        let (exe, icon, lost) = (share.join("a.exe"), share.join("a.ico"), share.join("never there.docx"));
        fs::copy("C:\\Windows\\System32\\notepad.exe", &exe).unwrap();
        fs::copy(&exe, &icon).unwrap();
        let (to_far, drawn, near) = (t.0.join("a.lnk"), t.0.join("b.lnk"), t.0.join("c.lnk"));
        let notepad = Path::new("C:\\Windows\\System32\\notepad.exe");
        shortcut(&to_far, &exe, None);
        shortcut(&drawn, notepad, Some(&icon));
        shortcut(&near, notepad, None);
        let far = |p: &Path| p.starts_with(&share);
        let shut = |p: &Path| with_com(|| closed(p, LINK_DEPTH, &far).map(|s| (s.name, s.is_dir)));
        assert_eq!(shut(&exe), Some((exe.clone(), false)));
        assert_eq!(shut(&lost), Some((lost.clone(), false)), "answered without asking whether it is there");
        assert_eq!(shut(&share.join("folder")).map(|s| s.1), Some(true));
        assert_eq!(shut(&to_far), Some((exe.clone(), false)));
        assert!(shut(&drawn).is_some_and(|s| s.0.ends_with("notepad.exe")));
        assert_eq!(shut(&near), None);
        // A share that does not exist: the icon of the type comes at once.
        let started = std::time::Instant::now();
        assert!(png("\\\\mac_into_pc-no-such-pc\\share\\a.exe", 32, false).is_some());
        assert!(started.elapsed() < Duration::from_secs(2), "{:?}", started.elapsed());
    }

    #[test]
    fn every_known_ending_has_an_app() {
        let app = opener("txt").unwrap();
        assert!(app.starts_with("shell:AppsFolder\\") || Path::new(&app).is_absolute(), "{app}");
        assert_eq!((opener("mac_into_pc-nothing"), opener("")), (None, None));
    }

    /// A tiny PNG that claims to be huge is refused before Windows sees it.
    #[test]
    fn huge_pictures_are_refused() {
        let t = Temp(std::env::temp_dir().join(format!("vt-files-huge-{}", std::process::id())));
        fs::create_dir_all(&t.0).unwrap();
        let claim = |w: u32, h: u32| {
            let mut png = Vec::new();
            image::RgbaImage::new(1, 1).write_to(&mut Cursor::new(&mut png), ImageFormat::Png).unwrap();
            png[16..20].copy_from_slice(&w.to_be_bytes());
            png[20..24].copy_from_slice(&h.to_be_bytes());
            png
        };
        let huge = t.0.join("huge.png");
        fs::write(&huge, claim(60_000, 60_000)).unwrap();
        let sparse = t.0.join("sparse.png");
        fs::write(&sparse, claim(8_000, 6_000)).unwrap();
        let fine = t.0.join("fine.png");
        image::RgbaImage::new(300, 200).save(&fine).unwrap();
        let big = |p: &Path| with_com(|| too_big(p, true, LINK_DEPTH)).is_some();
        assert!(big(&huge) && big(&sparse) && !big(&fine));
        // By another name, through shortcuts, and an icon file with a huge list.
        let (jfif, link, twice, ico) = (t.0.join("a.jfif"), t.0.join("a.lnk"), t.0.join("b.lnk"), t.0.join("a.ico"));
        fs::copy(&huge, &jfif).unwrap();
        shortcut(&link, &huge, None);
        shortcut(&twice, &link, None);
        fs::write(&ico, [&[0, 0, 1, 0, 0xFF, 0xFF][..], &[16; 4096][..]].concat()).unwrap();
        assert!(big(&jfif) && big(&link) && big(&twice) && big(&ico));
        let started = std::time::Instant::now();
        assert_eq!(png(&huge.to_string_lossy(), 128, true), None);
        let icon = png(&huge.to_string_lossy(), 128, false).unwrap();
        let generic = fit(with_com(|| type_icon(&TypeOf { name: "x.png".into(), is_dir: false }, 128)).unwrap(), 128);
        assert_eq!(image::load_from_memory(&icon).unwrap().to_rgba8().as_raw(), generic.as_raw());
        assert!(started.elapsed().as_secs() < 2, "{:?}", started.elapsed());
    }
}
