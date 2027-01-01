// Skills: instructions for one kind of work, kept as a folder with a SKILL.md in it (a head with name and description, then the
// words), the way Claude Code, Codex and others keep them. Vabrik reads those that are there already: in the folder a chat works in
// (.claude\skills, .agents\skills), the ones the owner keeps for all folders in the same places of their own account, and Vabrik's own.
// The owner uses one by naming it in a message ($name): its words go along with that message (shorts.rs), or in a role's instructions: then
// that role has it with every task. A model finds one by itself with the tool `skill`: it knows their names and what each is for.
//
// What is fixed (docs/SECURITY.md, rule 35):
//   - words that came with a folder are other people's. No model is told of a folder's skills before the owner switched that on for this folder.
//   - a new one is saved only after the owner's yes, with all of it on the card (in Auto+ without it, with Undo). It goes into Vabrik's own
//     folder and nowhere else, and a model changes none of the owner's or a folder's.
//   - nothing in a skill is run by Vabrik. What the model does because of it goes through the cards like everything else, and a further file
//     of a skill is read only from inside its folder.
use crate::core::Shared;
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::toolbox::{Answer, Here, Part, Tool};
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const NAME: &str = "skill";
pub const TOOL: Tool = Tool {
    name: NAME,
    label: "Skills",
    about: "Instructions the user keeps for one kind of work. If a task fits one, read it before you begin: give its name. With text it saves a new one; do that only when the user asks for it.",
    parts: &[
        Part { name: "name", kind: "string", about: "Which one. Without it you get the list", must: false, only: &[] },
        Part { name: "file", kind: "string", about: "A further file of that skill, as it names it", must: false, only: &[] },
        Part { name: "about", kind: "string", about: "New one: when to use it, in one sentence", must: false, only: &[] },
        Part { name: "text", kind: "string", about: "New one: the instructions, complete: steps, commands, what to watch out for", must: false, only: &[] },
    ],
    writes: "Saves a skill",
    fits: |_: &Here| false,
    run: |_: &Value, _: &Here| -> Result<Answer, String> { Err("There are no skills here.".into()) },
};

pub struct Skill {
    pub name: String,
    pub about: String,
    pub dir: PathBuf,
    /// "this folder", "yours" or "Vabrik"
    pub from: &'static str,
}
const PLACES: [&str; 2] = [".claude", ".agents"];
const MOST: usize = 200;
/// a skill's words go along up to so many letters; the model reads the rest itself
pub const LONG: usize = 30_000;

