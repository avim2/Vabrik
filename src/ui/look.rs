// The Look panel: which palette, dark or light, which texture (the colours themselves: palette.rs, shared with the phone app).
pub use super::palette::*;
use super::theme::*;
use super::{uitest::probe, App};
use eframe::egui::{self, pos2, vec2, Align, Color32, CornerRadius, Layout, Rect, RichText, Sense, Stroke};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// how much of the glow's foot is the message box's own place, in points
const BOX_HIGH: f32 = 112.0;
/// how much of the message box is its own colour: a little of the glow comes through
pub const GLASS: f32 = 0.82;
type Ground = (egui::TextureId, egui::Vec2);
/// the palette under a message of the owner's: a piece of it as it hangs behind the column, whose right edge is `right`
pub fn on_words(ctx: &egui::Context, r: Rect, right: f32, round: CornerRadius) -> Option<egui::Shape> {
    let (id, of) = ctx.data(|d| d.get_temp::<Ground>(egui::Id::NULL.with("words ground")))?;
    let u = |q: egui::Pos2| pos2(1.0 - (right - q.x) / of.x, q.y / of.y);
    Some(egui::epaint::RectShape::filled(r, round, Color32::WHITE).with_texture(id, Rect::from_min_max(u(r.min), u(r.max))).into())
}
pub fn has_words(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Ground>(egui::Id::NULL.with("words ground"))).is_some()
}

fn file(state: &Path) -> PathBuf {
    state.join("look.json")
}
impl Look {
    pub fn load(state: &Path) -> Look {
        // the UI test can be run in another look, to see every page in it
        if let Some(v) = std::env::var("QD_UITEST_LOOK").ok().and_then(|v| serde_json::from_str(&v).ok()) {
            return Look::from_json(&v);
        }
        crate::store::read_state(&file(state), Value::is_object).map(|v| Look::from_json(&v)).unwrap_or_default()
    }
}

// ---------------------------------------------------------------- in another PC's settings file (move_pc.rs)
pub(crate) fn saved(state: &Path) -> Value {
    crate::store::read_state(&file(state), Value::is_object).map(|v| Look::from_json(&v)).unwrap_or_default().json()
}
/// a look from a file: every part there and known, or none of it
pub(crate) fn checked(v: &Value) -> Result<Value, String> {
    let l = Look::from_json(v).json();
    if crate::util::obj(&l).iter().any(|(k, x)| v[k.as_str()] != *x) { Err("a palette or texture this Vabrik does not know".into()) } else { Ok(l) }
}
pub(crate) fn put(state: &Path, v: &Value) -> Result<(), String> {
    crate::store::write_json(&file(state), &checked(v)?).map_err(|e| e.to_string())
}
pub(crate) fn words(v: &Value) -> String {
    let l = Look::from_json(v);
    let tex = if l.texture().is_empty() { "smooth" } else { l.texture() };
    format!("{}, {}, {}{}", PALETTES[l.palette].name, if l.light { "light" } else { "dark" }, tex, if l.gradient { "" } else { ", without its picture" })
}

pub fn window_icon(palette: usize) -> egui::IconData {
    let (rgba, n) = logo_icon(palette);
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}

/// which of the pictures out of sight go, so that at most `room` bytes of them stay: those that were not drawn for longest
fn too_many(mut l: Vec<(String, u64, usize)>, room: usize) -> Vec<String> {
    l.sort_by_key(|x| std::cmp::Reverse(x.1));
    let mut sum = 0;
    l.into_iter().filter(|x| (sum += x.2, sum > room).1).map(|x| x.0).collect()
}

