// Pictures from the PC: small ones in the chat and on the files of a message, large ones when they are pressed. The PC makes
// them (it also has the first page of a PDF or a still of a video) and sends them in pieces; here they are put together, and
// the oldest go again when there are many.
use super::*;
use crate::palette::*;
use crate::theme::*;
use eframe::egui::{vec2, Sense};

pub enum Pic {
    /// asked for; what is here of it
    Going(Vec<u8>),
    Here(egui::TextureHandle),
    /// there is none, and why
    None(String),
    /// the link went while it was on its way
    Lost,
}
#[derive(Default)]
pub struct Pics {
    /// "<what>|<which>|<size>" -> the picture, and when it was last looked at
    all: HashMap<String, (Pic, f64)>,
    /// of a file that a model made: when the one was written that is in `all`
    of: HashMap<String, u64>,
}
pub const SMALL: u32 = 320;
pub const LARGE: u32 = 1600;
/// one that is looked at closely
pub const SHARP: u32 = 3200;
/// asked for at the same time
const AT_ONCE: usize = 3;

impl Pics {
    pub fn clear(&mut self) {
        self.all.clear();
        self.of.clear();
    }
    /// a file was made again under its name: the pictures of the one before go. (Its older cards still say the older time)
    fn newer(&mut self, of: &str, f: &Att) {
        let k = format!("{}|{}|", of, f.id);
        let was = self.of.insert(k.clone(), f.when).unwrap_or(f.when);
        if was > f.when {
            self.of.insert(k, was);
        } else if was < f.when {
            self.all.retain(|x, _| !x.starts_with(&k));
        }
    }
    /// one that the link cut off is asked for once more: is there one?
    pub fn lost(&mut self, of: &str, file: &str) -> bool {
        let k = format!("{}|{}|", of, file);
        let n = self.all.len();
        self.all.retain(|x, (p, _)| !(matches!(p, Pic::Lost) && x.starts_with(&k)));
        self.all.len() < n
    }
    /// the link is back: what it cut off is asked for again
    pub fn again(&mut self) {
        self.all.retain(|_, (p, _)| !matches!(p, Pic::Going(_) | Pic::Lost));
    }
    /// it is here and can be shown, with a link or without
    pub fn here(&self, of: &str, file: &str, size: u32) -> bool {
        matches!(self.all.get(&format!("{}|{}|{}", of, file, size)), Some((Pic::Here(_), _)))
    }
    fn tidy(&mut self) {
        for (size, most) in [(SMALL, 80), (LARGE, 8), (SHARP, 2)] {
            let end = format!("|{}", size);
            let mut l: Vec<(String, f64)> = self.all.iter().filter(|(k, (p, _))| k.ends_with(&end) && matches!(p, Pic::Here(_))).map(|(k, (_, t))| (k.clone(), *t)).collect();
            if l.len() > most {
                l.sort_by(|a, b| a.1.total_cmp(&b.1));
                l.iter().take(l.len() - most).for_each(|(k, _)| _ = self.all.remove(k));
            }
        }
    }
}

/// the letters of base64 back into what they stand for
pub fn unbase64(t: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(t.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for b in t.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' | b'\n' | b'\r' => continue,
            _ => return None,
        };
        acc = (acc << 6 | v as u32) & 0xFF_FFFF;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
        }
    }
    Some(out)
}
/// a PNG as egui wants it. Nothing larger than was asked for is taken from the PC
pub fn picture(b: &[u8]) -> Result<egui::ColorImage, String> {
    let mut d = png::Decoder::new(std::io::Cursor::new(b));
    d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut r = d.read_info().map_err(|e| e.to_string())?;
    let (w, h) = (r.info().width as usize, r.info().height as usize);
    if w == 0 || h == 0 || w > 4096 || h > 4096 {
        return Err(format!("a picture of {} x {}", w, h));
    }
    let mut buf = vec![0; r.output_buffer_size().ok_or("too large")?];
    let i = r.next_frame(&mut buf).map_err(|e| e.to_string())?;
    let n = i.color_type.samples();
    let px: Vec<egui::Color32> = buf[..i.buffer_size()]
        .chunks_exact(n)
        .map(|c| match n {
            1 => egui::Color32::from_gray(c[0]),
            2 => egui::Color32::from_rgba_unmultiplied(c[0], c[0], c[0], c[1]),
            3 => egui::Color32::from_rgb(c[0], c[1], c[2]),
            _ => egui::Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3]),
        })
        .collect();
    if px.len() != w * h {
        return Err("half a picture".into());
    }
    Ok(egui::ColorImage::new([w, h], px))
}

