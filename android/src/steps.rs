// What a model did between two things it said, as one quiet line: "Read 3 files, ran a command". Tools have names only
// their makers know; here they get the words a person would use. Used by the phone app and by the window on the PC (src\ui).
use crate::doing;
use serde_json::Value;

/// one thing a model did: a tool's name and what it was used on (empty name: it thought)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Did {
    pub tool: String,
    /// the file, command or question, short
    pub on: String,
    /// where the file lies, if it is one: three of one name in three folders are three
    pub path: String,
    /// what a command does, in a few words ("Install the packages"): the model's own, or worked out from the command (doing.rs)
    pub says: String,
    pub failed: bool,
    /// it was not allowed, or waits for a yes: nothing has happened
    pub not: bool,
    /// pictures it looked at: number, width, height
    pub pics: Vec<(String, u32, u32)>,
}
impl Did {
    /// a call as it was made
    pub fn of(tool: &str, args: &Value) -> Did {
        Did { tool: tool.into(), on: on(tool, args), path: place(tool, args), says: if kind(tool) == Kind::Run { doing::says(args) } else { String::new() }, ..Did::default() }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Think,
    Read,
    Look,
    Scout,
    Change,
    Make,
    Run,
    Test,
    Web,
    Page,
    Board,
    Ask,
    You,
    Later,
    Apps,
    Pc,
    Site,
    Skill,
    Hear,
    Sounds,
    Doc,
    Closer,
    Titles,
    Paint,
    Film,
    Note,
    Other,
}
fn kind(tool: &str) -> Kind {
    let t = tool.to_lowercase();
    let t = t.rsplit("__").next().unwrap_or(&t);
    match t {
        "" => Kind::Think,
        "read" | "notebookread" | "read_file" | "view_file" | "read_many_files" => Kind::Read,
        "grep" | "find" | "ls" | "glob" | "inspect" | "list_directory" | "list_dir" | "search_file_content" | "grep_search" | "toolsearch" | "code_map" | "find_passages" => Kind::Look,
        "scout" => Kind::Scout,
        "edit" | "multiedit" | "notebookedit" | "replace" | "apply_patch" => Kind::Change,
        "write" | "write_file" | "write_to_file" => Kind::Make,
        "bash" | "powershell" | "shell" | "run_shell_command" | "run_command" | "exec" | "bashoutput" | "killshell" => Kind::Run,
        "run_tests" => Kind::Test,
        "research" | "websearch" | "webfetch" | "web_search" | "web_fetch" | "google_web_search" => Kind::Web,
        "publish_page" | "show_page" => Kind::Page,
        "board_list" | "board_get" | "board_add" | "board_update" | "decision_log" | "propose_brief" | "contract_set" | "propose_rule" | "todowrite" | "todo_write" => Kind::Board,
        "delegate" | "fan_out" | "team_plan" | "team_wait" | "stop_work" | "dispatch" | "ask" | "answer" | "escalate" | "sign_off" | "task" | "agent" | "order_holdout" | "holdout_accept" | "holdout_hint" => Kind::Ask,
        "ask_owner" => Kind::You,
        "listen" => Kind::Hear,
        "known_sounds" => Kind::Sounds,
        "open_document" | "ask_table" => Kind::Doc,
        "look_closer" => Kind::Closer,
        "subtitles" => Kind::Titles,
        "paint" => Kind::Paint,
        "film" => Kind::Film,
        "remember" | "project_rule" | "note_user" => Kind::Note,
        "schedule" => Kind::Later,
        "apps" => Kind::Apps,
        "screen" => Kind::Pc,
        "browser" => Kind::Site,
        "skill" => Kind::Skill,
        _ => Kind::Other,
    }
}
/// whose results these are, where what fills a model's context is told (src\context.rs)
#[allow(dead_code)]
pub fn sort(tool: &str) -> &'static str {
    match kind(tool) {
        Kind::Read | Kind::Doc => "Files it read",
        Kind::Look | Kind::Scout => "Searches",
        Kind::Run | Kind::Test => "Commands it ran",
        Kind::Web => "The web",
        Kind::Change | Kind::Make => "Files it changed",
        Kind::Ask => "Its team",
        Kind::Hear | Kind::Sounds | Kind::Titles => "Sound",
        Kind::Closer | Kind::Paint | Kind::Film => "Pictures",
        _ => "Other tools",
    }
}
/// the last part of a path
fn name(p: &str) -> &str {
    p.trim_end_matches(['\\', '/']).rsplit(['\\', '/']).next().unwrap_or(p)
}
fn short(t: &str, n: usize) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > n { format!("{}\u{2026}", t.chars().take(n).collect::<String>().trim_end()) } else { t }
}

