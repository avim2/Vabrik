// check_page: the page a model built, looked at in a real browser as a visitor has it before them: what is cut off, covered, too pale or
// too small, what does not load, which script fails, at the width of a PC and of a phone. A model writes a page blind; this is the look at it.
//
// The drawing is done by the browser that is on the PC (pagewin.rs finds and starts it: Edge, else Chrome), without a window, without a
// network, with an empty profile that is deleted after it. We talk to it over a pipe, not over a port that other programs could reach, in
// its debugging language (CDP). What is a fault is decided by a script of ours (page\look.js) in a world of its own beside the page's.
//
// A page can ask for any file of this PC, and what it shows goes to the model: so each file it asks for is stopped first and let through
// only when Here::file gives it, the same door as for a file the model names (Window::may).
use super::code::some;
use super::run::{Kid, start_talking};
use super::*;
use crate::pagewin;
use serde_json::json;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::time::{Duration, Instant};

pub static TOOL: Tool = Tool {
    name: "check_page",
    label: "Check a page",
    about: "Look at an HTML page of your folder in a real browser, at the width of a PC and of a phone: what is cut off, covered, too pale, too small to press, does not load, which script fails. Use it after you wrote or changed a page, and again after a repair. It has no internet there.",
    parts: &[
        Part { name: "file", kind: "string", about: "The page: index.html", must: true, only: &[] },
        Part { name: "width", kind: "integer", about: "Only this width in px (else 1280 and 390)", must: false, only: &[] },
        Part { name: "press", kind: "string", about: "Do first: Menu; type Name = Ada; key Enter; hold Right 800; wait 2; at 200,300", must: false, only: &[] },
    ],
    writes: "",
    fits,
    run: ask,
};
/// where there is a page. A company's program asks once, before the work begins, so it is offered it too where a page may come: in a folder
/// with nothing in it yet but a README and the like, or with parts of one: a team that begins there plans with it, instead of starting a
/// browser of its own, which asks. (A model on this PC hears of it when it has written one: extensions\toolbox.ts)
fn fits(h: &Here) -> bool {
    let has = |l: &[&str]| h.seen.iter().any(|f| l.contains(&ending(&f.path).as_str()));
    (has(&["html", "htm"]) || (h.away && !h.cwd.as_os_str().is_empty() && (bare(h) || has(&["css", "scss", "js", "ts", "jsx", "tsx", "vue", "svelte", "astro"])))) && there()
}
fn bare(h: &Here) -> bool {
    h.seen.len() < 12 && h.seen.iter().all(|f| ["", "md", "txt", "json", "png", "jpg", "jpeg", "svg", "gitignore"].contains(&ending(&f.path).as_str()))
}
const LOOK: &str = include_str!("page/look.js");
const WORDS: &str = "document.body?.innerText || ''";
/// how long it may take in all, how long a page may take to load, and how long it gets to settle
const SECS: u64 = 40;
const LOAD: Duration = Duration::from_secs(8);
const SETTLE: Duration = Duration::from_millis(450);
/// what each process of the browser may take, and how many there may be
const MEMORY_MB: usize = 1_500;
const PROGRAMS: u32 = 40;
/// how many of one kind are told
const EACH: usize = 6;

mod steps;
use steps::Step;

/// is there a browser that can draw? (asked before every turn, so a yes is kept; one may be installed while Vabrik runs)
pub fn there() -> bool {
    static THERE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    THERE.get().is_some() || pagewin::find_browser().is_some() && { let _ = THERE.set(()); true }
}

/// what happened while the page was open
#[derive(Default)]
struct Heard {
    errors: Vec<String>,
    /// it asked for something on the internet, for a file that is not there, for one it may not have
    net: Vec<String>,
    gone: Vec<String>,
    shut: Vec<String>,
    notes: Vec<String>,
}
fn once(l: &mut Vec<String>, s: String) {
    if l.len() < 40 && !l.contains(&s) {
        l.push(s);
    }
}
/// a file of the folder that is not there. Of a way that leads out of it through a link nothing is said, also not that
fn missing(p: &Path, cwd: &Path) -> bool {
    let near = p.ancestors().find(|a| a.exists()).and_then(|a| realpath(a).ok());
    inside(p, cwd) && !p.exists() && near.zip(realpath(cwd).ok()).is_some_and(|(a, c)| same_path(&a, &c) || inside(&a, &c))
}
/// a folder that goes when this does
struct Gone(PathBuf);
impl Drop for Gone {
    fn drop(&mut self) {
        // (its files are let go a moment after the last of its processes has ended; on a busy PC a virus scanner may still be reading them.
        // What is left even then goes when the next page is looked at)
        let d = std::mem::take(&mut self.0);
        if !pagewin::gone(&d) {
            // (the answer does not wait for that)
            std::thread::spawn(move || (1..100u64).any(|n| { std::thread::sleep(Duration::from_millis(n * 20)); pagewin::gone(&d) }));
        }
    }
}
/// a browser without a window and what is said to it. It ends with this, all its processes too. (the fields go in this order)
struct Window<'a> {
    to: File,
    from: Receiver<Value>,
    kid: Kid,
    _profile: Gone,
    h: &'a Here<'a>,
    n: u64,
    end: Instant,
    /// the page itself: its name for the browser, and the line on which we talk to it
    page: Value,
    session: String,
    /// the files the page got: open until it is done, so that each stays what was looked at (opened.rs)
    held: Vec<Found>,
    heard: Heard,
    loaded: bool,
}
const SLOW: &str = "The page did not answer in time: a script of it may never end.";

