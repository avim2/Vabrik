// Pairing, what waits for the owner, the board, the timeline, and the PC itself. The frame around them is in home.rs.
use super::home::list;
use super::*;
use crate::platform::Kind;
use crate::rich;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Button, Color32, Frame, Margin, Rect, RichText, Sense, Stroke, Ui};

/// this much of a command stands on a card at once; the rest is told, and one tap away
const LONG: usize = 600;

fn file_name(p: &str) -> &str {
    p.rsplit(['\\', '/']).next().unwrap_or(p)
}
/// the question a card asks
pub(super) fn card_title(c: &Value) -> String {
    let path = ["path", "file_path"].iter().find_map(|k| c["input"][*k].as_str()).map(file_name).unwrap_or("");
    match (s(c, "tool").to_lowercase().as_str(), path) {
        ("edit" | "multiedit", p) if !p.is_empty() => format!("Change {}?", p),
        ("write", p) if !p.is_empty() => format!("Write {}?", p),
        ("read", p) if !p.is_empty() => format!("Read {}?", p),
        ("bash" | "powershell" | "shell", _) => "Run this command?".into(),
        ("research", _) => "Ask the web this question?".into(),
        ("schedule", _) => "Plan this for later?".into(),
        ("skill", _) => "Save this as a skill?".into(),
        ("swarm", _) => "Start a big round?".into(),
        // (another maker comes in with it: that is the question)
        ("team_plan", _) if !s(&c["input"], "letIn").is_empty() => s(&c["input"], "what").into(),
        ("team_plan", _) => "Work with this team?".into(),
        ("apps", _) => format!("Let it do this in {}?", c["input"]["app"].as_str().unwrap_or("a connected service")),
        ("screen", _) => match (s(&c["input"], "kind"), c["input"]["app"].as_str().unwrap_or("a program")) {
            ("steps", _) => "Let it do these steps?".into(),
            ("program", a) => format!("Let it work in {}?", a),
            (_, a) => format!("Let it do this in {}?", a),
        },
        (t, _) => format!("Allow {}?", t),
    }
}
/// the lines an edit takes out and puts in
fn edit_lines(input: &Value) -> Vec<(char, String)> {
    let one = |e: &Value, ks: [&str; 2]| ks.iter().find_map(|k| e[*k].as_str()).unwrap_or("").to_string();
    let edits = input["edits"].as_array().cloned().unwrap_or_else(|| vec![input.clone()]);
    let mut v = vec![];
    for e in &edits {
        v.extend(one(e, ["oldText", "old_string"]).lines().map(|l| ('-', l.to_string())));
        v.extend(one(e, ["newText", "new_string"]).lines().map(|l| ('+', l.to_string())));
    }
    v
}

/// what kind of moment a dot on the timeline is; None = nothing that stands out
fn mark_col(k: &str) -> Option<Color32> {
    if k.contains("denied") || k.contains("failed") || k.contains("reject") {
        Some(BAD())
    } else if k.contains("approval (you)") {
        Some(WAIT())
    } else if k.contains("passed") || k.contains("merged") || k.contains("sign") || k.contains("approve") {
        Some(OK())
    } else {
        None
    }
}
/// what the fingers on the timeline are doing. It lasts until the last of them is gone: then none of it was a press on a line
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) enum Hold {
    #[default]
    None,
    Two,
    Side,
}
/// a dot of a lane: where, the colour of one that stands out (None: a small step), and the number of its event (0: a PC from before 0.3.4)
type Dot = (f32, Option<Color32>, u64);
/// the dots of a lane as they are drawn, from left to right. Dots that would lie on each other become one, and that is the strongest
fn dots(mut at: Vec<Dot>) -> Vec<Dot> {
    /// the middles of two large ones are at least so far apart; a small one from a large one; two small ones
    const LARGE: f32 = 12.0;
    const BESIDE: f32 = 7.5;
    const SMALL_ONES: f32 = 5.0;
    let rank = |c: Color32| if c == BAD() { 3 } else if c == WAIT() { 2 } else { 1 };
    at.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut large: Vec<(f32, Color32, u64)> = vec![];
    for (x, c, n) in at.iter().filter_map(|(x, c, n)| Some((*x, (*c)?, *n))) {
        match large.last_mut() {
            Some(l) if x - l.0 < LARGE => if rank(c) > rank(l.1) { (l.1, l.2) = (c, n) },
            _ => large.push((x, c, n)),
        }
    }
    let mut v: Vec<Dot> = vec![];
    let mut last = f32::MIN;
    for (x, n) in at.iter().filter(|d| d.1.is_none()).map(|d| (d.0, d.2)) {
        if x - last >= SMALL_ONES && large.iter().all(|l| (l.0 - x).abs() >= BESIDE) {
            v.push((x, None, n));
            last = x;
        }
    }
    v.extend(large.into_iter().map(|(x, c, n)| (x, Some(c), n)));
    v
}
/// the dot under a finger at `x`: the nearest within its reach, and one that stands out before a small step beside it
fn dot_at(l: &[Dot], x: f32) -> Option<u64> {
    const REACH: f32 = 15.0;
    let far = |d: &Dot| (d.0 - x).abs() + if d.1.is_none() { 4.0 } else { 0.0 };
    l.iter().filter(|d| d.2 > 0 && (d.0 - x).abs() <= REACH).min_by(|a, b| far(a).total_cmp(&far(b))).map(|d| d.2)
}
/// "31 tool calls", "2 tests passed"
fn count_of(n: u64, k: &str) -> String {
    let k = match k {
        "tool call" if n != 1 => "tool calls",
        "sign-off" if n != 1 => "sign-offs",
        "approval (you)" if n != 1 => "approvals (you)",
        "approval (rule)" if n != 1 => "approvals (rule)",
        k => k,
    };
    format!("{} {}", n, k)
}

#[cfg(test)]
mod tests {
    use super::*;
    /// dots that lie on each other are one, the strongest; small steps keep clear of it and of each other
    #[test]
    fn dots_keep_clear_of_each_other() {
        let _turn = crate::theme::turn();
        let one = |l: Vec<(f32, Option<Color32>)>| l.into_iter().enumerate().map(|(i, (x, c))| (x, c, i as u64 + 1)).collect::<Vec<Dot>>();
        let l = one(vec![(100.0, Some(OK())), (104.0, Some(BAD())), (109.0, Some(WAIT())), (130.0, Some(OK())), (103.0, None), (120.0, None), (122.0, None), (125.5, None), (10.0, None), (12.0, None), (15.0, None)]);
        let d = dots(l);
        // (a finger finds the one it is nearest to, and the one that stands out before a small step beside it; far from all of them none)
        assert_eq!([98.0, 109.0, 121.0, 60.0, 11.0].map(|x| dot_at(&d, x)), [Some(2), Some(2), Some(6), None, Some(9)]);
        assert_eq!(dot_at(&[(5.0, None, 0)], 5.0), None, "a PC from before says no number");
        let v: Vec<(f32, Option<Color32>)> = d.iter().map(|d| (d.0, d.1)).collect();
        assert_eq!(v, [(10.0, None), (15.0, None), (120.0, None), (100.0, Some(BAD())), (130.0, Some(OK()))]);
    }
}