/// what a tool was used on, from its arguments
pub fn on(tool: &str, args: &Value) -> String {
    let first = |ks: &[&str]| ks.iter().find_map(|k| args.get(*k).and_then(Value::as_str)).filter(|t| !t.trim().is_empty());
    let path = first(&["path", "file_path", "filePath", "absolute_path", "TargetFile", "AbsolutePath", "notebook_path"]);
    let t = match kind(tool) {
        Kind::Read | Kind::Change | Kind::Make => path.map(|p| name(p).to_string()),
        Kind::Doc | Kind::Closer | Kind::Titles => first(&["file"]).map(|p| name(p).to_string()),
        // (with where it stands behind it while it is made: `at`)
        Kind::Paint => Some(match args["pictures"].as_u64() { Some(n) if n > 1 => format!("{} pictures", n), _ => "a picture".into() }),
        Kind::Film => Some(match args["clips"].as_u64() { Some(n) if n > 1 => format!("{} clips", n), _ => "a clip".into() }),
        Kind::Look => first(&["pattern", "query", "Query", "words", "name"]).or(path).or(first(&["file"]).map(name)).map(String::from),
        Kind::Run => first(&["command", "CommandLine", "cmd", "description"]).map(String::from),
        Kind::Scout => first(&["question"]).map(String::from),
        Kind::Web => first(&["question", "query", "url", "q", "prompt"]).map(String::from),
        Kind::Page | Kind::Board => first(&["title", "text", "name"]).map(String::from),
        Kind::You => first(&["question"]).map(String::from),
        // (a connected service, and what was done there: "GitHub: create issue")
        Kind::Apps => first(&["app"]).map(|a| match first(&["do"]) {
            Some(t) => format!("{}: {}", a, t.replace(['_', '-'], " ")),
            None => a.to_string(),
        }),
        // (the first step says it best: "press Save")
        Kind::Site => first(&["do", "page", "find"]).and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty())).map(|t| t.replace('"', "")),
        Kind::Pc => first(&["do", "window"]).and_then(|t| t.lines().map(str::trim).find(|l| !l.is_empty())).map(|t| t.replace('"', "")),
        // (with words of its own it is a new one)
        Kind::Skill => first(&["name"]).map(|n| if first(&["text"]).is_some() { format!("+{}", n.trim_start_matches('$')) } else { n.trim_start_matches('$').to_string() }),
        Kind::Ask => first(&["role", "to", "subagent_type"]).map(|r| match first(&["task", "description", "text", "question", "prompt"]) {
            Some(t) => format!("{}: {}", r, t),
            None => r.to_string(),
        }),
        _ => path.map(|p| name(p).to_string()).or_else(|| first(&["file", "command", "query", "title", "text", "name"]).map(String::from)),
    };
    // (a question is read to its end)
    short(&t.unwrap_or_default(), if kind(tool) == Kind::You { 600 } else { 160 })
}

