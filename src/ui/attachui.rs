// Files for the next message (attach.rs): the row of them above the text, the + button, what is dropped on the window or
// pasted into the box, and how they are shown in the conversation. Under the row stands what the model that answers will
// not get as one would expect ("... cannot see pictures. It gets the text in this one"), before anything is sent.
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::attach::{self, Can};
use crate::util::str_of;
use eframe::egui::{self, Color32, Event, Key, Rect, Sense, Ui, pos2, vec2};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use vabrik_phone::zoom::Zoom;

pub struct Chip {
    n: u64,
    pub name: String,
    /// what is being done with it right now
    now: Arc<Mutex<String>>,
    pub info: Option<Value>,
}
#[derive(Default)]
pub struct AttUi {
    pub chips: Vec<Chip>,
    pub(super) picking: bool,
    /// files that could not be taken in, and why
    pub notes: Vec<String>,
    /// what the model of the open chat can take, whether the chat stays on this PC, and when that was looked up
    can: Option<(String, f64, Can, bool)>,
    v_down: bool,
}
/// one row of numbers for all message boxes: a file that is read belongs to one chip only, wherever that is by then
fn next() -> u64 {
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
    N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}
impl AttUi {
    /// nothing in it that would be missed
    pub(super) fn blank(&self) -> bool {
        self.chips.is_empty() && self.notes.is_empty() && !self.picking
    }
    pub(super) fn join(&mut self, o: AttUi) {
        self.chips.extend(o.chips);
        self.notes.extend(o.notes);
        self.picking |= o.picking;
    }
    pub(super) fn ids(&self) -> Vec<String> {
        self.chips.iter().filter_map(|c| c.info.as_ref()).map(|a| str_of(a, "id").to_string()).collect()
    }
    /// files that are kept already
    pub(super) fn known<'a>(&mut self, cfg: &crate::util::Config, ids: impl Iterator<Item = &'a str>) {
        for i in ids {
            match attach::info(cfg, i) {
                Some(a) => self.chips.push(Chip { n: next(), name: str_of(&a, "name").into(), now: Default::default(), info: Some(a) }),
                None => self.notes.push("A file of this message is no longer kept. Add it again.".into()),
            }
        }
    }
    pub fn reading(&self) -> bool {
        self.chips.iter().any(|c| c.info.is_none())
    }
    /// takes out what is still being read, and gives its names
    pub fn unread(&mut self) -> Vec<String> {
        let l = self.chips.iter().filter(|c| c.info.is_none()).map(|c| c.name.clone()).collect();
        self.chips.retain(|c| c.info.is_some());
        l
    }
    fn infos(&self) -> Vec<Value> {
        self.chips.iter().filter_map(|c| c.info.clone()).collect()
    }
}

