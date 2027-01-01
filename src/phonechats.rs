// What the owner's phone (phone.rs, which checks who asks and what the device may see) sees and does in chats: the list of
// models, a new chat, a chat's model and effort, the transcript, the pages a project has published, and the pictures of a
// message. The rules here:
//   - a project whose folder must stay on this PC gives no page, no picture and no file name to another device, also when
//     "Show on my other devices" is on for it;
//   - a picture is one that stands in a message of a chat the device may see, or one it sent itself. It is named by its
//     number, never by a place; places on this PC are left out of everything that goes to a device;
//   - a page goes as the finished one the window opens (pages.rs: cut off from the internet), never as the model wrote it.
use crate::freedom::Freedom;
use crate::attach;
use crate::core::Shared;
use crate::phonefiles::{Who, ids_of, names_of};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use sha2::Digest;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// what is cut from the strings of a transcript and of events; and how long the words of a message may be
pub const TEXT_CAP: usize = 4000;
const WORDS_CAP: usize = 60_000;
/// a transcript has this many entries, and about this many bytes, at most: the newest
const ENTRIES: usize = 120;
const ALL: usize = 1_500_000;
/// ... and where the owner wants to see one place of it (spot.rs): from there on, up to so many
const BACK_TO: usize = 900;
const ALL_BACK_TO: usize = 6_000_000;
/// a piece of a page, and of a picture (that is 180 KB as base64)
const PAGE_PIECE: usize = 256 << 10;
const PIC_PIECE: usize = 135_000;

pub fn cap(s: &str, n: usize) -> String {
    if s.chars().count() <= n { s.to_string() } else { format!("{}...", s.chars().take(n).collect::<String>()) }
}
/// every string inside, cut to `n` characters (tool output and file contents can be large)
pub fn cap_strings(v: &Value, n: usize) -> Value {
    match v {
        Value::String(s) => json!(cap(s, n)),
        Value::Array(a) => Value::Array(a.iter().take(200).map(|x| cap_strings(x, n)).collect()),
        Value::Object(o) => Value::Object(o.iter().map(|(k, x)| (k.clone(), cap_strings(x, n))).collect()),
        x => x.clone(),
    }
}
/// ... but what the owner and the model say to each other stays whole: an entry of the history, or an event
fn cap_said(v: &Value) -> Value {
    let mut o = cap_strings(v, TEXT_CAP);
    for k in ["text", "words"] {
        if let Some(s) = v[k].as_str().filter(|_| v["role"] == json!("user") || matches!(str_of(v, "t"), "user" | "delta")) {
            o[k] = json!(cap(s, WORDS_CAP));
        }
    }
    for (i, b) in v["blocks"].as_array().into_iter().flatten().enumerate().take(200) {
        if b["type"] == json!("text") {
            o["blocks"][i]["text"] = json!(cap(str_of(b, "text"), WORDS_CAP));
        }
    }
    if let Some(w) = v["waiting"]["text"].as_str() {
        o["waiting"]["text"] = json!(cap(w, WORDS_CAP));
    }
    if let Some(w) = v["back"]["text"].as_str() {
        o["back"]["text"] = json!(cap(w, WORDS_CAP));
    }
    for (i, m) in v["queue"]["list"].as_array().into_iter().flatten().enumerate().take(200) {
        o["queue"]["list"][i]["text"] = json!(cap(str_of(m, "text"), WORDS_CAP));
    }
    o
}
/// the small copies of made pictures for devices: the folder, with room for one more (they are made again when they are asked for)
fn made_pics_room(d: &std::path::Path) {
    let _ = std::fs::create_dir_all(d);
    let mut l: Vec<_> = std::fs::read_dir(d).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    if l.len() >= MADE_PICS {
        l.sort();
        let n = l.len() + 1 - MADE_PICS;
        l.into_iter().take(n).for_each(|(_, p)| _ = std::fs::remove_file(p));
    }
}
/// copies of made pictures that are kept
const MADE_PICS: usize = 200;
/// the files of a message for another device: no place on this PC
fn files_for(l: &Value) -> Value {
    let one = |f: &Value| {
        let kind = match str_of(f, "kind") {
            k @ ("picture" | "pdf" | "video" | "sound" | "text") => k,
            _ => "other",
        };
        json!({"id": f["id"], "name": f["name"], "kind": kind, "bytes": f["bytes"], "pic": matches!(kind, "picture" | "video") && f["small"].is_string()})
    };
    l.as_array().into_iter().flatten().map(one).collect()
}
/// an entry of the history, or an event, as another device gets it. "text" names the files at its end, for an app from before
/// they were shown; "words" is what the owner wrote
pub fn for_app(v: &Value) -> Value {
    let mut o = v.clone();
    if v["files"].as_array().is_some_and(|f| !f.is_empty()) {
        o = attach::told(v);
        o["words"] = v["text"].clone();
        o["files"] = files_for(&v["files"]);
    }
    if v["made"].is_array() {
        o["made"] = crate::made::for_device(&v["made"]);
    }
    for k in ["waiting", "back"] {
        if v[k].is_object() {
            o[k]["files"] = files_for(&v[k]["files"]);
        }
    }
    for m in o["queue"].get_mut("list").and_then(Value::as_array_mut).into_iter().flatten() {
        m["files"] = files_for(&m["files"]);
    }
    cap_said(&o)
}
/// ... of a project whose folder must stay on this PC: no files, no pages, no pictures and no changes. A device gets this only where the owner showed
/// that project there: then the steps of its chats are theirs to read, too
pub fn for_app_locked(v: &mut Value) {
    if let Some(m) = v.as_object_mut() {
        for k in ["files", "page", "made", "pics", "open"] {
            // (how many files an answer changed is a number)
            if !(k == "files" && m.get(k).is_some_and(Value::is_u64)) {
                m.remove(k);
            }
        }
    }
    for k in ["waiting", "back"] {
        if v[k].is_object() {
            v[k]["files"] = json!([]);
        }
    }
    for m in v.get_mut("queue").and_then(|q| q.get_mut("list")).and_then(Value::as_array_mut).into_iter().flatten() {
        m["files"] = json!([]);
    }
}