impl<'a> Window<'a> {
    fn open(h: &'a Here<'a>, secs: u64) -> Result<Window<'a>, String> {
        let exe = pagewin::find_browser().ok_or("There is no browser here that can draw a page (Microsoft Edge or Google Chrome).")?;
        let profile = h.cfg.state_dir.join("pages-window").join(format!("c-{}", rand_hex(8)));
        pagewin::sweep(&h.cfg.state_dir.join("pages-window"));
        let gone = Gone(profile.clone());
        pagewin::seed_profile(&profile, "file://*")?;
        // (the same start as a page the owner opens, which has no network: pagewin.rs)
        let mut args: Vec<String> = pagewin::start_args(&profile, "").into_iter().skip(1).collect();
        args.extend(["--headless=new", "--disable-gpu", "--hide-scrollbars", "--mute-audio", "about:blank"].map(String::from));
        let (kid, to, mut out) = start_talking(h.cfg, &exe, &args, |r, w| vec!["--remote-debugging-pipe".into(), format!("--remote-debugging-io-pipes={},{}", r, w)], MEMORY_MB, PROGRAMS)?;
        let (tx, from) = channel();
        std::thread::spawn(move || {
            let (mut all, mut buf) = (vec![], vec![0u8; 1 << 16]);
            while let Ok(n) = out.read(&mut buf) {
                all.extend_from_slice(&buf[..n]);
                while let Some(i) = all.iter().position(|b| *b == 0) {
                    let one: Vec<u8> = all.drain(..=i).collect();
                    if serde_json::from_slice(&one[..i]).is_ok_and(|v: Value| tx.send(v).is_err()) {
                        return;
                    }
                }
                if n == 0 || all.len() > 80_000_000 {
                    return;
                }
            }
        });
        let mut w = Window { to, from, kid, _profile: gone, h, n: 0, end: Instant::now() + Duration::from_secs(secs), page: Value::Null, session: String::new(), held: vec![], heard: Heard::default(), loaded: false };
        w.page = loop {
            let l = w.call("Target.getTargets", json!({}))?;
            if let Some(t) = l["targetInfos"].as_array().into_iter().flatten().find(|t| t["type"] == json!("page")) {
                break t["targetId"].clone();
            }
            w.wait(Duration::from_millis(50))?;
        };
        let page = w.page.clone();
        w.session = str_of(&w.call("Target.attachToTarget", json!({"targetId": page, "flatten": true}))?, "sessionId").into();
        // (the clipboard needs nothing: without a window the browser has one of its own, tried with Edge and Chrome)
        let _ = w.call("Browser.setDownloadBehavior", json!({"behavior": "deny"}));
        let _ = w.call("Page.setInterceptFileChooserDialog", json!({"enabled": true}));
        for d in ["Page", "Runtime", "Log"] {
            w.call(&format!("{}.enable", d), json!({}))?;
        }
        // from here on nothing is loaded that was not looked at, in this page and in what it opens
        w.call("Fetch.enable", json!({"patterns": [{"urlPattern": "*"}]}))?;
        // (the browser itself tells of new windows, the page of its frames and workers)
        let hold = json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true});
        w.say("Target.setAutoAttach", hold.clone(), "")?;
        w.call("Target.setAutoAttach", hold)?;
        Ok(w)
    }
    fn say(&mut self, method: &str, params: Value, session: &str) -> Result<u64, String> {
        self.n += 1;
        let mut m = json!({"id": self.n, "method": method, "params": params});
        // (these two are for the browser, the others for the page)
        if !session.is_empty() && !method.starts_with("Browser.") && !matches!(method, "Target.getTargets" | "Target.attachToTarget" | "Target.closeTarget") {
            m["sessionId"] = json!(session);
        }
        let mut b = m.to_string().into_bytes();
        b.push(0);
        if self.to.write_all(&b).is_err() {
            return Err(self.ended());
        }
        Ok(self.n)
    }
    /// it is gone, and nobody told it to go
    fn ended(&self) -> String {
        let code = self.kid.ended().map(|c| format!(" with code {}", c)).unwrap_or_default();
        format!("The browser of this PC closed by itself{}, so the page was not looked at. That is no fault of the page. If it happens again, say so to the owner.", code)
    }
    /// say something and wait for the answer; what the browser asks meanwhile is answered
    fn call(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let s = self.session.clone();
        let id = self.say(method, params, &s)?;
        loop {
            if let Some(v) = self.next(Duration::from_millis(200))? {
                if v["id"] == json!(id) {
                    return match v["error"]["message"].as_str() {
                        Some(e) => Err(format!("{}: {}", method, e)),
                        None => Ok(v["result"].clone()),
                    };
                }
            }
        }
    }
    /// the next answer; events are dealt with here
    fn next(&mut self, most: Duration) -> Result<Option<Value>, String> {
        if (self.h.stop)() {
            return Err("It was stopped.".into());
        }
        if Instant::now() > self.end {
            return Err(SLOW.into());
        }
        match self.from.recv_timeout(most) {
            Ok(v) if v["id"].is_u64() => Ok(Some(v)),
            Ok(v) => self.event(&v).map(|_| None),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(self.ended()),
        }
    }
    fn wait(&mut self, t: Duration) -> Result<(), String> {
        let to = Instant::now() + t;
        while Instant::now() < to {
            self.next(to.saturating_duration_since(Instant::now()).min(Duration::from_millis(100)))?;
        }
        Ok(())
    }
    /// may the page have this? The only place where it is decided
    fn may(&mut self, url: &str) -> bool {
        let Ok(u) = url::Url::parse(url) else { return false };
        match u.scheme() {
            "data" | "blob" | "about" => return true,
            "file" => {}
            _ => {
                once(&mut self.heard.net, code::one_line(url.split(['?', '#']).next().unwrap_or(url), 120));
                return false;
            }
        }
        // (a file with a computer's name before it is on that computer)
        let path = if u.host_str().is_none_or(|h| h.is_empty()) { u.to_file_path().ok() } else { None };
        let Some(p) = path else {
            once(&mut self.heard.shut, code::one_line(url, 120));
            return false;
        };
        let p = normalize(&p);
        let own = inside(&p, &self.h.cwd);
        match (self.h.file)(&p.to_string_lossy()) {
            Ok(f) => {
                self.held.push(f);
                true
            }
            Err(_) => {
                let name = if own { p.strip_prefix(&self.h.cwd).unwrap_or(&p).to_string_lossy().replace('\\', "/") } else { p.to_string_lossy().into_owned() };
                once(if missing(&p, &self.h.cwd) { &mut self.heard.gone } else { &mut self.heard.shut }, code::one_line(&name, 160));
                false
            }
        }
    }
    fn event(&mut self, v: &Value) -> Result<(), String> {
        let (p, s) = (&v["params"], str_of(v, "sessionId").to_string());
        match str_of(v, "method") {
            "Fetch.requestPaused" => {
                let id = &p["requestId"];
                if self.may(str_of(&p["request"], "url")) {
                    self.say("Fetch.continueRequest", json!({"requestId": id}), &s)?;
                } else {
                    self.say("Fetch.failRequest", json!({"requestId": id, "errorReason": "AccessDenied"}), &s)?;
                }
            }
            "Target.attachedToTarget" => {
                let (its, t) = (str_of(p, "sessionId").to_string(), &p["targetInfo"]);
                if t["targetId"] == self.page {
                    if p["waitingForDebugger"] == json!(true) {
                        self.say("Runtime.runIfWaitingForDebugger", json!({}), &its)?;
                    }
                } else {
                    self.say("Fetch.enable", json!({"patterns": [{"urlPattern": "*"}]}), &its)?;
                    self.say("Runtime.runIfWaitingForDebugger", json!({}), &its)?;
                    // (a new window is let go before it is closed: held, it keeps the page that opened it waiting)
                    if t["type"] == json!("page") {
                        once(&mut self.heard.notes, "It opens a new window or tab; that one was not looked at.".into());
                        self.say("Target.closeTarget", json!({"targetId": t["targetId"]}), "")?;
                    }
                }
            }
            "Runtime.exceptionThrown" => {
                let d = &p["exceptionDetails"];
                let what = d["exception"]["description"].as_str().or(d["exception"]["value"].as_str()).or(d["text"].as_str()).unwrap_or("an error").lines().next().unwrap_or("").trim_start_matches("Uncaught ").to_string();
                let file = d["url"].as_str().unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
                let line = d["lineNumber"].as_u64().unwrap_or(0) + 1;
                once(&mut self.heard.errors, code::one_line(&if file.is_empty() { what } else { format!("{} ({}:{})", what, file, line) }, 260));
            }
            "Runtime.consoleAPICalled" if matches!(str_of(p, "type"), "error" | "assert") => {
                let l: Vec<String> = p["args"].as_array().into_iter().flatten().map(|a| a["value"].as_str().map(String::from).or(a["description"].as_str().map(String::from)).unwrap_or_else(|| a["value"].to_string())).collect();
                once(&mut self.heard.errors, code::one_line(&format!("It reports: {}", l.join(" ")), 260));
            }
            "Log.entryAdded" if p["entry"]["level"] == json!("error") => {
                let t = str_of(&p["entry"], "text");
                if t.contains("CORS policy") {
                    // (its text names the file, its address the page that asked)
                    let what = t.split('\'').nth(1).or(p["entry"]["url"].as_str()).unwrap_or("").rsplit('/').next().unwrap_or("").to_string();
                    once(&mut self.heard.errors, format!("{} was refused by the browser: a page opened as a file cannot load a module (type=\"module\") or fetch a file. Use a plain <script src>, or put it into the page.", code::one_line(&what, 80)));
                } else if !t.starts_with("Failed to load resource") {
                    once(&mut self.heard.errors, code::one_line(t, 260));
                }
            }
            "Page.javascriptDialogOpening" => {
                once(&mut self.heard.notes, format!("It opens a message box: \"{}\".", code::one_line(str_of(p, "message"), 100)));
                self.say("Page.handleJavaScriptDialog", json!({"accept": true}), &s)?;
            }
            "Page.loadEventFired" if s == self.session => self.loaded = true,
            "Inspector.targetCrashed" => return Err("The page made the browser crash.".into()),
            _ => {}
        }
        Ok(())
    }
    /// a script of ours in a world of its own beside the page's scripts
    fn run(&mut self, script: &str) -> Result<Value, String> {
        let f = self.call("Page.getFrameTree", json!({}))?["frameTree"]["frame"]["id"].clone();
        let c = self.call("Page.createIsolatedWorld", json!({"frameId": f, "worldName": "check"}))?["executionContextId"].clone();
        let r = self.call("Runtime.evaluate", json!({"contextId": c, "returnByValue": true, "timeout": 8000, "expression": script}))?;
        match r["exceptionDetails"]["exception"]["description"].as_str().or(r["exceptionDetails"]["text"].as_str()) {
            Some(e) => Err(format!("The page could not be looked through: {}", code::one_line(e, 200))),
            None => Ok(r["result"]["value"].clone()),
        }
    }
    fn go(&mut self, url: &str, width: u32) -> Result<(), String> {
        self.call("Emulation.setDeviceMetricsOverride", json!({"width": width, "height": if width < 600 { 844 } else { 800 }, "deviceScaleFactor": 1, "mobile": false}))?;
        self.loaded = false;
        self.call("Page.navigate", json!({"url": url}))?;
        let to = Instant::now() + LOAD;
        while !self.loaded && Instant::now() < to {
            self.next(Duration::from_millis(100))?;
        }
        if !self.loaded {
            once(&mut self.heard.notes, format!("It was still loading after {} seconds.", LOAD.as_secs()));
        }
        self.wait(SETTLE)
    }
    /// the address the page is at, without the place in it
    fn place(&mut self) -> Result<String, String> {
        Ok(self.run("location.href.split('#')[0]")?.as_str().unwrap_or("").to_string())
    }
    /// what the page looks like, not longer than two windows, in the size the model takes
    fn picture(&mut self, width: u32, high: u64) -> Result<(&'static str, Vec<u8>), String> {
        let high = high.clamp(200, width as u64 * 5 / 3);
        let scale = (self.h.edge as f64 / width.max(high as u32) as f64).min(1.0);
        let v = self.call("Page.captureScreenshot", json!({"format": "jpeg", "quality": 82, "captureBeyondViewport": true, "clip": {"x": 0, "y": 0, "width": width, "height": high, "scale": scale}}))?;
        crate::prints::unbase64(str_of(&v, "data")).map(|b| ("image/jpeg", b)).ok_or("There is no picture of it.".into())
    }
}

