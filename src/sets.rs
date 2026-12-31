//! How freely a chat model on this PC picks its words: its maker's settings, Vabrik's usual ones, or the owner's own. `updates\maker.py` reads what the
//! maker says (from the model's file, or its page) and writes the choice on the model's card; here are the words for it, the same on the PC and on the
//! phone. A new model starts with its maker's. One that was in the list before is changed by a press only (the owner, 30 Dec 2026).
use crate::core::Shared;
use crate::updates::tool;
use crate::util::*;
use serde_json::{Value, json};
use std::process::Stdio;

/// name on the card, title, what it does, the value at which it does nothing
pub const KNOWN: [(&str, &str, &str, f64); 6] = [
    ("temperature", "Temperature", "How freely it picks its words. Lower is steadier, higher is more varied (0 to 2)", 1.0),
    ("top_p", "Top p", "Leaves out unlikely words. At 0.9 it picks from the likely ones that make up 90 percent (0.01 to 1)", 1.0),
    ("top_k", "Top k", "How many words it picks from at most. 0 means no limit (0 to 1000)", 0.0),
    ("min_p", "Min p", "Leaves out words that are much less likely than the best one. 0 means off (0 to 0.9)", 0.0),
    ("repeat_penalty", "Repeat penalty", "Above 1 it repeats itself less. 1 means off (0.8 to 1.5)", 1.0),
    ("presence_penalty", "Presence penalty", "Above 0 it goes on to new words sooner. 0 means off (-2 to 2)", 0.0),
];
pub const WHOSE: [(&str, &str, &str); 3] = [
    ("maker", "Its maker's", "What the people who made the model recommend for it."),
    ("usual", "Vabrik's usual", "The same for every model: temperature 1, top p 0.95, top k 20."),
    ("hand", "My own", "The numbers you write here."),
];

fn list(v: &Value) -> &[Value] {
    v.as_array().map(|a| a.as_slice()).unwrap_or(&[])
}
/// 0.7, 20, 1.05
pub fn number(v: f64) -> String {
    let t = format!("{:.3}", v);
    t.trim_end_matches('0').trim_end_matches('.').to_string()
}
/// what one of the settings is for this model now
pub fn value(r: &Value, k: &str) -> f64 {
    r["values"][k].as_f64().unwrap_or_else(|| KNOWN.iter().find(|x| x.0 == k).map(|x| x.3).unwrap_or(0.0))
}
pub fn whose(r: &Value) -> &'static str {
    WHOSE.iter().find(|w| r["by"] == json!(w.0)).map(|w| w.1).unwrap_or("")
}
/// "Settings: its maker's (temperature 0.6, top p 0.95, top k 20)"
pub fn line(r: &Value) -> String {
    let w = whose(r);
    let w = if r["by"] == json!("usual") { w.to_string() } else { w.to_lowercase() };
    format!("Settings: {} ({})", w, str_of(r, "says"))
}
/// what the maker says where it is something else than what the model uses, and nobody chose that
pub fn other(r: &Value) -> Option<String> {
    (r["offer"] == json!(true)).then(|| format!("Its maker recommends {}.", str_of(r, "maker")))
}
/// how fast it is in a chat, and what came of looking for a faster way (updates\\tune.py)
pub fn speed(r: &Value) -> String {
    let s = &r["speed"];
    let t = match (str_of(s, "status"), str_of(s, "why")) {
        ("waits", w) if !w.is_empty() => format!("Looking for faster settings waits: {}.", w),
        ("bad", w) if !w.is_empty() => format!("No faster settings were found: {}.", w),
        _ => str_of(s, "text").to_string(),
    };
    let n = match str_of(s, "speed") {
        "" => String::new(),
        n => format!("Speed in a chat: {} tokens per second.", n),
    };
    [n, t].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
}
pub const FASTER: &str = "Tries this model with different ways to guess its next words, and keeps the fastest. The model checks every guess, so its answers stay its own. Takes about 15 minutes of the graphics card. A small helper file may be downloaded (up to 3 GB). Undo stands under What changed.";
/// numbers as they were written, ready for the command: every one has to be a number; what does nothing is left out
pub fn own(vals: &[(&str, String)]) -> Result<Vec<String>, String> {
    let mut out = vec![];
    for (k, t) in vals {
        let (_, title, _, off) = KNOWN.iter().find(|x| x.0 == *k).ok_or("There is no such setting.")?;
        let n: f64 = t.trim().replace(',', ".").parse().ok().filter(|n: &f64| n.is_finite()).ok_or(format!("{} needs a number.", title))?;
        if *k == "temperature" || n != *off || *k == "top_k" || *k == "top_p" {
            out.push(format!("{}={}", k, number(n)));
        }
    }
    Ok(out)
}

