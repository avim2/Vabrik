// The game kit for Godot: an optional extra (30 Dec 2026). Godot itself, and Blood, a compiled language in which a model writes the parts of
// a game where very much is worked out in every frame. It is never in the setup file and never fetched by itself: where a project uses Godot
// it is suggested once, in one line, and "Not now" holds for that project. The updater fetches, checks and deletes it (updates\gamekit.py);
// here is what the rest of Vabrik knows of it: is it here, which folders use it, what a model is told, what of it may be read.
//   on      the project's models are told how to use it, and its tests are run (finds.rs)
//   no      the owner said "Not now", or switched it off
// Every program that Vabrik starts finds `bgd` and `godot` by name once the kit is here; they are judged like any other command.
use crate::rules::kept;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const FILE: &str = "gamekit.json";
/// what of the kit anybody may read. Not .toolchain\localappdata and tmp: they hold parts of other projects
const OPEN: [&str; 11] = ["docs", "examples", "tool", "api", "native", "template", "addons", "KIT.md", "LICENSE", "THIRD-PARTY.md", ".toolchain/blood-0.0.25/share"];
/// ... and what is started by its full place
const TOOLS: [&str; 4] = ["bgd.cmd", "godot.cmd", "bgd", "godot"];

pub fn home(cfg: &Config) -> PathBuf {
    if cfg.gamekit.as_os_str().is_empty() { cfg.llm_root.join("runtime").join("godot-kit") } else { cfg.gamekit.clone() }
}
/// all four parts are here (the updater writes that down last, part by part)
pub fn here(cfg: &Config) -> bool {
    if cfg.llm_root.as_os_str().is_empty() {
        return false;
    }
    let h = home(cfg);
    h.join("bgd.cmd").is_file() && read_json(&h.join("kit.json")).is_some_and(|k| ["kit", "godot", "blood", "clang"].iter().all(|p| k[p].is_string()))
}
/// the end of PATH, so that nothing of the PC's own is hidden by it
pub fn add(cfg: &Config, env: &mut [(String, String)]) {
    if !here(cfg) {
        return;
    }
    if let Some((_, v)) = env.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case("PATH")) {
        let h = home(cfg).to_string_lossy().into_owned();
        if !std::env::split_paths(v).any(|p| same_path(&p, Path::new(&h))) {
            *v = format!("{}{}{}", v.trim_end_matches(';'), if cfg!(windows) { ';' } else { ':' }, h);
        }
    }
}
/// what its places are called there
pub const KIT: &str = "game kit";
/// its open places, for a command that names one by its full place (freedom.rs reads such a place as its last part)
pub fn places(cfg: &Config) -> Vec<(String, String)> {
    if !here(cfg) {
        return vec![];
    }
    let h = home(cfg);
    OPEN.iter().chain(&TOOLS).map(|p| h.join(crate::os::native(p)).to_string_lossy().into_owned()).map(|p| (KIT.to_string(), if cfg!(windows) { p.replace('/', "\\").to_ascii_lowercase() } else { p })).filter(|(_, p)| p.is_ascii()).collect()
}
/// may a model look at this place without a question?
pub fn open(cfg: &Config, f: &Path) -> bool {
    here(cfg) && OPEN.iter().any(|p| kept(f, &home(cfg).join(crate::os::native(p))))
}

