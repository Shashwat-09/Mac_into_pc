//! Name and picture of the user who is signed in, for the settings and the clock screen.
use crate::{commands::run, state::lock, windows_ui};
use serde::Serialize;
use std::{fs, io::Cursor, path::Path, sync::Mutex};
use tauri::WebviewWindow;
use vt_win::Rect;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Security::Authentication::Identity::{GetUserNameExW, NameDisplay};
use windows::Win32::Security::{GetSidIdentifierAuthority, GetSidSubAuthority, GetSidSubAuthorityCount, GetTokenInformation, TokenUser, PSID, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::WindowsProgramming::GetUserNameW;

/// Px, two for each css px of the row in the settings.
const SIDE: u32 = 96;
const LARGEST_FILE: u64 = 20 << 20;

#[derive(Serialize)]
pub struct Account {
    /// "" when Windows does not say.
    pub name: String,
    /// A data url of at most 96 px. None: the page draws a letter.
    pub picture: Option<String>,
    /// Of Mac_into_pc itself, for the page About.
    pub version: &'static str,
}

#[tauri::command]
pub async fn account() -> Result<Account, String> {
    run(|| {
        let sid = sid();
        Ok(Account { name: name(sid.as_deref()), picture: sid.as_deref().and_then(picture), version: env!("CARGO_PKG_VERSION") })
    })
    .await
}

/// The green button of the settings, as on the Mac: as high as its screen has room, and back again. The width stays.
#[tauri::command]
pub async fn settings_zoom(window: WebviewWindow) -> Result<(), String> {
    if window.label() != "settings" { return Err("Only the settings window does that.".into()); }
    run(move || {
        static BEFORE: Mutex<Option<Rect>> = Mutex::new(None);
        let stuck = "The window did not answer.";
        if window.is_fullscreen().unwrap_or(false) { return window.set_fullscreen(false).map_err(|_| stuck.into()); } // from the panel at this button
        let now = windows_ui::hwnd(&window).and_then(windows_ui::client).ok_or(stuck)?;
        let screen = window.current_monitor().ok().flatten().ok_or(stuck)?;
        let area = screen.work_area();
        let room = Rect { x: area.position.x, y: area.position.y, w: area.size.width as i32, h: area.size.height as i32 };
        let mut before = lock(&BEFORE);
        let to = zoomed(now, room, *before, (USUAL * screen.scale_factor()) as i32);
        *before = Some(now);
        windows_ui::place(&window, to);
        Ok(())
    })
    .await
}

/// Css px: how high the settings open.
const USUAL: f64 = 690.0;

/// From `now` to the whole height of `room`, or back to the height of `before`. A window moved sideways meanwhile stays there.
fn zoomed(now: Rect, room: Rect, before: Option<Rect>, usual: i32) -> Rect {
    let full = |r: Rect| (r.y - room.y).abs() <= 2 && (r.h - room.h).abs() <= 2;
    if !full(now) { return Rect { y: room.y, h: room.h, ..now }; }
    let (y, h) = before.filter(|b| !full(*b)).map_or((room.y + (room.h - usual) / 2, usual), |b| (b.y, b.h));
    let h = h.min(room.h);
    Rect { y: y.clamp(room.y, room.y + room.h - h), h, ..now }
}

/// The picture alone, for the lock screen.
pub fn face() -> Option<String> { sid().as_deref().and_then(picture) }

fn text(buf: &[u16]) -> Option<String> {
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]).trim().to_string()).filter(|s| !s.is_empty())
}

/// The full name, as on the sign-in screen, else the name of the account.
fn name(sid: Option<&str>) -> String {
    let full = || {
        let (mut b, mut n) = ([0u16; 256], 256);
        unsafe { GetUserNameExW(NameDisplay, Some(PWSTR(b.as_mut_ptr())), &mut n) }.then(|| text(&b)).flatten()
    };
    // Windows does not know the full name of every local or Microsoft account that way; its sign-in screen does.
    let shown = || {
        let key = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Authentication\\LogonUI");
        (read(key, w!("LastLoggedOnUserSID")).as_deref() == Some(sid?)).then(|| read(key, w!("LastLoggedOnDisplayName"))).flatten()
    };
    let short = || {
        let (mut b, mut n) = ([0u16; 257], 257);
        unsafe { GetUserNameW(Some(PWSTR(b.as_mut_ptr())), &mut n) }.ok().and_then(|()| text(&b))
    };
    full().or_else(shown).or_else(short).unwrap_or_default()
}

fn read(key: PCWSTR, value: PCWSTR) -> Option<String> {
    let mut b = [0u16; 520];
    let mut n = size_of_val(&b) as u32;
    unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.is_ok().then(|| text(&b)).flatten()
}

