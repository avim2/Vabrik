// A screen for trying what the phone does for the app (`build-apk.ps1 -Lab`, never in the app itself): every kind of text field,
// the clipboard, sharing, photos, emoji, pages. It writes what happens to the phone's log, which the app never does: only test
// texts belong here. docs of the steps: .claude/skills/verify.
use crate::platform::{Kind, Platform};
use eframe::egui::{self, Color32, Id, Key, RichText, TextEdit};
use std::collections::HashMap;

/// tries every way out that a page has, and writes on itself what came of it
const HOSTILE: &str = include_str!("lab-page.html");
/// a page as models make them, and the way the PC wraps it (../../src/pages.rs)
const CHART: &str = "<!doctype html><html><head><meta name=viewport content='width=device-width,initial-scale=1'><style>body{font:16px sans-serif;margin:20px;color:#223}rect{fill:#3b8f7f}button{font-size:16px;padding:8px 14px}</style></head><body><h1>Sales by month</h1><p>Tap the button to sort. A smile: \u{1F600}</p><button onclick='go()'>Sort</button><svg id=s width=320 height=220></svg><p id=t></p><script>let v=[40,90,60,130,170,110],n=['Jan','Feb','Mar','Apr','May','Jun'];function draw(){s.innerHTML=v.map((h,i)=>`<rect x=${i*52} y=${190-h} width=40 height=${h}></rect><text x=${i*52+6} y=208>${h}</text>`).join('')}function go(){v.sort((a,b)=>a-b);draw();t.textContent='Sorted.'}draw()</script>LONG</body></html>";
fn wrapped(html: &str) -> String {
    let esc = |s: &str| s.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;");
    let html = html.replace("LONG", &"<p>One more line of the report, long enough to go over the edge of a phone and be broken there.</p>".repeat(20));
    format!("<!doctype html>\n<html><head><meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data: blob:; font-src data:; media-src data: blob:; form-action 'none'; base-uri 'none'\">\n<meta http-equiv=\"x-dns-prefetch-control\" content=\"off\">\n<meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\n<title>x</title>\n<style>html,body{{margin:0;height:100%}}body{{display:flex;flex-direction:column}}p{{flex:none;margin:0;padding:7px 14px;font:13px/1.4 'Segoe UI',sans-serif;background:#1b1a18;color:#ece7dc}}iframe{{flex:1;min-height:0;border:0;width:100%;display:block}}</style></head>\n<body><p>Made by a model in <b>Shop</b>. Never type a password here.</p><iframe sandbox=\"allow-scripts\" title=\"x\" srcdoc=\"{}\"></iframe></body></html>\n", esc(&html))
}
const LAUGH: [&str; 12] = ["\u{1F600}", "\u{2764}\u{FE0F}", "\u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467}", "\u{1F1E9}\u{1F1EA}", "\u{1F44D}\u{1F3FD}", "1\u{FE0F}\u{20E3}", "\u{2705}", "\u{1F680}", "\u{26A0}\u{FE0F}", "\u{1F3F4}\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}", "\u{1FAE0}", "\u{10FFFD}"];