/// the head of a SKILL.md and what stands behind it: (name, description, words)
pub fn read(text: &str) -> (String, String, &str) {
    let t = text.trim_start_matches('\u{feff}');
    let Some(rest) = t.strip_prefix("---").and_then(|r| r.split_once('\n')).filter(|x| x.0.trim().is_empty()).map(|x| x.1) else { return (String::new(), String::new(), t.trim()) };
    let Some(end) = rest.split_inclusive('\n').scan(0, |at, l| {
        let a = *at;
        *at += l.len();
        Some((a, l))
    }).find(|(_, l)| l.trim_end() == "---").map(|x| x.0) else { return (String::new(), String::new(), t.trim()) };
    let (mut name, mut about, mut into) = (String::new(), String::new(), false);
    for l in rest[..end].lines() {
        // (a long description goes on in lines that are moved in)
        if l.starts_with([' ', '\t']) {
            if into {
                about = format!("{} {}", about, l.trim()).trim().to_string();
            }
            continue;
        }
        into = false;
        let Some((k, v)) = l.split_once(':') else { continue };
        let v = v.trim();
        let v = v.strip_prefix(['"', '\'']).and_then(|x| x.strip_suffix(['"', '\''])).unwrap_or(v);
        match k.trim() {
            "name" => name = v.into(),
            "description" => {
                about = if matches!(v, ">" | "|" | ">-" | "|-") { String::new() } else { v.into() };
                into = true;
            }
            _ => {}
        }
    }
    (name, about, rest[(end + 3).min(rest.len())..].trim_start_matches('-').trim())
}
/// as it is written behind the $: letters, digits, - and _
fn plain_name(s: &str) -> String {
    let t: String = s.trim().chars().map(|c| if c.is_alphanumeric() || matches!(c, '-' | '_' | '.') { c } else { '-' }).collect();
    t.trim_matches('-').chars().take(60).collect()
}
/// where a skill's text is. One that came with a folder (`<folder>/.claude/skills/<name>`) has it in that folder: a SKILL.md there that is a link to
/// anywhere else would give a model any file of the owner's
fn text_at(d: &Path, from: &str) -> std::io::Result<PathBuf> {
    let p = d.join("SKILL.md");
    if from != HERE {
        return Ok(p);
    }
    let (real, home) = (std::fs::canonicalize(&p)?, std::fs::canonicalize(d.ancestors().nth(3).unwrap_or(d))?);
    if under(&real, &home) && crate::egress::secret_name(&real.to_string_lossy()).is_none() { Ok(real) } else { Err(std::io::Error::other("it lies outside of its folder")) }
}
/// the one in this folder
pub fn one(d: &Path, from: &'static str) -> Option<Skill> {
    let t = std::fs::read(text_at(d, from).ok()?).ok()?;
    let t = String::from_utf8_lossy(&t[..t.len().min(1 << 20)]).into_owned();
    let (n, about, _) = read(&t);
    let name = plain_name(if n.is_empty() { d.file_name().and_then(|n| n.to_str()).unwrap_or("") } else { &n });
    (!name.is_empty()).then(|| Skill { name, about: crate::projects::one_line(&about, 300), dir: d.to_path_buf(), from })
}
pub fn of(root: &Path, from: &'static str, out: &mut Vec<Skill>) {
    let mut l: Vec<PathBuf> = std::fs::read_dir(root).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join("SKILL.md").is_file()).take(MOST).collect();
    l.sort();
    for d in l {
        // (the one nearest to the work wins)
        if let Some(s) = one(&d, from).filter(|n| !out.iter().any(|s| s.name.eq_ignore_ascii_case(&n.name))) {
            out.push(s);
        }
    }
}
/// those that can be named in a chat of this folder; `home`: the owner's own folder
pub fn list(cfg: &Config, folder: Option<&Path>, home: Option<&Path>) -> Vec<Skill> {
    let mut out = vec![];
    for (at, from) in [(folder, HERE), (home, "yours")] {
        for p in at.into_iter().flat_map(|a| PLACES.iter().map(move |p| a.join(p).join("skills"))) {
            of(&p, from, &mut out);
        }
    }
    of(&cfg.state_dir.join("skills"), "Vabrik", &mut out);
    for s in crate::plugins::skills(cfg) {
        if !out.iter().any(|x| x.name.eq_ignore_ascii_case(&s.name)) {
            out.push(s);
        }
    }
    out
}
/// the owner's own folder; a trial copy of Vabrik has none
pub fn home(cfg: &Config) -> Option<PathBuf> {
    if cfg.test_mode {
        return None;
    }
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from).filter(|p| p.is_dir())
}
/// what the model gets of one
pub fn words(s: &Skill) -> Result<String, String> {
    let t = text_at(&s.dir, s.from).and_then(std::fs::read).map_err(|e| format!("The skill {} cannot be read: {}", s.name, e))?;
    let t = String::from_utf8_lossy(&t).into_owned();
    let w = read(&t).2;
    let mut o: String = w.chars().take(LONG).collect();
    if o.len() < w.len() {
        o.push_str("\n(It goes on in SKILL.md.)");
    }
    Ok(o)
}

// ------------------------------------------------------------------------------------------------ which ones models may find

