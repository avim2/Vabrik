// Subagents of a chat, on whichever model the owner chose for them ("Opus with DeepSeek as its subagents"). No roles and no team:
// one more setting of the chat, in the menu of its model and as /subagents. As long as one is chosen the chat's model has a tool
// more, `subagents`, whatever program is behind it (toolbox/way.rs offers it); it hands out briefs, they work at the same time,
// each knows nothing but its brief, and their reports come back as the answer.
//
// The rules are those of the chat itself, looked at when one is chosen and again at every call: a company's model only where it
// may answer (may_answer), nothing of what stays on this PC (may_hear), the same cards and the same freedom, the same check for
// passwords and keys, the same limit of a paid service. One that declines a task ends it: it is not handed to another model.
//
// A role of a team can have them too: chosen for the role on
// the Team page. Then each of its workers has the tool. Its subagents work in the worker's own copy, may do no more than the worker, end with it,
// and what they change is part of the worker's work: one diff, one review, one Apply.
use crate::chats::{PLAIN, short};
use crate::core::{LiveKind, Shared};
use crate::projects::{SubSpec, is_cloud_provider, mref_of, one_line, same_task};
use crate::toolbox::{Answer, Here, Part, Tool};
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const NAME: &str = "subagents";
/// what they are called on a card, in the log of what was sent, and in the list beside the chat
pub const ROLE: &str = "subagent";
/// how many briefs one call may have, and how many of them are at work at once: a company's models, and one on this PC
const MOST: usize = 12;
const AT_ONCE: (u64, u64) = (4, 1);
/// so much of one report comes back to the chat; the whole of it is a click away
const REPORT: usize = 12_000;

/// what the models are told. It is offered when a subagent model is chosen (way.rs toolbox_state) and run by the chat itself (core.rs)
pub const TOOL: Tool = Tool {
    name: NAME,
    label: "Subagents",
    about: "Hand pieces of work to subagents, on the model the owner chose. Each knows only your brief, works in this chat's folder and reports back; the pieces of one call run at the same time. For when the owner asks, and for pieces that do not need each other. Do small things yourself. A brief says all: goal, files, what to leave alone, what to give back. Check a report before you build on it. If one DECLINES, stop and tell the owner; do not try it another way.",
    parts: &[
        Part { name: "tasks", kind: "array", about: "one complete brief for each subagent, at most 12", must: true, only: &[] },
        Part { name: "may_change", kind: "boolean", about: "true: they may change files and run commands too, one at a time; the owner is asked. Else they only read", must: false, only: &[] },
    ],
    writes: "",
    fits: |_: &Here| false,
    run: |_: &Value, _: &Here| -> Result<Answer, String> { Err("Only the model of a chat has subagents, and only when the owner chose one for them.".into()) },
};

/// what a subagent is told before its brief (projects.rs, run_sub_pi)
pub fn rules(perm: &str) -> String {
    let may = if perm == "read" { "You only read: change nothing." } else { "You may change files in this folder where the brief asks for it; the owner is asked before each change." };
    format!(
        "You are a subagent of a chat in Vabrik. Another model handed you one piece of its work. You see only the brief below, not the chat. Work only on that brief, in this folder. {} Nobody can answer a question of yours: decide what the brief leaves open and say so. When you are done, reply with a short plain-text report of what you found or changed, with the files and lines it stands on. If something you need is missing (a file, a right), reply with one line that starts with BLOCKED: and what is missing. If you will not do the task, reply with one line that starts with DECLINED: and the reason.",
        may
    )
}
/// the model a role's workers may hand pieces to: {provider, id}. None: they do all of it themselves
pub fn of_role(role: &Value) -> Option<&Value> {
    Some(&role["helpers"]).filter(|h| h["id"].as_str().is_some_and(|m| !m.is_empty()))
}
/// can workers on this model have subagents on that one? Two models of this PC would each wait for the graphics card that the other holds
pub fn fits(lead: &Value, helper: &Value) -> Result<(), String> {
    match (str_of(lead, "provider"), str_of(helper, "provider")) {
        ("node", _) => Err("A role on another PC works without subagents.".into()),
        (_, "node") => Err("A model on another PC cannot be a subagent. Choose a model on this PC or a company's.".into()),
        ("local", "local") => Err("This role's own model needs the graphics card while its subagents work. Choose a company's model for them.".into()),
        _ => Ok(()),
    }
}
/// what a chat has chosen: { model: {provider, id}, thinking }
pub fn chosen(chat: &Value) -> Option<&Value> {
    Some(&chat["subs"]).filter(|s| s["model"]["id"].as_str().is_some_and(|m| !m.is_empty()))
}
/// the briefs of a call, in order
fn briefs(p: &Value) -> Result<Vec<String>, String> {
    // (some models write a list of one as a text)
    let l: Vec<String> = match &p["tasks"] {
        Value::Array(a) => a.iter().map(|t| t.as_str().map(String::from).or_else(|| t["task"].as_str().map(String::from)).unwrap_or_else(|| js_string(t))).collect(),
        Value::String(s) => vec![s.clone()],
        _ => vec![],
    };
    let l: Vec<String> = l.into_iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
    match l.len() {
        0 => Err("The call has no task: give at least one brief in tasks.".into()),
        n if n > MOST => Err(format!("{} tasks are too many for one call. At most {}.", n, MOST)),
        _ => Ok(l),
    }
}

