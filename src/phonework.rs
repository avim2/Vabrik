// The rest of what the owner does from another device (phone.rs, which checks who asks and what the device may see): a
// project's team, the finished work that waits to be applied, its repository, a task for the board, a question for the
// Research page, a plan (chain mode), a search through the chats, their names, and a new project. The rules here:
//   - each of them goes through the function that the window's button calls, with its checks: the project's boundary, what
//     keeps work from being applied, the look for secrets before a push or a pull request. A device can never do
//     more than the window;
//   - names of files and what changed in them never leave for a project whose folder must stay on this PC (phone_open), also
//     when the owner shows that project there: its work, repository and plans are seen on the PC only;
//   - no place on this PC goes to a device, and a device names none: a new project gets a new folder in the workspace.
use crate::chain::git;
use crate::core::Shared;
use crate::phonechats::cap;
use crate::phonefiles::{Who, ids_of, names_of};
use crate::projects::{one_line, provider_name};
use crate::util::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// the newest pieces of work that are listed
const WORK: usize = 30;
/// letters of one file's changes, and of all of them together
const FILE_CAP: usize = 20_000;
const DIFF_CAP: usize = 200_000;
const NOT_THERE: &str = "That work is not there any more.";

/// one file of a diff, for a small screen
#[derive(Debug, PartialEq)]
pub struct FileDiff {
    pub path: String,
    pub plus: usize,
    pub minus: usize,
    /// its hunks, without git's head lines
    pub text: String,
}
/// git's diff, file by file
pub fn by_file(diff: &str) -> Vec<FileDiff> {
    let name = |l: &str| {
        let l = l.trim_end().trim_matches('"');
        l.strip_prefix("a/").or_else(|| l.strip_prefix("b/")).unwrap_or(l).to_string()
    };
    let mut out: Vec<FileDiff> = vec![];
    let mut body = false;
    for l in diff.split_inclusive('\n') {
        // (inside a file every line begins with a space, +, - or \, so this cannot be a line of the file)
        if let Some(h) = l.strip_prefix("diff --git ") {
            let p = h.trim_end().trim_end_matches('"').rfind(" b/").or_else(|| h.rfind(" \"b/")).map(|i| name(h[i + 1..].trim_start_matches('"'))).unwrap_or_default();
            out.push(FileDiff { path: p, plus: 0, minus: 0, text: String::new() });
            body = false;
            continue;
        }
        let Some(f) = out.last_mut() else { continue };
        if l.starts_with("@@") {
            body = true;
        }
        if body {
            match l.as_bytes()[0] {
                b'+' => f.plus += 1,
                b'-' => f.minus += 1,
                _ => {}
            }
            f.text.push_str(l);
        } else if let Some(p) = l.strip_prefix("+++ ").or_else(|| l.strip_prefix("--- ")).filter(|p| p.trim_end() != "/dev/null") {
            f.path = name(p);
        } else if l.starts_with("Binary files") {
            f.text = "Not a text file.\n".into();
        }
    }
    out
}
/// a text of at most `n` letters that ends with a whole line
fn whole_lines(t: &str, n: usize) -> (&str, bool) {
    if t.len() <= n {
        return (t, false);
    }
    let mut to = n;
    while !t.is_char_boundary(to) {
        to -= 1;
    }
    (&t[..t[..to].rfind('\n').map(|i| i + 1).unwrap_or(to)], true)
}

/// the finished pieces of work of a project, newest first: (the sub-agent, its place in the merge queue)
fn pieces(rec: &Value) -> Vec<(&Value, Option<&Value>)> {
    let items = rec["queue"]["items"].as_array();
    rec["subs"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        // (of two makers only the one whose work was taken: twomakers.rs)
        .filter(|s| s["worktree"].is_object() && s["worktree"]["discarded"] != json!(true) && s["status"] == json!("done") && !s["lost"].is_object())
        .map(|s| (s, items.and_then(|a| a.iter().rev().find(|i| i["sub"] == s["id"] && i["state"] != json!("discarded")))))
        .collect()
}
/// where a piece of work stands: testing | ready | applied | failed
fn stands(s: &Value, it: Option<&Value>) -> &'static str {
    match it.map(|i| str_of(i, "state")) {
        _ if s["applied"].is_object() => "applied",
        Some("applied" | "pushed") => "applied",
        Some("bounced") => "failed",
        Some("queued" | "merging" | "testing") => "testing",
        _ => "ready",
    }
}
/// how many wait for the owner
pub fn waiting_work(rec: &Value) -> usize {
    pieces(rec).into_iter().filter(|(s, i)| stands(s, *i) == "ready" && i.is_none_or(|i| crate::pulls::waits_here(rec, i))).count()
}

