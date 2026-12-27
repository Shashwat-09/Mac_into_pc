//! Volume of single apps and the choice of the sound output.
use crate::audio::VOLUME;
use crate::run::{apartment, lock, say, Slow, Switch};
use serde::{Deserialize, Serialize};
use std::ffi::c_void;
use std::path::Path;
use std::sync::Mutex;
use windows::core::{IUnknown, IUnknown_Vtbl, Interface, Owned, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Foundation::{ERROR_NOT_FOUND, S_OK};
use windows::Win32::Media::Audio::{
    eCommunications, eConsole, eMultimedia, eRender, AudioSessionStateActive, AudioSessionStateExpired, ERole, IAudioSessionControl2,
    IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator, ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_ALL, STGM_READ};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};

/// One app that has sound open. Several streams of one program are one entry.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct AppSound { pub id: String, pub name: String, pub exe: String, pub level: u8, pub muted: bool }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Output { pub id: String, pub name: String, pub current: bool }

const SYSTEM: &str = "system";
const GONE: &str = "That app no longer plays sound.";
const NOT_SWITCHED: &str = "Windows did not switch the sound output.";

static APPS: Slow<Vec<AppSound>> = Slow::new(read_apps);
static OUTPUTS: Slow<Vec<Output>> = Slow::new(|| read_outputs().ok());
static APP: Switch = Switch::latest();
static OUTPUT: Switch = Switch::latest();

/// Apps with sound open, those that play now first. Waits at most 300 ms, else the last known list.
pub fn apps() -> Vec<AppSound> { APPS.get() }

/// `level` 0-100, more counts as 100; None stays as it is. Applies to all streams of the app. Same timing as `audio::set_level`.
pub fn set_app(id: &str, level: Option<u8>, muted: Option<bool>) -> Result<(), String> {
    // The switch keeps only the newest waiting change, so what the others wanted is collected here and goes with it.
    static WANTED: Mutex<Vec<Change>> = Mutex::new(Vec::new());
    let id = id.to_string();
    note(&mut lock(&WANTED), Change { id: id.clone(), level: level.map(|l| l.min(100)), muted });
    APP.run(move || {
        let changes = std::mem::take(&mut *lock(&WANTED));
        let _com = apartment();
        let streams = streams().map_err(|e| say(&e))?;
        let mut mine = Ok(());
        for change in changes {
            let result = apply(&streams, &change);
            if result.is_ok() {
                APPS.changed(|apps| for a in apps.iter_mut().filter(|a| a.id == change.id) {
                    a.level = change.level.unwrap_or(a.level);
                    a.muted = change.muted.unwrap_or(a.muted);
                });
            }
            if change.id == id { mine = result; }
        }
        mine
    })
}

/// The connected sound outputs. Waits at most 300 ms, else the last known list.
pub fn outputs() -> Vec<Output> { OUTPUTS.get() }

/// Makes this output the default for everything, calls included.
pub fn set_output(id: &str) -> Result<(), String> {
    let id = id.to_string();
    OUTPUT.run(move || {
        let _com = apartment();
        let known = read_outputs().map_err(|e| say(&e))?;
        if !known.iter().any(|o| o.id == id) { return Err("That sound output is no longer connected.".into()); }
        let switched = switch(&id);
        // Even a failure may have changed a part: whatever was read before this no longer counts.
        OUTPUTS.changed(|all| if switched.is_ok() { for o in all { o.current = o.id == id; } });
        VOLUME.changed(|_| {});
        APPS.changed(|_| {});
        switched.map_err(|_| NOT_SWITCHED.into())
    })
}

// ---------- apps ----------
#[derive(Debug, PartialEq)]
struct Change { id: String, level: Option<u8>, muted: Option<bool> }

fn note(wanted: &mut Vec<Change>, new: Change) {
    match wanted.iter_mut().find(|c| c.id == new.id) {
        Some(c) => { c.level = new.level.or(c.level); c.muted = new.muted.or(c.muted); }
        None => wanted.push(new),
    }
}

/// One audio session of Windows. `name` is what the session calls itself, often nothing.
#[derive(Debug, Clone, Default)]
struct Stream { id: String, name: String, exe: String, level: u8, muted: bool, active: bool }

fn read_apps() -> Option<Vec<AppSound>> {
    let _com = apartment();
    let streams = streams().ok()?.into_iter().map(|(s, _)| s).collect();
    Some(merge(streams, |exe| description(exe).unwrap_or_else(|| stem(exe))))
}

