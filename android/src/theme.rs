// Vabrik's look (the PC app's src\ui\theme.rs colours), sized for a phone: bigger text and touch targets, the phone's own
// typeface, and icons drawn as lines (a phone has no icon font we could rely on). Amber means one thing only: it waits for
// the owner.
use eframe::egui::epaint::text::{FontTweak, VariationCoords};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Frame, Margin, Painter, Pos2, Rect, Response, RichText, Sense, Stroke, TextStyle, Ui, Vec2};
use std::sync::Arc;


pub use super::palette::{dim, light, Look, ACCENT, ACCENT2, BAD, BG, BG2, BG3, CODE_BG, CODE_NUM, CODE_TEXT, DESK, IDLE_DOT, INK, LINE, MUTED, OK, PAPER, PRE_TEXT, TEXT, WAIT, WARN};

pub fn alpha(c: Color32, a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r(), c.g(), c.b(), (a * 255.0) as u8)
}
/// `c` laid over `under` at strength `a`: an opaque tint
pub fn over(under: Color32, c: Color32, a: f32) -> Color32 {
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * a).round() as u8;
    Color32::from_rgb(m(under.r(), c.r()), m(under.g(), c.g()), m(under.b(), c.b()))
}
pub fn sans(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}
/// a note in a piece of code
pub fn mono_note(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("code-note".into()))
}
pub fn strong_family() -> FontFamily {
    FontFamily::Name("strong".into())
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, strong_family())
}
/// titles
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}

/// a font file that can be set to any weight (it has an fvar table)
fn variable(b: &[u8]) -> bool {
    let n = b.get(4..6).map(|x| u16::from_be_bytes([x[0], x[1]]) as usize).unwrap_or(0);
    (0..n).any(|i| b.get(12 + i * 16..16 + i * 16) == Some(b"fvar"))
}
/// the letters of Vabrik, on every device: Hanken Grotesk, which the owner chose (26 Dec 2026) for its calm, a bit wider letters.
/// Its licence (SIL Open Font License 1.1) lies beside it, and in the app file
pub static LETTERS: &[u8] = include_bytes!("../../assets/fonts/HankenGrotesk.ttf");
/// ... and Geist Mono for code (the owner, 26 Dec 2026), with a slanted cut for the notes in it. The same licence
pub static CODE: &[u8] = include_bytes!("../../assets/fonts/GeistMono.ttf");
pub static CODE_SLANTED: &[u8] = include_bytes!("../../assets/fonts/GeistMono-Italic.ttf");
/// how heavy its plain letters are: a little more than 400, which looks thin in light letters on a dark ground
pub const WEIGHT: f32 = 430.0;
/// Hanken Grotesk, and behind it for signs that it lacks the phone's own Roboto (in the simulator on the PC, Windows' own)
fn fonts(sim: bool) -> FontDefinitions {
    let mut f = FontDefinitions::default();
    let first = |names: &[&str]| names.iter().find_map(|n| std::fs::read(n).ok());
    let base = f.families[&FontFamily::Proportional].clone();
    let mono_base = f.families[&FontFamily::Monospace].clone();
    let add = |f: &mut FontDefinitions, name: &str, b: &[u8], axes: &[(&[u8; 4], f32)], y: f32, scale: f32| {
        let coords = if variable(b) { VariationCoords::new(axes.iter().map(|(t, v)| (*t, *v))) } else { Default::default() };
        f.font_data.insert(name.into(), Arc::new(FontData::from_owned(b.to_vec()).tweak(FontTweak { scale, coords, y_offset_factor: y, ..Default::default() })));
        name.to_string()
    };
    let (mut body, mut bold, mut disp, mut code, mut sym) = (vec![], vec![], vec![], vec![], vec![]);
    let (reg, heavy, mono_f, sym_f) = if sim {
        (first(&[r"C:\Windows\Fonts\SegUIVar.ttf", r"C:\Windows\Fonts\segoeui.ttf"]), first(&[r"C:\Windows\Fonts\seguisb.ttf"]), first(&[r"C:\Windows\Fonts\consola.ttf"]), first(&[r"C:\Windows\Fonts\seguisym.ttf"]))
    } else {
        (
            first(&["/system/fonts/Roboto-Regular.ttf", "/system/fonts/RobotoStatic-Regular.ttf"]),
            first(&["/system/fonts/Roboto-Medium.ttf", "/system/fonts/Roboto-Bold.ttf"]),
            first(&["/system/fonts/DroidSansMono.ttf"]),
            first(&["/system/fonts/NotoSansSymbols-Regular-Subsetted.ttf"]),
        )
    };
    let y = if sim { -0.05 } else { 0.0 };
    // (drawn a little smaller than Roboto, for which the sizes here were made)
    for (l, name, w) in [(&mut body, "letters", WEIGHT), (&mut bold, "letters-600", 600.0), (&mut disp, "letters-display", 640.0)] {
        l.push(add(&mut f, name, LETTERS, &[(b"wght", w)], 0.0, 1.05));
    }
    if let Some(b) = &reg {
        body.push(add(&mut f, "body", b, &[(b"wght", 400.0), (b"opsz", 11.0)], y, 1.0));
        if variable(b) {
            bold.push(add(&mut f, "body-600", b, &[(b"wght", 600.0), (b"opsz", 11.0)], y, 1.0));
            disp.push(add(&mut f, "body-display", b, &[(b"wght", 650.0), (b"opsz", 30.0)], y, 1.0));
        } else if let Some(h) = &heavy {
            bold.push(add(&mut f, "body-600", h, &[], y, 1.0));
        }
    }
    // (a hair lower than the middle of its line, so that it stands on the line of the text around it)
    code.push(add(&mut f, "code", CODE, &[(b"wght", 420.0)], 0.03, 1.0));
    let mut note = vec![add(&mut f, "code-note", CODE_SLANTED, &[(b"wght", 400.0)], 0.03, 1.0)];
    if let Some(b) = &mono_f {
        // (moved to the middle of its line, which is higher in Consolas than in the phone's letters for code)
        code.push(add(&mut f, "code-body", b, &[], if sim { 0.19 } else { 0.04 }, 1.0));
    }
    if let Some(b) = &sym_f {
        sym.push(add(&mut f, "symbols", b, &[], 0.0, 1.0));
    }
    bold.extend(body.clone());
    disp.extend(bold.clone());
    note.extend(code.clone());
    let chain = |a: Vec<String>, b: &[String]| a.into_iter().chain(b.iter().cloned()).chain(sym.iter().cloned()).collect::<Vec<_>>();
    f.families.insert(FontFamily::Proportional, chain(body, &base));
    f.families.insert(strong_family(), chain(bold, &base));
    f.families.insert(FontFamily::Name("display".into()), chain(disp, &base));
    f.families.insert(FontFamily::Name("code-note".into()), chain(note, &mono_base));
    f.families.insert(FontFamily::Monospace, chain(code, &mono_base));
    f
}

