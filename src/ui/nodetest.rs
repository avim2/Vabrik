// UI test stages of multi-PC nodes (nodesui.rs, nodes.rs) against node B, a second Vabrik process on 127.0.0.1 started
// by ui_test(): the My PCs page (listening off by default, Listen on loopback, a pairing code shown, pairing with B by
// typing B's code), B's advertised models, a project set to "My PCs" with a coder on B, B's approval card on this PC, the
// work in the merge queue, the egress log, the timeline lane tagged with B, substitutes while B is away, a private folder
// locked to this PC, and Remove. A child module of uitest.rs (its helpers and the script's state).
use super::*;
use crate::ui::projui::Tab;

// (this run's own, so that several can go at the same time)
fn b_addr() -> &'static str {
    static A: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| format!("127.0.0.1:{}", crate::selftest::port(47641)));
    &A
}
fn a_port() -> &'static str {
    static A: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| crate::selftest::port(47642).to_string());
    &A
}
fn r_addr() -> &'static str {
    static A: std::sync::LazyLock<String> = std::sync::LazyLock::new(|| format!("127.0.0.1:{}", crate::selftest::port(47655)));
    &A
}
/// the relay program this test runs
static RELAY: Mutex<Option<std::process::Child>> = Mutex::new(None);
/// "the node stages are through" (END_STAGE ends the whole script)
pub(super) const NODE_END: u32 = NODE_STAGE + 39;

impl App {
    fn nd(&self, k: &str) -> String {
        self.ut.as_ref().unwrap().tls.get(&format!("nd:{}", k)).cloned().unwrap_or_default()
    }
    fn set_nd(&mut self, k: &str, v: &str) {
        self.ut.as_mut().unwrap().tls.insert(format!("nd:{}", k), v.to_string());
    }
    fn node_b(&self, cmd: &str, t: &str) -> Option<Value> {
        let n = self.ut.as_ref().unwrap().node.clone()?;
        let mut g = n.lock().unwrap();
        g.as_mut().and_then(|h| h.ask(cmd, t))
    }
    fn nview(&self) -> Value {
        self.pj.nodes.view.clone().unwrap_or(json!({}))
    }
    /// a backend call off the UI thread; its result lands in the script's slot
    fn nd_spawn(&mut self, f: impl FnOnce(&crate::core::Backend) -> Value + Send + 'static) {
        let slot = Arc::new(Mutex::new(None));
        self.ut.as_mut().unwrap().nrun = Some(slot.clone());
        let be = self.be.clone();
        std::thread::spawn(move || {
            let v = f(&be);
            *slot.lock().unwrap() = Some(v);
        });
    }
    fn nd_result(&self) -> Option<Value> {
        self.ut.as_ref().unwrap().nrun.as_ref().and_then(|s| s.lock().unwrap().clone())
    }

    /// stop the relay this test started, leave the page
    fn relay_done(&mut self) -> Option<u32> {
        if let Some(mut c) = RELAY.lock().unwrap().take() {
            let _ = c.kill();
            let _ = c.wait();
        }
        self.pj.nodes.open = false;
        Some(NODE_END)
    }

