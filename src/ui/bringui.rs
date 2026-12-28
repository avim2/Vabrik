// "Bring chats over": what other programs on this PC have, by folder, ticked already; one press and it is here (bring.rs).
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::{ago, basename, group, now_ms, str_of};
use eframe::egui::{self, Align, Layout, RichText, Sense};
use serde_json::{Value, json};
use std::collections::HashSet;

/// folders of one program, and chats of one folder, that are shown before "Show all"
const FOLDERS: usize = 12;
const CHATS: usize = 20;

struct Chat {
    no: String,
    title: String,
    at: u64,
    state: String,
}
struct Folder {
    /// its number for the window: the program and the folder
    key: String,
    cwd: String,
    chats: Vec<Chat>,
}
struct Prog {
    name: String,
    why: String,
    folders: Vec<Folder>,
}
#[derive(Default)]
pub struct BringUi {
    pub open: bool,
    /// None: not looked yet, or looking
    found: Option<Vec<Prog>>,
    pub looking: bool,
    /// what comes along, by number
    pub on: HashSet<String>,
    /// folders and programs whose lines are all in sight
    wide: HashSet<String>,
    /// chats older than a month stay in the list instead of going into the archive
    pub keep: bool,
    /// what the last press brought: {done, failed, first, stopped}
    pub done: Option<Value>,
    pub why: Option<String>,
}

