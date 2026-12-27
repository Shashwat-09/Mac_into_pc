//! What Windows knows about the devices near this PC and its disks. Only read: nothing here pairs, connects or switches anything on.
//!
//! A Bluetooth device is several nodes in the device tree, one for each thing it can do, all with the same container id. One of them
//! tells the charge, another whether it is connected, a third what kind of thing it is.
use crate::run::Slow;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};
use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::{
    CM_Get_DevNode_PropertyW, CM_Get_Device_ID_ListW, CM_Get_Device_ID_List_SizeW, CM_Locate_DevNodeW, CM_GETIDLIST_FILTER_ENUMERATOR,
    CM_GETIDLIST_FILTER_PRESENT, CM_LOCATE_DEVNODE_NORMAL, CR_BUFFER_SMALL, CR_SUCCESS,
};
use windows::Win32::Devices::Properties::{
    DEVPKEY_Device_ClassGuid, DEVPKEY_Device_ContainerId, DEVPKEY_Device_FriendlyName, DEVPROPTYPE, DEVPROP_TYPE_BOOLEAN, DEVPROP_TYPE_BYTE,
    DEVPROP_TYPE_GUID, DEVPROP_TYPE_STRING, DEVPROP_TYPE_UINT32,
};
use windows::Win32::Foundation::DEVPROPKEY;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;

/// `kind`: headphones | mouse | keyboard | phone | pen | gamepad | other.
#[derive(Debug, Clone, PartialEq)]
pub struct Device { pub name: String, pub kind: &'static str, pub percent: u8 }
#[derive(Debug, Clone, PartialEq)]
pub struct Disk { pub name: String, pub path: String, pub free: u64, pub total: u64 }

// ---------- devices with a battery ----------
/// Percent, a byte. Windows fills it for headsets (hands-free) and for LE devices with a battery service.
const CHARGE: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x104EA319_6EE2_4701_BD47_8DDBF425BBE5), pid: 2 };
const CONNECTED: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x83DA6326_97A6_4088_9453_A1923F573B29), pid: 15 };
/// The class of device of Bluetooth. LE has none.
const COD: DEVPROPKEY = DEVPROPKEY { fmtid: GUID::from_u128(0x2BD67D8B_8BEB_48D5_87E0_6CDA3428040A), pid: 10 };
const MICE: GUID = GUID::from_u128(0x4d36e96f_e325_11ce_bfc1_08002be10318);
const KEYBOARDS: GUID = GUID::from_u128(0x4d36e96b_e325_11ce_bfc1_08002be10318);
/// The device tree is asked on a thread of its own, one at a time.
const LIMIT: Duration = Duration::from_millis(1400);

#[derive(Debug, Clone, Default)]
struct Node { id: String, container: Option<GUID>, name: Option<String>, percent: Option<u8>, connected: Option<bool>, cod: u32, class: Option<GUID> }

/// Connected Bluetooth devices that tell their charge, by name. Answers within 1.5 s; when Windows is slower the list is empty.
pub fn connected() -> Vec<Device> {
    type Told = Option<(Instant, Vec<Device>)>;
    static READ: Slow<Told> = Slow::new(|| { let all = devices(&nodes()); Some(Some((Instant::now(), all))) });
    let begun = Instant::now();
    // An older answer says nothing about now.
    READ.wait(READ.start(), begun + LIMIT).filter(|(at, _)| *at >= begun).map(|(_, d)| d).unwrap_or_default()
}

fn devices(nodes: &[Node]) -> Vec<Device> {
    let mut groups: BTreeMap<u128, Vec<&Node>> = BTreeMap::new();
    for n in nodes {
        // Without a container, or in that of the PC itself, nothing says whose it is.
        if let Some(c) = n.container.map(|c| c.to_u128()).filter(|c| !matches!(c, 0 | 0x00000000_0000_0000_FFFF_FFFFFFFFFFFF)) { groups.entry(c).or_default().push(n); }
    }
    let mut out: Vec<Device> = groups.values().filter_map(|g| device(g)).collect();
    out.sort_by_key(|d| d.name.to_lowercase());
    out
}

