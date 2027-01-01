// Several accounts of Claude's on one PC, each the person's own (31 Dec 2026). Anthropic describes the way itself: every account has
// a CLAUDE_CONFIG_DIR of its own. The one that was there before is "Main" and keeps its folder; each other one has a folder beside it,
// `claude-<id>`, in which Claude's own program signs in. Nothing of a sign-in is read, moved or copied here.
//   - whose account a start uses is decided in one place (`choice`): the role's, else the chat's, else the project's, else the one for new
//     chats. One that is gone or signed out is said so, and no other one takes its place
//   - the lists of models, what is "not in your plan" and how full a plan is are kept for each: under "claude", as always, and "claude:<id>"
//   - "Go on with another account when a plan is used up" is off at first. On, the very message or task that met the end of the plan goes
//     once more, with one of the accounts that the person ticked for this project (or for chats without one). Never after a refusal, a busy
//     server, a sign-in that ended or missing credits
//   - only the person has these choices: no tool has them, and a phone can choose and switch, but not add, sign in or take away
// The list is state\accounts.json. One that cannot be read counts as "Main only", and is not written over.
use crate::core::{Core, Live, LiveKind, Shared, SpawnOpts};
use crate::projects::{one_line, SubSpec};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver};
use std::sync::{Arc, Mutex};

/// what the first one is called until it gets another name
pub const FIRST: &str = "Main";
const NAME_MAX: usize = 24;
const MOST: usize = 8;
/// from here on a plan has no room left
const FULL: f64 = 99.0;
/// numbers older than this say nothing about now
const OLD_MS: u64 = 10 * 60_000;
/// what stands under the switch, always
pub const RISK: &str = "Anthropic's rules do not name this. It could still object, and that is between you and them.";
pub const SWITCH: &str = "Go on with another account when a plan is used up";
pub const SWITCH_SAY: &str = "On: the message or task that met the end of a plan goes once more, with another account you ticked. Off: it stops there, and you go on when the plan has room again.";
pub const DAMAGED: &str = "The list of your accounts (accounts.json in Vabrik's state folder) cannot be read, so only the first account is used. Nothing was changed.";
const NO_LINE: &str = "That is not on this page any more.";
const GONE: &str = "The Claude account that was chosen here is not on this PC any more. Choose another.";
/// a worker reads this when it goes on with another account in the middle of its task
const ON: &str = "The plan that you worked with was used up. You go on with another one now. Your files are as you left them; programs you had started may have ended. Carry on where you stopped, and finish the task you were given.";
/// in front of the owner's message when something was done for it already
const CUT: &str = "(Vabrik: the plan was used up while you worked on the message below. You go on with another one now. What you did until then is done and stands above. Carry on from there, do not begin again.)\n\n";

// ------------------------------------------------------------------ the list
#[derive(Clone, Debug, PartialEq)]
pub struct List {
    /// (id, name); the one that was there before accounts has the id ""
    pub all: Vec<(String, String)>,
    /// the one that chats and projects have which chose none
    pub first: String,
    pub auto: bool,
    /// who may step in where a chat belongs to no project
    pub spare: Vec<String>,
    /// the file is there and cannot be read
    pub broken: bool,
}
impl Default for List {
    fn default() -> Self {
        List { all: vec![(String::new(), FIRST.into())], first: String::new(), auto: false, spare: vec![], broken: false }
    }
}
pub fn id_ok(id: &str) -> bool {
    id.len() == 6 && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}
