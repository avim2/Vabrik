// Files that come from the owner's phone, or from another PC that controls this desk (phone.rs), for a message sent there.
//
// A file comes over the same encrypted link, in pieces ("upload": start, piece, done, drop), into <state>\attach\up-<number>\.
// When it is whole it is looked at like a file from the message box's + (attach::take), and it goes out with "send" or
// "new_session", which name it by its number. What a device may do here, and no more:
//   - send files for a project or a session that it may see (asked again when the message goes out);
//   - use only what it sent itself: a number belongs to the key of the device the file came from and is good for one
//     message. Another device's number, or the id of a file that is on this PC already, is as unknown as one that never was;
//   - give a file a name, never a place: attach::clean_name makes a plain name of whatever it says;
//   - learn what the model will get of the file ("files"). Nothing of the file itself goes back.
// A file that is not whole when its link ends is thrown away. One that never went out goes after a day, with its device,
// or when Vabrik starts again (attach::sweep). No limit on size but the room on this PC's drive.
use crate::attach;
use crate::core::Shared;
use crate::util::*;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// the most that one piece may hold
pub const PIECE: usize = 1 << 20;
/// what stays free on the drive: Vabrik itself has to be able to write
const ROOM: u64 = 100 << 20;
const DAY: u64 = 86_400_000;
const GONE: &str = "This file is not on the PC any more, or it did not come from this device. Attach it again.";

/// which device asks: its key's fingerprint (for the log), the key itself, and the link the request came through
pub struct Who<'a> {
    pub fp: &'a str,
    pub key: &'a str,
    pub cid: u64,
}
enum Is {
    Coming(std::fs::File),
    Reading,
    /// it is an attachment now (its info.json)
    Ready(Value),
    Bad(String),
}
pub(crate) struct Up {
    key: String,
    cid: u64,
    name: String,
    got: u64,
    is: Is,
    /// what is being done with it
    now: String,
    at: u64,
}
type Map = HashMap<String, Up>;
#[derive(Default)]
pub struct Uploads {
    m: Mutex<Map>,
}
impl Uploads {
    fn g(&self) -> std::sync::MutexGuard<'_, Map> {
        self.m.lock().unwrap_or_else(|e| e.into_inner())
    }
    #[cfg(test)]
    pub fn count(&self) -> usize {
        self.g().len()
    }
}

impl Shared {
    fn up_dir(&self, id: &str) -> PathBuf {
        attach::dir(&self.cfg).join(format!("up-{}", id))
    }
    /// a file that is not wanted any more: what is there of it goes (one that is being read is thrown away by its reader)
    fn up_throw(&self, id: &str, u: Up) {
        match u.is {
            Is::Coming(f) => {
                drop(f);
                let _ = std::fs::remove_dir_all(self.up_dir(id));
            }
            Is::Ready(a) => attach::drop_one(&self.cfg, str_of(&a, "id")),
            Is::Reading | Is::Bad(_) => {}
        }
    }
    fn up_throw_where(&self, f: impl Fn(&Up) -> bool) -> Vec<String> {
        let out: Vec<(String, Up)> = self.phones.up.g().extract_if(|_, u| f(u)).collect();
        out.into_iter()
            .map(|(id, u)| {
                let n = u.name.clone();
                self.up_throw(&id, u);
                n
            })
            .collect()
    }

    /// one "upload" request. The caller has asked whether the device may see what it is for ("start")
    pub(crate) fn up_request(self: &Arc<Self>, who: &Who, req: &Value, bytes: &[u8]) -> Result<Value, String> {
        let id = str_of(req, "id");
        let r = match str_of(req, "step") {
            "start" => self.up_start(who, str_of(req, "name"), req["bytes"].as_u64()),
            "piece" => self.up_piece(who, id, req["at"].as_u64(), bytes),
            "done" => self.up_done(who, id, req["bytes"].as_u64()),
            "drop" => {
                let u = { self.phones.up.g().extract_if(|k, u| k == id && u.key == who.key).next() };
                if let Some((id, u)) = u {
                    self.up_throw(&id, u);
                }
                Ok(json!({}))
            }
            _ => Err("The steps of an upload are start, piece, done and drop.".into()),
        };
        if let Err(e) = &r {
            self.phone_log(who.fp, "upload", false, format!("refused a file: {}", e));
        }
        r
    }

