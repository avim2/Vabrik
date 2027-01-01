// What the owner types with a / in front: /compact, /model, /review ... One list for the window and the phone. A command is a page or
// a switch of the app itself (Go::There: the window or the phone opens it), something done here (Go::Here), or words for the model
// (Go::Ask). Beside these: the owner's own (/save, state\commands.json) and those a project keeps in .claude\commands. What is no
// command, such as a path, stays a message.
use crate::chats::iso;
use crate::core::Shared;
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Go {
    There,
    Here,
    /// words for the model: alone, and with what the owner wrote after the command in place of {}
    Ask(&'static str, &'static str),
}
pub struct Cmd {
    pub name: &'static str,
    pub also: &'static [&'static str],
    /// <needed> or [optional]
    pub args: &'static str,
    pub what: &'static str,
    pub go: Go,
    /// it needs an open chat
    pub chat: bool,
}
const fn c(name: &'static str, also: &'static [&'static str], args: &'static str, what: &'static str, go: Go, chat: bool) -> Cmd {
    Cmd { name, also, args, what, go, chat }
}
use Go::{Ask, Here, There};
pub const ALL: &[Cmd] = &[
    c("btw", &["aside"], "[question]", "Ask a side question while it works. With no question: progress so far", There, true),
    c("compact", &[], "[what to keep]", "Sum up older messages now to free up context", There, true),
    c("context", &[], "[300k or off]", "Show what fills the context, or set its limit (300k, or off)", There, true),
    c("new", &["clear"], "", "Start a new chat", There, false),
    c("model", &[], "[name]", "Choose the model for this chat", There, false),
    c("effort", &["think"], "[level]", "Set how hard the model thinks", There, false),
    c("subagents", &[], "[model or off]", "Choose a model for this chat's subagents, or turn them off", Here, true),
    c("permissions", &["mode"], "[manual, edits, auto or auto+]", "Choose the permission mode (manual/edits/auto/auto+)", There, false),
    c("plan", &[], "[what]", "Make a plan first, then work through it step by step", There, false),
    c("copy", &[], "", "Copy the last answer", Here, true),
    c("folder", &["cd", "git"], "path", "Open this chat's folder (git, tests, files, move the chat)", There, true),
    c("rename", &["title"], "<name>", "Rename this chat", Here, true),
    c("rewind", &["undo", "back"], "", "Go back to before a message (the chat, the files or both)", There, true),
    c("topic", &["split-off"], "<what>", "Move a side topic into its own chat, with a summary", Here, true),
    c("fork", &["branch"], "", "Copy this chat and go on in the copy", Here, true),
    c("export", &["download"], "", "Save this chat as a text file", Here, true),
    c("find", &[], "[words]", "Find words in this chat", There, true),
    c("usage", &["cost"], "", "Show this chat's token use and how full your subscriptions are", Here, true),
    c("stop", &[], "", "Stop the model in this chat", Here, true),
    c("pin", &[], "", "Pin or unpin this chat", Here, true),
    c("archive", &[], "", "Archive or unarchive this chat", Here, true),
    c("delete", &[], "", "Delete this chat (asks first)", There, true),
    c(
        "review",
        &[],
        "[what]",
        "Check the latest changes for mistakes",
        Ask(
            "Review the latest changes in this folder (what is not committed yet; if there is nothing, the last commit). Look for real mistakes first: wrong results, crashes, lost data, security. Give each with its file and line, what goes wrong and when, the worst first. Leave out matters of taste. Change nothing yet.",
            "Review this: {}\nLook for real mistakes first: wrong results, crashes, lost data, security. Give each with its file and line, what goes wrong and when, the worst first. Leave out matters of taste. Change nothing yet.",
        ),
        false,
    ),
    c(
        "explain",
        &[],
        "[what]",
        "Explain the last answer, or some code, in plain words",
        Ask("Explain your last answer in plain words, for someone who does not know the subject. Short, with one example.", "Explain this in plain words, for someone who does not know the subject: {}\nShort, with one example."),
        false,
    ),
    c(
        "test",
        &[],
        "[what]",
        "Run the tests and fix what fails",
        Ask(
            "Run this folder's tests. If some fail, find out why, mend the cause and run them again. Do not weaken or remove a test to make it pass. Tell me at the end what ran, what failed and what you changed.",
            "Test this: {}\nRun the tests that cover it and write those that are missing. If one fails, mend the cause, not the test. Tell me at the end what ran, what failed and what you changed.",
        ),
        false,
    ),
    c(
        "simplify",
        &[],
        "[what]",
        "Simplify the latest changes without changing what they do",
        Ask(
            "Go through the latest changes in this folder and make them simpler without changing what they do: remove what is not needed, use what is there already, give clear names. Then run the tests.",
            "Make this simpler without changing what it does: {}\nRemove what is not needed, use what is there already, give clear names. Then run the tests.",
        ),
        false,
    ),
    c(
        "commit",
        &[],
        "[message]",
        "Commit the latest changes to git",
        Ask(
            "Commit the latest changes in this folder. Look at them first, leave out what does not belong in it (temporary files, keys, passwords), and write a short message that says what changed and why. Do not push.",
            "Commit the latest changes in this folder with this message: {}\nLook at them first and leave out what does not belong in it (temporary files, keys, passwords). Do not push.",
        ),
        false,
    ),
    c(
        "summary",
        &["recap"],
        "",
        "Sum up what is done, what is open and what comes next",
        Ask("Where do we stand? In short: what is done, what is not, what you are unsure about, and what comes next.", "Sum up in short: {}"),
        true,
    ),
    c(
        "init",
        &[],
        "",
        "Write AGENTS.md, a guide to this project for every model",
        Ask(
            "Look through this project and write AGENTS.md in its main folder, for a model that comes to it new: what it is, how it is built, run and tested (with the exact commands, tried out), where the important parts are, and what one must know before changing something. At most one page. If the file is there already, improve it.",
            "Look through this project and write AGENTS.md in its main folder, for a model that comes to it new. Mind this: {}\nAt most one page. If the file is there already, improve it.",
        ),
        false,
    ),
    c("notes", &["me"], "", "Open what models know about you", There, false),
    c("remember", &[], "<what>", "Save a fact about you that every chat is told", Here, false),
    c("style", &["tone"], "[name]", "Choose how this chat answers (short, plain words, teaching ...)", Here, true),
    c("offrecord", &["incognito"], "", "Keep this chat out of memory, or allow it again", Here, true),
    c("nocode", &["simple"], "", "Plain words and no code in this chat, on or off", Here, true),
    c("project", &["home"], "", "Open the project's page", There, false),
    c("beside", &["split"], "[name]", "Show a second chat or project beside this one", There, false),
    c("board", &["tasks"], "", "Open the project's task board", There, false),
    c("team", &["agents"], "", "Open the project's team (models and roles)", There, false),
    c("memory", &[], "", "Open the project's memory (brief, decisions, findings)", There, false),
    c("rules", &["policies"], "", "Open the project's permissions (what may run without asking)", There, false),
    c("diff", &["changes"], "", "Show the changed files in the folder", There, false),
    c("pr", &[], "", "Show pull requests: open, repair and merge them", There, false),
    c("timeline", &[], "", "Open the project's timeline (who did what, and when)", There, false),
    c("research", &[], "[question]", "Search the web and answer with sources", There, false),
    c("search", &[], "[words]", "Search all chats", There, false),
    c("settings", &["options", "preferences"], "[what to find]", "Open the settings, or find one: /settings zoom", There, false),
    c("models", &[], "", "Open the models on this PC", There, false),
    c("voice", &["talk"], "", "Open the voice settings", There, false),
    c("look", &["theme", "colours", "colors"], "", "Open the look settings (colours, light or dark, size)", There, false),
    c("phone", &["pcs"], "", "Open your PCs and phones, and connect new ones", There, false),
    c("updates", &[], "", "Open updates and help", There, false),
    c("schedule", &["schedules", "remind"], "[time: task]", "Have a task done later or regularly, or show what is planned", Here, false),
    c("pause", &[], "[now] [until time]", "Pause this project. The team finishes its step, or stops now", Here, false),
    c("resume", &["unpause"], "", "Let this paused project go on where it stopped", Here, false),
    c("weaves", &["weave", "pages"], "", "Open the weaves: reports, charts and small tools models made", There, false),
    c("plugins", &["plugin"], "", "Add skills, commands and hooks that somebody put together", There, false),
    c("screen", &["pc", "computer"], "", "Let models work in the programs on this PC, or stop that", There, false),
    c("connectors", &["connect", "apps"], "", "Connect services such as GitHub or Notion for every model", There, false),
    c("hooks", &["hook"], "", "Show and add hooks: your commands that run by themselves", There, false),
    c("jobs", &["ps", "running"], "", "Show the models at work and the programs still running", There, false),
    c("news", &["changelog", "whatsnew"], "", "Show what is new in this version", There, false),
    c("bring", &["import"], "", "Bring chats over from Claude Code, Codex, OpenCode or Pi", There, false),
    c("max", &["heavy"], "", "Restart into max mode (almost nothing but Vabrik runs), or back", There, false),
    c("login", &["accounts"], "", "Sign in to Claude, Codex, Gemini or Devin, or add a paid service", There, false),
    c("setup", &["doctor"], "", "Find the models that suit this PC, and set them up", There, false),
    c("skill", &[], "[what]", "Save how this was done as a skill, for any model", Here, true),
    c("save", &[], "<name> <words>", "Save a message as your own command", Here, false),
    c("forget", &[], "<name>", "Delete one of your own commands", Here, false),
    c("tour", &["tutorial"], "", "Start the tutorial", There, false),
    c("keys", &["shortcuts"], "", "Show all shortcuts", There, false),
    c("help", &["commands", "?"], "", "Show all commands", There, false),
];

/// "/compact the plan" as ("compact", "the plan"). A path or a lone / is no command
pub fn read(text: &str) -> Option<(String, String)> {
    let t = text.trim().strip_prefix('/')?;
    let (w, rest) = t.split_once(char::is_whitespace).unwrap_or((t, ""));
    let ok = !w.is_empty() && w.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ':' | '?'));
    ok.then(|| (w.to_lowercase(), rest.trim().to_string()))
}
pub fn known(name: &str) -> Option<&'static Cmd> {
    ALL.iter().find(|c| c.name == name || c.also.contains(&name)).filter(|c| here(c))
}
/// (restarting with almost nothing beside Vabrik is a matter of Windows)
fn here(c: &Cmd) -> bool {
    c.name != "max" || crate::maxmode::HERE
}

