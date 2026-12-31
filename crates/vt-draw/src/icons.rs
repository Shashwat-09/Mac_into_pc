//! The names of our signs in fonts/Symbols.ttf: the same as in ui/icons.js. `cargo test` compares both.
/// The sign with this name; one without a name of ours is a sheet of paper, as in the pages.
pub fn glyph(name: &str) -> char { code(name).and_then(char::from_u32).unwrap_or('\u{E8A5}') }
/// Wider than the others (1.7 times the size): 0 to 100 percent in tens, with a bolt while charging.
pub fn battery(percent: f32, charging: bool) -> char {
    let n = (percent / 10.).round().clamp(0., 10.) as u32;
    char::from_u32(match (charging, n) { (true, 10) => 0xEA93, (true, 9) => 0xE83E, (true, n) => 0xE85A + n, (false, 10) => 0xE83F, (false, n) => 0xE850 + n }).unwrap_or('\u{E850}')
}
fn code(name: &str) -> Option<u32> {
    Some(match name {
        "wifi" => 0xE701, "bluetooth" => 0xE702, "sun" => 0xE706, "moon" => 0xE708, "volume" => 0xE767, "mute" => 0xE74F, "search" => 0xE721, "settings" => 0xE713, "play" => 0xE768, "pause" => 0xE769,
        "next" => 0xE893, "prev" => 0xE892, "power" => 0xE7E8, "lock" => 0xE72E, "restart" => 0xE777, "signout" => 0xF3B1, "folder" => 0xE8B7, "file" => 0xE8A5, "image" => 0xE91B, "video" => 0xE714,
        "music" => 0xE8D6, "calc" => 0xE8EF, "convert" => 0xE8AB, "globe" => 0xE774, "eye" => 0xE890, "copy" => 0xE8C8, "open" => 0xE8A7, "close" => 0xE8BB, "apps" => 0xE80A, "pin" => 0xE718,
        "unpin" => 0xE77A, "down" => 0xE896, "right" => 0xE76C, "back" => 0xE72B, "crop" => 0xE7A8, "plus" => 0xE710, "star" => 0xE734, "bin" => 0xE74D, "bell" => 0xEA8F, "calendar" => 0xE787,
        "place" => 0xE707, "speaker" => 0xE7F5, "headphones" => 0xE7F6, "up" => 0xE70E, "chevron" => 0xE70D, "more" => 0xE712, "share" => 0xE72D, "text" => 0xE8E9, "chip" => 0xE950, "minimize" => 0xE921,
        "desktop" => 0xE7F4, "tasks" => 0xE9D9, "check" => 0xE73E, "toggles" => 0xE500, "wifi1" => 0xE872, "wifi2" => 0xE873, "wifi3" => 0xE874, "wifioff" => 0xEB5E, "volume0" => 0xE992,
        "volume1" => 0xE993, "volume2" => 0xE994, "sunlow" => 0xEC8A, "display" => 0xE7F8, "keyboard" => 0xE765, "focus" => 0xE501, "clock" => 0xE823, "person" => 0xE77B, "cloud" => 0xE753,
        "download" => 0xEBD3, "home" => 0xE80F, "clear" => 0xE894, "minus" => 0xE738, "zoom" => 0xE502, "sidebar" => 0xE503, "grid" => 0xE504, "list" => 0xEA37, "windows" => 0xE505, "dock" => 0xE506,
        "menubar" => 0xE507, "palette" => 0xE790, "sparkle" => 0xE508, "link" => 0xE71B, "camera" => 0xE722, "message" => 0xE8BD, "mail" => 0xE715, "phone" => 0xE717, "mic" => 0xE720, "memory" => 0xE964,
        "gpu" => 0xE509, "island" => 0xE50A, "hand" => 0xE50B, "gamepad" => 0xE7FC, "briefcase" => 0xE821, "code" => 0xE943, "book" => 0xE82D, "wrench" => 0xE90F, "dollar" => 0xE50C, "network" => 0xE968,
        "info" => 0xE946, "warn" => 0xE7BA, "left" => 0xE76B, "bolt" => 0xE945, "darkmode" => 0xE50D, "cup" => 0xE50E, "ethernet" => 0xE50F, "forward" => 0xE72A, "reload" => 0xE72C, "arrowup" => 0xE74A, "expand" => 0xE740,
        "zoomin" => 0xE8A3, "zoomout" => 0xE71F, "store" => 0xE719, "print" => 0xE749, "save" => 0xE74E, "saveas" => 0xE792, "smile" => 0xE76E, "paste" => 0xE77F, "newwindow" => 0xE78B, "undo" => 0xE7A7,
        "redo" => 0xE7A6, "help" => 0xE897, "columns" => 0xE89F, "selectall" => 0xE8B3, "cut" => 0xE8C6, "newfolder" => 0xE8F4, "leftside" => 0xE90C, "rightside" => 0xE90D, "maximize" => 0xE922,
        "enter" => 0xE751,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_names_are_those_of_the_pages() {
        let js = include_str!("../../../ui/icons.js");
        let list = js.split_once("export const I = {").and_then(|(_, r)| r.split_once("\n};")).map(|(l, _)| l).unwrap();
        let mut n = 0;
        for line in list.lines() {
            for pair in line.split("//").next().unwrap().split(',').filter(|p| p.contains("0x")) {
                let (name, code) = pair.split_once(':').unwrap();
                assert_eq!(super::code(name.trim()), u32::from_str_radix(code.trim().trim_start_matches("0x"), 16).ok(), "{name}");
                n += 1;
            }
        }
        assert!(n > 100);
        assert_eq!((super::glyph("no such sign"), super::battery(100., false), super::battery(0., true), super::battery(94., true)), ('\u{E8A5}', '\u{E83F}', '\u{E85A}', '\u{E83E}'));
    }
}
