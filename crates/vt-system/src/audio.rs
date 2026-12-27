use crate::run::{apartment, say, Slow, Switch};
use windows::core::Result;
use windows::Win32::Devices::FunctionDiscovery::PKEY_Device_FriendlyName;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eMultimedia, eRender, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL, STGM_READ};

pub(crate) static VOLUME: Slow<Option<crate::Volume>> = Slow::new(|| Some(read()));
static LEVEL: Switch = Switch::latest();
static MUTE: Switch = Switch::latest();

/// The sound output Windows uses now. Call it with an `apartment()` alive.
fn output() -> Result<(IMMDevice, IAudioEndpointVolume)> {
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(eRender, eMultimedia)?;
        let volume = device.Activate(CLSCTX_ALL, None)?;
        Ok((device, volume))
    }
}

fn name(device: &IMMDevice) -> Result<String> {
    // PROPVARIANT clears itself when dropped.
    unsafe { Ok(device.OpenPropertyStore(STGM_READ)?.GetValue(&PKEY_Device_FriendlyName)?.to_string()) }
}

fn percent(scalar: f32) -> u8 { (scalar.clamp(0.0, 1.0) * 100.0).round() as u8 }

/// `on`: only when this is still the output, by its name; "" is any. A change can wait for a long time, and what was meant for the
/// speakers must not reach headphones that were put on meanwhile.
fn change(on: &str, apply: impl FnOnce(&IAudioEndpointVolume) -> Result<()>) -> std::result::Result<(), String> {
    let _com = apartment();
    let (device, volume) = output().map_err(|_| "No sound output was found.".to_string())?;
    if !meant(on, name(&device).ok().as_deref()) { return Err("The sound output has changed.".into()); }
    apply(&volume).map_err(|e| say(&e))
}

/// An output that does not say its name is taken.
fn meant(on: &str, now: Option<&str>) -> bool { on.is_empty() || now.is_none_or(|n| n.is_empty() || n == on) }

/// None when no sound output is connected. Waits at most 300 ms, else the last known value.
pub fn get() -> Option<crate::Volume> { VOLUME.get() }

fn read() -> Option<crate::Volume> {
    let _com = apartment();
    let (device, volume) = output().ok()?;
    let level = percent(unsafe { volume.GetMasterVolumeLevelScalar() }.ok()?);
    let muted = unsafe { volume.GetMute() }.ok()?.as_bool();
    Some(crate::Volume { level, muted, device: name(&device).unwrap_or_default() })
}

/// 0-100; more counts as 100. Does not touch mute. Answers within 300 ms with the result of this change, or Ok when
/// it is still waiting or running; of the changes waiting behind a slow one only the newest is made.
pub fn set_level(level: u8) -> std::result::Result<(), String> { set_level_on("", level) }

/// Only while `device`, as in `Volume`, is the output.
pub fn set_level_on(device: &str, level: u8) -> std::result::Result<(), String> {
    let on = device.to_string();
    let level = level.min(100);
    LEVEL.run(move || {
        change(&on, |volume| unsafe { volume.SetMasterVolumeLevelScalar(f32::from(level) / 100.0, std::ptr::null()) })?;
        VOLUME.changed(|v| if let Some(v) = v { v.level = level });
        Ok(())
    })
}

/// Same timing as `set_level`.
pub fn set_muted(muted: bool) -> std::result::Result<(), String> { set_muted_on("", muted) }

pub fn set_muted_on(device: &str, muted: bool) -> std::result::Result<(), String> {
    let on = device.to_string();
    MUTE.run(move || {
        change(&on, |volume| unsafe { volume.SetMute(muted, std::ptr::null()) })?;
        VOLUME.changed(|v| if let Some(v) = v { v.muted = muted });
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scalar_to_percent() {
        assert_eq!((percent(0.0), percent(0.436), percent(1.0), percent(1.5), percent(-1.0)), (0, 44, 100, 100, 0));
        for level in 0..=100u8 { assert_eq!(percent(f32::from(level) / 100.0), level); }
    }

    #[test]
    fn a_change_is_only_for_the_output_it_was_meant_for() {
        assert!(meant("", Some("Headphones")) && meant("Speakers", Some("Speakers")));
        assert!(meant("Speakers", None) && meant("Speakers", Some("")), "no name to compare");
        assert!(!meant("Speakers", Some("Headphones")));
        // The real output, and nothing is written: the name is no output of this computer.
        let Some(before) = raw() else { return };
        // Not through `set_level_on`: that answers Ok after 300 ms when the computer is busy, and goes on by itself.
        assert_eq!(change("an output that is not there", |_| panic!("changed")), Err("The sound output has changed.".into()));
        assert_eq!(raw(), Some(before));
    }

    /// Exactly what Windows has now, not rounded.
    fn raw() -> Option<(f32, bool)> {
        let _com = apartment();
        let (_device, volume) = output().ok()?;
        unsafe { Some((volume.GetMasterVolumeLevelScalar().ok()?, volume.GetMute().ok()?.as_bool())) }
    }

    /// Only ever writes back what was just read, and the level only when it is a whole percentage: `set_level` rounds.
    #[test]
    fn writing_the_current_values_keeps_them() {
        let (Some(shown), Some(before)) = (get(), raw()) else { return };
        assert!(shown.level <= 100 && !shown.device.is_empty());
        let level = percent(before.0);
        if before.0 == f32::from(level) / 100.0 { assert_eq!(set_level(level), Ok(())); }
        assert_eq!(set_muted(before.1), Ok(()));
        assert_eq!(raw(), Some(before));
    }
}
