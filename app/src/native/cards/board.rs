//! Where the widgets of the desktop stand, as in ui/desktop/board.js: units of 90 css px from the upper left corner; a card is 16 smaller than
//! the units it covers. No two ever overlap.
use crate::widgets::Item;
use std::collections::HashMap;
use vt_draw::R;

pub const UNIT: f32 = 90.;
const GAP: f32 = 16.;
const EDGE: f32 = 16.;
const HEAD: f32 = 14.;

pub fn units(size: &str) -> (i32, i32) { match size { "m" => (4, 2), "l" => (4, 4), _ => (2, 2) } }
/// The size of a card in css px.
pub fn css(size: &str) -> (f32, f32) { let (c, r) = units(size); (c as f32 * UNIT - GAP, r as f32 * UNIT - GAP) }

/// The units a screen has room for, between the menu bar (`top`) and the dock (`bottom`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Board { pub cols: i32, pub rows: i32, pub x0: f32, pub y0: f32 }
pub type At = (i32, i32);

impl Board {
    pub fn new(w: f32, h: f32, top: f32, bottom: f32) -> Board {
        Board { cols: ((w - EDGE) / UNIT).floor().max(0.) as i32, rows: ((h - bottom - top - HEAD + GAP) / UNIT).floor().max(0.) as i32, x0: EDGE, y0: top + HEAD }
    }
    pub fn rect(&self, size: &str, (x, y): At) -> R { let (w, h) = css(size); R::new(self.x0 + x as f32 * UNIT, self.y0 + y as f32 * UNIT, w, h) }
    fn fits(&self, size: &str, (x, y): At) -> bool { let (c, r) = units(size); x >= 0 && y >= 0 && x + c <= self.cols && y + r <= self.rows }
    fn open(&self, size: &str, at: At, taken: &[R]) -> bool { self.fits(size, at) && { let r = self.rect(size, at); !taken.iter().any(|t| r.meets(t)) } }
    /// The free place nearest to a point of the screen, for the upper left corner of the card.
    fn nearest(&self, size: &str, px: f32, py: f32, taken: &[R]) -> Option<At> {
        let (mut best, mut far) = (None, f32::INFINITY);
        for x in 0..self.cols { for y in 0..self.rows {
            let d = (self.x0 + x as f32 * UNIT - px).powi(2) + (self.y0 + y as f32 * UNIT - py).powi(2);
            if d < far && self.open(size, (x, y), taken) { (best, far) = (Some((x, y)), d); }
        } }
        best
    }
    /// Id -> place of all that show on this board. Whoever can stand where it was saved does; what lies outside of this screen, over another one or
    /// over a gadget of another program comes to the nearest free place, the large ones first. What finds none is not in the answer.
    pub fn settle(&self, items: &[Item], others: &[R]) -> HashMap<String, At> {
        let (mut at, mut taken, mut later) = (HashMap::new(), others.to_vec(), vec![]);
        for i in items {
            if self.open(&i.size, (i.x, i.y), &taken) { at.insert(i.id.clone(), (i.x, i.y)); taken.push(self.rect(&i.size, (i.x, i.y))); } else { later.push(i); }
        }
        later.sort_by_key(|i| { let (c, r) = units(&i.size); -(c * r) });
        for i in later {
            let r = self.rect(&i.size, (i.x, i.y));
            if let Some(p) = self.nearest(&i.size, r.x, r.y, &taken) { at.insert(i.id.clone(), p); taken.push(self.rect(&i.size, p)); }
        }
        at
    }
    /// The free place nearest to where the card `id` was let go: x, y are its upper left corner. Its own place counts as free.
    pub fn land(&self, items: &[Item], id: &str, size: &str, x: f32, y: f32, others: &[R]) -> Option<At> {
        let at = self.settle(items, others);
        let mut taken = others.to_vec();
        taken.extend(items.iter().filter(|i| i.id != id).filter_map(|i| at.get(&i.id).map(|p| self.rect(&i.size, *p))));
        self.nearest(size, x, y, &taken)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    pub fn item(id: &str, kind: &str, size: &str, x: i32, y: i32) -> Item { Item { id: id.into(), kind: kind.into(), size: size.into(), place: "desk".into(), x, y, opt: serde_json::json!({}) } }
    /// The six on the desktop of the owner, as they stand in his widgets.json.
    pub fn owner() -> Vec<Item> { vec![item("w1", "calendar", "s", 0, 6), item("w2", "weather", "s", 0, 8), item("w3", "batteries", "m", 0, 0), item("w11", "music", "m", 0, 2), item("w12", "screen", "s", 0, 4)] }

    #[test]
    fn places_and_sizes_as_the_page_has_them() {
        // 2560 x 1440 at 150 %, menu bar 34, dock 82.
        let b = Board::new(1706.67, 960., 34., 82.);
        assert_eq!((b.cols, b.rows, b.x0, b.y0), (18, 9, 16., 48.));
        assert_eq!((b.rect("s", (0, 6)), b.rect("m", (0, 0)), b.rect("l", (4, 2))), (R::new(16., 588., 164., 164.), R::new(16., 48., 344., 164.), R::new(376., 228., 344., 344.)));
        let at = b.settle(&owner(), &[]);
        assert_eq!((at["w3"], at["w11"], at["w12"], at["w1"]), ((0, 0), (0, 2), (0, 4), (0, 6)));
        // The last one would reach row 10 and there are 9: it comes to the nearest free place.
        assert_eq!(at["w2"], (2, 7));
        assert_eq!(Board::new(1706.67, 1060., 34., 82.).settle(&owner(), &[])["w2"], (0, 8), "on a higher screen it is back");
    }
    #[test]
    fn nobody_overlaps_and_the_large_ones_choose_first() {
        let b = Board::new(800., 700., 34., 82.); // 8 x 6
        let all = vec![item("a", "clock", "s", 0, 0), item("b", "clock", "s", 0, 0), item("c", "photos", "l", 0, 0)];
        let at = b.settle(&all, &[]);
        assert_eq!((at["a"], at["c"]), ((0, 0), (0, 2)));
        let rects: Vec<R> = all.iter().map(|i| b.rect(&i.size, at[&i.id])).collect();
        for (i, r) in rects.iter().enumerate() { for s in &rects[i + 1..] { assert!(!r.meets(s)); } }
        // A gadget of another program over everything but the right columns.
        let at = b.settle(&all, &[R::new(0., 0., 540., 700.)]);
        assert!(at["a"].0 >= 6 && !at.contains_key("c"), "no room for the large one: it does not show");
    }
    #[test]
    fn a_card_lands_where_it_is_let_go_but_not_on_another() {
        let b = Board::new(1706.67, 960., 34., 82.);
        assert_eq!(b.land(&owner(), "w1", "s", 16. + 90. * 6. + 20., 48. + 90. * 3. - 30., &[]), Some((6, 3)));
        assert_eq!(b.land(&owner(), "w1", "s", 16., 590., &[]), Some((0, 6)), "its own place is free");
        assert_ne!(b.land(&owner(), "w1", "s", 16., 48., &[]), Some((0, 0)), "Batteries stands there");
    }
}
