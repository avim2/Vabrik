// "Run in the cloud": a task of a project done by Claude on its maker's computers (claude.ai/code), started and followed from here.
//   What leaves this PC: the words of the task. The project's files come from GitHub, where the person put them before: a run starts only
//   when the folder is exactly what GitHub has. Claude's program would also upload a folder that is not on GitHub: that offer is refused,
//   because such work never comes back into the folder (tried 29 Dec 2026).
//   Who may: a project where the person switched it on, after a warning that names what it ends ("Stays on this PC"). The switch goes off by
//   itself when the project is set back to this PC only. A folder that is locked to this PC never gets it.
//   How: the program begins such a session only in a real terminal, so it gets one without a window (os: Console). It asks there whether the
//   folder is trusted; the answer is yes for this one folder, since the person just pressed "Run in the cloud" for it. Any other question ends it.
//   Nothing of this PC is lent to it: no hooks, no connectors, no commands here.
// What it says there: the program can fetch the whole chat of such a session and write it into a file (`--teleport`, then `/export`); no model
//   is asked for that. It happens in a copy of the project of its own (a git worktree in Vabrik's folder), never in the person's folder, because
//   the program may switch the branch there. The branch it switches to is the one with the work.
// What comes back is a branch on GitHub, fetched with the chat. Once the run has answered, its work gets a copy and a branch of its own here
//   (cloud_piece) and stands beside the workers' work: the same page, the same tests, and nothing reaches the folder before Apply.
// Off is off at once: a start that is on its way ends, looks end, and the copies here go. What already runs there goes on: it can only be
//   ended on claude.ai.
use crate::core::Shared;
use crate::os::Console;
use crate::chain::git;
use crate::projects::one_line;
use crate::pulls::Remote;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// said on the warning, before the first time in a project
pub const WARNS: &str = "This turns off \"Stays on this PC\" for this project";
/// what stands as the role on work that came from there
pub(crate) const ROLE: &str = "Cloud run";
const TASK: usize = 8000;
/// a brief for a worker, with its contract
const BRIEF: usize = 16_000;
const RUNS: usize = 40;
/// a run is looked after by itself for so long; later only when the person presses "Look now"
const DAYS: u64 = 14;
/// a run that has said nothing new for so long, with the last word its own, is through
const RESTS: u64 = 3 * 60_000;
/// so much of a chat is kept here; all of it stands on claude.ai
const KEPT: (usize, usize) = (160, 12_000);
/// is it time to look after this run again? Every minute while it works, seldom once it has answered or gone quiet
pub(crate) fn due(run: &Value, now: u64) -> bool {
    let at = |k: &str| run[k].as_u64().unwrap_or(0);
    let began = at("at").max(run["said"].as_array().and_then(|a| a.last()).and_then(|s| s["at"].as_u64()).unwrap_or(0));
    let (since, quiet) = (now.saturating_sub(at("looked").max(began)), now.saturating_sub(began.max(at("changed"))));
    const MIN: u64 = 60_000;
    if now.saturating_sub(began) > DAYS * 24 * 60 * MIN {
        return false;
    }
    // (one that cannot be fetched, a deleted one say: every 10 minutes at first, then twice as long each time, up to half a day)
    let fails = run["fails"].as_u64().unwrap_or(0);
    let every = match (str_of(run, "state"), run["why"].is_string()) {
        (_, true) if fails > 1 => (10u64 << (fails - 1).min(7)).min(720),
        ("rests", _) if quiet > 6 * 60 * MIN => return false,
        ("rests", _) | (_, true) => 10,
        _ if quiet > 2 * 60 * MIN => 30,
        _ => 1,
    };
    since >= every * MIN
}
static ONE: Mutex<()> = Mutex::new(());
const OFF: &str = "Running in the cloud is off for this project.";

/// does the project allow it, whatever its folder is
fn fits(rec: &Value) -> Result<(), String> {
    if rec["boundary"]["mode"] != json!("cloud-ok") {
        return Err("This project stays on this PC. Under \"Where work may run\" you can allow Claude first.".into());
    }
    if !rec["boundary"]["providers"].as_array().is_some_and(|a| a.contains(&json!("claude"))) {
        return Err("This project does not allow Claude.".into());
    }
    if rec["egressOff"]["claude"] == json!(true) {
        return Err("Claude is switched off for this project.".into());
    }
    Ok(())
}
/// what no longer allows the cloud switches it off for good: turning the other thing on again shows the warning again
pub(crate) fn fitting(rec: &mut Value) {
    if rec["cloud"]["on"] == json!(true) && fits(rec).is_err() {
        rec["cloud"]["on"] = json!(false);
    }
}
/// where a project's work may run. Every place that changes it goes through here
pub(crate) fn bound(rec: &mut Value, boundary: Value) {
    rec["boundary"] = boundary;
    crate::freedom::shut(rec);
    fitting(rec);
}
/// what the program gets around it: its own settings, and no hook that lies in the repository runs when it switches a branch
fn around(cfg: &Config, c: &std::process::Command) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = c.get_envs().filter_map(|(k, v)| Some((k.to_string_lossy().into_owned(), v?.to_string_lossy().into_owned()))).collect();
    let none = cfg.state_dir.join("no-hooks").to_string_lossy().into_owned();
    v.extend([("GIT_CONFIG_COUNT", "1".into()), ("GIT_CONFIG_KEY_0", "core.hooksPath".into()), ("GIT_CONFIG_VALUE_0", none), ("CLAUDE_CODE_ENABLE_PROMPT_SUGGESTION", "false".into())].map(|(k, v): (&str, String)| (k.to_string(), v)));
    v
}
/// it did not begin, or nobody can say whether it did
#[derive(Debug)]
enum Not {
    Begun(String),
    Known(String),
}

