//! A project's team as the window draws it (the PC's homeui.rs, team_plan), fitted to a phone: the architect on top, a line to
//! every role, and who is at work, since when and with what. A press opens the chat of whoever was pressed.
use super::home::{capital, list};
use super::*;
use crate::rich;
use crate::theme::*;
use eframe::egui::{self, pos2, vec2, Align2, Color32, Pos2, Rect, Sense, Stroke, Ui};

/// how high a place is, and one that says what it does
const LOW: f32 = 58.0;
const HIGH: f32 = 78.0;
/// between the two columns, where the line comes down
const GUTTER: f32 = 30.0;
/// between two rows
const ROW: f32 = 10.0;
/// wider than this it does not get
pub(super) const MOST: f32 = 640.0;
/// one bright dot goes from the architect to whoever works in this time
const WAY: f64 = 2.6;

#[derive(Clone, PartialEq, Debug)]
pub(super) enum To {
    Chat(String),
    /// one piece of work
    Work(Value),
    /// what a role does and did: its name
    Role(String),
}
#[derive(Clone, Debug)]
pub(super) struct Seat {
    pub key: String,
    pub name: String,
    pub model: String,
    /// its model cannot be used now, in the PC's words
    pub note: String,
    /// 0 free, 1 queued, 2 at work, 3 waits for the owner
    pub state: u8,
    pub doing: String,
    pub time: String,
    pub n: usize,
    pub to: To,
}
fn rank(s: &str) -> u8 {
    match s {
        "waiting" => 3,
        "working" | "running" => 2,
        "queued" => 1,
        _ => 0,
    }
}
fn since(ms: u64) -> String {
    match now_ms().saturating_sub(ms) / 60_000 {
        0 => "now".into(),
        m @ 1..=59 => format!("{} min", m),
        m => format!("{} h {} min", m / 60, m % 60),
    }
}
/// who sits where: the architect first, then its team in the order of the Team page
pub(super) fn seats(team: &Value, chats: &[Value]) -> Vec<Seat> {
    // ("Opus 5.6, High". The PC names the effort only where the model has levels)
    let model = |m: &Value| {
        let name = short_model(s(if m["model"].is_object() { &m["model"] } else { m }, "label"));
        let l = level(s(m, if m["effort"].is_string() { "effort" } else { "thinking" }));
        if name.is_empty() || l.is_empty() { name.to_string() } else { format!("{}, {}", name, l) }
    };
    // ("creative-director" is a name for programs)
    let called = |role: &str| capital(&role.replace(['-', '_'], " "));
    let subs: Vec<&Value> = chats.iter().flat_map(|c| c["subs"].as_array().into_iter().flatten()).collect();
    let live: Vec<&&Value> = subs.iter().filter(|x| rank(s(x, "status")) > 0).collect();
    // the chat that is at work, or else the newest one
    let chat = chats.iter().max_by_key(|c| (rank(s(c, "status")).max(if c["run"].is_object() { 2 } else { 0 }), c["updated"].as_u64().unwrap_or(0)));
    let a = &team["architect"];
    // (the project is paused: nobody is at work, and who stands in line is held)
    let held = chats.iter().any(|c| c["paused"].is_string());
    let state = chat.map_or(0, |c| {
        // (a chat's row also says "waiting" for its helpers, which have places of their own)
        let own = c["run"].is_object() && s(&c["run"], "state") != "team";
        if own { 2 } else if live.is_empty() { rank(s(c, "status")).min(3) } else { 0 }
    });
    let mut out = vec![Seat {
        key: String::new(),
        name: "Architect".into(),
        model: if model(a).is_empty() { "nobody yet".into() } else { model(a) },
        note: s(a, "note").into(),
        state,
        doing: if held { "paused".into() } else if state == 0 && !live.is_empty() { "waits for its team".into() } else { String::new() },
        time: String::new(),
        n: 1,
        to: chat.map_or(To::Role(String::new()), |c| To::Chat(s(c, "id").into())),
    }];
    let mut roles: Vec<(String, &Value)> = vec![];
    if team["dispatcher"].is_object() {
        roles.push(("dispatcher".into(), &team["dispatcher"]));
    }
    roles.extend(team["roles"].as_array().into_iter().flatten().map(|r| (s(r, "role").to_string(), r)));
    for (role, r) in roles {
        let mine: Vec<&&&Value> = live.iter().filter(|x| s(x, "role").eq_ignore_ascii_case(&role)).collect();
        let top = mine.iter().max_by_key(|x| rank(s(x, "status")));
        let m = model(r);
        out.push(Seat {
            name: called(&role),
            note: if m.is_empty() { String::new() } else { Some(s(r, "state")).filter(|x| *x != "working").unwrap_or("").into() },
            model: if m.is_empty() { "nobody yet".into() } else { m },
            state: top.map(|x| rank(s(x, "status"))).filter(|n| !held || *n > 1).unwrap_or(0),
            doing: top.map(|x| s(x, "task").to_string()).unwrap_or_default(),
            time: top.and_then(|x| x["since"].as_u64()).map(since).unwrap_or_default(),
            n: mine.len(),
            to: match (mine.len(), top) {
                (1, Some(x)) => To::Work((***x).clone()),
                _ => To::Role(role.clone()),
            },
            key: role,
        });
    }
    out
}
/// what the PC says of one of a team: a role, the dispatcher beside them, or the architect ("")
pub(super) fn who(team: &Value, role: &str) -> Option<Value> {
    if role.is_empty() {
        return team.get("architect").cloned();
    }
    let r = list(&team["roles"]).into_iter().find(|r| s(r, "role") == role);
    r.or_else(|| Some(&team["dispatcher"]).filter(|d| role == "dispatcher" && d.is_object()).cloned())
}
/// where everybody sits, from the top left corner: the architect over the whole width, the others in two columns, one that is
/// left over (or alone) over the whole width again
pub(super) fn places(l: &[Seat], w: f32) -> Vec<Rect> {
    let high = |x: &Seat| if x.state > 0 && !x.doing.is_empty() { HIGH } else { LOW };
    let Some(a) = l.first() else { return vec![] };
    let mut out = vec![Rect::from_min_size(Pos2::ZERO, vec2(w, LOW.max(if a.state > 0 { high(a) } else { 0.0 })))];
    let mut y = out[0].bottom() + ROW + 6.0;
    let sw = (w - GUTTER) / 2.0;
    for two in l[1..].chunks(2) {
        let h = two.iter().map(high).fold(LOW, f32::max);
        if two.len() == 1 {
            out.push(Rect::from_min_size(pos2(0.0, y), vec2(w, h)));
        } else {
            out.extend([0.0, sw + GUTTER].map(|x| Rect::from_min_size(pos2(x, y), vec2(sw, h))));
        }
        y += h + ROW;
    }
    out
}
/// the line from the architect to a place: down the middle, and round a soft corner to the side of it
fn way(a: Rect, b: Rect) -> Vec<Pos2> {
    let x = a.center().x;
    let from = pos2(x, a.bottom());
    if (b.center().x - x).abs() < 1.0 {
        return vec![from, pos2(x, b.top())];
    }
    let (y, side) = (b.center().y, if b.center().x < x { -1.0 } else { 1.0 });
    let end = pos2(if side < 0.0 { b.right() } else { b.left() }, y);
    let r = 9.0_f32.min((end.x - x).abs());
    let mut l = vec![from];
    l.extend((0..=6).map(|i| {
        let t = i as f32 / 6.0 * std::f32::consts::FRAC_PI_2;
        pos2(x + side * r * (1.0 - t.cos()), y - r * (1.0 - t.sin()))
    }));
    l.push(end);
    l
}
/// the point after this part (0 to 1) of a line
fn along(l: &[Pos2], t: f32) -> Pos2 {
    let all: f32 = l.windows(2).map(|w| w[0].distance(w[1])).sum();
    let mut left = all * t.clamp(0.0, 1.0);
    for w in l.windows(2) {
        let d = w[0].distance(w[1]);
        if left <= d {
            return if d > 0.0 { w[0].lerp(w[1], left / d) } else { w[0] };
        }
        left -= d;
    }
    l.last().copied().unwrap_or_default()
}

