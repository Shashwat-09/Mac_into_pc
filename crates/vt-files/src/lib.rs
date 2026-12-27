//! Explorer selection, file previews, folder stacks, icons and thumbnails.
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

mod com;
pub mod details;
pub mod explorer;
pub mod folder;
pub mod ops;
pub mod places;
pub mod picture;
pub mod preview;
mod zip;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FileKind { Image, Video, Audio, Pdf, Text, Folder, Other }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Item { pub path: String, pub name: String, pub kind: FileKind, pub is_dir: bool, pub size: u64, /** unix seconds */ pub modified: u64 }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Preview {
    #[serde(flatten)] pub item: Item,
    /// Text files: up to the first 200 KB, read as UTF-8, UTF-16 (with or without BOM) or the code page of the PC; NULs left out.
    pub text: Option<String>,
    /// Folders: number of direct children, counted up to 10,000. 10001 means "more than 10,000".
    pub children: Option<u32>,
    /// Images: pixel size, read from the header only.
    pub width: Option<u32>, pub height: Option<u32>,
    /// The program a double click opens it with, by its own name.
    pub opens_with: Option<String>,
}

/// Selected item of the Explorer window in front, or of the desktop when that is in front. First one when several are selected.
pub fn explorer_selection() -> Option<PathBuf> { explorer::selection() }
/// What this Explorer window shows. None for other windows and while it cannot be read. May wait as long as Explorer or a dead share does.
pub fn explorer_view(hwnd: i64) -> Option<explorer::View> { explorer::look(windows::Win32::Foundation::HWND(hwnd as isize as *mut core::ffi::c_void)) }
pub fn kind_of(p: &Path) -> FileKind { preview::kind_of(p) }
pub fn preview(p: &Path) -> Result<Preview, String> { preview::load(p) }
/// Newest first, hidden/system/.tmp/.crdownload files skipped.
pub fn list_folder(dir: &Path, limit: usize) -> Result<Vec<Item>, String> { preview::list_folder(dir, limit) }
/// PNG of the icon (`thumbnail` false) or the content thumbnail when Windows has one (true), at most `size` px, transparent background.
/// `target` may be a file, folder, .lnk, exe or "shell:AppsFolder\\<id>".
pub fn picture_png(target: &str, size: u32, thumbnail: bool) -> Option<Vec<u8>> { picture::png(target, size, thumbnail) }
