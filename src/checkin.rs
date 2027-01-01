// Check-ins: a step of a team's work is done that the person can use or try. Its architect says so when it signs the work off (sign_off
// with "milestone", in one plain sentence, with what comes next and up to three pictures out of the project's folder), and a card shows
// it: under "For you", on the project's page and on the phone, with "Good" and "Change this".
//   the work goes on   nobody waits for the answer, in any permission mode. "Change this" is a message to the architect like any other
//                      in the middle of its work
//   "Wait for my answer"  a switch of the project, off at first: the project then pauses (pause.rs) until the card is answered. The
//                      architect's own sign_off stands still with it, so it reads the answer to that after the person's
//   never two           a newer one takes the place of the last one that nobody answered. Within forty minutes it is the same card, and
//                      no second notice
//   it can be opened    a page of the project has "Open it" (played.rs knows which page), and the steps of the brief stand below it. On a
//                      phone the page comes as one text (onefile.rs). What must be started is started by the person, as its README says
//   by itself          a team that sets itself up need not name a step: when the last open piece is signed off and there is a page to
//                      open, the card comes by itself, with the picture of the first visitor that shows the most
//   it stays           the last one that can be opened keeps a line on the project's page after its answer
// It is an entry among the project's escalations, of a kind of its own: so it is there after a restart, on every device, in the terminal
// and as a notice, and is answered on the same way. It never counts as something that waits for the owner.
use crate::arch::ToolCtx;
use crate::core::Shared;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const CHECKIN: &str = "checkin";
/// what a phone asks for to get the page of a card
pub const PLAY: &str = "play";
/// two steps within this time are one card
const SOON: u64 = 40 * 60 * 1000;
const PICS: usize = 3;
/// a larger picture takes too long to open for a card that is drawn again after every start (a screen of 8K has 33 million)
const POINTS: u64 = 40_000_000;
/// the first app for phones that knows such a card
pub(crate) const APP: (u32, u32) = (0, 29);
/// the letters of an answer
const LONGEST: usize = 4000;
const HELD: &str = " They wanted to look before anything new starts, and this answer waited for them. Go on with what comes next, unless a message of theirs says otherwise.";
const GOES: &str = " Go on with what comes next and wait for no answer: if they want a change, you get their message.";

pub fn is(e: &Value) -> bool {
    e["kind"] == json!(CHECKIN)
}
/// the one of a project that nobody answered yet
pub fn open(rec: &Value) -> Option<&Value> {
    rec["escalations"].as_array()?.iter().rev().find(|e| is(e) && e["answer"].is_null())
}
/// the project rests until its card is answered
pub fn waits(rec: &Value) -> bool {
    rec["checkinWait"] == json!(true)
}
/// it rests because of its card, not because somebody paused it
pub fn held(rec: &Value) -> bool {
    rec["paused"]["why"] == json!(CHECKIN)
}
/// an answer that asks for nothing
fn good(ans: &str) -> bool {
    matches!(ans.trim().trim_end_matches(['.', '!']).to_lowercase().as_str(), "good" | "ok" | "okay" | "fine" | "thanks" | "yes")
}
/// a picture of the project: a file inside of its folder, wherever links lead. Whether it is on this PC is read from its name and its
/// links first: only to look at \\server\a.png makes Windows call that computer and sign in to it
fn inside(root: &Path, x: &str, kinds: &[&str]) -> Option<PathBuf> {
    let x = Path::new(x.trim());
    if off_pc(x) || !off_pc(root) && link_off_pc(&root.join(x)).is_some() {
        return None;
    }
    let (root, f) = (root.canonicalize().ok()?, root.join(x).canonicalize().ok()?);
    let kind = f.extension()?.to_str()?.to_lowercase();
    (f.starts_with(&root) && f.is_file() && kinds.contains(&kind.as_str())).then_some(f)
}
const PIC: [&str; 6] = ["png", "jpg", "jpeg", "webp", "gif", "bmp"];
const PAGE: [&str; 2] = ["html", "htm"];
/// the newest one that can be opened, answered or not
pub fn last(rec: &Value) -> Option<&Value> {
    rec["escalations"].as_array()?.iter().rev().find(|e| is(e) && e["file"].is_string())
}
/// what the thing is, in the words of its brief: the first line that is no heading
fn ready(rec: &Value) -> String {
    let brief = str_of(rec, "brief");
    let line = brief.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#') && !(l.starts_with("**") && l.trim_end_matches(':').ends_with("**")));
    let t = line.unwrap_or("").trim_start_matches(['-', '*', ' ']).replace("**", "").replace("(my choice)", "");
    match one_line(t.trim(), 300) {
        t if t.is_empty() => format!("{} is ready to try.", str_of(rec, "name")),
        t => t,
    }
}
/// what its tests say, for a person
fn tests(rec: &Value) -> &'static str {
    match rec["testRuns"].as_array().and_then(|a| a.last()).map(|r| r["pass"] == json!(true)) {
        Some(true) => "Its tests pass.",
        Some(false) => "Not all of its tests pass.",
        None => "",
    }
}

