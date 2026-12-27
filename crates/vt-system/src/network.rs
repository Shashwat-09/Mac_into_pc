use crate::run::{apartment, settle, Gate, Miss, Slow, Switch, LIMIT, PATIENCE, RETRY};
use crate::{Bluetooth, Wifi};
use std::ffi::c_void;
use std::time::Instant;
use windows::core::GUID;
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::WiFi::{
    dot11_radio_state_on, wlan_interface_state_connected, wlan_interface_state_not_ready, wlan_intf_opcode_current_connection,
    wlan_intf_opcode_radio_state, wlan_intf_opcode_rssi, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory, WlanOpenHandle,
    WlanQueryInterface, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST, WLAN_INTF_OPCODE, WLAN_PHY_RADIO_STATE,
    WLAN_RADIO_STATE,
};

pub(crate) static WIFI: Slow<Wifi> = Slow::new(read_wifi);
pub(crate) static BLUETOOTH: Slow<Bluetooth> = Slow::new(read_bluetooth);
static WIFI_CHANGE: Switch = Switch::latest();
/// One radio list request out at a time. A click waits for one a poll already sent.
static RADIOS: Gate<Vec<Radio>> = Gate::new(RETRY, false);
static BLUETOOTH_CHANGE: Switch = Switch::latest();

/// `ssid` is None while connected when Windows keeps the name private (location permission is off for desktop apps).
pub fn wifi() -> Wifi { WIFI.get() }
/// Answers within 300 ms with the result of this switch, or Ok when it is still going (`wifi()` shows the state).
pub fn set_wifi(on: bool) -> Result<(), String> {
    WIFI_CHANGE.run(move || {
        switch(RadioKind::WiFi, on)?;
        WIFI.changed(|wifi| { wifi.on = on; if !on { (wifi.ssid, wifi.signal) = (None, None) } });
        Ok(())
    })
}
pub fn bluetooth() -> Bluetooth { BLUETOOTH.get() }
/// Same timing as `set_wifi`.
pub fn set_bluetooth(on: bool) -> Result<(), String> {
    BLUETOOTH_CHANGE.run(move || {
        switch(RadioKind::Bluetooth, on)?;
        BLUETOOTH.changed(|bluetooth| bluetooth.on = on);
        Ok(())
    })
}

/// Connection to the Wi-Fi service, closed on drop.
struct Wlan(HANDLE);
impl Drop for Wlan {
    fn drop(&mut self) { unsafe { WlanCloseHandle(self.0, None) }; }
}

/// Memory the Wi-Fi service handed out, freed on drop.
struct WlanMemory { data: *mut c_void, size: usize }
impl Drop for WlanMemory {
    fn drop(&mut self) {
        if !self.data.is_null() { unsafe { WlanFreeMemory(self.data) } }
    }
}

impl Wlan {
    fn open() -> Option<Self> {
        let (mut version, mut handle) = (0, HANDLE::default());
        let answer = unsafe { WlanOpenHandle(2, None, &mut version, &mut handle) };
        if answer == 0 { Some(Self(handle)) } else { None }
    }

    fn adapters(&self) -> Vec<WLAN_INTERFACE_INFO> {
        let mut list: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
        let answer = unsafe { WlanEnumInterfaces(self.0, None, &mut list) };
        let _memory = WlanMemory { data: list.cast(), size: 0 };
        if answer != 0 || list.is_null() { return Vec::new(); }
        unsafe {
            let first = (&raw const (*list).InterfaceInfo).cast::<WLAN_INTERFACE_INFO>();
            (0..(*list).dwNumberOfItems as usize).map(|i| first.add(i).read_unaligned()).collect()
        }
    }

    /// None when the query is refused or not supported.
    fn query(&self, adapter: &GUID, what: WLAN_INTF_OPCODE) -> Option<WlanMemory> {
        let (mut size, mut data) = (0u32, std::ptr::null_mut());
        let answer = unsafe { WlanQueryInterface(self.0, adapter, what, None, &mut size, &mut data, None) };
        let memory = WlanMemory { data, size: size as usize };
        (answer == 0 && !data.is_null()).then_some(memory)
    }

    fn radio_on(&self, adapter: &GUID) -> Option<bool> {
        let memory = self.query(adapter, wlan_intf_opcode_radio_state)?;
        let states = memory.data.cast::<WLAN_RADIO_STATE>();
        let header = std::mem::offset_of!(WLAN_RADIO_STATE, PhyRadioState);
        if memory.size < header { return None; }
        unsafe {
            // Never read past what Windows sent.
            let room = (memory.size - header) / size_of::<WLAN_PHY_RADIO_STATE>();
            let count = ((&raw const (*states).dwNumberOfPhys).read_unaligned() as usize).min(room).min(64);
            let first = (&raw const (*states).PhyRadioState).cast::<WLAN_PHY_RADIO_STATE>();
            Some((0..count).map(|i| first.add(i).read_unaligned())
                .any(|phy| phy.dot11SoftwareRadioState == dot11_radio_state_on && phy.dot11HardwareRadioState == dot11_radio_state_on))
        }
    }