/// where the file lies that a tool was used on, in one way of writing it
fn place(tool: &str, args: &Value) -> String {
    let ks: &[&str] = match kind(tool) {
        Kind::Read | Kind::Change | Kind::Make => &["path", "file_path", "filePath", "absolute_path", "TargetFile", "AbsolutePath", "notebook_path"],
        Kind::Doc | Kind::Closer | Kind::Titles => &["file"],
        _ => return String::new(),
    };
    let p = ks.iter().find_map(|k| args.get(*k).and_then(Value::as_str)).unwrap_or("").replace('\\', "/");
    p.trim_start_matches("./").trim_end_matches('/').to_string()
}
/// is this the tool that asks the owner? (some programs put a name in front of it)
pub fn asks(tool: &str) -> bool {
    kind(tool) == Kind::You
}
/// a question of the model and the owner's answer, out of the call of its tool (src\question.rs) and what came back
pub fn asked(tool: &str, args: &Value, back: &str) -> Option<(String, String)> {
    if kind(tool) != Kind::You {
        return None;
    }
    let q = args["question"].as_str()?.trim();
    let a = if let Some(t) = back.strip_prefix("The owner chose none of them and wrote: ") {
        t.to_string()
    } else if let Some(t) = back.strip_prefix("The owner chose ") {
        let (picks, words) = t.split_once(" and wrote: ").unwrap_or((t.trim_end_matches('.'), ""));
        let picks = picks.trim_matches('"').replace("\" and \"", ", ");
        if words.is_empty() { picks } else { format!("{}, {}", picks, words) }
    } else if back.starts_with("The owner leaves it") {
        "You decide".into()
    } else {
        "Not answered".into()
    };
    Some((q.to_string(), a))
}

/// where a step stands ("step 3 of 8"), kept behind what it is done on until it is over
pub fn at(on: &str, now: &str) -> String {
    format!("{}\u{1f}{}", on.split('\u{1f}').next().unwrap_or(""), short(now, 80))
}

/// the words for `n` times one kind of thing; `now`: it is happening
fn words(k: Kind, l: &[&Did], now: bool) -> String {
    let n = l.len();
    // the same file read twice is one file, however its place was written ("src/a.js" is the end of "D:/shop/src/a.js")
    let same = |a: &str, b: &str| a == b || a.strip_suffix(b).or(b.strip_suffix(a)).is_some_and(|x| x.ends_with('/'));
    let mut all: Vec<&&Did> = l.iter().filter(|d| !d.on.is_empty()).collect();
    all.sort_by_key(|d| (d.on.as_str(), std::cmp::Reverse(d.path.len())));
    let mut one: Vec<&&Did> = vec![];
    for d in all {
        if !one.iter().any(|x| x.on == d.on && same(&x.path, &d.path)) {
            one.push(d);
        }
    }
    let names: Vec<&str> = one.iter().map(|d| d.on.as_str()).collect();
    let files = |did: &str, doing: &str| {
        let v = if now { doing } else { did };
        match names.len() {
            0 if n == 1 => format!("{} a file", v),
            0 => format!("{} {} files", v, n),
            1 => format!("{} {}", v, short(names[0], 40)),
            m => format!("{} {} files", v, m),
        }
    };
    let times = |did: &str, doing: &str, one: &str, many: &str| format!("{} {}", if now { doing } else { did }, if n == 1 { one.to_string() } else { format!("{} {}", n, many) });
    let plain = |did: &str, doing: &str| (if now { doing } else { did }).to_string();
    match k {
        Kind::Think => plain("Thought about it", "Thinking"),
        Kind::Read => files("Read", "Reading"),
        Kind::Change => files("Changed", "Changing"),
        Kind::Make => files("Wrote", "Writing"),
        Kind::Look => plain("Looked around", "Looking around"),
        Kind::Scout => plain("Sent the scout", "The scout is looking"),
        // (what a running command is at, if that is known: "Downloading 1.2 of 3.4 GB")
        Kind::Run => match l.last().and_then(|d| d.on.split_once('\u{1f}')).map(|x| x.1).filter(|t| now && !t.is_empty()) {
            Some(t) => t.to_string(),
            None => ran(l, now),
        },
        Kind::Test => plain("Ran the tests", "Running the tests"),
        Kind::Web => plain("Looked it up on the web", "Looking it up on the web"),
        Kind::Page => times("Made", "Making", "a weave", "weaves"),
        Kind::Board => plain("Updated the board", "Updating the board"),
        Kind::Doc => files("Looked in", "Looking in"),
        Kind::Closer => files("Looked closely at", "Looking closely at"),
        Kind::Titles => files("Made subtitles for", "Making subtitles for"),
        Kind::Paint | Kind::Film => {
            let l = l.last().map_or("", |d| d.on.as_str());
            let (what, at) = l.split_once('\u{1f}').unwrap_or((l, ""));
            match (now, at.starts_with("picture ") || at.starts_with("clip ")) {
                (false, _) if n > 1 => format!("Made {} {} times", if k == Kind::Film { "clips" } else { "pictures" }, n),
                (false, _) => format!("Made {}", what),
                (true, true) => format!("Making {}", at),
                (true, false) => format!("Making {}{}{}", what, if at.is_empty() { "" } else { ", " }, at),
            }
        }
        Kind::Note => plain("Made a note", "Making a note"),
        Kind::Later => plain("Used the schedule", "Using the schedule"),
        Kind::Skill => match names[..] {
            [one] => match one.strip_prefix('+') {
                Some(n) => format!("{} the skill {}", if now { "Saving" } else { "Saved" }, short(n, 40)),
                None => format!("{} the skill {}", if now { "Reading" } else { "Read" }, short(one, 40)),
            },
            [] => plain("Looked at the skills", "Looking at the skills"),
            _ => plain("Used skills", "Using skills"),
        },
        Kind::Apps => match names[..] {
            [one] => format!("{} {}", if now { "Using" } else { "Used" }, short(one, 60)),
            _ => plain("Used your services", "Using your services"),
        },
        Kind::Site => match names[..] {
            [one] => format!("{} a website: {}", if now { "Using" } else { "Used" }, short(one, 60)),
            _ => plain("Used websites", "Using websites"),
        },
        Kind::Pc => match names[..] {
            [one] => format!("{} this PC: {}", if now { "Using" } else { "Used" }, short(one, 60)),
            _ => plain("Used this PC", "Using this PC"),
        },
        Kind::You => plain("Asked you", "Asking you"),
        Kind::Hear => plain("Listened to it", "Listening"),
        Kind::Sounds => plain("Looked at known sounds", "Looking at known sounds"),
        Kind::Ask => {
            let who: Vec<&str> = {
                let mut w: Vec<&str> = l.iter().filter_map(|d| d.on.split(':').next()).filter(|t| !t.is_empty() && t.len() < 24 && !t.contains(['{', '"'])).collect();
                w.dedup();
                w
            };
            match who[..] {
                [one] => format!("{} the {}", if now { "Working with" } else { "Worked with" }, one),
                _ => plain("Worked with the team", "Working with the team"),
            }
        }
        Kind::Other => times("Used", "Using", "a tool", "tools"),
    }
}

