// UI test stages of the Timeline tab (tlview.rs): the sidebar's buttons beside the PROJECTS heading, a real project's log
// (what the earlier stages' runs recorded), a mark's popover and its links, a demo run shaped like the mock (every mark and
// bar kind), the brush (resize, move), wheel zoom around the pointer, drag to pan, Fit, a role filter, replay at 4x and 8x
// measured against the wall clock, the docked inspector on a wide window, live-following, and a 12k-event run whose
// frame times are measured. A child module of uitest.rs (its helpers and the script's state).
use super::*;
use crate::timeline::{self as tl, Mk};
use crate::ui::tlview::Sel;

fn lines_of(cfg: &crate::util::Config, pid: &str) -> usize {
    std::fs::read_to_string(tl::tl_file(cfg, pid)).map(|s| s.lines().count()).unwrap_or(0)
}

impl App {
    fn tl_model(&self, pid: &str) -> Option<&tl::Model> {
        self.pj.tl.logs.get(pid).and_then(|l| l.model.as_ref())
    }
    fn tl_events(&self, pid: &str) -> Vec<Value> {
        self.pj.tl.logs.get(pid).map(|l| l.events.clone()).unwrap_or_default()
    }
    fn tl_view(&mut self, pid: &str) -> &mut crate::ui::tlview::TlView {
        self.pj.tl.views.entry(pid.to_string()).or_default()
    }
    /// a copy of the view (read it while calling other test helpers)
    fn tlv(&mut self, pid: &str) -> crate::ui::tlview::TlView {
        self.tl_view(pid).clone()
    }
    fn tls(&self, k: &str) -> String {
        self.ut.as_ref().unwrap().tls.get(k).cloned().unwrap_or_default()
    }
    fn tlx(&self, k: &str) -> f64 {
        self.ut.as_ref().unwrap().tlx.get(k).copied().unwrap_or(f64::NAN)
    }
    fn set_tlx(&mut self, k: &str, v: f64) {
        self.ut.as_mut().unwrap().tlx.insert(k.to_string(), v);
    }
    fn set_tls(&mut self, k: &str, v: &str) {
        self.ut.as_mut().unwrap().tls.insert(k.to_string(), v.to_string());
    }
    /// the lanes' time axis now: (x0, x1, t0, t1) from the probed lanes rect and the view
    fn tl_axis(&mut self, pid: &str) -> Option<(f32, f32, f64, f64)> {
        let r = probe_rect("tl:lanes")?;
        let v = self.tl_view(pid);
        Some((r.left(), r.right(), v.t0, v.t1))
    }

