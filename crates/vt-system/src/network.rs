use crate::run::{apartment, settle, Gate, Miss, Slow, Switch, LIMIT, PATIENCE, RETRY};
use crate::{Bluetooth, Wifi};
use serde::Serialize;
use std::ffi::c_void;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};
use windows::core::{GUID, PCWSTR};
use windows::Devices::Radios::{Radio, RadioAccessStatus, RadioKind, RadioState};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, IF_TYPE_ETHERNET_CSMACD, MIB_IF_ROW2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::{IfOperStatusUp, NdisPhysicalMedium802_3, NdisPhysicalMediumUnspecified};
use windows::Win32::NetworkManagement::WiFi::{
    dot11_BSS_type_infrastructure, dot11_radio_state_on, wlan_connection_mode_profile, wlan_interface_state_associating,
    wlan_interface_state_authenticating, wlan_interface_state_connected, wlan_interface_state_discovering, wlan_interface_state_not_ready,
    wlan_intf_opcode_current_connection, wlan_intf_opcode_radio_state, wlan_intf_opcode_rssi, WlanCloseHandle, WlanEnumInterfaces, WlanFreeMemory,
    WlanGetAvailableNetworkList, WlanOpenHandle, WlanQueryInterface, WlanScan, WLAN_AVAILABLE_NETWORK, WLAN_AVAILABLE_NETWORK_CONNECTED,
    WLAN_AVAILABLE_NETWORK_HAS_PROFILE, WLAN_AVAILABLE_NETWORK_LIST, WLAN_CONNECTION_ATTRIBUTES, WLAN_INTERFACE_INFO, WLAN_INTERFACE_INFO_LIST,
    WLAN_INTF_OPCODE, WLAN_PHY_RADIO_STATE, WLAN_RADIO_STATE,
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

    /// The one that is connected, or the first.
    fn adapter(&self) -> Option<WLAN_INTERFACE_INFO> {
        let all = self.adapters();
        all.iter().find(|a| a.isState == wlan_interface_state_connected).or(all.first()).copied()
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
    let Some(adapter) = wlan.adapter() else { return Some(Wifi::default()) };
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

// ---------- the cable ----------
/// Whether a network cable is connected. None: there is no socket for one.
pub fn ethernet() -> Option<bool> {
    let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) }.is_err() || table.is_null() { return None; }
    let found = unsafe {
        let first = (&raw const (*table).Table).cast::<MIB_IF_ROW2>();
        cable((0..(*table).NumEntries as usize).map(|i| &*first.add(i)))
    };
    unsafe { FreeMibTable(table.cast()) };
    found
}
/// Of all that Windows calls Ethernet only real sockets, also one on USB: no virtual machine, no VPN, no Bluetooth, and not the filters that
/// Windows lists over each adapter.
fn cable<'a>(rows: impl Iterator<Item = &'a MIB_IF_ROW2>) -> Option<bool> {
    const HARDWARE: u8 = 1;
    const FILTER: u8 = 2;
    rows.filter(|r| r.Type == IF_TYPE_ETHERNET_CSMACD && r.InterfaceAndOperStatusFlags._bitfield & (HARDWARE | FILTER) == HARDWARE)
        .filter(|r| [NdisPhysicalMedium802_3, NdisPhysicalMediumUnspecified].contains(&r.PhysicalMediumType))
        .map(|r| r.OperStatus == IfOperStatusUp)
        .reduce(|a, b| a || b)
}

// ---------- the networks in reach ----------
/// One row: every station with this name. bars: 1 to 4. profile: the name under which Windows keeps it, "" when it does not.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Net { pub name: String, pub bars: u8, pub secure: bool, pub known: bool, pub connected: bool, #[serde(skip)] pub profile: String }
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reach {
    /// No adapter.
    #[default] None,
    /// The Wi-Fi service of Windows does not run.
    Stopped,
    Off,
    /// Windows keeps the list to itself: Location is off.
    Refused,
    On,
}
/// busy: Windows is connecting just now. ethernet: as `ethernet()`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Around { pub state: Reach, pub busy: bool, pub nets: Vec<Net>, pub ethernet: Option<bool> }

