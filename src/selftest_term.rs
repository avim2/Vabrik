// `vabrik ask` (ask.rs and cli): the real program for the terminal against the test's Vabrik with its stand-ins, and against one that has no
// window and is started by it. The program is built apart (cli\Cargo.toml); QD_CLI names another one.
use super::chats_t::{desk, desk_end, desk_env, flat};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::util::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn cli() -> Option<PathBuf> {
    let built = |d: &Path| d.join("cli").join("target").join("release").join(format!("vabrik{}", crate::os::EXE));
    let own = std::env::current_exe().ok()?.ancestors().map(built).find(|p| p.is_file());
    std::env::var_os("QD_CLI").map(PathBuf::from).or(own)
}
struct Said {
    code: i32,
    out: String,
    err: String,
}
struct Desk {
    cli: PathBuf,
    state: PathBuf,
    env: Vec<(String, String)>,
}
impl Desk {
    fn start(&self, args: &[&str], dir: &Path) -> std::io::Result<Child> {
        let mut c = Command::new(&self.cli);
        c.args(args).current_dir(dir).envs(self.env.iter().cloned()).env("QD_STATE", &self.state).env("QD_APP", std::env::current_exe()?);
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        crate::util::hidden(&mut c).spawn()
    }
    /// asked with `input` piped in (nothing: an empty pipe that ends)
    fn ask(&self, args: &[&str], dir: &Path, input: &str) -> Said {
        let mut ch = match self.start(args, dir) {
            Ok(c) => c,
            Err(e) => return Said { code: -1, out: String::new(), err: e.to_string() },
        };
        let _ = ch.stdin.take().unwrap().write_all(input.as_bytes());
        end(ch)
    }
}
fn end(ch: Child) -> Said {
    let id = ch.id();
    // (one that hangs is ended, so that the test says what it was)
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        if rx.recv_timeout(Duration::from_secs(60)) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            kill_tree(id);
        }
    });
    let o = ch.wait_with_output();
    drop(tx);
    let t = |b: &[u8]| String::from_utf8_lossy(b).replace("\r\n", "\n");
    o.map(|o| Said { code: o.status.code().unwrap_or(-1), out: t(&o.stdout), err: t(&o.stderr) }).unwrap_or(Said { code: -1, out: String::new(), err: "no output".into() })
}
fn show(s: &Said) -> String {
    format!("{} out {:?} err {:?}", s.code, s.out, s.err)
}

pub fn term_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let Some(cli) = cli() else {
        t.check("terminal: the program for the terminal is built (cli)", false, "cargo build --release --manifest-path cli/Cargo.toml");
        return;
    };
    let ab = base.join("term");
    let (be, rx, cfg) = desk(&ab, llm, &[]);
    let mut ev = Ev { rx, log: vec![] };
    let d = Desk { cli: cli.clone(), state: cfg.state_dir.clone(), env: vec![] };
    // (the terminal's program is a child of this one here: that alone does not make it a model's)
    unsafe { std::env::set_var("QD_ASK_CHILD", "1") };
    let on = be.ask_listen();
    t.check("terminal: Vabrik listens for one", on.is_ok(), format!("{:?}", on));
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(t, &be, &mut ev, &d, &ab)));
    if res.is_err() {
        t.check("terminal end-to-end ran without a panic", false, "panic");
    }
    desk_end(&be, pids);
    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| served(t, &cli, llm, &base.join("term2"))));
    if res.is_err() {
        t.check("terminal without a window ran without a panic", false, "panic");
    }
    unsafe { std::env::remove_var("QD_ASK_CHILD") };
}