// ---------------------------------------------------------------- the panel
const WHOLE: Rect = Rect { min: pos2(0.0, 0.0), max: pos2(1.0, 1.0) };
#[derive(Default)]
pub struct LookUi {
    pub look: Look,
    pub open: bool,
    /// another device chose the look: it is put on with the next picture
    pub put: bool,
    /// the logo's show on the start page: how far it is (None: it stands still), and whether it ran by itself already
    pub show: Option<f32>,
    pub shown: bool,
    moving: Option<egui::TextureHandle>,
    pics: HashMap<String, Pic>,
}
/// a picture on the graphics card, and when it was last drawn
struct Pic {
    tex: egui::TextureHandle,
    used: u64,
}
/// so much of the graphics card may the pictures take that are not in sight (every colour and every size of a window being dragged is one)
const SPARE: usize = 12 << 20;
impl LookUi {
    pub fn new(look: Look) -> LookUi {
        LookUi { look, ..Default::default() }
    }
    fn pic(&mut self, ctx: &egui::Context, key: String, make: impl FnOnce() -> egui::ColorImage) -> egui::TextureId {
        let now = ctx.cumulative_pass_nr();
        if let Some(p) = self.pics.get_mut(&key) {
            p.used = now;
            return p.tex.id();
        }
        let tex = ctx.load_texture(&key, make(), egui::TextureOptions::LINEAR);
        let id = tex.id();
        self.pics.insert(key, Pic { tex, used: now });
        let old = self.pics.iter().filter(|(_, p)| p.used + 1 < now).map(|(k, p)| (k.clone(), p.used, p.tex.byte_size())).collect();
        for k in too_many(old, SPARE) {
            self.pics.remove(&k);
        }
        id
    }
    /// the logo in the palette of the moment
    pub fn logo(&mut self, ui: &egui::Ui, c: egui::Pos2, size: f32) {
        let k = ui.ctx().pixels_per_point();
        let n = ((size * k).round() as usize).max(8);
        let (pal, night) = (self.look.palette, !self.look.light);
        let id = self.pic(ui.ctx(), format!("logo {pal} {night} {n}"), || egui::ColorImage::from_rgba_unmultiplied([n, n], &logo_rgba(pal, n, size < logo::SMALL, night, logo::STILL)));
        self.put_logo(ui, c, size, n, id);
    }
    /// the start page's logo: once after the start its threads are laid and drop into place, and again when it is pressed. Drawn as
    /// the still one is, picture by picture, so that nothing jumps when it comes to rest
    fn logo_show(&mut self, ui: &egui::Ui, c: egui::Pos2, size: f32) {
        let r = ui.interact(Rect::from_center_size(c, egui::Vec2::splat(size)), ui.id().with("start-logo"), Sense::HOVER | Sense::CLICK); // (no stop for the Tab key)
        probe("start:logo", &r);
        if r.clicked() || !self.shown {
            self.shown = true;
            self.show = (pace() > 0.0).then_some(0.0);
        }
        let Some(t) = self.show.filter(|t| *t < logo::SHOW) else {
            (self.show, self.moving) = (None, None);
            return self.logo(ui, c, size);
        };
        let n = ((size * ui.ctx().pixels_per_point()).round() as usize).max(8);
        let pic = egui::ColorImage::from_rgba_unmultiplied([n, n], &logo_rgba(self.look.palette, n, size < logo::SMALL, !self.look.light, t));
        let tex = match self.moving.take() {
            Some(mut m) => {
                m.set(pic, egui::TextureOptions::LINEAR);
                m
            }
            None => ui.ctx().load_texture("logo-show", pic, egui::TextureOptions::LINEAR),
        };
        let id = tex.id();
        self.moving = Some(tex);
        self.put_logo(ui, c, size, n, id);
        // (a slow picture, as right after the start, holds the show up and does not skip a part of it)
        self.show = Some(t + ui.input(|i| i.unstable_dt).min(0.034));
        ui.ctx().request_repaint();
    }
    fn put_logo(&self, ui: &egui::Ui, c: egui::Pos2, size: f32, n: usize, id: egui::TextureId) {
        let k = ui.ctx().pixels_per_point();
        // on whole pixels, one to one, so its edges stay sharp
        let min = pos2(((c.x - size / 2.0) * k).round() / k, ((c.y - size / 2.0) * k).round() / k);
        ui.painter().image(id, Rect::from_min_size(min, vec2(n as f32 / k, n as f32 / k)), WHOLE, Color32::WHITE);
    }
    fn swatch(&mut self, ui: &egui::Ui, r: Rect, pal: usize, tex: &'static str, round: u8) {
        let k = ui.ctx().pixels_per_point();
        let size = [(r.width() * k).round().max(1.0) as usize, (r.height() * k).round().max(1.0) as usize];
        let id = self.pic(ui.ctx(), format!("{pal} {tex} {size:?}"), || picture(&PALETTES[pal], tex, size, k, None));
        ui.painter().add(egui::epaint::RectShape::filled(r, CornerRadius::same(round), Color32::WHITE).with_texture(id, WHOLE));
    }
    /// what lies under everything: the window's own colour, or the palette, hushed. `side`: how far the sheet leaves it bare
    pub fn desk(&mut self, ui: &egui::Ui, full: Rect, side: f32) {
        ui.painter().rect_filled(full, 0.0, DESK());
        if !self.look.shows_gradient() {
            return;
        }
        let (pal, light, tex) = (self.look.palette, self.look.light, self.look.texture());
        // drawn for a height in steps and cut to fit, so that dragging the window's edge does not draw it anew each time
        let tall = (full.height() / 64.0).ceil() * 64.0;
        let cut = full.height() / tall;
        // the margin round the sheet: the same colours, smooth
        let mut m = egui::Mesh::default();
        for i in 0..=16u32 {
            let t = i as f32 / 16.0;
            let v = pack(hush(along(PALETTES[pal].stops, t * cut), light));
            let c = Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8);
            let y = egui::lerp(full.top()..=full.bottom(), t);
            m.colored_vertex(pos2(full.left(), y), c);
            m.colored_vertex(pos2(full.right(), y), c);
            if i > 0 {
                let b = i * 2;
                m.add_triangle(b - 2, b - 1, b);
                m.add_triangle(b - 1, b, b + 1);
            }
        }
        ui.painter().add(egui::Shape::mesh(m));
        let k = ui.ctx().pixels_per_point();
        let size = [(side * k).round().max(1.0) as usize, (tall * k).round().max(1.0) as usize];
        let id = self.pic(ui.ctx(), format!("desk {pal} {light} {tex} {size:?}"), || picture(&PALETTES[pal], tex, size, k, Some(light)));
        ui.painter().image(id, Rect::from_min_size(full.min, vec2(side, full.height())), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, cut)), Color32::WHITE);
    }
    /// the palette behind the message box, at the foot of the `sheet` (palette.rs, glow). It comes out more while a model `works`, and then its upper end breathes slowly
    /// as long as somebody looks
    pub fn glow(&mut self, ui: &egui::Ui, sheet: Rect, works: bool) {
        if !self.look.shows_gradient() {
            return;
        }
        let lit = ui.ctx().animate_bool_with_time(egui::Id::NULL.with("glow"), works, pace() * 6.0);
        // (while nobody looks it stands still, drawn out; it gets there and back without a jump)
        let seen = ui.ctx().animate_bool_with_time(egui::Id::NULL.with("glow seen"), ui.input(|i| i.focused), pace() * 6.0);
        if works && pace() > 0.0 && seen > 0.0 {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
        }
        let rise = lit * (1.0 - seen * (1.0 - breath(ui.ctx(), 4.6)));
        let (pal, light, tex) = (self.look.palette, self.look.light, self.look.texture());
        // (wider in steps and cut to fit, as in `desk`)
        let wide = (sheet.width() / 256.0).ceil() * 256.0;
        let k = ui.ctx().pixels_per_point();
        let size = [(wide * k).round().max(1.0) as usize, (GLOW * k).round() as usize];
        let id = self.pic(ui.ctx(), format!("glow {pal} {light} {tex} {size:?}"), || glow(&PALETTES[pal], tex, size, k, light, BOX_HIGH));
        let [top, foot] = super::palette::glow_parts(sheet.left(), sheet.right(), sheet.bottom(), BOX_HIGH, rise, sheet.width() / wide);
        // uneven: it lies inside the sheet's own line, one point in
        let round = CornerRadius { sw: BOX as u8 - 1, se: BOX as u8 - 1, ..CornerRadius::ZERO };
        let p = ui.painter().with_clip_rect(sheet);
        for ((r, of), round) in [(top, CornerRadius::ZERO), (foot, round)] {
            p.add(egui::epaint::RectShape::filled(r, round, Color32::WHITE).with_texture(id, of));
            // (what is painted is the brightest it gets: at rest the sheet lies over it)
            p.rect_filled(r, round, alpha(BG(), 0.38 * (1.0 - lit)));
        }
        super::uitest::probe_at("glow", top.0.union(foot.0));
    }
    /// the ground of the owner's own words, `wide` as the column: kept where a message finds it (`on_words`)
    pub fn words(&mut self, ui: &egui::Ui, wide: f32) {
        let at = egui::Id::NULL.with("words ground");
        if !self.look.shows_gradient() {
            return ui.ctx().data_mut(|d| d.remove::<Ground>(at));
        }
        let (pal, light, tex) = (self.look.palette, self.look.light, self.look.texture());
        let of = vec2((wide / 64.0).ceil() * 64.0, (ui.ctx().content_rect().height() / 256.0).ceil() * 256.0);
        let k = ui.ctx().pixels_per_point();
        let size = [(of.x * k).round().max(1.0) as usize, (of.y * k).round().max(1.0) as usize];
        let id = self.pic(ui.ctx(), format!("words {pal} {light} {tex} {size:?}"), || super::palette::words(&PALETTES[pal], tex, size, k, light));
        ui.ctx().data_mut(|d| d.insert_temp::<Ground>(at, (id, of)));
    }
    /// how high the start page's picture is when it may be `h` high
    pub fn banner_h(&self, h: f32) -> f32 {
        if self.look.shows_gradient() { h } else { h.min(56.0) }
    }
    /// the start page's picture: the palette as it is, with the logo on it (or the logo alone). `h`: how high it may be
    pub fn banner(&mut self, ui: &mut egui::Ui, h: f32) {
        if self.look.shows_gradient() {
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            probe("banner", &resp);
            self.swatch(ui, r, self.look.palette, self.look.texture(), BOX as u8);
            let tile = Rect::from_center_size(r.center(), egui::Vec2::splat((h * 0.6).round().min(60.0)));
            ui.painter().add(egui::epaint::Shadow { offset: [0, 4], blur: 22, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(tile, tile.width() / 4.0));
            self.logo_show(ui, r.center(), tile.width());
        } else {
            let (r, resp) = ui.allocate_exact_size(egui::Vec2::splat(self.banner_h(h)), Sense::hover());
            probe("banner", &resp);
            self.logo_show(ui, r.center(), r.width());
        }
    }
}

