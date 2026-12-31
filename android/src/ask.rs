// The / commands on the phone: what begins with "/" shows what there is, over the box, and goes to the PC, which knows what it means
// (src\commands.rs, src\phoneask.rs). A command that opens something comes back with the name of what this app opens.
use super::*;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Rect, ScrollArea, Sense, Ui};

/// what of the list fits what is typed: names that begin like it, then other names for it, then what it does
fn fitting(l: &[Value], typed: &str) -> Vec<Value> {
    let Some(q) = typed.strip_prefix('/').filter(|q| !q.contains(char::is_whitespace)) else { return vec![] };
    let q = q.to_lowercase();
    let rank = |c: &Value| {
        if s(c, "name").starts_with(&q) {
            return Some(0);
        }
        if c["also"].as_array().is_some_and(|a| a.iter().any(|x| x.as_str().is_some_and(|x| x.starts_with(&q)))) {
            return Some(1);
        }
        (q.len() > 2 && s(c, "what").to_lowercase().contains(&q)).then_some(2)
    };
    let mut v: Vec<(i32, Value)> = l.iter().filter_map(|c| rank(c).map(|r| (r, c.clone()))).collect();
    v.sort_by_key(|x| x.0);
    v.into_iter().map(|x| x.1).collect()
}
/// is it written like a command? ("/etc/hosts" and "/ " are words like others)
pub(super) fn is_command(t: &str) -> bool {
    // ("# ...": something to remember, and no message)
    if t.trim().strip_prefix("# ").is_some_and(|x| !x.trim().is_empty() && !t.trim().contains('\n')) {
        return true;
    }
    let n = t.strip_prefix('/').and_then(|r| r.split_whitespace().next().filter(|w| r.starts_with(*w))).unwrap_or("");
    n.starts_with(|c: char| c.is_alphanumeric()) && n.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':'))
}

/// the word at the end of the box, if it begins with a sign: where it begins, the sign, and what is behind it
fn named(t: &str) -> Option<(usize, char, String)> {
    // (in a command of the terminal a $ is the command's own)
    let own = t.trim_start().starts_with('!');
    for sign in ['@', '$'].into_iter().filter(|s| *s == '@' || !own) {
        let open = format!("{}\"", sign);
        let alone = |a: usize| t[..a].chars().next_back().is_none_or(char::is_whitespace);
        if let Some(a) = t.rfind(&open).filter(|a| alone(*a) && !t[a + open.len()..].contains(['"', '\n'])) {
            return Some((a, sign, t[a + open.len()..].into()));
        }
        let a = t.rfind(char::is_whitespace).map_or(0, |i| i + t[i..].chars().next().map_or(1, char::len_utf8));
        if let Some(w) = t[a..].strip_prefix(sign).filter(|w| !w.starts_with('"')) {
            return Some((a, sign, w.into()));
        }
    }
    None
}

