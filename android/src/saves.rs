// Files from the PC on this phone: those a model made (a card under its answer) and those of a message. A file comes in pieces,
// each asked for when the last one is here, into the app's own folder; when it is whole the phone's Downloads get it, where every
// app finds it. The PC looks up what is behind a card (../../src/made.rs); from here goes only the card's number.
//
// The link may go in between: it goes on where it was when the link is back. Nothing of the file is opened by this app itself.
use super::*;
use crate::rich;
use crate::talk::Att;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Rect, Sense, Ui, Vec2};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// as many saved files are remembered
const BOOK: usize = 300;
/// a piece that did not come is asked for again
const TRIES: u32 = 3;

#[derive(Clone, Debug, PartialEq)]
pub enum Save {
    /// how much is here, of how much. `waits`: the link went
    Going { got: u64, of: u64, waits: bool },
    /// all of it is here; the phone's Downloads get it
    Last,
    Here,
}
struct Way {
    run: u64,
    name: String,
    part: PathBuf,
    /// None: whole, and with the thread that puts it away
    file: Option<std::fs::File>,
    got: u64,
    of: u64,
    lost: bool,
    tries: u32,
}
/// (which one, its key, the PC it is from, where it lies)
type Done = (u64, String, String, Result<String, String>);
/// what lies on this phone: where, its name, when it came, and from which PC ("": from before that was written down)
type Kept = (String, String, u64, String);
pub struct Saves {
    dir: PathBuf,
    going: BTreeMap<String, Way>,
    here: BTreeMap<String, Kept>,
    run: u64,
    done: Arc<Mutex<Vec<Done>>>,
    /// the open PC gives files
    pub known: bool,
    /// a film that was pressed: it plays when it is here, if its chat is still in sight
    pub then: Option<String>,
}
/// "<chat>|<made or file>|<number>", and of a file that was made its time: made again under its name it is not here yet
pub fn key(sid: &str, made: bool, f: &Att) -> String {
    let k = format!("{}|{}|{}", sid, if made { "made" } else { "file" }, f.id);
    if made && f.when > 0 { format!("{}|{}", k, f.when) } else { k }
}

impl Saves {
    pub fn new(data: &Path) -> Saves {
        // (halves of an earlier run)
        let dir = data.join("saves");
        let _ = std::fs::remove_dir_all(&dir);
        let mut here = BTreeMap::new();
        let v: Value = std::fs::read(data.join("saves.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        for (k, x) in v.as_object().into_iter().flatten() {
            here.insert(k.clone(), (s(x, "at").to_string(), s(x, "name").to_string(), x["when"].as_u64().unwrap_or(0), s(x, "pc").to_string()));
        }
        Saves { dir, going: Default::default(), here, run: 0, done: Default::default(), known: false, then: None }
    }
    fn write(&mut self) {
        while self.here.len() > BOOK {
            let Some(k) = self.here.iter().min_by_key(|(_, x)| x.2).map(|x| x.0.clone()) else { break };
            self.here.remove(&k);
        }
        let v: serde_json::Map<String, Value> = self.here.iter().map(|(k, (at, name, when, pc))| (k.clone(), json!({"at": at, "name": name, "when": when, "pc": pc}))).collect();
        let f = self.dir.with_file_name("saves.json");
        let tmp = f.with_extension("tmp");
        if std::fs::write(&tmp, Value::Object(v).to_string()).is_ok() {
            let _ = std::fs::rename(&tmp, &f);
        }
    }
    pub fn state(&self, key: &str) -> Option<Save> {
        match self.going.get(key) {
            Some(w) if w.file.is_none() => Some(Save::Last),
            Some(w) => Some(Save::Going { got: w.got, of: w.of, waits: w.lost }),
            None => self.here.contains_key(key).then_some(Save::Here),
        }
    }
    /// another PC is opened, or none: what is under way stops
    pub fn clear(&mut self) {
        for (_, w) in std::mem::take(&mut self.going) {
            let last = w.file.is_none();
            drop(w.file);
            if !last {
                let _ = std::fs::remove_file(&w.part);
            }
        }
        self.known = false;
    }
    /// a PC is forgotten: so is what came from it. (The files stay where they are). `last`: there is no other PC
    pub fn forget(&mut self, pc: &str, last: bool) {
        self.here.retain(|_, x| x.3 != pc && !(last && x.3.is_empty()));
        self.write();
    }
    #[cfg(not(target_os = "android"))]
    pub(super) fn show(&mut self, key: &str, x: Option<Save>) {
        self.going.remove(key);
        self.here.remove(key);
        let way = |got, of, lost, file| Way { run: 0, name: "x".into(), part: self.dir.join("none"), file, got, of, lost, tries: 0 };
        match x {
            Some(Save::Going { got, of, waits }) => _ = self.going.insert(key.into(), way(got, of, waits, std::fs::File::open(std::env::current_exe().unwrap_or_default()).ok())),
            Some(Save::Last) => _ = self.going.insert(key.into(), way(1, 1, false, None)),
            Some(Save::Here) => _ = self.here.insert(key.into(), ("shown".into(), "x".into(), 0, String::new())),
            None => {}
        }
    }
}

/// the PC's name for a file as one that every phone and PC can keep: a name only, no place, no signs that hide what it is
pub fn safe_name(n: &str) -> String {
    let n = n.rsplit(['/', '\\']).next().unwrap_or("");
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}');
    let n: String = n.chars().filter(|c| !hidden(*c)).map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let n = n.trim().trim_matches('.').trim_end();
    let (stem, ext) = match n.rsplit_once('.') {
        Some((a, b)) if !a.is_empty() && b.chars().count() <= 12 => (a, format!(".{}", b)),
        _ => (n, String::new()),
    };
    let stem: String = stem.chars().take(100).collect();
    let stem = stem.trim_end();
    let up = stem.split('.').next().unwrap_or("").to_ascii_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&up.as_str()) || up.len() == 4 && (up.starts_with("COM") || up.starts_with("LPT")) && up.ends_with(|c: char| c.is_ascii_digit());
    format!("{}{}{}", if device { "_" } else { "" }, if stem.is_empty() { "file" } else { stem }, ext)
}