/// a piece of a text of at most `max` bytes from byte `at`, cut between two characters
fn piece(t: &str, at: usize, max: usize) -> Result<&str, String> {
    if at > t.len() || !t.is_char_boundary(at) {
        return Err("That part of the page does not exist. Open the page again.".into());
    }
    let mut to = (at + max).min(t.len());
    while !t.is_char_boundary(to) {
        to -= 1;
    }
    Ok(&t[at..to])
}

impl Shared {
    /// a project that may show its pages, pictures, file names and changes on another device
    pub(crate) fn phone_open(&self, pid: &str) -> Result<Value, String> {
        let rec = self.lock().projects.recs.get(pid).cloned().ok_or("That project is not there any more.")?;
        if !crate::termdesk::here() && self.forced_local(Path::new(str_of(&rec, "folder"))) {
            return Err(format!("The folder of \"{}\" stays on the PC, so this can only be seen there.", str_of(&rec, "name")));
        }
        Ok(rec)
    }
    /// a chat in a folder that must stay on this PC (shown on the device because the owner said so)
    pub(crate) fn phone_sid_locked(&self, sid: &str) -> bool {
        if crate::termdesk::here() {
            return false;
        }
        let (pid, cwd) = self.phone_sid_place(sid);
        pid.is_some_and(|p| self.phone_open(&p).is_err()) || self.forced_local(Path::new(&cwd))
    }