    /// one frame of the timeline stages; Some(stage) moves the script on
    pub(super) fn ut_tl(&mut self, ctx: &egui::Context, stage: u32, el: f64, now: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        let _ = now;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {}", $secs, stage));
                        return Some(END_STAGE);
                    }
                    return None;
                }
            }};
        }
        macro_rules! settle {
            ($n:expr) => {{
                if frames < $n {
                    return None;
                }
            }};
        }
        let s = stage - TL_STAGE;
        match s {
            0 => {
                settle!(5);
                // the sidebar: the buttons beside PROJECTS never run into it (they used to cover it)
                let keys = ["projheading", "pbnew", "newproject"];
                let rs: Vec<Option<Rect>> = keys.iter().map(|k| probe_rect(k)).collect();
                let all = rs.iter().all(|r| r.is_some());
                let mut clash = vec![];
                for i in 0..keys.len() {
                    for j in i + 1..keys.len() {
                        if let (Some(a), Some(b)) = (rs[i], rs[j]) {
                            if a.intersects(b) {
                                clash.push(format!("{}/{}", keys[i], keys[j]));
                            }
                        }
                    }
                }
                self.ut_check("UI: sidebar: Playbook, + New and Clone sit beside the PROJECTS heading without covering it", all && clash.is_empty(), format!("{:?} {:?}", rs, clash));
                // the real project: the one whose log the earlier stages filled most
                let cfg = self.be.cfg.clone();
                let mut best: Option<(usize, String)> = None;
                for p in &self.pj.projects {
                    let pid = str_of(p, "id").to_string();
                    let n = lines_of(&cfg, &pid);
                    if best.as_ref().map(|b| n > b.0).unwrap_or(true) {
                        best = Some((n, pid));
                    }
                }
                let (n, real) = best.unwrap_or((0, String::new()));
                self.ut_check(&format!("UI: the earlier stages' project runs left a timeline log ({} lines)", n), n > 10, real.clone());
                self.set_tls("real", &real);
                self.select(&real);
                self.pj.tab = crate::ui::projui::Tab::Team;
                Some(stage + 1)
            }
            1 => {
                settle!(10);
                wait!(self.ut_click("tab:timeline", PointerButton::Primary), 5.0, "UI: the Timeline tab button");
                Some(stage + 1)
            }
            2 => {
                let real = self.tls("real");
                let built = self.tl_model(&real).map(|m| !m.lanes.is_empty()).unwrap_or(false);
                wait!(built && probe_rect("tl:lanes").is_some() && self.timeline_shown(), 10.0, "UI: the Timeline tab reads the project's log and draws its lanes");
                settle!(45);
                let m = self.tl_model(&real).unwrap();
                let roles: Vec<String> = m.lanes.iter().map(|l| format!("{}#{}", l.role, l.row)).collect();
                let kinds: Vec<String> = m.kind_counts.iter().map(|(k, n)| format!("{}={}", k.legend(), n)).collect();
                let ok = m.lanes.iter().any(|l| l.role == "architect") && !m.marks.is_empty() && !m.spans.is_empty() && probe_rect("tl:brush").is_some() && probe_rect("tl:play").is_some();
                self.ut_check("UI: a real run on the Timeline: architect and role lanes, bars and marks, the overview with its brush, the transport (composer hidden)", ok, format!("{:?} {:?}", roles, kinds));
                self.ut_shoot("timeline-real.png");
                Some(stage + 1)
            }
            3 => {
                // a sub-agent's mark: its popover links to the sub-agent's page
                let real = self.tls("real");
                let evs = self.tl_events(&real);
                let pick = evs.iter().find(|e| str_of(e, "sub").starts_with("sub-") && str_of(e, "r") != "merge queue" && e["ph"].is_null() && e["k"] != json!("end") && e["n"].as_u64().map(|n| probe_rect(&format!("tl:mark:{}", n)).is_some()).unwrap_or(false));
                wait!(pick.is_some(), 6.0, "UI: a sub-agent's mark is on the real timeline");
                let e = pick.unwrap().clone();
                self.set_tls("sub", str_of(&e, "sub"));
                self.set_tlx("subn", e["n"].as_u64().unwrap_or(0) as f64);
                self.ut_click(&format!("tl:mark:{}", e["n"]), PointerButton::Primary);
                Some(stage + 1)
            }
            4 => {
                let real = self.tls("real");
                let n = self.tlx("subn") as u64;
                let sel = self.tl_view(&real).sel;
                wait!(sel == Some(Sel::Mark(n)) && probe_rect("tl:pop").is_some() && probe_rect("tl:pop:sub").is_some(), 6.0, "UI: clicking a mark opens its popover with Open sub-agent page");
                settle!(10);
                self.ut_shoot("timeline-spot.png");
                self.ut_click("tl:pop:spot", PointerButton::Primary);
                Some(stage + 1)
            }
            5 => {
                let sub = self.tls("sub");
                let real = self.tls("real");
                let n = self.tlx("subn") as u64;
                let sid = self.find_sub(&sub).map(|x| str_of(&x.1, "sid").to_string()).unwrap_or_default();
                let lit = self.flash.as_ref().filter(|f| f.sid == sid && !f.scroll).map(|f| (f.uid, f.part));
                wait!(self.cur.as_deref() == Some(sub.as_str()) && lit.is_some(), 10.0, "UI: a mark's \"Show in the chat\" opens the page of that work and goes to the place");
                if frames == 8 {
                    self.ut_shoot("timeline-spot-chat.png");
                }
                settle!(12);
                let call = self.tl_events(&real).iter().find(|e| e["n"].as_u64() == Some(n)).map(|e| str_of(&e["d"], "toolId").to_string()).unwrap_or_default();
                let at = self.convs.get(&sid).and_then(|c| c.items.iter().find(|i| Some(i.uid) == lit.map(|l| l.0)).cloned());
                let right = at.is_some_and(|i| match (&i.kind, lit.and_then(|l| l.1)) {
                    (convo::Kind::Asst(p), Some(k)) => call.is_empty() || matches!(p.get(k), Some(convo::Part::Tool(t)) if t.id == call),
                    (convo::Kind::User(_), _) => call.is_empty(),
                    _ => false,
                });
                self.ut_check("UI: a mark's \"Show in the chat\" goes to the very call in the chat of that work", right, format!("{} {:?} {}", sub, lit, call));
                // a wide window for the rest (the mock's size), then two seeded runs
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1600.0, 940.0)));
                let real = self.tls("real");
                let fx = self.ut.as_ref().unwrap().fx.clone();
                let others: Vec<String> = self.pj.projects.iter().map(|p| str_of(p, "id").to_string()).filter(|p| *p != real).collect();
                let demo = fx.get(15).filter(|p| others.contains(p)).cloned().or_else(|| others.first().cloned()).unwrap_or_default();
                let perf = fx.get(13).filter(|p| others.contains(p) && **p != demo).cloned().or_else(|| others.iter().find(|p| **p != demo).cloned()).unwrap_or_default();
                let t = crate::util::now_ms();
                let a = self.be.tl_bulk(&demo, tl::demo_events(900, 140.0, t - 146_000, "run-demo"));
                let b = self.be.tl_bulk(&perf, tl::demo_events(12_000, 3000.0, t - 3_006_000, "run-perf"));
                self.ut_check("UI: (setup) a demo run (900 events) and a long run (12k events) written to two projects' logs", a == 900 && b == 12_000 && !demo.is_empty() && !perf.is_empty() && demo != perf, format!("{} {} {} {}", demo, a, perf, b));
                self.set_tls("demo", &demo);
                self.set_tls("perf", &perf);
                self.select(&demo);
                self.pj.tab = crate::ui::projui::Tab::Timeline;
                self.tl_load(&demo);
                Some(stage + 1)
            }
            6 => {
                let demo = self.tls("demo");
                let ok = self.tl_model(&demo).map(|m| m.marks.len() > 800).unwrap_or(false) && self.tl_view(&demo).run.is_none();
                wait!(ok && probe_rect("tl:lanes").is_some(), 10.0, "UI: the demo run is read and drawn");
                settle!(60);
                let m = self.tl_model(&demo).unwrap();
                let lanes: Vec<String> = m.lanes.iter().map(|l| if l.rows > 1 { format!("{} #{}", l.role, l.row + 1) } else { l.role.clone() }).collect();
                let want = ["architect", "dispatcher", "coder #1", "coder #2", "designer", "reviewer", "tester", "model server", "merge queue"];
                let rail = ["architect", "dispatcher", "coder", "designer", "reviewer", "tester"].iter().all(|r| probe_rect(&format!("tl:role:{}", r)).is_some());
                let kc = format!("{:?}", m.kind_counts);
                let all = tl::ALL_MARKS.iter().all(|k| m.kind_counts.get(k).copied().unwrap_or(0) > 0);
                self.ut_check("UI: the demo run's lanes: architect, dispatcher, two coder copies, designer, reviewer, tester, then model server and merge queue; the rail lists each role", lanes == want && rail, format!("{:?}", lanes));
                self.ut_check("UI: every mark kind of the legend appears in the demo run", all, kc);
                self.ut_shoot("timeline-overview.png");
                Some(stage + 1)
            }
            7 => {
                // resize the brush: its right handle 60% of the way to the left
                let demo = self.tls("demo");
                let (Some(hr), Some(br)) = (probe_rect("tl:brushR"), probe_rect("tl:brush")) else {
                    wait!(false, 3.0, "UI: the brush and its handles are drawn");
                    return None;
                };
                let v = self.tlv(&demo);
                let (g0, g1) = (v.g0, v.g1);
                self.set_tlx("w0", g1 - g0.max(0.0));
                self.ut_drag(hr.center(), hr.center() - egui::vec2(br.width() * 0.6, 0.0));
                Some(stage + 1)
            }
            8 => {
                settle!(20);
                let demo = self.tls("demo");
                let v = self.tlv(&demo);
                let w = v.g1 - v.g0.max(0.0);
                let w0 = self.tlx("w0");
                self.ut_check("UI: dragging the brush's right handle narrows the zoomed window", w < w0 * 0.55 && w > w0 * 0.25 && v.drag == crate::ui::tlview::Drag::None, format!("{:.1} -> {:.1}", w0, w));
                // move it: the brush's body 150 px to the right
                let br = probe_rect("tl:brush").unwrap_or(Rect::NOTHING);
                let ov = probe_rect("tl:ov").unwrap_or(Rect::NOTHING);
                let t_end = self.tl_model(&demo).map(|m| m.t_end).unwrap_or(1.0);
                let v = self.tlv(&demo);
                let (g0, g1) = (v.g0, v.g1);
                self.set_tlx("g0", g0);
                self.set_tlx("w1", g1 - g0);
                self.set_tlx("want", 150.0 / ((ov.width() - 24.0) as f64) * t_end);
                self.ut_drag(br.center(), br.center() + egui::vec2(150.0, 0.0));
                Some(stage + 1)
            }
            9 => {
                settle!(20);
                let demo = self.tls("demo");
                let v = self.tlv(&demo);
                let (dg, w) = (v.g0 - self.tlx("g0"), v.g1 - v.g0);
                let want = self.tlx("want");
                self.ut_check("UI: dragging the brush moves the window by the time under the pointer (width kept)", (dg - want).abs() < want * 0.12 && (w - self.tlx("w1")).abs() < self.tlx("w1") * 0.02, format!("moved {:.2} s, want {:.2} s; width {:.2} -> {:.2}", dg, want, self.tlx("w1"), w));
                // wheel: three notches over the lanes' middle zoom in around the pointer
                let Some((x0, x1, t0, t1)) = self.tl_axis(&demo) else { return Some(END_STAGE) };
                let lanes = probe_rect("tl:lanes").unwrap();
                let p = egui::pos2(x0 + (x1 - x0) * 0.35, lanes.center().y);
                let tc = t0 + ((p.x - x0) / (x1 - x0)) as f64 * (t1 - t0);
                self.set_tlx("tc", tc);
                self.set_tlx("px", p.x as f64);
                self.set_tlx("w2", t1 - t0);
                self.ut_wheel(p, 3.0);
                Some(stage + 1)
            }
            10 => {
                settle!(45);
                let demo = self.tls("demo");
                let Some((x0, x1, t0, t1)) = self.tl_axis(&demo) else { return Some(END_STAGE) };
                let px = self.tlx("px") as f32;
                let tc2 = t0 + ((px - x0) / (x1 - x0)) as f64 * (t1 - t0);
                let (w2, w) = (self.tlx("w2"), t1 - t0);
                let want = w2 / 1.25f64.powi(3);
                self.ut_check("UI: the mouse wheel zooms in smoothly around the pointer (the time under it stays put)", (w - want).abs() < want * 0.06 && (tc2 - self.tlx("tc")).abs() < w2 * 0.01, format!("width {:.2} -> {:.2} (want {:.2}); under the pointer {:.2} -> {:.2}", w2, w, want, self.tlx("tc"), tc2));
                // drag the lanes 200 px to the left: later times come in
                let lanes = probe_rect("tl:lanes").unwrap();
                self.set_tlx("g0", t0);
                self.set_tlx("want", 200.0 / (x1 - x0) as f64 * w);
                let a = egui::pos2(lanes.center().x + 100.0, lanes.top() + 6.0);
                self.ut_drag(a, a - egui::vec2(200.0, 0.0));
                Some(stage + 1)
            }
            11 => {
                settle!(20);
                let demo = self.tls("demo");
                let v = self.tlv(&demo);
                let dg = v.g0 - self.tlx("g0");
                let want = self.tlx("want");
                self.ut_check("UI: dragging the zoomed lanes pans them", (dg - want).abs() < want * 0.1, format!("{:.2} s, want {:.2} s", dg, want));
                wait!(self.ut_click("tl:fit", PointerButton::Primary), 4.0, "UI: Fit button");
                Some(stage + 1)
            }
            12 => {
                settle!(40);
                let demo = self.tls("demo");
                let t_end = self.tl_model(&demo).map(|m| m.t_end).unwrap_or(1.0);
                let v = self.tlv(&demo);
                self.ut_check("UI: Fit shows the whole run again", v.g0 <= 0.0 && v.g1 >= t_end, format!("{:.1}..{:.1} of {:.1}", v.g0, v.g1, t_end));
                wait!(self.ut_click("tl:role:tester", PointerButton::Primary), 4.0, "UI: the tester's filter in the rail");
                Some(stage + 1)
            }
            13 => {
                settle!(12);
                let demo = self.tls("demo");
                let evs = self.tl_events(&demo);
                let tester_marks = evs.iter().filter(|e| e["r"] == json!("tester")).filter(|e| e["n"].as_u64().map(|n| probe_rect(&format!("tl:mark:{}", n)).is_some()).unwrap_or(false)).count() + probe_rect("tl:lane:tester#0").map(|_| 1).unwrap_or(0);
                let others = probe_keys("tl:lane:").len();
                let hidden = self.tl_view(&demo).hidden.contains("tester");
                self.ut_check("UI: unticking a role hides its lane (and only that lane)", hidden && tester_marks == 0 && others == 8, format!("hidden {} tester marks {} coder marks {}", hidden, tester_marks, others));
                self.ut_click("tl:role:tester", PointerButton::Primary);
                Some(stage + 1)
            }
            14 => {
                settle!(12);
                let demo = self.tls("demo");
                let shown = !self.tl_view(&demo).hidden.contains("tester");
                self.ut_check("UI: ticking it again brings the lane back", shown, String::new());
                // the denied card: zoom to it (as the brush would) and click it
                let evs = self.tl_events(&demo);
                let Some(e) = evs.iter().find(|e| e["k"] == json!("deny")).cloned() else { return Some(END_STAGE) };
                let origin = self.tl_model(&demo).map(|m| m.origin).unwrap_or(0);
                let t = (e["at"].as_u64().unwrap_or(0) as f64 - origin as f64) / 1000.0;
                let v = self.tl_view(&demo);
                v.g0 = t - 9.0;
                v.g1 = t + 21.0;
                v.follow = false;
                self.set_tlx("deny", e["n"].as_u64().unwrap_or(0) as f64);
                Some(stage + 1)
            }
            15 => {
                settle!(45);
                let n = self.tlx("deny") as u64;
                wait!(self.ut_click(&format!("tl:mark:{}", n), PointerButton::Primary), 5.0, "UI: the denied card's mark is drawn");
                Some(stage + 1)
            }
            16 => {
                let demo = self.tls("demo");
                let n = self.tlx("deny") as u64;
                let sel = self.tl_view(&demo).sel;
                wait!(sel == Some(Sel::Mark(n)) && probe_rect("tl:pop").is_some(), 5.0, "UI: clicking the denied mark opens its popover");
                settle!(15);
                let pop = probe_rect("tl:pop").unwrap();
                let mk = probe_rect(&format!("tl:mark:{}", n)).unwrap_or(Rect::NOTHING);
                let anchored = pop.left() <= mk.center().x && pop.right() >= mk.center().x && ((pop.top() - mk.bottom()).abs() < 40.0 || (mk.top() - pop.bottom()).abs() < 40.0);
                let links = probe_rect("tl:pop:sub").is_some() && probe_rect("tl:pop:board").is_some();
                self.ut_check("UI: the popover sits by its mark (arrow to it) with the sub-agent and board task links", anchored && links, format!("pop {:?} mark {:?}", pop, mk));
                self.ut_shoot("timeline-popover.png");
                Some(stage + 1)
            }
            17 => {
                settle!(5);
                wait!(self.ut_click("tl:pop:board", PointerButton::Primary), 4.0, "UI: the popover's Board task link");
                Some(stage + 1)
            }
            18 => {
                wait!(self.pj.tab == crate::ui::projui::Tab::Board && self.pj.board_sel.as_deref() == Some("t-2"), 5.0, "UI: the Board task link opens the board on that task's card");
                settle!(10);
                self.ut_check("UI: the popover's Board task link opens the board with the task's card", true, String::new());
                wait!(self.ut_click("tab:timeline", PointerButton::Primary), 4.0, "UI: back to the Timeline tab");
                Some(stage + 1)
            }
            19 => {
                wait!(self.timeline_shown() && probe_rect("tl:pop:sub").is_some(), 6.0, "UI: the selected mark's popover is still open after coming back");
                settle!(10);
                self.ut_click("tl:pop:sub", PointerButton::Primary);
                Some(stage + 1)
            }
            20 => {
                wait!(self.cur.as_deref() == Some("sub-c000000002"), 5.0, "UI: Open sub-agent page from the denied mark");
                self.ut_check("UI: Open sub-agent page from the denied mark goes to the coder that asked", true, String::new());
                let demo = self.tls("demo");
                self.select(&demo);
                self.pj.tab = crate::ui::projui::Tab::Timeline;
                Some(stage + 1)
            }
            21 => {
                settle!(30);
                wait!(self.ut_click("tl:start", PointerButton::Primary), 4.0, "UI: the to-start button");
                self.ut_click("tl:speed:4", PointerButton::Primary);
                self.ut_click("tl:play", PointerButton::Primary);
                self.set_tlx("p0", f64::NAN);
                Some(stage + 1)
            }
            22 => {
                let demo = self.tls("demo");
                let (playing, speed, pt) = {
                    let v = self.tl_view(&demo);
                    (v.playing, v.speed, v.play_t)
                };
                wait!(playing && speed == 4.0, 5.0, "UI: Play at 4x starts the replay");
                let wall = crate::util::now_ms() as f64 / 1000.0;
                if self.tlx("p0").is_nan() {
                    self.set_tlx("p0", pt);
                    self.set_tlx("w0", wall);
                    return None;
                }
                if wall - self.tlx("w0") < 2.0 {
                    return None;
                }
                let r = (pt - self.tlx("p0")) / (wall - self.tlx("w0"));
                self.ut_check(&format!("UI: replay at 4x moves the playhead 4 s of the run per second ({:.2}x measured)", r), r > 3.4 && r < 4.6, String::new());
                self.ut_shoot("timeline-replay.png");
                Some(stage + 1)
            }
            23 => {
                // (writing the picture can hold a frame for so long that press and release no longer count as a click: 0.8 s in
                // egui. So it is clicked again, by the clock, until it holds)
                let demo = self.tls("demo");
                let now = crate::util::now_ms() as f64 / 1000.0;
                if self.tl_view(&demo).speed != 8.0 && (self.tlx("c8").is_nan() || now - self.tlx("c8") > 1.5) {
                    self.set_tlx("c8", now);
                    self.ut_click("tl:speed:8", PointerButton::Primary);
                    self.set_tlx("p0", f64::NAN);
                }
                let (playing, speed, pt) = {
                    let v = self.tl_view(&demo);
                    (v.playing, v.speed, v.play_t)
                };
                wait!(speed == 8.0, 5.0, "UI: the 8x chip");
                let wall = crate::util::now_ms() as f64 / 1000.0;
                if self.tlx("p0").is_nan() {
                    self.set_tlx("p0", pt);
                    self.set_tlx("w0", wall);
                    return None;
                }
                if wall - self.tlx("w0") < 1.5 {
                    return None;
                }
                let r = (pt - self.tlx("p0")) / (wall - self.tlx("w0"));
                self.ut_check(&format!("UI: replay at 8x ({:.2}x measured)", r), playing && r > 6.8 && r < 9.2, String::new());
                self.ut_click("tl:play", PointerButton::Primary);
                Some(stage + 1)
            }
            24 => {
                let demo = self.tls("demo");
                let playing = self.tl_view(&demo).playing;
                wait!(!playing, 4.0, "UI: Pause stops the replay");
                let ghost = {
                    let t_end = self.tl_model(&demo).map(|m| m.t_end).unwrap_or(0.0);
                    self.tl_view(&demo).play_t < t_end
                };
                self.ut_check("UI: Pause holds the playhead inside the run (marks after it are drawn faded)", ghost, String::new());
                wait!(self.ut_click("tl:dock", PointerButton::Primary), 4.0, "UI: the Dock details toggle");
                Some(stage + 1)
            }
            25 => {
                settle!(30);
                let file = self.be.cfg.state_dir.join("timeline-ui.json");
                let saved = crate::util::read_json(&file).map(|v| v["dock"] == json!(true)).unwrap_or(false);
                wait!(self.pj.tl.dock && probe_rect("tl:inspector").is_some(), 5.0, "UI: Dock details shows the inspector on a wide window");
                self.ut_check("UI: on a wide window Dock details shows the clicked mark in a docked inspector (the setting is kept)", saved && probe_rect("tl:pop").is_none() && probe_rect("tl:pop:sub").is_some(), file.display().to_string());
                self.ut_shoot("timeline-docked.png");
                Some(stage + 1)
            }
            26 => {
                settle!(3);
                wait!(self.ut_click("tl:dock", PointerButton::Primary), 4.0, "UI: Dock details off");
                // back to the denied mark (the replay moved the window): its popover comes back
                let demo = self.tls("demo");
                let n = self.tlx("deny") as u64;
                let origin = self.tl_model(&demo).map(|m| m.origin).unwrap_or(0);
                let at = self.tl_events(&demo).iter().find(|e| e["n"].as_u64() == Some(n)).and_then(|e| e["at"].as_u64()).unwrap_or(0);
                let t = (at as f64 - origin as f64) / 1000.0;
                let v = self.tl_view(&demo);
                v.g0 = t - 9.0;
                v.g1 = t + 21.0;
                Some(stage + 1)
            }
            27 => {
                settle!(15);
                wait!(!self.pj.tl.dock && probe_rect("tl:inspector").is_none() && probe_rect("tl:pop").is_some(), 5.0, "UI: Dock details off brings the popover back");
                self.ut_check("UI: Dock details off: the popover again", true, String::new());
                // the long run
                let perf = self.tls("perf");
                self.select(&perf);
                self.pj.tab = crate::ui::projui::Tab::Timeline;
                self.tl_load(&perf);
                Some(stage + 1)
            }
            28 => {
                let perf = self.tls("perf");
                let ok = self.tl_model(&perf).map(|m| m.marks.len() > 11_000).unwrap_or(false);
                wait!(ok && probe_rect("tl:lanes").is_some(), 15.0, "UI: the 12k-event run is read and drawn");
                settle!(40);
                // a busy stretch for the frame clock: zoom in and out at the pointer, pan, brush, fit
                self.pj.tl.perf = Default::default();
                let lanes = probe_rect("tl:lanes").unwrap();
                let c = lanes.center();
                for k in 0..4 {
                    self.ut_wheel(c + egui::vec2(-80.0 + 40.0 * k as f32, 0.0), 2.0);
                    for _ in 0..6 {
                        self.inject.push_back((vec![], None));
                    }
                }
                self.ut_drag(egui::pos2(c.x + 150.0, lanes.top() + 6.0), egui::pos2(c.x - 150.0, lanes.top() + 6.0));
                for _ in 0..4 {
                    self.ut_wheel(c, -3.0);
                    for _ in 0..6 {
                        self.inject.push_back((vec![], None));
                    }
                }
                if let Some(br) = probe_rect("tl:brushL") {
                    self.ut_drag(br.center(), br.center() + egui::vec2(120.0, 0.0));
                }
                for _ in 0..20 {
                    self.inject.push_back((vec![], None));
                }
                Some(stage + 1)
            }
            29 => {
                settle!(30);
                let perf = self.tls("perf");
                let (mean, p95, max) = self.pj.tl.perf.stats();
                let n = self.pj.tl.perf.frames.len();
                let prims = self.pj.tl.perf.max_prims;
                let (load, build) = self.pj.tl.logs.get(&perf).map(|l| (l.load_ms, l.build_ms)).unwrap_or((0.0, 0.0));
                let marks = self.tl_model(&perf).map(|m| m.marks.len()).unwrap_or(0);
                println!("timeline 12k in the window: {} frames, layout+paint mean {:.2} ms, p95 {:.2} ms, max {:.2} ms; at most {} shapes a frame; read {:.0} ms, build {:.0} ms ({} marks)", n, mean, p95, max, prims, load, build, marks);
                self.ut_check(&format!("UI: 12k events: zoom, pan and brush at {:.1} ms p95 a frame for the timeline (budget 8 ms; mean {:.1}, max {:.1}, {} frames)", p95, mean, max, n), n >= 40 && p95 < 8.0, String::new());
                self.ut_check(&format!("UI: 12k events: level of detail keeps a frame to {} shapes at most (budget 6000)", prims), prims > 0 && prims < 6000, String::new());
                self.ut_check(&format!("UI: 12k events: read {:.0} ms and built {:.0} ms (budget 600 / 250)", load, build), load < 600.0 && build < 250.0, String::new());
                self.ut_shoot("timeline-10k.png");
                Some(stage + 1)
            }
            30 => {
                // live-following: a new line on the demo run, the Live chip, the playhead keeps up with the clock
                let demo = self.tls("demo");
                self.select(&demo);
                self.pj.tab = crate::ui::projui::Tab::Timeline;
                let st = json!({"a": "run-demo", "r": "architect", "m": "claude/claude-opus-5-5", "p": "claude", "run": "run-demo"});
                self.be.tl(&demo, tl::bar(&st, "work", "b", "live-1", ""));
                Some(stage + 1)
            }
            31 => {
                let demo = self.tls("demo");
                let live = self.tl_model(&demo).map(|m| m.live).unwrap_or(false);
                wait!(live && probe_rect("tl:live").is_some(), 6.0, "UI: a new line makes the run live (the Live chip)");
                settle!(10);
                self.ut_click("tl:live", PointerButton::Primary);
                self.set_tlx("p0", f64::NAN);
                Some(stage + 1)
            }
            32 => {
                let demo = self.tls("demo");
                let (follow, pt, g1) = {
                    let v = self.tl_view(&demo);
                    (v.follow, v.play_t, v.g1)
                };
                wait!(follow, 5.0, "UI: Live follows the run");
                let wall = crate::util::now_ms() as f64 / 1000.0;
                if self.tlx("p0").is_nan() {
                    self.set_tlx("p0", pt);
                    self.set_tlx("w0", wall);
                    return None;
                }
                if wall - self.tlx("w0") < 1.5 {
                    return None;
                }
                let r = (pt - self.tlx("p0")) / (wall - self.tlx("w0"));
                self.ut_check(&format!("UI: live-following keeps the playhead at now and the window on it ({:.2} s per s)", r), r > 0.8 && r < 1.2 && g1 >= pt, String::new());
                self.ut_shoot("timeline-live.png");
                let st = json!({"a": "run-demo", "r": "architect", "m": "claude/claude-opus-5-5", "p": "claude", "run": "run-demo"});
                self.be.tl(&demo, tl::bar(&st, "work", "e", "live-1", ""));
                let _ = Mk::Tool;
                Some(NODE_STAGE)
            }
            _ => Some(END_STAGE),
        }
    }
}