/// `sim`: the phone simulator on the PC draws at one pixel per point, so a 412 x 915 window looks like a phone
pub fn setup(ctx: &egui::Context, sim: bool) {
    if sim {
        // (OD_PPP: more pixels, for pictures as sharp as on a phone)
        ctx.set_pixels_per_point(std::env::var("OD_PPP").ok().and_then(|x| x.parse().ok()).unwrap_or(1.0));
    }
    ctx.set_fonts(fonts(sim));
    ctx.all_styles_mut(|s| {
        s.text_styles = [
            (TextStyle::Small, sans(12.5)),
            (TextStyle::Body, sans(15.5)),
            (TextStyle::Button, strong(15.0)),
            (TextStyle::Heading, display(22.0)),
            (TextStyle::Monospace, mono(13.0)),
        ]
        .into();
        s.spacing.item_spacing = egui::vec2(GAP, GAP);
        s.spacing.button_padding = egui::vec2(16.0, 10.0);
        s.spacing.interact_size.y = 24.0;
        s.spacing.scroll = egui::style::ScrollStyle::floating();
        s.spacing.scroll.bar_width = 4.0;
        s.interaction.tooltip_delay = 10.0;
        // a finger scrolls; it does not select a line of text by accident
        s.interaction.selectable_labels = false;
    });
    style(ctx);
}
/// the look of the moment
static LOOK: std::sync::Mutex<Option<Look>> = std::sync::Mutex::new(None);
pub fn look() -> Look {
    LOOK.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}
/// the whole app wears one look: tests that draw or change it take turns
#[cfg(test)]
pub(crate) fn turn() -> std::sync::MutexGuard<'static, ()> {
    static TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());
    TURN.lock().unwrap_or_else(|e| e.into_inner())
}
pub fn wear(ctx: &egui::Context, l: Look) {
    l.apply();
    *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(l);
    style(ctx);
    ctx.request_repaint();
}
/// what egui draws by itself, in the colours of the moment
fn style(ctx: &egui::Context) {
    ctx.all_styles_mut(|s| {
        let v = &mut s.visuals;
        *v = if light() { egui::Visuals::light() } else { egui::Visuals::dark() };
        // no blinking caret: the app repaints only when something changes (idle = no CPU)
        v.text_cursor.blink = false;
        v.panel_fill = BG();
        v.window_fill = BG2();
        v.extreme_bg_color = CODE_BG();
        v.faint_bg_color = BG2();
        v.override_text_color = Some(TEXT());
        v.selection.bg_fill = alpha(ACCENT2(), 0.55);
        v.selection.stroke = Stroke::new(1.5, ACCENT2());
        v.hyperlink_color = ACCENT();
        v.warn_fg_color = WARN();
        v.error_fg_color = BAD();
        for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
            w.corner_radius = CornerRadius::same(ONE_LINE as u8);
            w.fg_stroke = Stroke::new(1.0, TEXT());
            w.expansion = 0.0;
            w.bg_fill = BG3();
            w.weak_bg_fill = BG3();
            w.bg_stroke = Stroke::NONE;
        }
        v.widgets.active.bg_fill = LINE();
        v.widgets.active.weak_bg_fill = LINE();
        v.text_edit_bg_color = Some(CODE_BG());
    });
}

