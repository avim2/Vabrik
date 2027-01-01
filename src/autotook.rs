// What a project whose architect sets up the team (autoteam.rs) takes of the owner's plans. Nobody can know that before; so Vabrik measures it:
// how much of the week was used when the team was made, and again whenever the architect signs something off. The next card says what such
// projects took. The number is "at most": what other chats, or another PC on the same plan, used meanwhile is in it.
// Kept on this PC only: state\auto-took.json, [{pid, who, aim, took, at}], one row for each project and maker, the last 60.
use crate::autoteam::Aim;
use crate::core::Shared;
use crate::plans::{percent, MAKERS, WEEK};
use crate::projects::provider_name;
use crate::util::{now_ms, read_json, str_of, write_json};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

static WRITING: Mutex<()> = Mutex::new(());

/// how much of this week is used, and when the next one begins
fn week(view: &Value, who: &str) -> Option<(f64, u64)> {
    let p = view["list"].as_array()?.iter().find(|p| p["maker"] == json!(who))?;
    let r = p["rows"].as_array()?.iter().find(|r| r["t"] == json!(WEEK))?;
    Some((r["used"].as_f64()?, r["resets"].as_u64()?))
}
/// what was used since `from`; None when a new week began meanwhile
fn rose(from: &Value, now: (f64, u64)) -> Option<f64> {
    let (used, resets) = (from["used"].as_f64()?, from["resets"].as_u64()?);
    (resets.abs_diff(now.1) < 6 * 3_600_000 && now.0 >= used).then(|| ((now.0 - used) * 10.0).round() / 10.0)
}
/// the makers whose plans a team uses, the architect's too
pub fn makers(architect: &Value, roster: &[Value]) -> Vec<&'static str> {
    let l: Vec<&str> = std::iter::once(architect).chain(roster.iter().map(|r| &r["model"])).map(|m| str_of(m, "provider")).collect();
    MAKERS.into_iter().filter(|m| l.contains(m)).collect()
}
/// one line for the owner: how full each plan is, and what teams like this one took
pub fn words(who: &[&str], view: &Value, took: &[Value], aim: Aim) -> String {
    let one = |m: &&str| {
        let l: Vec<f64> = took.iter().rev().filter(|t| t["who"] == json!(m) && t["aim"] == json!(aim.word())).filter_map(|t| t["took"].as_f64()).take(8).collect();
        let most = l.iter().cloned().fold(0.0, f64::max);
        let before = match l.len() {
            0 => "what this takes is not measured yet".to_string(),
            1 => format!("one team like this took at most {}", percent(most)),
            n => format!("{} teams like this took at most {} each", n, percent(most)),
        };
        match week(view, m) {
            Some((u, _)) => format!("{}, {} of this week used, {}", provider_name(m), percent(u), before),
            None => format!("{}, {}", provider_name(m), before),
        }
    };
    if who.is_empty() { String::new() } else { format!("Your plans: {}", who.iter().map(one).collect::<Vec<_>>().join("; ")) }
}

impl Shared {
    fn took_file(&self) -> PathBuf {
        self.cfg.state_dir.join("auto-took.json")
    }
    pub(crate) fn took_list(&self) -> Vec<Value> {
        read_json(&self.took_file()).and_then(|v| v.as_array().cloned()).unwrap_or_default()
    }
    pub(crate) fn took_view(self: &Arc<Self>, ms: u64) -> Value {
        if self.cfg.test_mode { self.plans_view() } else { self.plans_look(ms) }
    }
    /// where each maker's week stood when it joined
    pub(crate) fn took_from(rec: &mut Value, who: &[&str], view: &Value) {
        if !rec["auto"]["gauge"].is_object() {
            rec["auto"]["gauge"] = json!({});
        }
        for m in who {
            if let (true, Some((used, resets))) = (rec["auto"]["gauge"][*m].is_null(), week(view, m)) {
                rec["auto"]["gauge"][*m] = json!({"used": used, "resets": resets, "at": now_ms()});
            }
        }
    }
    /// something was signed off: what the project took until now
    pub(crate) fn took_now(self: &Arc<Self>, pid: &str) {
        let gauge = |r: &Value| r["auto"]["gauge"].as_object().filter(|g| !g.is_empty()).map(|g| (g.clone(), Aim::of(r)));
        let Some((g, aim)) = self.lock().projects.recs.get(pid).and_then(gauge) else { return };
        let rec = self.lock().projects.recs.get(pid).cloned().unwrap_or_default();
        let view = crate::accounts::plans_as(self.took_view(60_000), &self.account_of(&rec));
        let _one = WRITING.lock().unwrap_or_else(|e| e.into_inner());
        let mut l = self.took_list();
        for (m, from) in &g {
            let Some(now) = week(&view, m) else { continue };
            l.retain(|t| t["pid"] != json!(pid) || t["who"] != json!(m));
            // (over two weeks it cannot be told: no number is better than a wrong one)
            if let Some(took) = rose(from, now) {
                l.push(json!({"pid": pid, "who": m, "aim": aim.word(), "took": took, "at": now_ms()}));
            }
        }
        let cut = l.len().saturating_sub(60);
        let _ = write_json(&self.took_file(), &json!(l[cut..]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn view(used: f64, resets: u64) -> Value {
        json!({"list": [{"maker": "claude", "rows": [{"t": "5 hours", "used": 90.0, "resets": 1}, {"t": WEEK, "used": used, "resets": resets}]}, {"maker": "codex", "rows": []}]})
    }
    #[test]
    fn what_a_project_took_is_measured_inside_one_week_only() {
        let from = json!({"used": 12.5, "resets": 900_000_000u64});
        assert_eq!(week(&view(20.0, 900_000_500), "claude"), Some((20.0, 900_000_500)));
        assert_eq!(week(&view(20.0, 1), "codex"), None);
        assert_eq!(rose(&from, (20.0, 900_000_500)), Some(7.5));
        assert_eq!(rose(&from, (20.0, 900_000_000 + 7 * 86_400_000)), None);
        assert_eq!(rose(&from, (3.0, 900_000_000)), None);
    }
    #[test]
    fn the_line_says_only_what_is_known() {
        let who = makers(&json!({"provider": "claude", "id": "a"}), &[json!({"model": {"provider": "local", "id": "b"}}), json!({"model": {"provider": "codex", "id": "c"}})]);
        assert_eq!(who, ["claude", "codex"]);
        let none = words(&who, &view(34.2, 1), &[], Aim::Good);
        assert_eq!(none, format!("Your plans: {}, 34% of this week used, what this takes is not measured yet; {}, what this takes is not measured yet", provider_name("claude"), provider_name("codex")));
        let took = [json!({"who": "claude", "aim": "good", "took": 12.4}), json!({"who": "claude", "aim": "good", "took": 3.0}), json!({"who": "claude", "aim": "best", "took": 60.0})];
        assert!(words(&who[..1], &view(34.2, 1), &took, Aim::Good).ends_with("2 teams like this took at most 12% each"));
        assert!(words(&who[..1], &view(34.2, 1), &took, Aim::Best).ends_with("one team like this took at most 60%"));
        assert_eq!(words(&[], &view(1.0, 1), &took, Aim::Good), "");
    }
    #[test]
    fn where_it_began_is_kept_once() {
        let mut r = json!({"auto": {"on": true}});
        Shared::took_from(&mut r, &["claude", "codex"], &view(5.0, 9));
        Shared::took_from(&mut r, &["claude"], &view(50.0, 9));
        assert!(r["auto"]["gauge"]["claude"]["used"] == json!(5.0) && r["auto"]["gauge"]["codex"].is_null());
    }
}
