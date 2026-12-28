// The pictures of the quick start guide (QD_UITEST_GUIDE=1): what a new PC shows, and a small example chat.
use super::super::look::Look;
use super::super::pickui::Fly;
use super::*;
pub(super) const GUIDE_STAGE: u32 = 1100;
fn chat() -> Vec<Value> {
    let tool = |id: &str, name: &str, args: Value, out: &str| {
        [json!({"t": "toolcall", "id": id, "name": name, "args": args}), json!({"t": "tool_start", "id": id, "name": name, "args": args}), json!({"t": "tool_end", "id": id, "text": out, "isError": false})]
    };
    let mut v = vec![
        json!({"t": "working", "on": true}),
        json!({"t": "user", "text": "My photos folder is a mess. Can you sort it by year?"}),
        json!({"t": "msg_start"}),
        json!({"t": "delta", "kind": "text", "idx": 0, "delta": "I'll look at what is there first."}),
    ];
    v.extend(tool("g1", "ls", json!({"path": "."}), "412 files"));
    v.push(json!({"t": "msg_end", "stopReason": "toolUse"}));
    v.push(json!({"t": "msg_start"}));
    v.push(json!({"t": "delta", "kind": "text", "idx": 0, "delta": "There are **412 photos** from four years:\n\n- *2023*: 96 photos\n- *2024*: 131 photos\n- *2025*: 118 photos\n- *2026*: 67 photos\n\nI would make one folder for each year and move the photos there. Nothing is deleted."}));
    v.push(json!({"t": "toolcall", "id": "g2", "name": "bash", "args": {"command": "mkdir 2023 2024 2025 2026"}}));
    v.push(json!({"t": "approval", "reqId": "guide-req", "toolId": "g2", "tool": "bash", "input": {"command": "mkdir 2023 2024 2025 2026"}, "cwd": "D:\\Photos", "warn": []}));
    v.push(json!({"t": "ctx", "tokens": 9000.0, "window": 200000.0}));
    v
}
/// the example project of the guide: its team, and what is on its board
fn team() -> Value {
    let role = |name: &str, p: &str, id: &str, may: &str, job: &str| json!({"name": name, "model": {"provider": p, "id": id}, "thinking": "high", "permission": may, "maxCopies": 1, "job": job});
    json!([
        role("coder", "local", "qwen4-35b", "run", "writes the code and tries it out"),
        role("reviewer", "claude", "claude-sonnet-5-6", "read", "looks for mistakes in what the coder wrote"),
        role("reader", "local", "qwen4-35b", "read", "reads long files and sums them up")
    ])
}
fn board() -> Value {
    let who = |role: &str, p: &str, label: &str| json!({"role": role, "model": {"provider": p}, "modelLabel": label});
    let (coder, reviewer, reader) = (who("coder", "local", "Qwen4 35B"), who("reviewer", "claude", "Sonnet 5.6"), who("reader", "local", "Qwen4 35B"));
    let t = |n: u32, title: &str, kind: &str, st: &str, owner: &Value| json!({"id": format!("t-{}", n), "title": title, "kind": kind, "owner": owner, "status": st, "subs": [], "checks": [], "verdicts": [], "escalations": [], "missing": [], "reports": [], "history": [], "notes": []});
    json!([
        t(1, "List how the recipes are stored now", "reading", "done", &reader),
        t(2, "A search box over the recipe list", "code", "review", &coder),
        t(3, "Check the search box", "review", "running", &reviewer),
        t(4, "Remember the last search", "code", "planned", &coder),
        t(5, "Say so when nothing was found", "code", "planned", &coder)
    ])
}
/// a chain as its record is kept: the plan waits for the owner, or its second step is at work
fn chain(running: bool) -> Value {
    let step = |goal: &str, files: &[&str], check: &str| json!({"goal": goal, "files": files, "check": check});
    let mut ev = vec![json!({"ev": "plan_start"})];
    ev.extend(["files", "plan"].map(|k| json!({"ev": "plan_question", "ph": "plan", "key": k})));
    ev.push(json!({"ev": "plan_lint", "ph": "plan", "problems": "clean"}));
    if running {
        ev.push(json!({"ev": "run_start", "ph": "run"}));
        for (i, s) in [(1, 41.0), (2, 96.0)] {
            ev.push(json!({"ev": "step_start", "ph": "run", "i": i}));
            ev.push(json!({"ev": "step_try", "ph": "run", "i": i, "n": 1, "seconds": s, "changed": [], "result": "PASS", "sessions": ""}));
        }
        ev.push(json!({"ev": "step_start", "ph": "run", "i": 3}));
    }
    json!({"id": "c0123456789ab", "state": if running { "running" } else { "plan_ready" }, "cwd": "D:\\Recipes", "folder": "Recipes", "request": "Add a search box to the recipe list. It should also find words inside the recipes.",
        "files": [], "extras": [], "created": crate::util::now_ms(), "updated": crate::util::now_ms(), "events": ev,
        "plan": {"clean": true, "lint": "clean", "acceptance": {"behaviour": "typing a word leaves only the recipes that have it", "check": ""}, "steps": [
            step("Write the tests: what the search should find, and what not", &["test/search.mjs"], "node test/all.mjs"),
            step("Search the titles and the text of every recipe", &["src/search.js"], "node test/all.mjs"),
            step("Put the search box above the list", &["public/index.html"], "node test/all.mjs")
        ]}})
}
impl App {
    pub(super) fn ut_guide(&mut self, ctx: &egui::Context, stage: u32) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        let shots = ["first", "hello", "colours", "paid", "models", "plus", "chat", "free", "slash", "side", "more", "pcs", "look", "cover", "cover2", "team", "board", "planit", "plan", "steps", "own", "bring", "thought"];
        let n = (stage - GUIDE_STAGE) as usize;
        let Some(name) = shots.get(n) else {
            let _ = std::fs::remove_file(self.be.cfg.claude_config.join("fake-signed-in"));
            return Some(END_STAGE);
        };
        if frames == 1 {
            self.pick.open = None;
            self.look.open = false;
            self.pj.setup.open = false;
            self.pages_away();
            self.tour_test_no();
            if self.tour_at().is_some() {
                self.tour_end();
            }
            match *name {
                "hello" => self.tour_test_first(),
                "colours" => self.tour_test_at("around", 2),
                "paid" => self.svc_open(""),
                "slash" | "side" => {
                    let id = self.ut.as_ref().unwrap().tls["guide"].clone();
                    self.select(&id);
                    self.msg.clear();
                }
                "first" => {
                    self.look_set(ctx, Look::default());
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1180.0, 740.0)));
                    self.start_page();
                    self.hello = true;
                    self.choose("local", "fake-endpoint");
                }
                "models" => {
                    self.start_page();
                    self.pick.open = Some(Fly::Model);
                }
                "plus" => {
                    self.start_page();
                    self.pick.open = Some(Fly::Add);
                }
                "chat" => {
                    let _ = std::fs::create_dir_all(&self.be.cfg.claude_config).and_then(|_| std::fs::write(self.be.cfg.claude_config.join("fake-signed-in"), "guide"));
                    self.sign_check("claude");
                    let id = self.be.session_new(None, None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                    self.be.session_rename(&id, "Sort my photos by year");
                    self.ut.as_mut().unwrap().tls.insert("guide".into(), id.clone());
                    self.select(&id);
                }
                "free" => {
                    let id = self.ut.as_ref().unwrap().tls["guide"].clone();
                    self.select(&id);
                    self.pick.open = Some(Fly::Free);
                }
                "more" => {
                    self.start_page();
                    self.pick.open = Some(Fly::Foot);
                }
                "pcs" => self.nodes_open(),
                "cover" | "cover2" => {
                    if *name == "cover" {
                        for t in ["Garden plan for the spring", "Read the letter from the insurance", "Which bread for a beginner?", "Holiday photo page"] {
                            if let Ok(v) = self.be.session_new(None, None) {
                                self.be.session_rename(str_of(&v, "id"), t);
                            }
                        }
                    }
                    let (id, light) = if *name == "cover" { ("kyoto-dusk", false) } else { ("yuzu-grove", true) };
                    self.look_set(ctx, Look { palette: super::super::look::PALETTES.iter().position(|p| p.id == id).unwrap_or(0), light, tex: None, gradient: true });
                    self.start_page();
                    self.choose("claude", "claude-opus-5-6");
                }
                "team" => {
                    self.look_set(ctx, Look::default());
                    let card = json!({"id": "qwen4-35b", "label": "Qwen4 35B", "description": "example", "kind": "endpoint", "endpoint": {"baseUrl": "http://127.0.0.1:8123/v1"}, "roles": ["executor", "planner", "judge"],
                        "api": {"modelId": "qwen4", "contextWindow": 131072, "maxTokens": 16384, "reasoning": true, "thinkingLevels": ["off", "low", "medium", "high", "xhigh"], "effortDefault": "high"}, "guard": {"budgetChars": 40000}});
                    let _ = crate::util::write_json(&self.be.cfg.cards.join("qwen4-35b.json"), &card);
                    self.be.emit(json!({"t": "catalogue", "list": self.be.catalogue()}));
                    let dir = self.be.cfg.workspace.join("Recipes");
                    let _ = std::fs::create_dir_all(&dir);
                    self.start_page();
                    let p = self.be.project_create("Recipe site", &dir.to_string_lossy(), &json!({"provider": "claude", "id": "claude-opus-5-6"}), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]})));
                    let pid = p.as_ref().map(|p| str_of(p, "id").to_string()).unwrap_or_default();
                    let r = self.be.project_set_roster(&pid, team().as_array().unwrap());
                    println!("project {:?} roles {:?}", p.err(), r.err());
                    self.ut.as_mut().unwrap().tls.insert("guide-p".into(), pid.clone());
                    self.select(&pid);
                    self.pj.tab = super::super::projui::Tab::Team;
                }
                "board" => {
                    let pid = self.ut.as_ref().unwrap().tls["guide-p"].clone();
                    if let Some(r) = self.be.lock().projects.recs.get_mut(&pid) {
                        r["board"] = board();
                    }
                    let _ = self.be.project_update(&pid, &json!({"name": "Recipe site"}));
                    self.select(&pid);
                    self.pj.tab = super::super::projui::Tab::Board;
                }
                "planit" => {
                    self.start_page();
                    self.choose("local", "fake-endpoint");
                    self.msg = str_of(&chain(false), "request").to_string();
                    self.pick.open = Some(Fly::Add);
                }
                "plan" | "steps" => {
                    self.msg.clear();
                    let c = chain(*name == "steps");
                    let id = str_of(&c, "id").to_string();
                    self.be.lock().chains.recs.insert(id.clone(), c.clone());
                    self.chains.insert(id.clone(), c);
                    self.cur = Some(id);
                }
                "own" => self.own_open(),
                "bring" => {
                    let at = |p: &str| std::path::PathBuf::from(p);
                    for (n, dir, title, days) in [(1, r"D:\Recipes", "A search box for the recipes", 0), (2, r"D:\Recipes", "Print a recipe on one page", 2), (3, r"D:\Photos", "Find the photos that are there twice", 5), (4, r"D:\Garden diary", "A page for each month", 48)] {
                        crate::selftest::bring_t::made_up(&self.be.cfg, n, &at(dir), title, &[(title, "Done.")], days);
                    }
                    self.bring_open();
                }
                // (not for the guide: code in what a model thinks, to be looked at)
                "thought" => {
                    let id = self.be.session_new(None, None).map(|v| str_of(&v, "id").to_string()).unwrap_or_default();
                    self.ut.as_mut().unwrap().tls.insert("guide-t".into(), id.clone());
                    self.select(&id);
                }
                _ => {
                    self.start_page();
                    self.look.open = true;
                }
            }
        }
        // (the zoom counts from the next picture on, so the size is given after it)
        if *name == "first" && frames == 5 {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1180.0, 740.0)));
        }
        if *name == "chat" && frames == 30 {
            let id = self.ut.as_ref().unwrap().tls["guide"].clone();
            if let Some(c) = self.convs.get_mut(&id) {
                for e in chat() {
                    c.apply(&e);
                }
            }
        }
        if *name == "thought" && frames == 25 {
            let id = self.ut.as_ref().unwrap().tls["guide-t"].clone();
            let t = "The photos are large, so small copies come first:\n```js\n// 900 dots wide are enough for a page\nfor (const f of photos) {\n  await small(f, { width: 900 });\n}\n```\nThen the page, with `alt` words for each.";
            if let Some(c) = self.convs.get_mut(&id) {
                for e in [json!({"t": "working", "on": true}), json!({"t": "user", "text": "Make me a page with these photos, please."}), json!({"t": "msg_start"}), json!({"t": "delta", "kind": "thinking", "idx": 0, "delta": t}),
                    json!({"t": "delta", "kind": "text", "idx": 1, "delta": "I'll make small copies first."}), json!({"t": "msg_end", "stopReason": "stop"}), json!({"t": "working", "on": false})] {
                    c.apply(&e);
                }
            }
        }
        if *name == "thought" && frames == 50 {
            self.ut_click("work", PointerButton::Primary);
        }
        if *name == "slash" && frames == 30 {
            self.ut_click("msgbox", PointerButton::Primary);
            self.ut_text("/");
        }
        if *name == "side" && frames == 30 {
            let id = self.ut.as_ref().unwrap().tls["guide"].clone();
            if let Some(c) = self.convs.get_mut(&id) {
                for e in [json!({"t": "aside", "id": "g-side", "q": "How far are you?", "a": "I know how many photos there are and from which years. The folders come next, then I move the photos. I'm waiting for your yes.", "then": ""})] {
                    c.apply(&e);
                }
            }
        }
        if *name == "chat" && frames == 60 {
            self.choose("claude", "claude-opus-5-6");
        }
        if *name == "pcs" && frames == 20 {
let r = self.be.node_listen("127.0.0.1", 47699).map(|_| self.be.node_code_new(crate::nodes::CodeFor::Control));
            println!("listen {}", r.is_ok());
            self.nodes_open();
        }
        // (the address of the example, not that of this PC)
        if let (true, Some(v)) = (*name == "pcs", self.pj.nodes.view.as_mut()) {
            v["listen"]["addr"] = json!("192.168.1.20:47610");
                        self.pj.nodes.names.insert("me".into(), "My PC".into());
            // (taken from the line above, not written out again: the compiler cuts a text this short in two, and the packer then cannot tell it from a real address)
            let at = str_of(&v["listen"], "addr").to_string();
            (self.pj.nodes.bind, self.pj.nodes.port) = at.split_once(':').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or_default();
        }
        // (what the updater said about a real page; the test program has no updater beside it)
        if *name == "own" {
            self.pj.upd.view = std::env::var("QD_GUIDE_OWN").ok().and_then(|p| crate::util::read_json(std::path::Path::new(&p)));
            self.pj.own.text = "https://huggingface.co/unsloth/Muse-Glimmer-1.5-30B-GGUF".into();
        }
        if *name == "planit" {
            self.chain_ok = Some(json!({"ok": true}));
        }
        if frames < if matches!(*name, "chat" | "pcs" | "cover" | "team" | "board" | "thought" | "hello" | "colours" | "paid" | "slash" | "side") { 150 } else { 80 } {
            ctx.request_repaint();
            return None;
        }
        if frames == 150 || frames == 80 {
            self.ut_shoot(&format!("guide-{}.png", name));
            return None;
        }
        if frames % 10 != 5 {
            ctx.request_repaint();
            return None;
        }
        Some(stage + 1)
    }
}
