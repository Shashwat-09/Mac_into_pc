//! File and folder names under the chosen roots. Names only: no file is ever opened,
//! so OneDrive files that live in the cloud stay there.
use crate::rank::{Best, Needle};
use crate::{Hit, Kind};
use std::collections::HashSet;
use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use walkdir::{DirEntry, WalkDir};
use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM};

const MAX_ENTRIES: usize = 300_000;
const SKIP: [&str; 6] = ["node_modules", ".git", "target", "__pycache__", ".venv", "appdata"];
/// Smaller lists are not worth a thread.
const PER_THREAD: usize = 25_000;
const HEADER: &str = "mac_into_pc-files 1";
const FOOTER: &str = "end";

/// One entry; its names sit in the two big strings of the index.
struct Entry {
    dir: u32,
    name_end: u32,
    lower_end: u32,
    /// Unix seconds.
    modified: u32,
    /// Bytes. Only shown, so seven digits are enough: half of a u64 for each of 300,000 files.
    size: f32,
    is_dir: bool,
}

/// All names in two long strings instead of 300,000 small ones: quick to load, quick to scan.
#[derive(Default)]
pub struct FileIndex {
    dirs: Vec<String>,
    names: String,
    lower: String,
    entries: Vec<Entry>,
}

impl FileIndex {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub(crate) fn add_dir(&mut self, path: &str) -> u32 {
        self.dirs.push(path.to_string());
        self.dirs.len() as u32 - 1
    }

    pub(crate) fn add(&mut self, dir: u32, name: &str, modified: u32, size: f32, is_dir: bool) {
        self.names.push_str(name);
        if name.is_ascii() {
            let from = self.lower.len();
            self.lower.push_str(name);
            self.lower[from..].make_ascii_lowercase();
        } else {
            self.lower.push_str(&name.to_lowercase());
        }
        let (name_end, lower_end) = (self.names.len() as u32, self.lower.len() as u32);
        self.entries.push(Entry { dir, name_end, lower_end, modified, size, is_dir });
    }

    fn name(&self, i: usize) -> &str {
        let start = if i == 0 { 0 } else { self.entries[i - 1].name_end };
        &self.names[start as usize..self.entries[i].name_end as usize]
    }

    /// Large lists are split over a few threads.
    pub(crate) fn search(&self, needle: &Needle, max: usize) -> Vec<Hit> {
        let now = unix_now();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(4);
        let chunk = self.entries.len().div_ceil(threads).max(PER_THREAD);
        let ranges: Vec<(usize, usize)> = (0..self.entries.len()).step_by(chunk.max(1)).map(|lo| (lo, (lo + chunk).min(self.entries.len()))).collect();
        let parts: Vec<Vec<(f32, usize)>> = std::thread::scope(|s| {
            let running: Vec<_> = ranges
                .iter()
                .skip(1)
                .map(|&(lo, hi)| std::thread::Builder::new().spawn_scoped(s, move || self.scan(lo, hi, needle, max, now)))
                .collect();
            let mut parts = vec![ranges.first().map_or_else(Vec::new, |&(lo, hi)| self.scan(lo, hi, needle, max, now))];
            for (thread, &(lo, hi)) in running.into_iter().zip(ranges.iter().skip(1)) {
                // A thread that could not start or failed: do its part here.
                parts.push(thread.ok().and_then(|t| t.join().ok()).unwrap_or_else(|| self.scan(lo, hi, needle, max, now)));
            }
            parts
        });
        let mut best = Best::new(max);
        for (score, i) in parts.into_iter().flatten() {
            best.add(score, i);
        }
        best.items.into_iter().map(|(score, i)| self.hit(i, score)).collect()
    }

    fn scan(&self, lo: usize, hi: usize, needle: &Needle, max: usize, now: u32) -> Vec<(f32, usize)> {
        let mut best = Best::new(max);
        let mut start = if lo == 0 { 0 } else { self.entries[lo - 1].lower_end as usize };
        for (i, entry) in self.entries[lo..hi].iter().enumerate() {
            let end = entry.lower_end as usize;
            let name = &self.lower[start..end];
            start = end;
            let quality = needle.quality(name);
            if quality > 0.0 {
                // Newer is slightly better: 10 points today, 5 after three months, fading out.
                let days = now.saturating_sub(entry.modified) as f32 / 86_400.0;
                best.add(quality + 10.0 / (1.0 + days / 90.0) + 5.0 * needle.closeness(name), lo + i);
            }
        }
        best.items
    }

