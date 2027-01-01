// How the models compare, in one place, and "Vabrik chooses": the first entry of a chat's model menu. With its first message a chat
// gets a model and an effort that fit what it asks for, and the chat says which and why, with a way to change it.
//
//   who may     what the chat's folder and the owner's switches let in (chats.rs may_answer), signed in, and never one that is paid by
//               use, runs on another PC or in the cloud. A folder that stays on this PC gets a model of this PC
//   which       from the owner's favorites; as strong as the work needs; the better record on this PC; the one whose plan has room
//   once        it is chosen for the first message and stays. A change later is the owner's: in the middle of a chat it would have to be
//               read again from the start by another model. It is never changed because a model declined something (passon.rs has its own list)
//   no model is asked for any of this: the words of the message decide
use crate::core::Shared;
use crate::notes::mkey;
use crate::projects::{mref_of, one_line};
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

pub const PROVIDER: &str = "vabrik";
pub const CHOOSE: &str = "choose";
pub const NAME: &str = "Vabrik chooses";

pub fn is(m: &Value) -> bool {
    m["provider"] == json!(PROVIDER) && m["id"] == json!(CHOOSE)
}
pub fn mref() -> Value {
    json!({"provider": PROVIDER, "id": CHOOSE})
}

/// what a model can do and costs beside the others of its maker: 1 a lighter one, 2 the usual one, 3 the strongest. Only what is known: a
/// new name counts as the usual one
pub fn weight(id: &str) -> u8 {
    // (by its family, so that the next version of one weighs the same)
    let of = |l: &[&str]| l.iter().any(|w| id.starts_with(w));
    if of(&["claude-haiku"]) || id.starts_with("gpt-") && id.ends_with("-luna") {
        1
    } else if of(&["claude-mythos", "claude-fable", "claude-opus"]) || id.starts_with("gpt-") && id.ends_with("-astra") {
        3
    } else {
        2
    }
}

/// the same for a row of a list: one that Vabrik does not know by name weighs what its exam says (exam.rs)
pub fn heavy(r: &Value) -> u8 {
    let (id, e) = (str_of(r, "id"), &r["exam"]);
    let known = crate::claude::MODELS.iter().map(|m| m.0).chain(crate::codex::MODELS.iter().map(|m| m.0)).chain(crate::gemini::MODELS.iter().map(|m| m.0)).any(|k| k == id);
    match (e[1].as_u64(), e[2].as_u64()) {
        (Some(best), Some(n)) if !known && n > 0 && best * 10 >= n * 9 => 3,
        (Some(best), Some(n)) if !known && n > 0 && best * 2 <= n => 1,
        _ => weight(id),
    }
}

/// what a message asks for
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Work {
    /// a short question
    Small,
    /// something to write, to read or to think through
    Words,
    /// something to build or to repair
    Code,
    /// a picture, a video: a model of this PC makes it, if there is one
    Picture,
    Clip,
}
impl Work {
    /// how strong a model, and how hard it thinks
    fn needs(self) -> (u8, &'static str) {
        match self {
            Work::Small => (2, "low"),
            Work::Words | Work::Picture | Work::Clip => (2, "medium"),
            Work::Code => (3, "high"),
        }
    }
    fn says(self) -> &'static str {
        match self {
            Work::Small => "a short question",
            Work::Words => "something to write or think through",
            Work::Code => "something to build",
            Work::Picture => "it makes pictures",
            Work::Clip => "it makes videos",
        }
    }
}
/// `code`: the chat works in a project or a folder of the owner's
pub fn work(text: &str, files: usize, code: bool) -> Work {
    let low = text.to_lowercase();
    let w: Vec<&str> = low.split(|c: char| !c.is_alphanumeric() && c != '\'').filter(|w| !w.is_empty()).collect();
    let any = |l: &[&str]| w.iter().any(|x| l.contains(x));
    let near = |l: &[&str]| w.iter().take(14).any(|x| l.contains(x));
    let built = any(&["app", "apps", "game", "website", "site", "page", "webpage", "script", "program", "tool", "function", "class", "code", "bug", "bugs", "api", "server", "database", "test", "tests", "component", "button", "repo", "branch", "crash", "error", "compile", "build", "plugin", "mod", "dashboard", "bot", "feature"]);
    let makes = any(&["make", "build", "create", "write", "add", "fix", "change", "implement", "refactor", "rename", "remove", "delete", "update", "convert", "design", "port", "improve", "clean", "finish", "debug", "repair", "sort", "organize", "generate", "set", "install", "move", "rewrite", "redo", "continue", "optimize", "code"]);
    // ("draw a fox", "a picture of a fox": but not "a page with pictures of foxes")
    let shows = near(&["draw", "paint", "sketch"]) || makes && near(&["picture", "image", "photo", "drawing", "painting", "illustration", "wallpaper"]);
    let moves = (makes || near(&["animate"])) && near(&["video", "clip", "film", "movie", "animate"]);
    if !code && files == 0 && !built && (moves || shows) {
        return if moves { Work::Clip } else { Work::Picture };
    }
    if low.contains("```") || makes && (built || code) {
        return Work::Code;
    }
    if makes || files > 0 || code || w.len() > 35 {
        return Work::Words;
    }
    Work::Small
}