/// S-1-5-21-…: under this number Windows keeps the pictures of an account.
fn sid() -> Option<String> {
    let mut token = HANDLE::default();
    let mut b = [0u64; 32]; // TOKEN_USER and the number after it; u64 for its alignment
    let mut n = 0;
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let got = GetTokenInformation(token, TokenUser, Some(b.as_mut_ptr().cast()), size_of_val(&b) as u32, &mut n);
        let _ = CloseHandle(token);
        got.ok()?;
        spelled((*b.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}
/// `sid` must be a valid one.
unsafe fn spelled(sid: PSID) -> Option<String> {
    let (who, count) = (GetSidIdentifierAuthority(sid), GetSidSubAuthorityCount(sid));
    if who.is_null() || count.is_null() { return None; }
    let mut out = format!("S-1-{}", (*who).Value.iter().fold(0u64, |a, b| a << 8 | u64::from(*b)));
    for i in 0..u32::from(*count) { out += &format!("-{}", *GetSidSubAuthority(sid, i)); }
    Some(out)
}

/// The picture nearest to our size. An account without one of its own has no entry.
fn picture(sid: &str) -> Option<String> {
    let key = HSTRING::from(format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\AccountPicture\\Users\\{sid}"));
    [96, 192, 200, 208, 240, 424, 448, 1080, 64, 48].into_iter().find_map(|n| small(Path::new(&read(PCWSTR(key.as_ptr()), PCWSTR(HSTRING::from(format!("Image{n}")).as_ptr()))?)))
}

/// The middle square of a picture as a png of at most 96 px, in a data url.
fn small(file: &Path) -> Option<String> {
    if fs::metadata(file).ok()?.len() > LARGEST_FILE { return None; }
    let all = image::ImageReader::open(file).ok()?.with_guessed_format().ok()?.decode().ok()?;
    let side = all.width().min(all.height());
    let mut face = all.crop_imm((all.width() - side) / 2, (all.height() - side) / 2, side, side);
    if side > SIDE { face = face.resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3); }
    let mut png = Cursor::new(Vec::new());
    face.to_rgba8().write_to(&mut png, image::ImageFormat::Png).ok()?;
    Some(format!("data:image/png;base64,{}", base64(png.get_ref())))
}

pub(crate) fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let n = three.iter().fold(0u32, |a, b| a << 8 | u32::from(*b)) << (8 * (3 - three.len()));
        for i in 0..4 { out.push(if i <= three.len() { LETTERS[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' }); }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn green_button() {
        let room = Rect { x: 0, y: 51, w: 1920, h: 980 };
        let start = Rect { x: 400, y: 120, w: 1110, h: 800 };
        let high = zoomed(start, room, None, 800);
        assert_eq!(high, Rect { x: 400, y: 51, w: 1110, h: 980 });
        assert_eq!(zoomed(high, room, Some(start), 800), start);
        assert_eq!(zoomed(Rect { x: 90, ..high }, room, Some(start), 800), Rect { x: 90, ..start });
        // Nothing is remembered, or only that it was high: the usual height in the middle.
        for before in [None, Some(high)] { assert_eq!(zoomed(high, room, before, 800), Rect { y: 141, h: 800, ..high }); }
        // Back on a screen that is lower than the window was.
        let small = Rect { x: 0, y: 0, w: 1280, h: 600 };
        let low = Rect { x: 10, y: 0, w: 1110, h: 600 };
        assert_eq!(zoomed(low, small, Some(start), 800), low);
        assert_eq!(zoomed(low, small, Some(Rect { y: 500, h: 300, ..start }), 800), Rect { y: 300, h: 300, ..low });
    }

    /// Of this PC, read only. Says how long and how large, never what.
    #[test]
    fn this_user() {
        let sid = sid().expect("no number of the account");
        assert!(sid.starts_with("S-1-5-") && sid.split('-').skip(1).all(|n| n.parse::<u64>().is_ok()));
        let name = name(Some(&sid));
        assert!(!name.is_empty() && !name.contains(['\0', '\n', '\\']), "the name is not one");
        match picture(&sid) {
            Some(url) => {
                assert!(url.starts_with("data:image/png;base64,iVBOR") && url.len() < 80_000, "{} letters", url.len());
                println!("name: {} letters, picture: {} letters", name.chars().count(), url.len());
            }
            None => println!("name: {} letters, no picture", name.chars().count()),
        }
    }

    #[test]
    fn letters() {
        for (bytes, text) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg=="), ("Hello!", "SGVsbG8h")] { assert_eq!(base64(bytes.as_bytes()), text); }
        assert_eq!(base64(&[0xFF, 0xEF]), "/+8=");
    }

    #[test]
    fn pictures_become_small_squares() {
        let dir = std::env::temp_dir().join(format!("mac_into_pc-account-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let of = |w: u32, h: u32, name: &str| {
            let file = dir.join(name);
            image::RgbImage::from_fn(w, h, |x, _| if x < w / 2 { image::Rgb([250, 10, 10]) } else { image::Rgb([10, 10, 250]) }).save(&file).unwrap();
            small(&file)
        };
        // Width and height stand in the first bytes of a png: 24 bytes are 32 letters.
        let size = |url: Option<String>| { let u = url.unwrap(); u["data:image/png;base64,".len()..][..32].to_string() };
        let head = |n: u32| base64(&[&b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR"[..], &n.to_be_bytes(), &n.to_be_bytes()].concat());
        assert_eq!(size(of(300, 200, "wide.jpg")), head(96));
        assert_eq!(size(of(40, 64, "tall.png")), head(40));
        fs::write(dir.join("no.jpg"), b"not a picture").unwrap();
        assert!(small(&dir.join("no.jpg")).is_none() && small(&dir.join("gone.jpg")).is_none());
        let _ = fs::remove_dir_all(&dir);
    }
}