/// a name as it is kept. It stands on every page and on the phone, so it is no address
fn name_of(t: &str) -> Result<String, String> {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        return Err("Give the account a name.".into());
    }
    if t.chars().count() > NAME_MAX || t.chars().any(char::is_control) {
        return Err(format!("A name has at most {} letters.", NAME_MAX));
    }
    if t.contains('@') {
        return Err("Take a short name, not the e-mail address: it is shown on your phone too.".into());
    }
    Ok(t)
}
impl List {
    pub fn several(&self) -> bool {
        self.all.len() > 1
    }
    pub fn has(&self, acc: &str) -> bool {
        self.all.iter().any(|a| a.0 == acc)
    }
    pub fn name(&self, acc: &str) -> &str {
        self.all.iter().find(|a| a.0 == acc).map_or("an account that was removed", |a| &a.1)
    }
    /// None: this is no list
    fn of(v: &Value) -> Option<List> {
        let mut l = List { all: vec![], first: str_of(v, "default").into(), auto: v["auto"] == json!(true), spare: vec![], broken: false };
        for a in v["claude"].as_array()? {
            let (id, name) = (a["id"].as_str()?, name_of(a["name"].as_str()?).ok()?);
            if !(id.is_empty() || id_ok(id)) || l.has(id) {
                return None;
            }
            l.all.push((id.into(), name));
        }
        // (one that is named and not there would be another one chosen for somebody)
        if !l.has(&l.first) {
            return None;
        }
        l.spare = v["spare"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|s| l.has(s)).map(String::from).collect();
        Some(l)
    }
    fn json(&self) -> Value {
        json!({"claude": self.all.iter().map(|a| json!({"id": a.0, "name": a.1})).collect::<Vec<_>>(), "default": self.first, "auto": self.auto, "spare": self.spare})
    }
}
fn file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("accounts.json")
}
pub fn read(cfg: &Config) -> List {
    match std::fs::read_to_string(file(cfg)) {
        Ok(t) => serde_json::from_str(&t).ok().and_then(|v| List::of(&v)).unwrap_or(List { broken: true, ..Default::default() }),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => List::default(),
        Err(_) => List { broken: true, ..Default::default() },
    }
}
impl Config {
    /// the CLAUDE_CONFIG_DIR of an account: the folder that was always there, or one beside it
    pub fn claude_home(&self, acc: &str) -> PathBuf {
        if acc.is_empty() { self.claude_config.clone() } else { self.claude_config.with_file_name(folder(acc)) }
    }
}
fn folder(acc: &str) -> String {
    // (never a way out of the folder, whatever stands in a record)
    format!("claude-{}", if id_ok(acc) { acc } else { "none" })
}
/// every account's folder: for what is looked for in all of them
pub fn homes(cfg: &Config) -> Vec<PathBuf> {
    read(cfg).all.iter().map(|a| cfg.claude_home(&a.0)).collect()
}
/// "state/claude-1a2b3c/x" as "state/claude/x": who asks what a file is gets the same answer for each account (remove.rs)
pub fn as_first(rel: &str) -> String {
    match rel.strip_prefix("state/claude-").and_then(|r| r.split_once('/').or(Some((r, "")))) {
        Some((id, rest)) if id_ok(id) => format!("state/claude{}{}", if rest.is_empty() { "" } else { "/" }, rest),
        _ => rel.into(),
    }
}
/// what the lists of models and plans, and the models that are not in a plan, are kept under
pub fn key(acc: &str) -> String {
    if acc.is_empty() { "claude".into() } else { format!("claude:{}", acc) }
}
/// whose such a key is. None: another maker's
pub fn of_key(k: &str) -> Option<&str> {
    if k == "claude" { Some("") } else { k.strip_prefix("claude:").filter(|a| id_ok(a)) }
}
/// "Sign in" was pressed. For "claude" that is the account for new chats; "claude:<id>" names one, "claude:" the first (accountsui.rs)
pub fn asked_key(p: &'static str, first: &str) -> &'static str {
    match p {
        "claude" => crate::models::keep(&key(first)),
        "claude:" => "claude",
        p => p,
    }
}
/// one at a time for each thing that is asked: `what`
pub fn turn(what: &str) -> &'static Mutex<()> {
    static ALL: Mutex<Vec<(String, &'static Mutex<()>)>> = Mutex::new(Vec::new());
    let mut l = ALL.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = l.iter().find(|x| x.0 == what) {
        return x.1;
    }
    let m: &'static Mutex<()> = Box::leak(Box::new(Mutex::new(())));
    l.push((what.into(), m));
    m
}
/// the file that "Sign in" opens takes the folder's name. One from before accounts does not know it and would sign in to the first one
pub fn sign_in_word(cfg: &Config, file: &Path, acc: &str) -> Result<String, String> {
    if !read(cfg).has(acc) {
        return Err(GONE.into());
    }
    if !cfg.test_mode && !takes_a_name(&std::fs::read_to_string(file).unwrap_or_default(), cfg!(unix)) {
        return Err(format!("The sign-in program in Vabrik's folder is an older one that knows only one account: {}. Install the newest Vabrik over this one.", file.display()));
    }
    Ok(folder(acc))
}
fn takes_a_name(t: &str, unix: bool) -> bool {
    t.contains(if unix { "${1:-claude}" } else { "%~1" })
}

// ------------------------------------------------------------------ whose account
/// the most special choice there is: the role's, the chat's, the project's; none of them made one: the account for new chats
pub fn choice(role: &Value, chat: &Value, project: &Value, first: &str) -> String {
    [role, chat, project].into_iter().find_map(|v| v["account"].as_str()).unwrap_or(first).to_string()
}
/// a choice as a page of the phone and a list in the window name it: "all" (none of its own), "main", or the id
pub fn word(v: &Value) -> String {
    v.as_str().map_or("all".into(), |a| if a.is_empty() { "main".into() } else { a.to_string() })
}
pub fn from_word(w: &str) -> Option<String> {
    match w {
        "all" => None,
        "main" => Some(String::new()),
        a => Some(a.into()),
    }
}

// ------------------------------------------------------------------ "used up"
/// what a child knows of its account: which one, and whether its plan turned a request away
#[derive(Clone, Debug, Default)]
pub struct Mine {
    pub id: String,
    out: Option<(u64, Up)>,
}
/// a plan is used up: which of its limits (as plans.rs names it), and until when
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Up {
    pub row: Option<String>,
    pub until: Option<u64>,
    /// the time in the program's own words
    pub says: String,
}
/// what an error is about that has nothing to do with a plan's limit. No other account goes on after any of these
const OTHER: [&str; 27] = [
    "usage policy", "violat", "declin", "refus", "flagged", "frontier", "safeguard", "banned", "suspend", "disabled", "overloaded", "529", "temporarily limiting", "try again in a moment", "server error", "credit", "spend", "billing", "payment",
    "not signed in", "not logged in", "/login", "authenticat", "unauthorized", "permission", "blocked by vabrik", "secret",
];
/// Claude's program says that a plan is used up: "You've hit your session limit \u{b7} resets 3pm". Anything else is None
pub fn used_up(text: &str) -> Option<Up> {
    let t = text.trim().to_lowercase().replace('\u{2019}', "'");
    if t.len() > 600 || OTHER.iter().any(|w| t.contains(w)) {
        return None;
    }
    let from = ["you've hit your ", "you have hit your "].iter().find_map(|p| t.find(p).map(|i| i + p.len()))?;
    let what = t[from..].split_once("limit")?.0.trim();
    let row = match what {
        "session" | "5-hour" => Some(crate::plans::HOURS.to_string()),
        "weekly" => Some(crate::plans::WEEK.to_string()),
        "opus" | "sonnet" | "haiku" | "fable" | "mythos" => Some(format!("{}, {}{}", crate::plans::WEEK, what[..1].to_uppercase(), &what[1..])),
        "" | "usage" => None,
        _ => return None,
    };
    let says = text.to_lowercase().find("resets ").and_then(|i| text.get(i + 7..)).unwrap_or("").split(['(', '\n', '\u{b7}']).next().unwrap_or("").trim().trim_end_matches('.').to_string();
    let says = if says.chars().count() <= 24 && says.chars().all(|c| c.is_ascii_alphanumeric() || " :,".contains(c)) { says } else { String::new() };
    Some(Up { row, until: None, says })
}
/// how full the plan is, as the program says it with an answer (core.rs, "od_plan"): was the request turned away?
pub fn heard(mine: &mut Mine, info: &Value) {
    if info["status"] == json!("rejected") {
        mine.out = Some((now_ms(), Up { row: crate::plans::window_name(str_of(info, "rateLimitType")), until: crate::plans::time(&info["resetsAt"]), says: String::new() }));
    }
}
/// has this child's turn ended because its plan is used up? Only where the turn failed: with paid extra use an answer comes all the same
fn up(l: &Live) -> Option<Up> {
    let e = l.error.as_deref().filter(|_| l.stop == "error")?;
    let event = l.account.out.as_ref().filter(|o| o.0 >= l.turn_at).map(|o| &o.1);
    let t = e.to_lowercase();
    let said = used_up(e);
    if said.is_none() && (event.is_none() || OTHER.iter().any(|w| t.contains(w))) {
        return None;
    }
    let (said, event) = (said.unwrap_or_default(), event.cloned().unwrap_or_default());
    Some(Up { row: said.row.or(event.row), until: event.until, says: said.says })
}
/// "until 17:00", "until tomorrow at 9:00"; "": nobody said
fn until(u: &Up, now: u64) -> String {
    match u.until.filter(|t| *t > now) {
        Some(t) => format!(" until {}", crate::when::near(t, now).trim_start_matches("today at ")),
        None if u.says.is_empty() => String::new(),
        None => format!(" until {}", u.says),
    }
}
/// has this model room in a plan with these rows? None: nobody knows. A limit of another model does not count, nor what is paid extra
pub fn room(rows: &Value, model: &str, now: u64) -> Option<bool> {
    let id = model.to_lowercase();
    let l: Vec<f64> = rows
        .as_array()?
        .iter()
        .map(|r| crate::plans::aged(r, now))
        .filter(|r| !str_of(r, "t").starts_with("Extra") && str_of(r, "t").split_once(", ").is_none_or(|(_, of)| id.contains(&of.to_lowercase())))
        .filter_map(|r| r["used"].as_f64())
        .collect();
    (!l.is_empty()).then(|| l.iter().all(|u| *u < FULL))
}
/// everything that decides who steps in
pub struct Around<'a> {
    pub list: &'a List,
    /// ticked for this project, or for chats without one
    pub ticks: &'a [String],
    pub now: &'a str,
    pub tried: &'a [String],
    pub signed: &'a dyn Fn(&str) -> bool,
    /// may it use this very model?
    pub may: &'a dyn Fn(&str) -> bool,
    pub room: &'a dyn Fn(&str) -> Option<bool>,
}
pub fn next(a: &Around) -> Option<String> {
    if !a.list.auto || a.list.broken {
        return None;
    }
    let l = a.list.all.iter().map(|x| x.0.as_str()).filter(|x| *x != a.now && a.ticks.iter().any(|t| t == x) && !a.tried.iter().any(|t| t == x));
    l.into_iter().find(|x| (a.signed)(x) && (a.may)(x) && (a.room)(x) == Some(true)).map(String::from)
}

// ------------------------------------------------------------------ the models and plans of one account
/// can a model of a maker's own program answer, and what is said of it (chats.rs)
pub fn note_of(p: &str, m: &Value) -> (bool, String) {
    match str_of(m, "signin") {
        "not-signed-in" if p == crate::service::PROVIDER => (false, "its key is gone".into()),
        "not-signed-in" => (false, "signed out".into()),
        "missing" => (false, "not installed".into()),
        "error" => (false, "sign-in unclear".into()),
        // (it may still be chosen: a plan can have changed since)
        _ if m["barred"] == json!(true) => (true, "not in your plan".into()),
        _ if m["listed"] == json!(false) => (true, "not on your account's list".into()),
        _ => (true, String::new()),
    }
}
/// what a row of the menu says for each account, out of the row of the catalogue it was made from
pub fn notes_for(m: &Value) -> Value {
    let one = |v: &Value| {
        let (ready, note) = note_of("claude", v);
        json!({"ready": ready, "note": note, "barred": v["barred"], "listed": v["listed"]})
    };
    m["accounts"].as_object().map_or(Value::Null, |o| o.iter().map(|(k, v)| (k.clone(), one(v))).collect::<serde_json::Map<_, _>>().into())
}
/// Claude's rows as they are for this account. (With one account they say nothing about any, and stay as they are)
pub fn show_as(rows: &mut [Value], acc: &str) {
    for r in rows.iter_mut() {
        let Some(o) = r["accounts"].get(acc).and_then(Value::as_object).cloned() else { continue };
        for (k, v) in o {
            if v.is_null() {
                r.as_object_mut().map(|r| r.remove(&k));
            } else {
                r[k] = v;
            }
        }
    }
}
/// the same for how full the plans are: "claude" is this account's there, and the others have names of their own
pub fn plans_as(mut v: Value, acc: &str) -> Value {
    for p in v["list"].as_array_mut().into_iter().flatten() {
        if let Some(a) = p["account"].as_str() {
            p["maker"] = json!(if a == acc { "claude".to_string() } else { format!("claude:{}", if a.is_empty() { "main" } else { a }) });
        }
    }
    v
}

