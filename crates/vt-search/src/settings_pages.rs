//! Windows settings pages. Every URI is in Microsoft's list of ms-settings URIs and in SystemSettings.dll of Windows 11.
use crate::rank::{Best, Needle, ALL_WORDS, SETTING_BONUS, WORD_START};
use crate::{Hit, Kind};

/// (title, other words people type, URI)
pub const PAGES: &[(&str, &str, &str)] = &[
    ("Display", "screen, monitor, resolution, brightness, scale, hdr, refresh rate, second screen", "ms-settings:display"),
    ("Night light", "blue light, warm colours, warm colors, eye comfort", "ms-settings:nightlight"),
    ("Sound", "audio, volume, speaker, headphones, output device, input device", "ms-settings:sound"),
    ("Volume mixer", "app volume, sound per app", "ms-settings:apps-volume"),
    ("Notifications", "alerts, banners, do not disturb", "ms-settings:notifications"),
    ("Focus", "focus assist, quiet hours, do not disturb, concentrate", "ms-settings:quiethours"),
    ("Power and battery", "sleep, screen timeout, battery saver, energy, power mode, hibernate", "ms-settings:powersleep"),
    ("Storage", "disk space, free up space, storage sense, clean up, temporary files, drive", "ms-settings:storagesense"),
    ("Multitasking", "snap windows, virtual desktops, alt tab", "ms-settings:multitasking"),
    ("Clipboard", "copy paste, clipboard history", "ms-settings:clipboard"),
    ("Remote Desktop", "rdp, remote access", "ms-settings:remotedesktop"),
    ("Projecting to this PC", "cast, miracast, wireless display", "ms-settings:project"),
    ("About this PC", "device name, rename pc, system information, specs, ram, processor, windows version", "ms-settings:about"),
    ("Activation", "product key, licence, license", "ms-settings:activation"),
    ("Recovery", "reset this pc, go back, advanced startup, safe mode", "ms-settings:recovery"),
    ("Troubleshoot", "fix problems, troubleshooter", "ms-settings:troubleshoot"),
    ("For developers", "developer mode, sideload, terminal", "ms-settings:developers"),
    ("Bluetooth and devices", "pair, wireless headphones, connected devices", "ms-settings:bluetooth"),
    ("Printers and scanners", "add printer, print queue, scanner", "ms-settings:printers"),
    ("Mouse", "pointer speed, scroll wheel, cursor speed, primary button", "ms-settings:mousetouchpad"),
    ("Touchpad", "gestures, trackpad, scroll direction, tap", "ms-settings:devices-touchpad"),
    ("Pen and Windows Ink", "stylus, handwriting", "ms-settings:pen"),
    ("AutoPlay", "usb stick, memory card, removable drive", "ms-settings:autoplay"),
    ("Cameras", "webcam", "ms-settings:camera"),
    ("Wi-Fi", "wifi, wireless, internet, network", "ms-settings:network-wifi"),
    ("Ethernet", "wired, lan, network cable, dns, ip address", "ms-settings:network-ethernet"),
    ("VPN", "private network, tunnel", "ms-settings:network-vpn"),
    ("Mobile hotspot", "share internet, tethering", "ms-settings:network-mobilehotspot"),
    ("Airplane mode", "flight mode, aeroplane mode", "ms-settings:network-airplanemode"),
    ("Proxy", "proxy server", "ms-settings:network-proxy"),
    ("Network and internet", "data usage, connection status", "ms-settings:network-status"),
    ("Personalisation", "personalization, customise, customize, appearance", "ms-settings:personalization"),
    ("Background", "wallpaper, desktop picture, slideshow", "ms-settings:personalization-background"),
    ("Colours", "colors, dark mode, light mode, accent colour, accent color, transparency", "ms-settings:personalization-colors"),
    ("Themes", "desktop icons, theme", "ms-settings:themes"),
    ("Lock screen", "screen saver, lock picture", "ms-settings:lockscreen"),
    ("Start", "start menu, recommended", "ms-settings:personalization-start"),
    ("Taskbar", "task bar, system tray, tray icons, widgets", "ms-settings:taskbar"),
    ("Fonts", "typeface, install font", "ms-settings:fonts"),
    ("Installed apps", "apps and features, uninstall, remove program, add or remove programs", "ms-settings:appsfeatures"),
    ("Default apps", "default browser, open with, file types", "ms-settings:defaultapps"),
    ("Startup apps", "autostart, run at startup, start with windows", "ms-settings:startupapps"),
    ("Optional features", "windows features, openssh", "ms-settings:optionalfeatures"),
    ("Your info", "account picture, microsoft account, accounts, profile", "ms-settings:yourinfo"),
    ("Sign-in options", "password, pin, windows hello, fingerprint, face, security key, login", "ms-settings:signinoptions"),
    ("Email and accounts", "add account, mail account, work account", "ms-settings:emailandaccounts"),
    ("Other users", "family, add user, guest", "ms-settings:otherusers"),
    ("Date and time", "clock, time zone, timezone, calendar", "ms-settings:dateandtime"),
    ("Language and region", "keyboard layout, input language, display language, country", "ms-settings:regionlanguage"),
    ("Typing", "autocorrect, spelling, text suggestions, touch keyboard", "ms-settings:typing"),
    ("Game Mode", "gaming, games, fps", "ms-settings:gaming-gamemode"),
    ("Text size", "accessibility, bigger text, font size, larger text", "ms-settings:easeofaccess-display"),
    ("Magnifier", "zoom, accessibility, enlarge", "ms-settings:easeofaccess-magnifier"),
    ("Contrast themes", "high contrast, accessibility", "ms-settings:easeofaccess-highcontrast"),
    ("Mouse pointer and touch", "cursor size, pointer colour, pointer color, accessibility", "ms-settings:easeofaccess-mousepointer"),
    ("Narrator", "screen reader, accessibility", "ms-settings:easeofaccess-narrator"),
    ("Accessibility keyboard", "sticky keys, on-screen keyboard, filter keys", "ms-settings:easeofaccess-keyboard"),
    ("Privacy", "permissions, tracking, advertising id", "ms-settings:privacy"),
    ("Camera privacy", "camera access, webcam permission", "ms-settings:privacy-webcam"),
    ("Microphone privacy", "microphone access, mic permission", "ms-settings:privacy-microphone"),
    ("Location privacy", "location access, gps", "ms-settings:privacy-location"),
    ("Windows Security", "antivirus, defender, firewall, virus", "ms-settings:windowsdefender"),
    ("Find my device", "lost laptop, locate", "ms-settings:findmydevice"),
    ("Windows Update", "check for updates, update history, patch", "ms-settings:windowsupdate"),
];

