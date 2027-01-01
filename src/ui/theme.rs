// The look: a drafting desk at night. The desk (window, sidebar) is the darkest surface; the work lies on it as one raised
// sheet. Colour is a set of drafting pencils and always means something: blue = running or a link, green = good, orange =
// look twice, red = wrong. The lamp yellow is kept for one thing only: something waits for the owner.
// Lettering: DIN (Bahnschrift, the engineering-drawing standard, part of Windows) for titles, labels and readings;
// Segoe UI Variable for reading; monospace for code and paths only. Nothing is shipped or downloaded: fonts come from
// Windows, each with a fallback.
use eframe::egui::{
    self, epaint::text::{FontTweak, VariationCoords}, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Response, RichText, Sense, Stroke, TextStyle, Ui,
};
#[rustfmt::skip]
pub use super::palette::{dim, light, DESK, CODE_BG, BG, BG2, BG3, SELECTED, MENU_HOVER, LINE, TEXT, PRE_TEXT, MUTED, IDLE_DOT, PAPER, PAPER2, INK, ACCENT, ACCENT2, OK, WARN, BAD, ERR_TEXT, ADD_TEXT, LOGO2, WAIT, CODE_TEXT, CODE_NUM};
use std::sync::{atomic::Ordering::Relaxed, Arc};

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}
/// a faint lift under the pointer, drawn over a card
pub fn hit_hover() -> Color32 {
    alpha(TEXT(), 0.028)
}
/// a word that was searched for: black on yellow, in every look
pub fn hit_bg() -> Color32 {
    Color32::from_rgba_unmultiplied(0xf6, 0xc8, 0x62, 158)
}

/// a note in a piece of code
pub fn mono_note(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("code-note".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, bold_family())
}
pub fn italic(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("italic".into()))
}
/// titles
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
/// small labels, tabs and readings (its digits all have one width)
pub fn din(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("din".into()))
}
pub fn icons(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

/// Segoe Fluent Icons (Windows 11) / Segoe MDL2 Assets (Windows 10): the same code points in both
#[allow(dead_code)]
pub mod ic {
    pub const ADD: char = '\u{E710}';
    pub const MINUS: char = '\u{E738}';
    pub const CLOSE: char = '\u{E711}';
    pub const SETTINGS: char = '\u{E713}';
    pub const PIN: char = '\u{E718}';
    pub const UNPIN: char = '\u{E77A}';
    pub const DELETE: char = '\u{E74D}';
    pub const EDIT: char = '\u{E70F}';
    pub const WARNING: char = '\u{E7BA}';
    pub const CHECK: char = '\u{E73E}';
    pub const SEARCH: char = '\u{E721}';
    pub const DOWN: char = '\u{E70D}';
    pub const UP: char = '\u{E70E}';
    pub const RIGHT: char = '\u{E76C}';
    pub const LEFT: char = '\u{E76B}';
    pub const FOLDER: char = '\u{E8B7}';
    pub const FOLDER_OPEN: char = '\u{E838}';
    pub const FIRST: char = '\u{E892}';
    pub const LAST: char = '\u{E893}';
    pub const FILE: char = '\u{E8A5}';
    pub const MIC: char = '\u{E720}';
    pub const SPEAKER: char = '\u{E767}';
    pub const SEND: char = '\u{E74A}';
    pub const STOP: char = '\u{E71A}';
    pub const PLAY: char = '\u{E768}';
    pub const PAUSE: char = '\u{E769}';
    pub const CLOCK: char = '\u{E823}';
    pub const PC: char = '\u{E977}';
    pub const PEOPLE: char = '\u{E716}';
    pub const PLAYBOOK: char = '\u{E8F1}';
    pub const LOCK: char = '\u{E72E}';
    pub const CLOUD: char = '\u{E753}';
    pub const COPY: char = '\u{E8C8}';
    pub const REFRESH: char = '\u{E72C}';
    pub const MORE: char = '\u{E712}';
    pub const CHAT: char = '\u{E8BD}';
    pub const FLAG: char = '\u{E7C1}';
    pub const INFO: char = '\u{E946}';
    pub const IDEA: char = '\u{EA80}';
    pub const CODE: char = '\u{E943}';
    pub const TERMINAL: char = '\u{E756}';
    pub const CHECKLIST: char = '\u{E9D5}';
    pub const CLONE: char = '\u{E896}';
    pub const ARCHIVE: char = '\u{E7B8}';
    pub const TOOL: char = '\u{E90F}';
    pub const LOOK: char = '\u{E790}';
    pub const BLOCKED: char = '\u{E733}';
    pub const PICTURE: char = '\u{E8B9}';
    pub const MENU: char = '\u{E700}';
    pub const FILTER: char = '\u{E71C}';
    pub const BACK: char = '\u{E7A7}';
    pub const PERSON: char = '\u{E77B}';
    pub const CHIP: char = '\u{E950}';
    pub const PHONE: char = '\u{E8EA}';
    pub const LINK: char = '\u{E71B}';
}

const OWN_ICONS: &[u8] = include_bytes!("../../assets/icons/vabrik-icons.ttf");
/// Hanken Grotesk for all text, and the rest from the system's own folder of fonts when present, egui defaults otherwise
fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    let dir = std::path::Path::new(crate::os::FONTS);
    let load = |n: &str| std::fs::read(dir.join(n)).ok();
    let add = |fonts: &mut FontDefinitions, name: &str, bytes: Vec<u8>, axes: &[(&[u8; 4], f32)]| {
        // Segoe UI's capitals sit low in its line box and Consolas' high: they are moved to the middle (where Hanken Grotesk has its
        // own), so text, code in it and an icon on one line stand on one axis
        let y = if name.starts_with("segoe") { -0.05 } else if name == "consolas" { 0.19 } else if name.starts_with("code") { 0.03 } else { 0.0 };
        // the label cut is drawn wide: a little smaller, it reads at the size of the text beside it. Consolas is drawn small, Geist
        // Mono a little wide
        let scale = if name == "segoe-small" { 0.95 } else if name == "consolas" { 1.06 } else if name.starts_with("code") { 0.97 } else { 1.0 };
        let tweak = FontTweak { scale, coords: VariationCoords::new(axes.iter().map(|(t, v)| (*t, *v))), y_offset_factor: y, ..Default::default() };
        fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes).tweak(tweak)));
        name.to_string()
    };
    let base = fonts.families[&FontFamily::Proportional].clone();
    let mono_base = fonts.families[&FontFamily::Monospace].clone();
    let symbols: Vec<String> = ["seguisym.ttf", "dejavu/DejaVuSans.ttf"].iter().find_map(|n| load(n)).map(|b| add(&mut fonts, "symbols", b, &[])).into_iter().collect();
    let family = |first: Vec<String>, base: &[String]| first.into_iter().chain(base.iter().cloned()).chain(symbols.iter().cloned()).collect::<Vec<_>>();

    let var = load("SegUIVar.ttf");
    let plain = load("segoeui.ttf");
    let mut body = vec![];
    let mut strong = vec![];
    // the owner's choice (android/src/theme.rs, the same file); Segoe stands behind it for signs that it lacks
    let letters = vabrik_phone::LETTERS;
    body.push(add(&mut fonts, "letters", letters.to_vec(), &[(b"wght", vabrik_phone::WEIGHT)]));
    strong.push(add(&mut fonts, "letters-600", letters.to_vec(), &[(b"wght", 600.0)]));
    if let Some(v) = &var {
        body.push(add(&mut fonts, "segoe-var", v.clone(), &[(b"wght", 400.0), (b"opsz", 10.5)]));
        strong.push(add(&mut fonts, "segoe-var-600", v.clone(), &[(b"wght", 600.0), (b"opsz", 10.5)]));
    }
    if let Some(b) = plain {
        body.push(add(&mut fonts, "segoe", b, &[]));
    }
    if let Some(b) = load("seguisb.ttf").or_else(|| load("segoeuib.ttf")) {
        strong.push(add(&mut fonts, "segoe-bold", b, &[]));
    }
    strong.extend(body.clone());
    let slanted = include_bytes!("../../assets/fonts/HankenGrotesk-Italic.ttf").to_vec();
    let mut ital = vec![add(&mut fonts, "letters-italic", slanted, &[(b"wght", vabrik_phone::WEIGHT)])];
    ital.extend(load("segoeuii.ttf").map(|b| add(&mut fonts, "segoe-italic", b, &[])));
    ital.extend(body.clone());
    let mut disp = vec![add(&mut fonts, "letters-display", letters.to_vec(), &[(b"wght", 640.0)])];
    let mut label = vec![add(&mut fonts, "letters-small", letters.to_vec(), &[(b"wght", 500.0)])];
    if let Some(v) = &var {
        // Segoe too is drawn for its size: the display cut for titles, the small cut for labels
        disp.push(add(&mut fonts, "segoe-display", v.clone(), &[(b"wght", 600.0), (b"opsz", 28.0)]));
        label.push(add(&mut fonts, "segoe-small", v.clone(), &[(b"wght", 500.0), (b"opsz", 8.0)]));
    }
    disp.extend(strong.clone());
    label.extend(body.clone());
    // (Windows' own signs; elsewhere the same ones as Vabrik draws them, assets/icons/make.py)
    let signs = load("SegoeIcons.ttf").or_else(|| load("segmdl2.ttf")).unwrap_or_else(|| OWN_ICONS.to_vec());
    let mut icon = vec![add(&mut fonts, "fluent", signs, &[])];
    icon.extend(body.clone());
    let mut code = vec![add(&mut fonts, "code", vabrik_phone::CODE.to_vec(), &[(b"wght", 420.0)])];
    code.extend(["consola.ttf", "CascadiaMono.ttf"].iter().find_map(|n| load(n)).map(|b| add(&mut fonts, "consolas", b, &[])));
    let mut note = vec![add(&mut fonts, "code-note", vabrik_phone::CODE_SLANTED.to_vec(), &[(b"wght", 400.0)])];
    note.extend(code.clone());

    let fams = [
        (FontFamily::Proportional, family(body, &base)),
        (bold_family(), family(strong, &base)),
        (FontFamily::Name("italic".into()), family(ital, &base)),
        (FontFamily::Name("display".into()), family(disp, &base)),
        (FontFamily::Name("din".into()), family(label, &base)),
        (FontFamily::Name("icons".into()), family(icon, &base)),
        (FontFamily::Name("code-note".into()), family(note, &mono_base)),
        (FontFamily::Monospace, family(code, &mono_base)),
    ];
    for (k, v) in fams {
        fonts.families.insert(k, v);
    }
    fonts
}