/// All sessions of the default output that still live, without our own. Call it with an `apartment()` alive.
fn streams() -> windows::core::Result<Vec<(Stream, ISimpleAudioVolume)>> {
    let device = match unsafe { devices()?.GetDefaultAudioEndpoint(eRender, eMultimedia) } {
        Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => return Ok(Vec::new()), // no output, no streams
        device => device?,
    };
    let sessions = unsafe { device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None)?.GetSessionEnumerator()? };
    // A session that ends while it is read is left out, it must not hide the others.
    Ok((0..unsafe { sessions.GetCount()? }).filter_map(|i| stream(unsafe { sessions.GetSession(i) }.ok()?.cast().ok()?)).collect())
}

fn stream(session: IAudioSessionControl2) -> Option<(Stream, ISimpleAudioVolume)> {
    let state = unsafe { session.GetState() }.ok()?;
    if state == AudioSessionStateExpired { return None; }
    let system = unsafe { session.IsSystemSoundsSession() } == S_OK;
    let exe = if system { String::new() } else {
        let pid = unsafe { session.GetProcessId() }.ok()?;
        if pid == std::process::id() { return None; }
        exe_of(pid)?
    };
    let volume: ISimpleAudioVolume = session.cast().ok()?;
    let stream = Stream {
        id: if system { SYSTEM.into() } else { exe.to_lowercase() },
        name: if system { "System sounds".into() } else { unsafe { session.GetDisplayName() }.map(take).unwrap_or_default() },
        exe,
        level: percent(unsafe { volume.GetMasterVolume() }.ok()?),
        muted: unsafe { volume.GetMute() }.ok()?.as_bool(),
        active: state == AudioSessionStateActive,
    };
    Some((stream, volume))
}

/// One entry per program: the loudest stream gives the level, and it is muted when all streams are.
fn merge(streams: Vec<Stream>, name_of: impl Fn(&str) -> String) -> Vec<AppSound> {
    let mut apps: Vec<Stream> = Vec::new();
    for mut s in streams {
        s.name = s.name.trim().to_string();
        if s.name.starts_with('@') { s.name.clear(); } // a resource, not a text
        match apps.iter_mut().find(|a| a.id == s.id) {
            Some(a) => {
                a.level = a.level.max(s.level);
                a.muted &= s.muted;
                a.active |= s.active;
                if a.name.is_empty() { a.name = s.name; }
            }
            None => apps.push(s),
        }
    }
    for a in &mut apps { if a.name.is_empty() { a.name = name_of(&a.exe); } }
    apps.sort_by_cached_key(|a| (!a.active, a.name.to_lowercase()));
    apps.into_iter().map(|a| AppSound { id: a.id, name: a.name, exe: a.exe, level: a.level, muted: a.muted }).collect()
}

fn apply(streams: &[(Stream, ISimpleAudioVolume)], change: &Change) -> Result<(), String> {
    let mut found = false;
    for (_, volume) in streams.iter().filter(|(s, _)| s.id == change.id) {
        found = true;
        if let Some(level) = change.level { unsafe { volume.SetMasterVolume(f32::from(level) / 100.0, std::ptr::null()) }.map_err(|e| say(&e))?; }
        if let Some(muted) = change.muted { unsafe { volume.SetMute(muted, std::ptr::null()) }.map_err(|e| say(&e))?; }
    }
    if found { Ok(()) } else { Err(GONE.into()) }
}

fn percent(scalar: f32) -> u8 { (scalar.clamp(0.0, 1.0) * 100.0).round() as u8 }

/// The text of a string Windows allocated for us, which is freed here.
fn take(text: PWSTR) -> String {
    if text.is_null() { return String::new(); }
    let s = unsafe { text.to_string() }.unwrap_or_default();
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    s
}

fn exe_of(pid: u32) -> Option<String> {
    let process = unsafe { Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?) };
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    unsafe { QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len) }.ok()?;
    path.get(..len as usize).map(String::from_utf16_lossy).filter(|p| !p.is_empty())
}

fn stem(exe: &str) -> String { Path::new(exe).file_stem().unwrap_or_default().to_string_lossy().into_owned() }

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain([0]).collect() }

