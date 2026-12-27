//! Switches: "dark mode", "turn off wifi", "mute". The hit only names the change; the app makes it.
use crate::{Hit, Kind, State, ANSWER, WORD};

/// (name for set_control, title to switch on, title to switch off)
type Switch = (&'static str, &'static str, &'static str);
const DARK: Switch = ("dark", "Turn dark mode on", "Turn dark mode off");
const AWAKE: Switch = ("awake", "Turn keep awake on", "Turn keep awake off");
const MUTED: Switch = ("muted", "Mute the sound", "Unmute the sound");
const WIFI: Switch = ("wifi", "Turn Wi-Fi on", "Turn Wi-Fi off");
/// Only on: nothing in the search signs in.
const LOCK: Switch = ("lock", "Lock Screen", "");
const BLUETOOTH: Switch = ("bluetooth", "Turn Bluetooth on", "Turn Bluetooth off");

/// (typed, switch, what "on" means for it, enough without "on" or "turn off")
const NAMES: &[(&str, Switch, bool, bool)] = &[
    ("dark mode", DARK, true, true),
    ("dark theme", DARK, true, true),
    ("dark", DARK, true, false),
    ("light mode", DARK, false, false),
    ("light theme", DARK, false, false),
    ("keep awake", AWAKE, true, true),
    ("stay awake", AWAKE, true, true),
    ("awake", AWAKE, true, false),
    ("mute", MUTED, true, false),
    ("sound", MUTED, false, false),
    ("wifi", WIFI, true, true),
    ("wi-fi", WIFI, true, true),
    ("wi fi", WIFI, true, true),
    ("bluetooth", BLUETOOTH, true, true),
];

fn hit((name, on, off): Switch, to: bool, score: f32) -> Hit {
    Hit {
        kind: Kind::Toggle,
        title: if to { on } else { off }.into(),
        subtitle: "Mac_into_pc".into(),
        target: format!("{name}={to}"),
        score,
        modified: None, size: None,
    }
}

pub(crate) fn hits(q: &str, state: State) -> Vec<Hit> {
    if q.len() > 40 {
        return Vec::new();
    }
    let text = q.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ");
    // One word each: these say what to do, but are also names of things.
    match text.as_str() {
        "mute" => return vec![hit(MUTED, true, WORD)],
        "unmute" => return vec![hit(MUTED, false, WORD)],
        "lock" | "lock screen" | "lock the screen" | "lock pc" | "lock the pc" => return vec![hit(LOCK, true, WORD)],
        "light mode" | "light theme" => return vec![hit(DARK, false, WORD)],
        _ => {}
    }
    let (name, to) = direction(&text);
    let Some(&(_, switch, on, alone)) = NAMES.iter().find(|n| n.0 == name) else { return Vec::new() };
    if let Some(to) = to {
        return vec![hit(switch, to == on, ANSWER)];
    }
    if !alone {
        return Vec::new();
    }
    let known = match switch.0 {
        "dark" => state.dark,
        "awake" => state.awake,
        "wifi" => state.wifi,
        "bluetooth" => state.bluetooth,
        _ => state.muted,
    };
    match known {
        Some(now) => vec![hit(switch, !now, WORD)],
        None => vec![hit(switch, true, WORD), hit(switch, false, WORD)],
    }
}

/// "turn off wifi", "turn wifi off", "wifi off", "disable wifi": the name, and on or off.
fn direction(text: &str) -> (&str, Option<bool>) {
    for (word, to) in [("turn on ", true), ("turn off ", false), ("switch on ", true), ("switch off ", false), ("enable ", true), ("disable ", false)] {
        if let Some(name) = text.strip_prefix(word) {
            return (name, Some(to));
        }
    }
    let rest = text.strip_prefix("turn ").or_else(|| text.strip_prefix("switch ")).unwrap_or(text);
    for (word, to) in [(" on", true), (" off", false)] {
        if let Some(name) = rest.strip_suffix(word) {
            return (name, Some(to));
        }
    }
    (text, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(q: &str, state: State) -> Vec<(String, String)> {
        hits(q, state).into_iter().map(|h| (h.title, h.target)).collect()
    }

    #[test]
    fn commands_and_names() {
        let one = |title: &str, target: &str| vec![(title.to_string(), target.to_string())];
        let state = State { dark: Some(true), awake: Some(false), muted: Some(false), wifi: Some(true), bluetooth: Some(false) };
        for (q, title, target) in [
            ("dark mode", "Turn dark mode off", "dark=false"),
            ("Dark  Mode on", "Turn dark mode on", "dark=true"),
            ("light mode", "Turn dark mode off", "dark=false"),
            ("turn on light mode", "Turn dark mode off", "dark=false"),
            ("turn off wifi", "Turn Wi-Fi off", "wifi=false"),
            ("turn wi-fi off", "Turn Wi-Fi off", "wifi=false"),
            ("enable wifi", "Turn Wi-Fi on", "wifi=true"),
            ("wifi", "Turn Wi-Fi off", "wifi=false"),
            ("mute", "Mute the sound", "muted=true"),
            ("unmute", "Unmute the sound", "muted=false"),
            ("mute off", "Unmute the sound", "muted=false"),
            ("Lock screen", "Lock Screen", "lock=true"),
            ("lock", "Lock Screen", "lock=true"),
            ("turn off sound", "Mute the sound", "muted=true"),
            ("bluetooth", "Turn Bluetooth on", "bluetooth=true"),
            ("keep awake", "Turn keep awake on", "awake=true"),
            ("keep awake off", "Turn keep awake off", "awake=false"),
        ] {
            assert_eq!(shown(q, state), one(title, target), "{q}");
        }
        assert!(hits("dark mode", state).iter().all(|h| h.subtitle == "Mac_into_pc" && h.kind == Kind::Toggle));
        assert_eq!(shown("dark mode", State { dark: Some(false), ..state }), one("Turn dark mode on", "dark=true"));
        for (q, on, off) in [
            ("dark mode", "Turn dark mode on", "Turn dark mode off"), ("bluetooth", "Turn Bluetooth on", "Turn Bluetooth off"),
            ("wifi", "Turn Wi-Fi on", "Turn Wi-Fi off"), ("keep awake", "Turn keep awake on", "Turn keep awake off"),
        ] {
            let both: Vec<String> = hits(q, State::default()).into_iter().map(|h| h.title).collect();
            assert_eq!(both, [on, off], "{q}");
        }
        for q in ["", "on", "turn on", "turn", "dark", "sound", "turn on the oven", "bluetooth audio", "darkmode.png", "turn off", "lock off", "turn off lock screen", "locker"] {
            assert_eq!(shown(q, State::default()), [], "{q}");
        }
    }
}
