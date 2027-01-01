// The settings pages of the owner's phone and of a controlling PC. This PC says what stands on a page, in a few plain kinds of lines
// (a switch, a choice, words to change, buttons, a line that opens another page), and the device draws them: what is added here later
// needs no new app. Every press goes through the function behind the window's own switch or button, with its checks.
//
// What stays at the PC, on purpose: signing in, keys and codes, pairing and the network, folders and files by their place, showing a
// project on other devices, on which computers its work may run, letting a send go that the secrets check stopped, giving a declined task to another
// role, and installing programs that need a click of Windows. A project whose material stays on this PC has no pages here at all: the names
// of its files and what was found out about it never go to a phone (docs/SECURITY.md rule 9).
use crate::core::Shared;
use crate::phonefiles::Who;
use crate::policies;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub(crate) const SET_OPS: [&str; 3] = ["set_page", "set_do", "look_set"];

// ---------------------------------------------------------------- the kinds of lines
pub(crate) fn head(t: &str) -> Value {
    json!({"k": "head", "t": t})
}
pub(crate) fn note(t: impl Into<String>) -> Value {
    json!({"k": "note", "t": t.into()})
}
pub(crate) fn warn(t: impl Into<String>) -> Value {
    json!({"k": "note", "t": t.into(), "tone": "warn"})
}
pub(crate) fn sw(key: &str, t: &str, say: impl Into<String>, on: bool) -> Value {
    json!({"k": "switch", "key": key, "t": t, "say": say.into(), "on": on})
}
/// `opts`: (value, name, what it means)
pub(crate) fn pick(key: &str, t: &str, say: impl Into<String>, value: Value, opts: Vec<(Value, String, String)>) -> Value {
    // (what never asks, and what merges with nobody looking, is tapped twice on a phone)
    let o: Vec<Value> = opts.into_iter().map(|(v, t, s)| json!({"v": v, "t": t, "say": s, "sure": v == json!("auto+") || key == "pulls" && v == json!("all")})).collect();
    json!({"k": "pick", "key": key, "t": t, "say": say.into(), "value": value, "options": o})
}
pub(crate) fn opt(v: &str, t: &str, say: &str) -> (Value, String, String) {
    (json!(v), t.into(), say.into())
}
pub(crate) fn words(key: &str, t: &str, say: impl Into<String>, value: &str, max: usize, lines: usize) -> Value {
    json!({"k": "words", "key": key, "t": t, "say": say.into(), "value": value, "max": max, "lines": lines})
}
/// a button. `sure`: pressed a second time before it does anything
pub(crate) fn act(key: &str, t: &str) -> Value {
    json!({"k": "do", "key": key, "t": t})
}
pub(crate) fn sure(key: &str, t: &str) -> Value {
    json!({"k": "do", "key": key, "t": t, "sure": true})
}
pub(crate) fn line(t: &str, end: impl Into<String>, say: impl Into<String>) -> Value {
    json!({"k": "line", "t": t, "end": end.into(), "say": say.into()})
}
pub(crate) fn go(page: &str, t: &str, end: impl Into<String>) -> Value {
    json!({"k": "go", "page": page, "t": t, "end": end.into()})
}
/// the same with a sign before it (an app from before draws none)
fn sign(mut x: Value, ic: &str) -> Value {
    x["ic"] = json!(ic);
    x
}
/// room between two groups of lines
fn gap() -> Value {
    json!({"k": "gap"})
}
/// lines and buttons that belong together
pub(crate) fn card(items: Vec<Value>) -> Value {
    json!({"k": "card", "items": items})
}
/// how full the drive of the models is
fn room(v: &Value) -> Option<Value> {
    let (t, full) = crate::away::space(v)?;
    let mut r = line("Space on the drive", t, "");
    r["full"] = json!(full);
    Some(card(vec![r]))
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
pub(crate) fn on(v: &Value) -> Result<bool, String> {
    v.as_bool().ok_or_else(|| "That switch is on or off.".into())
}
fn num(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| v.as_str().and_then(|s| s.trim().replace(',', ".").parse().ok()))
}
pub(crate) fn gb_of(bytes: u64) -> String {
    format!("{:.1} GB", bytes as f64 / 1e9)
}
fn gb(mib: &Value) -> String {
    format!("{:.1} GB", mib.as_f64().unwrap_or(0.0) / 1024.0)
}
/// the address of a page, and not a place on this PC: a phone does not get to ask which files lie where
fn is_link(t: &str) -> bool {
    let b = t.as_bytes();
    (3..=300).contains(&t.len()) && t.contains('/') && !t.contains('\\') && !t.starts_with(['/', '.', '~', '"', '\'']) && !(b[1] == b':' && b[0].is_ascii_alphabetic()) && !t.to_lowercase().starts_with("file:")
}
/// a place in a list, with a mark of what stands there: a button that was drawn before the list changed does not do it to the next
/// one. (The name of a file here is a place on this PC, and does not go out)
fn placed(n: usize, what: &str) -> String {
    format!("{}-{}", n, &crate::egress::sha256_hex(what.as_bytes())[..8])
}
/// what one of the files on "Add a model" is called, or a link beside it
fn of_look(m: &Value, x: &Value) -> String {
    format!("{} {}", str_of(m, "name"), x.as_str().unwrap_or_else(|| str_of(x, "name")))
}
fn gone() -> String {
    "That is not on this page any more.".into()
}

impl Shared {
    /// a project's pages: only for one the device may see, and whose material may leave this PC
    fn set_pid(&self, pid: &str) -> Result<Value, String> {
        let r = self.phone_open(pid)?;
        Ok(r)
    }
    pub(crate) fn set_page(self: &Arc<Self>, page: &str, pid: &str) -> Result<Value, String> {
        if let Some(p) = page.strip_prefix("p:") {
            let rec = self.set_pid(pid)?;
            return self.set_project(p, pid, &rec);
        }
        if let Some((kind, rest)) = crate::phoneback::mine(page) {
            return self.set_back(kind, rest);
        }
        if let Some(rest) = crate::phoneplace::mine(page) {
            return self.set_place(rest);
        }
        match page {
            "" => Ok(self.set_root()),
            "models" => Ok(self.set_models()),
            "accounts" => Ok(self.set_accounts()),
            "chats" => Ok(self.set_chats()),
            "permissions" => Ok(self.set_permissions()),
            "addons" => Ok(self.set_addons()),
            "more" => Ok(self.set_more()),
            n if n.starts_with("one:") => self.set_one(&n[4..]),
            "away" => Ok(self.set_away()),
            "updates" => Ok(self.set_updates()),
            "news" => Ok(self.set_news()),
            "jobs" => Ok(self.set_jobs()),
            "schedule" => Ok(self.set_timed()),
            "hooks" => Ok(self.set_hooks()),
            "connectors" => Ok(self.set_connect()),
            "screen" => Ok(self.set_screen()),
            "plugins" => Ok(self.set_plugins()),
            "finds" => Ok(self.set_finds()),
            "own" => Ok(self.set_own()),
            "research" => Ok(self.set_research()),
            // (an app from before may still have this page open)
            "defaults" => Ok(self.set_permissions()),
            "notes" => Ok(self.set_notes()),
            "mind" => Ok(self.set_mind()),
            "pcs" => Ok(self.set_pcs()),
            "scores" => {
                let l = self.set_scores(None);
                Ok(json!({"title": "Scores", "items": l}))
            }
            "max" if crate::maxmode::HERE => Ok(self.set_max()),
            "keys" => Ok(json!({"title": "Shortcuts", "items": [card(crate::shorts::KEYS.iter().filter(|k| k.2.contains('p')).map(|k| line(k.0, "", k.1)).collect()), note("Write the sign first. A list opens where there is something to choose.")]})),
            "usage" => Ok(self.set_usage("")),
            n if n.starts_with("usage:") => Ok(self.set_usage(&n[6..])),
            n if n.starts_with("room:") => self.set_room(&n[5..]),
            n if n.starts_with("sets:") => self.set_sets(&n[5..]),
            n if n.starts_with("note:") => self.set_note(&n[5..]),
            #[cfg(feature = "voice")]
            "voice" => Ok(self.set_voice()),
            _ => Err("This PC has no such page.".into()),
        }
    }
    /// one press. Gives {"page": the page as it is now}, with "say" (a word about what happened) or "ask" + "seen" (what the owner has
    /// to say yes to first: the same press with that "seen" does it)
    pub(crate) fn set_do(self: &Arc<Self>, who: &Who, page: &str, pid: &str, key: &str, v: &Value, seen: Option<&str>) -> Result<Value, String> {
        let name = self.lock().projects.recs.get(pid).map(|r| str_of(r, "name").to_string()).unwrap_or_default();
        let r = if page == "p:" && key == "delete" {
            self.set_gone(pid, seen)
        } else if let Some(p) = page.strip_prefix("p:") {
            self.set_pid(pid).and_then(|rec| self.set_project_do(p, pid, &rec, key, v))
        } else if let Some(sid) = page.strip_prefix("room:") {
            self.set_room_do(who, sid, key, v)
        } else if let Some((kind, rest)) = crate::phoneback::mine(page) {
            self.set_back_do(kind, rest, key, v)
        } else if let Some(rest) = crate::phoneplace::mine(page) {
            self.set_place_do(rest, key, v)
        } else if page == "max" {
            self.set_max_do(key)
        } else if page == "news" && key == "show" {
            self.news_off(*v != json!(true));
            Ok(json!({}))
        } else if let Some(id) = key.strip_prefix("stop:").filter(|_| page == "jobs") {
            // (one of a chat that this device does not show is not known to it)
            let sid = self.jobs_view(None)["list"].as_array().into_iter().flatten().find(|x| x["id"] == json!(id)).and_then(|x| x["sid"].as_str().map(String::from));
            if sid.is_some_and(|s| !self.phone_sid_visible(&s) || self.phone_sid_locked(&s)) { Err("This PC has no such program.".into()) } else { self.job_stop(id) }
        } else if page == "schedule" {
            self.set_timed_do(key, v)
        } else if page == "hooks" {
            self.set_hooks_do(key, v)
        } else if page == "connectors" {
            self.set_connect_do(key)
        } else if page == "screen" {
            self.set_screen_do(key)
        } else {
            self.set_app_do(page, key, v, seen)
        };
        let at = if pid.is_empty() { String::new() } else { format!(" of {}", name) };
        let to = match v {
            Value::Null => String::new(),
            Value::String(s) => format!(" to \"{}\"", one_line(s, 60)),
            v => format!(" to {}", one_line(&v.to_string(), 60)),
        };
        // (what was written about a file is the chat's, and no line of the log)
        let to = if page.starts_with("changes:") || page.starts_with("folder:") { String::new() } else { to };
        let what = format!("{}{}: {}{}", if page.is_empty() { "settings" } else { page.trim_start_matches("p:") }, at, one_line(key, 60), to);
        match &r {
            Ok(x) if !x["ask"].is_null() => {}
            Ok(_) => self.phone_log(who.fp, "set_do", true, what),
            Err(e) => self.phone_log(who.fp, "set_do", false, format!("{}: {}", what, one_line(e, 160))),
        }
        let mut out = r?;
        if !out.is_object() {
            out = json!({});
        }
        // a yes is wanted first (mode.rs): said as every question is that the device puts to its owner, with the request that is their yes
        if let Some(l) = out["ask"].as_array() {
            let l = l.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
            let say = match (v == &json!(true), l.is_empty()) {
                (true, true) => "Something is running on the PC that this stops. Go on?".to_string(),
                (true, false) => format!("This stops what is running on the PC now: {}.", l),
                (false, _) => format!("This stops {}.", l),
            };
            out = json!({"ask": say, "op": "set_do", "again": {"page": page, "pid": pid, "key": key, "value": v, "seen": out["seen"]},
                "button": if v == &json!(true) { "Stop it and turn on" } else { "Stop it and turn off" }});
        }
        // (a question that says it all itself; some bring the request that is their yes: phoneplace.rs)
        if out["ask"].is_string() && out["again"].is_null() {
            (out["op"], out["again"]) = (json!("set_do"), json!({"page": page, "pid": pid, "key": key, "value": v, "seen": out["mark"]}));
        }
        // (a page that is gone with what was on it, such as a role's, is left by the device)
        out["page"] = self.set_page(page, pid).unwrap_or(Value::Null);
        Ok(out)
    }

    /// "Delete this project": the question first, and with the yes to it (`seen`: its mark) it goes (gone.rs)
    fn set_gone(self: &Arc<Self>, pid: &str, seen: Option<&str>) -> Result<Value, String> {
        self.set_pid(pid)?;
        let mut r = self.project_gone(pid, seen.unwrap_or(""))?;
        if r["ask"].is_string() {
            r["button"] = json!("Delete");
        } else {
            r["say"] = json!(format!("\"{}\" is deleted. Its folder is still there.", str_of(&r, "name")));
        }
        Ok(r)
    }