/// The name a program gives itself in its version block.
fn description(exe: &str) -> Option<String> {
    let path = wide(exe);
    let size = unsafe { GetFileVersionInfoSizeW(PCWSTR(path.as_ptr()), None) };
    if size == 0 { return None; }
    let mut block = vec![0u32; (size as usize).div_ceil(4)]; // u32: the block must be aligned to 4 bytes
    unsafe { GetFileVersionInfoW(PCWSTR(path.as_ptr()), None, size, block.as_mut_ptr().cast()) }.ok()?;
    let own = version_value(&block, "\\VarFileInfo\\Translation").and_then(|v| Some((*v.first()?, *v.get(1)?)));
    own.into_iter().chain([(0x0409, 0x04b0), (0x0409, 0x04e4), (0, 0x04b0)]).find_map(|(lang, page)| {
        let text = version_value(&block, &format!("\\StringFileInfo\\{lang:04x}{page:04x}\\FileDescription"))?;
        let text = String::from_utf16_lossy(text.split(|&c| c == 0).next()?).trim().to_string();
        (!text.is_empty()).then_some(text)
    })
}

/// A value in the version block as 16-bit units, never past the end of the block. Binary values are longer than they
/// are here (Windows counts them in bytes), so read only what you know is there.
fn version_value<'a>(block: &'a [u32], query: &str) -> Option<&'a [u16]> {
    let query = wide(query);
    let (mut at, mut len) = (std::ptr::null_mut::<c_void>(), 0u32);
    let found = unsafe { VerQueryValueW(block.as_ptr().cast(), PCWSTR(query.as_ptr()), &mut at, &mut len) };
    if !found.as_bool() || at.is_null() { return None; }
    let start = (at as usize).checked_sub(block.as_ptr() as usize)?;
    let room = size_of_val(block).checked_sub(start)? / 2;
    // SAFETY: `at` lies `start` bytes into `block`, is aligned to 2 bytes, and at most `room` units follow it.
    (start % 2 == 0).then(|| unsafe { std::slice::from_raw_parts(at as *const u16, room.min(len as usize)) })
}

// ---------- outputs ----------
fn devices() -> windows::core::Result<IMMDeviceEnumerator> { unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } }

fn default_id(devices: &IMMDeviceEnumerator, role: ERole) -> Option<String> {
    unsafe { devices.GetDefaultAudioEndpoint(eRender, role).ok()?.GetId() }.ok().map(take)
}

fn read_outputs() -> windows::core::Result<Vec<Output>> {
    let _com = apartment();
    let devices = devices()?;
    let current = default_id(&devices, eMultimedia);
    let list = unsafe { devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)? };
    let output = |device: IMMDevice| -> windows::core::Result<Output> {
        let id = take(unsafe { device.GetId()? });
        let name = unsafe { device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)? }.to_string();
        Ok(Output { current: current.as_ref() == Some(&id), id, name })
    };
    // One that is unplugged meanwhile is left out.
    Ok((0..unsafe { list.GetCount()? }).filter_map(|i| unsafe { list.Item(i) }.and_then(output).ok()).collect())
}

/// Windows has no public call for this. This interface is the one its own sound settings use, unchanged since Windows 7.
#[derive(Clone)]
#[repr(transparent)]
struct PolicyConfig(IUnknown);
#[repr(C)]
struct PolicyConfigVtbl {
    base: IUnknown_Vtbl,
    unused: [usize; 10],
    set_default_endpoint: unsafe extern "system" fn(*mut c_void, PCWSTR, ERole) -> HRESULT,
}
// SAFETY: the pointer inside is of this interface, because it only comes from CoCreateInstance with this IID.
unsafe impl Interface for PolicyConfig {
    type Vtable = PolicyConfigVtbl;
    const IID: GUID = GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8);
}
const POLICY_CONFIG_CLIENT: GUID = GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9);