fn device(nodes: &[&Node]) -> Option<Device> {
    // The node of the whole device: it has the name that the person gave it, the others add what they do.
    let main = || nodes.iter().filter(|n| n.id.contains("\\DEV_"));
    let percent = main().chain(nodes).find_map(|n| n.percent.filter(|p| *p <= 100))?;
    // Paired devices that are away keep all their nodes. Where nothing says so, being there has to do.
    let said: Vec<bool> = nodes.iter().filter_map(|n| n.connected).collect();
    if !said.is_empty() && !said.contains(&true) { return None; }
    let named = |n: &&Node| n.name.as_deref().map(str::trim).filter(|n| !n.is_empty()).map(String::from);
    let name = main().find_map(named).or_else(|| nodes.iter().filter_map(named).min_by_key(|n| n.chars().count())).unwrap_or_else(|| "Bluetooth device".into());
    Some(Device { kind: kind(&name, nodes), name, percent })
}

fn kind(name: &str, nodes: &[&Node]) -> &'static str {
    nodes.iter().find_map(|n| kind_of_class(n.cod)).or_else(|| kind_of_name(name)).or_else(|| {
        // A phone lets others read its address book. Mice often have a keyboard in them for their extra buttons, so they come first.
        let has = |g: GUID| nodes.iter().any(|n| n.class == Some(g));
        if nodes.iter().any(|n| n.id.contains("{0000112F-")) { Some("phone") } else if has(MICE) { Some("mouse") } else if has(KEYBOARDS) { Some("keyboard") } else { None }
    }).unwrap_or("other")
}

/// Bits 8 to 12: the major class, 2 to 7: the minor one.
fn kind_of_class(cod: u32) -> Option<&'static str> {
    let minor = cod >> 2 & 0x3F;
    match cod >> 8 & 0x1F {
        2 => Some("phone"),
        4 if matches!(minor, 1 | 2 | 6) => Some("headphones"),
        5 => match (minor & 0xF, minor >> 4) {
            (1 | 2, _) => Some("gamepad"),
            (5 | 7, _) => Some("pen"),
            (_, 2) => Some("mouse"),
            (_, 1 | 3) => Some("keyboard"),
            _ => None,
        },
        _ => None,
    }
}
fn kind_of_name(name: &str) -> Option<&'static str> {
    const WORDS: [(&str, &[&str]); 6] = [
        ("gamepad", &["controller", "gamepad", "joy-con", "dualsense", "dualshock", "xbox"]),
        ("headphones", &["headphone", "headset", "earphone", "airpods", "buds", "earbud", "wh-1000", "wf-1000", "hands-free"]),
        ("keyboard", &["keyboard", "keys", "keychron"]),
        ("mouse", &["mouse", "trackball", "trackpad", "touchpad", "mx master", "mx anywhere", "mx ergo", "mx vertical"]),
        ("phone", &["iphone", "phone", "galaxy", "pixel", "oneplus", "redmi"]),
        ("pen", &["pen", "pencil", "stylus"]),
    ];
    let name = name.to_lowercase();
    // Short words only on their own, with a number at most: a pen is no "Penelope".
    let hit = |w: &str| if w.len() > 4 { name.contains(w) } else { name.split(|c: char| !c.is_alphanumeric()).any(|n| n.trim_end_matches(|c: char| c.is_ascii_digit()) == w) };
    WORDS.iter().find(|(_, words)| words.iter().any(|w| hit(w))).map(|(kind, _)| *kind)
}

