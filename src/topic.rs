// A side topic gets a chat of its own (`/topic <what>`): a new chat in the same place, with the same model and the same permissions, that
// begins with a short summary of what the first one says about it. The first chat goes on as it is.
//   - the new chat gets the first one's words as a file with its first message, the way `@"Chat: ..."` does (attach.rs), so everything that
//     guards such a file holds here too: a chat of a folder that stays on this PC stays there.
//   - and who else is at work in a chat's folder, for the line over the message box: two that change the same files get in each other's way.
use crate::core::Shared;
use crate::freedom::Freedom;
use crate::projects::one_line;
use crate::util::*;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::Arc;

impl Shared {
    pub fn chat_topic(self: &Arc<Self>, sid: &str, what: &str) -> Result<String, String> {
        let what = what.trim();
        if what.is_empty() {
            return Err("Write what the new chat is about, like this: /topic the login page".into());
        }
        let row = self.chat_row(sid).filter(|r| r["research"] != json!(true)).ok_or("This chat cannot be split.")?;
        if self.off_record(sid) {
            return Err("This chat is not remembered, so no other chat gets its words. /offrecord changes that.".into());
        }
        let text = self.chat_text(sid)?;
        if !text.contains("\n## ") {
            return Err("This chat has nothing in it yet, so there is nothing to move.".into());
        }
        let (title, cwd) = (str_of(&row, "title").to_string(), str_of(&row, "cwd").to_string());
        let (r, copy) = {
            let c = self.lock();
            (c.index["chats"][sid].clone(), c.index["chats"][sid]["copy"]["folder"].as_str().map(String::from))
        };
        // (a chat that works in a copy of its own: the new one begins in the folder itself)
        let at = copy.unwrap_or(cwd);
        if self.chat_stays(&row) && !self.forced_local(Path::new(&at)) {
            return Err("A folder that stays on this PC came up in this chat, so its words go into no other chat. Start a new chat for this.".into());
        }
        let new = self.chat_new(row["project"].as_str(), Some(&at), Some(&r["model"]).filter(|m| m.is_object()), r["thinking"].as_str(), Freedom::of(&r))?;
        self.session_rename(&new, &one_line(what, 80));
        let f = crate::attach::take_chat(&self.cfg, &title, &text, self.forced_local(Path::new(&at)))?;
        let words = format!("{}\n\nThis was a side topic in another chat, which is attached. First sum up in at most five short lines what it says about this topic, then go on with it here.", what);
        self.chat_send(&new, &words, &[str_of(&f, "id").to_string()])?;
        self.push_sessions();
        Ok(new)
    }
    /// another chat that is at work in this chat's folder right now: (id, title). None where a clash cannot happen: the folder for chats
    /// without one, a project's (its roles have copies of their own), a chat that works in its own copy
    pub fn also_here(rows: &[Value], sid: &str, common: &Path) -> Option<(String, String)> {
        let me = rows.iter().find(|r| str_of(r, "id") == sid)?;
        let d = Path::new(str_of(me, "cwd"));
        let plain = |r: &Value| r["project"].is_null() && r["research"] != json!(true);
        if !plain(me) || str_of(me, "cwd").is_empty() || same_path(d, common) {
            return None;
        }
        rows.iter().find(|r| str_of(r, "id") != sid && plain(r) && str_of(r, "status") == "working" && same_path(Path::new(str_of(r, "cwd")), d)).map(|r| (str_of(r, "id").to_string(), str_of(r, "title").to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn two_in_one_folder_are_seen() {
        let r = |id: &str, cwd: &str, st: &str| json!({"id": id, "title": id, "cwd": cwd, "status": st});
        let mut l = vec![r("a", "/w/one", "idle"), r("b", "/w/one", "working"), r("c", "/w/two", "working"), r("d", "/w/Chats", "idle"), r("e", "/w/Chats", "working")];
        let common = Path::new("/w/Chats");
        assert_eq!(Shared::also_here(&l, "a", common).map(|x| x.0).as_deref(), Some("b"));
        for x in ["b", "c", "d", "zz"] {
            assert_eq!(Shared::also_here(&l, x, common), None, "{}", x);
        }
        l[1]["project"] = json!("p1");
        assert_eq!(Shared::also_here(&l, "a", common), None);
    }
}