fn run(t: &mut T, be: &Backend, ev: &mut Ev, d: &Desk, ab: &Path) {
    let dir = ab.join("ws").join("garden");
    let _ = std::fs::create_dir_all(&dir);
    let chats = || be.list_sessions().len();
    // ---- the answer, and nothing else, goes to where answers go
    let a = d.ask(&["ask", "-m", "sonnet", "Say it\n@say It is ready."], &dir, "");
    t.check("terminal: the answer goes to the output, what happens beside it to the other one", a.code == 0 && a.out == "It is ready.\n" && a.err.contains("garden") && a.err.contains("asks before each change") && !a.err.contains("It is ready"), show(&a));
    let q = d.ask(&["ask", "-q", "-m", "sonnet", "Say it\n@say Quiet."], &dir, "");
    t.check("terminal: --quiet says only the answer", q.code == 0 && q.out == "Quiet.\n" && q.err.is_empty(), show(&q));
    let row = be.list_sessions().iter().find(|r| str_of(r, "cwd").ends_with("garden")).cloned().unwrap_or_default();
    t.check("terminal: a question is an ordinary chat in Vabrik's list, in the folder one stood in", row.is_object() && chats() == 2, format!("{} of {}", row, chats()));
    // ---- it goes on, with what is piped in
    let m = d.ask(&["ask", "--more", "And this?\n@say Second."], &dir, "the piped words\n");
    let l = be.list_sessions().iter().filter_map(|r| be.chat_history(str_of(r, "id")).ok()).map(|h| flat(&h)).find(|l| l.iter().any(|x| x.contains("Second."))).unwrap_or_default();
    t.check("terminal: --more goes on in the newest chat of that folder, and what is piped in goes along", m.code == 0 && m.out == "Second.\n" && chats() == 2 && l.iter().any(|x| x.contains("Quiet.")) && l.iter().any(|x| x.contains("the piped words")), format!("{} {:?}", show(&m), l));
    let none = d.ask(&["ask", "--more", "Hm?"], &ab.join("ws"), "");
    t.check("terminal: --more where nothing was asked says so", none.code == 1 && none.err.contains("nothing to go on with"), show(&none));
    // ---- as lines of JSON
    let j = d.ask(&["ask", "--json", "-m", "sonnet", "Say it\n@say As data."], &dir, "");
    let l: Vec<Value> = j.out.lines().filter_map(|l| serde_json::from_str(l).ok()).collect();
    t.check("terminal: --json is one object a line and never names the ticket", j.code == 0 && l.len() == j.out.lines().count() && l.last().is_some_and(|v| v["answer"] == json!("As data.")) && !j.out.contains("ticket"), show(&j));
    // ---- which model
    let u = d.ask(&["ask", "-m", "nobody", "Hello"], &dir, "");
    let n = chats();
    t.check("terminal: a model nobody has is said, with those that are there", u.code == 1 && u.err.contains("no model called \"nobody\"") && u.err.contains("Slow Qwen"), show(&u));
    let l = d.ask(&["models"], &dir, "");
    t.check("terminal: the models are listed", l.code == 0 && l.out.contains("Slow Qwen") && l.out.contains("Claude"), show(&l));
    // ---- the folder that stays on this PC
    let b = d.ask(&["ask", "-m", "sonnet", "Hello\n@say LEAK"], &ab.join("ws").join("h1like").join("prog1"), "");
    t.check("terminal: a folder that stays on this PC is closed to a company's model here too, and leaves no chat", b.code == 1 && b.err.contains("stays on this PC") && b.out.is_empty() && chats() == n, format!("{} {}", show(&b), chats() - n));
    // ---- cards
    let f = dir.join("qd-test2.txt");
    let c = d.ask(&["ask", "-m", "fake-endpoint", "TOOLWRITE2 please"], &dir, "");
    t.check("terminal: with nobody there to say yes nothing is allowed, and the end says so", c.code == 3 && !f.exists() && c.err.contains("nobody is here to say yes") && c.err.contains("qd-test2.txt"), show(&c));
    // (only what comes from here on: the card of the question before is not this one's)
    ev.rx.try_iter().for_each(drop);
    let w = d.start(&["ask", "--wait", "-m", "fake-endpoint", "TOOLWRITE2 please"], &dir);
    let card = ev.wait(30000, |v| v["t"] == json!("approval"));
    std::thread::sleep(Duration::from_millis(700));
    let still = !f.exists();
    if let Some(c) = &card {
        let _ = be.session_approval(str_of(c, "sid"), str_of(c, "reqId"), true);
    }
    let w = w.map(end);
    t.check("terminal: --wait leaves the card to the window and the phone, and goes on after their yes", card.is_some() && still && f.exists() && w.as_ref().is_ok_and(|w| w.code == 0 && !w.out.is_empty()), format!("{} {} {:?}", card.is_some(), still, w.as_ref().map(show).ok()));
    let _ = std::fs::remove_file(&f);
    let e = d.ask(&["ask", "--mode", "edits", "-m", "fake-endpoint", "TOOLWRITE2 please"], &dir, "");
    t.check("terminal: --mode edits changes a file without a card", e.code == 0 && f.exists() && !e.err.contains("Not allowed"), show(&e));
    let x = d.ask(&["ask", "--mode", "everything", "Hello"], &dir, "");
    t.check("terminal: a mode that does not exist is refused", x.code == 1 && x.err.contains("manual, edits, auto and auto+"), show(&x));
    // ---- a terminal that is closed takes its question with it
    ev.rx.try_iter().for_each(drop);
    let g = d.start(&["ask", "-m", "sonnet", "Long\n@sleep 20000\n@say NEVER"], &dir);
    let busy = ev.wait(20000, |v| v["t"] == json!("working") && v["on"] == json!(true));
    let sid = busy.as_ref().map(|v| str_of(v, "sid").to_string()).unwrap_or_default();
    std::thread::sleep(Duration::from_millis(500));
    if let Ok(mut g) = g {
        let _ = g.kill();
        let _ = g.wait();
    }
    let calm = wait_until(9000, || be.chat_history(&sid).is_ok_and(|h| h["streaming"] == json!(false)));
    t.check("terminal: when the terminal is closed its model stops", busy.is_some() && calm, format!("{} {}", busy.is_some(), calm));
    // ---- the chat is deleted in the window while the terminal waits: the question ends, and says so
    ev.rx.try_iter().for_each(drop);
    let g = d.start(&["ask", "-m", "sonnet", "Long\n@sleep 30000\n@say NEVER"], &dir);
    let sid = ev.wait(20000, |v| v["t"] == json!("working") && v["on"] == json!(true)).map(|v| str_of(&v, "sid").to_string()).unwrap_or_default();
    std::thread::sleep(Duration::from_millis(500));
    let (gone, t0) = (be.session_delete(&sid, true), Instant::now());
    let g = g.map(|mut g| {
        drop(g.stdin.take());
        end(g)
    });
    let ms = t0.elapsed().as_millis();
    t.check("terminal: a question whose chat is deleted ends", gone.is_ok() && !sid.is_empty() && ms < 15_000 && g.as_ref().is_ok_and(|g| g.code == 1 && g.out.is_empty() && !g.err.is_empty()), format!("{} ms {:?}", ms, g.as_ref().map(show).ok()));
    // ---- never a way round Vabrik for a model that it runs
    let mut held = None;
    if let Ok(mut c) = d.start(&["ask", "-m", "sonnet", "Hello\n@say ROUND"], &dir) {
        // (it asks only when its input has ended: until then it becomes one of those Vabrik runs for a model)
        let tied = crate::store::tie_to_app(c.id());
        drop(c.stdin.take());
        held = Some((tied, end(c)));
    }
    let n = chats();
    t.check("terminal: a program that Vabrik runs for a model gets no answer", held.as_ref().is_some_and(|(tied, s)| *tied && s.code == 1 && s.err.contains("cannot ask through Vabrik") && s.out.is_empty()), format!("{:?}", held.as_ref().map(|h| show(&h.1))));
    unsafe { std::env::remove_var("QD_ASK_CHILD") };
    let c = d.ask(&["ask", "-m", "sonnet", "Hello\n@say CHILD"], &dir, "");
    unsafe { std::env::set_var("QD_ASK_CHILD", "1") };
    t.check("terminal: nor does anything else that was started from inside Vabrik", c.code == 1 && c.err.contains("cannot ask through Vabrik") && chats() == n, show(&c));
    // ---- what is not for a terminal
    let name = crate::askname::pipe_name(&d.state);
    let raw = |v: Value| {
        use std::io::BufRead;
        let mut f = crate::os::to_door(&name).ok()?;
        f.write_all(format!("{}\n", v).as_bytes()).ok()?;
        let mut l = String::new();
        std::io::BufReader::new(f).read_line(&mut l).ok()?;
        serde_json::from_str::<Value>(&l).ok()
    };
    let no = |v: &Option<Value>, w: &str| v.as_ref().is_some_and(|v| v["ok"] == json!(false) && str_of(v, "error").contains(w));
    let (s, l, o) = (raw(json!({"op": "settings"})), raw(json!({"op": "leave"})), raw(json!({"op": "answer", "ticket": "guess", "id": "x", "allow": true})));
    t.check("terminal: settings, an end of Vabrik and the card of another question are not to be had there", no(&s, "not something") && no(&l, "has its window") && no(&o, "is over"), format!("{:?} {:?} {:?}", s, l, o));
    screen(t, be, ev, d, ab, &raw);
    let sec = be.ask_secret_test();
    t.check("terminal: what looks secret is let go only in the window", sec.as_ref().is_err_and(|e| e.contains("Vabrik's window")), format!("{:?}", sec));
}