pub fn setup(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    // (Ctrl and +, - or 0 are Vabrik's own: wheel.rs keeps the size)
    ctx.options_mut(|o| o.zoom_with_keyboard = false);
    look_for_motion();
}

// ---------------------------------------------------------------- movement
static STILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// how long a panel, a fold or a new message takes to come in: 0 when Windows is told not to animate (Settings,
/// Accessibility, Visual effects)
pub fn pace() -> f32 {
    if STILL.load(Relaxed) { 0.0 } else { 0.15 }
}
/// what Windows says about animations: read at the start and whenever the window comes to the front
pub fn look_for_motion() {
    STILL.store(!crate::os::moves(), Relaxed);
}
/// something that goes on breathes: 0 to 1 and back every `period` seconds (it stands still at 0.6 without animations)
pub fn breath(ctx: &egui::Context, period: f64) -> f32 {
    if pace() == 0.0 {
        return 0.6;
    }
    let t = ctx.input(|i| i.time);
    (0.5 - 0.5 * ((t % period) / period * std::f64::consts::TAU).cos()) as f32
}
/// 0 to 1 and back, quick at first and gentle at the end; on the first sight of `id` it is where it belongs at once
pub fn ease(ctx: &egui::Context, id: egui::Id, on: bool) -> f32 {
    ctx.animate_bool_with_time_and_easing(id, on, pace(), egui::emath::easing::cubic_out)
}
// Gaps and corners: these and no others, so that a page cannot invent its own (src/ui/eventest.rs looks for bare numbers).
/// between a label and its second line, and nowhere else
pub const HAIR: f32 = 2.0;
/// between things that are one thing: an icon and its word, the rows of one list
pub const TIGHT: f32 = 4.0;
/// between things of one group
pub const GAP: f32 = 8.0;
/// from the edge of a box to what is in it, up and down
pub const PAD: f32 = 12.0;
/// from the edge of a box to what is in it, left and right; between groups
pub const WIDE: f32 = 16.0;
/// between the parts of a page
pub const APART: f32 = 24.0;
/// the corner of something small inside a box
pub const SMALL: f32 = 8.0;
/// the corner of a box
pub const BOX: f32 = 14.0;
/// the corner of a button or a one-line box: half their usual height of 28
pub const ROUND: f32 = 14.0;
/// the corner of a box to tick (with a bigger one it would look like a choice of one)
pub const TICK: f32 = 4.0;
/// the corner of a sheet that rises, a dialog and the message box
pub const SHEET: f32 = 28.0;
/// the owner's message: a box whose corner points at who said it
pub fn bubble() -> CornerRadius {
    CornerRadius { se: TICK as u8, ..CornerRadius::from(BOX) }
}
/// In a list with icons everything stands on two lines: icons (and the headings above them) begin at GAP from the row's edge,
/// words at WORDS, whether the row has an icon, a dot or nothing before them.
pub const WORDS: f32 = GAP + 16.0 + GAP;
/// a row's icon, on the first of the two lines
pub fn row_icon(p: &egui::Painter, row: egui::Rect, c: char, col: Color32) {
    p.text(egui::pos2(row.left() + GAP + 8.0, row.center().y), egui::Align2::CENTER_CENTER, c, icons(14.0), col);
}
/// a margin from the named gaps: left and right, up and down
pub fn pad(x: f32, y: f32) -> Margin {
    Margin::symmetric(x as i8, y as i8)
}
pub fn pad4(left: f32, right: f32, top: f32, bottom: f32) -> Margin {
    Margin { left: left as i8, right: right as i8, top: top as i8, bottom: bottom as i8 }
}

