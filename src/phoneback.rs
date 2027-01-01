// Going back in a chat, and what an answer changed, for the phone and the terminal: pages of phoneset.rs, which both draw as they come.
//   back:<chat>            its messages, newest first
//   back:<chat>:<time>     one of them: which files go back with it, and the buttons
//   changes:<chat>:<time>  the files that the answer to it changed
//   changes:<chat>:<time>:<n>  one of these files, line by line; a line can be answered
// A chat that stays on this PC has none of them: its files' names go to no device (docs/SECURITY.md rule 9). The terminal is on this PC.
use crate::core::Shared;
use crate::phoneset::{act, head, line, note, warn};
use crate::projects::one_line;
use crate::util::*;
use serde_json::{Value, json};
use std::sync::Arc;

const SHOWN: usize = 60;

pub(crate) fn mine(page: &str) -> Option<(&str, &str)> {
    let (kind, rest) = page.split_once(':')?;
    ["back", "changes"].contains(&kind).then_some((kind, rest))
}
/// "<chat>:<time>:<n>"
fn parts(rest: &str) -> (&str, Option<u64>, Option<usize>) {
    let mut p = rest.split(':');
    (p.next().unwrap_or(""), p.next().and_then(|t| t.parse().ok()), p.next().and_then(|n| n.parse().ok()))
}
fn files(n: u64) -> String {
    match n { 0 => String::new(), 1 => "1 file".into(), n => format!("{} files", n) }
}