fn nodes() -> Vec<Node> {
    let mut all: Vec<Node> = ["BTHENUM", "BTHLE", "BTHLEDEVICE", "BTHHFENUM"].iter().flat_map(|e| ids(e)).filter_map(|id| node(&id, false)).collect();
    // What a mouse or keyboard over Bluetooth is only shows in its input nodes. They are many, so only when it matters.
    if all.iter().any(|n| n.percent.is_some()) { all.extend(ids("HID").iter().filter_map(|id| node(id, true))); }
    all
}
/// `input`: only mice and keyboards count, and only what they are.
fn node(id: &str, input: bool) -> Option<Node> {
    let mut n = 0;
    if unsafe { CM_Locate_DevNodeW(&mut n, PCWSTR(wide(id).as_ptr()), CM_LOCATE_DEVNODE_NORMAL) } != CR_SUCCESS { return None; }
    let class = guid(n, &DEVPKEY_Device_ClassGuid);
    if input && !matches!(class, Some(MICE | KEYBOARDS)) { return None; }
    let container = guid(n, &DEVPKEY_Device_ContainerId);
    if input { return Some(Node { id: id.into(), container, class, ..Node::default() }); }
    let byte = |key| read(n, key, DEVPROP_TYPE_BYTE).and_then(|b| b.first().copied());
    Some(Node {
        id: id.to_uppercase(),
        container,
        name: read(n, &DEVPKEY_Device_FriendlyName, DEVPROP_TYPE_STRING).map(|b| from_wide(&b.as_chunks().0.iter().map(|c| u16::from_ne_bytes(*c)).collect::<Vec<_>>())),
        percent: byte(&CHARGE),
        connected: read(n, &CONNECTED, DEVPROP_TYPE_BOOLEAN).and_then(|b| b.first().map(|b| *b != 0)),
        cod: read(n, &COD, DEVPROP_TYPE_UINT32).and_then(|b| Some(u32::from_ne_bytes(b.get(..4)?.try_into().ok()?))).unwrap_or(0),
        class,
    })
}
fn guid(n: u32, key: &DEVPROPKEY) -> Option<GUID> {
    let b: [u8; 16] = read(n, key, DEVPROP_TYPE_GUID)?.try_into().ok()?;
    let part = |i: usize| u16::from_ne_bytes([b[i], b[i + 1]]);
    Some(GUID::from_values(u32::from_ne_bytes([b[0], b[1], b[2], b[3]]), part(4), part(6), [b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]]))
}
/// None when the node does not have it, or as something else.
fn read(n: u32, key: &DEVPROPKEY, kind: DEVPROPTYPE) -> Option<Vec<u8>> {
    let mut bytes = vec![0u8; 512];
    for _ in 0..3 {
        let (mut size, mut is) = (bytes.len() as u32, DEVPROPTYPE::default());
        match unsafe { CM_Get_DevNode_PropertyW(n, key, &mut is, Some(bytes.as_mut_ptr()), &mut size, 0) } {
            CR_SUCCESS if is == kind => { bytes.truncate(size as usize); return Some(bytes); }
            CR_BUFFER_SMALL if size as usize > bytes.len() && size < 1 << 20 => bytes.resize(size as usize, 0),
            _ => return None,
        }
    }
    None
}
/// The nodes under one enumerator that are there now. For Bluetooth: also of paired devices that are away.
fn ids(enumerator: &str) -> Vec<String> {
    let (filter, how) = (wide(enumerator), CM_GETIDLIST_FILTER_ENUMERATOR | CM_GETIDLIST_FILTER_PRESENT);
    // Devices may come between the two questions.
    for _ in 0..3 {
        let mut size = 0;
        if unsafe { CM_Get_Device_ID_List_SizeW(&mut size, PCWSTR(filter.as_ptr()), how) } != CR_SUCCESS || size == 0 { return Vec::new(); }
        let mut list = vec![0u16; size as usize + 256];
        match unsafe { CM_Get_Device_ID_ListW(PCWSTR(filter.as_ptr()), &mut list, how) } {
            CR_SUCCESS => return list.split(|c| *c == 0).filter(|s| !s.is_empty()).map(String::from_utf16_lossy).collect(),
            CR_BUFFER_SMALL => {}
            _ => return Vec::new(),
        }
    }
    Vec::new()
}

// ---------- disks ----------
const MOST: usize = 4;