/// egui's own widgets in the colours of the moment
pub fn restyle(ctx: &egui::Context, light: bool) {
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, sans(12.0)),
            (TextStyle::Body, sans(14.0)),
            (TextStyle::Button, sans(13.0)),
            (TextStyle::Heading, display(20.0)),
            (TextStyle::Monospace, mono(12.5)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(GAP, GAP);
        s.spacing.button_padding = egui::vec2(12.0, 5.0);
        s.spacing.interact_size.y = 28.0;
        s.spacing.icon_width = 16.0;
        s.spacing.scroll = egui::style::ScrollStyle::thin();
        // (the bar lies over the edge: nothing moves aside when it comes)
        s.spacing.scroll.floating_allocated_width = 0.0;
        s.spacing.menu_margin = pad(TIGHT, TIGHT);
        s.animation_time = pace();
        let v = &mut s.visuals;
        *v = if light { egui::Visuals::light() } else { egui::Visuals::dark() };
        // no blinking caret: the window repaints only when something changes, so it idles at about 0% CPU
        v.text_cursor.blink = false;
        v.text_cursor.stroke = Stroke::new(1.5, PAPER());
        v.panel_fill = BG();
        v.window_fill = BG2();
        v.window_stroke = Stroke::new(1.0, MENU_HOVER());
        v.window_corner_radius = CornerRadius::from(SHEET);
        let shadow = egui::epaint::Shadow { offset: [0, 10], blur: 32, spread: 0, color: dim(130) };
        v.window_shadow = shadow;
        v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 20, spread: 0, color: dim(120) };
        v.extreme_bg_color = CODE_BG();
        v.faint_bg_color = BG2();
        v.override_text_color = Some(TEXT());
        v.selection.bg_fill = alpha(ACCENT2(), 0.45);
        v.selection.stroke = Stroke::new(1.0, ACCENT());
        v.hyperlink_color = ACCENT();
        v.warn_fg_color = WARN();
        v.error_fg_color = BAD();
        v.menu_corner_radius = CornerRadius::from(BOX);
        v.indent_has_left_vline = false;
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::from(ROUND);
            w.fg_stroke = Stroke::new(1.2, TEXT());
            w.expansion = 0.0;
        }
        let mut set = |w: fn(&mut egui::style::Widgets) -> &mut egui::style::WidgetVisuals, fill: Color32, line: Color32| {
            let w = w(&mut v.widgets);
            w.bg_fill = fill;
            w.weak_bg_fill = fill;
            w.bg_stroke = Stroke::new(1.0, line);
        };
        set(|w| &mut w.noninteractive, BG2(), LINE());
        set(|w| &mut w.inactive, BG3(), LINE());
        set(|w| &mut w.hovered, MENU_HOVER(), IDLE_DOT());
        set(|w| &mut w.active, SELECTED(), ACCENT2());
        set(|w| &mut w.open, MENU_HOVER(), IDLE_DOT());
        v.text_edit_bg_color = Some(CODE_BG());
    });
}

// ---------------------------------------------------------------- small widgets
/// a section's name on a page
pub fn heading(ui: &mut Ui, t: &str) {
    let r = ui.label(RichText::new(t).font(display(15.0)).color(TEXT()));
    found(ui, t, r.rect);
}
/// "Find a setting" went to this one: it comes into sight, with a ground of its own for a moment
pub fn look_for(ctx: &egui::Context, name: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new("set-found"), (name.to_string(), None::<f64>)));
}
/// a line with this name stands here: is it the one that was looked for?
pub fn found(ui: &Ui, name: &str, at: egui::Rect) {
    let id = egui::Id::new("set-found");
    let Some((n, since)) = ui.data(|d| d.get_temp::<(String, Option<f64>)>(id)).filter(|x| x.0 == name) else { return };
    let now = ui.input(|i| i.time);
    let t = now - since.unwrap_or(now);
    if t < 0.3 {
        ui.scroll_to_rect(at.expand2(egui::vec2(0.0, 80.0)), None);
    }
    if since.is_none() {
        ui.data_mut(|d| d.insert_temp(id, (n, Some(now))));
    } else if t > 2.5 {
        ui.data_mut(|d| d.remove_temp::<(String, Option<f64>)>(id));
    }
    ui.painter().rect_filled(at.expand2(egui::vec2(GAP, TIGHT)), SMALL, alpha(ACCENT(), 0.16 * (1.0 - t / 2.5).clamp(0.0, 1.0) as f32));
    ui.ctx().request_repaint();
}
/// a quiet label above a list or a value
pub fn eyebrow(ui: &mut Ui, t: &str) -> Response {
    ui.label(RichText::new(t).font(din(12.5)).color(MUTED()))
}
pub fn muted(ui: &mut Ui, t: impl Into<String>, size: f32) -> Response {
    ui.label(RichText::new(t.into()).font(sans(size)).line_height(Some(size * 1.42)).color(MUTED()))
}
pub fn icon(ui: &mut Ui, c: char, size: f32, col: Color32) -> Response {
    ui.add(egui::Label::new(RichText::new(c).font(icons(size)).color(col)).selectable(false))
}

/// the page's main action: ink on paper
pub fn primary(ui: &mut Ui, enabled: bool, t: &str) -> Response {
    // nothing to press yet: a plain outline, not a faded slab of paper
    if enabled { ui.add(primary_button(t)) } else { button(ui, false, t) }
}
pub fn primary_button(t: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(t).font(bold(13.0)).color(INK())).fill(PAPER()).stroke(Stroke::NONE).corner_radius(CornerRadius::from(ROUND))
}
pub fn danger(ui: &mut Ui, enabled: bool, t: &str) -> Response {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(t).color(BAD())).fill(alpha(BAD(), 0.14)).stroke(Stroke::NONE))
}
pub fn button(ui: &mut Ui, enabled: bool, t: &str) -> Response {
    ui.add_enabled(enabled, egui::Button::new(t))
}
/// a box to tick (square enough not to look like a choice of one)
pub fn tick(ui: &mut Ui, enabled: bool, on: &mut bool, t: impl Into<egui::WidgetText>) -> Response {
    let t = t.into();
    // (in a row that goes on below, a box that has no room left goes there whole, instead of breaking its name into letters)
    if ui.layout().is_horizontal() && ui.layout().main_wrap() {
        let s = ui.spacing();
        let w = s.icon_width + s.icon_spacing + t.clone().into_galley(ui, Some(egui::TextWrapMode::Extend), f32::INFINITY, egui::TextStyle::Button).size().x;
        if w > ui.available_size_before_wrap().x && ui.cursor().left() > ui.max_rect().left() + 1.0 {
            ui.end_row();
        }
    }
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for w in [&mut w.noninteractive, &mut w.inactive, &mut w.hovered, &mut w.active, &mut w.open] {
            w.corner_radius = CornerRadius::from(TICK);
        }
        ui.add_enabled(enabled, egui::Checkbox::new(on, t))
    })
    .inner
}
/// a square button that is only an icon until the pointer is on it; `on` = its thing is open or switched on
pub fn icon_button(ui: &mut Ui, enabled: bool, c: char, on: bool, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(26.0, 26.0), if enabled { Sense::click() } else { Sense::hover() });
    let t = ui.ctx().animate_bool(resp.id.with("hot"), enabled && (resp.hovered() || resp.has_focus()));
    let p = ui.painter();
    p.rect_filled(rect, SMALL, if on { SELECTED() } else { alpha(MENU_HOVER(), t) });
    let col = if !enabled { IDLE_DOT() } else if on { TEXT() } else { MUTED().lerp_to_gamma(TEXT(), t) };
    p.text(rect.center(), egui::Align2::CENTER_CENTER, c, icons(13.5), col);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, tip));
    let resp = if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp };
    resp.on_hover_text(tip)
}