/// a plan's steps with how far each is, from what the chain program told so far
fn plan_steps(r: &Value) -> Vec<Value> {
    let evs = r["events"].as_array().cloned().unwrap_or_default();
    let from = evs.iter().rposition(|e| matches!(str_of(e, "ev"), "run_start" | "plan_start")).unwrap_or(0);
    let steps = r["plan"]["steps"].as_array().cloned().unwrap_or_default();
    let run: Vec<&Value> = evs[from..].iter().filter(|e| e["ph"] == json!("run") && e["i"].is_u64()).collect();
    let last = run.iter().filter_map(|e| e["i"].as_u64()).max().unwrap_or(0);
    let live = r["state"] == json!("running");
    steps
        .iter()
        .enumerate()
        .map(|(k, s)| {
            let i = k as u64 + 1;
            let mine = || run.iter().filter(|e| e["i"] == json!(i));
            let passed = mine().any(|e| e["ev"] == json!("step_try") && str_of(e, "result").starts_with("PASS"));
            let state = match mine().next() {
                _ if passed => "passed",
                None => "pending",
                Some(_) if live && i == last => "running",
                Some(_) if matches!(str_of(r, "state"), "stopped" | "interrupted") => "stopped",
                Some(_) => "failed",
            };
            let files: Vec<String> = s["files"].as_array().into_iter().flatten().map(js_string).collect();
            json!({"name": format!("Step {}", i), "about": one_line(str_of(s, "goal"), 400), "files": files, "state": state})
        })
        .collect()
}
/// how a plan ended, in a sentence
fn plan_result(r: &Value) -> String {
    let d = &r["result"];
    if let Some(e) = r["error"].as_str().filter(|e| !e.is_empty()) {
        return one_line(e, 600);
    }
    if r["applied"].is_object() {
        let n = r["applied"]["files"].as_array().map(|a| a.len()).unwrap_or(0);
        return format!("Applied: {} file{} changed in the project's folder.", n, if n == 1 { "" } else { "s" });
    }
    if !d.is_object() {
        return String::new();
    }
    let test = |k: &str, name: &str| match d[k].as_bool() {
        Some(true) => format!(", {} passed", name),
        Some(false) => format!(", {} FAILED", name),
        None => String::new(),
    };
    format!("{}{}{}{}.", if d["ok"] == json!(true) { "Done" } else { "Not done" }, if d["of"].is_u64() { format!(": {} of {} steps", d["steps_passed"], d["of"]) } else { String::new() }, test("acceptance", "the check of the whole"), test("suite", "the project's tests"))
}