    /// Name and signal of the current network.
    fn connection(&self, adapter: &GUID) -> Option<(Option<String>, u8)> {
        let memory = self.query(adapter, wlan_intf_opcode_current_connection)?;
        if memory.size < size_of::<WLAN_CONNECTION_ATTRIBUTES>() { return None; }
        let link = unsafe { memory.data.cast::<WLAN_CONNECTION_ATTRIBUTES>().read_unaligned() }.wlanAssociationAttributes;
        Some((ssid_text(&link.dot11Ssid.ucSSID, link.dot11Ssid.uSSIDLength), link.wlanSignalQuality.min(100) as u8))
    }

    /// Signal without the network name, for when Windows refuses `connection`.
    fn signal(&self, adapter: &GUID) -> Option<u8> {
        let memory = self.query(adapter, wlan_intf_opcode_rssi)?;
        if memory.size < size_of::<i32>() { return None; }
        Some(signal_percent(unsafe { memory.data.cast::<i32>().read_unaligned() }))
    }
}

fn ssid_text(bytes: &[u8; 32], length: u32) -> Option<String> {
    let name = &bytes[..(length as usize).min(bytes.len())];
    (!name.is_empty()).then(|| String::from_utf8_lossy(name).into_owned())
}

/// Same scale as wlanSignalQuality: -100 dBm = 0, -50 dBm = 100.
fn signal_percent(dbm: i32) -> u8 { ((dbm.clamp(-100, -50) + 100) * 2) as u8 }

fn read_wifi() -> Option<Wifi> {
    let Some(wlan) = Wlan::open() else { return Some(Wifi::default()) };
    let adapters = wlan.adapters();
    let Some(adapter) = adapters.iter().find(|a| a.isState == wlan_interface_state_connected).or(adapters.first()) else {
        return Some(Wifi::default());
    };
    let id = &adapter.InterfaceGuid;
    let on = wlan.radio_on(id).unwrap_or(adapter.isState != wlan_interface_state_not_ready);
    let mut wifi = Wifi { available: true, on, ssid: None, signal: None };
    if on && adapter.isState == wlan_interface_state_connected {
        match wlan.connection(id) {
            Some((ssid, signal)) => { wifi.ssid = ssid; wifi.signal = Some(signal); }
            None => wifi.signal = wlan.signal(id),
        }
    }
    Some(wifi)
}

/// `patient`: a click waits for a request a poll already sent; a poll does not.
fn radio(kind: RadioKind, deadline: Instant, patient: bool) -> Result<Option<Radio>, Miss> {
    let radios = RADIOS.ask("radios", deadline, patient, |done| {
        Radio::GetRadiosAsync()?.when(move |list| done(list.and_then(|list| (0..list.Size()?).map(|i| list.GetAt(i)).collect())))
    })?;
    Ok(radios.into_iter().find(|radio| radio.Kind().is_ok_and(|k| k == kind)))
}

fn read_bluetooth() -> Option<Bluetooth> {
    let _com = apartment();
    match radio(RadioKind::Bluetooth, Instant::now() + LIMIT, false) {
        Err(Miss::Late | Miss::Stuck) => None,
        Ok(Some(radio)) => Some(Bluetooth { available: true, on: radio.State().is_ok_and(|s| s == RadioState::On) }),
        Ok(None) | Err(Miss::Failed(_) | Miss::Gone) => Some(Bluetooth::default()),
    }
}

fn switch(kind: RadioKind, on: bool) -> Result<(), String> {
    let _com = apartment();
    let deadline = Instant::now() + PATIENCE;
    let radio = radio(kind, deadline, true).map_err(Miss::text)?.ok_or("This PC does not have that radio.")?;
    let state = if on { RadioState::On } else { RadioState::Off };
    match settle(deadline, |done| radio.SetStateAsync(state)?.when(done)).map_err(Miss::text)? {
        RadioAccessStatus::Allowed => Ok(()),
        _ => Err("Windows did not allow the change.".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_names() {
        let mut bytes = [0u8; 32];
        bytes[..4].copy_from_slice(b"Home");
        assert_eq!(ssid_text(&bytes, 4).as_deref(), Some("Home"));
        assert_eq!(ssid_text(&bytes, 0), None);
        assert_eq!(ssid_text(&[b'x'; 32], 99).map(|s| s.len()), Some(32));
    }

    #[test]
    fn dbm_to_percent() {
        assert_eq!([-120, -100, -75, -50, -20].map(signal_percent), [0, 0, 50, 100, 100]);
    }
}
