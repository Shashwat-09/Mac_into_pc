//! What a file is and what to show for it. Files that live only in the cloud are never opened.
use crate::*;
use std::fs::{self, File, Metadata};
use std::io::{self, Read};
use std::os::windows::fs::MetadataExt;
use std::time::{SystemTime, UNIX_EPOCH};
use windows::Win32::Globalization::{MultiByteToWideChar, CP_ACP, MULTI_BYTE_TO_WIDE_CHAR_FLAGS};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_OFFLINE, FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS, FILE_ATTRIBUTE_RECALL_ON_OPEN, FILE_ATTRIBUTE_SYSTEM,
};

const TEXT_LIMIT: usize = 200 * 1024;
const SNIFF_LIMIT: usize = 4 * 1024;
pub(crate) const PICTURE_HEAD: usize = 1024 * 1024;
const PICTURE_MAX: usize = 4 * 1024 * 1024;
const CHILDREN_LIMIT: usize = 10_000;
const ONLINE_ONLY: &str = "This file is online only. Open it to download it.";
const SKIPPED_ENDINGS: [&str; 6] = [".tmp", ".crdownload", ".part", ".partial", ".download", ".opdownload"];

/// Turns two bytes into one UTF-16 unit.
type Unit = fn([u8; 2]) -> u16;

pub fn kind_of(p: &Path) -> FileKind {
    kind_with(p, Facts::of(p).ok().as_ref())
}

pub fn load(p: &Path) -> Result<Preview, String> {
    let facts = Facts::of(p).map_err(plain)?;
    // Before anything below opens the file: reading it would start a download.
    if facts.online_only && !facts.is_dir {
        return Err(ONLINE_ONLY.into());
    }
    let mut preview = Preview { item: item(p, &facts), text: None, children: None, width: None, height: None, opens_with: program_of(p, facts.is_dir) };
    match preview.item.kind {
        FileKind::Folder => preview.children = count_children(p),
        FileKind::Text => preview.text = Some(read_text(p).map_err(plain)?),
        FileKind::Image => (preview.width, preview.height) = picture_size(p).unzip(),
        _ => {}
    }
    Ok(preview)
}

/// Only asks the registry of file types; the file is not opened. Programs that open everything themselves (exe) have no other.
fn program_of(p: &Path, is_dir: bool) -> Option<String> {
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::UI::Shell::{AssocQueryStringW, ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_NOTRUNCATE, ASSOCSTR_FRIENDLYAPPNAME};
    let ending = p.extension().filter(|_| !is_dir)?.to_string_lossy().to_lowercase();
    if ["exe", "com", "bat", "cmd", "msi", "lnk", "url"].contains(&ending.as_str()) { return None; }
    let (mut name, mut n) = ([0u16; 128], 128u32);
    let flags = ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_NOTRUNCATE;
    unsafe { AssocQueryStringW(flags, ASSOCSTR_FRIENDLYAPPNAME, &HSTRING::from(format!(".{ending}")), None, Some(PWSTR(name.as_mut_ptr())), &mut n) }.ok().ok()?;
    let name = String::from_utf16_lossy(&name[..name.iter().position(|c| *c == 0)?]);
    Some(name.trim().to_string()).filter(|n| !n.is_empty())
}

pub fn list_folder(dir: &Path, limit: usize) -> Result<Vec<Item>, String> {
    if !Facts::of(dir).map_err(plain)?.is_dir {
        return Err("This is not a folder.".into());
    }
    let mut found: Vec<(PathBuf, String, Facts)> = readable_entries(fs::read_dir(dir).map_err(plain)?)
        .filter_map(|entry| {
            // Comes with the folder listing, the file itself is not opened.
            let meta = entry.metadata().ok()?;
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if skipped(&name, meta.file_attributes()) {
                return None;
            }
            let path = entry.path();
            let facts = Facts::from_link_or_file(&path, meta);
            Some((path, name, facts))
        })
        .collect();
    found.sort_by(|a, b| b.2.modified_at.cmp(&a.2.modified_at).then_with(|| a.1.cmp(&b.1)));
    Ok(found.iter().take(limit).map(|(path, _, facts)| item(path, facts)).collect())
}