/// Vabrik on a terminal's screen (termdesk.rs, cli\src\tui): the real program, played without a terminal (play.rs)
fn screen(t: &mut T, be: &Backend, ev: &mut Ev, d: &Desk, ab: &Path, raw: &dyn Fn(Value) -> Option<Value>) {
    let s = Desk { cli: d.cli.clone(), state: d.state.clone(), env: vec![("QD_SCREEN".into(), "100x32".into())] };
    let dir = ab.join("ws").join("kiosk");
    let _ = std::fs::create_dir_all(&dir);
    let play = |args: &[&str], l: &[&str]| s.ask(args, &dir, &(l.join("\n") + "\n"));
    // ---- a chat: a message, its answer, on with it another day
    let a = play(&["-m", "sonnet"], &["until Sonnet", "paste Say it\\n@say From the **screen**.", "key enter", "until From the screen.", "until Write a message", "key ctrl+n", "until Lately", "until Say it"]);
    let row = be.list_sessions().iter().find(|r| str_of(r, "cwd").ends_with("kiosk")).cloned().unwrap_or_default();
    t.check("terminal screen: a message is answered there, as an ordinary chat in the folder one stood in", a.code == 0 && row["model"]["label"].as_str().is_some_and(|m| m.contains("Sonnet")), show(&a));
    let b = play(&["-c", "And this?\n@say Second one."], &["until Second one.", "until From the screen."]);
    let n = be.list_sessions().iter().filter(|r| str_of(r, "cwd").ends_with("kiosk")).count();
    t.check("terminal screen: -c goes on in the last chat of the folder", b.code == 0 && n == 1, format!("{} {}", n, show(&b)));
    // ---- cards: a no, then a yes
    let f = dir.join("qd-test2.txt");
    let no = play(&["-m", "fake-endpoint", "TOOLWRITE2 please"], &["until y yes", "wait 800", "key n", "until Asked to write qd-test2.txt"]);
    let kept = !f.exists();
    let yes = play(&["-c", "TOOLWRITE2 again"], &["until y yes", "wait 800", "key y", "until Wrote qd-test2.txt"]);
    t.check("terminal screen: a card is answered with y or n; what was refused did not happen and is not told as done", no.code == 0 && kept && yes.code == 0 && f.exists(), format!("{} {} no {} yes {}", kept, f.exists(), show(&no), show(&yes)));
    console(t, be, d, &dir);
    // ---- a project that is not shown on other devices, in a folder that stays on this PC
    let home = ab.join("ws").join("h1like").join("prog1");
    let p = be.project_create("Kept here", &home.to_string_lossy(), &json!({"provider": "local", "id": "fake-endpoint"}), None).unwrap_or_default();
    let pid = str_of(&p, "id").to_string();
    let v = play(&["--project", "kept", "Hello there"], &["until Reply-", "until Kept here", "key alt+2", "until architect", "key alt+3", "key n", "type Paint the door", "key enter", "until Paint the door", "key alt+7", "until Permissions"]);
    let board = be.project_get(&pid).map(|p| p["board"].to_string()).unwrap_or_default();
    t.check("terminal screen: this PC's own person sees a project that other devices do not, with its team and its board", v.code == 0 && board.contains("Paint the door"), format!("{} {}", board, show(&v)));
    t.check("terminal screen: and other devices see it no more than before", !be.phone_show_of(&be.project_get(&pid).unwrap_or_default()) && !crate::termdesk::here(), "");
    // ---- the same as words for programs
    let (c, y) = (d.ask(&["board", "--project", "kept", "--json"], &dir, ""), d.ask(&["yes", "1"], &dir, ""));
    let c: Value = serde_json::from_str(&c.out).unwrap_or_default();
    t.check("terminal: the board as JSON", c["tasks"].as_array().is_some_and(|l| l.iter().any(|x| x["title"] == json!("Paint the door"))) && c.get("ok").is_none(), c.to_string());
    t.check("terminal: a card is not answered by a program", y.code == 1 && y.err.contains("by a person"), show(&y));
    // ---- what it cannot ask for
    use std::io::BufRead;
    let name = crate::askname::pipe_name(&d.state);
    let held = crate::os::to_door(&name).ok().and_then(|mut f| {
        f.write_all(b"{\"op\": \"desk\"}\n").ok()?;
        let mut l = String::new();
        let mut r = std::io::BufReader::new(f);
        r.read_line(&mut l).ok()?;
        Some((serde_json::from_str::<Value>(&l).ok()?, r))
    });
    let ticket = held.as_ref().map(|h| str_of(&h.0, "ticket").to_string()).unwrap_or_default();
    let ask = |ticket: &str, req: Value| raw(json!({"op": "do", "ticket": ticket, "req": req})).unwrap_or_default();
    let fine = ask(&ticket, json!({"op": "sessions"}));
    t.check("terminal screen: its connection says the colours of the owner's look and has a ticket of its own", held.as_ref().is_some_and(|h| h.0["look"]["colours"]["WAIT"].is_u64()) && ticket.len() >= 32 && fine["ok"] == json!(true), fine["error"].to_string());
    let shut: Vec<&str> = ["hear", "push_token", "upload", "file", "look_set", "log", "keys", "signin", "quit"].into_iter().filter(|o| ask(&ticket, json!({"op": o}))["ok"] != json!(false)).collect();
    t.check("terminal screen: what belongs to a phone or to the window is not to be had there", shut.is_empty(), format!("{:?}", shut));
    let (g, none) = (ask("guess", json!({"op": "needs"})), ask("", json!({"op": "needs"})));
    drop(held);
    let shut = wait_until(6000, || ask(&ticket, json!({"op": "needs"}))["ok"] == json!(false));
    t.check("terminal screen: without the ticket of an open screen nothing is answered, and a closed one is none", g["ok"] == json!(false) && none["ok"] == json!(false) && shut, format!("{} {} {}", g, none, shut));
    // ---- never a way round Vabrik for a model that it runs
    if let Ok(mut c) = s.start(&["-m", "sonnet", "Hello\n@say AROUND"], &dir) {
        let tied = crate::store::tie_to_app(c.id());
        if let Some(mut i) = c.stdin.take() {
            let _ = i.write_all(b"until itself\n");
        }
        let c = end(c);
        t.check("terminal screen: a program that Vabrik runs for a model gets none of it", tied && !c.out.contains("AROUND") && !be.list_sessions().iter().any(|r| r["title"].as_str().is_some_and(|x| x.contains("AROUND"))), format!("{} {}", tied, show(&c)));
    }
    ev.rx.try_iter().for_each(drop);
}

