// vabrik for a terminal: the whole of Vabrik on a terminal's screen (tui), and single commands. It holds nothing itself: it finds the
// running Vabrik (or starts one without a window), asks it and shows what comes back. What a model may do is decided over there
// (src\ask.rs), never here.
#[path = "../../src/askname.rs"]
mod askname;
// (how a chat is put together from what Vabrik tells is the phone app's own: one way to read it, in two places)
#[allow(dead_code)]
#[path = "../../android/src/doing.rs"]
mod doing;
#[allow(dead_code)]
#[path = "../../android/src/flow.rs"]
mod flow;
#[allow(dead_code)]
#[path = "../../android/src/ink.rs"]
mod ink;
#[allow(dead_code)]
#[path = "../../android/src/steps.rs"]
mod steps;
#[allow(dead_code)]
#[path = "../../android/src/talk.rs"]
mod talk;
mod tui;

use serde_json::{Value, json};
use std::fs::File;
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const HELP: &str = "\
vabrik                       Vabrik in this terminal: chats, team, board, settings
vabrik \"<message>\"          the same, and begins with that message
vabrik -c                    goes on with the last chat of this folder
vabrik open                  opens Vabrik's window
vabrik ask \"<question>\"      asks a model and prints the answer
vabrik models                the models that can answer
vabrik chats                 the newest chats
vabrik cards                 what waits for your yes
vabrik yes 1, vabrik no 1    answers the first of them
vabrik team, vabrik board    who does what in a project (--project <name>)

In this terminal you can begin with --chat <id>, --project <name>, -m <model>,
--mode <mode> and --effort <level>. ? shows the keys.

With ask:
  -m, --model <name>         which model; a part of its name is enough
  -f, --folder <folder>      where it works (otherwise: the folder you are in)
      --no-folder            it works in no folder of yours
  -a, --attach <file>        a file or picture for it (more than once if you like)
      --mode <mode>          manual (asks before each change), edits (changes files
                             without asking), auto (works on its own in the folder)
                             or auto+ (never asks)
      --effort <level>       how long it thinks, for example low or high
      --project <name>       a chat in that project
  -c, --more                 goes on with the last question asked in this folder
      --chat <id>            goes on with that chat
  -q, --quiet                prints the answer and nothing else
      --json                 prints everything as lines of JSON
      --wait                 a card waits for your answer in Vabrik or on the phone

What is piped in goes along:   git diff | vabrik ask \"What could break here?\"
It ends with 0 if there is an answer, 1 if not, 2 if it was called wrongly and
3 if it was not allowed something because nobody was there to say yes.";

