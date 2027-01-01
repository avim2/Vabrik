// vabrik for a terminal: the whole of Vabrik on a terminal's screen (tui), and single commands. It holds nothing itself: it finds the
// running Vabrik (or starts one without a window), asks it and shows what comes back. What a model may do is decided over there
// (src\ask.rs), never here.
#[path = "../../src/atnames.rs"]
mod atnames;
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
#[path = "../../android/src/lines.rs"]
mod lines;
#[path = "../../android/src/steps.rs"]
mod steps;
#[allow(dead_code)]
#[path = "../../android/src/talk.rs"]
mod talk;
mod tui;
mod boxpc;
#[path = "../../src/boxunit.rs"]
#[allow(dead_code)]
mod boxunit;
#[cfg(windows)]
#[path = "os/win.rs"]
mod os;
#[cfg(unix)]
#[path = "os/linux.rs"]
mod os;

use serde_json::{Value, json};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{BufRead, BufReader, IsTerminal, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError, channel};
use std::time::{Duration, Instant};

use os::open;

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
vabrik --version             which version this is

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

struct Place {
    app: PathBuf,
    state: PathBuf,
}
/// Vabrik's own folder, from where this program lies
fn place() -> Option<Place> {
    let exe = std::env::current_exe().ok()?;
    let root = exe.ancestors().skip(1).find(|d| d.join("llmroot.py").is_file()).map(Path::to_path_buf);
    let named = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    let app = named("QD_APP").or_else(|| root.as_ref().map(|r| r.join("desk").join(os::PROGRAM))).filter(|p| p.is_file())?;
    let state = named("QD_STATE").or_else(|| root.map(|r| r.join("app").join("state")))?;
    Some(Place { app, state })
}
/// an update changes Vabrik's files right now. (One that was cut off long ago is finished by the next start)
fn updating(app: &Path) -> bool {
    let Some(f) = app.ancestors().nth(2).map(|r| r.join("installed.json")) else { return false };
    let new = std::fs::metadata(&f).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e < Duration::from_secs(600)));
    new && std::fs::read(&f).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["updating"] == json!(true))
}
/// the running Vabrik; where there is none, one without a window is started
fn reach(p: &Place, note: &dyn Fn(&str)) -> Result<File, String> {
    let name = askname::pipe_name(&p.state);
    let waits = |s: u64, on: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(s);
        loop {
            match open(&name) {
                Ok(f) => return Some(f),
                Err(_) if Instant::now() > end || !on() => return None,
                Err(_) => std::thread::sleep(Duration::from_millis(200)),
            }
        }
    };
    if let Ok(f) = open(&name) {
        return Ok(f);
    }
    // (an old one that is started now would hold on to the files that are being changed)
    if updating(&p.app) {
        note("Vabrik is being updated. This goes on when that is done.");
        if let Some(f) = waits(180, &|| updating(&p.app)) {
            return Ok(f);
        }
    }
    // where it runs all the time it is systemd's to start: one of this terminal's own would take its place, and end with the terminal
    if cfg!(unix) && boxunit::file().and_then(|f| f.1).is_some_and(|t| boxunit::runs(&t, &p.app)) {
        let _ = Command::new("systemctl").args(["--user", "start", boxunit::UNIT]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        return waits(30, &|| true).ok_or_else(|| "Vabrik runs all the time on this PC, but does not answer now. \"vabrik box\" says more.".into());
    }
    note("Vabrik is not open, so it is started without its window.");
    // (no window of its own, and it outlives this terminal)
    let mut ch = os::apart(Command::new(&p.app).arg("--serve").stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()), false).spawn().map_err(|e| format!("Vabrik does not start: {}", e))?;
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
        if let Ok(f) = open(&name) {
            return Ok(f);
        }
        if let Ok(Some(c)) = ch.try_wait() {
            // (another terminal may have been quicker, or the open one is only just starting, or closing)
            let till = Instant::now() + if c.code() == Some(3) { Duration::from_secs(8) } else { Duration::from_millis(300) };
            while Instant::now() < till {
                std::thread::sleep(Duration::from_millis(100));
                if let Ok(f) = open(&name) {
                    return Ok(f);
                }
            }
            return Err(match c.code() {
                Some(3) => "Vabrik is open but does not answer. Try again in a moment; if it stays so, close Vabrik and start it again.".into(),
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
/// printed; whoever read it (`| head`) may be gone by now, and that is no accident
pub(crate) fn put(t: &str) {
    let mut o = std::io::stdout().lock();
    if o.write_all(t.as_bytes()).and_then(|_| o.flush()).is_err() {
        std::process::exit(0);
    }
}
fn text(v: &Value, k: &str) -> String {
    v[k].as_str().unwrap_or("").to_string()
}

/// the code that Ctrl+C takes back (boxpc.rs): the pipe's name
pub(crate) static BACK: Mutex<Option<String>> = Mutex::new(None);
/// what Ctrl+C stops: the pipe's name and the question's ticket
static OPEN: Mutex<Option<(String, String)>> = Mutex::new(None);
pub(crate) fn stop() -> ! {
    if let Some(name) = BACK.lock().map(|mut b| b.take()).unwrap_or(None) {
        let _ = once(&name, &json!({"op": "box", "do": "hide"}));
    }
    let o = OPEN.lock().map(|mut o| o.take()).unwrap_or(None);
    if let Some((name, ticket)) = o {
        let _ = once(&name, &json!({"op": "stop", "ticket": ticket}));
    }
    std::process::exit(130)
}

/// this much may be piped in
const PIPED: usize = 3 << 20;
/// what was piped in. A pipe in which nothing comes is not waited for long. Half of it is worse than nothing: then it is an error
fn piped(quiet: bool) -> Result<Option<String>, String> {
    if std::io::stdin().is_terminal() {
        return Ok(None);
    }
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let (mut b, mut one) = (vec![], [0u8; 65536]);
        let mut i = std::io::stdin();
        while let Ok(n) = i.read(&mut one) {
            if n == 0 || b.len() > PIPED {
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
            Ok(Some(b)) if b.len() > PIPED => return Err("What is piped in is larger than 3 MB, so nothing was asked. Save it as a file and name that in your question.".into()),
            Ok(Some(b)) => {
                let t = String::from_utf8_lossy(&b).trim().to_string();
                return Ok((!t.is_empty()).then_some(t));
            }
            Err(_) if wait > Duration::from_secs(2) => return Err("What is piped in stopped in the middle for two minutes, so nothing was asked.".into()),
            Err(_) => {
                if !quiet {
                    eprintln!("Nothing came through the pipe, so the question goes without it.");
                }
                return Ok(None);
            }
        }
    }
}
/// what Vabrik says, and what the person at this terminal types (never what was piped in), side by side: a card that waits here can be
/// answered on another device meanwhile
struct Hears {
    rx: Receiver<Value>,
    /// what came while a card was open
    held: VecDeque<Value>,
    keys: Option<Receiver<Option<String>>>,
}
enum Said {
    Line(String),
    /// nobody is at this terminal
    Nobody,
    /// it was answered on another device, or its turn is over
    Elsewhere,
}
impl Hears {
    fn new(f: File) -> Hears {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            for l in BufReader::new(f).lines() {
                let Some(v) = l.ok().and_then(|l| serde_json::from_str::<Value>(&l).ok()) else { return };
                if tx.send(v).is_err() {
                    return;
                }
            }
        });
        Hears { rx, held: VecDeque::new(), keys: None }
    }
    fn next(&mut self) -> Option<Value> {
        self.held.pop_front().or_else(|| self.rx.recv().ok())
    }
    /// one line, as the answer to the card `id`, under these last words
    fn line(&mut self, id: &Value, ask: &str) -> Said {
        // (who still reads for an earlier card reads for this one)
        if self.keys.as_ref().is_none_or(|k| !matches!(k.try_recv(), Err(TryRecvError::Empty))) {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let mut l = String::new();
                let n = File::open(os::KEYS).ok().and_then(|f| BufReader::new(f).read_line(&mut l).ok());
                let _ = tx.send(n.filter(|n| *n > 0).map(|_| l));
            });
            self.keys = Some(rx);
        }
        // (typed before this stood there: no answer to it)
        os::forget_keys();
        eprint!("{}", ask);
        loop {
            match self.keys.as_ref().unwrap().recv_timeout(Duration::from_millis(100)) {
                Ok(Some(l)) => return Said::Line(l),
                Err(RecvTimeoutError::Timeout) => {}
                _ => return Said::Nobody,
            }
            loop {
                let v = match self.rx.try_recv() {
                    Ok(v) => v,
                    Err(TryRecvError::Empty) => break,
                    Err(_) => json!({"t": "gone"}),
                };
                let t = text(&v, "t");
                let over = matches!(t.as_str(), "end" | "gone") || t == "card_done" && v["id"] == *id;
                if t != "gone" {
                    self.held.push_back(v);
                }
                if over {
                    os::end_line();
                    eprintln!("\nThat was answered on another device, or the model does not wait for it any more.");
                    return Said::Elsewhere;
                }
            }
        }
    }
}
/// the question of a model on this terminal; its last words, behind which the answer is typed
fn question(q: &Value) -> String {
    eprintln!("\n{}", safe(&text(q, "question")));
    let l = q["choices"].as_array().cloned().unwrap_or_default();
    for (i, c) in l.iter().enumerate() {
        let n = text(c, "note");
        eprintln!("  {}  {}{}", i + 1, safe(&text(c, "label")), if n.is_empty() { String::new() } else { format!("  ({})", safe(&n)) });
    }
    format!("{}, your own words, or only Enter to leave it to the model: ", if q["several"] == json!(true) { "Numbers" } else { "A number" })
}
/// "2", "1 3" or "1, 3" are choices; everything else is words
fn picked(t: &str, n: usize, several: bool) -> Value {
    let p: Option<Vec<usize>> = t.split([' ', ',']).map(str::trim).filter(|x| !x.is_empty()).map(|x| x.parse().ok().filter(|i| (1..=n).contains(i)).map(|i: usize| i - 1)).collect();
    match p {
        Some(p) if p.len() < 2 || several => json!({"picks": p, "words": ""}),
        _ => json!({"picks": [], "words": t.trim()}),
    }
}
fn yes(l: &str) -> bool {
    matches!(l.trim().to_lowercase().as_str(), "y" | "yes" | "j" | "ja")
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
    let p = piped(a.quiet).unwrap_or_else(|e| {
        eprintln!("{}", e);
        std::process::exit(2)
    });
    if let Some(p) = p {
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
    d.parent().is_none() || is(os::HOME) || os::SYSTEM.iter().any(|p| d.starts_with(p)) || below("SystemRoot")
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
    os::on_break(stop);
    // an answer that is read by a person appears while it is written; one that goes into a file or another program comes whole
    let live = !a.json && std::io::stdout().is_terminal();
    let person = std::io::stderr().is_terminal() && !a.json;
    let (mut ticket, mut refused, mut fresh, mut shown) = (String::new(), false, true, false);
    let mut hears = Hears::new(f);
    while let Some(v) = hears.next() {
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
                let how = match text(&v, "mode").as_str() { "auto" | "itself" => "works on its own in the folder", "auto+" => "never asks", "edits" => "changes files without asking", _ => "asks before each change" };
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
                if v["window"] == json!(true) && !person && !a.wait {
                    refused = true;
                    eprintln!("Not sent, because something in it looks secret and nobody is here to look at it.");
                    if let Err(e) = once(&name, &json!({"op": "answer", "ticket": ticket, "id": v["id"], "allow": false})) {
                        note(&e);
                    }
                    continue;
                }
                if v["window"] == json!(true) {
                    eprintln!("Something in what would be sent looks secret. Answer that in Vabrik's window, where you see it.");
                    continue;
                }
                // (a question of the model: a number, or words of one's own; nobody here means no answer, and it goes on)
                if v["ask"].is_object() && !(a.wait && !person) {
                    let said = if person { hears.line(&v["id"], &question(&v["ask"])) } else { Said::Nobody };
                    let r = match said {
                        Said::Elsewhere => continue,
                        Said::Line(l) => json!({"op": "answer", "ticket": ticket, "id": v["id"], "a": picked(&l, v["ask"]["choices"].as_array().map_or(0, Vec::len), v["ask"]["several"] == json!(true))}),
                        Said::Nobody => json!({"op": "answer", "ticket": ticket, "id": v["id"], "allow": false}),
                    };
                    if let Err(e) = once(&name, &r) {
                        note(&e);
                    }
                    continue;
                }
                if a.wait && !person {
                    note(&format!("Waits for your yes in Vabrik or on the phone: {}", what));
                    continue;
                }
                let say = if person {
                    eprintln!("It wants to: {}", what);
                    v["warn"].as_array().into_iter().flatten().filter_map(|w| w.as_str()).for_each(|w| eprintln!("Look closely: {}", safe(w)));
                    tui::changed(&v["input"]).iter().for_each(|l| eprintln!("{}", safe(l)));
                    // (it would change Vabrik itself: what that means, in full)
                    if v["own"].is_object() {
                        eprintln!("\n  {}\n  {}\n", text(&v["own"], "title"), text(&v["own"], "text"));
                    }
                    match hears.line(&v["id"], "Allow it? (y/n) ") {
                        Said::Line(l) => Some(yes(&l)),
                        Said::Nobody => None,
                        Said::Elsewhere => continue,
                    }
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
                    return if refused { 3 } else { 1 };
                }
                if !a.json && !(live && shown) {
                    let t = text(&v, "answer");
                    put(&format!("{}\n", if live { safe(&t) } else { t }));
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
                    put(&format!("{:<44} {:<12} {}\n", safe(&text(r, "name")), safe(&text(r, "group")), if r["now"] == json!(true) { "loaded".into() } else { safe(&n) }));
                } else {
                    put(&format!("{}  {}\n", text(r, "id"), safe(&text(r, "title"))));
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

/// Vabrik's window
fn window(p: &Place) -> bool {
    os::apart(Command::new(&p.app).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()), true).spawn().is_ok()
}
pub(crate) fn open_window() -> bool {
    !os::no_screen() && place().is_some_and(|p| window(&p))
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
        if cfg!(unix) {
            println!("\nOn a PC without a screen:\n{}", boxpc::HELP);
        }
        return;
    }
    if matches!(first, "version" | "--version" | "-V") {
        println!("vabrik {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let Some(p) = place() else {
        eprintln!("Vabrik is not where this program expects it (desk/{} beside its folder bin).", os::PROGRAM);
        std::process::exit(1);
    };
    let code = match first {
        // (a double-click, or a script that has no screen to give: the window, as ever)
        "" if std::env::var_os("QD_SCREEN").is_none() && (os::alone() || !std::io::stdout().is_terminal() || !std::io::stdin().is_terminal()) => i32::from(!window(&p)),
        "open" if os::no_screen() => {
            eprintln!("There is no screen here for Vabrik's window. \"vabrik\" alone shows it in this terminal.");
            1
        }
        "open" => i32::from(!window(&p)),
        "ask" => ask(&p, &args[1..]),
        "models" | "chats" => list(&p, first),
        "box" => boxpc::run(&p, &args[1..]),
        "cards" | "yes" | "no" | "team" | "board" => tui::single(p, first, &args[1..]),
        // (one word that is no command is more likely a slip than a message)
        w if !w.starts_with('-') && args.len() == 1 && !w.contains(' ') => wrong(&format!("vabrik {} is not known.", first)),
        _ => screen(p, &args),
    };
    std::process::exit(code);
}

#[cfg(test)]
mod question_tests {
    use super::*;
    /// (it is told as Vabrik's own version)
    #[test]
    fn the_version_is_the_programs() {
        let app = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../Cargo.toml")).unwrap();
        assert!(app.contains(&format!("\nversion = \"{}\"", env!("CARGO_PKG_VERSION"))));
    }
    #[test]
    fn numbers_are_choices_and_the_rest_is_words() {
        assert_eq!(picked("2\n", 3, false), json!({"picks": [1], "words": ""}));
        assert_eq!(picked("1, 3\n", 3, true), json!({"picks": [0, 2], "words": ""}));
        assert_eq!(picked("\n", 3, false), json!({"picks": [], "words": ""}), "only Enter: the model decides");
        for (t, several) in [("1 2", false), ("4", true), ("two of them", true)] {
            assert_eq!(picked(t, 3, several), json!({"picks": [], "words": t}));
        }
    }
}
