//! What the dock says to a screen reader: the aria-labels of ui/dock.js. Asked only when a reader asks; a press goes the way of a click.
use super::{figures, Dock, Item, Kind, What, APPS, BIN, DATE};
use crate::native::dock::{faces, row};
use vt_draw::{number_of, Name, Role};

impl Dock {
    fn said(&self, i: &Item) -> String {
        let (e, n) = (&i.e, i.e.windows.len());
        match e.id.as_str() {
            DATE => return format!("Calendar, {}", faces::long_date()),
            BIN => return match self.bin { Some(n) if n > 0 => format!("Trash, {} item{}", figures(n as usize), if n == 1 { "" } else { "s" }), Some(_) => "Trash, empty".into(), None => e.name.clone() },
            APPS => return e.name.clone(),
            _ => {}
        }
        let mut s = e.name.clone();
        if e.windows.iter().any(|w| w.focused) { s += ", in front"; }
        if n > 1 { s += &format!(", {n} windows"); } else if n == 1 { s += ", running"; }
        if i.opening { s += ", opening"; }
        if i.unread > 0 { s += &format!(", {} notification{}", i.unread, if i.unread == 1 { "" } else { "s" }); }
        s
    }
    /// The icons from left to right, in the room of the dock. While it is away they are there, but on no place of the screen.
    pub fn names(&self) -> Vec<Name> {
        let mut out = vec![Name::window(Role::Bar, "Dock")];
        if !self.ready { return out; }
        out.extend(self.line().into_iter().map(|i| {
            let n = Name::new(number_of(&i.e.id), Role::Button, row::tile(self, &i.e.id).filter(|_| !self.away).unwrap_or_default(), self.said(i));
            if i.e.kind == Kind::Folder { n.open(i.unfolded) } else { n }
        }));
        out
    }
    /// As a click with the left button, or with the right one for its menu. A dock that is away can start something, but shows nothing.
    pub fn press(&mut self, number: u64, menu: bool, now: f64) {
        self.now = now;
        let Some((id, x)) = self.items.iter().find(|i| number_of(&i.e.id) == number).map(|i| (i.e.id.clone(), i.tx)) else { return };
        if self.away { if !menu { self.act(&id, false); } return; }
        let (y, button) = (self.g.h - self.g.edge - self.g.plate / 2., if menu { 2 } else { 0 });
        self.down(x, y, button, now);
        self.up(x, y, button, false, now);
        if !self.blocks() { self.leave(now); }
    }
    /// `aria-label` of the menu that opens now.
    pub fn menu_name(&self) -> String {
        match self.pop.as_ref().filter(|p| p.what == What::Menu) { Some(p) if p.id == BIN => "Trash".into(), Some(p) => self.item(&p.id).map_or("Dock".into(), |i| i.e.name.clone()), None => "Dock".into() }
    }
}