/// what a card said before, of those that share its number: (which one, its words). Someone may still be answering that
fn before(e: &Value, rev: u64) -> Option<&str> {
    e["was"].as_array()?.iter().find(|x| x["rev"] == json!(rev)).map(|x| str_of(x, "text"))
}

impl Shared {
    /// from sign_off: what the architect is told about it ("": it named none)
    pub(crate) fn checkin_put(self: &Arc<Self>, ctx: &ToolCtx, p: &Value) -> String {
        let Some(rec) = self.lock().projects.recs.get(&ctx.pid).cloned() else { return String::new() };
        let folder = PathBuf::from(str_of(&rec, "folder"));
        let tries: Vec<String> = rec["try"].as_array().into_iter().flatten().map(js_string).collect();
        let file = match crate::played::way(&folder, &tries) {
            Some(crate::played::Way::Page(f)) if inside(&folder, &f, &PAGE).is_some() => Some(f),
            _ => None,
        };
        let mut say = one_line(str_of(p, "milestone").trim(), 400);
        // (nobody named a step, and all of it is there)
        let own = say.is_empty() && file.is_some() && ctx.disp.is_none() && ctx.sub.is_none() && crate::autoteam::on(&rec) && !crate::played::open(&rec);
        if own {
            say = ready(&rec);
        }
        if say.is_empty() {
            return String::new();
        }
        let mark = rand_hex(6);
        let (mut pics, mut bad) = (vec![], vec![]);
        for x in p["pictures"].as_array().into_iter().flatten().map(js_string).take(PICS) {
            let kept = inside(&folder, &x, &PIC)
                // (a part of the project that must stay on this PC: what is shown goes to the phone as well)
                .filter(|f| !self.forced_local(f) || self.forced_local(&folder))
                .filter(|f| crate::media::picture_size(f).is_some_and(|(w, h)| w as u64 * h as u64 <= POINTS))
                .and_then(|f| crate::seen::keep(&self.cfg.state_dir, &ctx.parent, &format!("e-{}-{}", mark, pics.len()), crate::seen::Look::File(f)).into_iter().next());
            match kept {
                Some(mut v) => {
                    v["name"] = json!(basename(&x));
                    pics.push(v);
                }
                None => bad.push(one_line(&x, 120)),
            }
        }
        // (none was named: the first visitor has looked at it, just now)
        if pics.is_empty() && file.is_some() {
            let seen = rec["plays"].as_array().and_then(|a| a.last()).filter(|x| str_of(x, "sid") == ctx.parent && now_ms().saturating_sub(x["at"].as_u64().unwrap_or(0)) < SOON);
            // (pictures lie under the chat's own number, and a task has a chat of its own)
            let chat = |s: &Value| Some(str_of(s, "sid").to_string()).filter(|x| !x.is_empty());
            let subs = || rec["subs"].as_array().into_iter().flatten();
            let f = seen.map(|x| str_of(x, "sub")).and_then(|id| subs().find(|s| str_of(s, "id") == id)).and_then(chat).and_then(|c| crate::seen::fullest(&self.cfg.state_dir, &c));
            // (nobody visited it, or the visitor's program hands on no pictures: the last look at the page by one that built it)
            let f = f.or_else(|| subs().filter(|s| str_of(s, "parent") == ctx.parent && str_of(s, "status") == "done").rev().take(6).filter_map(chat).find_map(|c| crate::seen::page(&self.cfg.state_dir, &c)));
            if let Some(mut v) = f.and_then(|f| crate::seen::keep(&self.cfg.state_dir, &ctx.parent, &format!("e-{}-0", mark), crate::seen::Look::File(f)).into_iter().next()) {
                v["name"] = json!("How it looks");
                pics.push(v);
            }
        }
        let next = one_line(str_of(p, "next").trim(), 240);
        // the card and the rest are one step: an answer comes before both or after both
        let r = self.with_proj(&ctx.pid, |r| {
            let now = now_ms();
            if !r["escalations"].is_array() {
                r["escalations"] = json!([]);
            }
            let (tests, hold) = (tests(r), waits(r));
            let a = r["escalations"].as_array_mut().unwrap();
            let same = a.iter().find(|e| is(e) && e["answer"].is_null() && now.saturating_sub(e["at"].as_u64().unwrap_or(0)) < SOON && str_of(e, "sid") == ctx.parent).cloned();
            let mut e = json!({"id": format!("e-{}", rand_hex(3)), "run": null, "sid": ctx.parent, "kind": CHECKIN, "text": say, "next": next, "tests": tests, "pics": pics, "from": ctx.role,
                "forced": false, "blocking": "none", "sub": null, "step": null, "at": now, "rev": now, "was": [], "delivered": true, "answer": null, "file": file, "try": tries});
            if let Some(s) = &same {
                let old = s["rev"].as_u64().unwrap_or(0);
                (e["id"], e["at"], e["rev"]) = (s["id"].clone(), s["at"].clone(), json!(now.max(old + 1)));
                let mut was = s["was"].as_array().cloned().unwrap_or_default();
                was.push(json!({"rev": old, "text": s["text"]}));
                e["was"] = json!(was[was.len().saturating_sub(4)..]);
                if pics.is_empty() {
                    e["pics"] = s["pics"].clone();
                }
            }
            for x in a.iter_mut().filter(|x| is(x) && x["answer"].is_null() && x["id"] != e["id"]) {
                x["answer"] = json!({"text": "Something newer came up.", "at": now, "by": "vabrik"});
            }
            match a.iter_mut().find(|x| x["id"] == e["id"]) {
                Some(x) => *x = e,
                None => a.push(e),
            }
            let n = a.len();
            if n > crate::arch::MAX_ESC {
                a.drain(..n - crate::arch::MAX_ESC);
            }
            if hold {
                crate::pause::hold(r, now);
            }
            Ok((same.is_none(), hold, r["name"].clone()))
        });
        let Ok((first, hold, name)) = r else { return String::new() };
        if first {
            self.emit(json!({"t": "checkin", "sid": ctx.parent, "pid": ctx.pid, "name": name, "text": say}));
        }
        self.push_sessions();
        let mut t = if own { format!("\nThe owner has a card with \"Open it\" for {}.", file.as_deref().unwrap_or_default()) } else { "\nThe owner sees it as something they can try.".to_string() };
        if hold || !own {
            t.push_str(if hold { HELD } else { GOES });
        }
        if !bad.is_empty() {
            t.push_str(&format!(" Not shown, because a picture must lie in the project's folder and have no more than {} million points: {}.", POINTS / 1_000_000, bad.join(", ")));
        }
        t
    }
    /// where the page of a card lies, as it is now
    fn checkin_page(&self, pid: &str) -> Result<(PathBuf, String), String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("The project is gone.")?;
        let f = last(&rec).map(|e| str_of(e, "file").to_string()).ok_or("There is nothing to open.")?;
        let root = PathBuf::from(str_of(&rec, "folder"));
        inside(&root, &f, &PAGE).map(|_| (root, f)).ok_or_else(|| "The page is not there any more.".into())
    }
    /// "Open it": in the browser of this PC, as a press on the file would
    pub fn checkin_open(&self, pid: &str) -> Result<Value, String> {
        let (root, f) = self.checkin_page(pid)?;
        let p = root.join(f.replace('/', std::path::MAIN_SEPARATOR_STR));
        // (a project that stays on this PC: in the window without a network and with scripts off, as all its pages open. The browser would let the page out)
        if self.forced_local(&root) {
            let (html, _) = self.checkin_one(pid, true)?;
            let f = crate::pages::to_open(&self.cfg, pid, PLAY);
            std::fs::create_dir_all(f.parent().unwrap_or(&f)).and_then(|_| std::fs::write(&f, html)).map_err(|e| e.to_string())?;
            return Ok(json!({"ok": true, "args": crate::pagewin::open(&self.cfg, &f)?}));
        }
        if self.cfg.test_mode {
            return self.made_note("open", &p);
        }
        let (verb, file) = crate::projects::open_call(&p);
        crate::projects::shell_open(&verb, &file)?;
        Ok(json!({"ok": true}))
    }
    /// ... and for a phone: the page with its parts, as the reader there takes it
    pub(crate) fn checkin_whole(&self, pid: &str) -> Result<(String, String), String> {
        self.checkin_one(pid, false)
    }
    /// `here`: for the closed window of this PC, where a project that stays here opens without its scripts
    fn checkin_one(&self, pid: &str, here: bool) -> Result<(String, String), String> {
        let (root, f) = self.checkin_page(pid)?;
        let own = realpath(&root).map_err(|e| e.to_string())?;
        let shut = self.forced_local(&own);
        let may = |x: &Path| x.strip_prefix(&own).is_ok_and(|r| !crate::egress::secret_place(r)) && (shut || !self.forced_local(x));
        let (html, out) = crate::onefile::whole(&root, &f, &may)?;
        let name = self.lock().projects.recs.get(pid).map(|r| str_of(r, "name").to_string()).unwrap_or_default();
        Ok((crate::onefile::lacking(crate::pages::wrapped(&name, &name, &html, here && shut), &out), name))
    }
    /// "Good" is only noted. Everything else goes to the architect as the owner's message, and has reached it before a team that rested
    /// for the answer goes on. `rev`: which words the answer is about, as the card gave it. A newer step stays to be tried
    pub(crate) fn checkin_answer(self: &Arc<Self>, pid: &str, eid: &str, rev: Option<u64>, ans: &str, by: &str) -> Result<Value, String> {
        let ans = crate::phonechats::cap(ans, LONGEST);
        let (sid, about, newer, held, own) = self.with_proj(pid, |r| {
            let (held, own) = (held(r), crate::pause::by_hand(&r["paused"]));
            let e = r["escalations"].as_array().and_then(|a| a.iter().find(|e| e["id"] == json!(eid))).ok_or("It is gone.")?;
            let old = rev.filter(|v| e["rev"] != json!(v)).and_then(|v| before(e, v)).map(String::from);
            let (sid, about, newer) = (str_of(e, "sid").to_string(), old.clone().unwrap_or_else(|| str_of(e, "text").into()), old.is_some());
            if !newer {
                crate::arch::esc_put(r, eid, json!({"text": ans, "at": now_ms(), "by": by}))?;
            }
            Ok((sid, about, newer, held && !newer, own))
        })?;
        // (its turn may be over by now: then nothing would go on by itself. In a project that somebody paused as well nothing starts)
        let there = self.row_of(&sid).is_some();
        let over = held && !own && there && !crate::queue::at_work(&self.lock(), &sid);
        let say = if good(&ans) { "Good. Carry on with what comes next." } else { &ans };
        if !good(&ans) || over {
            let whole = format!("About what can be tried now (\"{}\"):\n\n{}", one_line(&about, 200), say);
            // (only what they wrote: the step it is about is the architect's own text)
            crate::byword::typed(&sid, &ans);
            let r = if there { self.checkin_say(pid, eid, &sid, &whole, held) } else { Err("The chat that this came from was deleted. Write it in another chat of the project.".into()) };
            if let Err(x) = r {
                // (the card stays)
                if !newer {
                    let _ = self.with_proj(pid, |r| crate::arch::esc_put(r, eid, Value::Null));
                }
                return Err(x);
            }
        }
        if held {
            self.hold_over(pid);
        }
        self.push_sessions();
        Ok(json!({"ok": true, "escalation": eid, "newer": newer}))
    }
    /// the owner's words to the architect. At work it takes them in at its next step, and for one that stands still in its sign_off that
    /// is the answer to it. (Never as the answer to something else that it asked meanwhile: that is what chat_send would do)
    fn checkin_say(self: &Arc<Self>, pid: &str, eid: &str, sid: &str, text: &str, held: bool) -> Result<(), String> {
        let Some(q) = self.queue_put(sid, text, &[]) else { return self.chat_send(sid, text, &[]).map(|_| ()) };
        let q = q?;
        let goes = {
            let c = self.lock();
            let m = c.index["chats"][sid]["queue"].as_array().and_then(|l| l.iter().find(|m| m["id"] == json!(q)).cloned());
            // (gone: it went by itself)
            m.is_none_or(|m| crate::queue::goes_in(&c, sid, &m))
        };
        if goes {
            // (not there any more: it is on its way. Still there: it was held back, and who wrote it hears why)
            return match self.queue_now(sid, &q) {
                Err(e) if self.queue_take(sid, &q).is_ok() => Err(e),
                _ => Ok(()),
            };
        }
        // a program that takes no words in the middle of its work: they stand in the answer it waits for
        if held && self.queue_take(sid, &q).is_ok() {
            return self.with_proj(pid, |r| {
                let e = r["escalations"].as_array_mut().and_then(|a| a.iter_mut().find(|e| e["id"] == json!(eid))).ok_or("It is gone.")?;
                e["tell"] = json!(text);
                Ok(())
            });
        }
        Ok(())
    }
    /// what sign_off answers, after the team rested for it
    pub(crate) fn checkin_told(&self, pid: &str, sid: &str, mut res: Value) -> Value {
        let mine = |e: &Value| is(e) && str_of(e, "sid") == sid && e["tell"].is_string();
        if !self.lock().projects.recs.get(pid).and_then(|r| r["escalations"].as_array()).is_some_and(|a| a.iter().any(mine)) {
            return res;
        }
        let l = self.with_proj(pid, |r| Ok(r["escalations"].as_array_mut().into_iter().flatten().filter(|e| mine(e)).map(|e| js_string(&e["tell"].take())).collect::<Vec<_>>())).unwrap_or_default();
        res["text"] = json!(format!("{}\n\nThe owner writes to you. {}", str_of(&res, "text"), l.join("\n\n")));
        res
    }
    /// a chat was deleted: nobody is left who would hear an answer, and nothing rests for one
    pub(crate) fn checkin_gone(self: &Arc<Self>, sid: &str) {
        let l: Vec<String> = self.lock().projects.recs.iter().filter(|(_, r)| open(r).is_some_and(|e| str_of(e, "sid") == sid)).map(|x| x.0.clone()).collect();
        for pid in l {
            let _ = self.with_proj(&pid, |r| {
                for e in r["escalations"].as_array_mut().into_iter().flatten().filter(|e| is(e) && e["answer"].is_null() && str_of(e, "sid") == sid) {
                    e["answer"] = json!({"text": "Its chat was deleted.", "at": now_ms(), "by": "vabrik"});
                }
                Ok(())
            });
            self.hold_over(&pid);
        }
    }
    /// the owner's switch
    pub fn project_checkin_wait(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        self.with_proj(pid, |r| {
            r["checkinWait"] = json!(on);
            Ok(())
        })?;
        if !on {
            self.hold_over(pid);
        }
        self.push_sessions();
        self.project_get(pid)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_newest_that_nobody_answered() {
        let r = json!({"escalations": [{"id": "e-1", "kind": "checkin", "answer": null}, {"id": "e-2", "kind": "checkin", "answer": {"text": "Good"}}, {"id": "e-3", "kind": "other", "answer": null}]});
        assert_eq!(open(&r).map(|e| str_of(e, "id")), Some("e-1"));
        assert!(open(&json!({})).is_none() && !waits(&r) && waits(&json!({"checkinWait": true})) && !held(&json!({"paused": {"at": 1}})) && held(&json!({"paused": {"why": "checkin"}})));
    }
    #[test]
    fn an_answer_that_asks_for_nothing_disturbs_nobody() {
        assert!(good("Good") && good(" good. ") && good("OK!") && !good("Good, but make it blue") && !good("no"));
    }
    #[test]
    fn only_a_picture_of_the_project_is_shown() {
        let d = std::env::temp_dir().join(format!("vabrik-checkin-{}", rand_hex(4)));
        let _ = std::fs::create_dir_all(d.join("p").join("art"));
        for f in ["p/art/a.png", "p/notes.txt", "other.png"] {
            let _ = std::fs::write(d.join(f), "x");
        }
        let p = d.join("p");
        assert!(inside(&p, "art/a.png", &PIC).is_some() && inside(&p, &p.join("art").join("a.png").to_string_lossy(), &PIC).is_some());
        assert!(inside(&p, "../other.png", &PIC).is_none() && inside(&p, &d.join("other.png").to_string_lossy(), &PIC).is_none() && inside(&p, "notes.txt", &PIC).is_none() && inside(&p, "art", &PIC).is_none() && inside(&p, "", &PIC).is_none());
        // another computer is not even asked
        for no in [r"\\server.invalid\share\a.png", "//server.invalid/share/a.png", r"\\?\UNC\server.invalid\share\a.png", r"\\.\pipe\a.png"] {
            let t = std::time::Instant::now();
            assert!(inside(&p, no, &PIC).is_none() && t.elapsed().as_millis() < 200, "{no}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn an_answer_is_about_the_words_that_were_read() {
        let e = json!({"rev": 30, "text": "You can catch moths", "was": [{"rev": 10, "text": "You can walk"}, {"rev": 20, "text": "You can run"}]});
        assert_eq!((before(&e, 10), before(&e, 20), before(&e, 30), before(&json!({}), 10)), (Some("You can walk"), Some("You can run"), None, None));
    }
    #[test]
    fn a_card_by_itself_says_what_the_thing_is() {
        let r = |b: &str| ready(&json!({"name": "Boats", "brief": b}));
        assert_eq!(r("**What it is**\n\n- A game about **paper boats**, for children. (my choice)\n**Rules**\n- x"), "A game about paper boats, for children.");
        assert_eq!(r("# Boats\nA race."), "A race.");
        assert_eq!((r(""), r("# Boats")), ("Boats is ready to try.".to_string(), "Boats is ready to try.".to_string()));
        // the newest that can be opened, answered or not
        let rec = json!({"escalations": [{"kind": CHECKIN, "id": "a", "file": "a.html", "answer": {"text": "Good"}}, {"kind": CHECKIN, "id": "b", "file": "b.html", "answer": null}, {"kind": CHECKIN, "id": "c", "file": null, "answer": null}, {"kind": "blocked", "id": "d", "file": "d.html"}]});
        assert_eq!((last(&rec).unwrap()["id"].clone(), open(&rec).unwrap()["id"].clone()), (json!("b"), json!("c")));
    }
}