impl Shared {
    /// does this chat's model have the tool now?
    pub(crate) fn has_subagents(&self, kind: &LiveKind, sid: &str) -> bool {
        match kind {
            LiveKind::Plain | LiveKind::Orch { .. } => chosen(&self.lock().index["chats"][sid]).is_some(),
            LiveKind::Sub { pid, sub, .. } => self.helpers_of(pid, sub).is_some(),
            _ => false,
        }
    }
    /// a worker of a team whose role has subagents: (its record, its role). A subagent has none itself, and a checker of hidden tests has none
    fn helpers_of(&self, pid: &str, sub: &str) -> Option<(Value, Value)> {
        let c = self.lock();
        let rec = c.projects.recs.get(pid)?;
        let s = rec["subs"].as_array()?.iter().find(|s| s["id"] == json!(sub))?;
        if matches!(str_of(s, "kind"), NAME | "holdout") {
            return None;
        }
        let role = rec["roster"].as_array()?.iter().find(|r| r["name"] == s["role"])?;
        (of_role(role).is_some() && fits(&s["model"], &role["helpers"]).is_ok()).then(|| (s.clone(), role.clone()))
    }
    /// may this model work for the workers of a role? Asked when the role is saved, and at every call
    pub(crate) fn helper_card(&self, rec: &Value, lead: &Value, m: &Value) -> Result<Value, String> {
        fits(lead, m)?;
        let card = self.check_model(&rec["boundary"], Path::new(str_of(rec, "folder")), m, "a subagent")?;
        if crate::pictures::draws(&card) {
            return Err(format!("{} It cannot be a subagent.", crate::pictures::makes(&card)));
        }
        Ok(card)
    }
    /// a worker's turn is over, whatever ended it: its subagents end with it
    pub(crate) fn helpers_end(&self, sub: &str) {
        let lids: Vec<u64> = {
            let mut c = self.lock();
            let ids: Vec<String> = c.projects.recs.values().flat_map(|r| r["subs"].as_array().into_iter().flatten())
                .filter(|s| s["via"] == json!(sub) && s["kind"] == json!(NAME) && matches!(str_of(s, "status"), "queued" | "working" | "waiting"))
                .map(|s| str_of(s, "id").to_string()).collect();
            let l = ids.iter().filter_map(|i| c.projects.sub_lids.get(i).copied()).collect();
            c.projects.cancel.extend(ids);
            l
        };
        lids.into_iter().for_each(|l| self.abort_live(l));
    }
    /// one call of the tool by a worker of a team
    pub(crate) fn helpers_run(self: &Arc<Self>, pid: &str, parent: &str, sub: &str, cwd: &Path, p: &Value) -> Value {
        let err = |t: String| json!({"text": t, "isError": true, "taskIds": []});
        let tasks = match briefs(p) { Ok(t) => t, Err(e) => return err(e) };
        let stops = self.stops_of(parent);
        let Some((s, role)) = self.helpers_of(pid, sub) else { return err("The owner has switched subagents off for your role. Do it yourself.".into()) };
        let Some(rec) = self.lock().projects.recs.get(pid).cloned() else { return err("The project is gone.".into()) };
        let m = &role["helpers"];
        if self.provider_off(pid, str_of(m, "provider")) {
            return err("Your subagents' maker is switched off for this project. Do it yourself.".into());
        }
        let card = match self.helper_card(&rec, &s["model"], m) { Ok(c) => c, Err(e) => return err(format!("Your subagents cannot work here: {} Do it yourself.", e)) };
        let (may, change) = (str_of(&s, "permission").to_string(), p["may_change"] == json!(true));
        if change && !matches!(may.as_str(), "write" | "run") {
            return err("Your role only reads, so your subagents only read too. Call again without may_change.".into());
        }
        let refused = rec["refused"].clone();
        if let Some(x) = tasks.iter().find_map(|t| self.declined(pid, Path::new(str_of(&rec, "folder")), &refused, &|x: &Value| same_task(str_of(x, "task"), t))) {
            return x;
        }
        let away = is_cloud_provider(str_of(&card, "provider"));
        let own = json!({"name": ROLE, "model": crate::projects::mref_for(&card), "account": role["account"], "thinking": crate::cards::fit_level(Some(&card), str_of(&role, "thinking")), "permission": if change { may.as_str() } else { "read" },
            "maxCopies": if away { AT_ONCE.0 } else { AT_ONCE.1 }, "job": format!("one piece of what the {} works on", str_of(&role, "name"))});
        let spec = |t: &String| SubSpec { pid: pid.into(), parent: parent.into(), role: own.clone(), task: t.clone(), files: vec![], kind: NAME.into(), call: str_of(p, "call").to_string(), via: Some(sub.into()), step: None,
            board: None, done: String::new(), contract: None, sess_dir: None, base: None, from: None, folder: Some(cwd.to_path_buf()), fresh: true, stops, passed: vec![], cloud: None, ..Default::default() };
        let outs = self.side_by_side(tasks.iter().map(spec).collect());
        // (what a model wrote whose work the owner always looks at is in the worker's work now)
        if outs.iter().any(|o| o["verify"] == json!(true) && o["changed"].as_array().is_some_and(|c| !c.is_empty())) {
            self.sub_update(pid, sub, |s| s["verify"] = json!(true));
        }
        told(short(str_of(&card, "label")), &outs)
    }
    /// all of them at the same time, each when it gets a place; their records when the last one is through
    fn side_by_side(self: &Arc<Self>, l: Vec<SubSpec>) -> Vec<Value> {
        let work: Vec<_> = l.into_iter().map(|spec| {
            let me = self.clone();
            std::thread::spawn(move || me.run_sub(spec))
        }).collect();
        work.into_iter().map(|h| h.join().unwrap_or(json!({"status": "failed", "error": "it ended by itself"}))).collect()
    }
    /// a task that a model declined is tried with another one only by the owner's own list (the same rule as for a team's roles: passon.rs)
    fn declined(&self, pid: &str, dir: &Path, refused: &Value, same: &dyn Fn(&Value) -> bool) -> Option<Value> {
        let x = refused.as_array().into_iter().flatten().find(|x| same(x) && !x["passed"].is_object()).filter(|_| !self.pass_open(pid, dir, refused, same))?;
        Some(json!({"text": format!("STOP. This task was declined by {}. Vabrik does not hand a declined task to another model. Tell the owner, who has seen the refusal, and stop.", str_of(x, "modelLabel")), "isError": true, "stop": true, "taskIds": [x["taskId"]]}))
    }
    /// the owner's choice for a chat; None: no subagents
    pub fn subagents_set(self: &Arc<Self>, id: &str, model: Option<&Value>, thinking: Option<&str>) -> Result<Value, String> {
        let row = self.chat_row(id).filter(|r| r["research"] != json!(true)).ok_or("That chat is not there any more.")?;
        let put = match model.filter(|m| m.is_object()) {
            None => Value::Null,
            Some(m) => {
                let card = self.subagent_card(id, &row, m)?;
                let level = thinking.map(|t| crate::cards::fit_level(Some(&card), t)).unwrap_or_else(|| crate::cards::default_level(Some(&card)));
                json!({"model": crate::projects::mref_for(&card), "thinking": level})
            }
        };
        self.chat_put(id, |r| r["subs"] = put);
        self.push_sessions();
        self.chat_view(id)
    }
    /// may this model work for this chat? Asked when it is chosen and at every call
    pub(crate) fn subagent_card(&self, id: &str, row: &Value, m: &Value) -> Result<Value, String> {
        let pid = self.chat_pick(id).pid;
        let card = self.may_answer(pid.as_deref(), Path::new(str_of(row, "cwd")), m)?;
        if crate::pictures::draws(&card) {
            return Err(format!("{} It cannot be a subagent.", crate::pictures::makes(&card)));
        }
        self.may_hear(Path::new(str_of(row, "file")), str_of(&card, "provider"))?;
        Ok(card)
    }
    /// what the menu and the phone show: { provider, id, label, thinking }, or null
    pub(crate) fn subagents_view(&self, chat: &Value) -> Value {
        let Some(s) = chosen(chat) else { return Value::Null };
        let (p, id) = mref_of(&s["model"]);
        json!({"provider": p, "id": id, "label": self.chat_label(&p, &id), "thinking": s["thinking"]})
    }

