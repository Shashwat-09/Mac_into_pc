//! Icon files of shortcuts, .url files and custom folders that are only in the cloud are never opened, for icons
//! and for thumbnails.
//! Proof by oplock: a batch oplock breaks on every open of the file except attribute-only ones.
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use vt_files::picture_png;
use windows::core::{Interface, HSTRING};
use windows::Win32::Foundation::{CloseHandle, ERROR_IO_PENDING, HANDLE, WAIT_OBJECT_0};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, SetFileAttributesW, FILE_FLAGS_AND_ATTRIBUTES, FILE_FLAG_OVERLAPPED, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    OPEN_EXISTING,
};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects, INFINITE};
use windows::Win32::System::IO::{DeviceIoControl, OVERLAPPED};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

const FSCTL_REQUEST_BATCH_OPLOCK: u32 = 0x0009_0008;

struct Watch {
    seen: Arc<AtomicBool>,
    stop: HANDLE,
    thread: Option<std::thread::JoinHandle<()>>,
}

fn watch(p: &Path) -> Watch {
    unsafe {
        let share = FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE;
        let file = CreateFileW(&HSTRING::from(p), 0x8000_0000, share, None, OPEN_EXISTING, FILE_FLAG_OVERLAPPED, None).unwrap();
        let broken = CreateEventW(None, true, false, None).unwrap();
        let stop = CreateEventW(None, true, false, None).unwrap();
        let overlapped = Box::leak(Box::new(OVERLAPPED { hEvent: broken, ..Default::default() }));
        let asked = DeviceIoControl(file, FSCTL_REQUEST_BATCH_OPLOCK, None, 0, None, 0, None, Some(overlapped));
        assert!(matches!(&asked, Err(e) if e.code() == ERROR_IO_PENDING.to_hresult()), "no oplock: {asked:?}");
        let seen = Arc::new(AtomicBool::new(false));
        let flag = seen.clone();
        let (file, broken, stop_raw) = (file.0 as usize, broken.0 as usize, stop.0 as usize);
        let thread = std::thread::spawn(move || {
            let woke = WaitForMultipleObjects(&[HANDLE(broken as _), HANDLE(stop_raw as _)], false, INFINITE);
            flag.store(woke == WAIT_OBJECT_0, Ordering::SeqCst);
            let _ = CloseHandle(HANDLE(file as _));
        });
        Watch { seen, stop, thread: Some(thread) }
    }
}

impl Watch {
    /// True when something opened the file.
    fn opened(mut self) -> bool {
        std::thread::sleep(Duration::from_millis(50));
        unsafe { SetEvent(self.stop).unwrap() };
        self.thread.take().unwrap().join().unwrap();
        self.seen.load(Ordering::SeqCst)
    }
}

fn mark(p: &Path, attributes: u32) {
    unsafe { SetFileAttributesW(&HSTRING::from(p), FILE_FLAGS_AND_ATTRIBUTES(attributes)) }.unwrap();
}

fn shortcut(link: &Path, target: &Path, icon: Option<&Path>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let made: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        made.SetPath(&HSTRING::from(target)).unwrap();
        if let Some(icon) = icon {
            made.SetIconLocation(&HSTRING::from(icon), 0).unwrap();
        }
        made.cast::<IPersistFile>().unwrap().Save(&HSTRING::from(link), true).unwrap();
    }
}

fn icon_file(p: &Path, colour: [u8; 4]) {
    image::RgbaImage::from_pixel(48, 48, image::Rgba(colour)).save_with_format(p, image::ImageFormat::Ico).unwrap();
}

struct Case {
    label: &'static str,
    watched: PathBuf,
    target: PathBuf,
}