/// a picture from disk, kept for as long as the window lives
pub fn pic(ctx: &egui::Context, path: &str) -> Option<egui::TextureHandle> {
    let id = egui::Id::new(("att-pic", path));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(id)) {
        return t;
    }
    let t = crate::media::picture(std::path::Path::new(path), 256).ok().map(|(p, ..)| ctx.load_texture(path, egui::ColorImage::from_rgba_unmultiplied([p.w as usize, p.h as usize], &p.rgba), egui::TextureOptions::LINEAR));
    ctx.data_mut(|d| d.insert_temp(id, t.clone()));
    t
}
/// a file that can be shown as a picture
pub fn has_pic(ctx: &egui::Context, a: &Value) -> bool {
    str_of(a, "kind") == "picture" && !str_of(a, "small").is_empty() && pic(ctx, str_of(a, "small")).is_some()
}
/// a sent picture, filling `size` (its middle part), with round corners; a click shows it large
pub fn thumb(ui: &mut Ui, a: &Value, size: egui::Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let Some(t) = pic(ui.ctx(), str_of(a, "small")) else { return resp };
    let [w, h] = t.size().map(|x| x.max(1) as f32);
    let k = (size.x / w).max(size.y / h);
    let (u, v) = ((size.x / (w * k)).min(1.0), (size.y / (h * k)).min(1.0));
    let uv = Rect::from_center_size(pos2(0.5, 0.5), vec2(u, v));
    let hot = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
    ui.painter().add(egui::epaint::RectShape::filled(rect, BOX, egui::Color32::WHITE).with_texture(t.id(), uv));
    if hot > 0.0 {
        ui.painter().rect_filled(rect, BOX, dim((40.0 * hot) as u8));
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Show {} large", str_of(a, "name"))));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// a picture that a model looked at (seen.rs), as wide as there is room; a click shows it large. The last few stay ready to be drawn
pub fn wide(ui: &mut Ui, path: &str, name: &str, p: &Value) -> egui::Response {
    const READY: usize = 12;
    let id = egui::Id::new("seen-pics");
    let now = ui.ctx().cumulative_pass_nr();
    let mut l: Vec<(String, Option<egui::TextureHandle>, u64)> = ui.ctx().data(|d| d.get_temp(id)).unwrap_or_default();
    let t = match l.iter().position(|x| x.0 == path) {
        Some(i) => l.remove(i),
        None => {
            let t = crate::media::picture(std::path::Path::new(path), 1200).ok();
            (path.to_string(), t.map(|(p, ..)| ui.ctx().load_texture(path, egui::ColorImage::from_rgba_unmultiplied([p.w as usize, p.h as usize], &p.rgba), egui::TextureOptions::LINEAR)), now)
        }
    };
    let tex = t.1.clone();
    l.push((t.0, t.1, now));
    // (those of this picture of the window and the one before it stay, however many there are: they would be read from the disk again for each)
    let old = l.len().saturating_sub(READY);
    let old = l.iter().take(old).take_while(|x| x.2 + 1 < now).count();
    l.drain(..old);
    ui.ctx().data_mut(|d| d.insert_temp(id, l));
    let Some(t) = tex else { return ui.label(egui::RichText::new("This picture cannot be shown.").font(sans(12.5)).color(MUTED())) };
    let (w, h) = (p["w"].as_f64().unwrap_or(1.0).max(1.0) as f32, p["h"].as_f64().unwrap_or(1.0).max(1.0) as f32);
    let k = (ui.available_width().min(640.0) / w).min(420.0 / h).min(1.0);
    let r = ui.add(egui::Image::new((t.id(), vec2(w * k, h * k))).corner_radius(SMALL).sense(Sense::click()));
    r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Show {} large", name)));
    probe("seen", &r);
    r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Show it large")
}
/// the open picture
#[derive(Clone)]
struct Open {
    tex: Option<egui::TextureHandle>,
    /// how many dots the file has, and how many of them are in `tex`
    px: egui::Vec2,
    has: f32,
    zoom: Zoom,
    /// a copy with more dots, made beside the window once it is looked at that closely
    more: Option<Arc<Mutex<Option<egui::ColorImage>>>>,
    /// the row below it is this wide
    row: f32,
}
/// as many dots as the first copy has on its longer side, and as many as the sharper one has altogether
const FIRST: u32 = 2048;
const MOST: f32 = 36e6;
fn read(path: &str, side: u32) -> Option<(egui::ColorImage, egui::Vec2)> {
    let (p, w, h, _) = crate::media::picture(std::path::Path::new(path), side).ok()?;
    Some((egui::ColorImage::from_rgba_unmultiplied([p.w as usize, p.h as usize], &p.rgba), vec2(w as f32, h as f32)))
}
impl Open {
    fn of(ctx: &egui::Context, a: &Value) -> Open {
        // the file itself; the small copy when it is gone or cannot be read
        let (tex, px) = match read(str_of(a, "path"), FIRST) {
            Some((i, px)) => (Some(ctx.load_texture("att-large", i, egui::TextureOptions::LINEAR)), px),
            None => pic(ctx, str_of(a, "small")).map_or((None, vec2(1.0, 1.0)), |t| (Some(t.clone()), t.size_vec2())),
        };
        Open { has: tex.as_ref().map_or(1.0, |t| t.size_vec2().x), tex, px, zoom: Zoom::default(), more: None, row: 0.0 }
    }
    /// `shown`: how wide it stands on the screen now, in the screen's own dots
    fn sharper(&mut self, ctx: &egui::Context, path: &str, shown: f32) {
        let Some(m) = &self.more else {
            if shown > self.has * 1.1 && self.px.x > self.has * 1.1 {
                let most = ctx.input(|i| i.max_texture_side).min(8192) as f32;
                let side = (self.px * (MOST / (self.px.x * self.px.y)).sqrt().min(1.0)).max_elem().min(most) as u32;
                let (to, ctx, path) = (Arc::new(Mutex::new(None)), ctx.clone(), path.to_string());
                self.more = Some(to.clone());
                std::thread::spawn(move || {
                    if let Some((i, _)) = read(&path, side) {
                        *to.lock().unwrap_or_else(|e| e.into_inner()) = Some(i);
                        ctx.request_repaint();
                    }
                });
            }
            return;
        };
        if let Some(i) = m.lock().unwrap_or_else(|e| e.into_inner()).take() {
            self.has = i.size()[0] as f32;
            self.tex = Some(ctx.load_texture("att-sharp", i, egui::TextureOptions::LINEAR));
        }
    }
}
/// a picture over the whole window: the mouse wheel makes it larger where the pointer is, holding the button moves it, a double click goes
/// to its own size and back; + and - and 0 do it by hand. A click beside it, or Esc, closes it. (closed, show it in Explorer, one further)
/// `among`: which one it is of those that belong together, and how many they are. The arrows go from one to the next: buttons, and keys
pub fn large(ctx: &egui::Context, a: &Value, among: Option<(usize, usize)>) -> (bool, bool, isize) {
    let (mut shut, mut show, mut go) = (false, false, 0);
    let among = among.filter(|x| x.1 > 1);
    let ends = among.map_or((true, true), |(n, all)| (n == 0, n + 1 == all));
    let id = egui::Id::new(("att-large", str_of(a, "path")));
    let mut o = ctx.data(|d| d.get_temp::<Open>(id)).unwrap_or_else(|| Open::of(ctx, a));
    let ppp = ctx.pixels_per_point();
    let r = egui::Modal::new(egui::Id::new("picture")).backdrop_color(dim(200)).frame(egui::Frame::new()).show(ctx, |ui| {
        let room = (ctx.content_rect().size() - vec2(64.0, 120.0)).max(vec2(80.0, 80.0));
        let (area, r) = ui.allocate_exact_size(room, Sense::click_and_drag());
        let from = area.center();
        // the whole of it, never larger than it is
        let whole = o.px * (room.x / o.px.x).min(room.y / o.px.y).min(1.0);
        let own = o.px.x / (whole.x * ppp);
        let most = (own * 8.0).max(4.0);
        let step = |o: &mut Open, f: f32| o.zoom.go((o.zoom.k * f).min(most), egui::Vec2::ZERO);
        if let Some(t) = o.tex.clone() {
            let (turn, pinch, dt, at) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta(), i.stable_dt, i.pointer.hover_pos()));
            if let Some(at) = at.filter(|_| r.contains_pointer()) {
                let f = pinch * (turn / 200.0).exp();
                if f != 1.0 {
                    o.zoom.by(f, at - from, most);
                }
            }
            if r.dragged() {
                o.zoom.moved(r.drag_delta());
            }
            let shown = |o: &Open| Rect::from_center_size(from + o.zoom.mid, whole * o.zoom.k);
            if let Some(at) = r.interact_pointer_pos().filter(|_| r.clicked()) {
                if r.double_clicked() {
                    o.zoom.go(if o.zoom.on() { 1.0 } else if own > 1.05 { own } else { 2.5 }, at - from);
                } else {
                    shut |= !shown(&o).contains(at);
                }
            }
            for k in ui.input(|i| i.events.iter().filter_map(|e| if let Event::Key { key, pressed: true, .. } = e { Some(*key) } else { None }).collect::<Vec<_>>()) {
                match k {
                    Key::Plus | Key::Equals => step(&mut o, 1.5),
                    Key::Minus => step(&mut o, 1.0 / 1.5),
                    Key::Num0 => o.zoom.go(1.0, egui::Vec2::ZERO),
                    _ => {}
                }
            }
            if o.zoom.tick(dt, most, whole, area.translate(-from.to_vec2())) {
                ctx.request_repaint();
            }
            o.sharper(ctx, str_of(a, "path"), whole.x * o.zoom.k * ppp);
            let b = shown(&o);
            let mut on = ui.new_child(egui::UiBuilder::new().max_rect(area));
            on.set_clip_rect(area);
            let round = f32::from(BOX) * (2.0 - o.zoom.k).clamp(0.0, 1.0);
            egui::Image::new((o.tex.as_ref().unwrap_or(&t).id(), b.size())).corner_radius(round).paint_at(&on, b);
            probe("picture", &ui.interact(b.intersect(area), ui.scope_id().with("shown"), Sense::hover()));
            if o.zoom.on() && r.contains_pointer() {
                ctx.set_cursor_icon(if r.dragged() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
            }
        }
        // (the keys also work while it is looked at closely: the next one begins as a whole)
        for (n, key, end) in [(-1, Key::ArrowLeft, ends.0), (1, Key::ArrowRight, ends.1)] {
            if !end && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, key)) {
                go = n;
            }
        }
        ui.add_space(GAP);
        ui.horizontal(|ui| {
            ui.add_space(((room.x - o.row) / 2.0).max(0.0));
            let row = ui.horizontal(|ui| {
                if let Some((n, all)) = among {
                    egui::Frame::new().fill(BG3()).corner_radius(SHEET).show(ui, |ui| {
                        let b = icon_button(ui, !ends.0, ic::LEFT, false, "The picture before this one. The left arrow key does it too");
                        probe("picture:before", &b);
                        if b.clicked() {
                            go = -1;
                        }
                        ui.add_sized(vec2(48.0, 20.0), egui::Label::new(egui::RichText::new(format!("{} of {}", n + 1, all)).font(sans(12.5)).color(TEXT())).selectable(false));
                        let b = icon_button(ui, !ends.1, ic::RIGHT, false, "The next picture. The right arrow key does it too");
                        probe("picture:next", &b);
                        if b.clicked() {
                            go = 1;
                        }
                    });
                }
                if o.tex.is_some() {
                    // (on a ground of their own, as the buttons have: what lies under the veil still shows a little)
                    egui::Frame::new().fill(BG3()).corner_radius(SHEET).show(ui, |ui| {
                        let b = icon_button(ui, o.zoom.k > 1.0, ic::MINUS, false, "Make the picture smaller. The mouse wheel does it too");
                        probe("picture:less", &b);
                        if b.clicked() {
                            step(&mut o, 1.0 / 1.5);
                        }
                        let now = format!("{:.0}%", 100.0 * o.zoom.k / own);
                        ui.add_sized(vec2(44.0, 20.0), egui::Label::new(egui::RichText::new(now).font(sans(12.5)).color(TEXT())).selectable(false));
                        let b = icon_button(ui, o.zoom.k < most, ic::ADD, false, "Make the picture larger. The mouse wheel does it too, and holding the mouse button moves the picture");
                        probe("picture:more", &b);
                        if b.clicked() {
                            step(&mut o, 1.5);
                        }
                    });
                    let b = button(ui, o.zoom.on(), "Whole picture");
                    probe("picture:whole", &b);
                    if b.clicked() {
                        o.zoom.go(1.0, egui::Vec2::ZERO);
                    }
                }
                // (the trial picture of a setup is nobody's file)
                if !str_of(a, "id").is_empty() {
                    let b = button(ui, true, crate::os::SHOW);
                    probe("picture:show", &b);
                    show = b.clicked();
                }
                let b = button(ui, true, "Close");
                probe("picture:close", &b);
                shut |= b.clicked();
            });
            let w = row.response.rect.width();
            if (w - o.row).abs() > 0.5 {
                o.row = w;
                ctx.request_repaint();
            }
        });
    });
    shut |= r.should_close();
    ctx.data_mut(|d| if shut || go != 0 { d.remove::<Open>(id) } else { _ = d.insert_temp(id, o) });
    (shut, show, go)
}
/// how wide a file's chip is
pub const CHIP_W: f32 = 216.0;
fn sign(kind: &str) -> char {
    match kind {
        "sound" => ic::MIC,
        "video" => ic::PLAY,
        _ => ic::FILE,
    }
}

