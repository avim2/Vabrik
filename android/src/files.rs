// Files for the next message: chosen in the system's own file picker (platform.rs) or dropped on the window, sent to the PC
// in pieces while the owner still writes (net.rs), and shown above the text with what the model that answers will get of
// each. What a device may send, and what becomes of it, is the PC's to decide (src\phonefiles.rs there).
use super::*;
use crate::net::{Step, Upload};
use crate::platform::Picked;
use std::fs::File;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, PartialEq, Debug)]
pub enum At {
    /// one file goes at a time
    Waiting,
    /// so many bytes are on the PC
    Going(u64),
    /// it is there, and the PC looks at it (what it is doing)
    Reading(String),
    /// what the model gets of it
    Ready(String),
    /// why; `lost`: only because the link ended, so it goes again by itself
    Failed { why: String, lost: bool },
}
pub struct Chip {
    n: u64,
    /// what the message is for: "sid:<session>" or "pid:<project>"
    place: String,
    pub name: String,
    pub bytes: Option<u64>,
    src: Arc<Mutex<File>>,
    /// the PC's number for it
    id: Option<String>,
    pub at: At,
    /// it was taken off while it was on its way
    off: Arc<AtomicBool>,
    /// it was read before: from its start again
    again: bool,
}
#[derive(Default)]
pub struct Files {
    pub chips: Vec<Chip>,
    next: u64,
    /// places asked about just now, and when to ask again
    asked: HashSet<String>,
    ask_at: f64,
    /// when a file that only the link stopped is tried again, if nothing else did (0: none waits)
    lost_at: f64,
    /// messages on their way: (what was asked, its text, its files), to put back if it does not go
    out: HashMap<String, (String, Vec<u64>)>,
}
impl Files {
    pub fn of<'a>(&'a self, place: &'a str) -> impl Iterator<Item = &'a Chip> {
        self.chips.iter().filter(move |c| c.place == place && !self.out.values().any(|(_, l)| l.contains(&c.n)))
    }
    /// may a message for this place go, with or without words?
    pub fn whole(&self, place: &str) -> bool {
        self.of(place).all(|c| matches!(c.at, At::Ready(_)))
    }
    fn add(&mut self, place: &str, p: Picked) {
        self.next += 1;
        self.chips.push(Chip { n: self.next, place: place.into(), name: p.name, bytes: p.bytes, src: Arc::new(Mutex::new(p.file)), id: None, at: At::Waiting, off: Default::default(), again: false });
    }
    /// the next file to send: one at a time, in the order they were chosen
    fn turn(&mut self) -> Option<Upload> {
        if self.chips.iter().any(|c| matches!(c.at, At::Going(_))) {
            return None;
        }
        let c = self.chips.iter_mut().find(|c| c.at == At::Waiting)?;
        c.at = At::Going(0);
        let again = std::mem::replace(&mut c.again, true);
        Some(Upload { n: c.n, to: target(&c.place), name: c.name.clone(), bytes: c.bytes, src: c.src.clone(), off: c.off.clone(), again })
    }
    /// what only the link stopped goes again
    fn back(&mut self) {
        self.lost_at = 0.0;
        self.chips.iter_mut().filter(|c| matches!(c.at, At::Failed { lost: true, .. })).for_each(|c| c.at = At::Waiting);
    }
    /// the same without being told that the link is back (it may have come back before the file knew it was gone). True: one waits
    fn back_soon(&mut self, now: f64) -> bool {
        if !self.chips.iter().any(|c| matches!(c.at, At::Failed { lost: true, .. })) {
            self.lost_at = 0.0;
            return false;
        }
        if self.lost_at == 0.0 {
            self.lost_at = now + 3.0;
        } else if now >= self.lost_at {
            self.back();
        }
        true
    }
    fn step(&mut self, n: u64, r: Result<Step, (String, bool)>) {
        let Some(c) = self.chips.iter_mut().find(|c| c.n == n) else { return };
        match r {
            Ok(Step::Id(id)) => c.id = Some(id),
            Ok(Step::Got(b)) => c.at = At::Going(b),
            Ok(Step::Done) => {
                c.at = At::Reading("Reading".into());
                self.ask_at = 0.0;
            }
            Err((why, lost)) => {
                c.id = None;
                c.at = At::Failed { why, lost };
            }
        }
    }
    /// what the PC says of a place's files
    fn answer(&mut self, place: &str, r: Result<Value, String>) {
        self.asked.remove(place);
        match r {
            Ok(v) => {
                // (those of a message that is on its way are the PC's already)
                let out: Vec<u64> = self.out.values().flat_map(|(_, l)| l.clone()).collect();
                for x in v["list"].as_array().into_iter().flatten() {
                    if let Some(c) = self.chips.iter_mut().find(|c| c.id.as_deref() == Some(s(x, "id")) && !out.contains(&c.n)) {
                        c.at = told(x);
                    }
                }
            }
            // (without a link, or with a slow one, the question is asked again)
            Err(e) if crate::net::lost(&e) => {}
            Err(e) => self.chips.iter_mut().filter(|c| c.place == place && matches!(c.at, At::Reading(_))).for_each(|c| c.at = At::Failed { why: e.clone(), lost: false }),
        }
    }
    /// the message goes to another place than was chosen before: its files do too
    fn moved(&mut self, old: &str, new: &str) {
        for c in self.chips.iter_mut().filter(|c| c.place == old) {
            c.off.store(true, Ordering::SeqCst);
            c.off = Default::default();
            c.again |= !matches!(c.at, At::Waiting);
            (c.place, c.id, c.at) = (new.into(), None, At::Waiting);
        }
    }
    /// a message goes out: the PC's numbers of its files. `key` is the action's name, `text` what comes back if it does not go
    fn ids(&mut self, key: &str, place: &str, text: &str) -> Vec<String> {
        let l: Vec<(u64, String)> = self.of(place).filter_map(|c| Some((c.n, c.id.clone()?))).collect();
        self.out.insert(key.into(), (text.into(), l.iter().map(|(n, _)| *n).collect()));
        l.into_iter().map(|(_, id)| id).collect()
    }
    /// it went (its files are part of it now), or it did not: its words are for the box again
    fn sent(&mut self, key: &str, ok: bool) -> Option<String> {
        let (text, l) = self.out.remove(key)?;
        if ok {
            self.chips.retain(|c| !l.contains(&c.n));
        }
        (!ok).then_some(text)
    }
}

