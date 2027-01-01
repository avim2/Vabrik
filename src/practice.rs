// The practice project of the tutorial (ui/tour.rs) and the practice model that plays its team. Everything else is real: the chats, the cards,
// the board, the merge queue, the chain. Only the model's words are prepared, so it takes seconds, costs nothing, asks nobody outside and works
// on a PC without any model. It says so in its name.
//
// The model is a small server on this PC's own loopback address, there only while the tutorial runs, that speaks what llama.cpp speaks. It
// decides nothing by itself: what it says and which tool it calls follows from the message (`answer`).
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

pub const CARD: &str = "practice";
pub const NAME: &str = "Practice model";
pub const PROJECT: &str = "Practice project";
/// the prepared messages: the tutorial puts them into the message box
pub const FIRST: &str = "Write a short poem about a rainy garden into garden.txt.";
pub const TEAM: &str = "Make a page that shows which plants need water today.";
pub const CHAIN: &str = "Add a search box to the plant list. It should find a plant by a part of its name.";

const PLANTS: &str = "// The plants on the window sill, and how often each one gets water (in days)\nexport const plants = [\n  { name: \"Basil\", every: 1 },\n  { name: \"Fern\", every: 2 },\n  { name: \"Orchid\", every: 7 },\n  { name: \"Aloe\", every: 14 },\n];\n\n/** does this plant get water on that day? */\nexport const thirsty = (plant, day) => day % plant.every === 0;\n// (more functions go here)\n";
const TEST: &str = "// node test.mjs says for every check whether it passes\nimport * as p from \"./plants.mjs\";\nlet bad = 0;\nconst check = (name, ok) => {\n  console.log((ok ? \"PASS \" : \"FAIL \") + name);\n  if (!ok) bad = 1;\n};\ncheck(\"basil gets water every day\", p.thirsty(p.plants[0], 3));\ncheck(\"aloe waits for two weeks\", !p.thirsty(p.plants[3], 3));\n// (more checks go here)\nprocess.exit(bad);\n";
const PAGE: &str = "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width\">\n<title>My plants</title>\n<h1>My plants</h1>\n<!-- the search box goes here -->\n<p>Nothing here yet.</p>\n</html>\n";
const NOTES: &str = "What the page should show\n\n- the plants that need water today, first\n- the others under them, with the days that are left\n- large letters: it hangs in the kitchen\n";
const FILES: [(&str, &str); 5] = [
    ("plants.mjs", PLANTS),
    ("test.mjs", TEST),
    ("index.html", PAGE),
    ("notes.txt", NOTES),
    ("qchain.json", "{\n  \"test_cmd\": \"node test.mjs\",\n  \"test_files\": [\"test.mjs\"],\n  \"syntax\": { \".mjs\": \"node --check {file}\" },\n  \"untestable\": [\"index.html\"],\n  \"about\": \"a small page about house plants, in plain JavaScript\"\n}\n"),
];
/// the page the coder of the practice team makes
const MADE: &str = "<!doctype html>\n<html lang=\"en\">\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width\">\n<title>My plants</title>\n<style>\n  body { margin: 0; padding: 2rem; font: 1.4rem/1.5 system-ui, sans-serif; background: #f4f7ef; color: #22351f; }\n  h1 { margin: 0 0 1rem; }\n  li { list-style: none; margin: .5rem 0; padding: .7rem 1rem; border-radius: .6rem; background: #fff; }\n  ul { margin: 0; padding: 0; max-width: 28rem; }\n  .now { background: #cfe8f7; font-weight: 600; }\n</style>\n<h1>Water today</h1>\n<!-- the search box goes here -->\n<ul>\n  <li class=\"now\">Basil</li>\n  <li class=\"now\">Fern</li>\n  <li>Orchid, in 3 days</li>\n  <li>Aloe, in 10 days</li>\n</ul>\n</html>\n";
const POEM: &str = "Rain on the leaves,\nthe snails come out to see.\nThe roses hold the drops\nand give them to the bee.\n";