// ---------------------------------------------------------------- which project uses it
/// a Godot project lies in this folder, or one folder below it
pub fn uses(dir: &Path) -> bool {
    let at = |d: &Path| d.join("project.godot").is_file();
    at(dir) || std::fs::read_dir(dir).into_iter().flatten().flatten().take(400).any(|e| e.file_type().is_ok_and(|t| t.is_dir()) && !e.file_name().to_string_lossy().starts_with('.') && at(&e.path()))
}
/// ... or its words name Godot
pub fn named(words: &str) -> bool {
    words.split(|c: char| !c.is_alphanumeric()).any(|w| ["godot", "godot4", "gdscript"].iter().any(|g| w.eq_ignore_ascii_case(g)))
}
fn key(dir: &Path) -> String {
    let p = normalize(dir).to_string_lossy().trim_end_matches(['\\', '/']).to_string();
    if cfg!(windows) { p.to_lowercase() } else { p }
}
fn list(cfg: &Config) -> Value {
    read_json(&cfg.state_dir.join(FILE)).filter(|v| v["folders"].is_object()).unwrap_or(json!({"folders": {}}))
}
/// what the owner said for this folder: yes, no, nothing yet
pub fn said(cfg: &Config, dir: &Path) -> Option<bool> {
    list(cfg)["folders"][key(dir)].as_str().map(|s| s == "on")
}
pub fn put(cfg: &Config, dir: &Path, on: bool) -> Result<(), String> {
    let mut v = list(cfg);
    v["folders"][key(dir)] = json!(if on { "on" } else { "no" });
    crate::store::write_json(&cfg.state_dir.join(FILE), &v).map_err(|e| format!("That could not be saved: {}", e))
}
pub fn on(cfg: &Config, dir: &Path) -> bool {
    said(cfg, dir) == Some(true) && here(cfg)
}

/// for the standing prompt of a model in this folder. `runs`: it may run commands
pub fn told(cfg: &Config, dir: &Path, runs: bool) -> String {
    if !on(cfg, dir) {
        return String::new();
    }
    let h = home(cfg);
    let at = |p: &str| h.join(p).to_string_lossy().into_owned();
    if !runs {
        return format!("Files that end in .blood in this project are written in Blood, a compiled language for Godot. Its guide is {}.", at(&crate::os::native("docs/guide.md")));
    }
    format!(
        "The game kit for Godot is on in this project. It has Godot 4.8 (`godot`) and Blood (`bgd`), a compiled language for the parts of a game where very much is worked out in every frame: crowds, swarms, particles or physics of your own, large maps. With 4,000 moving things it was about eleven times faster than GDScript. Everything else (menus, scenes, a small game, the glue between parts) is quicker to write in GDScript: choose for each part, and say which you chose. Before the first line of Blood read {} from beginning to end; two whole games are in {}. `bgd init` readies a game that is there, once; `bgd new <folder>` begins one; then `bgd check`, `bgd build`, `bgd test`, `bgd run . -- --headless --quit-after 60` and `bgd doc <Class.method>`. Both programs are found by name in every shell here. Never change a file of the kit itself.",
        at(&crate::os::native("docs/guide.md")),
        at("examples")
    )
}