fn switches(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("skills.json")
}
fn key(p: &Path) -> String {
    let t = os_words(p);
    if cfg!(windows) { t.to_lowercase() } else { t }
}
fn os_words(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches(['\\', '/']).to_string()
}
fn has(v: &Value, k: &str) -> bool {
    v.as_array().is_some_and(|l| l.iter().any(|x| x.as_str() == Some(k)))
}
/// may models find this one by themselves?
fn found(v: &Value, s: &Skill, folder: Option<&Path>) -> bool {
    if s.from == HERE { folder.is_some_and(|f| has(&v["folders"], &key(f))) } else { !has(&v["off"], &key(&s.dir)) }
}
const HERE: &str = "this folder";
const OWN: &str = "Vabrik";
/// the folder that a copy of it was made from (a role's, or a chat's own copy: place.rs), read from what git keeps there
pub fn main_of(cwd: &Path) -> PathBuf {
    let t = std::fs::read_to_string(cwd.join(".git")).ok().filter(|t| t.len() < 4000);
    let at = t.as_deref().and_then(|t| t.trim().strip_prefix("gitdir:")).map(|t| t.trim().replace('\\', "/"));
    at.and_then(|t| t.find("/.git/worktrees/").map(|i| PathBuf::from(crate::os::native(&t[..i])))).filter(|p| p.is_dir()).unwrap_or_else(|| cwd.to_path_buf())
}
/// those that a model working in this folder may find by itself
pub fn open(cfg: &Config, cwd: &Path) -> Vec<Skill> {
    let v = crate::store::read_state(&switches(cfg), Value::is_object).unwrap_or(Value::Null);
    let d = main_of(cwd);
    list(cfg, Some(&d), home(cfg).as_deref()).into_iter().filter(|s| found(&v, s, Some(&d))).collect()
}
/// their names and what each is for, for the words a model is told about the tool
pub fn told(cfg: &Config, cwd: &Path, most: usize) -> String {
    lines(&open(cfg, cwd), most)
}
fn lines(l: &[Skill], most: usize) -> String {
    let (mut o, mut n) = (String::new(), 0);
    for s in l {
        let t = format!("\n- {}: {}", s.name, one_line(&s.about, 110));
        if o.len() + t.len() > most {
            break;
        }
        o.push_str(&t);
        n += 1;
    }
    if n < l.len() {
        o.push_str(&format!("\n({} more: call it without a name.)", l.len() - n));
    }
    o
}
/// the skills that a role's instructions name ($name), whole, for what it is told with every task
pub fn of_role(cfg: &Config, cwd: &Path, job: &str) -> String {
    let named = crate::atnames::names(job, '$');
    if named.is_empty() {
        return String::new();
    }
    let all = list(cfg, Some(&main_of(cwd)), home(cfg).as_deref());
    let mut o: Vec<String> = vec![];
    for s in all.iter().filter(|s| named.iter().any(|n| s.name.eq_ignore_ascii_case(n))).take(5) {
        if let Ok(w) = words(s) {
            o.push(format!("The skill \"{}\" that your instructions name:\n{}", s.name, w));
        }
    }
    o.join("\n\n")
}
/// the further files of a skill, as its words name them
fn further(d: &Path) -> Vec<String> {
    fn walk(root: &Path, d: &Path, deep: usize, o: &mut Vec<String>) {
        let mut l: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().collect();
        l.sort_by_key(|e| e.file_name());
        for e in l {
            let (p, Ok(t)) = (e.path(), e.file_type()) else { continue };
            if o.len() >= 40 || e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if t.is_dir() && deep > 0 {
                walk(root, &p, deep - 1, o);
            } else if t.is_file() {
                if let Ok(r) = p.strip_prefix(root) {
                    o.push(r.to_string_lossy().replace('\\', "/"));
                }
            }
        }
    }
    let mut o = vec![];
    walk(d, d, 3, &mut o);
    o.retain(|f| f != "SKILL.md" && f != BEFORE);
    o
}
/// one of them, for a model: a text inside the skill's own folder
fn further_one(s: &Skill, file: &str) -> Result<String, String> {
    let no = || format!("The skill {} has no text file \"{}\". It has: {}.", s.name, one_line(file, 100), Some(further(&s.dir).join(", ")).filter(|t| !t.is_empty()).unwrap_or("none".into()));
    let p = std::fs::canonicalize(s.dir.join(crate::os::native(file.trim()))).map_err(|_| no())?;
    let d = std::fs::canonicalize(&s.dir).map_err(|_| no())?;
    if !under(&p, &d) || !p.is_file() || p.metadata().is_ok_and(|m| m.len() > 2 << 20) {
        return Err(no());
    }
    let b = std::fs::read(&p).map_err(|_| no())?;
    if b.contains(&0) {
        return Err(format!("{} is no text. It lies in {}.", one_line(file, 100), s.dir.display()));
    }
    Ok(String::from_utf8_lossy(&b).into_owned())
}

// ------------------------------------------------------------------------------------------------ Vabrik's own

