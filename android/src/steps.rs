// What a model did between two things it said, as one quiet line: "Read 3 files, ran a command". Tools have names only
// their makers know; here they get the words a person would use. Used by the phone app and by the window on the PC (src\ui).
use serde_json::Value;

/// one thing a model did: a tool's name and what it was used on (empty name: it thought)
#[derive(Clone, Debug, PartialEq)]
pub struct Did {
    pub tool: String,
    /// the file, command or question, short
    pub on: String,
    pub failed: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Think,
    Read,
    Look,
    Change,
    Make,
    Run,
    Test,
    Web,
    Page,
    Board,
    Ask,
    Hear,
    Sounds,
    Doc,
    Closer,
    Titles,
    Paint,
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
        "edit" | "multiedit" | "notebookedit" | "replace" | "apply_patch" => Kind::Change,
        "write" | "write_file" | "write_to_file" => Kind::Make,
        "bash" | "powershell" | "shell" | "run_shell_command" | "run_command" | "exec" | "bashoutput" | "killshell" => Kind::Run,
        "run_tests" => Kind::Test,
        "research" | "websearch" | "webfetch" | "web_search" | "web_fetch" | "google_web_search" => Kind::Web,
        "publish_page" | "show_page" => Kind::Page,
        "board_list" | "board_get" | "board_add" | "board_update" | "decision_log" | "propose_brief" | "contract_set" | "propose_rule" | "todowrite" | "todo_write" => Kind::Board,
        "delegate" | "fan_out" | "dispatch" | "ask" | "answer" | "escalate" | "sign_off" | "task" | "agent" | "order_holdout" | "holdout_accept" | "holdout_hint" => Kind::Ask,
        "listen" => Kind::Hear,
        "known_sounds" => Kind::Sounds,
        "open_document" | "ask_table" => Kind::Doc,
        "look_closer" => Kind::Closer,
        "subtitles" => Kind::Titles,
        "paint" => Kind::Paint,
        "remember" => Kind::Note,
        _ => Kind::Other,
    }
}
/// whose results these are, where what fills a model's context is told (src\context.rs)
#[allow(dead_code)]
pub fn sort(tool: &str) -> &'static str {
    match kind(tool) {
        Kind::Read | Kind::Doc => "Files it read",
        Kind::Look => "Searches",
        Kind::Run | Kind::Test => "Commands it ran",
        Kind::Web => "The web",
        Kind::Change | Kind::Make => "Files it changed",
        Kind::Ask => "Its team",
        Kind::Hear | Kind::Sounds | Kind::Titles => "Sound",
        Kind::Closer | Kind::Paint => "Pictures",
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
        Kind::Look => first(&["pattern", "query", "Query", "words", "name"]).or(path).or(first(&["file"]).map(name)).map(String::from),
        Kind::Run => first(&["command", "CommandLine", "cmd", "description"]).map(String::from),
        Kind::Web => first(&["question", "query", "url", "q", "prompt"]).map(String::from),
        Kind::Page | Kind::Board => first(&["title", "text", "name"]).map(String::from),
        Kind::Ask => first(&["role", "to", "subagent_type"]).map(|r| match first(&["task", "description", "text", "question", "prompt"]) {
            Some(t) => format!("{}: {}", r, t),
            None => r.to_string(),
        }),
        _ => path.map(|p| name(p).to_string()).or_else(|| first(&["file", "command", "query", "title", "text", "name"]).map(String::from)),
    };
    short(&t.unwrap_or_default(), 160)
}

/// where a step stands ("step 3 of 8"), kept behind what it is done on until it is over
pub fn at(on: &str, now: &str) -> String {
    format!("{}\u{1f}{}", on.split('\u{1f}').next().unwrap_or(""), short(now, 60))
}