    fn path(&self, i: usize) -> String {
        let (dir, name) = (&self.dirs[self.entries[i].dir as usize], self.name(i));
        if dir.ends_with('\\') { format!("{dir}{name}") } else { format!("{dir}\\{name}") }
    }

    /// Add all of `other`.
    fn append(&mut self, other: FileIndex) {
        let offset = self.dirs.len() as u32;
        for (i, e) in other.entries.iter().enumerate() {
            self.add(e.dir + offset, other.name(i), e.modified, e.size, e.is_dir);
        }
        self.dirs.extend(other.dirs);
    }

    /// The entries at or below `root`, but not at or below any of `nested`.
    fn under(&self, root: &str, nested: &[&String]) -> FileIndex {
        let mut out = FileIndex::default();
        let mut dirs = std::collections::HashMap::new();
        for (i, e) in self.entries.iter().enumerate() {
            let path = key(Path::new(&self.path(i)));
            if at_or_below(&path, root) && !nested.iter().any(|n| at_or_below(&path, n)) {
                let dir = *dirs.entry(e.dir).or_insert_with(|| out.add_dir(&self.dirs[e.dir as usize]));
                out.add(dir, self.name(i), e.modified, e.size, e.is_dir);
            }
        }
        out
    }

    /// The same list with every path once (compared without case).
    fn without_duplicates(self) -> FileIndex {
        let mut seen = HashSet::with_capacity(self.entries.len());
        let keep: Vec<bool> = (0..self.entries.len()).map(|i| seen.insert(key(Path::new(&self.path(i))))).collect();
        if keep.iter().all(|k| *k) {
            return self;
        }
        let mut out = FileIndex { dirs: self.dirs.clone(), ..FileIndex::default() };
        for (i, e) in self.entries.iter().enumerate().filter(|(i, _)| keep[*i]) {
            out.add(e.dir, self.name(i), e.modified, e.size, e.is_dir);
        }
        out
    }

    fn hit(&self, i: usize, score: f32) -> Hit {
        let entry = &self.entries[i];
        Hit {
            kind: if entry.is_dir { Kind::Folder } else { Kind::File },
            title: self.name(i).to_string(),
            subtitle: self.dirs[entry.dir as usize].clone(),
            target: self.path(i),
            score,
            modified: Some(entry.modified).filter(|t| *t > 0),
            size: Some(entry.size as u64).filter(|s| *s > 0),
        }
    }
}

fn unix_now() -> u32 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as u32)
}

/// Read the names under `roots`. A root inside another root is walked once.
/// A root that is missing or has nothing in it (unplugged drive, cloud folder not started) keeps its entries from `old`.
pub fn walk(roots: &[PathBuf], old: &FileIndex) -> FileIndex {
    let mut unique = HashSet::new();
    let roots: Vec<&PathBuf> = roots.iter().filter(|r| unique.insert(key(r))).collect();
    let mut index = FileIndex::default();
    for root in roots {
        let here = key(root);
        // Another root inside this one is walked on its own.
        let nested: Vec<&String> = unique.iter().filter(|k| **k != here && at_or_below(k, &here)).collect();
        let mut part = FileIndex::default();
        // Missing, or a folder with nothing at all in it: an unplugged drive or a cloud folder not started yet.
        let away = std::fs::read_dir(root).map_or(true, |mut list| list.next().is_none());
        if !away {
            walk_root(root, &unique, MAX_ENTRIES - index.len(), &mut part);
        }
        if away {
            let kept = old.under(&here, &nested);
            if !kept.is_empty() {
                part = kept;
            } else if root.is_dir() {
                // Really empty: the folder itself can still be found.
                walk_root(root, &unique, MAX_ENTRIES - index.len(), &mut part);
            }
        }
        if index.len() + part.len() <= MAX_ENTRIES {
            index.append(part);
        }
    }
    index.without_duplicates()
}

fn at_or_below(path: &str, root: &str) -> bool {
    path.strip_prefix(root).is_some_and(|rest| rest.is_empty() || rest.starts_with('\\'))
}

