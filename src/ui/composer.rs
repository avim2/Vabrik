// The message box: the text, and under it the + (files, plan it first, research, voice), the model and how hard it thinks in one
// pill, the microphone and one round button that sends, or stops what works while there is nothing to send. The panels
// behind + and the pill are in pickui.rs.
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::util::str_of;
use eframe::egui::{self, Align, Key, Layout, Modifiers, RichText, TextEdit};
use serde_json::json;

const CHAIN_HELP: &str = "A project card is a file named qchain.json in the working folder. It tells chain mode how to test the folder: test_cmd runs the whole test suite, test_files is where new tests go (steps may never change those), pass_line, fail_line and all_pass are what the suite prints, untestable lists paths the tests cannot see, syntax gives a syntax check per file type, map lists the files the planner reads, about is a sentence about the project, ignore lists files the tests leave behind. Steps run in a git work copy, never in the folder itself.";

const CHAIN_EXAMPLE: &str = r#"{
  "test_cmd": "node test/smoke.mjs",
  "test_files": ["test/smoke.mjs"],
  "pass_line": "PASS {name}",
  "fail_line": "FAIL {name}",
  "all_pass": "ALL PASS",
  "untestable": ["public/", "README.md"],
  "syntax": { ".js": "node --check {file}", ".mjs": "node --check {file}" },
  "map": ["*.mjs", "public/*", "test/*.mjs"],
  "about": "A Node server plus a browser page; tests talk to the server over HTTP and cannot drive the page.",
  "ignore": ["test/run-*/"]
}"#;

/// keys that stay with the box while it is written in. With Esc among them the cursor does not leave it: what Esc ends is over the box (mod.rs, keys)
pub(super) const BOX_KEYS: egui::EventFilter = egui::EventFilter { tab: true, horizontal_arrows: true, vertical_arrows: true, escape: true };