/// Every case once with local files (the watcher must see Windows open them) and once with the icon files online only
/// (nothing may open them, and an icon still comes back).
#[test]
fn online_only_icon_files_stay_closed() {
    let root = std::env::temp_dir().join(format!("vt-files-oplock-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    for cloud in [false, true] {
        let d = root.join(if cloud { "cloud" } else { "local" });
        fs::create_dir_all(&d).unwrap();
        let notepad = PathBuf::from("C:\\Windows\\System32\\notepad.exe");
        // A shortcut with its own icon file.
        let (lnk_icon, lnk) = (d.join("l.ico"), d.join("drawn.lnk"));
        icon_file(&lnk_icon, [255, 0, 255, 255]);
        shortcut(&lnk, &notepad, Some(&lnk_icon));
        // A .url file with IconFile=, and a shortcut to it.
        let (url_icon, url, to_url) = (d.join("u.ico"), d.join("site.url"), d.join("to-site.lnk"));
        icon_file(&url_icon, [0, 255, 255, 255]);
        fs::write(&url, format!("[InternetShortcut]\r\nURL=https://example.invalid/\r\nIconIndex=0\r\nIconFile={}\r\n", url_icon.display())).unwrap();
        shortcut(&to_url, &url, None);
        // A custom folder: read-only, with a UTF-16 desktop.ini naming its icon, and a shortcut to it.
        let (folder, folder_icon, to_folder) = (d.join("custom"), d.join("f.ico"), d.join("to-custom.lnk"));
        fs::create_dir(&folder).unwrap();
        icon_file(&folder_icon, [255, 255, 0, 255]);
        let ini_text = format!("[.ShellClassInfo]\r\nIconResource={},0\r\n", folder_icon.display());
        let ini: Vec<u8> = [0xFF, 0xFE].into_iter().chain(ini_text.encode_utf16().flat_map(u16::to_le_bytes)).collect();
        let ini_path = folder.join("desktop.ini");
        fs::write(&ini_path, ini).unwrap();
        mark(&ini_path, 0x2 | 0x4);
        mark(&folder, 0x10 | 0x1);
        shortcut(&to_folder, &folder, None);
        // A custom folder whose desktop.ini itself is online only.
        let (folder2, folder2_icon) = (d.join("custom2"), d.join("f2.ico"));
        fs::create_dir(&folder2).unwrap();
        icon_file(&folder2_icon, [255, 255, 0, 255]);
        let ini2 = folder2.join("desktop.ini");
        fs::write(&ini2, format!("[.ShellClassInfo]\r\nIconResource={},0\r\n", folder2_icon.display())).unwrap();
        mark(&ini2, 0x2 | 0x4);
        mark(&folder2, 0x10 | 0x1);

        if cloud {
            for file in [&lnk_icon, &url_icon, &folder_icon] {
                mark(file, 0x1000 | 0x20);
            }
            mark(&ini2, 0x1000 | 0x2 | 0x4);
        }
        let cases = [
            Case { label: "shortcut with an icon file", watched: lnk_icon.clone(), target: lnk.clone() },
            Case { label: ".url with IconFile", watched: url_icon.clone(), target: url.clone() },
            Case { label: "shortcut to that .url", watched: url_icon.clone(), target: to_url.clone() },
            Case { label: "custom folder", watched: folder_icon.clone(), target: folder.clone() },
            Case { label: "shortcut to the custom folder", watched: folder_icon.clone(), target: to_folder.clone() },
            Case { label: "custom folder, desktop.ini online only", watched: ini2.clone(), target: folder2.clone() },
        ];
        let mut used = std::collections::HashSet::new();
        for case in cases {
            let first_use = used.insert(case.watched.clone());
            let w = watch(&case.watched);
            let picture = picture_png(&case.target.to_string_lossy(), 64, false);
            let opened = w.opened();
            println!("{:<6} {:<40} opened {opened}, picture {}", if cloud { "cloud" } else { "local" }, case.label, picture.is_some());
            assert!(picture.is_some(), "{}", case.label);
            if cloud {
                assert!(!opened, "{}: an online-only file was opened", case.label);
            } else if first_use {
                // Positive control: the watcher does see Windows read a local icon file the first time (after that
                // Windows has it in its icon cache).
                assert!(opened, "{}: the watcher saw nothing, so it proves nothing", case.label);
            }
            // Windows opens a shortcut's icon file for its thumbnail too.
            let w = watch(&case.watched);
            let _ = picture_png(&case.target.to_string_lossy(), 64, true);
            assert!(!(cloud && w.opened()), "{}: thumbnail opened an online-only file", case.label);
        }
        mark(&folder, 0x10);
        mark(&folder2, 0x10);
        mark(&ini_path, 0x80);
        mark(&ini2, 0x80);
    }
    let _ = fs::remove_dir_all(&root);
}