/// one file: its small picture or an icon, its name, one line under it, and with `x` a way to take it off
pub fn chip(ui: &mut Ui, name: &str, a: &Value, line: &str, x: bool) -> (egui::Response, bool) {
    let w = CHIP_W.min(ui.available_width().max(120.0));
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 44.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let p = ui.painter().clone();
    p.rect_filled(rect, SMALL, if resp.hovered() || resp.has_focus() { SELECTED() } else { MENU_HOVER() });
    let sq = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(36.0, 36.0));
    match Some(str_of(a, "small")).filter(|s| !s.is_empty()).and_then(|s| pic(ui.ctx(), s)) {
        Some(t) => {
            // the middle of the picture, as a square
            let [tw, th] = t.size().map(|v| v.max(1) as f32);
            let (u, v) = if tw > th { (th / tw / 2.0, 0.5) } else { (0.5, tw / th / 2.0) };
            let uv = Rect::from_min_max(egui::pos2(0.5 - u, 0.5 - v), egui::pos2(0.5 + u, 0.5 + v));
            p.add(egui::epaint::RectShape::filled(sq, SMALL, Color32::WHITE).with_texture(t.id(), uv));
        }
        None => {
            p.text(sq.center(), egui::Align2::CENTER_CENTER, sign(str_of(a, "kind")), icons(17.0), MUTED());
        }
    }
    let left = sq.right() + 8.0;
    let end = rect.right() - if x { 28.0 } else { 8.0 };
    let g = one_line(&p, name, sans(12.5), TEXT(), end - left);
    p.galley(egui::pos2(left, rect.top() + 6.0), g, TEXT());
    let g = one_line(&p, line, sans(11.5), MUTED(), end - left);
    p.galley(egui::pos2(left, rect.top() + 23.0), g, MUTED());
    let mut off = false;
    if x {
        let xr = Rect::from_center_size(egui::pos2(rect.right() - 15.0, rect.center().y), vec2(22.0, 22.0));
        let r = ui.interact(xr, resp.id.with("x"), Sense::click()).on_hover_text("Remove this file from the message");
        r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Remove {} from the message", name)));
        let hot = r.hovered() || r.has_focus();
        p.text(xr.center(), egui::Align2::CENTER_CENTER, ic::CLOSE, icons(10.0), if hot { TEXT() } else { MUTED() });
        probe(&format!("att:x:{}", name), &r);
        off = r.clicked();
    }
    (resp, off)
}