/// Title matches rank like any name; the other words count as a match from the start of a word.
fn quality(needle: &Needle, title: &str, words: &str) -> f32 {
    let title = title.to_lowercase();
    let by_title = needle.quality(&title);
    if by_title > 0.0 {
        return by_title;
    }
    if needle.text.chars().count() < 2 {
        return 0.0;
    }
    if words.split(", ").any(|w| w.starts_with(&needle.text)) {
        return WORD_START - 10.0;
    }
    let all: Vec<&str> = title.split(' ').chain(words.split([',', ' '])).collect();
    if needle.words.iter().all(|typed| all.iter().any(|w| w.starts_with(typed.as_str()))) {
        return ALL_WORDS;
    }
    0.0
}

pub(crate) fn search(needle: &Needle, max: usize) -> Vec<Hit> {
    let mut best = Best::new(max);
    for page in PAGES {
        let quality = quality(needle, page.0, page.1);
        if quality > 0.0 {
            best.add(quality + SETTING_BONUS + 5.0 * needle.closeness(page.0), page);
        }
    }
    let hit = |(score, page): (f32, &(&str, &str, &str))| Hit {
        kind: Kind::Setting, title: page.0.into(), subtitle: "Windows settings".into(), target: page.2.into(), score, modified: None, size: None,
    };
    best.items.into_iter().map(hit).collect()
}
