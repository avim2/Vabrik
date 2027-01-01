// What the phone keeps, in the app's private storage (Android: the app's internal data folder, readable by this app
// only; the simulator: its --state folder): this phone's key pair, and the paired PCs (address, pinned key, name, relay, and what
// each could do last), one of which is open; and what is written in the boxes and was not sent yet, for each PC.
// The same store serves a PC that controls another PC's desk (controller_main in lib.rs).
use crate::palette::Look;
use odlink::{Keys, PcPin, RelayInfo};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;

pub struct Store {
    dir: PathBuf,
}

fn read(p: &PathBuf) -> Option<Value> {
    std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str(&t).ok())
}
fn write(p: &PathBuf, v: &Value) {
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    // written whole and then renamed, so a crash never leaves half a key file
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, serde_json::to_vec_pretty(v).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, p);
    }
}

impl Store {
    pub fn new(dir: PathBuf) -> Store {
        let _ = std::fs::create_dir_all(&dir);
        Store { dir }
    }
    /// this phone's identity: made once, kept; the private half never leaves this file or the encrypted link's handshake
    pub fn keys(&self) -> Keys {
        let f = self.dir.join("identity.json");
        if let Some(v) = read(&f) {
            let p = v["public"].as_str().and_then(odlink::unhex);
            let k = v["private"].as_str().and_then(odlink::unhex);
            if let (Some(public), Some(private)) = (p, k) {
                if public.len() == 32 && private.len() == 32 {
                    return Keys { public, private };
                }
            }
        }
        // (one that is there and cannot be read is kept beside the new one: every PC knows this device by it)
        if f.exists() {
            let _ = std::fs::rename(&f, self.dir.join("identity-unread.json"));
        }
        let (public, private) = odlink::keypair();
        write(&f, &json!({"public": odlink::hex(&public), "private": odlink::hex(&private), "note": "This phone's Vabrik key. Removing this file makes a new identity: pair again."}));
        Keys { public, private }
    }
    pub fn name(&self) -> String {
        read(&self.dir.join("settings.json")).and_then(|v| v["name"].as_str().map(String::from)).filter(|s| !s.is_empty()).unwrap_or_else(|| "My phone".into())
    }
    pub fn set_name(&self, name: &str) {
        let f = self.dir.join("settings.json");
        let mut v = read(&f).filter(Value::is_object).unwrap_or(json!({}));
        v["name"] = json!(name.trim().chars().take(40).collect::<String>());
        write(&f, &v);
    }
    /// the look of the PC that was open last, so that the app begins in its colours, also without a link
    pub fn look(&self) -> Look {
        read(&self.dir.join("settings.json")).map(|v| Look::from_json(&v["look"])).unwrap_or_default()
    }
    pub fn set_look(&self, l: &Look) {
        let f = self.dir.join("settings.json");
        let mut v = read(&f).filter(Value::is_object).unwrap_or(json!({}));
        v["look"] = l.json();
        write(&f, &v);
    }
    /// the menu stands beside the page where there is room for both; None: this device never had the room
    pub fn columns(&self) -> Option<bool> {
        read(&self.dir.join("settings.json"))?["columns"].as_bool()
    }
    pub fn set_columns(&self, on: bool) {
        let f = self.dir.join("settings.json");
        let mut v = read(&f).filter(Value::is_object).unwrap_or(json!({}));
        v["columns"] = json!(on);
        write(&f, &v);
    }
    /// true the first time it is asked about `what`, and never again on this phone
    pub fn first(&self, what: &str) -> bool {
        let f = self.dir.join("settings.json");
        let mut v = read(&f).filter(Value::is_object).unwrap_or(json!({}));
        if v["once"][what] == json!(true) {
            return false;
        }
        if !v["once"].is_object() {
            v["once"] = json!({});
        }
        v["once"][what] = json!(true);
        write(&f, &v);
        true
    }
    /// this phone was paired and its key is gone: its PCs do not know the new one. True until one is paired again
    pub fn stranger(&self) -> bool {
        self.dir.join("identity-unread.json").exists() && self.pc().is_some()
    }
    pub fn known(&self) {
        let _ = std::fs::remove_file(self.dir.join("identity-unread.json"));
    }
    /// what is written in the boxes of this PC's pages
    pub fn drafts(&self, pc: &[u8]) -> HashMap<String, String> {
        let v = read(&self.dir.join("drafts.json")).unwrap_or_default();
        v[odlink::hex(pc)].as_object().into_iter().flatten().filter_map(|(k, t)| Some((k.clone(), t.as_str()?.to_string()))).collect()
    }
    pub fn set_drafts(&self, pc: &[u8], l: &HashMap<String, String>) {
        let f = self.dir.join("drafts.json");
        let mut v = read(&f).filter(Value::is_object).unwrap_or(json!({}));
        let l: serde_json::Map<String, Value> = l.iter().filter(|(_, t)| !t.trim().is_empty()).map(|(k, t)| (k.clone(), json!(t))).collect();
        if l.is_empty() {
            v.as_object_mut().map(|m| m.remove(&odlink::hex(pc)));
        } else {
            v[odlink::hex(pc)] = Value::Object(l);
        }
        write(&f, &v);
    }
    /// what the open PC could do when it was last connected (net.rs, can)
    pub fn could(&self) -> Vec<String> {
        let v = self.all();
        let x = v["list"].as_array().into_iter().flatten().find(|x| x["public"] == v["open"]).map(|x| x["can"].clone()).unwrap_or_default();
        x.as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect()
    }
    pub fn set_could(&self, pc: &[u8], can: &[String]) {
        let mut v = self.all();
        let k = json!(odlink::hex(pc));
        if let Some(x) = v["list"].as_array_mut().into_iter().flatten().find(|x| x["public"] == k) {
            x["can"] = json!(can);
            self.put(&v);
        }
    }
    fn all(&self) -> Value {
        // up to 0.2.0 there was one PC, in pc.json
        read(&self.dir.join("pcs.json")).filter(Value::is_object).unwrap_or_else(|| {
            let old = read(&self.dir.join("pc.json"));
            json!({"open": old.as_ref().map(|o| o["public"].clone()), "list": old.into_iter().collect::<Vec<_>>()})
        })
    }
    fn put(&self, v: &Value) {
        write(&self.dir.join("pcs.json"), v);
        let _ = std::fs::remove_file(self.dir.join("pc.json"));
    }
    fn pin(v: &Value) -> Option<PcPin> {
        let public = odlink::unhex(v["public"].as_str()?).filter(|p| p.len() == 32)?;
        Some(PcPin { addr: v["addr"].as_str()?.to_string(), public, name: v["name"].as_str().unwrap_or("PC").to_string(), relay: RelayInfo::from_json(&v["relay"]) })
    }
    /// every paired PC, in the order they were paired
    pub fn pcs(&self) -> Vec<PcPin> {
        self.all()["list"].as_array().map(|a| a.iter().filter_map(Self::pin).collect()).unwrap_or_default()
    }
    /// the PC that is open (the first one if that is not known)
    pub fn pc(&self) -> Option<PcPin> {
        let open = self.all()["open"].as_str().map(String::from);
        let mut l = self.pcs();
        let i = l.iter().position(|p| Some(odlink::hex(&p.public)) == open).unwrap_or(0);
        (i < l.len()).then(|| l.swap_remove(i))
    }
    /// keep what is known about a PC and make it the open one
    pub fn save_pc(&self, p: &PcPin) {
        let mut v = self.all();
        let k = odlink::hex(&p.public);
        let mut e = json!({"addr": p.addr, "public": k, "name": p.name, "fp": p.fp(), "relay": p.relay.as_ref().map(|r| r.for_phone())});
        let mut l = v["list"].as_array().cloned().unwrap_or_default();
        match l.iter_mut().find(|x| x["public"] == json!(k)) {
            Some(x) => {
                e["can"] = x["can"].take();
                *x = e;
            }
            None => l.push(e),
        }
        v["list"] = json!(l);
        v["open"] = json!(k);
        self.put(&v);
    }
    /// forget the open PC; the next one, if any, is open then
    pub fn forget_pc(&self) {
        let Some(p) = self.pc() else { return };
        let mut v = self.all();
        let k = json!(odlink::hex(&p.public));
        let l: Vec<Value> = v["list"].as_array().cloned().unwrap_or_default().into_iter().filter(|x| x["public"] != k).collect();
        v["open"] = l.first().map(|x| x["public"].clone()).unwrap_or(Value::Null);
        v["list"] = json!(l);
        self.put(&v);
    }
    pub fn set_addr(&self, addr: &str) {
        if let Some(mut p) = self.pc() {
            p.addr = addr.to_string();
            self.save_pc(&p);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// the app begins in the colours of the PC that was open last; what it does not know is the default
    #[test]
    fn the_look_is_kept() {
        let d = std::env::temp_dir().join(format!("od-look-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let st = Store::new(d.clone());
        assert_eq!(st.look(), Look::default());
        let l = Look::from_json(&json!({"palette": "kyoto-dusk", "light": false, "texture": "match", "gradient": true}));
        assert!(l.shows_gradient());
        st.set_name("Mine");
        st.set_look(&l);
        assert_eq!((Store::new(d.clone()).look(), st.name()), (l, "Mine".into()));
        assert_eq!((st.first("notices"), Store::new(d.clone()).first("notices"), st.first("other"), st.name()), (true, false, true, "Mine".into()));
        write(&d.join("settings.json"), &json!({"look": {"palette": "<none>", "texture": 7}}));
        assert_eq!(st.look(), Look::default());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// a file with this phone's key that cannot be read is not thrown away, and the app can say why no PC lets it in
    #[test]
    fn a_key_that_cannot_be_read_is_kept_and_told() {
        let d = std::env::temp_dir().join(format!("od-key-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let st = Store::new(d.clone());
        let (a, b) = (st.keys(), st.keys());
        assert_eq!(a.public, b.public);
        assert!(!st.stranger());
        st.save_pc(&PcPin { addr: "10.0.0.1:1".into(), public: vec![1; 32], name: "PC".into(), relay: None });
        std::fs::write(d.join("identity.json"), "{\"public\": \"12").unwrap();
        assert!(st.keys().public != a.public && st.stranger());
        assert_eq!(std::fs::read_to_string(d.join("identity-unread.json")).unwrap(), "{\"public\": \"12");
        // (once it is paired anew, it is no stranger)
        st.known();
        assert!(!st.stranger() && !d.join("identity-unread.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
    /// what is written and not sent, and what a PC can do, is kept for each PC, and goes with it
    #[test]
    fn what_is_not_sent_yet_is_kept_for_each_pc() {
        let d = std::env::temp_dir().join(format!("od-drafts-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let st = Store::new(d.clone());
        let pc = |n: u8| PcPin { addr: format!("10.0.0.{}:1", n), public: vec![n; 32], name: "PC".into(), relay: None };
        let l = |t: &str| HashMap::from([("sid:s-1".to_string(), t.to_string()), ("new:chat".to_string(), " ".to_string())]);
        st.save_pc(&pc(1));
        st.set_could(&[1; 32], &["chats".to_string(), "ask".to_string()]);
        st.set_drafts(&[1; 32], &l("for one"));
        st.save_pc(&pc(2));
        st.set_drafts(&[2; 32], &l("for two"));
        assert!(st.could().is_empty());
        let st = Store::new(d.clone());
        assert_eq!(st.drafts(&[1; 32]), HashMap::from([("sid:s-1".to_string(), "for one".to_string())]));
        assert_eq!(st.drafts(&[2; 32])["sid:s-1"], "for two");
        // (its address changes, what it can do does not)
        st.save_pc(&PcPin { addr: "10.0.0.9:1".into(), ..pc(1) });
        assert_eq!(st.could(), ["chats", "ask"]);
        st.set_drafts(&[1; 32], &HashMap::new());
        assert!(st.drafts(&[1; 32]).is_empty() && st.drafts(&[2; 32]).len() == 1);
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn several_pcs() {
        let d = std::env::temp_dir().join(format!("od-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let st = Store::new(d.clone());
        let pc = |n: u8, name: &str| PcPin { addr: format!("10.0.0.{}:1", n), public: vec![n; 32], name: name.into(), relay: None };
        // a phone from before there could be several keeps its PC
        write(&d.join("pc.json"), &json!({"addr": "10.0.0.1:1", "public": odlink::hex(&[1; 32]), "name": "Old"}));
        assert_eq!(st.pc().unwrap().name, "Old");
        st.save_pc(&pc(2, "Two"));
        assert_eq!(st.pcs().iter().map(|p| p.name.clone()).collect::<Vec<_>>(), ["Old", "Two"]);
        assert_eq!(st.pc().unwrap().name, "Two");
        st.save_pc(&pc(1, "One"));
        assert_eq!((st.pcs().len(), st.pc().unwrap().name.as_str()), (2, "One"));
        st.set_addr("10.0.0.9:1");
        assert_eq!((st.pcs()[0].addr.as_str(), st.pcs()[1].addr.as_str()), ("10.0.0.9:1", "10.0.0.2:1"));
        st.forget_pc();
        assert_eq!(st.pc().unwrap().name, "Two");
        st.forget_pc();
        assert!(st.pc().is_none() && !d.join("pc.json").exists());
        let _ = std::fs::remove_dir_all(&d);
    }
}
