//! Windows shell plumbing: windows, taskbar, reserved screen space, keyboard hook.
//! All coordinates are PHYSICAL pixels. HWNDs cross the API as i64.
use serde::{Deserialize, Serialize};

pub mod appbar;
pub mod caps;
pub mod cursor;
pub mod desk;
pub mod deskicons;
pub mod dialogs;
pub mod folders;
pub mod frames;
pub mod genie;
pub mod glassy;
pub mod hook;
pub mod lens;
pub mod lights;
pub mod opened;
mod pump;
pub mod shot;
pub mod small_places;
pub mod switchkeys;
pub mod thumbs;
mod sys;
pub mod taskbar;
pub mod tray;
pub mod upright;
pub mod watch;
pub mod windows_list;

pub use windows_list::*;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct WindowInfo {
    pub hwnd: i64,
    pub title: String,
    /// Full path of the owning exe ("" when it cannot be read).
    pub exe: String,
    /// AppUserModelID when the window has one, else "".
    pub aumid: String,
    /// Friendly name: for packaged apps the name in the Windows app list, else FileDescription of the exe,
    /// else file stem.
    pub app_name: String,
    /// What to pass to launch() to open the app again: "shell:AppsFolder\\<aumid>" for packaged apps, else exe path.
    pub target: String,
    pub minimized: bool,
    pub maximized: bool,
    pub focused: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
pub struct Rect { pub x: i32, pub y: i32, pub w: i32, pub h: i32 }