    /// how full the context of a chat is, for the ring at the top of its page. Null: not known
    fn phone_ctx(self: &Arc<Self>, sid: &str) -> Value {
        self.context_view(sid).map(|v| json!({"tokens": v["total"], "window": v["window"]})).unwrap_or(Value::Null)
    }
    /// `spot`: {pid, n}, the event of the timeline whose place in it is wanted
    pub(crate) fn phone_transcript(self: &Arc<Self>, sid: &str, spot: &Value) -> Result<Value, String> {
        let (h, mut v) = match self.sub_of_sid(sid) {
            Some((pid, s)) => self.phone_worker(sid, &pid, &s)?,
            None => (self.chat_history(sid)?, self.chat_view(sid)?),
        };
        v["ctx"] = if v["worker"].is_object() { Value::Null } else { self.phone_ctx(sid) };
        let locked = self.phone_sid_locked(sid);
        let all = h["history"].as_array().cloned().unwrap_or_default();
        let n = all.len();
        let here = Some(spot).filter(|s| s.is_object()).and_then(|s| self.spot_in(&all, s));
        // (a few lines before it too, so that it does not stand at the very top)
        let (most, mut room) = here.map_or((ENTRIES, ALL), |h| ((n - h.0 + 8).clamp(ENTRIES, BACK_TO), ALL_BACK_TO));
        let mut hist: Vec<Value> = vec![];
        for (i, e) in all.iter().enumerate().rev().take(most) {
            let mut e = for_app(e);
            if let Some((_, k)) = here.filter(|h| h.0 == i) {
                match k {
                    Some(k) if e["blocks"][k].is_object() => e["blocks"][k]["here"] = json!(true),
                    _ => e["here"] = json!(true),
                }
            }
            if locked {
                for_app_locked(&mut e);
            }
            let size = e.to_string().len();
            if size > room && !hist.is_empty() {
                break;
            }
            room = room.saturating_sub(size);
            hist.push(e);
        }
        let far = here.is_some_and(|h| n - h.0 > hist.len());
        hist.reverse();
        let w = json!({"waiting": v["waiting"], "queue": v["queue"]});
        let mut w = for_app(&w);
        if locked {
            for_app_locked(&mut w);
        }
        v["waiting"] = w["waiting"].take();
        v["queue"] = w["queue"].take();
        // (what its menu asks about. A chat that is archived, or opened by a notice, is in no list that the device has)
        let own = self.lock().index["chats"][sid].clone();
        v["helpers"] = json!(crate::subagents::chosen(&own).map(|c| {
            let (p, id) = crate::projects::mref_of(&c["model"]);
            self.chat_label(&p, &id)
        }));
        if locked {
            v["changed"].as_array_mut().into_iter().flatten().for_each(for_app_locked);
        }
        let c = self.lock();
        for k in ["archived", "pinned"] {
            v[k] = json!(c.index[k][sid] == json!(true));
        }
        let l = c.by_sid.get(sid).and_then(|lid| c.lives.get(lid));
        let ap: Vec<Value> = l.map(|l| l.pending.iter().map(|(r, p)| json!({"reqId": r, "tool": p["tool"], "what": crate::rules::card_what(p)})).collect()).unwrap_or_default();
        v["streaming"] = json!(l.is_some_and(|l| l.streaming));
        v["history"] = json!(hist);
        v["seq"] = h["seq"].clone();
        v["approvals"] = json!(ap);
        v["total"] = json!(n);
        // (it lies further back than what fits)
        v["far"] = json!(far);
        v["locked"] = json!(locked);
        // (a place on this PC)
        v.as_object_mut().map(|m| m.remove("cwd"));
        Ok(v)
    }

    /// the chat of a role of a team, or of a chat's own subagent, while it works and when it is over: (its history, what its page says of it)
    fn phone_worker(self: &Arc<Self>, sid: &str, pid: &str, s: &Value) -> Result<(Value, Value), String> {
        let seq = self.txseq.load(std::sync::atomic::Ordering::SeqCst);
        let h = self.chat_history(sid).or_else(|_| self.sub_open(str_of(s, "id")).map(|v| json!({"history": v["history"], "seq": seq})))?;
        let mut v = self.chat_view(sid).unwrap_or_else(|_| json!({"sid": sid, "thinking": s["thinking"], "levels": [], "changed": [], "undo": false}));
        let role = str_of(s, "role");
        let mut c = role.chars();
        v["title"] = json!(c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_else(|| "Subagent".into()));
        v["model"] = json!({"provider": s["model"]["provider"], "id": s["model"]["id"], "label": self.name_of(&s["model"], &s["modelLabel"])});
        if pid != crate::chats::PLAIN {
            (v["project"], v["projectName"]) = (json!(pid), self.lock().projects.recs.get(pid).map(|r| r["name"].clone()).unwrap_or_default());
        }
        v["worker"] = json!({"id": s["id"], "status": s["status"], "parent": s["parent"], "started": s["started"], "ended": s["ended"]});
        Ok((h, v))
    }

