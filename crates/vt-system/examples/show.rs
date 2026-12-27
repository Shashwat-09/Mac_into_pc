//! Prints status() three times, one second apart. Reads only.
use std::time::{Duration, Instant};

fn main() {
    for round in 1..=3 {
        let start = Instant::now();
        let s = vt_system::status();
        let took = start.elapsed();
        println!("--- status {round}: {} ms", took.as_millis());
        println!("battery    {:?}", s.battery);
        let ssid = s.wifi.ssid.as_ref().map(|name| name.chars().take(3).collect::<String>() + "...");
        println!("wifi       available {} on {} ssid {ssid:?} signal {:?}", s.wifi.available, s.wifi.on, s.wifi.signal);
        println!("bluetooth  {:?}", s.bluetooth);
        println!("volume     {:?}", s.volume);
        println!("brightness {:?}  dark {}  awake {}", s.brightness, s.dark_mode, s.keep_awake);
        println!("hardware   {:?}", s.hardware);
        match s.media {
            Some(m) => println!(
                "media      {:?} by {:?} in {} playing {} {}/{} s, art {} characters",
                m.title, m.artist, m.app, m.playing, m.position_s, m.duration_s, m.art.map_or(0, |a| a.len())
            ),
            None => println!("media      none"),
        }
        if round < 3 { std::thread::sleep(Duration::from_secs(1)); }
    }
}
