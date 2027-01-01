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
/// the model that all the words fit, among those that can answer before the others: the newest of its kind (as commands.rs on the PC)
fn model_like<'a>(l: &'a [Value], q: &str) -> Option<&'a Value> {
    let nums = |m: &Value| s(m, "label").split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect::<Vec<u32>>();
    let hit = |m: &&Value| {
        let n = format!("{} {} {}", s(m, "label"), s(m, "id"), s(m, "provider")).to_lowercase();
        q.split_whitespace().all(|w| n.contains(w))
    };
    l.iter().filter(hit).max_by_key(|m| (m["ready"] != json!(false), nums(m)))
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
            // (they did not come a moment ago)
            let wait = self.cmds_at - self.now();
            if wait > 0.0 {
                ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait));
                return None;
            }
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
            // (of another place, or behind the other sign: not to be chosen here)
            if !self.named.0.starts_with(&format!("{} {}", place, sign)) {
                self.named.1.clear();
            }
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
        if let (Some(sid), true) = (place.strip_prefix("sid:"), text.trim() == "/stop") {
            self.took = Some(sid.into());
        }
        self.act(&format!("command@{}", place), "command", a);
    }
    /// it was refused: the words are in the box again
    pub(super) fn command_back(&mut self, place: &str) {
        let t = std::mem::take(&mut self.cmd_text);
        self.draft_back(place, &t);
    }
    /// "/model opus", "/effort high", "/permissions edits": what the word means is chosen, as in the window (src\ui\slashui.rs).
    /// False: it means nothing here, and the sheet with all of them opens. (Auto+ is tapped twice there)
    fn word_says(&mut self, what: &str, word: &str) -> bool {
        let Some(now) = self.pick().filter(|_| !word.is_empty()) else { return false };
        let q = word.to_lowercase();
        let (new, say) = match what {
            "model" => {
                let team = self.place().is_some_and(|p| p.starts_with("pid:")) || matches!(&self.screen, Screen::Session(sid) if self.tx.as_ref().is_some_and(|t| t.sid == *sid && t.project.is_some()));
                let l: Vec<Value> = self.catalog.as_ref().and_then(|c| c["list"].as_array()).into_iter().flatten().filter(|m| !team || m["draws"] != json!(true)).cloned().collect();
                let Some(m) = model_like(&l, &q) else {
                    self.toast(format!("No model here is called \"{}\".", one_line(word, 40)), false);
                    return false;
                };
                if m["ready"] == json!(false) {
                    self.toast(format!("{}: {}", s(m, "label"), s(m, "note")), false);
                    return false;
                }
                (self.as_pick(m, Some(&now)), format!("{} answers from now on.", s(m, "label")))
            }
            "effort" => {
                let Some(x) = now.levels.iter().find(|x| x.starts_with(&q) || level(x).to_lowercase().starts_with(&q)).cloned() else { return false };
                let say = format!("Effort: {}.", level(&x));
                (Pick { thinking: x, ..now }, say)
            }
            _ => {
                let t = self.tx.as_ref().filter(|_| matches!(self.screen, Screen::Session(_)));
                let Some(f) = compose::free_like(&q).filter(|f| f.0 != "auto+" && !self.free_plain() && !(f.0 == "auto" && t.is_some_and(|t| t.no_auto.is_some()))) else { return false };
                (Pick { free: f.0.into(), ..now }, format!("{}: {}", f.1, f.2))
            }
        };
        self.choose(new, None);
        self.toast(say, true);
        true
    }
    pub(super) fn command_done(&mut self, place: &str, v: &Value) {
        self.cmd_text.clear();
        self.cmds = None;
        if let Some(t) = v["copy"].as_str() {
            self.ctx.copy_text(t.into());
        }
        if let Some(t) = v["send"].as_str() {
            if let Err(back) = self.send_words(place, &Self::send_key(place), t.to_string()) {
                self.draft_back(place, &back);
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
            w @ ("model" | "effort" | "permissions") if self.word_says(w, rest.trim()) => {}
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
            // (`load` looks for them)
            "find" | "search" => {
                (self.query, self.found) = (rest, None);
                self.go(Screen::Search);
            }
            "plan" => {
                // a plan is made in a project, not in the chat: what is written in a chat goes to its model at once
                if let Screen::Session(sid) = &self.screen {
                    let of = self.tx.as_ref().filter(|t| t.sid == *sid).and_then(|t| t.project.clone());
                    self.go_root(of.map_or(Screen::Home, Screen::Project));
                }
                self.set_mode(Mode::Plan);
                self.draft_add(&self.place_now().unwrap_or(place.into()), &rest);
                self.focus = true;
            }
            "research" => {
                self.go_root(Screen::Home);
                self.set_mode(Mode::Web);
                self.draft_add(&self.place_now().unwrap_or(place.into()), &rest);
            }
            "look" => self.go(Screen::Colours),
            "weaves" => self.go(Screen::Pages(String::new())),
            // (the list itself, over the box)
            "help" => {
                if self.drafts.get(place).is_none_or(|d| d.trim().is_empty()) {
                    self.drafts.insert(place.into(), "/".into());
                }
            }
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
    fn a_word_finds_its_model() {
        let l = [json!({"id": "opus-55", "label": "Claude Opus 5.5", "provider": "claude", "ready": true}), json!({"id": "opus-56", "label": "Claude Opus 5.6", "provider": "claude", "ready": true}), json!({"id": "opus-60", "label": "Claude Opus 6", "provider": "claude", "ready": false}), json!({"id": "qwen", "label": "Qwen4 35B", "provider": "local", "ready": true})];
        let of = |q: &str| model_like(&l, q).map(|m| s(m, "id").to_string()).unwrap_or_default();
        assert_eq!([of("opus"), of("opus 5.5"), of("opus-60"), of("qwen"), of("gemini")], ["opus-56", "opus-55", "opus-60", "qwen", ""]);
    }
    #[test]
    fn a_path_is_no_command() {
        for (t, yes) in [("/compact", true), ("/compact keep the plan", true), ("/my:one x", true), ("/etc/hosts", false), ("/ x", false), ("//", false), ("a /b", false), ("/", false)] {
            assert_eq!(is_command(t), yes, "{}", t);
        }
    }
}