    // ---------------------------------------------------------------- new, change
    pub(crate) fn phone_chat_new(self: &Arc<Self>, who: &Who, req: &Value) -> Result<Value, String> {
        let text = str_of(req, "text").trim().to_string();
        let pid = req["pid"].as_str().filter(|p| !p.is_empty());
        // (a model of a maker that is not in the project yet: the question first, before anything is taken or made)
        if let Some(p) = pid.filter(|_| req["model"].is_object() && req["asks"] == json!(true)) {
            if let Some(q) = self.phone_let_in(who, p, &req["model"], req, "chat_new", &["pid", "model", "thinking", "text", "files", "free", "auto", "plus", "asks"])? {
                return Ok(q);
            }
        }
        let l = self.up_claim(who, &req["files"])?;
        let names = names_of(&l);
        let made = if text.is_empty() && l.is_empty() {
            Err("Write a message first.".to_string())
        } else {
            self.chat_new(pid, None, Some(&req["model"]), req["thinking"].as_str(), Freedom::of(req)).inspect(|sid| self.phones.tell(who, sid, &text)).and_then(|sid| match self.person_send(&sid, &text, &ids_of(&l)) {
                Ok(_) => Ok(sid),
                Err(e) => {
                    let _ = self.session_delete(&sid, true);
                    Err(e)
                }
            })
        };
        match made {
            Ok(sid) => {
                let m = self.chat_view(&sid).map(|v| str_of(&v["model"], "label").to_string()).unwrap_or_default();
                let place = pid.map(|p| format!(" in project {}", p)).unwrap_or_default();
                let auto = Freedom::of(req).map(|f| format!(", permissions {}", f.word())).unwrap_or_default();
                self.phone_log(who.fp, "chat_new", true, format!("started a chat{} with {}{} (session {}): {}{}", place, m, auto, sid, one_line(&text, 200), names));
                Ok(json!({"sid": sid}))
            }
            Err(e) => {
                self.up_back(l);
                self.phone_log(who.fp, "chat_new", false, format!("could not start a chat: {}", e));
                Err(e)
            }
        }
    }
    pub(crate) fn phone_chat_set(self: &Arc<Self>, who: &Who, sid: &str, req: &Value) -> Result<Value, String> {
        // who the chat's model hands work to (subagents.rs; null: nobody). Alone in its request
        if let Some(m) = req.get("subagents") {
            let r = self.subagents_set(sid, Some(m), None);
            let to = r.as_ref().map(|v| v["subagents"]["label"].as_str().unwrap_or("none").to_string());
            self.phone_log(who.fp, "chat_set", r.is_ok(), match &to { Ok(n) => format!("subagents of chat {}: {}", sid, n), Err(e) => format!("could not choose subagents for chat {}: {}", sid, e) });
            return Ok(json!({"sid": sid, "subagents": r?["subagents"]}));
        }
        // (an app from before 0.34.3 does not know the question: there the usual answer says where it is done)
        let pid = self.chat_row(sid).map(|r| str_of(&r, "project").to_string()).unwrap_or_default();
        if req["model"].is_object() && req["asks"] == json!(true) && let Some(q) = self.phone_let_in(who, &pid, &req["model"], req, "chat_set", &["sid", "model", "thinking", "free", "auto", "asks"])? {
            return Ok(q);
        }
        let r = self.chat_set(sid, Some(&req["model"]), req["thinking"].as_str(), Freedom::of(req));
        match &r {
            Ok(v) => self.phone_log(who.fp, "chat_set", true, format!("set chat {} to {}, effort {}{}", sid, str_of(&v["model"], "label"), str_of(v, "thinking"), Freedom::of(v).map(|f| format!(", permissions {}", f.word())).unwrap_or_default())),
            Err(e) => self.phone_log(who.fp, "chat_set", false, format!("could not change chat {}: {}", sid, e)),
        }
        let v = r?;
        Ok(json!({"sid": sid, "model": v["model"], "thinking": v["thinking"], "levels": v["levels"], "auto": v["auto"], "free": v["free"], "plus": v["plus"], "noAuto": v["noAuto"], "noPlus": v["noPlus"], "ctx": self.phone_ctx(sid)}))
    }