// ---------------------------------------------------------------- the owner's own, and a project's
const OWN_MOST: usize = 100;
fn own_file(state: &Path) -> PathBuf {
    state.join("commands.json")
}
fn own(state: &Path) -> Vec<(String, String)> {
    let v = read_json(&own_file(state)).unwrap_or(Value::Null);
    v["list"].as_array().into_iter().flatten().map(|x| (str_of(x, "name").to_string(), str_of(x, "text").to_string())).filter(|x| !x.0.is_empty() && !x.1.is_empty()).collect()
}
fn own_put(state: &Path, l: &[(String, String)]) -> Result<(), String> {
    write_json(&own_file(state), &json!({"list": l.iter().map(|x| json!({"name": x.0, "text": x.1})).collect::<Vec<_>>()})).map_err(|e| e.to_string())
}
/// the words of a command file: (what it says about itself, the words)
fn split_front(t: &str) -> (String, String) {
    let t = t.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let Some((head, body)) = t.strip_prefix("---\n").and_then(|r| r.split_once("\n---")) else { return (String::new(), t.trim().to_string()) };
    let what = head.lines().find_map(|l| l.strip_prefix("description:")).unwrap_or("").trim().trim_matches(['"', '\'']).to_string();
    (what, body.trim_start_matches('-').trim().to_string())
}
/// the command files of one folder and those below it
pub(crate) fn walk(d: &Path, before: &str, deep: u8, out: &mut Vec<(String, String, String)>) {
    let mut l: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().collect();
    l.sort_by_key(|e| e.file_name());
    for e in l {
        let (name, Ok(kind)) = (e.file_name().to_string_lossy().to_lowercase(), e.file_type()) else { continue };
        if out.len() >= 200 || kind.is_symlink() {
            continue;
        }
        if kind.is_dir() && deep < 3 {
            walk(&e.path(), &format!("{}{}:", before, name), deep + 1, out);
        } else if let Some(n) = name.strip_suffix(".md").filter(|_| e.metadata().is_ok_and(|m| m.len() <= 64 << 10)) {
            let full = format!("{}{}", before, n);
            if let (Some(_), Ok(t)) = (read(&format!("/{}", full)), std::fs::read_to_string(e.path())) {
                let (what, body) = split_front(&t);
                if !body.is_empty() {
                    out.push((full, if what.is_empty() { one_line(&body, 70) } else { one_line(&what, 90) }, body));
                }
            }
        }
    }
}
/// .claude\commands\**\*.md of a folder, as other programs keep them: (name, what, words). Only read; nothing in them is run here
fn of_folder(dir: &Path) -> Vec<(String, String, String)> {
    let mut out = vec![];
    walk(&dir.join(".claude").join("commands"), "", 0, &mut out);
    out
}
/// what the owner wrote after the command goes where the words ask for it ($ARGUMENTS: all of it, $1 to $9: one word of it), else below them
fn filled(words: &str, rest: &str) -> String {
    let parts: Vec<&str> = rest.split_whitespace().collect();
    // ("$25" and "$2.50" are money, and so is "$2" where nothing asks for a first word)
    let place = |t: &str| -> Option<usize> {
        let mut c = t.strip_prefix('$')?.chars();
        let n = c.next()?.to_digit(10).filter(|n| *n > 0)? as usize;
        let mut after = c.as_str().chars();
        let money = match after.next() {
            Some('.' | ',') => after.next().is_some_and(|c| c.is_ascii_digit()),
            c => c.is_some_and(|c| c.is_ascii_digit()),
        };
        (!money).then_some(n)
    };
    let numbered = words.match_indices('$').any(|(i, _)| place(&words[i..]) == Some(1));
    let (mut out, mut at, mut asked) = (String::new(), 0, false);
    for (i, _) in words.match_indices('$') {
        let (put, long) = match place(&words[i..]).filter(|_| numbered) {
            _ if words[i..].starts_with("$ARGUMENTS") => (rest, "$ARGUMENTS".len()),
            Some(n) => (parts.get(n - 1).copied().unwrap_or(""), 2),
            None => continue,
        };
        out.push_str(&words[at..i]);
        out.push_str(put);
        (at, asked) = (i + long, true);
    }
    out.push_str(&words[at..]);
    if !asked && !rest.is_empty() {
        out = format!("{}\n\n{}", out.trim_end(), rest);
    }
    out.trim().to_string()
}
/// the model that fits the words best among those that can answer: the newest of its kind
pub fn model_like<'a>(list: &'a [Value], words: &str) -> Option<&'a Value> {
    let w: Vec<String> = words.to_lowercase().split_whitespace().map(String::from).collect();
    let hit = |r: &&Value| {
        let n = format!("{} {} {}", str_of(r, "label"), str_of(r, "id"), str_of(r, "provider")).to_lowercase();
        !w.is_empty() && w.iter().all(|x| n.contains(x.as_str()))
    };
    let of = |ready: bool| list.iter().filter(hit).filter(move |r| (r["ready"] == json!(true)) == ready);
    let best = |a: &&Value, b: &&Value| nums(str_of(a, "label")).cmp(&nums(str_of(b, "label")));
    of(true).max_by(best).or_else(|| of(false).max_by(best))
}
fn nums(t: &str) -> Vec<u32> {
    t.split(|c: char| !c.is_ascii_digit()).filter_map(|x| x.parse().ok()).collect()
}
pub fn freedom_like(w: &str) -> Option<Freedom> {
    match w.trim().to_lowercase().as_str() {
        "ask" | "default" | "manual" => Some(Freedom::Manual),
        "edit" | "accept" | "acceptedits" | "edits" => Some(Freedom::Edits),
        "auto" | "automatic" => Some(Freedom::Auto),
        "works by itself" | "itself" => Some(Freedom::Alone),
        "auto+" | "auto +" | "autoplus" | "auto plus" | "auto-plus" => Some(Freedom::Plus),
        _ => None,
    }
}