impl PhoneApp {
    // ---------------------------------------------------------------- pairing
    pub(super) fn pair_page(&mut self, ui: &mut Ui) {
        if let Some(p) = self.compare.clone() {
            ui.add_space(GAP);
            card_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(format!("Paired with {}", p.name)).font(display(21.0)).color(TEXT()));
                muted(ui, "One look to be safe: is this the key the PC shows in Settings, Phone and PCs, under \"This PC\"?", 15.0);
                ui.add_space(TIGHT);
                heading(ui, "The PC's key");
                code_text(ui, &p.fp(), TEXT());
                heading(ui, &format!("This {}'s key (under Devices that control this desk, on the PC)", self.plat.this()));
                code_text(ui, &odlink::fingerprint(&self.keys.public), MUTED());
                ui.add_space(GAP);
                buttons(ui, |ui| {
                    if primary(ui, true, "They match").clicked() {
                        self.compare = None;
                        self.go_root(Screen::Home);
                    }
                    if fit(ui, true, danger_b("They differ: forget it")).clicked() {
                        self.compare = None;
                        // (another PC may have been opened since, by the tap on a notice of it)
                        if self.pc.as_ref().is_none_or(|x| x.public != p.public) {
                            self.open_pc(Some(p.clone()));
                        }
                        self.forget();
                    }
                });
                muted(ui, format!("If they differ, also remove this {} on the PC.", self.plat.this()), 13.0);
            });
            return;
        }
        ui.add_space(TIGHT);
        if let Some(i) = segments(ui, self.pair_relay as usize, &["On my network", "Through my relay"]) {
            self.pair_relay = i == 1;
            self.pair_err = None;
        }
        ui.add_space(HAIR);
        muted(
            ui,
            if self.pair_relay {
                "On the PC, open Settings, Phone and PCs, and show a code for \"A phone or controlling PC\". Type your relay's address and that code here."
            } else {
                "On the PC, open Settings, Phone and PCs, press Listen, and show a code for \"A phone or controlling PC\". Type the address and the code you see there."
            },
            15.0,
        );
        ui.add_space(GAP);
        heading(ui, if self.pair_relay { "Relay address" } else { "PC address" });
        let (id, hint) = (egui::Id::unique("pair address"), if self.pair_relay { "relay.example.com:443" } else { "192.168.1.20:47610" });
        self.plat.text_field(ui, id, &mut self.pair_addr, Kind::Address, |ui, t| ui.add(field(hint, t, mono(16.0)).id(id)));
        ui.add_space(TIGHT);
        heading(ui, "Pairing code");
        let id = egui::Id::unique("pair code");
        self.plat.text_field(ui, id, &mut self.pair_code, Kind::Code, |ui, t| ui.add(field("ABCD-EF23", t, mono(24.0)).id(id)));
        self.pair_code.make_ascii_uppercase();
        at_most(&mut self.pair_code, 9);
        ui.add_space(TIGHT);
        heading(ui, &format!("What the PC calls this {}", self.plat.this()));
        let id = egui::Id::unique("pair name");
        self.plat.text_field(ui, id, &mut self.name_edit, Kind::Line, |ui, t| ui.add(field("My phone", t, sans(16.0)).id(id)));
        at_most(&mut self.name_edit, 40);
        ui.add_space(STEP);
        let ok = !self.pair_addr.trim().is_empty() && self.pair_code.trim().len() >= 8 && !self.pair_busy;
        if primary(ui, ok, if self.pair_busy { "Pairing" } else { "Pair" }).clicked() {
            self.pair();
        }
        if let Some(e) = &self.pair_err {
            ui.add(egui::Label::new(RichText::new(e).color(BAD())).wrap());
        }
        ui.add_space(STEP);
        muted(ui, format!("The code works once, for 5 minutes. What this {} and the PC say to each other is encrypted from end to end.", self.plat.this()), 13.5);
        muted(ui, format!("This {}'s key: {}", self.plat.this(), odlink::fingerprint(&self.keys.public)), 12.5);
    }

    /// who is at work, as the PC draws it: the architect, and a line to every sub-agent that is busy or waits
    /// ... and which of them was pressed: 0 is the architect
    pub(super) fn crew(&self, ui: &mut Ui, architect: &str, subs: &[Value]) -> Option<usize> {
        let h = 56.0 + 64.0 * subs.len() as f32;
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let p = ui.painter().with_clip_rect(r);
        let mut out = None;
        let mut node = |i: usize, b: Rect, name: &str, under: &str, col: Option<Color32>| {
            let resp = ui.interact(b, egui::Id::NULL.with(("crew", i)), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", name, under)));
            self.spots.borrow_mut().insert(format!("crew{}", i), b);
            if resp.clicked() {
                out = Some(i);
            }
            let fill = col.map(|c| over(BG2(), c, 0.10)).unwrap_or(BG2());
            p.rect_filled(b, BOX, if resp.is_pointer_button_down_on() { over(fill, TEXT(), 0.07) } else { fill });
            // (a press opens its chat)
            icon(&p, Ic::Next, pos2(b.right() - 18.0, b.center().y), 16.0, MUTED());
            let g = galley(&p, name, strong(15.5), TEXT(), b.width() - 72.0);
            p.galley(pos2(b.left() + EDGE, b.center().y - g.size().y), g, TEXT());
            let g = galley(&p, under, sans(13.0), MUTED(), b.width() - 72.0);
            p.galley(pos2(b.left() + EDGE, b.center().y + 1.0), g, MUTED());
        };
        let a = Rect::from_min_size(r.min, vec2(r.width(), 56.0));
        let trunk = a.left() + EDGE;
        // waiting last, so the amber line lies on top
        for pass in [false, true] {
            for (i, sub) in subs.iter().enumerate() {
                let wait = s(sub, "status") == "waiting";
                if wait != pass {
                    continue;
                }
                let y = a.bottom() + GAP + 64.0 * i as f32 + 28.0;
                let c = if wait { WAIT() } else { LINE() };
                p.line(vec![pos2(trunk, a.bottom()), pos2(trunk, y), pos2(a.left() + 40.0, y)], Stroke::new(1.6, c));
            }
        }
        node(0, a, "Architect", architect, None);
        for (i, sub) in subs.iter().enumerate() {
            let b = Rect::from_min_max(pos2(a.left() + 40.0, a.bottom() + GAP + 64.0 * i as f32), pos2(r.right(), a.bottom() + 64.0 + 64.0 * i as f32));
            let wait = s(sub, "status") == "waiting";
            node(i + 1, b, &capital(s(sub, "role")), &if wait { "waits for you".to_string() } else { short_model(s(sub, "model")).to_string() }, wait.then_some(WAIT()));
            if wait {
                icon(&p, Ic::Flag, pos2(b.right() - 40.0, b.center().y), 17.0, WAIT());
            }
        }
        out
    }

    // ---------------------------------------------------------------- what waits for the owner
    pub(super) fn needs_page(&mut self, ui: &mut Ui) {
        if self.needs.is_none() {
            return self.loading(ui, "needs");
        }
        let (cards, escs) = self.waiting_list();
        if !self.for_owner() {
            ui.add_space(ui.clip_rect().height() * 0.24);
            ui.vertical_centered(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 36.0, BG2());
                icon(ui.painter(), Ic::Check, r.center(), 34.0, OK());
                ui.add_space(TIGHT);
                ui.label(RichText::new("Nothing needs you").font(display(21.0)).color(TEXT()));
                muted(ui, "Questions and approvals show here, and as a notification.", 14.5);
            });
        }
        for c in &cards {
            self.card_view(ui, c);
            ui.add_space(TIGHT);
        }
        for e in &escs {
            self.escalation_view(ui, e);
            ui.add_space(TIGHT);
        }
        self.tries_list(ui);
        self.hidden_line(ui);
    }
    /// what waits in projects that are only shown on the PC: that there is something
    pub(super) fn hidden_line(&self, ui: &mut Ui) {
        if let Some(h) = self.needs.as_ref().and_then(|n| n["hidden"].as_u64()).filter(|h| *h > 0) {
            let more = if self.needs_count() > 0 || !self.tries().is_empty() { "more" } else if h == 1 { "waits" } else { "wait" };
            muted(ui, format!("{} {} in projects hidden here: answer on the PC (or turn on \"Show on my other devices\" there).", h, more), 13.5);
        }
    }
    pub(super) fn card_view(&mut self, ui: &mut Ui, c: &Value) {
        let req = s(c, "reqId").to_string();
        let sid = s(c, "sid").to_string();
        if s(c, "tool") == "ask_owner" {
            return self.question_view(ui, c, &sid, &req);
        }
        card_wait(WAIT()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = GAP;
            let plain = c["plain"].is_object();
            // (a question that says what happens, with its own buttons: the PC's alone.rs)
            let asks = c["plain"]["ask"].is_string();
            ui.add(egui::Label::new(RichText::new(if asks { s(&c["plain"], "ask").to_string() } else if plain { "May it do this?".to_string() } else { card_title(c) }).font(display(19.0)).color(WAIT())).wrap());
            muted(ui, format!("{}{}{}", c["projectName"].as_str().unwrap_or("A chat"), c["role"].as_str().map(|r| format!(", {}", r)).unwrap_or_default(), c["node"].as_str().map(|n| format!(", runs on {}", n)).unwrap_or_default()), 14.0);
            if c["secrets"] == json!(true) {
                chip(ui, "secrets check", Some(BAD()));
            }
            // (for somebody who does not write code: in everyday words, the command behind a press. What Vabrik could not read whole, and
            // what deletes or sends, is shown right away: plain.rs)
            if plain {
                ui.add(egui::Label::new(RichText::new(s(&c["plain"], if asks { "more" } else { "what" })).font(strong(16.5)).color(TEXT())).wrap());
                if !s(&c["plain"], "said").is_empty() {
                    muted(ui, format!("The model says: {}.", s(&c["plain"], "said")), 14.0);
                }
                if !asks {
                    muted(ui, format!("Why it asks: {}.", c["why"].as_str().map_or("this chat asks before every change", |w| w.trim_end_matches('.'))), 14.0);
                }
            }
            let folded = c["plain"]["hide"] == json!(true) && !self.opened.contains(&req);
            if folded && fit(ui, true, Button::new(RichText::new("Show the details").font(strong(14.0)))).clicked() {
                self.opened.insert(req.clone());
            }
            let what = if s(c, "what").is_empty() { js(&c["input"]) } else { s(c, "what").to_string() };
            let mut lines = edit_lines(&c["input"]);
            let content = c["input"]["content"].as_str().unwrap_or("");
            lines.extend(content.lines().map(|l| ('+', l.to_string())));
            if !folded {
            code_frame().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = HAIR;
                // (a command has its colours, in the light of the card. It stands as it is, line by line; what is not shown is said)
                let (n, all) = (what.trim().chars().count(), self.whole.contains(&req));
                let what: String = what.trim().chars().take(if all { usize::MAX } else { LONG }).collect();
                if matches!(s(c, "tool"), "bash" | "powershell") {
                    ui.add(egui::Label::new(crate::rich::coloured(s(c, "tool"), &what, 13.0)).wrap());
                } else {
                    ui.add(egui::Label::new(RichText::new(what).font(mono(13.0)).color(TEXT())).wrap());
                }
                if n > LONG && !all {
                    ui.add_space(HAIR);
                    ui.add(egui::Label::new(RichText::new(format!("{} more letters", n - LONG)).font(sans(14.0)).color(WARN())).wrap());
                    if fit(ui, true, Button::new(RichText::new("Show all of it").font(strong(14.0)))).clicked() {
                        self.whole.insert(req.clone());
                    }
                }
                if !lines.is_empty() {
                    ui.add_space(GAP);
                }
                for (k, l) in lines.iter().take(12) {
                    let col = if *k == '-' { BAD() } else { OK() };
                    Frame::new().fill(over(CODE_BG(), col, 0.14)).corner_radius(TIGHT).inner_margin(Margin::symmetric(8, 0)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(format!("{} {}", k, l)).font(mono(12.5)).color(over(col, TEXT(), 0.55))).wrap());
                    });
                }
                if lines.len() > 12 {
                    muted(ui, format!("and {} more lines: see them on the PC", lines.len() - 12), 13.0);
                }
            });
            }
            if c["own"].is_object() {
                Frame::new().fill(over(CODE_BG(), BAD(), 0.16)).corner_radius(TIGHT).inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = HAIR;
                    ui.add(egui::Label::new(RichText::new(s(&c["own"], "title")).font(strong(15.0)).color(BAD())).wrap());
                    ui.add(egui::Label::new(RichText::new(s(&c["own"], "text")).font(sans(15.0)).color(TEXT())).wrap());
                });
            }
            for w in list(&c["warn"]) {
                ui.add(egui::Label::new(RichText::new(js(&w)).font(sans(14.0)).color(WARN())).wrap());
            }
            let busy = self.busy.contains(&req);
            buttons(ui, |ui| {
                let (own, team) = (s(&c["own"], "yes"), s(c, "tool") == "team_plan");
                if (if own.is_empty() { primary(ui, !busy, if asks { s(&c["plain"], "yes") } else if plain { "Yes, this once" } else if team && !s(&c["input"], "letIn").is_empty() { "Let it in" } else if team { "Start" } else { "Allow once" }) } else { fit(ui, !busy, danger_b(own)) }).clicked() {
                    self.answer(&sid, &req, "once");
                }
                let t = if plain {
                    "Yes, always"
                } else if !self.wide {
                    "Always allow"
                } else if c["always"]["folder"].is_string() {
                    "Always allow in this folder"
                } else {
                    "Always allow in this project"
                };
                if c["always"].is_object() && !asks && fit(ui, !busy, Button::new(RichText::new(t).font(strong(15.0)))).clicked() {
                    self.answer(&sid, &req, "always");
                }
                if fit(ui, !busy, if plain { Button::new(RichText::new(if asks { s(&c["plain"], "no") } else { "No" }).font(strong(15.0))) } else if team { Button::new(RichText::new(if s(&c["input"], "letIn").is_empty() { "Not like this" } else { "No" }).font(strong(15.0))) } else if own.is_empty() { danger_b("Deny") } else { Button::new(RichText::new("Deny").font(strong(15.0))) }).clicked() {
                    self.answer(&sid, &req, "deny");
                }
            });
            if let Some(w) = c["why"].as_str().filter(|_| !c["own"].is_object()) {
                muted(ui, format!("Auto asks here: {}.", w.trim_end_matches('.')), 13.0);
            }
            if c["always"].is_object() && !asks {
                muted(ui, format!("\"Always\" {}: {}", if c["always"]["folder"].is_string() { "means, in this folder" } else { "adds the rule" }, s(&c["always"], "label")), 13.0);
            } else if let (Some(nv), None) = (c["never"].as_str(), c["why"].as_str().or(c["own"]["title"].as_str())) {
                muted(ui, format!("Never automatic: {}", nv), 13.0);
            }
        });
    }
    /// a question of the model, with answers to tap and room for own words
    fn question_view(&mut self, ui: &mut Ui, c: &Value, sid: &str, req: &str) {
        let i = &c["input"];
        let (l, several) = (list(&i["choices"]), i["several"] == json!(true));
        let mut say: Option<(Vec<u64>, String)> = None;
        card_wait(WAIT()).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = GAP;
            if !s(c, "projectName").is_empty() {
                muted(ui, s(c, "projectName"), 14.0);
            }
            ui.add(egui::Label::new(RichText::new(s(i, "question")).font(display(19.0)).color(TEXT())).wrap());
            let busy = self.busy.contains(req);
            let bare = l.iter().all(|x| s(x, "note").is_empty());
            let mut one = |ui: &mut Ui, n: usize, x: &Value| {
                let n = n as u64;
                let on = self.ticked.get(req).is_some_and(|t| t.contains(&n));
                let t = s(x, "label");
                // (the first is the model's own pick; with several, what is ticked is lit)
                let lit = if several { on } else { n == 0 };
                let hit = if lit { primary(ui, !busy, t) } else { fit(ui, !busy, Button::new(RichText::new(t).font(strong(15.0)))) }.clicked();
                if hit && several {
                    let t = self.ticked.entry(req.to_string()).or_default();
                    if !t.remove(&n) {
                        t.insert(n);
                    }
                } else if hit {
                    say = Some((vec![n], String::new()));
                }
            };
            if bare {
                buttons(ui, |ui| l.iter().enumerate().for_each(|(n, x)| one(ui, n, x)));
            } else {
                for (n, x) in l.iter().enumerate() {
                    one(ui, n, x);
                    if !s(x, "note").is_empty() {
                        muted(ui, s(x, "note"), 14.0);
                    }
                }
            }
            let t = self.esc_text.entry(req.to_string()).or_default();
            let id = egui::Id::unique(("answer", req));
            self.plat.text_field(ui, id, t, Kind::Message, |ui, t| {
                rich::edit(ui, t, sans(16.0), true, |e| e.id(id).hint_text(if several { "Add something" } else { "Something else" }).desired_rows(1).desired_width(f32::INFINITY).margin(Margin::symmetric(16, 12)))
            });
            let words = t.trim().to_string();
            let mut picks: Vec<u64> = self.ticked.get(req).into_iter().flatten().copied().collect();
            picks.sort();
            buttons(ui, |ui| {
                let ok = !busy && !(words.is_empty() && picks.is_empty());
                if ok && primary(ui, true, "Send").clicked() {
                    say = Some((picks.clone(), words.clone()));
                }
                if fit(ui, !busy, Button::new(RichText::new("You decide").font(strong(15.0)))).clicked() {
                    say = Some((vec![], String::new()));
                }
            });
        });
        if let Some((picks, words)) = say {
            self.busy.insert(req.to_string());
            self.answered.insert(req.to_string());
            self.net.call(&format!("act:{}", req), "answer", json!({"sid": sid, "reqId": req, "choice": "said", "a": {"picks": picks, "words": words}}));
        }
    }
    fn answer(&mut self, sid: &str, req: &str, choice: &str) {
        self.busy.insert(req.to_string());
        self.answered.insert(req.to_string());
        self.net.call(&format!("act:{}", req), "answer", json!({"sid": sid, "reqId": req, "choice": choice}));
    }
    pub(super) fn escalation_view(&mut self, ui: &mut Ui, e: &Value) {
        let eid = s(e, "id").to_string();
        let pid = s(e, "pid").to_string();
        let mine = e["ownerMay"] == json!(true);
        card_wait(if mine { WAIT() } else { ACCENT2() }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = GAP;
            ui.horizontal_wrapped(|ui| {
                chip(ui, s(e, "kind"), Some(if matches!(s(e, "kind"), "refusal" | "disagreement" | "third-failure" | "stopped") { BAD() } else { WARN() }));
                muted(ui, format!("{}{}", s(e, "projectName"), e["step"].as_u64().map(|x| format!(", step {}", x)).unwrap_or_default()), 14.0);
            });
            ui.add(egui::Label::new(RichText::new(one_line(s(e, "text"), 600)).font(sans(16.0)).color(TEXT())).wrap());
            // (a team's work that ended before it was done: the answer is a message to the architect, and going on is one press)
            let halt = s(e, "kind") == "stopped";
            if mine {
                let t = self.esc_text.entry(eid.clone()).or_default();
                let id = egui::Id::unique(("answer", &eid));
                self.plat.text_field(ui, id, t, Kind::Message, |ui, t| {
                    rich::edit(ui, t, sans(16.0), true, |e| e.id(id).hint_text(if halt { "What should happen now?" } else { "Your answer, in place of the architect's" }).desired_rows(2).desired_width(f32::INFINITY).margin(Margin::symmetric(16, 12)))
                });
                let (some, free) = (!t.trim().is_empty(), !self.busy.contains(&eid));
                let sid = s(e, "sid").to_string();
                let (send, on, open) = buttons(ui, |ui| {
                    let send = primary(ui, some && free, "Send answer").clicked();
                    let on = halt && !some && button(ui, free, "Carry on").clicked();
                    (send, on, halt && !sid.is_empty() && button(ui, true, "Open the chat").clicked())
                });
                if open {
                    self.sheet = None;
                    self.go(Screen::Session(sid));
                }
                if send || on {
                    // kept until the PC has it (on_reply): a failed send does not lose it
                    let text = if on { "Carry on.".to_string() } else { self.esc_text.get(&eid).cloned().unwrap_or_default() };
                    self.busy.insert(eid.clone());
                    self.net.call(&format!("act:{}", eid), "escalation_answer", json!({"pid": pid, "eid": eid, "text": text.trim()}));
                }
            } else {
                muted(ui, "\"done\" is signed off by the architect only: tell it in the architect's session.", 13.5);
            }
        });
    }

    // ---------------------------------------------------------------- board and timeline
    pub(super) fn board_page(&mut self, ui: &mut Ui, pid: &str) {
        let Some(b) = self.boards.get(pid).cloned() else {
            self.loading(ui, &format!("board:{}", pid));
            return;
        };
        let tasks = list(&b["tasks"]);
        if tasks.is_empty() {
            muted(ui, "Nothing on the board yet.", 15.5);
            return;
        }
        // where the work stands, as one bar
        let states = ["done", "running", "review", "blocked", "failed", "refused", "queued", "planned", "stopped"];
        let count = |st: &str| b["counts"][st].as_u64().unwrap_or(0);
        let total: u64 = states.iter().map(|x| count(x)).sum::<u64>().max(1);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
        let mut x = r.left();
        for st in states {
            let w = r.width() * count(st) as f32 / total as f32;
            if w > 0.0 {
                let c = if matches!(st, "queued" | "planned") { BG3() } else { status_color(st) };
                ui.painter().rect_filled(Rect::from_min_size(pos2(x, r.top()), vec2((w - HAIR).max(2.0), 12.0)), TIGHT, c);
                x += w;
            }
        }
        // what is at work comes first, what is done last; a press on a state shows only that one
        const ORDER: [&str; 9] = ["running", "review", "blocked", "failed", "refused", "queued", "planned", "stopped", "done"];
        let here: Vec<&str> = ORDER.into_iter().filter(|st| tasks.iter().any(|t| s(t, "status") == *st)).collect();
        // (of this project: another one's board begins with all of its tasks)
        if self.board_only.as_ref().is_some_and(|(p, x)| p != pid || !here.contains(&x.as_str())) {
            self.board_only = None;
        }
        ui.add_space(TIGHT);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(GAP, GAP);
            for st in &here {
                let on = self.board_only.as_ref().is_some_and(|x| x.1 == *st);
                let g = galley(ui.painter(), &format!("{} {}", count(st).max(1), st), strong(14.0), TEXT(), 160.0);
                let (r, resp) = ui.allocate_exact_size(vec2(g.size().x + 38.0, 36.0), Sense::click());
                let c = status_color(st);
                ui.painter().rect_filled(r, half(r), if on { over(BG2(), c, 0.30) } else if resp.is_pointer_button_down_on() { LINE() } else { BG2() });
                ui.painter().circle_filled(pos2(r.left() + 15.0, r.center().y), 4.0, c);
                ui.painter().galley(pos2(r.left() + 25.0, r.center().y - g.size().y / 2.0), g, TEXT());
                resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, on, format!("Only {}", st)));
                if resp.clicked() {
                    self.board_only = (!on).then(|| (pid.to_string(), st.to_string()));
                }
            }
        });
        ui.add_space(TIGHT);
        let only = self.board_only.clone().map(|x| x.1);
        let mut l: Vec<&Value> = tasks.iter().filter(|t| only.as_deref().is_none_or(|x| s(t, "status") == x)).collect();
        l.sort_by_key(|t| ORDER.iter().position(|x| *x == s(t, "status")).unwrap_or(ORDER.len()));
        let mut head = "";
        for t in l {
            let st = s(t, "status");
            if st != head {
                ui.add_space(TIGHT);
                heading(ui, &capital(st));
                head = st;
            }
            let owner = match &t["owner"] {
                Value::Object(o) => o.get("role").map(js).unwrap_or_default(),
                x => js(x),
            };
            let w = ui.available_width();
            let p = ui.painter().clone();
            let title = rich::block(&p, s(t, "title"), strong(16.0), if st == "done" { PRE_TEXT() } else { TEXT() }, w - 32.0);
            let report = (!s(t, "report").is_empty()).then(|| rich::block(&p, &one_line(s(t, "report"), 220), sans(14.0), PRE_TEXT(), w - 32.0));
            let note = t["note"].as_str().filter(|n| !n.is_empty()).map(|n| rich::block(&p, &format!("Your note: {}", n), sans(14.0), ACCENT(), w - 32.0));
            let h = title.size().y + 50.0 + [&report, &note].into_iter().flatten().map(|l| l.size().y + 6.0).sum::<f32>();
            // a press on one: a note for whoever does it
            let runs = st == "running";
            let (r, resp) = row(ui, h, if runs { over(BG2(), ACCENT(), 0.08) } else { BG2() });
            if runs && ui.is_rect_visible(r) {
                let b = if STILL.load(std::sync::atomic::Ordering::Relaxed) { 1.0 } else { chat::breath(ui) };
                p.rect_stroke(r, BOX, Stroke::new(1.4, alpha(ACCENT(), 0.75 * b)), egui::StrokeKind::Inside);
            }
            title.paint(&p, r.min + vec2(16.0, 13.0));
            let mut y = r.top() + 13.0 + title.size().y + 15.0;
            let c = status_color(st);
            p.circle_filled(pos2(r.left() + 21.0, y), 4.0, c);
            let g = galley(&p, st, strong(13.5), c, 120.0);
            p.galley(pos2(r.left() + 32.0, y - g.size().y / 2.0), g.clone(), c);
            if !owner.is_empty() {
                p.text(pos2(r.left() + 42.0 + g.size().x, y), Align2::LEFT_CENTER, owner, sans(13.5), MUTED());
            }
            y += 14.0;
            for l in [&report, &note].into_iter().flatten() {
                l.paint(&p, pos2(r.left() + 16.0, y));
                y += l.size().y + 6.0;
            }
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", s(t, "title"), st)));
            if resp.clicked() && self.can("settings") {
                self.go(Screen::Set(format!("p:task:{}", js(&t["id"])), pid.into()));
            } else if resp.clicked() && self.can("work") {
                self.field = t["note"].as_str().unwrap_or("").to_string();
                self.open_sheet(Sheet::Note(pid.into(), js(&t["id"]), s(t, "title").into()));
            }
        }
    }

    /// what the PC is asked for: which run, and the part of it that is looked at (it sends more of the dots there)
    pub(super) fn timeline_ask(&self, pid: &str) -> Value {
        let (a, b) = self.part.of(0.0);
        json!({"pid": pid, "nth": self.nth, "part": [a, b]})
    }
    /// fingers on the bars, which are in `r`: two bring the run closer, one moves it sideways once it is closer
    fn timeline_fingers(&mut self, ui: &Ui, pid: &str, r: Rect, end: f64) {
        let now = self.now();
        let was = self.part;
        let (two, f, over, from, way, step, down) = ui.input(|i| {
            let p = &i.pointer;
            (i.multi_touch().map(|m| (m.center_pos, m.translation_delta.x)), i.zoom_delta(), p.hover_pos(), p.press_origin(), p.total_drag_delta(), p.delta().x, p.any_down())
        });
        let part_of = |x: f32| ((x - r.left()) / r.width()) as f64;
        let here = |p: egui::Pos2| r.contains(p) && ui.clip_rect().contains(p);
        if let Some((c, dx)) = two {
            if self.part_hold == Hold::Two || here(c) {
                self.part_hold = Hold::Two;
                self.part.by(f as f64, part_of(c.x), end);
                self.part.moved(-(dx / r.width()) as f64, end);
            }
        } else if self.part_hold == Hold::None && f != 1.0 && let Some(p) = over.filter(|p| here(*p)) {
            // (Ctrl and the wheel, in the window on the PC)
            self.part.by(f as f64, part_of(p.x), end);
        } else if down && self.part.on() {
            if self.part_hold == Hold::None && from.is_some_and(here) && way.is_some_and(|w| w.x.abs() > 8.0 && w.x.abs() > 1.3 * w.y.abs()) {
                self.part_hold = Hold::Side;
            }
            if self.part_hold == Hold::Side {
                self.part.moved(-(step / r.width()) as f64, end);
            }
        }
        if !down && two.is_none() {
            self.part_hold = Hold::None;
        }
        if self.part != was {
            self.part_new = Some(now);
            ui.ctx().request_repaint();
        }
        // it rests: the dots of this part
        if let Some(t) = self.part_new {
            if self.part_hold == Hold::None && now - t > 0.15 {
                self.part_new = None;
                self.net.call(&format!("timeline:{}", pid), "timeline", self.timeline_ask(pid));
            } else {
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(60));
            }
        }
    }
    pub(super) fn timeline_page(&mut self, ui: &mut Ui, pid: &str) {
        let Some(t) = self.timelines.get(pid).cloned() else {
            self.loading(ui, &format!("timeline:{}", pid));
            return;
        };
        let lanes = list(&t["lanes"]);
        if lanes.is_empty() {
            muted(ui, "No run recorded yet.", 15.0);
            return;
        }
        let tend = t["tEnd"].as_f64().unwrap_or(1.0).max(1.0);
        self.part.keep(tend);
        let (a, b) = self.part.of(tend);
        let clock = |x: f64| {
            let s = x.round() as u64;
            if tend < 90.0 { format!("{} s", s) } else if tend < 3600.0 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) }
        };
        let runs = t["runs"].as_u64().unwrap_or(1);
        let nth = t["nth"].as_u64().unwrap_or(runs);
        ui.horizontal(|ui| {
            let when = t["origin"].as_u64().filter(|_| nth < runs).map(|o| format!(", {}", ago(o))).unwrap_or_default();
            muted(ui, format!("{}, {}{}", if nth >= runs { "Latest run".to_string() } else { format!("Run {} of {}", nth, runs) }, clock(tend), when), 14.0);
            if t["live"] == json!(true) {
                chip(ui, "live", Some(OK()));
            }
        });
        // (a PC with an older Vabrik only knows the latest)
        if runs > 1 && t["nth"].is_u64() {
            buttons(ui, |ui| {
                for (t, to, on) in [("Earlier run", nth.saturating_sub(1), nth > 1), ("Later run", nth + 1, nth < runs)] {
                    if on && soft(ui, None, t, "", TEXT()).clicked() {
                        // (the latest one is followed: it may still grow, and a new one may come)
                        self.nth = if to >= runs { 0 } else { to };
                        (self.part, self.part_new) = (Default::default(), None);
                        self.net.call(&format!("timeline:{}", pid), "timeline", self.timeline_ask(pid));
                    }
                }
            });
        }
        let roles = list(&self.teams.get(pid).cloned().unwrap_or(Value::Null)["roles"]);
        // (`lead`: this PC can say where a dot belongs)
        let (mut press, mut whole, mut dot, mut lead) = (None, false, None, false);
        let held = self.part_hold != Hold::None;
        let pale = over(DESK(), ACCENT2(), 0.35);
        /// how high the times above the lines are
        const TIMES: f32 = 30.0;
        let bars = Frame::new().fill(DESK()).corner_radius(BOX).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
            let w = ui.available_width();
            ui.set_width(w);
            ui.spacing_mut().item_spacing.y = HAIR;
            let (times, _) = ui.allocate_exact_size(vec2(w, TIMES), Sense::hover());
            for (nth_lane, l) in lanes.iter().enumerate() {
                let top = ui.cursor().top();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(s(l, "role")).font(strong(14.0)).color(TEXT()));
                    ui.add(egui::Label::new(RichText::new(s(l, "model")).font(sans(12.5)).color(if l["cloud"] == json!(true) { ACCENT() } else { MUTED() })).truncate());
                });
                let (r, _) = ui.allocate_exact_size(vec2(w, 24.0), Sense::hover());
                // (a dot at the very edge is whole, a bar that goes on ends there)
                let p = ui.painter().with_clip_rect(r.expand2(vec2(5.0, 0.0)).intersect(ui.clip_rect()));
                let inside = p.with_clip_rect(r.intersect(ui.clip_rect()));
                p.line_segment([r.left_center(), r.right_center()], Stroke::new(1.0, LINE()));
                // (far outside is as good as just outside)
                let x = |t: f64| r.left() + ((t - a) / (b - a)).clamp(-0.2, 1.2) as f32 * r.width();
                let waits = list(&l["waits"]);
                for sp in list(&l["spans"]) {
                    let (t0, t1) = (sp[0].as_f64().unwrap_or(0.0), sp[1].as_f64().unwrap_or(0.0));
                    let col = match sp[2].as_str().unwrap_or("") {
                        "work" => ACCENT2(),
                        "wait" => WAIT(),
                        "queue" | "mqqueue" => over(DESK(), MUTED(), 0.5),
                        "swap" => over(DESK(), WARN(), 0.8),
                        "loaded" => over(DESK(), WARN(), 0.28),
                        _ => over(DESK(), OK(), 0.7),
                    };
                    let bar = |t0: f64, t1: f64, col| {
                        if t1 >= a && t0 <= b {
                            inside.rect_filled(Rect::from_min_max(pos2(x(t0), r.top() + 4.0), pos2(x(t1).max(x(t0) + 2.0), r.bottom() - 4.0)), TIGHT, col);
                        }
                    };
                    // the turn was open, but for a while this one only waited for its team: the whole turn pale, and on it what it did itself
                    let quiet: Vec<(f64, f64)> = waits.iter().filter(|_| sp[2] == json!("work")).map(|q| (q[0].as_f64().unwrap_or(0.0).max(t0), q[1].as_f64().unwrap_or(0.0).min(t1))).filter(|q| q.1 > q.0).collect();
                    if quiet.is_empty() {
                        bar(t0, t1, col);
                        continue;
                    }
                    bar(t0, t1, pale);
                    let mut from = t0;
                    for (q0, q1) in quiet.into_iter().chain([(t1, t1)]) {
                        if q0 > from {
                            bar(from, q0, col);
                        }
                        from = q1;
                    }
                }
                let at = list(&l["marks"]).iter().map(|m| (m[0].as_f64().unwrap_or(0.0), m[1].as_str().unwrap_or(""), m[2].as_u64().unwrap_or(0))).filter(|m| m.0 >= a && m.0 <= b).map(|m| (x(m.0), mark_col(m.1), m.2)).collect();
                let dots = dots(at);
                for (x, col, n) in &dots {
                    let (c, col) = (pos2(*x, r.center().y), *col);
                    lead |= *n > 0;
                    #[cfg(test)]
                    self.spots.borrow_mut().insert(format!("dot:{}", n), Rect::from_center_size(c, vec2(8.0, 8.0)));
                    // (it is on its way there)
                    if *n > 0 && self.busy.contains(&format!("dot@{}/{}", pid, n)) {
                        p.circle_stroke(c, 8.0, Stroke::new(1.6, TEXT()));
                    }
                    match col {
                        None => _ = p.circle_filled(c, 1.8, alpha(TEXT(), 0.8)),
                        Some(col) => {
                            p.circle_filled(c, 5.0, DESK());
                            p.circle_filled(c, 3.6, col);
                        }
                    }
                }
                // (a press on a dot: where that happened. On the rest of a lane: what this one did, and its chat)
                let role = if s(l, "role") == "architect" { "" } else { s(l, "role") };
                let known = role.is_empty() || roles.iter().any(|r| s(r, "role") == role);
                if known || dots.iter().any(|d| d.2 > 0) {
                    let b = ui.interact(Rect::from_min_max(pos2(r.left(), top), r.max).expand2(vec2(5.0, 0.0)), egui::Id::unique(("lane", pid, l["role"].as_str(), nth_lane)), Sense::click());
                    b.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("What the {} did", s(l, "role"))));
                    if b.clicked() && !held {
                        match b.interact_pointer_pos().filter(|p| p.y >= r.top() - 2.0).and_then(|p| dot_at(&dots, p.x)) {
                            Some(n) => dot = Some(n),
                            None if known => press = Some(role.to_string()),
                            None => {}
                        }
                    }
                }
                ui.add_space(TIGHT);
            }
            // the times stay in sight while the lines go by under them
            let all = Rect::from_min_max(times.min, pos2(times.right(), ui.min_rect().bottom()));
            let r = times.translate(vec2(0.0, (ui.clip_rect().top() - times.top()).clamp(0.0, (all.height() - TIMES).max(0.0))));
            let ground = r.expand2(vec2(TIGHT, 0.0));
            if r.top() > times.top() {
                ui.painter().rect_filled(ground, 0.0, DESK());
                // (a press here is none on the line below)
                ui.interact(ground, egui::Id::unique(("times", pid)), Sense::click());
            }
            let y = r.top() + 12.0;
            for (k, side) in [(0.0, Align2::LEFT_CENTER), (0.5, Align2::CENTER_CENTER), (1.0, Align2::RIGHT_CENTER)] {
                if k != 0.5 || !self.part.on() {
                    ui.painter().text(pos2(r.left() + r.width() * k as f32, y), side, clock(a + (b - a) * k), sans(12.5), MUTED());
                }
            }
            if self.part.on() {
                let g = galley(ui.painter(), "Whole run", strong(13.5), TEXT(), 200.0);
                let pill = Rect::from_center_size(pos2(r.center().x, y), vec2(g.size().x + 24.0, 24.0));
                let k = ui.interact(pill.expand2(vec2(GAP, GAP)), egui::Id::unique(("whole", pid)), Sense::click());
                ui.painter().rect_filled(pill, half(pill), if k.is_pointer_button_down_on() { BG3() } else { BG2() });
                ui.painter().galley(pill.center() - g.size() / 2.0, g, TEXT());
                k.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Whole run"));
                whole = k.clicked() && !held;
                // where this part lies in the whole run
                let (at, l) = (|t: f64| r.left() + (t / tend) as f32 * r.width(), r.bottom() - 2.0);
                let line = |x0: f32, x1: f32, col| {
                    let r = Rect::from_min_max(pos2(x0, l - 1.5), pos2(x1.max(x0 + 6.0), l + 1.5));
                    ui.painter().rect_filled(r, half(r), col);
                };
                line(r.left(), r.right(), LINE());
                line(at(a).min(r.right() - 6.0), at(b), ACCENT());
            }
            all
        }).inner;
        if whole {
            (self.part, self.part_new) = (Default::default(), Some(self.now()));
        }
        self.timeline_fingers(ui, pid, bars, tend);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.y = HAIR;
            for (c, n) in [(ACCENT2(), "working"), (pale, "waiting for its team"), (WAIT(), "waiting for you"), (over(DESK(), MUTED(), 0.5), "queued"), (over(DESK(), WARN(), 0.8), "model swap"), (over(DESK(), WARN(), 0.28), "model loaded")] {
                let g = galley(ui.painter(), n, sans(13.0), MUTED(), 200.0);
                let (r, _) = ui.allocate_exact_size(vec2(g.size().x + 24.0, 22.0), Sense::hover());
                ui.painter().rect_filled(Rect::from_center_size(pos2(r.left() + 6.0, r.center().y), vec2(12.0, 12.0)), TIGHT, c);
                ui.painter().galley(pos2(r.left() + 17.0, r.center().y - g.size().y / 2.0), g, MUTED());
            }
        });
        muted(ui, if lead { "Press a dot to go to where it happened, a name to see what that one did. Pinch to zoom, then drag sideways. Dots: tool calls, approvals, tests, merges." } else { "Pinch to zoom, then drag sideways. Press a line to see what that one did. Dots: tool calls, approvals, tests, merges." }, 13.0);
        ui.add_space(TIGHT);
        ui.horizontal_wrapped(|ui| {
            for c in list(&t["counts"]) {
                let k = c[0].as_str().unwrap_or("");
                chip(ui, &count_of(c[1].as_u64().unwrap_or(0), k), mark_col(k));
            }
        });
        if let Some(role) = press {
            self.open_sheet(Sheet::Role(pid.into(), role));
        }
        if let Some(n) = dot {
            self.act(&format!("dot@{}/{}", pid, n), "timeline", json!({"pid": pid, "at": n}));
        }
    }

    /// Android asks about notices only once, and a tap beside its question counts as no: here is the way back
    fn notices_card(&mut self, ui: &mut Ui) {
        if !self.plat.muted() {
            return;
        }
        // (seen again when the owner comes back from Android's settings)
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(2));
        ui.add_space(TIGHT);
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new("Notifications are off").font(strong(16.0)).color(TEXT()));
            muted(ui, "While you use another app, you are not told about finished answers or questions.", 14.0);
            ui.add_space(HAIR);
            buttons(ui, |ui| {
                if fit(ui, true, Button::new(RichText::new("Turn on").font(strong(15.0)))).clicked() {
                    self.plat.open_notices();
                }
            });
        });
    }

    // ---------------------------------------------------------------- the PC
    pub(super) fn pc_page(&mut self, ui: &mut Ui) {
        let Some(p) = self.pc.clone() else {
            self.go_root(Screen::Pair);
            return;
        };
        let (ic, t, c) = match &self.conn {
            Conn::Up { relay: true, .. } => (Ic::Relay, "Connected through your relay. It passes on encrypted data it cannot read.".to_string(), OK()),
            Conn::Up { .. } => (Ic::Home, "Connected directly, encrypted end to end.".to_string(), OK()),
            Conn::Connecting => (Ic::Pc, "Connecting".to_string(), WARN()),
            Conn::Down(e) => (Ic::Pc, format!("Not connected: {}", e), BAD()),
            Conn::NoPc => (Ic::Pc, "Not paired".to_string(), MUTED()),
        };
        // the PCs this device may control, one of them open
        if self.pcs.len() > 1 {
            heading(ui, "Your PCs");
            for q in self.pcs.clone() {
                let on = q.public == p.public;
                let (r, resp) = row(ui, 54.0, if on { BG3() } else { BG2() });
                icon(ui.painter(), Ic::Pc, pos2(r.left() + 26.0, r.center().y), 21.0, if on { ACCENT() } else { MUTED() });
                let g = galley(ui.painter(), &q.name, strong(16.0), TEXT(), r.width() - 130.0);
                ui.painter().galley(pos2(r.left() + 48.0, r.center().y - g.size().y / 2.0), g, TEXT());
                ui.painter().text(pos2(r.right() - 16.0, r.center().y), Align2::RIGHT_CENTER, if on { "open" } else { "Open" }, strong(13.5), if on { MUTED() } else { ACCENT() });
                resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, q.name.clone()));
                if resp.clicked() && !on {
                    self.open_pc(Some(q));
                    return;
                }
            }
            ui.add_space(GAP);
        }
        card_frame().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(46.0, 46.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 23.0, over(BG2(), c, 0.16));
                icon(ui.painter(), ic, r.center(), 24.0, c);
                ui.add_space(TIGHT);
                ui.add(egui::Label::new(RichText::new(t).font(sans(15.5)).color(TEXT())).wrap());
            });
            if self.stranger && matches!(self.conn, Conn::Down(_)) {
                muted(ui, chat::STRANGER, 14.0);
            }
            ui.add_space(HAIR);
            buttons(ui, |ui| {
                if fit(ui, true, Button::new(RichText::new("Reconnect").font(strong(15.0)))).clicked() {
                    self.net.send(Cmd::Reconnect);
                }
                // two taps: pairing again needs the PC
                let now = ui.input(|i| i.time);
                let sure = self.forget_at.is_some_and(|t| now - t < 4.0);
                if sure {
                    ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
                }
                if fit(ui, true, danger_b(if sure { "Tap again to forget" } else { "Forget this PC" })).clicked() {
                    // (a double tap is one tap: it only asks)
                    if self.forget_at.is_some_and(|t| sure && now - t >= settings::TWICE) {
                        self.forget_at = None;
                        self.forget();
                    } else if !sure {
                        self.forget_at = Some(now);
                    }
                }
                if fit(ui, true, Button::new(RichText::new("Add a PC").font(strong(15.0)))).clicked() {
                    self.pair_err = None;
                    self.go(Screen::Pair);
                }
            });
            muted(ui, format!("Lost this {}? Press Remove for it on the PC (Settings, Phone and PCs): that cuts its link and refuses its key.", self.plat.this()), 13.5);
        });
        self.fit_card(ui);
        self.notices_card(ui);
        if let Some(h) = self.projects.as_ref().and_then(|p| p["hidden"].as_u64()).filter(|h| *h > 0) {
            muted(ui, format!("{} only shown on the PC.", if h == 1 { "One project is".to_string() } else { format!("{} projects are", h) }), 13.5);
        }
        ui.add_space(GAP);
        heading(ui, "Address on your network");
        ui.horizontal(|ui| {
            let w = (ui.available_width() - 82.0).min(320.0);
            let id = egui::Id::unique("addr-field");
            self.plat.text_field(ui, id, &mut self.addr_edit, Kind::Address, |ui, t| ui.add_sized([w, 46.0], field("192.168.1.20:47610", t, mono(15.5)).id(id)));
            if button(ui, self.addr_edit.trim() != p.addr && !self.addr_edit.trim().is_empty(), "Use").clicked() {
                if !self.addr_edit.contains(':') {
                    self.addr_edit = format!("{}:{}", self.addr_edit.trim(), odlink::DEFAULT_PORT);
                }
                self.store.set_addr(self.addr_edit.trim());
                (self.pc, self.pcs) = (self.store.pc(), self.store.pcs());
                self.unanswered();
                self.net.send(Cmd::Use(self.pc.clone()));
            }
        });
        ui.add_space(TIGHT);
        heading(ui, "Away from home");
        match &p.relay {
            Some(r) => {
                muted(ui, format!("Through your relay {} (key {}).", r.addr, r.fp()), 14.0);
            }
            None => {
                muted(ui, "Only on your network for now. Set up your relay on the PC (Settings, Phone and PCs, Your relay) and this device learns it the next time it connects.", 14.0);
            }
        }
        ui.add_space(GAP);
        heading(ui, "Keys");
        muted(ui, "The PC's", 13.0);
        code_text(ui, &p.fp(), TEXT());
        muted(ui, format!("This {}'s", self.plat.this()), 13.0);
        code_text(ui, &odlink::fingerprint(&self.keys.public), PRE_TEXT());
        ui.add_space(GAP);
        heading(ui, &format!("What this {} may do", self.plat.this()));
        muted(ui, "Read your projects, chats, weaves, changes, the board and the timeline. Chat, send files, choose models, choose how much a chat asks, start and stop work. Answer what waits for you, take over finished work or throw it away (that is asked twice), commit, push and make pull requests. Make projects and delete chats. Change settings: colours, models and model mode, updates, and a project's team, rules, policies and memory.", 14.0);
        muted(ui, format!("Whoever holds it unlocked can do the same. Folders, sign-ins, keys and pairing stay on the PC, and it writes down everything this {} does there.", self.plat.this()), 14.0);
    }
}