/// in a real console of Windows, with real keys
fn console(t: &mut T, be: &Backend, d: &Desk, dir: &Path) {
    let mut env = d.env.clone();
    env.push(("QD_STATE".into(), d.state.to_string_lossy().into_owned()));
    env.push(("QD_APP".into(), std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned()));
    let Some(c) = super::conpty::Console::start(&d.cli, &["-m", "sonnet"], dir, &env, 90, 28) else {
        t.check("terminal in a real console: it starts", false, "no console");
        return;
    };
    let up = c.until(15000, |s| s.contains("What are we working on?") && s.contains("Sonnet") && s.contains("Settings"));
    // (Alt+Enter is the new line that every terminal can send)
    c.keys("Say it");
    c.keys("\x1b\r");
    c.keys("@say From a real console.");
    let two = c.until(5000, |s| s.contains("Say it") && s.contains("@say From a real"));
    c.keys("\r");
    // (once in what was sent, once in the answer)
    let said = c.until(15000, |s| s.matches("From a real console.").count() > 1 && s.contains("Write a message"));
    t.check("terminal in a real console: it draws, takes keys, and a message is answered", up && two && said, format!("{} {} {}\n{}", up, two, said, c.text()));
    // the wide sign, the umlaut and the smaller window
    c.keys("Gr\u{fc}\u{df}e \u{65e5}\u{672c}");
    let odd = c.until(5000, |s| s.contains("Gr\u{fc}\u{df}e \u{65e5}"));
    c.size(60, 20);
    let small = c.until(5000, |s| s.contains("Gr\u{fc}\u{df}e") && s.contains("From a real console.") && s.lines().count() <= 20);
    t.check("terminal in a real console: letters of other languages, and another size of the window", odd && small, format!("{} {}\n{}", odd, small, c.text()));
    c.keys("\x1b[Z");
    let mode = c.until(5000, |s| s.contains("Edits"));
    // the text goes first, then twice to leave
    c.keys("\x03");
    let empty = c.until(5000, |s| !s.contains("Gr\u{fc}\u{df}e"));
    c.keys("\x03");
    let asked = c.until(5000, |s| s.contains("Ctrl+C"));
    c.keys("\x03");
    let left = c.code(8000);
    c.until(5000, |s| s.contains("vabrik --chat"));
    let end = c.text();
    t.check("terminal in a real console: Shift+Tab, and Ctrl+C twice leaves it with the way back to the chat", mode && empty && asked && left == Some(0) && end.contains("vabrik --chat"), format!("{} {} {} {:?}\n{}", mode, empty, asked, left, end));
    // (its last line is longer than this console is wide)
    let end = end.replace('\n', "");
    let row = be.list_sessions().iter().find(|r| end.contains(str_of(r, "id"))).cloned().unwrap_or_default();
    t.check("terminal in a real console: closing it leaves the chat in Vabrik", str_of(&row, "cwd").ends_with("kiosk"), row.to_string());
}