// ---------------------------------------------------------------- icons, drawn on a 24-unit grid
#[derive(Clone, Copy, PartialEq)]
pub enum Ic {
    Back,
    Next,
    Folder,
    Flag,
    Pc,
    Up,
    Stop,
    Pause,
    Board,
    Timeline,
    Check,
    Relay,
    Home,
    Plus,
    Close,
    File,
    Menu,
    /// the menu beside the page
    Side,
    Dots,
    Search,
    Down,
    Photo,
    Camera,
    Globe,
    Plan,
    Team,
    /// a project of which tasks may run on a company's computers
    Cloud,
    Changes,
    Page,
    Copy,
    Pencil,
    Archive,
    Trash,
    Chat,
    Gear,
    /// what may be done without asking
    Lock,
    Pin,
    Share,
    Mic,
    Sound,
    /// the context of a chat: a ring that is filled in part
    Room,
    // the pages of Settings
    Person,
    Chip,
    Palette,
    Phone,
    Link,
    Renew,
}
/// how full something is, from 0 to 1: a ring that fills with the clock
pub fn ring(p: &Painter, c: Pos2, r: f32, full: f32) {
    let w = 2.8;
    p.circle_stroke(c, r, Stroke::new(w, over(BG3(), TEXT(), 0.2)));
    let full = full.clamp(0.0, 1.0);
    if full >= 0.005 {
        // (a little shows even of a chat that has only begun)
        let full = full.max(0.03);
        let n = (full * 64.0).ceil().max(2.0) as usize;
        let at = |i: usize| c + Vec2::angled(i as f32 / n as f32 * full * std::f32::consts::TAU - std::f32::consts::FRAC_PI_2) * r;
        p.add(egui::Shape::line((0..=n).map(at).collect(), Stroke::new(w, ACCENT())));
        if full < 1.0 {
            for i in [0, n] {
                p.circle_filled(at(i), w / 2.0, ACCENT());
            }
        }
    }
}
pub fn icon(p: &Painter, ic: Ic, c: Pos2, size: f32, col: Color32) {
    let k = size / 24.0;
    let at = |x: f32, y: f32| c + Vec2::new(x - 12.0, y - 12.0) * k;
    let st = Stroke::new((1.8 * k).max(1.2), col);
    let path = |pts: &[(f32, f32)], close: bool| {
        let v: Vec<Pos2> = pts.iter().map(|(x, y)| at(*x, *y)).collect();
        p.add(if close { egui::Shape::closed_line(v, st) } else { egui::Shape::line(v, st) });
    };
    let bx = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        p.rect_stroke(Rect::from_min_max(at(x0, y0), at(x1, y1)), r * k, st, egui::StrokeKind::Middle);
    };
    match ic {
        Ic::Back => path(&[(14.5, 5.0), (7.5, 12.0), (14.5, 19.0)], false),
        Ic::Next => path(&[(9.5, 6.0), (15.5, 12.0), (9.5, 18.0)], false),
        Ic::Folder => path(&[(3.5, 18.5), (3.5, 5.5), (9.5, 5.5), (11.5, 8.0), (20.5, 8.0), (20.5, 18.5)], true),
        Ic::Flag => {
            path(&[(5.5, 21.0), (5.5, 4.0)], false);
            path(&[(5.5, 4.5), (19.0, 4.5), (15.5, 9.0), (19.0, 13.5), (5.5, 13.5)], false);
        }
        Ic::Pc => {
            bx(3.0, 4.5, 21.0, 16.0, 2.0);
            path(&[(12.0, 16.0), (12.0, 20.0)], false);
            path(&[(8.0, 20.0), (16.0, 20.0)], false);
        }
        Ic::Up => {
            path(&[(12.0, 19.5), (12.0, 5.0)], false);
            path(&[(6.0, 11.0), (12.0, 5.0), (18.0, 11.0)], false);
        }
        Ic::Stop => {
            p.rect_filled(Rect::from_min_max(at(6.5, 6.5), at(17.5, 17.5)), 2.0 * k, col);
        }
        Ic::Pause => {
            path(&[(9.0, 6.0), (9.0, 18.0)], false);
            path(&[(15.0, 6.0), (15.0, 18.0)], false);
        }
        Ic::Board => {
            bx(3.5, 4.5, 8.5, 19.5, 1.2);
            bx(10.0, 4.5, 14.8, 14.0, 1.2);
            bx(16.2, 4.5, 20.8, 17.0, 1.2);
        }
        Ic::Timeline => {
            path(&[(3.0, 6.0), (13.0, 6.0)], false);
            path(&[(8.0, 12.0), (21.0, 12.0)], false);
            path(&[(5.0, 18.0), (16.0, 18.0)], false);
        }
        Ic::Mic => {
            bx(8.8, 3.2, 15.2, 14.2, 3.2);
            path(&[(5.4, 11.4), (5.9, 14.0), (7.4, 16.2), (9.6, 17.5), (12.0, 17.9), (14.4, 17.5), (16.6, 16.2), (18.1, 14.0), (18.6, 11.4)], false);
            path(&[(12.0, 17.9), (12.0, 21.0)], false);
        }
        Ic::Sound => {
            path(&[(3.8, 9.4), (7.2, 9.4), (11.6, 5.4), (11.6, 18.6), (7.2, 14.6), (3.8, 14.6)], true);
            path(&[(15.0, 9.2), (16.0, 10.5), (16.3, 12.0), (16.0, 13.5), (15.0, 14.8)], false);
            path(&[(17.8, 6.6), (19.4, 9.0), (20.0, 12.0), (19.4, 15.0), (17.8, 17.4)], false);
        }
        Ic::Room => {
            p.circle_stroke(at(12.0, 12.0), 8.0 * k, Stroke::new(st.width, alpha(col, 0.35)));
            let l: Vec<Pos2> = (0..=16).map(|i| at(12.0, 12.0) + Vec2::angled((i as f32 / 16.0 * 0.62 - 0.25) * std::f32::consts::TAU) * 8.0 * k).collect();
            p.add(egui::Shape::line(l, st));
        }
        Ic::Check => path(&[(5.0, 12.5), (10.0, 17.5), (19.5, 7.0)], false),
        Ic::Relay => {
            // two ends, and the point in the middle they meet at
            p.circle_stroke(at(12.0, 12.0), 3.0 * k, st);
            for x in [4.0, 20.0] {
                p.circle_filled(at(x, 12.0), 2.0 * k, col);
            }
            path(&[(6.0, 12.0), (9.0, 12.0)], false);
            path(&[(15.0, 12.0), (18.0, 12.0)], false);
        }
        Ic::Plus => {
            path(&[(12.0, 5.0), (12.0, 19.0)], false);
            path(&[(5.0, 12.0), (19.0, 12.0)], false);
        }
        Ic::Close => {
            path(&[(7.0, 7.0), (17.0, 17.0)], false);
            path(&[(17.0, 7.0), (7.0, 17.0)], false);
        }
        Ic::File => {
            path(&[(6.0, 3.5), (13.5, 3.5), (18.0, 8.0), (18.0, 20.5), (6.0, 20.5)], true);
            path(&[(13.5, 3.5), (13.5, 8.0), (18.0, 8.0)], false);
        }
        Ic::Menu => {
            path(&[(4.0, 8.5), (20.0, 8.5)], false);
            path(&[(4.0, 15.5), (14.5, 15.5)], false);
        }
        Ic::Side => {
            bx(3.5, 4.5, 20.5, 19.5, 3.0);
            path(&[(9.8, 4.5), (9.8, 19.5)], false);
        }
        Ic::Dots => {
            for x in [6.0, 12.0, 18.0] {
                p.circle_filled(at(x, 12.0), 1.7 * k, col);
            }
        }
        Ic::Search => {
            p.circle_stroke(at(10.8, 10.8), 6.3 * k, st);
            path(&[(15.5, 15.5), (20.0, 20.0)], false);
        }
        Ic::Down => path(&[(6.5, 9.5), (12.0, 15.0), (17.5, 9.5)], false),
        Ic::Photo => {
            bx(3.5, 4.5, 20.5, 19.5, 3.0);
            p.circle_stroke(at(8.8, 9.6), 1.7 * k, st);
            path(&[(4.5, 17.5), (10.0, 12.8), (13.0, 15.4), (15.8, 12.4), (20.0, 16.4)], false);
        }
        Ic::Camera => {
            path(&[(3.5, 18.8), (3.5, 8.0), (7.6, 8.0), (9.3, 5.2), (14.7, 5.2), (16.4, 8.0), (20.5, 8.0), (20.5, 18.8)], true);
            p.circle_stroke(at(12.0, 13.2), 3.4 * k, st);
        }
        Ic::Globe => {
            p.circle_stroke(at(12.0, 12.0), 8.5 * k, st);
            path(&[(3.5, 12.0), (20.5, 12.0)], false);
            path(&[(12.0, 3.5), (9.2, 6.5), (8.2, 12.0), (9.2, 17.5), (12.0, 20.5)], false);
            path(&[(12.0, 3.5), (14.8, 6.5), (15.8, 12.0), (14.8, 17.5), (12.0, 20.5)], false);
        }
        Ic::Cloud => path(
            &[(7.0, 18.5), (4.8, 17.9), (3.4, 16.2), (3.3, 14.0), (4.6, 12.1), (6.6, 11.3), (7.3, 8.8), (9.3, 6.8), (12.0, 6.2), (14.7, 7.0), (16.5, 9.1), (17.0, 11.3), (19.3, 11.9), (20.7, 13.7), (20.6, 16.3), (19.1, 18.0), (17.0, 18.5)],
            true,
        ),
        Ic::Plan => {
            for (i, y) in [6.0, 12.0, 18.0].into_iter().enumerate() {
                if i == 0 {
                    path(&[(3.5, y), (5.2, y + 1.7), (8.0, y - 2.0)], false);
                } else {
                    p.circle_stroke(at(5.7, y), 1.7 * k, st);
                }
                path(&[(11.5, y), (20.5, y)], false);
            }
        }
        Ic::Team => {
            p.circle_stroke(at(9.0, 8.5), 3.3 * k, st);
            path(&[(3.0, 19.0), (3.6, 16.0), (6.0, 14.4), (9.0, 14.0), (12.0, 14.4), (14.4, 16.0), (15.0, 19.0)], false);
            path(&[(14.8, 5.4), (16.8, 6.2), (17.6, 8.4), (16.8, 10.7), (14.8, 11.6)], false);
            path(&[(17.2, 14.4), (19.8, 15.8), (21.0, 19.0)], false);
        }
        Ic::Changes => {
            path(&[(12.0, 4.0), (12.0, 13.0)], false);
            path(&[(7.5, 8.5), (16.5, 8.5)], false);
            path(&[(7.5, 18.5), (16.5, 18.5)], false);
        }
        Ic::Page => {
            bx(3.5, 4.5, 20.5, 19.5, 3.0);
            path(&[(3.5, 9.0), (20.5, 9.0)], false);
            p.circle_filled(at(6.6, 6.8), 0.9 * k, col);
            p.circle_filled(at(9.4, 6.8), 0.9 * k, col);
        }
        Ic::Copy => {
            bx(8.5, 8.5, 19.5, 20.0, 2.5);
            path(&[(15.5, 5.6), (15.0, 4.4), (13.8, 4.0), (6.4, 4.0), (5.0, 4.6), (4.5, 6.0), (4.5, 14.0), (5.0, 15.3), (6.0, 15.8)], false);
        }
        Ic::Pencil => {
            path(&[(4.5, 19.5), (5.6, 15.0), (16.0, 4.6), (19.4, 8.0), (9.0, 18.4)], true);
            path(&[(13.6, 7.0), (17.0, 10.4)], false);
        }
        // one place, and two others it goes to
        Ic::Share => {
            let (a, b, c) = ((6.5, 12.0), (17.0, 6.0), (17.0, 18.0));
            path(&[(9.0, 10.6), (14.6, 7.4)], false);
            path(&[(9.0, 13.4), (14.6, 16.6)], false);
            for (x, y) in [a, b, c] {
                p.circle_stroke(at(x, y), 2.7 * k, st);
            }
        }
        Ic::Pin => {
            path(&[(8.5, 4.0), (15.5, 4.0)], false);
            path(&[(9.6, 4.0), (9.6, 10.0), (6.8, 14.0), (17.2, 14.0), (14.4, 10.0), (14.4, 4.0)], false);
            path(&[(12.0, 14.0), (12.0, 20.5)], false);
        }
        // two sliders: what can be set
        Ic::Gear => {
            for (y, x) in [(7.5, 15.5), (16.5, 8.5)] {
                path(&[(3.5, y), (x - 2.8, y)], false);
                path(&[(x + 2.8, y), (20.5, y)], false);
                p.circle_stroke(at(x, y), 2.8 * k, st);
            }
        }
        Ic::Person => {
            p.circle_stroke(at(12.0, 8.4), 3.9 * k, st);
            path(&[(4.8, 20.0), (5.6, 17.0), (7.6, 15.0), (10.2, 14.1), (12.0, 14.0), (13.8, 14.1), (16.4, 15.0), (18.4, 17.0), (19.2, 20.0)], false);
        }
        Ic::Chip => {
            bx(6.5, 6.5, 17.5, 17.5, 1.6);
            bx(10.0, 10.0, 14.0, 14.0, 0.4);
            for v in [9.2, 14.8] {
                for (a, b) in [(3.6, 6.5), (17.5, 20.4)] {
                    path(&[(v, a), (v, b)], false);
                    path(&[(a, v), (b, v)], false);
                }
            }
        }
        Ic::Palette => {
            path(&[(12.0, 3.8), (16.4, 4.9), (19.4, 7.8), (20.4, 11.6), (19.2, 14.4), (16.6, 15.0), (14.6, 15.2), (13.8, 16.6), (14.4, 18.4), (13.6, 20.0), (11.4, 20.2), (7.6, 19.0), (4.7, 16.0), (3.6, 12.0), (4.7, 8.0), (7.6, 4.9)], true);
            for (x, y) in [(8.0, 11.6), (10.4, 8.0), (14.6, 8.2)] {
                p.circle_filled(at(x, y), 1.2 * k, col);
            }
        }
        Ic::Phone => {
            bx(7.0, 3.2, 17.0, 20.8, 2.2);
            path(&[(10.8, 17.8), (13.2, 17.8)], false);
        }
        Ic::Link => {
            path(&[(10.6, 8.0), (8.0, 8.0), (5.6, 8.9), (4.2, 10.8), (4.2, 13.2), (5.6, 15.1), (8.0, 16.0), (10.6, 16.0)], false);
            path(&[(13.4, 8.0), (16.0, 8.0), (18.4, 8.9), (19.8, 10.8), (19.8, 13.2), (18.4, 15.1), (16.0, 16.0), (13.4, 16.0)], false);
            path(&[(9.0, 12.0), (15.0, 12.0)], false);
        }
        Ic::Renew => {
            let l: Vec<Pos2> = (0..=22).map(|i| at(12.0, 12.0) + Vec2::angled((i as f32 / 22.0 * 0.8 - 0.06) * std::f32::consts::TAU) * 7.6 * k).collect();
            p.add(egui::Shape::line(l, st));
            path(&[(18.6, 4.0), (18.8, 8.9), (13.9, 8.9)], false);
        }
        Ic::Lock => {
            bx(5.0, 10.5, 19.0, 20.0, 2.0);
            path(&[(8.0, 10.5), (8.0, 7.8), (8.6, 5.8), (10.1, 4.4), (12.0, 3.9), (13.9, 4.4), (15.4, 5.8), (16.0, 7.8), (16.0, 10.5)], false);
            path(&[(12.0, 14.0), (12.0, 16.5)], false);
        }
        Ic::Archive => {
            bx(3.5, 4.5, 20.5, 9.0, 1.5);
            path(&[(5.0, 9.0), (5.0, 19.5), (19.0, 19.5), (19.0, 9.0)], false);
            path(&[(9.5, 13.0), (14.5, 13.0)], false);
        }
        Ic::Trash => {
            path(&[(4.5, 6.5), (19.5, 6.5)], false);
            path(&[(9.0, 6.5), (9.8, 4.0), (14.2, 4.0), (15.0, 6.5)], false);
            path(&[(6.2, 6.5), (7.2, 20.0), (16.8, 20.0), (17.8, 6.5)], false);
        }
        Ic::Chat => {
            path(&[(5.5, 4.5), (18.5, 4.5), (20.5, 6.5), (20.5, 14.5), (18.5, 16.5), (11.5, 16.5), (7.0, 20.5), (7.0, 16.5), (5.5, 16.5), (3.5, 14.5), (3.5, 6.5)], true);
        }
        Ic::Home => {
            path(&[(3.5, 11.5), (12.0, 4.0), (20.5, 11.5)], false);
            path(&[(6.0, 9.5), (6.0, 19.5), (18.0, 19.5), (18.0, 9.5)], false);
        }
    }
}
/// the logo (the PC app's, src\ui\look.rs): a rounded tile that blends blue into violet corner to corner, and a dark V
pub fn logo(p: &Painter, c: Pos2, size: f32) {
    let k = p.ctx().pixels_per_point();
    let n = ((size * k).round() as usize).max(8);
    let (pal, night) = (look().palette, !super::palette::light());
    let id = egui::Id::NULL.with(("logo", n, pal, night));
    let tex: egui::TextureHandle = match p.ctx().data(|d| d.get_temp(id)) {
        Some(t) => t,
        None => {
            let t = p.ctx().load_texture("logo", egui::ColorImage::from_rgba_unmultiplied([n, n], &super::palette::logo_rgba(pal, n, size < super::palette::logo::SMALL, night, super::palette::logo::STILL)), egui::TextureOptions::LINEAR);
            p.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    };
    put_logo(p, c, size, n, tex.id());
}
fn put_logo(p: &Painter, c: Pos2, size: f32, n: usize, tex: egui::TextureId) {
    let k = p.ctx().pixels_per_point();
    // on whole pixels, one to one, so its edges stay sharp
    let min = egui::pos2(((c.x - size / 2.0) * k).round() / k, ((c.y - size / 2.0) * k).round() / k);
    let uv = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    p.image(tex, Rect::from_min_size(min, Vec2::splat(n as f32 / k)), uv, Color32::WHITE);
}
/// the phone is told not to animate (platform.rs asks it at the start)
pub static STILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// the logo's show: how far it is, and what it is drawn with
#[derive(Clone, Default)]
struct Show {
    on: bool,
    done: bool,
    t: f32,
    tex: Option<egui::TextureHandle>,
}
/// the start page's logo, as on the PC (its LookUi::logo_show): once after the start its threads are laid and drop into place, and
/// again when it is pressed
fn logo_show(ui: &Ui, c: Pos2, size: f32) {
    use super::palette::logo as l;
    let ctx = ui.ctx();
    let id = egui::Id::NULL.with("logo show");
    let mut s: Show = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    let r = ui.interact(Rect::from_center_size(c, Vec2::splat(size)), id, Sense::CLICK);
    if r.clicked() || !s.done {
        s = Show { on: true, done: true, ..s };
        s.t = 0.0;
    }
    s.on &= s.t < l::SHOW && !STILL.load(std::sync::atomic::Ordering::Relaxed);
    if s.on {
        let n = ((size * ctx.pixels_per_point()).round() as usize).max(8);
        let pic = egui::ColorImage::from_rgba_unmultiplied([n, n], &super::palette::logo_rgba(look().palette, n, size < l::SMALL, !super::palette::light(), s.t));
        match &mut s.tex {
            Some(t) => t.set(pic, egui::TextureOptions::LINEAR),
            None => s.tex = Some(ctx.load_texture("logo-show", pic, egui::TextureOptions::LINEAR)),
        }
        put_logo(ui.painter(), c, size, n, s.tex.as_ref().unwrap().id());
        s.t += ui.input(|i| i.unstable_dt).min(0.034);
        ctx.request_repaint();
    } else {
        s.tex = None;
        logo(ui.painter(), c, size);
    }
    ctx.data_mut(|d| d.insert_temp(id, s));
}
/// the palette's own picture with its texture, or hushed (`under`) for lettering to stand on; nothing with Vabrik's own colours.
/// On a phone it is worked out beside the app (it can take a quarter of a second), and until then the smooth colours stand there
pub fn picture(p: &Painter, r: Rect, round: f32, under: bool) -> bool {
    let tex = painted(p, if under { "under" } else { "face" }, r.size());
    if let Some(t) = &tex {
        part(p, r, r, CornerRadius::same(round as u8), t);
    }
    tex.is_some()
}
/// how much of the message box is its own colour: a little of the glow comes through
pub const GLASS: f32 = 0.82;
/// how much of the glow's foot is the message box's own place, in points
const BOX_HIGH: f32 = 140.0;
/// the palette behind the message box, over the whole width of the page and up from `foot` (where the keyboard begins, or the
/// screen ends). `lit`: 0 at rest, 1 while a model works; `rise`: how far its upper end is drawn out, 0 to 1
pub fn glow(p: &Painter, page: Rect, foot: f32, lit: f32, rise: f32) {
    if let Some(t) = painted(p, "glow", egui::vec2(page.width(), super::palette::GLOW)) {
        for (r, of) in super::palette::glow_parts(page.left(), page.right(), foot, BOX_HIGH, rise, 1.0) {
            p.add(egui::epaint::RectShape::filled(r, CornerRadius::ZERO, Color32::WHITE).with_texture(t.id(), of));
            // (what is painted is the brightest it gets: at rest the page lies over it like a thin sheet)
            p.rect_filled(r, 0.0, alpha(BG(), 0.38 * (1.0 - lit.clamp(0.0, 1.0))));
        }
    }
}
/// under the owner's own words: the palette as if it hung behind the whole screen, so that a message changes its colour on its way
pub fn words_ground(p: &Painter, r: Rect, round: f32) -> bool {
    let of = p.ctx().content_rect();
    let tex = painted(p, "words", of.size());
    if let Some(t) = &tex {
        part(p, r, of, CornerRadius::same(round as u8), t);
    }
    tex.is_some()
}
/// a piece `r` of a picture that covers `of`
fn part(p: &Painter, r: Rect, of: Rect, round: CornerRadius, t: &egui::TextureHandle) {
    let u = |q: egui::Pos2| egui::pos2((q.x - of.left()) / of.width(), (q.y - of.top()) / of.height());
    p.add(egui::epaint::RectShape::filled(r, round, Color32::WHITE).with_texture(t.id(), Rect::from_min_max(u(r.min), u(r.max))));
}
/// one of the palette's pictures: its "face", "under" lettering, the "glow" behind the message box, the ground of one's own "words"
fn painted(p: &Painter, what: &'static str, of: Vec2) -> Option<egui::TextureHandle> {
    use super::palette::{self, PALETTES};
    let l = look();
    if !l.shows_gradient() || of.x < 1.0 || of.y < 1.0 {
        return None;
    }
    let draw = move |l: &Look, tex: &str, size: [usize; 2], k: f32| {
        let pal = &PALETTES[l.palette];
        match what {
            "glow" => palette::glow(pal, tex, size, k, l.light, BOX_HIGH),
            "words" => palette::words(pal, tex, size, k, l.light),
            _ => palette::picture(pal, tex, size, k, (what == "under").then_some(l.light)),
        }
    };
    let k = p.ctx().pixels_per_point();
    let size = [(of.x * k).round() as usize, (of.y * k).round() as usize];
    let id = egui::Id::NULL.with(("picture", what));
    type Kept = (([usize; 2], Look), Option<egui::TextureHandle>);
    let key = (size, l.clone());
    let kept: Option<Kept> = p.ctx().data(|d| d.get_temp(id));
    match kept {
        Some((of, t)) if of == key => t,
        _ => {
            let ctx = p.ctx().clone();
            let key2 = key.clone();
            let make = move || {
                let l = &key2.1;
                let t = ctx.load_texture(what, draw(l, l.texture(), size, k), egui::TextureOptions::LINEAR);
                ctx.data_mut(|d| {
                    // (another look or size may have been asked for meanwhile)
                    if d.get_temp::<Kept>(id).is_none_or(|(of, _)| of == key2) {
                        d.insert_temp::<Kept>(id, (key2.clone(), Some(t.clone())));
                    }
                });
                ctx.request_repaint();
                t
            };
            // (the simulator, one pixel to a point, has it at once: its screens are saved as pictures)
            if k > 1.0 && size[0] * size[1] > 60_000 {
                // the same colours without the texture stand in
                let t = p.ctx().load_texture(what, draw(&l, "", [2, 96], 1.0), egui::TextureOptions::LINEAR);
                p.ctx().data_mut(|d| d.insert_temp::<Kept>(id, (key, Some(t.clone()))));
                std::thread::spawn(make);
                Some(t)
            } else {
                p.ctx().data_mut(|d| d.insert_temp::<Kept>(id, (key, None)));
                Some(make())
            }
        }
    }
}
/// the face of the start page: the palette's picture with the logo on it, or the logo alone
pub fn face(ui: &mut Ui, high: f32) {
    if !look().shows_gradient() {
        let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 56.0), Sense::hover());
        logo_show(ui, r.center(), 56.0);
        return;
    }
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), high), Sense::hover());
    let p = ui.painter();
    if !picture(p, r, BOX, false) {
        p.rect_filled(r, BOX, BG2());
    }
    let n = if high < 120.0 { 48.0 } else { 60.0 };
    let tile = Rect::from_center_size(r.center(), Vec2::splat(n));
    p.add(egui::epaint::Shadow { offset: [0, 4], blur: 22, spread: 0, color: Color32::from_black_alpha(110) }.as_shape(tile, CornerRadius::same((n / 4.0) as u8)));
    logo_show(ui, r.center(), n);
}

