//! What the desktop says to a screen reader: the names of ui/desktop.html and desktop.js. Which icon the keys have chosen is spoken by `speak`: so none
//! says that it has the keys. Asked only when a reader asks; a press goes the way of the mouse.
use super::{sheets, For, Desk, Input};
use crate::native::desk::{model::Model, places::{in_order, sort_label, Area, Item}};
use vt_draw::{number_of, now, Act, Name, Role, Sheet, R};

/// A name, the kind, and the tags.
pub fn icon(m: &Model, e: &Item) -> String {
    let name = m.names.get(&e.path).map_or(e.name.clone(), |n| n.full.clone());
    [name, e.type_name.clone()].into_iter().chain(m.tags_of(&e.path).iter().cloned()).collect::<Vec<_>>().join(", ")
}
const MORE: &str = "Show all in the Finder";
pub fn more(m: &Model, r: R) -> Name { Name::new(number_of("more"), Role::Button, r, format!("{} more", m.more)).help(MORE) }

impl Desk {
    pub(super) fn said_names(&self) -> Vec<Name> {
        let mut out = vec![Name::window(Role::List, "Desktop")];
        let Some(g) = self.m.g.as_ref().filter(|_| !self.deaf(now())) else { return out };
        let css = |a: Area| R::new(a.x as f32, a.y as f32, a.w as f32, a.h as f32);
        for p in in_order(&self.m.place) {
            let (Some(s), Some(e)) = (self.m.place.get(&p), self.m.entry(&p)) else { continue };
            out.push(Name::new(number_of(&p), Role::Item, css(g.rect(s)), icon(&self.m, e)).chosen(self.m.sel.contains(&p)));
        }
        // Over a widget it has a window of its own.
        if let (Some(r), false) = (self.m.tile(), g.is_blocked(g.last_spot())) { out.push(more(&self.m, css(r))); }
        if let (Some((r, _)), Some(e)) = (&self.field, &self.m.edit) { out.push(Name::new(number_of("New name"), Role::Field, *r, "New name").value(&e.text).here(true)); }
        out
    }
    /// An icon is taken at its picture: a click on its name could mean to change it.
    pub(super) fn asked_of(&mut self, id: u64, a: Act, s: &Sheet<super::Msg>) -> bool {
        use vt_draw::Face;
        let at = self.m.g.as_ref().and_then(|g| self.m.place.iter().find(|(p, _)| number_of(p) == id).map(|(_, s)| g.rect(s)));
        let Some(r) = at else { return false };
        if self.deaf(now()) || matches!(a, Act::Set(_)) { return true; }
        self.come();
        let (x, y, button) = ((r.x + r.w / 2.) as f32, r.y as f32 + 30., if a == Act::Menu { 2 } else { 0 });
        let mouse = (self.mouse, self.inside);
        for double in if a == Act::Press { &[false, true][..] } else { &[false][..] } {
            self.input(Input::Down { x, y, button, double: *double, ctrl: false, shift: false }, s);
            self.input(Input::Up { x, y, button }, s);
        }
        (self.mouse, self.inside) = mouse;
        true
    }
    pub(super) fn sort_opens(&self) -> bool { self.menu.as_ref().is_some_and(|m| m.1 == For::Sort && m.0.is_open()) }
}
/// `r`: the sheet. `open`: the menu of the order is.
pub fn options(r: R, o: &sheets::Options, open: bool, k: f32) -> Vec<Name> {
    use sheets::{Part, LEAST, MOST};
    let mut sort = R::default();
    vt_draw::render(1., 1., k, |c| sort = sheets::pick_place(c, r));
    let (n, here) = (|p: Part, role, r, t: String| Name::new(number_of(format!("{p:?}")), role, r, t), |p| o.seen && o.keys == Some(p));
    // Its knob is 16 wide: so far from the ends begins what it means.
    let s = sheets::size_place(r);
    vec![
        Name::window(Role::Group, "View options"),
        n(Part::Close, Role::Button, sheets::close_place(r), "Close view options".into()).help("Close").here(here(Part::Close)),
        Name::new(number_of("title"), Role::Text, R::new(r.x + 32., r.y + 11., r.w - 64., 16.), "Desktop"),
        n(Part::Size, Role::Slider, R { x: s.x + 8., w: s.w - 16., ..s }, "Icon size:".into()).at((o.icon - LEAST) as f32 / (MOST - LEAST) as f32, o.icon.to_string()).here(here(Part::Size)),
        n(Part::Sort, Role::Button, sort, format!("Sort by: {}", sort_label(&o.sort))).open(open).here(here(Part::Sort)),
    ]
}
