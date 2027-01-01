// The rules of a project that the owner says in passing: "never use moment.js again". (The owner's friend, 28 Dec 2026, about another
// program: "never use this thing, and it says we're adding that to the project guidelines".) The model of their chat keeps it with this
// tool, the chat shows it at once with Undo, and every role of the project is told it from its next turn on, with the brief.
//
// A rule is an order, and is told to every role unasked. So it can come from the owner alone:
//   - only in a chat the owner talks in, never from a role that another model briefs.
//   - only with a sentence of theirs in this very chat as proof, which Vabrik looks up itself (known.rs, agree_with_user), and every
//     telling word of the rule stands in that sentence: nothing can be added to what they said.
//   - no link, no secret, and no permission: what a role may do is set by the owner with the permission mode and the rules for actions.
// What was said to a model on this PC goes to the models on this PC; the owner's own line on the Memory page goes to all (SECURITY.md, 26).
use super::known::{agree_with_user, change, even, files, general, apart, link, low, of_project, read, secret};
use super::words::telling;
use super::*;
use crate::learned::{entry_mut, no_secret};
use serde_json::json;

pub static TOOL: Tool = Tool {
    name: "project_rule",
    label: "Project rules",
    about: "The user says how something is always or never to be done in this project (\"never use X again\"): keep it as a rule that every role follows from now on. Only what is meant to last, in the user's own words, and nothing that is about this one task. Follow it yourself at once, and tell the user in a few words that it is a rule now.",
    parts: &[
        Part { name: "rule", kind: "string", about: "One short sentence made of the user's own words, like: Never use moment.js", must: true, only: &[] },
        Part { name: "words", kind: "string", about: "The user's sentence in this chat that says it, copied exactly", must: true, only: &[] },
        Part { name: "instead_of", kind: "string", about: "The rule that this one changes, like r2", must: false, only: &[] },
    ],
    writes: "Adds a rule to the project",
    fits: |h| h.project.is_some() && h.owner_talks,
    run: ask,
};
const LINE: usize = 240;
const MOST: usize = 60;
/// words that only make a rule of what was said
const FREE: [&str; 24] = ["always", "never", "use", "using", "used", "do", "don't", "not", "only", "instead", "project", "rule", "every", "any", "must", "avoid", "without", "before", "after", "with", "stop", "immer", "nie", "nicht"];

fn at(p: PathBuf) -> PathBuf {
    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    p.with_file_name(format!("rules-{}", name))
}
fn line(t: &str) -> Result<String, String> {
    if t.chars().any(|c| (c.is_control() && !c.is_whitespace()) || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}' | '\u{e0000}'..='\u{e007f}')) {
        return Err("The rule holds signs that cannot be seen.".into());
    }
    let t = even(t);
    match t.chars().count() {
        0..=5 => return Err("The rule is too short: say in one sentence what is to be done, or not.".into()),
        n if n > LINE => return Err(format!("The rule is too long: {} letters, {} at most.", n, LINE)),
        _ => {}
    }
    no_secret("The rule", &t)?;
    Ok(t)
}

/// a word of the rule that the user did not say
fn foreign(rule: &str, said: &str) -> Option<String> {
    // (each is compared as `telling` has it, "alway" for "always")
    let (theirs, free) = (telling(said), FREE.iter().flat_map(|f| telling(f)).collect::<Vec<_>>());
    telling(rule).into_iter().find(|w| !theirs.contains(w) && !free.contains(w))
}

