// "Add a model": one the owner found. By the address of its page on Hugging Face, as a file on this PC, or from the models folder.
// What it is and how each of its files would run here comes from updates/own.py; what is taken goes the way of every model (setupui.rs).
use super::setupui::{gb, list, pick, sentence};
use super::theme::*;
use super::uitest::probe;
use super::{App, Op};
use crate::updates::{own_about as about, own_button, own_note};
use crate::util::str_of;
use eframe::egui::{self, Align, Layout};
use serde_json::{json, Value};

#[derive(Default)]
pub struct OwnUi {
    pub open: bool,
    /// what is in the box
    pub text: String,
    /// the file picked by hand; None: the one that suits this PC
    pub file: Option<String>,
    /// the models folder was opened: its steps are in sight
    pub folder: bool,
    /// every file of the page, not only the ones around the best
    pub all: bool,
    /// something was asked here: what goes wrong from now on is this page's to say
    pub asked: bool,
}

/// the folder where models belong, in Explorer
fn open_models(cfg: &crate::util::Config) -> Result<Value, String> {
    let d = cfg.llm_root.join("models");
    std::fs::create_dir_all(&d).map_err(|e| format!("The models folder could not be made: {}", e))?;
    if !cfg.test_mode {
        crate::projects::shell_open("open", &d.to_string_lossy())?;
    }
    Ok(Value::Null)
}
/// the files shown at first: the one that suits best, a finer one and two smaller ones (they come biggest first)
fn around(n: usize, at: usize) -> std::ops::Range<usize> {
    let from = at.saturating_sub(1).min(n.saturating_sub(4));
    from..(from + 4).min(n)
}

/// at the end of a file's line: how large it is, and where it stands
fn right(b: &Value) -> String {
    let g = gb(b["size"].as_f64().unwrap_or(0.0));
    match str_of(b, "have") {
        "list" => format!("{}, in your list", g),
        "here" => format!("{}, on this PC", g),
        _ => g,
    }
}

impl App {
    pub(super) fn own_open(&mut self) {
        // (the Updates page's view is this page's too)
        self.updates_open();
        (self.pj.own.open, self.pj.own.asked) = (true, false);
    }
    fn own_look(&mut self, what: String) {
        (self.pj.own.file, self.pj.own.all, self.pj.own.asked) = (None, false, true);
        self.pj.upd.msg = None;
        self.updates_go(&["own", &what], false, "Looking at the model".into());
    }
    /// a file was chosen in the window of Windows
    pub(super) fn own_picked(&mut self, p: Option<String>) {
        if let Some(p) = p {
            self.pj.own.text = p;
            self.own_look(self.pj.own.text.clone());
        }
    }
    pub(super) fn own_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(GAP);
        intro(ui, "Open models that answer in words or make pictures or videos can work here. Vabrik says how one would run on this PC, picks the file that suits it, sets it up and tries it.", "Models that answer in words come as GGUF files. For pictures and videos most kinds work that come as one file, such as Z-Image, FLUX, Stable Diffusion, Qwen-Image and Krea, and LTX, Wan and MiniMax H3 for videos. What they need beside that file comes with it, and Vabrik tries each one before it is in your list. Models that change pictures, sound alone and 3D shapes do not work yet: Vabrik says so before anything is downloaded.");
        let Some(v) = self.pj.upd.view.clone() else {
            muted(ui, "Loading...", 12.0);
            return;
        };
        let idle = !self.pj.upd.busy && crate::updates::free(&self.pj.upd.job);
        let own = v["own"].clone();