// ---------------------------------------------------------------- pieces
// ---- even: every gap and every corner has one of these sizes (docs/DESIGN.md, "Even"). A page uses the names, never a number
/// between a name and its second line
pub const HAIR: f32 = 2.0;
pub const TIGHT: f32 = 4.0;
/// between things that belong together
pub const GAP: f32 = 8.0;
/// between parts of a page
pub const STEP: f32 = 12.0;
/// from an edge to what is in it
pub const EDGE: f32 = 16.0;
pub const WIDE: f32 = 24.0;
/// the corners of something small inside a box
pub const SMALL: f32 = 8.0;
/// the corners of a box
pub const BOX: f32 = 14.0;
/// the corners of the message box and of a sheet
pub const LARGE: f32 = 28.0;
/// half the height of a button, and of a message with one line
pub const ONE_LINE: f32 = 21.0;
/// a pill: half the height, whatever it is
pub fn half(r: Rect) -> f32 {
    r.height() / 2.0
}
pub fn heading(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).font(strong(14.0)).color(MUTED()));
}
pub fn muted(ui: &mut Ui, t: impl Into<String>, size: f32) -> Response {
    ui.add(egui::Label::new(RichText::new(t.into()).font(sans(size)).line_height(Some(size * 1.42)).color(MUTED())).wrap())
}
pub fn danger_b(t: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(t.to_string()).font(strong(15.0)).color(BAD())).fill(over(BG2(), BAD(), 0.10)).stroke(Stroke::NONE).corner_radius(ONE_LINE)
}
/// the one to press, among others of its kind
pub fn primary_b(t: &str) -> egui::Button<'static> {
    egui::Button::new(RichText::new(t.to_string()).font(strong(15.0)).color(INK())).fill(PAPER()).stroke(Stroke::NONE).corner_radius(ONE_LINE)
}
pub fn button(ui: &mut Ui, enabled: bool, t: &str) -> Response {
    ui.add_enabled(enabled, egui::Button::new(RichText::new(t).font(strong(15.0))).min_size(egui::vec2(0.0, 46.0)))
}
/// a button as wide as its words, tall enough for a thumb; several stand in one row (`buttons`)
pub fn fit(ui: &mut Ui, enabled: bool, b: egui::Button<'static>) -> Response {
    // (not in a scope of its own: a row goes on in its next line only for what is put into it directly)
    let was = std::mem::replace(&mut ui.spacing_mut().button_padding.x, 14.0);
    let r = ui.add_enabled(enabled, b.min_size(egui::vec2(0.0, 42.0)).wrap_mode(egui::TextWrapMode::Extend));
    ui.spacing_mut().button_padding.x = was;
    r
}
/// a row of buttons, the next line only when they really do not fit
pub fn buttons<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(GAP, GAP);
        add(ui)
    })
    .inner
}
/// the one thing to do here: ink on paper; until it can be pressed it is only an outline of itself
pub fn primary(ui: &mut Ui, enabled: bool, t: &str) -> Response {
    let (ink, paper) = if enabled { (INK(), PAPER()) } else { (MUTED(), BG3()) };
    let b = egui::Button::new(RichText::new(t.to_string()).font(strong(15.5)).color(ink)).fill(paper).stroke(Stroke::NONE).corner_radius(ONE_LINE).sense(if enabled { Sense::click() } else { Sense::hover() });
    // (drawn as an outline of itself while it cannot be pressed, not greyed by the toolkit)
    fit(ui, true, b)
}
pub fn galley(p: &Painter, t: &str, font: FontId, col: Color32, w: f32) -> Arc<egui::Galley> {
    let mut j = egui::text::LayoutJob::simple_singleline(t.replace(['\n', '\r'], " "), font, col);
    j.wrap = egui::text::TextWrapping::truncate_at_width(w.max(10.0));
    p.layout_job(j)
}
pub fn chip(ui: &mut Ui, t: &str, color: Option<Color32>) -> Response {
    let (fg, bg) = match color {
        Some(c) => (c, alpha(c, 0.13)),
        None => (MUTED(), BG3()),
    };
    let g = galley(ui.painter(), t, strong(12.5), fg, ui.available_width().max(60.0) - 16.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(g.size().x + 16.0, 24.0), Sense::hover());
    ui.painter().rect_filled(rect, half(rect), bg);
    ui.painter().galley(rect.center() - g.size() / 2.0, g, fg);
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, t));
    resp
}
/// a tinted label drawn with its right edge at `right`; returns its width
pub fn pill(p: &Painter, right: Pos2, t: &str, col: Color32) -> f32 {
    let g = galley(p, t, strong(12.5), col, 160.0);
    let r = Rect::from_min_size(right - egui::vec2(g.size().x + 16.0, 12.0), egui::vec2(g.size().x + 16.0, 24.0));
    p.rect_filled(r, half(r), alpha(col, 0.13));
    p.galley(r.center() - g.size() / 2.0, g, col);
    r.width()
}
pub fn card_frame() -> Frame {
    Frame::new().fill(BG2()).corner_radius(BOX).inner_margin(Margin::same(16))
}
/// something waits for the owner: lamp light on its edge
pub fn card_wait(c: Color32) -> Frame {
    card_frame().fill(over(BG(), c, 0.06)).stroke(Stroke::new(1.0, over(BG(), c, 0.5)))
}
pub fn code_frame() -> Frame {
    Frame::new().fill(CODE_BG()).corner_radius(SMALL).inner_margin(Margin::symmetric(12, 8))
}
/// a row to press: `h` high, lit while a finger is on it
pub fn row(ui: &mut Ui, h: f32, fill: Color32) -> (Rect, Response) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), h), Sense::click());
    let f = if resp.is_pointer_button_down_on() { over(fill, TEXT(), 0.07) } else { fill };
    ui.painter().rect_filled(rect, BOX, f);
    (rect, resp)
}
/// a star of five points: filled, or only its edge
pub fn star(p: &Painter, at: Pos2, r: f32, col: Color32, full: bool) {
    let l: Vec<Pos2> = (0..10)
        .map(|i| {
            let (a, r) = (std::f32::consts::PI * (i as f32 / 5.0 - 0.5), if i % 2 == 0 { r } else { r * 0.42 });
            at + Vec2::new(a.cos() * r, a.sin() * r)
        })
        .collect();
    if full {
        let mut m = egui::Mesh::default();
        m.colored_vertex(at, col);
        l.iter().for_each(|v| m.colored_vertex(*v, col));
        (0..10).for_each(|i| m.add_triangle(0, i + 1, (i + 1) % 10 + 1));
        p.add(egui::Shape::mesh(m));
    }
    p.add(egui::Shape::closed_line(l, Stroke::new(1.5, col)));
}
/// an icon to press, with room for a thumb around it
pub fn quiet(ui: &mut Ui, ic: Ic, size: f32, name: &str) -> Response {
    let (r, resp) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
    let on = resp.is_pointer_button_down_on();
    if on || resp.hovered() {
        ui.painter().circle_filled(r.center(), 20.0, if on { BG3() } else { BG2() });
    }
    icon(ui.painter(), ic, r.center(), size, if on { TEXT() } else { over(BG(), TEXT(), 0.78) });
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    resp
}
/// a soft round button as wide as its words: what it is, and behind it something quieter
pub fn soft(ui: &mut Ui, ic: Option<Ic>, t: &str, more: &str, col: Color32) -> Response {
    let p = ui.painter().clone();
    let w = ui.available_width().max(60.0);
    let left = if ic.is_some() { 40.0 } else { EDGE };
    let room = w - left - GAP - EDGE;
    let a = galley(&p, t, strong(14.5), col, room);
    let b = (!more.is_empty()).then(|| galley(&p, more, sans(14.5), MUTED(), (room - a.size().x).max(20.0)));
    let wide = left + a.size().x + b.as_ref().map_or(0.0, |b| b.size().x + GAP) + EDGE;
    let (r, resp) = ui.allocate_exact_size(egui::vec2(wide, 40.0), Sense::click());
    let on = resp.is_pointer_button_down_on();
    p.rect_filled(r, half(r), if on { LINE() } else if resp.hovered() { over(BG3(), TEXT(), 0.05) } else { BG3() });
    if let Some(ic) = ic {
        icon(&p, ic, egui::pos2(r.left() + 22.0, r.center().y), 18.0, col);
    }
    let x = r.left() + left;
    p.galley(egui::pos2(x, r.center().y - a.size().y / 2.0), a.clone(), col);
    if let Some(b) = b {
        p.galley(egui::pos2(x + a.size().x + GAP, r.center().y - b.size().y / 2.0), b, MUTED());
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{} {}", t, more).trim().to_string()));
    resp
}
/// one of a few choices, with what it means below its name
pub fn one_of(ui: &mut Ui, on: bool, live: bool, t: &str, say: &str) -> bool {
    let p = ui.painter().clone();
    let w = ui.available_width();
    let col = if live { TEXT() } else { MUTED() };
    let mut job = egui::text::LayoutJob::simple(say.into(), sans(14.0), MUTED(), w - 44.0);
    job.sections.iter_mut().for_each(|s| s.format.line_height = Some(14.0 * 1.42));
    let g = p.layout_job(job);
    // (nothing said under the name: one line, in the middle)
    let h = if say.is_empty() { 48.0 } else { g.size().y + 50.0 };
    let (r, resp) = ui.allocate_exact_size(egui::vec2(w, h), if live { Sense::click() } else { Sense::hover() });
    if resp.is_pointer_button_down_on() {
        p.rect_filled(r.expand2(egui::vec2(GAP, 0.0)), BOX, BG3());
    }
    p.text(egui::pos2(r.left(), if say.is_empty() { r.center().y } else { r.top() + 22.0 }), Align2::LEFT_CENTER, t, strong(16.0), col);
    p.galley(egui::pos2(r.left(), r.top() + 37.0), g, MUTED());
    if on {
        icon(&p, Ic::Check, egui::pos2(r.right() - 14.0, r.center().y), 20.0, ACCENT());
    }
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, live, on, t));
    live && resp.clicked()
}
/// a switch, drawn around `c`; `id`: what moves its knob
pub fn knob(ui: &Ui, id: egui::Id, c: Pos2, on: bool) {
    let a = ui.ctx().animate_bool_with_time(id, on, 0.14);
    let s = Rect::from_center_size(c, egui::vec2(46.0, 27.0));
    let p = ui.painter();
    p.rect_filled(s, half(s), over(BG3(), PAPER(), a));
    p.circle_filled(egui::pos2(egui::lerp(s.left() + 13.5..=s.right() - 13.5, a), s.center().y), 10.0, over(MUTED(), INK(), a));
}
/// words and a switch behind them; true when it was pressed
pub fn switch(ui: &mut Ui, on: bool, t: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), Sense::click());
    let p = ui.painter();
    let g = galley(p, t, sans(16.0), TEXT(), r.width() - 70.0);
    p.galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, TEXT());
    knob(ui, resp.id, egui::pos2(r.right() - 24.0, r.center().y), on);
    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Switch, true, on, t));
    resp.clicked()
}
/// only what one should notice has a dot: it waits, works, failed or is new
pub fn dot(p: &Painter, c: Pos2, status: &str) {
    match status {
        "waiting" | "escalated" | "blocked" => {
            p.circle_filled(c, 4.5, WAIT());
        }
        "working" | "running" | "review" => {
            p.circle_filled(c, 4.5, ACCENT());
        }
        "queued" => {
            p.circle_stroke(c, 4.5, Stroke::new(1.6, ACCENT()));
        }
        "error" | "failed" | "refused" => {
            p.circle_filled(c, 4.5, BAD());
        }
        "new" => {
            p.circle_filled(c, 4.5, OK());
        }
        // (two bars, and nothing lit: nobody is at work and nobody waits)
        "paused" => {
            for x in [-2.5, 2.5] {
                p.rect_filled(Rect::from_center_size(c + egui::vec2(x, 0.0), egui::vec2(2.5, 10.0)), 0.5, MUTED());
            }
        }
        _ => {}
    }
}
/// a choice of two or more, one of them on
pub fn segments(ui: &mut Ui, on: usize, names: &[&str]) -> Option<usize> {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 48.0), Sense::hover());
    ui.painter().rect_filled(rect, BOX, CODE_BG());
    let w = (rect.width() - 8.0) / names.len() as f32;
    let mut hit = None;
    for (i, n) in names.iter().enumerate() {
        let r = Rect::from_min_size(rect.min + egui::vec2(4.0 + w * i as f32, 4.0), egui::vec2(w, 40.0));
        let resp = ui.interact(r, ui.scope_id().with(("seg", *n)), Sense::click());
        if i == on {
            ui.painter().rect_filled(r, SMALL, BG3());
        }
        ui.painter().text(r.center(), Align2::CENTER_CENTER, n, strong(14.5), if i == on { TEXT() } else { MUTED() });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::RadioButton, true, i == on, *n));
        if resp.clicked() {
            hit = Some(i);
        }
    }
    hit
}
pub fn field<'a>(hint: &str, value: &'a mut String, font: FontId) -> egui::TextEdit<'a> {
    egui::TextEdit::singleline(value).hint_text(RichText::new(hint).font(font.clone()).color(alpha(MUTED(), 0.6))).desired_width(f32::INFINITY).font(font).margin(Margin::symmetric(16, 12))
}
/// a field that holds no more than `n` letters
pub fn at_most(t: &mut String, n: usize) {
    if let Some((at, _)) = t.char_indices().nth(n) {
        t.truncate(at);
    }
}
pub fn status_color(s: &str) -> Color32 {
    match s {
        "waiting" | "escalated" => WAIT(),
        "blocked" => WARN(),
        "working" | "running" | "queued" | "review" => ACCENT(),
        "error" | "failed" | "refused" => BAD(),
        "done" | "applied" => OK(),
        _ => MUTED(),
    }
}