impl Shared {
    fn command_dir(&self, sid: Option<&str>, pid: Option<&str>) -> Option<PathBuf> {
        let of_chat = sid.and_then(|s| self.chat_row(s)).map(|r| str_of(&r, "cwd").to_string());
        let d = of_chat.or_else(|| pid.and_then(|p| self.lock().projects.recs.get(p).map(|r| str_of(r, "folder").to_string())))?;
        (!d.is_empty()).then(|| PathBuf::from(d))
    }
    /// every command that is there for this chat or project, the owner's own first
    pub fn commands(&self, sid: Option<&str>, pid: Option<&str>) -> Value {
        let mut l: Vec<Value> = own(&self.cfg.state_dir).into_iter().map(|(n, t)| json!({"name": n, "args": "", "what": one_line(&t, 90), "from": "yours"})).collect();
        for (n, what, _) in self.command_dir(sid, pid).map(|d| of_folder(&d)).unwrap_or_default() {
            if !known(&n).is_some_and(|k| !matches!(k.go, Ask(..))) && !l.iter().any(|x| x["name"] == json!(n)) {
                l.push(json!({"name": n, "args": "", "what": what, "from": "project"}));
            }
        }
        for (n, what, _) in crate::plugins::commands(&self.cfg) {
            if !known(&n).is_some_and(|k| !matches!(k.go, Ask(..))) && !l.iter().any(|x| x["name"] == json!(n)) {
                l.push(json!({"name": n, "args": "", "what": what, "from": "plugin"}));
            }
        }
        let taken: Vec<String> = l.iter().map(|x| str_of(x, "name").to_string()).collect();
        l.extend(ALL.iter().filter(|c| here(c) && !taken.iter().any(|t| t == c.name)).map(|c| json!({"name": c.name, "also": c.also, "args": c.args, "what": c.what, "from": "", "chat": c.chat})));
        json!({"list": l})
    }
    /// what `text` asks for. {"plain"}: it is no command, send it as it is; {"send": words}: this goes to the model; {"go": name, "rest"}: the
    /// window or the phone opens it; {"say"}, {"copy"}, {"open": chat}: it is done
    pub fn command(self: &Arc<Self>, sid: Option<&str>, pid: Option<&str>, text: &str) -> Result<Value, String> {
        if let Some(t) = crate::shorts::to_keep(text) {
            return Ok(json!({"say": self.mind_keep(sid, None, t)?}));
        }
        let Some((name, rest)) = read(text) else { return Ok(json!({"plain": true})) };
        let k = known(&name);
        // the owner's own words and the project's come before Vabrik's words, never before what the app itself does
        if !k.is_some_and(|k| !matches!(k.go, Ask(..))) {
            let words = own(&self.cfg.state_dir).into_iter().find(|x| x.0 == name).map(|x| x.1);
            let words = words.or_else(|| of_folder(&self.command_dir(sid, pid)?).into_iter().find(|x| x.0 == name).map(|x| x.2));
            let words = words.or_else(|| crate::plugins::commands(&self.cfg).into_iter().find(|x| x.0 == name).map(|x| x.2));
            if let Some(w) = words {
                return Ok(json!({"send": filled(&w, &rest)}));
            }
        }
        let Some(k) = k else { return Ok(json!({"plain": true})) };
        if k.chat && sid.is_none() {
            return Err(format!("/{} works in a chat. Open one first.", k.name));
        }
        if k.args.starts_with('<') && rest.is_empty() {
            return Err(format!("Write it like this: /{} {}", k.name, k.args.replace(['<', '>'], "")));
        }
        match k.go {
            Ask(alone, _) if rest.is_empty() => Ok(json!({"send": alone})),
            Ask(_, with) => Ok(json!({"send": with.replace("{}", &rest)})),
            There => Ok(json!({"go": k.name, "rest": rest})),
            Here => self.command_here(k.name, sid.unwrap_or(""), pid, &rest),
        }
    }
    fn command_here(self: &Arc<Self>, name: &str, sid: &str, pid: Option<&str>, rest: &str) -> Result<Value, String> {
        let row = || self.chat_row(sid).ok_or("This chat has nothing in it yet.".to_string());
        let say = |t: String| Ok(json!({"say": t}));
        match name {
            "copy" => {
                let l = crate::chats::file_msgs(Path::new(str_of(&row()?, "file")));
                let t = l.iter().rev().filter(|m| m["role"] == json!("assistant")).map(|m| text_of(&m["content"])).find(|t| !t.trim().is_empty());
                Ok(json!({"copy": t.ok_or("There is no answer yet.")?.trim(), "say": "The last answer is copied."}))
            }
            "rename" => {
                self.session_rename(sid, &one_line(rest, 120));
                say("The chat has a new name.".into())
            }
            "pin" | "archive" => {
                let which = if name == "pin" { "pinned" } else { "archived" };
                let on = row()?[which] != json!(true);
                self.session_flag(which, sid, on);
                say(match (name, on) { ("pin", true) => "Pinned.", ("pin", _) => "No longer pinned.", (_, true) => "Put away. It is under Archived.", _ => "Back in the list." }.into())
            }
            "schedule" if rest.trim().is_empty() => Ok(json!({"go": "schedule", "rest": ""})),
            "schedule" => say(self.timed_words(Some(sid), pid, rest)?),
            "pause" => say(self.pause_words(Some(sid), pid, rest)?),
            "resume" => say(self.resume_words(Some(sid), pid)?),
            "remember" => say(self.mind_keep(Some(sid).filter(|s| !s.is_empty()), None, rest)?),
            "style" => {
                use crate::toolbox::mind::{style_name, STYLES};
                let names = STYLES.map(|s| s.0).join(", ");
                if rest.trim().is_empty() {
                    let now = str_of(&self.lock().index["chats"][sid], "style").to_string();
                    return say(format!("This chat answers: {}. Choose {}, or write how it should answer.", style_name(&now), names));
                }
                say(format!("From the next answer on: {}.", self.chat_style(sid, rest)?))
            }
            "offrecord" => {
                let on = !self.off_record(sid);
                self.chat_off_record(sid, on);
                say(if on { "This chat is not remembered: nothing is kept from it, it is told nothing you wrote down, and no other chat finds it." } else { "This chat is like the others again." }.into())
            }
            "nocode" => {
                let on = !self.nocode_of(sid);
                self.nocode_chat(sid, on);
                say(if on { "On for this chat: it asks what you want, decides the technical part itself and shows no code. /nocode switches it off." } else { "Off for this chat: it answers in the usual way again." }.into())
            }
            "stop" => {
                self.session_abort(sid)?;
                say("Stopped.".into())
            }
            "topic" => {
                let id = self.chat_topic(sid, rest)?;
                Ok(json!({"open": id, "beside": true, "say": "The new chat begins with a summary. The first one stays as it is."}))
            }
            "fork" => {
                let id = self.chat_fork(sid)?;
                Ok(json!({"open": id, "say": "This is the copy. The first chat stays as it is."}))
            }
            "export" => {
                let f = self.chat_export(sid)?;
                Ok(json!({"file": f, "say": format!("Saved: {}", f.display())}))
            }
            "usage" => {
                let plans = self.plans_words();
                say(match self.chat_usage(sid) {
                    Ok(t) if plans.is_empty() => t,
                    Ok(t) => format!("{}\n{}", t, plans),
                    Err(e) if plans.is_empty() => return Err(e),
                    Err(_) => plans,
                })
            }
            "subagents" => {
                let now = |v: &Value| v["subagents"]["label"].as_str().map(String::from);
                match rest.trim() {
                    "" => say(match now(&self.chat_view(sid)?) {
                        Some(l) => format!("Subagents: {}. \"/subagents off\" takes them away.", l),
                        None => "This chat has no subagents. Write /subagents and a model's name, or choose one in the model menu.".into(),
                    }),
                    w if ["off", "none", "no"].contains(&w.to_lowercase().as_str()) => {
                        self.subagents_set(sid, None, None)?;
                        say("No subagents in this chat any more.".into())
                    }
                    w => {
                        let list = crate::ladder::with(&self.chat_catalogue());
                        let v = self.subagents_set(sid, Some(&crate::ask::model_named(&list, w)?), None)?;
                        say(format!("Subagents: {}. Ask for them in your message.", now(&v).unwrap_or_default()))
                    }
                }
            }
            "skill" => {
                row()?;
                // (the tool is there from now on, also where there is no skill yet)
                self.chat_put(sid, |r| r["skill"] = json!(true));
                let what = if rest.is_empty() { "what we just did in this chat" } else { rest };
                Ok(json!({"send": format!("Save a skill for this: {}\n\nA skill is a set of instructions for one kind of work that any model can follow later without knowing this chat. Look at the chat and at the files if you need to. Then call the tool skill once, with name (short, such as release-notes), about (when to use it, in one sentence) and text: the steps, the commands and files by name, how to check the result, and what to watch out for. Leave out passwords, keys and whatever is true only today.", what)}))
            }
            "save" => {
                let (n, words) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
                let n = n.trim_start_matches('/').to_lowercase();
                if read(&format!("/{}", n)).is_none() || n.contains(':') {
                    return Err("A command's name is one word of letters and digits.".into());
                }
                if known(&n).is_some_and(|k| !matches!(k.go, Ask(..))) {
                    return Err(format!("/{} is one of Vabrik's own. Choose another name.", n));
                }
                if words.trim().is_empty() {
                    return Err(format!("Write what /{} should say, like this: /save {} Check my text for mistakes", n, n));
                }
                let mut l = own(&self.cfg.state_dir);
                l.retain(|x| x.0 != n);
                if l.len() >= OWN_MOST {
                    return Err("You have a hundred commands of your own already. Remove one with /forget.".into());
                }
                l.push((n.clone(), words.trim().chars().take(20_000).collect()));
                own_put(&self.cfg.state_dir, &l)?;
                say(format!("Saved. Type /{} to use it; what you write after it goes along.", n))
            }
            "forget" => {
                let n = rest.trim_start_matches('/').to_lowercase();
                let mut l = own(&self.cfg.state_dir);
                let was = l.len();
                l.retain(|x| x.0 != n);
                if l.len() == was {
                    return Err(format!("You have no command of your own named /{}.", n));
                }
                own_put(&self.cfg.state_dir, &l)?;
                say(format!("/{} is gone.", n))
            }
            _ => Err("This command does nothing here.".into()),
        }
    }
    /// a chat of its own with everything said so far. A maker's program knows the first chat only: in the copy it is told what was said
    pub fn chat_fork(self: &Arc<Self>, id: &str) -> Result<String, String> {
        let row = self.chat_row(id).filter(|r| r["research"] != json!(true)).ok_or("This chat cannot be copied.")?;
        let l = crate::chats::lines(Path::new(str_of(&row, "file")));
        // (a tool that still runs has no result: the copy ends before that answer)
        let mut keep: Vec<&Value> = l.iter().filter(|o| !matches!(str_of(o, "type"), "session" | "claude_started" | "codex_thread" | "devin_thread" | "gemini_conversation" | "made_room" | "earlier")).collect();
        if let Some(i) = keep.iter().rposition(|o| o["type"] == json!("message") && o["message"]["role"] == json!("assistant")) {
            let asked: Vec<&Value> = keep[i]["message"]["content"].as_array().into_iter().flatten().filter(|b| b["type"] == json!("toolCall")).map(|b| &b["id"]).collect();
            if asked.iter().any(|a| !keep[i..].iter().any(|o| o["message"]["toolCallId"] == **a)) {
                keep.truncate(i);
            }
        }
        if !keep.iter().any(|o| o["type"] == json!("message")) {
            return Err("There is nothing to copy yet.".into());
        }
        let (new, f) = crate::chats::begin(&self.cfg.sessions_dir, str_of(&row, "cwd"))?;
        let mut t = std::fs::read_to_string(&f).map_err(|e| e.to_string())?;
        // (a maker's own program does not know the copy: it is told what was said)
        for o in crate::points::told_anew(keep.into_iter().cloned().collect()) {
            t.push_str(&o.to_string());
            t.push('\n');
        }
        std::fs::write(&f, t).map_err(|e| format!("Could not write the copy: {}", e))?;
        let pid = {
            let mut c = self.lock();
            let mut r = c.index["chats"][id].clone();
            if let Some(o) = r.as_object_mut() {
                o.retain(|k, _| matches!(k.as_str(), "model" | "thinking" | "free" | "auto" | "plus" | "cap"));
                o.insert("made".into(), json!(now_ms()));
                c.index["chats"][&new] = r;
            }
            c.index["titles"][&new] = json!(format!("{} (copy)", one_line(str_of(&row, "title"), 110)));
            self.save_index(&c);
            c.projects.recs.iter().find(|(_, r)| r["sessions"].as_array().is_some_and(|a| a.iter().any(|s| s == id))).map(|(p, _)| p.clone())
        };
        if let Some(p) = pid {
            self.with_proj(&p, |r| {
                r["sessions"].as_array_mut().ok_or("unknown project")?.push(json!(new));
                Ok(())
            })?;
            self.write_roster_file(&p);
        }
        self.push_sessions();
        Ok(new)
    }
    /// the words of a chat as a text file in Downloads\Vabrik: what was said, and one line for each step
    /// what was said in a chat, as a text
    pub(crate) fn chat_text(&self, id: &str) -> Result<String, String> {
        let row = self.chat_row(id).ok_or("This chat has nothing in it yet.")?;
        let title = str_of(&row, "title");
        let mut t = format!("# {}\n\n{}\n", title, iso(now_ms()).chars().take(10).collect::<String>());
        for m in crate::chats::file_msgs(Path::new(str_of(&row, "file"))) {
            match str_of(&m, "role") {
                "user" => {
                    let all = text_of(&m["content"]);
                    let (words, files) = crate::attach::split(&all);
                    t.push_str(&format!("\n## You\n\n{}\n", crate::keeps::shown(words).trim()));
                    for f in files {
                        t.push_str(&format!("\n(with {})\n", f));
                    }
                }
                "assistant" => {
                    let mut said = String::new();
                    for b in m["content"].as_array().into_iter().flatten() {
                        match str_of(b, "type") {
                            "text" => said.push_str(&format!("\n{}\n", str_of(b, "text").trim())),
                            "toolCall" => {
                                let n = str_of(b, "name");
                                let d = vabrik_phone::steps::Did::of(n, &b["arguments"]);
                                said.push_str(&format!("\n- {}\n", vabrik_phone::steps::one(&d)));
                            }
                            _ => {}
                        }
                    }
                    if !said.trim().is_empty() {
                        t.push_str(&format!("\n## {}\n{}", str_of(&m, "model"), said));
                    }
                }
                _ => {}
            }
        }
        Ok(t)
    }
    pub fn chat_export(&self, id: &str) -> Result<PathBuf, String> {
        let t = self.chat_text(id)?;
        let row = self.chat_row(id).unwrap_or_default();
        let title = str_of(&row, "title");
        let dir = if self.cfg.test_mode { None } else { crate::move_pc::downloads() }.unwrap_or(self.cfg.state_dir.join("Downloads")).join("Vabrik");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let name: String = title.chars().map(|c| if c.is_alphanumeric() || " -_".contains(c) { c } else { ' ' }).collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ").chars().take(60).collect();
        let name = if name.trim().is_empty() { "Chat".to_string() } else { name.trim().to_string() };
        let f = (1..1000).map(|i| dir.join(if i == 1 { format!("{}.md", name) } else { format!("{} ({}).md", name, i) })).find(|f| !f.exists()).ok_or("Downloads is full of this chat.")?;
        std::fs::write(&f, t).map_err(|e| format!("Could not save it: {}", e))?;
        Ok(f)
    }
    pub(crate) fn chat_usage(&self, id: &str) -> Result<String, String> {
        let row = self.chat_row(id).ok_or("This chat has nothing in it yet.")?;
        let (mut n, mut read_, mut again, mut wrote, mut cost, mut paid, mut away) = (0u64, 0u64, 0u64, 0u64, 0.0, 0.0, false);
        let f = std::path::PathBuf::from(str_of(&row, "file"));
        // (Codex and Devin count a whole turn, not each answer in it: those are lines of their own, and their answers say 0)
        let whole = |v: &Value| ["codex", "devin"].contains(&str_of(v, "provider"));
        let turns = crate::chats::turn_usages(&f).into_iter().filter(|t| whole(t));
        for m in crate::chats::file_msgs(&f).into_iter().filter(|m| m["role"] == json!("assistant") && m["usage"].is_object() && !whole(m)).chain(turns) {
            let u = |k: &str| m["usage"][k].as_u64().unwrap_or(0);
            n += 1;
            read_ += u("input") + u("cacheRead") + u("cacheWrite");
            again += u("cacheRead");
            wrote += u("output");
            let usd = m["usage"]["cost"]["total"].as_f64().unwrap_or(0.0);
            // (a paid service sends a bill; the others are a subscription)
            *(if m["provider"] == json!(crate::service::PROVIDER) { &mut paid } else { &mut cost }) += usd;
            away |= crate::projects::is_cloud_provider(str_of(&m, "provider"));
        }
        if n == 0 {
            return Ok("This chat has used nothing yet.".into());
        }
        let mut t = format!("This chat so far: {} model {}, {} tokens read", n, if n == 1 { "turn" } else { "turns" }, group(read_));
        if again > 0 {
            t.push_str(&format!(" ({} of them kept from before, which counts little)", group(again)));
        }
        t.push_str(&format!(", {} written.", group(wrote)));
        if paid > 0.0 {
            t.push_str(&format!(" It has cost about {} at your paid service.", crate::service::dollars(paid)));
        } else if cost >= 0.005 {
            t.push_str(&format!(" Paid by use, that would be about ${:.2}.", cost));
        } else if !away {
            t.push_str(" All on your own PC, so it cost nothing.");
        }
        Ok(t)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn commands_are_told_from_paths_and_messages() {
        assert_eq!(read("/compact keep the plan"), Some(("compact".into(), "keep the plan".into())));
        assert_eq!(read("  /MODEL\nopus "), Some(("model".into(), "opus".into())));
        for t in ["/etc/hosts is empty", "/", "/ hm", "hello /new", "//new", "/usr/bin", "and/or", "/a.txt"] {
            assert!(read(t).is_none(), "{}", t);
        }
        assert!(known("clear").is_some_and(|c| c.name == "new") && known("etc").is_none());
        // no name twice, and every one has a line the owner understands
        let mut all: Vec<&str> = ALL.iter().flat_map(|c| std::iter::once(c.name).chain(c.also.iter().cloned())).collect();
        let n = all.len();
        all.sort();
        all.dedup();
        assert!(all.len() == n && ALL.iter().all(|c| !c.what.is_empty() && c.what.len() <= 70 && !c.what.contains(" \u{b7} ")));
        assert!(ALL.iter().all(|c| match c.go { Ask(_, w) => w.contains("{}"), _ => true }));
    }
    #[test]
    fn words_go_where_a_command_asks_for_them() {
        assert_eq!(filled("Mend issue $1 in $2.", "42 main.rs"), "Mend issue 42 in main.rs.");
        assert_eq!(filled("Look at $ARGUMENTS now", "a b"), "Look at a b now");
        // money is no place for a word
        assert_eq!(filled("Keep it under $200, or $2.50 each", "for June"), "Keep it under $200, or $2.50 each\n\nfor June");
        assert_eq!(filled("It costs $5.", ""), "It costs $5.");
        assert_eq!(filled("Move $1 to $2, for $30", "a b"), "Move a to b, for $30");
        assert_eq!(filled("Say $1 and $2", "$2 x"), "Say $2 and x");
        assert_eq!(filled("Check my text.", "Dear all"), "Check my text.\n\nDear all");
        assert_eq!(filled("Check my text.", ""), "Check my text.");
        assert_eq!(split_front("---\r\ndescription: \"Mend it\"\r\nmodel: x\r\n---\r\nDo $1\r\n"), ("Mend it".into(), "Do $1".into()));
        assert_eq!(split_front("Do it"), (String::new(), "Do it".into()));
    }
    #[test]
    fn a_projects_commands_are_read_and_a_name_finds_the_newest_model() {
        let d = std::env::temp_dir().join(format!("qd-cmd-{}", std::process::id()));
        std::fs::create_dir_all(d.join(".claude/commands/git")).unwrap();
        std::fs::write(d.join(".claude/commands/Fix.md"), "Mend $ARGUMENTS").unwrap();
        std::fs::write(d.join(".claude/commands/git/tidy.md"), "---\ndescription: Tidy up\n---\nTidy it").unwrap();
        std::fs::write(d.join(".claude/commands/empty.md"), " ").unwrap();
        let l = of_folder(&d);
        assert!(l.len() == 2 && l.iter().any(|x| x.0 == "fix" && x.2 == "Mend $ARGUMENTS") && l.iter().any(|x| x.0 == "git:tidy" && x.1 == "Tidy up"), "{:?}", l);
        let _ = std::fs::remove_dir_all(&d);
        let m = |l: &str, r: bool| json!({"label": l, "id": l.to_lowercase().replace([' ', '.'], "-"), "provider": "claude", "ready": r});
        let list = [m("Opus 5.5", true), m("Opus 5.6", true), m("Haiku 5.5", true), m("Opus 5.10", false)];
        assert_eq!(model_like(&list, "opus").unwrap()["label"], json!("Opus 5.6"));
        assert_eq!(model_like(&list, "opus 5.5").unwrap()["label"], json!("Opus 5.5"));
        assert!(model_like(&list, "gpt").is_none() && model_like(&list, " ").is_none());
    }
}
