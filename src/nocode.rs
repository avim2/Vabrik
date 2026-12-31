// "I don't write code" (29 Dec 2026, from the owner's friend: "getting new people in ... normal people can attempt to make things in here
// with no understanding of programming. Just an understanding of project management"). One switch, off at first, the owner's own press; a
// chat may have it for itself (/nocode).
//
// On does:
//   the model    is told to ask what the thing is for, never how it is made, to try its work itself, and to talk of what can be seen
//   cards        say in everyday words what would happen; the command lies behind "Show the command" (android/src/plain.rs)
//   an answer    that changed files ends in "Saved", with "Open it" and "Go back"; code in answers is folded
//   permissions  one mode in place of Manual, Edits and Auto: "Works by itself" (alone.rs). It asks nothing that needs knowledge of
//                programming. Auto+ stays the owner's own choice
//   a project    begins with one question; Vabrik makes the folder and the team, and finished work goes into the folder by itself
//
// Everything else holds as it did (SECURITY.md, rule 37): it opens no folder, sends nothing to a company the project may not use, and
// merges nothing on a repository host.
use crate::core::{LiveKind, Shared};
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// what the model of such a chat is told
const TOLD: &str = "The user does not write code. They know what they want, not how it is made: the how is yours to decide.
- Before you make something new, find out what it is for, who uses it and what it should look like or do. Ask with ask_owner, one short question at a time with answers to pick, three questions at most. Then begin. Never ask about languages, frameworks, files, databases or settings: take the simplest way that does the job and works on this PC without installing anything, if there is one.
- Write about what can be seen and done with it. No code, commands, file names or paths in your answers unless they ask for them. Where a technical word cannot be left out, say in a few words what it means.
- Never ask them to run, edit, install or test anything: do it yourself with your tools. What only they can do, such as signing in somewhere or paying, you explain click by click.
- Try your work before you call it done: open the page, run the program, look at the result. Say honestly what you could not try.
- When something fails, leave out the error's text. Say in one sentence what does not work yet and what you do about it.
- End with how to open or use what you made, and with one idea for what could come next.";
/// ... where it works by itself (alone.rs)
const ALONE: &str = "- Vabrik lets you work freely in the project's folder, and stops what goes beyond it without asking the user: other folders, Windows, other programs. So keep the tools you need inside the folder, as versions that need no installing. Asked about are only putting something online, sending, signing in, installing for the whole PC and deleting what cannot be brought back: give each of these a command of its own.";
/// ... and what is added for the architect of a project
const LEADS: &str = "- Your roles do the building, and what you write to them may be as technical as it needs to be. Have finished work looked at by the checking role, then sign it off yourself: Vabrik puts signed-off work into the project's folder by itself, so do not ask the user to apply or approve anything.";

const ROLES: [(&str, &str, &str); 2] = [
    ("builder", "run", "builds what the architect describes, runs it and looks at the result itself before it reports"),
    ("checker", "read", "looks at finished work with fresh eyes, as the person who will use it; ends with VERDICT: APPROVE or VERDICT: REJECT and why"),
];