/// Skips an entry that cannot be read, and stops when the next one fails too: a drive that went away fails for ever.
fn readable_entries<T>(entries: impl Iterator<Item = io::Result<T>>) -> impl Iterator<Item = T> {
    let mut failed = false;
    entries
        .map_while(move |entry| match entry {
            Ok(entry) => {
                failed = false;
                Some(Some(entry))
            }
            Err(_) if failed => None,
            Err(_) => {
                failed = true;
                Some(None)
            }
        })
        .flatten()
}

/// Hidden and system files, unfinished downloads and Office lock files. `name` in lower case.
fn skipped(name: &str, attributes: u32) -> bool {
    attributes & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0
        || name == "desktop.ini"
        || name.starts_with("~$")
        || SKIPPED_ENDINGS.iter().any(|end| name.ends_with(end))
}

/// What is known about a file without reading its content.
pub(crate) struct Facts {
    pub is_dir: bool,
    pub online_only: bool,
    /// Of the entry itself, links not followed.
    pub attributes: u32,
    pub size: u64,
    modified_at: Option<SystemTime>,
}

impl Facts {
    /// Asks for attributes only, which never downloads a cloud file.
    pub(crate) fn of(p: &Path) -> io::Result<Facts> {
        let own = fs::symlink_metadata(p)?;
        if own.file_type().is_symlink() {
            fs::metadata(p)?; // a link to nothing is an error here
        }
        Ok(Facts::from_link_or_file(p, own))
    }

    /// `own` describes the entry itself. For links and junctions the target counts, when it is there.
    fn from_link_or_file(p: &Path, own: Metadata) -> Facts {
        if own.file_type().is_symlink() {
            if let Ok(target) = fs::metadata(p) {
                let mut facts = Facts::from(&target);
                facts.online_only |= online_only(own.file_attributes());
                facts.attributes = own.file_attributes();
                return facts;
            }
        }
        Facts::from(&own)
    }

    fn from(meta: &Metadata) -> Facts {
        let is_dir = meta.is_dir();
        Facts {
            is_dir,
            online_only: online_only(meta.file_attributes()),
            attributes: meta.file_attributes(),
            size: if is_dir { 0 } else { meta.len() },
            modified_at: meta.modified().ok(),
        }
    }

    /// Unix seconds.
    fn modified(&self) -> u64 {
        self.modified_at.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs())
    }
}

fn online_only(attributes: u32) -> bool {
    attributes & (FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | FILE_ATTRIBUTE_RECALL_ON_OPEN.0 | FILE_ATTRIBUTE_OFFLINE.0) != 0
}

fn item(p: &Path, facts: &Facts) -> Item {
    let name = p.file_name().unwrap_or(p.as_os_str());
    Item {
        path: p.to_string_lossy().into_owned(),
        name: name.to_string_lossy().into_owned(),
        kind: kind_with(p, Some(facts)),
        is_dir: facts.is_dir,
        size: facts.size,
        modified: facts.modified(),
    }
}

/// `facts` is None when the file is not there: then only the name counts.
fn kind_with(p: &Path, facts: Option<&Facts>) -> FileKind {
    if facts.is_some_and(|f| f.is_dir) {
        return FileKind::Folder;
    }
    let readable = facts.is_some_and(|f| !f.online_only);
    match kind_by_name(p) {
        // A text name on binary content.
        Some(FileKind::Text) if readable && sniff(p, true) == Some(false) => FileKind::Other,
        Some(kind) => kind,
        None if p.extension().is_none() && readable && sniff(p, false) == Some(true) => FileKind::Text,
        None => FileKind::Other,
    }
}

pub(crate) fn kind_by_name(p: &Path) -> Option<FileKind> {
    let ending = match p.extension() {
        Some(ending) => ending.to_str()?,
        None => p.file_name()?.to_str()?.strip_prefix('.')?, // ".gitignore" is all ending
    };
    Some(match ending.to_lowercase().as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "avif" | "ico" => FileKind::Image,
        "mp4" | "webm" | "mov" | "m4v" | "mkv" => FileKind::Video,
        "mp3" | "m4a" | "wav" | "flac" | "ogg" | "opus" | "aac" => FileKind::Audio,
        "pdf" => FileKind::Pdf,
        "txt" | "md" | "csv" | "tsv" | "json" | "jsonc" | "xml" | "yaml" | "yml" | "toml" | "ini" | "cfg" | "log" | "rs" | "py" | "js" | "ts"
        | "tsx" | "jsx" | "html" | "css" | "c" | "h" | "cpp" | "cs" | "java" | "kt" | "go" | "rb" | "php" | "ps1" | "bat" | "cmd" | "sh"
        | "sql" | "gitignore" => FileKind::Text,
        _ => return None,
    })
}

