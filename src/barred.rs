// A model that the person's own sign-in may not use. A maker's list names models that a plan does not include, and only the first try tells
// it: "There's an issue with the selected model (...). It may not exist or you may not have access to it." That is no refusal of a task and no
// fault of the work, it is about the account. So Vabrik says it in plain words, keeps in mind for some days that this model does not
// answer here (state\barred.json), and takes it for nothing that it picks by itself. The person may still choose it: an answer ends the mark.
use crate::core::Shared;
use crate::notes::mkey;
use crate::projects::SubSpec;
use crate::util::*;
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};

/// how long it is taken for true without another try: plans change
const DAYS_MS: u64 = 5 * 24 * 60 * 60 * 1000;
static ONE: Mutex<()> = Mutex::new(());

/// the makers' own words for it
pub fn says(text: &str) -> bool {
    let t = text.to_lowercase();
    let names = t.contains("model");
    names && ["issue with the selected model", "may not have access to it", "you do not have access to it", "not supported when using codex with", "model_not_found", "model not found", "not available on your plan", "account cannot use"].iter().any(|w| t.contains(w))
}
/// the same for a person. None: the text says something else
pub fn plain(provider: &str, id: &str, text: &str) -> Option<String> {
    let id = id.trim();
    if id.is_empty() || !crate::projects::is_cloud_provider(provider) || !says(text) {
        return None;
    }
    let who = crate::projects::provider_name(provider);
    Some(format!("Your {} account cannot use {}: it is not in your plan, or {} no longer offers it. Choose another model.", who, crate::projects::cloud_label(provider, id), if provider == "claude" { "Anthropic" } else { who }))
}
fn file(cfg: &Config) -> std::path::PathBuf {
    cfg.state_dir.join("barred.json")
}
fn marks(cfg: &Config) -> Value {
    read_json(&file(cfg)).filter(Value::is_object).unwrap_or(json!({}))
}
/// another account may have what this one had not (all of a maker's), and a plan may have got these
pub fn forget(cfg: &Config, who: &str, only: Option<&[String]>) {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let mut v = marks(cfg);
    let n = v.as_object().map_or(0, |o| o.len());
    if let Some(o) = v.as_object_mut() {
        o.retain(|k, _| k.strip_prefix(who).and_then(|k| k.strip_prefix('/')).is_none_or(|id| only.is_some_and(|l| !l.iter().any(|x| x == id))));
        if o.len() != n {
            let _ = write_json(&file(cfg), &v);
        }
    }
}
/// may Vabrik take this one by itself? Not when the account has shown that it may not, nor when the maker's own list for it leaves it out
pub fn open(r: &Value) -> bool {
    r["barred"] != json!(true) && r["listed"] != json!(false)
}
/// everything that is marked now, as "claude/<model>"; for another account of Claude's "claude:<id>/<model>" (accounts.rs)
pub fn list(cfg: &Config) -> Vec<String> {
    let now = now_ms();
    marks(cfg).as_object().into_iter().flatten().filter(|(_, at)| at.as_u64().is_some_and(|at| now.saturating_sub(at) < DAYS_MS)).map(|(k, _)| k.clone()).collect()
}
/// each row of a list of models that does not answer here gets "barred"
pub fn mark(cfg: &Config, rows: &mut [Value]) {
    let v = marks(cfg);
    if v.as_object().is_none_or(|o| o.is_empty()) {
        return;
    }
    let now = now_ms();
    for r in rows.iter_mut().filter(|r| v[mkey(r)].as_u64().is_some_and(|at| now.saturating_sub(at) < DAYS_MS)) {
        r["barred"] = json!(true);
    }
}

