// The folder of a chat without a project, for the phone and the terminal: pages of phoneset.rs, which both draw as they come.
//   folder:<chat>               its folder, git, tests, a separate copy, what is always allowed there
//   folder:<chat>:files:<path>  what is in one of its folders
//   folder:<chat>:file:<path>   one file, line by line; a line can be answered, as with changes (phoneback.rs)
// A chat that stays on this PC has none of them, except in the terminal, which is on this PC (docs/SECURITY.md rules 9 and 27).
use crate::core::Shared;
use crate::phoneset::{act, card, go, head, line, note, sure, sw, warn, words};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SHOWN: usize = 12;
const LINES: usize = 600;

pub(crate) fn mine(page: &str) -> Option<&str> {
    page.strip_prefix("folder:")
}
fn parts(rest: &str) -> (&str, &str, &str) {
    let mut p = rest.splitn(3, ':');
    (p.next().unwrap_or(""), p.next().unwrap_or(""), p.next().unwrap_or(""))
}
/// a file as lines.rs reads them: every line as it is, none of them changed
fn as_lines(t: &str) -> String {
    let l: Vec<&str> = t.lines().take(LINES).collect();
    let mut s = format!("@@ -1,{0} +1,{0} @@\n", l.len());
    for x in &l {
        s.push(' ');
        s.push_str(x);
        s.push('\n');
    }
    s
}
fn last_lines(t: &str, n: usize) -> String {
    let mut l: Vec<&str> = t.trim_end().lines().rev().take(n).collect();
    l.reverse();
    l.join("\n")
}
fn to_fix(cmd: &str, out: &str) -> String {
    format!("I ran the tests with `{}` and they failed. Find the cause and fix it, without weakening a test.\n\n```\n{}\n```", cmd, last_lines(out, 40))
}

/// what of a chat's folder no other device gets (rule 9): what keeps keys by its name, and what lies in a private folder below it. (its path in there,
/// is it a folder) -> it stays. The terminal is on this PC
pub(crate) fn shut_in(cfg: &Config, home: PathBuf) -> impl Fn(&str, bool) -> bool + '_ {
    let real = crate::rules::real_near(&home);
    move |rel, dir| {
        if crate::termdesk::here() {
            return false;
        }
        let rel = PathBuf::from(crate::os::native(rel));
        let at = home.join(&rel);
        // (a folder is judged by what would lie in it)
        let keys = |r: &Path| crate::egress::secret_place(&if dir { r.join("x") } else { r.to_path_buf() });
        keys(&rel) || crate::rules::real_near(&at).strip_prefix(&real).is_ok_and(keys) || crate::attach::stays(cfg, &at)
    }
}
const STAYS: &str = "This file stays on the PC: it holds keys, or it lies in a folder that stays there.";

