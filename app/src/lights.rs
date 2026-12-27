//! Red, yellow and green on the windows, while the setting `lights` is on. The drawing is in vt_win::lights.
//! With `caps` programs that draw their own title bar get a title strip for them (vt_win::caps).
use crate::settings;
use crate::state::{self, lock, log, AppState};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};
use vt_win::lights::{Lights, Rest};

/// Something on the desktop that follows a setting. `closed`: Mac_into_pc is closing, and nothing starts it again.
pub(crate) struct Switch<T> { on: Option<T>, closed: bool }
impl<T> Switch<T> {
    pub(crate) const fn new() -> Self { Switch { on: None, closed: false } }
    pub(crate) fn closed(&self) -> bool { self.closed }
    pub(crate) fn on(&self) -> Option<&T> { self.on.as_ref() }
    pub(crate) fn close(&mut self) {
        self.closed = true;
        self.on = None;
    }
    pub(crate) fn set(&mut self, wanted: bool, start: impl FnOnce() -> Result<T, String>) -> Result<(), String> {
        if !wanted || self.closed {
            self.on = None; // dropping them takes them off the screen
        } else if self.on.is_none() {
            self.on = Some(start()?);
        }
        Ok(())
    }
}

/// And whether they have title strips.
static LIGHTS: Mutex<Switch<(Lights, bool)>> = Mutex::new(Switch::new());

/// Never in a safe run: there nothing on the desktop may change.
pub fn start(app: &AppHandle) {
    if app.state::<AppState>().safe { return; }
    let handle = app.clone();
    crate::native::hear(app, "settings-changed", move |_| later(&handle, false));
    let handle = app.clone();
    vt_win::lights::on_rest(move |what| match what {
        Rest::On { hwnd, button } => crate::tile::hover(&handle, hwnd as isize, button),
        Rest::Off => crate::tile::leave(&handle),
    });
    later(app, true);
}

/// Another kind of lights means a new start: what the strips have changed goes back with the old ones.
fn turn<T>(lights: &mut Switch<(T, bool)>, wanted: bool, strips: bool, start: impl FnOnce(bool) -> Result<T, String>) -> Result<(), String> {
    if lights.on.as_ref().is_some_and(|(_, with)| *with != strips) { lights.on = None; }
    lights.set(wanted, || Ok((start(strips)?, strips)))
}

/// What the settings window says about the strips.
#[derive(Debug, PartialEq)]
enum Word { Runs, Idles(&'static str), Refused(String) }
fn word(lights: bool, caps: bool, helper: bool, started: &Result<(), String>) -> Word {
    match started {
        _ if !caps => Word::Runs, // switched off
        _ if !lights => Word::Idles("The title strips need the red, yellow and green buttons."),
        Err(e) => Word::Refused(e.clone()),
        Ok(()) if !helper => Word::Refused("There are no title strips: the safety helper did not start.".into()),
        Ok(()) => Word::Runs,
    }
}

/// Not on the thread that tells: it may be the one of the windows. The setting is read under the lock, so the last
/// change wins whatever the order of the threads.
fn later(app: &AppHandle, first: bool) {
    let app = app.clone();
    crate::background::aside(move || {
        let mut lights = lock(&LIGHTS);
        if first && !lights.closed() { vt_win::caps::restore(); } // what a run that ended badly left behind
        let (wanted, caps) = { let st = app.state::<AppState>(); let s = lock(&st.settings); (s.lights, s.caps) };
        // The strips move windows of others, and that outlives a crash of ours: the helper that takes it back must be there first.
        let helper = wanted && caps && !lights.closed() && state::helper(&app);
        let started = turn(&mut lights, wanted, helper, |strips| vt_win::lights::start_with(None, strips));
        match &started { Ok(()) => settings::runs(&app, &["lights"]), Err(e) => { log(e); settings::refused(&app, &["lights"], e.clone()); } }
        if lights.closed() { return; }
        match word(wanted, caps, helper, &started) {
            Word::Runs => settings::runs(&app, &["caps"]),
            Word::Idles(why) => settings::idles(&app, &["caps"], why),
            Word::Refused(e) => { log(&e); settings::refused(&app, &["caps"], e); }
        }
    });
}

pub fn stop() { lock(&LIGHTS).close(); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_setting_and_stays_off_once_closed() {
        let mut s = Switch::new();
        assert!(s.set(false, || panic!("not wanted")).is_ok() && s.on.is_none());
        assert!(s.set(true, || Ok(1)).is_ok() && s.on == Some(1));
        assert!(s.set(true, || panic!("already on")).is_ok() && s.on == Some(1));
        assert!(s.set(false, || panic!("not wanted")).is_ok() && s.on.is_none());
        assert_eq!(s.set(true, || Err("No.".into())), Err("No.".into()));
        assert!(s.on.is_none());
        assert!(s.set(true, || Ok(2)).is_ok());
        s.close();
        assert!(s.closed() && s.on.is_none());
        assert!(s.set(true, || panic!("closed")).is_ok() && s.on.is_none());
    }

    #[test]
    fn the_strips_can_be_switched_while_the_lights_are_on() {
        let mut s = Switch::new();
        let same = |_: bool| -> Result<i32, String> { panic!("nothing has changed") };
        assert!(turn(&mut s, true, true, |strips| { assert!(strips); Ok(1) }).is_ok() && s.on == Some((1, true)));
        assert!(turn(&mut s, true, true, same).is_ok());
        assert!(turn(&mut s, true, false, |strips| { assert!(!strips); Ok(2) }).is_ok() && s.on == Some((2, false)));
        assert!(turn(&mut s, true, false, same).is_ok());
        assert!(turn(&mut s, false, false, same).is_ok() && s.on.is_none());
        assert!(turn(&mut s, true, true, |_| Err("No.".into())).is_err() && s.on.is_none());
    }

    #[test]
    fn the_settings_window_says_why_there_are_no_strips() {
        let (yes, no) = (Ok(()), Err("No.".to_string()));
        assert_eq!(word(true, true, true, &yes), Word::Runs);
        assert_eq!((word(true, false, false, &yes), word(false, false, false, &yes)), (Word::Runs, Word::Runs));
        assert!(matches!(word(false, true, false, &yes), Word::Idles(_)));
        assert_eq!(word(true, true, true, &no), Word::Refused("No.".into()));
        assert!(matches!(word(true, true, false, &yes), Word::Refused(why) if why.len() < 90 && why.ends_with('.')));
    }
}
