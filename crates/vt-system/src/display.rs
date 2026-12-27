use crate::run::{apartment, say, Slow, Switch};
use std::ffi::c_void;
use windows::core::{w, Param, Result, BSTR, HRESULT, PCWSTR};
use windows::Win32::Foundation::{ERROR_SUCCESS, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Registry::{RegGetValueW, RegSetKeyValueW, HKEY_CURRENT_USER, REG_DWORD, RRF_RT_REG_DWORD};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemClassObject, IWbemLocator, IWbemServices, WbemLocator, WBEM_FLAG_CONNECT_USE_MAX_WAIT, WBEM_FLAG_FORWARD_ONLY,
    WBEM_FLAG_RETURN_IMMEDIATELY, WBEM_FLAG_RETURN_WBEM_COMPLETE, WBEM_S_TIMEDOUT,
};
use windows::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, HWND_BROADCAST, SMTO_ABORTIFHUNG, WM_SETTINGCHANGE};

const THEME_KEY: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
const APPS_LIGHT: PCWSTR = w!("AppsUseLightTheme");
const SYSTEM_LIGHT: PCWSTR = w!("SystemUsesLightTheme");
const METHODS_CLASS: &str = "WmiMonitorBrightnessMethods";

pub(crate) static BRIGHTNESS: Slow<Option<u8>> = Slow::new(read_brightness);
static CHANGE: Switch = Switch::latest();

/// Built-in panel through WMI (WmiMonitorBrightness). None when unsupported.
pub fn brightness() -> Option<u8> { BRIGHTNESS.get() }

/// 0-100; more counts as 100. Answers within 300 ms with the result of this change, or Ok when it is still waiting or
/// running; of the changes waiting behind a slow one only the newest is made.
pub fn set_brightness(percent: u8) -> std::result::Result<(), String> {
    let percent = percent.min(100);
    CHANGE.run(move || {
        let _com = apartment();
        match write_brightness(percent) {
            Ok(true) => { BRIGHTNESS.changed(|b| *b = Some(percent)); Ok(()) }
            Ok(false) => Err("This screen has no brightness control.".into()),
            Err(e) => Err(say(&e)),
        }
    })
}

/// WMI calls act as the user who runs Mac_into_pc.
fn as_user<P: Param<windows::core::IUnknown>>(proxy: P) -> Result<()> {
    unsafe {
        CoSetProxyBlanket(proxy, RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE, PCWSTR::null(), RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE, None, EOAC_NONE)
    }
}

fn connect() -> Result<IWbemServices> {
    unsafe {
        let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
        let none = BSTR::new();
        let services = locator.ConnectServer(&BSTR::from(r"ROOT\WMI"), &none, &none, &none, WBEM_FLAG_CONNECT_USE_MAX_WAIT.0, &none, None)?;
        as_user(&services)?;
        Ok(services)
    }
}

/// First row of a query. None = no such row.
fn first(services: &IWbemServices, query: &str) -> Result<Option<IWbemClassObject>> {
    unsafe {
        let rows = services.ExecQuery(&BSTR::from("WQL"), &BSTR::from(query), WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY, None)?;
        as_user(&rows)?;
        let (mut row, mut count) = ([None], 0);
        let answer = rows.Next(2000, &mut row, &mut count);
        if answer == HRESULT(WBEM_S_TIMEDOUT.0) { return Err(answer.into()); }
        answer.ok()?;
        let [row] = row;
        Ok(row)
    }
}

/// VARIANT clears itself when dropped.
fn property(object: &IWbemClassObject, name: PCWSTR) -> Result<VARIANT> {
    let mut value = VARIANT::default();
    unsafe { object.Get(name, 0, &mut value, None, None)? };
    Ok(value)
}

fn read_brightness() -> Option<Option<u8>> {
    let _com = apartment();
    let row = connect().and_then(|services| first(&services, "SELECT CurrentBrightness FROM WmiMonitorBrightness WHERE Active=TRUE"));
    let value = match row {
        Err(e) if e.code() == HRESULT(WBEM_S_TIMEDOUT.0) => return None,
        Ok(Some(row)) => property(&row, w!("CurrentBrightness")).and_then(|v| i32::try_from(&v)).ok(),
        _ => None,
    };
    Some(value.and_then(|v| u8::try_from(v).ok()).map(|v| v.min(100)))
}