/// Whether the first 4 KB look like text; None when the file cannot be read. `named`: the name says text.
fn sniff(p: &Path, named: bool) -> Option<bool> {
    read_head(p, SNIFF_LIMIT).ok().map(|head| looks_like_text(&head, named))
}

/// Control characters that no text has; NUL is one of them. Tab, line ends, form feed and ESC (colours in logs) are fine.
fn is_control(b: u8) -> bool {
    b == 0x7F || (b < 0x20 && !matches!(b, 0x09 | 0x0A | 0x0D | 0x0C | 0x1B))
}

/// How well-known binary files start. Quiet sound or a small picture may have few control characters.
const BINARY_STARTS: [&[u8]; 9] =
    [b"\x89PNG", b"RIFF", b"PK\x03\x04", b"%PDF-", b"\x1F\x8B", b"GIF8", b"\xFF\xD8\xFF", b"7z\xBC\xAF", b"ID3"];

/// UTF-16, or no NUL byte. A file with a text name may also have a few NULs: up to 2 percent control characters, or
/// NULs only at the end. Compressed data has about 11 percent.
fn looks_like_text(head: &[u8], named: bool) -> bool {
    if head.starts_with(&[0xFF, 0xFE]) || head.starts_with(&[0xFE, 0xFF]) || utf16_without_bom(head).is_some() {
        return true;
    }
    if BINARY_STARTS.iter().any(|start| head.starts_with(start)) || (!named && head.contains(&0)) {
        return false;
    }
    let end = head.iter().rposition(|b| *b != 0).map_or(0, |last| last + 1);
    let controls = head[..end].iter().filter(|b| is_control(**b)).count();
    controls * 50 <= end
}

/// UTF-16 without a byte order mark, for alphabets whose letters share one high byte: Latin (00), Greek (03),
/// Cyrillic (04), Hebrew and Armenian (05). Nine in ten units must have high byte 00 or that one value, and no unit may
/// be a control character other than tab and line ends, so binaries with small numbers (01 00 02 00) are not text.
fn utf16_without_bom(bytes: &[u8]) -> Option<Unit> {
    let pairs = bytes[..bytes.len().min(SNIFF_LIMIT)].as_chunks::<2>().0;
    if pairs.len() < 2 {
        return None;
    }
    let order: [Unit; 2] = [u16::from_le_bytes, u16::from_be_bytes];
    order.into_iter().find(|unit| {
        let units: Vec<u16> = pairs.iter().map(|two| unit(*two)).collect();
        let control = |u: &u16| *u < 0x20 && !matches!(*u, 0x09 | 0x0A | 0x0D);
        if units.iter().any(control) {
            return false;
        }
        let mut seen = [0usize; 6];
        for u in &units {
            if let Some(n) = seen.get_mut(usize::from(*u >> 8)) {
                *n += 1;
            }
        }
        let letters = seen[1..].iter().max().copied().unwrap_or(0);
        (seen[0] + letters) * 10 >= units.len() * 9
    })
}

pub(crate) fn read_head(p: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let mut head = Vec::new();
    File::open(p)?.take(limit as u64).read_to_end(&mut head)?;
    Ok(head)
}

fn read_text(p: &Path) -> io::Result<String> {
    let mut bytes = read_head(p, TEXT_LIMIT + 1)?;
    let cut = bytes.len() > TEXT_LIMIT;
    bytes.truncate(TEXT_LIMIT);
    Ok(decode(&bytes, cut))
}

/// A whole small text file (.url, desktop.ini) in any of the encodings below.
pub(crate) fn decode_text(bytes: &[u8]) -> String {
    decode(bytes, false)
}

