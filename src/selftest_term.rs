// `vabrik ask` (ask.rs and cli): the real program for the terminal against the test's Vabrik with its stand-ins, and against one that has no
// window and is started by it. The program is built apart (cli\Cargo.toml); QD_CLI names another one.
use super::chats_t::{desk, desk_end, desk_env, flat};
use super::{Ev, T, wait_until};
use crate::core::Backend;
use crate::util::*;
use serde_json::{Value, json};
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn cli() -> Option<PathBuf> {
    let built = |d: &Path| d.join("cli").join("target").join("release").join("vabrik.exe");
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
        c.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).creation_flags(0x0800_0000).spawn()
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
        let mut f = std::fs::OpenOptions::new().read(true).write(true).open(&name).ok()?;
        f.write_all(format!("{}\n", v).as_bytes()).ok()?;
        let mut l = String::new();
        std::io::BufReader::new(f).read_line(&mut l).ok()?;
        serde_json::from_str::<Value>(&l).ok()
    };
    let no = |v: &Option<Value>, w: &str| v.as_ref().is_some_and(|v| v["ok"] == json!(false) && str_of(v, "error").contains(w));
    let (s, l, o) = (raw(json!({"op": "settings"})), raw(json!({"op": "leave"})), raw(json!({"op": "answer", "ticket": "guess", "id": "x", "allow": true})));
    t.check("terminal: settings, an end of Vabrik and the card of another question are not to be had there", no(&s, "not something") && no(&l, "has its window") && no(&o, "is over"), format!("{:?} {:?} {:?}", s, l, o));
    let sec = be.ask_secret_test();
    t.check("terminal: what looks secret is let go only in the window", sec.as_ref().is_err_and(|e| e.contains("Vabrik's window")), format!("{:?}", sec));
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
}