/// a round button of the message box; `fill` = it stands out on its own (None: a quiet ground)
pub fn round_button(ui: &mut Ui, enabled: bool, c: char, fill: Option<(Color32, Color32)>, name: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(36.0, 36.0), if enabled { Sense::click() } else { Sense::hover() });
    let t = ui.ctx().animate_bool(resp.id.with("hot"), enabled && (resp.hovered() || resp.has_focus()));
    // from quiet to filled and back, not from one picture to the next
    let k = ease(ui.ctx(), resp.id.with("fill"), fill.is_some());
    let (bg, fg) = fill.unwrap_or((PAPER(), INK()));
    let ground = BG3().lerp_to_gamma(MENU_HOVER(), t).lerp_to_gamma(bg.lerp_to_gamma(TEXT(), t * 0.12), k);
    let p = ui.painter();
    p.circle_filled(rect.center(), 18.0, ground);
    if resp.has_focus() {
        p.circle_stroke(rect.center(), 20.0, Stroke::new(1.0, ACCENT()));
    }
    let quiet = if enabled { PRE_TEXT() } else { MUTED() };
    p.text(rect.center(), egui::Align2::CENTER_CENTER, c, icons(14.0), quiet.lerp_to_gamma(fg, k));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, name));
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}

/// a one-line box as wide as the longest thing it usually holds (`longest`), so that nothing in it is cut off; what is
/// longer still lets it grow, up to twice that. Never give such a box a number of pixels
pub fn fit_field<'t>(ui: &Ui, text: &'t mut String, longest: &str, hint: &str) -> egui::TextEdit<'t> {
    fit_field_in(ui, text, longest, hint, TextStyle::Body.resolve(ui.style()))
}
pub fn fit_field_in<'t>(ui: &Ui, text: &'t mut String, longest: &str, hint: &str, font: FontId) -> egui::TextEdit<'t> {
    let w = |t: &str| ui.painter().layout_no_wrap(t.to_string(), font.clone(), TEXT()).size().x;
    let usual = w(longest).max(w(hint));
    // (the margins, the edge, and the caret behind the last letter)
    let w = usual.max(w(text).min(usual * 2.0)) + 2.0 * PAD + 6.0;
    // (never wider than the page it stands on)
    let w = w.min((ui.max_rect().width() - 2.0 * PAD).max(60.0));
    egui::TextEdit::singleline(text).font(font.clone()).hint_text(hint.to_string()).margin(pad(PAD, TIGHT)).vertical_align(egui::Align::Center).desired_width(w.ceil())
}

/// buttons inside look like plain text until the pointer is on them
pub fn quiet<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        let w = &mut ui.visuals_mut().widgets;
        for (v, fill) in [(&mut w.inactive, Color32::TRANSPARENT), (&mut w.hovered, MENU_HOVER()), (&mut w.active, SELECTED()), (&mut w.open, MENU_HOVER()), (&mut w.noninteractive, Color32::TRANSPARENT)] {
            v.weak_bg_fill = fill;
            v.bg_stroke = Stroke::NONE;
        }
        w.inactive.fg_stroke.color = MUTED();
        add(ui)
    })
    .inner
}
/// an on/off control: lit lettering and a filled mark when on
pub fn toggle(ui: &mut Ui, on: bool, t: &str) -> Response {
    let g = ui.painter().layout_no_wrap(t.to_string(), din(13.0), TEXT());
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 26.0, 26.0), Sense::click());
    let hot = resp.hovered() || resp.has_focus();
    let p = ui.painter();
    if hot {
        p.rect_filled(rect, ROUND, MENU_HOVER());
    }
    let c = egui::pos2(rect.left() + 11.0, rect.center().y);
    if on {
        p.circle_filled(c, 3.5, OK());
    } else {
        p.circle_stroke(c, 3.0, Stroke::new(1.2, MUTED()));
    }
    p.galley_with_override_text_color(egui::pos2(rect.left() + 20.0, rect.center().y - g.size().y / 2.0), g, if on { TEXT() } else { MUTED() });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, t));
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// a switch, for a setting that is on or off the moment it is touched; `name` is what a screen reader says
pub fn switch(ui: &mut Ui, enabled: bool, on: bool, name: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(36.0, 20.0), if enabled { Sense::click() } else { Sense::hover() });
    let t = ui.ctx().animate_bool(resp.id.with("sw"), on);
    let p = ui.painter();
    let off = if resp.hovered() && enabled { MENU_HOVER() } else { BG3() };
    let track = off.lerp_to_gamma(OK(), t);
    p.rect_filled(rect, 10.0, if enabled { track } else { alpha(track, 0.45) });
    // (switched off it has the colour of a line that was opened: an edge keeps it in sight there)
    if t < 1.0 {
        p.rect_stroke(rect, 10.0, Stroke::new(1.0, alpha(MUTED(), 0.35 * (1.0 - t))), egui::StrokeKind::Inside);
    }
    if resp.has_focus() {
        p.rect_stroke(rect.expand(2.0), 12.0, Stroke::new(1.0, ACCENT()), egui::StrokeKind::Outside);
    }
    let x = egui::lerp(rect.left() + 10.0..=rect.right() - 10.0, t);
    let knob = MUTED().lerp_to_gamma(INK(), t);
    p.circle_filled(egui::pos2(x, rect.center().y), 6.5, if enabled { knob } else { alpha(knob, 0.5) });
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, enabled, on, name));
    if enabled { resp.on_hover_cursor(egui::CursorIcon::PointingHand) } else { resp }
}
/// a choice of a few: the options lie in one groove and the chosen one is raised
///
/// In a row that wraps it goes to the next line as a whole when the rest of the line is too short (egui would squeeze it into that rest, letter under
/// letter); only one that is wider than a whole line lies over several. How wide it is is known once it was drawn: the first time it is drawn twice.
///
/// At the right end of a line (settingsui.rs, `Lines::line`), where things are laid from right to left, its options still read from left to right.
pub fn seg<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    if ui.layout().prefer_right_to_left() {
        let key = ui.next_auto_id().with("seg-end");
        let known = ui.data(|d| d.get_temp::<egui::Vec2>(key));
        let size = known.unwrap_or(egui::vec2(ui.available_width(), 26.0));
        let r = ui.allocate_ui_with_layout(size, egui::Layout::left_to_right(egui::Align::Center), |ui| {
            let r = ui.scope(|ui| seg(ui, add));
            (r.inner, r.response.rect.size())
        });
        let (x, is) = r.inner;
        if known.is_none_or(|k| (k - is).length() > 0.5) {
            ui.data_mut(|d| d.insert_temp(key, is));
            ui.ctx().request_discard("a choice was measured");
        }
        return x;
    }
    let wraps = ui.layout().is_horizontal() && ui.layout().main_wrap();
    let key = ui.next_auto_id().with("seg");
    let known = if wraps { ui.data(|d| d.get_temp::<f32>(key)) } else { None };
    if known.is_some_and(|w| w > ui.available_size_before_wrap().x + 0.5) && ui.cursor().left() > ui.max_rect().left() + 1.0 {
        ui.end_row();
    }
    let one_line = wraps && !known.is_some_and(|w| w > ui.max_rect().width() + 0.5);
    let r = Frame::new().fill(CODE_BG()).corner_radius(ROUND + HAIR).inner_margin(pad(HAIR, HAIR)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = HAIR;
        ui.spacing_mut().button_padding = egui::vec2(9.0, 2.0);
        ui.spacing_mut().interact_size.y = 22.0;
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if one_line { ui.horizontal(|ui| quiet(ui, add)).inner } else { quiet(ui, add) }
    });
    if one_line {
        let w = r.response.rect.width();
        if known.is_none_or(|k| (k - w).abs() > 0.5) {
            ui.data_mut(|d| d.insert_temp(key, w));
            ui.ctx().request_discard("a choice was measured");
        }
    }
    r.inner
}
/// one option of a `seg`; `col` tints the chosen one when the choice is a caution
pub fn seg_btn(ui: &mut Ui, on: bool, t: &str, col: Option<Color32>) -> Response {
    let fg = if on { col.unwrap_or(TEXT()) } else { MUTED() };
    let r = ui.add(egui::Button::new(RichText::new(t).font(din(12.5)).color(fg)).fill(if on { col.map(|c| alpha(c, 0.18)).unwrap_or(MENU_HOVER()) } else { Color32::TRANSPARENT }).corner_radius(6));
    r.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, t));
    r.on_hover_cursor(egui::CursorIcon::PointingHand)
}
/// a drop-down list
/// a star of five points: filled, or only its edge
pub fn star(p: &egui::Painter, at: egui::Pos2, r: f32, col: Color32, full: bool) {
    let l: Vec<egui::Pos2> = (0..10)
        .map(|i| {
            let (a, r) = (std::f32::consts::PI * (i as f32 / 5.0 - 0.5), if i % 2 == 0 { r } else { r * 0.42 });
            egui::pos2(at.x + a.cos() * r, at.y + a.sin() * r)
        })
        .collect();
    if full {
        let mut m = egui::Mesh::default();
        m.colored_vertex(at, col);
        l.iter().for_each(|v| m.colored_vertex(*v, col));
        (0..10).for_each(|i| m.add_triangle(0, i + 1, (i + 1) % 10 + 1));
        p.add(egui::Shape::mesh(m));
    }
    p.add(egui::Shape::closed_line(l, egui::Stroke::new(1.2, col)));
}
pub fn combo(id: impl std::hash::Hash + std::fmt::Debug) -> egui::ComboBox<'static> {
    egui::ComboBox::from_id_salt(egui::Id::NULL.with(id)).icon(|ui, rect, _, _| {
        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, ic::DOWN, icons(8.5), MUTED());
    })
}
/// a level from 0 to 1 as a thin bar
pub fn gauge(ui: &mut Ui, w: f32, v: f32, col: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 14.0), Sense::hover());
    let bar = egui::Rect::from_center_size(rect.center(), egui::vec2(w, 4.0));
    let p = ui.painter();
    p.rect_filled(bar, HAIR, MENU_HOVER());
    let v = v.clamp(0.0, 1.0);
    if v > 0.0 {
        p.rect_filled(egui::Rect::from_min_size(bar.min, egui::vec2((w * v).max(4.0), 4.0)), 2.0, col);
    }
    resp
}
/// one line of text cut with an ellipsis at `w`
pub fn one_line(p: &egui::Painter, t: &str, font: FontId, col: Color32, w: f32) -> Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(t.replace(['\n', '\r'], " "), font, col);
    job.wrap = egui::text::TextWrapping::truncate_at_width(w.max(8.0));
    p.layout_job(job)
}
/// a tinted count at the right end of a row; returns the width it took
pub fn pill(p: &egui::Painter, right: egui::Pos2, t: &str, col: Color32) -> f32 {
    let g = p.layout_no_wrap(t.to_string(), din(12.0), col);
    let r = egui::Rect::from_min_max(egui::pos2(right.x - g.size().x - 12.0, right.y - 9.0), egui::pos2(right.x, right.y + 9.0));
    p.rect_filled(r, SMALL, alpha(col, 0.14));
    p.galley(egui::pos2(r.left() + 6.0, right.y - g.size().y / 2.0), g, col);
    r.width() + 5.0
}
/// a row's background: selected, under the pointer, or nothing
pub fn row_bg(ui: &Ui, rect: egui::Rect, resp: &Response, selected: bool) {
    let t = ui.ctx().animate_bool(resp.id.with("bg"), resp.contains_pointer() || resp.context_menu_opened() || resp.has_focus());
    if selected {
        ui.painter().rect_filled(rect, SMALL, SELECTED());
    } else if t > 0.0 {
        ui.painter().rect_filled(rect, SMALL, alpha(BG3(), t));
    }
}