/// what stands in that terminal
#[derive(Debug, PartialEq)]
enum Sees {
    Nothing,
    /// "Trust this folder?", and it is the project's
    Trust,
    /// it would upload the folder
    Upload,
    Began { id: String, url: String },
    Asks(String),
}
fn read(screen: &str, dir: &Path) -> Sees {
    let lines: Vec<&str> = screen.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('\u{2500}')).collect();
    let id = |l: &str| l.split_once("https://claude.ai/code/").map(|x| x.1.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect::<String>()).filter(|i| i.starts_with("session_") && i.len() > 12);
    if screen.contains("Created cloud session") {
        // (the address is on the next line, and may still be on its way)
        return lines.iter().find_map(|l| id(l)).map(|i| Sees::Began { url: format!("https://claude.ai/code/{}", i), id: i }).unwrap_or(Sees::Nothing);
    }
    let bare = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<String>().replace('\\', "/").trim_end_matches('/').to_lowercase();
    if screen.contains("Upload this repository") {
        return Sees::Upload;
    }
    if screen.contains("Trust this folder?") {
        // (a long path goes over two lines)
        let after = bare(screen.split("Trust this folder?").nth(1).unwrap_or(""));
        // (a folder that is reached through a link is named by its real place)
        let own = |d: &Path| after.strip_prefix(&bare(&d.to_string_lossy())).is_some_and(|r| r.starts_with("files"));
        return if own(dir) || realpath(dir).is_ok_and(|d| own(&d)) { Sees::Trust } else { Sees::Asks("It asks to trust another folder.".into()) };
    }
    if lines.iter().any(|l| l.starts_with("Error:")) || lines.iter().any(|l| l.contains("enter to confirm") || l.contains("Enter to confirm")) {
        return Sees::Asks(one_line(&lines.join(" "), 400));
    }
    Sees::Nothing
}
/// is this answer the one that Enter takes now?
fn chosen(screen: &str, words: &str) -> bool {
    screen.lines().any(|l| l.trim_start().strip_prefix('\u{276f}').is_some_and(|r| r.trim_start().starts_with(words)))
}
/// does a worker of the team wait for this run right now? (one that was cut off when Vabrik closed does, as long as it goes on)
pub(crate) fn waited_for(rec: &Value, run: &Value) -> bool {
    run["sub"].is_string() && rec["subs"].as_array().is_some_and(|a| a.iter().any(|s| s["id"] == run["sub"] && (crate::projects::at_work(s) || s["status"] == json!("interrupted") && s["resumable"] == json!(true))))
}
/// where the work of a run stands, for its card: (how, why not)
pub fn work_stands<'a>(rec: &'a Value, run: &Value) -> Option<(&'static str, &'a str)> {
    let s = rec["subs"].as_array()?.iter().find(|s| s["id"].is_string() && s["id"] == run["piece"]["sub"])?;
    let it = rec["queue"]["items"].as_array().and_then(|a| a.iter().rev().find(|i| i["sub"] == s["id"]));
    let sent = it.is_some_and(|i| rec["pulls"].as_array().into_iter().flatten().any(|p| p["items"].as_array().is_some_and(|a| a.contains(&i["id"]))));
    Some(match it.map_or("", |i| str_of(i, "state")) {
        _ if s["applied"].is_object() => ("applied", ""),
        _ if s["worktree"]["discarded"] == json!(true) => ("discarded", ""),
        _ if sent => ("sent", ""),
        "queued" | "merging" | "testing" => ("testing", ""),
        "bounced" => ("failed", it.map_or("", |i| str_of(i, "reason"))),
        _ => ("ready", ""),
    })
}
/// a word or two for the list on claude.ai
fn title_of(task: &str) -> String {
    let l = one_line(task, 60);
    if l.is_empty() { "Vabrik".into() } else { l }
}

/// start one and wait until it says that it began
fn begin(cfg: &Config, acc: &str, dir: &Path, task: &str, model: &str, still: &dyn Fn() -> bool) -> Result<(String, String), Not> {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // (it may have waited here, and the person may have switched it off meanwhile)
    if !still() {
        return Err(Not::Begun(format!("{} Nothing was sent.", OFF)));
    }
    let c = crate::claude::cli_command(cfg, acc);
    let title = title_of(task);
    let mut args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    args.extend(["--setting-sources", "user", "--strict-mcp-config", "--no-chrome", "--name", &title].map(String::from));
    if !model.is_empty() {
        args.extend(["--model".into(), model.to_string()]);
    }
    // (a task that begins with a dash would be read as a switch)
    args.extend(["--cloud".into(), format!("{}{}", if task.starts_with('-') { "Task: " } else { "" }, task)]);
    let vars = around(cfg, &c);
    let words: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let t = Console::only(Path::new(c.get_program()), &words, dir, vars, 150, 50).ok_or(Not::Begun("Claude's program did not start.".into()))?;
    let end = Instant::now() + Duration::from_secs(120);
    let mut trusted = false;
    loop {
        let now = t.text();
        let over = t.code(100);
        match read(&if over.is_some() { std::thread::sleep(Duration::from_millis(300)); t.text() } else { now.clone() }, dir) {
            Sees::Began { id, url } => return Ok((id, url)),
            Sees::Upload => return Err(Not::Begun("Claude is not connected to this repository on GitHub. It offered to upload the folder instead, and Vabrik refused: that work would not come back. Connect GitHub on claude.ai/code first, then try again.".into())),
            Sees::Trust if !trusted => {
                trust(&t).map_err(Not::Begun)?;
                trusted = true;
            }
            Sees::Asks(what) => return Err(Not::Begun(format!("Claude's program says: {}", what))),
            _ if over.is_some() => return Err(Not::Begun(format!("Claude's program ended without starting one. {}", one_line(&now, 300)).trim().to_string())),
            _ => {}
        }
        if !still() {
            return Err(Not::Known("It was switched off while it was starting. Look on claude.ai/code whether it still began.".into()));
        }
        if Instant::now() > end {
            return Err(Not::Known("Claude's program did not say within two minutes that it began. Look on claude.ai/code whether it did.".into()));
        }
    }
}