/// `cut`: the file goes on after these bytes, so the last character may be incomplete. NULs are dropped.
fn decode(bytes: &[u8], cut: bool) -> String {
    let text = decode_with_nuls(bytes, cut);
    if text.contains('\0') {
        text.replace('\0', "")
    } else {
        text
    }
}

fn decode_with_nuls(bytes: &[u8], cut: bool) -> String {
    match bytes {
        [0xFF, 0xFE, rest @ ..] => decode_utf16(rest, u16::from_le_bytes, cut),
        [0xFE, 0xFF, rest @ ..] => decode_utf16(rest, u16::from_be_bytes, cut),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8_lossy(if cut { whole_chars(rest) } else { rest }).into_owned(),
        _ => {
            if let Some(unit) = utf16_without_bom(bytes) {
                return decode_utf16(bytes, unit, cut);
            }
            // A character cut at the limit does not make the text invalid UTF-8.
            let whole = if cut { whole_chars(bytes) } else { bytes };
            if mostly_invalid_utf8(whole) {
                if let Some(text) = decode_ansi(bytes) {
                    return text;
                }
            }
            String::from_utf8_lossy(whole).into_owned()
        }
    }
}

/// More than half of the non-ASCII bytes are not part of a valid UTF-8 character.
fn mostly_invalid_utf8(mut bytes: &[u8]) -> bool {
    let non_ascii = bytes.iter().filter(|b| !b.is_ascii()).count();
    let mut invalid = 0;
    while let Err(e) = std::str::from_utf8(bytes) {
        let bad = e.error_len().unwrap_or(bytes.len() - e.valid_up_to());
        invalid += bad;
        bytes = &bytes[e.valid_up_to() + bad..];
    }
    invalid * 2 > non_ascii
}

fn decode_utf16(bytes: &[u8], unit: Unit, cut: bool) -> String {
    let mut units: Vec<u16> = bytes.as_chunks().0.iter().map(|two| unit(*two)).collect();
    if cut && units.last().is_some_and(|u| (0xD800..0xDC00).contains(u)) {
        units.pop(); // first half of a pair
    }
    String::from_utf16_lossy(&units)
}

/// Older Windows text files use the code page of the PC (Windows-1252 in western Europe and America).
pub(crate) fn decode_ansi(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() > TEXT_LIMIT {
        return None;
    }
    let flags = MULTI_BYTE_TO_WIDE_CHAR_FLAGS::default();
    let needed = unsafe { MultiByteToWideChar(CP_ACP, flags, bytes, None) };
    let mut wide = vec![0u16; usize::try_from(needed).ok().filter(|n| *n > 0)?];
    let written = unsafe { MultiByteToWideChar(CP_ACP, flags, bytes, Some(&mut wide)) };
    wide.truncate(usize::try_from(written).ok().filter(|n| *n > 0)?);
    Some(String::from_utf16_lossy(&wide))
}

/// Drops a UTF-8 character at the end that lost its last bytes.
fn whole_chars(bytes: &[u8]) -> &[u8] {
    for back in 1..=bytes.len().min(3) {
        let at = bytes.len() - back;
        let needs = match bytes[at] {
            0x80..=0xBF => continue,
            0xC2..=0xDF => 2,
            0xE0..=0xEF => 3,
            0xF0..=0xF4 => 4,
            _ => 1,
        };
        return if needs > back { &bytes[..at] } else { bytes };
    }
    bytes
}

fn count_children(p: &Path) -> Option<u32> {
    count_up_to_limit(readable_entries(fs::read_dir(p).ok()?))
}

/// At most CHILDREN_LIMIT + 1, which stands for "more than CHILDREN_LIMIT".
fn count_up_to_limit<T>(children: impl Iterator<Item = T>) -> Option<u32> {
    u32::try_from(children.take(CHILDREN_LIMIT + 1).count()).ok()
}

/// From the first 1 MB, then at most 4 MB (JPEG metadata can come before the size).
fn picture_size(p: &Path) -> Option<(u32, u32)> {
    for limit in [PICTURE_HEAD, PICTURE_MAX] {
        let head = read_head(p, limit).ok()?;
        let size = header_size(&head);
        if size.is_some() || head.len() < limit {
            return size;
        }
    }
    None
}