/// Vabrik is not open: one without a window is started, answers, makes room for a window, and ends by itself
fn served(t: &mut T, cli: &Path, llm: &Path, ab: &Path) {
    let mut env: Vec<(String, String)> = desk_env(ab, llm, &[]).into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    env.push(("QD_SERVE_IDLE_MS".into(), "2500".into()));
    env.push(("FAKE_CLAUDE_LOG".into(), ab.join("claude.jsonl").to_string_lossy().into()));
    let dir = ab.join("ws").join("garden");
    let _ = std::fs::create_dir_all(&dir);
    let d = Desk { cli: cli.to_path_buf(), state: ab.join("state"), env };
    let free = || crate::store::lock_state(&d.state, 0).is_some();
    let t0 = Instant::now();
    let a = d.ask(&["ask", "-m", "sonnet", "Say it\n@say From nowhere."], &dir, "");
    let first = t0.elapsed();
    t.check("terminal: where Vabrik is not open, one without a window answers", a.code == 0 && a.out == "From nowhere.\n" && a.err.contains("without its window") && !free(), format!("{} {:?}", show(&a), first));
    let b = d.ask(&["ask", "--more", "Again\n@say Still here."], &dir, "");
    t.check("terminal: the next question finds it", b.code == 0 && b.out == "Still here.\n" && !b.err.contains("without its window"), show(&b));
    let t0 = Instant::now();
    crate::ask::make_room(&d.state);
    let gone = wait_until(8000, free);
    t.check("terminal: it makes room when the window opens", gone, format!("{:?}", t0.elapsed()));
    let c = d.ask(&["ask", "-m", "sonnet", "Say it\n@say Once more."], &dir, "");
    let up = !free();
    let ends = wait_until(12000, free);
    t.check("terminal: when nobody asks any more it ends by itself", c.code == 0 && up && ends, format!("{} {} {}", show(&c), up, ends));
    stays(t, &d, &dir);
}