// ---------------------------------------------------------------- what it says
#[derive(Debug, Default, PartialEq)]
pub struct Said {
    think: String,
    text: String,
    call: Option<(String, Value)>,
}
fn says(t: &str) -> Said {
    Said { text: t.into(), ..Said::default() }
}
fn calls(t: &str, tool: &str, args: Value) -> Said {
    Said { text: t.into(), call: Some((tool.into(), args)), think: String::new() }
}
fn words(m: &Value) -> String {
    match &m["content"] {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join(" "),
        _ => String::new(),
    }
}
const PARTS: &str = "\n\nFiles changed: {}\nTests run: {}\nWhat I did NOT do: nothing is left\nOpen questions: none";
fn report(t: &str, files: &str, tests: &str) -> Said {
    says(&format!("{}{}", t, PARTS.replacen("{}", files, 1).replacen("{}", tests, 1)))
}
/// the new checks of the chain, and the function they are about
const NEW: &str = "check(\"find by a part of the name\", p.find?.(\"ern\").length === 1);\ncheck(\"find with small letters\", p.find?.(\"basil\").length === 1);\n// (more checks go here)";
const FIND_BAD: &str = "/** the plants whose name has this in it */\nexport const find = (part) => plants.filter((p) => p.name.includes(part));\n// (more functions go here)";
const FIND: &str = "/** the plants whose name has this in it, in large or small letters */\nexport const find = (part) => plants.filter((p) => p.name.toLowerCase().includes(part.toLowerCase()));\n// (more functions go here)";
const BOX: &str = "<input id=\"find\" type=\"search\" placeholder=\"Find a plant\">\n<script>\n  addEventListener(\"input\", (e) => document.querySelectorAll(\"li\").forEach((li) => (li.hidden = !li.textContent.toLowerCase().includes(e.target.value.toLowerCase()))));\n</script>";

