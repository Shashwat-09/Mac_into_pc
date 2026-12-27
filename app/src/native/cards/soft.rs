//! The quiet colours of the drawn cards: a plate, two inks that can be read on it and one colour that stands out. A card names its first choice,
//! the option `colour` another one. Each has one look, by day and by night, like a sheet of paper; "plain" follows the PC like the other cards.
use super::kit::*;
use vt_draw::Colour;

pub struct Soft { pub key: &'static str, pub plate: u32, pub ink: u32, pub ink2: u32, pub bold: u32 }
pub const ALL: [Soft; 6] = [
    Soft { key: "paper", plate: 0xf3ecdf, ink: 0x2e2a25, ink2: 0x685e52, bold: 0xa84c33 },
    Soft { key: "rose", plate: 0xf4dedd, ink: 0x46242a, ink2: 0x7a4e56, bold: 0xa93a56 },
    Soft { key: "sage", plate: 0xdce5d6, ink: 0x253226, ink2: 0x4f604c, bold: 0x39694a },
    Soft { key: "sky", plate: 0xd8e6f1, ink: 0x1b2e40, ink2: 0x466177, bold: 0x1f5f98 },
    Soft { key: "lilac", plate: 0xe4def2, ink: 0x2c2542, ink2: 0x5f557d, bold: 0x6547ae },
    Soft { key: "night", plate: 0x171a2b, ink: 0xeceaf6, ink2: 0xa9a8c4, bold: 0xf0c27a },
];
/// The colours of this card, when it has some of its own now: not on clear glass, not in a contrast theme, not when "plain" is chosen.
pub fn of(x: &Ctx, l: &Look, first: &str) -> Option<&'static Soft> {
    if l.mono || l.forced.is_some() { return None; }
    let want = Some(x.word("colour")).filter(|w| !w.is_empty()).unwrap_or(first);
    ALL.iter().find(|s| s.key == want)
}
/// For `Card::dress`. After it `l.red` is the colour that stands out, whatever the card looks like.
pub fn dress(x: &Ctx, l: &mut Look, first: &str) {
    let Some(s) = of(x, l, first) else { return };
    let ink = Colour::hex(s.ink);
    (l.plate, l.ink, l.ink2, l.red, l.red_fill) = (Colour::hex(s.plate), ink, Colour::hex(s.ink2), Colour::hex(s.bold), Colour::hex(s.bold));
    (l.line, l.fill, l.dark) = (ink.a(0.12), ink.a(0.08), s.key == "night");
}

#[cfg(test)]
mod tests {
    use super::*;
    fn light(c: u32) -> f32 { let q = |v: u32| { let v = (v & 255) as f32 / 255.; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } }; 0.2126 * q(c >> 16) + 0.7152 * q(c >> 8) + 0.0722 * q(c) }
    #[test]
    fn every_ink_can_be_read() {
        for s in &ALL { for k in [s.ink, s.ink2, s.bold] {
            let (a, b) = (light(k), light(s.plate));
            let far = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(far >= 4.5, "{} {k:06x}: {far:.2}", s.key);
        } }
    }
}