unsafe extern "system" {
    fn SetConsoleCtrlHandler(f: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
    fn GetStdHandle(which: u32) -> *mut core::ffi::c_void;
    fn GetConsoleProcessList(list: *mut u32, n: u32) -> u32;
    fn SetHandleInformation(h: *mut core::ffi::c_void, mask: u32, flags: u32) -> i32;
}
/// what is started from here outlives this program, so it must not hold on to where this one writes: whoever reads that
/// (`vabrik ask ... | clip`) would wait for the end of Vabrik, not of the answer
fn let_go() {
    for which in [-10i32, -11, -12] {
        // SAFETY: this program's own three ends; only whether a child gets them is changed
        unsafe { SetHandleInformation(GetStdHandle(which as u32), 1, 0) };
    }
}

struct Place {
    app: PathBuf,
    state: PathBuf,
}
/// Vabrik's own folder, from where this program lies
fn place() -> Option<Place> {
    let exe = std::env::current_exe().ok()?;
    let root = exe.ancestors().skip(1).find(|d| d.join("llmroot.py").is_file()).map(Path::to_path_buf);
    let named = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let app = named("QD_APP").or_else(|| root.as_ref().map(|r| r.join("desk").join("vabrik.exe"))).filter(|p| p.is_file())?;
    let state = named("QD_STATE").or_else(|| root.map(|r| r.join("app").join("state")))?;
    Some(Place { app, state })
}
fn open(name: &str) -> std::io::Result<File> {
    let end = Instant::now() + Duration::from_secs(5);
    loop {
        match std::fs::OpenOptions::new().read(true).write(true).open(name) {
            // (every end of the pipe is taken for a moment)
            Err(e) if e.raw_os_error() == Some(231) && Instant::now() < end => std::thread::sleep(Duration::from_millis(20)),
            r => return r,
        }
    }
}
/// the running Vabrik; where there is none, one without a window is started
fn reach(p: &Place, note: &dyn Fn(&str)) -> Result<File, String> {
    let name = askname::pipe_name(&p.state);
    if let Ok(f) = open(&name) {
        return Ok(f);
    }
    note("Vabrik is not open, so it is started without its window.");
    // (no window of its own, and it outlives this terminal)
    let_go();
    let mut ch = Command::new(&p.app).arg("--serve").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0800_0208).spawn().map_err(|e| format!("Vabrik does not start: {}", e))?;
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(f) = open(&name) {
            return Ok(f);
        }
        if let Ok(Some(c)) = ch.try_wait() {
            // (another terminal may have been quicker)
            std::thread::sleep(Duration::from_millis(300));
            return open(&name).map_err(|_| match c.code() {
                Some(3) => "Vabrik is open, but it is an older one that cannot be asked from a terminal. Close it and start it again.".into(),
                _ => "Vabrik ended right after it was started.".into(),
            });
        }
    }
    Err("Vabrik did not answer for 30 seconds.".into())
}
fn send(f: &mut File, v: &Value) -> Result<(), String> {
    f.write_all(format!("{}\n", v).as_bytes()).map_err(|e| format!("Vabrik does not listen: {}", e))
}
/// one request with one answer
fn once(name: &str, v: &Value) -> Result<Value, String> {
    let mut f = open(name).map_err(|e| format!("Vabrik is gone: {}", e))?;
    send(&mut f, v)?;
    answer(f)
}
fn answer(f: File) -> Result<Value, String> {
    let mut l = String::new();
    let _ = BufReader::new(f).read_line(&mut l);
    let v: Value = serde_json::from_str(&l).map_err(|_| "Vabrik gave no answer.".to_string())?;
    if v["ok"] == json!(true) { Ok(v) } else { Err(text(&v, "error")) }
}
fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// what Ctrl+C stops: the pipe's name and the question's ticket
static OPEN: Mutex<Option<(String, String)>> = Mutex::new(None);
unsafe extern "system" fn stop(_: u32) -> i32 {
    let o = OPEN.lock().map(|mut o| o.take()).unwrap_or(None);
    if let Some((name, ticket)) = o {
        let _ = once(&name, &json!({"op": "stop", "ticket": ticket}));
    }
    std::process::exit(130)
}

/// what was piped in. A pipe in which nothing comes is not waited for long
fn piped() -> Option<String> {
    if std::io::stdin().is_terminal() {
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let (mut b, mut one) = (vec![], [0u8; 65536]);
        let mut i = std::io::stdin();
        while let Ok(n) = i.read(&mut one) {
            if n == 0 || b.len() > 3 << 20 {
                break;
            }
            b.extend(&one[..n]);
            let _ = tx.send(None);
        }
        let _ = tx.send(Some(b));
    });
    let mut wait = Duration::from_secs(2);
    loop {
        match rx.recv_timeout(wait) {
            Ok(None) => wait = Duration::from_secs(120),
            Ok(Some(b)) => {
                let t = String::from_utf8_lossy(&b).trim().to_string();
                return (!t.is_empty()).then_some(t);
            }
            Err(_) => return None,
        }
    }
}
/// yes or no, from the person at this terminal (never from what was piped in)
fn yes() -> Option<bool> {
    let mut l = String::new();
    BufReader::new(File::open("CONIN$").ok()?).read_line(&mut l).ok().filter(|n| *n > 0)?;
    match l.trim().to_lowercase().as_str() {
        "y" | "yes" | "j" | "ja" => Some(true),
        _ => Some(false),
    }
}