/// The same steps as the sign in the menu bar.
pub fn bars(signal: u32) -> u8 { match signal { ..=24 => 1, 25..=49 => 2, 50..=74 => 3, _ => 4 } }
/// Each name once, those without a name not at all: the connected one, the known ones, the others, each group by its bars. Equal ones by name and
/// not by the last percent, or the rows would change places under the mouse with every reading.
pub fn merged(all: Vec<Net>) -> Vec<Net> {
    let mut out: Vec<Net> = vec![];
    for n in all {
        // Some hidden networks send as many zeros as their name has letters.
        if n.name.chars().all(|c| c.is_control() || c.is_whitespace()) { continue; }
        let Some(o) = out.iter_mut().find(|o| o.name == n.name) else { out.push(n); continue };
        (o.bars, o.secure, o.known, o.connected) = (o.bars.max(n.bars), o.secure || n.secure, o.known || n.known, o.connected || n.connected);
        if o.profile.is_empty() { o.profile = n.profile; }
    }
    out.sort_by_cached_key(|n| (!n.connected, !n.known, 4 - n.bars.min(4), n.name.to_lowercase(), n.name.clone()));
    out
}

/// What the list needs of the Wi-Fi service. A test has one of its own, so that no real adapter is ever told to connect.
pub trait Air {
    fn around(&mut self) -> Around;
    /// Windows looks anew; what it finds comes some seconds later.
    fn scan(&mut self);
    /// Starts to connect with a saved profile. False: Windows refused.
    fn join(&mut self, profile: &str) -> bool;
}
/// WLAN_CONNECTION_PARAMETERS. The windows crate has it only together with all of NDIS.
#[repr(C)]
struct Joining { mode: i32, profile: PCWSTR, ssid: *const c_void, stations: *const c_void, kind: i32, flags: u32 }
windows::core::link!("wlanapi.dll" "system" fn WlanConnect(client: HANDLE, adapter: *const GUID, how: *const Joining, reserved: *const c_void) -> u32);

fn net_of(n: &WLAN_AVAILABLE_NETWORK) -> Net {
    let end = n.strProfileName.iter().position(|c| *c == 0).unwrap_or(n.strProfileName.len());
    let profile = String::from_utf16_lossy(&n.strProfileName[..end]);
    Net {
        name: ssid_text(&n.dot11Ssid.ucSSID, n.dot11Ssid.uSSIDLength).unwrap_or_default(), bars: bars(n.wlanSignalQuality), secure: n.bSecurityEnabled.as_bool(),
        known: n.dwFlags & WLAN_AVAILABLE_NETWORK_HAS_PROFILE != 0 && !profile.is_empty(), connected: n.dwFlags & WLAN_AVAILABLE_NETWORK_CONNECTED != 0, profile,
    }
}
impl Wlan {
    /// Err: the number of the error.
    fn list(&self, adapter: &GUID) -> Result<Vec<Net>, u32> {
        let mut list: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
        let answer = unsafe { WlanGetAvailableNetworkList(self.0, adapter, 0, None, &mut list) };
        let _memory = WlanMemory { data: list.cast(), size: 0 };
        if answer != 0 { return Err(answer); }
        if list.is_null() { return Ok(vec![]); }
        unsafe {
            let first = (&raw const (*list).Network).cast::<WLAN_AVAILABLE_NETWORK>();
            Ok((0..(*list).dwNumberOfItems as usize).map(|i| net_of(&first.add(i).read_unaligned())).collect())
        }
    }
}
impl Air for Wlan {
    fn around(&mut self) -> Around {
        const DENIED: u32 = 5;
        let ethernet = ethernet();
        let Some(adapter) = self.adapter() else { return Around { ethernet, ..Default::default() } };
        let (id, state) = (&adapter.InterfaceGuid, adapter.isState);
        if !self.radio_on(id).unwrap_or(state != wlan_interface_state_not_ready) { return Around { state: Reach::Off, ethernet, ..Default::default() }; }
        let busy = [wlan_interface_state_associating, wlan_interface_state_authenticating, wlan_interface_state_discovering].contains(&state);
        match self.list(id) {
            Err(DENIED) => Around { state: Reach::Refused, ethernet, ..Default::default() },
            // Anything else passes: just after the switch the adapter is not ready yet.
            list => Around { state: Reach::On, busy, nets: merged(list.unwrap_or_default()), ethernet },
        }
    }
    fn scan(&mut self) { if let Some(a) = self.adapter() { unsafe { WlanScan(self.0, &a.InterfaceGuid, None, None, None) }; } }
    fn join(&mut self, profile: &str) -> bool {
        let Some(a) = self.adapter() else { return false };
        let name: Vec<u16> = profile.encode_utf16().chain([0]).collect();
        let how = Joining { mode: wlan_connection_mode_profile.0, profile: PCWSTR(name.as_ptr()), ssid: std::ptr::null(), stations: std::ptr::null(), kind: dot11_BSS_type_infrastructure.0, flags: 0 };
        unsafe { WlanConnect(self.0, &a.InterfaceGuid, &how, std::ptr::null()) == 0 }
    }
}
/// The cable does not need the service.
fn stopped() -> Around { Around { state: Reach::Stopped, ethernet: ethernet(), ..Default::default() } }
/// The list that Windows has now. scan: and it looks anew. It waits for the service: worker threads only.
pub fn around(scan: bool) -> Around {
    let Some(mut air) = Wlan::open() else { return stopped() };
    let now = air.around();
    if scan && now.state == Reach::On { air.scan(); }
    now
}
/// Starts to connect to a network that Windows knows; whether it worked is seen in the list. Worker threads only.
pub fn join(name: &str) -> Result<(), String> { Wlan::open().map_or(Err(NOT_THERE.into()), |mut air| join_with(&mut air, name)) }
const NOT_THERE: &str = "That network is not in reach any more.";
fn join_with(air: &mut impl Air, name: &str) -> Result<(), String> {
    let net = air.around().nets.into_iter().find(|n| n.name == name && n.known).ok_or(NOT_THERE)?;
    if net.connected || air.join(&net.profile) { Ok(()) } else { Err("Windows did not connect to that network.".into()) }
}