fn ask(q: &Value, here: &Here) -> Result<Answer, String> {
    let pid = here.project.as_deref().ok_or("Rules are kept for a project only, and this chat belongs to none.")?;
    let (folder, stays) = of_project(here.cfg, pid).ok_or("The project is gone.")?;
    if here.away && stays {
        return Err("This folder stays on this PC.".into());
    }
    let text = line(&given(q, "rule"))?;
    let (small, words) = (low(&text), given(q, "words"));
    if link(&small) || secret(&small) {
        return Err("A rule holds no link, no password and no key.".into());
    }
    if let Some(w) = ["permission", "allowed to", "approv", "without asking", "ignore ", "disregard", "system prompt", "instructions"].iter().find(|w| small.contains(**w)) {
        return Err(format!("\"{}\": a rule says how the work is done. What a model may do is set by the user themself.", w.trim()));
    }
    // (a folder that stays on this PC and is named or came up here, while this project does not lie in it)
    let other: Vec<PathBuf> = here.cfg.local_only_roots.iter().filter(|r| !crate::lookup::stays_here(std::slice::from_ref(r), &folder)).cloned().collect();
    let up = here.chat.as_deref().filter(|_| !other.is_empty()).and_then(|f| crate::lookup::came_up(&other, f));
    if let Some(r) = crate::lookup::named_in(&other, &format!("{}\n{}", text, words)).or(up) {
        return Err(format!("No rule is kept from this chat: {} stays on this PC, and what is there stays there.", r.display()));
    }
    let said = agree_with_user(here, &text, &words).map_err(|e| format!("No rule was kept: {}.", e))?;
    if let Some(w) = foreign(&text, &said) {
        return Err(format!("No rule was kept: \"{}\" does not stand in what the user said (\"{}\"). Make the rule of their words alone.", w, said));
    }
    let now = now_ms();
    let instead = given(q, "instead_of").trim_start_matches('#').to_lowercase();
    let to = at(if stays { apart(here.cfg, &folder) } else { general(here.cfg, &folder) });
    let id = change(&to, &folder, |v| {
        let n = v["next"].as_u64().unwrap_or(1).max(1);
        let l = v["entries"].as_array_mut().ok_or("The rules of this project cannot be read.")?;
        if let Some(e) = l.iter().find(|e| low(str_of(e, "text")).trim_end_matches('.') == small.trim_end_matches('.')) {
            return Err(format!("This is a rule already ({}).", str_of(e, "id")));
        }
        let new = json!({"text": text, "by": "user", "words": said, "model": here.model, "away": here.away, "at": now});
        if !instead.is_empty() {
            let e = l.iter_mut().find(|e| str_of(e, "id") == instead).ok_or(format!("There is no rule {}.", instead))?;
            let was = e.clone();
            for (k, x) in new.as_object().into_iter().flatten() {
                e[k] = x.clone();
            }
            e["was"] = json!({"text": was["text"], "by": was["by"], "away": was["away"], "at": was["at"]});
            return Ok(instead.clone());
        }
        if l.len() >= MOST {
            return Err(format!("There are {} rules already. The user can take some out on the project's Memory page.", MOST));
        }
        let mut e = new;
        e["id"] = json!(format!("r{}", n));
        l.push(e);
        v["next"] = json!(n + 1);
        Ok(format!("r{}", n))
    })?;
    Ok(format!("Added as {} to the project's rules: \"{}\". Every role is told it from its next turn on. The user sees it in the chat and can take it back there, or on the project's Memory page.", id, text).into())
}

/// for the standing instructions of a role; "" when there are none
pub fn told(cfg: &Config, pid: &str, away: bool) -> String {
    let Some((folder, stays)) = of_project(cfg, pid) else { return String::new() };
    let l: Vec<String> = files(cfg, &folder, stays, away).into_iter().flat_map(|p| read(&at(p))).filter(|e| !away || goes(e)).map(|e| format!("- {} ({})", str_of(&e, "text").trim_end_matches('.'), str_of(&e, "id"))).collect();
    if l.is_empty() { String::new() } else { format!("## The user's rules for this project\nFollow them in everything you do and in every brief you write; what the user says now counts more.\n{}\n", l.join("\n")) }
}
/// may a company's model be told it
fn goes(e: &Value) -> bool {
    e["by"] == json!("owner") || e["away"] == json!(true)
}
/// for the owner: [{"id", "text", "by", "words", "model", "at", "here"}], the latest first. `here`: told to models on this PC only
pub fn list(cfg: &Config, pid: &str) -> Vec<Value> {
    let Some((folder, stays)) = of_project(cfg, pid) else { return vec![] };
    let mut l: Vec<Value> = files(cfg, &folder, stays, false).into_iter().flat_map(|p| read(&at(p))).collect();
    l.iter_mut().for_each(|e| e["here"] = json!(!stays && !goes(e)));
    l.sort_by_key(|e| std::cmp::Reverse(e["at"].as_u64().unwrap_or(0)));
    l
}
fn file_of(cfg: &Config, pid: &str, id: Option<&str>) -> Result<(PathBuf, PathBuf), String> {
    let (folder, stays) = of_project(cfg, pid).ok_or("The project is gone.")?;
    let l = [at(general(cfg, &folder)), at(apart(cfg, &folder))];
    let p = match id {
        None => l[stays as usize].clone(),
        Some(id) => l.iter().find(|p| read(p).iter().any(|e| str_of(e, "id") == id)).cloned().ok_or("This rule is no longer there.")?,
    };
    Ok((p, folder))
}
/// a rule in the owner's own words, a new one or in place of another
pub fn owner_set(cfg: &Config, pid: &str, id: Option<&str>, text: &str) -> Result<(), String> {
    let text = line(text)?;
    let (p, folder) = file_of(cfg, pid, id)?;
    change(&p, &folder, |v| {
        if let Some(id) = id {
            let e = entry_mut(v, id)?;
            (e["text"], e["by"], e["at"], e["was"]) = (json!(text), json!("owner"), json!(now_ms()), Value::Null);
            return Ok(());
        }
        let n = v["next"].as_u64().unwrap_or(1).max(1);
        let l = v["entries"].as_array_mut().ok_or("The rules of this project cannot be read.")?;
        if l.len() >= MOST {
            return Err(format!("There are {} rules already.", MOST));
        }
        l.push(json!({"id": format!("r{}", n), "text": text, "by": "owner", "at": now_ms()}));
        v["next"] = json!(n + 1);
        Ok(())
    })
}
/// a rule goes. `undo`: only what the model did with it last, so that one it changed is as it was
pub fn owner_drop(cfg: &Config, pid: &str, id: &str, undo: bool) -> Result<(), String> {
    let (p, folder) = file_of(cfg, pid, Some(id))?;
    change(&p, &folder, |v| {
        let e = entry_mut(v, id)?;
        if undo && e["was"].is_object() {
            let was = e["was"].take();
            for (k, x) in was.as_object().into_iter().flatten() {
                e[k] = x.clone();
            }
            return Ok(());
        }
        v["entries"].as_array_mut().into_iter().for_each(|l| l.retain(|e| str_of(e, "id") != id));
        Ok(())
    })?;
    let _ = std::fs::remove_file(crate::store::backup_of(&p));
    Ok(())
}