// ---------------------------------------------------------------- the one line that suggests it
/// Where the owner is with it. `st`: what the updater wrote down last. `busy`: its job runs now
#[derive(Debug, PartialEq, Clone)]
pub enum Line {
    /// nothing to say
    None,
    /// nobody has looked yet what there is and what this PC lacks
    Look,
    /// to fetch it
    Get,
    /// it is here from another project
    Use,
    /// it is on its way
    Comes,
    /// it stopped before its end, or it did not work: why
    Again(String),
    /// it is here, and what only the owner can put on a PC is not
    Tools(String),
}
pub fn line(said: Option<bool>, here: bool, wants: bool, st: &Value, busy: bool) -> Line {
    let needs = str_of(st, "needs").to_string();
    match said {
        Some(false) => Line::None,
        None if !wants => Line::None,
        _ if busy => Line::Comes,
        _ if st.is_null() => Line::Look,
        _ if st["offered"] != json!(true) => Line::None,
        None => if here { Line::Use } else { Line::Get },
        Some(true) if !here => match (str_of(st, "why"), st["want"] == json!(true)) {
            ("", true) => Line::Again(String::new()),
            // (deleted since: nobody is asked again)
            ("", false) => Line::None,
            (w, _) => Line::Again(w.trim_end_matches('.').to_string()),
        },
        Some(true) if !needs.is_empty() => Line::Tools(needs),
        Some(true) => match str_of(st, "why") {
            "" => Line::None,
            w => Line::Again(w.trim_end_matches('.').to_string()),
        },
    }
}
/// "Get them": Microsoft's own setup, in a window where the owner agrees to Microsoft's terms or not. Only the window's button calls
/// this; tests learn only what would be opened
pub fn tools(cfg: &Config) -> Result<String, String> {
    let f = cfg.llm_root.join("cpp-tools.cmd");
    if !cfg.test_mode {
        if !f.is_file() {
            return Err(format!("The file that gets them is not where it belongs: {}", f.display()));
        }
        crate::projects::shell_run(&f.to_string_lossy(), "")?;
    }
    Ok(f.to_string_lossy().into_owned())
}
pub fn mb(v: &Value) -> String {
    let n = v.as_u64().unwrap_or(0) as f64 / 1e6;
    if n >= 1000.0 { format!("{:.1} GB", n / 1000.0) } else { format!("{:.0} MB", (n / 10.0).ceil() * 10.0) }
}
pub const TOOLS_WORD: &str = "Microsoft's C++ build tools";
/// a headline, what stands below it, the button for yes. `plain`: for somebody who does not write code
pub fn words(l: &Line, st: &Value, plain: bool) -> (String, String, &'static str) {
    let what = if plain { "It lets the models make a game that stays smooth when very much moves at once." } else { "Godot 4.8 and Blood, a compiled language for the parts of a game where very much moves at once. Models take longer to write it." };
    let needs = str_of(st, "needs");
    let more = if needs.is_empty() { String::new() } else { format!(" It also needs {}, about 3 GB more, which you get from Microsoft.", TOOLS_WORD) };
    match l {
        Line::Get => ("There is an extra for games made with Godot".into(), format!("{} {} to download, {} on the drive.{}", what, mb(&st["left"]), mb(&st["disk"]), more), "Get it"),
        Line::Use => ("Use the game kit for Godot in this project?".into(), format!("{} It is on this PC already.{}", what, more), "Use it"),
        Line::Again(w) if w.is_empty() => ("The game kit for Godot is not all here yet".into(), format!("{} are left to download.", mb(&st["left"])), "Go on"),
        Line::Again(w) => ("The game kit for Godot did not work out".into(), format!("{}{}.", w.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default(), w.chars().skip(1).collect::<String>()), "Try again"),
        Line::Tools(_) => (format!("The game kit still needs {}", TOOLS_WORD), "A window opens in which Microsoft's own setup puts them on this PC, about 3 GB. Until then models use Godot without Blood.".into(), "Get them"),
        Line::Comes => ("The game kit for Godot is on its way".into(), String::new(), "Stop"),
        Line::None | Line::Look => Default::default(),
    }
}

impl crate::core::Shared {
    /// the updater's last look at it
    pub fn kit_state(&self) -> Value {
        self.updates_part("gamekit")
    }
    pub fn kit_busy(&self) -> bool {
        self.updates_job()["what"].as_str().is_some_and(|w| w == GETS)
    }
    /// what the line says for a folder; `words`: what the project or chat is about
    pub fn kit_line(&self, dir: &Path, words: &str) -> Line {
        let said = said(&self.cfg, dir);
        if said == Some(false) || !cfg!(windows) || off_pc(dir) {
            return Line::None;
        }
        line(said, here(&self.cfg), said.is_some() || uses(dir) || named(words), &self.kit_state(), self.kit_busy())
    }
    /// the owner's answer to it, or the project's switch
    pub fn kit_put(self: &std::sync::Arc<Self>, dir: &Path, on: bool) -> Result<(), String> {
        put(&self.cfg, dir, on)?;
        // (a model that is idle starts anew with what it is told now; one at work when it is done: context.rs)
        self.room_at.store(now_ms(), std::sync::atomic::Ordering::SeqCst);
        self.close_idle();
        self.emit(json!({"t": "gamekit"}));
        Ok(())
    }
    pub fn kit_get(self: &std::sync::Arc<Self>) -> Result<(), String> {
        self.updates_run(&["gamekit-get"], false, false, GETS)
    }
    pub fn kit_look(self: &std::sync::Arc<Self>) -> Result<(), String> {
        self.updates_run(&["gamekit"], false, false, "Looking at the game kit")
    }
    pub fn kit_drop(self: &std::sync::Arc<Self>) -> Result<(), String> {
        self.updates_run(&["gamekit-drop"], false, false, "Deleting the game kit")
    }
}
/// what the job is called while it runs
const GETS: &str = "Downloading the game kit";

