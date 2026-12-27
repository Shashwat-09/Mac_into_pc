//! Keeps the weather of the place the user picked. Without a place nothing is asked of the internet.
use crate::{background::guard, commands::run, state::{lock, AppState}};
use std::{sync::{mpsc::channel, Mutex}, time::{Duration, Instant}};
use tauri::{AppHandle, Emitter, Manager};
use vt_search::weather::{Place, Weather};

/// What the pages get.
static KEPT: Mutex<Option<Weather>> = Mutex::new(None);

const EVERY: Duration = Duration::from_secs(30 * 60);
/// After a change of place: time to pick another one.
const SETTLE: Duration = Duration::from_secs(10);
/// Minutes until the next try after the first, second ... failure in a row.
const AGAIN: [u64; 4] = [2, 5, 15, 30];
/// The PC may sleep while we wait, so look at the clock now and then.
const LOOK: Duration = Duration::from_secs(60);

enum News { Settings, Answer(Box<(Place, Result<Weather, String>)>) }

/// When to ask, and what is known.
#[derive(Default)]
struct Keeper {
    place: Option<Place>,
    fahrenheit: bool,
    kept: Option<Weather>,
    fails: usize,
    due: Option<Instant>,
    /// A request is under way: never two at a time.
    asking: bool,
}

impl Keeper {
    /// True when there is something new to show.
    fn settings(&mut self, place: Option<Place>, fahrenheit: bool, now: Instant, wait: Duration) -> bool {
        let moved = self.place != place;
        let changed = moved || self.fahrenheit != fahrenheit;
        self.fahrenheit = fahrenheit;
        if moved {
            self.due = place.is_some().then_some(now + wait);
            (self.place, self.kept, self.fails) = (place, None, 0);
        }
        changed
    }

    /// The place to ask for now. The only way to a request, and there is none without a place.
    fn ask(&mut self, now: Instant) -> Option<Place> {
        let place = self.place.clone()?;
        if self.asking || self.due.is_none_or(|d| d > now) { return None; }
        self.asking = true;
        Some(place)
    }

    /// How long nothing can happen but news. None: for ever, there is no place.
    fn rest(&self, now: Instant) -> Option<Duration> {
        self.place.as_ref()?;
        let left = self.due.filter(|_| !self.asking).map_or(LOOK, |d| d.saturating_duration_since(now));
        Some(left.min(LOOK))
    }

    /// True when there is something new to show. An answer for a place that is no longer chosen is dropped.
    fn answer(&mut self, place: &Place, answer: Option<Weather>, now: Instant) -> bool {
        self.asking = false;
        if self.place.as_ref() != Some(place) { return false; }
        let Some(new) = answer else {
            self.due = Some(now + Duration::from_secs(60 * AGAIN[self.fails.min(AGAIN.len() - 1)]));
            self.fails += 1;
            return false; // the last answer stays
        };
        (self.fails, self.due) = (0, Some(now + EVERY));
        let changed = self.kept.as_ref() != Some(&new);
        self.kept = Some(new);
        changed
    }
}

pub fn start(app: &AppHandle) {
    let (tx, rx) = channel();
    let changed = tx.clone();
    crate::native::hear(app, "settings-changed", move |_| { let _ = changed.send(News::Settings); });
    let app = app.clone();
    // Requests run on threads of their own: this one always hears at once that the place is gone, and nobody waits for it on quitting.
    crate::background::aside(move || {
        let chosen = || {
            let st = app.state::<AppState>();
            let s = lock(&st.settings);
            (s.weather_place.clone(), s.fahrenheit)
        };
        let mut keeper = Keeper::default();
        let (place, fahrenheit) = chosen();
        if keeper.settings(place, fahrenheit, Instant::now(), Duration::ZERO) { show(&app, &keeper); }
        loop {
            if let Some(place) = keeper.ask(Instant::now()) {
                let (tx, own, of) = (tx.clone(), tx.clone(), place.clone());
                let asks = crate::background::aside(move || {
                    let answer = guard(|| vt_search::weather::fetch(&place)).unwrap_or_else(|| Err("The weather request broke off.".into()));
                    let _ = tx.send(News::Answer(Box::new((place, answer))));
                });
                if !asks { let _ = own.send(News::Answer(Box::new((of, Err("There is no thread to ask for the weather.".into()))))); }
            }
            let news = match keeper.rest(Instant::now()) {
                Some(time) => rx.recv_timeout(time).ok(),
                None => rx.recv().ok(),
            };
            let new = match news {
                Some(News::Settings) => {
                    let (place, fahrenheit) = chosen();
                    keeper.settings(place, fahrenheit, Instant::now(), SETTLE)
                }
                Some(News::Answer(news)) => {
                    let (place, answer) = *news;
                    if let Err(e) = &answer { crate::state::log(e); }
                    keeper.answer(&place, answer.ok(), Instant::now())
                }
                None => false,
            };
            if new { show(&app, &keeper); }
        }
    });
}