    // ---------------------------------------------------------------- pages
    pub(crate) fn phone_pages(&self, pid: &str) -> Result<Value, String> {
        let rec = self.phone_open(pid)?;
        let mut l: Vec<Value> = rec["pages"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| {
                let v = p["versions"].as_array()?.last()?;
                Some(json!({"id": p["id"], "title": p["title"], "about": p["about"], "updated": p["updated"], "seen": p["seen"] == json!(true), "n": v["n"], "kind": v["kind"], "versions": p["versions"].as_array().map(|a| a.len())}))
            })
            .collect();
        l.sort_by_key(|p| std::cmp::Reverse(p["updated"].as_u64().unwrap_or(0)));
        Ok(json!({"list": l}))
    }
    /// one page, by its number or its title; the newest version when none is named
    pub(crate) fn phone_page(&self, pid: &str, req: &Value) -> Result<Value, String> {
        // (a chat without a project: only its own, and phone.rs has looked whether this device may see the chat)
        let own = pid == crate::chats::PLAIN;
        let rec = if own { self.lock().projects.recs.get(pid).cloned().ok_or("That weave was removed.")? } else { self.phone_open(pid)? };
        // (what a team made and can be tried: checkin.rs)
        if !own && str_of(req, "id") == crate::checkin::PLAY {
            let (whole, name) = self.checkin_whole(pid)?;
            return Self::phone_html(&whole, req, json!({"title": name, "id": crate::checkin::PLAY, "n": 0}));
        }
        let (id, title, sid) = (str_of(req, "id"), str_of(req, "title"), str_of(req, "sid"));
        let mine = |p: &Value| !own || !sid.is_empty() && str_of(p, "sid") == sid && !self.page_locked(&rec, p);
        let pg = rec["pages"].as_array().into_iter().flatten().filter(|p| mine(p)).find(|p| if id.is_empty() { str_of(p, "title").eq_ignore_ascii_case(title) } else { str_of(p, "id") == id }).ok_or("That weave was removed.")?;
        let id = str_of(pg, "id");
        let n = req["n"].as_u64().filter(|n| *n > 0).or_else(|| pg["versions"].as_array()?.last()?["n"].as_u64()).ok_or("That weave was removed.")?;
        if req["at"].as_u64().unwrap_or(0) == 0 {
            // (a text goes in one answer)
            let v = self.page_version(pid, id, n)?;
            if v.1 != "html" {
                let t = self.page_text(pid, id, n)?;
                return Ok(json!({"kind": "text", "title": pg["title"], "id": id, "n": n, "text": t["text"], "more": t["more"]}));
            }
        }
        let (rec, kind, text) = self.page_version(pid, id, n)?;
        if kind != "html" {
            return Err("That part of the weave does not exist. Open the weave again.".into());
        }
        let whole = self.page_wrapped(&rec, id, &text);
        let v = Self::phone_html(&whole, req, json!({"title": pg["title"], "id": id, "n": n}))?;
        if v["at"].as_u64().unwrap_or(0) as usize + str_of(&v, "text").len() == whole.len() {
            self.page_seen(pid, id);
        }
        Ok(v)
    }
    pub(crate) fn phone_made(&self, sid: &str, req: &Value) -> Result<Value, String> {
        let id = str_of(req, "id");
        let (whole, name) = self.phone_made_page(sid, id.strip_prefix("made-").unwrap_or(id))?;
        Self::phone_html(&whole, req, json!({"title": name, "id": id, "n": 0}))
    }
    /// the piece of a page that a phone asks for
    fn phone_html(whole: &str, req: &Value, mut v: Value) -> Result<Value, String> {
        let at = req["at"].as_u64().unwrap_or(0) as usize;
        let p = piece(whole, at, PAGE_PIECE)?;
        let sum: String = sha2::Sha256::digest(whole.as_bytes()).iter().take(8).map(|b| format!("{:02x}", b)).collect();
        (v["kind"], v["text"], v["at"], v["of"], v["sum"]) = (json!("html"), json!(p), json!(at), json!(whole.len()), json!(sum));
        Ok(v)
    }