/// a raised card on the sheet
pub fn card() -> Frame {
    Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(pad(WIDE, PAD))
}
/// a card that asks for something: its ground has the colour, not an edge round it
pub fn card_edge(c: Color32) -> Frame {
    card().fill(BG2().lerp_to_gamma(c, 0.13))
}

/// one line of a settings page: what it is on the left, its controls on the right. `more` is the full story, on hover
pub fn setting<R>(ui: &mut Ui, title: &str, note: &str, more: &str, add: impl FnOnce(&mut Ui) -> R) -> R {
    let more = if more.is_empty() || note.is_empty() { format!("{}{}", note, more) } else { format!("{}\n\n{}", note, more) };
    let head = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.y = TIGHT;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            ui.spacing_mut().interact_size.y = 20.0;
            let r = ui.label(RichText::new(title).font(din(15.0)).color(TEXT()));
            found(ui, title, r.rect);
            if !more.is_empty() {
                about(ui, &more);
            }
        });
    };
    let r = if ui.available_width() < 700.0 {
        head(ui);
        ui.add_space(TIGHT);
        add(ui)
    } else {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            ui.allocate_ui_with_layout(egui::vec2(230.0, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_width(230.0);
                head(ui);
            });
            ui.add_space(APART);
            ui.spacing_mut().item_spacing.x = GAP;
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                add(ui)
            })
            .inner
        })
        .inner
    };
    ui.add_space(GAP);
    let (l, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().hline(l.x_range(), l.center().y, Stroke::new(1.0, alpha(LINE(), 0.7)));
    ui.add_space(GAP);
    r
}
/// what a page is for: behind the small "i" beside the page's name (`intro_mark`), not on the page
pub fn intro(ui: &mut Ui, short: &str, more: &str) {
    let (n, t) = (ui.ctx().cumulative_pass_nr(), format!("{}\n\n{}", short, more));
    ui.data_mut(|d| d.insert_temp(egui::Id::new("page-intro"), (n, t)));
}
/// the "i" of the open page, if that page has something to explain
pub fn intro_mark(ui: &mut Ui) {
    let v: Option<(u64, String)> = ui.data(|d| d.get_temp(egui::Id::new("page-intro")));
    if let Some((_, t)) = v.filter(|v| v.0 + 2 > ui.ctx().cumulative_pass_nr()) {
        super::uitest::probe("page:about", &about(ui, &t));
    }
}
/// a section title with its explanation on hover
pub fn section(ui: &mut Ui, title: &str, more: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        heading(ui, title);
        about(ui, more);
    });
}
/// a small "i": the long explanation, on hover
pub fn about(ui: &mut Ui, more: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, ic::INFO, icons(13.0), if resp.hovered() { TEXT() } else { IDLE_DOT() });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, more));
    resp.on_hover_ui(|ui| {
        ui.set_max_width(420.0);
        ui.label(RichText::new(more).font(sans(12.5)).color(TEXT()));
    })
}