#[cfg(test)]
mod tests {
    use super::*;

    fn there() -> (PathBuf, Config) {
        let d = std::env::temp_dir().join(format!("od-gk-{}", rand_hex(5)));
        let cfg = Config { llm_root: d.join("v"), state_dir: d.join("v").join("app").join("state"), ..Default::default() };
        for f in ["docs/guide.md", "bgd.cmd", ".toolchain/tmp/other/secret.blood", ".toolchain/blood-0.0.25/share/core.blood", ".toolchain/localappdata/x.txt", "kit.json"] {
            let f = home(&cfg).join(crate::os::native(f));
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, "{}").unwrap();
        }
        std::fs::create_dir_all(d.join("game").join("src")).unwrap();
        std::fs::create_dir_all(&cfg.state_dir).unwrap();
        (d, cfg)
    }
    fn whole(cfg: &Config) {
        std::fs::write(home(cfg).join("kit.json"), r#"{"kit":"a","godot":"b","blood":"c","clang":"d"}"#).unwrap();
    }

    #[test]
    fn it_counts_only_when_all_of_it_is_here() {
        let (d, cfg) = there();
        let env = || vec![("Path".to_string(), "C:\\a;".to_string()), ("X".into(), "1".into())];
        let mut e = env();
        add(&cfg, &mut e);
        assert!(!here(&cfg) && e == env() && places(&cfg).is_empty() && !here(&Config::default()));
        whole(&cfg);
        add(&cfg, &mut e);
        let one = e[0].1.clone();
        add(&cfg, &mut e);
        assert!(here(&cfg) && one.starts_with("C:\\a") && one.ends_with("godot-kit") && e[0].1 == one, "{}", one);
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn its_own_words_may_be_read_and_other_projects_parts_not() {
        let (d, cfg) = there();
        let f = |p: &str| home(&cfg).join(crate::os::native(p));
        assert!(!open(&cfg, &f("docs/guide.md")));
        whole(&cfg);
        assert!(open(&cfg, &f("docs/guide.md")) && open(&cfg, &f("docs")) && open(&cfg, &f(".toolchain/blood-0.0.25/share/core.blood")));
        for p in [".toolchain/tmp/other/secret.blood", ".toolchain/localappdata/x.txt", "", "docs/../.toolchain/tmp/other/secret.blood", "../../app/state/x.json", "docs2/x"] {
            assert!(!open(&cfg, &f(p)), "{}", p);
        }
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn a_project_uses_godot_by_its_files_or_its_words() {
        let (d, _) = there();
        let g = d.join("game");
        assert!(!uses(&g) && !uses(&d.join("nowhere")));
        std::fs::write(g.join("src").join("project.godot"), "").unwrap();
        assert!(uses(&g) && uses(&g.join("src")) && !uses(&d));
        assert!(named("Make me a game with Godot 4") && named("a GDScript file") && !named("waiting for Godots") && !named("") && !named("a game in Unity"));
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn an_answer_holds_for_its_folder_alone() {
        let (d, cfg) = there();
        let (a, b) = (d.join("game"), d.join("other"));
        assert!(said(&cfg, &a).is_none() && told(&cfg, &a, true).is_empty());
        put(&cfg, &a, false).unwrap();
        assert!(said(&cfg, &a) == Some(false) && said(&cfg, &b).is_none());
        put(&cfg, &a, true).unwrap();
        assert!(said(&cfg, &a) == Some(true) && !on(&cfg, &a) && told(&cfg, &a, true).is_empty(), "nothing is told of what is not here");
        whole(&cfg);
        let (r, l) = (told(&cfg, &a, true), told(&cfg, &a, false));
        assert!(on(&cfg, &a.join("..").join("game")) && r.contains("bgd init") && r.contains("guide.md") && r.contains("quicker to write in GDScript") && l.contains("guide.md") && !l.contains("bgd") && told(&cfg, &b, true).is_empty());
        std::fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn the_line_says_what_comes_next_and_then_nothing() {
        let st = |x: Value| {
            let mut v = json!({"offered": true, "left": 568_000_000u64, "size": 568_000_000u64, "disk": 700_000_000u64, "needs": "", "why": "", "want": false});
            x.as_object().unwrap().iter().for_each(|(k, y)| v[k] = y.clone());
            v
        };
        let s = st(json!({}));
        assert_eq!(line(None, false, false, &s, false), Line::None);
        assert_eq!(line(None, false, true, &Value::Null, false), Line::Look);
        assert_eq!(line(None, false, true, &s, false), Line::Get);
        assert_eq!(line(None, true, true, &s, false), Line::Use);
        assert_eq!(line(None, false, true, &st(json!({"offered": false})), false), Line::None);
        for w in [Value::Null, s.clone(), st(json!({"why": "x", "needs": "y"}))] {
            assert_eq!(line(Some(false), false, true, &w, true), Line::None, "\"Not now\" holds");
        }
        assert_eq!(line(Some(true), false, true, &s, true), Line::Comes);
        assert_eq!(line(Some(true), false, true, &st(json!({"want": true})), false), Line::Again(String::new()));
        assert_eq!(line(Some(true), false, true, &st(json!({"why": "no room.", "want": true})), false), Line::Again("no room".into()));
        assert_eq!(line(Some(true), false, true, &s, false), Line::None, "deleted: nobody is asked again");
        assert_eq!(line(Some(true), true, true, &st(json!({"needs": "the Windows SDK"})), false), Line::Tools("the Windows SDK".into()));
        assert_eq!(line(Some(true), true, true, &s, false), Line::None);
        // every line has a headline and a button, and names its size before anybody says yes
        for l in [Line::Get, Line::Use, Line::Again(String::new()), Line::Again("no room".into()), Line::Tools("x".into()), Line::Comes] {
            for p in [true, false] {
                let (h, t, b) = words(&l, &st(json!({"needs": "x"})), p);
                assert!(!h.is_empty() && !b.is_empty() && h.chars().count() <= 60 && t.chars().count() <= 330 && !t.contains(" \u{b7} "), "{} {}", h, t);
            }
        }
        let (_, t, _) = words(&Line::Get, &s, true);
        assert!(t.contains("570 MB to download, 700 MB on the drive") && !t.contains("Microsoft") && !t.contains("Blood"), "{}", t);
        assert!(words(&Line::Get, &st(json!({"needs": "x"})), true).1.contains("Microsoft"));
    }

    /// Microsoft's part: a file that asks before it does anything, agrees to nothing for its owner, comes along with Vabrik, and is opened
    /// by the window alone
    #[test]
    fn the_file_for_microsofts_build_tools() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let t = std::fs::read_to_string(root.join("installer").join("cpp-tools.cmd")).unwrap();
        assert!(t.matches('\n').count() == t.matches("\r\n").count() && t.lines().count() > 10, "Windows line ends");
        let (asks, gets) = (t.find("choice /c YN").unwrap(), t.find("winget install").unwrap());
        assert!(asks < gets && t.contains("licence terms: https://") && !t.contains("accept-") && !t.contains("--silent") && !t.contains("--quiet"), "{}", t);
        // (winget's own error codes are negative numbers, which "if errorlevel 1" takes for a success)
        assert!(t[gets..].contains("if not \"%errorlevel%\"==\"0\"") && !t[gets..].contains("\r\nif errorlevel"), "a failure is said");
        let list = std::fs::read_to_string(root.join("installer").join("make.py")).unwrap();
        assert!(list.contains("(\"desk:installer/cpp-tools.cmd\", \"cpp-tools.cmd\", ())") && list.contains("(\"desk:updates/gamekit.py\", \"desk/updates/gamekit.py\", ())"));
        let mut calls = vec![];
        for d in [root.join("src"), root.join("src").join("ui")] {
            for e in std::fs::read_dir(d).unwrap().flatten().filter(|e| e.path().extension().is_some_and(|x| x == "rs")) {
                if std::fs::read_to_string(e.path()).unwrap().contains(concat!("gamekit::", "tools(")) {
                    calls.push(e.file_name().to_string_lossy().into_owned());
                }
            }
        }
        assert_eq!(calls, ["kitui.rs"]);
    }
}