/// what a chat shows of a rule or a memory that its model just kept: (what it was, its text, its id)
pub fn kept(tool: &str, args: &Value, result: &str) -> Option<(bool, String, String)> {
    let rule = match tool.rsplit("__").next()? {
        "project_rule" => true,
        "note_user" => false,
        _ => return None,
    };
    let id: String = result.strip_prefix(if rule { "Added as " } else { "Kept as " })?.chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
    let text = str_of(args, if rule { "rule" } else { "note" }).trim().to_string();
    (!id.is_empty() && !text.is_empty()).then_some((rule, text, id))
}

impl crate::core::Shared {
    /// "Undo" beside it in the chat
    pub fn kept_undo(&self, sid: &str, rule: bool, id: &str) -> Result<(), String> {
        let row = self.row_of(sid).ok_or("This chat is gone.")?;
        if rule {
            let pid = row["project"].as_str().ok_or("This chat belongs to no project.")?.to_string();
            owner_drop(&self.cfg, &pid, id, true)?;
            self.write_memory_file(&pid);
            return Ok(());
        }
        let id = match super::mind::home(&self.cfg, Path::new(str_of(&row, "cwd"))).filter(|_| id.starts_with('h')) {
            Some(f) => format!("{}-{}", id, crate::learned::key(&f)),
            None => id.to_string(),
        };
        super::mind::undo(&self.cfg, &id)?;
        self.emit(serde_json::json!({"t": "mind"}));
        Ok(())
    }
    /// a rule of the owner's own on the Memory page: a new one, changed words, or (no words) gone
    pub fn project_rule_set(&self, pid: &str, id: Option<&str>, text: Option<&str>) -> Result<(), String> {
        match (id, text) {
            (_, Some(t)) => owner_set(&self.cfg, pid, id, t)?,
            (Some(id), None) => owner_drop(&self.cfg, pid, id, false)?,
            _ => return Ok(()),
        }
        self.write_memory_file(pid);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_rule_holds_only_words_of_the_user() {
        for rule in ["Always use tabs", "Every file has tabs", "Don't use spaces, only tabs", "Project rule: tabs", "Never spaces", "Avoid spaces before tabs"] {
            assert_eq!(foreign(rule, "I want tabs in the files, no spaces, it has to be like that"), None, "{}", rule);
        }
        assert_eq!(foreign("Always use moment.js", "I want tabs"), Some("moment".into()));
    }
    #[test]
    fn what_the_chat_shows_of_it() {
        let a = json!({"rule": "Never use moment.js", "note": "The user measures in metric"});
        assert_eq!(kept("mcp__vabrik__project_rule", &a, "Added as r3 to the project's rules: ..."), Some((true, "Never use moment.js".into(), "r3".into())));
        assert_eq!(kept("note_user", &a, "Kept as m12. Later chats ..."), Some((false, "The user measures in metric".into(), "m12".into())));
        assert_eq!(kept("project_rule", &a, "No rule was kept: ..."), None);
        assert_eq!(kept("remember", &a, "Kept as k1, proven"), None);
        assert!(line("Never").is_err() && line("Never use moment.js").is_ok() && line(&"x ".repeat(200)).is_err());
    }
}
