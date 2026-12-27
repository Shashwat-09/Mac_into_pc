//! A small program that asks for files as others do, for the tests of dialogs.rs on a desktop that nobody sees.
//! `ask <kind> <out> [key=value ...]`: kind is open, many, save, folder, folders, custom (Save with an extra list), check (Open with a check box),
//! tree (the old "Browse For Folder"), or box: waits, and shows a message box for WM_APP to its window and the properties of `out` for WM_APP + 1.
//! Keys: dir, name, title, ok, ext, types (`Text|*.txt|All|*.*`), type (from 1), again=1 asks a second time, endings=1: it sees
//! the endings of names, whatever this PC shows.
//! Writes `OK`, the type and the paths, or `CANCEL`, one a line, into `out`; a second answer behind the first.
use std::{collections::HashMap, io::Write};
use windows::core::{w, Interface, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};
use windows::Win32::UI::WindowsAndMessaging::*;

#[path = "common/endings.rs"]
mod endings;

unsafe extern "system" fn plain(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let file = || HSTRING::from(std::env::args().nth(2).unwrap_or_default());
    match m {
        WM_APP => { MessageBoxW(Some(h), w!("Something to say."), w!("Box"), MB_OK); }
        m if m == WM_APP + 1 => { let _ = SHObjectProperties(Some(h), SHOP_FILEPATH, &file(), None); }
        _ => return DefWindowProcW(h, m, wp, lp),
    }
    LRESULT(0)
}

fn text(item: &IShellItem) -> String {
    unsafe {
        let p: PWSTR = item.GetDisplayName(SIGDN_FILESYSPATH).or_else(|_| item.GetDisplayName(SIGDN_DESKTOPABSOLUTEPARSING)).unwrap_or(PWSTR::null());
        if p.is_null() { return "?".into(); }
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as _));
        s
    }
}

fn ask(owner: HWND, kind: &str, keys: &HashMap<String, String>) -> windows::core::Result<Vec<String>> {
    let key = |k: &str| keys.get(k).map(|v| HSTRING::from(v.as_str()));
    unsafe {
        if kind == "tree" {
            let info = BROWSEINFOW { hwndOwner: owner, lpszTitle: w!("Choose"), ulFlags: BIF_RETURNONLYFSDIRS, ..Default::default() };
            let id = SHBrowseForFolderW(&info);
            return Ok(if id.is_null() { vec![] } else { vec!["?".into()] });
        }
        let save = matches!(kind, "save" | "custom");
        let d: IFileDialog = if save { CoCreateInstance::<_, IFileSaveDialog>(&FileSaveDialog, None, CLSCTX_ALL)?.cast()? } else { CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_ALL)?.cast()? };
        let mut o = d.GetOptions()?;
        if matches!(kind, "many" | "folders") { o |= FOS_ALLOWMULTISELECT; }
        if matches!(kind, "folder" | "folders") { o |= FOS_PICKFOLDERS; }
        d.SetOptions(o | FOS_DONTADDTORECENT)?;
        let words: Vec<HSTRING> = keys.get("types").map(|t| t.split('|').map(HSTRING::from).collect()).unwrap_or_default();
        let types: Vec<COMDLG_FILTERSPEC> = words.as_chunks::<2>().0.iter().map(|c| COMDLG_FILTERSPEC { pszName: PCWSTR(c[0].as_ptr()), pszSpec: PCWSTR(c[1].as_ptr()) }).collect();
        if !types.is_empty() && !matches!(kind, "folder" | "folders") { d.SetFileTypes(&types)?; d.SetFileTypeIndex(keys.get("type").and_then(|t| t.parse().ok()).unwrap_or(1))?; }
        if let Some(t) = key("title") { d.SetTitle(&t)?; }
        if let Some(t) = key("ok") { d.SetOkButtonLabel(&t)?; }
        if let Some(t) = key("name") { d.SetFileName(&t)?; }
        if let Some(t) = key("ext") { d.SetDefaultExtension(&t)?; }
        if let Some(t) = key("dir") { d.SetFolder(&SHCreateItemFromParsingName::<_, _, IShellItem>(&t, None)?)?; }
        if matches!(kind, "custom" | "check") {
            let c: IFileDialogCustomize = d.cast()?;
            if kind == "custom" { c.StartVisualGroup(1, w!("Encoding:"))?; c.AddComboBox(2)?; c.AddControlItem(2, 3, w!("UTF-8"))?; c.AddControlItem(2, 4, w!("ANSI"))?; c.SetSelectedControlItem(2, 3)?; c.EndVisualGroup()?; }
            else { c.AddCheckButton(2, w!("Read only"), false)?; }
        }
        if let Err(e) = d.Show(Some(owner)) { return if e.code().0 as u32 == 0x8007_04C7 { Ok(vec![]) } else { Err(e) }; }
        let mut said = vec![d.GetFileTypeIndex().unwrap_or(0).to_string()];
        if save { said.push(text(&d.GetResult()?)); }
        else { let all = d.cast::<IFileOpenDialog>()?.GetResults()?; for i in 0..all.GetCount()? { said.push(text(&all.GetItemAt(i)?)); } }
        Ok(said)
    }
}

fn main() {
    let mut args = std::env::args().skip(1);
    let (Some(kind), Some(out)) = (args.next(), args.next()) else { return eprintln!("ask <kind> <out> [key=value ...]") };
    let keys: HashMap<String, String> = args.filter_map(|a| a.split_once('=').map(|(k, v)| (k.to_string(), v.to_string()))).collect();
    if keys.contains_key("endings") { endings::show(); }
    let times = if keys.contains_key("again") { 2 } else { 1 };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
        let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(plain), lpszClassName: w!("MacIntoPcAsker"), ..Default::default() });
        let owner = CreateWindowExW(WINDOW_EX_STYLE(0), w!("MacIntoPcAsker"), w!("Asker"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, 200, 120, 1100, 760, None, None, None, None).expect("a window");
        if kind == "box" {
            let mut m = MSG::default();
            while GetMessageW(&mut m, None, 0, 0).as_bool() { DispatchMessageW(&m); }
        }
        for _ in 0..times {
            let said = match ask(owner, &kind, &keys) { Ok(s) if s.is_empty() => "CANCEL\n".into(), Ok(s) => format!("OK\n{}\n", s.join("\n")), Err(e) => format!("ERROR {e}\n") };
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&out) { let _ = f.write_all(said.as_bytes()); }
        }
    }
}