    /// one call of the tool, on a thread of its own: core.rs has taken the chat's own model off the card meanwhile
    pub(crate) fn subagents_run(self: &Arc<Self>, sid: &str, p: &Value) -> Value {
        let err = |t: String| json!({"text": t, "isError": true, "taskIds": []});
        let tasks = match briefs(p) { Ok(t) => t, Err(e) => return err(e) };
        let stops = self.stops_of(sid);
        let chat = self.lock().index["chats"][sid].clone();
        let Some(set) = chosen(&chat).cloned() else { return err("The owner has switched subagents off for this chat. Do it yourself.".into()) };
        let Some(row) = self.chat_row(sid) else { return err("The chat is gone.".into()) };
        let card = match self.subagent_card(sid, &row, &set["model"]) { Ok(c) => c, Err(e) => return err(format!("The subagents cannot work here: {}", e)) };
        let pid = match self.chat_pick(sid).pid {
            Some(p) => p,
            None => {
                self.plain_record();
                PLAIN.to_string()
            }
        };
        let refused = self.lock().projects.recs.get(&pid).map(|r| r["refused"].clone()).unwrap_or_default();
        // (in a chat without a project: what this chat asked; the others that share the record are not its business)
        let mine = |x: &Value| pid != PLAIN || str_of(x, "parent") == sid;
        if let Some(x) = tasks.iter().find_map(|t| self.declined(&pid, Path::new(str_of(&row, "cwd")), &refused, &|x: &Value| same_task(str_of(x, "task"), t) && mine(x))) {
            return x;
        }
        let away = is_cloud_provider(str_of(&card, "provider"));
        let change = p["may_change"] == json!(true);
        let role = json!({"name": ROLE, "model": set["model"], "thinking": set["thinking"], "permission": if change { "run" } else { "read" }, "maxCopies": if away { AT_ONCE.0 } else { AT_ONCE.1 },
            "job": "one piece of what the chat works on"});
        // (in a project it works like a role: with a copy of its own, and the owner applies what it changed)
        let folder = (pid == PLAIN).then(|| PathBuf::from(str_of(&row, "cwd")));
        let spec = |t: &String| SubSpec { pid: pid.clone(), parent: sid.into(), role: role.clone(), task: t.clone(), files: vec![], kind: NAME.into(), call: str_of(p, "call").to_string(), via: None, step: None,
            board: None, done: String::new(), contract: None, sess_dir: None, base: None, from: None, folder: folder.clone(), fresh: true, stops, passed: vec![], cloud: None, ..Default::default() };
        let outs = self.side_by_side(tasks.iter().map(spec).collect());
        told(short(str_of(&card, "label")), &outs)
    }
}