impl App {
    /// the open chat for attach_can (None: a session that is still to be made), and the folder it works in
    fn att_target(&self) -> (Option<String>, PathBuf) {
        if let Some(p) = self.aim() {
            let f = self.proj(&p).map(|r| str_of(r, "folder").to_string()).unwrap_or_default();
            return (Some(p), f.into());
        }
        if let Some(r) = self.cur_row().filter(|_| !self.cur_is_chain()) {
            return (Some(str_of(r, "id").to_string()), str_of(r, "cwd").into());
        }
        let f = self.folder.trim();
        // (a chat that was made a moment ago is not in the list yet)
        (self.cur.clone().filter(|_| !self.cur_is_chain()), if f.is_empty() { self.workspace.clone().into() } else { f.into() })
    }
    pub(super) fn att_can(&mut self) -> (Can, bool) {
        let (t, cwd) = self.att_target();
        // (the model on the button under the box: a chat that is still to be made has it nowhere else)
        let m = self.chosen();
        let key = format!("{:?} {} {} {} {}", t, cwd.display(), self.model["cardId"], m.provider, m.id);
        let now = self.now();
        if let Some((k, at, c, h)) = &self.att.can {
            if *k == key && now - at < 1.0 {
                return (c.clone(), *h);
            }
        }
        let c = if self.cur_research() {
            self.be.attach_can_research()
        } else if m.id.is_empty() {
            self.be.attach_can(t.as_deref())
        } else {
            self.be.attach_can_model(&json!({"provider": m.provider, "id": m.id}))
        };
        let home = self.be.forced_local(&cwd);
        self.att.can = Some((key, now, c.clone(), home));
        (c, home)
    }
    /// what the steps of a chain get of the files: the model that runs on this PC does them all, whoever answers in this chat
    pub(super) fn att_chain(&self) -> String {
        let infos = self.att.infos();
        let say: Vec<String> = infos.iter().zip(attach::plan(&infos, &self.be.attach_can_chain())).map(|(a, (_, say, _))| format!("{}: {}", str_of(a, "name"), say)).collect();
        if say.is_empty() { String::new() } else { format!("\n\nThe files go along with every step:\n{}", say.join("\n")) }
    }
    /// why the message cannot go yet, because of its files
    pub(super) fn att_wait(&mut self) -> Option<&'static str> {
        if self.att.chips.is_empty() {
            return None;
        }
        if self.att.reading() {
            return Some("A file is still being read");
        }
        let home = self.att_can().1;
        self.att.infos().iter().any(|a| a["stays"] == json!(true) && !home).then_some("One of the files must stay on this PC. Remove it from the message")
    }

    pub fn attach_files(&mut self, l: Vec<PathBuf>) {
        for p in l {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.to_string_lossy().into_owned());
            self.att_add(name, move |be, gpu, now| attach::take(&be.cfg, &p, gpu, now));
        }
    }
    fn att_add(&mut self, name: String, f: impl FnOnce(&crate::core::Backend, bool, &dyn Fn(&str)) -> Result<Value, String> + Send + 'static) {
        let n = next();
        let now = Arc::new(Mutex::new("Reading".to_string()));
        self.att.chips.push(Chip { n, name, now: now.clone(), info: None });
        let ctx = self.ctx.clone();
        self.op(Op::Attach { n }, move |be| {
            f(be, be.attach_gpu(), &|s| {
                *now.lock().unwrap_or_else(|e| e.into_inner()) = s.to_string();
                ctx.request_repaint();
            })
        });
    }
    pub(super) fn on_attach(&mut self, n: u64, r: Result<Value, String>) {
        // (the box it was put into may not be the open one any more)
        self.in_box_with(|a| a.chips.iter().any(|c| c.n == n), |s| s.attached(n, r))
    }
    fn attached(&mut self, n: u64, r: Result<Value, String>) {
        let at = self.att.chips.iter().position(|c| c.n == n);
        match (r, at) {
            (Ok(v), Some(i)) => {
                self.att.chips[i].name = str_of(&v, "name").to_string();
                self.att.chips[i].info = Some(v);
            }
            // (it was taken off while it was being read)
            (Ok(v), None) => attach::drop_one(&self.be.cfg, str_of(&v, "id")),
            (Err(e), i) => {
                if let Some(i) = i {
                    self.att.chips.remove(i);
                    self.att.notes.push(e);
                }
            }
        }
    }
    pub(super) fn on_picked(&mut self, r: Result<Value, String>) {
        self.focus_msg = true;
        self.in_box_with(|a| a.picking, |s| {
            s.att.picking = false;
            if let Ok(Value::Array(l)) = r {
                s.attach_files(l.iter().filter_map(Value::as_str).map(PathBuf::from).collect());
            }
        });
    }
    /// the files that go with the message; the box is empty after that
    pub(super) fn att_out(&mut self) -> Vec<String> {
        self.att.notes.clear();
        std::mem::take(&mut self.att.chips).iter().filter_map(|c| c.info.as_ref()).map(|a| str_of(a, "id").to_string()).collect()
    }
    /// the message did not go: its files are back in the box
    pub(super) fn att_back(&mut self, ids: Vec<String>) {
        self.att.known(&self.be.cfg, ids.iter().map(String::as_str));
    }

    /// what was dropped on the window or pasted into the box since the last frame
    pub(super) fn att_input(&mut self, ui: &mut Ui) {
        let box_id = egui::Id::new("msg-box");
        let (on, none) = ui.memory(|m| (m.has_focus(box_id), m.focused().is_none()));
        let mut files: Vec<PathBuf> = ui.input_mut(|i| std::mem::take(&mut i.raw.dropped_files)).iter().map(|f| f.path().to_path_buf()).collect();
        let (mut texts, mut pics, mut pasted) = (vec![], vec![], false);
        let mut v_down = self.att.v_down;
        if on || none {
            ui.input_mut(|i| {
                i.events.retain(|e| match e {
                    Event::PasteImage(p) => {
                        pics.push(p.clone());
                        false
                    }
                    Event::Paste(t) if on && t.chars().count() > attach::LONG_PASTE => {
                        texts.push(t.clone());
                        false
                    }
                    // files copied in Explorer: the window library swallows the Ctrl+V it finds no text or picture for, so all
                    // that is left of it is a V that comes up without having gone down
                    Event::Key { key: Key::V, pressed, .. } => {
                        pasted |= !*pressed && !v_down;
                        v_down = *pressed;
                        true
                    }
                    Event::Paste(_) => {
                        v_down = true; // (that one was a text)
                        true
                    }
                    _ => true,
                })
            });
        }
        self.att.v_down = v_down;
        if pasted {
            files.extend(crate::media::copied_files());
        }
        if !files.is_empty() {
            self.attach_files(files);
            self.focus_msg = true;
        }
        for t in texts {
            self.att_add("Pasted text.txt".into(), move |be, _, _| attach::take_text(&be.cfg, &t));
        }
        for p in pics {
            self.att_add("Pasted picture.png".into(), move |be, _, _| {
                let rgba = p.pixels().iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                attach::take_pix(&be.cfg, &crate::media::Pix { w: p.size()[0] as u32, h: p.size()[1] as u32, rgba })
            });
        }
    }

    /// the system's own window to pick files; true: there is none, and it is said
    pub(super) fn no_picker(&mut self) -> bool {
        let Err(e) = crate::media::can_pick() else { return false };
        self.toast = Some((e, self.now() + 8.0));
        true
    }
    pub(super) fn att_pick(&mut self) {
        if self.no_picker() {
            return;
        }
        if !std::mem::replace(&mut self.att.picking, true) {
            self.op(Op::Picked, |_| Ok(json!(crate::media::pick(super::outside::open_window() as isize))));
        }
    }

    /// the files of the message, above its text
    pub(super) fn att_row(&mut self, ui: &mut Ui) {
        if ui.input(|i| !i.raw.hovered_files.is_empty()) {
            muted(ui, "Drop the files to attach them", 12.5);
        }
        let mut shut = None;
        for (i, n) in self.att.notes.iter().enumerate() {
            ui.horizontal(|ui| {
                let w = ui.available_width() - 32.0;
                let r = ui.scope(|ui| {
                    ui.set_max_width(w);
                    ui.add(egui::Label::new(egui::RichText::new(n).font(sans(12.5)).color(ERR_TEXT())).wrap())
                });
                probe(&format!("att:note:{}", i), &r.inner);
                if icon_button(ui, true, ic::CLOSE, false, "Close this line").clicked() {
                    shut = Some(i);
                }
            });
        }
        if let Some(i) = shut {
            self.att.notes.remove(i);
        }
        if self.att.chips.is_empty() {
            return;
        }
        let (can, home) = self.att_can();
        let infos = self.att.infos();
        let mut plan = attach::plan(&infos, &can).into_iter();
        let mut off = None;
        let mut why: Vec<(String, String)> = vec![];
        egui::ScrollArea::vertical().id_salt("att-scroll").max_height(148.0).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                for (i, c) in self.att.chips.iter().enumerate() {
                    let (r, x) = match &c.info {
                        None => {
                            let now = c.now.lock().unwrap_or_else(|e| e.into_inner()).clone();
                            let (r, x) = chip(ui, &c.name, &Value::Null, &now, true);
                            (r.on_hover_text(&c.name), x)
                        }
                        Some(a) => {
                            let (_, say, good) = plan.next().unwrap_or((attach::Give::Name, String::new(), true));
                            let (say, good) = if a["stays"] == json!(true) && !home { ("It comes from a folder that stays on this PC, so it can go only into a chat that works in such a folder".to_string(), false) } else { (say, good) };
                            if !good {
                                why.push((c.name.clone(), say.clone()));
                            }
                            let (r, x) = chip(ui, &c.name, a, &attach::what(a), true);
                            (r.on_hover_text(format!("{}\n{}", c.name, say)), x)
                        }
                    };
                    probe(&format!("att:{}", c.name), &r);
                    if x {
                        off = Some(i);
                    }
                }
            });
        });
        for (n, w) in why {
            let r = ui.add(egui::Label::new(egui::RichText::new(format!("{}: {}", n, w)).font(sans(12.0)).color(MUTED())).wrap());
            probe(&format!("att:why:{}", n), &r);
        }
        ui.add_space(TIGHT);
        if let Some(i) = off {
            let c = self.att.chips.remove(i);
            if let Some(a) = c.info {
                attach::drop_one(&self.be.cfg, str_of(&a, "id"));
            }
            self.focus_msg = true;
        }
    }
}