    /// one frame of the node stages; Some(stage) moves the script on
    pub(super) fn ut_nodes(&mut self, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        self.ut_check($name, false, format!("timed out after {} s at stage {}: {:?}, switch {:?}", $secs, stage, self.pj.nodes.msg, probe_rect("nodeslisten")));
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
        if self.ut.as_ref().unwrap().node.is_none() {
            self.ut_check("UI: node B (a second Vabrik process) is running for the node stages", false, String::new());
            return Some(END_STAGE);
        }
        let pid = self.nd("pid");
        let s = stage - NODE_STAGE;
        match s {
            0 => {
                settle!(5);
                wait!(self.ut_click("set:devices", PointerButton::Primary), 5.0, "UI: Phone and PCs is a page of Settings");
                Some(stage + 1)
            }
            1 => {
                // (the fingerprint stands under "More options", at the end of the page)
                if self.nd("fp").is_empty() {
                    wait!(self.pj.nodes.view.is_some() && ut_still("nodesmyfp"), 10.0, "UI: the My PCs page loads");
                    let v = self.nview();
                    self.ut_check("UI: My PCs: not listening by default, this PC's key fingerprint shown", v["listen"]["on"] == json!(false) && probe_rect("nodesmyfp").is_some() && str_of(&v["me"], "fp").len() == 39, v["listen"].to_string());
                    self.set_nd("fp", "1");
                }
                wait!(ut_still("nodeslisten"), 10.0, "UI: My PCs: the switch that lets devices connect");
                self.pj.nodes.bind = "127.0.0.1".into();
                self.pj.nodes.port = a_port().into();
                // (as if Windows' firewall had a rule against this program)
                self.pj.nodes.stopped = (self.now() + 1e6, true);
                self.ut_click("nodeslisten", PointerButton::Primary);
                Some(stage + 1)
            }
            2 => {
                wait!(self.nview()["listen"]["on"] == json!(true) && probe_rect("nodesaddr").is_some(), 10.0, "UI: Listen on 127.0.0.1");
                wait!(probe_rect("nodesfire").is_some() && probe_rect("nodesfirelist").is_some(), 5.0, "UI: My PCs says when Windows' firewall stops Vabrik, with the way to its list");
                settle!(20);
                self.ut_shoot("nodes-firewall.png");
                self.ut_check("UI: My PCs: Listen shows the address it listens on (loopback only here)", self.nview()["listen"]["addr"] == json!(format!("127.0.0.1:{}", a_port())), self.nview()["listen"].to_string());
                self.ut_click("nodesshowcode:node", PointerButton::Primary);
                Some(stage + 1)
            }
            3 => {
                wait!(probe_rect("nodescode").is_some() && probe_rect("nodespaircode").is_some(), 10.0, "UI: Show a code for a PC that shares models");
                wait!(ut_still("nodespaircode"), 10.0, "UI: My PCs: the field for the other PC's code");
                self.ut_check("UI: My PCs: the code shown says who it is for", self.nview()["code"]["for"] == json!("node"), self.nview()["code"]["for"].to_string());
                let code = self.node_b("code", "code").map(|v| str_of(&v, "code").to_string()).unwrap_or_default();
                self.set_nd("bcode", &code);
                self.pj.nodes.pair_addr = b_addr().into();
                self.ut_click("nodespaircode", PointerButton::Primary);
                self.ut_text(&code);
                Some(stage + 1)
            }
            4 => {
                self.pj.nodes.stopped.1 = false;
                settle!(10);
                let code = self.nd("bcode");
                wait!(self.pj.nodes.pair_code == code && !code.is_empty(), 5.0, "UI: B's code typed into the pairing field");
                self.ut_click("nodespair", PointerButton::Primary);
                Some(stage + 1)
            }
            5 => {
                let msg = self.pj.nodes.msg.clone().map(|m| m.0).unwrap_or_default();
                wait!(msg.contains("Paired with Node B") && probe_rect("nodespeer:0").is_some(), 20.0, "UI: pairing with node B");
                settle!(20);
                let bfp = self.node_b("info", "info").map(|v| str_of(&v["info"], "fp").to_string()).unwrap_or_default();
                let bpeers = self.node_b("peers", "peers").map(|v| v["list"].clone()).unwrap_or(json!([]));
                let my = str_of(&self.nview()["me"], "fp").to_string();
                self.ut_check(
                    "UI: typing B's code pairs the two PCs; the message names B's fingerprint, and B pinned this PC's",
                    msg.contains(&bfp) && !bfp.is_empty() && bpeers.as_array().map(|a| a.iter().any(|p| p["fp"] == json!(my))).unwrap_or(false),
                    format!("{} | {} | {}", msg, bfp, bpeers),
                );
                self.ut_shoot("nodes-pair.png");
                Some(stage + 1)
            }
            6 => {
                wait!(ut_still("nodesrefresh") && self.ut_click("nodesrefresh", PointerButton::Primary), 10.0, "UI: Check now");
                Some(stage + 1)
            }
            7 => {
                let v = self.nview();
                let p = v["peers"][0].clone();
                wait!(p["online"] == json!(true) && p["info"]["cards"].as_array().map(|a| !a.is_empty()).unwrap_or(false), 15.0, "UI: B's advertisement");
                settle!(30);
                let k = p["info"]["cards"][0].clone();
                let nm = self.pj.catalogue.iter().find(|m| m["provider"] == json!("node")).cloned().unwrap_or(json!({}));
                self.ut_check(
                    "UI: My PCs shows B online with its model cards (size, ctx, tok/s), load and cloud CLIs by name; the model list has \"Node B · <model>\"",
                    k["ctx"].is_u64() && p["info"]["load"].is_object() && p["info"]["cloud"].is_array() && str_of(&nm, "label").starts_with("Node B \u{b7} "),
                    format!("{} | {}", p["info"], nm),
                );
                self.ut_shoot("nodes-peers.png");
                Some(stage + 1)
            }
            8 => {
                let local = json!({"provider": "local", "id": "fake-endpoint"});
                let dir = self.ut.as_ref().unwrap().proj3.clone();
                let r = self.be.project_create("Node project", &dir, &local, None);
                let Ok(p) = r else {
                    self.ut_check("UI: (setup) node project", false, format!("{:?}", r));
                    return Some(END_STAGE);
                };
                let id = str_of(&p, "id").to_string();
                self.set_nd("pid", &id);
                // the node stages answer every card themselves
                let _ = self.be.set_settings(Some("ask"), None);
                self.select(&id);
                self.pj.tab = Tab::Rules;
                Some(stage + 1)
            }
            9 => {
                wait!(self.proj(&pid).is_some() && ut_still("reach:pcs"), 10.0, "UI: Permissions: which PCs and companies may see the project");
                settle!(10);
                self.ut_click("reach:pcs", PointerButton::Primary);
                Some(stage + 1)
            }
            10 => {
                let p = self.proj(&pid).cloned().unwrap_or(json!({}));
                wait!(p["boundary"]["reach"] == json!("my-pcs") && !self.pj.busy.contains(&pid), 10.0, "UI: My PCs boundary saved");
                let nm = self.pj.catalogue.iter().find(|m| m["provider"] == json!("node")).cloned().unwrap_or(json!({}));
                let role = json!([{"name": "coder", "model": {"provider": "node", "id": nm["id"]}, "maxCopies": 1, "permission": "write", "job": "writes code on Node B"}]);
                let r = self.be.project_set_roster(&pid, role.as_array().unwrap());
                self.ut_check("UI: with \"My PCs\" the roster takes a model on Node B", r.is_ok(), format!("{:?}", r.err()));
                self.pj.tab = Tab::Team;
                Some(stage + 1)
            }
            11 => {
                let p = self.proj(&pid).cloned().unwrap_or(json!({}));
                if frames % 20 == 5 {
                    scroll_to("subst:0", egui::Align::Center);
                }
                let why = format!("UI: the roster shows the role on Node B [nodeRoles={} subst={} chip={} tab={} cur={:?} roster={}]", p["nodeRoles"], probe_rect("subst:0").is_some(), probe_rect("reachchip").is_some(), self.pj.tab == Tab::Team, self.cur, p["roster"]);
                // the "my PCs" chip sits in the header (checked before the page scrolls down to the role)
                if probe_rect("reachchip").is_some() && self.nd("chip").is_empty() {
                    self.set_nd("chip", "1");
                }
                wait!(p["nodeRoles"] == json!(true) && probe_rect("subst:0").is_some() && !self.nd("chip").is_empty(), 10.0, &why);
                settle!(30);
                self.ut_check("UI: Team tab: \"my PCs\" chip, the coder on Node B, and its \"when unavailable\" choice (suggest only)", p["substitutes"].is_null(), String::new());
                self.ut_shoot("nodes-roster.png");
                Some(stage + 1)
            }
            12 => {
                let p2 = pid.clone();
                self.nd_spawn(move |be| {
                    let sid = be.project_session_new(&p2).map(|s| str_of(&s, "id").to_string()).unwrap_or_default();
                    let r = be.run_tool(&p2, &sid, &json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 make the third file"}));
                    json!({"sid": sid, "r": r})
                });
                Some(stage + 1)
            }
            13 => {
                let sub = self.proj(&pid).and_then(|p| p["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!("coder") && s["sid"].is_string() && matches!(s["status"].as_str(), Some("working") | Some("waiting"))).cloned()));
                let why = format!(
                    "UI: the remote coder waits for an approval [subs={} result={}]",
                    self.be.project_get(&pid).map(|p| p["subs"].as_array().map(|a| a.iter().map(|s| format!("{}:{}:{}", str_of(s, "status"), str_of(s, "error").chars().take(160).collect::<String>(), s["approvals"])).collect::<Vec<_>>().join(" | ")).unwrap_or_default()).unwrap_or_default(),
                    self.nd_result().map(|v| v.to_string().chars().take(400).collect::<String>()).unwrap_or_default()
                );
                wait!(sub.is_some(), 90.0, &why);
                let id = str_of(sub.as_ref().unwrap(), "id").to_string();
                self.set_nd("sub", &id);
                self.select(&id);
                Some(stage + 1)
            }
            14 => {
                let ssid = self.proj(&pid).and_then(|p| p["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(self.nd("sub"))).map(|s| str_of(s, "sid").to_string()))).unwrap_or_default();
                let req = self.convs.get(&ssid).and_then(|c| {
                    c.items.iter().rev().find_map(|i| match &i.kind {
                        convo::Kind::Approval(a) if a.answer.is_none() && a.node.is_some() => Some((a.req_id.clone(), a.node.clone().unwrap_or_default(), a.cwd.clone())),
                        _ => None,
                    })
                });
                let why = {
                    let sub = self.nd("sub");
                    let s = self.proj(&pid).and_then(|p| p["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).cloned())).unwrap_or(json!({}));
                    let sid = str_of(&s, "sid").to_string();
                    let conv = self.convs.get(&sid).map(|c| format!("items={} appr={}", c.items.len(), c.items.iter().filter(|i| matches!(i.kind, convo::Kind::Approval(_))).count()));
                    let loaded = self.pj.subs.get(&sub).map(|r| format!("{:?}", r.as_ref().map(|x| x.as_ref().map(|_| "ok").map_err(|e| e.chars().take(200).collect::<String>()))));
                    let rows: Vec<String> = self.sessions.iter().flat_map(|r| r["subs"].as_array().cloned().unwrap_or_default()).filter(|x| x["id"] == json!(sub)).map(|x| format!("{} {}", x["status"], x["approvals"])).collect();
                    format!("UI: B's approval card on this PC [cur={:?} sid={} status={} conv={:?} loaded={:?} rows={:?}]", self.cur, sid, s["status"], conv, loaded, rows)
                };
                wait!(req.as_ref().map(|r| probe_rect(&format!("approvalnode:{}", r.0)).is_some() && probe_rect(&format!("allow:{}", r.0)).is_some()).unwrap_or(false), 120.0, &why);
                let (rq, node, cwd) = req.unwrap();
                settle!(30);
                self.ut_check(
                    "UI: B's write card is shown on the PC that owns the project, tagged \"runs on Node B\", with this PC's worktree path",
                    node == "Node B" && cwd.starts_with(&*self.be.cfg.state_dir.to_string_lossy()),
                    format!("{} {}", node, cwd),
                );
                self.set_nd("req", &rq);
                scroll_to(&format!("approvalnode:{}", rq), egui::Align::Center);
                self.ut_shoot("nodes-approval.png");
                Some(stage + 1)
            }
            15 => {
                settle!(5);
                let rq = self.nd("req");
                wait!(ut_still(&format!("allow:{}", rq)) && self.ut_click(&format!("allow:{}", rq), PointerButton::Primary), 10.0, "UI: Allow on B's card");
                Some(stage + 1)
            }
            16 => {
                wait!(self.nd_result().is_some(), 120.0, "UI: the remote coder finishes");
                let res = self.nd_result().unwrap();
                self.set_nd("sid", str_of(&res, "sid"));
                let sub = self.nd("sub");
                let p = self.be.project_get(&pid).unwrap_or(json!({}));
                let s = p["subs"].as_array().and_then(|a| a.iter().find(|s| s["id"] == json!(sub)).cloned()).unwrap_or(json!({}));
                let queued = p["queue"]["items"].as_array().map(|a| a.iter().any(|i| i["sub"] == json!(sub))).unwrap_or(false);
                self.ut_check(
                    "UI: the remote coder's work came back as a branch on this PC and joined the merge queue",
                    s["status"] == json!("done") && s["node"]["name"] == json!("Node B") && str_of(&s["worktree"], "branch") == format!("od/{}", sub) && queued,
                    format!("{} {} {}", s["status"], s["worktree"], str_of(&res["r"], "text").chars().take(200).collect::<String>()),
                );
                self.select(&pid);
                self.pj.tab = Tab::Queue;
                Some(stage + 1)
            }
            17 => {
                settle!(40);
                self.ut_shoot("nodes-queue.png");
                self.pj.tab = Tab::Egress;
                Some(stage + 1)
            }
            18 => {
                settle!(40);
                let sub = self.nd("sub");
                let eg: Vec<Value> = self.proj(&pid).and_then(|p| p["egress"].as_array().cloned()).unwrap_or_default().into_iter().filter(|e| e["provider"] == json!("node") && e["sub"] == json!(sub)).collect();
                let kinds: Vec<String> = eg.iter().map(|e| str_of(e, "kind").to_string()).collect();
                self.ut_check("UI: Egress tab lists what went to Node B (files, rules, prompt)", ["files", "instructions", "prompt"].iter().all(|k| kinds.iter().any(|x| x == k)), format!("{:?}", kinds));
                self.ut_shoot("nodes-egress.png");
                Some(stage + 1)
            }
            19 => {
                settle!(5);
                wait!(self.ut_click("tab:timeline", PointerButton::Primary), 5.0, "UI: the Timeline tab button (node project)");
                Some(stage + 1)
            }
            20 => {
                let lanes: Vec<String> = self.pj.tl.logs.get(&pid).and_then(|l| l.model.as_ref()).map(|m| m.lanes.iter().map(|l| l.role.clone()).collect()).unwrap_or_default();
                wait!(lanes.iter().any(|r| r == "coder @ Node B") && probe_rect("tl:lanes").is_some(), 15.0, "UI: the timeline lane tagged with Node B");
                settle!(45);
                self.ut_check("UI: Timeline: the remote coder has its own lane, tagged \"coder @ Node B\"", true, format!("{:?}", lanes));
                self.ut_shoot("nodes-timeline.png");
                self.pj.tab = Tab::Team;
                Some(stage + 1)
            }
            21 => {
                let _ = self.node_b("unlisten", "unlistened");
                let (p2, s2) = (pid.clone(), self.nd("sid"));
                self.nd_spawn(move |be| be.run_tool(&p2, &s2, &json!({"tool": "delegate", "role": "coder", "task": "TOOLWRITE3 while Node B is away"})));
                Some(stage + 1)
            }
            22 => {
                wait!(self.nd_result().is_some(), 60.0, "UI: a delegate while Node B is away returns");
                let r = self.nd_result().unwrap();
                let txt = str_of(&r, "text").to_string();
                self.ut_check("UI: Node B away: the result suggests ranked substitutes and switches nothing", txt.contains("Suggested substitute") && txt.contains("does not switch on its own"), txt.chars().take(300).collect::<String>());
                self.pj.tab = Tab::Team;
                Some(stage + 1)
            }
            23 => {
                if frames % 20 == 5 {
                    scroll_to("substuse:0:0", egui::Align::Center);
                }
                wait!(probe_rect("substlist:0").is_some() && probe_rect("substuse:0:0").is_some(), 10.0, "UI: the Team tab lists the suggested substitutes");
                settle!(40);
                self.ut_shoot("nodes-substitute.png");
                self.ut_click("substuse:0:0", PointerButton::Primary);
                Some(stage + 1)
            }
            24 => {
                let p = self.proj(&pid).cloned().unwrap_or(json!({}));
                let rule = p["substitutes"].as_array().and_then(|a| a.iter().find(|x| x["role"] == json!("coder")).cloned());
                wait!(rule.is_some(), 10.0, "UI: Use when unavailable saves a substitute rule");
                let rule = rule.unwrap();
                let last = p["subs"].as_array().and_then(|a| a.iter().rev().find(|s| s["role"] == json!("coder")).cloned()).unwrap_or(json!({}));
                self.ut_check(
                    "UI: the owner's click makes the substitute rule (by the owner); the run that found B away stayed on B",
                    rule["by"] == json!("owner") && rule["use"]["provider"] == json!("local") && last["model"]["provider"] == json!("node") && last["status"] != json!("done"),
                    format!("{} {}", rule, last["model"]),
                );
                let _ = self.node_b("listen", "listening");
                let dir = self.ut.as_ref().unwrap().private3.clone();
                let r = self.be.project_create("Private node test", &dir, &json!({"provider": "local", "id": "fake-endpoint"}), None);
                let id = r.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
                self.set_nd("bpid", &id);
                self.select(&id);
                self.pj.tab = Tab::Rules;
                Some(stage + 1)
            }
            25 => {
                let bp = self.nd("bpid");
                wait!(ut_still("reachlock"), 10.0, "UI: a private folder's Permissions");
                settle!(30);
                let p = self.proj(&bp).cloned().unwrap_or(json!({}));
                let r = self.be.project_update(&bp, &json!({"boundary": {"mode": "local-only", "reach": "my-pcs"}}));
                self.ut_check(
                    "UI: a private-folder project is \"this PC only\", locked, with the reason; My PCs is refused",
                    str_of(&p, "reachLock").contains(crate::policies::LOCK_REASON) && r.as_ref().err().map(|e| e.contains("nodeprog is set to stay on this PC")).unwrap_or(false),
                    format!("{} {:?}", p["reachLock"], r.err()),
                );
                self.ut_shoot("nodes-private.png");
                Some(stage + 1)
            }
            26 => {
                wait!(self.ut_click("set:devices", PointerButton::Primary), 5.0, "UI: back to My PCs");
                Some(stage + 1)
            }
            27 => {
                if frames % 20 == 5 {
                    scroll_to("nodesremove:0", egui::Align::Center);
                }
                // (the button is grey while the page is still being read)
                wait!(!self.pj.nodes.busy && frames >= 10 && ut_still("nodesremove:0"), 10.0, "UI: Remove on the paired PC");
                self.ut_click("nodesremove:0", PointerButton::Primary);
                Some(stage + 1)
            }
            28 => {
                // (it asks first)
                if frames % 20 == 10 && self.confirm.is_some() {
                    self.ut_click("confirm:sure", PointerButton::Primary);
                }
                wait!(self.nview()["peers"].as_array().map(|a| a.is_empty()).unwrap_or(false), 15.0, "UI: Remove");
                // this PC drops the pairing first and then tells the other one: that takes a moment
                if frames % 15 != 10 {
                    return None;
                }
                let bpeers = self.node_b("peers", "peers").map(|v| v["list"].clone()).unwrap_or(json!(["?"]));
                if frames < 600 && bpeers.as_array().is_none_or(|a| !a.is_empty()) {
                    return None;
                }
                let cat = self.be.catalogue().iter().any(|m| m["provider"] == json!("node"));
                self.ut_check("UI: Remove revokes the pairing on both PCs and B's models leave the model list", bpeers.as_array().map(|a| a.is_empty()).unwrap_or(false) && !cat, bpeers.to_string());
                Some(stage + 1)
            }
            29 => {
                // (the button is above what was removed: out of view at first, and grey until that is done)
                if frames % 30 == 5 && !self.pj.nodes.busy && self.nview()["listen"]["on"] != json!(false) {
                    self.ut_click("nodesunlisten", PointerButton::Primary);
                }
                wait!(self.nview()["listen"]["on"] == json!(false), 10.0, "UI: Stop listening");
                self.ut_check("UI: Stop listening", true, String::new());
                Some(stage + 1)
            }
            // the "Your relay" card against the real relay program on 127.0.0.1
            30 => {
                let exe = crate::selftest::phone_t::relay_exe(&crate::util::find_llmroot());
                let dir = self.ut.as_ref().unwrap().out.join("relay-ui");
                let _ = std::fs::remove_dir_all(&dir);
                let line = exe.as_ref().and_then(|e| std::process::Command::new(e).args(["setup", "--host", r_addr(), "--dir"]).arg(&dir).output().ok()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string()).unwrap_or_default();
                let run = exe.as_ref().and_then(|e| std::process::Command::new(e).args(["run", "--bind", "127.0.0.1", "--dir"]).arg(&dir).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().ok());
                let ok = run.is_some() && line.starts_with("odrelay1/");
                if let Some(c) = &run {
                    crate::store::tie_to_app(c.id());
                }
                *RELAY.lock().unwrap() = run;
                self.ut_check("UI: a relay to try the card with", ok, exe.map(|e| e.to_string_lossy().to_string()).unwrap_or_default());
                if !ok {
                    return self.relay_done();
                }
                self.set_nd("rline", &line);
                Some(stage + 1)
            }
            31 => {
                if frames % 20 == 5 {
                    scroll_to("relayline", egui::Align::Center);
                }
                wait!(probe_rect("relayline").is_some(), 10.0, "UI: the relay card's setup line");
                settle!(20);
                self.ut_shoot("nodes-relay-empty.png");
                self.ut_click("relayline", PointerButton::Primary);
                Some(stage + 1)
            }
            32 => {
                settle!(8);
                let l = self.nd("rline");
                self.ut_text(&l);
                Some(stage + 1)
            }
            33 => {
                settle!(10);
                wait!(ut_still("relayset") && self.ut_click("relayset", PointerButton::Primary), 10.0, "UI: Connect on the relay card");
                Some(stage + 1)
            }
            34 => {
                if self.nview()["relay"]["state"] != json!("up") {
                    if el > 15.0 {
                        let alive = RELAY.lock().unwrap().as_mut().map(|c| format!("{:?}", c.try_wait())).unwrap_or_default();
                        let port = std::net::TcpStream::connect_timeout(&r_addr().parse().unwrap(), std::time::Duration::from_secs(1)).map(|_| "answers".to_string()).unwrap_or_else(|e| e.to_string());
                        let d = format!("{} | relay program: {} | its port: {} | log: {}", self.nview()["relay"], alive, port, self.nview()["log"]);
                        self.ut_check("UI: the pasted setup line connects this PC to the relay", false, d);
                        return self.relay_done();
                    }
                    return None;
                }
                if frames % 20 == 5 {
                    scroll_to("relayremove", egui::Align::Center);
                }
                settle!(30);
                let secret = self.nd("rline").rsplit('/').next().unwrap_or("?").to_string();
                let v = self.nview();
                self.ut_check(
                    "UI: the pasted setup line connects this PC to the relay; the secret is gone from the page",
                    str_of(&v["relay"], "addr") == r_addr() && self.pj.nodes.relay_line.is_empty() && !v.to_string().contains(&secret) && probe_rect("relaystate").is_some(),
                    v["relay"].to_string(),
                );
                self.ut_shoot("nodes-relay.png");
                self.ut_click("relayon", PointerButton::Primary);
                Some(stage + 1)
            }
            35 => {
                wait!(self.nview()["relay"]["on"] == json!(false), 10.0, "UI: the relay can be switched off");
                settle!(10);
                self.ut_check("UI: the relay can be switched off and stays set up", self.nview()["relay"]["set"] == json!(true), String::new());
                self.ut_click("relayremove", PointerButton::Primary);
                Some(stage + 1)
            }
            36 => {
                if frames % 20 == 10 && self.confirm.is_some() {
                    self.ut_click("confirm:sure", PointerButton::Primary);
                }
                wait!(self.nview()["relay"]["set"] != json!(true), 10.0, "UI: Remove on the relay card");
                self.ut_check("UI: Remove forgets the relay", true, String::new());
                self.relay_done()
            }
            _ => Some(END_STAGE),
        }
    }
}