impl Shared {
    /// what a model's message tells about it (core.rs), for the account it works with. With the words for the person when it may not be used here
    pub(crate) fn barred_heard(&self, m: &Value, acc: &str) -> Option<String> {
        let (p, id) = (str_of(m, "provider"), str_of(m, "model"));
        let bad = (m["stopReason"] == json!("error")).then(|| plain(p, id, str_of(m, "errorMessage"))).flatten();
        // (only an answer ends the mark: another error says nothing about it)
        let good = matches!(str_of(m, "stopReason"), "stop" | "toolUse");
        if bad.is_some() || good && !id.is_empty() && file(&self.cfg).exists() {
            let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
            let mut v = marks(&self.cfg);
            let key = format!("{}/{}", if p == "claude" { crate::accounts::key(acc) } else { p.into() }, id);
            let was = v.clone();
            if bad.is_some() {
                v[&key] = json!(now_ms());
            } else if let Some(o) = v.as_object_mut() {
                o.remove(&key);
            }
            if v != was {
                let _ = write_json(&file(&self.cfg), &v);
            }
        }
        bad
    }
    /// a role that Vabrik set up itself, on a model that does not answer here: the same role on one that does, and what is said of it
    pub(crate) fn unbarred(self: &Arc<Self>, pid: &str, sid: &str, role: &Value) -> Option<(Value, String)> {
        let rec = self.lock().projects.recs.get(pid).cloned()?;
        let mut rows = self.team_rows();
        crate::accounts::show_as(&mut rows, &self.account_of_role(pid, sid, role));
        let off = rows.iter().find(|r| mkey(r) == mkey(&role["model"]))?;
        // (one that only is not on the account's list may well answer: a role that has it keeps it)
        if off["barred"] != json!(true) || !crate::autoteam::on(&rec) || crate::autoteam::by_hand(role) {
            return None;
        }
        let may = crate::autoteam::models(&rec, &rows);
        // (of the same maker where there is one: the team was put together with it in mind)
        let home: Vec<Value> = may.iter().filter(|r| r["provider"] == role["model"]["provider"]).cloned().collect();
        let to = crate::autoteam::pick(&rec, if home.is_empty() { &may } else { &home }, &self.score_records(), crate::autoteam::Aim::of(&rec), role)?;
        let card = self.card_for(&to)?;
        let mut new = role.clone();
        (new["model"], new["thinking"]) = (to, json!(crate::cards::fit_level(Some(&card), str_of(role, "thinking"))));
        let _ = self.with_proj(pid, |r| {
            for x in r["roster"].as_array_mut().into_iter().flatten().filter(|x| x["name"] == role["name"] && x["model"] == role["model"]) {
                (x["model"], x["thinking"]) = (new["model"].clone(), new["thinking"].clone());
            }
            Ok(())
        });
        let say = format!("{} is not in your plan, so {} is the {} now.", str_of(off, "label"), str_of(&card, "label"), str_of(role, "name"));
        self.emit(json!({"t": "notice", "sid": sid, "level": "info", "text": say}));
        self.push_sessions();
        Some((new, say))
    }
    /// a piece of work; once more at once where its model turned out to be one that does not answer here
    pub(crate) fn run_open(self: &Arc<Self>, sp: &mut SubSpec) -> Value {
        let fin = self.run_sub(sp.clone());
        if fin["status"] != json!("failed") || !says(str_of(&fin, "error")) || self.stops_of(&sp.parent) != sp.stops {
            return fin;
        }
        let Some((role, _)) = self.unbarred(&sp.pid, &sp.parent, &sp.role) else { return fin };
        (sp.role["model"], sp.role["thinking"]) = (role["model"].clone(), role["thinking"].clone());
        self.run_sub(sp.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_an_account_without_the_model_is_heard() {
        let real = "There's an issue with the selected model (claude-mythos-5-2). It may not exist or you may not have access to it. Run --model to pick a different model.";
        assert_eq!(plain("claude", "claude-mythos-5-2", real).unwrap(), "Your Claude account cannot use Claude Mythos 5.2: it is not in your plan, or Anthropic no longer offers it. Choose another model.");
        assert!(plain("codex", "gpt-7", "The 'gpt-7' model is not supported when using Codex with a ChatGPT account.").is_some());
        for t in ["The model is overloaded", "You have hit your limit", "I cannot help with that", "the model may be slow", ""] {
            assert!(plain("claude", "claude-opus-5-6", t).is_none(), "{}", t);
        }
        assert!(plain("local", "x", real).is_none());
        // (what stands in a role's record is heard, too)
        assert!(says(&format!("The model failed: {}", plain("claude", "claude-mythos-5-2", real).unwrap())));
    }
}