/// one thing said or done there
#[derive(Debug, PartialEq, Clone)]
pub struct Said {
    /// you | claude | did
    pub who: &'static str,
    pub text: String,
}
/// lines that were broken at the edge of the page, put together again; others stay lines of their own
fn unbroken(l: &[&str], wide: usize) -> String {
    let mut o = String::new();
    for (i, x) in l.iter().enumerate() {
        let x = x.trim_end();
        if i > 0 {
            let first = x.trim_start().split(' ').next().unwrap_or("").chars().count();
            let before = l[i - 1].trim_end().chars().count();
            // (it did not fit any more: the word behind it would have gone over the edge)
            let list = x.trim_start().starts_with(['-', '*', '|', '#', '`']) || x.trim_start().split_once(". ").is_some_and(|n| n.0.parse::<u32>().is_ok());
            o.push(if !x.trim().is_empty() && before > 0 && before + 1 + first > wide && !list { ' ' } else { '\n' });
        }
        o.push_str(if i > 0 && o.ends_with(' ') { x.trim_start() } else { x.strip_prefix("  ").unwrap_or(x) });
    }
    o.trim().to_string()
}
/// the chat out of the file the program writes: what the person said, what Claude said, and in one line what it did
fn chat_of(file: &str) -> Vec<Said> {
    let mut out: Vec<(&'static str, Vec<&str>)> = vec![];
    let mut note = false;
    for l in file.lines() {
        if l.starts_with("\u{2237} ") {
            break;
        }
        if let Some(r) = l.strip_prefix("\u{276f} ") {
            out.push(("you", vec![r]));
            note = false;
        } else if let Some(r) = l.strip_prefix("\u{25cf} ") {
            let tool = r.split_once('(').is_some_and(|(n, _)| !n.is_empty() && n.len() < 40 && n.starts_with(|c: char| c.is_ascii_uppercase()) && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
            out.push((if tool { "did" } else { "claude" }, vec![r]));
            note = false;
        } else if l.trim_start().starts_with('\u{23bf}') {
            // (what a command printed, and the program's own remarks behind a message)
            note = true;
        } else if l.trim().is_empty() {
            if !note && let Some(x) = out.last_mut() {
                x.1.push("");
            }
        } else if l.starts_with("  ") {
            // (behind an empty line the program tells what it did, in one line)
            let own = out.last().is_some_and(|x| x.0 == "you" && x.1.last() == Some(&"")) || note && !l.starts_with("   ");
            if own {
                out.push(("did", vec![l.trim().trim_end_matches("(ctrl+o to expand)")]));
                note = false;
            } else if !note && let Some(x) = out.last_mut() {
                x.1.push(l);
            }
        }
    }
    let wide = file.lines().map(|l| l.chars().count()).max().unwrap_or(80).clamp(40, 200);
    out.into_iter().map(|(who, l)| Said { who, text: if who == "did" { one_line(&unbroken(&l, wide), 200) } else { unbroken(&l, wide) } }).filter(|s| !s.text.is_empty()).collect()
}
/// a notice of the program's own lies over its prompt, with a list in which Enter would choose for the person (seen on 29 Dec 2026: "Autocompact
/// now defaults to 400k tokens"). What stands in the chat itself is above that line and does not count
fn notice(screen: &str) -> bool {
    screen.rsplit("Session resumed").next().is_some_and(|l| l.lines().any(|l| l.trim_start().to_lowercase().starts_with("enter to confirm")))
}
/// fetch the chat of a run into `room`, a copy of the project of its own
fn fetch(cfg: &Config, acc: &str, room: &Path, id: &str, still: &dyn Fn() -> bool) -> Result<String, String> {
    let c = crate::claude::cli_command(cfg, acc);
    let mut args: Vec<String> = c.get_args().map(|a| a.to_string_lossy().into_owned()).collect();
    args.extend(["--setting-sources", "user", "--strict-mcp-config", "--no-chrome", "--teleport", id].map(String::from));
    let vars = around(cfg, &c);
    let words: Vec<&str> = args.iter().map(|a| a.as_str()).collect();
    let name = format!("vabrik-chat-{}.txt", rand_hex(6));
    let file = room.join(&name);
    let t = Console::only(Path::new(c.get_program()), &words, room, vars, 150, 60).ok_or("Claude's program did not start.")?;
    let end = Instant::now() + Duration::from_secs(90);
    let (mut trusted, mut typed, mut asked, mut closed) = (false, false, false, 0);
    let r = loop {
        let over = t.code(150).is_some();
        let now = t.text();
        if asked {
            // (written at once and closed; what is there twice the same is whole)
            if let Ok(a) = std::fs::read_to_string(&file) && !a.is_empty() {
                std::thread::sleep(Duration::from_millis(200));
                if std::fs::read_to_string(&file).is_ok_and(|b| b == a) {
                    break Ok(a);
                }
            }
        } else if now.contains("Session resumed") && notice(&now) {
            // (closed, never answered: what it asks is the person's to choose)
            if closed == 5 {
                break Err("The chat could not be fetched: Claude's program asks something first. Open it once in a terminal.".into());
            }
            closed += 1;
            t.keys("\x1b");
            t.until(3000, |s| !notice(s));
        } else if now.contains("Session resumed") && !typed {
            t.keys(&format!("/export {}", name));
            // (Enter only when the line stands there: anything else would be a message to the model)
            if !t.until(4000, |s| s.contains(&format!("/export {}", name))) {
                break Err("The chat could not be fetched: Claude's program did not take the command.".into());
            }
            // (and only at the next look: a notice may have come up meanwhile, and it would take the Enter)
            std::thread::sleep(Duration::from_millis(500));
            typed = true;
        } else if now.contains("Session resumed") {
            t.keys("\r");
            asked = true;
        } else if !now.contains("Claude Code v") {
            // (once its page is up, what stands there is the chat, and words in a chat are no questions)
            match read(&now, room) {
                Sees::Trust if !trusted => {
                    trust(&t)?;
                    trusted = true;
                }
                Sees::Asks(what) => break Err(format!("Claude's program says: {}", what)),
                _ => {}
            }
        }
        if !still() {
            break Err(OFF.into());
        }
        if over {
            break Err(format!("The chat could not be fetched. {}", one_line(&now, 300)).trim().to_string());
        }
        if Instant::now() > end {
            break Err("The chat could not be fetched in time. Open it on claude.ai.".into());
        }
    };
    drop(t);
    let _ = std::fs::remove_file(&file);
    r
}
/// "Yes, I trust this folder": what Enter takes is read, not guessed
fn trust(t: &Console) -> Result<(), String> {
    for _ in 0..4 {
        if chosen(&t.text(), "Yes, I trust") {
            break;
        }
        t.keys("\x1b[B");
        std::thread::sleep(Duration::from_millis(250));
    }
    if !chosen(&t.text(), "Yes, I trust") {
        return Err("Claude's program asks something Vabrik does not know. Nothing was started.".into());
    }
    t.keys("\r");
    t.until(5000, |s| !s.contains("Trust this folder?"));
    Ok(())
}

impl Shared {
    /// may this project's work go there, and if not: why
    pub(crate) fn cloud_may(&self, rec: &Value) -> Result<(), String> {
        let dir = PathBuf::from(str_of(rec, "folder"));
        if self.forced_local(&dir) {
            return Err("This folder is locked to this PC, so nothing of it runs in the cloud.".into());
        }
        fits(rec)
    }
    /// is it still on for this project? Asked again and again while a program works for it
    fn cloud_still(self: &Arc<Self>, pid: &str) -> impl Fn() -> bool + use<> {
        let (me, pid) = (self.clone(), pid.to_string());
        move || {
            let rec = me.lock().projects.recs.get(&pid).cloned();
            !me.quitting.load(std::sync::atomic::Ordering::SeqCst) && rec.is_some_and(|r| me.cloud_on(&r))
        }
    }
    /// the copies here in which chats were fetched, except those of the runs in `keep`. Nothing of the person's lies in them
    fn cloud_tidy(&self, pid: &str, dir: &Path, keep: &[Value]) {
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        for e in std::fs::read_dir(self.cfg.state_dir.join("worktrees").join(pid)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_prefix("cloud-session_").map(|i| format!("session_{}", i)) else { continue };
            if !keep.iter().any(|r| r["id"] == json!(id)) {
                let _ = git(&self.cfg, &["worktree", "remove", "--force", &e.path().to_string_lossy()], dir);
            }
        }
    }
    /// on, and still allowed: what the mark on the project shows
    pub(crate) fn cloud_on(&self, rec: &Value) -> bool {
        rec["cloud"]["on"] == json!(true) && self.cloud_may(rec).is_ok()
    }
    /// the person's switch, after the warning
    pub fn cloud_set(self: &Arc<Self>, pid: &str, on: bool) -> Result<Value, String> {
        let (rec, dir) = self.pull_rec(pid)?;
        if on {
            self.cloud_may(&rec)?;
        }
        let simple = self.nocode_all();
        self.with_proj(pid, |r| {
            // (what it allows may have changed since)
            if on {
                fits(r)?;
            }
            if !r["cloud"].is_object() {
                r["cloud"] = json!({"runs": []});
            }
            r["cloud"]["on"] = json!(on);
            // (who does not write code is not asked for numbers: the switch, and the warning before it, are for the team too)
            if on && simple {
                for x in r["roster"].as_array_mut().into_iter().flatten().filter(|x| crate::cloudwork::can(x) && x["inCloud"].is_null()) {
                    x["inCloud"] = json!(1);
                }
            }
            r["cloud"]["at"] = json!(now_ms());
            Ok(())
        })?;
        if !on {
            self.cloud_tidy(pid, &dir, &[]);
        }
        Ok(json!({"ok": true}))
    }
    /// new files that were never given to git: they are not on GitHub, so the cloud does not have them
    pub(crate) fn cloud_new(&self, dir: &Path) -> Vec<String> {
        let o = git(&self.cfg, &["ls-files", "--others", "--exclude-standard", "-z"], dir).unwrap_or_default();
        String::from_utf8_lossy(&o).split('\0').filter(|f| !f.is_empty()).map(String::from).collect()
    }
    /// is the folder exactly what GitHub has? (its address, the branch, the commit)
    pub(crate) fn cloud_ready(&self, dir: &Path) -> Result<(Remote, String, String), String> {
        let say = |a: &[&str]| git(&self.cfg, a, dir).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        if !self.git_top(dir) {
            return Err("The cloud can only give work back through GitHub, and this folder is not a git repository yet.".into());
        }
        let r = self.pull_remote(dir).filter(|r| r.kind == "github").ok_or("The cloud can only give work back through GitHub. Put this project on GitHub first.")?;
        let branch = say(&["symbolic-ref", "--short", "HEAD"]).map_err(|_| "The folder is not on a branch. Switch to one first.")?;
        if !say(&["status", "--porcelain", "--untracked-files=no"])?.is_empty() {
            return Err("Some changes are not committed. The cloud works with what is on GitHub, so commit and push them first.".into());
        }
        let head = say(&["rev-parse", "HEAD"])?;
        let there = self.git_net(dir, &["ls-remote", "--heads", "origin", &format!("refs/heads/{}", branch)]).map_err(crate::pulls::no_answer)?;
        match String::from_utf8_lossy(&there).split_whitespace().next() {
            Some(h) if h == head => Ok((r, branch, head)),
            Some(_) => Err("This folder and GitHub do not have the same commits. Pull or push first.".into()),
            None => Err(format!("The branch \"{}\" is not on GitHub yet. Push it first.", branch)),
        }
    }
    /// the branches there that such a session makes
    fn cloud_heads(&self, dir: &Path) -> Result<Vec<(String, String)>, String> {
        let o = self.git_net(dir, &["ls-remote", "--heads", "origin", "refs/heads/claude/*"]).map_err(crate::pulls::no_answer)?;
        Ok(String::from_utf8_lossy(&o).lines().filter_map(|l| l.split_once('\t')).filter_map(|(h, r)| Some((r.trim().strip_prefix("refs/heads/")?.to_string(), h.to_string()))).collect())
    }
    /// one task goes there. Blocks for some seconds: called beside the window
    pub fn cloud_run(self: &Arc<Self>, pid: &str, task: &str, model: &str) -> Result<Value, String> {
        self.cloud_send(pid, task, model, None, false)
    }
    /// the same after the question about files that are only here
    pub fn cloud_run_without(self: &Arc<Self>, pid: &str, task: &str, model: &str) -> Result<Value, String> {
        self.cloud_send(pid, task, model, None, true)
    }
    /// ... their names, for the question: whoever works in the cloud does not have them. None: there are none
    pub(crate) fn cloud_lacks(&self, dir: &Path) -> Option<String> {
        let l = self.cloud_new(dir);
        let more = if l.len() > 5 { format!(" and {} more", l.len() - 5) } else { String::new() };
        (!l.is_empty()).then(|| format!("{}{}", l[..l.len().min(5)].join(", "), more))
    }
    /// `who`: a worker of the team, its role and its task without the brief around it (cloudwork.rs); None: the owner sends it
    pub(crate) fn cloud_send(self: &Arc<Self>, pid: &str, task: &str, model: &str, who: Option<(&str, &str, &str)>, without: bool) -> Result<Value, String> {
        let task = task.trim();
        if task.is_empty() {
            return Err("Say what is to be done.".into());
        }
        let most = if who.is_some() { BRIEF } else { TASK };
        if task.chars().count() > most {
            return Err(format!("A task for the cloud has at most {} letters.", most));
        }
        let (rec, dir) = self.pull_rec(pid)?;
        self.cloud_may(&rec)?;
        if !self.cloud_on(&rec) {
            return Err(OFF.into());
        }
        self.claude_ready()?;
        // (a run stays with the account it began with: only that one can open it)
        let acc = self.account_away(&rec, who.map(|w| (w.0, w.1)));
        self.account_ready(&acc)?;
        if self.cloud_finds(pid, task) {
            return Err("There is what looks like a password or a key in the task, so it was not sent. Take it out first.".into());
        }
        let (r, branch, head) = self.cloud_ready(&dir)?;
        if let Some(l) = self.cloud_lacks(&dir).filter(|_| !without) {
            return Ok(json!({"ask": format!("Run it without your new files?\n\nThey are not on GitHub, so Claude does not have them there: {}. If the task needs them, commit and push them first.", l), "task": task, "model": model}));
        }
        let before: Vec<String> = self.cloud_heads(&dir)?.into_iter().map(|h| h.0).collect();
        // (in the list of what left this PC before it leaves: whatever happens to the program or to this one, it stands there)
        let log = |how: &str, why: &str| self.egress_log(pid, None, who.map(|w| w.0), who.map_or("owner", |w| w.1), "claude", model, "cloud run", task, task.len() as u64, vec![], vec![], how, why);
        log("sent", &format!("a task for the cloud; it works with {} on {}", branch, r.slug));
        let (id, url) = begin(&self.cfg, &acc, &dir, task, model, &self.cloud_still(pid)).map_err(|e| match e {
            Not::Begun(e) => {
                log("blocked", "the task before this line did not begin in the cloud");
                e
            }
            Not::Known(e) => e,
        })?;
        self.with_proj(pid, |r| {
            let a = r["cloud"]["runs"].as_array().cloned().unwrap_or_default();
            let mut l = vec![json!({"id": id, "url": url, "task": task, "title": title_of(who.map_or(task, |w| w.2)), "model": model, "at": now_ms(), "branch": branch, "head": head, "state": "runs", "before": before, "said": [],
                "sub": who.map(|w| w.0), "role": who.map(|w| w.1), "account": Some(&acc).filter(|a| !a.is_empty())})];
            l.extend(a);
            l.truncate(RUNS);
            r["cloud"]["runs"] = json!(l);
            Ok(l)
        }).map(|l| self.cloud_tidy(pid, &dir, &l))?;
        Ok(json!({"ok": true, "id": id, "url": url}))
    }
    /// does something in it look like a password or a key? (Without what the owner said is none, in this project)
    fn cloud_finds(&self, pid: &str, t: &str) -> bool {
        let fps = self.fps_of(pid);
        crate::egress::scan_text(t, self.entropy_of(pid)).iter().any(|h| !fps.contains(&crate::egress::fingerprint(h.rule, &h.text)))
    }
    /// one more message for a run, from the owner
    pub fn cloud_say(self: &Arc<Self>, pid: &str, id: &str, words: &str) -> Result<Value, String> {
        self.cloud_say_as(pid, id, words, None)
    }
    /// `sub`: the worker whose run it is asks for something (cloudwork.rs)
    pub(crate) fn cloud_say_as(self: &Arc<Self>, pid: &str, id: &str, words: &str, sub: Option<&str>) -> Result<Value, String> {
        let words = words.trim();
        let (rec, _) = self.pull_rec(pid)?;
        if !self.cloud_on(&rec) {
            return Err(OFF.into());
        }
        if words.is_empty() || words.chars().count() > TASK || !rec["cloud"]["runs"].as_array().is_some_and(|a| a.iter().any(|r| r["id"] == json!(id))) {
            return Err("That could not be sent.".into());
        }
        if self.cloud_finds(pid, words) {
            return Err("There is what looks like a password or a key in it, so it was not sent.".into());
        }
        let waits = rec["cloud"]["runs"].as_array().into_iter().flatten().any(|r| r["id"] == json!(id) && waited_for(&rec, r));
        let acc = rec["cloud"]["runs"].as_array().into_iter().flatten().find(|r| r["id"] == json!(id)).map_or("", |r| str_of(r, "account")).to_string();
        self.account_ready(&acc)?;
        let mut c = crate::claude::cli_command(&self.cfg, &acc);
        // (in a folder with nothing in it: should the program ever read a file that a message names, there is none)
        let room = self.cfg.state_dir.join("cloud-say");
        std::fs::create_dir_all(&room).map_err(|e| e.to_string())?;
        c.args(["-p", &format!("{}{}", if words.starts_with('-') { " " } else { "" }, words), "--cloud", id, "--output-format", "json"]).current_dir(&room);
        self.egress_log(pid, None, sub, if sub.is_some() { "vabrik" } else { "owner" }, "claude", "", "cloud run", words, words.len() as u64, vec![], vec![], "sent", "a message to a run in the cloud");
        let (_, out) = crate::claude::run_with_timeout(c, 60_000).map_err(|_| "Claude's program did not answer in time.".to_string())?;
        let v: Value = out.lines().find_map(|l| serde_json::from_str(l.trim()).ok()).unwrap_or(Value::Null);
        if v["ok"] != json!(true) {
            return Err(format!("It was not taken: {}", one_line(v["error"].as_str().unwrap_or(out.trim()), 300)));
        }
        self.cloud_mark(pid, id, |r| {
            r["said"].as_array_mut().map(|a| a.push(json!({"at": now_ms(), "text": words})));
            r["state"] = json!("runs");
            // (a run whose worker was stopped: from here on it is the owner's own, and what it does comes here again)
            if sub.is_none() && !waits {
                r["sub"] = Value::Null;
            }
        })?;
        Ok(json!({"ok": true}))
    }
    /// look after one run: its chat, and the branch with its work once there is one. Blocks for some seconds
    pub fn cloud_look(self: &Arc<Self>, pid: &str, id: &str) -> Result<Value, String> {
        let (rec, dir) = self.pull_rec(pid)?;
        if !self.cloud_on(&rec) {
            return Err(OFF.into());
        }
        let run = rec["cloud"]["runs"].as_array().and_then(|a| a.iter().find(|r| r["id"] == json!(id)).cloned()).ok_or("No such run.")?;
        let r = self.cloud_fetch(pid, id, &dir, &run);
        if let Some(e) = r.as_ref().err().filter(|e| *e != OFF) {
            let _ = self.cloud_mark(pid, id, |r| {
                r["looked"] = json!(now_ms());
                r["fails"] = json!(r["fails"].as_u64().unwrap_or(0) + 1);
                r["why"] = json!(e);
            });
        }
        r
    }
    fn cloud_fetch(self: &Arc<Self>, pid: &str, id: &str, dir: &Path, run: &Value) -> Result<Value, String> {
        // (where the copies for models lie: no other model reads there, and it goes when Vabrik is removed)
        let room = self.cfg.state_dir.join("worktrees").join(pid).join(format!("cloud-{}", id));
        let say = |a: &[&str], d: &Path| git(&self.cfg, a, d).map(|o| String::from_utf8_lossy(&o).trim().to_string());
        self.claude_ready()?;
        self.account_ready(str_of(run, "account"))?;
        let still = self.cloud_still(pid);
        // (one at a time, and the copy is made and removed only under the same lock)
        let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
        if !still() {
            return Err(OFF.into());
        }
        let hooks = format!("core.hooksPath={}", self.cfg.state_dir.join("no-hooks").to_string_lossy());
        if !room.join(".git").exists() {
            std::fs::create_dir_all(room.parent().unwrap_or(&room)).map_err(|e| e.to_string())?;
            say(&["-c", &hooks, "worktree", "add", "--detach", "--force", &room.to_string_lossy(), str_of(run, "head")], dir)?;
        }
        let was = now_ms();
        let mut l: Vec<Value> = chat_of(&fetch(&self.cfg, str_of(run, "account"), &room, id, &still)?).into_iter().map(|s| json!({"who": s.who, "text": s.text.chars().take(KEPT.1).collect::<String>()})).collect();
        l.drain(..l.len().saturating_sub(KEPT.0));
        // (it goes to the branch of the session, if that has one)
        let branch = say(&["symbolic-ref", "--short", "-q", "HEAD"], &room).unwrap_or_default();
        let tip = say(&["rev-parse", "HEAD"], &room).unwrap_or_default();
        self.cloud_mark(pid, id, |r| {
            // (the last word is Claude's, and the same as at the look before: it rests)
            // (for some minutes: "I'll write the file now" and then a minute of work is no end)
            let rest = if self.cfg.test_mode { 0 } else { RESTS };
            let same = r["chat"] == json!(l) && l.last().is_some_and(|x| x["who"] == json!("claude")) && was.saturating_sub(r["changed"].as_u64().unwrap_or(0)) >= rest;
            if r["chat"] != json!(l) {
                r["changed"] = json!(was);
            }
            r["chat"] = json!(l);
            r["looked"] = json!(was);
            (r["why"], r["fails"]) = (Value::Null, Value::Null);
            r["state"] = json!(if same { "rests" } else { "runs" });
            if !branch.is_empty() && tip != str_of(r, "head") {
                r["work"] = json!({"branch": branch, "tip": tip});
            }
        })?;
        // (its chat is there all the same when this does not work)
        if let Err(e) = self.cloud_piece(pid, id, dir) {
            let _ = self.cloud_mark(pid, id, |r| r["why"] = json!(format!("Its work could not be taken over: {}", one_line(&e, 300))));
        }
        Ok(json!({"ok": true}))
    }
    /// the work of a run that has answered becomes a piece of work like a worker's. It has a copy and a branch of its own, so that what
    /// was looked at and tested stays as it was whatever the run does later. More work after that is a new piece: in place of the last
    /// one while that still waits here, on top of it once it was taken over
    fn cloud_piece(self: &Arc<Self>, pid: &str, id: &str, dir: &Path) -> Result<(), String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("The project is gone.")?;
        let run = rec["cloud"]["runs"].as_array().and_then(|a| a.iter().find(|r| r["id"] == json!(id)).cloned()).ok_or("No such run.")?;
        let tip = str_of(&run["work"], "tip").to_string();
        if run["state"] != json!("rests") || tip.is_empty() || run["piece"]["tip"] == json!(tip) {
            return Ok(());
        }
        // (a worker's run: the worker brings it here itself. Stopped or failed, it is left there: cloudwork.rs)
        if run["sub"].is_string() && run["piece"].is_null() {
            return Ok(());
        }
        let last = rec["subs"].as_array().into_iter().flatten().find(|s| s["id"] == run["piece"]["sub"] && s["id"].is_string()).cloned();
        let sent = |s: &Value| {
            let q: Vec<&Value> = rec["queue"]["items"].as_array().into_iter().flatten().filter(|i| i["sub"] == s["id"]).map(|i| &i["id"]).collect();
            rec["pulls"].as_array().into_iter().flatten().any(|p| p["items"].as_array().is_some_and(|a| a.iter().any(|x| q.contains(&x))))
        };
        let base = match &last {
            Some(s) if s["applied"].is_object() || sent(s) => str_of(&run["piece"], "tip").to_string(),
            Some(s) => str_of(&s["worktree"], "base").to_string(),
            None => self.cloud_base(dir, &run, &tip),
        };
        // (a worker's task stays the same task when more was done for it)
        let of = last.clone().filter(|s| s["cloudRun"].is_string()).unwrap_or(json!({}));
        // what waited here is not the newest any more. The run's own branch on GitHub has all of it
        if let Some(s) = last.filter(|s| s["worktree"].is_object() && !s["applied"].is_object() && s["worktree"]["discarded"] != json!(true) && !sent(s)) {
            self.sub_discard(str_of(&s, "id"))?;
            self.sub_update(pid, str_of(&s, "id"), |x| x["newer"] = json!(true));
        }
        let sid = format!("sub-{}", rand_hex(5));
        let model = json!({"provider": "claude", "id": run["model"].as_str().unwrap_or("")});
        // (it ran with the model of the person's own setting: which one that was is not known here)
        let notes = self.model_notes();
        let verify = if str_of(&model, "id").is_empty() { notes.iter().any(|(k, v)| k.starts_with("claude/") && v["trust"] == json!("verify")) } else { crate::notes::note_of(&notes, &crate::notes::mkey(&model)).1 };
        let label = self.labels().get(&crate::notes::mkey(&model)).cloned().unwrap_or("Claude".into());
        let task = str_of(if of["task"].is_string() { &of } else { &run }, "task");
        let role = of["role"].as_str().unwrap_or(ROLE);
        let (wt, changed) = self.cloud_copy(pid, &sid, dir, &base, &tip, (role, &model, &label))?;
        let n = changed.as_array().map_or(0, Vec::len);
        let mut piece = json!({"tip": tip, "sub": null, "files": n});
        if n == 0 {
            return self.cloud_mark(pid, id, |r| r["piece"] = piece);
        }
        let report = run["chat"].as_array().and_then(|a| a.iter().rev().find(|x| x["who"] == json!("claude"))).map(|x| str_of(x, "text").to_string()).unwrap_or_default();
        let s = json!({"id": sid, "parent": str_of(&of, "parent"), "role": role, "model": model, "modelLabel": label, "task": task, "files": [], "kind": "cloud", "cloudRun": id,
            "taskId": crate::projects::task_id(task), "permission": "write", "status": "done", "created": run["at"], "started": run["at"], "ended": now_ms(), "report": report,
            "sid": null, "file": null, "worktree": wt, "applied": null, "error": null, "changed": changed, "notesApplied": false, "verify": verify, "review": null,
            "override": null, "reviewAttempts": [], "board": of["board"], "fresh": true, "earlier": [], "node": null});
        self.with_proj(pid, |r| {
            let a = r["subs"].as_array_mut().ok_or("The project's record has no list of work.")?;
            a.push(s.clone());
            crate::projects::subs_trim(a);
            Ok(())
        })?;
        piece["sub"] = json!(sid);
        self.cloud_mark(pid, id, |r| r["piece"] = piece)?;
        self.mq_enqueue(pid, &s);
        self.emit(json!({"t": "notice", "sid": null, "level": "info", "text": format!("The work from the cloud is here ({} file{}): {}", n, if n == 1 { "" } else { "s" }, title_of(task))}));
        Ok(())
    }
    /// where the work of a run begins: what others pushed meanwhile and it took in is not its work
    pub(crate) fn cloud_base(&self, dir: &Path, run: &Value, tip: &str) -> String {
        let there = git(&self.cfg, &["merge-base", tip, "HEAD"], dir).map(|o| String::from_utf8_lossy(&o).trim().to_string()).unwrap_or_default();
        let head = str_of(run, "head").to_string();
        if !there.is_empty() && git(&self.cfg, &["merge-base", "--is-ancestor", &head, &there], dir).is_ok() { there } else { head }
    }
    /// a copy and a branch of its own for what was done there: (its place, the files it changed). Nothing changed: no copy
    pub(crate) fn cloud_copy(&self, pid: &str, sid: &str, dir: &Path, base: &str, tip: &str, (role, model, label): (&str, &Value, &str)) -> Result<(Value, Value), String> {
        let changed = crate::projects::names_changed(&self.cfg, dir, base, tip)?;
        if changed.is_empty() {
            return Ok((Value::Null, json!([])));
        }
        let (path, branch) = (self.cfg.state_dir.join("worktrees").join(pid).join(sid), format!("od/{}", sid));
        std::fs::create_dir_all(path.parent().unwrap_or(&path)).map_err(|e| e.to_string())?;
        // (none of the repository's own hooks runs because of what came from there)
        let hooks = format!("core.hooksPath={}", self.cfg.state_dir.join("no-hooks").to_string_lossy());
        git(&self.cfg, &["-c", &hooks, "worktree", "add", "-q", "-b", &branch, &path.to_string_lossy(), tip], dir)?;
        self.record_files(pid, &path, &changed, role, model, label, "worktree", Some(sid));
        let l: Vec<Value> = changed.iter().map(|(p, c)| json!({"path": p, "change": c})).collect();
        Ok((json!({"path": path.to_string_lossy(), "branch": branch, "base": base}), json!(l)))
    }
    /// the runs of every project where the cloud is on: one after the other, and only one round at a time
    pub(crate) fn cloud_tick(self: &Arc<Self>) {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        static AT_IT: AtomicBool = AtomicBool::new(false);
        if self.cfg.test_mode || AT_IT.swap(true, SeqCst) {
            return;
        }
        let recs: Vec<(String, Value)> = self.lock().projects.recs.iter().filter(|(_, r)| r["cloud"]["on"] == json!(true)).map(|(k, r)| (k.clone(), r.clone())).collect();
        for (pid, r) in &recs {
            // (its folder was locked to this PC meanwhile, or the company was taken away: off, not only quiet)
            if !self.cloud_on(r) {
                let _ = self.cloud_set(pid, false);
                continue;
            }
            for run in r["cloud"]["runs"].as_array().into_iter().flatten().filter(|x| due(x, now_ms()) && !waited_for(r, x)) {
                if self.quitting.load(SeqCst) {
                    break;
                }
                let _ = self.cloud_look(pid, str_of(run, "id"));
            }
        }
        AT_IT.store(false, SeqCst);
    }
    pub(crate) fn cloud_mark(self: &Arc<Self>, pid: &str, id: &str, f: impl FnOnce(&mut Value)) -> Result<(), String> {
        self.with_proj(pid, |r| {
            f(r["cloud"]["runs"].as_array_mut().and_then(|a| a.iter_mut().find(|x| x["id"] == json!(id))).ok_or("No such run.")?);
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const TRUST: &str = "────\n Trust this folder?\n\n D:\\work\\garden\n\n Files here can run code without asking. Learn more: https://code.claude.com/docs/en/permissions\n\n ❯ No, exit\n   Yes, I trust this folder\n\n enter to confirm · esc to cancel";
    /// the file as the program wrote it on 29 Dec 2026, shortened
    const CHAT: &str = " \u{2590}\u{259b} Claude Code v2.1.358\n  \u{2709} You've got mail\n\n\u{276f} Add the line \"basil, sun\" at the end of plants.txt. Do nothing else.          \n  \u{23bf}  No machine (the user's own computer) is attached right now, so commands run\n     here in this container. If the user's task needs something that lives only\n     on their machine, say so.\n\n  Ran 1 shell command \u{b7} 1 failed (ctrl+o to expand)\n\n\u{25cf} Bash([ -n \"$(tail -c1 plants.txt)\" ] && printf '\\n' >> plants.txt; printf\n      'basil, sun\\n' >> plants.txt; cat plants.txt)\n  \u{23bf}  tomato, sun\n     mint, half shade\n  \u{23bf}  Updated /home/user/repo/plants.txt +1\n      1  tomato, sun\n\n\u{25cf} I added \"basil, sun\" as the last line of plants.txt, and I left every other line\n  of that file as it was.\n\n  - one\n  - two\n\n\u{276f} Which file did you change? One short line.                                    \n\n\u{25cf} /home/user/repo/plants.txt\n\n\u{2237} Session resumed\n";
    #[test]
    fn a_notice_over_the_prompt_is_seen_and_words_in_the_chat_are_none() {
        let real = "\u{25cf} Done.\n\n\u{2237} Session resumed\n\u{2500}\u{2500}\n  Autocompact now defaults to 400k tokens\n\n  \u{276f} Apply (all models)\n    Keep 1M\n\n  Waiting in the prompt: /export a.txt\n\n  enter to confirm \u{b7} esc to close\n\n\u{2500}\u{2500}\n\u{276f} /export a.txt\n";
        assert!(notice(real));
        assert!(!notice("\u{25cf} It says:\n  enter to confirm \u{b7} esc to close\n\n\u{2237} Session resumed\n\u{2500}\u{2500}\n\u{276f} /export a.txt\n"));
    }
    #[test]
    fn a_run_is_looked_after_often_while_it_works_and_seldom_later() {
        const MIN: u64 = 60_000;
        let t = 1_000_000 * MIN;
        let run = |state: &str, at: u64, looked: u64, changed: u64| json!({"state": state, "at": t - at * MIN, "looked": t - looked * MIN, "changed": t - changed * MIN, "said": []});
        assert!(due(&run("runs", 5, 1, 1), t) && !due(&run("runs", 5, 0, 0), t));
        assert!(!due(&run("rests", 30, 9, 9), t) && due(&run("rests", 30, 10, 10), t) && !due(&run("rests", 600, 400, 400), t));
        // quiet for hours: seldom. After two weeks: not by itself
        assert!(!due(&run("runs", 300, 20, 200), t) && due(&run("runs", 300, 30, 200), t) && !due(&run("runs", 15 * 24 * 60, 60, 60), t));
        // a new message makes it fresh again; one that could not be fetched waits ten minutes
        let mut r = run("rests", 600, 400, 400);
        r["said"] = json!([{"at": t - MIN, "text": "and mint"}]);
        r["state"] = json!("runs");
        assert!(due(&r, t));
        r["looked"] = json!(t - 2 * MIN);
        r["why"] = json!("no answer");
        assert!(!due(&r, t) && due(&r, t + 10 * MIN));
    }
    #[test]
    fn a_fetched_chat_is_what_both_sides_said() {
        let l = chat_of(CHAT);
        let who: Vec<&str> = l.iter().map(|s| s.who).collect();
        assert_eq!(who, ["you", "did", "did", "claude", "you", "claude"], "{l:?}");
        assert_eq!(l[0].text, "Add the line \"basil, sun\" at the end of plants.txt. Do nothing else.");
        assert!(l[1].text.starts_with("Ran 1 shell command") && l[2].text.starts_with("Bash([ -n") && !l[2].text.contains("tomato"));
        assert_eq!(l[3].text, "I added \"basil, sun\" as the last line of plants.txt, and I left every other line of that file as it was.\n\n- one\n- two");
        assert_eq!(l[5].text, "/home/user/repo/plants.txt");
        assert!(chat_of("").is_empty());
    }
    #[test]
    fn what_the_program_says_is_read_as_it_was_seen() {
        let d = Path::new("D:\\work\\garden");
        assert_eq!(read(TRUST, d), Sees::Trust);
        assert!(!chosen(TRUST, "Yes, I trust") && chosen(TRUST, "No, exit"));
        assert!(chosen("   No, exit\n ❯ Yes, I trust this folder", "Yes, I trust"));
        // another folder is never trusted, also one that only begins the same
        for other in ["D:\\work", "D:\\work\\garden2", "D:\\work\\gard"] {
            assert!(matches!(read(TRUST, Path::new(other)), Sees::Asks(_)), "{other}");
        }
        assert_eq!(read("  Upload this repository to Anthropic?\n\n  D:\\work\\garden\n  ❯ No, don't start the session", d), Sees::Upload);
        assert_eq!(read("", d), Sees::Nothing);
        assert_eq!(read("Created cloud session: Notes", d), Sees::Nothing);
        let b = "Created cloud session: Notes\nView: https://claude.ai/code/session_01AbCdEfGhIjKl?from=cli&m=0\nResume with: claude --teleport session_01AbCdEfGhIjKl";
        assert_eq!(read(b, d), Sees::Began { id: "session_01AbCdEfGhIjKl".into(), url: "https://claude.ai/code/session_01AbCdEfGhIjKl".into() });
        assert!(matches!(read("Error: Unable to create cloud session", d), Sees::Asks(_)));
        assert!(matches!(read("Let cloud sessions use this machine's MCP servers?\n ❯ No\n   Yes\n enter to confirm", d), Sees::Asks(_)));
    }
    /// closed in the middle and not taken up again: nobody waits for that run any more
    #[test]
    fn who_waits_for_a_run() {
        let w = |st: &str, res: bool| waited_for(&json!({"subs": [{"id": "sub-1", "status": st, "resumable": res}]}), &json!({"sub": "sub-1"}));
        assert!(w("working", false) && w("interrupted", true) && !w("interrupted", false) && !w("stopped", false));
    }
    /// a folder that is reached through a link is asked about by its real name
    #[test]
    fn the_question_names_the_real_folder() {
        let (_, d, repo) = crate::saved::tests::place("linked");
        let real = realpath(&repo).unwrap();
        let link = d.join("link");
        #[cfg(windows)]
        let made = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&link).arg(&repo).output().is_ok_and(|o| o.status.success());
        #[cfg(not(windows))]
        let made = std::os::unix::fs::symlink(&repo, &link).is_ok();
        assert!(made);
        let ask = |p: &Path| TRUST.replace("D:\\work\\garden", &p.to_string_lossy());
        assert_eq!(read(&ask(&real), &link), Sees::Trust);
        assert_ne!(read(&ask(&d), &link), Sees::Trust);
        let _ = std::fs::remove_dir(&link);
        let _ = std::fs::remove_dir_all(&d);
    }
}