impl PhoneApp {
    /// a picture that a model made, in its own form, as wide as the chat (never higher than wide): a touch shows it large
    /// Of a film it is one picture with a play sign: a touch fetches the film, says how far it is, and plays it when it is here
    pub(super) fn made_pic(&mut self, ui: &mut egui::Ui, sid: &str, f: &Att) {
        let Some(secs) = f.secs else { return self.wide_pic(ui, format!("made:{}", sid), f) };
        let k = saves::key(sid, true, f);
        let going = match self.saves.state(&k) {
            Some(saves::Save::Going { got, of, .. }) => Some(format!("{} %", got * 100 / of.max(1))),
            Some(saves::Save::Last) => Some("100 %".into()),
            _ => None,
        };
        let (r, hit) = self.wide_look(ui, format!("made:{}", sid), f, format!("{} {}", if going.is_some() { "Stop fetching" } else { "Play" }, f.name));
        let p = ui.painter().clone();
        let (c, a) = (r.center(), 11.0);
        p.circle_filled(c, 28.0, egui::Color32::from_black_alpha(if hit.is_pointer_button_down_on() { 210 } else { 150 }));
        match going {
            None => _ = p.add(egui::Shape::convex_polygon(vec![c + vec2(-a * 0.75, -a), c + vec2(a * 1.15, 0.0), c + vec2(-a * 0.75, a)], egui::Color32::WHITE, egui::Stroke::NONE)),
            Some(_) => _ = p.rect_filled(egui::Rect::from_center_size(c, vec2(17.0, 17.0)), 3.0, egui::Color32::WHITE),
        }
        let s = secs.round() as u64;
        let g = p.layout_no_wrap(going.unwrap_or_else(|| format!("{}:{:02}", s / 60, s % 60)), sans(13.0), egui::Color32::WHITE);
        let b = egui::Rect::from_min_size(r.right_bottom() - g.size() - vec2(24.0, 18.0), g.size() + vec2(14.0, 8.0));
        p.rect_filled(b, 8.0, egui::Color32::from_black_alpha(150));
        p.galley(b.center() - g.size() / 2.0, g, egui::Color32::WHITE);
        if hit.clicked() {
            let fresh = self.saves.state(&k).is_none();
            self.file_press(sid, true, f);
            // (it plays by itself only when this press really fetches it)
            self.saves.then = (fresh && self.saves.state(&k).is_some()).then_some(k);
        }
    }
    pub(super) fn wide_pic(&mut self, ui: &mut egui::Ui, of: String, f: &Att) {
        let (_, resp) = self.wide_look(ui, of.clone(), f, format!("Picture {}", f.name));
        // (one that did not come while the link was slow: a touch asks for it again)
        if resp.clicked() && self.pics.lost(&of, &f.id) {
            return;
        }
        if resp.clicked() {
            match self.pic(&of, &f.id, LARGE) {
                Some(Pic::None(e)) => {
                    let e = format!("{}: {}", f.name, e);
                    self.toast(e, false)
                }
                _ => self.photo_in_chat(of, f.id.clone()),
            }
        }
    }
    fn wide_look(&mut self, ui: &mut egui::Ui, of: String, f: &Att, said: String) -> (egui::Rect, egui::Response) {
        if f.when > 0 {
            self.pics.newer(&of, f);
        }
        let (tex, why) = match self.pic(&of, &f.id, LARGE) {
            Some(Pic::Here(t)) => (Some((t.id(), t.resolution_vec2())), None),
            Some(Pic::None(e)) => (None, Some(e.clone())),
            _ => (None, None),
        };
        let (w, h) = (f.size.0.max(1) as f32, f.size.1.max(1) as f32);
        let most = ui.available_width().min(560.0);
        let k = (most / w).min(most / h).min(1.0);
        let (r, resp) = ui.allocate_exact_size(vec2((w * k).max(64.0), (h * k).max(64.0)), Sense::click());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &said));
        match tex {
            Some(t) => files::cover(ui, r, t, 18.0),
            None => {
                let a = if why.is_none() && self.can("pics") { chat::breath(ui) } else { 1.0 };
                ui.painter().rect_filled(r, BOX, over(BG(), BG3(), a));
                icon(ui.painter(), Ic::Photo, r.center(), 28.0, MUTED());
            }
        }
        self.spots.borrow_mut().insert("made picture".into(), r);
        (r, resp)
    }
    /// the picture of a file, if it is here; the first look asks the PC for it. `of`: "sid:<chat>", "made:<chat>" or "up:<file on its way>"
    pub(super) fn pic(&mut self, of: &str, file: &str, size: u32) -> Option<&Pic> {
        // without the link nothing can be asked for, but what is here stays in sight
        if !self.can("pics") && !self.pics.here(of, file, size) {
            return None;
        }
        let key = format!("{}|{}|{}", of, file, size);
        let now = self.now();
        if !self.pics.all.contains_key(&key) {
            if self.pics.all.values().filter(|(p, _)| matches!(p, Pic::Going(_))).count() >= AT_ONCE {
                return None;
            }
            self.pics.all.insert(key.clone(), (Pic::Going(vec![]), now));
            self.pic_ask(&key, 0);
        }
        let (p, at) = self.pics.all.get_mut(&key)?;
        *at = now;
        Some(p)
    }
    fn pic_ask(&self, key: &str, at: usize) {
        let mut l = key.split('|');
        let (of, file, size) = (l.next().unwrap_or(""), l.next().unwrap_or(""), l.next().and_then(|x| x.parse::<u32>().ok()).unwrap_or(SMALL));
        let mut a = match of.split_once(':') {
            Some(("sid", sid)) => json!({"sid": sid, "file": file}),
            // one that a model made
            Some(("made", sid)) => json!({"sid": sid, "made": file}),
            // one that a model looked at
            Some(("seen", sid)) => json!({"sid": sid, "seen": file}),
            _ => json!({"up": file}),
        };
        a["max"] = json!(size);
        a["at"] = json!(at);
        self.net.call(&format!("pic:{}", key), "pic", a);
    }
    pub(super) fn on_pic(&mut self, key: &str, r: Result<Value, String>) {
        let Some((p, _)) = self.pics.all.get_mut(key) else { return };
        let Pic::Going(got) = p else { return };
        let v = match r {
            Ok(v) => v,
            Err(e) => {
                *p = if crate::net::lost(&e) { Pic::Lost } else { Pic::None(e) };
                return;
            }
        };
        let of = v["of"].as_u64().unwrap_or(0) as usize;
        match unbase64(s(&v, "png")) {
            // (in the order asked for, and no more than was announced)
            Some(b) if v["at"].as_u64().unwrap_or(0) as usize == got.len() && !b.is_empty() && got.len() + b.len() <= of && of < 24_000_000 => got.extend(b),
            _ => {
                *p = Pic::None("it did not arrive completely".into());
                return;
            }
        }
        if got.len() < of {
            let n = got.len();
            return self.pic_ask(key, n);
        }
        *p = match picture(got) {
            Ok(i) => Pic::Here(self.ctx.load_texture(key, i, egui::TextureOptions::LINEAR)),
            Err(e) => Pic::None(e),
        };
        self.pics.tidy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_put_together() {
        assert_eq!(unbase64("SGVsbG8=").as_deref(), Some(&b"Hello"[..]));
        assert_eq!(unbase64("SGVs bG8="), None);
        let mut b = vec![];
        {
            let mut e = png::Encoder::new(&mut b, 2, 1);
            e.set_color(png::ColorType::Rgb);
            e.set_depth(png::BitDepth::Eight);
            e.write_header().unwrap().write_image_data(&[255, 0, 0, 0, 0, 255]).unwrap();
        }
        let i = picture(&b).unwrap();
        assert_eq!((i.resolution(), i.pixels()[0], i.pixels()[1]), ([2, 1], egui::Color32::from_rgb(255, 0, 0), egui::Color32::from_rgb(0, 0, 255)));
        assert!(picture(&b[..b.len() / 2]).is_err());
        assert!(picture(b"no picture").is_err());
    }
}