/// the same when it is over: what did not work, or was never allowed, is not told as done
fn over(k: Kind, l: &[&Did]) -> String {
    // (a command says so itself; tests that fail did run)
    if matches!(k, Kind::Run | Kind::Think) {
        return words(k, l, false);
    }
    let did: Vec<&Did> = l.iter().copied().filter(|d| !d.not && (!d.failed || k == Kind::Test)).collect();
    if !did.is_empty() {
        return words(k, &did, false);
    }
    let t = words(k, l, false);
    let (a, b) = t.split_once(' ').unwrap_or((&t, ""));
    let a = match a {
        "Read" => "read",
        "Saved" => "save",
        "Changed" => "change",
        "Wrote" => "write",
        "Looked" => "look",
        "Ran" => "run",
        "Made" => "make",
        "Updated" => "update",
        "Listened" => "listen",
        "Worked" => "work",
        "Used" => "use",
        _ => return t,
    };
    format!("{} to {} {}", if l.iter().all(|d| d.not) { "Asked" } else { "Tried" }, a, b).trim_end().to_string()
}

/// commands, by what they do: "Installed the packages and 4 more"
fn ran(l: &[&Did], now: bool) -> String {
    let told = |d: &Did| match (d.says.is_empty(), d.not, d.failed && !now) {
        (true, true, _) => "Asked to run a command".to_string(),
        (true, _, true) => "Tried to run a command".to_string(),
        (true, _, _) => (if now { "Running a command" } else { "Ran a command" }).to_string(),
        (_, true, _) => format!("Asked to {}", low(&d.says)),
        (_, _, true) => format!("Tried to {}", low(&d.says)),
        _ => doing::told(&d.says, now),
    };
    // (the one that matters most stands for them all, the last of several that matter alike; what did not run counts least)
    let Some(top) = l.iter().max_by_key(|d| if d.not { 0 } else { 1 + doing::weight(&d.on) }) else { return String::new() };
    let (first, same) = (told(top), l.iter().filter(|d| told(d) == told(top)).count());
    let mut rest: Vec<String> = l.iter().map(|d| told(d)).filter(|t| *t != first).collect();
    rest.dedup();
    match (l.len() - same, same) {
        (0, 1) => first,
        (0, n) if top.says.is_empty() && !top.not && !top.failed => format!("Ran {} commands", n),
        (0, n) => format!("{} {} times", first, n),
        (1, 1) => format!("{}, {}", first, low(&rest[0])),
        (n, _) => format!("{} and {} more", first, n),
    }
}
/// with a small first letter, to go on in a line (a name in capitals keeps them)
fn low(t: &str) -> String {
    let mut c = t.chars();
    match (c.next(), t.chars().nth(1)) {
        (Some(a), b) if b.is_none_or(|b| !b.is_uppercase()) => a.to_lowercase().collect::<String>() + c.as_str(),
        _ => t.to_string(),
    }
}
/// what a picture that a model looked at is called
pub fn pic_name(d: &Did) -> String {
    d.on.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or("picture").to_string()
}