        section(ui, "A link", "The address of a model's page on Hugging Face, where most open models are. Its page often has GGUF in its name. The address of one file works too.");
        ui.add_space(TIGHT);
        // (Enter in the box is the button)
        let id = egui::Id::new("own-text");
        let enter = ui.memory(|m| m.has_focus(id)) && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
        let mut go = enter && idle && !self.pj.own.text.trim().is_empty();
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let b = primary(ui, idle && !self.pj.own.text.trim().is_empty(), "Look at it");
                probe("own:look", &b);
                go |= b.clicked();
                let w = ui.available_width();
                let e = ui.add(egui::TextEdit::singleline(&mut self.pj.own.text).id(id).hint_text("huggingface.co/maker/model").margin(pad(PAD, TIGHT)).vertical_align(Align::Center).desired_width(w));
                probe("own:text", &e);
            });
        });
        if go {
            self.own_look(self.pj.own.text.trim().to_string());
        }
        ui.add_space(TIGHT);
        let b = button(ui, true, "Find one on Hugging Face");
        probe("own:find", &b);
        if b.on_hover_text("Opens your browser").clicked() {
            ui.ctx().open_url(egui::OpenUrl::new_tab("https://huggingface.co/models?library=gguf&sort=trending"));
        }
        ui.add_space(WIDE);

        section(ui, "A file on this PC", "A model file you have already: GGUF, or .safetensors for pictures. It stays where it is, and Vabrik never deletes it.");
        ui.add_space(TIGHT);
        ui.horizontal(|ui| {
            let b = button(ui, idle, "Choose a file");
            probe("own:file", &b);
            if b.clicked() && !self.no_picker() {
                self.op(Op::OwnFile, |_| Ok(json!(crate::media::pick_one(super::outside::open_window() as isize, "Choose a model file"))));
            }
            let b = button(ui, idle, "Show the folder");
            probe("own:folder", &b);
            if b.on_hover_text("Where models belong").clicked() {
                self.pj.own.folder = true;
                self.updates_go(&["own-folder"], false, "Looking into the models folder".into());
                self.op(Op::Nothing, |be| open_models(&be.cfg));
            }
        });
        if self.pj.own.folder {
            ui.add_space(TIGHT);
            for (n, t) in ["Put the model's file into the folder that just opened. A folder of its own inside it is fine.", "Come back here and click Look again.", "Click the model in the list below."].iter().enumerate() {
                muted(ui, format!("{}. {}", n + 1, t), 13.0);
            }
            ui.add_space(TIGHT);
            let b = button(ui, idle, "Look again");
            probe("own:again", &b);
            if b.clicked() {
                self.updates_go(&["own-folder"], false, "Looking into the models folder".into());
            }
            let l = list(&own["loose"]);
            if l.is_empty() && idle {
                muted(ui, "No new model file is in the folder.", 12.5);
            }
            for f in l {
                if pick(ui, &format!("loose:{}", str_of(f, "name")), false, true, idle, str_of(f, "name"), &gb(f["size"].as_f64().unwrap_or(0.0)), &[]) {
                    self.pj.own.text = str_of(f, "path").to_string();
                    self.own_look(self.pj.own.text.clone());
                }
            }
        }
        ui.add_space(WIDE);

        // what it is, and how it would run
        if !idle {
            ui.horizontal(|ui| {
                dot(ui, "working");
                muted(ui, Some(str_of(&self.pj.upd.job, "text")).filter(|t| !t.is_empty()).unwrap_or("Looking at it"), 13.0);
            });
            return;
        }
        // (it could not be looked at: the page is unknown, or the updater itself did not get through)
        let bad = own["why"].as_str().filter(|w| !w.is_empty()).map(String::from).or_else(|| self.pj.upd.msg.clone().or_else(|| v["error"].as_str().map(String::from)).filter(|_| self.pj.own.asked));
        if let Some(w) = bad.as_deref() {
            let r = ui.scope(|ui| notice(ui, "error", None, &sentence(w), &[])).response;
            probe("own:why", &r);
            return;
        }
        let m = own["look"].clone();
        if !m.is_object() {
            return;
        }
        heading(ui, str_of(&m, "name"));
        muted(ui, about(&m), 12.5);
        if !str_of(&m, "why").is_empty() {
            let r = ui.scope(|ui| notice(ui, "warn", None, str_of(&m, "why"), &[])).response;
            probe("own:not", &r);
        }
        for o in list(&m["others"]).iter().filter_map(Value::as_str) {
            if pick(ui, &format!("other:{}", o), false, true, true, o, "", &[]) {
                self.pj.own.text = format!("huggingface.co/{}", o);
                self.own_look(o.to_string());
            }
        }
        let builds = list(&m["builds"]);
        if builds.iter().all(|b| b["how"].is_null()) && !builds.is_empty() {
            for b in builds {
                pick(ui, &format!("build:{}", str_of(b, "file")), false, true, false, str_of(b, "file"), &gb(b["size"].as_f64().unwrap_or(0.0)), &[own_note(b, true)]);
            }
            return;
        }
        if builds.is_empty() || !str_of(&m, "why").is_empty() {
            return;
        }
        ui.add_space(TIGHT);
        let on = self.pj.own.file.clone().or_else(|| builds.iter().find(|b| b["best"] == json!(true)).map(|b| str_of(b, "name").to_string())).unwrap_or_default();
        let at = builds.iter().position(|b| b["best"] == json!(true)).unwrap_or(0);
        let some = if self.pj.own.all { 0..builds.len() } else { around(builds.len(), at) };
        for b in &builds[some.clone()] {
            let name = str_of(b, "name");
            if pick(ui, &format!("build:{}", str_of(b, "file")), name == on, true, !b["how"].is_null(), str_of(b, "file"), &right(b), &[own_note(b, builds.len() == 1)]) {
                self.pj.own.file = Some(name.to_string());
            }
        }
        if some.len() < builds.len() {
            let b = button(ui, true, &format!("Show all {} files", builds.len()));
            probe("own:all", &b);
            if b.clicked() {
                self.pj.own.all = true;
            }
        }
        ui.add_space(GAP);
        let one = builds.iter().find(|b| str_of(b, "name") == on);
        // (a file that is on this PC already is not fetched again: films.py)
        let own = one.is_some_and(|b| b["have"].is_string());
        let size = one.filter(|_| !own).and_then(|b| b["size"].as_f64()).unwrap_or(0.0) + m["extra"].as_f64().unwrap_or(0.0);
        let here = builds.iter().all(|b| list(&b["parts"]).is_empty()) || own && size == 0.0;
        if !str_of(&m, "also").is_empty() {
            muted(ui, str_of(&m, "also"), 12.5);
            ui.add_space(TIGHT);
        }
        if let Some((t, _)) = crate::away::space(&v) {
            let r = ui.label(egui::RichText::new(format!("{} on the drive.", t)).font(sans(13.0)).color(TEXT()));
            probe("own:space", &r);
            ui.add_space(TIGHT);
        }
        // (what is made here beside what is fetched needs room too)
        let more = m["room"].as_f64().unwrap_or(0.0);
        let room = here && more == 0.0 || size + more + 15e9 < v["freeGb"].as_f64().unwrap_or(0.0) * 1e9;
        let run = &v["setup"]["run"];
        let free = !run.is_object() || run["done"] == json!(true);
        ui.horizontal(|ui| {
            // (the button says whether it is here already, or what comes down)
            let (t, can) = one.map(|b| own_button(b, &m)).unwrap_or(("Set up".into(), false));
            let b = primary(ui, free && room && can, &t);
            probe("own:go", &b);
            if b.clicked() {
                self.updates_go(&["own-take", &on], true, format!("Setting up {}", str_of(&m, "name")));
                self.pj.own = OwnUi::default();
                self.pj.setup.open = true;
                (self.pj.setup.ticked, self.pj.setup.engine) = (None, None);
            }
            muted(ui, if !free { "Another setup is still going on. This can start after it.".to_string() } else if !room { "15 GB of the drive must stay free: there is not enough room.".into() } else if m["makes"] == json!("pictures") { "Then it makes a trial picture.".into() } else if m["makes"] == json!("videos") { "Then it makes a trial clip of 5 seconds, which takes a few minutes.".into() } else { "Then about 20 to 30 minutes to tune it; longer on a slow PC.".into() }, 12.5);
        });
        ui.add_space(WIDE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// the other boxes of one line (a folder's path, a PC's name, a noted fact) hear Enter by this
    #[test]
    fn enter_in_a_box_of_one_line_is_heard() {
        let ctx = egui::Context::default();
        let (mut t, mut heard) = ("some words".to_string(), 0);
        let key = |pressed| egui::Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: egui::Modifiers::NONE };
        for ev in [vec![], vec![], vec![egui::Event::Text("x".into())], vec![key(true)], vec![key(false)], vec![]] {
            let _ = ctx.run_ui(egui::RawInput { events: ev, ..Default::default() }, |ui| {
                let e = ui.add(egui::TextEdit::singleline(&mut t));
                if t == "some words" {
                    e.request_focus();
                }
                heard += (e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))) as u32;
            });
        }
        assert_eq!((t.contains('x'), heard), (true, 1));
    }
    #[test]
    fn a_model_is_described_in_plain_words() {
        let m = json!({"maker": "unsloth", "params": 35e9, "eyes": {"size": 5}, "licence": "apache-2.0"});
        assert_eq!(about(&m), "From unsloth, 35B parameters, sees pictures, licence apache-2.0");
        assert_eq!(about(&json!({"params": 0})), "");
        assert_eq!(about(&json!({"maker": "unsloth", "makes": "pictures", "familyName": "Z-Image Turbo", "params": 0})), "From unsloth, makes pictures (Z-Image Turbo)");
        assert_eq!(about(&json!({"maker": "unsloth", "makes": "videos", "familyName": "LTX-2.5", "params": 0})), "From unsloth, makes videos with sound (LTX-2.5)");
        let wan = |part: &str| about(&json!({"maker": "city96", "makes": "videos", "familyName": "Wan", "recipe": "wan", "needs": [{"part": part}], "params": 0}));
        assert_eq!((wan("vae_path").as_str(), wan("audio_vae_path").as_str()), ("From city96, makes videos (Wan)", "From city96, makes videos with sound (Wan)"));
        let b = json!({"note": "Fits whole on the graphics card.", "grain": "good", "best": true});
        assert_eq!((own_note(&b, false), own_note(&b, true)), ("Suits this PC best. Fits whole on the graphics card. Quality: good.".into(), "Fits whole on the graphics card. Quality: good.".into()));
        assert_eq!(own_note(&json!({"note": "x", "grain": ""}), false), "x");
        // the best one is always among those shown first
        assert_eq!((around(16, 3), around(16, 0), around(16, 15), around(2, 1), around(0, 0)), (2..6, 0..4, 12..16, 0..2, 0..0));
    }
}
