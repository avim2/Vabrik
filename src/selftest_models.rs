// Every model of every maker, and the favorites (models.rs), with the stand-ins for the makers' programs: what they name, in which order it
// stands, the star, a chat with a model that only the list has, and one that its maker takes off the list.
use super::chats_t::{claude, desk, desk_end};
use super::{T, wait_until};
use crate::util::*;
use serde_json::{Value, json};
use std::path::Path;

/// one of Claude's as its program names it
fn one(id: &str, name: &str, levels: &[&str]) -> Value {
    json!({"value": id, "resolvedModel": id, "displayName": name, "supportsEffort": !levels.is_empty(), "supportedEffortLevels": levels})
}
pub fn models_e2e(t: &mut T, llm: &Path, base: &Path, pids: &mut Vec<u32>) {
    let ab = base.join("models");
    let (be, _rx, cfg) = desk(&ab, llm, &[]);
    const FIVE: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];
    let rows = |p: &str| be.catalogue().into_iter().filter(|m| m["provider"] == json!(p)).collect::<Vec<_>>();
    let row = |p: &str, id: &str| rows(p).into_iter().find(|m| m["id"] == json!(id)).unwrap_or_default();
    // the names from new to old
    let order = |p: &str| {
        let mut l = rows(p);
        l.sort_by_key(|m| m["nth"].as_u64().unwrap_or(99));
        l.iter().map(|m| crate::chats::short(str_of(m, "label")).to_string()).collect::<Vec<_>>()
    };
    let lines = |f: &str| std::fs::read_to_string(ab.join(f)).unwrap_or_default().lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).collect::<Vec<_>>();

    // ---- before anybody was asked
    let first: Vec<usize> = ["claude", "gemini", "codex"].iter().map(|p| rows(p).len()).collect();
    t.check(
        "models: at first there are the ones Vabrik came with, and all of them are favorites",
        first == [crate::claude::MODELS.len(), crate::gemini::MODELS.len(), crate::codex::MODELS.len()] && ["claude", "gemini", "codex"].iter().all(|p| rows(p).iter().all(|m| m["fav"] == json!(true))),
        format!("{:?}", first),
    );

    // ---- the lists
    let put = |more: &[Value], old: &[Value]| {
        let mut l = vec![json!({"value": "default", "resolvedModel": "claude-opus-5-6", "displayName": "Default (recommended)", "supportedEffortLevels": FIVE})];
        l.extend([("claude-opus-5-6", "Opus 5.6"), ("claude-fable-5-2", "Fable 5.2"), ("claude-sonnet-5-6", "Sonnet 5.6"), ("claude-haiku-5-5", "Haiku 5.5"), ("claude-opus-5-5", "Opus 5.5"), ("claude-mythos-5-2", "Mythos 5.2"), ("claude-sonnet-5-5", "Sonnet 5.5")].map(|m| one(m.0, m.1, &FIVE)));
        l.push(one("claude-haiku-4-5-20251001", "Haiku 4.5", &[]));
        l.extend_from_slice(old);
        l.extend_from_slice(more);
        let _ = write_json(&cfg.claude_config.join("fake-models.json"), &json!(l));
    };
    let old = one("claude-opus-4-6", "Opus 4.6", &["low", "medium", "high", "max"]);
    put(&[], &[old.clone()]);
    let efforts = |l: &[&str]| json!(l.iter().map(|e| json!({"reasoningEffort": e, "description": ""})).collect::<Vec<_>>());
    let codex: Vec<Value> = ["gpt-6.3-astra", "gpt-6.2-sol", "gpt-6.1-terra", "gpt-6-astra", "gpt-6-luna"].iter().map(|m| json!({"id": m, "model": m, "displayName": m, "hidden": false, "supportedReasoningEfforts": efforts(&["low", "medium", "high", "xhigh", "ultra"])})).collect();
    let hidden = json!({"id": "gpt-6.3-hush", "model": "gpt-6.3-hush", "displayName": "x", "hidden": true, "supportedReasoningEfforts": []});
    let _ = write_json(&ab.join("codex-home").join("fake-models.json"), &json!(codex.iter().cloned().chain([hidden]).collect::<Vec<_>>()));
    let google = "Fetching available models...\ngemini-4-neon-high\tGemini Neon (High)\ngemini-4-neon-low\tGemini Neon (Low)\ngemini-helium-high\tGemini Helium (High)\ngemini-pro-orchestrator\tOrchestrator (Carbon)\nclaude-opus-5-5-low\tClaude Opus 5.5 (Low)\nclaude-opus-5-5-high\tClaude Opus 5.5 (High)";
    let _ = std::fs::write(ab.join("agy-home").join("fake-models.txt"), google);
    let asked = lines("claude.jsonl.prompts").len();
    // (nobody is asked before Vabrik knows that the owner is signed in there)
    let _ = (be.claude_check(), be.codex_check(), be.gemini_check());
    be.models_look(0);
    t.check(
        "models: Claude's program names every model it serves, and they stand from new to old",
        order("claude") == ["Opus 5.6", "Sonnet 5.6", "Mythos 5.2", "Fable 5.2", "Haiku 5.5", "Sonnet 5.5", "Opus 5.5", "Opus 4.6", "Haiku 4.5"],
        format!("{:?}", order("claude")),
    );
    t.check(
        "models: Codex' too, without the ones it hides, and Google's, with each model once and without its orchestrators",
        order("codex") == ["GPT-6.3 Astra", "GPT-6.2 Sol", "GPT-6.1 Terra", "GPT-6 Luna", "GPT-6 Astra"] && order("gemini") == ["Gemini Helium", "Gemini 4 Neon", "Opus 5.5 through Google"],
        format!("{:?} {:?}", order("codex"), order("gemini")),
    );
    t.check("models: no message went to a model for it", lines("claude.jsonl.prompts").len() == asked && !lines("codex.jsonl.rpc").iter().any(|l| l["m"]["method"] == json!("turn/start")) && !lines("agy.jsonl").iter().any(|l| l["argv"].to_string().contains("\"-p\"")), "");
    let fav = |p: &str| rows(p).iter().filter(|m| m["fav"] == json!(true)).count();
    t.check(
        "models: the favorites are what they were, and nothing on the first list counts as new",
        [fav("claude"), fav("gemini"), fav("codex")] == [first[0], first[1], first[2]] && be.catalogue().iter().all(|m| m["new"].is_null()) && row("claude", "claude-opus-4-6")["fav"] == json!(false),
        format!("{} {} {}", fav("claude"), fav("gemini"), fav("codex")),
    );
    t.check(
        "models: each has the efforts its program names",
        row("claude", "claude-haiku-4-5-20251001")["levels"] == json!([]) && row("claude", "claude-opus-4-6")["levels"] == json!(["low", "medium", "high", "max"]) && row("codex", "gpt-6-astra")["levels"] == json!(["low", "medium", "high", "xhigh"]) && row("gemini", "claude-opus-5-5")["levels"] == json!(["low", "high"]),
        format!("{} {} {}", row("claude", "claude-opus-4-6")["levels"], row("codex", "gpt-6-astra")["levels"], row("gemini", "claude-opus-5-5")["levels"]),
    );

    // ---- the star
    let on = be.favorite("claude", "claude-opus-4-6", true);
    let off = be.favorite("claude", "claude-haiku-5-5", false);
    let no = [be.favorite("claude", "claude-nobody-9", true), be.favorite("local", "loads", false), be.favorite("", "", true)];
    let list = be.chat_catalogue();
    let in_menu = |id: &str| list["list"].as_array().into_iter().flatten().find(|m| m["id"] == json!(id)).map(|m| m["fav"].clone());
    t.check(
        "models: a star makes one a favorite or takes it away, and only a model of the list can have one",
        on.is_ok() && off.is_ok() && no.iter().all(Result::is_err) && in_menu("claude-opus-4-6") == Some(json!(true)) && in_menu("claude-haiku-5-5") == Some(json!(false)) && in_menu("loads") == Some(Value::Null),
        format!("{:?} {:?} {:?}", on, off, no),
    );

    // ---- a chat with one that only the list has
    let c = be.chat_new(None, None, Some(&json!({"provider": "claude", "id": "claude-opus-4-6"})), Some("max"), None).unwrap_or_default();
    // (the answer is there and nothing works any more; a quick one is over before anybody saw it work)
    let rests = |c: &str, word: &str| wait_until(90000, || super::back_t::talk(&be, c).iter().any(|l| l.starts_with("A ") && l.contains(word)) && !crate::queue::at_work(&be.lock(), c));
    let _ = be.chat_send(&c, "Hello\n@say PLUM", &[]);
    let done = rests(&c, "PLUM");
    let ran = lines("claude.jsonl").iter().rev().find(|l| l["argv"].to_string().contains("--model")).map(|l| l["argv"].to_string()).unwrap_or_default();
    t.check("models: a chat with one of them reaches that very model, with its effort", done && be.chat_history(&c).unwrap_or_default().to_string().contains("PLUM") && ran.contains("\"claude-opus-4-6\"") && ran.contains("\"max\""), ran.chars().take(500).collect::<String>());
    let g = be.chat_new(None, None, Some(&json!({"provider": "gemini", "id": "claude-opus-5-5"})), Some("high"), None).unwrap_or_default();
    let _ = be.chat_send(&g, "Hello\n@say PEAR", &[]);
    let done = rests(&g, "PEAR");
    let ran = lines("agy.jsonl").iter().rev().map(|l| l["argv"].to_string()).find(|l| l.contains("--model")).unwrap_or_default();
    t.check("models: one of another maker that Google serves runs in Google's program, under its name there", done && ran.contains("\"claude-opus-5-5-high\""), ran.chars().take(400).collect::<String>());

    // ---- its maker takes one away and brings another
    put(&[one("claude-nova-6", "Nova 6", &FIVE)], &[]);
    let same = { be.models_look(3_600_000); order("claude").len() == 9 };
    be.models_look(0);
    let new = row("claude", "claude-nova-6");
    t.check(
        "models: a new one is there by itself, first in the list and marked as new; the last look counts for hours",
        same && order("claude").first().is_some_and(|n| n == "Nova 6") && new["new"] == json!(true) && new["fav"] == json!(false) && new["nth"] == json!(0),
        format!("{} {:?}", same, order("claude")),
    );
    let _ = be.chat_send(&c, "Again\n@say QUINCE", &[]);
    let done = rests(&c, "QUINCE");
    t.check(
        "models: one that its maker took off the list is in no menu, and the chat that had it still says its name and is not lost",
        row("claude", "claude-opus-4-6").is_null() && be.chat_view(&c).is_ok_and(|v| str_of(&v["model"], "label").contains("Opus 4.6")) && done && be.chat_history(&c).unwrap_or_default().to_string().contains("QUINCE"),
        format!("{:?}", be.chat_view(&c)),
    );
    // a maker that does not answer takes nothing away
    let _ = std::fs::write(cfg.claude_config.join("fake-models.json"), "[]");
    be.models_look(0);
    t.check("models: a program that names nothing leaves the last list as it was", order("claude").len() == 9, format!("{:?}", order("claude")));
    // the next start
    crate::models::load(&cfg);
    t.check("models: all of it is there again at the next start", order("claude").first().is_some_and(|n| n == "Nova 6") && row("claude", "claude-haiku-5-5")["fav"] == json!(false), format!("{:?}", order("claude")));
    let team = be.project_create("Kin", &ab.join("ws").to_string_lossy(), &claude(), Some(&json!({"mode": "cloud-ok", "providers": ["claude"]}))).unwrap_or_default();
    let pid = str_of(&team, "id").to_string();
    let r = be.project_set_roster(&pid, &[json!({"name": "coder", "model": {"provider": "claude", "id": "claude-nova-6"}, "thinking": "max", "permission": "read", "job": "writes"})]);
    t.check("models: a role of a project can have one of them", r.is_ok(), format!("{:?}", r.err()));

    // ---- a program that came after Vabrik's start
    let mark = ab.join("codex-home").join("fake-signed-in");
    let _ = std::fs::remove_file(&mark);
    be.codex_check();
    let room = ab.join("room");
    let _ = std::fs::create_dir_all(&room);
    let q = json!({"model": "gpt-6.3-astra", "folder": room.to_string_lossy()});
    let before = be.ask_chat(&q).err().unwrap_or_default();
    let _ = std::fs::write(&mark, "");
    let after = be.ask_chat(&q);
    t.check("models: a program that is signed in after Vabrik began is found when a question from a terminal names its model", before.contains("cannot answer now") && after.is_ok(), format!("{:?} {:?}", before, after));

    // ---- what a chat with Codex took (its program counts a whole turn, beside the messages)
    let x = be.chat_new(None, Some(&room.to_string_lossy()), Some(&json!({"provider": "codex", "id": "gpt-6-astra"})), None, None);
    let made = format!("{:?}", x);
    let x = x.unwrap_or_default();
    let sent = be.chat_send(&x, "Hello\n@say FIG", &[]);
    let done = rests(&x, "FIG");
    let took = be.chat_usage(&x);
    t.check("models: /usage counts a chat with Codex too", done && took.as_ref().is_ok_and(|s| s.contains("1 model turn") && !s.contains(" 0 tokens read")), format!("{} {:?} {:?}", made, sent, took));

    // (the names are kept for the whole program: the next parts begin without them)
    let _ = std::fs::remove_file(cfg.state_dir.join("models.json"));
    crate::models::load(&cfg);
    for id in [&c, &g, &x] {
        let _ = be.session_delete(id, true);
    }
    let _ = pids;
    desk_end(&be, pids);
}
