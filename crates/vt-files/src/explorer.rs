//! What an Explorer window shows, and the item selected in the one (or on the desktop) in front. Only reads: never opens a window or
//! changes a selection.
use crate::com::with_com;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use windows::core::{w, Interface, BOOL, GUID};
use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IDispatch, IServiceProvider, CLSCTX_ALL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IFolderView2, IPersistFolder2, IShellBrowser, IShellItem, IShellItemArray, IShellWindows, SHCreateItemFromIDList, SID_STopLevelBrowser,
    ShellWindows, CSIDL_DESKTOP, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SVGIO_ALLVIEW, SVGIO_FLAG_VIEWORDER, SVGIO_SELECTION,
    SWC_DESKTOP, SWFO_NEEDDISPATCH, _SVGIO,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, FindWindowExW, GetAncestor, GetClassNameW, GetForegroundWindow, GetGUIThreadInfo, GetWindowLongPtrW, GetWindowThreadProcessId,
    IsWindowVisible, GA_PARENT, GA_ROOT, GUITHREADINFO, GWL_STYLE, WS_VISIBLE,
};

/// What an Explorer window shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct View {
    /// The path, or the name Windows has for a place without one, like `::{20D04FE0-3AEA-1069-A2D8-08002B30309D}` for This PC.
    pub shows: String,
    /// An ordinary folder on a disk or share, and it is there.
    pub is_dir: bool,
    /// The first chosen item that is on a disk, and whether it is a file.
    pub chosen: Option<String>,
    pub chosen_file: bool,
    /// How many are chosen.
    pub picked: usize,
    /// A name is being typed.
    pub editing: bool,
    /// The list has its items, or the folder has none.
    pub filled: bool,
    pub tabs: usize,
}

/// The tab in front of this Explorer window. None for other windows and while it cannot be read. May wait as long as Explorer or
/// a dead share does.
pub fn look(window: HWND) -> Option<View> {
    if class_name(window) != "CabinetWClass" {
        return None;
    }
    let view = with_com(|| read(&window_view(window)?))?;
    Some(View { tabs: tabs(window), editing: editing(window), ..view })
}

/// One tab, and no name is being typed. Asks Windows and not Explorer, so this takes no time and never waits.
pub fn is_at_rest(window: HWND) -> bool {
    tabs(window) < 2 && !editing(window)
}

fn editing(window: HWND) -> bool {
    has_name_box(window) || types(window)
}

/// The box for a new name is open in the list, with the focus or without it.
fn has_name_box(window: HWND) -> bool {
    unsafe extern "system" fn is_name_box(h: HWND, found: LPARAM) -> BOOL {
        // Its own switch: a list in a hidden window counts as well.
        let shown = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32 & WS_VISIBLE.0 != 0;
        let mut above = h;
        while shown && class_name(h) == "Edit" && class_name(above) != "SHELLDLL_DefView" {
            above = unsafe { GetAncestor(above, GA_PARENT) };
            if above.is_invalid() {
                return true.into();
            }
        }
        let yes = above != h;
        if yes {
            unsafe { *(found.0 as *mut bool) = true };
        }
        (!yes).into()
    }
    let mut found = false;
    let _ = unsafe { EnumChildWindows(Some(window), Some(is_name_box), LPARAM((&raw mut found) as isize)) };
    found
}