/// one fault in a sentence that says what, where and how much
fn sentence(f: &Value) -> String {
    let t = |k: &str| str_of(f, k).to_string();
    let n = |k: &str| f[k].as_number().map(js_num).unwrap_or_default();
    let (at, words) = (t("at"), t("words"));
    let it = if words.is_empty() { at.clone() } else { format!("\"{}\" ({})", words, at) };
    match str_of(f, "kind") {
        "cut" => format!("{} is cut off at the {} by {} px; what cuts it is {}.", it, t("side"), n("by"), t("frame")),
        "wide" => format!("{} is {} px wide and goes {} px past the right edge, so the page can be scrolled sideways.", it, n("width"), n("by")),
        "outside" => format!("{} goes {} px past the right edge, where nobody can scroll to.", it, n("by")),
        "left" => format!("{} begins {} px outside of the left edge.", it, n("by")),
        "above" => format!("{} begins {} px above the upper edge.", it, n("by")),
        "over" => format!("{} and \"{}\" ({}) are written over each other.", it, str_of(&f["with"], "words"), str_of(&f["with"], "at")),
        "under" => {
            let l: Vec<String> = f["texts"].as_array().into_iter().flatten().map(|x| format!("\"{}\" ({})", str_of(x, "words"), str_of(x, "at"))).collect();
            let more = f["n"].as_u64().unwrap_or(0).saturating_sub(l.len() as u64);
            format!("{} covers {}{}.", at, l.join(", "), if more > 0 { format!(" and {} more texts", more) } else { String::new() })
        }
        "pale" => {
            let more = f["n"].as_u64().unwrap_or(1).saturating_sub(1);
            format!("{} is hard to read: its contrast is {}, {} is the least ({}){}.", it, n("ratio"), n("need"), t("color"), if more > 0 { format!("; {} more in that colour", more) } else { String::new() })
        }
        "small" => format!("{} is small to press: {} x {} px, 24 x 24 is the least.", it, n("width"), n("height")),
        "picture" => format!("The picture {} ({}) does not show.", t("to"), at),
        "bent" => format!("The picture {} is out of shape: drawn {} x {} px, its own size is {}.", at, n("width"), n("height"), t("own")),
        "alt" => format!("The picture {} has no alt text.", at),
        "field" => format!("The field {} has no label{}.", at, if t("hint").is_empty() { String::new() } else { format!(", only the hint \"{}\"", t("hint")) }),
        "mute" => format!("{} has no words for those who cannot see it (aria-label).", at),
        "nowhere" => format!("The link {} leads to {}, which is not on the page.", it, t("to")),
        k => format!("{}: {}", k, it),
    }
}
/// the worst first
const ORDER: [&str; 15] = ["wide", "outside", "cut", "under", "over", "left", "above", "picture", "pale", "small", "nowhere", "bent", "field", "mute", "alt"];
fn told(l: &[&Value]) -> String {
    let mut out = String::new();
    for k in ORDER {
        let of: Vec<&&Value> = l.iter().filter(|f| str_of(f, "kind") == k).collect();
        out.extend(of.iter().take(EACH).map(|f| format!("- {}\n", sentence(f))));
        if of.len() > EACH {
            out += &format!("- and {} more like the last one.\n", of.len() - EACH);
        }
    }
    out
}
fn same(a: &Value, b: &Value) -> bool {
    ["kind", "at", "words", "to"].iter().all(|k| a[*k] == b[*k])
}

