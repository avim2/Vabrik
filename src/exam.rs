// The exam for a model: ten small jobs with made-up files that a program can check by itself (exam\, one folder a job: TASK.md, what the model
// gets; start\, its files; check.mjs, which it never sees). It shows what a model that nobody knows yet is good at, and whether it gets more right
// when it thinks longer.
//
//   - Only by a press at the PC, never by itself: an exam of a company's model takes a part of the person's plan. How much is said with the result.
//   - Every job is first done with little thinking. What was wrong is done once more with much. So both numbers come for the price of a few jobs more.
//   - The jobs run in folders of their own, as a role of a project that is in no list and is gone afterwards. Nobody sits beside it:
//     what would wait for a person is declined. Nothing of the person's goes along.
//   - What came out stands in state\exam.json, on this PC. ladder.rs and autoteam.rs go by it as long as there is too little real work to go by
//     (track.rs). A model that declines a job has not done it, and nobody else is asked.
use crate::core::{LiveKind, Shared};
use crate::notes::mkey;
use crate::projects::SubSpec;
use crate::util::*;
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// another set of jobs, another number: results of different sets are not held against each other
pub const VERSION: u64 = 1;
/// jobs at the same time: a company's model, and one on this PC
const AT_ONCE: (usize, usize) = (4, 1);
/// one job may take this long
const LONGEST: u64 = 20 * 60_000;
/// so many jobs that did not come to an end, and the exam says so instead of a number
const BROKEN: usize = 3;
/// whose models can have one: nothing here is paid by the message
const WHO: [&str; 4] = ["claude", "codex", "gemini", "local"];