/// An edit box of this window has the focus.
fn types(window: HWND) -> bool {
    let mut focus = GUITHREADINFO { cbSize: size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    unsafe {
        let known = GetGUIThreadInfo(GetWindowThreadProcessId(window, None), &mut focus).is_ok();
        known && class_name(focus.hwndFocus) == "Edit" && GetAncestor(focus.hwndFocus, GA_ROOT) == window
    }
}

fn tabs(window: HWND) -> usize {
    let (mut n, mut last) = (0, None);
    while let Ok(tab) = unsafe { FindWindowExW(Some(window), last, w!("ShellTabWindowClass"), None) } {
        n += 1;
        last = Some(tab);
    }
    n
}

fn read(view: &IFolderView2) -> Option<View> {
    let (folder, class) = unsafe {
        let folder: IPersistFolder2 = view.GetFolder().ok()?;
        let id = folder.GetCurFolder().ok()?;
        let item = SHCreateItemFromIDList::<IShellItem>(id);
        CoTaskMemFree(Some(id as *const _));
        (item.ok()?, folder.GetClassID().unwrap_or_default())
    };
    let (shows, path) = place(&folder)?;
    let is_dir = class != FONTS && path.as_ref().is_some_and(|p| std::fs::metadata(p).is_ok_and(|m| m.is_dir()));
    let empty = || path.as_ref().is_some_and(|p| std::fs::read_dir(p).is_ok_and(|mut d| d.next().is_none()));
    let chosen = first_selected(view);
    Some(View {
        shows,
        is_dir,
        chosen_file: chosen.as_ref().is_some_and(|p| p.is_file()),
        chosen: chosen.map(|p| p.to_string_lossy().into_owned()),
        picked: unsafe { view.ItemCount(SVGIO_SELECTION) }.map_or(0, |n| n.max(0) as usize),
        editing: false,
        filled: unsafe { view.ItemCount(SVGIO_ALLVIEW) }.is_ok_and(|n| n > 0) || (is_dir && empty()),
        tabs: 0,
    })
}

/// C:\Windows\Fonts is a folder, but Explorer shows something else there.
const FONTS: GUID = GUID::from_u128(0xbd84b380_8ca2_1069_ab1d_08000948f534);

fn place(folder: &IShellItem) -> Option<(String, Option<PathBuf>)> {
    let path = file_path(folder);
    let shows = path.as_ref().map(|p| p.to_string_lossy().into_owned()).or_else(|| Some(name(folder, SIGDN_DESKTOPABSOLUTEPARSING)?.to_string_lossy().into_owned()))?;
    Some((shows, path))
}

pub fn selection() -> Option<PathBuf> {
    selection_in(unsafe { GetForegroundWindow() })
}

/// First selected item of this Explorer or desktop window, None for every other window.
fn selection_in(front: HWND) -> Option<PathBuf> {
    let desktop = match class_name(front).as_str() {
        "CabinetWClass" | "ExploreWClass" => false,
        "Progman" | "WorkerW" => true,
        _ => return None,
    };
    with_com(|| {
        let view = if desktop { desktop_view() } else { window_view(front) };
        first_selected(&view?)
    })
}

fn class_name(hwnd: HWND) -> String {
    if hwnd.is_invalid() {
        return String::new();
    }
    let mut name = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut name) };
    String::from_utf16_lossy(&name[..usize::try_from(len).unwrap_or(0)])
}

/// View of the tab the user sees in this Explorer window.
fn window_view(front: HWND) -> Option<IFolderView2> {
    let tab = active_tab(front);
    // Every tab is an entry of its own, and all tabs of a window share one top-level window.
    let mut in_front = Vec::new();
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        for i in 0..windows.Count().ok()? {
            let Ok(entry) = windows.Item(&VARIANT::from(i)) else { continue };
            let Some(browser) = browser_of(&entry) else { continue };
            let Ok(hwnd) = browser.GetWindow() else { continue };
            if tab == Some(hwnd) {
                return view_of(&browser);
            }
            if GetAncestor(hwnd, GA_ROOT) == front {
                in_front.push(browser);
            }
        }
    }
    // Explorer without tabs: the window itself is the only entry. Several entries and no match: do not guess.
    match in_front.as_slice() {
        [only] => view_of(only),
        _ => None,
    }
}

/// The active tab is the visible tab window at the top of the z-order.
fn active_tab(window: HWND) -> Option<HWND> {
    let mut last = None;
    loop {
        let tab = unsafe { FindWindowExW(Some(window), last, w!("ShellTabWindowClass"), None) }.ok()?;
        if unsafe { IsWindowVisible(tab) }.as_bool() {
            return Some(tab);
        }
        last = Some(tab);
    }
}