impl PhoneApp {
    /// the plan itself; what was pressed
    pub(super) fn team_plan(&mut self, ui: &mut Ui, l: &[Seat]) -> Option<To> {
        let w = ui.available_width().min(MOST);
        let at = places(l, w);
        let h = at.iter().map(|r| r.bottom()).fold(0.0, f32::max);
        let (all, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
        let at: Vec<Rect> = at.into_iter().map(|r| r.translate(all.min.to_vec2())).collect();
        let p = ui.painter().clone();
        let seen = ui.is_rect_visible(all);
        let still = STILL.load(std::sync::atomic::Ordering::Relaxed);
        let lives = seen && l.iter().skip(1).any(|x| x.state >= 2);
        let breath = if lives && !still { chat::breath(ui) } else { 1.0 };
        let t = ui.input(|i| i.time);
        // the plain lines, then the lit ones over them: what waits for the owner lies on top
        for b in &at[1..] {
            p.line(way(at[0], *b), Stroke::new(1.4, LINE()));
        }
        for want in 1..=3 {
            for (i, b) in at.iter().enumerate().skip(1).filter(|(i, _)| l[*i].state == want) {
                let c = if want == 3 { WAIT() } else { ACCENT() };
                let way = way(at[0], *b);
                if want == 2 && !still {
                    // (each on a way of its own, so that they do not march in step)
                    let k = ((t / WAY + i as f64 * 0.37).fract()) as f32;
                    let k = k * k * (3.0 - 2.0 * k);
                    p.line(way.clone(), Stroke::new(1.8, alpha(c, 0.75)));
                    let ends = (k * 6.0).min((1.0 - k) * 6.0).min(1.0);
                    p.circle_filled(along(&way, k), 6.0, alpha(c, 0.18 * ends));
                    p.circle_filled(along(&way, k), 2.8, alpha(c, ends));
                } else {
                    p.line(way, Stroke::new(1.8, alpha(c, if want == 1 { 0.4 } else { 0.85 })));
                }
            }
        }
        let mut out = None;
        for (i, (x, r)) in l.iter().zip(&at).enumerate() {
            let r = *r;
            let resp = ui.interact(r, egui::Id::NULL.with(("seat", &x.key)), Sense::click());
            let state = ["free", "queued", "at work", "waits for you"][x.state as usize];
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}, {}", x.name, x.model, state)));
            self.spots.borrow_mut().insert(format!("seat:{}", x.key), r);
            let c = [MUTED(), ACCENT(), ACCENT(), WAIT()][x.state as usize];
            let fill = if i == 0 { BG3() } else { BG2() };
            let fill = if x.state >= 2 { over(fill, c, 0.10) } else { fill };
            p.rect_filled(r, BOX, if resp.is_pointer_button_down_on() { over(fill, TEXT(), 0.07) } else { fill });
            if x.state > 0 {
                p.rect_stroke(r, BOX, Stroke::new(1.4, alpha(c, if x.state == 1 { 0.4 } else { 0.85 * breath })), egui::StrokeKind::Inside);
            }
            let (left, mut right) = (r.left() + 14.0, r.right() - 14.0);
            let top = r.top() + 20.0;
            if x.state == 3 {
                icon(&p, Ic::Flag, pos2(right - 7.0, top), 15.0, c);
                right -= 22.0;
            } else if !x.time.is_empty() {
                let g = p.text(pos2(right, top), Align2::RIGHT_CENTER, &x.time, sans(12.5), c);
                right = g.left() - GAP;
            }
            let name = if x.n > 1 { format!("{} \u{d7}{}", x.name, x.n) } else { x.name.clone() };
            let g = rich::line(&p, &name, strong(15.5), TEXT(), right - left);
            g.paint(&p, pos2(left, top - g.size().y / 2.0));
            let (say, col): (String, Color32) = match () {
                _ if !x.note.is_empty() => (x.note.clone(), WARN()),
                _ if i == 0 && x.state == 0 && !x.doing.is_empty() => (format!("{}, {}", x.model, x.doing), MUTED()),
                _ => (x.model.clone(), MUTED()),
            };
            let g = rich::line(&p, &say, sans(13.0), col, r.right() - 14.0 - left);
            g.paint(&p, pos2(left, r.top() + 40.0 - g.size().y / 2.0));
            if x.state > 0 && !x.doing.is_empty() {
                let say = match x.state { 1 => "waits for its turn", 3 => "waits for you", _ => x.doing.as_str() };
                let g = rich::line(&p, say, sans(13.0), if x.state == 2 { PRE_TEXT() } else { c }, r.right() - 14.0 - left);
                g.paint(&p, pos2(left, r.top() + 59.0 - g.size().y / 2.0));
            }
            if resp.long_touched() || resp.secondary_clicked() {
                out = Some(To::Role(x.key.clone()));
            } else if resp.clicked() {
                out = Some(x.to.clone());
            }
        }
        out
    }
    pub(super) fn team_go(&mut self, pid: &str, to: To) {
        match to {
            To::Chat(sid) => self.go(Screen::Session(sid)),
            To::Work(x) => self.open_worker(pid, &x),
            To::Role(role) => self.open_sheet(Sheet::Role(pid.into(), role)),
        }
    }
    /// what a role does now and did before, each a press away from its chat; and its model, to change it
    pub(super) fn role_sheet(&mut self, ui: &mut Ui, pid: &str, role: &str) {
        let name = if role.is_empty() { "Architect".to_string() } else { capital(role) };
        ui.add_space(HAIR);
        rich::Text::new(&name, display(20.0), TEXT()).show(ui, &name);
        ui.add_space(GAP);
        let team = self.teams.get(pid).cloned().unwrap_or(Value::Null);
        let r = who(&team, role).unwrap_or(Value::Null);
        if r.is_object() {
            let m = Model::of(if r["model"].is_object() { &r["model"] } else { &r });
            let say = m.map(|m| [short_model(&m.label).to_string(), level(s(&r, "thinking"))].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(", ")).unwrap_or_else(|| "nobody yet".into());
            let (b, resp) = row(ui, 52.0, BG3());
            let p = ui.painter().clone();
            icon(&p, Ic::Next, pos2(b.right() - 18.0, b.center().y), 16.0, MUTED());
            let g = rich::line(&p, &say, strong(15.5), TEXT(), b.width() - 52.0);
            g.paint(&p, pos2(b.left() + EDGE, b.center().y - g.size().y / 2.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("Change the model, {}", say)));
            if resp.clicked() {
                self.net.call("catalog", "catalog", json!({"all": true, "choose": true}));
                self.open_sheet(Sheet::Model(Some((pid.into(), role.into()))));
                return;
            }
        }
        let chats = self.sessions.get(pid).map(|v| list(&v["list"])).unwrap_or_default();
        // the newest first, and what is at work before what is done
        let mut l: Vec<Value> = chats.iter().flat_map(|c| list(&c["subs"])).filter(|x| s(x, "role").eq_ignore_ascii_case(role)).collect();
        l.reverse();
        l.sort_by_key(|x| std::cmp::Reverse(rank(s(x, "status"))));
        if role.is_empty() {
            return;
        }
        ui.add_space(GAP);
        if l.is_empty() {
            muted(ui, "Nothing lately.", 15.0);
        }
        for x in l.iter().take(40) {
            let (b, resp) = row(ui, 52.0, BG2());
            let p = ui.painter().clone();
            let st = s(x, "status");
            dot(&p, pos2(b.left() + 8.0, b.center().y), if rank(st) > 0 { st } else if st == "done" { "new" } else { "failed" });
            let time = x["since"].as_u64().map(|t| if rank(st) > 0 { since(t) } else { home::when(t) }).unwrap_or_default();
            let g = p.text(pos2(b.right() - 4.0, b.center().y), Align2::RIGHT_CENTER, time, sans(13.0), MUTED());
            let g2 = rich::line(&p, s(x, "task"), sans(15.5), TEXT(), g.left() - GAP - b.left() - 24.0);
            g2.paint(&p, pos2(b.left() + 24.0, b.center().y - g2.size().y / 2.0));
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, format!("{}, {}", s(x, "task"), st)));
            if resp.clicked() {
                self.sheet_off = true;
                self.open_worker(pid, x);
            }
        }
        // (a chat's row lists only the last ones)
        if self.can("settings") {
            ui.add_space(GAP);
            // (each with its chat and its report)
            let own = self.can("role_work");
            if soft(ui, None, if own { "Everything it did" } else { "What each helper did" }, "", TEXT()).clicked() {
                self.sheet_off = true;
                self.go(Screen::Set(if own { format!("p:subs:{}", role) } else { "p:subs".into() }, pid.into()));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn sub(role: &str, status: &str) -> Value {
        json!({"id": format!("sub-{}-{}", role, status), "role": role, "status": status, "sid": "x", "task": "Make the door", "since": now_ms() - 720_000})
    }
    fn team() -> Value {
        let r = |n: &str, l: &str| json!({"role": n, "model": {"provider": "claude", "id": "m", "label": l}, "state": ""});
        json!({"architect": {"provider": "claude", "id": "o", "label": "Claude Opus 5.6"}, "dispatcher": null, "roles": [r("coder", "Claude Sonnet 5.6"), r("judge", "Gemini 4 Neon"), r("painter", "")]})
    }
    /// the whole team has a place, also who has nothing to do; whoever works says with what and since when, and several of a
    /// role are counted. The architect's place opens its chat, one worker's its work, several workers' the list of them
    #[test]
    fn the_whole_team_has_a_place() {
        let chat = json!({"id": "s-1", "status": "working", "updated": 5, "run": {"state": "team"}, "subs": [sub("judge", "done"), sub("coder", "working"), sub("coder", "queued"), sub("judge", "waiting")]});
        let l = seats(&team(), &[json!({"id": "s-0", "updated": 9, "subs": []}), chat]);
        assert_eq!(l.iter().map(|x| (x.name.as_str(), x.state, x.n)).collect::<Vec<_>>(), [("Architect", 0, 1), ("Coder", 2, 2), ("Judge", 3, 1), ("Painter", 0, 0)]);
        assert_eq!((l[0].model.as_str(), l[0].doing.as_str(), l[0].to.clone()), ("Opus 5.6", "waits for its team", To::Chat("s-1".into())));
        assert!(l[1].time == "12 min" && l[1].doing == "Make the door" && l[1].to == To::Role("coder".into()) && matches!(&l[2].to, To::Work(x) if x["status"] == json!("waiting")));
        assert!(l[3].model == "nobody yet" && l[3].to == To::Role("painter".into()));
        // how hard it thinks stands with the model, and a name of two words is written as one says it
        let mut t = team();
        (t["architect"]["thinking"], t["roles"][0]["thinking"], t["roles"][0]["role"], t["roles"][1]["effort"], t["roles"][2]["thinking"]) = (json!("xhigh"), json!("medium"), json!("creative-director"), json!(""), json!("high"));
        t["roles"][1]["thinking"] = json!("high");
        let l = seats(&t, &[]);
        assert_eq!(l.iter().map(|x| (x.name.as_str(), x.model.as_str())).collect::<Vec<_>>(), [("Architect", "Opus 5.6, Extra"), ("Creative director", "Sonnet 5.6, Medium"), ("Judge", "Gemini 4 Neon"), ("Painter", "nobody yet")]);
        assert_eq!(l[1].key, "creative-director");
        // the project is paused: who stood in line has nothing to do, and a card still waits for the owner
        let chat = json!({"id": "s-1", "status": "working", "updated": 5, "paused": "Paused", "subs": [sub("coder", "queued"), sub("judge", "waiting")]});
        let l = seats(&team(), &[chat]);
        assert_eq!(l.iter().map(|x| x.state).collect::<Vec<_>>(), [0, 0, 3, 0]);
        assert_eq!(l[0].doing, "paused");
        // nobody works: the newest chat
        assert_eq!(seats(&team(), &[json!({"id": "s-0", "updated": 9}), json!({"id": "s-2", "updated": 3})])[0].to, To::Chat("s-0".into()));
        assert_eq!(seats(&team(), &[])[0].to, To::Role(String::new()));
    }
    #[test]
    fn no_place_lies_on_another_and_each_line_ends_at_its_place() {
        for n in 0..9 {
            for w in [288.0, 380.0, 640.0] {
                let mut l = seats(&team(), &[]);
                l.truncate(1);
                let one = l[0].clone();
                l.extend((0..n).map(|i| Seat { key: i.to_string(), state: i as u8 % 4, doing: "x".into(), ..one.clone() }));
                let at = places(&l, w);
                assert_eq!(at.len(), l.len());
                for (i, a) in at.iter().enumerate() {
                    assert!(a.left() >= 0.0 && a.right() <= w + 0.01 && a.width() > 120.0);
                    assert!(at.iter().skip(i + 1).all(|b| !a.shrink(1.0).intersects(*b)));
                }
                for b in &at[1..] {
                    let way = way(at[0], *b);
                    assert!(way[0].y == at[0].bottom() && b.expand(0.1).contains(*way.last().unwrap()));
                    assert!(along(&way, 0.0).distance(way[0]) < 0.1 && along(&way, 1.0).distance(*way.last().unwrap()) < 0.1);
                    // (it runs between the columns, through nobody's place)
                    assert!(at.iter().filter(|c| *c != b).all(|c| way[1..].iter().all(|q| !c.shrink(1.0).contains(*q))));
                }
            }
        }
    }
}