    // ---------------------------------------------------------------- pictures
    pub(crate) fn phone_pic(&self, who: &Who, sid: &str, req: &Value) -> Result<Value, String> {
        let gone = "This file is not on the PC any more.";
        let a = match req["up"].as_str() {
            Some(up) => self.up_info(who, up)?,
            // one that a model made (made.rs): of a card in this chat
            None if req["made"].is_string() => {
                if self.phone_sid_locked(sid) {
                    return Err("The folder of this chat stays on the PC, so its pictures can only be seen there.".into());
                }
                self.made_find(sid, str_of(req, "made"))?
            }
            // one that a model looked at (seen.rs)
            None if req["seen"].is_string() => {
                if self.phone_sid_locked(sid) {
                    return Err("The folder of this chat stays on the PC, so its pictures can only be seen there.".into());
                }
                let id = str_of(req, "seen");
                let p = crate::seen::path(&self.cfg.state_dir, sid, id).ok_or("The PC does not have this picture any more.")?;
                json!({"kind": "picture", "id": id, "bytes": 0, "path": p.to_string_lossy()})
            }
            None => {
                let id = str_of(req, "file");
                if self.phone_sid_locked(sid) {
                    return Err("The folder of this chat stays on the PC, so its pictures can only be seen there.".into());
                }
                if !self.chat_has_file(sid, id) {
                    return Err("That file is not in this chat.".into());
                }
                attach::info(&self.cfg, id).ok_or(gone)?
            }
        };
        if a["stays"] == json!(true) {
            return Err("This file comes from a folder that stays on the PC.".into());
        }
        let src = match str_of(&a, "kind") {
            "picture" => a["path"].as_str(),
            "video" => a["stills"][0]["path"].as_str().or(a["still"].as_str()),
            _ => None,
        };
        let src = PathBuf::from(src.ok_or("The PC has no picture of this file.")?);
        // (three sizes: in the chat, large, and looked at closely)
        let max = match req["max"].as_u64().unwrap_or(320) {
            0..=320 => 320,
            321..=1600 => 1600,
            _ => 3200,
        };
        // (a made file can be written again under its name: its size and its time are part of the copy's name)
        let f = match (req["made"].is_string() || req["seen"].is_string()) && req["up"].is_null() {
            true => self.cfg.state_dir.join("made-pics").join(format!("{}-{}-{}-{}.png", str_of(&a, "id"), a["bytes"], a["when"].as_u64().unwrap_or(0), max)),
            false => attach::dir(&self.cfg).join(str_of(&a, "id")).join(format!("for-device-{}.png", max)),
        };
        if !f.is_file() {
            if let Some(d) = f.parent().filter(|d| d.ends_with("made-pics")) {
                made_pics_room(d);
            }
            let (p, ..) = crate::media::picture(&src, max)?;
            let tmp = f.with_extension(rand_hex(4));
            let r = crate::media::save_png(&p, &tmp).and_then(|_| std::fs::rename(&tmp, &f).map_err(|e| e.to_string()));
            if let Err(e) = r {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("The picture could not be made ready: {}", e));
            }
        }
        let b = std::fs::read(&f).map_err(|_| gone)?;
        let at = req["at"].as_u64().unwrap_or(0) as usize;
        if at >= b.len() || b.len() < 24 {
            return Err("That part of the picture does not exist.".into());
        }
        let num = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        Ok(json!({"w": num(16), "h": num(20), "png": attach::base64(&b[at..(at + PIC_PIECE).min(b.len())]), "at": at, "of": b.len()}))
    }
    /// does a message of this chat (or one that waits in it) have this file?
    pub(crate) fn chat_has_file(&self, sid: &str, id: &str) -> bool {
        let mut c = self.lock();
        if c.by_sid.get(sid).and_then(|l| c.lives.get(l)).is_some_and(|l| l.attached.iter().any(|a| a == id)) || c.index["chats"][sid]["waiting"]["files"].as_array().is_some_and(|a| a.iter().any(|f| f == id)) {
            return true;
        }
        let row = self.list_sessions_locked(&mut c).into_iter().find(|r| r["id"] == json!(sid));
        drop(c);
        row.and_then(|r| r["file"].as_str().map(PathBuf::from)).is_some_and(|f| attach::ids_in(&crate::chats::file_msgs(&f)).iter().any(|x| x == id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_goes_to_a_device_without_a_place_on_this_pc() {
        let m = json!({"t": "user", "sid": "s", "text": "look", "seq": 4, "files": [
            {"id": "0123456789ab", "name": "a.jpg", "kind": "picture", "bytes": 5, "path": "D:\\secret\\a.jpg", "small": "D:\\secret\\small.png"},
            {"id": "0123456789ac", "name": "b.docx", "kind": "office", "bytes": 6, "path": "D:\\secret\\b.docx"}]});
        let e = for_app(&m);
        assert!(!e.to_string().contains("secret"));
        assert_eq!(e["files"], json!([{"id": "0123456789ab", "name": "a.jpg", "kind": "picture", "bytes": 5, "pic": true}, {"id": "0123456789ac", "name": "b.docx", "kind": "other", "bytes": 6, "pic": false}]));
        assert_eq!((str_of(&e, "words"), str_of(&e, "text")), ("look", "look\n\nAttached: a.jpg, b.docx"));
        let w = for_app(&json!({"t": "waiting", "waiting": {"text": "x", "files": m["files"]}, "back": {"text": "y", "files": m["files"]}}));
        assert!(!w.to_string().contains("secret") && w["back"]["files"][0]["pic"] == json!(true));
        let mut l = e.clone();
        for_app_locked(&mut l);
        assert!(l["files"].is_null() && l["seq"] == json!(4));
    }
    /// of a project that stays on this PC a device gets no file and no page; where the owner showed it there, the steps of its chats can be read (31 Dec 2026)
    #[test]
    fn a_shown_private_project_gives_its_steps_and_no_files() {
        let mut l = for_app(&json!({"t": "changed", "at": 5, "files": 2, "plus": 3, "minus": 1, "open": "clients/smith.html"}));
        for_app_locked(&mut l);
        assert!(l["open"].is_null() && l["files"] == json!(2) && l["plus"] == json!(3));
        let mut l = for_app(&json!({"t": "tool_end", "id": "t1", "name": "read", "text": "Dear Ann", "page": "p-1", "pics": [{"id": "x"}]}));
        for_app_locked(&mut l);
        assert!(l["text"] == json!("Dear Ann") && l["page"].is_null() && l["pics"].is_null());
    }

    #[test]
    fn what_was_said_stays_whole_and_the_rest_is_cut() {
        let long = "x".repeat(30_000);
        let a = for_app(&json!({"role": "assistant", "blocks": [{"type": "text", "text": long}, {"type": "thinking", "text": long}, {"type": "toolCall", "args": {"content": long}}]}));
        assert_eq!(str_of(&a["blocks"][0], "text").len(), 30_000);
        assert_eq!(str_of(&a["blocks"][1], "text").len(), TEXT_CAP + 3);
        assert_eq!(str_of(&a["blocks"][2]["args"], "content").len(), TEXT_CAP + 3);
        assert_eq!(str_of(&for_app(&json!({"role": "user", "text": long})), "text").len(), 30_000);
        assert_eq!(str_of(&for_app(&json!({"role": "toolResult", "text": long})), "text").len(), TEXT_CAP + 3);
    }

    #[test]
    fn pieces_of_a_page_join_to_the_page() {
        let t = "aé€😀".repeat(1000);
        let (mut at, mut got) = (0, String::new());
        while at < t.len() {
            let p = piece(&t, at, 7).unwrap();
            assert!(!p.is_empty() && p.len() <= 7);
            at += p.len();
            got.push_str(p);
        }
        assert_eq!(got, t);
        assert!(piece(&t, 2, 7).is_err() && piece(&t, t.len() + 1, 7).is_err());
    }
}