/// `roles`: the practice project's roles by name, the coder and then the person's own
pub fn answer(msgs: &[Value], tools: &[String], roles: &[String]) -> Said {
    let at = msgs.iter().rposition(|m| m["role"] == json!("user"));
    let ask = at.map(|i| words(&msgs[i])).unwrap_or_default();
    let done = msgs[at.unwrap_or(0)..].iter().filter(|m| m["role"] == json!("tool")).count();
    let failed = msgs.last().is_some_and(|m| m["role"] == json!("tool") && words(m).to_lowercase().contains("not allowed"));
    let has = |t: &str| tools.iter().any(|x| x == t);
    let is = |t: &str| ask.contains(t);
    let edit = |file: &str, old: &str, new: &str| json!({"path": file, "edits": [{"oldText": old, "newText": new}]});
    // ---- beside the work
    if msgs.first().is_some_and(|m| words(m).contains("You answer on the side")) {
        return says("ASKED\nI am writing the poem now. The file comes right after it.");
    }
    // ---- chain mode: its questions, then its steps (chain\qchain.py)
    if tools.is_empty() {
        for (k, a) in [
            ("Restate it as behaviour", "Typing a part of a plant's name leaves only the plants whose name has it. Large and small letters make no difference."),
            ("Which files must change", "[\"plants.mjs\", \"index.html\"]"),
            ("List the changes needed in THIS file only", "- one new function or element, and nothing else"),
            ("new named checks to add to this file", "NAME find by a part of the name: \"ern\" finds the fern. NAME find with small letters: \"basil\" finds the basil. Both go at the end of the file."),
            ("Look ONLY for problems", "NONE"),
        ] {
            if is(k) {
                return says(a);
            }
        }
        if is("Turn this into an ordered plan") {
            let run = |l: &str| format!("node test.mjs 2>&1 | grep -qF '{}'", l);
            return says(&json!({"acceptance": {"behaviour": "a plant is found by a part of its name", "check": run("PASS find with small letters")}, "steps": [
                {"id": 1, "goal": "Add the checks: find by a part of the name, find with small letters", "files": ["test.mjs"], "check": run("FAIL find by a part of the name"), "depends_on": []},
                {"id": 2, "goal": "Add the function find to plants.mjs", "files": ["plants.mjs"], "check": run("PASS find with small letters"), "depends_on": [1]},
                {"id": 3, "goal": "Put the search box above the list", "files": ["index.html"], "check": "grep -qF 'Find a plant' index.html", "depends_on": [2]}
            ]}).to_string());
        }
    }
    if is("You are doing ONE step of a larger change") {
        let step = |file: &str, old: &str, new: &str, note: &str| if done == 0 { calls("", "edit", edit(file, old, new)) } else { says(&format!("NOTE: {}", note)) };
        return if is("Your step (1 of") {
            step("test.mjs", "// (more checks go here)", NEW, "two checks for the function find")
        } else if is("Your step (2 of") {
            // the first try forgets the small letters: its check fails, and the step is done again
            step("plants.mjs", "// (more functions go here)", if is("A previous attempt") { FIND } else { FIND_BAD }, "find(part) gives the plants whose name has that part")
        } else {
            step("index.html", "<!-- the search box goes here -->", BOX, "a search box above the list")
        };
    }
    if is("New checks were just added to") {
        return says("AUDIT: 0 problems");
    }
    // ---- a role of the practice team
    let role = |n: usize| roles.get(n).cloned().unwrap_or_else(|| "coder".into());
    if is("Read notes.txt and say") {
        return if done == 0 { calls("I'll read the notes.", "read", json!({"path": "notes.txt"})) } else { report("The page should show the plants that need water today first, then the others with the days that are left. It hangs in the kitchen, so the letters have to be large.", "none", "none") };
    }
    if is("Build index.html from this") {
        return match done {
            0 => calls("I'll write the page.", "write", json!({"path": "index.html", "content": MADE})),
            _ if failed => report("I was not allowed to write the page, so nothing was changed.", "none", "none"),
            _ => report("The page is built: the plants that need water today are at the top and in blue.", "index.html", "none, the page has nothing to run"),
        };
    }
    if is("Look at the new index.html") {
        return if done == 0 { calls("I'll look at it.", "read", json!({"path": "index.html"})) } else {
            let mut r = report("The order is right, the letters are large, and nothing is cut off on a phone.", "none", "none");
            r.text.push_str("\n\nVERDICT: APPROVE");
            r
        };
    }
    // ---- its architect
    if has("delegate") && is(TEAM) {
        let task = |t: &str, kind: &str, r: usize, d: &str| calls("", "board_add", json!({"title": t, "kind": kind, "role": role(r), "done": d}));
        let give = |t: &str, n: usize, r: usize, w: &str| calls(w, "delegate", json!({"role": role(r), "task": t, "board_id": format!("t-{}", n)}));
        return match done {
            0 => Said { think: "Three small tasks: read what is wanted, build it, and let somebody else look at it.".into(), text: "I'll split this into three tasks.".into(), ..task("Read what the page should show", "reading", 1, "every wish from the notes is named") },
            1 => task("Build the page", "code", 0, "today's plants are first and the letters are large"),
            2 => task("Look at the page with fresh eyes", "review", 2, "a clear yes or no"),
            3 => calls("", "decision_log", json!({"decision": "One page, with nothing to install", "reason": "it only hangs in the kitchen"})),
            4 => give("Read notes.txt and say what the page should show.", 1, 1, &format!("First the notes, for {}.", role(1))),
            5 => give("Build index.html from this: today's plants first, then the others with the days that are left, in large letters.", 2, 0, &format!("Now {} builds it.", role(0))),
            6 => give("Look at the new index.html: is the order right, and can it be read from far away?", 3, 2, &format!("And {} looks at it.", role(2))),
            7 => calls("", "publish_page", json!({"title": "Water today", "content": MADE, "about": "the new page, to look at"})),
            _ => says("The page is ready.\n\n- What it should show was read from your notes.\n- It is built, and it was looked at by another role.\n- The change waits under *Changes* until you take it.\n\nThe page itself is under *Pages*."),
        };
    }
    // ---- a plain chat
    if is(FIRST) && has("write") {
        return match done {
            0 => Said { think: "Four short lines are enough. Then I put them into the file.".into(), ..calls("Rain in the garden: I'll write four short lines and put them into the file.", "write", json!({"path": "garden.txt", "content": POEM})) },
            _ if failed => says("All right, I changed nothing. Ask again whenever you like."),
            _ => says(&format!("Done. It is in *garden.txt*:\n\n> {}", POEM.trim().replace('\n', "  \n> "))),
        };
    }
    says("I am the practice model of the tutorial, so I only know its own messages. Pick another model for a real answer.")
}