struct Ask {
    req: Value,
    quiet: bool,
    json: bool,
    wait: bool,
}
fn wrong(t: &str) -> ! {
    eprintln!("{}\n\nvabrik help shows how it is used.", t);
    std::process::exit(2)
}
fn parse(args: &[String]) -> Ask {
    let mut a = Ask { req: json!({"op": "ask"}), quiet: false, json: false, wait: false };
    let here = std::env::current_dir().unwrap_or_default();
    let (mut words, mut files, mut folder, mut none) = (vec![], vec![], None, false);
    let mut i = 0;
    while i < args.len() {
        let k = args[i].as_str();
        let mut next = || {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| wrong(&format!("{} needs a word after it.", k)))
        };
        match k {
            "-m" | "--model" => a.req["model"] = json!(next()),
            "-f" | "--folder" => folder = Some(here.join(next())),
            "--no-folder" => none = true,
            "-a" | "--attach" => files.push(here.join(next())),
            "--mode" => a.req["mode"] = json!(next()),
            "--effort" => a.req["effort"] = json!(next()),
            "--project" => a.req["project"] = json!(next()),
            "--chat" => a.req["chat"] = json!(next()),
            "-c" | "--more" => a.req["more"] = json!(true),
            "-q" | "--quiet" => a.quiet = true,
            "--json" => a.json = true,
            "--wait" => a.wait = true,
            "--" => {
                words.extend(args[i + 1..].iter().cloned());
                break;
            }
            _ if k.starts_with('-') && k.len() > 1 && !k.contains(' ') => wrong(&format!("{} is not known here.", k)),
            _ => words.push(k.to_string()),
        }
        i += 1;
    }
    if let Some(f) = files.iter().find(|f| !f.is_file()) {
        wrong(&format!("There is no file {}.", f.display()));
    }
    if let Some(f) = folder.as_ref().filter(|f| !f.is_dir()) {
        wrong(&format!("There is no folder {}.", f.display()));
    }
    // the folder one stands in, but not one that holds everything of a person or of Windows
    let folder = folder.or_else(|| Some(here).filter(|h| !none && !broad(h)));
    if let Some(f) = folder.filter(|_| a.req["project"].is_null()) {
        let f = std::fs::canonicalize(&f).unwrap_or(f).to_string_lossy().into_owned();
        a.req["folder"] = json!(f.strip_prefix(r"\\?\UNC\").map(|r| format!(r"\\{}", r)).or_else(|| f.strip_prefix(r"\\?\").map(String::from)).unwrap_or(f));
    }
    let mut t = words.join(" ").trim().to_string();
    if let Some(p) = piped() {
        t = if t.is_empty() { p } else { format!("{}\n\n{}", t, p) };
    }
    if t.is_empty() && files.is_empty() {
        wrong("What is the question?");
    }
    a.req["text"] = json!(t);
    a.req["files"] = json!(files);
    a
}
fn broad(d: &Path) -> bool {
    let is = |k: &str| std::env::var_os(k).map(PathBuf::from).is_some_and(|p| !p.as_os_str().is_empty() && (p == d || p.starts_with(d)));
    let below = |k: &str| std::env::var_os(k).map(PathBuf::from).is_some_and(|p| !p.as_os_str().is_empty() && d.starts_with(&p));
    d.parent().is_none() || is("USERPROFILE") || below("SystemRoot")
}

/// what a model or a file wrote, for a terminal: no letter in it is a command to the terminal (its colours, its title, its clipboard)
/// ... and none turns the direction of what follows round, so that it reads as something else
fn safe(t: &str) -> String {
    t.chars().filter(|c| matches!(c, '\n' | '\t') || !c.is_control() && !matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).collect()
}
fn ask(p: &Place, args: &[String]) -> i32 {
    let a = parse(args);
    let loud = !a.quiet && !a.json;
    let note = |t: &str| {
        if loud {
            eprintln!("{}", safe(t));
        }
    };
    let name = askname::pipe_name(&p.state);
    let mut f = match reach(p, &note) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{}", e);
            return 1;
        }
    };
    if let Err(e) = send(&mut f, &a.req) {
        eprintln!("{}", e);
        return 1;
    }
    unsafe { SetConsoleCtrlHandler(Some(stop), 1) };
    // an answer that is read by a person appears while it is written; one that goes into a file or another program comes whole
    let live = !a.json && std::io::stdout().is_terminal();
    let person = std::io::stderr().is_terminal() && !a.json;
    let (mut ticket, mut refused, mut fresh, mut shown) = (String::new(), false, true, false);
    for l in BufReader::new(f).lines() {
        let Some(v) = l.ok().and_then(|l| serde_json::from_str::<Value>(&l).ok()) else { break };
        let t = text(&v, "t");
        if a.json && t != "alive" {
            let mut v = v.clone();
            v.as_object_mut().map(|m| m.remove("ticket"));
            println!("{}", v);
        }
        match t.as_str() {
            "chat" => {
                ticket = text(&v, "ticket");
                *OPEN.lock().unwrap() = Some((name.clone(), ticket.clone()));
                let how = match text(&v, "mode").as_str() { "auto" => "works on its own in the folder", "auto+" => "never asks", "edits" => "changes files without asking", _ => "asks before each change" };
                note(&format!("{}, in {}, {}.", text(&v, "model"), text(&v, "folder"), how));
                if let Some(h) = v["held"].as_str() {
                    note(h);
                }
            }
            "text" if live => {
                let t = text(&v, "text");
                let t = if fresh { t.trim_start() } else { &t };
                if !t.is_empty() {
                    (fresh, shown) = (false, true);
                    print!("{}", safe(t));
                    let _ = std::io::stdout().flush();
                }
            }
            "text_end" if live && !fresh => {
                println!();
                fresh = true;
            }
            "tool" => note(&format!("> {}", text(&v, "what"))),
            "made" => note(&format!("Made: {}", text(&v, "file"))),
            "note" => note(&text(&v, "text")),
            "card" => {
                let what = safe(&format!("{} {}", text(&v, "tool"), text(&v, "what")));
                if v["window"] == json!(true) {
                    eprintln!("Something in what would be sent looks secret. Answer that in Vabrik's window, where you see it.");
                    continue;
                }
                if a.wait && !person {
                    note(&format!("Waits for your yes in Vabrik or on the phone: {}", what));
                    continue;
                }
                let say = if person {
                    eprintln!("It wants to: {}", what);
                    v["warn"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).for_each(|w| eprintln!("Look closely: {}", safe(w)));
                    // (it would change Vabrik itself: what that means, in full)
                    if v["own"].is_object() {
                        eprintln!("\n  {}\n  {}\n", text(&v["own"], "title"), text(&v["own"], "text"));
                    }
                    eprint!("Allow it? (y/n) ");
                    yes()
                } else {
                    None
                };
                if say.is_none() {
                    refused = true;
                    eprintln!("Not allowed, because nobody is here to say yes: {}", what);
                }
                // (it may have been answered in the window meanwhile)
                if let Err(e) = once(&name, &json!({"op": "answer", "ticket": ticket, "id": v["id"], "allow": say == Some(true)})) {
                    note(&e);
                }
            }
            "end" => {
                *OPEN.lock().unwrap() = None;
                if v["ok"] != json!(true) {
                    if !a.json {
                        eprintln!("{}", safe(&text(&v, "error")));
                    }
                    return 1;
                }
                if !a.json && !(live && shown) {
                    let t = text(&v, "answer");
                    println!("{}", if live { safe(&t) } else { t });
                }
                return if refused { 3 } else { 0 };
            }
            _ => {}
        }
    }
    eprintln!("Vabrik ended before the answer was there.");
    1
}
fn list(p: &Place, what: &str) -> i32 {
    let r = reach(p, &|_| ()).and_then(|mut f| send(&mut f, &json!({"op": what})).and_then(|_| answer(f)));
    match r {
        Ok(v) => {
            for r in v[what].as_array().into_iter().flatten() {
                if what == "models" {
                    let n = text(r, "note");
                    println!("{:<44} {:<12} {}", text(r, "name"), text(r, "group"), if r["now"] == json!(true) { "loaded" } else { &n });
                } else {
                    println!("{}  {}", text(r, "id"), safe(&text(r, "title")));
                }
            }
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

/// does this console belong to this program alone, as after a double-click? Then there is no terminal to stay in
fn alone() -> bool {
    let mut l = [0u32; 4];
    // SAFETY: room for four numbers, and their count
    unsafe { GetConsoleProcessList(l.as_mut_ptr(), 4) == 1 }
}
/// Vabrik's window
fn window(p: &Place) -> bool {
    let_go();
    Command::new(&p.app).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(0x0000_0208).spawn().is_ok()
}
pub(crate) fn open_window() -> bool {
    place().is_some_and(|p| window(&p))
}
/// the folder one stands in, unless it holds everything of a person or of Windows
fn here() -> Option<PathBuf> {
    std::env::current_dir().ok().filter(|h| !broad(h))
}
/// Vabrik on this terminal's screen
fn screen(p: Place, args: &[String]) -> i32 {
    let mut b = tui::Begin { folder: here(), ..Default::default() };
    let mut words = vec![];
    let mut i = 0;
    while i < args.len() {
        let k = args[i].as_str();
        let mut next = || {
            i += 1;
            args.get(i).cloned().unwrap_or_else(|| wrong(&format!("{} needs a word after it.", k)))
        };
        match k {
            "-c" | "--more" | "--continue" => b.more = true,
            "--chat" | "-r" | "--resume" => b.chat = Some(next()),
            "--project" => b.project = Some(next()),
            "-m" | "--model" => b.model = Some(next()),
            "--mode" => b.mode = Some(next().to_lowercase()).map(|m| if ["manual", "edits", "auto", "auto+"].contains(&m.as_str()) { m } else { wrong("The modes are manual, edits, auto and auto+.") }),
            "--effort" => b.effort = Some(next().to_lowercase()),
            "-f" | "--folder" => {
                let f = std::env::current_dir().unwrap_or_default().join(next());
                if !f.is_dir() {
                    wrong(&format!("There is no folder {}.", f.display()));
                }
                // (as Windows writes it: a chat is found again by its folder)
                b.folder = Some(f.components().collect());
            }
            _ if k.starts_with('-') && !k.contains(' ') => wrong(&format!("{} is not known here.", k)),
            _ => words.push(k.to_string()),
        }
        i += 1;
    }
    b.text = Some(words.join(" ")).filter(|t| !t.trim().is_empty());
    // (a test's: without a terminal, and only beside a test's Vabrik)
    if let (Ok(size), true) = (std::env::var("QD_SCREEN"), std::env::var_os("QD_STATE").is_some()) {
        let n: Vec<usize> = size.split('x').filter_map(|x| x.parse().ok()).collect();
        return tui::play(p, b, (n.first().copied().unwrap_or(100), n.get(1).copied().unwrap_or(30)));
    }
    match tui::run(p, b) {
        Ok(t) => {
            if !t.is_empty() {
                println!("{}", t);
            }
            0
        }
        Err(e) => {
            eprintln!("{}", e);
            1
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let first = args.first().map(String::as_str).unwrap_or("");
    if matches!(first, "help" | "--help" | "-h" | "/?") {
        println!("{}", HELP);
        return;
    }
    let Some(p) = place() else {
        eprintln!("Vabrik is not where this program expects it (desk\\vabrik.exe beside its folder bin).");
        std::process::exit(1);
    };
    let code = match first {
        // (a double-click, or a script that has no screen to give: the window, as ever)
        "" if std::env::var_os("QD_SCREEN").is_none() && (alone() || !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal()) => i32::from(!window(&p)),
        "open" => i32::from(!window(&p)),
        "ask" => ask(&p, &args[1..]),
        "models" | "chats" => list(&p, first),
        "cards" | "yes" | "no" | "team" | "board" => tui::single(p, first, &args[1..]),
        // (one word that is no command is more likely a slip than a message)
        w if !w.starts_with('-') && args.len() == 1 && !w.contains(' ') => wrong(&format!("vabrik {} is not known.", first)),
        _ => screen(p, &args),
    };
    std::process::exit(code);
}