/// Width and height written at the start of a PNG, GIF, BMP, WebP, ICO or JPEG file. Nothing is decoded.
pub(crate) fn header_size(b: &[u8]) -> Option<(u32, u32)> {
    let u16le = |at: usize| b.get(at..at + 2).map(|x| u16::from_le_bytes([x[0], x[1]]) as u32);
    let u32le = |at: usize| b.get(at..at + 4).map(|x| u32::from_le_bytes([x[0], x[1], x[2], x[3]]));
    let u32be = |at: usize| b.get(at..at + 4).map(|x| u32::from_be_bytes([x[0], x[1], x[2], x[3]]));
    let u24le = |at: usize| b.get(at..at + 3).map(|x| u32::from_le_bytes([x[0], x[1], x[2], 0]));
    let size = if b.starts_with(b"\x89PNG\r\n\x1a\n") && b.get(12..16) == Some(b"IHDR") {
        (u32be(16)?, u32be(20)?)
    } else if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        (u16le(6)?, u16le(8)?)
    } else if b.starts_with(b"BM") {
        if u32le(14)? == 12 {
            (u16le(18)?, u16le(20)?)
        } else {
            ((u32le(18)? as i32).unsigned_abs(), (u32le(22)? as i32).unsigned_abs())
        }
    } else if b.starts_with(b"RIFF") && b.get(8..12) == Some(b"WEBP") {
        match b.get(12..16)? {
            b"VP8 " if b.get(23..26) == Some(&[0x9D, 0x01, 0x2A]) => (u16le(26)? & 0x3FFF, u16le(28)? & 0x3FFF),
            b"VP8L" if b.get(20) == Some(&0x2F) => {
                let bits = u32le(21)?;
                ((bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1)
            }
            b"VP8X" => (u24le(24)? + 1, u24le(27)? + 1),
            _ => return None,
        }
    } else if b.starts_with(&[0, 0, 1, 0]) {
        // ICO: the largest picture in its list; 0 stands for 256.
        let side = |v: &u8| if *v == 0 { 256 } else { u32::from(*v) };
        (0..u16le(4)? as usize).filter_map(|i| b.get(6 + 16 * i..8 + 16 * i)).map(|e| (side(&e[0]), side(&e[1]))).max_by_key(|(w, h)| w * h)?
    } else if b.starts_with(&[0xFF, 0xD8]) {
        jpeg_size(b)?
    } else {
        return None;
    };
    (size.0 > 0 && size.1 > 0).then_some(size)
}

/// Walks the JPEG markers to the first frame header (SOF0-SOF15 without DHT, JPG and DAC).
fn jpeg_size(b: &[u8]) -> Option<(u32, u32)> {
    let mut at = 2usize;
    loop {
        while b.get(at) == Some(&0xFF) && b.get(at + 1) == Some(&0xFF) {
            at += 1; // fill bytes
        }
        if b.get(at) != Some(&0xFF) {
            return None;
        }
        let marker = *b.get(at + 1)?;
        if matches!(marker, 0x01 | 0xD0..=0xD7) {
            at += 2;
            continue;
        }
        if marker == 0xD9 || marker == 0xDA {
            return None; // end, or image data before any frame header
        }
        let length = u16::from_be_bytes([*b.get(at + 2)?, *b.get(at + 3)?]) as usize;
        if matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC) {
            let height = u16::from_be_bytes([*b.get(at + 5)?, *b.get(at + 6)?]) as u32;
            let width = u16::from_be_bytes([*b.get(at + 7)?, *b.get(at + 8)?]) as u32;
            return Some((width, height));
        }
        if length < 2 {
            return None;
        }
        at = at.checked_add(2 + length)?;
    }
}