/// "3.4 MB", as the PC writes it
pub fn size(b: u64) -> String {
    match b {
        0..1000 => format!("{} bytes", b),
        1000..1_000_000 => format!("{} KB", (b + 500) / 1000),
        _ => format!("{:.1} MB", b as f64 / 1e6),
    }
}
/// a web page: the app shows it itself
pub fn is_page(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".html") || n.ends_with(".htm")
}
/// the request's argument for a place
pub fn target(place: &str) -> Value {
    // "sid:<chat>", "pid:<project>", or "new:chat" for a chat that does not exist yet
    let (k, id) = place.split_once(':').unwrap_or(("sid", place));
    json!({k: id})
}
/// what one file of the PC's answer says about itself
fn told(v: &Value) -> At {
    let say = s(v, "say").to_string();
    match s(v, "state") {
        "ready" => At::Ready(format!("{}. {}", s(v, "line"), say)),
        "reading" => At::Reading(s(v, "now").to_string()),
        "coming" => At::Going(v["got"].as_u64().unwrap_or(0)),
        _ => At::Failed { why: say, lost: false },
    }
}

/// where a file comes from
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Origin {
    Files,
    Photos,
    /// taken now
    Camera,
}
impl PhoneApp {
    /// this PC's Vabrik takes files (one from before that does not know the request)
    pub(super) fn takes_files(&self) -> bool {
        self.can("files")
    }
    /// files are wanted
    pub(super) fn attach(&mut self, place: &str, from: Origin) {
        match &self.conn {
            Conn::Up { .. } if self.takes_files() => {
                let ctx = self.ctx.clone();
                let wake = move || ctx.request_repaint();
                let r = match from {
                    Origin::Files => self.plat.pick(place, wake),
                    Origin::Photos => self.plat.pick_photos(place, wake),
                    Origin::Camera => self.plat.take_photo(place, wake),
                };
                if let Err(e) = r {
                    self.toast(e, false);
                }
            }
            Conn::Up { name, .. } => {
                let t = format!("The Vabrik on {} is too old to take files from here. Update it there first.", name);
                self.toast(t, false);
            }
            _ => self.toast("Not connected to the PC. Files can be sent when it is connected again.", false),
        }
    }
    pub(super) fn add_file(&mut self, place: &str, p: Picked) {
        self.files.add(place, p);
    }
    /// what was picked or dropped since the last frame, the next file that may go, and how the PC gets on with the others
    pub(super) fn files_tick(&mut self, ctx: &egui::Context) {
        for (place, r) in self.plat.picked() {
            match r {
                Ok(p) => self.add_file(&place, p),
                Err(e) => self.toast(e, false),
            }
        }
        #[cfg(not(target_os = "android"))]
        if let Some(place) = self.place() {
            let l = ctx.input_mut(|i| std::mem::take(&mut i.raw.dropped_files));
            for f in l {
                match (crate::platform::open(f.path()), self.takes_files()) {
                    (Ok(p), true) => self.add_file(&place, p),
                    (Ok(_), false) => self.attach(&place, Origin::Files),
                    (Err(e), _) => self.toast(e, false),
                }
            }
        }
        if !self.takes_files() || self.files.chips.is_empty() {
            return;
        }
        let now = ctx.input(|i| i.time);
        if self.files.back_soon(now) {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        if let Some(u) = self.files.turn() {
            self.net.send(Cmd::Upload(u));
        }
        if self.files.chips.iter().any(|c| matches!(c.at, At::Reading(_))) {
            if now >= self.files.ask_at {
                self.files.ask_at = now + 0.7;
                let l: HashSet<String> = self.files.chips.iter().filter(|c| matches!(c.at, At::Reading(_))).map(|c| c.place.clone()).collect();
                l.iter().for_each(|p| self.files_ask(p));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }
    /// where the screen's message would go
    pub(super) fn place(&self) -> Option<String> {
        match &self.screen {
            Screen::Session(sid) => Some(format!("sid:{}", sid)),
            Screen::Project(pid) => Some(format!("pid:{}", pid)),
            // (a question for the web belongs to no project)
            Screen::Home => Some(self.at.as_ref().filter(|_| self.mode != Mode::Web).map_or("new:chat".into(), |pid| format!("pid:{}", pid))),
            _ => None,
        }
    }
    /// the next chat belongs to a project, or to none
    pub(super) fn set_where(&mut self, pid: Option<String>) {
        let old = self.place();
        if let Some(p) = pid.as_ref().filter(|p| self.can("team") && !self.teams.contains_key(*p)) {
            self.net.call(&format!("team:{}", p), "team", json!({"pid": p}));
        }
        self.at = pid;
        if let (Some(a), Some(b)) = (old, self.place()) {
            if a != b {
                self.files.moved(&a, &b);
                if let Some(t) = self.drafts.remove(&a) {
                    self.draft_add(&b, &t);
                }
            }
        }
        if let (Some(pid), true) = (self.at.clone(), self.can("team")) {
            self.net.call(&format!("team:{}", pid), "team", json!({"pid": pid}));
        }
    }
    /// ask the PC how it gets on with a place's files, and what the model there will get of them (another may answer by now)
    pub(super) fn files_ask(&mut self, place: &str) {
        let ids: Vec<&str> = self.files.of(place).filter(|c| matches!(c.at, At::Reading(_) | At::Ready(_))).filter_map(|c| c.id.as_deref()).collect();
        if ids.is_empty() || !self.takes_files() {
            return;
        }
        let mut a = target(place);
        a["ids"] = json!(ids);
        // (what a model gets of a file depends on the model, and here the PC cannot know which it will be)
        if let (true, Some(p)) = (self.can("chats") && !place.starts_with("sid:"), self.picks.get(place)) {
            a["model"] = json!({"provider": p.model.provider, "id": p.model.id});
        }
        if self.files.asked.insert(place.to_string()) {
            self.net.call(&format!("files:{}", place), "files", a);
        }
    }
    pub(super) fn on_files(&mut self, place: &str, r: Result<Value, String>) {
        self.files.answer(place, r);
    }
    /// a file on its way got a step further
    pub(super) fn on_step(&mut self, n: u64, r: Result<Step, (String, bool)>) {
        self.files.step(n, r);
    }
    /// the link is back: what it cut off goes again, and the PC may have started anew meanwhile
    pub(super) fn files_back(&mut self) {
        self.files.back();
        self.files.asked.clear();
        let l: HashSet<String> = self.files.chips.iter().map(|c| c.place.clone()).collect();
        l.iter().for_each(|p| self.files_ask(p));
    }
    /// a file that did not get there goes once more
    pub(super) fn file_again(&mut self, n: u64) {
        if let Some(c) = self.files.chips.iter_mut().find(|c| c.n == n) {
            c.at = At::Waiting;
        }
    }
    pub(super) fn file_off(&mut self, n: u64) {
        let Some(i) = self.files.chips.iter().position(|c| c.n == n) else { return };
        let c = self.files.chips.remove(i);
        // (one on its way is given up by its sender, which knows how far it came)
        c.off.store(true, Ordering::SeqCst);
        if let (Some(id), false) = (&c.id, matches!(c.at, At::Going(_))) {
            self.net.call("-", "upload", json!({"step": "drop", "id": id}));
        }
    }
    /// the link is made anew: messages that were on their way will get no answer. What was asked, and their words; the files stay
    pub(super) fn files_unsent(&mut self) -> Vec<(String, String)> {
        for c in self.files.chips.iter_mut().filter(|c| matches!(c.at, At::Going(_))) {
            std::mem::take(&mut c.off).store(true, Ordering::SeqCst);
            (c.id, c.at) = (None, At::Failed { why: "the link to the PC closed".into(), lost: true });
        }
        std::mem::take(&mut self.files.out).into_iter().map(|(k, (t, _))| (k, t)).collect()
    }
    /// another PC is opened: its files are none of this one's
    pub(super) fn files_clear(&mut self) {
        self.files.chips.iter().for_each(|c| c.off.store(true, Ordering::SeqCst));
        self.files = Files { next: self.files.next, ..Default::default() };
    }

    pub(super) fn file_ids(&mut self, key: &str, place: &str, text: &str) -> Vec<String> {
        self.files.ids(key, place, text)
    }
    pub(super) fn files_sent(&mut self, key: &str, ok: bool) -> Option<String> {
        self.files.sent(key, ok)
    }
    /// examples of every state, for the screenshots
    pub(super) fn files_show(&mut self, place: &str) {
        let Ok(f) = File::open(std::env::current_exe().unwrap_or_default()) else { return };
        let l = [
            ("IMG_20261224_183042.jpg", 3_400_000, At::Ready("Picture, 3.4 MB. Claude Opus 5.6 sees the picture, made smaller from 4032 x 3024 to 2576 x 1932".into())),
            ("scan.pdf", 800_000, At::Failed { why: "it could not be read here".into(), lost: false }),
            ("walkthrough.mp4", 48_000_000, At::Going(20_600_000)),
            ("Voice memo from the meeting about the checkout page.m4a", 9_800_000, At::Reading("Listening for speech, 1:30 of 12:05".into())),
            ("prices.xlsx", 41_000, At::Waiting),
        ];
        for (name, bytes, at) in l {
            let Ok(file) = f.try_clone() else { return };
            self.add_file(place, Picked { name: name.into(), bytes: Some(bytes), file });
            if let Some(c) = self.files.chips.last_mut() {
                c.at = at;
            }
        }
    }

    // ---------------------------------------------------------------- how they look
    /// the files of the next message: pictures as pictures, the rest by name. A press says what the model gets of it
    pub(super) fn files_view(&mut self, ui: &mut egui::Ui, place: &str) {
        use crate::theme::*;
        use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
        #[cfg(not(target_os = "android"))]
        if self.place().as_deref() == Some(place) && ui.input(|i| !i.raw.hovered_files.is_empty()) {
            muted(ui, "Drop the files to attach them", 14.0);
        }
        let l: Vec<(u64, String, Option<u64>, Option<String>, At)> = self.files.of(place).map(|c| (c.n, c.name.clone(), c.bytes, c.id.clone(), c.at.clone())).collect();
        if l.is_empty() {
            return;
        }
        let (mut off, mut again, mut say) = (None, None, None);
        // one row, however many they are: pushed aside with a finger
        egui::ScrollArea::horizontal().id_salt("files").scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                for (n, name, bytes, id, at) in &l {
                    let looks = kind_of(name) == "picture";
                    let bad = matches!(at, At::Failed { .. });
                    let w = if looks && !bad { 84.0 } else { 210.0 };
                    let (r, resp) = ui.allocate_exact_size(vec2(w, 84.0), Sense::click());
                    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
                    let p = ui.painter().clone();
                    p.rect_filled(r, BOX, BG3());
                    let ready = matches!(at, At::Ready(_));
                    let part = match (at, bytes) {
                        (At::Going(b), Some(n)) if *n > 0 => Some((*b as f32 / *n as f32).min(1.0)),
                        (At::Going(_) | At::Waiting, _) => Some(0.0),
                        _ => None,
                    };
                    let tex = match id.as_deref().filter(|_| ready && looks).and_then(|id| self.pic("up:", id, pics::SMALL)) {
                        Some(pics::Pic::Here(t)) => Some((t.id(), t.resolution_vec2())),
                        _ => None,
                    };
                    if let Some(t) = tex {
                        cover(ui, r, t, 16.0);
                    } else if looks && !bad {
                        icon(&p, Ic::Photo, r.center(), 26.0, MUTED());
                    } else {
                        icon(&p, if looks { Ic::Photo } else { Ic::File }, pos2(r.left() + 22.0, r.top() + 24.0), 21.0, if bad { BAD() } else { MUTED() });
                        let line = match at {
                            At::Waiting => "waits".to_string(),
                            At::Going(b) => bytes.map_or_else(|| size(*b), |n| format!("{} of {}", size(*b), size(n))),
                            At::Reading(now) => now.clone(),
                            At::Ready(_) => bytes.map(size).unwrap_or_default(),
                            At::Failed { lost: true, .. } => "sent when the PC is connected again".into(),
                            At::Failed { .. } => "not sent, press to try again".into(),
                        };
                        let g = p.layout(name.clone(), strong(13.5), TEXT(), w - 78.0);
                        // (two lines of a long name)
                        let q = p.with_clip_rect(Rect::from_min_size(pos2(r.left() + 40.0, r.top() + 12.0), vec2(w - 74.0, 36.0)));
                        q.galley(pos2(r.left() + 40.0, r.top() + 13.0), g, TEXT());
                        let g = galley(&p, &line, sans(12.5), if bad { BAD() } else { MUTED() }, w - 26.0);
                        p.galley(pos2(r.left() + 14.0, r.bottom() - 26.0), g, MUTED());
                    }
                    if let Some(f) = part {
                        let bar = Rect::from_min_max(pos2(r.left() + 14.0, r.bottom() - 9.0), pos2(r.right() - 14.0, r.bottom() - 6.0));
                        p.rect_filled(bar, half(bar), LINE());
                        let f = ui.ctx().animate_value_with_time(resp.id.with("part"), f, 0.25);
                        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * f, bar.height())), half(bar), ACCENT());
                    } else if matches!(at, At::Reading(_)) {
                        // the PC looks at it: a ring that turns
                        let t = ui.input(|i| i.time) as f32 * 4.0;
                        let c = if looks { r.center() } else { pos2(r.left() + 22.0, r.top() + 24.0) };
                        let l: Vec<egui::Pos2> = (0..=10).map(|i| c + 18.0 * egui::Vec2::angled(t + i as f32 * 0.16)).collect();
                        p.add(egui::Shape::line(l, Stroke::new(2.0, ACCENT())));
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
                    }
                    if bad {
                        p.rect_stroke(r, BOX, Stroke::new(1.0, over(BG3(), BAD(), 0.5)), StrokeKind::Inside);
                    }
                    let xr = Rect::from_center_size(pos2(r.right() - 16.0, r.top() + 16.0), vec2(38.0, 38.0));
                    let x = ui.interact(xr, resp.id.with("x"), Sense::click());
                    x.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Remove {} from the message", name)));
                    p.circle_filled(xr.center(), 11.0, if tex.is_some() { Color32::from_black_alpha(150) } else { LINE() });
                    icon(&p, Ic::Close, xr.center(), 15.0, TEXT());
                    let _ = Align2::CENTER_CENTER;
                    self.spots.borrow_mut().insert(format!("x:{}", name), xr);
                    if x.clicked() {
                        off = Some(*n);
                    } else if resp.clicked() {
                        match at {
                            At::Failed { lost: false, why } => {
                                again = Some(*n);
                                say = Some((format!("{}: {}", name, why), false));
                            }
                            At::Ready(t) => say = Some((format!("{}: {}", name, t), true)),
                            At::Failed { why, .. } => say = Some((format!("{}: {}", name, why), false)),
                            _ => {}
                        }
                    }
                }
            });
        });
        ui.add_space(TIGHT);
        if let Some(n) = off {
            self.file_off(n);
        }
        if let Some(n) = again {
            self.file_again(n);
        }
        if let Some((t, ok)) = say {
            self.toast(t, ok);
        }
    }
}
/// what a file is, by its name (the PC looks closer)
pub fn kind_of(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, e)| e.to_lowercase()).as_deref() {
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "heic" | "heif" | "avif" | "tif" | "tiff") => "picture",
        Some("mp4" | "mov" | "mkv" | "webm" | "avi" | "m4v" | "3gp") => "video",
        Some("mp3" | "m4a" | "wav" | "ogg" | "opus" | "flac" | "aac") => "sound",
        Some("pdf") => "pdf",
        _ => "other",
    }
}
/// a picture that fills a tile; what does not fit is cut off at the sides
pub fn cover(ui: &egui::Ui, r: egui::Rect, (tex, size): (egui::TextureId, egui::Vec2), round: f32) {
    let k = (r.width() / size.x.max(1.0)).max(r.height() / size.y.max(1.0));
    let part = egui::vec2((r.width() / k / size.x.max(1.0)).min(1.0), (r.height() / k / size.y.max(1.0)).min(1.0));
    let uv = egui::Rect::from_center_size(egui::pos2(0.5, 0.5), part);
    egui::Image::new((tex, r.size())).uv(uv).corner_radius(round).paint_at(ui, r);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_pc_says_of_a_file() {
        assert_eq!(told(&json!({"state": "ready", "line": "Picture, 2 KB", "say": "M sees the picture"})), At::Ready("Picture, 2 KB. M sees the picture".into()));
        assert_eq!(told(&json!({"state": "coming", "got": 5})), At::Going(5));
        for st in ["bad", "gone", "something newer"] {
            assert_eq!(told(&json!({"state": st, "say": "why"})), At::Failed { why: "why".into(), lost: false });
        }
        assert_eq!((target("sid:a:b"), target("pid:p")), (json!({"sid": "a:b"}), json!({"pid": "p"})));
        assert_eq!([size(7), size(2_048), size(3_400_000)], ["7 bytes", "2 KB", "3.4 MB"]);
    }

    fn some(f: &mut Files, place: &str, name: &str) -> u64 {
        f.add(place, Picked { name: name.into(), bytes: Some(1), file: File::open(std::env::current_exe().unwrap()).unwrap() });
        f.next
    }
    fn come(f: &mut Files, n: u64, id: &str) {
        assert_eq!(f.turn().map(|u| u.n), Some(n));
        assert!(f.turn().is_none(), "two files at a time");
        f.step(n, Ok(Step::Id(id.into())));
        f.step(n, Ok(Step::Done));
        f.answer("sid:s", Ok(json!({"list": [{"id": id, "state": "ready", "line": "a", "say": "b"}]})));
    }
    #[test]
    fn a_message_waits_for_its_files_and_gets_them_back_when_it_does_not_go() {
        let mut f = Files::default();
        let (a, b, c) = (some(&mut f, "sid:s", "a"), some(&mut f, "sid:s", "b"), some(&mut f, "pid:p", "c"));
        come(&mut f, a, "1");
        assert!(!f.whole("sid:s"));
        come(&mut f, b, "2");
        assert!(f.whole("sid:s") && !f.whole("pid:p") && f.whole("sid:other"));
        assert_eq!(f.ids("send", "sid:s", "words"), ["1", "2"]);
        // on their way they are off the box, and one picked meanwhile is for the next message
        assert_eq!(f.of("sid:s").count(), 0);
        let d = some(&mut f, "sid:s", "d");
        f.answer("sid:s", Ok(json!({"list": [{"id": "1", "state": "gone", "say": "x"}]})));
        assert_eq!(f.sent("send", false).as_deref(), Some("words"));
        assert_eq!(f.of("sid:s").map(|c| c.n).collect::<Vec<_>>(), [a, b, d]);
        assert!(matches!(f.chips[0].at, At::Ready(_)));
        f.chips.retain(|c| c.n != d);
        f.ids("send", "sid:s", "words");
        assert_eq!(f.sent("send", true), None);
        assert_eq!(f.chips.iter().map(|c| c.n).collect::<Vec<_>>(), [c]);
    }
    #[test]
    fn a_file_the_link_stopped_goes_again_from_its_start() {
        let mut f = Files::default();
        let (a, b) = (some(&mut f, "sid:s", "a"), some(&mut f, "sid:s", "b"));
        assert!(!f.turn().unwrap().again);
        f.step(a, Err(("the link to the PC closed".into(), true)));
        // at once when the link is back, or a little later if that was missed; one the PC refused stays as it is
        assert!(f.back_soon(10.0) && matches!(f.chips[0].at, At::Failed { .. }));
        assert!(f.back_soon(12.0) && matches!(f.chips[0].at, At::Failed { .. }));
        assert!(f.back_soon(13.1) && f.chips[0].at == At::Waiting);
        let u = f.turn().unwrap();
        assert!(u.n == a && u.again);
        f.step(a, Err(("no room".into(), false)));
        f.back();
        assert!(!f.back_soon(99.0) && matches!(f.chips[0].at, At::Failed { lost: false, .. }));
        assert_eq!(f.turn().map(|u| u.n), Some(b));
    }
}