fn desktop_view() -> Option<IFolderView2> {
    let mut hwnd = 0;
    let entry = unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let place = VARIANT::from(CSIDL_DESKTOP as i32);
        windows.FindWindowSW(&place, &VARIANT::default(), SWC_DESKTOP, &mut hwnd, SWFO_NEEDDISPATCH).ok()?
    };
    view_of(&browser_of(&entry)?)
}

fn browser_of(entry: &IDispatch) -> Option<IShellBrowser> {
    let services: IServiceProvider = entry.cast().ok()?;
    unsafe { services.QueryService(&SID_STopLevelBrowser) }.ok()
}

fn view_of(browser: &IShellBrowser) -> Option<IFolderView2> {
    unsafe { browser.QueryActiveShellView() }.ok()?.cast().ok()
}

fn first_selected(view: &IFolderView2) -> Option<PathBuf> {
    unsafe {
        let on_screen_order = _SVGIO(SVGIO_SELECTION.0 | SVGIO_FLAG_VIEWORDER.0);
        let items: IShellItemArray = view.Items(on_screen_order).or_else(|_| view.GetSelection(false)).ok()?;
        if items.GetCount().ok()? == 0 {
            return None;
        }
        file_path(&items.GetItemAt(0).ok()?)
    }
}

/// None for things that are not files or folders on a disk (This PC, Control Panel, a phone).
pub(crate) fn file_path(item: &IShellItem) -> Option<PathBuf> {
    name(item, SIGDN_FILESYSPATH).map(PathBuf::from)
}