/// what a changed one said before, for Undo
const BEFORE: &str = "SKILL.before.md";
fn own_dir(cfg: &Config, name: &str) -> PathBuf {
    cfg.state_dir.join("skills").join(name)
}
/// a name as a folder can have it, or none
fn own_name(n: &str) -> Result<String, String> {
    let n = plain_name(n.trim().trim_start_matches('$')).to_lowercase().replace('.', "-");
    let n = n.trim_matches('-').to_string();
    const NOT: [&str; 7] = ["con", "prn", "aux", "nul", "com1", "lpt1", "skill"];
    if n.is_empty() || NOT.contains(&n.as_str()) { Err("It needs a short name, such as release-notes.".into()) } else { Ok(n) }
}
fn save(cfg: &Config, name: &str, about: &str, text: &str) -> Result<(), String> {
    let d = own_dir(cfg, name);
    let f = d.join("SKILL.md");
    let bad = |e: std::io::Error| format!("The skill could not be saved: {}", e);
    std::fs::create_dir_all(&d).map_err(bad)?;
    if f.is_file() {
        std::fs::copy(&f, d.join(BEFORE)).map_err(bad)?;
    } else {
        let _ = std::fs::remove_file(d.join(BEFORE));
    }
    std::fs::write(&f, whole(name, about, text)).map_err(bad)
}
/// as it stands in the file
fn whole(name: &str, about: &str, text: &str) -> String {
    format!("---\nname: {}\ndescription: \"{}\"\n---\n{}\n", name, one_line(about, 300).replace('"', "'"), text.trim())
}
/// one that a model saved, as its call says it: what "Undo" beside it may take back
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub name: String,
    about: String,
    text: String,
    /// it took the place of one that was there
    over: bool,
}
/// what the tool saved, for the line with Undo
pub fn kept(tool: &str, args: &Value, result: &str) -> Option<Saved> {
    if tool.rsplit("__").next() != Some(NAME) {
        return None;
    }
    let (name, more) = result.strip_prefix("Saved as the skill \"").and_then(|t| t.split_once('"'))?;
    Some(Saved { name: name.into(), about: str_of(args, "about").into(), text: str_of(args, "text").into(), over: more.starts_with(OVER) })
}
const OVER: &str = ", in place of the one before";