/// a chat worked in a copy of a repository that Claude Code makes beside it: it belongs to the repository
fn house(cwd: &str) -> &str {
    let low = cwd.to_ascii_lowercase().replace('/', "\\");
    low.find(r"\.claude\worktrees\").map_or(cwd, |i| &cwd[..i])
}
/// what was found, folder by folder, the one used last first
fn sorted(v: &Value) -> Vec<Prog> {
    let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
    list(&v["apps"])
        .iter()
        .map(|a| {
            let mut folders: Vec<Folder> = vec![];
            for c in list(&a["chats"]) {
                let cwd = house(str_of(&c, "cwd")).to_string();
                let key = format!("{}|{}", str_of(a, "app"), cwd.to_lowercase());
                let chat = Chat { no: str_of(&c, "no").into(), title: str_of(&c, "title").into(), at: c["at"].as_f64().unwrap_or(0.0) as u64, state: str_of(&c, "state").into() };
                match folders.iter_mut().find(|f| f.key == key) {
                    Some(f) => f.chats.push(chat),
                    None => folders.push(Folder { key, cwd, chats: vec![chat] }),
                }
            }
            Prog { name: str_of(a, "name").into(), why: str_of(a, "why").into(), folders }
        })
        .collect()
}
fn chats(n: usize) -> String {
    if n == 1 { "1 chat".into() } else { format!("{} chats", group(n as u64)) }
}
/// "Claude Code and Codex"
fn and(l: &[String]) -> String {
    match l {
        [] => String::new(),
        [a] => a.clone(),
        [a @ .., b] => format!("{} and {}", a.join(", "), b),
    }
}
/// a box with a tick, a dash (some of it), or nothing
fn mark(ui: &egui::Ui, c: egui::Pos2, some: bool, all: bool) {
    let (p, b) = (ui.painter(), egui::Rect::from_center_size(c, egui::vec2(15.0, 15.0)));
    if some {
        p.rect_filled(b, TICK, OK());
        if all {
            p.text(c, egui::Align2::CENTER_CENTER, ic::CHECK, icons(9.5), BG());
        } else {
            p.line_segment([c - egui::vec2(3.5, 0.0), c + egui::vec2(3.5, 0.0)], egui::Stroke::new(1.8, BG()));
        }
    } else {
        p.rect_stroke(b, TICK, egui::Stroke::new(1.4, MUTED()), egui::StrokeKind::Middle);
    }
}

impl App {
    pub(super) fn bring_open(&mut self) {
        // (it stands where the Updates page and its kin stand)
        self.updates_open();
        self.pj.bring = BringUi { open: true, ..Default::default() };
        self.bring_look();
    }
    fn bring_look(&mut self) {
        self.pj.bring.looking = true;
        self.op(Op::Bring { took: false }, |be| be.bring_find());
    }
    pub(super) fn on_bring(&mut self, took: bool, r: Result<Value, String>) {
        let b = &mut self.pj.bring;
        match (took, r) {
            (false, Ok(v)) => {
                let l = sorted(&v);
                // (everything that is new is ticked, but not again what was just left out)
                b.on = if b.done.is_some() { HashSet::new() } else { l.iter().flat_map(|p| &p.folders).flat_map(|f| &f.chats).filter(|c| c.state != "same").map(|c| c.no.clone()).collect() };
                (b.found, b.looking) = (Some(l), false);
            }
            (true, Ok(v)) => {
                (b.done, b.found) = (Some(v), None);
                self.bring_look();
            }
            (_, Err(e)) => (b.why, b.looking) = (Some(e), false),
        }
    }
    pub(super) fn bring_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        intro(ui, "Chats you had in other programs on this PC can go on here, with any model.", "Vabrik looks into the folders where Claude Code, Codex, OpenCode and Pi keep their chats, and into nothing else of theirs. The chats are copied: over there everything stays as it is.\n\nWhat comes along is what was said, and what the models did with their tools, long answers of tools shortened. Of a very long chat the older steps with tools stay behind, but nothing that was said. Pictures and files that were attached do not come along.\n\nWhen you go on with a chat, the model you choose reads what was said before. With Claude, Codex or Gemini it goes to that service, as in every chat. A chat about a folder that stays on this PC goes on only with a model on this PC.");
        ui.add_space(TIGHT);
        if let Some((n, of)) = self.be.bring_now() {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(200));
            ui.horizontal(|ui| {
                dot(ui, "working");
                muted(ui, format!("Bringing them over: {} of {}", group(n as u64), group(of as u64)), 13.5);
            });
            ui.add_space(TIGHT);
            let b = button(ui, true, "Stop");
            probe("bring:stop", &b);
            if b.on_hover_text("What is here by then stays").clicked() {
                self.be.bring_stop();
            }
            return;
        }
        if let Some(w) = self.pj.bring.why.clone() {
            notice(ui, "error", None, &w, &[]);
            ui.add_space(TIGHT);
            let b = button(ui, true, "Look again");
            probe("bring:again", &b);
            if b.clicked() {
                self.pj.bring.why = None;
                self.bring_look();
            }
            return;
        }
        let mut open = None;
        if let Some(d) = self.pj.bring.done.clone() {
            let (n, bad) = (d["done"].as_u64().unwrap_or(0) as usize, d["failed"].as_array().map_or(0, Vec::len));
            let mut t = if n == 0 { "Nothing was brought over.".to_string() } else { format!("{} {} here now, in the list with your other chats.", chats(n), if n == 1 { "is" } else { "are" }) };
            if d["stopped"] == json!(true) {
                t += " You stopped it there.";
            }
            if bad > 0 {
                t += &format!(" {} could not be read: {}.", chats(bad), d["failed"].as_array().into_iter().flatten().filter_map(Value::as_str).take(3).collect::<Vec<_>>().join(", "));
            }
            let r = ui.scope(|ui| notice(ui, if n == 0 { "warn" } else { "info" }, None, &t, &[])).response;
            probe("bring:done", &r);
            if let Some(id) = d["first"].as_str() {
                ui.add_space(TIGHT);
                let b = button(ui, true, "Open the newest");
                probe("bring:first", &b);
                if b.clicked() {
                    open = Some(id.to_string());
                }
            }
            ui.add_space(GAP);
        }
        if let Some(id) = open {
            self.pages_away();
            self.select(&id);
            self.focus_msg = true;
            return;
        }
        let Some(found) = self.pj.bring.found.take() else {
            ui.horizontal(|ui| {
                dot(ui, "working");
                muted(ui, "Looking for chats", 13.5);
            });
            return;
        };
        self.bring_list(ui, &found);
        self.pj.bring.found = Some(found);
    }
    fn bring_list(&mut self, ui: &mut egui::Ui, found: &[Prog]) {
        let all = |p: &Prog| p.folders.iter().map(|f| f.chats.len()).sum::<usize>();
        let total: usize = found.iter().map(all).sum();
        if total == 0 {
            let r = muted(ui, "No chats of Claude Code, Codex, OpenCode or Pi were found on this PC.", 13.5);
            probe("bring:none", &r);
            for p in found.iter().filter(|p| !p.why.is_empty()) {
                muted(ui, format!("{}: {}", p.name, p.why), 12.5);
            }
            return;
        }
        let from: Vec<String> = found.iter().filter(|p| all(p) > 0).map(|p| p.name.clone()).collect();
        let every = || found.iter().flat_map(|p| &p.folders).flat_map(|f| &f.chats);
        let left = every().filter(|c| c.state != "same").count();
        let n = self.pj.bring.on.len();
        muted(ui, format!("{} found in {}.{}", chats(total), and(&from), if left == 0 { " They are all here already." } else if left < total { " Some are here already." } else { "" }), 13.5);
        if left > 0 {
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                let b = primary(ui, n > 0 && !self.pj.bring.looking, &if n == 0 { "Bring them over".to_string() } else { format!("Bring {} over", chats(n)) });
                probe("bring:go", &b);
                if b.clicked() {
                    // (in the order of the list, for whoever looks at what comes)
                    let nos: Vec<String> = every().filter(|c| self.pj.bring.on.contains(&c.no)).map(|c| c.no.clone()).collect();
                    let away = !self.pj.bring.keep;
                    self.pj.bring.done = None;
                    self.op(Op::Bring { took: true }, move |be| be.bring_take(&nos, away));
                }
                let b = button(ui, true, if n == left { "Untick all" } else { "Tick all" });
                probe("bring:all", &b);
                if b.clicked() {
                    self.pj.bring.on = if n == left { HashSet::new() } else { every().filter(|c| c.state != "same").map(|c| c.no.clone()).collect() };
                }
            });
            let old = every().filter(|c| self.pj.bring.on.contains(&c.no) && c.at < now_ms().saturating_sub(crate::bring::OLD_MS)).count();
            if old > 0 {
                ui.add_space(TIGHT);
                let mut away = !self.pj.bring.keep;
                let r = tick(ui, true, &mut away, RichText::new(format!("Put the {} older than a month into the archive", if old == 1 { "one".into() } else { group(old as u64) })).font(sans(13.0)).color(TEXT()));
                probe("bring:old", &r);
                self.pj.bring.keep = !away;
            }
        }
        for p in found {
            ui.add_space(WIDE);
            heading(ui, &p.name);
            if !p.why.is_empty() {
                muted(ui, format!("Not all could be read: {}", p.why), 12.5);
            }
            ui.add_space(TIGHT);
            let wide = self.pj.bring.wide.contains(&p.name);
            let show = if wide || p.folders.len() <= FOLDERS + 1 { p.folders.len() } else { FOLDERS };
            for f in &p.folders[..show] {
                self.bring_folder(ui, f);
            }
            if show < p.folders.len() {
                let b = button(ui, true, &format!("Show all {} folders", p.folders.len()));
                probe(&format!("bring:more:{}", p.name), &b);
                if b.clicked() {
                    self.pj.bring.wide.insert(p.name.clone());
                }
            }
        }
        ui.add_space(WIDE);
    }
    /// a folder: a tick for all of it, and its chats when it is opened
    fn bring_folder(&mut self, ui: &mut egui::Ui, f: &Folder) {
        let free: Vec<&Chat> = f.chats.iter().filter(|c| c.state != "same").collect();
        let on = free.iter().filter(|c| self.pj.bring.on.contains(&c.no)).count();
        let (open, whole) = (self.pj.bring.wide.contains(&f.key), format!("{}|all", f.key));
        let name = Some(basename(&f.cwd)).filter(|b| !b.is_empty()).unwrap_or_else(|| if f.cwd.is_empty() { "No folder".into() } else { f.cwd.clone() });
        let mut edge = 0.0;
        let (mut shut, mut flip): (bool, Vec<&Chat>) = (false, vec![]);
        let r = card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (m, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
                if !free.is_empty() {
                    mark(ui, m.center(), on > 0, on == free.len());
                } else {
                    ui.painter().text(m.center(), egui::Align2::CENTER_CENTER, ic::CHECK, icons(12.0), MUTED());
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let b = icon_button(ui, true, if open { ic::DOWN } else { ic::RIGHT }, false, if open { "Hide its chats" } else { "Show its chats" });
                    probe(&format!("bring:show:{}", f.key), &b);
                    (shut, edge) = (b.clicked(), b.rect.left());
                    muted(ui, chats(f.chats.len()), 12.5);
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&name).font(display(15.0)).color(TEXT())).selectable(false).truncate());
                    });
                });
            });
            let line = format!("{}{}", if f.cwd.is_empty() { String::new() } else { format!("{}, ", f.cwd) }, if free.is_empty() { "here already".to_string() } else { format!("last used {}", ago(f.chats.iter().map(|c| c.at).max().unwrap_or(0))) });
            ui.add(egui::Label::new(RichText::new(line).font(sans(12.5)).color(MUTED())).selectable(false).truncate());
            if open {
                ui.add_space(TIGHT);
                let all = self.pj.bring.wide.contains(&whole);
                let show = if all || f.chats.len() <= CHATS + 1 { f.chats.len() } else { CHATS };
                for c in &f.chats[..show] {
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 28.0), if c.state == "same" { Sense::hover() } else { Sense::click() });
                    probe(&format!("bring:chat:{}", c.no), &resp);
                    let ticked = self.pj.bring.on.contains(&c.no);
                    resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, c.state != "same", ticked, &c.title));
                    if resp.clicked() {
                        flip.push(c);
                    }
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let y = rect.center().y;
                    let m = egui::pos2(rect.left() + 9.0, y);
                    if c.state == "same" {
                        ui.painter().text(m, egui::Align2::CENTER_CENTER, ic::CHECK, icons(11.0), MUTED());
                    } else {
                        mark(ui, m, ticked, true);
                    }
                    let right = match c.state.as_str() {
                        "same" => "here already".to_string(),
                        "more" => format!("went on {}", ago(c.at)),
                        _ => ago(c.at),
                    };
                    let r = ui.painter().text(egui::pos2(rect.right(), y), egui::Align2::RIGHT_CENTER, right, sans(12.0), MUTED());
                    let x = rect.left() + 26.0;
                    let words = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(r.left() - GAP, rect.bottom()));
                    let mut inner = ui.new_child(egui::UiBuilder::new().max_rect(words).layout(Layout::left_to_right(Align::Center)));
                    inner.add(egui::Label::new(RichText::new(&c.title).font(sans(13.5)).color(if c.state == "same" { MUTED() } else { TEXT() })).selectable(false).truncate());
                    if c.state != "same" {
                        resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    }
                }
                if show < f.chats.len() {
                    let b = button(ui, true, &format!("Show all {}", chats(f.chats.len())));
                    probe(&format!("bring:rest:{}", f.key), &b);
                    if b.clicked() {
                        self.pj.bring.wide.insert(whole.clone());
                    }
                }
            }
        });
        // (the head of the card is the tick; the small button at its right keeps its own place)
        let head = egui::Rect::from_min_max(r.response.rect.min, egui::pos2(edge - TIGHT, r.response.rect.top() + 58.0_f32.min(r.response.rect.height())));
        let resp = ui.interact(head, ui.id().with(("bring-folder", &f.key)), if free.is_empty() { Sense::hover() } else { Sense::click() });
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, !free.is_empty(), on > 0, &name));
        probe(&format!("bring:folder:{}", f.key), &resp);
        ui.add_space(TIGHT);
        let set = &mut self.pj.bring.on;
        for c in flip {
            if !set.remove(&c.no) {
                set.insert(c.no.clone());
            }
        }
        if resp.clicked() {
            let full = on == free.len();
            for c in &free {
                if full { set.remove(&c.no) } else { set.insert(c.no.clone()) };
            }
        }
        if !free.is_empty() {
            resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        }
        if shut && !self.pj.bring.wide.remove(&f.key) {
            self.pj.bring.wide.insert(f.key.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chats_stand_by_folder_and_a_worktree_with_its_repository() {
        let c = |no: &str, cwd: &str, at: u64| json!({"no": no, "cwd": cwd, "title": no, "at": at, "state": "new"});
        let l = sorted(&json!({"apps": [{"app": "claude", "name": "Claude Code", "chats": [c("a", r"D:\Shop\.claude\worktrees\blue-sky", 9), c("b", r"D:\game", 8), c("c", r"d:\shop", 7)]}, {"app": "pi", "name": "Pi", "why": "x", "chats": null}]}));
        assert_eq!(l.iter().map(|p| p.folders.iter().map(|f| (f.cwd.as_str(), f.chats.len())).collect::<Vec<_>>()).collect::<Vec<_>>(), [vec![(r"D:\Shop", 2), (r"D:\game", 1)], vec![]]);
        assert_eq!((house(r"D:\a\.claude\x"), l[1].why.as_str()), (r"D:\a\.claude\x", "x"));
        assert_eq!((and(&["A".into()]), and(&["A".into(), "B".into(), "C".into()]), chats(1), chats(1200)), ("A".into(), "A, B and C".into(), "1 chat".into(), "1,200 chats".into()));
    }
}
