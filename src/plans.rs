// How full the owner's subscriptions are. Each maker's own program
// says it, on the sign-in it has: Vabrik asks that program and never the maker itself, and no model is asked, so looking costs nothing.
//   Claude  the program's control request "get_usage"; between two looks also its "rate_limit_event" (claude-rpc.mjs, "od_plan")
//   Gemini  `agy usage --output-format json`
//   Codex   `account/rateLimits/read` of its app-server
// Kept are only percentages and times (state\plans.json). Asked when somebody looks (the model menu, the Models page, /usage, the
// phone), and after an answer when the last look is five minutes old; never for a maker the owner is not signed in to.
use crate::core::Shared;
use crate::util::{kill_tree, local_time, now_ms, parse_iso_ms, read_json, str_of, write_json, Config};
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

pub const MAKERS: [&str; 3] = ["claude", "gemini", "codex"];
/// a look older than this is made again when somebody looks
const FRESH: u64 = 60_000;
/// and this long after the last one an answer leads to a new one
const AFTER: u64 = 300_000;
pub(crate) const WEEK: &str = "This week";
pub(crate) const HOURS: &str = "5 hours";

// ---------------------------------------------------------------- what the three programs say, as rows {t, used (percent), resets (ms)}
fn row(t: String, used: f64, resets: Option<u64>) -> Value {
    json!({"t": t, "used": (used.max(0.0) * 10.0).round() / 10.0, "resets": resets})
}
pub(crate) fn time(v: &Value) -> Option<u64> {
    v.as_str().and_then(parse_iso_ms).or_else(|| v.as_f64().filter(|n| *n > 0.0).map(|n| if n > 1e11 { n as u64 } else { (n * 1000.0) as u64 }))
}
/// the names Claude's program has for its limits
pub(crate) fn window_name(k: &str) -> Option<String> {
    Some(match k {
        "five_hour" | "session" => HOURS.into(),
        "seven_day" | "weekly_all" => WEEK.into(),
        "seven_day_opus" => format!("{}, Opus", WEEK),
        "seven_day_sonnet" => format!("{}, Sonnet", WEEK),
        _ => return None,
    })
}
/// the "rate_limits" of Claude's get_usage
pub fn claude_rows(v: &Value) -> Vec<Value> {
    let mut out: Vec<Value> = vec![];
    for l in v["limits"].as_array().into_iter().flatten() {
        let Some(used) = l["percent_precise"].as_f64().or(l["percent"].as_f64()) else { continue };
        let kind = str_of(l, "kind");
        let mut t = window_name(kind).unwrap_or_else(|| match str_of(l, "group") {
            "session" => HOURS.into(),
            "weekly" => WEEK.into(),
            _ => crate::projects::one_line(&kind.replace('_', " "), 40),
        });
        if let Some(m) = l["scope"]["model"]["display_name"].as_str().filter(|m| !m.is_empty()) {
            t = format!("{}, {}", t, crate::projects::one_line(m, 30));
        }
        out.push(row(t, used, time(&l["resets_at"])));
    }
    if out.is_empty() {
        for k in ["five_hour", "seven_day", "seven_day_opus", "seven_day_sonnet"] {
            if let Some(used) = v[k]["utilization"].as_f64() {
                out.push(row(window_name(k).unwrap_or_default(), used, time(&v[k]["resets_at"])));
            }
        }
    }
    let x = &v["extra_usage"];
    if let Some(used) = x["utilization"].as_f64().filter(|_| x["is_enabled"] == json!(true)) {
        out.push(row("Extra usage".into(), used, None));
    }
    out
}
/// the "rate_limit_info" of one answer: the window it counted toward, and the others where the program names them. Here a window's
/// use is a part of 1 and its time in seconds
pub fn claude_event(v: &Value) -> Vec<Value> {
    let one = |k: &str, w: &Value| Some(row(window_name(k)?, w["utilization"].as_f64()? * 100.0, time(&w["resetsAt"])));
    let mut out: Vec<Value> = v["unifiedWindows"].as_object().into_iter().flatten().filter_map(|(k, w)| one(k, w)).collect();
    if let Some(r) = one(str_of(v, "rateLimitType"), v).filter(|r| !out.iter().any(|o| o["t"] == r["t"])) {
        out.push(r);
    }
    out
}
/// what `agy usage` prints. Vabrik works with its Gemini models; the limits of the others are shown once something is used of them
pub fn gemini_rows(v: &Value) -> Vec<Value> {
    let mut out = vec![];
    for g in v["command"]["data"]["groups"].as_array().into_iter().flatten() {
        let name = str_of(g, "name");
        for b in g["buckets"].as_array().into_iter().flatten() {
            let Some(left) = b["remaining_fraction"].as_f64() else { continue };
            let t = match str_of(b, "window") {
                "weekly" => WEEK.to_string(),
                "5h" => HOURS.to_string(),
                w => crate::projects::one_line(w, 30),
            };
            let own = name.starts_with("Gemini");
            if own || left < 1.0 {
                out.push(row(if own { t } else { format!("{}, {}", t, crate::projects::one_line(name, 40)) }, (1.0 - left) * 100.0, time(&b["reset_time"])));
            }
        }
    }
    out
}
/// the answer of Codex's account/rateLimits/read
pub fn codex_rows(v: &Value) -> Vec<Value> {
    let r = &v["rateLimits"];
    let mut out = vec![];
    for k in ["primary", "secondary"] {
        let w = &r[k];
        let Some(used) = w["usedPercent"].as_f64() else { continue };
        let t = match w["windowDurationMins"].as_u64() {
            Some(300) => HOURS.to_string(),
            Some(10_080) => WEEK.to_string(),
            Some(m) if m % 1_440 == 0 => format!("{} days", m / 1_440),
            Some(m) => format!("{} hours", m.div_ceil(60)),
            None => if k == "primary" { HOURS } else { WEEK }.to_string(),
        };
        out.push(row(t, used, time(&w["resetsAt"])));
    }
    if let Some(left) = r["individualLimit"]["remainingPercent"].as_f64() {
        out.push(row("Spending limit".into(), 100.0 - left, time(&r["individualLimit"]["resetsAt"])));
    }
    out
}
/// a limit whose time is over starts again from nothing
pub(crate) fn aged(r: &Value, now: u64) -> Value {
    let mut r = r.clone();
    if r["resets"].as_u64().is_some_and(|t| t <= now) {
        (r["used"], r["resets"]) = (json!(0.0), Value::Null);
    }
    r
}
/// "today at 18:00", "Wednesday at 18:00", "3 January"
pub fn when(ms: u64, now: u64) -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let (t, n) = (local_time(ms), local_time(now));
    // days since 1 March of the year 0 (as in every calendar without tables)
    let day = |t: &crate::util::LocalTime| {
        let (y, m) = if t.month > 2 { (t.year as i64, t.month as i64 - 3) } else { (t.year as i64 - 1, t.month as i64 + 9) };
        365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + t.day as i64 - 1
    };
    let at = format!("{:02}:{:02}", t.hour, t.minute);
    match day(&t) - day(&n) {
        0 => format!("today at {}", at),
        1 => format!("tomorrow at {}", at),
        // (1 March of the year 0 was a Wednesday)
        2..=6 => format!("{} at {}", DAYS[(day(&t) + 3).rem_euclid(7) as usize], at),
        _ => format!("{} {}", t.day, MONTHS[(t.month as usize).clamp(1, 12) - 1]),
    }
}
/// 99%, <1%
pub fn percent(used: f64) -> String {
    if used > 0.0 && used < 1.0 { "<1%".into() } else { format!("{}%", used.floor()) }
}
/// "This week 99% (starts again Wednesday at 18:00)"
fn words(r: &Value, now: u64) -> String {
    let t = r["resets"].as_u64().map(|t| format!(" (starts again {})", when(t, now))).unwrap_or_default();
    format!("{} {}{}", str_of(r, "t"), percent(r["used"].as_f64().unwrap_or(0.0)), t)
}