fn plain(e: io::Error) -> String {
    const SHARING_VIOLATION: i32 = 32;
    const LOCK_VIOLATION: i32 = 33;
    match (e.kind(), e.raw_os_error()) {
        (io::ErrorKind::NotFound, _) => "This item is no longer there.",
        (io::ErrorKind::PermissionDenied, _) => "You do not have permission to open this item.",
        (_, Some(SHARING_VIOLATION | LOCK_VIOLATION)) => "Another app is using this file.",
        _ => "This item could not be opened.",
    }
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use windows::Win32::Globalization::GetACP;

    #[test]
    fn the_program_a_file_opens_with() {
        for own in ["a.exe", "b.LNK", "no ending", "c.no-such-type-at-all"] { assert_eq!(program_of(Path::new(own), false), None, "{own}"); }
        assert_eq!(program_of(Path::new("Photos.txt"), true), None, "a folder");
        let text = program_of(Path::new("a.txt"), false);
        println!("txt: {text:?}, png: {:?}, pdf: {:?}", program_of(Path::new("a.png"), false), program_of(Path::new("a.pdf"), false));
        assert!(text.is_none_or(|n| !n.is_empty() && !n.contains('\0')));
    }

    #[test]
    fn cut_characters_are_dropped() {
        assert_eq!(decode("a\u{20AC}".as_bytes(), true), "a\u{20AC}");
        assert_eq!(decode(&"a\u{20AC}".as_bytes()[..3], true), "a");
        assert_eq!(decode(&"a\u{1F600}".as_bytes()[..4], true), "a");
        assert_eq!(decode(&"a\u{E9}".as_bytes()[..2], true), "a");
        assert_eq!(decode(b"\xFF\xFEa\0\x3D\xD8", true), "a");
        assert_eq!(decode(b"\xEF\xBB\xBFhi", false), "hi");
        assert_eq!(decode(b"", false), "");
    }

    #[test]
    fn code_page_only_for_mostly_invalid_utf8() {
        // "café 1/2" in Windows-1252: not UTF-8.
        let text = decode(b"caf\xE9 \xBD", false);
        assert!(!text.contains('\u{FFFD}') && text.starts_with("caf"), "{text:?}");
        if unsafe { GetACP() } == 1252 {
            assert_eq!(text, "caf\u{E9} \u{BD}");
            // Cut inside a UTF-8 character but invalid earlier: still the code page.
            assert_eq!(decode(b"caf\xE9 \xE2\x82", true), "caf\u{E9} \u{E2}\u{201A}");
        }
        // Mostly good UTF-8 with one broken byte: UTF-8 with a replacement character.
        let mostly = "\u{E9}t\u{E9} \u{E0} na\u{EF}ve \u{2014} ".repeat(3).into_bytes().into_iter().chain([0xFF, b'!']).collect::<Vec<u8>>();
        let text = decode(&mostly, false);
        assert!(text.starts_with("\u{E9}t\u{E9}") && text.ends_with("\u{FFFD}!"), "{text:?}");
    }

    #[test]
    fn utf16_without_byte_order_mark() {
        for words in ["Hello, W\u{F6}rld \u{20AC}", "\u{41F}\u{440}\u{438}\u{432}\u{435}\u{442}, \u{43C}\u{438}\u{440}!", "\u{393}\u{3B5}\u{3B9}\u{3AC} \u{3C3}\u{3BF}\u{3C5}"] {
            let le: Vec<u8> = words.encode_utf16().flat_map(u16::to_le_bytes).collect();
            let be: Vec<u8> = words.encode_utf16().flat_map(u16::to_be_bytes).collect();
            assert_eq!(decode(&le, false), words);
            assert_eq!(decode(&be, false), words);
            assert!(looks_like_text(&le, false) && looks_like_text(&be, false));
        }
        assert!(!looks_like_text(b"MZ\x90\0\x03\0\0\0\x04\0\0\0\xFF\xFF\0\0\xB8\0\0\0\0\0\0\0@\0\0\0\0\0\0\0", true));
        assert!(utf16_without_bom(&[1, 0, 2, 0]).is_none() && !looks_like_text(&[1, 0, 2, 0], false));
        assert!(utf16_without_bom(b"ab").is_none() && utf16_without_bom(b"plain text").is_none());
        assert!(utf16_without_bom(b"abc\0def").is_none() && utf16_without_bom(b"a\0b\0").is_some());
    }

    #[test]
    fn compressed_data_is_not_text() {
        // Even noise without a known start: every byte value equally often, NULs rare.
        let mut x = 7u32;
        let noise: Vec<u8> = (0..SNIFF_LIMIT)
            .map(|_| {
                x = x.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (x >> 24) as u8
            })
            .collect();
        assert!(!looks_like_text(&noise, true) && !looks_like_text(&noise, false));
        assert!(!looks_like_text(b"\x89PNG\r\n\x1a\nIHDR", true) && !looks_like_text(b"%PDF-1.7\n1 0 obj", false));
        assert!(looks_like_text(b"\x1b[31mERROR\x1b[0m disk full\r\n", true) && looks_like_text(b"", true));
    }

    #[test]
    fn a_few_nuls_in_a_text_file() {
        let mut some = b"words ".repeat(100);
        some[10] = 0;
        assert!(looks_like_text(&some, true) && !looks_like_text(&some, false));
        let padded: Vec<u8> = b"words".iter().copied().chain([0; 500]).collect();
        assert!(looks_like_text(&padded, true));
        let many: Vec<u8> = b"ab\0".repeat(100);
        assert!(!looks_like_text(&many, true));
        assert_eq!(decode(b"a\0b\0\0", false), "ab");
    }

    #[test]
    fn sizes_from_headers() {
        let mut formats = vec![];
        for format in [image::ImageFormat::Png, image::ImageFormat::Gif, image::ImageFormat::Bmp, image::ImageFormat::WebP, image::ImageFormat::Jpeg, image::ImageFormat::Ico] {
            let mut bytes = Vec::new();
            let picture = image::DynamicImage::ImageRgba8(image::RgbaImage::new(37, 21));
            let picture = if format == image::ImageFormat::Jpeg { image::DynamicImage::ImageRgb8(picture.to_rgb8()) } else { picture };
            picture.write_to(&mut Cursor::new(&mut bytes), format).unwrap();
            formats.push((format, header_size(&bytes)));
        }
        assert!(formats.iter().all(|(_, size)| *size == Some((37, 21))), "{formats:?}");
        // Lossy WebP ("VP8 ") and extended WebP ("VP8X"), written by hand.
        let vp8 = [b"RIFF\0\0\0\0WEBPVP8 \0\0\0\0\0\0\0\x9d\x01\x2a".as_slice(), &[37, 0, 21, 0]].concat();
        assert_eq!(header_size(&vp8), Some((37, 21)));
        let vp8x = [b"RIFF\0\0\0\0WEBPVP8X\0\0\0\0\0\0\0\0".as_slice(), &[36, 0, 0, 20, 0, 0]].concat();
        assert_eq!(header_size(&vp8x), Some((37, 21)));
        assert_eq!(header_size(b"<svg/>"), None);
        assert_eq!(header_size(b"\x89PNG\r\n\x1a\n"), None);
        assert_eq!(header_size(&[0xFF, 0xD8, 0xFF, 0xE0, 0, 1]), None);
    }

    #[test]
    fn cloud_attributes() {
        assert!(online_only(FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS.0 | 0x20));
        assert!(online_only(FILE_ATTRIBUTE_OFFLINE.0));
        assert!(!online_only(0x20));
        // Kept on this PC by OneDrive (pinned, still a reparse point): readable.
        assert!(!online_only(0x0008_0000 | 0x400 | 0x20));
    }

    #[test]
    fn a_failing_folder_listing_ends() {
        let gone = || Err::<u32, _>(io::Error::from_raw_os_error(21)); // ERROR_NOT_READY
        let entries = [Ok(1), gone(), Ok(2)].into_iter().chain(std::iter::repeat_with(gone));
        assert_eq!(readable_entries(entries).collect::<Vec<_>>(), [1, 2]);
    }

    #[test]
    fn children_count_stops_above_the_limit() {
        assert_eq!(count_up_to_limit(0..CHILDREN_LIMIT), Some(10_000));
        assert_eq!(count_up_to_limit(0..CHILDREN_LIMIT * 3), Some(10_001));
        assert_eq!(count_up_to_limit(std::iter::repeat(())), Some(10_001));
    }

    #[test]
    fn errors_are_sentences() {
        for code in [2, 3, 5, 32, 33, 1117] {
            let text = plain(io::Error::from_raw_os_error(code));
            assert!(text.ends_with('.') && text.len() < 60 && !text.contains("os error"), "{text}");
        }
    }
}