    /// `bytes`: how much it will be, as far as the device knows (Android is told by other apps, and they may be wrong)
    fn up_start(&self, who: &Who, name: &str, bytes: Option<u64>) -> Result<Value, String> {
        let old = now_ms().saturating_sub(DAY);
        self.up_throw_where(|u| u.at < old);
        let name = attach::clean_name(name);
        self.up_room(&name, bytes.unwrap_or(0))?;
        let id = rand_hex(8);
        let d = self.up_dir(&id);
        std::fs::create_dir_all(&d).map_err(|e| format!("{} could not be kept on the PC: {}", name, e))?;
        let f = match std::fs::File::create(d.join(&name)) {
            Ok(f) => f,
            Err(e) => {
                let _ = std::fs::remove_dir_all(&d);
                return Err(format!("{} could not be kept on the PC: {}", name, e));
            }
        };
        self.phones.up.g().insert(id.clone(), Up { key: who.key.into(), cid: who.cid, name: name.clone(), got: 0, is: Is::Coming(f), now: String::new(), at: now_ms() });
        Ok(json!({"id": id, "name": name, "piece": PIECE}))
    }
    fn up_room(&self, name: &str, more: u64) -> Result<(), String> {
        match crate::install::free(&attach::dir(&self.cfg)) {
            Some(free) if free < more.saturating_add(ROOM) => Err(format!("There is no room for {} on the PC: {} more are needed, and its drive has {} free.", name, attach::size(more), attach::size(free))),
            _ => Ok(()),
        }
    }

    fn up_piece(&self, who: &Who, id: &str, at: Option<u64>, bytes: &[u8]) -> Result<Value, String> {
        let mut g = self.phones.up.g();
        let u = g.get_mut(id).filter(|u| u.key == who.key).ok_or(GONE)?;
        let Is::Coming(f) = &mut u.is else { return Err(format!("{} is on the PC already.", u.name)) };
        let len = bytes.len() as u64;
        let r = if bytes.len() > PIECE {
            Err(format!("A piece of {} is too big.", u.name))
        } else if at != Some(u.got) {
            Err(format!("A piece of {} is missing. Send it again.", u.name))
        } else {
            self.up_room(&u.name, len).and_then(|_| std::io::Write::write_all(f, bytes).map_err(|e| format!("{} could not be kept on the PC: {}", u.name, e)))
        };
        if let Err(e) = r {
            let u = g.remove(id);
            drop(g);
            if let Some(u) = u {
                self.up_throw(id, u);
            }
            return Err(e);
        }
        u.got += len;
        Ok(json!({"got": u.got}))
    }