/// What an open list is told. looking: the search still goes on. joining: the network that was clicked, and whether that failed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct News { pub around: Around, pub looking: bool, pub joining: Option<(String, bool)> }
/// When it is read again: after a search, later on, while something connects, and how long that may take.
#[derive(Clone, Copy, Debug)]
pub struct Pace { pub search: [Duration; 3], pub later: Duration, pub joining: Duration, pub patience: Duration }
pub const PACE: Pace = Pace { search: [Duration::from_millis(1000), Duration::from_millis(2500), Duration::from_millis(4500)], later: Duration::from_secs(10), joining: Duration::from_millis(500), patience: Duration::from_secs(15) };
enum Ask { Join(String), Again }
/// A list that is open. Dropping it ends its thread and its connection to the service.
pub struct Watch(Sender<Ask>);
impl Watch {
    pub fn join(&self, name: &str) { let _ = self.0.send(Ask::Join(name.into())); }
    /// The switch was used: Windows looks anew.
    pub fn again(&self) { let _ = self.0.send(Ask::Again); }
}
/// Tells the list at once and whenever it is read again. None: Windows gives no thread.
pub fn watch(told: impl Fn(News) + Send + 'static) -> Option<Watch> { watch_with(Wlan::open, PACE, told) }
pub fn watch_with<A: Air>(open: impl FnOnce() -> Option<A> + Send + 'static, pace: Pace, told: impl Fn(News) + Send + 'static) -> Option<Watch> {
    let (tell, asked) = channel();
    std::thread::Builder::new().name("wifi list".into()).spawn(move || follow(open, pace, &asked, told)).ok()?;
    Some(Watch(tell))
}
/// A network on its way: seen: Windows began with it; idle: so many readings after that it did nothing any more.
struct Way { name: String, from: Instant, seen: bool, idle: u8, failed: bool }
impl Way {
    /// True: it is connected.
    fn done(&mut self, a: &Around, pace: &Pace) -> bool {
        if !a.busy && a.nets.iter().any(|n| n.connected && n.name == self.name) { return true; }
        if a.busy { (self.seen, self.idle) = (true, 0); } else if self.seen { self.idle += 1; }
        // Twice: between two stations of one network it rests for a moment.
        self.failed = self.failed || self.idle > 1 || a.state != Reach::On || self.from.elapsed() >= pace.patience;
        false
    }
}
fn follow<A: Air>(open: impl FnOnce() -> Option<A>, pace: Pace, asked: &Receiver<Ask>, told: impl Fn(News)) {
    let Some(mut air) = open() else { return told(News { around: stopped(), ..News::default() }) };
    let (mut from, mut search, mut way) = (Instant::now(), true, None::<Way>);
    loop {
        let around = air.around();
        if way.as_mut().is_some_and(|w| w.done(&around, &pace)) { way = None; }
        let nets = around.nets.clone();
        told(News { around, looking: search || from.elapsed() < pace.search[2], joining: way.as_ref().map(|w| (w.name.clone(), w.failed)) });
        if std::mem::take(&mut search) { air.scan(); from = Instant::now(); }
        let past = from.elapsed();
        let next = pace.search.iter().find(|t| **t > past).map_or(pace.later, |t| *t - past);
        let next = if way.as_ref().is_some_and(|w| !w.failed) { next.min(pace.joining) } else { next };
        match asked.recv_timeout(next) {
            Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
            Ok(Ask::Again) => (search, way) = (true, None),
            Ok(Ask::Join(name)) => if let Some(n) = nets.iter().find(|n| n.name == name && n.known && !n.connected) {
                way = Some(Way { failed: !air.join(&n.profile), name, from: Instant::now(), seen: false, idle: 0 });
            },
        }
    }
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
    use windows::Win32::NetworkManagement::Ndis::{IfOperStatusDown, NdisPhysicalMediumBluetooth, NdisPhysicalMediumNative802_11};

    #[test]
    fn a_cable_is_seen_only_in_a_real_socket() {
        // kind of adapter, hardware (1) or a filter over it (2), medium, connected
        let row = |kind: u32, flags: u8, medium, up: bool| {
            let mut r = MIB_IF_ROW2 { Type: kind, PhysicalMediumType: medium, ..Default::default() };
            r.InterfaceAndOperStatusFlags._bitfield = flags;
            r.OperStatus = if up { IfOperStatusUp } else { IfOperStatusDown };
            r
        };
        const ETHERNET: u32 = IF_TYPE_ETHERNET_CSMACD;
        let (socket, free) = (row(ETHERNET, 1 | 4, NdisPhysicalMedium802_3, true), row(ETHERNET, 1 | 4, NdisPhysicalMedium802_3, false));
        let others = [
            row(ETHERNET, 0, NdisPhysicalMediumUnspecified, true),   // a virtual machine
            row(ETHERNET, 1 | 2, NdisPhysicalMedium802_3, true),     // a filter over the socket
            row(ETHERNET, 1, NdisPhysicalMediumBluetooth, true),     // the network of a phone over Bluetooth
            row(71, 1, NdisPhysicalMediumNative802_11, true),        // Wi-Fi
            row(53, 0, NdisPhysicalMediumUnspecified, true),         // a VPN
        ];
        assert_eq!(cable(others.iter()), None);
        assert_eq!(cable(others.iter().chain([&free])), Some(false));
        assert_eq!(cable(others.iter().chain([&free, &socket])), Some(true));
        assert_eq!(cable([&socket, &free].into_iter()), Some(true));
        assert_eq!(cable([].into_iter()), None);
    }

    /// `cargo test -p vt-system cable_of_this_pc -- --ignored --nocapture`: compare it with the network settings of Windows.
    #[test]
    #[ignore = "depends on the PC"]
    fn cable_of_this_pc() {
        let t = std::time::Instant::now();
        let all: Vec<_> = (0..100).map(|_| ethernet()).collect();
        println!("cable: {:?}, {:?} each", all[0], t.elapsed() / 100);
    }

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

    // ---------- the list, with invented networks ----------
    use std::sync::{atomic::{AtomicU32, Ordering::SeqCst}, Arc, Mutex};
    fn net(name: &str, signal: u32, known: bool) -> Net { Net { name: name.into(), bars: bars(signal), secure: true, known, connected: false, profile: if known { format!("{name} profile") } else { String::new() } } }
    fn names(all: &[Net]) -> Vec<&str> { all.iter().map(|n| n.name.as_str()).collect() }

    #[test]
    fn every_name_is_one_row_and_the_rows_have_an_order() {
        let on = Net { connected: true, ..net("Attic", 20, true) };
        let all = merged(vec![net("Cafe", 30, false), net("", 99, false), net("Barn", 60, true), net("Cafe", 80, false), net("\0\0\0", 90, false), net("Zoo", 90, false), net("Attic", 95, false), on, net("Yard", 99, true)]);
        assert_eq!(names(&all), ["Attic", "Yard", "Barn", "Cafe", "Zoo"]);
        assert!(all[0].connected && all[0].known && all[0].bars == 4 && all[0].profile == "Attic profile" && all[3].bars == 4, "{all:?}");
        let many = merged((0..80).map(|i| net(&format!("Net {:02}", i % 40), 100 - i, i == 39)).collect());
        assert_eq!((many.len(), many[0].name.as_str()), (40, "Net 39"));
        assert!(many[1..].windows(2).all(|w| w[0].bars >= w[1].bars));
        assert_eq!([0, 24, 25, 49, 50, 74, 75, 100].map(bars), [1, 1, 2, 2, 3, 3, 4, 4]);
        assert!(merged(vec![]).is_empty());
    }

    #[test]
    fn a_row_out_of_the_memory_of_windows() {
        let mut n = WLAN_AVAILABLE_NETWORK { wlanSignalQuality: 60, bSecurityEnabled: true.into(), dwFlags: WLAN_AVAILABLE_NETWORK_HAS_PROFILE | WLAN_AVAILABLE_NETWORK_CONNECTED, ..Default::default() };
        n.dot11Ssid.uSSIDLength = 5;
        n.dot11Ssid.ucSSID[..5].copy_from_slice(b"Caf\xe9!");
        for (to, c) in n.strProfileName.iter_mut().zip("Caf\u{e9} 2".encode_utf16()) { *to = c; }
        assert_eq!(net_of(&n), Net { name: "Caf\u{fffd}!".into(), bars: 3, secure: true, known: true, connected: true, profile: "Caf\u{e9} 2".into() }, "odd bytes do no harm");
        // Longer than it can be, and no profile although Windows says so.
        (n.dot11Ssid.uSSIDLength, n.strProfileName) = (900, [0; 256]);
        let odd = net_of(&n);
        assert!(odd.name.starts_with("Caf") && !odd.known);
        assert_eq!(size_of::<Joining>(), if cfg!(target_pointer_width = "64") { 40 } else { 24 });
    }

    /// What the invented adapter was asked, and what it answers.
    #[derive(Default)]
    struct Told { opened: AtomicU32, closed: AtomicU32, scans: AtomicU32, slow: AtomicU32, joined: Mutex<Vec<String>>, now: Mutex<Around>, news: Mutex<Vec<News>> }
    struct Fake(Arc<Told>);
    impl Drop for Fake { fn drop(&mut self) { self.0.closed.fetch_add(1, SeqCst); } }
    impl Air for Fake {
        fn around(&mut self) -> Around { self.0.now.lock().unwrap().clone() }
        fn scan(&mut self) { self.0.scans.fetch_add(1, SeqCst); std::thread::sleep(Duration::from_millis(self.0.slow.load(SeqCst).into())); }
        fn join(&mut self, profile: &str) -> bool { self.0.joined.lock().unwrap().push(profile.into()); profile != "Barn profile" }
    }
    const FAST: Pace = Pace { search: [Duration::from_millis(20), Duration::from_millis(40), Duration::from_millis(60)], later: Duration::from_millis(80), joining: Duration::from_millis(10), patience: Duration::from_millis(300) };
    fn list(t: &Arc<Told>) -> Watch { let (a, b) = (t.clone(), t.clone()); watch_with(move || { a.opened.fetch_add(1, SeqCst); Some(Fake(a)) }, FAST, move |n| b.news.lock().unwrap().push(n)).unwrap() }
    fn soon(what: &str, f: impl Fn() -> bool) { let t = Instant::now(); while !f() { assert!(t.elapsed().as_secs() < 5, "{what}"); std::thread::sleep(Duration::from_millis(2)); } }
    fn told() -> Arc<Told> { let t = Arc::new(Told::default()); *t.now.lock().unwrap() = Around { state: Reach::On, busy: false, ethernet: None, nets: merged(vec![net("Attic", 80, true), net("Barn", 60, true), net("Cafe", 90, false)]) }; t }

    #[test]
    fn an_open_list_is_read_again_and_a_closed_one_leaves_nothing() {
        let t = told();
        let w = list(&t);
        soon("it goes on", || t.news.lock().unwrap().len() > 6);
        { let n = t.news.lock().unwrap(); assert!(n[0].looking && names(&n[0].around.nets) == ["Attic", "Barn", "Cafe"] && !n.last().unwrap().looking); }
        assert_eq!(t.scans.load(SeqCst), 1, "one search");
        w.again();
        soon("a second search", || t.scans.load(SeqCst) == 2);
        assert_eq!((t.opened.load(SeqCst), t.closed.load(SeqCst)), (1, 0));
        drop(w);
        soon("closed", || t.closed.load(SeqCst) == 1);
        let n = t.news.lock().unwrap().len();
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(t.news.lock().unwrap().len(), n, "nothing is read any more");
        // In the middle of a search, and many times.
        t.slow.store(60, SeqCst);
        for i in 0..5 { let w = list(&t); soon("the search", || t.scans.load(SeqCst) == 3 + i); drop(w); }
        soon("all closed", || t.closed.load(SeqCst) == 6);
        assert_eq!(t.opened.load(SeqCst), 6);
        // No service at all.
        let b = t.clone();
        t.news.lock().unwrap().clear();
        let _w = watch_with(|| None::<Fake>, FAST, move |n| b.news.lock().unwrap().push(n)).unwrap();
        soon("told", || *t.news.lock().unwrap() == [News { around: stopped(), ..News::default() }]);
    }

    #[test]
    fn a_known_network_is_joined_with_its_profile_and_nothing_else_is() {
        let t = told();
        let w = list(&t);
        let last = || t.news.lock().unwrap().last().and_then(|n| n.joining.clone());
        let say = |busy, on: &str| { let mut a = t.now.lock().unwrap(); a.busy = busy; for n in &mut a.nets { n.connected = n.name == on; } };
        for unknown in ["Cafe", "Nowhere"] { w.join(unknown); }
        w.join("Attic");
        soon("on its way", || last() == Some(("Attic".into(), false)));
        say(true, "");
        std::thread::sleep(Duration::from_millis(40));
        say(false, "Attic");
        soon("connected", || last().is_none());
        assert_eq!(*t.joined.lock().unwrap(), ["Attic profile"]);
        w.join("Attic"); // it is connected: nothing
        // Windows refuses at once.
        w.join("Barn");
        soon("refused", || last() == Some(("Barn".into(), true)));
        // Windows tried and gave up: known before the time is over. Then: it never even begins.
        say(false, "");
        soon("read", || t.news.lock().unwrap().last().unwrap().around.nets.iter().all(|n| !n.connected));
        w.join("Attic");
        say(true, "");
        soon("on its way", || last() == Some(("Attic".into(), false)));
        std::thread::sleep(Duration::from_millis(40));
        say(false, "");
        let from = Instant::now();
        soon("it failed", || last() == Some(("Attic".into(), true)));
        assert!(from.elapsed() < FAST.patience);
        w.join("Attic");
        soon("again", || last() == Some(("Attic".into(), false)));
        soon("too long", || last() == Some(("Attic".into(), true)));
        assert_eq!(*t.joined.lock().unwrap(), ["Attic profile", "Barn profile", "Attic profile", "Attic profile"]);
        // For the page.
        assert_eq!(join_with(&mut Fake(t.clone()), "Attic"), Ok(()));
        for no in ["Cafe", "Nowhere"] { assert_eq!(join_with(&mut Fake(t.clone()), no), Err(NOT_THERE.into())); }
        assert!(join_with(&mut Fake(t.clone()), "Barn").is_err());
        assert_eq!(t.joined.lock().unwrap().len(), 6);
    }

    /// Only reads, and says only how many: the names belong to the owner of this PC.
    #[test]
    #[ignore = "asks the real adapter"]
    fn the_real_list_is_only_counted() {
        let mut longest = Duration::ZERO;
        let mut clock = |f: &mut dyn FnMut()| { let t = Instant::now(); f(); longest = longest.max(t.elapsed()); };
        let (mut air, mut a, mut raw) = (None, Around::default(), 0);
        clock(&mut || air = Wlan::open());
        let mut air = air.expect("the Wi-Fi service");
        for _ in 0..5 { clock(&mut || a = air.around()); }
        if let Some(i) = air.adapter() { clock(&mut || raw = air.list(&i.InterfaceGuid).map_or(0, |l| l.len())); }
        clock(&mut || drop(std::mem::replace(&mut air, Wlan(HANDLE::default()))));
        println!("{:?}, busy {}, {raw} entries, {} rows, {} known, {} connected, longest call {longest:?}", a.state, a.busy, a.nets.len(), a.nets.iter().filter(|n| n.known).count(), a.nets.iter().filter(|n| n.connected).count());
    }
}