fn show(app: &AppHandle, keeper: &Keeper) {
    lock(&KEPT).clone_from(&keeper.kept);
    let waiting = || keeper.place.clone().map(|place| Weather { place, ..Weather::default() });
    app.state::<AppState>().engine.set_weather(keeper.kept.clone().or_else(waiting), keeper.fahrenheit);
    let _ = app.emit("weather-changed", &keeper.kept);
}

#[tauri::command]
pub async fn weather_now(app: AppHandle) -> Result<Option<Weather>, String> {
    run(move || {
        let place = lock(&app.state::<AppState>().settings).weather_place.clone();
        Ok(lock(&KEPT).clone().filter(|w| Some(&w.place) == place.as_ref()))
    })
    .await
}

/// The names typed while choosing a place. Only on the user's typing.
#[tauri::command]
pub async fn weather_find(q: String) -> Result<Vec<Place>, String> {
    run(move || {
        if q.trim().chars().count() < 2 { return Ok(Vec::new()); }
        vt_search::weather::find(&q)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place(name: &str) -> Place { Place { name: name.into(), ..Place::default() } }
    fn reading(name: &str, temp: f32) -> Weather { Weather { place: place(name), at: 1, temp, ..Weather::default() } }
    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn nothing_is_asked_without_a_place() {
        let now = Instant::now();
        let mut k = Keeper::default();
        assert!(!k.settings(None, false, now, Duration::ZERO));
        assert_eq!((k.ask(now + 1000 * MINUTE), k.rest(now)), (None, None));
        k.settings(Some(place("Rajkot")), false, now, Duration::ZERO);
        assert!(k.settings(None, false, now, SETTLE));
        assert_eq!(k.ask(now + 1000 * MINUTE), None, "removed");
    }

    #[test]
    fn asks_at_start_then_every_half_hour_and_sooner_after_failures() {
        let mut now = Instant::now();
        let mut k = Keeper::default();
        let rajkot = place("Rajkot");
        k.settings(Some(rajkot.clone()), false, now, Duration::ZERO);
        assert_eq!(k.ask(now), Some(rajkot.clone()));
        assert_eq!(k.ask(now), None, "one at a time");
        assert!(k.answer(&rajkot, Some(reading("Rajkot", 21.0)), now));
        for minutes in [30, 2, 5, 15, 30, 30] {
            assert_eq!(k.ask(now + minutes * MINUTE - Duration::from_secs(1)), None, "{minutes}");
            now += minutes * MINUTE;
            assert_eq!(k.ask(now), Some(rajkot.clone()), "{minutes}");
            assert!(!k.answer(&rajkot, None, now));
            assert_eq!(k.kept, Some(reading("Rajkot", 21.0)), "the last answer stays");
        }
        now += 30 * MINUTE;
        assert!(k.ask(now).is_some());
        assert!(k.answer(&rajkot, Some(reading("Rajkot", 22.0)), now));
        assert_eq!((k.fails, k.due), (0, Some(now + EVERY)));
    }

    #[test]
    fn a_change_of_place_drops_the_old_weather() {
        let now = Instant::now();
        let mut k = Keeper::default();
        k.settings(Some(place("Rajkot")), false, now, Duration::ZERO);
        assert!(k.ask(now).is_some());
        k.answer(&place("Rajkot"), Some(reading("Rajkot", 21.0)), now);
        assert!(k.settings(Some(place("Rajkot")), true, now, SETTLE), "the unit is news as well");
        assert!(k.kept.is_some());
        assert!(!k.settings(Some(place("Rajkot")), true, now, SETTLE));
        assert!(k.settings(Some(place("Paris")), true, now, SETTLE));
        assert_eq!((k.kept.clone(), k.ask(now + SETTLE / 2)), (None, None));
        assert_eq!((k.rest(now), k.rest(now + 2 * SETTLE)), (Some(SETTLE), Some(Duration::ZERO)));
        assert_eq!((k.ask(now + SETTLE), k.rest(now + SETTLE)), (Some(place("Paris")), Some(LOOK)));
        k.settings(None, true, now, SETTLE);
        assert!(!k.answer(&place("Paris"), Some(reading("Paris", 5.0)), now) && k.kept.is_none(), "too late");
    }
}