    // ---------------------------------------------------------------- Settings: the ten pages of the window (options.rs)
    fn set_root(self: &Arc<Self>) -> Value {
        let m = self.model_view();
        let loaded = m["cardId"].as_str().filter(|_| self.lock().running()).map(|id| self.card_name(id)).unwrap_or_else(|| if m["modeOn"] == json!(false) && self.mode_has() { "model mode off".into() } else { String::new() });
        let signed: Vec<String> = self.makers().into_iter().filter(|m| m.1 == "signed-in").map(|m| m.0).collect();
        let free = if self.nocode_all() { self.freedom_new() } else { self.freedom_all() };
        let job = self.updates_job();
        let all = crate::options::all(&self.cfg);
        let mut l = vec![
            json!({"k": "find", "t": "Find a setting", "items": self.set_find()}),
            sign(go("accounts", "Accounts", if signed.len() > 2 { format!("{} signed in", signed.len()) } else { signed.join(", ") }), "person"),
            sign(go("models", "Models on this PC", loaded), "chip"),
            gap(),
            sign(go("chats", "Chats", ""), "chat"),
            sign(go("permissions", "Permissions", free_name(free)), "lock"),
            sign(go("mind", "About you", ""), "edit"),
        ];
        #[cfg(feature = "voice")]
        l.push(sign(go("voice", "Voice at the PC", if crate::voice::Settings::load(&self.cfg.state_dir).enabled { "on" } else { "off" }), "speaker"));
        // (the app itself has this page. One from before has it on top already, and does not draw this line)
        l.push(json!({"k": "own", "page": "look", "t": "Look", "ic": "look"}));
        l.push(gap());
        l.push(sign(go("pcs", "Phone and PCs", ""), "phone"));
        l.push(sign(go("addons", "Add-ons", self.connect_count()), "link"));
        l.push(sign(go("updates", "Updates and help", if job.is_object() { str_of(&job, "what").to_string() } else { String::new() }), "refresh"));
        l.push(gap());
        l.push(sw("all", "Show all options", if all { "On: every page shows all it has." } else { "Off: what is rarely needed stands behind \"More options\"." }, all));
        l.push(gap());
        l.push(sign(go("more", "More", if self.runs_paused() { "paused" } else { "" }), "more"));
        json!({"title": "Settings", "items": l, "ten": true})
    }
    /// what is opened to work with, as behind "More" in the window
    fn set_more(self: &Arc<Self>) -> Value {
        let run = self.jobs_view(None)["list"].as_array().map_or(0, |l| l.len());
        let next = self.timed_view(None)["list"].as_array().and_then(|l| l.first().and_then(|x| x["soon"].as_str().map(String::from))).unwrap_or_default();
        json!({"title": "More", "items": [
            go("research", "Research", ""), go("schedule", "Schedules", next), go("jobs", "Programs still running", if run > 0 { run.to_string() } else { String::new() }),
        ]})
    }
    /// "Find a setting": each line of options.rs with its page here. One without a page says where it is
    fn set_find(&self) -> Vec<Value> {
        crate::options::OPTIONS.iter().map(|x| {
            let page = match (x.page, x.at) {
                _ if crate::options::AT_PC.contains(&x.name) => "",
                ("project" | "chat", _) => "",
                ("you", "notes") => "notes",
                ("you", _) => "mind",
                ("devices", _) => "pcs",
                (_, "own") => "own",
                (_, "max") if crate::maxmode::HERE => "max",
                (_, "max") => "",
                (_, "connect") => "connectors",
                (_, "plugins") => "plugins",
                (_, "hooks") => "hooks",
                (p, _) => p,
            };
            let at = crate::options::place(x);
            json!({"t": x.name, "say": if crate::options::AT_PC.contains(&x.name) { format!("At the PC: {}", at) } else { at }, "w": x.words, "page": page})
        }).collect()
    }
    /// the end of a page: what is rarely needed. An app that knows "fold" puts all that follows behind this line; one from before shows it
    fn fold(&self, what: &str) -> Value {
        let mut h = head("More options");
        if !crate::options::all(&self.cfg) {
            h["fold"] = json!(what);
        }
        h
    }
    /// the makers with a plan: their names, and how each sign-in stands
    fn makers(self: &Arc<Self>) -> Vec<(String, String)> {
        let cat = self.catalogue();
        ["claude", "codex", "gemini", "devin"].iter().filter_map(|p| cat.iter().find(|m| m["provider"] == json!(p)).map(|m| (crate::projects::provider_name(p).to_string(), str_of(m, "signin").to_string()))).flat_map(|m| self.accounts_each(m)).collect()
    }
    fn set_accounts(self: &Arc<Self>) -> Value {
        let mut l = vec![];
        let plans = self.plans_now();
        for (name, st) in self.makers() {
            let p = list(&plans["list"]).iter().find(|p| str_of(p, "name") == name).cloned().unwrap_or_default();
            let mut c = vec![line(&name, match st.as_str() { "signed-in" => "signed in", "not-signed-in" => "signed out", "missing" => "not on this PC yet", "error" => "does not answer", _ => "looking..." }, "")];
            if st == "signed-in" {
                c.extend(list(&p["rows"]).iter().map(|r| {
                    let n = r["used"].as_f64().unwrap_or(0.0);
                    let mut x = line(str_of(r, "t"), format!("{} used", crate::plans::percent(n)), r["when"].as_str().map(|w| format!("Starts again {}", w)).unwrap_or_default());
                    x["full"] = json!((n / 100.0).clamp(0.0, 1.0));
                    x
                }));
                if let Some(w) = p["why"].as_str() {
                    c.push(note(format!("The last look brought nothing: {}.", w)));
                }
                if name == "Devin" {
                    c.push(note(format!("{}.", crate::devin::NO_COUNT)));
                }
            }
            l.push(card(c));
        }
        // (several accounts of Claude's: who may step in, accounts.rs)
        l.extend(self.accounts_page());
        let paid = self.services_view();
        if !paid.is_empty() {
            l.push(head("Paid by use"));
            for s in &paid {
                let (usd, limit) = (s["usd"].as_f64().unwrap_or(0.0), s["limit"].as_f64().unwrap_or(0.0));
                let mut x = line(str_of(s, "name"), format!("${:.2} of ${:.0}", usd, limit), "This month");
                if limit > 0.0 {
                    x["full"] = json!((usd / limit).clamp(0.0, 1.0));
                }
                l.push(x);
            }
        }
        // (models that a maker brought out since)
        let v = self.updates_view();
        if !list(&v["newModels"]).is_empty() {
            l.push(head("New from these companies"));
            for m in list(&v["newModels"]) {
                let added = str_of(m, "status") == "added";
                let mut r = line(str_of(m, "label"), if added { "a favorite" } else { "new" }, "");
                r["act"] = json!({"key": format!("{}:{}/{}", if added { "take" } else { "list" }, str_of(m, "provider"), str_of(m, "id")), "t": if added { "Take off" } else { "Make a favorite" }});
                l.push(r);
            }
        }
        l.push(note("You sign in, and add a paid service, at the PC: Settings, Accounts."));
        json!({"title": "Accounts", "items": l})
    }
    fn set_chats(&self) -> Value {
        let v = self.chats_prefs();
        let is = |k: &str| v[k] == json!(true);
        let mut l = vec![
            head("While a model works"),
            sw("aside", "Answer my messages at once", "On: the model answers what you write while it works, and goes on with its work. Off: your message waits until the model is done.", is("aside")),
            sw("suggest", "Suggest my next message", "On: a likely next message stands in grey in the empty box. Nothing is ever sent by itself. Off: the box stays empty.", is("suggest")),
            head("When a chat gets full"),
            sw("auto", "Make room by itself", "On: older messages are summed up, and the model goes on from the summary. You still see all of them. Off: a full chat goes on only after you make room in it.", is("auto")),
        ];
        if is("auto") {
            let mut o: Vec<(Value, String, String)> = crate::context::LEVELS.iter().map(|n| (json!(n), format!("{}% full", n), String::new())).collect();
            if !is("chosen") {
                o.insert(0, (json!(0), "Just before it is full".into(), "As each model's maker set it".into()));
            }
            l.push(pick("at", "When", "", if is("chosen") { v["at"].clone() } else { json!(0) }, o));
        }
        let guard = self.guard_enabled();
        let g = sw("guard", "Stop the model when it repeats itself", "On: a model that does the same thing again and again is stopped, and you are told. Off: it goes on until you stop it.", guard);
        if guard {
            l.push(self.fold("stop a model that repeats itself"));
        }
        l.push(g);
        json!({"title": "Chats", "items": l})
    }
    fn set_addons(&self) -> Value {
        json!({"title": "Add-ons", "items": [
            go("connectors", "Connectors", self.connect_count()), note("Services such as GitHub, Notion or Jira, for every model."),
            self.fold("plugins, hooks"), go("plugins", "Plugins", ""), go("hooks", "Hooks", self.hooks_count()),
            note("Skills and the game kit for Godot are at the PC: Settings, Add-ons."),
        ]})
    }
    /// everybody's permissions: how much a chat may do alone, what models may use, and the rest
    fn set_permissions(self: &Arc<Self>) -> Value {
        let mut l = vec![head("How much may a new chat do alone?")];
        let mut p = pick("free", "Permission mode", "A chat with a stricter mode of its own keeps it.", json!(if self.nocode_all() { self.freedom_new() } else { self.freedom_all() }.word()), if self.nocode_all() { vec![
            opt("itself", crate::freedom::ITSELF.0, crate::freedom::ITSELF.1),
            opt("auto+", "Auto+", "Never asks. It may delete, install, send and publish on its own."),
        ] } else { vec![
            opt("manual", "Manual", "Asks before every change and every command."),
            opt("edits", "Edits", "Edits files in its folder without asking. Asks before commands."),
            opt("auto", "Auto", "Edits files, runs commands, uses git and downloads in its folder without asking. Asks before it sends or publishes something, deletes work, touches other folders or changes this PC."),
            opt("auto+", "Auto+", "Never asks. It may delete, install, send and publish on its own."),
        ] });
        p["open"] = json!(true);
        l.push(p);
        l.push(head("What may models use?"));
        // (a phone may switch these off, never on: SECURITY.md)
        let mut any = false;
        for (key, t, on, say, can) in [
            ("weboff", "Websites", crate::web::is_on(&self.cfg), "Models can open websites and work there, in a browser window of their own on the PC.", true),
            ("off", "Programs on this PC", crate::screen::is_on(&self.cfg), "Models can work in the programs on the PC, as you do with mouse and keyboard.", cfg!(windows)),
        ] {
            if can {
                any |= on;
                l.push(if on { sw(key, t, format!("{} You can switch it off here, and on again only at the PC.", say), true) } else { line(t, "off", "Switched on at the PC only: Settings, Permissions.") });
            }
        }
        if any {
            l.push(go("screen", "What they do now", if self.screen.busy().is_some() { "at work" } else { "" }));
        }
        let (v, came) = (self.policies_view(None), policies::defaults());
        let (mut top, mut rest) = (vec![], vec![]);
        for p in list(&v["list"]) {
            let k = str_of(p, "key");
            if k == "localWeb" || p["value"] != came[k] { top.push(p.clone()) } else { rest.push(p.clone()) }
        }
        l.extend(self.policy_lines(&top, None));
        let rest = self.policy_lines(&rest, None);
        if !rest.is_empty() {
            l.push(self.fold("tools, web for companies' models, declined tasks"));
            l.extend(rest);
        }
        json!({"title": "Permissions", "items": l})
    }
    /// one model of this PC: load it, delete it, make it faster, change its settings
    fn set_one(self: &Arc<Self>, key: &str) -> Result<Value, String> {
        let v = self.updates_view();
        let idle = !v["job"].is_object();
        let m = list(&v["local"]).iter().find(|m| str_of(m, "key") == key && !key.is_empty()).ok_or_else(gone)?;
        let ids: Vec<&str> = list(&m["cards"]).iter().filter_map(Value::as_str).collect();
        let mine = v["mine"].as_object().into_iter().flatten().enumerate().find(|(_, (k, _))| *k == str_of(m, "file")).map(|(n, (k, x))| (placed(n, k), x));
        let mut l = vec![card(vec![line("Takes on the drive", crate::away::gb(m["size"].as_u64().unwrap_or(0)), [str_of(m, "say"), mine.as_ref().map(|x| str_of(x.1, "why")).unwrap_or("")].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" "))])];
        l.extend(self.load_lines(Some(&ids), ids.len() > 1));
        for s in list(&m["sets"]) {
            let t = if list(&m["sets"]).len() > 1 { format!("Settings of {}", str_of(s, "label")) } else { "Settings, and making it faster".to_string() };
            l.push(go(&format!("sets:{}", str_of(s, "id")), &t, if s["offer"] == json!(true) { "its maker recommends others" } else { crate::sets::whose(s) }));
        }
        if let Some((n, x)) = mine.filter(|_| idle) {
            match str_of(x, "status") {
                "available" => l.push(act(&format!("download-mine:{}", n), "Download the newer file")),
                "downloaded" | "testing" => l.push(act(&format!("trial-mine:{}", n), "Test the newer file")),
                _ => {}
            }
        }
        if idle {
            let (word, yes) = crate::away::words(m);
            let mut del = sure(&format!("away:{}", key), word);
            (del["again"], del["soft"]) = (json!(yes), json!(true)); // (red only at the second tap)
            l.push(del);
        }
        Ok(json!({"title": str_of(m, "name"), "items": l, "live": !idle}))
    }
    /// models that can be loaded or stopped, a line each. `of`: only these; else those that have no page of their own
    fn load_lines(self: &Arc<Self>, of: Option<&[&str]>, names: bool) -> Vec<Value> {
        let (m, running) = (self.model_view(), self.lock().running());
        let (up, can) = (self.cpu_up(), m["canStart"] == json!(true));
        let paged: Vec<String> = if of.is_some() { vec![] } else { list(&self.updates_view()["local"]).iter().flat_map(|m| list(&m["cards"]).iter().filter_map(|c| c.as_str().map(String::from)).collect::<Vec<_>>()).collect() };
        let mut rows = vec![];
        for c in self.cards_view() {
            let id = str_of(&c, "id").to_string();
            let mine = of.map_or(!paged.contains(&id), |l| l.contains(&id.as_str()));
            if !mine || c["valid"] == json!(false) || running && m["cardId"] == c["id"] {
                continue;
            }
            let cpu = self.card_is_cpu(&id);
            let t = if of.is_some() && !names { "Load it now".to_string() } else { str_of(&c, "label").to_string() };
            let mut r = line(&t, if up.contains(&id) { "on the processor" } else if cpu { "for the processor" } else { "" }, if of.is_some() && !names { "It is loaded by itself when a chat needs it.".to_string() } else { one_line(str_of(&c, "description"), 120) });
            if up.contains(&id) {
                r["act"] = json!({"key": format!("cpu-stop:{}", id), "t": "Stop"});
            } else if cpu || can {
                r["act"] = json!({"key": format!("load:{}", id), "t": "Load"});
            } else if of.is_some() && !names {
                continue;
            }
            rows.push(r);
        }
        rows
    }
    fn card_name(&self, id: &str) -> String {
        self.cards_view().iter().find(|c| c["id"] == json!(id)).map(|c| str_of(c, "label").to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| id.into())
    }
    fn set_models(self: &Arc<Self>) -> Value {
        let (m, running) = (self.model_view(), self.lock().running());
        let mut l = vec![];
        let switching = m["switching"].as_bool();
        if self.mode_has() {
            let mut s = sw("mode", "Model mode", "On: stops Linux and its containers, so the models get the whole graphics card. Off: starts them again.", switching.unwrap_or(m["modeOn"] == json!(true)));
            if let Some(to) = switching {
                s["busy"] = json!(if to { "Making room" } else { "Giving the room back" });
            }
            l.push(s);
            if !str_of(&m, "switchError").is_empty() {
                l.push(warn(str_of(&m, "switchError")));
            }
        }
        let phase = str_of(&m, "phase");
        if running {
            let name = self.card_name(str_of(&m, "cardId"));
            let mut c = vec![line(&name, if phase == "ready" { "loaded" } else { "loading" }, "")];
            if m["vramMiB"].is_u64() {
                c.push(line("On the graphics card", gb(&m["vramMiB"]), ""));
            }
            if m["ramMiB"].is_u64() {
                c.push(line("In memory", gb(&m["ramMiB"]), ""));
            }
            if let Some(t) = m["tps"].as_f64().filter(|t| *t > 0.0) {
                c.push(line("Speed", format!("{:.0} tokens a second", t), ""));
            }
            c.push(sure("stop", "Stop it"));
            l.push(card(c));
        } else if phase == "crashed" {
            let tail = list(&m["logTail"]).iter().rev().filter_map(Value::as_str).find(|s| !s.trim().is_empty()).unwrap_or("").to_string();
            l.push(warn(format!("{} stopped by itself. {}", self.card_name(str_of(&m, "cardId")), one_line(&tail, 200))));
        }
        if !str_of(&m, "blocked").is_empty() && !running && switching.is_none() {
            l.push(note(str_of(&m, "blocked")));
        }
        let v = self.updates_view();
        let job = &v["job"];
        let idle = !job.is_object();
        if !idle {
            let t = str_of(job, "text");
            l.push(card(vec![line(if t.is_empty() { str_of(job, "what") } else { t }, job["pct"].as_u64().map(|p| format!("{}%", p)).unwrap_or_default(), ""), act("halt", "Stop")]));
        }
        let others = self.load_lines(None, true);
        let local = list(&v["local"]);
        if !local.is_empty() || !others.is_empty() {
            l.push(head("Your models"));
            l.extend(local.iter().map(|m| {
                let st = str_of(&v["mine"][str_of(m, "file")], "status");
                let size = crate::away::gb(m["size"].as_u64().unwrap_or(0));
                let mut g = go(&format!("one:{}", str_of(m, "key")), str_of(m, "name"), if matches!(st, "available" | "downloaded") { format!("{}, {}", state(st), size) } else { size });
                g["say"] = json!(crate::away::brief(m));
                g
            }));
            l.extend(others);
            // (a file that no model uses yet can have a newer one too)
            for (n, (k, x)) in v["mine"].as_object().into_iter().flatten().enumerate().filter(|(_, (k, _))| !local.iter().any(|m| str_of(m, "file") == k.as_str())) {
                let st = str_of(x, "status");
                let mut r = line(k.rsplit(['\\', '/']).next().unwrap_or(k), state(st), str_of(x, "why"));
                if idle && matches!(st, "available" | "downloaded" | "testing") {
                    let down = st == "available";
                    r["act"] = json!({"key": format!("{}:{}", if down { "download-mine" } else { "trial-mine" }, placed(n, k)), "t": if down { "Download" } else { "Test" }});
                }
                l.push(r);
            }
            l.extend(room(&v));
        }
        l.push(gap());
        l.push(go("own", "Add a model", ""));
        l.push(self.fold(if crate::maxmode::HERE { "new models to try, exams, scores, max mode" } else { "new models to try, exams, scores" }));
        let n = list(&v["finds"]).iter().filter(|f| worth(f)).count();
        l.push(go("finds", "New models to try", if n > 0 { n.to_string() } else { String::new() }));
        l.push(go("scores", "Scores", ""));
        if crate::maxmode::HERE {
            l.push(go("max", "Max mode", if self.max_on() { "on" } else { "off" }));
        }
        // (what came out; one is started at the PC, where the plan it uses is signed in)
        let x = self.exam_view();
        let done: Vec<Value> = list(&x["list"]).iter().filter(|m| m["line"].is_string()).map(|m| line(str_of(m, "label"), "", format!("{}. {}", str_of(m, "line"), str_of(m, "more")))).collect();
        if x["run"].is_object() || !done.is_empty() {
            l.push(head("Exams"));
            if x["run"].is_object() {
                l.push(line(&format!("Exam of {}", str_of(&x["run"], "label")), &format!("{} of {}", x["run"]["done"], x["run"]["of"]), ""));
            }
            l.extend(done);
        }
        json!({"title": "Models on this PC", "items": l, "live": job.is_object() || switching.is_some() || matches!(phase, "starting" | "loading")})
    }
    /// may a page for this device name that project?
    fn phone_shows(&self, pid: &str) -> bool {
        self.phone_pid_visible(pid) && self.phone_open(pid).is_ok()
    }
    fn set_away(&self) -> Value {
        let v = self.runs_view();
        let (s, sum) = (&v["settings"], &v["summary"]);
        let mut l = vec![];
        if sum.is_object() {
            let mut c = vec![line(str_of(sum, "title"), "", "")];
            for (k, t) in [("done", "Done"), ("waiting", "Waiting for you"), ("failed", "Did not work")] {
                // (a project that is hidden on other devices is not named here)
                let of: Vec<&Value> = list(&sum[k]).iter().filter(|x| x["pid"].as_str().is_none_or(|p| self.phone_shows(p))).collect();
                for x in of.iter().take(8) {
                    c.push(line(str_of(x, "title"), t, str_of(x, "project")));
                }
                if of.len() > 8 {
                    c.push(note(format!("and {} more", of.len() - 8)));
                }
            }
            c.push(act("summary-off", "Read"));
            l.push(card(c));
        }
        if v["paused"] == json!(true) {
            l.push(warn(format!("Work is paused: {}", str_of(&v, "reason"))));
        }
        l.push(sw("resumeOnOpen", "Go on where it stopped", "Work that was running when Vabrik closed starts again when it opens.", s["resumeOnOpen"] == json!(true)));
        l.push(sw("keepAwake", "Keep this PC awake while models work", "The PC may sleep again when the work is done.", s["keepAwake"] == json!(true)));
        l.push(sw("pauseOnSleep", "Pause when this PC goes to sleep", "Continues when the PC wakes up.", s["pauseOnSleep"] == json!(true)));
        let cur = s["awayMinutes"].as_u64().unwrap_or(20);
        let mut o: Vec<u64> = vec![5, 10, 20, 30, 60, 120];
        if !o.contains(&cur) {
            o.push(cur);
        }
        l.push(pick("awayMinutes", "You count as away after", "When you come back, you get a summary of what happened.", json!(cur), o.into_iter().map(|m| (json!(m), format!("{} minutes", m), String::new())).collect()));
        json!({"title": "While you are away", "items": l})
    }

    // ---------------------------------------------------------------- updates
    fn set_updates(&self) -> Value {
        let v = self.updates_view();
        if v["missing"] == json!(true) {
            return json!({"title": "Updates and help", "items": [note(crate::updates::no_view(&v))]});
        }
        let mut l = vec![];
        if let Some((title, text, gone)) = crate::own::told(&self.cfg) {
            let mut c = vec![warn(title), note(text)];
            if gone {
                c.push(act("ownread", "OK"));
            }
            l.push(card(c));
        }
        l.push(go("news", "What's new", crate::renew::VERSION));
        let job = &v["job"];
        let idle = crate::updates::free(job);
        let checked = v["checked"].as_object().and_then(|c| c.values().filter_map(Value::as_u64).max());
        if idle {
            l.push(card(vec![line("Looked for updates", checked.map(ago).unwrap_or_else(|| "never".into()), ""), act("check", "Look now")]));
        }
        if job.is_object() {
            let t = str_of(job, "text");
            l.push(card(vec![line(if t.is_empty() { str_of(job, "what") } else { t }, job["pct"].as_u64().map(|p| format!("{}%", p)).unwrap_or_default(), ""), act("halt", "Stop")]));
        }
        if let Some(e) = v["error"].as_str() {
            l.push(warn(e));
        }
        if let Some(w) = v["testsWait"].as_str() {
            // (who works where may be a project that this device does not see)
            l.push(note(if w.contains(" is working in ") && !crate::termdesk::here() { "Tests wait: a team is at work." } else { w }));
        }
        let (s, came) = (&v["settings"], crate::updates::usual());
        l.push(sw("set:check", "Keep things current", "On: once a day it looks for updates, downloads them and tests them while you are away. Off: nothing is downloaded or tested unless you start it here.", s["check"] == json!(true)));
        // (what somebody changed stands in sight, the rest behind the fold)
        let mut rest = vec![];
        let mut put = |k: &str, x: Value| if s[k] == came[k] { rest.push(x) } else { l.push(x) };
        if s["check"] == json!(true) {
            for (k, t, say) in [
                ("autoEngine", "The engine", "Tested with your models before it replaces the old one."),
                ("autoCli", "Claude Code, Codex and Pi", ""),
                ("autoMine", "My model files", ""),
                ("autoTune", "Faster settings", "Looks for a faster way to run each model that Vabrik set up, while you are away."),
                ("autoNew", "Try new models", "One a week, from known publishers."),
                ("pictures", "Picture parts", "A small extra file that lets a model see pictures."),
                ("onMetered", "Also on metered internet", ""),
            ] {
                put(k, sw(&format!("set:{}", k), t, say, s[k] == json!(true)));
            }
            if s["autoNew"] == json!(true) {
                put("anyLicence", sw("set:anyLicence", "Also models under unusual licences", "", s["anyLicence"] == json!(true)));
            }
        }
        put("when", pick("set:when", "When to test", "A test needs the whole graphics card.", s["when"].clone(), vec![opt("away", "When I'm away", ""), opt("always", "Whenever the card is free", ""), opt("ask", "Only when I say so", "")]));
        for (k, t, o) in [("monthlyGb", "Downloads, at most per month", [50u64, 100, 150, 300, 600]), ("maxFileGb", "Largest model", [15, 20, 30, 45, 60])] {
            let cur = s[k].as_u64().unwrap_or(0);
            let mut o = o.to_vec();
            if !o.contains(&cur) {
                o.push(cur);
            }
            put(k, pick(&format!("set:{}", k), t, "", json!(cur), o.into_iter().map(|g| (json!(g), format!("{} GB", g), String::new())).collect()));
        }
        let h: Vec<&Value> = list(&v["history"]).iter().rev().take(12).collect();
        if !h.is_empty() {
            l.push(head("What changed"));
            for x in h {
                let mut r = line(str_of(x, "text"), if x["undone"] == json!(true) { "undone".into() } else { ago(x["at"].as_u64().unwrap_or(0)) }, "");
                if idle && x["undone"] != json!(true) && crate::updates::undoes(x) {
                    r["act"] = json!({"key": format!("undo:{}", x["n"]), "t": "Undo", "sure": true});
                }
                l.push(r);
            }
        }
        l.push(head("Help"));
        l.push(go("keys", "Shortcuts", ""));
        l.push(note("The tutorial, and bringing chats over, are at the PC: Settings, Updates and help."));
        l.push(self.fold("what may update, when to test, downloads, engine and programs"));
        l.extend(rest);
        l.push(head("What you use"));
        let mut engines = vec![("engine".to_string(), "Engine (llama.cpp)".to_string(), &v["engine"])];
        engines.extend(v["moreEngines"].as_object().into_iter().flatten().map(|(k, e)| (format!("engine:{}", k), format!("Engine, {}", str_of(e, "name")), e)));
        for (key, name, e) in engines.iter().filter(|x| x.2.is_object()) {
            let (st, cur, new, here) = (str_of(e, "status"), str_of(e, "current"), str_of(&e["latest"], "tag"), e["latest"]["here"] == json!(true));
            let mut r = line(name, state(st), if new.is_empty() || new == cur { format!("Build {}", cur) } else { format!("Build {}, newest {}", cur, new) });
            if idle && matches!(st, "available" | "failed") && !here {
                r["act"] = json!({"key": format!("download:{}", key), "t": "Download"});
            } else if idle && matches!(st, "available" | "downloaded" | "testing" | "failed") {
                r["act"] = json!({"key": format!("trial:{}", key), "t": "Test"});
            }
            l.push(r);
        }
        for (k, c) in v["clis"].as_object().into_iter().flatten() {
            let (st, cur, new) = (str_of(c, "status"), str_of(c, "current"), str_of(c, "latest"));
            // (a program that is not here yet is put on at the PC: its maker's terms are read there)
            if cur.is_empty() {
                continue;
            }
            let mut r = line(str_of(c, "name"), state(st), if new.is_empty() || new == cur { format!("Version {}", cur) } else { format!("Version {}, newest {}", cur, new) });
            if idle && matches!(st, "available" | "waiting" | "failed" | "by-hand") {
                r["act"] = json!({"key": format!("install:{}", k), "t": "Update"});
            }
            l.push(r);
        }
        json!({"title": "Updates and help", "items": l, "live": !idle})
    }
    /// what each model's finished work was worth, by kind of work: in one project, or in all of them
    fn set_scores(&self, pid: Option<&str>) -> Vec<Value> {
        let mut l = vec![];
        let v = self.score_view(pid);
        let t = list(&v["table"]);
        if t.is_empty() {
            l.push(note("Nothing scored yet: scores come with finished tasks."));
        }
        let mut kind = "";
        for r in t {
            if str_of(r, "kind") != kind {
                kind = str_of(r, "kind");
                l.push(head(&capital(kind)));
            }
            let mins = r["medianMs"].as_f64().map(|m| if m < 90_000.0 { format!(", {:.0} s each", m / 1000.0) } else { format!(", {:.0} min each", m / 60_000.0) }).unwrap_or_default();
            l.push(line(crate::chats::short(str_of(r, "label")), format!("{:.0}%", r["rate"].as_f64().unwrap_or(0.0) * 100.0), format!("{} of {} accepted{}", r["pass"], r["n"], mins)));
        }
        l
    }
    /// the owner's own word on every model: a note, and whether its work is checked by another one first (notes.rs)
    /// what is kept about the owner, for every chat (toolbox/mind.rs). What came from a folder that stays on the PC is not shown here
    fn set_mind(&self) -> Value {
        use crate::toolbox::mind::STYLES;
        let v = self.mind_page();
        let mut l = vec![sw("nocode", "I don't write code", "On: models ask what you want to make, decide the technical part themselves and show no code. Chats work by themselves in their folder and ask only before something goes online, is sent, installed or deleted for good. A new project saves its finished work without asking you.", v["nocode"] == json!(true))];
        l.push(words("you", "About you", "Every model reads this before it answers: what you do, how you like to work.", str_of(&v, "you"), 1500, 5));
        let own = str_of(&v, "style");
        let mut o: Vec<(Value, String, String)> = STYLES.iter().map(|s| (json!(if s.2.is_empty() { "" } else { s.0 }), s.0.to_string(), s.1.to_string())).collect();
        if !own.is_empty() && !STYLES.iter().any(|s| s.0 == own) {
            o.push((json!(own), "Your own".into(), own.into()));
        }
        l.push(pick("style", "Answers", "For all chats. One chat can have its own: write /style in it.", json!(own), o));
        l.push(head("To remember"));
        l.push(sw("learn", "Models may add notes about you", "What you say about yourself, for later chats.", v["learn"] == json!(true)));
        l.push(words("add", "Something new", "In a chat, write it after a # and a space.", "", 400, 1));
        let all: Vec<&Value> = list(&v["list"]).iter().filter(|e| e["folder"].is_null()).collect();
        let line = |e: &Value, say: String| {
            let id = str_of(e, "id");
            let mut w = words(&format!("line:{}", id), str_of(e, "text"), say, str_of(e, "text"), 400, 2);
            w["row"] = json!(true);
            w["drop"] = json!(format!("line-off:{}", id));
            w
        };
        l.extend(all.iter().filter(|e| e["area"].is_null()).take(80).map(|e| line(e, if e["by"] == json!("owner") { String::new() } else { format!("Kept by {}", str_of(e, "model")) })));
        // (toolbox/taste.rs)
        l.push(head("Your taste"));
        l.push(sw("taste", "Learn and use my taste", "From your own words about what models made for you. A model is told the few lines that fit what you ask for, and your message stays as you wrote it. Off: nothing is learned, and no model is told any of it.", v["taste"] == json!(true)));
        for a in crate::toolbox::taste::AREAS {
            l.extend(all.iter().filter(|e| str_of(e, "area") == a.0).map(|e| {
                let n = e["signs"].as_array().map_or(0, |s| s.len());
                let how = if e["by"] == json!("owner") { "you wrote it".to_string() } else if n > 1 { format!("seen {} times", n) } else { "seen once".into() };
                line(e, format!("{}, {}", a.1, how))
            }));
        }
        if all.iter().any(|e| e["area"].is_string()) {
            l.push(sure("taste-gone", "Delete all of your taste"));
        }
        // (a project that is hidden on other devices, or stays on the PC, is not named here)
        for p in list(&v["tasteOff"]).iter().filter(|p| self.phone_shows(str_of(p, "id"))) {
            l.push(act(&format!("taste-on:{}", str_of(p, "id")), &format!("Tell it in {} again", str_of(p, "name"))));
        }
        l.push(self.fold("notes on models"));
        l.push(go("notes", "Notes on models", ""));
        json!({"title": "About you", "items": l})
    }
    fn set_notes(&self) -> Value {
        let mut l = vec![note("Every architect that has the model on its team reads your note. The work of one that is always checked waits until another model has reviewed it.")];
        for m in crate::models::in_order(self.catalogue()) {
            let say = one_line(str_of(&m, "ownerNote"), 120);
            let mut g = go(&format!("note:{}", crate::notes::mkey(&m)), crate::chats::short(str_of(&m, "label")), if m["trust"] == json!("verify") { "always checked" } else { "" });
            g["say"] = json!(say);
            l.push(g);
        }
        json!({"title": "Notes on models", "items": l})
    }
    fn set_note(&self, key: &str) -> Result<Value, String> {
        let m = self.catalogue().into_iter().find(|m| crate::notes::mkey(m) == key).ok_or_else(gone)?;
        let trust = if m["trust"] == json!("verify") { "verify" } else { "normal" };
        let l = vec![
            words("note", "Your note", "What every architect must keep in mind about it.", str_of(&m, "ownerNote"), 2000, 4),
            pick("trust", "Its work", "", json!(trust), vec![opt("normal", "Trusted as usual", ""), opt("verify", "Always checked first", "Another model reviews it before it can go in.")]),
        ];
        Ok(json!({"title": crate::chats::short(str_of(&m, "label")), "items": l}))
    }
    /// the owner's other PCs, to look at: pairing and taking one off stay at the PC, and no address goes out
    fn set_pcs(&self) -> Value {
        let v = self.nodes_view();
        let mut l = vec![];
        for p in list(&v["peers"]) {
            let name = Some(str_of(p, "nick")).filter(|n| !n.is_empty()).unwrap_or(str_of(p, "name"));
            let models = list(&p["info"]["cards"]).iter().map(|c| str_of(c, "label")).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
            l.push(line(name, if p["online"] == json!(true) { "connected" } else { "not reached" }, models));
        }
        if l.is_empty() {
            l.push(note("No other PC is connected to this one."));
        }
        l.insert(0, head("Your other PCs"));
        l.push(note("PCs and phones are paired and taken off at the PC: Settings, Phone and PCs."));
        l.push(gap());
        l.push(go("away", "While you are away", if self.runs_paused() { "paused" } else { "" }));
        json!({"title": "Phone and PCs", "items": l})
    }
    /// a setup that is not finished and that nothing works on now: which one, what it waits for, and the way on
    fn unfinished(v: &Value) -> Option<Value> {
        let run = &v["setup"]["run"];
        if v["job"].is_object() || !run.is_object() || run["done"] == json!(true) {
            return None;
        }
        let names: Vec<String> = list(&run["models"]).iter().filter_map(Value::as_str).map(|id| {
            let known = list(&v["finds"]).iter().find(|f| f["id"] == json!(id)).map(|f| str_of(f, "name").to_string());
            known.filter(|n| !n.is_empty()).unwrap_or_else(|| id.rsplit('/').next().unwrap_or(id).to_string())
        }).collect();
        let on = if crate::updates::card_taken(run) { "It goes on by itself as soon as it can." } else { "What was downloaded is kept." };
        let why = Some(str_of(run, "why")).filter(|w| !w.is_empty()).map(|w| format!("{}. ", w.trim_end_matches('.'))).unwrap_or_default();
        Some(card(vec![line(&format!("Setting up {}", if names.is_empty() { "this PC".into() } else { names.join(", ") }), "not finished", format!("{}{}", why, on)), act("goon", "Go on now"), sure("endsetup", "End this setup")]))
    }
    fn set_finds(&self) -> Value {
        let v = self.updates_view();
        let idle = crate::updates::free(&v["job"]);
        let mut l = vec![note("Popular new models that run on this PC, best first. Builds made to refuse nothing are left out of this search; you can add any of them yourself with its link. A try downloads the model, finds its settings and tests it.")];
        if v["job"].is_object() {
            l.push(card(vec![line(str_of(&v["job"], "what"), v["job"]["pct"].as_u64().map(|p| format!("{}%", p)).unwrap_or_default(), str_of(&v["job"], "text")), act("halt", "Stop")]));
        }
        l.extend(Self::unfinished(&v));
        l.extend(room(&v));
        // (the one for any PC, where it is not there yet: updates\\parts.py)
        if v["small"]["have"] == json!(false) && v["small"]["can"] != json!(false) && !v["job"].is_object() {
            let mut c = vec![line("A small model to start with", "1 GB", "Runs on the PC's processor, without an account and without internet. Good for short questions.")];
            if !str_of(&v["small"], "why").is_empty() {
                c.push(note(&format!("It did not come: {}.", str_of(&v["small"], "why").trim_end_matches('.'))));
            }
            c.push(act("small", "Download it"));
            l.push(card(c));
        }
        let shown: Vec<&Value> = list(&v["finds"]).iter().filter(|f| worth(f)).take(20).collect();
        if shown.is_empty() {
            l.push(note("Nothing worth a try right now."));
        }
        for f in shown {
            let (id, st) = (str_of(f, "id"), str_of(f, "status"));
            let size = f["size"].as_u64().unwrap_or(0) as f64 / 1e9;
            let mut c = vec![line(str_of(f, "name"), state(st), [str_of(f, "maker").to_string(), if size > 0.0 { format!("{:.0} GB", size) } else { String::new() }].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))];
            let why = if str_of(f, "verdict").is_empty() { str_of(f, "why") } else { str_of(f, "verdict") };
            if !why.is_empty() {
                c.push(note(why));
            }
            if idle {
                match st {
                    "found" | "listed" | "downloading" | "paused" => c.push(act(&format!("download:{}", id), if st == "found" || st == "listed" { "Try it" } else { "Go on" })),
                    "downloaded" | "testing" => c.push(act(&format!("trial:{}", id), "Test now")),
                    "failed" => c.push(act(&format!("{}:{}", if f["model"].is_string() { "trial" } else { "download" }, id), "Try again")),
                    "tested" => c.push(act(&format!("add:{}", id), "Add to my models")),
                    _ => {}
                }
                if matches!(st, "tested" | "failed" | "downloaded" | "paused") && f["dir"].is_string() {
                    c.push(sure(&format!("drop:{}", id), "Delete files"));
                } else if st == "found" {
                    c.push(act(&format!("ignore:{}", id), "Skip"));
                }
            }
            l.push(card(c));
        }
        json!({"title": "New models to try", "items": l, "live": !idle})
    }
    /// a model the owner found, by its link (the window's page is ui/ownui.rs). Files of this PC are chosen at the PC, and their places never go out
    fn set_own(&self) -> Value {
        let v = self.updates_view();
        let (idle, own) = (!v["job"].is_object(), &v["own"]);
        let m = &own["look"];
        let here = m["path"].is_string();
        let link = str_of(own, "text");
        let mut l = vec![note("Paste the link of a model's page on Hugging Face. The PC says how it would run there. A file you have is chosen at the PC."), words("link", "Link", "", if here || !is_link(link) { "" } else { link }, 300, 1)];
        if !idle {
            l.push(card(vec![line(str_of(&v["job"], "what"), v["job"]["pct"].as_u64().map(|p| format!("{}%", p)).unwrap_or_default(), str_of(&v["job"], "text")), act("halt", "Stop")]));
        }
        l.extend(Self::unfinished(&v));
        if !idle {
        } else if let Some(e) = own["why"].as_str().filter(|_| is_link(link)) {
            l.push(warn(e));
        } else if m.is_object() && !here {
            l.push(head(str_of(m, "name")));
            let about = crate::updates::own_about(m);
            if !about.is_empty() {
                l.push(note(about));
            }
            if !str_of(m, "why").is_empty() {
                l.push(warn(str_of(m, "why")));
            }
            for (n, o) in list(&m["others"]).iter().filter_map(Value::as_str).enumerate() {
                let mut r = line(o, "", "");
                r["act"] = json!({"key": format!("see:{}", placed(n, &of_look(m, &json!(o)))), "t": "Look"});
                l.push(r);
            }
            let free = !v["setup"]["run"].is_object() || v["setup"]["run"]["done"] == json!(true);
            l.extend(room(&v));
            for (n, b) in list(&m["builds"]).iter().enumerate() {
                let mut r = line(str_of(b, "file"), format!("{:.1} GB", b["size"].as_f64().unwrap_or(0.0) / 1e9), crate::updates::own_note(b, list(&m["builds"]).len() == 1));
                let (t, can) = crate::updates::own_button(b, m);
                if !can {
                    r["end"] = json!("in your list");
                    l.push(card(vec![r, json!({"k": "note", "t": "Set up already. Pick it as the model of a chat.", "tone": "good"})]));
                } else if free && b["how"].is_string() && str_of(m, "why").is_empty() {
                    let mut go = sure(&format!("take:{}", placed(n, &of_look(m, b))), &t);
                    go["again"] = json!("Tap again to start");
                    go["main"] = json!(b["best"] == json!(true) || b["have"] == json!("here"));
                    l.push(card(vec![r, go]));
                } else {
                    l.push(r);
                }
            }
            if !str_of(m, "also").is_empty() {
                l.push(note(str_of(m, "also")));
            }
            if !free {
                l.push(note("Another setup is still going on. This can start after it."));
            }
        }
        json!({"title": "Add a model", "items": l, "live": !idle})
    }
    fn set_own_do(self: &Arc<Self>, key: &str, v: &Value) -> Result<Value, String> {
        let run = |args: &[&str], trial: bool, say: String| self.updates_run(args, false, trial, &say).map(|_| Value::Null);
        let look = |t: &str| run(&["own", t], false, "Looking at the model".into());
        let m = self.updates_view()["own"]["look"].clone();
        let nth = |k: &str, n: &str| list(&m[k]).iter().enumerate().find(|(i, x)| placed(*i, &of_look(&m, x)) == n).map(|x| x.1.clone()).filter(|_| !m["path"].is_string()).ok_or_else(gone);
        match key.split_once(':').unwrap_or((key, "")) {
            ("halt" | "goon" | "endsetup", _) => self.set_update_do(key, v),
            ("link", _) => {
                let t = v.as_str().unwrap_or("").trim();
                if !is_link(t) {
                    return Err("Paste the link of a model's page on Hugging Face, like huggingface.co/maker/model.".into());
                }
                look(t)
            }
            ("see", n) => look(nth("others", n)?.as_str().unwrap_or("")),
            ("take", n) => run(&["own-take", str_of(&nth("builds", n)?, "name")], true, format!("Setting up {}", str_of(&m, "name"))),
            _ => Err(gone()),
        }
    }
    /// how freely one model of this PC picks its words (sets.rs)
    fn set_sets(&self, id: &str) -> Result<Value, String> {
        let r = Self::sets_of(&self.updates_view(), id).ok_or_else(gone)?;
        let mut l = vec![pick("whose", "Settings", "How freely it picks its words. An open chat takes a change with its next message.", r["by"].clone(), crate::sets::WHOSE.iter().map(|w| opt(w.0, w.1, w.2)).collect())];
        l.push(note(match str_of(&r, "maker") {
            "" => "The model's file does not say what its maker recommends. \"Its maker's\" looks at its page.".to_string(),
            m => format!("Its maker recommends {}.", m),
        }));
        let quick = crate::sets::speed(&r);
        if !quick.is_empty() || r["speed"]["can"] == json!(true) {
            l.push(head("Speed"));
            if !quick.is_empty() {
                l.push(note(quick));
            }
            if r["speed"]["can"] == json!(true) {
                l.push(note(crate::sets::FASTER));
                l.push(act("faster", if str_of(&r["speed"], "status").is_empty() { "Make it faster" } else { "Try again for faster" }));
            }
        }
        if r["research"] == json!(true) {
            l.push(note("On the Research page it keeps settings of its own."));
        }
        l.push(head("The numbers"));
        l.push(card(crate::sets::KNOWN.iter().map(|k| words(&format!("n:{}", k.0), k.1, k.2, &crate::sets::number(crate::sets::value(&r, k.0)), 8, 1)).collect()));
        l.push(note("A number you change makes them your own."));
        Ok(json!({"title": str_of(&r, "label"), "items": l}))
    }
    fn set_sets_do(self: &Arc<Self>, id: &str, key: &str, v: &Value) -> Result<Value, String> {
        if key == "faster" {
            return self.model_faster(id).map(|_| Value::Null);
        }
        let r = Self::sets_of(&self.updates_view(), id).ok_or_else(gone)?;
        let now = |but: &str, t: &str| crate::sets::own(&crate::sets::KNOWN.map(|k| (k.0, if k.0 == but { t.to_string() } else { crate::sets::number(crate::sets::value(&r, k.0)) })));
        match (key, v.as_str().unwrap_or("")) {
            ("whose", w @ ("maker" | "usual")) => self.model_sets(id, w, &[]),
            ("whose", "hand") => self.model_sets(id, "hand", &now("", "")?),
            (k, t) if k.starts_with("n:") && crate::sets::KNOWN.iter().any(|x| x.0 == &k[2..]) => self.model_sets(id, "hand", &now(&k[2..], t)?),
            _ => Err(gone()),
        }
        .map(|_| Value::Null)
    }
    fn set_update_do(self: &Arc<Self>, key: &str, v: &Value) -> Result<Value, String> {
        if let Some(k) = key.strip_prefix("set:") {
            return self.updates_set(k, v).map(|_| Value::Null);
        }
        let (what, id) = key.split_once(':').unwrap_or((key, ""));
        let run = |args: &[&str], trial: bool, say: String| self.updates_run(args, false, trial, &say).map(|_| Value::Null);
        match (what, id) {
            ("halt", _) => {
                self.updates_stop();
                return self.updates_hold().map(|_| Value::Null);
            }
            ("goon", _) => return run(&["setup"], true, "Setting up this PC".into()),
            ("small", _) => return run(&["small-get"], false, "Downloading the small model".into()),
            ("endsetup", _) => return run(&["setup-end"], false, "Ending this setup".into()),
            ("ownread", _) => {
                crate::own::read(&self.cfg);
                return Ok(Value::Null);
            }
            ("check", _) => return run(&["check"], false, "Checking for updates".into()),
            _ => {}
        }
        // only what the page offers now: the same things, with the same words
        let now = self.updates_view();
        let find = || list(&now["finds"]).iter().find(|f| f["id"] == json!(id)).ok_or_else(gone);
        let engine = id == "engine" || id.strip_prefix("engine:").is_some_and(|k| now["moreEngines"][k].is_object());
        let mine = || now["mine"].as_object().into_iter().flatten().enumerate().find(|(n, (k, _))| placed(*n, k) == id).map(|x| x.1.0.clone()).ok_or_else(gone);
        let file = |k: &str| k.rsplit(['\\', '/']).next().unwrap_or(k).to_string();
        match what {
            "download" if engine => run(&["download", id], false, "Downloading the engine".into()),
            "trial" if engine => run(&["trial", id], true, "Testing the engine".into()),
            "download-mine" => mine().and_then(|k| run(&["download", &k], false, format!("Downloading {}", file(&k)))),
            "trial-mine" => mine().and_then(|k| run(&["trial", &k], true, format!("Testing {}", file(&k)))),
            "install" => {
                let c = now["clis"].get(id).filter(|c| !str_of(c, "current").is_empty()).ok_or_else(gone)?;
                run(&["install", id], false, format!("Updating {}", str_of(c, "name")))
            }
            "undo" => {
                let n = list(&now["history"]).iter().find(|x| x["n"].to_string() == id && x["kind"].is_string() && x["undone"] != json!(true)).ok_or_else(gone)?["n"].to_string();
                run(&["rollback", &n], false, "Putting the version from before back".into())
            }
            "away" => self.model_away(id).map(|_| Value::Null),
            "list" | "take" => {
                let (p, m) = id.split_once('/').ok_or_else(gone)?;
                list(&now["newModels"]).iter().find(|x| x["provider"] == json!(p) && x["id"] == json!(m)).ok_or_else(gone)?;
                self.updates_model(p, m, what == "list").map(|_| Value::Null)
            }
            "download" | "trial" | "add" | "drop" | "ignore" => {
                let name = str_of(find()?, "name").to_string();
                let say = match what {
                    "download" => "Downloading",
                    "trial" => "Testing",
                    "add" => "Adding",
                    "drop" => "Deleting",
                    _ => "Skipping",
                };
                run(&[what, id], what == "trial", format!("{} {}", say, name))
            }
            _ => Err(gone()),
        }
    }

    // ---------------------------------------------------------------- research and voice
    fn set_research(self: &Arc<Self>) -> Value {
        let s = self.research_settings();
        let mut o = vec![opt("auto", "Automatic", "The best one that fits"), opt("loaded", "The model in use", "Uses the local model that is running at that moment")];
        o.extend(self.cards_view().iter().filter(|c| c["valid"] != json!(false)).map(|c| (c["id"].clone(), str_of(c, "label").to_string(), String::new())));
        let mut l = vec![
            pick("model", "Model", "Reads what is found and writes the answer, on this PC.", s["model"].clone(), o),
            pick("depth", "How thorough", "", s["depth"].clone(), crate::research::DEPTHS.iter().map(|d| (json!(d.0), d.1.to_string(), String::new())).collect()),
            head("Where it looks"),
        ];
        let v = self.research_view();
        for x in crate::research::SOURCES {
            let known = list(&v["sources"]).iter().find(|y| y["id"] == json!(x.0));
            let t = known.map(|y| str_of(y, "name").to_string()).filter(|t| !t.is_empty()).unwrap_or_else(|| x.1.to_string());
            l.push(sw(&format!("source:{}", x.0), &t, "", s["sources"][x.0] == json!(true)));
        }
        l.push(pick("via", "Which subscription", "Which of your subscriptions may also search.", s["via"].clone(), crate::research::PLANS.iter().map(|p| (json!(p), crate::projects::provider_name(p).to_string(), String::new())).collect()));
        l.push(note("Keys of search services and the offline library are set up at the PC."));
        json!({"title": "Research", "items": l})
    }
    #[cfg(feature = "voice")]
    /// the voices this PC has, as the window lists them: (id, name, whose)
    fn voices_here(&self) -> Vec<(String, String, String)> {
        let w = crate::voice::natural::Where::new(&self.cfg);
        crate::voice::voices::list(&crate::voice::models_dir(&self.cfg.llm_root), &w).into_iter().map(|v| (v.id, v.name, v.group.to_string())).collect()
    }
    #[cfg(feature = "voice")]
    fn set_voice(&self) -> Value {
        use crate::voice::{Mode, SttDevice, Style};
        let s = crate::voice::Settings::load(&self.cfg.state_dir);
        let near = |v: f32, by: f32| ((v / by).round() * by * 100.0).round() / 100.0;
        let steps = |from: i32, to: i32, by: f32, unit: &str| -> Vec<(Value, String, String)> { (from..=to).map(|i| i as f32 * by).map(|v| (json!((v as f64 * 100.0).round() / 100.0), format!("{:.2}", v).trim_end_matches('0').trim_end_matches('.').to_string() + unit, String::new())).collect() };
        let mut l = vec![
            sw("enabled", "Voice chat", "The PC listens with its own microphone and reads answers out there. Nothing goes to a speech service.", s.enabled),
            pick("mode", "How you talk to it", "", json!(if s.mode == Mode::HandsFree { "hands" } else { "push" }), vec![opt("push", "Press to talk", "Click the microphone or F9 to start and stop, or hold it while you speak"), opt("hands", "Hands-free", "It listens all the time and sends when you pause")]),
        ];
        let v = self.voices_here();
        if !v.is_empty() {
            let mut o = vec![opt("", "Automatic", "The best voice this PC can run")];
            o.extend(v.into_iter().map(|(id, name, group)| (json!(id), name, group)));
            let w = crate::voice::natural::Where::new(&self.cfg);
            let cost = crate::voice::voices::cost(&s.voice, &crate::voice::models_dir(&self.cfg.llm_root), &w).unwrap_or_default();
            l.push(pick("voice", "Voice", &cost, json!(s.voice), o));
        }
        l.push(sw("speak", "Read replies aloud", "", s.speak));
        l.push(sw("review", "Let me check the words before sending", "", s.review));
        let cards = sw("cards", "Answer cards by voice", "Say yes or no to allow or deny a waiting card, here and at the PC. If a word is misheard, something you did not mean can be allowed.", s.cards);
        // (switched on, it stands in sight)
        if s.cards {
            l.push(cards.clone());
        }
        l.push(self.fold("speed, pitch, recordings, words it says or hears wrong"));
        if !s.cards {
            l.push(cards);
        }
        if s.voice == crate::voice::voices::ROBOT {
            l.push(pick("style", "Robot", "", json!(format!("{:?}", s.style)), Style::ALL.iter().map(|x| (json!(format!("{:?}", x.0)), x.1.to_string(), x.2.to_string())).collect()));
            l.push(sw("effects", "Robot effects", "", s.effects));
        }
        l.push(pick("speed", "Speed", "", json!((near(s.speed, 0.05) as f64 * 100.0).round() / 100.0), steps(16, 26, 0.05, "")));
        l.push(pick("pitch", "Pitch", "", json!((near(s.pitch, 0.5) as f64 * 100.0).round() / 100.0), steps(-6, 6, 0.5, " semitones")));
        l.push(pick("stt", "Speech is understood on", "", json!(format!("{:?}", s.stt)), vec![(json!("Auto"), "Automatic".into(), "The graphics card, unless a model needs it".into()), (json!("Gpu"), "Graphics card".into(), "Fastest".into()), (json!("Cpu"), "Processor".into(), "The processor, so the models keep the graphics card".into())]));
        let _ = SttDevice::Auto;
        l.push(pick("keep", "Keep the recordings of turns", "Never for a project whose material stays on this PC.", json!(s.keep_audio_days), [0u32, 1, 7, 14, 30].iter().map(|d| (json!(d), if *d == 0 { "Never".to_string() } else if *d == 1 { "1 day".into() } else { format!("{} days", d) }, String::new())).collect()));
        l.push(words("respell", "Say it like", "One a line: word = how it sounds.", &s.respell, 2000, 3));
        l.push(words("replace", "Heard as", "One a line: what was heard = what you meant.", &s.replace, 2000, 3));
        l.push(note("Microphone and speaker are chosen at the PC. What you say is understood as English."));
        json!({"title": "Voice at the PC", "items": l})
    }
    #[cfg(feature = "voice")]
    fn set_voice_do(&self, key: &str, v: &Value) -> Result<Value, String> {
        use crate::voice::{Mode, SttDevice, Style};
        let mut s = crate::voice::Settings::load(&self.cfg.state_dir);
        let text = |max: usize| v.as_str().map(|t| t.chars().take(max).collect::<String>()).ok_or("That needs words.".to_string());
        match key {
            "enabled" => s.enabled = on(v)?,
            "effects" => s.effects = on(v)?,
            "speak" => s.speak = on(v)?,
            "review" => s.review = on(v)?,
            "cards" => s.cards = on(v)?,
            "mode" => s.mode = match v.as_str() {
                Some("push") => Mode::PushToTalk,
                Some("hands") => Mode::HandsFree,
                _ => return Err(gone()),
            },
            "voice" => s.voice = v.as_str().filter(|x| x.is_empty() || self.voices_here().iter().any(|y| y.0 == *x)).ok_or("That voice is not on this PC.")?.into(),
            "style" => s.style = Style::ALL.iter().find(|x| v == &json!(format!("{:?}", x.0))).ok_or_else(gone)?.0,
            "speed" => s.speed = num(v).ok_or_else(gone)?.clamp(0.8, 1.3) as f32,
            "pitch" => s.pitch = num(v).ok_or_else(gone)?.clamp(-3.0, 3.0) as f32,
            "stt" => s.stt = match v.as_str() {
                Some("Auto") => SttDevice::Auto,
                Some("Gpu") => SttDevice::Gpu,
                Some("Cpu") => SttDevice::Cpu,
                _ => return Err(gone()),
            },
            "keep" => s.keep_audio_days = num(v).ok_or_else(gone)?.clamp(0.0, 30.0) as u32,
            "respell" => s.respell = text(2000)?,
            "replace" => s.replace = text(2000)?,
            _ => return Err(gone()),
        }
        s.save(&self.cfg.state_dir)?;
        // (the window has the engine: it takes the new choices up)
        self.emit(json!({"t": "voice_put"}));
        Ok(Value::Null)
    }

    fn set_app_do(self: &Arc<Self>, page: &str, key: &str, v: &Value, seen: Option<&str>) -> Result<Value, String> {
        let ok = |r: Result<Value, String>| r.map(|_| Value::Null);
        match (page, key) {
            ("", "all") => self.options_all_set(on(v)?).map(|_| Value::Null),
            ("accounts", k) if k.starts_with("claude-") => self.accounts_do(k, v),
            ("chats", "aside") => self.aside_set(on(v)?).map(|_| Value::Null),
            ("chats", "suggest") => self.suggest_set(on(v)?).map(|_| Value::Null),
            ("chats", "auto") => self.context_set(on(v)?, self.chats_prefs()["at"].as_u64().unwrap_or(80) as u32).map(|_| Value::Null),
            ("chats", "at") => match v.as_u64() {
                Some(n) if crate::context::LEVELS.contains(&(n as u32)) => self.context_set(true, n as u32).map(|_| Value::Null),
                _ => Err("That is not one of the steps.".into()),
            },
            ("permissions", k @ ("off" | "weboff")) => self.set_screen_do(k).map(|_| Value::Null),
            ("" | "permissions", "free") => {
                self.freedom_everywhere(v.as_str().and_then(crate::freedom::Freedom::from_word).ok_or("Manual, Edits, Auto or Auto+?")?);
                Ok(Value::Null)
            }
            ("" | "chats", "guard") => {
                self.set_settings(None, Some(on(v)?));
                Ok(Value::Null)
            }
            ("mind", k @ ("you" | "style" | "learn" | "taste" | "nocode")) => self.mind_set(k, v).map(|_| Value::Null),
            ("mind", "taste-gone") => self.mind_forget(Some("taste")).map(|_| Value::Null),
            ("mind", k) if k.starts_with("taste-on:") && self.phone_shows(&k[9..]) => self.taste_project(&k[9..], true).map(|_| Value::Null),
            ("mind", "add") => self.mind_keep(None, None, v.as_str().unwrap_or("")).map(|_| Value::Null),
            ("mind", k) if k.starts_with("line:m") => self.mind_keep(None, Some(&k[5..]), v.as_str().unwrap_or("")).map(|_| Value::Null),
            ("mind", k) if k.starts_with("line-off:m") => self.mind_forget(Some(&k[9..])).map(|_| Value::Null),
            (p, k) if p.starts_with("sets:") => self.set_sets_do(&p[5..], k, v),
            (p, k @ ("note" | "trust")) if p.starts_with("note:") => {
                let m = self.catalogue().into_iter().find(|m| crate::notes::mkey(m) == p[5..]).ok_or_else(gone)?;
                let t = v.as_str().ok_or("That is not a word.")?;
                let (note, trust) = if k == "note" { (t, if m["trust"] == json!("verify") { "verify" } else { "normal" }) } else { (str_of(&m, "ownerNote"), t) };
                ok(self.model_note_set(str_of(&m, "provider"), str_of(&m, "id"), note, trust))
            }
            ("models", "mode") => self.mode_set(on(v)?, seen, false),
            ("models", "stop") => {
                self.stop_model();
                Ok(Value::Null)
            }
            ("models", k) if k.starts_with("load:") => ok(self.start_model(&k[5..])),
            ("models", "halt") => self.set_update_do("halt", v),
            ("models", k) if k.starts_with("download-mine:") || k.starts_with("trial-mine:") => self.set_update_do(k, v),
            ("models", k) if k.starts_with("cpu-stop:") => self.cpu_stop(&k[9..]).map(|_| Value::Null),
            ("away", "summary-off") => ok(self.runs_dismiss_summary()),
            ("away", k) => {
                let r = self.runs_set(k, v);
                if let Ok(x) = &r {
                    self.emit(x.clone());
                }
                ok(r)
            }
            ("updates" | "finds" | "accounts", k) => self.set_update_do(k, v),
            (p, k) if p.starts_with("one:") && (k.starts_with("load:") || k.starts_with("cpu-stop:")) => self.set_app_do("models", k, v, seen),
            (p, k) if p.starts_with("one:") => self.set_update_do(k, v),
            ("own", k) => self.set_own_do(k, v),
            ("research", k) => ok(self.research_set(k, v)),
            #[cfg(feature = "voice")]
            ("voice", k) => self.set_voice_do(k, v),
            ("defaults" | "permissions", k) => {
                let (k, v) = policy_of(k, v, &policies::app_values(&self.cfg))?;
                ok(self.app_policy_set(&k, &v))
            }
            _ => Err(gone()),
        }
    }

    // ---------------------------------------------------------------- what models may do
    /// a project's Permissions, as in the window (permitui.rs)
    fn set_policies(&self, pid: &str) -> Value {
        use crate::freedom::Freedom;
        let v = self.policies_view(Some(pid));
        let n = self.lock().projects.recs.get(pid).map_or(0, |r| list(&r["ruleProposals"]).iter().filter(|x| x["status"] == json!("open")).count());
        let rules = go("p:rules", "What needs no card any more", if n > 0 { format!("{} to decide", n) } else { String::new() });
        let mut l = vec![];
        if n > 0 {
            l.push(rules.clone());
        }
        l.push(head("How much may the team do alone?"));
        let b = &v["begins"];
        let plain = b["plain"] == json!(true);
        let all = Freedom::from_word(str_of(b, "all")).unwrap_or_default();
        let now = free_name(if plain && all != Freedom::Plus { Freedom::Alone } else { all });
        let why = |k: &str, t: &str| b[k].as_str().unwrap_or(t).to_string();
        let mut o = vec![opt("all", "The same as every chat", &format!("Now {}.", now))];
        if !plain {
            o.push(opt("manual", "Manual", "Asks before every change and every command."));
            o.push(opt("edits", "Edits", "Edits files in its folder without asking. Asks before commands."));
            o.push(opt("auto", "Auto", &why("noAuto", "Does the everyday work of its folder without asking. Asks before it sends or publishes something, deletes work, touches other folders or changes this PC.")));
        }
        o.push(opt("auto+", "Auto+", &why("noPlus", "Never asks. It may delete, install, send and publish on its own.")));
        let own = b["own"].as_str().filter(|w| o.iter().any(|x| x.0 == json!(w))).unwrap_or("all");
        let mut m = pick("begins", "Permission mode", "Holds for every chat of this project that has no mode of its own.", json!(own), o);
        m["open"] = json!(true);
        // (where a mode is not there, its line says why and cannot be chosen)
        for x in m["options"].as_array_mut().into_iter().flatten() {
            if x["v"] == json!("auto") && b["noAuto"].is_string() || x["v"] == json!("auto+") && b["noPlus"].is_string() {
                x["off"] = json!(true);
            }
            // (where every chat has Auto+ and this project has less, that is a way to Auto+ too)
            if x["v"] == json!("all") && all == Freedom::Plus && own != "all" && own != "auto+" {
                x["sure"] = json!(true);
            }
        }
        l.push(m);
        l.push(gap());
        if n == 0 {
            l.push(rules);
        }
        l.push(go("p:roles", "What each role may do", ""));
        // (how much the architect hands over stands on the Team page)
        let (own, rest): (Vec<Value>, Vec<Value>) = list(&v["list"]).iter().filter(|p| p["key"] != json!("handOver")).cloned().partition(|p| p["projectSet"] == json!(true));
        let own = self.policy_lines(&own, Some(pid));
        if !own.is_empty() {
            l.push(head("Changed for this project"));
            l.extend(own);
        }
        let rest = self.policy_lines(&rest, Some(pid));
        if !rest.is_empty() {
            l.push(self.fold("the web, tools, git, declined tasks"));
            l.extend(rest);
        }
        json!({"title": "Permissions", "items": l})
    }
    fn policy_lines(&self, all: &[Value], pid: Option<&str>) -> Vec<Value> {
        let mut l = vec![];
        for p in all {
            let (k, t, val) = (str_of(p, "key"), str_of(p, "title"), &p["value"]);
            let own = p["projectSet"] == json!(true);
            // (the page that shows runnable files is on the PC)
            if k == "openRunnable" {
                continue;
            }
            if p["locked"] == json!(true) {
                l.push(line(t, "fixed", str_of(p, "lockReason")));
                continue;
            }
            match k {
                "webCloud" => {
                    l.push(head(t));
                    for (lv, n) in [("read", "Roles that only read"), ("write", "Roles that write"), ("run", "Roles that run commands")] {
                        l.push(sw(&format!("webCloud:{}", lv), n, "", val[lv] == json!(true)));
                    }
                }
                "localWeb" => l.push(pick(k, t, "", val.clone(), policies::WEB.iter().map(|w| opt(w.0, w.1, "")).collect())),
                "handOver" => {
                    l.push(pick("handOver:much", t, str_of(p, "effect"), val["much"].clone(), crate::handover::MUCH.iter().map(|m| opt(m.0, m.1, "")).collect()));
                    l.push(words("handOver:own", "Your own rule for it", "For example: function signatures, tests and renames always go to Sonnet.", str_of(val, "own"), crate::handover::LONGEST, 3));
                }
                "onDecline" => {
                    l.push(head(t));
                    l.push(sw("onDecline:on", "Another model takes it over", str_of(p, "effect"), val["on"] == json!(true)));
                    if val["on"] == json!(true) {
                        let next = list(&val["next"]);
                        let cat: Vec<Value> = crate::models::in_order(self.catalogue()).into_iter().filter(|m| m["enabled"] == json!(true)).collect();
                        for n in 0..(next.len() + 1).min(crate::passon::MOST) {
                            let mut o = vec![opt("", "Nobody", "")];
                            o.extend(cat.iter().map(|m| (json!(crate::notes::mkey(m)), str_of(m, "label").to_string(), String::new())));
                            l.push(pick(&format!("onDecline:{}", n), ["First", "Then", "After that"][n], "", json!(next.get(n).map(crate::notes::mkey).unwrap_or_default()), o));
                        }
                    }
                    l.push(head("More"));
                }
                "tools" => {
                    l.push(head(t));
                    for x in crate::toolbox::all() {
                        l.push(sw(&format!("tools:{}", x.name), x.label, crate::toolbox::way::say(x.name), val[x.name] == json!(true)));
                    }
                    l.push(head("More"));
                }
                _ => l.push(sw(k, t, str_of(p, "effect"), val == &json!(true))),
            }
            if own && pid.is_some() {
                l.push(act(&format!("default:{}", k), &format!("Back to the usual: {}", t)));
            }
        }
        l
    }

    // ---------------------------------------------------------------- a project
    /// the game kit for Godot on a phone: the same line as in the window, and the project's switch. It is fetched at the PC
    fn set_kit(self: &Arc<Self>, rec: &Value) -> Option<Value> {
        use crate::gamekit::{self, Line};
        let dir = PathBuf::from(str_of(rec, "folder"));
        let (said, here) = (gamekit::said(&self.cfg, &dir), gamekit::here(&self.cfg));
        let l = self.kit_line(&dir, &format!("{} {}", str_of(rec, "name"), str_of(rec, "brief")));
        if l == Line::Look {
            let _ = self.kit_look();
        }
        let mut c = vec![];
        if !matches!(l, Line::None | Line::Look) {
            let (t, say, yes) = gamekit::words(&l, &self.kit_state(), self.nocode_all());
            c.push(line(&t, "", say));
            match l {
                Line::Use => c.push(act("kit:yes", yes)),
                Line::Comes => c.push(note(str_of(&self.updates_job(), "text"))),
                _ => c.push(note("The button for it is in Vabrik on the PC.")),
            }
            if l != Line::Comes {
                c.push(act("kit:no", "Not now"));
            }
        } else if here && (said.is_some() || gamekit::uses(&dir)) {
            c.push(sw("kit", "Game kit for Godot", "On: models are told how to use Godot 4.8 and Blood. Off: they are told nothing of it.", said == Some(true)));
        }
        (!c.is_empty()).then(|| card(c))
    }
    fn set_project(self: &Arc<Self>, page: &str, pid: &str, rec: &Value) -> Result<Value, String> {
        let name = str_of(rec, "name");
        let ago_of = |v: &Value| ago(v.as_u64().unwrap_or(0));
        let mut l = vec![];
        let title = match page {
            "" => {
                let open = |k: &str| list(&rec[k]).iter().filter(|x| x["status"] == json!("open")).count();
                let new = |n: usize| if n > 0 { format!("{} to decide", n) } else { String::new() };
                l.push(words("name", "Name", "", name, 80, 1));
                l.extend(self.set_kit(rec));
                l.extend(self.account_project(rec));
                l.push(go("p:memory", "Brief, rules and memory", new(open("briefProposals"))));
                l.push(head("Finished work"));
                // (with a commit of its own: only named where it is so, for it needs a folder without a repository host)
                let commits = crate::mqueue::commits(rec);
                let mut ways = vec![opt("chat", "As the chat's mode says", crate::mqueue::AS_CHAT), opt("auto", "By itself", "Once its tests and the judge are through, in every mode."), opt("click", "When I press Apply", "It waits for you, in Auto+ too.")];
                if commits {
                    ways.push(opt("commit", "By itself, with a commit", crate::mqueue::COMMITS));
                }
                l.push(pick("apply", "Put it into the folder", "", json!(if commits { "commit" } else { crate::mqueue::way(rec).word() }), ways));
                l.push(pick("rounds", "Rounds of improvement", crate::rounds::SAY, json!(crate::rounds::much(rec)), crate::rounds::MUCH.into_iter().map(|m| opt(m.0, m.1, m.2)).collect()));
                if let Some(t) = crate::rounds::state(rec) {
                    l.push(note(t));
                    if rec["rounds"]["stop"] != json!(true) {
                        l.push(act("enough", "Enough after this round"));
                    }
                }
                l.push(go("p:git", "Repository and pull requests", if rec["pullConf"]["here"] == json!(true) { "by itself" } else if rec["pullConf"]["auto"] == json!(true) { crate::pullfix::STEPS.iter().find(|s| s.0 == crate::pullfix::level(rec)).map_or("", |s| s.1) } else { "" }));
                l.push(head("Checks"));
                l.push(sw("testing", "Test by itself", &format!("On: Vabrik tests every finished piece, and what fails goes back to whoever made it. {} Off: only when a model asks for it.", crate::tested::state(rec)), crate::tested::on(rec)));
                if let Some(j) = crate::judged::judge_of(rec, &Value::Null) {
                    l.push(sw("judging", "Judge every piece of code", &format!("On: the {} looks at every finished piece before it goes into the folder, which uses more of your plan. Off: only when the architect asks.", str_of(j, "name")), crate::judged::on(rec)));
                }
                // (a check that few teams need: in sight where it is on)
                let t = crate::testrun::test_conf(rec).filter(|_| !crate::tested::found(rec));
                let own = t.is_some();
                let mut rare = vec![(own, words("test", "Your own test command", "Used in place of what Vabrik finds. Empty: Vabrik finds it in the folder.", t.as_ref().map(|t| t.0.as_str()).unwrap_or(""), 1000, 1))];
                rare.extend([
                    (crate::second::on(rec), sw("second", "Another maker's model reads the plan first", crate::second::SAY, crate::second::on(rec))),
                    (crate::played::on(rec), sw("tryout", "Try it out before it is done", crate::played::SAY, crate::played::on(rec))),
                    (crate::twomakers::on(rec), sw("two", "Two makers build the piece that matters most", crate::twomakers::SAY, crate::twomakers::on(rec))),
                    (crate::stepup::on(rec), sw("stepup", "A stronger model takes over what keeps failing", crate::stepup::SAY, crate::stepup::on(rec))),
                    (crate::checkin::waits(rec), sw("checkin", "Wait for my answer", "When a step is done that you can try, you get a card of it. On: the team waits for your answer. Off: it goes on, and hears of a change you want.", crate::checkin::waits(rec))),
                ]);
                let (up, rest): (Vec<_>, Vec<_>) = rare.into_iter().partition(|x| x.0);
                l.extend(up.into_iter().map(|x| x.1));
                l.push(self.fold("more checks, big rounds, playbooks, its records"));
                l.extend(rest.into_iter().map(|x| x.1));
                let stop = crate::swarm::stop_of(rec);
                let mut steps: Vec<u64> = vec![25, 50, 60, 70, 80, 90, 100];
                if !steps.contains(&stop) {
                    steps.push(stop);
                    steps.sort();
                }
                l.push(pick("swarmStop", "Big rounds stop at", "When you ask for many at once, nothing new starts past this much of the week's limit.", json!(stop), steps.into_iter().map(|n| (json!(n), format!("{}%", n), String::new())).collect()));
                l.push(go("p:playbooks", "Playbooks", ""));
                l.push(head("What it did"));
                l.push(go("p:plans", "Plans", ""));
                l.push(go("p:pages", "Weaves it made", ""));
                l.push(go("p:subs", "What each helper did", ""));
                l.push(go("p:records", "Records", ""));
                l.push(go("p:scores", "Scores", ""));
                l.push(note("The folder, where its work may run, and whether it shows on your other devices are set at the PC."));
                let mut end = gap();
                end["out"] = json!(true);
                l.push(end);
                let mut b = act("delete", "Delete this project");
                b["red"] = json!(true);
                l.push(b);
                "Project settings".to_string()
            }
            "roles" => {
                let auto = crate::autoteam::on(rec);
                l.push(sw("auto", "The architect sets up the team", "On: it picks the roles, their models and the test command, and changes them while it works. What you set yourself stays. Off: the team is yours alone.", auto));
                if auto {
                    let aim = crate::autoteam::Aim::of(rec);
                    l.push(pick("aim", "How much it may use", aim.say(), json!(aim.word()), crate::autoteam::Aim::ALL.into_iter().map(|a| (json!(a.word()), a.title().to_string(), a.say().to_string())).collect()));
                    if let Some(last) = Some(&rec["auto"]["last"]).filter(|x| x.is_object()) {
                        l.push(note(format!("Its last change, {}: {}.", ago_of(&last["at"]), list(&last["lines"]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; ").trim_end_matches('.'))));
                        l.push(sure(&format!("team-undo:{}", str_of(last, "id")), "Undo this change"));
                    }
                }
                for r in list(&rec["roster"]) {
                    let label = self.labels().get(&crate::notes::mkey(&r["model"])).cloned().unwrap_or_else(|| str_of(&r["model"], "id").into());
                    l.push(go(&format!("p:role:{}", str_of(r, "name")), &capital(str_of(r, "name")), crate::chats::short(&label).to_string()));
                }
                if list(&rec["roster"]).is_empty() {
                    l.push(note(if auto { "No roles yet: the architect picks them when you tell it what to make." } else { "No roles yet: the architect does everything itself." }));
                }
                if crate::projects::only_readers(&rec["roster"]) {
                    l.push(warn("Every role here can only read, so the architect has to do the work itself. Open a role and choose \"Read, write and run commands\"."));
                }
                l.push(words("add", "Add a role", "Type its name, such as coder or reviewer. It starts with the architect's model. It may change files and run commands; a judge or reviewer only reads.", "", 40, 1));
                l.push(self.fold(if rec["dispatcher"].is_object() { "how much the architect hands over, saved teams" } else { "how much the architect hands over, dispatcher, saved teams" }));
                let hands: Vec<Value> = list(&self.policies_view(Some(pid))["list"]).iter().filter(|p| p["key"] == json!("handOver")).cloned().collect();
                l.extend(self.policy_lines(&hands, Some(pid)));
                if rec["dispatcher"].is_object() {
                    l.push(sure("no-dispatcher", "Work without the dispatcher"));
                } else {
                    l.push(act("dispatcher", "Add a dispatcher"));
                    l.push(note("A dispatcher hands the architect's plan out step by step. It starts with the architect's model."));
                }
                let t: Vec<String> = self.lock().projects.templates.iter().map(|t| str_of(t, "name").to_string()).filter(|n| !n.is_empty()).collect();
                if !t.is_empty() {
                    l.push(head("Teams you saved"));
                    for n in t {
                        let mut r = line(&n, "", "");
                        r["act"] = json!({"key": format!("template:{}", n), "t": "Use", "sure": true});
                        l.push(r);
                    }
                }
                "Team".into()
            }
            p if p.starts_with("role:") => {
                let r = list(&rec["roster"]).iter().find(|r| str_of(r, "name") == &p[5..]).ok_or("That role is not there any more.")?;
                l.push(note(format!("{}.", crate::track::of_role(&self.score_records(), rec, r))));
                if crate::autoteam::on(rec) {
                    l.push(note(if crate::autoteam::by_hand(r) { "Set by you, so the architect leaves it as it is." } else { "Set by the architect. Once you change something here, it stays as you set it." }));
                }
                l.push(words("job", "Its job", "", str_of(r, "job"), 300, 3));
                l.push(pick("permission", "It may", "", r["permission"].clone(), vec![opt("read", "Read", "Reads files and answers. Best for judges and reviewers"), opt("write", "Read and write", "Changes files too, but cannot build or test them"), opt("run", "Read, write and run commands", "Can also build, test and start things. The project's permission mode decides what asks you")]));
                l.push(pick("maxCopies", "At once", "How many of it may work at the same time.", r["maxCopies"].clone(), (1..=8u64).map(|n| (json!(n), n.to_string(), String::new())).collect()));
                if self.cloud_on(rec) && crate::cloudwork::can(r) {
                    let n = |n: u64| (json!(n), if n == 0 { "None".to_string() } else { n.to_string() }, String::new());
                    l.push(pick("inCloud", "In the cloud", "How many more of it may work on Anthropic's computers at the same time. The architect decides which task goes there.", json!(crate::cloudwork::places(r)), (0..=crate::cloudwork::MOST).map(n).collect()));
                }
                l.push(self.fold("subagents, memory, its report, remove"));
                let fits: Vec<Value> = crate::models::in_order(self.catalogue()).into_iter().filter(|m| m["enabled"] == json!(true) && crate::subagents::fits(&r["model"], m).is_ok() && self.helper_card(rec, &r["model"], m).is_ok()).collect();
                let has = crate::subagents::of_role(r).map(crate::notes::mkey);
                if has.is_some() || !fits.is_empty() {
                    let mut o = vec![opt("", "None", "")];
                    o.extend(fits.iter().map(|m| (json!(crate::notes::mkey(m)), str_of(m, "label").to_string(), String::new())));
                    l.push(pick("helpers", "Subagents", "Each of them can hand pieces of its task to up to 4 subagents at the same time, which uses more of your plan.", json!(has.unwrap_or_default()), o));
                }
                l.push(sw("remembers", "Remembers its tasks", "On: keeps one chat for all its tasks. Off: starts a fresh chat for each task, best for reviewers and judges.", crate::keeps::remembers(r)));
                if crate::judged::can_try(r) {
                    l.push(sw("tries", "Runs tests", "On: builds and tests what it judges, in a copy that is thrown away afterwards. Off: only reads it.", crate::judged::tries(r)));
                }
                let c = crate::board::contract_for(rec, str_of(r, "name")).cloned().unwrap_or_else(|| crate::board::default_contract(r));
                l.push(words("done", "It is done when", "", str_of(&c, "done"), 600, 3));
                l.push(words("parts", "Its report has", "One part a line.", &list(&c["parts"]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"), 600, 4));
                let key = crate::notes::mkey(&r["model"]);
                let (n, _) = crate::notes::note_of(&self.model_notes(), &key);
                l.push(words("note", "Your note about its model", "Every project with this model sees it.", &n, 2000, 3));
                l.push(sure("remove", "Remove this role"));
                capital(&p[5..])
            }
            "memory" => {
                l.push(words("brief", "Brief", "What every model of this project is told first.", str_of(rec, "brief"), 8000, 8));
                for p in list(&rec["briefProposals"]).iter().filter(|p| p["status"] == json!("open")) {
                    let id = str_of(p, "id");
                    l.push(card(vec![line("The architect suggests a change to the brief", ago_of(&p["at"]), str_of(p, "reason")), note(str_of(p, "text")), act(&format!("brief-yes:{}", id), "Take it"), act(&format!("brief-no:{}", id), "Leave it")]));
                }
                l.push(head("Rules every role follows"));
                for r in crate::toolbox::ruled::list(&self.cfg, pid) {
                    let id = str_of(&r, "id");
                    let mut w = words(&format!("said:{}", id), str_of(&r, "text"), if r["here"] == json!(true) { "Only for models on this PC" } else { "" }, str_of(&r, "text"), 240, 2);
                    w["row"] = json!(true);
                    w["drop"] = json!(format!("said-off:{}", id));
                    l.push(w);
                }
                l.push(words("said-new", "Add a rule", "Such as: Never use moment.js", "", 240, 1));
                let tool = crate::toolbox::known::TOOL.name;
                let is = self.policy_effective(pid)["tools"][tool] == json!(true);
                l.push(sw("remember", "Project memory", "Models write down what they find out about this project and read it next time. Uses more tokens.", is));
                let facts = crate::toolbox::known::list(&self.cfg, pid);
                if !facts.is_empty() {
                    l.push(head("What the models found out"));
                    for f in facts.iter().take(60) {
                        let id = str_of(f, "id");
                        let mut w = words(&format!("fact:{}", id), str_of(f, "fact"), "", str_of(f, "fact"), 240, 2);
                        w["row"] = json!(true);
                        w["drop"] = json!(format!("fact-off:{}", id));
                        l.push(w);
                    }
                    l.push(sure("facts-off", "Delete all of them"));
                }
                let d = list(&rec["decisions"]);
                if !d.is_empty() {
                    l.push(head("Decisions"));
                    l.extend(d.iter().rev().take(20).map(|d| line(str_of(d, "decision"), ago_of(&d["at"]), str_of(d, "reason"))));
                }
                "Brief, rules and memory".into()
            }
            "rules" => {
                l.push(note("Actions that match a rule here run without asking you. The most dangerous ones always ask."));
                for p in list(&rec["ruleProposals"]).iter().filter(|p| p["status"] == json!("open")) {
                    let id = str_of(p, "id");
                    l.push(card(vec![line(str_of(p, "label"), ago_of(&p["at"]), format!("Asked for by the {}: {}", str_of(p, "by"), str_of(p, "reason"))), act(&format!("rule-yes:{}", id), "Allow from now on"), act(&format!("rule-no:{}", id), "No")]));
                }
                let mut r = rec.clone();
                crate::rules::ensure_defaults(&mut r);
                for x in list(&r["rules"]) {
                    let mut o = vec![opt("*", "Every role", ""), opt("architect", "The architect", "")];
                    if rec["dispatcher"].is_object() {
                        o.push(opt("dispatcher", "The dispatcher", ""));
                    }
                    o.extend(list(&rec["roster"]).iter().map(|y| opt(str_of(y, "name"), &capital(str_of(y, "name")), "")));
                    let id = str_of(x, "id");
                    let mut p = pick(&format!("rule-role:{}", id), str_of(x, "label"), "", x["role"].clone(), o);
                    p["drop"] = json!(format!("rule-off:{}", id));
                    l.push(p);
                }
                l.push(act("restore", "Restore the default rules"));
                "Already allowed".into()
            }
            "policies" => return Ok(self.set_policies(pid)),
            "records" => {
                let w = list(&rec["testWaivers"]).iter().filter(|w| w["seen"] != json!(true)).count();
                if w > 0 {
                    l.push(card(vec![line("Signed off without tests", w.to_string(), "The board keeps them."), act("waivers", "Read")]));
                }
                l.push(head("Sent to the cloud"));
                let sent = list(&rec["egress"]);
                for p in crate::projects::CLOUD_PROVIDERS {
                    let n = sent.iter().filter(|e| e["provider"] == json!(p)).count();
                    let off = rec["egressOff"][p] == json!(true);
                    if n > 0 || off {
                        l.push(sw(&format!("provider:{}", p), &format!("{} may be used", crate::projects::provider_name(p)), "Off: stops its running turns at once and sends it nothing more.", !off));
                    }
                }
                if sent.is_empty() {
                    l.push(note("Nothing has left this PC for this project."));
                }
                for e in sent.iter().rev().take(20) {
                    let files = e["files"].as_u64().or_else(|| e["files"].as_array().map(|a| a.len() as u64)).unwrap_or(0);
                    let b = e["bytes"].as_u64().unwrap_or(0);
                    l.push(line(&format!("{}, {}", crate::projects::provider_name(str_of(e, "provider")), str_of(e, "role")), ago_of(&e["at"]), format!("{:.0} KB{}", (b as f64 / 1024.0).max(1.0), if files > 0 { format!(", {} file{}", files, if files == 1 { "" } else { "s" }) } else { String::new() })));
                }
                let ref_ = list(&rec["refused"]);
                l.push(head("Declined tasks"));
                if ref_.is_empty() {
                    l.push(note("None."));
                }
                for r in ref_.iter().rev().take(20) {
                    let why = one_line(str_of(r, "reason"), 300);
                    let what = match (r["passed"].is_object(), crate::policies::since(&rec, r)) {
                        (true, _) => format!("{} took it over. {}", str_of(&r["passed"], "modelLabel"), why),
                        (_, Some((who, how))) => format!("{}. {}", crate::policies::since_say(&who, &how), why),
                        _ => why,
                    };
                    l.push(line(&one_line(str_of(r, "task"), 160), capital(str_of(r, "role")), what));
                }
                let (tried, esc): (Vec<Value>, Vec<Value>) = list(&rec["escalations"]).iter().cloned().partition(crate::checkin::is);
                if !tried.is_empty() {
                    l.push(head("What could be tried"));
                    for e in tried.iter().rev().take(20) {
                        l.push(line(&one_line(str_of(e, "text"), 300), ago_of(&e["at"]), if e["answer"].is_null() { String::new() } else { one_line(str_of(&e["answer"], "text"), 300) }));
                    }
                }
                if !esc.is_empty() {
                    l.push(head("Questions to the architect"));
                    for e in esc.iter().rev().take(20) {
                        l.push(line(&one_line(str_of(e, "text"), 300), ago_of(&e["at"]), if e["answer"].is_null() { "Not answered yet".into() } else { format!("Answer: {}", one_line(str_of(&e["answer"], "text"), 300)) }));
                    }
                }
                let so = list(&rec["signoffs"]);
                if !so.is_empty() {
                    l.push(head("Signed off"));
                    l.extend(so.iter().rev().take(20).map(|s| line(&one_line(str_of(s, "summary"), 200), capital(str_of(s, "role")), "")));
                }
                "Records".into()
            }
            "scores" => {
                l.extend(self.set_scores(Some(pid)));
                "Scores".into()
            }
            "git" => {
                let g = self.project_git(pid)?;
                if g["isRepo"] != json!(true) {
                    l.push(note("This project's folder is not a git repository."));
                } else {
                    let n = g["changed"].as_u64().unwrap_or(0);
                    l.push(card(vec![line(str_of(&g, "branch"), if n == 1 { "1 changed file".into() } else { format!("{} changed files", n) }, str_of(&g["place"], "name")), act("pull", "Pull")]));
                    if n > 0 {
                        l.push(words("commit", "Commit", "Commit message: what changed, in one line.", "", 200, 1));
                    }
                }
                let (place, now) = (&g["place"], if g["place"]["host"].is_null() && crate::pullfix::here(rec) { "all" } else { crate::pullfix::level(rec) });
                if place.is_object() && place["locked"] != json!(true) {
                    let at = str_of(place, "name");
                    let opts = crate::pullfix::STEPS.iter().map(|s| opt(s.0, s.1, &crate::pullfix::step_says(s.0, at))).collect();
                    let mut c = vec![pick("pulls", "When work is finished", crate::pullfix::step_says(now, at), json!(now), opts)];
                    if matches!(now, "open" | "fix") {
                        c.push(sw("draft", "As drafts", "Opens them as drafts, which nobody can merge by mistake.", rec["pullConf"]["draft"] != json!(false)));
                    }
                    l.push(card(c));
                }
                let p = list(&rec["pulls"]);
                if !p.is_empty() {
                    l.push(head("Pull requests"));
                    for x in p.iter().rev().take(20) {
                        let bad = x["checks"]["fail"].as_u64().unwrap_or(0);
                        let said = [
                            match str_of(x, "review") {
                                "APPROVED" => "approved".to_string(),
                                "CHANGES_REQUESTED" => "a reviewer wants changes".into(),
                                _ => String::new(),
                            },
                            if bad > 0 { format!("{} check{} failed", bad, if bad == 1 { "" } else { "s" }) } else { String::new() },
                            x["comments"].as_u64().filter(|n| *n > 0).map(|n| format!("{} comment{}", n, if n == 1 { "" } else { "s" })).unwrap_or_default(),
                        ];
                        let t = x["number"].as_u64().map(|n| format!("#{} {}", n, str_of(x, "title"))).unwrap_or_else(|| str_of(x, "title").into());
                        let mut one = go(&format!("p:pull:{}", str_of(x, "id")), &t, str_of(x, "state"));
                        one["say"] = json!(said.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
                        l.push(one);
                    }
                    l.push(act("refresh", "Refresh their status"));
                }
                "Repository and pull requests".into()
            }
            p if p.starts_with("pull:") => {
                let id = &p[5..];
                let x = list(&rec["pulls"]).into_iter().find(|p| p["id"] == json!(id)).ok_or_else(gone)?;
                let c = &x["checks"];
                let n = |k: &str| c[k].as_u64().unwrap_or(0);
                l.push(card(vec![line(str_of(&x, "title"), str_of(&x, "state"), format!("{} into {}", str_of(&x, "branch"), str_of(&x, "base")))]));
                if n("pass") + n("fail") + n("running") > 0 {
                    l.push(line("Checks", if n("fail") > 0 { "failed" } else if n("running") > 0 { "running" } else { "passed" }, format!("{} passed, {} failed, {} running", n("pass"), n("fail"), n("running"))));
                }
                for t in crate::pullfix::lines_of(&x, crate::pullfix::level(rec)) {
                    l.push(note(t));
                }
                if str_of(&x, "state") == "open" && x["number"].is_u64() {
                    if !crate::pullfix::trouble(&x).is_empty() && !crate::pullfix::mending(&x) {
                        l.push(act("fix", "Have it repaired"));
                    }
                    match crate::pullfix::can_merge(&x, false, false, 0) {
                        Ok(()) => l.push(sure("merge", &format!("Merge it into {}", str_of(&x, "base")))),
                        Err(e) => l.push(note(format!("It cannot be merged yet. {}", e))),
                    }
                    l.push(act("look", "Refresh its status"));
                }
                x["number"].as_u64().map_or("Pull request".to_string(), |n| format!("Pull request #{}", n))
            }
            "plans" => {
                let v = self.phone_plan(pid, "", &|p| p == pid || self.phone_pid_visible(p))?;
                for p in list(&v["list"]).iter().take(40) {
                    let mut x = go("", str_of(p, "title"), str_of(p, "say"));
                    x["plan"] = p["id"].clone();
                    x["drop"] = json!(format!("plan-off:{}", str_of(p, "id")));
                    l.push(x);
                }
                if l.is_empty() {
                    l.push(note("No plans yet. Press + beside the message box and choose \"Plan it first\"."));
                } else {
                    l.push(note("Hold one to delete it."));
                }
                "Plans".into()
            }
            "pages" => {
                for p in list(&rec["pages"]).iter().rev().take(100) {
                    let mut x = line(str_of(p, "title"), "", ago_of(&p["updated"]));
                    x["act"] = json!({"key": format!("page-off:{}", str_of(p, "id")), "t": "Remove", "sure": true});
                    l.push(x);
                }
                if l.is_empty() {
                    l.push(note("No weaves yet."));
                }
                "Weaves it made".into()
            }
            "playbooks" => {
                l.push(note("A playbook is a team with its rules, to use in another project. Using one changes this project's roles, rules and policies."));
                for p in self.playbooks_list().iter().filter(|p| p["error"].is_null()) {
                    let mut x = line(str_of(p, "name"), "", str_of(p, "description"));
                    x["act"] = json!({"key": format!("playbook:{}", str_of(p, "name")), "t": "Use", "sure": true});
                    l.push(x);
                }
                l.push(words("playbook-save", "Save this project as a playbook", "Its name.", "", 60, 1));
                "Playbooks".into()
            }
            // (all of them, or with a role's name behind it only that one's)
            p if p == "subs" || p.starts_with("subs:") => {
                let role = p.strip_prefix("subs:").unwrap_or("");
                for x in list(&rec["subs"]).iter().rev().filter(|x| role.is_empty() || str_of(x, "role").eq_ignore_ascii_case(role)).take(if role.is_empty() { 60 } else { 200 }) {
                    let mut g = go(&format!("p:sub:{}", str_of(x, "id")), &one_line(str_of(x, "task"), 120), str_of(x, "status"));
                    g["say"] = json!([capital(str_of(x, "role")), crate::chats::short(str_of(x, "modelLabel")).to_string(), ago_of(&x["created"])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "));
                    l.push(g);
                }
                if l.is_empty() {
                    l.push(note("No helper has worked here yet."));
                }
                if role.is_empty() { "What each helper did".into() } else { format!("What the {} did", role) }
            }
            // one piece of work: what was asked, and what came back
            p if p.starts_with("sub:") => {
                let x = list(&rec["subs"]).iter().find(|x| str_of(x, "id") == &p[4..]).ok_or("That piece of work is not there any more.")?;
                let took = x["ended"].as_u64().zip(x["started"].as_u64()).map(|(b, a)| b.saturating_sub(a) / 1000).map(|s| if s < 90 { format!("{} s", s) } else { format!("{} min", (s + 30) / 60) });
                l.push(card(vec![line(&capital(str_of(x, "role")), str_of(x, "status"), [crate::chats::short(str_of(x, "modelLabel")).to_string(), ago_of(&x["created"]), took.unwrap_or_default()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))]));
                // (a phone app from before 0.2.2 knows no way there, and opens this page again)
                if !str_of(x, "sid").is_empty() {
                    let mut g = go(p, "Open its chat", "");
                    (g["page"], g["sid"]) = (json!(format!("p:{}", p)), x["sid"].clone());
                    l.push(g);
                }
                let files = list(&x["changed"]).iter().filter_map(|f| f.as_str().or_else(|| f["path"].as_str())).take(60).collect::<Vec<_>>().join("\n");
                for (name, text) in [("What went wrong", str_of(x, "error")), ("What it was asked", str_of(x, "task")), ("What it reported", str_of(x, "report")), ("Files it changed", files.as_str())] {
                    if !text.trim().is_empty() {
                        l.push(head(name));
                        l.push(card(vec![note(crate::phonechats::cap(text, 12_000))]));
                    }
                }
                "Helper".into()
            }
            // one task of the board, with everything about it
            p if p.starts_with("task:") => {
                let t = list(&rec["board"]).iter().find(|t| str_of(t, "id") == &p[5..]).ok_or("That task is not on the board any more.")?;
                let who = match &t["owner"] {
                    Value::Object(o) => o.get("role").and_then(Value::as_str).unwrap_or("").to_string(),
                    x => x.as_str().unwrap_or("").to_string(),
                };
                l.push(card(vec![line(str_of(t, "title"), str_of(t, "status"), [capital(&who), ago_of(&t["updated"])].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", "))]));
                let mut part = |name: &str, text: String| {
                    if !text.trim().is_empty() {
                        l.push(head(name));
                        l.push(card(vec![note(crate::phonechats::cap(&text, 6000))]));
                    }
                };
                part("What it is about", str_of(t, "brief").into());
                part("Its report", str_of(t, "report").into());
                part("Missing in the report", list(&t["missing"]).iter().filter_map(Value::as_str).collect::<Vec<_>>().join("\n"));
                let notes = list(&t["notes"]);
                if !notes.is_empty() {
                    l.push(head("Your notes"));
                    l.extend(notes.iter().rev().take(20).map(|n| line(str_of(n, "text"), ago_of(&n["at"]), "")));
                }
                l.push(words("note", "Write a note", "Whoever does it, and the architect, read it.", "", 2000, 3));
                let h = list(&t["history"]);
                if !h.is_empty() {
                    l.push(head("What happened"));
                    l.extend(h.iter().rev().take(20).map(|x| line(&one_line(str_of(x, "what"), 200), ago_of(&x["at"]), "")));
                }
                "Task".into()
            }
            _ => return Err("This PC has no such page.".into()),
        };
        Ok(json!({"title": title, "of": name, "items": l}))
    }
    fn set_project_do(self: &Arc<Self>, page: &str, pid: &str, rec: &Value, key: &str, v: &Value) -> Result<Value, String> {
        let ok = |r: Result<Value, String>| r.map(|_| Value::Null);
        let text = || v.as_str().map(|s| s.trim().to_string()).ok_or("That needs words.".to_string());
        let (what, id) = key.split_once(':').unwrap_or((key, ""));
        match (page, what) {
            ("", "name") => ok(self.project_update(pid, &json!({"name": text()?}))),
            ("", "claude-account" | "claude-spare") => self.account_project_do(pid, key, v),
            ("", "swarmStop") => ok(self.project_update(pid, &json!({"swarmStop": num(v).filter(|n| (5.0..=100.0).contains(n)).ok_or("Between 5 and 100.")? as u64}))),
            ("", "test") => {
                let t = crate::testrun::test_conf(rec).filter(|_| !crate::tested::found(rec)).map(|t| t.1).unwrap_or(0);
                ok(self.project_tests_set(pid, &text()?, t))
            }
            ("", "testing") => ok(self.project_testing(pid, on(v)?)),
            ("", "judging") => ok(self.project_judging(pid, on(v)?)),
            ("", "second") => ok(self.project_second(pid, on(v)?)),
            ("", "tryout") => ok(self.project_tryout(pid, on(v)?)),
            ("", "rounds") => ok(self.project_improve(pid, v.as_str().ok_or("That is not one of the choices.")?)),
            ("", "enough") => ok(self.project_enough(pid)),
            ("", "two") => ok(self.project_two(pid, on(v)?)),
            ("", "stepup") => ok(self.project_stepup(pid, on(v)?)),
            ("", "checkin") => ok(self.project_checkin_wait(pid, on(v)?)),
            // (to fetch it is for the PC: a yes from here is only for a kit that is there)
            ("", "kit") if id == "yes" && !crate::gamekit::here(&self.cfg) => Err("Get it in Vabrik on the PC first.".into()),
            ("", "kit") => self.kit_put(Path::new(str_of(rec, "folder")), match id { "yes" => true, "no" => false, _ => on(v)? }).map(|_| Value::Null),
            ("", "apply") => ok(self.project_way(pid, v.as_str().ok_or("That is not one of the choices.")?)),
            ("roles", "add") => ok(self.project_add_role(pid, &json!({"name": text()?, "model": crate::notes::arch_of(rec), "maxCopies": 1, "permission": crate::projects::starts_as(&text()?), "thinking": rec["thinking"], "job": ""}))),
            ("roles", "dispatcher") => ok(self.project_update(pid, &json!({"dispatcher": crate::notes::arch_of(rec)}))),
            ("roles", "auto") => ok(self.project_auto(pid, Some(on(v)?), None)),
            ("roles", "aim") => ok(self.project_auto(pid, None, Some(v.as_str().unwrap_or("")))),
            ("roles", "team-undo") => ok(self.team_undo(pid, id)),
            ("roles", "no-dispatcher") => ok(self.project_update(pid, &json!({"dispatcher": Value::Null}))),
            ("roles", "template") => ok(self.template_apply(pid, id)),
            (p, _) if p.starts_with("role:") => {
                let name = &p[5..];
                let mut l: Vec<Value> = list(&rec["roster"]).to_vec();
                let i = l.iter().position(|r| str_of(r, "name") == name).ok_or("That role is not there any more.")?;
                let c = crate::board::contract_for(rec, name).cloned().unwrap_or_else(|| crate::board::default_contract(&l[i]));
                let parts = |t: &str| -> Vec<String> { t.lines().map(str::trim).filter(|x| !x.is_empty()).map(String::from).collect() };
                match key {
                    "job" => l[i]["job"] = json!(text()?),
                    "permission" => l[i]["permission"] = v.clone(),
                    "maxCopies" => l[i]["maxCopies"] = v.clone(),
                    // (whether this project may use the cloud at all is decided at the PC, after the warning there)
                    "inCloud" if self.cloud_on(rec) => l[i]["inCloud"] = v.clone(),
                    "helpers" => l[i]["helpers"] = v.as_str().and_then(|k| k.split_once('/')).map_or(Value::Null, |(p, m)| json!({"provider": p, "id": m})),
                    "remembers" => l[i]["remembers"] = json!(on(v)?),
                    "tries" => l[i]["tries"] = json!(on(v)?),
                    "remove" => {
                        l.remove(i);
                    }
                    "done" => return ok(self.project_contract_set(pid, name, &text()?, &list(&c["parts"]).iter().filter_map(Value::as_str).map(String::from).collect::<Vec<_>>())),
                    "parts" => return ok(self.project_contract_set(pid, name, str_of(&c, "done"), &parts(&text()?))),
                    "note" => {
                        let m = &l[i]["model"];
                        let trust = self.model_notes().get(&crate::notes::mkey(m)).map(|n| str_of(n, "trust").to_string()).unwrap_or_default();
                        return ok(self.model_note_set(str_of(m, "provider"), str_of(m, "id"), &text()?, &trust));
                    }
                    _ => return Err(gone()),
                }
                ok(self.project_set_roster(pid, &l))
            }
            ("memory", "brief") => ok(self.project_brief_set(pid, &text()?)),
            ("memory", "brief-yes" | "brief-no") => ok(self.brief_proposal_decide(pid, id, what == "brief-yes")),
            ("memory", "remember") => ok(self.project_policy_set(pid, "tools", &json!({crate::toolbox::known::TOOL.name: on(v)?}))),
            ("memory", "said-new") => self.project_rule_set(pid, None, Some(&text()?)).map(|_| Value::Null),
            ("memory", "said") if !id.is_empty() => self.project_rule_set(pid, Some(id), Some(&text()?)).map(|_| Value::Null),
            ("memory", "said-off") if !id.is_empty() => self.project_rule_set(pid, Some(id), None).map(|_| Value::Null),
            ("memory", "fact") => crate::toolbox::known::owner_set(&self.cfg, pid, Some(id), &text()?).map(|_| Value::Null),
            ("memory", "fact-off") if !id.is_empty() => crate::toolbox::known::owner_delete(&self.cfg, pid, Some(id)).map(|_| Value::Null),
            ("memory", "facts-off") => crate::toolbox::known::owner_delete(&self.cfg, pid, None).map(|_| Value::Null),
            ("rules", "rule-yes" | "rule-no") => ok(self.rule_proposal_decide(pid, id, what == "rule-yes")),
            ("rules", "rule-role") => ok(self.project_rule_role(pid, id, &text()?)),
            ("rules", "rule-off") => ok(self.project_rule_remove(pid, id)),
            ("rules", "restore") => ok(self.project_rules_restore(pid)),
            ("policies", "begins") => {
                let w = v.as_str().unwrap_or("");
                let f = if w == "all" { None } else { Some(crate::freedom::Freedom::from_word(w).ok_or("Manual, Edits, Auto or Auto+?")?) };
                self.project_begins(pid, f).map(|_| Value::Null)
            }
            // (one of them stands on the Team page)
            ("policies", _) | ("roles", "handOver" | "default") if page == "policies" || key.trim_start_matches("default:").starts_with("handOver") => {
                let (k, v) = policy_of(key, v, &self.policy_effective(pid))?;
                ok(self.project_policy_set(pid, &k, &v))
            }
            ("git", "pull") => self.project_pull(pid).map(|_| said("Pulled")),
            ("git", "commit") => {
                let t = text()?;
                if t.is_empty() {
                    return Err("Write what was changed first.".into());
                }
                self.project_commit(pid, &t).map(|r| said(&format!("Committed: {}", str_of(&r, "head"))))
            }
            ("git", "refresh") => ok(self.pull_refresh(pid)),
            (p, "look") if p.starts_with("pull:") => ok(self.pull_refresh(pid)),
            ("git", "pulls") => ok(self.pulls_level_set(pid, &text()?, rec["pullConf"]["draft"] != json!(false))),
            ("git", "draft") => ok(self.pulls_level_set(pid, crate::pullfix::level(&rec), on(v)?)),
            (p, "fix") if p.starts_with("pull:") => self.pull_fix(pid, &p[5..], false).map(|v| said(if v["own"] == json!(true) { "It has the newest changes now" } else { "The team repairs it" })),
            (p, "merge") if p.starts_with("pull:") => self.pull_merge(pid, &p[5..], false, now_ms()).map(|v| said(str_of(&v, "say"))),
            ("plans", "plan-off") => {
                // (only a plan of this very project)
                let v = self.phone_plan(pid, "", &|p| p == pid || self.phone_pid_visible(p))?;
                list(&v["list"]).iter().find(|p| p["id"] == json!(id)).ok_or_else(gone)?;
                ok(self.chain_delete(id))
            }
            ("pages", "page-off") => {
                let r = self.page_remove(pid, id);
                if r.is_ok() {
                    self.emit_projects();
                }
                ok(r)
            }
            ("playbooks", "playbook") => self.playbook_apply(pid, id).map(|_| said(&format!("In use: {}", id))),
            ("playbooks", "playbook-save") => {
                let r = self.playbook_save(pid, &text()?, "");
                if r.is_ok() {
                    self.emit_playbooks();
                }
                r.map(|_| said("Saved"))
            }
            (p, "note") if p.starts_with("task:") => ok(self.board_owner_note(pid, &p[5..], &text()?)),
            ("records", "waivers") => ok(self.project_waivers_seen(pid)),
            ("records", "provider") => ok(self.project_provider_switch(pid, id, !on(v)?)),
            _ => Err(gone()),
        }
    }
}

/// a word about what happened, for the device to show
fn said(t: &str) -> Value {
    json!({"say": t})
}
/// a policy's name and value from a line of its page
fn policy_of(key: &str, v: &Value, now: &Value) -> Result<(String, Value), String> {
    let usual = key.strip_prefix("default:");
    if usual.unwrap_or(key) == "openRunnable" {
        return Err("That is set at the PC.".into());
    }
    if let Some(k) = usual {
        return Ok((k.into(), Value::Null));
    }
    if let Some(lv) = key.strip_prefix("webCloud:") {
        let mut x = now["webCloud"].clone();
        if !["read", "write", "run"].contains(&lv) {
            return Err(gone());
        }
        x[lv] = json!(on(v)?);
        return Ok(("webCloud".into(), x));
    }
    if let Some(n) = key.strip_prefix("handOver:").filter(|n| ["much", "own"].contains(n)) {
        let mut x = now["handOver"].clone();
        x[n] = json!(v.as_str().ok_or_else(gone)?);
        return Ok(("handOver".into(), x));
    }
    if let Some(n) = key.strip_prefix("onDecline:") {
        let mut x = now["onDecline"].clone();
        if n == "on" {
            x["on"] = json!(on(v)?);
        } else {
            x = crate::passon::with(&x, n.parse().map_err(|_| gone())?, v.as_str().ok_or_else(gone)?);
        }
        return Ok(("onDecline".into(), x));
    }
    if let Some(t) = key.strip_prefix("tools:") {
        if !crate::toolbox::way::names().contains(&t) {
            return Err(gone());
        }
        return Ok(("tools".into(), json!({t: on(v)?})));
    }
    Ok((key.into(), v.clone()))
}
/// what an update's state is called
/// a permission mode by its name
fn free_name(f: crate::freedom::Freedom) -> &'static str {
    use crate::freedom::Freedom;
    match f {
        Freedom::Manual => "Manual",
        Freedom::Edits => "Edits",
        Freedom::Auto => "Auto",
        Freedom::Alone => crate::freedom::ITSELF.0,
        Freedom::Plus => "Auto+",
    }
}
fn state(st: &str) -> &'static str {
    match st {
        "available" | "by-hand" => "update",
        "waiting" => "waits",
        "downloading" => "downloading",
        "downloaded" => "ready to test",
        "testing" => "being tested",
        "failed" => "did not work",
        "paused" => "paused",
        "tested" => "works",
        "current" | "ok" => "current",
        "found" | "listed" => "new",
        _ => "",
    }
}
fn worth(f: &Value) -> bool {
    !matches!(str_of(f, "status"), "ignored" | "no-fit" | "dropped" | "listed")
}
fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}
fn ago(at: u64) -> String {
    let m = now_ms().saturating_sub(at) / 60_000;
    match m {
        _ if at == 0 => String::new(),
        0 => "just now".into(),
        1..=59 => format!("{} min ago", m),
        60..=1439 => format!("{} h ago", m / 60),
        1440..=2879 => "yesterday".into(),
        _ => format!("{} days ago", m / 1440),
    }
}
