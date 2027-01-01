//! The models that lie on this PC: how much room each one takes, what uses it, and taking one away again. `updates\away.py` knows the files and deletes
//! them; here is what the PC and the phone say about each of them, in the same words, and what has to be true before a file goes. Nothing of this ever
//! happens by itself: it is one press of the owner, and a second one that says how much goes.
use crate::core::Shared;
use crate::util::str_of;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

fn list(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
/// 15.5 GB, 890 MB
pub fn gb(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= 99.95e9 {
        format!("{:.0} GB", b / 1e9)
    } else if b >= 0.95e9 {
        format!("{:.1} GB", b / 1e9)
    } else {
        format!("{:.0} MB", (b / 1e6).ceil())
    }
}
fn many(n: usize, one: &str) -> String {
    if n == 1 { format!("1 {}", one) } else { format!("{} {}s", n, one) }
}
/// what one row says under its name. `m`: a row of `local` with `roles`, `chats`, `loaded` in it
fn say(m: &Value) -> String {
    let mut l = vec![];
    let more: Vec<&str> = list(&m["names"]).iter().skip(1).filter_map(Value::as_str).collect();
    if !more.is_empty() {
        l.push(format!("With it goes: {}.", more.join("; ")));
    }
    match str_of(m, "makes") {
        "pictures" => l.push("Makes pictures.".into()),
        "videos" => l.push("Makes videos.".into()),
        _ => {}
    }
    if m["loose"] == json!(true) {
        l.push("No model in your list uses this file.".into());
    } else if m["there"] == json!(false) {
        l.push("Its file is gone from this PC.".into());
    } else if m["stays"] == json!(true) {
        l.push("Its file lies outside Vabrik's models folder: it stays there, only the entry goes.".into());
    }
    if let Some(n) = m["shared"].as_u64().filter(|n| *n > 0) {
        l.push(format!("It shares {} with another model; that part stays.", gb(n)));
    }
    let used: Vec<String> = [("roles", "role"), ("chats", "chat")].iter().filter_map(|(k, t)| m[*k].as_u64().filter(|n| *n > 0).map(|n| many(n as usize, t))).collect();
    if !used.is_empty() {
        l.push(format!("Used by {}; without it, choose another model there.", used.join(" and ")));
    }
    if m["loaded"] == json!(true) {
        l.push("Loaded right now.".into());
    }
    l.join(" ")
}
/// the same for a line in a list: only what tells it from the others
pub fn brief(m: &Value) -> String {
    if m["loose"] == json!(true) {
        return "No model in your list uses this file".into();
    }
    if m["there"] == json!(false) {
        return "Its file is gone from this PC".into();
    }
    let used: Vec<String> = [("roles", "role"), ("chats", "chat")].iter().filter_map(|(k, t)| m[*k].as_u64().filter(|n| *n > 0).map(|n| many(n as usize, t))).collect();
    let l: Vec<String> = [(m["loaded"] == json!(true)).then(|| "Loaded now".to_string()), (!used.is_empty()).then(|| format!("Used by {}", used.join(" and ")))].into_iter().flatten().collect();
    l.join(". ")
}
/// what the button is called, and what the second press says
pub fn words(m: &Value) -> (&'static str, String) {
    if m["stays"] == json!(true) || m["there"] == json!(false) { ("Take off", "Yes, take it off".into()) } else { ("Delete", format!("Yes, delete {}", gb(m["size"].as_u64().unwrap_or(0)))) }
}
/// how full the drive of the models is: "91 GB free of 1,863 GB", and the full part of it
pub fn space(v: &Value) -> Option<(String, f64)> {
    let (free, all) = (v["freeGb"].as_f64()?, v["diskGb"].as_f64().filter(|a| *a > 0.0)?);
    Some((format!("{:.0} GB free of {:.0} GB", free, all), (1.0 - free / all).clamp(0.0, 1.0)))
}

impl Shared {
    /// the rows get what only the program knows: who uses a model, whether it is loaded, and the words for it
    pub(crate) fn models_dress(&self, v: &mut Value) {
        let local = |m: &Value, ids: &[String]| str_of(m, "provider") == "local" && ids.iter().any(|i| i == str_of(m, "id"));
        let up = self.cpu_up();
        let Some(rows) = v["local"].as_array_mut() else { return };
        let c = self.lock();
        for m in rows {
            let ids: Vec<String> = list(&m["cards"]).iter().filter_map(Value::as_str).map(String::from).collect();
            let of = |r: &Value| [&r["architect"], &r["dispatcher"]].into_iter().filter(|x| local(x, &ids)).count() + list(&r["roster"]).iter().filter(|x| local(&x["model"], &ids) || local(&x["helpers"], &ids)).count();
            m["roles"] = json!(c.projects.recs.values().map(of).sum::<usize>());
            m["chats"] = json!(c.index["chats"].as_object().map(|o| o.values().filter(|x| local(&x["model"], &ids)).count()).unwrap_or(0));
            m["loaded"] = json!(c.running() && c.model.card_id.as_ref().is_some_and(|i| ids.contains(i)) || ids.iter().any(|i| up.contains(i)));
            m["name"] = json!(list(&m["names"]).first().and_then(Value::as_str).unwrap_or("A model"));
            m["say"] = json!(say(m));
        }
    }
    /// the owner's press: the model leaves the list and its files are deleted. One that is loaded is unloaded first; one that is answering is not
    pub fn model_away(self: &Arc<Self>, key: &str) -> Result<(), String> {
        let v = self.updates_view();
        let m = list(&v["local"]).iter().find(|m| str_of(m, "key") == key && !key.is_empty()).cloned().ok_or("This model is not here any more.")?;
        let ids: Vec<String> = list(&m["cards"]).iter().filter_map(Value::as_str).map(String::from).collect();
        let name = str_of(&m, "name").to_string();
        let busy = {
            let c = self.lock();
            c.lives.values().any(|l| l.streaming && l.card_id.as_ref().is_some_and(|i| ids.contains(i)))
        };
        if busy || self.sched_holds(&ids) {
            return Err(format!("{} is at work right now. Stop that or wait for its end, then delete it.", name));
        }
        // (first whether anything else is going on: a model is not unloaded for a press that comes to nothing)
        if let Some(j) = self.updates_job().as_object().filter(|j| j["auto"] != json!(true)) {
            return Err(format!("One thing at a time: {}.", j["what"].as_str().unwrap_or("something else is going on")));
        }
        for i in self.cpu_up().iter().filter(|i| ids.contains(i)) {
            self.cpu_stop(i)?;
        }
        let mine = |s: &Self| {
            let c = s.lock();
            (c.running() || c.model.owned) && c.model.card_id.as_ref().is_some_and(|i| ids.contains(i))
        };
        if mine(self) {
            self.stop_model();
            let end = std::time::Instant::now() + Duration::from_secs(20);
            while mine(self) {
                if std::time::Instant::now() > end {
                    return Err(format!("{} could not be unloaded, so nothing was deleted.", name));
                }
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        self.updates_run(&["away", key], false, false, &format!("{} {}", if words(&m).0 == "Delete" { "Deleting" } else { "Taking off" }, name))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_row_says_what_goes_and_what_stays() {
        let m = json!({"names": ["Swift, one", "Swift, four"], "size": 15_537_914_080u64, "shared": 41_863_739_744u64, "there": true, "roles": 1, "chats": 5, "loaded": true});
        assert_eq!(say(&m), "With it goes: Swift, four. It shares 41.9 GB with another model; that part stays. Used by 1 role and 5 chats; without it, choose another model there. Loaded right now.");
        assert_eq!(words(&m), ("Delete", "Yes, delete 15.5 GB".into()));
        let m = json!({"names": ["Mine"], "size": 5_000_000_000u64, "there": true, "stays": true});
        assert_eq!((say(&m).as_str(), words(&m).0), ("Its file lies outside Vabrik's models folder: it stays there, only the entry goes.", "Take off"));
        assert_eq!((gb(902_822_048), gb(1_049_615_680), gb(300_000_000_000)), ("903 MB".into(), "1.0 GB".into(), "300 GB".into()));
        assert_eq!(space(&json!({"freeGb": 91, "diskGb": 1863})).unwrap().0, "91 GB free of 1863 GB");
        assert!(space(&json!({"freeGb": 91})).is_none());
    }
}