impl App {
    /// the messages that go when the model is done, over the box: each can go at once, come back into the box, or go away
    fn queue_rows(&mut self, ui: &mut egui::Ui) {
        let Some(sid) = self.cur_session() else { return };
        let Some(c) = self.convs.get(&sid) else { return };
        let team = self.sessions.iter().find(|r| r["id"] == json!(sid)).is_some_and(|r| r["subs"].as_array().into_iter().flatten().any(|s| matches!(str_of(s, "status"), "working" | "queued")));
        let (l, working) = (c.queue["list"].as_array().cloned().unwrap_or_default(), c.working);
        if l.is_empty() {
            return;
        }
        // (over a chat that is not at work it says why nothing goes by itself)
        let head = if working { "Sent when the model is done" } else { "Not sent: the model was stopped" };
        // (its words begin where those of the rows do)
        let r = ui.horizontal(|ui| {
            ui.add_space(PAD);
            muted(ui, head, 12.5)
        });
        probe("queue", &r.inner);
        ui.add_space(HAIR);
        let mut act: Option<(String, u8)> = None;
        egui::ScrollArea::vertical().id_salt("queue-scroll").max_height(4.0 * 34.0).min_scrolled_height(4.0 * 34.0).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = HAIR;
            for (n, m) in l.iter().enumerate() {
                let (going, how) = (m["now"] == json!(true), m["stop"] == json!(true));
                let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 32.0), egui::Sense::hover());
                ui.painter().rect_filled(rect, SMALL, BG2());
                let mut ui = ui.new_child(egui::UiBuilder::new().id_salt(("queue", n)).max_rect(rect.shrink2(egui::vec2(GAP, 0.0))).layout(Layout::right_to_left(Align::Center)));
                let ui = &mut ui;
                ui.spacing_mut().item_spacing.x = TIGHT;
                if going {
                    muted(ui, if how { "Sent as soon as the model has stopped" } else { "Sent at the model's next step" }, 12.5);
                } else {
                    let b = icon_button(ui, true, ic::CLOSE, false, "Take it away");
                    probe(&format!("queue:away:{}", n), &b);
                    if b.clicked() {
                        act = Some((str_of(m, "id").into(), 0));
                    }
                    let b = icon_button(ui, true, ic::EDIT, false, "Edit this message in the box");
                    probe(&format!("queue:edit:{}", n), &b);
                    if b.clicked() {
                        act = Some((str_of(m, "id").into(), 1));
                    }
                    let (t, tip) = match (working, how) {
                        (false, _) => ("Send", "It goes now"),
                        (true, false) => ("Send now", "Send it at the model's next step, without stopping the model"),
                        (true, true) if team => ("Stop and send", "Stop the model and its workers, and send this now"),
                        (true, true) => ("Stop and send", "Stop the model and send this now"),
                    };
                    let b = quiet(ui, |ui| button(ui, true, t));
                    probe(&format!("queue:now:{}", n), &b);
                    if b.on_hover_text(tip).clicked() {
                        act = Some((str_of(m, "id").into(), 2));
                    }
                }
                let files = m["files"].as_array().map_or(0, |f| f.len());
                let mut words = crate::projects::one_line(str_of(m, "text"), 400);
                if files > 0 {
                    words = format!("{}{}{}", words, if words.is_empty() { "" } else { ", " }, super::plural(files, "file"));
                }
                let left = ui.available_rect_before_wrap();
                let g = one_line(ui.painter(), &words, sans(13.5), TEXT(), left.width() - GAP);
                let r = ui.interact(left, ui.id().with(("queue-words", n)), egui::Sense::hover());
                ui.painter().galley(egui::pos2(rect.left() + PAD, rect.center().y - g.size().y / 2.0), g, TEXT());
                r.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, words.clone()));
                r.on_hover_text(crate::projects::one_line(str_of(m, "text"), 1200));
            }
        });
        ui.add_space(TIGHT);
        if let Some((qid, what)) = act {
            let s2 = sid.clone();
            if what == 2 {
                self.op(Op::Queue { sid, back: false }, move |be| be.queue_now(&s2, &qid));
            } else {
                self.op(Op::Queue { sid, back: what == 1 }, move |be| be.queue_take(&s2, &qid));
            }
        }
    }

    /// who gets the message
    fn msg_hint(&self) -> String {
        if !self.cur_is_chain() && self.cur_session().is_some() && self.conv().is_some_and(|c| c.working) {
            return "Write to it while it works".into();
        }
        if self.draws() {
            return if self.films() { "What should happen in the clip?" } else { "What should be in the picture?" }.into();
        }
        if let Some(p) = self.cur_proj().and_then(|p| self.proj_rc(&p)) {
            return format!("Tell the architect of {} what you want", str_of(&p, "name"));
        }
        if let Some(r) = self.cur_row().filter(|_| !self.cur_is_chain()) {
            if r["research"] == json!(true) {
                return "Ask a follow-up question".into();
            }
            return if r["projectName"].is_string() { "Message the architect".into() } else { "Reply".into() };
        }
        if let Some(p) = self.aim().and_then(|p| self.proj_rc(&p)) {
            if self.cloud_aim().is_some() {
                return format!("Tell Claude what to do with {} in the cloud", str_of(&p, "name"));
            }
            return format!("Tell the architect of {} what you want", str_of(&p, "name"));
        }
        if self.pick.plan { "What should be planned?".into() } else { "Ask or tell it anything".into() }
    }

    pub(super) fn composer(&mut self, ui: &mut egui::Ui) {
        super::centered_w(ui, super::COLUMN, |ui| {
            if let Some(n) = self.chain_note.clone() {
                notice(ui, "error", None, &n, &[]);
            }
            self.back_undo_line(ui);
            self.back_again_line(ui);
            self.sign_line(ui);
            self.jobs_line(ui);
            self.also_line(ui);
            // (in the lowest window the room above belongs to the chat)
            if ui.ctx().content_rect().height() >= 480.0 {
                self.kit_strip(ui, false);
            }
            self.queue_rows(ui);
            // (in the lowest window the room above belongs to a card that waits, and its buttons)
            if ui.ctx().content_rect().height() >= 480.0 || self.desk.cards.is_empty() {
                self.where_word(ui);
            }
            let on = ui.memory(|m| m.has_focus(egui::Id::new("msg-box")));
            let t = ease(ui.ctx(), egui::Id::new("msg-box-on"), on);
            let r = egui::Frame::new()
                .fill(if self.look.look.shows_gradient() { alpha(BG2(), super::look::GLASS) } else { BG2() })
                .stroke(egui::Stroke::new(1.0, LINE().lerp_to_gamma(alpha(ACCENT(), 0.55), t)))
                .corner_radius(SHEET)
                .inner_margin(pad4(GAP, GAP, GAP, GAP))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    self.composer_inner(ui)
                });
            probe("composer", &r.response);
            // the / commands (slashui.rs), over the box
            if self.slash_list(ui.ctx(), r.response.rect, on) {
                self.send();
            }
        });
        self.chain_help(ui.ctx());
    }

    fn composer_inner(&mut self, ui: &mut egui::Ui) {
        let working = self.busy_here() && !self.cur_is_chain();
        let chain_active = self.cur.as_deref().and_then(|c| self.chains.get(c)).map(|c| matches!(str_of(c, "state"), "planning" | "running")).unwrap_or(false) && self.cur_is_chain();
        let id = egui::Id::new("msg-box");
        self.att_input(ui);
        self.plan_chip(ui);
        self.att_row(ui);
        let on = ui.memory(|m| m.has_focus(id));
        self.suggest_ready();
        self.suggest_keys(ui, on);
        self.short_keys(ui, on);
        let mut send = self.slash_keys(ui, on);
        send |= ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| !i.modifiers.shift && !i.modifiers.alt && i.consume_key(Modifiers::NONE, Key::Enter));
        let w = ui.available_width() - 14.0;
        let hint = self.suggest_hint().unwrap_or_else(|| self.msg_hint().into());
        // (a low window keeps room for the chat above the box)
        let tall = (ui.ctx().content_rect().height() * 0.3).clamp(60.0, 220.0);
        let te = egui::ScrollArea::vertical().id_salt("msg-scroll").max_height(tall).min_scrolled_height(tall).show(ui, |ui| {
            ui.add(TextEdit::multiline(&mut self.msg).id(id).hint_text(hint).font(sans(15.0)).desired_rows(1).desired_width(w).frame(egui::Frame::new().inner_margin(pad(GAP, TIGHT))).background_color(egui::Color32::TRANSPARENT).event_filter(BOX_KEYS))
        });
        probe("msgbox", &te.inner);
        if self.focus_msg {
            self.focus_msg = false;
            te.inner.request_focus();
        }
        ui.add_space(HAIR);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            self.add_button(ui);
            // a research chat has two tools, both read only, and a model of its own: there is nothing to choose
            if self.cur_research() {
                ui.add_space(TIGHT);
                let w = ui.available_width() - 92.0;
                let g = one_line(ui.painter(), "This chat can only search and read the web", sans(12.5), MUTED(), w);
                let (r, _) = ui.allocate_exact_size(egui::vec2(g.size().x, 36.0), egui::Sense::hover());
                ui.painter().galley(egui::pos2(r.left(), r.center().y - g.size().y / 2.0), g, MUTED());
            } else {
                let w = (ui.available_width() - 92.0 - 88.0).max(90.0);
                self.model_pill(ui, w);
                self.free_pill(ui);
                let room = ui.available_width() - 92.0 - GAP;
                self.plan_beside(ui, room);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                send |= self.round_send(ui, working, chain_active);
                #[cfg(feature = "voice")]
                self.voice_mic(ui);
            });
        });
        // (in the middle of talking it goes out once the last words are there)
        #[cfg(feature = "voice")]
        if send && self.voice_enter() {
            send = false;
        }
        if send {
            if !self.pick.plan {
                self.send()
            } else if working {
                self.chain_note = Some("It is still working, so the plan cannot start yet. Close \"Plan it first\" to send this as a message now.".into());
            } else {
                self.start_chain()
            }
        }
    }

    /// the one round button: sends what is in the box; with nothing in it, stops what works. True: it was pressed to send
    fn round_send(&mut self, ui: &mut egui::Ui, working: bool, chain_active: bool) -> bool {
        let wait = self.att_wait();
        let something = !(self.msg.trim().is_empty() && self.att.chips.is_empty());
        if !something && (working || chain_active) {
            let b = round_button(ui, true, ic::STOP, Some((SELECTED(), TEXT())), "Stop");
            probe("stop", &b);
            if b.on_hover_text("Stop (Esc)").clicked() {
                self.stop();
            }
            return false;
        }
        let can = !self.sending && wait.is_none() && something;
        let b = round_button(ui, can, ic::SEND, can.then(|| (PAPER(), INK())), if working { "Add it to the queue" } else { "Send" });
        probe("send", &b);
        let tip = match wait {
            Some(w) => w,
            None if !something => "Write a message first",
            None if working => "Add this message to the queue (Enter). Esc stops the model",
            None => "Send (Enter)",
        };
        b.on_hover_text(tip).clicked()
    }

    /// + , "Plan it first": what is in the box is planned at once, an empty box waits for what should be planned
    pub(super) fn plan_first(&mut self, ok: bool) {
        self.focus_msg = true;
        if !ok {
            self.ctx.data_mut(|d| d.insert_temp(egui::Id::new("chainhelp"), true));
        } else if self.sending || self.att_wait().is_some() {
        } else if self.msg.trim().is_empty() && self.att.chips.is_empty() {
            self.pick.plan = !self.pick.plan;
        } else {
            self.start_chain();
        }
    }

    fn start_chain(&mut self) {
        if self.sending || self.att_wait().is_some() {
            return;
        }
        let req = self.msg.trim().to_string();
        if req.is_empty() && self.att.chips.is_empty() {
            self.chain_note = Some("Type what the chain should do in the message box first.".into());
            return;
        }
        self.chain_note = None;
        self.pick.plan = false;
        self.sending = true;
        let dir = self.chain_folder();
        let files = self.att_out();
        self.op(Op::ChainPlan { req: req.clone(), files: files.clone(), from: self.cur.clone() }, move |be| be.chain_plan(Some(dir.as_str()).filter(|s| !s.is_empty()), &req, &files));
    }

    /// what chain mode needs, for a folder that has no project card
    fn chain_help(&mut self, ctx: &egui::Context) {
        let id = egui::Id::new("chainhelp");
        if !ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false) {
            return;
        }
        let reason = self.chain_ok.as_ref().map(|c| str_of(c, "reason").to_string()).unwrap_or_default();
        let r = egui::Modal::new(id.with("m")).backdrop_color(egui::Color32::from_black_alpha(150)).frame(super::dialog_frame()).show(ctx, |ui| {
            ui.set_width(560.0f32.min(ui.ctx().content_rect().width() - 80.0));
            ui.label(RichText::new("Chain mode").font(display(18.0)).color(TEXT()));
            ui.add(egui::Label::new(RichText::new(CHAIN_HELP).font(sans(13.0)).color(TEXT())).wrap());
            if !reason.is_empty() {
                notice(ui, "warn", None, &reason, &[]);
            }
            code_block(ui, CHAIN_EXAMPLE, 260.0, &[]);
            let now = ui.input(|i| i.time);
            let copied = self.copied.as_ref().map(|c| now < c.1).unwrap_or(false);
            ui.add_space(TIGHT);
            ui.horizontal(|ui| {
                if primary(ui, true, if copied { "Copied" } else { "Copy example" }).clicked() {
                    ui.ctx().copy_text(CHAIN_EXAMPLE.to_string());
                    self.copied = Some(("example".into(), now + 2.0));
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(2100));
                }
                button(ui, true, "Close").clicked()
            })
            .inner
        });
        if r.inner || r.should_close() {
            ctx.data_mut(|d| d.insert_temp(id, false));
        }
    }
}