/// what a reviewer decided, in words
pub fn verdict_word(v: &str) -> &str {
    match v {
        "APPROVE" => "approved",
        "REJECT" => "rejected",
        _ => v,
    }
}
/// a small tinted tag (a state or a kind, never a sentence)
pub fn chip(ui: &mut Ui, t: &str, color: Option<Color32>) -> Response {
    let (fg, bg) = match color {
        Some(c) => (c, alpha(c, 0.13)),
        None => (MUTED(), BG3()),
    };
    tag(ui, t, din(12.5), fg, bg, 20.0)
}
/// lettering in a tinted box of its own height (a frame in a row would stretch to the row's height)
pub fn tag(ui: &mut Ui, t: &str, font: FontId, fg: Color32, bg: Color32, h: f32) -> Response {
    let g = one_line(ui.painter(), t, font, fg, ui.available_width().max(60.0) - 14.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 14.0, h), Sense::hover());
    ui.painter().rect_filled(rect, SMALL, bg);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, fg);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, t));
    resp
}

/// chain state chip (.cs)
pub fn state_chip(ui: &mut Ui, cls: &str, t: &str) {
    let c = match cls {
        "passed" | "done" | "plan_ready" => OK(),
        "running" | "planning" => ACCENT(),
        "failed" | "plan_failed" | "plan_unclean" => BAD(),
        "stopped" | "interrupted" => WARN(),
        _ => MUTED(),
    };
    chip(ui, t, Some(c));
}

/// a message about the work: its icon and tint give the level
pub fn notice(ui: &mut Ui, level: &str, title: Option<&str>, text: &str, hl: &[Vec<char>]) {
    let (c, sign, fg) = match level {
        "warn" | "guard" | "warning" => (WARN(), ic::WARNING, TEXT()),
        "error" => (BAD(), ic::BLOCKED, ERR_TEXT()),
        _ => (ACCENT(), ic::INFO, TEXT()),
    };
    Frame::new().fill(alpha(c, 0.08)).corner_radius(BOX).inner_margin(pad(PAD, GAP)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            icon(ui, sign, 13.0, c);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = HAIR;
                if let Some(t) = title {
                    ui.label(RichText::new(t).font(bold(13.0)).color(fg));
                }
                ui.add(egui::Label::new(super::markdown::hl_job(text, sans(13.0), fg, hl)).wrap());
                // a refusal for want of a sign-in brings the way in with it, on whatever page it stands
                if let Some(p) = crate::signin::of(text) {
                    ui.add_space(TIGHT);
                    sign_in(ui, p);
                    sign_line(ui, p);
                }
            });
        });
    });
}

/// what the window knows about the makers' programs, for the button below (App::sign_in_tick keeps it)
#[derive(Clone, Default, PartialEq)]
pub struct Ways {
    pub missing: Vec<&'static str>,
    /// one is on its way to this PC: what happens right now, and how far it is
    pub getting: Option<(&'static str, String, Option<u64>)>,
    pub failed: Option<(&'static str, String)>,
}
fn ways_at() -> egui::Id {
    egui::Id::unique("sign-in-ways")
}
pub fn ways_set(ctx: &egui::Context, w: Ways) {
    ctx.data_mut(|d| d.insert_temp(ways_at(), w));
}
/// the one button of a maker's sign-in: its word, the line that belongs under it, and whether it can be pressed
pub fn sign_words(ctx: &egui::Context, prov: &str) -> (String, String, bool) {
    let w: Ways = ctx.data(|d| d.get_temp(ways_at())).unwrap_or_default();
    let name = crate::projects::provider_name(prov);
    if let Some((_, t, pct)) = w.getting.as_ref().filter(|g| g.0 == prov) {
        let t = if t.is_empty() { "Starting" } else { t };
        return (format!("Getting {}...", name), pct.map(|p| format!("{}, {} %", t, p)).unwrap_or(t.to_string()), false);
    }
    if let Some((_, e)) = w.failed.as_ref().filter(|f| f.0 == prov) {
        return ("Try again".into(), e.clone(), true);
    }
    if !w.missing.iter().any(|m| *m == prov) {
        return ("Sign in".into(), String::new(), true);
    }
    let word = match prov {
        "gemini" => "Get it from Google".into(),
        "devin" => "Get it from Cognition".into(),
        _ => format!("Get {} and sign in", name),
    };
    // (the updater does one thing at a time; what comes from Google or Cognition does not need it)
    (word, crate::signin::source(prov).into(), matches!(prov, "gemini" | "devin") || w.getting.is_none())
}
/// "Sign in" beside a model that is signed out; where the maker's program is missing, the same button gets it first. The press
/// is kept until the window's next picture (App::sign_in_tick)
pub fn sign_in(ui: &mut Ui, prov: &'static str) {
    let (word, _, on) = sign_words(ui.ctx(), prov);
    let b = primary(ui, on, &word);
    sign_in_with(ui, prov, &word, b);
}
/// the same on a page that has its one filled button already
pub fn sign_in_quiet(ui: &mut Ui, prov: &'static str) {
    let (word, _, on) = sign_words(ui.ctx(), prov);
    let b = button(ui, on, &word);
    sign_in_with(ui, prov, &word, b);
}
fn sign_in_with(ui: &Ui, prov: &'static str, word: &str, b: Response) {
    super::uitest::probe(&format!("{}:enter", prov), &b);
    if b.on_hover_text(sign_tip(word)).clicked() {
        ask_sign_in(ui.ctx(), prov);
    }
}
pub fn sign_tip(word: &str) -> &'static str {
    if word == "Sign in" {
        "Opens the maker's own sign-in in a window of its own"
    } else if word.contains("Cognition") {
        "Opens Cognition's page about its program. Any terms are yours to answer there"
    } else if word.contains("Google") {
        crate::os::says("Opens Windows' installer with Google's program, or Google's page. Any terms are yours to answer there", "Opens Google's page about its program. Any terms are yours to answer there")
    } else {
        "Puts the maker's own program on this PC, then opens its sign-in"
    }
}
/// under the button: where the program comes from, how far it is, or why it did not come
pub fn sign_line(ui: &mut Ui, prov: &str) {
    let (word, line, _) = sign_words(ui.ctx(), prov);
    if !line.is_empty() {
        let col = if word == "Try again" { ERR_TEXT() } else { MUTED() };
        let r = ui.add(egui::Label::new(RichText::new(line).font(sans(12.5)).color(col)).wrap());
        super::uitest::probe(&format!("{}:line", prov), &r);
    }
}
fn asked() -> egui::Id {
    egui::Id::unique("sign-in-asked")
}
pub fn ask_sign_in(ctx: &egui::Context, prov: &'static str) {
    ctx.data_mut(|d| d.insert_temp(asked(), prov));
}
pub fn sign_in_asked(ctx: &egui::Context) -> Option<&'static str> {
    ctx.data_mut(|d| d.remove_temp(asked()))
}

/// status mark: a dot for what is not the normal case (at work, waits for you, new, failed). Nothing at all otherwise, and
/// it stands still: what is alive says so in words
pub fn dot(ui: &mut Ui, status: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(9.0, 9.0), Sense::hover());
    dot_at(ui.painter(), rect.center(), status);
    let tip = match status {
        "working" => "At work",
        "queued" => "Waits for its turn",
        "waiting" => "Waits for you",
        "new" => "Finished, and you have not read it yet",
        "error" => "Failed",
        "paused" => "Paused",
        _ => return resp,
    };
    resp.on_hover_text(tip)
}
/// the same dot, painted where there is no room for a widget
pub fn dot_at(p: &egui::Painter, c: egui::Pos2, status: &str) {
    match status {
        "working" => p.circle_filled(c, 3.5, ACCENT()),
        "queued" => p.circle_stroke(c, 3.0, Stroke::new(1.5, ACCENT())),
        "waiting" => p.circle_filled(c, 4.0, WAIT()),
        "error" => p.circle_filled(c, 3.5, BAD()),
        "new" => p.circle_filled(c, 3.5, OK()),
        // (two bars, and nothing lit: nobody is at work and nobody waits)
        "paused" => {
            p.rect_filled(egui::Rect::from_center_size(c - egui::vec2(2.0, 0.0), egui::vec2(2.0, 8.0)), 0.0, MUTED());
            p.rect_filled(egui::Rect::from_center_size(c + egui::vec2(2.0, 0.0), egui::vec2(2.0, 8.0)), 0.0, MUTED())
        }
        _ => return,
    };
}