fn walk_root(root: &Path, roots: &HashSet<String>, max: usize, index: &mut FileIndex) {
    // Ids in `index.dirs` of the folders on the way down to the current entry.
    let mut trail: Vec<u32> = Vec::new();
    let walker = WalkDir::new(root).follow_links(false).into_iter().filter_entry(|e| wanted(e, roots));
    for entry in walker.flatten() {
        if index.len() >= max {
            return;
        }
        let depth = entry.depth();
        // Only the root itself can fail here, `wanted` has checked the rest.
        let Ok(meta) = entry.metadata() else { return };
        let is_dir = meta.file_attributes() & FILE_ATTRIBUTE_DIRECTORY.0 != 0;
        // A path that is not valid Unicode, or has control characters, could not be opened or cached.
        let path = entry.path().to_str().filter(|p| !p.contains(char::is_control));
        trail.truncate(depth);
        let parent = match (depth, path) {
            (_, None) => None,
            (0, _) => root.parent().and_then(Path::to_str).map(|p| index.add_dir(p)),
            _ => trail.get(depth - 1).copied(),
        };
        if let (Some(parent), Some(name)) = (parent, entry.file_name().to_str()) {
            let modified = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            let size = if is_dir { 0.0 } else { meta.len() as f32 };
            index.add(parent, name, modified.map_or(0, |d| d.as_secs() as u32), size, is_dir);
        }
        if is_dir {
            // Keep the trail aligned with the depth even for a folder we could not name.
            let id = index.add_dir(path.unwrap_or_default());
            trail.push(id);
        }
    }
}

/// A path to compare: lowercase, backslashes, no trailing backslash.
fn key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").trim_end_matches('\\').to_lowercase()
}

/// Skips hidden and system entries, build and tool folders, and folders that are a root of their own.
fn wanted(entry: &DirEntry, roots: &HashSet<String>) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    // On Windows this comes with the folder listing; the file itself is not touched.
    let Ok(meta) = entry.metadata() else { return false };
    let attributes = meta.file_attributes();
    if attributes & (FILE_ATTRIBUTE_HIDDEN.0 | FILE_ATTRIBUTE_SYSTEM.0) != 0 {
        return false;
    }
    if attributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0 {
        return true;
    }
    let name = entry.file_name().to_string_lossy().to_lowercase();
    !SKIP.contains(&name.as_str()) && !roots.contains(&key(entry.path()))
}

fn cache(data_dir: &Path) -> PathBuf {
    data_dir.join("files.txt")
}

/// Line format: header with both counts, the folders, "<folder> <d|f> <modified> <size>\t<name>" per entry (hex numbers), "end".
/// A list from before the sizes has none; it is still good until the next refresh.
pub fn save(data_dir: &Path, index: &FileIndex) {
    use std::fmt::Write;
    let mut out = String::with_capacity(index.names.len() + index.entries.len() * 20 + index.dirs.len() * 80);
    let _ = writeln!(out, "{HEADER}\t{}\t{}", index.dirs.len(), index.entries.len());
    for dir in &index.dirs {
        let _ = writeln!(out, "{dir}");
    }
    for (i, e) in index.entries.iter().enumerate() {
        let _ = writeln!(out, "{:x} {} {:x} {:x}\t{}", e.dir, if e.is_dir { 'd' } else { 'f' }, e.modified, e.size as u64, index.name(i));
    }
    out.push_str(FOOTER);
    crate::write_cache(&cache(data_dir), out.as_bytes());
}

/// None when the cache is missing or damaged in any way; the next refresh writes a new one.
pub fn load(data_dir: &Path) -> Option<FileIndex> {
    let text = String::from_utf8(std::fs::read(cache(data_dir)).ok()?).ok()?;
    let mut lines = text.split('\n');
    let mut header = lines.next()?.split('\t');
    if header.next()? != HEADER {
        return None;
    }
    let dirs: usize = header.next()?.parse().ok()?;
    let entries: usize = header.next()?.parse().ok()?;
    let mut index = FileIndex::default();
    for _ in 0..dirs {
        index.add_dir(lines.next()?);
    }
    for _ in 0..entries {
        let (info, name) = lines.next()?.split_once('\t')?;
        let mut info = info.split(' ');
        let dir = u32::from_str_radix(info.next()?, 16).ok().filter(|d| (*d as usize) < dirs)?;
        let is_dir = info.next()? == "d";
        let modified = u32::from_str_radix(info.next()?, 16).ok()?;
        let size = info.next().map_or(Some(0), |s| u64::from_str_radix(s, 16).ok())?;
        index.add(dir, name, modified, size as f32, is_dir);
    }
    (lines.next()? == FOOTER).then(|| index.without_duplicates())
}