impl Shared {
    /// the owner's choice for one model. It goes in at once, also while something is being fetched; a chat that is open takes it with its next message
    pub fn model_sets(&self, id: &str, what: &str, vals: &[String]) -> Result<(), String> {
        let t = tool(&self.cfg).ok_or("The updater (updates\\updates.py) is not beside Vabrik.")?;
        let o = self.updates_cmd(&t).args(["settings", id, if what == "hand" { "own" } else { what }]).args(vals).stdin(Stdio::null()).stderr(Stdio::null()).output().map_err(|e| e.to_string())?;
        let r: Value = serde_json::from_slice(&o.stdout).unwrap_or(Value::Null);
        if r["ok"] != json!(true) {
            let e = one_up(r["error"].as_str().unwrap_or("this did not work. Try it again"));
            return Err(if e.ends_with('.') { e } else { e + "." });
        }
        self.cap_at.lock().unwrap_or_else(|e| e.into_inner()).insert(format!("card:{}", id), now_ms());
        self.updates_emit(true);
        Ok(())
    }
    /// look for a faster way to run one model: it holds the graphics card for a while
    pub fn model_faster(self: &std::sync::Arc<Self>, id: &str) -> Result<(), String> {
        let v = self.updates_view();
        let r = Self::sets_of(&v, id).filter(|r| r["speed"]["can"] == json!(true)).ok_or("This model cannot be made faster here.")?;
        self.updates_run(&["tune", id], false, true, &format!("Finding faster settings for {}", str_of(&r, "label")))
    }
    /// each row of the list gets the settings of the models that use its file
    pub(crate) fn sets_dress(v: &mut Value) {
        let sets = v["sets"].clone();
        for m in v["local"].as_array_mut().into_iter().flatten() {
            let l: Vec<Value> = list(&sets).iter().filter(|s| list(&m["cards"]).contains(&s["id"])).cloned().collect();
            m["sets"] = json!(l);
        }
    }
    /// one model's settings by its id, as the page shows them
    pub(crate) fn sets_of(v: &Value, id: &str) -> Option<Value> {
        list(&v["sets"]).iter().find(|s| str_of(s, "id") == id && !id.is_empty()).cloned()
    }
}
fn one_up(t: &str) -> String {
    let mut c = t.chars();
    c.next().map(|x| x.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_line_says_whose_settings_a_model_uses() {
        let r = json!({"id": "a", "by": "maker", "says": "temperature 0.6, top p 0.95", "maker": "temperature 0.6, top p 0.95", "offer": false, "values": {"temperature": 0.6, "top_p": 0.95}});
        assert_eq!(line(&r), "Settings: its maker's (temperature 0.6, top p 0.95)");
        assert!(other(&r).is_none());
        let r = json!({"by": "usual", "says": "temperature 1", "maker": "temperature 0.6", "offer": true});
        assert_eq!((line(&r).as_str(), other(&r).as_deref()), ("Settings: Vabrik's usual (temperature 1)", Some("Its maker recommends temperature 0.6.")));
        assert_eq!((value(&r, "repeat_penalty"), value(&json!({"values": {"top_k": 40}}), "top_k")), (1.0, 40.0));
    }
    #[test]
    fn its_speed_is_told_and_what_came_of_the_search() {
        let s = |v: Value| speed(&json!({"speed": v}));
        assert_eq!(s(json!({"can": true, "status": ""})), "");
        assert_eq!(s(json!({"status": "done", "speed": "thinking 147, code 161", "text": "It is as fast as this PC makes it."})), "Speed in a chat: thinking 147, code 161 tokens per second. It is as fast as this PC makes it.");
        assert_eq!(s(json!({"status": "waits", "why": "another program is running a model on this PC"})), "Looking for faster settings waits: another program is running a model on this PC.");
        assert!(s(json!({"status": "bad", "why": "it did not start"})).starts_with("No faster settings"));
    }
    #[test]
    fn only_numbers_go_on_and_what_does_nothing_stays_out() {
        let v = |t: &str, r: &str| own(&[("temperature", t.into()), ("top_k", "0".into()), ("min_p", "0".into()), ("repeat_penalty", r.into())]);
        assert_eq!(v("0,7", "1"), Ok(vec!["temperature=0.7".to_string(), "top_k=0".into()]));
        assert_eq!(v("1", "1.05").unwrap().last().unwrap(), "repeat_penalty=1.05");
        assert!(v("warm", "1").unwrap_err().starts_with("Temperature needs"));
        assert!(v("nan", "1").is_err() && v("1", "1; del *").is_err() && own(&[("cmd", "1".into())]).is_err());
        assert_eq!((number(20.0), number(0.95), number(-0.5), number(0.0)), ("20".into(), "0.95".into(), "-0.5".into(), "0".into()));
    }
    #[test]
    fn a_file_gets_the_settings_of_every_model_that_uses_it() {
        let mut v = json!({"local": [{"cards": ["a", "b"]}, {"cards": []}], "sets": [{"id": "a"}, {"id": "b"}, {"id": "c"}]});
        Shared::sets_dress(&mut v);
        assert_eq!((v["local"][0]["sets"].as_array().unwrap().len(), v["local"][1]["sets"].as_array().unwrap().len()), (2, 0));
        assert!(Shared::sets_of(&v, "c").is_some() && Shared::sets_of(&v, "").is_none() && Shared::sets_of(&v, "x").is_none());
    }
}