/// `id` must come from `read_outputs`.
fn switch(id: &str) -> windows::core::Result<()> {
    let config: PolicyConfig = unsafe { CoCreateInstance(&POLICY_CONFIG_CLIENT, None, CLSCTX_ALL)? };
    let id = wide(id);
    for role in [eConsole, eMultimedia, eCommunications] {
        unsafe { (config.vtable().set_default_endpoint)(config.as_raw(), PCWSTR(id.as_ptr()), role) }.ok()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn stream(id: &str, name: &str, level: u8, muted: bool, active: bool) -> Stream {
        Stream { id: id.into(), name: name.into(), exe: id.to_uppercase(), level, muted, active }
    }

    #[test]
    fn streams_of_one_program_are_one_entry() {
        let apps = merge(vec![
            stream("zoom", "@%SystemRoot%\\x.dll,-1", 30, true, false), stream("web", "", 20, true, false), stream("web", " Browser ", 80, false, true),
            stream("web", "Other", 10, true, false), stream("alarm", "Alarm", 100, true, false),
        ], |exe| format!("name of {exe}"));
        let app = |id: &str, name: &str, level, muted| AppSound { id: id.into(), name: name.into(), exe: id.to_uppercase(), level, muted };
        assert_eq!(apps, [app("web", "Browser", 80, false), app("alarm", "Alarm", 100, true), app("zoom", "name of ZOOM", 30, true)]);
    }

    #[test]
    fn waiting_changes_are_joined_per_app() {
        let change = |id: &str, level, muted| Change { id: id.into(), level, muted };
        let mut wanted = Vec::new();
        for c in [change("a", Some(10), None), change("b", None, Some(true)), change("a", None, Some(false)), change("a", Some(20), None)] { note(&mut wanted, c); }
        assert_eq!(wanted, [change("a", Some(20), Some(false)), change("b", None, Some(true))]);
    }

    #[test]
    fn names_of_programs() {
        let explorer = format!("{}\\explorer.exe", std::env::var("SystemRoot").unwrap_or_default());
        assert!(description(&explorer).is_some_and(|n| !n.is_empty()));
        assert_eq!((description("C:\\no\\such.exe"), stem("C:\\no\\Such app.exe")), (None, "Such app".to_string()));
        assert!(exe_of(std::process::id()).is_some_and(|p| p.to_lowercase().ends_with(".exe")));
    }

    #[test]
    fn unknown_ids_are_refused() {
        assert_eq!(set_app("no such app", Some(50), Some(true)), Err(GONE.to_string()));
        assert_eq!(set_output("no such output"), Err("That sound output is no longer connected.".to_string()));
    }

    type Raw = (Vec<(String, f32, bool)>, [Option<String>; 3], Option<crate::Volume>);
    /// Exactly what Windows has now, not rounded.
    fn raw() -> Raw {
        let _com = apartment();
        let mut apps: Vec<_> = streams().unwrap_or_default().iter()
            .map(|(s, v)| unsafe { (s.id.clone(), v.GetMasterVolume().unwrap_or(-1.0), v.GetMute().unwrap_or_default().as_bool()) }).collect();
        apps.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        let roles = devices().map(|d| [eConsole, eMultimedia, eCommunications].map(|role| default_id(&d, role))).unwrap_or_default();
        (apps, roles, crate::audio::get())
    }

    /// Only ever writes back what was just read, and only where that is exact: apps whose streams all have the same whole
    /// percentage, and the output when it is the default for all three roles.
    #[test]
    fn quick_and_writing_the_current_values_keeps_them() {
        for _ in 0..2 {
            let start = Instant::now();
            let apps = apps();
            let (took, start) = (start.elapsed(), Instant::now());
            let outputs = outputs();
            println!("apps {took:?}: {apps:#?}\noutputs {:?}: {outputs:#?}", start.elapsed());
            assert!(took < Duration::from_millis(400) && start.elapsed() < Duration::from_millis(400));
            assert!(outputs.iter().filter(|o| o.current).count() <= 1 && outputs.iter().all(|o| !o.id.is_empty() && !o.name.is_empty()));
        }
        let before = raw();
        println!("before {before:#?}");
        for app in apps() {
            let exact = |(_, level, muted): &(String, f32, bool)| *level == f32::from(app.level) / 100.0 && *muted == app.muted;
            let mut streams = before.0.iter().filter(|s| s.0 == app.id).peekable();
            // An app that came after `before` was read has nothing to compare with.
            if streams.peek().is_some() && streams.all(exact) {
                assert_eq!(set_app(&app.id, Some(app.level), Some(app.muted)), Ok(()), "{}", app.name);
                println!("wrote back {}", app.name);
            }
        }
        if let [Some(a), Some(b), Some(c)] = &before.1 {
            if a == b && b == c {
                assert_eq!(set_output(a), Ok(()));
                println!("wrote back the output");
            }
        }
        let after = raw();
        println!("after {after:#?}");
        assert_eq!(before, after);
    }
}