fn name(item: &IShellItem, kind: SIGDN) -> Option<OsString> {
    unsafe {
        let text = item.GetDisplayName(kind).ok()?;
        if text.is_null() {
            return None;
        }
        let name = OsString::from_wide(text.as_wide());
        CoTaskMemFree(Some(text.0 as *const _));
        (!name.is_empty()).then_some(name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::core::HSTRING;
    use windows::Win32::Foundation::RECT;
    use windows::Win32::UI::Shell::{
        ExplorerBrowser, IExplorerBrowser, IShellView, SHCreateItemFromParsingName, SVSI_EDIT, SVSI_FOCUSED, EBO_NOPERSISTVIEWSTATE, EBO_NOTRAVELLOG, SBSP_ABSOLUTE, SVSI_DESELECTOTHERS,
        SVSI_SELECT,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PeekMessageW, RegisterClassW, TranslateMessage, MSG, PM_REMOVE, WNDCLASSW,
        WS_CHILD, WS_POPUP,
    };

    #[test]
    fn no_window_gives_none() {
        assert_eq!(selection_in(HWND::default()), None);
    }

    /// Finds the desktop view the way a real call does. Counts only, no names are read.
    #[test]
    fn desktop_view_is_reachable() {
        let Ok(desktop) = (unsafe { FindWindowExW(None, None, w!("Progman"), None) }) else { return };
        for round in 0..20 {
            let count = with_com(|| unsafe { desktop_view()?.ItemCount(SVGIO_SELECTION) }.ok());
            assert!(count.is_some(), "round {round}");
            // The other way round is not sure: the Recycle Bin can be selected too, and it has no path.
            assert!(selection_in(desktop).is_none() || count > Some(0), "round {round}");
        }
    }

    /// Explorer's own list in a hidden window of this test, showing a folder made for it: the only way to select something
    /// without touching a window of the user.
    #[test]
    fn first_selected_item_in_screen_order() {
        let folder = std::env::temp_dir().join(format!("vt-files-view-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["a.txt", "b \u{E9}.txt", "c.txt"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let shown = with_hidden_view(&folder, |view| unsafe {
            let nothing = first_selected(view);
            view.SelectItem(2, SVSI_SELECT.0 as u32).unwrap();
            let last = first_selected(view);
            view.SelectItem(1, SVSI_SELECT.0 as u32).unwrap();
            (nothing, last, first_selected(view), view.ItemCount(SVGIO_SELECTION).unwrap())
        });
        std::fs::remove_dir_all(&folder).unwrap();
        // The temp folder may be spelled with short names, so compare the end only.
        let end = |p: Option<PathBuf>| p.map(|p| p.iter().rev().take(2).map(PathBuf::from).collect::<Vec<_>>());
        let expect = |name: &str| Some(vec![PathBuf::from(name), PathBuf::from(folder.file_name().unwrap())]);
        assert_eq!(shown.0, None);
        assert_eq!(end(shown.1), expect("c.txt"));
        assert_eq!(end(shown.2), expect("b \u{E9}.txt"));
        assert_eq!(shown.3, 2);
    }

    #[test]
    fn the_folder_of_a_view_is_read() {
        let folder = std::env::temp_dir().join(format!("vt-files Pl\u{E4}ne f\u{FC}r K\u{F6}ln {}", std::process::id()));
        std::fs::create_dir_all(folder.join("b Ordner")).unwrap();
        for name in ["a Stra\u{DF}e 1.txt", "c.txt"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let (plain, dir, file) = with_hidden_view(&folder, |view| unsafe {
            let at = |n: i32| { view.SelectItem(n, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0) as u32).unwrap(); read(view).unwrap() };
            let plain = read(view).unwrap();
            // Folders come first in the list.
            (plain, at(0), at(1))
        });
        std::fs::remove_dir_all(&folder).unwrap();
        let ends = |p: &str, name: &std::path::Path| PathBuf::from(p).ends_with(name);
        let own = std::path::Path::new(folder.file_name().unwrap());
        assert!(ends(&plain.shows, own) && plain.is_dir && plain.filled && plain.chosen.is_none() && !plain.chosen_file, "{plain:?}");
        assert!(ends(dir.chosen.as_deref().unwrap(), &own.join("b Ordner")) && !dir.chosen_file, "{dir:?}");
        assert!(ends(file.chosen.as_deref().unwrap(), &own.join("a Stra\u{DF}e 1.txt")) && file.chosen_file, "{file:?}");
        assert!(file.shows == plain.shows && PathBuf::from(file.chosen.unwrap()).parent() == Some(std::path::Path::new(&file.shows)));
    }

    /// F2 and more chosen files, in Explorer's own list. The box takes the focus of this thread only: its window is hidden.
    #[test]
    fn a_name_box_and_more_chosen_files_are_seen() {
        let folder = std::env::temp_dir().join(format!("vt-files-rename-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        for name in ["a.txt", "b.txt", "c.txt"] {
            std::fs::write(folder.join(name), "x").unwrap();
        }
        let (first, more, before, after, both) = with_hidden_view(&folder, |view| unsafe {
            let window = GetAncestor(view.cast::<IShellView>().unwrap().GetWindow().unwrap(), GA_ROOT);
            view.SelectItem(0, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0) as u32).unwrap();
            let first = read(view).unwrap();
            view.SelectItem(2, SVSI_SELECT.0 as u32).unwrap();
            let more = read(view).unwrap();
            let before = (editing(window), is_at_rest(window));
            view.SelectItem(0, (SVSI_SELECT.0 | SVSI_DESELECTOTHERS.0 | SVSI_FOCUSED.0 | SVSI_EDIT.0) as u32).unwrap();
            for _ in 0..100 {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&msg);
                }
                if editing(window) {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            (first, more, before, (editing(window), is_at_rest(window)), (has_name_box(window), types(window)))
        });
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!((first.picked, more.picked), (1, 2));
        assert_ne!(first, more);
        assert_eq!((before, after), ((false, true), (true, false)));
        assert_eq!(both, (true, true), "each way finds it alone");
    }

    #[test]
    fn a_second_tab_is_no_rest() {
        unsafe extern "system" fn plain(h: HWND, msg: u32, wp: windows::Win32::Foundation::WPARAM, lp: LPARAM) -> windows::Win32::Foundation::LRESULT {
            unsafe { DefWindowProcW(h, msg, wp, lp) }
        }
        unsafe {
            let tab = w!("ShellTabWindowClass"); // a class of this process, Explorer has its own
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: tab, ..Default::default() });
            let window = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP, 0, 0, 9, 9, None, None, None, None).unwrap();
            let add = || CreateWindowExW(Default::default(), tab, None, WS_CHILD, 0, 0, 9, 9, Some(window), None, None, None).unwrap();
            assert!(is_at_rest(window));
            add();
            assert!(is_at_rest(window));
            add();
            assert!(!is_at_rest(window));
            DestroyWindow(window).unwrap();
        }
    }

    /// The names that `vt_win::folders` compares with. Opens nothing.
    #[test]
    fn places_without_a_path_have_their_names() {
        let read = |name: &str| {
            with_com(|| {
                let item: IShellItem = unsafe { SHCreateItemFromParsingName(&HSTRING::from(name), None) }.ok()?;
                place(&item)
            })
        };
        for (name, id) in [
            ("shell:MyComputerFolder", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
            ("shell:RecycleBinFolder", "::{645FF040-5081-101B-9F08-00AA002F954E}"),
            ("shell:NetworkPlacesFolder", "::{F02C1A0D-BE21-4350-88B0-7367FC96EF3C}"),
        ] {
            assert_eq!(read(name), Some((id.into(), None)));
        }
        // Not in every Windows, or with more behind the id.
        for (name, id) in [
            ("shell:::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}", "::{F874310E-B6B7-47DC-BC84-B9E6B38F5903}"),
            ("shell:ControlPanelFolder", "::{26EE0668-A00A-44D7-9371-BEB064C98683}"),
            ("shell:DocumentsLibrary", "::{031E4825-7B94-4DC3-B131-E946B44C8DD5}\\"),
        ] {
            assert!(read(name).is_none_or(|(shows, path)| shows.starts_with(id) && path.is_none()), "{name}");
        }
        assert_eq!(read("C:\\"), Some(("C:\\".into(), Some(PathBuf::from("C:\\")))));
    }

    fn with_hidden_view<T>(folder: &std::path::Path, check: impl FnOnce(&IFolderView2) -> T) -> T {
        with_com(|| unsafe {
            let area = RECT { left: 0, top: 0, right: 600, bottom: 400 };
            let parent = CreateWindowExW(Default::default(), w!("STATIC"), None, WS_POPUP, 0, 0, 600, 400, None, None, None, None).unwrap();
            let list: IExplorerBrowser = CoCreateInstance(&ExplorerBrowser, None, CLSCTX_ALL).unwrap();
            list.SetOptions(EBO_NOPERSISTVIEWSTATE | EBO_NOTRAVELLOG).unwrap();
            list.Initialize(parent, &area, None).unwrap();
            let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(folder), None).unwrap();
            list.BrowseToObject(&item, SBSP_ABSOLUTE).unwrap();
            // The list fills while messages run.
            let mut view = None;
            for _ in 0..500 {
                let mut msg = MSG::default();
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                view = list.GetCurrentView::<IFolderView2>().ok().filter(|v| v.ItemCount(SVGIO_ALLVIEW).is_ok_and(|n| n == 3));
                if view.is_some() {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            let result = view.as_ref().map(check);
            drop(view);
            list.Destroy().unwrap();
            DestroyWindow(parent).unwrap();
            result
        })
        .expect("the hidden list stayed empty")
    }

    /// Run by hand (`-- --ignored --nocapture`): looks at the Explorer windows that are open now, prints numbers only.
    #[test]
    #[ignore]
    fn open_explorer_windows() {
        let mut last = None;
        while let Ok(window) = unsafe { FindWindowExW(None, last, w!("CabinetWClass"), None) } {
            last = Some(window);
            let (mut tabs, mut after) = (0, None);
            while let Ok(tab) = unsafe { FindWindowExW(Some(window), after, w!("ShellTabWindowClass"), None) } {
                tabs += 1;
                after = Some(tab);
            }
            let selected = with_com(|| unsafe { window_view(window)?.ItemCount(SVGIO_SELECTION) }.ok());
            let visible = unsafe { IsWindowVisible(window) };
            let path_exists = selection_in(window).map(|p| p.exists());
            println!("explorer window: visible {}, tabs {tabs}, selected {selected:?}, path exists {path_exists:?}", visible.as_bool());
        }
    }
}