#[derive(Clone, Debug)]
pub struct Job {
    pub name: String,
    pub title: String,
    pub kind: String,
    page: bool,
    text: String,
    dir: PathBuf,
}
/// the head of a TASK.md is for Vabrik (kind:, title:, needs:), the rest for the model
pub fn job(dir: &Path, text: &str) -> Option<Job> {
    let text = text.replace("\r\n", "\n");
    let (head, rest) = text.split_once("\n\n")?;
    let of = |k: &str| head.lines().find_map(|l| l.strip_prefix(k)).map(|v| v.trim().to_string()).unwrap_or_default();
    let kind = of("kind:");
    (crate::score::KINDS.contains(&kind.as_str()) && !of("title:").is_empty() && !rest.trim().is_empty())
        .then(|| Job { name: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), title: of("title:"), kind, page: of("needs:") == "browser", text: rest.trim().into(), dir: dir.into() })
}
fn jobs(cfg: &Config) -> Result<Vec<Job>, String> {
    // (a test brings jobs of its own)
    let own = cfg.state_dir.join("exam-jobs");
    let at = if cfg.test_mode && own.is_dir() { own } else { desk_dir(&cfg.llm_root).join("exam") };
    let rd = std::fs::read_dir(&at).map_err(|_| "The jobs of the exam are not here. Install Vabrik again.".to_string())?;
    let mut l: Vec<Job> = rd.flatten().map(|e| e.path()).filter_map(|d| job(&d, &std::fs::read_to_string(d.join("TASK.md")).ok()?)).collect();
    if crate::pagewin::find_browser().is_none() {
        l.retain(|j| !j.page);
    }
    l.sort_by(|a, b| a.name.cmp(&b.name));
    if l.is_empty() { Err("The jobs of the exam are not here. Install Vabrik again.".into()) } else { Ok(l) }
}
/// little and much thinking; one where a model has no choice
pub fn efforts(levels: &[String]) -> Vec<String> {
    let has = |w: &str| levels.iter().any(|l| l == w);
    let real: Vec<&String> = levels.iter().filter(|l| *l != "off").collect();
    let low = if has("low") { "low".into() } else { real.first().map(|l| l.to_string()).unwrap_or_default() };
    let high = if has("high") { "high".into() } else { real.last().map(|l| l.to_string()).unwrap_or_default() };
    if low == high { vec![low] } else { vec![low, high] }
}
fn file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("exam.json")
}
/// (not in Vabrik's own folder: there every change asks. The jobs' folders lie in the project's, so a role writes there without a card)
fn room(cfg: &Config) -> PathBuf {
    cfg.workspace.join(".exam")
}
/// the project that an exam runs in: in no list
pub fn is(cfg: &Config, rec: &Value) -> bool {
    Path::new(str_of(rec, "folder")).starts_with(room(cfg))
}
/// it broke off (a limit, the network), and nothing after it was right: that says nothing about the model
fn cut(j: &Value) -> bool {
    let last = if j["high"].is_object() { &j["high"] } else { &j["low"] };
    j["low"]["right"] != json!(true) && last["right"] != json!(true) && last["broke"].is_string()
}
/// what a finished exam says about a model: [right with little thinking, right with either, of how many]
pub fn sums(e: &Value) -> Option<[u64; 3]> {
    let l: Vec<&Value> = e["jobs"].as_array()?.iter().filter(|j| !cut(j)).collect();
    if l.is_empty() {
        return None;
    }
    let right = |j: &Value, k: &str| j[k]["right"] == json!(true);
    let low = l.iter().filter(|j| right(j, "low")).count();
    Some([low as u64, (low + l.iter().filter(|j| !right(j, "low") && right(j, "high")).count()) as u64, l.len() as u64])
}
/// every model's numbers go with its row in the lists
pub fn mark(cfg: &Config, rows: &mut [Value]) {
    let v = read_json(&file(cfg)).unwrap_or(Value::Null);
    for r in rows.iter_mut() {
        let e = &v[mkey(r)];
        if let Some(n) = sums(e).filter(|_| e["version"] == json!(VERSION)) {
            r["exam"] = json!(n);
        }
    }
}
fn minutes(ms: u64) -> String {
    match (ms + 30_000) / 60_000 {
        0 | 1 => "1 minute".into(),
        n => format!("{} minutes", n),
    }
}
/// "7 of 10 right with little thinking (low), 9 of 10 with more (high)"
pub fn line(e: &Value) -> Option<String> {
    let [low, best, n] = sums(e)?;
    let (a, b) = (str_of(&e["efforts"], "low"), str_of(&e["efforts"], "high"));
    Some(if b.is_empty() || low == n {
        format!("{} of {} right{}", low, n, if a.is_empty() { String::new() } else { format!(" with little thinking ({})", a) })
    } else if low == best {
        format!("{} of {} right with little thinking ({}), no more of them with much ({})", low, n, a, b)
    } else {
        format!("{} of {} right with little thinking ({}), {} with much ({})", low, n, a, best, b)
    })
}
/// what was not right, and what it took
pub fn more(e: &Value) -> String {
    let l = e["jobs"].as_array().cloned().unwrap_or_default();
    let not: Vec<&str> = l.iter().filter(|j| j["low"]["right"] != json!(true) && j["high"]["right"] != json!(true) && !cut(j)).map(|j| str_of(j, "title")).collect();
    let mut t = if not.is_empty() { String::new() } else { format!("Not right: {}. ", not.join(", ")) };
    let broke: Vec<&str> = l.iter().filter(|j| cut(j)).map(|j| str_of(j, "title")).collect();
    if !broke.is_empty() {
        t.push_str(&format!("Broke off, so not counted: {}. ", broke.join(", ")));
    }
    t.push_str(&format!("It took {}", minutes(e["ms"].as_u64().unwrap_or(0))));
    match e["week"].as_f64() {
        Some(w) if w < 1.0 => t.push_str(" and less than 1% of your week"),
        Some(w) => t.push_str(&format!(" and about {}% of your week", w.round())),
        None => {}
    }
    t + "."
}

