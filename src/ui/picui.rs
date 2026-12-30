// A picture that a model made, in the chat: as large as it is good to look at, with its card below (convo.rs). It is read from the
// drive beside the window's work, and only those that were in sight last are kept: a chat can hold a hundred of them.
use super::theme::*;
use super::uitest::probe;
use crate::util::*;
use eframe::egui::{self, Rect, Sense, Ui, vec2};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// points at most, and how many pixels are read for them
const W: f32 = 460.0;
const H: f32 = 460.0;
const PX: u32 = 1024;
/// pictures kept
const KEEP: usize = 24;

enum Pic {
    Coming,
    Here(egui::TextureHandle),
    None,
}
#[derive(Clone, Default)]
struct Pics(Arc<Mutex<HashMap<String, (Pic, f64)>>>);

/// how large a picture of `w` x `h` stands in a chat with `room` points of width
pub fn fit(w: f32, h: f32, room: f32) -> egui::Vec2 {
    let (w, h) = (w.max(1.0), h.max(1.0));
    let k = (W.min(room) / w).min(H / h).min(1.0);
    vec2((w * k).max(48.0).min(room.max(48.0)), (h * k).max(48.0))
}
fn tex(ctx: &egui::Context, path: &str, bytes: u64) -> Option<Option<egui::TextureHandle>> {
    let all = ctx.data_mut(|d| d.get_temp_mut_or_default::<Pics>(egui::Id::new("made-pics")).clone());
    let now = ctx.input(|i| i.time);
    // (a file that was written again under its name is another picture)
    let key = format!("{}|{}", path, bytes);
    let mut m = all.0.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, at)) = m.get_mut(&key) {
        *at = now;
        return match p {
            Pic::Coming => None,
            Pic::Here(t) => Some(Some(t.clone())),
            Pic::None => Some(None),
        };
    }
    if m.len() >= KEEP {
        let mut l: Vec<(f64, String)> = m.iter().filter(|(_, (p, _))| !matches!(p, Pic::Coming)).map(|(k, (_, t))| (*t, k.clone())).collect();
        l.sort_by(|a, b| a.0.total_cmp(&b.0));
        l.iter().take((m.len() + 1).saturating_sub(KEEP)).filter(|x| now - x.0 > 1.0).for_each(|(_, k)| _ = m.remove(k));
    }
    m.insert(key.clone(), (Pic::Coming, now));
    drop(m);
    let (ctx, path, all) = (ctx.clone(), path.to_string(), all.clone());
    std::thread::spawn(move || {
        let p = match crate::media::picture(std::path::Path::new(&path), PX) {
            Ok((p, ..)) => Pic::Here(ctx.load_texture(&key, egui::ColorImage::from_rgba_unmultiplied([p.w as usize, p.h as usize], &p.rgba), egui::TextureOptions::LINEAR)),
            Err(_) => Pic::None,
        };
        if let Some(x) = all.0.lock().unwrap_or_else(|e| e.into_inner()).get_mut(&key) {
            x.0 = p;
        }
        ctx.request_repaint();
    });
    None
}
/// the picture of a card, with its own place from the first moment. true: it was clicked
pub fn show(ui: &mut Ui, f: &Value) -> bool {
    let (Some(w), Some(h)) = (f["w"].as_f64(), f["h"].as_f64()) else { return false };
    let (rect, resp) = ui.allocate_exact_size(fit(w as f32, h as f32, ui.available_width()), Sense::click());
    if ui.is_rect_visible(rect) {
        // (of a film: one picture of it, with a sign that it plays)
        let film = f["still"].as_str();
        match tex(ui.ctx(), film.unwrap_or(str_of(f, "path")), f["bytes"].as_u64().unwrap_or(0)) {
            Some(Some(t)) => {
                let all = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
                ui.painter().add(egui::epaint::RectShape::filled(rect, BOX, egui::Color32::WHITE).with_texture(t.id(), all));
                let hot = ui.ctx().animate_bool(resp.id.with("hot"), resp.hovered() || resp.has_focus());
                if hot > 0.0 {
                    ui.painter().rect_filled(rect, BOX, dim((24.0 * hot) as u8));
                }
                if film.is_some() {
                    let (c, r) = (rect.center(), (rect.height() * 0.13).clamp(14.0, 28.0));
                    ui.painter().circle_filled(c, r, egui::Color32::from_black_alpha(150 + (60.0 * hot) as u8));
                    let k = r * 0.42;
                    let tip = [c + vec2(-k * 0.75, -k), c + vec2(k * 1.15, 0.0), c + vec2(-k * 0.75, k)];
                    ui.painter().add(egui::Shape::convex_polygon(tip.to_vec(), egui::Color32::WHITE, egui::Stroke::NONE));
                    if let Some(s) = f["secs"].as_f64() {
                        let g = ui.painter().layout_no_wrap(crate::attach::clock(s.round()), bold(12.0), egui::Color32::WHITE);
                        let b = Rect::from_min_size(rect.right_bottom() - g.size() - vec2(20.0, 14.0), g.size() + vec2(12.0, 6.0));
                        ui.painter().rect_filled(b, SMALL, egui::Color32::from_black_alpha(150));
                        ui.painter().galley(b.center() - g.size() / 2.0, g, egui::Color32::WHITE);
                    }
                }
                probe(&format!("made-pic:{}", str_of(f, "name")), &resp);
            }
            none => {
                ui.painter().rect_filled(rect, BOX, BG2());
                let t = if none.is_none() { "" } else { "This picture cannot be shown here" };
                ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, t, sans(13.0), MUTED());
            }
        }
    }
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, if f["still"].is_string() { format!("Play {}", str_of(f, "name")) } else { format!("Show {} large", str_of(f, "name")) }));
    let hit = resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked();
    ui.add_space(TIGHT);
    hit
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_picture_keeps_its_form() {
        assert_eq!(fit(1024.0, 1024.0, 900.0), vec2(460.0, 460.0));
        assert_eq!(fit(1344.0, 768.0, 900.0).x, 460.0);
        assert!((fit(768.0, 1344.0, 900.0).y - 460.0).abs() < 0.1);
        assert_eq!(fit(64.0, 64.0, 900.0), vec2(64.0, 64.0));
        assert_eq!(fit(1024.0, 1024.0, 300.0), vec2(300.0, 300.0));
        assert!(fit(4000.0, 10.0, 460.0).y >= 48.0);
    }
}
