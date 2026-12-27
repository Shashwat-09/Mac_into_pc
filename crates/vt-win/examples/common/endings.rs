//! For the tests of dialogs.rs: this process sees the endings of names although the PC hides them. Its part of the registry for the user is laid over
//! with a file of its own; nothing in the real one changes.
use windows::core::{w, HSTRING};
use windows::Win32::System::Registry::*;

pub fn show() {
    let file = std::env::temp_dir().join(format!("mac_into_pc-endings-{}.hiv", std::process::id()));
    let (mut root, mut key) = (HKEY::default(), HKEY::default());
    unsafe {
        RegLoadAppKeyW(&HSTRING::from(file.as_os_str()), &mut root, KEY_ALL_ACCESS.0, 0, None).ok().expect("a registry of its own");
        RegCreateKeyExW(root, w!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\Advanced"), None, None, REG_OPTION_NON_VOLATILE, KEY_ALL_ACCESS, None, &mut key, None).ok().expect("a key");
        RegSetValueExW(key, w!("HideFileExt"), None, REG_DWORD, Some(&0u32.to_ne_bytes())).ok().expect("a value");
        RegOverridePredefKey(HKEY_CURRENT_USER, Some(root)).ok().expect("only for this process");
    }
}