/// the words for `n` times one kind of thing; `now`: it is happening
fn words(k: Kind, l: &[&Did], now: bool) -> String {
    let n = l.len();
    // the same file read twice is one file
    let mut names: Vec<&str> = l.iter().map(|d| d.on.as_str()).filter(|t| !t.is_empty()).collect();
    names.sort_unstable();
    names.dedup();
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
        // (what a running command is at, if that is known: "Downloading 1.2 of 3.4 GB")
        Kind::Run => match l.last().and_then(|d| d.on.split_once('\u{1f}')).map(|x| x.1).filter(|t| now && !t.is_empty()) {
            Some(t) => t.to_string(),
            None => times("Ran", "Running", "a command", "commands"),
        },
        Kind::Test => plain("Ran the tests", "Running the tests"),
        Kind::Web => plain("Looked it up on the web", "Looking it up on the web"),
        Kind::Page => times("Made", "Making", "a page", "pages"),
        Kind::Board => plain("Updated the board", "Updating the board"),
        Kind::Doc => files("Looked in", "Looking in"),
        Kind::Closer => files("Looked closely at", "Looking closely at"),
        Kind::Titles => files("Made subtitles for", "Making subtitles for"),
        Kind::Paint => {
            let l = l.last().map_or("", |d| d.on.as_str());
            let (what, at) = l.split_once('\u{1f}').unwrap_or((l, ""));
            match (now, at.starts_with("picture ")) {
                (false, _) if n > 1 => format!("Made pictures {} times", n),
                (false, _) => format!("Made {}", what),
                (true, true) => format!("Making {}", at),
                (true, false) => format!("Making {}{}{}", what, if at.is_empty() { "" } else { ", " }, at),
            }
        }
        Kind::Note => plain("Made a note", "Making a note"),
        Kind::Hear => plain("Listened to it", "Listening"),
        Kind::Sounds => plain("Looked at known sounds", "Looking at known sounds"),
        Kind::Ask => {
            let who: Vec<&str> = {
                let mut w: Vec<&str> = l.iter().filter_map(|d| d.on.split(':').next()).filter(|t| !t.is_empty() && t.len() < 24).collect();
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
        let w = words(*k, &of, false);
        if i == 0 {
            out = w;
        } else {
            let mut c = w.chars();
            let low = c.next().map(|x| x.to_lowercase().collect::<String>() + c.as_str()).unwrap_or_default();
            out = format!("{}, {}", out, low);
        }
    }
    if more {
        out.push_str(" and more");
    }
    out
}
/// one thing of the opened list: "Read cart.html"
pub fn one(d: &Did) -> String {
    let w = words(kind(&d.tool), &[d], false);
    match kind(&d.tool) {
        Kind::Read | Kind::Change | Kind::Make | Kind::Think | Kind::Test | Kind::Doc | Kind::Closer | Kind::Titles => w,
        Kind::Look | Kind::Hear | Kind::Sounds if !d.on.is_empty() => format!("{}: {}", w, short(&d.on, 90)),
        Kind::Run | Kind::Web | Kind::Page | Kind::Board if !d.on.is_empty() => format!("{}: {}", w, short(d.on.split('\u{1f}').next().unwrap_or(""), 90)),
        Kind::Ask => match d.on.split_once(':') {
            Some((_, t)) if !t.trim().is_empty() => format!("{}: {}", w, short(t, 90)),
            _ => w,
        },
        Kind::Other => format!("Used {}{}", d.tool, if d.on.is_empty() { String::new() } else { format!(": {}", short(&d.on, 90)) }),
        _ => w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn did(tool: &str, args: Value) -> Did {
        Did { tool: tool.into(), on: on(tool, &args), failed: false }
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
        assert_eq!(say(&l[..1], false), "Thought about it");
        assert_eq!(say_up_to(&l, false, 1), "Ran the tests and more");
        assert_eq!(say(&l[..1], true), "Thinking");
        assert_eq!(say(&[did("bash", json!({"command": "npm test"})), did("bash", json!({"command": "ls"}))], false), "Ran 2 commands");
        assert_eq!(say(&[], false), "");
    }
    #[test]
    fn tools_of_vabrik() {
        let l = [did("open_document", json!({"file": "sub\\sales.xlsx", "part": "2"})), did("mcp__vabrik__ask_table", json!({"file": "sales.xlsx", "sql": "select 1"}))];
        assert_eq!(say(&l, false), "Looked in sales.xlsx");
        assert_eq!(say(&l, true), "Looking in sales.xlsx");
        assert_eq!(one(&l[0]), "Looked in sales.xlsx");
        assert_eq!(one(&did("look_closer", json!({"file": "a.png"}))), "Looked closely at a.png");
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
    fn a_command_that_downloads_says_how_far_it_is() {
        let mut d = did("bash", json!({"command": "curl -o a.bin https://a.example/a.bin"}));
        assert_eq!(say(std::slice::from_ref(&d), true), "Running a command");
        d.on = at(&d.on, "Downloading 1.2 of 3.4 GB, about 2 min left");
        assert_eq!(say(std::slice::from_ref(&d), true), "Downloading 1.2 of 3.4 GB, about 2 min left");
        assert_eq!((one(&d), say(std::slice::from_ref(&d), false)), ("Ran a command: curl -o a.bin https://a.example/a.bin".into(), "Ran a command".into()));
        d.on = at(&d.on, "");
        assert_eq!(say(std::slice::from_ref(&d), true), "Running a command");
    }
    #[test]
    fn what_counts_comes_first_when_there_is_much() {
        let l = [did("ls", json!({})), did("read", json!({"path": "a"})), did("bash", json!({"command": "x"})), did("edit", json!({"path": "b.rs"})), did("mcp__od__publish_page", json!({"title": "Plan"}))];
        assert_eq!(say(&l, false), "Made a page, changed b.rs, ran a command and more");
    }
    #[test]
    fn the_team_has_names() {
        let d = did("delegate", json!({"role": "coder", "task": "write the cart page"}));
        assert_eq!(say(std::slice::from_ref(&d), false), "Worked with the coder");
        assert_eq!(one(&d), "Worked with the coder: write the cart page");
        assert_eq!(one(&did("bash", json!({"command": "npm test"}))), "Ran a command: npm test");
        assert_eq!(one(&did("frobnicate", json!({}))), "Used frobnicate");
        assert_eq!(say(&[did("frobnicate", json!({}))], false), "Used a tool");
    }
}
