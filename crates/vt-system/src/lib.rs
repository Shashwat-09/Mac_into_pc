//! Control Center backend: status and switches. No function here may block longer than ~300 ms.
use serde::{Deserialize, Serialize};

pub mod audio;
pub mod devices;
pub mod display;
pub mod hello;
pub mod idle;
pub mod media;
pub mod mixer;
pub mod network;
pub mod power;
mod run;
pub mod usage;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Battery { pub percent: u8, pub charging: bool, pub minutes_left: Option<u32> }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Wifi { pub available: bool, pub on: bool, pub ssid: Option<String>, pub signal: Option<u8> }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Bluetooth { pub available: bool, pub on: bool }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Volume { pub level: u8, pub muted: bool, pub device: String }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Hardware { pub cpu: u8, pub mem_percent: u8, pub mem_used_gb: f32, pub mem_total_gb: f32 }
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Media {
    pub title: String, pub artist: String, pub app: String, pub playing: bool,
    pub position_s: u32, pub duration_s: u32,
    /// data:image/...;base64 cover, when the player offers one under 1 MB.
    pub art: Option<String>,
}
/// `None` means this PC does not have it (desktop without battery, monitor without brightness control...).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct Status {
    pub battery: Option<Battery>, pub wifi: Wifi, pub bluetooth: Bluetooth, pub volume: Option<Volume>,
    pub brightness: Option<u8>, pub dark_mode: bool, pub keep_awake: bool, pub hardware: Hardware, pub media: Option<Media>,
    /// Whether a network cable is connected.
    pub ethernet: Option<bool>,
}
/// Everything at once. A part that fails comes back as its default/None, never an error.
pub fn status() -> Status {
    gather(&Parts {
        wifi: &network::WIFI, bluetooth: &network::BLUETOOTH, volume: &audio::VOLUME, brightness: &display::BRIGHTNESS, media: &media::PLAYING,
    })
}

/// The parts that ask other processes (services, players), each read on its own thread with the last known value as fallback.
struct Parts {
    wifi: &'static run::Slow<Wifi>,
    bluetooth: &'static run::Slow<Bluetooth>,
    volume: &'static run::Slow<Option<Volume>>,
    brightness: &'static run::Slow<Option<u8>>,
    media: &'static run::Slow<Option<Media>>,
}

fn gather(parts: &Parts) -> Status {
    // The slow parts run side by side and share one deadline; the local parts take well under a millisecond meanwhile.
    let deadline = std::time::Instant::now() + run::LIMIT - std::time::Duration::from_millis(20);
    let (wifi, bluetooth, volume) = (parts.wifi.start(), parts.bluetooth.start(), parts.volume.start());
    let (brightness, media) = (parts.brightness.start(), parts.media.start());
    Status {
        battery: power::battery(),
        dark_mode: display::dark_mode(),
        keep_awake: power::keep_awake(),
        hardware: power::hardware(),
        ethernet: network::ethernet(),
        wifi: parts.wifi.wait(wifi, deadline),
        bluetooth: parts.bluetooth.wait(bluetooth, deadline),
        volume: parts.volume.wait(volume, deadline),
        brightness: parts.brightness.wait(brightness, deadline),
        media: parts.media.wait(media, deadline),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn check(s: &Status) {
        if let Some(b) = &s.battery { assert!(b.percent <= 100); }
        if let Some(v) = &s.volume { assert!(v.level <= 100); }
        assert!(s.brightness.is_none_or(|b| b <= 100));
        assert!(s.wifi.signal.is_none_or(|n| n <= 100));
        assert!(s.wifi.available || !s.wifi.on);
        assert!(s.wifi.on || (s.wifi.ssid.is_none() && s.wifi.signal.is_none()));
        assert!(s.bluetooth.available || !s.bluetooth.on);
        let h = &s.hardware;
        assert!(h.cpu <= 100 && h.mem_percent <= 100);
        assert!(h.mem_total_gb > 0.5 && h.mem_used_gb > 0.1 && h.mem_used_gb <= h.mem_total_gb);
        if let Some(m) = &s.media {
            assert!(!(m.title.is_empty() && m.artist.is_empty()));
            assert!(m.duration_s == 0 || m.position_s <= m.duration_s);
            assert!(m.art.as_ref().is_none_or(|a| a.starts_with("data:image/")));
        }
    }

    #[test]
    fn status_twice_is_sane_and_quick() {
        for _ in 0..2 {
            let start = Instant::now();
            let s = status();
            let took = start.elapsed();
            check(&s);
            assert!(took < Duration::from_millis(400), "{took:?}");
            std::thread::sleep(Duration::from_millis(900));
        }
    }

    /// Every outside part hangs: status() still answers in time, with one reader thread per part in all.
    #[test]
    fn status_with_hung_parts_is_quick_and_costs_one_thread_each() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static READS: AtomicU32 = AtomicU32::new(0);
        fn hung<T>() -> Option<T> {
            READS.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_secs(20));
            None
        }
        static WIFI: run::Slow<Wifi> = run::Slow::new(hung::<Wifi>);
        static BLUETOOTH: run::Slow<Bluetooth> = run::Slow::new(hung::<Bluetooth>);
        static VOLUME: run::Slow<Option<Volume>> = run::Slow::new(hung::<Option<Volume>>);
        static BRIGHTNESS: run::Slow<Option<u8>> = run::Slow::new(hung::<Option<u8>>);
        static MEDIA: run::Slow<Option<Media>> = run::Slow::new(hung::<Option<Media>>);
        let parts = Parts { wifi: &WIFI, bluetooth: &BLUETOOTH, volume: &VOLUME, brightness: &BRIGHTNESS, media: &MEDIA };
        for _ in 0..5 {
            let start = Instant::now();
            let s = gather(&parts);
            assert!(start.elapsed() < Duration::from_millis(400), "{:?}", start.elapsed());
            assert_eq!((s.wifi, s.bluetooth, s.volume, s.brightness, s.media), Default::default());
        }
        assert_eq!(READS.load(Ordering::SeqCst), 5);
    }

    /// The field names are the contract with the UI.
    #[test]
    fn status_as_json() {
        let json = serde_json::to_value(Status::default()).unwrap_or_default();
        for key in ["battery", "wifi", "bluetooth", "volume", "brightness", "dark_mode", "keep_awake", "hardware", "media", "ethernet"] {
            assert!(json.get(key).is_some(), "{key}");
        }
    }
}