    /// the file is whole, if as much came as the device read of it (`bytes`): it is looked at, away from the link (speech in
    /// a long recording takes minutes)
    fn up_done(self: &Arc<Self>, who: &Who, id: &str, bytes: Option<u64>) -> Result<Value, String> {
        let mut g = self.phones.up.g();
        let u = g.get_mut(id).filter(|u| u.key == who.key).ok_or(GONE)?;
        if !matches!(u.is, Is::Coming(_)) {
            return Ok(json!({}));
        }
        if bytes != Some(u.got) {
            let e = format!("{} did not come whole: {} of {}. Send it again.", u.name, attach::size(u.got), attach::size(bytes.unwrap_or(0)));
            let u = g.remove(id);
            drop(g);
            if let Some(u) = u {
                self.up_throw(id, u);
            }
            return Err(e);
        }
        u.is = Is::Reading;
        u.now = "Reading".into();
        let (name, got) = (u.name.clone(), u.got);
        drop(g);
        self.phone_log(who.fp, "upload", true, format!("sent the file {} ({})", name, attach::size(got)));
        let (me, id) = (self.clone(), id.to_string());
        std::thread::spawn(move || {
            let now = |s: &str| {
                if let Some(u) = me.phones.up.g().get_mut(&id) {
                    u.now = s.into();
                }
            };
            let d = me.up_dir(&id);
            let r = attach::take(&me.cfg, &d.join(&name), me.attach_gpu(), &now);
            let _ = std::fs::remove_dir_all(&d);
            let left = match me.phones.up.g().get_mut(&id) {
                Some(u) => {
                    u.is = match r {
                        Ok(a) => Is::Ready(a),
                        Err(e) => Is::Bad(e),
                    };
                    None
                }
                None => r.ok(),
            };
            // (it was taken off while it was being read, or its device was removed)
            if let Some(a) = left {
                attach::drop_one(&me.cfg, str_of(&a, "id"));
            }
        });
        Ok(json!({}))
    }

    /// a file this device sent and has not used yet, as an attachment (its info.json)
    pub(crate) fn up_info(&self, who: &Who, id: &str) -> Result<Value, String> {
        match self.phones.up.g().get(id).filter(|u| u.key == who.key).map(|u| &u.is) {
            Some(Is::Ready(a)) => Ok(a.clone()),
            Some(_) => Err("This file is not ready yet.".into()),
            None => Err(GONE.into()),
        }
    }
    /// where the device's files stand, and what a model that can take `can` will get of each, in the words the message box on
    /// this PC uses
    pub(crate) fn up_list(&self, who: &Who, can: &attach::Can, ids: &Value) -> Value {
        let g = self.phones.up.g();
        let rows: Vec<(&str, Option<&Up>)> = ids.as_array().into_iter().flatten().filter_map(Value::as_str).map(|i| (i, g.get(i).filter(|u| u.key == who.key))).collect();
        let infos: Vec<Value> = rows.iter().filter_map(|(_, u)| if let Is::Ready(a) = &u.as_ref()?.is { Some(a.clone()) } else { None }).collect();
        let mut plan = attach::plan(&infos, can).into_iter();
        let one = |(id, u): &(&str, Option<&Up>)| match u.map(|u| (&u.is, u)) {
            None => json!({"id": id, "state": "gone", "say": GONE}),
            Some((Is::Coming(_), u)) => json!({"id": id, "state": "coming", "got": u.got}),
            Some((Is::Reading, u)) => json!({"id": id, "state": "reading", "now": u.now}),
            Some((Is::Bad(e), _)) => json!({"id": id, "state": "bad", "say": e}),
            Some((Is::Ready(a), _)) => {
                let (_, say, good) = plan.next().unwrap_or((attach::Give::Name, String::new(), true));
                json!({"id": id, "state": "ready", "name": a["name"], "line": attach::what(a), "say": say, "good": good})
            }
        };
        json!({"list": rows.iter().map(one).collect::<Vec<_>>()})
    }

    /// the files a message names, by the device's own numbers: taken off the list, since a number is good for one message
    pub(crate) fn up_claim(&self, who: &Who, files: &Value) -> Result<Vec<(String, Up)>, String> {
        let want: Vec<&str> = match files {
            Value::Null => return Ok(vec![]),
            Value::Array(a) => a.iter().map(|x| x.as_str().unwrap_or("")).collect(),
            _ => return Err("The files of a message are a list of numbers.".into()),
        };
        let mut g = self.phones.up.g();
        for (i, id) in want.iter().enumerate() {
            let u = g.get(*id).filter(|u| u.key == who.key && !want[..i].contains(id)).ok_or(GONE)?;
            match &u.is {
                Is::Ready(_) => {}
                Is::Bad(e) => return Err(e.clone()),
                _ => return Err(format!("{} is not ready yet.", u.name)),
            }
        }
        Ok(want.iter().filter_map(|id| g.remove_entry(*id)).collect())
    }
    /// the message did not go: its files can go with the next try
    pub(crate) fn up_back(&self, l: Vec<(String, Up)>) {
        self.phones.up.g().extend(l);
    }

