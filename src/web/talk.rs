// The browser that models use, and the talk with it: over a pipe that only Vabrik has the other end of, never over a port, which other
// programs on this PC could reach. (check_page talks the same way, to a browser that is there for one look: toolbox/page.rs)
use crate::os::{start_talking, Kid};
use crate::util::*;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

pub const ENDED: &str = "The browser window was closed.";
pub const SLOW: &str = "The page did not answer in time.";
/// the page asks something in a small window of its own, and does nothing until it has its answer
pub const ASKS: &str = "The page asks something first.";
pub const STOPPED: &str = "The person stopped it. Do not go on there. Ask them what they want.";
/// for each process of it, and how many there may be: a page that runs wild takes its own process, and not the PC
const MEMORY_MB: usize = 4_000;
const PROGRAMS: u32 = 200;

pub struct Talk {
    to: File,
    from: Receiver<Value>,
    open: std::sync::Arc<std::sync::atomic::AtomicUsize>,
    kid: Option<Kid>,
    n: u64,
    /// what the browser told by itself, for run.rs
    pub news: VecDeque<Value>,
    /// has the person stopped it? Asked while a page is slow to answer, as long as `armed`
    pub halt: Option<Box<dyn Fn() -> bool + Send>>,
    pub armed: bool,
}
/// what the browser says by itself is kept only where run.rs needs it, and cut short: a page left open could fill the memory with it
fn worth(v: Value) -> Option<Value> {
    const KEPT: [&str; 7] = ["Target.targetCreated", "Target.targetInfoChanged", "Target.targetDestroyed", "Page.javascriptDialogOpening", "Page.javascriptDialogClosed", "Browser.downloadWillBegin", "Inspector.targetCrashed"];
    if v["id"].is_u64() {
        return Some(v);
    }
    let (p, i) = (&v["params"], &v["params"]["targetInfo"]);
    let cut = |v: &Value, n: usize| v.as_str().map(|s| s.chars().take(n).collect::<String>());
    KEPT.contains(&str_of(&v, "method")).then(|| {
        json!({"method": v["method"], "sessionId": v["sessionId"], "params": {"targetId": p["targetId"], "type": p["type"], "message": cut(&p["message"], 600), "suggestedFilename": cut(&p["suggestedFilename"], 200),
            "targetInfo": {"targetId": i["targetId"], "type": i["type"], "openerId": i["openerId"], "title": cut(&i["title"], 300), "url": cut(&i["url"], 3000)}}})
    })
}
/// its own profile: none of the person's own browser is in it, and what they sign in to here stays here
fn seed(profile: &Path) -> Result<(), String> {
    let d = profile.join("Default");
    if d.join("Preferences").exists() {
        return Ok(());
    }
    let prefs = json!({
        "credentials_enable_service": false,
        "profile": {"password_manager_enabled": false, "default_content_setting_values": {"notifications": 2, "geolocation": 2, "media_stream_camera": 2, "media_stream_mic": 2}},
        "signin": {"allowed": false, "allowed_on_next_startup": false},
        "download": {"prompt_for_download": true},
        "autofill": {"profile_enabled": false, "credit_card_enabled": false},
        "net": {"network_prediction_options": 2},
        "search": {"suggest_enabled": false}
    });
    std::fs::create_dir_all(&d).and_then(|_| std::fs::write(profile.join("First Run"), "")).and_then(|_| std::fs::write(d.join("Preferences"), prefs.to_string())).map_err(|e| format!("Could not set up the browser: {}", e))
}
impl Talk {
    /// `show`: a window the person can see and use. Without a screen (a box) it draws into nothing
    pub fn start(cfg: &Config, profile: &Path, show: bool) -> Result<Talk, String> {
        let exe = crate::os::find_browser().ok_or("There is no browser here that Vabrik can use: Microsoft Edge or Google Chrome.")?;
        seed(profile)?;
        let mut args: Vec<String> = vec![format!("--user-data-dir={}", profile.display())];
        args.extend(
            ["--no-first-run", "--no-default-browser-check", "--allow-browser-signin=false", "--disable-sync", "--disable-extensions", "--disable-component-extensions-with-background-pages", "--disable-default-apps", "--disable-background-mode",
             "--disable-breakpad", "--no-pings", "--disable-client-side-phishing-detection", "--disable-features=MediaRouter,DialMediaRouteProvider,OptimizationHints,Translate,msImplicitSignin", "--window-size=1280,900"]
            .map(String::from),
        );
        if !show {
            args.extend(["--headless=new", "--hide-scrollbars", "--mute-audio"].map(String::from));
        }
        args.push("about:blank".into());
        let (kid, to, mut out) = start_talking(cfg, &exe, &args, |r, w| vec!["--remote-debugging-pipe".into(), format!("--remote-debugging-io-pipes={},{}", r, w)], MEMORY_MB, PROGRAMS)?;
        let (tx, from) = channel();
        // (what lies there unread: beyond this only answers get in)
        let open = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let full = open.clone();
        std::thread::spawn(move || {
            let (mut all, mut buf, mut seen) = (vec![], vec![0u8; 1 << 16], 0);
            while let Ok(n) = out.read(&mut buf) {
                all.extend_from_slice(&buf[..n]);
                while let Some(i) = all[seen..].iter().position(|b| *b == 0).map(|i| i + seen) {
                    let one: Vec<u8> = all.drain(..=i).collect();
                    seen = 0;
                    let Some(v) = serde_json::from_slice(&one[..i]).ok().and_then(worth) else { continue };
                    if !v["id"].is_u64() && full.fetch_add(1, Ordering::SeqCst) > 2_000 {
                        full.fetch_sub(1, Ordering::SeqCst);
                        continue;
                    }
                    if tx.send(v).is_err() {
                        return;
                    }
                }
                seen = all.len();
                if n == 0 || all.len() > 80_000_000 {
                    return;
                }
            }
        });
        Ok(Talk { to, from, open, kid: Some(kid), n: 0, news: VecDeque::new(), halt: None, armed: false })
    }
    pub fn say(&mut self, session: &str, method: &str, params: Value) -> Result<u64, String> {
        self.n += 1;
        let mut m = json!({"id": self.n, "method": method, "params": params});
        if !session.is_empty() {
            m["sessionId"] = json!(session);
        }
        let mut b = m.to_string().into_bytes();
        b.push(0);
        self.to.write_all(&b).map_err(|_| ENDED.to_string())?;
        Ok(self.n)
    }
    /// `session`: the tab it is said to; empty: the browser itself
    pub fn call(&mut self, session: &str, method: &str, params: Value, most: Duration) -> Result<Value, String> {
        let id = self.say(session, method, params)?;
        let end = Instant::now() + most;
        loop {
            if self.armed && self.halt.as_ref().is_some_and(|h| h()) {
                return Err(STOPPED.into());
            }
            match self.from.recv_timeout(end.saturating_duration_since(Instant::now()).min(Duration::from_millis(250))) {
                Ok(v) if v["id"] == json!(id) => {
                    return match v["error"]["message"].as_str() {
                        Some(e) => Err(e.into()),
                        None => Ok(v["result"].clone()),
                    };
                }
                // (an answer nobody waits for any more)
                Ok(v) if v["id"].is_u64() => {}
                Ok(v) => {
                    let asks = v["method"] == json!("Page.javascriptDialogOpening") && str_of(&v, "sessionId") == session;
                    self.heard(v);
                    if asks {
                        return Err(ASKS.into());
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return Err(ENDED.into()),
                Err(RecvTimeoutError::Timeout) if Instant::now() >= end => return Err(SLOW.into()),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }
    fn heard(&mut self, v: Value) {
        self.open.fetch_sub(1, Ordering::SeqCst);
        if self.news.len() < 2_000 {
            self.news.push_back(v);
        }
    }
    /// what came by itself since the last look. Err: the browser is gone
    pub fn listen(&mut self) -> Result<(), String> {
        loop {
            match self.from.try_recv() {
                Ok(v) if v["id"].is_u64() => {}
                Ok(v) => self.heard(v),
                Err(std::sync::mpsc::TryRecvError::Empty) => return Ok(()),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return Err(ENDED.into()),
            }
        }
    }
}
impl Drop for Talk {
    fn drop(&mut self) {
        // (asked to close it writes down its cookies; what is ended at once forgets the sign-ins of the last half minute)
        if self.say("", "Browser.close", json!({})).is_ok() {
            let end = Instant::now() + Duration::from_secs(4);
            while Instant::now() < end && !matches!(self.from.recv_timeout(Duration::from_millis(200)), Err(RecvTimeoutError::Disconnected)) {}
        }
        self.kid.take();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn what_a_page_shouts_is_dropped_and_the_rest_is_cut_short() {
        let long = "x".repeat(1_000_000);
        assert!(worth(json!({"method": "Runtime.consoleAPICalled", "params": {"args": [{"value": long}]}})).is_none());
        assert!(worth(json!({"id": 3, "result": {"value": "y"}})).is_some_and(|v| v["result"]["value"] == json!("y")));
        let v = worth(json!({"method": "Target.targetInfoChanged", "params": {"targetInfo": {"targetId": "a", "type": "page", "title": long, "url": format!("https://a.example/{}", long)}}})).unwrap();
        assert!(v.to_string().len() < 4_000 && v["params"]["targetInfo"]["targetId"] == json!("a"));
        let v = worth(json!({"method": "Page.javascriptDialogOpening", "sessionId": "s", "params": {"type": "confirm", "message": long}})).unwrap();
        assert!(v["sessionId"] == json!("s") && str_of(&v["params"], "message").len() == 600 && v["params"]["type"] == json!("confirm"));
    }
}