impl Shared {
    pub(crate) fn place_shut(&self, sid: &str) -> impl Fn(&str, bool) -> bool + '_ {
        shut_in(&self.cfg, self.row_of(sid).map(|r| PathBuf::from(str_of(&r, "cwd"))).unwrap_or_default())
    }
    pub(crate) fn set_place(self: &Arc<Self>, rest: &str) -> Result<Value, String> {
        let (sid, what, rel) = parts(rest);
        self.back_may(sid)?;
        match what {
            "" => self.place_main(sid),
            "files" => self.place_files(sid, rel),
            "file" => {
                if self.place_shut(sid)(rel, false) {
                    return Err(STAYS.into());
                }
                let v = self.chat_file(sid, rel)?;
                let l = match v["text"].as_str() {
                    Some(t) if !t.is_empty() => {
                        let mut l = vec![note("Tap a line to say something about it. It goes to the chat as a message."), json!({"k": "diff", "key": "say", "path": rel, "diff": as_lines(t)})];
                        if t.lines().count() > LINES {
                            l.push(note(format!("These are the first {} lines.", LINES)));
                        }
                        l
                    }
                    Some(_) => vec![note("This file is empty.")],
                    None => vec![note(str_of(&v, "why"))],
                };
                Ok(json!({"title": rel, "items": l}))
            }
            _ => Err("This PC has no such page.".into()),
        }
    }
    fn place_files(&self, sid: &str, rel: &str) -> Result<Value, String> {
        let shut = self.place_shut(sid);
        if !rel.is_empty() && shut(rel, true) {
            return Err("This folder stays on the PC.".into());
        }
        let v = self.chat_files(sid, rel)?;
        let l = v["list"].as_array().cloned().unwrap_or_default();
        let mut out: Vec<Value> = l.iter().filter_map(|e| {
            let (n, dir) = (str_of(e, "name"), e["dir"] == json!(true));
            let to = if rel.is_empty() { n.to_string() } else { format!("{}/{}", rel, n) };
            (!shut(&to, dir)).then(|| go(&format!("folder:{}:{}:{}", sid, if dir { "files" } else { "file" }, to), n, if dir { "folder" } else { "" }))
        }).collect();
        let kept = l.len() - out.len();
        if l.is_empty() {
            out.push(note("This folder is empty."));
        }
        if kept > 0 {
            out.push(note(format!("{} not shown here: {} on the PC.", kept, if kept == 1 { "it stays" } else { "they stay" })));
        }
        if let Some(n) = v["more"].as_u64().filter(|n| *n > 0) {
            out.push(note(format!("and {} more", n)));
        }
        Ok(json!({"title": if rel.is_empty() { "Files" } else { rel }, "items": out}))
    }
    fn place_main(self: &Arc<Self>, sid: &str) -> Result<Value, String> {
        let v = self.chat_place(sid)?;
        // (where it lies on this PC is for this PC's own terminal)
        let mut l = vec![line(str_of(&v, "name"), "", if crate::termdesk::here() { str_of(&v, "home") } else { "" })];
        let shared = v["shared"] == json!(true);
        if let Some(t) = v["lost"].as_str() {
            l.push(warn(t));
            if v["copy"].is_object() {
                l.push(act("keep", "Keep the copy"));
            } else if crate::termdesk::here() {
                l.push(words("move", "To another folder", "The model still knows what was said.", "", 400, 1));
            } else {
                l.push(note("Moving it to another folder is done at the PC."));
            }
            return Ok(json!({"title": "Folder", "items": l}));
        }
        if shared {
            l.push(note("All chats without a folder share this one. In a folder of your own you can use git, tests and a separate copy."));
        } else {
            let c = &v["copy"];
            if c.is_object() {
                l.push(head("Works in a separate copy"));
                l.push(note(format!("Changes stay on the branch {} until you bring them over.", str_of(c, "branch"))));
                l.push(act("bring", "Bring changes over"));
                l.push(sure("end", "End the copy"));
            } else if v["locked"] != json!(true) && v["git"]["commits"].as_array().is_some_and(|x| !x.is_empty()) {
                l.push(head("Separate copy"));
                l.push(note("This chat can work in its own copy of the folder. Yours stays unchanged until you bring the changes over."));
                l.push(act("copy", "Work in a copy"));
            }
            self.place_git_items(sid, &v["git"], c.is_object(), &mut l);
            self.place_pull_items(&v["pull"], &mut l);
            let t = &v["tests"];
            l.push(head("Tests"));
            l.push(words("cmd", "Test command", "The command that runs the tests, like npm test", t["cmd"].as_str().or(t["guess"].as_str()).unwrap_or(""), 400, 1));
            let last = &t["last"];
            if last["running"] == json!(true) {
                l.push(note("The tests are running."));
            } else {
                l.push(act("test", "Run the tests"));
                if last.is_object() {
                    let pass = last["pass"] == json!(true);
                    let how = if last["timedOut"] == json!(true) { "Stopped after 10 minutes" } else if pass { "Passed" } else { "Failed" };
                    l.push(line(how, format!("{:.1} s", last["ms"].as_f64().unwrap_or(0.0) / 1000.0), if pass { String::new() } else { last_lines(str_of(last, "output"), 12) }));
                    if !pass {
                        l.push(act("fix", "Ask the model to fix it"));
                    }
                }
            }
        }
        l.push(head("Files"));
        l.push(go(&format!("folder:{}:files:", sid), "Show files", ""));
        let r = v["rules"].as_array().cloned().unwrap_or_default();
        if !r.is_empty() {
            l.push(head("Always allowed in this folder"));
            l.extend(r.iter().map(|x| json!({"k": "line", "t": x["label"], "act": {"key": format!("rule:{}", str_of(x, "id")), "t": "Remove"}})));
        }
        if !v["copy"].is_object() {
            l.push(head("Move this chat"));
            if crate::termdesk::here() {
                l.push(words("move", "To another folder", "The model still knows what was said.", "", 400, 1));
            } else {
                l.push(note("Moving it to another folder is done at the PC."));
            }
            if !shared {
                match v["project"]["name"].as_str() {
                    Some(p) => l.push(sure("project", &format!("Move into the project \"{}\"", p))),
                    None => {
                        l.push(note("As a project, this folder gets an architect and a team. This chat becomes the architect's."));
                        l.push(sure("project", "Make this a project"));
                    }
                }
            }
        }
        // (while its tests run the device asks again: how they went comes by itself)
        Ok(json!({"title": "Folder", "items": l, "live": v["tests"]["last"]["running"] == json!(true)}))
    }
    /// this chat's pull request (chatpull.rs)
    fn place_pull_items(&self, v: &Value, l: &mut Vec<Value>) {
        if !v.is_object() {
            return;
        }
        let (p, host) = (&v["p"], str_of(v, "host"));
        l.push(head("Pull request"));
        if !crate::pulls::is_open(p) {
            if let Some(n) = p["number"].as_u64() {
                l.push(note(&format!("The last one, #{}, is {}.", n, str_of(p, "state"))));
            }
            match v["why"].as_str() {
                Some(w) => l.push(note(w)),
                None => {
                    l.push(note("Your commits that are not on the main branch there yet go up on a branch of their own."));
                    l.push(act("pr:open", "Open a pull request"));
                }
            }
            return;
        }
        let name = p["number"].as_u64().map(|n| format!("#{} ", n)).unwrap_or_default();
        l.push(card(vec![line(&format!("{}{}", name, str_of(p, "title")), &crate::pullfix::stands(p), "")]));
        for t in v["lines"].as_array().into_iter().flatten().filter_map(|t| t.as_str()) {
            l.push(note(t));
        }
        if v["merge"] == json!(true) {
            l.push(sure("pr:merge", &format!("Merge it into {}", str_of(p, "base"))));
        }
        if v["repair"] == json!(true) {
            l.push(act("pr:fix", "Have it repaired"));
        }
        if v["undo"] == json!(true) {
            l.push(act("pr:undo", "Take the unfinished repair back"));
        }
        l.push(act("pr:look", &format!("Ask {} how it stands", host)));
        if p["number"].is_u64() {
            l.push(sw("pr:auto:fix", "Repair it by itself", "The model is told when a check fails, a reviewer asks for changes, or it no longer fits, and its repair is added.", p["auto"]["fix"] == json!(true)));
            l.push(sw("pr:auto:merge", "Merge it by itself", "It is merged once its checks pass, it fits and nobody wrote anything on it.", p["auto"]["merge"] == json!(true)));
        }
    }
    fn place_git_items(&self, sid: &str, g: &Value, copy: bool, l: &mut Vec<Value>) {
        if g["isRepo"] != json!(true) {
            l.push(head("Git"));
            l.push(note(crate::place::no_git(g)));
            return;
        }
        l.push(head(&format!("Git, branch {}", g["branch"].as_str().unwrap_or("?"))));
        let n = g["changed"].as_u64().unwrap_or(0) as usize;
        if n == 0 {
            l.push(note("Everything is committed."));
        } else {
            let shut = self.place_shut(sid);
            let mut c: Vec<Value> = g["changedFiles"].as_array().into_iter().flatten().filter(|f| !shut(str_of(f, "path"), false)).take(SHOWN).map(|f| {
                line(str_of(f, "path"), match str_of(f, "status").trim().chars().next() { Some('?' | 'A') => "new", Some('D') => "deleted", Some('U') => "conflict", _ => "changed" }, "")
            }).collect();
            if n > c.len() {
                c.push(line(&if c.is_empty() { format!("{} changed, not shown here", n) } else { format!("and {} more", n - c.len()) }, "", ""));
            }
            l.push(card(c));
        }
        // (a copy commits by itself, and its work goes over with a button of its own)
        if copy {
            return;
        }
        if n > 0 {
            l.push(words("commit", "Commit", "Write what changed. That saves all changed files as a commit.", "", 400, 1));
        }
        if g["remote"] == json!(true) {
            if let Some(q) = g["pushAsk"].as_str() {
                l.push(warn(q));
                l.push(sure("push!", "Push anyway"));
            } else {
                l.push(act("push", "Push"));
            }
            if g["upstream"].is_string() {
                l.push(act("pull", "Pull"));
            }
        }
    }
    pub(crate) fn set_place_do(self: &Arc<Self>, rest: &str, key: &str, v: &Value) -> Result<Value, String> {
        let (sid, what, rel) = parts(rest);
        self.back_may(sid)?;
        let text = v.as_str().unwrap_or("").trim();
        if what == "file" && key.starts_with("say:") {
            if text.is_empty() {
                return Err("Write something about the line first.".into());
            }
            if self.place_shut(sid)(rel, false) {
                return Err(STAYS.into());
            }
            let f = self.chat_file(sid, rel)?;
            let r = f["text"].as_str().and_then(|t| crate::lines::find(&as_lines(t), key)).ok_or("That line is not there any more. Open the file again.")?;
            self.chat_send(sid, &crate::points::comments(&[(rel.to_string(), r.no, r.text, text.to_string())]), &[])?;
            return Ok(json!({"say": "Sent to the chat."}));
        }
        let say = |t: &str| Ok(json!({"say": t}));
        match key {
            "commit" => {
                self.chat_commit(sid, text)?;
                say("Committed.")
            }
            "push" | "push!" => {
                let r = self.chat_push(sid, key == "push!")?;
                if r["ask"].is_string() { Ok(json!({})) } else { say("Pushed.") }
            }
            "pull" => {
                self.chat_pull(sid)?;
                say("The folder is up to date.")
            }
            "pr:open" => {
                let r = self.chat_pull_open(sid, false)?;
                if r["ask"].is_string() { Err(format!("{} Look at it at the PC.", str_of(&r, "ask"))) } else if r["pull"]["number"].is_u64() { say("The pull request is open.") } else { say("The branch is pushed. Open the pull request at the PC.") }
            }
            "pr:merge" => Ok(json!({"say": self.chat_pull_merge(sid, false, now_ms())?["say"]})),
            "pr:fix" => {
                self.chat_pull_fix(sid, false)?;
                say("The model is told what is wrong.")
            }
            // (edits of the person's own would go along: asked with the number of files, as at the PC)
            "pr:undo" | "pr:undo!" => {
                let r = self.chat_pull_undo(sid, key == "pr:undo!")?;
                match r["ask"].as_str() {
                    Some(q) => Ok(json!({"ask": q, "op": "set_do", "again": {"page": format!("folder:{}", sid), "pid": "", "key": "pr:undo!", "value": Value::Null}, "button": "Take it all back"})),
                    None => say("The folder is as it was at the last commit."),
                }
            }
            "pr:look" => {
                self.chat_pull_look(sid)?;
                Ok(json!({}))
            }
            "pr:auto:fix" | "pr:auto:merge" => {
                self.chat_pull_set(sid, &key[8..], v == &json!(true))?;
                Ok(json!({}))
            }
            // (kept as it is typed; Run runs it, and it may take minutes: the page says so meanwhile)
            "cmd" => {
                self.chat_test_cmd(sid, text)?;
                Ok(json!({}))
            }
            "test" => {
                let t = self.chat_place(sid)?["tests"].clone();
                let cmd = t["cmd"].as_str().or(t["guess"].as_str()).unwrap_or("").to_string();
                if cmd.trim().is_empty() {
                    return Err("Write the command that runs the tests first.".into());
                }
                let (me, id) = (self.clone(), sid.to_string());
                std::thread::spawn(move || _ = me.chat_test(&id, &cmd));
                std::thread::sleep(std::time::Duration::from_millis(900));
                Ok(json!({}))
            }
            "fix" => {
                let t = self.chat_place(sid)?["tests"]["last"].clone();
                Ok(json!({"say": "It is in the message box.", "sid": sid, "draft": to_fix(str_of(&t, "cmd"), str_of(&t, "output"))}))
            }
            "copy" => {
                self.chat_copy(sid)?;
                say("This chat now works in its own copy.")
            }
            "keep" => {
                self.chat_copy_keep(sid)?;
                say("The copy is a folder of its own now.")
            }
            "bring" => {
                let n = self.chat_copy_bring(sid)?["files"].as_array().map_or(0, |l| l.len());
                say(&if n == 1 { "1 file was copied into your folder.".to_string() } else { format!("{} files were copied into your folder.", n) })
            }
            "end" | "end!" => {
                let r = self.chat_copy_end(sid, key == "end!")?;
                match r["ask"].as_str() {
                    Some(q) => Ok(json!({"ask": q, "op": "set_do", "again": {"page": format!("folder:{}", sid), "pid": "", "key": "end!", "value": Value::Null}, "button": "End it and lose them"})),
                    None => say("The copy is gone. This chat works in your folder again."),
                }
            }
            // (a place on this PC is named only by somebody who sits at it)
            "move" if crate::termdesk::here() => {
                self.chat_move(sid, text)?;
                say("Moved.")
            }
            "project" => {
                let r = self.chat_project(sid, "")?;
                Ok(json!({"say": format!("The project \"{}\" is made.", one_line(str_of(&r, "name"), 60)), "sid": sid}))
            }
            k if k.starts_with("rule:") => {
                self.chat_rule_remove(&k[5..])?;
                say("Removed. It asks again.")
            }
            _ => Err("This page has no such button.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_file_is_read_line_by_line_and_the_page_names_its_parts() {
        assert_eq!(parts("s-1"), ("s-1", "", ""));
        assert_eq!(parts("s-1:files:"), ("s-1", "files", ""));
        assert_eq!(parts("s-1:file:a/b: c.txt"), ("s-1", "file", "a/b: c.txt"));
        let d = as_lines("one\n\ntwo\n");
        assert_eq!(d, "@@ -1,3 +1,3 @@\n one\n \n two\n");
        assert_eq!(last_lines("a\nb\nc\n", 2), "b\nc");
    }
    /// what keeps keys, and what lies in a private folder below the chat's, is neither shown nor named to another device
    #[test]
    fn a_phone_gets_no_keys_and_nothing_private_out_of_a_chats_folder() {
        let (base, be) = crate::core::of_test(&["work/kept"]);
        let work = base.join("work");
        std::fs::create_dir_all(work.join("keys")).unwrap();
        for f in ["notes.txt", ".env", "server.pem", "keys/a.txt", "kept/plan.txt"] {
            std::fs::write(work.join(f), "TOKEN=1234").unwrap();
        }
        let sid = crate::core::chat_of_test(&be, &work, &["Hello"]);
        let shut = be.place_shut(&sid);
        for (f, dir) in [(".env", false), ("server.pem", false), ("keys", true), ("keys/a.txt", false), ("kept", true), ("kept/plan.txt", false), ("KEPT/plan.txt", false)] {
            assert!(shut(f, dir), "{}", f);
        }
        assert!(!shut("notes.txt", false) && !shut("src", true));
        let l = be.place_files(&sid, "").unwrap()["items"].to_string();
        assert!(l.contains("notes.txt") && l.contains("4 not shown here") && ["env", "pem", "keys", "kept"].iter().all(|w| !l.contains(w)), "{}", l);
        assert!(be.place_files(&sid, "kept").is_err());
        for (f, may) in [("notes.txt", true), (".env", false), ("server.pem", false)] {
            assert_eq!(be.set_place(&format!("{}:file:{}", sid, f)).is_ok(), may && !be.forced_local(&work), "{}", f);
            assert!(may || be.set_place_do(&format!("{}:file:{}", sid, f), "say:1", &json!("what is it?")).is_err());
        }
        let at = |away: bool| be.short_names(Some(&sid), None, None, '@', "", away).iter().map(|x| str_of(x, "t").to_string()).collect::<Vec<_>>().join(" ");
        assert!(["env", "pem", "keys", "kept"].iter().all(|w| !at(true).contains(w)), "{}", at(true));
        let _ = std::fs::remove_dir_all(base);
    }
}