    /// a link ended: what had not come whole over it is thrown away
    pub(crate) fn up_link_ended(&self, who: &Who) {
        for n in self.up_throw_where(|u| u.cid == who.cid && matches!(u.is, Is::Coming(_))) {
            self.phone_log(who.fp, "upload", false, format!("the file {} did not come whole: the link ended", n));
        }
    }
    /// a device was removed: nothing it sent and did not use stays
    pub(crate) fn up_forget(&self, key: &str) {
        self.up_throw_where(|u| u.key == key);
    }
}
/// the attachments' own ids, for the message
pub(crate) fn ids_of(l: &[(String, Up)]) -> Vec<String> {
    l.iter().filter_map(|(_, u)| if let Is::Ready(a) = &u.is { Some(str_of(a, "id").to_string()) } else { None }).collect()
}
pub(crate) fn names_of(l: &[(String, Up)]) -> String {
    if l.is_empty() { String::new() } else { format!(" (with {})", l.iter().map(|(_, u)| u.name.as_str()).collect::<Vec<_>>().join(", ")) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::nodes::CodeFor;
    use crate::nodes::tests::{Desk, until};
    use odlink::{Direct, Keys, PcPin, PhoneSession};
    use std::path::Path;

    /// a desk with one project (and a session in it) that devices may see, and one in a folder that is hidden from them
    fn desk() -> Desk {
        let d = Desk::new("A");
        for (id, sid, at) in [("p-1", "s-1", "proj"), ("p-2", "s-2", "roots/prog")] {
            let f = d.dir.join(at);
            std::fs::create_dir_all(&f).unwrap();
            d.be.lock().projects.recs.insert(id.into(), json!({"id": id, "name": id, "folder": f.to_string_lossy(), "sessions": [sid]}));
        }
        d
    }
    fn pair(d: &Desk, name: &str) -> (Keys, PcPin) {
        d.phone(name, &d.code(CodeFor::Control)).unwrap()
    }
    fn link(d: &Desk, k: &(Keys, PcPin)) -> PhoneSession {
        PhoneSession::connect(&Direct { addr: d.addr.clone() }, &k.0, &k.1, Arc::new(|| {})).unwrap()
    }
    fn up(s: &PhoneSession, a: Value, b: &[u8]) -> Result<Value, String> {
        s.call_with("upload", a, b, 10_000)
    }
    fn start(s: &PhoneSession, name: &str, bytes: usize) -> Result<String, String> {
        up(s, json!({"step": "start", "sid": "s-1", "name": name, "bytes": bytes}), &[]).map(|v| str_of(&v, "id").to_string())
    }
    fn send(s: &PhoneSession, name: &str, b: &[u8], piece: usize) -> Result<String, String> {
        let id = start(s, name, b.len())?;
        for (i, c) in b.chunks(piece).enumerate() {
            up(s, json!({"step": "piece", "id": id, "at": i * piece}), c)?;
        }
        up(s, json!({"step": "done", "id": id, "bytes": b.len()}), &[])?;
        Ok(id)
    }
    fn state(s: &PhoneSession, id: &str) -> Value {
        s.call("files", json!({"sid": "s-1", "ids": [id]}), 5000).unwrap()["list"][0].clone()
    }
    fn ready(s: &PhoneSession, id: &str) -> Value {
        assert!(until(20_000, || !["coming", "reading"].contains(&str_of(&state(s, id), "state"))));
        state(s, id)
    }
    /// what is in the attachments' folder: (on its way in, taken in)
    fn there(d: &Desk) -> (usize, Vec<Value>) {
        let l: Vec<String> = std::fs::read_dir(attach::dir(&d.be.cfg)).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        (l.iter().filter(|n| n.starts_with("up-")).count(), l.iter().filter_map(|n| attach::info(&d.be.cfg, n)).collect())
    }
    fn logged(d: &Desk, ok: bool, what: &str) -> bool {
        d.be.phone_log_read(200).iter().any(|e| e["ok"] == json!(ok) && str_of(e, "text").contains(what))
    }

    #[test]
    fn a_file_comes_in_pieces_and_is_looked_at_like_any_other() {
        let d = desk();
        let s = link(&d, &pair(&d, "P"));
        assert!(s.hello["can"].as_array().unwrap().contains(&json!("files")));
        let text = "a line of the file\n".repeat(60_000);
        let id = send(&s, "long.txt", text.as_bytes(), 300_000).unwrap();
        let v = ready(&s, &id);
        assert_eq!((str_of(&v, "state"), str_of(&v, "name"), str_of(&v, "line")), ("ready", "long.txt", "1.1 MB"));
        let (coming, l) = there(&d);
        assert_eq!((coming, l.len()), (0, 1));
        assert_eq!(std::fs::read_to_string(str_of(&l[0], "path")).unwrap(), text);
        // the sentence is the one that the message box here shows; neither the place nor the file's own id leaves
        let can = d.be.attach_can(Some("s-1"));
        assert_eq!(v["say"], json!(attach::plan(&l, &can)[0].1));
        assert!(!v.to_string().contains(str_of(&l[0], "id")) && !v.to_string().contains("attach\\"));
        assert!(logged(&d, true, "sent the file long.txt (1.1 MB)"));
        // one that cannot be read says why, and leaves nothing
        let id = send(&s, "bad.png", b"\x89PNG\r\n\x1a\nnot a picture", 100).unwrap();
        let v = ready(&s, &id);
        assert!(v["state"] == json!("bad") && !str_of(&v, "say").is_empty(), "{}", v);
        assert_eq!((there(&d).0, there(&d).1.len()), (0, 1));
    }

    /// "Send again" names the files of the message that did not go. They wait with it on the PC, and are not looked for among the new ones
    #[test]
    fn a_message_that_did_not_go_goes_again_with_its_files() {
        let d = desk();
        let s = link(&d, &pair(&d, "P"));
        d.be.lock().index["chats"]["s-1"] = json!({"waiting": {"text": "Look at it", "files": ["f-1"], "failed": true}});
        let go = |f: &str| s.call("send", json!({"sid": "s-1", "text": "Look at it", "files": [f]}), 5000);
        assert!(go("f-2").is_err_and(|e| e.contains(GONE)));
        assert!(!go("f-1").is_err_and(|e| e.contains(GONE)));
    }
    #[test]
    fn a_device_sends_files_only_for_what_it_may_see() {
        let d = desk();
        let s = link(&d, &pair(&d, "P"));
        // (what is not there is said to be gone, not hidden)
        let (hid, gone) = ("hidden", "not there any more");
        for (to, why) in [(json!({"sid": "s-2"}), hid), (json!({"pid": "p-2"}), hid), (json!({"sid": "s-9"}), gone), (json!({"pid": "p-9"}), gone), (json!({}), gone)] {
            let mut a = to.clone();
            a["step"] = json!("start");
            a["name"] = json!("a.txt");
            assert!(up(&s, a, &[]).is_err_and(|e| e.contains(why)), "{}", to);
            let mut a = to.clone();
            a["ids"] = json!([]);
            assert!(s.call("files", a, 5000).is_err_and(|e| e.contains(why)), "{}", to);
        }
        assert!(logged(&d, false, "hidden on other devices"));
        // hidden after the file came: the message is refused, with the file
        let id = send(&s, "a.txt", b"a", 10).unwrap();
        ready(&s, &id);
        d.be.project_phone_set("p-1", false).unwrap();
        assert!(s.call("send", json!({"sid": "s-1", "text": "x", "files": [id]}), 5000).is_err_and(|e| e.contains("hidden")));
        assert!(s.call("new_session", json!({"pid": "p-1", "text": "x", "files": [id]}), 5000).is_err_and(|e| e.contains("hidden")));
        assert_eq!(d.be.phones.up.count(), 1);
        d.be.project_phone_set("p-1", true).unwrap();
        d.be.project_phone_set("p-2", true).unwrap();
        assert!(up(&s, json!({"step": "start", "sid": "s-2", "name": "a.txt"}), &[]).is_ok());
    }

    #[test]
    fn a_device_uses_only_what_it_sent_itself() {
        let d = desk();
        let (p, q) = (link(&d, &pair(&d, "P")), link(&d, &pair(&d, "Q")));
        let done = send(&p, "mine.txt", b"mine", 10).unwrap();
        ready(&p, &done);
        let half = start(&p, "half.txt", 4).unwrap();
        let own = str_of(&there(&d).1[0], "id").to_string();
        std::fs::write(d.dir.join("proj").join("on-the-pc.txt"), "a file of the PC").unwrap();
        let place = d.dir.join("proj").join("on-the-pc.txt").to_string_lossy().into_owned();
        // another device's file, a file that is on this PC already by its own id, a place, and what is no list
        for (s, id) in [(&q, done.as_str()), (&q, half.as_str()), (&p, own.as_str()), (&p, place.as_str()), (&p, "..\\x"), (&p, "")] {
            assert_eq!(state(s, id)["state"], json!("gone"), "{}", id);
            for (op, to) in [("send", "sid"), ("new_session", "pid")] {
                let r = s.call(op, json!({to: if to == "sid" { "s-1" } else { "p-1" }, "text": "x", "files": [id]}), 5000);
                assert!(r.as_ref().is_err_and(|e| e == GONE), "{} {} {:?}", op, id, r);
            }
        }
        assert!(p.call("send", json!({"sid": "s-1", "text": "x", "files": done}), 5000).is_err_and(|e| e.contains("list")));
        assert!(p.call("send", json!({"sid": "s-1", "text": "x", "files": [done, done]}), 5000).is_err_and(|e| e == GONE));
        assert!(p.call("send", json!({"sid": "s-1", "text": "x", "files": [half]}), 5000).is_err_and(|e| e.contains("not ready")));
        for step in ["piece", "done", "drop"] {
            let _ = up(&q, json!({"step": step, "id": half, "at": 0}), b"evil");
            let _ = up(&q, json!({"step": step, "id": done, "at": 0}), b"evil");
        }
        assert_eq!((state(&p, &done)["state"].clone(), state(&p, &half)["got"].clone()), (json!("ready"), json!(0)));
        assert!(logged(&d, false, "refused a file: ") && logged(&d, false, "could not send to s-1"));
        // a number is good for one message; one that did not go has its files again
        let key = str_of(&d.be.phone_peers()[0], "public").to_string();
        let who = Who { fp: "x", key: &key, cid: 0 };
        let l = d.be.up_claim(&who, &json!([done])).unwrap();
        assert_eq!((ids_of(&l), names_of(&l)), (vec![own], " (with mine.txt)".to_string()));
        assert!(d.be.up_claim(&who, &json!([done])).is_err());
        d.be.up_back(l);
        assert!(d.be.up_claim(&who, &json!([done])).is_ok());
    }

    #[test]
    fn a_device_gives_a_file_a_name_and_no_place() {
        let d = desk();
        let s = link(&d, &pair(&d, "P"));
        let before: Vec<_> = std::fs::read_dir(&d.dir).unwrap().flatten().map(|e| e.file_name()).collect();
        for (n, is) in [("..\\..\\..\\out.txt", ".._.._.._out.txt"), ("C:\\out.txt", "C__out.txt"), ("//server/share/x", "__server_share_x"), ("CON", "_CON"), ("info.json", "info.json"), ("", "file"), ("a.txt:b", "a.txt_b")] {
            let id = send(&s, n, b"words", 10).unwrap();
            assert_eq!(ready(&s, &id)["name"], json!(is));
        }
        let (coming, l) = there(&d);
        assert_eq!((coming, l.len()), (0, 7));
        for a in &l {
            let p = Path::new(str_of(a, "path"));
            assert!(p.starts_with(attach::dir(&d.be.cfg)) && p.components().all(|c| !matches!(c, std::path::Component::ParentDir)));
            assert_eq!(std::fs::read_to_string(p).unwrap(), "words");
        }
        assert_eq!(before, std::fs::read_dir(&d.dir).unwrap().flatten().map(|e| e.file_name()).collect::<Vec<_>>());
    }

    #[test]
    fn a_file_that_did_not_come_whole_leaves_nothing() {
        let d = desk();
        let k = pair(&d, "P");
        let s = link(&d, &k);
        let kept = send(&s, "kept.txt", b"kept", 10).unwrap();
        ready(&s, &kept);
        // out of order, too big a piece, too little: refused in words, and the upload ends there
        let bad: [(usize, u64, Vec<u8>, &str); 3] = [(8, 4, vec![1; 4], "missing"), (PIECE * 2, 0, vec![1; PIECE + 1], "too big"), (8, 0, vec![1; 4], "whole: 4 bytes of 8")];
        for (size, at, b, why) in bad {
            let id = start(&s, "part.bin", size).unwrap();
            let r = up(&s, json!({"step": "piece", "id": id, "at": at}), &b).and_then(|_| up(&s, json!({"step": "done", "id": id, "bytes": size}), &[]));
            assert!(r.as_ref().is_err_and(|e| e.contains(why)), "{} {:?}", why, r);
            assert_eq!((state(&s, &id)["state"].clone(), there(&d).0), (json!("gone"), 0));
            assert!(logged(&d, false, why));
        }
        // taken off by its device
        let id = start(&s, "off.bin", 8).unwrap();
        up(&s, json!({"step": "drop", "id": id}), &[]).unwrap();
        assert_eq!(there(&d).0, 0);
        // the link ends in the middle: that file goes, one that was whole is there when the device comes back
        let id = start(&s, "cut.bin", 8).unwrap();
        up(&s, json!({"step": "piece", "id": id, "at": 0}), &[1; 4]).unwrap();
        assert_eq!(there(&d).0, 1);
        s.close();
        assert!(until(5000, || there(&d).0 == 0 && d.be.phones.up.count() == 1));
        assert!(until(2000, || logged(&d, false, "cut.bin did not come whole")));
        let s = link(&d, &k);
        assert_eq!((state(&s, &id)["state"].clone(), state(&s, &kept)["state"].clone()), (json!("gone"), json!("ready")));
        // its device is removed: nothing of it stays
        start(&s, "half.bin", 8).unwrap();
        let id = str_of(&d.be.phone_peers()[0], "id").to_string();
        d.be.phone_remove(&id).unwrap();
        assert!(until(5000, || there(&d) == (0, vec![]) && d.be.phones.up.count() == 0));
    }

    /// an app from before files: a message without them is a message, not a refusal about files
    #[test]
    fn an_older_app_works_as_before() {
        let d = desk();
        let s = link(&d, &pair(&d, "P"));
        for a in [json!({"sid": "s-1", "text": "x"}), json!({"sid": "s-1", "text": "x", "files": []})] {
            let e = s.call("send", a, 20_000).unwrap_err();
            assert!(!e.contains("file") || e.contains("session"), "{}", e);
        }
        assert_eq!(s.call("new_session", json!({"pid": "p-1", "text": " "}), 5000).unwrap_err(), "Write the first message for the architect.");
    }
}