// ---------------------------------------------------------------- the server
fn chunk(delta: Value, end: Option<&str>) -> Value {
    json!({"id": "practice", "object": "chat.completion.chunk", "created": now_ms() / 1000, "model": CARD, "choices": [{"index": 0, "delta": delta, "finish_reason": end}]})
}
/// a few letters at a time, as a quick model writes
fn pieces(t: &str) -> Vec<String> {
    t.chars().collect::<Vec<_>>().chunks(5).map(|c| c.iter().collect()).collect()
}
/// one question and its answer. The end is told first, and the other side closes: an end without that can take the last words along
fn serve(s: TcpStream, roles: &dyn Fn() -> Vec<String>) -> std::io::Result<()> {
    let end = s.try_clone()?;
    let r = reply(s, roles);
    let _ = end.shutdown(std::net::Shutdown::Write);
    let _ = end.set_read_timeout(Some(Duration::from_secs(1)));
    let _ = std::io::copy(&mut end.take(64 << 10), &mut std::io::sink());
    r
}
fn reply(mut s: TcpStream, roles: &dyn Fn() -> Vec<String>) -> std::io::Result<()> {
    s.set_read_timeout(Some(Duration::from_secs(20)))?;
    let mut r = BufReader::new(s.try_clone()?);
    let (mut head, mut len) = (String::new(), 0usize);
    r.read_line(&mut head)?;
    loop {
        let mut l = String::new();
        if r.read_line(&mut l)? == 0 || l.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("content-length")) {
            let _ = k;
            len = v.trim().parse().unwrap_or(0);
        }
    }
    let whole = |s: &mut TcpStream, v: Value| {
        let b = v.to_string();
        s.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", b.len(), b).as_bytes())
    };
    if !head.starts_with("POST") {
        return whole(&mut s, json!({"status": "ok", "object": "list", "data": [{"id": CARD, "object": "model"}], "default_generation_settings": {"n_ctx": 32768}, "total_slots": 4}));
    }
    if len > 32 << 20 {
        return Ok(());
    }
    let mut b = vec![0u8; len];
    r.read_exact(&mut b)?;
    let q: Value = serde_json::from_slice(&b).unwrap_or_default();
    let msgs = q["messages"].as_array().cloned().unwrap_or_default();
    let tools: Vec<String> = q["tools"].as_array().into_iter().flatten().filter_map(|t| t["function"]["name"].as_str().map(String::from)).collect();
    let a = answer(&msgs, &tools, &roles());
    let used = json!({"prompt_tokens": len / 4, "completion_tokens": (a.text.len() + a.think.len()) / 4 + 1, "total_tokens": len / 4 + a.text.len() / 4 + 1});
    let id = format!("call_{}", rand_hex(6));
    if q["stream"] != json!(true) {
        return whole(&mut s, json!({"id": "practice", "object": "chat.completion", "model": CARD, "usage": used, "choices": [{"index": 0, "finish_reason": "stop", "message": {"role": "assistant", "content": a.text}}]}));
    }
    s.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n")?;
    let mut say = |v: Value| s.write_all(format!("data: {}\n\n", v).as_bytes()).and_then(|_| s.flush());
    say(chunk(json!({"role": "assistant", "content": ""}), None))?;
    let wait = Duration::from_millis(if cfg!(test) { 0 } else { 22 });
    for p in pieces(&a.think) {
        say(chunk(json!({"reasoning_content": p}), None))?;
        std::thread::sleep(wait);
    }
    for p in pieces(&a.text) {
        say(chunk(json!({"content": p}), None))?;
        std::thread::sleep(wait);
    }
    let end = match &a.call {
        Some((name, args)) => {
            say(chunk(json!({"tool_calls": [{"index": 0, "id": id, "type": "function", "function": {"name": name, "arguments": args.to_string()}}]}), None))?;
            "tool_calls"
        }
        None => "stop",
    };
    say(chunk(json!({}), Some(end)))?;
    say(json!({"id": "practice", "object": "chat.completion.chunk", "model": CARD, "choices": [], "usage": used}))?;
    s.write_all(b"data: [DONE]\n\n")
}