impl PhoneApp {
    /// the owner wants this file here
    pub(super) fn save(&mut self, sid: &str, made: bool, f: &Att) {
        let k = key(sid, made, f);
        if self.saves.going.contains_key(&k) {
            return;
        }
        if let Err(e) = self.plat.can_keep() {
            return self.toast(e, false);
        }
        if !self.can("save") {
            let t = format!("{} is not connected", self.pc_name());
            return self.toast(t, false);
        }
        self.saves.run += 1;
        let run = self.saves.run;
        let part = self.saves.dir.join(format!("{}.part", run));
        let file = std::fs::create_dir_all(&self.saves.dir).and_then(|_| std::fs::File::create(&part));
        let Ok(file) = file else {
            return self.toast(format!("This {} has no room for it.", self.plat.this()), false);
        };
        self.saves.here.remove(&k);
        self.saves.going.insert(k.clone(), Way { run, name: safe_name(&f.name), part, file: Some(file), got: 0, of: f.bytes, lost: false, tries: 0 });
        self.save_ask(&k);
    }
    fn save_ask(&self, k: &str) {
        let Some(w) = self.saves.going.get(k) else { return };
        let l: Vec<&str> = k.split('|').collect();
        let [sid, what, id, ..] = l[..] else { return };
        self.net.call(&format!("save:{}:{}", w.run, k), "file", json!({"sid": sid, what: id, "at": w.got}));
    }
    pub(super) fn save_stop(&mut self, k: &str) {
        self.saves.then.take_if(|t| t == k);
        if self.saves.going.get(k).is_some_and(|w| w.file.is_some()) {
            if let Some(w) = self.saves.going.remove(k) {
                drop(w.file);
                let _ = std::fs::remove_file(&w.part);
            }
        }
    }
    /// a piece came
    pub(super) fn on_save(&mut self, tag: &str, r: Result<Value, String>) {
        let Some((run, k)) = tag.split_once(':') else { return };
        let up = matches!(self.conn, Conn::Up { .. });
        let Some(w) = self.saves.going.get_mut(k).filter(|w| w.run.to_string() == run) else { return };
        let Some(file) = w.file.as_mut() else { return };
        let v = match r {
            Ok(v) => v,
            Err(e) if crate::net::lost(&e) => {
                // (a slow link, or none: with none it goes on by itself later)
                w.tries += 1;
                w.lost = !(up && w.tries <= TRIES);
                if !w.lost {
                    self.save_ask(k);
                }
                return;
            }
            // the PC looks a file up again when nobody asked on for a while
            Err(e) if w.got > 0 && e.contains("from its start") => {
                use std::io::Seek;
                let ok = file.set_len(0).and_then(|_| file.rewind());
                if ok.is_ok() {
                    w.got = 0;
                    return self.save_ask(k);
                }
                return self.save_failed(k, e);
            }
            Err(e) => return self.save_failed(k, e),
        };
        let (at, of) = (v["at"].as_u64().unwrap_or(u64::MAX), v["of"].as_u64().unwrap_or(0));
        if at < w.got {
            // (a piece asked for twice)
            return;
        }
        let b = pics::unbase64(s(&v, "data")).filter(|b| at == w.got && (!b.is_empty() || of == 0) && w.got + b.len() as u64 <= of && (w.got == 0 || w.of == of));
        let Some(b) = b else { return self.save_failed(k, "it did not arrive completely. Save it again.".into()) };
        if file.write_all(&b).is_err() {
            let e = format!("this {} has no room for it.", self.plat.this());
            return self.save_failed(k, e);
        }
        (w.got, w.of, w.tries, w.lost) = (w.got + b.len() as u64, of, 0, false);
        if w.got < of {
            return self.save_ask(k);
        }
        // whole. (The thread has the file closed)
        w.file = None;
        let (plat, part, name, run, k) = (self.plat.clone(), w.part.clone(), w.name.clone(), w.run, k.to_string());
        let (done, ctx, pc) = (self.saves.done.clone(), self.ctx.clone(), self.pc_id());
        std::thread::spawn(move || {
            let r = plat.keep(&part, &name);
            let _ = std::fs::remove_file(&part);
            done.lock().unwrap_or_else(|e| e.into_inner()).push((run, k, pc, r));
            ctx.request_repaint();
        });
    }
    fn save_failed(&mut self, k: &str, why: String) {
        let name = self.saves.going.get(k).map(|w| w.name.clone()).unwrap_or_default();
        self.save_stop(k);
        self.toast(format!("{}: {}", name, why), false);
    }
    /// what the threads have put away since the last picture
    pub(super) fn saves_tick(&mut self) {
        let l = std::mem::take(&mut *self.saves.done.lock().unwrap_or_else(|e| e.into_inner()));
        for (run, k, pc, r) in l {
            // (it lies there also when another PC was opened meanwhile)
            let name = self.saves.going.get(&k).filter(|w| w.run == run).map(|w| w.name.clone());
            if name.is_some() {
                self.saves.going.remove(&k);
            }
            match r {
                Ok(at) => {
                    self.saves.here.insert(k.clone(), (at, name.unwrap_or_default(), now_ms(), pc));
                    self.saves.write();
                    self.toast("Saved in Downloads", true);
                    if self.saves.then.take_if(|t| *t == k).is_some() && matches!(&self.screen, Screen::Session(s) if k.starts_with(&format!("{}|", s))) {
                        self.saved_open(&k, false);
                    }
                }
                Err(e) => {
                    self.saves.then.take_if(|t| *t == k);
                    self.toast(e, false);
                }
            }
        }
    }
    /// the link is back
    pub(super) fn saves_back(&mut self) {
        self.saves.known = self.can("save");
        let l: Vec<String> = self.saves.going.iter_mut().filter(|(_, w)| w.lost && w.file.is_some()).map(|(k, w)| ((w.lost, w.tries) = (false, 0), k.clone()).1).collect();
        l.iter().for_each(|k| self.save_ask(k));
    }
    /// open or share what lies on this phone
    pub(super) fn saved_open(&mut self, k: &str, share: bool) {
        let Some((at, name, ..)) = self.saves.here.get(k).cloned() else { return };
        let r = if share { self.plat.kept_share(&at, &name) } else { self.plat.kept_open(&at, &name) };
        if let Err(e) = r {
            if e == platform::GONE {
                self.saves.here.remove(k);
                self.saves.write();
            }
            self.toast(e, false);
        }
    }
    /// what the button of a saved file says
    fn open_word(&self, name: &str) -> &'static str {
        match () {
            _ if self.plat.pc => "Show in folder",
            // (short: beside it stands Share)
            _ if crate::platform::is_app(name) => "Show",
            _ => "Open",
        }
    }
    /// what is to be said about a file under its name
    fn save_words(&self, st: &Option<Save>, bytes: u64) -> String {
        match st {
            None => files::size(bytes),
            Some(Save::Going { waits: true, .. }) => "Goes on when the PC is connected".into(),
            Some(Save::Going { got, of, .. }) => format!("{} of {}", files::size(*got), files::size(*of)),
            Some(Save::Last) => "Almost there".into(),
            Some(Save::Here) => format!("{}, saved", files::size(bytes)),
        }
    }
    /// a file as a card: its name, how large it is, and what brings it here, opens it and shares it
    pub(super) fn file_card(&mut self, ui: &mut Ui, sid: &str, made: bool, f: &Att, w: f32) {
        let k = key(sid, made, f);
        let st = self.saves.state(&k);
        let p = ui.painter().clone();
        // a web page opens in the app's own reader, with all that belongs to it: nothing has to be saved for that
        let page = made && self.can("pagefile") && files::is_page(&f.name) && matches!(st, None | Some(Save::Here));
        let whose = format!("sid:{}", sid);
        let coming = page && self.read.get(&format!("{}|made-{}|0", whose, f.id)).is_some_and(|(whole, _)| !whole);
        let word = match &st {
            _ if coming => "Opening",
            _ if page => "Open",
            None => "Save",
            Some(Save::Going { .. }) => "Stop",
            Some(Save::Last) => "",
            Some(Save::Here) => self.open_word(&f.name),
        };
        let t = galley(&p, word, strong(15.0), TEXT(), 160.0);
        let share = st == Some(Save::Here) && self.plat.can_share();
        let keep = page && st.is_none();
        let side = if word.is_empty() { STEP } else { STEP + t.size().x + 36.0 } + if share || keep { 44.0 } else { 0.0 };
        let room = w - 74.0 - side - 12.0;
        // (a name has room for three lines; the end of a longer one is under the finger)
        let mut l = rich::block(&p, &f.name, strong(15.5), TEXT(), room);
        if l.size().y > 70.0 {
            l = rich::line(&p, &f.name, strong(15.5), TEXT(), room);
        }
        let below = rich::line(&p, &self.save_words(&st, f.bytes), sans(13.5), MUTED(), room);
        let words = l.size().y + 3.0 + below.size().y;
        let going = matches!(st, Some(Save::Going { .. } | Save::Last));
        let h = (words + 24.0).max(74.0) + if going { 8.0 } else { 0.0 };
        let (r, resp) = ui.allocate_exact_size(vec2(w, h), if going { Sense::hover() } else { Sense::click() });
        let down = !going && resp.is_pointer_button_down_on();
        p.rect_filled(r, BOX, if down { BG3() } else { BG2() });
        let mid = r.top() + (h - if going { 8.0 } else { 0.0 }) / 2.0;
        let b = Rect::from_center_size(pos2(r.left() + 37.0, mid), Vec2::splat(50.0));
        p.rect_filled(b, SMALL, over(BG2(), ACCENT(), 0.16));
        icon(&p, if files::kind_of(&f.name) == "picture" { Ic::Photo } else { Ic::File }, b.center(), 25.0, ACCENT());
        l.paint(&p, pos2(r.left() + 74.0, mid - words / 2.0));
        below.paint(&p, pos2(r.left() + 74.0, mid + words / 2.0 - below.size().y));
        let o = Rect::from_min_size(pos2(r.right() - STEP - t.size().x - 36.0, mid - 20.0), vec2(t.size().x + 36.0, 40.0));
        let main = if going && !word.is_empty() { ui.interact(o, ui.id().with(("stop", &k)), Sense::click()) } else { resp };
        if !word.is_empty() {
            p.rect_filled(o, half(o), if main.is_pointer_button_down_on() { LINE() } else { BG3() });
            p.galley(o.center() - t.size() / 2.0, t, TEXT());
            main.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", word, f.name)));
            self.spots.borrow_mut().insert(format!("{} file", word.to_lowercase()), o);
        }
        if going {
            let bar = Rect::from_min_max(pos2(r.left() + 12.0, r.bottom() - 13.0), pos2(r.right() - 12.0, r.bottom() - 9.0));
            let part = match &st {
                Some(Save::Going { got, of, .. }) => *got as f32 / (*of).max(1) as f32,
                _ => 1.0,
            };
            let part = ui.ctx().animate_value_with_time(egui::Id::NULL.with(("save", &k)), part, 0.2);
            p.rect_filled(bar, 2.0, BG3());
            p.rect_filled(Rect::from_min_size(bar.min, vec2((bar.width() * part).max(4.0), 4.0)), 2.0, ACCENT());
        }
        if keep {
            let c = pos2(o.left() - 26.0, mid);
            let sr = ui.interact(Rect::from_center_size(c, Vec2::splat(44.0)), ui.id().with(("keep", &k)), Sense::click());
            p.circle_filled(c, 20.0, if sr.is_pointer_button_down_on() { LINE() } else { BG3() });
            icon(&p, Ic::Down, c, 20.0, TEXT());
            sr.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Save {}", f.name)));
            if sr.clicked() {
                return self.file_press(sid, made, f);
            }
        }
        if share {
            let c = pos2(o.left() - 26.0, mid);
            let sr = ui.interact(Rect::from_center_size(c, Vec2::splat(44.0)), ui.id().with(("share", &k)), Sense::click());
            p.circle_filled(c, 20.0, if sr.is_pointer_button_down_on() { LINE() } else { BG3() });
            icon(&p, Ic::Share, c, 20.0, TEXT());
            sr.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Share {}", f.name)));
            if sr.clicked() {
                return self.saved_open(&k, true);
            }
        }
        if main.clicked() {
            match page {
                true if coming => {}
                true => self.open_page(&whose, &format!("made-{}", f.id), 0, &f.name),
                false => self.file_press(sid, made, f),
            }
        }
    }
    /// a touch on a file: it is fetched, the fetching is stopped, or what is here opens
    pub(super) fn file_press(&mut self, sid: &str, made: bool, f: &Att) {
        let k = key(sid, made, f);
        match self.saves.state(&k) {
            None => self.save(sid, made, f),
            Some(Save::Here) => self.saved_open(&k, false),
            _ => self.save_stop(&k),
        }
    }
    /// under a picture as large as the screen: save it, or open and share the saved one
    pub(super) fn photo_row(&mut self, ui: &mut Ui, at: egui::Pos2, sid: &str, made: bool, f: &Att) {
        let k = key(sid, made, f);
        let st = self.saves.state(&k);
        let word = match &st {
            None => "Save".to_string(),
            Some(Save::Going { got, of, .. }) => format!("Stop, {} %", got * 100 / (*of).max(1)),
            Some(Save::Last) => return,
            Some(Save::Here) => self.open_word(&f.name).into(),
        };
        let share = st == Some(Save::Here) && self.plat.can_share();
        let p = ui.painter().clone();
        let t = galley(&p, &word, strong(15.5), TEXT(), 200.0);
        let w = t.size().x + 44.0;
        let o = Rect::from_center_size(at - vec2(if share { 26.0 } else { 0.0 }, 0.0), vec2(w, 44.0));
        let resp = ui.interact(o, ui.id().with("photo save"), Sense::click());
        p.rect_filled(o, half(o), if resp.is_pointer_button_down_on() { LINE() } else { BG3() });
        p.galley(o.center() - t.size() / 2.0, t, TEXT());
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", word, f.name)));
        if share {
            let c = pos2(o.right() + 30.0, at.y);
            let sr = ui.interact(Rect::from_center_size(c, Vec2::splat(44.0)), ui.id().with("photo share"), Sense::click());
            p.circle_filled(c, 22.0, if sr.is_pointer_button_down_on() { LINE() } else { BG3() });
            icon(&p, Ic::Share, c, 21.0, TEXT());
            sr.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Share {}", f.name)));
            if sr.clicked() {
                self.saved_open(&k, true);
            }
        }
        if resp.clicked() {
            match st {
                None => self.save(sid, made, f),
                Some(Save::Here) => self.saved_open(&k, false),
                _ => self.save_stop(&k),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_only_a_name() {
        for (a, b) in [
            ("SkeletonDance-debug.apk", "SkeletonDance-debug.apk"),
            ("..\\..\\Windows\\x.exe", "x.exe"),
            ("/data/data/../a b.pdf", "a b.pdf"),
            ("photo\u{202E}gpj.exe", "photogpj.exe"),
            ("a:b?.txt", "a_b_.txt"),
            ("nul.txt", "_nul.txt"),
            ("com1", "_com1"),
            ("", "file"),
            ("...", "file"),
            ("  .hidden. ", "hidden"),
        ] {
            assert_eq!(safe_name(a), b, "{:?}", a);
        }
        let l = safe_name(&format!("{}.pdf", "x".repeat(400)));
        assert!(l.ends_with(".pdf") && l.len() == 104);
    }
}
