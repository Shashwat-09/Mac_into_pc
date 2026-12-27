//! The widgets on the desktop: each card a small sheet of its own, right above the desktop and under all programs. The kinds and their looks are
//! in cards/, one file for each group as in ui/widgets/faces; `run.rs` has the windows and asks for the data.
mod board;
mod events;
mod files;
mod ics;
mod kit;
mod live;
#[cfg(test)]
mod names_tests;
mod rates;
mod run;
mod screen;
mod shade;
mod signs;
#[cfg(test)]
mod stage;
mod stand;
#[cfg(test)]
mod tests;
mod text;
mod time;
mod weather;
mod when;

pub use run::start;

/// The face of a kind. None: a newer Mac_into_pc has made it.
fn face(kind: &str) -> Option<Box<dyn kit::Card>> {
    Some(match kind {
        "batteries" => Box::new(live::Batteries), "calendar" => Box::new(time::Calendar::default()), "clock" => Box::new(time::Clock), "events" => Box::new(events::Events), "files" => Box::new(files::Files),
        "music" => Box::new(live::Music::default()), "notes" => Box::new(text::Notes::default()), "photos" => Box::new(files::Photos::default()), "rates" => Box::new(rates::Rates), "reminders" => Box::new(text::Reminders::default()),
        "screen" => Box::new(screen::Screen), "shortcuts" => Box::new(files::Shortcuts::default()), "system" => Box::new(live::System), "weather" => Box::new(weather::Weather), "world" => Box::new(time::World),
        _ => return None,
    })
}