/// the practice model while it is there
#[derive(Default)]
pub struct Practice(Mutex<Option<u16>>);

fn card(port: u16) -> Value {
    json!({"id": CARD, "label": NAME, "description": "Plays the team of the tutorial with prepared answers. It is no real model.", "kind": "endpoint", "endpoint": {"baseUrl": format!("http://127.0.0.1:{}/v1", port)},
        "roles": ["executor", "planner", "judge"], "guard": {"budgetChars": 40000},
        "api": {"modelId": CARD, "contextWindow": 32768, "maxTokens": 8192, "reasoning": true, "thinkingLevels": ["off", "low", "medium", "high"], "effortDefault": "low"}})
}
impl Shared {
    fn practice_card(&self) -> PathBuf {
        self.cfg.cards.join(format!("{}.json", CARD))
    }
    pub fn practice_folder(&self) -> PathBuf {
        self.cfg.workspace.join("practice")
    }
    /// the practice project, if there is one: it is known by its folder
    pub fn practice_project(&self) -> Option<String> {
        let d = self.practice_folder();
        self.lock().projects.recs.iter().find(|(_, r)| same_path(Path::new(str_of(r, "folder")), &d)).map(|x| x.0.clone())
    }
    /// the practice model answers from now on, beside the model that is loaded: it needs no graphics card, so it never waits in
    /// the queue for one and takes nobody's place (sched.rs, chain.rs)
    pub fn practice_on(self: &Arc<Self>) -> Result<(), String> {
        let mut on = self.practice.0.lock().unwrap_or_else(|e| e.into_inner());
        if on.is_none() {
            let l = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| format!("The practice model could not start: {}", e))?;
            let port = l.local_addr().map_err(|e| e.to_string())?.port();
            write_json(&self.practice_card(), &card(port)).map_err(|e| e.to_string())?;
            *on = Some(port);
            let me: Weak<Shared> = Arc::downgrade(self);
            std::thread::spawn(move || {
                for s in l.incoming().flatten() {
                    let Some(be) = me.upgrade() else { return };
                    if *be.practice.0.lock().unwrap_or_else(|e| e.into_inner()) != Some(port) {
                        return;
                    }
                    std::thread::spawn(move || {
                        let roles = || be.practice_roles();
                        let _ = serve(s, &roles);
                    });
                }
            });
        }
        drop(on);
        self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        Ok(())
    }
    fn practice_roles(&self) -> Vec<String> {
        let pid = self.practice_project().unwrap_or_default();
        let c = self.lock();
        let r = c.projects.recs.get(&pid);
        let mut v: Vec<String> = r.and_then(|r| r["roster"].as_array()).into_iter().flatten().map(|r| str_of(r, "name").to_string()).collect();
        // (the coder first, then the others in their order)
        v.sort_by_key(|n| n != "coder");
        v
    }
    /// it is gone again, also when Vabrik was closed in the middle of the tutorial
    pub fn practice_off(&self) {
        let port = self.practice.0.lock().unwrap_or_else(|e| e.into_inner()).take();
        let _ = std::fs::remove_file(self.practice_card());
        if let Some(p) = port {
            // (it waits for a connection: this is one)
            let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], p).into(), Duration::from_millis(300));
            self.emit(json!({"t": "catalogue", "list": self.catalogue()}));
        }
    }
    /// the practice project's folder with its files, as they were at first
    pub fn practice_files(&self) -> Result<PathBuf, String> {
        let d = self.practice_folder();
        // (a folder of the person's own that happens to have this name is left alone)
        let other = std::fs::read_dir(&d).is_ok_and(|mut l| l.next().is_some()) && !std::fs::read_to_string(d.join("plants.mjs")).is_ok_and(|t| t.starts_with(&PLANTS[..40]));
        if other {
            return Err(format!("{} is a folder of your own, so the tutorial leaves it alone. Rename it to use the practice project.", d.display()));
        }
        std::fs::create_dir_all(&d).map_err(|e| e.to_string())?;
        for (n, t) in FILES {
            std::fs::write(d.join(n), t).map_err(|e| format!("{}: {}", n, e))?;
        }
        // (a role that writes works in a copy, and that needs Git)
        let git = |a: &[&str]| crate::chain::git(&self.cfg, a, &d).map(|_| ());
        if !d.join(".git").exists() {
            git(&["init", "-q", "-b", "main"])?;
        }
        git(&["add", "-A"])?;
        git(&["-c", "user.name=Vabrik", "-c", "user.email=practice@localhost", "-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty", "-m", "The practice project as it was at first"])?;
        Ok(d)
    }
    /// the project and everything that was made in it, with its chats and plans, and `chats`: those the tutorial began elsewhere. Only the
    /// folder of the practice project is deleted, and only by its own names; and the poem, where nobody changed it
    pub fn practice_remove(self: &Arc<Self>, chats: &[String]) -> Result<(), String> {
        let d = self.practice_folder();
        let pid = self.practice_project();
        let ours = |cwd: &str| same_path(Path::new(cwd), &d) || inside(Path::new(cwd), &d);
        for r in self.list_sessions() {
            let (id, cwd) = (str_of(&r, "id"), str_of(&r, "cwd"));
            let began = chats.iter().any(|c| c == id);
            if began {
                let poem = Path::new(cwd).join("garden.txt");
                if std::fs::read_to_string(&poem).is_ok_and(|t| t == POEM) {
                    let _ = std::fs::remove_file(&poem);
                }
            }
            if began || ours(cwd) || pid.as_ref().is_some_and(|p| str_of(&r, "project") == p) {
                self.session_delete(id, true)?;
            }
        }
        let plans: Vec<String> = self.lock().chains.recs.iter().filter(|(_, r)| ours(str_of(r, "cwd"))).map(|x| x.0.clone()).collect();
        for p in plans {
            self.chain_delete(&p)?;
        }
        if let Some(pid) = pid {
            self.project_delete(&pid)?;
        }
        // (a model that was at work there holds the folder until its program has ended)
        // (somebody's own folder of this name is left alone: it has not all of these)
        let mine = d.is_dir() && FILES.iter().all(|(n, _)| d.join(n).is_file());
        let until = Instant::now() + Duration::from_secs(8);
        while mine && d.is_dir() {
            match gone(&d) {
                Ok(()) => break,
                Err(e) if Instant::now() > until => return Err(format!("The practice folder could not be deleted: {}", e)),
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
        let mut c = self.lock();
        if let Some(l) = c.index["recent"].as_array_mut() {
            l.retain(|r| !r.as_str().is_some_and(ours));
        }
        self.save_index(&c);
        Ok(())
    }
}
/// a folder with what is in it; Git keeps some of its files read-only, and a link is never followed
fn gone(d: &Path) -> std::io::Result<()> {
    for e in std::fs::read_dir(d)?.flatten() {
        let (p, m) = (e.path(), e.metadata()?);
        if m.is_dir() && !m.is_symlink() {
            gone(&p)?;
        } else {
            let mut r = m.permissions();
            if r.readonly() {
                #[allow(clippy::permissions_set_readonly_false)]
                r.set_readonly(false);
                std::fs::set_permissions(&p, r)?;
            }
            std::fs::remove_file(&p).or_else(|_| std::fs::remove_dir(&p))?;
        }
    }
    std::fs::remove_dir(d)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn user(t: &str) -> Value {
        json!({"role": "user", "content": t})
    }
    fn tools() -> Vec<String> {
        ["read", "write", "edit", "bash", "delegate", "board_add", "publish_page"].map(String::from).to_vec()
    }
    /// what it says, call after call, as if every tool worked
    fn play(ask: &str, tools: &[String]) -> Vec<Said> {
        let (mut m, mut out) = (vec![json!({"role": "system", "content": "x"}), user(ask)], vec![]);
        loop {
            let a = answer(&m, tools, &["coder".into(), "dreamer".into(), "critic".into()]);
            let more = a.call.is_some();
            out.push(a);
            if !more {
                return out;
            }
            m.push(json!({"role": "assistant", "content": ""}));
            m.push(json!({"role": "tool", "content": "ok"}));
            assert!(out.len() < 20, "it never ends");
        }
    }
    #[test]
    fn the_team_has_the_persons_own_roles() {
        let p = play(&format!("{}\n", TEAM), &tools());
        let given: Vec<String> = p.iter().filter_map(|s| s.call.as_ref()).filter(|c| c.0 == "delegate").map(|c| str_of(&c.1, "role").to_string()).collect();
        assert_eq!(given, ["dreamer", "coder", "critic"]);
        assert_eq!(p.iter().filter(|s| s.call.as_ref().is_some_and(|c| c.0 == "board_add")).count(), 3);
        assert!(p.last().unwrap().text.contains("*Changes*"));
    }
    #[test]
    fn every_task_it_gives_is_one_it_can_play() {
        for s in play(TEAM, &tools()) {
            if let Some((_, a)) = s.call.filter(|c| c.0 == "delegate") {
                let r = play(str_of(&a, "task"), &tools());
                let last = &r.last().unwrap().text;
                assert!(r.len() == 2 && crate::board::DEFAULT_PARTS.iter().all(|p| last.contains(p)), "{}: {:?}", a, r);
            }
        }
    }
    #[test]
    fn a_no_is_taken_as_a_no() {
        let m = [user(FIRST), json!({"role": "assistant", "content": ""}), json!({"role": "tool", "content": "Not allowed by the owner."})];
        assert!(answer(&m, &tools(), &[]).text.contains("changed nothing"));
        assert!(answer(&[user("What is the time?")], &tools(), &[]).text.contains("practice model"));
    }
    #[test]
    fn its_changes_fit_its_files() {
        // the edits of the chain look for lines that are there exactly once, in the page as it was and as the coder makes it
        let file = |n: &str| FILES.iter().find(|f| f.0 == n).unwrap().1;
        for (ask, f) in [("Your step (1 of 3)", "test.mjs"), ("Your step (2 of 3)", "plants.mjs"), ("Your step (3 of 3)", "index.html")] {
            let a = answer(&[user(&format!("You are doing ONE step of a larger change. {}", ask))], &tools(), &[]);
            let (_, args) = a.call.unwrap();
            let old = str_of(&args["edits"][0], "oldText").to_string();
            assert_eq!((str_of(&args, "path"), file(f).matches(&old).count()), (f, 1));
            assert!(f != "index.html" || MADE.matches(&old).count() == 1);
        }
        assert!(crate::util::now_ms() > 0 && serde_json::from_str::<Value>(file("qchain.json")).is_ok());
    }
    #[test]
    fn it_answers_over_http_as_llama_cpp_does() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        // (for as long as the test runs: another program that looks for a free port may connect too)
        std::thread::spawn(move || l.incoming().flatten().for_each(|s| drop(serve(s, &|| vec![]))));
        let ask = |stream: bool| {
            let b = json!({"stream": stream, "messages": [user(FIRST)], "tools": [{"type": "function", "function": {"name": "write"}}]}).to_string();
            let mut s = TcpStream::connect(at).unwrap();
            s.write_all(format!("POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{}", b.len(), b).as_bytes()).unwrap();
            let mut t = String::new();
            s.read_to_string(&mut t).unwrap();
            t
        };
        let t = ask(true);
        assert!(t.contains("text/event-stream") && t.contains("garden.txt") && t.contains("\"finish_reason\":\"tool_calls\"") && t.trim_end().ends_with("data: [DONE]"), "{}", t);
        assert!(ask(false).contains("\"usage\""));
    }
}