/// The disks that are built in or stay plugged in, the one with Windows first, four at most.
pub fn disks() -> Vec<Disk> {
    let mut dir = [0u16; 300];
    let n = unsafe { GetSystemWindowsDirectoryW(Some(&mut dir)) } as usize;
    let first = dir.first().filter(|_| n > 2).map_or('C', |c| char::from(*c as u8).to_ascii_uppercase());
    real(in_order(unsafe { GetLogicalDrives() }, first).into_iter().filter_map(disk))
}
/// The drive of a cloud program says it is a fixed disk and has the size of the disk it keeps its copies on: that is no other disk. Its
/// free space may be another one, but then it has the file system of a memory card (`true`), which no disk inside a PC has.
fn real(all: impl Iterator<Item = (Disk, bool)>) -> Vec<Disk> {
    let mut out: Vec<Disk> = Vec::new();
    for (d, card) in all { if out.len() < MOST && !out.iter().any(|o| o.total == d.total && (card || o.free.abs_diff(d.free) < 64 << 20)) { out.push(d); } }
    out
}
/// `drives`: a bit for each letter.
fn in_order(drives: u32, first: char) -> Vec<char> {
    let mut all: Vec<char> = ('A'..='Z').enumerate().filter(|(i, _)| drives >> i & 1 == 1).map(|(_, c)| c).collect();
    all.sort_by_key(|c| *c != first);
    all
}
fn disk(letter: char) -> Option<(Disk, bool)> {
    let path = format!("{letter}:\\");
    let root = wide(&path);
    let root = PCWSTR(root.as_ptr());
    if unsafe { GetDriveTypeW(root) } != DRIVE_FIXED { return None; }
    let (mut free, mut total, mut label, mut system) = (0u64, 0u64, [0u16; 261], [0u16; 32]);
    // Fails for a disk that is locked or not formatted: nothing to show then.
    unsafe { GetDiskFreeSpaceExW(root, Some(&mut free), Some(&mut total), None) }.ok().filter(|()| total > 0)?;
    let _ = unsafe { GetVolumeInformationW(root, Some(&mut label), None, None, None, Some(&mut system)) };
    let name = from_wide(&label).trim().to_string();
    Some((Disk { name: if name.is_empty() { "Disk".into() } else { name }, path, free: free.min(total), total }, from_wide(&system).starts_with("FAT")))
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }
fn from_wide(s: &[u16]) -> String { String::from_utf16_lossy(&s[..s.iter().position(|c| *c == 0).unwrap_or(s.len())]) }

#[cfg(test)]
mod tests {
    use super::*;

    fn node(container: u128, id: &str, name: &str) -> Node { Node { id: id.into(), container: Some(GUID::from_u128(container)), name: Some(name.into()), ..Node::default() } }

