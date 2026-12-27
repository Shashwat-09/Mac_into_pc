//! The widgets on the desktop: each card a small sheet of its own, right above the desktop and under all programs. The kinds and their looks are
//! in cards/, one file for each group as in ui/widgets/faces; `run.rs` has the windows and asks for the data.
mod board;
mod date;
mod daylight;
mod events;
mod files;
mod flip;
mod ics;
mod instant;
mod kit;
mod live;
mod moon;
#[cfg(test)]
mod names_tests;
mod rates;
mod record;
mod run;
mod sample;
mod screen;
mod shade;
pub mod show;
mod signs;
mod soft;
#[cfg(test)]
mod stage;
mod stand;
#[cfg(test)]
mod tests;
mod text;
mod time;
mod water;
mod weather;
mod when;
mod words;
mod year;

pub use run::start;

/// The face of a kind. None: a newer Mac_into_pc has made it.
fn face(kind: &str) -> Option<Box<dyn kit::Card>> {
    Some(match kind {
        "batteries" => Box::new(live::Batteries), "calendar" => Box::new(time::Calendar::default()), "clock" => Box::new(time::Clock), "events" => Box::new(events::Events), "files" => Box::new(files::Files),
        "music" => Box::new(live::Music::default()), "notes" => Box::new(text::Notes::default()), "photos" => Box::new(files::Photos::default()), "rates" => Box::new(rates::Rates), "reminders" => Box::new(text::Reminders::default()),
        "screen" => Box::new(screen::Screen), "shortcuts" => Box::new(files::Shortcuts::default()), "system" => Box::new(live::System), "weather" => Box::new(weather::Weather), "world" => Box::new(time::World),
        "date" => Box::new(date::Date::default()), "daylight" => Box::new(daylight::Daylight::default()), "flip" => Box::new(flip::Flip::default()), "instant" => Box::new(instant::Instant::default()), "moon" => Box::new(moon::Moon::default()),
        "record" => Box::new(record::Record::default()), "water" => Box::new(water::Water::default()), "words" => Box::new(words::Words::default()), "year" => Box::new(year::Year::default()),
        _ => return None,
    })
}