/// the conversation that Claude's program keeps of a chat: its number, when one was begun
fn conversation(lines: &[Value]) -> Option<String> {
    let begun = lines.iter().any(|o| o["type"] == json!("claude_started") || o["message"]["claudeOk"] == json!(true));
    let id = lines.iter().rev().find_map(|o| o["claudeSession"].as_str())?;
    (begun && id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')).then(|| id.to_string())
}
/// a chat goes on with this account: its one file is copied there from where it was written last, by its name. Nothing of it is read, and
/// nothing else of the folder goes along. False: no account has it
fn carry(homes: &[PathBuf], to: &Path, id: &str) -> bool {
    let find = |home: &Path| {
        let l = std::fs::read_dir(home.join("projects")).into_iter().flatten().flatten().map(|e| e.path().join(format!("{}.jsonl", id)));
        l.filter_map(|f| Some((f.symlink_metadata().ok().filter(|m| m.is_file())?.modified().ok()?, f))).max()
    };
    let here = find(to);
    let Some((at, from)) = homes.iter().filter(|h| *h != to).filter_map(|h| find(h)).max() else { return here.is_some() };
    if here.as_ref().is_some_and(|h| h.0 >= at) {
        return true;
    }
    let Some(dir) = from.parent().and_then(|d| d.file_name()).map(|d| to.join("projects").join(d)) else { return false };
    let done = std::fs::create_dir_all(&dir).and_then(|_| std::fs::copy(&from, dir.join(format!("{}.jsonl", id)))).is_ok();
    // (one from before would answer without what was said since: then it is better told anew)
    done
}

/// what Vabrik remembers of it while it runs
#[derive(Default)]
pub struct Here {
    list: Mutex<Option<List>>,
    /// how each of the others is signed in ("claude" in core.rs is the first one's)
    states: Mutex<HashMap<String, Value>>,
    /// chat or worker -> the words that were sent, and who had them already
    tried: Mutex<HashMap<String, (String, Vec<String>)>>,
    /// (chat, role) -> who does that role's work since a plan was used up
    roles: Mutex<HashMap<(String, String), String>>,
    /// what was said already in a chat: several workers meet the end of a plan at once
    said: Mutex<HashSet<String>>,
}

impl Shared {
    // -------------------------------------------------------------- the list
    pub fn accounts(&self) -> List {
        self.accounts.list.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_with(|| read(&self.cfg)).clone()
    }
    fn accounts_change<R>(&self, f: impl FnOnce(&mut List) -> Result<R, String>) -> Result<R, String> {
        let r = {
            let mut held = self.accounts.list.lock().unwrap_or_else(|e| e.into_inner());
            // (as it is on the disk: whoever repaired it by hand is heard)
            let mut l = read(&self.cfg);
            if l.broken {
                return Err(DAMAGED.into());
            }
            let r = f(&mut l)?;
            write_json(&file(&self.cfg), &l.json()).map_err(|e| format!("The list of your accounts could not be saved: {}", e))?;
            *held = Some(l);
            r
        };
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        self.emit(json!({"t": "plans"}));
        // (every chat's line says whose it is)
        self.emit_sessions_now();
        Ok(r)
    }
    /// for the window and the phone: who there is, and what was chosen. Never an address: Vabrik does not have one
    pub fn accounts_view(&self) -> Value {
        let l = self.accounts();
        json!({"list": l.all.iter().map(|a| json!({"id": a.0, "name": a.1, "state": self.account_status(&a.0)["state"], "first": a.0 == l.first})).collect::<Vec<_>>(), "auto": l.auto, "spare": l.spare, "broken": l.broken})
    }
    /// a place for one more; its sign-in is the person's next press
    pub fn account_add(&self, name: &str) -> Result<Value, String> {
        let name = name_of(name)?;
        let id = self.accounts_change(|l| {
            if l.all.len() >= MOST {
                return Err(format!("{} accounts are the most.", MOST));
            }
            if l.all.iter().any(|a| a.1.eq_ignore_ascii_case(&name)) {
                return Err(format!("There is an account \"{}\" already. Take another name.", name));
            }
            let id = (0..50).map(|_| rand_hex(3)).find(|i| id_ok(i) && !l.has(i) && !self.cfg.claude_home(i).exists()).ok_or("No free place was found for it.")?;
            let home = self.cfg.claude_home(&id);
            std::fs::create_dir_all(&home).map_err(|e| format!("Its folder could not be made: {}", e))?;

            l.all.push((id.clone(), name));
            Ok(id)
        })?;
        self.account_put(&id, json!({"state": "not-signed-in", "text": self.account_out_words(&id), "at": now_ms()}));
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        Ok(json!({"id": id}))
    }
    pub fn account_rename(&self, acc: &str, name: &str) -> Result<Value, String> {
        let name = name_of(name)?;
        self.accounts_change(|l| {
            if l.all.iter().any(|a| a.0 != acc && a.1.eq_ignore_ascii_case(&name)) {
                return Err(format!("There is an account \"{}\" already. Take another name.", name));
            }
            l.all.iter_mut().find(|a| a.0 == acc).ok_or(GONE)?.1 = name;
            Ok(Value::Null)
        })
    }
    /// its folder goes, with its sign-in and what Claude's program kept there; nothing else does. What had chosen it asks for another one
    pub fn account_remove(&self, acc: &str) -> Result<Value, String> {
        let l = self.accounts();
        if !l.has(acc) {
            return Err(GONE.into());
        }
        if !l.several() {
            return Err("The last account cannot be removed.".into());
        }
        {
            let mut c = self.lock();
            let of: Vec<(u64, bool)> = c.lives.values().filter(|x| is_claude(x) && x.account.id == acc).map(|x| (x.lid, x.streaming)).collect();
            if of.iter().any(|x| x.1) {
                return Err(format!("\"{}\" is at work. Stop what works with it, or wait until it is done.", l.name(acc)));
            }
            of.iter().for_each(|x| crate::core::close_live(&mut c, x.0));
        }
        self.accounts_change(|l| {
            l.all.retain(|a| a.0 != acc);
            l.spare.retain(|a| a != acc);
            if l.first == acc {
                l.first = l.all.first().map(|a| a.0.clone()).unwrap_or_default();
            }
            Ok(())
        })?;
        self.accounts.states.lock().unwrap_or_else(|e| e.into_inner()).remove(acc);
        self.plans_drop(&key(acc));
        self.models_drop(&key(acc));
        crate::barred::forget(&self.cfg, &key(acc), None);
        let home = self.cfg.claude_home(acc);
        // (a program that just ended may hold a file for a moment; a link is taken away, not what it leads to)
        let mut r = Ok(());
        for _ in 0..12 {
            r = match home.symlink_metadata() {
                Err(_) => Ok(()),
                Ok(m) if m.is_symlink() => std::fs::remove_dir(&home).or_else(|_| std::fs::remove_file(&home)),
                Ok(_) => std::fs::remove_dir_all(&home),
            };
            if r.is_ok() {
                return Ok(Value::Null);
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        r.map(|_| Value::Null).map_err(|e| format!("The account is off the list, but its folder is still there. Delete it by hand: {} ({})", home.display(), e))
    }
    /// the one that chats and projects have which chose none
    pub fn account_first(&self, acc: &str) -> Result<Value, String> {
        self.accounts_change(|l| {
            if !l.has(acc) {
                return Err(GONE.into());
            }
            l.first = acc.into();
            Ok(Value::Null)
        })
    }
    pub fn accounts_auto(&self, on: bool) -> Result<Value, String> {
        self.accounts_change(|l| {
            l.auto = on;
            Ok(Value::Null)
        })
    }
    /// may it step in? For a project, or (None) for the chats without one
    pub fn account_spare(self: &Arc<Self>, pid: Option<&str>, acc: &str, on: bool) -> Result<Value, String> {
        let put = |l: &mut Vec<String>| {
            l.retain(|x| x != acc);
            if on {
                l.push(acc.into());
            }
        };
        if on && !self.accounts().has(acc) {
            return Err(GONE.into());
        }
        let Some(pid) = pid else {
            return self.accounts_change(|l| {
                put(&mut l.spare);
                Ok(Value::Null)
            });
        };
        self.with_proj(pid, |r| {
            let mut l = ticks(r);
            put(&mut l);
            r["spare"] = json!(l);
            Ok(())
        })?;
        self.project_get(pid)
    }
    /// a project's own account; None: the same as everywhere
    pub fn project_account(self: &Arc<Self>, pid: &str, acc: Option<&str>) -> Result<Value, String> {
        let l = self.accounts();
        if acc.is_some_and(|a| !l.has(a)) {
            return Err(GONE.into());
        }
        let was = self.lock().projects.recs.get(pid).ok_or("unknown project")?["account"].clone();
        self.with_proj(pid, |r| {
            r["account"] = json!(acc);
            Ok(())
        })?;
        let say = |v: Option<&str>| v.map_or("as everywhere".to_string(), |a| l.name(a).to_string());
        self.account_log(pid, "owner", &say(was.as_str()), &say(acc));
        self.project_get(pid)
    }
    /// a chat's own account, from its next message on; None: the same as its project, or as everywhere
    pub fn chat_account(self: &Arc<Self>, sid: &str, acc: Option<&str>) -> Result<Value, String> {
        if acc.is_some_and(|a| !self.accounts().has(a)) {
            return Err(GONE.into());
        }
        self.chat_row(sid).filter(|r| r["research"] != json!(true)).ok_or("That chat is not there any more.")?;
        self.chat_put(sid, |r| {
            r["account"] = json!(acc);
            if acc.is_none() {
                r.as_object_mut().map(|o| o.remove("account"));
            }
        });
        self.push_sessions();
        self.chat_view(sid)
    }
    /// a role's account as it is kept. What says nothing about it keeps what the role had: only the person's own page takes it away
    pub(crate) fn role_account(&self, rec: &Value, r: &Value) -> Option<String> {
        let had = rec["roster"].as_array().into_iter().flatten().find(|x| x["name"] == r["name"]).and_then(|x| x["account"].as_str()).map(String::from);
        match r.get("account") {
            None => had,
            Some(v) => v.as_str().filter(|a| self.accounts().has(a) || had.as_deref() == Some(a)).map(String::from),
        }
    }
    /// who changed whose account, where a project keeps such changes (policies.rs)
    fn account_log(&self, pid: &str, by: &str, from: &str, to: &str) {
        let _ = self.with_proj(pid, |r| {
            if !r["policyLog"].is_array() {
                r["policyLog"] = json!([]);
            }
            let e = json!({"at": now_ms(), "by": by, "key": "Claude account", "from": from, "to": to, "scope": "project"});
            if let Some(a) = r["policyLog"].as_array_mut() {
                a.push(e);
                let n = a.len();
                a.drain(..n.saturating_sub(200));
            }
            Ok(())
        });
    }

    // -------------------------------------------------------------- signed in or not
    fn account_put(&self, acc: &str, v: Value) {
        if acc.is_empty() {
            *self.claude.lock().unwrap_or_else(|e| e.into_inner()) = v;
        } else {
            self.accounts.states.lock().unwrap_or_else(|e| e.into_inner()).insert(acc.into(), v);
        }
    }
    pub fn account_status(&self, acc: &str) -> Value {
        if acc.is_empty() {
            return self.claude.lock().unwrap_or_else(|e| e.into_inner()).clone();
        }
        self.accounts.states.lock().unwrap_or_else(|e| e.into_inner()).get(acc).cloned().unwrap_or(json!({"state": "checking", "text": "Claude: checking the sign-in..."}))
    }
    /// ... asked of Claude's program now. It locks nothing of the chats: a start that holds them asks here too (claude.rs)
    pub(crate) fn account_check(&self, acc: &str) -> Value {
        let mut v = crate::claude::check_status(&self.cfg, acc);
        self.account_out(&key(acc), &mut v);
        if v["state"] == json!("not-signed-in") && self.accounts().several() {
            v["text"] = json!(self.account_out_words(acc));
        }
        self.account_put(acc, v.clone());
        v
    }
    fn account_out_words(&self, acc: &str) -> String {
        format!("The account \"{}\" is not signed in. Sign in under Settings, Accounts, or choose another.", self.accounts().name(acc))
    }
    fn account_signed(&self, acc: &str) -> bool {
        self.account_status(acc)["state"] == json!("signed-in")
    }
    /// before something starts with this account: it is there and signed in, or the reason. Nobody else takes its place
    pub(crate) fn account_ready(&self, acc: &str) -> Result<(), String> {
        if !self.accounts().has(acc) {
            return Err(GONE.into());
        }
        if self.account_signed(acc) {
            return Ok(());
        }
        let v = self.account_check(acc);
        if v["state"] == json!("signed-in") { Ok(()) } else { Err(str_of(&v, "text").to_string()) }
    }
    /// ... and the window hears of it (models.rs, maker_signed)
    pub(crate) fn account_again(&self, acc: &str) -> Value {
        let v = self.account_check(acc);
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        v
    }
    /// is anybody signed in to Claude at all? Whose account a start really has is looked at when it starts
    pub(crate) fn accounts_any(&self) -> bool {
        self.accounts().all.iter().any(|a| self.account_signed(&a.0))
    }

    // -------------------------------------------------------------- whose account
    /// a chat's. Under the lock of the chats
    pub(crate) fn account_in(&self, c: &Core, sid: &str) -> String {
        let l = self.accounts();
        let none = Value::Null;
        let has = |r: &&Value| r["sessions"].as_array().is_some_and(|a| a.iter().any(|s| s == sid));
        choice(&none, &c.index["chats"][sid], c.projects.recs.values().find(has).unwrap_or(&none), &l.first)
    }
    pub(crate) fn account_of_chat(&self, sid: &str) -> String {
        self.account_in(&self.lock(), sid)
    }
    /// a project's, for what no chat does
    pub(crate) fn account_of(&self, rec: &Value) -> String {
        choice(&Value::Null, &Value::Null, rec, &self.accounts().first)
    }
    /// a run in the cloud, or what is only known by its worker (`who`: its number and its role); None: the project's own
    pub(crate) fn account_away(&self, rec: &Value, who: Option<(&str, &str)>) -> String {
        let Some((sub, name)) = who else { return self.account_of(rec) };
        let role = rec["roster"].as_array().into_iter().flatten().find(|r| r["name"] == json!(name)).cloned().unwrap_or(json!({"name": name}));
        let parent = rec["subs"].as_array().into_iter().flatten().find(|s| s["id"] == json!(sub)).map_or("", |s| str_of(s, "parent"));
        self.account_of_role(str_of(rec, "id"), parent, &role)
    }
    /// a role's work: the role's own, else that of the chat it works for. Where a plan was used up and the person lets others step in, it
    /// stays with the one that did
    pub(crate) fn account_of_role(&self, pid: &str, parent: &str, role: &Value) -> String {
        let l = self.accounts();
        let mut own = role.clone();
        let c = self.lock();
        let rec = c.projects.recs.get(pid).cloned().unwrap_or_default();
        if let Some(a) = self.accounts.roles.lock().unwrap_or_else(|e| e.into_inner()).get(&(parent.to_string(), str_of(role, "name").to_string())).filter(|a| l.auto && l.has(a) && ticks_of(&l, &rec).contains(a)) {
            own["account"] = json!(a);
        }
        choice(&own, &c.index["chats"][parent], &rec, &l.first)
    }
    /// whose account a child gets that starts now: the one its start was given, else its project's
    pub(crate) fn account_start(&self, c: &Core, opts: &SpawnOpts) -> String {
        if let Some(a) = opts.claude.as_ref().and_then(|r| r["account"].as_str()) {
            return a.into();
        }
        let parent = match &opts.kind {
            LiveKind::Disp { parent, .. } | LiveKind::Sub { parent, .. } => parent.as_str(),
            _ => "",
        };
        choice(&Value::Null, &c.index["chats"][parent], opts.kind.record().and_then(|p| c.projects.recs.get(p)).unwrap_or(&Value::Null), &self.accounts().first)
    }
    /// the chat has another account now than its program was started with
    pub(crate) fn account_moved(&self, c: &Core, sid: &str, l: &Live) -> bool {
        is_claude(l) && matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. }) && self.account_in(c, sid) != l.account.id
    }
    /// a chat opens with this account: its conversation comes along, or the chat is told anew (chats.rs, hand_over)
    pub(crate) fn account_carry(&self, acc: &str, chat: &Path) {
        // (where nobody ever had a second one, everything is where it always was)
        if !file(&self.cfg).exists() || !self.accounts().has(acc) {
            return;
        }
        let lines = crate::chats::lines(chat);
        let Some(id) = conversation(&lines) else { return };
        if carry(&homes(&self.cfg), &self.cfg.claude_home(acc), &id) {
            return;
        }
        let t: String = crate::points::told_anew(lines).iter().map(|o| format!("{}\n", o)).collect();
        if crate::points::whole(chat, t.as_bytes()).is_ok() {
            self.header_anew(chat);
        }
    }
    /// what stands in a chat's settings about it (chats.rs, chat_view): beside the model's name where it is not the first one
    pub(crate) fn account_view(&self, v: &mut Value, sid: &str) {
        let l = self.accounts();
        if !l.several() {
            return;
        }
        let (acc, own) = {
            let c = self.lock();
            let theirs = c.by_sid.get(sid).and_then(|x| c.lives.get(x)).filter(|x| x.kind.is_worker()).map(|x| x.account.id.clone());
            (theirs.unwrap_or_else(|| self.account_in(&c, sid)), c.index["chats"][sid]["account"].is_string())
        };
        v["account"] = json!({"id": acc, "name": l.name(&acc), "own": own});
        if v["model"]["provider"] == json!("claude") && !acc.is_empty() {
            v["model"]["label"] = json!(format!("{}, {}", str_of(&v["model"], "label"), l.name(&acc)));
        }
    }
    /// ... and in the list of chats, so that a change by the phone or by a plan that is used up is seen there too
    pub(crate) fn account_row(&self, c: &Core, sid: &str, live: Option<&Live>, mut m: Value) -> Value {
        if m["provider"] == json!("claude") && self.accounts().several() {
            let acc = live.filter(|l| l.kind.is_worker()).map_or_else(|| self.account_in(c, sid), |l| l.account.id.clone());
            if !acc.is_empty() && m["label"].is_string() {
                m["label"] = json!(format!("{}, {}", str_of(&m, "label"), self.accounts().name(&acc)));
            }
        }
        m
    }
    /// ... and in the record of what was sent (egress.rs): who had it. Null where there is only one
    pub(crate) fn account_sent(&self, pid: &str, sid: Option<&str>, sub: Option<&str>, prov: &str, role: &str) -> Value {
        let l = self.accounts();
        if prov != "claude" || !l.several() {
            return Value::Null;
        }
        let (live, rec) = {
            let c = self.lock();
            let of = |x: &&u64| c.lives.get(*x).filter(|l| is_claude(l)).map(|x| x.account.id.clone());
            let live = sid.and_then(|s| c.by_sid.get(s)).and_then(|x| of(&x)).or_else(|| sub.and_then(|s| c.projects.sub_lids.get(s)).and_then(|x| of(&x)));
            (live, c.projects.recs.get(pid).cloned().unwrap_or_default())
        };
        json!(l.name(&live.unwrap_or_else(|| self.account_away(&rec, sub.map(|s| (s, role))))))
    }

    // -------------------------------------------------------------- the models and plans of each
    /// what is asked for its models and its plan: every account of Claude's, then the other makers
    pub(crate) fn plan_keys(&self) -> Vec<String> {
        let l = self.accounts();
        l.all.iter().map(|a| key(&a.0)).chain(crate::plans::MAKERS.iter().filter(|m| **m != "claude").map(|m| m.to_string())).collect()
    }
    /// whose plan a child's work counts toward
    pub(crate) fn plan_key(&self, lid: u64, maker: &str) -> String {
        if maker == "claude" { key(&self.lock().lives.get(&lid).map(|l| l.account.id.clone()).unwrap_or_default()) } else { maker.into() }
    }
    /// a maker as a line about its plan names it: "Claude", or "Claude, Work" where there are several (plans.rs)
    pub(crate) fn plan_name(&self, k: &str) -> String {
        let l = self.accounts();
        match of_key(k).filter(|_| l.several()) {
            Some(a) => format!("{}, {}", crate::projects::provider_name("claude"), l.name(a)),
            None => crate::projects::provider_name(if of_key(k).is_some() { "claude" } else { k }).to_string(),
        }
    }
    /// several accounts: each of Claude's rows says how it stands with every one of them, and shows how it is for new chats
    pub(crate) fn accounts_mark(&self, rows: &mut [Value]) {
        let l = self.accounts();
        if !l.several() && l.first.is_empty() {
            return;
        }
        let barred = crate::barred::list(&self.cfg);
        let states: Vec<(String, Value)> = l.all.iter().map(|a| (a.0.clone(), self.account_status(&a.0))).collect();
        for r in rows.iter_mut().filter(|r| r["provider"] == json!("claude")) {
            let id = str_of(r, "id").to_string();
            let one = |(a, st): &(String, Value)| {
                let k = key(a);
                let listed = crate::models::listed(&k, &id).filter(|on| !on).map(|_| false);
                (a.clone(), json!({"signin": st["state"], "signinText": st["text"], "barred": barred.contains(&format!("{}/{}", k, id)).then_some(true), "listed": listed}))
            };
            r["accounts"] = states.iter().map(one).collect::<serde_json::Map<_, _>>().into();
        }
        show_as(rows, &l.first);
    }
    /// the models that may be picked for a project, as they are for its account
    pub(crate) fn team_rows_of(&self, rec: &Value) -> Vec<Value> {
        let mut l = self.team_rows();
        show_as(&mut l, &self.account_of(rec));
        l
    }
    /// how full the plans are, with that of this account as Claude's
    pub(crate) fn plans_of(&self, rec: &Value) -> Value {
        plans_as(self.plans_view(), &self.account_of(rec))
    }

    // -------------------------------------------------------------- a plan is used up
    /// who goes on with this model, for this project (None: a chat without one). It asks each one's own program how full its plan is
    fn account_next(self: &Arc<Self>, pid: Option<&str>, was: &str, model: &str, tried: &[String]) -> Option<String> {
        let list = self.accounts();
        let rec = pid.and_then(|p| self.lock().projects.recs.get(p).cloned()).unwrap_or_default();
        let ticks = ticks_of(&list, &rec);
        let barred = crate::barred::list(&self.cfg);
        let room = |a: &str| {
            let k = key(a);
            self.plan_look(&k, 60_000);
            let p = self.plan_rows(&k);
            let fresh = p["full"].as_u64().is_some_and(|t| now_ms().saturating_sub(t) <= OLD_MS);
            if fresh { room(&p["rows"], model, now_ms()) } else { None }
        };
        next(&Around {
            list: &list,
            ticks: &ticks,
            now: was,
            tried,
            signed: &|a| self.account_ready(a).is_ok(),
            may: &|a| !barred.contains(&format!("{}/{}", key(a), model)) && crate::models::listed(&key(a), model) != Some(false),
            room: &room,
        })
    }
    /// its rows say it from now on, and who had this message already is noted. Err: nobody is left to ask (true: and the person ticked somebody)
    fn account_tried(&self, id: &str, was: &str, text: &str, up: &Up, rec: &Value) -> Result<Vec<String>, bool> {
        let l = self.accounts();
        let ticks = ticks_of(&l, rec);
        self.plan_full(&key(was), up);
        let mut all = self.accounts.tried.lock().unwrap_or_else(|e| e.into_inner());
        let e = all.entry(id.to_string()).or_default();
        if e.0 != text {
            *e = (text.into(), vec![]);
        }
        e.1.push(was.into());
        let tried = e.1.clone();
        if l.auto && ticks.iter().any(|a| !tried.contains(a)) {
            return Ok(tried);
        }
        all.remove(id);
        Err(l.auto && !ticks.is_empty())
    }
    fn account_words(&self, was: &str, to: &str, up: &Up) -> String {
        let l = self.accounts();
        format!("{} is used up{}. {} goes on from here.", l.name(was), until(up, now_ms()), l.name(to))
    }
    fn account_nobody(&self, was: &str, up: &Up) -> String {
        format!("{} is used up{}, and none of the accounts you ticked can go on: each is used up too, signed out, or does not have this model.", self.accounts().name(was), until(up, now_ms()))
    }

    /// a chat's turn is over. True: its plan is used up and another account may go on, so the turn has no end yet (core.rs)
    pub(crate) fn account_on(self: &Arc<Self>, lid: u64) -> bool {
        if !self.accounts().several() {
            return false;
        }
        let (id, pid, was, model, up, ask, chat) = {
            let mut c = self.lock();
            let Some(l) = c.lives.get_mut(&lid).filter(|l| is_claude(l) && !l.asked && matches!(l.kind, LiveKind::Plain | LiveKind::Orch { .. })) else { return false };
            let Some(id) = l.id.clone() else { return false };
            let Some(up) = up(l) else {
                self.accounts.tried.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                return false;
            };
            (id, l.kind.project().map(String::from), l.account.id.clone(), model_of(l), up, l.ask.clone(), l.file.clone().unwrap_or_default())
        };
        let Some((text, files)) = ask else { return false };
        let text = text.strip_prefix(CUT).unwrap_or(&text).to_string();
        let rec = pid.as_ref().and_then(|p| self.lock().projects.recs.get(p).cloned()).unwrap_or_default();
        let tried = match self.account_tried(&id, &was, &text, &up, &rec) {
            Ok(t) => t,
            Err(say) => {
                if say {
                    self.emit(json!({"t": "notice", "sid": id, "level": "warn", "text": self.account_nobody(&was, &up)}));
                }
                return false;
            }
        };
        let stops = self.stops_of(&id);
        {
            // (a message of the owner's that waits already goes first)
            let mut c = self.lock();
            if c.index["chats"][&id]["waiting"].is_object() {
                return false;
            }
            if let Some(l) = c.lives.get_mut(&lid) {
                l.ask = None;
            }
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let to = me.account_next(pid.as_deref(), &was, &model, &tried);
            // (they stopped it, or wrote something else meanwhile: that has the chat now)
            let theirs = {
                let c = me.lock();
                c.lives.get(&lid).is_some_and(|l| l.streaming) || c.index["chats"][&id]["waiting"].is_object()
            };
            if theirs || me.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                return;
            }
            let Some(to) = to.filter(|_| me.stops_of(&id) == stops) else {
                me.accounts.tried.lock().unwrap_or_else(|e| e.into_inner()).remove(&id);
                if me.stops_of(&id) == stops {
                    me.emit(json!({"t": "notice", "sid": id, "level": "warn", "text": me.account_nobody(&was, &up)}));
                }
                me.point_over(lid, false);
                if let Some(e) = me.turn_ended(lid, false) {
                    me.emit(e);
                }
                me.push_sessions();
                return;
            };
            let words = me.account_words(&was, &to, &up);
            let text = if worked(&crate::chats::file_msgs(Path::new(&chat))) { format!("{}{}", CUT, text) } else { text };
            me.chat_put(&id, |r| r["account"] = json!(to));
            let why = me.waits_for(&id);
            let mut free = false;
            me.chat_put(&id, |r| {
                free = !r["waiting"].is_object();
                if free {
                    r["waiting"] = json!({"text": text, "files": files, "why": why, "at": now_ms(), "passed": words});
                }
            });
            if !free {
                return;
            }
            if let Some(p) = &pid {
                me.account_told(p, &id, None, &was, &to, &words);
            }
            me.waiting_said(&id, None);
            me.push_sessions();
            me.chat_start(&id);
        });
        true
    }
    /// a mark in the project's timeline, and a line among its changes
    fn account_told(&self, pid: &str, sid: &str, sub: Option<&Value>, was: &str, to: &str, words: &str) {
        let l = self.accounts();
        let stub = match sub {
            Some(s) => crate::timeline::sub_stub(s),
            None => {
                let c = self.lock();
                let live = c.by_sid.get(sid).and_then(|x| c.lives.get(x));
                live.and_then(|l| crate::timeline::agent_of(&c, &l.kind, l.card_id.as_deref(), l.id.as_deref())).map(|x| x.1).unwrap_or(json!({"a": sid, "r": "architect", "p": "claude", "run": sid}))
            }
        };
        self.tl(pid, crate::timeline::mark(&stub, "auto", words, json!({"account": l.name(to), "from": l.name(was)})));
        self.account_log(pid, "Vabrik", l.name(was), l.name(to));
    }

    /// a worker or a dispatcher met the end of its plan. Some: another account goes on, in the same conversation, and this ends when it does.
    /// `brief`: what it was given, for the case that the conversation is nowhere (None: then it cannot go on)
    pub(crate) fn account_worker(self: &Arc<Self>, lid: u64, brief: Option<&Value>, stop: &dyn Fn() -> bool) -> Option<Receiver<bool>> {
        if !self.accounts().several() {
            return None;
        }
        let (pid, parent, sub, was, model, up, chat) = {
            let c = self.lock();
            let l = c.lives.get(&lid).filter(|l| is_claude(l) && l.remote.is_none())?;
            let (pid, sub, parent) = match &l.kind {
                LiveKind::Sub { pid, sub, parent } | LiveKind::Disp { pid, sub, parent } => (pid.clone(), sub.clone(), parent.clone()),
                _ => return None,
            };
            (pid, parent, sub, l.account.id.clone(), model_of(l), up(l)?, l.file.clone().unwrap_or_default())
        };
        let rec = self.lock().projects.recs.get(&pid).cloned().unwrap_or_default();
        let own = Some(pid.as_str()).filter(|p| *p != crate::chats::PLAIN);
        let to = self.account_tried(&sub, &was, "", &up, &rec).and_then(|t| self.account_next(own, &was, &model, &t).ok_or(true));
        let to = match to {
            Ok(a) => a,
            Err(say) => {
                if say {
                    self.account_once(&parent, "warn", &self.account_nobody(&was, &up));
                }
                return None;
            }
        };
        if stop() {
            return None;
        }
        let id = conversation(&crate::chats::lines(Path::new(&chat)));
        let whole = id.is_some_and(|i| carry(&homes(&self.cfg), &self.cfg.claude_home(&to), &i));
        let send = if whole { json!({"message": ON}) } else { brief?.clone() };
        self.request(lid, "account", json!({"home": self.cfg.claude_home(&to).to_string_lossy(), "anew": !whole}), 15_000).ok()?;
        let (tx, rx) = channel();
        {
            let mut c = self.lock();
            let l = c.lives.get_mut(&lid)?;
            (l.account.id, l.account.out) = (to.clone(), None);
            l.settled.push(tx);
        }
        self.request(lid, "prompt", send, 15_000).ok()?;
        let words = self.account_words(&was, &to, &up);
        let row = self.find_sub(&sub).ok().map(|x| x.1);
        // (what else this role is given in this chat goes there at once)
        if let Some(name) = row.as_ref().and_then(|s| s["role"].as_str()) {
            self.accounts.roles.lock().unwrap_or_else(|e| e.into_inner()).insert((parent.clone(), name.into()), to.clone());
        }
        self.account_once(&parent, "info", &words);
        if own.is_some() {
            self.account_told(&pid, &parent, row.as_ref(), &was, &to, &words);
        }
        Some(rx)
    }
    /// ten workers may meet the same end of a plan: the chat says it once. (Tomorrow the same words are news again)
    fn account_once(&self, sid: &str, level: &str, text: &str) {
        if self.accounts.said.lock().unwrap_or_else(|e| e.into_inner()).insert(format!("{}\n{}\n{}", sid, now_ms() / (5 * 3_600_000), text)) {
            self.emit(json!({"t": "notice", "sid": sid, "level": level, "text": text}));
        }
    }
}
fn is_claude(l: &Live) -> bool {
    l.card_id.as_deref().is_some_and(|c| c.starts_with("claude:"))
}
fn model_of(l: &Live) -> String {
    l.card_id.as_deref().and_then(|c| c.strip_prefix("claude:")).unwrap_or("").to_string()
}
fn ticks(rec: &Value) -> Vec<String> {
    rec["spare"].as_array().into_iter().flatten().filter_map(Value::as_str).map(String::from).collect()
}
/// a project has its own ticks, and what belongs to none those of the list
fn ticks_of(l: &List, rec: &Value) -> Vec<String> {
    if rec["id"].is_string() && rec["id"] != json!(crate::chats::PLAIN) { ticks(rec) } else { l.spare.clone() }
}
/// was anything done for the last message already? (That its plan is used up is no answer)
fn worked(msgs: &[Value]) -> bool {
    msgs.iter().rev().take_while(|m| m["role"] != json!("user")).any(|m| {
        let said = crate::util::text_of(&m["content"]);
        m["role"] == json!("toolResult") || m["role"] == json!("assistant") && !said.trim().is_empty() && used_up(&said).is_none()
    })
}
/// of a role's spec: whose account its work starts with (projects.rs)
impl SubSpec {
    pub(crate) fn account(&self, be: &Shared) -> String {
        be.account_of_role(&self.pid, &self.parent, &self.role)
    }
}

