//! What the user has asked of Windows for all programs. The pages know it from media queries. Quick, but asked anew each time: once per opening.
use vt_draw::Colour;
use windows::{core::w, Win32::Graphics::Gdi::*, Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD}};
use windows::Win32::UI::{Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW}, WindowsAndMessaging::*};

/// Settings, Accessibility, Animation effects: off (`prefers-reduced-motion`).
pub fn still() -> bool {
    let mut on = windows::core::BOOL(1);
    let _ = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, Some((&raw mut on).cast()), Default::default()) };
    !on.as_bool()
}
/// Settings, Personalisation, Transparency effects: off (`prefers-reduced-transparency`).
pub fn opaque() -> bool {
    let (mut on, mut size) = (1u32, 4u32);
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("EnableTransparency"), RRF_RT_REG_DWORD, None, Some((&raw mut on).cast()), Some(&mut size)) };
    read.is_ok() && on == 0
}
/// A contrast theme (`forced-colors`, and with all themes of Windows also `prefers-contrast: more`).
pub fn contrast() -> bool {
    let mut h = HIGHCONTRASTW { cbSize: size_of::<HIGHCONTRASTW>() as u32, ..Default::default() };
    unsafe { SystemParametersInfoW(SPI_GETHIGHCONTRAST, h.cbSize, Some((&raw mut h).cast()), Default::default()) }.is_ok() && h.dwFlags.contains(HCF_HIGHCONTRASTON)
}

/// The colours of the contrast theme, by their names in css.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Forced { pub canvas: Colour, pub text: Colour, pub border: Colour, pub highlight: Colour }
impl Forced {
    pub fn now() -> Option<Forced> { contrast().then(Forced::read) }
    fn read() -> Forced {
        let c = |i: SYS_COLOR_INDEX| { let v = unsafe { GetSysColor(i) }; Colour::rgb(v as u8, (v >> 8) as u8, (v >> 16) as u8) };
        Forced { canvas: c(COLOR_WINDOW), text: c(COLOR_WINDOWTEXT), border: c(COLOR_BTNTEXT), highlight: c(COLOR_HIGHLIGHT) }
    }
}