/// what the chat's model hears of its subagents' work
fn told(name: &str, outs: &[Value]) -> Value {
    let (mut text, mut stop, mut bad) = (String::new(), false, 0);
    for (i, o) in outs.iter().enumerate() {
        let head = if outs.len() > 1 { format!("[subagent {} of {}, {}] ", i + 1, outs.len(), name) } else { format!("[subagent, {}] ", name) };
        // (another model did it: its own name)
        let from: Vec<&str> = o["passedFrom"].as_array().into_iter().flatten().map(|x| str_of(x, "modelLabel")).collect();
        if !from.is_empty() {
            text.push_str(&format!("({} declined this one; the owner's own list passed it on to {}.)\n", from.join(" and "), str_of(o, "modelLabel")));
        }
        match str_of(o, "status") {
            "done" => {
                let r = str_of(o, "report").trim();
                let cut: String = r.chars().take(REPORT).collect();
                text.push_str(&format!("{}report:\n{}\n", head, if cut.is_empty() { "(it wrote nothing)" } else { &cut }));
                if cut.len() < r.len() {
                    text.push_str(&format!("(cut here: the whole report has {} characters)\n", r.chars().count()));
                }
                let l: Vec<String> = o["changed"].as_array().into_iter().flatten().map(|c| format!("{} ({})", str_of(c, "path"), str_of(c, "change"))).collect();
                if !l.is_empty() {
                    let own = if o["worktree"].is_object() { ". They are in a copy of the project: the owner looks at them and applies them" } else { "" };
                    text.push_str(&format!("(files it changed: {}{}{})\n", l.iter().take(40).cloned().collect::<Vec<_>>().join(", "), if l.len() > 40 { format!(" and {} more", l.len() - 40) } else { String::new() }, own));
                }
            }
            "refused" => {
                (stop, bad) = (true, bad + 1);
                text.push_str(&format!("{}DECLINED the task: {}\nSTOP. The owner has seen this. Do not give the task to another model or try it another way; tell the owner and stop.\n", head, one_line(str_of(o, "report"), 400)));
            }
            "stopped" => {
                bad += 1;
                text.push_str(&format!("{}was stopped by the owner.\n", head));
            }
            _ => {
                bad += 1;
                text.push_str(&format!("{}did not finish: {}\n", head, one_line(o["error"].as_str().unwrap_or("no reason given"), 400)));
            }
        }
        text.push('\n');
    }
    let ids: Vec<Value> = outs.iter().map(|o| o["taskId"].clone()).collect();
    json!({"text": text.trim_end(), "isError": bad == outs.len(), "stop": stop, "taskIds": ids})
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn briefs_are_taken_as_models_write_them() {
        assert_eq!(briefs(&json!({"tasks": [" a ", {"task": "b"}, ""]})).unwrap(), ["a", "b"]);
        assert_eq!(briefs(&json!({"tasks": "only one"})).unwrap(), ["only one"]);
        assert!(briefs(&json!({})).is_err() && briefs(&json!({"tasks": []})).is_err() && briefs(&json!({"tasks": vec!["x"; MOST + 1]})).is_err());
    }
    #[test]
    fn a_report_comes_back_whole_or_says_so_and_a_refusal_ends_it() {
        let one = |s: &str, r: &str| json!({"status": s, "report": r, "taskId": "x", "error": "no way", "changed": [{"path": "a.txt", "change": "created"}]});
        let v = told("DeepSeek", &[one("done", "all fine"), one("failed", "")]);
        assert!(str_of(&v, "text").contains("[subagent 1 of 2, DeepSeek] report:\nall fine\n(files it changed: a.txt (created))") && str_of(&v, "text").contains("did not finish: no way") && v["isError"] == json!(false) && v["stop"] == json!(false));
        let v = told("DeepSeek", &[one("done", &"ä".repeat(REPORT + 5))]);
        assert!(str_of(&v, "text").contains(&format!("the whole report has {} characters", REPORT + 5)));
        let v = told("DeepSeek", &[one("refused", "I will not")]);
        assert!(v["stop"] == json!(true) && v["isError"] == json!(true) && str_of(&v, "text").contains("STOP."));
    }
}