// ---------------------------------------------------------------- asking
/// a program that takes lines and gives lines: these go in, and the first line `take` can use comes out. The program is ended then
pub(crate) fn talk<T: Send + 'static>(mut cmd: Command, lines: &[Value], ms: u64, take: impl Fn(&Value) -> Option<Result<T, String>> + Send + 'static) -> Result<T, String> {
    let mut child = cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    let pid = child.id();
    let (mut to, from) = (child.stdin.take().ok_or("no stdin")?, child.stdout.take().ok_or("no stdout")?);
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for l in std::io::BufReader::new(from).lines() {
            let Ok(l) = l else { break };
            if let Some(r) = serde_json::from_str::<Value>(&l).ok().and_then(|v| take(&v)) {
                let _ = tx.send(r);
                break;
            }
        }
    });
    let text: String = lines.iter().map(|l| format!("{}\n", l)).collect();
    let sent = to.write_all(text.as_bytes()).and_then(|_| to.flush()).map_err(|e| e.to_string());
    let r = sent.and_then(|_| rx.recv_timeout(Duration::from_millis(ms)).unwrap_or_else(|_| Err("no answer".into())));
    // (its input ends first: it may tidy up after itself)
    drop(to);
    let t0 = Instant::now();
    while child.try_wait().is_ok_and(|x| x.is_none()) {
        if t0.elapsed() > Duration::from_millis(1500) {
            kill_tree(pid);
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    r
}
/// `maker`: one of MAKERS, or another account of Claude's (accounts.rs, key)
fn ask(cfg: &Config, maker: &str) -> Result<Vec<Value>, String> {
    let home = cfg.state_dir.join("plans");
    std::fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let acc = crate::accounts::of_key(maker);
    match acc.map_or(maker, |_| "claude") {
        "claude" => {
            let mut c = crate::claude::cli_command(cfg, acc.unwrap_or(""));
            // (this look is what that switch would leave out; no message, no tool and no file goes with it)
            c.env_remove("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC").env("DISABLE_TELEMETRY", "1").env("DISABLE_ERROR_REPORTING", "1").env("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1");
            c.args(["-p", "--verbose", "--input-format", "stream-json", "--output-format", "stream-json", "--restricted", "--strict-mcp-config", "--setting-sources", "user", "--permission-mode", "manual", "--tools", ""]).current_dir(&home);
            let q = |id: &str, r: Value| json!({"type": "control_request", "request_id": id, "request": r});
            let v = talk(c, &[q("start", json!({"subtype": "initialize"})), q("usage", json!({"subtype": "get_usage", "skip_behaviors": true}))], 20_000, |v| {
                let r = &v["response"];
                (v["type"] == json!("control_response") && r["request_id"] == json!("usage")).then(|| match str_of(r, "subtype") {
                    "success" => Ok(r["response"].clone()),
                    _ => Err("its program does not tell".into()),
                })
            })?;
            if v["rate_limits_available"] == json!(false) {
                return Err("this sign-in has no limits to show".into());
            }
            some(claude_rows(&v["rate_limits"]))
        }
        "gemini" => {
            let mut c = crate::gemini::cli_command(cfg);
            c.args(["usage", "--output-format", "json"]).current_dir(&home);
            let (_, out) = crate::claude::run_with_timeout(c, 20_000).map_err(|_| "no answer")?;
            let v = out.lines().find_map(|l| serde_json::from_str::<Value>(l.trim()).ok()).unwrap_or(Value::Null);
            some(gemini_rows(&v))
        }
        "codex" => {
            let mut c = crate::codex::cli_command(cfg);
            c.args(crate::codex::codex_args()).arg("app-server").current_dir(&home);
            let hello = json!({"clientInfo": {"name": "vabrik", "title": "Vabrik", "version": "1.0.0"}, "capabilities": null});
            let v = talk(c, &[json!({"id": 1, "method": "initialize", "params": hello}), json!({"method": "initialized"}), json!({"id": 2, "method": "account/rateLimits/read", "params": null})], 20_000, |v| {
                (v["id"] == json!(2) && v["method"].is_null()).then(|| if v["result"].is_object() { Ok(v["result"].clone()) } else { Err("its program does not tell".into()) })
            })?;
            some(codex_rows(&v))
        }
        _ => Err("unknown".into()),
    }
}
fn some(l: Vec<Value>) -> Result<Vec<Value>, String> {
    if l.is_empty() { Err("its program named no limit".into()) } else { Ok(l) }
}
fn file(cfg: &Config) -> PathBuf {
    cfg.state_dir.join("plans.json")
}
/// one writer of the file (and one look at a time for each maker: accounts.rs, turn)
static WRITING: Mutex<()> = Mutex::new(());

impl Shared {
    fn plans_change(&self, f: impl FnOnce(&mut Value)) {
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let p = file(&self.cfg);
        let mut v = read_json(&p).filter(Value::is_object).unwrap_or(json!({}));
        f(&mut v);
        let _ = write_json(&p, &v);
    }
    pub(crate) fn plan_signed(&self, maker: &str) -> bool {
        let st = match (maker, crate::accounts::of_key(maker)) {
            (_, Some(acc)) => self.account_status(acc),
            ("gemini", _) => self.gemini_status(),
            _ => self.codex_status(),
        };
        st["state"] == json!("signed-in")
    }
    /// what is known now, for every maker the owner is signed in to: {list: [{maker, name, at, rows: [{t, used, resets, when}], why}]}
    pub fn plans_view(&self) -> Value {
        let (v, now) = (read_json(&file(&self.cfg)).unwrap_or(Value::Null), now_ms());
        let accounts = self.accounts();
        let list: Vec<Value> = self
            .plan_keys()
            .iter()
            .filter(|m| self.plan_signed(m))
            .map(|m| {
                let p = &v[m.as_str()];
                let rows: Vec<Value> = p["rows"].as_array().into_iter().flatten().map(|r| aged(r, now)).map(|mut r| {
                    r["when"] = json!(r["resets"].as_u64().map(|t| when(t, now)));
                    r
                }).collect();
                let mut e = json!({"maker": m, "name": self.plan_name(m), "at": p["at"], "asked": p["asked"], "full": p["full"], "rows": rows, "why": p["why"]});
                if let Some(acc) = crate::accounts::of_key(m).filter(|a| !a.is_empty() || accounts.several()) {
                    e["account"] = json!(acc);
                }
                e
            })
            .collect();
        // (whoever asks for Claude's plan means the one of the account for new chats: accounts.rs, plans_as)
        crate::accounts::plans_as(json!({"list": list}), &accounts.first)
    }
    /// one maker's rows as they were kept, and `full`: when all of them were last known
    pub(crate) fn plan_rows(&self, maker: &str) -> Value {
        read_json(&file(&self.cfg)).map(|v| v[maker].clone()).unwrap_or(Value::Null)
    }
    /// its program said that this limit is used up, whatever the last look found
    pub(crate) fn plan_full(&self, maker: &str, up: &crate::accounts::Up) {
        let t = up.row.clone().unwrap_or_else(|| HOURS.into());
        let had = self.plan_rows(maker)["rows"].as_array().into_iter().flatten().find(|r| r["t"] == json!(t)).and_then(|r| aged(r, now_ms())["resets"].as_u64());
        self.plans_put(maker, vec![row(t, 100.0, up.until.or(had))], false);
    }
    pub(crate) fn plans_drop(&self, maker: &str) {
        self.plans_change(|v| {
            v.as_object_mut().map(|o| o.remove(maker));
        });
    }
    /// numbers came in: all of a maker's (`whole`), or some of them
    pub(crate) fn plans_put(&self, maker: &str, rows: Vec<Value>, whole: bool) {
        let now = now_ms();
        self.plans_change(|v| {
            let p = &mut v[maker];
            let mut l: Vec<Value> = if whole { vec![] } else { p["rows"].as_array().cloned().unwrap_or_default() };
            for r in rows {
                match l.iter_mut().find(|o| o["t"] == r["t"]) {
                    Some(o) => *o = r,
                    None => l.push(r),
                }
            }
            (p["rows"], p["at"], p["why"]) = (json!(l), json!(now), Value::Null);
            if whole {
                // (when all of them were last known: a part that comes in between says nothing about the others)
                (p["asked"], p["full"]) = (json!(now), json!(now));
            }
        });
        self.emit(json!({"t": "plans"}));
    }
    /// the sign-in may be another account's now: how full the other one's plan was says nothing about it
    pub(crate) fn plans_new(&self, maker: &str) {
        self.plans_change(|v| {
            if v[maker].is_object() {
                v[maker] = json!({"asked": 0});
            }
        });
    }
    /// ask the makers whose last look is older than `ms`, all at once, and wait for them
    pub fn plans_look(self: &Arc<Self>, ms: u64) -> Value {
        // (and their lists of models, when those are old: models.rs)
        self.models_due();
        let l: Vec<_> = self
            .plan_keys()
            .into_iter()
            .filter(|m| self.plan_signed(m))
            .map(|m| {
                let me = self.clone();
                std::thread::spawn(move || me.plan_look(&m, ms))
            })
            .collect();
        for t in l {
            let _ = t.join();
        }
        self.plans_view()
    }
    pub(crate) fn plan_look(&self, m: &str, ms: u64) {
        let _one = crate::accounts::turn(&format!("plan of {}", m)).lock().unwrap_or_else(|e| e.into_inner());
        // (somebody else looked while this one waited)
        if self.plan_rows(m)["asked"].as_u64().is_some_and(|t| now_ms().saturating_sub(t) < ms) {
            return;
        }
        match ask(&self.cfg, m) {
            Ok(r) => self.plans_put(m, r, true),
            Err(e) => {
                self.plans_change(|v| (v[m]["why"], v[m]["asked"]) = (json!(e), json!(now_ms())));
                self.emit(json!({"t": "plans"}));
            }
        }
    }
    pub fn plans_now(self: &Arc<Self>) -> Value {
        self.plans_look(FRESH)
    }
    /// an answer on a subscription is done: look again if the last look is old, and say in the chat when a limit gets close
    pub(crate) fn plans_after(self: &Arc<Self>, maker: &str, sid: Option<String>) {
        if !MAKERS.contains(&maker) && crate::accounts::of_key(maker).is_none() {
            return;
        }
        // (a test looks by itself, when it wants to)
        if !self.cfg.test_mode {
            self.plans_look(AFTER);
        }
        if let Some(sid) = sid {
            self.plans_warn(maker, &sid);
        }
    }
    /// once at 75% and once at 90% of each limit, until it starts again
    pub(crate) fn plans_warn(&self, maker: &str, sid: &str) {
        let now = now_ms();
        let mut said: Option<Value> = None;
        self.plans_change(|v| {
            let p = &mut v[maker];
            for r in p["rows"].as_array().cloned().unwrap_or_default() {
                let r = aged(&r, now);
                let (t, used) = (str_of(&r, "t").to_string(), r["used"].as_f64().unwrap_or(0.0));
                let step = if used >= 90.0 { 90 } else if used >= 75.0 { 75 } else { 0 };
                let was = p["told"][&t]["step"].as_u64().unwrap_or(0);
                if step > was && said.as_ref().is_none_or(|s| s["used"].as_f64() < Some(used)) {
                    said = Some(r);
                }
                if step != was {
                    p["told"][&t] = json!({"step": step});
                }
            }
        });
        if let Some(r) = said {
            let t = str_of(&r, "t");
            let of = t.strip_prefix(WEEK).map(|m| format!("of this week's limit{}", m)).or_else(|| (t == HOURS).then(|| "of its 5-hour limit".into())).unwrap_or_else(|| format!("of its limit \"{}\"", t));
            let again = r["resets"].as_u64().map(|t| format!(" It starts again {}.", when(t, now))).unwrap_or_default();
            self.emit(json!({"t": "notice", "sid": sid, "level": "info", "text": format!("{}: {} {} is used.{}", self.plan_name(maker), percent(r["used"].as_f64().unwrap_or(0.0)), of, again)}));
        }
    }
    /// for /usage: one line for each subscription
    pub(crate) fn plans_words(self: &Arc<Self>) -> String {
        let (v, now) = (self.plans_now(), now_ms());
        let mut l: Vec<String> = v["list"].as_array().into_iter().flatten().map(|p| {
            let rows: Vec<String> = p["rows"].as_array().into_iter().flatten().map(|r| words(r, now)).collect();
            format!("{}: {}.", str_of(p, "name"), if rows.is_empty() { format!("not known ({})", p["why"].as_str().unwrap_or("nobody has asked yet")) } else { rows.join(", ") })
        }).collect();
        if self.devin_status()["state"] == json!("signed-in") {
            l.push(format!("Devin: not known. {}.", crate::devin::NO_COUNT));
        }
        if l.is_empty() { String::new() } else { format!("Used of your subscriptions:\n{}", l.join("\n")) }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(l: &[Value]) -> Vec<(String, f64, Option<u64>)> {
        l.iter().map(|r| (str_of(r, "t").to_string(), r["used"].as_f64().unwrap_or(-1.0), r["resets"].as_u64())).collect()
    }
    /// what the three programs answer (Claude's and Gemini's as they came on 28 Dec 2026, shortened)
    #[test]
    fn the_answers_of_the_three_programs() {
        let t = parse_iso_ms("2026-12-30T18:00:00+00:00");
        let c = json!({"five_hour": null, "seven_day": {"utilization": 42, "resets_at": "2026-12-30T18:00:00+00:00"}, "extra_usage": {"is_enabled": false, "utilization": null},
            "limits": [{"kind": "weekly_all", "group": "weekly", "percent": 42, "percent_precise": 42.26, "resets_at": "2026-12-30T18:00:00+00:00", "scope": null},
                {"kind": "weekly_scoped", "group": "weekly", "percent": 0, "resets_at": "2026-12-30T18:00:00+00:00", "scope": {"model": {"id": null, "display_name": "Fable"}}},
                {"kind": "session", "group": "session", "percent": 7, "resets_at": null, "scope": null}, {"kind": "odd", "percent": null}]});
        assert_eq!(said(&claude_rows(&c)), [("This week".into(), 42.3, t), ("This week, Fable".into(), 0.0, t), ("5 hours".into(), 7.0, None)]);
        // (an answer without the list)
        let old = json!({"five_hour": {"utilization": 12.5, "resets_at": "2026-12-30T18:00:00+00:00"}, "seven_day": {"utilization": 3}, "extra_usage": {"is_enabled": true, "utilization": 20}});
        assert_eq!(said(&claude_rows(&old)), [("5 hours".into(), 12.5, t), ("This week".into(), 3.0, None), ("Extra usage".into(), 20.0, None)]);
        // the event of one answer: parts of 1, seconds
        let e = json!({"status": "allowed", "rateLimitType": "five_hour", "utilization": 0.3, "resetsAt": 1_798_653_600});
        assert_eq!(said(&claude_event(&e)), [("5 hours".into(), 30.0, Some(1_798_653_600_000))]);
        assert_eq!(said(&claude_event(&json!({"unifiedWindows": {"seven_day": {"utilization": 0.991, "resetsAt": 1_798_653_600}, "new_one": {"utilization": 1}}, "rateLimitType": "seven_day", "utilization": 0.9}))), [("This week".into(), 99.1, Some(1_798_653_600_000))]);
        assert!(claude_event(&json!({"status": "allowed"})).is_empty() && claude_rows(&Value::Null).is_empty());
        let g = json!({"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": [
            {"name": "Gemini Models", "buckets": [{"window": "weekly", "remaining_fraction": 0.924, "reset_time": "2026-12-30T18:00:00Z"}, {"window": "5h", "remaining_fraction": 1}]},
            {"name": "Claude and GPT models", "buckets": [{"window": "weekly", "remaining_fraction": 1}, {"window": "5h", "remaining_fraction": 0.5}]}]}}});
        assert_eq!(said(&gemini_rows(&g)), [("This week".into(), 7.6, t), ("5 hours".into(), 0.0, None), ("5 hours, Claude and GPT models".into(), 50.0, None)]);
        let x = json!({"rateLimits": {"primary": {"usedPercent": 25, "windowDurationMins": 300, "resetsAt": 1_798_653_600}, "secondary": {"usedPercent": 5, "windowDurationMins": 10_080}}});
        assert_eq!(said(&codex_rows(&x)), [("5 hours".into(), 25.0, Some(1_798_653_600_000)), ("This week".into(), 5.0, None)]);
    }
    #[test]
    fn times_and_percentages_in_words() {
        let now = 1_798_200_000_000; // 25 Dec 2026, a Friday, in the middle of the day in most places
        let day = 86_400_000;
        assert!(when(now + 60_000, now).starts_with("today at ") && when(now + day, now).starts_with("tomorrow at "));
        assert!(when(now + 2 * day, now).starts_with("Sunday at ") && when(now + 5 * day, now).starts_with("Wednesday at "), "{}", when(now + 5 * day, now));
        assert_eq!(when(now + 9 * day, now), "3 January");
        assert_eq!([percent(0.0), percent(0.4), percent(99.9), percent(120.0)], ["0%", "<1%", "99%", "120%"]);
        // (a limit whose time is over)
        assert_eq!(aged(&json!({"t": "x", "used": 80.0, "resets": now - 1}), now), json!({"t": "x", "used": 0.0, "resets": null}));
        assert_eq!(aged(&json!({"t": "x", "used": 80.0, "resets": now + 1}), now)["used"], json!(80.0));
    }
}