impl Shared {
    // ---------------------------------------------------------------- team
    pub(crate) fn phone_team(&self, pid: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("That project is not there any more.")?;
        let cat = self.chat_catalogue()["list"].as_array().cloned().unwrap_or_default();
        let model = |m: &Value| {
            let r = cat.iter().find(|r| r["provider"] == m["provider"] && r["id"] == m["id"]);
            json!({"provider": m["provider"], "id": m["id"], "label": r.map(|r| r["label"].clone()).unwrap_or(m["id"].clone()), "levels": r.map(|r| r["levels"].clone()).unwrap_or(json!([])),
                "note": r.map(|r| r["note"].clone()).filter(|n| n != "team roles only").unwrap_or(json!(""))})
        };
        // what stands on its card: the level it works at. Nothing for a model without levels
        let effort = |levels: &Value, t: &Value, m: &Value| {
            let has = |l: &Value| levels.as_array().is_some_and(|a| a.contains(l));
            let own = cat.iter().find(|r| r["provider"] == m["provider"] && r["id"] == m["id"]).map(|r| r["def"].clone()).unwrap_or_default();
            if has(t) { t.clone() } else if has(&own) { own } else { json!("") }
        };
        let head = |m: &Value, t: &Value| {
            let mut v = model(m);
            v["thinking"] = t.clone();
            v["effort"] = effort(&v["levels"], t, m);
            v
        };
        let busy = |role: &str| rec["subs"].as_array().is_some_and(|a| a.iter().any(|s| str_of(s, "role").eq_ignore_ascii_case(role) && matches!(str_of(s, "status"), "working" | "queued" | "waiting")));
        let roles: Vec<Value> = rec["roster"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                let m = model(&r["model"]);
                let state = if busy(str_of(r, "name")) { json!("working") } else { m["note"].clone() };
                let may = match str_of(r, "permission") {
                    "run" => "test",
                    "write" => "write",
                    _ => "read",
                };
                json!({"role": r["name"], "about": r["job"], "effort": effort(&m["levels"], &r["thinking"], &r["model"]), "levels": m["levels"], "model": m, "thinking": r["thinking"], "may": may, "state": state})
            })
            .collect();
        let mut auto: Vec<Value> = self.policies_view(Some(pid))["list"].as_array().into_iter().flatten().map(|p| json!({"title": p["title"], "say": p["effect"]})).collect();
        let way = crate::mqueue::way(&rec);
        let by_itself = way == crate::mqueue::Way::Itself;
        auto.insert(0, json!({"title": "Finished work", "say": if crate::mqueue::commits(&rec) { crate::mqueue::COMMITS } else if by_itself { if crate::judged::on(&rec) && crate::judged::judge_of(&rec, &Value::Null).is_some() { "Is put into the folder by itself when the judge approves it and its tests pass." } else { "Is put into the folder by itself when its tests pass." } } else if way == crate::mqueue::Way::AsChat { crate::mqueue::AS_CHAT } else { "Waits for you to apply it." }}));
        auto.insert(1, json!({"title": "Pull requests", "say": if rec["pullConf"]["auto"] == json!(true) { "Tested and signed-off work goes out as a pull request by itself." } else { "Only when you press the button." }}));
        let arch = crate::notes::arch_of(&rec);
        Ok(json!({"architect": head(arch, &rec["thinking"]), "dispatcher": if rec["dispatcher"].is_object() { head(&rec["dispatcher"], &rec["dispatcher"]["thinking"]) } else { Value::Null }, "roles": roles, "auto": auto}))
    }
    /// a model was chosen whose maker is not in the project yet: the question for the device, or its owner's yes to it (byword.rs).
    /// `keep`: what of the request comes again with the yes
    pub(crate) fn phone_let_in(self: &Arc<Self>, who: &Who, pid: &str, m: &Value, req: &Value, op: &str, keep: &[&str]) -> Result<Option<Value>, String> {
        let Some(q) = self.byword_ask(pid, m) else { return Ok(None) };
        if req["yes"] == json!(true) {
            self.byword_yes(pid, m, str_of(req, "seen"))?;
            self.phone_log(who.fp, op, true, format!("let {} into project {}", str_of(&q, "maker"), pid));
            return Ok(None);
        }
        let mut again = json!({"seen": q["mark"]});
        for k in keep.iter().filter(|k| !req[**k].is_null()) {
            again[*k] = req[*k].clone();
        }
        Ok(Some(json!({"ask": q["ask"], "button": q["button"], "op": op, "again": again})))
    }
    /// another model or effort for the architect or a role. The boundary decides, as in the window
    pub(crate) fn phone_team_set(self: &Arc<Self>, who: &Who, pid: &str, req: &Value) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("That project is not there any more.")?;
        let (m, t) = (&req["model"], req["thinking"].as_str());
        let role = str_of(req, "role").trim();
        let what = if req["architect"] == json!(true) { "the architect".to_string() } else { format!("the role \"{}\"", one_line(role, 40)) };
        if let Some(q) = self.phone_let_in(who, pid, m, req, "team_set", &["pid", "model", "thinking", "role", "architect"])? {
            return Ok(q);
        }
        let r = (|| {
            if !m.is_object() && t.is_none() {
                return Err("Choose a model or an effort.".to_string());
            }
            if crate::projects::is_cloud_provider(str_of(m, "provider")) {
                self.may_answer(Some(pid), Path::new(str_of(&rec, "folder")), m)?;
            }
            if req["architect"] == json!(true) {
                let mut patch = json!({});
                if m.is_object() {
                    patch["architect"] = m.clone();
                }
                if let Some(t) = t {
                    patch["thinking"] = json!(t);
                }
                return self.project_update(pid, &patch);
            }
            let mut l = rec["roster"].as_array().cloned().unwrap_or_default();
            // (it is no role of the roster: it has a place of its own beside the architect)
            if role.eq_ignore_ascii_case("dispatcher") && rec["dispatcher"].is_object() && !l.iter().any(|x| str_of(x, "name").eq_ignore_ascii_case(role)) {
                let mut d = if m.is_object() { m.clone() } else { rec["dispatcher"].clone() };
                d["thinking"] = t.map(|t| json!(t)).unwrap_or(rec["dispatcher"]["thinking"].clone());
                return self.project_update(pid, &json!({"dispatcher": d}));
            }
            let x = l.iter_mut().find(|x| str_of(x, "name").eq_ignore_ascii_case(role)).ok_or_else(|| format!("There is no role \"{}\" in this team.", one_line(role, 40)))?;
            if m.is_object() {
                x["model"] = m.clone();
            }
            if let Some(t) = t {
                x["thinking"] = json!(t);
            }
            self.project_set_roster(pid, &l)
        })();
        match &r {
            Ok(_) => self.phone_log(who.fp, "team_set", true, format!("changed {} of project {}{}{}", what, pid, m["id"].as_str().map(|i| format!(" to {}", one_line(i, 60))).unwrap_or_default(), t.map(|t| format!(", effort {}", one_line(t, 20))).unwrap_or_default())),
            Err(e) => self.phone_log(who.fp, "team_set", false, format!("could not change {} of project {}: {}", what, pid, e)),
        }
        r?;
        self.phone_team(pid)
    }

    // ---------------------------------------------------------------- work
    /// what keeps a piece of work from being applied, for a device (the override is a button on the PC)
    fn phone_why(&self, pid: &str, s: &Value, it: Option<&Value>) -> String {
        match stands(s, it) {
            "applied" => String::new(),
            "testing" => "Its tests are still running.".into(),
            "failed" => format!("It did not fit or its tests failed: {}", one_line(it.map(|i| str_of(i, "reason")).unwrap_or(""), 400)),
            _ => self.apply_lock(pid, s).map(|t| t.replace("Use Override:", "On the PC you can use Override:").replace("or use Override:", "or, on the PC, use Override:")).unwrap_or_default(),
        }
    }
    fn phone_piece(&self, rec: &Value, id: &str) -> Result<(Value, Option<Value>), String> {
        pieces(rec).into_iter().find(|(s, _)| s["id"] == json!(id)).map(|(s, i)| (s.clone(), i.cloned())).ok_or(NOT_THERE.into())
    }
    pub(crate) fn phone_work(&self, pid: &str) -> Result<Value, String> {
        let rec = self.phone_open(pid)?;
        let folder = PathBuf::from(str_of(&rec, "folder"));
        // as the window's "Open a pull request" (pullsui.rs, pull_line), and not where pull_open would refuse
        let host = !self.forced_local(&folder) && self.pull_remote(&folder).is_some();
        let in_pull = |q: &str| rec["pulls"].as_array().into_iter().flatten().any(|p| p["items"].as_array().is_some_and(|a| a.contains(&json!(q))));
        let list: Vec<Value> = pieces(&rec)
            .into_iter()
            .take(WORK)
            .map(|(s, it)| {
                let w = &s["worktree"];
                let stat = git(&self.cfg, &["diff", "--numstat", str_of(w, "base"), str_of(w, "branch"), "--"], &folder).map(|o| String::from_utf8_lossy(&o).into_owned()).unwrap_or_default();
                let sum = |k: usize| stat.lines().filter_map(|l| l.split('\t').nth(k)?.parse::<u64>().ok()).sum::<u64>();
                let state = stands(s, it);
                let why = self.phone_why(pid, s, it);
                let test = match it.and_then(|i| i["tests"]["pass"].as_bool()) {
                    Some(true) => "passed",
                    Some(false) => "failed",
                    None => "not run",
                };
                // (a repair goes onto its own pull request by itself, and nowhere else)
                let mends = it.is_some_and(|i| i["pull"].is_string());
                let pull = host && !mends && it.is_some_and(|i| matches!(str_of(i, "state"), "ready" | "applied") && !in_pull(str_of(i, "id"))) && self.apply_lock(pid, s).is_none();
                json!({"id": s["id"], "title": self.phone_piece_name(&rec, s, it), "role": s["role"], "model": s["modelLabel"], "state": state, "files": stat.lines().count(), "plus": sum(0), "minus": sum(1),
                    "test": test, "canApply": state == "ready" && why.is_empty() && !mends, "canPull": pull, "why": why, "at": s["ended"]})
            })
            .collect();
        let pulls: Vec<Value> = rec["pulls"].as_array().into_iter().flatten().rev().take(20).map(|p| json!({"id": p["id"], "title": p["title"], "state": p["state"], "number": p["number"], "url": p["url"].as_str().or(p["page"].as_str()), "checks": p["checks"], "at": p["at"]})).collect();
        let g = self.project_git(pid)?;
        let ahead = git(&self.cfg, &["rev-list", "--count", "@{u}..HEAD"], &folder).ok().and_then(|o| String::from_utf8_lossy(&o).trim().parse::<u64>().ok());
        let repo = if g["isRepo"] == json!(true) { json!({"branch": g["branch"], "changed": g["changed"], "ahead": ahead, "host": g["place"]["name"]}) } else { Value::Null };
        Ok(json!({"list": list, "pulls": pulls, "git": repo}))
    }
    fn phone_piece_name(&self, rec: &Value, s: &Value, it: Option<&Value>) -> String {
        let t = it.map(|i| &i["task"]).filter(|t| t.is_string()).unwrap_or(&s["board"]);
        let on_board = rec["board"].as_array().into_iter().flatten().find(|x| x["id"] == *t && t.is_string()).map(|x| str_of(x, "title"));
        one_line(on_board.filter(|x| !x.is_empty()).unwrap_or(str_of(s, "task")), 120)
    }
    pub(crate) fn phone_work_diff(&self, pid: &str, id: &str) -> Result<Value, String> {
        let rec = self.phone_open(pid)?;
        self.phone_piece(&rec, id)?;
        let d = self.sub_diff(id)?;
        let mut room = DIFF_CAP;
        let files: Vec<Value> = by_file(str_of(&d, "diff"))
            .iter()
            .take(300)
            .map(|f| {
                let (t, cut) = whole_lines(&f.text, FILE_CAP.min(room));
                room -= t.len();
                json!({"path": f.path, "plus": f.plus, "minus": f.minus, "text": t, "more": cut})
            })
            .collect();
        Ok(json!({"files": files}))
    }
    /// Apply, throw away, commit, push, pull request: the window's buttons
    pub(crate) fn phone_work_do(self: &Arc<Self>, who: &Who, pid: &str, req: &Value) -> Result<Value, String> {
        let (id, what) = (str_of(req, "id"), str_of(req, "do"));
        let mut r = self.phone_work_step(pid, id, what, req);
        // (the app shows a question only together with what a yes asks for: this very request once more)
        if let Some(v) = r.as_mut().ok().filter(|v| v["ask"].is_string()) {
            v["again"] = json!({"pid": pid, "id": id, "do": what, "text": str_of(req, "text")});
        }
        let on = if id.is_empty() { format!("project {}", pid) } else { format!("{} of project {}", one_line(id, 40), pid) };
        match &r {
            Ok(v) if v["ask"].is_string() => self.phone_log(who.fp, "work_do", true, format!("was asked before \"{}\" on {}", one_line(what, 20), on)),
            Ok(v) => self.phone_log(who.fp, "work_do", true, format!("{} on {}: {}", one_line(what, 20), on, str_of(v, "toast"))),
            Err(e) => self.phone_log(who.fp, "work_do", false, format!("could not {} on {}: {}", one_line(what, 20), on, one_line(e, 300))),
        }
        r
    }
    fn phone_work_step(self: &Arc<Self>, pid: &str, id: &str, what: &str, req: &Value) -> Result<Value, String> {
        let rec = self.phone_open(pid)?;
        let yes = req["yes"] == json!(true);
        let piece = || -> Result<(String, String, Option<String>), String> {
            let (s, it) = self.phone_piece(&rec, id)?;
            Ok((stands(&s, it.as_ref()).to_string(), self.phone_piece_name(&rec, &s, it.as_ref()), it.map(|i| str_of(&i, "id").to_string())))
        };
        match what {
            "apply" => {
                let (state, name, _) = piece()?;
                let (s, it) = self.phone_piece(&rec, id)?;
                match state.as_str() {
                    "applied" => return Err("This work is in the project's folder already.".into()),
                    // (the window waits for the tests; a device is not kept waiting)
                    "testing" | "failed" => return Err(self.phone_why(pid, &s, it.as_ref())),
                    _ => {}
                }
                // (a folder that changed since makes one more test: the device does not wait for that)
                let (me, sub, (tx, rx)) = (self.clone(), id.to_string(), std::sync::mpsc::channel());
                std::thread::spawn(move || tx.send(me.sub_apply(&sub)));
                match rx.recv_timeout(std::time::Duration::from_secs(20)) {
                    Ok(r) => r.map(|_| json!({"toast": format!("Applied: {}", name)})),
                    Err(_) => Ok(json!({"toast": "Your folder has changed since, so this is tested once more. It goes in by itself when that passes."})),
                }
            }
            "reject" => {
                let (state, name, _) = piece()?;
                if state == "applied" {
                    return Err("This work is in the project's folder already.".into());
                }
                // gone for good, and a finger slips easily
                if !yes {
                    return Ok(json!({"ask": format!("Throw away \"{}\"? It cannot be brought back.", name)}));
                }
                self.sub_discard(id)?;
                Ok(json!({"toast": format!("Thrown away: {}", name)}))
            }
            "commit" => {
                let t = one_line(str_of(req, "text"), 200);
                let r = self.project_commit(pid, if t.is_empty() { "Changes from Vabrik" } else { &t })?;
                Ok(json!({"toast": format!("Committed: {}", str_of(&r, "head"))}))
            }
            "push" => {
                let r = self.project_push(pid, yes)?;
                if r["ask"].is_string() {
                    return Ok(json!({"ask": r["ask"], "button": "Push anyway"}));
                }
                Ok(json!({"toast": format!("Pushed{}{}", if r["anyway"] == json!(true) { " anyway" } else { "" }, self.pull_place(pid)["name"].as_str().map(|n| format!(" to {}", n)).unwrap_or_default())}))
            }
            "pull_request" => {
                let (_, _, q) = piece()?;
                let q = q.ok_or("This work was not tested under Changes, so it cannot become a pull request.")?;
                let r = self.pull_open(pid, &q, None, yes, false)?;
                if r["ask"].is_string() {
                    return Ok(json!({"ask": r["ask"], "button": "Push anyway"}));
                }
                let p = &r["pull"];
                let open = p["url"].is_string();
                Ok(json!({"toast": if open { "The pull request is open." } else { "The branch is pushed. Open the page to make the pull request." }, "url": p["url"].as_str().or(p["page"].as_str())}))
            }
            _ => Err("What can be done here: apply, reject, commit, push or pull_request.".into()),
        }
    }

    pub(crate) fn phone_board_change(self: &Arc<Self>, who: &Who, pid: &str, op: &str, req: &Value) -> Result<Value, String> {
        let r = if op == "board_add" { self.board_owner_add(pid, str_of(req, "title"), str_of(req, "about")) } else { self.board_owner_note(pid, str_of(req, "id"), str_of(req, "text")).map(|_| str_of(req, "id").to_string()) };
        match &r {
            Ok(id) => self.phone_log(who.fp, op, true, format!("{} {} on the board of project {}: {}", if op == "board_add" { "put" } else { "wrote a note on" }, id, pid, one_line(if op == "board_add" { str_of(req, "title") } else { str_of(req, "text") }, 200))),
            Err(e) => self.phone_log(who.fp, op, false, format!("could not change the board of project {}: {}", pid, e)),
        }
        Ok(json!({"id": r?}))
    }

    // ---------------------------------------------------------------- research
    pub(crate) fn phone_research(self: &Arc<Self>, who: &Who, q: &str) -> Result<Value, String> {
        let q = q.trim();
        let r = if q.is_empty() {
            Err("Write your question first.".to_string())
        } else {
            self.research_new().and_then(|s| {
                let sid = str_of(&s, "id").to_string();
                match self.chat_send(&sid, q, &[]) {
                    Ok(_) => Ok(sid),
                    Err(e) => {
                        let _ = self.session_delete(&sid, true);
                        Err(e)
                    }
                }
            })
        };
        match &r {
            Ok(sid) => self.phone_log(who.fp, "research_ask", true, format!("asked the Research page (session {}): {}", sid, one_line(q, 200))),
            Err(e) => self.phone_log(who.fp, "research_ask", false, format!("could not ask the Research page: {}", e)),
        }
        Ok(json!({"sid": r?}))
    }

    // ---------------------------------------------------------------- plan (chain mode)
    /// a plan, if it belongs to a project this device may see and whose folder may be seen elsewhere
    fn phone_plan_rec(&self, id: &str, visible: &dyn Fn(&str) -> bool) -> Result<Value, String> {
        let gone = "That plan is not there any more.";
        let r = self.chain_full(id).map_err(|_| gone)?;
        let at = str_of(&r, "cwd");
        let same = |a: &str, b: &str| a.trim_end_matches(['\\', '/']).eq_ignore_ascii_case(b.trim_end_matches(['\\', '/']));
        let mine: Vec<String> = self.lock().projects.recs.values().filter(|p| same(str_of(p, "folder"), at) && str_of(p, "id") != crate::chats::PLAIN).map(|p| str_of(p, "id").to_string()).collect();
        if mine.is_empty() || !mine.iter().all(|p| visible(p)) {
            return Err(gone.into());
        }
        self.phone_open(&mine[0])?;
        Ok(r)
    }
    fn plan_view(&self, r: &Value) -> Value {
        let state = str_of(r, "state");
        let steps = plan_steps(r);
        let can: Vec<&str> = match state {
            "planning" | "running" => vec!["stop"],
            "plan_ready" => vec!["run", "again"],
            "done" if r["applied"].is_null() => vec!["apply", "again"],
            "failed" | "stopped" | "interrupted" if r["plan"]["clean"] == json!(true) => vec!["run", "again"],
            _ => vec!["again"],
        };
        json!({"id": r["id"], "title": crate::chain::chain_title(r), "state": state, "say": crate::chain::state_name(state), "steps": steps, "text": cap(str_of(r, "request"), 8000), "result": plan_result(r), "can": can, "updated": r["updated"]})
    }
    pub(crate) fn phone_plan(&self, pid: &str, id: &str, visible: &dyn Fn(&str) -> bool) -> Result<Value, String> {
        if !id.is_empty() {
            return Ok(self.plan_view(&self.phone_plan_rec(id, visible)?));
        }
        self.phone_open(pid)?;
        let ids: Vec<String> = self.lock().chains.recs.keys().cloned().collect();
        let folder = self.lock().projects.recs.get(pid).map(|r| str_of(r, "folder").to_string()).unwrap_or_default();
        let mut l: Vec<Value> = ids.iter().filter_map(|i| self.phone_plan_rec(i, visible).ok()).filter(|r| str_of(r, "cwd").eq_ignore_ascii_case(&folder)).map(|r| self.plan_view(&r)).collect();
        l.iter_mut().for_each(|p| {
            p["steps"] = json!(p["steps"].as_array().map(|a| a.len()));
        });
        l.sort_by_key(|p| std::cmp::Reverse(p["updated"].as_u64().unwrap_or(0)));
        Ok(json!({"list": l}))
    }
    pub(crate) fn phone_plan_new(self: &Arc<Self>, who: &Who, pid: &str, req: &Value) -> Result<Value, String> {
        let text = str_of(req, "text").trim();
        let rec = self.phone_open(pid)?;
        let l = self.up_claim(who, &req["files"])?;
        let names = names_of(&l);
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let r = if !folder.join("qchain.json").is_file() {
            Err(format!("\"{}\" is not set up for plans yet: its folder needs a file qchain.json that says how to test it. Do that on the PC, or ask in a chat of this project.", str_of(&rec, "name")))
        } else {
            self.chain_plan(Some(str_of(&rec, "folder")), text, &ids_of(&l))
        };
        match &r {
            Ok(v) => self.phone_log(who.fp, "plan_new", true, format!("asked for a plan in project {} ({}): {}{}", pid, str_of(v, "id"), one_line(text, 200), names)),
            Err(e) => {
                self.up_back(l);
                self.phone_log(who.fp, "plan_new", false, format!("could not start a plan in project {}: {}", pid, one_line(e, 300)));
            }
        }
        Ok(json!({"id": r?["id"]}))
    }
    pub(crate) fn phone_plan_do(self: &Arc<Self>, who: &Who, req: &Value, visible: &dyn Fn(&str) -> bool) -> Result<Value, String> {
        let (id, what) = (str_of(req, "id"), str_of(req, "do"));
        self.phone_plan_rec(id, visible)?;
        let r = match what {
            "run" => self.chain_run(id, true),
            "stop" => self.chain_stop(id),
            "apply" => self.chain_apply(id),
            "again" => self.chain_replan(id, str_of(req, "text")),
            _ => Err("What can be done with a plan: run, stop, apply or again.".into()),
        };
        self.phone_log(who.fp, "plan_do", r.is_ok(), format!("{} plan {}{}", one_line(what, 20), id, r.as_ref().err().map(|e| format!(": {}", one_line(e, 300))).unwrap_or_default()));
        r?;
        self.phone_plan("", id, visible)
    }

    // ---------------------------------------------------------------- chats: search, names
    /// the newest place in each chat where all the words stand. Only in chats this device may see (`rows`), and never in one
    /// whose folder stays on this PC
    pub(crate) fn phone_search(&self, q: &str, rows: Vec<Value>) -> Result<Value, String> {
        let q = q.trim();
        let n = q.chars().count();
        if !(2..=200).contains(&n) {
            return Err("Write at least two letters.".into());
        }
        let words = crate::search::query_words(q);
        let mut out = vec![];
        // (looked up once: there may be thousands)
        let all: HashMap<String, (String, String)> = self.list_sessions().iter().filter_map(|r| Some((str_of(r, "id").to_string(), (r["file"].as_str()?.to_string(), str_of(r, "cwd").to_string())))).collect();
        for r in rows {
            let sid = str_of(&r, "id");
            let Some((f, cwd)) = all.get(sid) else { continue };
            if !crate::termdesk::here() && (r["project"].as_str().is_some_and(|p| self.phone_open(p).is_err()) || self.forced_local(Path::new(cwd))) {
                continue;
            }
            let hits = crate::search::search_newest(sid, f, &words);
            // what was said counts more than what a tool gave back; a chat's name counts too
            let said = |h: &&Value| matches!(str_of(h, "kind"), "you" | "answer");
            let snippet = match hits.iter().rev().find(said) {
                Some(h) => str_of(h, "snippet").to_string(),
                None if crate::search::match_block(str_of(&r, "title"), &words).is_some() => str_of(&r, "last").to_string(),
                None => continue,
            };
            out.push(json!({"sid": sid, "title": r["title"], "project": r["project"], "projectName": r["projectName"], "snippet": cap(&snippet, 300), "updated": r["updated"]}));
            if out.len() >= 60 {
                break;
            }
        }
        Ok(json!({"list": out}))
    }
    pub(crate) fn phone_chat_keep(self: &Arc<Self>, who: &Who, sid: &str, op: &str, req: &Value) -> Result<Value, String> {
        if self.chat_row(sid).is_none() {
            return Err("That chat is not there any more.".into());
        }
        let text = match op {
            "chat_rename" => {
                let t = one_line(str_of(req, "title"), 120);
                self.session_rename(sid, &t);
                format!("named chat {}: {}", sid, t)
            }
            "chat_archive" => {
                let on = req["on"] != json!(false);
                self.session_flag("archived", sid, on);
                format!("{} chat {}", if on { "archived" } else { "took out of the archive" }, sid)
            }
            "chat_pin" => {
                let on = req["on"] != json!(false);
                self.session_flag("pinned", sid, on);
                format!("{} chat {} at the top", if on { "keeps" } else { "no longer keeps" }, sid)
            }
            _ => {
                self.session_delete(sid, true)?;
                format!("deleted chat {}", sid)
            }
        };
        self.phone_log(who.fp, op, true, text);
        Ok(json!({}))
    }

    // ---------------------------------------------------------------- a new project
    /// a new, empty folder in the workspace with git in it. With a maker's model as its architect the project is open to that
    /// maker, and to no other; with a local one it stays on this PC
    pub(crate) fn phone_project_new(self: &Arc<Self>, who: &Who, req: &Value) -> Result<Value, String> {
        let r = self.phone_project_make(req);
        match &r {
            Ok((id, m)) => self.phone_log(who.fp, "project_new", true, format!("made the project \"{}\" ({}) with {}", one_line(str_of(req, "name"), 80), id, m)),
            Err(e) => self.phone_log(who.fp, "project_new", false, format!("could not make a project: {}", e)),
        }
        Ok(json!({"pid": r?.0}))
    }
    fn phone_project_make(self: &Arc<Self>, req: &Value) -> Result<(String, String), String> {
        let name = one_line(str_of(req, "name"), 80);
        let m = if req["model"].is_object() && !crate::ladder::is(&req["model"]) { req["model"].clone() } else { self.project_first()? };
        let p = str_of(&m, "provider").to_string();
        if p == "node" {
            return Err("A model on another PC can take a role in a project's team, but not lead it.".into());
        }
        let b = if crate::projects::is_cloud_provider(&p) { json!({"mode": "cloud-ok", "providers": [p]}) } else { json!({"mode": "local-only", "providers": []}) };
        let dir = self.fresh_folder(&name)?;
        let made = self.project_create(&name, &dir.to_string_lossy(), &m, Some(&b));
        let made = made.and_then(|v| match req["thinking"].as_str().filter(|l| !l.is_empty()) {
            Some(l) => self.project_update(str_of(&v, "id"), &json!({"thinking": l})),
            None => Ok(v),
        });
        let made = made.and_then(|v| match req["aim"].as_str() {
            Some(a) if p != crate::service::PROVIDER => self.project_auto(str_of(&v, "id"), Some(true), Some(a)),
            _ => Ok(v),
        });
        match made {
            Ok(v) => Ok((str_of(&v, "id").to_string(), if p == "local" { "a model on this PC".into() } else { provider_name(&p).to_string() })),
            Err(e) => {
                // (made a moment ago, by this)
                let _ = std::fs::remove_dir_all(&dir);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_diff_goes_file_by_file() {
        let d = "diff --git a/src/a.rs b/src/a.rs\nindex 1..2 100644\n--- a/src/a.rs\n+++ b/src/a.rs\n@@ -1,3 +1,3 @@\n one\n-two\n+--- not a head line\n+++ nor this\n\\ No newline at end of file\n\
diff --git a/new file.txt b/new file.txt\nnew file mode 100644\n--- /dev/null\n+++ b/new file.txt\n@@ -0,0 +1 @@\n+x\n\
diff --git a/gone.txt b/gone.txt\ndeleted file mode 100644\n--- a/gone.txt\n+++ /dev/null\n@@ -1 +0,0 @@\n-x\n\
diff --git a/p.png b/p.png\nBinary files a/p.png and b/p.png differ\n\
diff --git a/old.md b/better.md\nsimilarity index 100%\nrename from old.md\nrename to better.md\n";
        let f = by_file(d);
        let v: Vec<(&str, usize, usize)> = f.iter().map(|f| (f.path.as_str(), f.plus, f.minus)).collect();
        assert_eq!(v, vec![("src/a.rs", 2, 1), ("new file.txt", 1, 0), ("gone.txt", 0, 1), ("p.png", 0, 0), ("better.md", 0, 0)]);
        assert!(f[0].text.starts_with("@@ -1,3") && !f[0].text.contains("index 1..2") && f[3].text.contains("Not a text file"));
        assert_eq!(whole_lines("ab\ncd\nef", 5), ("ab\n", true));
        assert_eq!(whole_lines("ab\ncd", 5), ("ab\ncd", false));
        assert_eq!(whole_lines("ééé", 3), ("é", true));
    }

    #[test]
    fn what_waits_for_the_owner_is_counted_once() {
        let wt = json!({"path": "x", "branch": "b", "base": "c"});
        let rec = json!({"subs": [
            {"id": "s1", "status": "done", "worktree": wt}, {"id": "s2", "status": "done", "worktree": wt}, {"id": "s3", "status": "done", "worktree": wt},
            {"id": "s4", "status": "done", "worktree": wt}, {"id": "s5", "status": "running", "worktree": wt}, {"id": "s6", "status": "done", "worktree": null},
            {"id": "s7", "status": "done", "worktree": {"discarded": true}}, {"id": "s8", "status": "done", "worktree": wt, "applied": {"at": 1}}],
            "queue": {"items": [{"sub": "s1", "state": "ready"}, {"sub": "s2", "state": "testing"}, {"sub": "s3", "state": "bounced"}]}});
        let v: Vec<(&str, &str)> = pieces(&rec).into_iter().map(|(s, i)| (str_of(s, "id"), stands(s, i))).collect();
        assert_eq!(v, vec![("s8", "applied"), ("s4", "ready"), ("s3", "failed"), ("s2", "testing"), ("s1", "ready")]);
        assert_eq!(waiting_work(&rec), 2);
    }

    #[test]
    fn a_plan_says_how_far_each_step_is() {
        let mut r = json!({"state": "running", "plan": {"steps": [{"goal": "one", "files": ["a"]}, {"goal": "two"}, {"goal": "three"}]}, "events": [
            {"ev": "run_start", "ph": "run"}, {"ev": "step_start", "ph": "run", "i": 1}, {"ev": "step_try", "ph": "run", "i": 1, "result": "FAIL x"}, {"ev": "step_try", "ph": "run", "i": 1, "result": "PASS"}, {"ev": "step_start", "ph": "run", "i": 2}]});
        let s = |r: &Value| plan_steps(r).iter().map(|s| str_of(s, "state").to_string()).collect::<Vec<_>>();
        assert_eq!(s(&r), ["passed", "running", "pending"]);
        r["state"] = json!("stopped");
        assert_eq!(s(&r), ["passed", "stopped", "pending"]);
        r["result"] = json!({"ok": true, "steps_passed": 3, "of": 3, "suite": true});
        assert_eq!(plan_result(&r), "Done: 3 of 3 steps, the project's tests passed.");
        r["applied"] = json!({"files": [1]});
        assert_eq!(plan_result(&r), "Applied: 1 file changed in the project's folder.");
    }
}