pub struct Lab {
    p: Platform,
    text: HashMap<&'static str, String>,
    said: String,
    sent: u32,
    log: Vec<String>,
    faces: Vec<Option<egui::TextureHandle>>,
    keys: (f32, f32),
}
impl Lab {
    /// in the look the app was left in
    pub fn new(p: Platform, ctx: &egui::Context) -> Lab {
        crate::theme::wear(ctx, crate::store::Store::new(p.data.clone()).look());
        p.light_look(crate::palette::light());
        Lab { p, text: HashMap::new(), said: String::new(), sent: 0, log: vec![], faces: vec![], keys: (0.0, 0.0) }
    }
    fn note(&mut self, t: String) {
        eprintln!("LAB {}", t);
        self.log.push(t);
    }
}
impl eframe::App for Lab {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(ctx.content_rect(), 0.0, crate::theme::BG());
        let (top, bottom) = self.p.insets();
        let ppp = ctx.pixels_per_point();
        let keys = self.p.keyboard_height();
        if keys != self.keys {
            self.keys = keys;
            eprintln!("LAB keyboard {} of {} at {:.3}", keys.0, keys.1, ctx.input(|i| i.time));
        }
        if self.faces.is_empty() {
            let t = std::time::Instant::now();
            for (n, e) in LAUGH.iter().enumerate() {
                let got = self.p.emoji(e, 64);
                eprintln!("LAB emoji {} {:?}", n, got.as_ref().map(|g| (g.0, g.1)));
                self.faces.push(got.map(|(w, h, px)| ctx.load_texture(format!("e{}", n), egui::ColorImage::from_rgba_unmultiplied([w, h], &px), Default::default())));
            }
            eprintln!("LAB emoji took {:.1} ms for {}", t.elapsed().as_secs_f64() * 1000.0, LAUGH.len());
        }
        for (place, r) in self.p.picked() {
            let t = match r {
                Ok(mut f) => {
                    let mut b = vec![];
                    let _ = std::io::Read::read_to_end(&mut f.file, &mut b);
                    format!("picked for {}: {} ({:?} bytes, {} read, starts {:02x?})", place, f.name, f.bytes, b.len(), &b[..b.len().min(4)])
                }
                Err(e) => format!("not picked for {}: {}", place, e),
            };
            self.note(t);
        }
        ui.painter().rect_filled(ctx.content_rect(), 0.0, Color32::from_rgb(20, 27, 25));
        let r = egui::Rect::from_min_max(ctx.content_rect().min + egui::vec2(8.0, top / ppp + 4.0), ctx.content_rect().max - egui::vec2(8.0, bottom / ppp + 4.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(r), |ui| {
            ui.spacing_mut().button_padding = egui::vec2(8.0, 9.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let wake = |c: &egui::Context| {
                        let c = c.clone();
                        move || c.request_repaint()
                    };
                    if ui.button("page").clicked() {
                        let r = self.p.open_page("Sales by month", HOSTILE);
                        self.note(format!("page {:?}", r));
                    }
                    if ui.button("wrapped").clicked() {
                        let r = self.p.open_page("Sales by month", &wrapped(CHART));
                        self.note(format!("page {:?}", r));
                    }
                    if ui.button("copy").clicked() {
                        let r = self.p.copy("copied \u{1F600} text");
                        self.note(format!("copy {:?}", r));
                    }
                    if ui.button("paste").clicked() {
                        let t = self.p.paste();
                        self.note(format!("pasted {:?}", t));
                    }
                    if ui.button("share").clicked() {
                        let r = self.p.share("shared text");
                        self.note(format!("share {:?}", r));
                    }
                    if ui.button("url").clicked() {
                        let r = (self.p.open_url("http://10.0.2.2:1/x"), self.p.open_url("intent://x"));
                        self.note(format!("url {:?}", r));
                    }
                    if ui.button("files").clicked() {
                        let _ = self.p.pick("files", wake(&ctx));
                    }
                    if ui.button("photos").clicked() {
                        let _ = self.p.pick_photos("photos", wake(&ctx));
                    }
                    if ui.button("camera").clicked() {
                        let r = self.p.take_photo("camera", wake(&ctx));
                        self.note(format!("camera {:?}", r));
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for t in self.faces.iter().flatten() {
                        ui.image((t.id(), t.resolution_vec2() / ppp));
                    }
                });
                for (name, kind) in [("message", Kind::Message), ("line", Kind::Line), ("search", Kind::Search), ("address", Kind::Address), ("code", Kind::Code), ("secret", Kind::Secret)] {
                    let id = Id::unique(name);
                    let mut t = self.text.remove(name).unwrap_or_default();
                    ui.horizontal(|ui| {
                        let w = ui.available_width() - if kind.lines() { 130.0 } else { 0.0 };
                        let r = self.p.text_field(ui, id, &mut t, kind, |ui, t| {
                            if kind == Kind::Secret { ui.add(TextEdit::singleline(t).password(true).id(id).hint_text(name).desired_width(w)) } else { crate::rich::edit(ui, t, egui::FontId::proportional(17.0), kind.lines(), |e| e.id(id).hint_text(name).desired_width(w).desired_rows(2)) }
                        });
                        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                            eprintln!("LAB enter in {}", name);
                        }
                        if kind.lines() {
                            if ui.button("send").clicked() {
                                self.sent += 1;
                                eprintln!("LAB sent {:?}", t);
                                t.clear();
                                ui.memory_mut(|m| m.request_focus(id));
                            }
                            if ui.button("put").clicked() {
                                t.push_str("[put]");
                                ui.memory_mut(|m| m.request_focus(id));
                            }
                        }
                    });
                    self.text.insert(name, t);
                }
                for t in self.log.iter().rev().take(4) {
                    ui.label(RichText::new(t).size(12.0));
                }
            });
        });
        let focus = ctx.memory(|m| m.focused());
        let at = focus.and_then(|id| egui::text_edit::TextEditState::load(&ctx, id)).and_then(|s| s.cursor.char_range()).map(|r| (r.secondary.index.0, r.primary.index.0));
        let mut all: Vec<String> = self.text.iter().filter(|x| !x.1.is_empty()).map(|(k, v)| format!("{}={:?}", k, v)).collect();
        all.sort();
        let now = format!("{} cursor {:?}", all.join(" "), at);
        if now != self.said {
            eprintln!("LAB now {}", now);
            self.said = now;
        }
    }
}