/// "I want to make a website for my bakery" -> "Website for my bakery"
pub fn name_of(want: &str) -> String {
    let t = want.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let t = t.split(['.', '!', '?', ';']).next().unwrap_or("").trim();
    let mut w: Vec<&str> = t.split_whitespace().collect();
    // (the words people begin a wish with; the thing itself comes after them)
    const FRONT: [&str; 32] = ["hi", "hello", "hey", "please", "can", "could", "you", "i", "i'd", "we", "want", "would", "like", "need", "to", "make", "build", "create", "write", "have", "me", "us", "a", "an", "the", "some", "help", "with", "just", "for", "my", "new"];
    while w.len() > 1 && FRONT.contains(&w[0].trim_end_matches(',').to_lowercase().as_str()) {
        w.remove(0);
    }
    let mut out = String::new();
    for x in w.into_iter().take(6) {
        if !out.is_empty() && out.chars().count() + x.chars().count() > 38 {
            break;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(x);
    }
    let out = one_line(out.trim_end_matches([',', ':', '-', ' ']), 40);
    let mut c = out.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
/// the one file among those that changed that a person wants to look at: a page, else a document, a picture or a sound. When only what
/// belongs to a page changed (its look, a picture on it), the page itself. As a path below `folder`
pub fn to_open(folder: &Path, changed: &[String]) -> Option<String> {
    let of = |p: &str| p.rsplit('/').next().unwrap_or(p).rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
    let there = |p: &str| folder.join(p).is_file();
    let l: Vec<String> = changed.iter().map(|p| p.replace('\\', "/")).filter(|p| there(p) && !p.split('/').any(|s| s.starts_with('.'))).collect();
    let deep = |p: &String| (p.matches('/').count(), p.len());
    let is = |p: &str, l: &[&str]| l.contains(&of(p).as_str());
    let index = |p: &str| p.to_lowercase().ends_with("index.html") || p.to_lowercase().ends_with("index.htm");
    let best = |f: &dyn Fn(&str) -> bool| l.iter().filter(|p| f(p)).min_by_key(|p| deep(p)).cloned();
    if let Some(p) = best(&index) {
        return Some(p);
    }
    // (a page's parts: the page beside them, or above)
    if l.iter().any(|p| is(p, &["css", "js", "mjs", "html", "htm"])) {
        let mut at: Vec<&str> = l.iter().filter(|p| is(p, &["css", "js", "mjs", "html", "htm"])).map(|p| p.rsplit_once('/').map_or("", |x| x.0)).collect();
        at.push("");
        for d in at {
            let mut d = d.to_string();
            loop {
                let p = if d.is_empty() { "index.html".to_string() } else { format!("{}/index.html", d) };
                if there(&p) {
                    return Some(p);
                }
                match d.rsplit_once('/') {
                    Some((up, _)) => d = up.to_string(),
                    None if !d.is_empty() => d.clear(),
                    None => break,
                }
            }
        }
    }
    best(&|p| is(p, &["html", "htm"]))
        .or_else(|| best(&|p| is(p, &["docx", "pdf", "pptx", "xlsx", "odt", "ods", "odp", "rtf"])))
        .or_else(|| best(&|p| is(p, &["png", "jpg", "jpeg", "gif", "webp", "svg", "mp4", "webm", "mp3", "wav", "csv", "txt", "md"])))
}

impl Shared {
    /// is it on where a chat says nothing of its own?
    pub fn nocode_all(&self) -> bool {
        crate::toolbox::mind::nocode(&self.cfg)
    }
    /// does the owner of this chat want it so?
    pub fn nocode_of(&self, sid: &str) -> bool {
        let own = self.lock().index["chats"][sid]["nocode"].as_bool();
        own.unwrap_or_else(|| self.nocode_all())
    }
    /// the same for a chat that is open, or a role's: a role belongs to the chat that sent it out
    pub(crate) fn nocode_in(&self, index: &Value, kind: &LiveKind, sid: Option<&str>) -> bool {
        let id = match kind {
            LiveKind::Sub { parent, .. } | LiveKind::Disp { parent, .. } => parent.as_str(),
            _ => sid.unwrap_or(""),
        };
        index["chats"][id]["nocode"].as_bool().unwrap_or_else(|| self.nocode_all())
    }
    /// for one chat; what it says is what holds everywhere: then the chat has nothing of its own
    pub fn nocode_chat(&self, sid: &str, on: bool) {
        let all = self.nocode_all();
        self.chat_put(sid, |r| r["nocode"] = if on == all { Value::Null } else { json!(on) });
        self.emit_sessions_now();
    }
    /// the words that go with the rest of what a chat's model is told (toolbox/way.rs): "" unless it is on. Only for the one the owner
    /// talks with: a role gets its work from the architect, and that may be as technical as it needs to be
    pub(crate) fn nocode_told(&self, sid: &str, kind: Option<&LiveKind>) -> String {
        if !self.nocode_of(sid) {
            return String::new();
        }
        let itself = kind.is_some() && self.freedom_of(&self.lock(), kind, sid) == Freedom::Alone;
        let more = if itself { format!("\n{}", ALONE) } else { String::new() };
        match kind {
            Some(LiveKind::Orch { .. }) => format!("{}{}\n{}", TOLD, more, LEADS),
            Some(LiveKind::Plain) => format!("{}{}", TOLD, more),
            _ => String::new(),
        }
    }
    /// how much a new chat may do by itself. Never Auto+, which only the owner's press gives
    pub fn freedom_new(&self) -> Freedom {
        let all = self.freedom_all();
        if self.nocode_all() { all.max(Freedom::Alone) } else { all }
    }
    /// a new, empty folder of the workspace with git in it and a first commit, so that a team's writers can work on branches from the start
    pub(crate) fn fresh_folder(&self, name: &str) -> Result<PathBuf, String> {
        // (a name, never a place)
        let leaf: String = crate::attach::clean_name(name).trim_matches(['.', ' ']).to_string();
        if leaf.is_empty() || !name.chars().any(char::is_alphanumeric) {
            return Err("Give the project a name.".into());
        }
        let ws = self.cfg.workspace.clone();
        let dir = (1..100).map(|i| ws.join(if i == 1 { leaf.clone() } else { format!("{} {}", leaf, i) })).find(|d| !d.exists()).ok_or("There are too many folders with this name.")?;
        if dir.parent() != Some(ws.as_path()) {
            return Err("Choose another name.".into());
        }
        std::fs::create_dir_all(&ws).and_then(|_| std::fs::create_dir(&dir)).map_err(|e| format!("The folder could not be made: {}", e))?;
        let git = |a: &[&str]| crate::chain::git(&self.cfg, a, &dir);
        let made = git(&["init", "-q", "-b", "main"]).and_then(|_| git(&["-c", "user.name=Vabrik", "-c", "user.email=vabrik@localhost", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "Start"]));
        if let Err(e) = made {
            // (made a moment ago, by this)
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
        Ok(dir)
    }
    /// the model a new project begins with when none was named. It is asked for a folder of its own beside the other projects, as the new one
    /// gets it: asked for the workspace itself, one project in there that stays on this PC would keep every company out of all new ones
    pub(crate) fn project_first(&self) -> Result<Value, String> {
        Ok(self.chat_first(&self.cfg.workspace.join("a new project, not made yet"))?.0)
    }
    /// a project out of one wish: "What do you want to make?" The folder, the team and the models are Vabrik's choice, all on the model
    /// of the last chat, so its words go to no company that the owner did not choose; and its first chat begins with the wish.
    /// Gives {pid, sid}
    /// `aim`: the architect sets up its team itself, at that cost (autoteam.rs); None: the small team below. `more`: other companies that
    /// the person let in
    pub fn project_wish(self: &Arc<Self>, want: &str, model: Option<&Value>, aim: Option<crate::autoteam::Aim>, more: &[String]) -> Result<Value, String> {
        let want = want.trim();
        if want.chars().filter(|c| c.is_alphanumeric()).count() < 3 {
            return Err("Say in a sentence what you want to make.".into());
        }
        let name = Some(name_of(want)).filter(|n| n.chars().any(char::is_alphanumeric)).unwrap_or("My project".into());
        let m = match model.filter(|m| m.is_object()) {
            Some(m) => m.clone(),
            None => self.project_first()?,
        };
        let p = str_of(&m, "provider").to_string();
        if p == "node" {
            return Err("A model on another PC can take a role in a project's team, but not lead it.".into());
        }
        let dir = self.fresh_folder(&name)?;
        let b = if crate::projects::is_cloud_provider(&p) { json!({"mode": "cloud-ok", "providers": std::iter::once(&p).chain(more.iter().filter(|x| **x != p)).collect::<Vec<_>>()}) } else { json!({"mode": "local-only", "providers": []}) };
        let made = self.project_create(&name, &dir.to_string_lossy(), &m, Some(&b)).and_then(|v| {
            let pid = str_of(&v, "id").to_string();
            let team: Vec<Value> = ROLES.iter().map(|r| json!({"name": r.0, "permission": r.1, "job": r.2, "model": m, "maxCopies": 1, "thinking": v["thinking"]})).collect();
            // (with a model of this PC the small team is there from the start: one model takes all the turns anyway)
            let cloud = crate::projects::is_cloud_provider(&p) && p != crate::service::PROVIDER;
            if aim.is_none() || !cloud {
                self.project_set_roster(&pid, &team)?;
            }
            if let Some(a) = aim.filter(|_| p != crate::service::PROVIDER) {
                self.with_proj(&pid, |r| {
                    for x in r["roster"].as_array_mut().into_iter().flatten() {
                        x["by"] = json!("auto");
                    }
                    Ok(())
                })?;
                self.project_auto(&pid, Some(true), Some(a.word()))?;
            }
            // (only in the folder itself: with a repository host it waits for the owner, as everywhere)
            self.with_proj(&pid, |r| {
                r["pullConf"] = json!({"auto": false, "draft": true, "level": "press", "here": true});
                Ok(())
            })?;
            Ok(pid)
        });
        let pid = match made {
            Ok(p) => p,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&dir);
                return Err(e);
            }
        };
        self.emit_projects();
        let sid = self.chat_new(Some(&pid), None, None, None, None)?;
        if !self.nocode_all() {
            self.nocode_chat(&sid, true);
        }
        self.person_send(&sid, want, &[])?;
        Ok(json!({"pid": pid, "sid": sid}))
    }
    /// work went into the folder of a project by itself: the newest chat with its architect gets it as part of its last answer, with the
    /// line under it and the way back
    pub(crate) fn point_more(self: &Arc<Self>, pid: &str) {
        let l: Vec<String> = self.lock().projects.recs.get(pid).and_then(|r| r["sessions"].as_array()).into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect();
        let last = |s: &String| self.point_marks(s).as_array().and_then(|l| l.last()).and_then(|p| p["at"].as_u64());
        let Some((at, sid)) = l.iter().filter_map(|s| Some((last(s)?, s.clone()))).max() else { return };
        // (a turn that still runs looks at the folder itself when it is over)
        let busy = self.lock().live_by_sid(&sid).is_some_and(|l| l.streaming);
        if busy {
            return;
        }
        self.point_again(&sid, at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wish_gives_its_project_a_name() {
        for (t, want) in [
            ("I want to make a website for my bakery", "Website for my bakery"),
            ("Please build me an app that counts my steps every day and tells me", "App that counts my steps every"),
            ("a snake game", "Snake game"),
            ("Eine Webseite für meinen Garten", "Eine Webseite für meinen Garten"),
            ("Game", "Game"),
            ("a", "A"),
            ("\n\n  invoices. They come by mail", "Invoices"),
            ("", ""),
        ] {
            assert_eq!(name_of(t), want, "{}", t);
        }
    }
    #[test]
    fn what_a_person_wants_to_open() {
        let d = std::env::temp_dir().join(format!("vabrik-open-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        for f in ["index.html", "look/main.css", "shop/index.html", "shop/a/x.js", "notes.md", "plan.docx", ".git/index.html", "tool.py", "other/about.html"] {
            std::fs::create_dir_all(d.join(f).parent().unwrap()).unwrap();
            std::fs::write(d.join(f), "x").unwrap();
        }
        let o = |l: &[&str]| to_open(&d, &l.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        for (l, want) in [
            (&["shop/index.html", "index.html", "tool.py"][..], Some("index.html")),
            (&["look/main.css"], Some("index.html")),
            (&["shop\\a\\x.js"], Some("shop/index.html")),
            (&["tool.py"], None),
            (&["tool.py", "plan.docx", "notes.md"], Some("plan.docx")),
            (&["notes.md"], Some("notes.md")),
            (&["gone.html", ".git/index.html"], None),
            (&[], None),
        ] {
            assert_eq!(o(l).as_deref(), want, "{:?}", l);
        }
        let _ = std::fs::remove_dir_all(&d);
    }
}
