// What goes to the page viewer (viewer.rs) in the page's own file: its title, the app's look for the window around it, and the page.
use crate::palette;
use eframe::egui::Color32;

/// the app's look, for the window around the page: it goes with the page, because the page's process knows nothing of the app
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Worn {
    pub light: bool,
    /// red, green, blue
    pub back: u32,
    pub ink: u32,
}
impl Worn {
    /// Vabrik's own
    pub const OWN: Worn = Worn { light: false, back: 0x14_1b19, ink: 0xe8_e6dc };
    pub fn now() -> Worn {
        let n = |c: Color32| u32::from_be_bytes([0, c.r(), c.g(), c.b()]);
        Worn { light: palette::light(), back: n(palette::BG()), ink: n(palette::TEXT()) }
    }
    fn line(self) -> String {
        format!("{} {:06x} {:06x}", if self.light { "light" } else { "dark" }, self.back, self.ink)
    }
    fn of(l: &str) -> Option<Worn> {
        let [how, back, ink] = l.split(' ').collect::<Vec<_>>()[..] else { return None };
        let n = |t: &str| u32::from_str_radix(t, 16).ok().filter(|x| *x <= 0xff_ffff);
        Some(Worn { light: how == "light", back: n(back)?, ink: n(ink)? })
    }
}
/// what is left for the viewer in the page's file, and read there
pub fn packed(title: &str, look: Worn, html: &str) -> String {
    format!("{}\n{}\n{}", title.split_whitespace().collect::<Vec<_>>().join(" "), look.line(), html)
}
pub fn unpacked(t: &str) -> Option<(&str, Worn, &str)> {
    let (title, rest) = t.split_once('\n')?;
    let (look, html) = rest.split_once('\n')?;
    Some((title, Worn::of(look).unwrap_or(Worn::OWN), html))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_takes_the_look_with_it() {
        let w = Worn { light: true, back: 0x00_f0e9, ink: 0x1a_0b0c };
        assert_eq!(unpacked(&packed("Sales\nby  month", w, "<p>\n\n1</p>")), Some(("Sales by month", w, "<p>\n\n1</p>")));
        assert_eq!(unpacked(&packed("", Worn::OWN, "")), Some(("", Worn::OWN, "")));
        // nothing a title says is taken for the look
        assert_eq!(unpacked(&packed("a\nlight ffffff ffffff", Worn::OWN, "x")).unwrap().1, Worn::OWN);
        assert_eq!(unpacked("a\nlight 1000000 0\nx").unwrap().1, Worn::OWN);
        assert_eq!(unpacked("no page"), None);
    }
    #[test]
    fn vabriks_own_colours_are_the_palettes() {
        assert_eq!((Worn::OWN.back, Worn::OWN.ink), (palette::OWN[2], palette::OWN[8]));
        let now = Worn::now();
        assert_eq!(Worn::of(&now.line()), Some(now));
    }
}