pub fn code_text(ui: &mut Ui, t: &str, col: Color32) {
    code_frame().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(t).font(mono(12.5)).color(col)).wrap());
    });
}

#[cfg(test)]
mod colour {
    use super::*;
    /// (the look is one for the whole program: these tests take turns)
    ///  The picture is really drawn: in a palette's colours, on the page and hushed under the menu
    #[test]
    fn the_start_page_and_the_menu_have_their_picture() {
        let _turn = turn();
        assert!(include_str!("home.rs").contains("face(ui, high);"), "the start page shows the palette's picture");
        assert_eq!(include_str!("home.rs").matches("under, 0.0, true);").count(), 2, "the palette lies under the menu, in the drawer and beside the page");
        let ctx = egui::Context::default();
        let drawn = |l: Look| {
            let mut n = (false, false);
            let l = &l;
            let _ = ctx.run_ui(Default::default(), |ui| {
                wear(ui.ctx(), l.clone());
                let r = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(120.0, 60.0));
                n = (picture(ui.painter(), r, BOX, false), picture(ui.painter(), r, 0.0, true));
            });
            n
        };
        assert_eq!(drawn(Look::from_json(&serde_json::json!({"palette": "kyoto-dusk"}))), (true, true));
        assert_eq!(drawn(Look::from_json(&serde_json::json!({"palette": "fuji-morning", "light": true}))), (true, true));
        // the owner can switch it off, and Vabrik's own colours have the logo alone
        assert_eq!(drawn(Look::from_json(&serde_json::json!({"palette": "kyoto-dusk", "gradient": false}))), (false, false));
        assert_eq!(drawn(Look::default()), (false, false));
    }
    /// each word reads on the glow behind the message box and on the ground of the owner's own words (palette.rs, `unread`)
    #[test]
    fn every_word_reads_on_the_glow_and_on_the_words_ground() {
        let low = crate::palette::unread(BOX_HIGH, GLASS);
        assert!(low.is_empty(), "{} of them\n{}", low.len(), low.join("\n"));
    }
    /// "Tap again to forget" is longer than "Forget this PC": the button after it goes to the next line, not off the screen
    #[test]
    fn a_row_of_buttons_stays_on_the_screen() {
        let ctx = egui::Context::default();
        let raw = egui::RawInput { screen_rect: Some(Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(300.0, 600.0))), ..Default::default() };
        let row = |second: &str| {
            let mut at = vec![];
            let _ = ctx.run_ui(raw.clone(), |ui| {
                buttons(ui, |ui| at = ["Reconnect", second, "Add a PC"].map(|t| fit(ui, true, egui::Button::new(t.to_string())).rect).to_vec());
            });
            at
        };
        row("");
        let (short, long) = (row("Forget"), row("Tap again to forget this one"));
        assert!(short.iter().all(|r| r.top() == short[0].top() && r.right() <= 300.0), "{short:?}");
        assert!(long[1].top() == long[0].top() && long[2].top() > long[1].bottom() && long.iter().all(|r| r.right() <= 300.0), "{long:?}");
    }
    /// on a phone's screen something stands there in the first frame already, and the whole picture soon after
    #[test]
    fn the_app_does_not_wait_for_its_picture() {
        let _turn = turn();
        let ctx = egui::Context::default();
        ctx.set_pixels_per_point(2.6);
        let look = Look::from_json(&serde_json::json!({"palette": "fuji-morning", "light": true}));
        let wide = |ctx: &egui::Context| {
            let mut there = false;
            let _ = ctx.run_ui(Default::default(), |ui| {
                LOOK.lock().unwrap_or_else(|e| e.into_inner()).replace(look.clone());
                there = picture(ui.painter(), Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(380.0, 148.0)), BOX, false);
            });
            let of: Option<(([usize; 2], Look), Option<egui::TextureHandle>)> = ctx.data(|d| d.get_temp(egui::Id::NULL.with(("picture", "face"))));
            (there, of.and_then(|x| x.1).map_or(0, |t| t.resolution_vec2().x as usize))
        };
        // (the first frame of a context still has its old scale)
        wide(&ctx);
        assert_eq!(wide(&ctx), (true, 2));
        let t = std::time::Instant::now();
        while wide(&ctx).1 != 988 {
            assert!(t.elapsed().as_secs() < 20, "the picture came");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    }
}
#[cfg(test)]
mod even {
    /// the arguments of a call that begins at `at` (just behind its bracket), as far as its own commas divide them
    fn args(t: &str, at: usize) -> Vec<String> {
        let (mut deep, mut out) = (0, vec![String::new()]);
        for c in t[at..].chars() {
            match c {
                '(' | '[' | '{' => deep += 1,
                ')' | ']' | '}' if deep == 0 => break,
                ')' | ']' | '}' => deep -= 1,
                ',' if deep == 0 => {
                    out.push(String::new());
                    continue;
                }
                _ => {}
            }
            out.last_mut().unwrap().push(c);
        }
        out.iter().map(|a| a.trim().to_string()).collect()
    }
    fn bare(t: &str) -> Vec<String> {
        let number = |a: &str| a.starts_with(|c: char| c.is_ascii_digit()) && a != "0.0" && !a.contains("half(") && a.chars().all(|c| c.is_ascii_digit() || c == '.');
        let mut l = vec![];
        for (call, n) in [("add_space(", 0), ("corner_radius(", 0), ("rect_filled(", 1), ("rect_stroke(", 1)] {
            for (i, _) in t.match_indices(call) {
                if args(t, i + call.len()).get(n).is_some_and(|a| number(a)) {
                    l.push(t[i..].lines().next().unwrap_or("").chars().take(90).collect());
                }
            }
        }
        for (i, _) in t.match_indices("item_spacing") {
            let line = t[i..].lines().next().unwrap_or("");
            if line.split_once(" = ").is_some_and(|(_, v)| number(v.trim_end_matches(';')) || v.contains("vec2(") && args(v, v.find('(').unwrap() + 1).iter().any(|a| number(a))) {
                l.push(line.into());
            }
        }
        l
    }
    /// gaps and corners have names (docs/DESIGN.md, "Even"): a page that writes a number of its own is how the app got nine gaps and
    /// twenty corners
    #[test]
    fn pages_use_the_named_sizes() {
        for (f, t) in [("home", include_str!("home.rs")), ("chat", include_str!("chat.rs")), ("compose", include_str!("compose.rs")), ("work", include_str!("work.rs")), ("views", include_str!("views.rs")), ("files", include_str!("files.rs")), ("rich", include_str!("rich.rs"))] {
            assert_eq!(bare(t), Vec::<String>::new(), "{}.rs: use HAIR, TIGHT, GAP, STEP, EDGE, WIDE or SMALL, BOX, LARGE, half()", f);
        }
        assert_eq!(bare("ui.add_space(6.0); p.rect_filled(f(a, b), 9.0, C); s.item_spacing.x = 5.0; s.item_spacing = vec2(8.0, GAP);").len(), 4);
        assert_eq!(bare("ui.add_space(GAP); p.rect_filled(r, half(r), C); p.rect_filled(r, 0.0, C); s.item_spacing.x = 0.0;").len(), 0);
    }
}