impl PhoneApp {
    fn cmd_args(&self, place: &str) -> Value {
        match place.split_once(':') {
            Some(("sid", id)) => json!({"sid": id}),
            Some(("pid", id)) => json!({"pid": id}),
            _ => json!({}),
        }
    }
    /// the rows over the box while a command is being typed. Gives what the box should say, and whether that goes at once
    pub(super) fn commands_view(&mut self, ui: &mut Ui, place: &str, text: &str) -> Option<(String, bool)> {
        if !text.starts_with('/') || place.starts_with("board:") || !self.can("ask") {
            return None;
        }
        if self.cmds.as_ref().is_none_or(|c| c.0 != place) {
            self.cmds = Some((place.into(), vec![]));
            self.net.call(&format!("commands:{}", place), "commands", self.cmd_args(place));
        }
        let l = fitting(&self.cmds.as_ref()?.1, text);
        if l.is_empty() {
            return None;
        }
        let mut out = None;
        const H: f32 = 54.0;
        let h = H * (l.len() as f32).min(4.5);
        ScrollArea::vertical().id_salt("commands").max_height(h).min_scrolled_height(h).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for c in &l {
                let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::click());
                let p = ui.painter();
                if resp.is_pointer_button_down_on() {
                    p.rect_filled(r, SMALL, BG3());
                }
                let name = galley(p, &format!("/{}", s(c, "name")), strong(16.0), TEXT(), r.width());
                let args = galley(p, &s(c, "args").replace(['<', '>', '[', ']'], ""), sans(14.0), MUTED(), (r.width() - name.size().x - GAP).max(20.0));
                p.galley(pos2(r.left() + GAP, r.top() + 7.0), name.clone(), TEXT());
                p.galley(pos2(r.left() + 2.0 * GAP + name.size().x, r.top() + 9.0), args, MUTED());
                let what = galley(p, s(c, "what"), sans(14.0), MUTED(), r.width() - 2.0 * GAP);
                p.galley(pos2(r.left() + GAP, r.top() + 29.0), what, MUTED());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("/{}: {}", s(c, "name"), s(c, "what"))));
                self.spots.borrow_mut().insert(format!("cmd {}", s(c, "name")), Rect::from_min_max(r.left_top(), r.right_bottom()));
                if resp.clicked() {
                    let whole = s(c, "args").is_empty() && s(c, "from").is_empty();
                    out = Some((format!("/{}{}", s(c, "name"), if whole { "" } else { " " }), whole));
                }
            }
        });
        out
    }
    /// the rows over the box while a file, a chat or a skill is being named (@, $). Gives what the box should say
    pub(super) fn names_view(&mut self, ui: &mut Ui, place: &str, text: &str) -> Option<String> {
        if place.starts_with("board:") || !self.can("short") {
            return None;
        }
        // (a finger writes at the end of the box, nearly always)
        let (at, sign, q) = named(text)?;
        let key = format!("{} {}{}", place, sign, q);
        if self.named.0 != key {
            self.named.0 = key.clone();
            let mut a = self.cmd_args(place);
            a["sign"] = json!(sign.to_string());
            a["q"] = json!(q);
            self.net.call(&format!("names:{}", key), "names", a);
        }
        let l: Vec<Value> = self.named.1.iter().take(20).cloned().collect();
        if l.is_empty() {
            return None;
        }
        let mut out = None;
        const H: f32 = 46.0;
        let h = H * (l.len() as f32).min(4.5);
        ScrollArea::vertical().id_salt("names").max_height(h).min_scrolled_height(h).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for r in &l {
                let (b, resp) = ui.allocate_exact_size(vec2(ui.available_width(), H), Sense::click());
                let p = ui.painter();
                if resp.is_pointer_button_down_on() {
                    p.rect_filled(b, SMALL, BG3());
                }
                let more = galley(p, s(r, "say"), sans(14.0), MUTED(), b.width() * 0.45);
                let name = galley(p, s(r, "t"), strong(16.0), TEXT(), b.width() - more.size().x - 3.0 * GAP);
                p.galley(pos2(b.right() - GAP - more.size().x, b.center().y - more.size().y / 2.0), more, MUTED());
                p.galley(pos2(b.left() + GAP, b.center().y - name.size().y / 2.0), name, TEXT());
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, s(r, "put")));
                if resp.clicked() {
                    out = Some(format!("{}{}{}", &text[..at], s(r, "put"), if r["more"] == json!(true) { "" } else { " " }));
                }
            }
        });
        out
    }
    /// a command goes to the PC; what it is about comes back (command_done)
    pub(super) fn command(&mut self, place: &str, text: &str) {
        let mut a = self.cmd_args(place);
        a["text"] = json!(text);
        self.cmd_text = text.into();
        self.act(&format!("command@{}", place), "command", a);
    }
    /// it was refused: the words are in the box again
    pub(super) fn command_back(&mut self, place: &str) {
        let t = std::mem::take(&mut self.cmd_text);
        let d = self.drafts.entry(place.into()).or_default();
        if d.is_empty() {
            *d = t;
        }
    }
    pub(super) fn command_done(&mut self, place: &str, v: &Value) {
        self.cmd_text.clear();
        self.cmds = None;
        if let Some(t) = v["copy"].as_str() {
            self.ctx.copy_text(t.into());
        }
        if let Some(t) = v["send"].as_str() {
            if let Err(back) = self.send_words(place, &Self::send_key(place), t.to_string()) {
                self.drafts.insert(place.into(), back);
            }
            return;
        }
        if let Some(id) = v["sid"].as_str() {
            return self.go(Screen::Session(id.into()));
        }
        if let Some(p) = v["page"].as_str() {
            return self.go(Screen::Set(p.into(), s(v, "pid").into()));
        }
        let (rest, pid) = (s(v, "rest").to_string(), s(v, "pid").to_string());
        match s(v, "show") {
            "new" => self.go_root(Screen::Home),
            "model" | "effort" => {
                self.net.call("catalog", "catalog", json!({"all": true, "choose": true}));
                self.open_sheet(Sheet::Model(None));
            }
            "permissions" => self.open_sheet(Sheet::Free),
            "context" => {
                if let Some(sid) = place.strip_prefix("sid:") {
                    self.go(Screen::Set(format!("room:{}", sid), String::new()));
                }
            }
            "find" | "search" => {
                (self.query, self.query_at) = (rest, 0.0);
                self.go(Screen::Search);
            }
            "plan" => {
                self.mode = Mode::Plan;
                self.drafts.insert(self.place_now().unwrap_or(place.into()), rest);
            }
            "research" => {
                self.go_root(Screen::Home);
                self.mode = Mode::Web;
                self.drafts.insert(self.place_now().unwrap_or(place.into()), rest);
            }
            "look" => self.go(Screen::Colours),
            "weaves" => self.go(Screen::Pages(String::new())),
            // (the list itself, over the box)
            "help" => _ = self.drafts.insert(place.into(), "/".into()),
            "delete" => {
                if let Some(sid) = place.strip_prefix("sid:") {
                    let ask = format!("Delete \"{}\"? It cannot be brought back.", self.title());
                    self.open_sheet(Sheet::Ask(ask, "chat_delete".into(), json!({"sid": sid}), format!("gone@{}", sid), String::new()));
                }
            }
            "project" => self.go(Screen::Project(pid)),
            "board" => self.go(Screen::Board(pid)),
            "team" => self.go(Screen::Team(pid)),
            "timeline" => self.go(Screen::Timeline(pid)),
            "diff" | "pr" => self.go(Screen::Changes(pid)),
            _ => self.lists(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_command_is_found_by_its_name_its_other_name_and_what_it_does() {
        let l = [json!({"name": "context", "what": "What fills the model's memory"}), json!({"name": "compact", "what": "Sum up older messages"}), json!({"name": "new", "also": ["clear"], "what": "Start a new chat"})];
        let of = |t: &str| fitting(&l, t).iter().map(|c| s(c, "name").to_string()).collect::<Vec<_>>();
        assert_eq!(of("/"), ["context", "compact", "new"]);
        assert_eq!(of("/com"), ["compact"]);
        assert_eq!(of("/cl"), ["new"]);
        assert_eq!(of("/memory"), ["context"]);
        // its name is written: what follows is its own
        assert!(of("/compact the plan").is_empty() && of("hello").is_empty());
    }
    #[test]
    fn a_path_is_no_command() {
        for (t, yes) in [("/compact", true), ("/compact keep the plan", true), ("/my:one x", true), ("/etc/hosts", false), ("/ x", false), ("//", false), ("a /b", false), ("/", false)] {
            assert_eq!(is_command(t), yes, "{}", t);
        }
    }
}