impl App {
    /// the colours as they are now, everywhere egui itself draws, and on the window's own frame and icon
    pub(super) fn look_apply(&mut self, ctx: &egui::Context) {
        let l = &self.look.look;
        l.apply();
        restyle(ctx, l.light);
        ctx.send_viewport_cmd(egui::ViewportCommand::SetTheme(if l.light { egui::SystemTheme::Light } else { egui::SystemTheme::Dark }));
        ctx.send_viewport_cmd(egui::ViewportCommand::Icon(Some(std::sync::Arc::new(window_icon(l.palette)))));
        ctx.request_repaint();
    }
    pub(super) fn look_set(&mut self, ctx: &egui::Context, l: Look) {
        if l == self.look.look {
            return;
        }
        self.look.look = l;
        if let Err(e) = crate::store::write_json(&file(&self.be.cfg.state_dir), &self.look.look.json()) {
            self.alert = Some(format!("The look could not be saved: {}", e));
        }
        self.be.look_changed();
        self.look_apply(ctx);
    }

    /// beside the sidebar, over the page: what is chosen shows in the app itself at once
    pub(super) fn look_panel(&mut self, ctx: &egui::Context) {
        if !self.look.open {
            return;
        }
        let full = ctx.content_rect();
        let w = 404.0f32.min(full.width() - 24.0);
        let h = full.height() - 32.0;
        let mut next = self.look.look.clone();
        let mut close = false;
        let at = pos2(292.0f32.min(full.right() - w - 12.0).max(12.0), full.top() + 16.0);
        let r = egui::Area::new(egui::Id::new("look")).order(egui::Order::Foreground).fixed_pos(at).show(ctx, |ui| {
            super::dialog_frame().inner_margin(pad4(WIDE, GAP, WIDE, PAD)).show(ui, |ui| {
                ui.set_width(w - 28.0);
                ui.set_height(h - 28.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Colours").font(display(18.0)).color(TEXT()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(TIGHT);
                        let b = icon_button(ui, true, ic::CLOSE, false, "Close");
                        probe("look:close", &b);
                        close = b.clicked();
                    });
                });
                ui.add_space(TIGHT);
                ui.horizontal(|ui| {
                    for (name, light) in [("Dark", false), ("Light", true)] {
                        let on = next.light == light;
                        let b = egui::Button::new(RichText::new(name).font(din(13.0)).color(if on { INK() } else { TEXT() })).min_size(vec2(74.0, 28.0));
                        let r = ui.add(if on { b.fill(PAPER()).stroke(Stroke::NONE) } else { b });
                        probe(&format!("look:{}", name), &r);
                        if r.clicked() {
                            next.light = light;
                        }
                    }
                    if next.palette != 0 {
                        ui.add_space(GAP);
                        let r = toggle(ui, next.gradient, "Show the gradient").on_hover_text("Shows the theme's picture behind the sidebar, the message box and your messages. Off: plain colours");
                        probe("look:gradient", &r);
                        if r.clicked() {
                            next.gradient = !next.gradient;
                        }
                    }
                });
                ui.add_space(TIGHT);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Size").font(sans(13.0)).color(MUTED()));
                    for (key, sign, up, tip) in [("look:smaller", ic::MINUS, false, "Smaller (Ctrl and -)"), ("look:larger", ic::ADD, true, "Larger (Ctrl and +)")] {
                        let b = icon_button(ui, true, sign, false, tip);
                        probe(key, &b);
                        if b.clicked() {
                            let s = super::wheel::step(self.wheel.size, up);
                            self.wheel.set(s);
                        }
                        if !up {
                            let b = ui.add(egui::Button::new(RichText::new(format!("{}%", self.wheel.size)).font(din(13.0)).color(TEXT())).frame(false)).on_hover_text("Back to 100% (Ctrl and 0)");
                            probe("look:size", &b);
                            if b.clicked() {
                                self.wheel.set(100);
                            }
                        }
                    }
                });
                ui.add_space(GAP);
                egui::ScrollArea::vertical().id_salt("look").auto_shrink([false, false]).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(GAP, GAP);
                    let cw = ((ui.available_width() - 12.0 - 16.0) / 3.0).floor();
                    self.look_cards(ui, cw, 0..1, &mut next);
                    ui.add_space(TIGHT);
                    eyebrow(ui, "Textured");
                    self.look_cards(ui, cw, 1..SKIES, &mut next);
                    ui.add_space(TIGHT);
                    eyebrow(ui, "Skies, from before dawn to midnight");
                    self.look_cards(ui, cw, SKIES..PALETTES.len(), &mut next);
                    if next.shows_gradient() {
                        ui.add_space(TIGHT);
                        eyebrow(ui, "Texture");
                        self.look_textures(ui, cw, &mut next);
                    }
                    ui.add_space(GAP);
                });
            });
        });
        super::uitest::probe("look:panel", &r.response);
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        self.look.open = !close;
        self.look_set(ctx, next);
    }
    fn look_cards(&mut self, ui: &mut egui::Ui, w: f32, which: std::ops::Range<usize>, next: &mut Look) {
        for row in which.collect::<Vec<_>>().chunks(3) {
            ui.horizontal(|ui| {
                for &i in row {
                    let tex = if i == 0 { "" } else { next.tex.unwrap_or(PALETTES[i].tex) };
                    if self.look_card(ui, w, i, tex, PALETTES[i].name, next.palette == i, &format!("look:{}", PALETTES[i].id)) {
                        next.palette = i;
                    }
                }
            });
        }
    }
    fn look_textures(&mut self, ui: &mut egui::Ui, w: f32, next: &mut Look) {
        let own = PALETTES[next.palette].tex;
        let mut all: Vec<(Option<&'static str>, &'static str, &'static str)> = vec![(None, own, "The palette's own"), (Some(""), "", "Smooth")];
        all.extend(TEXTURES.iter().map(|t| (Some(*t), *t, *t)));
        for row in all.chunks(3) {
            ui.horizontal(|ui| {
                for (v, tex, name) in row {
                    let mut label = name.replace("crt", "CRT").replace("led", "LED").replace("ascii", "ASCII");
                    label[..1].make_ascii_uppercase();
                    if self.look_card(ui, w, next.palette, tex, &label, next.tex == *v, &format!("look:tex:{}", name)) {
                        next.tex = *v;
                    }
                }
            });
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn look_card(&mut self, ui: &mut egui::Ui, w: f32, pal: usize, tex: &'static str, name: &str, on: bool, key: &str) -> bool {
        let (r, resp) = ui.allocate_exact_size(vec2(w, 84.0), Sense::click());
        probe(key, &resp);
        if ui.is_rect_visible(r) {
            let pic = Rect::from_min_size(r.min, vec2(w, 60.0)).shrink(3.0);
            self.look.swatch(ui, pic, pal, tex, 7);
            let hot = resp.hovered() || resp.has_focus();
            if on || hot {
                ui.painter().rect_stroke(pic.expand(3.0), BOX, Stroke::new(if on { 2.0 } else { 1.0 }, if on { TEXT() } else { IDLE_DOT() }), egui::StrokeKind::Inside);
            }
            let g = one_line(ui.painter(), name, din(12.5), if on || hot { TEXT() } else { MUTED() }, w - 6.0);
            ui.painter().galley(pos2(pic.left(), pic.bottom() + 6.0), g, TEXT());
        }
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, name));
        resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    const NAMES: [&str; N] = [
        "DESK", "CODE_BG", "BG", "BG2", "BG3", "SELECTED", "MENU_HOVER", "LINE", "TEXT", "PRE_TEXT", "MUTED", "IDLE_DOT", "PAPER", "PAPER2", "INK", "ACCENT", "ACCENT2", "OK", "WARN", "BAD", "ERR_TEXT", "ADD_TEXT", "LOGO2", "WAIT", "CODE_TEXT", "CODE_NUM",];

    #[test]
    fn pictures_out_of_sight_take_no_more_than_their_room() {
        let l = |v: &[(&str, u64, usize)]| v.iter().map(|x| (x.0.to_string(), x.1, x.2)).collect::<Vec<_>>();
        assert!(too_many(l(&[("a", 1, 5), ("b", 2, 5)]), 10).is_empty());
        // the ones that were not drawn for longest go first
        assert_eq!(too_many(l(&[("old", 1, 5), ("newest", 9, 5), ("new", 8, 5)]), 10), ["old"]);
        assert_eq!(too_many(l(&[("large", 9, 50), ("small", 8, 1)]), 10), ["large", "small"]);
    }
    /// every palette, dark and light: all lettering reads on every surface, and no two meanings look alike
    #[test]
    fn every_palette_reads() {
        let mut bad = vec![];
        for (i, p) in PALETTES.iter().enumerate() {
            for light in [false, true] {
                let c = colours(p, light, i == 0);
                let mut need = |a: usize, b: usize, want: f32| {
                    let k = contrast(c[a], c[b]);
                    if k < want {
                        bad.push(format!("{} light={} {} on {}: {:.2} < {}", p.id, light, NAMES[a], NAMES[b], k, want));
                    }
                };
                for s in 0..7 {
                    need(8, s, 9.0);
                    need(9, s, 6.0);
                    for a in [10, 15, 17, 18, 19, 20, 21, 22, 23] {
                        need(a, s, if s == 0 || s == 6 || i == 0 { 4.0 } else { 4.5 });
                    }
                }
                for a in [24, 25] {
                    need(a, 1, 4.5);
                }
                need(14, 12, 9.0);
                need(14, 13, 7.0);
                for (a, b) in [(24, 25), (24, 15), (25, 15), (24, 10), (25, 10), (24, 9), (25, 9)] {
                    let d = lab(c[a]).far(lab(c[b]));
                    if d < 0.05 {
                        bad.push(format!("{} light={} {} and {} look alike in code: {:.3}", p.id, light, NAMES[a], NAMES[b], d));
                    }
                }
                for (a, b) in [(15, 17), (15, 18), (15, 19), (15, 23), (17, 18), (17, 19), (17, 23), (18, 23), (19, 23), (18, 19)] {
                    let d = lab(c[a]).far(lab(c[b]));
                    if d < 0.07 {
                        bad.push(format!("{} light={} {} and {} look alike: {:.3}", p.id, light, NAMES[a], NAMES[b], d));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} problems\n{}", bad.len(), bad.join("\n"));
    }
    /// the sidebar's lettering on the gradient behind it, at its worst point, with every texture
    #[test]
    fn the_desk_reads() {
        let mut bad = vec![];
        for p in PALETTES.iter().skip(1) {
            for light in [false, true] {
                let c = colours(p, light, false);
                for tex in TEXTURES.iter().chain([&""]) {
                    let pic = picture(p, tex, [60, 120], 1.0, Some(light));
                    for (a, want) in [(8, 8.0), (10, 4.0), (15, 4.0), (23, 4.0), (18, 4.0)] {
                        let k = pic.pixels().iter().map(|x| contrast(c[a], (x.r() as u32) << 16 | (x.g() as u32) << 8 | x.b() as u32)).fold(99.0f32, f32::min);
                        if k < want {
                            bad.push(format!("{} light={} {:?} {}: {:.2} < {}", p.id, light, tex, NAMES[a], k, want));
                        }
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{} problems\n{}", bad.len(), bad[..bad.len().min(40)].join("\n"));
    }
    /// each word reads on the glow behind the message box and on the ground of the owner's own words (palette.rs, `unread`)
    #[test]
    fn every_word_reads_on_the_glow_and_on_the_words_ground() {
        let low = unread(BOX_HIGH, GLASS);
        assert!(low.is_empty(), "{} of them\n{}", low.len(), low.join("\n"));
    }
    #[test]
    fn every_texture_marks_and_every_logo_reads() {
        let p = &PALETTES[4];
        let smooth = picture(p, "", [120, 160], 1.0, None);
        for t in TEXTURES {
            let n = picture(p, t, [120, 160], 1.0, None).pixels().iter().zip(smooth.pixels()).filter(|(a, b)| a != b).count();
            assert!(n > 900, "{} marks only {} of 19200 points", t, n);
        }
        for p in &PALETTES {
            assert!(p.tex.is_empty() || TEXTURES.contains(&p.tex), "{}", p.tex);
            let (a, b) = logo_colours(p);
            for x in [a, b] {
                assert!(contrast(x, 0x10131a) > 5.0, "{}: {:06x}", p.id, x);
            }
        }
        for p in &PALETTES {
            let (a, b) = logo_colours(p);
            for x in [a, b] {
                assert!(contrast(x, logo_night(p)) > 5.0, "{}: {:06x} by night", p.id, x);
            }
        }
        // the V: the outer pieces high, the middle one low, the faint cloth above and under them, nothing at the corner
        for (night, n) in [(false, 100), (true, 100), (false, 24), (true, 24)] {
            let l = logo_rgba(0, n, n < 40, night, logo::STILL);
            let at = |u: f32, v: f32| l[((((v + 0.5) * n as f32) as usize) * n + ((u + 0.5) * n as f32) as usize) * 4 + 1] as i32;
            let bare = at(-0.38, 0.0);
            let marks = |u: f32, v: f32| (at(u, v) - bare).abs();
            assert!(marks(0.0, 0.13) > 90 && marks(0.25, -0.17) > 90 && marks(-0.25, -0.17) > 90, "{} {}: {:?}", night, n, [marks(0.0, 0.13), marks(0.25, -0.17), marks(-0.25, -0.17)]);
            let cloth = marks(0.0, -0.1);
            assert!(if n > 40 { (12..50).contains(&cloth) } else { cloth < 12 } && l[3] == 0, "{} {}: {}", night, n, cloth);
        }
    }
    /// a sheet to look at: the logo in every palette, by day, by night and small. QD_SHEET names the folder for its raw picture
    #[test]
    #[ignore]
    fn a_sheet_of_every_logo() {
        let to = std::path::PathBuf::from(std::env::var("QD_SHEET").expect("QD_SHEET"));
        let mut names = vec![];
        for (i, p) in PALETTES.iter().enumerate() {
            names.push(format!("{}\t{}", p.id, p.name));
            for (what, n, bold, night) in [("day", 96, false, false), ("night", 96, false, true), ("day", 24, true, false), ("night", 24, true, true)] {
                std::fs::write(to.join(format!("{}-{}-{}.raw", p.id, what, n)), logo_rgba(i, n, bold, night, logo::STILL)).unwrap();
            }
        }
        std::fs::write(to.join("names.txt"), names.join("\n")).unwrap();
    }
    #[test]
    fn the_logos_show_ends_as_the_still_logo() {
        for n in [29, 60, 90] {
            let still = logo_rgba(0, n, false, true, logo::STILL);
            assert_eq!(logo_rgba(0, n, false, true, logo::SHOW), still, "at rest when it ends: {}", n);
            // nothing of the V at first; then it grows, goes a little too far and comes back
            let ink = |t: f32| (0..n * n).map(|i| (logo_rgba(0, n, false, false, t)[i * 4 + 1] < 60) as usize).sum::<usize>();
            let all = ink(logo::STILL);
            assert!(ink(0.0) == 0 && ink(0.5) > 0 && ink(0.8) < all, "{}: {:?} of {}", n, [ink(0.0), ink(0.5), ink(0.8)], all);
            assert!((80..160).map(|i| ink(i as f32 / 100.0)).max().unwrap() > all, "{}: it bounces", n);
        }
    }
    #[test]
    fn a_look_is_kept_and_a_strange_file_is_not_fatal() {
        for l in [Look::default(), Look { palette: 4, light: true, tex: Some("halftone"), gradient: false }, Look { palette: 30, light: false, tex: Some(""), gradient: true }] {
            assert_eq!(Look::from_json(&l.json()), l);
        }
        assert_eq!(Look::from_json(&json!({"palette": 7, "light": "x", "texture": "velvet"})), Look::default());
        for v in [0x000000, 0xffffff, 0x8cc4db, 0xe76c28, 0x0b1634] {
            assert_eq!(hex(lab(v)), v, "{:06x} there and back", v);
        }
        let mut seen: Vec<_> = (0..64).map(|i| bayer(i % 8, i / 8) as u32).collect();
        seen.sort();
        assert_eq!(seen, (0..64).collect::<Vec<_>>());
    }
}