// ------------------------------------------------------------------ the phone (phoneset.rs, phoneask.rs)
use crate::phoneset::{head, note, on, opt, pick, sw};
impl Shared {
    /// each with its plan, and the switch. An address or a way to add one is not here
    pub(crate) fn accounts_page(&self) -> Vec<Value> {
        let l = self.accounts();
        if !l.several() {
            return vec![];
        }
        let mut out = vec![head("When a plan is used up"), sw("claude-auto", SWITCH, format!("{}\n{}", SWITCH_SAY, RISK), l.auto)];
        if l.auto {
            out.push(note("These may step in where a chat belongs to no project. A project has its own list, in its Settings."));
            out.extend(l.all.iter().map(|a| sw(&format!("claude-spare:{}", word(&json!(a.0))), &a.1, "", l.spare.contains(&a.0))));
        }
        out
    }
    /// a maker as a line of that page: Claude has one for each account
    pub(crate) fn accounts_each(&self, m: (String, String)) -> Vec<(String, String)> {
        let l = self.accounts();
        if m.0 != crate::projects::provider_name("claude") || !l.several() {
            return vec![m];
        }
        l.all.iter().map(|a| (self.plan_name(&key(&a.0)), str_of(&self.account_status(&a.0), "state").to_string())).collect()
    }
    pub(crate) fn accounts_do(self: &Arc<Self>, key: &str, v: &Value) -> Result<Value, String> {
        match key.split_once(':').unwrap_or((key, "")) {
            ("claude-auto", "") => self.accounts_auto(on(v)?),
            ("claude-spare", a) => self.account_spare(None, &from_word(a).ok_or(GONE)?, on(v)?),
            _ => Err(NO_LINE.into()),
        }
        .map(|_| Value::Null)
    }
    fn account_pick(&self, now: &Value, all: String) -> Value {
        let l = self.accounts();
        let mut o = vec![opt("all", &all, "")];
        o.extend(l.all.iter().map(|a| opt(&word(&json!(a.0)), &a.1, if self.account_signed(&a.0) { "" } else { "Not signed in" })));
        if now.as_str().is_some_and(|a| !l.has(a)) {
            o.push(opt(&word(now), "An account that was removed", ""));
        }
        pick("claude-account", "Claude account", "", json!(word(now)), o)
    }
    /// a project's page: its account, and who may step in there
    pub(crate) fn account_project(&self, rec: &Value) -> Vec<Value> {
        let l = self.accounts();
        if !l.several() || rec["boundary"]["mode"] != json!("cloud-ok") {
            return vec![];
        }
        let mut out = vec![self.account_pick(&rec["account"], format!("Same as everywhere ({})", l.name(&l.first)))];
        if l.auto {
            let t = ticks(rec);
            out.push(note("When a plan is used up, these may go on with this project's work:"));
            out.extend(l.all.iter().map(|a| sw(&format!("claude-spare:{}", word(&json!(a.0))), &a.1, "", t.contains(&a.0))));
        }
        out
    }
    pub(crate) fn account_project_do(self: &Arc<Self>, pid: &str, key: &str, v: &Value) -> Result<Value, String> {
        match key.split_once(':').unwrap_or((key, "")) {
            ("claude-account", "") => self.project_account(pid, from_word(v.as_str().ok_or(NO_LINE)?).as_deref()),
            ("claude-spare", a) => self.account_spare(Some(pid), &from_word(a).ok_or(GONE)?, on(v)?),
            _ => Err(NO_LINE.into()),
        }
        .map(|_| Value::Null)
    }
    /// a chat's page: whose account answers in it
    pub(crate) fn account_chat(&self, sid: &str) -> Option<Value> {
        let l = self.accounts();
        let p = self.chat_pick(sid);
        if !l.several() || p.model["provider"] != json!("claude") {
            return None;
        }
        let (now, above) = {
            let c = self.lock();
            let mut free = c.index["chats"][sid].clone();
            free.as_object_mut().map(|o| o.remove("account"));
            let rec = p.pid.as_ref().and_then(|p| c.projects.recs.get(p)).cloned().unwrap_or_default();
            (c.index["chats"][sid]["account"].clone(), choice(&Value::Null, &free, &rec, &l.first))
        };
        Some(self.account_pick(&now, format!("Same as {} ({})", if p.pid.is_some() { "its project" } else { "everywhere" }, l.name(&above))))
    }
    pub(crate) fn account_chat_do(self: &Arc<Self>, sid: &str, v: &Value) -> Result<Value, String> {
        self.chat_account(sid, from_word(v.as_str().ok_or(NO_LINE)?).as_deref()).map(|_| Value::Null)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(ids: &[&str]) -> List {
        List { all: ids.iter().map(|i| (i.to_string(), if i.is_empty() { FIRST.into() } else { format!("n-{}", i) })).collect(), auto: true, ..Default::default() }
    }
    struct Dir(PathBuf);
    impl Dir {
        fn new() -> Dir {
            let d = std::env::temp_dir().join(format!("od-acc-{}", rand_hex(6)));
            std::fs::create_dir_all(&d).unwrap();
            Dir(d)
        }
    }
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_list_that_cannot_be_read_is_main_only_and_stays_as_it_is() {
        let d = Dir::new();
        let cfg = Config { state_dir: d.0.clone(), claude_config: d.0.join("claude"), ..Default::default() };
        assert_eq!(read(&cfg), List::default());
        let two = json!({"claude": [{"id": "", "name": "Main"}, {"id": "0f9a1b", "name": "Work"}], "default": "0f9a1b", "auto": true, "spare": ["0f9a1b", "ffffff"]});
        let l = List::of(&two).unwrap();
        assert_eq!((l.several(), l.first.as_str(), l.name("0f9a1b"), l.spare.clone(), l.json()["spare"].clone()), (true, "0f9a1b", "Work", vec!["0f9a1b".to_string()], json!(["0f9a1b"])));
        // half a file, a way out of the folder, an address as a name, one twice, one chosen that is not there: none of these is a list
        let bad = [
            "{\"claude\": [".to_string(),
            json!([]).to_string(),
            json!({"claude": [], "default": ""}).to_string(),
            json!({"claude": [{"id": "../../x", "name": "A"}], "default": "../../x"}).to_string(),
            json!({"claude": [{"id": "", "name": "me@example.org"}], "default": ""}).to_string(),
            json!({"claude": [{"id": "", "name": "A"}, {"id": "", "name": "B"}], "default": ""}).to_string(),
            json!({"claude": [{"id": "", "name": "A"}], "default": "0f9a1b"}).to_string(),
        ];
        for t in bad {
            std::fs::write(file(&cfg), &t).unwrap();
            let l = read(&cfg);
            assert!(l.broken && !l.several() && l.first.is_empty(), "{}", t);
            assert_eq!(std::fs::read_to_string(file(&cfg)).unwrap(), t);
        }
        assert_eq!((cfg.claude_home(""), cfg.claude_home("0f9a1b"), cfg.claude_home("../x")), (d.0.join("claude"), d.0.join("claude-0f9a1b"), d.0.join("claude-none")));
        assert_eq!((name_of("  My   own "), name_of("").is_err(), name_of("a@b").is_err(), name_of(&"x".repeat(25)).is_err()), (Ok("My own".into()), true, true, true));
    }
    #[test]
    fn the_most_special_choice_counts_and_none_is_no_choice() {
        let a = |s: &str| json!({"account": s});
        let n = Value::Null;
        assert_eq!(choice(&a("r"), &a("c"), &a("p"), "d"), "r");
        assert_eq!(choice(&n, &a("c"), &a("p"), "d"), "c");
        assert_eq!(choice(&json!({"account": null}), &n, &a("p"), "d"), "p");
        assert_eq!(choice(&n, &n, &n, "d"), "d");
        // (the first one is a choice too)
        assert_eq!(choice(&n, &a(""), &a("p"), "d"), "");
        for v in [Value::Null, json!(""), json!("0f9a1b")] {
            assert_eq!(json!(from_word(&word(&v))), v);
        }
    }
    #[test]
    fn only_a_plan_that_is_used_up_is_heard() {
        let row = |t: &str| used_up(t).map(|u| (u.row.unwrap_or_default(), u.says));
        assert_eq!(row("You've hit your session limit \u{b7} resets 3pm"), Some(("5 hours".into(), "3pm".into())));
        assert_eq!(row("You\u{2019}ve hit your weekly limit \u{b7} resets Mon 12:00am"), Some(("This week".into(), "Mon 12:00am".into())));
        assert_eq!(row("You've hit your Opus limit \u{b7} resets 3:45pm (Europe/Berlin)"), Some(("This week, Opus".into(), "3:45pm".into())));
        assert_eq!(row("You've hit your Sonnet limit"), Some(("This week, Sonnet".into(), "".into())));
        assert_eq!(row("You've hit your limit"), Some(("".into(), "".into())));
        for no in [
            "API Error: Claude Code is unable to respond to this request, which appears to violate our Usage Policy",
            "This message was flagged. You've hit your session limit",
            "API Error: 529 Overloaded",
            "API Error: Server is temporarily limiting requests (not your usage limit)",
            "Your credit balance is too low",
            "You've hit your monthly spend limit",
            "You've hit your org's monthly limit",
            "This model requires usage credits",
            "Not logged in \u{b7} Please run /login",
            "Your account has been disabled",
            "Your organization has disabled this model",
            "DECLINED: I will not hit your limit",
            "There's an issue with the selected model (claude-opus-5-6). It may not exist or you may not have access to it.",
            "Prompt is too long",
            "",
        ] {
            assert_eq!(used_up(no), None, "{}", no);
        }
    }
    #[test]
    fn the_event_of_a_turned_away_request_brings_the_time() {
        let mut m = Mine::default();
        heard(&mut m, &json!({"status": "allowed_warning", "rateLimitType": "five_hour", "resetsAt": 1_798_653_600}));
        assert!(m.out.is_none());
        heard(&mut m, &json!({"status": "rejected", "rateLimitType": "five_hour", "resetsAt": 1_798_653_600}));
        let u = m.out.unwrap().1;
        assert_eq!((u.row.as_deref(), u.until), (Some("5 hours"), Some(1_798_653_600_000)));
        let now = 1_798_653_600_000 - 60_000;
        assert!(until(&u, now).starts_with(" until ") && !until(&u, now).contains("today"));
        assert_eq!((until(&Up::default(), now), until(&Up { says: "3pm".into(), ..Default::default() }, now)), (String::new(), " until 3pm".into()));
    }
    #[test]
    fn who_steps_in() {
        let l = list(&["", "aaaaaa", "bbbbbb", "cccccc"]);
        let all: Vec<String> = l.all.iter().map(|a| a.0.clone()).collect();
        let yes = |_: &str| true;
        let some = |_: &str| Some(true);
        let go = |list: &List, ticks: &[String], now: &str, tried: &[&str], signed: &dyn Fn(&str) -> bool, may: &dyn Fn(&str) -> bool, room: &dyn Fn(&str) -> Option<bool>| {
            let tried: Vec<String> = tried.iter().map(|s| s.to_string()).collect();
            next(&Around { list, ticks, now, tried: &tried, signed, may, room })
        };
        assert_eq!(go(&l, &all, "", &[""], &yes, &yes, &some).as_deref(), Some("aaaaaa"));
        // the switch is off, or the list is a damaged one
        assert_eq!(go(&List { auto: false, ..l.clone() }, &all, "", &[], &yes, &yes, &some), None);
        assert_eq!(go(&List { broken: true, ..l.clone() }, &all, "", &[], &yes, &yes, &some), None);
        // nobody is ticked, or only somebody who is gone
        assert_eq!(go(&l, &[], "", &[], &yes, &yes, &some), None);
        assert_eq!(go(&l, &["dddddd".into()], "", &[], &yes, &yes, &some), None);
        // signed out, not with this model, no room or not known, had it already: the one after
        assert_eq!(go(&l, &all, "", &[], &|a| a != "aaaaaa", &yes, &some).as_deref(), Some("bbbbbb"));
        assert_eq!(go(&l, &all, "", &[], &yes, &|a| a != "aaaaaa", &some).as_deref(), Some("bbbbbb"));
        assert_eq!(go(&l, &all, "", &[], &yes, &yes, &|a| Some(a == "cccccc")).as_deref(), Some("cccccc"));
        assert_eq!(go(&l, &all, "", &[], &yes, &yes, &|_| None), None);
        assert_eq!(go(&l, &all, "bbbbbb", &["", "aaaaaa", "bbbbbb"], &yes, &yes, &some).as_deref(), Some("cccccc"));
        assert_eq!(go(&l, &all, "cccccc", &["", "aaaaaa", "bbbbbb", "cccccc"], &yes, &yes, &some), None);
    }
    #[test]
    fn a_limit_of_another_model_leaves_room() {
        let now = 1_000_000;
        let r = |t: &str, used: f64, resets: Value| json!({"t": t, "used": used, "resets": resets});
        let rows = json!([r("5 hours", 20.0, Value::Null), r("This week", 60.0, Value::Null), r("This week, Opus", 100.0, Value::Null), r("Extra usage", 100.0, Value::Null)]);
        assert_eq!((room(&rows, "claude-opus-5-6", now), room(&rows, "claude-sonnet-5-6", now)), (Some(false), Some(true)));
        // (its time is over)
        assert_eq!(room(&json!([r("5 hours", 100.0, json!(now - 1))]), "claude-opus-5-6", now), Some(true));
        assert_eq!((room(&json!([]), "x", now), room(&Value::Null, "x", now)), (None, None));
    }
    #[test]
    fn the_one_file_of_a_conversation_comes_along_and_the_newest_counts() {
        let d = Dir::new();
        let (a, b) = (d.0.join("claude"), d.0.join("claude-aaaaaa"));
        let id = "11111111-2222-3333-4444-555555555555";
        let at = |h: &Path| h.join("projects").join("some-slug").join(format!("{}.jsonl", id));
        std::fs::create_dir_all(at(&a).parent().unwrap()).unwrap();
        std::fs::write(at(&a), "one").unwrap();
        std::fs::write(a.join(".credentials.json"), "x").unwrap();
        std::fs::write(at(&a).with_file_name("other.jsonl"), "x").unwrap();
        let homes = [a.clone(), b.clone()];
        assert!(carry(&homes, &b, id) && std::fs::read_to_string(at(&b)).unwrap() == "one");
        assert!(!b.join(".credentials.json").exists() && std::fs::read_dir(at(&b).parent().unwrap()).unwrap().count() == 1);
        // it went on there, and comes back
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(at(&b), "one two").unwrap();
        assert!(carry(&homes, &a, id) && std::fs::read_to_string(at(&a)).unwrap() == "one two");
        // (what is there and newer stays)
        std::thread::sleep(std::time::Duration::from_millis(30));
        std::fs::write(at(&a), "one two three").unwrap();
        assert!(carry(&homes, &a, id) && std::fs::read_to_string(at(&a)).unwrap() == "one two three");
        assert!(!carry(&homes, &b, "99999999-2222-3333-4444-555555555555"));
        // whether a conversation was begun, as the chat's own file says
        let s = json!({"type": "session", "claudeSession": id});
        assert_eq!((conversation(&[s.clone()]), conversation(&[s, json!({"type": "claude_started", "claudeSession": id})]).as_deref()), (None, Some(id)));
        assert_eq!(conversation(&[json!({"type": "claude_started", "claudeSession": "../../../x"})]), None);
    }
    #[test]
    fn each_account_has_its_own_view_of_the_models_and_plans() {
        let mut l = vec![
            json!({"provider": "claude", "id": "m", "ready": true, "note": "", "accounts": {"": {"ready": true, "note": "", "barred": null}, "aaaaaa": {"ready": true, "note": "not in your plan", "barred": true}}}),
            json!({"provider": "codex", "id": "g", "ready": true}),
        ];
        let before = l.clone();
        show_as(&mut l, "aaaaaa");
        assert!(l[0]["barred"] == json!(true) && l[0]["note"] == json!("not in your plan") && l[1] == before[1] && !crate::barred::open(&l[0]));
        show_as(&mut l, "");
        assert_eq!(l, before);
        let v = json!({"list": [{"maker": "claude", "account": ""}, {"maker": "claude:aaaaaa", "account": "aaaaaa"}, {"maker": "codex"}]});
        let makers = |v: Value| v["list"].as_array().unwrap().iter().map(|p| str_of(p, "maker").to_string()).collect::<Vec<_>>();
        assert_eq!((makers(plans_as(v.clone(), "")), makers(plans_as(v, "aaaaaa"))), (vec!["claude".to_string(), "claude:aaaaaa".into(), "codex".into()], vec!["claude:main".to_string(), "claude".into(), "codex".into()]));
        assert_eq!((of_key("claude"), of_key(&key("aaaaaa")), of_key("codex"), of_key("claude:../x")), (Some(""), Some("aaaaaa"), None, None));
    }
    /// the new folders are as closed as the first one: whoever asks what a file there is gets the same answer
    #[test]
    fn the_folders_beside_the_first_are_as_closed_as_it_is() {
        let d = Dir::new();
        let mut cfg = Config { llm_root: d.0.clone(), state_dir: d.0.join("app").join("state"), claude_config: d.0.join("state").join("claude"), ..Default::default() };
        cfg.root = d.0.join("app");
        let (a, b) = (cfg.claude_home(""), cfg.claude_home("aaaaaa"));
        let work = d.0.join("state");
        for f in [".credentials.json", ".claude.json", "projects/x/y.jsonl", "settings.json"] {
            let f = crate::os::native(f);
            for h in [&a, &b] {
                std::fs::create_dir_all(h.join(&f).parent().unwrap()).unwrap();
                std::fs::write(h.join(&f), "x").unwrap();
            }
            for away in [false, true] {
                let shut = crate::toolbox::Shut::new(&cfg, &work, &work, away, &[]);
                let why = |h: &PathBuf| shut.why(&h.join(&f), &realpath(&h.join(&f)).unwrap());
                assert!(why(&a).is_some() && why(&a) == why(&b), "{:?} {:?} {:?}", f, why(&a), why(&b));
            }
            assert_eq!(crate::egress::secret_place(a.join(&f).strip_prefix(&d.0).unwrap()), crate::egress::secret_place(b.join(&f).strip_prefix(&d.0).unwrap()));
            assert_eq!(crate::own::of(&cfg, &a.join(&f)), crate::own::of(&cfg, &b.join(&f)));
        }
        assert_eq!((as_first("state/claude-aaaaaa/.credentials.json"), as_first("state/claude-aaaaaa"), as_first("state/claude-old/x"), as_first("state/codex/auth.json")), ("state/claude/.credentials.json".to_string(), "state/claude".into(), "state/claude-old/x".into(), "state/codex/auth.json".into()));
    }
    #[test]
    fn what_was_done_before_the_plan_ended_is_not_done_twice() {
        let u = json!({"role": "user", "content": "do it"});
        let a = |t: &str| json!({"role": "assistant", "content": [{"type": "text", "text": t}]});
        assert!(!worked(&[a("before"), u.clone()]) && !worked(&[u.clone(), a("You've hit your session limit"), a("")]));
        assert!(worked(&[u.clone(), a("I begin"), a("")]) && worked(&[u, json!({"role": "toolResult", "content": "x"})]));
    }
    /// "Sign in" of one more account opens the same file, which takes nothing but such a folder's name
    #[test]
    fn the_sign_in_file_takes_the_name_of_a_folder() {
        let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("installer");
        let (cmd, sh) = (std::fs::read_to_string(at.join("claude-signin.cmd")).unwrap(), std::fs::read_to_string(at.join("claude-signin.sh")).unwrap());
        assert!(takes_a_name(&cmd, false) && takes_a_name(&sh, true) && !takes_a_name("\"%CLAUDE_EXE%\" auth login", false));
        assert!(cmd.contains(&format!("\"WHO=claude-{}\"", "[0-9a-f]".repeat(6))) && sh.contains("^claude(-[0-9a-f]{6})?$"));
        let d = Dir::new();
        let cfg = Config { state_dir: d.0.clone(), claude_config: d.0.join("claude"), test_mode: true, ..Default::default() };
        write_json(&file(&cfg), &List { all: vec![(String::new(), "Main".into()), ("0f9a1b".into(), "Work".into())], ..Default::default() }.json()).unwrap();
        assert_eq!((sign_in_word(&cfg, &at, "0f9a1b"), sign_in_word(&cfg, &at, "0f9a1c").is_err()), (Ok("claude-0f9a1b".into()), true));
    }
    /// no tool of a model's has any of this
    #[test]
    fn no_model_has_a_way_to_it() {
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() { walk(&p, out) } else { out.push(p) }
            }
        }
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut l = vec![];
        for d in ["src/toolbox", "src/web", "src/screen", "extensions"] {
            walk(&root.join(d), &mut l);
        }
        l.extend(["arch.rs", "autoteam.rs", "abreast.rs", "board.rs", "question.rs", "subagents.rs"].map(|f| root.join("src").join(f)));
        let calls = ["account_add(", "account_rename(", "account_remove(", "account_first(", "accounts_auto(", "account_spare(", "project_account(", "chat_account("];
        for f in l {
            let t = std::fs::read_to_string(&f).unwrap_or_default();
            assert!(!calls.iter().any(|c| t.contains(c)), "{}", f.display());
        }
        // (and the phone chooses, but adds and takes away nothing)
        for f in ["phoneset.rs", "phoneask.rs", "phone.rs", "phonechats.rs", "phonework.rs", "termdesk.rs"] {
            let t = std::fs::read_to_string(root.join("src").join(f)).unwrap();
            assert!(!["account_add(", "account_remove(", "account_rename(", "account_first(", concat!("signin::", "open(")].iter().any(|c| t.contains(c)), "{}", f);
        }
    }
}