struct Run {
    pid: String,
    parent: String,
    model: Value,
    dir: PathBuf,
    wide: usize,
    stops: u64,
}
impl Shared {
    fn exam_now(&self) -> Value {
        self.exam.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
    fn exam_say(&self, f: impl FnOnce(&mut Value)) {
        {
            let mut e = self.exam.lock().unwrap_or_else(|e| e.into_inner());
            if e.is_object() {
                f(&mut e);
            }
        }
        self.emit(json!({"t": "exam"}));
    }
    /// {run: the exam that is going on, list: [the models that can have one, with what came out]}
    pub fn exam_view(&self) -> Value {
        let v = read_json(&file(&self.cfg)).unwrap_or(Value::Null);
        let cat = self.chat_catalogue();
        let mut list: Vec<Value> = cat["list"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|r| WHO.contains(&str_of(r, "provider")) && r["draws"] != json!(true) && r["packed"] != json!(true))
            .map(|r| {
                let e = &v[mkey(r)];
                let mut o = json!({"key": mkey(r), "provider": r["provider"], "id": r["id"], "label": r["label"], "group": r["group"], "ready": r["ready"], "note": r["note"], "new": r["new"], "fav": r["fav"]});
                if let Some(l) = line(e) {
                    (o["line"], o["more"], o["at"], o["old"]) = (json!(l), json!(more(e)), e["at"].clone(), json!(e["version"] != json!(VERSION)));
                }
                o
            })
            .collect();
        // (those with a result, then the new ones, then the favorites)
        list.sort_by_key(|o| (!o["line"].is_string(), o["new"] != json!(true), o["provider"] == json!("local"), o["fav"] != json!(true)));
        json!({"run": self.exam_now(), "list": list, "error": v["error"]})
    }
    pub fn exam_start(self: &Arc<Self>, m: &Value) -> Result<Value, String> {
        let cat = self.chat_catalogue();
        let row = cat["list"].as_array().into_iter().flatten().find(|r| mkey(r) == mkey(m)).cloned().ok_or("That model is not in your list.")?;
        let label = str_of(&row, "label").to_string();
        if !WHO.contains(&str_of(&row, "provider")) || row["draws"] == json!(true) {
            return Err(format!("There is no exam for {}.", label));
        }
        if row["ready"] != json!(true) {
            return Err(format!("{} cannot answer now: {}.", label, str_of(&row, "note")));
        }
        let l = jobs(&self.cfg)?;
        let levels: Vec<String> = row["levels"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
        {
            let mut e = self.exam.lock().unwrap_or_else(|e| e.into_inner());
            if e.is_object() {
                return Err(format!("{} is having its exam. One at a time.", str_of(&e, "label")));
            }
            *e = json!({"key": mkey(&row), "label": label, "done": 0, "of": l.len(), "step": "low", "at": now_ms(), "stop": false});
        }
        let _ = self.exam_keep(|v| drop(v.as_object_mut().map(|o| o.remove("error"))));
        self.emit(json!({"t": "exam"}));
        let me = self.clone();
        std::thread::spawn(move || {
            let r = me.exam_run(&row, &l, &efforts(&levels));
            let key = mkey(&row);
            let text = match r {
                Ok(e) => {
                    let t = format!("The exam of {} is done: {}.", str_of(&row, "label"), line(&e).unwrap_or_default());
                    let _ = me.exam_keep(|v| v[&key] = e);
                    t
                }
                Err(e) => {
                    let _ = me.exam_keep(|v| v["error"] = json!(e));
                    e
                }
            };
            *me.exam.lock().unwrap_or_else(|e| e.into_inner()) = Value::Null;
            me.emit(json!({"t": "exam", "text": text}));
            me.emit(json!({"t": "catalogue", "list": me.catalogue()}));
        });
        Ok(self.exam_view())
    }
    fn exam_keep(&self, f: impl FnOnce(&mut Value)) -> Result<(), String> {
        static ONE: Mutex<()> = Mutex::new(());
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        let mut v = read_json(&file(&self.cfg)).filter(Value::is_object).unwrap_or(json!({}));
        f(&mut v);
        write_json(&file(&self.cfg), &v).map_err(|e| e.to_string())
    }
    pub fn exam_stop(self: &Arc<Self>) -> Value {
        self.exam_say(|e| e["stop"] = json!(true));
        // (when there is none yet, the exam sees the word itself as soon as it has one)
        let parent = str_of(&self.exam_now(), "parent").to_string();
        if !parent.is_empty() {
            self.stop_subs_of(&parent);
        }
        self.exam_view()
    }
    /// what an exam left behind when Vabrik was closed in the middle of it
    pub(crate) fn exam_clean(self: &Arc<Self>) {
        if self.exam_now().is_object() {
            return;
        }
        let left: Vec<String> = self.lock().projects.recs.iter().filter(|(_, r)| is(&self.cfg, r)).map(|(k, _)| k.clone()).collect();
        for pid in left {
            let _ = self.project_delete(&pid);
        }
        let _ = std::fs::remove_dir_all(room(&self.cfg));
    }
    /// how full the week of a maker's plan is, asked now
    fn exam_week(self: &Arc<Self>, who: &str) -> Option<f64> {
        let v = self.plans_look(0);
        let p = v["list"].as_array()?.iter().find(|p| str_of(p, "maker") == who)?.clone();
        p["rows"].as_array()?.iter().find(|r| str_of(r, "t") == crate::plans::WEEK)?["used"].as_f64()
    }
    fn exam_run(self: &Arc<Self>, row: &Value, l: &[Job], efforts: &[String]) -> Result<Value, String> {
        let (who, away) = (str_of(row, "provider"), row["provider"] != json!("local"));
        let dir = room(&self.cfg).join(format!("ex-{}", rand_hex(4)));
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let model = json!({"provider": who, "id": row["id"]});
        let started = now_ms();
        let before = if away { self.exam_week(who) } else { None };
        let bound = json!({"mode": "cloud-ok", "providers": [who]});
        let p = self.project_create(&format!("Exam of {}", str_of(row, "label")), &dir.to_string_lossy(), &model, away.then_some(&bound))?;
        let pid = str_of(&p, "id").to_string();
        let parent = format!("exam-{}", rand_hex(4));
        let run = Run { pid: pid.clone(), stops: self.stops_of(&parent), parent: parent.clone(), model, dir: dir.clone(), wide: if away { AT_ONCE.0 } else { AT_ONCE.1 } };
        // (it reads, writes and runs in its folder without a card, and nothing beyond that: what would ask is declined below)
        crate::freedom::Freedom::Auto.put(&mut self.lock().index["chats"][&parent]);
        self.exam_say(|e| e["parent"] = json!(parent));
        if self.exam_now()["stop"] == json!(true) {
            self.stop_subs_of(&parent);
        }
        let over = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watch = {
            let (me, over, pid) = (self.clone(), over.clone(), pid.clone());
            std::thread::spawn(move || {
                while !over.load(std::sync::atomic::Ordering::SeqCst) {
                    me.exam_watch(&pid);
                    std::thread::sleep(Duration::from_millis(400));
                }
            })
        };
        let out = self.exam_jobs(&run, l, efforts);
        over.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = watch.join();
        if let Some(o) = self.lock().index["chats"].as_object_mut() {
            o.remove(&parent);
        }
        let _ = self.project_delete(&pid);
        // (a trial of ours keeps the works, to look at: selftest_tools.rs)
        if std::env::var_os("QD_TRY_KEEP").is_none() {
            let _ = std::fs::remove_dir_all(&dir);
            let _ = std::fs::remove_dir(room(&self.cfg));
        }
        let done = out?;
        let after = if away { self.exam_week(who) } else { None };
        // (a week that began anew in between says nothing)
        let week = before.zip(after).filter(|(b, a)| a >= b).map(|(b, a)| a - b);
        let sum: u64 = done.iter().flat_map(|j| [&j["low"], &j["high"]]).filter_map(|x| x["tokens"].as_u64()).sum();
        Ok(json!({"version": VERSION, "label": row["label"], "at": now_ms(), "ms": now_ms().saturating_sub(started), "week": week, "tokens": sum,
            "efforts": {"low": efforts.first(), "high": efforts.get(1)}, "jobs": done}))
    }
    /// nobody sits beside an exam: a card is declined, a job that never ends is ended
    fn exam_watch(self: &Arc<Self>, pid: &str) {
        let (cards, late) = {
            let c = self.lock();
            let cards: Vec<(String, String)> = c
                .lives
                .values()
                .filter(|l| matches!(&l.kind, LiveKind::Sub { pid: p, .. } if p == pid))
                .flat_map(|l| l.pending.iter().map(|(r, _)| (l.id.clone().unwrap_or_default(), r.clone())).collect::<Vec<_>>())
                .collect();
            let now = now_ms();
            let late: Vec<String> = c.projects.recs.get(pid).and_then(|r| r["subs"].as_array()).into_iter().flatten()
                .filter(|s| s["status"] == json!("working") && s["started"].as_u64().is_some_and(|t| now.saturating_sub(t) > LONGEST))
                .map(|s| str_of(s, "id").to_string())
                .collect();
            (cards, late)
        };
        for (sid, req) in cards {
            let _ = self.session_approval_by(&sid, &req, false, Some(json!("exam")));
        }
        for id in late {
            let lid = {
                let mut c = self.lock();
                c.projects.cancel.insert(id.clone());
                c.projects.sub_lids.get(&id).copied()
            };
            if let Some(lid) = lid {
                self.abort_live(lid);
            }
        }
    }
    fn exam_jobs(self: &Arc<Self>, run: &Run, l: &[Job], efforts: &[String]) -> Result<Vec<Value>, String> {
        let mut out: Vec<Value> = l.iter().map(|j| json!({"job": j.name, "title": j.title, "kind": j.kind})).collect();
        for (step, effort) in ["low", "high"].into_iter().zip(efforts) {
            let todo: VecDeque<usize> = (0..l.len()).filter(|i| step == "low" || out[*i]["low"]["right"] != json!(true)).collect();
            self.exam_say(|e| (e["step"], e["done"], e["of"]) = (json!(step), json!(0), json!(todo.len())));
            let (todo, got) = (Mutex::new(todo), Mutex::new(Vec::<(usize, Value)>::new()));
            std::thread::scope(|s| {
                for _ in 0..run.wide {
                    s.spawn(|| {
                        loop {
                            // (what nobody can end well is not begun ten times)
                            let bad = got.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(_, v)| v["broke"].is_string()).count();
                            if bad >= BROKEN || self.stops_of(&run.parent) != run.stops || self.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                                return;
                            }
                            let Some(i) = todo.lock().unwrap_or_else(|e| e.into_inner()).pop_front() else { return };
                            let v = self.exam_job(run, &l[i], effort);
                            got.lock().unwrap_or_else(|e| e.into_inner()).push((i, v));
                            self.exam_say(|e| e["done"] = json!(e["done"].as_u64().unwrap_or(0) + 1));
                        }
                    });
                }
            });
            if self.stops_of(&run.parent) != run.stops || self.quitting.load(std::sync::atomic::Ordering::SeqCst) {
                return Err("The exam was stopped. What came out of an earlier one stays.".into());
            }
            let got = got.into_inner().unwrap_or_else(|e| e.into_inner());
            let broke: Vec<&str> = got.iter().filter_map(|(_, v)| v["broke"].as_str()).collect();
            if let Some(why) = broke.first().filter(|w| broke.len() >= BROKEN.min(l.len()) || crate::barred::says(w)) {
                return Err(format!("The exam did not come to an end. {}", why));
            }
            for (i, v) in got {
                out[i][step] = v;
            }
        }
        Ok(out)
    }
    fn exam_job(self: &Arc<Self>, run: &Run, j: &Job, effort: &str) -> Value {
        let work = run.dir.join(format!("{}-{}", j.name, if effort.is_empty() { "one" } else { effort }));
        if let Err(e) = crate::score::copy_dir(&j.dir.join("start"), &work) {
            return json!({"right": false, "broke": format!("Its files could not be put there: {}.", e)});
        }
        let role = json!({"name": "exam", "model": run.model, "thinking": effort, "permission": "run", "maxCopies": run.wide, "job": "one job, done alone", "remembers": false});
        let task = format!("{}\n\nWork only in your folder. Nobody can answer a question, so decide yourself. When it is done, say in one or two sentences what you did.", j.text);
        let fin = self.run_sub(SubSpec { pid: run.pid.clone(), parent: run.parent.clone(), role, task, kind: "delegate".into(), call: "exam".into(), folder: Some(work.clone()), fresh: true, stops: run.stops, ..Default::default() });
        let mut v = json!({"right": false, "end": fin["status"], "ms": fin["ended"].as_u64().zip(fin["started"].as_u64()).map(|(e, s)| e.saturating_sub(s)), "tokens": fin["tokens"]["total"].as_u64().or(fin["tokens"].as_u64())});
        match str_of(&fin, "status") {
            // (whoever did it in its place has not shown what this one can)
            "done" if fin["passedFrom"].as_array().is_none_or(|l| l.is_empty()) => match self.exam_check(j, &work) {
                Ok(None) => v["right"] = json!(true),
                Ok(Some(why)) => v["why"] = json!(why),
                Err(e) => v["broke"] = json!(format!("The check of \"{}\" could not run: {}.", j.title, e)),
            },
            "done" | "refused" => v["why"] = json!("It declined this job."),
            "stopped" => v["why"] = json!("It did not come to an end in time."),
            _ => v["broke"] = json!(crate::projects::one_line(str_of(&fin, "error"), 300)),
        }
        v
    }
    /// None: right. Else what was wrong, in the check's own words
    fn exam_check(&self, j: &Job, work: &Path) -> Result<Option<String>, String> {
        let mut c = std::process::Command::new(&self.cfg.node);
        c.arg(j.dir.join("check.mjs")).arg(work).current_dir(work);
        apply_clean_env(&mut c, &self.cfg);
        if let Some(b) = crate::pagewin::find_browser() {
            c.env("EXAM_BROWSER", b);
        }
        hidden(&mut c);
        match crate::claude::run_with_timeout(c, 90_000) {
            Ok((Some(0), _)) => Ok(None),
            Ok((Some(_), out)) => Ok(Some(crate::projects::one_line(out.trim(), 300))),
            Ok((None, _)) => Err("it ended by itself".into()),
            // (what the model wrote never comes to an end)
            Err(_) => Ok(Some("Its work never comes to an end when it is run.".into())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_jobs_that_come_with_vabrik_are_whole() {
        let at = Path::new(env!("CARGO_MANIFEST_DIR")).join("exam");
        let mut l: Vec<Job> = std::fs::read_dir(&at).unwrap().flatten().map(|e| e.path()).filter(|d| d.is_dir()).map(|d| job(&d, &std::fs::read_to_string(d.join("TASK.md")).unwrap()).unwrap_or_else(|| panic!("{}", d.display()))).collect();
        l.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(l.len(), 10);
        for j in &l {
            assert!(j.dir.join("check.mjs").is_file() && j.dir.join("start").read_dir().is_ok_and(|mut d| d.next().is_some()), "{}", j.name);
            assert!(!j.text.contains("kind:") && j.title.len() < 40, "{}", j.name);
        }
        assert_eq!(l.iter().filter(|j| j.page).count(), 1);
        // (every kind of work that a role can be there for, but "other")
        for k in ["code", "design", "reading", "writing", "review"] {
            assert!(l.iter().any(|j| j.kind == k), "{}", k);
        }
    }
    #[test]
    fn the_numbers_and_the_words() {
        let l = |a: &[&str]| a.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(efforts(&l(&["low", "medium", "high", "xhigh", "max"])), ["low", "high"]);
        assert_eq!(efforts(&l(&["off", "medium", "xhigh"])), ["medium", "xhigh"]);
        assert_eq!(efforts(&l(&["high"])), ["high"]);
        assert_eq!(efforts(&[]), [""]);
        let j = |t: &str, low: bool, high: Option<bool>| { let mut v = json!({"title": t, "low": {"right": low}}); if let Some(h) = high { v["high"] = json!({"right": h}); } v };
        let mut e = json!({"version": VERSION, "ms": 372_000, "week": 2.0, "efforts": {"low": "low", "high": "high"}, "jobs": [j("a page", true, None), j("a long log", false, Some(true)), j("a game rule", false, Some(false))]});
        assert_eq!(sums(&e), Some([1, 2, 3]));
        assert_eq!(line(&e).unwrap(), "1 of 3 right with little thinking (low), 2 with much (high)");
        assert_eq!(more(&e), "Not right: a game rule. It took 6 minutes and about 2% of your week.");
        e["jobs"][1]["high"]["right"] = json!(false);
        assert_eq!(line(&e).unwrap(), "1 of 3 right with little thinking (low), no more of them with much (high)");
        (e["efforts"], e["week"]) = (json!({"low": "", "high": null}), Value::Null);
        assert_eq!((line(&e).unwrap(), more(&e)), ("1 of 3 right".into(), "Not right: a long log, a game rule. It took 6 minutes.".into()));
        // one that broke off says nothing about the model
        e["jobs"][1]["high"]["broke"] = json!("The network was gone.");
        assert_eq!((sums(&e), more(&e)), (Some([1, 1, 2]), "Not right: a game rule. Broke off, so not counted: a long log. It took 6 minutes.".into()));
        assert!(line(&json!({})).is_none() && sums(&json!({"jobs": []})).is_none());
    }
}
