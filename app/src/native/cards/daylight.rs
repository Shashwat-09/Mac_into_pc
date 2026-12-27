use super::kit::*;
use vt_draw::{Canvas, Name};

#[derive(Default)]
pub struct Daylight;
impl Card for Daylight {
    fn paint(&self, _c: &mut Canvas, _x: &Ctx, _l: &Look) {}
    fn key(&self, _x: &Ctx) -> u64 { 0 }
    fn names(&self, _x: &Ctx) -> Vec<Name> { vec![] }
}