/// a stretch of work in one line. `live`: the model is still at it, so the line says what it is doing at this moment
pub fn say(l: &[Did], live: bool) -> String {
    say_up_to(l, live, 3)
}
/// the same, naming at most so many kinds of work; the rest is "and more"
pub fn say_up_to(l: &[Did], live: bool, most: usize) -> String {
    if let (true, Some(d)) = (live, l.last()) {
        return words(kind(&d.tool), &[d], true);
    }
    let mut kinds: Vec<Kind> = vec![];
    for d in l {
        let k = kind(&d.tool);
        if !kinds.contains(&k) {
            kinds.push(k);
        }
    }
    // that it thought is only worth a word if it did nothing else
    if kinds.len() > 1 {
        kinds.retain(|k| *k != Kind::Think);
    }
    // (what counts most first when there is more than fits)
    if kinds.len() > most {
        kinds.sort_by_key(|k| match k {
            Kind::Page => 0,
            Kind::Make | Kind::Change => 1,
            Kind::Test => 2,
            Kind::Ask => 3,
            Kind::Web => 4,
            Kind::Run => 5,
            Kind::Read => 6,
            _ => 7,
        });
    }
    let more = kinds.len() > most;
    let mut out = String::new();
    for (i, k) in kinds.iter().take(most).enumerate() {
        let of: Vec<&Did> = l.iter().filter(|d| kind(&d.tool) == *k).collect();
        let w = over(*k, &of);
        if i == 0 {
            out = w;
        } else {
            out = format!("{}, {}", out, low(&w));
        }
    }
    if more {
        out.push_str(" and more");
    }
    out
}
/// one thing of the opened list: "Read cart.html"
/// What the owner wrote while the model worked, and its answer beside the work (src/aside.rs), the same on every device. Each
/// message stands in one place: in the queue while it waits, in the chat where the model got it, and here only when the answer
/// settled it. `moved`: it stands elsewhere, so here is only which one the answer is about
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Beside {
    pub moved: bool,
    btw: bool,
}
pub fn beside(v: &Value) -> Beside {
    let has = |k: &str| v.get(k).is_some_and(|x| !x.is_null());
    // (from before 0.2.3 nothing says which message it was)
    let moved = !has("btw") && has("qid") && v.get("then").and_then(Value::as_str).is_some_and(|t| !t.is_empty());
    Beside { moved, btw: has("btw") }
}
impl Beside {
    /// the person's words as they typed them: they stand in the chat as every message of theirs does
    pub fn said(&self, q: &str) -> String {
        if self.btw { format!("/btw {}", q) } else { q.into() }
    }
}
/// the line over an answer whose message stands elsewhere
pub fn about(q: &str) -> String {
    let q = q.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = q.chars().take(70).collect();
    format!("About your message \"{}{}\"", short.trim_end(), if short.len() < q.len() { "..." } else { "" })
}
pub fn one(d: &Did) -> String {
    let w = over(kind(&d.tool), &[d]);
    match kind(&d.tool) {
        Kind::Read | Kind::Change | Kind::Make | Kind::Think | Kind::Test | Kind::Doc | Kind::Closer | Kind::Titles => w,
        Kind::Look | Kind::Scout | Kind::Hear | Kind::Sounds if !d.on.is_empty() => format!("{}: {}", w, short(&d.on, 90)),
        Kind::Run | Kind::Web | Kind::Page | Kind::Board if !d.on.is_empty() => format!("{}: {}", w, short(d.on.split('\u{1f}').next().unwrap_or(""), 90)),
        Kind::Ask => match d.on.split_once(':') {
            Some((_, t)) if !t.trim().is_empty() => format!("{}: {}", w, short(t, 90)),
            _ => w,
        },
        Kind::Other => format!("{} {}{}", w.strip_suffix(" a tool").unwrap_or("Used"), d.tool, if d.on.is_empty() { String::new() } else { format!(": {}", short(&d.on, 90)) }),
        _ => w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn did(tool: &str, args: Value) -> Did {
        Did::of(tool, &args)
    }

    #[test]
    fn a_message_beside_the_work_stands_in_one_place() {
        let moved = |v: Value| beside(&v).moved;
        assert!(!moved(json!({"qid": "q1", "q": "How far?", "a": "Half."})) && !moved(json!({"qid": "q1", "a": "Half.", "then": "", "told": true})));
        // it stands above the box, or in the chat
        for then in ["in", "later", "stop"] {
            assert!(moved(json!({"qid": "q1", "then": then})) && moved(json!({"qid": "q1", "then": then, "off": 5})));
        }
        // one from an older version: which message it was is not known, so its words stay
        assert!(!moved(json!({"then": "in"})));
        assert_eq!((beside(&json!({"btw": true, "a": "x"})).said("How far?"), beside(&json!({"qid": "q1"})).said("How far?")), ("/btw How far?".into(), "How far?".into()));
        assert_eq!(about("Make it\n blue"), "About your message \"Make it blue\"");
        assert!(about(&"long words ".repeat(20)).ends_with("...\""));
    }
    #[test]
    fn work_in_plain_words() {
        let l = [
            did("", json!({})),
            did("read", json!({"path": "D:\\shop\\cart.html"})),
            did("read", json!({"path": "D:/shop/cart.html"})),
            did("Read", json!({"file_path": "/shop/pay.html"})),
            did("run_tests", json!({})),
        ];
        assert_eq!(say(&l, false), "Read 2 files, ran the tests");
        assert_eq!(say(&l, true), "Running the tests");
        assert_eq!(say(&l[..2], false), "Read cart.html");
        // (one name in three folders; and one file, by its whole place and by the end of it)
        assert_eq!(say(&["a/index.html", "b/index.html", "D:\\shop\\index.html"].map(|p| did("edit", json!({"path": p}))), false), "Changed 3 files");
        assert_eq!(say(&["shop/index.html", "./index.html", "D:\\shop\\index.html"].map(|p| did("edit", json!({"path": p}))), false), "Changed index.html");
        assert_eq!(say(&l[..1], false), "Thought about it");
        assert_eq!(say_up_to(&l, false, 1), "Ran the tests and more");
        assert_eq!(say(&l[..1], true), "Thinking");
        assert_eq!(say(&[did("bash", json!({"command": "npm test"})), did("bash", json!({"command": "ls"}))], false), "Ran the tests, listed the files");
        assert_eq!(say(&[], false), "");
    }
    #[test]
    fn tools_of_vabrik() {
        let l = [did("open_document", json!({"file": "sub\\sales.xlsx", "part": "2"})), did("mcp__vabrik__ask_table", json!({"file": "sales.xlsx", "sql": "select 1"}))];
        assert_eq!(say(&l, false), "Looked in sales.xlsx");
        assert_eq!(say(&l, true), "Looking in sales.xlsx");
        assert_eq!(one(&l[0]), "Looked in sales.xlsx");
        assert_eq!(one(&did("look_closer", json!({"file": "a.png"}))), "Looked closely at a.png");
        assert_eq!(one(&did("scout", json!({"question": "Where is the price worked out?"}))), "Sent the scout: Where is the price worked out?");
        assert_eq!(one(&did("apps", json!({"app": "GitHub", "do": "create_issue"}))), "Used GitHub: create issue");
        assert_eq!(one(&did("apps", json!({}))), "Used your services");
        assert_eq!(one(&did("screen", json!({"do": "\nopen Word\npress \"New\""}))), "Used this PC: open Word");
        assert_eq!(one(&did("screen", json!({}))), "Used this PC");
        assert_eq!(one(&did("browser", json!({"do": "open example.com\npress \"More\""}))), "Used a website: open example.com");
        assert_eq!(one(&did("skill", json!({"name": "release-notes"}))), "Read the skill release-notes");
        assert_eq!(one(&did("skill", json!({"name": "$release-notes", "about": "a", "text": "b"}))), "Saved the skill release-notes");
        assert_eq!(one(&did("subtitles", json!({"file": "talk.mp3", "save": true}))), "Made subtitles for talk.mp3");
        assert_eq!(one(&did("known_sounds", json!({"action": "search", "name": "pump"}))), "Looked at known sounds: pump");
        assert_eq!(one(&did("code_map", json!({"name": "open_door"}))), "Looked around: open_door");
        assert_eq!(one(&did("code_map", json!({"file": "src/door.rs"}))), "Looked around: door.rs");
    }
    #[test]
    fn a_picture_that_is_made() {
        let one_p = did("paint", json!({"words": "a boat", "size": "768x448", "pictures": 1}));
        let three = did("paint", json!({"words": "a boat", "pictures": 3}));
        assert_eq!((say(std::slice::from_ref(&one_p), true), one(&one_p)), ("Making a picture".into(), "Made a picture".into()));
        assert_eq!((say(std::slice::from_ref(&three), true), one(&three)), ("Making 3 pictures".into(), "Made 3 pictures".into()));
        let mut now = one_p.clone();
        now.on = at(&at(&now.on, "loading"), "step 3 of 8");
        assert_eq!((say(std::slice::from_ref(&now), true), one(&now)), ("Making a picture, step 3 of 8".into(), "Made a picture".into()));
        let mut now = three.clone();
        now.on = at(&now.on, "picture 2 of 3, step 1 of 8");
        assert_eq!((say(std::slice::from_ref(&now), true), one(&now)), ("Making picture 2 of 3, step 1 of 8".into(), "Made 3 pictures".into()));
        assert_eq!(say(&[one_p, three], false), "Made pictures 2 times");
    }
    #[test]
    fn a_clip_that_is_made() {
        let one_c = did("film", json!({"words": "a boat", "size": "1280x704", "seconds": 5, "clips": 1}));
        let two = did("film", json!({"words": "a boat", "clips": 2}));
        assert_eq!((say(std::slice::from_ref(&one_c), true), one(&one_c)), ("Making a clip".into(), "Made a clip".into()));
        let mut now = one_c.clone();
        now.on = at(&at(&now.on, "loading"), "step 3 of 8, about 2 min in all");
        assert_eq!((say(std::slice::from_ref(&now), true), one(&now)), ("Making a clip, step 3 of 8, about 2 min in all".into(), "Made a clip".into()));
        let mut now = two.clone();
        now.on = at(&now.on, "clip 2 of 2, adding detail");
        assert_eq!((say(std::slice::from_ref(&now), true), one(&now)), ("Making clip 2 of 2, adding detail".into(), "Made 2 clips".into()));
        assert_eq!(say(&[one_c, two], false), "Made clips 2 times");
    }
    #[test]
    fn a_command_that_downloads_says_how_far_it_is() {
        let mut d = did("bash", json!({"command": "curl -o a.bin https://a.example/a.bin"}));
        assert_eq!(say(std::slice::from_ref(&d), true), "Downloading a.bin");
        d.on = at(&d.on, "Downloading 1.2 of 3.4 GB, about 2 min left");
        assert_eq!(say(std::slice::from_ref(&d), true), "Downloading 1.2 of 3.4 GB, about 2 min left");
        assert_eq!((one(&d), say(std::slice::from_ref(&d), false)), ("Downloaded a.bin: curl -o a.bin https://a.example/a.bin".into(), "Downloaded a.bin".into()));
        d.on = at(&d.on, "");
        assert_eq!(say(std::slice::from_ref(&d), true), "Downloading a.bin");
    }
    #[test]
    fn what_counts_comes_first_when_there_is_much() {
        let l = [did("ls", json!({})), did("read", json!({"path": "a"})), did("bash", json!({"command": "x"})), did("edit", json!({"path": "b.rs"})), did("mcp__od__publish_page", json!({"title": "Plan"}))];
        assert_eq!(say(&l, false), "Made a weave, changed b.rs, ran x and more");
    }
    #[test]
    fn the_team_has_names() {
        let d = did("delegate", json!({"role": "coder", "task": "write the cart page"}));
        assert_eq!(say(std::slice::from_ref(&d), false), "Worked with the coder");
        // (what a tool was given is no name of a role)
        let raw = Did { on: "{\"why\":\"a game\"}".into(), ..d.clone() };
        assert_eq!(say(&[raw], false), "Worked with the team");
        assert_eq!(one(&d), "Worked with the coder: write the cart page");
        assert_eq!(one(&did("bash", json!({"command": "npm test"}))), "Ran the tests: npm test");
        assert_eq!(one(&did("frobnicate", json!({}))), "Used frobnicate");
        assert_eq!(say(&[did("frobnicate", json!({}))], false), "Used a tool");
    }
    #[test]
    fn a_command_says_what_it_does() {
        let run = |c: &str, w: &str| did("bash", json!({"command": c, "what": w}));
        let l = [run("npm ci", "Install the packages"), run("ls", ""), run("node a.js", "Start the shop"), run("cat x.txt", "")];
        assert_eq!(say(&l[..1], true), "Installing the packages");
        assert_eq!(say(&l[..1], false), "Installed the packages");
        assert_eq!(say(&l, false), "Installed the packages and 3 more");
        assert_eq!(one(&l[2]), "Started the shop: node a.js");
        // Claude's own words for it
        assert_eq!(one(&did("Bash", json!({"command": "git status", "description": "Show working tree status"}))), "Showed working tree status: git status");
        // what did not work, or never ran, is not told as done
        let mut d = l[0].clone();
        d.failed = true;
        assert_eq!((one(&d), say(std::slice::from_ref(&d), false)), ("Tried to install the packages: npm ci".into(), "Tried to install the packages".into()));
        d.not = true;
        assert_eq!(say(std::slice::from_ref(&d), false), "Asked to install the packages");
        assert_eq!(say(&[d, l[1].clone()], false), "Listed the files, asked to install the packages");
        // the same goes for a file, a page and everything else
        let gone = |tool: &str, args: Value, not: bool| Did { failed: true, not, ..did(tool, args) };
        let (w, r) = (gone("write", json!({"path": "D:/shop/cart.html"}), true), gone("read", json!({"path": "D:/shop/pay.html"}), false));
        assert_eq!((one(&w), say(std::slice::from_ref(&w), false)), ("Asked to write cart.html".into(), "Asked to write cart.html".into()));
        assert_eq!(one(&r), "Tried to read pay.html");
        assert_eq!(say(&[w.clone(), did("write", json!({"path": "D:/shop/menu.html"}))], false), "Wrote menu.html");
        assert_eq!(say(std::slice::from_ref(&w), true), "Writing cart.html");
        assert_eq!(one(&gone("odd_tool", json!({}), true)), "Asked to use odd_tool");
        assert_eq!(one(&gone("run_tests", json!({}), false)), "Ran the tests");
        // the same one again and again, and one that nobody can name
        assert_eq!(say(&[run("npm test", ""), run("npm test", "")], false), "Ran the tests 2 times");
        assert_eq!(say(&[run("$X", ""), run("$Y", "")], false), "Ran 2 commands");
    }
}