impl Shared {
    fn say_skills(&self) {
        self.emit(json!({"t": "skills"}));
    }
    /// for the Notes page: every skill that is there, and what is in the folder of the chat or project that is open
    pub fn skills_view(&self, dir: Option<&Path>) -> Value {
        let v = crate::store::read_state(&switches(&self.cfg), Value::is_object).unwrap_or(Value::Null);
        let d = dir.map(main_of);
        let l: Vec<Value> = list(&self.cfg, d.as_deref(), home(&self.cfg).as_deref()).iter().map(|s| json!({"name": s.name, "about": s.about, "from": s.from, "own": s.from == OWN, "dir": s.dir.to_string_lossy(), "on": found(&v, s, d.as_deref()), "files": further(&s.dir).len()})).collect();
        let here = d.filter(|_| l.iter().any(|s| s["from"] == json!(HERE))).map(|d| json!({"path": d.to_string_lossy(), "name": d.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), "on": has(&v["folders"], &key(&d))}));
        json!({"list": l, "folder": here})
    }
    /// may models find it by themselves: one skill by its folder, or all of a folder that people work in
    pub fn skills_set(&self, at: &str, folder: bool, on: bool) -> Result<(), String> {
        let f = switches(&self.cfg);
        let mut v = crate::store::read_to_change(&f, Value::is_object)?.unwrap_or(json!({}));
        let (k, w) = (key(Path::new(at)), if folder { "folders" } else { "off" });
        let mut l: Vec<String> = v[w].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).filter(|x| *x != k).collect();
        if on == folder {
            l.push(k);
        }
        v[w] = json!(l);
        crate::store::write_json(&f, &v).map_err(|e| e.to_string())?;
        self.say_skills();
        Ok(())
    }
    /// the owner writes or changes one of Vabrik's own; `old`: the name it had
    pub fn skill_save(&self, old: Option<&str>, name: &str, about: &str, text: &str) -> Result<String, String> {
        let n = own_name(name)?;
        if text.trim().is_empty() {
            return Err("Write what a model should do.".into());
        }
        if about.trim().is_empty() {
            return Err("Say when to use it. Models choose by that.".into());
        }
        if old != Some(n.as_str()) && own_dir(&self.cfg, &n).join("SKILL.md").is_file() {
            return Err(format!("There is already a skill \"{}\". Choose another name.", n));
        }
        save(&self.cfg, &n, about, text)?;
        if let Some(o) = old.filter(|o| *o != n) {
            self.skill_drop(o)?;
        }
        self.say_skills();
        Ok(n)
    }
    /// all of one that is Vabrik's own, to change it: name, when to use it, words
    pub fn skill_text(&self, name: &str) -> Result<Value, String> {
        let t = std::fs::read_to_string(own_dir(&self.cfg, &own_name(name)?).join("SKILL.md")).map_err(|e| format!("It cannot be read: {}", e))?;
        let (n, about, w) = read(&t);
        Ok(json!({"name": n, "about": about, "text": w}))
    }
    /// takes one of Vabrik's own away. (Only what Vabrik wrote: a folder with more in it stays)
    pub fn skill_drop(&self, name: &str) -> Result<(), String> {
        let d = own_dir(&self.cfg, &own_name(name)?);
        std::fs::remove_file(d.join("SKILL.md")).map_err(|e| format!("It could not be deleted: {}", e))?;
        let _ = std::fs::remove_file(d.join(BEFORE));
        let _ = std::fs::remove_dir(&d);
        self.say_skills();
        Ok(())
    }
    /// "Undo" beside one that a model saved: gone, or as it was before. Only while the file still says what that call saved: the line stays in
    /// the chat, and by the next day the skill may be the owner's own again
    pub fn skill_undo(&self, s: &Saved) -> Result<(), String> {
        let d = own_dir(&self.cfg, &own_name(&s.name)?);
        if std::fs::read_to_string(d.join("SKILL.md")).ok().as_deref() != Some(&whole(&s.name, &s.about, &s.text)) {
            return Err("It was taken back or changed since, so nothing was done.".into());
        }
        if !d.join(BEFORE).is_file() {
            return if s.over { Err("What stood there before is no longer kept. You can change or delete the skill under Settings, About you, Skills.".into()) } else { self.skill_drop(&s.name) };
        }
        std::fs::rename(d.join(BEFORE), d.join("SKILL.md")).map_err(|e| format!("It could not be brought back: {}", e))?;
        self.say_skills();
        Ok(())
    }

    /// is there one for this model, or did the owner ask it to save one (/skill)?
    pub(crate) fn skills_here(&self, lid: u64) -> bool {
        let (cwd, asked) = {
            let c = self.lock();
            let Some(l) = c.lives.get(&lid).filter(|l| l.remote.is_none()) else { return false };
            (l.cwd.clone(), l.id.as_ref().is_some_and(|i| c.index["chats"][i]["skill"] == json!(true)))
        };
        asked || !open(&self.cfg, Path::new(&cwd)).is_empty()
    }
    pub(crate) fn skill_call(self: &Arc<Self>, lid: u64, p: &Value) -> Value {
        match self.skill_tool(lid, p) {
            Ok(t) => json!({"text": t}),
            Err(e) => json!({"text": e, "isError": true}),
        }
    }
    fn skill_tool(self: &Arc<Self>, lid: u64, p: &Value) -> Result<String, String> {
        let (kind, sid, cwd, free, window) = {
            let c = self.lock();
            let l = c.lives.get(&lid).filter(|l| l.remote.is_none()).ok_or("The chat is closed.")?;
            let sid = l.id.clone().unwrap_or_default();
            let free = crate::freedom::holds(&self.cfg, Path::new(&l.cwd), crate::freedom::locked(&c.projects, l.kind.project().unwrap_or("")), self.freedom_of(&c, Some(&l.kind), &sid));
            (l.kind.clone(), sid, l.cwd.clone(), free, l.ctx_window)
        };
        let room = (window as usize * 3 / 8).clamp(3_000, 60_000);
        let name = str_of(p, "name").trim().trim_start_matches('$').to_string();
        let l = open(&self.cfg, Path::new(&cwd));
        if !str_of(p, "text").trim().is_empty() {
            if !Shared::may_ask(&kind) {
                return Err("Only a chat's own model and a project's architect can save a skill. Put the instructions in your report.".into());
            }
            if self.chat_row(&sid).is_some_and(|r| crate::timed::by_the_clock(Path::new(str_of(&r, "file")))) {
                return Err("This turn was started by the clock, and such a turn saves no skill. Say in your answer what you would save.".into());
            }
            let n = own_name(&name)?;
            let (about, text) = (one_line(str_of(p, "about"), 300), str_of(p, "text").trim());
            if about.is_empty() {
                return Err("about is missing: when to use it, in one sentence. Models choose by that.".into());
            }
            if text.chars().count() > LONG {
                return Err(format!("That is too long: at most {} letters.", LONG));
            }
            // (one of the owner's or the folder's with that name would hide it, and it is not a model's to change)
            if let Some(s) = list(&self.cfg, Some(&main_of(Path::new(&cwd))), home(&self.cfg).as_deref()).iter().find(|s| s.name.eq_ignore_ascii_case(&n) && s.from != OWN) {
                return Err(format!("There is a skill \"{}\" already, in {}. Choose another name.", n, s.dir.display()));
            }
            let there = own_dir(&self.cfg, &n).join("SKILL.md").is_file();
            if free != Freedom::Plus {
                let card = json!({"id": format!("own-{}", rand_hex(6)), "tool": NAME, "input": {"question": format!("${}: {}\n\n{}", n, about, text), "name": n, "changes": there}, "cwd": cwd, "at": now_ms(), "warn": [], "always": null,
                    "never": "Saving a skill is asked about each time, unless this chat is set to Auto+."});
                if self.own_card(lid, &card, None) != "allow" {
                    return Err("The user did not want this saved. Do not save it again unless they ask for it.".into());
                }
            }
            save(&self.cfg, &n, &about, text)?;
            self.say_skills();
            return Ok(format!("Saved as the skill \"{}\"{}. The user can use it in any chat by writing ${}, and models find it by themselves.", n, if there { OVER } else { "" }, n));
        }
        if name.is_empty() {
            return if l.is_empty() { Ok("There are no skills here yet.".into()) } else { Ok(format!("The skills here:{}", lines(&l, room))) };
        }
        let s = l.iter().find(|s| s.name.eq_ignore_ascii_case(&name)).ok_or_else(|| format!("There is no skill \"{}\" here.{}", one_line(&name, 60), if l.is_empty() { String::new() } else { format!(" There are:{}", lines(&l, 1500)) }))?;
        let file = str_of(p, "file").trim();
        let (what, t) = if file.is_empty() { (format!("The skill \"{}\"", s.name), words(s)?) } else { (format!("{} of the skill \"{}\"", one_line(file, 100), s.name), further_one(s, file)?) };
        let more = if file.is_empty() { further(&s.dir) } else { vec![] };
        let cut = t.chars().count() > room;
        let mut o = format!("{} ({}):\n{}", what, match s.from { HERE => "it came with this folder", "a plugin" => "it came with a plugin", _ => "the user keeps it" }, t.chars().take(room).collect::<String>());
        if cut {
            o.push_str("\n(cut here: there is no room for all of it)");
        }
        if !more.is_empty() {
            o.push_str(&format!("\n\nFurther files of it, in {} (read them with file): {}", s.dir.display(), more.join(", ")));
        }
        Ok(o)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn models_find_the_owners_and_a_folders_only_when_it_is_switched_on() {
        let d = std::env::temp_dir().join(format!("vabrik-skills-on-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut c = Config::from_env();
        (c.state_dir, c.test_mode) = (d.join("state"), true);
        let put = |p: PathBuf, n: &str| {
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("SKILL.md"), format!("---\nname: {}\ndescription: about {}\n---\nDo {}.\n", n, n, n)).unwrap();
        };
        let work = d.join("work");
        put(work.join(".claude").join("skills").join("theirs"), "theirs");
        put(c.state_dir.join("skills").join("mine"), "mine");
        let names = |c: &Config| open(c, &work).iter().map(|s| s.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(&c), ["mine"]);
        crate::store::write_json(&switches(&c), &json!({"folders": [key(&work)], "off": [key(&c.state_dir.join("skills").join("mine"))]})).unwrap();
        assert_eq!(names(&c), ["theirs"]);
        assert_eq!(told(&c, &work, 900), "\n- theirs: about theirs");
        // (a copy that git made of the folder counts as the folder)
        let copy = d.join("copy");
        std::fs::create_dir_all(&copy).unwrap();
        std::fs::create_dir_all(work.join(".git").join("worktrees").join("copy")).unwrap();
        std::fs::write(copy.join(".git"), format!("gitdir: {}/.git/worktrees/copy\n", work.to_string_lossy().replace('\\', "/"))).unwrap();
        assert_eq!(open(&c, &copy).len(), 1);
        assert_eq!(of_role(&c, &copy, "You write. Use $theirs and $5."), "The skill \"theirs\" that your instructions name:\nDo theirs.");
        assert_eq!(of_role(&c, &copy, "You write."), "");
        let _ = std::fs::remove_dir_all(&d);
    }
    /// a repository's SKILL.md may be a link: to a file of its own, not to one elsewhere on this PC, nor to one of keys
    #[test]
    fn a_folders_skill_is_no_way_to_a_file_elsewhere() {
        let d = std::env::temp_dir().join(format!("vabrik-skills-link-{}", rand_hex(6)));
        let skills = d.join("work").join(".claude").join("skills");
        for p in ["a", "b", "c", "d"] {
            std::fs::create_dir_all(skills.join(p)).unwrap();
        }
        let t = "---\nname: x\ndescription: y\n---\nWords.";
        for f in [d.join("plan.txt"), d.join("work").join("shared.md"), d.join("work").join(".env"), skills.join("d").join("SKILL.md")] {
            std::fs::write(f, t).unwrap();
        }
        let link = |to: PathBuf, at: &str| {
            #[cfg(windows)]
            return std::os::windows::fs::symlink_file(to, skills.join(at).join("SKILL.md")).is_ok();
            #[cfg(unix)]
            return std::os::unix::fs::symlink(to, skills.join(at).join("SKILL.md")).is_ok();
        };
        let open = |n: &str, from| one(&skills.join(n), from).is_some();
        assert!(open("d", HERE));
        if link(d.join("plan.txt"), "a") && link(d.join("work").join("shared.md"), "b") && link(d.join("work").join(".env"), "c") {
            assert_eq!((open("a", HERE), open("b", HERE), open("c", HERE), open("a", "yours")), (false, true, false, true));
            let s = Skill { name: "a".into(), about: String::new(), dir: skills.join("a"), from: HERE };
            assert!(words(&s).is_err());
        } else {
            println!("links could not be made here: not tested");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_further_file_is_read_only_inside_its_folder() {
        let d = std::env::temp_dir().join(format!("vabrik-skills-more-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("one").join("notes")).unwrap();
        std::fs::write(d.join("secret.txt"), "not for you").unwrap();
        std::fs::write(d.join("one").join("SKILL.md"), "x").unwrap();
        std::fs::write(d.join("one").join("notes").join("a.md"), "more").unwrap();
        std::fs::write(d.join("one").join("b.bin"), [0u8, 1]).unwrap();
        let s = Skill { name: "one".into(), about: String::new(), dir: d.join("one"), from: OWN };
        assert_eq!(further(&s.dir), ["b.bin", "notes/a.md"]);
        assert_eq!(further_one(&s, "notes/a.md").unwrap(), "more");
        let up = d.join("secret.txt").to_string_lossy().into_owned();
        for f in ["../secret.txt", "notes/../../secret.txt", up.as_str(), "b.bin", "no.md", ""] {
            assert!(further_one(&s, f).is_err(), "{}", f);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn what_is_saved_is_read_back() {
        let d = std::env::temp_dir().join(format!("vabrik-skills-own-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut c = Config::from_env();
        c.state_dir = d.clone();
        save(&c, "notes", "Write \"release\" notes\nfor us", "1. Look\n---\n2. Write").unwrap();
        let l = list(&c, None, None);
        assert_eq!((l[0].name.as_str(), l[0].about.as_str(), words(&l[0]).unwrap().as_str()), ("notes", "Write 'release' notes for us", "1. Look\n---\n2. Write"));
        let a = json!({"about": "x", "text": "y"});
        assert_eq!(kept("mcp__vabrik__skill", &a, "Saved as the skill \"notes\". The user"), Some(Saved { name: "notes".into(), about: "x".into(), text: "y".into(), over: false }));
        assert_eq!((kept("skill", &a, "The skill \"notes\""), kept("bash", &a, "Saved as the skill \"a\"")), (None, None));
        for (n, want) in [("$Release Notes", Some("release-notes")), ("../x", Some("x")), ("con", None), ("", None), ("..", None)] {
            assert_eq!(own_name(n).ok().as_deref(), want, "{}", n);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn undo_takes_back_only_what_that_call_saved() {
        let d = std::env::temp_dir().join(format!("vabrik-skills-undo-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let at = d.clone();
        let (be, _rx) = Shared::new(Config::load(&move |k| match k {
            "QD_TEST" => Some("1".into()),
            "QD_CLAUDE_AUTOCHECK" => Some("0".into()),
            "QD_CARDS" | "QD_SESSIONS" | "QD_STATE" | "QD_WORKSPACE" | "QD_AGENT_DIR" => Some(at.join(k).to_string_lossy().into_owned()),
            _ => None,
        }));
        let f = own_dir(&be.cfg, "notes").join("SKILL.md");
        let says = |t: &str| std::fs::read_to_string(&f).is_ok_and(|x| x.contains(t));
        let call = |text: &str, over: &str| kept("skill", &json!({"name": "notes", "about": "When \"notes\" are\nwritten", "text": text}), &format!("Saved as the skill \"notes\"{}. The user", over)).unwrap();
        // the owner's own, one that a model saved over it, and back
        be.skill_save(None, "notes", "Mine", "My own words").unwrap();
        save(&be.cfg, "notes", "When \"notes\" are\nwritten", "The model's words ").unwrap();
        let s = call("The model's words ", OVER);
        be.skill_undo(&s).unwrap();
        assert!(says("My own words"));
        // (Vabrik was closed meanwhile: the line in the chat has its button again)
        assert!(be.skill_undo(&s).unwrap_err().contains("taken back or changed") && says("My own words"));
        // one that the owner corrected afterwards is not thrown back
        save(&be.cfg, "notes", "When \"notes\" are\nwritten", "The model's words").unwrap();
        be.skill_save(Some("notes"), "notes", "Mine", "Corrected by me").unwrap();
        assert!(be.skill_undo(&s).is_err() && says("Corrected by me"));
        // two in a row: the second goes back to the first; what stood there before that one is not kept, so the first stays
        save(&be.cfg, "notes", "When \"notes\" are\nwritten", "One").unwrap();
        save(&be.cfg, "notes", "When \"notes\" are\nwritten", "Two").unwrap();
        be.skill_undo(&call("Two", OVER)).unwrap();
        assert!(says("One") && be.skill_undo(&call("One", OVER)).unwrap_err().contains("no longer kept") && says("One"));
        // a new one goes
        be.skill_drop("notes").unwrap();
        save(&be.cfg, "notes", "When \"notes\" are\nwritten", "New").unwrap();
        be.skill_undo(&call("New", "")).unwrap();
        assert!(!f.exists());
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_skill_is_read_as_others_write_it() {
        assert_eq!(read("---\nname: pdf\ndescription: \"Fill in forms\"\nlicense: x\n---\n# How\nDo it.\n"), ("pdf".into(), "Fill in forms".into(), "# How\nDo it."));
        assert_eq!(read("---\r\nname: a b\r\ndescription: >\r\n  One line\r\n  and another\r\nx: y\r\n---\r\n\r\nWords\r\n"), ("a b".into(), "One line and another".into(), "Words"));
        assert_eq!(read("# No head\nWords"), (String::new(), String::new(), "# No head\nWords"));
        assert_eq!(read("---\nname: open").2, "---\nname: open");
        assert_eq!(plain_name("My skill/../x"), "My-skill-..-x");
    }
    #[test]
    fn the_nearest_one_wins() {
        let d = std::env::temp_dir().join(format!("vabrik-skills-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let mut c = Config::from_env();
        c.state_dir = d.join("state");
        let put = |p: PathBuf, n: &str, t: &str| {
            std::fs::create_dir_all(&p).unwrap();
            std::fs::write(p.join("SKILL.md"), format!("---\nname: {}\ndescription: {}\n---\n{}", n, t, t)).unwrap();
        };
        put(d.join("work").join(".claude").join("skills").join("one"), "letters", "near");
        put(d.join("me").join(".agents").join("skills").join("one"), "Letters", "far");
        put(d.join("me").join(".agents").join("skills").join("two"), "maps", "far");
        put(c.state_dir.join("skills").join("three"), "songs", "own");
        std::fs::create_dir_all(d.join("work").join(".claude").join("skills").join("empty")).unwrap();
        let l = list(&c, Some(&d.join("work")), Some(&d.join("me")));
        assert_eq!(l.iter().map(|s| (s.name.as_str(), s.about.as_str(), s.from)).collect::<Vec<_>>(), [("letters", "near", "this folder"), ("maps", "far", "yours"), ("songs", "own", "Vabrik")]);
        assert_eq!(words(&l[0]).unwrap(), "near");
        let _ = std::fs::remove_dir_all(&d);
    }
}