/// what is known when a model is chosen
pub struct Around<'a> {
    /// the models that may answer here, in the order of the menus
    pub rows: &'a [Value],
    pub records: &'a [Value],
    /// how much of its plan a model has used, in percent
    pub used: &'a dyn Fn(&Value) -> Option<f64>,
}
/// a plan with less than this left is no place to begin something
const FULL: f64 = 95.0;
/// a plan whose numbers nobody knows counts as one like this
const UNKNOWN: f64 = 40.0;
/// from here on the strongest are spared
pub const LOW: f64 = 80.0;

#[derive(Debug, PartialEq, Clone)]
pub struct Choice {
    pub model: Value,
    pub label: String,
    pub effort: String,
    pub why: String,
}
/// takes more of the plan than others that are as strong
pub fn dear(id: &str) -> bool {
    id.starts_with("claude-mythos") || id.starts_with("claude-fable")
}
/// how much of a kind of work a model got wrong here, in a thousand. Too little of it: what its exam says, and without one something in between
pub fn missed(records: &[Value], kind: &str, r: &Value) -> u64 {
    let (right, all, _) = crate::track::count(records, kind, &mkey(r));
    if all >= crate::track::LEAST { 1000 - (1000 * right / all) as u64 } else if let (Some(best), Some(n @ 1..)) = (r["exam"][1].as_u64(), r["exam"][2].as_u64()) { 1000 - 1000 * best.min(n) / n } else { 200 }
}
pub fn choose(work: Work, a: &Around) -> Option<Choice> {
    let (want, effort) = work.needs();
    let local: Vec<&Value> = a.rows.iter().filter(|r| r["provider"] == json!("local")).collect();
    let name = |r: &Value| str_of(r, "label").to_string();
    let take = |r: &Value, effort: &str, why: String| {
        let l: Vec<&str> = r["levels"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        // (a model with fewer steps: the nearest one that is not below)
        let all = ["off", "minimal", "low", "medium", "high", "xhigh", "max"];
        let at = |w: &str| all.iter().position(|x| *x == w).unwrap_or(3);
        let e = l.iter().find(|x| at(x) >= at(effort)).or(l.last()).map(|x| x.to_string()).unwrap_or_default();
        Some(Choice { model: json!({"provider": r["provider"], "id": r["id"]}), label: name(r), effort: e, why })
    };
    if matches!(work, Work::Picture | Work::Clip) {
        let films = work == Work::Clip;
        if let Some(r) = local.iter().find(|r| r["draws"] == json!(true) && (r["films"] == json!(true)) == films) {
            return take(r, "", work.says().into());
        }
    }
    let kind = if work == Work::Code { "code" } else { "writing" };
    let here = || {
        let l: Vec<&Value> = local.iter().copied().filter(|r| r["draws"] != json!(true)).collect();
        // (the one that is loaded; then one that has loaded here before; the small one that comes with Vabrik only when there is no other)
        l.iter().enumerate().min_by_key(|(n, r)| (r["now"] != json!(true), r["packed"] == json!(true), r["loads"] != json!(true), missed(a.records, kind, r), *n)).map(|x| *x.1)
    };
    // (Devin's plan is counted in pieces of work, and a service is paid by use: neither is begun without the owner)
    let far: Vec<(usize, &Value, f64)> = a.rows.iter().enumerate().filter(|(_, r)| ["claude", "codex", "gemini"].contains(&str_of(r, "provider"))).map(|(n, r)| (n, r, (a.used)(r).unwrap_or(UNKNOWN))).collect();
    let best = far.iter().filter(|x| x.2 < FULL).min_by_key(|(n, r, used)| {
        let want = if *used >= LOW { want.min(2) } else { want };
        (r["fav"] == json!(false), heavy(r).abs_diff(want), dear(str_of(r, "id")), missed(a.records, kind, r), (*used / 20.0) as u64, *n)
    });
    let Some((_, r, used)) = best else {
        let r = here()?;
        return take(r, effort, if far.is_empty() { "it runs on this PC".into() } else { "your plans are nearly used up, and it runs on this PC".into() });
    };
    let (right, all, _) = crate::track::count(a.records, kind, &mkey(r));
    let mut why = vec![work.says().to_string()];
    if all >= crate::track::LEAST {
        why.push(format!("{} of {} right here so far", right, all));
    }
    if (a.used)(r).is_some() {
        why.push(format!("{} % of its plan left", (100.0 - used).round().max(0.0)));
    }
    take(r, effort, why.join(", "))
}

/// the owner's word for the model that Vabrik chose, under the message it was chosen for
fn line_of(c: &Value) -> Option<Value> {
    let label = c["label"].as_str()?;
    let e = str_of(c, "effort");
    let effort = if e.is_empty() || e == "off" { String::new() } else { format!(", effort {}", e) };
    Some(json!({"role": "notice", "level": "info", "text": format!("Vabrik chose {}{}: {}", label, effort, str_of(c, "why")), "chose": {"provider": c["provider"], "id": c["id"], "label": label}, "at": c["at"]}))
}
/// the message stands in the chat now (core.rs)
pub(crate) fn arrived(c: &mut crate::core::Core, id: &str, at: &Value) -> Option<Value> {
    let r = c.index.get_mut("chats")?.get_mut(id)?.get_mut("chose")?;
    r.as_object_mut()?.remove("new")?;
    r["at"] = at.clone();
    let mut e = line_of(r)?;
    (e["t"], e["sid"]) = (json!("notice"), json!(id));
    Some(e)
}
/// the models of a list, and "Vabrik chooses" where it is offered: for who names one by a word
pub fn with(cat: &Value) -> Vec<Value> {
    cat["list"].as_array().into_iter().flatten().chain(Some(&cat["choose"]).filter(|c| c.is_object())).cloned().collect()
}
/// the entry of the model menus, where there is something to choose from
pub fn row(list: &[Value]) -> Option<Value> {
    let n = list.iter().filter(|r| r["ready"] == json!(true) && r["draws"] != json!(true) && !["node", crate::service::PROVIDER].contains(&str_of(r, "provider"))).count();
    (n > 1).then(|| json!({"provider": PROVIDER, "id": CHOOSE, "label": NAME, "group": "", "levels": [], "def": "", "ready": true, "note": "", "now": false, "say": "A model and an effort that fit your first message"}))
}

impl Shared {
    /// how much of its plan a model has used: the fullest of the limits that count for it ("This week, Opus" only for an Opus)
    pub(crate) fn plan_used(plans: &Value, r: &Value) -> Option<f64> {
        let id = str_of(r, "id").to_lowercase();
        let l = plans["list"].as_array()?.iter().find(|p| p["maker"] == r["provider"])?["rows"].as_array()?;
        l.iter().filter(|x| str_of(x, "t").split_once(", ").is_none_or(|(_, of)| id.contains(&of.to_lowercase()))).filter_map(|x| x["used"].as_f64()).reduce(f64::max)
    }
    /// the model for this work in this place: of those that may answer there now
    pub(crate) fn chosen_for(&self, pid: Option<&str>, cwd: &Path, work: Work) -> Result<Choice, String> {
        let rec = pid.and_then(|p| self.lock().projects.recs.get(p).cloned()).unwrap_or_default();
        self.chosen_as(pid, cwd, work, &self.account_of(&rec))
    }
    /// ... with this account of Claude's (accounts.rs)
    fn chosen_as(&self, pid: Option<&str>, cwd: &Path, work: Work, acc: &str) -> Result<Choice, String> {
        let mut cat = self.chat_catalogue();
        cat["list"].as_array_mut().map(|l| crate::accounts::show_as(l, acc));
        let mut no = String::new();
        let rows: Vec<Value> = cat["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| r["ready"] == json!(true) && crate::barred::open(r) && !(pid.is_some() && r["draws"] == json!(true)))
            .filter(|r| self.may_answer(pid, cwd, r).map_err(|e| no = e).is_ok())
            .cloned()
            .collect();
        let (records, plans) = (self.score_records(), crate::accounts::plans_as(self.plans_view(), acc));
        choose(work, &Around { rows: &rows, records: &records, used: &|r| Self::plan_used(&plans, r) })
            .ok_or_else(|| if no.is_empty() { "There is no model yet that could answer here. Load one under Settings, Models on this PC, or sign in to Claude, Gemini or Codex.".into() } else { no })
    }
    /// is a model still to be chosen for this chat?
    pub(crate) fn chooses(&self, id: &str) -> bool {
        self.lock().index["chats"][id]["choose"] == json!(true)
    }
    /// ... now, for the message that is about to go
    pub(crate) fn choose_now(self: &Arc<Self>, id: &str, text: &str, files: usize) -> Result<(), String> {
        let row = self.chat_row(id).ok_or("That chat is not there any more.")?;
        let (pid, cwd) = (row["project"].as_str().filter(|p| *p != crate::chats::PLAIN), Path::new(str_of(&row, "cwd")));
        let code = pid.is_some() || cwd != self.chats_folder();
        let c = self.chosen_as(pid, cwd, work(text, files, code), &self.account_of_chat(id))?;
        self.chat_put(id, |r| {
            r["model"] = c.model.clone();
            if !c.effort.is_empty() {
                r["thinking"] = json!(c.effort);
            }
            r["chose"] = json!({"provider": c.model["provider"], "id": c.model["id"], "label": one_line(&c.label, 60), "effort": c.effort, "why": c.why, "new": true, "at": now_ms()});
            if let Some(o) = r.as_object_mut() {
                o.remove("choose");
            }
        });
        Ok(())
    }
    /// which one it was, under the message it was chosen for
    pub(crate) fn chose_into(&self, id: &str, h: &mut Vec<Value>) {
        let c = self.lock().index["chats"][id]["chose"].clone();
        let (Some(e), at) = (line_of(&c).filter(|_| c["new"].is_null()), c["at"].as_u64().unwrap_or(0)) else { return };
        let far = |m: &Value| m["at"].as_u64().map_or(u64::MAX, |x| x.abs_diff(at));
        if let Some((i, _)) = h.iter().enumerate().filter(|(_, m)| m["role"] == json!("user") && far(m) < 3000).min_by_key(|(_, m)| far(m)) {
            h.insert(i + 1, e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(p: &str, id: &str, fav: bool) -> Value {
        json!({"provider": p, "id": id, "label": id, "ready": true, "fav": fav, "levels": ["low", "medium", "high", "xhigh"]})
    }
    fn got(w: Work, rows: &[Value], records: &[Value], used: &[(&str, f64)]) -> Option<(String, String, String)> {
        let u = |r: &Value| used.iter().find(|x| x.0 == str_of(r, "provider")).map(|x| x.1);
        choose(w, &Around { rows, records, used: &u }).map(|c| (str_of(&c.model, "id").to_string(), c.effort, c.why))
    }
    #[test]
    fn what_a_message_asks_for() {
        for (t, files, code, want) in [
            ("What is the capital of Peru?", 0, false, Work::Small),
            ("hey, how are you", 0, false, Work::Small),
            ("make me a game", 0, false, Work::Code),
            ("Write a small script that renames my photos", 0, false, Work::Code),
            ("there is a bug, fix it", 0, false, Work::Code),
            ("add a dark theme", 0, true, Work::Code),
            ("how does the login work here?", 0, true, Work::Words),
            ("Write a letter to my landlord about the heating", 0, false, Work::Words),
            ("what does this say?", 1, false, Work::Words),
            ("draw a fox in the snow", 0, false, Work::Picture),
            ("Make a picture of a lighthouse at night", 0, false, Work::Picture),
            ("make a page with pictures of foxes", 0, false, Work::Code),
            ("make a video of a boat in a storm", 0, false, Work::Clip),
            ("What is a good film for tonight?", 0, false, Work::Small),
            ("draw the logo into the header", 0, true, Work::Words),
        ] {
            assert_eq!(work(t, files, code), want, "{}", t);
        }
    }
    #[test]
    fn as_strong_as_the_work_needs() {
        let l = [row("claude", "claude-opus-5-6", true), row("claude", "claude-sonnet-5-6", true), row("claude", "claude-haiku-5-5", true), row("codex", "gpt-6.3-astra", true), row("local", "qwen", true)];
        let id = |w, u: &[(&str, f64)]| got(w, &l, &[], u).unwrap().0;
        assert_eq!((id(Work::Code, &[]).as_str(), id(Work::Words, &[]).as_str(), id(Work::Small, &[]).as_str()), ("claude-opus-5-6", "claude-sonnet-5-6", "claude-sonnet-5-6"));
        // (as strong as another one, but dearer: only when it is the favorite)
        let two = |fav| [row("claude", "claude-mythos-5-2", true), row("claude", "claude-opus-5-6", fav)];
        assert_eq!((got(Work::Code, &two(true), &[], &[]).unwrap().0, got(Work::Code, &two(false), &[], &[]).unwrap().0), ("claude-opus-5-6".into(), "claude-mythos-5-2".into()));
        assert_eq!(got(Work::Code, &l, &[], &[("claude", 38.0)]).unwrap(), ("claude-opus-5-6".into(), "high".into(), "something to build, 62 % of its plan left".into()));
        // as good as the other, and its plan has more room
        assert_eq!(id(Work::Code, &[("claude", 70.0), ("codex", 10.0)]), "gpt-6.3-astra");
        // little left: the strongest is spared. Nearly nothing: another maker, and then this PC
        assert_eq!(id(Work::Code, &[("claude", 85.0), ("codex", 96.0)]), "claude-sonnet-5-6");
        assert_eq!(id(Work::Code, &[("claude", 97.0), ("codex", 50.0)]), "gpt-6.3-astra");
        let c = got(Work::Code, &l, &[], &[("claude", 97.0), ("codex", 99.0)]).unwrap();
        assert!(c.0 == "qwen" && c.2.contains("nearly used up"), "{:?}", c);
        // the owner's favorites first
        let l = [row("claude", "claude-opus-5-6", false), row("claude", "claude-sonnet-5-6", true)];
        assert_eq!(got(Work::Code, &l, &[], &[]).unwrap().0, "claude-sonnet-5-6");
    }
    #[test]
    fn a_better_record_here_counts() {
        let l = [row("claude", "claude-opus-5-6", true), row("codex", "gpt-6.3-astra", true)];
        let rec = |m: &str, ok: bool| json!({"kind": "code", "pieces": [{"model": m, "role": "coder", "first": true, "right": ok, "ms": 60_000}]});
        let r: Vec<Value> = (0..10).map(|i| rec("codex/gpt-6.3-astra", i > 0)).chain((0..10).map(|i| rec("claude/claude-opus-5-6", i > 4))).collect();
        let (right, all, _) = crate::track::count(&r, "code", "codex/gpt-6.3-astra");
        if all >= crate::track::LEAST {
            let c = got(Work::Code, &l, &r, &[]).unwrap();
            assert_eq!((c.0.as_str(), right, all), ("gpt-6.3-astra", 9, 10));
            assert!(c.2.contains("9 of 10 right here so far"), "{}", c.2);
        } else {
            panic!("the records of this test are not read: {} {}", right, all);
        }
    }
    #[test]
    fn never_what_costs_by_use_and_a_picture_only_from_a_picture_model() {
        let mut paint = row("local", "painter", true);
        paint["draws"] = json!(true);
        let mut small = row("local", "small", true);
        small["packed"] = json!(true);
        let l = [row("service", "deepseek", true), row("devin", "swe", true), paint.clone(), small.clone(), row("local", "qwen", true)];
        assert_eq!(got(Work::Code, &l, &[], &[]).unwrap().0, "qwen");
        assert_eq!(got(Work::Picture, &l, &[], &[]).unwrap().0, "painter");
        assert_eq!(got(Work::Clip, &l, &[], &[]).unwrap().0, "qwen");
        assert_eq!(got(Work::Code, &[small, paint.clone()], &[], &[]).unwrap().0, "small");
        assert!(got(Work::Code, &[paint, row("service", "deepseek", true)], &[], &[]).is_none());
    }
}