    #[test]
    fn a_drive_that_only_mirrors_another_one_is_left_out() {
        let d = |letter: char, free: u64, total: u64| (Disk { name: "Disk".into(), path: format!("{letter}:\\"), free, total }, matches!(letter, 'H' | 'I'));
        let all = [d('C', 40 << 30, 500 << 30), d('G', (40 << 30) + (3 << 20), 500 << 30), d('H', 46 << 30, 500 << 30), d('D', 90 << 30, 500 << 30), d('E', 40 << 30, 250 << 30), d('I', 1 << 30, 32 << 30)];
        assert_eq!(real(all.into_iter()).iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), ["C:\\", "D:\\", "E:\\", "I:\\"]);
    }

    #[test]
    fn one_entry_for_each_connected_device_that_tells_its_charge() {
        let nodes = [
            // Headphones: the charge is on their hands-free part, the connection on the whole.
            Node { percent: Some(80), connected: Some(false), ..node(1, "BTHENUM\\{0000111E-0000}\\7", "WH-1000XM4 Hands-Free AG") },
            Node { connected: Some(true), cod: 0x240418, ..node(1, "BTHENUM\\DEV_0011\\7", "WH-1000XM4") },
            node(1, "BTHENUM\\{0000110B-0000}\\7", "WH-1000XM4 Stereo"),
            // Paired, but away: its last charge says nothing.
            Node { percent: Some(100), connected: Some(false), ..node(2, "BTHLE\\DEV_0022\\8", "Old Mouse") },
            // A phone with a name that says nothing, twice in the tree.
            Node { percent: Some(49), connected: Some(true), ..node(3, "BTHLE\\DEV_0033\\9", " Sam ") },
            node(3, "BTHENUM\\{0000112F-0000-1000}\\9", "Phonebook Access Pse Service"),
            // Connected, without a word about its charge, and with one that cannot be.
            Node { connected: Some(true), ..node(4, "BTHLE\\DEV_0044\\1", "Mouse") },
            Node { connected: Some(true), percent: Some(255), ..node(5, "BTHLE\\DEV_0055\\1", "Pen") },
            // Nothing says whether it is connected.
            Node { percent: Some(0), ..node(6, "BTHLE\\DEV_0066\\1", "") },
            Node { class: Some(MICE), name: None, ..node(6, "HID\\X", "") },
            Node { class: Some(KEYBOARDS), name: None, ..node(6, "HID\\Y", "") },
            // Of the PC itself, and of nobody.
            Node { percent: Some(9), ..node(0x00000000_0000_0000_FFFF_FFFFFFFFFFFF, "BTHLE\\DEV_1", "PC") },
            Node { percent: Some(9), container: None, ..node(0, "BTHLE\\DEV_2", "Nobody") },
        ];
        let d = |name: &str, kind, percent| Device { name: name.into(), kind, percent };
        assert_eq!(devices(&nodes), [d("Bluetooth device", "mouse", 0), d("Sam", "phone", 49), d("WH-1000XM4", "headphones", 80)]);
        assert!(devices(&[]).is_empty());
    }

    #[test]
    fn what_kind_of_thing_it_is() {
        for (cod, kind) in [(0x240418, Some("headphones")), (0x240404, Some("headphones")), (0x5A020C, Some("phone")), (0x002540, Some("keyboard")), (0x002580, Some("mouse")), (0x0025C0, Some("keyboard")), (0x002508, Some("gamepad")), (0x00251C, Some("pen")), (0x240414, None), (0x10010C, None), (0, None)] {
            assert_eq!(kind_of_class(cod), kind, "{cod:#x}");
        }
        for (name, kind) in [("Sam's iPhone", Some("phone")), ("MX Master 3S", Some("mouse")), ("Keyboard K380", Some("keyboard")), ("Xbox Wireless Controller", Some("gamepad")), ("Galaxy Buds2 Pro", Some("headphones")), ("Surface Pen", Some("pen")), ("Penelope", None), ("Monkeys", None), ("سام", None), ("", None)] {
            assert_eq!(kind_of_name(name), kind, "{name}");
        }
    }

    #[test]
    fn the_disk_with_windows_comes_first() {
        assert_eq!(in_order(0b11100, 'D'), ['D', 'C', 'E']);
        assert_eq!(in_order(0b100, 'C'), ['C']);
        assert!(in_order(0, 'C').is_empty());
    }

    /// Prints no names: they are the person's own.
    #[test]
    #[ignore = "about this PC"]
    fn this_pc() {
        for n in nodes().iter().filter(|n| n.percent.is_some() || n.connected == Some(true)) {
            println!("node of {}: charge {:?}, connected {:?}, class of device {:#x}, whole {}, container {}", n.id.split('\\').next().unwrap_or(""), n.percent, n.connected, n.cod, n.id.contains("\\DEV_"), n.container.is_some());
        }
        for round in 0..3 {
            let t = Instant::now();
            let all = connected();
            let took = t.elapsed();
            println!("round {round}: {} nodes with a charge in all, {} devices in {took:?}: {:?}", nodes().iter().filter(|n| n.percent.is_some()).count(), all.len(), all.iter().map(|d| (d.kind, d.percent)).collect::<Vec<_>>());
            assert!(took < Duration::from_millis(1500));
        }
        let all = disks();
        for d in &all { println!("disk {} {:.0} of {:.0} GB free, has a name: {}", d.path, d.free as f64 / 1e9, d.total as f64 / 1e9, d.name != "Disk"); }
        assert!((1..=MOST).contains(&all.len()) && all.iter().all(|d| d.free <= d.total));
    }
}
