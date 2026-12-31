//! What the bar and its sheets say to a screen reader: the names of ui/menubar.html, menubar.js, panel/menus.js and panel/app.js. Asked only when a
//! reader asks; a press comes back as a click.
use super::{drawn::Drawn, fit::Part, lists::{self, View}, orders, words::{self, Sky}};
use vt_draw::{number_of, Name, Role};
use windows::Win32::Foundation::SYSTEMTIME;

/// "Saturday 26 December 2026, 9:41 AM"
fn day_and_time(t: &SYSTEMTIME, h24: bool) -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let all = words::clock(t, h24, false);
    let time = all.split_once("  ").map_or("", |c| c.1);
    format!("{} {} {} {}, {time}", DAYS[t.wDayOfWeek as usize % 7], t.wDay, MONTHS[(t.wMonth.max(1) as usize - 1) % 12], t.wYear)
}

impl Drawn {
    /// The words of the hint: `title` in the page.
    pub fn hint(&self, p: Part) -> String {
        let st = self.status.as_ref();
        match p {
            Part::App => self.front.as_ref().filter(|w| w.title != w.app_name).map(|w| w.title.clone()).unwrap_or_default(),
            Part::Note => self.note.clone().unwrap_or_default(),
            Part::Media => st.and_then(|s| s.media.clone()).unwrap_or_default(),
            Part::Numbers => st.and_then(|s| s.hardware.as_ref()).map(|h| format!("Processor {}%, memory {}%. Opens Task Manager", h.cpu, h.mem_percent)).unwrap_or_default(),
            Part::Weather => self.sky.as_ref().map(Sky::hint).unwrap_or_default(),
            Part::Tray(i) => self.icons().get(i).map(|t| orders::tray_hint(t).to_string()).unwrap_or_default(),
            Part::More => "All tray icons".into(),
            Part::Battery => st.and_then(|s| s.battery.as_ref()).map(words::battery).unwrap_or_default(),
            Part::Wifi => st.map(|s| words::linked(&s.wifi, s.ethernet)).unwrap_or_default(),
            Part::Moon => "Do Not Disturb is on".into(),
            Part::Search => "Search".into(),
            Part::Control => if st.is_some_and(|s| s.awake) { "Control Center, keep awake is on".into() } else { "Control Center".into() },
            Part::Logo | Part::Menu(_) | Part::Clock => String::new(),
        }
    }
    pub fn names(&self) -> Vec<Name> { self.names_at(&words::now()) }
    fn names_at(&self, t: &SYSTEMTIME) -> Vec<Name> {
        let mut out: Vec<Name> = vec![];
        let (menus, tray) = (number_of("Menus of the app"), number_of("Tray"));
        for (p, r) in &self.plan.parts {
            let id = match p { Part::Tray(i) => number_of(("tray", self.icons().get(*i).map(|t| &t.id))), p => number_of(format!("{p:?}")) };
            // The titles and the signs of the tray stand together.
            let group = match p { Part::Menu(_) => Some((menus, "Menus of the app")), Part::Tray(_) => Some((tray, "Tray")), _ => None };
            if let Some((g, what)) = group {
                match out.iter_mut().find(|n| n.id == g) { Some(n) => n.r = n.r.with(r), None => out.push(Name::new(g, Role::Group, *r, what)) }
            }
            let hint = self.hint(*p);
            let text = match p {
                Part::Logo => "Main menu".into(),
                Part::App => lists::name_of(self.front.as_ref()),
                Part::Menu(v) => v.title().into(),
                Part::Weather => {
                    let deg = self.sky.as_ref().map(|s| s.degrees(self.set.fahrenheit)).unwrap_or_default();
                    format!("{hint}, {} degrees{}", deg.trim_end_matches(['\u{b0}', 'F']), if self.set.fahrenheit { " Fahrenheit" } else { "" })
                }
                Part::Tray(_) => hint.lines().next().unwrap_or_default().into(),
                Part::Clock => day_and_time(t, self.set.clock24),
                _ => hint.clone(),
            };
            let n = Name::new(id, if *p == Part::Note { Role::Text } else { Role::Button }, *r, text).help(hint).inside(group.map_or(0, |g| g.0));
            out.push(match p { Part::Note | Part::Tray(_) | Part::Numbers => n, Part::Search => n.open(self.search), p => n.open(self.open == Some(*p)) });
        }
        out
    }
}
/// `aria-label` of a menu. `app`: the name of the app in front.
pub fn of_menu(v: View, app: String) -> String { match v { View::Logo => "Main menu".into(), View::App => app, View::Tray => "Tray".into(), v => v.title().into() } }

#[cfg(test)]
#[path = "names_tests.rs"]
mod tests;
