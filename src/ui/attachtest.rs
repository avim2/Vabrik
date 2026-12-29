// UI test: files in the message box (attachui.rs). They are dropped on the window and pasted into the box the way the window
// library hands them over; the fake local model answers. Comes after the Research stages.
use super::*;
pub(super) const ATT_STAGE: u32 = 820;
const SMALL_ONE: &str = "a-small";

#[derive(Debug)]
struct Dropped(PathBuf);
impl egui::DroppedFile for Dropped {
    fn path(&self) -> &std::path::Path {
        &self.0
    }
    fn bytes(&self) -> Result<Vec<u8>, String> {
        std::fs::read(&self.0).map_err(|e| e.to_string())
    }
}

impl App {
    fn ut_drop(&mut self, files: &[PathBuf]) {
        let ut = self.ut.as_mut().unwrap();
        ut.drops.extend(files.iter().map(|f| Arc::new(Dropped(f.clone())) as Arc<dyn egui::DroppedFile + Send + Sync>));
    }
    fn ut_att(&self, name: &str) -> Option<Value> {
        self.att.chips.iter().find(|c| c.name == name).and_then(|c| c.info.clone())
    }
    pub(super) fn ut_attach(&mut self, ctx: &egui::Context, stage: u32, el: f64) -> Option<u32> {
        let frames = self.ut.as_ref().unwrap().frames;
        macro_rules! wait {
            ($cond:expr, $secs:expr, $name:expr) => {{
                if !$cond {
                    if el > $secs {
                        let l: Vec<_> = self.att.chips.iter().map(|c| (c.name.clone(), c.info.is_some())).collect();
                        self.ut_check($name, false, format!("timed out after {} s at stage {}: {:?} {:?}", $secs, stage, l, self.att.notes));
                        self.ut_shoot("fail-attach.png");
                        return Some(ATT_STAGE + if stage >= ATT_STAGE + 15 { 23 } else { 9 });
                    }
                    return None;
                }
            }};
        }
        let dir = self.be.cfg.state_dir.join("att-test");
        let (llm, small) = (self.be.cfg.llm_root.clone(), self.be.cfg.cards.join(format!("{}.json", SMALL_ONE)));
        let next = Some(stage + 1);
        match stage - ATT_STAGE {
            0 => {
                // a chat that is still to be made: what is said of its files goes by the model on the button, not by the one that runs here
                self.cur = None;
                self.choose("codex", "gpt-6.3-astra");
                let (c, on) = (self.att_can().0, self.chosen().label);
                self.ut_check("UI: files: in a new chat with a ChatGPT model a picture goes along", c.edge.is_some() && c.who == "GPT-6.3 Astra", format!("{} {:?}, on the button: {}", c.who, c.edge, on));
                self.choose("local", "fake-endpoint");
                let c = self.att_can().0;
                self.ut_check("UI: files: with one that is blind it says so", c.edge.is_none(), format!("{} {:?}", c.who, c.edge));
                self.new_session();
                next
            }
            1 => {
                let old = self.ut.as_ref().unwrap().s1.clone();
                wait!(self.cur.as_ref().is_some_and(|c| *c != old && self.convs.contains_key(c)), 15.0, "UI: files: a new session");
                let _ = std::fs::create_dir_all(dir.join("a folder"));
                let _ = std::fs::write(dir.join("note.txt"), "a note\n");
                let px = crate::media::Pix { w: 640, h: 400, rgba: [40, 90, 200, 255].repeat(640 * 400) };
                let _ = crate::media::save_png(&px, &dir.join("shot.png"));
                self.ut_drop(&[dir.join("note.txt"), dir.join("shot.png"), dir.join("a folder")]);
                next
            }
            2 => {
                let ready = self.ut_att("note.txt").is_some() && self.ut_att("shot.png").is_some() && !self.att.reading();
                wait!(ready && ut_still("att:shot.png"), 30.0, "UI: files dropped on the window stand above the message");
                if frames < 25 {
                    return None;
                }
                let (a, b, m) = (probe_rect("att:note.txt"), probe_rect("att:shot.png"), probe_rect("msgbox"));
                let wide = ctx.content_rect().right();
                let fits = a.zip(b).zip(m).is_some_and(|((a, b), m)| a.bottom() < m.top() + 1.0 && b.bottom() < m.top() + 1.0 && b.right() < wide && !a.intersects(b));
                self.ut_check("UI: files dropped on the window stand above the message", fits, format!("{:?} {:?} {:?}", a, b, m));
                self.ut_check("UI: files: a folder is refused in words", probe_rect("att:note:0").is_some() && self.att.notes.iter().any(|n| n.contains("is a folder")), format!("{:?}", self.att.notes));
                self.ut_check("UI: files: a picture the model cannot see says so under the row", probe_rect("att:why:shot.png").is_some() && probe_rect("att:why:note.txt").is_none(), String::new());
                self.ut_shoot("attach.png");
                self.ut_click("att:x:shot.png", PointerButton::Primary);
                next
            }
            3 => {
                wait!(self.att.chips.len() == 1, 10.0, "UI: files: x takes a file off");
                self.ut_check("UI: files: x takes a file off", self.ut_att("note.txt").is_some(), String::new());
                self.ut_click("msgbox", PointerButton::Primary);
                next
            }
            4 => {
                wait!(frames > 10 && self.inject.is_empty() && ctx.memory(|m| m.has_focus(egui::Id::new("msg-box"))), 10.0, "UI: files: the box takes the keyboard");
                let long = "a long pasted line\n".repeat(700);
                let blue = egui::ColorImage::filled([300, 200], egui::Color32::from_rgb(20, 160, 90));
                self.inject.push_back((vec![Event::Paste("short words".into())], None));
                self.inject.push_back((vec![Event::Paste(long)], None));
                self.inject.push_back((vec![Event::PasteImage(Arc::new(blue))], None));
                next
            }
            5 => {
                let ok = self.ut_att("Pasted text.txt").is_some_and(|a| a["chars"] == json!(13300)) && self.ut_att("Pasted picture.png").is_some_and(|a| a["w"] == json!(300));
                wait!(ok && !self.att.reading(), 20.0, "UI: files: a long pasted text and a pasted picture become files");
                self.ut_check("UI: files: a long pasted text and a pasted picture become files", true, String::new());
                self.ut_check("UI: files: a short pasted text stays text", self.msg == "short words", self.msg.chars().take(80).collect());
                self.ut_key(Key::Enter, Modifiers::NONE);
                next
            }
            6 => {
                let c = cur_conv(self);
                let sent = c.is_some_and(|c| !c.working && c.items.iter().any(|i| matches!(&i.kind, convo::Kind::User(t) if t == "short words") && i.files.len() == 3) && all_text(c).contains("Reply-"));
                wait!(sent && probe_rect("sent:note.txt").is_some(), 45.0, "UI: files: the message goes, with its files shown above the words");
                if frames < 20 {
                    return None;
                }
                self.ut_check("UI: files: the message goes, with its files shown above the words", probe_rect("sent:Pasted picture.png").is_some(), String::new());
                self.ut_check("UI: files: the box is empty after it", self.att.chips.is_empty() && self.att.notes.is_empty() && self.msg.is_empty(), format!("{:?}", self.att.notes));
                self.ut_shoot("attach-sent.png");
                next
            }
            // ---- the same files with the Chain button (chain.rs)
            7 => {
                self.folder = self.ut.as_ref().unwrap().proj.clone();
                // (a chat is open here: a plan would work in its folder, not in the one of the start page, which is out of sight)
                let own = self.cur_row().map(|r| str_of(r, "cwd").to_string()).unwrap_or_default();
                self.ut_check("UI: chain files: with a chat open the plan works in the chat's folder", !own.is_empty() && own != self.folder && self.chain_folder() == own, format!("{} {}", self.chain_folder(), self.folder));
                let f = self.folder.clone();
                self.start_page();
                self.folder = f;
                self.schedule_chain_check();
                self.ut_drop(&[dir.join("note.txt"), dir.join("shot.png")]);
                next
            }
            8 => {
                let ready = self.ut_att("note.txt").is_some() && self.ut_att("shot.png").is_some() && !self.att.reading();
                let ok = self.chain_ok.as_ref().is_some_and(|c| c["ok"] == json!(true)) && self.chain_dir_checked.as_deref() == Some(self.folder.as_str());
                if ready && ok && self.pick.open.is_none() {
                    self.ut_click("plus", PointerButton::Primary);
                }
                wait!(ready && ok && ut_still("chainbtn"), 20.0, "UI: chain files: the Chain button stays on with files attached");
                let say = self.att_chain();
                self.ut_check("UI: chain files: the button says what the steps get of each file", say.contains("note.txt: ") && say.contains("shot.png: ") && say.contains("cannot see pictures"), say);
                self.msg = "w".repeat(8001);
                self.ut_click("chainbtn", PointerButton::Primary);
                Some(ATT_STAGE + 10)
            }
            10 => {
                wait!(self.chain_note.as_ref().is_some_and(|n| n.contains("8000")) && self.att.chips.len() == 2, 10.0, "UI: chain files: a refused request leaves its files in the box");
                self.ut_check("UI: chain files: a refused request leaves its files in the box", self.msg.len() == 8001, format!("{:?}", self.chain_note));
                self.msg = "Add what the note says".into();
                self.ut_click("chainbtn", PointerButton::Primary);
                next
            }
            11 => {
                let c = self.cur.as_ref().and_then(|c| self.chains.get(c)).cloned().unwrap_or_default();
                wait!(c["state"] == json!("plan_ready") && ut_still("runplan"), 30.0, "UI: chain files: the chain shows its files");
                if frames < 25 {
                    return None;
                }
                let (a, b, r) = (probe_rect("chain:file:note.txt"), probe_rect("chain:file:shot.png"), probe_rect("runplan"));
                let fits = a.zip(b).zip(r).is_some_and(|((a, b), r)| a.bottom() < r.top() && b.bottom() < r.top() && !a.intersects(b));
                self.ut_check("UI: chain files: the chain shows its files", fits && self.att.chips.is_empty() && self.msg.is_empty(), format!("{:?} {:?} {:?} {}", a, b, r, c["files"]));
                self.ut_check("UI: chain files: what a model does not get as expected stands under them", probe_rect("chain:why:shot.png").is_some() && probe_rect("chain:why:note.txt").is_none(), c["files"].to_string());
                self.ut_shoot("attach-chain.png");
                let was = ctx.content_rect().size();
                let ut = self.ut.as_mut().unwrap();
                ut.tlx.insert("att_w".into(), was.x as f64);
                ut.tlx.insert("att_h".into(), was.y as f64);
                next
            }
            12 => {
                // (not by the first frame: that one may be spent on the picture before; and Windows takes its time)
                let wide = ctx.content_rect().right();
                if wide >= 700.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(640.0, 420.0)));
                }
                wait!(wide < 700.0 && el > 1.0 && ut_still("chain:file:shot.png"), 15.0, "UI: chain files: in the smallest window too");
                let (a, b) = (probe_rect("chain:file:note.txt"), probe_rect("chain:file:shot.png"));
                self.ut_check("UI: the message box's buttons are in sight in the smallest window", ["plus", "pill", "send"].iter().all(|k| probe_rect(k).is_some_and(|r| r.right() < wide - 14.0)), format!("{:?} {}", probe_rect("send"), wide));
                self.ut_check("UI: chain files: in the smallest window too", wide < 700.0 && a.zip(b).is_some_and(|(a, b)| a.right() <= wide && b.right() <= wide && !a.intersects(b)), format!("{:?} {:?} {}", a, b, wide));
                self.ut_shoot("attach-chain-small.png");
                next
            }
            13 => {
                let ut = self.ut.as_ref().unwrap();
                let was = egui::vec2(ut.tlx["att_w"] as f32, ut.tlx["att_h"] as f32);
                if ctx.content_rect().right() < was.x - 2.0 {
                    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(was));
                }
                wait!(ctx.content_rect().right() >= was.x - 2.0, 15.0, "UI: chain files: the window as it was");
                self.folder.clear();
                self.schedule_chain_check();
                Some(ATT_STAGE + 14)
            }
            // (after a failure: the box is emptied for the stages that follow)
            9 => {
                self.att.chips.clear();
                self.att.notes.clear();
                self.msg.clear();
                self.folder.clear();
                self.schedule_chain_check();
                Some(ATT_STAGE + 14)
            }
            // ---- a small model for the processor, in the list of models: loaded and stopped by hand, and the one on the graphics card stays
            15 => {
                let c = json!({"id": SMALL_ONE, "label": "A small one", "description": "Came along. Runs on the processor", "kind": "llama-server", "device": "cpu", "packed": true,
                    "server": {"command": crate::os::python_in(&llm).to_string_lossy(), "args": ["-X", "utf8", llm.join(crate::os::rel(r"app\test\fake.py")).to_string_lossy()], "env": {"FAKE_PORT": "8149"}, "port": 8149},
                    "api": {"modelId": "fake", "contextWindow": 32768, "maxTokens": 4096, "reasoning": false}, "guard": {"budgetChars": 12000}});
                std::fs::write(&small, c.to_string()).ok();
                // (as when a model is added while the window is open: updates.rs)
                self.be.emit(json!({"t": "cards", "list": self.be.cards_view()}));
                next
            }
            16 => {
                wait!(self.cat_row(&json!({"provider": "local", "id": SMALL_ONE})).is_some() && self.cards.iter().any(|c| c["id"] == json!(SMALL_ONE)) && ut_still("pill"), 20.0, "UI: small model: it is in the list");
                self.ut_click("pill", PointerButton::Primary);
                next
            }
            17 => {
                wait!(ut_still(&format!("card:{}", SMALL_ONE)), 10.0, "UI: small model: its details");
                self.ut_click(&format!("card:{}", SMALL_ONE), PointerButton::Primary);
                next
            }
            18 => {
                wait!(ut_still(&format!("load:{}", SMALL_ONE)), 10.0, "UI: small model: it can be loaded by hand");
                self.ut_click(&format!("load:{}", SMALL_ONE), PointerButton::Primary);
                next
            }
            19 => {
                // (that the list knows it is seen when it is opened again: a closed one asks nothing)
                wait!(self.be.cpu_up() == [SMALL_ONE] && !self.model_busy && ut_still("pill"), 30.0, "UI: small model: loaded by hand");
                self.ut_check("UI: small model: loaded by hand it runs beside the other one, which stays", self.model["phase"] == json!("ready") && self.model["cardId"] == json!("fake-endpoint"), self.model["cardId"].to_string());
                self.ut_click("pill", PointerButton::Primary);
                next
            }
            20 => {
                wait!(ut_still(&format!("unload:{}", SMALL_ONE)), 10.0, "UI: small model: it can be stopped by hand");
                self.ut_shoot("small-model.png");
                next
            }
            21 => {
                if frames < 10 {
                    return None;
                }
                self.ut_click(&format!("unload:{}", SMALL_ONE), PointerButton::Primary);
                next
            }
            22 => {
                wait!(self.be.cpu_up().is_empty(), 15.0, "UI: small model: stopped by hand");
                self.ut_check("UI: small model: stopped by hand it is gone, and the other one stays", self.model["phase"] == json!("ready") && self.be.sched_cpu_pids().is_empty(), self.model.to_string());
                next
            }
            23 => {
                std::fs::remove_file(&small).ok();
                self.be.emit(json!({"t": "cards", "list": self.be.cards_view()}));
                self.pick.open = None;
                Some(if std::env::var("QD_UITEST_ATT_ONLY").as_deref() == Ok("1") { END_STAGE } else { looktest::LOOK_STAGE })
            }
            _ => {
                if frames < 10 {
                    return None;
                }
                let first = self.ut.as_ref().unwrap().s1.clone();
                self.select(&first);
                Some(ATT_STAGE + 15)
            }
        }
    }
}