impl Shared {
    /// a chat that a device may see is not always one whose files it may see
    pub(crate) fn back_may(&self, sid: &str) -> Result<(), String> {
        if sid.is_empty() || !self.phone_sid_visible(sid) {
            return Err("That chat is not there any more.".into());
        }
        if self.phone_sid_locked(sid) {
            return Err("This chat's folder stays on the PC, so this can only be done there.".into());
        }
        Ok(())
    }
    pub(crate) fn set_back(self: &Arc<Self>, kind: &str, rest: &str) -> Result<Value, String> {
        let (sid, at, n) = parts(rest);
        self.back_may(sid)?;
        match (kind, at, n) {
            ("back", None, _) => self.back_list(sid),
            ("back", Some(at), _) => self.back_one(sid, at),
            (_, Some(at), None) => self.back_files(sid, at),
            (_, Some(at), Some(n)) => self.back_file(sid, at, n),
            _ => Err("This PC has no such page.".into()),
        }
    }
    fn back_list(&self, sid: &str) -> Result<Value, String> {
        let mut l = vec![];
        if self.point_can_undo(sid) {
            l.push(note("You went back in this chat."));
            l.push(act("undo", "Undo"));
        }
        let all = self.point_list(sid)?;
        l.push(note(if all.is_empty() { "There is no message to go back to yet." } else { "Everything goes back to how it was before the message you choose: the chat, the files, or both." }));
        l.extend(all.iter().take(40).map(|m| json!({"k": "go", "page": format!("back:{}:{}", sid, m["at"]), "t": one_line(str_of(m, "text"), 90), "end": files(m["files"].as_u64().unwrap_or(0))})));
        Ok(json!({"title": "Go back", "items": l}))
    }
    fn back_one(&self, sid: &str, at: u64) -> Result<Value, String> {
        let v = self.point_look(sid, at)?;
        let f = v["files"].as_array().cloned().unwrap_or_default();
        let shut = self.place_shut(sid);
        let mut l = vec![head(&format!("Before \"{}\"", one_line(str_of(&v, "text"), 90)))];
        if let Some(w) = v["why"].as_str() {
            l.push(note(format!("Only the chat can go back. {}", w)));
        } else if f.is_empty() {
            l.push(note("No file has changed since then."));
        }
        if f.is_empty() {
            l.push(act("chat", "Take the chat back"));
        } else {
            l.extend([act("both", "Chat and files"), act("chat", "Only the chat"), act("files", "Only the files")]);
        }
        l.push(note("You can undo this until your next message."));
        if !f.is_empty() {
            let n = f.iter().filter(|x| x["other"] == json!(true)).count();
            if n > 0 {
                l.push(warn(format!("{} of these files changed after the last answer, so not by this chat. That goes too.", n)));
            }
            l.push(head("Files that change with it"));
            let seen: Vec<Value> = f.iter().filter(|x| !shut(str_of(x, "path"), false)).take(SHOWN).map(|x| line(str_of(x, "path"), match str_of(x, "does") { "goes" => "goes away", "returns" => "comes back", _ => "as it was" }, "")).collect();
            let more = f.len() - seen.len();
            l.extend(seen);
            if more > 0 {
                l.push(note(format!("and {} more", more)));
            }
        }
        Ok(json!({"title": "Go back", "items": l}))
    }
    fn back_files(&self, sid: &str, at: u64) -> Result<Value, String> {
        let v = self.point_changes(sid, Some(at))?;
        let f = v["files"].as_array().cloned().unwrap_or_default();
        let mut l: Vec<Value> = vec![];
        if f.is_empty() {
            l.push(note("This answer changed no file."));
        }
        let shut = self.place_shut(sid);
        let kept = f.iter().filter(|x| shut(str_of(x, "path"), false)).count();
        if kept > 0 {
            l.push(note(format!("{} not shown here: {} on the PC.", files(kept as u64), if kept == 1 { "it stays" } else { "they stay" })));
        }
        for (i, x) in f.iter().enumerate().filter(|(_, x)| !shut(str_of(x, "path"), false)) {
            let end = match (str_of(x, "how"), x["plus"].as_u64().unwrap_or(0), x["minus"].as_u64().unwrap_or(0)) {
                ("deleted", ..) => "deleted".to_string(),
                ("created", p, _) => format!("new +{}", p),
                (_, p, m) => format!("+{} \u{2212}{}", p, m),
            };
            l.push(json!({"k": "go", "page": format!("changes:{}:{}:{}", sid, at, i), "t": x["path"], "end": end}));
        }
        Ok(json!({"title": "Changes", "items": l}))
    }
    fn back_file(&self, sid: &str, at: u64, n: usize) -> Result<Value, String> {
        let v = self.point_changes(sid, Some(at))?;
        let f = v["files"].get(n).ok_or("That file is not among them any more.")?;
        if self.place_shut(sid)(str_of(f, "path"), false) {
            return Err("This file stays on the PC.".into());
        }
        let l = match f["diff"].as_str() {
            Some(d) => vec![note("Tap a line to say something about it. It goes to the chat as a message."), json!({"k": "diff", "key": "say", "path": f["path"], "diff": d})],
            None => vec![note(if f["long"] == json!(true) { "Too long to show here." } else { "It has no text to show." })],
        };
        Ok(json!({"title": f["path"], "items": l}))
    }
    pub(crate) fn set_back_do(self: &Arc<Self>, kind: &str, rest: &str, key: &str, v: &Value) -> Result<Value, String> {
        let (sid, at, n) = parts(rest);
        self.back_may(sid)?;
        let left = |r: &Value| match r["left"].as_array().map_or(0, |l| l.len()) { 0 => String::new(), n => format!(" {} stayed as they are: a program has them open, they were changed in the meantime, or they were not kept with that message.", files(n as u64)) };
        match (kind, key, at) {
            ("back", "undo", _) => {
                let r = self.point_undo(sid)?;
                Ok(json!({"say": format!("As it was before.{}", left(&r)), "sid": sid}))
            }
            ("back", "both" | "chat" | "files", Some(at)) => {
                let r = self.point_back(sid, at, key != "files", key != "chat")?;
                // (the words of that message stand in the box again)
                // (its files do not come along: a phone and a terminal have no place for them in the box)
                let again = match r["along"].as_array().map_or(0, |l| l.len()) { 0 => String::new(), 1 => " Its file has to be attached again.".into(), n => format!(" Its {} files have to be attached again.", n) };
                Ok(json!({"say": format!("Went back.{}{}", left(&r), again), "sid": sid, "draft": r["text"]}))
            }
            // a comment on one line (lines.rs names it)
            ("changes", k, Some(at)) if k.starts_with("say:") => {
                let words = v.as_str().unwrap_or("").trim();
                if words.is_empty() {
                    return Err("Write something about the line first.".into());
                }
                let c = self.point_changes(sid, Some(at))?;
                let f = &c["files"][n.unwrap_or(usize::MAX)];
                let r = f["diff"].as_str().and_then(|d| crate::lines::find(d, k)).ok_or("That line is not there any more. Look at the changes anew.")?;
                let t = crate::points::comments(&[(str_of(f, "path").to_string(), r.no, r.text, words.to_string())]);
                self.chat_send(sid, &t, &[])?;
                Ok(json!({"say": "Sent to the chat."}))
            }
            _ => Err("This page has no such button.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_page_names_its_chat_its_message_and_its_file() {
        assert_eq!(mine("back:s-1"), Some(("back", "s-1")));
        assert_eq!(mine("room:s-1"), None);
        assert_eq!(parts("s-1"), ("s-1", None, None));
        assert_eq!(parts("s-1:17:2"), ("s-1", Some(17), Some(2)));
        assert_eq!(parts("s-1:x"), ("s-1", None, None));
    }
}