/// a PC without a screen: Vabrik was started to stay, and a person at a terminal pairs a phone there. Nobody else does
fn stays(t: &mut T, d: &Desk, dir: &Path) {
    let free = || crate::store::lock_state(&d.state, 0).is_some();
    let port = std::net::TcpListener::bind("127.0.0.1:0").and_then(|l| l.local_addr()).map_or(0, |a| a.port());
    let _ = std::fs::create_dir_all(d.state.join("nodes"));
    let _ = std::fs::write(d.state.join("nodes").join("settings.json"), json!({"port": port}).to_string());
    let mut c = Command::new(std::env::current_exe().unwrap_or_default());
    c.args(["--serve", "--stay"]).envs(d.env.iter().cloned()).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let Ok(mut own) = crate::util::hidden(&mut c).spawn() else {
        t.check("box: it starts", false, String::new());
        return;
    };
    let door = |v: Value| -> Value {
        let Ok(mut f) = crate::os::to_door(&crate::askname::pipe_name(&d.state)) else { return Value::Null };
        let mut l = String::new();
        let _ = f.write_all(format!("{}\n", v).as_bytes()).and_then(|_| BufReader::new(f).read_line(&mut l));
        serde_json::from_str(&l).unwrap_or_default()
    };
    let state = || door(json!({"op": "box", "do": "state"}));
    let up = wait_until(20000, || state()["ok"] == json!(true));
    std::thread::sleep(Duration::from_millis(4000));
    let s = state();
    t.check("box: Vabrik that was started to stay goes on when nobody asks, and says how it does", up && s["ok"] == json!(true) && s["addr"].is_null() && s["phones"] == json!([]), format!("{} {}", up, s));
    // (a test that is started by hand has a terminal, so a program of its own session asks)
    #[cfg(unix)]
    let door2 = |v: Value| -> Value {
        const ASK: &str = "import os,socket,sys\ntry: os.setsid()\nexcept OSError: pass\ns=socket.socket(socket.AF_UNIX)\ns.connect(sys.argv[1])\ns.sendall(sys.argv[2].encode()+b'\\n')\nprint(s.makefile().readline())";
        serde_json::from_str(exec_out("python3", &["-c", ASK, &crate::askname::pipe_name(&d.state), &v.to_string()], 10_000).trim()).unwrap_or_default()
    };
    #[cfg(windows)]
    let door2 = door;
    let asked = [door2(json!({"op": "box", "do": "phone", "addr": "127.0.0.1"})), door2(json!({"op": "box", "do": "quiet"})), door2(json!({"op": "box", "do": "signin", "prov": "claude"})), door2(json!({"op": "box", "do": "update"}))];
    let s = state();
    t.check("box: a program without a terminal gets no code for a phone, and nothing listens", asked.iter().all(|a| a["ok"] == json!(false) && str_of(a, "error").contains("person at a terminal")) && s["addr"].is_null() && s["code"] == json!(false), format!("{:?} {}", asked, s));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let open = std::fs::metadata(&d.state).map_or(0o777, |m| m.mode() & 0o777);
        t.check("box: other people on this PC cannot look into Vabrik's own folder", open == 0o700, format!("{:o}", open));
        let mut env = d.env.clone();
        env.push(("QD_STATE".into(), d.state.to_string_lossy().into_owned()));
        env.push(("QD_APP".into(), std::env::current_exe().unwrap_or_default().to_string_lossy().into_owned()));
        let shown = |c: &super::conpty::Console| c.until(10000, |s| s.contains("The code works once"));
        if let Some(c) = super::conpty::Console::start(&d.cli, &["box", "phone", "127.0.0.1"], dir, &env, 90, 28) {
            let code = shown(&c);
            let (text, s) = (c.text(), state());
            t.check("box: a person at a terminal gets the address and a code, and Vabrik listens there alone", code && text.contains(&format!("127.0.0.1:{}", port)) && s["code"] == json!(true) && str_of(&s, "addr") == format!("127.0.0.1:{}", port) && !s.to_string().contains(text.lines().find_map(|l| l.trim().strip_prefix("Code")).unwrap_or("Code").trim()), format!("{}\n{}", text, s));
            c.keys("\x03");
            let ended = c.code(5000);
            t.check("box: Ctrl+C takes the code back", ended == Some(130) && state()["code"] == json!(false), format!("{:?} {}", ended, state()));
        } else {
            t.check("box: a terminal starts", false, String::new());
        }
        // a program that Vabrik runs for a model has a terminal of its own, and is still refused
        if let Some(c) = super::conpty::Console::start(&d.cli, &["box", "phone", "off"], dir, &env, 90, 28) {
            let ended = c.code(8000);
            t.check("box: \"phone off\" lets no phone in any more", ended == Some(0) && state()["addr"].is_null(), format!("{:?} {} {}", ended, c.text(), state()));
        }
        // (the stand-in for Claude's program says that it is signed in; a Vabrik that was built here is never renewed)
        for (words, code, says, name) in [
            (&["box", "sign-in", "claude"][..], 0, "Claude is signed in here already.", "signing in asks the maker's own program first"),
            (&["box", "sign-in", "somebody"][..], 1, "Vabrik knows these: claude, codex, gemini, devin.", "and knows no other makers"),
            (&["box", "update"][..], 1, "does not renew itself", "a Vabrik that somebody built is not renewed"),
        ] {
            if let Some(c) = super::conpty::Console::start(&d.cli, words, dir, &env, 90, 28) {
                let ended = c.code(20000);
                t.check(&format!("box: {}", name), ended == Some(code) && c.text().contains(says), format!("{:?} {}", ended, c.text()));
            }
        }
        // SAFETY: a signal to the child that this test started and still holds
        unsafe { libc::kill(own.id() as i32, libc::SIGTERM) };
        let gone = wait_until(15000, free);
        let code = own.wait().ok().and_then(|s| s.code());
        t.check("box: told to end, it puts everything away first", gone && code == Some(0), format!("{} {:?}", gone, code));
    }
    #[cfg(windows)]
    {
        let _ = dir;
        crate::ask::make_room(&d.state);
        let gone = wait_until(15000, free);
        t.check("box: told to end, it makes room", gone, String::new());
        let _ = own.wait();
    }
}