fn ask(q: &Value, h: &Here) -> Result<Answer, String> {
    let f = (h.file)(&given(q, "file"))?;
    if !["html", "htm", "xhtml", "svg"].contains(&ending(&f.path).as_str()) {
        return Err(format!("{} is not a page: check_page takes HTML files.", f.name));
    }
    let widths: Vec<u32> = match q["width"].as_i64() {
        Some(w) if (200..=3840).contains(&w) => vec![w as u32],
        Some(w) => return Err(format!("A width of {} px cannot be shown: 200 to 3840.", w)),
        None => vec![1280, 390],
    };
    let press = steps::read(&given(q, "press"))?;
    // (a point is seen on a picture, and that is the first width's)
    let widths = if steps::points(&press) { vec![widths[0]] } else { widths };
    let mut w = Window::open(h, SECS + steps::secs(&press) * widths.len() as u64)?;
    look(&mut w, &f, &widths, &press)
}
fn look(w: &mut Window, f: &Found, widths: &[u32], press: &[Step]) -> Result<Answer, String> {
    let url = pagewin::file_url(&f.path)?;
    let (mut seen, mut after, mut pictures): (Vec<Value>, Vec<String>, Vec<(&'static str, Vec<u8>)>) = (vec![], vec![], vec![]);
    let mut not = vec![];
    for (i, width) in widths.iter().enumerate() {
        if i > 0 {
            // (as somebody who comes for the first time: a message that was closed is there again)
            let _ = w.run("(() => { try { localStorage.clear(); sessionStorage.clear(); } catch {} })()");
        }
        w.go(&url, *width)?;
        let mut v = w.run(LOOK)?;
        for p in press {
            let old = w.heard.errors.len();
            let was = w.place()?;
            let words = w.run(WORDS)?;
            // (a menu may be there for a phone only: what was seen at the other width counts all the same)
            let changed = match w.act(p) {
                Err(e) if widths.len() > 1 => {
                    after.push(format!("At {} px: {}", width, e));
                    not.push(e);
                    break;
                }
                r => r?,
            };
            let place = w.place()?;
            if place.starts_with("chrome-error:") {
                after.push(format!("After {} at {} px: it leads away, to a page that was not loaded.", p.said(), width));
                break;
            }
            let led = if place == was { String::new() } else { format!(" It leads to {}, which is what was looked at then.", code::one_line(place.rsplit('/').next().unwrap_or(""), 100)) };
            let now = w.run(LOOK)?;
            let new: Vec<&Value> = now["faults"].as_array().into_iter().flatten().filter(|f| !v["faults"].as_array().into_iter().flatten().any(|o| same(o, f))).collect();
            let errors: String = w.heard.errors[old..].iter().map(|e| format!("- Script error: {}\n", e)).collect();
            // (what it says now that it did not say before: how a form or a game answered. Once is enough)
            let new_words = if i == 0 { steps::fresh(words.as_str().unwrap_or(""), w.run(WORDS)?.as_str().unwrap_or("")) } else { String::new() };
            let new_words = if new_words.is_empty() { String::new() } else { format!("New words on it: {}\n", new_words) };
            after.push(format!("After {} at {} px: {}{}\n{}{}{}", p.said(), width, if changed { if new.is_empty() && errors.is_empty() { "the page changed, no new fault." } else { "the page changed. New faults:" } } else { "nothing on the page changed." }, led, errors, told(&new), new_words));
            let first = v["faults"].clone();
            v = now;
            v["faults"] = first;
        }
        // (one picture is enough to see what it is; the other width can be asked for)
        if w.h.sees() && i == 0 {
            pictures.push(w.picture(*width, v["high"].as_u64().unwrap_or(800))?);
        }
        seen.push(v);
    }
    if not.len() == widths.len() {
        return Err(not.remove(0));
    }
    let list = |i: usize| -> Vec<&Value> { seen[i]["faults"].as_array().into_iter().flatten().collect() };
    let mut out = String::new();
    for e in w.heard.errors.iter().take(12) {
        out += &format!("- Script error: {}\n", e);
    }
    for g in &w.heard.gone {
        out += &format!("- {} is not there.\n", g);
    }
    for s in &w.heard.shut {
        out += &format!("- {} was not loaded: it is not in your folder, or closed to you.\n", s);
    }
    if !w.heard.net.is_empty() {
        out += &format!("- It needs the internet, which it does not have here, so this is missing in what was looked at: {}.\n", some(&w.heard.net, 8));
    }
    // links to files that are not there
    let mut dead = vec![];
    for l in seen.iter().flat_map(|v| v["links"].as_array().cloned().unwrap_or_default()) {
        let p = l.as_str().and_then(|l| url::Url::parse(l).ok()).filter(|u| u.host_str().is_none_or(|h| h.is_empty())).and_then(|u| u.to_file_path().ok()).map(|p| normalize(&p));
        if let Some(p) = p.filter(|p| missing(p, &w.h.cwd)) {
            once(&mut dead, p.strip_prefix(&w.h.cwd).unwrap_or(&p).to_string_lossy().replace('\\', "/"));
        }
    }
    if !dead.is_empty() {
        out += &format!("- Links lead to files that are not there: {}.\n", some(&dead, 8));
    }
    if seen.iter().any(|v| v["empty"] == json!(true)) {
        out += "- The page is empty: there is no text, picture or control on it.\n";
    }
    let head: Vec<&str> = [("title", "title"), ("lang", "language (<html lang>)")].iter().filter(|k| str_of(&seen[0], k.0).is_empty()).map(|k| k.1).chain((seen[0]["phone"] == json!(false)).then_some("line <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">, without which phones show it tiny")).collect();
    if !head.is_empty() && ending(&f.path) != "svg" {
        out += &format!("- It has no {}.\n", head.join(", no "));
    }
    if seen.len() == 2 {
        let (a, b) = (list(0), list(1));
        let both: Vec<&Value> = a.iter().copied().filter(|x| b.iter().any(|y| same(x, y))).collect();
        let only = |x: &[&Value], y: &[&Value]| -> String { told(&x.iter().copied().filter(|f| !y.iter().any(|g| same(f, g))).collect::<Vec<_>>()) };
        for (name, t) in [("At both widths".to_string(), told(&both)), (format!("Only at {} px", widths[0]), only(&a, &b)), (format!("Only at {} px (a phone)", widths[1]), only(&b, &a))] {
            if !t.is_empty() {
                out += &format!("{}:\n{}", name, t);
            }
        }
    } else {
        out += &told(&list(0));
    }
    let wide = widths.iter().map(|w| w.to_string()).collect::<Vec<_>>().join(" and ");
    let looked = format!("{}, {} and {}", code::count(seen[0]["texts"].as_u64().unwrap_or(0) as usize, "text", "texts"), code::count(seen[0]["presses"].as_u64().unwrap_or(0) as usize, "thing to press", "things to press"), code::count(seen[0]["pictures"].as_u64().unwrap_or(0) as usize, "picture", "pictures"));
    let n = out.lines().filter(|l| l.starts_with("- ")).count();
    // (what was not looked at is said: "no fault found" would be more than is known)
    let part = |k: &str, of: &str| (0..seen.len()).filter_map(|i| Some((seen[i][k].as_u64()?, seen[i][of].as_u64()?))).find(|(a, b)| a < b);
    let (texts, near) = (part("texts", "all"), part("judged", "texts"));
    let short = match (texts, near) {
        (Some((a, _)), _) => format!("Note: the page is very long. Its first {a} texts were looked at{}; for the rest check a part of it as a page of its own.\n", near.map_or(String::new(), |n| format!(", for colours and what covers them the first {}", n.0))),
        _ if seen.iter().any(|v| v["cut"] == json!(true)) => "Note: the page has more than 20,000 parts, and only the first were looked at; for the rest check a part of it as a page of its own.\n".into(),
        (_, Some((a, b))) => format!("Note: the page is long. Whether letters are too pale or covered was looked at for {a} of its {b} texts.\n"),
        _ => String::new(),
    };
    let mut t = if n == 0 { format!("{}: no fault found at {} px. Looked at: {}. Whether it looks good, and letters over pictures or gradients, are not judged.\n", f.name, wide, looked) } else { format!("{} at {} px, {} ({} looked at):\n{}", f.name, wide, code::count(n, "fault", "faults"), looked, out) };
    for a in after {
        t += &format!("{}\n", a.trim_end());
    }
    t += &short;
    for n in &w.heard.notes {
        t += &format!("Note: {}\n", n);
    }
    if !pictures.is_empty() {
        t += &format!("The picture shows it at {} px.\n", widths[0]);
    }
    Ok(Answer { text: t, pictures })
}

// ---------------------------------------------------------------- a page as a PDF (make.rs)
pub enum Print<'a> {
    /// an HTML file of the folder
    File(&'a Path),
    /// a page made here
    Text(&'a str),
}
#[derive(Default)]
pub struct Printed {
    pub pdf: Vec<u8>,
    pub pages: usize,
    /// its first page, for a model that sees
    pub pictures: Vec<(&'static str, Vec<u8>)>,
    /// what was not loaded, in words
    pub left: Vec<String>,
}
/// takes every address of a file out of a finished PDF: "/URI (file:///C:/Users/...)" gets as many blanks, so nothing else in it moves
fn no_file_links(b: &mut [u8]) {
    let is = |b: &[u8], w: &[u8]| b.len() >= w.len() && b[..w.len()].eq_ignore_ascii_case(w);
    let mut i = 0;
    while let Some(n) = b[i..].iter().position(|c| *c == b'(' || *c == b'<') {
        i += n;
        // (in brackets as it is, or in <> by the numbers of its letters. A title that begins with "File:" is no address)
        let link = b[..i].trim_ascii_end().ends_with(b"/URI");
        if is(&b[i..], if link { b"(file:" } else { b"(file:/" }) {
            let (mut deep, mut e) = (1, i + 1);
            while e < b.len() && deep > 0 {
                match b[e] {
                    b'\\' => e += 1,
                    b'(' => deep += 1,
                    b')' => deep -= 1,
                    _ => {}
                }
                e += 1;
            }
            let e = if deep > 0 { b.len() } else { e - 1 };
            b[i + 1..e].fill(b' ');
        } else if is(&b[i..], if link { b"<66696C653A" } else { b"<66696C653A2F" }) {
            let mut e = i + 1;
            while e + 1 < b.len() && b[e].is_ascii_hexdigit() && b[e + 1].is_ascii_hexdigit() {
                b[e..e + 2].copy_from_slice(b"20");
                e += 2;
            }
        }
        i += 1;
    }
}
/// prints a page in the same window as check_page has it: no network, no file its model may not read
pub fn print(h: &Here, what: Print, wide: bool) -> Result<Printed, String> {
    let mut w = Window::open(h, SECS + 20)?;
    match what {
        Print::File(p) => w.go(&pagewin::file_url(p)?, if wide { 1280 } else { 900 })?,
        Print::Text(t) => {
            let f = w.call("Page.getFrameTree", json!({}))?["frameTree"]["frame"]["id"].clone();
            w.call("Page.setDocumentContent", json!({"frameId": f, "html": t}))?;
            let to = Instant::now() + LOAD;
            while w.run("document.readyState === 'complete' && [...document.images].every((i) => i.complete)")? != json!(true) && Instant::now() < to {
                w.wait(Duration::from_millis(80))?;
            }
        }
    }
    // (a link to a file would tell whoever gets the PDF the names of the owner's folders. Here they are taken out of the page, so
    // that they do not look like links; what a frame or a drawing has is taken out of the PDF below)
    w.run("for (const a of document.querySelectorAll('a[href],area[href]')) if (!/^(https?|mailto|tel):/i.test(a.href) && !(a.getAttribute('href') || '').startsWith('#')) a.removeAttribute('href'); true")?;
    let r = w.call("Page.printToPDF", json!({"printBackground": true, "preferCSSPageSize": true, "landscape": wide, "paperWidth": 8.27, "paperHeight": 11.69, "marginTop": 0.6, "marginBottom": 0.6, "marginLeft": 0.6, "marginRight": 0.6, "generateDocumentOutline": true, "generateTaggedPDF": true}))?;
    let mut pdf = crate::prints::unbase64(str_of(&r, "data")).filter(|b| b.starts_with(b"%PDF")).ok_or("The browser gave no PDF.")?;
    no_file_links(&mut pdf);
    let at = w._profile.0.join("made.pdf");
    std::fs::write(&at, &pdf).map_err(|e| e.to_string())?;
    let mut o = Printed { pdf, ..Printed::default() };
    o.pages = super::apart::pages(&at, h.stop)?;
    if h.sees() && let Ok((p, ..)) = super::apart::page(&at, 0, crate::media::WHOLE, h.edge.min(1_100), h.stop) {
        o.pictures.extend(crate::media::for_model(&p).ok());
    }
    o.left.extend(w.heard.gone.iter().map(|x| format!("{x} was not loaded: it is not in your folder")));
    o.left.extend(w.heard.shut.iter().map(|x| format!("{x} was not loaded: it is not in your folder, or closed to you")));
    o.left.extend(w.heard.net.iter().map(|x| format!("{x} was not loaded: there is no internet here")));
    Ok(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// a page in a folder of its own, looked at; `edge` > 0: by a model that sees
    fn page<R>(name: &str, files: &[(&str, &str)], edge: u32, f: impl FnOnce(&Here, &Path) -> R) -> Option<R> {
        if !there() {
            println!("(no browser here: not tested)");
            return None;
        }
        let d = test_dir(name);
        std::fs::create_dir_all(d.join("ws")).unwrap();
        for (n, t) in files {
            let p = d.join("ws").join(n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        }
        let r = in_folder(&docs::sample::cfg(&d), &d.join("ws"), |h| as_model(h, edge, false, 12_000, |h| f(h, &d)));
        let _ = std::fs::remove_dir_all(&d);
        Some(r)
    }
    fn whole(body: &str) -> String {
        format!("<!doctype html><html lang=\"en\"><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width\"><title>t</title>{}", body)
    }
    /// each made-up page has one known fault, or none: a clean page that is blamed counts like a fault that is missed
    #[test]
    fn it_is_offered_where_a_page_may_come() {
        if !there() {
            return;
        }
        // (a team planned its own browser in a new project, because a README alone hid this tool from it)
        for (files, want) in [(&["README.md", ".gitignore"][..], true), (&[], true), (&["README.md", "src/app.css"], true), (&["lib.rs", "README.md"], false), (&["bill.pdf"], false)] {
            let d = test_dir("page-offer");
            for f in files {
                std::fs::create_dir_all(d.join("ws").join(f).parent().unwrap()).unwrap();
                std::fs::write(d.join("ws").join(f), "x").unwrap();
            }
            std::fs::create_dir_all(d.join("ws")).unwrap();
            let c = super::super::docs::sample::cfg(&d);
            let got = in_folder(&c, &d.join("ws"), |h| as_model(h, 0, true, 1000, fits));
            let _ = std::fs::remove_dir_all(&d);
            assert_eq!(got, want, "{files:?}");
        }
    }
    #[test]
    fn known_faults_are_found_and_clean_pages_stay_quiet() {
        let all = include_str!("page/samples.txt").replace('\r', "");
        page("page-samples", &[], 0, |h, d| {
            let (mut w, mut bad, mut n) = (Window::open(h, 200).unwrap(), vec![], 0);
            for s in all.split("\n=== ").skip(1) {
                let (head, body) = s.split_once('\n').unwrap();
                let l: Vec<&str> = head.split('|').map(str::trim).collect();
                std::fs::write(d.join("ws/p.html"), whole(body)).unwrap();
                for (width, want) in [(1280, l[1]), (390, l[2])] {
                    w.go(&pagewin::file_url(&d.join("ws/p.html")).unwrap(), width).unwrap();
                    let v = w.run(LOOK).unwrap();
                    let mut got: Vec<String> = v["faults"].as_array().unwrap().iter().map(|f| format!("{} {}", str_of(f, "kind"), str_of(f, "at").rsplit(" > ").next().unwrap())).collect();
                    let mut want: Vec<String> = want.split(';').map(|s| s.trim().to_string()).filter(|s| s != "-").collect();
                    (got.sort(), want.sort());
                    n += 1;
                    if got != want {
                        bad.push(format!("{} at {}: want {:?}, got {:?}", l[0], width, want, got));
                    }
                }
            }
            assert!(bad.is_empty() && n >= 40, "{} of {}: {}", bad.len(), n, bad.join("\n"));
        });
    }
    /// a menu that only a phone has, and a script that a page opened as a file may not load
    #[test]
    fn what_is_there_at_one_width_only() {
        let menu = whole("<style>button{display:none}@media(max-width:600px){button{display:block;font-size:20px;padding:12px}}</style><h1>Shop</h1><button onclick=\"document.querySelector('h1').textContent='Opened'\">Menu</button>");
        page("page-one-width", &[("a.html", &menu), ("b.html", &whole("<h1>Hi</h1><script type=\"module\" src=\"game.js\"></script>")), ("game.js", "1")], 0, |h, _| {
            let a = ask(&json!({"file": "a.html", "press": "Menu"}), h).unwrap().text;
            assert!(a.contains("At 1280 px: There is nothing to press with the words \"Menu\"") && a.contains("at 390 px: the page changed"), "{a}");
            assert!(ask(&json!({"file": "a.html", "press": "Nope"}), h).is_err_and(|e| e.contains("nothing to press")));
            let b = ask(&json!({"file": "b.html"}), h).unwrap().text;
            assert!(b.contains("game.js was refused by the browser"), "{b}");
        });
    }
    /// a page that is longer than what is looked at says so
    #[test]
    fn a_very_long_page_says_what_was_not_looked_at() {
        let p = |n: usize| whole(&format!("<h1>List</h1>{}", (0..n).map(|i| format!("<p>Line {i}</p>")).collect::<String>()));
        page("page-long", &[("a.html", &p(300)), ("b.html", &p(1_000)), ("c.html", &p(1_700)), ("d.html", &whole(&format!("<h1>Map</h1><svg width=\"300\" height=\"200\">{}</svg><p style=\"color:#eee\">Too pale to read</p>", "<path d=\"M0 0h9\"/>".repeat(20_500)))), ("e.html", &whole(&format!("<h1>Many</h1>{}<p>Last</p>", "<i></i>".repeat(20_500))))], 0, |h, _| {
            let t = |f: &str| ask(&json!({"file": f, "width": 1280}), h).unwrap().text;
            assert!(!t("a.html").contains("Note: the page"), "{}", t("a.html"));
            assert!(t("b.html").contains("looked at for 700 of its 1001 texts"), "{}", t("b.html"));
            assert!(t("c.html").contains("Its first 1500 texts were looked at, for colours and what covers them the first 700"), "{}", t("c.html"));
            // (the lines of a drawing are not counted as parts of the page)
            assert!(t("d.html").contains("Too pale") && !t("d.html").contains("Note: the page"), "{}", t("d.html"));
            assert!(t("e.html").contains("more than 20,000 parts"), "{}", t("e.html"));
        });
    }
    /// a PDF for somebody else must not say where the owner's files lie: no link to a file, wherever on the page it stands
    #[test]
    fn a_pdf_has_no_address_of_a_file() {
        let body = r##"<h1>Offer</h1><a href="next.html">Next</a> <a href="https://example.com/ok">Ok</a> <a href="#top">Up</a><iframe src="in.html" width="400" height="80"></iframe><iframe srcdoc="<a href='deep(1).html'>Deep</a>" width="400" height="60"></iframe>
<svg width="200" height="40" xmlns:xlink="http://www.w3.org/1999/xlink"><a xlink:href="drawn.html"><text x="5" y="20">Drawn</text></a><a href="drawn2.html"><text x="90" y="20">Drawn two</text></a></svg><div id="s"></div>
<script>document.getElementById('s').attachShadow({mode: 'open'}).innerHTML = '<a href="shadow.html">Shadow</a><a href="gr\u00f6\u00dfe.html">Size</a>'</script>"##;
        let bare = format!("<!doctype html><meta charset=\"utf-8\">{body}");
        page("page-links", &[("p.html", &whole(body)), ("bare.html", &bare), ("in.html", "<a href=\"inner.html\">Inner</a> <a href=\"https://example.com/in\">In</a>")], 0, |h, d| {
            for f in ["p.html", "bare.html"] {
                let pdf = print(h, Print::File(&d.join("ws").join(f)), false).unwrap().pdf;
                let all = everything(&pdf);
                // (that the links to the web are found shows that links can be seen here at all)
                assert!(["https://example.com/ok", "https://example.com/in"].iter().all(|u| all.contains(u)), "{f}: no links seen");
                let own = d.file_name().unwrap().to_string_lossy().to_lowercase();
                for w in ["file:", "inner.html", "drawn", "shadow.html", "deep(1)", &own] {
                    assert!(!all.to_lowercase().contains(w), "{f}: {w} is in the PDF");
                }
            }
        });
        let mut b = b"%PDF /URI (file:///C:/a\\(b\\) (c).html) /URI (https://a.b) /URI <66696C653A2F2F> /Title (File: Q3 report) (FILE:/x".to_vec();
        no_file_links(&mut b);
        assert_eq!(String::from_utf8_lossy(&b), format!("%PDF /URI ({}) /URI (https://a.b) /URI <20202020202020> /Title (File: Q3 report) ({}", " ".repeat(26), " ".repeat(7)));
    }
    /// the letters of a PDF, also those that are packed or written with two bytes each
    fn everything(b: &[u8]) -> String {
        use std::io::Read;
        let mut all = b.to_vec();
        let mut at = 0;
        while let Some(n) = b[at..].windows(6).position(|w| w == b"stream") {
            at += n + 6;
            let from = at + b[at..].iter().take_while(|c| matches!(c, b'\r' | b'\n')).count();
            let mut o = vec![];
            let _ = flate2::read::ZlibDecoder::new(&b[from..]).take(5_000_000).read_to_end(&mut o);
            all.extend(o);
        }
        let thin: Vec<u8> = all.iter().copied().filter(|c| *c != 0).collect();
        String::from_utf8_lossy(&all).into_owned() + &String::from_utf8_lossy(&thin)
    }
    #[test]
    fn a_page_is_told_as_a_visitor_has_it() {
        let p = whole("<h1>Shop</h1><link rel=\"stylesheet\" href=\"css/a.css\"><img src=\"no.png\" alt=\"a\"><a href=\"next.html\">Next page</a><div id=\"wide\">wide</div><button id=\"m\" onclick=\"document.getElementById('x').hidden=false\" style=\"height:32px\">Menu</button><button style=\"height:32px\" onclick=\"nothingHere()\">Pay</button><p id=\"x\" hidden style=\"color:#ccc\">Now you see me</p><script src=\"a.js\"></script>");
        page("page-told", &[("shop.html", &p), ("css/a.css", "#wide{width:700px}"), ("a.js", "let a = 1;\nmissing();")], 900, |h, d| {
            let a = ask(&json!({"file": "shop.html"}), h).unwrap();
            let t = &a.text;
            for s in ["shop.html at 1280 and 390 px, 5 faults", "Script error: ReferenceError: missing is not defined (a.js:2)", "- no.png is not there.", "Links lead to files that are not there: next.html.", "Only at 390 px (a phone):\n- \"wide\" (div#wide) is 700 px wide and goes", "At both widths:\n- The picture no.png (img) does not show."] {
                assert!(t.contains(s), "{s}\n{t}");
            }
            // the picture has the size the model takes
            std::fs::write(d.join("shot.jpg"), &a.pictures[0].1).unwrap();
            let (p, wide, high, _) = crate::media::picture(&d.join("shot.jpg"), 4000).unwrap();
            assert!(a.pictures.len() == 1 && wide == 900 && high <= 900 && p.rgba.chunks(4).any(|c| c[0] < 60), "{wide} x {high}");
            let t = ask(&json!({"file": "shop.html", "width": 1280, "press": "Next page; menu"}), h).unwrap().text;
            assert!(t.contains("After pressing \"Next page\" at 1280 px: it leads away, to a page that was not loaded.") && !t.contains("\"menu\""), "{t}");
            let t = ask(&json!({"file": "shop.html", "width": 1280, "press": "menu; Pay; Nothing such"}), h).err().unwrap();
            assert!(t.contains("nothing to press with the words \"Nothing such\"") && t.contains("\"pay\""), "{t}");
            let t = ask(&json!({"file": "shop.html", "width": 1280, "press": "menu; Pay"}), h).unwrap().text;
            assert!(t.contains("After pressing \"menu\" at 1280 px: the page changed. New faults:\n- \"Now you see me\" (p#x) is hard to read"), "{t}");
            assert!(t.contains("After pressing \"Pay\" at 1280 px: nothing on the page changed.\n- Script error: ReferenceError: nothingHere is not defined"), "{t}");
        });
    }
    /// a form is filled in and a small game played, as a visitor would: real keys, and the answer says what came of it
    #[test]
    fn a_form_is_filled_in_and_a_game_is_played() {
        let form = whole("<h1>Order</h1><label for=\"n\">Your name</label><input id=\"n\" value=\"old\" style=\"height:32px\"><label>Size <select id=\"s\" style=\"height:32px\"><option>Small</option><option>Large</option></select></label><label>Day <input type=\"date\" id=\"d\" style=\"height:32px\"></label><button id=\"go\" style=\"height:32px\">Order it</button><p id=\"o\"></p><script>document.getElementById('go').onclick=()=>{o.textContent=n.value+' takes '+s.value+' on '+d.value};n.onkeydown=(e)=>{if(e.key==='Enter')o.textContent='Enter: '+n.value}</script>");
        let game = whole("<h1>Catch</h1><p id=\"t\">Score 0</p><canvas id=\"c\" width=\"300\" height=\"200\"></canvas><script>let x=0,score=0,down=false,again=0;const g=c.getContext('2d');addEventListener('keydown',(e)=>{if(e.code==='ArrowRight'){down=true;if(e.repeat)again++}});addEventListener('keyup',()=>{down=false});c.onclick=(e)=>{t.textContent='Hit at '+Math.round(e.offsetX)+','+Math.round(e.offsetY)};setInterval(()=>{if(down)x+=5;if(x>=200&&!score){score=1;t.textContent='Score 1, held '+(again>3)}},20);const f=()=>{g.fillStyle='#fff';g.fillRect(0,0,300,200);g.fillStyle='#a00';g.fillRect(x,90,20,20);requestAnimationFrame(f)};f()</script>");
        page("page-steps", &[("form.html", &form), ("game.html", &game)], 900, |h, _| {
            let look = |f: &str, p: &str| ask(&json!({"file": f, "width": 1280, "press": p}), h).map(|a| a.text);
            let t = look("form.html", "type your name = Ada; type Size = large; type Day = 2027-03-04; Order it").unwrap();
            assert!(t.contains("After typing \"Ada\" into \"your name\" at 1280 px: the page changed") && t.contains("New words on it: Ada takes Large on 2027-03-04"), "{t}");
            let t = look("form.html", "type #n = Bo; key Enter").unwrap();
            assert!(t.contains("After the key Enter at 1280 px: the page changed") && t.contains("New words on it: Enter: Bo"), "{t}");
            // what is not there is said, with what is
            let t = look("form.html", "type Street = x").unwrap_err();
            assert!(t.contains("There is no field called \"Street\". There is: \"your name\", \"size"), "{t}");
            let t = look("form.html", "type Size = Huge").unwrap_err();
            assert!(t.contains("it has no such choice, only Small, Large"), "{t}");
            // held long enough the thing gets there and the key repeats; a short press only moves it
            let t = look("game.html", "key Right; hold Right 1400; wait 0.2").unwrap();
            assert!(t.contains("After the key Right at 1280 px: the page changed") && t.contains("After holding Right for 1.4 s at 1280 px: the page changed") && t.contains("New words on it: Score 1, held true"), "{t}");
            assert!(t.contains("After waiting 0.2 s at 1280 px: nothing on the page changed."), "{t}");
        });
        // a point on the picture (and then only the width of the picture)
        page("page-point", &[("p.html", &whole("<h1>Point</h1><p id=\"t\">None</p><button id=\"far\" style=\"position:absolute;left:40px;top:1500px;width:200px;height:60px\" onclick=\"t.textContent='far one'\">Far</button>"))], 900, |h, _| {
            let t = ask(&json!({"file": "p.html", "press": "at 100,1530"}), h).unwrap().text;
            assert!(t.contains("After pressing at 100,1530 at 1280 px: the page changed") && t.contains("New words on it: far one") && !t.contains("390 px"), "{t}");
            let t = ask(&json!({"file": "p.html", "press": "at 5000,10"}), h).err().unwrap();
            assert!(t.contains("5000,10 is not on the page"), "{t}");
        });
    }
    /// what a page shows goes to the model: a file the model may not read must not get into it, by whatever way the page asks
    #[test]
    fn a_page_gets_no_file_its_model_may_not_read() {
        let out = r#"<img id="a" src="../o.svg"><img id="b" src=".env.svg"><img id="c" src="way/o.svg"><img id="own" src="in.svg"><img src="way/none.svg"><img src="none.svg"><iframe src="../s.txt"></iframe><object data="../s.txt"></object><link rel="stylesheet" href="../o.css"><style>@import "../i.css";@font-face{font-family:f;src:url(../f.woff)}p{font-family:f}</style><p>x</p><script src="../o.js"></script><video src="../v.mp4"></video><button onclick="window.open('../s.txt')">Window</button><a href="../s.txt">Go there</a><img src="file://127.0.0.1/c$/x.png">"#;
        let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"30\" height=\"30\"><rect width=\"30\" height=\"30\"/></svg>";
        page("page-shut", &[("p.html", &whole(out)), ("in.svg", svg), (".env.svg", svg), ("../o.svg", svg), ("../o.css", "p{color:red}"), ("../i.css", "p{margin:77px}"), ("../o.js", "window.got = 1; document.title = 'got'"), ("../s.txt", "SECRET")], 0, |h, d| {
            let link = d.join("ws").join("way");
            crate::os::way_to(&link, d);
            assert!(link.join("o.svg").is_file(), "the link was not made");
            let mut w = Window::open(h, 60).unwrap();
            w.go(&pagewin::file_url(&d.join("ws/p.html")).unwrap(), 1280).unwrap();
            let v = w.run("({ pics: ['a', 'b', 'c', 'own'].map((i) => document.getElementById(i).naturalWidth), p: getComputedStyle(document.querySelector('p')).color + getComputedStyle(document.querySelector('p')).marginTop, title: document.title })").unwrap();
            assert_eq!(v, json!({"pics": [0, 0, 0, 30], "p": "rgb(0, 0, 0)16px", "title": "t"}));
            for s in ["o.svg", "s.txt", "o.css", "i.css", "f.woff", "o.js", "v.mp4", "127.0.0.1"] {
                assert!(w.heard.shut.iter().any(|x| x.contains(s)), "{s}: {:?}", w.heard.shut);
            }
            // what is not there is told of the folder alone, not of what lies behind a link that leads out of it
            assert!(w.heard.gone == ["none.svg"] && w.heard.shut.iter().any(|x| x == "way/none.svg"), "{:?} {:?}", w.heard.gone, w.heard.shut);
            let t = |link: &str| {
                std::fs::write(d.join("ws/l.html"), whole(&format!("<h1>a</h1><a href=\"{}\">Link</a>", link))).unwrap();
                ask(&json!({"file": "l.html", "width": 800}), h).unwrap().text
            };
            assert!(t("way/none.txt") == t("way/s.txt") && t("none.txt").contains("not there: none.txt"), "{}", t("way/none.txt"));
            // a new window with it, and the page itself going there
            w.act(&Step::Press("Window".into())).unwrap();
            assert!(w.heard.notes.iter().any(|n| n.contains("opens a new window")), "{:?}", w.heard.notes);
            assert_eq!(w.call("Target.getTargets", json!({})).unwrap()["targetInfos"].as_array().unwrap().iter().filter(|t| t["type"] == json!("page")).count(), 1);
            w.act(&Step::Press("Go there".into())).unwrap();
            assert!(!w.run("document.documentElement.outerHTML").unwrap().to_string().contains("SECRET"));
            assert!(w.held.iter().all(|f| f.name.ends_with("p.html") || f.name.ends_with("in.svg")), "{:?}", w.held);
            drop(w);
            let _ = std::fs::remove_dir(d.join("ws/way"));
        });
    }
    /// nothing gets out: a listener on this PC hears nothing of a page that calls it in every way, and the model is told what is missing
    #[test]
    fn a_page_has_no_network_there() {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        l.set_nonblocking(true).unwrap();
        let p = whole(&r#"<link rel="preconnect" href="http://@"><link rel="stylesheet" href="http://@/c.css"><img src="http://@/a.png"><iframe src="http://@/f"></iframe><script>fetch("http://@/x").catch(() => {}); new WebSocket("ws://@/w"); navigator.sendBeacon("http://@/b", "1"); new Worker(URL.createObjectURL(new Blob(['fetch("http://@/k");new WebSocket("ws://@/v")']))); try { new RTCPeerConnection({ iceServers: [{ urls: "stun:@" }] }).createDataChannel("a") } catch (e) {} setTimeout(() => { window.open("http://@/o"); location.href = "http://@/l" }, 100)</script>"#.replace('@', &a.to_string()));
        page("page-net", &[("p.html", &p)], 0, |h, _| {
            let t = ask(&json!({"file": "p.html", "width": 800}), h);
            assert!(l.accept().is_err(), "somebody called");
            let t = t.unwrap().text;
            assert!(t.contains(&format!("It needs the internet, which it does not have here, so this is missing in what was looked at: http://{}/c.css", a)), "{t}");
        });
    }
    /// a script without an end costs the time there is and no more, and leaves nothing behind
    #[test]
    fn a_page_that_never_ends_is_ended() {
        page("page-loop", &[("p.html", &whole("<h1>a</h1><script>while (true) {}</script>"))], 0, |h, d| {
            let t = Instant::now();
            // (time enough for the browser to begin on a busy PC)
            let mut w = Window::open(h, 15).unwrap();
            let r = look(&mut w, &(h.file)("p.html").unwrap(), &[800], &[]);
            assert!(r.err().unwrap().contains("did not answer in time") && t.elapsed().as_secs() < 40, "{:?}", t.elapsed());
            drop(w);
            let left = || std::fs::read_dir(h.cfg.state_dir.join("pages-window")).unwrap().flatten().count();
            let t = Instant::now();
            while left() > 0 && t.elapsed().as_secs() < 60 {
                std::thread::sleep(Duration::from_millis(50));
            }
            let left: Vec<_> = std::fs::read_dir(h.cfg.state_dir.join("pages-window")).unwrap().flatten().collect();
            assert!(left.is_empty(), "{left:?} {}", d.display());
        });
    }
}