/// The filled-in arguments of WmiSetBrightness(Timeout = 1 s, Brightness = percent).
fn brightness_arguments(services: &IWbemServices, percent: u8) -> Result<Option<IWbemClassObject>> {
    unsafe {
        let mut class = None;
        services.GetObject(&BSTR::from(METHODS_CLASS), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, Some(&mut class), None)?;
        let Some(class) = class else { return Ok(None) };
        let mut signature: Option<IWbemClassObject> = None;
        class.GetMethod(w!("WmiSetBrightness"), 0, &mut signature, std::ptr::null_mut())?;
        let Some(signature) = signature else { return Ok(None) };
        let arguments = signature.SpawnInstance(0)?;
        arguments.Put(w!("Timeout"), 0, &VARIANT::from(1i32), 0)?;
        arguments.Put(w!("Brightness"), 0, &VARIANT::from(percent), 0)?;
        Ok(Some(arguments))
    }
}

/// The WMI path of the panel that takes the brightness call.
fn panel_path(services: &IWbemServices) -> Result<Option<BSTR>> {
    match first(services, &format!("SELECT * FROM {METHODS_CLASS} WHERE Active=TRUE"))? {
        Some(panel) => Ok(Some(BSTR::try_from(&property(&panel, w!("__RELPATH"))?)?)),
        None => Ok(None),
    }
}

/// Ok(false) = there is no panel to set.
fn write_brightness(percent: u8) -> Result<bool> {
    let services = connect()?;
    let (Some(path), Some(arguments)) = (panel_path(&services)?, brightness_arguments(&services, percent)?) else { return Ok(false) };
    unsafe { services.ExecMethod(&path, &BSTR::from("WmiSetBrightness"), WBEM_FLAG_RETURN_WBEM_COMPLETE, None, &arguments, None, None)? };
    Ok(true)
}

fn theme_value(name: PCWSTR) -> Option<u32> {
    let (mut value, mut size) = (0u32, size_of::<u32>() as u32);
    let answer = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, THEME_KEY, name, RRF_RT_REG_DWORD, None, Some((&raw mut value).cast::<c_void>()), Some(&mut size))
    };
    (answer == ERROR_SUCCESS).then_some(value)
}

fn set_theme_value(name: PCWSTR, value: u32) -> Result<()> {
    // Opens and closes the key itself, so there is no handle to release here.
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, THEME_KEY, name, REG_DWORD.0, Some((&raw const value).cast::<c_void>()), size_of::<u32>() as u32).ok()
    }
}

/// The theme of the apps. Windows is light when the value was never written.
pub fn dark_mode() -> bool { theme_value(APPS_LIGHT) == Some(0) }

/// Apps and system theme together, then broadcast WM_SETTINGCHANGE "ImmersiveColorSet".
pub fn set_dark_mode(on: bool) -> std::result::Result<(), String> {
    let light = u32::from(!on);
    let (apps, system) = (set_theme_value(APPS_LIGHT, light), set_theme_value(SYSTEM_LIGHT, light));
    // The 100 ms limit counts per window, so with many slow windows the broadcast can take seconds: not on this thread.
    let told = std::thread::Builder::new().name("vt-system".into()).spawn(|| {
        let area = w!("ImmersiveColorSet");
        unsafe { SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(area.as_ptr() as isize), SMTO_ABORTIFHUNG, 100, None) };
    });
    apps.and(system).map_err(|e| say(&e))?;
    told.map(drop).map_err(|_| "Mac_into_pc could not start a worker thread.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything set_brightness does except the call itself: the screen must not change in a test.
    #[test]
    fn brightness_call_is_prepared_but_not_sent() {
        let _com = apartment();
        let Ok(services) = connect() else { return };
        let Ok(Some(path)) = panel_path(&services) else { return };
        assert!(path.to_string().starts_with("WmiMonitorBrightnessMethods.InstanceName="), "{path}");
        let arguments = brightness_arguments(&services, 37);
        let Ok(Some(arguments)) = arguments else { panic!("{arguments:?}") };
        let number = |name| property(&arguments, name).and_then(|v| i32::try_from(&v)).ok();
        assert_eq!((number(w!("Timeout")), number(w!("Brightness"))), (Some(1), Some(37)));
    }

    #[test]
    fn reading_is_in_range() {
        assert!(brightness().is_none_or(|b| b <= 100));
        assert_eq!(dark_mode(), theme_value(APPS_LIGHT) == Some(0));
    }
}