/// code / pre block
pub fn code_block(ui: &mut Ui, text: &str, max_h: f32, hl: &[Vec<char>]) {
    code_block_in(ui, "", text, max_h, hl);
}
/// ... in the colours of a language (ink.rs; one it does not know stays plain)
pub fn code_block_in(ui: &mut Ui, lang: &str, text: &str, max_h: f32, hl: &[Vec<char>]) {
    Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(pad(PAD, GAP)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt(ui.next_auto_id()).max_height(max_h).min_scrolled_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            let job = if lang.is_empty() { super::markdown::hl_job(text, mono(12.0), PRE_TEXT(), hl) } else { super::markdown::code_job(lang, text, 12.0, hl) };
            ui.add(egui::Label::new(job).wrap());
        });
    });
}

/// a link in running text
pub fn tlink(ui: &mut Ui, t: &str) -> Response {
    ui.add(egui::Button::new(RichText::new(t).font(sans(12.5)).color(ACCENT())).frame(false)).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// one row of a diff as it is drawn
#[derive(Debug, PartialEq)]
pub enum DiffRow {
    /// a file starts here: its path, what happened to it, lines added and removed
    File { path: String, what: &'static str, add: usize, del: usize },
    /// lines left out before this point, or a note
    Gap(String),
    Line { kind: char, no: Option<u32>, text: String },
}
/// git's own header lines become one row per file, and every line gets its number. Lines without a git header (an edit
/// waiting for approval) pass through as they are
pub fn diff_rows(lines: &[(char, String)]) -> Vec<DiffRow> {
    let mut out: Vec<DiffRow> = vec![];
    let mut file: Option<usize> = None; // the row of the file being read
    let (mut old, mut new, mut left_old, mut left_new) = (0u32, 0u32, 0u32, 0u32);
    let (mut numbered, mut in_head, mut first_hunk) = (false, false, true);
    let span = |s: &str| -> Option<(u32, u32)> {
        let s = s.get(1..)?;
        let (a, n) = s.split_once(',').unwrap_or((s, "1"));
        Some((a.parse().ok()?, n.parse().ok()?))
    };
    for (k, l) in lines {
        // the counts of a hunk say which lines belong to it, so a removed "-- x" is not taken for a header
        let inside = left_old > 0 || left_new > 0;
        if l.starts_with('\\') && numbered {
            continue; // "\ No newline at end of file"
        }
        if !inside && l.starts_with("diff --git ") {
            let path = l.rsplit_once(" b/").map(|x| x.1).unwrap_or(&l[11..]).trim_matches('"').to_string();
            file = Some(out.len());
            out.push(DiffRow::File { path, what: "", add: 0, del: 0 });
            (in_head, first_hunk, numbered) = (true, true, true);
            continue;
        }
        if !inside && l.starts_with("@@ ") {
            let mut it = l.split(' ').skip(1);
            if let (Some((o, on)), Some((n, nn))) = (it.next().and_then(span), it.next().and_then(span)) {
                if !first_hunk || n > 1 {
                    out.push(DiffRow::Gap(l.splitn(3, "@@").nth(2).unwrap_or("").trim().to_string()));
                }
                (old, new, left_old, left_new) = (o, n, on, nn);
                (in_head, first_hunk, numbered) = (false, false, true);
                continue;
            }
        }
        if in_head {
            if let Some(DiffRow::File { what, .. }) = file.and_then(|i| out.get_mut(i)) {
                if l.starts_with("new file") {
                    *what = "new";
                } else if l.starts_with("deleted file") {
                    *what = "deleted";
                } else if l.starts_with("rename from") {
                    *what = "renamed";
                }
            }
            let known = ["index ", "--- ", "+++ ", "new file", "deleted file", "similarity ", "rename "].iter().any(|p| l.starts_with(p));
            if !known && !l.is_empty() {
                out.push(DiffRow::Gap(l.clone()));
            }
            continue;
        }
        if inside {
            let (kind, text) = match l.chars().next() {
                Some(c @ ('+' | '-' | ' ')) => (c, &l[1..]),
                _ => (' ', l.as_str()),
            };
            let no = if kind == '-' { old } else { new };
            if kind != '+' {
                old += 1;
                left_old = left_old.saturating_sub(1);
            }
            if kind != '-' {
                new += 1;
                left_new = left_new.saturating_sub(1);
            }
            if let Some(DiffRow::File { add, del, .. }) = file.and_then(|i| out.get_mut(i)) {
                *add += (kind == '+') as usize;
                *del += (kind == '-') as usize;
            }
            out.push(DiffRow::Line { kind, no: Some(no), text: text.to_string() });
            continue;
        }
        if numbered && l.is_empty() {
            continue;
        }
        out.push(if *k == 'h' { DiffRow::Gap(l.clone()) } else { DiffRow::Line { kind: *k, no: None, text: l.clone() } });
    }
    out
}

/// a change: one head per file, then its lines with their numbers. Rows out of sight are measured, not laid out
pub fn diff_block(ui: &mut Ui, lines: &[(char, String)], max_h: f32) {
    let rows = diff_rows(lines);
    let numbers = rows.iter().any(|r| matches!(r, DiffRow::Line { no: Some(_), .. }));
    Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(pad(0.0, GAP)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        egui::ScrollArea::vertical().id_salt(ui.next_auto_id()).max_height(max_h).min_scrolled_height(max_h).auto_shrink([false, true]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let w = ui.available_width();
            let font = mono(12.0);
            let (cw, lh) = ui.fonts_mut(|f| (f.glyph_width(&font, 'm'), f.row_height(&font)));
            let gut = if numbers { 46.0 } else { 12.0 };
            let tw = (w - gut - 12.0).max(40.0);
            for (i, row) in rows.iter().enumerate() {
                match row {
                    DiffRow::File { path, what, add, del } => {
                        if i > 0 {
                            ui.add_space(GAP);
                        }
                        let (r, _) = ui.allocate_exact_size(egui::vec2(w, 26.0), Sense::hover());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let p = ui.painter();
                        p.text(r.left_center() + egui::vec2(12.0, 0.0), egui::Align2::LEFT_CENTER, ic::FILE, icons(12.0), MUTED());
                        let mut x = r.right() - 12.0;
                        for (sign, n, c) in [('\u{2212}', *del, ERR_TEXT()), ('+', *add, ADD_TEXT())] {
                            if n > 0 {
                                x = p.text(egui::pos2(x, r.center().y), egui::Align2::RIGHT_CENTER, format!("{}{}", sign, n), din(13.0), c).left() - 8.0;
                            }
                        }
                        if !what.is_empty() {
                            x = p.text(egui::pos2(x, r.center().y), egui::Align2::RIGHT_CENTER, *what, din(13.0), if *what == "deleted" { ERR_TEXT() } else { MUTED() }).left() - 8.0;
                        }
                        let g = one_line(p, path, bold(12.5), TEXT(), x - r.left() - 32.0);
                        p.galley(egui::pos2(r.left() + 32.0, r.center().y - g.size().y / 2.0), g, TEXT());
                    }
                    DiffRow::Gap(t) => {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(w, 20.0), Sense::hover());
                        if !ui.is_rect_visible(r) {
                            continue;
                        }
                        let p = ui.painter();
                        let mut x = r.left() + gut;
                        if numbers {
                            for d in [0.0, 4.0, 8.0] {
                                p.circle_filled(egui::pos2(x - 21.0 + d, r.center().y), 1.0, MUTED());
                            }
                        } else {
                            x = r.left() + 12.0;
                        }
                        let g = one_line(p, t, mono(11.5), MUTED(), tw);
                        p.galley(egui::pos2(x, r.center().y - g.size().y / 2.0), g, MUTED());
                    }
                    DiffRow::Line { kind, no, text } => {
                        let (fg, bg) = match kind {
                            '+' => (ADD_TEXT(), Some(alpha(OK(), 0.13))),
                            '-' => (ERR_TEXT(), Some(alpha(BAD(), 0.14))),
                            _ => (PRE_TEXT(), None),
                        };
                        let mut job = egui::text::LayoutJob::simple(text.clone(), font.clone(), fg, tw);
                        job.wrap.break_anywhere = true;
                        // plain text in a fixed-width font: its height is known without laying it out
                        let plain = text.bytes().all(|b| (32..127).contains(&b));
                        let per_row = (tw / cw).floor().max(1.0);
                        let guess = lh * (text.len() as f32 / per_row).ceil().max(1.0);
                        let top = ui.cursor().min;
                        if plain && !ui.is_rect_visible(egui::Rect::from_min_size(top, egui::vec2(w, guess))) {
                            ui.allocate_space(egui::vec2(w, guess));
                            continue;
                        }
                        let h = if plain { guess } else { ui.fonts_mut(|f| f.layout_job(job.clone())).size().y.max(lh) };
                        let (r, _) = ui.allocate_exact_size(egui::vec2(w, h), Sense::hover());
                        if let Some(b) = bg {
                            ui.painter().rect_filled(r, 0.0, b);
                        }
                        if let Some(n) = no {
                            ui.painter().text(egui::pos2(r.left() + gut - 12.0, r.top() + lh / 2.0), egui::Align2::RIGHT_CENTER, n.to_string(), din(11.5), alpha(MUTED(), 0.75));
                        }
                        let tr = egui::Rect::from_min_size(egui::pos2(r.left() + gut, r.top()), egui::vec2(tw, h));
                        ui.scope_builder(egui::UiBuilder::new().max_rect(tr), |ui| ui.add(egui::Label::new(job).wrap()));
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod diff_tests {
    use super::*;
    fn rows(t: &str) -> Vec<DiffRow> {
        diff_rows(&crate::ui::chainui::diff_lines(t))
    }
    #[test]
    fn git_diff_rows() {
        let r = rows("diff --git a/x.sql b/x.sql\nindex 1..2 100644\n--- a/x.sql\n+++ b/x.sql\n@@ -3,3 +3,3 @@ fn a\n keep\n--- old comment\n+++ new comment\n end\n\\ No newline at end of file\n");
        assert_eq!(r[0], DiffRow::File { path: "x.sql".into(), what: "", add: 1, del: 1 });
        assert_eq!(r[1], DiffRow::Gap("fn a".into()));
        assert_eq!(r[2], DiffRow::Line { kind: ' ', no: Some(3), text: "keep".into() });
        assert_eq!(r[3], DiffRow::Line { kind: '-', no: Some(4), text: "-- old comment".into() });
        assert_eq!(r[4], DiffRow::Line { kind: '+', no: Some(4), text: "++ new comment".into() });
        assert_eq!(r[5], DiffRow::Line { kind: ' ', no: Some(5), text: "end".into() });
        assert_eq!(r.len(), 6);
    }
    #[test]
    fn new_deleted_binary_and_plain() {
        let r = rows("diff --git a/n b/n\nnew file mode 100644\nindex 0..1\n--- /dev/null\n+++ b/n\n@@ -0,0 +1 @@\n+hi\ndiff --git a/i.png b/i.png\nindex 1..2\nBinary files a/i.png and b/i.png differ");
        assert_eq!(r[0], DiffRow::File { path: "n".into(), what: "new", add: 1, del: 0 });
        assert_eq!(r[2], DiffRow::File { path: "i.png".into(), what: "", add: 0, del: 0 });
        assert_eq!(r[3], DiffRow::Gap("Binary files a/i.png and b/i.png differ".into()));
        // lines without git's header keep their kind and have no number
        assert_eq!(diff_rows(&[('h', "Edit 1".into()), ('-', "a".into()), ('+', "".into())]).len(), 3);
    }
}

pub fn plural(n: usize, w: &str) -> String {
    format!("{} {}{}", n, w, if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod own_icons {
    /// whoever adds a sign to `ic` draws it in assets/icons/make.py too and runs that: without it Linux shows an empty box there
    #[test]
    fn every_sign_is_drawn() {
        let mut l: Vec<u16> = include_str!("theme.rs").lines().filter_map(|x| x.trim().strip_prefix("pub const ")?.split_once(": char = '\\u{")).filter_map(|x| u16::from_str_radix(x.1.trim_end_matches("}';"), 16).ok()).collect();
        l.sort_unstable();
        assert!(l.len() >= 50, "{}", l.len());
        // (the font's table of characters: the last one of each run, in order, and an end mark; every sign is a run of its own)
        let ends: Vec<u8> = l.iter().chain([&0xFFFF]).flat_map(|c| c.to_be_bytes()).collect();
        assert!(super::OWN_ICONS.windows(ends.len()).any(|w| w == ends), "assets/icons/make.py has not drawn all of {:X?}", l);
    }
}

/// a long list, one row under the other: a row that is out of sight keeps its place and is not laid out. How high each one is, is kept from
/// when it was drawn; one that was never in sight counts as high as another. (Short lists are drawn whole)
pub fn long_list(ui: &mut Ui, name: &str, n: usize, mut row: impl FnMut(&mut Ui, usize)) {
    if n <= 30 {
        (0..n).for_each(|i| _ = ui.push_id((name, i), |ui| row(ui, i)));
        return;
    }
    let id = ui.scope_id().with(("long", name));
    let width = ui.available_width();
    let (had, mut high): (f32, Arc<Vec<f32>>) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if (had - width).abs() > 0.5 || high.len() != n {
        high = Arc::new(vec![0.0; n]);
    }
    let seen = ui.clip_rect().expand(200.0).y_range();
    let mut like = high.iter().copied().find(|h| *h > 0.0).unwrap_or(0.0);
    for i in 0..n {
        let (top, h) = (ui.cursor().top(), if high[i] > 0.0 { high[i] } else { like });
        if h > 0.0 && (top + h < seen.min || top > seen.max) {
            ui.allocate_space(egui::vec2(width, h));
            continue;
        }
        let r = ui.push_id((name, i), |ui| row(ui, i)).response.rect.height();
        if (high[i] - r).abs() > 0.1 {
            Arc::make_mut(&mut high)[i] = r;
        }
        like = if like > 0.0 { like } else { r };
    }
    ui.data_mut(|d| d.insert_temp(id, (width, high)));
}
